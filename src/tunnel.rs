//! «Проём» in any block: a door, window, arch, gate, hatch or roof window cut straight through it along the
//! normal of the face it is drawn on.
//!
//! The block stays what it was. Its pieces keep its owner (the world stays the world, an entity the same
//! entity), and every side of the block a piece keeps is written as it was: plane points, material, texture
//! axes, rotation, lightmap scale, smoothing. Only the sides round the hole are new. The hole goes on
//! through the brushes of the same owner behind the face until it leaves them, so its far end may come out
//! on an oblique face. Each brush is cut by the hole's planes in turn (what lies outside a plane is a
//! piece, the rest goes on to the next plane): every piece is convex.

use crate::brush::{self, V3};
use crate::brushedit;
use crate::brushes::Brushes;
use crate::build::geom::{self, V2};
use crate::cutout::{self, Shape};
use crate::doc::{Ent, SolidOwner};
use crate::editor::Editor;

type Kv = Vec<(String, String)>;

const EPS: f64 = 0.01;
/// More brushes than this behind one face is not one block.
const MAX_BRUSHES: usize = 256;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    mul(a, 1.0 / l)
}
fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
/// Whole when within a thousandth: corners reached from different faces differ in the last digits.
fn tidy(x: f64) -> f64 {
    if (x - x.round()).abs() < 1e-3 { x.round() } else { x }
}

/// The face a hole is drawn on, in axes of its own: `t` along, `b` up it (up the slope; across a level face),
/// `n` out of the block. t × b = n, so an outline counter-clockwise in (u, v) is so seen from outside.
#[derive(Clone, Debug)]
pub struct Face {
    pub n: V3,
    pub d: f64,
    pub t: V3,
    pub b: V3,
    /// The face's outline in (u, v), counter-clockwise.
    pub poly: Vec<V2>,
    pub mat: String,
    /// Its plane as the file writes it.
    plane: String,
}

impl Face {
    pub fn uv(&self, p: V3) -> V2 {
        [dot(self.t, p), dot(self.b, p)]
    }

    pub fn at(&self, q: V2) -> V3 {
        add(add(mul(self.t, q[0]), mul(self.b, q[1])), mul(self.n, self.d))
    }

    pub fn upright(&self) -> bool {
        self.n[2].abs() < 1e-3
    }

    pub fn level(&self) -> bool {
        self.n[2].abs() > 0.999
    }

    /// The face's box in (u, v).
    pub fn bounds(&self) -> (V2, V2) {
        bbox(&self.poly)
    }
}

fn bbox(p: &[V2]) -> (V2, V2) {
    let lo = [p.iter().map(|q| q[0]).fold(f64::MAX, f64::min), p.iter().map(|q| q[1]).fold(f64::MAX, f64::min)];
    let hi = [p.iter().map(|q| q[0]).fold(f64::MIN, f64::max), p.iter().map(|q| q[1]).fold(f64::MIN, f64::max)];
    (lo, hi)
}

fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// Axes along a face with outward normal `n` and corners `verts`: an upright or sloping face runs level
/// along `t` and up along `b`; a level one runs along its longest edge, as a hatch of «Строить» does.
fn axes(n: V3, verts: &[V3]) -> (V3, V3) {
    if n[2].abs() > 0.999 {
        let k = verts.len();
        let e = (0..k).map(|i| sub(verts[(i + 1) % k], verts[i])).map(|e| [e[0], e[1], 0.0]).fold([0.0; 3], |best, e| if dot(e, e) > dot(best, best) + 1e-6 { e } else { best });
        let mut t = unit(e);
        if t[0] < -1e-9 || (t[0].abs() <= 1e-9 && t[1] < 0.0) {
            t = mul(t, -1.0);
        }
        // exact axes on a face along the grid, so whole (u, v) are whole points
        t = t.map(|x| if (x.abs() - 1.0).abs() < 1e-12 { x.signum() } else if x.abs() < 1e-12 { 0.0 } else { x });
        return (t, cross(n, t));
    }
    let b = unit(sub([0.0, 0.0, 1.0], mul(n, n[2])));
    let mut t = cross(b, n);
    t = t.map(|x| if (x.abs() - 1.0).abs() < 1e-12 { x.signum() } else if x.abs() < 1e-12 { 0.0 } else { x });
    let b = b.map(|x| if (x.abs() - 1.0).abs() < 1e-12 { x.signum() } else if x.abs() < 1e-12 { 0.0 } else { x });
    (t, b)
}

fn face_from(solid: &source_vmf::prelude::Solid, f: &brush::Face) -> Face {
    let (t, b) = axes(f.normal, &f.verts);
    let mut face = Face { n: f.normal, d: dot(f.normal, f.verts[0]), t, b, poly: Vec::new(), mat: String::new(), plane: String::new() };
    let mut poly: Vec<V2> = f.verts.iter().map(|v| face.uv(*v)).map(|q| [tidy(q[0]), tidy(q[1])]).collect();
    if area(&poly) < 0.0 {
        poly.reverse();
    }
    face.poly = poly;
    if let Some(s) = solid.sides.get(f.side_index) {
        face.mat = s.material.clone();
        face.plane = s.plane.clone();
    }
    face
}

/// The face of block `sid` the ray along `dir` meets at `p`.
pub fn face_at(text: &str, p: V3, dir: V3) -> Option<Face> {
    let solid = brushedit::parse(text)?;
    let (fs, _) = brush::solid_faces(&solid);
    let off = |f: &&brush::Face| (dot(f.normal, p) - dot(f.normal, f.verts[0])).abs();
    let f = fs.iter().filter(|f| f.verts.len() >= 3 && dot(f.normal, dir) < 0.0).min_by(|a, b| off(a).total_cmp(&off(b)))?;
    Some(face_from(&solid, f))
}

/// The face of block `sid` facing `n` nearest `p`.
pub fn face_facing(text: &str, n: V3, p: V3) -> Option<Face> {
    let solid = brushedit::parse(text)?;
    let (fs, _) = brush::solid_faces(&solid);
    let off = |f: &&brush::Face| (dot(f.normal, p) - dot(f.normal, f.verts[0])).abs();
    let f = fs.iter().filter(|f| f.verts.len() >= 3 && dot(f.normal, unit(n)) > 0.9999).min_by(|a, b| off(a).total_cmp(&off(b)))?;
    Some(face_from(&solid, f))
}

/// What a hole is: kinds of «Проём» and «Окно в крыше».
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Door,
    Window,
    Arch,
    Gate,
    Hatch,
    Roof,
}

impl Kind {
    pub fn of(code: &str) -> Option<Kind> {
        Some(match code {
            "door" => Kind::Door,
            "window" => Kind::Window,
            "arch" => Kind::Arch,
            "gate" => Kind::Gate,
            "hatch" => Kind::Hatch,
            "roof" => Kind::Roof,
            _ => return None,
        })
    }

    pub fn code(self) -> &'static str {
        match self {
            Kind::Door => "door",
            Kind::Window => "window",
            Kind::Arch => "arch",
            Kind::Gate => "gate",
            Kind::Hatch => "hatch",
            Kind::Roof => "roof",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Door => "дверь",
            Kind::Window => "окно",
            Kind::Arch => "арка",
            Kind::Gate => "ворота",
            Kind::Hatch => "люк",
            Kind::Roof => "окно в крыше",
        }
    }

    /// Goes into an upright face, with its bottom at the sill.
    pub fn upright(self) -> bool {
        matches!(self, Kind::Door | Kind::Window | Kind::Arch | Kind::Gate)
    }
}

/// Why a hole of `kind` does not go into `face`, in the words the pointer shows.
pub fn face_refusal(face: &Face, kind: Kind) -> Option<String> {
    let sloped = !face.upright() && !face.level();
    match kind {
        k if k.upright() && sloped => Some("эта грань наклонная: дверь, окно и арка ставятся в отвесную грань, в наклонную — «Окно в крыше» с карточки".into()),
        k if k.upright() && !face.upright() => Some("это лежачая грань: дверь, окно и арка ставятся в отвесную грань".into()),
        Kind::Hatch if face.upright() => Some("люк ставится в лежачую или наклонную грань, а эта стоит отвесно".into()),
        Kind::Roof if face.upright() => Some("окно в крыше ставится в наклонную грань, а эта стоит отвесно: для неё есть «Окно»".into()),
        Kind::Roof if face.level() && face.n[2] < 0.0 => Some("окно в крыше ставится в верх блока, а это его низ".into()),
        _ => None,
    }
}

/// A hole to cut: in block `sid`, through its face facing `n`, at the point `at` on it (the middle of a
/// hatch or a roof window; for an upright kind only its place along the face counts, its bottom stands
/// `z0` over the face's bottom). `w` across and `h` up (a hatch: `w` across its length `h`).
#[derive(Clone, Debug)]
pub struct Req {
    pub sid: u64,
    pub n: V3,
    pub at: V3,
    pub kind: Kind,
    pub w: f64,
    pub h: f64,
    pub z0: f64,
    pub arch: bool,
    pub leaf: bool,
}

/// A planned cut: what goes, what comes (texts with stand-in ids, renumbered by the caller) under which
/// owner, and the leaf, a new entity or one already on the map (by id) put elsewhere.
pub struct Plan {
    pub remove: Vec<(u64, SolidOwner)>,
    pub add: Vec<(String, SolidOwner)>,
    pub leaf: Option<(Option<u64>, Ent)>,
    /// The parts the hole takes away, for the preview.
    pub gone: Vec<String>,
    /// The hole's outline on the face.
    pub outline: Vec<V3>,
    pub label: &'static str,
}

/// The look of a new side round the hole: `mat`, texture axes lined up with the world.
pub fn reveal_kv(mat: &str) -> Kv {
    [("id", "0"), ("plane", ""), ("material", mat), ("uaxis", "[1 0 0 0] 0.25"), ("vaxis", "[0 -1 0 0] 0.25"), ("rotation", "0"), ("lightmapscale", "16"), ("smoothing_groups", "0")]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn side_kv(template: &Kv, plane: String, normal: V3, id: u64) -> Kv {
    let mut kv = template.clone();
    let get = |kv: &Kv, k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let (u, v) = crate::reshape::world_axes(normal, &get(template, "uaxis"), &get(template, "vaxis"));
    for (k, val) in kv.iter_mut() {
        match k.as_str() {
            "id" => *val = id.to_string(),
            "plane" => *val = plane.clone(),
            "uaxis" => *val = u.clone(),
            "vaxis" => *val = v.clone(),
            "rotation" => *val = "0".into(),
            _ => {}
        }
    }
    kv.retain(|(k, _)| k != "dispinfo");
    kv
}

/// Three points written so that Source reads the plane as facing `out`: its normal is (c - a) × (b - a).
fn plane_text(pts: [V3; 3], out: V3) -> String {
    let [a, mut b, mut c] = pts;
    if dot(cross(sub(c, a), sub(b, a)), out) < 0.0 {
        std::mem::swap(&mut b, &mut c);
    }
    let num = crate::reshape::num;
    [a, b, c].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ")
}

/// A plane as the file writes it, turned round.
fn flipped(plane: &str) -> Option<String> {
    let pts: Vec<&str> = plane.split(')').map(|s| s.trim().trim_start_matches('(').trim()).filter(|s| !s.is_empty()).collect();
    (pts.len() == 3).then(|| format!("({}) ({}) ({})", pts[0], pts[2], pts[1]))
}

/// One plane of the cut. What lies on its outer side (`dot(m, p) > c`) is kept; the side a kept piece
/// gets there faces back across it, the side the rest gets faces out.
struct Half {
    m: V3,
    c: f64,
    /// The plane facing `m`, and facing back.
    out: String,
    back: String,
}

/// The planes that make the hole `hole` (counter-clockwise in the face's (u, v)) behind `face`: the face's
/// own plane first (what stands in front of it stays whole), then one through each edge along the normal.
fn halves(face: &Face, hole: &[V2]) -> Vec<Half> {
    let mut out = Vec::with_capacity(hole.len() + 1);
    let back = flipped(&face.plane).unwrap_or_else(|| plane_text([face.at(face.poly[0]), face.at(face.poly[1]), face.at(face.poly[2])], mul(face.n, -1.0)));
    let front = if face.plane.is_empty() { plane_text([face.at(face.poly[0]), face.at(face.poly[1]), face.at(face.poly[2])], face.n) } else { face.plane.clone() };
    out.push(Half { m: face.n, c: face.d, out: front, back });
    let n = hole.len();
    for k in 0..n {
        let (q0, q1) = (hole[k], hole[(k + 1) % n]);
        let e = [q1[0] - q0[0], q1[1] - q0[1]];
        // out of the hole: to the right of a counter-clockwise edge
        let m = unit(sub(mul(face.t, e[1]), mul(face.b, e[0])));
        let (p0, p1) = (face.at(q0), face.at(q1));
        let p2 = sub(p0, mul(face.n, 64.0));
        out.push(Half { m, c: dot(m, p0), out: plane_text([p0, p1, p2], m), back: plane_text([p0, p1, p2], mul(m, -1.0)) });
    }
    out
}

/// Brush `text` cut by the hole: the pieces outside it, and the part inside. Ok(None) when the two do not
/// overlap.
fn carve(text: &str, hs: &[Half], reveal: &Kv, fresh: &mut dyn FnMut() -> u64) -> Result<Option<(Vec<String>, String)>, String> {
    let mut rest = text.to_string();
    let mut pieces = Vec::new();
    for h in hs {
        let s: Vec<f64> = crate::reshape::corners(&rest).iter().map(|q| dot(h.m, *q) - h.c).collect();
        if s.iter().all(|x| *x >= -EPS) {
            return Ok(None);
        }
        if s.iter().all(|x| *x <= EPS) {
            continue;
        }
        let piece = crate::reshape::with_extra_side(&rest, side_kv(reveal, h.back.clone(), mul(h.m, -1.0), fresh())).ok_or("Проём не вышел: кусок блока не сложился")?;
        rest = crate::reshape::with_extra_side(&rest, side_kv(reveal, h.out.clone(), h.m, fresh())).ok_or("Проём не вышел: кусок блока не сложился")?;
        pieces.push(piece);
    }
    Ok(Some((pieces, rest)))
}

fn temp_ids() -> impl FnMut() -> u64 {
    let mut n = 2_000_000_000u64;
    move || {
        n += 1;
        n
    }
}

/// Every brush of block `seed`'s owner the hole reaches through the brushes before it: those it crosses
/// that touch one already taken, starting from `seed`. Not a displacement, water, a brush all of tool
/// textures, or one a road, a river or another thing made by points rebuilds. In the world, where every
/// block has the same owner, only the blocks whose face lies in the clicked face's plane: a wall laid in
/// several pieces is cut through all of them, the ground under a slab or a block leaning on a wall is not.
fn reached(b: &Brushes, ed: &Editor, seed: u64, hs: &[Half], reveal: &Kv) -> Result<Vec<(u64, SolidOwner, Vec<String>, String)>, String> {
    let owner = b.info.get(&seed).ok_or("Этого блока больше нет")?.owner.clone();
    let mut fresh = temp_ids();
    let first = ed.doc.solid(seed).ok_or("Этого блока больше нет")?;
    let Some((pieces, inside)) = carve(first, hs, reveal, &mut fresh)? else { return Err("Проём не задевает блок".into()) };
    let mut out = vec![(seed, owner.clone(), pieces, inside)];
    let mut boxes = vec![b.info[&seed].geo.lo, b.info[&seed].geo.hi];
    let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::from([seed]);
    let mut i = 0;
    while i < out.len() {
        let (lo, hi) = (boxes[2 * i], boxes[2 * i + 1]);
        let mut next: Vec<u64> = b
            .info
            .iter()
            .filter(|(id, x)| !seen.contains(id) && x.owner == owner && !x.geo.disp && !x.geo.tools && !x.geo.water && !b.hidden.contains(id))
            .filter(|(_, x)| (0..3).all(|k| x.geo.lo[k] <= hi[k] + EPS && lo[k] <= x.geo.hi[k] + EPS))
            .map(|(id, _)| *id)
            .collect();
        next.sort_unstable();
        for id in next {
            seen.insert(id);
            if crate::shape::record_of(ed, id).is_some() {
                continue;
            }
            let Some(text) = ed.doc.solid(id) else { continue };
            if owner == SolidOwner::World && !flush_with(text, &hs[0]) {
                continue;
            }
            if let Some((pieces, inside)) = carve(text, hs, reveal, &mut fresh)? {
                out.push((id, owner.clone(), pieces, inside));
                boxes.push(b.info[&id].geo.lo);
                boxes.push(b.info[&id].geo.hi);
                if out.len() > MAX_BRUSHES {
                    return Err("Проём прошёл бы через слишком много блоков".into());
                }
            }
        }
        i += 1;
    }
    Ok(out)
}

/// Whether brush `text` has a face in the plane of `h` and stands behind it.
fn flush_with(text: &str, h: &Half) -> bool {
    let s: Vec<f64> = crate::reshape::corners(text).iter().map(|q| dot(h.m, *q) - h.c).collect();
    s.iter().all(|x| *x <= EPS) && s.iter().filter(|x| x.abs() <= EPS).count() >= 3
}

/// Every corner of `hole` on or inside the convex `poly`.
fn inside(poly: &[V2], hole: &[V2]) -> bool {
    let n = poly.len();
    hole.iter().all(|q| {
        (0..n).all(|i| {
            let (a, c) = (poly[i], poly[(i + 1) % n]);
            let e = [c[0] - a[0], c[1] - a[1]];
            let l = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-9);
            cross2(e, [q[0] - a[0], q[1] - a[1]]) / l > -1e-4
        })
    })
}

/// The hole's outline on `face` for `r`, with its size `(w, h, arch)`.
pub fn outline_for(face: &Face, r: &Req, w: f64, h: f64, arch: bool) -> Result<Vec<V2>, String> {
    let (lo, hi) = face.bounds();
    let c = face.uv(r.at);
    let small = || format!("проём больше грани: грань {:.0} × {:.0} ед., проём {w:.0} × {h:.0} ед.", hi[0] - lo[0], hi[1] - lo[1]);
    let hole = if r.kind.upright() {
        if hi[0] - lo[0] < w + 2.0 {
            return Err(small());
        }
        // at least a unit of block beside it, so the hole stays a hole
        let uc = c[0].clamp(lo[0] + w / 2.0 + 1.0, hi[0] - w / 2.0 - 1.0);
        let u0 = (uc - w / 2.0).round();
        let v0 = tidy(lo[1] + r.z0);
        cutout::outline(if arch { Shape::Arch } else { Shape::Rect }, [u0, v0], [u0 + w.round(), v0 + h.round()], 0).ok_or(format!("Проём меньше {:.0} единиц", cutout::MIN_SIZE))?
    } else {
        // a level face: `h` along it, `w` across; a slope: `w` along the eave, `h` up the slope
        let (lu, lv) = if face.level() { (h, w) } else { (w, h) };
        let (u0, v0) = ((c[0] - lu / 2.0).round(), (c[1] - lv / 2.0).round());
        cutout::outline(Shape::Rect, [u0, v0], [u0 + lu.round(), v0 + lv.round()], 0).ok_or(format!("Проём меньше {:.0} единиц", cutout::MIN_SIZE))?
    };
    if !inside(&face.poly, &hole) {
        return Err(small());
    }
    Ok(hole)
}

/// Bounds of the leaf model for `kind`, when it has one and the model reads.
pub fn leaf_box(vfs: Option<&crate::vfs::Vfs>, kind: Kind) -> Option<([f64; 3], [f64; 3])> {
    let m = crate::build::leaf::model_for(kind.code())?;
    crate::build::leaf::model_box(vfs?, m)
}

/// The leaf of a hole: the kind's model standing on its sill, across the middle of it, its thin side in
/// the plane of the face (flush with it, inside the hole).
fn leaf_in(vfs: &crate::vfs::Vfs, kind: Kind, face: &Face, hole: &[V2]) -> Option<Ent> {
    let path = crate::build::leaf::model_for(kind.code())?;
    let bx = crate::build::leaf::model_box(vfs, path)?;
    let (lo, hi) = bbox(hole);
    let along_x = bx.1[0] - bx.0[0] >= bx.1[1] - bx.0[1];
    let thin = (bx.1[0] - bx.0[0]).min(bx.1[1] - bx.0[1]);
    let face_yaw = face.t[1].atan2(face.t[0]).to_degrees();
    let yaw = if along_x { face_yaw } else { face_yaw - 90.0 };
    let c = [(bx.0[0] + bx.1[0]) / 2.0, (bx.0[1] + bx.1[1]) / 2.0];
    let (s, k) = yaw.to_radians().sin_cos();
    let cr = [c[0] * k - c[1] * s, c[0] * s + c[1] * k];
    let mid = add(mul(face.t, (lo[0] + hi[0]) / 2.0), mul(face.n, face.d - thin / 2.0));
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let origin = [r2(mid[0] - cr[0]) as f32, r2(mid[1] - cr[1]) as f32, r2(lo[1] - bx.0[2]) as f32];
    crate::build::leaf::plain_leaf(vfs, kind.code(), origin, (yaw.rem_euclid(360.0) * 100.0).round() / 100.0)
}

/// The hole `r` asks for, through block `r.sid` and the brushes of its owner behind it. `reveal` is the
/// material of the new sides round the hole; `vfs` gives the leaf its model.
pub fn plan(b: &Brushes, ed: &Editor, vfs: Option<&crate::vfs::Vfs>, reveal: &str, r: &Req) -> Result<Plan, String> {
    let text = ed.doc.solid(r.sid).ok_or("Этого блока больше нет")?;
    if brushedit::has_disp(text) {
        return Err("это рельеф: в нём проём не режется".into());
    }
    let face = face_facing(text, r.n, r.at).ok_or("у блока нет такой грани")?;
    if let Some(why) = face_refusal(&face, r.kind) {
        return Err(why);
    }
    let (mut w, mut h, mut arch) = (r.w, r.h, r.arch);
    let leaf_model = r.leaf && r.kind.upright() && crate::build::leaf::model_for(r.kind.code()).is_some();
    // a leaf brings its own size: the hole is cut to the model, as in a wall of «Строить»
    if leaf_model {
        let m = crate::build::leaf::model_for(r.kind.code()).unwrap_or_default();
        let bx = leaf_box(vfs, r.kind).ok_or_else(|| format!("нет модели створки {m}"))?;
        let (lw, lh) = crate::build::leaf::leaf_size(&bx);
        (w, h, arch) = (lw.round(), lh.round(), false);
    }
    let hole = outline_for(&face, r, w, h, arch)?;
    let hs = halves(&face, &hole);
    let rv = reveal_kv(reveal);
    let cut = reached(b, ed, r.sid, &hs, &rv)?;
    if cut.iter().flat_map(|c| c.2.iter()).any(|p| crate::reshape::thickness(p) < 1.0 - 1e-6) {
        return Err("рядом с краем остался бы кусок тоньше единицы — сдвиньте проём или измените его размер".into());
    }
    let mut plan = Plan { remove: Vec::new(), add: Vec::new(), leaf: None, gone: Vec::new(), outline: hole.iter().map(|q| face.at(*q)).collect(), label: "Проём" };
    for (id, owner, pieces, inside) in cut {
        plan.remove.push((id, owner.clone()));
        plan.add.extend(pieces.into_iter().map(|p| (p, owner.clone())));
        if r.kind == Kind::Roof {
            plan.add.push((pane(&inside), owner.clone()));
        }
        plan.gone.push(inside);
    }
    if leaf_model {
        plan.leaf = vfs.and_then(|v| leaf_in(v, r.kind, &face, &hole)).map(|e| (None, e));
    }
    plan.label = match r.kind {
        Kind::Door => "Дверь в блоке",
        Kind::Window => "Окно в блоке",
        Kind::Arch => "Арка в блоке",
        Kind::Gate => "Ворота в блоке",
        Kind::Hatch => "Люк в блоке",
        Kind::Roof => "Окно в крыше в блоке",
    };
    Ok(plan)
}

/// The glass filling a roof window, as a roof slope of «Строить» has: the part the hole took, glass on the
/// block's own faces, nothing drawn round its edge.
fn pane(inside: &str) -> String {
    let mut sides = brushedit::side_kvs(inside);
    for side in sides.iter_mut() {
        // the sides the cut made carry its stand-in ids; the others are the block's own faces
        let glass = side.iter().any(|(k, v)| k == "id" && v.parse::<u64>().is_ok_and(|x| x < 2_000_000_000));
        for (k, v) in side.iter_mut() {
            if k == "material" {
                *v = if glass { crate::build::roofhole::GLASS.into() } else { geom::NODRAW.into() };
            }
        }
    }
    crate::reshape::with_sides(inside, &sides)
}

/// Hole `k` of the block brush `id` belongs to slid by `du` along the face and `dv` up it: the block is cut
/// again from its whole, every side it had keeps its look, and the leaf standing in the hole goes along.
pub fn plan_move(b: &Brushes, ed: &Editor, reveal: &str, id: u64, k: usize, du: f64, dv: f64) -> Result<Plan, String> {
    let w = cutout::wall_of(b, ed, id).ok_or("у этого блока нет проёма, который можно сдвинуть")?;
    let f = w.frame;
    let face = wall_face(&w);
    let holes = face_holes(&w, &face);
    if k >= holes.len() {
        return Err(format!("нет проёма {}", k + 1));
    }
    let mut moved = holes.clone();
    for q in moved[k].iter_mut() {
        *q = [q[0] + du.round(), q[1] + dv.round()];
    }
    let outline: Vec<V2> = {
        let mut o: Vec<V2> = w.outline.iter().map(|q| to_face(&w, &face, *q)).collect();
        if area(&o) < 0.0 {
            o.reverse();
        }
        o
    };
    if !inside(&outline, &moved[k]) {
        return Err("проём вышел бы за край блока".into());
    }
    if moved.iter().enumerate().any(|(j, g)| j != k && geom::overlap_area(g, &moved[k]) > 0.25) {
        return Err("проём наехал бы на другой".into());
    }
    // the sides round the old holes keep their look on the new ones
    let rv = reveal_of(&w).unwrap_or_else(|| reveal_kv(reveal));
    let mut fresh = temp_ids();
    let mut pieces = vec![w.hull.clone()];
    for hole in &moved {
        let hs = halves(&face, hole);
        let mut next = Vec::new();
        for p in pieces {
            match carve(&p, &hs, &rv, &mut fresh)? {
                Some((ps, _)) => next.extend(ps),
                None => next.push(p),
            }
        }
        pieces = next;
    }
    if pieces.iter().any(|p| crate::reshape::thickness(p) < 1.0 - 1e-6) {
        return Err("рядом с краем остался бы кусок тоньше единицы — сдвиньте проём иначе".into());
    }
    let olds = cutout::outer_faces(&w);
    let mut made = Vec::with_capacity(pieces.len());
    for p in pieces {
        made.push((cutout::dress(&p, &olds, &f)?, w.owner.clone()));
    }
    let step = add(mul(face.t, du.round()), mul(face.b, dv.round()));
    let leaf = leaf_of(ed, &face, &holes[k]).map(|(lid, mut e)| {
        let o: Vec<f64> = e.get("origin").unwrap_or("0 0 0").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if o.len() == 3 {
            let r2 = |x: f64| (x * 100.0).round() / 100.0;
            e.set("origin", crate::doc::fmt_vec3([r2(o[0] + step[0]) as f32, r2(o[1] + step[1]) as f32, r2(o[2] + step[2]) as f32]));
        }
        (Some(lid), e)
    });
    Ok(Plan { remove: w.ids.iter().map(|i| (*i, w.owner.clone())).collect(), add: made, leaf, gone: Vec::new(), outline: moved[k].iter().map(|q| face.at(*q)).collect(), label: "Сдвинуть проём" })
}

/// The front face of a block with holes, in the axes a hole was cut in.
pub fn wall_face(w: &cutout::CutWall) -> Face {
    let n = w.frame.n;
    let (t, b) = axes(n, &[]);
    let mut face = Face { n, d: w.frame.front, t, b, poly: Vec::new(), mat: String::new(), plane: String::new() };
    let mut poly: Vec<V2> = w.outline.iter().map(|q| to_face(w, &face, *q)).collect();
    if area(&poly) < 0.0 {
        poly.reverse();
    }
    face.poly = poly;
    face
}

/// A point of the block's middle section in its frame, on the front face in the face's own axes. The hole
/// runs along the normal, so it is the same outline there.
fn to_face(w: &cutout::CutWall, face: &Face, q: V2) -> V2 {
    let f = w.frame;
    let mid = (f.front + f.back) / 2.0;
    let p = f.at(q, mid);
    let p = add(p, mul(f.n, f.front - dot(f.n, p)));
    let uv = face.uv(p);
    [tidy(uv[0]), tidy(uv[1])]
}

/// The holes of a block in its front face's axes, counter-clockwise.
pub fn face_holes(w: &cutout::CutWall, face: &Face) -> Vec<Vec<V2>> {
    w.holes
        .iter()
        .map(|h| {
            let mut p: Vec<V2> = h.iter().map(|q| to_face(w, face, *q)).collect();
            if area(&p) < 0.0 {
                p.reverse();
            }
            p
        })
        .collect()
}

/// The look of a side round a hole the block has: a side of a piece not on its outline.
fn reveal_of(w: &cutout::CutWall) -> Option<Kv> {
    let outer: Vec<brush::Plane> = brushedit::parse(&w.hull).map(|s| brush::solid_faces(&s).1.into_iter().flatten().collect()).unwrap_or_default();
    for t in &w.texts {
        let Some(s) = brushedit::parse(t) else { continue };
        let (fs, _) = brush::solid_faces(&s);
        let kvs = brushedit::side_kvs(t);
        for x in &fs {
            let d = dot(x.normal, x.verts[0]);
            if outer.iter().any(|p| dot(p.n, x.normal) > 0.9999 && (p.d - d).abs() < EPS) {
                continue;
            }
            if let Some(kv) = kvs.get(x.side_index) {
                if !kv.iter().any(|(k, v)| k == "material" && v.to_ascii_uppercase().starts_with("TOOLS/")) {
                    return Some(kv.clone());
                }
            }
        }
    }
    None
}

/// The leaf standing in `hole` of `face`: a door, window or gate model whose box middle lies in the hole,
/// within reach of the face.
pub fn leaf_of(ed: &Editor, face: &Face, hole: &[V2]) -> Option<(u64, Ent)> {
    let (lo, hi) = bbox(hole);
    let models: Vec<&str> = crate::build::leaf::MODELS.iter().map(|m| m.1).collect();
    ed.doc
        .points()
        .filter(|(_, e)| e.get("model").is_some_and(|m| models.iter().any(|x| x.eq_ignore_ascii_case(m))))
        .filter(|(_, e)| e.get(crate::build::leaf::KEY).is_none())
        .find(|(_, e)| {
            let o: Vec<f64> = e.get("origin").unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if o.len() != 3 {
                return false;
            }
            let p = [o[0], o[1], o[2]];
            let q = face.uv(p);
            let across = dot(face.n, p) - face.d;
            // the origin is the hinge: on the hole's edge, a little past its ends
            q[0] > lo[0] - 64.0 && q[0] < hi[0] + 64.0 && q[1] > lo[1] - 16.0 && q[1] < hi[1] && across.abs() < 64.0
        })
        .map(|(id, e)| (id, e.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3, mat: &str) -> String {
        let mut n = 100u64;
        brushedit::box_solid(lo, hi, mat, || {
            n += 1;
            n
        })
    }

    fn halves_for(text: &str, n: V3, at: V3, kind: Kind, w: f64, h: f64) -> (Face, Vec<V2>, Vec<Half>) {
        let face = face_facing(text, n, at).unwrap();
        let r = Req { sid: 1, n, at, kind, w, h, z0: 0.0, arch: false, leaf: false };
        let hole = outline_for(&face, &r, w, h, false).unwrap();
        let hs = halves(&face, &hole);
        (face, hole, hs)
    }

    #[test]
    fn a_door_through_a_thick_block_keeps_every_side_it_had() {
        let t = boxed([0.0, 0.0, 0.0], [256.0, 200.0, 160.0], "BRICK/BRICKWALL001");
        let (_, hole, hs) = halves_for(&t, [0.0, -1.0, 0.0], [128.0, 0.0, 40.0], Kind::Door, 56.0, 112.0);
        assert_eq!(hole.len(), 4);
        let mut fresh = temp_ids();
        let (pieces, inside) = carve(&t, &hs, &reveal_kv("X/Y"), &mut fresh).unwrap().unwrap();
        // left, right and over the door; nothing under it
        assert_eq!(pieces.len(), 3);
        let vol: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum();
        assert!((vol + 56.0 * 112.0 * 200.0 - 256.0 * 200.0 * 160.0).abs() < 1e-3, "{vol}");
        assert!((crate::reshape::volume(&inside).unwrap() - 56.0 * 112.0 * 200.0).abs() < 1e-3);
        // a side of the block a piece keeps is the block's, to the byte; the new ones are the reveal's
        let old = brushedit::side_kvs(&t);
        for p in &pieces {
            for s in brushedit::side_kvs(p) {
                let id = s.iter().find(|(k, _)| k == "id").unwrap().1.parse::<u64>().unwrap();
                let mine: Vec<_> = s.iter().filter(|(k, _)| k != "id").collect();
                if id < 2_000_000_000 {
                    assert!(old.iter().any(|o| o.iter().filter(|(k, _)| k != "id").collect::<Vec<_>>() == mine), "{s:?}");
                } else {
                    assert!(s.iter().any(|(k, v)| k == "material" && v == "X/Y"));
                }
            }
        }
    }

    #[test]
    fn a_block_with_no_face_behind_gets_an_oblique_tunnel() {
        // a wedge: upright back face at x = 0, the slope falling to x = 128
        let slope = side_kv(&reveal_kv("A/B"), plane_text([[0.0, 0.0, 128.0], [128.0, 0.0, 0.0], [128.0, 64.0, 0.0]], [1.0, 0.0, 1.0]), [1.0, 0.0, 1.0], 50);
        let text = crate::reshape::with_extra_side(&boxed([0.0, 0.0, 0.0], [128.0, 64.0, 128.0], "A/B"), slope).unwrap();
        let v = crate::reshape::volume(&text).unwrap();
        assert!((v - 128.0 * 128.0 * 64.0 / 2.0).abs() < 1e-3, "{v}");
        let (face, _, hs) = halves_for(&text, [-1.0, 0.0, 0.0], [0.0, 32.0, 30.0], Kind::Window, 24.0, 24.0);
        assert!(face.upright());
        let mut fresh = temp_ids();
        let (pieces, inside) = carve(&text, &hs, &reveal_kv("X/Y"), &mut fresh).unwrap().unwrap();
        let got: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum::<f64>() + crate::reshape::volume(&inside).unwrap();
        assert!((got - v).abs() < 1e-3);
        for p in &pieces {
            let s = brushedit::parse(p).unwrap();
            let (fs, planes) = brush::solid_faces(&s);
            assert_eq!(fs.len(), planes.iter().flatten().count(), "closed: {p}");
        }
    }

    #[test]
    fn a_hole_bigger_than_the_face_is_refused() {
        let t = boxed([0.0, 0.0, 0.0], [48.0, 16.0, 160.0], "A/B");
        let face = face_facing(&t, [0.0, -1.0, 0.0], [24.0, 0.0, 40.0]).unwrap();
        let r = Req { sid: 1, n: [0.0, -1.0, 0.0], at: [24.0, 0.0, 40.0], kind: Kind::Door, w: 56.0, h: 112.0, z0: 0.0, arch: false, leaf: false };
        assert!(outline_for(&face, &r, 56.0, 112.0, false).is_err());
    }

    #[test]
    fn faces_get_axes_that_run_with_the_grid() {
        let t = boxed([0.0, 0.0, 0.0], [256.0, 16.0, 128.0], "A/B");
        let f = face_facing(&t, [0.0, -1.0, 0.0], [10.0, 0.0, 10.0]).unwrap();
        assert_eq!((f.t, f.b), ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]));
        let top = face_facing(&t, [0.0, 0.0, 1.0], [10.0, 8.0, 128.0]).unwrap();
        assert_eq!(top.t, [1.0, 0.0, 0.0]);
        assert!(top.level() && f.upright());
    }
}
