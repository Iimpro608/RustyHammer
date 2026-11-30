//! «Набор-конструктор»: a strip along the bottom of the view with up to nine pieces of one set. A click or keys 1–9
//! take a piece into the place tool, where it snaps against what stands; the strip also counts static props.

use std::collections::HashMap;
use std::sync::Mutex;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiTextureHandle, egui};

use super::{Tool, UiState, theme};
use crate::catalog::{Catalog, ThumbState};

/// Pieces a strip holds: keys 1–9.
const SLOTS: usize = 9;
/// GMod drops static props past this.
const STATIC_LIMIT: usize = 16_384;
/// The project's own models instead of a named set.
const OWN: &str = "";

struct Bar {
    open: bool,
    set: String,
}

static BAR: Mutex<Bar> = Mutex::new(Bar { open: false, set: String::new() });

/// The strip for this set (None: the project's own models).
pub fn open(set: Option<String>) {
    let mut b = BAR.lock().unwrap();
    b.open = true;
    b.set = set.unwrap_or_default();
}

/// Keys 1–9 belong to the strip while it is open.
pub fn takes_digits() -> bool {
    BAR.lock().unwrap().open
}

/// Pieces snap against each other only while the strip is open; otherwise a model whose size happens to be a
/// multiple of 64 (a tree, a rock) would be pulled onto the kit grid like a wall piece.
pub fn building() -> bool {
    BAR.lock().unwrap().open
}

const DIGITS: [KeyCode; SLOTS] = [
    KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5,
    KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9,
];

fn pieces(set: &str, cat: &Catalog) -> Vec<String> {
    let list: Vec<String> = if set == OWN {
        crate::content::shared().entries.iter().filter(|e| e.kind == crate::content::Kind::Model).map(|e| e.rel.clone()).collect()
    } else {
        cat.kits.get(set).cloned().unwrap_or_default()
    };
    list.into_iter().take(SLOTS).collect()
}

fn short(m: &str) -> String {
    let s = m.rsplit('/').next().unwrap_or(m).trim_end_matches(".mdl");
    if s.chars().count() > 11 { s.chars().take(10).collect::<String>() + "…" } else { s.to_string() }
}

#[derive(Default)]
pub(crate) struct Counted {
    revision: Option<u64>,
    statics: usize,
    /// Models that go in as prop_physics (prop_data without allowstatic), by path.
    physics: HashMap<String, bool>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn strip(
    mut contexts: EguiContexts,
    mut ui_st: ResMut<UiState>,
    mut cat: Option<ResMut<Catalog>>,
    ed: Option<Res<crate::editor::Editor>>,
    keys: Res<ButtonInput<KeyCode>>,
    lib: Option<Res<crate::assets::Lib>>,
    mut counted: Local<Counted>,
) -> Result {
    let (open, set) = {
        let b = BAR.lock().unwrap();
        (b.open, b.set.clone())
    };
    let Some(cat) = cat.as_deref_mut() else { return Ok(()) };
    if !open || ed.is_none() {
        return Ok(());
    }
    let list = pieces(&set, cat);
    for m in &list {
        cat.thumb(m);
    }
    let mut tex: HashMap<String, egui::TextureId> = HashMap::new();
    for m in &list {
        if let Some(ThumbState::Ready(h)) = cat.thumbs.get(m) {
            tex.insert(m.clone(), contexts.add_image(EguiTextureHandle::Weak(h.id())));
        }
    }
    if let Some(ed) = ed.as_deref() {
        if counted.revision != Some(ed.revision) {
            counted.revision = Some(ed.revision);
            counted.statics = ed.doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case("prop_static")).count();
        }
    }
    if let Some(lib) = lib.as_deref() {
        for m in &list {
            if !counted.physics.contains_key(m) {
                let p = lib.vfs.read(m).is_some_and(|b| crate::model::physics_only(&b));
                counted.physics.insert(m.clone(), p);
            }
        }
    }
    let physics = counted.physics.clone();
    let ctx = contexts.ctx_mut()?.clone();
    let mut pick: Option<String> = None;
    if !ctx.egui_wants_keyboard_input() {
        for (i, k) in DIGITS.iter().enumerate() {
            if keys.just_pressed(*k) {
                pick = list.get(i).cloned();
            }
        }
    }
    let Some(view) = ui_st.view_area() else { return Ok(()) };
    let current = match &ui_st.tool {
        Tool::Place(m) => Some(m.clone()),
        _ => None,
    };
    let kits: Vec<String> = cat.kits.keys().cloned().collect();
    let mut close = false;
    let mut new_set = None;
    let tile = 60.0;
    egui::Area::new(egui::Id::new("kit:bar"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(view.center().x, view.max.y - 10.0))
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(8).show(ui, |ui| {
                theme::mark(ui.ctx(), "kit:bar", ui.max_rect());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(150.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Набор").strong());
                            let b = ui.add(egui::Button::new("×").frame(false)).on_hover_text("Убрать полосу");
                            theme::mark(ui.ctx(), "kit:bar:close", b.rect);
                            if b.clicked() {
                                close = true;
                            }
                        });
                        let title = if set == OWN { "Свои модели".to_string() } else { set.clone() };
                        let c = egui::ComboBox::from_id_salt("kit:bar:set").selected_text(title).width(140.0).show_ui(ui, |ui| {
                            if ui.selectable_label(set == OWN, "Свои модели").clicked() {
                                new_set = Some(OWN.to_string());
                            }
                            for k in &kits {
                                if ui.selectable_label(&set == k, k).clicked() {
                                    new_set = Some(k.clone());
                                }
                            }
                        });
                        theme::mark(ui.ctx(), "kit:bar:set", c.response.rect);
                        let share = counted.statics as f32 / STATIC_LIMIT as f32;
                        let col = if share > 0.9 { theme::ERROR } else if share > 0.7 { theme::ACCENT } else { theme::TEXT_DIM };
                        let l = ui.label(egui::RichText::new(format!("Статичных: {} из {}", counted.statics, STATIC_LIMIT)).size(12.0).color(col))
                            .on_hover_text("prop_static — самые дешёвые модели в игре. Движок держит не больше 16 384, лишние пропадают.");
                        theme::mark(ui.ctx(), "kit:bar:count", l.rect);
                    });
                    if list.is_empty() {
                        ui.label(theme::dim(if set == OWN { "Своих моделей пока нет — перетащите .mdl в окно" } else { "Набор пуст" }));
                    }
                    for (i, m) in list.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(tile, tile + 16.0), egui::Sense::click());
                        theme::mark(ui.ctx(), format!("kit:bar:{}", i + 1), r);
                        let on = current.as_deref() == Some(m.as_str());
                        let p = ui.painter();
                        let pic = egui::Rect::from_min_size(r.min, egui::vec2(tile, tile));
                        p.rect_filled(pic, theme::RADIUS, theme::BG);
                        if let Some(t) = tex.get(m) {
                            p.image(*t, pic.shrink(2.0), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        p.rect_stroke(pic, theme::RADIUS, egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
                        // the key in the corner
                        let k = egui::Rect::from_min_size(pic.min + egui::vec2(3.0, 3.0), egui::vec2(16.0, 16.0));
                        p.rect_filled(k, 3.0, if on { theme::ACCENT } else { egui::Color32::from_black_alpha(170) });
                        p.text(k.center(), egui::Align2::CENTER_CENTER, format!("{}", i + 1), egui::FontId::proportional(12.0), if on { egui::Color32::BLACK } else { theme::TEXT });
                        let st = cat.item(m).map(|it| it.static_prop).unwrap_or(true);
                        let phys = physics.get(m).copied().unwrap_or(false);
                        if !st || phys {
                            p.text(pic.right_bottom() - egui::vec2(4.0, 3.0), egui::Align2::RIGHT_BOTTOM, if phys { "физ." } else { "дин." }, egui::FontId::proportional(11.0), theme::ACCENT);
                        }
                        theme::mark(ui.ctx(), format!("kit:bar:{}:{}", i + 1, if phys { "phys" } else if st { "static" } else { "dyn" }), pic);
                        p.text(egui::pos2(r.center().x, pic.max.y + 2.0), egui::Align2::CENTER_TOP, short(m), egui::FontId::proportional(11.0), theme::TEXT_DIM);
                        let tip = if phys {
                            format!("{m}\nМодель для физики: встанет как prop_physics — её можно толкать, в лимит статичных не идёт. Клавиша {}", i + 1)
                        } else if st {
                            format!("{m}\nКлавиша {} — взять, R — повернуть", i + 1)
                        } else {
                            format!("{m}\nНе статичная модель: встанет отдельной сущностью (prop_dynamic), это дороже. Клавиша {}", i + 1)
                        };
                        if resp.on_hover_text(tip).clicked() {
                            pick = Some(m.clone());
                        }
                    }
                });
            });
        });
    if let Some(m) = pick {
        ui_st.tool = Tool::Place(m);
    }
    let mut b = BAR.lock().unwrap();
    if close {
        b.open = false;
    }
    if let Some(s) = new_set {
        b.set = s;
    }
    Ok(())
}
