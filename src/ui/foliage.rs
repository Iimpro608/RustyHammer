//! The «Растения» brush card: ready-made sets and the owner's own as tiles, density in three steps, the
//! brush's models as pictures with their catalogue names, and a live count of what the stroke did and how
//! full the map is of static models. In «Простой» the fine numbers sit behind «Тонко…».

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme;
use super::{Tool, UiState};
use crate::actions::{Action, Actions};
use crate::catalog::Catalog;
use crate::foliage::{Density, StrokeTally, reason_words, static_limit};

fn kb(t: &str) -> egui::RichText {
    egui::RichText::new(t).size(12.0).color(theme::TEXT_DIM)
}

fn set_tile(label: &str, on: bool) -> egui::Button<'static> {
    let text = egui::RichText::new(label.to_string()).size(13.0).color(if on { theme::ACCENT } else { theme::TEXT });
    egui::Button::new(text)
        .min_size(egui::vec2(104.0, 44.0))
        .fill(if on { theme::ACCENT_BG } else { theme::SURFACE })
        .stroke(egui::Stroke::new(1.0, if on { theme::ACCENT } else { theme::LINE }))
}

pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, mut cat: Option<&mut Catalog>, tex: &HashMap<String, egui::TextureId>) {
    theme::section(ui, "Кисть «Растения»");
    let presets = u.foliage_presets.clone();
    // the owner's name, else the catalogue's Russian noun; the file name only while the catalogue has neither
    let name_of = |cat: &Option<&mut Catalog>, m: &str| {
        cat.as_ref()
            .and_then(|c| c.own_name(m).or_else(|| c.tags.get(m).map(|a| a.noun.clone()).filter(|n| !n.is_empty())))
            .unwrap_or_else(|| crate::names::short(m))
    };
    let kits: Vec<(String, Vec<String>)> = cat.as_ref().map(|c| c.kits.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for p in &presets {
            let on = u.foliage.preset == Some(p.key);
            let empty = p.models.is_empty();
            let tip = if empty {
                format!("{}\nНа этой карте таких моделей пока нет", p.hint)
            } else {
                format!("{}\n{}", p.hint, p.models.iter().map(|m| name_of(&cat, m)).collect::<Vec<_>>().join(", "))
            };
            let r = ui.add_enabled(!empty, set_tile(p.label, on)).on_hover_text(&tip).on_disabled_hover_text(&tip);
            theme::mark(ui.ctx(), format!("foliage:preset:{}", p.key), r.rect);
            if r.clicked() {
                u.foliage.apply(p);
            }
        }
        // the owner's own sets are the catalogue's kits, so they are the same lists as in «Мои наборы»
        for (k, (name, list)) in kits.iter().enumerate() {
            let on = u.foliage.own.as_deref() == Some(name.as_str());
            let r = ui
                .add_enabled(!list.is_empty(), set_tile(&crate::names::capital(name), on))
                .on_hover_text(format!("Мой набор\n{}\nПКМ — удалить", list.iter().map(|m| name_of(&cat, m)).collect::<Vec<_>>().join(", ")));
            theme::mark(ui.ctx(), format!("foliage:own:{k}"), r.rect);
            if r.clicked() {
                u.foliage.models = list.clone();
                u.foliage.preset = None;
                u.foliage.own = Some(name.clone());
            }
            r.context_menu(|ui| {
                if ui.button("Удалить набор").clicked() {
                    actions.push(Action::Kit { name: Some(name.clone()), add: None, remove: None, delete: true });
                    if on {
                        u.foliage.own = None;
                    }
                    ui.close();
                }
            });
        }
        if u.foliage_kit_name.is_none() {
            let r = ui
                .add_enabled(!u.foliage.models.is_empty(), set_tile("+ свой набор", false))
                .on_hover_text("Запомнить модели кисти плиткой")
                .on_disabled_hover_text("Сначала выберите модели: набор, щелчок в каталоге или Alt+щелчок по карте");
            theme::mark(ui.ctx(), "foliage:own_new", r.rect);
            if r.clicked() {
                u.foliage_kit_name = Some(String::new());
            }
        }
    });
    if let Some(mut name) = u.foliage_kit_name.take() {
        let mut keep = true;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("название набора").desired_width(170.0));
            theme::mark(ui.ctx(), "foliage:own_name", r.rect);
            if !r.has_focus() && name.is_empty() {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ok = ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Сохранить"));
            theme::mark(ui.ctx(), "foliage:own_save", ok.rect);
            if (ok.clicked() || enter) && !name.trim().is_empty() {
                let n = name.trim().to_string();
                actions.push(Action::Kit { name: Some(n.clone()), add: Some(u.foliage.models.clone()), remove: None, delete: false });
                u.foliage.own = Some(n);
                u.foliage.preset = None;
                keep = false;
            }
            if ui.button("Отмена").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = false;
            }
        });
        if keep {
            u.foliage_kit_name = Some(name);
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(kb("Густота"));
        for (k, d) in Density::ALL.into_iter().enumerate() {
            let on = u.foliage.level == Some(d);
            let r = ui.selectable_label(on, d.label());
            theme::mark(ui.ctx(), format!("foliage:density:{k}"), r.rect);
            if r.clicked() {
                u.foliage.set_level(d, &presets);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(kb("Размер кисти"));
        ui.add(egui::DragValue::new(&mut u.foliage.radius).range(16.0..=4096.0).speed(4.0).suffix(" ед.")).on_hover_text("колесо над картой");
    });
    let fine = |ui: &mut egui::Ui, u: &mut UiState| {
        egui::Grid::new("foliage_grid").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            ui.label(kb("Плотность"));
            let r = ui.add(egui::DragValue::new(&mut u.foliage.density).range(0.005..=20.0).speed(0.005).max_decimals(3)).on_hover_text("штук на квадрат 100×100 единиц (около 1,9 × 1,9 м)");
            theme::mark(ui.ctx(), "foliage:density_value", r.rect);
            if r.changed() {
                u.foliage.level = None;
            }
            ui.end_row();
            ui.label(kb("Не ближе"));
            ui.add(egui::DragValue::new(&mut u.foliage.spacing).range(0.0..=1024.0).speed(1.0).suffix(" ед.")).on_hover_text("ни к своим, ни к тому, что уже стоит");
            ui.end_row();
            ui.label(kb("Величина"));
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut u.foliage.scale[0]).range(0.1..=10.0).speed(0.01));
                ui.label("—");
                ui.add(egui::DragValue::new(&mut u.foliage.scale[1]).range(0.1..=10.0).speed(0.01));
            });
            ui.end_row();
        });
    };
    if u.simple {
        let r = egui::CollapsingHeader::new(kb("Тонко…")).id_salt("foliage_fine").default_open(false).show(ui, |ui| fine(ui, u));
        theme::mark(ui.ctx(), "foliage:fine", r.header_response.rect);
    } else {
        fine(ui, u);
    }
    let r = ui.checkbox(&mut u.foliage.lean, "наклон по склону");
    theme::mark(ui.ctx(), "foliage:lean", r.rect);
    let r = ui.checkbox(&mut u.foliage.erase_any, "Shift стирает любые вещи").on_hover_text("Иначе Shift убирает только модели этой кисти");
    theme::mark(ui.ctx(), "foliage:erase_any", r.rect);
    if u.foliage.models.is_empty() {
        ui.colored_label(theme::WARN, "Выберите набор выше, щёлкните модель в каталоге ниже или Alt+щелчок по дереву на карте");
    } else {
        let mut drop = None;
        let mut want = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (k, m) in u.foliage.models.iter().enumerate() {
                let name = name_of(&cat, m);
                let text = egui::RichText::new(&name).size(12.0);
                let b = match tex.get(m) {
                    Some(t) => egui::Button::image_and_text(egui::Image::new((*t, egui::vec2(36.0, 36.0))), text),
                    None => {
                        want.push(m.clone());
                        egui::Button::new(text).min_size(egui::vec2(0.0, 40.0))
                    }
                };
                let r = ui.add(b.fill(theme::PANEL)).on_hover_text(format!("{name}\n{m}\nщелчок — убрать из кисти"));
                theme::mark(ui.ctx(), format!("foliage:model:{k}"), r.rect);
                if r.clicked() {
                    drop = Some(k);
                }
            }
        });
        if let Some(c) = cat.as_deref_mut() {
            for m in want {
                c.thumb(&m);
            }
        }
        if let Some(k) = drop {
            u.foliage.models.remove(k);
            u.foliage.preset = None;
            u.foliage.own = None;
        }
    }
    let (t, have) = (&u.foliage_live.0, u.foliage_live.1);
    let limit = static_limit();
    let share = have as f32 / limit as f32;
    let line = format!("Статичных моделей на карте: {} из {} ({:.0}%)", crate::names::num(have as f64, 0), crate::names::num(limit as f64, 0), share * 100.0);
    ui.label(if share > 0.9 { egui::RichText::new(line).color(theme::WARN) } else { theme::dim(line) });
    if t.placed > 0 || t.removed > 0 {
        ui.label(theme::dim(stroke_words(t)));
    }
    if let Some(w) = &t.refused {
        ui.colored_label(theme::WARN, w);
    }
}

fn stroke_words(t: &StrokeTally) -> String {
    let mut v = Vec::new();
    if t.placed > 0 {
        v.push(format!("+{}", crate::names::count(t.placed, "вещь", "вещи", "вещей")));
    }
    if t.removed > 0 {
        v.push(format!("−{}", crate::names::count(t.removed, "вещь", "вещи", "вещей")));
    }
    v.join(", ")
}

/// Beside the cursor: «+37 вещей» while a stroke is going on, or why nothing can grow where the brush is.
pub fn cursor_label(mut contexts: EguiContexts, u: Option<Res<UiState>>, buttons: Res<ButtonInput<MouseButton>>) -> Result {
    let Some(u) = u else { return Ok(()) };
    if u.tool != Tool::Foliage || u.over_ui {
        return Ok(());
    }
    let t = &u.foliage_live.0;
    let pressed = buttons.pressed(MouseButton::Left);
    let words = if pressed { stroke_words(t) } else { String::new() };
    let refused = if pressed { t.refused.clone() } else { None };
    let block = u.foliage_block.map(|w| format!("Тут не растёт: {}", reason_words(w)));
    if words.is_empty() && refused.is_none() && block.is_none() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let Some(at) = ctx.pointer_hover_pos() else { return Ok(()) };
    let r = egui::Area::new(egui::Id::new("foliage_count")).order(egui::Order::Tooltip).fixed_pos(at + egui::vec2(18.0, 14.0)).interactable(false).show(&ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            if !words.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&words).size(13.0).color(theme::TEXT)).extend());
            }
            for w in refused.iter().chain(block.iter()) {
                ui.set_max_width(320.0);
                ui.label(egui::RichText::new(w).size(12.0).color(theme::WARN));
            }
        });
    });
    theme::mark(&ctx, "foliage:count", r.response.rect);
    Ok(())
}
