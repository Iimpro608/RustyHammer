//! «Цоколь»: a low block under a room or a free-standing wall built on bare ground. Walls standing
//! in the ground cut the ground brushes' faces along their foot, and every such joint is a t-junction
//! vbsp has to patch (two rooms cost about +270 indices of BSP lump 39 on Widows Field, against +63 on
//! a block). The block's top stands over the highest ground under it, its bottom under the lowest; the
//! walls stand on its top, flush with its edges or a ledge in from them.
//!
//! Which of the two a plinth is, is saved nowhere: it is read off its outline against its walls
//! ([`ledge_of`]), so a plinth keeps its ledge, or the lack of one, when its walls move.
//! A plinth next to an existing one takes its top, and where the two make one rectangle they become one
//! block.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::parts::{Built, Part, Slab};
use super::{geom, ground, room, Found};
use super::geom::{add2, dot2, left, mul2, sub2, unit2, V2, Wall};

/// How far a plinth that stands out goes past the walls' faces.
pub const LEDGE: f64 = 4.0;

/// The ledge of plinth `s` under walls `ws`: [`LEDGE`] or 0, by how far its sides stand past the walls'
/// faces. A side may stand anywhere when it is shared with another room or cut short beside another
/// plinth, so one side at either distance decides; a plinth with none is taken as an old one, with the
/// ledge.
pub fn ledge_of(s: &Slab, ws: &[Wall]) -> f64 {
    let ex = if Rect::of(&s.poly).is_some() || s.poly.len() < 2 { [1.0, 0.0] } else { unit2(sub2(s.poly[1], s.poly[0])) };
    let ey = left(ex);
    let to = |p: V2| [dot2(p, ex), dot2(p, ey)];
    let local: Vec<Wall> = ws.iter().map(|w| Wall { a: to(w.a), b: to(w.b), ..w.clone() }).collect();
    let (Some(p), Some(b)) = (Rect::of(&s.poly.iter().map(|q| to(*q)).collect::<Vec<_>>()), walls_box(&local, 0.0)) else { return LEDGE };
    let out = [b.x0 - p.x0, b.y0 - p.y0, p.x1 - b.x1, p.y1 - b.y1];
    if out.iter().any(|d| (d - LEDGE).abs() < 0.5) {
        LEDGE
    } else if out.iter().any(|d| d.abs() < 0.5) {
        0.0
    } else {
        LEDGE
    }
}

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
    Built { part: Part::Slab(Slab { kind: "found".into(), poly, z0, z1, top: top.into(), bottom: geom::NODRAW.into(), rim: side.into(), holes: vec![], ladders: vec![] }), group }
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
pub fn under_room(world: &World, parts: &[Found], a: V2, b: V2, t: f64, ledge: f64, h: f64, sink: f64, top_mat: &str, side_mat: &str, group: &str) -> Result<Plinth, String> {
    let rect = |l: f64| {
        let e = t / 2.0 + l;
        Rect { x0: a[0].min(b[0]) - e, y0: a[1].min(b[1]) - e, x1: a[0].max(b[0]) + e, y1: a[1].max(b[1]) + e }
    };
    // built against a plinth already here, the room takes its edge: the two become one block, not two
    // overlapping a ledge apart
    let next = plinths(parts).into_iter().find(|(_, s, _)| Rect::of(&s.poly).is_some_and(|p| rect(ledge).meets(&p)));
    let ledge = next
        .and_then(|(e, s, _)| {
            let ws = walls_on(parts, e);
            (!ws.is_empty()).then(|| ledge_of(&s, &ws))
        })
        .unwrap_or(ledge);
    let mut f = rect(ledge);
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

/// The strip under a wall from `a` to `b`, `t` thick, and the tops of the plinths its ends stand on. An end
/// standing on another plinth stops at it; a free end gets the ledge past it.
fn strip(others: &[(u64, Slab, Option<String>)], a: V2, b: V2, t: f64, ledge: f64) -> (Vec<V2>, Option<f64>, Option<f64>) {
    let d = unit2(sub2(b, a));
    let n = left(d);
    let w2 = t / 2.0 + ledge;
    let on = |p: V2| others.iter().find(|(_, s, _)| room::inside(&s.poly, p)).map(|(_, s, _)| s.z1);
    let (ta, tb) = (on(a), on(b));
    // a free wall's end face is at its end point: a flush strip stops there, one that stands out goes
    // round it as round the sides
    let free = if ledge > 0.0 { w2 } else { 0.0 };
    let ea = if ta.is_some() { 0.0 } else { free };
    let eb = if tb.is_some() { 0.0 } else { free };
    let (p0, p1) = (sub2(a, mul2(d, ea)), add2(b, mul2(d, eb)));
    (vec![sub2(p0, mul2(n, w2)), sub2(p1, mul2(n, w2)), add2(p1, mul2(n, w2)), add2(p0, mul2(n, w2))], ta, tb)
}

/// The plinth under a free-standing wall from `a` to `b`: a strip a ledge wider than the wall, past its
/// ends where they stand free, up to them where they stand on a plinth already.
#[allow(clippy::too_many_arguments)]
pub fn under_wall(world: &World, parts: &[Found], a: V2, b: V2, t: f64, ledge: f64, h: f64, sink: f64, top_mat: &str, side_mat: &str) -> Result<Plinth, String> {
    let (poly, ta, tb) = strip(&plinths(parts), a, b, t, ledge);
    let (lo, hi) = ground_span(world, &poly).ok_or("под стеной нет земли")?;
    let top = match ta.or(tb) {
        Some(z) if z >= hi + 1.0 => z,
        _ => (hi + h).round(),
    };
    Ok(Plinth { remove: vec![], add: vec![block(poly, (lo - sink).floor(), top, top_mat, side_mat, None)], top })
}

// ------------------------------------------------------------------------------------------ links
//
// A plinth belongs to the walls standing on it: their base on its top, the middle of each over it. A block
// whose group holds nothing else is a foundation of its own («Фундамент», or a plinth let go of its walls):
// walls stand on it, but it does not follow them.

fn slab_of(f: &Found) -> Option<&Slab> {
    match &f.built.part {
        Part::Slab(s) if s.kind == "found" => Some(s),
        _ => None,
    }
}

/// Plinths that can go with walls, with their slabs: not foundations of their own (alone in their group).
fn linkable(parts: &[Found]) -> Vec<(u64, &Slab)> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for g in parts.iter().filter_map(|f| f.built.group.as_deref()) {
        *count.entry(g).or_default() += 1;
    }
    parts.iter().filter_map(|f| slab_of(f).filter(|_| f.built.group.as_deref().is_none_or(|g| count[g] > 1)).map(|s| (f.ent, s))).collect()
}

fn link_of(cands: &[(u64, &Slab)], w: &Wall) -> Option<u64> {
    cands.iter().filter(|(_, s)| stands_on(w, s)).min_by(|x, y| room::poly_area(&x.1.poly).total_cmp(&room::poly_area(&y.1.poly))).map(|x| x.0)
}

/// Every wall standing on a plinth that goes with it: (wall, plinth).
pub fn links(parts: &[Found]) -> Vec<(u64, u64)> {
    let cands = linkable(parts);
    if cands.is_empty() {
        return Vec::new();
    }
    parts
        .iter()
        .filter_map(|f| match &f.built.part {
            Part::Wall(w) => link_of(&cands, w).map(|p| (f.ent, p)),
            _ => None,
        })
        .collect()
}

/// Inside a convex counter-clockwise outline, or within `tol` of it.
fn within(poly: &[V2], p: V2, tol: f64) -> bool {
    let n = poly.len();
    (0..n).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let l = geom::len2(sub2(b, a)).max(1e-9);
        geom::cross2(sub2(b, a), sub2(p, a)) / l >= -tol
    })
}

fn stands_on(w: &Wall, s: &Slab) -> bool {
    (w.base - s.z1).abs() <= 0.5 && within(&s.poly, mul2(add2(w.a, w.b), 0.5), 0.01)
}

/// The plinth wall `ent` stands on and that goes with it.
pub fn of_wall(parts: &[Found], ent: u64) -> Option<u64> {
    let f = parts.iter().find(|f| f.ent == ent)?;
    let Part::Wall(w) = &f.built.part else { return None };
    link_of(&linkable(parts), w)
}

/// The plinths under the walls of group `g`.
pub fn of_group(parts: &[Found], g: &str) -> Vec<u64> {
    let mine: HashSet<u64> = parts.iter().filter(|f| f.built.group.as_deref() == Some(g)).map(|f| f.ent).collect();
    let mut v: Vec<u64> = links(parts).into_iter().filter(|(w, _)| mine.contains(w)).map(|x| x.1).collect();
    v.sort();
    v.dedup();
    v
}

/// The walls on each plinth.
fn riders_all(parts: &[Found]) -> HashMap<u64, Vec<u64>> {
    let mut m: HashMap<u64, Vec<u64>> = HashMap::new();
    for (w, p) in links(parts) {
        m.entry(p).or_default().push(w);
    }
    m
}

fn walls_on(parts: &[Found], ent: u64) -> Vec<Wall> {
    riders(parts, ent).into_iter().filter_map(|w| parts.iter().find(|f| f.ent == w)).filter_map(|f| if let Part::Wall(w) = &f.built.part { Some(w.clone()) } else { None }).collect()
}

/// The walls standing on plinth `ent`.
pub fn riders(parts: &[Found], ent: u64) -> Vec<u64> {
    riders_all(parts).remove(&ent).unwrap_or_default()
}

/// Plinths that go with a set of parts: every one whose walls are all in it. (plinth, one of its walls)
pub fn taken_along(parts: &[Found], has: &dyn Fn(u64) -> bool) -> Vec<(u64, u64)> {
    let mut v: Vec<(u64, u64)> = riders_all(parts).into_iter().filter(|(_, r)| r.iter().all(|e| has(*e))).map(|(p, r)| (p, r[0])).collect();
    v.sort();
    v
}

/// What a delete of `gone` takes: the plinths left with no wall go too, a plinth still carrying a wall that
/// stays is kept.
pub fn deleted(parts: &[Found], gone: &[u64]) -> Vec<u64> {
    let on = riders_all(parts);
    let mut out: Vec<u64> = gone.iter().copied().filter(|e| on.get(e).is_none_or(|r| r.iter().all(|w| gone.contains(w)))).collect();
    for (p, _) in taken_along(parts, &|e| gone.contains(&e)) {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// Plinths a delete of `gone` keeps but leaves alone in their group, which would make them foundations of
/// their own: each goes over to the group of a wall still standing on it. (plinth, the same with that group)
pub fn kept_alone(parts: &[Found], gone: &[u64]) -> Vec<(u64, Built)> {
    let on = riders_all(parts);
    let mut out = Vec::new();
    for f in parts {
        let (Some(_), Some(g)) = (slab_of(f), f.built.group.as_deref()) else { continue };
        if gone.contains(&f.ent) {
            continue;
        }
        let rest = parts.iter().any(|x| x.ent != f.ent && !gone.contains(&x.ent) && x.built.group.as_deref() == Some(g));
        if rest {
            continue;
        }
        let stay = on.get(&f.ent).and_then(|r| r.iter().find(|w| !gone.contains(w))).and_then(|w| parts.iter().find(|x| x.ent == *w));
        if let Some(w) = stay {
            out.push((f.ent, Built { part: f.built.part.clone(), group: w.built.group.clone() }));
        }
    }
    out
}

/// A kept plinth that carried walls a delete of `gone` takes: cut back to the walls still standing on it, so
/// it does not stay under the removed room. `kept` are walls of `gone` written again for a room left standing,
/// as they are written (in that room's group, cut to the stretch it leans on). Rooms on it that no longer touch each other get a plinth each, in their own group;
/// the first piece is the one holding the plinth's own group, or the largest. Worked in the plinth's own axes,
/// so a turned one is cut square to itself. None when it keeps its outline.
pub fn fitted_after(parts: &[Found], e: u64, gone: &[u64], kept: &[(u64, Built)]) -> Option<Vec<(Vec<V2>, Option<String>)>> {
    let f = parts.iter().find(|x| x.ent == e)?;
    let s = slab_of(f)?;
    let on = riders_all(parts);
    let r = on.get(&e)?;
    let stay: Vec<(Wall, Option<String>)> = r
        .iter()
        .filter_map(|w| {
            let x = parts.iter().find(|x| x.ent == *w)?;
            let Part::Wall(wall) = &x.built.part else { return None };
            match kept.iter().find(|k| k.0 == *w) {
                Some((_, b)) => match &b.part {
                    Part::Wall(k) => Some((k.clone(), b.group.clone())),
                    _ => None,
                },
                None if !gone.contains(w) => Some((wall.clone(), x.built.group.clone())),
                None => None,
            }
        })
        .collect();
    if stay.len() == r.len() || stay.is_empty() {
        return None;
    }
    let ex = if Rect::of(&s.poly).is_some() || s.poly.len() < 2 { [1.0, 0.0] } else { unit2(sub2(s.poly[1], s.poly[0])) };
    let ey = left(ex);
    let to = |p: V2| [dot2(p, ex), dot2(p, ey)];
    let back = |q: V2| add2(mul2(ex, q[0]), mul2(ey, q[1]));
    let p = Rect::of(&s.poly.iter().map(|q| to(*q)).collect::<Vec<_>>())?;
    let all: Vec<Wall> = r.iter().filter_map(|w| parts.iter().find(|x| x.ent == *w)).filter_map(|x| if let Part::Wall(w) = &x.built.part { Some(w.clone()) } else { None }).collect();
    let ledge = ledge_of(s, &all);
    // one box per room standing on it, then boxes that meet joined
    let mut groups: Vec<Option<String>> = stay.iter().map(|x| x.1.clone()).collect();
    groups.sort();
    groups.dedup();
    let mut boxes: Vec<(Rect, Vec<Option<String>>)> = groups
        .into_iter()
        .filter_map(|g| {
            let ws: Vec<Wall> = stay.iter().filter(|x| x.1 == g).map(|x| Wall { a: to(x.0.a), b: to(x.0.b), ..x.0.clone() }).collect();
            let b = walls_box(&ws, ledge)?;
            let q = Rect { x0: p.x0.max(b.x0), y0: p.y0.max(b.y0), x1: p.x1.min(b.x1), y1: p.y1.min(b.y1) };
            (q.area() > 0.0).then(|| (q, vec![g]))
        })
        .collect();
    loop {
        let pair = (0..boxes.len()).find_map(|i| ((i + 1)..boxes.len()).find(|&j| boxes[i].0.meets(&boxes[j].0) || overlaps(&boxes[i].0, &boxes[j].0)).map(|j| (i, j)));
        let Some((i, j)) = pair else { break };
        let (b, gs) = boxes.remove(j);
        let a = &mut boxes[i];
        a.0 = Rect { x0: a.0.x0.min(b.x0), y0: a.0.y0.min(b.y0), x1: a.0.x1.max(b.x1), y1: a.0.y1.max(b.y1) };
        a.1.extend(gs);
    }
    let own = f.built.group.clone();
    boxes.sort_by(|a, b| (b.1.contains(&own)).cmp(&a.1.contains(&own)).then(b.0.area().total_cmp(&a.0.area())));
    let same = |q: &Rect| (q.x0 - p.x0).abs() + (q.y0 - p.y0).abs() + (q.x1 - p.x1).abs() + (q.y1 - p.y1).abs() < 1e-6;
    if boxes.is_empty() || (boxes.len() == 1 && same(&boxes[0].0)) {
        return None;
    }
    Some(
        boxes
            .into_iter()
            .map(|(q, gs)| {
                let g = if gs.contains(&own) { own.clone() } else { gs.into_iter().flatten().min() };
                (q.poly().into_iter().map(back).collect(), g)
            })
            .collect(),
    )
}

/// Two plinth outlines square to the axes that make one rectangle together, as one.
pub fn joined(a: &[V2], b: &[V2]) -> Option<Vec<V2>> {
    Rect::of(a)?.union(&Rect::of(b)?).map(|r| r.poly())
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

fn wall_box(w: &Wall, ledge: f64) -> Rect {
    let e = w.t / 2.0 + ledge;
    Rect { x0: w.a[0].min(w.b[0]) - e, y0: w.a[1].min(w.b[1]) - e, x1: w.a[0].max(w.b[0]) + e, y1: w.a[1].max(w.b[1]) + e }
}

fn walls_box(ws: &[Wall], ledge: f64) -> Option<Rect> {
    ws.iter().map(|w| wall_box(w, ledge)).reduce(|a, b| Rect { x0: a.x0.min(b.x0), y0: a.y0.min(b.y0), x1: a.x1.max(b.x1), y1: a.y1.max(b.y1) })
}

/// Plinths under the walls an edit writes again, refitted to them: `remove[i]` becomes `add[i]`. A free
/// wall's strip is laid again along the wall; a rectangular plinth moves each side that stood a ledge past
/// its walls, so a side shared with another room or cut short beside another plinth stays. `low` gives the
/// bottom for an outline on the ground there, when it is known. Returns (old plinth, new one).
pub fn refit(parts: &[Found], remove: &[u64], add: &[Built], low: &dyn Fn(&[V2]) -> Option<f64>) -> Vec<(u64, Built)> {
    let now = |e: u64| -> Option<Wall> {
        let i = remove.iter().position(|x| *x == e)?;
        match add.get(i).map(|b| &b.part) {
            Some(Part::Wall(w)) => Some(w.clone()),
            _ => None,
        }
    };
    let on = riders_all(parts);
    let mut out = Vec::new();
    for f in parts {
        let Some(s) = slab_of(f) else { continue };
        let Some(r) = on.get(&f.ent) else { continue };
        if remove.contains(&f.ent) || !r.iter().any(|e| remove.contains(e)) {
            continue;
        }
        let old: Vec<Wall> = r.iter().filter_map(|e| parts.iter().find(|x| x.ent == *e)).filter_map(|x| if let Part::Wall(w) = &x.built.part { Some(w.clone()) } else { None }).collect();
        let new: Vec<Wall> = r.iter().zip(&old).map(|(e, w)| now(*e).unwrap_or_else(|| w.clone())).collect();
        if old.iter().zip(&new).all(|(o, n)| o.a == n.a && o.b == n.b && o.t == n.t) {
            continue;
        }
        let ledge = ledge_of(s, &old);
        let poly = if f.built.group.is_none() && new.len() == 1 {
            let others: Vec<(u64, Slab, Option<String>)> = plinths(parts).into_iter().filter(|x| x.0 != f.ent).collect();
            strip(&others, new[0].a, new[0].b, new[0].t, ledge).0
        } else {
            // a room turned off the axes has its plinth square to its own walls: work in its axes
            let ex = if Rect::of(&s.poly).is_some() || s.poly.len() < 2 { [1.0, 0.0] } else { unit2(sub2(s.poly[1], s.poly[0])) };
            let ey = left(ex);
            let to = |p: V2| [dot2(p, ex), dot2(p, ey)];
            let back = |q: V2| add2(mul2(ex, q[0]), mul2(ey, q[1]));
            let local = |ws: &[Wall]| ws.iter().map(|w| Wall { a: to(w.a), b: to(w.b), ..w.clone() }).collect::<Vec<_>>();
            let lp: Vec<V2> = s.poly.iter().map(|p| to(*p)).collect();
            let (Some(p), Some(bo), Some(bn)) = (Rect::of(&lp), walls_box(&local(&old), ledge), walls_box(&local(&new), ledge)) else { continue };
            let mut q = p;
            let near = |a: f64, b: f64| (a - b).abs() < 0.5;
            if near(p.x0, bo.x0) {
                q.x0 = bn.x0;
            }
            if near(p.y0, bo.y0) {
                q.y0 = bn.y0;
            }
            if near(p.x1, bo.x1) {
                q.x1 = bn.x1;
            }
            if near(p.y1, bo.y1) {
                q.y1 = bn.y1;
            }
            if q == p || q.x1 - q.x0 < 16.0 || q.y1 - q.y0 < 16.0 {
                continue;
            }
            if ex == [1.0, 0.0] {
                q.poly()
            } else {
                // a corner that stays keeps its point as saved, not one turned there and back
                q.poly().into_iter().map(|c| lp.iter().zip(&s.poly).find(|(l, _)| (l[0] - c[0]).abs() < 1e-6 && (l[1] - c[1]).abs() < 1e-6).map_or_else(|| back(c), |(_, w)| *w)).collect()
            }
        };
        let mut n = s.clone();
        n.z0 = low(&poly).map_or(s.z0, |z| z.min(s.z1 - 4.0));
        n.poly = poly;
        out.push((f.ent, Built { part: Part::Slab(n), group: f.built.group.clone() }));
    }
    out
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

    fn wall(ent: u64, a: V2, b: V2, base: f64, t: f64, group: Option<&str>) -> Found {
        let mats = geom::Mats { out: "O".into(), inn: "I".into(), edge: "E".into() };
        let w = Wall { a, b, bottom: base, base, top: base + 128.0, t, mats, openings: vec![], crenel: 0.0 };
        Found { ent, solids: vec![], built: Built { part: Part::Wall(w), group: group.map(str::to_string) } }
    }

    fn found(ent: u64, poly: Vec<V2>, z1: f64, group: Option<&str>) -> Found {
        Found { ent, solids: vec![], built: block(poly, -40.0, z1, "T", "S", group.map(str::to_string)) }
    }

    fn bbox(b: &Built) -> (Rect, f64, f64) {
        let Part::Slab(s) = &b.part else { panic!("not a slab") };
        let r = Rect {
            x0: s.poly.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
            y0: s.poly.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
            x1: s.poly.iter().map(|p| p[0]).fold(f64::MIN, f64::max),
            y1: s.poly.iter().map(|p| p[1]).fold(f64::MIN, f64::max),
        };
        (r, s.z0, s.z1)
    }

    fn room_parts(base: f64) -> Vec<Found> {
        let (a, b) = ([0.0, 0.0], [256.0, 192.0]);
        let r = room::rect(a, b);
        let mut v: Vec<Found> = (0..4).map(|i| wall(i as u64 + 1, r[i], r[(i + 1) % 4], base, 8.0, Some("r1"))).collect();
        v.push(found(10, room::rect([-8.0, -8.0], [264.0, 200.0]), base, Some("r1")));
        v
    }

    #[test]
    fn a_plinth_goes_with_the_walls_standing_on_it() {
        let (a, b) = ([0.0, 0.0], [256.0, 0.0]);
        let s = strip(&[], a, b, 8.0, LEDGE).0;
        let parts = vec![wall(1, a, b, 16.0, 8.0, None), found(2, s.clone(), 16.0, None)];
        assert_eq!(of_wall(&parts, 1), Some(2));
        assert_eq!(riders(&parts, 2), vec![1]);
        // a wall over it but not on its top does not
        let high = vec![wall(1, a, b, 48.0, 8.0, None), found(2, s.clone(), 16.0, None)];
        assert_eq!(of_wall(&high, 1), None);
        // a block alone in its group is a foundation of its own: let go, or a «Фундамент»
        let loose = vec![wall(1, a, b, 16.0, 8.0, None), found(2, s, 16.0, Some("r7"))];
        assert_eq!(of_wall(&loose, 1), None);
        assert!(links(&loose).is_empty());

        let room = room_parts(16.0);
        assert_eq!(of_group(&room, "r1"), vec![10]);
        assert_eq!(riders(&room, 10), vec![1, 2, 3, 4]);
        assert_eq!(taken_along(&room, &|e| e <= 4), vec![(10, 1)]);
        assert!(taken_along(&room, &|e| e <= 3).is_empty());
        // a whole room deleted takes its plinth, one wall of it does not
        assert!(deleted(&room, &[1, 2, 3, 4]).contains(&10));
        assert_eq!(deleted(&room, &[2]), vec![2]);
        assert_eq!(deleted(&parts, &[1]), vec![1, 2]);
    }

    /// Walls of a 256 × 192 room from x0, in group g, standing on z.
    fn room_at(first: u64, x0: f64, z: f64, g: &str, west: bool) -> Vec<Found> {
        let r = room::rect([x0, 0.0], [x0 + 256.0, 192.0]);
        (0..4).filter(|i| west || *i != 3).map(|i| wall(first + i as u64, r[i], r[(i + 1) % 4], z, 8.0, Some(g))).collect()
    }

    #[test]
    fn a_plinth_cut_back_keeps_to_its_own_rooms() {
        // three rooms in a row on one plinth, each drawn against the last; the middle one removed
        let mut parts = room_at(1, 0.0, 16.0, "r1", true);
        parts.extend(room_at(5, 256.0, 16.0, "r2", false));
        parts.extend(room_at(9, 512.0, 16.0, "r3", false));
        parts.push(found(20, room::rect([-8.0, -8.0], [776.0, 200.0]), 16.0, Some("r1")));
        // r2's walls go; the one between r2 and r3 (r2's east wall, 6) closes r3 and is kept for it
        let gone: Vec<u64> = vec![5, 6, 7];
        let k6 = Built { group: Some("r3".into()), ..parts[5].built.clone() };
        let p = fitted_after(&parts, 20, &gone, &[(6, k6)]).expect("cut back");
        let got: Vec<(Option<Rect>, Option<&str>)> = p.iter().map(|x| (Rect::of(&x.0), x.1.as_deref())).collect();
        // two plinths, one each, the first keeps the plinth's own room
        assert_eq!(got, vec![(Some(Rect { x0: -8.0, y0: -8.0, x1: 264.0, y1: 200.0 }), Some("r1")), (Some(Rect { x0: 504.0, y0: -8.0, x1: 776.0, y1: 200.0 }), Some("r3"))]);

        // a room on the storey above over the same plan does not stand on the plinth: it neither keeps nor claims it
        let mut two = room_at(1, 0.0, 16.0, "r1", true);
        two.extend(room_at(5, 256.0, 16.0, "r2", false));
        two.extend(room_at(30, 256.0, 176.0, "r4", true));
        two.push(found(20, room::rect([-8.0, -8.0], [520.0, 200.0]), 16.0, Some("r1")));
        let p = fitted_after(&two, 20, &[5, 6, 7], &[]).expect("cut back");
        assert_eq!(p.iter().map(|x| Rect::of(&x.0)).collect::<Vec<_>>(), vec![Some(Rect { x0: -8.0, y0: -8.0, x1: 264.0, y1: 200.0 })]);

        // a turned plinth is cut square to itself
        let (c, sn) = (0.6f64, 0.8f64);
        let turn = |p: V2| [p[0] * c - p[1] * sn, p[0] * sn + p[1] * c];
        let mut t: Vec<Found> = room_at(1, 0.0, 16.0, "r1", true).into_iter().chain(room_at(5, 256.0, 16.0, "r2", false)).collect();
        for f in &mut t {
            if let Part::Wall(w) = &mut f.built.part {
                (w.a, w.b) = (turn(w.a), turn(w.b));
            }
        }
        t.push(found(20, room::rect([-8.0, -8.0], [520.0, 200.0]).into_iter().map(turn).collect(), 16.0, Some("r1")));
        let k2 = Built { group: Some("r2".into()), ..t[1].built.clone() };
        let p = fitted_after(&t, 20, &[1, 2, 3, 4], &[(2, k2)]).expect("cut back");
        assert_eq!(p.len(), 1);
        let back = |q: V2| [q[0] * c + q[1] * sn, -q[0] * sn + q[1] * c];
        let r = Rect::of(&p[0].0.iter().map(|q| back(*q)).collect::<Vec<_>>()).expect("square to itself");
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(r.x0, 248.0) && near(r.x1, 520.0) && near(r.y0, -8.0) && near(r.y1, 200.0), "{r:?}");
        assert_eq!(p[0].1.as_deref(), Some("r2"));
    }

    #[test]
    fn a_joined_plinth_carries_both_rooms() {
        // the second room's block joined the first one's and kept its group
        let mut parts = room_parts(16.0);
        parts.push(wall(5, [256.0, 0.0], [512.0, 0.0], 16.0, 8.0, Some("r2")));
        parts.push(wall(6, [512.0, 0.0], [512.0, 192.0], 16.0, 8.0, Some("r2")));
        parts.push(wall(7, [512.0, 192.0], [256.0, 192.0], 16.0, 8.0, Some("r2")));
        if let Part::Slab(s) = &mut parts[4].built.part {
            s.poly = room::rect([-8.0, -8.0], [520.0, 200.0]);
        }
        assert_eq!(of_group(&parts, "r2"), vec![10]);
        // the first room deleted leaves it under the second
        let gone = deleted(&parts, &[1, 2, 3, 4, 10]);
        assert!(!gone.contains(&10));
        // and gives it the second room's group, or alone in "r1" it would stop following the second room
        let kept = kept_alone(&parts, &gone);
        assert_eq!(kept.len(), 1);
        assert_eq!((kept[0].0, kept[0].1.group.as_deref()), (10, Some("r2")));
        let after: Vec<Found> = parts.iter().filter(|f| !gone.contains(&f.ent) && f.ent != 10).cloned().chain([Found { ent: 10, solids: vec![], built: kept[0].1.clone() }]).collect();
        assert_eq!(of_group(&after, "r2"), vec![10]);
        assert!(kept_alone(&parts, &[2]).is_empty());
        // cut back to the second room's walls: the shared wall 2 stays, written again for "r2"
        let kept2 = Built { group: Some("r2".into()), ..parts[1].built.clone() };
        let p = fitted_after(&parts, 10, &gone, &[(2, kept2)]).expect("cut back");
        assert_eq!(p.len(), 1);
        assert_eq!((Rect::of(&p[0].0), p[0].1.as_deref()), (Some(Rect { x0: 248.0, y0: -8.0, x1: 520.0, y1: 200.0 }), Some("r2")));
        assert!(fitted_after(&parts, 10, &[2], &[]).is_none(), "every side still carries a wall");
        assert!(taken_along(&parts, &|e| e <= 4).is_empty());
        // the second room's far wall moved out: only that side of the block follows
        let mut w6 = parts[6].built.clone();
        if let Part::Wall(w) = &mut w6.part {
            w.a[0] += 64.0;
            w.b[0] += 64.0;
        }
        let r = refit(&parts, &[6], &[w6], &|_: &[V2]| None);
        assert_eq!(r.len(), 1);
        assert_eq!(bbox(&r[0].1).0, Rect { x0: -8.0, y0: -8.0, x1: 584.0, y1: 200.0 });
    }

    #[test]
    fn a_free_walls_strip_is_laid_again_along_it() {
        let (a, b) = ([0.0, 0.0], [256.0, 0.0]);
        let parts = vec![wall(1, a, b, 16.0, 8.0, None), found(2, strip(&[], a, b, 8.0, LEDGE).0, 16.0, None)];
        let edit = |f: &dyn Fn(&mut Wall)| {
            let mut n = parts[0].built.clone();
            if let Part::Wall(w) = &mut n.part {
                f(w);
            }
            let r = refit(&parts, &[1], &[n], &|_: &[V2]| None);
            assert_eq!(r.len(), 1);
            assert_eq!(r[0].0, 2);
            assert_eq!(r[0].1.group, None);
            bbox(&r[0].1)
        };
        // moved by its middle handle
        let (m, z0, z1) = edit(&|w| {
            w.a[1] += 64.0;
            w.b[1] += 64.0;
        });
        assert_eq!((m, z0, z1), (Rect { x0: -8.0, y0: 56.0, x1: 264.0, y1: 72.0 }, -40.0, 16.0));
        // made longer at its end
        assert_eq!(edit(&|w| w.b[0] = 320.0).0, Rect { x0: -8.0, y0: -8.0, x1: 328.0, y1: 8.0 });
        // made thicker
        assert_eq!(edit(&|w| w.t = 16.0).0, Rect { x0: -12.0, y0: -12.0, x1: 268.0, y1: 12.0 });
        // a change that leaves its line alone leaves the strip
        let mut n = parts[0].built.clone();
        if let Part::Wall(w) = &mut n.part {
            w.top += 32.0;
            w.crenel = 16.0;
        }
        assert!(refit(&parts, &[1], &[n], &|_: &[V2]| None).is_empty());
        // the bottom goes down to new ground when it is known
        let mut n = parts[0].built.clone();
        if let Part::Wall(w) = &mut n.part {
            w.b[0] = 300.0;
        }
        let r = refit(&parts, &[1], &[n], &|_: &[V2]| Some(-90.0));
        assert_eq!(bbox(&r[0].1).1, -90.0);
    }

    #[test]
    fn a_room_wall_moved_by_its_arrow_takes_the_plinth_side() {
        let parts = room_parts(16.0);
        // wall 2 is the east one, (256,0) to (256,192); its left normal points west, into the room
        let (remove, add) = room::move_wall(&parts, 2, 64.0).unwrap();
        assert!(!remove.contains(&10), "the plinth is not moved as a floor");
        let r = refit(&parts, &remove, &add, &|_: &[V2]| None);
        assert_eq!(r.len(), 1);
        assert_eq!(bbox(&r[0].1).0, Rect { x0: -8.0, y0: -8.0, x1: 200.0, y1: 200.0 });
        assert_eq!(r[0].1.group.as_deref(), Some("r1"));
        // and out, past where it was
        let (remove, add) = room::move_wall(&parts, 2, -32.0).unwrap();
        assert_eq!(bbox(&refit(&parts, &remove, &add, &|_: &[V2]| None)[0].1).0.x1, 296.0);
        let (remove, add) = room::move_wall(&parts, 1, -32.0).unwrap();
        // wall 1 runs (0,0) to (256,0): its left normal is +y, so -32 moves it south and the block with it
        assert_eq!(bbox(&refit(&parts, &remove, &add, &|_: &[V2]| None)[0].1).0.y0, -40.0);
    }

    #[test]
    fn a_flush_plinth_stays_flush_and_an_old_one_keeps_its_ledge() {
        let slab = |f: &Found| match &f.built.part {
            Part::Slab(s) => s.clone(),
            _ => panic!("not a slab"),
        };
        let walls = |v: &[Found]| v.iter().filter_map(|f| if let Part::Wall(w) = &f.built.part { Some(w.clone()) } else { None }).collect::<Vec<_>>();
        // a flush room: the plinth is the walls' outline itself
        let mut flush = room_parts(16.0);
        if let Part::Slab(s) = &mut flush[4].built.part {
            s.poly = room::rect([-4.0, -4.0], [260.0, 196.0]);
        }
        assert_eq!(ledge_of(&slab(&flush[4]), &walls(&flush)), 0.0);
        assert_eq!(ledge_of(&slab(&room_parts(16.0)[4]), &walls(&room_parts(16.0))), LEDGE);
        // its east wall moved out by its arrow: the side follows and stays flush
        let (remove, add) = room::move_wall(&flush, 2, -32.0).unwrap();
        let r = refit(&flush, &remove, &add, &|_: &[V2]| None);
        assert_eq!(bbox(&r[0].1).0, Rect { x0: -4.0, y0: -4.0, x1: 292.0, y1: 196.0 });
        // the old one moved the same way keeps its ledge
        let old = room_parts(16.0);
        let (remove, add) = room::move_wall(&old, 2, -32.0).unwrap();
        assert_eq!(bbox(&refit(&old, &remove, &add, &|_: &[V2]| None)[0].1).0.x1, 296.0);

        // a free wall's strip, flush: the wall's own footprint, and laid again so when the wall moves
        let (a, b) = ([0.0, 0.0], [256.0, 0.0]);
        let s = strip(&[], a, b, 8.0, 0.0).0;
        assert_eq!(Rect::of(&s), Some(Rect { x0: 0.0, y0: -4.0, x1: 256.0, y1: 4.0 }));
        let parts = vec![wall(1, a, b, 16.0, 8.0, None), found(2, s, 16.0, None)];
        assert_eq!(of_wall(&parts, 1), Some(2), "a wall on a flush strip still goes with it");
        let mut n = parts[0].built.clone();
        if let Part::Wall(w) = &mut n.part {
            w.b[0] = 320.0;
            w.t = 16.0;
        }
        let r = refit(&parts, &[1], &[n], &|_: &[V2]| None);
        assert_eq!(bbox(&r[0].1).0, Rect { x0: 0.0, y0: -8.0, x1: 320.0, y1: 8.0 });

        // two flush rooms on one plinth, the second removed: the first keeps a flush plinth
        let mut two = room_at(1, 0.0, 16.0, "r1", true);
        two.extend(room_at(5, 256.0, 16.0, "r2", false));
        two.push(found(20, room::rect([-4.0, -4.0], [516.0, 196.0]), 16.0, Some("r1")));
        let p = fitted_after(&two, 20, &[5, 6, 7], &[]).expect("cut back");
        assert_eq!(p.iter().map(|x| Rect::of(&x.0)).collect::<Vec<_>>(), vec![Some(Rect { x0: -4.0, y0: -4.0, x1: 260.0, y1: 196.0 })]);
    }

    #[test]
    fn a_turned_rooms_plinth_follows_its_wall() {
        // the room above turned by 30° about the origin, as the brush tool leaves it
        let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let turn = |p: V2| [p[0] * c - p[1] * s, p[0] * s + p[1] * c];
        let parts: Vec<Found> = room_parts(16.0)
            .into_iter()
            .map(|mut f| {
                match &mut f.built.part {
                    Part::Wall(w) => (w.a, w.b) = (turn(w.a), turn(w.b)),
                    Part::Slab(sl) => sl.poly = sl.poly.iter().map(|p| turn(*p)).collect(),
                    _ => {}
                }
                f
            })
            .collect();
        let Part::Slab(before) = &parts[4].built.part else { panic!() };
        let (remove, add) = room::move_wall(&parts, 2, -32.0).unwrap();
        let r = refit(&parts, &remove, &add, &|_: &[V2]| None);
        assert_eq!(r.len(), 1, "the plinth side under the moved wall follows");
        let Part::Slab(after) = &r[0].1.part else { panic!() };
        // back in the room's own axes it is the plinth above with its east side 32 further out
        let un = |p: &V2| [p[0] * c + p[1] * s, -p[0] * s + p[1] * c];
        let x1 = after.poly.iter().map(|p| un(p)[0]).fold(f64::MIN, f64::max);
        let y1 = after.poly.iter().map(|p| un(p)[1]).fold(f64::MIN, f64::max);
        let x0 = after.poly.iter().map(|p| un(p)[0]).fold(f64::MAX, f64::min);
        assert!((x1 - 296.0).abs() < 1e-6 && (y1 - 200.0).abs() < 1e-6 && (x0 + 8.0).abs() < 1e-6, "{:?}", after.poly);
        // the corners on the side that stayed are the saved points themselves
        assert_eq!(after.poly.iter().filter(|p| before.poly.contains(p)).count(), 2);
    }
}
