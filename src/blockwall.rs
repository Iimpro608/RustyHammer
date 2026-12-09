//! «Блоки останавливают кисть»: a stroke changes only the ground that can be seen, in plan view, from where it
//! began without looking through a block. A wall stops the brush the way a newcomer expects; the ground behind it
//! is reached only round its end.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::brush::V3;
use crate::brushes::Brushes;
use crate::doc::SolidOwner;
use crate::editor::Editor;

/// A block rising no more than this over the ground is a floor slab or a kerb, not a wall: a player steps over it.
pub const STEP: f64 = 18.0;
/// A block whose bottom is this far over the ground is a roof, a deck or a beam: the ground under it stays open.
pub const HEAD: f64 = 72.0;
/// A sight line has to run this far through a block to count as blocked: ground right at a wall's face is the
/// near side's.
const PIERCE: f64 = 1.0;
/// A start point has to be this far inside a footprint to be under the block.
const INSIDE: f64 = 0.5;

/// A block seen from above: its outline (convex, counter-clockwise) with the outward unit normal of each edge, and
/// its height range.
#[derive(Clone, Debug)]
pub struct Foot {
    pts: Vec<[f64; 2]>,
    nrm: Vec<[f64; 2]>,
    lo: [f64; 2],
    hi: [f64; 2],
    z0: f64,
    z1: f64,
}

impl Foot {
    /// From a convex block's planes (outward normal, distance; inside is n·x <= d). None for a block that is not
    /// closed or has no area from above.
    pub fn from_planes(planes: &[([f64; 3], f64)]) -> Option<Foot> {
        let n = planes.len();
        let mut verts: Vec<[f64; 3]> = Vec::new();
        for i in 0..n {
            for j in i + 1..n {
                for k in j + 1..n {
                    let Some(p) = meet(planes[i], planes[j], planes[k]) else { continue };
                    if planes.iter().all(|(m, d)| m[0] * p[0] + m[1] * p[1] + m[2] * p[2] <= d + 0.01) {
                        verts.push(p);
                    }
                }
            }
        }
        if verts.len() < 4 {
            return None;
        }
        let z0 = verts.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
        let z1 = verts.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
        let pts = hull(verts.iter().map(|v| [v[0], v[1]]).collect());
        if pts.len() < 3 {
            return None;
        }
        let m = pts.len();
        let mut nrm = Vec::with_capacity(m);
        for i in 0..m {
            let (a, b) = (pts[i], pts[(i + 1) % m]);
            let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
            let l = (ex * ex + ey * ey).sqrt().max(1e-12);
            nrm.push([ey / l, -ex / l]);
        }
        let lo = pts.iter().fold([f64::MAX; 2], |b, p| [b[0].min(p[0]), b[1].min(p[1])]);
        let hi = pts.iter().fold([f64::MIN; 2], |b, p| [b[0].max(p[0]), b[1].max(p[1])]);
        Some(Foot { pts, nrm, lo, hi, z0, z1 })
    }

    /// The block stands as a wall for ground between heights `zlo` and `zhi`.
    fn stands(&self, zlo: f64, zhi: f64) -> bool {
        self.z1 > zlo + STEP && self.z0 < zhi + HEAD
    }

    /// (x, y) at least `INSIDE` within the outline.
    fn holds(&self, x: f64, y: f64) -> bool {
        if x < self.lo[0] || x > self.hi[0] || y < self.lo[1] || y > self.hi[1] {
            return false;
        }
        self.pts.iter().zip(&self.nrm).all(|(a, n)| n[0] * (x - a[0]) + n[1] * (y - a[1]) < -INSIDE)
    }

    /// The share of segment a→b inside the outline, as (t0, t1).
    fn clip(&self, a: [f64; 2], b: [f64; 2]) -> Option<(f64, f64)> {
        let d = [b[0] - a[0], b[1] - a[1]];
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (p, n) in self.pts.iter().zip(&self.nrm) {
            let num = n[0] * (p[0] - a[0]) + n[1] * (p[1] - a[1]);
            let den = n[0] * d[0] + n[1] * d[1];
            if den.abs() < 1e-12 {
                if num < 0.0 {
                    return None;
                }
                continue;
            }
            let t = num / den;
            if den > 0.0 {
                t1 = t1.min(t);
            } else {
                t0 = t0.max(t);
            }
            if t0 > t1 {
                return None;
            }
        }
        Some((t0, t1))
    }
}

/// The point where three planes meet.
fn meet(a: ([f64; 3], f64), b: ([f64; 3], f64), c: ([f64; 3], f64)) -> Option<[f64; 3]> {
    let cr = |u: [f64; 3], v: [f64; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let dot = |u: [f64; 3], v: [f64; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let (bc, ca, ab) = (cr(b.0, c.0), cr(c.0, a.0), cr(a.0, b.0));
    let det = dot(a.0, bc);
    if det.abs() < 1e-9 {
        return None;
    }
    Some([0, 1, 2].map(|k| (a.1 * bc[k] + b.1 * ca[k] + c.1 * ab[k]) / det))
}

/// Convex hull, counter-clockwise, without repeated or collinear points.
fn hull(mut p: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut h: Vec<[f64; 2]> = Vec::with_capacity(p.len() * 2);
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 { Box::new(p.iter()) } else { Box::new(p.iter().rev()) };
        for &q in it {
            while h.len() >= start + 2 && turn(h[h.len() - 2], h[h.len() - 1], q) <= 1e-9 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

/// The blocks near a stroke.
#[derive(Default, Clone, Debug)]
pub struct Walls {
    feet: Vec<Foot>,
}

impl Walls {
    #[cfg(test)]
    pub fn new(feet: Vec<Foot>) -> Walls {
        Walls { feet }
    }

    pub fn is_empty(&self) -> bool {
        self.feet.is_empty()
    }

    /// Ground point `p` can be seen from start `s` (both on the ground, Source space): no block stands on the
    /// line between them, `p` is not under one, and a block the stroke began under does not count.
    pub fn open(&self, s: V3, p: V3) -> bool {
        let (lo, hi) = ([s[0].min(p[0]), s[1].min(p[1])], [s[0].max(p[0]), s[1].max(p[1])]);
        let len = ((p[0] - s[0]).powi(2) + (p[1] - s[1]).powi(2)).sqrt();
        for f in &self.feet {
            if f.hi[0] < lo[0] || f.lo[0] > hi[0] || f.hi[1] < lo[1] || f.lo[1] > hi[1] {
                continue;
            }
            if f.holds(s[0], s[1]) && f.stands(s[2], s[2]) {
                continue;
            }
            if len < 1e-6 {
                continue;
            }
            let Some((t0, t1)) = f.clip([s[0], s[1]], [p[0], p[1]]) else { continue };
            if (t1 - t0) * len < PIERCE {
                continue;
            }
            let (z0, z1) = (s[2] + (p[2] - s[2]) * t0, s[2] + (p[2] - s[2]) * t1);
            if f.stands(z0.min(z1), z0.max(z1)) {
                return false;
            }
        }
        true
    }
}

/// The option is on in the brush card.
pub fn on(world: &World) -> bool {
    world.get_resource::<crate::ui::UiState>().is_some_and(|u| u.terrain.walls)
}

/// The blocks that may stop a brush over the ground rectangle `lo`..`hi` (Source x/y), when the option is on.
pub fn near(world: &World, lo: [f64; 2], hi: [f64; 2]) -> Option<Walls> {
    on(world).then(|| gather(world, lo, hi, &mut HashMap::new()))
}

/// World and detail blocks over `lo`..`hi`; footprints are kept in `cache` by block id so a stroke works each
/// block out once. Water, zones, invisible walls and other tool blocks, hidden blocks and the ground itself do not
/// count, nor do blocks of other entities (doors, moving parts).
pub fn gather(world: &World, lo: [f64; 2], hi: [f64; 2], cache: &mut HashMap<u64, Option<Foot>>) -> Walls {
    let Some(b) = world.get_resource::<Brushes>() else { return Walls::default() };
    gather_from(b, world.get_resource::<Editor>(), lo, hi, cache)
}

/// [`gather`] for a system that holds the resources.
pub fn gather_from(b: &Brushes, ed: Option<&Editor>, lo: [f64; 2], hi: [f64; 2], cache: &mut HashMap<u64, Option<Foot>>) -> Walls {
    let mut feet = Vec::new();
    for id in b.in_columns([lo[0], lo[1], 0.0], [hi[0], hi[1], 0.0]) {
        let Some(i) = b.info.get(&id) else { continue };
        let g = &i.geo;
        if b.hidden.contains(&id) || g.hi[0] < lo[0] || g.lo[0] > hi[0] || g.hi[1] < lo[1] || g.lo[1] > hi[1] {
            continue;
        }
        let class = match &i.owner {
            SolidOwner::World => None,
            SolidOwner::Entity(e) => Some(ed.and_then(|ed| ed.doc.get(*e)).map(|x| x.class()).unwrap_or("")),
            SolidOwner::New { kv, .. } => Some(kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.as_str()).unwrap_or("")),
        };
        if !counts(g, class) {
            continue;
        }
        if let Some(f) = cache.entry(id).or_insert_with(|| Foot::from_planes(&g.planes)) {
            feet.push(f.clone());
        }
    }
    Walls { feet }
}

/// A block of the world (`class` None) or of an entity of that class can be a wall.
fn counts(g: &crate::scene::SolidGeo, class: Option<&str>) -> bool {
    !g.disp && !g.tools && !g.water && class.is_none_or(|c| c.eq_ignore_ascii_case("func_detail"))
}

/// The point of segment a–b nearest to (x, y) in plan, its height taken along the segment.
pub fn on_segment(a: V3, b: V3, x: f64, y: f64) -> V3 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 < 1e-12 { 0.0 } else { (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    [a[0] + dx * t, a[1] + dy * t, a[2] + (b[2] - a[2]) * t]
}

/// The point of the closed outline `poly` nearest to (x, y).
pub fn on_ring(poly: &[[f64; 2]], x: f64, y: f64) -> [f64; 2] {
    let mut best = (f64::MAX, [x, y]);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let q = on_segment([a[0], a[1], 0.0], [b[0], b[1], 0.0], x, y);
        let d = (q[0] - x).powi(2) + (q[1] - y).powi(2);
        if d < best.0 {
            best = (d, [q[0], q[1]]);
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An upright box, optionally turned `yaw` degrees about its middle.
    fn boxed(lo: V3, hi: V3, yaw: f64) -> Foot {
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        let (hx, hy) = ((hi[0] - lo[0]) / 2.0, (hi[1] - lo[1]) / 2.0);
        let (s, k) = yaw.to_radians().sin_cos();
        let side = |n: [f64; 2], h: f64| {
            let m = [n[0] * k - n[1] * s, n[0] * s + n[1] * k];
            ([m[0], m[1], 0.0], m[0] * c[0] + m[1] * c[1] + h)
        };
        let planes = vec![side([1.0, 0.0], hx), side([-1.0, 0.0], hx), side([0.0, 1.0], hy), side([0.0, -1.0], hy), ([0.0, 0.0, 1.0], hi[2]), ([0.0, 0.0, -1.0], -lo[2])];
        Foot::from_planes(&planes).expect("a box has a footprint")
    }

    /// A quay wall along x = 0, 16 thick and 200 high, the ground at 0 on both sides.
    fn quay() -> Walls {
        Walls::new(vec![boxed([-8.0, -500.0, -100.0], [8.0, 500.0, 200.0], 0.0)])
    }

    #[test]
    fn a_wall_between_the_start_and_the_point_stops_the_brush() {
        assert!(!quay().open([-100.0, 0.0, 0.0], [60.0, 20.0, 0.0]));
    }

    #[test]
    fn ground_on_the_starts_side_is_reached() {
        let w = quay();
        assert!(w.open([-100.0, 0.0, 0.0], [-20.0, 80.0, 0.0]));
        // right at the wall's face
        assert!(w.open([-100.0, 0.0, 0.0], [-8.0, 0.0, 0.0]));
    }

    #[test]
    fn ground_under_a_block_is_left_alone() {
        let w = quay();
        assert!(!w.open([-100.0, 0.0, 0.0], [0.0, 10.0, 0.0]));
        // unless the stroke began under it
        assert!(w.open([0.0, 0.0, 0.0], [2.0, 30.0, 0.0]));
    }

    #[test]
    fn a_block_floating_high_does_not_stop_the_brush() {
        // a bridge deck 200 over the ground
        let w = Walls::new(vec![boxed([-100.0, -100.0, 200.0], [100.0, 100.0, 216.0], 0.0)]);
        assert!(w.open([-300.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        assert!(w.open([0.0, 0.0, 0.0], [300.0, 0.0, 0.0]));
    }

    #[test]
    fn a_thin_slab_on_the_ground_does_not_stop_the_brush() {
        let w = Walls::new(vec![boxed([-100.0, -100.0, -4.0], [100.0, 100.0, 12.0], 0.0)]);
        assert!(w.open([-300.0, 0.0, 0.0], [300.0, 0.0, 0.0]));
        assert!(w.open([-300.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
    }

    #[test]
    fn a_turned_wall_is_its_real_shape() {
        // 16 thick, 400 long, turned 45 degrees: its box is about 300 across, the wall itself a thin diagonal
        let w = Walls::new(vec![boxed([-8.0, -200.0, -50.0], [8.0, 200.0, 200.0], 45.0)]);
        // the wall runs along y = -x: across it
        assert!(!w.open([-100.0, -100.0, 0.0], [100.0, 100.0, 0.0]));
        // inside the box, but on the start's side of the wall
        assert!(w.open([-100.0, -100.0, 0.0], [-40.0, -60.0, 0.0]));
        assert!(w.open([-120.0, -20.0, 0.0], [-20.0, -120.0, 0.0]));
    }

    #[test]
    fn around_the_end_of_a_wall_is_reached() {
        let w = Walls::new(vec![boxed([-8.0, 0.0, -50.0], [8.0, 500.0, 200.0], 0.0)]);
        assert!(w.open([-100.0, 0.0, 0.0], [100.0, -50.0, 0.0]));
        assert!(!w.open([-100.0, 100.0, 0.0], [100.0, 100.0, 0.0]));
    }

    #[test]
    fn a_dragged_stroke_keeps_to_its_start_side() {
        // the brush centre goes over the wall to the far side; what counts is where the stroke began
        let w = quay();
        let start = [-100.0, 0.0, 0.0];
        for cx in [-60.0, 0.0, 60.0, 120.0] {
            for dx in [-40.0, -20.0, 20.0, 40.0] {
                let p = [cx + dx, 10.0, 0.0];
                assert_eq!(w.open(start, p), p[0] <= -8.0, "point {p:?} with the brush at {cx}");
            }
        }
    }

    #[test]
    fn water_zones_and_moving_parts_are_not_walls() {
        let g = |f: fn(&mut crate::scene::SolidGeo)| {
            let mut g = crate::scene::SolidGeo { id: 1, lo: [0.0; 3], hi: [1.0; 3], planes: Vec::new(), disp: false, tools: false, trigger: false, clip: false, water: false };
            f(&mut g);
            g
        };
        let plain = g(|_| {});
        assert!(counts(&plain, None));
        assert!(counts(&plain, Some("func_detail")));
        assert!(!counts(&plain, Some("func_door")));
        assert!(!counts(&g(|g| g.water = true), None));
        assert!(!counts(&g(|g| { g.tools = true; g.trigger = true; }), None));
        assert!(!counts(&g(|g| { g.tools = true; g.clip = true; }), None));
        assert!(!counts(&g(|g| g.disp = true), None));
    }

    #[test]
    fn hull_of_a_box_is_its_four_corners() {
        let f = boxed([0.0, 0.0, 0.0], [10.0, 20.0, 5.0], 0.0);
        assert_eq!(f.pts.len(), 4);
        assert_eq!((f.z0, f.z1), (0.0, 5.0));
    }
}
