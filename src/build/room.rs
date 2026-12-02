//! Rooms, floors and ceilings: rectangles of walls with slabs, closed wall loops found under a click,
//! concave floors split into convex brushes, and a room wall moved with its neighbours and slabs.

use std::collections::HashMap;

use super::geom::{self, V2, Wall, add2, cross2, dot2, len2, mul2, seg_dist, sub2, unit2};
use super::parts::{Built, Part, Slab};
use super::Found;

/// Floor thickness above the level it stands on (so it does not flicker with the ground), and below.
pub const FLOOR_UP: f64 = 4.0;
pub const FLOOR_DOWN: f64 = 12.0;
pub const CEIL_T: f64 = 8.0;

/// Counter-clockwise rectangle from two opposite corners.
pub fn rect(a: V2, b: V2) -> Vec<V2> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// Next free room group name.
pub fn next_group(parts: &[Found]) -> String {
    let n = parts
        .iter()
        .filter_map(|f| f.built.group.as_deref())
        .filter_map(|g| g.strip_prefix('r').and_then(|x| x.parse::<u64>().ok()))
        .max()
        .unwrap_or(0);
    format!("r{}", n + 1)
}

pub enum Cover {
    Free,
    Covered,
    Partial,
}

/// How much of the side a–b, from `z0` to `z1`, already has a wall standing along it.
pub fn covered(a: V2, b: V2, t: f64, z0: f64, z1: f64, walls: &[Wall]) -> Cover {
    let l = len2(sub2(b, a));
    if l < 1.0 {
        return Cover::Free;
    }
    let d = unit2(sub2(b, a));
    let n = geom::left(d);
    let mut iv: Vec<(f64, f64)> = Vec::new();
    for w in walls {
        if w.top <= z0 + 0.5 || w.base >= z1 - 0.5 {
            continue;
        }
        if cross2(d, w.dir()).abs() > 0.02 || dot2(sub2(w.a, a), n).abs() >= (t + w.t) / 2.0 - 0.01 {
            continue;
        }
        let s0 = dot2(sub2(w.a, a), d);
        let s1 = dot2(sub2(w.b, a), d);
        let (lo, hi) = (s0.min(s1).max(0.0), s0.max(s1).min(l));
        if hi - lo > 1.0 {
            iv.push((lo, hi));
        }
    }
    if iv.is_empty() {
        return Cover::Free;
    }
    iv.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut reach = 0.0;
    for (lo, hi) in iv {
        if lo > reach + 1.0 {
            return Cover::Partial;
        }
        reach = f64::max(reach, hi);
    }
    if reach >= l - 1.0 { Cover::Covered } else { Cover::Partial }
}

pub struct RoomSpec {
    pub a: V2,
    pub b: V2,
    pub base: f64,
    pub top: f64,
    pub t: f64,
    pub mats: geom::Mats,
    /// Floor top and ceiling underside materials, and whether to lay each.
    pub fm: String,
    pub cm: String,
    pub floor: bool,
    pub ceiling: bool,
    pub upper: bool,
    pub crenel: f64,
}

/// Walls (with their bottoms still to be found) and slabs of a rectangular room. Sides that already
/// have a wall along them are left to that wall.
pub fn room(spec: &RoomSpec, walls: &[Wall], group: &str) -> Result<Vec<Built>, String> {
    let r = rect(spec.a, spec.b);
    if len2(sub2(r[1], r[0])) < 16.0 || len2(sub2(r[3], r[0])) < 16.0 {
        return Err("комната меньше 16 единиц".into());
    }
    let mut out = Vec::new();
    for i in 0..4 {
        let (a, b) = (r[i], r[(i + 1) % 4]);
        match covered(a, b, spec.t, spec.base, spec.top, walls) {
            Cover::Covered => continue,
            Cover::Partial => return Err("сторона частично ложится на стену — поставьте угол на её конец".into()),
            Cover::Free => {}
        }
        let w = Wall { a, b, bottom: spec.base - 16.0, base: spec.base, top: spec.top, t: spec.t, mats: spec.mats.clone(), openings: vec![], crenel: spec.crenel };
        out.push(Built { part: Part::Wall(w), group: Some(group.into()) });
    }
    let inner = geom::clear_corners(&geom::inset(&r, spec.t / 2.0).ok_or("комната уже толщины стен")?);
    if spec.floor {
        out.push(slab("floor", inner.clone(), spec.base, spec.top, spec.upper, &spec.fm, &spec.mats.edge, &spec.cm, group));
    }
    if spec.ceiling {
        out.push(slab("ceiling", inner, spec.base, spec.top, spec.upper, &spec.fm, &spec.mats.edge, &spec.cm, group));
    }
    Ok(out)
}

/// A floor standing on `base` (down into the ground, or only a board on an upper storey), or a
/// ceiling under `top`. `mat` is the walked-on side, `under` the side seen from below.
#[allow(clippy::too_many_arguments)]
pub fn slab(kind: &str, poly: Vec<V2>, base: f64, top: f64, upper: bool, mat: &str, edge: &str, under: &str, group: &str) -> Built {
    let s = if kind == "ceiling" {
        // under the wall tops and under a wall between two rooms, so no corner of the gables or of that wall
        // lands on its edge (see geom::RECESS)
        Slab { kind: kind.into(), poly, z0: top - CEIL_T - 2.0 * geom::RECESS, z1: top - 2.0 * geom::RECESS, top: mat.into(), bottom: under.into(), rim: edge.into(), holes: vec![], ladders: vec![] }
    } else {
        let bottom = if upper { under.to_string() } else { geom::NODRAW.to_string() };
        Slab { kind: kind.into(), poly, z0: if upper { base } else { base - FLOOR_DOWN }, z1: base + FLOOR_UP, top: mat.into(), bottom, rim: edge.into(), holes: vec![], ladders: vec![] }
    };
    Built { part: Part::Slab(s), group: Some(group.into()) }
}

// ------------------------------------------------------------------------------------------ wall loops

fn key(p: V2) -> (i64, i64) {
    ((p[0] * 4.0).round() as i64, (p[1] * 4.0).round() as i64)
}

/// Closed loops of wall centrelines (counter-clockwise) and the walls on each, smallest first, that
/// hold `p`. Walls are split where another wall ends on them.
pub fn loops_at(walls: &[Wall], p: V2) -> Vec<(Vec<V2>, Vec<usize>)> {
    let mut pts: Vec<V2> = Vec::new();
    let mut idx: HashMap<(i64, i64), usize> = HashMap::new();
    let mut node = |q: V2, pts: &mut Vec<V2>| *idx.entry(key(q)).or_insert_with(|| {
        pts.push(q);
        pts.len() - 1
    });
    let ends: Vec<V2> = walls.iter().flat_map(|w| [w.a, w.b]).collect();
    // edges between consecutive nodes along each wall
    let mut adj: HashMap<usize, Vec<(usize, usize)>> = HashMap::new();
    for (wi, w) in walls.iter().enumerate() {
        let l = w.len();
        if l < 1.0 {
            continue;
        }
        let mut on: Vec<(f64, V2)> = vec![(0.0, w.a), (l, w.b)];
        for e in &ends {
            let (d, t) = seg_dist(*e, w.a, w.b);
            if d < 0.5 && t > 1e-6 && t < 1.0 - 1e-6 {
                on.push((t * l, *e));
            }
        }
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        on.dedup_by(|x, y| (x.0 - y.0).abs() < 0.5);
        for k in 0..on.len() - 1 {
            let u = node(on[k].1, &mut pts);
            let v = node(on[k + 1].1, &mut pts);
            if u == v {
                continue;
            }
            adj.entry(u).or_default().push((v, wi));
            adj.entry(v).or_default().push((u, wi));
        }
    }
    let ang = |a: usize, b: usize, pts: &Vec<V2>| {
        let d = sub2(pts[b], pts[a]);
        d[1].atan2(d[0])
    };
    let mut seen: std::collections::HashSet<(usize, usize)> = Default::default();
    let mut found = Vec::new();
    let starts: Vec<(usize, usize)> = adj.iter().flat_map(|(u, vs)| vs.iter().map(move |(v, _)| (*u, *v))).collect();
    for (u0, v0) in starts {
        if seen.contains(&(u0, v0)) {
            continue;
        }
        let (mut u, mut v) = (u0, v0);
        let mut poly = Vec::new();
        let mut ws = Vec::new();
        let mut ok = false;
        for _ in 0..512 {
            seen.insert((u, v));
            poly.push(pts[u]);
            if let Some((_, wi)) = adj[&u].iter().find(|(x, _)| *x == v) {
                ws.push(*wi);
            }
            // the sharpest left turn keeps the face on the left
            let back = ang(v, u, &pts);
            let Some(&(w, _)) = adj[&v].iter().min_by(|x, y| {
                let cw = |n: usize| (back - ang(v, n, &pts)).rem_euclid(std::f64::consts::TAU);
                let (a, b) = (cw(x.0), cw(y.0));
                let a = if a < 1e-9 { std::f64::consts::TAU } else { a };
                let b = if b < 1e-9 { std::f64::consts::TAU } else { b };
                a.total_cmp(&b)
            }) else { break };
            u = v;
            v = w;
            if (u, v) == (u0, v0) {
                ok = true;
                break;
            }
        }
        if !ok || poly.len() < 3 {
            continue;
        }
        let a = poly_area(&poly);
        if a > 1.0 && inside(&poly, p) {
            ws.sort();
            ws.dedup();
            found.push((a, poly, ws));
        }
    }
    found.sort_by(|x, y| x.0.total_cmp(&y.0));
    found.into_iter().map(|(_, p, w)| (p, w)).collect()
}

pub fn poly_area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

pub fn inside(poly: &[V2], p: V2) -> bool {
    let n = poly.len();
    let mut c = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
            c = !c;
        }
    }
    c
}

/// Drops points lying on the line between their neighbours.
pub fn simplify(p: &[V2]) -> Vec<V2> {
    let mut v: Vec<V2> = p.to_vec();
    loop {
        let n = v.len();
        if n < 4 {
            return v;
        }
        let k = (0..n).find(|&i| {
            let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
            cross2(sub2(b, a), sub2(c, b)).abs() < 1e-6 * len2(sub2(b, a)).max(1.0) * len2(sub2(c, b)).max(1.0)
        });
        match k {
            Some(i) => {
                v.remove(i);
            }
            None => return v,
        }
    }
}

/// The outline of two rectangles side by side, counter-clockwise, when it is one loop of six or eight
/// corners (an L, a T or a step).
pub fn joined(a: &[V2], b: &[V2]) -> Option<Vec<V2>> {
    if a.len() != 4 || b.len() != 4 {
        return None;
    }
    let ex = unit2(sub2(a[1], a[0]));
    let ey = geom::left(ex);
    let bounds = |r: &[V2]| -> Option<[f64; 4]> {
        let l: Vec<V2> = r.iter().map(|p| [dot2(*p, ex), dot2(*p, ey)]).collect();
        for i in 0..4 {
            let d = sub2(l[(i + 1) % 4], l[i]);
            if d[0].abs() > 0.01 && d[1].abs() > 0.01 {
                return None;
            }
        }
        let f = |k: usize, mx: bool| l.iter().map(|p| p[k]).fold(if mx { f64::MIN } else { f64::MAX }, if mx { f64::max } else { f64::min });
        Some([f(0, false), f(0, true), f(1, false), f(1, true)])
    };
    let bs = [bounds(a)?, bounds(b)?];
    let axis = |k: usize| {
        let mut v: Vec<f64> = bs.iter().flat_map(|b| [b[2 * k], b[2 * k + 1]]).collect();
        v.sort_by(f64::total_cmp);
        v.dedup_by(|x, y| (*x - *y).abs() < 0.5);
        v
    };
    let (xs, ys) = (axis(0), axis(1));
    let (nx, ny) = (xs.len() as isize - 1, ys.len() as isize - 1);
    let cov = |i: isize, j: isize| {
        if i < 0 || j < 0 || i >= nx || j >= ny {
            return false;
        }
        let c = [(xs[i as usize] + xs[i as usize + 1]) / 2.0, (ys[j as usize] + ys[j as usize + 1]) / 2.0];
        bs.iter().any(|b| c[0] > b[0] && c[0] < b[1] && c[1] > b[2] && c[1] < b[3])
    };
    // boundary edges of the covered cells, each cell counter-clockwise
    let mut next: HashMap<(isize, isize), (isize, isize)> = HashMap::new();
    for i in 0..nx {
        for j in 0..ny {
            if !cov(i, j) {
                continue;
            }
            for (open, s, e) in [
                (!cov(i, j - 1), (i, j), (i + 1, j)),
                (!cov(i + 1, j), (i + 1, j), (i + 1, j + 1)),
                (!cov(i, j + 1), (i + 1, j + 1), (i, j + 1)),
                (!cov(i - 1, j), (i, j + 1), (i, j)),
            ] {
                if open && next.insert(s, e).is_some() {
                    return None;
                }
            }
        }
    }
    let &start = next.keys().next()?;
    let mut pts = Vec::new();
    let mut at = start;
    loop {
        pts.push(add2(mul2(ex, xs[at.0 as usize]), mul2(ey, ys[at.1 as usize])));
        at = *next.get(&at)?;
        if at == start || pts.len() > next.len() {
            break;
        }
    }
    if pts.len() != next.len() {
        return None;
    }
    let s = simplify(&pts);
    (s.len() == 6 || s.len() == 8).then_some(s)
}

/// A point inside a simple polygon: its centroid, or else the middle of a diagonal that stays inside.
pub fn inner_point(p: &[V2]) -> V2 {
    let n = p.len().max(1);
    let c = mul2(p.iter().fold([0.0, 0.0], |a, q| add2(a, *q)), 1.0 / n as f64);
    if inside(p, c) {
        return c;
    }
    (0..p.len()).flat_map(|i| (2..p.len() - 1).map(move |k| mul2(add2(p[i], p[(i + k) % p.len()]), 0.5))).find(|m| inside(p, *m)).unwrap_or(c)
}

/// A simple counter-clockwise polygon cut into convex ones: at each reflex corner the incoming side is
/// carried on straight until it meets the outline, which splits an L into two rectangles.
pub fn convex_parts(poly: &[V2]) -> Vec<Vec<V2>> {
    let mut out = Vec::new();
    let mut todo = vec![simplify(poly)];
    let mut guard = 0;
    while let Some(p) = todo.pop() {
        guard += 1;
        let n = p.len();
        let reflex = (0..n).find(|&i| cross2(sub2(p[i], p[(i + n - 1) % n]), sub2(p[(i + 1) % n], p[i])) < -1e-9);
        let Some(i) = reflex.filter(|_| guard < 256) else {
            out.push(p);
            continue;
        };
        let o = p[i];
        let d = unit2(sub2(o, p[(i + n - 1) % n]));
        let mut best: Option<(f64, usize, V2)> = None;
        for j in 0..n {
            if j == i || (j + 1) % n == i {
                continue;
            }
            let (a, b) = (p[j], p[(j + 1) % n]);
            let e = sub2(b, a);
            let den = cross2(d, e);
            if den.abs() < 1e-12 {
                continue;
            }
            let t = cross2(sub2(a, o), e) / den;
            let u = cross2(sub2(a, o), d) / den;
            if t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|x| t < x.0) {
                best = Some((t, j, add2(o, mul2(d, t))));
            }
        }
        let Some((_, j, q)) = best else {
            out.push(p);
            continue;
        };
        let mut a = Vec::new();
        let mut k = i;
        loop {
            a.push(p[k]);
            if k == j {
                break;
            }
            k = (k + 1) % n;
        }
        a.push(q);
        let mut b = vec![q];
        let mut k = (j + 1) % n;
        loop {
            b.push(p[k]);
            if k == i {
                break;
            }
            k = (k + 1) % n;
        }
        for x in [a, b] {
            let mut x = x;
            x.dedup_by(|u, v| len2(sub2(*u, *v)) < 1e-6);
            if x.len() > 1 && len2(sub2(x[0], x[x.len() - 1])) < 1e-6 {
                x.pop();
            }
            let x = simplify(&x);
            if x.len() >= 3 && poly_area(&x) > 1e-6 {
                todo.push(x);
            }
        }
    }
    out
}

/// Floor or ceiling pieces filling a wall loop: inside the walls' faces, convex.
pub fn fill(loop_pts: &[V2], walls: &[&Wall]) -> Result<Vec<Vec<V2>>, String> {
    let t = walls.iter().map(|w| w.t).fold(0.0, f64::max);
    let inner = geom::clear_corners(&geom::inset(&simplify(loop_pts), t / 2.0).ok_or("комната уже толщины стен")?);
    if poly_area(&inner) <= 1.0 {
        return Err("комната уже толщины стен".into());
    }
    let parts = convex_parts(&inner);
    if parts.iter().map(|p| poly_area(p)).sum::<f64>() < poly_area(&inner) - 1.0 {
        return Err("не вышло разрезать пол на выпуклые части".into());
    }
    Ok(parts)
}

// ------------------------------------------------------------------------------------------ moving

/// A wall of a room moved by `by` along its normal (left side): the room's walls ending on it follow,
/// and so do the corners of its floors and ceilings on that side. Returns (entities to drop, parts to write),
/// `remove[i]` written again as `add[i]`.
pub fn move_wall(parts: &[Found], ent: u64, by: f64) -> Result<(Vec<u64>, Vec<Built>), String> {
    let f = parts.iter().find(|f| f.ent == ent).ok_or("нет такой стены")?;
    let Part::Wall(w) = &f.built.part else { return Err("это не стена".into()) };
    let group = f.built.group.clone();
    let n = w.normal();
    let delta = mul2(n, by);
    let (oa, ob) = (w.a, w.b);
    let mut remove = Vec::new();
    let mut add = Vec::new();
    for g in parts {
        if g.built.group != group || group.is_none() && g.ent != ent {
            continue;
        }
        match &g.built.part {
            // a plinth is refitted to its walls afterwards (plinth::refit)
            Part::Stair(_) | Part::Fence(_) | Part::Ramp(_) => {}
            Part::Slab(s) if s.kind == "found" => {}
            Part::Wall(x) => {
                let mut y = x.clone();
                let mut hit = false;
                for p in [&mut y.a, &mut y.b] {
                    if len2(sub2(*p, oa)) < geom::JOIN_EPS || len2(sub2(*p, ob)) < geom::JOIN_EPS {
                        *p = add2(*p, delta);
                        hit = true;
                    }
                }
                if !hit {
                    continue;
                }
                if y.len() < 16.0 {
                    return Err("стена стала бы короче 16 единиц".into());
                }
                // openings keep their place in the world
                let shift = dot2(sub2(x.a, y.a), y.dir());
                for o in &mut y.openings {
                    o.at += shift;
                }
                remove.push(g.ent);
                add.push(Built { part: Part::Wall(y), group: g.built.group.clone() });
            }
            Part::Roof(rf) => {
                let mut t = rf.clone();
                let mut hit = false;
                for p in &mut t.rect {
                    if dot2(sub2(*p, oa), n).abs() < 1.0 {
                        *p = add2(*p, delta);
                        hit = true;
                    }
                }
                if hit {
                    // openings in it keep their place in the world, as a wall's do
                    for (i, h) in rf.holes.iter().enumerate() {
                        t.put_hole(i, rf.hole_at(h));
                    }
                    remove.push(g.ent);
                    add.push(Built { part: Part::Roof(t), group: g.built.group.clone() });
                }
            }
            Part::Slab(s) => {
                let mut t = s.clone();
                let d = w.dir();
                let l = w.len();
                let mut hit = false;
                for p in &mut t.poly {
                    let off = dot2(sub2(*p, oa), n).abs();
                    let along = dot2(sub2(*p, oa), d);
                    if (off - w.t / 2.0).abs() < 1.0 && along > -w.t - 1.0 && along < l + w.t + 1.0 {
                        *p = add2(*p, delta);
                        hit = true;
                    }
                }
                if hit {
                    remove.push(g.ent);
                    add.push(Built { part: Part::Slab(t), group: g.built.group.clone() });
                }
            }
        }
    }
    Ok((remove, add))
}

/// Walls a delete of `gone` would take from a room left standing: a wall of a deleted room that the next
/// room was built against (it has no wall of its own there) closes that room too. Each goes over to that
/// room's group instead. (wall, the same with the new group)
pub fn kept_shared(parts: &[Found], gone: &[u64]) -> Vec<(u64, Built)> {
    let stay: Vec<(&Wall, &str)> = parts
        .iter()
        .filter(|f| !gone.contains(&f.ent))
        .filter_map(|f| match (&f.built.part, f.built.group.as_deref()) {
            (Part::Wall(w), Some(g)) => Some((w, g)),
            _ => None,
        })
        .collect();
    let mut out = Vec::new();
    for f in parts.iter().filter(|f| gone.contains(&f.ent)) {
        let (Part::Wall(w), Some(g)) = (&f.built.part, f.built.group.as_deref()) else { continue };
        // only when its whole room goes: the shared wall picked alone is what was asked for
        if stay.iter().any(|s| s.1 == g) {
            continue;
        }
        let near = |p: V2, x: &Wall| seg_dist(p, x.a, x.b).0 < w.t.max(x.t);
        let level = |x: &Wall| x.base < w.top - 1.0 && w.base < x.top - 1.0;
        let mut groups: Vec<&str> = stay.iter().map(|s| s.1).filter(|o| *o != g).collect();
        groups.sort();
        groups.dedup();
        let len = len2(sub2(w.b, w.a));
        if len < 1.0 {
            continue;
        }
        let dir = mul2(sub2(w.b, w.a), 1.0 / len);
        let kept = groups.into_iter().find_map(|o| {
            let ws: Vec<&Wall> = stay.iter().filter(|s| s.1 == o && level(s.0)).map(|s| s.0).collect();
            // the room has a wall of its own along this one: nothing to keep
            let own = ws.iter().any(|x| seg_dist(x.a, w.a, w.b).0 < w.t && seg_dist(x.b, w.a, w.b).0 < w.t);
            if own {
                return None;
            }
            if ws.iter().any(|x| near(w.a, x)) && ws.iter().any(|x| near(w.b, x)) {
                return Some((o, w.clone()));
            }
            // the room leans on a stretch of it only (a short wing on a long room): that stretch is kept
            let mut at: Vec<f64> = ws
                .iter()
                .flat_map(|x| [x.a, x.b])
                .filter(|p| seg_dist(*p, w.a, w.b).0 < w.t.max(1.0))
                .map(|p| dot2(sub2(p, w.a), dir).clamp(0.0, len))
                .collect();
            at.sort_by(|a, b| a.total_cmp(b));
            let (s0, s1) = (*at.first()?, *at.last()?);
            if s1 - s0 < 8.0 {
                return None;
            }
            let openings = w.openings.iter().filter(|q| q.at - q.w / 2.0 >= s0 - 0.01 && q.at + q.w / 2.0 <= s1 + 0.01).map(|q| geom::Opening { at: q.at - s0, ..q.clone() }).collect();
            Some((o, Wall { a: add2(w.a, mul2(dir, s0)), b: add2(w.a, mul2(dir, s1)), openings, ..w.clone() }))
        });
        if let Some((o, wall)) = kept {
            out.push((f.ent, Built { part: Part::Wall(wall), group: Some(o.to_string()) }));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use geom::Mats;

    fn w(a: V2, b: V2) -> Wall {
        Wall { a, b, bottom: -16.0, base: 0.0, top: 128.0, t: 8.0, mats: Mats { out: "A".into(), inn: "B".into(), edge: "C".into() }, openings: vec![], crenel: 0.0 }
    }

    #[test]
    fn a_wall_the_next_room_leans_on_stays_with_it() {
        let f = |ent: u64, a: V2, b: V2, g: &str| Found { ent, solids: vec![], built: Built { part: Part::Wall(w(a, b)), group: Some(g.into()) } };
        // r1 is the square on the left; r2 was built against its east wall and has three of its own
        let parts = vec![
            f(1, [0.0, 0.0], [256.0, 0.0], "r1"),
            f(2, [256.0, 0.0], [256.0, 192.0], "r1"),
            f(3, [256.0, 192.0], [0.0, 192.0], "r1"),
            f(4, [0.0, 192.0], [0.0, 0.0], "r1"),
            f(5, [256.0, 0.0], [512.0, 0.0], "r2"),
            f(6, [512.0, 0.0], [512.0, 192.0], "r2"),
            f(7, [512.0, 192.0], [256.0, 192.0], "r2"),
        ];
        let k = kept_shared(&parts, &[1, 2, 3, 4]);
        assert_eq!(k.len(), 1);
        assert_eq!((k[0].0, k[0].1.group.as_deref()), (2, Some("r2")));
        let after: Vec<Wall> = parts.iter().filter(|p| p.ent > 4 || p.ent == 2).filter_map(|p| if let Part::Wall(x) = &p.built.part { Some(x.clone()) } else { None }).collect();
        assert!(!loops_at(&after, [384.0, 96.0]).is_empty(), "the second room is still closed");
        // with a wall of its own there, the first room's goes
        let mut own = parts.clone();
        own.push(f(8, [256.0, 192.0], [256.0, 0.0], "r2"));
        assert!(kept_shared(&own, &[1, 2, 3, 4]).is_empty());
        // the shared wall deleted alone goes: that is what was asked
        assert!(kept_shared(&parts, &[2]).is_empty());
    }

    #[test]
    fn a_short_wing_keeps_the_stretch_of_wall_it_leans_on() {
        let f = |ent: u64, x: Wall, g: &str| Found { ent, solids: vec![], built: Built { part: Part::Wall(x), group: Some(g.into()) } };
        // a long room and a short wing on part of its north side; a door in that stretch, a window past it
        let mut north = w([512.0, 256.0], [0.0, 256.0]);
        let op = |kind: &str, at: f64| geom::Opening { kind: kind.into(), at, w: 48.0, z0: 0.0, h: 96.0, arch: false, leaf: false, flip: false };
        north.openings = vec![op("window", 100.0), op("door", 400.0)];
        let parts = vec![
            f(1, w([0.0, 0.0], [512.0, 0.0]), "r1"),
            f(2, w([512.0, 0.0], [512.0, 256.0]), "r1"),
            f(3, north, "r1"),
            f(4, w([0.0, 256.0], [0.0, 0.0]), "r1"),
            f(5, w([192.0, 256.0], [192.0, 512.0]), "r2"),
            f(6, w([192.0, 512.0], [0.0, 512.0]), "r2"),
            f(7, w([0.0, 512.0], [0.0, 256.0]), "r2"),
        ];
        let k = kept_shared(&parts, &[1, 2, 3, 4]);
        assert_eq!(k.len(), 1);
        let Part::Wall(x) = &k[0].1.part else { panic!() };
        // the stretch from the wing's east wall to its west wall, the same way round, with the door moved along
        assert_eq!((k[0].0, k[0].1.group.as_deref(), x.a, x.b), (3, Some("r2"), [192.0, 256.0], [0.0, 256.0]));
        assert_eq!(x.openings.iter().map(|o| (o.kind.as_str(), o.at)).collect::<Vec<_>>(), vec![("door", 80.0)]);
        let after: Vec<Wall> = parts.iter().filter(|p| p.ent > 4).filter_map(|p| if let Part::Wall(x) = &p.built.part { Some(x.clone()) } else { None }).chain([x.clone()]).collect();
        assert!(!loops_at(&after, [96.0, 384.0]).is_empty(), "the wing is still closed");
    }

    #[test]
    fn loop_of_room_and_tee() {
        // a square split by a wall from the middle of the bottom side to the top side
        let ws = vec![w([0.0, 0.0], [256.0, 0.0]), w([256.0, 0.0], [256.0, 256.0]), w([256.0, 256.0], [0.0, 256.0]), w([0.0, 256.0], [0.0, 0.0]), w([128.0, 0.0], [128.0, 256.0])];
        let l = loops_at(&ws, [64.0, 64.0]);
        assert!(!l.is_empty());
        let a = poly_area(&simplify(&l[0].0));
        assert!((a - 128.0 * 256.0).abs() < 1.0, "{a}");
        let r = loops_at(&ws, [200.0, 64.0]);
        assert!((poly_area(&simplify(&r[0].0)) - 128.0 * 256.0).abs() < 1.0);
        assert!(loops_at(&ws, [400.0, 64.0]).is_empty());
    }

    #[test]
    fn l_shaped_floor_is_two_convex_pieces() {
        let l = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]];
        let p = convex_parts(&l);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|x| geom::is_convex_ccw(x)));
        let a: f64 = p.iter().map(|x| poly_area(x)).sum();
        assert!((a - poly_area(&l)).abs() < 1e-6);
    }

    #[test]
    fn room_drops_a_side_on_a_wall() {
        let ws = vec![w([0.0, 0.0], [512.0, 0.0])];
        let spec = RoomSpec { a: [0.0, 0.0], b: [256.0, 192.0], base: 0.0, top: 128.0, t: 8.0, mats: ws[0].mats.clone(), fm: "F".into(), cm: "U".into(), floor: true, ceiling: false, upper: false, crenel: 0.0 };
        let r = room(&spec, &ws, "r1").unwrap();
        assert_eq!(r.iter().filter(|b| matches!(b.part, Part::Wall(_))).count(), 3);
        let spec2 = RoomSpec { a: [384.0, 0.0], b: [640.0, 192.0], ..spec };
        assert!(room(&spec2, &ws, "r2").is_err());
    }

    #[test]
    fn moving_a_room_wall_stretches_its_neighbours() {
        let spec = RoomSpec { a: [0.0, 0.0], b: [256.0, 192.0], base: 0.0, top: 128.0, t: 8.0, mats: w([0.0, 0.0], [1.0, 0.0]).mats, fm: "F".into(), cm: "U".into(), floor: true, ceiling: true, upper: false, crenel: 0.0 };
        let parts: Vec<Found> = room(&spec, &[], "r1").unwrap().into_iter().enumerate().map(|(i, b)| Found { ent: i as u64 + 1, solids: vec![], built: b }).collect();
        // ent 2 is the east wall (256,0)->(256,192); its left normal points west, into the room
        let (rm, add) = move_wall(&parts, 2, -64.0).unwrap();
        assert_eq!(rm.len(), 5, "{rm:?}");
        let mut xs: Vec<f64> = add.iter().filter_map(|b| if let Part::Slab(s) = &b.part { Some(s.poly.iter().map(|p| p[0]).fold(0.0, f64::max)) } else { None }).collect();
        xs.dedup();
        assert_eq!(xs, vec![316.0]);
    }
}
