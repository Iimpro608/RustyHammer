//! «Расставить»: mirror, line up and space out the selected things or blocks, each in one step.
//! Everything goes along the selection's frame, the axes the move arrows show: the world's X and Y, or, when the
//! whole selection stands turned the same way about the vertical, its own. Up is always the world's up.
//! A piece is what moves as one: a thing; a plain or detail block; a mechanism (a door, a lift), a built part (a
//! wall, a room) or a group made with «Сгруппировать», each with all its blocks. A piece is measured by its real
//! shape along the frame's axes: the corners of a block, the turned box of a model, the point of a thing without
//! one. Its middle is the middle of that, its tail and tip the two ends.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;

use bevy::prelude::*;
use serde_json::json;

use crate::actions::ActionResult;
use crate::brushedit::{M3, Rigid, V3};
use crate::doc::{Doc, Ent, fmt_vec3};
use crate::editor::{Editor, Selection};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Across the middle of the selection, square to axis 0 (X), 1 (Y) or 2 (Z: upside down in place).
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

    pub fn axis(self) -> usize {
        match self {
            Op::Mirror(k) | Op::Align(k, _) | Op::Spread(k) => k,
        }
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The axes of a selection: the world's X and Y turned by `yaw` degrees about the vertical, and the vertical.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub yaw: f64,
}

impl Frame {
    pub const WORLD: Frame = Frame { yaw: 0.0 };

    pub fn turned(self) -> bool {
        self.yaw != 0.0
    }

    /// Axis `k` as a unit vector, Source.
    pub fn axis(self, k: usize) -> V3 {
        if k == 2 {
            return [0.0, 0.0, 1.0];
        }
        if !self.turned() {
            let mut a = [0.0; 3];
            a[k] = 1.0;
            return a;
        }
        let (s, c) = self.yaw.to_radians().sin_cos();
        if k == 0 { [c, s, 0.0] } else { [-s, c, 0.0] }
    }

    /// A point as its three coordinates along the axes.
    pub fn coords(self, p: V3) -> V3 {
        [0, 1, 2].map(|k| dot(self.axis(k), p))
    }

    /// The point with coordinates `c` along the axes.
    pub fn point(self, c: V3) -> V3 {
        let (a, b, z) = (self.axis(0), self.axis(1), self.axis(2));
        [0, 1, 2].map(|i| a[i] * c[0] + b[i] * c[1] + z[i] * c[2])
    }

    /// A move of `d` along axis `k`.
    pub fn step(self, k: usize, d: f64) -> V3 {
        self.axis(k).map(|c| c * d)
    }

    /// Axis `k` runs along the world's own: blocks moved along it keep whole units.
    pub fn square(self, k: usize) -> bool {
        !self.turned() || k == 2
    }
}

/// A turn folded into −45..45°: a quarter turn leaves a set of axes where it was.
fn quarter(deg: f64) -> f64 {
    (deg + 45.0).rem_euclid(90.0) - 45.0
}

/// The turn about the vertical all of `yaws` share, folded into −45..45°; 0 (the world's axes) when they differ,
/// when there are none, or when it is that near the world's.
pub fn common_yaw(yaws: impl IntoIterator<Item = f64>) -> f64 {
    let mut first: Option<f64> = None;
    for y in yaws {
        let q = quarter(y);
        match first {
            None => first = Some(q),
            Some(f) if quarter(q - f).abs() > 0.2 => return 0.0,
            _ => {}
        }
    }
    let y = first.unwrap_or(0.0);
    if y.abs() < 0.05 { 0.0 } else { (y * 1000.0).round() / 1000.0 + 0.0 }
}

/// Selections bigger than this keep the world's axes: finding the turn of every block would cost a pause.
const FRAME_MAX: usize = 512;

type FrameKey = (u64, u64, usize, u64, u64);
static BLOCK_FRAME: Mutex<Option<(FrameKey, f64)>> = Mutex::new(None);

fn blocks_yaw(ed: &Editor, ids: &BTreeSet<u64>) -> f64 {
    if ids.len() > FRAME_MAX {
        return 0.0;
    }
    let key = (ed.doc.epoch, ed.revision, ids.len(), ids.first().copied().unwrap_or(0), ids.last().copied().unwrap_or(0));
    if let Some((k, y)) = *BLOCK_FRAME.lock().unwrap() {
        if k == key {
            return y;
        }
    }
    let y = common_yaw(ids.iter().filter_map(|id| ed.doc.solid(*id)).filter(|t| !crate::brushedit::has_disp(t)).filter_map(crate::reshape::own_frame).map(|f| f.0));
    *BLOCK_FRAME.lock().unwrap() = Some((key, y));
    y
}

/// The frame of what is selected: of the blocks when there are any, else of the things with a model (a thing
/// without one has no shape to stand turned).
pub fn frame(world: &World) -> Frame {
    let Some(ed) = world.get_resource::<Editor>() else { return Frame::WORLD };
    if let Some(s) = world.get_resource::<crate::brushes::BrushSel>().filter(|s| !s.ids.is_empty()) {
        return Frame { yaw: blocks_yaw(ed, &s.ids) };
    }
    let (Some(sel), Some(ents)) = (world.get_resource::<Selection>(), world.get_resource::<crate::editor::Ents>()) else { return Frame::WORLD };
    if sel.ids.len() > FRAME_MAX {
        return Frame::WORLD;
    }
    let yaws = sel.ids.iter().filter(|id| ents.pick.get(id).is_some_and(|p| p.model.is_some())).filter_map(|id| ed.doc.get(*id)).map(|e| e.vec3("angles").map_or(0.0, |a| a[1] as f64));
    Frame { yaw: common_yaw(yaws) }
}

/// One piece measured along the frame: the low and high end of it on each axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// How far points reach along the frame's axes.
pub fn extent(f: Frame, pts: impl IntoIterator<Item = V3>) -> Option<Piece> {
    let mut p = Piece { lo: [f64::MAX; 3], hi: [f64::MIN; 3] };
    for v in pts {
        let c = f.coords(v);
        for k in 0..3 {
            p.lo[k] = p.lo[k].min(c[k]);
            p.hi[k] = p.hi[k].max(c[k]);
        }
    }
    (p.lo[0] <= p.hi[0]).then_some(p)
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
            let target = align_target(pieces, k, w);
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

/// Where a line-up brings the pieces on axis `k`: the lowest tail, the highest tip, or the middle of them all.
fn align_target(pieces: &[Piece], k: usize, w: i8) -> f64 {
    let lo = pieces.iter().map(|p| p.lo[k]).fold(f64::MAX, f64::min);
    let hi = pieces.iter().map(|p| p.hi[k]).fold(f64::MIN, f64::max);
    match w {
        -1 => lo,
        1 => hi,
        _ => (lo + hi) / 2.0,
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

/// The mirror across the plane of the points `p` with p·n = c, `n` a unit vector: p' = p − 2(p·n − c)n.
pub fn mirror_across(n: V3, c: f64) -> Rigid {
    if let Some(k) = (0..3).find(|&k| (n[k].abs() - 1.0).abs() < 1e-12) {
        return mirror(k, c * n[k].signum());
    }
    let r = [0, 1, 2].map(|i| [0, 1, 2].map(|j| if i == j { 1.0 } else { 0.0 } - 2.0 * n[i] * n[j]));
    Rigid { r, t: n.map(|x| 2.0 * c * x), lock: true }
}

/// The plane a mirror flips across, as its unit normal: for a matrix I − 2nnᵀ; none for anything else (a turn,
/// a turn with a mirror).
pub fn mirror_normal(r: &M3) -> Option<V3> {
    let sym = (0..3).all(|i| (0..3).all(|j| (r[i][j] - r[j][i]).abs() < 1e-9));
    let trace = r[0][0] + r[1][1] + r[2][2];
    if !sym || (trace - 1.0).abs() > 1e-6 || !(Rigid { r: *r, t: [0.0; 3], lock: false }).mirrors() {
        return None;
    }
    // (I − r)/2 = nnᵀ: the column with the biggest diagonal gives n up to its sign
    let m = |i: usize, j: usize| (if i == j { 1.0 } else { 0.0 } - r[i][j]) / 2.0;
    let i = (0..3).max_by(|&a, &b| m(a, a).total_cmp(&m(b, b)))?;
    let ni = m(i, i).sqrt();
    if ni < 1e-6 {
        return None;
    }
    let n = [0, 1, 2].map(|j| if j == i { ni } else { m(i, j) / ni });
    let len = dot(n, n).sqrt();
    Some(n.map(|x| x / len))
}

/// Pitch, yaw, roll seen in a mirror across the plane square to `n`: the thing faces the mirrored way. A model
/// itself is not turned inside out: an unsymmetric one stands turned, not mirrored; across a level plane it hangs
/// upside down.
pub fn mirror_angles(a: [f32; 3], n: V3) -> [f32; 3] {
    if n[2].abs() > 0.5 {
        return [-a[0], a[1], (a[2] + 180.0).rem_euclid(360.0)];
    }
    // facing d becomes d − 2(d·n)n: its heading goes from yaw to 2·(heading of n) + 180° − yaw
    let th = n[1].atan2(n[0]).to_degrees();
    let yaw = (2.0 * th + 180.0 - a[1] as f64).rem_euclid(360.0);
    let yaw = ((yaw * 1000.0).round() / 1000.0).rem_euclid(360.0);
    let roll = if a[2] == 0.0 { 0.0 } else { -a[2] };
    [a[0], yaw as f32, roll]
}

/// A thing as the mirror `m` across the plane square to `n` puts it: its place, its facing and a ladder's climb
/// points.
pub fn mirror_ent(e: &mut Ent, m: &Rigid, n: V3) {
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
        e.set("angles", fmt_vec3(mirror_angles(a, n)));
    }
}

fn shifted(e: &mut Ent, d: V3) {
    for key in ["origin", "point0", "point1"] {
        if let Some(mut v) = e.vec3(key) {
            for k in 0..3 {
                v[k] += d[k] as f32;
            }
            e.set(key, fmt_vec3(v));
        }
    }
}

/// Where a thing is: the eight corners of its model's turned box, or its point.
fn thing_points(world: &World, id: u64, e: &Ent) -> Option<Vec<V3>> {
    if let Some(p) = world.resource::<crate::editor::Ents>().pick.get(&id).filter(|p| p.model.is_some()) {
        let (a, b) = (p.local_min, p.local_max);
        return Some(
            (0..8)
                .map(|i| {
                    let l = Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z });
                    crate::scene::to_source(p.world_from_local.transform_point3(l)).map(|c| c as f64)
                })
                .collect(),
        );
    }
    e.vec3("origin").map(|o| vec![o.map(|c| c as f64)])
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

/// The selected things by piece: a group made with «Сгруппировать» together, every other thing alone.
fn thing_pieces(world: &World, f: Frame, ids: &[u64]) -> Result<Vec<(Piece, Vec<(u64, Ent)>)>, String> {
    let ed = world.resource::<Editor>();
    let groups = world.get_resource::<crate::tools::Groups>();
    let mut by: BTreeMap<(u8, u64), Vec<u64>> = BTreeMap::new();
    for id in ids.iter().filter(|id| ed.doc.is_point(**id)) {
        let key = groups.and_then(|g| g.of.get(id)).map_or((1, *id), |g| (0, *g as u64));
        by.entry(key).or_default().push(*id);
    }
    if by.is_empty() {
        return Err("ничего не выбрано".into());
    }
    let mut out = Vec::new();
    for ids in by.into_values() {
        let ents: Vec<(u64, Ent)> = ids.iter().filter_map(|id| ed.doc.get(*id).cloned().map(|e| (*id, e))).collect();
        let pts: Option<Vec<V3>> = ents.iter().map(|(id, e)| thing_points(world, *id, e)).collect::<Option<Vec<_>>>().map(|v| v.concat());
        let Some(p) = pts.and_then(|p| extent(f, p)) else { return Err("у выбранного нет места на карте".into()) };
        out.push((p, ents));
    }
    Ok(out)
}

fn things(world: &mut World, op: Op, ids: Vec<u64>) -> ActionResult {
    let f = frame(world);
    let pieces = thing_pieces(world, f, &ids)?;
    let mut states: Vec<(u64, Option<Ent>)> = Vec::new();
    let k = op.axis();
    match op {
        Op::Mirror(_) => {
            let (lo, hi) = bounds(&pieces.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
            let n = f.axis(k);
            let m = mirror_across(n, (lo[k] + hi[k]) / 2.0);
            let ids: Vec<u64> = pieces.iter().flat_map(|p| p.1.iter().map(|e| e.0)).collect();
            let extra = ladder_extras(&world.resource::<Editor>().doc, &ids);
            for (id, mut e) in pieces.into_iter().flat_map(|p| p.1) {
                mirror_ent(&mut e, &m, n);
                states.push((id, Some(e)));
            }
            let ed = world.resource::<Editor>();
            for d in extra {
                if let Some(mut e) = ed.doc.get(d).cloned() {
                    mirror_ent(&mut e, &m, n);
                    states.push((d, Some(e)));
                }
            }
        }
        _ => {
            let boxes: Vec<Piece> = pieces.iter().map(|p| p.0.clone()).collect();
            let Some(d) = shifts(op, &boxes, false) else { return Err(too_few(op)) };
            for ((_, ents), d) in pieces.into_iter().zip(d) {
                if d.abs() > 1e-6 {
                    for (id, mut e) in ents {
                        shifted(&mut e, f.step(k, d));
                        states.push((id, Some(e)));
                    }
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

/// The selected blocks as pieces: a mechanism's, a built part's or a group's blocks together, every other block
/// alone.
fn block_pieces(world: &World) -> Vec<Vec<u64>> {
    let ed = world.resource::<Editor>();
    let sel = world.resource::<crate::brushes::BrushSel>();
    let user = world.get_resource::<crate::tools::Groups>();
    // a wall or room taken whole goes with its plinth, and a room's parts go as one
    let along = crate::build::follow::plinths_along(world, &sel.ids.iter().copied().collect());
    let lead: HashMap<u64, u64> = along.iter().flat_map(|(w, ps)| ps.iter().map(move |p| (*p, *w))).collect();
    let extra: Vec<u64> = along.iter().flat_map(|x| x.1.iter().copied()).filter(|id| !sel.ids.contains(id)).collect();
    let room_of: HashMap<u64, &str> = world.get_resource::<crate::build::BuiltCache>().map(|c| c.parts.iter().filter_map(|f| f.built.group.as_deref().map(|g| (f.ent, g))).collect()).unwrap_or_default();
    let mut rooms: Vec<&str> = Vec::new();
    let mut groups: BTreeMap<(u8, u64), Vec<u64>> = BTreeMap::new();
    for s in sel.ids.iter().chain(&extra) {
        let k = lead.get(s).copied().unwrap_or(*s);
        let own = ed.doc.solid_owner(k).and_then(|o| o.entity());
        // a built part follows its recipe as a whole, like a mechanism
        let whole = own.filter(|e| ed.doc.head(*e).is_some_and(|h| !h.class().eq_ignore_ascii_case("func_detail") || h.get(crate::build::parts::KEY).is_some()));
        let key = if let Some(g) = user.and_then(|g| g.of.get(&k).or_else(|| own.and_then(|e| g.of.get(&e)))) {
            (3, *g as u64)
        } else {
            match whole.map(|e| (e, room_of.get(&e))) {
                Some((_, Some(g))) => {
                    let i = rooms.iter().position(|x| x == g).unwrap_or_else(|| {
                        rooms.push(g);
                        rooms.len() - 1
                    });
                    (2, i as u64)
                }
                Some((e, None)) => (0, e),
                None => (1, *s),
            }
        };
        groups.entry(key).or_default().push(*s);
    }
    groups.into_values().collect()
}

/// A piece of blocks measured along `f`: by their boxes when the frame is the world's, else by their corners.
fn block_extent(world: &World, f: Frame, ids: &[u64]) -> Option<Piece> {
    let b = world.resource::<crate::brushes::Brushes>();
    if !f.turned() {
        let boxes: Vec<Piece> = ids.iter().filter_map(|s| b.info.get(s)).map(|i| Piece { lo: i.geo.lo, hi: i.geo.hi }).collect();
        return (!boxes.is_empty()).then(|| {
            let (lo, hi) = bounds(&boxes);
            Piece { lo, hi }
        });
    }
    let ed = world.resource::<Editor>();
    extent(f, ids.iter().filter_map(|s| ed.doc.solid(*s)).flat_map(crate::reshape::corners))
}

fn measured_blocks(world: &World, f: Frame) -> Vec<(Piece, Vec<u64>)> {
    block_pieces(world).into_iter().filter_map(|ids| block_extent(world, f, &ids).map(|p| (p, ids))).collect()
}

/// The mirror of the selected blocks, square to axis `k` of `f` through the middle of `all`. Along a world axis
/// the middle is on the grid's half step, so whole coordinates stay whole.
fn block_mirror(f: Frame, k: usize, all: &Piece) -> Rigid {
    let c = (all.lo[k] + all.hi[k]) / 2.0;
    if f.square(k) { mirror(k, (c * 2.0).round() / 2.0) } else { mirror_across(f.axis(k), c) }
}

fn blocks(world: &mut World, op: Op) -> ActionResult {
    let f = frame(world);
    let pieces = measured_blocks(world, f);
    if pieces.is_empty() {
        return Err("ничего не выбрано".into());
    }
    let k = op.axis();
    if let Op::Mirror(_) = op {
        let (lo, hi) = bounds(&pieces.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
        let m = block_mirror(f, k, &Piece { lo, hi });
        return crate::brushes::commit_moves(world, op.label(), vec![(world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect(), m)], true);
    }
    let boxes: Vec<Piece> = pieces.iter().map(|p| p.0.clone()).collect();
    let Some(d) = shifts(op, &boxes, f.square(k)) else { return Err(too_few(op)) };
    let moves: Vec<(Vec<u64>, Rigid)> = pieces.into_iter().zip(d).filter(|(_, d)| d.abs() > 1e-6).map(|((_, ids), d)| (ids, Rigid::translate(f.step(k, d)))).collect();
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

/// Lines that show where `op` brings the selection, Source: the line the pieces line up on, the mirror's plane,
/// the axis they are spaced out along. Drawn just above the selection's bottom.
pub fn guide_lines(f: Frame, op: Op, pieces: &[Piece]) -> Vec<(V3, V3)> {
    if pieces.is_empty() {
        return Vec::new();
    }
    let (lo, hi) = bounds(pieces);
    let k = op.axis();
    let pad = |a: usize| ((hi[a] - lo[a]) * 0.15).max(16.0);
    let p = |a: f64, b: f64, z: f64| f.point([a, b, z]);
    let z = lo[2] + 1.0;
    let mut out = Vec::new();
    // a rectangle across axis `k` at `at`, spanning the other two
    let across = |at: f64, out: &mut Vec<(V3, V3)>| {
        let (o, z0, z1) = (1 - k.min(1), lo[2], hi[2]);
        let (a0, a1) = (lo[o] - pad(o), hi[o] + pad(o));
        let c = |a: f64, zz: f64| if k == 0 { p(at, a, zz) } else { p(a, at, zz) };
        out.extend([(c(a0, z0), c(a1, z0)), (c(a1, z0), c(a1, z1)), (c(a1, z1), c(a0, z1)), (c(a0, z1), c(a0, z0))]);
    };
    match op {
        Op::Mirror(2) | Op::Align(2, _) => {
            let at = if let Op::Align(..) = op { lo[2] } else { (lo[2] + hi[2]) / 2.0 };
            let (a0, a1, b0, b1) = (lo[0] - pad(0), hi[0] + pad(0), lo[1] - pad(1), hi[1] + pad(1));
            out.extend([(p(a0, b0, at), p(a1, b0, at)), (p(a1, b0, at), p(a1, b1, at)), (p(a1, b1, at), p(a0, b1, at)), (p(a0, b1, at), p(a0, b0, at))]);
        }
        Op::Mirror(_) => across((lo[k] + hi[k]) / 2.0, &mut out),
        Op::Align(_, w) => across(align_target(pieces, k, w), &mut out),
        Op::Spread(_) => {
            let o = 1 - k;
            let m = (lo[o] + hi[o]) / 2.0;
            let c = |a: f64, b: f64| if k == 0 { p(a, b, z) } else { p(b, a, z) };
            out.push((c(lo[k], m), c(hi[k], m)));
            // a short tick where each piece will start
            let mut order: Vec<&Piece> = pieces.iter().collect();
            order.sort_by(|a, b| (a.lo[k] + a.hi[k]).total_cmp(&(b.lo[k] + b.hi[k])));
            let sizes: f64 = pieces.iter().map(|q| q.hi[k] - q.lo[k]).sum();
            let gap = if pieces.len() > 1 { (hi[k] - lo[k] - sizes) / (pieces.len() - 1) as f64 } else { 0.0 };
            let t = pad(o).min(32.0);
            let mut at = lo[k];
            for q in order {
                out.push((c(at, m - t), c(at, m + t)));
                at += q.hi[k] - q.lo[k];
                out.push((c(at, m - t), c(at, m + t)));
                at += gap;
            }
        }
    }
    out
}

/// What `op` would show over the current selection, Source lines; empty when it does nothing there.
pub fn preview(world: &World, op: &str) -> Vec<(V3, V3)> {
    let Some(op) = Op::parse(op) else { return Vec::new() };
    let f = frame(world);
    let pieces: Vec<Piece> = if world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty()) {
        measured_blocks(world, f).into_iter().map(|p| p.0).collect()
    } else {
        let ids: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
        thing_pieces(world, f, &ids).map(|v| v.into_iter().map(|p| p.0).collect()).unwrap_or_default()
    };
    guide_lines(f, op, &pieces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brushedit::{box_solid, transform};

    fn p(lo: f64, hi: f64) -> Piece {
        Piece { lo: [lo, 0.0, 0.0], hi: [hi, 10.0, 10.0] }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.01
    }

    /// A 64 × 16 × 32 step turned `deg` about its own middle, standing with its middle at `at`.
    fn step(deg: f64, at: [f64; 2]) -> String {
        let mut n = 0;
        let t = box_solid([-32.0, -8.0, 0.0], [32.0, 8.0, 32.0], "TOOLS/TOOLSNODRAW", || {
            n += 1;
            n
        });
        transform(&transform(&t, &Rigid::rot_z(deg, [0.0; 3])), &Rigid::translate([at[0], at[1], 0.0]))
    }

    fn measure(f: Frame, text: &str) -> Piece {
        extent(f, crate::reshape::corners(text)).unwrap()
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

    #[test]
    fn the_shared_turn_is_the_frame() {
        assert_eq!(common_yaw([30.0, 30.0004, 120.0, -60.0]), 30.0);
        assert_eq!(common_yaw([60.0]), -30.0);
        assert_eq!(common_yaw([30.0, 0.0]), 0.0);
        assert_eq!(common_yaw([90.0, 180.0]), 0.0);
        assert_eq!(common_yaw(std::iter::empty()), 0.0);
        let f = Frame { yaw: 30.0 };
        let c = f.coords([10.0, 20.0, 5.0]);
        let back = f.point(c);
        assert!((0..3).all(|i| near(back[i], [10.0, 20.0, 5.0][i])));
        assert_eq!(Frame::WORLD.axis(1), [0.0, 1.0, 0.0]);
        assert!(f.square(2) && !f.square(0) && Frame::WORLD.square(0));
    }

    /// Along its own turn a turned block measures what it is; along the world's axes it is wider.
    #[test]
    fn a_turned_block_measures_its_own_size_along_its_frame() {
        let t = step(30.0, [100.0, 50.0]);
        assert!((crate::reshape::own_frame(&t).unwrap().0 - 30.0).abs() < 0.01);
        let own = measure(Frame { yaw: 30.0 }, &t);
        let size = [0, 1, 2].map(|k| own.hi[k] - own.lo[k]);
        assert!(near(size[0], 64.0) && near(size[1], 16.0) && near(size[2], 32.0), "{size:?}");
        let world = measure(Frame::WORLD, &t);
        // 64·cos30 + 16·sin30 by 64·sin30 + 16·cos30
        assert!(near(world.hi[0] - world.lo[0], 63.43) && near(world.hi[1] - world.lo[1], 45.86), "{world:?}");
        // a box is its own middle either way
        let mid = Frame { yaw: 30.0 }.point([(own.lo[0] + own.hi[0]) / 2.0, (own.lo[1] + own.hi[1]) / 2.0, 0.0]);
        assert!(near(mid[0], 100.0) && near(mid[1], 50.0));
    }

    /// Three steps turned 30°, lined up along their own X: ends or middles meet, nothing moves across.
    #[test]
    fn turned_steps_line_up_along_their_own_axis() {
        let f = Frame { yaw: 30.0 };
        let steps: Vec<String> = [[0.0, 0.0], [40.0, 90.0], [-70.0, 150.0]].iter().map(|a| step(30.0, *a)).collect();
        for w in [-1i8, 0, 1] {
            let pieces: Vec<Piece> = steps.iter().map(|t| measure(f, t)).collect();
            let d = shifts(Op::Align(0, w), &pieces, f.square(0)).unwrap();
            let moved: Vec<Piece> = steps.iter().zip(&d).map(|(t, d)| measure(f, &transform(t, &Rigid::translate(f.step(0, *d))))).collect();
            let at = |q: &Piece| match w {
                -1 => q.lo[0],
                1 => q.hi[0],
                _ => (q.lo[0] + q.hi[0]) / 2.0,
            };
            for (q, before) in moved.iter().zip(&pieces) {
                assert!(near(at(q), at(&moved[0])), "{w}: {q:?} vs {:?}", moved[0]);
                assert!(near(q.lo[1], before.lo[1]) && near(q.hi[1], before.hi[1]), "moved across: {q:?} {before:?}");
                assert!(near(q.hi[0] - q.lo[0], 64.0));
            }
        }
    }

    #[test]
    fn turned_steps_space_out_evenly_along_their_own_axis() {
        let f = Frame { yaw: -20.0 };
        let steps: Vec<String> = [0.0, 100.0, 400.0, 500.0].iter().map(|a| step(-20.0, [f.axis(0)[0] * a, f.axis(0)[1] * a])).collect();
        let pieces: Vec<Piece> = steps.iter().map(|t| measure(f, t)).collect();
        let d = shifts(Op::Spread(0), &pieces, false).unwrap();
        let mut moved: Vec<Piece> = steps.iter().zip(&d).map(|(t, d)| measure(f, &transform(t, &Rigid::translate(f.step(0, *d))))).collect();
        moved.sort_by(|a, b| a.lo[0].total_cmp(&b.lo[0]));
        let gaps: Vec<f64> = moved.windows(2).map(|w| w[1].lo[0] - w[0].hi[0]).collect();
        assert!(gaps.iter().all(|g| near(*g, gaps[0])), "{gaps:?}");
        assert!(near(gaps[0], (564.0 - 4.0 * 64.0) / 3.0), "{gaps:?}");
    }

    /// Across a turned axis a block comes out the mirror image: faces outward, the same volume, and twice back.
    #[test]
    fn a_turned_block_mirrors_across_its_own_axis() {
        let f = Frame { yaw: 30.0 };
        let t = step(30.0, [100.0, 50.0]);
        let own = measure(f, &t);
        for k in 0..2 {
            let m = block_mirror(f, k, &own);
            assert!(m.mirrors() && crate::brushedit::free_turn(&m));
            assert_eq!(mirror_normal(&m.r).map(|n| n.map(|x| (x * 1e6).round() / 1e6)), Some(f.axis(k).map(|x| (x * 1e6).round() / 1e6)));
            let once = transform(&t, &m);
            assert_eq!(crate::brushedit::face_count(&once), 6);
            let solid = crate::brushedit::parse(&once).unwrap();
            let (faces, _) = crate::brush::solid_faces(&solid);
            // every face turns away from the middle
            let c = crate::reshape::own_frame(&once).unwrap().2;
            for fc in &faces {
                let v = fc.verts[0];
                assert!(dot(fc.normal, [v[0] - c[0], v[1] - c[1], v[2] - c[2]]) > 0.0);
            }
            let after = measure(f, &once);
            assert!((0..3).all(|i| near(after.lo[i], own.lo[i]) && near(after.hi[i], own.hi[i])), "{after:?} {own:?}");
            let twice = transform(&once, &m);
            let (a, b) = (crate::reshape::corners(&twice), crate::reshape::corners(&t));
            assert!(a.iter().all(|p| b.iter().any(|q| (0..3).all(|i| (p[i] - q[i]).abs() < 0.01))));
        }
    }

    /// A model turned 30° measures its own box along its frame; the world frame gives the box seen from above.
    #[test]
    fn a_turned_model_measures_its_box_along_its_frame() {
        let q = crate::scene::angles_to_quat(0.0, 30.0, 0.0);
        let at = Vec3::from_array(crate::scene::to_bevy([200.0, 0.0, 0.0]));
        let m = Mat4::from_rotation_translation(q, at);
        // model box: 40 forward, 10 to the side, 20 up, standing on its origin
        let (a, b) = (Vec3::new(-20.0, 0.0, -5.0), Vec3::new(20.0, 20.0, 5.0));
        let pts: Vec<V3> = (0..8)
            .map(|i| {
                let l = Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z });
                crate::scene::to_source(m.transform_point3(l)).map(|c| c as f64)
            })
            .collect();
        let own = extent(Frame { yaw: 30.0 }, pts.clone()).unwrap();
        let s = [0, 1, 2].map(|k| own.hi[k] - own.lo[k]);
        assert!(near(s[0], 40.0) && near(s[1], 10.0) && near(s[2], 20.0), "{s:?}");
        let world = extent(Frame::WORLD, pts).unwrap();
        assert!(world.hi[0] - world.lo[0] > 39.0 && world.hi[1] - world.lo[1] > 25.0);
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
        assert_eq!(mirror_normal(&m.r), Some([1.0, 0.0, 0.0]));
        assert_eq!(m.point([90.0, 5.0, 1.0]), [110.0, 5.0, 1.0]);
        let (x, y) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        // facing +X (yaw 0) becomes facing −X; facing +Y stays
        assert_eq!(mirror_angles([0.0, 0.0, 0.0], x), [0.0, 180.0, 0.0]);
        assert_eq!(mirror_angles([0.0, 90.0, 0.0], x), [0.0, 90.0, 0.0]);
        assert_eq!(mirror_angles([10.0, 90.0, 5.0], y), [10.0, 270.0, -5.0]);
        let mut e = Ent { kv: vec![("classname".into(), "func_useableladder".into()), ("origin".into(), "90 0 0".into()), ("point0".into(), "96 0 0".into()), ("point1".into(), "96 0 128".into())], subs: String::new() };
        mirror_ent(&mut e, &m, x);
        assert_eq!((e.get("origin"), e.get("point0"), e.get("point1")), (Some("110 0 0"), Some("104 0 0"), Some("104 0 128")));
        assert_eq!(mirror_normal(&Rigid::translate([1.0, 0.0, 0.0]).r), None);
        assert_eq!(mirror_normal(&Rigid::rot_z(30.0, [0.0; 3]).r), None);
    }

    /// Across a turned axis a thing turned with the frame faces back along it, and twice is where it was.
    #[test]
    fn a_turned_thing_mirrors_across_its_own_axis() {
        let f = Frame { yaw: 30.0 };
        let n = f.axis(0);
        let m = mirror_across(n, 50.0);
        assert_eq!(mirror_angles([0.0, 30.0, 0.0], n), [0.0, 210.0, 0.0]);
        // facing along the mirror's plane stays
        assert_eq!(mirror_angles([0.0, 120.0, 0.0], n), [0.0, 120.0, 0.0]);
        let mut e = Ent { kv: vec![("classname".into(), "prop_static".into()), ("origin".into(), "10 20 0".into()), ("angles".into(), "0 45 0".into())], subs: String::new() };
        let before = e.clone();
        mirror_ent(&mut e, &m, n);
        let o = e.vec3("origin").unwrap().map(|c| c as f64);
        assert!(near(f.coords(o)[0] + f.coords([10.0, 20.0, 0.0])[0], 100.0) && near(f.coords(o)[1], f.coords([10.0, 20.0, 0.0])[1]));
        mirror_ent(&mut e, &m, n);
        let (a, b) = (e.vec3("origin").unwrap(), before.vec3("origin").unwrap());
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 0.02), "{a:?} {b:?}");
        assert_eq!(e.vec3("angles"), before.vec3("angles"));
    }

    #[test]
    fn guides_show_the_line_and_the_plane() {
        let f = Frame { yaw: 30.0 };
        let ps = [Piece { lo: [0.0, 0.0, 0.0], hi: [64.0, 16.0, 32.0] }, Piece { lo: [100.0, 40.0, 0.0], hi: [164.0, 56.0, 32.0] }];
        // lined up to the low end: every line of the rectangle sits at 0 along X
        let l = guide_lines(f, Op::Align(0, -1), &ps);
        assert_eq!(l.len(), 4);
        assert!(l.iter().all(|(a, b)| near(f.coords(*a)[0], 0.0) && near(f.coords(*b)[0], 0.0)));
        let m = guide_lines(f, Op::Mirror(1), &ps);
        assert!(m.iter().all(|(a, _)| near(f.coords(*a)[1], 28.0)));
        let z = guide_lines(f, Op::Align(2, -1), &ps);
        assert!(z.iter().all(|(a, b)| near(a[2], 0.0) && near(b[2], 0.0)));
        assert!(!guide_lines(f, Op::Spread(0), &ps).is_empty());
    }
}
