//! «Настройки → Клавиши»: every command of `cmds::DEFS` by group with a search. A click on a row waits for
//! the new key (the key handler hands the press over, see `hotkeys`); a key another command holds asks
//! first. What the user sets goes to `Settings::keys` and from there into `cmds::Binds`, the table every
//! key cap, tooltip, menu, «Клавиши сейчас» and lesson reads.

use bevy::input::keyboard::KeyCode;
use bevy_egui::egui::{self, Rect, RichText, Sense, vec2};
use serde_json::json;

use super::prop;
use super::theme::{self, ACCENT};
use crate::cmds::{self, Binds, Cmd, Key};
use crate::settings::Settings;

/// Groups of the list: title and the id prefixes of the commands in it. Every command is in exactly one.
pub const GROUPS: &[(&str, &[&str])] = &[
    ("Инструменты", &["tool.", "build.", "face."]),
    ("Группы инструментов", &["group."]),
    ("Выбранное", &["sel."]),
    ("Блоки", &["brush."]),
    ("Правка", &["edit."]),
    ("Поиск по карте", &["where."]),
    ("Земля и вода", &["terrain.", "water.", "ground."]),
    ("Вид и окна", &["view."]),
    ("Оптимизация", &["opt."]),
    ("Файл", &["file.", "app."]),
];

pub fn in_group(d: &cmds::Def, g: &(&str, &[&str])) -> bool {
    g.1.iter().any(|p| d.id.starts_with(p))
}

/// What «Вернуть как было» or a new key would take from other commands, waiting for «Заменить».
pub struct Ask {
    pub cmd: Cmd,
    /// The new key; None — the command goes back to its preset keys.
    pub key: Option<Key>,
    pub others: Vec<(Key, Cmd)>,
}

#[derive(Default)]
pub struct BindUi {
    /// The command waiting for its new key.
    pub wait: Option<Cmd>,
    /// The key pressed while waiting, handed over by the key handler.
    pub got: Option<Key>,
    pub ask: Option<Ask>,
    /// Why the last key was refused, under the row of the command.
    pub note: Option<(Cmd, String)>,
    /// «Вернуть все как было?» is asked.
    pub ask_all: bool,
    pub find: String,
}

impl BindUi {
    /// Nothing waits and nothing is asked: the window closed or its page changed.
    pub fn stop(&mut self) {
        self.wait = None;
        self.got = None;
        self.ask = None;
        self.ask_all = false;
    }
}

const KEY_W: f32 = 150.0;
const RESET_W: f32 = 74.0;

/// The key handled while a row waits, from the key handler.
pub fn apply(b: &mut BindUi, s: &mut Settings) {
    let Some(key) = b.got.take() else { return };
    let Some(c) = b.wait.take() else { return };
    let plain = !key.ctrl && !key.alt && !key.shift;
    if plain && key.code == KeyCode::Escape {
        return;
    }
    if plain && matches!(key.code, KeyCode::Backspace | KeyCode::Delete) {
        cmds::clear(&mut s.keys, c);
        return;
    }
    if let Some(why) = cmds::reserved(&key) {
        b.note = Some((c, format!("Эту клавишу нельзя занять: {why}.")));
        return;
    }
    let binds = cmds::binds_for(s);
    match binds.bound(&key) {
        Some(o) if o != c => b.ask = Some(Ask { cmd: c, key: Some(key), others: vec![(key, o)] }),
        _ => cmds::assign(&mut s.keys, binds.hammer, c, key),
    }
}

fn keys_line(b: &Binds, c: Cmd) -> String {
    b.keys(c).iter().map(cmds::key_name).collect::<Vec<_>>().join(crate::lang::or())
}

fn preset_line(hammer: bool, c: Cmd) -> String {
    let k = cmds::preset_keys(c, hammer).iter().map(cmds::key_name).collect::<Vec<_>>().join(crate::lang::or());
    if k.is_empty() { "без клавиши".into() } else { k }
}

/// The key cell: the keys wrapped inside it, so a long pair never leaves its box.
fn key_cell(ui: &mut egui::Ui, text: &str, waiting: bool, changed: bool) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let ink = if waiting { ACCENT } else if text.is_empty() { theme::TEXT_FAINT } else { theme::TEXT };
    let shown = if waiting { "Нажмите клавишу…" } else if text.is_empty() { "—" } else { text };
    let g = ui.painter().layout(shown.to_string(), font, ink, KEY_W - 14.0);
    let (r, resp) = ui.allocate_exact_size(vec2(KEY_W, (g.size().y + 8.0).max(24.0)), Sense::click());
    let (fill, edge) = if waiting {
        (theme::ACCENT_BG, ACCENT)
    } else if resp.hovered() {
        (theme::SURFACE_HI, theme::LINE)
    } else {
        (theme::SURFACE, if changed { ACCENT.gamma_multiply(0.5) } else { theme::LINE })
    };
    ui.painter().rect(r, 4, fill, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    ui.painter().galley(egui::pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, ink);
    resp
}

/// Under a row: the question about a taken key with «Заменить» and «Отмена».
fn ask_line(ui: &mut egui::Ui, a: &Ask) -> Option<bool> {
    let mut out = None;
    ui.horizontal_top(|ui| {
        ui.add_space(8.0);
        ui.vertical(|ui| {
            for (k, o) in &a.others {
                let text = if a.key.is_some() {
                    format!("Эта клавиша уже занята: «{}». Заменить?", cmds::def(*o).label)
                } else {
                    format!("Клавиша {} уже занята: «{}». Заменить?", cmds::key_name(k), cmds::def(*o).label)
                };
                let r = ui.add(egui::Label::new(RichText::new(text).color(theme::WARN).size(13.0)).wrap());
                theme::mark(ui.ctx(), "keybind:ask", r.rect);
            }
            let what = a.key.map(|k| format!("«{}» получит {}, у «{}» её не будет", cmds::def(a.cmd).label, cmds::key_name(&k), a.others.first().map_or("", |(_, o)| cmds::def(*o).label)));
            prop::buttons(ui, |ui| {
                let b = ui.button("Заменить");
                let b = match &what {
                    Some(t) => b.on_hover_text(t),
                    None => b,
                };
                theme::mark(ui.ctx(), "keybind:replace", b.rect);
                if b.clicked() {
                    out = Some(true);
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "keybind:cancel", b.rect);
                if b.clicked() {
                    out = Some(false);
                }
            });
        });
    });
    out
}

fn row(ui: &mut egui::Ui, d: &cmds::Def, binds: &Binds, s: &mut Settings, b: &mut BindUi) {
    let waiting = b.wait == Some(d.cmd);
    let changed = binds.changed(d.cmd);
    let top = ui.cursor().min;
    let w = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let label_w = (w - KEY_W - RESET_W - 2.0 * gap).max(80.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(label_w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(label_w);
            let r = ui.add(egui::Label::new(RichText::new(d.label).size(13.0)).wrap());
            theme::mark(ui.ctx(), format!("settings_keys:key:{}", d.label), r.rect);
        });
        let r = key_cell(ui, &keys_line(binds, d.cmd), waiting, changed).on_hover_text(if waiting {
            "Нажмите новую клавишу, можно с Ctrl, Shift или Alt. Esc — отмена, Backspace или Delete — убрать клавишу"
        } else {
            "Нажмите сюда, потом новую клавишу"
        });
        theme::mark(ui.ctx(), format!("keybind:key:{}", d.id), r.rect);
        if r.clicked() {
            b.stop();
            b.note = None;
            b.wait = Some(d.cmd);
        }
        if changed {
            let r = ui.add_sized([RESET_W, 24.0], egui::Button::new(RichText::new("Как было").size(12.5))).on_hover_text(format!("Вернуть как было: {}", preset_line(binds.hammer, d.cmd)));
            theme::mark(ui.ctx(), format!("keybind:reset:{}", d.id), r.rect);
            if r.clicked() {
                b.stop();
                b.note = None;
                let takes = cmds::reset_takes(binds, d.cmd);
                if takes.is_empty() {
                    cmds::reset(&mut s.keys, binds.hammer, d.cmd);
                } else {
                    b.ask = Some(Ask { cmd: d.cmd, key: None, others: takes });
                }
            }
        }
    });
    if waiting {
        let r = prop::note(ui, "Нажмите новую клавишу. Esc — отмена, Backspace или Delete — убрать клавишу.");
        theme::mark(ui.ctx(), "keybind:wait", r.rect);
    }
    let answer = b.ask.as_ref().filter(|a| a.cmd == d.cmd).and_then(|a| ask_line(ui, a).map(|yes| (yes, a.cmd, a.key)));
    if let Some((yes, c, key)) = answer {
        if yes {
            match key {
                Some(k) => cmds::assign(&mut s.keys, binds.hammer, c, k),
                None => cmds::reset(&mut s.keys, binds.hammer, c),
            }
        }
        b.ask = None;
    }
    if let Some((_, t)) = b.note.as_ref().filter(|(c, _)| *c == d.cmd) {
        let r = ui.add(egui::Label::new(RichText::new(t).color(theme::WARN).size(12.5)).wrap());
        theme::mark(ui.ctx(), "keybind:note", r.rect);
    }
    theme::mark(ui.ctx(), format!("keybind:row:{}", d.id), Rect::from_min_max(top, egui::pos2(top.x + w, ui.cursor().min.y)));
}

/// The value of «Свои клавиши»: how many actions have keys of their own, and all of them back as they were.
pub fn own_row(ui: &mut egui::Ui, s: &mut Settings, b: &mut BindUi) {
    let binds = cmds::binds_for(s);
    let own = cmds::DEFS.iter().filter(|d| binds.changed(d.cmd)).count();
    prop::buttons(ui, |ui| {
        let text = if own == 0 { "нет, всё как в наборе".to_string() } else { format!("изменено: {}", crate::names::count(own, "действие", "действия", "действий")) };
        let r = ui.label(theme::dim(text));
        theme::mark(ui.ctx(), "keybind:own", r.rect);
        if own == 0 {
            return;
        }
        if !b.ask_all {
            let r = ui.button("Вернуть все как было").on_hover_text("Все клавиши — как в выбранном наборе");
            theme::mark(ui.ctx(), "keybind:reset_all", r.rect);
            if r.clicked() {
                b.stop();
                b.ask_all = true;
            }
        } else {
            ui.label(RichText::new("Вернуть все?").color(theme::WARN));
            let r = ui.button("Вернуть");
            theme::mark(ui.ctx(), "keybind:reset_all_yes", r.rect);
            if r.clicked() {
                s.keys = Default::default();
                b.ask_all = false;
                b.note = None;
            }
            if ui.button("Отмена").clicked() {
                b.ask_all = false;
            }
        }
    });
}

fn fits(text: &str, words: &[String]) -> bool {
    words.is_empty() || super::extra::words_match(text, words)
}

/// The page under «Набор клавиш».
pub fn page(ui: &mut egui::Ui, s: &mut Settings, b: &mut BindUi) {
    let r = prop::note(ui, "Нажмите на клавишу справа от действия, потом новую — можно с Ctrl, Shift или Alt. Esc — отмена, Backspace — убрать клавишу.");
    theme::mark(ui.ctx(), "settings:keys_note", r.rect);
    ui.add_space(6.0);
    let r = ui.add(egui::TextEdit::singleline(&mut b.find).hint_text("Найти действие или клавишу").desired_width(ui.available_width()));
    theme::mark(ui.ctx(), "settings:keys_find", r.rect);
    let binds = cmds::binds_for(s);
    ui.add_space(6.0);
    let words: Vec<String> = b.find.split_whitespace().map(str::to_lowercase).collect();
    let mut any = false;
    for g in GROUPS {
        let list: Vec<&cmds::Def> = cmds::DEFS.iter().filter(|d| in_group(d, g) && fits(&format!("{} {} {} {}", d.label, d.words, keys_line(&binds, d.cmd), g.0), &words)).collect();
        if list.is_empty() {
            continue;
        }
        any = true;
        ui.add_space(4.0);
        ui.label(RichText::new(g.0).strong().color(ACCENT));
        for d in list {
            row(ui, d, &binds, s, b);
        }
    }
    let fixed: Vec<(&str, Vec<(&str, &str)>)> = std::iter::once(("Мышь и особые", super::extra::MOUSE))
        .chain(super::keypanel::FIXED.iter().copied())
        .map(|(t, rows)| (t, rows.iter().copied().filter(|(k, w)| fits(&crate::mouse::words(&format!("{k} {w} {t}")), &words)).collect::<Vec<_>>()))
        .filter(|(_, rows)| !rows.is_empty())
        .collect();
    if !fixed.is_empty() {
        any = true;
        ui.add_space(8.0);
        let h = egui::CollapsingHeader::new(RichText::new("Внутри инструментов — эти клавиши не меняются").strong()).id_salt("keybind_fixed").open((!words.is_empty()).then_some(true)).show(ui, |ui| {
            prop::note(ui, "Их читают сами инструменты, пока ими работают; Alt с цифрой всегда переключает режимы работы.");
            for (t, rows) in &fixed {
                ui.add_space(4.0);
                ui.label(RichText::new(*t).color(theme::TEXT_DIM));
                for (k, w) in rows {
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(vec2(KEY_W, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(KEY_W);
                            ui.add(egui::Label::new(RichText::new(crate::cmds::fill(k)).strong().size(12.5)).wrap());
                        });
                        ui.add(egui::Label::new(RichText::new(crate::cmds::fill(w)).size(12.5)).wrap());
                    });
                }
            }
        });
        theme::mark(ui.ctx(), "keybind:fixed", h.header_response.rect);
    }
    if !any {
        prop::note(ui, "Такого действия или клавиши нет.");
    }
}

pub fn json(b: &BindUi, s: &Settings) -> serde_json::Value {
    let binds = cmds::binds_for(s);
    json!({
        "wait": b.wait.map(|c| cmds::def(c).id),
        "ask": b.ask.as_ref().map(|a| json!({"cmd": cmds::def(a.cmd).id, "key": a.key.map(|k| cmds::key_name(&k)), "others": a.others.iter().map(|(k, o)| [cmds::key_name(k), cmds::def(*o).id.to_string()]).collect::<Vec<_>>()})),
        "note": b.note.as_ref().map(|(_, t)| t.clone()),
        "changed": cmds::DEFS.iter().filter(|d| binds.changed(d.cmd)).map(|d| d.id).collect::<Vec<_>>(),
        "keys": cmds::DEFS.iter().map(|d| (d.id.to_string(), serde_json::Value::from(keys_line(&binds, d.cmd)))).collect::<serde_json::Map<_, _>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_one_group() {
        for d in cmds::DEFS {
            let n = GROUPS.iter().filter(|g| in_group(d, g)).count();
            assert_eq!(n, 1, "{}", d.id);
        }
    }

    #[test]
    fn a_pressed_key_asks_before_it_takes() {
        let mut s = Settings::default();
        let mut b = BindUi { wait: Some(Cmd::Save), got: Some(Key { code: KeyCode::KeyQ, ctrl: false, shift: false, alt: false }), ..Default::default() };
        apply(&mut b, &mut s);
        let a = b.ask.as_ref().expect("Q belongs to «Выбор»");
        assert_eq!(a.others, vec![(Key { code: KeyCode::KeyQ, ctrl: false, shift: false, alt: false }, Cmd::ToolSelect)]);
        assert!(s.keys.0.is_empty(), "nothing changes before «Заменить»");
        // a free key goes at once
        let mut b = BindUi { wait: Some(Cmd::Save), got: Some(Key { code: KeyCode::F7, ctrl: false, shift: false, alt: false }), ..Default::default() };
        apply(&mut b, &mut s);
        assert!(b.ask.is_none() && b.wait.is_none());
        assert_eq!(keys_line(&cmds::binds_for(&s), Cmd::Save), "F7");
        // Esc leaves it, Backspace takes the key away, a reserved key says why
        let mut b = BindUi { wait: Some(Cmd::Save), got: Some(Key { code: KeyCode::Escape, ctrl: false, shift: false, alt: false }), ..Default::default() };
        apply(&mut b, &mut s);
        assert_eq!(keys_line(&cmds::binds_for(&s), Cmd::Save), "F7");
        let mut b = BindUi { wait: Some(Cmd::Save), got: Some(Key { code: KeyCode::Digit2, ctrl: false, shift: false, alt: true }), ..Default::default() };
        apply(&mut b, &mut s);
        assert!(b.note.is_some());
        let mut b = BindUi { wait: Some(Cmd::Save), got: Some(Key { code: KeyCode::Backspace, ctrl: false, shift: false, alt: false }), ..Default::default() };
        apply(&mut b, &mut s);
        assert_eq!(keys_line(&cmds::binds_for(&s), Cmd::Save), "");
    }
}
