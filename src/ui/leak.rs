//! The card over the 3D view while the leak trail is drawn: what the line means and how to get rid of it.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme::{self, ACCENT, TEXT_DIM};
use crate::actions::{Action, Actions};
use crate::editor::Editor;

pub fn system(mut contexts: EguiContexts, u: Res<UiState>, s: Res<crate::app::Session>, ed: Option<Res<Editor>>, mut actions: ResMut<Actions>) -> Result {
    let Some(t) = crate::leak::get().filter(|t| t.shown) else { return Ok(()) };
    if s.start || u.extra.tour.is_some() || ed.is_none_or(|e| e.doc.path != t.map) {
        return Ok(());
    }
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let (mut go, mut hide) = (false, false);
    egui::Area::new(egui::Id::new("leak_note"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(egui::pos2(view.center().x, view.top() + 12.0))
        .show(&ctx, |ui| {
            let r = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(400.0);
                let title = if t.portal { "Щель в обход заслонки" } else { "Дыра наружу" };
                ui.label(egui::RichText::new(title).size(14.5).color(ACCENT));
                ui.label(
                    egui::RichText::new("Розовая линия идёт от вещи (зелёный шар) к дыре (жёлтый шар). Закройте дыру блоком и соберите карту снова — линия пропадёт.")
                        .size(12.5)
                        .color(TEXT_DIM),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let r = ui.button("К дыре");
                    theme::mark(ui.ctx(), "leak:go", r.rect);
                    go = r.clicked();
                    let r = ui.button("Скрыть");
                    theme::mark(ui.ctx(), "leak:hide", r.rect);
                    hide = r.clicked();
                });
            });
            theme::mark(ui.ctx(), "leak:note", r.response.rect);
        });
    if go {
        actions.push(Action::Leak(crate::leak::LeakReq { op: Some("show".into()) }));
    }
    if hide {
        actions.push(Action::Leak(crate::leak::LeakReq { op: Some("hide".into()) }));
    }
    Ok(())
}
