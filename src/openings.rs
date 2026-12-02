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

/// A door or a window: closed at both ends of the wall along `axis` and under its top. What is open at an end
/// or at the top is the room beside something laid against the wall, not a hole in it.
fn is_opening(h: &Aabb, lo: [f64; 3], hi: [f64; 3], axis: usize) -> bool {
    h.0[axis] > lo[axis] + EPS && h.1[axis] < hi[axis] - EPS && h.1[2] < hi[2] - EPS
}

/// The boxes of `id`'s entity that make one wall with it: same thickness across on the same line, joined
/// face to face. A floor or another wall tied into the same entity is not part of it, and neither is a step
/// or a platform of the same thickness laid against it: a wall cut by «Вычесть» or moved openings is split
/// only on the planes of its openings, so a joint on any other plane is where two things meet.
fn pieces_of(b: &Brushes, ed: &Editor, id: u64) -> Option<Vec<(u64, Aabb)>> {
    let ent = b.info.get(&id)?.owner.entity()?;
    let boxed = |i: &u64| -> Option<Aabb> {
        let g = &b.info.get(i)?.geo;
        (!g.disp && is_box(ed.doc.solid(*i)?, g.lo, g.hi)).then_some((g.lo, g.hi))
    };
    let me = boxed(&id)?;
    let all: Vec<(u64, Aabb)> = b.info.iter().filter(|(_, i)| i.owner.entity() == Some(ent)).filter_map(|(i, _)| boxed(i).map(|x| (*i, x))).collect();
    let touch = |p: &Aabb, q: &Aabb| {
        let over: Vec<f64> = (0..3).map(|k| p.1[k].min(q.1[k]) - p.0[k].max(q.0[k])).collect();
        over.iter().all(|o| *o > -EPS) && over.iter().filter(|o| **o > EPS).count() >= 2
    };
    let mut best: Option<Vec<(u64, Aabb)>> = None;
    for across in [0usize, 1] {
        if me.1[across] - me.0[across] > MAX_THICK {
            continue;
        }
        let slab: Vec<&(u64, Aabb)> = all.iter().filter(|(_, x)| (x.0[across] - me.0[across]).abs() < EPS && (x.1[across] - me.1[across]).abs() < EPS).collect();
        let grow = |joins: &dyn Fn(&Aabb, &Aabb) -> bool| -> Option<Vec<(u64, Aabb)>> {
            let mut group: Vec<(u64, Aabb)> = vec![(id, me)];
            let mut grew = true;
            while grew {
                grew = false;
                for c in &slab {
                    if !group.iter().any(|g| g.0 == c.0) && group.iter().any(|g| touch(&g.1, &c.1) && joins(&g.1, &c.1)) {
                        group.push(**c);
                        grew = true;
                    }
                }
                if group.len() > MAX_PIECES {
                    return None;
                }
            }
            Some(group)
        };
        let mut group = grow(&|_, _| true)?;
        let boxes: Vec<Aabb> = group.iter().map(|g| g.1).collect();
        let lo = [0, 1, 2].map(|k| boxes.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min));
        let hi = [0, 1, 2].map(|k| boxes.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max));
        let k = 1 - across;
        let (hs, open): (Vec<Aabb>, Vec<Aabb>) = holes(&boxes, lo, hi).unwrap_or_default().into_iter().partition(|h| is_opening(h, lo, hi, k));
        if !hs.is_empty() {
            // the plane two boxes meet on, as (axis, coordinate)
            let joint = |p: &Aabb, q: &Aabb| {
                (0..3).find_map(|k| {
                    if (p.1[k] - q.0[k]).abs() < EPS {
                        Some((k, p.1[k]))
                    } else if (q.1[k] - p.0[k]).abs() < EPS {
                        Some((k, q.1[k]))
                    } else {
                        None
                    }
                })
            };
            let on = |set: &[Aabb], k: usize, c: f64| set.iter().any(|h| (h.0[k] - c).abs() < EPS || (h.1[k] - c).abs() < EPS);
            // a joint on the plane of an opening, and not on the plane of the room beside a longer platform
            let on_opening = |p: &Aabb, q: &Aabb| joint(p, q).is_some_and(|(k, c)| on(&hs, k, c) && !on(&open, k, c));
            group = grow(&on_opening)?;
        }
        let along = |g: &[(u64, Aabb)]| {
            let k = 1 - across;
            g.iter().map(|x| x.1 .1[k]).fold(f64::MIN, f64::max) - g.iter().map(|x| x.1 .0[k]).fold(f64::MAX, f64::min)
        };
        if best.as_ref().is_none_or(|b| (group.len(), along(&group)) > (b.len(), along(b))) {
            best = Some(group);
        }
    }
    best
}

/// The wall brush `id` belongs to, when it has openings.
pub fn wall_of(b: &Brushes, ed: &Editor, id: u64) -> Option<Wall> {
    let owner = b.info.get(&id)?.owner.clone();
    let pieces = pieces_of(b, ed, id)?;
    if pieces.len() < 2 {
        return None;
    }
    let ids: Vec<u64> = pieces.iter().map(|p| p.0).collect();
    let boxes: Vec<Aabb> = pieces.iter().map(|p| p.1).collect();
    let lo = [0, 1, 2].map(|k| boxes.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min));
    let hi = [0, 1, 2].map(|k| boxes.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max));
    // a wall is thin across, and its openings go right through it; a room's inside is not an opening
    let axis = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 };
    let across = 1 - axis;
    if hi[across] - lo[across] > MAX_THICK {
        return None;
    }
    let holes = holes(&boxes, lo, hi)?;
    if holes.is_empty() || holes.iter().any(|h| !is_opening(h, lo, hi, axis) || (h.0[across] - lo[across]).abs() > EPS || (h.1[across] - hi[across]).abs() > EPS) {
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
    // the pieces must read back as this wall with as many openings, or the card would lose it: an opening
    // pushed flush against another of a different height makes one hole that is not a box
    let boxes: Vec<Aabb> = cur
        .iter()
        .map(|s| {
            let cs = crate::reshape::corners(s);
            ([0, 1, 2].map(|k| cs.iter().map(|c| c[k]).fold(f64::MAX, f64::min)), [0, 1, 2].map(|k| cs.iter().map(|c| c[k]).fold(f64::MIN, f64::max)))
        })
        .collect();
    if self::holes(&boxes, w.lo, w.hi).is_none_or(|h| h.len() != holes.len()) {
        return Err("Проёмы сошлись бы вплотную и стали одной дырой неровной формы — оставьте между ними хоть немного стены".into());
    }
    let old: Vec<String> = w.ids.iter().filter_map(|id| ed.doc.solid(*id).map(str::to_string)).collect();
    if old.len() != w.ids.len() {
        return Err("Стена изменилась, выберите её ещё раз".into());
    }
    let mut changes: Vec<SolidChange> = w.ids.iter().map(|id| (*id, None, w.owner.clone())).collect();
    let mut made = Vec::new();
    for s in cur {
        // the wall's own finish (brick outside, plaster inside, tuned texture shifts) goes onto the new pieces
        let s = crate::reshape::dressed_like(&s, &old, w.lo, w.hi)?;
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
