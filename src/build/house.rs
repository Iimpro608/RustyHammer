//! Whole houses: the «Дом целиком» starter, built out of the same steps a user would take (rooms side
//! by side, doors, windows, roofs) so every piece of it stays editable, and a copy of a whole house put
//! down somewhere else, turned by quarters.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::geom::{V2, Wall, add2, len2, mul2, seg_dist, sub2};
use super::parts::{Built, Part};
use super::{BuiltCache, Found, HouseReq, Plan, follow, ground, op_plan, plan, room};

/// Ready sizes: (code, card name, length, depth) in units, between wall centrelines.
pub const SIZES: [(&str, &str, f64, f64); 3] = [("s", "Маленький", 256.0, 192.0), ("m", "Средний", 384.0, 256.0), ("l", "Большой", 512.0, 320.0)];

/// Most rooms a size takes: rooms are split along the length and stay at least 128 wide.
pub fn max_rooms(size: usize) -> usize {
    let l = SIZES[size.min(SIZES.len() - 1)].2;
    ((l / 128.0).floor() as usize).clamp(1, 4)
}

/// Ids given to parts that exist only while a house is worked out step by step.
const FAKE: u64 = 1 << 60;

/// What the starter puts down.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub c: V2,
    pub size: usize,
    pub rooms: usize,
    /// Quarter turns: the front door faces −y, +x, +y, −x.
    pub turn: usize,
    pub leaf: bool,
    pub roof: String,
}

/// Plan corners of the house and its front side (an index into the rectangle's edges from its lowest
/// corner, counter-clockwise: 0 is −y).
pub fn footprint(s: &Spec) -> (V2, V2, usize) {
    let (_, _, l, d) = SIZES[s.size.min(SIZES.len() - 1)];
    let (w, h) = if s.turn % 2 == 1 { (d, l) } else { (l, d) };
    let a = [s.c[0] - w / 2.0, s.c[1] - h / 2.0];
    let b = [s.c[0] + w / 2.0, s.c[1] + h / 2.0];
    let front = [0, 1, 2, 3][s.turn % 4];
    (a, b, front)
}

/// The wall of `parts` through `p`, and how far along it `p` is.
fn wall_at(parts: &[Found], p: V2) -> Option<(u64, f64, f64)> {
    parts.iter().find_map(|f| match &f.built.part {
        Part::Wall(w) if seg_dist(p, w.a, w.b).0 < 1.0 => Some((f.ent, len2(sub2(p, w.a)), w.len())),
        _ => None,
    })
}

/// Runs `steps` one after another on a copy of the map's parts, each step seeing what the earlier ones
/// built, and gives one plan for all of it.
fn staged(world: &mut World, steps: &mut dyn FnMut(&mut World, &mut dyn FnMut(&mut World, HouseReq) -> Result<(), String>) -> Result<(), String>) -> Result<Plan, String> {
    let saved = world.resource::<BuiltCache>().parts.clone();
    world.resource_mut::<BuiltCache>().parts.retain(|f| !super::adopt::is_plain(f.ent));
    let mut gone: Vec<u64> = Vec::new();
    let mut next = FAKE;
    let res = {
        let mut run = |world: &mut World, r: HouseReq| -> Result<(), String> {
            let p = op_plan(world, &r)?;
            let mut c = world.resource_mut::<BuiltCache>();
            c.parts.retain(|f| !p.remove.contains(&f.ent));
            gone.extend(p.remove.iter().copied().filter(|e| *e < FAKE));
            for (b, _) in p.add {
                next += 1;
                c.parts.push(Found { ent: next, solids: vec![], built: b });
            }
            Ok(())
        };
        steps(world, &mut run)
    };
    let made: Vec<Built> = world.resource::<BuiltCache>().parts.iter().filter(|f| f.ent >= FAKE).map(|f| f.built.clone()).collect();
    world.resource_mut::<BuiltCache>().parts = saved;
    res?;
    let parts = world.resource::<BuiltCache>().parts.clone();
    plan(&parts, &gone, made)
}

/// Rooms side by side along the length, a door between each two and one at the front, a window in each
/// outside wall long enough for one, and a roof over every room with one ridge along the house.
pub fn starter_plan(world: &mut World, s: &Spec) -> Result<Plan, String> {
    let (a, b, front) = footprint(s);
    let n = s.rooms.clamp(1, max_rooms(s.size));
    let along_x = b[0] - a[0] >= b[1] - a[1];
    let (l0, l1) = if along_x { (a[0], b[0]) } else { (a[1], b[1]) };
    let cut = |i: usize| ((l0 + (l1 - l0) * i as f64 / n as f64) / 8.0).round() * 8.0;
    let rect = |i: usize| -> (V2, V2) {
        if along_x { ([cut(i), a[1]], [cut(i + 1), b[1]]) } else { ([a[0], cut(i)], [b[0], cut(i + 1)]) }
    };
    let base = match super::level_at_point(world, s.c) {
        Some(z) => z,
        None => {
            super::too_steep(world, &super::site_poly(a, b), "домом")?;
            ground(world, s.c, 1e5).ok_or("под домом нет земли")?.round()
        }
    };
    let corners = room::rect(a, b);
    let side_mid = |k: usize, lo: V2, hi: V2| -> V2 {
        // the middle of room [lo, hi]'s stretch of house side k
        let (p, q) = (corners[k], corners[(k + 1) % 4]);
        let horizontal = (p[1] - q[1]).abs() < 1e-6;
        if horizontal { [(lo[0] + hi[0]) / 2.0, p[1]] } else { [p[0], (lo[1] + hi[1]) / 2.0] }
    };
    let door_room = n / 2;
    let leaf = s.leaf;
    let shape = s.roof.clone();
    staged(world, &mut |world, run| {
        for i in 0..n {
            let (ra, rb) = rect(i);
            run(world, HouseReq { op: "room".into(), a: Some(ra), b: Some(rb), base: Some(base), ..Default::default() })?;
        }
        let parts = |w: &World| w.resource::<BuiltCache>().parts.clone();
        for i in 1..n {
            let (ra, rb) = rect(i);
            let p = if along_x { [ra[0], (ra[1] + rb[1]) / 2.0] } else { [(ra[0] + rb[0]) / 2.0, ra[1]] };
            let (e, u, _) = wall_at(&parts(world), p).ok_or("нет стены между комнатами")?;
            run(world, HouseReq { op: "opening".into(), ent: Some(e), u: Some(u), kind: Some("door".into()), leaf: Some(leaf), ..Default::default() })?;
        }
        for i in 0..n {
            let (ra, rb) = rect(i);
            for k in 0..4 {
                let p = side_mid(k, ra, rb);
                // only the house's outside: a room's side on the house rectangle
                let on_side = room::rect(ra, rb).iter().zip(room::rect(ra, rb).iter().cycle().skip(1)).any(|(x, y)| seg_dist(p, *x, *y).0 < 1.0);
                if !on_side {
                    continue;
                }
                let Some((e, u, len)) = wall_at(&parts(world), p) else { continue };
                let door = k == front && i == door_room;
                if !door && len < 112.0 {
                    continue;
                }
                let kind = if door { "door" } else { "window" };
                run(world, HouseReq { op: "opening".into(), ent: Some(e), u: Some(u), kind: Some(kind.into()), leaf: Some(leaf), ..Default::default() })?;
            }
        }
        for i in 0..n {
            let (ra, rb) = rect(i);
            run(world, HouseReq { op: "roof".into(), at: Some(mul2(add2(ra, rb), 0.5)), kind: Some(shape.clone()), idx: Some(if along_x { 0 } else { 1 }), ..Default::default() })?;
        }
        Ok(())
    })
}

// ------------------------------------------------------------------------------------------ copies

/// Every part of the house `ent` belongs to: the rooms joined to its room by a wall or a plinth, and the
/// stairs, ramps and loose walls standing inside them.
pub fn house_of(parts: &[Found], ent: u64) -> Vec<u64> {
    let Some(f) = parts.iter().find(|f| f.ent == ent) else { return vec![] };
    let Some(g0) = f.built.group.clone() else { return vec![ent] };
    let walls_of = |g: &str| -> Vec<Wall> { parts.iter().filter(|f| f.built.group.as_deref() == Some(g)).filter_map(|f| if let Part::Wall(w) = &f.built.part { Some(w.clone()) } else { None }).collect() };
    let plinths_of = |g: &str| -> Vec<Vec<V2>> { parts.iter().filter(|f| f.built.group.as_deref() == Some(g)).filter_map(|f| if let Part::Slab(s) = &f.built.part { (s.kind == "found").then(|| s.poly.clone()) } else { None }).collect() };
    let all_groups: HashSet<String> = parts.iter().filter_map(|f| f.built.group.clone()).collect();
    let mut have: HashSet<String> = HashSet::from([g0.clone()]);
    let mut todo = vec![g0];
    while let Some(g) = todo.pop() {
        let (ws, ps) = (walls_of(&g), plinths_of(&g));
        for o in &all_groups {
            if have.contains(o) {
                continue;
            }
            let (ow, op) = (walls_of(o), plinths_of(o));
            let joined = ws.iter().any(|w| ow.iter().any(|x| super::touches(w, x) || super::touches(x, w)))
                || ps.iter().any(|p| op.iter().any(|q| super::geom::overlap_area(p, q) > 1.0 || shares_side(p, q)))
                || ps.iter().any(|p| ow.iter().any(|w| room::inside(p, mul2(add2(w.a, w.b), 0.5))))
                || op.iter().any(|p| ws.iter().any(|w| room::inside(p, mul2(add2(w.a, w.b), 0.5))));
            if joined {
                have.insert(o.clone());
                todo.push(o.clone());
            }
        }
    }
    let mut out: Vec<u64> = parts.iter().filter(|f| f.built.group.as_ref().is_some_and(|g| have.contains(g))).map(|f| f.ent).collect();
    let (lo, hi) = bounds(parts, &out);
    let within = |p: V2| p[0] >= lo[0] - 1.0 && p[1] >= lo[1] - 1.0 && p[0] <= hi[0] + 1.0 && p[1] <= hi[1] + 1.0;
    for f in parts.iter().filter(|f| f.built.group.is_none()) {
        let inside = match &f.built.part {
            Part::Stair(s) => within(s.a) && within(s.b),
            Part::Ramp(r) => within(r.a) && within(r.b),
            Part::Wall(w) => within(w.a) && within(w.b),
            Part::Roof(r) => r.rect.iter().all(|p| within(*p)),
            Part::Slab(s) => s.poly.iter().all(|p| within(*p)),
            Part::Fence(_) => false,
        };
        if inside {
            out.push(f.ent);
        }
    }
    out.sort();
    out
}

fn shares_side(p: &[V2], q: &[V2]) -> bool {
    p.iter().filter(|x| q.iter().any(|y| len2(sub2(**x, *y)) < 1.0)).count() >= 2
}

/// Plan box of the walls and slabs of `ents`.
fn bounds(parts: &[Found], ents: &[u64]) -> (V2, V2) {
    let mut lo = [f64::MAX, f64::MAX];
    let mut hi = [f64::MIN, f64::MIN];
    let mut take = |p: V2| {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    };
    for f in parts.iter().filter(|f| ents.contains(&f.ent)) {
        match &f.built.part {
            Part::Wall(w) => {
                take(w.a);
                take(w.b);
            }
            Part::Slab(s) => s.poly.iter().for_each(|p| take(*p)),
            _ => {}
        }
    }
    (lo, hi)
}

/// Middle of a house in plan, the point a copy is placed and turned by.
pub fn centre(parts: &[Found], ents: &[u64]) -> V2 {
    let (lo, hi) = bounds(parts, ents);
    mul2(add2(lo, hi), 0.5)
}

/// The house `ents` copied with its middle at `to`, turned by `turn` quarters, on the ground there (or
/// the working level). Its rooms get groups of their own.
pub fn copy_plan(world: &World, ents: &[u64], to: V2, turn: usize) -> Result<Plan, String> {
    let parts = &world.resource::<BuiltCache>().parts;
    if ents.is_empty() {
        return Err("нечего копировать".into());
    }
    let c = centre(parts, ents);
    let (cs, sn) = match turn % 4 {
        0 => (1.0, 0.0),
        1 => (0.0, 1.0),
        2 => (-1.0, 0.0),
        _ => (0.0, -1.0),
    };
    let f = move |p: V2| {
        let d = sub2(p, c);
        [((to[0] + cs * d[0] - sn * d[1]) * 1000.0).round() / 1000.0, ((to[1] + sn * d[0] + cs * d[1]) * 1000.0).round() / 1000.0]
    };
    let dz = match super::level_at_point(world, to) {
        Some(_) => 0.0,
        None => match (ground(world, c, 1e5), ground(world, to, 1e5)) {
            (Some(a), Some(b)) => (b - a).round(),
            _ => return Err("под новым местом нет земли".into()),
        },
    };
    // a copy standing on the original would be two houses in one
    let (lo, hi) = bounds(parts, ents);
    let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
    let (w2, h2) = if turn % 2 == 1 { (h, w) } else { (w, h) };
    if (to[0] - c[0]).abs() < (w + w2) / 2.0 && (to[1] - c[1]).abs() < (h + h2) / 2.0 {
        return Err("копия встала бы на сам дом — отведите её в сторону".into());
    }
    let mut groups: HashMap<String, String> = HashMap::new();
    let mut n = room::next_group(parts)[1..].parse::<u64>().unwrap_or(1);
    let mut add = Vec::new();
    for e in ents {
        let Some(src) = parts.iter().find(|x| x.ent == *e) else { continue };
        let mut part = follow::moved(&src.built.part, &f, dz);
        if let Part::Roof(r) = &mut part {
            // the roof's rectangle starts from its lowest corner, as when it was built
            if let Some(first) = (0..r.rect.len()).min_by(|&i, &j| (r.rect[i][1], r.rect[i][0]).partial_cmp(&(r.rect[j][1], r.rect[j][0])).unwrap_or(std::cmp::Ordering::Equal)) {
                let k = r.rect.len();
                r.rect.rotate_left(first);
                // an L's side picks a wing, not an edge
                if k == 4 {
                    r.side = (r.side + k - first % k) % k;
                }
                r.stop = r.stop.iter().map(|s| (s + k - first % k) % k).collect();
            }
        }
        let group = src.built.group.as_ref().map(|g| {
            groups
                .entry(g.clone())
                .or_insert_with(|| {
                    let x = format!("r{n}");
                    n += 1;
                    x
                })
                .clone()
        });
        add.push(Built { part, group });
    }
    plan(parts, &[], add)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_fit_the_sizes() {
        assert_eq!(max_rooms(0), 2);
        assert_eq!(max_rooms(1), 3);
        assert_eq!(max_rooms(2), 4);
        let s = Spec { c: [0.0, 0.0], size: 1, rooms: 2, turn: 1, leaf: false, roof: "gable".into() };
        let (a, b, front) = footprint(&s);
        assert_eq!((b[0] - a[0], b[1] - a[1], front), (256.0, 384.0, 1));
    }
}
