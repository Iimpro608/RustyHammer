//! Towers: a closed ring of walls round a centre, with a floor and a deck inside, all in one group like
//! a room. The ring is ordinary walls, so openings, battlements, stairwells and «Править» work on it as
//! on any wall; the group's shape (centre, radius, sides) is read back from the walls themselves.

use std::f64::consts::PI;

use super::geom::{self, V2, Wall, add2, len2, mul2, sub2};
use super::parts::{Built, Part};
use super::{Found, room};

/// Ready towers: (code, card name, sides).
pub const TOWERS: [(&str, &str, usize); 3] = [("round", "Круглая", 12), ("oct", "Восьмигранная", 8), ("square", "Квадратная", 4)];

pub fn sides_of(code: &str) -> Option<usize> {
    TOWERS.iter().find(|t| t.0 == code).map(|t| t.2)
}

/// Narrowest inside a tower keeps: a player is 32 wide.
pub const MIN_INSIDE: f64 = 48.0;

/// Centreline corners, counter-clockwise, of a ring whose outer faces stand `r` from the centre (the
/// apothem), with a flat side facing the angle `face`.
pub fn ring(c: V2, r: f64, t: f64, n: usize, face: f64) -> Vec<V2> {
    let rv = (r - t / 2.0) / (PI / n as f64).cos();
    (0..n)
        .map(|k| {
            let th = face - PI / n as f64 + 2.0 * PI * k as f64 / n as f64;
            [round3(c[0] + rv * th.cos()), round3(c[1] + rv * th.sin())]
        })
        .collect()
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn check(r: f64, t: f64) -> Result<(), String> {
    if 2.0 * (r - t) < MIN_INSIDE {
        return Err(format!("башня слишком узкая: внутри меньше {MIN_INSIDE:.0} единиц"));
    }
    Ok(())
}

/// A tower's ring read back from the walls of a group.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    pub c: V2,
    /// Outer apothem.
    pub r: f64,
    pub n: usize,
    pub t: f64,
    /// Angle a flat side faces.
    pub face: f64,
    /// The group's walls in order round the ring.
    pub walls: Vec<u64>,
}

/// The group's walls when they close a regular ring on one level.
pub fn ring_of(parts: &[Found], group: &str) -> Option<Ring> {
    let ws: Vec<(u64, &Wall)> = parts.iter().filter(|f| f.built.group.as_deref() == Some(group)).filter_map(|f| if let Part::Wall(w) = &f.built.part { Some((f.ent, w)) } else { None }).collect();
    let n = ws.len();
    if n < 3 {
        return None;
    }
    let (l, t, base) = (ws[0].1.len(), ws[0].1.t, ws[0].1.base);
    if ws.iter().any(|(_, w)| (w.len() - l).abs() > 0.5 || (w.t - t).abs() > 0.01 || (w.base - base).abs() > 0.5) {
        return None;
    }
    let c = mul2(ws.iter().fold([0.0, 0.0], |s, (_, w)| add2(s, w.a)), 1.0 / n as f64);
    let rv = len2(sub2(ws[0].1.a, c));
    if ws.iter().any(|(_, w)| (len2(sub2(w.a, c)) - rv).abs() > 0.5 || (len2(sub2(w.b, c)) - rv).abs() > 0.5) {
        return None;
    }
    // every corner is the end of one wall and the start of another
    if ws.iter().any(|(_, w)| !ws.iter().any(|(_, o)| len2(sub2(o.a, w.b)) < geom::JOIN_EPS)) {
        return None;
    }
    let ang = |p: V2| (p[1] - c[1]).atan2(p[0] - c[0]);
    let mut order: Vec<(f64, u64)> = ws.iter().map(|(e, w)| (ang(mul2(add2(w.a, w.b), 0.5)), *e)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mid = mul2(add2(ws[0].1.a, ws[0].1.b), 0.5);
    Some(Ring { c, r: rv * (PI / n as f64).cos() + t / 2.0, n, t, face: ang(mid), walls: order.into_iter().map(|x| x.1).collect() })
}

/// Floor or deck inside the ring.
pub fn inside(verts: &[V2], t: f64) -> Result<Vec<V2>, String> {
    Ok(geom::clear_corners(&geom::inset(verts, t / 2.0).ok_or("башня уже толщины стен")?))
}

/// The tower's group made again with another radius or number of sides. Walls keep their materials,
/// height and battlements; openings go to the wall now nearest to where they were, at the same share
/// of its length. Floors, decks and the plinth follow the ring; holes in them stay where they are.
pub fn reshape(parts: &[Found], group: &str, r: f64, n: usize) -> Result<(Vec<u64>, Vec<Built>), String> {
    let rg = ring_of(parts, group).ok_or("это не башня")?;
    check(r, rg.t)?;
    if n < 3 {
        return Err("у башни меньше трёх граней".into());
    }
    // one flat side keeps facing the way it did
    let face = rg.face;
    let verts = ring(rg.c, r, rg.t, n, face);
    let mut remove = Vec::new();
    let mut add = Vec::new();
    let walls: Vec<&Found> = rg.walls.iter().filter_map(|e| parts.iter().find(|f| f.ent == *e)).collect();
    let Some(Part::Wall(proto)) = walls.first().map(|f| &f.built.part) else { return Err("это не башня".into()) };
    let mut new_walls: Vec<Wall> = (0..n)
        .map(|k| Wall { a: verts[k], b: verts[(k + 1) % n], openings: vec![], ..proto.clone() })
        .collect();
    let ang = |p: V2| (p[1] - rg.c[1]).atan2(p[0] - rg.c[0]);
    let gap = |a: f64, b: f64| ((a - b + 3.0 * PI).rem_euclid(2.0 * PI) - PI).abs();
    for f in &walls {
        let Part::Wall(w) = &f.built.part else { continue };
        for o in &w.openings {
            let at = add2(w.a, mul2(w.dir(), o.at));
            let k = (0..n).min_by(|&i, &j| gap(ang(mul2(add2(verts[i], verts[(i + 1) % n]), 0.5)), ang(at)).total_cmp(&gap(ang(mul2(add2(verts[j], verts[(j + 1) % n]), 0.5)), ang(at)))).unwrap_or(0);
            let nw = &mut new_walls[k];
            let mut o = o.clone();
            o.at = o.at / w.len() * nw.len();
            nw.openings.push(o);
        }
        remove.push(f.ent);
    }
    for w in new_walls.iter_mut() {
        w.openings.sort_by(|a, b| a.at.total_cmp(&b.at));
    }
    add.extend(new_walls.into_iter().map(|w| Built { part: Part::Wall(w), group: Some(group.into()) }));
    let inner = inside(&verts, rg.t)?;
    for f in parts.iter().filter(|f| f.built.group.as_deref() == Some(group)) {
        match &f.built.part {
            Part::Slab(s) if s.kind == "found" => {
                // flush or standing out, as it was: its half-width against the old ring's
                let half = s.poly.iter().map(|p| p[0]).fold(f64::MIN, f64::max) - s.poly.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
                let ledge = if (half / 2.0 - rg.r).abs() < 0.5 { 0.0 } else { super::plinth::LEDGE };
                let e = r + ledge;
                let mut s = s.clone();
                s.poly = room::rect(sub2(rg.c, [e, e]), add2(rg.c, [e, e]));
                remove.push(f.ent);
                add.push(Built { part: Part::Slab(s), group: Some(group.into()) });
            }
            Part::Slab(s) => {
                let mut s = s.clone();
                s.poly = inner.clone();
                remove.push(f.ent);
                add.push(Built { part: Part::Slab(s), group: Some(group.into()) });
            }
            Part::Roof(rf) if n == 4 => {
                let mut rf = rf.clone();
                let mut rect = verts.clone();
                let first = (0..4).min_by(|&i, &j| (rect[i][1], rect[i][0]).partial_cmp(&(rect[j][1], rect[j][0])).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
                rect.rotate_left(first);
                rf.rect = rect;
                rf.wt = rg.t;
                remove.push(f.ent);
                add.push(Built { part: Part::Roof(rf), group: Some(group.into()) });
            }
            Part::Roof(_) => return Err("крыша стоит только на квадратной башне — уберите её сначала".into()),
            _ => {}
        }
    }
    Ok((remove, add))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::geom::Mats;

    fn tower(n: usize) -> Vec<Found> {
        let v = ring([100.0, 50.0], 96.0, 16.0, n, 0.0);
        (0..n)
            .map(|k| Found {
                ent: k as u64 + 1,
                solids: vec![],
                built: Built {
                    part: Part::Wall(Wall { a: v[k], b: v[(k + 1) % n], bottom: -16.0, base: 0.0, top: 256.0, t: 16.0, mats: Mats { out: "O".into(), inn: "I".into(), edge: "E".into() }, openings: vec![], crenel: 24.0 }),
                    group: Some("r1".into()),
                },
            })
            .collect()
    }

    #[test]
    fn a_ring_reads_back() {
        for n in [4, 8, 12] {
            let p = tower(n);
            let r = ring_of(&p, "r1").expect("ring");
            assert_eq!(r.n, n);
            assert!((r.r - 96.0).abs() < 0.01, "{}", r.r);
            assert!(len2(sub2(r.c, [100.0, 50.0])) < 0.01);
            // the square stands square to the axes
            if n == 4 {
                let Part::Wall(w) = &p[0].built.part else { panic!() };
                assert!((w.a[1] - w.b[1]).abs() < 1e-6 || (w.a[0] - w.b[0]).abs() < 1e-6);
            }
            let walls: Vec<Wall> = p.iter().filter_map(|f| if let Part::Wall(w) = &f.built.part { Some(w.clone()) } else { None }).collect();
            let cuts = geom::joints(&walls);
            for (w, c) in walls.iter().zip(&cuts) {
                assert!(c.iter().all(|e| e.contact && !e.butt), "mitred all round");
                assert!(geom::wall_sides(w, c, 0.0).is_ok());
            }
        }
    }

    #[test]
    fn reshape_keeps_the_doors() {
        let mut p = tower(12);
        if let Part::Wall(w) = &mut p[0].built.part {
            w.openings.push(geom::Opening { kind: "door".into(), at: w.len() / 2.0, w: 32.0, z0: 0.0, h: 96.0, arch: true, leaf: false, flip: false });
        }
        let (rm, add) = reshape(&p, "r1", 128.0, 8).unwrap();
        assert_eq!(rm.len(), 12);
        let ws: Vec<&Wall> = add.iter().filter_map(|b| if let Part::Wall(w) = &b.part { Some(w) } else { None }).collect();
        assert_eq!(ws.len(), 8);
        assert_eq!(ws.iter().map(|w| w.openings.len()).sum::<usize>(), 1);
        assert!(ws.iter().all(|w| w.crenel == 24.0));
        assert!(reshape(&p, "r1", 30.0, 8).is_err());
    }
}
