//! What kind of surface is under the cursor when it is not a thing: «Рельеф», «Вода» or «Блок», as a label
//! next to the cursor, so a hump of terrain is told from a rock model at a glance.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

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
        // a drag has its own readout by the cursor
        (matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate) && u.drag.is_none() && u.frame.over.is_none(), u.over_ui)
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
    brushes: Option<Res<crate::brushes::Brushes>>,
    mut actions: ResMut<crate::actions::Actions>,
    mut td: ResMut<crate::disp_new::TerrainDraw>,
    disp: Res<crate::disp_make::DispUi>,
    shapes: Res<crate::shapes::Shapes>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if let Some(b) = &brushes {
        crate::disp_stale::modal(&ctx, b, &mut actions);
    }
    if actions.ui_report.is_object() {
        let t = &u.terrain;
        actions.ui_report["terrain_tool"] = serde_json::json!({
            "brush": t.brush.code(), "radius": t.radius, "strength": t.strength, "follow": t.follow,
            "paint_second": t.paint_second, "pair": t.pair.as_ref().map(|p| serde_json::json!([p.1, p.2])),
            "at": stroke.at, "stroking": stroke.id.is_some(), "dabs": stroke.dabs, "smoothing": stroke.smoothing,
            "swatch": t.swatch, "swatches": t.swatches, "hard": t.hard, "ask": t.ask, "ask_square": t.ask.as_ref().and(crate::sculpt::rim_box(&t.ask_rim)), "allow": t.allow, "note": t.note, "auto_roles": t.auto_roles,
            "ramp_width": t.ramp_width, "ramp_a": t.ramp_a, "ramp_said": t.ramp_said, "stamp": t.stamp.code(), "stamp_yaw": t.stamp_yaw,
            "path_pts": t.path_pts, "path_width": t.path_width, "path_swatch": t.path_swatch, "path_pick": t.path_pick,
            "falloff": t.falloff.code(), "mirror": t.mirror.code(), "level_z": t.level_z, "level_pick": t.level_pick,
            "erode_busy": t.erode_busy, "erode_said": t.erode_said, "wheel_said": t.wheel_said.as_ref().filter(|(_, at)| at.elapsed().as_millis() < 1200).map(|(s, _)| s.clone()), "auto_said": t.auto_said, "auto_rules": serde_json::json!({"slope": t.auto_rules.slope, "high": t.auto_rules.high}),
        });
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
            let r = egui::Rect::from_min_size(cp + egui::vec2(18.0, -34.0), g.size() + egui::vec2(16.0, 8.0));
            painter.rect(r, 6, theme::OVER_VIEW, egui::Stroke::new(1.0, theme::ACCENT), egui::StrokeKind::Inside);
            painter.galley(r.min + egui::vec2(8.0, 4.0), g, theme::ACCENT);
            theme::mark(&ctx, "terrain:wheel_said", r);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    if let (true, Some(c)) = (shapes.leading(), u.cursor) {
        let cp = egui::pos2(c.x / u.zoom, c.y / u.zoom);
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, "ditch_hint".into()));
        let g = painter.layout_no_wrap("Отпустите — выкопать · ПКМ или Esc — отмена".into(), egui::FontId::proportional(14.0), TEXT);
        let r = egui::Rect::from_min_size(cp + egui::vec2(18.0, 16.0), g.size() + egui::vec2(16.0, 8.0));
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
    let r = egui::Rect::from_min_size(cp + egui::vec2(16.0, 14.0), egui::vec2(w, 24.0));
    painter.rect(r, 6, theme::OVER_VIEW, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    icons::paint(&painter, egui::Rect::from_center_size(r.left_center() + egui::vec2(14.0, 0.0), egui::vec2(14.0, 14.0)), s.kind.icon(), kind_tint(s.kind), &u.icons);
    painter.galley(r.left_center() + egui::vec2(26.0, -g.size().y / 2.0), g, TEXT);
    theme::mark(&ctx, "surface_label", r);
    if actions.ui_report.is_object() {
        actions.ui_report["surface_label"] = serde_json::json!(true);
    }
    Ok(())
}

/// The card of the «Рельеф» tool above the panel.
pub fn options(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::Brush;
    theme::section(ui, "Кисть «Рельеф»");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for b in Brush::ALL {
            let r = theme::chip(ui, &u.icons, None, b.label(), None, u.terrain.brush == b).on_hover_text(b.tip());
            theme::mark(ui.ctx(), format!("terrain:brush:{}", b.code()), r.rect);
            if r.clicked() {
                u.terrain.brush = b;
            }
        }
    });
    ui.add_space(4.0);
    if u.terrain.brush == Brush::Ramp {
        ramp_card(ui, u);
    } else if u.terrain.brush == Brush::Trail {
        crate::trail::card(ui, &mut u.terrain);
    } else {
        brush_rows(ui, u);
    }
    if u.terrain.brush == Brush::Stamp {
        stamp_card(ui, u);
    }
    if u.terrain.brush == Brush::Erode {
        crate::erosion::card(ui, &mut u.terrain);
    }
    if u.terrain.brush == Brush::Paint {
        ui.add_space(2.0);
        crate::paint::card(ui, &mut u.terrain);
    }
    if u.terrain.brush == Brush::Auto {
        ui.add_space(2.0);
        let planned = u.terrain.auto_planned;
        crate::autopaint::card(ui, &mut u.terrain, planned);
    }
    // without a palette (no blends on this map) the face's own two textures are the choice
    if u.terrain.brush == Brush::Paint && u.terrain.swatches.is_empty() {
        match &u.terrain.pair {
            Some((_, a, Some(b))) => {
                let (a, b) = (crate::paint::name_of(a), crate::paint::name_of(b));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    let r = theme::chip(ui, &u.icons, None, &format!("к «{a}»"), None, !u.terrain.paint_second).on_hover_text("Красить первой текстурой участка");
                    theme::mark(ui.ctx(), "terrain:paint:first", r.rect);
                    if r.clicked() {
                        u.terrain.paint_second = false;
                    }
                    let r = theme::chip(ui, &u.icons, None, &format!("к «{b}»"), None, u.terrain.paint_second).on_hover_text("Красить второй текстурой участка");
                    theme::mark(ui.ctx(), "terrain:paint:second", r.rect);
                    if r.clicked() {
                        u.terrain.paint_second = true;
                    }
                });
            }
            Some((_, a, None)) => {
                ui.colored_label(theme::WARN, format!("Здесь одна текстура («{}») — смешивать не с чем", crate::paint::name_of(a)));
            }
            None => {
                ui.label(super::kb("Наведите кисть на землю — здесь появятся её две текстуры"));
            }
        }
    }
    let r = ui.checkbox(&mut u.terrain.follow, "вещи идут за землёй").on_hover_text("То, что стояло на изменённой земле, поднимается и опускается вместе с ней");
    theme::mark(ui.ctx(), "terrain:follow", r.rect);
    ui.label(super::kb("Мазок — один шаг отмены · Shift — сгладить"));
    ui.add_space(6.0);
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
    egui::Grid::new("terrain_brush").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb(if stamp { "Размер" } else { "Радиус" }));
        let r = ui.add(egui::DragValue::new(&mut u.terrain.radius).range(RADIUS).speed(4.0).suffix(" ед.")).on_hover_text("Колесо над картой");
        theme::mark(ui.ctx(), "terrain:radius", r.rect);
        ui.end_row();
        ui.label(super::kb(if stamp { "Высота" } else { "Сила" }));
        let r = ui.add(egui::Slider::new(&mut u.terrain.strength, STRENGTH).step_by(1.0)).on_hover_text("Shift+колесо над картой");
        theme::mark(ui.ctx(), "terrain:strength", r.rect);
        ui.end_row();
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
fn tile(ui: &mut egui::Ui, mark: String, on: bool, tip: &str, draw: impl FnOnce(&egui::Painter, egui::Rect, egui::Color32)) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 30.0), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, theme::BG);
    let ink = if on { theme::ACCENT } else { theme::TEXT };
    draw(p, r.shrink(5.0), ink);
    let edge = if on { egui::Stroke::new(2.0, theme::ACCENT) } else { egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }) };
    p.rect_stroke(r, 4.0, edge, egui::StrokeKind::Inside);
    for m in mark.split(' ') {
        theme::mark(ui.ctx(), m.to_string(), r);
    }
    resp.on_hover_text(tip).clicked()
}

fn falloff_row(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::{Brush, Falloff};
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.add_sized([46.0, 30.0], egui::Label::new(super::kb("Край")));
        for f in Falloff::ALL {
            let on = u.terrain.falloff == f;
            // the paint brush's soft and hard edge are two of these
            let also = match (u.terrain.brush == Brush::Paint, f) {
                (true, Falloff::Smooth) => " paint:soft",
                (true, Falloff::Flat) => " paint:hard",
                _ => "",
            };
            let click = tile(ui, format!("terrain:falloff:{}{also}", f.code()), on, f.label(), |p, r, ink| {
                // the brush's profile: strength across the circle, centre in the middle
                let n = 24;
                let mut pts = vec![r.left_bottom()];
                for k in 0..=n {
                    let x = k as f32 / n as f32;
                    let w = f.w(((x - 0.5).abs() * 2.0) as f64) as f32;
                    pts.push(egui::pos2(r.left() + x * r.width(), r.bottom() - w * r.height()));
                }
                pts.push(r.right_bottom());
                p.add(egui::Shape::convex_polygon(pts.clone(), ink.gamma_multiply(0.35), egui::Stroke::NONE));
                p.add(egui::Shape::line(pts[1..pts.len() - 1].to_vec(), egui::Stroke::new(1.5, ink)));
            });
            if click {
                u.terrain.falloff = f;
                u.terrain.hard = f == Falloff::Flat;
            }
        }
    });
}

fn mirror_row(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::sculpt::Mirror;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.add_sized([46.0, 30.0], egui::Label::new(super::kb("Зеркало")));
        for m in Mirror::ALL {
            let on = u.terrain.mirror == m;
            let click = tile(ui, format!("terrain:mirror:{}", m.code()), on, m.tip(), |p, r, ink| {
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
        ui.label(theme::dim("Ось — середина земли карты, видна линией у кисти"));
    }
}

fn level_row(ui: &mut egui::Ui, u: &mut UiState) {
    let t = &mut u.terrain;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        ui.label(super::kb("Высота"));
        let r = ui.selectable_label(t.level_z.is_none(), "где начат мазок").on_hover_text("Земля выравнивается до высоты под кистью в начале мазка");
        theme::mark(ui.ctx(), "terrain:level:start", r.rect);
        if r.clicked() {
            t.level_z = None;
            t.level_pick = false;
        }
        let mut z = t.level_z.unwrap_or(0.0);
        if t.level_z.is_some() {
            let r = ui.add(egui::DragValue::new(&mut z).speed(1.0).suffix(" ед.")).on_hover_text("Можно ввести число");
            theme::mark(ui.ctx(), "terrain:level:value", r.rect);
            if r.changed() {
                t.level_z = Some(z);
            }
        }
        let r = ui.selectable_label(t.level_pick, "Пипетка").on_hover_text("Щёлкните по земле — её высота станет целью. То же: Alt+щелчок");
        theme::mark(ui.ctx(), "terrain:level:pick", r.rect);
        if r.clicked() {
            t.level_pick = !t.level_pick;
        }
    });
    if t.level_pick {
        ui.colored_label(theme::ACCENT, "Щёлкните по земле, чтобы взять высоту");
    }
}

fn ramp_card(ui: &mut egui::Ui, u: &mut UiState) {
    ui.horizontal(|ui| {
        ui.label(super::kb("Ширина"));
        let r = ui.add(egui::Slider::new(&mut u.terrain.ramp_width, crate::shapes::WIDTH).step_by(8.0).suffix(" ед.")).on_hover_text("Колесо над картой");
        theme::mark(ui.ctx(), "terrain:ramp:width", r.rect);
    });
    let hint = if u.terrain.ramp_a.is_some() { "Щёлкните, где склон кончится · Esc — заново" } else { "Щёлкните, где склон начнётся" };
    ui.label(egui::RichText::new(hint).small().color(theme::TEXT_DIM));
    if let Some(s) = &u.terrain.ramp_said {
        let r = ui.colored_label(theme::WARN, s.as_str());
        theme::mark(ui.ctx(), "terrain:ramp:said", r.rect);
    }
}

fn stamp_card(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::shapes::Stamp;
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for s in Stamp::ALL {
            let r = theme::chip(ui, &u.icons, None, s.label(), None, u.terrain.stamp == s);
            theme::mark(ui.ctx(), format!("terrain:stamp:{}", s.code()), r.rect);
            if r.clicked() {
                u.terrain.stamp = s;
            }
        }
    });
    let tip = if u.terrain.stamp == Stamp::Ditch {
        "Зажмите кнопку и ведите мышь — канава пройдёт по следу, длинная и с поворотами; ПКМ или Esc — отмена. Просто щелчок — короткий кусок, R — повернуть его · колесо — ширина"
    } else {
        "Щелчок — поставить · R — повернуть · колесо — размер"
    };
    let r = ui.label(egui::RichText::new(tip).small().color(theme::TEXT_DIM));
    theme::mark(ui.ctx(), "terrain:stamp:tip", r.rect);
}
