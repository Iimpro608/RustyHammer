//! The «Границы мира» window: the map from above and from the side against the engine's ±16384, with the
//! playable box's edges to drag.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use egui::{Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};

use super::theme::{self, ACCENT, TEXT, TEXT_DIM, TEXT_FAINT};
use crate::actions::{Action, Actions};
use crate::bounds::{self, BoundsReq, BoundsState, LIMIT};
use crate::disp_make::TILE;

const LIMIT_COL: Color32 = Color32::from_rgb(220, 86, 72);
const THINGS: Color32 = Color32::from_rgb(150, 150, 160);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Edge {
    XMin,
    XMax,
    YMin,
    YMax,
    Top,
}

impl Edge {
    fn code(self) -> &'static str {
        match self {
            Edge::XMin => "west",
            Edge::XMax => "east",
            Edge::YMin => "south",
            Edge::YMax => "north",
            Edge::Top => "top",
        }
    }
}

#[derive(Default)]
pub struct Drag {
    edge: Option<Edge>,
    stroke: u64,
    /// Last box asked for in this drag, on the square grid: (lo, hi, top).
    sent: Option<([f64; 2], [f64; 2], f64)>,
    /// The top view's half-width in units, held while a drag lasts so the pointer keeps its place.
    span: Option<f64>,
}

fn fmt(v: f64) -> String {
    crate::limits::fmt_n(v)
}

pub fn system(mut contexts: EguiContexts, st: Res<BoundsState>, mut actions: ResMut<Actions>, s: Res<crate::app::Session>, mut drag: Local<Drag>) -> Result {
    if !bounds::is_open() {
        return Ok(());
    }
    if s.start {
        bounds::set_open(false);
        return Ok(());
    }
    let Some(f) = st.found.clone() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = true;
    let win = egui::Window::new("Границы мира")
        .id(egui::Id::new("world_bounds"))
        .constrain_to(theme::work_rect())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(theme::work_rect().left_top() + vec2(24.0, 24.0));
    theme::fit_window(&ctx, win, egui::Id::new("world_bounds"))
        .show(&ctx, |ui| {
            // the two pictures shrink on a short window so everything stays in sight
            let work_h = theme::work_rect().height();
            let tight = work_h < 720.0;
            let side_h = if tight { 72.0 } else { 120.0 };
            let w = (work_h - if tight { 330.0 } else { 360.0 }).clamp(200.0, 400.0);
            ui.set_width(w);
            theme::mark(ui.ctx(), "bounds:window", ui.max_rect());
            let Some(sh) = f.shell.clone() else {
                ui.label(egui::RichText::new("У этой карты нет неба-коробки, какую делает «Новая карта», — границы здесь только показываются.").size(14.0).color(TEXT_DIM));
                ui.add_space(6.0);
                ui.label(egui::RichText::new(format!("Самая дальняя точка — {} от центра; предел движка — ±16 384.", fmt(f.reach))).size(14.0).color(if f.reach > LIMIT { LIMIT_COL } else { TEXT }));
                return;
            };
            let (wx, wy) = (sh.hi[0] - sh.lo[0], sh.hi[1] - sh.lo[1]);
            ui.label(egui::RichText::new(format!("Игровое поле {} × {}, небо на высоте {}", fmt(wx), fmt(wy), fmt(sh.hi[2]))).size(16.0).color(TEXT));
            let hint = crate::cmds::fill(if tight {
                "Зажмите {mouse:left} на жёлтом крае и тяните. Отменить — {key:edit.undo}."
            } else {
                "Зажмите {mouse:left} на жёлтом крае и тяните: карта растёт или сжимается квадратами земли по 512, небо идёт следом. Красная рамка — предел движка ±16 384. Отменить — {key:edit.undo}."
            });
            ui.label(egui::RichText::new(hint).size(13.0).color(TEXT_DIM));
            ui.add_space(6.0);

            // from above
            let (rect, _) = ui.allocate_exact_size(vec2(w, w), Sense::hover());
            theme::mark(ui.ctx(), "bounds:top_view", rect);
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 6.0, Color32::from_rgb(17, 18, 20));
            let mut far = [sh.lo[0], sh.lo[1], sh.hi[0], sh.hi[1]].iter().fold(0f64, |a, v| a.max(v.abs()));
            if let Some((l, h)) = f.content {
                far = [l[0], l[1], h[0], h[1]].iter().fold(far, |a, v| a.max(v.abs()));
            }
            let span = *drag.span.get_or_insert_with(|| (far * 1.6).clamp(3072.0, LIMIT * 1.06));
            if drag.edge.is_none() {
                drag.span = None;
            }
            let k = (rect.width() / 2.0) as f64 / span;
            let c = rect.center();
            let sp = |x: f64, y: f64| pos2(c.x + (x * k) as f32, c.y - (y * k) as f32);
            let back = |q: Pos2| ((q.x - c.x) as f64 / k, -((q.y - c.y) as f64) / k);
            let lim = Rect::from_two_pos(sp(-LIMIT, -LIMIT), sp(LIMIT, LIMIT));
            p.rect_stroke(lim, 0.0, Stroke::new(1.5, LIMIT_COL), egui::StrokeKind::Middle);
            if rect.contains(lim.left_top() + vec2(2.0, 2.0)) {
                p.text(lim.left_top() + vec2(4.0, 3.0), egui::Align2::LEFT_TOP, "предел движка", egui::FontId::proportional(12.0), LIMIT_COL);
            } else {
                p.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, format!("до предела движка ещё {}", fmt(LIMIT - far)), egui::FontId::proportional(12.0), LIMIT_COL);
            }
            p.line_segment([sp(-LIMIT, 0.0), sp(LIMIT, 0.0)], Stroke::new(1.0, Color32::from_white_alpha(14)));
            p.line_segment([sp(0.0, -LIMIT), sp(0.0, LIMIT)], Stroke::new(1.0, Color32::from_white_alpha(14)));
            // the other tiers' boxes: the edges stop short of them
            for o in f.shells.iter().filter(|o| o.lo != sh.lo || o.hi != sh.hi) {
                let r = Rect::from_two_pos(sp(o.lo[0], o.lo[1]), sp(o.hi[0], o.hi[1]));
                p.rect_stroke(r, 0.0, Stroke::new(1.0, TEXT_FAINT), egui::StrokeKind::Middle);
            }
            let field = Rect::from_two_pos(sp(sh.lo[0], sh.lo[1]), sp(sh.hi[0], sh.hi[1]));
            p.rect_filled(field, 0.0, Color32::from_rgba_unmultiplied(110, 120, 70, 70));
            // ground squares, once they are big enough to see
            if (TILE * k) as f32 >= 5.0 {
                let mut x = sh.lo[0] + TILE;
                while x < sh.hi[0] - 1.0 {
                    p.line_segment([sp(x, sh.lo[1]), sp(x, sh.hi[1])], Stroke::new(1.0, Color32::from_black_alpha(60)));
                    x += TILE;
                }
                let mut y = sh.lo[1] + TILE;
                while y < sh.hi[1] - 1.0 {
                    p.line_segment([sp(sh.lo[0], y), sp(sh.hi[0], y)], Stroke::new(1.0, Color32::from_black_alpha(60)));
                    y += TILE;
                }
            }
            if let Some((cl, ch)) = f.content {
                let r = Rect::from_two_pos(sp(cl[0], cl[1]), sp(ch[0], ch[1]));
                p.rect_stroke(r.expand(1.0), 2.0, Stroke::new(1.0, THINGS), egui::StrokeKind::Middle);
            }
            p.rect_stroke(field, 0.0, Stroke::new(2.0, ACCENT), egui::StrokeKind::Middle);

            let mut want: Option<([f64; 2], [f64; 2], f64)> = None;
            let cur = ([sh.lo[0], sh.lo[1]], [sh.hi[0], sh.hi[1]], sh.hi[2]);
            let base = drag.sent.unwrap_or(cur);
            for e in [Edge::XMin, Edge::XMax, Edge::YMin, Edge::YMax] {
                let (a, b) = match e {
                    Edge::XMin => (field.left_top(), field.left_bottom()),
                    Edge::XMax => (field.right_top(), field.right_bottom()),
                    Edge::YMin => (field.left_bottom(), field.right_bottom()),
                    Edge::YMax | Edge::Top => (field.left_top(), field.right_top()),
                };
                let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
                // the knob on the edge's middle is the target; a box this small at this zoom is only a few pixels
                let knob = Rect::from_center_size(mid, vec2(22.0, 22.0));
                let r = ui.interact(knob, ui.id().with(("bounds_edge", e.code())), Sense::drag());
                theme::mark(ui.ctx(), format!("bounds:edge:{}", e.code()), knob);
                let hot = r.hovered() || r.dragged();
                p.circle(mid, if hot { 8.0 } else { 6.5 }, if hot { ACCENT } else { Color32::from_rgb(40, 36, 28) }, Stroke::new(2.0, ACCENT));
                if hot {
                    ui.ctx().set_cursor_icon(if matches!(e, Edge::XMin | Edge::XMax) { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
                }
                if r.drag_started() {
                    drag.edge = Some(e);
                    drag.stroke = rand_stroke();
                    drag.sent = None;
                }
                if r.dragged() && drag.edge == Some(e) {
                    if let Some(q) = r.interact_pointer_pos() {
                        let (x, y) = back(q);
                        let (mut lo, mut hi, top) = base;
                        match e {
                            Edge::XMin => lo[0] = x,
                            Edge::XMax => hi[0] = x,
                            Edge::YMin => lo[1] = y,
                            Edge::YMax => hi[1] = y,
                            Edge::Top => {}
                        }
                        want = Some((lo, hi, top));
                    }
                }
                if r.drag_stopped() {
                    drag.edge = None;
                    drag.sent = None;
                }
            }
            let legend = if f.shells.len() > 1 { "сверху · серая рамка — вещи, тонкая — другие ярусы" } else { "сверху · серая рамка — вещи" };
            p.text(rect.left_bottom() + vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, legend, egui::FontId::proportional(11.5), TEXT_FAINT);

            // from the side: the sky's height
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(w, side_h), Sense::hover());
            theme::mark(ui.ctx(), "bounds:side_view", rect);
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 6.0, Color32::from_rgb(17, 18, 20));
            let zk = (rect.height() - 16.0) as f64 / (LIMIT - sh.lo[2] + 512.0);
            let zp = |x: f64, z: f64| pos2(c.x + (x * k) as f32, rect.bottom() - 8.0 - ((z - sh.lo[2]) * zk) as f32);
            let zback = |q: Pos2| (rect.bottom() - 8.0 - q.y) as f64 / zk + sh.lo[2];
            p.line_segment([zp(-LIMIT, LIMIT), zp(LIMIT, LIMIT)], Stroke::new(1.5, LIMIT_COL));
            let air = Rect::from_two_pos(zp(sh.lo[0], sh.lo[2]), zp(sh.hi[0], sh.hi[2]));
            p.rect_filled(air, 0.0, Color32::from_rgba_unmultiplied(90, 110, 140, 50));
            p.rect_filled(Rect::from_two_pos(zp(sh.lo[0], sh.lo[2]), zp(sh.hi[0], 0.0)).expand2(vec2(0.0, 1.0)), 0.0, Color32::from_rgb(96, 104, 64));
            p.rect_stroke(air, 0.0, Stroke::new(2.0, ACCENT), egui::StrokeKind::Middle);
            let mid = pos2(air.center().x, air.top());
            let knob = Rect::from_center_size(mid, vec2(22.0, 22.0));
            let r = ui.interact(knob, ui.id().with(("bounds_edge", "top")), Sense::drag());
            theme::mark(ui.ctx(), "bounds:edge:top", knob);
            let hot = r.hovered() || r.dragged();
            p.circle(mid, if hot { 8.0 } else { 6.5 }, if hot { ACCENT } else { Color32::from_rgb(40, 36, 28) }, Stroke::new(2.0, ACCENT));
            if hot {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if r.drag_started() {
                drag.edge = Some(Edge::Top);
                drag.stroke = rand_stroke();
                drag.sent = None;
            }
            if r.dragged() && drag.edge == Some(Edge::Top) {
                if let Some(q) = r.interact_pointer_pos() {
                    let (lo, hi, _) = base;
                    want = Some((lo, hi, zback(q)));
                }
            }
            if r.drag_stopped() {
                drag.edge = None;
                drag.sent = None;
            }
            p.text(rect.left_bottom() + vec2(6.0, -3.0), egui::Align2::LEFT_BOTTOM, "сбоку", egui::FontId::proportional(11.5), TEXT_FAINT);

            if let Some((lo, hi, top)) = want {
                // only a move that lands on another square or sky step reaches the map
                if bounds::fit(&f, lo, hi, top).is_some() {
                    // keyed on where the pointer is, not where the edge stopped: an ask past a stop still
                    // reaches the command, which says why the edge stays
                    let g = |v: f64| (v / TILE).round() * TILE;
                    let key = (lo.map(g), hi.map(g), (top / bounds::SKY_STEP).round() * bounds::SKY_STEP);
                    if Some(key) != drag.sent && (drag.sent.is_some() || key != cur) {
                        drag.sent = Some(key);
                        // the raw ask goes, so the command can tell where it stopped short and why
                        actions.push(Action::Bounds(BoundsReq { lo: Some(lo), hi: Some(hi), top: Some(top), stroke: Some(drag.stroke), show: None }));
                    }
                }
            }
            ui.add_space(6.0);
            let tiles = f.tiles.len();
            ui.label(egui::RichText::new(format!("Квадратов земли: {tiles}")).size(13.0).color(TEXT_DIM));
            if let Some(n) = &st.note {
                ui.label(egui::RichText::new(n).size(13.0).color(theme::WARN));
            }
        });
    if !open {
        bounds::set_open(false);
    }
    Ok(())
}

fn rand_stroke() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1
}
