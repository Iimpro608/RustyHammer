//! «Тропа»: points clicked on the ground make a path. While the tool is open the points can be dragged, added and
//! taken back; «Проложить» levels the ground across the path (following it along), paints the path's texture
//! down the middle, and writes it all as one undo step.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use bevy_egui::egui;

use crate::brush::V3;
use crate::paint::{Palette, Plan};
use crate::scene::to_bevy;
use crate::sculpt::Brush;
use crate::terrain::Terrain;
use crate::ui::UiState;

pub const WIDTH: std::ops::RangeInclusive<f32> = 48.0..=512.0;
/// Spacing of the samples along the path's curve.
const STEP: f64 = 16.0;

#[derive(Resource, Default)]
pub struct Trails {
    pub laid: u32,
    /// Vertices the last path moved and painted, and why some ground was left unpainted.
    pub moved: usize,
    pub painted: usize,
    /// Squares the last path took to power 4.
    pub refined: usize,
    pub note: Option<String>,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct TrailLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(TrailLines, GizmoConfig { depth_bias: -0.002, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.init_resource::<Trails>().add_systems(Update, (requests, ghost));
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The curve through the points (Catmull-Rom), sampled every STEP units; heights straight from the points.
pub fn curve(pts: &[V3]) -> Vec<V3> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for i in 0..pts.len() - 1 {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let (p1, p2) = (pts[i], pts[i + 1]);
        let p3 = if i + 2 < pts.len() { pts[i + 2] } else { pts[i + 1] };
        let len = ((p2[0] - p1[0]).powi(2) + (p2[1] - p1[1]).powi(2)).sqrt();
        let n = ((len / STEP).ceil() as usize).max(1);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let (t2, t3) = (t * t, t * t * t);
            let c = |a: usize| 0.5 * (2.0 * p1[a] + (p2[a] - p0[a]) * t + (2.0 * p0[a] - 5.0 * p1[a] + 4.0 * p2[a] - p3[a]) * t2 + (3.0 * p1[a] - p0[a] - 3.0 * p2[a] + p3[a]) * t3);
            out.push([c(0), c(1), c(2)]);
        }
    }
    out
}

/// Heights along the samples evened out over about the path's width, so the path follows the ground's lie
/// without its bumps; the ends keep their heights.
pub fn even(h: &[f64], width: f64) -> Vec<f64> {
    let k = ((width / 2.0 / STEP).round() as usize).max(1);
    let mut z = h.to_vec();
    for _ in 0..2 {
        let prev = z.clone();
        for i in 1..z.len().saturating_sub(1) {
            let (a, b) = (i.saturating_sub(k), (i + k).min(z.len() - 1));
            z[i] = prev[a..=b].iter().sum::<f64>() / (b - a + 1) as f64;
        }
    }
    z
}

/// (distance across, index of the nearest sample) of (x, y) from the sampled path.
pub(crate) fn nearest(samples: &[V3], x: f64, y: f64) -> (f64, usize) {
    let mut best = (f64::MAX, 0);
    for i in 0..samples.len().saturating_sub(1) {
        let (a, b) = (samples[i], samples[i + 1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (dx * dx + dy * dy).max(1e-9);
        let t = (((x - a[0]) * dx + (y - a[1]) * dy) / l2).clamp(0.0, 1.0);
        let d = ((a[0] + dx * t - x).powi(2) + (a[1] + dy * t - y).powi(2)).sqrt();
        if d < best.0 {
            best = (d, if t < 0.5 { i } else { i + 1 });
        }
    }
    best
}

/// The level and paint weights of a vertex `d` units from the path's middle: the ground is levelled over the
/// width and eased into the slope beside it; the texture covers the inner part with a soft edge. Alpha lives on
/// vertices `step` apart and is blended linearly between them, so the edge spans at least one step around the
/// path's border: a narrower one paints whole vertices on or off and the border comes out in steps.
pub fn weights(d: f64, width: f64, step: f64) -> (f64, f64) {
    let half = width / 2.0;
    let soft = (step / 2.0).max(half * 0.2);
    (1.0 - smooth(half, half + half.max(64.0), d), 1.0 - smooth(half - soft, half + soft, d))
}

/// Horizontal distance between neighbouring vertices of a face.
fn spacing(p: &crate::terrain::Patch) -> f64 {
    let n = p.n.max(2);
    let (a, b) = (p.pos[0], p.pos[n - 1]);
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / (n - 1) as f64
}

/// Called by the «Рельеф» tool's viewport while «Тропа» is the brush: a press near a point grabs it, elsewhere
/// it adds a point at the end and grabs that one; dragging moves the grabbed point.
pub fn viewport(world: &mut World, at: Option<V3>, over_ui: bool, pressed: bool, just_pressed: bool) {
    let mut u = world.resource_mut::<UiState>();
    let t = &mut u.terrain;
    if !pressed {
        t.path_drag = None;
    }
    let Some(c) = at else { return };
    if just_pressed && !over_ui {
        let grab = (t.path_width as f64 * 0.25).max(40.0);
        let hit = t.path_pts.iter().position(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt() < grab);
        t.path_drag = Some(hit.unwrap_or_else(|| {
            t.path_pts.push(c);
            t.path_pts.len() - 1
        }));
        return;
    }
    if let Some(i) = t.path_drag.filter(|&i| i < t.path_pts.len()) {
        if t.path_pts[i] != c {
            t.path_pts[i] = c;
        }
    }
}

fn requests(world: &mut World) {
    let Some(mut u) = world.get_resource_mut::<UiState>() else { return };
    let t = &mut u.terrain;
    let (apply, pop, clear) = (std::mem::take(&mut t.path_apply), std::mem::take(&mut t.path_pop), std::mem::take(&mut t.path_clear));
    if pop {
        t.path_pts.pop();
        t.path_drag = None;
    }
    if clear {
        t.path_pts.clear();
        t.path_drag = None;
    }
    if apply && t.path_pts.len() >= 2 {
        lay(world);
    }
}

/// The patch whose surface lies under (x, y) nearest to height `z`.
pub(crate) fn patch_at(t: &Terrain, x: f64, y: f64, z: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (i, p) in t.patches.iter().enumerate() {
        if p.normal[2] < 0.5 {
            continue;
        }
        if let Some(h) = p.height_at(x, y, z) {
            if best.is_none_or(|b| (h - z).abs() < b.0) {
                best = Some(((h - z).abs(), i));
            }
        }
    }
    best.map(|b| b.1)
}

/// The texture the path is painted with when none was chosen. `under`: per face along the path, its material,
/// its alphas, and the alphas of its vertices under the path. The texture whose colour differs most from what
/// those vertices show now (a path the colour of the ground beside it does not show), counting only faces that
/// take it without losing a texture elsewhere on them; the least green on a tie.
pub fn default_swatch(pal: &Palette, under: &[(String, Vec<f64>, Vec<f64>)]) -> Option<String> {
    let rgb = |tex: &str| pal.swatches.iter().find(|s| s.tex == tex).map_or([0.5; 3], |s| s.rgb);
    let score = |s: &crate::paint::Swatch| -> f64 {
        under
            .iter()
            .map(|(m, all, on)| {
                let Some(q) = crate::paint::pair_of(&pal.pairs, m) else { return 0.0 };
                match crate::paint::plan(&pal.pairs, m, all, &s.tex, &[]) {
                    Plan::Alpha(_) | Plan::Swap { .. } => on
                        .iter()
                        .map(|&a| {
                            let c = rgb(if a < 127.5 { &q.a } else { &q.b });
                            (0..3).map(|k| (c[k] - s.rgb[k]).powi(2)).sum::<f32>().sqrt() as f64
                        })
                        .sum(),
                    _ => 0.0,
                }
            })
            .sum()
    };
    let green = |s: &crate::paint::Swatch| s.rgb[1] - (s.rgb[0] + s.rgb[2]) / 2.0;
    pal.paired().max_by(|a, b| score(a).total_cmp(&score(b)).then(green(b).total_cmp(&green(a)))).map(|s| s.tex.clone())
}

/// What clicking `pts` on the ground with «Тропа» and pressing «Проложить тропу» does, with the card's width set to
/// `width` first when given. Returns how many vertices were moved and painted.
pub fn lay_points(world: &mut World, pts: Vec<V3>, width: Option<f64>) -> (usize, usize) {
    {
        let t = &mut world.resource_mut::<UiState>().terrain;
        if let Some(w) = width {
            t.path_width = (w as f32).clamp(*WIDTH.start(), *WIDTH.end());
        }
        t.path_pts = pts;
        t.path_drag = None;
    }
    lay(world);
    let tr = world.resource::<Trails>();
    (tr.moved, tr.painted)
}

/// Takes the floor squares the path's paint reaches from power 3 to 4, so the path's edge falls on vertices half
/// as far apart, when the map has room for the vertices. Returns the squares taken, or the card's word why none were.
fn refine_under(world: &mut World, surf: &BTreeSet<usize>, samples: &[V3], width: f64) -> (BTreeSet<usize>, Option<String>) {
    let mut t = world.resource_mut::<Terrain>();
    let want: Vec<usize> = surf
        .iter()
        .copied()
        .filter(|&pi| {
            let p = &t.patches[pi];
            p.power == 3 && p.normal[2] >= 0.5 && p.pos.iter().any(|v| nearest(samples, v[0], v[1]).0 < width / 2.0 + spacing(p))
        })
        .collect();
    let have: usize = t.patches.iter().map(|p| p.n * p.n).sum();
    let more: usize = want.iter().map(|&pi| (2 * t.patches[pi].n - 1).pow(2) - t.patches[pi].n.pow(2)).sum();
    if !want.is_empty() && have + more > crate::limits::DISP_VERTS {
        return (BTreeSet::new(), Some("Землю под тропой не сделать точнее: в карте кончается запас вершин рельефа, квадраты остались прежними".into()));
    }
    let done: BTreeSet<usize> = want.into_iter().filter(|&pi| t.refine(pi)).collect();
    // which points meet is decided by where they are, so before the path moves any of them
    if !done.is_empty() {
        t.links();
    }
    (done, None)
}

/// Levels and paints the path and writes it as one undo step; the points are then cleared.
fn lay(world: &mut World) {
    crate::paint::build(world);
    let (pts, width, follow) = {
        let t = &world.resource::<UiState>().terrain;
        (t.path_pts.clone(), t.path_width as f64, t.follow)
    };
    let mut samples = curve(&pts);
    let pairs = world.resource::<Palette>().pairs.clone();
    // the patches along the path, and the ground's own heights under the samples
    let surf: BTreeSet<usize> = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let mut out = BTreeSet::new();
        let reach = width / 2.0 + (width / 2.0).max(64.0);
        let mut last: Option<usize> = None;
        let n = samples.len();
        let every = ((reach / STEP) as usize).max(1);
        for (k, s) in samples.iter_mut().enumerate() {
            if let Some(h) = t.height_at(s[0], s[1], s[2]) {
                s[2] = h;
            }
            if k % every != 0 && k + 1 != n {
                continue;
            }
            let Some(p) = patch_at(&t, s[0], s[1], s[2]).or(last) else { continue };
            last = Some(p);
            out.extend(t.surface(p, *s, reach));
        }
        out
    });
    let h: Vec<f64> = samples.iter().map(|s| s[2]).collect();
    let goal = even(&h, width);
    let swatch = {
        let ui_sw = world.resource::<UiState>().terrain.path_swatch.clone();
        ui_sw.or_else(|| {
            let t = world.resource::<Terrain>();
            let under: Vec<(String, Vec<f64>, Vec<f64>)> = surf
                .iter()
                .map(|&i| {
                    let p = &t.patches[i];
                    let on = p.pos.iter().zip(&p.alpha).filter(|(v, _)| weights(nearest(&samples, v[0], v[1]).0, width, spacing(p)).1 > 0.5).map(|(_, a)| *a).collect();
                    (p.material.clone(), p.alpha.clone(), on)
                })
                .collect();
            default_swatch(world.resource::<Palette>(), &under)
        })
    };
    let bare = (swatch.is_none() && !surf.is_empty()).then(|| {
        let t = world.resource::<Terrain>();
        let mats: BTreeSet<&str> = surf.iter().map(|&i| t.patches[i].material.as_str()).collect();
        format!("Тропу на этой земле не покрасить: её материал ({}) — не смесь двух текстур. Землю тропа выровняла, если было что", mats.into_iter().collect::<Vec<_>>().join(", "))
    });
    let (refined, full) = refine_under(world, &surf, &samples, width);
    let mut before: HashMap<usize, Vec<V3>> = HashMap::new();
    let (mut moved, mut painted) = (0, 0);
    let mut note: Option<String> = bare;
    let mut replaced: Vec<String> = Vec::new();
    let band = width / 2.0 + 128.0;
    // each side of the path is seen from its middle line
    let walls = {
        let reach = width / 2.0 + (width / 2.0).max(64.0);
        let lo = samples.iter().fold([f64::MAX; 2], |b, v| [b[0].min(v[0] - reach), b[1].min(v[1] - reach)]);
        let hi = samples.iter().fold([f64::MIN; 2], |b, v| [b[0].max(v[0] + reach), b[1].max(v[1] + reach)]);
        crate::blockwall::near(world, lo, hi)
    };
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let (mut shaped, mut tinted) = (BTreeSet::new(), BTreeSet::new());
        let surf_v: Vec<usize> = surf.iter().copied().collect();
        // decided before anything moves: a square already levelled would hide its neighbour's border
        let nears: Vec<Vec<Option<(f64, usize)>>> = surf_v
            .iter()
            .map(|&pi| {
                t.patches[pi]
                    .pos
                    .iter()
                    .map(|v| {
                        let (d, i) = nearest(&samples, v[0], v[1]);
                        let reach = width / 2.0 + (width / 2.0).max(64.0);
                        (d < reach && (v[2] - goal[i]).abs() < band && !crate::sculpt::covered(&t, &surf_v, pi, *v, goal[i]) && walls.as_ref().is_none_or(|w| w.open(samples[i], *v))).then_some((d, i))
                    })
                    .collect()
            })
            .collect();
        for (&pi, near_v) in surf_v.iter().zip(&nears) {
            if near_v.iter().all(|x| x.is_none()) {
                continue;
            }
            let p = &mut t.patches[pi];
            let step = spacing(p);
            let old = p.pos.clone();
            for (k, n) in near_v.iter().enumerate() {
                let Some((d, i)) = *n else { continue };
                let (wl, _) = weights(d, width, step);
                let z = p.pos[k][2];
                let nz = z + (goal[i] - z) * wl;
                if (nz - z).abs() > 1e-6 {
                    before.entry(pi).or_insert_with(|| old.clone());
                    p.set_z(k, nz);
                    moved += 1;
                    shaped.insert(pi);
                }
            }
            let Some(sw) = swatch.as_deref() else { continue };
            if !near_v.iter().any(|n| n.is_some_and(|(d, _)| weights(d, width, step).1 > 0.0)) {
                continue;
            }
            let mut plan = crate::paint::plan(&pairs, &p.material, &p.alpha, sw, &[]);
            if let Plan::Ask { a, b } = &plan {
                // both textures show and the path is neither: it takes the place of the one the path covers less,
                // on the whole face, and the card says so
                let on: Vec<f64> = near_v.iter().zip(&p.alpha).filter(|(n, _)| n.is_some()).map(|(_, a)| *a).collect();
                let mean = on.iter().sum::<f64>() / on.len().max(1) as f64;
                let gives = if mean < 127.5 { b.clone() } else { a.clone() };
                replaced.push(gives.clone());
                plan = crate::paint::plan(&pairs, &p.material, &p.alpha, sw, &[(sw.to_string(), gives)]);
            }
            let to = match plan {
                Plan::Alpha(to) => to,
                Plan::Swap { mat, flip, to } => {
                    p.material = mat;
                    if flip {
                        p.alpha.iter_mut().for_each(|a| *a = 255.0 - *a);
                    }
                    tinted.insert(pi);
                    to
                }
                Plan::Ask { .. } => continue,
                Plan::No(why) => {
                    note.get_or_insert(why);
                    continue;
                }
            };
            for (k, n) in near_v.iter().enumerate() {
                let Some((d, _)) = *n else { continue };
                let wp = weights(d, width, step).1;
                let a = p.alpha[k];
                let na = a + (to - a) * wp;
                if (na - a).abs() > 1e-6 {
                    p.alpha[k] = na;
                    painted += 1;
                    tinted.insert(pi);
                }
            }
        }
        let mut all = if shaped.is_empty() { BTreeSet::new() } else { t.close_seams(&shaped) };
        if !tinted.is_empty() {
            let of = |m: &str| crate::paint::pair_of(&pairs, m).map(|q| (q.a.clone(), q.b.clone()));
            all.extend(t.weld_alpha(&tinted, &of));
        }
        all
    });
    if note.is_none() && !replaced.is_empty() {
        let names: Vec<(String, String)> = world.resource::<UiState>().terrain.swatches.clone();
        let name = |t: &str| names.iter().find(|(x, _)| x == t).map_or(t.to_string(), |(_, n)| n.clone());
        replaced.sort();
        replaced.dedup();
        let list: Vec<String> = replaced.iter().map(|t| format!("«{}»", name(t))).collect();
        note = Some(format!("Тропа заняла место {} на всём квадрате земли, где шла", list.join(", ")));
    }
    let finer = (!refined.is_empty()).then(|| format!("Земля под тропой стала точнее: {}", crate::names::count(refined.len(), "квадрат", "квадрата", "квадратов")));
    if let Some(x) = full.or(finer) {
        note = Some(match note {
            Some(n) => format!("{n}. {x}"),
            None => x,
        });
    }
    let touched: BTreeSet<usize> = touched.into_iter().chain(refined.iter().copied()).collect();
    {
        let mut tr = world.resource_mut::<Trails>();
        tr.moved = moved;
        tr.painted = painted;
        tr.refined = refined.len();
        tr.note = note.clone();
    }
    world.resource_mut::<UiState>().terrain.note = note;
    if touched.is_empty() {
        return;
    }
    let id = Some(crate::tools::seed_now());
    crate::sculpt::write_as(world, &touched, id, "Тропа");
    if follow && !before.is_empty() {
        crate::sculpt::follow_ground(world, &before, id, "Тропа");
    }
    world.resource_mut::<Trails>().laid += 1;
    let t = &mut world.resource_mut::<UiState>().terrain;
    t.path_pts.clear();
    t.path_drag = None;
}

/// The path before it is laid: its middle and edges along the curve, and a ring at each point.
fn ghost(ui: Option<Res<UiState>>, t: Option<Res<Terrain>>, stroke: Res<crate::sculpt::Stroke>, mut g: Gizmos<TrailLines>) {
    let (Some(ui), Some(t)) = (ui, t) else { return };
    if ui.tool != crate::ui::Tool::Terrain || ui.terrain.brush != Brush::Trail {
        return;
    }
    let col = Color::srgb(1.0, 0.82, 0.35);
    let pt = |x: f64, y: f64, near: f64| Vec3::from_array(to_bevy([x, y, t.height_at(x, y, near).unwrap_or(near) + 4.0]));
    let pts = &ui.terrain.path_pts;
    let half = ui.terrain.path_width as f64 / 2.0;
    let samples = curve(pts);
    if samples.len() >= 2 {
        for (off, a) in [(-1.0, 1.0), (0.0, 0.45), (1.0, 1.0)] {
            let line: Vec<Vec3> = (0..samples.len())
                .map(|i| {
                    let (p, q) = (samples[i.saturating_sub(1)], samples[(i + 1).min(samples.len() - 1)]);
                    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                    let l = (dx * dx + dy * dy).sqrt().max(1e-6);
                    let s = samples[i];
                    pt(s[0] - dy / l * half * off, s[1] + dx / l * half * off, s[2])
                })
                .collect();
            g.linestrip(line, col.with_alpha(a));
        }
    }
    let grab = (half * 0.5).max(40.0);
    let hover = stroke.at;
    for (i, p) in pts.iter().enumerate() {
        let hot = ui.terrain.path_drag == Some(i) || hover.is_some_and(|c| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt() < grab);
        let r = if hot { 28.0 } else { 18.0 };
        let ring: Vec<Vec3> = (0..=24)
            .map(|k| {
                let a = k as f64 / 24.0 * std::f64::consts::TAU;
                pt(p[0] + r * a.cos(), p[1] + r * a.sin(), p[2])
            })
            .collect();
        g.linestrip(ring, if hot { Color::WHITE } else { col });
    }
}

pub fn report(world: &World) -> serde_json::Value {
    let t = world.resource::<Trails>();
    serde_json::json!({ "laid": t.laid, "moved": t.moved, "painted": t.painted, "refined": t.refined, "note": t.note })
}

/// The «Тропа» part of the «Рельеф» card.
pub fn card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    let ctx = ui.ctx().clone();
    prop::row(ui, "Ширина", "{mouse:wheel} над картой", |ui| {
        prop::slider(ui, "path:width", &mut t.path_width, *WIDTH.start()..=*WIDTH.end(), 8.0, " ед.");
    });
    prop::row(ui, "Покрытие", "Текстура тропы", |ui| {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
        let p = ui.painter();
        if resp.hovered() || t.path_pick {
            p.rect_filled(r, 4.0, theme::SURFACE_HI);
        }
        let img = egui::Rect::from_min_size(r.min + egui::vec2(2.0, 2.0), egui::vec2(30.0, 30.0));
        match t.path_swatch.as_deref().and_then(|x| t.thumbs.get(&ctx, x)) {
            Some(id) => {
                p.image(id, img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                p.rect_filled(img, 4.0, theme::BG);
            }
        }
        p.rect_stroke(img, 4.0, egui::Stroke::new(if t.path_pick { 2.0 } else { 1.0 }, if t.path_pick || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        let name = t.path_swatch.as_ref().and_then(|x| t.swatches.iter().find(|(s, _)| s == x)).map_or("сама подберётся".to_string(), |(_, n)| n.clone());
        p.text(egui::pos2(img.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), theme::TEXT);
        theme::mark(&ctx, "path:swatch", r);
        if resp.on_hover_text("Выбрать текстуру тропы").clicked() {
            t.path_pick = !t.path_pick;
        }
        if t.path_pick {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(prop::GAP, prop::GAP);
                for (k, (tex, name)) in t.paired.clone().iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                    if let Some(id) = t.thumbs.get(&ctx, tex) {
                        ui.painter().image(id, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
                    theme::mark(&ctx, format!("path:choose:{k}"), r);
                    if resp.on_hover_text(name.as_str()).clicked() {
                        t.path_swatch = Some(tex.clone());
                        t.path_pick = false;
                    }
                }
            });
        }
    });
    let n = t.path_pts.len();
    prop::note(ui, match n {
        0 => "Ставьте точки тропы: {mouse:left} по земле",
        1 => "Ещё точку — и тропу можно прокладывать",
        _ => "Точки можно тащить · Enter — проложить · Backspace — убрать точку · Esc — сбросить",
    });
    prop::buttons(ui, |ui| {
        let r = ui.add_enabled(n >= 2, egui::Button::new("Проложить тропу"));
        theme::mark(&ctx, "path:apply", r.rect);
        if r.clicked() {
            t.path_apply = true;
        }
        let r = ui.add_enabled(n > 0, egui::Button::new("Убрать точку"));
        theme::mark(&ctx, "path:pop", r.rect);
        if r.clicked() {
            t.path_pop = true;
        }
        let r = ui.add_enabled(n > 0, egui::Button::new("Сбросить"));
        theme::mark(&ctx, "path:clear", r.rect);
        if r.clicked() {
            t.path_clear = true;
        }
    });
    if let Some(why) = &t.note {
        prop::note(ui, why.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curve_passes_its_points() {
        let pts = [[0.0, 0.0, 0.0], [300.0, 100.0, 10.0], [600.0, 0.0, 20.0]];
        let c = curve(&pts);
        for p in pts {
            assert!(c.iter().any(|s| (s[0] - p[0]).abs() < 1e-6 && (s[1] - p[1]).abs() < 1e-6), "{p:?} not on the curve");
        }
        assert!(c.windows(2).all(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt() <= STEP * 1.5));
    }

    #[test]
    fn even_takes_bumps_and_keeps_ends() {
        let h: Vec<f64> = (0..40).map(|i| i as f64 * 2.0 + if i % 2 == 0 { 8.0 } else { -8.0 }).collect();
        let z = even(&h, 160.0);
        assert_eq!((z[0], z[39]), (h[0], h[39]));
        let wobble = |v: &[f64]| (5..35).map(|i| (v[i] - (v[i - 1] + v[i + 1]) / 2.0).abs()).sum::<f64>();
        assert!(wobble(&z) < wobble(&h) * 0.1);
    }

    #[test]
    fn the_default_path_shows() {
        let pal = Palette {
            built: true,
            pairs: vec![crate::paint::Pair { mat: "F".into(), a: "dirt".into(), b: "grass".into() }],
            swatches: vec![
                crate::paint::Swatch { tex: "dirt".into(), name: "земля".into(), rgb: [0.4, 0.3, 0.2], mat: None },
                crate::paint::Swatch { tex: "grass".into(), name: "трава".into(), rgb: [0.2, 0.5, 0.2], mat: None },
            ],
            ..Default::default()
        };
        // ground showing dirt: the path is the other texture, though it is greener
        let dirt = vec![("F".to_string(), vec![0.0; 9], vec![0.0; 3])];
        assert_eq!(default_swatch(&pal, &dirt).as_deref(), Some("grass"));
        let grass = vec![("F".to_string(), vec![255.0; 9], vec![255.0; 3])];
        assert_eq!(default_swatch(&pal, &grass).as_deref(), Some("dirt"));
        // two dirts of one colour in the face's blend: gravel, another blend away, is what shows
        let pal = Palette {
            built: true,
            pairs: vec![
                crate::paint::Pair { mat: "F".into(), a: "dirt".into(), b: "dirt2".into() },
                crate::paint::Pair { mat: "G".into(), a: "dirt".into(), b: "gravel".into() },
            ],
            swatches: vec![
                crate::paint::Swatch { tex: "dirt".into(), name: "земля".into(), rgb: [0.4, 0.3, 0.2], mat: None },
                crate::paint::Swatch { tex: "dirt2".into(), name: "земля 2".into(), rgb: [0.42, 0.31, 0.2], mat: None },
                crate::paint::Swatch { tex: "gravel".into(), name: "гравий".into(), rgb: [0.6, 0.6, 0.6], mat: None },
            ],
            ..Default::default()
        };
        let field = vec![("F".to_string(), vec![0.0; 9], vec![0.0; 3])];
        assert_eq!(default_swatch(&pal, &field).as_deref(), Some("gravel"));
        // but not where it would take the second dirt off the rest of the face
        let mixed = vec![("F".to_string(), vec![0.0, 255.0, 0.0], vec![0.0; 3])];
        assert_eq!(default_swatch(&pal, &mixed).as_deref(), Some("dirt2"));
    }

    #[test]
    fn weights_level_wider_than_paint() {
        let (l, p) = weights(0.0, 160.0, 64.0);
        assert_eq!((l, p), (1.0, 1.0));
        let (l, p) = weights(80.0, 160.0, 64.0);
        assert!(l == 1.0 && (p - 0.5).abs() < 1e-9, "half painted at the border: {p}");
        assert_eq!(weights(80.0 + 32.0, 160.0, 64.0).1, 0.0);
        assert_eq!(weights(80.0 + 80.0 + 1.0, 160.0, 64.0).0, 0.0);
        // a vertex one step inside the border is painted, one step outside is not, whatever the grid
        for step in [16.0, 32.0, 64.0] {
            assert!(weights(80.0 - step, 160.0, step).1 > 0.99 && weights(80.0 + step, 160.0, step).1 < 0.01);
        }
    }
}
