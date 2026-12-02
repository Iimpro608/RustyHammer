//! «Расставить»: mirror, line up and space out the selected things or blocks, each in one step.
//! A thing is one piece; of blocks, each plain or detail block is one, and a mechanism (a door, a lift) or a
//! built part (a wall, a room) with all its blocks is one.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use serde_json::json;

use crate::actions::ActionResult;
use crate::brushedit::Rigid;
use crate::doc::{Doc, Ent, fmt_vec3};
use crate::editor::{Editor, Selection};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Across the middle of the selection, along axis 0 (X), 1 (Y) or 2 (Z: upside down in place).
    Mirror(usize),
    /// Edges or middles on one line along an axis: -1 the low edge, 0 the middle, 1 the high edge.
    Align(usize, i8),
    /// The first and last stay, the gaps between all become equal.
    Spread(usize),
}

impl Op {
    /// "mirror_x", "align_y_max", "spread_x", …
    pub fn parse(s: &str) -> Option<Op> {
        let ax = |a: &str| match a {
            "x" => Some(0),
            "y" => Some(1),
            "z" => Some(2),
            _ => None,
        };
        match s.split('_').collect::<Vec<_>>().as_slice() {
            ["mirror", a] => ax(a).map(Op::Mirror),
            ["align", a, w] => Some(Op::Align(
                ax(a)?,
                match *w {
                    "min" => -1,
                    "mid" => 0,
                    "max" => 1,
                    _ => return None,
                },
            )),
            ["spread", a] => ax(a).filter(|k| *k < 2).map(Op::Spread),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Op::Mirror(_) => "Зеркально",
            Op::Align(..) => "Выровнять",
            Op::Spread(_) => "Расставить поровну",
        }
    }
}

/// One piece: its box and what moves with it.
#[derive(Clone, Debug)]
pub struct Piece {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// How far each piece moves along `k` for a line-up or a spacing; whole units when `whole` (blocks stay
/// on whole coordinates). None when there is nothing to do: one piece, or fewer than three to space out.
pub fn shifts(op: Op, pieces: &[Piece], whole: bool) -> Option<Vec<f64>> {
    let r = |v: f64| if whole { v.round() } else { v };
    match op {
        Op::Mirror(_) => None,
        Op::Align(k, w) => {
            if pieces.len() < 2 {
                return None;
            }
            let at = |p: &Piece| match w {
                -1 => p.lo[k],
                1 => p.hi[k],
                _ => (p.lo[k] + p.hi[k]) / 2.0,
            };
            let target = match w {
                -1 => pieces.iter().map(|p| p.lo[k]).fold(f64::MAX, f64::min),
                1 => pieces.iter().map(|p| p.hi[k]).fold(f64::MIN, f64::max),
                // the middle of them all
                _ => (pieces.iter().map(|p| p.lo[k]).fold(f64::MAX, f64::min) + pieces.iter().map(|p| p.hi[k]).fold(f64::MIN, f64::max)) / 2.0,
            };
            Some(pieces.iter().map(|p| r(target - at(p))).collect())
        }
        Op::Spread(k) => {
            if pieces.len() < 3 {
                return None;
            }
            let mut order: Vec<usize> = (0..pieces.len()).collect();
            order.sort_by(|&a, &b| (pieces[a].lo[k] + pieces[a].hi[k]).total_cmp(&(pieces[b].lo[k] + pieces[b].hi[k])));
            let first = &pieces[order[0]];
            let last = &pieces[*order.last().unwrap()];
            let sizes: f64 = pieces.iter().map(|p| p.hi[k] - p.lo[k]).sum();
            let gap = (last.hi[k] - first.lo[k] - sizes) / (pieces.len() - 1) as f64;
            let mut out = vec![0.0; pieces.len()];
            let mut at = first.lo[k];
            for (n, &i) in order.iter().enumerate() {
                let p = &pieces[i];
                // the last one keeps its place exactly; rounding is spread over the others
                out[i] = if n + 1 == order.len() { 0.0 } else { r(at - p.lo[k]) };
                at += p.hi[k] - p.lo[k] + gap;
            }
            Some(out)
        }
    }
}

/// The mirror across the plane through `c` square to axis `k`.
pub fn mirror(k: usize, c: f64) -> Rigid {
    let mut r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    r[k][k] = -1.0;
    let mut t = [0.0; 3];
    t[k] = 2.0 * c;
    Rigid { r, t, lock: true }
}

/// The axis a mirror flips: a diagonal matrix with one −1.
pub fn mirror_axis(r: &crate::brushedit::M3) -> Option<usize> {
    let diag = (0..3).all(|i| (0..3).all(|j| i == j || r[i][j] == 0.0));
    let neg: Vec<usize> = (0..3).filter(|&i| r[i][i] == -1.0).collect();
    (diag && neg.len() == 1 && (0..3).all(|i| r[i][i].abs() == 1.0)).then(|| neg[0])
}

/// Pitch, yaw, roll seen in a mirror across axis `k` (0 X, 1 Y, 2 Z): the thing faces the mirrored way. A model
/// itself is not turned inside out: an unsymmetric one stands turned, not mirrored; across Z it hangs upside down.
pub fn mirror_angles(a: [f32; 3], k: usize) -> [f32; 3] {
    if k == 2 {
        return [-a[0], a[1], (a[2] + 180.0).rem_euclid(360.0)];
    }
    let yaw = if k == 0 { 180.0 - a[1] } else { -a[1] };
    let roll = if a[2] == 0.0 { 0.0 } else { -a[2] };
    [a[0], yaw.rem_euclid(360.0), roll]
}

/// A thing as the mirror `m` across axis `k` puts it: its place, its facing and a ladder's climb points.
pub fn mirror_ent(e: &mut Ent, m: &Rigid, k: usize) {
    let p = |v: [f32; 3]| {
        let q = m.point([v[0] as f64, v[1] as f64, v[2] as f64]);
        [q[0] as f32, q[1] as f32, q[2] as f32]
    };
    for key in ["origin", "point0", "point1"] {
        if let Some(v) = e.vec3(key) {
            e.set(key, fmt_vec3(p(v)));
        }
    }
    if let Some(a) = e.vec3("angles") {
        e.set("angles", fmt_vec3(mirror_angles(a, k)));
    }
}

fn shifted(e: &mut Ent, k: usize, d: f64) {
    for key in ["origin", "point0", "point1"] {
        if let Some(mut v) = e.vec3(key) {
            v[k] += d as f32;
            e.set(key, fmt_vec3(v));
        }
    }
}

fn source_box(world: &World, id: u64, e: &Ent) -> Option<Piece> {
    if let Some(p) = world.resource::<crate::editor::Ents>().pick.get(&id) {
        let a = crate::scene::to_source(p.lo);
        let b = crate::scene::to_source(p.hi);
        let lo = [0, 1, 2].map(|k| a[k].min(b[k]) as f64);
        let hi = [0, 1, 2].map(|k| a[k].max(b[k]) as f64);
        if lo.iter().zip(&hi).all(|(l, h)| l <= h) {
            return Some(Piece { lo, hi });
        }
    }
    let o = e.vec3("origin")?;
    let o = o.map(|c| c as f64);
    Some(Piece { lo: o, hi: o })
}

fn bounds(pieces: &[Piece]) -> ([f64; 3], [f64; 3]) {
    let lo = [0, 1, 2].map(|k| pieces.iter().map(|p| p.lo[k]).fold(f64::MAX, f64::min));
    let hi = [0, 1, 2].map(|k| pieces.iter().map(|p| p.hi[k]).fold(f64::MIN, f64::max));
    (lo, hi)
}

/// The step-off points of the ladders among `ids` that are not themselves among them.
fn ladder_extras(doc: &Doc, ids: &[u64]) -> Vec<u64> {
    let have: HashSet<u64> = ids.iter().copied().collect();
    ids.iter().filter(|id| doc.get(**id).is_some_and(|e| e.class().eq_ignore_ascii_case(crate::ladder::CLASS))).flat_map(|id| crate::ladder::dismounts(doc, *id)).filter(|d| !have.contains(d)).collect()
}

fn things(world: &mut World, op: Op, ids: Vec<u64>) -> ActionResult {
    let ents: Vec<(u64, Ent)> = {
        let ed = world.resource::<Editor>();
        ids.iter().filter(|id| ed.doc.is_point(**id)).filter_map(|id| ed.doc.get(*id).cloned().map(|e| (*id, e))).collect()
    };
    let pieces: Vec<Piece> = ents.iter().filter_map(|(id, e)| source_box(world, *id, e)).collect();
    if pieces.len() != ents.len() || ents.is_empty() {
        return Err("у выбранного нет места на карте".into());
    }
    let mut states: Vec<(u64, Option<Ent>)> = Vec::new();
    match op {
        Op::Mirror(k) => {
            let (lo, hi) = bounds(&pieces);
            let m = mirror(k, (lo[k] + hi[k]) / 2.0);
            let ids: Vec<u64> = ents.iter().map(|e| e.0).collect();
            let extra = ladder_extras(&world.resource::<Editor>().doc, &ids);
            for (id, mut e) in ents {
                mirror_ent(&mut e, &m, k);
                states.push((id, Some(e)));
            }
            let ed = world.resource::<Editor>();
            for d in extra {
                if let Some(mut e) = ed.doc.get(d).cloned() {
                    mirror_ent(&mut e, &m, k);
                    states.push((d, Some(e)));
                }
            }
        }
        _ => {
            let k = match op {
                Op::Align(k, _) | Op::Spread(k) => k,
                Op::Mirror(k) => k,
            };
            let Some(d) = shifts(op, &pieces, false) else { return Err(too_few(op)) };
            for ((id, mut e), d) in ents.into_iter().zip(d) {
                if d.abs() > 1e-6 {
                    shifted(&mut e, k, d);
                    states.push((id, Some(e)));
                }
            }
        }
    }
    if states.is_empty() {
        return Ok(json!({"changed": [], "note": "уже стоят так"}));
    }
    crate::actions::edited(world, op.label(), states)
}

fn too_few(op: Op) -> String {
    match op {
        Op::Spread(_) => "Расставить поровну можно три и больше".into(),
        _ => "Выровнять можно два и больше".into(),
    }
}

/// The selected blocks as pieces: a mechanism's blocks together, every other block alone.
fn block_pieces(world: &World) -> Vec<(Piece, Vec<u64>)> {
    let ed = world.resource::<Editor>();
    let b = world.resource::<crate::brushes::Brushes>();
    let sel = world.resource::<crate::brushes::BrushSel>();
    // a wall or room taken whole goes with its plinth, and a room's parts go as one
    let along = crate::build::follow::plinths_along(world, &sel.ids.iter().copied().collect());
    let lead: HashMap<u64, u64> = along.iter().flat_map(|(w, ps)| ps.iter().map(move |p| (*p, *w))).collect();
    let extra: Vec<u64> = along.iter().flat_map(|x| x.1.iter().copied()).filter(|id| !sel.ids.contains(id)).collect();
    let room_of: HashMap<u64, &str> = world.get_resource::<crate::build::BuiltCache>().map(|c| c.parts.iter().filter_map(|f| f.built.group.as_deref().map(|g| (f.ent, g))).collect()).unwrap_or_default();
    let mut rooms: Vec<&str> = Vec::new();
    let mut groups: BTreeMap<(u64, u64), Vec<u64>> = BTreeMap::new();
    for s in sel.ids.iter().chain(&extra) {
        let k = lead.get(s).copied().unwrap_or(*s);
        let own = ed.doc.solid_owner(k).and_then(|o| o.entity());
        // a built part follows its recipe as a whole, like a mechanism
        let whole = own.filter(|e| ed.doc.head(*e).is_some_and(|h| !h.class().eq_ignore_ascii_case("func_detail") || h.get(crate::build::parts::KEY).is_some()));
        let key = match whole.map(|e| (e, room_of.get(&e))) {
            Some((_, Some(g))) => {
                let i = rooms.iter().position(|x| x == g).unwrap_or_else(|| {
                    rooms.push(g);
                    rooms.len() - 1
                });
                (2, i as u64)
            }
            Some((e, None)) => (0, e),
            None => (1, *s),
        };
        groups.entry(key).or_default().push(*s);
    }
    groups
        .into_values()
        .filter_map(|ids| {
            let boxes: Vec<Piece> = ids.iter().filter_map(|s| b.info.get(s)).map(|i| Piece { lo: i.geo.lo, hi: i.geo.hi }).collect();
            (!boxes.is_empty()).then(|| (Piece { lo: bounds(&boxes).0, hi: bounds(&boxes).1 }, ids))
        })
        .collect()
}

fn blocks(world: &mut World, op: Op) -> ActionResult {
    let pieces = block_pieces(world);
    if pieces.is_empty() {
        return Err("ничего не выбрано".into());
    }
    if let Op::Mirror(k) = op {
        let (lo, hi) = bounds(&pieces.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
        // the middle on the grid's half step, so whole coordinates stay whole
        let c = ((lo[k] + hi[k]) / 2.0 * 2.0).round() / 2.0;
        return crate::brushes::commit_moves(world, op.label(), vec![(world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect(), mirror(k, c))], true);
    }
    let k = match op {
        Op::Align(k, _) | Op::Spread(k) | Op::Mirror(k) => k,
    };
    let boxes: Vec<Piece> = pieces.iter().map(|p| p.0.clone()).collect();
    let Some(d) = shifts(op, &boxes, true) else { return Err(too_few(op)) };
    let moves: Vec<(Vec<u64>, Rigid)> = pieces
        .into_iter()
        .zip(d)
        .filter(|(_, d)| d.abs() > 1e-6)
        .map(|((_, ids), d)| {
            let mut t = [0.0; 3];
            t[k] = d;
            (ids, Rigid::translate(t))
        })
        .collect();
    if moves.is_empty() {
        return Ok(json!({"brushes": 0, "note": "уже стоят так"}));
    }
    crate::brushes::commit_moves(world, op.label(), moves, false)
}

/// Runs `op` on the selected blocks, or else on the selected things.
pub fn run(world: &mut World, op: &str) -> ActionResult {
    let op = Op::parse(op).ok_or_else(|| format!("op is mirror_x|y, align_x|y|z_min|mid|max or spread_x|y, not {op}"))?;
    if !world.resource::<crate::brushes::BrushSel>().ids.is_empty() {
        return blocks(world, op);
    }
    let ids: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    if ids.is_empty() {
        return Err("ничего не выбрано".into());
    }
    things(world, op, ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(lo: f64, hi: f64) -> Piece {
        Piece { lo: [lo, 0.0, 0.0], hi: [hi, 10.0, 10.0] }
    }

    #[test]
    fn ops_by_name() {
        assert_eq!(Op::parse("mirror_y"), Some(Op::Mirror(1)));
        assert_eq!(Op::parse("align_z_min"), Some(Op::Align(2, -1)));
        assert_eq!(Op::parse("spread_x"), Some(Op::Spread(0)));
        assert_eq!(Op::parse("mirror_z"), Some(Op::Mirror(2)));
        assert_eq!(Op::parse("align_x"), None);
    }

    #[test]
    fn lined_up_and_spaced_out() {
        let ps = [p(0.0, 10.0), p(30.0, 50.0), p(100.0, 104.0)];
        assert_eq!(shifts(Op::Align(0, -1), &ps, true).unwrap(), vec![0.0, -30.0, -100.0]);
        assert_eq!(shifts(Op::Align(0, 1), &ps, true).unwrap(), vec![94.0, 54.0, 0.0]);
        // middle of all is 52
        assert_eq!(shifts(Op::Align(0, 0), &ps, true).unwrap(), vec![47.0, 12.0, -50.0]);
        // 104 long, 34 of pieces: two gaps of 35
        let d = shifts(Op::Spread(0), &[p(100.0, 104.0), p(0.0, 10.0), p(20.0, 40.0)], true).unwrap();
        assert_eq!(d, vec![0.0, 0.0, 25.0]);
        assert!(shifts(Op::Spread(0), &ps[..2], true).is_none());
        assert!(shifts(Op::Align(0, 0), &ps[..1], true).is_none());
    }

    /// A mechanism mirrored with its blocks moves as the mirror image of how it moved.
    #[test]
    fn a_mirrored_mechanism_works_mirrored() {
        use crate::doc::Head;
        use crate::mech::{Motion, carry_keys, motion, turn};
        let (lo, hi) = ([0.0, 0.0, 0.0], [64.0, 8.0, 96.0]);
        let p = [60.0, 4.0, 50.0];
        for (class, kv) in [
            ("func_door_rotating", vec![("origin", "0 4 0"), ("spawnflags", "0"), ("distance", "90")]),
            ("func_door_rotating", vec![("origin", "0 4 96"), ("spawnflags", "64"), ("distance", "70")]),
            ("func_door_rotating", vec![("origin", "64 4 0"), ("spawnflags", "130"), ("distance", "45")]),
            ("func_door", vec![("movedir", "0 0 0"), ("lip", "8")]),
            ("func_door", vec![("movedir", "0 90 0"), ("lip", "8")]),
        ] {
            let h = Head { kv: std::iter::once(("classname".to_string(), class.to_string())).chain(kv.iter().map(|(k, v)| (k.to_string(), v.to_string()))).collect(), conn: String::new() };
            let moved = |h: &Head, lo: [f64; 3], hi: [f64; 3], p: [f64; 3]| match motion(h, lo, hi) {
                Some(Motion::Turn(o, axis, deg)) => turn(p, o, axis, deg),
                Some(Motion::Slide(v)) => [p[0] + v[0], p[1] + v[1], p[2] + v[2]],
                None => panic!("{h:?}"),
            };
            let before = moved(&h, lo, hi, p);
            for k in 0..2 {
                let m = mirror(k, 100.0);
                let mut g = h.clone();
                carry_keys(&mut g, &m);
                let (a, b) = (m.point(lo), m.point(hi));
                let (mlo, mhi) = ([0, 1, 2].map(|i| a[i].min(b[i])), [0, 1, 2].map(|i| a[i].max(b[i])));
                let after = moved(&g, mlo, mhi, m.point(p));
                let want = m.point(before);
                assert!((0..3).all(|i| (after[i] - want[i]).abs() < 1e-6), "{class} {kv:?} axis {k}: {after:?} want {want:?} keys {:?}", g.kv);
            }
        }
    }

    #[test]
    fn a_mirror_turns_things_to_face_the_mirrored_way() {
        let m = mirror(0, 100.0);
        assert_eq!(mirror_axis(&m.r), Some(0));
        assert_eq!(m.point([90.0, 5.0, 1.0]), [110.0, 5.0, 1.0]);
        // facing +X (yaw 0) becomes facing −X; facing +Y stays
        assert_eq!(mirror_angles([0.0, 0.0, 0.0], 0), [0.0, 180.0, 0.0]);
        assert_eq!(mirror_angles([0.0, 90.0, 0.0], 0), [0.0, 90.0, 0.0]);
        assert_eq!(mirror_angles([10.0, 90.0, 5.0], 1), [10.0, 270.0, -5.0]);
        let mut e = Ent { kv: vec![("classname".into(), "func_useableladder".into()), ("origin".into(), "90 0 0".into()), ("point0".into(), "96 0 0".into()), ("point1".into(), "96 0 128".into())], subs: String::new() };
        mirror_ent(&mut e, &m, 0);
        assert_eq!((e.get("origin"), e.get("point0"), e.get("point1")), (Some("110 0 0"), Some("104 0 0"), Some("104 0 128")));
        assert_eq!(mirror_axis(&Rigid::translate([1.0, 0.0, 0.0]).r), None);
    }
}
