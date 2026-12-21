//! Blender and the map through files, for an outside assistant: a region of the map goes out as OBJ, a model
//! made from an OBJ or SMD comes back through the same studiomdl path as «Превратить в модель», and is put on the
//! map or takes the place of blocks.
//!
//! Units are the map's (1 unit = 1 inch). The map is Z up; OBJ is written Y up, (x, y, z) of the map as
//! (x, z, -y), which is what Blender's default OBJ import (forward -Z, up Y) turns back into the map's axes.
//! Points are written about an origin given in the reply, so a model made over the export lands where it was
//! made when it is placed at that origin.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::actions::{ActionResult, Pending};
use crate::brush::V3;
use crate::doc::SolidOwner;
use crate::editor::{Editor, Ents, Selection};
use crate::tomodel;
use crate::vfs::{Vfs, normalize};

/// Metres in a map unit: Blender works in metres.
pub const INCH: f64 = 0.0254;
pub const PICTURES: &[&str] = &["png", "jpg", "jpeg", "tga", "bmp", "vtf"];
const MODELS: &[&str] = &["obj", "smd"];
const DEFAULT_MARGIN: f64 = 256.0;
const MAX_EXPORT_TRIS: usize = 400_000;
/// More than this in a prop is heavy for the game; studiomdl's own ceiling is `tomodel::MAX_TRIS`.
const MANY_TRIS: usize = 10_000;
/// A collision piece filling less than this share of its convex hull is not convex: the game fills it in.
const CONVEX_SHARE: f64 = 0.9;
/// Where the models import_model made are listed with their origins, in the assistant folder.
const ORIGINS: &str = "blend_models.json";
/// Ceilings of what is read for one import, all files together: past them the file is refused while it is read,
/// before it takes the memory or the time.
const MAX_FILE: u64 = 64 << 20;
const MAX_READ_VERTS: usize = 1_000_000;
const MAX_READ_TRIS: usize = 300_000;
const MAX_LODS: usize = 8;
const MAX_PIECES: usize = 256;
const MAX_CORNERS: usize = 256;
/// The map's coordinates end here, as the game and «Онлайн» take them.
const MAP_EDGE: f64 = 32768.0;

// ------------------------------------------------------------------------------------------ axes and numbers

/// Map point to OBJ point (Y up).
pub fn to_obj(p: V3) -> V3 {
    [p[0], p[2], -p[1]]
}

/// OBJ point (Y up) to map point.
pub fn from_obj(p: V3) -> V3 {
    [p[0], -p[2], p[1]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { [0.0, 0.0, 1.0] }
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r2v(v: V3) -> V3 {
    [r2(v[0]), r2(v[1]), r2(v[2])]
}

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.to_string() }
}

fn bounds(pts: impl Iterator<Item = V3>) -> Option<(V3, V3)> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    let mut any = false;
    for p in pts {
        any = true;
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    any.then_some((lo, hi))
}

/// Bottom middle of a box on whole units: where an export's points are written from.
pub fn origin_of(lo: V3, hi: V3) -> V3 {
    [((lo[0] + hi[0]) / 2.0).round(), ((lo[1] + hi[1]) / 2.0).round(), lo[2].round()]
}

/// A point the map can hold.
fn on_map(p: V3, what: &str) -> Result<(), String> {
    if p.iter().all(|x| x.is_finite() && x.abs() <= MAP_EDGE) {
        Ok(())
    } else {
        Err(format!("{what} {} {} {} is off the map: coordinates are within ±32768", num(p[0]), num(p[1]), num(p[2])))
    }
}

/// Texture points moved by whole repeats toward 0: the same picture, smaller numbers.
fn near_zero(uv: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let du = uv.iter().map(|t| t[0]).fold(f64::MAX, f64::min).floor();
    let dv = uv.iter().map(|t| t[1]).fold(f64::MAX, f64::min).floor();
    let (du, dv) = (if du.is_finite() { du } else { 0.0 }, if dv.is_finite() { dv } else { 0.0 });
    uv.iter().map(|t| [t[0] - du, t[1] - dv]).collect()
}

// ------------------------------------------------------------------------------------------ export

/// A polygon of the export: corners in map units, texture points with v going down the picture as the map has
/// them, the material by the map's name.
#[derive(Clone, Debug)]
pub struct Poly {
    pub p: Vec<V3>,
    pub uv: Vec<[f64; 2]>,
    pub n: V3,
    pub mat: String,
}

impl Poly {
    /// Corners turned so they run counter-clockwise about `out`, as OBJ takes a front face.
    fn facing(mut self, out: V3) -> Poly {
        self.n = unit(out);
        if self.p.len() >= 3 {
            let mut area = [0.0; 3];
            for j in 1..self.p.len() - 1 {
                area = add(area, cross(sub(self.p[j], self.p[0]), sub(self.p[j + 1], self.p[0])));
            }
            if dot(area, out) < 0.0 {
                self.p.reverse();
                self.uv.reverse();
            }
        }
        self
    }
}

/// One object of the export: its name carries its id on the map.
#[derive(Clone, Debug)]
pub struct Part {
    pub name: String,
    pub polys: Vec<Poly>,
}

/// The OBJ text of `parts` about `origin`, naming `mtl` as its material file.
pub fn write_obj(parts: &[Part], origin: V3, mtl: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# Rusty Hammer region: map units (1 = 1 inch), Y up (map x, z, -y), about map point {} {} {}", num(origin[0]), num(origin[1]), num(origin[2]));
    let _ = writeln!(s, "mtllib {mtl}");
    let mut nv = 0usize;
    let mut nn = 0usize;
    for part in parts {
        let _ = writeln!(s, "o {}", part.name);
        let mut cur = String::new();
        for poly in &part.polys {
            if poly.mat != cur {
                cur = poly.mat.clone();
                let _ = writeln!(s, "usemtl {}", mtl_name(&cur));
            }
            for p in &poly.p {
                let q = to_obj(sub(*p, origin));
                let _ = writeln!(s, "v {} {} {}", num(q[0]), num(q[1]), num(q[2]));
            }
            for t in &poly.uv {
                let _ = writeln!(s, "vt {} {}", num(t[0]), num(1.0 - t[1]));
            }
            let n = to_obj(poly.n);
            let _ = writeln!(s, "vn {} {} {}", num(n[0]), num(n[1]), num(n[2]));
            nn += 1;
            s.push('f');
            for k in 0..poly.p.len() {
                let _ = write!(s, " {}/{}/{}", nv + k + 1, nv + k + 1, nn);
            }
            s.push('\n');
            nv += poly.p.len();
        }
    }
    s
}

/// A material name as OBJ and MTL carry it: one word.
fn mtl_name(m: &str) -> String {
    let m = m.trim();
    if m.is_empty() { "default".into() } else { m.replace(char::is_whitespace, "_") }
}

/// A block's visible sides as polygons, tool sides left out; texture points in pictures.
pub fn block_polys(text: &str, size: &dyn Fn(&str) -> (u32, u32)) -> Vec<Poly> {
    let Some(b) = tomodel::block_of(text) else { return Vec::new() };
    b.faces
        .into_iter()
        .filter(|f| !tomodel::is_tool(&f.mat) && f.verts.len() >= 3)
        .map(|f| {
            let (w, h) = size(&f.mat);
            let (w, h) = (w.max(1) as f64, h.max(1) as f64);
            let uv: Vec<[f64; 2]> = f.uv.iter().map(|t| [t[0] / w, t[1] / h]).collect();
            Poly { p: f.verts, uv: near_zero(&uv), n: f.normal, mat: f.mat }.facing(f.normal)
        })
        .collect()
}

/// Texture points of a ground patch: the side's own texture axes at the flat points under the relief, as the
/// game lays the picture; in pictures, moved toward 0 by whole repeats.
pub fn ground_uv(side: &source_vmf::vmf::world::Side, flat: &[V3], size: (u32, u32)) -> Vec<[f64; 2]> {
    let (w, h) = (size.0.max(1) as f64, size.1.max(1) as f64);
    let uv: Vec<[f64; 2]> = flat.iter().map(|p| crate::brush::texel_uv(side, *p)).map(|t| [t[0] / w, t[1] / h]).collect();
    near_zero(&uv)
}

/// A box of eight corners (bit 0 x, bit 1 y, bit 2 z of the local box) as six sides.
pub fn box_polys(c: &[V3], mat: &str) -> Vec<Poly> {
    const SIDES: [[usize; 4]; 6] = [[0, 2, 6, 4], [1, 5, 7, 3], [0, 4, 5, 1], [2, 3, 7, 6], [0, 1, 3, 2], [4, 6, 7, 5]];
    let mid = c.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / 8.0, a[1] + p[1] / 8.0, a[2] + p[2] / 8.0]);
    SIDES
        .iter()
        .map(|s| {
            let p: Vec<V3> = s.iter().map(|&i| c[i]).collect();
            let fm = p.iter().fold([0.0; 3], |a, q| [a[0] + q[0] / 4.0, a[1] + q[1] / 4.0, a[2] + q[2] / 4.0]);
            Poly { p, uv: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], n: [0.0; 3], mat: mat.to_string() }.facing(sub(fm, mid))
        })
        .collect()
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ExportReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub margin: Option<f64>,
    #[serde(default)]
    pub format: Option<String>,
    /// Pictures of the materials as PNG beside the file, named in the MTL (default true).
    #[serde(default)]
    pub textures: Option<bool>,
    /// Set by the link: a fresh file in the assistant folder.
    #[serde(default)]
    pub path: Option<String>,
}

fn own_dir() -> PathBuf {
    crate::assist::own_dirs()[0].clone()
}

fn fresh(ext: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    own_dir().join(format!("export_region-{t}-{}.{ext}", N.fetch_add(1, Ordering::Relaxed)))
}

fn lib_vfs(world: &World) -> Option<Arc<Vfs>> {
    world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone())
}

/// The picture of map material `mat` as RGBA, through its material's `$basetexture`.
fn picture_of(vfs: &Vfs, mat: &str) -> Option<image::RgbaImage> {
    let read = |m: &str| vfs.read(&format!("materials/{}.vmt", normalize(m))).map(|b| String::from_utf8_lossy(&b).into_owned());
    let v = tomodel::read_vmt(&read(mat)?, &read, 0)?;
    let base = normalize(v.get("$basetexture")?);
    let base = base.trim_start_matches("materials/").trim_end_matches(".vtf");
    let (w, h, px) = crate::texture::load_rgba(&vfs.read(&format!("materials/{base}.vtf"))?)?;
    image::RgbaImage::from_raw(w, h, px)
}

pub fn export_region(world: &mut World, r: ExportReq) -> ActionResult {
    if r.format.as_deref().is_some_and(|f| !f.eq_ignore_ascii_case("obj")) {
        return Err("format: only \"obj\" is written (OBJ + MTL, opened by Blender as it comes)".into());
    }
    let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
    let brushes = world.get_resource::<crate::brushes::Brushes>().ok_or("the map is still loading")?;
    let ents = world.resource::<Ents>();
    // the ids asked for, a brush entity standing for its brushes
    let chosen: HashSet<u64> = {
        let mut set: HashSet<u64> = r.ids.iter().flatten().copied().collect();
        for (sid, o) in ed.doc.solids() {
            if o.entity().is_some_and(|e| set.contains(&e)) {
                set.insert(sid);
            }
        }
        set
    };
    let thing_box = |id: u64| -> Option<(Vec<V3>, V3, V3)> {
        let p = ents.pick.get(&id)?;
        let (a, b) = (p.local_min, p.local_max);
        let c: Vec<V3> = (0..8)
            .map(|i| {
                let v = p.world_from_local.transform_point3(Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }));
                let s = crate::scene::to_source(v);
                [s[0] as f64, s[1] as f64, s[2] as f64]
            })
            .collect();
        let (lo, hi) = bounds(c.iter().copied())?;
        Some((c, lo, hi))
    };
    let target = match (r.min, r.max, &r.ids) {
        (Some(a), Some(b), _) => (
            [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])],
            [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])],
        ),
        (None, None, Some(ids)) if !ids.is_empty() => {
            let mut pts: Vec<V3> = Vec::new();
            for id in &chosen {
                if let Some(i) = brushes.info.get(id) {
                    pts.extend([i.geo.lo, i.geo.hi]);
                } else if let Some((_, lo, hi)) = thing_box(*id) {
                    pts.extend([lo, hi]);
                } else if let Some(o) = ed.doc.get(*id).and_then(|e| e.vec3("origin")) {
                    pts.push([o[0] as f64, o[1] as f64, o[2] as f64]);
                }
            }
            bounds(pts.into_iter()).ok_or("none of these ids is on the map")?
        }
        _ => return Err("give min and max (a box), or ids".into()),
    };
    let margin = r.margin.unwrap_or(DEFAULT_MARGIN).clamp(0.0, 8192.0);
    let lo = sub(target.0, [margin; 3]);
    let hi = [target.1[0] + margin, target.1[1] + margin, target.1[2] + margin];
    let touches = |a: V3, b: V3| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k]);
    let origin = origin_of(target.0, target.1);

    let mut parts: Vec<Part> = Vec::new();
    let mut picked: Vec<u64> = Vec::new();
    let mut ids: Vec<u64> = brushes.info.iter().filter(|(_, i)| !i.geo.disp && !(i.geo.tools || i.geo.trigger || i.geo.clip) && touches(i.geo.lo, i.geo.hi)).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    for id in ids {
        let Some(text) = ed.doc.solid(id) else { continue };
        let polys = block_polys(text, &|m| crate::brushes::tex_size(world, m));
        if polys.is_empty() {
            continue;
        }
        let sel = chosen.contains(&id);
        if sel {
            picked.push(id);
        }
        parts.push(Part { name: format!("{}block_{id}", if sel { "sel_" } else { "" }), polys });
    }
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        for p in t.patches.iter().filter(|p| !p.sheet && touches(p.lo, p.hi)) {
            let n = p.n.max(2);
            let side = ed.doc.solid(p.solid).and_then(crate::brushedit::parse).and_then(|s| s.sides.get(p.side).cloned());
            let uvs: Vec<[f64; 2]> = match &side {
                Some(s) if p.flat.len() == p.pos.len() => ground_uv(s, &p.flat, crate::brushes::tex_size(world, &p.material)),
                _ => (0..p.pos.len()).map(|k| [(k % n) as f64 / (n - 1) as f64, (k / n) as f64 / (n - 1) as f64]).collect(),
            };
            let polys = p
                .tris
                .iter()
                .filter(|t| t.iter().all(|&k| (k as usize) < p.pos.len()))
                .map(|t| {
                    let k = t.map(|k| k as usize);
                    let pts: Vec<V3> = k.iter().map(|&i| p.pos[i]).collect();
                    let c = cross(sub(pts[1], pts[0]), sub(pts[2], pts[0]));
                    let out = if dot(c, p.normal) >= 0.0 { c } else { [-c[0], -c[1], -c[2]] };
                    Poly { p: pts, uv: k.iter().map(|&i| uvs[i]).collect(), n: [0.0; 3], mat: p.material.clone() }.facing(out)
                })
                .collect();
            parts.push(Part { name: format!("ground_{}_{}", p.solid, p.side), polys });
        }
    }
    let mut things: Vec<Value> = Vec::new();
    let mut points: Vec<u64> = ed.doc.points().filter(|(id, _)| !ents.backstage.contains(id)).map(|(id, _)| id).collect();
    points.sort_unstable();
    for id in points {
        let Some((c, a, b)) = thing_box(id) else { continue };
        if !touches(a, b) || (0..3).any(|k| b[k] - a[k] < 0.01) {
            continue;
        }
        let sel = chosen.contains(&id);
        if sel {
            picked.push(id);
        }
        let model = ents.pick.get(&id).and_then(|p| p.model.clone());
        things.push(json!({"id": id, "object": format!("{}thing_{id}", if sel { "sel_" } else { "" }), "model": model, "min": r2v(a), "max": r2v(b)}));
        parts.push(Part { name: format!("{}thing_{id}", if sel { "sel_" } else { "" }), polys: box_polys(&c, "rh_thing_box") });
    }
    let tris: usize = parts.iter().flat_map(|p| p.polys.iter()).map(|p| p.p.len().saturating_sub(2)).sum();
    if tris > MAX_EXPORT_TRIS {
        return Err(format!("the region has {tris} triangles, more than {MAX_EXPORT_TRIS}: give a smaller box or margin"));
    }
    let mats: Vec<String> = {
        let mut m: Vec<String> = parts.iter().flat_map(|p| p.polys.iter()).map(|p| p.mat.clone()).collect();
        m.sort();
        m.dedup();
        m
    };
    let path = r.path.map(PathBuf::from).unwrap_or_else(|| fresh("obj"));
    let dir = path.parent().ok_or("bad path")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "region".into());
    let mtl_file = format!("{stem}.mtl");
    let mut mtl = String::from("# Rusty Hammer region materials: names as the map has them\n");
    let mut pictures = 0usize;
    let vfs = lib_vfs(world);
    for m in &mats {
        let _ = writeln!(mtl, "newmtl {}\nKd 0.8 0.8 0.8", mtl_name(m));
        if r.textures != Some(false) && m != "rh_thing_box" {
            if let Some(img) = vfs.as_deref().and_then(|v| picture_of(v, m)) {
                let file: String = normalize(m).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let rel = format!("{stem}_tex/{file}.png");
                let to = dir.join(&rel);
                if to.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && img.save(&to).is_ok() {
                    let _ = writeln!(mtl, "map_Kd {rel}");
                    pictures += 1;
                }
            }
        }
        mtl.push('\n');
    }
    std::fs::write(&path, write_obj(&parts, origin, &mtl_file)).map_err(|e| format!("{}: {e}", path.display()))?;
    std::fs::write(dir.join(&mtl_file), mtl).map_err(|e| format!("{mtl_file}: {e}"))?;
    let p = path.display().to_string().replace('\\', "/");
    Ok(json!({
        "path": p,
        "mtl": dir.join(&mtl_file).display().to_string().replace('\\', "/"),
        "origin": origin,
        "box": {"min": r2v(target.0), "max": r2v(target.1)},
        "region": {"min": r2v(lo), "max": r2v(hi)},
        "units": "map units, 1 unit = 1 inch = 0.0254 m; points are written about `origin`",
        "axes": "OBJ is Y up: a map point (x, y, z) is written as (x - ox, z - oz, -(y - oy)); Blender's OBJ import with forward -Z, up Y gives back x east, y north, z up",
        "blender_scale": INCH,
        "blender_import": format!("bpy.ops.wm.obj_import(filepath=r\"{p}\", forward_axis='NEGATIVE_Z', up_axis='Y', global_scale={INCH})"),
        "blender_export": format!("bpy.ops.wm.obj_export(filepath=r\"<file>.obj\", export_selected_objects=True, forward_axis='NEGATIVE_Z', up_axis='Y', global_scale={}, apply_modifiers=True, export_triangulated_mesh=True, export_materials=True, export_uv=True, export_normals=True, path_mode='ABSOLUTE')", 1.0 / INCH),
        "objects": parts.len(),
        "selected": picked,
        "names": "block_<id>, ground_<brush>_<side>, thing_<id> (a box of the thing's size); sel_ in front of the ids asked for",
        "things": things,
        "triangles": tris,
        "materials": mats,
        "pictures": pictures,
        "import_model": {"origin": origin, "up": "y"},
    }))
}

// ------------------------------------------------------------------------------------------ reading models

/// A triangle of an imported model: map axes about the model's origin, a normal per corner, texture points
/// with v going down the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct MTri {
    pub mat: usize,
    pub p: [V3; 3],
    pub n: [V3; 3],
    pub uv: [[f64; 2]; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub tris: Vec<MTri>,
    /// Collision pieces named in the file (`UCX_…`, `COL_…`, `…_collision`), each its triangles; in a file read
    /// for collision, every object.
    pub pieces: Vec<Vec<[V3; 3]>>,
    /// Whether any corner had a texture point.
    pub uv: bool,
    /// Pictures the file's MTL names for a material: (base colour, normal map).
    pub mtl: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)>,
    /// What was left out on the way, for the reply's warnings.
    pub notes: Vec<String>,
}

pub fn is_collision_name(n: &str) -> bool {
    let l = n.trim().to_ascii_lowercase();
    l.starts_with("ucx_") || l.starts_with("col_") || l.ends_with("_collision") || l == "collision"
}

/// How a file's points become the map's: Y up (OBJ as Blender writes it) or Z up, times `scale`.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub y_up: bool,
    pub scale: f64,
}

impl Frame {
    fn point(&self, p: V3) -> V3 {
        let q = if self.y_up { from_obj(p) } else { p };
        [q[0] * self.scale, q[1] * self.scale, q[2] * self.scale]
    }

    fn normal(&self, n: V3) -> V3 {
        unit(if self.y_up { from_obj(n) } else { n })
    }
}

/// What one import has read so far, main file, levels of detail and collision together.
#[derive(Debug, Default)]
pub struct Budget {
    verts: usize,
    tris: usize,
}

impl Budget {
    fn vert(&mut self) -> Result<(), String> {
        self.verts += 1;
        if self.verts > MAX_READ_VERTS {
            return Err(format!("more than {MAX_READ_VERTS} vertices in the files: simplify the model (Decimate) or split it"));
        }
        Ok(())
    }

    fn tris(&mut self, n: usize) -> Result<(), String> {
        self.tris += n;
        if self.tris > MAX_READ_TRIS {
            return Err(format!("more than {MAX_READ_TRIS} triangles in the files: simplify the model (Decimate) or split it"));
        }
        Ok(())
    }
}

fn mat_index(mats: &mut Vec<String>, m: &str) -> Result<usize, String> {
    let m = if m.trim().is_empty() { "default" } else { m.trim() };
    if !tomodel::plain_word(m) || m.len() > 200 {
        return Err(format!("material name `{}`: no quotes or control characters, at most 200 letters", m.chars().take(40).collect::<String>().escape_debug()));
    }
    match mats.iter().position(|x| x.eq_ignore_ascii_case(m)) {
        Some(i) => Ok(i),
        None if mats.len() >= tomodel::MAX_MATS => Err(format!("more than {} materials: one model takes at most {}", tomodel::MAX_MATS, tomodel::MAX_MATS)),
        None => {
            mats.push(m.to_string());
            Ok(mats.len() - 1)
        }
    }
}

fn floats(it: std::str::SplitWhitespace, n: usize) -> Option<Vec<f64>> {
    let v: Vec<f64> = it.take(n).map(|t| t.parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<_>>()?;
    (v.len() == n).then_some(v)
}

fn area2(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// A polygon as triangles of its corners, cut along its outline (ear clipping), so a polygon with a notch does
/// not get triangles across the notch. Each triangle keeps the polygon's winding. A polygon that will not cut
/// (flat to a line, or crossing itself) is fanned.
pub fn triangulate(p: &[V3]) -> Vec<[usize; 3]> {
    let n = p.len();
    if n < 3 {
        return Vec::new();
    }
    let fan = |idx: &[usize]| (1..idx.len() - 1).map(|j| [idx[0], idx[j], idx[j + 1]]).collect::<Vec<_>>();
    let all: Vec<usize> = (0..n).collect();
    if n == 3 {
        return fan(&all);
    }
    // Newell's normal: the polygon's facing whatever its shape
    let mut nn = [0.0; 3];
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        nn = add(nn, [(a[1] - b[1]) * (a[2] + b[2]), (a[2] - b[2]) * (a[0] + b[0]), (a[0] - b[0]) * (a[1] + b[1])]);
    }
    let ax = (0..3).max_by(|a, b| nn[*a].abs().total_cmp(&nn[*b].abs())).unwrap_or(2);
    if nn[ax].abs() < 1e-12 {
        return fan(&all);
    }
    // the two other axes, in the order that keeps the polygon counter-clockwise seen along its normal
    let (u, w) = match ax {
        0 => (1, 2),
        1 => (2, 0),
        _ => (0, 1),
    };
    let q: Vec<[f64; 2]> = p.iter().map(|x| if nn[ax] < 0.0 { [x[w], x[u]] } else { [x[u], x[w]] }).collect();
    let same = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    let inside = |x: [f64; 2], a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        !(same(x, a) || same(x, b) || same(x, c)) && area2(a, b, x) >= 0.0 && area2(b, c, x) >= 0.0 && area2(c, a, x) >= 0.0
    };
    let mut idx = all;
    let mut out = Vec::with_capacity(n - 2);
    while idx.len() > 3 {
        let m = idx.len();
        let ear = (0..m).find(|&i| {
            let (a, b, c) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            area2(q[a], q[b], q[c]) > 0.0 && !idx.iter().any(|&k| k != a && k != b && k != c && inside(q[k], q[a], q[b], q[c]))
        });
        let Some(i) = ear else { break };
        out.push([idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]]);
        idx.remove(i);
    }
    out.extend(fan(&idx));
    out
}

/// A file named by an OBJ's `mtllib`: only a plain name or path beside the OBJ, and only in the assistant folder.
fn mtl_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim().trim_matches('"');
    let rel = Path::new(name);
    if name.is_empty() || rel.is_absolute() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let file = dir.join(rel);
    crate::assist::own_file(&file, &["mtl"]).then_some(file)
}

/// A text file of at most [`MAX_FILE`] bytes.
fn read_capped(file: &Path) -> Result<String, String> {
    let len = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?.len();
    if len > MAX_FILE {
        return Err(format!("{}: {} MiB, more than {} MiB is not read", file.display(), len >> 20, MAX_FILE >> 20));
    }
    std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))
}

/// Normals of corners the file gave none for, in smoothing groups (`s 1`): the faces of a group meeting at a
/// vertex share its normal, as Blender shades them. `soft` is (triangle, vertex numbers, group, corners without).
fn smooth_normals(tris: &mut [MTri], soft: &[(usize, [usize; 3], u32, [bool; 3])]) {
    let mut acc: HashMap<(usize, u32), V3> = HashMap::new();
    for (t, vi, g, _) in soft {
        let p = tris[*t].p;
        // not made unit: a bigger face counts for more
        let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
        for k in vi {
            let a = acc.entry((*k, *g)).or_insert([0.0; 3]);
            *a = add(*a, c);
        }
    }
    for (t, vi, g, missing) in soft {
        for k in 0..3 {
            if missing[k] {
                if let Some(a) = acc.get(&(vi[k], *g)).filter(|a| dot(**a, **a) > 1e-18) {
                    tris[*t].n[k] = unit(*a);
                }
            }
        }
    }
}

/// An OBJ file's triangles, materials added to `mats`. `dir` is where its MTL is looked for. With `collision`
/// the file is a set of collision pieces: each object one piece, none of it shown.
pub fn parse_obj(text: &str, f: Frame, mats: &mut Vec<String>, dir: Option<&Path>, collision: bool, budget: &mut Budget) -> Result<Mesh, String> {
    let (mut v, mut vt, mut vn): (Vec<V3>, Vec<[f64; 2]>, Vec<V3>) = (Vec::new(), Vec::new(), Vec::new());
    let mut m = Mesh::default();
    let mut cur_mat = "default".to_string();
    // a collision file split by objects; by groups when it has no objects
    let objects = collision && text.lines().any(|l| l.split_whitespace().next() == Some("o"));
    let mut piece: Option<usize> = None;
    let mut smooth: u32 = 0;
    let mut soft: Vec<(usize, [usize; 3], u32, [bool; 3])> = Vec::new();
    let idx = |s: &str, len: usize| -> Option<usize> {
        let i: i64 = s.parse().ok()?;
        let k = if i < 0 { len as i64 + i } else { i - 1 };
        (0..len as i64).contains(&k).then_some(k as usize)
    };
    for (ln, line) in text.lines().enumerate() {
        let line = line.trim();
        let mut it = line.split_whitespace();
        let Some(tag) = it.next() else { continue };
        let bad = || format!("line {}: cannot read `{}`", ln + 1, line.chars().take(60).collect::<String>());
        match tag {
            "v" => {
                budget.vert()?;
                let x = floats(it, 3).ok_or_else(bad)?;
                v.push(f.point([x[0], x[1], x[2]]));
            }
            "vt" => {
                if vt.len() >= MAX_READ_VERTS {
                    return Err(format!("more than {MAX_READ_VERTS} texture points in the file"));
                }
                let x: Vec<f64> = it.take(2).filter_map(|t| t.parse().ok()).filter(|x: &f64| x.is_finite()).collect();
                vt.push([x.first().copied().unwrap_or(0.0), 1.0 - x.get(1).copied().unwrap_or(0.0)]);
            }
            "vn" => {
                if vn.len() >= MAX_READ_VERTS {
                    return Err(format!("more than {MAX_READ_VERTS} normals in the file"));
                }
                let x = floats(it, 3).ok_or_else(bad)?;
                vn.push(f.normal([x[0], x[1], x[2]]));
            }
            "o" | "g" => {
                let name = line[tag.len()..].trim();
                let starts = if collision { tag == "o" || !objects } else { is_collision_name(name) };
                if starts {
                    if m.pieces.len() >= MAX_PIECES {
                        return Err(format!("more than {MAX_PIECES} collision pieces: join the small ones"));
                    }
                    m.pieces.push(Vec::new());
                    piece = Some(m.pieces.len() - 1);
                } else if !collision {
                    piece = None;
                }
            }
            "s" => smooth = it.next().filter(|s| !s.eq_ignore_ascii_case("off")).and_then(|s| s.parse().ok()).unwrap_or(0),
            "usemtl" => cur_mat = line[6..].trim().to_string(),
            "mtllib" => {
                if let Some(d) = dir {
                    let name = line[6..].trim();
                    match mtl_path(d, name) {
                        Some(file) => match read_capped(&file) {
                            Ok(t) => {
                                for (k, x) in parse_mtl(&t, file.parent().unwrap_or(d)) {
                                    m.mtl.entry(k).or_insert(x);
                                }
                            }
                            Err(e) => m.notes.push(format!("the MTL was not read: {e}")),
                        },
                        None => m.notes.push(format!("mtllib `{}` was not read: an MTL is read only beside the OBJ, in the assistant folder", name.chars().take(80).collect::<String>())),
                    }
                }
            }
            "f" => {
                let mut corners: Vec<(usize, Option<[f64; 2]>, Option<V3>)> = Vec::new();
                for c in it {
                    if corners.len() >= MAX_CORNERS {
                        return Err(format!("line {}: a polygon of more than {MAX_CORNERS} corners", ln + 1));
                    }
                    let mut s = c.split('/');
                    let p = s.next().and_then(|x| idx(x, v.len())).ok_or_else(bad)?;
                    let t = s.next().filter(|x| !x.is_empty()).and_then(|x| idx(x, vt.len())).map(|i| vt[i]);
                    let n = s.next().filter(|x| !x.is_empty()).and_then(|x| idx(x, vn.len())).map(|i| vn[i]);
                    corners.push((p, t, n));
                }
                if corners.len() < 3 {
                    continue;
                }
                if collision && piece.is_none() {
                    m.pieces.push(Vec::new());
                    piece = Some(m.pieces.len() - 1);
                }
                let pts: Vec<V3> = corners.iter().map(|c| v[c.0]).collect();
                let cut = triangulate(&pts);
                budget.tris(cut.len())?;
                let mi = if piece.is_none() { Some(mat_index(mats, &cur_mat)?) } else { None };
                for t in cut {
                    let c = t.map(|k| corners[k]);
                    let p = c.map(|x| v[x.0]);
                    match piece {
                        Some(k) => m.pieces[k].push(p),
                        None => {
                            let face = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
                            m.uv |= c.iter().any(|x| x.1.is_some());
                            let missing = c.map(|x| x.2.is_none());
                            if smooth != 0 && missing.iter().any(|x| *x) {
                                soft.push((m.tris.len(), c.map(|x| x.0), smooth, missing));
                            }
                            m.tris.push(MTri { mat: mi.unwrap_or(0), p, n: c.map(|x| x.2.unwrap_or(face)), uv: c.map(|x| x.1.unwrap_or([0.0, 0.0])) });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    smooth_normals(&mut m.tris, &soft);
    m.pieces.retain(|p| !p.is_empty());
    if collision {
        if m.pieces.is_empty() {
            return Err("the collision file has no faces".into());
        }
    } else if m.tris.is_empty() {
        return Err("the file has no faces to show (only collision pieces, or nothing)".into());
    }
    Ok(m)
}

/// Base colour and normal pictures an MTL names, by material.
pub fn parse_mtl(text: &str, dir: &Path) -> BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> {
    let mut out: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        let Some((tag, rest)) = line.split_once(char::is_whitespace) else { continue };
        // the file is the last word; options such as `-bm 1.0` come before it
        let file = || {
            let f = rest.trim();
            let f = if f.starts_with('-') { f.rsplit(char::is_whitespace).next().unwrap_or(f) } else { f };
            let p = PathBuf::from(f.trim_matches('"'));
            if p.is_absolute() { p } else { dir.join(p) }
        };
        match tag.to_ascii_lowercase().as_str() {
            "newmtl" => cur = Some(rest.trim().to_string()),
            "map_kd" => {
                if let Some(c) = &cur {
                    out.entry(c.clone()).or_default().0 = Some(file());
                }
            }
            "map_bump" | "bump" | "norm" => {
                if let Some(c) = &cur {
                    out.entry(c.clone()).or_default().1 = Some(file());
                }
            }
            _ => {}
        }
    }
    out
}

/// Triangles joined by shared corners, each set one piece: an SMD of collision has no objects, and studiomdl's
/// `$concave` splits it the same way.
fn joined(tris: Vec<[V3; 3]>) -> Vec<Vec<[V3; 3]>> {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let key = |p: V3| p.map(|x| (x * 1000.0).round() as i64);
    let mut up: Vec<usize> = (0..tris.len()).collect();
    let mut first: HashMap<[i64; 3], usize> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for p in t {
            let j = *first.entry(key(*p)).or_insert(i);
            let (a, b) = (root(&mut up, i), root(&mut up, j));
            up[a] = b;
        }
    }
    let mut groups: BTreeMap<usize, Vec<[V3; 3]>> = BTreeMap::new();
    for (i, t) in tris.into_iter().enumerate() {
        let r = root(&mut up, i);
        groups.entry(r).or_default().push(t);
    }
    groups.into_values().collect()
}

/// An SMD's reference triangles, as Blender Source Tools writes them (Z up unless the frame says Y).
pub fn parse_smd(text: &str, f: Frame, mats: &mut Vec<String>, collision: bool, budget: &mut Budget) -> Result<Mesh, String> {
    let mut m = Mesh::default();
    let mut hull: Vec<[V3; 3]> = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(l) = lines.next() {
        if l != "triangles" {
            continue;
        }
        loop {
            let Some(mat) = lines.next() else { break };
            if mat == "end" || mat.is_empty() {
                break;
            }
            let mi = if collision { 0 } else { mat_index(mats, mat)? };
            let mut c = [([0.0; 3], [0.0; 3], [0.0; 2]); 3];
            for k in 0..3 {
                let row = lines.next().ok_or("the SMD ends inside a triangle")?;
                let x: Vec<f64> = row.split_whitespace().skip(1).take(8).filter_map(|t| t.parse().ok()).filter(|x: &f64| x.is_finite()).collect();
                if x.len() < 8 {
                    return Err(format!("cannot read SMD vertex `{}`", row.chars().take(60).collect::<String>()));
                }
                budget.vert()?;
                c[k] = (f.point([x[0], x[1], x[2]]), f.normal([x[3], x[4], x[5]]), [x[6], 1.0 - x[7]]);
            }
            budget.tris(1)?;
            if collision {
                hull.push(c.map(|x| x.0));
                continue;
            }
            m.uv |= c.iter().any(|x| x.2 != [0.0, 1.0]);
            m.tris.push(MTri { mat: mi, p: c.map(|x| x.0), n: c.map(|x| x.1), uv: c.map(|x| x.2) });
        }
        break;
    }
    if collision {
        m.pieces = joined(hull);
        if m.pieces.len() > MAX_PIECES {
            return Err(format!("more than {MAX_PIECES} collision pieces: join the small ones"));
        }
        if m.pieces.is_empty() {
            return Err("the collision SMD has no triangles".into());
        }
    } else if m.tris.is_empty() {
        return Err("the SMD has no triangles".into());
    }
    Ok(m)
}

fn load_mesh(file: &Path, f: Frame, mats: &mut Vec<String>, collision: bool, budget: &mut Budget) -> Result<Mesh, String> {
    let ext = file.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    if !MODELS.contains(&ext.as_str()) {
        return Err(format!("{}: only .obj and .smd are read", file.display()));
    }
    let text = read_capped(file)?;
    match ext.as_str() {
        "obj" => parse_obj(&text, f, mats, file.parent(), collision, budget),
        _ => parse_smd(&text, f, mats, collision, budget),
    }
}

/// The SMD of `tris` with a normal per corner; `names` are the model's material names.
pub fn reference_smd(tris: &[MTri], names: &[String]) -> String {
    let mut s = tomodel::smd_head();
    for t in tris {
        s.push_str(&names[t.mat]);
        s.push('\n');
        for k in 0..3 {
            s.push_str(&tomodel::smd_vert(t.p[k], t.n[k], t.uv[k]));
        }
    }
    s.push_str("end\n");
    s
}

/// Volume a closed mesh encloses (the size of it, whichever way it is wound).
fn volume(tris: &[[V3; 3]]) -> f64 {
    (tris.iter().map(|t| dot(t[0], cross(t[1], t[2]))).sum::<f64>() / 6.0).abs()
}

/// A collision piece as the game will have it: the convex hull of its points. Also whether the piece itself
/// was convex (it fills its hull).
pub fn hull_piece(tris: &[[V3; 3]]) -> Option<(Vec<[V3; 3]>, bool)> {
    let mut pts: Vec<V3> = Vec::new();
    for p in tris.iter().flatten() {
        if !pts.iter().any(|q| (0..3).all(|k| (q[k] - p[k]).abs() < 1e-4)) {
            pts.push(*p);
        }
        if pts.len() > 4096 {
            return None;
        }
    }
    let h = crate::assist_scene::hull_tris(&pts)?;
    let hull: Vec<[V3; 3]> = h.iter().map(|t| t.map(|i| pts[i])).collect();
    let hv = volume(&hull);
    let convex = hv <= 1e-9 || volume(tris) >= CONVEX_SHARE * hv;
    Some((hull, convex))
}

// ------------------------------------------------------------------------------------------ import

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct MatMaps {
    #[serde(default)]
    pub base_color: Option<String>,
    #[serde(default)]
    pub normal: Option<String>,
    #[serde(default)]
    pub roughness: Option<String>,
    #[serde(default)]
    pub metalness: Option<String>,
    #[serde(default)]
    pub ao: Option<String>,
    #[serde(default)]
    pub arm: Option<String>,
    #[serde(default)]
    pub normal_gl: Option<bool>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub clear: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct LodReq {
    pub file: String,
    pub distance: f64,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ImportReq {
    pub file: String,
    #[serde(default)]
    pub name: Option<String>,
    /// `auto` (one hull round everything), `none`, `objects` (the file's UCX_ pieces) or a file of pieces.
    #[serde(default)]
    pub collision: Option<String>,
    #[serde(default)]
    pub lods: Option<Vec<LodReq>>,
    #[serde(default)]
    pub materials: Option<BTreeMap<String, MatMaps>>,
    #[serde(default)]
    pub scale: Option<f64>,
    /// The map point the file's zero stands for (export_region's origin); remembered for place_imported.
    #[serde(default)]
    pub origin: Option<V3>,
    /// `y` (OBJ as Blender writes it, default for .obj) or `z`.
    #[serde(default)]
    pub up: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    /// Build anew over the model of this name that import_model made for this map, not beside it.
    #[serde(default)]
    pub replace: Option<bool>,
}

const COLLISION_WORDS: [&str; 3] = ["auto", "none", "objects"];

/// Files an import_model request names, with the kinds each may be: the link lets only the assistant folder's.
pub fn input_paths(o: &Map<String, Value>) -> Vec<(String, &'static [&'static str])> {
    let mut out: Vec<(String, &'static [&'static str])> = Vec::new();
    if let Some(f) = o.get("file").and_then(Value::as_str) {
        out.push((f.to_string(), MODELS));
    }
    if let Some(c) = o.get("collision").and_then(Value::as_str).filter(|c| !COLLISION_WORDS.contains(&c.to_ascii_lowercase().as_str())) {
        out.push((c.to_string(), MODELS));
    }
    for l in o.get("lods").and_then(Value::as_array).into_iter().flatten() {
        if let Some(f) = l.get("file").and_then(Value::as_str) {
            out.push((f.to_string(), MODELS));
        }
    }
    for m in o.get("materials").and_then(Value::as_object).into_iter().flat_map(|m| m.values()) {
        for k in ["base_color", "normal", "roughness", "metalness", "ao", "arm"] {
            if let Some(f) = m.get(k).and_then(Value::as_str) {
                out.push((f.to_string(), PICTURES));
            }
        }
    }
    out
}

/// What the import takes from the editor, read on its own thread before the files are.
struct Setup {
    exe: PathBuf,
    game: Option<PathBuf>,
    vfs: Arc<Vfs>,
    root: PathBuf,
    pack: String,
    /// Paths the «Онлайн» room lists, when the map is shared: content of another participant's may be there.
    room: Option<HashSet<String>>,
}

/// A finished model, for the editor to list and answer with.
struct Built {
    reply: Value,
    rel: String,
    root: PathBuf,
    title: String,
    origin: Option<V3>,
}

/// What the build needs: the sources, and the materials still to be made from pictures.
struct Build {
    exe: PathBuf,
    game: Option<PathBuf>,
    src: tomodel::Sources,
    jobs: Vec<crate::content::import::MaterialJob>,
    built: Built,
}

struct Running {
    pending: Option<Pending>,
    out: Arc<Mutex<Option<Result<Built, String>>>>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn clear_of(s: Option<&str>) -> crate::content::import::Clear {
    use crate::content::import::Clear;
    match s.map(str::to_ascii_lowercase).as_deref() {
        Some("cut") => Clear::Cut,
        Some("soft") => Clear::Soft,
        _ => Clear::None,
    }
}

fn setup(world: &World) -> Result<Setup, String> {
    let l = world.get_resource::<crate::app::project::ProjectState>().and_then(|p| p.get()).ok_or("no map is open")?;
    let exe = crate::plainbuild::tool_path(&l, "studiomdl").ok_or(tomodel::NO_STUDIOMDL)?;
    let vfs = lib_vfs(world).ok_or("the game content is not read yet")?;
    let root = vfs.project_root().ok_or("the map has no folder of its own content yet: the person has to save it first")?;
    let map = world.resource::<Editor>().doc.path.clone();
    let pack = crate::content::own_name(&l, &map);
    let room = crate::collab::client::shared().then(|| world.get_resource::<crate::collab::content::Xfer>().map(|x| x.list.keys().map(|k| normalize(k)).collect()).unwrap_or_default());
    Ok(Setup { exe, game: l.game_dir(), vfs, root, pack, room })
}

/// Reads the files and builds the model on a thread of its own; the reply comes when studiomdl is done
/// ([`tick`]). Only the project's settings are taken here.
pub fn import_model(world: &mut World, r: ImportReq, p: Pending) {
    if RUNNING.lock().map(|g| g.is_some()).unwrap_or(true) {
        answer(p, Err("a model is being built already; wait for its reply".into()));
        return;
    }
    let s = match setup(world) {
        Ok(s) => s,
        Err(e) => {
            answer(p, Err(e));
            return;
        }
    };
    let out = Arc::new(Mutex::new(None));
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { pending: Some(p), out: out.clone() });
    std::thread::spawn(move || {
        let r = prepare(&s, r).and_then(|b| {
            crate::wlog!("модель помощника: {}, studiomdl {}", b.built.rel, b.exe.display());
            build(b)
        });
        if let Err(e) = &r {
            crate::wlog!("модель помощника не собрана: {}", e.lines().next().unwrap_or_default());
        }
        *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
        crate::idle::wake();
    });
}

fn answer(p: Pending, r: ActionResult) {
    if let Some(tx) = p.reply {
        let _ = tx.send(r);
    }
}

/// Answers a finished build: the model is listed in the content, its origin remembered.
pub fn tick(world: &mut World) {
    let done = {
        let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        let ready = g.as_ref().is_some_and(|r| r.out.lock().map(|o| o.is_some()).unwrap_or(true));
        if ready { g.take() } else { None }
    };
    let Some(mut run) = done else { return };
    let r = run.out.lock().ok().and_then(|mut o| o.take()).unwrap_or_else(|| Err("the build thread stopped".into()));
    let r = r.map(|b| {
        crate::content::set_title(&b.root, &b.rel, &b.title);
        crate::content::remount(world);
        note_made(&own_dir().join(ORIGINS), &b.root, &b.rel, b.origin);
        b.reply
    });
    if let Some(p) = run.pending.take() {
        answer(p, r);
    }
}

// ------------------------------------------------------------------------------------------ models made here

/// A model import_model made, under its project folder: where its zero stands on the map, when given.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
struct Made {
    #[serde(default)]
    origin: Option<V3>,
}

/// Project folder → model path → what is known of it. Two maps never share an entry, even with a model of the
/// same path.
type Registry = BTreeMap<String, BTreeMap<String, Made>>;

fn project_key(root: &Path) -> String {
    let s = root.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/');
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

fn registry_at(file: &Path) -> Registry {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// A model built anew without an origin loses the one remembered for the model before it.
fn note_made(file: &Path, root: &Path, rel: &str, origin: Option<V3>) {
    let mut m = registry_at(file);
    m.entry(project_key(root)).or_default().insert(normalize(rel), Made { origin });
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(t) = serde_json::to_string_pretty(&m) {
        let _ = crate::doc::write_atomic(file, &t, None);
    }
}

fn made_in<'a>(reg: &'a Registry, root: &Path, rel: &str) -> Option<&'a Made> {
    reg.get(&project_key(root))?.get(&normalize(rel))
}

fn remembered(world: &World, rel: &str) -> Option<V3> {
    let root = lib_vfs(world)?.project_root()?;
    made_in(&registry_at(&own_dir().join(ORIGINS)), &root, rel)?.origin
}

/// Whether any file of model `name` is there already: in the project folder, in any content the editor reads
/// (the game, the map's pack, the library), or in the «Онлайн» room.
fn name_taken(s: &Setup, name: &str, mat_names: &[String]) -> bool {
    let stem = normalize(&format!("models/{}/{name}", s.pack));
    let (files, mats) = (format!("{stem}."), format!("materials/{stem}/"));
    tomodel::taken_in_root(&s.root, &s.pack, name)
        || tomodel::MODEL_PARTS.iter().any(|p| s.vfs.exists(&format!("{stem}.{p}")))
        || mat_names.iter().any(|m| s.vfs.exists(&format!("{mats}{m}.vmt")))
        || s.room.as_ref().is_some_and(|room| room.iter().any(|p| p.starts_with(&files) || p.starts_with(&mats)))
}

/// A short mark of this editor and moment: in «Онлайн» two people may take the next number at once.
fn short_tag() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let x = (t ^ ((std::process::id() as u64) << 32) ^ N.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9e37_79b9_7f4a_7c15)).wrapping_mul(0xff51_afd7_ed55_8ccd);
    format!("{:04x}", (x >> 48) & 0xffff)
}

/// The model's name, and whether it takes the place of the model already there.
fn pick_name(s: &Setup, base: &str, replace: bool, reg: &Registry, mat_names: &[String]) -> Result<(String, bool), String> {
    let rel = tomodel::model_rel(&s.pack, base);
    if replace && s.root.join(&rel).is_file() {
        if made_in(reg, &s.root, &rel).is_none() {
            return Err(format!("replace: {rel} was not made by import_model for this map; give another name"));
        }
        return Ok((base.to_string(), true));
    }
    let busy = |n: &str| name_taken(s, n, mat_names);
    if s.room.is_some() && busy(base) {
        for _ in 0..32 {
            let n = format!("{base}_{}", short_tag());
            if !busy(&n) {
                return Ok((n, false));
            }
        }
    }
    Ok((tomodel::free_name_with(base, &busy), false))
}

fn prepare(s: &Setup, r: ImportReq) -> Result<Build, String> {
    let (root, pack, vfs) = (&s.root, &s.pack, &s.vfs);
    let file = PathBuf::from(&r.file);
    let ext = file.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
    let y_up = match r.up.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("z") => false,
        Some("y") => true,
        None => ext == "obj",
        Some(u) => return Err(format!("up: `{u}` is not y or z")),
    };
    let scale = r.scale.unwrap_or(1.0);
    if !(scale.is_finite() && scale > 0.0) {
        return Err("scale must be above 0".into());
    }
    if let Some(o) = r.origin {
        on_map(o, "origin")?;
    }
    let req_surface = r.surface.as_deref().map(tomodel::surface_name).transpose()?;
    let lod_reqs = r.lods.clone().unwrap_or_default();
    if lod_reqs.len() > MAX_LODS {
        return Err(format!("{} lods: at most {MAX_LODS}", lod_reqs.len()));
    }
    let frame = Frame { y_up, scale };
    let mut budget = Budget::default();
    let mut mats: Vec<String> = Vec::new();
    let mut mesh = load_mesh(&file, frame, &mut mats, false, &mut budget)?;
    let mut warnings: Vec<String> = std::mem::take(&mut mesh.notes);
    let tris = mesh.tris.len();
    if tris > tomodel::MAX_TRIS {
        return Err(format!("{tris} triangles: one model takes at most {}; simplify it (Decimate) or split it", tomodel::MAX_TRIS));
    }
    let mut lods: Vec<(f64, Vec<MTri>)> = Vec::new();
    for lod in &lod_reqs {
        if !(lod.distance.is_finite() && lod.distance > 0.0) {
            return Err("lods: distance must be above 0".into());
        }
        let l = load_mesh(Path::new(&lod.file), frame, &mut mats, false, &mut budget)?;
        if l.tris.len() > tomodel::MAX_TRIS {
            return Err(format!("lod {}: {} triangles, at most {}", lod.file, l.tris.len(), tomodel::MAX_TRIS));
        }
        for (k, x) in l.mtl {
            mesh.mtl.entry(k).or_insert(x);
        }
        warnings.extend(l.notes);
        lods.push((lod.distance, l.tris));
    }
    lods.sort_by(|a, b| a.0.total_cmp(&b.0));
    if tris > MANY_TRIS {
        warnings.push(format!("{tris} triangles: heavy for a prop; add lods or simplify"));
    }
    if !mesh.uv {
        warnings.push("no texture coordinates (UV) in the file: the textures will be stretched; unwrap the model in Blender".into());
    }
    let (lo, hi) = bounds(mesh.tris.iter().flat_map(|t| t.p.iter().copied())).ok_or("the model is empty")?;
    let size = sub(hi, lo);
    if size.iter().any(|s| *s > 8192.0) || size.iter().all(|s| *s < 2.0) {
        warnings.push(format!("the model is {} x {} x {} units: check the scale (Blender export with global_scale {:.4} from metres)", r2(size[0]), r2(size[1]), r2(size[2]), 1.0 / INCH));
    }
    // collision
    let mode = r.collision.clone().unwrap_or_else(|| if mesh.pieces.is_empty() { "auto".into() } else { "objects".into() });
    let mode = if COLLISION_WORDS.contains(&mode.to_ascii_lowercase().as_str()) { mode.to_ascii_lowercase() } else { mode };
    let pieces: Vec<Vec<[V3; 3]>> = match mode.as_str() {
        "none" => {
            warnings.push("no collision: players and bullets go through the model".into());
            Vec::new()
        }
        "auto" => vec![mesh.tris.iter().map(|t| t.p).collect()],
        "objects" => {
            if mesh.pieces.is_empty() {
                return Err("collision `objects`: the file has no UCX_ / COL_ objects".into());
            }
            std::mem::take(&mut mesh.pieces)
        }
        _ => {
            let mut scratch = Vec::new();
            let c = load_mesh(Path::new(&mode), frame, &mut scratch, true, &mut budget)?;
            warnings.extend(c.notes);
            c.pieces
        }
    };
    let mut hulls: Vec<Vec<[V3; 3]>> = Vec::new();
    for (i, piece) in pieces.iter().enumerate() {
        match hull_piece(piece) {
            Some((h, convex)) => {
                if !convex && mode == "auto" {
                    warnings.push("collision is one convex hull round the whole model: openings and hollows are filled; model UCX_ pieces where players should get in".into());
                } else if !convex {
                    warnings.push(format!("collision piece {} is not convex: the game fills it in; split it into convex UCX_ pieces", i + 1));
                }
                hulls.push(h);
            }
            None if mode == "auto" => {
                // too many points for the hull: the model's box
                let c: Vec<V3> = (0..8).map(|k| [if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }]).collect();
                hulls.push(box_polys(&c, "").iter().flat_map(|p| [[p.p[0], p.p[1], p.p[2]], [p.p[0], p.p[2], p.p[3]]]).collect());
                warnings.push("collision is the model's box: too many points for a hull; model UCX_ pieces for a closer one".into());
            }
            None => warnings.push(format!("collision piece {} is flat or has over 4096 points and was left out", i + 1)),
        }
    }
    if hulls.len() > tomodel::MANY_PIECES {
        warnings.push(format!("{} collision pieces: heavy for the game", hulls.len()));
    }
    if hulls.is_empty() && mode != "none" {
        warnings.push("no collision was made".into());
    }
    // the name
    let typed = r.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let base = crate::content::import::slug(typed.unwrap_or_else(|| file.file_stem().and_then(|s| s.to_str()).unwrap_or("model")));
    // room for `_` and a mark of four
    let room = tomodel::MAX_MODELNAME.saturating_sub(pack.len() + "/.mdl".len() + 5);
    let base: String = base.chars().take(room.max(4)).collect::<String>().trim_end_matches('_').to_string();
    let base = if base.is_empty() { "model".to_string() } else { base };
    let names = tomodel::smd_names(&mats);
    let (name, replace) = pick_name(s, &base, r.replace.unwrap_or(false), &registry_at(&own_dir().join(ORIGINS)), &names)?;
    let rel = tomodel::model_rel(pack, &name);
    let cd = format!("models/{pack}/{name}/");
    // materials: pictures given or named by the MTL, else the game's material of that name
    let read = |m: &str| vfs.read(&format!("materials/{}.vmt", normalize(m))).map(|b| String::from_utf8_lossy(&b).into_owned());
    let given = r.materials.clone().unwrap_or_default();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut jobs = Vec::new();
    let mut surface = req_surface.clone();
    let mut mat_out: Vec<Value> = Vec::new();
    for (i, m) in mats.iter().enumerate() {
        let own = format!("{cd}{}", names[i]);
        let maps = given.iter().find(|(k, _)| k.eq_ignore_ascii_case(m) || k.eq_ignore_ascii_case(&names[i])).map(|(_, v)| v.clone());
        let from_mtl = mesh.mtl.iter().find(|(k, _)| k.eq_ignore_ascii_case(m)).map(|(_, v)| v.clone()).unwrap_or_default();
        let base_pic = maps.as_ref().and_then(|x| x.base_color.clone()).map(PathBuf::from).or_else(|| from_mtl.0.clone().filter(|p| crate::assist::in_own_dir(p)));
        if let Some(pic) = base_pic {
            let mm = maps.clone().unwrap_or_default();
            let pb = |s: &Option<String>| s.as_ref().map(PathBuf::from);
            let normal = pb(&mm.normal).or_else(|| from_mtl.1.clone().filter(|p| crate::assist::in_own_dir(p)));
            let set = crate::content::import::TexMaps { normal, roughness: pb(&mm.roughness), ao: pb(&mm.ao), height: None, metal: pb(&mm.metalness), arm: pb(&mm.arm), normal_gl: mm.normal_gl.unwrap_or(true) };
            let surf = match mm.surface.as_deref() {
                Some(x) => tomodel::surface_name(x).map_err(|e| format!("materials.{m}: {e}"))?,
                None => req_surface.clone().unwrap_or_else(|| "default".into()),
            };
            if surface.is_none() && i == 0 {
                surface = Some(surf.clone());
            }
            jobs.push(crate::content::import::MaterialJob {
                image: pic,
                material: own.clone(),
                usage: crate::content::import::Use::Wall,
                second: None,
                surface: surf,
                clear: clear_of(mm.clear.as_deref()),
                glow: false,
                relief: None,
                shiny: false,
                grain: false,
                motion: crate::content::import::Motion::Still,
                sides: Vec::new(),
                anim: None,
                copy: None,
                set: (!set.is_empty()).then_some(set),
                preserve_from: None,
            });
            mat_out.push(json!({"name": m, "model_material": own, "from": "pictures"}));
            continue;
        }
        let src = read(m).and_then(|t| tomodel::read_vmt(&t, &read, 0));
        if src.is_none() {
            warnings.push(format!("material `{m}` has no pictures and no game material of that name: it will show as missing; give materials.{m}.base_color"));
        }
        if surface.is_none() {
            surface = src.as_ref().and_then(|v| v.get("$surfaceprop")).and_then(|x| tomodel::surface_name(x).ok());
        }
        let pbr = src.as_ref().and_then(|v| v.dx12.as_ref()).and_then(|f| read(f)).and_then(|t| tomodel::read_vmt(&t, &read, 0)).and_then(|v| tomodel::model_pbr_vmt(&v));
        let pbr_name = pbr.as_ref().map(|_| format!("{own}_pbr"));
        files.push((format!("materials/{own}.vmt"), tomodel::model_vmt(m, src.as_ref(), pbr_name.as_deref()).into_bytes()));
        if let Some(t) = pbr {
            files.push((format!("materials/{own}_pbr.vmt"), t.into_bytes()));
        }
        mat_out.push(json!({"name": m, "model_material": own, "from": if src.is_some() { "game material" } else { "missing" }}));
    }
    let surface = surface.unwrap_or_else(|| "default".into());
    let mut smds = vec![("ref.smd".to_string(), reference_smd(&mesh.tris, &names))];
    let main = mesh.tris.first().map(|t| t.mat).unwrap_or(0);
    let phy = !hulls.is_empty();
    if phy {
        smds.push(("phys.smd".to_string(), tomodel::physics_smd(&hulls, &names[main])));
    }
    let mut qc = tomodel::qc(&format!("{pack}/{name}.mdl"), &cd, &surface, phy.then_some(hulls.len()));
    for (k, (d, t)) in lods.iter().enumerate() {
        let f = format!("lod{}.smd", k + 1);
        smds.push((f.clone(), reference_smd(t, &names)));
        let _ = write!(qc, "$lod {}\n{{\n\treplacemodel \"ref.smd\" \"{f}\"\n}}\n", d.round().max(1.0));
    }
    let title = typed.map(str::to_string).unwrap_or_else(|| name.clone());
    let reply = json!({
        "model": rel,
        "name": name,
        "replaced": replace,
        "min": r2v(lo),
        "max": r2v(hi),
        "size": r2v(size),
        "triangles": tris,
        "lods": lods.iter().map(|(d, t)| json!({"distance": d, "triangles": t.len()})).collect::<Vec<_>>(),
        "materials": mat_out,
        "collision": {"mode": mode, "pieces": hulls.len()},
        "surface": surface,
        "origin": r.origin,
        "warnings": warnings,
        "studiomdl": s.exe.display().to_string(),
    });
    Ok(Build {
        exe: s.exe.clone(),
        game: s.game.clone(),
        src: tomodel::Sources { files, smds, qc, stem: format!("models/{pack}/{name}"), phy, root: root.clone(), replace },
        jobs,
        built: Built { reply, rel, root: root.clone(), title, origin: r.origin },
    })
}

/// A folder of ours for the materials made from pictures before they join the model.
fn scratch() -> Result<PathBuf, String> {
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join("rh_blend").join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    Ok(d)
}

/// Materials made from pictures as the texture import makes them, turned into a model's (VertexLitGeneric,
/// PBR_Model); then studiomdl.
fn build(mut b: Build) -> Result<Built, String> {
    if !b.jobs.is_empty() {
        let dir = scratch()?;
        let made = (|| -> Result<(), String> {
            for job in &b.jobs {
                let written = crate::content::import::make_material(&dir, job).map_err(|e| format!("material {}: {e}", job.material))?;
                let read = |m: &str| std::fs::read_to_string(dir.join(format!("materials/{}.vmt", normalize(m)))).ok();
                let main_rel = format!("materials/{}.vmt", job.material);
                let src = read(&job.material).and_then(|t| tomodel::read_vmt(&t, &read, 0));
                let pbr = src.as_ref().and_then(|v| v.dx12.clone()).and_then(|f| read(&f).and_then(|t| tomodel::read_vmt(&t, &read, 0)).and_then(|v| tomodel::model_pbr_vmt(&v)).map(|t| (f, t)));
                for rel in written.iter().filter(|r| r.starts_with("materials/")) {
                    let n = normalize(rel);
                    if n == normalize(&main_rel) {
                        let text = tomodel::model_vmt(&job.material, src.as_ref(), pbr.as_ref().map(|(f, _)| f.as_str()));
                        b.src.files.push((rel.clone(), text.into_bytes()));
                    } else if let Some((_, t)) = pbr.as_ref().filter(|(f, _)| n == normalize(&format!("materials/{f}.vmt"))) {
                        b.src.files.push((rel.clone(), t.clone().into_bytes()));
                    } else if n.ends_with(".vmt") {
                        // a brush companion the model has no use for
                        continue;
                    } else {
                        let bytes = std::fs::read(dir.join(rel)).map_err(|e| format!("{rel}: {e}"))?;
                        b.src.files.push((rel.clone(), bytes));
                    }
                }
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&dir);
        made?;
    }
    let log: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = log.clone();
    let r = tomodel::studiomdl(&b.exe, &b.src, b.game.as_deref(), &move |l| {
        if let Ok(mut v) = sink.lock() {
            v.push(l);
        }
    });
    match r {
        Ok(_) => Ok(b.built),
        Err(e) => {
            let lines = log.lock().map(|v| v.clone()).unwrap_or_default();
            let tail: Vec<&str> = lines.iter().rev().take(40).rev().map(String::as_str).collect();
            Err(format!("the model was not built: {e}\nstudiomdl log (last lines):\n{}", tail.join("\n")))
        }
    }
}

// ------------------------------------------------------------------------------------------ on the map

/// `models/….mdl` as given, or the name import_model gave (looked up in the map's own models).
fn resolve(world: &World, name: &str) -> Result<String, String> {
    let n = normalize(name.trim());
    let rel = if n.ends_with(".mdl") {
        if n.starts_with("models/") { n } else { format!("models/{n}") }
    } else {
        let l = world.get_resource::<crate::app::project::ProjectState>().and_then(|p| p.get()).ok_or("no map is open")?;
        let pack = crate::content::own_name(&l, &world.resource::<Editor>().doc.path);
        tomodel::model_rel(&pack, &crate::content::import::slug(&n))
    };
    if !crate::vfs::safe_rel(&rel) {
        return Err(format!("`{name}` is not a model path"));
    }
    let vfs = lib_vfs(world).ok_or("the game content is not read yet")?;
    if !vfs.exists(&rel) {
        return Err(format!("no model {rel} in the content; import_model gives the name"));
    }
    Ok(rel)
}

fn has_phy(world: &World, rel: &str) -> bool {
    lib_vfs(world).is_some_and(|v| v.exists(&format!("{}.phy", rel.trim_end_matches(".mdl"))))
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct PlaceReq {
    pub name: String,
    #[serde(default)]
    pub pos: Option<V3>,
    #[serde(default)]
    pub angles: Option<V3>,
    /// static (default), dynamic or physics.
    #[serde(default)]
    pub kind: Option<String>,
}

pub fn place_imported(world: &mut World, r: PlaceReq) -> ActionResult {
    let rel = resolve(world, &r.name)?;
    let pos = r.pos.or_else(|| remembered(world, &rel)).ok_or("give pos: this model has no remembered origin (import_model without origin)")?;
    on_map(pos, "pos")?;
    let phy = has_phy(world, &rel);
    let wanted = match r.kind.as_deref().unwrap_or("static") {
        "static" => "prop_static",
        "dynamic" => "prop_dynamic",
        "physics" if phy => "prop_physics",
        "physics" => return Err("a physics prop needs collision: import the model with collision".into()),
        k => return Err(format!("kind `{k}`: static, dynamic or physics")),
    };
    // a model the build would throw out as prop_static is refused here, before the map changes
    let class = crate::actions::prop_class(world, &rel, Some(wanted))?;
    let a = r.angles.unwrap_or([0.0; 3]);
    if a.iter().any(|x| !x.is_finite() || x.abs() > 1e6) {
        return Err("angles: [pitch, yaw, roll] in degrees".into());
    }
    let mut e = crate::editor::new_prop(&class, &rel, [pos[0] as f32, pos[1] as f32, pos[2] as f32], [a[0] as f32, a[1] as f32, a[2] as f32], 0);
    if !phy {
        e.set("solid", "0");
    }
    let id = world.resource_mut::<Editor>().doc.alloc_id();
    e.set("id", id.to_string());
    crate::assist_edit::publishing(world, |w| crate::editor::apply_mixed(w, "Поставить модель", vec![(id, Some(e))], Vec::new()))?;
    world.resource_mut::<Selection>().ids = [id].into_iter().collect();
    Ok(json!({"id": id, "model": rel, "class": class, "pos": pos, "angles": a, "collision": phy}))
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ReplaceReq {
    pub ids: Vec<u64>,
    pub name: String,
    #[serde(default)]
    pub pos: Option<V3>,
    /// Keep the blocks beside the model for «Вернуть блоки» (default true).
    #[serde(default)]
    pub keep_blocks: Option<bool>,
}

/// Brush entities whose blocks may become a model: ones that only show or only stand.
const PLAIN_OWNERS: &[&str] = &["func_detail", "func_brush", "func_illusionary", "func_lod"];

/// Whether block `id` of a brush entity with keys `kv` and outputs `conn` may be swapped for a model: a door,
/// a button, a trigger or anything named or wired works in game, and a static model would not.
pub fn plain_owner(id: u64, kv: &[(String, String)], conn: &str) -> Result<(), String> {
    let get = |k: &str| kv.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty());
    let class = get("classname").unwrap_or("").to_ascii_lowercase();
    if !PLAIN_OWNERS.contains(&class.as_str()) {
        return Err(format!("{id} is a block of a {class} (a door, button, trigger or other working part): only world blocks and plain details become a model"));
    }
    if class != "func_detail" && (get("targetname").is_some() || get("parentname").is_some() || conn.contains('"')) {
        return Err(format!("{id} is a block of a {class} that is named or wired to other things: the game may switch or move it, a model cannot be"));
    }
    Ok(())
}

/// The class a model may take blocks' place as: one made for physics only is refused.
fn replace_class(class: &str, rel: &str) -> Result<&'static str, String> {
    match class {
        "prop_static" => Ok("prop_static"),
        "prop_dynamic" => Ok("prop_dynamic"),
        _ => Err(format!("{rel} is a physics model: it cannot stand in place of blocks; place it with place_imported kind physics")),
    }
}

pub fn replace_with_model(world: &mut World, r: ReplaceReq) -> ActionResult {
    let rel = resolve(world, &r.name)?;
    let solids: Vec<(u64, String, SolidOwner)> = {
        let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
        let want: HashSet<u64> = r.ids.iter().copied().collect();
        let mut out = Vec::new();
        for (sid, o) in ed.doc.solids() {
            if want.contains(&sid) || o.entity().is_some_and(|e| want.contains(&e)) {
                let t = ed.doc.solid(sid).unwrap_or_default();
                if crate::brushedit::has_disp(t) {
                    return Err(format!("{sid} is ground with relief: it cannot be replaced by a model"));
                }
                if o.entity().is_some() {
                    plain_owner(sid, &ed.doc.owner_kv(o).unwrap_or_default(), &ed.doc.owner_conn(o))?;
                }
                out.push((sid, t.to_string(), o.clone()));
            }
        }
        out
    };
    if solids.is_empty() {
        return Err("none of these ids is a block on the map".into());
    }
    let class = replace_class(&crate::actions::prop_class(world, &rel, None)?, &rel)?;
    let pos = match r.pos.or_else(|| remembered(world, &rel)) {
        Some(p) => p,
        None => {
            let blocks: Vec<tomodel::Block> = solids.iter().filter_map(|(_, t, _)| tomodel::block_of(t)).collect();
            tomodel::anchor(&blocks)
        }
    };
    on_map(pos, "pos")?;
    // «Онлайн»: the blocks and their owners are checked before anything is written; what the change pulls in on
    // the way (decals, paint, doors) when it is applied
    let gone: Vec<(u64, Option<String>, SolidOwner)> = solids.iter().map(|(id, _, o)| (*id, None, o.clone())).collect();
    crate::assist_scene::refuse_held_changes(world, &[], &gone)?;
    let keep = r.keep_blocks.unwrap_or(true);
    let ids: Vec<u64> = solids.iter().map(|(id, _, _)| *id).collect();
    let root = match keep {
        true => {
            let root = lib_vfs(world).and_then(|v| v.project_root()).ok_or("the map has no folder of its own content")?;
            if tomodel::blocks_file(&root, &rel).is_some_and(|f| f.exists()) {
                return Err("this model already keeps the blocks of an earlier replacement: import the model again under another name, or pass keep_blocks=false (the blocks are then only in undo)".into());
            }
            Some(root)
        }
        false => None,
    };
    let mut e = crate::editor::new_prop(class, &rel, [pos[0] as f32, pos[1] as f32, pos[2] as f32], [0.0; 3], 0);
    if !has_phy(world, &rel) {
        e.set("solid", "0");
    }
    let kept = root.as_deref().map(|root| (pos, root, rel.as_str()));
    let (id, decals) = crate::assist_edit::publishing(world, |w| tomodel::keep_and_swap(w, "Блоки → модель", e, &solids, kept))?;
    Ok(json!({"id": id, "model": rel, "class": class, "pos": pos, "removed": ids, "kept_blocks": keep, "decals_removed": decals}))
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct InfoReq {
    pub name: String,
}

pub fn model_info(world: &mut World, r: InfoReq) -> ActionResult {
    let rel = resolve(world, &r.name)?;
    let vfs = lib_vfs(world).ok_or("the game content is not read yet")?;
    let d = crate::model::load(&vfs, &rel).map_err(|e| match e {
        crate::model::ModelError::Missing(what) => format!("{rel}: {what} is missing"),
        crate::model::ModelError::Parse(why) => format!("{rel}: {why}"),
    })?;
    // the VVD's points, in the map's axes for a static prop
    let (lo, hi) = bounds(d.meshes.iter().flat_map(|m| m.pos.iter()).map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])).unwrap_or(([0.0; 3], [0.0; 3]));
    let phy = has_phy(world, &rel);
    let root = vfs.project_root();
    Ok(json!({
        "model": rel,
        "min": r2v(lo),
        "max": r2v(hi),
        "size": r2v(sub(hi, lo)),
        "triangles": d.tris,
        "materials": d.textures.iter().map(|(n, c)| json!({"name": n, "paths": c})).collect::<Vec<_>>(),
        "collision": phy,
        "lods": d.lods,
        "static_prop": d.static_prop,
        "skins": d.skins,
        "origin": remembered(world, &rel),
        "own": root.as_deref().is_some_and(|r| r.join(&rel).is_file()),
        "blocks_kept": tomodel::has_blocks(root.as_deref(), &rel),
    }))
}

// ------------------------------------------------------------------------------------------ the tools list

pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let v3 = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let ids = json!({"type": "array", "items": {"type": "integer"}});
    let maps = json!({"type": "object", "additionalProperties": false, "properties": {
        "base_color": {"type": "string", "description": "Picture (png/jpg/tga/bmp/vtf) in the assistant folder."},
        "normal": {"type": "string"}, "roughness": {"type": "string"}, "metalness": {"type": "string"}, "ao": {"type": "string"},
        "arm": {"type": "string", "description": "AO/roughness/metalness packed in R/G/B."},
        "normal_gl": {"type": "boolean", "description": "Normal map is OpenGL (Y up, Blender's), default true."},
        "surface": {"type": "string", "description": "Surface for sounds and impacts, one name: concrete, wood, metal, dirt, glass, …"},
        "clear": {"type": "string", "enum": ["none", "cut", "soft"], "description": "Transparency: cut = sharp holes (leaves, grates), soft = see-through (glass)."},
    }});
    vec![
        (
            "export_region",
            "Write a region of the map as OBJ + MTL into the assistant folder for Blender: blocks (visible sides, with materials and texture coordinates), ground faces, and things as boxes of their size. Give a box (min, max) or ids, and margin (default 256 units) for the surroundings. Units are map units (1 = 1 inch); points are written about `origin` (bottom middle of the box) with OBJ Y up, so Blender's default OBJ import gives map axes. The reply has the path, origin, the exact Blender import and export lines (global_scale 0.0254: Blender works in metres), object names (block_<id>, ground_<brush>_<side>, thing_<id>; sel_ in front of the ids asked for), materials and their pictures as PNG.",
            json!({"type": "object", "properties": {
                "min": v3, "max": v3, "ids": ids,
                "margin": {"type": "number", "description": "Surroundings round the box, units (0..8192, default 256)."},
                "format": {"type": "string", "enum": ["obj"]},
                "textures": {"type": "boolean", "description": "Write the materials' pictures as PNG beside the file (default true)."},
            }, "required": []}),
        ),
        (
            "import_model",
            "Build a model (MDL) from an OBJ or SMD file in the assistant folder with the editor's own model compiler (studiomdl, as «Превратить в модель») and put it into the map's own content with its materials. OBJ is read Y up (Blender's export with forward -Z, up Y, global_scale 39.37 from metres), SMD Z up; scale multiplies. The file's zero becomes the model's origin; give `origin` (export_region's) and place_imported puts it back where it was made. Collision: `auto` one convex hull round everything (default without pieces), `objects` the file's UCX_ / COL_ objects as convex pieces (default when there are any), `none`, or an OBJ/SMD file of pieces (each object, or each connected part of an SMD, one convex piece). Materials: the file's material names; `materials` gives pictures per name (else the MTL's map_Kd / map_Bump in the assistant folder, else the game material of that name). Files up to 64 MiB. A name already used anywhere gets a free one; replace=true builds over a model import_model made for this map under that name. Replies when the build is done: model path and name, size, triangles, materials, collision, lods, warnings (heavy, no collision, not convex, no UV, missing material, odd scale); on failure the compiler's log.",
            json!({"type": "object", "properties": {
                "file": {"type": "string", "description": "OBJ or SMD in the assistant folder."},
                "name": {"type": "string", "description": "Model name (latin letters, digits, _); a free one is picked when taken."},
                "replace": {"type": "boolean", "description": "Build over the model of this name that import_model made for this map (default false)."},
                "collision": {"type": "string", "description": "auto | objects | none | path of an OBJ/SMD of convex pieces."},
                "lods": {"type": "array", "maxItems": MAX_LODS, "items": {"type": "object", "additionalProperties": false, "properties": {
                    "file": {"type": "string"}, "distance": {"type": "number", "description": "Switch distance, units."}}, "required": ["file", "distance"]}},
                "materials": {"type": "object", "additionalProperties": maps},
                "scale": {"type": "number", "description": "Multiplier for the file's points (default 1: the file is in map units)."},
                "origin": v3,
                "up": {"type": "string", "enum": ["y", "z"], "description": "Up axis of the file: y (OBJ default), z (SMD default)."},
                "surface": {"type": "string", "description": "Surface of the whole model (sounds, impacts), one name."},
            }, "required": ["file"]}),
        ),
        (
            "place_imported",
            "Put a model on the map as one undo step and return its id. name: the name import_model gave, or a models/….mdl path. pos: map point; without it the origin given to import_model. kind: static (default; refused for a model made for physics or animation), dynamic or physics (needs collision).",
            json!({"type": "object", "properties": {
                "name": {"type": "string"}, "pos": v3,
                "angles": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "[pitch, yaw, roll] degrees."},
                "kind": {"type": "string", "enum": ["static", "dynamic", "physics"]},
            }, "required": ["name"]}),
        ),
        (
            "replace_with_model",
            "Replace blocks by a model in one undo step: the blocks (ids; a brush entity id stands for its blocks) are removed from the map and, with keep_blocks (default true), kept beside the model so «Вернуть блоки» in its card puts them back; decals lying only on them go too, decals also on other sides keep those. Only world blocks and plain details (func_detail, an unnamed func_brush / func_illusionary) are taken, never doors, buttons, triggers. The model stands at pos, else its remembered origin, else the bottom middle of the blocks; as prop_static, or prop_dynamic when the model is not a static one. Returns the new id.",
            json!({"type": "object", "properties": {
                "ids": ids, "name": {"type": "string"}, "pos": v3, "keep_blocks": {"type": "boolean"},
            }, "required": ["ids", "name"]}),
        ),
        (
            "model_info",
            "What a model is: size and box in its own axes (map units), triangles, materials, whether it has collision and LODs, static prop or not, the remembered origin. name: as import_model gave it, or a models/….mdl path.",
            json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]}),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_text() -> String {
        let side = |id: u32, plane: &str, u: &str, v: &str| {
            format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{id}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"DEV/DEV_MEASUREGENERIC01\"\n\t\t\t\"uaxis\" \"{u}\"\n\t\t\t\"vaxis\" \"{v}\"\n\t\t\t\"rotation\" \"0\"\n\t\t}}\n")
        };
        let (x0, y0, z0, x1, y1, z1) = (100, 200, 0, 164, 264, 64);
        let (ux, vy) = ("[1 0 0 0] 0.25", "[0 -1 0 0] 0.25");
        let (uy, vz) = ("[0 1 0 0] 0.25", "[0 0 -1 0] 0.25");
        let mut s = "\tsolid\n\t{\n\t\t\"id\" \"1\"\n".to_string();
        s += &side(2, &format!("({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})"), ux, vy);
        s += &side(3, &format!("({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})"), ux, vy);
        s += &side(4, &format!("({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})"), uy, vz);
        s += &side(5, &format!("({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})"), uy, vz);
        s += &side(6, &format!("({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})"), ux, vz);
        s += &side(7, &format!("({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})"), ux, vz);
        s += "\t}\n";
        s
    }

    const YUP: Frame = Frame { y_up: true, scale: 1.0 };
    const ZUP: Frame = Frame { y_up: false, scale: 1.0 };

    fn obj(text: &str, f: Frame, mats: &mut Vec<String>) -> Result<Mesh, String> {
        parse_obj(text, f, mats, None, false, &mut Budget::default())
    }

    #[test]
    fn axes_go_out_and_back() {
        let p = [12.0, -34.0, 56.0];
        assert_eq!(from_obj(to_obj(p)), p);
        // map up is OBJ up (Y), map north is OBJ -Z, as Blender's forward -Z / up Y import expects
        assert_eq!(to_obj([0.0, 0.0, 1.0]), [0.0, 1.0, 0.0]);
        assert_eq!(to_obj([0.0, 1.0, 0.0]), [0.0, 0.0, -1.0]);
    }

    #[test]
    fn a_cube_goes_out_and_comes_back_the_same_size_and_place() {
        let polys = block_polys(&cube_text(), &|_| (512, 512));
        assert_eq!(polys.len(), 6);
        for p in &polys {
            // counter-clockwise about the outward normal
            let c = cross(sub(p.p[1], p.p[0]), sub(p.p[2], p.p[0]));
            assert!(dot(c, p.n) > 0.0);
        }
        let (lo, hi) = bounds(polys.iter().flat_map(|p| p.p.iter().copied())).unwrap();
        let origin = origin_of(lo, hi);
        assert_eq!(origin, [132.0, 232.0, 0.0]);
        let text = write_obj(&[Part { name: "sel_block_1".into(), polys }], origin, "x.mtl");
        assert!(text.contains("o sel_block_1") && text.contains("usemtl DEV/DEV_MEASUREGENERIC01"));
        let mut mats = Vec::new();
        let m = obj(&text, YUP, &mut mats).unwrap();
        assert_eq!(m.tris.len(), 12);
        assert!(m.uv);
        assert_eq!(mats, vec!["DEV/DEV_MEASUREGENERIC01".to_string()]);
        let (a, b) = bounds(m.tris.iter().flat_map(|t| t.p.iter().copied())).unwrap();
        // about the origin, so placing the model at the origin puts it back
        assert_eq!(r2v(a), [-32.0, -32.0, 0.0]);
        assert_eq!(r2v(b), [32.0, 32.0, 64.0]);
        assert_eq!(r2v([a[0] + origin[0], a[1] + origin[1], a[2] + origin[2]]), lo);
        // the outward normals survive the trip and match the winding
        for t in &m.tris {
            let c = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
            assert!(dot(c, t.n[0]) > 0.0, "{t:?}");
        }
        // texture points come back as the map had them
        let top = m.tris.iter().find(|t| t.n[0][2] > 0.9).unwrap();
        // 64 units at 0.25 units a texel over a 512 picture: half the picture, moved by whole repeats toward 0
        for k in 0..2 {
            let (lo, hi) = top.uv.iter().fold((f64::MAX, f64::MIN), |(a, b), u| (a.min(u[k]), b.max(u[k])));
            assert!((0.0..1.0).contains(&lo) && hi - lo <= 0.5 + 1e-3, "{:?}", top.uv);
        }
        let names = tomodel::smd_names(&mats);
        let smd = reference_smd(&m.tris, &names);
        assert_eq!(smd.lines().filter(|l| *l == names[0]).count(), 12);
    }

    #[test]
    fn obj_forms_and_collision_pieces() {
        let text = "mtllib none.mtl\no Body\nv 0 0 0\nv 10 0 0\nv 10 10 0\nv 0 10 0\nusemtl wood\nf 1 2 3 4\no UCX_Body_1\nv 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf -4 -3 -2\nf -4 -2 -1\nf -4 -1 -3\nf -3 -1 -2\n";
        let mut mats = Vec::new();
        let m = obj(text, Frame { y_up: false, scale: 2.0 }, &mut mats).unwrap();
        assert_eq!(m.tris.len(), 2, "a quad is two triangles");
        assert!(!m.uv, "no vt: no texture points");
        assert_eq!(m.pieces.len(), 1);
        assert_eq!(m.pieces[0].len(), 4);
        assert!(m.tris.iter().any(|t| t.p.contains(&[20.0, 0.0, 0.0])), "scale applies");
        let (h, convex) = hull_piece(&m.pieces[0]).unwrap();
        assert!(convex && h.len() == 4);
        assert!(obj("o UCX_only\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", YUP, &mut mats).is_err());
        assert!(obj("v 0 0\nf 1 2 3\n", YUP, &mut mats).is_err());
    }

    #[test]
    fn a_collision_file_is_pieces_by_object() {
        let tet = |o: f64| format!("v {o} 0 0\nv {} 0 0\nv {o} 1 0\nv {o} 0 1\nf -4 -3 -2\nf -4 -2 -1\nf -4 -1 -3\nf -3 -1 -2\n", o + 1.0);
        // names of their own, no visible mesh: two pieces, not one hull round both
        let text = format!("o UCX_a\n{}o UCX_b\n{}", tet(0.0), tet(10.0));
        let mut mats = Vec::new();
        let m = parse_obj(&text, ZUP, &mut mats, None, true, &mut Budget::default()).unwrap();
        assert_eq!(m.pieces.len(), 2);
        assert!(m.tris.is_empty() && mats.is_empty());
        // any name counts in a collision file, and faces before any object are a piece too
        let text = format!("{}o rock\n{}", tet(0.0), tet(10.0));
        assert_eq!(parse_obj(&text, ZUP, &mut mats, None, true, &mut Budget::default()).unwrap().pieces.len(), 2);
        // without objects, groups split it
        let text = format!("g a\n{}g b\n{}", tet(0.0), tet(10.0));
        assert_eq!(parse_obj(&text, ZUP, &mut mats, None, true, &mut Budget::default()).unwrap().pieces.len(), 2);
        assert!(parse_obj("o x\n", ZUP, &mut mats, None, true, &mut Budget::default()).is_err());
        // an SMD of collision: each connected part a piece
        let mut smd = tomodel::smd_head();
        for o in [0.0, 10.0] {
            for t in [[[o, 0.0, 0.0], [o + 1.0, 0.0, 0.0], [o, 1.0, 0.0]], [[o, 0.0, 0.0], [o, 1.0, 0.0], [o, 0.0, 1.0]]] {
                smd.push_str("rock\n");
                for p in t {
                    smd.push_str(&tomodel::smd_vert(p, [0.0, 0.0, 1.0], [0.0, 0.0]));
                }
            }
        }
        smd.push_str("end\n");
        let c = parse_smd(&smd, ZUP, &mut mats, true, &mut Budget::default()).unwrap();
        assert_eq!(c.pieces.len(), 2);
        assert!(c.pieces.iter().all(|p| p.len() == 2));
    }

    #[test]
    fn a_notched_polygon_is_cut_along_its_outline() {
        // an L: the fan from corner 0 would lay a triangle over the notch
        let l: Vec<V3> = [[0.0, 0.0], [4.0, 0.0], [4.0, 1.0], [1.0, 1.0], [1.0, 4.0], [0.0, 4.0]].iter().map(|p| [p[0], p[1], 0.0]).collect();
        let t = triangulate(&l);
        assert_eq!(t.len(), 4);
        let area: f64 = t.iter().map(|x| cross(sub(l[x[1]], l[x[0]]), sub(l[x[2]], l[x[0]]))[2] / 2.0).sum();
        assert!((area - 7.0).abs() < 1e-9, "the triangles cover the L and nothing else: {area}");
        assert!(t.iter().all(|x| cross(sub(l[x[1]], l[x[0]]), sub(l[x[2]], l[x[0]]))[2] > 0.0), "winding kept");
        // the same L wound the other way, standing on its side
        let r: Vec<V3> = l.iter().rev().map(|p| [p[0], 0.0, p[1]]).collect();
        let area: f64 = triangulate(&r).iter().map(|x| dot(cross(sub(r[x[1]], r[x[0]]), sub(r[x[2]], r[x[0]])), [0.0, 1.0, 0.0]) / 2.0).sum();
        assert!((area - 7.0).abs() < 1e-9, "{area}");
        let mut mats = Vec::new();
        let m = obj("v 0 0 0\nv 4 0 0\nv 4 1 0\nv 1 1 0\nv 1 4 0\nv 0 4 0\nf 1 2 3 4 5 6\n", ZUP, &mut mats).unwrap();
        assert_eq!(m.tris.len(), 4);
    }

    #[test]
    fn smoothing_groups_share_normals_without_vn() {
        // two faces at a right angle along x
        let text = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nv 1 0 -1\nv 0 0 -1\n";
        let mut mats = Vec::new();
        let flat = obj(&format!("{text}s off\nf 1 2 3 4\nf 6 5 2 1\n"), ZUP, &mut mats).unwrap();
        let soft = obj(&format!("{text}s 1\nf 1 2 3 4\nf 6 5 2 1\n"), ZUP, &mut mats).unwrap();
        let at = |m: &Mesh, p: V3| m.tris.iter().flat_map(|t| (0..3).filter(move |k| t.p[*k] == p).map(move |k| t.n[k])).collect::<Vec<V3>>();
        // flat: the shared corner has the two faces' own normals
        assert!(at(&flat, [0.0, 0.0, 0.0]).iter().any(|n| n[2] > 0.99));
        // smooth: one normal between them, the same on every triangle there
        let shared = at(&soft, [0.0, 0.0, 0.0]);
        assert!(shared.len() >= 2 && shared.iter().all(|n| *n == shared[0]), "{shared:?}");
        assert!(shared[0][2] > 0.1 && shared[0][1] < -0.1 && (dot(shared[0], shared[0]) - 1.0).abs() < 1e-9, "{shared:?}");
        // a corner only one face has keeps that face's normal
        assert!(at(&soft, [1.0, 1.0, 0.0]).iter().all(|n| n[2] > 0.99));
    }

    #[test]
    fn reading_stops_at_the_ceilings() {
        let mut mats = Vec::new();
        let mut b = Budget { verts: MAX_READ_VERTS, tris: 0 };
        assert!(parse_obj("v 0 0 0\n", ZUP, &mut mats, None, false, &mut b).unwrap_err().contains("vertices"));
        let mut b = Budget { verts: 0, tris: MAX_READ_TRIS };
        assert!(parse_obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", ZUP, &mut mats, None, false, &mut b).unwrap_err().contains("triangles"));
        let big: String = (0..300).map(|_| " 1").collect();
        assert!(obj(&format!("v 0 0 0\nf{big}\n"), ZUP, &mut mats).unwrap_err().contains("corners"));
        let many: String = (0..40).map(|i| format!("usemtl m{i}\nf 1 2 3\n")).collect();
        assert!(obj(&format!("v 0 0 0\nv 1 0 0\nv 0 1 0\n{many}"), ZUP, &mut Vec::new()).unwrap_err().contains("materials"));
        let pieces: String = (0..=MAX_PIECES).map(|i| format!("o UCX_{i}\nf 1 2 3\n")).collect();
        assert!(obj(&format!("v 0 0 0\nv 1 0 0\nv 0 1 0\n{pieces}"), ZUP, &mut Vec::new()).unwrap_err().contains("pieces"));
        // the budget runs over the files of one import together
        let mut b = Budget::default();
        b.tris(MAX_READ_TRIS - 1).unwrap();
        assert!(parse_smd(&format!("{}rock\n{}{}{}end\n", tomodel::smd_head(), tomodel::smd_vert([0.0; 3], [0.0; 3], [0.0; 2]), tomodel::smd_vert([1.0, 0.0, 0.0], [0.0; 3], [0.0; 2]), tomodel::smd_vert([0.0, 1.0, 0.0], [0.0; 3], [0.0; 2])), ZUP, &mut Vec::new(), false, &mut b).is_ok());
        assert!(b.tris(1).is_err());
    }

    #[test]
    fn material_names_cannot_break_the_files() {
        let mut mats = Vec::new();
        let e = obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl a\"b\nf 1 2 3\n", ZUP, &mut mats).unwrap_err();
        assert!(e.contains("material name"), "{e}");
        assert!(parse_smd(&format!("{}x\"y\n{}", tomodel::smd_head(), tomodel::smd_vert([0.0; 3], [0.0; 3], [0.0; 2]).repeat(3)), ZUP, &mut mats, false, &mut Budget::default()).is_err());
    }

    #[test]
    fn an_mtl_is_read_only_beside_the_obj_in_the_assistant_folder() {
        let dir = own_dir();
        assert!(mtl_path(&dir, "../other.mtl").is_none());
        assert!(mtl_path(&dir, "C:/elsewhere/x.mtl").is_none());
        assert!(mtl_path(&dir, "/x.mtl").is_none());
        assert!(mtl_path(&dir, "x.png").is_none(), "only .mtl");
        assert!(mtl_path(&dir, "").is_none());
        assert_eq!(mtl_path(&dir, "sub/x.mtl"), Some(dir.join("sub/x.mtl")));
        let outside = std::env::temp_dir();
        assert!(mtl_path(&outside, "x.mtl").is_none());
        // the OBJ says why its MTL was left out
        let mut mats = Vec::new();
        let m = parse_obj("mtllib ../../secret.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", ZUP, &mut mats, Some(&dir), false, &mut Budget::default()).unwrap();
        assert!(m.mtl.is_empty() && m.notes.iter().any(|n| n.contains("mtllib")));
    }

    #[test]
    fn smd_takes_the_up_axis_given() {
        let mats = vec!["stone".to_string()];
        let t = MTri { mat: 0, p: [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]], n: [[0.0, 1.0, 0.0]; 3], uv: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] };
        let s = reference_smd(&[t], &mats);
        let z = parse_smd(&s, ZUP, &mut Vec::new(), false, &mut Budget::default()).unwrap();
        let y = parse_smd(&s, YUP, &mut Vec::new(), false, &mut Budget::default()).unwrap();
        assert_eq!(y.tris[0].p[2], from_obj(z.tris[0].p[2]));
        assert_eq!(y.tris[0].n[0], from_obj(z.tris[0].n[0]));
    }

    #[test]
    fn ground_takes_the_sides_texture_axes() {
        let solid = crate::brushedit::parse(&cube_text()).unwrap();
        // the top: u along x, v along -y at 0.25 units a texel, a 512 picture
        let flat = [[100.0, 200.0, 64.0], [164.0, 200.0, 64.0], [100.0, 264.0, 64.0]];
        let uv = ground_uv(&solid.sides[0], &flat, (512, 512));
        assert!((uv[1][0] - uv[0][0] - 0.5).abs() < 1e-9, "{uv:?}");
        assert!((uv[2][1] - uv[0][1] + 0.5).abs() < 1e-9, "{uv:?}");
        assert!(uv.iter().all(|t| t[0] >= 0.0 && t[1] >= 0.0 && t[0] < 2.0 && t[1] < 2.0));
    }

    #[test]
    fn a_hollow_piece_is_not_convex() {
        // an L of two boxes as one piece
        let mut tris = Vec::new();
        for (lo, hi) in [([0.0, 0.0, 0.0], [10.0, 2.0, 2.0]), ([0.0, 0.0, 0.0], [2.0, 10.0, 2.0])] {
            let c: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
            for p in box_polys(&c, "x") {
                tris.push([p.p[0], p.p[1], p.p[2]]);
                tris.push([p.p[0], p.p[2], p.p[3]]);
            }
        }
        let (_, convex) = hull_piece(&tris).unwrap();
        assert!(!convex);
        let one: Vec<[V3; 3]> = tris[..12].to_vec();
        assert!(hull_piece(&one).unwrap().1, "one box is convex");
    }

    #[test]
    fn smd_reads_back() {
        let mats = vec!["stone".to_string()];
        let t = MTri { mat: 0, p: [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], n: [[0.0, 0.0, 1.0]; 3], uv: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]] };
        let s = reference_smd(&[t], &mats);
        let mut m2 = Vec::new();
        let back = parse_smd(&s, ZUP, &mut m2, false, &mut Budget::default()).unwrap();
        assert_eq!(back.tris.len(), 1);
        // SMD of a static prop is turned a quarter (map x, y as y, -x)
        assert_eq!(r2v(back.tris[0].p[1]), [0.0, -10.0, 0.0]);
        assert_eq!(m2, mats);
    }

    #[test]
    fn mtl_names_pictures() {
        let m = parse_mtl("newmtl wood\nKd 1 1 1\nmap_Kd tex/wood.png\nmap_Bump -bm 1.0 tex/wood_n.png\n", Path::new("C:/a"));
        let (b, n) = &m["wood"];
        assert_eq!(b.as_deref(), Some(Path::new("C:/a/tex/wood.png")));
        assert_eq!(n.as_deref(), Some(Path::new("C:/a/tex/wood_n.png")));
    }

    #[test]
    fn import_paths_are_listed_for_the_check() {
        let o = json!({"file": "C:/x/a.obj", "collision": "auto", "lods": [{"file": "C:/x/l.obj", "distance": 500}], "materials": {"wood": {"base_color": "C:/x/w.png", "normal": "C:/x/n.png"}}});
        let p = input_paths(o.as_object().unwrap());
        let names: Vec<&str> = p.iter().map(|x| x.0.as_str()).collect();
        assert_eq!(names, ["C:/x/a.obj", "C:/x/l.obj", "C:/x/w.png", "C:/x/n.png"]);
        let o = json!({"file": "C:/x/a.obj", "collision": "C:/x/c.obj"});
        assert_eq!(input_paths(o.as_object().unwrap()).len(), 2);
    }

    #[test]
    fn only_plain_blocks_become_a_model() {
        let kv = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert!(plain_owner(1, &kv(&[("classname", "func_detail")]), "").is_ok());
        assert!(plain_owner(1, &kv(&[("classname", "func_brush")]), "").is_ok());
        for class in ["func_door", "func_door_rotating", "func_button", "trigger_multiple", "func_movelinear", "func_breakable", "func_rotating"] {
            let e = plain_owner(7, &kv(&[("classname", class)]), "").unwrap_err();
            assert!(e.contains(class), "{e}");
        }
        assert!(plain_owner(1, &kv(&[("classname", "func_brush"), ("targetname", "wall_a")]), "").is_err());
        assert!(plain_owner(1, &kv(&[("classname", "func_illusionary")]), "\tconnections\n\t{\n\t\t\"OnTrigger\" \"x,Kill,,0,-1\"\n\t}\n").is_err());
        assert_eq!(replace_class("prop_static", "m").unwrap(), "prop_static");
        assert_eq!(replace_class("prop_dynamic", "m").unwrap(), "prop_dynamic");
        assert!(replace_class("prop_physics", "m").is_err());
    }

    #[test]
    fn positions_stay_on_the_map() {
        assert!(on_map([0.0, -32768.0, 32768.0], "pos").is_ok());
        assert!(on_map([40000.0, 0.0, 0.0], "pos").is_err());
        assert!(on_map([f64::NAN, 0.0, 0.0], "pos").is_err());
    }

    #[test]
    fn origins_are_kept_per_project_and_cleared_by_a_new_import() {
        let dir = std::env::temp_dir().join(format!("rh_blend_reg_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(ORIGINS);
        let (a, b) = (Path::new("C:/maps/a_content"), Path::new("C:/maps/b_content"));
        note_made(&file, a, "models/p/chair.mdl", Some([1.0, 2.0, 3.0]));
        note_made(&file, b, "models/p/chair.mdl", Some([9.0, 9.0, 9.0]));
        let reg = registry_at(&file);
        assert_eq!(made_in(&reg, a, "models/p/chair.mdl").unwrap().origin, Some([1.0, 2.0, 3.0]));
        assert_eq!(made_in(&reg, b, "MODELS/P/CHAIR.MDL").unwrap().origin, Some([9.0, 9.0, 9.0]));
        // built again without an origin: the old one is gone, the model is still one of the assistant's
        note_made(&file, a, "models/p/chair.mdl", None);
        let reg = registry_at(&file);
        assert_eq!(made_in(&reg, a, "models/p/chair.mdl"), Some(&Made { origin: None }));
        assert!(made_in(&reg, Path::new("C:/maps/c"), "models/p/chair.mdl").is_none());
        // the file of the older form (path → origin) reads as empty rather than as another project's
        std::fs::write(&file, r#"{"models/p/chair.mdl": [1, 2, 3]}"#).unwrap();
        assert!(registry_at(&file).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_is_free_only_when_nothing_of_it_is_anywhere() {
        let root = std::env::temp_dir().join(format!("rh_blend_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("models/p")).unwrap();
        let s = Setup { exe: PathBuf::new(), game: None, vfs: Arc::new(Vfs::build(&[])), root: root.clone(), pack: "p".into(), room: None };
        let mats = vec!["wood".to_string()];
        assert_eq!(pick_name(&s, "chair", false, &Registry::default(), &mats).unwrap(), ("chair".to_string(), false));
        // a part other than the .mdl, or the materials' folder, takes the name too
        std::fs::write(root.join("models/p/chair.vvd"), b"x").unwrap();
        assert_eq!(pick_name(&s, "chair", false, &Registry::default(), &mats).unwrap().0, "chair_2");
        std::fs::create_dir_all(root.join("materials/models/p/chair_2")).unwrap();
        assert_eq!(pick_name(&s, "chair", false, &Registry::default(), &mats).unwrap().0, "chair_3");
        // a device name of Windows is never a file name
        assert_eq!(pick_name(&s, "con", false, &Registry::default(), &mats).unwrap().0, "con_2");
        assert_eq!(pick_name(&s, "com1", false, &Registry::default(), &mats).unwrap().0, "com1_1");
        // replace only over a model the assistant made for this project
        std::fs::write(root.join("models/p/chair.mdl"), b"x").unwrap();
        assert!(pick_name(&s, "chair", true, &Registry::default(), &mats).is_err());
        let mut reg = Registry::default();
        reg.entry(project_key(&root)).or_default().insert("models/p/chair.mdl".into(), Made::default());
        assert_eq!(pick_name(&s, "chair", true, &reg, &mats).unwrap(), ("chair".to_string(), true));
        // «Онлайн»: a path the room lists is taken, and the next name carries a mark of this editor
        let s = Setup { room: Some(["models/p/table.mdl".to_string()].into_iter().collect()), ..s };
        let (n, _) = pick_name(&s, "table", false, &Registry::default(), &mats).unwrap();
        assert!(n.starts_with("table_") && n.len() == "table_".len() + 4, "{n}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
