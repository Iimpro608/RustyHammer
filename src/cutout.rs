//! «Проём»: a hole of a chosen shape (rectangle, arch, circle, oval) cut right through a wall: a plain
//! block, several blocks standing in one line, or a wall made by «Строить».
//!
//! Every piece stays convex. The hole's outline is a convex polygon with whole-unit corners; a piece of
//! wall it crosses keeps what lies left and right of the hole, and between those, one column per edge of
//! the outline with what lies above (or below) that edge. Nothing is stored for a hole: the card finds it
//! again as the part of the wall's outline no piece covers, so a map saved and opened again keeps its
//! openings movable.

use std::collections::HashSet;

use crate::brush::{self, V3};
use crate::brushedit;
use crate::brushes::Brushes;
use crate::build::geom::{self, V2};
use crate::doc::SolidOwner;
use crate::editor::Editor;

const EPS: f64 = 0.01;
/// Narrowest strip of wall left beside or above a hole, Source units.
pub const MARGIN: f64 = 4.0;
/// Smallest hole either way.
pub const MIN_SIZE: f64 = 8.0;
/// More pieces than this is not one wall.
const MAX_PIECES: usize = 96;

type Kv = Vec<(String, String)>;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Shape {
    #[default]
    Rect,
    Arch,
    Circle,
    Oval,
}

impl Shape {
    pub const ALL: [Shape; 4] = [Shape::Rect, Shape::Arch, Shape::Circle, Shape::Oval];

    pub fn code(self) -> &'static str {
        match self {
            Shape::Rect => "rect",
            Shape::Arch => "arch",
            Shape::Circle => "circle",
            Shape::Oval => "oval",
        }
    }

    pub fn from_code(s: &str) -> Option<Shape> {
        Shape::ALL.into_iter().find(|x| x.code() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Shape::Rect => "Прямоугольник",
            Shape::Arch => "Арка",
            Shape::Circle => "Круг",
            Shape::Oval => "Овал",
        }
    }

    /// Whether the outline has a curve, and so a number of sides.
    pub fn round(self) -> bool {
        !matches!(self, Shape::Rect)
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

/// Sides of a full circle when none are asked for: the fewest (a multiple of 4, so the outline has a flat
/// top, bottom and sides) that keep every chord within 1.5 units of the true curve. A window 64 across
/// gets 12, one 128 across 16, a gate 256 across 24; a small one never fewer than 8.
pub fn auto_sides(rx: f64, ry: f64) -> u32 {
    let r = rx.max(ry).max(1.0);
    (8..=24).step_by(4).find(|n| r * (1.0 - (std::f64::consts::PI / *n as f64).cos()) <= 1.5).unwrap_or(24)
}

/// The hole's outline in the wall's own coordinates (u along the wall, v up), counter-clockwise, every
/// corner on whole units, filling the box `lo`..`hi`. An arch is a rectangle under a half ellipse as wide
/// as it; `sides` is that of the full circle (0: `auto_sides`). None when the box is under `MIN_SIZE`.
pub fn outline(shape: Shape, lo: V2, hi: V2, sides: u32) -> Option<Vec<V2>> {
    let (u0, v0, u1, v1) = (lo[0].min(hi[0]), lo[1].min(hi[1]), lo[0].max(hi[0]), lo[1].max(hi[1]));
    let (w, h) = (u1 - u0, v1 - v0);
    if w < MIN_SIZE - EPS || h < MIN_SIZE - EPS {
        return None;
    }
    let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
    let r = |x: f64| x.round();
    let mut n = if sides == 0 {
        match shape {
            Shape::Arch => auto_sides(w / 2.0, (w / 2.0).min(h)),
            _ => auto_sides(w / 2.0, h / 2.0),
        }
    } else {
        sides.clamp(8, 48) / 4 * 4
    };
    loop {
        let pts: Vec<V2> = match shape {
            Shape::Rect => vec![[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
            Shape::Circle | Shape::Oval => {
                // half a step round gives flat top, bottom and sides; pushed out so they lie on the box dragged
                let out = 1.0 / (std::f64::consts::PI / n as f64).cos();
                (0..n)
                    .map(|k| {
                        let a = std::f64::consts::TAU * (k as f64 + 0.5) / n as f64;
                        [r(cu + w / 2.0 * out * a.cos()), r(cv + h / 2.0 * out * a.sin())]
                    })
                    .collect()
            }
            Shape::Arch => {
                let (rx, ry) = (w / 2.0, (w / 2.0).min(h));
                let spring = v1 - ry;
                let m = n / 2;
                let mut p = vec![[u0, v0], [u1, v0]];
                p.extend((0..=m).map(|k| {
                    let a = std::f64::consts::PI * k as f64 / m as f64;
                    [r(cu + rx * a.cos()), r(spring + ry * a.sin())]
                }));
                p
            }
        };
        let p = tidy(&pts);
        if p.len() >= 3 && geom::is_convex_ccw(&p) && strictly_convex(&p) {
            return Some(p);
        }
        // rounding a small curve to whole units can dent it: fewer sides
        if !shape.round() || n <= 8 {
            return None;
        }
        n -= 4;
    }
}

/// Without repeated corners and without corners in the middle of a straight edge.
fn tidy(pts: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = Vec::with_capacity(pts.len());
    for q in pts {
        if p.last().is_none_or(|l| (l[0] - q[0]).abs() > EPS || (l[1] - q[1]).abs() > EPS) {
            p.push(*q);
        }
    }
    while p.len() > 1 && (p[0][0] - p[p.len() - 1][0]).abs() <= EPS && (p[0][1] - p[p.len() - 1][1]).abs() <= EPS {
        p.pop();
    }
    loop {
        let n = p.len();
        if n < 3 {
            return p;
        }
        let Some(i) = (0..n).find(|i| {
            let (a, b, c) = (p[(i + n - 1) % n], p[*i], p[(i + 1) % n]);
            cross2(sub2(b, a), sub2(c, b)).abs() < 1e-6
        }) else {
            return p;
        };
        p.remove(i);
    }
}

fn strictly_convex(p: &[V2]) -> bool {
    let n = p.len();
    (0..n).all(|i| cross2(sub2(p[(i + 1) % n], p[i]), sub2(p[(i + 2) % n], p[(i + 1) % n])) > 1e-6)
}

pub fn bbox2(p: &[V2]) -> (V2, V2) {
    let lo = [p.iter().map(|q| q[0]).fold(f64::MAX, f64::min), p.iter().map(|q| q[1]).fold(f64::MAX, f64::min)];
    let hi = [p.iter().map(|q| q[0]).fold(f64::MIN, f64::max), p.iter().map(|q| q[1]).fold(f64::MIN, f64::max)];
    (lo, hi)
}

fn area2(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// What an outline is, and its sides as `outline` takes them (0 for a rectangle).
pub fn classify(p: &[V2]) -> (Shape, u32) {
    let (lo, hi) = bbox2(p);
    let on = |a: f64, b: f64| (a - b).abs() < 0.5;
    let n = p.len();
    if n == 4 && p.iter().all(|q| (on(q[0], lo[0]) || on(q[0], hi[0])) && (on(q[1], lo[1]) || on(q[1], hi[1]))) {
        return (Shape::Rect, 0);
    }
    // a flat bottom as wide as the whole outline is an arch; an ellipse's bottom is one short edge
    let bottom: Vec<&V2> = p.iter().filter(|q| on(q[1], lo[1])).collect();
    if bottom.len() == 2 && bottom.iter().any(|q| on(q[0], lo[0])) && bottom.iter().any(|q| on(q[0], hi[0])) {
        let sides_up = p.iter().filter(|q| !on(q[1], lo[1]) && (on(q[0], lo[0]) || on(q[0], hi[0]))).count() == 2;
        let m = if sides_up { n - 3 } else { n - 1 };
        return (Shape::Arch, 2 * m as u32);
    }
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    (if (w - h).abs() <= 1.0 { Shape::Circle } else { Shape::Oval }, n as u32)
}

/// The wall's own coordinates. `n` is the outward normal of the face the hole is drawn on (level). A hole
/// goes through along `d`, a whole-unit direction as close to `n` as small numbers get (`n` itself on a
/// wall along an axis), so that its sides are planes through whole-unit points on a wall at any angle.
/// `t` runs along the wall square to `d` (+x or +y on a wall along an axis, so u is a world coordinate),
/// v is the height. Between `back` and `front` (along `n`) lies the wall's thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub n: V3,
    pub t: V3,
    pub d: V3,
    pub front: f64,
    pub back: f64,
}

/// Largest component of a hole's through direction: a wall whose normal is a whole-number direction up to
/// this gets it exactly; any other gets the nearest, off by well under a millionth of a turn.
const DIR_MAX: i64 = 1024;

/// The whole-number level direction nearest `n`: the smallest exact one when there is one.
fn whole_dir(n: V3) -> V3 {
    let (big, small, swap) = if n[0].abs() >= n[1].abs() { (n[0], n[1], false) } else { (n[1], n[0], true) };
    let r = small / big;
    let mut best = (1i64, r.round() as i64, f64::MAX);
    for q in 1..=DIR_MAX {
        let p = (r * q as f64).round() as i64;
        let err = (p as f64 / q as f64 - r).abs();
        if err < best.2 - 1e-15 {
            best = (q, p, err);
            if err < 1e-12 {
                break;
            }
        }
    }
    let k = big.signum();
    let (a, b) = ((best.0 as f64) * k, (best.1 as f64) * k);
    if swap { [b, a, 0.0] } else { [a, b, 0.0] }
}

const SKEW: &str = "Блок стоит под таким углом, что проём в нём вышел бы косым — поверните блок на ровный угол (например, кратный 5°) или сделайте его тоньше";

impl Frame {
    pub fn new(n: V3, front: f64, back: f64) -> Frame {
        let l = (n[0] * n[0] + n[1] * n[1]).sqrt().max(1e-12);
        let n = [n[0] / l, n[1] / l, 0.0];
        let d = whole_dir(n);
        let dl = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let mut t = [-d[1] / dl, d[0] / dl, 0.0];
        if t[0] < -1e-9 || (t[0].abs() <= 1e-9 && t[1] < 0.0) {
            t = [-t[0], -t[1], 0.0];
        }
        Frame { n, t, d, front, back }
    }

    fn dh(&self) -> V3 {
        let l = (self.d[0] * self.d[0] + self.d[1] * self.d[1]).sqrt();
        [self.d[0] / l, self.d[1] / l, 0.0]
    }

    pub fn uv(&self, p: V3) -> V2 {
        [dot(self.t, p), p[2]]
    }

    /// The point at `q` in the wall, `w` along the normal.
    pub fn at(&self, q: V2, w: f64) -> V3 {
        let dh = self.dh();
        let s = (w - q[0] * dot(self.n, self.t)) / dot(self.n, dh);
        [q[0] * self.t[0] + s * dh[0], q[0] * self.t[1] + s * dh[1], q[1]]
    }

    pub fn thick(&self) -> f64 {
        self.front - self.back
    }

    /// How far a hole runs through the wall: a little more than the thickness when `d` is not quite `n`.
    pub fn through(&self) -> f64 {
        self.thick() / dot(self.n, self.dh())
    }

    /// How far along the wall the hole at the back face is off the hole at the front.
    pub fn shift(&self) -> f64 {
        let dh = self.dh();
        self.thick() * cross(dh, self.n)[2].abs() / dot(dh, self.n)
    }

    /// Whole-unit points (x, y) round where `u` meets the middle of the wall, with their u.
    fn near(&self, u: f64, r: i64) -> impl Iterator<Item = (V3, f64)> + '_ {
        let c = self.at([u, 0.0], (self.front + self.back) / 2.0);
        let (cx, cy) = (c[0].round() as i64, c[1].round() as i64);
        (cx - r..=cx + r).flat_map(move |x| (cy - r..=cy + r).map(move |y| [x as f64, y as f64, 0.0])).map(move |p| (p, self.uv(p)[0]))
    }

    /// The u nearest `u` that a whole-unit point has: where a side of a hole can stand.
    pub fn snap_u(&self, u: f64) -> f64 {
        self.near(u, 8).min_by(|a, b| (a.1 - u).abs().total_cmp(&(b.1 - u).abs())).map_or(u, |x| x.1)
    }

    /// A whole-unit point at `q`: (x, y) on the line through the wall at u, z the height. None when there is none.
    pub fn lift(&self, q: V2) -> Option<V3> {
        if (q[1] - q[1].round()).abs() > 1e-6 {
            return None;
        }
        let c = self.at([q[0], 0.0], (self.front + self.back) / 2.0);
        let dist = |p: V3| (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2);
        let p = self
            .near(q[0], 10)
            .filter(|x| (x.1 - q[0]).abs() < 2e-3)
            .min_by(|a, b| (a.1 - q[0]).abs().total_cmp(&(b.1 - q[0]).abs()).then(dist(a.0).total_cmp(&dist(b.0))))?
            .0;
        Some([p[0], p[1], q[1].round()])
    }

    /// `hole` with every corner moved along the wall to where a whole-unit point is; None when that dents it
    /// or makes it too small.
    pub fn fit(&self, hole: &[V2]) -> Option<Vec<V2>> {
        let p = tidy(&hole.iter().map(|q| [self.snap_u(q[0]), q[1].round()]).collect::<Vec<_>>());
        if p.len() < 3 || !geom::is_convex_ccw(&p) || !strictly_convex(&p) {
            return None;
        }
        let (lo, hi) = bbox2(&p);
        (hi[0] - lo[0] >= MIN_SIZE - 0.5 && hi[1] - lo[1] >= MIN_SIZE - 0.5 && p.iter().all(|q| self.lift(*q).is_some())).then_some(p)
    }
}

const ANGLED: &str = "В косом блоке проём такой формы ровно не вырезать — сделайте его побольше или выберите меньше сторон";

fn faces(text: &str) -> Option<(Vec<brush::Face>, Vec<Option<brush::Plane>>)> {
    let s = brushedit::parse(text)?;
    Some(brush::solid_faces(&s))
}

/// The wall frame of a brush with `n` as the outward normal of one of its faces: it needs the face
/// opposite too. None for a face that is not upright.
pub fn frame_of(text: &str, n: V3) -> Option<Frame> {
    if n[2].abs() > 1e-4 || brushedit::has_disp(text) {
        return None;
    }
    let (fs, _) = faces(text)?;
    let front = fs.iter().find(|f| dot(f.normal, n) > 0.9999)?;
    let back = fs.iter().find(|f| dot(f.normal, n) < -0.9999)?;
    let f = Frame::new(front.normal, dot(front.normal, front.verts[0]), 0.0);
    let back = dot(f.n, back.verts[0]);
    let front = dot(f.n, front.verts[0]);
    (front - back >= 1.0).then_some(Frame { front, back, ..f })
}

/// Wall frames of a brush: one per pair of opposite upright faces, thinnest first.
pub fn frames(text: &str) -> Vec<Frame> {
    let Some((fs, _)) = faces(text) else { return Vec::new() };
    let mut out: Vec<Frame> = Vec::new();
    for f in fs.iter().filter(|f| f.normal[2].abs() <= 1e-4) {
        if out.iter().any(|g| dot(g.n, f.normal).abs() > 0.9999) {
            continue;
        }
        if let Some(g) = frame_of(text, f.normal) {
            out.push(g);
        }
    }
    out.sort_by(|a, b| a.thick().total_cmp(&b.thick()));
    out
}

/// Whether the brush lies in the frame's slab with a face on each of its planes.
fn in_slab(text: &str, f: &Frame) -> bool {
    let Some((fs, _)) = faces(text) else { return false };
    let on = |s: f64, d: f64| fs.iter().any(|x| dot(x.normal, f.n) * s > 0.9999 && (dot(f.n, x.verts[0]) - d).abs() < EPS);
    on(1.0, f.front) && on(-1.0, f.back) && fs.iter().all(|x| x.verts.iter().all(|v| dot(f.n, *v) > f.back - EPS && dot(f.n, *v) < f.front + EPS))
}

/// The brush cut through the middle of the slab, in (u, v), counter-clockwise.
pub fn section(text: &str, f: &Frame) -> Vec<V2> {
    let Some((fs, _)) = faces(text) else { return Vec::new() };
    let mid = (f.front + f.back) / 2.0;
    let mut pts: Vec<V2> = Vec::new();
    for x in &fs {
        let k = x.verts.len();
        for i in 0..k {
            let (a, b) = (x.verts[i], x.verts[(i + 1) % k]);
            let (sa, sb) = (dot(f.n, a) - mid, dot(f.n, b) - mid);
            if (sa < 0.0) != (sb < 0.0) && (sa - sb).abs() > 1e-12 {
                let s = sa / (sa - sb);
                pts.push(f.uv([a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s]));
            }
        }
    }
    hull2(pts)
}

/// Counter-clockwise convex hull, corners snapped to whole units when they are within a thousandth.
pub(crate) fn hull2(mut pts: Vec<V2>) -> Vec<V2> {
    // the same corner reached from different faces differs in the last digits; left so, a straight edge of
    // the outline can come out with a dent of a trillionth that drops one of its corners
    let snap = |x: f64| if (x - x.round()).abs() < 1e-3 { x.round() } else { (x * 1e6).round() / 1e6 };
    for p in pts.iter_mut() {
        *p = [snap(p[0]), snap(p[1])];
    }
    // the same corner reached from several faces differs in the last digits: one of them, before sorting
    let mut one: Vec<V2> = Vec::new();
    for p in pts {
        if !one.iter().any(|q| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6) {
            one.push(p);
        }
    }
    let mut pts = one;
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    if pts.len() < 3 {
        return pts;
    }
    let mut lower: Vec<V2> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross2(sub2(lower[lower.len() - 1], lower[lower.len() - 2]), sub2(*p, lower[lower.len() - 1])) <= 1e-9 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<V2> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross2(sub2(upper[upper.len() - 1], upper[upper.len() - 2]), sub2(*p, upper[upper.len() - 1])) <= 1e-9 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// The pieces of the wall `seed` belongs to in this frame: brushes of the same owner lying in the same
/// slab and joined to it, one by one. None past `MAX_PIECES`.
pub fn group(b: &Brushes, ed: &Editor, seed: u64, f: &Frame) -> Option<Vec<u64>> {
    let owner = b.info.get(&seed)?.owner.clone();
    // the box's extent along the normal, which must reach both planes
    let span = |lo: V3, hi: V3| {
        let (mut a, mut z) = (0.0, 0.0);
        for k in 0..3 {
            let (p, q) = (f.n[k] * lo[k], f.n[k] * hi[k]);
            a += p.min(q);
            z += p.max(q);
        }
        (a, z)
    };
    let cands: Vec<(u64, V3, V3)> = b
        .info
        .iter()
        .filter(|(_, i)| i.owner == owner && !i.geo.disp)
        .filter(|(_, i)| {
            let (a, z) = span(i.geo.lo, i.geo.hi);
            a < f.back + EPS && z > f.front - EPS
        })
        .filter(|(id, _)| ed.doc.solid(**id).is_some_and(|t| in_slab(t, f)))
        .map(|(id, i)| (*id, i.geo.lo, i.geo.hi))
        .collect();
    let touch = |p: &(u64, V3, V3), q: &(u64, V3, V3)| (0..3).all(|k| p.2[k] > q.1[k] - EPS && q.2[k] > p.1[k] - EPS);
    let start = cands.iter().position(|c| c.0 == seed)?;
    let mut inside = vec![false; cands.len()];
    inside[start] = true;
    let mut stack = vec![start];
    let mut out = Vec::new();
    while let Some(i) = stack.pop() {
        out.push(cands[i].0);
        if out.len() > MAX_PIECES {
            return None;
        }
        for j in 0..cands.len() {
            if !inside[j] && touch(&cands[i], &cands[j]) {
                // boxes touching at a corner of a diagonal wall may not share anything: the sections decide
                let (si, sj) = (section(ed.doc.solid(cands[i].0)?, f), section(ed.doc.solid(cands[j].0)?, f));
                if share(&si, &sj) {
                    inside[j] = true;
                    stack.push(j);
                }
            }
        }
    }
    out.sort_unstable();
    Some(out)
}

/// Two convex outlines overlap or touch along an edge.
fn share(a: &[V2], b: &[V2]) -> bool {
    if a.len() < 3 || b.len() < 3 {
        return false;
    }
    // grown by a hair, two pieces meeting edge to edge overlap
    let grow = |p: &[V2]| -> Vec<V2> {
        let c = [p.iter().map(|q| q[0]).sum::<f64>() / p.len() as f64, p.iter().map(|q| q[1]).sum::<f64>() / p.len() as f64];
        p.iter()
            .map(|q| {
                let d = sub2(*q, c);
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
                [q[0] + d[0] / l * 0.05, q[1] + d[1] / l * 0.05]
            })
            .collect()
    };
    geom::overlap_area(&grow(a), &grow(b)) > 1e-4
}

/// Parts of `hull` (counter-clockwise) no piece covers, each counter-clockwise. The boundary of the hull
/// minus the pieces: hull edges counted once, piece edges once the other way; a joint between two pieces
/// cancels, and so does a piece edge on the hull's outline. None when pieces overlap or what is left does
/// not close into loops.
fn uncovered(hull: &[V2], pieces: &[Vec<V2>]) -> Option<Vec<Vec<V2>>> {
    struct Line {
        dir: V2,
        off: f64,
        spans: Vec<(f64, f64, i32)>,
    }
    let mut lines: Vec<Line> = Vec::new();
    let mut add = |p: V2, q: V2, w: i32| {
        let d = sub2(q, p);
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if l < 1e-6 {
            return;
        }
        let mut dir = [d[0] / l, d[1] / l];
        let mut s = 1;
        if dir[0] < -1e-9 || (dir[0].abs() <= 1e-9 && dir[1] < 0.0) {
            dir = [-dir[0], -dir[1]];
            s = -1;
        }
        let off = cross2(dir, p);
        let (a, b) = (dir[0] * p[0] + dir[1] * p[1], dir[0] * q[0] + dir[1] * q[1]);
        let span = (a.min(b), a.max(b), w * s);
        match lines.iter_mut().find(|x| (x.dir[0] - dir[0]).abs() < 1e-6 && (x.dir[1] - dir[1]).abs() < 1e-6 && (x.off - off).abs() < 1e-3) {
            Some(x) => x.spans.push(span),
            None => lines.push(Line { dir, off, spans: vec![span] }),
        }
    };
    for (poly, w) in std::iter::once((hull, 1)).chain(pieces.iter().map(|p| (p.as_slice(), -1))) {
        let n = poly.len();
        for i in 0..n {
            add(poly[i], poly[(i + 1) % n], w);
        }
    }
    let mut segs: Vec<(V2, V2)> = Vec::new();
    for l in &lines {
        let mut xs: Vec<f64> = l.spans.iter().flat_map(|s| [s.0, s.1]).collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
        let at = |t: f64| [t * l.dir[0] - l.off * l.dir[1], t * l.dir[1] + l.off * l.dir[0]];
        for k in 0..xs.len().saturating_sub(1) {
            let m = (xs[k] + xs[k + 1]) / 2.0;
            let sum: i32 = l.spans.iter().filter(|s| s.0 < m && m < s.1).map(|s| s.2).sum();
            match sum {
                0 => {}
                1 => segs.push((at(xs[k]), at(xs[k + 1]))),
                -1 => segs.push((at(xs[k + 1]), at(xs[k]))),
                _ => return None,
            }
        }
    }
    let near = |a: V2, b: V2| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    let mut used = vec![false; segs.len()];
    let mut loops = Vec::new();
    for s in 0..segs.len() {
        if used[s] {
            continue;
        }
        used[s] = true;
        let mut lp = vec![segs[s].0];
        let mut end = segs[s].1;
        let start = segs[s].0;
        let mut guard = 0;
        while !near(end, start) {
            let next = (0..segs.len()).find(|j| !used[*j] && near(segs[*j].0, end))?;
            used[next] = true;
            lp.push(segs[next].0);
            end = segs[next].1;
            guard += 1;
            if guard > segs.len() {
                return None;
            }
        }
        let snap = |x: f64| if (x - x.round()).abs() < 1e-3 { x.round() } else { x };
        let lp: Vec<V2> = tidy(&lp.iter().map(|p| [snap(p[0]), snap(p[1])]).collect::<Vec<_>>());
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    Some(loops)
}

/// A wall with holes cut by «Проём» (or by «Вычесть» with any block).
#[derive(Clone, Debug)]
pub struct CutWall {
    pub ids: Vec<u64>,
    pub owner: SolidOwner,
    pub frame: Frame,
    /// Each hole's outline in (u, v), counter-clockwise, left to right.
    pub holes: Vec<Vec<V2>>,
    /// The wall's middle section, counter-clockwise.
    pub outline: Vec<V2>,
    pub bottom: f64,
    pub(crate) texts: Vec<String>,
    /// The whole wall as one brush, holes filled.
    pub(crate) hull: String,
}

/// The wall brush `id` belongs to and its holes, when it has any and every one of them is a convex hole
/// inside the wall (or a doorway down to its bottom).
pub fn wall_of(b: &Brushes, ed: &Editor, id: u64) -> Option<CutWall> {
    let text = ed.doc.solid(id)?;
    if brushedit::has_disp(text) {
        return None;
    }
    let (fs, _) = faces(text)?;
    let mut seen: Vec<V3> = Vec::new();
    for x in &fs {
        let n = x.normal;
        if n[2].abs() > 1e-6 || seen.iter().any(|s| dot(*s, n).abs() > 0.9999) {
            continue;
        }
        seen.push(n);
        let Some(f) = frame_of(text, n) else { continue };
        let Some(ids) = group(b, ed, id, &f) else { continue };
        if let Some(w) = read_wall(b, ed, ids, f) {
            if !w.holes.is_empty() {
                return Some(w);
            }
        }
    }
    None
}

fn read_wall(b: &Brushes, ed: &Editor, ids: Vec<u64>, f: Frame) -> Option<CutWall> {
    let owner = b.info.get(ids.first()?)?.owner.clone();
    let texts: Vec<String> = ids.iter().map(|i| ed.doc.solid(*i).map(str::to_string)).collect::<Option<_>>()?;
    let secs: Vec<Vec<V2>> = texts.iter().map(|t| section(t, &f)).collect();
    if secs.iter().any(|s| s.len() < 3) {
        return None;
    }
    let outline = hull2(secs.iter().flatten().copied().collect());
    let mut holes = uncovered(&outline, &secs)?;
    let (olo, _) = bbox2(&outline);
    let bottom_edge = |p: V2, q: V2| (p[1] - olo[1]).abs() < EPS && (q[1] - olo[1]).abs() < EPS;
    let n = outline.len();
    for h in &holes {
        if area2(h) < 1.0 || !geom::is_convex_ccw(h) {
            return None;
        }
        // an edge on the outline other than its bottom is a notch in the wall, not a hole
        let k = h.len();
        for i in 0..k {
            let (p, q) = (h[i], h[(i + 1) % k]);
            let on_outline = (0..n).any(|j| {
                let (a, c) = (outline[j], outline[(j + 1) % n]);
                let e = sub2(c, a);
                let l = (e[0] * e[0] + e[1] * e[1]).sqrt();
                l > 0.0 && (cross2(e, sub2(p, a)) / l).abs() < EPS && (cross2(e, sub2(q, a)) / l).abs() < EPS
            });
            if on_outline && !bottom_edge(p, q) {
                return None;
            }
        }
    }
    holes.sort_by(|p, q| bbox2(p).0[0].total_cmp(&bbox2(q).0[0]).then(bbox2(p).0[1].total_cmp(&bbox2(q).0[1])));
    let hull = hull_of(&texts)?;
    let vol: f64 = texts.iter().map(|t| crate::reshape::volume(t).unwrap_or(0.0)).sum();
    let gap: f64 = holes.iter().map(|h| area2(h)).sum::<f64>() * f.through();
    let whole = crate::reshape::volume(&hull)?;
    if (whole - vol - gap).abs() > 2.0_f64.max(whole * 1e-5) {
        return None;
    }
    Some(CutWall { ids, owner, frame: f, holes, outline, bottom: olo[1], texts, hull })
}

/// One brush wrapped round all of `texts`, its sides those of theirs that have every corner behind them.
/// None when that is not a closed solid.
fn hull_of(texts: &[String]) -> Option<String> {
    let mut pts: Vec<V3> = Vec::new();
    let mut sides: Vec<(V3, f64, Kv)> = Vec::new();
    for t in texts {
        let (fs, planes) = faces(t)?;
        let kvs = brushedit::side_kvs(t);
        for x in &fs {
            for v in &x.verts {
                if !pts.iter().any(|p| (0..3).all(|k| (p[k] - v[k]).abs() < EPS)) {
                    pts.push(*v);
                }
            }
        }
        for (i, pl) in planes.iter().enumerate() {
            if let (Some(pl), Some(kv)) = (pl, kvs.get(i)) {
                sides.push((pl.n, pl.d, kv.clone()));
            }
        }
    }
    let mut out: Vec<(V3, f64, Kv)> = Vec::new();
    for (n, d, kv) in sides {
        if out.iter().any(|o| dot(o.0, n) > 0.9999 && (o.1 - d).abs() < EPS) {
            continue;
        }
        let on = pts.iter().filter(|p| (dot(n, **p) - d).abs() < EPS).count();
        if on >= 3 && pts.iter().all(|p| dot(n, *p) - d < EPS) {
            out.push((n, d, kv));
        }
    }
    if out.len() < 4 {
        return None;
    }
    let kvs: Vec<Kv> = out.into_iter().map(|o| o.2).collect();
    let text = crate::reshape::with_sides(&texts[0], &kvs);
    let (fs, _) = faces(&text)?;
    (fs.len() == kvs.len()).then_some(text)
}

/// A side through the line `p1`–`p2` of the wall and along `d`, facing `out` in (u, v), with the look `kv`.
/// Its plane goes through whole-unit points; None when `p1` or `p2` has none.
fn side_on(f: &Frame, p1: V2, p2: V2, out: V2, kv: &Kv, id: u64) -> Option<Kv> {
    let a = f.lift(p1)?;
    let mut b = f.lift(p2)?;
    let mut c = [a[0] + f.d[0], a[1] + f.d[1], a[2]];
    let normal = [out[0] * f.t[0], out[0] * f.t[1], out[1]];
    // Source's outward normal is (c - a) x (b - a)
    if dot(cross(sub(c, a), sub(b, a)), normal) < 0.0 {
        std::mem::swap(&mut b, &mut c);
    }
    let num = crate::reshape::num;
    let plane = [a, b, c].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
    let mut kv = kv.clone();
    for (k, v) in kv.iter_mut() {
        match k.as_str() {
            "id" => *v = id.to_string(),
            "plane" => *v = plane.clone(),
            _ => {}
        }
    }
    if !kv.iter().any(|(k, _)| k == "plane") {
        kv.push(("plane".into(), plane));
    }
    Some(kv)
}

/// The look a reveal or a joint inside the wall takes: the material of the reveals the wall has already,
/// else of its top, else of its ends, else of its face; texture axes lined up with the world.
pub struct Edge {
    template: Kv,
}

impl Edge {
    pub(crate) fn of(texts: &[String], f: &Frame, outline: &[V2]) -> Edge {
        let mut best: Option<(u8, Kv)> = None;
        let (olo, ohi) = bbox2(outline);
        for t in texts {
            let Some((fs, _)) = faces(t) else { continue };
            let kvs = brushedit::side_kvs(t);
            for x in &fs {
                let Some(kv) = kvs.get(x.side_index) else { continue };
                let mat = kv.iter().find(|(k, _)| k == "material").map(|(_, v)| v.to_ascii_uppercase()).unwrap_or_default();
                let slab = dot(x.normal, f.n).abs() > 0.999;
                let c = x.verts.iter().fold([0.0; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]);
                let c = f.uv([c[0] / x.verts.len() as f64, c[1] / x.verts.len() as f64, c[2] / x.verts.len() as f64]);
                let inner = c[0] > olo[0] + EPS && c[0] < ohi[0] - EPS && c[1] > olo[1] + EPS && c[1] < ohi[1] - EPS;
                let tools = mat.starts_with("TOOLS/");
                let rank = if slab {
                    4
                } else if tools {
                    5
                } else if inner {
                    0
                } else if x.normal[2] > 0.999 {
                    1
                } else if x.normal[2].abs() < 0.001 {
                    2
                } else {
                    3
                };
                if best.as_ref().is_none_or(|b| rank < b.0) {
                    best = Some((rank, kv.clone()));
                }
            }
        }
        Edge { template: best.map(|b| b.1).unwrap_or_default() }
    }

    fn kv(&self, normal: V3) -> Kv {
        let mut kv = self.template.clone();
        let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (u, v) = crate::reshape::world_axes(normal, &get("uaxis"), &get("vaxis"));
        for (k, val) in kv.iter_mut() {
            match k.as_str() {
                "uaxis" => *val = u.clone(),
                "vaxis" => *val = v.clone(),
                "rotation" => *val = "0".into(),
                _ => {}
            }
        }
        kv.retain(|(k, _)| k != "dispinfo");
        kv
    }
}

/// The look of a joint between two pieces: never seen.
fn joint_kv(edge: &Edge, normal: V3) -> Kv {
    let mut kv = edge.kv(normal);
    for (k, v) in kv.iter_mut() {
        if k == "material" {
            *v = "TOOLS/TOOLSNODRAW".into();
        }
    }
    kv
}

fn axis_kv(a: V3, shift: f64, scale: f64) -> String {
    let n = |x: f64| brushedit::fmt(x, 6);
    format!("[{} {} {} {}] {}", n(a[0]), n(a[1]), n(a[2]), brushedit::fmt(shift, 3), n(scale))
}

/// Texture of the faces round a hole with slanting edges: v runs on along the outline, down both sides
/// from its top corner, so it carries on unbroken from one face to the next; u goes through the wall.
/// None for a hole with square corners only, whose faces keep the world alignment.
fn hole_axes(f: &Frame, hole: &[V2], edge: &Edge) -> Option<Vec<(String, String)>> {
    let n = hole.len();
    let slanted = (0..n).any(|k| {
        let e = sub2(hole[(k + 1) % n], hole[k]);
        e[0].abs() > EPS && e[1].abs() > EPS
    });
    if !slanted {
        return None;
    }
    let scale = edge.template.iter().find(|(k, _)| k == "uaxis").and_then(|(_, v)| v.rsplit(' ').next()?.parse::<f64>().ok()).unwrap_or(0.25);
    let u_axis = if f.t[0].abs() >= f.t[1].abs() { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    // the top corner (the left one of a flat top), and the bottom one (the right one of a flat bottom)
    let top = (0..n).max_by(|a, b| hole[*a][1].total_cmp(&hole[*b][1]).then(hole[*b][0].total_cmp(&hole[*a][0]))).unwrap();
    let bottom = (0..n).min_by(|a, b| hole[*a][1].total_cmp(&hole[*b][1]).then(hole[*b][0].total_cmp(&hole[*a][0]))).unwrap();
    let base = -hole[top][1];
    let mut out = vec![(String::new(), String::new()); n];
    // forward from the top runs down the left side and along the bottom; backward, down the right side
    for forward in [true, false] {
        let mut run = 0.0;
        let mut k = top;
        while k != bottom {
            let next = if forward { (k + 1) % n } else { (k + n - 1) % n };
            let e = if forward { k } else { next };
            let (from, to) = (hole[k], hole[next]);
            let d = sub2(to, from);
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            let w = [d[0] / l, d[1] / l];
            let axis = [f.t[0] * w[0], f.t[1] * w[0], w[1]];
            let shift = (base + run - (w[0] * from[0] + w[1] * from[1])) / scale;
            out[e] = (axis_kv(u_axis, 0.0, scale), axis_kv(axis, shift, scale));
            run += l;
            k = next;
        }
    }
    Some(out)
}

/// Where the joint from each corner of `hole` runs out to the wall's edge: a whole-unit point past the
/// corner, straight up or down where both faces beside it stay convex, else at 45°; steeper when it
/// would come out on one of the upright lines at `fences` (the joints between the stretches of a wall
/// with several holes). None when some corner has no such joint.
fn joints_of(f: &Frame, hole: &[V2], sec: &[V2], fences: &[f64]) -> Option<Vec<V2>> {
    let n = hole.len();
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let c = hole[k];
        let a = sub2(c, hole[(k + n - 1) % n]);
        let b = sub2(hole[(k + 1) % n], c);
        // both faces at the corner convex: the joint on the outer side of both edges' lines
        let ok = |r: V2| cross2(a, r) < -1e-6 && cross2(b, r) < -1e-6;
        let bis = [a[1] / a[0].hypot(a[1]) + b[1] / b[0].hypot(b[1]), -a[0] / a[0].hypot(a[1]) - b[0] / b[0].hypot(b[1])];
        let mut tries: Vec<V2> = vec![[0.0, 1.0], [0.0, -1.0]];
        let mut diag: Vec<V2> = vec![[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]];
        diag.sort_by(|p, q| (q[0] * bis[0] + q[1] * bis[1]).total_cmp(&(p[0] * bis[0] + p[1] * bis[1])));
        for dg in diag {
            for s in 1..=8 {
                tries.push([dg[0], dg[1] * s as f64]);
            }
        }
        let mut found = None;
        for r in tries.into_iter().filter(|r| ok(*r)) {
            // a whole-unit point along it
            let Some(p) = [64.0, 128.0, 32.0, 256.0].into_iter().find_map(|m| {
                let q = [f.snap_u(c[0] + r[0] * m / r[1].abs().max(1.0)), c[1] + r[1].signum() * m];
                let q = if r[0] == 0.0 { [c[0], c[1] + r[1] * m] } else { q };
                f.lift(q).map(|_| q)
            }) else {
                continue;
            };
            let dir = sub2(p, c);
            if !ok(dir) {
                continue;
            }
            // a corner on the wall's edge (a doorway's foot) needs no joint: any line out of the wall will do
            let l = dir[0].hypot(dir[1]);
            let q = [c[0] + dir[0] / l * 0.5, c[1] + dir[1] / l * 0.5];
            let m = sec.len();
            if !(0..m).all(|i| cross2(sub2(sec[(i + 1) % m], sec[i]), sub2(q, sec[i])) > 0.0) {
                found = Some(p);
                break;
            }
            // where it leaves the wall
            let Some(land) = exit(sec, c, dir) else { continue };
            if fences.iter().any(|x| (land[0] - x).abs() < 0.5) || fences.iter().any(|x| (c[0] - x) * (land[0] - x) < 0.0) {
                continue;
            }
            found = Some(p);
            break;
        }
        out.push(found?);
    }
    Some(out)
}

/// Where the ray from `c` along `dir` leaves the convex outline `sec`.
fn exit(sec: &[V2], c: V2, dir: V2) -> Option<V2> {
    let m = sec.len();
    let mut best: Option<f64> = None;
    for i in 0..m {
        let (p, q) = (sec[i], sec[(i + 1) % m]);
        let e = sub2(q, p);
        let den = cross2(dir, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let w = sub2(p, c);
        let t = cross2(w, e) / den;
        let s = cross2(w, dir) / den;
        if t > 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&s) && best.is_none_or(|b| t < b) {
            best = Some(t);
        }
    }
    best.map(|t| [c[0] + dir[0] * t, c[1] + dir[1] * t])
}

/// The parts of `text` outside the hole `hole`, one per edge of its outline: what lies beyond that edge
/// between the joints from its two corners. Every joint runs from a corner of the hole to the wall's edge,
/// so each corner of a piece is a corner of the pieces beside it too (no t-junction for vbsp to patch).
/// Falls back to `columns` when the joints cannot be laid. Ok(None) when the brush misses the hole.
pub(crate) fn cut_piece(text: &str, f: &Frame, hole: &[V2], edge: &Edge, fresh: &mut dyn FnMut() -> u64) -> Result<Option<Vec<String>>, String> {
    cut_fenced(text, f, hole, edge, &[], fresh)
}

fn cut_fenced(text: &str, f: &Frame, hole: &[V2], edge: &Edge, fences: &[f64], fresh: &mut dyn FnMut() -> u64) -> Result<Option<Vec<String>>, String> {
    let sec = section(text, f);
    if sec.len() < 3 || geom::overlap_area(&sec, hole) < 0.25 {
        return Ok(None);
    }
    if hole.iter().any(|q| f.lift(*q).is_none()) {
        return Err(ANGLED.into());
    }
    let Some(rays) = joints_of(f, hole, &sec, fences) else { return columns(text, f, hole, edge, fresh) };
    let looks = hole_axes(f, hole, edge);
    let n = hole.len();
    let normal3 = |m: V2| {
        let v = [m[0] * f.t[0], m[0] * f.t[1], m[1]];
        let l = dot(v, v).sqrt();
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let mut out: Vec<String> = Vec::new();
    for k in 0..n {
        let (c0, c1) = (hole[k], hole[(k + 1) % n]);
        let e = sub2(c1, c0);
        // the piece keeps the far side of the edge: its side there faces into the hole
        let into = [-e[1], e[0]];
        let mut kv = edge.kv(normal3(into));
        if let Some(l) = &looks {
            for (key, v) in kv.iter_mut() {
                match key.as_str() {
                    "uaxis" => *v = l[k].0.clone(),
                    "vaxis" => *v = l[k].1.clone(),
                    _ => {}
                }
            }
        }
        let Some(mut t) = side_on(f, c0, c1, into, &kv, fresh()).and_then(|s| crate::reshape::with_extra_side(text, s)) else { continue };
        // the joints at both ends, each facing away from this piece
        for (c, p, toward) in [(c0, rays[k], e), (c1, rays[(k + 1) % n], [-e[0], -e[1]])] {
            let r = sub2(p, c);
            let mut m = [r[1], -r[0]];
            if m[0] * toward[0] + m[1] * toward[1] > 0.0 {
                m = [-m[0], -m[1]];
            }
            let Some(s) = side_on(f, c, p, m, &joint_kv(edge, normal3(m)), fresh()) else { return columns(text, f, hole, edge, fresh) };
            match crate::reshape::with_extra_side(&t, s) {
                Some(x) => t = x,
                None => return columns(text, f, hole, edge, fresh),
            }
        }
        out.push(t);
    }
    out.retain(|t| crate::reshape::volume(t).is_some_and(|v| v > 0.5));
    // the pieces must fill the brush outside the hole, once
    let whole = crate::reshape::volume(text).unwrap_or(0.0);
    let got: f64 = out.iter().map(|t| crate::reshape::volume(t).unwrap_or(0.0)).sum();
    let gap = geom::overlap_area(&sec, hole) * f.through();
    if (whole - gap - got).abs() > 0.05_f64.max(whole * 1e-6) {
        return columns(text, f, hole, edge, fresh);
    }
    if out.iter().any(|t| crate::reshape::thickness(t) < 1.0 - 1e-6) {
        return Err("Рядом с краем остался бы кусок тоньше единицы — сдвиньте проём или измените его размер".into());
    }
    Ok(Some(out))
}

/// The older cut: what lies left and right of the hole, and for every edge of its outline the column over
/// that edge on the far side of it. Its pieces meet in t-junctions; used where joints cannot be laid.
fn columns(text: &str, f: &Frame, hole: &[V2], edge: &Edge, fresh: &mut dyn FnMut() -> u64) -> Result<Option<Vec<String>>, String> {
    let (lo, hi) = bbox2(hole);
    // every plane below goes through these corners' whole-unit points; without them a piece would go missing
    if hole.iter().any(|q| f.lift(*q).is_none() || f.lift([q[0], 0.0]).is_none() || f.lift([q[0], 64.0]).is_none()) {
        return Err(ANGLED.into());
    }
    let side = |t: &str, p1: V2, p2: V2, out: V2, fresh: &mut dyn FnMut() -> u64| -> Option<String> {
        let n3 = [out[0] * f.t[0], out[0] * f.t[1], out[1]];
        let l = dot(n3, n3).sqrt();
        let kv = side_on(f, p1, p2, out, &edge.kv([n3[0] / l, n3[1] / l, n3[2] / l]), fresh())?;
        crate::reshape::with_extra_side(t, kv)
    };
    let upright = |t: &str, u: f64, keep_left: bool, fresh: &mut dyn FnMut() -> u64| side(t, [u, 0.0], [u, 64.0], if keep_left { [1.0, 0.0] } else { [-1.0, 0.0] }, fresh);
    let mut out: Vec<String> = Vec::new();
    out.extend(upright(text, lo[0], true, fresh));
    out.extend(upright(text, hi[0], false, fresh));
    let n = hole.len();
    for i in 0..n {
        let (a, c) = (hole[i], hole[(i + 1) % n]);
        let e = sub2(c, a);
        if e[0].abs() < EPS {
            continue;
        }
        let (u0, u1) = (a[0].min(c[0]), a[0].max(c[0]));
        // keep the far side of the edge: its outward normal (e.y, -e.x) turned round faces the hole
        let out_n = [e[1], -e[0]];
        let Some(t) = upright(text, u0, false, fresh) else { continue };
        let Some(t) = upright(&t, u1, true, fresh) else { continue };
        let Some(t) = side(&t, a, c, [-out_n[0], -out_n[1]], fresh) else { continue };
        out.push(t);
    }
    out.retain(|t| crate::reshape::volume(t).is_some_and(|v| v > 0.5));
    if out.iter().any(|t| crate::reshape::thickness(t) < 1.0 - 1e-6) {
        return Err("Рядом с краем остался бы кусок тоньше единицы — сдвиньте проём или измените его размер".into());
    }
    Ok(Some(out))
}

/// A planned change of brushes: what goes, and what comes (texts with stand-in ids, renumbered by the
/// caller) under which owner. `keep` are pieces of the wall left as they were.
pub struct Plan {
    pub remove: Vec<(u64, SolidOwner)>,
    pub add: Vec<(String, SolidOwner)>,
    pub keep: Vec<u64>,
    pub label: &'static str,
}

/// How a hole of the card changes.
#[derive(Clone, Copy, Debug)]
pub enum Edit {
    /// By (along, up), Source units.
    Move(V2),
    Fill,
    /// Width, height, height of its bottom above the wall's bottom, sides (0: as it is).
    Size([f64; 3], u32),
}

fn temp_ids() -> impl FnMut() -> u64 {
    let mut n = 1_000_000_000u64;
    move || {
        n += 1;
        n
    }
}

/// A hole of `shape` filling the box between `lo` and `hi` (Source points on the face of brush `id` whose
/// outward normal is `n`), cut through every piece of that wall it reaches. The pieces it misses stay.
pub fn plan_add(b: &Brushes, ed: &Editor, id: u64, n: V3, lo: V3, hi: V3, shape: Shape, sides: u32) -> Result<Plan, String> {
    let text = ed.doc.solid(id).ok_or("Этого блока больше нет")?;
    let f = frame_of(text, n).ok_or("Проём режется через отвесную грань блока — наведите на блок сбоку")?;
    if f.shift() >= 0.5 {
        return Err(SKEW.into());
    }
    let ids = group(b, ed, id, &f).ok_or("Стена из слишком многих кусков")?;
    let (a, c) = (f.uv(lo), f.uv(hi));
    let r = |x: f64| x.round();
    let hole = outline(shape, [r(a[0].min(c[0])), r(a[1].min(c[1]))], [r(a[0].max(c[0])), r(a[1].max(c[1]))], sides).ok_or(format!("Проём меньше {MIN_SIZE:.0} единиц — тяните дальше"))?;
    let hole = f.fit(&hole).ok_or(ANGLED)?;
    let texts: Vec<(u64, String, SolidOwner)> = ids.iter().filter_map(|i| Some((*i, ed.doc.solid(*i)?.to_string(), ed.doc.solid_owner(*i)?.clone()))).collect();
    let secs: Vec<Vec<V2>> = texts.iter().map(|t| section(&t.1, &f)).collect();
    // the hole must lie on the wall, not past its edge or over another hole
    let covered: f64 = secs.iter().filter(|s| s.len() >= 3).map(|s| geom::overlap_area(s, &hole)).sum();
    if covered < area2(&hole) - 0.5 {
        return Err("Проём вышел бы за край блока или задел бы другой проём".into());
    }
    let outline = hull2(secs.iter().flatten().copied().collect());
    fits(&outline, bbox2(&outline).0[1], &hole)?;
    // a wall with holes already is cut again from its whole, so the joints of all of them fit together
    if let Some(w) = wall_of(b, ed, id).filter(|w| dot(w.frame.n, f.n).abs() > 0.9999 && w.frame.t == f.t) {
        if w.holes.iter().any(|g| apart(&hole, g) < 2.0) {
            return Err("Проёмы сошлись бы вплотную — оставьте между ними хоть немного сплошного".into());
        }
        let mut holes = w.holes.clone();
        holes.push(hole);
        return recut(&w, &holes, "Проём");
    }
    let edge = Edge::of(&texts.iter().map(|t| t.1.clone()).collect::<Vec<_>>(), &f, &outline);
    let mut fresh = temp_ids();
    let mut plan = Plan { remove: Vec::new(), add: Vec::new(), keep: Vec::new(), label: "Проём" };
    for (pid, t, o) in &texts {
        match cut_piece(t, &f, &hole, &edge, &mut fresh)? {
            None => plan.keep.push(*pid),
            Some(mut parts) => {
                stagger(&mut parts);
                plan.remove.push((*pid, o.clone()));
                plan.add.extend(parts.into_iter().map(|p| (p, o.clone())));
            }
        }
    }
    if plan.remove.is_empty() {
        return Err("Проём не задевает блок".into());
    }
    Ok(plan)
}

/// Hole `k` of the wall `id` belongs to moved, resized or filled in: the wall is cut again from its whole
/// with every hole, and each piece's faces take the look of the old faces on the same plane at the same spot.
pub fn plan_edit(b: &Brushes, ed: &Editor, id: u64, k: usize, edit: Edit) -> Result<Plan, String> {
    let w = wall_of(b, ed, id).ok_or("У этого блока нет проёмов, которые можно править")?;
    if w.frame.shift() >= 0.5 {
        return Err(SKEW.into());
    }
    let mut holes = w.holes.clone();
    if k >= holes.len() {
        return Err(format!("нет проёма {}", k + 1));
    }
    let label = match edit {
        Edit::Fill => {
            holes.remove(k);
            "Заделать проём"
        }
        Edit::Move(d) => {
            for p in holes[k].iter_mut() {
                *p = [p[0] + d[0].round(), p[1] + d[1].round()];
            }
            "Сдвинуть проём"
        }
        Edit::Size(s, sides) => {
            let (shape, had) = classify(&holes[k]);
            let (lo, hi) = bbox2(&holes[k]);
            let cu = ((lo[0] + hi[0]) / 2.0).round();
            let wdt = s[0].round().max(MIN_SIZE);
            let u0 = cu - (wdt / 2.0).floor();
            let v0 = (w.bottom + s[2]).round();
            let sides = if sides > 0 { sides } else { had };
            holes[k] = outline(shape, [u0, v0], [u0 + wdt, v0 + s[1].round().max(MIN_SIZE)], sides).ok_or(format!("Проём меньше {MIN_SIZE:.0} единиц"))?;
            "Размер проёма"
        }
    };
    let changed: &[usize] = if matches!(edit, Edit::Fill) { &[] } else { &[k] };
    recut_with(&w, holes, changed, label)
}

/// Holes of the wall `id` belongs to, each `(Some(k), hole)` taking the new outline (u, v on the same wall)
/// whatever its shape was, each `(None, hole)` a new one. The wall is cut once for all of them, so a hole may
/// take the place another is leaving.
pub fn plan_replace_all(b: &Brushes, ed: &Editor, id: u64, moved: Vec<(Option<usize>, Vec<V2>)>, label: &'static str) -> Result<Plan, String> {
    let w = wall_of(b, ed, id).ok_or("У этого блока нет проёмов, которые можно править")?;
    if w.frame.shift() >= 0.5 {
        return Err(SKEW.into());
    }
    let mut holes = w.holes.clone();
    let mut changed = Vec::with_capacity(moved.len());
    for (k, hole) in moved {
        match k {
            Some(k) => {
                *holes.get_mut(k).ok_or(format!("нет проёма {}", k + 1))? = hole;
                changed.push(k);
            }
            None => {
                holes.push(hole);
                changed.push(holes.len() - 1);
            }
        }
    }
    recut_with(&w, holes, &changed, label)
}

/// The wall cut again with `holes`; `changed` are the ones just made or moved, checked to fit first.
fn recut_with(w: &CutWall, mut holes: Vec<Vec<V2>>, changed: &[usize], label: &'static str) -> Result<Plan, String> {
    for &k in changed {
        holes[k] = w.frame.fit(&holes[k]).ok_or(ANGLED)?;
        fits(&w.outline, w.bottom, &holes[k])?;
    }
    for &k in changed {
        for (j, g) in holes.iter().enumerate() {
            if j != k && apart(&holes[k], g) < 2.0 {
                return Err("Проёмы сошлись бы вплотную — оставьте между ними хоть немного сплошного".into());
            }
        }
    }
    recut(w, &holes, label)
}

/// The wall cut again from its whole with `holes`, each piece's faces taking the look of the old faces on
/// the same plane at the same spot.
fn recut(w: &CutWall, holes: &[Vec<V2>], label: &'static str) -> Result<Plan, String> {
    let edge = Edge::of(&w.texts, &w.frame, &w.outline);
    let mut fresh = temp_ids();
    let pieces = cut_all(&w.hull, &w.frame, holes, &edge, &mut fresh)?;
    let pieces = merged(pieces, &mut fresh);
    // the wall's own faces keep their look; the faces round the holes take the cut's
    let olds = outer_faces(w);
    let mut dressed = Vec::with_capacity(pieces.len());
    for p in pieces {
        dressed.push(dress(&p, &olds, &w.frame)?);
    }
    stagger(&mut dressed);
    let mut plan = Plan { remove: w.ids.iter().map(|i| (*i, w.owner.clone())).collect(), add: Vec::new(), keep: Vec::new(), label };
    plan.add.extend(dressed.into_iter().map(|p| (p, w.owner.clone())));
    Ok(plan)
}

/// The faces of the wall's pieces on its outline: the ones whose look its new pieces take.
pub(crate) fn outer_faces(w: &CutWall) -> Vec<OldFace> {
    let outer: Vec<brush::Plane> = faces(&w.hull).map(|(_, p)| p.into_iter().flatten().collect()).unwrap_or_default();
    old_faces(&w.texts).into_iter().filter(|o| outer.iter().any(|p| dot(p.n, o.n) > 0.9999 && (p.d - o.d).abs() < EPS)).collect()
}

/// `hull` cut with every hole of `holes`. Holes side by side each get their stretch of the wall, parted by
/// upright joints halfway between them, and their joints stay inside it; holes over one another are cut
/// one after the other.
fn cut_all(hull: &str, f: &Frame, holes: &[Vec<V2>], edge: &Edge, fresh: &mut dyn FnMut() -> u64) -> Result<Vec<String>, String> {
    let mut hs: Vec<&Vec<V2>> = holes.iter().collect();
    hs.sort_by(|p, q| bbox2(p).0[0].total_cmp(&bbox2(q).0[0]));
    let side_by_side = hs.windows(2).all(|p| bbox2(p[0]).1[0] + 2.0 <= bbox2(p[1]).0[0]);
    let fences: Option<Vec<f64>> = side_by_side
        .then(|| {
            hs.windows(2)
                .map(|p| {
                    let (a, b) = (bbox2(p[0]).1[0], bbox2(p[1]).0[0]);
                    let u = f.snap_u(((a + b) / 2.0).round());
                    (u > a + 0.5 && u < b - 0.5 && f.lift([u, 0.0]).is_some() && f.lift([u, 64.0]).is_some()).then_some(u)
                })
                .collect()
        })
        .flatten();
    if let Some(fences) = fences.filter(|_| hs.len() > 1) {
        let fence = |t: &str, u: f64, keep_left: bool, fresh: &mut dyn FnMut() -> u64| -> Option<String> {
            let m = if keep_left { [1.0, 0.0] } else { [-1.0, 0.0] };
            let s = side_on(f, [u, 0.0], [u, 64.0], m, &joint_kv(edge, [m[0] * f.t[0], m[0] * f.t[1], 0.0]), fresh())?;
            crate::reshape::with_extra_side(t, s)
        };
        let mut out = Vec::new();
        let mut ok = true;
        for (i, h) in hs.iter().enumerate() {
            let mut zone = Some(hull.to_string());
            if i > 0 {
                zone = zone.and_then(|z| fence(&z, fences[i - 1], false, fresh));
            }
            if i + 1 < hs.len() {
                zone = zone.and_then(|z| fence(&z, fences[i], true, fresh));
            }
            let Some(zone) = zone else {
                ok = false;
                break;
            };
            match cut_fenced(&zone, f, h, edge, &fences, fresh)? {
                Some(p) => out.extend(p),
                None => out.push(zone),
            }
        }
        if ok {
            return Ok(out);
        }
    }
    let mut pieces = vec![hull.to_string()];
    for h in holes {
        let mut next = Vec::new();
        for p in pieces {
            match cut_piece(&p, f, h, edge, fresh)? {
                Some(parts) => next.extend(parts),
                None => next.push(p),
            }
        }
        pieces = next;
    }
    Ok(pieces)
}

/// A texture axis "[x y z shift] scale" with its shift brought into the first period; any other text as it is.
fn same_period(axis: &str) -> String {
    let Some((head, rest)) = axis.split_once(']') else { return axis.to_string() };
    let nums: Vec<f64> = head.trim_start_matches('[').split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if nums.len() != 4 {
        return axis.to_string();
    }
    let keep: Vec<&str> = head.trim_start_matches('[').split_whitespace().take(3).collect();
    format!("[{} {}]{rest}", keep.join(" "), brushedit::fmt(nums[3].rem_euclid(geom::SHIFT_PERIOD), 3))
}

/// vbsp merges coplanar faces of one texinfo across brushes and drops the corners where they met; a corner
/// the next piece keeps there is a t-junction after all. Pieces whose faces of one material meet in one
/// plane get texture shifts a whole number of `geom::SHIFT_PERIOD`s apart: the face looks the same and the
/// texinfo differs.
pub(crate) fn stagger(texts: &mut [String]) {
    let drawn: Vec<Vec<(V3, f64, String, Vec<V3>)>> = texts
        .iter()
        .map(|t| {
            let Some((fs, _)) = faces(t) else { return Vec::new() };
            let kvs = brushedit::side_kvs(t);
            fs.into_iter()
                .filter_map(|x| {
                    let mat = kvs.get(x.side_index)?.iter().find(|(k, _)| k == "material")?.1.to_ascii_uppercase();
                    (!mat.starts_with("TOOLS/") && x.verts.len() >= 3).then(|| (x.normal, dot(x.normal, x.verts[0]), mat, x.verts))
                })
                .collect()
        })
        .collect();
    let meet = |a: &[(V3, f64, String, Vec<V3>)], b: &[(V3, f64, String, Vec<V3>)]| {
        a.iter().any(|(na, da, ma, fa)| b.iter().any(|(nb, db, mb, fb)| ma == mb && dot(*na, *nb) > 1.0 - 1e-9 && (da - db).abs() < 1e-3 && geom::share_edge(fa, fb)))
    };
    let mut colour = vec![0usize; texts.len()];
    for i in 0..texts.len() {
        let taken: Vec<usize> = (0..i).filter(|&j| meet(&drawn[i], &drawn[j])).map(|j| colour[j]).collect();
        colour[i] = (0..).find(|c| !taken.contains(c)).unwrap();
    }
    for (t, c) in texts.iter_mut().zip(colour) {
        let mut sides = brushedit::side_kvs(t);
        for side in sides.iter_mut() {
            let drawn = side.iter().any(|(k, v)| k == "material" && !v.to_ascii_uppercase().starts_with("TOOLS/"));
            if !drawn {
                continue;
            }
            for (k, v) in side.iter_mut() {
                if k != "uaxis" && k != "vaxis" {
                    continue;
                }
                let first = same_period(v);
                let Some((head, rest)) = first.split_once(']') else { continue };
                let Some((dirs, shift)) = head.rsplit_once(' ') else { continue };
                let Ok(shift) = shift.parse::<f64>() else { continue };
                *v = format!("{dirs} {}]{rest}", brushedit::fmt(shift + c as f64 * geom::SHIFT_PERIOD, 3));
            }
        }
        *t = crate::reshape::with_sides(t, &sides);
    }
}

/// The hole stays inside the wall with `MARGIN` of wall round it, or reaches right down to its bottom.
pub(crate) fn fits(outline: &[V2], bottom: f64, h: &[V2]) -> Result<(), String> {
    let (lo, hi) = bbox2(h);
    let (_, ohi) = bbox2(outline);
    let low = lo[1] - bottom;
    let fail = || Err("Проём вышел бы за край блока — оставьте вокруг него хоть немного сплошного".to_string());
    if low < -EPS || (low > EPS && low < MARGIN - EPS) || hi[1] > ohi[1] - MARGIN + EPS {
        return fail();
    }
    let mut grown = vec![[lo[0] - MARGIN, lo[1]], [hi[0] + MARGIN, lo[1]], [hi[0] + MARGIN, hi[1] + MARGIN], [lo[0] - MARGIN, hi[1] + MARGIN]];
    if low > EPS {
        grown[0][1] -= MARGIN;
        grown[1][1] -= MARGIN;
    }
    if geom::overlap_area(outline, &grown) < area2(&grown) - 0.5 {
        return fail();
    }
    Ok(())
}

/// Distance between the boxes of two outlines (0 when they overlap).
fn apart(a: &[V2], b: &[V2]) -> f64 {
    let (al, ah) = bbox2(a);
    let (bl, bh) = bbox2(b);
    let gx = (bl[0] - ah[0]).max(al[0] - bh[0]).max(0.0);
    let gy = (bl[1] - ah[1]).max(al[1] - bh[1]).max(0.0);
    gx.max(gy)
}

/// Neighbouring pieces that together are one convex brush, as one.
fn merged(mut pieces: Vec<String>, fresh: &mut dyn FnMut() -> u64) -> Vec<String> {
    let mut i = 0;
    while i < pieces.len() {
        let mut j = i + 1;
        let mut joined = false;
        while j < pieces.len() {
            if let Ok(m) = crate::reshape::merge(&[pieces[i].clone(), pieces[j].clone()], &mut *fresh) {
                pieces[i] = m;
                pieces.remove(j);
                joined = true;
                continue;
            }
            j += 1;
        }
        if !joined {
            i += 1;
        }
    }
    pieces
}

pub(crate) struct OldFace {
    n: V3,
    d: f64,
    poly: Vec<V3>,
    kv: Kv,
}

fn old_faces(texts: &[String]) -> Vec<OldFace> {
    let mut out = Vec::new();
    for t in texts {
        let Some((fs, _)) = faces(t) else { continue };
        let kvs = brushedit::side_kvs(t);
        for x in fs {
            if let Some(kv) = kvs.get(x.side_index) {
                out.push(OldFace { n: x.normal, d: dot(x.normal, x.verts[0]), poly: x.verts, kv: kv.clone() });
            }
        }
    }
    out
}

/// A polygon on a plane facing `n`, in two of its coordinates, counter-clockwise.
fn flat(poly: &[V3], n: V3) -> Vec<V2> {
    let a = (0..3).max_by(|x, y| n[*x].abs().total_cmp(&n[*y].abs())).unwrap();
    let (i, j) = ((a + 1) % 3, (a + 2) % 3);
    let mut p: Vec<V2> = poly.iter().map(|v| [v[i], v[j]]).collect();
    if area2(&p) < 0.0 {
        p.reverse();
    }
    p
}

const LOOK: [&str; 6] = ["material", "uaxis", "vaxis", "rotation", "lightmapscale", "smoothing_groups"];

/// Every face of `text` on a plane where the old wall had faces takes the look of the old face there;
/// any other (a reveal, a joint) keeps the look the cut gave it. Err when old faces with different looks
/// lie under one new face: one would be painted over the other.
pub(crate) fn dress(text: &str, olds: &[OldFace], f: &Frame) -> Result<String, String> {
    let (fs, _) = faces(text).ok_or("Проём не вышел: кусок блока не сложился")?;
    let mut sides = brushedit::side_kvs(text);
    for x in &fs {
        let d = dot(x.normal, x.verts[0]);
        // an old joint (never seen) is no guide for a face that may now be a reveal
        let same: Vec<&OldFace> = olds
            .iter()
            .filter(|o| dot(o.n, x.normal) > 0.9999 && (o.d - d).abs() < EPS)
            .filter(|o| !o.kv.iter().any(|(k, v)| k == "material" && v.to_ascii_uppercase().starts_with("TOOLS/")))
            .collect();
        let look: Kv = if same.is_empty() {
            // a new face keeps the look the cut gave it
            continue;
        } else {
            let me = flat(&x.verts, x.normal);
            let over: Vec<&&OldFace> = same.iter().filter(|o| geom::overlap_area(&flat(&o.poly, o.n), &me) > 0.25).collect();
            // pieces told apart for vbsp by whole periods of shift wear one look
            let key = |o: &OldFace| LOOK.iter().take(3).map(|k| o.kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| same_period(&v.to_ascii_uppercase())).unwrap_or_default()).collect::<Vec<_>>();
            let looks: HashSet<Vec<String>> = over.iter().map(|o| key(o)).collect();
            if looks.len() > 1 && dot(x.normal, f.n).abs() > 0.999 {
                return Err("С одной стороны у блока разная отделка — проём закрасил бы одну другой. Проём не тронут".into());
            }
            let mid = |p: &[V3]| p.iter().fold([0.0; 3], |a, v| [a[0] + v[0] / p.len() as f64, a[1] + v[1] / p.len() as f64, a[2] + v[2] / p.len() as f64]);
            let here = mid(&x.verts);
            let dist = |o: &OldFace| {
                let c = sub(mid(&o.poly), here);
                dot(c, c)
            };
            // under the face, the old face it covers most; over a filled hole, the nearest one
            let pick = match over.iter().max_by(|p, q| geom::overlap_area(&flat(&p.poly, p.n), &me).total_cmp(&geom::overlap_area(&flat(&q.poly, q.n), &me))) {
                Some(o) => &o.kv,
                None => &same.iter().min_by(|p, q| dist(p).total_cmp(&dist(q))).unwrap().kv,
            };
            pick.clone()
        };
        let Some(side) = sides.get_mut(x.side_index) else { continue };
        for key in LOOK {
            let Some(v) = look.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()) else { continue };
            match side.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = v,
                None => side.push((key.to_string(), v)),
            }
        }
    }
    Ok(crate::reshape::with_sides(text, &sides))
}

/// One opening as the card lists it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct HoleRow {
    pub shape: &'static str,
    /// What the card calls it.
    pub name: &'static str,
    pub w: f64,
    pub h: f64,
    /// Its bottom above the wall's bottom.
    pub z0: f64,
    /// Sides of a round one as a full circle; 0 for a rectangle.
    pub sides: u32,
    /// Its middle, Source units.
    pub at: [f64; 3],
    /// Along the wall, as a unit vector (for the arrows).
    pub along: [f64; 3],
    /// Read by the older box reader (`openings`): moved and filled through its ops.
    pub boxed: bool,
}

pub fn rows(w: &CutWall) -> Vec<HoleRow> {
    w.holes
        .iter()
        .map(|h| {
            let (shape, sides) = classify(h);
            let (lo, hi) = bbox2(h);
            let z0 = lo[1] - w.bottom;
            let name = match shape {
                Shape::Rect if z0 < EPS => "дверь",
                Shape::Rect => "окно",
                Shape::Arch => "арка",
                Shape::Circle => "круг",
                Shape::Oval => "овал",
            };
            let mid = w.frame.at([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0], (w.frame.front + w.frame.back) / 2.0);
            HoleRow { shape: shape.code(), name, w: hi[0] - lo[0], h: hi[1] - lo[1], z0, sides, at: mid, along: w.frame.t, boxed: false }
        })
        .collect()
}

/// The pieces' (u, v) box, for keeping a drawn hole on the wall.
pub fn extent(b: &Brushes, ed: &Editor, id: u64, f: &Frame) -> Option<(V2, V2, Vec<u64>)> {
    let ids = group(b, ed, id, f)?;
    let pts: Vec<V2> = ids.iter().filter_map(|i| ed.doc.solid(*i)).flat_map(|t| section(t, f)).collect();
    if pts.is_empty() {
        return None;
    }
    let (lo, hi) = bbox2(&pts);
    Some((lo, hi, ids))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3, mat: &str, n: &mut u64) -> String {
        brushedit::box_solid(lo, hi, mat, || {
            *n += 1;
            *n
        })
    }

    /// Whether p is inside the solid (strictly, by `m`).
    fn inside(text: &str, p: V3, m: f64) -> bool {
        let (_, planes) = faces(text).unwrap();
        planes.iter().flatten().all(|pl| dot(pl.n, p) - pl.d < -m)
    }

    fn check_pieces(pieces: &[String], wall: (V3, V3), hole: &[V2], f: &Frame) {
        for p in pieces {
            let (fs, planes) = faces(p).unwrap();
            assert_eq!(fs.len(), planes.iter().flatten().count(), "every side has a face: {p}");
            assert!(crate::reshape::thickness(p) >= 1.0 - 1e-6, "thin piece {p}");
            for c in crate::reshape::corners(p) {
                for k in 0..3 {
                    assert!((c[k] - c[k].round()).abs() < 1e-6, "whole units {c:?}");
                }
            }
        }
        let vol: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum();
        let full: f64 = (0..3).map(|k| wall.1[k] - wall.0[k]).product();
        assert!((vol - (full - area2(hole) * f.through())).abs() < 1e-3, "volume {vol} vs {}", full - area2(hole) * f.through());
        // points inside the hole are in no piece, points of the wall elsewhere in exactly one
        let (lo, hi) = bbox2(hole);
        let mut k = 0;
        for i in 0..40 {
            for j in 0..40 {
                let q = [wall.0[0] + (wall.1[0] - wall.0[0]) * (i as f64 + 0.37) / 40.0, wall.0[2] + (wall.1[2] - wall.0[2]) * (j as f64 + 0.53) / 40.0];
                let p = f.at(q, (f.front + f.back) / 2.0);
                let p = [q[0], p[1], q[1]];
                let n = pieces.iter().filter(|s| inside(s, p, 1e-6)).count();
                let mut hole_in = true;
                let m = hole.len();
                let mut edge = false;
                for a in 0..m {
                    let (s, e) = (hole[a], hole[(a + 1) % m]);
                    let c = cross2(sub2(e, s), sub2(q, s));
                    hole_in &= c > 0.0;
                    edge |= c.abs() < 1e-6;
                }
                let _ = (lo, hi);
                if edge {
                    continue;
                }
                assert_eq!(n, if hole_in { 0 } else { 1 }, "point {q:?} in the hole: {hole_in}");
                k += 1;
            }
        }
        assert!(k > 1000);
    }

    #[test]
    fn every_shape_cuts_into_convex_whole_unit_pieces() {
        let mut n = 100;
        let wall = ([0.0, 0.0, 0.0], [256.0, 16.0, 192.0]);
        let text = boxed(wall.0, wall.1, "BRICK/BRICKWALL001A", &mut n);
        let f = frame_of(&text, [0.0, -1.0, 0.0]).unwrap();
        assert_eq!((f.t, f.front, f.back), ([1.0, 0.0, 0.0], 0.0, -16.0));
        for (shape, lo, hi) in [
            (Shape::Rect, [96.0, 48.0], [160.0, 112.0]),
            (Shape::Arch, [96.0, 0.0], [160.0, 128.0]),
            (Shape::Arch, [64.0, 40.0], [192.0, 100.0]),
            (Shape::Circle, [80.0, 40.0], [176.0, 136.0]),
            (Shape::Circle, [116.0, 60.0], [140.0, 84.0]),
            (Shape::Oval, [40.0, 64.0], [216.0, 128.0]),
        ] {
            let hole = outline(shape, lo, hi, 0).unwrap_or_else(|| panic!("{shape:?}"));
            let (back, sides) = classify(&hole);
            assert_eq!(back, shape, "{hole:?}");
            let edge = Edge::of(&[text.clone()], &f, &section(&text, &f));
            let mut fresh = temp_ids();
            let pieces = cut_piece(&text, &f, &hole, &edge, &mut fresh).unwrap().unwrap();
            check_pieces(&pieces, wall, &hole, &f);
            // the faces in the hole are the edge material, the outer faces keep the wall's
            assert!(pieces.iter().all(|p| p.contains("BRICK/BRICKWALL001A")));
            println!("{shape:?} {lo:?}..{hi:?}: {} corners, {sides} sides, {} pieces", hole.len(), pieces.len());
            if shape.round() {
                assert!(pieces.len() <= sides as usize + 3, "{shape:?}: {} pieces for {sides} sides", pieces.len());
            }
        }
    }

    /// Drawn faces of the pieces: (piece, corners, normal, (u axis, u shift, u scale), (v ...)).
    #[allow(clippy::type_complexity)]
    fn drawn(pieces: &[String]) -> Vec<(usize, Vec<V3>, V3, (V3, f64, f64), (V3, f64, f64))> {
        let axis = |s: &str| {
            let v: Vec<f64> = s.split(|c: char| c == '[' || c == ']' || c == ' ').filter_map(|x| x.parse().ok()).collect();
            ([v[0], v[1], v[2]], v[3], v[4])
        };
        let mut out = Vec::new();
        for (i, p) in pieces.iter().enumerate() {
            let (fs, _) = faces(p).unwrap();
            let kvs = brushedit::side_kvs(p);
            for x in fs {
                let kv = &kvs[x.side_index];
                let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
                if get("material").starts_with("TOOLS/") {
                    continue;
                }
                out.push((i, x.verts.clone(), x.normal, axis(&get("uaxis")), axis(&get("vaxis"))));
            }
        }
        out
    }

    fn seg_dist(p: V3, a: V3, b: V3) -> f64 {
        let ab = sub(b, a);
        let l2 = dot(ab, ab);
        let t = if l2 < 1e-12 { 0.0 } else { (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0) };
        let q = sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]);
        dot(q, q).sqrt()
    }

    /// Corners of drawn faces inside an edge of another drawn face, texture breaks where drawn faces at under
    /// 60° meet, and pairs of faces meeting in one plane with one texinfo (vbsp would merge them).
    fn seams(pieces: &[String]) -> (usize, usize, usize) {
        let ds = drawn(pieces);
        let mut tj = 0;
        for (fi, (_, fv, _, _, _)) in ds.iter().enumerate() {
            for e in 0..fv.len() {
                let (a, b) = (fv[e], fv[(e + 1) % fv.len()]);
                for (gi, (_, gv, _, _, _)) in ds.iter().enumerate() {
                    if gi != fi {
                        tj += gv.iter().filter(|v| seg_dist(**v, a, b) < 0.01 && seg_dist(**v, a, a) > 0.01 && seg_dist(**v, b, b) > 0.01).count();
                    }
                }
            }
        }
        let tex = |ax: &(V3, f64, f64), p: V3| dot(p, ax.0) / ax.2 + ax.1;
        let same = |x: f64, y: f64| {
            let k = (x - y) / geom::SHIFT_PERIOD;
            (k - k.round()).abs() * geom::SHIFT_PERIOD < 0.05
        };
        let mut breaks = 0;
        let mut merging = 0;
        for (fi, (pf, fv, fnn, fu, fvv)) in ds.iter().enumerate() {
            for (pg, gv, gnn, gu, gvv) in ds.iter().skip(fi + 1) {
                if pf == pg || dot(*fnn, *gnn) < 0.5 {
                    continue;
                }
                let one_plane = dot(*fnn, *gnn) > 1.0 - 1e-9 && (dot(*fnn, fv[0]) - dot(*gnn, gv[0])).abs() < 1e-3;
                for e in 0..fv.len() {
                    let (a, b) = (fv[e], fv[(e + 1) % fv.len()]);
                    for k in 0..gv.len() {
                        let (c, d) = (gv[k], gv[(k + 1) % gv.len()]);
                        if seg_dist(c, a, b) < 0.01 && seg_dist(d, a, b) < 0.01 && seg_dist(c, d, d) > 0.01 {
                            breaks += [c, d].iter().filter(|p| !same(tex(fu, **p), tex(gu, **p)) || !same(tex(fvv, **p), tex(gvv, **p))).count();
                            merging += usize::from(one_plane && fu == gu && fvv == gvv);
                        }
                    }
                }
            }
        }
        (tj, breaks, merging)
    }

    #[test]
    fn pieces_meet_corner_to_corner_and_the_texture_runs_on() {
        let mut n = 100;
        let wall = ([0.0, 0.0, 0.0], [256.0, 16.0, 192.0]);
        let text = boxed(wall.0, wall.1, "BRICK/BRICKWALL001A", &mut n);
        let f = frame_of(&text, [0.0, -1.0, 0.0]).unwrap();
        let edge = Edge::of(&[text.clone()], &f, &section(&text, &f));
        let shapes = [
            (Shape::Rect, [96.0, 48.0], [160.0, 112.0]),
            (Shape::Rect, [96.0, 0.0], [152.0, 112.0]),
            (Shape::Arch, [96.0, 0.0], [160.0, 128.0]),
            (Shape::Arch, [88.0, 3.0], [168.0, 128.0]),
            (Shape::Arch, [64.0, 40.0], [192.0, 100.0]),
            (Shape::Circle, [80.0, 40.0], [176.0, 136.0]),
            (Shape::Circle, [116.0, 60.0], [140.0, 84.0]),
            (Shape::Oval, [40.0, 64.0], [216.0, 128.0]),
        ];
        for (shape, lo, hi) in shapes {
            let hole = outline(shape, lo, hi, 0).unwrap();
            let mut pieces = cut_piece(&text, &f, &hole, &edge, &mut temp_ids()).unwrap().unwrap();
            stagger(&mut pieces);
            check_pieces(&pieces, wall, &hole, &f);
            assert_eq!(seams(&pieces), (0, 0, 0), "{shape:?} {lo:?}..{hi:?}: t-junctions, texture breaks, faces vbsp would merge");
        }
        // two holes side by side, cut from the whole
        let holes = vec![outline(Shape::Arch, [24.0, 0.0], [88.0, 128.0], 0).unwrap(), outline(Shape::Circle, [150.0, 60.0], [214.0, 124.0], 0).unwrap()];
        let mut pieces = cut_all(&text, &f, &holes, &edge, &mut temp_ids()).unwrap();
        stagger(&mut pieces);
        let vol: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum();
        let want = 256.0 * 16.0 * 192.0 - holes.iter().map(|h| area2(h)).sum::<f64>() * 16.0;
        assert!((vol - want).abs() < 1e-3, "two holes: volume {vol} vs {want}");
        assert_eq!(seams(&pieces), (0, 0, 0), "two holes: t-junctions, texture breaks, faces vbsp would merge");
    }

    #[test]
    fn sides_by_size() {
        assert_eq!(auto_sides(12.0, 12.0), 8);
        assert_eq!(auto_sides(32.0, 32.0), 12);
        assert_eq!(auto_sides(64.0, 64.0), 16);
        assert_eq!(auto_sides(128.0, 128.0), 24);
        let c = outline(Shape::Circle, [0.0, 0.0], [64.0, 64.0], 0).unwrap();
        assert_eq!(c.len(), 12);
        assert_eq!(classify(&c), (Shape::Circle, 12));
        let a = outline(Shape::Arch, [0.0, 0.0], [64.0, 96.0], 16).unwrap();
        assert_eq!(classify(&a), (Shape::Arch, 16));
        let o = outline(Shape::Oval, [0.0, 0.0], [96.0, 48.0], 0).unwrap();
        assert_eq!(classify(&o).0, Shape::Oval);
    }

    #[test]
    fn holes_read_back_from_pieces_and_move() {
        let mut n = 100;
        let wall = ([0.0, 0.0, 0.0], [256.0, 16.0, 192.0]);
        let text = boxed(wall.0, wall.1, "BRICK/BRICKWALL001A", &mut n);
        let f = frame_of(&text, [0.0, -1.0, 0.0]).unwrap();
        let hole = outline(Shape::Circle, [80.0, 40.0], [176.0, 136.0], 0).unwrap();
        let edge = Edge::of(&[text.clone()], &f, &section(&text, &f));
        let mut fresh = temp_ids();
        let mut pieces = cut_piece(&text, &f, &hole, &edge, &mut fresh).unwrap().unwrap();
        // as plan_add leaves them: one face, shifts whole periods apart
        stagger(&mut pieces);
        let secs: Vec<Vec<V2>> = pieces.iter().map(|p| section(p, &f)).collect();
        let outline_ = hull2(secs.iter().flatten().copied().collect());
        let holes = uncovered(&outline_, &secs).unwrap();
        assert_eq!(holes.len(), 1);
        assert_eq!(holes[0].len(), hole.len());
        assert_eq!(classify(&holes[0]), classify(&hole));
        let hull = hull_of(&pieces).unwrap();
        assert!((crate::reshape::volume(&hull).unwrap() - 256.0 * 16.0 * 192.0).abs() < 1e-3);
        // moved 32 along: cut again from the whole
        let moved: Vec<V2> = hole.iter().map(|p| [p[0] + 32.0, p[1]]).collect();
        let again = cut_piece(&hull, &f, &moved, &edge, &mut fresh).unwrap().unwrap();
        let again = merged(again, &mut fresh);
        check_pieces(&again, wall, &moved, &f);
        let olds = old_faces(&pieces);
        for p in &again {
            dress(p, &olds, &f).unwrap();
        }
    }

    #[test]
    fn a_door_down_to_the_bottom_is_a_hole_a_notch_at_the_top_is_not() {
        let mut n = 100;
        let wall = ([0.0, 0.0, 0.0], [256.0, 16.0, 192.0]);
        let text = boxed(wall.0, wall.1, "A/A", &mut n);
        let f = frame_of(&text, [0.0, 1.0, 0.0]).unwrap();
        let edge = Edge::of(&[text.clone()], &f, &section(&text, &f));
        let mut fresh = temp_ids();
        let arch = outline(Shape::Arch, [96.0, 0.0], [160.0, 128.0], 0).unwrap();
        let pieces = cut_piece(&text, &f, &arch, &edge, &mut fresh).unwrap().unwrap();
        check_pieces(&pieces, wall, &arch, &f);
        let secs: Vec<Vec<V2>> = pieces.iter().map(|p| section(p, &f)).collect();
        let o = hull2(secs.iter().flatten().copied().collect());
        let holes = uncovered(&o, &secs).unwrap();
        assert_eq!(holes.len(), 1);
        assert_eq!(classify(&holes[0]).0, Shape::Arch);
    }

    /// A wall `dir` turned, 192 high, about 16 thick, its four upright sides on whole-unit points.
    fn turned(dir: [i64; 2], m: i64, n: &mut u64) -> (String, V3) {
        let base = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 192.0], "BRICK/BRICKWALL001A", n);
        let d = [dir[0] as f64, dir[1] as f64];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let out = [d[1] / l, -d[0] / l];
        let o = [(-out[0] * 16.0).round(), (-out[1] * 16.0).round()];
        let end = [d[0] * m as f64, d[1] * m as f64];
        let plane = |a: V2, b: V2, o2: V2| {
            let (pa, mut pb, mut pc) = ([a[0], a[1], 0.0], [b[0], b[1], 0.0], [a[0], a[1], 64.0]);
            if dot(cross(sub(pc, pa), sub(pb, pa)), [o2[0], o2[1], 0.0]) < 0.0 {
                std::mem::swap(&mut pb, &mut pc);
            }
            [pa, pb, pc].iter().map(|p| format!("({} {} {})", p[0], p[1], p[2])).collect::<Vec<_>>().join(" ")
        };
        let planes = [
            plane([0.0, 0.0], end, out),
            plane(o, [o[0] + end[0], o[1] + end[1]], [-out[0], -out[1]]),
            plane([0.0, 0.0], o, [-d[0], -d[1]]),
            plane(end, [end[0] + o[0], end[1] + o[1]], d),
        ];
        let mut sides = brushedit::side_kvs(&base);
        for (k, pl) in planes.iter().enumerate() {
            for kv in sides[k + 2].iter_mut() {
                if kv.0 == "plane" {
                    kv.1 = pl.clone();
                }
            }
        }
        (crate::reshape::with_sides(&base, &sides), [out[0], out[1], 0.0])
    }

    #[test]
    fn holes_in_turned_walls_stand_on_whole_unit_planes() {
        let mut n = 100;
        for (dir, m) in [([1, 1], 181), ([26, 15], 8), ([245, 75], 1), ([1, 0], 256), ([0, 1], 256)] {
            let (text, nf) = turned(dir, m, &mut n);
            let full = crate::reshape::volume(&text).unwrap();
            let f = frame_of(&text, nf).unwrap_or_else(|| panic!("{dir:?}: no frame"));
            let sec = section(&text, &f);
            let (wlo, whi) = bbox2(&sec);
            let mid = (f.front + f.back) / 2.0;
            for shape in Shape::ALL {
                let c = ((wlo[0] + whi[0]) / 2.0).round();
                let (lo, hi) = match shape {
                    Shape::Arch => ([c - 40.0, 0.0], [c + 40.0, 128.0]),
                    Shape::Oval => ([c - 88.0, 64.0], [c + 88.0, 128.0]),
                    _ => ([c - 48.0, 32.0], [c + 48.0, 128.0]),
                };
                let hole = outline(shape, lo, hi, 0).unwrap();
                let hole = f.fit(&hole).unwrap_or_else(|| panic!("{dir:?} {shape:?}: does not fit"));
                assert_eq!(classify(&hole).0, shape, "{dir:?} {hole:?}");
                let edge = Edge::of(&[text.clone()], &f, &sec);
                let mut fresh = temp_ids();
                let pieces = cut_piece(&text, &f, &hole, &edge, &mut fresh).unwrap().unwrap();
                for p in &pieces {
                    let (fs, planes) = faces(p).unwrap();
                    assert_eq!(fs.len(), planes.iter().flatten().count(), "{dir:?} {shape:?}: every side has a face");
                    assert!(crate::reshape::thickness(p) >= 1.0 - 1e-6);
                    for kv in brushedit::side_kvs(p) {
                        let pl = &kv.iter().find(|x| x.0 == "plane").unwrap().1;
                        for x in pl.split(|c: char| c == '(' || c == ')' || c == ' ').filter(|x| !x.is_empty()) {
                            assert!(!x.contains('.'), "{dir:?} {shape:?}: plane off whole units: {pl}");
                        }
                    }
                }
                let vol: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum();
                assert!((vol - (full - area2(&hole) * f.through())).abs() < 0.05, "{dir:?} {shape:?}: volume {vol} vs {}", full - area2(&hole) * f.through());
                let mut k = 0;
                for i in 0..60 {
                    for j in 0..40 {
                        let q = [wlo[0] + (whi[0] - wlo[0]) * (i as f64 + 0.37) / 60.0, 192.0 * (j as f64 + 0.53) / 40.0];
                        let m = hole.len();
                        let mut inh = true;
                        let mut near = false;
                        for a in 0..m {
                            let (s, e) = (hole[a], hole[(a + 1) % m]);
                            let e2 = sub2(e, s);
                            let c = cross2(e2, sub2(q, s)) / (e2[0] * e2[0] + e2[1] * e2[1]).sqrt();
                            inh &= c > 0.0;
                            near |= c.abs() < 0.01;
                        }
                        let p = f.at(q, mid);
                        if near || !inside(&text, p, 0.01) {
                            continue;
                        }
                        let got = pieces.iter().filter(|s| inside(s, p, 1e-6)).count();
                        assert_eq!(got, if inh { 0 } else { 1 }, "{dir:?} {shape:?}: point {q:?}");
                        k += 1;
                    }
                }
                assert!(k > 1000, "{dir:?}: {k} points");
                // read back from the pieces
                let secs: Vec<Vec<V2>> = pieces.iter().map(|p| section(p, &f)).collect();
                let o = hull2(secs.iter().flatten().copied().collect());
                let back = uncovered(&o, &secs).unwrap();
                assert_eq!(back.len(), 1, "{dir:?} {shape:?}: {back:?}\nsections {secs:?}");
                assert_eq!(classify(&back[0]).0, shape);
                assert!(back[0].iter().all(|q| f.lift(*q).is_some()), "{dir:?} {shape:?}: holes read back stand on whole-unit points");
                let (a, b) = (bbox2(&back[0]), bbox2(&hole));
                assert!((0..2).all(|x| (a.0[x] - b.0[x]).abs() < 1e-3 && (a.1[x] - b.1[x]).abs() < 1e-3), "{dir:?} {shape:?}: {a:?} vs {b:?}");
                println!("{dir:?} {shape:?}: {} pieces, width {:.3}", pieces.len(), b.1[0] - b.0[0]);
            }
        }
    }

    /// A wall along `along`, `len` long and `thick` thick, its upright sides through points rounded to
    /// thousandths as a free turn writes them (whole units when the direction and sizes are whole).
    fn slab(along: V2, len: f64, thick: f64, n: &mut u64) -> (String, V3) {
        let base = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 192.0], "BRICK/BRICKWALL001A", n);
        let r3 = |x: f64| (x * 1000.0).round() / 1000.0;
        let l = (along[0] * along[0] + along[1] * along[1]).sqrt();
        let d = [along[0] / l, along[1] / l];
        let out = [d[1], -d[0]];
        let o = [r3(-out[0] * thick), r3(-out[1] * thick)];
        let end = [r3(d[0] * len), r3(d[1] * len)];
        let plane = |a: V2, b: V2, o2: V2| {
            let (pa, mut pb, mut pc) = ([a[0], a[1], 0.0], [b[0], b[1], 0.0], [a[0], a[1], 64.0]);
            if dot(cross(sub(pc, pa), sub(pb, pa)), [o2[0], o2[1], 0.0]) < 0.0 {
                std::mem::swap(&mut pb, &mut pc);
            }
            [pa, pb, pc].iter().map(|p| format!("({} {} {})", crate::reshape::num(p[0]), crate::reshape::num(p[1]), crate::reshape::num(p[2]))).collect::<Vec<_>>().join(" ")
        };
        let planes = [
            plane([0.0, 0.0], end, out),
            plane(o, [o[0] + end[0], o[1] + end[1]], [-out[0], -out[1]]),
            plane([0.0, 0.0], o, [-d[0], -d[1]]),
            plane(end, [end[0] + o[0], end[1] + o[1]], d),
        ];
        let mut sides = brushedit::side_kvs(&base);
        for (k, pl) in planes.iter().enumerate() {
            for kv in sides[k + 2].iter_mut() {
                if kv.0 == "plane" {
                    kv.1 = pl.clone();
                }
            }
        }
        (crate::reshape::with_sides(&base, &sides), [out[0], out[1], 0.0])
    }

    /// Of the upright planes the cut added, the largest distance along the wall between where one meets
    /// the front face and where it meets the back face.
    fn back_shift(pieces: &[String], wall: &str, f: &Frame) -> f64 {
        let tt = [-f.n[1], f.n[0], 0.0];
        let own: Vec<brush::Plane> = faces(wall).unwrap().1.into_iter().flatten().collect();
        let mut worst: f64 = 0.0;
        for p in pieces {
            let (_, planes) = faces(p).unwrap();
            for pl in planes.iter().flatten() {
                let (nn, dd) = (pl.n, pl.d);
                if nn[2].abs() > 1e-9 || dot(nn, tt).abs() < 0.5 || own.iter().any(|o| dot(o.n, nn) > 1.0 - 1e-12 && (o.d - dd).abs() < 1e-6) {
                    continue;
                }
                let at = |w: f64| (dd - w * dot(nn, f.n)) / dot(nn, tt);
                worst = worst.max((at(f.front) - at(f.back)).abs());
            }
        }
        worst
    }

    #[test]
    fn a_hole_runs_square_through_turned_walls_of_any_thickness() {
        let mut n = 100;
        // a wall whose normal is the whole-number direction (128, 1), 256 thick: exactly square
        let mut walls: Vec<(String, V2, f64, f64)> = vec![([-1.0, 128.0], 2.0 * 16385.0f64.sqrt(), 256.0)].into_iter().map(|(a, l, t)| (String::new(), a, l, t)).collect();
        // and turned walls at awkward angles, written as a free turn writes them
        let mut seed = 12345u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for thick in [16.0, 64.0, 256.0] {
            for _ in 0..4 {
                let a = rnd() * std::f64::consts::TAU;
                walls.push((String::new(), [a.cos(), a.sin()], 320.0, thick));
            }
        }
        for (k, (_, along, len, thick)) in walls.into_iter().enumerate() {
            let (text, nf) = slab(along, len, thick, &mut n);
            let f = frame_of(&text, nf).unwrap_or_else(|| panic!("{k}: no frame"));
            let pred = f.shift();
            if k == 0 {
                assert_eq!(f.d, [128.0, 1.0, 0.0], "the exact direction of the normal");
                assert!(pred < 1e-9, "square through: {pred}");
                // the nearest direction with components up to 64 is (64, 1): two units off at the back
                let old = Frame { d: [64.0, 1.0, 0.0], ..f };
                assert!((old.shift() - 2.0).abs() < 0.05 && old.shift() >= 0.5, "{}", old.shift());
            }
            assert!(pred < 0.5, "{k} {along:?} {thick}: predicted shift {pred}");
            let sec = section(&text, &f);
            let (wlo, whi) = bbox2(&sec);
            let c = ((wlo[0] + whi[0]) / 2.0).round();
            for shape in [Shape::Rect, Shape::Circle] {
                let hole = f.fit(&outline(shape, [c - 48.0, 32.0], [c + 48.0, 128.0], 0).unwrap()).unwrap_or_else(|| panic!("{k} {shape:?}: does not fit"));
                let edge = Edge::of(&[text.clone()], &f, &sec);
                let pieces = cut_piece(&text, &f, &hole, &edge, &mut temp_ids()).unwrap().unwrap();
                let got = back_shift(&pieces, &text, &f);
                assert!((got - pred).abs() < 1e-6 && got < 0.5, "{k} {along:?} {thick} {shape:?}: shift at the back {got}, predicted {pred}");
                let vol: f64 = pieces.iter().map(|p| crate::reshape::volume(p).unwrap()).sum();
                let full = crate::reshape::volume(&text).unwrap();
                assert!((vol - (full - area2(&hole) * f.through())).abs() < 0.05, "{k} {shape:?}: volume");
                for p in &pieces {
                    let (fs, planes) = faces(p).unwrap();
                    assert_eq!(fs.len(), planes.iter().flatten().count(), "{k} {shape:?}: every side has a face");
                }
            }
            println!("{k}: along {along:?} thick {thick}: d {:?}, shift {pred:.2e}", f.d);
        }
    }
}
