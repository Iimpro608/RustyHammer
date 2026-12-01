//! Without Garry's Mod the editor has none of the game's materials and models, and every surface turns to the
//! checker. Said in a line on the start screen and over the 3D view, with «Найти…» for the game folder.

use std::path::PathBuf;
use std::time::{Duration, Instant};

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

/// A warning when the materials cannot be had, a quiet note when the editor only says what it is doing.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Warn,
    Note,
}

fn bar(ui: &mut egui::Ui, width: f32, mark: &str, tone: Tone, body: impl FnOnce(&mut egui::Ui, f32)) {
    let (fill, edge, icon, icon_color) = match tone {
        Tone::Warn => (FILL, theme::ERROR, "⚠", theme::ERROR),
        Tone::Note => (theme::OVER_VIEW, theme::OVER_VIEW_EDGE, "✔", theme::AXIS[1]),
    };
    let r = egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, edge)).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 7)).show(ui, |ui| {
        ui.set_width(width - 26.0);
        ui.set_min_height(HEIGHT - 16.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(icon).size(18.0).color(icon_color));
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
        bar(ui, r.width(), "nogame:start", Tone::Warn, |ui, room| {
            say(ui, MISSING, room);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| find(ui, actions, "nogame:start:find"));
        });
        h = ui.min_rect().height();
    });
    h + 14.0
}

/// How long «материалы и модели подгружены» stays after the map was read again with the game.
const NOTE_FOR: Duration = Duration::from_secs(6);

/// The reading again the editor started by itself: for which map and game, and when its load ended.
#[derive(Default)]
pub struct Reread {
    asked: Option<(PathBuf, Option<PathBuf>)>,
    ended: Option<Instant>,
}

fn button(ui: &mut egui::Ui, text: &str, mark: &str) -> bool {
    let mut clicked = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let b = ui.add(egui::Button::new(egui::RichText::new(text).size(15.0)).min_size(egui::vec2(104.0, 30.0)));
        theme::mark(ui.ctx(), mark, b.rect);
        clicked = b.clicked();
    });
    clicked
}

/// The line over the 3D view while the open map's game is missing. When the game is there but the map was read
/// without it (the game was found after the map opened), a saved map is read again by itself; an edited one is
/// read again once it is saved, since reading drops what is not on disk.
pub fn system(
    mut contexts: EguiContexts,
    st: Res<ProjectState>,
    ed: Option<Res<Editor>>,
    u: Res<super::UiState>,
    s: Res<crate::app::Session>,
    loaded: Res<crate::Loaded>,
    mut actions: ResMut<Actions>,
    mut reread: Local<Reread>,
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
    let stale = !missing && st.loaded_game != game;
    let dirty = ed.doc.is_dirty();
    let reading = !loaded.done || actions.busy();
    let this = (ed.doc.path.clone(), game.clone());
    let asked = reread.asked.as_ref() == Some(&this);
    if stale && !dirty && !reading && !asked {
        crate::wlog!("Garry's Mod найдена после открытия карты — перечитываю её с материалами игры");
        reread.asked = Some(this);
        reread.ended = None;
        actions.push_quiet(Action::Project(ProjectReq::Apply));
    }
    if asked && !stale && loaded.done && reread.ended.is_none() {
        reread.ended = Some(Instant::now());
    }
    let note = reread.ended.filter(|t| t.elapsed() < NOTE_FOR && asked && !stale);
    if !missing && !stale && note.is_none() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if let Some(t) = note {
        ctx.request_repaint_after(NOTE_FOR.saturating_sub(t.elapsed()));
    }
    let mut w = (view.width() - 24.0).max(200.0);
    // the light bar keeps the top right corner of the view: the line ends short of it, its button stays clickable
    let light = egui::LayerId::new(egui::Order::Middle, egui::Id::new("light_bar"));
    if let Some(r) = ctx.memory(|m| m.areas().visible_last_frame(&light).then(|| m.area_rect(light.id)).flatten()) {
        if r.top() < view.top() + 10.0 + HEIGHT + 8.0 && r.left() > view.left() + 12.0 + 200.0 {
            w = w.min(r.left() - 8.0 - (view.left() + 12.0));
        }
    }
    let tone = if missing || (stale && asked && !reading && !dirty) { Tone::Warn } else { Tone::Note };
    egui::Area::new(egui::Id::new("nogame_view")).order(egui::Order::Middle).fixed_pos(view.left_top() + egui::vec2(12.0, 10.0)).show(&ctx, |ui| {
        bar(ui, w, "nogame:view", tone, |ui, room| {
            if missing {
                say(ui, MISSING, room);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| find(ui, &mut actions, "nogame:find"));
            } else if !stale {
                theme::mark(ui.ctx(), "nogame:done", ui.max_rect());
                say(ui, "Garry's Mod найдена — материалы и модели игры подгружены.", room);
            } else if dirty {
                say(ui, "Garry's Mod найдена. Материалы и модели игры появятся, как только карта будет сохранена.", room);
                if button(ui, "Сохранить", "nogame:save") {
                    actions.push(Action::Save { path: None });
                }
            } else if reading || !asked {
                theme::mark(ui.ctx(), "nogame:reading", ui.max_rect());
                say(ui, "Garry's Mod найдена — подгружаю материалы и модели игры…", room);
            } else {
                say(ui, "Garry's Mod найдена, но перечитать карту с её материалами не вышло.", room);
                if button(ui, "Ещё раз", "nogame:reload") {
                    reread.asked = None;
                }
            }
        });
    });
    Ok(())
}
