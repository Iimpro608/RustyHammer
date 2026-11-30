//! «Цоколь»: a low stone block under a room or a free-standing wall built on bare ground. Walls standing
//! in the ground cut the ground brushes' faces along their foot, and every such joint is a t-junction
//! vbsp has to patch (two rooms cost about +270 indices of BSP lump 39 on Widows Field, against +63 on
//! a block). The block's top stands over the highest ground under it, its bottom under the lowest; the
//! walls stand on its top, a ledge in from its edges, so their corners never land on its edges.
//! A plinth next to an existing one takes its top, and where the two make one rectangle they become one
//! block.

use bevy::prelude::*;

use super::parts::{Built, Part, Slab};
use super::{geom, ground, room, Found};
use super::geom::{add2, left, mul2, sub2, unit2, V2};

/// How far the block stands out past the walls' faces.
pub const LEDGE: f64 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn of(poly: &[V2]) -> Option<Rect> {
        if poly.len() != 4 {
            return None;
        }
        let r = Rect {
            x0: poly.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
            y0: poly.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
            x1: poly.iter().map(|p| p[0]).fold(f64::MIN, f64::max),
            y1: poly.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
        };
        let corner = |p: &V2| ((p[0] - r.x0).abs() < 0.01 || (p[0] - r.x1).abs() < 0.01) && ((p[1] - r.y0).abs() < 0.01 || (p[1] - r.y1).abs() < 0.01);
        poly.iter().all(corner).then_some(r)
    }
    fn poly(&self) -> Vec<V2> {
        room::rect([self.x0, self.y0], [self.x1, self.y1])
    }
    fn area(&self) -> f64 {
        (self.x1 - self.x0).max(0.0) * (self.y1 - self.y0).max(0.0)
    }
    /// Overlapping or touching along a side longer than a unit.
    fn meets(&self, o: &Rect) -> bool {
        let ox = self.x1.min(o.x1) - self.x0.max(o.x0);
        let oy = self.y1.min(o.y1) - self.y0.max(o.y0);
        (ox >= -0.01 && oy > 1.0) || (oy >= -0.01 && ox > 1.0)
    }
    /// The two as one rectangle, when they are one.
    fn union(&self, o: &Rect) -> Option<Rect> {
        let same = |a: f64, b: f64| (a - b).abs() < 0.01;
        let u = Rect { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) };
        let fits = (same(self.y0, o.y0) && same(self.y1, o.y1) && self.x1.min(o.x1) >= self.x0.max(o.x0) - 0.01)
            || (same(self.x0, o.x0) && same(self.x1, o.x1) && self.y1.min(o.y1) >= self.y0.max(o.y0) - 0.01);
        fits.then_some(u)
    }
    /// What is left of this one beside `o`, when `o` covers a whole strip of it.
    fn minus(&self, o: &Rect) -> Rect {
        let mut r = *self;
        if o.y0 <= r.y0 + 0.01 && o.y1 >= r.y1 - 0.01 {
            if o.x0 <= r.x0 + 0.01 && o.x1 > r.x0 {
                r.x0 = r.x0.max(o.x1);
            } else if o.x1 >= r.x1 - 0.01 && o.x0 < r.x1 {
                r.x1 = r.x1.min(o.x0);
            }
        } else if o.x0 <= r.x0 + 0.01 && o.x1 >= r.x1 - 0.01 {
            if o.y0 <= r.y0 + 0.01 && o.y1 > r.y0 {
                r.y0 = r.y0.max(o.y1);
            } else if o.y1 >= r.y1 - 0.01 && o.y0 < r.y1 {
                r.y1 = r.y1.min(o.y0);
            }
        }
        r
    }
}

/// Lowest and highest ground under a polygon, sampled every 32 units over its box.
pub fn ground_span(world: &World, poly: &[V2]) -> Option<(f64, f64)> {
    let (x0, y0) = (poly.iter().map(|p| p[0]).fold(f64::MAX, f64::min), poly.iter().map(|p| p[1]).fold(f64::MAX, f64::min));
    let (x1, y1) = (poly.iter().map(|p| p[0]).fold(f64::MIN, f64::max), poly.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
    let (nx, ny) = (((x1 - x0) / 32.0).ceil().max(1.0) as usize, ((y1 - y0) / 32.0).ceil().max(1.0) as usize);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for i in 0..=nx {
        for j in 0..=ny {
            let p = [x0 + (x1 - x0) * i as f64 / nx as f64, y0 + (y1 - y0) * j as f64 / ny as f64];
            if poly.len() > 4 && !room::inside(poly, p) {
                continue;
            }
            if let Some(z) = ground(world, p, 1e5) {
                lo = lo.min(z);
                hi = hi.max(z);
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

pub struct Plinth {
    /// Plinths replaced by a bigger one.
    pub remove: Vec<u64>,
    pub add: Vec<Built>,
    /// Where the walls stand.
    pub top: f64,
}

fn block(poly: Vec<V2>, z0: f64, z1: f64, top: &str, side: &str, group: Option<String>) -> Built {
    Built { part: Part::Slab(Slab { kind: "found".into(), poly, z0, z1, top: top.into(), bottom: geom::NODRAW.into(), rim: side.into(), holes: vec![] }), group }
}

fn plinths(parts: &[Found]) -> Vec<(u64, Slab, Option<String>)> {
    parts
        .iter()
        .filter_map(|f| match &f.built.part {
            Part::Slab(s) if s.kind == "found" => Some((f.ent, s.clone(), f.built.group.clone())),
            _ => None,
        })
        .collect()
}

/// The plinth under a rectangular room with corners `a`, `b` (wall centrelines) and walls `t` thick.
#[allow(clippy::too_many_arguments)]
pub fn under_room(world: &World, parts: &[Found], a: V2, b: V2, t: f64, h: f64, sink: f64, top_mat: &str, side_mat: &str, group: &str) -> Result<Plinth, String> {
    let e = t / 2.0 + LEDGE;
    let mut f = Rect { x0: a[0].min(b[0]) - e, y0: a[1].min(b[1]) - e, x1: a[0].max(b[0]) + e, y1: a[1].max(b[1]) + e };
    let (lo, hi) = ground_span(world, &f.poly()).ok_or("под комнатой нет земли")?;
    let need = (hi + h).round();
    let mut z0 = (lo - sink).floor();
    let mut top = need;
    let mut remove = Vec::new();
    // a plinth already here, high enough over this ground: one level, and one block where they make one
    for (ent, s, g) in plinths(parts) {
        let Some(p) = Rect::of(&s.poly) else { continue };
        if !f.meets(&p) || s.z1 < hi + 1.0 {
            continue;
        }
        top = s.z1;
        if let Some(u) = f.union(&p) {
            remove.push(ent);
            z0 = z0.min(s.z0);
            let add = vec![block(u.poly(), z0, top, &s.top, &s.rim, g)];
            return Ok(Plinth { remove, add, top });
        }
        f = f.minus(&p);
    }
    let add = if f.area() >= 16.0 * 16.0 { vec![block(f.poly(), z0, top, top_mat, side_mat, Some(group.to_string()))] } else { vec![] };
    Ok(Plinth { remove, add, top })
}

/// The plinth under a free-standing wall from `a` to `b`: a strip a ledge wider than the wall, past its
/// ends where they stand free, up to them where they stand on a plinth already.
#[allow(clippy::too_many_arguments)]
pub fn under_wall(world: &World, parts: &[Found], a: V2, b: V2, t: f64, h: f64, sink: f64, top_mat: &str, side_mat: &str) -> Result<Plinth, String> {
    let d = unit2(sub2(b, a));
    let n = left(d);
    let w2 = t / 2.0 + LEDGE;
    let existing = plinths(parts);
    let on = |p: V2| existing.iter().find(|(_, s, _)| room::inside(&s.poly, p)).map(|(_, s, _)| s.z1);
    let (ta, tb) = (on(a), on(b));
    let ea = if ta.is_some() { 0.0 } else { w2 };
    let eb = if tb.is_some() { 0.0 } else { w2 };
    let (p0, p1) = (sub2(a, mul2(d, ea)), add2(b, mul2(d, eb)));
    let poly = vec![sub2(p0, mul2(n, w2)), sub2(p1, mul2(n, w2)), add2(p1, mul2(n, w2)), add2(p0, mul2(n, w2))];
    let (lo, hi) = ground_span(world, &poly).ok_or("под стеной нет земли")?;
    let top = match ta.or(tb) {
        Some(z) if z >= hi + 1.0 => z,
        _ => (hi + h).round(),
    };
    Ok(Plinth { remove: vec![], add: vec![block(poly, (lo - sink).floor(), top, top_mat, side_mat, None)], top })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_join_and_trim() {
        let a = Rect { x0: 0.0, y0: 0.0, x1: 100.0, y1: 50.0 };
        let b = Rect { x0: 90.0, y0: 0.0, x1: 200.0, y1: 50.0 };
        assert_eq!(a.union(&b), Some(Rect { x0: 0.0, y0: 0.0, x1: 200.0, y1: 50.0 }));
        let c = Rect { x0: 90.0, y0: -20.0, x1: 200.0, y1: 80.0 };
        assert_eq!(a.union(&c), None);
        assert_eq!(c.minus(&Rect { x0: 0.0, y0: -50.0, x1: 100.0, y1: 100.0 }), Rect { x0: 100.0, y0: -20.0, x1: 200.0, y1: 80.0 });
        assert!(a.meets(&Rect { x0: 100.0, y0: 10.0, x1: 150.0, y1: 40.0 }));
        assert!(!a.meets(&Rect { x0: 100.0, y0: 50.0, x1: 150.0, y1: 90.0 }));
        assert_eq!(Rect::of(&a.poly()), Some(a));
    }
}
