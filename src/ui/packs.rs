//! The «Наборы» window: packs of models, materials and sounds kept by the editor — add, switch off, rename,
//! remove, hand to a teammate — and the line about packs a map needs, for «Проблемы».

use bevy_egui::egui;
use egui::{Color32, vec2};
use serde_json::json;

use super::theme::{self, ACCENT};
use crate::actions::{Action, Actions};
use crate::content::{self, library};

fn push(actions: &mut Actions, v: serde_json::Value) {
    match serde_json::from_value::<Action>(v.clone()) {
        Ok(a) => actions.push(a),
        Err(e) => crate::wlog!("наборы: команда {v} не разобрана: {e}"),
    }
}

fn btn(ui: &mut egui::Ui, text: &str, mark: &str) -> egui::Response {
    let b = ui.button(text);
    theme::mark(ui.ctx(), mark.to_string(), b.rect);
    b
}

/// Filled by the «Каталог» when «Показать в каталоге» is pressed: the pack whose models it should show.
pub static SHOW_IN_CATALOG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn window(ctx: &egui::Context, actions: &mut Actions) {
    if !content::shared().packs_open {
        return;
    }
    content::watch();
    let (busy, last, needs, used, off) = {
        let s = content::shared();
        (s.lib_busy.clone(), s.lib_last.clone(), s.needs.clone(), s.usage.packs.clone(), s.usage.off.clone())
    };
    let packs = library::packs();
    let mut open = true;
    egui::Window::new("Наборы")
        .id(egui::Id::new("packs_window"))
        .constrain_to(theme::work_rect())
        .open(&mut open)
        .collapsible(false)
        .default_size(theme::fit_size([560.0, 520.0]))
        .default_pos(theme::work_rect().left_top() + vec2(96.0, 40.0))
        .show(ctx, |ui| {
            theme::mark(ui.ctx(), "packs:window", ui.max_rect());
            ui.add(
                egui::Label::new(
                    "Набор — папка с моделями, материалами и звуками (например, аддон из мастерской). Добавленный набор виден в каталоге \
                     на всех картах, а то, что карта из него берёт, при сборке кладётся внутрь карты — игрокам ничего скачивать не нужно.",
                )
                .wrap(),
            );
            ui.horizontal_wrapped(|ui| {
                let b = ui.add_enabled(busy.is_none(), egui::Button::new(egui::RichText::new("Добавить набор…").size(15.0)).min_size(vec2(150.0, 32.0)));
                theme::mark(ui.ctx(), "packs:add", b.rect);
                if b.on_hover_text("Файл аддона .gma, пакет .vpk или архив .zip. Можно и просто перетащить его в окно редактора").clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_pick"}));
                }
                let b = ui.add_enabled(busy.is_none(), egui::Button::new("…или папку"));
                theme::mark(ui.ctx(), "packs:add_folder", b.rect);
                if b.on_hover_text("Папка, где внутри есть models, materials или sound").clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_pick", "folder": true}));
                }
                if btn(ui, "Показать папку наборов", "packs:reveal").on_hover_text(library::root().display().to_string()).clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_reveal"}));
                }
            });
            if content::accepting() {
                ui.horizontal_wrapped(|ui| {
                    let whole_id = egui::Id::new("share_whole_mine");
                    let mut whole = ui.ctx().data(|d| d.get_temp::<bool>(whole_id)).unwrap_or(false);
                    let b = ui.add_enabled(busy.is_none(), egui::Button::new("Отдать карту товарищу…"));
                    theme::mark(ui.ctx(), "packs:share", b.rect);
                    if b.on_hover_text("Один файл .zip: открытая карта и все наборы, из которых она берёт вещи. Товарищ перетащит его в окно своего редактора — наборы добавятся, карта откроется").clicked() {
                        push(actions, json!({"cmd": "assets", "op": "share_map", "whole_mine": whole}));
                    }
                    let r = ui.checkbox(&mut whole, "«Мои текстуры» целиком");
                    theme::mark(ui.ctx(), "packs:share_whole", r.rect);
                    if r.on_hover_text("Без галочки из «Моих текстур» в файл идут только те, что есть на этой карте").changed() {
                        ui.ctx().data_mut(|d| d.insert_temp(whole_id, whole));
                    }
                });
            }
            if let Some(b) = &busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::dim(b));
                });
            }
            match &last {
                Some(Ok(t)) => {
                    ui.add(egui::Label::new(egui::RichText::new(t).color(theme::AXIS[1])).wrap());
                }
                Some(Err(e)) => {
                    ui.add(egui::Label::new(egui::RichText::new(e).color(theme::ERROR)).wrap());
                }
                None => {}
            }
            if !needs.is_empty() || !off.is_empty() {
                needs_block(ui, actions, &needs, &off, "packs");
            }
            ui.separator();
            if packs.is_empty() {
                ui.label(theme::dim("Наборов пока нет. Перетащите в окно папку аддона, .gma или .zip — или нажмите «Добавить набор…»."));
            }
            egui::ScrollArea::vertical().id_salt("packs_list").auto_shrink([false, false]).show(ui, |ui| {
                for p in &packs {
                    row(ui, actions, p, used.iter().find(|(id, _, _)| *id == p.id).map(|(_, _, ids)| ids.len()).unwrap_or(0), busy.is_some());
                }
            });
        });
    if !open {
        content::shared().packs_open = false;
    }
}

fn row(ui: &mut egui::Ui, actions: &mut Actions, p: &library::Pack, used: usize, busy: bool) {
    let id = p.id.clone();
    let ask = egui::Id::new(("pack_remove", &id));
    let renaming = egui::Id::new(("pack_rename", &id));
    egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let mut on = p.m.on;
            // while a pack is being added, handed out or taken from a teammate's file the library is not touched
            let r = ui.add_enabled(!busy, egui::Checkbox::new(&mut on, ""));
            theme::mark(ui.ctx(), format!("packs:on:{id}"), r.rect);
            if r.on_hover_text(if p.m.on { "Включён: его вещи в каталоге, сборка их видит. Снять — выключить, файлы останутся" } else { "Выключен: вещей нет в каталоге, на картах они пропадут. Поставить — включить" }).changed() {
                push(actions, json!({"cmd": "assets", "op": "pack_on", "pack": id, "on": on}));
            }
            let editing = ui.ctx().data(|d| d.get_temp::<String>(renaming));
            match editing {
                Some(mut text) => {
                    let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(220.0));
                    theme::mark(ui.ctx(), format!("packs:name_edit:{id}"), r.rect);
                    let done = r.lost_focus() || btn(ui, "Готово", &format!("packs:rename_ok:{id}")).clicked();
                    if done {
                        ui.ctx().data_mut(|d| d.remove::<String>(renaming));
                        if text.trim() != p.m.name && !text.trim().is_empty() {
                            push(actions, json!({"cmd": "assets", "op": "pack_rename", "pack": id, "name": text.trim()}));
                        }
                    } else {
                        ui.ctx().data_mut(|d| d.insert_temp(renaming, text));
                    }
                }
                None => {
                    let col = if p.m.on { theme::TEXT } else { theme::TEXT_FAINT };
                    let r = ui.label(egui::RichText::new(&p.m.name).size(15.0).strong().color(col));
                    theme::mark(ui.ctx(), format!("packs:name:{id}"), r.rect);
                }
            }
            if used > 0 {
                ui.label(egui::RichText::new(format!("на карте: {used}")).color(ACCENT));
            }
        });
        let added = if p.m.added > 0 { format!(" · добавлен {}", crate::app::time::when(crate::app::time::from_unix(p.m.added))) } else { String::new() };
        ui.label(theme::dim(format!("{} · {}", content::pack_counts(p.m.models, p.m.materials, p.m.sounds), content::mb(p.m.bytes))));
        if !p.m.source.is_empty() {
            ui.label(theme::faint(format!("{}{added}", p.m.source)));
        }
        let asking = ui.ctx().data(|d| d.get_temp::<bool>(ask)).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            if p.m.models > 0 && p.m.on && btn(ui, "Показать в каталоге", &format!("packs:show:{id}")).clicked() {
                *SHOW_IN_CATALOG.lock().unwrap() = Some(format!("Набор «{}»", p.m.name));
            }
            if ui.add_enabled_ui(!busy, |ui| btn(ui, "Переименовать", &format!("packs:rename:{id}")).clicked()).inner {
                ui.ctx().data_mut(|d| d.insert_temp(renaming, p.m.name.clone()));
            }
            let b = ui.add_enabled(!busy, egui::Button::new("Выгрузить набор…"));
            theme::mark(ui.ctx(), format!("packs:export:{id}"), b.rect);
            if b.on_hover_text("Один файл .zip со всем набором — отдайте его тем, кто делает карту вместе с вами; у них: «Добавить набор…»").clicked() {
                push(actions, json!({"cmd": "assets", "op": "pack_export", "pack": id}));
            }
            if btn(ui, "Папка", &format!("packs:dir:{id}")).clicked() {
                push(actions, json!({"cmd": "assets", "op": "pack_reveal", "pack": id}));
            }
            if asking {
                let warn = if used > 0 {
                    let gone = if used == 1 { "она пропадёт" } else { "они пропадут" };
                    format!("Открытая карта берёт из него {} — {gone}. Убрать?", crate::names::count(used, "вещь", "вещи", "вещей"))
                } else {
                    "Убрать набор с диска?".to_string()
                };
                ui.label(egui::RichText::new(warn).color(theme::WARN));
                if ui.add_enabled_ui(!busy, |ui| btn(ui, "Да, убрать", &format!("packs:remove_yes:{id}")).clicked()).inner {
                    push(actions, json!({"cmd": "assets", "op": "pack_remove", "pack": id, "force": true}));
                    ui.ctx().data_mut(|d| d.remove::<bool>(ask));
                }
                if btn(ui, "Отмена", &format!("packs:remove_no:{id}")).clicked() {
                    ui.ctx().data_mut(|d| d.remove::<bool>(ask));
                }
            } else if ui.add_enabled_ui(!busy, |ui| btn(ui, "Убрать", &format!("packs:remove:{id}")).clicked()).inner {
                ui.ctx().data_mut(|d| d.insert_temp(ask, true));
            }
        });
    });
    ui.add_space(4.0);
}

/// The packs a map needs: missing ones (ask the map's author) and switched-off ones (with «Включить»).
pub fn needs_block(ui: &mut egui::Ui, actions: &mut Actions, needs: &[library::Need], off: &[(String, String, Vec<u64>)], at: &str) {
    egui::Frame::new().fill(Color32::from_rgb(52, 42, 26)).corner_radius(theme::RADIUS).inner_margin(6).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut shown: Vec<String> = Vec::new();
        for n in needs {
            ui.horizontal_wrapped(|ui| {
                match &n.off {
                    Some(id) => {
                        ui.label(egui::RichText::new(format!("Набор «{}» выключен — {} на карте не видно", n.name, crate::names::count(n.things, "вещи", "вещей", "вещей"))).color(theme::WARN));
                        if btn(ui, "Включить", &format!("{at}:need_on:{id}")).clicked() {
                            push(actions, json!({"cmd": "assets", "op": "pack_on", "pack": id, "on": true}));
                        }
                        shown.push(id.clone());
                    }
                    None => {
                        let r = ui.label(egui::RichText::new(format!("Нет набора «{}» — {} не видно", n.name, crate::names::count(n.things, "вещи", "вещей", "вещей"))).color(theme::WARN));
                        theme::mark(ui.ctx(), format!("{at}:need:{}", n.uid), r.rect);
                        r.on_hover_text("Карта брала эти вещи из набора, которого на этом компьютере нет. Попросите автора отдать вам карту («Файл → Отдать карту товарищу…» у него) или прислать файл набора — и перетащите полученный файл в окно редактора.");
                        if btn(ui, "Добавить набор…", &format!("{at}:need_add:{}", n.uid)).clicked() {
                            push(actions, json!({"cmd": "assets", "op": "pack_pick"}));
                        }
                    }
                }
            });
        }
        for (id, name, ids) in off.iter().filter(|(id, _, _)| !shown.contains(id)) {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new(format!("Набор «{name}» выключен — {} на карте без файла", crate::names::count(ids.len(), "вещь", "вещи", "вещей"))).color(theme::WARN));
                if btn(ui, "Включить набор", &format!("{at}:off_on:{id}")).clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_on", "pack": id, "on": true}));
                }
            });
        }
    });
}

/// The same lines for «Проблемы»; nothing when the map lacks no pack.
pub fn problems_block(ui: &mut egui::Ui, actions: &mut Actions) {
    content::watch();
    let (needs, off) = {
        let s = content::shared();
        (s.needs.clone(), s.usage.off.clone())
    };
    if needs.is_empty() && off.is_empty() {
        return;
    }
    needs_block(ui, actions, &needs, &off, "problems");
}
