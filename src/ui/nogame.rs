//! Without Garry's Mod the editor has none of the game's materials and models, and every surface turns to the
//! checker. Said in a line on the start screen and over the 3D view, with «Найти…» for the game folder.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme;
use crate::actions::{Action, Actions};
use crate::app::project::{self, ProjectReq, ProjectState};
use crate::editor::Editor;

pub const MISSING: &str = "Игра Garry's Mod не найдена — материалы и модели не видны";
const HEIGHT: f32 = 46.0;
const FILL: egui::Color32 = egui::Color32::from_rgb(58, 26, 24);

fn find(ui: &mut egui::Ui, actions: &mut Actions, mark: &str) {
    let b = ui.add(egui::Button::new(egui::RichText::new("Найти…").size(15.0)).min_size(egui::vec2(104.0, 30.0)));
    theme::mark(ui.ctx(), mark, b.rect);
    if b.clicked() {
        actions.push(Action::Project(ProjectReq::Pick { what: "gmod".into() }));
    }
}

/// The text, wrapped in the room left of the button, and the reason the last pick did not do under it.
fn say(ui: &mut egui::Ui, text: &str, room: f32) {
    ui.vertical(|ui| {
        ui.set_max_width(room);
        ui.add(egui::Label::new(egui::RichText::new(text).size(15.0).color(theme::TEXT)).wrap());
        if let Some(e) = project::gmod_error() {
            ui.add(egui::Label::new(egui::RichText::new(e).size(13.0).color(theme::ERROR)).wrap());
        }
    });
}

fn bar(ui: &mut egui::Ui, width: f32, mark: &str, body: impl FnOnce(&mut egui::Ui, f32)) {
    let r = egui::Frame::new().fill(FILL).stroke(egui::Stroke::new(1.0, theme::ERROR)).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_width(width - 26.0);
        ui.set_min_height(HEIGHT - 16.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("⚠").size(18.0).color(theme::ERROR));
            let room = ui.available_width() - 120.0;
            body(ui, room.max(120.0));
        });
    });
    theme::mark(ui.ctx(), mark, r.response.rect);
}

/// The start screen's line across the top; its height, or 0 while the game is there.
pub fn start_line(ui: &mut egui::Ui, full: egui::Rect, actions: &mut Actions) -> f32 {
    if project::gmod_found() {
        return 0.0;
    }
    let r = egui::Rect::from_min_size(full.min + egui::vec2(12.0, 10.0), egui::vec2(full.width() - 24.0, HEIGHT));
    let mut h = HEIGHT;
    ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
        bar(ui, r.width(), "nogame:start", |ui, room| {
            say(ui, MISSING, room);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| find(ui, actions, "nogame:start:find"));
        });
        h = ui.min_rect().height();
    });
    h + 14.0
}

/// The line over the 3D view while the open map's game is missing, or found but the map was read without it.
pub fn system(
    mut contexts: EguiContexts,
    st: Res<ProjectState>,
    ed: Option<Res<Editor>>,
    u: Res<super::UiState>,
    s: Res<crate::app::Session>,
    mut actions: ResMut<Actions>,
    mut read_with: Local<Option<(Option<PathBuf>, PathBuf, String)>>,
) -> Result {
    if s.start {
        return Ok(());
    }
    let (Some(l), Some(ed)) = (st.cur.as_ref(), ed) else { return Ok(()) };
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    if !l.proj.game_content {
        return Ok(());
    }
    let game = l.game_dir().filter(|g| project::is_gmod(g));
    let missing = game.is_none();
    // the content key with this game, worked out again only when the game or the project changes
    if read_with.as_ref().is_none_or(|(g, f, _)| *g != game || *f != l.file) {
        *read_with = Some((game.clone(), l.file.clone(), project::content(l).key));
    }
    let stale = !missing && !st.loaded_key.is_empty() && read_with.as_ref().is_some_and(|(_, _, k)| *k != st.loaded_key);
    if !missing && !stale {
        return Ok(());
    }
    let dirty = ed.doc.is_dirty();
    let ctx = contexts.ctx_mut()?.clone();
    let w = (view.width() - 24.0).max(200.0);
    egui::Area::new(egui::Id::new("nogame_view")).order(egui::Order::Middle).fixed_pos(view.left_top() + egui::vec2(12.0, 10.0)).show(&ctx, |ui| {
        bar(ui, w, "nogame:view", |ui, room| {
            if missing {
                say(ui, MISSING, room);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| find(ui, &mut actions, "nogame:find"));
            } else {
                let text = if dirty {
                    "Garry's Mod найдена. Сохраните карту (Ctrl+S) и нажмите «Перечитать» — появятся материалы и модели."
                } else {
                    "Garry's Mod найдена. Нажмите «Перечитать» — появятся материалы и модели."
                };
                say(ui, text, room);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = ui.add_enabled(!dirty, egui::Button::new(egui::RichText::new("Перечитать").size(15.0)).min_size(egui::vec2(104.0, 30.0)));
                    theme::mark(ui.ctx(), "nogame:reload", b.rect);
                    if b.clicked() {
                        actions.push(Action::Project(ProjectReq::Apply));
                    }
                });
            }
        });
    });
    Ok(())
}
