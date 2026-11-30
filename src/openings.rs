//! Openings of a wall cut with «Вычесть». The wall is the brushes of one entity; when they are all boxes
//! inside one box, what that box has and they do not are its openings: a door or a window can then be moved
//! or filled in, and the wall is cut again from the whole box. Nothing is stored for it, so a wall saved and
//! opened again keeps its openings movable.

use std::collections::BTreeSet;

use crate::brushes::{Brushes, SolidChange};
use crate::brushedit;
use crate::doc::SolidOwner;
use crate::editor::Editor;

pub type Aabb = ([f64; 3], [f64; 3]);

/// A wall with openings.
#[derive(Clone, Debug)]
pub struct Wall {
    pub ids: Vec<u64>,
    pub owner: SolidOwner,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub holes: Vec<Aabb>,
    /// The wall's long axis across the ground, 0 or 1.
    pub axis: usize,
    pub material: String,
}

/// More pieces or grid cells than this is not one wall.
pub const MAX_PIECES: usize = 64;
const MAX_CELLS: usize = 20_000;
const EPS: f64 = 0.01;
/// The thickest wall, Source units.
const MAX_THICK: f64 = 64.0;

fn is_box(text: &str, lo: [f64; 3], hi: [f64; 3]) -> bool {
    let cs = crate::reshape::corners(text);
    cs.len() == 8 && cs.iter().all(|c| (0..3).all(|k| (c[k] - lo[k]).abs() < EPS || (c[k] - hi[k]).abs() < EPS))
}

/// The wall brush `id` belongs to, when it has openings.
pub fn wall_of(b: &Brushes, ed: &Editor, id: u64) -> Option<Wall> {
    let owner = b.info.get(&id)?.owner.clone();
    let ent = owner.entity()?;
    let ids: Vec<u64> = b.info.iter().filter(|(_, i)| i.owner.entity() == Some(ent)).map(|(id, _)| *id).collect();
    if ids.len() < 2 || ids.len() > MAX_PIECES {
        return None;
    }
    let mut boxes: Vec<Aabb> = Vec::new();
    for id in &ids {
        let i = b.info.get(id)?;
        if i.geo.disp || !is_box(ed.doc.solid(*id)?, i.geo.lo, i.geo.hi) {
            return None;
        }
        boxes.push((i.geo.lo, i.geo.hi));
    }
    let lo = [0, 1, 2].map(|k| boxes.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min));
    let hi = [0, 1, 2].map(|k| boxes.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max));
    // a wall is thin across, and its openings go right through it; a room's inside is not an opening
    let axis = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 };
    let across = 1 - axis;
    if hi[across] - lo[across] > MAX_THICK {
        return None;
    }
    let holes = holes(&boxes, lo, hi)?;
    if holes.is_empty() || holes.iter().any(|h| (h.0[across] - lo[across]).abs() > EPS || (h.1[across] - hi[across]).abs() > EPS) {
        return None;
    }
    let material = b.info.get(&ids[0])?.key.mats.iter().find(|m| !m.starts_with("TOOLS/")).cloned()?;
    Some(Wall { ids, owner, lo, hi, holes, axis, material })
}

/// The parts of `lo`..`hi` no box covers, as boxes; None when one of them is not a box.
fn holes(boxes: &[Aabb], lo: [f64; 3], hi: [f64; 3]) -> Option<Vec<Aabb>> {
    let cuts: Vec<Vec<f64>> = (0..3)
        .map(|k| {
            let mut v: Vec<f64> = boxes.iter().flat_map(|b| [b.0[k], b.1[k]]).chain([lo[k], hi[k]]).collect();
            v.sort_by(f64::total_cmp);
            v.dedup_by(|a, b| (*a - *b).abs() < EPS);
            v
        })
        .collect();
    let n = [cuts[0].len() - 1, cuts[1].len() - 1, cuts[2].len() - 1];
    if n.iter().product::<usize>() > MAX_CELLS {
        return None;
    }
    let at = |i: usize, j: usize, l: usize| (i * n[1] + j) * n[2] + l;
    let mut open = vec![false; n[0] * n[1] * n[2]];
    for i in 0..n[0] {
        for j in 0..n[1] {
            for l in 0..n[2] {
                let c = [(cuts[0][i] + cuts[0][i + 1]) / 2.0, (cuts[1][j] + cuts[1][j + 1]) / 2.0, (cuts[2][l] + cuts[2][l + 1]) / 2.0];
                open[at(i, j, l)] = !boxes.iter().any(|b| (0..3).all(|k| c[k] > b.0[k] && c[k] < b.1[k]));
            }
        }
    }
    let mut seen = vec![false; open.len()];
    let mut out = Vec::new();
    for start in 0..open.len() {
        if !open[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut cells = Vec::new();
        while let Some(c) = stack.pop() {
            let (i, j, l) = (c / (n[1] * n[2]), (c / n[2]) % n[1], c % n[2]);
            cells.push((i, j, l));
            let mut go = |i: usize, j: usize, l: usize| {
                let x = at(i, j, l);
                if open[x] && !seen[x] {
                    seen[x] = true;
                    stack.push(x);
                }
            };
            if i > 0 { go(i - 1, j, l) }
            if i + 1 < n[0] { go(i + 1, j, l) }
            if j > 0 { go(i, j - 1, l) }
            if j + 1 < n[1] { go(i, j + 1, l) }
            if l > 0 { go(i, j, l - 1) }
            if l + 1 < n[2] { go(i, j, l + 1) }
        }
        let a = [0, 1, 2].map(|k| cells.iter().map(|c| [c.0, c.1, c.2][k]).min().unwrap());
        let z = [0, 1, 2].map(|k| cells.iter().map(|c| [c.0, c.1, c.2][k]).max().unwrap());
        if cells.len() != (0..3).map(|k| z[k] - a[k] + 1).product::<usize>() {
            return None;
        }
        out.push(([cuts[0][a[0]], cuts[1][a[1]], cuts[2][a[2]]], [cuts[0][z[0] + 1], cuts[1][z[1] + 1], cuts[2][z[2] + 1]]));
    }
    // left to right, then bottom to top, so the card lists them in the order they stand
    out.sort_by(|p, q| p.0[0].total_cmp(&q.0[0]).then(p.0[1].total_cmp(&q.0[1])).then(p.0[2].total_cmp(&q.0[2])));
    Some(out)
}

/// The wall cut again from its whole box with `holes`: its pieces go, the new ones come under the same owner.
pub fn rebuild(ed: &mut Editor, w: &Wall, holes: &[Aabb]) -> Result<(Vec<SolidChange>, Vec<u64>), String> {
    for (k, h) in holes.iter().enumerate() {
        if (0..3).any(|a| h.0[a] < w.lo[a] - EPS || h.1[a] > w.hi[a] + EPS || h.1[a] - h.0[a] < 1.0) {
            return Err("Проём вышел бы за стену".into());
        }
        if holes.iter().enumerate().any(|(j, g)| j != k && (0..3).all(|a| h.0[a] < g.1[a] - EPS && g.0[a] < h.1[a] - EPS)) {
            return Err("Проём наехал бы на другой".into());
        }
    }
    let mut cur = vec![brushedit::box_solid(w.lo, w.hi, &w.material, || ed.doc.alloc_id())];
    for h in holes {
        let cutter = brushedit::box_solid(h.0, h.1, &w.material, || ed.doc.alloc_id());
        let mut next = Vec::new();
        for s in cur {
            match crate::reshape::subtract(&s, &cutter, || ed.doc.alloc_id()).map_err(|e| e.text().to_string())? {
                Some(pieces) => next.extend(pieces),
                None => next.push(s),
            }
        }
        cur = next;
    }
    let mut changes: Vec<SolidChange> = w.ids.iter().map(|id| (*id, None, w.owner.clone())).collect();
    let mut made = Vec::new();
    for s in cur {
        let nid = ed.doc.alloc_id();
        changes.push((nid, Some(crate::reshape::with_new_ids(&s, nid, || ed.doc.alloc_id())), w.owner.clone()));
        made.push(nid);
    }
    Ok((changes, made))
}

/// The ids of a wall's pieces as a set, for telling whether a selection is that wall.
pub fn ids_of(w: &Wall) -> BTreeSet<u64> {
    w.ids.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_found_between_four_pieces() {
        // a wall 0..256 × 0..16 × 0..128 with a window 96..160 × 48..96
        let boxes = vec![
            ([0.0, 0.0, 0.0], [96.0, 16.0, 128.0]),
            ([160.0, 0.0, 0.0], [256.0, 16.0, 128.0]),
            ([96.0, 0.0, 0.0], [160.0, 16.0, 48.0]),
            ([96.0, 0.0, 96.0], [160.0, 16.0, 128.0]),
        ];
        let h = holes(&boxes, [0.0, 0.0, 0.0], [256.0, 16.0, 128.0]).unwrap();
        assert_eq!(h, vec![([96.0, 0.0, 48.0], [160.0, 16.0, 96.0])]);
    }

    #[test]
    fn a_door_from_the_bottom_and_no_hole() {
        let boxes = vec![([0.0, 0.0, 0.0], [32.0, 16.0, 128.0]), ([96.0, 0.0, 0.0], [128.0, 16.0, 128.0]), ([32.0, 0.0, 96.0], [96.0, 16.0, 128.0])];
        assert_eq!(holes(&boxes, [0.0; 3], [128.0, 16.0, 128.0]).unwrap(), vec![([32.0, 0.0, 0.0], [96.0, 16.0, 96.0])]);
        let whole = vec![([0.0, 0.0, 0.0], [64.0, 16.0, 128.0]), ([64.0, 0.0, 0.0], [128.0, 16.0, 128.0])];
        assert!(holes(&whole, [0.0; 3], [128.0, 16.0, 128.0]).unwrap().is_empty());
    }
}
