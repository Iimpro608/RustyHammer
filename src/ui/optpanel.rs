//! The right panel of the «Оптимизация» mode: first a plain answer (is the map light, and if not, where it is
//! heavy), then the actions as buttons with a line each, then the tools themselves. The old ways in (the «Ещё»
//! window, the command search, the limits chip of the status line) open the same windows.

use bevy_egui::egui;

use super::theme;
use crate::cmds::{self, Cmd};
use crate::icons::{Icon, IconSet};
use crate::opt::summary;
use crate::settings::Settings;

#[allow(clippy::too_many_arguments)]
pub fn panel(ui: &mut egui::Ui, st: &Settings, ready: bool, out: &mut Vec<Cmd>, actions: &mut crate::actions::Actions, rev: (u64, u64), icons: &IconSet, cordons: &crate::cordon::CordonUi) {
    // one scroll for all of it: a tool asked for from the list above scrolls its findings into view
    let all = egui::ScrollArea::vertical().id_salt("opt_tools").auto_shrink([false, false]).show(ui, |ui| body(ui, st, ready, out, actions, rev, icons, cordons));
    theme::mark(ui.ctx(), "opt:tools", all.inner_rect);
}

#[allow(clippy::too_many_arguments)]
fn body(ui: &mut egui::Ui, st: &Settings, ready: bool, out: &mut Vec<Cmd>, actions: &mut crate::actions::Actions, rev: (u64, u64), icons: &IconSet, cordons: &crate::cordon::CordonUi) {
    answer(ui, ready, out);
    ui.add_space(8.0);
    ui.label(egui::RichText::new("Что сделать").strong());
    ui.add_space(2.0);
    for (cmd, key, icon, title, about) in ACTIONS {
        let n = key.and_then(summary::count);
        let r = action_row(ui, icons, *icon, title, about, n, ready).on_hover_text(cmds::tip(*cmd, st));
        theme::mark(ui.ctx(), format!("opt:do:{}", cmds::def(*cmd).id), r.rect);
        if r.clicked() {
            match key {
                Some(k) => summary::go(actions, k),
                None => out.push(*cmd),
            }
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(theme::dim("Лимиты сейчас:"));
        crate::limits::status_chip(ui);
    });
    ui.separator();
    cordon(ui, ready, actions, cordons);
    ui.separator();
    crate::opt::hidden::panel(ui, ready, rev, actions);
    ui.separator();
    crate::opt::detail::panel(ui, ready, rev, actions);
    ui.separator();
    crate::opt::portal::panel(ui, ready, rev, actions);
    ui.separator();
    crate::opt::fade::panel(ui, ready, rev, actions);
    ui.separator();
    crate::opt::nav::panel(ui, st, ready, actions);
}

/// The actions of the mode, with what each does in a line; `key` names the panel tool that looks.
const ACTIONS: &[(Cmd, Option<&str>, Icon, &str, &str)] = &[
    (Cmd::OptHidden, Some("hidden"), Icon::OptHidden, "Невидимые грани", "закрасить «пустотой» стороны блоков, которых игрок не увидит"),
    (Cmd::OptDetail, Some("detail"), Icon::OptDetail, "Мелкие блоки — в детали", "ящики, ступени, балки в стенах: карта считается проще"),
    (Cmd::OptPortal, Some("portal"), Icon::OptPortal, "Порталы в дверях", "за закрытой дверью игра не рисует комнату"),
    (Cmd::OptFade, Some("fade"), Icon::OptFade, "Дальность мелких вещей", "мелочь пропадает вдали, а не рисуется через всю карту"),
    (Cmd::Cordon, None, Icon::OptCordon, "Собрать только часть карты", "рамка вокруг места: сборка возьмёт только то, что внутри"),
    (Cmd::Heavy, None, Icon::Stats, "Что тяжёлое", "соберёт карту и покажет цветом, что нагружает больше всего"),
    (Cmd::Limits, None, Icon::Problems, "Лимиты карты", "сколько карта взяла от пределов движка: грани, свет, сущности"),
    (Cmd::Stats, None, Icon::Stats, "Счёт вещей", "сколько на карте моделей, блоков и источников света"),
];

/// The first thing in the panel: is the map light, and if not, where it is heavy.
fn answer(ui: &mut egui::Ui, ready: bool, out: &mut Vec<Cmd>) {
    let p = summary::with(|s| s.plain.clone());
    let busy = summary::with(|s| s.busy && s.counts.is_none());
    let fr = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if p.text.is_empty() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim("Смотрю, тяжёлая ли карта…"));
            });
            return;
        }
        let col = if p.heavy { theme::WARN } else { crate::limits::Level::Ok.color() };
        let r = ui.add(egui::Label::new(egui::RichText::new(&p.text).size(15.0).strong().color(col)).wrap());
        theme::mark(ui.ctx(), "opt:answer", r.rect);
        ui.add(egui::Label::new(theme::faint(&p.more)).wrap());
        if busy {
            ui.label(theme::faint("считаю, что можно облегчить…"));
        }
        if p.heavy {
            let (label, cmd) = match (p.built, p.limit) {
                (true, _) => ("Показать и облегчить", Cmd::Heavy),
                (false, true) => ("Лимиты карты", Cmd::Limits),
                (false, false) => ("Что тяжёлое", Cmd::Heavy),
            };
            let b = ui.add_enabled(ready, egui::Button::new(egui::RichText::new(label).strong()));
            theme::mark(ui.ctx(), "opt:answer:go", b.rect);
            if b.clicked() {
                out.push(cmd);
            }
        }
    });
    theme::mark(ui.ctx(), "opt:answer:box", fr.response.rect);
}

/// One action: its icon, its name with the count found, and the line on what it does; all of it is the button.
fn action_row(ui: &mut egui::Ui, icons: &IconSet, icon: Icon, title: &str, about: &str, n: Option<usize>, ready: bool) -> egui::Response {
    let w = ui.available_width();
    let pad = 6.0;
    let text_w = w - 24.0 - pad * 3.0;
    let head = match n {
        Some(n) if n > 0 => format!("{title} · {n}"),
        Some(_) => format!("{title} · нечего"),
        None => title.to_string(),
    };
    let tg = ui.painter().layout(head, egui::FontId::proportional(13.5), theme::TEXT, text_w);
    let ag = ui.painter().layout(about.to_string(), egui::FontId::proportional(12.0), theme::TEXT_DIM, text_w);
    let h = (tg.size().y + ag.size().y + pad * 2.0 + 2.0).max(24.0 + pad * 2.0);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(w, h), if ready { egui::Sense::click() } else { egui::Sense::hover() });
    if r.hovered() && ready {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::SURFACE_HI);
    }
    let ic = egui::Rect::from_min_size(rect.min + egui::vec2(pad, pad), egui::vec2(24.0, 24.0));
    let tint = if ready { theme::TEXT } else { theme::TEXT_FAINT };
    crate::icons::paint(ui.painter(), ic, icon, tint, icons);
    let x = ic.right() + pad * 1.5;
    let th = tg.size().y;
    ui.painter().galley(egui::pos2(x, rect.top() + pad), tg, tint);
    ui.painter().galley(egui::pos2(x, rect.top() + pad + th + 2.0), ag, theme::TEXT_DIM);
    r
}

/// «Собрать только часть карты»: the cordon's switch, its size, and the way to draw or change it.
fn cordon(ui: &mut egui::Ui, ready: bool, actions: &mut crate::actions::Actions, c: &crate::cordon::CordonUi) {
    use crate::actions::Action;
    use crate::cordon::CordonReq;
    let req = |op: &str, on: Option<bool>| Action::Cordon(CordonReq { op: op.into(), on, ..Default::default() });
    ui.label(egui::RichText::new("Собрать только часть карты").strong());
    ui.add(egui::Label::new(theme::faint("Рамка (кордон) вокруг места: включённая, она оставляет в сборке только то, что внутри, и закрывает себя небом.")).wrap());
    let first = c.c.list.first();
    match first {
        Some(k) => {
            let mut on = c.c.active;
            let r = ui.add_enabled(ready, egui::Checkbox::new(&mut on, "Собирать только внутри рамки"));
            theme::mark(ui.ctx(), "cordon:on", r.rect);
            if r.changed() {
                actions.push(req("on", Some(on)));
            }
            let m = |v: f32| crate::names::num((v / crate::tools::UNITS_PER_M) as f64, 0);
            ui.label(theme::dim(format!("Рамка {} × {} м, высота {} м", m(k.hi[0] - k.lo[0]), m(k.hi[1] - k.lo[1]), m(k.hi[2] - k.lo[2]))));
        }
        None => {
            ui.label(theme::dim("Рамки пока нет."));
        }
    }
    ui.horizontal_wrapped(|ui| {
        let label = if c.edit { "Хватит править" } else if first.is_some() { "Править рамку" } else { "Нарисовать рамку" };
        let b = ui.add_enabled(ready, egui::Button::new(label));
        theme::mark(ui.ctx(), "cordon:edit", b.rect);
        if b.clicked() {
            actions.push(req("edit", Some(!c.edit)));
        }
        if first.is_some() {
            let d = ui.add_enabled(ready, egui::Button::new("Убрать рамку"));
            theme::mark(ui.ctx(), "cordon:clear", d.rect);
            if d.clicked() {
                actions.push(req("clear", None));
            }
        }
    });
    if c.edit {
        ui.add(egui::Label::new(theme::faint(crate::cmds::fill("{mouse:drag} по земле — новая рамка; квадратные ручки — размер, круглая — переставить; Esc — хватит."))).wrap());
    }
}
