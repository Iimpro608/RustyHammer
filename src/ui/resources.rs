//! The «Ресурсы» tab of the catalogue (the project's own folder: add, look, find what is missing) and the card a
//! dropped picture gets before it becomes a material.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use egui::{Color32, Rect, Sense, TextureId, vec2};
use serde_json::json;

use super::theme::{self, ACCENT, TEXT_DIM};
use super::{Tool, UiState};
use crate::actions::{Action, Actions};
use crate::catalog::Catalog;
use crate::content::import::{Clear, Motion, SURFACES, Second, Use};
use crate::content::recolor::Tone;
use crate::content::{self, Kind};
use crate::editor::Selection;
use crate::icons::{self, Icon};

/// Gold-edged tag on a tile of the project's own resource.
pub fn own_badge(p: &egui::Painter, r: Rect) {
    let g = p.layout_no_wrap("свой".into(), egui::FontId::proportional(9.0), Color32::BLACK);
    let rr = Rect::from_min_size(r.left_top() + vec2(4.0, 4.0), g.size() + vec2(6.0, 0.0));
    p.rect_filled(rr, 2.0, ACCENT);
    p.galley(rr.min + vec2(3.0, 0.0), g, Color32::BLACK);
}

// ------------------------------------------------------------------------------------------ pictures

enum Pic {
    Waiting,
    Ready(egui::TextureHandle),
    None,
}

#[derive(Default)]
struct Tab {
    filter: String,
    search: String,
    pics: HashMap<String, Pic>,
    tx: Option<mpsc::Sender<(String, PathBuf, bool)>>,
    rx: Option<mpsc::Receiver<(String, Option<(u32, u32, Vec<u8>)>)>>,
    rev: u64,
    /// The small pictures as pixels, for the recoloured sample of a copy.
    raw: HashMap<String, (u32, u32, Vec<u8>)>,
    toned: Option<(String, Tone, egui::TextureHandle)>,
}

static TAB: std::sync::LazyLock<Mutex<Tab>> = std::sync::LazyLock::new(Default::default);

/// A small picture of a file: a VTF read by the editor's reader, any other picture by the image library.
fn small(p: &Path, vtf: bool) -> Option<(u32, u32, Vec<u8>)> {
    if vtf {
        let b = std::fs::read(p).ok()?;
        return crate::texture::load_small_rgba(&b, 128).map(|(w, h, px, _)| (w, h, px));
    }
    let img = image::open(p).ok()?.thumbnail(128, 128).to_rgba8();
    Some((img.width(), img.height(), img.into_raw()))
}

impl Tab {
    fn pic(&mut self, ctx: &egui::Context, key: &str, file: &Path, vtf: bool) -> Option<TextureId> {
        if self.tx.is_none() {
            let (tx, rx) = mpsc::channel::<(String, PathBuf, bool)>();
            let (btx, brx) = mpsc::channel();
            crate::bg::spawn(move || {
                while let Ok((k, p, v)) = rx.recv() {
                    if btx.send((k, small(&p, v))).is_err() {
                        break;
                    }
                }
            });
            self.tx = Some(tx);
            self.rx = Some(brx);
        }
        if let Some(rx) = &self.rx {
            for (k, img) in rx.try_iter().collect::<Vec<_>>() {
                if let Some(i) = &img {
                    self.raw.insert(k.clone(), i.clone());
                }
                let p = match img {
                    Some((w, h, px)) => Pic::Ready(ctx.load_texture(format!("res:{k}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR)),
                    None => Pic::None,
                };
                self.pics.insert(k, p);
            }
        }
        match self.pics.get(key) {
            Some(Pic::Ready(t)) => Some(t.id()),
            Some(_) => None,
            None => {
                if let Some(tx) = &self.tx {
                    let _ = tx.send((key.to_string(), file.to_path_buf(), vtf));
                }
                self.pics.insert(key.to_string(), Pic::Waiting);
                ctx.request_repaint();
                None
            }
        }
    }
}

impl Tab {
    /// The small picture with a copy's colour turned: made again only when the colour changes.
    fn toned(&mut self, ctx: &egui::Context, key: &str, file: &Path, vtf: bool, tone: Tone) -> Option<TextureId> {
        let plain = self.pic(ctx, key, file, vtf);
        if tone.is_plain() {
            return plain;
        }
        if let Some((k, t, h)) = &self.toned {
            if k == key && *t == tone {
                return Some(h.id());
            }
        }
        let (w, h, mut px) = self.raw.get(key)?.clone();
        tone.apply(&mut px);
        let handle = ctx.load_texture("res:toned", egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.toned = Some((key.to_string(), tone, handle));
        Some(id)
    }
}

/// The texture file a material's picture comes from, in the project folder.
fn material_picture(root: &Path, e: &content::Entry) -> Option<PathBuf> {
    e.files.iter().find(|f| f.ends_with(".vtf")).map(|f| root.join(f))
}

// ------------------------------------------------------------------------------------------ the tab

fn kind_icon(k: Kind) -> Icon {
    match k {
        Kind::Model => Icon::EntProp,
        Kind::Material | Kind::Texture => Icon::ToolFaces,
        Kind::Sound => Icon::EntSound,
    }
}

fn select_json(ids: &[u64]) -> Option<Action> {
    serde_json::from_value(json!({"cmd": "select", "ids": ids})).ok()
}

pub fn panel(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, cat: Option<&mut Catalog>, tex: &HashMap<String, TextureId>, sel: &Selection) {
    {
        content::shared().watched = Some(std::time::Instant::now());
    }
    let set = &u.icons;
    let (root, entries, usage, last, busy, cards) = {
        let s = content::shared();
        (s.root.clone(), s.entries.clone(), s.usage.clone(), s.last.clone(), s.busy, s.cards.len())
    };
    let Some(root) = root else {
        ui.label(theme::dim("Ресурсы появятся, когда откроется карта."));
        return;
    };
    let mut tab = TAB.lock().unwrap();
    let rev = content::rev();
    if tab.rev != rev {
        tab.rev = rev;
        tab.pics.clear();
    }
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let b = ui.add(egui::Button::new(egui::RichText::new("Добавить…").size(15.0)).min_size(vec2(130.0, 32.0)));
        theme::mark(ui.ctx(), "res:add", b.rect);
        if b.on_hover_text("Выбрать картинки, модели, материалы или звуки на диске").clicked() {
            push(actions, json!({"cmd": "assets", "op": "pick"}));
        }
        let b = ui.add(egui::Button::new(egui::RichText::new("Показать в папке").size(15.0)).min_size(vec2(150.0, 32.0)));
        theme::mark(ui.ctx(), "res:reveal", b.rect);
        if b.on_hover_text(root.display().to_string()).clicked() {
            push(actions, json!({"cmd": "assets", "op": "reveal"}));
        }
    });
    ui.label(theme::faint("Перетащите в окно картинки, модели или звуки — они лягут в папку проекта и уйдут в карту при сборке."));
    if busy > 0 || cards > 0 {
        ui.horizontal(|ui| {
            if busy > 0 {
                ui.spinner();
                ui.label(theme::dim("Делаю материал…"));
            } else {
                ui.label(egui::RichText::new(format!("Ждут карточки: {cards}")).color(ACCENT));
            }
        });
    }
    if let Some(o) = &last {
        if !o.refused.is_empty() {
            let mut close = false;
            egui::Frame::new().fill(Color32::from_rgb(58, 30, 28)).corner_radius(theme::RADIUS).inner_margin(8).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(egui::RichText::new("Не добавлено").strong().color(theme::ERROR));
                for (n, why) in &o.refused {
                    ui.add(egui::Label::new(egui::RichText::new(format!("{n}: {why}")).size(13.0)).wrap());
                }
                let b = ui.small_button("Понятно");
                theme::mark(ui.ctx(), "res:refused_ok", b.rect);
                close = b.clicked();
            });
            theme::mark(ui.ctx(), "res:refused", ui.min_rect());
            if close {
                content::shared().last = None;
            }
        }
    }
    // filters
    let count = |k: Option<Kind>| entries.iter().filter(|e| k.is_none_or(|k| e.kind == k || (k == Kind::Material && e.kind == Kind::Texture))).count();
    let unused = entries.iter().filter(|e| !usage.used.contains_key(&e.rel)).count();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (code, icon, text, n) in [
            ("", None, "Все", count(None)),
            ("model", Some(Icon::EntProp), "Модели", count(Some(Kind::Model))),
            ("material", Some(Icon::ToolFaces), "Материалы", count(Some(Kind::Material))),
            ("sound", Some(Icon::EntSound), "Звуки", count(Some(Kind::Sound))),
            ("unused", None, "Не используются", unused),
        ] {
            let r = theme::chip(ui, set, icon, text, Some(n), tab.filter == code);
            theme::mark(ui.ctx(), format!("res:filter:{code}"), r.rect);
            if r.clicked() {
                tab.filter = code.to_string();
            }
        }
        if !usage.missing.is_empty() {
            let on = tab.filter == "missing";
            let r = theme::chip(ui, set, Some(Icon::WarnBanned), "Нет на диске", Some(usage.missing.len()), on).on_hover_text("Карта ссылается на них, а файлов нет ни в проекте, ни в игре");
            ui.painter().rect_stroke(r.rect, 8.0, egui::Stroke::new(1.5, theme::ERROR), egui::StrokeKind::Inside);
            theme::mark(ui.ctx(), "res:filter:missing", r.rect);
            if r.clicked() {
                tab.filter = if on { String::new() } else { "missing".into() };
            }
        }
    });
    if count(Some(Kind::Model)) > 0 {
        let b = ui.button("Строить из своих моделей (1–9)").on_hover_text("Полоса внизу вида: клавиши 1–9 берут модель, она прилипает к соседним");
        theme::mark(ui.ctx(), "res:bar", b.rect);
        if b.clicked() {
            super::kitbar::open(None);
        }
    }
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::hover());
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Icon::Search, TEXT_DIM, set);
        let s = ui.add(egui::TextEdit::singleline(&mut tab.search).hint_text("Поиск по имени").desired_width(ui.available_width() - 4.0));
        theme::mark(ui.ctx(), "res:search", s.rect);
    });
    if let Some(line) = content::pack_line() {
        ui.label(theme::faint(format!("{line} уйдут в карту при сборке")));
    }
    let q = tab.search.trim().to_lowercase();

    if tab.filter == "missing" {
        missing_list(ui, actions, &usage.missing, &q);
        return;
    }
    let rows: Vec<&content::Entry> = entries
        .iter()
        .filter(|e| match tab.filter.as_str() {
            "model" => e.kind == Kind::Model,
            "material" => matches!(e.kind, Kind::Material | Kind::Texture),
            "sound" => e.kind == Kind::Sound,
            "unused" => !usage.used.contains_key(&e.rel),
            _ => true,
        })
        .filter(|e| q.is_empty() || e.rel.contains(&q) || e.title.as_ref().is_some_and(|t| t.to_lowercase().contains(&q)))
        .collect();
    if entries.is_empty() {
        ui.add_space(12.0);
        ui.label(theme::dim("Папка проекта пока пуста."));
        ui.label(theme::faint(root.display().to_string()));
        return;
    }
    let cell = vec2(104.0, 122.0);
    let cols = ((ui.available_width() / (cell.x + 4.0)).floor() as usize).max(1);
    let mut cat = cat;
    let mut want_thumb: Vec<String> = Vec::new();
    let mut place: Option<String> = None;
    let mut paint: Option<String> = None;
    let mut sound: Option<String> = None;
    let ctx = ui.ctx().clone();
    egui::ScrollArea::vertical().id_salt("res_scroll").auto_shrink([false, false]).show_rows(ui, cell.y + 4.0, rows.len().div_ceil(cols), |ui, range| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for r in range {
            ui.horizontal(|ui| {
                for (k, e) in rows.iter().enumerate().skip(r * cols).take(cols) {
                    let thumb = match e.kind {
                        Kind::Model => {
                            let t = tex.get(&e.rel).copied();
                            if t.is_none() {
                                want_thumb.push(e.rel.clone());
                            }
                            t
                        }
                        Kind::Material | Kind::Texture => material_picture(&root, e).and_then(|p| tab.pic(&ctx, &e.rel, &p, true)),
                        Kind::Sound => None,
                    };
                    let used = usage.used.get(&e.rel);
                    let (rect, resp) = ui.allocate_exact_size(cell, Sense::click());
                    let p = ui.painter();
                    let pic = Rect::from_min_size(rect.min, vec2(cell.x, cell.x));
                    p.rect_filled(pic, 4.0, theme::SURFACE);
                    match thumb {
                        Some(t) => {
                            p.image(t, pic.shrink(2.0), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            icons::paint(p, Rect::from_center_size(pic.center(), vec2(40.0, 40.0)), kind_icon(e.kind), TEXT_DIM, set);
                        }
                    }
                    if resp.hovered() {
                        p.rect_stroke(pic, 4.0, egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
                    }
                    own_badge(p, pic);
                    if used.is_some() {
                        let g = p.layout_no_wrap("на карте".into(), egui::FontId::proportional(10.0), Color32::WHITE);
                        let rr = Rect::from_min_size(pic.right_bottom() - g.size() - vec2(10.0, 5.0), g.size() + vec2(6.0, 2.0));
                        p.rect_filled(rr, 3.0, Color32::from_black_alpha(170));
                        p.galley(rr.min + vec2(3.0, 1.0), g, Color32::WHITE);
                    }
                    let short = e.title.clone().unwrap_or_else(|| e.name.rsplit('/').next().unwrap_or(&e.name).trim_end_matches(".mdl").to_string());
                    let short = if short.chars().count() > 15 { short.chars().take(14).collect::<String>() + "…" } else { short };
                    let g = p.layout_no_wrap(short, egui::FontId::proportional(12.0), theme::TEXT);
                    p.galley(egui::pos2(rect.min.x, pic.max.y + 2.0), g, theme::TEXT);
                    theme::mark(ui.ctx(), format!("res:item:{k}"), rect);
                    theme::mark(ui.ctx(), format!("res:{}", e.rel), rect);
                    let what = match e.kind {
                        Kind::Model => "Нажмите — поставить на карту",
                        Kind::Material | Kind::Texture => "Нажмите — покрасить выбранные грани или блоки",
                        Kind::Sound => "Нажмите — поставить звук на карту",
                    };
                    let size = content::mb(e.bytes);
                    let resp = resp.on_hover_text(format!("{}\n{} · {size}{}\n{what} · {}", e.rel, e.kind.ru(), used.map(|v| format!(" · на карте: {}", v.len())).unwrap_or_default(), crate::cmds::fill("{mouse:right} — ещё")));
                    if resp.clicked() {
                        match e.kind {
                            Kind::Model => place = Some(e.rel.clone()),
                            Kind::Material => paint = Some(e.name.clone()),
                            Kind::Sound => sound = Some(e.rel.clone()),
                            _ => {}
                        }
                    }
                    resp.context_menu(|ui| {
                        let b = ui.button("Показать в папке");
                        theme::mark(ui.ctx(), "res:menu:reveal", b.rect);
                        if b.clicked() {
                            push(actions, json!({"cmd": "assets", "op": "reveal", "rel": e.rel}));
                            ui.close();
                        }
                        if e.kind == Kind::Sound && mark_btn(ui, "Послушать", "res:menu:listen").clicked() {
                            push(actions, json!({"cmd": "sound", "play": e.rel.trim_start_matches("sound/")}));
                            ui.close();
                        }
                        if let Some(ids) = used.filter(|v| !v.is_empty()) {
                            if mark_btn(ui, &format!("Выбрать на карте ({})", ids.len()), "res:menu:select").clicked() {
                                if let Some(a) = select_json(ids) {
                                    actions.push(a);
                                }
                                ui.close();
                            }
                        }
                        let b = ui.add_enabled(used.is_none(), egui::Button::new("Убрать из проекта")).on_disabled_hover_text("Стоит на карте — сначала уберите его оттуда");
                        theme::mark(ui.ctx(), "res:menu:remove", b.rect);
                        if b.clicked() {
                            push(actions, json!({"cmd": "assets", "op": "remove", "rel": e.rel}));
                            ui.close();
                        }
                    });
                }
            });
        }
    });
    if let Some(cat) = cat.as_deref_mut() {
        for p in want_thumb.into_iter().take(16) {
            cat.thumb(&p);
        }
    }
    if let Some(p) = place {
        if u.tool == Tool::Foliage {
            if !u.foliage.models.contains(&p) {
                u.foliage.models.push(p);
            }
            u.foliage.preset = None;
            u.foliage.own = None;
        } else {
            u.tool = Tool::Place(p);
        }
    }
    if let Some(s) = sound {
        super::things::take(u, "sound", Some(s));
    }
    if let Some(m) = paint {
        if sel.ids.is_empty() && u.tool != Tool::Faces {
            u.tool = Tool::Faces;
            actions.last_ui = Some("Выберите грань (или блок) и нажмите на материал ещё раз — или возьмите его в «Сменить…»".into());
        } else {
            push(actions, json!({"cmd": "face", "op": "material", "material": m}));
        }
    }
}

fn mark_btn(ui: &mut egui::Ui, text: &str, name: &str) -> egui::Response {
    let b = ui.button(text);
    theme::mark(ui.ctx(), name.to_string(), b.rect);
    b
}

fn missing_list(ui: &mut egui::Ui, actions: &mut Actions, missing: &[content::Missing], q: &str) {
    ui.label(egui::RichText::new("Карта ссылается на эти файлы, а их нет ни в проекте, ни в игре. В игре на их месте будет пусто или клетка.").color(theme::ERROR).size(13.0));
    egui::ScrollArea::vertical().id_salt("res_missing").auto_shrink([false, false]).show(ui, |ui| {
        for (k, m) in missing.iter().filter(|m| q.is_empty() || m.name.contains(q)).enumerate() {
            egui::Frame::new().fill(Color32::from_rgb(52, 30, 28)).corner_radius(theme::RADIUS).inner_margin(6).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(m.kind.ru()).color(theme::ERROR));
                    ui.add(egui::Label::new(egui::RichText::new(&m.name).strong()).truncate());
                });
                ui.horizontal(|ui| {
                    ui.label(theme::dim(format!("использует: {}", crate::names::count(m.ids.len(), "вещь", "вещи", "вещей"))));
                    if !m.ids.is_empty() {
                        let b = ui.small_button("Выбрать");
                        theme::mark(ui.ctx(), format!("res:missing:{k}"), b.rect);
                        if b.clicked() {
                            if let Some(a) = select_json(&m.ids) {
                                actions.push(a);
                            }
                            push(actions, json!({"cmd": "focus"}));
                        }
                    }
                });
            });
        }
    });
}

/// The warning about models from workshop addons, with «Вложить в карту» and «Показать на карте». Shown in the
/// build window and in «Проблемы»; `at` tells their marks apart.
pub fn workshop_block(ui: &mut egui::Ui, actions: &mut Actions, at: &str) {
    content::watch();
    let w = content::workshop_report();
    let Some(line) = w.line() else { return };
    let ask = egui::Id::new(("workshop_ask", at));
    // one row: a few words, the buttons at its right; the full sentence and the packs are in the hover. In a tall
    // build window a longer block would push the buttons below the fold
    egui::Frame::new().fill(Color32::from_rgb(52, 42, 26)).corner_radius(theme::RADIUS).inner_margin(6).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let size = format!("{}, {}", crate::names::count(w.files.len(), "файл", "файла", "файлов"), content::mb(w.bytes));
        let asking = ui.ctx().data(|d| d.get_temp::<bool>(ask)).unwrap_or(false) && !w.packed;
        let models = crate::names::count(w.things, "модель", "модели", "моделей");
        // a right-to-left layout on its own would take all the height left in the window
        let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y + 4.0);
        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if mark_btn(ui, "Показать", &format!("{at}:ws_show")).on_hover_text("Выбрать эти вещи на карте и навести на них камеру").clicked() {
                if let Some(a) = select_json(&w.ids) {
                    actions.push(a);
                }
                push(actions, json!({"cmd": "focus"}));
            }
            if w.packed {
                let b = mark_btn(ui, "Не вкладывать", &format!("{at}:ws_unpack")).on_hover_text(crate::cmds::fill("Модели останутся в аддонах; игрокам без них они будут ошибкой. Отменить — {key:edit.undo}"));
                if b.clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_workshop", "on": false}));
                }
            } else if asking {
                if mark_btn(ui, "Отмена", &format!("{at}:ws_no")).clicked() {
                    ui.ctx().data_mut(|d| d.remove::<bool>(ask));
                }
                if mark_btn(ui, "Да, вложить", &format!("{at}:ws_yes")).on_hover_text(crate::cmds::fill("Отменить — {key:edit.undo}")).clicked() {
                    push(actions, json!({"cmd": "assets", "op": "pack_workshop", "on": true}));
                    ui.ctx().data_mut(|d| d.remove::<bool>(ask));
                }
            } else if mark_btn(ui, "Вложить в карту", &format!("{at}:ws_pack")).on_hover_text(format!("Положить эти модели с материалами внутрь файла карты: {size}")).clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(ask, true));
            }
            let text = if w.packed {
                egui::RichText::new(format!("{models} вложатся, {}", content::mb(w.bytes))).color(theme::AXIS[1])
            } else if asking {
                egui::RichText::new(format!("Карта станет больше на {}", content::mb(w.bytes))).color(theme::TEXT)
            } else {
                egui::RichText::new(format!("{models} из аддонов")).color(theme::WARN)
            };
            let r = ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(text).truncate())).inner;
            let r = r.on_hover_ui(|ui| {
                ui.label(&line);
                if asking {
                    ui.label(format!("Внутрь карты лягут {size}; аддоны игрокам не понадобятся."));
                }
                const SHOWN: usize = 12;
                for a in w.addons.iter().take(SHOWN) {
                    ui.label(theme::dim(format!("«{}» — {}", a.title, crate::names::count(a.things, "модель", "модели", "моделей"))));
                }
                if w.addons.len() > SHOWN {
                    ui.label(theme::faint(format!("и ещё {}", crate::names::count(w.addons.len() - SHOWN, "пакет", "пакета", "пакетов"))));
                }
            });
            theme::mark(ui.ctx(), format!("{at}:ws_line"), r.rect);
        });
    });
}
fn push(actions: &mut Actions, v: serde_json::Value) {
    match serde_json::from_value::<Action>(v.clone()) {
        Ok(a) => actions.push(a),
        Err(e) => crate::wlog!("ресурсы: команда {v} не разобрана: {e}"),
    }
}

// ------------------------------------------------------------------------------------------ the card

/// Texts to paste into a picture generator: code, what it is for, the text.
const AI_PROMPTS: &[(&str, &str, &str)] = &[
    ("wall", "Стена", "Seamless tileable texture of an old plastered brick wall, flat front view, no perspective, even soft lighting, no shadows, no objects, photorealistic, square 1024x1024"),
    ("window", "Окно", "Front view of a single old wooden window with a white painted frame and dark glass, flat orthographic view, no perspective, the window fills the whole picture edge to edge, even lighting, photorealistic, 512x1024"),
    ("floor", "Пол", "Seamless tileable texture of worn wooden floor planks, top-down view, no perspective, even lighting, no shadows, photorealistic, square 1024x1024"),
];

/// The «Своя текстура из картинки» card for the first waiting picture.
pub fn windows(mut contexts: EguiContexts, mut actions: ResMut<Actions>, palette: Option<Res<crate::paint::Palette>>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    super::packs::window(&ctx, &mut actions);
    let Some(card) = content::shared().cards.front().cloned() else { return Ok(()) };
    let waiting = content::shared().cards.len();
    let mut tab = TAB.lock().unwrap();
    let mut edit = card.clone();
    let (mut create, mut cancel) = (false, false);
    let title = match (&card.copy_of, &card.editing) {
        (Some(_), None) => "Своя копия текстуры",
        (_, Some(_)) => "Изменить свою текстуру",
        _ => "Своя текстура из картинки",
    };
    egui::Window::new(title).id(egui::Id::new("res_card")).constrain_to(theme::work_rect()).collapsible(false).resizable(false).default_width(500.0).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(&ctx, |ui| {
        theme::mark(ui.ctx(), "card:window", ui.max_rect());
        ui.horizontal(|ui| {
            let key = format!("img:{}", card.image.display());
            let vtf = card.image.extension().is_some_and(|e| e.eq_ignore_ascii_case("vtf"));
            let t = if card.copy_of.is_some() { tab.toned(&ctx, &key, &card.image, vtf, edit.tone) } else { tab.pic(&ctx, &key, &card.image, vtf) };
            preview(ui, t, 128.0);
            ui.vertical(|ui| {
                ui.label(theme::dim(card.image.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
                ui.add_space(4.0);
                ui.label("Название");
                let r = ui.add(egui::TextEdit::singleline(&mut edit.title).desired_width(280.0).font(egui::TextStyle::Heading));
                theme::mark(ui.ctx(), "card:title", r.rect);
                ui.label(theme::faint("Так он будет подписан в списках"));
            });
        });
        if let Some((w, h)) = card.size {
            // an animation keeps its frames smaller: each is a whole texture in the map
            let side = if card.anim.on && card.anim.count() > 1 { crate::content::vtf::anim_side } else { crate::content::vtf::target_side };
            let (tw, th) = (side(w), side(h));
            let text = if (tw, th) == (w, h) {
                format!("Картинка {w}×{h} — подходит как есть.")
            } else {
                format!("Картинка {w}×{h} станет {tw}×{th}: игра берёт стороны 4, 8, 16 … 1024 точек.")
            };
            ui.label(theme::faint(text));
        }
        ui.add_space(8.0);
        // only the choices scroll: «Создать» stays in sight on a small window
        let body = (theme::work_rect().height() - 300.0).max(160.0);
        let scroll = egui::ScrollArea::vertical().id_salt("card_body").max_height(body).auto_shrink([false, true]).show(ui, |ui| {
            // a copy keeps every line of the game's material: only its colour is chosen here
            if card.copy_of.is_some() {
                tone_choice(ui, &mut edit.tone, card.note.as_deref());
                return;
            }
            ui.label("Для чего");
            ui.horizontal_wrapped(|ui| {
                for (u, code, label, tip) in [
                    (Use::Wall, "wall", "Стены и пол", "Для построек, полов, крыш: нажмите {mouse:left} по грани и выберите текстуру"),
                    (Use::Sticker, "sticker", "Наклейка или окно", "Картинка поверх стены, стену резать не нужно: окно, вывеска, пятно. Ставится инструментом «Наклейка»"),
                    (Use::Ground, "ground", "Земля", "Текстура для земли: красьте ею кистью «Краска»"),
                    (Use::Sky, "sky", "Небо", "Небо вокруг всей карты: снимок «360°» вдвое шире своей высоты или шесть картинок сторон, перетащенных разом"),
                ] {
                    let on = edit.usage == u;
                    // a made wall and ground swap in place; a sticker or a sky is another texture
                    let free = card.editing.is_none() || content::use_switchable(card.usage, u);
                    let b = ui.add_enabled(free, egui::Button::new(egui::RichText::new(label).size(15.0).color(if on { Color32::BLACK } else { theme::TEXT })).fill(if on { ACCENT } else { theme::SURFACE }).min_size(vec2(140.0, 36.0)));
                    theme::mark(ui.ctx(), format!("card:use:{code}"), b.rect);
                    let b = if free {
                        b.on_hover_text(crate::cmds::fill(tip))
                    } else {
                        b.on_disabled_hover_text(format!("Это будет уже другая текстура: перетащите эту же картинку в окно ещё раз и выберите «{label}»"))
                    };
                    if b.clicked() {
                        edit.usage = u;
                        if u == Use::Ground && edit.surface == "rock" {
                            edit.surface = "dirt".into();
                        }
                    }
                }
            });
            if edit.usage == Use::Wall {
                ui.add_space(6.0);
                ui.label("Как ляжет на грань");
                ui.horizontal(|ui| {
                    for (fit, code, label, tip) in
                        [(false, "tile", "Повторять плиткой", "Рисунок повторяется по грани, как кирпич или доски"), (true, "fit", "Одна картинка на всю грань", "Картинка растягивается ровно на грань, на которую её положили: окно, ворота, вывеска")]
                    {
                        let r = ui.radio(edit.fit == fit, label).on_hover_text(tip);
                        theme::mark(ui.ctx(), format!("card:fit:{code}"), r.rect);
                        if r.clicked() {
                            edit.fit = fit;
                        }
                    }
                });
            }
            if edit.usage == Use::Sky {
                sky_note(ui, &card);
            }
            if matches!(edit.usage, Use::Wall | Use::Sticker) {
                if card.alpha {
                    ui.add_space(6.0);
                    ui.label("Прозрачные места картинки");
                    ui.horizontal(|ui| {
                        for (c, code, label, tip) in [
                            (Clear::Cut, "cut", "Дырки", "Прозрачное станет сквозным, с чёткими краями: решётка, листва, забор"),
                            (Clear::Soft, "soft", "Полупрозрачно", "Видно насквозь настолько, насколько прозрачна картинка: стекло, дым"),
                            (Clear::None, "none", "Не нужны", "Картинка без дырок"),
                        ] {
                            let r = ui.radio(edit.clear == c, label).on_hover_text(tip);
                            theme::mark(ui.ctx(), format!("card:clear:{code}"), r.rect);
                            if r.clicked() {
                                edit.clear = c;
                            }
                        }
                    });
                }
                ui.add_space(4.0);
                // vrad makes faces of blocks into lights; an overlay lies on a face and casts nothing
                let tip = if edit.usage == Use::Wall {
                    "Картинка видна и без ламп и после сборки освещает всё вокруг своим цветом: светящаяся панель, вывеска, окно ночью"
                } else {
                    "Картинка видна и без ламп: светящееся окно, вывеска. Наклейка вокруг не светит — для этого поставьте рядом лампу"
                };
                let r = ui.checkbox(&mut edit.glow, "Светится в темноте").on_hover_text(tip);
                theme::mark(ui.ctx(), "card:glow", r.rect);
                motion_choice(ui, &mut edit.motion);
                if card.anim.offered() {
                    anim_choice(ui, &mut edit);
                }
            }
            if edit.usage == Use::Ground && edit.second.is_some() {
                ui.add_space(6.0);
                let r = ui.add(egui::Label::new(theme::faint("У земли, смешанной со второй картинкой, нет карт поверхности, объёма и блеска. Чтобы они были, нажмите «Не смешивать» ниже.")).wrap());
                theme::mark(ui.ctx(), "card:set:blend_note", r.rect);
            }
            if content::takes_set(edit.usage, &edit.second) {
                set_choice(ui, card.id, &mut edit.set, card.set_size_note, card.set_locked);
                ui.add_space(4.0);
                if card.set_locked {
                    let note = "Карты поверхности нельзя изменить: их исходных картинок нет на этом компьютере";
                    let mut off = false;
                    let r = ui.add_enabled(false, egui::Checkbox::new(&mut off, "Объёмная поверхность")).on_disabled_hover_text(note);
                    theme::mark(ui.ctx(), "card:relief", r.rect);
                    let mut shiny = edit.shiny;
                    let r = ui.add_enabled(false, egui::Checkbox::new(&mut shiny, "Блестит")).on_disabled_hover_text(note);
                    theme::mark(ui.ctx(), "card:shiny", r.rect);
                } else {
                    if set_locks_relief(edit.set.as_ref()) {
                        let note = if edit.set.as_ref().is_some_and(|s| s.normal.is_some()) {
                            "Используется карта неровностей из набора"
                        } else {
                            "Используется карта высоты из набора"
                        };
                        let mut off = false;
                        let r = ui.add_enabled(false, egui::Checkbox::new(&mut off, "Объёмная поверхность")).on_disabled_hover_text(note);
                        theme::mark(ui.ctx(), "card:relief", r.rect);
                        ui.label(theme::faint(note));
                    } else {
                        let r = ui.checkbox(&mut edit.relief, "Объёмная поверхность").on_hover_text("Светлые места картинки выступают, тёмные — швы, щели, трещины — уходят вглубь. Особенно видно сбоку и при свете фонарика");
                        theme::mark(ui.ctx(), "card:relief", r.rect);
                        if edit.relief {
                            ui.horizontal(|ui| {
                                ui.add_space(24.0);
                                ui.label(theme::faint("мелко"));
                                let s = ui.add(egui::Slider::new(&mut edit.depth, crate::content::vtf::RELIEF_RANGE).show_value(false));
                                theme::mark(ui.ctx(), "card:depth", s.rect);
                                ui.label(theme::faint("глубоко"));
                            });
                        }
                    }
                    if set_locks_shine(edit.set.as_ref()) {
                        let note = "Блеск берётся из карт поверхности";
                        let mut on = true;
                        let r = ui.add_enabled(false, egui::Checkbox::new(&mut on, "Блестит")).on_disabled_hover_text(note);
                        theme::mark(ui.ctx(), "card:shiny", r.rect);
                        ui.label(theme::faint(note));
                    } else {
                        let r = ui.checkbox(&mut edit.shiny, "Блестит").on_hover_text("Отражает то, что вокруг: плитка, мрамор, мокрый камень, металл. Отражение берётся из ближайшей точки отражений");
                        theme::mark(ui.ctx(), "card:shiny", r.rect);
                    }
                }
            }
            if matches!(edit.usage, Use::Wall | Use::Ground) {
                let r = ui.checkbox(&mut edit.grain, "Зернистость вблизи").on_hover_text("Вплотную картинка не расплывается в гладкое пятно: поверх неё видна мелкая зернистость, как у настоящего камня или земли");
                theme::mark(ui.ctx(), "card:grain", r.rect);
            }
            if edit.usage == Use::Ground {
                ui.add_space(4.0);
                ui.add(egui::Label::new(theme::faint("Этой текстурой можно красить землю кистью «Краска». Вторая картинка не обязательна: редактор сам смешает её с той, что уже на земле.")).wrap());
                ui.add_space(6.0);
                ui.label("Сразу смешать с… (не обязательно)");
                ui.horizontal(|ui| {
                    let t = match &edit.second {
                        Some(Second::Image(p)) => {
                            let vtf = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vtf"));
                            tab.pic(&ctx, &format!("img:{}", p.display()), p, vtf)
                        }
                        _ => None,
                    };
                    preview(ui, t, 72.0);
                    ui.vertical(|ui| {
                        match &edit.second {
                            Some(Second::Image(p)) => {
                                ui.label(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                            }
                            Some(Second::Texture(tx)) => {
                                ui.label(format!("с карты: {}", crate::paint::name_of(tx)));
                            }
                            None => {
                                ui.label(theme::faint("Можно перетащить сюда вторую картинку"));
                            }
                        }
                        if edit.second.is_some() {
                            let b = ui.small_button("Не смешивать");
                            theme::mark(ui.ctx(), "card:second_clear", b.rect);
                            if b.clicked() {
                                edit.second = None;
                            }
                        }
                        let swatches: Vec<(String, String)> = palette.as_deref().map(|p| p.paired().map(|s| (s.tex.clone(), s.name.clone())).collect()).unwrap_or_default();
                        if !swatches.is_empty() {
                            let cur = match &edit.second {
                                Some(Second::Texture(t)) => swatches.iter().find(|s| &s.0 == t).map(|s| s.1.clone()).unwrap_or_default(),
                                _ => "или текстура с карты…".into(),
                            };
                            let c = egui::ComboBox::from_id_salt("card_second").selected_text(cur).width(220.0).show_ui(ui, |ui| {
                                for (tx, name) in &swatches {
                                    if ui.selectable_label(matches!(&edit.second, Some(Second::Texture(t)) if t == tx), name).clicked() {
                                        edit.second = Some(Second::Texture(tx.clone()));
                                    }
                                }
                            });
                            theme::mark(ui.ctx(), "card:second_map", c.response.rect);
                            ui.label(theme::faint("Текстура с карты — тогда новую можно рисовать прямо по старой земле"));
                        }
                    });
                });
            }
            ui.add_space(8.0);
            if edit.usage != Use::Sky {
            ui.horizontal(|ui| {
                ui.label("Звук шагов");
                let cur = SURFACES.iter().find(|(k, _)| *k == edit.surface).map(|(_, r)| *r).unwrap_or("камень");
                let c = egui::ComboBox::from_id_salt("card_surface").selected_text(cur).width(140.0).show_ui(ui, |ui| {
                    for (k, r) in SURFACES {
                        if ui.selectable_label(edit.surface == *k, *r).clicked() {
                            edit.surface = k.to_string();
                        }
                    }
                });
                theme::mark(ui.ctx(), "card:surface", c.response.rect);
            });
            }
            ui.add_space(6.0);
            egui::CollapsingHeader::new("Картинка из генератора по описанию").id_salt("card_ai").show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        "Лучше всего подходит квадратная картинка, например 1024×1024, снятая прямо, без перспективы и теней от солнца. \
                     Если она будет повторяться плиткой, попросите бесшовную — края должны сходиться.",
                    )
                    .wrap(),
                );
                ui.label(theme::faint("Готовый текст для любого генератора картинок — скопируйте и допишите своё:"));
                for (code, label, text) in AI_PROMPTS {
                    ui.horizontal(|ui| {
                        let b = ui.small_button("Копировать");
                        theme::mark(ui.ctx(), format!("card:ai:{code}"), b.rect);
                        if b.clicked() {
                            ui.ctx().copy_text(text.to_string());
                        }
                        ui.label(*label);
                    });
                    ui.add(egui::Label::new(theme::faint(*text)).wrap());
                }
            });
        });
        // the part of the choices in sight: a choice outside it has a mark but no click lands on it
        theme::mark(ui.ctx(), "card:body", scroll.inner_rect);
        if let Some(e) = &card.error {
            ui.colored_label(theme::ERROR, e);
        }
        ui.add_space(10.0);
        let ask_id = egui::Id::new(("card_archive_ask", card.id));
        let own = card.editing.as_deref().map(|m| (m, content::mine_state(m))).filter(|(_, (authored, _))| *authored);
        let asking = own.is_some_and(|(_, (_, archived))| !archived) && ui.ctx().data(|d| d.get_temp::<bool>(ask_id).unwrap_or(false));
        if let (true, Some((m, _))) = (asking, own) {
            ui.label(egui::RichText::new(format!("Убрать «{}» из каталога?", edit.title.trim())).strong());
            ui.add(egui::Label::new(theme::dim("Она пропадёт из каталога текстур на всех картах. Там, где она уже лежит, ничего не изменится. Файлы не удаляются: вернуть можно в окне текстур через «Показать убранные».")).wrap());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Убрать из каталога").size(15.0)).min_size(vec2(140.0, 36.0)));
                theme::mark(ui.ctx(), "card:archive:yes", b.rect);
                if b.clicked() {
                    push(&mut actions, json!({"cmd": "assets", "op": "archive_mine", "material": m, "archived": true}));
                    cancel = true;
                }
                let b = ui.add(egui::Button::new(egui::RichText::new("Не убирать").size(15.0)).min_size(vec2(100.0, 36.0)));
                theme::mark(ui.ctx(), "card:archive:no", b.rect);
                if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    ui.ctx().data_mut(|d| d.remove::<bool>(ask_id));
                }
            });
            return;
        }
        let delete_id = egui::Id::new(("card_delete_ask", card.id));
        let together = crate::collab::client::shared();
        let deleting = !together && own.is_some() && ui.ctx().data(|d| d.get_temp::<bool>(delete_id).unwrap_or(false));
        if let (true, Some((m, _))) = (deleting, own) {
            ui.label(egui::RichText::new(format!("Удалить «{}» совсем?", edit.title.trim())).strong());
            ui.add(egui::Label::new(theme::dim(content::DELETE_MINE_WARNING)).wrap());
            if let Some(n) = content::things_with(m).filter(|n| *n > 0) {
                let w = ui.label(egui::RichText::new(format!("Она лежит на открытой карте — мест: {}. Они сразу станут шахматкой.", n)).color(theme::WARN));
                theme::mark(ui.ctx(), "card:delete:used", w.rect);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Удалить совсем").size(15.0).color(theme::ERROR)).min_size(vec2(140.0, 36.0)));
                theme::mark(ui.ctx(), "card:delete:yes", b.rect);
                if b.clicked() {
                    push(&mut actions, json!({"cmd": "assets", "op": "delete_mine", "material": m}));
                    ui.ctx().data_mut(|d| d.remove::<bool>(delete_id));
                }
                let b = ui.add(egui::Button::new(egui::RichText::new("Не удалять").size(15.0)).min_size(vec2(100.0, 36.0)));
                theme::mark(ui.ctx(), "card:delete:no", b.rect);
                if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    ui.ctx().data_mut(|d| d.remove::<bool>(delete_id));
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            let ready = !edit.title.trim().is_empty();
            let b = ui.add_enabled(ready, egui::Button::new(egui::RichText::new(if card.editing.is_some() { "Сохранить" } else { "Создать" }).size(16.0)).min_size(vec2(140.0, 36.0)));
            theme::mark(ui.ctx(), "card:create", b.rect);
            create = b.clicked();
            let b = ui.add(egui::Button::new(egui::RichText::new("Отмена").size(15.0)).min_size(vec2(100.0, 36.0)));
            theme::mark(ui.ctx(), "card:cancel", b.rect);
            cancel = b.clicked();
            if waiting > 1 {
                ui.label(theme::faint(format!("ещё ждут: {}", waiting - 1)));
            }
        });
        // Отдельной строкой: рядом с «Сохранить» и «Отмена» в узком окне не помещаются.
        ui.horizontal(|ui| {
            if let Some((m, (_, archived))) = own {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = ui
                        .add_enabled(!together, egui::Button::new(egui::RichText::new("Удалить совсем…").color(theme::ERROR)))
                        .on_hover_text("Файлы текстуры удалятся с компьютера. Там, где она лежит, станет фиолетово-чёрная шахматка")
                        .on_disabled_hover_text("Во время совместной работы текстуру не удалить: она уже у товарищей");
                    theme::mark(ui.ctx(), "card:delete", b.rect);
                    if b.clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(delete_id, true));
                    }
                    if archived {
                        let b = ui.add(egui::Button::new("Вернуть в каталог")).on_hover_text("Текстура убрана из каталога текстур: снова показать её там");
                        theme::mark(ui.ctx(), "card:restore", b.rect);
                        if b.clicked() {
                            push(&mut actions, json!({"cmd": "assets", "op": "archive_mine", "material": m, "archived": false}));
                        }
                    } else {
                        let b = ui.add(egui::Button::new("Убрать из каталога…")).on_hover_text("Текстура пропадёт из каталога текстур на всех картах. Там, где она уже лежит, останется как есть. Файлы не удаляются");
                        theme::mark(ui.ctx(), "card:archive", b.rect);
                        if b.clicked() {
                            ui.ctx().data_mut(|d| d.insert_temp(ask_id, true));
                        }
                    }
                });
            }
        });
    });
    drop(tab);
    {
        let mut s = content::shared();
        if let Some(c) = s.cards.iter_mut().find(|c| c.id == card.id) {
            let set_changed = c.set != edit.set;
            let looks = (c.relief, c.depth, c.shiny, c.grain, c.motion, c.tone, c.anim.fps) != (edit.relief, edit.depth, edit.shiny, edit.grain, edit.motion, edit.tone, edit.anim.fps) || set_changed;
            if looks || c.title != edit.title || c.usage != edit.usage || c.second != edit.second || c.surface != edit.surface || c.fit != edit.fit || c.clear != edit.clear || c.glow != edit.glow {
                c.title = edit.title;
                c.usage = edit.usage;
                c.second = edit.second;
                c.surface = edit.surface;
                c.fit = edit.fit;
                c.clear = edit.clear;
                c.glow = edit.glow;
                c.relief = edit.relief;
                c.depth = edit.depth;
                c.shiny = edit.shiny;
                c.grain = edit.grain;
                c.motion = edit.motion;
                c.tone = edit.tone;
                c.anim.fps = edit.anim.fps;
                if set_changed {
                    c.set = edit.set;
                    c.refresh_set_note();
                }
                c.error = None;
            }
        }
    }
    if edit.anim.on != card.anim.on {
        content::set_anim(card.id, edit.anim.on);
    }
    if create {
        push(&mut actions, json!({"cmd": "assets", "op": "create", "id": card.id}));
    }
    if cancel {
        push(&mut actions, json!({"cmd": "assets", "op": "cancel", "id": card.id}));
    }
    Ok(())
}

/// What the sky is made from, and in plain words when the picture will not make a good one.
fn sky_note(ui: &mut egui::Ui, card: &content::Card) {
    ui.add_space(6.0);
    if card.sides.len() == 6 {
        let names: Vec<String> = card.sides.iter().map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()).collect();
        ui.add(egui::Label::new(format!("Шесть сторон неба: {}", names.join(", "))).wrap());
    } else if card.size.is_some() && !content::is_panorama(card.size) {
        let (w, h) = card.size.unwrap_or_default();
        let r = ui.add(egui::Label::new(egui::RichText::new(format!("Картинка {w}×{h} — не снимок «360°»: для неба нужна вдвое шире своей высоты и не меньше 1024 точек. Эта растянется по кругу и будет мутной.")).color(theme::WARN)).wrap());
        theme::mark(ui.ctx(), "card:sky:warn", r.rect);
    } else {
        ui.label("Снимок «360°»: середина картинки будет на востоке карты, верх — над головой.");
    }
    ui.add(egui::Label::new(theme::faint("Небо окружит всю карту: в окне видно сразу, в игре — после сборки. Солнце и свет неба настраиваются в «Мир».")).wrap());
}

/// «Одна анимация»: whether the frames play, their pace and what they add to the map.
fn anim_choice(ui: &mut egui::Ui, edit: &mut content::Card) {
    ui.add_space(6.0);
    let mut all = edit.anim.clone();
    all.on = true;
    let n = all.count();
    let tip = if edit.anim.frames.is_empty() {
        "Кадры картинки сменяют друг друга по кругу, как в ней самой: огонь, мигающая вывеска, экран"
    } else {
        "Картинки, перетащенные вместе, станут кадрами одной текстуры — по порядку имён файлов. Все должны быть одного размера"
    };
    let r = ui.checkbox(&mut edit.anim.on, format!("Одна анимация: {}", crate::names::count(n, "кадр", "кадра", "кадров"))).on_hover_text(tip);
    theme::mark(ui.ctx(), "card:anim", r.rect);
    if let (Some(note), None) = (&edit.note, &edit.copy_of) {
        ui.add(egui::Label::new(egui::RichText::new(note).color(theme::WARN)).wrap());
    }
    if !edit.anim.on {
        return;
    }
    ui.horizontal(|ui| {
        ui.add_space(24.0);
        let s = ui.add(egui::Slider::new(&mut edit.anim.fps, content::ANIM_FPS_RANGE.0..=content::ANIM_FPS_RANGE.1).step_by(1.0).fixed_decimals(0));
        theme::mark(ui.ctx(), "card:anim:fps", s.rect);
        ui.label(theme::faint("кадров в секунду"));
    });
    if let Some((w, h)) = edit.size {
        // DXT: half a byte a point, a whole one with transparency or glow; the smaller copies add a third
        let per = if edit.alpha || edit.glow { 1.0 } else { 0.5 };
        let bytes = (crate::content::vtf::anim_side(w) * crate::content::vtf::anim_side(h)) as f64 * per * 4.0 / 3.0 * n as f64;
        ui.label(theme::faint(format!("Каждый кадр — целая текстура: добавит к карте около {}", content::mb(bytes as u64))));
    }
}

/// The colour of a copy of a game texture; the sample at the top of the card shows it at once.
fn tone_choice(ui: &mut egui::Ui, tone: &mut Tone, note: Option<&str>) {
    ui.label("Цвет");
    for (code, left, right, v, range) in [
        ("hue", "оттенок", "", &mut tone.hue, -180.0..=180.0),
        ("saturation", "серее", "ярче", &mut tone.saturation, 0.0..=2.0),
        ("light", "темнее", "светлее", &mut tone.light, 0.3..=2.0),
    ] {
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.add_sized(vec2(70.0, 18.0), egui::Label::new(theme::faint(left)));
            let s = ui.add(egui::Slider::new(v, range).show_value(false));
            theme::mark(ui.ctx(), format!("card:tone:{code}"), s.rect);
            if !right.is_empty() {
                ui.label(theme::faint(right));
            }
        });
    }
    let b = ui.button("Как было");
    theme::mark(ui.ctx(), "card:tone:reset", b.rect);
    if b.clicked() {
        *tone = Tone::default();
    }
    ui.add_space(4.0);
    ui.add(egui::Label::new(theme::faint("Рельеф, блеск и звук шагов останутся как у текстуры игры. Копия ляжет в «Мои текстуры» и упакуется в карту.")).wrap());
    if let Some(n) = note {
        ui.add(egui::Label::new(egui::RichText::new(n).color(theme::WARN)).wrap());
    }
}

/// «Движется» of the card. The directions are as the picture is seen on a wall laid the usual way; the numbers
/// are those of the game's proxies (Motion).
fn motion_choice(ui: &mut egui::Ui, m: &mut Motion) {
    ui.add_space(6.0);
    ui.label("Движется");
    ui.horizontal_wrapped(|ui| {
        for (code, label, tip, to) in [
            ("still", "Стоит", "Картинка не движется", Motion::Still),
            ("flow", "Течёт", "Картинка всё время сдвигается в одну сторону: вода в канале, лава, лента конвейера, бегущая строка", Motion::Flow { angle: 180.0, speed: 0.2 }),
            ("spin", "Крутится", "Картинка поворачивается вокруг своей середины: вентилятор, водоворот, мельница", Motion::Spin { speed: -60.0 }),
        ] {
            let on = std::mem::discriminant(m) == std::mem::discriminant(&to);
            let r = ui.radio(on, label).on_hover_text(tip);
            theme::mark(ui.ctx(), format!("card:motion:{code}"), r.rect);
            if r.clicked() && !on {
                *m = to;
            }
        }
    });
    let speed_row = |ui: &mut egui::Ui, v: &mut f32, range: std::ops::RangeInclusive<f32>| {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.label(theme::faint("медленно"));
            let s = ui.add(egui::Slider::new(v, range).logarithmic(true).show_value(false));
            theme::mark(ui.ctx(), "card:motion:speed", s.rect);
            ui.label(theme::faint("быстро"));
        });
    };
    match m {
        Motion::Still => {}
        Motion::Flow { angle, speed } => {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(24.0);
                // a scroll moves the texture matrix: the picture is seen going the other way
                for (a, code, label) in [(180.0, "right", "вправо"), (0.0, "left", "влево"), (90.0, "up", "вверх"), (270.0, "down", "вниз")] {
                    let r = ui.radio((*angle - a).abs() < 0.5, label).on_hover_text("Куда сдвигается рисунок — как на картинке вверху карточки. На грани, где картинка лежит зеркально, и движение зеркальное, как в игре");
                    theme::mark(ui.ctx(), format!("card:motion:{code}"), r.rect);
                    if r.clicked() {
                        *angle = a;
                    }
                }
            });
            speed_row(ui, speed, 0.02..=1.0);
        }
        Motion::Spin { speed } => {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(24.0);
                // turning the texture matrix one way turns the picture the other
                for (cw, code, label) in [(true, "cw", "по часовой"), (false, "ccw", "против часовой")] {
                    let r = ui.radio((*speed < 0.0) == cw, label);
                    theme::mark(ui.ctx(), format!("card:motion:{code}"), r.rect);
                    if r.clicked() {
                        *speed = if cw { -speed.abs() } else { speed.abs() };
                    }
                }
            });
            let mut v = speed.abs();
            speed_row(ui, &mut v, 10.0..=360.0);
            *speed = v.copysign(*speed);
        }
    }
}

fn file_label(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

fn set_locks_relief(set: Option<&crate::content::import::TexMaps>) -> bool {
    set.is_some_and(|s| s.normal.is_some() || s.height.is_some())
}

fn set_locks_shine(set: Option<&crate::content::import::TexMaps>) -> bool {
    set.is_some_and(|s| s.roughness.is_some() || s.metal.is_some() || s.arm.is_some())
}

/// «Карты поверхности» of a wall texture card: normal, roughness, AO, height and metalness rows (with a packed
/// ARM map shown as the source of its three rows), normal green direction, and a size note when maps need resizing.
fn set_choice(ui: &mut egui::Ui, card_id: u64, set: &mut Option<crate::content::import::TexMaps>, size_note: bool, locked: bool) {
    let has_any = locked || set.as_ref().is_some_and(|s| !s.is_empty());
    ui.add_space(6.0);
    let head = egui::CollapsingHeader::new("Карты поверхности")
        .id_salt(("card_set", card_id))
        .default_open(has_any)
        .show(ui, |ui| {
            if locked {
                let r = ui.add(
                    egui::Label::new(theme::faint("Карты поверхности нельзя изменить: их исходных картинок нет на этом компьютере"))
                        .wrap(),
                );
                theme::mark(ui.ctx(), "card:set:locked", r.rect);
                return;
            }
            let arm_path = set.as_ref().and_then(|s| s.arm.clone());
            let mut maps = set.clone().unwrap_or_default();
            let mut changed = false;

            egui::Grid::new(("card_set_grid", card_id)).num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
                let rows: [(&str, &str, Option<PathBuf>, bool); 5] = [
                    ("normal", "Неровности", maps.normal.clone(), false),
                    ("roughness", "Шероховатость", maps.roughness.clone(), true),
                    ("ao", "Затенение в щелях", maps.ao.clone(), true),
                    ("height", "Высота", maps.height.clone(), false),
                    ("metal", "Металл", maps.metal.clone(), true),
                ];
                for (code, label, direct, uses_arm) in rows {
                    let from_arm = direct.is_none() && uses_arm && arm_path.is_some();
                    let shown = direct.as_ref().or_else(|| if from_arm { arm_path.as_ref() } else { None });
                    let l = ui.label(label);
                    let name_resp = match shown {
                        Some(p) => {
                            let text = if from_arm { format!("{} (общая)", file_label(p)) } else { file_label(p) };
                            let tip = if from_arm {
                                format!("{}\nОбщая карта (затенение, шероховатость, металл)", p.display())
                            } else {
                                p.display().to_string()
                            };
                            ui.add_sized(vec2(150.0, 20.0), egui::Label::new(theme::dim(text)).truncate()).on_hover_text(tip)
                        }
                        None => ui.add_sized(vec2(150.0, 20.0), egui::Label::new(theme::faint("нет"))),
                    };
                    let pick = ui.small_button("Выбрать…");
                    theme::mark(ui.ctx(), format!("card:set:{code}:pick"), pick.rect);
                    if pick.clicked() {
                        content::pick_set_map(card_id, code);
                    }
                    let clear = ui.add_enabled_ui(shown.is_some(), |ui| ui.small_button("Убрать")).inner;
                    theme::mark(ui.ctx(), format!("card:set:{code}:clear"), clear.rect);
                    if clear.clicked() {
                        match code {
                            "normal" => {
                                maps.normal = None;
                                maps.normal_gl = false;
                            }
                            "roughness" => {
                                if maps.roughness.is_some() {
                                    maps.roughness = None;
                                } else {
                                    maps.arm = None;
                                }
                            }
                            "ao" => {
                                if maps.ao.is_some() {
                                    maps.ao = None;
                                } else {
                                    maps.arm = None;
                                }
                            }
                            "height" => maps.height = None,
                            "metal" => {
                                if maps.metal.is_some() {
                                    maps.metal = None;
                                } else {
                                    maps.arm = None;
                                }
                            }
                            _ => {}
                        }
                        changed = true;
                    }
                    let row_rect = Rect::from_min_max(
                        egui::pos2(l.rect.min.x.min(name_resp.rect.min.x).min(pick.rect.min.x).min(clear.rect.min.x), l.rect.min.y.min(name_resp.rect.min.y).min(pick.rect.min.y).min(clear.rect.min.y)),
                        egui::pos2(l.rect.max.x.max(name_resp.rect.max.x).max(pick.rect.max.x).max(clear.rect.max.x), l.rect.max.y.max(name_resp.rect.max.y).max(pick.rect.max.y).max(clear.rect.max.y)),
                    );
                    theme::mark(ui.ctx(), format!("card:set:{code}"), row_rect);
                    ui.end_row();
                }
            });

            if maps.normal.is_some() {
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    let r_gl = ui
                        .radio(maps.normal_gl, "Свет сверху (OpenGL)")
                        .on_hover_text("Как у карт с пометкой GL / OpenGL: редактор сам перевернёт зелёный канал для игры");
                    theme::mark(ui.ctx(), "card:set:gl", r_gl.rect);
                    if r_gl.clicked() && !maps.normal_gl {
                        maps.normal_gl = true;
                        changed = true;
                    }
                    let r_dx = ui
                        .radio(!maps.normal_gl, "Свет снизу (DirectX)")
                        .on_hover_text("Как у карт с пометкой DX / DirectX: родной формат игры, без переворота");
                    theme::mark(ui.ctx(), "card:set:dx", r_dx.rect);
                    if r_dx.clicked() && maps.normal_gl {
                        maps.normal_gl = false;
                        changed = true;
                    }
                });
            }

            if size_note {
                ui.add_space(2.0);
                let r = ui.add(
                    egui::Label::new(
                        egui::RichText::new("Размеры карт разные или некратные — редактор сам приведёт их к одному размеру").color(theme::WARN),
                    )
                    .wrap(),
                );
                theme::mark(ui.ctx(), "card:set:size_note", r.rect);
            }

            if changed {
                *set = (!maps.is_empty()).then_some(maps);
            }
        });
    theme::mark(ui.ctx(), "card:set", head.header_response.rect);
}

fn preview(ui: &mut egui::Ui, t: Option<TextureId>, side: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    ui.painter().rect_filled(r, 4.0, theme::SURFACE);
    if let Some(t) = t {
        ui.painter().image(t, r.shrink(2.0), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::import::TexMaps;

    #[test]
    fn shine_and_relief_locks_match_surface_maps() {
        let empty = TexMaps::default();
        assert!(!set_locks_relief(None));
        assert!(!set_locks_relief(Some(&empty)));
        assert!(!set_locks_shine(None));
        assert!(!set_locks_shine(Some(&empty)));

        let normal_only = TexMaps { normal: Some(PathBuf::from("n.png")), ..Default::default() };
        assert!(set_locks_relief(Some(&normal_only)));
        assert!(!set_locks_shine(Some(&normal_only)));

        let height_only = TexMaps { height: Some(PathBuf::from("h.png")), ..Default::default() };
        assert!(set_locks_relief(Some(&height_only)));
        assert!(!set_locks_shine(Some(&height_only)));

        let rough = TexMaps { roughness: Some(PathBuf::from("r.png")), ..Default::default() };
        assert!(!set_locks_relief(Some(&rough)));
        assert!(set_locks_shine(Some(&rough)));

        let metal = TexMaps { metal: Some(PathBuf::from("m.png")), ..Default::default() };
        assert!(set_locks_shine(Some(&metal)));

        let arm = TexMaps { arm: Some(PathBuf::from("a.png")), ..Default::default() };
        assert!(set_locks_shine(Some(&arm)));
    }
}
