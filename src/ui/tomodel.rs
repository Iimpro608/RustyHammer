//! The «Превратить в модель» window, the window of its build, and «Вернуть блоки» on a prop's card.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy_egui::egui;

use super::theme;
use crate::actions::{Action, Actions};
use crate::tomodel::{Phase, ToModelReq};

struct Form {
    name: String,
    solid: bool,
    keep: bool,
}

static FORM: Mutex<Option<Form>> = Mutex::new(None);
/// What the selection would give, kept fresh by [`refresh`] while the window is open.
static CHECK: Mutex<Option<Result<String, String>>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);

/// Counts again what the selection would give, while the window asks for it.
pub fn refresh(world: &bevy::prelude::World, frame: u64) {
    if !OPEN.load(Ordering::Relaxed) || frame % 20 != 0 {
        return;
    }
    let r = crate::tomodel::check_line(world);
    *CHECK.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
}

pub fn dialog(ctx: &egui::Context, actions: &mut Actions) {
    let mut form = FORM.lock().unwrap_or_else(|e| e.into_inner());
    if crate::tomodel::asked() && form.is_none() {
        *form = Some(Form { name: String::new(), solid: true, keep: true });
        *CHECK.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    OPEN.store(form.is_some(), Ordering::Relaxed);
    progress(ctx);
    let Some(f) = form.as_mut() else { return };
    let check = CHECK.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let busy = crate::tomodel::job(|j| j.is_some_and(|j| j.phase == Phase::Running));
    let mut open = true;
    let mut close = false;
    egui::Window::new("Превратить в модель").id(egui::Id::new("tomodel_form")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.add(egui::Label::new(theme::dim("Выбранные блоки станут одной готовой моделью на том же месте. Модель можно копировать и поворачивать, она не делит карту на части и легче для игры. Она появится в каталоге, в «Свои».")).wrap());
        ui.add_space(6.0);
        match &check {
            None => {
                ui.label(theme::faint("Считаю…"));
            }
            Some(Ok(t)) => {
                ui.label(theme::dim(t));
            }
            Some(Err(e)) => {
                let r = ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                theme::mark(ui.ctx(), "tomodel:why", r.rect);
            }
        }
        ui.add_space(6.0);
        ui.label("Имя модели");
        let r = ui.add(egui::TextEdit::singleline(&mut f.name).hint_text("пусто — по имени карты").desired_width(f32::INFINITY));
        theme::mark(ui.ctx(), "tomodel:name", r.rect);
        ui.add_space(4.0);
        let r = ui.checkbox(&mut f.solid, "В модель упираются, как в блоки").on_hover_text("Выключите для мелочи, сквозь которую можно проходить: тогда модель легче для игры");
        theme::mark(ui.ctx(), "tomodel:solid", r.rect);
        let r = ui.checkbox(&mut f.keep, "Сохранить блоки, чтобы потом вернуть").on_hover_text("Блоки запомнятся рядом с моделью, в саму карту и в игру они не попадут. Вернуть — кнопка «Вернуть блоки» в свойствах модели");
        theme::mark(ui.ctx(), "tomodel:keep", r.rect);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can = matches!(check, Some(Ok(_))) && !busy;
            let ok = ui.add_enabled(can, egui::Button::new("Превратить"));
            theme::mark(ui.ctx(), "tomodel:make", ok.rect);
            if ok.clicked() {
                let name = f.name.trim().to_string();
                actions.push(Action::ToModel(ToModelReq::Make { name: (!name.is_empty()).then_some(name), solid: Some(f.solid), keep: Some(f.keep) }));
                close = true;
            }
            if ui.button("Отмена").clicked() {
                close = true;
            }
        });
    });
    if !open || close {
        *form = None;
        OPEN.store(false, Ordering::Relaxed);
    }
}

/// The build of the model: what it is doing, what studiomdl says, and how it ended.
fn progress(ctx: &egui::Context) {
    let Some((title, phase, text, lines, secs)) = crate::tomodel::job(|j| j.map(|j| (j.title.clone(), j.phase, j.text.clone(), j.lines.clone(), j.secs))) else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Сборка модели").id(egui::Id::new("tomodel_job")).collapsible(false).resizable(true).default_width(460.0).open(&mut open).show(ctx, |ui| {
        ui.label(egui::RichText::new(&title).strong());
        let line = match phase {
            Phase::Running => format!("{text} {secs:.0} с"),
            _ => text.clone(),
        };
        let r = ui.add(egui::Label::new(if phase == Phase::Failed { egui::RichText::new(line).color(theme::WARN) } else { theme::dim(line) }).wrap());
        theme::mark(ui.ctx(), "tomodel:job", r.rect);
        if phase == Phase::Running {
            ui.add(egui::Spinner::new());
        }
        egui::CollapsingHeader::new(format!("Что сказала программа сборки ({} строк)", lines.len())).id_salt("tomodel_log").default_open(phase == Phase::Failed).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
                for l in &lines {
                    ui.label(egui::RichText::new(l).monospace().size(11.0));
                }
            });
        });
        if phase != Phase::Running && ui.button("Закрыть").clicked() {
            close = true;
        }
    });
    if (!open || close) && phase != Phase::Running {
        crate::tomodel::dismiss();
    }
}

/// «Вернуть блоки» for a prop whose blocks are kept.
pub fn back_button(ui: &mut egui::Ui, set: &crate::icons::IconSet, actions: &mut Actions, root: Option<&std::path::Path>, model: Option<&str>) {
    if !model.is_some_and(|m| crate::tomodel::has_blocks(root, m)) {
        return;
    }
    let r = theme::chip(ui, set, Some(crate::icons::Icon::ToModel), "Вернуть блоки", None, false).on_hover_text("Модель снова станет блоками, из которых её сделали");
    theme::mark(ui.ctx(), "card:tomodel_back", r.rect);
    if r.clicked() {
        actions.push(Action::ToModel(ToModelReq::Back { id: None }));
    }
}
