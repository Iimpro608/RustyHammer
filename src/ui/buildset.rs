//! «Настройки сборки» of a map that is not the working copy: where the game and the compilers are, what content
//! the build reads, where the result goes. Each line says plainly when something is missing and has «Найти…».

use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, TEXT, TEXT_DIM, TEXT_FAINT};
use crate::actions::{Action, Actions};
use crate::app::project::{MountKind, ProjectReq, ProjectState};
use crate::editor::Editor;

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn open() {
    OPEN.store(true, Ordering::Relaxed);
}

pub fn set_open(on: bool) {
    OPEN.store(on, Ordering::Relaxed);
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

const OK: egui::Color32 = egui::Color32::from_rgb(134, 190, 104);

fn status(ui: &mut egui::Ui, ok: bool) {
    ui.label(egui::RichText::new(if ok { "✔" } else { "✖" }).size(16.0).color(if ok { OK } else { theme::ERROR }));
}

/// One setting: title, where it is now (or why not), «Найти…».
fn line(ui: &mut egui::Ui, actions: &mut Actions, title: &str, value: Option<String>, note: &str, problem: Option<&str>, pick: &str, mark: &str) {
    egui::Frame::new().fill(theme::SURFACE).corner_radius(8).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            status(ui, problem.is_none() && value.is_some());
            ui.label(egui::RichText::new(title).size(16.0).color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Найти…").size(15.0)).min_size(egui::vec2(110.0, 32.0)));
                theme::mark(ui.ctx(), mark, b.rect);
                if b.clicked() {
                    actions.push(Action::Project(ProjectReq::Pick { what: pick.into() }));
                }
            });
        });
        match &value {
            Some(v) => {
                ui.label(egui::RichText::new(v).size(13.0).color(TEXT_DIM));
            }
            None => {
                ui.label(egui::RichText::new("не найдено").size(13.0).color(theme::ERROR));
            }
        }
        if !note.is_empty() {
            ui.label(egui::RichText::new(note).size(12.5).color(TEXT_FAINT));
        }
        if let Some(p) = problem {
            ui.label(egui::RichText::new(p).size(14.0).color(theme::ERROR));
        }
    });
    ui.add_space(6.0);
}

pub fn system(mut contexts: EguiContexts, st: Res<ProjectState>, ed: Option<Res<Editor>>, mut actions: ResMut<Actions>, s: Res<crate::app::Session>) -> Result {
    if !is_open() {
        return Ok(());
    }
    let (Some(l), Some(ed)) = (st.cur.clone(), ed) else {
        set_open(false);
        return Ok(());
    };
    if s.start {
        set_open(false);
        return Ok(());
    }
    let map = ed.doc.path.clone();
    let ctx = contexts.ctx_mut()?.clone();
    let setup = crate::plainbuild::setup(&l, &map);
    let missing = setup.as_ref().err().cloned().unwrap_or_default();
    let problem = |k: &str| missing.iter().find(|m| m.key == k).map(|m| m.ru.clone());
    let mut open = true;
    egui::Window::new("Настройки сборки")
        .id(egui::Id::new("build_settings"))
        .constrain_to(theme::work_rect())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_width(560.0)
        .max_width(600.0)
        .vscroll(true)
        .max_height((theme::work_rect().height() - 40.0).max(240.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(&ctx, |ui| {
            ui.set_width(560.0);
            theme::mark(ui.ctx(), "buildset:window", ui.max_rect());
            if missing.is_empty() {
                ui.label(egui::RichText::new("Всё на месте — карту можно собирать.").size(15.0).color(OK));
            } else {
                ui.label(egui::RichText::new("Для сборки чего-то не хватает — нажмите «Найти…» в красной строке.").size(15.0).color(theme::ERROR));
            }
            ui.add_space(8.0);
            let game = l.game_dir();
            let game_note = if l.proj.game.trim().is_empty() { "найдена через Steam" } else { "указана в проекте" };
            line(ui, &mut actions, "Garry's Mod", game.as_ref().map(|g| g.display().to_string()), if game.is_some() { game_note } else { "" }, problem("game").as_deref(), "game", "buildset:game");
            for (k, title) in [("vbsp", "Геометрия (vbsp)"), ("vvis", "Видимость (vvis)"), ("vrad", "Свет (vrad)")] {
                let p = crate::plainbuild::tool_path(&l, k);
                let set = l.proj.tools.get(k).is_some_and(|s| !s.trim().is_empty());
                let note = match (&p, set) {
                    (_, true) => "указана в проекте",
                    (Some(p), false) if p.to_string_lossy().contains("++") => "из набора tools++ рядом с редактором",
                    (Some(_), false) => "из папки игры",
                    (None, false) => "",
                };
                let why = problem(k).or_else(|| if k == "vbsp" { problem("tools") } else { None });
                line(ui, &mut actions, title, p.map(|p| p.display().to_string()), note, why.as_deref(), &format!("tool:{k}"), &format!("buildset:{k}"));
            }
            theme::section(ui, "Подключённый контент");
            if l.proj.mounts.is_empty() {
                ui.label(theme::dim("Только своё содержимое игры. Модели и текстуры из других папок сюда добавляются кнопками ниже."));
            }
            for m in &l.proj.mounts {
                let a = l.abs(&m.path);
                let ok = match m.kind {
                    MountKind::Folder | MountKind::Addons => a.is_dir(),
                    _ => a.is_file(),
                };
                ui.horizontal(|ui| {
                    status(ui, ok);
                    ui.label(egui::RichText::new(m.kind.label()).size(14.0).color(TEXT));
                });
                ui.add(egui::Label::new(egui::RichText::new(a.display().to_string()).size(12.5).color(if m.on { TEXT_DIM } else { TEXT_FAINT })).wrap());
                if matches!(m.kind, MountKind::Vpk | MountKind::Gma) {
                    ui.label(theme::faint("  редактор это видит, а сборка — нет: она читает только папки"));
                }
            }
            if let Some(p) = problem("mount") {
                ui.colored_label(theme::ERROR, p);
            }
            ui.horizontal(|ui| {
                for (what, label, mark) in [("folder", "Добавить папку…", "buildset:add_folder"), ("mount_cfg", "Добавить mount.cfg…", "buildset:add_mountcfg")] {
                    let b = ui.add(egui::Button::new(egui::RichText::new(label).size(14.0)).min_size(egui::vec2(0.0, 30.0)));
                    theme::mark(ui.ctx(), mark, b.rect);
                    if b.clicked() {
                        actions.push(Action::Project(ProjectReq::Pick { what: what.into() }));
                    }
                }
            });
            ui.add_space(8.0);
            theme::section(ui, "Куда кладётся собранная карта");
            let out = crate::plainbuild::out_dir(&l, &map).display().to_string();
            // a long path inside a horizontal row would not wrap and would stretch the window
            ui.add(egui::Label::new(egui::RichText::new(out).size(13.0).color(TEXT_DIM)).wrap());
            let b = ui.add(egui::Button::new(egui::RichText::new("Другая папка…").size(14.0)).min_size(egui::vec2(0.0, 30.0)));
            theme::mark(ui.ctx(), "buildset:output", b.rect);
            if b.clicked() {
                actions.push(Action::Project(ProjectReq::Pick { what: "output".into() }));
            }
            ui.label(theme::faint("В папку игры карта сама не кладётся."));
            if let Some(e) = &st.error {
                ui.colored_label(theme::ERROR, e);
            }
        });
    if !open {
        set_open(false);
    }
    Ok(())
}
