//! What kind of surface is under the cursor when it is not a thing: «Рельеф», «Вода» or «Блок», as a label
//! next to the cursor, so a hump of terrain is told from a rock model at a glance.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::prop;
use super::theme::{self, TEXT};
use super::{Tool, UiState};
use crate::brushes::Brushes;
use crate::editor::Editor;
use crate::icons::{self, Icon};
use crate::layers::{self, Layer};
use crate::scene::to_source;
use crate::terrain::Terrain;
use crate::MainCam;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Terrain,
    Water,
    Block,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Terrain => "Рельеф",
            Kind::Water => "Вода",
            Kind::Block => "Блок",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Kind::Terrain => Icon::KindTerrain,
            Kind::Water => Icon::KindWater,
            Kind::Block => Icon::KindBlock,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Kind::Terrain => "terrain",
            Kind::Water => "water",
            Kind::Block => "block",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Surface {
    pub kind: Kind,
    /// The brush (for terrain, the brush whose side is displaced).
    pub solid: u64,
    pub text: String,
}

/// The surface under the cursor, refreshed when the cursor or the map moves.
#[derive(Resource, Default)]
pub struct SurfaceHover {
    pub at: Option<Vec2>,
    pub surface: Option<Surface>,
    key: Option<(Vec2, Vec3, u64, u64)>,
}

/// The owner's name of a project material («снег»), else its plain name («камень»).
fn short(material: &str) -> String {
    if let Some(t) = crate::content::material_title(material) {
        return t.to_lowercase();
    }
    crate::paint::name_of(material)
}

/// What a Bevy-space ray meets first among terrain, water and brushes; entities are not looked at.
pub fn surface_at(world: &World, o: Vec3, d: Vec3) -> Option<Surface> {
    let ter = world.get_resource::<Terrain>().and_then(|t| t.pick(o, d).map(|(i, h)| (i, h, t)));
    let (os, ds) = (to_source(o), to_source(d));
    let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
    let brush = world.get_resource::<Brushes>().and_then(|b| b.ray(os, ds, &HashSet::new(), false).map(|(id, t)| (id, t as f32, b)));
    let water = world.get_resource::<Editor>().and_then(|e| e.water_bvh.ray(o, d, 1e7)).map(|h| h.t);
    let tt = ter.as_ref().map_or(f32::MAX, |x| x.1);
    let bt = brush.as_ref().map_or(f32::MAX, |x| x.1);
    let wt = water.unwrap_or(f32::MAX);
    if tt == f32::MAX && bt == f32::MAX && wt == f32::MAX {
        return None;
    }
    if tt <= bt && tt <= wt {
        let (i, _, t) = ter.unwrap();
        let p = &t.patches[i];
        return Some(Surface { kind: Kind::Terrain, solid: p.solid, text: format!("Рельеф · {}", short(&p.material)) });
    }
    let (id, b) = match brush {
        Some((id, t, b)) if t <= wt + 1.0 => (id, b),
        _ => return Some(Surface { kind: Kind::Water, solid: 0, text: "Вода".into() }),
    };
    let mats = &b.info[&id].key.mats;
    let water_brush = mats.iter().any(|m| layers::of_world(m) == Layer::Water);
    if water_brush {
        return Some(Surface { kind: Kind::Water, solid: id, text: "Вода".into() });
    }
    let m = mats.iter().find(|m| !m.starts_with("TOOLS/")).map(|m| short(m)).unwrap_or_default();
    Some(Surface { kind: Kind::Block, solid: id, text: if m.is_empty() { "Блок".into() } else { format!("Блок · {m}") } })
}

/// Recomputes the surface under the cursor when the cursor, the camera or the terrain changed.
pub fn hover(world: &mut World) {
    if world.get_resource::<Editor>().is_none() {
        return;
    }
    let pos = world.resource::<crate::input::Pointer>().pos;
    let (tool_ok, over_ui) = {
        let u = world.resource::<UiState>();
        // a drag has its own readout by the cursor; while drawing build areas their handles have theirs
        (matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate) && u.drag.is_none() && u.frame.over.is_none() && u.area_tool.is_none(), u.over_ui)
    };
    let Some(pos) = pos.filter(|_| tool_ok && !over_ui) else {
        let mut h = world.resource_mut::<SurfaceHover>();
        h.surface = None;
        h.key = None;
        return;
    };
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let Ok((cam, gt)) = q.single(world) else { return };
    let Ok(r) = cam.viewport_to_world(gt, pos) else { return };
    let trev = world.get_resource::<Terrain>().map_or(0, |t| t.rev);
    let brev = world.get_resource::<Brushes>().map_or(0, |b| b.rev);
    let key = (pos, gt.translation(), trev, brev);
    if world.resource::<SurfaceHover>().key == Some(key) {
        return;
    }
    let s = surface_at(world, r.origin, *r.direction);
    let mut h = world.resource_mut::<SurfaceHover>();
    h.key = Some(key);
    h.at = Some(pos);
    h.surface = s;
}

/// The label next to the cursor, when no thing is under it.
pub fn label(
    mut contexts: EguiContexts,
    mut u: ResMut<UiState>,
    h: Res<SurfaceHover>,
    mut wd: ResMut<crate::water::WaterDraw>,
    view: Res<crate::terrain::TerrainView>,
    stroke: Res<crate::sculpt::Stroke>,
    mut actions: ResMut<crate::actions::Actions>,
    mut td: ResMut<crate::disp_new::TerrainDraw>,
    disp: Res<crate::disp_make::DispUi>,
    shapes: Res<crate::shapes::Shapes>,
    settings: Option<Res<crate::settings::Settings>>,
) -> Result {
    // «Блоки останавливают кисть» lives in the settings file: read once, written back when the card changes it
    if let Some(on) = u.terrain.walls_save.take() {
        let mut m = serde_json::Map::new();
        m.insert("brush_walls".into(), serde_json::Value::Bool(on));
        actions.push(crate::actions::Action::Settings { set: Some(m) });
    } else if let Some(s) = settings.as_ref().filter(|_| !u.terrain.walls_read) {
        u.terrain.walls = s.brush_walls;
        u.terrain.walls_read = true;
    }
    let ctx = contexts.ctx_mut()?.clone();
    if actions.ui_report.is_object() {
        let t = &u.terrain;
        let square = t.square.as_ref().map(|q| serde_json::json!({"at": [q.at.0, q.at.1], "pinned": q.pinned, "tex": q.tex, "shows": q.shows, "box": crate::sculpt::rim_box(&q.rim)}));
        actions.ui_report["terrain_tool"] = serde_json::json!({
            "brush": t.brush.code(), "radius": t.radius, "strength": t.strength, "follow": t.follow, "walls": t.walls,
            "paint_second": t.paint_second, "pair": t.pair.as_ref().map(|p| serde_json::json!([p.1, p.2])),
            "at": stroke.at, "stroking": stroke.id.is_some(), "dabs": stroke.dabs, "smoothing": stroke.smoothing,
            "swatch": t.swatch, "swatches": t.swatches, "hard": t.hard, "ask": t.ask, "ask_square": t.ask.as_ref().and(crate::sculpt::rim_box(&t.ask_rim)), "note": t.note, "pick_other": t.pick_other, "auto_roles": t.auto_roles,
            "ramp_width": t.ramp_width, "ramp_a": t.ramp_a, "ramp_said": t.ramp_said, "stamp": t.stamp.code(), "stamp_yaw": t.stamp_yaw,
            "path_pts": t.path_pts, "path_width": t.path_width, "path_swatch": t.path_swatch, "path_pick": t.path_pick,
            "falloff": t.falloff.code(), "mirror": t.mirror.code(), "level_z": t.level_z, "level_pick": t.level_pick,
            "erode_busy": t.erode_busy, "erode_said": t.erode_said, "wheel_said": t.wheel_said.as_ref().filter(|(_, at)| at.elapsed().as_millis() < 1200).map(|(s, _)| s.clone()), "auto_said": t.auto_said, "auto_rules": serde_json::json!({"slope": t.auto_rules.slope, "high": t.auto_rules.high}),
        });
        let extra = serde_json::json!({"ask_at": t.ask_at, "seams": t.seams, "seam_open": t.seam_open.len(), "square": square, "square_pick": t.square_pick});
        if let (Some(o), Some(x)) = (actions.ui_report["terrain_tool"].as_object_mut(), extra.as_object()) {
            o.extend(x.clone());
        }
        actions.ui_report["surface"] = h.surface.as_ref().map_or(serde_json::Value::Null, |s| serde_json::json!({"kind": s.kind.code(), "solid": s.solid, "text": s.text}));
        actions.ui_report["terrain_view"] = serde_json::json!(view.on);
        actions.ui_report["surface_label"] = serde_json::json!(false);
        actions.ui_report["terrain_new"] = crate::disp_new::state(&td);
        actions.ui_report["water_draw"] = serde_json::json!({"drawing": wd.armed, "start": wd.start, "cur": wd.cur, "depth": wd.depth, "level": wd.level, "rim": wd.rim, "last": wd.last});
    }
    if std::mem::take(&mut u.terrain.create_terrain) {
        actions.push(crate::actions::Action::Disp(crate::disp_make::DispReq { op: "draw".into(), on: Some(true), ..Default::default() }));
    }
    if std::mem::take(&mut u.terrain.create_water) {
        actions.push(crate::actions::Action::Water(crate::water::WaterReq { op: "draw".into(), on: Some(true), ..Default::default() }));
    }
    let vr = u.view_rect.map(|v| egui::Rect::from_min_max((v.min.to_vec2() / u.zoom).to_pos2(), (v.max.to_vec2() / u.zoom).to_pos2()));
    crate::water::overlay(&ctx, &mut wd, &mut actions, vr);
    crate::disp_new::overlay(&ctx, &mut td, disp.power, &mut actions, vr);
    if wd.armed || td.armed {
        return Ok(());
    }
    if let (Some((said, at)), Some(c), crate::ui::Tool::Terrain) = (&u.terrain.wheel_said, u.cursor, &u.tool) {
        if at.elapsed() < std::time::Duration::from_millis(1200) {
            let cp = egui::pos2(c.x / u.zoom, c.y / u.zoom);
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "wheel_said".into()));
            let g = painter.layout_no_wrap(said.clone(), egui::FontId::proportional(15.0), theme::ACCENT);
            let size = g.size() + egui::vec2(16.0, 8.0);
            let v = theme::view_rect();
            let at = cp + egui::vec2(18.0, -34.0);
            let r = egui::Rect::from_min_size(egui::pos2(at.x.min(v.right() - 4.0 - size.x).max(v.left() + 4.0), at.y.min(v.bottom() - 4.0 - size.y).max(v.top() + 4.0)), size);
            painter.rect(r, 6, theme::OVER_VIEW, egui::Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
            painter.galley(r.min + egui::vec2(8.0, 4.0), g, theme::ACCENT);
            theme::mark(&ctx, "terrain:wheel_said", r);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    if let (true, Some(c)) = (shapes.leading(), u.cursor) {
        let cp = egui::pos2(c.x / u.zoom, c.y / u.zoom);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "ditch_hint".into()));
        let g = painter.layout(crate::cmds::fill("Отпустите — выкопать · {mouse:right} или Esc — отмена"), egui::FontId::proportional(14.0), TEXT, theme::hint_wrap());
        let size = g.size() + egui::vec2(16.0, 8.0);
        let r = egui::Rect::from_min_size(theme::beside_cursor(cp, size, egui::vec2(18.0, 16.0)), size);
        painter.rect(r, 6, egui::Color32::from_rgba_unmultiplied(22, 23, 26, 235), egui::Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
        painter.galley(r.min + egui::vec2(8.0, 4.0), g, TEXT);
        theme::mark(&ctx, "terrain:ditch_hint", r);
        return Ok(());
    }
    if !u.overlay.hover.is_empty() || u.overlay.pick.is_some() || u.over_ui {
        return Ok(());
    }
    let (Some(s), Some(c), Some(view)) = (&h.surface, u.cursor, u.view_rect) else { return Ok(()) };
    let cp = egui::pos2(c.x / u.zoom, c.y / u.zoom);
    let vr = egui::Rect::from_min_max((view.min.to_vec2() / u.zoom).to_pos2(), (view.max.to_vec2() / u.zoom).to_pos2());
    if !vr.contains(cp) {
        return Ok(());
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "surface_label".into()));
    let g = painter.layout_no_wrap(s.text.clone(), egui::FontId::proportional(13.0), TEXT);
    let w = g.size().x + 34.0;
    let r = egui::Rect::from_min_size(theme::beside_cursor(cp, egui::vec2(w, 24.0), egui::vec2(16.0, 14.0)), egui::vec2(w, 24.0));
    painter.rect(r, 6, theme::OVER_VIEW, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    icons::paint(&painter, egui::Rect::from_center_size(r.left_center() + egui::vec2(14.0, 0.0), egui::vec2(14.0, 14.0)), s.kind.icon(), kind_tint(s.kind), &u.icons);
    painter.galley(r.left_center() + egui::vec2(26.0, -g.size().y / 2.0), g, TEXT);
    theme::mark(&ctx, "surface_label", r);
    if actions.ui_report.is_object() {
        actions.ui_report["surface_label"] = serde_json::json!(true);
    }
    Ok(())
}

/// The brushes of «Рельеф» in the three things they do.
const BRUSH_GROUPS: [(&str, &[crate::sculpt::Brush]); 3] = {
    use crate::sculpt::Brush::*;
    [("Лепить", &[Raise, Lower, Smooth, Blur, Flatten, Plateau, Noise, Erode]), ("Формы", &[Ramp, Stamp, Trail]), ("Красить", &[Paint, Auto])]
};

/// The card of the «Рельеф» tool above the panel.
pub fn options(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::Brush;
    prop::title(ui, "Кисть «Рельеф»");
    for (name, list) in BRUSH_GROUPS {
        prop::row(ui, name, "", |ui| {
            let cells: Vec<prop::Cell> = list.iter().map(|b| prop::Cell::new(b.label(), format!("terrain:brush:{}", b.code())).tip(b.tip())).collect();
            let cur = u.terrain.brush;
            if let Some(k) = prop::grid(ui, &format!("brush_{name}"), &cells, &|i| list[i] == cur) {
                u.terrain.brush = list[k];
            }
        });
    }
    let b = u.terrain.brush;
    prop::section(ui, b.label());
    if b == Brush::Ramp {
        ramp_card(ui, u);
    } else if b == Brush::Trail {
        crate::trail::card(ui, &mut u.terrain);
    } else {
        brush_rows(ui, u);
    }
    if b == Brush::Stamp {
        stamp_card(ui, u);
    }
    if b == Brush::Erode {
        crate::erosion::card(ui, &mut u.terrain);
    }
    if b == Brush::Paint {
        crate::paint::card(ui, &mut u.terrain);
    }
    if b == Brush::Auto {
        let planned = u.terrain.auto_planned;
        crate::autopaint::card(ui, &mut u.terrain, planned);
    }
    // without a palette (no blends on this map) the face's own two textures are the choice
    if b == Brush::Paint && u.terrain.swatches.is_empty() {
        match &u.terrain.pair {
            Some((_, a, Some(bb))) => {
                let (a, bb) = (crate::paint::name_of(a), crate::paint::name_of(bb));
                prop::row(ui, "Красить", "", |ui| {
                    let cells = [prop::Cell::new(format!("«{a}»"), "terrain:paint:first").tip("Красить первой текстурой участка"), prop::Cell::new(format!("«{bb}»"), "terrain:paint:second").tip("Красить второй текстурой участка")];
                    if let Some(k) = prop::choice(ui, "paint_pair", &cells, Some(u.terrain.paint_second as usize)) {
                        u.terrain.paint_second = k == 1;
                    }
                });
            }
            Some((_, a, None)) => {
                prop::note(ui, format!("Здесь одна текстура («{}»): вторую добавляет «Другая…» выше", crate::paint::name_of(a)));
            }
            None => {
                prop::note(ui, "Наведите кисть на землю — здесь появятся её две текстуры");
            }
        }
    }
    prop::section(ui, "Ещё");
    prop::check(ui, "Вещи", "То, что стояло на изменённой земле, поднимается и опускается вместе с ней", "terrain:follow", &mut u.terrain.follow, "идут за землёй");
    let w = prop::check(ui, "Блоки", "Земля за стеной или другим блоком, если смотреть оттуда, где начат мазок, не меняется", "terrain:walls", &mut u.terrain.walls, "останавливают кисть");
    if w.changed() {
        u.terrain.walls_save = Some(u.terrain.walls);
    }
    prop::note(ui, "Мазок — один шаг отмены · Shift — сгладить");
    prop::buttons(ui, |ui| {
        let n = ui.button("Новый рельеф…").on_hover_text("Нарисовать прямоугольник новой земли, которую можно лепить");
        theme::mark(ui.ctx(), "terrain:new", n.rect);
        if n.clicked() {
            u.terrain.create_terrain = true;
        }
        let b = ui.button("Создать воду…").on_hover_text("Нарисовать озеро или пруд прямоугольником на земле");
        theme::mark(ui.ctx(), "terrain:water", b.rect);
        if b.clicked() {
            u.terrain.create_water = true;
        }
        let f = ui.button("Площадка по точкам…").on_hover_text(crate::cmds::fill("{mouse:left} по углам на земле — земля внутри станет ровной"));
        theme::mark(ui.ctx(), "terrain:flat_points", f.rect);
        if f.clicked() {
            u.extra.cmds.push(crate::cmds::Cmd::FlatPoints);
        }
    });
}

pub fn kind_tint(k: Kind) -> egui::Color32 {
    match k {
        Kind::Terrain => egui::Color32::from_rgb(196, 168, 108),
        Kind::Water => egui::Color32::from_rgb(110, 170, 220),
        Kind::Block => egui::Color32::from_rgb(170, 170, 175),
    }
}

fn brush_rows(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::{Brush, RADIUS, STRENGTH};
    let stamp = u.terrain.brush == Brush::Stamp;
    prop::row(ui, if stamp { "Размер" } else { "Радиус" }, "{mouse:wheel} над картой", |ui| {
        prop::field(ui, "terrain:radius", &mut u.terrain.radius, *RADIUS.start()..=*RADIUS.end(), 4.0, prop::Unit::Units, true);
    });
    prop::row(ui, if stamp { "Высота" } else { "Сила" }, "Shift + {mouse:wheel} над картой", |ui| {
        prop::slider(ui, "terrain:strength", &mut u.terrain.strength, *STRENGTH.start()..=*STRENGTH.end(), 1.0, "");
    });
    if stamp || matches!(u.terrain.brush, Brush::Auto | Brush::Erode) {
        return;
    }
    falloff_row(ui, u);
    if matches!(u.terrain.brush, Brush::Flatten | Brush::Plateau) {
        level_row(ui, u);
    }
    mirror_row(ui, u);
}

/// A small picture tile with a frame; returns the click.
fn tile(ui: &mut egui::Ui, w: f32, mark: String, on: bool, tip: &str, draw: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32)) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if on { theme::ACCENT_BG } else { theme::BG });
    let ink = if on { theme::ACCENT } else { theme::TEXT };
    draw(p, r.shrink(5.0), ink);
    let edge = if on { egui::Stroke::new(1.5, theme::ACCENT) } else { egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }) };
    p.rect_stroke(r, 4.0, edge, egui::StrokeKind::Inside);
    for m in mark.split(' ') {
        theme::mark(ui.ctx(), m.to_string(), r);
    }
    resp.on_hover_text(tip).clicked()
}

/// Width of each of `n` picture tiles across the value column, at most 44.
fn tile_w(ui: &egui::Ui, n: usize) -> f32 {
    ((ui.available_width() - (n - 1) as f32 * prop::GAP) / n as f32).floor().min(44.0)
}

fn falloff_row(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::{Brush, Falloff};
    prop::row(ui, "Край", "Как кисть слабеет от середины к краю", |ui| {
        let w = tile_w(ui, Falloff::ALL.len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = prop::GAP;
            for f in Falloff::ALL {
                let on = u.terrain.falloff == f;
                // the paint brush's soft and hard edge are two of these
                let also = match (u.terrain.brush == Brush::Paint, f) {
                    (true, Falloff::Smooth) => " paint:soft",
                    (true, Falloff::Flat) => " paint:hard",
                    _ => "",
                };
                let click = tile(ui, w, format!("terrain:falloff:{}{also}", f.code()), on, f.label(), |p, r, ink| {
                    // the brush's profile: strength across the circle, centre in the middle
                    let n = 24;
                    let mut pts = vec![r.left_bottom()];
                    for k in 0..=n {
                        let x = k as f32 / n as f32;
                        let w = f.w(((x - 0.5).abs() * 2.0) as f64) as f32;
                        pts.push(egui::pos2(r.left() + x * r.width(), r.bottom() - w * r.height()));
                    }
                    pts.push(r.right_bottom());
                    // the peaks are concave, so the fill is a mesh of columns and the edge single segments:
                    // a polygon or a joined path of them spills a line out of the tile
                    let fill = ink.gamma_multiply(0.35);
                    let mut mesh = egui::Mesh::default();
                    for q in &pts[1..pts.len() - 1] {
                        mesh.colored_vertex(egui::pos2(q.x, r.bottom()), fill);
                        mesh.colored_vertex(*q, fill);
                    }
                    for k in 0..(pts.len() - 3) as u32 {
                        let a = 2 * k;
                        mesh.add_triangle(a, a + 1, a + 3);
                        mesh.add_triangle(a, a + 3, a + 2);
                    }
                    p.add(egui::Shape::mesh(mesh));
                    for s in pts[1..pts.len() - 1].windows(2) {
                        p.line_segment([s[0], s[1]], egui::Stroke::new(1.5, ink));
                    }
                });
                if click {
                    u.terrain.falloff = f;
                    u.terrain.hard = f == Falloff::Flat;
                }
            }
        });
    });
}

fn mirror_row(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::Mirror;
    prop::row(ui, "Зеркало", "Кисть повторяется зеркально на другой половине карты", |ui| {
        let w = tile_w(ui, Mirror::ALL.len());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = prop::GAP;
            for m in Mirror::ALL {
                let on = u.terrain.mirror == m;
                let click = tile(ui, w, format!("terrain:mirror:{}", m.code()), on, m.tip(), |p, r, ink| {
                    // the map from above, the brush as a dot and its copies as rings
                    let sq = egui::Rect::from_center_size(r.center(), egui::vec2(r.height(), r.height()));
                    p.rect_stroke(sq, 2.0, egui::Stroke::new(1.0, ink.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                    let dash = egui::Stroke::new(1.0, ink);
                    if matches!(m, Mirror::X | Mirror::Both) {
                        p.add(egui::Shape::dashed_line(&[sq.center_top(), sq.center_bottom()], dash, 2.0, 2.0));
                    }
                    if matches!(m, Mirror::Y | Mirror::Both) {
                        p.add(egui::Shape::dashed_line(&[sq.left_center(), sq.right_center()], dash, 2.0, 2.0));
                    }
                    let o = egui::vec2(sq.width() * 0.25, sq.height() * 0.25);
                    let c = sq.center();
                    let me = c + egui::vec2(-o.x, -o.y);
                    p.circle_filled(me, 2.5, ink);
                    let mut others = Vec::new();
                    if matches!(m, Mirror::X | Mirror::Both) {
                        others.push(c + egui::vec2(o.x, -o.y));
                    }
                    if matches!(m, Mirror::Y | Mirror::Both) {
                        others.push(c + egui::vec2(-o.x, o.y));
                    }
                    if m == Mirror::Both {
                        others.push(c + o);
                    }
                    for q in others {
                        p.circle_stroke(q, 2.5, egui::Stroke::new(1.0, ink));
                    }
                });
                if click {
                    u.terrain.mirror = m;
                }
            }
        });
        if u.terrain.mirror != crate::sculpt::Mirror::Off {
            prop::note(ui, "Ось — середина земли карты, видна линией у кисти");
        }
    });
}

fn level_row(ui: &mut egui::Ui, u: &mut UiState) {
    let t = &mut u.terrain;
    prop::row(ui, "До высоты", "Высота, к которой тянется земля", |ui| {
        let cells = [
            prop::Cell::new("где начат мазок", "terrain:level:start").tip("Земля выравнивается до высоты под кистью в начале мазка"),
            prop::Cell::new("пипеткой", "terrain:level:pick").tip("Нажмите {mouse:left} по земле — её высота станет целью. То же: Alt + {mouse:left}"),
        ];
        let cur = if t.level_pick { Some(1) } else if t.level_z.is_none() { Some(0) } else { None };
        match prop::choice(ui, "level", &cells, cur) {
            Some(0) => {
                t.level_z = None;
                t.level_pick = false;
            }
            Some(_) => t.level_pick = !t.level_pick,
            None => {}
        }
        if let Some(mut z) = t.level_z {
            let r = prop::field(ui, "terrain:level:value", &mut z, -65536.0..=65536.0, 1.0, prop::Unit::Units, true);
            if r.changed() {
                t.level_z = Some(z);
            }
        }
        if t.level_pick {
            ui.colored_label(theme::ACCENT, crate::cmds::fill("Нажмите {mouse:left} по земле, чтобы взять высоту"));
        }
    });
}

fn ramp_card(ui: &mut egui::Ui, u: &mut UiState) {
    prop::row(ui, "Ширина", "{mouse:wheel} над картой", |ui| {
        prop::slider(ui, "terrain:ramp:width", &mut u.terrain.ramp_width, *crate::shapes::WIDTH.start()..=*crate::shapes::WIDTH.end(), 8.0, " ед.");
    });
    prop::note(ui, if u.terrain.ramp_a.is_some() { "Нажмите {mouse:left}, где склон кончится · Esc — заново" } else { "Нажмите {mouse:left}, где склон начнётся" });
    if let Some(s) = &u.terrain.ramp_said {
        let r = prop::warn(ui, s.as_str());
        theme::mark(ui.ctx(), "terrain:ramp:said", r.rect);
    }
}

fn stamp_card(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::shapes::Stamp;
    prop::row(ui, "Форма", "", |ui| {
        let cells: Vec<prop::Cell> = Stamp::ALL.iter().map(|s| prop::Cell::new(s.label(), format!("terrain:stamp:{}", s.code()))).collect();
        let cur = u.terrain.stamp;
        if let Some(k) = prop::grid(ui, "stamp", &cells, &|i| Stamp::ALL[i] == cur) {
            u.terrain.stamp = Stamp::ALL[k];
        }
    });
    let tip = if u.terrain.stamp == Stamp::Ditch {
        "Зажмите {mouse:left} и тяните — канава пройдёт по следу, длинная и с поворотами; {mouse:right} или Esc — отмена. Просто {mouse:left} — короткий кусок, R — повернуть его · {mouse:wheel} — ширина"
    } else {
        "{mouse:left} — поставить · R — повернуть · {mouse:wheel} — размер"
    };
    let r = prop::note(ui, tip);
    theme::mark(ui.ctx(), "terrain:stamp:tip", r.rect);
}
