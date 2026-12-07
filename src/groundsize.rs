//! The size of a piece of ground. A piece is a run of ground squares of the 512 grid that share their edges at one
//! height; its four sides are dragged in the 3D view or set in metres on the ground's card. Squares leave and come
//! whole, so the edges of neighbouring squares always meet; new squares carry the edge's height and paint outward.
//! The sky box of the piece's tier follows when it was cut to the ground, as «Новая карта» makes it. What stands on
//! ground that is cut away is named first and goes with it in the same undo step.

use std::collections::{BTreeSet, HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde_json::{Value, json};

use crate::bounds::{self, Found, InfoCache, Item, Tile};
use crate::disp_make::TILE;
use crate::doc::{Doc, SolidOwner};
use crate::editor::Editor;
use crate::ui::theme;

const EPS: f64 = 0.5;
/// Wall of the sky box, as «Новая карта» makes it.
const WALL: f64 = 16.0;
/// Handles are drawn this many points wide; the pointer catches them a little farther.
const GRIP: f32 = 8.0;

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Piece {
    pub ids: Vec<u64>,
    #[serde(skip)]
    pub tiles: Vec<Tile>,
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    /// Bottom and top of the squares' boxes (the flat ground before sculpting).
    pub z: [f64; 2],
    /// Index into `Found::shells` of the sky box it lies in.
    pub shell: Option<usize>,
}

fn cell(t: &Tile) -> (i64, i64, i64) {
    ((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64, t.hi[2].round() as i64)
}

/// The pieces of ground: squares of one height joined edge to edge.
pub fn pieces(f: &Found) -> Vec<Piece> {
    let at: HashMap<(i64, i64, i64), usize> = f.tiles.iter().enumerate().map(|(k, t)| (cell(t), k)).collect();
    let mut seen = vec![false; f.tiles.len()];
    let mut out = Vec::new();
    for start in 0..f.tiles.len() {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let mut todo = vec![start];
        let mut got = Vec::new();
        while let Some(k) = todo.pop() {
            got.push(k);
            let (i, j, z) = cell(&f.tiles[k]);
            for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                if let Some(&n) = at.get(&(i + di, j + dj, z)) {
                    if !seen[n] {
                        seen[n] = true;
                        todo.push(n);
                    }
                }
            }
        }
        got.sort_unstable();
        let tiles: Vec<Tile> = got.iter().map(|&k| f.tiles[k].clone()).collect();
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for t in &tiles {
            for a in 0..2 {
                lo[a] = lo[a].min(t.lo[a]);
                hi[a] = hi[a].max(t.hi[a]);
            }
        }
        let z = [tiles[0].lo[2], tiles[0].hi[2]];
        let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, z[1]];
        let shell = f.shells.iter().position(|s| s.holds(mid));
        out.push(Piece { ids: tiles.iter().map(|t| t.id).collect(), tiles, lo, hi, z, shell });
    }
    out
}

/// The piece most of `ids` belong to.
pub fn piece_of(f: &Found, ids: &BTreeSet<u64>) -> Option<Piece> {
    pieces(f).into_iter().map(|p| (p.ids.iter().filter(|i| ids.contains(i)).count(), p)).filter(|(n, _)| *n > 0).max_by_key(|(n, _)| *n).map(|(_, p)| p)
}

fn snap(v: f64) -> f64 {
    (v / TILE).round() * TILE
}

/// Farthest a square may reach from the centre: the sky box wall still inside the engine's ±16 384.
fn far() -> f64 {
    ((bounds::LIMIT - WALL) / TILE).floor() * TILE
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    pub solids: Vec<(u64, Option<String>, SolidOwner)>,
    pub ents: Vec<(u64, Option<crate::doc::Ent>)>,
    /// What stands on the ground that goes, or would end up outside the sky.
    pub things: Vec<Item>,
    pub removed: usize,
    pub added: Vec<u64>,
    /// The playable box of the piece's sky after the change, when it moves.
    pub sky: Option<([f64; 3], [f64; 3])>,
    /// True when the plan moved one or more inter-tier crossing zones.
    pub moved_crossings: bool,
    pub note: Option<String>,
    /// Why it cannot be done at all.
    pub refuse: Option<String>,
}

fn rect_union(a: Option<([f64; 2], [f64; 2])>, lo: [f64; 2], hi: [f64; 2]) -> Option<([f64; 2], [f64; 2])> {
    Some(match a {
        None => (lo, hi),
        Some((l, h)) => ([l[0].min(lo[0]), l[1].min(lo[1])], [h[0].max(hi[0]), h[1].max(hi[1])]),
    })
}

/// Counts how many new 512-unit ground squares `plan_with_preview` would allocate for `lo`..`hi`.
pub fn count_new_tiles(f: &Found, p: &Piece, lo: [f64; 2], hi: [f64; 2]) -> usize {
    let far = far();
    let (mut lo, mut hi) = (lo.map(snap), hi.map(snap));
    for a in 0..2 {
        lo[a] = lo[a].clamp(-far, far - TILE);
        hi[a] = hi[a].clamp(lo[a] + TILE, far);
    }
    let (z0, z1) = (p.z[0], p.z[1]);
    let busy: HashSet<(i64, i64)> = f
        .tiles
        .iter()
        .filter(|t| t.lo[2] < z1 - EPS && t.hi[2] > z0 + EPS)
        .map(|t| ((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64))
        .collect();
    let (i0, i1) = ((lo[0] / TILE).round() as i64, (hi[0] / TILE).round() as i64);
    let (j0, j1) = ((lo[1] / TILE).round() as i64, (hi[1] / TILE).round() as i64);
    let mut count = 0usize;
    for i in i0..i1 {
        for j in j0..j1 {
            let (x, y) = (i as f64 * TILE, j as f64 * TILE);
            let within_old = x >= p.lo[0] - EPS && x + TILE <= p.hi[0] + EPS && y >= p.lo[1] - EPS && y + TILE <= p.hi[1] + EPS;
            if !within_old && !busy.contains(&(i, j)) {
                count += 1;
            }
        }
    }
    count
}

/// The squares, sky and things that make piece `p` span `lo`..`hi` (snapped to whole squares).
pub fn plan(doc: &mut Doc, f: &Found, p: &Piece, lo: [f64; 2], hi: [f64; 2]) -> Plan {
    let (pl, ids) = plan_with_preview(doc, f, p, lo, hi, false);
    if pl.refuse.is_none() {
        doc.commit_id_preview(ids);
    }
    pl
}

/// Computes a resize plan without mutating `doc` or consuming live ids; commit `ids` only if the
/// plan is actually applied. When `strict_lease` is true, refuses if leased ids run out.
pub fn plan_with_preview(doc: &Doc, f: &Found, p: &Piece, lo: [f64; 2], hi: [f64; 2], strict_lease: bool) -> (Plan, crate::doc::IdPreview) {
    let far = far();
    let mut out = Plan::default();
    let mut ids = doc.id_preview(strict_lease);
    let (mut lo, mut hi) = (lo.map(snap), hi.map(snap));
    for a in 0..2 {
        if lo[a] < -far || hi[a] > far {
            out.note = Some("Дальше нельзя: за ±16 384 движок ломает физику и видимость.".into());
        }
        lo[a] = lo[a].clamp(-far, far - TILE);
        hi[a] = hi[a].clamp(lo[a] + TILE, far);
    }
    out.lo = lo;
    out.hi = hi;
    let inside = |t: &Tile| t.lo[0] >= lo[0] - EPS && t.hi[0] <= hi[0] + EPS && t.lo[1] >= lo[1] - EPS && t.hi[1] <= hi[1] + EPS;
    let gone: Vec<&Tile> = p.tiles.iter().filter(|t| !inside(t)).collect();
    out.removed = gone.len();
    for t in &gone {
        out.solids.push((t.id, None, SolidOwner::World));
    }
    // new squares only in the strips outside the old outline: holes inside the piece stay holes
    let (z0, z1) = (p.z[0], p.z[1]);
    let busy: HashSet<(i64, i64)> = f
        .tiles
        .iter()
        .filter(|t| t.lo[2] < z1 - EPS && t.hi[2] > z0 + EPS)
        .map(|t| ((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64))
        .collect();
    let edge = bounds::Edge::of(doc, &p.tiles, &f.material);
    let nl = doc.line_break();
    let (i0, i1) = ((lo[0] / TILE).round() as i64, (hi[0] / TILE).round() as i64);
    let (j0, j1) = ((lo[1] / TILE).round() as i64, (hi[1] / TILE).round() as i64);
    'tiles: for i in i0..i1 {
        for j in j0..j1 {
            let (x, y) = (i as f64 * TILE, j as f64 * TILE);
            let within_old = x >= p.lo[0] - EPS && x + TILE <= p.hi[0] + EPS && y >= p.lo[1] - EPS && y + TILE <= p.hi[1] + EPS;
            if within_old || busy.contains(&(i, j)) {
                continue;
            }
            let Some(sid) = ids.next_id() else {
                out.refuse = Some("Недостаточно свободных номеров для новых кусков земли".into());
                break 'tiles;
            };
            let mut sides = Vec::with_capacity(6);
            for _ in 0..6 {
                let Some(side_id) = ids.next_id() else {
                    out.refuse = Some("Недостаточно свободных номеров для новых кусков земли".into());
                    break 'tiles;
                };
                sides.push(side_id);
            }
            let mid = [x + TILE / 2.0, y + TILE / 2.0];
            let t = crate::water::box_text(sid, &sides, [x, y, z0], [x + TILE, y + TILE, z1], edge.material(mid).unwrap_or(&f.material), nl);
            if let Some(t) = edge.square(&t, sid, z1) {
                out.solids.push((sid, Some(t), SolidOwner::World));
                out.added.push(sid);
            }
        }
    }
    // the sky box of the tier: cut to its ground, it follows the ground; a roomier one only grows
    let shell = p.shell.and_then(|k| f.shells.get(k));
    let mut keep_out: Option<([f64; 2], [f64; 2])> = None;
    if let Some(s) = shell {
        let mut old = None;
        let mut others = None;
        for q in pieces(f).iter().filter(|q| q.shell == p.shell) {
            old = rect_union(old, q.lo, q.hi);
            if q.ids != p.ids {
                others = rect_union(others, q.lo, q.hi);
            }
        }
        let tight = old.is_some_and(|(l, h)| (0..2).all(|a| (l[a] - s.lo[a]).abs() < EPS && (h[a] - s.hi[a]).abs() < EPS));
        let (nlo, nhi) = if tight { rect_union(others, lo, hi).unwrap() } else { rect_union(Some(([s.lo[0], s.lo[1]], [s.hi[0], s.hi[1]])), lo, hi).unwrap() };
        if (0..2).any(|a| (nlo[a] - s.lo[a]).abs() > EPS || (nhi[a] - s.hi[a]).abs() > EPS) {
            let (blo, bhi) = ([nlo[0], nlo[1], s.lo[2]], [nhi[0], nhi[1], s.hi[2]]);
            out.sky = Some((blo, bhi));
            let near = f.shells.iter().enumerate().any(|(j, o)| Some(j) != p.shell && crate::groundadd::boxes_touch(crate::groundadd::outer(blo, bhi), crate::groundadd::outer(o.lo, o.hi), GAP));
            if near {
                out.refuse = Some("Так земля упрётся в соседний ярус: между их небами нужен зазор. Сделайте её короче с этой стороны.".into());
            }
            let slabs = sky_slabs(doc, s);
            if slabs.len() != 6 || slabs.iter().any(|(_, sides)| sides.len() != 6) {
                out.refuse = Some("Небо вокруг этой земли собрано не из шести простых плит — его размер здесь не поменять. Земля без изменений.".into());
            }
            for ((sid, text), (a, z, mat)) in slabs.into_iter().zip(crate::app::newmap::shell_boxes(blo, bhi)) {
                let t = crate::water::box_text(sid, &text, a, z, mat, nl).replace("TOOLS/TOOLSNODRAW", mat);
                out.solids.push((sid, Some(t), SolidOwner::World));
            }
            keep_out = Some((nlo, nhi));
        }
    }
    if shell.is_none() && !out.added.is_empty() {
        // walls the editor does not read as a sky box: new ground could go right through them
        out.refuse = Some("Вокруг этой земли нет неба «Новой карты», какое редактор умеет двигать, — растить её здесь нельзя, только уменьшать. Больше земли — «Добавить землю…» ярусом.".into());
    }
    // what goes with the ground: over a square that goes, or outside the sky as it will be
    let top = shell.map_or(z1 + 4096.0, |s| s.hi[2]);
    let mut zones: Vec<([f64; 3], [f64; 3])> = Vec::new();
    let mut arrivals = Vec::new();
    for it in &f.items {
        if it.ground {
            continue;
        }
        let mid = [(it.lo[0] + it.hi[0]) / 2.0, (it.lo[1] + it.hi[1]) / 2.0, (it.lo[2] + it.hi[2]) / 2.0];
        if shell.is_some_and(|s| !s.holds(mid)) {
            continue;
        }
        let over = gone.iter().any(|t| mid[0] >= t.lo[0] && mid[0] <= t.hi[0] && mid[1] >= t.lo[1] && mid[1] <= t.hi[1] && mid[2] >= z0 - EPS && mid[2] <= top);
        let outside = keep_out.is_some_and(|(l, h)| mid[0] < l[0] || mid[0] > h[0] || mid[1] < l[1] || mid[1] > h[1]);
        if !(over || outside) {
            continue;
        }
        // a crossing's zone moves onto what stays, so the way across is not lost
        if it.solid && is_crossing(doc, it.id) {
            let (at, _) = crate::groundadd::crossing_spots_in(lo, hi);
            let size = [it.hi[0] - it.lo[0], it.hi[1] - it.lo[1]];
            let (a, b) = ([at[0], at[1], it.lo[2]], [at[0] + size[0], at[1] + size[1], it.hi[2]]);
            if let (Some(text), Some(owner)) = (doc.solid(it.id), doc.solid_owner(it.id)) {
                let sides = side_ids(text);
                if sides.len() == 6 {
                    let t = crate::water::box_text(it.id, &sides, a, b, "TOOLS/TOOLSTRIGGER", nl).replace("TOOLS/TOOLSNODRAW", "TOOLS/TOOLSTRIGGER");
                    out.solids.push((it.id, Some(t), owner.clone()));
                    out.moved_crossings = true;
                    zones.push((a, b));
                    continue;
                }
            }
        }
        // the arrival point keeps the tier alive in the build: it moves onto what stays, clear of any zone
        let arrival = (!it.solid).then(|| doc.get(it.id)).flatten().filter(|e| e.class().eq_ignore_ascii_case("info_teleport_destination")).cloned();
        match arrival {
            Some(e) => arrivals.push((it.id, e, mid[2].max(z1 + 16.0))),
            None => out.things.push(it.clone()),
        }
    }
    // zones that stay on the piece count too
    for it in f.items.iter().filter(|i| i.solid && is_crossing(doc, i.id) && !zones_moved(&out, i.id)) {
        let mid = [(it.lo[0] + it.hi[0]) / 2.0, (it.lo[1] + it.hi[1]) / 2.0];
        if mid[0] >= lo[0] && mid[0] <= hi[0] && mid[1] >= lo[1] && mid[1] <= hi[1] && it.hi[2] >= z0 - EPS && it.lo[2] <= top {
            zones.push((it.lo, it.hi));
        }
    }
    for (id, mut e, z) in arrivals {
        let at = arrival_spot(lo, hi, &zones);
        e.set("origin", format!("{} {} {}", at[0], at[1], z));
        out.ents.push((id, Some(e)));
    }
    (out, ids)
}

/// Brush `id` belongs to a zone that carries to another place.
fn is_crossing(doc: &Doc, id: u64) -> bool {
    let class = match doc.solid_owner(id) {
        Some(SolidOwner::New { kv, .. }) => kv.iter().find(|(k, _)| k == "classname").map(|(_, v)| v.clone()),
        Some(o) => o.entity().and_then(|e| doc.get(e)).map(|e| e.class().to_string()),
        None => None,
    };
    class.is_some_and(|c| c.eq_ignore_ascii_case("trigger_teleport"))
}

fn zones_moved(p: &Plan, id: u64) -> bool {
    p.solids.iter().any(|s| s.0 == id)
}

/// A spot on `lo`..`hi` more than a stride from every zone: the middle if it is clear, else a corner.
fn arrival_spot(lo: [f64; 2], hi: [f64; 2], zones: &[([f64; 3], [f64; 3])]) -> [f64; 2] {
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let clear = |q: [f64; 2]| zones.iter().all(|(a, b)| q[0] < a[0] - 64.0 || q[0] > b[0] + 64.0 || q[1] < a[1] - 64.0 || q[1] > b[1] + 64.0);
    [mid, [hi[0] - 48.0, hi[1] - 48.0], [lo[0] + 48.0, hi[1] - 48.0], [hi[0] - 48.0, lo[1] + 48.0], [lo[0] + 48.0, lo[1] + 48.0]].into_iter().find(|q| clear(*q)).unwrap_or([hi[0] - 48.0, hi[1] - 48.0])
}

/// The slab brushes of sky box `s` in the order of `newmap::shell_boxes`, with their side ids.
fn sky_slabs(doc: &Doc, s: &bounds::Shell) -> Vec<(u64, Vec<u64>)> {
    s.slab_ids()
        .into_iter()
        .map(|id| {
            let sides = doc.solid(id).map(side_ids).unwrap_or_default();
            (id, sides)
        })
        .collect()
}

/// The ids of a brush's sides, in order. Keys and values are read between quotes, whatever spaces stand between.
pub fn side_ids(text: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut in_side = false;
    for l in text.lines() {
        let t = l.trim();
        if t == "side" {
            in_side = true;
        } else if in_side {
            let q: Vec<&str> = t.split('"').collect();
            if q.len() >= 4 && q[1] == "id" {
                out.extend(q[3].parse::<u64>().ok());
                in_side = false;
            }
        }
    }
    out
}

/// Words for the things: «Ящик ×3, «Точка появления»», at most a few kinds and how many more.
pub fn things_words(doc: &Doc, things: &[Item]) -> (Vec<String>, String) {
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for t in things {
        let name = if t.solid {
            match doc.solid_owner(t.id) {
                Some(SolidOwner::Entity(e)) => doc.get(*e).map_or_else(|| "Блок".to_string(), |e| crate::names::capital(&crate::names::class_ru(e.class()))),
                _ => "Блок".to_string(),
            }
        } else {
            doc.get(t.id).map_or_else(|| "Вещь".to_string(), |e| crate::names::title_line(e, |_| None))
        };
        match kinds.iter_mut().find(|k| k.0 == name) {
            Some(k) => k.1 += 1,
            None => kinds.push((name, 1)),
        }
    }
    let list: Vec<String> = kinds.iter().map(|(n, k)| if *k > 1 { format!("«{n}» ×{k}") } else { format!("«{n}»") }).collect();
    let line = if list.len() <= 5 { list.join(", ") } else { format!("{} и ещё {} видов", list[..4].join(", "), list.len() - 4) };
    (list, line)
}

/// Removal of the things, as editor changes.
fn drop_things(doc: &Doc, plan: &mut Plan) {
    for t in &plan.things {
        if t.solid {
            if let Some(o) = doc.solid_owner(t.id) {
                plan.solids.push((t.id, None, o.clone()));
            }
        } else if doc.is_point(t.id) {
            plan.ents.push((t.id, None));
        }
    }
}

/// Space between tiers: their sky boxes never touch, so neither sees into the other.
pub const GAP: f64 = 256.0;

/// What one more ground like `p` costs: displacements, their vertices, their lightmap bytes.
pub fn cost(doc: &Doc, p: &Piece) -> [usize; 3] {
    let (mut v, mut l) = (0, 0);
    for id in &p.ids {
        if let Some(t) = doc.solid(*id) {
            v += crate::limits::disp_size(t).0;
            l += crate::limits::disp_light(t);
        }
    }
    [p.ids.len(), v, l]
}

/// Tiers as tall as the piece's sky box that still fit under the lowest box and over the highest one.
pub fn tiers_left(f: &Found, p: &Piece) -> Option<usize> {
    let s = f.shells.get(p.shell?)?;
    let h = s.hi[2] - s.lo[2] + 2.0 * WALL + GAP;
    let low = f.shells.iter().map(|s| s.lo[2] - WALL).fold(f64::MAX, f64::min);
    let high = f.shells.iter().map(|s| s.hi[2] + WALL).fold(f64::MIN, f64::max);
    let below = ((low + bounds::LIMIT) / h).floor().max(0.0) as usize;
    let above = ((bounds::LIMIT - high) / h).floor().max(0.0) as usize;
    Some(below + above)
}

/// The card's sentence: how many more grounds of this size the map takes and what stops it.
pub fn room_words(world: &mut World, p: &Piece) -> Option<String> {
    let need = cost(&world.resource::<Editor>().doc, p);
    let rows = crate::limits::rows_now(world);
    let f = found(world);
    let budget = crate::limits::room_for(&rows, need);
    let tiers = tiers_left(&f, p);
    let size = format!("{} × {}", metres(p.hi[0] - p.lo[0]), metres(p.hi[1] - p.lo[1]));
    let (k, by) = match (budget, tiers) {
        (Some((b, _)), Some(t)) if t < b => (t, "высота карты: ярусы встают один под другим до ±16 384".to_string()),
        (Some((b, d)), _) => (b, format!("предел движка «{}»", d.title)),
        (None, Some(t)) => (t, "высота карты: ярусы встают один под другим до ±16 384".to_string()),
        (None, None) => return None,
    };
    Some(if k == 0 {
        format!("Ещё одна земля {size} уже не поместится: упирается в {by}. Сделайте землю меньше или уберите лишний рельеф.")
    } else {
        format!("Можно добавить ещё примерно {} размером {size} — ярусом ниже или выше. Дальше упрётся в {by}.", crate::names::count(k, "такую землю", "такие земли", "таких земель"))
    })
}

// ------------------------------------------------------------------------------------------ the command

/// A resize waiting for the answer about the things on the ground that goes.
#[derive(Clone, Debug)]
pub struct Ask {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    pub words: String,
    pub count: usize,
    pub size: String,
}

#[derive(Resource, Default)]
pub struct SizeUi {
    pub ask: Option<Ask>,
    cache: InfoCache,
    /// The selected piece as last found, by (solids revision, selection key).
    pub piece: Option<Piece>,
    piece_key: Option<(u64, u64, u64)>,
    pts: Vec<(Side, Vec2)>,
    hover: Option<Side>,
    drag: Option<Drag>,
    /// The outline being dragged, on whole squares.
    pub draft: Option<([f64; 2], [f64; 2])>,
    /// Where the dragged side is right now, before snapping.
    raw: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    West,
    East,
    South,
    North,
}

impl Side {
    const ALL: [Side; 4] = [Side::West, Side::East, Side::South, Side::North];
    fn axis(self) -> usize {
        match self {
            Side::West | Side::East => 0,
            _ => 1,
        }
    }
    fn high(self) -> bool {
        matches!(self, Side::East | Side::North)
    }
    pub fn code(self) -> &'static str {
        match self {
            Side::West => "west",
            Side::East => "east",
            Side::South => "south",
            Side::North => "north",
        }
    }
}

/// Document and synced Online snapshot captured when a side-handle drag begins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragBase {
    pub doc_epoch: u64,
    /// `(collab.line, seq)` when the drag started on a synced Online map, or `None` for a local map.
    pub online: Option<(String, u64)>,
}

#[derive(Clone, Debug)]
struct Drag {
    side: Side,
    start: Vec2,
    /// Where the handle stood when taken.
    at: [f64; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    base: DragBase,
}

/// Captures the live preflight snapshot (`doc.epoch` + synced Online `(line, seq)`) at handle press.
pub(crate) fn capture_drag_base(world: &World) -> Result<DragBase, String> {
    let online_seq = crate::collab::client::ground_size_preflight(world)?;
    let doc_epoch = world.get_resource::<Editor>().map_or(0, |ed| ed.doc.epoch);
    let online = online_seq.map(|seq| (crate::collab::client::shared_line(world), seq));
    Ok(DragBase { doc_epoch, online })
}

pub fn add(app: &mut App) {
    app.init_resource::<SizeUi>()
        .add_systems(Update, draw_draft)
        .add_systems(bevy_egui::EguiPrimaryContextPass, (overlay, ask_window).run_if(|s: Res<crate::app::Session>| !s.start));
}

/// Another map takes the window (a tab switch, an open, a close): its revisions start again from 0, so the found
/// piece, a drag, a draft or an open question about the old map's ground must not carry over; nor the
/// «Добавить землю» window with its outline.
pub fn map_replaced(world: &mut World) {
    if let Some(mut u) = world.get_resource_mut::<SizeUi>() {
        *u = SizeUi::default();
    }
    if let Some(mut a) = world.get_resource_mut::<crate::groundadd::AddUi>() {
        a.open = false;
        a.placing = false;
        a.ghost = None;
        a.note = None;
        // a material of the old map's own may be missing from this one
        a.own = None;
    }
}

fn metres(u: f64) -> String {
    crate::app::newmap::metres(u)
}

/// Finds the map's ground and sky boxes again, reusing the per-brush parse.
pub(crate) fn found(world: &mut World) -> Found {
    let mut cache = std::mem::take(&mut world.resource_mut::<SizeUi>().cache);
    let f = bounds::find(&world.resource::<Editor>().doc, &mut cache);
    world.resource_mut::<SizeUi>().cache = cache;
    f
}

/// The selected piece, worked out again when the brushes or the selection changed.
/// The squares of the piece square `id` belongs to.
pub fn piece_ids(world: &mut World, id: u64) -> Option<BTreeSet<u64>> {
    let f = found(world);
    piece_of(&f, &BTreeSet::from([id])).map(|p| p.ids.into_iter().collect())
}

pub fn selected_piece(world: &mut World) -> Option<Piece> {
    let ids = world.get_resource::<crate::groundsel::GroundSel>()?.ids.clone();
    if ids.is_empty() || !world.contains_resource::<Editor>() {
        world.resource_mut::<SizeUi>().piece = None;
        world.resource_mut::<SizeUi>().piece_key = None;
        return None;
    }
    let ed = world.resource::<Editor>();
    let key = (ed.doc.epoch, ed.doc.solids_rev(), ids.iter().fold(ids.len() as u64, |h, id| h.wrapping_mul(1_000_003).wrapping_add(*id)));
    if world.resource::<SizeUi>().piece_key == Some(key) {
        return world.resource::<SizeUi>().piece.clone();
    }
    let f = found(world);
    let p = piece_of(&f, &ids);
    let mut u = world.resource_mut::<SizeUi>();
    u.piece = p.clone();
    u.piece_key = Some(key);
    p
}

/// `size` of the ground command: the selected piece to `lo`..`hi`, or to `width` × `length` (units) about its
/// middle. With things on the ground that goes it only asks, unless `drop` says to take them away.
/// In Online mode, requires a live synced capable server, sufficient leased ids before planning, a
/// recognized standard sky box, empty cut regions (no object deletion or crossing relocation), and
/// sends one atomic `strict_base` transaction with full solid states.
pub fn resize(world: &mut World, lo: Option<[f64; 2]>, hi: Option<[f64; 2]>, size: Option<[f64; 2]>, drop: bool) -> Result<Value, String> {
    resize_with_base(world, lo, hi, size, drop, None)
}

/// Same as [`resize`], enforcing an optional [`DragBase`] captured at handle press before any lease check,
/// planning, mutation, or undo step. Refuses and clears stale drag/draft state if a peer changed the map or
/// document/session identity changed before execution.
pub fn resize_with_base(
    world: &mut World,
    lo: Option<[f64; 2]>,
    hi: Option<[f64; 2]>,
    size: Option<[f64; 2]>,
    drop: bool,
    drag_base: Option<DragBase>,
) -> Result<Value, String> {
    let online_base = match crate::collab::client::ground_size_preflight(world) {
        Ok(b) => b,
        Err(why) => {
            if drag_base.is_some() {
                clear_drag(world);
            }
            if world.contains_resource::<crate::groundsel::GroundSel>() {
                crate::groundsel::say_note(world, why.clone());
            }
            return Err(why);
        }
    };
    if let Some(expected) = drag_base {
        let cur_epoch = world.get_resource::<Editor>().map_or(0, |ed| ed.doc.epoch);
        let cur_online = online_base.map(|seq| (crate::collab::client::shared_line(world), seq));
        if expected.doc_epoch != cur_epoch || expected.online != cur_online {
            clear_drag(world);
            invalidate_cache(world);
            let why = "Карта изменилась с начала перетаскивания края земли — жест отменён, чтобы не применить устаревший размер. Потяните край заново.".to_string();
            if world.contains_resource::<crate::groundsel::GroundSel>() {
                crate::groundsel::say_note(world, why.clone());
            }
            return Err(why);
        }
    }
    let ids = world.resource::<crate::groundsel::GroundSel>().ids.clone();
    if ids.is_empty() {
        return Err("выберите землю".into());
    }
    let f = found(world);
    let Some(p) = piece_of(&f, &ids) else {
        return Err("Размер меняется у земли из ровных квадратов, как её кладёт «Новая карта». Эта земля нарисована иначе — её края двигает «Лепить».".into());
    };
    if online_base.is_some() && p.shell.is_none() {
        let why = "В режиме «Онлайн» «Размер земли» поддерживается только для ровной сетки земли со стандартным небом «Новой карты».".to_string();
        crate::groundsel::say_note(world, why.clone());
        return Err(why);
    }
    let (mut want_lo, mut want_hi) = (lo.unwrap_or(p.lo), hi.unwrap_or(p.hi));
    if let Some(s) = size {
        for a in 0..2 {
            // whole squares; an odd change goes to the east or north side
            let n = (s[a] / TILE).round().max(1.0);
            let old = ((p.hi[a] - p.lo[a]) / TILE).round();
            let d = n - old;
            let west = (d / 2.0).floor();
            want_lo[a] = p.lo[a] - west * TILE;
            want_hi[a] = p.hi[a] + (d - west) * TILE;
        }
    }
    if online_base.is_some() {
        let need_ids = (count_new_tiles(&f, &p, want_lo, want_hi) as u64).saturating_mul(7);
        if let Err(why) = crate::collab::client::ensure_lease_for(world, need_ids) {
            crate::groundsel::say_note(world, why.clone());
            return Err(why);
        }
    }
    let (mut plan, id_preview) = {
        let ed = world.resource::<Editor>();
        plan_with_preview(&ed.doc, &f, &p, want_lo, want_hi, online_base.is_some())
    };
    if let Some(why) = plan.refuse.clone() {
        crate::groundsel::say_note(world, why.clone());
        return Err(why);
    }
    let size_words = format!("{} × {}", metres(plan.hi[0] - plan.lo[0]), metres(plan.hi[1] - plan.lo[1]));
    if plan.removed == 0 && plan.added.is_empty() && plan.sky.is_none() {
        let note = plan.note.clone().unwrap_or_else(|| format!("Земля уже {size_words}"));
        crate::groundsel::say_note(world, note.clone());
        return Ok(json!({"changed": false, "note": note, "lo": plan.lo, "hi": plan.hi}));
    }
    if let Some(base_seq) = online_base {
        if !plan.things.is_empty() {
            let (_, words) = things_words(&world.resource::<Editor>().doc, &plan.things);
            let why = format!("В режиме «Онлайн» нельзя обрезать землю, пока на убираемом участке стоят объекты ({words}) — сначала уберите или перенесите их.");
            crate::groundsel::say_note(world, why.clone());
            return Err(why);
        }
        if plan.moved_crossings || !plan.ents.is_empty() {
            let why = "В режиме «Онлайн» «Размер земли» не переносит переходы между ярусами автоматически — сначала уберите или перенесите переход.".to_string();
            crate::groundsel::say_note(world, why.clone());
            return Err(why);
        }
        if let Some(why) = crate::collab::client::peer_holds_any(world, plan.solids.iter().map(|s| s.0)) {
            crate::groundsel::say_note(world, why.clone());
            return Err(why);
        }
        let preview: Vec<crate::collab::proto::Item> = {
            let doc = &world.resource::<Editor>().doc;
            plan.solids
                .iter()
                .filter_map(|(id, after, owner)| {
                    let before = doc.net_state(&crate::doc::NetKey::Solid(*id));
                    let owner = doc.solid_owner(*id).cloned().unwrap_or_else(|| owner.clone());
                    let after_state = crate::doc::NetState::Solid(after.clone(), owner);
                    (!before.same(&after_state)).then_some(crate::collab::proto::Item {
                        key: crate::doc::NetKey::Solid(*id),
                        before,
                        after: after_state,
                    })
                })
                .collect()
        };
        if let Err(why) = crate::collab::client::validate_strict_items(&preview, base_seq) {
            crate::groundsel::say_note(world, why.clone());
            return Err(why);
        }
        let added = plan.added.clone();
        let strict_id = crate::editor::apply_mixed_strict(world, "Размер земли", Vec::new(), plan.solids.clone())?;
        world.resource_mut::<Editor>().doc.commit_id_preview(id_preview);
        crate::collab::client::flush_strict(world, base_seq, strict_id.map(crate::collab::client::StrictHistory::Push));
        world.resource_mut::<SizeUi>().ask = None;
        let gone: HashSet<u64> = plan.solids.iter().filter(|s| s.1.is_none()).map(|s| s.0).collect();
        let keep: BTreeSet<u64> = p.ids.iter().filter(|i| !gone.contains(i)).copied().chain(added.iter().copied()).collect();
        if world.contains_resource::<crate::terrain::Terrain>() {
            crate::groundsel::reselect(world, keep);
        } else {
            world.resource_mut::<crate::groundsel::GroundSel>().ids = keep;
        }
        let mut note = format!("Земля теперь {size_words}");
        if !added.is_empty() {
            note.push_str(&format!(", добавлено {}", crate::names::count(added.len(), "кусок", "куска", "кусков")));
        }
        if plan.removed > 0 {
            note.push_str(&format!(", убрано {}", crate::names::count(plan.removed, "кусок", "куска", "кусков")));
        }
        if let Some(n) = &plan.note {
            note.push_str(". ");
            note.push_str(n);
        }
        crate::groundsel::say_note(world, note.clone());
        return Ok(json!({"changed": true, "note": note, "lo": plan.lo, "hi": plan.hi, "added": added.len(), "removed": plan.removed, "things": 0, "sky": plan.sky}));
    }
    if !plan.things.is_empty() && !drop {
        let (list, words) = things_words(&world.resource::<Editor>().doc, &plan.things);
        world.resource_mut::<SizeUi>().ask = Some(Ask { lo: plan.lo, hi: plan.hi, words: words.clone(), count: plan.things.len(), size: size_words });
        return Ok(json!({"changed": false, "ask": true, "things": list, "count": plan.things.len(), "lo": plan.lo, "hi": plan.hi}));
    }
    let n_things = plan.things.len();
    if drop {
        let doc = &world.resource::<Editor>().doc;
        let mut p2 = std::mem::take(&mut plan);
        drop_things(doc, &mut p2);
        plan = p2;
    }
    let added = plan.added.clone();
    crate::editor::apply_mixed(world, "Размер земли", plan.ents.clone(), plan.solids.clone())?;
    world.resource_mut::<Editor>().doc.commit_id_preview(id_preview);
    world.resource_mut::<SizeUi>().ask = None;
    // the piece stays selected as it is now
    let gone: HashSet<u64> = plan.solids.iter().filter(|s| s.1.is_none()).map(|s| s.0).collect();
    let keep: BTreeSet<u64> = p.ids.iter().filter(|i| !gone.contains(i)).copied().chain(added.iter().copied()).collect();
    if world.contains_resource::<crate::terrain::Terrain>() {
        crate::groundsel::reselect(world, keep);
    } else {
        world.resource_mut::<crate::groundsel::GroundSel>().ids = keep;
    }
    let mut note = format!("Земля теперь {size_words}");
    if !added.is_empty() {
        note.push_str(&format!(", добавлено {}", crate::names::count(added.len(), "кусок", "куска", "кусков")));
    }
    if plan.removed > 0 {
        note.push_str(&format!(", убрано {}", crate::names::count(plan.removed, "кусок", "куска", "кусков")));
    }
    if n_things > 0 {
        note.push_str(&format!(", убрано вещей и блоков: {n_things}"));
    }
    if let Some(n) = &plan.note {
        note.push_str(". ");
        note.push_str(n);
    }
    crate::groundsel::say_note(world, note.clone());
    Ok(json!({"changed": true, "note": note, "lo": plan.lo, "hi": plan.hi, "added": added.len(), "removed": plan.removed, "things": n_things, "sky": plan.sky}))
}

pub fn cancel_ask(world: &mut World) {
    world.resource_mut::<SizeUi>().ask = None;
}

/// Clears any active side-handle drag/draft preview.
pub fn clear_drag(world: &mut World) {
    if let Some(mut u) = world.get_resource_mut::<SizeUi>() {
        u.drag = None;
        u.draft = None;
        u.raw = None;
    }
}

/// Clears cached piece/modal state after an Online resize rollback or remote geometry update.
pub fn invalidate_cache(world: &mut World) {
    if let Some(mut u) = world.get_resource_mut::<SizeUi>() {
        u.piece = None;
        u.piece_key = None;
        u.ask = None;
    }
}

pub fn state(world: &World) -> Value {
    let Some(u) = world.get_resource::<SizeUi>() else { return Value::Null };
    json!({
        "piece": u.piece.as_ref().map(|p| json!({"lo": p.lo, "hi": p.hi, "z": p.z, "squares": p.ids.len(), "shell": p.shell})),
        "ask": u.ask.as_ref().map(|a| json!({"lo": a.lo, "hi": a.hi, "words": a.words, "count": a.count})),
        "hover": u.hover.map(Side::code),
        "drag": u.drag.as_ref().map(|d| d.side.code()),
        "draft": u.draft.map(|(l, h)| json!({"lo": l, "hi": h})),
    })
}

// ------------------------------------------------------------------------------------------ handles in the view

fn to_screen(world: &mut World, p: [f64; 3]) -> Option<Vec2> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    cam.world_to_viewport(gt, Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))).ok()
}

/// Height of the ground of piece `p` at (x, y), the flat top where it cannot be read.
/// The height of piece `p`'s ground at x, y as sculpted; the flat top where it is not loaded.
pub fn ground_z(world: &World, p: &Piece, x: f64, y: f64) -> f64 {
    let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return p.z[1] };
    for id in &p.ids {
        for &i in t.by_solid.get(id).into_iter().flatten() {
            if let Some(h) = t.patches[i].height_at(x, y, p.z[1]) {
                return h;
            }
        }
    }
    p.z[1]
}

fn grip_at(world: &World, p: &Piece, lo: [f64; 2], hi: [f64; 2], s: Side) -> [f64; 3] {
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let mut q = mid;
    q[s.axis()] = if s.high() { hi[s.axis()] } else { lo[s.axis()] };
    // the height where the old ground is; a side dragged out stands at the old edge's height
    let inx = q[0].clamp(p.lo[0] + 1.0, p.hi[0] - 1.0);
    let iny = q[1].clamp(p.lo[1] + 1.0, p.hi[1] - 1.0);
    [q[0], q[1], ground_z(world, p, inx, iny) + 8.0]
}

fn handles_on(world: &World) -> bool {
    crate::groundsel::selected(world)
        && world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Select | crate::ui::Tool::Move | crate::ui::Tool::Rotate))
        && world.resource::<SizeUi>().ask.is_none()
}

/// One frame of the 3D view while ground is selected: the side handles. True when the mouse was theirs.
/// `raw` is the cursor even over a panel: a handle dragged past the edge of the view keeps going.
pub fn input(world: &mut World, pointer: Option<Vec2>, raw: Option<Vec2>, pressed: bool, down: bool, released: bool, esc: bool) -> bool {
    if !world.contains_resource::<SizeUi>() {
        return false;
    }
    if !handles_on(world) {
        let mut u = world.resource_mut::<SizeUi>();
        u.pts.clear();
        u.hover = None;
        u.drag = None;
        u.draft = None;
        u.raw = None;
        return false;
    }
    let Some(p) = selected_piece(world) else {
        let mut u = world.resource_mut::<SizeUi>();
        u.pts.clear();
        u.hover = None;
        u.drag = None;
        u.draft = None;
        u.raw = None;
        return false;
    };
    let (lo, hi) = world.resource::<SizeUi>().draft.unwrap_or((p.lo, p.hi));
    let zoom = world.get_resource::<crate::ui::UiState>().map_or(1.0, |u| u.zoom.max(0.1));
    // the view's rectangle is kept in window pixels, like the handles' points
    let view = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_rect).map(|r| r.shrink(GRIP * 2.0 * zoom));
    let mut pts = Vec::new();
    let mut at3 = Vec::new();
    for s in Side::ALL {
        // the middle of the side, or the point of it nearest the middle that is in the view
        let mid = grip_at(world, &p, lo, hi, s);
        let b = 1 - s.axis();
        let mut best: Option<(f64, Vec2, [f64; 3])> = None;
        for k in 0..=16 {
            let t = k as f64 / 16.0;
            let mut q = mid;
            q[b] = lo[b] + (hi[b] - lo[b]) * t;
            let Some(v) = to_screen(world, q) else { continue };
            let shown = view.is_none_or(|r| r.contains(egui::pos2(v.x, v.y)));
            let d = (t - 0.5).abs();
            if shown && best.is_none_or(|(bd, _, _)| d < bd) {
                best = Some((d, v, q));
            }
        }
        if let Some((_, v, q)) = best {
            pts.push((s, v));
            at3.push((s, q));
        }
    }
    world.resource_mut::<SizeUi>().pts = pts.clone();
    let drag = world.resource::<SizeUi>().drag.clone();
    if esc && drag.is_some() {
        clear_drag(world);
        return true;
    }
    let Some(d) = drag else {
        let mut hover = None;
        if let Some(c) = pointer {
            let mut best = GRIP * 1.8 * zoom;
            for (s, v) in &pts {
                let dd = v.distance(c);
                if dd < best {
                    best = dd;
                    hover = Some(*s);
                }
            }
        }
        world.resource_mut::<SizeUi>().hover = hover;
        if pressed {
            if let (Some(s), Some(c)) = (hover, pointer) {
                // said at the press, not after a whole drag that would come to nothing
                if crate::collab::client::viewer(world) {
                    crate::collab::client::viewer_refusal(world);
                    return true;
                }
                let base = match capture_drag_base(world) {
                    Ok(b) => b,
                    Err(why) => {
                        crate::ui::modebar::say(world, why, None);
                        return true;
                    }
                };
                let at = at3.iter().find(|x| x.0 == s).map_or_else(|| grip_at(world, &p, p.lo, p.hi, s), |x| x.1);
                world.resource_mut::<SizeUi>().drag = Some(Drag { side: s, start: c, at, lo: p.lo, hi: p.hi, base });
                return true;
            }
        }
        return false;
    };
    // along the side's axis as it shows on screen, by how far the mouse went along it
    if let Some(c) = raw {
        let a = d.side.axis();
        let base = d.at;
        let mut far = base;
        far[a] += TILE;
        if let (Some(s0), Some(s1)) = (to_screen(world, base), to_screen(world, far)) {
            let ax = s1 - s0;
            if ax.length_squared() > 1.0 {
                let units = ((c - d.start).dot(ax) / ax.length_squared() * TILE as f32) as f64;
                let (mut lo, mut hi) = (d.lo, d.hi);
                let raw;
                if d.side.high() {
                    raw = d.hi[a] + units;
                    hi[a] = snap(raw).max(lo[a] + TILE).min(far_limit());
                } else {
                    raw = d.lo[a] + units;
                    lo[a] = snap(raw).min(hi[a] - TILE).max(-far_limit());
                }
                let mut u = world.resource_mut::<SizeUi>();
                u.draft = Some((lo, hi));
                u.raw = Some(raw);
            }
        }
    }
    if released || !down {
        let draft = world.resource::<SizeUi>().draft;
        clear_drag(world);
        if let Some((lo, hi)) = draft.filter(|(l, h)| *l != d.lo || *h != d.hi) {
            world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::GroundSel(crate::groundsel::GroundReq {
                op: "size".into(),
                lo: Some(lo),
                hi: Some(hi),
                drag_base: Some(d.base),
                ..Default::default()
            }));
        }
    }
    true
}

fn far_limit() -> f64 {
    far()
}

/// The outline the ground will have when the mouse is let go.
fn draw_draft(u: Res<SizeUi>, mut g: Gizmos) {
    let (Some((lo, hi)), Some(p)) = (u.draft, &u.piece) else { return };
    let z = p.z[1] + 24.0;
    let v = |x: f64, y: f64| Vec3::from_array(crate::scene::to_bevy32([x as f32, y as f32, z as f32]));
    let col = Color::srgb(1.0, 0.8, 0.3);
    g.linestrip([v(lo[0], lo[1]), v(hi[0], lo[1]), v(hi[0], hi[1]), v(lo[0], hi[1]), v(lo[0], lo[1])], col);
    // the whole-square cuts of what is added, so the step is visible while dragging
    let mut x = lo[0];
    while x <= hi[0] + EPS {
        if x < p.lo[0] - EPS || x > p.hi[0] + EPS {
            g.line(v(x, lo[1]), v(x, hi[1]), col.with_alpha(0.45));
        }
        x += TILE;
    }
    let mut y = lo[1];
    while y <= hi[1] + EPS {
        if y < p.lo[1] - EPS || y > p.hi[1] + EPS {
            g.line(v(lo[0], y), v(hi[0], y), col.with_alpha(0.45));
        }
        y += TILE;
    }
}

fn overlay(mut contexts: EguiContexts, u: Res<SizeUi>, ui: Option<Res<crate::ui::UiState>>) -> Result {
    let Some(st) = ui else { return Ok(()) };
    if u.pts.is_empty() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?;
    let zoom = st.zoom.max(0.1);
    let view = theme::work_rect();
    // under windows and panels, as the block grips are; only the tip of the one under the pointer goes on top
    let grips = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("ground_size_grips"))).with_clip_rect(view);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("ground_size_tip")));
    let dragging = u.drag.as_ref().map(|d| d.side);
    for (s, v) in &u.pts {
        let c = egui::pos2(v.x / zoom, v.y / zoom);
        if !view.contains(c) {
            continue;
        }
        let on = u.hover == Some(*s) || dragging == Some(*s);
        let fill = if on { theme::ACCENT } else { egui::Color32::from_rgb(240, 190, 90) };
        let r = egui::Rect::from_center_size(c, egui::vec2(GRIP * 2.0, GRIP * 2.0));
        grips.rect(r, 3.0, fill, egui::Stroke::new(1.5, egui::Color32::BLACK), egui::StrokeKind::Inside);
        theme::mark(ctx, format!("ground:edge:{}", s.code()), r);
    }
    let Some(p) = &u.piece else { return Ok(()) };
    let (txt, at) = match (dragging, u.hover) {
        (Some(s), _) => {
            let (lo, hi) = u.draft.unwrap_or((p.lo, p.hi));
            let size = format!("{} × {}", metres(hi[0] - lo[0]), metres(hi[1] - lo[1]));
            let was = format!("{} × {}", metres(p.hi[0] - p.lo[0]), metres(p.hi[1] - p.lo[1]));
            let mut t = format!("{size} (было {was})\nОтпустите — край встанет на целый кусок, шаг {}", metres(TILE));
            if let Some(raw) = u.raw {
                let lim = far_limit();
                if raw > lim || raw < -lim {
                    t.push_str("\nДальше нельзя: за ±16 384 движок ломает физику и видимость");
                } else if (hi[s.axis()] - lo[s.axis()] - TILE).abs() < EPS && ((s.high() && raw < lo[s.axis()] + TILE) || (!s.high() && raw > hi[s.axis()] - TILE)) {
                    t.push_str("\nУже нельзя: остался один кусок в ширину");
                }
            }
            (t, u.pts.iter().find(|x| x.0 == s).map(|x| x.1))
        }
        (None, Some(s)) => (crate::cmds::fill("{mouse:drag} — длиннее или короче с этой стороны\nХолмы и краска остаются, новая земля продолжает край"), u.pts.iter().find(|x| x.0 == s).map(|x| x.1)),
        _ => return Ok(()),
    };
    let Some(v) = at else { return Ok(()) };
    let c = egui::pos2(v.x / zoom, v.y / zoom);
    let g = painter.layout(txt, egui::FontId::proportional(13.0), egui::Color32::WHITE, 360.0);
    let rr = egui::Rect::from_min_size(c + egui::vec2(-g.size().x / 2.0 - 6.0, -GRIP - 14.0 - g.size().y), g.size() + egui::vec2(12.0, 8.0));
    let rr = rr.translate(egui::vec2((view.left() + 4.0 - rr.left()).max(0.0) + (view.right() - 4.0 - rr.right()).min(0.0), (view.top() + 4.0 - rr.top()).max(0.0)));
    theme::over_view_box(&painter, rr, 4.0);
    painter.galley(rr.min + egui::vec2(6.0, 4.0), g, egui::Color32::WHITE);
    theme::mark(ctx, "ground:edge:tip", rr);
    Ok(())
}

fn ask_window(mut contexts: EguiContexts, mut u: ResMut<SizeUi>, mut actions: ResMut<crate::actions::Actions>) -> Result {
    let Some(a) = u.ask.clone() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let mut answer: Option<bool> = None;
    egui::Modal::new(egui::Id::new("ground_size_ask")).show(&ctx, |ui| {
        ui.set_max_width(460.0);
        let r = ui.label(egui::RichText::new("Обрезать землю?").strong().size(16.0));
        theme::mark(ui.ctx(), "ground:size:ask:title", r.rect);
        ui.label(format!("Земля станет {}. На земле, которая уйдёт, стоят: {}.", a.size, a.words));
        ui.label(egui::RichText::new("Они уйдут вместе с ней — иначе повиснут в пустоте или окажутся за небом, и карта не соберётся.").color(theme::WARN));
        ui.label(theme::dim(crate::cmds::fill("Вернуть всё: {key:edit.undo} сразу после обрезки.")));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = ui.button(egui::RichText::new(format!("Обрезать и убрать их ({})", a.count)).color(theme::ERROR));
            theme::mark(ui.ctx(), "ground:size:ask:yes", b.rect);
            if b.clicked() {
                answer = Some(true);
            }
            let c = ui.button("Не обрезать");
            theme::mark(ui.ctx(), "ground:size:ask:no", c.rect);
            if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                answer = Some(false);
            }
        });
        theme::mark(ui.ctx(), "ground:size:ask:box", ui.min_rect());
    });
    match answer {
        Some(true) => {
            u.ask = None;
            actions.push(crate::actions::Action::GroundSel(crate::groundsel::GroundReq { op: "size".into(), lo: Some(a.lo), hi: Some(a.hi), drop: true, ..Default::default() }));
        }
        Some(false) => u.ask = None,
        None => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::newmap::{NewMapReq, Spec, vmf_text};

    fn small() -> Doc {
        let t = vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap();
        Doc::from_text("x.vmf".into(), t).unwrap()
    }

    fn apply(d: &mut Doc, p: &Plan) {
        for (id, t, o) in &p.solids {
            match t {
                Some(t) if d.solid(*id).is_some() => d.put_solid(*id, Some(t.clone())).unwrap(),
                Some(t) => d.add_solid(*id, t.clone(), o.clone()).unwrap(),
                None => d.put_solid(*id, None).unwrap(),
            }
        }
        for (id, e) in &p.ents {
            d.put(*id, e.clone()).unwrap();
        }
    }

    #[test]
    fn one_piece_on_a_new_map() {
        let d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let ps = pieces(&f);
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].ids.len(), 64);
        assert_eq!((ps[0].lo, ps[0].hi, ps[0].shell), ([-2048.0, -2048.0], [2048.0, 2048.0], Some(0)));
    }

    #[test]
    fn longer_keeps_heights_and_moves_the_sky() {
        let mut d = small();
        // a hill on the east edge
        let f = bounds::find(&d, &mut InfoCache::new());
        let a = crate::heightmap::area(&d, &f).unwrap();
        let h = crate::heightmap::Heights { w: 2, h: 2, bits: 16, v: vec![0.0, 1.0, 0.0, 1.0], range: None };
        let pl = crate::heightmap::plan(&a, &h);
        let g = crate::heightmap::grid(&a, &pl, &h, 400.0, 0);
        for (id, text, _) in crate::heightmap::solids(&mut d, &a, &pl, &g).unwrap() {
            match text {
                Some(t) => d.add_solid(id, t, SolidOwner::World).unwrap(),
                None => d.put_solid(id, None).unwrap(),
            }
        }
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = pieces(&f).remove(0);
        let kept: Vec<(u64, String)> = p.ids.iter().map(|id| (*id, d.solid(*id).unwrap().to_string())).collect();
        let pl = plan(&mut d, &f, &p, [-2048.0, -2048.0], [3000.0, 2048.0]);
        assert_eq!((pl.lo, pl.hi), ([-2048.0, -2048.0], [3072.0, 2048.0]));
        assert_eq!((pl.added.len(), pl.removed), (16, 0));
        assert!(pl.things.is_empty());
        assert_eq!(pl.sky.map(|s| s.1[0]), Some(3072.0));
        apply(&mut d, &pl);
        // the old squares are untouched, the new ones carry the east edge up
        for (id, t) in &kept {
            assert_eq!(d.solid(*id), Some(t.as_str()));
        }
        for id in &pl.added {
            for patch in crate::terrain::patches_of(*id, d.solid(*id).unwrap()) {
                for q in &patch.pos {
                    assert!((q[2] - 400.0).abs() < 0.2, "{q:?}");
                }
            }
        }
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 1);
        assert_eq!(f.shell.as_ref().map(|s| (s.lo[0], s.hi[0])), Some((-2048.0, 3072.0)));
        assert_eq!(pieces(&f).len(), 1);
    }

    #[test]
    fn a_cut_tier_keeps_its_crossing_apart() {
        use crate::groundadd::{Place, Want, link_plan, plan_ids};
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let base = pieces(&f).remove(0);
        let w = Want { place: Place::Below, n: [3, 1], rise: 0.0, at: None, material: "NATURE/ROCKFLOOR001A".into(), alpha: 0.0 };
        let p = plan_ids(&mut d, &f, Some(&base), &w).unwrap();
        for (id, t, o) in &p.solids {
            d.add_solid(*id, t.clone().unwrap(), o.clone()).unwrap();
        }
        for (id, e) in &p.ents {
            d.put(*id, e.clone()).unwrap();
        }
        let f = bounds::find(&d, &mut InfoCache::new());
        let ps = pieces(&f);
        let low = ps.iter().find(|q| q.ids.len() == 3).unwrap().clone();
        let (ents, solids) = link_plan(&mut d, &ps[0], &low, &|q: &Piece, _, _| q.z[1]);
        for (id, t, o) in solids {
            d.add_solid(id, t.unwrap(), o).unwrap();
        }
        for (id, e) in ents {
            d.put(id, e).unwrap();
        }
        // only the western square stays: the arrival that stood in the middle moves, not into the zone
        let f = bounds::find(&d, &mut InfoCache::new());
        let low = pieces(&f).into_iter().find(|q| q.ids.len() == 3).unwrap();
        let pl = plan(&mut d, &f, &low, low.lo, [low.lo[0] + TILE, low.hi[1]]);
        assert!(pl.refuse.is_none(), "{:?}", pl.refuse);
        apply(&mut d, &pl);
        let f = bounds::find(&d, &mut InfoCache::new());
        let low = pieces(&f).into_iter().find(|q| q.ids.len() == 1).unwrap();
        let zone = f.items.iter().find(|i| i.solid && is_crossing(&d, i.id) && i.hi[2] < 0.0).expect("the zone stays");
        assert!(zone.lo[0] >= low.lo[0] && zone.hi[0] <= low.hi[0]);
        let dests: Vec<[f64; 3]> = d.points().filter(|(_, e)| e.class() == "info_teleport_destination").filter_map(|(_, e)| e.vec3("origin")).map(|o| o.map(f64::from)).filter(|o| o[2] < 0.0).collect();
        assert!(!dests.is_empty());
        for o in dests {
            assert!(o[0] > low.lo[0] && o[0] < low.hi[0] && o[1] > low.lo[1] && o[1] < low.hi[1], "{o:?}");
            let inside = o[0] >= zone.lo[0] - 32.0 && o[0] <= zone.hi[0] + 32.0 && o[1] >= zone.lo[1] - 32.0 && o[1] <= zone.hi[1] + 32.0;
            assert!(!inside, "{o:?} in {zone:?}");
        }
    }

    #[test]
    fn shorter_names_what_stands_there() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = pieces(&f).remove(0);
        // the spawn at 0 0 8 is inside a column that goes
        let pl = plan(&mut d, &f, &p, [512.0, -2048.0], [2048.0, 2048.0]);
        assert_eq!(pl.removed, 40);
        assert!(pl.things.iter().any(|t| !t.solid && d.get(t.id).is_some_and(|e| e.class() == "info_player_start")), "{:?}", pl.things);
        let (list, _) = things_words(&d, &pl.things);
        assert!(!list.is_empty());
        // the sun and fog stand high over the middle too: everything over the cut goes or the sky would leak
        let mut pl = pl;
        drop_things(&d, &mut pl);
        apply(&mut d, &pl);
        let f = bounds::find(&d, &mut InfoCache::new());
        let s = f.shell.unwrap();
        assert_eq!((s.lo[0], s.hi[0]), (512.0, 2048.0));
        assert!(d.points().all(|(_, e)| e.vec3("origin").is_none_or(|o| (o[0] as f64) >= 512.0)));
    }

    #[test]
    fn size_stays_inside_the_engine() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = pieces(&f).remove(0);
        let pl = plan(&mut d, &f, &p, [-40000.0, -2048.0], [2048.0, 2048.0]);
        assert_eq!(pl.lo[0], -15872.0);
        assert!(pl.note.is_some());
        let pl = plan(&mut d, &f, &p, [2048.0, -2048.0], [2048.0, 2048.0]);
        assert_eq!(pl.hi[0] - pl.lo[0], TILE, "one square at least");
    }

    #[test]
    fn two_shells_are_two_tiers() {
        let mut t = vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap();
        // a second box of the same map 8192 lower: its slabs and ground squares moved down
        let d0 = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        let f0 = bounds::find(&d0, &mut InfoCache::new());
        let mut extra = String::new();
        let mut next = 100_000u64;
        for (a, z, mat) in crate::app::newmap::shell_boxes([-2048.0, -2048.0, -8256.0], [2048.0, 2048.0, -5120.0]) {
            let sides: Vec<u64> = (0..6).map(|k| next + 1 + k).collect();
            extra.push_str(&crate::water::box_text(next, &sides, a, z, mat, "\r\n").replace("TOOLS/TOOLSNODRAW", mat));
            next += 10;
        }
        for tl in f0.tiles.iter().take(4) {
            let sides: Vec<u64> = (0..6).map(|k| next + 1 + k).collect();
            let b = crate::water::box_text(next, &sides, [tl.lo[0], tl.lo[1], -8256.0], [tl.hi[0], tl.hi[1], -8192.0], "NATURE/ROCKFLOOR001A", "\r\n");
            extra.push_str(&crate::disp_make::with_disp_rows(&b, 0, 3, None).unwrap());
            next += 10;
        }
        let at = t.find("}\r\nentity").unwrap();
        t.insert_str(at, &extra);
        let d = Doc::from_text("x.vmf".into(), t).unwrap();
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 2);
        let ps = pieces(&f);
        assert_eq!(ps.len(), 2);
        let low = ps.iter().find(|p| p.z[1] < -1000.0).unwrap();
        assert_eq!(low.ids.len(), 4);
        assert_ne!(low.shell, ps.iter().find(|p| p.z[1] > -1000.0).unwrap().shell);
        // «Границы мира» only touch the main box's squares
        assert_eq!(bounds::tiles_of(&f, f.shell.as_ref().unwrap()).len(), 64);
    }

    #[test]
    fn strict_plan_preview_respects_lease_crossover_and_never_leaks_ids() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = pieces(&f).remove(0);
        // Growing east by 1 column adds 8 tiles = 56 ids.
        let want_lo = p.lo;
        let want_hi = [p.hi[0] + TILE, p.hi[1]];
        assert_eq!(count_new_tiles(&f, &p, want_lo, want_hi), 8);

        // Lease of 20 ids (< 56): strict preview refuses and leaves live doc ids completely untouched.
        d.give_lease(50_000, 50_020);
        let (pl, _ids) = plan_with_preview(&d, &f, &p, want_lo, want_hi, true);
        assert!(pl.refuse.is_some(), "expected refusal on insufficient lease");
        assert_eq!(d.lease_capacity(), 20);
        assert_eq!(d.peek_id(), 50_000);

        // Add next lease of 36 ids (20 + 36 = 56 exact): succeeds across lease -> lease_next boundary.
        d.give_lease(60_000, 60_036);
        assert_eq!(d.lease_capacity(), 56);
        let (pl, ids) = plan_with_preview(&d, &f, &p, want_lo, want_hi, true);
        assert!(pl.refuse.is_none(), "{:?}", pl.refuse);
        assert_eq!(pl.added.len(), 8);
        // Every brush and side id of added tiles lies strictly inside the two leases and is unique.
        let mut all_ids = HashSet::new();
        for (sid, text, _) in &pl.solids {
            if pl.added.contains(sid) {
                let t = text.as_deref().unwrap();
                for id in crate::doc::text_ids(t) {
                    assert!((50_000..50_020).contains(&id) || (60_000..60_036).contains(&id), "id {id} outside leases");
                    assert!(all_ids.insert(id), "duplicate id {id}");
                }
            }
        }
        assert_eq!(all_ids.len(), 56);
        // Live doc untouched until commit.
        assert_eq!(d.lease_capacity(), 56);
        d.commit_id_preview(ids);
        assert_eq!(d.lease_capacity(), 0);
        assert!(!d.has_lease_next());
    }

    #[test]
    fn realistic_strip_grow_and_shrink_preserves_sculpted_and_painted_tile() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = pieces(&f).remove(0);
        // Pick a surviving interior tile and modify both height (distances) and paint (alphas).
        let target_id = p.tiles.iter().find(|t| t.lo[0] == -512.0 && t.lo[1] == -512.0).unwrap().id;
        let orig_text = d.solid(target_id).unwrap().to_string();
        let sculpted = orig_text
            .replacen("\"row0\" \"0 0 0 0 0 0 0 0 0\"", "\"row0\" \"64 48 32 16 0 0 0 0 0\"", 1)
            .replacen("\"row1\" \"0 0 0 0 0 0 0 0 0\"", "\"row1\" \"180 120 60 0 0 0 0 0 0\"", 1);
        assert_ne!(sculpted, orig_text);
        d.put_solid(target_id, Some(sculpted.clone())).unwrap();

        // Grow east by 2 columns (16 tiles = 112 ids, realistic multi-tile strip).
        let f1 = bounds::find(&d, &mut InfoCache::new());
        let p1 = pieces(&f1).remove(0);
        let (pl_grow, ids_grow) = plan_with_preview(&d, &f1, &p1, p1.lo, [p1.hi[0] + 2.0 * TILE, p1.hi[1]], false);
        assert!(pl_grow.refuse.is_none(), "{:?}", pl_grow.refuse);
        assert_eq!(pl_grow.added.len(), 16);
        assert_eq!(pl_grow.sky.map(|s| s.1[0]), Some(p1.hi[0] + 2.0 * TILE));
        apply(&mut d, &pl_grow);
        d.commit_id_preview(ids_grow);
        assert_eq!(d.solid(target_id), Some(sculpted.as_str()), "surviving tile keeps exact sculpt and paint on grow");

        // Shrink back by those 2 east columns.
        let f2 = bounds::find(&d, &mut InfoCache::new());
        let p2 = pieces(&f2).remove(0);
        assert_eq!(p2.ids.len(), 80);
        let (pl_shrink, ids_shrink) = plan_with_preview(&d, &f2, &p2, p1.lo, p1.hi, false);
        assert!(pl_shrink.refuse.is_none(), "{:?}", pl_shrink.refuse);
        assert_eq!(pl_shrink.removed, 16);
        assert!(pl_shrink.things.is_empty());
        assert_eq!(pl_shrink.sky.map(|s| s.1[0]), Some(p1.hi[0]));
        apply(&mut d, &pl_shrink);
        d.commit_id_preview(ids_shrink);
        assert_eq!(d.solid(target_id), Some(sculpted.as_str()), "surviving tile keeps exact sculpt and paint on shrink");
        let f3 = bounds::find(&d, &mut InfoCache::new());
        let p3 = pieces(&f3).remove(0);
        assert_eq!((p3.lo, p3.hi, p3.ids.len()), (p1.lo, p1.hi, 64));
    }
}
