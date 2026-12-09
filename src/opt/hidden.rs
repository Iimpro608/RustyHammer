//! «Невидимые грани»: faces of blocks no player can see from any point, offered for nodraw.
//!
//! A face is hidden when every point of it has solid, opaque block right in front of it: it lies against a
//! face of another block (same plane, facing each other) or inside another block. Only the cases vbsp does
//! not drop by itself are offered: it cuts brushes against each other, so a world face hidden by world and a
//! func_detail face hidden by anything never reach the BSP. What is left is a world face that only func_detail
//! covers — a floor under a detail platform, a world block inside detail cladding.
//!
//! The old material of each repainted face is kept beside the map in `<map>.nodraw.json` (not in the VMF:
//! Hammer and vbsp would drop or choke on unknown side keys), so «Вернуть как было» works after a save too.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::brush::{self, V3};
use crate::brushedit;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};
use crate::ui::theme;

pub const NODRAW: &str = "TOOLS/TOOLSNODRAW";
pub const LABEL: &str = "Невидимые грани";
pub const BACK_LABEL: &str = "Вернуть грани как были";

/// Points this close to a covering plane count as on it, units.
const EPS: f64 = 0.02;
/// A cover is taken this much bigger than it is: float noise only, so a real gap of any width keeps the face.
const GROW: f64 = 0.001;
/// What is left of a face smaller than this is a rounding sliver, square units.
const SLIVER: f64 = 0.05;
/// An infodecal this close to a face may land on it, units.
const DECAL_REACH: f64 = 16.0;
const CELL: f64 = 256.0;

/// How a material behaves for this search.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// Drawn and opaque: may be repainted, and hides what is behind it.
    Solid,
    /// Already nodraw: never offered, but a block with such sides still hides what is inside it.
    Nodraw,
    /// Tool textures, glass, water, cut-out leaves, missing materials: never touched, never a cover.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    World,
    Detail,
}

pub struct BrushIn {
    pub id: u64,
    pub kind: Kind,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Why {
    /// Another block lies against it.
    Against,
    /// It is inside another block.
    Inside,
}

#[derive(Clone, Debug)]
pub struct Found {
    pub brush: u64,
    pub side: usize,
    pub side_id: Option<u64>,
    pub plane: String,
    pub material: String,
    pub poly: Vec<V3>,
    pub normal: V3,
    /// Square units.
    pub area: f64,
    /// Lightmap samples the face costs (area over the side's lightmap scale squared).
    pub luxels: f64,
    pub why: Why,
    pub on: bool,
}

#[derive(Default, Debug, Clone)]
pub struct Skipped {
    /// Hidden, but vbsp drops them anyway.
    pub compiler: usize,
    pub decal: usize,
    pub overlay: usize,
}

#[derive(Default)]
pub struct Scan {
    pub found: Vec<Found>,
    pub skipped: Skipped,
}

// ------------------------------------------------------------------------------------------ geometry

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn area(poly: &[V3]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut s = [0.0; 3];
    for i in 1..poly.len() - 1 {
        let c = cross(sub(poly[i], poly[0]), sub(poly[i + 1], poly[0]));
        s = [s[0] + c[0], s[1] + c[1], s[2] + c[2]];
    }
    dot(s, s).sqrt() * 0.5
}

/// The part of `poly` where n·x <= d (`keep_below`) or n·x >= d.
fn clip(poly: &[V3], n: V3, d: f64, keep_below: bool) -> Vec<V3> {
    let s = if keep_below { 1.0 } else { -1.0 };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let da = s * (dot(n, a) - d);
        let db = s * (dot(n, b) - d);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            let t = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
        }
    }
    out
}

struct Cover {
    planes: Vec<(V3, f64)>,
    /// Per plane: the side is nodraw, so the game shows what is inside the block through it.
    open: Vec<bool>,
    lo: V3,
    hi: V3,
    world: bool,
    id: u64,
}

/// `poly` (on a plane with normal `fn_`) without the parts that lie in front of the face inside `c`.
/// None when the block does not hide the face at all (it sits behind it on the same plane).
fn minus(poly: &[V3], fn_: V3, c: &Cover) -> Option<(Vec<Vec<V3>>, bool)> {
    let p0 = poly[0];
    let mut touching = false;
    for (n, d) in &c.planes {
        let cos = dot(*n, fn_);
        if cos.abs() > 1.0 - 1e-6 && (dot(*n, p0) - d).abs() < EPS {
            if cos > 0.0 {
                // the block is behind the face: the face looks out of it
                return None;
            }
            touching = true;
        }
    }
    // a nodraw side other than the one lying on the face lets the player look into the block and see the face
    let mating = |n: V3, d: f64| dot(n, fn_) < -(1.0 - 1e-6) && (dot(n, p0) - d).abs() < EPS;
    if c.planes.iter().zip(&c.open).any(|((n, d), o)| *o && !mating(*n, *d)) {
        return None;
    }
    let mut out = Vec::new();
    let mut inside = poly.to_vec();
    for (n, d) in &c.planes {
        let d = d + GROW;
        let outside = clip(&inside, *n, d, false);
        if area(&outside) > SLIVER {
            out.push(outside);
        }
        inside = clip(&inside, *n, d, true);
        if area(&inside) <= SLIVER {
            // the block does not reach into the face
            return Some((out_or_whole(out, poly), false));
        }
    }
    Some((out, touching))
}

/// When the block does not reach into the face at all the pieces put together are the face itself.
fn out_or_whole(out: Vec<Vec<V3>>, poly: &[V3]) -> Vec<Vec<V3>> {
    let a: f64 = out.iter().map(|p| area(p)).sum();
    if (a - area(poly)).abs() < SLIVER { vec![poly.to_vec()] } else { out }
}

/// What is left of the face after every cover in `covers` (indices into `all`).
fn remains(poly: &[V3], n: V3, covers: &[&Cover]) -> (Vec<Vec<V3>>, bool) {
    let mut left = vec![poly.to_vec()];
    let mut against = false;
    for c in covers {
        let mut next = Vec::new();
        for p in &left {
            match minus(p, n, c) {
                Some((pieces, t)) => {
                    let a: f64 = pieces.iter().map(|q| area(q)).sum();
                    if t && a + SLIVER < area(p) {
                        against = true;
                    }
                    next.extend(pieces);
                }
                None => next.push(p.clone()),
            }
        }
        left = next;
        if left.is_empty() {
            break;
        }
    }
    (left, against)
}

fn key_of(kv: &[(String, String)], k: &str) -> Option<String> {
    kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone())
}

fn bounds(points: impl Iterator<Item = V3>) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn cells(lo: V3, hi: V3) -> impl Iterator<Item = (i32, i32, i32)> {
    let c = |v: f64| (v / CELL).floor() as i32;
    let (a, b) = ([c(lo[0] - EPS), c(lo[1] - EPS), c(lo[2] - EPS)], [c(hi[0] + EPS), c(hi[1] + EPS), c(hi[2] + EPS)]);
    (a[0]..=b[0]).flat_map(move |x| (a[1]..=b[1]).flat_map(move |y| (a[2]..=b[2]).map(move |z| (x, y, z))))
}

/// The search itself, on brush texts: `look` tells each material (lower case) apart, `overlay_sides` are side
/// ids an overlay lies on, `decals` the infodecal points.
pub fn scan(brushes: &[BrushIn], look: &dyn Fn(&str) -> Look, overlay_sides: &HashSet<u64>, decals: &[V3]) -> Scan {
    struct B {
        id: u64,
        detail: bool,
        faces: Vec<brush::Face>,
        kvs: Vec<Vec<(String, String)>>,
    }
    let mut parsed = Vec::with_capacity(brushes.len());
    let mut covers: Vec<Cover> = Vec::new();
    for b in brushes {
        if brushedit::has_disp(&b.text) {
            continue;
        }
        let Some(solid) = brushedit::parse(&b.text) else { continue };
        let (faces, planes) = brush::solid_faces(&solid);
        if faces.len() < 4 {
            continue;
        }
        let kvs = brushedit::side_kvs(&b.text);
        let looks: Vec<Look> = kvs.iter().map(|kv| look(&key_of(kv, "material").unwrap_or_default().to_ascii_lowercase())).collect();
        if looks.iter().all(|l| *l != Look::Other) && looks.iter().any(|l| *l == Look::Solid) {
            let (lo, hi) = bounds(faces.iter().flat_map(|f| f.verts.iter().copied()));
            let sides = || planes.iter().zip(&looks).filter_map(|(p, l)| p.as_ref().map(|p| (p, l)));
            covers.push(Cover { planes: sides().map(|(p, _)| (p.n, p.d)).collect(), open: sides().map(|(_, l)| *l == Look::Nodraw).collect(), lo, hi, world: b.kind == Kind::World, id: b.id });
        }
        parsed.push(B { id: b.id, detail: b.kind == Kind::Detail, faces, kvs });
    }
    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
    for (i, c) in covers.iter().enumerate() {
        for cell in cells(c.lo, c.hi) {
            grid.entry(cell).or_default().push(i);
        }
    }
    let mut out = Scan::default();
    for b in &parsed {
        for f in &b.faces {
            let Some(kv) = b.kvs.get(f.side_index) else { continue };
            let mat = key_of(kv, "material").unwrap_or_default();
            if look(&mat.to_ascii_lowercase()) != Look::Solid {
                continue;
            }
            let (lo, hi) = bounds(f.verts.iter().copied());
            let mut near: Vec<usize> = cells(lo, hi).flat_map(|c| grid.get(&c).into_iter().flatten().copied()).collect();
            near.sort_unstable();
            near.dedup();
            let near: Vec<&Cover> = near
                .into_iter()
                .map(|i| &covers[i])
                .filter(|c| c.id != b.id && (0..3).all(|k| c.lo[k] <= hi[k] + EPS && lo[k] <= c.hi[k] + EPS))
                .collect();
            if near.is_empty() {
                continue;
            }
            let world: Vec<&Cover> = near.iter().copied().filter(|c| c.world).collect();
            let detail: Vec<&Cover> = near.iter().copied().filter(|c| !c.world).collect();
            // vbsp cuts every brush against the others: a func_detail face hidden by any block, and a world face
            // hidden by world, never reach the map
            if b.detail || detail.is_empty() {
                let all = if b.detail { &near } else { &world };
                if !all.is_empty() && remains(&f.verts, f.normal, all).0.is_empty() {
                    out.skipped.compiler += 1;
                }
                continue;
            }
            let (left, a1) = remains(&f.verts, f.normal, &world);
            if left.is_empty() {
                out.skipped.compiler += 1;
                continue;
            }
            let mut rest = Vec::new();
            let mut a2 = false;
            for p in &left {
                let (r, t) = remains(p, f.normal, &detail);
                a2 |= t;
                rest.extend(r);
            }
            if !rest.is_empty() {
                continue;
            }
            let side_id = key_of(kv, "id").and_then(|v| v.trim().parse().ok());
            if side_id.is_some_and(|s| overlay_sides.contains(&s)) {
                out.skipped.overlay += 1;
                continue;
            }
            let pd = dot(f.normal, f.verts[0]);
            if decals.iter().any(|p| (dot(f.normal, *p) - pd).abs() < DECAL_REACH && (0..3).all(|k| p[k] >= lo[k] - DECAL_REACH && p[k] <= hi[k] + DECAL_REACH)) {
                out.skipped.decal += 1;
                continue;
            }
            let a = area(&f.verts);
            let scale = key_of(kv, "lightmapscale").and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v > 0.0).unwrap_or(16.0);
            out.found.push(Found {
                brush: b.id,
                side: f.side_index,
                side_id,
                plane: key_of(kv, "plane").unwrap_or_default(),
                material: mat,
                poly: f.verts.clone(),
                normal: f.normal,
                area: a,
                luxels: (a / (scale * scale)).ceil().max(1.0),
                why: if a1 || a2 { Why::Against } else { Why::Inside },
                on: true,
            });
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ the map

/// Brushes the search looks at: the world and func_detail. Doors and every other brush entity can move,
/// switch off or break, so they neither get nodraw nor hide anything.
pub fn brushes_of(doc: &Doc) -> Vec<BrushIn> {
    doc.solids()
        .filter_map(|(id, o)| {
            let kind = match o {
                SolidOwner::World => Kind::World,
                o => {
                    let class = doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v));
                    if class.is_some_and(|c| c.eq_ignore_ascii_case("func_detail")) { Kind::Detail } else { return None }
                }
            };
            Some(BrushIn { id, kind, text: doc.solid(id)?.to_string() })
        })
        .collect()
}

/// The same as brushes_of, from blocks already copied off the document.
pub fn brushes_from(solids: &[super::detail::SolidIn]) -> Vec<BrushIn> {
    solids
        .iter()
        .filter_map(|s| {
            let kind = match s.class.as_deref() {
                None => Kind::World,
                Some("func_detail") => Kind::Detail,
                Some(_) => return None,
            };
            Some(BrushIn { id: s.id, kind, text: s.text.clone() })
        })
        .collect()
}

pub(super) fn marks_of(doc: &Doc) -> (HashSet<u64>, Vec<V3>) {
    let mut sides = HashSet::new();
    let mut decals = Vec::new();
    for (_, e) in doc.points() {
        let c = e.class().to_ascii_lowercase();
        if c == "info_overlay" || c == "info_overlay_transition" {
            for k in ["sides", "sides2"] {
                if let Some(v) = e.get(k) {
                    sides.extend(v.split_whitespace().filter_map(|s| s.parse::<u64>().ok()));
                }
            }
        } else if c == "infodecal" {
            if let Some(o) = e.vec3("origin") {
                decals.push([o[0] as f64, o[1] as f64, o[2] as f64]);
            }
        }
    }
    (sides, decals)
}

const COMPILE_KEYS: [&str; 10] = ["%compilenodraw", "%compilesky", "%compile2dsky", "%compilewater", "%compilenonsolid", "%compiletrigger", "%compileclip", "%compilenpcclip", "%compilehint", "%compileskip"];

pub fn look_of(vfs: &crate::vfs::Vfs, name: &str) -> Look {
    let n = crate::vfs::normalize(name);
    if n == "tools/toolsnodraw" {
        return Look::Nodraw;
    }
    if n.starts_with("tools/") {
        return Look::Other;
    }
    let d = crate::material::resolve(vfs, &n);
    if !d.found || d.parse_failed || d.translucent || d.additive || d.alphatest.is_some() || d.shader.contains("water") || d.shader.contains("refract") || d.shader.contains("modulate") || d.shader == "sky" {
        return Look::Other;
    }
    if COMPILE_KEYS.iter().any(|k| crate::material::param(vfs, &n, k).is_some_and(|v| v.trim() != "0")) {
        return Look::Other;
    }
    Look::Solid
}

// ------------------------------------------------------------------------------------------ kept materials

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Kept {
    pub brush: u64,
    #[serde(default)]
    pub side_id: Option<u64>,
    pub plane: String,
    pub material: String,
}

#[derive(Serialize, Deserialize, Default)]
struct KeptFile {
    format: u32,
    faces: Vec<Kept>,
}

pub fn kept_path(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    map.with_file_name(format!("{stem}.nodraw.json"))
}

pub fn read_kept(map: &Path) -> Vec<Kept> {
    std::fs::read_to_string(kept_path(map)).ok().and_then(|t| serde_json::from_str::<KeptFile>(&t).ok()).map(|f| f.faces).unwrap_or_default()
}

fn write_kept(map: &Path, faces: &[Kept]) -> Result<(), String> {
    let p = kept_path(map);
    if faces.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&KeptFile { format: 1, faces: faces.to_vec() }).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
}

/// Faces repainted since the map was last saved wait here, in the editor's own folder, until the save: the file
/// beside the map only ever lists faces that are nodraw in the map as saved. It survives a crash, so a restored copy
/// of unsaved work can still be given back.
fn pending_path(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    crate::app::data::dir().join("nodraw").join(format!("{}.json", crate::catalog::copy_key(&stem, map)))
}

fn read_pending(map: &Path) -> Vec<Kept> {
    std::fs::read_to_string(pending_path(map)).ok().and_then(|t| serde_json::from_str::<KeptFile>(&t).ok()).map(|f| f.faces).unwrap_or_default()
}

fn write_pending(map: &Path, faces: &[Kept]) -> Result<(), String> {
    let p = pending_path(map);
    if faces.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let text = serde_json::to_string_pretty(&KeptFile { format: 1, faces: faces.to_vec() }).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| format!("{}: {e}", p.display()))
}

/// The file's records and the ones waiting for a save; a newer record of a face replaces the older one.
fn merged(file: Vec<Kept>, pending: &[Kept]) -> Vec<Kept> {
    let mut out = file;
    for k in pending {
        out.retain(|o| !(o.brush == k.brush && same_plane(&o.plane, &k.plane)));
        out.push(k.clone());
    }
    out
}

/// What the file beside the map should hold: only the records of faces that are nodraw in doc.
pub fn to_keep(doc: &Doc, all: &[Kept]) -> Vec<Kept> {
    restorable(doc, all).into_iter().map(|(i, _, _)| all[i].clone()).collect()
}

fn same_plane(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// Kept faces that are nodraw in the map now, with the brush text and side they are on.
pub fn restorable(doc: &Doc, kept: &[Kept]) -> Vec<(usize, u64, usize)> {
    let mut out = Vec::new();
    for (i, k) in kept.iter().enumerate() {
        let at = |id: u64| -> Option<usize> {
            let kvs = brushedit::side_kvs(doc.solid(id)?);
            kvs.iter().position(|kv| {
                key_of(kv, "plane").is_some_and(|p| same_plane(&p, &k.plane)) && key_of(kv, "material").is_some_and(|m| m.eq_ignore_ascii_case(NODRAW))
            })
        };
        if let Some(s) = at(k.brush) {
            out.push((i, k.brush, s));
            continue;
        }
        // the brush may have a new id after a reload by the generator: the side id and its plane still tell it
        if let Some(sid) = k.side_id {
            let hit = doc.solids().map(|(id, _)| id).find(|id| {
                doc.solid(*id).is_some_and(|t| brushedit::side_kvs(t).iter().any(|kv| key_of(kv, "id").and_then(|v| v.trim().parse::<u64>().ok()) == Some(sid)))
            });
            if let Some(id) = hit {
                if let Some(s) = at(id) {
                    out.push((i, id, s));
                }
            }
        }
    }
    out
}

/// Every face that can be given back: from the file beside the map and from this session.
fn all_kept(doc: &Doc) -> Vec<Kept> {
    merged(read_kept(&doc.path), &with(|h| h.pending.clone()))
}

// ------------------------------------------------------------------------------------------ state

pub struct Hidden {
    /// The document the search ran on: (epoch, revision).
    pub rev: (u64, u64),
    pub found: Vec<Found>,
    pub skipped: Skipped,
    pub cur: usize,
    pub ms: u64,
    pub busy: bool,
    /// Kept faces that can go back now.
    pub back: usize,
    pub back_rev: Option<(u64, u64)>,
    pub note: Option<String>,
    pub scanned: bool,
    /// Repainted since the last save, for the open map.
    pending: Vec<Kept>,
    /// The map as last seen: (opening, saved revision, file), to notice a save and «Сохранить как».
    saved: Option<(u64, u64, PathBuf)>,
}

impl Default for Hidden {
    fn default() -> Self {
        Hidden { rev: (0, 0), found: Vec::new(), skipped: Skipped::default(), cur: 0, ms: 0, busy: false, back: 0, back_rev: None, note: None, scanned: false, pending: Vec::new(), saved: None }
    }
}

type Slot = Arc<Mutex<Option<((u64, u64), Scan, u64)>>>;

fn cell() -> &'static Mutex<Hidden> {
    static C: OnceLock<Mutex<Hidden>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Hidden::default()))
}

fn job() -> &'static Mutex<Option<Slot>> {
    static J: OnceLock<Mutex<Option<Slot>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

pub fn with<R>(f: impl FnOnce(&mut Hidden) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

/// Another map was opened: what was found on the last one means nothing here. What waits for a save is read
/// again for the new map by drive.
pub fn forget() {
    *job().lock().unwrap() = None;
    with(|h| {
        h.busy = false;
        h.found.clear();
        h.scanned = false;
        h.note = None;
    });
}

fn start(world: &mut World) -> Result<(), String> {
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = (ed.doc.epoch, ed.revision);
    let brushes = brushes_of(&ed.doc);
    let (sides, decals) = marks_of(&ed.doc);
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("игра ещё не прочитана")?;
    let slot: Slot = Arc::new(Mutex::new(None));
    *job().lock().unwrap() = Some(slot.clone());
    with(|h| {
        h.busy = true;
        h.note = None;
    });
    std::thread::Builder::new()
        .name("wfedit-hidden".into())
        .spawn(move || {
            let t = Instant::now();
            let mut looks: HashMap<String, Look> = HashMap::new();
            for b in &brushes {
                for kv in brushedit::side_kvs(&b.text) {
                    let m = key_of(&kv, "material").unwrap_or_default().to_ascii_lowercase();
                    if !looks.contains_key(&m) {
                        let l = look_of(&vfs, &m);
                        looks.insert(m, l);
                    }
                }
            }
            let s = scan(&brushes, &|m| looks.get(m).copied().unwrap_or(Look::Other), &sides, &decals);
            *slot.lock().unwrap() = Some((rev, s, t.elapsed().as_millis() as u64));
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Picks up a finished search and keeps the «Вернуть как было» count in step with the map.
pub fn drive(world: &mut World) {
    let done = {
        let j = job().lock().unwrap();
        j.as_ref().and_then(|s| s.lock().unwrap().take())
    };
    if let Some((rev, s, ms)) = done {
        *job().lock().unwrap() = None;
        crate::wlog!("невидимые грани: {} найдено, {} убирает компилятор, {} мс", s.found.len(), s.skipped.compiler, ms);
        with(|h| {
            h.rev = rev;
            h.found = s.found;
            h.skipped = s.skipped;
            h.cur = 0;
            h.ms = ms;
            h.busy = false;
            h.scanned = true;
        });
    }
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let rev = (ed.doc.epoch, ed.revision);
    let now = (ed.doc.opened, ed.saved_revision, ed.doc.path.clone());
    let before = with(|h| h.saved.clone());
    match before {
        Some((opened, saved, path)) if opened == now.0 => {
            if (saved != now.1 || path != now.2) && ed.saved_revision == ed.revision {
                // saved (perhaps under a new name): the file beside it lists what can be given back in it
                let all = merged(read_kept(&path), &with(|h| h.pending.clone()));
                let keep = to_keep(&ed.doc, &all);
                match write_kept(&now.2, &keep) {
                    Ok(()) => {
                        // a face put back by an undo before the save waits on, for a redo
                        let left: Vec<Kept> = all.into_iter().filter(|k| !keep.iter().any(|o| o.brush == k.brush && same_plane(&o.plane, &k.plane))).collect();
                        if path != now.2 {
                            let _ = write_pending(&path, &[]);
                        }
                        let _ = write_pending(&now.2, &left);
                        with(|h| h.pending = left);
                    }
                    Err(e) => crate::wlog!("невидимые грани: не записал {}: {e}", kept_path(&now.2).display()),
                }
                with(|h| h.back_rev = None);
            }
        }
        _ => {
            let pending = read_pending(&now.2);
            with(|h| {
                h.pending = pending;
                h.back_rev = None;
            });
        }
    }
    with(|h| h.saved = Some(now));
    if with(|h| h.back_rev) != Some(rev) {
        let n = restorable(&ed.doc, &all_kept(&ed.doc)).len();
        with(|h| {
            h.back = n;
            h.back_rev = Some(rev);
        });
    }
}

fn apply(world: &mut World) -> Result<usize, String> {
    let (rev, picked): ((u64, u64), Vec<Found>) = with(|h| (h.rev, h.found.iter().filter(|f| f.on).cloned().collect()));
    if picked.is_empty() {
        return Err("нечего перекрашивать: ни одна грань не отмечена".into());
    }
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    if (ed.doc.epoch, ed.revision) != rev {
        return Err("карта изменилась после поиска — найдите заново".into());
    }
    let mut by: HashMap<u64, Vec<&Found>> = HashMap::new();
    for f in &picked {
        by.entry(f.brush).or_default().push(f);
    }
    let mut solids = Vec::new();
    let mut kept = with(|h| h.pending.clone());
    for (id, faces) in &by {
        let (Some(text), Some(owner)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { continue };
        let mut t = text.to_string();
        for f in faces {
            t = brushedit::set_side(&t, f.side, &[("material", NODRAW.to_string())]);
            let k = Kept { brush: *id, side_id: f.side_id, plane: f.plane.clone(), material: f.material.clone() };
            kept.retain(|o| !(o.brush == k.brush && same_plane(&o.plane, &k.plane)));
            kept.push(k);
        }
        solids.push((*id, Some(t), owner.clone()));
    }
    let path = ed.doc.path.clone();
    // the old materials go to disk first: a map repainted without them could not be given back, even after a crash
    let was = with(|h| h.pending.clone());
    write_pending(&path, &kept)?;
    crate::brushes::ensure_material(world, NODRAW);
    if let Err(e) = editor::apply_mixed(world, LABEL, Vec::new(), solids) {
        let _ = write_pending(&path, &was);
        return Err(e);
    }
    with(|h| h.pending = kept);
    let n = picked.len();
    with(|h| {
        h.found.clear();
        h.scanned = false;
        h.back_rev = None;
        h.note = Some(format!("Перекрашено граней: {n}. Отменить — {}; вернуть потом — «Вернуть как было».", crate::cmds::kt(crate::cmds::Cmd::Undo)));
    });
    Ok(n)
}

fn restore(world: &mut World) -> Result<usize, String> {
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let kept = all_kept(&ed.doc);
    let back = restorable(&ed.doc, &kept);
    if back.is_empty() {
        return Err("на карте нет граней, перекрашенных здесь".into());
    }
    let mut by: HashMap<u64, Vec<(usize, &str)>> = HashMap::new();
    for (i, id, s) in &back {
        by.entry(*id).or_default().push((*s, kept[*i].material.as_str()));
    }
    let mut solids = Vec::new();
    let mut mats = Vec::new();
    for (id, sides) in &by {
        let (Some(text), Some(owner)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { continue };
        let mut t = text.to_string();
        for (s, m) in sides {
            t = brushedit::set_side(&t, *s, &[("material", m.to_string())]);
            mats.push(m.to_string());
        }
        solids.push((*id, Some(t), owner.clone()));
    }
    for m in mats {
        crate::brushes::ensure_material(world, &m);
    }
    editor::apply_mixed(world, BACK_LABEL, Vec::new(), solids)?;
    let n = back.len();
    with(|h| {
        h.back_rev = None;
        h.found.clear();
        h.scanned = false;
        h.note = Some(format!("Возвращено граней: {n}."));
    });
    Ok(n)
}

fn show(world: &mut World, i: usize) -> Result<Value, String> {
    let f = with(|h| {
        h.cur = i.min(h.found.len().saturating_sub(1));
        h.found.get(h.cur).cloned()
    })
    .ok_or("ничего не найдено")?;
    let (lo, hi) = bounds(f.poly.iter().copied());
    super::focus_box(world, lo, hi)
}

pub fn json_of(h: &Hidden) -> Value {
    let on: Vec<&Found> = h.found.iter().filter(|f| f.on).collect();
    json!({
        "busy": h.busy, "scanned": h.scanned, "rev": h.rev.1, "ms": h.ms, "cur": h.cur,
        "count": h.found.len(), "on": on.len(),
        "area": on.iter().map(|f| f.area).sum::<f64>().round(),
        "luxels": on.iter().map(|f| f.luxels).sum::<f64>(),
        "compiler": h.skipped.compiler, "decal": h.skipped.decal, "overlay": h.skipped.overlay,
        "back": h.back, "note": h.note,
        "faces": h.found.iter().take(4000).map(|f| json!({"brush": f.brush, "side": f.side, "side_id": f.side_id, "material": f.material, "area": f.area, "why": f.why, "on": f.on, "normal": f.normal, "poly": f.poly})).collect::<Vec<_>>(),
    })
}

/// The control port and the panel's buttons: hidden, hidden_scan, hidden_apply, hidden_restore, hidden_show,
/// hidden_toggle.
pub fn op(world: &mut World, op: &str, index: Option<usize>, on: Option<bool>) -> Result<Value, String> {
    match op {
        "hidden" => {}
        "hidden_scan" => start(world)?,
        "hidden_apply" => {
            let n = apply(world)?;
            return Ok(json!({"applied": n}));
        }
        "hidden_restore" => {
            let n = restore(world)?;
            return Ok(json!({"restored": n}));
        }
        "hidden_show" => return show(world, index.unwrap_or_else(|| with(|h| h.cur))),
        "hidden_toggle" => with(|h| {
            let i = index.unwrap_or(h.cur);
            if let Some(f) = h.found.get_mut(i) {
                f.on = on.unwrap_or(!f.on);
            }
        }),
        "hidden_all" => with(|h| h.found.iter_mut().for_each(|f| f.on = on.unwrap_or(true))),
        o => return Err(format!("unknown hidden op {o}")),
    }
    Ok(with(|h| json_of(h)))
}

// ------------------------------------------------------------------------------------------ view

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct HiddenLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(HiddenLines, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.add_systems(Update, (drive, draw));
}

fn draw(mut g: Gizmos<HiddenLines>, view: Option<Res<crate::editor::ViewState>>, ed: Option<Res<Editor>>) {
    if view.is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let now = ed.map(|e| (e.doc.epoch, e.revision));
    let h = cell().lock().unwrap();
    // marks of a search the map has moved on from would point at faces that are no longer so
    if now != Some(h.rev) {
        return;
    }
    for (i, f) in h.found.iter().enumerate() {
        let c = if i == h.cur { Color::srgb(0.2, 0.95, 1.0) } else if f.on { Color::srgb(1.0, 0.55, 0.1) } else { Color::srgb(0.55, 0.55, 0.55) };
        let pts: Vec<Vec3> = f.poly.iter().map(|p| Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))).collect();
        for k in 0..pts.len() {
            g.line(pts[k], pts[(k + 1) % pts.len()], c);
        }
        if i == h.cur || h.found.len() < 400 {
            // a cross makes a small face stand out at a distance
            for k in 0..pts.len() / 2 {
                g.line(pts[k], pts[k + pts.len() / 2], c.with_alpha(0.6));
            }
        }
    }
}

fn words_ru(n: usize, one: &str, few: &str, many: &str) -> String {
    let (m10, m100) = (n % 10, n % 100);
    let w = if m10 == 1 && m100 != 11 {
        one
    } else if (2..=4).contains(&m10) && !(12..=14).contains(&m100) {
        few
    } else {
        many
    };
    format!("{} {w}", crate::limits::fmt_n(n as f64))
}

/// Square metres of square units (one unit is 1.905 cm).
fn sq_m(a: f64) -> f64 {
    a * 0.01905 * 0.01905
}

/// The «Невидимые грани» part of the «Оптимизация» panel.
pub fn panel(ui: &mut egui::Ui, ready: bool, rev: (u64, u64), actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, index: Option<usize>, on: Option<bool>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), index, on, ..Default::default() }));
    };
    let h = cell().lock().unwrap();
    if super::summary::take_focus("hidden") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.label(egui::RichText::new("Невидимые грани").strong());
    ui.label(theme::faint("Стороны блоков, которых игрок не увидит ни с какой точки: к ним вплотную приставлен другой блок или они спрятаны внутри него. Игра всё равно их рисует и считает для них свет. Их можно закрасить «пустотой» (nodraw) — в игре ничего не изменится, а карте станет легче."));
    let b = ui.add_enabled(ready && !h.busy, egui::Button::new(if h.busy { "Ищу…" } else { "Найти невидимые грани" }).min_size(egui::vec2(ui.available_width(), 28.0)));
    theme::mark(ui.ctx(), "opt:hidden:scan", b.rect);
    if b.clicked() {
        send(actions, "hidden_scan", None, None);
    }
    if let Some(n) = &h.note {
        ui.label(theme::dim(n));
    }
    if h.scanned && !h.busy {
        let stale = h.rev != rev;
        if h.found.is_empty() {
            ui.label(theme::dim("Таких граней нет — здесь нечего облегчать."));
        } else {
            let on: Vec<&Found> = h.found.iter().filter(|f| f.on).collect();
            let lux: f64 = on.iter().map(|f| f.luxels).sum();
            ui.label(format!(
                "Найдено {} · отмечено {} · свету считать меньше на ≈ {} точек",
                words_ru(h.found.len(), "грань", "грани", "граней"),
                on.len(),
                crate::limits::fmt_n(lux)
            ));
            let f = &h.found[h.cur.min(h.found.len() - 1)];
            ui.horizontal(|ui| {
                let p = ui.add_enabled(h.cur > 0, egui::Button::new("‹"));
                theme::mark(ui.ctx(), "opt:hidden:prev", p.rect);
                if p.clicked() {
                    send(actions, "hidden_show", Some(h.cur - 1), None);
                }
                ui.label(format!("{} из {}", h.cur + 1, h.found.len()));
                let n = ui.add_enabled(h.cur + 1 < h.found.len(), egui::Button::new("›"));
                theme::mark(ui.ctx(), "opt:hidden:next", n.rect);
                if n.clicked() {
                    send(actions, "hidden_show", Some(h.cur + 1), None);
                }
                let s = ui.button("Показать").on_hover_text("Камера летит к грани; она обведена голубым, остальные найденные — оранжевым");
                theme::mark(ui.ctx(), "opt:hidden:show", s.rect);
                if s.clicked() {
                    send(actions, "hidden_show", Some(h.cur), None);
                }
            });
            let why = match f.why {
                Why::Against => "к ней вплотную приставлен другой блок",
                Why::Inside => "она внутри другого блока",
            };
            ui.label(theme::dim(&format!("{} · {:.2} м² · {why}", super::mat_words(&f.material), sq_m(f.area))));
            let mut on1 = f.on;
            let c = ui.checkbox(&mut on1, "Перекрасить эту грань");
            theme::mark(ui.ctx(), "opt:hidden:tick", c.rect);
            if c.changed() {
                send(actions, "hidden_toggle", Some(h.cur), Some(on1));
            }
            if stale {
                ui.label(theme::dim("Карта изменилась после поиска — найдите заново."));
            }
            let a = ui
                .add_enabled(!stale && !on.is_empty(), egui::Button::new(format!("Перекрасить {}", words_ru(on.len(), "грань", "грани", "граней"))).min_size(egui::vec2(ui.available_width(), 28.0)))
                .on_hover_text(crate::cmds::fill("Одним шагом: {key:edit.undo} отменит. Прежние материалы запоминаются рядом с картой — «Вернуть как было» вернёт их и после сохранения."));
            theme::mark(ui.ctx(), "opt:hidden:apply", a.rect);
            if a.clicked() {
                send(actions, "hidden_apply", None, None);
            }
        }
        if h.skipped.compiler > 0 {
            ui.add(egui::Label::new(theme::faint(&format!(
                "Ещё {} спрятаны за другими блоками. У стен карты их сборка убирает сама, у деталей — не все: такие закрашивает «Сторона закрыта другим блоком» выше.",
                words_ru(h.skipped.compiler, "грань", "грани", "граней")
            )))
            .wrap());
        }
        if h.skipped.overlay + h.skipped.decal > 0 {
            let n = h.skipped.overlay + h.skipped.decal;
            ui.label(theme::faint(&format!("Не трогаю {}: {}.", words_ru(n, "грань", "грани", "граней"), if n == 1 { "на ней наклейка" } else { "на них наклейки" })));
        }
    }
    if h.back > 0 {
        let r = ui.button(format!("Вернуть как было ({})", h.back)).on_hover_text("Вернуть прежние материалы граням, перекрашенным здесь «пустотой». Одним шагом.");
        theme::mark(ui.ctx(), "opt:hidden:restore", r.rect);
        if r.clicked() {
            send(actions, "hidden_restore", None, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(id: u64, lo: V3, hi: V3, mat: &str) -> String {
        let (a, b) = (lo, hi);
        let planes = [
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], b[0], b[1], b[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], a[0], a[1], b[2], a[0], a[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], a[2], b[0], a[1], a[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], b[2], a[0], b[1], b[2], a[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], a[1], a[2], a[0], a[1], a[2], a[0], a[1], b[2]),
        ];
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, p) in planes.iter().enumerate() {
            s += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"{mat}\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t}}\n", id * 10 + k as u64);
        }
        s + "\t}\n"
    }

    fn b(id: u64, kind: Kind, lo: V3, hi: V3, mat: &str) -> BrushIn {
        BrushIn { id, kind, text: cube(id, lo, hi, mat) }
    }

    fn look(m: &str) -> Look {
        match m {
            "tools/toolsnodraw" => Look::Nodraw,
            "glass/a" => Look::Other,
            _ => Look::Solid,
        }
    }

    fn run(v: &[BrushIn]) -> Scan {
        scan(v, &look, &HashSet::new(), &[])
    }

    fn found(s: &Scan) -> Vec<(u64, usize)> {
        let mut v: Vec<(u64, usize)> = s.found.iter().map(|f| (f.brush, f.side)).collect();
        v.sort();
        v
    }

    #[test]
    fn a_crate_on_the_floor_hides_the_floor_under_it_and_its_own_bottom() {
        // floor 0..512, a detail crate 64..128 standing on it
        let s = run(&[b(1, Kind::World, [0.0, 0.0, -16.0], [512.0, 512.0, 0.0], "a"), b(2, Kind::Detail, [64.0, 64.0, 0.0], [128.0, 128.0, 64.0], "a")]);
        // the crate's bottom is against the floor; but vbsp clips detail inside the world, so it is not offered.
        // the floor's top is bigger than the crate: only partly hidden, not offered either
        assert!(s.found.is_empty(), "{:?}", found(&s));
        assert_eq!(s.skipped.compiler, 1, "the crate bottom is the compiler's");
    }

    #[test]
    fn a_floor_tile_under_a_bigger_detail_slab_is_offered() {
        let s = run(&[b(1, Kind::World, [0.0, 0.0, -16.0], [64.0, 64.0, 0.0], "a"), b(2, Kind::Detail, [-8.0, -8.0, 0.0], [72.0, 72.0, 8.0], "a")]);
        // side 0 is the top (z = hi) of brush 1
        assert_eq!(found(&s), vec![(1, 0)]);
        assert_eq!(s.found[0].why, Why::Against);
    }

    #[test]
    fn detail_faces_are_the_compilers_and_a_world_face_against_detail_is_offered() {
        let s = run(&[b(1, Kind::Detail, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "a")]);
        assert!(s.found.is_empty(), "vbsp cuts detail against detail: {:?}", found(&s));
        assert_eq!(s.skipped.compiler, 2);
        // brush 1 +x side is 3, brush 2 -x side is 2
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "a")]);
        assert_eq!(found(&s), vec![(1, 3)]);
        assert_eq!(s.skipped.compiler, 1, "the detail face against the world");
    }

    #[test]
    fn a_hair_gap_keeps_the_face() {
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.01, 0.0, 0.0], [128.0, 64.0, 64.0], "a")]);
        assert!(s.found.is_empty(), "0.01 units of air in front of the face: {:?}", found(&s));
        let s = run(&[
            b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"),
            b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 31.99, 64.0], "a"),
            b(3, Kind::Detail, [64.0, 32.0, 0.0], [128.0, 64.0, 64.0], "a"),
        ]);
        assert!(s.found.is_empty(), "a 0.01 slit between two covers shows the face: {:?}", found(&s));
    }

    #[test]
    fn a_face_split_between_two_covers_is_hidden() {
        let s = run(&[
            b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"),
            b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 32.0, 64.0], "a"),
            b(3, Kind::Detail, [64.0, 32.0, 0.0], [128.0, 64.0, 64.0], "a"),
        ]);
        assert_eq!(found(&s), vec![(1, 3)]);
    }

    #[test]
    fn a_face_that_sticks_out_stays() {
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 48.0], "a")]);
        assert!(s.found.is_empty(), "the top 16 units of the face show: {:?}", found(&s));
        let s = run(&[b(1, Kind::Detail, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::World, [64.0, 0.0, 0.0], [128.0, 64.0, 48.0], "a")]);
        assert_eq!(found(&s), vec![(2, 2)], "the lower block's face is all against the taller one");
    }

    #[test]
    fn glass_doors_and_tools_neither_hide_nor_get_nodraw() {
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "glass/a")]);
        assert!(s.found.is_empty(), "glass shows what is behind it: {:?}", found(&s));
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "tools/toolsnodraw")]);
        assert!(s.found.is_empty(), "an all-nodraw block hides nothing: {:?}", found(&s));
        // a door is not in the input at all: brushes_of leaves out every brush entity but func_detail
    }

    #[test]
    fn a_face_inside_a_bigger_block_is_hidden() {
        let s = run(&[b(1, Kind::World, [16.0, 16.0, 16.0], [32.0, 32.0, 32.0], "a"), b(2, Kind::Detail, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a")]);
        assert_eq!(found(&s).len(), 6, "all six sides of the small block");
        assert!(s.found.iter().all(|f| f.why == Why::Inside));
    }

    #[test]
    fn a_block_behind_a_face_on_its_plane_hides_nothing() {
        // two blocks overlapping, one face of 1 lies on the plane of a face of 2 that looks the same way
        let s = run(&[b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [-32.0, -32.0, -32.0], [96.0, 96.0, 64.0], "a")]);
        assert!(!found(&s).contains(&(1, 0)), "the top of 1 is level with the top of 2 and looks up into the room");
        assert_eq!(found(&s).len(), 5, "the other five are inside 2");
    }

    #[test]
    fn overlays_and_decals_keep_their_face() {
        let v = [b(1, Kind::World, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "a"), b(2, Kind::Detail, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "a")];
        let s = scan(&v, &look, &HashSet::from([13]), &[]);
        assert!(s.found.is_empty());
        assert_eq!(s.skipped.overlay, 1);
        let s = scan(&v, &look, &HashSet::new(), &[[64.0, 32.0, 32.0]]);
        assert!(s.found.is_empty());
        assert_eq!(s.skipped.decal, 1);
    }
    #[test]
    fn kept_faces_go_back_only_while_they_are_nodraw() {
        let text = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}{}}}\n", cube(5, [0.0; 3], [64.0; 3], "a"), cube(6, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "a"));
        let mut d = Doc::from_text(PathBuf::from("t.vmf"), text).unwrap();
        let plane = |id: u64, s: usize| key_of(&brushedit::side_kvs(d_solid(&d, id))[s], "plane").unwrap();
        fn d_solid(d: &Doc, id: u64) -> &str {
            d.solid(id).unwrap()
        }
        let k = Kept { brush: 5, side_id: Some(53), plane: plane(5, 3), material: "a".into() };
        assert!(restorable(&d, &[k.clone()]).is_empty(), "the face is not nodraw yet");
        let t = brushedit::set_side(d.solid(5).unwrap(), 3, &[("material", NODRAW.to_string())]);
        d.put_solid(5, Some(t)).unwrap();
        assert_eq!(restorable(&d, &[k]), vec![(0, 5, 3)]);
    }
}
