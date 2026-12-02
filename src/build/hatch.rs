//! «Люк с лестницей»: a hole in a ceiling with a ladder up to it from the floor below. The ladder is drawn
//! with brushes standing against one edge of the hole; the player climbs it the way the game's own ladders
//! work, a `func_useableladder` on a line in front of it with a step-off point at each end (see `ladder.rs`).
//! Those three entities carry `KEY`, so writing the ceiling again finds and replaces them.

use super::geom::{self, SideSpec, V2, add2, dot2, len2, mul2, sub2, unit2};
use super::parts::{HatchLadder, Slab};
use crate::doc::{Ent, fmt_num};

pub const KEY: &str = "rh_hatch";

/// Rails, and how far apart their outer faces are.
const RAIL: f64 = 2.0;
const WIDTH: f64 = 20.0;
const RUNG: f64 = 1.5;
const RUNG_STEP: f64 = 12.0;
/// The rails stand up past the ceiling's top this much: something to hold on to at the top.
const OVER: f64 = 16.0;
/// Player's half width, and the room he needs in front of the ladder to climb through the hole.
const HULL: f64 = 16.0;
pub const MIN_ALONG: f64 = WIDTH.max(2.0 * HULL + 1.0);
pub const MIN_DEEP: f64 = RAIL + crate::ladder::OFF + HULL + 1.0;
const STEP_IN: f64 = HULL + 8.0;
const STEP_OUT: f64 = 32.0;

/// The ladder's edge in plan: its middle, along the edge, and into the hole.
fn edge_of(s: &Slab, l: &HatchLadder) -> Option<(V2, V2, V2, f64, f64)> {
    let h = s.holes.get(l.hole).filter(|h| h.len() >= 3)?;
    let m = h.len();
    let (a, b) = (h[l.edge % m], h[(l.edge + 1) % m]);
    if len2(sub2(b, a)) < 1e-6 {
        return None;
    }
    let e = unit2(sub2(b, a));
    let n = geom::left(e);
    let deep = h.iter().map(|p| dot2(sub2(*p, a), n)).fold(0.0, f64::max);
    Some((mul2(add2(a, b), 0.5), e, n, len2(sub2(b, a)), deep))
}

/// A hole too small for a player to climb through: what is short.
pub fn fits(s: &Slab, l: &HatchLadder) -> Result<(), String> {
    let (_, _, _, along, deep) = edge_of(s, l).ok_or("нет такого люка")?;
    if along < MIN_ALONG - 1e-6 || deep < MIN_DEEP - 1e-6 {
        return Err(format!("люк мал для лестницы: нужно хотя бы {} × {}", MIN_ALONG.ceil(), MIN_DEEP.ceil()));
    }
    if s.z1 - l.z0 < crate::ladder::MIN_HEIGHT {
        return Err("под люком нет высоты для лестницы".into());
    }
    Ok(())
}

fn block(c: V2, e: V2, n: V2, a: (f64, f64), d: (f64, f64), z: (f64, f64), mat: &str) -> Vec<SideSpec> {
    let p = |x: f64, y: f64| add2(c, add2(mul2(e, x), mul2(n, y)));
    geom::slab_sides(&[p(a.0, d.0), p(a.1, d.0), p(a.1, d.1), p(a.0, d.1)], z.0, z.1, mat, mat, mat)
}

/// Rails and rungs, standing in the hole against its edge from the floor to just over the ceiling.
pub fn brushes(s: &Slab, l: &HatchLadder) -> Vec<Vec<SideSpec>> {
    let Some((c, e, n, _, _)) = edge_of(s, l) else { return Vec::new() };
    // `e` runs along the hole's edge counter-clockwise, `n` into the hole: a right-handed box needs them
    // in that order
    let (half, top) = (WIDTH / 2.0, s.z1 + OVER);
    let mat = s.rim.as_str();
    let mut out = vec![block(c, e, n, (-half, -half + RAIL), (0.0, RAIL), (l.z0, top), mat), block(c, e, n, (half - RAIL, half), (0.0, RAIL), (l.z0, top), mat)];
    let mut z = l.z0 + RUNG_STEP;
    while z + RUNG < s.z1 - 1.0 {
        out.push(block(c, e, n, (-half + RAIL, half - RAIL), (0.5, RAIL - 0.5), (z, z + RUNG), mat));
        z += RUNG_STEP;
    }
    out
}

/// Where the player's feet go: bottom and top of the climb, the step-off below and the one above.
pub fn climb(s: &Slab, l: &HatchLadder) -> Option<([f64; 3], [f64; 3], [f64; 3], [f64; 3])> {
    let (c, _, n, _, _) = edge_of(s, l)?;
    let line = add2(c, mul2(n, RAIL + crate::ladder::OFF));
    let r = |p: V2, z: f64| [p[0].round(), p[1].round(), z.round()];
    Some((r(line, l.z0), r(line, s.z1), r(add2(line, mul2(n, STEP_OUT)), l.z0), r(add2(c, mul2(n, -STEP_IN)), s.z1)))
}

/// The same ladder after the ceiling is written again: by where it stands.
pub fn tag(s: &Slab, l: &HatchLadder) -> String {
    let (c, ..) = edge_of(s, l).unwrap_or(([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], 0.0, 0.0));
    format!("{},{},{}", c[0].round(), c[1].round(), s.z1.round())
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt_num(v[0] as f32), fmt_num(v[1] as f32), fmt_num(v[2] as f32))
}

/// The climbing entities of a ladder, each with its own key under `KEY`.
pub fn entities(s: &Slab, l: &HatchLadder) -> Vec<(String, Ent)> {
    let Some((p0, p1, down, up)) = climb(s, l) else { return Vec::new() };
    let t = tag(s, l);
    let name = format!("hatch_ladder_{}", t.replace([',', '-', '.'], "_"));
    let mut lad = Ent { kv: vec![("classname".into(), crate::ladder::CLASS.into())], subs: String::new() };
    lad.set("origin", fmt3(p0));
    lad.set("point0", fmt3(p0));
    lad.set("point1", fmt3(p1));
    lad.set("spawnflags", "0");
    lad.set("StartDisabled", "0");
    lad.set("targetname", name.clone());
    lad.set(crate::mech::NAME_KEY, "Лестница в люке");
    lad.set(KEY, format!("{t}:ladder"));
    let mut out = vec![(format!("{t}:ladder"), lad)];
    for (k, at) in [("down", down), ("up", up)] {
        let mut d = Ent { kv: vec![("classname".into(), crate::ladder::DISMOUNT.into())], subs: String::new() };
        d.set("origin", fmt3(at));
        d.set("target", name.clone());
        d.set(KEY, format!("{t}:{k}"));
        out.push((format!("{t}:{k}"), d));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ceiling() -> Slab {
        Slab {
            kind: "ceiling".into(),
            poly: vec![[0.0, 0.0], [256.0, 0.0], [256.0, 192.0], [0.0, 192.0]],
            z0: 120.0,
            z1: 128.0,
            top: "T".into(),
            bottom: "B".into(),
            rim: "R".into(),
            holes: vec![vec![[100.0, 80.0], [148.0, 80.0], [148.0, 120.0], [100.0, 120.0]]],
            ladders: vec![HatchLadder { hole: 0, edge: 1, z0: 0.0 }],
        }
    }

    fn inside(b: &[SideSpec], p: [f64; 3]) -> bool {
        b.iter().all(|s| {
            let (n, d) = geom::plane_of(&s.pts);
            n[0] * p[0] + n[1] * p[1] + n[2] * p[2] <= d + 1e-6
        })
    }

    #[test]
    fn the_ladder_stands_in_the_hole_and_the_player_fits_through() {
        let s = ceiling();
        let l = &s.ladders[0];
        fits(&s, l).unwrap();
        let b = brushes(&s, l);
        // two rails and a rung every 12 units
        assert_eq!(b.len(), 2 + 10);
        for x in &b {
            let t = geom::solid_text(x, "\n", &mut { let mut k = 0; move || { k += 1; k } }).1;
            let solid = crate::brushedit::parse(&t).expect("parses");
            let (faces, _) = crate::brush::solid_faces(&solid);
            assert_eq!(faces.len(), 6, "a box");
        }
        // against the edge x = 148, inside the hole
        assert!(b.iter().any(|x| inside(x, [147.0, 91.0, 60.0])));
        assert!(!b.iter().any(|x| inside(x, [149.0, 91.0, 60.0])));
        let (p0, p1, down, up) = climb(&s, l).unwrap();
        assert_eq!(p0, [129.0, 100.0, 0.0]);
        assert_eq!(p1, [129.0, 100.0, 128.0]);
        // the player's box on the line stays clear of the rails and of the hole's other sides
        for p in [p0, p1] {
            assert!(p[0] + HULL <= 148.0 - RAIL + 1e-6 && p[0] - HULL >= 100.0);
            assert!(p[1] - HULL >= 80.0 && p[1] + HULL <= 120.0);
        }
        assert_eq!(down[0], 97.0);
        // he steps off onto the ceiling behind the ladder
        assert!(up[0] > 148.0 + HULL && up[2] == 128.0);
        let e = entities(&s, l);
        assert_eq!(e.len(), 3);
        assert_eq!(e[0].1.get("targetname"), e[1].1.get("target"));
    }

    #[test]
    fn too_small_a_hole_is_refused() {
        let mut s = ceiling();
        s.holes[0] = vec![[100.0, 80.0], [130.0, 80.0], [130.0, 120.0], [100.0, 120.0]];
        assert!(fits(&s, &s.ladders[0].clone()).is_err());
    }
}
