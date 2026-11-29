//! «Новый рельеф»: a rectangle dragged on the ground becomes new terrain, squares of at most 512 of the chosen
//! density, each a world brush whose top is a displacement and whose other sides are nodraw. The border takes the
//! height of the ground just outside it, the inside is blended from the border (a Coons patch), so the new land
//! starts out level with what is around it and is then shaped with the «Рельеф» brush.

use std::collections::HashSet;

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

fn snapped(world: &World, r: [f64; 4]) -> [f64; 4] {
    let v = world.resource::<ViewState>();
    let st = if v.snap { v.grid.max(1.0) as f64 } else { 1.0 };
    let q = |x: f64| (x / st).round() * st;
    [q(r[0].min(r[2])), q(r[1].min(r[3])), q(r[0].max(r[2])), q(r[1].max(r[3]))]
}

/// Parts of `r` where terrain already lies within REACH of `at`, one rectangle per patch. Sharing only an edge with
/// a neighbour is not overlap.
pub fn overlap(world: &World, r: [f64; 4], at: f64) -> Vec<[f64; 4]> {
    let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return vec![] };
    let mut out = Vec::new();
    for p in &t.patches {
        let o = [r[0].max(p.lo[0]), r[1].max(p.lo[1]), r[2].min(p.hi[0]), r[3].min(p.hi[1])];
        if o[2] - o[0] < 1.0 || o[3] - o[1] < 1.0 || p.hi[2] < at - REACH || p.lo[2] > at + REACH || p.normal[2] < 0.5 {
            continue;
        }
        // the box can overlap where the surface does not (a slanted patch); ask the surface itself. Only the
        // uppermost terrain there counts: a cave floor or ceiling under a hole is not ground to sculpt.
        let near = (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).any(|(i, j)| {
            let (x, y) = (o[0] + (o[2] - o[0]) * (0.1 + 0.2 * i as f64), o[1] + (o[3] - o[1]) * (0.1 + 0.2 * j as f64));
            let Some(z) = p.height_at(x, y, at + REACH).filter(|z| (z - at).abs() <= REACH) else { return false };
            t.height_at(x, y, at + REACH).is_none_or(|top| top <= z + 0.5)
        });
        if near {
            out.push(o);
        }
    }
    out
}

pub const OVERLAP: &str = "здесь уже есть земля — лепите её кистью";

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

fn create(world: &mut World, rect: [f64; 4], at: f64) -> ActionResult {
    let [x0, y0, x1, y1] = snapped(world, rect);
    if x1 - x0 < MIN_SIDE || y1 - y0 < MIN_SIDE {
        return Err(format!("слишком маленький прямоугольник: нужно хотя бы {MIN_SIDE}×{MIN_SIDE} ед."));
    }
    if !overlap(world, [x0, y0, x1, y1], at).is_empty() {
        return Err(OVERLAP.into());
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
    let ground = {
        let b = world.resource::<Brushes>();
        let t = world.get_resource::<crate::terrain::Terrain>();
        let skip: HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
        move |x: f64, y: f64, ox: f64, oy: f64| -> f64 {
            // terrain on the border line itself: exact, so the new edge lies on the neighbour's edge
            if let Some(z) = t.and_then(|t| t.height_at(x, y, at)).filter(|z| (z - at).abs() <= REACH) {
                return z;
            }
            // else just outside the border (a brush, or no terrain there)
            for (dx, dy) in [(ox, oy), (-ox, -oy)] {
                if let Some(z) = crate::water::ground_top(b, x + dx, y + dy, at + REACH, &skip).filter(|z| (z - at).abs() <= REACH) {
                    return z;
                }
            }
            at
        }
    };
    let e = 0.25;
    let south: Vec<f64> = xs.iter().map(|&x| ground(x, y0, 0.0, -e)).collect();
    let north: Vec<f64> = xs.iter().map(|&x| ground(x, y1, 0.0, e)).collect();
    let west: Vec<f64> = ys.iter().map(|&y| ground(x0, y, -e, 0.0)).collect();
    let east: Vec<f64> = ys.iter().map(|&y| ground(x1, y, e, 0.0)).collect();
    let h = |i: usize, j: usize| -> f64 {
        let (u, v) = ((xs[i] - x0) / (x1 - x0), (ys[j] - y0) / (y1 - y0));
        (1.0 - v) * south[i] + v * north[i] + (1.0 - u) * west[j] + u * east[j]
            - ((1.0 - u) * (1.0 - v) * south[0] + u * (1.0 - v) * south[nx] + (1.0 - u) * v * north[0] + u * v * north[nx])
    };
    let mut low = f64::MAX;
    for i in 0..=nx {
        for j in 0..=ny {
            low = low.min(h(i, j));
        }
    }
    let top = low.floor();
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
            d.patches = n;
            if on {
                d.last = None;
            }
            Ok(state(&d))
        }
        "new" => {
            let rect = r.rect.ok_or("rect")?;
            let at = r.at.ok_or("at: the height the drag started on")?;
            create(world, rect, at)
        }
        o => Err(format!("unknown disp op {o}")),
    }
}

fn state(d: &TerrainDraw) -> Value {
    json!({"drawing": d.armed, "start": d.start, "cur": d.cur, "last": d.last, "rect": d.rect, "overlap": d.overlap})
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
    let at = hit.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
    if world.resource::<TerrainDraw>().start.is_none() {
        let mut d = world.resource_mut::<TerrainDraw>();
        d.cur = at;
        if just_pressed && !over_ui {
            d.start = at;
        }
        return true;
    }
    if pressed {
        if let Some(p) = at {
            let s = world.resource::<TerrainDraw>().start.unwrap_or(p);
            let r = snapped(world, [s[0], s[1], p[0], p[1]]);
            let changed = world.resource::<TerrainDraw>().rect != Some(r);
            let o = if changed { Some(overlap(world, r, s[2])) } else { None };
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
        match create(world, [s[0], s[1], c[0], c[1]], s[2]) {
            Ok(_) => world.resource_mut::<TerrainDraw>().armed = false,
            Err(e) => world.resource_mut::<TerrainDraw>().last = Some(e),
        }
    }
    true
}

fn preview(d: Res<TerrainDraw>, mut g: Gizmos<DrawGizmo>) {
    if !d.armed {
        return;
    }
    let Some(c) = d.cur else { return };
    let col = Color::srgba(0.85, 0.7, 0.42, 0.95);
    let p = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy32([x as f32, y as f32, z as f32]));
    let Some(s) = d.start else {
        g.circle(Isometry3d::new(p(c[0], c[1], c[2] + 2.0), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 24.0, col);
        return;
    };
    let Some([x0, y0, x1, y1]) = d.rect else { return };
    let z = s[2] + 4.0;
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
    let pos = view.map_or(egui::pos2(120.0, 60.0), |r| egui::pos2(r.center().x - 210.0, r.top() + 12.0));
    egui::Area::new(egui::Id::new("terrain_new")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::new().fill(egui::Color32::from_rgba_unmultiplied(22, 23, 26, 240)).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(420.0);
            ui.label(egui::RichText::new("Новый рельеф").strong());
            ui.label(theme::dim("Протяните прямоугольник по земле. Края встанут вровень с землёй вокруг, середина — плавно между ними; дальше лепите кистью «Рельеф»."));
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
            if !d.overlap.is_empty() {
                let r = ui.label(egui::RichText::new(format!("{OVERLAP} (красное)")).color(theme::WARN));
                theme::mark(ui.ctx(), "terrain_new:overlap", r.rect);
            }
            if let Some(r) = d.rect {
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
                ui.label(egui::RichText::new(e).color(theme::WARN));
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
