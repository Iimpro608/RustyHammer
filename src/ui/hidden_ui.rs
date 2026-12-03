//! Nothing hidden gets lost: the «Скрыто» chip over the 3D view while anything is hidden or a layer is
//! off, its list, the plate right after a hide, and faint outlines of hidden things when asked for.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Rect, pos2, vec2};

use super::{UiState, theme};
use crate::actions::{Action, Actions};
use crate::brushes::BrushReq;
use crate::cmds::{self, Cmd};
use crate::editor::{Ents, ViewState};
use crate::hidden::HideSteps;
use crate::icons::Icon;
use crate::layers::Layer;
use crate::names;
use crate::settings::Settings;

/// The one tooltip of every «Скрыть» button: what it does and where hidden things are found.
pub fn hide_tip() -> String {
    crate::cmds::fill("Скрыть в редакторе ({key:sel.hide}) — карта и игра не меняются.\nСкрытое — на плашке «Скрыто» внизу вида: там список, «Показать» и «Показать всё» ({key:view.show_all}); {key:edit.undo} тоже возвращает.\nСкрытое не сохраняется: при новом открытии карты всё снова видно.")
}

const PLATE_SECS: f32 = 6.0;

fn show_step(actions: &mut Actions, ents: &[u64], brushes: &[u64]) {
    if !ents.is_empty() {
        actions.push(Action::Show { ids: Some(ents.to_vec()) });
    }
    if !brushes.is_empty() {
        actions.push(Action::Brush(BrushReq { op: "show".into(), ids: Some(brushes.to_vec()), ..Default::default() }));
    }
}

fn layers_text(off: &[Layer]) -> Option<String> {
    match off {
        [] => None,
        [l] => Some(format!("слой {} выключен", l.label())),
        _ => Some(format!("слои {} выключены", off.iter().map(|l| l.label()).collect::<Vec<_>>().join(", "))),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show(ctx: &egui::Context, u: &mut UiState, actions: &mut Actions, view_rect: Rect, steps: Option<&HideSteps>, view: &ViewState, brush_hidden: usize, tex: &HashMap<String, egui::TextureId>, settings: &Settings) {
    let empty = HideSteps::default();
    let steps = steps.unwrap_or(&empty);
    let n_ents = view.hidden.len();
    let n_build = steps.list.iter().filter(|s| !s.brushes.is_empty()).count().max((brush_hidden > 0) as usize);
    let off: Vec<Layer> = Layer::ALL.iter().copied().filter(|l| view.layers_off.contains(l)).collect();

    // the plate right after a hide
    if steps.seq > u.extra.hide_seen {
        u.extra.hide_seen = steps.seq;
        if steps.list.last().is_some_and(|s| s.seq == steps.seq && s.at.elapsed().as_secs_f32() < 1.0) {
            u.extra.hide_plate = Some((steps.seq, Instant::now()));
        }
    }
    if let Some((seq, t)) = u.extra.hide_plate {
        let step = steps.list.iter().find(|s| s.seq == seq);
        let age = t.elapsed().as_secs_f32();
        match step {
            Some(st) if age < PLATE_SECS => {
                ctx.request_repaint();
                let alpha = ((PLATE_SECS - age) / 0.5).clamp(0.0, 1.0);
                let area = egui::Area::new(egui::Id::new("hide_plate")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(pos2(view_rect.center().x, view_rect.bottom() - 64.0)).show(ctx, |ui| {
                    ui.set_opacity(alpha);
                    ui.set_max_width(view_rect.width() - 24.0);
                    egui::Frame::new().fill(theme::SURFACE).stroke(egui::Stroke::new(1.0, theme::ACCENT)).corner_radius(6).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let r = ui.label(egui::RichText::new(format!("Скрыто: {}", st.label)).size(14.0));
                            theme::mark(ui.ctx(), "hidden:plate", r.rect);
                            let b = ui.button("Вернуть");
                            theme::mark(ui.ctx(), "hidden:plate:back", b.rect);
                            if b.clicked() {
                                show_step(actions, &st.ents, &st.brushes);
                                u.extra.hide_plate = None;
                            }
                            ui.label(theme::faint(format!("{} · всё — {}", cmds::keys_text(Cmd::Undo, settings), cmds::keys_text(Cmd::ShowAll, settings))));
                        });
                    });
                });
                // the plate waits while the pointer is on its way to «Вернуть»
                if area.response.contains_pointer() && u.extra.hide_plate.is_some() {
                    u.extra.hide_plate = Some((seq, Instant::now()));
                }
            }
            _ => u.extra.hide_plate = None,
        }
    }

    if n_ents == 0 && brush_hidden == 0 && off.is_empty() {
        u.extra.hidden_list = false;
        return;
    }
    let mut parts = Vec::new();
    if n_ents > 0 {
        parts.push(names::count(n_ents, "вещь", "вещи", "вещей"));
    }
    if n_build > 0 {
        parts.push(names::count(n_build, "постройка", "постройки", "построек"));
    }
    let things = (!parts.is_empty()).then(|| format!("Скрыто: {}", parts.join(", ")));
    let text = match (things, layers_text(&off)) {
        (Some(a), Some(b)) => format!("{a} · {b}"),
        (Some(a), None) => a,
        (None, Some(b)) => {
            let mut c = b.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
        (None, None) => unreachable!(),
    };

    let chip = egui::Area::new(egui::Id::new("hidden_chip")).order(egui::Order::Middle).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(pos2(view_rect.left() + 12.0, view_rect.bottom() - 12.0)).show(ctx, |ui| {
        egui::Frame::new().fill(theme::SURFACE).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(6).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let r = theme::chip(ui, &u.icons, Some(Icon::Hide), &text, None, u.extra.hidden_list).on_hover_text("Что скрыто — списком, с «Показать» у каждой строки");
                theme::mark(ui.ctx(), "hidden:count", r.rect);
                if r.clicked() {
                    u.extra.hidden_list = !u.extra.hidden_list;
                }
                let r = theme::chip(ui, &u.icons, Some(Icon::Show), "Показать всё", None, false).on_hover_text(format!("Вернуть всё скрытое и включить все слои ({})", cmds::keys_text(Cmd::ShowAll, settings)));
                theme::mark(ui.ctx(), "hidden:show", r.rect);
                if r.clicked() {
                    if n_ents > 0 || brush_hidden > 0 {
                        actions.push(Action::Show { ids: None });
                    }
                    if !off.is_empty() {
                        actions.push(Action::Layers { show: Some(Layer::ALL.iter().map(|l| l.code().to_string()).collect()), hide: None, only: None, only_mine: None });
                    }
                    u.extra.hidden_list = false;
                }
                if n_ents > 0 || brush_hidden > 0 {
                    let r = theme::chip(ui, &u.icons, Some(Icon::Select), "Призраком", None, u.extra.ghost_hidden).on_hover_text(crate::cmds::fill("Показывать скрытое бледным контуром. Контур нажатием {mouse:left} не выбрать — вернуть можно из списка"));
                    theme::mark(ui.ctx(), "hidden:ghost", r.rect);
                    if r.clicked() {
                        u.extra.ghost_hidden = !u.extra.ghost_hidden;
                    }
                }
            });
        });
    });
    theme::mark(ctx, "hidden:chip", chip.response.rect);

    if !u.extra.hidden_list {
        return;
    }
    let at = pos2(view_rect.left() + 12.0, chip.response.rect.top() - 6.0);
    egui::Area::new(egui::Id::new("hidden_list")).order(egui::Order::Middle).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(at).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(6).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            // the frame's margins and the gap to the view's edge stay inside a narrow view
            ui.set_width(360.0_f32.min(view_rect.width() - 44.0).max(200.0));
            ui.label(egui::RichText::new("Скрыто в редакторе").strong());
            ui.label(theme::faint("Скрытое в карту не пишется; при новом открытии карты скрытые вещи снова видны."));
            ui.add_space(4.0);
            egui::ScrollArea::vertical().max_height((view_rect.height() * 0.5).max(160.0)).show(ui, |ui| {
                let mut listed: HashSet<u64> = HashSet::new();
                for st in steps.list.iter().rev() {
                    listed.extend(st.ents.iter().copied());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), egui::Sense::hover());
                        match st.model.as_ref().and_then(|m| tex.get(m)) {
                            Some(t) => {
                                ui.painter().rect_filled(r, 3, Color32::from_gray(96));
                                ui.painter().image(*t, r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                                theme::mark(ui.ctx(), format!("hidden:thumb:{}", st.seq), r);
                            }
                            // the catalogue picture is still being drawn, or there is no model
                            None => {
                                ui.painter().rect_filled(r, 3, theme::SURFACE_HI);
                                let icon = if !st.brushes.is_empty() { Icon::Build } else if st.model.is_some() { Icon::Place } else { Icon::Hide };
                                crate::icons::paint(ui.painter(), r.shrink(7.0), icon, theme::TEXT_DIM, &u.icons);
                                theme::mark(ui.ctx(), format!("hidden:icon:{}", st.seq), r);
                            }
                        }
                        ui.add(egui::Label::new(&st.label).truncate()).on_hover_text(&st.label);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let b = ui.small_button("показать");
                            theme::mark(ui.ctx(), format!("hidden:row:show:{}", st.seq), b.rect);
                            if b.clicked() {
                                show_step(actions, &st.ents, &st.brushes);
                            }
                            let b = ui.small_button("перелететь").on_hover_text("Камеру к этому месту; скрытое остаётся скрытым");
                            theme::mark(ui.ctx(), format!("hidden:row:fly:{}", st.seq), b.rect);
                            if b.clicked() {
                                if !st.ents.is_empty() {
                                    actions.push(Action::Focus { ids: Some(st.ents.clone()) });
                                } else if let Some((lo, hi)) = st.boxes.first() {
                                    actions.push(Action::Goto { x: ((lo[0] + hi[0]) * 0.5) as f32, y: ((lo[1] + hi[1]) * 0.5) as f32, height: Some(400.0) });
                                }
                            }
                        });
                    });
                }
                // hidden before this list began (or by the control port without a step)
                let rest: Vec<u64> = view.hidden.iter().copied().filter(|id| !listed.contains(id)).collect();
                if !rest.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(format!("Ещё {}", names::count(rest.len(), "вещь", "вещи", "вещей")));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("показать").clicked() {
                                actions.push(Action::Show { ids: Some(rest.clone()) });
                            }
                        });
                    });
                }
                for l in &off {
                    ui.horizontal(|ui| {
                        ui.label(format!("Слой «{}» выключен", l.label()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let b = ui.small_button("включить");
                            theme::mark(ui.ctx(), format!("hidden:layer:{}", l.code()), b.rect);
                            if b.clicked() {
                                actions.push(Action::Layers { show: Some(vec![l.code().to_string()]), hide: None, only: None, only_mine: None });
                            }
                        });
                    });
                }
            });
        });
    });
}

/// Pale box outlines of hidden things and building parts; they are drawn only, never picked.
#[allow(clippy::too_many_arguments)]
pub fn ghosts(ctx: &egui::Context, u: &UiState, view_rect: Rect, cam: &Camera, gt: &GlobalTransform, ents: &Ents, view: &ViewState, steps: Option<&HideSteps>) {
    if !u.extra.ghost_hidden {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "hidden_ghosts".into())).with_clip_rect(view_rect);
    let stroke = egui::Stroke::new(1.5, Color32::from_rgba_unmultiplied(170, 205, 255, 170));
    let project = |p: Vec3| cam.world_to_viewport(gt, p).ok().map(|s| pos2(s.x / u.zoom, s.y / u.zoom));
    let draw = |c: [Vec3; 8]| {
        let mut s = [pos2(0.0, 0.0); 8];
        for (k, p) in c.iter().enumerate() {
            match project(*p) {
                Some(q) => s[k] = q,
                None => return,
            }
        }
        for (a, b) in [(0, 1), (1, 3), (3, 2), (2, 0), (4, 5), (5, 7), (7, 6), (6, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
            painter.line_segment([s[a], s[b]], stroke);
        }
    };
    let corners = |lo: Vec3, hi: Vec3| -> [Vec3; 8] {
        let mut c = [Vec3::ZERO; 8];
        for (k, v) in c.iter_mut().enumerate() {
            *v = Vec3::new(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z });
        }
        c
    };
    for id in view.hidden.iter().take(600) {
        let Some(p) = ents.pick.get(id) else { continue };
        draw(corners(p.local_min, p.local_max).map(|v| p.world_from_local.transform_point3(v)));
    }
    if let Some(steps) = steps {
        for (lo, hi) in steps.list.iter().flat_map(|s| s.boxes.iter()).take(600) {
            let a = Vec3::from_array(crate::scene::to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
            let b = Vec3::from_array(crate::scene::to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
            draw(corners(a.min(b), a.max(b)));
        }
    }
}
