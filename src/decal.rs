//! «Наклейка»: a picture laid on block faces, written as `info_overlay`. The overlay names the faces it lies
//! on by side id, and those ids change whenever a block is rebuilt (an opening, a clip, a new shape): after
//! every edit the overlays it touched are bound again to the faces under them, in the same undo step.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::brushes::Brushes;
use crate::doc::{Ent, SolidOwner};
use crate::editor::{self, Change, Editor, History, Selection, ViewState, WorldPart};
use crate::scene::{Acc, to_bevy32};

type V3 = [f64; 3];

pub const CLASS: &str = "info_overlay";
pub const POINT: &str = "infodecal";

pub fn material(e: &Ent) -> Option<&str> {
    if is_overlay(e) {
        e.get("material")
    } else if e.class().eq_ignore_ascii_case(POINT) {
        e.get("texture")
    } else {
        None
    }.map(str::trim).filter(|m| !m.is_empty())
}
/// Drawn this far off the surface, so the two do not flicker into each other.
const LIFT: f64 = 0.4;
/// How far a terrain surface may stand off its brush face: elevation plus the tallest offset vbsp allows.
const DISP_REACH: f64 = 1024.0;
/// Half-size limits, units.
pub const MIN_HALF: f64 = 2.0;
pub const MAX_HALF: f64 = 1024.0;
/// How far «прикрепить заново» looks for a surface in front of or behind the picture.
const REATTACH_REACH: f64 = 96.0;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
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
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l > 1e-9).then(|| mul(a, 1.0 / l))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub o: V3,
    pub n: V3,
    pub u: V3,
    pub v: V3,
    /// Corners in (u, v) about `o`, in the order vbsp reads uv0..uv3.
    pub uv: [[f64; 2]; 4],
    pub material: String,
    pub sides: Vec<u32>,
}

impl Quad {
    pub fn corners(&self) -> [V3; 4] {
        self.uv.map(|t| vadd(self.o, vadd(mul(self.u, t[0]), mul(self.v, t[1]))))
    }

    pub fn half(&self) -> [f64; 2] {
        let w = self.uv.iter().fold(0.0f64, |m, t| m.max(t[0].abs()));
        let h = self.uv.iter().fold(0.0f64, |m, t| m.max(t[1].abs()));
        [w, h]
    }

    /// Turn about the normal from the upright position, degrees.
    pub fn angle(&self) -> f64 {
        let u0 = base_u(self.n);
        let v0 = cross(self.n, u0);
        dot(self.u, v0).atan2(dot(self.u, u0)).to_degrees()
    }
}

fn vec3(e: &Ent, k: &str) -> Option<V3> {
    let mut it = e.get(k)?.split_whitespace().map(|s| s.parse::<f64>().ok());
    Some([it.next()??, it.next()??, it.next()??])
}

pub fn is_overlay(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case(CLASS)
}

pub fn quad(e: &Ent) -> Option<Quad> {
    if !is_overlay(e) {
        return None;
    }
    // the move tool shifts `origin`; vbsp reads BasisOrigin, which `write` keeps equal to it
    let o = vec3(e, "origin").or_else(|| vec3(e, "BasisOrigin"))?;
    let n = unit(vec3(e, "BasisNormal")?)?;
    let u = unit(vec3(e, "BasisU")?)?;
    let v = unit(vec3(e, "BasisV")?)?;
    let mut uv = [[0.0; 2]; 4];
    for (k, t) in uv.iter_mut().enumerate() {
        let p = vec3(e, &format!("uv{k}"))?;
        *t = [p[0], p[1]];
    }
    let sides = e.get("sides").unwrap_or("").split_whitespace().filter_map(|s| s.parse().ok()).collect();
    Some(Quad { o, n, u, v, uv, material: e.get("material").unwrap_or("").to_string(), sides })
}

/// The picture's upright direction on a face: along world X on floors and ceilings, level on walls.
fn base_u(n: V3) -> V3 {
    if n[2].abs() > 0.7 {
        unit(sub([1.0, 0.0, 0.0], mul(n, n[0]))).unwrap_or([1.0, 0.0, 0.0])
    } else {
        unit(cross([0.0, 0.0, 1.0], n)).unwrap_or([1.0, 0.0, 0.0])
    }
}

/// U and V for a turn of `angle` degrees. V = N × U as Hammer writes it; the picture's top is towards +V.
pub fn axes(n: V3, angle: f64) -> (V3, V3) {
    let u0 = base_u(n);
    let v0 = cross(n, u0);
    let (s, c) = angle.to_radians().sin_cos();
    let u = unit(vadd(mul(u0, c), mul(v0, s))).unwrap_or(u0);
    (u, cross(n, u))
}

pub fn shaped(o: V3, n: V3, half: [f64; 2], angle: f64, material: &str, sides: Vec<u32>) -> Quad {
    let (u, v) = axes(n, angle);
    let [w, h] = half.map(|x| x.clamp(MIN_HALF, MAX_HALF));
    Quad { o, n, u, v, uv: [[-w, -h], [-w, h], [w, h], [w, -h]], material: material.to_string(), sides }
}

fn num(x: f64) -> String {
    let s = format!("{x:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn vstr(v: V3) -> String {
    v.map(num).join(" ")
}

pub fn write(e: &mut Ent, q: &Quad) {
    e.set("material", q.material.clone());
    e.set("sides", q.sides.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(" "));
    e.set("BasisOrigin", vstr(q.o));
    e.set("BasisNormal", vstr(q.n));
    e.set("BasisU", vstr(q.u));
    e.set("BasisV", vstr(q.v));
    for (k, t) in q.uv.iter().enumerate() {
        e.set(&format!("uv{k}"), format!("{} {} 0", num(t[0]), num(t[1])));
    }
    e.set("origin", vstr(q.o));
}

pub fn make(q: &Quad) -> Ent {
    let mut e = Ent { kv: vec![("classname".into(), CLASS.into()), ("angles".into(), "0 0 0".into())], subs: String::new() };
    for (k, v) in [("RenderOrder", "0"), ("StartU", "0"), ("EndU", "1"), ("StartV", "0"), ("EndV", "1"), ("fademindist", "-1")] {
        e.set(k, v);
    }
    write(&mut e, q);
    e
}

// ------------------------------------------------------------------------------------------ faces

struct Hold {
    side: u32,
    n: V3,
    d: f64,
    poly: Vec<V3>,
    disp: bool,
}

/// Faces a picture can lie on: not tool faces, and on a terrain brush only its terrain face (vbsp drops the rest).
fn holds(text: &str) -> Vec<Hold> {
    let Some(s) = crate::brushedit::parse(text) else { return Vec::new() };
    let terrain = s.sides.iter().any(|x| x.dispinfo.is_some());
    let (faces, _) = crate::brush::solid_faces(&s);
    faces
        .into_iter()
        .filter_map(|f| {
            let side = &s.sides[f.side_index];
            let disp = side.dispinfo.is_some();
            if side.material.to_ascii_uppercase().starts_with("TOOLS/") || (terrain && !disp) || f.verts.len() < 3 {
                return None;
            }
            Some(Hold { side: side.id, n: f.normal, d: dot(f.normal, f.verts[0]), poly: f.verts, disp })
        })
        .collect()
}

/// Brushes the game draws a picture on: the world's and func_detail's. A door or a lift moves, and vbsp
/// does not lay overlays on it.
fn takes(ed: &Editor, owner: &SolidOwner) -> bool {
    match owner {
        SolidOwner::World => true,
        o => ed.doc.owner_kv(o).is_some_and(|kv| kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("classname") && v.eq_ignore_ascii_case("func_detail"))),
    }
}

/// Two convex outlines share some area (touching edges do not count).
fn overlap(a: &[[f64; 2]], b: &[[f64; 2]]) -> bool {
    for poly in [a, b] {
        for k in 0..poly.len() {
            let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
            let ax = [q[1] - p[1], p[0] - q[0]];
            let len = (ax[0] * ax[0] + ax[1] * ax[1]).sqrt();
            if len < 1e-9 {
                continue;
            }
            let span = |s: &[[f64; 2]]| s.iter().map(|x| (x[0] * ax[0] + x[1] * ax[1]) / len).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
            let ((a0, a1), (b0, b1)) = (span(a), span(b));
            if a1 <= b0 + 0.01 || b1 <= a0 + 0.01 {
                return false;
            }
        }
    }
    true
}

/// Side ids of the faces the picture lies on: facing its way, in its plane (terrain: anywhere in reach of its
/// base face), and sharing area with it.
pub fn under(b: &Brushes, ed: &Editor, q: &Quad) -> Vec<u32> {
    let c = q.corners();
    let lo = [0, 1, 2].map(|k| c.iter().fold(f64::MAX, |m, p| m.min(p[k])));
    let hi = [0, 1, 2].map(|k| c.iter().fold(f64::MIN, |m, p| m.max(p[k])));
    let mine: Vec<[f64; 2]> = q.uv.to_vec();
    let mut out = Vec::new();
    for (id, i) in &b.info {
        let reach = if i.geo.disp { DISP_REACH } else { 2.0 };
        if (0..3).any(|k| i.geo.lo[k] > hi[k] + reach || i.geo.hi[k] < lo[k] - reach) || !takes(ed, &i.owner) {
            continue;
        }
        let Some(text) = ed.doc.solid(*id) else { continue };
        for h in holds(text) {
            if dot(h.n, q.n) < 0.99 {
                continue;
            }
            let off = (dot(h.n, q.o) - h.d).abs();
            if off > if h.disp { DISP_REACH } else { 1.0 } {
                continue;
            }
            let flat: Vec<[f64; 2]> = h.poly.iter().map(|p| [dot(sub(*p, q.o), q.u), dot(sub(*p, q.o), q.v)]).collect();
            if overlap(&mine, &flat) {
                out.push(h.side);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// How far along its normal the face the picture names has gone (a pushed face, a block moved forward): the
/// picture goes with it.
fn drift(b: &Brushes, ed: &Editor, q: &Quad) -> Option<f64> {
    let want: HashSet<u32> = q.sides.iter().copied().collect();
    let c = q.corners();
    let reach = 512.0;
    for (id, i) in &b.info {
        if i.geo.disp || (0..3).any(|k| i.geo.lo[k] > c.iter().fold(f64::MIN, |m, p| m.max(p[k])) + reach || i.geo.hi[k] < c.iter().fold(f64::MAX, |m, p| m.min(p[k])) - reach) {
            continue;
        }
        let Some(text) = ed.doc.solid(*id) else { continue };
        if let Some(h) = holds(text).into_iter().find(|h| want.contains(&h.side) && dot(h.n, q.n) > 0.99) {
            return Some(h.d - dot(h.n, q.o));
        }
    }
    None
}

/// Every side id the map's blocks have now.
pub fn side_ids(ed: &Editor) -> HashSet<u32> {
    let mut out = HashSet::new();
    for (id, _) in ed.doc.solids() {
        let Some(t) = ed.doc.solid(id) else { continue };
        let mut head = false;
        for l in t.lines() {
            let l = l.trim();
            if l == "side" {
                head = true;
            } else if head && l.starts_with("\"id\"") {
                if let Some(v) = l.split('"').nth(3).and_then(|s| s.parse().ok()) {
                    out.insert(v);
                }
                head = false;
            }
        }
    }
    out
}

/// None of the faces the picture names is left.
pub fn lost(q: &Quad, have: &HashSet<u32>) -> bool {
    !q.sides.iter().any(|s| have.contains(s))
}

#[derive(Clone, Debug)]
pub struct Spot {
    pub p: V3,
    pub n: V3,
    pub t: f64,
}

/// Where a Source ray first meets a block face or terrain, with that face's outward normal.
pub fn spot(world: &World, o: V3, d: V3) -> Option<Spot> {
    let d = unit(d)?;
    let b = world.get_resource::<Brushes>()?;
    let ed = world.resource::<Editor>();
    let mut best: Option<Spot> = None;
    if let Some((id, t)) = b.pick_ray(o, d) {
        let p = vadd(o, mul(d, t));
        if let Some(h) = ed.doc.solid(id).map(holds).and_then(|hs| hs.into_iter().filter(|h| dot(h.n, d) < 0.0).min_by(|a, b| (dot(a.n, p) - a.d).abs().total_cmp(&(dot(b.n, p) - b.d).abs()))) {
            best = Some(Spot { p, n: h.n, t });
        }
    }
    if let Some((sid, side, t)) = crate::disp_make::pick(world, o, d) {
        if best.as_ref().is_none_or(|s| t < s.t) {
            let n = ed.doc.solid(sid).and_then(crate::brushedit::parse).and_then(|s| {
                let (faces, _) = crate::brush::solid_faces(&s);
                faces.into_iter().find(|f| f.side_index == side).map(|f| f.normal)
            });
            if let Some(n) = n {
                best = Some(Spot { p: vadd(o, mul(d, t)), n, t });
            }
        }
    }
    best
}

/// The nearest picture a Source ray meets from its front, and how far along.
pub fn hit_overlay(world: &World, o: V3, d: V3, hidden: &HashSet<u64>) -> Option<(u64, f64)> {
    let mut best: Option<(u64, f64)> = None;
    for (&id, part) in &world.get_resource::<Drawn>()?.parts {
        let q = &part.quad;
        if hidden.contains(&id) {
            continue;
        }
        let dn = dot(q.n, d);
        if dn > -1e-6 {
            continue;
        }
        let t = dot(q.n, sub(q.o, o)) / dn;
        if t <= 0.0 || best.is_some_and(|b| t >= b.1) {
            continue;
        }
        let p = sub(vadd(o, mul(d, t)), q.o);
        let at = [[dot(p, q.u), dot(p, q.v)]];
        let tiny: Vec<[f64; 2]> = vec![[at[0][0] - 0.05, at[0][1] - 0.05], [at[0][0] + 0.05, at[0][1] - 0.05], [at[0][0] + 0.05, at[0][1] + 0.05], [at[0][0] - 0.05, at[0][1] + 0.05]];
        if overlap(&q.uv, &tiny) {
            best = Some((id, t));
        }
    }
    best
}

/// The size a picture comes in: its texture's pixels times the material's `$decalscale` (a half when unset), the
/// longest side kept between 16 and 256 units.
pub fn natural_half(world: &World, material: &str) -> [f64; 2] {
    let [mut w, mut h] = texture_half(world, material);
    let long = w.max(h);
    let k = if long > 128.0 { 128.0 / long } else if long < 8.0 { 8.0 / long } else { 1.0 };
    w *= k;
    h *= k;
    [w.round().max(MIN_HALF), h.round().max(MIN_HALF)]
}

fn texture_half(world: &World, material: &str) -> [f64; 2] {
    let (w, h) = crate::brushes::tex_size(world, material);
    let vfs = &world.resource::<crate::assets::Lib>().vfs;
    let scale = crate::material::param(vfs, &crate::vfs::normalize(material), "$decalscale")
        .and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(0.5);
    [w.max(1) as f64 * scale / 2.0, h.max(1) as f64 * scale / 2.0]
}

/// Decal and overlay materials the game and the mounted content have, sorted.
pub fn materials(vfs: &crate::vfs::Vfs) -> Vec<String> {
    let mut v: Vec<String> = vfs
        .list("materials/")
        .into_iter()
        .filter_map(|p| p.strip_suffix(".vmt").map(|s| s.trim_start_matches("materials/").to_string()))
        .filter(|n| n.starts_with("decals/") || n.starts_with("overlays/") || n.contains("/decals/") || n.contains("/overlays/"))
        .filter(|n| !crate::content::import::is_pbr_part(n, |b| vfs.read(&format!("materials/{b}.vmt")).map(|d| String::from_utf8_lossy(&d).into_owned())))
        .collect();
    v.sort();
    v.dedup();
    v
}

// ------------------------------------------------------------------------------------------ keeping faces

#[derive(Resource, Default)]
struct Bound {
    branch: u64,
    epoch: u64,
    /// What the steps not yet looked at touched: gathered every frame, worked through once no sculpt stroke runs.
    ents: HashSet<u64>,
    solids: HashSet<u64>,
}

/// Re-binds pictures new undo steps moved or whose faces they rebuilt, and writes the new side ids into the latest step.
fn keep_bound(world: &mut World) {
    // a sculpt dab is a step of its own: the pictures are gone over once the stroke ends
    let stroking = world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some());
    let (Some(h), Some(ed)) = (world.get_resource::<History>(), world.get_resource::<Editor>()) else { return };
    let (branch, epoch) = (h.branch, ed.doc.epoch);
    let have_brushes = world.contains_resource::<Brushes>();
    let fresh = world.get_resource::<Bound>().is_some_and(|st| st.branch != branch && st.epoch == epoch);
    let touched = h.undo.last().filter(|_| fresh).map(|g| {
        let moved = g.changes.iter().filter(|c| {
            let Some(after) = c.after.as_ref().filter(|e| is_overlay(e)) else { return false };
            c.before.as_ref().is_none_or(|before| {
                ["origin", "BasisOrigin", "BasisNormal", "BasisU", "BasisV", "uv0", "uv1", "uv2", "uv3"]
                    .iter().any(|k| before.get(k) != after.get(k))
            })
        }).map(|c| c.id).collect::<Vec<_>>();
        (moved, g.solids.iter().map(|c| c.id).collect::<Vec<_>>())
    });
    let mut st = world.resource_mut::<Bound>();
    if st.epoch != epoch {
        *st = Bound { branch, epoch, ..Default::default() };
        return;
    }
    if st.branch != branch {
        st.branch = branch;
        if let Some((e, s)) = touched {
            st.ents.extend(e);
            st.solids.extend(s);
        }
    }
    if stroking || (st.ents.is_empty() && st.solids.is_empty()) || !have_brushes {
        return;
    }
    let ents = std::mem::take(&mut st.ents);
    let solids = std::mem::take(&mut st.solids);
    let fixes: Vec<(u64, Ent)> = {
        let ed = world.resource::<Editor>();
        let b = world.resource::<Brushes>();
        let boxes: Vec<(V3, V3)> = solids.iter().filter_map(|id| b.info.get(id).map(|i| (i.geo.lo, i.geo.hi))).collect();
        let have = if solids.is_empty() { None } else { Some(side_ids(ed)) };
        let mut out = Vec::new();
        for (id, e) in ed.doc.points() {
            let Some(q) = quad(e) else { continue };
            let c = q.corners();
            let near = boxes.iter().any(|(lo, hi)| (0..3).all(|k| c.iter().any(|p| p[k] >= lo[k] - 2.0) && c.iter().any(|p| p[k] <= hi[k] + 2.0)));
            let missing = have.as_ref().is_some_and(|h| q.sides.iter().any(|s| !h.contains(s)));
            let moved = vec3(e, "BasisOrigin").is_some_and(|b| dot(sub(b, q.o), sub(b, q.o)) > 1e-6);
            if !(ents.contains(&id) || near || missing || moved) {
                continue;
            }
            let mut nq = q.clone();
            if near && !missing {
                if let Some(off) = drift(b, ed, &q).filter(|o| o.abs() > 0.01) {
                    nq.o = vadd(q.o, mul(q.n, off));
                }
            }
            let now = under(b, ed, &nq);
            if !now.is_empty() {
                nq.sides = now;
            }
            let mut ne = e.clone();
            write(&mut ne, &nq);
            if ne != *e {
                out.push((id, ne));
            }
        }
        out
    };
    for (id, after) in fixes {
        let before = world.resource::<Editor>().doc.get(id).cloned();
        {
            let mut ed = world.resource_mut::<Editor>();
            if ed.doc.put(id, Some(after.clone())).is_err() {
                continue;
            }
            ed.revision += 1;
            ed.retouch(id, &before);
        }
        editor::sync(world, id);
        if let Some(g) = world.resource_mut::<History>().undo.last_mut() {
            g.changes.push(Change { id, before, after: Some(after) });
        }
    }
}

// ------------------------------------------------------------------------------------------ actions

#[derive(Deserialize, Default, Clone, Debug)]
pub struct DecalReq {
    pub op: String,
    pub overlay: Option<u64>,
    pub material: Option<String>,
    /// A Source ray: where the pointer is and where it looks.
    pub from: Option<[f64; 3]>,
    pub dir: Option<[f64; 3]>,
    /// Half width and half height, units.
    pub size: Option<[f64; 2]>,
    pub angle: Option<f64>,
    /// Changes with the same stroke join one undo step (a dragged slider, the turning handle).
    pub stroke: Option<u64>,
    pub query: Option<String>,
}

fn info_json(id: u64, e: &Ent, have: &HashSet<u32>) -> Value {
    match quad(e) {
        Some(q) => json!({"id": id, "material": q.material, "sides": q.sides, "origin": q.o, "normal": q.n, "half": q.half(), "angle": (q.angle() * 100.0).round() / 100.0, "lost": lost(&q, have)}),
        None => json!({"id": id, "broken": true}),
    }
}

pub fn op(world: &mut World, r: DecalReq) -> ActionResult {
    match r.op.as_str() {
        "place" => place(world, &r),
        "shape" => reshape(world, &r),
        "reattach" => reattach(world, r.overlay.ok_or("overlay")?),
        "info" => {
            let ed = world.resource::<Editor>();
            let have = side_ids(ed);
            let list: Vec<Value> = ed.doc.points().filter(|(id, e)| is_overlay(e) && r.overlay.is_none_or(|x| x == *id)).map(|(id, e)| info_json(id, e, &have)).collect();
            let points: Vec<Value> = ed.doc.points().filter(|(id, e)| e.class().eq_ignore_ascii_case(POINT) && r.overlay.is_none_or(|x| x == *id))
                .map(|(id, e)| point_info(world, id, e)).collect();
            Ok(json!({"overlays": list, "decals": points}))
        }
        "materials" => {
            let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
            let all = materials(&vfs);
            let q = r.query.unwrap_or_default().to_lowercase();
            let hit: Vec<&String> = all.iter().filter(|m| q.is_empty() || m.contains(&q)).take(50).collect();
            Ok(json!({"total": all.len(), "found": hit}))
        }
        o => Err(format!("{o}: ops are place, shape, reattach, info, materials")),
    }
}

fn place(world: &mut World, r: &DecalReq) -> ActionResult {
    let m = crate::vfs::normalize(r.material.as_deref().filter(|m| !m.is_empty()).ok_or("Сначала выберите картинку")?);
    if !crate::brushes::ensure_material(world, &m) {
        return Err(format!("Картинки «{m}» нет ни в игре, ни в подключённых папках"));
    }
    let (o, d) = (r.from.ok_or("from")?, r.dir.ok_or("dir")?);
    let s = spot(world, o, d).ok_or("Наклейка ложится на стену, пол или землю — наведите на них")?;
    let half = match r.size {
        Some(h) => h,
        None => natural_half(world, &m),
    };
    let mut q = shaped(s.p, s.n, half, r.angle.unwrap_or(0.0), &m, Vec::new());
    q.sides = {
        let ed = world.resource::<Editor>();
        let b = world.resource::<Brushes>();
        under(b, ed, &q)
    };
    if q.sides.is_empty() {
        return Err("Сюда наклейку не положить: двери, лифты и другие подвижные блоки её не держат".into());
    }
    let id = world.resource_mut::<Editor>().doc.alloc_id();
    editor::apply(world, "Наклейка", vec![(id, Some(make(&q)))])?;
    world.resource_mut::<Selection>().ids = [id].into_iter().collect();
    let have = side_ids(world.resource::<Editor>());
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("not placed")?;
    Ok(info_json(id, &e, &have))
}

fn reshape(world: &mut World, r: &DecalReq) -> ActionResult {
    let id = r.overlay.ok_or("overlay")?;
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("нет такой наклейки")?;
    if e.class().eq_ignore_ascii_case(POINT) {
        if r.size.is_some() || r.angle.is_some() {
            return Err("У этой наклейки размер задаёт картинка, а поворот — поверхность".into());
        }
        let m = crate::vfs::normalize(r.material.as_deref().filter(|m| !m.is_empty()).ok_or("Сначала выберите картинку")?);
        if !crate::brushes::ensure_material(world, &m) {
            return Err(format!("Картинки «{m}» нет"));
        }
        let mut ne = e;
        ne.set("texture", m);
        editor::apply(world, "Наклейка — сменить картинку", vec![(id, Some(ne.clone()))])?;
        return Ok(point_info(world, id, &ne));
    }
    let q = quad(&e).ok_or("это не наклейка")?;
    let material = match r.material.as_deref() {
        Some(m) => {
            let m = crate::vfs::normalize(m);
            if !crate::brushes::ensure_material(world, &m) {
                return Err(format!("Картинки «{m}» нет"));
            }
            m
        }
        None => q.material.clone(),
    };
    if r.size.is_none() && r.angle.is_none() {
        let mut ne = e;
        ne.set("material", material);
        editor::apply(world, "Наклейка — сменить картинку", vec![(id, Some(ne.clone()))])?;
        return Ok(info_json(id, &ne, &side_ids(world.resource::<Editor>())));
    }
    let mut nq = shaped(q.o, q.n, r.size.unwrap_or(q.half()), r.angle.unwrap_or(q.angle()), &material, q.sides.clone());
    let now = {
        let ed = world.resource::<Editor>();
        let b = world.resource::<Brushes>();
        under(b, ed, &nq)
    };
    if !now.is_empty() {
        nq.sides = now;
    }
    let mut ne = e.clone();
    write(&mut ne, &nq);
    editor::apply_stroke(world, "Наклейка: размер и поворот", vec![(id, Some(ne.clone()))], r.stroke)?;
    let have = side_ids(world.resource::<Editor>());
    Ok(info_json(id, &ne, &have))
}

/// Lays a picture whose faces are gone on the surface just in front of or behind it.
pub fn reattach(world: &mut World, id: u64) -> ActionResult {
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("нет такой наклейки")?;
    let q = quad(&e).ok_or("это не наклейка")?;
    let from = vadd(q.o, mul(q.n, REATTACH_REACH));
    let s = spot(world, from, mul(q.n, -1.0)).filter(|s| s.t <= 2.0 * REATTACH_REACH).ok_or("Под наклейкой нет стены, пола или земли. Поставьте её заново инструментом «Наклейка»")?;
    let mut nq = shaped(s.p, s.n, q.half(), q.angle(), &q.material, Vec::new());
    nq.sides = {
        let ed = world.resource::<Editor>();
        let b = world.resource::<Brushes>();
        under(b, ed, &nq)
    };
    if nq.sides.is_empty() {
        return Err("Поверхность под наклейкой её не держит (дверь или другой подвижный блок). Поставьте её заново".into());
    }
    let mut ne = e.clone();
    write(&mut ne, &nq);
    editor::apply(world, "Прикрепить наклейку", vec![(id, Some(ne.clone()))])?;
    let have = side_ids(world.resource::<Editor>());
    Ok(info_json(id, &ne, &have))
}

// ------------------------------------------------------------------------------------------ drawing

struct Part {
    source: Ent,
    quad: Quad,
    mesh: Option<Entity>,
    on_model: bool,
}

#[derive(Resource, Default)]
struct Drawn {
    key: Option<(u64, u64, u64, u64, u64, usize)>,
    parts: HashMap<u64, Part>,
}

pub fn preview(world: &World, id: u64) -> Option<&Quad> {
    let p = world.get_resource::<Drawn>()?.parts.get(&id)?;
    (world.get_resource::<Editor>()?.doc.get(id)? == &p.source).then_some(&p.quad)
}

pub fn rendered(world: &World, id: u64) -> bool {
    world.get_resource::<Drawn>().and_then(|d| d.parts.get(&id)).is_some_and(|p| p.mesh.is_some())
}

pub fn preview_stamp(world: &World) -> u32 {
    world.get_resource_ref::<Drawn>().map_or(0, |d| d.last_changed().get())
}

fn point_info(world: &World, id: u64, e: &Ent) -> Value {
    let q = preview(world, id);
    json!({"id": id, "material": material(e), "origin": e.vec3("origin"), "normal": q.map(|q| q.n),
        "half": q.map(Quad::half), "drawn": q.is_some() && rendered(world, id)})
}

/// An infodecal stores only a point. Project it onto the nearest visible face, without
/// changing its origin or writing overlay keys to the map.
fn project(o: V3, face: &Hold) -> Option<(f64, V3)> {
    let d = dot(face.n, o) - face.d;
    if d.abs() > 8.0 || face.disp {
        return None;
    }
    let p = sub(o, mul(face.n, d));
    let mut pos = false;
    let mut neg = false;
    for (a, b) in face.poly.iter().zip(face.poly.iter().cycle().skip(1)) {
        let edge = sub(*b, *a);
        let side = dot(cross(edge, sub(p, *a)), face.n);
        let eps = 0.05 * dot(edge, edge).sqrt();
        pos |= side > eps;
        neg |= side < -eps;
        if pos && neg {
            return None;
        }
    }
    Some((d.abs(), p))
}

fn point_quad(world: &World, e: &Ent, half: [f64; 2]) -> Option<Quad> {
    let o = vec3(e, "origin")?;
    let material = material(e)?;
    let ed = world.resource::<Editor>();
    let b = world.resource::<Brushes>();
    let mut best: Option<(f64, u32, V3, V3)> = None;
    for (&id, i) in &b.info {
        if i.geo.disp || (0..3).any(|k| i.geo.lo[k] > o[k] + 8.0 || i.geo.hi[k] < o[k] - 8.0) || !takes(ed, &i.owner) {
            continue;
        }
        let Some(text) = ed.doc.solid(id) else { continue };
        for face in holds(text) {
            if let Some((d, p)) = project(o, &face) {
                if best.is_none_or(|(old, side, ..)| (d, face.side) < (old, side)) {
                    best = Some((d, face.side, p, face.n));
                }
            }
        }
    }
    if let Some(terrain) = b.terrain() {
        let at = Vec3::from_array(crate::scene::to_bevy(o));
        for axis in [Vec3::Y, Vec3::X, Vec3::Z] {
            if let Some(hit) = terrain.ray(at + axis * 8.01, -axis, 16.02) {
                let d = hit.t - 8.01;
                if best.is_none_or(|b| (d.abs() as f64) < b.0) {
                    let src = |v| crate::scene::to_source(v).map(f64::from);
                    best = Some((d.abs() as f64, 0, src(at - axis * d), src(hit.normal)));
                }
            }
        }
    }
    let (_, side, p, n) = best?;
    Some(shaped(p, n, half, 0.0, material, if side == 0 { vec![] } else { vec![side] }))
}

// Some floors are exported as static models. When there is no block or terrain under the
// point, use the actual triangles of the model, never the box used for picking it.
fn on_static_model(world: &World, e: &Ent, half: [f64; 2]) -> Option<(Quad, Vec<Vec<V3>>)> {
    let at = Vec3::from_array(crate::scene::to_bevy(vec3(e, "origin")?));
    let ents = world.get_resource::<editor::Ents>()?;
    let ed = world.resource::<Editor>();
    let lib = world.resource::<crate::assets::Lib>();
    let hidden = &world.resource::<ViewState>().hidden;
    let mut nearest = None;
    let mut closest = (f32::INFINITY, u64::MAX);
    let mut hits = Vec::new();
    for (&id, p) in &ents.pick {
        let Some(name) = &p.model else { continue };
        if (p.lo - at).max(at - p.hi).max_element() > 2.0 || hidden.contains(&id)
            || !ed.doc.get(id).is_some_and(|m| m.class().eq_ignore_ascii_case("prop_static")) {
            continue;
        }
        let Some(model) = lib.models.get(name) else { continue };
        let bvh = model.bvh_for(ents.poses.get(&id).copied().unwrap_or(crate::model::ModelPose::Rest));
        for axis in [Vec3::Y, Vec3::X, Vec3::Z] {
            hits.clear();
            crate::pick::ray_model_all(bvh, &p.world_from_local, at + axis * 2.0, -axis, 4.0, &mut hits);
            for h in &hits {
                let d = h.t - 2.0;
                let key = (d.abs(), id);
                if h.normal.dot(axis) >= 0.5 && key < closest {
                    closest = key;
                    nearest = Some((at - axis * d, h.normal, bvh, p.world_from_local));
                }
            }
        }
    }
    let (pos, normal, bvh, matrix) = nearest?;
    let src = |v| crate::scene::to_source(v).map(f64::from);
    let q = shaped(src(pos), src(normal), half, 0.0, material(e)?, vec![]);
    let faces = model_faces(&q, bvh, matrix);
    (!faces.is_empty()).then_some((q, faces))
}

fn model_faces(q: &Quad, bvh: &crate::pick::Bvh, matrix: Mat4) -> Vec<Vec<V3>> {
    let [w, h] = q.half();
    bvh.tris().filter_map(|tri| {
        let f = tri.map(|p| crate::scene::to_source(matrix.transform_point3(p)).map(f64::from));
        if f.iter().any(|&p| dot(sub(p, q.o), q.n).abs() > 0.1) {
            return None;
        }
        for (axis, half) in [(q.u, w), (q.v, h)] {
            let x = f.map(|p| dot(sub(p, q.o), axis));
            if x.iter().all(|&v| v > half) || x.iter().all(|&v| v < -half) {
                return None;
            }
        }
        (dot(cross(sub(f[1], f[0]), sub(f[2], f[0])), q.n).abs() > 1e-6).then(|| f.to_vec())
    }).collect()
}

fn map_uv(e: &Ent, acc: &mut Acc) {
    let value = |k: &str, default| e.get(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(default);
    let u = (value("StartU", 0.0), value("EndU", 1.0));
    let v = (value("StartV", 0.0), value("EndV", 1.0));
    for uv in &mut acc.uv {
        uv[0] = u.0 + uv[0] * (u.1 - u.0);
        uv[1] = v.0 + uv[1] * (v.1 - v.0);
    }
}

/// Grid steps across a picture: enough to follow terrain bumps.
const STEPS: usize = 8;

/// The picture's mesh on its surface: flat on a block face, following the ground on terrain.
fn mesh_of(q: &Quad, terrain: Option<&crate::pick::Bvh>) -> Acc {
    let c = q.corners();
    // c1 is the top left of the picture, c2 the top right, c0 the bottom left
    let at = |s: f64, t: f64| {
        let top = vadd(c[1], mul(sub(c[2], c[1]), s));
        let bottom = vadd(c[0], mul(sub(c[3], c[0]), s));
        vadd(top, mul(sub(bottom, top), t))
    };
    let n32 = to_bevy32([q.n[0] as f32, q.n[1] as f32, q.n[2] as f32]);
    let mut acc = Acc::default();
    for j in 0..=STEPS {
        for i in 0..=STEPS {
            let (s, t) = (i as f64 / STEPS as f64, j as f64 / STEPS as f64);
            let mut p = at(s, t);
            if let Some(bvh) = terrain {
                let start = vadd(p, mul(q.n, 48.0));
                let o = Vec3::from_array(to_bevy32([start[0] as f32, start[1] as f32, start[2] as f32]));
                let d = Vec3::from_array(to_bevy32([-q.n[0] as f32, -q.n[1] as f32, -q.n[2] as f32]));
                if let Some(h) = bvh.ray(o, d, 96.0) {
                    p = vadd(start, mul(q.n, -(h.t as f64)));
                }
            }
            let p = vadd(p, mul(q.n, LIFT));
            acc.pos.push(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
            acc.nrm.push(n32);
            acc.uv.push([s as f32, t as f32]);
            acc.col.push([1.0; 4]);
        }
    }
    let w = (STEPS + 1) as u32;
    for j in 0..STEPS as u32 {
        for i in 0..STEPS as u32 {
            let (a, b, c, d) = (j * w + i, j * w + i + 1, (j + 1) * w + i + 1, (j + 1) * w + i);
            // both windings: which one faces the viewer depends on the axis swap into Bevy space
            acc.idx.extend([a, b, c, a, c, d, a, c, b, a, d, c]);
        }
    }
    acc
}

/// Outlines of the flat faces the picture names. None on terrain, or when none is left: then it is drawn whole.
fn flat_faces(b: &Brushes, ed: &Editor, q: &Quad, point: bool) -> Option<Vec<Vec<V3>>> {
    if q.sides.is_empty() {
        return None;
    }
    let want: HashSet<u32> = q.sides.iter().copied().collect();
    let c = q.corners();
    let lo = [0, 1, 2].map(|k| c.iter().fold(f64::MAX, |m, p| m.min(p[k])) - 2.0);
    let hi = [0, 1, 2].map(|k| c.iter().fold(f64::MIN, |m, p| m.max(p[k])) + 2.0);
    let mut out = Vec::new();
    for (id, i) in &b.info {
        if (0..3).any(|k| i.geo.lo[k] > hi[k] || i.geo.hi[k] < lo[k]) || (point && (i.geo.disp || !takes(ed, &i.owner))) {
            continue;
        }
        let Some(text) = ed.doc.solid(*id) else { continue };
        for h in holds(text).into_iter().filter(|h| want.contains(&h.side)
            || (point && dot(h.n, q.n) > 0.999 && (dot(h.n, q.o) - h.d).abs() < 0.1)) {
            if h.disp {
                return None;
            }
            out.push(h.poly);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The part of convex `subject` inside convex `by`.
fn clip(subject: Vec<[f64; 2]>, by: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let area: f64 = (0..by.len()).map(|k| {
        let (a, b) = (by[k], by[(k + 1) % by.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum();
    let s = area.signum();
    let mut out = subject;
    for k in 0..by.len() {
        if out.is_empty() {
            break;
        }
        let (a, b) = (by[k], by[(k + 1) % by.len()]);
        let side = |p: [f64; 2]| s * ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
        let inp = std::mem::take(&mut out);
        for i in 0..inp.len() {
            let (p, r) = (inp[i], inp[(i + 1) % inp.len()]);
            let (sp, sr) = (side(p), side(r));
            if sp >= 0.0 {
                out.push(p);
            }
            if (sp >= 0.0) != (sr >= 0.0) {
                let t = sp / (sp - sr);
                out.push([p[0] + (r[0] - p[0]) * t, p[1] + (r[1] - p[1]) * t]);
            }
        }
    }
    out
}

/// The picture cut to the faces under it, as the game draws it: nothing over an opening or past an edge.
fn clipped_mesh(q: &Quad, faces: &[Vec<V3>]) -> Acc {
    let lo = [q.uv.iter().fold(f64::MAX, |m, t| m.min(t[0])), q.uv.iter().fold(f64::MAX, |m, t| m.min(t[1]))];
    let hi = [q.uv.iter().fold(f64::MIN, |m, t| m.max(t[0])), q.uv.iter().fold(f64::MIN, |m, t| m.max(t[1]))];
    let n32 = to_bevy32([q.n[0] as f32, q.n[1] as f32, q.n[2] as f32]);
    let mut acc = Acc::default();
    for f in faces {
        let flat: Vec<[f64; 2]> = f.iter().map(|p| [dot(sub(*p, q.o), q.u), dot(sub(*p, q.o), q.v)]).collect();
        let part = clip(q.uv.to_vec(), &flat);
        if part.len() < 3 {
            continue;
        }
        let base = acc.pos.len() as u32;
        for t in &part {
            let p = vadd(q.o, vadd(mul(q.u, t[0]), vadd(mul(q.v, t[1]), mul(q.n, LIFT))));
            acc.pos.push(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
            acc.nrm.push(n32);
            // the picture's top is towards +V
            acc.uv.push([((t[0] - lo[0]) / (hi[0] - lo[0]).max(1e-6)) as f32, ((hi[1] - t[1]) / (hi[1] - lo[1]).max(1e-6)) as f32]);
            acc.col.push([1.0; 4]);
        }
        for k in 1..part.len() as u32 - 1 {
            acc.idx.extend([base, base + k, base + k + 1, base, base + k + 1, base + k]);
        }
    }
    acc
}

pub(crate) fn draw_meshes(world: &mut World) {
    // every dab of a sculpt stroke is a map change: the pictures are laid again once it ends
    if world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some()) {
        return;
    }
    let (Some(ed), Some(view)) = (world.get_resource::<Editor>(), world.get_resource::<ViewState>()) else { return };
    // which things are hidden, not only how many: hiding one picture and showing another keeps the count
    let shown = view.hidden.iter().fold(view.hidden.len() as u64, |h, id| h ^ id.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(17));
    let Some(b) = world.get_resource::<Brushes>() else { return };
    let terrain = b.terrain();
    let terrain_id = terrain.as_ref().map_or(0, |t| std::sync::Arc::as_ptr(t) as usize);
    let key = (ed.doc.epoch, ed.doc.heads_rev(), ed.doc.solids_rev(), shown, crate::content::rev(), terrain_id);
    let old_key = world.resource::<Drawn>().key;
    if old_key == Some(key) || !world.contains_resource::<crate::assets::Lib>() {
        return;
    }
    let same_surface = old_key.is_some_and(|k| (k.0, k.2, k.4, k.5) == (key.0, key.2, key.4, key.5));
    let pictures: Vec<_> = ed.doc.points().filter(|(id, e)| material(e).is_some() && !view.hidden.contains(id))
        .map(|(id, e)| (id, e.clone())).collect();
    let mut old = std::mem::take(&mut world.resource_mut::<Drawn>().parts);
    let mut parts = HashMap::new();
    let mut sizes = HashMap::new();
    for (id, e) in pictures {
        if same_surface && old.get(&id).is_some_and(|p| !p.on_model && p.source == e) {
            parts.insert(id, old.remove(&id).unwrap());
            continue;
        }
        let m = crate::vfs::normalize(material(&e).unwrap());
        let point = e.class().eq_ignore_ascii_case(POINT);
        let available = world.resource::<crate::assets::Lib>().vfs.exists(&crate::material::vmt_path(&m))
            && crate::brushes::ensure_material(world, &m);
        let mut support = None;
        let q = if point {
            let half = *sizes.entry(m.clone()).or_insert_with(|| texture_half(world, &m));
            point_quad(world, &e, half).or_else(|| {
                let (q, faces) = on_static_model(world, &e, half)?;
                support = Some(faces);
                Some(q)
            })
        } else {
            quad(&e)
        };
        let Some(q) = q else { continue };
        let on_model = support.is_some();
        let mesh = available.then(|| world.resource::<crate::assets::Lib>().mats.get(&m).cloned()).flatten().and_then(|h| {
            let flat = support.or_else(|| flat_faces(world.resource::<Brushes>(), world.resource::<Editor>(), &q, point));
            let mut acc = match flat {
                Some(f) => clipped_mesh(&q, &f),
                None => mesh_of(&q, terrain.as_deref()),
            };
            if acc.idx.is_empty() {
                return None;
            }
            map_uv(&e, &mut acc);
            let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(false));
            let mh = world.resource_mut::<Assets<Mesh>>().add(mesh);
            Some(world.spawn((Mesh3d(mh), MeshMaterial3d::<crate::render::WfMaterial>(h), Transform::IDENTITY, aabb, WorldPart(crate::layers::of_world(&m)))).id())
        });
        parts.insert(id, Part { source: e, quad: q, mesh, on_model });
    }
    for entity in old.into_values().filter_map(|p| p.mesh) {
        if let Ok(e) = world.get_entity_mut(entity) {
            e.despawn();
        }
    }
    let mut d = world.resource_mut::<Drawn>();
    d.parts = parts;
    d.key = Some(key);
}

pub fn add(app: &mut App) {
    app.init_resource::<Bound>().init_resource::<Drawn>();
    app.add_systems(Update, (keep_bound, draw_meshes).chain().after(crate::actions::run_actions));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_model_decal_only_covers_the_supporting_plane() {
        let floor = [Vec3::ZERO, Vec3::X * 8.0, Vec3::Z * 8.0];
        let mesh = crate::pick::Bvh::new(vec![floor, floor.map(|v| v + Vec3::Y), floor.map(|v| v + Vec3::X * 30.0)]);
        let q = shaped([0.0, 0.0, 12.0], [0.0, 0.0, 1.0], [4.0, 4.0], 0.0, "rug", vec![]);
        let faces = model_faces(&q, &mesh, Mat4::from_translation(Vec3::Y * 12.0));
        assert_eq!(faces.len(), 1);
        assert!(!clipped_mesh(&q, &faces).idx.is_empty());
    }

    #[test]
    fn point_decal_uses_the_face_only_within_its_edges() {
        let floor = Hold { side: 1, n: [0., 0., 1.], d: 5., disp: false,
            poly: vec![[0., 0., 5.], [20., 0., 5.], [20., 20., 5.], [0., 20., 5.]] };
        assert_eq!(project([4., 7., 5.5], &floor), Some((0.5, [4., 7., 5.])));
        assert!(project([30., 7., 5.], &floor).is_none());
        assert!(project([10., 7., 16.], &floor).is_none());
    }

    #[test]
    fn imported_flipped_uvs_are_kept() {
        let mut e = make(&shaped([0.; 3], [0., 0., 1.], [64.; 2], 0., "decals/ivy", vec![42]));
        e.set("StartU", "1");
        e.set("EndU", "0");
        e.set("EndV", "2");
        let mut acc = Acc { uv: vec![[0., 0.], [0.25, 0.5], [1., 1.]], ..Default::default() };
        map_uv(&e, &mut acc);
        assert_eq!(acc.uv, vec![[1., 0.], [0.75, 1.], [0., 2.]]);
    }

    #[test]
    fn decal_written_and_read_back() {
        let q = shaped([10.0, 20.0, 30.0], [0.0, 0.0, 1.0], [32.0, 16.0], 30.0, "decals/x", vec![4, 9]);
        let back = quad(&make(&q)).unwrap();
        assert_eq!(back.sides, vec![4, 9]);
        assert!((back.angle() - 30.0).abs() < 0.01);
        assert_eq!(back.half(), [32.0, 16.0]);
        assert_eq!(back.material, "decals/x");
    }

    #[test]
    fn decal_upright_on_walls() {
        // facing +X: right is +Y, the top is up
        let (u, v) = axes([1.0, 0.0, 0.0], 0.0);
        assert!((u[1] - 1.0).abs() < 1e-9 && (v[2] - 1.0).abs() < 1e-9);
        // on the floor V = N × U, as Hammer writes it
        let (u, v) = axes([0.0, 0.0, 1.0], 0.0);
        assert_eq!((u, v), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
    }

    #[test]
    fn decal_cut_to_its_face() {
        // a 20 × 20 picture over a face that ends halfway across it keeps the half on the face
        let q = [[-10.0, -10.0], [-10.0, 10.0], [10.0, 10.0], [10.0, -10.0]];
        let part = clip(q.to_vec(), &[[0.0, -50.0], [50.0, -50.0], [50.0, 50.0], [0.0, 50.0]]);
        let area: f64 = (0..part.len()).map(|k| part[k][0] * part[(k + 1) % part.len()][1] - part[(k + 1) % part.len()][0] * part[k][1]).sum::<f64>().abs() / 2.0;
        assert!((area - 200.0).abs() < 1e-6, "{area}");
        assert!(clip(q.to_vec(), &[[20.0, 0.0], [30.0, 0.0], [30.0, 10.0]]).len() < 3);
    }

    #[test]
    fn decal_overlap_needs_area() {
        let a = [[0.0, 0.0], [0.0, 10.0], [10.0, 10.0], [10.0, 0.0]];
        assert!(overlap(&a, &[[5.0, 5.0], [5.0, 20.0], [20.0, 20.0], [20.0, 5.0]]));
        assert!(!overlap(&a, &[[10.0, 0.0], [10.0, 10.0], [20.0, 10.0], [20.0, 0.0]]));
    }
}
