//! «Красить эту сторону»: a side of a block painted over with a second texture, as the ground is.
//!
//! The block is not touched. In front of the side, 1 unit off it, stand thin world brushes ("sheets"): the side
//! facing out is a flat displacement with the blend of the side's own texture and the second one, every other side
//! is nodraw. vbsp keeps only the displacement of such a brush and does not let it seal or split the map, so the
//! block still seals, blocks sight and collides as before; displacements are allowed only on four-cornered sides of
//! world brushes, which is what a sheet is. A big side gets several sheets of at most 16×16 cells, 16 units each.
//!
//! The front side carries the block side's texture axes moved by the 1 unit, so the stone lies exactly where it
//! lay. A sheet knows its side by geometry only (its back lies on the side's plane, its middle inside the side),
//! so nothing extra is written into the map. When the block changes, `follow` lays the sheets again over the new
//! side in the same undo step, carrying the paint by texture position (with the texture locked, paint stays on the
//! stones it was on); when the block or that side goes away, its sheets go too. A new texture on the side gets a
//! new blend with the same paint over it, and a copy of a selected painted block gets a copy of its paint.
//!
//! The blend comes into the joints of the stone first (`heightmix`), as moss and dirt do; «Переход» sets how sharply.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU8, Ordering};

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use serde_json::{json, Value};

use crate::actions::{Action, ActionResult, Actions};
use crate::brush::{self, V3};
use crate::brushedit;
use crate::disp_make::DispReq;
use crate::doc::{Doc, SolidOwner};
use crate::editor::Editor;
use crate::faces::FaceSel;
use crate::terrain::{Patch, Terrain};

/// How far a sheet stands off the side it paints.
pub const SHEET_T: f64 = 1.0;
/// Cell of the paint grid, at most.
const STEP: f64 = 16.0;
/// Longest side of one sheet: 16 cells of STEP (power 4, the most a displacement takes).
const MAX_SHEET: f64 = 256.0;
const NODRAW: &str = "TOOLS/TOOLSNODRAW";
const LABEL_MAKE: &str = "Красить эту сторону";
const LABEL_REMOVE: &str = "Убрать краску";
const LABEL_SEAMS: &str = "Переход краски";

/// «Переход» of the card: 0 smooth, [`crate::heightmix::LEVELS`] along the joints.
static SEAMS: AtomicU8 = AtomicU8::new(crate::heightmix::LEVELS);

pub fn seams_level() -> u8 {
    SEAMS.load(Ordering::Relaxed)
}

fn level_of_req(r: &DispReq) -> u8 {
    r.strength.filter(|s| s.is_finite()).map_or_else(seams_level, |s| s.round().clamp(0.0, crate::heightmix::LEVELS as f64) as u8)
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn vadd(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn r3(v: V3) -> V3 {
    v.map(|c| {
        let r = (c * 1000.0).round() / 1000.0;
        if r == 0.0 { 0.0 } else { r }
    })
}
fn nl_of(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

// ------------------------------------------------------------------------------------------ geometry

/// A side of a block as the sheets need it.
#[derive(Clone, Debug, PartialEq)]
pub struct HostFace {
    pub side: usize,
    pub side_id: Option<u64>,
    pub poly: Vec<V3>,
    pub normal: V3,
    pub material: String,
    pub uaxis: String,
    pub vaxis: String,
    pub rotation: String,
    pub lightmap: String,
    pub disp: bool,
}

pub fn host_face(text: &str, side: usize) -> Option<HostFace> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let f = faces.into_iter().find(|f| f.side_index == side)?;
    let kv = brushedit::side_kvs(text).into_iter().nth(side)?;
    let get = |k: &str| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone());
    Some(HostFace {
        side,
        side_id: get("id").and_then(|v| v.trim().parse().ok()),
        poly: f.verts,
        normal: brush::normalize3(f.normal),
        material: get("material")?,
        uaxis: get("uaxis")?,
        vaxis: get("vaxis")?,
        rotation: get("rotation").unwrap_or_else(|| "0".into()),
        lightmap: get("lightmapscale").unwrap_or_else(|| "16".into()),
        disp: solid.sides.get(side).is_some_and(|s| s.dispinfo.is_some()),
    })
}

/// How a four-cornered side is cut into sheets: (power, sheets along the first edge, along the second).
pub fn plan(poly: &[V3]) -> (u32, usize, usize) {
    let l = |a: usize, b: usize| len(sub(poly[b], poly[a]));
    let (la, lb) = (l(0, 1).max(l(3, 2)), l(0, 3).max(l(1, 2)));
    let k = |x: f64| ((x / MAX_SHEET) - 1e-6).ceil().max(1.0) as usize;
    let (ka, kb) = (k(la), k(lb));
    let cell = (la / ka as f64).max(lb / kb as f64);
    let power = (2..=4).find(|p| cell / (1u32 << p) as f64 <= STEP + 1e-6).unwrap_or(4);
    (power, ka, kb)
}

/// Corners of sheet (i, j) of a four-cornered side cut `ka` × `kb` times, in the side's corner order.
pub fn tile(poly: &[V3], ka: usize, kb: usize, i: usize, j: usize) -> [V3; 4] {
    let at = |s: f64, t: f64| {
        let a = vadd(mul(poly[0], 1.0 - s), mul(poly[1], s));
        let b = vadd(mul(poly[3], 1.0 - s), mul(poly[2], s));
        r3(vadd(mul(a, 1.0 - t), mul(b, t)))
    };
    let (s0, s1) = (i as f64 / ka as f64, (i + 1) as f64 / ka as f64);
    let (t0, t1) = (j as f64 / kb as f64, (j + 1) as f64 / kb as f64);
    [at(s0, t0), at(s1, t0), at(s1, t1), at(s0, t1)]
}

fn pt(p: V3) -> String {
    format!("({} {} {})", brushedit::fmt(p[0], 3), brushedit::fmt(p[1], 3), brushedit::fmt(p[2], 3))
}

/// A plane through three points written so that its normal (as `brush::parse_plane` reads it) points along `want`.
fn plane3(a: V3, b: V3, c: V3, want: V3) -> String {
    let n = cross(sub(c, a), sub(b, a));
    if dot(n, want) >= 0.0 { format!("{} {} {}", pt(a), pt(b), pt(c)) } else { format!("{} {} {}", pt(a), pt(c), pt(b)) }
}

/// "[x y z shift] scale" for the same texture on a plane `t` units along `n`: the texture lands where it was.
fn axis_moved(s: &str, n: V3, t: f64) -> String {
    let Some(a) = brush::parse_axis(s) else { return s.to_string() };
    let shift = a.shift - t * dot(a.dir, n) / a.scale;
    let f = |v: f64| brushedit::fmt(v, 6);
    format!("[{} {} {} {}] {}", f(a.dir[0]), f(a.dir[1]), f(a.dir[2]), brushedit::fmt(shift, 4), f(a.scale))
}

/// Texture axes for a nodraw side, by the axis it faces most.
fn plain_axes(n: V3) -> (&'static str, &'static str) {
    let k = (0..3).max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs())).unwrap();
    match k {
        2 => ("[1 0 0 0] 0.25", "[0 -1 0 0] 0.25"),
        0 => ("[0 1 0 0] 0.25", "[0 0 -1 0] 0.25"),
        _ => ("[1 0 0 0] 0.25", "[0 0 -1 0] 0.25"),
    }
}

/// The text of one sheet over corners `q` of side `f` (ids 0, no displacement yet): side 0 faces out with
/// `material`, the back lies on the side, the rest are nodraw.
pub fn sheet_text(q: [V3; 4], f: &HostFace, material: &str, nl: &str) -> String {
    let n = f.normal;
    let off = |p: V3| r3(vadd(p, mul(n, SHEET_T)));
    let c = mul(vadd(vadd(q[0], q[1]), vadd(q[2], q[3])), 0.25);
    let mut sides: Vec<(String, String, String, String, String, String)> = Vec::new();
    sides.push((plane3(off(q[0]), off(q[1]), off(q[2]), n), material.to_string(), axis_moved(&f.uaxis, n, SHEET_T), axis_moved(&f.vaxis, n, SHEET_T), f.rotation.clone(), f.lightmap.clone()));
    let back = mul(n, -1.0);
    let (u, v) = plain_axes(back);
    sides.push((plane3(q[0], q[1], q[2], back), NODRAW.into(), u.into(), v.into(), "0".into(), "16".into()));
    for k in 0..4 {
        let (a, b) = (q[k], q[(k + 1) % 4]);
        let mut e = brush::normalize3(cross(sub(b, a), n));
        if dot(e, sub(a, c)) < 0.0 {
            e = mul(e, -1.0);
        }
        let (u, v) = plain_axes(e);
        sides.push((plane3(a, b, off(b), e), NODRAW.into(), u.into(), v.into(), "0".into(), "16".into()));
    }
    let mut t = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"0\"{nl}");
    for (plane, mat, u, v, rot, lm) in sides {
        t.push_str(&format!(
            "\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"0\"{nl}\t\t\t\"plane\" \"{plane}\"{nl}\t\t\t\"material\" \"{mat}\"{nl}\t\t\t\"uaxis\" \"{u}\"{nl}\t\t\t\"vaxis\" \"{v}\"{nl}\t\t\t\"rotation\" \"{rot}\"{nl}\t\t\t\"lightmapscale\" \"{lm}\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}\t\t}}{nl}"
        ));
    }
    t.push_str(&format!("\t}}{nl}"));
    t
}

/// The sheets over side `f`, each with its flat displacement, ids still 0.
pub fn sheets_for(f: &HostFace, material: &str, nl: &str) -> Result<Vec<String>, String> {
    if f.poly.len() != 4 {
        return Err(format!("у стороны должно быть четыре угла, а у этой {}", f.poly.len()));
    }
    let (power, ka, kb) = plan(&f.poly);
    let mut out = Vec::new();
    for j in 0..kb {
        for i in 0..ka {
            let t = sheet_text(tile(&f.poly, ka, kb, i, j), f, material, nl);
            out.push(crate::disp_make::with_disp_rows(&t, 0, power, None)?);
        }
    }
    Ok(out)
}

/// Whether displaced side `side` of `solid` is a sheet of paint: six sides, all but this one nodraw, the opposite
/// side SHEET_T behind it, and flat.
pub fn is_sheet(solid: &source_vmf::prelude::Solid, side: usize, p: &Patch) -> bool {
    if solid.sides.len() != 6 {
        return false;
    }
    let tools = |m: &str| m.to_ascii_uppercase().replace('\\', "/") == NODRAW;
    if !solid.sides.iter().enumerate().all(|(i, s)| i == side || tools(&s.material)) || tools(&solid.sides[side].material) {
        return false;
    }
    let Some((front, _)) = brush::parse_plane(&solid.sides[side].plane) else { return false };
    let back = solid.sides.iter().enumerate().any(|(i, s)| {
        i != side && brush::parse_plane(&s.plane).is_some_and(|(q, _)| dot(q.n, front.n) < -0.999 && (q.d + front.d - SHEET_T).abs() < 0.01)
    });
    back && p.pos.iter().zip(&p.flat).all(|(a, b)| len(sub(*a, *b)) < 0.01)
}

/// Where a sheet lies: its back plane (normal out of the block, distance) and the middle of its back.
#[derive(Clone, Debug)]
struct SheetGeo {
    id: u64,
    n: V3,
    d: f64,
    mid: V3,
}

fn sheet_geo(p: &Patch) -> SheetGeo {
    let n = brush::normalize3(p.normal);
    let k = p.n;
    let corners = [p.flat[0], p.flat[k - 1], p.flat[k * k - 1], p.flat[(k - 1) * k]];
    let mid = sub(mul(corners.iter().fold([0.0; 3], |s, c| vadd(s, *c)), 0.25), mul(n, SHEET_T));
    SheetGeo { id: p.solid, n, d: dot(n, mid), mid }
}

fn sheet_geos(t: &Terrain) -> Vec<SheetGeo> {
    t.patches.iter().filter(|p| p.sheet && p.n >= 2).map(sheet_geo).collect()
}

fn inside(poly: &[V3], n: V3, p: V3) -> bool {
    let k = poly.len();
    // signed distance from each edge, so the allowance is in units whatever the side's size
    let s: Vec<f64> = (0..k)
        .map(|i| {
            let e = sub(poly[(i + 1) % k], poly[i]);
            dot(cross(e, sub(p, poly[i])), n) / len(e).max(1e-9)
        })
        .collect();
    s.iter().all(|x| *x >= -0.01) || s.iter().all(|x| *x <= 0.01)
}

/// Sides of the block `text` with sheets on them: side index -> sheet ids.
fn sheets_of_host(text: &str, geos: &[SheetGeo]) -> BTreeMap<usize, Vec<u64>> {
    let mut out: BTreeMap<usize, Vec<u64>> = BTreeMap::new();
    if geos.is_empty() {
        return out;
    }
    let Some(solid) = brushedit::parse(text) else { return out };
    let (faces, _) = brush::solid_faces(&solid);
    for f in faces.iter().filter(|f| f.verts.len() >= 3 && solid.sides[f.side_index].dispinfo.is_none()) {
        let n = brush::normalize3(f.normal);
        let d = dot(n, f.verts[0]);
        for g in geos {
            if dot(g.n, n) > 0.999 && (g.d - d).abs() < 0.01 && inside(&f.verts, n, g.mid) {
                out.entry(f.side_index).or_default().push(g.id);
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ paint carried over

/// The paint of one old sheet in texture coordinates.
struct OldPaint {
    uv: Vec<[f64; 2]>,
    alpha: Vec<f64>,
    tris: Vec<[u32; 3]>,
    lo: [f64; 2],
    hi: [f64; 2],
}

fn uv_of(id: u64, text: &str) -> Option<(Patch, Vec<[f64; 2]>)> {
    let solid = brushedit::parse(text)?;
    let p = crate::terrain::patches_of(id, text).into_iter().next()?;
    let side = solid.sides.get(p.side)?;
    let uv = p.flat.iter().map(|v| brush::texel_uv(side, *v)).collect();
    Some((p, uv))
}

fn old_paint(id: u64, text: &str) -> Option<OldPaint> {
    let (p, uv) = uv_of(id, text)?;
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for q in &uv {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    Some(OldPaint { uv, alpha: p.alpha, tris: p.tris, lo, hi })
}

/// The paint at texture point `q`, taken linearly over the old sheets' triangles as the engine blends; 0 off them.
fn sample(old: &[OldPaint], q: [f64; 2]) -> f64 {
    const E: f64 = 1e-4;
    let x = |a: [f64; 2], b: [f64; 2]| a[0] * b[1] - a[1] * b[0];
    let s = |a: [f64; 2], b: [f64; 2]| [a[0] - b[0], a[1] - b[1]];
    for o in old {
        if q[0] < o.lo[0] - E || q[0] > o.hi[0] + E || q[1] < o.lo[1] - E || q[1] > o.hi[1] + E {
            continue;
        }
        for t in &o.tris {
            let (a, b, c) = (o.uv[t[0] as usize], o.uv[t[1] as usize], o.uv[t[2] as usize]);
            let d = x(s(b, a), s(c, a));
            if d.abs() < 1e-12 {
                continue;
            }
            let l1 = x(s(b, q), s(c, q)) / d;
            let l2 = x(s(c, q), s(a, q)) / d;
            let l3 = 1.0 - l1 - l2;
            if l1 >= -E && l2 >= -E && l3 >= -E {
                return l1 * o.alpha[t[0] as usize] + l2 * o.alpha[t[1] as usize] + l3 * o.alpha[t[2] as usize];
            }
        }
    }
    0.0
}

/// Sheet `text` with the paint of `old` laid onto it by texture position.
fn with_paint(text: &str, old: &[OldPaint]) -> String {
    if old.iter().all(|o| o.alpha.iter().all(|a| *a <= 0.0)) {
        return text.to_string();
    }
    let Some((p, uv)) = uv_of(0, text) else { return text.to_string() };
    let rows: Vec<Vec<f64>> = (0..p.n).map(|r| (0..p.n).map(|c| sample(old, uv[r * p.n + c]).clamp(0.0, 255.0)).collect()).collect();
    crate::disp_make::set_alpha_rows(text, &rows)
}

// ------------------------------------------------------------------------------------------ following the block

/// A painted side of a block about to change: what is needed to lay its sheets again.
pub struct Link {
    host: u64,
    face: HostFace,
    /// (id, text, owner) of each sheet, in id order.
    sheets: Vec<(u64, String, SolidOwner)>,
    /// `host` is a new copy of the block these sheets lie on: they stay, the copy gets sheets of its own.
    copy: bool,
    /// The blend for the side's new texture, when the side's material changes.
    material: Option<String>,
}

/// Whether block `b` is a copy of block `a`: as many sides, each of the same material and the same shape. A copy
/// keeps its sides in order, whatever turn or mirror it went through.
fn copy_of(a: &str, b: &str) -> bool {
    let (Some(sa), Some(sb)) = (brushedit::parse(a), brushedit::parse(b)) else { return false };
    if sa.sides.len() != sb.sides.len() || sa.sides.iter().zip(&sb.sides).any(|(x, y)| !x.material.eq_ignore_ascii_case(&y.material)) {
        return false;
    }
    let (fa, _) = brush::solid_faces(&sa);
    let (fb, _) = brush::solid_faces(&sb);
    let area = |v: &[V3]| (1..v.len().saturating_sub(1)).map(|k| len(cross(sub(v[k], v[0]), sub(v[k + 1], v[0])))).sum::<f64>() * 0.5;
    fa.len() == fb.len()
        && fa.iter().zip(&fb).all(|(x, y)| {
            let (p, q) = (area(&x.verts), area(&y.verts));
            x.side_index == y.side_index && x.verts.len() == y.verts.len() && (p - q).abs() <= 1e-3 * p.max(q).max(1.0)
        })
}

/// The sheets of the painted sides of blocks `ids`, to go along with them (hide, show, copy).
pub fn sheets_on(world: &World, ids: &[u64]) -> Vec<u64> {
    let g = geos(world);
    if g.is_empty() {
        return Vec::new();
    }
    let Some(ed) = world.get_resource::<Editor>() else { return Vec::new() };
    let mut out: BTreeSet<u64> = BTreeSet::new();
    for id in ids {
        if let Some(t) = ed.doc.solid(*id).filter(|t| !brushedit::has_disp(t)) {
            out.extend(sheets_of_host(t, &g).into_values().flatten());
        }
    }
    out.into_iter().filter(|s| !ids.contains(s)).collect()
}

/// Points of a line drawn over the ground or paint, lifted `by` off it: off a wall along the wall's face, off the
/// ground straight up.
pub fn lift(t: &Terrain, pts: &[V3], by: f64) -> Vec<V3> {
    let on = t.patches.iter().filter(|p| p.sheet && p.n >= 2).find_map(|p| {
        let n = brush::normalize3(p.normal);
        let d = dot(n, p.flat[0]);
        let near = |v: &V3| (dot(n, *v) - d).abs() < 0.5 && (0..3).all(|k| v[k] >= p.lo[k] - 1.0 && v[k] <= p.hi[k] + 1.0);
        (!pts.is_empty() && pts.iter().all(near)).then_some(n)
    });
    let up = on.unwrap_or([0.0, 0.0, 1.0]);
    pts.iter().map(|v| vadd(*v, mul(up, by))).collect()
}

/// Whether `id` is a sheet of paint over a block side.
pub fn is_sheet_solid(world: &World, id: u64) -> bool {
    world.get_resource::<Terrain>().is_some_and(|t| t.by_solid.get(&id).is_some_and(|ps| ps.iter().any(|&i| t.patches[i].sheet)))
}

/// Painted sides of block `text`, counted.
pub fn painted_sides(world: &World, text: &str) -> usize {
    sheets_of_host(text, &geos(world)).len()
}

/// The blend of the side's material `host_mat` with the second texture of sheet material `sheet_mat`, at the joint
/// level `level` (that of `sheet_mat` when None).
fn reblend(world: &mut World, host_mat: &str, sheet_mat: &str, level: Option<u8>) -> Result<String, String> {
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let (_, with, had) = crate::paint::blend_textures(&vfs, sheet_mat).ok_or("краска на стене не читается")?;
    let keep = crate::paint::texture_of(&vfs, host_mat).ok_or_else(|| format!("у материала стороны «{}» нет картинки", crate::ui::matrow::short(host_mat)))?;
    if keep.eq_ignore_ascii_case(&with) {
        return Err("сторона уже той же текстуры, что и краска".into());
    }
    let m = crate::paint::make_blend_seams(world, &keep, Some(host_mat), &with, None, level.unwrap_or(had))?;
    crate::brushes::ensure_material(world, &m);
    Ok(m)
}

fn sheet_material(text: &str) -> Option<String> {
    brushedit::side_kvs(text).into_iter().next().and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| v))
}

/// The side of `text` a link's face became: by its side id, else by its place among the sides.
fn new_side(text: &str, face: &HostFace) -> Option<HostFace> {
    let kvs = brushedit::side_kvs(text);
    let idx = face
        .side_id
        .and_then(|sid| kvs.iter().position(|kv| kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("id") && v.trim().parse::<u64>().ok() == Some(sid))))
        .or_else(|| (kvs.len() > face.side).then_some(face.side));
    idx.and_then(|i| host_face(text, i))
}

/// New block id -> the block it is a copy of, for the next edit only: put by the commands that copy blocks.
#[derive(Resource, Default)]
pub struct Copied(pub HashMap<u64, u64>);

/// Before an edit: the painted sides of the blocks it changes (sheets changed in the same edit are left alone), and
/// of the blocks it makes copies of ([`Copied`]). A side given a new texture gets its blend made here.
pub fn preload(world: &mut World, solids: &[(u64, Option<String>, SolidOwner)]) -> Vec<Link> {
    let copied = world.remove_resource::<Copied>().map(|c| c.0).unwrap_or_default();
    let Some(t) = world.get_resource::<Terrain>() else { return vec![] };
    let geos = sheet_geos(t);
    if geos.is_empty() || solids.is_empty() {
        return vec![];
    }
    let changed: BTreeSet<u64> = solids.iter().map(|s| s.0).collect();
    let sheet_ids: BTreeSet<u64> = geos.iter().map(|g| g.id).collect();
    let Some(ed) = world.get_resource::<Editor>() else { return vec![] };
    let sheets_of = |ids: &[u64]| {
        let mut sheets: Vec<(u64, String, SolidOwner)> = ids
            .iter()
            .filter_map(|s| Some((*s, ed.doc.solid(*s)?.to_string(), ed.doc.solid_owner(*s).cloned().unwrap_or(SolidOwner::World))))
            .collect();
        sheets.sort_by_key(|s| s.0);
        sheets.dedup_by_key(|s| s.0);
        sheets
    };
    let mut out = Vec::new();
    for (id, _, _) in solids {
        if sheet_ids.contains(id) {
            continue;
        }
        let Some(old) = ed.doc.solid(*id) else { continue };
        for (side, ids) in sheets_of_host(old, &geos) {
            if ids.iter().any(|s| changed.contains(s)) {
                continue;
            }
            let Some(face) = host_face(old, side) else { continue };
            out.push(Link { host: *id, face, sheets: sheets_of(&ids), copy: false, material: None });
        }
    }
    // copies: only those the edit names with their originals; a block merely shaped like a painted one is not one
    let fresh: Vec<(u64, u64, &String)> = solids
        .iter()
        .filter_map(|(id, t, _)| Some((*id, *copied.get(id)?, t.as_ref()?)))
        .filter(|(id, _, t)| ed.doc.solid(*id).is_none() && !brushedit::has_disp(t))
        .collect();
    if !fresh.is_empty() {
        // sheets the edit brings itself
        let new_geos: Vec<SheetGeo> = solids
            .iter()
            .filter_map(|(id, t, _)| Some((*id, t.as_ref()?)))
            .filter(|(id, t)| ed.doc.solid(*id).is_none() && brushedit::has_disp(t))
            .flat_map(|(id, t)| crate::terrain::patches_of(id, t))
            .filter(|p| p.sheet && p.n >= 2)
            .map(|p| sheet_geo(&p))
            .collect();
        for (nid, src, nt) in fresh {
            let Some(ht) = ed.doc.solid(src).filter(|ht| copy_of(ht, nt)) else { continue };
            let own = sheets_of_host(nt, &new_geos);
            for (side, ids) in sheets_of_host(ht, &geos) {
                if own.contains_key(&side) {
                    continue;
                }
                let Some(face) = host_face(ht, side) else { continue };
                out.push(Link { host: nid, face, sheets: sheets_of(&ids), copy: true, material: None });
            }
        }
    }
    // a new texture on a painted side: the blend of it with the same paint
    let mut made: HashMap<(String, String), Option<String>> = HashMap::new();
    for l in out.iter_mut().filter(|l| !l.copy) {
        let Some(Some(text)) = solids.iter().find(|s| s.0 == l.host).map(|s| s.1.as_ref()) else { continue };
        let Some(face) = new_side(text, &l.face) else { continue };
        if face.material.eq_ignore_ascii_case(&l.face.material) || face.material.to_ascii_uppercase().starts_with("TOOLS/") {
            continue;
        }
        let Some(sheet_mat) = l.sheets.first().and_then(|s| sheet_material(&s.1)) else { continue };
        let key = (face.material.to_ascii_uppercase(), sheet_mat.to_ascii_uppercase());
        if !made.contains_key(&key) {
            let m = match reblend(world, &face.material, &sheet_mat, None) {
                Ok(m) => Some(m),
                Err(e) => {
                    crate::wlog!("краска на стене: новая текстура стороны — {e}");
                    None
                }
            };
            made.insert(key.clone(), m);
        }
        l.material = made[&key].clone();
    }
    out
}

fn same_face(a: &HostFace, b: &HostFace) -> bool {
    a.poly.len() == b.poly.len() && a.poly.iter().zip(&b.poly).all(|(p, q)| len(sub(*p, *q)) < 1e-3) && a.uaxis == b.uaxis && a.vaxis == b.vaxis
}

/// Inside the edit: the sheets of each changed painted side laid again over the side as it becomes, or taken
/// away with it.
pub fn follow(doc: &mut Doc, links: &[Link], solids: &mut Vec<(u64, Option<String>, SolidOwner)>) {
    for l in links {
        let Some(new) = solids.iter().find(|s| s.0 == l.host).map(|s| s.1.clone()) else { continue };
        let gone = |solids: &mut Vec<(u64, Option<String>, SolidOwner)>| {
            if l.copy {
                return;
            }
            for (id, _, o) in &l.sheets {
                solids.push((*id, None, o.clone()));
            }
        };
        let Some(text) = new else {
            gone(solids);
            continue;
        };
        let face = new_side(&text, &l.face);
        let Some(face) = face.filter(|f| f.poly.len() == 4 && !f.disp && !f.material.to_ascii_uppercase().starts_with("TOOLS/")) else {
            gone(solids);
            continue;
        };
        if same_face(&face, &l.face) && (l.copy || l.material.is_none()) {
            continue;
        }
        let mut count: HashMap<String, usize> = HashMap::new();
        for (_, t, _) in &l.sheets {
            if let Some(m) = sheet_material(t) {
                *count.entry(m).or_default() += 1;
            }
        }
        let Some(material) = l.material.clone().or_else(|| count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|(m, _)| m)) else { continue };
        // a new texture on a side that stayed put: the paint stays where it is on the wall, even when the texture
        // came with another scale to keep its size
        if l.material.is_some() && !l.copy && face.poly.len() == l.face.poly.len() && face.poly.iter().zip(&l.face.poly).all(|(p, q)| len(sub(*p, *q)) < 1e-3) {
            for (id, t, o) in &l.sheets {
                let Some(p) = crate::terrain::patches_of(*id, t).into_iter().next() else { continue };
                let (u, v) = (axis_moved(&face.uaxis, face.normal, SHEET_T), axis_moved(&face.vaxis, face.normal, SHEET_T));
                let kv = [("material", material.clone()), ("uaxis", u), ("vaxis", v), ("rotation", face.rotation.clone())];
                solids.push((*id, Some(brushedit::set_side(t, p.side, &kv)), o.clone()));
            }
            continue;
        }
        let old: Vec<OldPaint> = l.sheets.iter().filter_map(|(id, t, _)| old_paint(*id, t)).collect();
        let nl = nl_of(&text);
        let Ok(texts) = sheets_for(&face, &material, nl) else {
            gone(solids);
            continue;
        };
        let keep = texts.len();
        for (k, t) in texts.into_iter().enumerate() {
            let t = with_paint(&t, &old);
            let (reuse, owner) = match l.sheets.get(k).filter(|_| !l.copy) {
                Some(s) => (Some(s.0), s.2.clone()),
                None => (None, SolidOwner::World),
            };
            let mut first = reuse;
            let (t, id) = brushedit::renumber(&t, || first.take().unwrap_or_else(|| doc.alloc_id()));
            solids.push((id, Some(t), owner));
        }
        if !l.copy {
            for (id, _, o) in l.sheets.iter().skip(keep) {
                solids.push((*id, None, o.clone()));
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ operations

fn selected(world: &World, r: &DispReq) -> Vec<(u64, usize)> {
    match &r.faces {
        Some(f) => f.iter().map(|[a, b]| (*a, *b as usize)).collect(),
        None => world.get_resource::<FaceSel>().map(|f| f.faces.iter().copied().collect()).unwrap_or_default(),
    }
}

fn geos(world: &World) -> Vec<SheetGeo> {
    world.get_resource::<Terrain>().map(sheet_geos).unwrap_or_default()
}

/// Why this side cannot be painted over, in plain words; None when it can.
fn refusal(world: &World, id: u64, side: usize, geos: &[SheetGeo]) -> Option<String> {
    let ed = world.resource::<Editor>();
    let Some(text) = ed.doc.solid(id) else { return Some("блока больше нет".into()) };
    let class = |o: &SolidOwner| match o {
        SolidOwner::World => None,
        SolidOwner::New { kv, .. } => kv.iter().find(|(k, _)| k == "classname").map(|(_, v)| v.clone()),
        SolidOwner::Entity(e) => ed.doc.owner_kv(&SolidOwner::Entity(*e)).and_then(|kv| kv.iter().find(|(k, _)| k == "classname").map(|(_, c)| c.clone())),
    };
    match ed.doc.solid_owner(id) {
        None => return Some("блока больше нет".into()),
        Some(o) => {
            if let Some(c) = class(o).filter(|c| !c.eq_ignore_ascii_case("func_detail")) {
                return Some(format!("блок входит в «{c}»: он двигается или пропадает в игре, а краска осталась бы на месте"));
            }
        }
    }
    if brushedit::has_disp(text) {
        return Some("это рельеф: его красят кистью «Красить» прямо".into());
    }
    let Some(f) = host_face(text, side) else { return Some("сторона не читается".into()) };
    if f.material.to_ascii_uppercase().starts_with("TOOLS/") {
        return Some("сторона служебная (nodraw и другие TOOLS): сначала дайте ей материал".into());
    }
    if f.poly.len() != 4 {
        return Some(format!("у стороны должно быть четыре угла, а у этой {}", f.poly.len()));
    }
    if sheets_of_host(text, geos).contains_key(&side) {
        return Some("сторона уже покрашена: красьте её кистью «Красить»".into());
    }
    None
}

pub fn op(world: &mut World, r: &DispReq) -> ActionResult {
    match r.op.as_str() {
        "wall_make" => make(world, r),
        "wall_remove" => remove(world, r),
        "wall_seams" => seams(world, r),
        _ => Ok(info(world, r)),
    }
}

fn info(world: &World, r: &DispReq) -> Value {
    let faces = selected(world, r);
    let v = view(world, &faces, &world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.clone()).unwrap_or_default());
    json!({
        "faces": faces.iter().map(|f| [f.0, f.1 as u64]).collect::<Vec<_>>(),
        "ready": v.ready, "sheets": v.sheets, "power": v.power, "painted": v.painted, "refusals": v.refusals,
        "block_painted": v.block_painted, "block_sheets": v.block_sheets,
        "all_sheets": geos(world).len(), "seams": v.seams,
    })
}

fn make(world: &mut World, r: &DispReq) -> ActionResult {
    let faces = selected(world, r);
    if faces.is_empty() {
        return Err("выберите сторону блока (инструмент «Грани»)".into());
    }
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let (with_tex, with_mat) = match (&r.material, &r.kind) {
        (Some(m), _) => (crate::paint::texture_of(&vfs, m).ok_or_else(|| format!("у материала «{}» нет картинки", crate::ui::matrow::short(m)))?, Some(m.clone())),
        (None, Some(t)) => (t.clone(), None),
        _ => return Err("выберите, чем красить поверх".into()),
    };
    let g = geos(world);
    let mut hosts: Vec<(u64, HostFace, String)> = Vec::new();
    for &(id, side) in &faces {
        if let Some(why) = refusal(world, id, side, &g) {
            return Err(why);
        }
        let text = world.resource::<Editor>().doc.solid(id).unwrap_or_default().to_string();
        let f = host_face(&text, side).ok_or("сторона не читается")?;
        hosts.push((id, f, nl_of(&text).to_string()));
    }
    let adding: usize = hosts.iter().map(|(_, f, _)| {
        let (_, a, b) = plan(&f.poly);
        a * b
    }).sum();
    crate::disp_new::budget(world.get_resource::<Terrain>().map_or(0, |t| t.patches.len()), adding)?;
    let level = level_of_req(r);
    let mut blends: HashMap<String, String> = HashMap::new();
    for (_, f, _) in &hosts {
        if blends.contains_key(&f.material) {
            continue;
        }
        let keep = crate::paint::texture_of(&vfs, &f.material).ok_or_else(|| format!("у материала стороны «{}» нет картинки", crate::ui::matrow::short(&f.material)))?;
        if keep.eq_ignore_ascii_case(&with_tex) {
            return Err("сторона уже этой текстуры — выберите другую".into());
        }
        let m = crate::paint::make_blend_seams(world, &keep, Some(&f.material), &with_tex, with_mat.as_deref(), level)?;
        crate::brushes::ensure_material(world, &m);
        blends.insert(f.material.clone(), m);
    }
    let mut solids = Vec::new();
    for (_, f, nl) in &hosts {
        for t in sheets_for(f, &blends[&f.material], nl)? {
            let (t, id) = {
                let mut ed = world.resource_mut::<Editor>();
                brushedit::renumber(&t, || ed.doc.alloc_id())
            };
            solids.push((id, Some(t), SolidOwner::World));
        }
    }
    let n = solids.len();
    crate::editor::apply_mixed(world, LABEL_MAKE, vec![], solids)?;
    // straight on to the paint brush with the texture just chosen
    {
        let mut u = world.resource_mut::<crate::ui::UiState>();
        u.terrain.brush = crate::sculpt::Brush::Paint;
        u.terrain.swatch = Some(with_tex.clone());
        u.terrain.swatch_mat = with_mat.clone();
        // a ground-sized brush would cover a whole wall in one stroke: spots want a small one
        if u.terrain.radius > 96.0 {
            u.terrain.radius = 48.0;
        }
    }
    world.resource_mut::<Actions>().tool_req = Some(crate::actions::ToolReq::Terrain);
    let mut v = info(world, &DispReq { faces: Some(faces.iter().map(|f| [f.0, f.1 as u64]).collect()), ..Default::default() });
    v["made"] = json!(n);
    v["texture"] = json!(with_tex);
    Ok(v)
}

fn remove(world: &mut World, r: &DispReq) -> ActionResult {
    let g = geos(world);
    let ed = world.resource::<Editor>();
    let mut ids: BTreeSet<u64> = BTreeSet::new();
    if r.kind.as_deref() == Some("block") {
        for b in world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.clone()).unwrap_or_default() {
            if let Some(t) = ed.doc.solid(b) {
                ids.extend(sheets_of_host(t, &g).into_values().flatten());
            }
        }
    } else {
        for (id, side) in selected(world, r) {
            if let Some(t) = ed.doc.solid(id) {
                ids.extend(sheets_of_host(t, &g).remove(&side).unwrap_or_default());
            }
        }
    }
    if ids.is_empty() {
        return Err("на выбранном нет краски".into());
    }
    let solids: Vec<_> = ids.iter().map(|id| (*id, None, ed.doc.solid_owner(*id).cloned().unwrap_or(SolidOwner::World))).collect();
    let n = solids.len();
    crate::editor::apply_mixed(world, LABEL_REMOVE, vec![], solids)?;
    let mut v = info(world, r);
    v["removed"] = json!(n);
    Ok(v)
}

/// «Переход»: the level for paint made from now on, and for the painted sides chosen (their blends made again).
fn seams(world: &mut World, r: &DispReq) -> ActionResult {
    let level = level_of_req(r);
    SEAMS.store(level, Ordering::Relaxed);
    let g = geos(world);
    let mut on: Vec<(u64, usize, Vec<u64>)> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        let picks: Vec<(u64, Option<usize>)> = if r.kind.as_deref() == Some("block") {
            world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().map(|id| (*id, None)).collect()).unwrap_or_default()
        } else {
            selected(world, r).into_iter().map(|(id, s)| (id, Some(s))).collect()
        };
        for (id, side) in picks {
            let Some(t) = ed.doc.solid(id) else { continue };
            for (s, ids) in sheets_of_host(t, &g) {
                if side.is_none_or(|x| x == s) {
                    on.push((id, s, ids));
                }
            }
        }
    }
    let mut solids = Vec::new();
    let mut made: HashMap<(String, String), String> = HashMap::new();
    for (host, side, ids) in on {
        let Some(face) = world.resource::<Editor>().doc.solid(host).and_then(|t| host_face(t, side)) else { continue };
        for sid in ids {
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(sid), ed.doc.solid_owner(sid)) else { continue };
                (t.to_string(), o.clone())
            };
            let Some(old) = sheet_material(&text) else { continue };
            let key = (face.material.to_ascii_uppercase(), old.to_ascii_uppercase());
            if !made.contains_key(&key) {
                made.insert(key.clone(), reblend(world, &face.material, &old, Some(level))?);
            }
            let m = &made[&key];
            if m.eq_ignore_ascii_case(&old) {
                continue;
            }
            let Some(p) = crate::terrain::patches_of(sid, &text).into_iter().next() else { continue };
            solids.push((sid, Some(brushedit::set_side(&text, p.side, &[("material", m.clone())])), owner));
        }
    }
    let n = solids.len();
    if n > 0 {
        crate::editor::apply_mixed(world, LABEL_SEAMS, vec![], solids)?;
    }
    let mut v = info(world, r);
    v["seams"] = json!(level);
    v["changed"] = json!(n);
    Ok(v)
}

// ------------------------------------------------------------------------------------------ cards

#[derive(Clone, Default, Debug)]
pub struct WallView {
    pub faces: usize,
    pub ready: usize,
    pub sheets: usize,
    pub power: u32,
    /// Selected sides already painted.
    pub painted: usize,
    pub refusals: Vec<String>,
    /// Selected blocks: their painted sides and sheets.
    pub block_painted: usize,
    pub block_sheets: usize,
    pub blocks: usize,
    /// The paint palette: (texture, name).
    pub swatches: Vec<(String, String)>,
    /// «Переход»: of the first painted side chosen, else the one new paint takes.
    pub seams: u8,
}

fn view(world: &World, faces: &[(u64, usize)], blocks: &BTreeSet<u64>) -> WallView {
    let mut v = WallView { faces: faces.len(), blocks: blocks.len(), seams: seams_level(), ..Default::default() };
    let g = geos(world);
    let ed = world.resource::<Editor>();
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
    let mut first_painted = true;
    let mut level_of_sheets = |ids: &[u64], v: &mut WallView| {
        if !std::mem::replace(&mut first_painted, false) {
            return;
        }
        if let (Some(vfs), Some(m)) = (&vfs, ids.first().and_then(|s| ed.doc.solid(*s)).and_then(sheet_material)) {
            if let Some((_, _, l)) = crate::paint::blend_textures(vfs, &m) {
                v.seams = l;
            }
        }
    };
    for &(id, side) in faces {
        if let Some(ids) = ed.doc.solid(id).and_then(|t| sheets_of_host(t, &g).remove(&side)) {
            v.painted += 1;
            level_of_sheets(&ids, &mut v);
            continue;
        }
        match refusal(world, id, side, &g) {
            Some(why) => {
                if !v.refusals.contains(&why) {
                    v.refusals.push(why);
                }
            }
            None => {
                v.ready += 1;
                if let Some(f) = ed.doc.solid(id).and_then(|t| host_face(t, side)) {
                    let (p, a, b) = plan(&f.poly);
                    v.sheets += a * b;
                    v.power = v.power.max(p);
                }
            }
        }
    }
    for b in blocks {
        if let Some(t) = ed.doc.solid(*b) {
            let s = sheets_of_host(t, &g);
            v.block_painted += s.len();
            v.block_sheets += s.values().map(Vec::len).sum::<usize>();
            if let Some(ids) = s.values().next() {
                level_of_sheets(ids, &mut v);
            }
        }
    }
    v.swatches = world.get_resource::<crate::ui::UiState>().map(|u| u.terrain.swatches.clone()).unwrap_or_default();
    v
}

#[derive(Resource, Default)]
pub struct WallUi {
    seen: Option<(u64, u64, BTreeSet<(u64, usize)>, BTreeSet<u64>, usize, u8)>,
    view: WallView,
}

const VIEW: &str = "wallpaint_view";

pub fn add(app: &mut App) {
    app.init_resource::<WallUi>().add_systems(Update, (refresh.after(crate::actions::run_actions), publish.after(refresh)));
}

fn refresh(world: &mut World) {
    let (Some(rev), Some(trev)) = (world.get_resource::<Editor>().map(|e| e.revision), world.get_resource::<Terrain>().map(|t| t.rev)) else { return };
    let faces = world.get_resource::<FaceSel>().map(|f| f.faces.clone()).unwrap_or_default();
    let blocks = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.clone()).unwrap_or_default();
    let sw = world.get_resource::<crate::ui::UiState>().map_or(0, |u| u.terrain.swatches.len());
    let key = (rev, trev, faces, blocks, sw, seams_level());
    if world.resource::<WallUi>().seen.as_ref() == Some(&key) {
        return;
    }
    let list: Vec<(u64, usize)> = key.2.iter().copied().collect();
    let v = view(world, &list, &key.3);
    let mut u = world.resource_mut::<WallUi>();
    u.view = v;
    u.seen = Some(key);
}

#[derive(Clone, Default)]
struct WallViewT(WallView);

fn publish(mut contexts: EguiContexts, u: Res<WallUi>) -> Result {
    let ctx = contexts.ctx_mut()?;
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(VIEW), WallViewT(u.view.clone())));
    Ok(())
}

fn ask_with() {
    crate::ui::matrow::ask("wallpaint:with", |m| Action::Disp(DispReq { op: "wall_make".into(), material: Some(m), ..Default::default() }));
}

/// The «Краска поверх» block of the faces card.
pub fn card(ui: &mut egui::Ui, actions: &mut Actions) {
    use crate::ui::{prop, theme};
    let Some(WallViewT(v)) = ui.ctx().data(|d| d.get_temp::<WallViewT>(egui::Id::new(VIEW))) else { return };
    if v.faces == 0 {
        return;
    }
    prop::section(ui, "Краска поверх стороны");
    if v.ready > 0 {
        let cell = 1u32 << v.power.max(2);
        let r = prop::note(
            ui,
            format!("Мох, грязь, трава поверх камня — кистью, пятнами, как на земле. Сторона станет {} {} по {cell}×{cell} клеток.", v.sheets, crate::lang::plural(v.sheets, "участком", "участками", "участками")),
        );
        theme::mark(ui.ctx(), "wallpaint:note", r.rect);
        if !v.swatches.is_empty() {
            prop::note(ui, "Чем красить поверх:");
            ui.horizontal_wrapped(|ui| {
                for (tex, name) in &v.swatches {
                    let b = ui.button(name.as_str()).on_hover_text(format!("Красить поверх текстурой «{name}»"));
                    theme::mark(ui.ctx(), &format!("wallpaint:swatch:{tex}"), b.rect);
                    if b.clicked() {
                        actions.push(Action::Disp(DispReq { op: "wall_make".into(), kind: Some(tex.clone()), ..Default::default() }));
                    }
                }
            });
        }
        let b = ui.button("Красить эту сторону…").on_hover_text("Выберите в окне материалов, чем красить поверх — и кисть «Красить» сразу в руке. Сам блок не меняется.");
        theme::mark(ui.ctx(), "wallpaint:make", b.rect);
        if b.clicked() {
            ask_with();
        }
    }
    if v.ready > 0 || v.painted > 0 {
        seams_slider(ui, &v, false, actions);
    }
    if v.painted > 0 {
        let b = ui.button(format!("Убрать краску ({})", v.painted)).on_hover_text(crate::cmds::fill("Сторона станет как была; закрашенное пропадёт ({key:edit.undo} вернёт)"));
        theme::mark(ui.ctx(), "wallpaint:remove", b.rect);
        if b.clicked() {
            actions.push(Action::Disp(DispReq { op: "wall_remove".into(), ..Default::default() }));
        }
    }
    if v.ready == 0 && v.painted == 0 {
        for why in &v.refusals {
            prop::warn(ui, why.as_str());
        }
    }
}

/// «Переход: плавный — по швам». Moving it remakes the blends of the painted sides chosen (on the block card, of
/// the chosen blocks) and sets it for new paint.
fn seams_slider(ui: &mut egui::Ui, v: &WallView, blocks: bool, actions: &mut Actions) {
    use crate::ui::theme;
    // the card's view follows the edit a frame later: the slider holds the level it was let go at till then
    let id = egui::Id::new(("wallpaint_seams", blocks));
    let held = ui.ctx().data(|d| d.get_temp::<u8>(id));
    if held == Some(v.seams) {
        ui.ctx().data_mut(|d| d.remove::<u8>(id));
    }
    let mut level = held.unwrap_or(v.seams).min(crate::heightmix::LEVELS);
    let tip = "Как вторая текстура ложится поверх: «плавный» — ровной полупрозрачной плёнкой, «по швам» — сначала в швы и углубления, а выступающие камни остаются чистыми, пока краски мало. Так покажется и в игре; в режиме DX12 с PBR переход останется плавным.";
    let r = ui
        .horizontal(|ui| {
            ui.label("Переход:").on_hover_text(tip);
            ui.label("плавный");
            let s = ui.add(egui::Slider::new(&mut level, 0..=crate::heightmix::LEVELS).show_value(false)).on_hover_text(tip);
            ui.label("по швам");
            s
        })
        .inner;
    theme::mark(ui.ctx(), if blocks { "brush:wallpaint_seams" } else { "wallpaint:seams" }, r.rect);
    if r.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, level));
    }
    if (r.drag_stopped() || (r.changed() && !r.dragged())) && level != v.seams {
        actions.push(Action::Disp(DispReq {
            op: "wall_seams".into(),
            strength: Some(level as f64),
            kind: blocks.then(|| "block".to_string()),
            ..Default::default()
        }));
    }
}

/// The paint part of the block card: how many sides of the chosen blocks are painted, «Убрать краску», and the way
/// to paint a side.
pub fn block_card(ui: &mut egui::Ui, set: &crate::icons::IconSet, actions: &mut Actions) {
    use crate::ui::theme;
    let Some(WallViewT(v)) = ui.ctx().data(|d| d.get_temp::<WallViewT>(egui::Id::new(VIEW))) else { return };
    if v.blocks == 0 {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let b = theme::chip(ui, set, Some(crate::icons::Icon::WallPaint), "Красить сторону…", None, false)
            .on_hover_text("Мох или грязь поверх стены, кистью, как на земле: инструмент «Грани» — выберите сторону и нажмите «Красить эту сторону…»");
        theme::mark(ui.ctx(), "brush:wallpaint", b.rect);
        if b.clicked() {
            actions.tool_req = Some(crate::actions::ToolReq::Faces);
        }
        if v.block_painted > 0 {
            let b = theme::chip(ui, set, None, &format!("Убрать краску ({})", v.block_painted), None, false)
                .on_hover_text(crate::cmds::fill("Покрашенные стороны выбранного станут как были ({key:edit.undo} вернёт)"));
            theme::mark(ui.ctx(), "brush:wallpaint_remove", b.rect);
            if b.clicked() {
                actions.push(Action::Disp(DispReq { op: "wall_remove".into(), kind: Some("block".into()), ..Default::default() }));
            }
        }
    });
    if v.block_painted > 0 {
        seams_slider(ui, &v, true, actions);
    }
}

/// «Красить эту сторону» from the command search: with sides chosen, straight to «Чем красить»; else the faces tool.
pub fn command(world: &mut World) {
    let picked = world.get_resource::<FaceSel>().is_some_and(|f| !f.faces.is_empty());
    let on_faces = world.get_resource::<crate::ui::UiState>().is_some_and(|u| u.tool == crate::ui::Tool::Faces);
    if picked && on_faces {
        ask_with();
        return;
    }
    world.resource_mut::<Actions>().tool_req = Some(crate::actions::ToolReq::Faces);
    let msg = "Красить эту сторону: выберите сторону блока и нажмите «Красить эту сторону…» в карточке".to_string();
    world.resource_mut::<Actions>().last_ui = Some(msg.clone());
    crate::ui::toast(world, &msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_text(lo: V3, hi: V3, mat: &str) -> String {
        crate::water::box_text(1, &[2, 3, 4, 5, 6, 7], lo, hi, mat, "\r\n").replace(NODRAW, mat)
    }

    fn side_facing(text: &str, n: V3) -> usize {
        let solid = brushedit::parse(text).unwrap();
        let (faces, _) = brush::solid_faces(&solid);
        faces.iter().find(|f| dot(brush::normalize3(f.normal), n) > 0.999).unwrap().side_index
    }

    fn sheet_patch(t: &str) -> Patch {
        crate::terrain::patches_of(9, t).into_iter().next().expect("a displacement")
    }

    fn check_sheet(f: &HostFace, t: &str) {
        let p = sheet_patch(t);
        assert!(p.sheet, "made sheet is known as one");
        assert!(dot(brush::normalize3(p.normal), f.normal) > 0.9999, "faces out of the side");
        let d0 = dot(f.normal, f.poly[0]);
        for v in &p.flat {
            assert!((dot(f.normal, *v) - d0 - SHEET_T).abs() < 1e-3, "lies {SHEET_T} off the side");
            assert!(inside(&f.poly, f.normal, sub(*v, mul(f.normal, SHEET_T))), "within the side");
        }
        let start = t.lines().find_map(|l| l.trim().strip_prefix("\"startposition\" \"[")).unwrap();
        let s: Vec<f64> = start.trim_end_matches("]\"").split_whitespace().map(|x| x.parse().unwrap()).collect();
        let k = p.n;
        let corners = [p.flat[0], p.flat[k - 1], p.flat[k * k - 1], p.flat[(k - 1) * k]];
        assert!(corners.iter().any(|c| len(sub(*c, [s[0], s[1], s[2]])) < 1e-2), "start position on a corner");
        let solid = brushedit::parse(t).unwrap();
        for (i, s) in solid.sides.iter().enumerate() {
            assert_eq!(i == 0, s.material != NODRAW, "only the face is drawn");
        }
        // texture: the same place of the picture at the same spot of the wall
        let (ua, va) = (brush::parse_axis(&f.uaxis).unwrap(), brush::parse_axis(&f.vaxis).unwrap());
        for v in &p.flat {
            let back = sub(*v, mul(f.normal, SHEET_T));
            let want = [dot(back, ua.dir) / ua.scale + ua.shift, dot(back, va.dir) / va.scale + va.shift];
            let got = brush::texel_uv(&solid.sides[p.side], *v);
            assert!((want[0] - got[0]).abs() < 1e-3 && (want[1] - got[1]).abs() < 1e-3, "texture where it was: {want:?} {got:?}");
        }
    }

    #[test]
    fn upright_side_becomes_two_sheets_of_sixteen_unit_cells() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let s = side_facing(&t, [0.0, -1.0, 0.0]);
        let f = host_face(&t, s).unwrap();
        assert_eq!(plan(&f.poly), (4, 2, 1));
        let sheets = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap();
        assert_eq!(sheets.len(), 2);
        for t in &sheets {
            check_sheet(&f, t);
            let p = sheet_patch(t);
            let step = len(sub(p.flat[1], p.flat[0]));
            assert!((step - 16.0).abs() < 1e-6, "cell {step}");
        }
    }

    #[test]
    fn slanted_and_turned_sides_get_sheets_on_them() {
        // a roof slope: the top of a box falling from 64 to 16 across x, its texture slanted with it
        let slope = box_text([0.0, 0.0, 0.0], [128.0, 128.0, 64.0], "MYTEX/STONE")
            .replacen("(0 128 64) (128 128 64) (128 0 64)", "(0 128 64) (128 128 16) (128 0 16)", 1)
            .replacen("\"uaxis\" \"[1 0 0 0] 0.25\"", "\"uaxis\" \"[0.936329 0 -0.351123 0] 0.25\"", 1);
        let solid = brushedit::parse(&slope).unwrap();
        let (faces, _) = brush::solid_faces(&solid);
        let top = faces.iter().filter(|f| f.verts.len() == 4).max_by(|a, b| a.normal[2].total_cmp(&b.normal[2])).unwrap().side_index;
        let f = host_face(&slope, top).unwrap();
        assert!(f.normal[2] > 0.5 && f.normal[2] < 0.99, "slanted: {:?}", f.normal);
        for t in sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap() {
            check_sheet(&f, &t);
        }
        // a wall turned 30° about the vertical
        let turn = brushedit::Rigid::rot_z(30.0, [0.0, 0.0, 0.0]);
        let wall = brushedit::transform(&box_text([0.0, 0.0, 0.0], [256.0, 16.0, 128.0], "MYTEX/STONE"), &turn);
        let n = [30f64.to_radians().sin(), -30f64.to_radians().cos(), 0.0];
        let s = side_facing(&wall, n);
        let f = host_face(&wall, s).unwrap();
        let sheets = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap();
        assert_eq!(sheets.len(), 1);
        check_sheet(&f, &sheets[0]);
    }

    #[test]
    fn big_side_is_cut_into_sheets_that_meet() {
        let t = box_text([0.0, 0.0, 0.0], [1000.0, 16.0, 600.0], "MYTEX/STONE");
        let f = host_face(&t, side_facing(&t, [0.0, -1.0, 0.0])).unwrap();
        let (power, a, b) = plan(&f.poly);
        assert_eq!((power, a, b), (4, 4, 3));
        let sheets = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap();
        assert_eq!(sheets.len(), 12);
        let area: f64 = sheets.iter().map(|t| {
            let p = sheet_patch(t);
            (p.hi[0] - p.lo[0]) * (p.hi[2] - p.lo[2])
        }).sum();
        assert!((area - 1000.0 * 600.0).abs() < 1.0, "sheets cover the side once: {area}");
        let p = sheet_patch(&sheets[0]);
        assert!(len(sub(p.flat[1], p.flat[0])) <= STEP + 1e-6);
    }

    #[test]
    fn side_without_four_corners_is_refused() {
        // a wedge: its slanted side and its ends are three-cornered
        let mut t = box_text([0.0, 0.0, 0.0], [128.0, 128.0, 128.0], "MYTEX/STONE");
        t = t.replacen("(0 128 128) (128 128 128) (128 0 128)", "(0 128 128) (128 128 128) (128 0 0)", 1);
        let solid = brushedit::parse(&t).unwrap();
        let (faces, _) = brush::solid_faces(&solid);
        let tri = faces.iter().find(|f| f.verts.len() == 3).expect("a three-cornered side");
        let f = host_face(&t, tri.side_index).unwrap();
        assert_eq!(sheets_for(&f, "X", "\n").unwrap_err(), "у стороны должно быть четыре угла, а у этой 3");
    }

    #[test]
    fn block_and_sheet_are_told_apart() {
        let t = box_text([0.0, 0.0, 0.0], [256.0, 16.0, 128.0], "MYTEX/STONE");
        let f = host_face(&t, side_facing(&t, [0.0, -1.0, 0.0])).unwrap();
        let s = &sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap()[0];
        let geos: Vec<SheetGeo> = crate::terrain::patches_of(9, s).iter().map(sheet_geo).collect();
        let on = sheets_of_host(&t, &geos);
        assert_eq!(on.get(&f.side), Some(&vec![9]), "the sheet is on its side");
        assert_eq!(on.len(), 1);
        // ground made from a box is not a sheet
        let ground = crate::disp_make::with_disp_rows(&box_text([0.0, 0.0, 0.0], [256.0, 256.0, 16.0], "NATURE/DIRT"), 0, 3, None).unwrap();
        assert!(crate::terrain::patches_of(3, &ground).iter().all(|p| !p.sheet));
        // a block of the far side of the wall does not take it
        let far = box_text([0.0, -1.0, 0.0], [256.0, 0.0, 128.0], "MYTEX/STONE");
        assert!(sheets_of_host(&far, &geos).is_empty());
    }

    fn test_doc() -> Doc {
        Doc::from_text("t.vmf".into(), "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n".into()).unwrap()
    }

    fn painted(t: &str, a: f64) -> String {
        let p = sheet_patch(t);
        crate::disp_make::set_alpha_rows(t, &vec![vec![a; p.n]; p.n])
    }

    fn link(host: &str, side: usize, sheets: &[String]) -> Link {
        Link { host: 1, face: host_face(host, side).unwrap(), sheets: sheets.iter().enumerate().map(|(i, t)| (100 + i as u64, t.clone(), SolidOwner::World)).collect(), copy: false, material: None }
    }

    #[test]
    fn moving_the_block_takes_the_paint_along() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let f = host_face(&t, side).unwrap();
        let sheets: Vec<String> = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap().iter().map(|s| painted(s, 200.0)).collect();
        let moved = brushedit::transform(&t, &brushedit::Rigid::translate([64.0, 32.0, 16.0]));
        let mut doc = test_doc();
        let mut solids = vec![(1u64, Some(moved.clone()), SolidOwner::World)];
        follow(&mut doc, &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids.len(), 3, "two sheets laid again: {:?}", solids.iter().map(|s| s.0).collect::<Vec<_>>());
        let nf = host_face(&moved, side).unwrap();
        for (id, s, _) in &solids[1..] {
            assert!(*id == 100 || *id == 101, "ids kept");
            let s = s.as_ref().unwrap();
            check_sheet(&nf, s);
            let p = sheet_patch(s);
            assert!(p.alpha.iter().all(|a| (*a - 200.0).abs() < 1e-6), "paint came along");
        }
        // deleting the block takes its sheets away
        let mut solids = vec![(1u64, None, SolidOwner::World)];
        follow(&mut doc, &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids.iter().filter(|s| s.1.is_none()).count(), 3);
        // a block grown sideways keeps its paint where it was and adds bare sheets
        let grown = crate::water::move_coord(&t, 0, &[(512.0, 1024.0)]).unwrap();
        let mut solids = vec![(1u64, Some(grown.clone()), SolidOwner::World)];
        follow(&mut doc, &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids.len(), 5);
        let left: Vec<Patch> = solids[1..].iter().map(|s| sheet_patch(s.1.as_ref().unwrap())).collect();
        for p in &left {
            for (v, a) in p.flat.iter().zip(&p.alpha) {
                let want = if v[0] <= 512.0 + 1e-6 { 200.0 } else { 0.0 };
                assert!((a - want).abs() < 1e-6, "paint stays on the old part: {a} at x {}", v[0]);
            }
        }
    }

    #[test]
    fn removing_the_paint_leaves_the_block_as_it_was() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let f = host_face(&t, side).unwrap();
        let sheets = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap();
        // the block's own text is never part of painting: the same side, the same bytes
        let mut solids = vec![(1u64, Some(t.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids, vec![(1u64, Some(t.clone()), SolidOwner::World)], "an untouched side leaves its sheets alone");
        assert_eq!(host_face(&t, side).unwrap(), f);
    }

    #[test]
    fn paint_meets_across_the_seam_of_two_sheets() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let f = host_face(&t, side_facing(&t, [0.0, -1.0, 0.0])).unwrap();
        let mut patches: Vec<Patch> = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap().iter().enumerate().map(|(i, s)| crate::terrain::patches_of(20 + i as u64, s).remove(0)).collect();
        // ground lying exactly where the seam is must not be taken into it
        let mut ground = crate::terrain::patches_of(30, &crate::disp_make::with_disp_rows(&box_text([200.0, -40.0, -16.0], [312.0, 40.0, 0.0], "NATURE/DIRT"), 0, 2, None).unwrap()).remove(0);
        for (v, b) in ground.pos.iter_mut().zip(ground.flat.iter_mut()) {
            v[1] = -1.0;
            b[1] = -1.0;
        }
        patches.push(ground);
        let links = crate::terrain::Links::build(&patches);
        let across: Vec<&Vec<(u32, u32)>> = links.groups.iter().filter(|g| g.iter().any(|r| r.0 == 0) && g.iter().any(|r| r.0 == 1)).collect();
        assert_eq!(across.len(), 17, "every vertex of the shared edge joins its twin");
        assert!(across.iter().all(|g| g.len() == 2), "and nothing else: {across:?}");
        assert!(links.groups.iter().all(|g| !(g.iter().any(|r| r.0 == 2) && g.iter().any(|r| r.0 < 2))), "ground stays apart from paint on a wall");
        // paint on one side of the seam shows on the other
        let mut ter = Terrain::default();
        ter.patches = patches;
        let edge: Vec<usize> = (0..ter.patches[0].pos.len()).filter(|&k| (ter.patches[0].pos[k][0] - 256.0).abs() < 1e-6).collect();
        assert_eq!(edge.len(), 17);
        for &k in &edge {
            ter.patches[0].alpha[k] = 255.0;
        }
        let touched = ter.weld_alpha(&[0usize].into_iter().collect(), &|_: &str| None);
        assert!(touched.contains(&1) && !touched.contains(&2));
        let (p0, p1) = (&ter.patches[0], &ter.patches[1]);
        for k in (0..p1.pos.len()).filter(|&k| (p1.pos[k][0] - 256.0).abs() < 1e-6) {
            let twin = (0..p0.pos.len()).find(|&j| (0..3).all(|c| (p0.pos[j][c] - p1.pos[k][c]).abs() < 1e-6)).unwrap();
            assert!(p1.alpha[k] > 0.0 && p1.alpha[k] == p0.alpha[twin], "one paint on both sides at z {}: {} {}", p1.pos[k][2], p0.alpha[twin], p1.alpha[k]);
        }
    }

    /// Alpha of the sheets in `solids` (from index `from`) at each vertex, with its place.
    fn paint_at(solids: &[(u64, Option<String>, SolidOwner)], from: usize) -> Vec<(V3, f64)> {
        solids[from..].iter().filter_map(|s| s.1.as_ref()).flat_map(|t| {
            let p = sheet_patch(t);
            p.flat.iter().copied().zip(p.alpha.iter().copied()).collect::<Vec<_>>()
        }).collect()
    }

    /// Sheets over the front of `t` with the left `upto` units painted 200.
    fn half_painted(t: &str, side: usize, upto: f64) -> Vec<String> {
        let f = host_face(t, side).unwrap();
        sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap().iter().map(|s| {
            let p = sheet_patch(s);
            let rows: Vec<Vec<f64>> = (0..p.n).map(|r| (0..p.n).map(|c| if p.flat[r * p.n + c][0] <= upto + 1e-6 { 200.0 } else { 0.0 }).collect()).collect();
            crate::disp_make::set_alpha_rows(s, &rows)
        }).collect()
    }

    #[test]
    fn mirrored_block_takes_its_paint_mirrored() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let sheets = half_painted(&t, side, 256.0);
        let flip = brushedit::Rigid { r: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3], lock: true };
        let mirrored = brushedit::transform(&t, &flip);
        let mut solids = vec![(1u64, Some(mirrored.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids.len(), 3, "sheets laid again over the mirrored side");
        let nf = new_side(&mirrored, &host_face(&t, side).unwrap()).unwrap();
        for (_, s, _) in &solids[1..] {
            check_sheet(&nf, s.as_ref().unwrap());
        }
        for (v, a) in paint_at(&solids, 1) {
            let want = if v[0] >= -256.0 - 1e-6 { 200.0 } else { 0.0 };
            assert!((a - want).abs() < 1e-6, "mirrored paint {a} at x {}", v[0]);
        }
    }

    #[test]
    fn new_texture_or_shift_on_the_side_lays_the_sheets_again() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let sheets = half_painted(&t, side, 256.0);
        // another texture, same place: the new blend, the same paint
        let retex = brushedit::set_side(&t, side, &[("material", "MYTEX/BRICK".to_string())]);
        let mut l = link(&t, side, &sheets);
        l.material = Some("MAPS/X/BLEND_BRICK".into());
        let mut solids = vec![(1u64, Some(retex.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[l], &mut solids);
        assert_eq!(solids.len(), 3);
        for (id, s, _) in &solids[1..] {
            assert!(*id == 100 || *id == 101, "the same sheets");
            assert_eq!(sheet_material(s.as_ref().unwrap()).as_deref(), Some("MAPS/X/BLEND_BRICK"));
        }
        assert_eq!(paint_at(&solids, 1), paint_at(&sheets.iter().enumerate().map(|(i, s)| (100 + i as u64, Some(s.clone()), SolidOwner::World)).collect::<Vec<_>>(), 0));
        // a texture of half the pixels at twice the scale: the paint stays on the same spots of the wall
        let f0 = host_face(&t, side).unwrap();
        let half = brushedit::set_side(&t, side, &[("material", "MYTEX/BRICK".to_string()), ("uaxis", f0.uaxis.replace("] 0.25", "] 0.5")), ("vaxis", f0.vaxis.replace("] 0.25", "] 0.5"))]);
        let mut l = link(&t, side, &sheets);
        l.material = Some("MAPS/X/BLEND_BRICK".into());
        let mut solids = vec![(1u64, Some(half.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[l], &mut solids);
        assert_eq!(paint_at(&solids, 1), paint_at(&sheets.iter().enumerate().map(|(i, s)| (100 + i as u64, Some(s.clone()), SolidOwner::World)).collect::<Vec<_>>(), 0));
        let hf = host_face(&half, side).unwrap();
        for (_, s, _) in &solids[1..] {
            check_sheet(&hf, s.as_ref().unwrap());
        }
        // the texture shifted along the side: the sheets follow its new place, the paint stays on the stones
        let f = host_face(&t, side).unwrap();
        let shifted = brushedit::set_side(&t, side, &[("uaxis", f.uaxis.replacen(" 0] ", " 64] ", 1))]);
        assert_ne!(host_face(&shifted, side).unwrap().uaxis, f.uaxis);
        let mut solids = vec![(1u64, Some(shifted.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[link(&t, side, &sheets)], &mut solids);
        assert_eq!(solids.len(), 3);
        let nf = host_face(&shifted, side).unwrap();
        for (_, s, _) in &solids[1..] {
            check_sheet(&nf, s.as_ref().unwrap());
        }
        // 64 texels at 0.25 a unit: the painted half moves 16 units
        for (v, a) in paint_at(&solids, 1) {
            let want = if v[0] <= 256.0 - 16.0 + 1e-6 { 200.0 } else if v[0] >= 256.0 - 1e-6 { 0.0 } else { a };
            assert!((a - want).abs() < 1e-6, "{a} at x {}", v[0]);
        }
    }

    #[test]
    fn new_texture_on_a_slope_keeps_the_picture_under_the_paint() {
        // a roof slope whose texture runs down it: its axis leans into the side
        let slope = box_text([0.0, 0.0, 0.0], [128.0, 128.0, 64.0], "MYTEX/STONE")
            .replacen("(0 128 64) (128 128 64) (128 0 64)", "(0 128 64) (128 128 16) (128 0 16)", 1);
        let solid = brushedit::parse(&slope).unwrap();
        let (faces, _) = brush::solid_faces(&solid);
        let side = faces.iter().filter(|f| f.verts.len() == 4).max_by(|a, b| a.normal[2].total_cmp(&b.normal[2])).unwrap().side_index;
        let f = host_face(&slope, side).unwrap();
        assert!(dot(brush::parse_axis(&f.uaxis).unwrap().dir, f.normal).abs() > 0.1, "the axis leans into the side: {}", f.uaxis);
        let sheets: Vec<String> = sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap().iter().map(|s| painted(s, 150.0)).collect();
        let retex = brushedit::set_side(&slope, side, &[("material", "MYTEX/BRICK".to_string())]);
        let mut l = link(&slope, side, &sheets);
        l.material = Some("MAPS/X/BLEND_BRICK".into());
        let mut solids = vec![(1u64, Some(retex.clone()), SolidOwner::World)];
        follow(&mut test_doc(), &[l], &mut solids);
        assert_eq!(solids.len(), 1 + sheets.len());
        let nf = host_face(&retex, side).unwrap();
        for (_, s, _) in &solids[1..] {
            let s = s.as_ref().unwrap();
            assert_eq!(sheet_material(s).as_deref(), Some("MAPS/X/BLEND_BRICK"));
            check_sheet(&nf, s);
            assert!(sheet_patch(s).alpha.iter().all(|a| (*a - 150.0).abs() < 1e-6), "the paint stays");
        }
    }

    #[test]
    fn copies_are_told_by_their_shape() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let moved = brushedit::transform(&t, &brushedit::Rigid::translate([0.0, 300.0, 0.0]));
        let turned = brushedit::transform(&t, &brushedit::Rigid::rot_z(90.0, [0.0, 0.0, 0.0]));
        let flip = brushedit::transform(&t, &brushedit::Rigid { r: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3], lock: true });
        assert!(copy_of(&t, &moved) && copy_of(&t, &turned) && copy_of(&t, &flip));
        assert!(!copy_of(&t, &box_text([0.0, 0.0, 0.0], [500.0, 16.0, 256.0], "MYTEX/STONE")), "another size");
        assert!(!copy_of(&t, &box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/BRICK")), "another texture");
    }

    /// A map with block 1 and its painted front (sheets from id 100), the block selected, the terrain read.
    fn painted_world(t: &str, sheets: &[String]) -> World {
        let mut body = t.to_string();
        let mut texts = Vec::new();
        for (i, s) in sheets.iter().enumerate() {
            let mut n = 100 + 10 * i as u64;
            let (s, _) = brushedit::renumber(s, || {
                n += 1;
                n - 1
            });
            body.push_str(&s);
            texts.push((100 + 10 * i as u64, s));
        }
        let vmf = format!("world\r\n{{\r\n\t\"id\" \"9000\"\r\n\t\"classname\" \"worldspawn\"\r\n{body}}}\r\n");
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc: Doc::from_text("t.vmf".into(), vmf).unwrap(),
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        let mut ter = Terrain::default();
        for (id, s) in &texts {
            for p in crate::terrain::patches_of(*id, s) {
                ter.by_solid.entry(*id).or_default().push(ter.patches.len());
                ter.patches.push(p);
            }
        }
        w.insert_resource(ter);
        let mut sel = crate::brushes::BrushSel::default();
        sel.ids.insert(1);
        w.insert_resource(sel);
        w
    }

    #[test]
    fn a_copy_of_a_painted_wall_gets_its_paint() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let mut world = painted_world(&t, &half_painted(&t, side, 256.0));
        assert_eq!(sheets_on(&world, &[1]), vec![100, 110], "the paint goes along with its block");
        assert!(is_sheet_solid(&world, 100) && !is_sheet_solid(&world, 1));
        // «Копия рядом»: the block moved 600 along, fresh ids
        let mut n = 500;
        let (copy, _) = brushedit::renumber(&brushedit::transform(&t, &brushedit::Rigid::translate([600.0, 0.0, 0.0])), || {
            n += 1;
            n - 1
        });
        let solids = vec![(500u64, Some(copy.clone()), SolidOwner::World)];
        // the same block put in by «Вставить» while the painted one is selected is a block of its own
        assert!(preload(&mut world, &solids).is_empty(), "a look-alike gets no paint");
        world.insert_resource(Copied([(500, 1)].into_iter().collect()));
        let links = preload(&mut world, &solids);
        assert!(!world.contains_resource::<Copied>(), "the pairs serve one edit");
        assert_eq!(links.len(), 1, "the copy's painted side");
        assert!(links[0].copy && links[0].host == 500);
        let mut solids = solids;
        follow(&mut world.resource_mut::<Editor>().doc, &links, &mut solids);
        assert_eq!(solids.len(), 3, "two new sheets: {:?}", solids.iter().map(|s| s.0).collect::<Vec<_>>());
        assert!(solids.iter().all(|s| s.1.is_some()), "the original keeps its paint");
        assert!(solids[1..].iter().all(|s| s.0 != 100 && s.0 != 110 && s.0 != 500), "sheets of their own");
        let nf = host_face(&copy, side).unwrap();
        for (_, s, _) in &solids[1..] {
            check_sheet(&nf, s.as_ref().unwrap());
        }
        for (v, a) in paint_at(&solids, 1) {
            let want = if v[0] <= 600.0 + 256.0 + 1e-6 { 200.0 } else { 0.0 };
            assert!((a - want).abs() < 1e-6, "copied paint {a} at x {}", v[0]);
        }
        // a pasted piece that brings its own sheets is left as it is
        let own: Vec<(u64, Option<String>, SolidOwner)> = solids.clone();
        world.insert_resource(Copied([(500, 1)].into_iter().collect()));
        assert!(preload(&mut world, &own).is_empty());
        // a copy of a block of another shape is not given the paint
        let other = brushedit::renumber(&box_text([600.0, 0.0, 0.0], [1000.0, 16.0, 256.0], "MYTEX/STONE"), || 700).0;
        world.insert_resource(Copied([(700, 1)].into_iter().collect()));
        assert!(preload(&mut world, &[(700u64, Some(other), SolidOwner::World)]).is_empty());
    }

    #[test]
    fn lines_over_wall_paint_stand_off_the_wall() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let side = side_facing(&t, [0.0, -1.0, 0.0]);
        let world = painted_world(&t, &half_painted(&t, side, 256.0));
        let ter = world.resource::<Terrain>();
        let on_wall = lift(ter, &[[10.0, -1.0, 20.0], [40.0, -1.0, 60.0]], 4.0);
        assert_eq!(on_wall, vec![[10.0, -5.0, 20.0], [40.0, -5.0, 60.0]]);
        let on_ground = lift(ter, &[[10.0, -100.0, 0.0]], 4.0);
        assert_eq!(on_ground, vec![[10.0, -100.0, 4.0]]);
    }

    #[test]
    fn sheets_survive_writing_and_reading_the_map() {
        let t = box_text([0.0, 0.0, 0.0], [512.0, 16.0, 256.0], "MYTEX/STONE");
        let f = host_face(&t, side_facing(&t, [0.0, -1.0, 0.0])).unwrap();
        let s = painted(&sheets_for(&f, "MAPS/X/BLEND", "\r\n").unwrap()[1], 128.0);
        let vmf = format!("versioninfo\r\n{{\r\n}}\r\nworld\r\n{{\r\n\t\"id\" \"1\"\r\n\t\"classname\" \"worldspawn\"\r\n{t}{s}}}\r\n");
        let v = source_vmf::prelude::VmfFile::parse(&vmf).unwrap();
        assert_eq!(v.world.solids.len(), 2);
        let back = &v.world.solids[1];
        let side = &back.sides[0];
        assert_eq!(side.material, "MAPS/X/BLEND");
        let info = side.dispinfo.as_ref().expect("displacement read back");
        assert_eq!(info.power, 4);
        let (faces, _) = brush::solid_faces(back);
        assert_eq!(faces.iter().find(|x| x.side_index == 0).unwrap().verts.len(), 4, "displacement on a four-cornered side");
        let p = sheet_patch(&s);
        assert!(p.sheet && p.alpha.iter().all(|a| (*a - 128.0).abs() < 1e-6));
    }
}
