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

/// Walls whose blocks are not what their recipe writes now: (written by an older version, changed by hand).
pub fn stale(world: &World) -> (Vec<u64>, Vec<u64>) {
    let parts = world.resource::<BuiltCache>().parts.clone();
    let walls: Vec<_> = parts.iter().filter(|f| matches!(f.built.part, Part::Wall(_))).collect();
    if walls.is_empty() {
        return (vec![], vec![]);
    }
    let ents: Vec<u64> = walls.iter().map(|f| f.ent).collect();
    let Ok(p) = plan(&parts, &ents, walls.iter().map(|f| f.built.clone()).collect()) else { return (vec![], vec![]) };
    let ed = world.resource::<crate::editor::Editor>();
    let nl = ed.doc.line_break();
    let (mut old, mut hand) = (Vec::new(), Vec::new());
    for (f, (_, brushes)) in walls.iter().zip(&p.add) {
        let mut id = 0;
        let want: Vec<String> = brushes.iter().map(|b| super::geom::solid_text(b, nl, &mut || { id += 1; id }).1).collect();
        let have: Option<Vec<String>> = f.solids.iter().map(|s| ed.doc.solid(*s).map(str::to_string)).collect();
        let (Some(want), Some(have)) = (shape(&want), have.as_deref().and_then(shape)) else { continue };
        if want.key == have.key {
            continue;
        }
        let inside = (0..3).all(|k| have.bx[0][k] >= want.bx[0][k] - 1.0 && have.bx[1][k] <= want.bx[1][k] + 1.0);
        // the old pieces were set back half a unit around openings: a sliver of the wall's volume
        let same = (have.vol - want.vol).abs() <= 0.03 * want.vol.max(1.0);
        if inside && same {
            old.push(f.ent);
        } else {
            hand.push(f.ent);
        }
    }
    (old, hand)
}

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

    #[test]
    fn a_box_reads_its_volume() {
        let text = "solid\n{\n\t\"id\" \"1\"\n\tside\n\t{\n\t\t\"id\" \"2\"\n\t\t\"plane\" \"(0 16 8) (32 16 8) (32 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"3\"\n\t\t\"plane\" \"(0 0 0) (32 0 0) (32 16 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"4\"\n\t\t\"plane\" \"(0 16 8) (0 0 8) (0 0 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"5\"\n\t\t\"plane\" \"(32 16 0) (32 0 0) (32 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"6\"\n\t\t\"plane\" \"(32 16 8) (0 16 8) (0 16 0)\"\n\t\t\"material\" \"X\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"7\"\n\t\t\"plane\" \"(32 0 0) (0 0 0) (0 0 8)\"\n\t\t\"material\" \"X\"\n\t}\n}\n";
        let (pts, vol, bx) = read(text).expect("parses");
        assert_eq!(pts.len(), 8);
        assert!((vol - 32.0 * 16.0 * 8.0).abs() < 1e-6, "{vol}");
        assert_eq!(bx, [[0.0, 0.0, 0.0], [32.0, 16.0, 8.0]]);
    }
}
