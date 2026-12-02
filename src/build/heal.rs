//! Walls written by an older version of the build tool: the recipe is the same, the blocks are not (pieces
//! around openings set back 0.5 and cut so that vbsp has to patch their joints). Written again from the
//! recipe they come out flush. A wall whose blocks were changed by hand since is left alone: its blocks
//! leave the wall's box or no longer fill the same volume.

use bevy::prelude::*;

use super::parts::{Built, Part};
use super::{plan, BuiltCache, Plan};
use crate::brush::solid_faces;

type Key = Vec<Vec<[i64; 3]>>;

/// Corners of one block, rounded to a twentieth of a unit, in a fixed order; with its volume and box.
fn read(text: &str) -> Option<(Vec<[i64; 3]>, f64, [[f64; 3]; 2])> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = solid_faces(&solid);
    let mut pts: Vec<[i64; 3]> = Vec::new();
    let mut vol = 0.0;
    let mut bx = [[f64::MAX; 3], [f64::MIN; 3]];
    for f in &faces {
        let v = &f.verts;
        for p in v {
            let q = [p[0], p[1], p[2]];
            pts.push([(q[0] * 20.0).round() as i64, (q[1] * 20.0).round() as i64, (q[2] * 20.0).round() as i64]);
            for k in 0..3 {
                bx[0][k] = bx[0][k].min(q[k]);
                bx[1][k] = bx[1][k].max(q[k]);
            }
        }
        // signed tetrahedra from the origin, the face fanned from its first corner
        for i in 1..v.len().saturating_sub(1) {
            let (a, b, c) = ([v[0][0], v[0][1], v[0][2]], [v[i][0], v[i][1], v[i][2]], [v[i + 1][0], v[i + 1][1], v[i + 1][2]]);
            vol += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
    }
    pts.sort();
    pts.dedup();
    Some((pts, vol.abs() / 6.0, bx))
}

struct Shape {
    key: Key,
    vol: f64,
    bx: [[f64; 3]; 2],
}

fn shape(texts: &[String]) -> Option<Shape> {
    let mut key = Vec::new();
    let mut vol = 0.0;
    let mut bx = [[f64::MAX; 3], [f64::MIN; 3]];
    for t in texts {
        let (k, v, b) = read(t)?;
        key.push(k);
        vol += v;
        for i in 0..3 {
            bx[0][i] = bx[0][i].min(b[0][i]);
            bx[1][i] = bx[1][i].max(b[1][i]);
        }
    }
    key.sort();
    Some(Shape { key, vol, bx })
}

/// Planes of a convex block as (outward normal, offset), oriented by the block's own middle.
fn planes(text: &str) -> Option<Vec<([f64; 3], f64)>> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = solid_faces(&solid);
    let all: Vec<[f64; 3]> = faces.iter().flat_map(|f| f.verts.iter().map(|p| [p[0], p[1], p[2]])).collect();
    if all.is_empty() {
        return None;
    }
    let n = all.len() as f64;
    let c = all.iter().fold([0.0; 3], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n, a[2] + p[2] / n]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    Some(
        faces
            .iter()
            .filter(|f| !f.verts.is_empty())
            .map(|f| {
                let mut nv = [f.normal[0], f.normal[1], f.normal[2]];
                let l = dot(nv, nv).sqrt().max(1e-12);
                nv = [nv[0] / l, nv[1] / l, nv[2] / l];
                let v0 = [f.verts[0][0], f.verts[0][1], f.verts[0][2]];
                let mut d = dot(nv, v0);
                if dot(nv, c) > d {
                    nv = [-nv[0], -nv[1], -nv[2]];
                    d = -d;
                }
                (nv, d)
            })
            .collect(),
    )
}

/// The saved blocks fill what the recipe's pieces fill: sampled over the wall's box, every point at least
/// `slack` from a face of the recipe's pieces is covered by as many saved blocks as recipe pieces (one inside,
/// none outside). Points nearer a face are skipped, which lets the older half-unit recess through and nothing
/// else: a block moved, deleted, stretched or added leaves points covered twice or not at all.
fn same_fill(want: &[Vec<([f64; 3], f64)>], have: &[Vec<([f64; 3], f64)>], bx: [[f64; 3]; 2], slack: f64) -> bool {
    let (bad, all) = fill_misses(want, have, bx, slack);
    // an older cut may stand a little off near its openings; a block moved or gone shows over far more
    bad * 100 <= all
}

/// Sampled points where the saved blocks and the recipe's pieces disagree, and all points looked at.
fn fill_misses(want: &[Vec<([f64; 3], f64)>], have: &[Vec<([f64; 3], f64)>], bx: [[f64; 3]; 2], slack: f64) -> (usize, usize) {
    let (mut bad, mut all) = (0, 0);
    let size = (0..3).map(|k| bx[1][k] - bx[0][k]).fold(0.0, f64::max);
    let step = (size / 96.0).max(3.0);
    let dist = |b: &Vec<([f64; 3], f64)>, p: [f64; 3]| b.iter().map(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d).fold(f64::MIN, f64::max);
    let mut x = bx[0][0] - 2.0 + 0.37;
    while x < bx[1][0] + 2.0 {
        let mut y = bx[0][1] - 2.0 + 0.29;
        while y < bx[1][1] + 2.0 {
            let mut z = bx[0][2] - 2.0 + 0.23;
            while z < bx[1][2] + 2.0 {
                let p = [x, y, z];
                let ds: Vec<f64> = want.iter().map(|b| dist(b, p)).collect();
                if ds.iter().all(|d| d.abs() >= slack) {
                    let w = ds.iter().filter(|d| **d < 0.0).count();
                    let h = have.iter().filter(|b| dist(b, p) < 0.0).count();
                    all += 1;
                    bad += usize::from(w != h);
                }
                z += step;
            }
            y += step;
        }
        x += step;
    }
    (bad, all)
}

fn materials(texts: &[String]) -> std::collections::BTreeSet<String> {
    texts.iter().filter_map(|t| crate::brushedit::parse(t)).flat_map(|s| s.sides.into_iter().map(|x| x.material.to_ascii_uppercase())).collect()
}

/// Walls whose blocks are not what their recipe writes now: (written by an older version, left alone). Left
/// alone are walls changed by hand, and older ones meeting such a wall, since rebuilding a wall rebuilds the
/// walls it meets as well.
pub fn stale(world: &World) -> (Vec<u64>, Vec<u64>) {
    let (old, hand, _) = stale_why(world);
    (old, hand)
}

/// `stale`, with what each differing wall showed: box, volume, materials, sampled points off.
pub fn stale_why(world: &World) -> (Vec<u64>, Vec<u64>, Vec<String>) {
    let mut why = Vec::new();
    let parts = world.resource::<BuiltCache>().parts.clone();
    // an older version wrote plain walls the same way; only openings and battlements were cut otherwise
    let walls: Vec<_> = parts.iter().filter(|f| matches!(&f.built.part, Part::Wall(w) if !w.openings.is_empty() || w.crenel > 0.0)).collect();
    if walls.is_empty() {
        return (vec![], vec![], why);
    }
    let ents: Vec<u64> = walls.iter().map(|f| f.ent).collect();
    let Ok(p) = plan(&parts, &ents, walls.iter().map(|f| f.built.clone()).collect()) else { return (vec![], vec![], why) };
    let ed = world.resource::<crate::editor::Editor>();
    let nodraw = super::geom::NODRAW.to_ascii_uppercase();
    let nl = ed.doc.line_break();
    let (mut old, mut hand) = (Vec::new(), Vec::new());
    for (f, (_, brushes)) in walls.iter().zip(&p.add) {
        let Part::Wall(w) = &f.built.part else { continue };
        let mut id = 0;
        let want_t: Vec<String> = brushes.iter().map(|b| super::geom::solid_text(b, nl, &mut || { id += 1; id }).1).collect();
        let Some(have_t): Option<Vec<String>> = f.solids.iter().map(|s| ed.doc.solid(*s).map(str::to_string)).collect() else { continue };
        let (Some(want), Some(have)) = (shape(&want_t), shape(&have_t)) else { continue };
        if want.key == have.key {
            continue;
        }
        let inside = (0..3).all(|k| have.bx[0][k] >= want.bx[0][k] - 1.0 && have.bx[1][k] <= want.bx[1][k] + 1.0);
        // the older pieces stood half a unit back around the openings: at most that much volume differs
        let recess: f64 = w.openings.iter().map(|o| 0.5 * w.t * 2.0 * (o.w + o.h)).sum::<f64>() + 1.0;
        let same = (have.vol - want.vol).abs() <= recess;
        let mats = materials(&want_t);
        let dressed = materials(&have_t).iter().all(|m| *m == nodraw || mats.contains(m));
        let wp: Option<Vec<_>> = want_t.iter().map(|t| planes(t)).collect();
        let hp: Option<Vec<_>> = have_t.iter().map(|t| planes(t)).collect();
        let (bad, all) = match (&wp, &hp) {
            (Some(wp), Some(hp)) => fill_misses(wp, hp, want.bx, SLACK),
            _ => (1, 0),
        };
        let filled = bad * 100 <= all;
        why.push(format!("{}: box {inside}, volume {:.0} of {:.0} (±{recess:.0}), materials {dressed}, points off {bad} of {all}", f.ent, have.vol, want.vol));
        if inside && same && dressed && filled {
            old.push(f.ent);
        } else {
            hand.push(f.ent);
        }
    }
    let wall_of = |e: u64| parts.iter().find(|f| f.ent == e).and_then(|f| if let Part::Wall(w) = &f.built.part { Some(w.clone()) } else { None });
    let hands: Vec<_> = hand.iter().filter_map(|e| wall_of(*e)).collect();
    let (mut keep, mut near) = (Vec::new(), Vec::new());
    for e in old {
        match wall_of(e) {
            Some(w) if hands.iter().any(|h| super::touches(&w, h) || super::touches(h, &w)) => near.push(e),
            _ => keep.push(e),
        }
    }
    hand.extend(near);
    (keep, hand, why)
}

/// How far from a face of the recipe's pieces a sampled point must be to count, units: an older cut stood
/// half a unit to a unit off near its openings.
const SLACK: f64 = 2.0;

/// The walls in `ents` written again from their recipes, with the walls they meet.
pub fn heal_plan(world: &World, ents: &[u64]) -> Result<Plan, String> {
    let parts = &world.resource::<BuiltCache>().parts;
    let add: Vec<Built> = ents.iter().filter_map(|e| parts.iter().find(|f| f.ent == *e)).map(|f| f.built.clone()).collect();
    if add.is_empty() {
        return Err("нечего выравнивать".into());
    }
    plan(parts, ents, add)
}

/// What the offer says about the map, or None when nothing is out of date.
pub fn offer_text(old: usize, hand: usize) -> Option<String> {
    if old == 0 {
        return None;
    }
    let walls = crate::names::plural(old, "стена", "стены", "стен");
    let mut s = format!("На карте {old} {walls} со швами от старой версии — выровнять все?");
    if hand > 0 {
        s += &format!(" {hand} {} вручную — не тронуты.", crate::names::plural(hand, "изменена", "изменены", "изменены"));
    }
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offer_reads_plainly() {
        assert_eq!(offer_text(0, 3), None);
        assert_eq!(offer_text(1, 0).unwrap(), "На карте 1 стена со швами от старой версии — выровнять все?");
        assert_eq!(offer_text(5, 2).unwrap(), "На карте 5 стен со швами от старой версии — выровнять все? 2 изменены вручную — не тронуты.");
    }

    fn cube(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], f64)> {
        vec![([1.0, 0.0, 0.0], hi[0]), ([-1.0, 0.0, 0.0], -lo[0]), ([0.0, 1.0, 0.0], hi[1]), ([0.0, -1.0, 0.0], -lo[1]), ([0.0, 0.0, 1.0], hi[2]), ([0.0, 0.0, -1.0], -lo[2])]
    }

    #[test]
    fn the_fill_tells_an_older_recess_from_a_moved_block() {
        // a wall 128 long in two pieces split at x 48
        let want = vec![cube([0.0, 0.0, 0.0], [48.0, 16.0, 96.0]), cube([48.0, 0.0, 0.0], [128.0, 16.0, 96.0])];
        let bx = [[0.0, 0.0, 0.0], [128.0, 16.0, 96.0]];
        assert!(same_fill(&want, &want, bx, 0.75));
        // cut elsewhere, and the first piece set back half a unit: an older version
        let older = vec![cube([0.0, 0.5, 0.0], [64.0, 16.0, 96.0]), cube([64.0, 0.0, 0.0], [128.0, 16.0, 96.0])];
        assert!(same_fill(&want, &older, bx, 0.75));
        // the first piece moved 32 along: a gap and an overlap
        let moved = vec![cube([32.0, 0.0, 0.0], [80.0, 16.0, 96.0]), cube([48.0, 0.0, 0.0], [128.0, 16.0, 96.0])];
        assert!(!same_fill(&want, &moved, bx, 0.75));
        // one piece gone
        assert!(!same_fill(&want, &want[1..], bx, 0.75));
    }

    #[test]
    fn a_box_reads_its_volume() {
        let text = "solid\n{\n\t\"id\" \"1\"\n\tside\n\t{\n\t\t\"id\" \"2\"\n\t\t\"plane\" \"(0 16 8) (32 16 8) (32 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"3\"\n\t\t\"plane\" \"(0 0 0) (32 0 0) (32 16 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"4\"\n\t\t\"plane\" \"(0 16 8) (0 0 8) (0 0 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"5\"\n\t\t\"plane\" \"(32 16 0) (32 0 0) (32 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"6\"\n\t\t\"plane\" \"(32 16 8) (0 16 8) (0 16 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"7\"\n\t\t\"plane\" \"(32 0 0) (0 0 0) (0 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n}\n";
        let (pts, vol, bx) = read(text).expect("parses");
        assert_eq!(pts.len(), 8);
        assert!((vol - 32.0 * 16.0 * 8.0).abs() < 1e-6, "{vol}");
        assert_eq!(bx, [[0.0, 0.0, 0.0], [32.0, 16.0, 8.0]]);
    }
}
