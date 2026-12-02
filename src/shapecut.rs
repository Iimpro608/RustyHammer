//! «Вырезать форму»: an outline drawn on any face of a block (a ready shape or points of one's own) cut
//! through the block along that face's normal, or the block cut down to what lies inside it.
//!
//! The block is cut by planes that contain the face normal, so every piece is the block clipped to a convex
//! cell of the face's plane. The cells come from a triangulation of the outline (and of the block's
//! silhouette round it, for a hole) whose triangles are joined while they stay strictly convex. No cell gets
//! a corner that is not a corner of the outline or of the silhouette, so every corner of a piece is a corner
//! of the pieces beside it: vbsp has no t-junction to patch on the faces the player sees.

use crate::brush::{self, V3};
use crate::brushedit;
use crate::build::geom::V2;

type Kv = Vec<(String, String)>;

const EPS: f64 = 1e-6;
/// Room left between the outline and the edge of the face, Source units.
pub const MARGIN: f64 = 2.0;
/// Smallest outline either way.
pub const MIN_SIZE: f64 = 4.0;
/// More pieces than this is no longer one block to handle.
pub const MAX_PIECES: usize = 64;
/// Corners of a drawn outline.
pub const MAX_POINTS: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    #[default]
    Circle,
    Rect,
    Arch,
    Polygon,
    Points,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Circle, Kind::Rect, Kind::Arch, Kind::Polygon, Kind::Points];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Circle => "circle",
            Kind::Rect => "rect",
            Kind::Arch => "arch",
            Kind::Polygon => "polygon",
            Kind::Points => "points",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Circle => "Круг",
            Kind::Rect => "Прямоугольник",
            Kind::Arch => "Арка",
            Kind::Polygon => "Многоугольник",
            Kind::Points => "По точкам",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// A hole right through the block.
    Hole,
    /// Only what lies inside the outline is left.
    Keep,
}

impl Outcome {
    pub fn code(self) -> &'static str {
        match self {
            Outcome::Hole => "hole",
            Outcome::Keep => "keep",
        }
    }

    pub fn from_code(s: &str) -> Option<Outcome> {
        match s {
            "hole" => Some(Outcome::Hole),
            "keep" => Some(Outcome::Keep),
            _ => None,
        }
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}
fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn turn(a: V2, b: V2, c: V2) -> f64 {
    cross2(sub2(b, a), sub2(c, b))
}

pub fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// The plane of one face of a block in two coordinates. On a face square to an axis, u and v are world axes
/// (x and y on a top or bottom, the level axis and z on a side), so a point on the grid there is a point on
/// the world grid. On a slanted face v runs up the slope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub n: V3,
    pub u: V3,
    pub v: V3,
    /// Where the face lies along `n`.
    pub w: f64,
}

impl Plane {
    pub fn new(n: V3, w: f64) -> Plane {
        let n = norm(n);
        let a = [n[0].abs(), n[1].abs(), n[2].abs()];
        let (u, v) = if a[2] > 1.0 - 1e-9 {
            ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
        } else if a[0] > 1.0 - 1e-9 {
            ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0])
        } else if a[1] > 1.0 - 1e-9 {
            ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0])
        } else {
            let up = if a[2] > 0.95 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
            let k = dot(up, n);
            let v = norm([up[0] - n[0] * k, up[1] - n[1] * k, up[2] - n[2] * k]);
            (norm(cross(v, n)), v)
        };
        Plane { n, u, v, w }
    }

    pub fn uv(&self, p: V3) -> V2 {
        [dot(self.u, p), dot(self.v, p)]
    }

    pub fn at(&self, q: V2, w: f64) -> V3 {
        let (u, v, n) = (self.u, self.v, self.n);
        [u[0] * q[0] + v[0] * q[1] + n[0] * w, u[1] * q[0] + v[1] * q[1] + n[1] * w, u[2] * q[0] + v[2] * q[1] + n[2] * w]
    }

    /// Whether the face is square to a world axis.
    pub fn square(&self) -> bool {
        self.n.iter().any(|x| x.abs() > 1.0 - 1e-9)
    }
}

/// Without repeated corners and without corners in the middle of a straight edge.
pub fn tidy(pts: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = Vec::with_capacity(pts.len());
    for q in pts {
        if p.last().is_none_or(|l| (l[0] - q[0]).abs() > 1e-3 || (l[1] - q[1]).abs() > 1e-3) {
            p.push(*q);
        }
    }
    while p.len() > 1 && (p[0][0] - p[p.len() - 1][0]).abs() <= 1e-3 && (p[0][1] - p[p.len() - 1][1]).abs() <= 1e-3 {
        p.pop();
    }
    loop {
        let n = p.len();
        if n < 3 {
            return p;
        }
        let Some(i) = (0..n).find(|i| turn(p[(i + n - 1) % n], p[*i], p[(i + 1) % n]).abs() < 1e-6) else { return p };
        p.remove(i);
    }
}

/// A ready outline round `c`, `p` being where the pointer is: a circle (its radius is the distance), a
/// rectangle or an arch (`p` is a corner of its box), a regular polygon. Counter-clockwise, corners rounded to
/// whole units. `sides` is the smoothness of a circle and an arch, the number of sides of a polygon.
pub fn ready(kind: Kind, c: V2, p: V2, sides: u32) -> Option<Vec<V2>> {
    let d = [(p[0] - c[0]).abs(), (p[1] - c[1]).abs()];
    let out = match kind {
        Kind::Circle => {
            let r = d[0].hypot(d[1]).round();
            crate::cutout::outline(crate::cutout::Shape::Circle, [c[0] - r, c[1] - r], [c[0] + r, c[1] + r], sides.max(8))?
        }
        Kind::Rect => {
            let (lo, hi) = ([c[0] - d[0], c[1] - d[1]], [c[0] + d[0], c[1] + d[1]]);
            if hi[0] - lo[0] < MIN_SIZE || hi[1] - lo[1] < MIN_SIZE {
                return None;
            }
            vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
        }
        Kind::Arch => crate::cutout::outline(crate::cutout::Shape::Arch, [c[0] - d[0], c[1] - d[1]], [c[0] + d[0], c[1] + d[1]], sides.max(8))?,
        Kind::Polygon => {
            let r = d[0].hypot(d[1]);
            let n = sides.clamp(3, 32);
            if r * 2.0 < MIN_SIZE {
                return None;
            }
            let pts: Vec<V2> = (0..n)
                .map(|k| {
                    let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * k as f64 / n as f64;
                    [(c[0] + r * a.cos()).round(), (c[1] + r * a.sin()).round()]
                })
                .collect();
            let p = tidy(&pts);
            if p.len() < 3 || (0..p.len()).any(|i| turn(p[i], p[(i + 1) % p.len()], p[(i + 2) % p.len()]) <= EPS) {
                return None;
            }
            p
        }
        Kind::Points => return None,
    };
    Some(out)
}

fn seg_cross(a: V2, b: V2, c: V2, d: V2) -> bool {
    let (d1, d2) = (turn(a, b, c), turn(a, b, d));
    let (d3, d4) = (turn(c, d, a), turn(c, d, b));
    ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS)) && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS))
}

/// The point lies on the segment between its ends (not at them).
fn on_seg(p: V2, a: V2, b: V2) -> bool {
    let e = sub2(b, a);
    let l2 = e[0] * e[0] + e[1] * e[1];
    if l2 < 1e-12 {
        return false;
    }
    let t = ((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1]) / l2;
    let dist = cross2(e, sub2(p, a)).abs() / l2.sqrt();
    t > 1e-9 && t < 1.0 - 1e-9 && dist < 1e-6
}

/// A drawn outline made fit to cut: counter-clockwise, no repeated corners, no edge crossing another.
pub fn drawn(points: &[V2]) -> Result<Vec<V2>, String> {
    let mut p = tidy(points);
    if p.len() < 3 {
        return Err("Нужно хотя бы три точки, не на одной прямой".into());
    }
    if p.len() > MAX_POINTS {
        return Err(format!("Слишком много точек: не больше {MAX_POINTS}"));
    }
    let n = p.len();
    for i in 0..n {
        for j in i + 1..n {
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            if seg_cross(a, b, c, d) {
                return Err("Линии контура пересекаются — обойдите форму по краю, не перекрещивая".into());
            }
        }
        for j in 0..n {
            if j != i && j != (i + 1) % n && on_seg(p[j], p[i], p[(i + 1) % n]) {
                return Err("Точка легла на другую линию контура — поставьте её чуть в стороне".into());
            }
        }
    }
    if area(&p) < 0.0 {
        p.reverse();
    }
    let (lo, hi) = bbox(&p);
    if hi[0] - lo[0] < MIN_SIZE || hi[1] - lo[1] < MIN_SIZE || area(&p) < MIN_SIZE * MIN_SIZE / 2.0 {
        return Err(format!("Форма слишком мала: нужно хотя бы {MIN_SIZE:.0} ед. в ширину и в высоту"));
    }
    Ok(p)
}

pub fn bbox(p: &[V2]) -> (V2, V2) {
    let lo = [p.iter().map(|q| q[0]).fold(f64::MAX, f64::min), p.iter().map(|q| q[1]).fold(f64::MAX, f64::min)];
    let hi = [p.iter().map(|q| q[0]).fold(f64::MIN, f64::max), p.iter().map(|q| q[1]).fold(f64::MIN, f64::max)];
    (lo, hi)
}

/// Convex cells over points `pts`: index lists, counter-clockwise.
#[derive(Clone, Debug)]
pub struct Split {
    pub pts: Vec<V2>,
    pub cells: Vec<Vec<usize>>,
    /// The outer boundary, counter-clockwise, as indices.
    pub outer: Vec<usize>,
    /// The hole's boundary, counter-clockwise, as indices (empty without one).
    pub hole: Vec<usize>,
}

impl Split {
    pub fn cell(&self, k: usize) -> Vec<V2> {
        self.cells[k].iter().map(|i| self.pts[*i]).collect()
    }

    fn ring_edge(ring: &[usize], a: usize, b: usize) -> bool {
        let n = ring.len();
        (0..n).any(|i| (ring[i] == a && ring[(i + 1) % n] == b) || (ring[i] == b && ring[(i + 1) % n] == a))
    }

    pub fn on_outer(&self, a: usize, b: usize) -> bool {
        Self::ring_edge(&self.outer, a, b)
    }

    pub fn on_hole(&self, a: usize, b: usize) -> bool {
        Self::ring_edge(&self.hole, a, b)
    }

    /// Corners of a cell lying inside an edge of another: none when the cells meet corner to corner.
    pub fn t_junctions(&self) -> usize {
        let mut n = 0;
        for c in &self.cells {
            for &i in c {
                for d in &self.cells {
                    let m = d.len();
                    for k in 0..m {
                        let (a, b) = (d[k], d[(k + 1) % m]);
                        if a != i && b != i && on_seg(self.pts[i], self.pts[a], self.pts[b]) {
                            n += 1;
                        }
                    }
                }
            }
        }
        n
    }
}

fn in_tri(p: V2, a: V2, b: V2, c: V2) -> bool {
    // closed: a point on an edge blocks the ear too, or a corner would end up inside a diagonal
    turn(a, b, p) >= -EPS && turn(b, c, p) >= -EPS && turn(c, a, p) >= -EPS
}

/// Ear clipping of a simple counter-clockwise polygon given by indices (an index may come twice where a
/// bridge to a hole runs). Each step takes the ear whose smallest angle is largest, which keeps slivers out.
fn triangulate(pts: &[V2], poly: &[usize]) -> Option<Vec<[usize; 3]>> {
    let mut p = poly.to_vec();
    let mut out = Vec::new();
    while p.len() > 3 {
        let n = p.len();
        let mut best: Option<(usize, f64)> = None;
        for i in 0..n {
            let (ia, ib, ic) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            if turn(a, b, c) <= EPS {
                continue;
            }
            if p.iter().any(|&j| j != ia && j != ib && j != ic && in_tri(pts[j], a, b, c)) {
                continue;
            }
            let ang = |x: V2, y: V2, z: V2| {
                let (u, v) = (sub2(x, y), sub2(z, y));
                cross2(u, v).abs().atan2(u[0] * v[0] + u[1] * v[1])
            };
            let q = ang(c, a, b).min(ang(a, b, c)).min(ang(b, c, a));
            if best.is_none_or(|bst| q > bst.1) {
                best = Some((i, q));
            }
        }
        let (i, _) = best?;
        let n = p.len();
        out.push([p[(i + n - 1) % n], p[i], p[(i + 1) % n]]);
        p.remove(i);
    }
    if p.len() == 3 {
        if turn(pts[p[0]], pts[p[1]], pts[p[2]]) <= EPS {
            return None;
        }
        out.push([p[0], p[1], p[2]]);
    }
    Some(out)
}

fn strictly_convex(pts: &[V2], c: &[usize]) -> bool {
    let n = c.len();
    let mut seen = std::collections::HashSet::new();
    n >= 3 && c.iter().all(|i| seen.insert(*i)) && (0..n).all(|i| turn(pts[c[i]], pts[c[(i + 1) % n]], pts[c[(i + 2) % n]]) > 1e-6)
}

/// Triangles joined two by two across a diagonal while the union stays strictly convex (a corner flattened
/// to a straight angle would sit inside a neighbour's edge). Long diagonals go first.
fn join(pts: &[V2], tris: Vec<[usize; 3]>) -> Vec<Vec<usize>> {
    let mut cells: Vec<Vec<usize>> = tris.into_iter().map(|t| t.to_vec()).collect();
    loop {
        let mut cands: Vec<(f64, usize, usize, usize, usize)> = Vec::new();
        for i in 0..cells.len() {
            for j in i + 1..cells.len() {
                let (p, q) = (&cells[i], &cells[j]);
                for k in 0..p.len() {
                    let (a, b) = (p[k], p[(k + 1) % p.len()]);
                    if let Some(m) = (0..q.len()).find(|&m| q[m] == b && q[(m + 1) % q.len()] == a) {
                        let l = sub2(pts[a], pts[b]);
                        cands.push((l[0].hypot(l[1]), i, j, k, m));
                    }
                }
            }
        }
        cands.sort_by(|x, y| y.0.total_cmp(&x.0));
        let mut done = false;
        for (_, i, j, k, m) in cands {
            let (p, q) = (&cells[i], &cells[j]);
            // p from b round to a, then q's corners between a and b
            let np = p.len();
            let nq = q.len();
            let mut merged: Vec<usize> = (0..np).map(|s| p[(k + 1 + s) % np]).collect();
            merged.extend((0..nq - 2).map(|s| q[(m + 2 + s) % nq]));
            if strictly_convex(pts, &merged) {
                cells[i] = merged;
                cells.remove(j);
                done = true;
                break;
            }
        }
        if !done {
            return cells;
        }
    }
}

/// The region inside `poly` (counter-clockwise, simple) in strictly convex cells.
pub fn split_poly(poly: &[V2]) -> Option<Split> {
    let pts = poly.to_vec();
    let idx: Vec<usize> = (0..pts.len()).collect();
    let tris = triangulate(&pts, &idx)?;
    let cells = join(&pts, tris);
    Some(Split { pts, cells, outer: idx, hole: Vec::new() })
}

/// Where the ray from `c` along `dir` leaves the convex outline `s`: the edge and the point.
fn exit(s: &[V2], c: V2, dir: V2) -> Option<(usize, f64, V2)> {
    let m = s.len();
    let mut best: Option<(usize, f64, f64)> = None;
    for i in 0..m {
        let (p, q) = (s[i], s[(i + 1) % m]);
        let e = sub2(q, p);
        let den = cross2(dir, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let w = sub2(p, c);
        let t = cross2(w, e) / den;
        let u = cross2(w, dir) / den;
        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|b| t < b.1) {
            best = Some((i, t, u.clamp(0.0, 1.0)));
        }
    }
    best.map(|(i, t, u)| (i, u, [c[0] + dir[0] * t, c[1] + dir[1] * t]))
}

/// A convex hole in a convex outline, one cell per edge of the hole: from every corner of the hole a joint
/// runs straight out (halfway between the normals of its two edges) to the outline, landing on a whole unit
/// where the outline's edge allows it. No cell is a sliver, which vbsp would cut up into extra triangles
/// (BSP lump 39), and every cell meets its neighbours corner to corner. None when the joints would cross or
/// a cell would not stay strictly convex.
pub fn split_radial(outer: &[V2], hole: &[V2]) -> Option<Split> {
    let (no, nh) = (outer.len(), hole.len());
    if nh < 3 || (0..nh).any(|i| turn(hole[i], hole[(i + 1) % nh], hole[(i + 2) % nh]) <= EPS) {
        return None;
    }
    let unit = |v: V2| {
        let l = v[0].hypot(v[1]);
        [v[0] / l, v[1] / l]
    };
    // landings as (edge, place along it, point)
    let mut lands: Vec<(usize, f64, V2)> = Vec::with_capacity(nh);
    for k in 0..nh {
        let (p, c, n) = (hole[(k + nh - 1) % nh], hole[k], hole[(k + 1) % nh]);
        let (a, b) = (unit(sub2(c, p)), unit(sub2(n, c)));
        // outward normals of a counter-clockwise outline point right
        let dir = unit([a[1] + b[1], -a[0] - b[0]]);
        let (e, _, q) = exit(outer, c, dir)?;
        let (s0, s1) = (outer[e], outer[(e + 1) % no]);
        let r = [q[0].round(), q[1].round()];
        let len = sub2(s1, s0);
        let on = cross2(len, sub2(r, s0)).abs() / len[0].hypot(len[1]) < 1e-9;
        let q = if on { r } else { q };
        let u = ((q[0] - s0[0]) * len[0] + (q[1] - s0[1]) * len[1]) / (len[0] * len[0] + len[1] * len[1]);
        if !(-1e-9..=1.0 + 1e-9).contains(&u) {
            return None;
        }
        lands.push((e, u.clamp(0.0, 1.0), q));
    }
    // a landing on a corner is that corner; the ring of the outline gets the others in order
    let pos = |e: usize, u: f64| if u >= 1.0 - 1e-9 { ((e + 1) % no) as f64 } else { e as f64 + u };
    let mut ring: Vec<(f64, V2)> = outer.iter().enumerate().map(|(i, p)| (i as f64, *p)).collect();
    for (e, u, q) in &lands {
        let t = pos(*e, *u);
        if !ring.iter().any(|(s, _)| (s - t).abs() < 1e-9) {
            ring.push((t, *q));
        }
    }
    ring.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut pts: Vec<V2> = ring.iter().map(|r| r.1).collect();
    let nr = pts.len();
    pts.extend_from_slice(hole);
    let land_idx: Vec<usize> = lands.iter().map(|(e, u, _)| ring.iter().position(|(s, _)| (s - pos(*e, *u)).abs() < 1e-9).unwrap()).collect();
    // the joints must go round the outline in the hole's order, each landing on its own point
    for k in 0..nh {
        let (a, b) = (land_idx[k], land_idx[(k + 1) % nh]);
        if a == b {
            return None;
        }
    }
    let steps: usize = (0..nh).map(|k| (land_idx[(k + 1) % nh] + nr - land_idx[k]) % nr).sum();
    if steps != nr {
        return None;
    }
    let mut cells = Vec::with_capacity(nh);
    for k in 0..nh {
        let (la, lb) = (land_idx[k], land_idx[(k + 1) % nh]);
        let mut c = vec![nr + (k + 1) % nh, nr + k];
        let mut i = la;
        loop {
            c.push(i);
            if i == lb {
                break;
            }
            i = (i + 1) % nr;
        }
        if !strictly_convex(&pts, &c) {
            return None;
        }
        cells.push(c);
    }
    let s = Split { pts, cells, outer: (0..nr).collect(), hole: (nr..nr + nh).collect() };
    let got: f64 = (0..s.cells.len()).map(|k| area(&s.cell(k))).sum();
    ((got - (area(outer) - area(hole))).abs() < 1e-6 && s.t_junctions() == 0).then_some(s)
}

/// The region inside `outer` and outside `hole` (both counter-clockwise, the hole wholly inside) in strictly
/// convex cells. A convex hole gets a joint straight out of every corner; any other is triangulated, several
/// bridges from the hole to the outline tried, and the fewest cells win.
pub fn split_ring(outer: &[V2], hole: &[V2]) -> Option<Split> {
    if let Some(s) = split_radial(outer, hole) {
        return Some(s);
    }
    let mut pts = outer.to_vec();
    pts.extend_from_slice(hole);
    let no = outer.len();
    let nh = hole.len();
    let o_idx: Vec<usize> = (0..no).collect();
    let h_idx: Vec<usize> = (no..no + nh).collect();
    let edges: Vec<(usize, usize)> = (0..no).map(|i| (i, (i + 1) % no)).chain((0..nh).map(|i| (no + i, no + (i + 1) % nh))).collect();
    let inside_hole = |p: V2| {
        // even-odd test against the hole
        let mut c = false;
        for i in 0..nh {
            let (a, b) = (hole[i], hole[(i + 1) % nh]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
        c
    };
    let mut bridges: Vec<(f64, usize, usize)> = Vec::new();
    for &h in &h_idx {
        for &o in &o_idx {
            let (a, b) = (pts[h], pts[o]);
            if edges.iter().any(|&(x, y)| x != h && y != h && x != o && y != o && (seg_cross(a, b, pts[x], pts[y]) || on_seg(pts[x], a, b) || on_seg(pts[y], a, b))) {
                continue;
            }
            if pts.iter().enumerate().any(|(k, p)| k != h && k != o && on_seg(*p, a, b)) {
                continue;
            }
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            if inside_hole(mid) {
                continue;
            }
            // the bridge leaves the hole on its outer side at h
            let hp = pts[no + (h - no + nh - 1) % nh];
            let hn = pts[no + (h - no + 1) % nh];
            let into = |d: V2| {
                // inside the hole's corner at h when it lies left of both edges (a convex hole corner)
                let l1 = cross2(sub2(pts[h], hp), d) > EPS;
                let l2 = cross2(sub2(hn, pts[h]), d) > EPS;
                if turn(hp, pts[h], hn) > 0.0 { l1 && l2 } else { l1 || l2 }
            };
            if into(sub2(b, a)) {
                continue;
            }
            let l = sub2(a, b);
            bridges.push((l[0].hypot(l[1]), h, o));
        }
    }
    bridges.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut best: Option<Split> = None;
    for &(_, h, o) in bridges.iter().take(12) {
        // round the outline from o, over the bridge, round the hole the other way from h, and back
        let mut poly: Vec<usize> = (0..no).map(|s| (o + s) % no).collect();
        poly.push(o);
        let hs = h - no;
        poly.extend((0..nh).map(|s| no + (hs + nh - s) % nh));
        poly.push(h);
        let Some(tris) = triangulate(&pts, &poly) else { continue };
        let cells = join(&pts, tris);
        if best.as_ref().is_none_or(|b| cells.len() < b.cells.len()) {
            best = Some(Split { pts: pts.clone(), cells, outer: o_idx.clone(), hole: h_idx.clone() });
        }
    }
    best
}

/// Faces of a brush text.
fn faces(text: &str) -> Option<Vec<brush::Face>> {
    let s = brushedit::parse(text)?;
    Some(brush::solid_faces(&s).0)
}

/// Counter-clockwise convex hull.
fn hull(mut pts: Vec<V2>) -> Vec<V2> {
    let snap = |x: f64| if (x - x.round()).abs() < 1e-3 { x.round() } else { (x * 1e6).round() / 1e6 };
    for p in pts.iter_mut() {
        *p = [snap(p[0]), snap(p[1])];
    }
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<V2> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 1e-9 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<V2> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 1e-9 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The face of `text` facing `n`, as a plane and its outline in that plane.
pub fn face_of(text: &str, n: V3) -> Option<(Plane, Vec<V2>)> {
    if brushedit::has_disp(text) {
        return None;
    }
    let fs = faces(text)?;
    let f = fs.iter().find(|f| dot(f.normal, n) > 1.0 - 1e-6 && f.verts.len() >= 3)?;
    let pl = Plane::new(f.normal, dot(f.normal, f.verts[0]));
    let mut poly: Vec<V2> = f.verts.iter().map(|v| pl.uv(*v)).collect();
    if area(&poly) < 0.0 {
        poly.reverse();
    }
    Some((pl, poly))
}

/// The look of a new face: `like`'s material with texture axes lined up with the world.
fn look(like: &Kv, normal: V3, nodraw: bool, plane: String, id: u64) -> Kv {
    let get = |k: &str| like.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let (u, v) = crate::reshape::world_axes(normal, &get("uaxis"), &get("vaxis"));
    let mut kv: Kv = like.iter().filter(|(k, _)| k != "dispinfo").cloned().collect();
    for (k, val) in kv.iter_mut() {
        match k.as_str() {
            "id" => *val = id.to_string(),
            "plane" => *val = plane.clone(),
            "uaxis" => *val = u.clone(),
            "vaxis" => *val = v.clone(),
            "rotation" => *val = "0".into(),
            "material" if nodraw => *val = "TOOLS/TOOLSNODRAW".into(),
            _ => {}
        }
    }
    for key in ["id", "plane"] {
        if !kv.iter().any(|(k, _)| k == key) {
            kv.push((key.into(), if key == "id" { id.to_string() } else { plane.clone() }));
        }
    }
    kv
}

/// The plane through the face-plane line `a`–`b`, along the normal, facing `out` (2D) away from the cell.
fn plane_text(pl: &Plane, a: V2, b: V2) -> (String, V3) {
    let e = sub2(b, a);
    let m = [e[1], -e[0]];
    let normal = norm([m[0] * pl.u[0] + m[1] * pl.v[0], m[0] * pl.u[1] + m[1] * pl.v[1], m[0] * pl.u[2] + m[1] * pl.v[2]]);
    // the same three points for the edge from either side, so neighbours written to a thousandth share one
    // plane exactly; only the order (the facing) differs
    let (first, second) = if (a[0], a[1]) < (b[0], b[1]) { (a, b) } else { (b, a) };
    let p1 = pl.at(first, pl.w);
    let mut p2 = pl.at(second, pl.w);
    let mut p3 = pl.at(first, pl.w - 64.0);
    // Source's outward normal is (p3 - p1) x (p2 - p1)
    let s = |x: V3, y: V3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    if dot(cross(s(p3, p1), s(p2, p1)), normal) < 0.0 {
        std::mem::swap(&mut p2, &mut p3);
    }
    let num = crate::reshape::num;
    let t = [p1, p2, p3].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
    (t, normal)
}

/// The block clipped to one cell. Edges on `skip` add no side (the block's own sides bound it there), edges
/// in `seen` get a drawn side in `like`'s material, the rest a nodraw joint.
fn clip_cell(text: &str, pl: &Plane, s: &Split, k: usize, seen: &dyn Fn(usize, usize) -> bool, skip: &dyn Fn(usize, usize) -> bool, like: &Kv, fresh: &mut dyn FnMut() -> u64) -> Option<String> {
    let c = &s.cells[k];
    let n = c.len();
    let mut t = text.to_string();
    for i in 0..n {
        let (a, b) = (c[i], c[(i + 1) % n]);
        if skip(a, b) {
            continue;
        }
        let (plane, normal) = plane_text(pl, s.pts[a], s.pts[b]);
        let kv = look(like, normal, !seen(a, b), plane, fresh());
        t = crate::reshape::with_extra_side(&t, kv)?;
    }
    Some(t)
}

/// What a cut gives: the new pieces, and the block's whole volume against the pieces', for a check.
#[derive(Debug)]
pub struct Cut {
    pub pieces: Vec<String>,
    /// Pieces of the whole block (outside and inside), cubic units; equals `whole` when nothing is lost.
    pub sum: f64,
    pub whole: f64,
}

/// `text` cut by `outline` (counter-clockwise, in the plane of its face facing `n`), along `n`.
pub fn cut(text: &str, n: V3, outline: &[V2], outcome: Outcome, fresh: &mut dyn FnMut() -> u64) -> Result<Cut, String> {
    let (pl, face) = face_of(text, n).ok_or("Выберите грань обычного блока (не рельефа)")?;
    let fs = faces(text).ok_or("Этот блок не прочитать")?;
    let sides = brushedit::side_kvs(text);
    let m = face.len();
    for q in outline {
        for i in 0..m {
            let (a, b) = (face[i], face[(i + 1) % m]);
            let e = sub2(b, a);
            if cross2(e, sub2(*q, a)) / e[0].hypot(e[1]) < MARGIN - 1e-6 {
                return Err(format!("Форма должна целиком лежать на грани, хотя бы в {MARGIN:.0} ед. от её края"));
            }
        }
    }
    let silhouette = hull(fs.iter().flat_map(|f| f.verts.iter().map(|v| pl.uv(*v))).collect());
    // the reveal takes the block's side material: the side most square to the face, never a tool texture
    let drawn = |kv: &Kv| kv.iter().any(|(k, v)| k == "material" && !v.to_ascii_uppercase().starts_with("TOOLS/"));
    let like = fs
        .iter()
        .filter_map(|f| sides.get(f.side_index).filter(|kv| drawn(kv)).map(|kv| (dot(f.normal, pl.n).abs(), kv)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|x| x.1.clone())
        .or_else(|| sides.first().cloned())
        .ok_or("У блока нет граней")?;
    let inner = split_poly(outline).ok_or("Такую форму не разрезать на выпуклые куски — упростите контур")?;
    let whole = crate::reshape::volume(text).unwrap_or(0.0);
    let mut inside = Vec::new();
    for k in 0..inner.cells.len() {
        let seen = |a: usize, b: usize| inner.on_outer(a, b);
        let t = clip_cell(text, &pl, &inner, k, &seen, &|_, _| false, &like, fresh).ok_or("Кусок внутри формы не сложился")?;
        inside.push(t);
    }
    if inner.t_junctions() > 0 {
        return Err("Куски сошлись бы не угол в угол — упростите контур".into());
    }
    // the ring round the outline is cut for a hole, and for the other outcome only to check the volume
    let mut outside = Vec::new();
    let ring = split_ring(&silhouette, outline);
    if outcome == Outcome::Hole {
        let ring = ring.as_ref().ok_or("Вокруг такой формы блок не разрезать на выпуклые куски — упростите контур или отодвиньте его от края")?;
        if ring.t_junctions() > 0 {
            return Err("Куски сошлись бы не угол в угол — упростите контур".into());
        }
    }
    if let Some(ring) = &ring {
        for k in 0..ring.cells.len() {
            let seen = |a: usize, b: usize| ring.on_hole(a, b);
            let skip = |a: usize, b: usize| ring.on_outer(a, b);
            match clip_cell(text, &pl, ring, k, &seen, &skip, &like, fresh) {
                Some(t) => outside.push(t),
                None if outcome == Outcome::Hole => return Err("Кусок вокруг формы не сложился".into()),
                None => {}
            }
        }
    }
    let vol = |v: &[String]| v.iter().map(|t| crate::reshape::volume(t).unwrap_or(0.0)).sum::<f64>();
    let sum = vol(&inside) + vol(&outside);
    let off = if ring.is_some() { (sum - whole).abs() } else { (vol(&inside) - whole).max(0.0) };
    // a slanted face writes its planes through points rounded to a thousandth: a little volume comes and goes
    let tol = if pl.square() { 0.05_f64.max(whole * 1e-6) } else { 0.5_f64.max(whole * 2e-5) };
    if off > tol {
        #[cfg(test)]
        eprintln!("sum {sum} whole {whole} inside {} outside {} ({} pieces)", vol(&inside), vol(&outside), outside.len());
        return Err("Куски не сложились обратно в блок — форма не вырезана".into());
    }
    let mut pieces = if outcome == Outcome::Hole { outside } else { inside };
    pieces.retain(|t| crate::reshape::volume(t).is_some_and(|v| v > 0.5));
    if pieces.is_empty() {
        return Err("От блока ничего не осталось бы".into());
    }
    if pieces.len() > MAX_PIECES {
        return Err(format!("Вышло бы {} кусков (можно до {MAX_PIECES}) — возьмите гладкость меньше или проще форму", pieces.len()));
    }
    if pieces.iter().any(|t| crate::reshape::thickness(t) < 1.0 - 1e-6) {
        return Err("У края остался бы кусок тоньше единицы — отодвиньте форму от края или сделайте её другого размера".into());
    }
    crate::cutout::stagger(&mut pieces);
    Ok(Cut { pieces, sum, whole })
}

/// The outline of a plain hole `size` across round `c`: a circle, a square, or an arch (a half circle on a
/// rectangle, as high as it is wide). `sides` is the circle's (0: enough to look round at that size).
pub fn hole_outline(kind: Kind, c: V2, size: f64, sides: u32) -> Option<Vec<V2>> {
    let h = (size / 2.0).round();
    if h * 2.0 < MIN_SIZE {
        return None;
    }
    let (lo, hi) = ([c[0] - h, c[1] - h], [c[0] + h, c[1] + h]);
    match kind {
        Kind::Rect => Some(vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]),
        Kind::Arch => crate::cutout::outline(crate::cutout::Shape::Arch, lo, hi, sides),
        _ => crate::cutout::outline(crate::cutout::Shape::Circle, lo, hi, sides),
    }
}

/// How deep the block is under its face facing `n`.
pub fn depth_of(text: &str, n: V3) -> Option<f64> {
    let (pl, _) = face_of(text, n)?;
    let back = crate::reshape::corners(text).iter().map(|p| dot(pl.n, *p)).fold(f64::MAX, f64::min);
    Some(pl.w - back)
}

/// `text` with nodraw on its side facing `n` at `w`.
fn nodraw_facing(text: &str, n: V3, w: f64) -> String {
    let Some(fs) = faces(text) else { return text.to_string() };
    match fs.iter().find(|f| f.verts.len() >= 3 && dot(f.normal, n) > 1.0 - 1e-6 && (dot(f.normal, f.verts[0]) - w).abs() < 0.01) {
        Some(f) => brushedit::set_side(text, f.side_index, &[("material", "TOOLS/TOOLSNODRAW".to_string())]),
        None => text.to_string(),
    }
}

/// A hole `depth` deep into the face facing `n`: the block is split at that depth into a slab in front, which
/// gets the hole right through it, and the rest behind, whose face inside the outline is the bottom of the
/// hole. A depth that leaves less than a unit behind goes right through.
pub fn cut_to_depth(text: &str, n: V3, outline: &[V2], depth: f64, fresh: &mut dyn FnMut() -> u64) -> Result<Cut, String> {
    let (pl, _) = face_of(text, n).ok_or("Выберите грань обычного блока (не рельефа)")?;
    let thick = depth_of(text, n).unwrap_or(0.0);
    if depth >= thick - 1.0 {
        return cut(text, n, outline, Outcome::Hole, fresh);
    }
    if depth < 1.0 {
        return Err("Глубина меньше единицы".into());
    }
    let w = pl.w - depth;
    let cp = crate::freecut::three_points(pl.at([0.0, 0.0], w), pl.at([64.0, 0.0], w), pl.at([0.0, 64.0], w)).ok_or("Глубина не сложилась")?;
    let (l, r) = crate::freecut::split(text, &cp, fresh)?;
    let (front, back) = if dot(cp.n, pl.n) > 0.0 { (l, r) } else { (r, l) };
    let (Some(front), Some(back)) = (front, back) else { return Err("Глубина больше блока".into()) };
    if let Some(f) = crate::freecut::fault(&back).or(crate::freecut::fault(&front)) {
        return Err(format!("Так не выйдет: {f}"));
    }
    // the side between the slabs is covered on both sides: nodraw on the front slab's
    let front = nodraw_facing(&front, [-pl.n[0], -pl.n[1], -pl.n[2]], -w);
    let c = cut(&front, n, outline, Outcome::Hole, fresh)?;
    let mut pieces = c.pieces;
    // the slab behind is cut along the same cells, so its corners meet the front pieces' corner to corner:
    // round the hole its face is covered (nodraw), inside the outline it is the drawn bottom
    let ring = cut(&back, n, outline, Outcome::Hole, fresh)?;
    pieces.extend(ring.pieces.iter().map(|t| nodraw_facing(t, pl.n, w)));
    pieces.extend(cut(&back, n, outline, Outcome::Keep, fresh)?.pieces);
    if pieces.len() > MAX_PIECES {
        return Err(format!("Вышло бы {} кусков (можно до {MAX_PIECES}) — возьмите меньше граней у круга", pieces.len()));
    }
    crate::cutout::stagger(&mut pieces);
    let whole = crate::reshape::volume(text).unwrap_or(0.0);
    let sum: f64 = pieces.iter().map(|t| crate::reshape::volume(t).unwrap_or(0.0)).sum();
    let want = whole - area(outline) * depth;
    let tol = if pl.square() { 0.05_f64.max(whole * 1e-6) } else { 0.5_f64.max(whole * 2e-5) };
    if (sum - want).abs() > tol {
        return Err("Куски не сложились обратно в блок — отверстие не вырезано".into());
    }
    Ok(Cut { pieces, sum, whole })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3, n: &mut u64) -> String {
        brushedit::box_solid(lo, hi, "BRICK/BRICKWALL001A", || {
            *n += 1;
            *n
        })
    }

    fn inside(text: &str, p: V3) -> bool {
        let fs = faces(text).unwrap();
        fs.iter().all(|f| dot(f.normal, p) - dot(f.normal, f.verts[0]) < -1e-6)
    }

    fn in_poly(p: V2, poly: &[V2]) -> bool {
        let n = poly.len();
        let mut c = false;
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
        c
    }

    /// Drawn faces of every piece: (piece, corners, normal, material, uaxis).
    fn drawn_faces(pieces: &[String]) -> Vec<(usize, Vec<V3>, V3, String, String)> {
        let mut out = Vec::new();
        for (k, t) in pieces.iter().enumerate() {
            let fs = faces(t).unwrap();
            let kvs = brushedit::side_kvs(t);
            for f in fs {
                let kv = &kvs[f.side_index];
                let get = |key: &str| kv.iter().find(|(kk, _)| kk == key).map(|(_, v)| v.clone()).unwrap_or_default();
                if get("material").to_ascii_uppercase().starts_with("TOOLS/") {
                    continue;
                }
                out.push((k, f.verts.clone(), f.normal, get("material"), get("uaxis")));
            }
        }
        out
    }

    fn seg3(p: V3, a: V3, b: V3) -> bool {
        let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let l2 = dot(e, e);
        let t = dot([p[0] - a[0], p[1] - a[1], p[2] - a[2]], e) / l2;
        if !(1e-6..=1.0 - 1e-6).contains(&t) {
            return false;
        }
        let q = [a[0] + e[0] * t - p[0], a[1] + e[1] * t - p[1], a[2] + e[2] * t - p[2]];
        dot(q, q).sqrt() < 1e-3
    }

    /// Corners of a piece inside an edge of a drawn face of another piece, and pairs of coplanar drawn faces
    /// of one texinfo sharing an edge (vbsp would merge them).
    fn seams(pieces: &[String]) -> (usize, usize) {
        let fs = drawn_faces(pieces);
        let corners: Vec<(usize, V3)> = pieces.iter().enumerate().flat_map(|(k, t)| crate::reshape::corners(t).into_iter().map(move |c| (k, c))).collect();
        let mut tj = 0;
        for (k, verts, _, _, _) in &fs {
            let m = verts.len();
            for i in 0..m {
                let (a, b) = (verts[i], verts[(i + 1) % m]);
                tj += corners.iter().filter(|(j, c)| j != k && seg3(*c, a, b)).count();
            }
        }
        let mut merge = 0;
        for x in 0..fs.len() {
            for y in x + 1..fs.len() {
                let (a, b) = (&fs[x], &fs[y]);
                if a.0 != b.0 && a.3 == b.3 && a.4 == b.4 && dot(a.2, b.2) > 1.0 - 1e-9 && (dot(a.2, a.1[0]) - dot(b.2, b.1[0])).abs() < 1e-3 && crate::build::geom::share_edge(&a.1, &b.1) {
                    merge += 1;
                }
            }
        }
        (tj, merge)
    }

    fn convex_ok(pieces: &[String]) {
        for t in pieces {
            let fs = faces(t).unwrap();
            let cs = crate::reshape::corners(t);
            assert!(fs.len() >= 4);
            for f in &fs {
                let d = dot(f.normal, f.verts[0]);
                assert!(cs.iter().all(|c| dot(f.normal, *c) - d < 1e-3), "a piece is not convex");
            }
        }
    }

    fn check_split(s: &Split, want_area: f64) {
        for k in 0..s.cells.len() {
            let c = s.cell(k);
            assert!(area(&c) > 0.0);
            let n = c.len();
            assert!((0..n).all(|i| turn(c[i], c[(i + 1) % n], c[(i + 2) % n]) > 1e-6), "cell {k} not strictly convex");
        }
        let got: f64 = (0..s.cells.len()).map(|k| area(&s.cell(k))).sum();
        assert!((got - want_area).abs() < 1e-6, "cells cover {got}, want {want_area}");
        assert_eq!(s.t_junctions(), 0);
    }

    #[test]
    fn a_circle_hole_splits_into_convex_cells_corner_to_corner() {
        let rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 192.0], [0.0, 192.0]];
        for sides in [8u32, 12, 16, 24, 32] {
            let hole = ready(Kind::Circle, [128.0, 96.0], [176.0, 96.0], sides).unwrap();
            let s = split_ring(&rect, &hole).unwrap();
            check_split(&s, area(&rect) - area(&hole));
            // each cell can hold only one edge of the hole: the fewest is one per edge
            assert!(s.cells.len() <= hole.len() + 4, "{sides}: {} cells for {} edges", s.cells.len(), hole.len());
        }
        // off to one side
        let hole = ready(Kind::Circle, [40.0, 40.0], [64.0, 40.0], 16).unwrap();
        let s = split_ring(&rect, &hole).unwrap();
        check_split(&s, area(&rect) - area(&hole));
    }

    #[test]
    fn a_free_outline_that_is_not_convex_splits_too() {
        let l = drawn(&[[32.0, 32.0], [160.0, 32.0], [160.0, 64.0], [64.0, 64.0], [64.0, 160.0], [32.0, 160.0]]).unwrap();
        let s = split_poly(&l).unwrap();
        check_split(&s, area(&l));
        assert_eq!(s.cells.len(), 2);
        let rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 192.0], [0.0, 192.0]];
        let s = split_ring(&rect, &l).unwrap();
        check_split(&s, area(&rect) - area(&l));
        // a star
        let star: Vec<V2> = (0..10)
            .map(|k| {
                let r = if k % 2 == 0 { 80.0 } else { 32.0 };
                let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * k as f64 / 10.0;
                [(128.0 + r * a.cos()).round(), (96.0 + r * a.sin()).round()]
            })
            .collect();
        let star = drawn(&star).unwrap();
        check_split(&split_poly(&star).unwrap(), area(&star));
        let rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]];
        check_split(&split_ring(&rect, &star).unwrap(), area(&rect) - area(&star));
        assert!(drawn(&[[0.0, 0.0], [64.0, 64.0], [64.0, 0.0], [0.0, 64.0]]).is_err(), "a bow tie crosses itself");
    }

    /// The block minus the hole, sampled: every point outside the hole's prism in exactly one piece, none in it.
    fn sampled(pieces: &[String], lo: V3, hi: V3, keep: &dyn Fn(V3) -> bool) {
        let mut bad = 0;
        let steps = 23;
        for i in 0..steps {
            for j in 0..steps {
                for k in 0..7 {
                    let p = [
                        lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.37) / steps as f64,
                        lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.41) / steps as f64,
                        lo[2] + (hi[2] - lo[2]) * (k as f64 + 0.29) / 7.0,
                    ];
                    let n = pieces.iter().filter(|t| inside(t, p)).count();
                    if n != usize::from(keep(p)) {
                        bad += 1;
                    }
                }
            }
        }
        assert_eq!(bad, 0, "sampled points in the wrong number of pieces");
    }

    #[test]
    fn holes_through_a_block_from_any_side() {
        let mut id = 0;
        let (lo, hi) = ([0.0, 0.0, 0.0], [256.0, 32.0, 192.0]);
        let wall = boxed(lo, hi, &mut id);
        let (lo2, hi2) = ([0.0, 0.0, 0.0], [256.0, 256.0, 16.0]);
        let floor = boxed(lo2, hi2, &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        // the front (-y), a circle: u = x, v = z
        let n = [0.0, -1.0, 0.0];
        let hole = ready(Kind::Circle, [128.0, 96.0], [176.0, 96.0], 16).unwrap();
        let c = cut(&wall, n, &hole, Outcome::Hole, &mut fresh).unwrap();
        convex_ok(&c.pieces);
        assert!((c.sum - c.whole).abs() < 0.05);
        let removed = area(&hole) * 32.0;
        let got: f64 = c.pieces.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
        assert!((got - (c.whole - removed)).abs() < 0.05, "volume {got}");
        sampled(&c.pieces, lo, hi, &|p| !in_poly([p[0], p[2]], &hole));
        let (tj, merge) = seams(&c.pieces);
        assert_eq!((tj, merge), (0, 0), "t-junctions and merging pairs on a circle hole");
        // the top (+z): u = x, v = y, an L by points through the slab of a floor
        let l = drawn(&[[32.0, 32.0], [160.0, 32.0], [160.0, 64.0], [64.0, 64.0], [64.0, 160.0], [32.0, 160.0]]).unwrap();
        let c = cut(&floor, [0.0, 0.0, 1.0], &l, Outcome::Hole, &mut fresh).unwrap();
        convex_ok(&c.pieces);
        sampled(&c.pieces, lo2, hi2, &|p| !in_poly([p[0], p[1]], &l));
        assert_eq!(seams(&c.pieces), (0, 0));
        // keep only the L
        let c = cut(&floor, [0.0, 0.0, 1.0], &l, Outcome::Keep, &mut fresh).unwrap();
        assert_eq!(c.pieces.len(), 2);
        sampled(&c.pieces, lo2, hi2, &|p| in_poly([p[0], p[1]], &l));
        assert_eq!(seams(&c.pieces), (0, 0));
        // an end face (+x): u = y, v = z
        let hole = ready(Kind::Rect, [16.0, 96.0], [24.0, 120.0], 0).unwrap();
        let c = cut(&wall, [1.0, 0.0, 0.0], &hole, Outcome::Hole, &mut fresh).unwrap();
        convex_ok(&c.pieces);
        sampled(&c.pieces, lo, hi, &|p| !in_poly([p[1], p[2]], &hole));
        assert_eq!(seams(&c.pieces), (0, 0));
        // off the face
        let far = ready(Kind::Circle, [250.0, 96.0], [270.0, 96.0], 8).unwrap();
        assert!(cut(&wall, n, &far, Outcome::Hole, &mut fresh).is_err());
    }

    #[test]
    fn a_slanted_face_takes_a_hole_too() {
        let mut id = 0;
        let mut fresh = || {
            id += 1;
            id
        };
        // a wedge: its top slopes from z 64 at x 0 to z 128 at x 256
        let pts = vec![[0.0, 0.0, 0.0], [256.0, 0.0, 0.0], [256.0, 256.0, 0.0], [0.0, 256.0, 0.0], [0.0, 0.0, 64.0], [256.0, 0.0, 128.0], [256.0, 256.0, 128.0], [0.0, 256.0, 64.0]];
        let wedge = crate::reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", &mut fresh).unwrap();
        let n = norm([-64.0, 0.0, 256.0]);
        let (pl, face) = face_of(&wedge, n).unwrap();
        let (flo, fhi) = bbox(&face);
        let c0 = [((flo[0] + fhi[0]) / 2.0).round(), ((flo[1] + fhi[1]) / 2.0).round()];
        let hole = ready(Kind::Circle, c0, [c0[0] + 40.0, c0[1]], 12).unwrap();
        let c = cut(&wedge, pl.n, &hole, Outcome::Hole, &mut fresh);
        if let Err(e) = &c {
            let inner = split_poly(&hole).unwrap();
            let fs = faces(&wedge).unwrap();
            let sil = hull(fs.iter().flat_map(|f| f.verts.iter().map(|v| pl.uv(*v))).collect());
            let ring = split_ring(&sil, &hole);
            panic!("{e}: face {face:?} sil {sil:?} inner {} ring {:?} hole {hole:?}", inner.cells.len(), ring.map(|r| r.cells.len()));
        }
        let c = c.unwrap();
        convex_ok(&c.pieces);
        assert!((c.sum - c.whole).abs() < c.whole * 2e-5);
        assert_eq!(seams(&c.pieces).1, 0, "no merging pair on the slanted face");
    }

    #[test]
    fn plain_holes_round_square_arch_and_their_sides() {
        for size in [16.0, 64.0, 128.0, 256.0] {
            for kind in [Kind::Circle, Kind::Rect, Kind::Arch] {
                let o = hole_outline(kind, [512.0, 256.0], size, 0).unwrap();
                let (lo, hi) = bbox(&o);
                assert!((hi[0] - lo[0] - size).abs() < 1.0, "{kind:?} {size}: {lo:?}..{hi:?}");
                assert!(o.iter().all(|p| p[0].fract() == 0.0 && p[1].fract() == 0.0));
                assert!(area(&o) > 0.0);
            }
            // more sides for a bigger circle, by itself
            let n = hole_outline(Kind::Circle, [0.0, 0.0], size, 0).unwrap().len();
            assert!(n >= 8 && n <= 24, "{size}: {n}");
        }
        let small = hole_outline(Kind::Circle, [0.0, 0.0], 64.0, 0).unwrap().len();
        let big = hole_outline(Kind::Circle, [0.0, 0.0], 256.0, 0).unwrap().len();
        assert!(big > small);
        assert_eq!(hole_outline(Kind::Circle, [0.0, 0.0], 64.0, 24).unwrap().len(), 24);
        assert!(hole_outline(Kind::Circle, [0.0, 0.0], 2.0, 0).is_none());
    }

    #[test]
    fn a_hole_to_a_depth_leaves_a_bottom() {
        let mut id = 0;
        let (lo, hi) = ([0.0, 0.0, 0.0], [256.0, 64.0, 192.0]);
        let wall = boxed(lo, hi, &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        let n = [0.0, -1.0, 0.0];
        for kind in [Kind::Circle, Kind::Rect, Kind::Arch] {
            let hole = hole_outline(kind, [128.0, 96.0], 96.0, 0).unwrap();
            let c = cut_to_depth(&wall, n, &hole, 24.0, &mut fresh).unwrap();
            convex_ok(&c.pieces);
            let got: f64 = c.pieces.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
            let want = c.whole - area(&hole) * 24.0;
            assert!((got - want).abs() < 0.05, "{kind:?}: volume {got}, want {want}");
            // the hole goes 24 deep from the front (y = 0) and no further
            sampled(&c.pieces, lo, hi, &|p| !(in_poly([p[0], p[2]], &hole) && p[1] < 24.0));
            assert_eq!(seams(&c.pieces), (0, 0), "{kind:?}: seams");
            for t in &c.pieces {
                assert!(crate::freecut::fault(t).is_none(), "{kind:?}: {:?}", crate::freecut::fault(t));
            }
            // the bottom of the hole is drawn in the wall's material
            let bottom = drawn_faces(&c.pieces).into_iter().filter(|f| f.2[1] < -0.999 && (f.1[0][1] - 24.0).abs() < 1e-3).count();
            assert_eq!(bottom, 1, "{kind:?}: one drawn bottom");
            // every drawn face on the front keeps the wall's texture direction (shift a whole period apart)
            for f in drawn_faces(&c.pieces).into_iter().filter(|f| f.2[1] < -0.999 && f.1[0][1].abs() < 1e-3) {
                assert_eq!(f.3, "BRICK/BRICKWALL001A");
                assert!(f.4.starts_with("[1 0 0 "), "{}", f.4);
            }
        }
        // deeper than the wall: right through
        let hole = hole_outline(Kind::Circle, [128.0, 96.0], 64.0, 0).unwrap();
        let c = cut_to_depth(&wall, n, &hole, 64.0, &mut fresh).unwrap();
        sampled(&c.pieces, lo, hi, &|p| !in_poly([p[0], p[2]], &hole));
    }
}
