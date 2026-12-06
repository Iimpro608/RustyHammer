//! The note over a map made elsewhere: what in it the editor does not show, and that saving keeps it.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme::{self, ACCENT, TEXT, TEXT_DIM};

pub fn system(mut contexts: EguiContexts, u: Res<UiState>, s: Res<crate::app::Session>, mut more: Local<bool>) -> Result {
    let Some((_, items)) = crate::foreign::note() else { return Ok(()) };
    if s.start {
        return Ok(());
    }
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let mut ok = false;
    egui::Area::new(egui::Id::new("foreign_note"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::LEFT_TOP)
        .fixed_pos(egui::pos2(view.left() + 12.0, view.top() + 12.0))
        .show(&ctx, |ui| {
            let r = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(380.0_f32.min(view.width() - 44.0).max(200.0));
                ui.label(egui::RichText::new("Неизвестное, сохранено как есть").size(14.5).color(ACCENT));
                ui.label(egui::RichText::new("В карте есть то, что редактор не показывает или не правит. Оно не теряется: при сохранении записывается так, как было в файле.").size(12.5).color(TEXT_DIM));
                if *more {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for i in &items {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{}", i.count)).size(12.5).color(TEXT).strong());
                                ui.label(egui::RichText::new(&i.label).size(12.5).color(TEXT));
                            });
                        }
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let r = ui.button(if *more { "Свернуть" } else { "Что именно?" });
                    theme::mark(ui.ctx(), "foreign:more", r.rect);
                    if r.clicked() {
                        *more = !*more;
                    }
                    let r = ui.button("Понятно");
                    theme::mark(ui.ctx(), "foreign:ok", r.rect);
                    if r.clicked() {
                        ok = true;
                    }
                });
            });
            theme::mark(ui.ctx(), "foreign:note", r.response.rect);
        });
    if ok {
        *more = false;
        crate::foreign::close_note();
    }
    Ok(())
}

/// Outlines past this distance are not drawn, units. A name is written only for what is close (`NAME_DIST`) or
/// under the cursor (`CURSOR_PX`), at most `NAMES` of them; the rest get a dot: a map can hold hundreds of decals,
/// and their names laid over the view hid it.
const LINE_DIST: f32 = 9000.0;
const NAME_DIST: f32 = 700.0;
const CURSOR_PX: f32 = 90.0;
const NAMES: usize = 12;
const DOT_DIST: f32 = 4000.0;

/// Instance contents, overlays and decals of a map made elsewhere, as thin outlines with a plain name over
/// the 3D view; drawn only, never picked.
pub fn outlines(ctx: &egui::Context, u: &UiState, view_rect: egui::Rect, cam: &Camera, gt: &GlobalTransform, view: &crate::editor::ViewState) {
    use crate::foreign::Kind;
    let shapes = crate::foreign::shapes();
    if shapes.is_empty() {
        *crate::foreign::DRAWN.lock().unwrap() = (0, 0, 0);
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "foreign_outlines".into())).with_clip_rect(view_rect);
    let eye = gt.translation();
    let fwd = gt.forward().as_vec3();
    let project = |p: Vec3| ((p - eye).dot(fwd) > 1.0).then(|| cam.world_to_viewport(gt, p).ok()).flatten().map(|s| egui::pos2(s.x / u.zoom, s.y / u.zoom));
    let colour = |k: Kind| match k {
        Kind::Instance => egui::Color32::from_rgba_unmultiplied(120, 200, 230, 190),
        Kind::Overlay => egui::Color32::from_rgba_unmultiplied(205, 160, 255, 200),
        Kind::Decal => egui::Color32::from_rgba_unmultiplied(255, 175, 110, 220),
    };
    let (mut lines, mut names) = (0, Vec::new());
    for s in shapes.iter() {
        if view.hidden.contains(&s.id) {
            continue;
        }
        let d = s.anchor.distance(eye);
        let near = s.lines.iter().any(|l| l[0].distance(eye) < LINE_DIST);
        if !near {
            continue;
        }
        let stroke = egui::Stroke::new(1.2, colour(s.kind));
        for l in &s.lines {
            if let (Some(a), Some(b)) = (project(l[0]), project(l[1])) {
                painter.line_segment([a, b], stroke);
                lines += 1;
            }
        }
        if d < DOT_DIST {
            if let Some(q) = project(s.anchor) {
                if view_rect.contains(q) {
                    names.push((d, q, s));
                }
            }
        }
    }
    let cursor = u.cursor.map(|c| egui::pos2(c.x / u.zoom, c.y / u.zoom)).filter(|c| view_rect.contains(*c));
    let near_cursor = |q: egui::Pos2| cursor.is_some_and(|c| c.distance(q) < CURSOR_PX);
    let mut dots = 0;
    names.retain(|(d, q, s)| {
        if *d < NAME_DIST || near_cursor(*q) {
            return true;
        }
        painter.circle_filled(*q, 2.5, colour(s.kind).to_opaque());
        dots += 1;
        false
    });
    // under the cursor first, then the nearest
    names.sort_by(|a, b| (!near_cursor(a.1)).cmp(&!near_cursor(b.1)).then(a.0.total_cmp(&b.0)));
    // nearest first; a name that would cover one already drawn is left out
    let mut placed: Vec<egui::Rect> = Vec::new();
    for (_, q, s) in &names {
        if placed.len() >= NAMES {
            break;
        }
        let font = egui::FontId::proportional(12.0);
        let col = if s.missing { theme::WARN } else { colour(s.kind).to_opaque() };
        let g = painter.layout_no_wrap(s.label.clone(), font, col);
        let r = egui::Rect::from_center_size(*q - egui::vec2(0.0, 12.0 + g.size().y / 2.0), g.size() + egui::vec2(10.0, 4.0));
        if placed.iter().any(|p| p.intersects(r)) {
            continue;
        }
        placed.push(r);
        theme::over_view_box(&painter, r, 4.0);
        painter.galley(r.min + egui::vec2(5.0, 2.0), g, col);
    }
    *crate::foreign::DRAWN.lock().unwrap() = (lines, placed.len(), dots);
}
