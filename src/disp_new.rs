//! «Новый рельеф»: a rectangle dragged on the ground becomes new terrain, squares of at most 512 of the chosen
//! density, each a world brush whose top is a displacement and whose other sides are nodraw. The border takes the
//! height of the ground just outside it, the inside is blended from the border (a Coons patch), so the new land
//! starts out level with what is around it and is then shaped with the «Рельеф» brush.
//!
//! Over ground that is already there it asks first and then gives that ground the same new shape: the vertices inside
//! the rectangle move to the blend of its border, nothing is added, the paint stays.

use std::collections::{BTreeSet, HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{json, Value};

use crate::actions::{Action, ActionResult, Actions};
use crate::brushes::Brushes;
use crate::disp_make::{DispReq, DispUi, TILE};
use crate::doc::SolidOwner;
use crate::editor::{self, Editor, ViewState};
use crate::scene::{to_bevy32, to_source};
use crate::ui::theme;

const MIN_SIDE: f64 = 64.0;
const DEPTH: f64 = 64.0;
/// Ground farther than this above or below the drag start is not the border's ground.
const REACH: f64 = 1024.0;
/// The same when the drag starts on a block, a roof or over nothing: new land there keeps the drag's height and
/// neither replaces nor follows the ground below.
const NEAR: f64 = 32.0;

/// How far up or down from a drag started at `s` ground still counts as the ground drawn on.
fn reach_at(world: &World, s: [f64; 3]) -> f64 {
    let on_ground = world.get_resource::<crate::terrain::Terrain>().and_then(|t| t.height_at(s[0], s[1], s[2] + 8.0)).is_some_and(|z| (z - s[2]).abs() <= 8.0);
    if on_ground { REACH } else { NEAR }
}

pub const OUTSIDE_SKY: &str = "Здесь за небом карты: новая земля оказалась бы снаружи, и карта не соберётся. Землю рядом с этой или отдельно кладёт «Добавить землю…» (на карточке земли или по {mouse:right} на земле) — небо вокруг неё вырастет само.";

/// Why the rectangle cannot become ground spanning heights `zlo..zhi` (its backing brush included): some of it is
/// outside every sky box the editor reads. A map whose sky the editor does not read is not judged.
fn outside_sky(world: &World, r: [f64; 4], zlo: f64, zhi: f64) -> Option<String> {
    let f = crate::bounds::find(&world.resource::<Editor>().doc, &mut crate::bounds::InfoCache::new());
    if f.shells.is_empty() {
        return None;
    }
    let inside = f.shells.iter().any(|s| r[0] >= s.lo[0] - 0.5 && r[2] <= s.hi[0] + 0.5 && r[1] >= s.lo[1] - 0.5 && r[3] <= s.hi[1] + 0.5 && zlo >= s.lo[2] - 0.5 && zhi <= s.hi[2] + 0.5);
    (!inside).then(|| crate::cmds::fill(OUTSIDE_SKY))
}

/// The engine's coordinate limit: a cursor ray that meets the drag plane past it is near the horizon, not a place.
const WORLD_LIMIT: f64 = 16384.0;
/// GMod's dispinfo limit, as in limits.rs.
const DISP_LIMIT: usize = 16_384;

#[derive(Resource, Default)]
pub struct TerrainDraw {
    pub armed: bool,
    pub start: Option<[f64; 3]>,
    pub cur: Option<[f64; 3]>,
    pub last: Option<String>,
    /// The rectangle being dragged, on the grid as it will be made.
    pub rect: Option<[f64; 4]>,
    /// Terrain surfaces in the map now, for the count shown while dragging.
    pub patches: usize,
    /// Parts of the rectangle that already have terrain at the drag height, shown red.
    pub overlap: Vec<[f64; 4]>,
    /// Released over ground: the question whether to give it the new shape.
    pub ask: Option<Ask>,
    /// Height of the last point the cursor met: off the ground the drag goes on in its plane.
    pub level: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub struct Ask {
    pub rect: [f64; 4],
    pub at: f64,
    /// The height window of the drag that asked: the answer reshapes the same ground the question showed.
    pub reach: f64,
    /// Some of the rectangle has no ground under it: nothing appears there.
    pub partly_empty: bool,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct DrawGizmo;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(DrawGizmo, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<TerrainDraw>().add_systems(Update, preview);
}

/// Squares along one side: cut points, at most TILE apart, on whole units.
fn cuts(lo: f64, hi: f64) -> Vec<f64> {
    let n = ((hi - lo) / TILE - 1e-6).ceil().max(1.0) as usize;
    (0..=n).map(|i| if i == n { hi } else { (lo + (hi - lo) * i as f64 / n as f64).round() }).collect()
}

fn snapped(world: &World, r: [f64; 4], reach: f64) -> [f64; 4] {
    let v = world.resource::<ViewState>();
    let st = if v.snap { v.block_grid() as f64 } else { 1.0 };
    let q = |x: f64| (x / st).round() * st;
    let g = [q(r[0].min(r[2])), q(r[1].min(r[3])), q(r[0].max(r[2])), q(r[1].max(r[3]))];
    edge_snap(world, g, reach)
}

/// How near a side drawn through the control port must come to the edge of ground beside it to go onto it.
const EDGE_SNAP: f64 = 64.0;

/// How near a side drawn by hand must come to the edge of ground beside it: a few pixels where it is drawn,
/// none with Ctrl or with «Прилипать к соседним» off.
fn hand_reach(world: &World, at: [f64; 3]) -> f64 {
    let ctrl = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight));
    if !crate::stick::on(world, ctrl) {
        return 0.0;
    }
    let p = Vec3::from_array(crate::scene::to_bevy32([at[0] as f32, at[1] as f32, at[2] as f32]));
    crate::stick::reach_in(world, p).unwrap_or(0.0)
}

/// A side of the rectangle within `reach` of the edge of ground beside it goes onto that edge: the new border then
/// lies on the neighbour's border and takes its heights, with no strip of nothing between them.
fn edge_snap(world: &World, r: [f64; 4], reach: f64) -> [f64; 4] {
    let Some(t) = world.get_resource::<crate::terrain::Terrain>().filter(|_| reach > 0.0) else { return r };
    let mut out = r;
    let mut caught = Vec::new();
    // (side index, axis, the other axis' span)
    for (i, axis) in [(0usize, 0usize), (2, 0), (1, 1), (3, 1)] {
        let o = 1 - axis;
        let (lo, hi) = (r[o], r[o + 2]);
        let mut best: Option<(f64, [f64; 3], [f64; 3])> = None;
        for p in &t.patches {
            if p.normal[2] < 0.5 || p.hi[o] <= lo + 1.0 || p.lo[o] >= hi - 1.0 {
                continue;
            }
            for e in [p.lo[axis], p.hi[axis]] {
                let d = (e - r[i]).abs();
                if d <= reach && best.is_none_or(|b| d < (b.0 - r[i]).abs()) {
                    best = Some((e, p.lo, p.hi));
                }
            }
        }
        if let Some((e, lo, hi)) = best {
            out[i] = e.round();
            caught.push(crate::stick::Catch { axis, at: out[i], how: crate::stick::How::Flush, lo, hi });
        }
    }
    if out[2] - out[0] < MIN_SIDE || out[3] - out[1] < MIN_SIDE {
        return r;
    }
    let z = caught.first().map_or(0.0, |c| c.hi[2]);
    crate::stick::show(caught, [out[0], out[1], z], [out[2], out[3], z]);
    out
}

/// Parts of `r` where terrain already lies within REACH of `at`, one rectangle per patch. Sharing only an edge with
/// a neighbour is not overlap.
pub fn overlap(world: &World, r: [f64; 4], at: f64, reach: f64) -> Vec<[f64; 4]> {
    let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return vec![] };
    let mut out = Vec::new();
    for p in &t.patches {
        let o = [r[0].max(p.lo[0]), r[1].max(p.lo[1]), r[2].min(p.hi[0]), r[3].min(p.hi[1])];
        if o[2] - o[0] < 1.0 || o[3] - o[1] < 1.0 || p.hi[2] < at - reach || p.lo[2] > at + reach || p.normal[2] < 0.5 {
            continue;
        }
        // the box can overlap where the surface does not (a slanted patch); ask the surface itself. Only the
        // uppermost terrain there counts: a cave floor or ceiling under a hole is not ground to sculpt.
        let near = (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).any(|(i, j)| {
            let (x, y) = (o[0] + (o[2] - o[0]) * (0.1 + 0.2 * i as f64), o[1] + (o[3] - o[1]) * (0.1 + 0.2 * j as f64));
            let Some(z) = p.height_at(x, y, at + reach).filter(|z| (z - at).abs() <= reach) else { return false };
            t.height_at(x, y, at + reach).is_none_or(|top| top <= z + 0.5)
        });
        if near {
            out.push(o);
        }
    }
    out
}

pub const OVERLAP: &str = "здесь уже есть земля";

/// New terrain surfaces on top of `have` must stay within GMod's limit; shared by every tool that makes terrain.
pub fn budget(have: usize, adding: usize) -> Result<(), String> {
    if have + adding > DISP_LIMIT {
        return Err(format!("столько рельефа карта не вместит: предел GMod — {DISP_LIMIT} участков, сейчас {have}, добавилось бы {adding}"));
    }
    Ok(())
}

/// How many squares a rectangle makes.
pub fn count(r: [f64; 4]) -> usize {
    (cuts(r[0], r[2]).len() - 1) * (cuts(r[1], r[3]).len() - 1)
}

/// The material most of the terrain just outside the rectangle has, else the terrain under its middle, else the one
/// most terrain of the map has.
fn ground_material(world: &World, r: [f64; 4], z: f64) -> String {
    let [x0, y0, x1, y1] = r;
    let ed = world.resource::<Editor>();
    let side_mat = |sid: u64, side: usize| {
        let t = ed.doc.solid(sid)?;
        let lines: Vec<&str> = t.lines().collect();
        crate::disp_make::side_spans(&lines).get(side).map(|s| s.material.clone())
    };
    let mut n: std::collections::HashMap<String, usize> = Default::default();
    for k in 0..=4 {
        let f = k as f64 / 4.0;
        let (x, y) = (x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        for p in [[x, y0 - 16.0], [x, y1 + 16.0], [x0 - 16.0, y], [x1 + 16.0, y]] {
            // only ground near the drag height: not a cave floor far below
            if let Some((sid, side, _)) = crate::disp_make::pick(world, [p[0], p[1], z + REACH], [0.0, 0.0, -1.0]).filter(|h| h.2 <= 2.0 * REACH) {
                if let Some(m) = side_mat(sid, side) {
                    *n.entry(m).or_default() += 1;
                }
            }
        }
    }
    if let Some((m, _)) = n.iter().max_by_key(|(_, k)| **k) {
        return m.clone();
    }
    if let Some((sid, side, _)) = crate::disp_make::pick(world, [(x0 + x1) / 2.0, (y0 + y1) / 2.0, z + REACH], [0.0, 0.0, -1.0]) {
        if let Some(m) = side_mat(sid, side) {
            return m;
        }
    }
    n.clear();
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        for p in t.patches.iter().take(400) {
            if let Some(m) = side_mat(p.solid, p.side) {
                *n.entry(m).or_default() += 1;
            }
        }
    }
    n.into_iter().max_by_key(|(_, k)| *k).map_or_else(|| "NATURE/BLENDGRASSGRAVEL001A".to_string(), |(m, _)| m)
}

/// Ground height on the rectangle's border at (x, y): the terrain on the line itself, else just outside it on the
/// side (ox, oy), else the drag height.
fn border_fn(world: &World, at: f64, reach: f64) -> impl Fn(f64, f64, f64, f64) -> f64 + '_ {
    let b = world.resource::<Brushes>();
    let t = world.get_resource::<crate::terrain::Terrain>();
    let skip: HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    move |x: f64, y: f64, ox: f64, oy: f64| -> f64 {
        // terrain on the border line itself: exact, so the new edge lies on the neighbour's edge
        if let Some(z) = t.and_then(|t| t.height_at(x, y, at)).filter(|z| (z - at).abs() <= reach) {
            return z;
        }
        // else just outside the border (a brush, or no terrain there)
        for (dx, dy) in [(ox, oy), (-ox, -oy)] {
            if let Some(z) = crate::water::ground_top(b, x + dx, y + dy, at + reach, &skip).filter(|z| (z - at).abs() <= reach) {
                return z;
            }
        }
        at
    }
}

/// Linear in a sampled profile.
fn along_profile(xs: &[f64], v: &[f64], x: f64) -> f64 {
    let k = xs.partition_point(|&a| a <= x).clamp(1, xs.len() - 1);
    let (a, b) = (xs[k - 1], xs[k]);
    let f = if b > a { ((x - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 };
    v[k - 1] + (v[k] - v[k - 1]) * f
}

/// The Coons patch of the rectangle's border, for any point inside: what new land there would start as.
fn coons(world: &World, r: [f64; 4], at: f64, reach: f64) -> impl Fn(f64, f64) -> f64 + use<> {
    let [x0, y0, x1, y1] = r;
    let ground = border_fn(world, at, reach);
    let fine = |lo: f64, hi: f64| -> Vec<f64> {
        let n = ((hi - lo) / 8.0).ceil().max(1.0) as usize;
        (0..=n).map(|i| lo + (hi - lo) * i as f64 / n as f64).collect()
    };
    let (xs, ys) = (fine(x0, x1), fine(y0, y1));
    let e = 0.25;
    let south: Vec<f64> = xs.iter().map(|&x| ground(x, y0, 0.0, -e)).collect();
    let north: Vec<f64> = xs.iter().map(|&x| ground(x, y1, 0.0, e)).collect();
    let west: Vec<f64> = ys.iter().map(|&y| ground(x0, y, -e, 0.0)).collect();
    let east: Vec<f64> = ys.iter().map(|&y| ground(x1, y, e, 0.0)).collect();
    let (s0, s1, n0, n1) = (south[0], *south.last().unwrap(), north[0], *north.last().unwrap());
    move |x: f64, y: f64| {
        let (u, v) = (((x - x0) / (x1 - x0)).clamp(0.0, 1.0), ((y - y0) / (y1 - y0)).clamp(0.0, 1.0));
        (1.0 - v) * along_profile(&xs, &south, x) + v * along_profile(&xs, &north, x) + (1.0 - u) * along_profile(&ys, &west, y) + u * along_profile(&ys, &east, y)
            - ((1.0 - u) * (1.0 - v) * s0 + u * (1.0 - v) * s1 + (1.0 - u) * v * n0 + u * v * n1)
    }
}

/// Whether some of the rectangle has no ground near the drag height under it.
fn partly_empty(world: &World, r: [f64; 4], at: f64, reach: f64) -> bool {
    let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return true };
    (0..9).flat_map(|i| (0..9).map(move |j| (i, j))).any(|(i, j)| {
        let (x, y) = (r[0] + (r[2] - r[0]) * (0.05 + 0.1125 * i as f64), r[1] + (r[3] - r[1]) * (0.05 + 0.1125 * j as f64));
        t.height_at(x, y, at).is_none_or(|z| (z - at).abs() > reach)
    })
}

/// The ground already inside `r` takes the shape new land would have there. Vertices on the border stay, so the
/// edge meets the ground around it; only the uppermost ground near the drag height moves. One undo step.
fn refit(world: &mut World, r: [f64; 4], at: f64, reach: f64) -> ActionResult {
    let h = coons(world, r, at, reach);
    let mut before: HashMap<usize, Vec<crate::brush::V3>> = HashMap::new();
    let mut moved = 0usize;
    let inside = |v: &crate::brush::V3| v[0] > r[0] + 0.5 && v[0] < r[2] - 0.5 && v[1] > r[1] + 0.5 && v[1] < r[3] - 0.5;
    let touched = world.resource_scope(|_, mut t: Mut<crate::terrain::Terrain>| {
        let list: Vec<usize> = (0..t.patches.len())
            .filter(|&i| {
                let p = &t.patches[i];
                p.normal[2] >= 0.5 && p.hi[0] > r[0] && p.lo[0] < r[2] && p.hi[1] > r[1] && p.lo[1] < r[3] && p.hi[2] >= at - reach && p.lo[2] <= at + reach
            })
            .collect();
        // every goal from the ground as it is: a vertex moved first would cover its twin on the next patch
        let mut all: Vec<(usize, Vec<(usize, f64)>)> = Vec::new();
        for &pi in &list {
            let goals: Vec<(usize, f64)> = t.patches[pi]
                .pos
                .iter()
                .enumerate()
                .filter(|(_, v)| inside(v) && (v[2] - at).abs() <= reach)
                // a cave floor under a hole in the ground is not this ground
                .filter(|(_, v)| t.height_at(v[0], v[1], at + reach).is_none_or(|top| top <= v[2] + 0.5))
                .filter_map(|(k, v)| {
                    let z = h(v[0], v[1]);
                    ((z - v[2]).abs() > 1e-6).then_some((k, z))
                })
                .collect();
            if !goals.is_empty() {
                all.push((pi, goals));
            }
        }
        let mut changed = BTreeSet::new();
        for (pi, goals) in all {
            before.insert(pi, t.patches[pi].pos.clone());
            for (k, z) in goals {
                t.patches[pi].set_z(k, z);
                moved += 1;
            }
            changed.insert(pi);
        }
        if changed.is_empty() {
            return changed;
        }
        t.close_seams(&changed)
    });
    if touched.is_empty() {
        return Err("здесь земля и так такой формы".into());
    }
    let id = Some(crate::tools::seed_now());
    crate::sculpt::write_as(world, &touched, id, "Новый рельеф");
    if world.resource::<crate::ui::UiState>().terrain.follow {
        crate::sculpt::follow_ground(world, &before, id, "Новый рельеф");
    }
    Ok(json!({"replaced": moved, "patches": touched.len(), "rect": r}))
}

/// `rect` starts at the corner the drag started on, unless `reach` is given (the height window the drag had);
/// `snap` is how near a side goes onto the edge of ground beside it. `replace` only reshapes ground already there.
fn create(world: &mut World, rect: [f64; 4], at: f64, replace: bool, snap: f64, reach: Option<f64>) -> ActionResult {
    let reach = reach.unwrap_or_else(|| reach_at(world, [rect[0], rect[1], at]));
    let [x0, y0, x1, y1] = snapped(world, rect, snap);
    if x1 - x0 < MIN_SIDE || y1 - y0 < MIN_SIDE {
        let m = crate::app::newmap::metres(MIN_SIDE);
        return Err(format!("Слишком маленький прямоугольник: нужно хотя бы {m} × {m}."));
    }
    if (x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs())) > WORLD_LIMIT {
        return Err(crate::cmds::fill(OUTSIDE_SKY));
    }
    if !overlap(world, [x0, y0, x1, y1], at, reach).is_empty() {
        if !replace {
            return Err(OVERLAP.into());
        }
        return refit(world, [x0, y0, x1, y1], at, reach);
    }
    if replace {
        return Err("Земли здесь больше нет — заменять нечего. Протяните прямоугольник заново.".into());
    }
    let power = world.resource::<DispUi>().power;
    let seg = 1usize << power;
    let (cx, cy) = (cuts(x0, x1), cuts(y0, y1));
    let (nx, ny) = ((cx.len() - 1) * seg, (cy.len() - 1) * seg);
    budget(world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.patches.len()), count([x0, y0, x1, y1]))?;
    // every vertex column / row of the whole rectangle, square by square
    let along = |c: &[f64]| -> Vec<f64> {
        let mut v = Vec::new();
        for w in c.windows(2) {
            for k in 0..seg {
                v.push(w[0] + (w[1] - w[0]) * k as f64 / seg as f64);
            }
        }
        v.push(*c.last().unwrap());
        v
    };
    let (xs, ys) = (along(&cx), along(&cy));
    let ground = border_fn(world, at, reach);
    let e = 0.25;
    let south: Vec<f64> = xs.iter().map(|&x| ground(x, y0, 0.0, -e)).collect();
    let north: Vec<f64> = xs.iter().map(|&x| ground(x, y1, 0.0, e)).collect();
    let west: Vec<f64> = ys.iter().map(|&y| ground(x0, y, -e, 0.0)).collect();
    let east: Vec<f64> = ys.iter().map(|&y| ground(x1, y, e, 0.0)).collect();
    drop(ground);
    let h = |i: usize, j: usize| -> f64 {
        let (u, v) = ((xs[i] - x0) / (x1 - x0), (ys[j] - y0) / (y1 - y0));
        (1.0 - v) * south[i] + v * north[i] + (1.0 - u) * west[j] + u * east[j]
            - ((1.0 - u) * (1.0 - v) * south[0] + u * (1.0 - v) * south[nx] + (1.0 - u) * v * north[0] + u * v * north[nx])
    };
    let (mut low, mut high) = (f64::MAX, f64::MIN);
    for i in 0..=nx {
        for j in 0..=ny {
            low = low.min(h(i, j));
            high = high.max(h(i, j));
        }
    }
    let top = low.floor();
    if let Some(why) = outside_sky(world, [x0, y0, x1, y1], top - DEPTH, high) {
        return Err(why);
    }
    let mat = ground_material(world, [x0, y0, x1, y1], at);
    let mut solids = Vec::new();
    for (a, wx) in cx.windows(2).enumerate() {
        for (bq, wy) in cy.windows(2).enumerate() {
            let rows: Vec<Vec<f64>> = (0..=seg).map(|r| (0..=seg).map(|c| (h(a * seg + c, bq * seg + r) - top) * 1000.0).map(|d| d.round() / 1000.0).collect()).collect();
            let (sid, text) = {
                let mut ed = world.resource_mut::<Editor>();
                let sid = ed.doc.alloc_id();
                let side_ids: Vec<u64> = (0..6).map(|_| ed.doc.alloc_id()).collect();
                let nl = ed.doc.line_break();
                (sid, crate::water::box_text(sid, &side_ids, [wx[0], wy[0], top - DEPTH], [wx[1], wy[1], top], &mat, nl))
            };
            let text = crate::disp_make::with_disp_rows(&text, 0, power, Some(&rows))?;
            solids.push((sid, Some(text), SolidOwner::World));
        }
    }
    let ids: Vec<u64> = solids.iter().map(|s| s.0).collect();
    editor::apply_mixed(world, "Новый рельеф", vec![], solids)?;
    world.resource_mut::<crate::faces::FaceSel>().faces = ids.iter().map(|id| (*id, 0)).collect();
    world.resource_mut::<TerrainDraw>().last = Some(format!("{}", ids[0]));
    Ok(json!({"created": ids, "rect": [x0, y0, x1, y1], "power": power, "top": top, "material": mat,
              "border": {"south": south, "north": north, "west": west, "east": east}}))
}

pub fn op(world: &mut World, r: &DispReq) -> ActionResult {
    match r.op.as_str() {
        "draw" => {
            let on = r.on.unwrap_or(true);
            let n = world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.patches.len());
            let mut d = world.resource_mut::<TerrainDraw>();
            d.armed = on;
            d.start = None;
            d.cur = None;
            d.rect = None;
            d.overlap.clear();
            d.ask = None;
            d.patches = n;
            if on {
                d.last = None;
            }
            Ok(state(&d))
        }
        "new" | "replace" => {
            let rect = r.rect.ok_or("rect")?;
            let at = r.at.ok_or("at: the height the drag started on")?;
            // a replacement confirms the rectangle the question showed, already snapped
            let asked = if r.op == "replace" { world.resource::<TerrainDraw>().ask.filter(|a| a.rect == rect && a.at == at).map(|a| a.reach) } else { None };
            let res = create(world, rect, at, r.op == "replace", if r.op == "replace" { 0.0 } else { EDGE_SNAP }, asked);
            if r.op == "replace" {
                let mut d = world.resource_mut::<TerrainDraw>();
                d.ask = None;
                match &res {
                    Ok(_) => {
                        d.armed = false;
                        d.rect = None;
                        d.overlap.clear();
                        d.last = Some("заменено".into());
                    }
                    Err(e) => d.last = Some(e.clone()),
                }
            }
            res
        }
        o => Err(format!("unknown disp op {o}")),
    }
}

pub fn state(d: &TerrainDraw) -> Value {
    json!({"drawing": d.armed, "start": d.start, "cur": d.cur, "last": d.last, "rect": d.rect, "overlap": d.overlap,
           "ask": d.ask.map(|a| json!({"rect": a.rect, "at": a.at, "partly_empty": a.partly_empty}))})
}

pub fn report(world: &World) -> Value {
    world.get_resource::<TerrainDraw>().map_or(Value::Null, state)
}

/// Input while «Новый рельеф» is armed; true when it took the input from the active tool.
pub fn viewport(world: &mut World, ray: Option<Ray3d>, over_ui: bool, pressed: bool, just_pressed: bool) -> bool {
    if !world.get_resource::<TerrainDraw>().is_some_and(|d| d.armed) {
        return false;
    }
    let hit = match (ray, over_ui) {
        (Some(r), false) => world.resource::<Editor>().world_bvh.ray(r.origin, *r.direction, 1e7).map(|h| to_source(r.origin + *r.direction * h.t)),
        _ => None,
    };
    let mut at = hit.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
    if let Some(p) = at {
        world.resource_mut::<TerrainDraw>().level = Some(p[2]);
    } else if let Some(r) = ray.filter(|_| !over_ui) {
        // past the ground's edge the cursor meets nothing: it goes on in the plane of the last height under it
        let level = world.resource::<TerrainDraw>().level.or_else(|| world.get_resource::<crate::terrain::Terrain>().and_then(|t| t.patches.iter().map(|p| p.hi[2]).reduce(f64::max))).unwrap_or(0.0);
        let plane = Vec3::from_array(to_bevy32([0.0, 0.0, level as f32]));
        if let Some(t) = r.intersect_plane(plane, InfinitePlane3d::new(Vec3::Y)) {
            let p = to_source(r.get_point(t));
            if p[0].abs().max(p[1].abs()) as f64 <= WORLD_LIMIT {
                at = Some([p[0] as f64, p[1] as f64, level]);
            }
        }
    }
    if world.resource::<TerrainDraw>().start.is_none() {
        let mut d = world.resource_mut::<TerrainDraw>();
        d.cur = at;
        if just_pressed && !over_ui {
            // a new drag answers the question with «no»
            if d.ask.take().is_some() {
                d.rect = None;
                d.overlap.clear();
            }
            d.start = at;
            d.last = at.is_none().then(|| "Здесь нет места для земли: наведите на землю, на блок или рядом с землёй, а не в небо.".to_string());
        }
        return true;
    }
    if pressed {
        if let Some(p) = at {
            let s = world.resource::<TerrainDraw>().start.unwrap_or(p);
            let r = snapped(world, [s[0], s[1], p[0], p[1]], hand_reach(world, p));
            let changed = world.resource::<TerrainDraw>().rect != Some(r);
            let o = if changed { Some(overlap(world, r, s[2], reach_at(world, s))) } else { None };
            let mut d = world.resource_mut::<TerrainDraw>();
            d.cur = at;
            d.rect = Some(r);
            if let Some(o) = o {
                d.overlap = o;
            }
        }
        return true;
    }
    let (s, c) = {
        let mut d = world.resource_mut::<TerrainDraw>();
        d.rect = None;
        d.overlap.clear();
        (d.start.take(), d.cur)
    };
    if let (Some(s), Some(c)) = (s, c) {
        let reach = hand_reach(world, c);
        match create(world, [s[0], s[1], c[0], c[1]], s[2], false, reach, None) {
            Ok(_) => world.resource_mut::<TerrainDraw>().armed = false,
            Err(e) if e == OVERLAP => {
                // the rectangle and its red part stay drawn while the question is up
                let r = snapped(world, [s[0], s[1], c[0], c[1]], reach);
                let near = reach_at(world, s);
                let o = overlap(world, r, s[2], near);
                let empty = partly_empty(world, r, s[2], near);
                let mut d = world.resource_mut::<TerrainDraw>();
                d.rect = Some(r);
                d.overlap = o;
                d.ask = Some(Ask { rect: r, at: s[2], reach: near, partly_empty: empty });
                d.last = None;
            }
            Err(e) => world.resource_mut::<TerrainDraw>().last = Some(e),
        }
    }
    true
}

fn preview(d: Res<TerrainDraw>, mut g: Gizmos<DrawGizmo>) {
    if !d.armed {
        return;
    }
    let col = Color::srgba(0.85, 0.7, 0.42, 0.95);
    let p = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy32([x as f32, y as f32, z as f32]));
    let base = match (d.start, d.ask) {
        (Some(s), _) => s[2],
        (None, Some(a)) => a.at,
        (None, None) => {
            if let Some(c) = d.cur {
                g.circle(Isometry3d::new(p(c[0], c[1], c[2] + 2.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 24.0, col);
            }
            return;
        }
    };
    let Some([x0, y0, x1, y1]) = d.rect else { return };
    let z = base + 4.0;
    g.linestrip([p(x0, y0, z), p(x1, y0, z), p(x1, y1, z), p(x0, y1, z), p(x0, y0, z)], col);
    // where the squares will be cut
    for x in &cuts(x0, x1)[1..] {
        g.line(p(*x, y0, z), p(*x, y1, z), col.with_alpha(0.5));
    }
    for y in &cuts(y0, y1)[1..] {
        g.line(p(x0, *y, z), p(x1, *y, z), col.with_alpha(0.5));
    }
    let red = Color::srgba(0.95, 0.22, 0.18, 0.95);
    for &[a0, b0, a1, b1] in &d.overlap {
        let z = z + 2.0;
        g.linestrip([p(a0, b0, z), p(a1, b0, z), p(a1, b1, z), p(a0, b1, z), p(a0, b0, z)], red);
        // hatching, so the part reads as filled
        let step = ((a1 - a0).max(b1 - b0) / 12.0).max(16.0);
        let mut k = step;
        while k < (a1 - a0) + (b1 - b0) {
            let (sx, sy) = (a0 + k.min(a1 - a0), b0 + (k - (a1 - a0)).max(0.0));
            let (ex, ey) = (a0 + (k - (b1 - b0)).max(0.0), b0 + k.min(b1 - b0));
            g.line(p(sx, sy, z), p(ex, ey, z), red.with_alpha(0.6));
            k += step;
        }
    }
}

/// The floating hint while drawing: density, how many squares, how that sits against the map's limit.
pub fn overlay(ctx: &egui::Context, d: &mut TerrainDraw, power: u32, actions: &mut Actions, view: Option<egui::Rect>) {
    if !d.armed {
        return;
    }
    let (pos, w) = theme::over_view(view, 420.0);
    egui::Area::new(egui::Id::new("terrain_new")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(w);
            ui.label(egui::RichText::new("Новый рельеф").strong());
            ui.label(theme::dim(crate::cmds::fill("Зажмите {mouse:left} и протяните прямоугольник по земле. Края встанут вровень с землёй вокруг, середина — плавно между ними; дальше лепите кистью «Рельеф».")));
            ui.horizontal(|ui| {
                ui.label(theme::dim("Густота"));
                for (p, label) in [(2, "5×5"), (3, "9×9"), (4, "17×17")] {
                    let r = ui.selectable_label(power == p, label);
                    theme::mark(ui.ctx(), format!("terrain_new:power{p}"), r.rect);
                    if r.clicked() {
                        actions.push(Action::Disp(DispReq { op: "power".into(), power: Some(p), ..Default::default() }));
                    }
                }
            });
            if let Some(a) = d.ask {
                let r = ui.label(egui::RichText::new("Здесь уже есть земля (красное). Заменить её?").color(theme::WARN).strong());
                theme::mark(ui.ctx(), "terrain_new:ask", r.rect);
                ui.label(theme::dim(crate::cmds::fill("Земля в прямоугольнике станет новой: края — вровень с землёй вокруг, середина — плавно между ними. Краска и вещи на земле останутся. Вернуть — {key:edit.undo}.")));
                if a.partly_empty {
                    let r = ui.label(theme::dim(crate::cmds::fill("Где земли нет, ничего не появится: там зажмите {mouse:left} и протяните прямоугольник отдельно.")));
                    theme::mark(ui.ctx(), "terrain_new:partly_empty", r.rect);
                }
                ui.horizontal(|ui| {
                    let yes = ui.button(egui::RichText::new("Заменить землю").strong());
                    theme::mark(ui.ctx(), "terrain_new:replace", yes.rect);
                    if yes.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        actions.push(Action::Disp(DispReq { op: "replace".into(), rect: Some(a.rect), at: Some(a.at), ..Default::default() }));
                    }
                    let no = ui.button("Не надо");
                    theme::mark(ui.ctx(), "terrain_new:keep", no.rect);
                    if no.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        d.ask = None;
                        d.rect = None;
                        d.overlap.clear();
                    }
                });
                // while the question is up it is all the card shows; Esc answers it and does not close the tool
                return;
            } else if !d.overlap.is_empty() {
                let r = ui.label(egui::RichText::new("здесь уже есть земля (красное) — отпустите, и я спрошу, заменить ли её").color(theme::WARN));
                theme::mark(ui.ctx(), "terrain_new:overlap", r.rect);
            }
            if let Some(r) = d.rect.filter(|_| d.ask.is_none()) {
                let n = count(r);
                let side = (1usize << power) + 1;
                let after = d.patches + n;
                let pct = after as f64 * 100.0 / DISP_LIMIT as f64;
                let text = format!(
                    "{} по ≤{} ед. · +{} вершин · участков рельефа станет {} из {} ({:.0}%)",
                    crate::names::count(n, "квадрат", "квадрата", "квадратов"),
                    TILE as i64,
                    n * side * side,
                    after,
                    DISP_LIMIT,
                    pct
                );
                let r = ui.label(if after > DISP_LIMIT { egui::RichText::new(text).color(theme::WARN) } else { egui::RichText::new(text) });
                theme::mark(ui.ctx(), "terrain_new:estimate", r.rect);
            }
            if let Some(e) = d.last.as_ref().filter(|e| e.parse::<u64>().is_err()) {
                let r = ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                theme::mark(ui.ctx(), "terrain_new:why", r.rect);
            }
            let b = ui.button("Отмена (Esc)");
            theme::mark(ui.ctx(), "terrain_new:cancel", b.rect);
            if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(Action::Disp(DispReq { op: "draw".into(), on: Some(false), ..Default::default() }));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_edge() {
        assert!(budget(DISP_LIMIT - 2, 2).is_ok());
        assert!(budget(DISP_LIMIT - 2, 3).is_err());
        assert!(budget(DISP_LIMIT, 0).is_ok());
    }
}
