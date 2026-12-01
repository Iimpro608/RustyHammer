//! The right panel of the «Оптимизация» mode: where the map's load is looked at and lightened. The tools of
//! this work go here; the old ways in (the «Ещё» window, the command search, the limits chip of the status
//! line) open the same windows.

use bevy_egui::egui;

use super::theme;
use crate::cmds::{self, Cmd};
use crate::settings::Settings;

pub fn panel(ui: &mut egui::Ui, st: &Settings, ready: bool, out: &mut Vec<Cmd>, actions: &mut crate::actions::Actions, rev: (u64, u64)) {
    ui.label(egui::RichText::new("Оптимизация").strong().size(15.0));
    ui.label(theme::dim("Что делает карту тяжёлой для игры и сколько она взяла от пределов движка."));
    ui.add_space(6.0);
    crate::opt::summary::panel(ui, actions);
    ui.add_space(8.0);
    for (cmd, title, about, mark) in [
        (Cmd::Heavy, "Что тяжёлое", "Места и вещи, которые сильнее всего нагружают карту, и как их облегчить", "opt:heavy"),
        (Cmd::Limits, "Лимиты карты", "Сколько граней, света и сущностей карта уже взяла от пределов движка", "opt:limits"),
        (Cmd::Stats, "Счёт вещей", "Сколько на карте моделей, блоков и источников света", "opt:stats"),
    ] {
        let r = ui.add_enabled(ready, egui::Button::new(egui::RichText::new(title).size(14.0)).min_size(egui::vec2(ui.available_width(), 32.0))).on_hover_text(cmds::tip(cmd, st));
        theme::mark(ui.ctx(), mark, r.rect);
        if r.clicked() {
            out.push(cmd);
        }
        ui.label(theme::faint(about));
        ui.add_space(6.0);
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label(theme::dim("Лимиты сейчас:"));
        crate::limits::status_chip(ui);
    });
    ui.separator();
    let tools = egui::ScrollArea::vertical().id_salt("opt_tools").auto_shrink([false, true]).show(ui, |ui| {
        crate::opt::hidden::panel(ui, ready, rev, actions);
        ui.separator();
        crate::opt::detail::panel(ui, ready, rev, actions);
        ui.separator();
        crate::opt::portal::panel(ui, ready, rev, actions);
        ui.separator();
        crate::opt::fade::panel(ui, ready, rev, actions);
        ui.separator();
        crate::opt::nav::panel(ui, st, ready, actions);
    });
    theme::mark(ui.ctx(), "opt:tools", tools.inner_rect);
}
