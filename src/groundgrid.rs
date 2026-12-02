//! Lines on the ground of the 3D view every few metres, the edge of the map's usable area, and their
//! distances in metres. The lines lie on the terrain; they are worked out again only when the camera
//! moves to another cell, the spacing changes or the map is edited. Between those they stay on the GPU as
//! two retained gizmo meshes (the dark band and the line): tens of thousands of segments resent every frame
//! cost more than the whole rest of the overlay.

use bevy::prelude::*;
use bevy_egui::egui;

use crate::bounds::{self, Found, InfoCache};
use crate::editor::Editor;
use crate::scene::to_bevy;
use crate::settings::Settings;
use crate::terrain::Terrain;
use crate::tools::UNITS_PER_M;

/// The two meshes: the dark band under each line (light lines alone vanish on snow, dark ones on grass in
/// shadow) and the line itself.
#[derive(Component, Clone, Copy, PartialEq)]
enum GridMesh {
    Shade,
    Line,
}

/// Logical pixels; gizmo widths are physical, so they follow the window's scale.
const LINE_W: f32 = 1.5;
const SHADE_W: f32 = 4.0;
const EDGE_W: f32 = 3.0;
const SHADE: Color = Color::srgba(0.03, 0.03, 0.03, 0.55);
const MINOR: Color = Color::srgba(0.95, 0.95, 0.90, 0.55);
const MAJOR: Color = Color::srgba(1.0, 1.0, 0.95, 0.9);
const EDGE: Color = Color::srgba(1.0, 0.72, 0.28, 1.0);
/// Over the ground, so the line is not lost in it (units).
const LIFT: f64 = 2.0;
/// Spacings offered, metres.
const STEPS: [f64; 8] = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];

#[derive(Resource, Default)]
pub struct GroundGrid {
    key: Option<Key>,
    found_key: Option<(u64, u64)>,
    cache: InfoCache,
    found: Option<Found>,
    /// Counts the times `found` came out different.
    found_gen: u64,
    lines: Vec<(Vec<Vec3>, bool)>,
    edge: Vec<Vec<Vec3>>,
    labels: Vec<(Vec3, String)>,
    /// Spacing in metres and the usable area's size, for the `ui` report.
    pub spacing_m: f64,
    pub area: Option<[f64; 4]>,
    pub drawn: usize,
    /// The lines changed since they went into the meshes.
    stale: bool,
}

#[derive(PartialEq, Clone, Copy)]
struct Key {
    cell: (i64, i64, i64, i64),
    step: u32,
    edit: (u64, u64),
    terrain: u64,
}

pub fn add(app: &mut App) {
    app.init_resource::<GroundGrid>();
    app.add_systems(Update, (build, meshes).chain());
    app.add_systems(bevy_egui::EguiPrimaryContextPass, labels);
}

/// The area the map is made in: inside the sky box, else the ground squares, else everything on the map.
fn usable(f: &Found) -> Option<[f64; 4]> {
    if let Some(s) = &f.shell {
        return Some([s.lo[0], s.lo[1], s.hi[0], s.hi[1]]);
    }
    if !f.tiles.is_empty() {
        return Some(f.tiles.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, t| [b[0].min(t.lo[0]), b[1].min(t.lo[1]), b[2].max(t.hi[0]), b[3].max(t.hi[1])]));
    }
    f.content.map(|(lo, hi)| [lo[0], lo[1], hi[0], hi[1]])
}

/// Ground height under a point: the terrain, else the top of a ground square, else the floor of the area.
fn ground(t: Option<&Terrain>, f: Option<&Found>, x: f64, y: f64, floor: f64) -> f64 {
    if let Some(z) = t.and_then(|t| t.height_at(x, y, bounds::LIMIT)) {
        return z;
    }
    f.and_then(|f| f.tiles.iter().find(|s| x >= s.lo[0] && x <= s.hi[0] && y >= s.lo[1] && y <= s.hi[1]).map(|s| s.hi[2])).unwrap_or(floor)
}

fn metres(m: f64) -> String {
    format!("{} м", crate::names::num(m, if m.fract().abs() > 1e-6 { 1 } else { 0 }))
}

#[allow(clippy::too_many_arguments)]
fn build(
    set: Res<Settings>,
    ed: Option<Res<Editor>>,
    terrain: Option<Res<Terrain>>,
    cam: Query<&GlobalTransform, With<crate::MainCam>>,
    mut gg: ResMut<GroundGrid>,
) {
    let (Some(ed), true) = (ed, set.ground_grid) else {
        if gg.key.is_some() || !gg.lines.is_empty() {
            let cache = std::mem::take(&mut gg.cache);
            *gg = GroundGrid { cache, ..default() };
        }
        return;
    };
    let Ok(gt) = cam.single() else { return };
    // every dab of a stroke changes the ground: the lines catch up once the stroke ends
    if gg.key.is_some() && terrain.as_deref().is_some_and(|t| t.busy) {
        return;
    }
    // only brushes move the area and the ground squares; a thing dragged about changes neither
    let solids = (ed.doc.epoch, ed.doc.solids_rev());
    if gg.found_key != Some(solids) {
        let gg = &mut *gg;
        let found = bounds::find(&ed.doc, &mut gg.cache);
        if gg.found.as_ref() != Some(&found) {
            gg.found = Some(found);
            gg.found_gen += 1;
        }
        gg.found_key = Some(solids);
    }
    let edit = (ed.doc.epoch, gg.found_gen);
    let t = terrain.as_deref();
    let found = gg.found.as_ref();
    let area = found.and_then(usable);
    let floor = found.and_then(|f| f.shell.as_ref().map(|s| s.lo[2])).unwrap_or(0.0);
    let c = crate::scene::to_source(gt.translation());
    let (cx, cy) = (c[0] as f64, c[1] as f64);
    let above = (c[2] as f64 - ground(t, found, cx, cy, floor)).abs().max(64.0);
    // where the camera looks on the ground: the distances are written along lines through it
    let f = crate::scene::to_source(gt.forward().as_vec3());
    let ahead = if f[2] < -0.05 { (above / -f[2] as f64).min(above * 8.0) } else { above * 4.0 };
    let look = [cx + f[0] as f64 * ahead, cy + f[1] as f64 * ahead];
    // about a dozen lines across what the camera sees from its height
    let want = above * 0.25 / UNITS_PER_M as f64;
    let mut si = STEPS.iter().position(|&m| m >= want).unwrap_or(STEPS.len() - 1);
    let reach = (above * 10.0).clamp(1536.0, 14000.0);
    while si + 1 < STEPS.len() && 2.0 * reach / (STEPS[si] * UNITS_PER_M as f64) > 90.0 {
        si += 1;
    }
    let step_m = STEPS[si];
    let step = step_m * UNITS_PER_M as f64;
    let cell_w = reach / 4.0;
    let key = Key { cell: ((cx / cell_w).floor() as i64, (cy / cell_w).floor() as i64, (look[0] / cell_w).floor() as i64, (look[1] / cell_w).floor() as i64), step: si as u32, edit, terrain: t.map_or(0, |t| t.rev) };
    if gg.key == Some(key) {
        return;
    }
    // lines run from the edge of the usable area, so its corner reads 0 m
    let origin = area.map_or([0.0, 0.0], |a| [a[0], a[1]]);
    let mut lo = [cx - reach, cy - reach];
    let mut hi = [cx + reach, cy + reach];
    if let Some(a) = area {
        lo = [lo[0].max(a[0]), lo[1].max(a[1])];
        hi = [hi[0].min(a[2]), hi[1].min(a[3])];
    }
    let mut lines = Vec::new();
    let mut labels = Vec::new();
    if lo[0] < hi[0] && lo[1] < hi[1] {
        let sample = (step / 4.0).max((hi[0] - lo[0]).max(hi[1] - lo[1]) / 160.0).max(16.0);
        let major = if step_m >= 10.0 { 5 } else { 10 };
        let along = |a: f64, b: f64| -> Vec<f64> {
            let n = ((b - a) / sample).ceil().max(1.0) as usize;
            (0..=n).map(|k| a + (b - a) * k as f64 / n as f64).collect()
        };
        for axis in 0..2 {
            let k0 = ((lo[axis] - origin[axis]) / step).ceil() as i64;
            let k1 = ((hi[axis] - origin[axis]) / step).floor() as i64;
            let other = 1 - axis;
            // the label row runs through the point the camera looks at, held inside the drawn square
            let at = look[other].clamp(lo[other], hi[other]);
            for k in k0..=k1 {
                let v = origin[axis] + k as f64 * step;
                let pts: Vec<Vec3> = along(lo[other], hi[other])
                    .into_iter()
                    .map(|w| {
                        let (x, y) = if axis == 0 { (v, w) } else { (w, v) };
                        Vec3::from_array(to_bevy([x, y, ground(t, found, x, y, floor) + LIFT]))
                    })
                    .collect();
                let is_major = k % major == 0;
                lines.push((pts, is_major));
                if is_major || step_m >= 5.0 || k % 2 == 0 {
                    let (x, y) = if axis == 0 { (v, at) } else { (at, v) };
                    labels.push((Vec3::from_array(to_bevy([x, y, ground(t, found, x, y, floor) + LIFT])), metres(k as f64 * step_m)));
                }
            }
        }
    }
    let mut edge = Vec::new();
    if let Some(a) = area {
        let corners = [[a[0], a[1]], [a[2], a[1]], [a[2], a[3]], [a[0], a[3]], [a[0], a[1]]];
        for w in corners.windows(2) {
            let len = ((w[1][0] - w[0][0]).abs()).max((w[1][1] - w[0][1]).abs());
            let n = (len / 128.0).ceil().clamp(1.0, 256.0) as usize;
            edge.push(
                (0..=n)
                    .map(|k| {
                        let s = k as f64 / n as f64;
                        let (x, y) = (w[0][0] + (w[1][0] - w[0][0]) * s, w[0][1] + (w[1][1] - w[0][1]) * s);
                        Vec3::from_array(to_bevy([x, y, ground(t, found, x, y, floor) + LIFT * 2.0]))
                    })
                    .collect(),
            );
        }
        let size = format!("Размер карты: {} × {}", metres(((a[2] - a[0]) / UNITS_PER_M as f64).round()), metres(((a[3] - a[1]) / UNITS_PER_M as f64).round()));
        // on the edge, at the point of it nearest to where the camera looks
        let (x, y) = (look[0].clamp(a[0], a[2]), look[1].clamp(a[1], a[3]));
        let (x, y) = if (x - a[0]).min(a[2] - x) < (y - a[1]).min(a[3] - y) {
            (if x - a[0] < a[2] - x { a[0] } else { a[2] }, y)
        } else {
            (x, if y - a[1] < a[3] - y { a[1] } else { a[3] })
        };
        labels.push((Vec3::from_array(to_bevy([x, y, ground(t, found, x, y, floor) + LIFT * 2.0])), size));
    }
    gg.drawn = lines.len();
    gg.lines = lines;
    gg.edge = edge;
    gg.labels = labels;
    gg.spacing_m = step_m;
    gg.area = area;
    gg.key = Some(key);
    gg.stale = true;
}

/// Puts fresh lines into the two meshes, keeps their widths with the window's scale and removes them
/// when the grid is off.
fn meshes(
    mut commands: Commands,
    set: Res<Settings>,
    mut gg: ResMut<GroundGrid>,
    mut assets: ResMut<Assets<GizmoAsset>>,
    mut have: Query<(Entity, &GridMesh, &mut Gizmo)>,
    win: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    if !set.ground_grid || gg.key.is_none() {
        for (e, _, _) in &have {
            commands.entity(e).despawn();
        }
        gg.stale = true;
        return;
    }
    let scale = win.iter().next().map_or(1.0, |w| w.scale_factor());
    for (_, m, mut g) in &mut have {
        let w = if *m == GridMesh::Shade { SHADE_W } else { LINE_W } * scale;
        if (g.line_config.width - w).abs() > 1e-3 {
            g.line_config.width = w;
        }
    }
    if !gg.stale && !have.is_empty() {
        return;
    }
    gg.stale = false;
    let mut shade = GizmoAsset::default();
    let mut line = GizmoAsset::default();
    for (pts, major) in &gg.lines {
        shade.linestrip(pts.iter().copied(), SHADE);
        line.linestrip(pts.iter().copied(), if *major { MAJOR } else { MINOR });
    }
    for pts in &gg.edge {
        // the edge twice as heavy: shade, then the line drawn twice a hair apart
        shade.linestrip(pts.iter().copied(), SHADE.with_alpha(0.8));
        line.linestrip(pts.iter().copied(), EDGE);
        line.linestrip(pts.iter().map(|p| *p + Vec3::Y * EDGE_W), EDGE);
    }
    let mut shade = Some(assets.add(shade));
    let mut line = Some(assets.add(line));
    for (_, m, mut g) in &mut have {
        if let Some(h) = if *m == GridMesh::Shade { shade.take() } else { line.take() } {
            g.handle = h;
        }
    }
    for (m, h, w, bias) in [(GridMesh::Shade, shade, SHADE_W, -0.001), (GridMesh::Line, line, LINE_W, -0.002)] {
        if let Some(handle) = h {
            commands.spawn((m, Gizmo { handle, line_config: GizmoLineConfig { width: w * scale, ..default() }, depth_bias: bias }));
        }
    }
}

fn labels(
    mut contexts: bevy_egui::EguiContexts,
    set: Res<Settings>,
    gg: Res<GroundGrid>,
    cam: Query<(&Camera, &GlobalTransform), With<crate::MainCam>>,
    uis: Option<Res<crate::ui::UiState>>,
) -> Result {
    if !set.ground_grid || gg.labels.is_empty() {
        return Ok(());
    }
    let Some(u) = uis else { return Ok(()) };
    let Some(view) = u.view_rect else { return Ok(()) };
    let Ok((cam, gt)) = cam.single() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2()).shrink(4.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("ground_grid"))).with_clip_rect(view);
    let font = egui::FontId::proportional(12.0);
    let mut taken: Vec<egui::Rect> = Vec::new();
    // the map's size first, so a distance never covers it
    for (p, text) in gg.labels.iter().rev() {
        let Ok(s) = cam.world_to_viewport(gt, *p) else { continue };
        let at = egui::pos2(s.x / zoom, s.y / zoom);
        if !view.contains(at) {
            continue;
        }
        let gal = painter.layout_no_wrap(text.clone(), font.clone(), egui::Color32::WHITE);
        let r = egui::Rect::from_min_size(at + egui::vec2(4.0, -gal.size().y - 4.0), gal.size()).expand2(egui::vec2(4.0, 2.0));
        if taken.iter().any(|t| t.intersects(r)) {
            continue;
        }
        taken.push(r);
        painter.rect_filled(r, 3, egui::Color32::from_black_alpha(150));
        painter.galley(r.min + egui::vec2(4.0, 2.0), gal, egui::Color32::WHITE);
    }
    Ok(())
}
