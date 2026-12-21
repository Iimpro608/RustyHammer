//! Texture axes that lie in their face. A Source face takes its texture by projecting along uaxis/vaxis, so
//! an axis that leaves the face's plane stretches the picture by 1/cos of the angle between them. Here: laying
//! axes into a plane with the least visible change, and wrapping one texture over many faces so the picture
//! runs on across their shared edges, the way paper folds round a box.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::brush::V3;
use crate::build::geom;
use crate::faces::Mapping;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

fn unit(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { a }
}

/// `x` turned about the unit axis `k` by `a` radians.
fn turn(x: V3, k: V3, a: f64) -> V3 {
    let (s, c) = a.sin_cos();
    let kx = cross(k, x);
    let d = dot(k, x) * (1.0 - c);
    [x[0] * c + kx[0] * s + k[0] * d, x[1] * c + kx[1] * s + k[1] * d, x[2] * c + kx[2] * s + k[2] * d]
}

/// An axis leaving the face by more than about a degree: the stretch starts to show on a long face.
pub fn stretched(u: V3, v: V3, n: V3) -> bool {
    let n = unit(n);
    dot(unit(u), n).abs() > 0.02 || dot(unit(v), n).abs() > 0.02
}

/// `u`, `v` laid into the plane facing `n` with the least change: each loses only its part along the normal,
/// so the picture keeps its turn as seen face-on.
pub fn into_plane(u: V3, v: V3, n: V3) -> (V3, V3) {
    let n = unit(n);
    let pu = sub(u, mul(n, dot(u, n)));
    let a = if len(pu) > 1e-3 * len(u).max(1e-9) { unit(pu) } else { geom::lay_axes(n).0 };
    let pv = sub(sub(v, mul(n, dot(v, n))), mul(a, dot(v, a)));
    let b = if len(pv) > 1e-3 * len(v).max(1e-9) {
        unit(pv)
    } else {
        let b = unit(cross(n, a));
        let like = if dot(v, v) > 1e-12 { v } else { geom::lay_axes(n).1 };
        if dot(b, like) < 0.0 { mul(b, -1.0) } else { b }
    };
    (a, b)
}

/// Axes of a face that had normal `from` and now faces `to`: turned the shortest way with it, then laid flat.
pub fn turned_with(u: V3, v: V3, from: V3, to: V3) -> (V3, V3) {
    let (f, t) = (unit(from), unit(to));
    let k = cross(f, t);
    let (u, v) = if len(k) > 1e-9 {
        let a = len(k).atan2(dot(f, t));
        let k = unit(k);
        (turn(u, k, a), turn(v, k, a))
    } else {
        (u, v)
    };
    into_plane(u, v, t)
}

/// "[x y z shift] scale" → direction, shift and the scale exactly as written.
pub fn read_axis(s: &str) -> Option<(V3, f64, String)> {
    let close = s.find(']')?;
    let v: Vec<f64> = s[..close].split(|c: char| c.is_whitespace() || c == '[').filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect();
    if v.len() != 4 {
        return None;
    }
    Some(([v[0], v[1], v[2]], v[3], s[close + 1..].trim().to_string()))
}

pub fn write_axis(d: V3, shift: f64, scale: &str) -> String {
    let f = crate::brushedit::fmt;
    format!("[{} {} {} {}] {}", f(d[0], 6), f(d[1], 6), f(d[2], 6), f(shift, 3), scale)
}

/// The side's uaxis/vaxis laid into the plane facing `to`, turned along from `from`, when they leave that
/// plane; shift and scale stay as written. A side whose axes already lie in it is left alone.
pub fn relay_side(kv: &mut [(String, String)], from: V3, to: V3) {
    let get = |kv: &[(String, String)], k: &str| kv.iter().find(|(kk, _)| kk.eq_ignore_ascii_case(k)).and_then(|(_, v)| read_axis(v));
    let (Some((u, su, cu)), Some((v, sv, cv))) = (get(kv, "uaxis"), get(kv, "vaxis")) else { return };
    if !stretched(u, v, to) {
        return;
    }
    let (nu, nv) = turned_with(u, v, from, to);
    for (k, val) in kv.iter_mut() {
        if k.eq_ignore_ascii_case("uaxis") {
            *val = write_axis(nu, su, &cu);
        } else if k.eq_ignore_ascii_case("vaxis") {
            *val = write_axis(nv, sv, &cv);
        }
    }
}

/// `new` (the solid `old` reshaped side for side) with the axes of every side that turned laid back into it.
pub fn keep_flat(old: &str, new: &str) -> String {
    let planes = |t: &str| crate::brushedit::parse(t).map(|s| crate::brush::solid_faces(&s).1).unwrap_or_default();
    let (a, b) = (planes(old), planes(new));
    let mut out = new.to_string();
    for (i, mut kv) in crate::brushedit::side_kvs(new).into_iter().enumerate() {
        let (Some(Some(pa)), Some(Some(pb))) = (a.get(i), b.get(i)) else { continue };
        if dot(pa.n, pb.n) > 1.0 - 1e-9 {
            continue;
        }
        let before = kv.clone();
        relay_side(&mut kv, pa.n, pb.n);
        if kv != before {
            let get = |k: &str| kv.iter().find(|(kk, _)| kk.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).unwrap_or_default();
            out = crate::brushedit::set_side(&out, i, &[("uaxis", get("uaxis")), ("vaxis", get("vaxis"))]);
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ wrapping

/// One face to wrap: its polygon, outward normal, current mapping, texture size, a group (the material) and
/// its block, an index into the solids laid with it (`usize::MAX` for none). Only faces of one group run on
/// into each other, and they share one scale. A `lead` face was just laid by hand: its look is kept exactly
/// and the rest of its group follows it.
#[derive(Clone, Debug)]
pub struct Piece {
    pub poly: Vec<V3>,
    pub n: V3,
    pub map: Mapping,
    pub tex: (u32, u32),
    pub group: String,
    pub lead: bool,
    pub block: usize,
}

/// A block as its planes (outward normal and distance, inside where n·p ≤ d) and its box: what hides the
/// faces behind or inside it. Blocks next to the ones being laid take part only so.
#[derive(Clone, Debug)]
pub struct Solid {
    pub planes: Vec<(V3, f64)>,
    pub lo: V3,
    pub hi: V3,
}

impl Solid {
    /// Whether `p` lies inside, a hundredth of a unit in from every side.
    fn holds(&self, p: V3) -> bool {
        (0..3).all(|k| p[k] > self.lo[k] && p[k] < self.hi[k]) && self.planes.iter().all(|(n, d)| dot(*n, p) < d - 0.01)
    }

    fn near(&self, lo: V3, hi: V3, d: f64) -> bool {
        (0..3).all(|k| self.lo[k] <= hi[k] + d && self.hi[k] >= lo[k] - d)
    }
}

/// Where the picture still breaks after laying: along `a`..`b` the two sides differ by `texels`.
#[derive(Clone, Debug, PartialEq)]
pub struct Seam {
    pub a: V3,
    pub b: V3,
    pub texels: f64,
}

/// How a laid face hands its picture to a neighbour: across a line both planes hold, from `p0` along `e` for
/// `len` (a shared edge, or the corner where two walls would meet if drawn on), or with the same axes and
/// shifts (no line) when both face the same way, `p0` then being where they come nearest. `kind` says which
/// hand-overs go first.
#[derive(Clone, Copy, Debug)]
struct Link {
    to: usize,
    p0: V3,
    e: Option<V3>,
    len: f64,
    kind: u8,
}

/// One wall, floor or top in one plane, cut into blocks: the same axes and shifts, so no joint shows.
const SAME: u8 = 0;
/// Wall to wall round a corner, with or without an edge in common: the picture runs on like a ribbon.
const RIBBON: u8 = 1;
/// Round a corner into the narrow end of a wall: after every long face, so that a ring of walls closes at a
/// wall's end rather than in a corner of the room.
const END: u8 = 2;
/// A wall to its top or bottom over their edge. A top takes its picture from the wall on the outer side of
/// the work, so that tops cut to meet on a slant run along their walls with their rows meeting on the cut.
const RIM: u8 = 3;
/// The tops of two walls cut to meet on a slant, the line between them halving their turn: the picture is
/// mirrored over that line, so both run along their own wall and meet with no seam on it. Only for tops no
/// wall reaches: a mirrored top breaks with its own wall.
const MITRE: u8 = 4;
/// Any other shared edge.
const EDGE: u8 = 5;
/// Faces looking the same way some way apart.
const FAR: u8 = 6;
/// Into a face hidden against another block: last, and it passes nothing on.
const HIDDEN: u8 = 7;

/// Edges this close, in units, are one edge: a block turned by a fraction of a degree has its corners rounded
/// to thousandths, one placed by hand may stand half a unit off.
const NEAR: f64 = 0.5;
/// Planes this close, in units, are one plane.
const PLANE_GAP: f64 = 1.0;
/// Normals within about a degree.
const FLAT: f64 = 0.99985;
/// Faces whose normals differ by less than about 5° count as looking the same way: kerb stones or road
/// plates with slightly sloping tops.
const NEAR_WAY: f64 = 0.996;
/// Below this |n.z| (about 15° off upright) a face is a wall, and its picture runs round corners.
const WALL: f64 = 0.26;
/// Two walls whose ends lie this close in plan (a thick wall's width) still turn a corner together.
const CORNER_GAP: f64 = 32.0;
/// A ring of walls laid face by face that misses a whole number of tiles by at most this part is stretched
/// along to close.
const LOOP_FIT: f64 = 0.03;
/// A mismatch under this many texels does not show.
const SEAM: f64 = 1.0;
/// Steeper than this (|n.z| below, about 15°) a face is a wall or a slope, and its picture has an up.
const LEVEL: f64 = 0.966;
/// The size of one tile, in units, when nothing says how large the picture should be.
const TILE: f64 = 256.0;
/// Walls whose planes lie within this of each other at every corner, in units, are one wall plane.
const PLANE_TOL: f64 = 1.0;
/// A wall ending this far short of the line where it would meet another, in units, still turns the corner
/// with it: blocks set by hand stand a unit or two apart, or into each other.
const JOIN_GAP: f64 = 3.0;
/// A face with a block this close in front of it, in units, looks into a crack nobody sees into.
const CRACK: f64 = 3.0;
/// A face showing less than this part of itself is hidden.
const SHOWN: f64 = 0.03;
/// A wall plane no wider than this, in units, is the narrow end of a wall: where a ring is best left open.
const NARROW: f64 = 32.0;
/// The most a wall's picture is stretched along it to close a ring of walls: more shows next to a wall that is
/// not stretched.
const STRETCH: f64 = 0.04;
/// How much a seam would show where two walls meet, per unit of the joint: running on nearly flat, round an
/// outer corner, an inner one, at a T, at the narrow end of a wall.
const FLAT_ON: f64 = 50.0;
const OUTER: f64 = 10.0;
const INNER: f64 = 5.0;
const TEE: f64 = 4.0;
const END_ON: f64 = 1.0;
/// More rings than this in one patch of walls are left with their seams: each one asks a solve of all before.
const MAX_RINGS: usize = 160;

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn area(poly: &[V3]) -> f64 {
    let mut s = [0.0; 3];
    for i in 1..poly.len().saturating_sub(1) {
        let c = cross(sub(poly[i], poly[0]), sub(poly[i + 1], poly[0]));
        s = [s[0] + c[0], s[1] + c[1], s[2] + c[2]];
    }
    len(s) / 2.0
}

fn centre(poly: &[V3]) -> V3 {
    let s = poly.iter().fold([0.0; 3], |s, p| add(s, *p));
    mul(s, 1.0 / poly.len().max(1) as f64)
}

fn bounds(poly: &[V3]) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in poly {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// How far apart two boxes are along the axis where they are furthest apart; 0 when they touch.
fn box_gap(a: &(V3, V3), b: &(V3, V3)) -> f64 {
    (0..3).map(|k| (a.0[k] - b.1[k]).max(b.0[k] - a.1[k])).fold(0.0, f64::max)
}

fn extent(poly: &[V3], a: V3) -> f64 {
    let (lo, hi) = poly.iter().map(|p| dot(*p, a)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    hi - lo
}

/// The longest stretch of edge two polygons share: (a point on it, its direction, its length).
fn shared_edge(a: &[V3], b: &[V3]) -> Option<(V3, V3, f64)> {
    let mut best: Option<(V3, V3, f64)> = None;
    for i in 0..a.len() {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        let l = len(sub(q, p));
        if l < 0.5 {
            continue;
        }
        let e = mul(sub(q, p), 1.0 / l);
        let off = |x: V3| {
            let d = sub(x, p);
            len(sub(d, mul(e, dot(d, e))))
        };
        for j in 0..b.len() {
            let (c, d) = (b[j], b[(j + 1) % b.len()]);
            if off(c) > NEAR || off(d) > NEAR {
                continue;
            }
            let (tc, td) = (dot(sub(c, p), e), dot(sub(d, p), e));
            let (lo, hi) = (tc.min(td).max(0.0), tc.max(td).min(l));
            if hi - lo > 0.5 && best.is_none_or(|x| hi - lo > x.2) {
                // the start of the common stretch, so that p0 + e·len lies on both edges too
                best = Some((sub(p, mul(e, -lo)), e, hi - lo));
            }
        }
    }
    best
}

/// The point of segment a..b nearest `p`.
fn nearest_on(p: V3, a: V3, b: V3) -> V3 {
    let d = sub(b, a);
    let l2 = dot(d, d);
    let t = if l2 > 1e-12 { (dot(sub(p, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    add(a, mul(d, t))
}

/// The middle of where two faces come nearest each other: the joint a picture is passed over when they face
/// the same way and share no line.
fn contact(a: &[V3], b: &[V3]) -> V3 {
    let mut pairs: Vec<(f64, V3)> = Vec::new();
    for (x, y) in [(a, b), (b, a)] {
        for p in x {
            let q = (0..y.len()).map(|k| nearest_on(*p, y[k], y[(k + 1) % y.len()])).min_by(|q, r| len(sub(*q, *p)).total_cmp(&len(sub(*r, *p))));
            if let Some(q) = q {
                pairs.push((len(sub(q, *p)), mul(add(*p, q), 0.5)));
            }
        }
    }
    let best = pairs.iter().map(|x| x.0).fold(f64::MAX, f64::min);
    let close: Vec<V3> = pairs.iter().filter(|x| x.0 <= best + 0.5).map(|x| x.1).collect();
    if close.is_empty() {
        return mul(add(centre(a), centre(b)), 0.5);
    }
    centre(&close)
}

/// The direction of a face's longest edge: what its picture is laid along when nothing else says.
fn long_edge(poly: &[V3]) -> V3 {
    let mut best = ([1.0, 0.0, 0.0], 0.0);
    for i in 0..poly.len() {
        let d = sub(poly[(i + 1) % poly.len()], poly[i]);
        if len(d) > best.1 + 1e-6 {
            best = (unit(d), len(d));
        }
    }
    best.0
}

/// Whether `a` and `b` lie along each other or across, within about a degree.
fn square_to(a: V3, b: V3) -> bool {
    let c = dot(unit(a), unit(b)).abs();
    c > 0.9998 || c < 0.0175
}

fn is_wall(f: &Piece) -> bool {
    unit(f.n)[2].abs() < WALL
}

/// A face that is not a wall and is much longer than wide: the top of a wall or a kerb, whose picture runs
/// along it.
fn strip(f: &Piece) -> bool {
    let e = long_edge(&f.poly);
    !is_wall(f) && extent(&f.poly, e) >= 2.0 * extent(&f.poly, cross(unit(f.n), e))
}

/// How far `b` stands off `a`'s plane and the other way round, in units, at the corners furthest from it.
fn plane_off(a: &Piece, b: &Piece) -> f64 {
    let off = |a: &Piece, b: &Piece| b.poly.iter().map(|q| dot(unit(a.n), sub(*q, a.poly[0])).abs()).fold(0.0, f64::max);
    off(a, b).max(off(b, a))
}

/// Whether one picture may lie on both without lying aslant on either: strips only along each other, other
/// faces with their edges along or across.
fn along(a: &Piece, b: &Piece) -> bool {
    let (ea, eb, na) = (long_edge(&a.poly), long_edge(&b.poly), unit(a.n));
    // seen face-on from a: a kerb top sloping a few degrees still runs along its neighbour
    let eb = unit(sub(eb, mul(na, dot(eb, na))));
    if strip(a) || strip(b) {
        return dot(ea, eb).abs() > 0.9998;
    }
    square_to(ea, eb)
}

type P2 = [f64; 2];

/// Two axes in the plane facing `n`, for seeing a face face-on.
fn basis(n: V3) -> (V3, V3) {
    let n = unit(n);
    let a = unit(if n[0].abs() < 0.9 { cross(n, [1.0, 0.0, 0.0]) } else { cross(n, [0.0, 1.0, 0.0]) });
    (a, cross(n, a))
}

/// The polygon seen face-on from `n`, wound anticlockwise.
fn flat2(poly: &[V3], n: V3) -> Vec<P2> {
    let (a, b) = basis(n);
    let mut p: Vec<P2> = poly.iter().map(|q| [dot(*q, a), dot(*q, b)]).collect();
    if area2(&p) < 0.0 {
        p.reverse();
    }
    p
}

fn area2(p: &[P2]) -> f64 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Which side of a → b the point `p` lies: positive on the left.
fn side2(a: P2, b: P2, p: P2) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

/// The part of `s` inside the convex anticlockwise `c`.
fn clip2(s: &[P2], c: &[P2]) -> Vec<P2> {
    let mut out = s.to_vec();
    for i in 0..c.len() {
        if out.is_empty() {
            break;
        }
        let (a, b) = (c[i], c[(i + 1) % c.len()]);
        let inp = std::mem::take(&mut out);
        for j in 0..inp.len() {
            let (p, q) = (inp[j], inp[(j + 1) % inp.len()]);
            let (dp, dq) = (side2(a, b, p), side2(a, b, q));
            if dp >= 0.0 {
                out.push(p);
            }
            if (dp >= 0.0) != (dq >= 0.0) {
                let t = dp / (dp - dq);
                out.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
    }
    out
}

fn seg_dist2(p: P2, a: P2, b: P2) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = d[0] * d[0] + d[1] * d[1];
    let t = if l2 > 1e-12 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    ((p[0] - a[0] - d[0] * t).powi(2) + (p[1] - a[1] - d[1] * t).powi(2)).sqrt()
}

/// How far apart two convex outlines lie in their plane: 0 when they touch or overlap.
fn gap2(a: &[P2], b: &[P2]) -> f64 {
    if area2(&clip2(a, b)) > 1e-6 {
        return 0.0;
    }
    let mut g = f64::MAX;
    for (x, y) in [(a, b), (b, a)] {
        for p in x {
            for i in 0..y.len() {
                g = g.min(seg_dist2(*p, y[i], y[(i + 1) % y.len()]));
            }
        }
    }
    g
}

/// A face seen face-on, to ask whether a point of its plane lies on it.
struct Outline {
    a: V3,
    b: V3,
    p: Vec<P2>,
}

impl Outline {
    fn of(f: &Piece) -> Outline {
        let (a, b) = basis(f.n);
        Outline { a, b, p: flat2(&f.poly, f.n) }
    }

    /// Whether `q` lies on the face, give or take `tol` units.
    fn holds(&self, q: V3, tol: f64) -> bool {
        let q = [dot(q, self.a), dot(q, self.b)];
        let p = &self.p;
        (0..p.len()).all(|k| {
            let (a, b) = (p[k], p[(k + 1) % p.len()]);
            side2(a, b, q) / ((b[0] - a[0]).hypot(b[1] - a[1])).max(1e-9) >= -tol
        })
    }
}

/// Whether the point `p` of a face facing `n` is out of sight: inside another block just in front of it, or
/// with one in front closer than `CRACK`. `own` is the face's block; `beside`, a block that hides it only by
/// touching: the other wall of a sharp inner corner stands within the crack's depth of this one.
fn covered(p: V3, n: V3, own: usize, beside: usize, solids: &[Solid], near: &[usize]) -> bool {
    let (close, far) = (add(p, mul(n, 0.5)), add(p, mul(n, CRACK)));
    near.iter().any(|&k| k != own && (solids[k].holds(close) || (k != beside && solids[k].holds(far))))
}

/// How much of each face shows, from points spread over it: the rest is inside or against other blocks.
fn sight(faces: &[Piece], solids: &[Solid], near: &[Vec<usize>]) -> Vec<f64> {
    faces
        .iter()
        .zip(near)
        .map(|(f, near)| {
            if f.poly.len() < 3 {
                return 0.0;
            }
            let n = unit(f.n);
            let o = Outline::of(f);
            let off = dot(n, f.poly[0]);
            let (lo, hi) = o.p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
            let step = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 16.0).max(2.0);
            let cells = |k: usize| (((hi[k] - lo[k]) / step).ceil() as usize).max(1);
            let (nx, ny) = (cells(0), cells(1));
            let (mut all, mut shows) = (0, 0);
            for i in 0..nx {
                for j in 0..ny {
                    let q = [lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.5) / nx as f64, lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.5) / ny as f64];
                    let p = add(add(mul(o.a, q[0]), mul(o.b, q[1])), mul(n, off));
                    if !o.holds(p, 0.0) {
                        continue;
                    }
                    all += 1;
                    if !covered(p, n, f.block, usize::MAX, solids, near) {
                        shows += 1;
                    }
                }
            }
            if all == 0 {
                return if covered(centre(&f.poly), n, f.block, usize::MAX, solids, near) { 0.0 } else { 1.0 };
            }
            shows as f64 / all as f64
        })
        .collect()
}

/// Whether face `i` is covered by a block's face back to back with it just beside the line of `l`, a unit
/// in from where it comes nearest the line.
fn buried_at(faces: &[Piece], boxes: &[(V3, V3)], i: usize, l: &Link) -> bool {
    let (Some(e), f) = (l.e, &faces[i]) else { return false };
    let n = unit(f.n);
    let mid = add(l.p0, mul(e, l.len / 2.0));
    let w = unit(cross(e, n));
    let (lo, hi) = f.poly.iter().map(|q| dot(sub(*q, mid), w)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let s = dot(sub(centre(&f.poly), mid), w);
    let edge = if lo <= 0.0 && hi >= 0.0 { 0.0 } else if s > 0.0 { lo } else { hi };
    let q = add(mid, mul(w, edge + s.signum()));
    (0..faces.len()).any(|j| {
        let b = &faces[j];
        let nj = unit(b.n);
        j != i
            && b.poly.len() >= 3
            && dot(n, nj) < -FLAT
            && (0..3).all(|k| q[k] >= boxes[j].0[k] - PLANE_GAP && q[k] <= boxes[j].1[k] + PLANE_GAP)
            && dot(nj, sub(q, b.poly[0])).abs() <= PLANE_GAP
            && {
                let p = flat2(&b.poly, nj);
                let qq = flat2(&[q, q, q], nj)[0];
                (0..p.len()).all(|k| side2(p[k], p[(k + 1) % p.len()], qq) >= -1e-6)
            }
    })
}

/// The corner two walls turn together: the line where their planes meet, when each wall ends (or runs)
/// within `CORNER_GAP` of it, they stand side by side along it, and they wind the same way round it, both
/// outside or both inside. (A point on the line where both stand, its direction, how long they stand along
/// it.) An L of two blocks, the end of one against the side of the other, turns its outer and its inner
/// corner here though the faces share no edge.
fn corner(a: &Piece, b: &Piece) -> Option<(V3, V3, f64)> {
    let (na, nb) = (unit(a.n), unit(b.n));
    let k = cross(na, nb);
    let kl = len(k);
    // within about a degree of one plane, or of back to back
    if kl < 0.0175 {
        return None;
    }
    let e = mul(k, 1.0 / kl);
    let (da, db) = (dot(na, a.poly[0]), dot(nb, b.poly[0]));
    let p = mul(add(mul(cross(nb, k), da), mul(cross(k, na), db)), 1.0 / (kl * kl));
    // across the line in each plane: how far the face lies from it, and to which side most of it is
    let off = |f: &Piece, n: V3| -> Option<(f64, V3)> {
        let w = unit(cross(e, n));
        let (lo, hi) = f.poly.iter().map(|q| dot(sub(*q, p), w)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        let gap = if lo <= 0.0 && hi >= 0.0 { 0.0 } else { lo.abs().min(hi.abs()) };
        let s = dot(sub(centre(&f.poly), p), w);
        (gap <= CORNER_GAP && s.abs() > 0.5).then(|| (gap, mul(w, s.signum())))
    };
    let ((_, to_a), (_, to_b)) = (off(a, na)?, off(b, nb)?);
    let (x, y) = (dot(na, to_b), dot(nb, to_a));
    if x.abs() < 0.02 || y.abs() < 0.02 || x.signum() != y.signum() {
        return None;
    }
    let span = |f: &Piece| f.poly.iter().map(|q| dot(sub(*q, p), e)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let ((la, ha), (lb, hb)) = (span(a), span(b));
    let (lo, hi) = (la.max(lb), ha.min(hb));
    (hi - lo > 0.5).then(|| (add(p, mul(e, lo)), e, hi - lo))
}

/// Where wall `a` meets wall `b` so that one picture can run on from one to the other: on the line both
/// planes hold, each face reaching it (or ending within `JOIN_GAP` of it) on a side of it that shows, the two
/// winding round it the same way. A wall that runs on past the line, the side of a wall another one ends
/// against, meets there twice, once each side. For each meeting: the middle of the part of the line both
/// show along, the ends of that part, its length, and how much a seam there would show (`OUTER` and on).
fn meet(a: &Piece, b: &Piece, solids: &[Solid], near_a: &[usize], near_b: &[usize]) -> Vec<(V3, [V3; 2], f64, f64)> {
    let (na, nb) = (unit(a.n), unit(b.n));
    let k = cross(na, nb);
    let kl = len(k);
    if kl < 1e-3 {
        return Vec::new();
    }
    let e = mul(k, 1.0 / kl);
    let (da, db) = (dot(na, a.poly[0]), dot(nb, b.poly[0]));
    let p = mul(add(mul(cross(nb, k), da), mul(cross(k, na), db)), 1.0 / (kl * kl));
    let range = |f: &Piece, w: V3| f.poly.iter().map(|q| dot(sub(*q, p), w)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    let (wa, wb) = (unit(cross(e, na)), unit(cross(e, nb)));
    let ((la, ha), (lb, hb)) = (range(a, wa), range(b, wb));
    let ((ea, fa), (eb, fb)) = (range(a, e), range(b, e));
    let (lo, hi) = (ea.max(eb), fa.min(fb));
    if hi - lo < 0.5 {
        return Vec::new();
    }
    // (side of the line, how far short of it the face ends, how far in from there to look whether it shows)
    let sides = |l: f64, h: f64| -> Vec<(f64, f64, f64)> {
        let mut out = Vec::new();
        if h > 0.5 {
            let gap = l.max(0.0);
            out.push((1.0, gap, ((h - gap) / 2.0).min(1.5)));
        }
        if l < -0.5 {
            let gap = (-h).max(0.0);
            out.push((-1.0, gap, ((-l - gap) / 2.0).min(1.5)));
        }
        out.retain(|s| s.1 <= JOIN_GAP);
        out
    };
    let (oa, ob) = (Outline::of(a), Outline::of(b));
    let tee = (la < -0.5 && ha > 0.5) || (lb < -0.5 && hb > 0.5);
    let mut found = Vec::new();
    for &(sa, ga, ia) in &sides(la, ha) {
        for &(sb, gb, ib) in &sides(lb, hb) {
            let (ta, tb) = (mul(wa, sa), mul(wb, sb));
            let (x, y) = (dot(na, tb), dot(nb, ta));
            // both outside the fold or both inside it; or nearly one plane, each going on where the other ends
            let flat = x.abs() < 0.02 && y.abs() < 0.02 && dot(ta, tb) < -0.99 && dot(na, nb) > 0.0;
            if !(flat || (x * y > 0.0 && x.abs() >= 0.02 && y.abs() >= 0.02)) {
                continue;
            }
            const K: usize = 8;
            let step = (hi - lo) / K as f64;
            let shown: Vec<f64> = (0..K)
                .map(|s| lo + step * (s as f64 + 0.5))
                .filter(|&t| {
                    let l = add(p, mul(e, t));
                    let (qa, qb) = (add(l, mul(ta, ga + ia)), add(l, mul(tb, gb + ib)));
                    oa.holds(qa, 0.3) && ob.holds(qb, 0.3) && !covered(qa, na, a.block, b.block, solids, near_a) && !covered(qb, nb, b.block, a.block, solids, near_b)
                })
                .collect();
            let (Some(&first), Some(&last)) = (shown.first(), shown.last()) else { continue };
            let mid = shown.iter().sum::<f64>() / shown.len() as f64;
            let ends = [add(p, mul(e, (first - step / 2.0).max(lo))), add(p, mul(e, (last + step / 2.0).min(hi)))];
            let kind = if dot(na, nb) > 0.985 {
                FLAT_ON
            } else if tee {
                TEE
            } else if x < 0.0 {
                OUTER
            } else {
                INNER
            };
            found.push((add(p, mul(e, mid)), ends, step * shown.len() as f64, kind));
        }
    }
    found
}

fn links(faces: &[Piece], up: &[bool], boxes: &[(V3, V3)]) -> Vec<Vec<Link>> {
    let mut out = vec![Vec::new(); faces.len()];
    for i in 0..faces.len() {
        for j in i + 1..faces.len() {
            let (a, b) = (&faces[i], &faces[j]);
            if !a.group.eq_ignore_ascii_case(&b.group) || a.poly.len() < 3 || b.poly.len() < 3 {
                continue;
            }
            let gap = box_gap(&boxes[i], &boxes[j]);
            let (na, nb) = (unit(a.n), unit(b.n));
            let one_plane = dot(na, nb) > FLAT && plane_off(a, b) <= PLANE_GAP;
            let walls = is_wall(a) && is_wall(b);
            let mut link: Option<(V3, Option<V3>, f64, u8)> = None;
            if one_plane && gap <= PLANE_GAP && gap2(&flat2(&a.poly, na), &flat2(&b.poly, na)) <= PLANE_GAP {
                // one wall cut into blocks takes one picture; tops of walls meeting at a corner do not, each
                // follows its own wall
                if walls || along(a, b) {
                    link = Some(([0.0; 3], None, 0.0, SAME));
                } else if let Some((p, e, l)) = shared_edge(&a.poly, &b.poly).filter(|(_, e, _)| mitred(a, b, *e)) {
                    link = Some((p, Some(e), l, MITRE));
                } else {
                    continue;
                }
            }
            if link.is_none() && walls && up[i] && up[j] && gap <= CORNER_GAP {
                link = corner(a, b).map(|(p, e, l)| (p, Some(e), l, RIBBON));
            }
            // back to back faces of two blocks share their edges too, but folding a picture flat over to the
            // other side of a block only makes a seam on the face beyond
            if link.is_none() && !one_plane && gap <= NEAR && dot(na, nb) > -0.98 {
                link = shared_edge(&a.poly, &b.poly).map(|(p, e, l)| (p, Some(e), l, if is_wall(a) != is_wall(b) { RIM } else { EDGE }));
            }
            if link.is_none() && dot(na, nb) > NEAR_WAY && along(a, b) {
                link = Some(([0.0; 3], None, 0.0, FAR));
            }
            if let Some((mut p0, e, len, kind)) = link {
                if e.is_none() {
                    p0 = contact(&a.poly, &b.poly);
                }
                out[i].push(Link { to: j, p0, e, len, kind });
                out[j].push(Link { to: i, p0, e, len, kind });
            }
        }
    }
    out
}

/// Whether the line along `e` between two tops in one plane halves the turn from one to the other: each runs
/// off it at the same angle, as wall tops cut to meet on a slant do.
fn mitred(a: &Piece, b: &Piece, e: V3) -> bool {
    let (ea, eb) = (long_edge(&a.poly), long_edge(&b.poly));
    strip(a) && strip(b) && dot(ea, eb).abs() < 0.9998 && (dot(ea, e).abs() - dot(eb, e).abs()).abs() < 0.02 && dot(ea, e).abs() < 0.9998
}

pub(crate) fn across_edge(m: &Mapping, a: &[V3], na: V3, b: &[V3], nb: V3) -> Option<Mapping> {
    let (p0, e, len) = shared_edge(a, b)?;
    Some(carry(m, na, nb, &Link { to: 0, p0, e: Some(e), len, kind: EDGE }))
}

/// The mapping of face `b` that continues `m` (laid on a face facing `na`) over the link: the texture is
/// turned about the shared line onto `b`'s plane, and shifted so both give one texel at every point of it. Over
/// a mitre it is mirrored across the line instead, in the plane.
fn carry(m: &Mapping, na: V3, nb: V3, l: &Link) -> Mapping {
    if let (MITRE, Some(e)) = (l.kind, l.e) {
        let w = unit(cross(e, unit(na)));
        let o = dot(l.p0, w);
        let flip = |a: V3, shift: f64, s: f64| (sub(a, mul(w, 2.0 * dot(a, w))), shift + 2.0 * o * dot(w, a) / s);
        let ((u, su), (v, sv)) = (flip(m.u, m.shift[0], m.scale[0]), flip(m.v, m.shift[1], m.scale[1]));
        return Mapping { u, v, shift: [su, sv], scale: m.scale, rot: 0.0 };
    }
    let Some(e) = l.e else {
        // the same axes, laid into a plane a few degrees off and shifted so both show one texel where they meet
        if dot(unit(na), unit(nb)) > 1.0 - 1e-9 {
            return Mapping { rot: 0.0, ..m.clone() };
        }
        let (u, v) = turned_with(m.u, m.v, na, nb);
        let shift = [m.shift[0] + (dot(l.p0, m.u) - dot(l.p0, u)) / m.scale[0], m.shift[1] + (dot(l.p0, m.v) - dot(l.p0, v)) / m.scale[1]];
        return Mapping { u, v, shift, scale: m.scale, rot: 0.0 };
    };
    let (na, nb) = (unit(na), unit(nb));
    let a = dot(e, cross(na, nb)).atan2(dot(na, nb));
    let (u, v) = (turn(m.u, e, a), turn(m.v, e, a));
    let shift = [m.shift[0] + (dot(l.p0, m.u) - dot(l.p0, u)) / m.scale[0], m.shift[1] + (dot(l.p0, m.v) - dot(l.p0, v)) / m.scale[1]];
    Mapping { u, v, shift, scale: m.scale, rot: 0.0 }
}

/// Upright axes of a face facing `n`: down the face, and across it the way Source lays an unturned picture
/// (u × v = −n). None on a level face.
fn upright(n: V3) -> Option<(V3, V3)> {
    let n = unit(n);
    if n[2].abs() > 0.9999 {
        return None;
    }
    let v = unit([n[0] * n[2], n[1] * n[2], n[2] * n[2] - 1.0]);
    Some((cross(n, v), v))
}

/// Whether the picture on `f` has an up that shows: any wall or slope however low, a sliver aside. A low
/// sloping cap with its picture come round a corner turned shows it turned as much as a tall one.
fn has_up(f: &Piece) -> bool {
    let n = unit(f.n);
    if n[2].abs() >= LEVEL {
        return false;
    }
    let Some((_, down)) = upright(n) else { return false };
    extent(&f.poly, down) >= 1.0
}

/// How far the picture of `m` on a face facing `n` stands from upright, in degrees.
fn tilt(m: &Mapping, n: V3) -> f64 {
    upright(n).map_or(0.0, |(_, v)| dot(unit(m.v), v).clamp(-1.0, 1.0).acos().to_degrees())
}

/// The signed turn of `m`'s picture away from upright about the face's normal, in degrees; 0 on a level face.
fn turn_off_up(m: &Mapping, n: V3) -> f64 {
    let n = unit(n);
    upright(n).map_or(0.0, |(_, v)| dot(cross(v, unit(m.v)), n).atan2(dot(v, unit(m.v))).to_degrees())
}

/// How far `m`'s turn is from `want`, in degrees, −180..180.
fn off_by(m: &Mapping, n: V3, want: f64) -> f64 {
    (turn_off_up(m, n) - want + 180.0).rem_euclid(360.0) - 180.0
}

/// How far `m` stands from the turn `want` (degrees off upright), in steps of 5° for ordering; 0 where the
/// up does not show.
fn tilt_cost(m: &Mapping, n: V3, up: bool, want: f64) -> i64 {
    let dev = if up { off_by(m, n, want).abs() } else { 0.0 };
    if dev < 2.0 { 0 } else { (dev / 5.0).round() as i64 + 1 }
}

/// `m` turned in its face to stand upright, then `deg` further; a mirrored picture stays mirrored. With `at`,
/// shifted so that the point shows the same texel as before.
fn stood_up(m: &Mapping, n: V3, at: Option<V3>) -> Mapping {
    stood_turned(m, n, at, 0.0)
}

fn stood_turned(m: &Mapping, n: V3, at: Option<V3>, deg: f64) -> Mapping {
    let Some((u, v)) = upright(n) else { return m.clone() };
    let n = unit(n);
    let flip = dot(cross(m.u, m.v), n) > 0.0;
    let (u, v) = (turn(u, n, deg.to_radians()), turn(v, n, deg.to_radians()));
    let mut r = Mapping { u: if flip { mul(u, -1.0) } else { u }, v, ..m.clone() };
    if let Some(q) = at {
        r.shift = [m.shift[0] + (dot(q, m.u) - dot(q, r.u)) / m.scale[0], m.shift[1] + (dot(q, m.v) - dot(q, r.v)) / m.scale[1]];
    }
    r
}

/// The face shows its picture exactly once across, both ways, as «по размеру грани» lays it: its scale comes
/// from the face's size, not from how large the picture should look.
fn fitted(f: &Piece) -> bool {
    fitted_face(&f.poly, &f.map, f.tex)
}

/// A square face showing its picture once at an ordinary scale may as well have been laid so on purpose: only
/// texels drawn out of square, or a scale far off any picture's usual size, give a fitting away.
pub fn fitted_face(poly: &[V3], m: &Mapping, tex: (u32, u32)) -> bool {
    let once = |a: V3, s: f64, t: u32| (extent(poly, a) / s.abs().max(1e-9) - t.max(1) as f64).abs() <= 0.01 * t.max(1) as f64;
    let s = m.scale[0].abs().max(m.scale[1].abs());
    once(m.u, m.scale[0], tex.0) && once(m.v, m.scale[1], tex.1) && (!even(m.scale) || !(0.05..=1.0).contains(&s))
}

/// The side's rotation number is not 0: someone turned this picture on purpose.
fn turned_by_hand(m: &Mapping) -> bool {
    let r = m.rot.rem_euclid(360.0);
    r.min(360.0 - r) > 0.01
}

/// Square texels, or as near as a ring stretched to close leaves them.
fn even(s: [f64; 2]) -> bool {
    (s[0].abs() - s[1].abs()).abs() <= (STRETCH + 0.005) * s[0].abs().max(s[1].abs())
}

/// The scale up a face: on a wall the axis that runs nearer upright, which a ring's stretch never touches.
fn upright_scale(f: &Piece) -> f64 {
    let m = &f.map;
    match upright(f.n) {
        Some((_, d)) if is_wall(f) && dot(unit(m.u), d).abs() > dot(unit(m.v), d).abs() => m.scale[0].abs(),
        _ => m.scale[1].abs(),
    }
}

/// One scale for each group: a lead's own, else that of its largest face whose picture is not stretched and
/// not fitted to the face, one turned by hand first, else the scale the group usually has on the map (`habit`),
/// else a tile of `TILE` units. Taken up the face: along it a ring's stretch may lie.
fn group_scales(faces: &[Piece], areas: &[f64], habit: &dyn Fn(&str) -> Option<f64>) -> HashMap<String, [f64; 2]> {
    // per group: the lead's scale, else the even scale most of the picked area already shows (fitted faces
    // have no say), else the map's usual one
    let mut lead: HashMap<String, [f64; 2]> = HashMap::new();
    let mut shown: HashMap<String, Vec<([f64; 2], f64)>> = HashMap::new();
    let mut tex: HashMap<String, (u32, u32)> = HashMap::new();
    for (f, a) in faces.iter().zip(areas) {
        let g = f.group.to_ascii_lowercase();
        tex.entry(g.clone()).or_insert(f.tex);
        if f.lead {
            // a lead stretched a little to close a ring gives its size up the face, where no ring stretches
            let s = if even(f.map.scale) { [upright_scale(f); 2] } else { [f.map.scale[0].abs(), f.map.scale[1].abs()] };
            lead.entry(g).or_insert(s);
        } else if even(f.map.scale) && !fitted(f) {
            let s = [upright_scale(f); 2];
            let a = a + if turned_by_hand(&f.map) { 1e12 } else { 0.0 };
            let v = shown.entry(g).or_default();
            match v.iter_mut().find(|(x, _)| (x[0] - s[0]).abs() < 1e-6) {
                Some(e) => e.1 += a,
                None => v.push((s, a)),
            }
        }
    }
    tex.into_iter()
        .map(|(g, t)| {
            let s = lead.get(&g).copied().or_else(|| shown.get(&g).and_then(|v| v.iter().max_by(|x, y| x.1.total_cmp(&y.1).then(y.0[0].total_cmp(&x.0[0]))).map(|e| e.0))).unwrap_or_else(|| {
                let s = habit(&g).filter(|s| s.is_finite() && *s > 1e-4).unwrap_or_else(|| TILE / t.0.max(t.1).max(1) as f64);
                [s, s]
            });
            (g, s)
        })
        .collect()
}

/// The look a face starts its patch with when nobody just laid it: on a wall or a slope the picture stands
/// upright, or stays as it is when it already does or was turned by hand a whole number of quarters; on a
/// floor or an edge strip it runs along `grain` (its group's longest level edge), or stays as it is when it
/// lies along or across that already.
fn canonical(f: &Piece, m: &Mapping, up: bool, grain: V3) -> Mapping {
    if up {
        let t = tilt(m, f.n);
        let quarter = (t / 90.0 - (t / 90.0).round()).abs() * 90.0 < 1.0;
        if t < 1.0 || (turned_by_hand(m) && quarter) {
            return m.clone();
        }
        return stood_up(m, f.n, None);
    }
    let n = unit(f.n);
    let e = sub(grain, mul(n, dot(grain, n)));
    let e = if len(e) > 1e-3 { unit(e) } else { long_edge(&f.poly) };
    if square_to(m.u, e) {
        return m.clone();
    }
    let u0 = geom::face_axes(n).0;
    let u = if dot(e, u0) < -1e-9 { mul(e, -1.0) } else { e };
    let flip = dot(cross(m.u, m.v), n) > 0.0;
    // u × v = −n, as an unturned picture lies
    let v = cross(u, n);
    Mapping { u: if flip { mul(u, -1.0) } else { u }, v, ..m.clone() }
}

#[cfg(test)]
pub fn wrap(faces: &[Piece]) -> Vec<Mapping> {
    wrap_with(faces, &|_| None)
}

#[cfg(test)]
pub fn wrap_with(faces: &[Piece], habit: &dyn Fn(&str) -> Option<f64>) -> Vec<Mapping> {
    wrap_seams(faces, habit).0
}

#[cfg(test)]
/// `sync` with the blocks made from the faces themselves (each face's `block` names its block; a face with
/// none hides nothing), and how many seams were left.
pub fn wrap_seams(faces: &[Piece], habit: &dyn Fn(&str) -> Option<f64>) -> (Vec<Mapping>, usize) {
    let (own, solids) = own_solids(faces);
    let (maps, seams) = sync(&own, &solids, habit);
    (maps, seams.len())
}

#[cfg(test)]
/// The faces with their blocks numbered from 0, and those blocks made from the faces' planes.
fn own_solids(faces: &[Piece]) -> (Vec<Piece>, Vec<Solid>) {
    let mut ids: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    let mut solids: Vec<Solid> = Vec::new();
    let mut own = faces.to_vec();
    for f in &mut own {
        if f.block == usize::MAX || f.poly.len() < 3 {
            continue;
        }
        let k = *ids.entry(f.block).or_insert_with(|| {
            solids.push(Solid { planes: Vec::new(), lo: [f64::MAX; 3], hi: [f64::MIN; 3] });
            solids.len() - 1
        });
        let n = unit(f.n);
        let s = &mut solids[k];
        s.planes.push((n, dot(n, f.poly[0])));
        let (lo, hi) = bounds(&f.poly);
        for c in 0..3 {
            s.lo[c] = s.lo[c].min(lo[c]);
            s.hi[c] = s.hi[c].max(hi[c]);
        }
        f.block = k;
    }
    (own, solids)
}

/// What the spreading works from: the faces, their links, and what each face is.
struct Lay<'a> {
    faces: &'a [Piece],
    nb: Vec<Vec<Link>>,
    up: Vec<bool>,
    hidden: Vec<bool>,
    /// A wall no wider than a thick wall: the end of one.
    narrow: Vec<bool>,
    centres: Vec<V3>,
    order: Vec<usize>,
    /// Each face's place in `order`.
    rank: Vec<usize>,
    /// The direction the picture runs on the level faces of each group: its largest level face's longest edge.
    grain: HashMap<String, V3>,
    /// The middle of each group's work, weighed by area: a wall facing away from it is on the outer side.
    mid: HashMap<String, V3>,
    solids: &'a [Solid],
    near: &'a [Vec<usize>],
    /// The wall each top or bottom takes its picture from, when it has a choice (`top_sides`).
    side: Vec<Option<usize>>,
}

impl Lay<'_> {
    /// Whether the wall `i` faces away from the middle of its work.
    fn outer(&self, i: usize) -> bool {
        let f = &self.faces[i];
        let m = self.mid.get(&f.group.to_ascii_lowercase()).copied().unwrap_or(self.centres[i]);
        dot(unit(f.n), sub(self.centres[i], m)) > 0.5
    }

    /// Whether face `to` shows a strip at least a unit wide along the line of `l`: a face in a crack or tucked
    /// into the next block may still show along one open edge, and there it should go on from its neighbour.
    fn open_at(&self, to: usize, l: &Link) -> bool {
        let (Some(e), f) = (l.e, &self.faces[to]) else { return false };
        let n = unit(f.n);
        let mid = add(l.p0, mul(e, l.len / 2.0));
        let w = unit(cross(e, n));
        let w = if dot(sub(self.centres[to], mid), w) < 0.0 { mul(w, -1.0) } else { w };
        let q = add(add(mid, w), mul(n, 0.05));
        !self.near[to].iter().any(|&k| k != f.block && self.solids[k].holds(q))
    }
}

/// For each top or bottom over walls laid already, the wall it takes its picture from. A top runs along one of
/// its walls only, so every top of a run of tops cut to meet on a slant takes the wall on one side: the side
/// where more of the cuts then meet with their rows (from the corner on, the two parts only by the cut's slant),
/// the outer side when both do as well. A corner hidden behind a post leaves the walls running on round the
/// other side only.
fn top_sides(lay: &Lay, walls: &Walls) -> Vec<Option<usize>> {
    let faces = lay.faces;
    let n = faces.len();
    let away = |w: usize| {
        let m = lay.mid.get(&faces[w].group.to_ascii_lowercase()).copied().unwrap_or(lay.centres[w]);
        dot(unit(faces[w].n), sub(lay.centres[w], m))
    };
    // per top: its link to the outer wall and to the inner one
    let mut pair: Vec<Option<[Link; 2]>> = vec![None; n];
    for t in (0..n).filter(|&t| !is_wall(&faces[t]) && !faces[t].lead) {
        let rims: Vec<&Link> = lay.nb[t].iter().filter(|l| l.kind == RIM && is_wall(&faces[l.to]) && walls.maps[l.to].is_some()).collect();
        // a wall laid by hand first, then the longest on each side: a top never runs along the end of its wall
        let key = |s: f64| move |l: &&Link| (faces[l.to].lead, away(l.to) * s > 0.5, (l.len * 100.0).round() as i64, (away(l.to) * s * 100.0).round() as i64);
        let (Some(o), Some(i)) = (rims.iter().copied().max_by_key(key(1.0)), rims.iter().copied().max_by_key(key(-1.0))) else { continue };
        pair[t] = Some([*o, *i]);
    }
    let fold = |t: usize, l: &Link| walls.maps[l.to].as_ref().map(|m| carry(m, faces[l.to].n, faces[t].n, l));
    let mut uf: Vec<usize> = (0..n).collect();
    let mut cuts: Vec<(usize, usize, Link)> = Vec::new();
    for t in 0..n {
        for l in lay.nb[t].iter().filter(|l| l.kind == MITRE && l.to > t && pair[t].is_some() && pair[l.to].is_some()) {
            cuts.push((t, l.to, *l));
            let (a, b) = (find(&mut uf, t), find(&mut uf, l.to));
            if a != b {
                uf[a.max(b)] = a.min(b);
            }
        }
    }
    let meets = |t: usize, u: usize, l: &Link, s: usize| -> bool {
        let (Some(a), Some(b)) = (pair[t].and_then(|p| fold(t, &p[s])), pair[u].and_then(|p| fold(u, &p[s]))) else { return false };
        let Some(e) = l.e else { return false };
        let tile = [faces[t].tex.0.max(1) as f64, faces[t].tex.1.max(1) as f64];
        let off = |p: V3| {
            let (x, y) = ([dot(p, a.u) / a.scale[0] + a.shift[0], dot(p, a.v) / a.scale[1] + a.shift[1]], [dot(p, b.u) / b.scale[0] + b.shift[0], dot(p, b.v) / b.scale[1] + b.shift[1]]);
            let d = |k: usize| {
                let d = x[k] - y[k];
                (d - (d / tile[k]).round() * tile[k]).abs()
            };
            (d(0), d(1))
        };
        let (d0, d1) = (off(l.p0), off(add(l.p0, mul(e, l.len))));
        d0.1 <= SEAM && d1.1 <= SEAM && d0.0.min(d1.0) <= SEAM
    };
    let mut score: HashMap<usize, [usize; 2]> = HashMap::new();
    for (t, u, l) in &cuts {
        let r = find(&mut uf, *t);
        let e = score.entry(r).or_insert([0, 0]);
        for s in 0..2 {
            e[s] += usize::from(meets(*t, *u, l, s));
        }
    }
    (0..n)
        .map(|t| {
            let p = pair[t]?;
            let s = score.get(&find(&mut uf, t)).map_or(0, |c| usize::from(c[1] > c[0]));
            Some(p[s].to)
        })
        .collect()
}

/// New mappings for `faces`, in order, and the seams left where the picture could not be made to run on.
/// `solids` are the blocks: those of the faces (`Piece::block`), and any others close by, which only hide.
///
/// Every face of a group gets one scale (see `group_scales`) and axes in its plane. The walls whose up shows
/// are laid together (`lay_walls`): one picture over each wall plane, rows at one height, the picture
/// running on round every corner where two walls meet in sight, rings of walls closed by stretching the
/// picture along them a little or else left with a seam where it shows least. Every other face then takes the
/// picture from a laid neighbour, as a strip of paper folded over: tops and bottoms from their walls over the
/// longest edge, faces in one plane at once, then other edges, longest first, then faces far off looking the
/// same way, hidden faces last. What no wall reaches starts from a first face of its own: a lead, else the
/// largest, uppermost. Level ones of a group, apart, share one picture as if cut from one sheet.
///
/// A group led by a face that is not such a wall, or with a picture turned by hand off the quarters, is laid
/// face by face from one first face as before; a ring of its walls that misses a whole number of tiles by at
/// most `LOOP_FIT` has the picture stretched along it to close.
pub fn sync(faces: &[Piece], solids: &[Solid], habit: &dyn Fn(&str) -> Option<f64>) -> (Vec<Mapping>, Vec<Seam>) {
    // a face just fitted to its own size (a material marked so, put on while syncing) leads nothing: its
    // drawn-out scale would go to every block
    let led: Vec<Piece> = faces.iter().map(|f| Piece { lead: f.lead && !fitted(f), ..f.clone() }).collect();
    let faces = &led[..];
    let areas: Vec<f64> = faces.iter().map(|f| area(&f.poly)).collect();
    let scales = group_scales(faces, &areas, habit);
    let scale_of = |f: &Piece| scales.get(&f.group.to_ascii_lowercase()).copied().unwrap_or([0.25; 2]);
    let start: Vec<Mapping> = faces
        .iter()
        .map(|f| {
            let s = scale_of(f);
            Mapping { scale: [s[0].copysign(f.map.scale[0]), s[1].copysign(f.map.scale[1])], ..f.map.clone() }
        })
        .collect();
    let up: Vec<bool> = faces.iter().map(has_up).collect();
    let boxes: Vec<(V3, V3)> = faces.iter().map(|f| bounds(&f.poly)).collect();
    let near: Vec<Vec<usize>> = boxes.iter().map(|(lo, hi)| (0..solids.len()).filter(|&k| solids[k].near(*lo, *hi, CRACK + 1.0)).collect()).collect();
    let seen = sight(faces, solids, &near);
    let hidden: Vec<bool> = seen.iter().map(|s| *s < SHOWN).collect();
    let centres: Vec<V3> = faces.iter().map(|f| centre(&f.poly)).collect();
    // areas to a tenth of a square unit and places to a hundredth of a unit: equal faces of a turned block tie
    let size: Vec<i64> = areas.iter().map(|a| (a * 10.0).round() as i64).collect();
    let at: Vec<[i64; 3]> = centres.iter().map(|c| c.map(|x| (x * 100.0).round() as i64)).collect();
    let hand: Vec<bool> = faces.iter().map(|f| turned_by_hand(&f.map)).collect();
    let lead: Vec<bool> = faces.iter().map(|f| f.lead).collect();
    let mut order: Vec<usize> = (0..faces.len()).collect();
    order.sort_by(|&a, &b| {
        lead[b]
            .cmp(&lead[a])
            .then(hidden[a].cmp(&hidden[b]))
            .then(up[b].cmp(&up[a]))
            .then(hand[b].cmp(&hand[a]))
            .then(size[b].cmp(&size[a]))
            .then(unit(faces[b].n)[2].total_cmp(&unit(faces[a].n)[2]))
            .then(at[a].cmp(&at[b]))
            .then(a.cmp(&b))
    });
    let mut rank = vec![0; faces.len()];
    for (k, &i) in order.iter().enumerate() {
        rank[i] = k;
    }
    let mut grain: HashMap<String, V3> = HashMap::new();
    for &i in &order {
        if !up[i] && unit(faces[i].n)[2].abs() >= LEVEL && faces[i].poly.len() >= 3 {
            grain.entry(faces[i].group.to_ascii_lowercase()).or_insert_with(|| long_edge(&faces[i].poly));
        }
    }
    let narrow: Vec<bool> = faces.iter().map(|f| is_wall(f) && extent(&f.poly, unit(cross(unit(f.n), [0.0, 0.0, 1.0]))) <= CORNER_GAP).collect();
    let mut nb = links(faces, &up, &boxes);
    // a corner whose line runs where one of the faces is covered by another block is no corner: it lies
    // inside the joint, and a picture taken through it comes out shifted by the joint's width
    for i in 0..faces.len() {
        let gone: Vec<usize> = nb[i].iter().filter(|l| l.e.is_some() && (buried_at(faces, &boxes, i, l) || buried_at(faces, &boxes, l.to, l))).map(|l| l.to).collect();
        nb[i].retain(|l| !(l.e.is_some() && gone.contains(&l.to)));
    }
    let walls = lay_walls(faces, solids, &near, &seen, &areas, &scales, &boxes);
    let mut sums: HashMap<String, (V3, f64)> = HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        let e = sums.entry(f.group.to_ascii_lowercase()).or_insert(([0.0; 3], 0.0));
        *e = (add(e.0, mul(centres[i], areas[i])), e.1 + areas[i]);
    }
    let mid = sums.into_iter().filter(|(_, (_, a))| *a > 1e-9).map(|(g, (s, a))| (g, mul(s, 1.0 / a))).collect();
    let mut lay = Lay { faces, nb, up, hidden, narrow, centres, order, rank, grain, mid, solids, near: &near, side: Vec::new() };
    lay.side = top_sides(&lay, &walls);
    let mut out = spread(&lay, &start, &walls);
    let old = |g: &str| walls.old.contains(&g.to_ascii_lowercase());
    let found = rings(&lay, &out);
    // in a group laid face by face, the largest ring, when it misses a whole number of tiles by a little: the
    // picture stretched along its walls to close it; a group led by hand keeps the lead's scale
    let mut largest: HashMap<String, &Ring> = HashMap::new();
    for r in found.iter().filter(|r| r.shows && old(&r.group)) {
        let e = largest.entry(r.group.to_ascii_lowercase()).or_insert(r);
        if r.d.abs() > e.d.abs() {
            *e = r;
        }
    }
    let mut stretch: HashMap<String, f64> = HashMap::new();
    for (g, r) in largest {
        let k = (r.d / r.tile).round();
        let f = if k != 0.0 { r.d / (k * r.tile) } else { 0.0 };
        if (f - 1.0).abs() <= LOOP_FIT && !faces.iter().any(|x| x.lead && x.group.eq_ignore_ascii_case(&g)) {
            stretch.insert(g, f);
        }
    }
    let mut ring_seams = found;
    if !stretch.is_empty() {
        let start: Vec<Mapping> = start
            .iter()
            .zip(faces)
            .enumerate()
            .map(|(i, (m, f))| {
                let mut m = m.clone();
                if let Some(k) = stretch.get(&f.group.to_ascii_lowercase()).filter(|_| lay.up[i] && is_wall(f)) {
                    // to the digits a side keeps, so that a second press finds the ring closed as written
                    m.scale[0] = (m.scale[0] * k * 1e6).round() / 1e6;
                }
                m
            })
            .collect();
        out = spread(&lay, &start, &walls);
        ring_seams = rings(&lay, &out);
    }
    let mut seams = walls.seams.clone();
    seams.extend(ring_seams.into_iter().filter(|r| r.shows && old(&r.group)).map(|r| Seam { a: r.a, b: r.b, texels: r.miss }));
    // the turn number stays only on a lead and on the face whose turn by hand set the picture's: on every
    // other face the picture is the laying itself, and a number there would read as a hand's turn next time
    let (laid, first) = out;
    let maps = laid
        .into_iter()
        .zip(faces)
        .enumerate()
        .map(|(i, (m, f))| {
            let mut m = m.unwrap_or_else(|| f.map.clone());
            // a slope brought round from below arrives upside down: stood up, it loses that one fold
            if !is_wall(f) && unit(f.n)[2].abs() < LEVEL && !f.lead && !hand[i] && tilt(&m, f.n) > 90.0 {
                let c = lay.centres[i];
                m.shift = [m.shift[0] + 2.0 * dot(c, m.u) / m.scale[0], m.shift[1] + 2.0 * dot(c, m.v) / m.scale[1]];
                (m.u, m.v) = (mul(m.u, -1.0), mul(m.v, -1.0));
            }
            m.rot = if f.lead || walls.keep_rot[i] || (first[i] && hand[i]) { f.map.rot } else { 0.0 };
            m
        })
        .collect();
    (maps, seams)
}

/// What laying the walls hands on to the rest.
struct Walls {
    maps: Vec<Option<Mapping>>,
    seams: Vec<Seam>,
    /// Groups laid face by face instead: led by a face that is not a wall laid here, or with a picture turned
    /// by hand off the quarters.
    old: HashSet<String>,
    /// The turn of the picture on the walls of each group laid here, degrees off upright.
    want: HashMap<String, f64>,
    /// The face turned by hand whose turn the walls of its group took: it keeps its turn number.
    keep_rot: Vec<bool>,
}

/// One wall plane: the walls of one group showing in one plane, laid as one.
struct Sheet {
    faces: Vec<usize>,
    /// The largest face: the plane's normal is its, and its look is the plane's look before.
    top: usize,
    n: V3,
    area: f64,
    width: f64,
    cent: V3,
}

/// Two wall planes meeting: on the line both hold, at `p`, between `ends`; `w` says how much a seam there
/// would show.
struct Join {
    a: usize,
    b: usize,
    p: V3,
    ends: [V3; 2],
    w: f64,
}

/// A face's place and facing, to hundredths of a unit and ten thousandths: equal walls are told apart by
/// where they stand, never by the order they came in.
fn fkey(f: &Piece) -> [i64; 6] {
    let (c, n) = (centre(&f.poly), unit(f.n));
    [(c[0] * 100.0).round() as i64, (c[1] * 100.0).round() as i64, (c[2] * 100.0).round() as i64, (n[0] * 1e4).round() as i64, (n[1] * 1e4).round() as i64, (n[2] * 1e4).round() as i64]
}

fn find(p: &mut [usize], x: usize) -> usize {
    let mut x = x;
    while p[x] != x {
        p[x] = p[p[x]];
        x = p[x];
    }
    x
}

/// The texture axes of a wall facing `n` with the picture upright, turned `q` quarters and mirrored or not.
fn wall_axes(n: V3, q: i32, mirror: bool) -> (V3, V3) {
    let (h, d) = upright(n).unwrap_or_else(|| geom::lay_axes(unit(n)));
    let (u, v) = match q.rem_euclid(4) {
        0 => (h, d),
        1 => (mul(d, -1.0), h),
        2 => (mul(h, -1.0), mul(d, -1.0)),
        _ => (d, mul(h, -1.0)),
    };
    (if mirror { mul(u, -1.0) } else { u }, v)
}

/// Of a picture turned `q` quarters, the axis along the wall and the one up it.
fn runs<T>(u: T, v: T, q: i32) -> (T, T) {
    if q.rem_euclid(2) == 0 { (u, v) } else { (v, u) }
}

/// A mapping's (axis, scale, shift) along the wall and up it for a picture turned `q` quarters, each scale's
/// sign moved into its axis.
fn split(m: &Mapping, q: i32) -> ((V3, f64, f64), (V3, f64, f64)) {
    let u = (mul(m.u, m.scale[0].signum()), m.scale[0].abs(), m.shift[0]);
    let v = (mul(m.v, m.scale[1].signum()), m.scale[1].abs(), m.shift[1]);
    runs(u, v, q)
}

/// The least stretch, weighed by each plane's size `w`, that closes every ring of `rows`: each ring is
/// (how much each plane's stretch moves the picture where the ring closes, in texels; how far it must move).
/// None when the rings ask for what cannot be had at once.
fn least_stretch(rows: &[(Vec<f64>, f64)], w: &[f64]) -> Option<Vec<f64>> {
    let m = rows.len();
    let n = w.len();
    let mut a = vec![vec![0.0; m + 1]; m];
    for i in 0..m {
        for j in 0..m {
            a[i][j] = (0..n).map(|x| rows[i].0[x] * rows[j].0[x] / w[x]).sum();
        }
        a[i][m] = rows[i].1;
    }
    let big = (0..m).map(|i| a[i][i]).fold(0.0, f64::max).max(1e-12);
    for (i, r) in a.iter_mut().enumerate() {
        r[i] += big * 1e-10;
    }
    for c in 0..m {
        let p = (c..m).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs()))?;
        if a[p][c].abs() < big * 1e-14 {
            return None;
        }
        a.swap(c, p);
        for r in 0..m {
            if r != c {
                let k = a[r][c] / a[c][c];
                if k != 0.0 {
                    for x in c..=m {
                        a[r][x] -= k * a[c][x];
                    }
                }
            }
        }
    }
    let y: Vec<f64> = (0..m).map(|i| a[i][m] / a[i][i]).collect();
    let eps: Vec<f64> = (0..n).map(|x| (0..m).map(|i| rows[i].0[x] * y[i]).sum::<f64>() / w[x]).collect();
    let closes = rows.iter().all(|(c, r)| ((0..n).map(|x| c[x] * eps[x]).sum::<f64>() - r).abs() < 0.05);
    closes.then_some(eps)
}

/// The walls whose up shows, laid together, group by group. Coplanar walls make one wall plane with one
/// picture, whether their blocks touch or not. Wherever two planes meet in sight (`meet`) the picture is to
/// run on: along a wall the picture's position is (p·g)·β + σ, g the plane's axis along it, β its texels per
/// unit, σ its shift; every g runs the same way round any corner, so each meeting at p asks
/// (p·gⱼ)βⱼ + σⱼ = (p·gᵢ)βᵢ + σᵢ, give or take whole tiles. The meetings that would show a seam most form a
/// tree laid exactly; every other meeting closes a ring of walls, where the σ fall away and only the β are
/// left to close it: the rings are closed, most visible first, by the least stretch of each plane (weighed by
/// its size), as long as none stretches past `STRETCH`. A ring that cannot be closed keeps its seam where it
/// closes, which is where it shows least. Rows run at one height on all upright walls (a sloping wall's from
/// where it meets the wall it took the picture from).
///
/// The picture is upright unless the group's lead, or else its largest face turned by hand, stands it a
/// whole number of quarters off, or mirrors it. Patches of walls apart from each other (blocks standing alone)
/// are placed as if cut from one wall running through the world's origin: one face of each, the one facing
/// most like the main patch's first, takes the same shift. The first face of the main patch keeps its shift
/// and rows when its axes already lie so, and a lead its whole look.
#[allow(clippy::too_many_arguments)]
fn lay_walls(faces: &[Piece], solids: &[Solid], near: &[Vec<usize>], seen: &[f64], areas: &[f64], scales: &HashMap<String, [f64; 2]>, boxes: &[(V3, V3)]) -> Walls {
    let mut out = Walls { maps: vec![None; faces.len()], seams: Vec::new(), old: HashSet::new(), want: HashMap::new(), keep_rot: vec![false; faces.len()] };
    let keys: Vec<[i64; 6]> = faces.iter().map(fkey).collect();
    let mut groups: std::collections::BTreeMap<String, Vec<usize>> = std::collections::BTreeMap::new();
    for (i, f) in faces.iter().enumerate() {
        groups.entry(f.group.to_ascii_lowercase()).or_default().push(i);
    }
    let biggest = |set: &mut dyn Iterator<Item = usize>| set.max_by(|&a, &b| areas[a].total_cmp(&areas[b]).then(keys[b].cmp(&keys[a])));
    for (g, all) in groups {
        // every wall that shows stands upright, however low: a picture turned on one, come over a ledge or a
        // top, is what a person sees first
        let mut walls: Vec<usize> = all.iter().copied().filter(|&i| is_wall(&faces[i]) && seen[i] >= SHOWN && faces[i].poly.len() >= 3).collect();
        walls.sort_by_key(|&i| keys[i]);
        let mut leads: Vec<usize> = all.iter().copied().filter(|&i| faces[i].lead).collect();
        leads.sort_by_key(|&i| keys[i]);
        // a lead that is not such a wall keeps its look and hands it on to the faces round it, not to the walls
        for &l in leads.iter().filter(|i| !walls.contains(i)) {
            out.maps[l] = Some(faces[l].map.clone());
        }
        leads.retain(|i| walls.contains(i));
        if walls.is_empty() {
            continue;
        }
        let hand = biggest(&mut walls.iter().copied().filter(|&i| turned_by_hand(&faces[i].map)));
        let reference = leads.first().copied().or(hand);
        let (q, mirror) = match reference {
            Some(r) => {
                let n = unit(faces[r].n);
                let ((u, ..), (v, ..)) = split(&faces[r].map, 0);
                let want = turn_off_up(&Mapping { u, v, ..faces[r].map.clone() }, n) / 90.0;
                if (want - want.round()).abs() * 90.0 > 1.0 {
                    out.old.insert(g);
                    continue;
                }
                ((want.round() as i32).rem_euclid(4), dot(cross(u, v), n) > 0.0)
            }
            None => (0, false),
        };
        if let Some(r) = hand.filter(|_| leads.is_empty()) {
            out.keep_rot[r] = true;
        }
        out.want.insert(g.clone(), [0.0, 90.0, 180.0, -90.0][q as usize]);
        let s = scales.get(&g).copied().unwrap_or([0.25; 2]);
        let tex = faces[biggest(&mut walls.iter().copied()).unwrap_or(walls[0])].tex;
        let (s_h, s_v) = runs(s[0], s[1], q);
        let tile = runs(tex.0, tex.1, q).0.max(1) as f64;
        let (b0, bv) = (1.0 / s_h, 1.0 / s_v);
        let axes = |n: V3| {
            let (u, v) = wall_axes(n, q, mirror);
            runs(u, v, q)
        };

        // wall planes: walls in one plane that touch. Blocks standing apart in a line keep a plane each, so the
        // picture never runs round a ring through the air between them; they are still placed as one wall
        let mut plane: Vec<usize> = (0..walls.len()).collect();
        for x in 0..walls.len() {
            for y in x + 1..walls.len() {
                let (a, b) = (&faces[walls[x]], &faces[walls[y]]);
                if dot(unit(a.n), unit(b.n)) > FLAT && plane_off(a, b) <= PLANE_TOL {
                    let (rx, ry) = (find(&mut plane, x), find(&mut plane, y));
                    if rx != ry {
                        plane[rx.max(ry)] = rx.min(ry);
                    }
                }
            }
        }
        let mut uf: Vec<usize> = (0..walls.len()).collect();
        for x in 0..walls.len() {
            for y in x + 1..walls.len() {
                let (a, b) = (&faces[walls[x]], &faces[walls[y]]);
                if find(&mut plane, x) == find(&mut plane, y) && box_gap(&boxes[walls[x]], &boxes[walls[y]]) <= JOIN_GAP && gap2(&flat2(&a.poly, a.n), &flat2(&b.poly, a.n)) <= JOIN_GAP {
                    let (rx, ry) = (find(&mut uf, x), find(&mut uf, y));
                    if rx != ry {
                        uf[rx.max(ry)] = rx.min(ry);
                    }
                }
            }
        }
        let mut by: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
        for x in 0..walls.len() {
            let r = find(&mut uf, x);
            by.entry(r).or_default().push(walls[x]);
        }
        let mut sheet_of = vec![usize::MAX; faces.len()];
        let sheets: Vec<Sheet> = by
            .into_values()
            .enumerate()
            .map(|(k, fs)| {
                let top = biggest(&mut fs.iter().copied()).unwrap_or(fs[0]);
                let n = unit(faces[top].n);
                let wsum: f64 = fs.iter().map(|&i| areas[i] * seen[i]).sum();
                let cent = if wsum > 1e-9 { mul(fs.iter().fold([0.0; 3], |s, &i| add(s, mul(centre(&faces[i].poly), areas[i] * seen[i]))), 1.0 / wsum) } else { centre(&faces[top].poly) };
                let h = upright(n).map_or([1.0, 0.0, 0.0], |x| x.0);
                let (lo, hi) = fs.iter().flat_map(|&i| faces[i].poly.iter()).map(|p| dot(*p, h)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
                for &i in &fs {
                    sheet_of[i] = k;
                }
                Sheet { faces: fs, top, n, area: wsum, width: hi - lo, cent }
            })
            .collect();
        let ns = sheets.len();
        let ax: Vec<(V3, V3)> = sheets.iter().map(|s| axes(s.n)).collect();

        // where they meet, most visible first
        let mut joins: Vec<Join> = Vec::new();
        let mut kinds: Vec<f64> = Vec::new();
        for x in 0..walls.len() {
            for y in x + 1..walls.len() {
                let (i, j) = (walls[x], walls[y]);
                let (si, sj) = (sheet_of[i], sheet_of[j]);
                if si == sj || box_gap(&boxes[i], &boxes[j]) > JOIN_GAP + 1.0 {
                    continue;
                }
                for (p, ends, l, kind) in meet(&faces[i], &faces[j], solids, &near[i], &near[j]) {
                    joins.push(Join { a: si, b: sj, p, ends, w: l });
                    kinds.push(kind);
                }
            }
        }
        // the end of a wall: narrow, and the planes either side of it face away from each other. A narrow
        // chamfer between two faces of a column is no end: a seam there shows as much as on any corner
        let mut turns: Vec<Vec<V3>> = vec![Vec::new(); sheets.len()];
        for j in &joins {
            turns[j.a].push(sheets[j.b].n);
            turns[j.b].push(sheets[j.a].n);
        }
        let end: Vec<bool> = (0..sheets.len()).map(|c| sheets[c].width <= NARROW && turns[c].iter().any(|x| turns[c].iter().any(|y| dot(*x, *y) < -0.9))).collect();
        for (j, kind) in joins.iter_mut().zip(kinds) {
            j.w *= if end[j.a] || end[j.b] { END_ON } else { kind };
        }
        // of joints alike, a ring keeps whole the edges of the face the person laid
        let led: HashSet<usize> = leads.iter().map(|&l| sheet_of[l]).collect();
        let jkey = |j: &Join| (-(j.w * 10.0).round() as i64, !(led.contains(&j.a) || led.contains(&j.b)), j.p.map(|c| c.round() as i64), j.a, j.b);
        joins.sort_by_key(jkey);
        let mut uf: Vec<usize> = (0..ns).collect();
        let mut chords: Vec<usize> = Vec::new();
        let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); ns];
        for (k, j) in joins.iter().enumerate() {
            let (ra, rb) = (find(&mut uf, j.a), find(&mut uf, j.b));
            if ra == rb {
                chords.push(k);
            } else {
                uf[ra.max(rb)] = ra.min(rb);
                adj[j.a].push((j.b, k));
                adj[j.b].push((j.a, k));
            }
        }
        let comp: Vec<usize> = (0..ns).map(|x| find(&mut uf, x)).collect();
        let mut comps: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
        for x in 0..ns {
            comps.entry(comp[x]).or_default().push(x);
        }

        // the lead's plane takes the lead's look; it is not stretched
        let mut fixed: Vec<Option<usize>> = vec![None; ns];
        for &l in leads.iter().rev() {
            fixed[sheet_of[l]] = Some(l);
        }
        let lead_look = |c: usize, l: usize| {
            let ((gl, sl, hl), (kl, svl, vl)) = split(&faces[l].map, q);
            let (gc, kc) = ax[c];
            let cl = centre(&faces[l].poly);
            (sl, hl - dot(cl, sub(gc, gl)) / sl, vl - dot(cl, sub(kc, kl)) / svl)
        };
        let area_of = |m: &[usize]| m.iter().map(|&c| sheets[c].area).sum::<f64>();
        let main = match leads.first() {
            Some(&l) => comp[sheet_of[l]],
            None => *comps.iter().max_by(|a, b| area_of(a.1).total_cmp(&area_of(b.1)).then(b.0.cmp(a.0))).map(|x| x.0).unwrap_or(&0),
        };
        let pick = |m: &[usize], score: &dyn Fn(usize) -> (i64, i64)| m.iter().copied().max_by(|&a, &b| score(a).cmp(&score(b)).then(b.cmp(&a))).unwrap_or(m[0]);
        let main_root = match leads.first() {
            Some(&l) => sheet_of[l],
            None => pick(&comps[&main], &|c| (0, (sheets[c].area * 10.0).round() as i64)),
        };
        let n_main = sheets[main_root].n;
        let kw = |k: V3| [0.0, 0.0, if k[2] < 0.0 { -1.0 } else { 1.0 }];

        let mut eps = vec![0.0; ns];
        let mut scale = vec![s_h; ns];
        let mut sigma = vec![0.0; ns];
        let mut tau = vec![0.0; ns];
        // shift along and rows of the walls as a whole: from the lead, else from the main patch's first face
        // when it already lies so, else from the world's origin
        let (mut delta, mut rows) = (0.0, 0.0);
        let mut order: Vec<usize> = comps.keys().copied().collect();
        order.sort_by_key(|&c| c != main);
        let mut placed: Vec<usize> = Vec::new();
        for cr in order {
            let members = &comps[&cr];
            // a patch standing apart in the plane of one placed already goes on from that one's picture
            let beside = |c: usize| placed.iter().copied().filter(|&d| dot(sheets[c].n, sheets[d].n) > FLAT && dot(sheets[d].n, sub(sheets[c].cent, sheets[d].cent)).abs() <= PLANE_TOL).max_by(|&a, &b| sheets[a].area.total_cmp(&sheets[b].area).then(b.cmp(&a)));
            let mut anchor = None;
            let root = if cr == main {
                main_root
            } else {
                match members.iter().find(|&&c| fixed[c].is_some()) {
                    Some(&c) => c,
                    None => match members.iter().copied().filter(|&c| beside(c).is_some()).max_by(|&a, &b| sheets[a].area.total_cmp(&sheets[b].area).then(b.cmp(&a))) {
                        Some(c) => {
                            anchor = beside(c);
                            c
                        }
                        None => pick(members, &|c| ((dot(sheets[c].n, n_main) * 100.0).round() as i64, (sheets[c].area * 10.0).round() as i64)),
                    },
                }
            };
            placed.extend(members.iter().copied());
            let m = members.len();
            let local: HashMap<usize, usize> = members.iter().enumerate().map(|(x, &c)| (c, x)).collect();
            // each plane's shift as a constant and a sum over the planes' stretches, carried from the root
            let mut con = vec![0.0; m];
            let mut lin = vec![vec![0.0; m]; m];
            let mut tree: Vec<(usize, usize, usize)> = Vec::new();
            let mut done = vec![false; m];
            done[local[&root]] = true;
            let mut queue = std::collections::VecDeque::from([root]);
            while let Some(i) = queue.pop_front() {
                for &(j, k) in &adj[i] {
                    let (li, lj) = (local[&i], local[&j]);
                    if done[lj] {
                        continue;
                    }
                    done[lj] = true;
                    let p = joins[k].p;
                    let (ai, aj) = (dot(p, ax[i].0), dot(p, ax[j].0));
                    con[lj] = con[li] + b0 * (ai - aj);
                    lin[lj] = lin[li].clone();
                    lin[lj][li] += b0 * ai;
                    lin[lj][lj] -= b0 * aj;
                    tree.push((i, j, k));
                    queue.push_back(j);
                }
            }
            let w: Vec<f64> = {
                let mean = (area_of(members) / m as f64).max(1e-9);
                members.iter().map(|&c| (sheets[c].area / mean).max(1e-3)).collect()
            };
            for &c in members {
                if let Some(l) = fixed[c] {
                    eps[c] = 1.0 / (b0 * lead_look(c, l).0) - 1.0;
                }
            }
            let mut rows_c: Vec<(Vec<f64>, f64)> = Vec::new();
            let mut stretch = vec![0.0; m];
            for &k in &chords {
                let (i, j, p) = (joins[k].a, joins[k].b, joins[k].p);
                if comp[i] != cr {
                    continue;
                }
                let (li, lj) = (local[&i], local[&j]);
                let (ai, aj) = (dot(p, ax[i].0), dot(p, ax[j].0));
                let mut coef: Vec<f64> = (0..m).map(|x| lin[lj][x] - lin[li][x]).collect();
                coef[lj] += b0 * aj;
                coef[li] -= b0 * ai;
                let mut r0 = con[lj] - con[li] + b0 * (aj - ai);
                for x in 0..m {
                    if fixed[members[x]].is_some() {
                        r0 += coef[x] * eps[members[x]];
                        coef[x] = 0.0;
                    }
                }
                let r = (r0 / tile).round() * tile - r0;
                if coef.iter().all(|c| c.abs() < 1e-9) || rows_c.len() >= MAX_RINGS {
                    continue;
                }
                // alone, the least stretch closing this ring: past the limit, more rings only ask more
                let nn: f64 = (0..m).map(|x| coef[x] * coef[x] / w[x]).sum();
                if (0..m).any(|x| (r / nn * coef[x] / w[x]).abs() > STRETCH) {
                    continue;
                }
                rows_c.push((coef, r));
                match least_stretch(&rows_c, &w) {
                    Some(e) if e.iter().all(|x| x.abs() <= STRETCH) => stretch = e,
                    _ => {
                        rows_c.pop();
                    }
                }
            }
            for (x, &c) in members.iter().enumerate() {
                scale[c] = match fixed[c] {
                    Some(l) => lead_look(c, l).0,
                    // to the digits a side keeps, so that a second press finds the ring closed as written
                    None => (1e6 / (b0 * (1.0 + stretch[x]))).round() / 1e6,
                };
            }
            let beta = |c: usize| 1.0 / scale[c];
            // the root's shifts, then each plane's from the one it took the picture from
            let rt = sheets[root].top;
            if let Some(l) = fixed[root] {
                let (_, sg, tg) = lead_look(root, l);
                sigma[root] = sg;
                tau[root] = tg;
                if cr == main {
                    delta = sg;
                    rows = tg - bv * dot(sheets[root].cent, sub(kw(ax[root].1), ax[root].1));
                }
            } else {
                if cr == main {
                    let ((gt, _, ht), (kt, _, vt)) = split(&faces[rt].map, q);
                    let (gf, kf) = axes(faces[rt].n);
                    let cl = centre(&faces[rt].poly);
                    if dot(unit(gt), gf) > 0.9999 {
                        delta = ht - beta(root) * dot(cl, sub(ax[root].0, gf));
                    }
                    if dot(unit(kt), kf) > 0.9999 {
                        rows = vt - bv * dot(cl, sub(ax[root].1, kf)) - bv * dot(sheets[root].cent, sub(kw(ax[root].1), ax[root].1));
                    }
                }
                sigma[root] = match anchor {
                    Some(d) => {
                        let c = sheets[root].cent;
                        sigma[d] + beta(d) * dot(c, ax[d].0) - beta(root) * dot(c, ax[root].0)
                    }
                    None => delta,
                };
                tau[root] = rows + bv * dot(sheets[root].cent, sub(kw(ax[root].1), ax[root].1));
            }
            for &(i, j, k) in &tree {
                let p = joins[k].p;
                sigma[j] = sigma[i] + beta(i) * dot(p, ax[i].0) - beta(j) * dot(p, ax[j].0);
                let kj = ax[j].1;
                tau[j] = if fixed[j].is_some() {
                    lead_look(j, fixed[j].unwrap_or(0)).2
                } else if unit(sheets[j].n)[2].abs() < 1e-3 {
                    rows + bv * dot(sheets[j].cent, sub(kw(kj), kj))
                } else {
                    // a sloping wall's rows go on from the one it took the picture from
                    bv * dot(p, ax[i].1) + tau[i] - bv * dot(p, kj)
                };
                if let Some(l) = fixed[j] {
                    sigma[j] = lead_look(j, l).1;
                }
            }
            for &k in &chords {
                let (i, j, p) = (joins[k].a, joins[k].b, joins[k].p);
                if comp[i] != cr {
                    continue;
                }
                let d = sigma[j] + beta(j) * dot(p, ax[j].0) - sigma[i] - beta(i) * dot(p, ax[i].0);
                let d = d - (d / tile).round() * tile;
                if d.abs() > SEAM {
                    out.seams.push(Seam { a: joins[k].ends[0], b: joins[k].ends[1], texels: d.abs() });
                }
            }
            for &c in members {
                let (gc, kc) = ax[c];
                for &f in &sheets[c].faces {
                    if faces[f].lead {
                        out.maps[f] = Some(faces[f].map.clone());
                        continue;
                    }
                    let (u, v) = wall_axes(faces[f].n, q, mirror);
                    let (gf, kf) = runs(u, v, q);
                    let cf = centre(&faces[f].poly);
                    let along = (sigma[c] + beta(c) * dot(cf, sub(gc, gf)), scale[c]);
                    let rise = (tau[c] + bv * dot(cf, sub(kc, kf)), s_v);
                    let ((su, hu), (sv, hv)) = runs((along.1, along.0), (rise.1, rise.0), q);
                    out.maps[f] = Some(Mapping { u, v, shift: [hu, hv], scale: [su, sv], rot: 0.0 });
                }
            }
        }
    }
    out
}

/// One candidate hand-over: face `to` taking `m` over the line whose middle is `mid`, `gone` units from where
/// its patch started, to stand turned `want` degrees.
#[derive(Clone)]
struct Cand {
    to: usize,
    m: Mapping,
    mid: Option<V3>,
    gone: f64,
    want: f64,
}

/// The picture spread over every patch: from the walls laid already, then from a first face of each patch
/// they do not reach. The mappings, and which faces were first in their patch.
struct Spread<'a> {
    lay: &'a Lay<'a>,
    out: Vec<Option<Mapping>>,
    cands: Vec<Cand>,
    heap: BinaryHeap<Reverse<(u8, i64, i64, i64, usize, usize)>>,
    /// Rows of upright walls start at one height per group and mirror; a lead sets it, never takes it.
    rows: HashMap<(String, bool), f64>,
}

impl Spread<'_> {
    fn row(&mut self, f: &Piece, m: &mut Mapping) {
        if unit(f.n)[2].abs() < 1e-3 && dot(unit(m.v), [0.0, 0.0, -1.0]) > 1.0 - 1e-9 {
            let h = *self.rows.entry((f.group.to_ascii_lowercase(), m.scale[1] > 0.0)).or_insert(m.shift[1]);
            if !f.lead {
                m.shift[1] = h;
            }
        }
    }

    fn push(&mut self, i: usize, m: &Mapping, want: f64, gone: f64) {
        let lay = self.lay;
        let faces = lay.faces;
        for l in &lay.nb[i] {
            if self.out[l.to].is_some() {
                continue;
            }
            let kind = if lay.hidden[l.to] {
                HIDDEN
            } else if l.kind == RIBBON && lay.narrow[l.to] {
                END
            } else {
                l.kind
            };
            let c = carry(m, faces[i].n, faces[l.to].n, l);
            let cost = tilt_cost(&c, faces[l.to].n, lay.up[l.to], want);
            let mid = l.e.map(|e| add(l.p0, mul(e, l.len / 2.0)));
            let via = mid.unwrap_or(lay.centres[l.to]);
            let gone = gone + len(sub(via, lay.centres[i])) + len(sub(lay.centres[l.to], via));
            let (by_way, by_len) = ((gone * 10.0).round() as i64, -(l.len * 100.0).round() as i64);
            // walls go round nearest first, so that a ring closes as far from the first face as it can; a top
            // takes its picture from the wall `top_sides` chose for it (the outer one when it had no say), else
            // over its longest edge; a hidden face over the edge where a strip of it still shows
            const LATER: i64 = 1 << 40;
            let (k1, k2) = match kind {
                _ if kind <= END => (by_way, by_len),
                RIM if !is_wall(&faces[l.to]) && lay.side[l.to].map_or(!lay.outer(i), |w| w != i) => (LATER + by_len, by_way),
                HIDDEN if !lay.open_at(l.to, l) => (LATER + by_len, by_way),
                _ => (by_len, by_way),
            };
            self.heap.push(Reverse((kind, cost, k1, k2, lay.rank[i], self.cands.len())));
            self.cands.push(Cand { to: l.to, m: c, mid, gone, want });
        }
    }

    fn drain(&mut self) {
        let lay = self.lay;
        while let Some(Reverse((.., k))) = self.heap.pop() {
            let c = self.cands[k].clone();
            if self.out[c.to].is_some() {
                continue;
            }
            let f = &lay.faces[c.to];
            let mut m = c.m;
            if f.lead {
                // a second face laid by hand keeps its look and hands it on
                m = f.map.clone();
            } else {
                // only the turn of the walls (a lead's, by hand) goes on: a slope that took its picture over a
                // sloping edge, or one folded down from a floor, stands as the walls do
                if lay.up[c.to] && off_by(&m, f.n, c.want).abs() > 2.0 {
                    m = stood_turned(&m, f.n, c.mid, c.want);
                    self.row(f, &mut m);
                }
            }
            if !lay.hidden[c.to] {
                self.push(c.to, &m, c.want, c.gone);
            }
            self.out[c.to] = Some(m);
        }
    }
}

fn spread(lay: &Lay, start: &[Mapping], walls: &Walls) -> (Vec<Option<Mapping>>, Vec<bool>) {
    let faces = lay.faces;
    let mut s = Spread { lay, out: walls.maps.clone(), cands: Vec::new(), heap: BinaryHeap::new(), rows: HashMap::new() };
    let mut first = vec![false; faces.len()];
    // a top much wider than its block is tall (a slab, a plate, a cap) lies as a floor, with the group's one
    // level picture, rather than coming up over a low edge; a wall's top runs on from its wall
    let mut tall: HashMap<usize, (f64, f64)> = HashMap::new();
    for f in faces.iter().filter(|f| f.block != usize::MAX) {
        for p in &f.poly {
            let e = tall.entry(f.block).or_insert((p[2], p[2]));
            *e = (e.0.min(p[2]), e.1.max(p[2]));
        }
    }
    let plate: Vec<bool> = faces
        .iter()
        .map(|f| {
            let n = unit(f.n);
            let across = extent(&f.poly, cross(n, long_edge(&f.poly)));
            !f.lead && n[2].abs() >= LEVEL && tall.get(&f.block).is_some_and(|(lo, hi)| hi - lo < 0.5 * across)
        })
        .collect();
    // level first faces of a group share one picture: blocks lying apart as if cut from one sheet
    let mut level: Vec<(String, V3, Mapping)> = Vec::new();
    for pass in 0..2 {
        if pass == 1 {
            for &i in &lay.order {
                if let Some(m) = s.out[i].clone().filter(|_| !first[i]) {
                    let mut r = m.clone();
                    s.row(&faces[i], &mut r);
                    let want = walls.want.get(&faces[i].group.to_ascii_lowercase()).copied().unwrap_or(0.0);
                    s.push(i, &m, want, 0.0);
                }
            }
            s.drain();
        }
        for &root in &lay.order {
            if s.out[root].is_some() || (pass == 0 && !plate[root]) {
                continue;
            }
            let f = &faces[root];
            let g = f.group.to_ascii_lowercase();
            let n = unit(f.n);
            let mut m = start[root].clone();
            if stretched(m.u, m.v, f.n) {
                (m.u, m.v) = into_plane(m.u, m.v, f.n);
            }
            if !f.lead {
                let grain = lay.grain.get(&g).copied().unwrap_or_else(|| long_edge(&f.poly));
                m = canonical(f, &m, lay.up[root], grain);
                if !lay.up[root] && n[2].abs() >= LEVEL {
                    match level.iter().find(|(lg, ln, _)| *lg == g && dot(*ln, n) > NEAR_WAY) {
                        Some((_, ln, lm)) => m = carry(lm, *ln, n, &Link { to: root, p0: lay.centres[root], e: None, len: 0.0, kind: FAR }),
                        None => {
                            // its edges are laid already: the picture comes up over the longest one running with the
                            // grain, so it goes on over that edge, and the other tops of the group take it from here
                            let along = |l: &Link| l.len * l.e.map_or(0.0, |e| dot(e, grain).abs());
                            let edge = lay.nb[root].iter().filter(|l| l.kind == RIM && s.out[l.to].is_some()).max_by(|x, y| along(x).total_cmp(&along(y)));
                            if let Some(l) = edge.filter(|l| along(l) > 0.0) {
                                let w = s.out[l.to].as_ref().unwrap();
                                m = carry(w, faces[l.to].n, n, &Link { to: root, p0: l.p0, e: l.e, len: l.len, kind: RIM });
                            }
                            level.push((g.clone(), n, m.clone()));
                        }
                    }
                }
            }
            s.row(f, &mut m);
            first[root] = true;
            // a picture the first face shows turned (a quarter by hand, say) stays turned so on every wall
            let want = if lay.up[root] { turn_off_up(&m, f.n) } else { 0.0 };
            s.push(root, &m, want, 0.0);
            s.out[root] = Some(m);
            s.drain();
        }
    }
    (s.out, first)
}

/// Where two laid walls of one ring meet with pictures that do not run on: the closing corner of a ring. `d`
/// is how far apart the two pictures are along it, in texels: the ring's length, as the picture went round
/// both ways; `miss`, how far that is from whole tiles; `a`..`b`, the corner.
struct Ring {
    group: String,
    d: f64,
    miss: f64,
    tile: f64,
    shows: bool,
    a: V3,
    b: V3,
}

fn rings(lay: &Lay, out: &(Vec<Option<Mapping>>, Vec<bool>)) -> Vec<Ring> {
    let faces = lay.faces;
    let mut found = Vec::new();
    for i in 0..faces.len() {
        for l in &lay.nb[i] {
            if l.to < i || l.kind > END || lay.hidden[i] || lay.hidden[l.to] {
                continue;
            }
            let (Some(a), Some(b)) = (&out.0[i], &out.0[l.to]) else { continue };
            let c = carry(a, faces[i].n, faces[l.to].n, l);
            if dot(unit(c.u), unit(b.u)) < 0.999 || dot(unit(c.v), unit(b.v)) < 0.999 || (c.scale[0] - b.scale[0]).abs() > 1e-9 {
                continue;
            }
            let p = l.e.map_or(lay.centres[l.to], |e| add(l.p0, mul(e, l.len / 2.0)));
            let t = |m: &Mapping| [dot(p, m.u) / m.scale[0] + m.shift[0], dot(p, m.v) / m.scale[1] + m.shift[1]];
            let (tc, tb) = (t(&c), t(b));
            let tile = [faces[l.to].tex.0.max(1) as f64, faces[l.to].tex.1.max(1) as f64];
            let miss = |d: f64, s: f64| (d - (d / s).round() * s).abs();
            let d = tc[0] - tb[0];
            let worst = miss(d, tile[0]).max(miss(tc[1] - tb[1], tile[1]));
            // a seam on the narrow end of a wall is where a ring is meant to close; it is not told
            let shows = !lay.narrow[i] && !lay.narrow[l.to] && worst > SEAM;
            if shows || d.abs() > SEAM {
                let (a, b) = match l.e {
                    Some(e) => (l.p0, add(l.p0, mul(e, l.len))),
                    None => (p, p),
                };
                found.push(Ring { group: faces[i].group.clone(), d, miss: worst, tile: tile[0], shows, a, b });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texel(m: &Mapping, p: V3) -> [f64; 2] {
        [dot(p, m.u) / m.scale[0] + m.shift[0], dot(p, m.v) / m.scale[1] + m.shift[1]]
    }

    fn world(n: V3) -> Mapping {
        let (u, v) = geom::world_axes(n);
        Mapping { u, v, shift: [0.0; 2], scale: [0.25; 2], rot: 0.0 }
    }

    static BLOCKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    /// The six faces of a box `lo`..`hi` turned `deg` about z through the origin, one block.
    fn boxed(lo: V3, hi: V3, deg: f64, mat: &str) -> Vec<Piece> {
        let r = |p: V3| turn(p, [0.0, 0.0, 1.0], deg.to_radians());
        let c = |x: usize, y: usize, z: usize| r([[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]]);
        let faces: [(V3, [V3; 4]); 6] = [
            ([0.0, 0.0, 1.0], [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)]),
            ([0.0, 0.0, -1.0], [c(0, 0, 0), c(0, 1, 0), c(1, 1, 0), c(1, 0, 0)]),
            ([1.0, 0.0, 0.0], [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)]),
            ([-1.0, 0.0, 0.0], [c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)]),
            ([0.0, 1.0, 0.0], [c(0, 1, 0), c(0, 1, 1), c(1, 1, 1), c(1, 1, 0)]),
            ([0.0, -1.0, 0.0], [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)]),
        ];
        let block = BLOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        faces
            .into_iter()
            .map(|(n, p)| {
                let n = r(n);
                // what a turned block keeps without texture lock: world axes that no longer lie in its sides
                let mut map = world(n);
                if deg != 0.0 && n[2].abs() < 0.5 {
                    map = world([1.0, 0.0, 0.0]);
                }
                Piece { poly: p.to_vec(), n, map, tex: (512, 512), group: mat.into(), lead: false, block }
            })
            .collect()
    }

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn into_plane_removes_stretch_and_keeps_scale_direction() {
        let n = unit([1.0, 0.0, 1.0]);
        let (u, v) = into_plane([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], n);
        assert!(!stretched(u, v, n));
        assert!(dot(u, v).abs() < 1e-9 && (len(u) - 1.0).abs() < 1e-9 && (len(v) - 1.0).abs() < 1e-9);
        assert!((v[1] + 1.0).abs() < 1e-9, "{v:?}");
        let (u, v) = turned_with([1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], n);
        assert!(!stretched(u, v, n));
    }

    #[test]
    fn relay_side_lays_only_stretched_axes() {
        let mut kv = vec![("uaxis".to_string(), "[1 0 0 12] 0.5".to_string()), ("vaxis".to_string(), "[0 -1 0 -3] 0.5".to_string())];
        let flat = kv.clone();
        relay_side(&mut kv, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
        assert_eq!(kv, flat);
        let n = unit([0.0, -1.0, 1.0]);
        relay_side(&mut kv, [0.0, 0.0, 1.0], n);
        let (u, su, cu) = read_axis(&kv[0].1).unwrap();
        let (v, sv, _) = read_axis(&kv[1].1).unwrap();
        assert!(!stretched(u, v, n));
        assert_eq!((su, sv, cu.as_str()), (12.0, -3.0, "0.5"));
    }

    #[test]
    fn turned_block_wraps_without_stretch_and_runs_on_over_every_edge_it_crosses() {
        let faces = boxed([0.0, 0.0, 0.0], [256.0, 256.0, 256.0], 30.0, "STONE/A");
        let maps = wrap(&faces);
        for (f, m) in faces.iter().zip(&maps) {
            assert!(!stretched(m.u, m.v, f.n), "{:?} {:?}", f.n, m);
            assert_eq!(m.scale, [0.25, 0.25]);
        }
        // every face that has picked up from a neighbour matches it along their edge; count those edges
        let mut seams_matched = 0;
        for i in 0..faces.len() {
            for j in i + 1..faces.len() {
                let Some((p, e, l)) = shared_edge(&faces[i].poly, &faces[j].poly) else { continue };
                let q = [p[0] + e[0] * l, p[1] + e[1] * l, p[2] + e[2] * l];
                let along = |m: &Mapping| (texel(m, p), texel(m, q));
                let (a, b) = (along(&maps[i]), along(&maps[j]));
                if close(a.0, b.0) && close(a.1, b.1) {
                    seams_matched += 1;
                }
            }
        }
        // a box's faces form a tree of five links at least
        assert!(seams_matched >= 5, "{seams_matched}");
        // the big sides of a cube stay upright
        for (f, m) in faces.iter().zip(&maps) {
            if f.n[2].abs() < 0.5 {
                assert!(dot(unit(m.v), [0.0, 0.0, -1.0]) > 0.999, "{:?} {:?}", f.n, m.v);
            }
        }
    }

    #[test]
    fn a_thin_slab_stands_its_edges_upright_and_runs_its_top_on_from_a_long_side() {
        let faces = boxed([0.0, 0.0, 0.0], [512.0, 256.0, 8.0], 20.0, "ROAD/COBBLE");
        let maps = wrap(&faces);
        let top = 0;
        assert!(close([maps[top].scale[0], maps[top].scale[1]], [0.25, 0.25]));
        assert!(square_to(maps[top].u, long_edge(&faces[top].poly)));
        let mut on = 0;
        for j in 2..6 {
            let (p, e, l) = shared_edge(&faces[top].poly, &faces[j].poly).unwrap();
            let q = [p[0] + e[0] * l, p[1] + e[1] * l, p[2] + e[2] * l];
            if close(texel(&maps[top], p), texel(&maps[j], p)) && close(texel(&maps[top], q), texel(&maps[j], q)) {
                on += 1;
            }
            assert!(!stretched(maps[j].u, maps[j].v, faces[j].n));
            assert!(tilt(&maps[j], faces[j].n) < 1.0, "side {j}");
        }
        assert!(on >= 1);
    }

    #[test]
    fn coplanar_faces_of_neighbouring_blocks_share_one_mapping() {
        let mut a = boxed([0.0, 0.0, 0.0], [128.0, 128.0, 16.0], 0.0, "ROAD/COBBLE");
        let b = boxed([128.0, 0.0, 0.0], [256.0, 128.0, 16.0], 0.0, "ROAD/COBBLE");
        let mut far = boxed([0.0, 0.0, 0.0], [128.0, 128.0, 16.0], 0.0, "BRICK/X");
        a[0].map.shift = [37.0, 11.0];
        a.extend(b);
        a.append(&mut far);
        let maps = wrap(&a);
        // the two tops continue each other; the brick top is not pulled along
        assert_eq!(maps[0].u, maps[6].u);
        assert!(close(texel(&maps[0], [128.0, 64.0, 16.0]), texel(&maps[6], [128.0, 64.0, 16.0])));
        assert!(maps[12..].iter().all(|m| m.scale == [0.25, 0.25]));
    }

    /// `faces` with the picture fitted once to each face, as a «по размеру грани» texture is laid on a block.
    fn fit_all(faces: &mut [Piece], tex: u32) {
        for f in faces {
            f.tex = (tex, tex);
            f.map.scale = [extent(&f.poly, f.map.u) / tex as f64, extent(&f.poly, f.map.v) / tex as f64];
            f.map.shift = [0.0; 2];
        }
    }

    fn piece(poly: Vec<V3>, mat: &str) -> Piece {
        let n = unit(cross(sub(poly[1], poly[0]), sub(poly[2], poly[0])));
        let (u, v) = geom::face_axes(n);
        Piece { poly, n, map: Mapping { u, v, shift: [0.0; 2], scale: [0.25; 2], rot: 0.0 }, tex: (512, 512), group: mat.into(), lead: false, block: usize::MAX }
    }

    #[test]
    fn a_fitted_slab_gets_square_texels_and_its_top_leads() {
        let mut faces = boxed([0.0, 0.0, 0.0], [512.0, 256.0, 16.0], 0.0, "ROAD/COBBLE");
        fit_all(&mut faces, 1024);
        assert!(fitted(&faces[0]) && !even(faces[0].map.scale));
        let maps = wrap(&faces);
        for m in &maps {
            assert_eq!([m.scale[0].abs(), m.scale[1].abs()], [TILE / 1024.0; 2], "{m:?}");
        }
        // the top runs along the slab, the thin sides stand upright
        assert!(square_to(maps[0].u, faces[0].map.u));
        for j in 2..6 {
            assert!(tilt(&maps[j], faces[j].n) < 1.0, "side {j}");
        }
        // the map's usual size for the material wins over the default tile
        let maps = wrap_with(&faces, &|g| (g == "road/cobble").then_some(0.5));
        assert!(maps.iter().all(|m| m.scale[0].abs() == 0.5 && m.scale[1].abs() == 0.5));
        // a face laid by hand at an even scale sets it for the whole block
        faces[2].map.scale = [0.3, 0.3];
        assert!(wrap(&faces).iter().all(|m| m.scale[0].abs() == 0.3 && m.scale[1].abs() == 0.3));
    }

    #[test]
    fn both_slopes_of_a_gable_stand_upright_and_meet_at_the_ridge() {
        let a = piece(vec![[0.0, 0.0, 0.0], [256.0, 0.0, 0.0], [256.0, 128.0, 96.0], [0.0, 128.0, 96.0]], "ROOF/T");
        let b = piece(vec![[0.0, 128.0, 96.0], [256.0, 128.0, 96.0], [256.0, 256.0, 0.0], [0.0, 256.0, 0.0]], "ROOF/T");
        assert!(a.n[1] < 0.0 && b.n[1] > 0.0 && a.n[2] > 0.0 && b.n[2] > 0.0);
        // the builder's axes put one slope's picture upside down
        assert!(tilt(&a.map, a.n) > 90.0 || tilt(&b.map, b.n) > 90.0);
        let faces = vec![a, b];
        let maps = wrap(&faces);
        for (f, m) in faces.iter().zip(&maps) {
            assert!(tilt(m, f.n) < 1.0, "{m:?}");
            // rows run along the eaves
            assert!(m.u[2].abs() < 1e-9);
        }
        let mid = [128.0, 128.0, 96.0];
        assert!(close(texel(&maps[0], mid), texel(&maps[1], mid)));
    }

    #[test]
    fn a_picture_on_its_side_stands_up_unless_it_was_turned_by_hand() {
        // a slope rising along x: the builder's axes run the rows up the slope
        let f = piece(vec![[0.0, 0.0, 0.0], [0.0, -256.0, 0.0], [192.0, -256.0, 144.0], [192.0, 0.0, 144.0]], "ROOF/T");
        assert!(f.n[0] < 0.0 && (tilt(&f.map, f.n) - 90.0).abs() < 1.0);
        let m = &wrap(std::slice::from_ref(&f))[0];
        assert!(tilt(m, f.n) < 1.0);
        let mut g = f.clone();
        g.map.rot = 90.0;
        let m = &wrap(&[g.clone()])[0];
        assert!(dot(m.u, g.map.u) > 0.999 && dot(m.v, g.map.v) > 0.999);
    }

    #[test]
    fn walls_of_separate_blocks_share_row_heights_and_same_facing_faces_share_axes() {
        let mut faces = boxed([0.0, 0.0, 0.0], [256.0, 256.0, 192.0], 0.0, "BRICK/A");
        let mut b = boxed([600.0, 0.0, 0.0], [856.0, 128.0, 192.0], 0.0, "BRICK/A");
        let c = boxed([0.0, 900.0, 0.0], [256.0, 1100.0, 192.0], 30.0, "BRICK/A");
        for f in &mut b {
            f.map.shift = [17.0, 41.0];
        }
        faces.extend(b);
        faces.extend(c);
        let maps = wrap(&faces);
        let walls: Vec<usize> = (0..faces.len()).filter(|&i| faces[i].n[2].abs() < 0.5).collect();
        let v0 = texel(&maps[walls[0]], faces[walls[0]].poly[0])[1] + faces[walls[0]].poly[0][2] / 0.25;
        for &i in &walls {
            assert!(tilt(&maps[i], faces[i].n) < 1.0, "face {i} {:?} {:?} {}", faces[i].n, maps[i], tilt(&maps[i], faces[i].n));
            let p = faces[i].poly[0];
            assert!((texel(&maps[i], p)[1] + p[2] / 0.25 - v0).abs() < 1e-6, "face {i}");
        }
        // the second straight block takes the picture of the first through a side facing the same way, and runs
        // it on round itself from there
        assert!((0..6).any(|i| (maps[i].u, maps[i].v, maps[i].shift) == (maps[i + 6].u, maps[i + 6].v, maps[i + 6].shift)));
    }

    #[test]
    fn a_column_keeps_its_rows_level_all_round() {
        let k = 16;
        let at = |i: usize, z: f64| {
            let a = std::f64::consts::TAU * i as f64 / k as f64;
            [64.0 * a.cos(), 64.0 * a.sin(), z]
        };
        let mut faces: Vec<Piece> = (0..k).map(|i| piece(vec![at(i, 0.0), at(i + 1, 0.0), at(i + 1, 320.0), at(i, 320.0)], "BRICK/A")).collect();
        faces.push(piece((0..k).map(|i| at(i, 320.0)).collect(), "BRICK/A"));
        assert!(faces[0].n[2].abs() < 1e-9 && faces[k].n[2] > 0.999);
        fit_all(&mut faces, 1024);
        let maps = wrap(&faces);
        for (f, m) in faces.iter().zip(&maps).take(k) {
            assert!(tilt(m, f.n) < 1.0, "{m:?}");
        }
        // round the column the picture runs on over every edge but one
        let mut seams = 0;
        for i in 0..k {
            let j = (i + 1) % k;
            let (p, q) = (at(j, 0.0), at(j, 320.0));
            let d = |a: [f64; 2], b: [f64; 2]| ((a[0] - b[0]).abs() + (a[1] - b[1]).abs()) > 1e-6;
            if d(texel(&maps[i], p), texel(&maps[j], p)) || d(texel(&maps[i], q), texel(&maps[j], q)) {
                seams += 1;
            }
        }
        assert!(seams <= 1, "{seams}");
    }

    #[test]
    fn a_wall_turned_by_hand_leads_its_block_and_keeps_its_turn() {
        let mut faces = boxed([0.0, 0.0, 0.0], [384.0, 256.0, 192.0], 0.0, "WOOD/PLANKS");
        // the -x end, smaller than the long sides, turned a quarter by hand and laid larger
        let f = &mut faces[3];
        f.map = Mapping { u: [0.0, 0.0, 1.0], v: [0.0, 1.0, 0.0], shift: [0.0; 2], scale: [0.5, 0.5], rot: 90.0 };
        let maps = wrap(&faces);
        assert_eq!((maps[3].u, maps[3].v, maps[3].rot), ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0], 90.0));
        for (f, m) in faces.iter().zip(&maps) {
            assert_eq!(m.scale, [0.5, 0.5]);
            if f.n[2].abs() < 0.5 {
                // the boards stand on every wall, running on round the corners
                assert!(m.v[2].abs() < 1e-9 && m.u[2].abs() > 0.999, "{f:?} {m:?}");
            }
        }
        assert!(maps.iter().enumerate().all(|(i, m)| i == 3 || m.rot == 0.0));
        let mut again = faces.clone();
        for (f, m) in again.iter_mut().zip(&maps) {
            f.map = m.clone();
        }
        assert_eq!(wrap(&again), maps);
    }

    #[test]
    fn a_kerb_of_blocks_turned_to_each_other_lays_each_along_itself() {
        // three kerb stones in a row, the outer two turned 10° either way, laid world-aligned and fitted
        let mut faces = boxed([-150.0, 0.0, 0.0], [150.0, 40.0, 48.0], 0.0, "STONE/WALL");
        for (deg, dx) in [(10.0, 300.0), (-10.0, -300.0)] {
            let mut b = boxed([-150.0, 0.0, 0.0], [150.0, 40.0, 48.0], deg, "STONE/WALL");
            for f in &mut b {
                for p in &mut f.poly {
                    p[0] += dx;
                }
                f.map = world(f.n);
            }
            faces.extend(b);
        }
        fit_all(&mut faces, 512);
        let maps = wrap_with(&faces, &|_| Some(0.25));
        for (f, m) in faces.iter().zip(&maps) {
            // u may carry the stretch that closes a stone's ring
            assert!(m.scale[1].abs() == 0.25 && (m.scale[0].abs() / 0.25 - 1.0).abs() <= STRETCH + 1e-6, "{m:?}");
            assert!(!stretched(m.u, m.v, f.n));
            if f.n[2].abs() > 0.9 {
                // no slanting joints on a top: the rows run along the stone
                assert!(square_to(m.u, long_edge(&f.poly)), "{f:?} {m:?}");
            } else {
                assert!(tilt(m, f.n) < 1.0, "{f:?} {m:?}");
            }
        }
    }

    #[test]
    fn faces_follow_a_lead_turned_shifted_and_scaled_by_hand() {
        let mut faces = boxed([0.0, 0.0, 0.0], [256.0, 128.0, 96.0], 15.0, "STONE/WALL");
        let w = wrap(&faces);
        for (f, m) in faces.iter_mut().zip(&w) {
            f.map = m.clone();
        }
        // the big front turned a quarter, made twice as large and moved, as the panel does it
        let n = faces[5].n;
        let m = &mut faces[5].map;
        (m.u, m.v) = (turn(m.u, n, -90f64.to_radians()), turn(m.v, n, -90f64.to_radians()));
        m.scale = [0.5, 0.5];
        m.shift = [13.0, 7.0];
        m.rot = 90.0;
        faces[5].lead = true;
        let lead = faces[5].map.clone();
        let maps = wrap(&faces);
        assert_eq!(maps[5], lead);
        for (f, m) in faces.iter().zip(&maps) {
            assert_eq!(m.scale, [0.5, 0.5]);
            if f.n[2].abs() < 0.5 {
                assert!((tilt(m, f.n) - 90.0).abs() < 1.0, "{f:?} {m:?}");
            }
        }
        // the front's edges with the top and the ends still run on
        for j in [0, 2, 3] {
            let (p, e, l) = shared_edge(&faces[5].poly, &faces[j].poly).unwrap();
            let q = [p[0] + e[0] * l, p[1] + e[1] * l, p[2] + e[2] * l];
            assert!(close(texel(&maps[5], p), texel(&maps[j], p)) && close(texel(&maps[5], q), texel(&maps[j], q)), "side {j}");
        }
    }

    #[test]
    fn tops_a_few_degrees_apart_share_one_picture() {
        // two kerb tops in a row with a gap between, the second sloping 3° along its length
        let a = piece(vec![[0.0, 0.0, 24.0], [300.0, 0.0, 24.0], [300.0, 40.0, 24.0], [0.0, 40.0, 24.0]], "STONE/WALL");
        let d = 300.0 * 3f64.to_radians().tan();
        let b = piece(vec![[302.0, 0.0, 24.0], [602.0, 0.0, 24.0 + d], [602.0, 40.0, 24.0 + d], [302.0, 40.0, 24.0]], "STONE/WALL");
        let mut faces = vec![a, b];
        faces[1].map.shift = [33.0, 5.0];
        let maps = wrap(&faces);
        // where they come nearest, halfway across the kerb
        assert!(meets(&maps[0], &maps[1], [301.0, 20.0, 24.0], 512.0), "{maps:?}");
        assert!(dot(maps[0].u, maps[1].u) > 0.998 && dot(maps[0].v, maps[1].v) > 0.999);
        assert!(!stretched(maps[1].u, maps[1].v, faces[1].n));
    }

    #[test]
    fn wrapping_again_changes_nothing() {
        let mut faces = boxed([0.0, 0.0, 0.0], [512.0, 256.0, 16.0], 20.0, "ROAD/COBBLE");
        faces.extend(boxed([0.0, 400.0, 0.0], [300.0, 420.0, 200.0], 35.0, "BRICK/A"));
        faces.push(piece(vec![[0.0, 0.0, 300.0], [256.0, 0.0, 300.0], [256.0, 128.0, 396.0], [0.0, 128.0, 396.0]], "ROOF/T"));
        faces.push(piece(vec![[0.0, 128.0, 396.0], [256.0, 128.0, 396.0], [256.0, 256.0, 300.0], [0.0, 256.0, 300.0]], "ROOF/T"));
        fit_all(&mut faces, 1024);
        let once = wrap(&faces);
        let mut again = faces.clone();
        for (f, m) in again.iter_mut().zip(&once) {
            f.map = m.clone();
        }
        let twice = wrap(&again);
        for (a, b) in once.iter().zip(&twice) {
            assert!((0..3).all(|k| (a.u[k] - b.u[k]).abs() < 1e-9 && (a.v[k] - b.v[k]).abs() < 1e-9), "{a:?} {b:?}");
            assert_eq!(a.scale, b.scale);
            let d = [(a.shift[0] - b.shift[0]) / 1024.0, (a.shift[1] - b.shift[1]) / 1024.0];
            assert!(d.iter().all(|x| (x - x.round()).abs() < 1e-6), "{a:?} {b:?}");
        }
    }

    #[test]
    fn keep_flat_relays_only_turned_sides() {
        let mut id = 0;
        let old = crate::brushedit::box_solid([0.0, 0.0, 0.0], [128.0, 64.0, 64.0], "DEV/A", || {
            id += 1;
            id
        });
        let mut m = crate::brushedit::Rigid::rot_z(30.0, [0.0; 3]);
        m.lock = false;
        let new = crate::brushedit::transform(&old, &m);
        let out = keep_flat(&old, &new);
        let (faces, _) = crate::brush::solid_faces(&crate::brushedit::parse(&out).unwrap());
        let kvs = crate::brushedit::side_kvs(&out);
        let ax = |s: usize, k: &str| read_axis(&kvs[s].iter().find(|(kk, _)| kk == k).unwrap().1).unwrap();
        for f in &faces {
            assert!(!stretched(ax(f.side_index, "uaxis").0, ax(f.side_index, "vaxis").0, f.normal), "{:?}", f.normal);
        }
        // the top did not turn out of its plane: its text stays
        assert_eq!(kvs[0], crate::brushedit::side_kvs(&new)[0]);
    }

    /// Whether `a` and `b` show one texel at `p`, give or take whole tiles of `tile` texels.
    fn meets(a: &Mapping, b: &Mapping, p: V3, tile: f64) -> bool {
        let (x, y) = (texel(a, p), texel(b, p));
        (0..2).all(|k| {
            let d = (x[k] - y[k]) / tile;
            // a ring stretched to close keeps its scale to millionths: a few hundredths of a texel round it
            (d - d.round()).abs() * tile < 0.05
        })
    }

    /// A box `lo`..`hi` turned `deg` about z through `pivot`, its faces in `boxed` order.
    fn block(lo: V3, hi: V3, deg: f64, pivot: V3, mat: &str) -> Vec<Piece> {
        let at = |p: V3| sub(p, pivot);
        let mut f = boxed(at(lo), at(hi), deg, mat);
        for x in &mut f {
            for p in &mut x.poly {
                *p = add(*p, pivot);
            }
        }
        f
    }

    const TOP: usize = 0;
    const PX: usize = 2;
    const NX: usize = 3;
    const PY: usize = 4;
    const NY: usize = 5;

    #[test]
    fn a_wall_of_blocks_in_a_row_shows_no_joints() {
        let mut faces = Vec::new();
        for (k, x) in [0.0, 200.0, 400.0].into_iter().enumerate() {
            let mut b = block([x, 0.0, 0.0], [x + 200.0, 16.0, 144.0], 0.0, [0.0; 3], "BRICK/A");
            // each block laid its own way before: shifted, and one of them turned a quarter in its fronts
            for f in &mut b {
                f.map.shift = [13.0 * k as f64, 7.0 * k as f64];
                if k == 1 && f.n[2].abs() < 0.5 {
                    (f.map.u, f.map.v) = (f.map.v, f.map.u);
                }
            }
            faces.extend(b);
        }
        let maps = wrap_with(&faces, &|_| Some(0.25));
        for (j, x) in [(6, 200.0), (12, 400.0)] {
            let i = j - 6;
            for z in [0.0, 70.0, 144.0] {
                assert!(meets(&maps[i + NY], &maps[j + NY], [x, 0.0, z], 512.0), "front at {x} {z}");
                assert!(meets(&maps[i + PY], &maps[j + PY], [x, 16.0, z], 512.0), "back at {x} {z}");
            }
            for y in [0.0, 8.0, 16.0] {
                assert!(meets(&maps[i + TOP], &maps[j + TOP], [x, y, 144.0], 512.0), "top at {x} {y}");
            }
        }
        // the top runs along the wall and goes on from its front
        assert!(maps[TOP].u[0].abs() > 0.999);
        assert!(meets(&maps[TOP], &maps[NY], [100.0, 0.0, 144.0], 512.0));
        for (f, m) in faces.iter().zip(&maps) {
            if f.n[2].abs() < 0.5 {
                assert!(tilt(m, f.n) < 1.0, "{f:?} {m:?}");
            }
        }
    }

    #[test]
    fn a_turned_wall_of_blocks_a_little_off_still_shows_no_joints() {
        // three blocks in a row, the row turned 17° and its corners rounded to thousandths, the middle block
        // standing a third of a unit out and a fifth of a degree turned
        let r = |p: V3| turn(p, [0.0, 0.0, 1.0], 17f64.to_radians()).map(|x| (x * 1000.0).round() / 1000.0);
        let mut faces = Vec::new();
        for (k, x) in [0.0, 160.0, 320.0].into_iter().enumerate() {
            let (dy, deg) = if k == 1 { (0.33, 0.2) } else { (0.0, 0.0) };
            let mut b = block([x, dy, 0.0], [x + 160.0, 12.0 + dy, 128.0], deg, [x + 80.0, 6.0, 0.0], "BRICK/A");
            for f in &mut b {
                for p in &mut f.poly {
                    *p = r(*p);
                }
                f.n = turn(f.n, [0.0, 0.0, 1.0], 17f64.to_radians());
                f.map = world(f.n);
            }
            faces.extend(b);
        }
        let maps = wrap_with(&faces, &|_| Some(0.25));
        for (i, j, x) in [(0, 6, 160.0), (6, 12, 320.0)] {
            for (z, y, side) in [(0.0, 0.0, NY), (128.0, 0.0, NY), (0.0, 12.0, PY), (128.0, 12.0, PY)] {
                let p = r([x, y, z]);
                let (a, b) = (texel(&maps[i + side], p), texel(&maps[j + side], p));
                // a third of a unit off the plane and a fifth of a degree are under a texel at this scale
                assert!((a[0] - b[0]).abs() < 1.5 && (a[1] - b[1]).abs() < 0.01, "{x} {y} {z}: {a:?} {b:?}");
            }
        }
    }

    /// Two walls in an L, the end of the first against the side of the second, both `h` high and `t` thick.
    fn ell(t: f64, len: f64, h: f64) -> Vec<Piece> {
        let mut f = block([t, 0.0, 0.0], [len, t, h], 0.0, [0.0; 3], "BRICK/A");
        f.extend(block([0.0, 0.0, 0.0], [t, len, h], 0.0, [0.0; 3], "BRICK/A"));
        f
    }

    #[test]
    fn an_l_of_two_walls_runs_round_its_outer_and_inner_corner() {
        let faces = ell(12.0, 300.0, 160.0);
        let maps = wrap_with(&faces, &|_| Some(0.25));
        let (a, b) = (0, 6);
        for z in [0.0, 80.0, 160.0] {
            // outside: the second wall's face, round its end, on along the first wall
            assert!(meets(&maps[b + NX], &maps[b + NY], [0.0, 0.0, z], 512.0), "outer corner {z}");
            assert!(meets(&maps[b + NY], &maps[a + NY], [12.0, 0.0, z], 512.0), "outer face {z}");
            // inside: the first wall's inner face into the second's though they share no edge
            assert!(meets(&maps[a + PY], &maps[b + PX], [12.0, 12.0, z], 512.0), "inner corner {z}");
        }
        // rows at one height on every wall
        for i in [a + NY, a + PY, b + NX, b + PX, b + NY] {
            assert!(tilt(&maps[i], faces[i].n) < 1.0);
            assert!((texel(&maps[i], [0.0, 0.0, 50.0])[1] - texel(&maps[a + NY], [0.0, 0.0, 50.0])[1]).abs() < 1e-6, "{i}");
        }
        // each top runs along its own wall and goes on from one of its long sides
        assert!(maps[a + TOP].u[0].abs() > 0.999 && maps[b + TOP].u[1].abs() > 0.999);
        assert!(meets(&maps[a + TOP], &maps[a + NY], [100.0, 0.0, 160.0], 512.0) || meets(&maps[a + TOP], &maps[a + PY], [100.0, 12.0, 160.0], 512.0));
        assert!(meets(&maps[b + TOP], &maps[b + NX], [0.0, 100.0, 160.0], 512.0) || meets(&maps[b + TOP], &maps[b + PX], [12.0, 100.0, 160.0], 512.0));
    }

    /// The faces facing `n` of `faces`, by index.
    fn facing(faces: &[Piece], n: V3) -> Vec<usize> {
        (0..faces.len()).filter(|&i| dot(unit(faces[i].n), n) > 0.999).collect()
    }

    #[test]
    fn walls_meeting_at_any_angle_run_round_the_corner() {
        for deg in [30.0, 45.0, 120.0] {
            // the second wall turned about the far end of the first, its end against the first's end
            let mut faces = block([0.0, 0.0, 0.0], [320.0, 12.0, 160.0], 0.0, [0.0; 3], "BRICK/A");
            faces.extend(block([320.0, 0.0, 0.0], [640.0, 12.0, 160.0], deg, [320.0, 0.0, 0.0], "BRICK/A"));
            let maps = wrap_with(&faces, &|_| Some(0.25));
            // past a right angle the two fronts meet inside the first block: what shows is checked as joints
            let sides: &[(usize, usize)] = if deg <= 90.0 { &[(NY, 6 + NY), (PY, 6 + PY)] } else { &[] };
            assert_unbroken(&format!("{deg}"), &faces);
            for &(i, j) in sides {
                let (p, e, l) = corner(&faces[i], &faces[j]).unwrap_or_else(|| panic!("{deg}: no corner {i} {j}"));
                for t in [0.0, l] {
                    assert!(meets(&maps[i], &maps[j], add(p, mul(e, t)), 512.0), "{deg}° {i}");
                }
                assert!(tilt(&maps[j], faces[j].n) < 1.0);
            }
            // the second top runs along its own wall, not aslant
            assert!(square_to(maps[6 + TOP].u, long_edge(&faces[6 + TOP].poly)), "{deg}");
        }
    }

    #[test]
    fn a_z_of_three_walls_runs_on_along_both_sides() {
        let mut faces = block([0.0, 0.0, 0.0], [300.0, 12.0, 160.0], 0.0, [0.0; 3], "BRICK/A");
        faces.extend(block([288.0, 12.0, 0.0], [300.0, 300.0, 160.0], 0.0, [0.0; 3], "BRICK/A"));
        faces.extend(block([300.0, 288.0, 0.0], [600.0, 300.0, 160.0], 0.0, [0.0; 3], "BRICK/A"));
        let maps = wrap_with(&faces, &|_| Some(0.25));
        for z in [0.0, 160.0] {
            // one side: the first wall's back, the middle's left, the last wall's back
            assert!(meets(&maps[PY], &maps[6 + NX], [288.0, 12.0, z], 512.0), "first corner {z}");
            assert!(meets(&maps[6 + NX], &maps[12 + PY], [288.0, 300.0, z], 512.0), "second corner {z}");
            // the other side: the first wall's front round its end, the middle's right, the last wall's front
            assert!(meets(&maps[PX], &maps[6 + PX], [300.0, 12.0, z], 512.0), "first end {z}");
            assert!(meets(&maps[6 + PX], &maps[12 + NY], [300.0, 288.0, z], 512.0), "second inner {z}");
        }
    }

    /// A room of four walls `t` thick round a floor `w` square, the long walls south and north.
    fn room(w: f64, t: f64, h: f64) -> Vec<Piece> {
        let mut f = block([-t, -t, 0.0], [w + t, 0.0, h], 0.0, [0.0; 3], "BRICK/A");
        f.extend(block([-t, w, 0.0], [w + t, w + t, h], 0.0, [0.0; 3], "BRICK/A"));
        f.extend(block([-t, 0.0, 0.0], [0.0, w, h], 0.0, [0.0; 3], "BRICK/A"));
        f.extend(block([w, 0.0, 0.0], [w + t, w, h], 0.0, [0.0; 3], "BRICK/A"));
        f
    }

    /// The outer corners of `room`: (face, face, a point on their corner).
    fn outer_corners(w: f64, t: f64) -> Vec<(usize, usize, V3)> {
        // south and north ends lie in the planes of the west and east faces
        vec![(NY, 12 + NX, [-t, -t, 0.0]), (NY, 18 + PX, [w + t, -t, 0.0]), (6 + PY, 12 + NX, [-t, w + t, 0.0]), (6 + PY, 18 + PX, [w + t, w + t, 0.0])]
    }

    #[test]
    fn a_room_that_nearly_fits_whole_tiles_is_stretched_to_close_without_a_seam() {
        // outside 4 × 536 = 2144 units: 16.75 tiles of 128 units, stretched 1.5 % to 17
        let (w, t) = (512.0, 12.0);
        let faces = room(w, t, 160.0);
        let (maps, _) = wrap_seams(&faces, &|_| Some(0.25));
        for (i, j, p) in outer_corners(w, t) {
            for z in [0.0, 160.0] {
                assert!(meets(&maps[i], &maps[j], [p[0], p[1], z], 512.0), "{i} {j} at {p:?}");
            }
        }
        for (f, m) in faces.iter().zip(&maps) {
            assert!((m.scale[1].abs() - 0.25).abs() < 1e-12);
            if f.n[2].abs() < 0.5 {
                assert!((m.scale[0].abs() / 0.25 - 1.0).abs() <= STRETCH + 1e-6, "{m:?}");
            }
        }
        assert!(maps.iter().any(|m| m.scale[0].abs() != 0.25));
    }

    #[test]
    fn a_room_that_does_not_fit_keeps_one_seam_in_a_corner_and_none_on_a_wall() {
        // outside 2144 units: 8.375 tiles of 256 units, too far from whole to stretch
        let (w, t) = (512.0, 12.0);
        let mut faces = room(w, t, 160.0);
        for f in &mut faces {
            f.tex = (1024, 1024);
        }
        let (maps, seams) = wrap_seams(&faces, &|_| Some(0.25));
        assert!(seams >= 1);
        assert!(maps.iter().all(|m| m.scale[0].abs() == 0.25));
        let open = outer_corners(w, t).into_iter().filter(|&(i, j, p)| !meets(&maps[i], &maps[j], [p[0], p[1], 80.0], 1024.0)).count();
        assert_eq!(open, 1);
        // the ends of the long walls go on in one plane with the short walls' outer faces
        for (i, j) in [(NX, 12 + NX), (PX, 18 + PX), (6 + NX, 12 + NX), (6 + PX, 18 + PX)] {
            assert_eq!((maps[i].u, maps[i].shift), (maps[j].u, maps[j].shift), "{i} {j}");
        }
    }

    #[test]
    fn wrapping_walls_again_changes_nothing() {
        let mut sets = vec![room(512.0, 12.0, 160.0), ell(12.0, 300.0, 160.0)];
        let mut z = block([0.0, 0.0, 0.0], [300.0, 12.0, 160.0], 0.0, [0.0; 3], "BRICK/A");
        z.extend(block([300.0, 0.0, 0.0], [600.0, 12.0, 160.0], 30.0, [300.0, 0.0, 0.0], "BRICK/A"));
        sets.push(z);
        for faces in sets {
            let once = wrap_with(&faces, &|_| Some(0.25));
            let mut again = faces.clone();
            for (f, m) in again.iter_mut().zip(&once) {
                f.map = m.clone();
                // as the side keeps it: shifts within a tile, to thousandths
                f.map.shift = f.map.shift.map(|s| (s.rem_euclid(512.0) * 1000.0).round() / 1000.0);
            }
            let twice = wrap_with(&again, &|_| Some(0.25));
            for (a, b) in once.iter().zip(&twice) {
                assert!((0..3).all(|k| (a.u[k] - b.u[k]).abs() < 1e-9 && (a.v[k] - b.v[k]).abs() < 1e-9), "{a:?} {b:?}");
                assert_eq!(a.scale, b.scale);
                let d = [(a.shift[0] - b.shift[0]) / 512.0, (a.shift[1] - b.shift[1]) / 512.0];
                assert!(d.iter().all(|x| (x - x.round()).abs() * 512.0 < 0.01), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_face_laid_by_hand_carries_the_whole_wall_with_it() {
        let mut faces = Vec::new();
        for x in [0.0, 200.0, 400.0] {
            faces.extend(block([x, 0.0, 0.0], [x + 200.0, 16.0, 144.0], 0.0, [0.0; 3], "BRICK/A"));
        }
        let w = wrap_with(&faces, &|_| Some(0.25));
        for (f, m) in faces.iter_mut().zip(&w) {
            f.map = m.clone();
        }
        // the middle front moved and made larger by hand
        let m = &mut faces[6 + NY].map;
        m.shift = [100.0, 30.0];
        m.scale = [0.5, 0.5];
        faces[6 + NY].lead = true;
        let lead = faces[6 + NY].map.clone();
        let maps = wrap_with(&faces, &|_| Some(0.25));
        assert_eq!(maps[6 + NY], lead);
        for x in [200.0, 400.0] {
            let (i, j) = (if x == 200.0 { NY } else { 6 + NY }, if x == 200.0 { 6 + NY } else { 12 + NY });
            assert!(meets(&maps[i], &maps[j], [x, 0.0, 60.0], 512.0), "{x}");
            assert!(meets(&maps[i - NY], &maps[j - NY + TOP], [x, 8.0, 144.0], 512.0), "top {x}");
        }
        assert!(maps.iter().all(|m| m.scale == [0.5, 0.5]));
    }

    #[test]
    fn hidden_faces_are_the_ones_against_another_block() {
        let (faces, solids) = own_solids(&ell(12.0, 300.0, 160.0));
        let h = sight(&faces, &solids, &vec![(0..solids.len()).collect(); faces.len()]);
        // only the first wall's end against the second wall's inner side
        assert_eq!((0..faces.len()).filter(|&i| h[i] < SHOWN).collect::<Vec<_>>(), vec![NX]);
        // the second wall's inner side shows but where the first wall's end stands against it
        assert!((h[6 + PX] - 288.0 / 300.0).abs() < 0.05, "{}", h[6 + PX]);
    }

    /// `faces` laid with their own blocks as cover, and the seams left.
    fn laid(faces: &[Piece]) -> (Vec<Piece>, Vec<Solid>, Vec<Mapping>, Vec<Seam>) {
        let (faces, solids) = own_solids(faces);
        let (maps, seams) = sync(&faces, &solids, &|_| Some(0.25));
        (faces, solids, maps, seams)
    }

    /// How far `a` and `b` differ at `p`, in texels, along and up, whole tiles aside.
    fn apart(a: &Mapping, b: &Mapping, p: V3, tile: f64) -> f64 {
        let (x, y) = (texel(a, p), texel(b, p));
        (0..2).map(|k| (x[k] - y[k]) - ((x[k] - y[k]) / tile).round() * tile).map(f64::abs).fold(0.0, f64::max)
    }

    /// Every place two shown walls meet (see `meet`): the joints checked, and those where the pictures differ
    /// by more than a texel with no seam told along them.
    fn unbroken(faces: &[Piece], solids: &[Solid], maps: &[Mapping], seams: &[Seam]) -> (usize, Vec<String>) {
        let near: Vec<Vec<usize>> = vec![(0..solids.len()).collect(); faces.len()];
        let seen = sight(faces, solids, &near);
        let wall = |i: usize| is_wall(&faces[i]) && seen[i] >= SHOWN;
        let (mut n, mut bad) = (0, Vec::new());
        for i in 0..faces.len() {
            for j in i + 1..faces.len() {
                if !wall(i) || !wall(j) || (dot(unit(faces[i].n), unit(faces[j].n)) > FLAT && plane_off(&faces[i], &faces[j]) <= PLANE_TOL) {
                    continue;
                }
                for (p, ..) in meet(&faces[i], &faces[j], solids, &near[i], &near[j]) {
                    n += 1;
                    let d = apart(&maps[i], &maps[j], p, faces[i].tex.0 as f64);
                    let told = seams.iter().any(|s| len(sub(nearest_on(p, s.a, s.b), p)) < 2.0);
                    if d > SEAM && !told {
                        bad.push(format!("{i} {j} at {p:?}: {d:.2}"));
                    }
                }
            }
        }
        (n, bad)
    }

    /// A wall `len` long, `t` thick and `h` high, starting at `at` and running `deg` round from +x, its front
    /// on the right going along.
    fn wall(at: [f64; 2], deg: f64, len: f64, t: f64, h: f64) -> Vec<Piece> {
        let mut f = block([0.0, 0.0, 0.0], [len, t, h], deg, [0.0; 3], "BRICK/A");
        for x in &mut f {
            for p in &mut x.poly {
                (p[0], p[1]) = (p[0] + at[0], p[1] + at[1]);
            }
        }
        f
    }

    fn assert_unbroken(name: &str, faces: &[Piece]) -> Vec<Seam> {
        let (faces, solids, maps, seams) = laid(faces);
        let (n, bad) = unbroken(&faces, &solids, &maps, &seams);
        assert!(n > 0, "{name}: no joints");
        assert!(bad.is_empty(), "{name}: {bad:?}");
        for (f, m) in faces.iter().zip(&maps) {
            assert!(!stretched(m.u, m.v, f.n), "{name}: {f:?} {m:?}");
            if is_wall(f) {
                assert!(tilt(m, f.n) < 1.0, "{name}: {f:?} {m:?}");
            }
        }
        seams
    }

    #[test]
    fn a_row_of_blocks_of_any_length_apart_or_into_each_other_shows_no_joints() {
        // lengths 150, 230, 97, 310, 64; joints: touching, 0.3 apart, 2 apart, 2 into each other
        let mut faces = Vec::new();
        let mut x = 0.0;
        for (l, next) in [(150.0, 0.0), (230.0, 0.3), (97.0, 2.0), (310.0, -2.0), (64.0, 0.0)] {
            faces.extend(wall([x, 0.0], 0.0, l, 16.0, 144.0));
            x += l + next;
        }
        let (faces, solids, maps, seams) = laid(&faces);
        // the fronts and the backs are one picture each, whatever the joints
        for side in [NY, PY] {
            for k in 1..5 {
                assert_eq!((maps[side].u, maps[side].shift), (maps[6 * k + side].u, maps[6 * k + side].shift), "{side} {k}");
            }
        }
        // the ends in the joints are hidden, so the ring closes on an outer end
        let (_, bad) = unbroken(&faces, &solids, &maps, &seams);
        assert!(bad.is_empty(), "{bad:?}");
        assert!(seams.len() <= 1, "{seams:?}");
        for s in &seams {
            assert!(s.a[0] < 1.0 || s.a[0] > x - 1.0, "{s:?}");
        }
    }

    #[test]
    fn a_row_stepping_in_thickness_runs_round_the_step() {
        let mut faces = wall([0.0, 0.0], 0.0, 200.0, 16.0, 144.0);
        // the second block stands 6 units further out in front
        faces.extend(wall([200.0, -6.0], 0.0, 200.0, 22.0, 144.0));
        let (faces, _, maps, _) = laid(&faces);
        for z in [0.0, 72.0, 144.0] {
            // the step's face (the second block's start, 6 wide) between the two fronts
            assert!(meets(&maps[NY], &maps[6 + NX], [200.0, 0.0, z], 512.0), "inner {z}");
            assert!(meets(&maps[6 + NX], &maps[6 + NY], [200.0, -6.0, z], 512.0), "outer {z}");
        }
        assert!(meets(&maps[PY], &maps[6 + PY], [200.0, 16.0, 70.0], 512.0));
        assert!(faces[6 + NX].n[0] < -0.99);
    }

    #[test]
    fn walls_meeting_end_to_side_at_any_angle_and_thickness_show_no_joints_but_where_told() {
        for t in [16.0, 48.0] {
            for deg in [90.0, 30.0, 60.0] {
                let r = (90.0 - deg) as f64;
                // Г: the second wall's end dug into the first one's far end, turned
                let mut l = wall([0.0, 0.0], 0.0, 320.0, t, 160.0);
                let s = t / 2.0 * r.to_radians().sin().abs() + 1.0;
                l.extend(wall([320.0 - s, t], deg, 280.0, t, 160.0));
                let seams = assert_unbroken(&format!("L {t} {deg}"), &l);
                // the ring round the whole Г, and the little one round the first wall's end where it shows
                assert!(seams.len() <= 2, "L {t} {deg}: {seams:?}");
                // Т: the second wall's end into the middle of the first one's side
                let mut tee = wall([0.0, 0.0], 0.0, 600.0, t, 160.0);
                let mut b = block([-t / 2.0, 0.0, 0.0], [t / 2.0, 300.0, 160.0], -r, [0.0; 3], "BRICK/A");
                for x in &mut b {
                    for p in &mut x.poly {
                        (p[0], p[1]) = (p[0] + 300.0, p[1] + t - s);
                    }
                }
                tee.extend(b);
                let seams = assert_unbroken(&format!("T {t} {deg}"), &tee);
                // the T's outline, and the ring through the first wall's back on both sides of the stem
                assert!(seams.len() <= 2, "T {t} {deg}: {seams:?}");
                // Z and U: two turns
                let mut z = wall([0.0, 0.0], 0.0, 300.0, t, 160.0);
                z.extend(wall([300.0 - s, t], deg, 250.0, t, 160.0));
                let (c, sn) = (deg.to_radians().cos(), deg.to_radians().sin());
                let end = [300.0 - s + 250.0 * c - t * sn, t + 250.0 * sn + t * c];
                z.extend(wall([end[0] - 1.0, end[1] - t], 0.0, 300.0, t, 160.0));
                assert_unbroken(&format!("Z {t} {deg}"), &z);
                let mut u = wall([0.0, 0.0], 0.0, 400.0, t, 160.0);
                u.extend(wall([t, t - 1.0], 90.0, 250.0, t, 160.0));
                u.extend(wall([400.0, t - 1.0], 90.0 + (90.0 - deg), 250.0, t, 160.0));
                assert_unbroken(&format!("U {t} {deg}"), &u);
            }
        }
    }

    #[test]
    fn a_room_closes_both_rings_when_near_whole_tiles_and_leaves_its_seams_in_corners_when_not() {
        for t in [16.0, 48.0] {
            for (w, tex) in [(512.0, 512), (500.0, 1024), (470.0, 1024)] {
                let mut faces = room(w, t, 160.0);
                for f in &mut faces {
                    f.tex = (tex, tex);
                }
                let seams = assert_unbroken(&format!("room {t} {w} {tex}"), &faces);
                // one ring outside, one inside: a seam at most each, in a corner of the room
                assert!(seams.len() <= 2, "{t} {w}: {seams:?}");
                let corners = [-t, 0.0, w, w + t];
                for s in &seams {
                    let on = |x: f64| corners.iter().any(|c| (x - c).abs() < 1.0);
                    assert!(on(s.a[0]) && on(s.a[1]), "{t} {w}: {s:?}");
                }
            }
        }
        // 4 × 512 inside and 4 × 544 outside at 128 units a tile: inside whole, outside 17 tiles less 1.5 %
        let (faces, _, maps, seams) = laid(&room(512.0, 16.0, 160.0));
        assert!(seams.is_empty(), "{seams:?}");
        assert!(maps.iter().zip(&faces).all(|(m, f)| !is_wall(f) || m.scale == [0.25, 0.25]));
    }

    #[test]
    fn moving_one_wall_a_unit_leaves_the_seams_where_they_were() {
        let seams_of = |w: f64| {
            let mut faces = room(512.0, 16.0, 160.0);
            faces.extend(block([w, -16.0, 0.0], [w + 16.0, 512.0 + 16.0, 160.0], 0.0, [0.0; 3], "BRICK/B"));
            for f in &mut faces {
                f.tex = (1024, 1024);
            }
            // the east wall moved: a room 1 unit longer
            let mut faces: Vec<Piece> = faces.into_iter().enumerate().filter(|(i, _)| !(18..24).contains(i)).map(|x| x.1).collect();
            for f in &mut faces {
                if f.group == "BRICK/B" {
                    f.group = "BRICK/A".into();
                }
                for p in &mut f.poly {
                    if p[0] > 512.0 + 16.0 - 1e-6 && w > 512.0 {
                        p[0] += w - 512.0;
                    }
                }
            }
            let (_, _, _, s) = laid(&faces);
            s.iter().map(|s| [s.a[0].round() as i64, s.a[1].round() as i64]).collect::<Vec<_>>()
        };
        let (a, b) = (seams_of(512.0), seams_of(513.0));
        assert!(!a.is_empty());
        // the seams on the walls that did not move stay put
        let fixed = |s: &Vec<[i64; 2]>| s.iter().filter(|p| p[0] < 500).copied().collect::<Vec<_>>();
        assert_eq!(fixed(&a), fixed(&b), "{a:?} {b:?}");
    }

    #[test]
    fn blocks_standing_apart_look_cut_from_one_piece() {
        // two in one line with a gap, one behind them in a parallel line, one turned, two plates on the ground
        let mut faces = wall([0.0, 0.0], 0.0, 200.0, 16.0, 144.0);
        faces.extend(wall([500.0, 0.0], 0.0, 150.0, 16.0, 144.0));
        faces.extend(wall([40.0, 300.0], 0.0, 180.0, 16.0, 144.0));
        faces.extend(wall([900.0, 200.0], 30.0, 170.0, 16.0, 144.0));
        for f in &mut faces {
            f.map.shift = [37.0, 11.0];
        }
        let mut plates = block([0.0, 600.0, 0.0], [300.0, 700.0, 8.0], 0.0, [0.0; 3], "BRICK/A");
        plates.extend(block([500.0, 600.0, 0.0], [700.0, 680.0, 8.0], 20.0, [600.0, 640.0, 0.0], "BRICK/A"));
        faces.extend(plates);
        let (faces, _, maps, _) = laid(&faces);
        // the fronts facing one way: one picture, in line or not
        for k in [1, 2] {
            assert_eq!((maps[NY].u, maps[NY].v, maps[NY].shift), (maps[6 * k + NY].u, maps[6 * k + NY].v, maps[6 * k + NY].shift), "{k}");
        }
        // rows at one height on every wall
        let v0 = texel(&maps[NY], [0.0, 0.0, 50.0])[1];
        for (i, (f, m)) in faces.iter().zip(&maps).enumerate().take(24) {
            if is_wall(f) {
                let p = [f.poly[0][0], f.poly[0][1], 50.0];
                assert!((texel(m, p)[1] - v0).abs() < 1e-6, "{i}");
            }
        }
        // the two plates' tops: one picture
        assert!((0..3).all(|k| (maps[24 + TOP].u[k] - maps[30 + TOP].u[k]).abs() < 1e-9));
        let p = [550.0, 650.0, 8.0];
        assert!(meets(&maps[24 + TOP], &maps[30 + TOP], p, 512.0));
    }

    #[test]
    fn a_block_beside_the_laid_ones_hides_what_it_covers_and_is_not_laid() {
        // the second wall of an L is not laid, only there
        let l = ell(12.0, 300.0, 160.0);
        let (all, solids) = own_solids(&l);
        let mine: Vec<Piece> = all[..6].to_vec();
        let (maps, seams) = sync(&mine, &solids, &|_| Some(0.25));
        assert_eq!(maps.len(), 6);
        // the end against the other wall takes no part: the ring of the first wall closes on its free end
        for s in &seams {
            assert!(s.a[0] > 290.0, "{s:?}");
        }
        let near: Vec<Vec<usize>> = vec![(0..solids.len()).collect(); 6];
        assert!(sight(&mine, &solids, &near)[NX] < SHOWN);
    }

    #[test]
    fn leaning_walls_run_round_their_corner_with_their_rows() {
        // an L of two walls leaning back 8°, as a retaining wall does
        let mut faces = ell(16.0, 300.0, 160.0);
        let lean = |p: V3, axis: V3, at: V3| add(at, turn(sub(p, at), axis, 8f64.to_radians()));
        for (k, f) in faces.iter_mut().enumerate() {
            let (axis, at) = if k < 6 { ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]) } else { ([0.0, -1.0, 0.0], [0.0, 0.0, 0.0]) };
            for p in &mut f.poly {
                *p = lean(*p, axis, at);
            }
            f.n = turn(f.n, axis, 8f64.to_radians());
        }
        assert_unbroken("leaning", &faces);
    }

    #[test]
    fn one_block_lays_as_before() {
        // a cube, a plate, a wedge, a turned block: no stretch, upright walls, the picture running on over
        // every edge but where a ring of four sides closes
        let mut wedge = boxed([0.0, 0.0, 0.0], [256.0, 192.0, 128.0], 0.0, "STONE/A");
        for p in &mut wedge[TOP].poly {
            if p[1] > 100.0 {
                p[2] = 32.0;
            }
        }
        wedge[TOP].n = unit(cross(sub(wedge[TOP].poly[1], wedge[TOP].poly[0]), sub(wedge[TOP].poly[2], wedge[TOP].poly[0])));
        for p in &mut wedge[PY].poly {
            if p[2] > 100.0 {
                p[2] = 32.0;
            }
        }
        for faces in [boxed([0.0; 3], [256.0; 3], 0.0, "A"), boxed([0.0; 3], [512.0, 256.0, 8.0], 0.0, "A"), wedge, boxed([0.0; 3], [300.0, 64.0, 200.0], 37.0, "A")] {
            let maps = wrap_with(&faces, &|_| Some(0.25));
            let mut runs_on = 0;
            for i in 0..faces.len() {
                assert!(!stretched(maps[i].u, maps[i].v, faces[i].n));
                for j in i + 1..faces.len() {
                    let Some((p, e, l)) = shared_edge(&faces[i].poly, &faces[j].poly) else { continue };
                    if apart(&maps[i], &maps[j], p, 512.0) < 0.01 && apart(&maps[i], &maps[j], add(p, mul(e, l)), 512.0) < 0.01 {
                        runs_on += 1;
                    }
                }
            }
            assert!(runs_on >= 5, "{runs_on}");
        }
    }

    /// A block standing on the outline `foot` (anticlockwise from above) from `z0` to `z1`: top, bottom, sides.
    fn prism(foot: &[[f64; 2]], z0: f64, z1: f64, mat: &str) -> Vec<Piece> {
        let block = BLOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let at = |p: [f64; 2], z: f64| [p[0], p[1], z];
        let mut out = vec![
            (vec![0.0, 0.0, 1.0], foot.iter().map(|p| at(*p, z1)).collect::<Vec<V3>>()),
            (vec![0.0, 0.0, -1.0], foot.iter().rev().map(|p| at(*p, z0)).collect()),
        ];
        for k in 0..foot.len() {
            let (p, q) = (foot[k], foot[(k + 1) % foot.len()]);
            let n = unit([q[1] - p[1], p[0] - q[0], 0.0]);
            out.push((n.to_vec(), vec![at(p, z0), at(q, z0), at(q, z1), at(p, z1)]));
        }
        out.into_iter()
            .map(|(n, poly)| {
                let n = [n[0], n[1], n[2]];
                Piece { poly, n, map: world(n), tex: (1024, 1024), group: mat.into(), lead: false, block }
            })
            .collect()
    }

    #[test]
    fn an_eight_sided_tower_with_mitred_parapets_runs_round_walls_and_tops() {
        let ring = |r: f64, k: usize| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / 8.0;
            [r * a.cos(), r * a.sin()]
        };
        let mut faces = Vec::new();
        for k in 0..8 {
            // each parapet block cut on the lines halving the turn, the next one against it
            faces.extend(prism(&[ring(320.0, k), ring(320.0, k + 1), ring(288.0, k + 1), ring(288.0, k)], 0.0, 72.0, "STONE/T"));
        }
        let seams = assert_unbroken("tower", &faces);
        assert!(seams.len() <= 2, "{seams:?}");
        let (faces, _, maps, _) = laid(&faces);
        // the tops run along their own wall and meet on every cut but where their ring closes: the rows all
        // along it, the picture itself at one corner, from where the two parts go apart only by the slant
        let mut open = 0;
        for k in 0..8 {
            let (i, j) = (6 * k + TOP, 6 * ((k + 1) % 8) + TOP);
            assert!(square_to(maps[i].u, long_edge(&faces[i].poly)) || square_to(maps[i].v, long_edge(&faces[i].poly)), "{k}");
            let (p, q) = (ring(320.0, k + 1), ring(288.0, k + 1));
            let off = |t: f64, a: usize| {
                let x = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t, 72.0];
                let d = texel(&maps[i], x)[a] - texel(&maps[j], x)[a];
                (d - (d / 1024.0).round() * 1024.0).abs()
            };
            let worst = [0.0, 0.5, 1.0].iter().map(|&t| off(t, 1)).fold(off(0.0, 0).min(off(1.0, 0)), f64::max);
            if worst > SEAM {
                open += 1;
            }
        }
        assert!(open <= 1, "{open}");
    }

    #[test]
    fn a_column_with_a_cap_wider_than_it_keeps_every_standing_face_upright_in_rows() {
        // a shaft with its corners cut off and a low cap overhanging it, picked whole, a 1024 picture
        let c = 16.0;
        let shaft = [[c, 0.0], [128.0 - c, 0.0], [128.0, c], [128.0, 128.0 - c], [128.0 - c, 128.0], [c, 128.0], [0.0, 128.0 - c], [0.0, c]];
        let mut faces = prism(&shaft, 0.0, 400.0, "STONE/C");
        faces.extend(prism(&[[-24.0, -24.0], [152.0, -24.0], [152.0, 152.0], [-24.0, 152.0]], 400.0, 440.0, "STONE/C"));
        // laid before every way: some turned on their side
        for (k, f) in faces.iter_mut().enumerate() {
            if k % 3 == 0 {
                (f.map.u, f.map.v) = (f.map.v, f.map.u);
            }
        }
        assert_unbroken("column", &faces);
        let (faces, _, maps, _) = laid(&faces);
        let mut v = None;
        for (f, m) in faces.iter().zip(&maps) {
            if f.n[2].abs() < 0.5 {
                assert!(tilt(m, f.n) < 1.0, "{f:?} {m:?}");
                let p = [f.poly[0][0], f.poly[0][1], 420.0];
                let x = texel(m, p)[1];
                assert!((x - *v.get_or_insert(x)).abs() < 1e-6, "rows {f:?}");
            }
        }
    }

    #[test]
    fn picked_faces_alone_take_part_and_their_blocks_still_hide() {
        // only the fronts and ends of an L are laid; the hidden end stays out, the rest runs on
        let (all, solids) = own_solids(&ell(12.0, 300.0, 160.0));
        let pick: Vec<Piece> = all.iter().filter(|f| f.n[2].abs() < 0.5).cloned().collect();
        let (maps, _) = sync(&pick, &solids, &|_| Some(0.25));
        let (n, bad) = unbroken(&pick, &solids, &maps, &[]);
        assert!(n > 0);
        assert!(bad.len() <= 1, "{bad:?}");
    }

    #[test]
    fn a_face_fitted_to_its_size_while_syncing_passes_its_scale_to_nobody() {
        // a material marked «to the face's size» put on one wall: the picture once across 320 × 96
        let mut faces = wall([0.0, 0.0], 0.0, 320.0, 16.0, 96.0);
        faces.extend(wall([320.0, 0.0], 0.0, 200.0, 16.0, 96.0));
        let (laid0, _, _, _) = laid(&faces);
        let front = NY;
        let tex = faces[front].tex;
        faces[front].map.scale = [320.0 / tex.0 as f64, 96.0 / tex.1 as f64];
        faces[front].lead = true;
        assert!(fitted(&faces[front]));
        let (laid, _, maps, _) = laid(&faces);
        assert_eq!(laid.len(), laid0.len());
        assert!(maps.iter().all(|m| m.scale[0].abs() == m.scale[1].abs()), "{maps:?}");
    }

    /// A block given by its faces' outlines, each normal taken from its outline and turned to face as `out`.
    fn faced(polys: &[(V3, &[V3])], mat: &str) -> Vec<Piece> {
        let block = BLOCKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        polys
            .iter()
            .map(|(out, poly)| {
                let n = unit(cross(sub(poly[1], poly[0]), sub(poly[2], poly[0])));
                let n = if dot(n, *out) < 0.0 { mul(n, -1.0) } else { n };
                Piece { poly: poly.to_vec(), n, map: world(n), tex: (1024, 1024), group: mat.into(), lead: false, block }
            })
            .collect()
    }

    /// A box `lo`..`hi` as a block that only hides.
    fn cover(lo: V3, hi: V3) -> Solid {
        let planes = (0..3).flat_map(|k| {
            let mut n = [0.0; 3];
            n[k] = 1.0;
            [(n, hi[k]), (mul(n, -1.0), -lo[k])]
        });
        Solid { planes: planes.collect(), lo, hi }
    }

    #[test]
    fn a_low_sloping_cap_meeting_its_end_on_a_sloping_edge_stands_upright() {
        // a kerb 7 wide and 40 high whose top falls away in two slopes; its back stands against a wall
        let faces = faced(
            &[
                ([-1.0, 0.0, 1.0], &[[-2446.0, -714.0, 58.0], [-2440.0, -538.0, 67.0], [-2440.01, -536.0, 66.98], [-2446.0, -536.0, 58.0]]),
                ([-1.0, 0.0, 1.0], &[[-2440.0, -538.0, 67.0], [-2446.0, -714.0, 58.0], [-2446.0, -715.0, 57.99], [-2438.99, -715.0, 67.0]]),
                ([-1.0, 0.0, 0.0], &[[-2446.0, -715.0, 18.0], [-2446.0, -715.0, 57.99], [-2446.0, -714.0, 58.0], [-2446.0, -536.0, 58.0], [-2446.0, -536.0, 18.0]]),
                ([0.0, -1.0, 0.0], &[[-2438.99, -715.0, 18.0], [-2438.99, -715.0, 67.0], [-2446.0, -715.0, 57.99], [-2446.0, -715.0, 18.0]]),
                ([0.0, 1.0, 0.0], &[[-2446.0, -536.0, 18.0], [-2446.0, -536.0, 58.0], [-2440.01, -536.0, 66.98], [-2440.01, -536.0, 18.0]]),
                ([1.0, 0.0, 0.0], &[[-2440.01, -536.0, 18.0], [-2440.01, -536.0, 66.98], [-2440.0, -538.0, 67.0], [-2438.99, -715.0, 67.0], [-2438.99, -715.0, 18.0]]),
                ([0.0, 0.0, -1.0], &[[-2438.99, -715.0, 18.0], [-2446.0, -715.0, 18.0], [-2446.0, -536.0, 18.0], [-2440.01, -536.0, 18.0]]),
            ],
            "BRICK/K",
        );
        let (faces, mut solids) = own_solids(&faces);
        solids.push(cover([-2439.0, -715.0, 18.0], [-2427.0, -537.0, 164.0]));
        let (maps, _) = sync(&faces, &solids, &|_| Some(0.125));
        for (k, (f, m)) in faces.iter().zip(&maps).enumerate() {
            if unit(f.n)[2].abs() < LEVEL {
                assert!(tilt(m, f.n) < 1.0, "{k}: {}", tilt(m, f.n));
            }
        }
    }

    #[test]
    fn turned_blocks_meeting_on_their_middle_line_run_round_the_ends_that_show_a_sliver() {
        // eight blocks 128 long and 24 thick, each turned 10° from the last, their middle lines end to end: on the
        // inside the ends run into the next block, on the outside they part by a crack two units wide
        let (len, t, h, step) = (128.0, 24.0, 160.0, 10.0);
        let mut faces = Vec::new();
        let mut at = [0.0, 0.0, 0.0];
        for k in 0..8 {
            let deg = step * k as f64;
            let mut b = boxed([0.0, -t / 2.0, 0.0], [len, t / 2.0, h], deg, "BRICK/A");
            for f in &mut b {
                for p in &mut f.poly {
                    *p = add(*p, at);
                }
            }
            faces.extend(b);
            at = add(at, turn([len, 0.0, 0.0], [0.0, 0.0, 1.0], deg.to_radians()));
        }
        let (faces, _, maps, _) = laid(&faces);
        for k in 0..7 {
            // the outer side of this block and its end into the crack, and the same at the next block's start
            for (i, j, corner) in [(6 * k + NY, 6 * k + PX, [len, -t / 2.0]), (6 * (k + 1) + NY, 6 * (k + 1) + NX, [0.0, -t / 2.0])] {
                let deg = step * (i / 6) as f64;
                let base = faces[6 * (i / 6) + NX].poly[0];
                let c = add(sub(base, turn([0.0, -t / 2.0, 0.0], [0.0, 0.0, 1.0], deg.to_radians())), turn([corner[0], corner[1], 0.0], [0.0, 0.0, 1.0], deg.to_radians()));
                for z in [10.0, 80.0, 150.0] {
                    let p = [c[0], c[1], z];
                    assert!(apart(&maps[i], &maps[j], p, 1024.0) < SEAM, "{k} {i} {j} at {p:?}: {}", apart(&maps[i], &maps[j], p, 1024.0));
                }
            }
        }
    }

    #[test]
    fn blocks_apart_in_a_line_close_each_its_own_ring_and_share_their_fronts() {
        // four blocks 128 × 32 with gaps of 64 between them: a ring of 320 units each, no ring through the gaps
        let mut faces = Vec::new();
        for x in [0.0, 192.0, 384.0, 576.0] {
            faces.extend(wall([x, 0.0], 0.0, 128.0, 32.0, 128.0));
        }
        let (faces, _, maps, seams) = laid(&faces);
        assert_eq!(seams.len(), 4, "{seams:?}");
        // each one on an end of a block, none in the gaps
        for s in &seams {
            let x = s.a[0].rem_euclid(192.0);
            assert!(x < 0.5 || (x - 128.0).abs() < 0.5, "{s:?}");
        }
        // the fronts: one wall cut in four, the picture running on through the gaps
        for k in 1..4 {
            let (a, b) = (&maps[NY], &maps[6 * k + NY]);
            let p = faces[6 * k + NY].poly[0];
            assert!(apart(a, b, p, 1024.0) < SEAM, "{k}");
        }
    }

    #[test]
    fn mitred_tops_run_along_their_outer_walls_and_meet_with_their_rows() {
        let ring = |r: f64, k: usize| {
            let a = std::f64::consts::TAU * (k as f64 + 0.5) / 8.0;
            [r * a.cos(), r * a.sin()]
        };
        let mut faces = Vec::new();
        for k in 0..8 {
            faces.extend(prism(&[ring(415.6, k), ring(415.6, k + 1), ring(363.7, k + 1), ring(363.7, k)], 0.0, 256.0, "STONE/T"));
        }
        let (_, _, maps, _) = laid(&faces);
        // prism faces: top, bottom, then the sides over the outline's edges: the outer wall first
        for k in 0..8 {
            let (top, outer) = (6 * k, 6 * k + 2);
            for p in [ring(415.6, k), ring(415.6, k + 1)] {
                let p = [p[0], p[1], 256.0];
                assert!(apart(&maps[top], &maps[outer], p, 1024.0) < SEAM, "{k} at {p:?}: {}", apart(&maps[top], &maps[outer], p, 1024.0));
            }
            // on the cut to the next top: the rows meet all along, the picture runs on at the outer corner
            let next = 6 * ((k + 1) % 8);
            let (o, i) = (ring(415.6, k + 1), ring(363.7, k + 1));
            let d = |p: [f64; 2]| {
                let (x, y) = (texel(&maps[top], [p[0], p[1], 256.0]), texel(&maps[next], [p[0], p[1], 256.0]));
                [(x[0] - y[0]) - ((x[0] - y[0]) / 1024.0).round() * 1024.0, (x[1] - y[1]) - ((x[1] - y[1]) / 1024.0).round() * 1024.0]
            };
            assert!(d(o)[0].abs() < SEAM && d(o)[1].abs() < SEAM, "{k}: {:?}", d(o));
            assert!(d(i)[1].abs() < SEAM, "{k}: {:?}", d(i));
        }
    }
}
