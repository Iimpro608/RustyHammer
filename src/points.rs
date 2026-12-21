//! Placing by points: clicks on the ground make an open line (a river, a road) or a closed outline (a lake, a
//! level patch). One input for every such tool: a click adds a point, a press on a point drags it, a press on a
//! segment puts a new point there, Backspace takes the last one back, Enter or a double click finishes the line,
//! a click on the first point closes the outline. Once finished the points stay movable; each move rebuilds.

use crate::brush::V3;

/// A second click within this time and distance of the first finishes the line.
const DOUBLE_S: f64 = 0.4;
const DOUBLE_D: f64 = 24.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Points {
    pub pts: Vec<V3>,
    /// Width at each point (open lines); the same length as `pts`.
    pub widths: Vec<f64>,
    pub closed: bool,
    pub finished: bool,
    pub drag: Option<usize>,
    /// The point last clicked or dragged: its own width is what the card shows.
    pub active: Option<usize>,
    /// A drag moved its point since the press.
    pub moved: bool,
    last: Option<(f64, [f64; 2])>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    None,
    Changed,
    Finished,
}

fn d2(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Distance from (x, y) to segment a–b in plan, and where along it (0..1).
pub fn seg_dist(a: V3, b: V3, x: f64, y: f64) -> (f64, f64) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = (dx * dx + dy * dy).max(1e-9);
    let t = (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0);
    (((a[0] + dx * t - x).powi(2) + (a[1] + dy * t - y).powi(2)).sqrt(), t)
}

impl Points {
    pub fn new(closed: bool) -> Self {
        Self { closed, ..Default::default() }
    }

    pub fn from(pts: Vec<V3>, widths: Vec<f64>, closed: bool) -> Self {
        Self { pts, widths, closed, finished: true, ..Default::default() }
    }

    fn segments(&self) -> usize {
        match self.pts.len() {
            0 | 1 => 0,
            n if self.closed && self.finished => n,
            n => n - 1,
        }
    }

    /// The segment nearest to (x, y) within `grab`, and the point on it.
    fn on_segment(&self, at: V3, grab: f64) -> Option<(usize, V3)> {
        let n = self.pts.len();
        (0..self.segments())
            .map(|i| {
                let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
                let (d, t) = seg_dist(a, b, at[0], at[1]);
                (d, i, t)
            })
            .filter(|(d, _, t)| *d < grab && *t > 0.05 && *t < 0.95)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i, _)| (i, at))
    }

    /// A press of the left button at `at` (seconds `now`). `width` is a new point's width; `close` says whether
    /// a click on the first point may close the outline.
    pub fn press(&mut self, at: V3, grab: f64, now: f64, width: f64, close: bool) -> Event {
        self.moved = false;
        let near = self.pts.iter().enumerate().filter(|(_, p)| d2(**p, at) < grab).min_by(|a, b| d2(*a.1, at).total_cmp(&d2(*b.1, at))).map(|(i, _)| i);
        if !self.finished {
            let double = self.last.is_some_and(|(t, p)| now - t < DOUBLE_S && ((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2)).sqrt() < DOUBLE_D);
            self.last = Some((now, [at[0], at[1]]));
            if double && self.pts.len() >= 2 {
                self.last = None;
                self.drag = None;
                return self.finish(false);
            }
            if near == Some(0) && close && self.pts.len() >= 3 {
                self.drag = None;
                return self.finish(true);
            }
        }
        if let Some(i) = near {
            self.drag = Some(i);
            self.active = Some(i);
            return Event::None;
        }
        if let Some((i, p)) = self.on_segment(at, grab) {
            let w = if self.widths.is_empty() { width } else { (self.widths[i] + self.widths[(i + 1) % self.widths.len()]) / 2.0 };
            self.pts.insert(i + 1, p);
            self.widths.insert(i + 1, w);
            self.drag = Some(i + 1);
            self.active = Some(i + 1);
            self.moved = true;
            return Event::Changed;
        }
        if self.finished {
            return Event::None;
        }
        self.pts.push(at);
        self.widths.push(width);
        self.drag = Some(self.pts.len() - 1);
        self.active = self.drag;
        Event::Changed
    }

    pub fn drag_to(&mut self, at: V3) -> Event {
        let Some(i) = self.drag.filter(|&i| i < self.pts.len()) else { return Event::None };
        if d2(self.pts[i], at) < 1e-6 && (self.pts[i][2] - at[2]).abs() < 1e-6 {
            return Event::None;
        }
        self.pts[i] = at;
        self.moved = true;
        Event::Changed
    }

    /// The button let go; true when a finished shape's point was moved or added and the thing must be rebuilt.
    pub fn release(&mut self) -> bool {
        let was = self.drag.take().is_some();
        let m = std::mem::take(&mut self.moved);
        was && m && self.finished
    }

    pub fn pop(&mut self) -> Event {
        if self.pts.pop().is_none() {
            return Event::None;
        }
        self.widths.truncate(self.pts.len());
        self.drag = None;
        self.active = self.active.filter(|&i| i < self.pts.len());
        Event::Changed
    }

    /// Enter: an open line needs two points, an outline three.
    pub fn enter(&mut self, closed: bool) -> Event {
        if self.pts.len() < if closed { 3 } else { 2 } {
            return Event::None;
        }
        self.finish(closed)
    }

    fn finish(&mut self, closed: bool) -> Event {
        // the double click's second press can land a hair off the last point and add a stray one
        while self.pts.len() > 2 && d2(self.pts[self.pts.len() - 1], self.pts[self.pts.len() - 2]) < DOUBLE_D {
            self.pts.pop();
            self.widths.pop();
        }
        self.closed = closed;
        self.finished = true;
        self.drag = None;
        Event::Finished
    }

    /// Length of each segment in plan.
    pub fn lengths(&self) -> Vec<(V3, f64)> {
        let n = self.pts.len();
        (0..self.segments())
            .map(|i| {
                let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
                ([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0], d2(a, b))
            })
            .collect()
    }
}

/// Snaps a point to the grid in plan (`step` 1 leaves it).
pub fn snap(p: V3, step: f64) -> V3 {
    if step <= 1.0 {
        return p;
    }
    [(p[0] / step).round() * step, (p[1] / step).round() * step, p[2]]
}

/// The most samples a curve takes: a line longer than this many steps is sampled more sparsely.
pub const CURVE_SAMPLES: f64 = 20_000.0;

/// Catmull-Rom through the points, sampled about every `step` units (at most [`CURVE_SAMPLES`] in all), with the
/// width carried along. A closed outline wraps around; its last sample is not repeated.
pub fn curve(pts: &[V3], widths: &[f64], closed: bool, step: f64) -> Vec<(V3, f64)> {
    let n = pts.len();
    let ring = if closed && n > 2 { n } else { n.saturating_sub(1) };
    let total: f64 = (0..ring).map(|i| d2(pts[i], pts[(i + 1) % n])).filter(|x| x.is_finite()).sum();
    let step = step.max(total / CURVE_SAMPLES);
    let w = |i: usize| widths.get(i).copied().unwrap_or(0.0);
    if n < 2 {
        return pts.iter().enumerate().map(|(i, p)| (*p, w(i))).collect();
    }
    let at = |i: isize| -> V3 {
        if closed {
            pts[i.rem_euclid(n as isize) as usize]
        } else {
            pts[i.clamp(0, n as isize - 1) as usize]
        }
    };
    let segs = if closed { n } else { n - 1 };
    let mut out = vec![(pts[0], w(0))];
    for i in 0..segs as isize {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let (w1, w2) = (w(i as usize), w((i as usize + 1) % n));
        let len = d2(p1, p2);
        let k = ((len / step).ceil() as usize).max(1);
        for j in 1..=k {
            if closed && i as usize == segs - 1 && j == k {
                break;
            }
            let t = j as f64 / k as f64;
            let (t2, t3) = (t * t, t * t * t);
            let c = |a: usize| 0.5 * (2.0 * p1[a] + (p2[a] - p0[a]) * t + (2.0 * p0[a] - 5.0 * p1[a] + 4.0 * p2[a] - p3[a]) * t2 + (3.0 * p1[a] - p0[a] - 3.0 * p2[a] + p3[a]) * t3);
            out.push(([c(0), c(1), c(2)], w1 + (w2 - w1) * t));
        }
    }
    out
}

/// Signed area of a polygon in plan; positive when counter-clockwise.
pub fn area(poly: &[[f64; 2]]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum::<f64>() / 2.0
}

pub fn inside(poly: &[[f64; 2]], x: f64, y: f64) -> bool {
    let n = poly.len();
    let mut c = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            c = !c;
        }
        j = i;
    }
    c
}

/// Distance from (x, y) to the polygon's border, positive inside.
pub fn signed_poly(poly: &[[f64; 2]], x: f64, y: f64) -> f64 {
    let n = poly.len();
    let d = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            seg_dist([a[0], a[1], 0.0], [b[0], b[1], 0.0], x, y).0
        })
        .fold(f64::MAX, f64::min);
    if inside(poly, x, y) { d } else { -d }
}

fn cross(o: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Strictly convex and counter-clockwise, with no edge shorter than a unit.
pub fn convex(poly: &[[f64; 2]]) -> bool {
    let n = poly.len();
    n >= 3
        && (0..n).all(|i| {
            let (a, b, c) = (poly[i], poly[(i + 1) % n], poly[(i + 2) % n]);
            cross(a, b, c) > 1e-6 && ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)) >= 1.0
        })
}

/// Splits a simple polygon into convex pieces: ear clipping, then neighbours merged while the union stays
/// convex. The input may be in either winding; pieces come out counter-clockwise.
pub fn convex_pieces(poly: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
    let mut p: Vec<[f64; 2]> = Vec::with_capacity(poly.len());
    for v in poly {
        if p.last().is_none_or(|l: &[f64; 2]| (l[0] - v[0]).abs() > 1e-9 || (l[1] - v[1]).abs() > 1e-9) {
            p.push(*v);
        }
    }
    while p.len() > 1 && p[0] == p[p.len() - 1] {
        p.pop();
    }
    if p.len() < 3 {
        return Vec::new();
    }
    if area(&p) < 0.0 {
        p.reverse();
    }
    // ear clipping on indices
    let mut idx: Vec<usize> = (0..p.len()).collect();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < 100_000 {
        guard += 1;
        let m = idx.len();
        let mut cut = None;
        for k in 0..m {
            let (a, b, c) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            if cross(p[a], p[b], p[c]) <= 1e-9 {
                continue;
            }
            let ear = idx.iter().all(|&o| {
                if o == a || o == b || o == c {
                    return true;
                }
                !(cross(p[a], p[b], p[o]) >= 0.0 && cross(p[b], p[c], p[o]) >= 0.0 && cross(p[c], p[a], p[o]) >= 0.0)
            });
            if ear {
                cut = Some(k);
                break;
            }
        }
        // nothing clean to cut (a self-touching outline): drop the flattest vertex and go on
        let k = cut.unwrap_or_else(|| {
            (0..m).min_by(|&i, &j| {
                let f = |k: usize| cross(p[idx[(k + m - 1) % m]], p[idx[k]], p[idx[(k + 1) % m]]).abs();
                f(i).total_cmp(&f(j))
            }).unwrap_or(0)
        });
        if cut.is_some() {
            tris.push([idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]]);
        }
        idx.remove(k);
    }
    if idx.len() == 3 && cross(p[idx[0]], p[idx[1]], p[idx[2]]) > 1e-9 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    let mut polys: Vec<Vec<usize>> = tris.into_iter().map(|t| t.to_vec()).collect();
    // merge across shared edges while convex
    let pts = |v: &[usize]| v.iter().map(|&i| p[i]).collect::<Vec<_>>();
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for i in 0..polys.len() {
            for j in i + 1..polys.len() {
                let (a, b) = (&polys[i], &polys[j]);
                for ea in 0..a.len() {
                    let (u, v) = (a[ea], a[(ea + 1) % a.len()]);
                    let Some(eb) = (0..b.len()).find(|&k| b[k] == v && b[(k + 1) % b.len()] == u) else { continue };
                    // a without edge u-v, b's other vertices spliced in between u and v
                    let mut out: Vec<usize> = Vec::new();
                    for k in 0..a.len() {
                        out.push(a[(ea + 1 + k) % a.len()]);
                    }
                    // out starts at v and ends at u; b from after u round to before v
                    let mut k = (eb + 2) % b.len();
                    while b[k] != v {
                        out.push(b[k]);
                        k = (k + 1) % b.len();
                    }
                    if convex(&pts(&out)) {
                        polys[i] = out;
                        polys.remove(j);
                        merged = true;
                        break 'outer;
                    }
                }
            }
        }
    }
    polys.iter().map(|v| pts(v)).filter(|q| convex(q)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_add_drag_insert_and_finish() {
        let mut p = Points::new(false);
        assert_eq!(p.press([0.0, 0.0, 0.0], 40.0, 0.0, 200.0, true), Event::Changed);
        p.release();
        p.press([500.0, 0.0, 0.0], 40.0, 1.0, 200.0, true);
        p.release();
        p.press([500.0, 500.0, 0.0], 40.0, 2.0, 200.0, true);
        p.release();
        assert_eq!(p.pts.len(), 3);
        // a press on the middle of the first segment puts a point there
        assert_eq!(p.press([250.0, 10.0, 0.0], 40.0, 3.0, 200.0, true), Event::Changed);
        assert_eq!(p.pts.len(), 4);
        assert_eq!(p.pts[1], [250.0, 10.0, 0.0]);
        p.release();
        // dragging a point
        p.press([500.0, 5.0, 0.0], 40.0, 4.0, 200.0, true);
        assert_eq!(p.drag, Some(2));
        p.drag_to([520.0, 0.0, 0.0]);
        assert!(!p.release(), "not finished yet: nothing to rebuild");
        assert_eq!(p.pts[2], [520.0, 0.0, 0.0]);
        // back one
        p.pop();
        assert_eq!(p.pts.len(), 3);
        // a double click finishes the open line without a stray point
        p.press([900.0, 900.0, 0.0], 40.0, 10.0, 200.0, true);
        p.release();
        assert_eq!(p.press([902.0, 901.0, 0.0], 40.0, 10.2, 200.0, true), Event::Finished);
        assert!(p.finished && !p.closed);
        assert_eq!(p.pts.len(), 4);
        // after finishing, a moved point asks for a rebuild
        p.press([900.0, 900.0, 0.0], 40.0, 20.0, 200.0, true);
        p.drag_to([950.0, 900.0, 0.0]);
        assert!(p.release());
        // and a click in the open does not add a point
        assert_eq!(p.press([3000.0, 3000.0, 0.0], 40.0, 30.0, 200.0, true), Event::None);
        assert_eq!(p.pts.len(), 4);
    }

    #[test]
    fn a_click_on_the_first_point_closes() {
        let mut p = Points::new(true);
        for (k, q) in [[0.0, 0.0, 0.0], [400.0, 0.0, 0.0], [400.0, 400.0, 0.0]].iter().enumerate() {
            p.press(*q, 40.0, k as f64, 0.0, true);
            p.release();
        }
        assert_eq!(p.press([5.0, 5.0, 0.0], 40.0, 9.0, 0.0, true), Event::Finished);
        assert!(p.closed && p.pts.len() == 3);
        assert_eq!(p.lengths().len(), 3);
    }

    #[test]
    fn curves_pass_their_points() {
        let pts = [[0.0, 0.0, 0.0], [300.0, 100.0, 0.0], [600.0, 0.0, 0.0]];
        let c = curve(&pts, &[100.0, 200.0, 300.0], false, 16.0);
        for q in pts {
            assert!(c.iter().any(|(s, _)| d2(*s, q) < 1e-6));
        }
        assert!((c.last().unwrap().1 - 300.0).abs() < 1e-9);
        let c = curve(&[[0.0, 0.0, 0.0], [400.0, 0.0, 0.0], [400.0, 400.0, 0.0], [0.0, 400.0, 0.0]], &[], true, 32.0);
        assert!(d2(c[c.len() - 1].0, c[0].0) > 1.0, "the closing sample is not repeated");
    }

    #[test]
    fn convex_pieces_cover_the_polygon() {
        // an L: two convex pieces at least, area kept
        let l = [[0.0, 0.0], [400.0, 0.0], [400.0, 100.0], [100.0, 100.0], [100.0, 400.0], [0.0, 400.0]];
        let ps = convex_pieces(&l);
        assert!(ps.len() >= 2 && ps.iter().all(|q| convex(q)));
        let sum: f64 = ps.iter().map(|q| area(q)).sum();
        assert!((sum - area(&l)).abs() < 1e-6, "{sum}");
        // a smooth blob (clockwise input) comes out in few pieces
        let blob: Vec<[f64; 2]> = (0..48).map(|k| {
            let a = -(k as f64) / 48.0 * std::f64::consts::TAU;
            let r = 500.0 + 120.0 * (3.0 * a).sin();
            [r * a.cos(), r * a.sin()]
        }).collect();
        let ps = convex_pieces(&blob);
        let sum: f64 = ps.iter().map(|q| area(q)).sum();
        assert!((sum - area(&blob).abs()).abs() < 1e-3 && ps.len() < 30, "{} pieces, area {sum}", ps.len());
        assert!(signed_poly(&l, 50.0, 50.0) > 0.0 && signed_poly(&l, 300.0, 300.0) < 0.0);
    }
}
