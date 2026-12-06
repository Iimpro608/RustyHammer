//! The card over the 3D view while the leak trail is drawn: what the line means and how to get rid of it.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme::{self, ACCENT, TEXT_DIM};
use crate::actions::{Action, Actions};
use crate::editor::Editor;

pub fn system(mut contexts: EguiContexts, u: Res<UiState>, s: Res<crate::app::Session>, ed: Option<Res<Editor>>, mut actions: ResMut<Actions>, mut b: ResMut<crate::buildjob::BuildUi>) -> Result {
    let Some(t) = crate::leak::get().filter(|t| t.shown) else { return Ok(()) };
    let Some(ed) = ed.filter(|e| !s.start && e.doc.path == t.map) else { return Ok(()) };
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    // under the step strip that the move tool puts at the top of the view
    let snap = u.extra.rects.iter().rev().find(|(n, _, _)| n == "step:snap").map(|(_, r, _)| *r);
    let top = snap.filter(|r| r.top() < view.top() + 80.0).map_or(view.top() + 12.0, |r| r.bottom() + 12.0);
    let ctx = contexts.ctx_mut()?.clone();
    let (mut go, mut hide, mut back, mut pick) = (false, false, false, false);
    let things = if t.thing_outside() { t.things_at_start(&ed.doc) } else { Vec::new() };
    let job = b.job.is_some() && !b.show_job;
    egui::Area::new(egui::Id::new("leak_note"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(egui::pos2(view.center().x, top))
        .show(&ctx, |ui| {
            let r = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                // the frame and its margins stay inside a narrow view (a large interface)
                ui.set_max_width((view.width() - 44.0).clamp(200.0, 400.0));
                let title = if t.portal {
                    "Щель в обход заслонки"
                } else if t.thing_outside() {
                    "Вещь снаружи карты"
                } else {
                    "Дыра наружу"
                };
                ui.label(egui::RichText::new(title).size(14.5).color(ACCENT));
                let say = if t.thing_outside() {
                    "Жёлтый шар — вещь, которая стоит в пустоте за стенами карты. Перенесите её внутрь или удалите и соберите карту снова."
                } else if t.portal {
                    "Розовая линия идёт от вещи (зелёный шар) в обход заслонки видимости к щели (жёлтый шар). Закройте щель блоком или растяните заслонку на весь проём, затем соберите карту снова — линия пропадёт."
                } else {
                    "Розовая линия идёт от вещи (зелёный шар) к дыре (жёлтый шар). Закройте дыру блоком и соберите карту снова — линия пропадёт."
                };
                ui.label(egui::RichText::new(say).size(12.5).color(TEXT_DIM));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let r = ui.button(if t.thing_outside() { "К вещи" } else { "К дыре" });
                    theme::mark(ui.ctx(), "leak:go", r.rect);
                    go = r.clicked();
                    // the selected thing brings its own buttons (delete, move), and they would sit over this card
                    if !things.is_empty() {
                        let r = ui.button("Выбрать её");
                        theme::mark(ui.ctx(), "leak:pick", r.rect);
                        pick = r.clicked();
                    }
                    let r = ui.button("Скрыть");
                    theme::mark(ui.ctx(), "leak:hide", r.rect);
                    hide = r.clicked();
                    if job {
                        let r = ui.button("Окно сборки");
                        theme::mark(ui.ctx(), "leak:job", r.rect);
                        back = r.clicked();
                    }
                });
            });
            theme::mark(ui.ctx(), "leak:note", r.response.rect);
        });
    if back {
        b.show_job = true;
    }
    if go {
        actions.push(Action::Leak(crate::leak::LeakReq { op: Some("show".into()) }));
    }
    if hide || pick {
        actions.push(Action::Leak(crate::leak::LeakReq { op: Some("hide".into()) }));
    }
    if pick {
        if let Ok(a) = serde_json::from_value::<Action>(serde_json::json!({"cmd": "select", "ids": things, "exact": true})) {
            actions.push(a);
        }
    }
    Ok(())
}
