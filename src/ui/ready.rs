//! The «Проверка карты» window: what will stop the build or spoil the game, one row per fact, a click on a row
//! goes to its place.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{form, theme};
use crate::icons::Icon;
use crate::actions::{Action, Actions};
use crate::ready::{self, Holes, Row};

fn push(actions: &mut Actions, v: &serde_json::Value) {
    match serde_json::from_value::<Action>(v.clone()) {
        Ok(a) => actions.push(a),
        Err(e) => crate::wlog!("проверка карты: команда {v} не разобрана: {e}"),
    }
}

/// One row as a warning box: red stops the build or breaks the game, yellow spoils it; the fact, why, and its
/// button. The whole box is the button. True when clicked.
pub fn row(ui: &mut egui::Ui, r: &Row, mark: &str) -> bool {
    let (_, hit) = super::form::warning(ui, None, None, r.stop, &r.text, &r.why, &r.button, mark, !r.go.is_empty());
    hit && !r.go.is_empty()
}

pub fn run(actions: &mut Actions, r: &Row) {
    for v in &r.go {
        push(actions, v);
    }
}

pub fn system(mut contexts: EguiContexts, mut actions: ResMut<Actions>, s: Res<crate::app::Session>, ui_state: Option<Res<super::UiState>>) -> Result {
    if !ready::is_open() || s.start {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let icons = ui_state.as_deref().map(|u| &u.icons);
    let rows = ready::rows();
    let holes = ready::holes();
    let current = ready::holes_fresh();
    let mut open = true;
    let (mut again, mut build, mut stop) = (false, false, false);
    let mut go: Option<Row> = None;
    let work = theme::work_rect();
    egui::Window::new("Проверка карты")
        .id(egui::Id::new("wf_ready"))
        .constrain_to(work)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(400.0)
        .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-12.0, 12.0))
        .show(&ctx, |ui| {
            ui.set_width(400.0);
            form::note(ui, "Что помешает собрать карту или испортит игру. Нажмите на строку — редактор покажет место.");
            ui.add_space(4.0);
            // the hole test is its own job with its own button: it builds a copy of the map
            form::boxed(ui, icons, Some(Icon::Hole), "Дыры наружу", "ready:holes_box", |ui| {
                ui.horizontal(|ui| {
                    let (t, c) = match &holes {
                        Holes::Running => {
                            ui.spinner();
                            ("Ищу дыры наружу: собираю копию карты…".to_string(), theme::TEXT_DIM)
                        }
                        Holes::Done(_) if !current => ("Карта менялась после проверки дыр — нажмите «Проверить снова».".to_string(), theme::WARN),
                        Holes::Done(h) if !h.leak && h.error.is_none() => (format!("Дыр наружу нет: проверено сборкой копии за {:.0} с.", h.secs.max(1.0)), theme::AXIS[1]),
                        Holes::Done(_) => ("Дыра наружу есть — она в списке ниже.".to_string(), theme::ERROR),
                        Holes::Failed(e) => (format!("Дыры не проверить: {e}"), theme::WARN),
                        Holes::NotRun => ("Дыры наружу ещё не проверены.".to_string(), theme::TEXT_DIM),
                    };
                    let r = ui.add(egui::Label::new(egui::RichText::new(t).size(form::NOTE + 0.5).color(c)).wrap());
                    theme::mark(ui.ctx(), "ready:holes", r.rect);
                });
                if matches!(holes, Holes::Running) {
                    let r = ui.button("Остановить");
                    theme::mark(ui.ctx(), "ready:stop", r.rect);
                    stop = r.clicked();
                } else {
                    let r = ui.button("Проверить снова");
                    theme::mark(ui.ctx(), "ready:again", r.rect);
                    again = r.clicked();
                }
            });
            form::boxed(ui, icons, Some(Icon::Problems), "Что мешает", "ready:list_box", |ui| {
                let list = egui::ScrollArea::vertical().max_height((work.height() - 300.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                    if rows.is_empty() {
                        let r = ui.label(egui::RichText::new("Мешающего не найдено.").size(form::ITEM).color(theme::AXIS[1]));
                        theme::mark(ui.ctx(), "ready:clean", r.rect);
                    }
                    for r in &rows {
                        if row(ui, r, &format!("ready:row:{}", r.key)) {
                            go = Some(r.clone());
                        }
                    }
                });
                theme::mark(ui.ctx(), "ready:list", list.inner_rect);
            });
            build = form::primary(ui, icons, Some(Icon::Build), "Собрать карту…", true, "ready:build").clicked();
        });    if let Some(r) = go {
        run(&mut actions, &r);
    }
    if again {
        actions.push(Action::Ready(ready::ReadyReq { op: Some("holes".into()) }));
    }
    if stop {
        actions.push(Action::Ready(ready::ReadyReq { op: Some("stop".into()) }));
    }
    if build {
        ready::set_open(false);
        crate::buildjob::open_dialog();
    }
    if !open {
        ready::set_open(false);
    }
    Ok(())
}
