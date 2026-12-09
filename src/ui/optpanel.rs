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
    cordon(ui, ready, actions, cordons, icons);
    ui.separator();
    crate::opt::overlap::panel(ui, ready, rev, actions);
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
    (Cmd::OptOverlap, Some("overlap"), Icon::OptOverlap, "Блоки друг в друге", "обрезать спрятанные части блоков и убрать лишние блоки"),
    (Cmd::OptHidden, Some("hidden"), Icon::OptHidden, "Невидимые грани", "закрасить «пустотой» стороны блоков, которых игрок не увидит"),
    (Cmd::OptDetail, Some("detail"), Icon::OptDetail, "Мелкие блоки — в детали", "ящики, ступени, балки в стенах: карта считается проще"),
    (Cmd::OptPortal, Some("portal"), Icon::OptPortal, "Порталы в дверях", "за закрытой дверью игра не рисует комнату"),
    (Cmd::OptFade, Some("fade"), Icon::OptFade, "Дальность мелких вещей", "мелочь пропадает вдали, а не рисуется через всю карту"),
    (Cmd::Cordon, None, Icon::OptCordon, "Собрать только часть карты", "области вокруг мест: сборка возьмёт только то, что внутри них"),
    (Cmd::Heavy, None, Icon::Heavy, "Что тяжёлое", "соберёт карту и покажет цветом, что нагружает больше всего"),
    (Cmd::Limits, None, Icon::Limits, "Лимиты карты", "сколько карта взяла от пределов движка: грани, свет, сущности"),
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

/// A button with its icon in front of the words.
fn icon_text(ui: &mut egui::Ui, icons: &IconSet, icon: Icon, text: &str, enabled: bool) -> egui::Response {
    match icons.tex.get(icon.id()) {
        Some(t) => ui.add_enabled(enabled, egui::Button::image_and_text(egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(theme::TEXT), text)),
        None => ui.add_enabled(enabled, egui::Button::new(text)),
    }
}

/// «Собрать только часть карты»: the build areas, each with its name, tick, «Показать» and «Убрать»,
/// the main switch, and the way to draw more.
fn cordon(ui: &mut egui::Ui, ready: bool, actions: &mut crate::actions::Actions, c: &crate::cordon::CordonUi, icons: &IconSet) {
    use crate::actions::Action;
    use crate::cordon::CordonReq;
    let req = |op: &str, index: Option<usize>, on: Option<bool>| Action::Cordon(CordonReq { op: op.into(), index, on, ..Default::default() });
    ui.label(egui::RichText::new("Собрать только часть карты").strong());
    ui.add(egui::Label::new(theme::faint("Области сборки — коробки вокруг мест карты. Пока включена хоть одна, сборка возьмёт только то, что внутри них, и закроет их небом: так быстро проверить одно место.")).wrap());
    let list = &c.c.list;
    let building = !c.c.build_boxes().is_empty();
    if list.is_empty() {
        let r = ui.label(theme::dim("Областей нет — сборка возьмёт всю карту."));
        theme::mark(ui.ctx(), "cordon:state", r.rect);
    } else {
        let mut on = c.c.active;
        let r = ui.add_enabled(ready, egui::Checkbox::new(&mut on, "Собирать только отмеченные области"));
        theme::mark(ui.ctx(), "cordon:on", r.rect);
        if r.changed() {
            actions.push(req(if on { "on" } else { "off" }, None, None));
        }
        let m = |v: f32| crate::names::num((v / crate::tools::UNITS_PER_M) as f64, 0);
        for (i, k) in list.iter().enumerate() {
            ui.horizontal(|ui| {
                let mut tick = k.active;
                let t = ui.add_enabled(ready, egui::Checkbox::without_text(&mut tick)).on_hover_text("Собирать эту область");
                theme::mark(ui.ctx(), format!("cordon:area:{i}:on"), t.rect);
                if t.changed() {
                    actions.push(req("area", Some(i), Some(tick)));
                }
                // the name is typed into the editor's own text and written once, whatever comes next: one undo step
                let side = 24.0 * 2.0 + 8.0;
                let w = (ui.available_width() - side - 70.0).clamp(60.0, 170.0);
                let was = k.name.clone();
                let n = ui
                    .add_enabled_ui(ready, |ui| {
                        super::typing::text(ui, super::typing::Owner::Map, egui::Id::new(("cordon_name", i)), &k.name, |t| t.desired_width(w), move |name| {
                            let name = name.trim();
                            (name != was && !name.is_empty()).then(|| Action::Cordon(CordonReq { op: "rename".into(), index: Some(i), name: Some(name.to_string()), ..Default::default() }))
                        })
                    })
                    .inner
                    .resp
                    .on_hover_text("Имя области: впишите своё");
                theme::mark(ui.ctx(), format!("cordon:area:{i}:name"), n.rect);
                let b = &k.boxes[0];
                let size = if k.boxes.len() > 1 { format!("{} коробки", k.boxes.len()) } else { format!("{} × {} м", m(b.hi[0] - b.lo[0]), m(b.hi[1] - b.lo[1])) };
                let chosen = c.edit && c.chosen == Some(i);
                let col = if chosen { theme::ACCENT } else if k.active && c.c.active { theme::TEXT_DIM } else { theme::TEXT_FAINT };
                let sz = ui.add(egui::Label::new(egui::RichText::new(size).size(12.0).color(col)).sense(egui::Sense::click())).on_hover_text("Выбрать эту область: Delete её уберёт");
                theme::mark(ui.ctx(), format!("cordon:area:{i}:size"), sz.rect);
                if sz.clicked() {
                    actions.push(req("choose", Some(i), None));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let d = theme::icon_button_sized(ui, icons, Icon::OptAreaRemove, &format!("Убрать область «{}» (карта остаётся как есть)", k.name), false, ready, 20.0);
                    theme::mark(ui.ctx(), format!("cordon:area:{i}:remove"), d.rect);
                    if d.clicked() {
                        actions.push(req("remove", Some(i), None));
                    }
                    let s = theme::icon_button_sized(ui, icons, Icon::OptAreaShow, &format!("Показать область «{}» в 3D-виде", k.name), false, ready, 20.0);
                    theme::mark(ui.ctx(), format!("cordon:area:{i}:show"), s.rect);
                    if s.clicked() {
                        actions.push(req("show", Some(i), None));
                    }
                });
            });
        }
        let names: Vec<&str> = if c.c.active { list.iter().filter(|k| k.active).map(|k| k.name.as_str()).collect() } else { Vec::new() };
        let r = if building {
            ui.add(egui::Label::new(egui::RichText::new(crate::cordon::say_names("Сборка возьмёт только", &names)).size(12.5).color(theme::ACCENT)).wrap())
        } else {
            ui.add(egui::Label::new(theme::dim("Все области выключены — сборка возьмёт всю карту.")).wrap())
        };
        theme::mark(ui.ctx(), "cordon:state", r.rect);
        let fitted: Vec<String> = list.iter().filter(|k| k.fitted).map(|k| format!("«{}»", k.name)).collect();
        if !fitted.is_empty() {
            let text = if fitted.len() == 1 {
                format!("Область {} выходит за край карты или слишком тонкая — сборка возьмёт её подогнанной.", fitted[0])
            } else {
                format!("Области {} выходят за край карты или слишком тонкие — сборка возьмёт их подогнанными.", fitted.join(", "))
            };
            let r = ui.add(egui::Label::new(egui::RichText::new(text).size(12.5).color(theme::WARN)).wrap());
            theme::mark(ui.ctx(), "cordon:fitted", r.rect);
        }
        if c.dim_over {
            let r = ui.add(egui::Label::new(theme::faint(format!("В 3D-виде затемнено вокруг первых {} коробок, сборка возьмёт все.", crate::cordon::DIM_MAX))).wrap());
            theme::mark(ui.ctx(), "cordon:dim_over", r.rect);
        }
        if list.len() >= crate::cordon::MAX_AREAS {
            let r = ui.add(egui::Label::new(theme::faint(format!("Областей {} — это предел. Чтобы нарисовать новую, уберите лишнюю.", crate::cordon::MAX_AREAS))).wrap());
            theme::mark(ui.ctx(), "cordon:max", r.rect);
        }
    }
    ui.horizontal_wrapped(|ui| {
        let label = if c.edit { "Готово" } else if list.is_empty() { "Нарисовать область" } else { "Добавить область" };
        let b = icon_text(ui, icons, Icon::OptAreaAdd, label, ready).on_hover_text(crate::cmds::fill(if c.edit { "Закончить рисование областей (Esc)" } else { "{mouse:drag} по земле — появится область сборки" }));
        theme::mark(ui.ctx(), "cordon:edit", b.rect);
        if b.clicked() {
            actions.push(req("edit", None, Some(!c.edit)));
        }
        if building {
            let a = icon_text(ui, icons, Icon::OptAreaAll, "Собирать всю карту", ready).on_hover_text("Выключить все области: они останутся на карте и включатся галочкой");
            theme::mark(ui.ctx(), "cordon:all", a.rect);
            if a.clicked() {
                actions.push(req("off", None, None));
            }
        }
        if !list.is_empty() {
            let one = list.len() == 1;
            let d = icon_text(ui, icons, Icon::OptAreaRemove, if one { "Убрать область" } else { "Убрать все области" }, ready).on_hover_text(crate::cmds::fill("Убрать области сборки; карта остаётся как есть, {key:edit.undo} вернёт"));
            theme::mark(ui.ctx(), "cordon:clear", d.rect);
            if d.clicked() {
                actions.push(req("clear", None, None));
            }
        }
    });
    if c.edit {
        ui.add(egui::Label::new(theme::faint(crate::cmds::fill("{mouse:drag} по земле — появится ещё одна область во всю высоту карты. Тяните квадратную ручку — сторона сдвинется, круглую — область переедет, треугольники — верх и низ. {mouse:left} по размеру в списке выбирает область, Delete её убирает. Esc — отменить, ещё раз Esc — готово."))).wrap());
    }
}
