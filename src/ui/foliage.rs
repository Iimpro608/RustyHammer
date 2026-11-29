//! The «Растения» brush card: ready-made sets as tiles, density in three steps, the brush's models, and a
//! live count of what the stroke did and how full the map is of static models.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme;
use super::{Tool, UiState};
use crate::foliage::{Density, StrokeTally, static_limit};
use crate::icons::Icon;

fn kb(t: &str) -> egui::RichText {
    egui::RichText::new(t).size(12.0).color(theme::TEXT_DIM)
}

pub fn options(ui: &mut egui::Ui, u: &mut UiState) {
    theme::section(ui, "Кисть «Растения»");
    // ready-made sets, big enough to hit at a glance
    let presets = u.foliage_presets.clone();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for p in &presets {
            let on = u.foliage.preset == Some(p.key);
            let empty = p.models.is_empty();
            let text = egui::RichText::new(p.label).size(13.0).color(if on { theme::ACCENT } else { theme::TEXT });
            let b = egui::Button::new(text).min_size(egui::vec2(104.0, 44.0)).fill(if on { theme::ACCENT_BG } else { theme::SURFACE }).stroke(egui::Stroke::new(1.0, if on { theme::ACCENT } else { theme::LINE }));
            let tip = if empty { format!("{}\nНа этой карте таких моделей пока нет", p.hint) } else { format!("{}\n{}", p.hint, p.models.iter().map(|m| crate::names::short(m)).collect::<Vec<_>>().join(", ")) };
            let r = ui.add_enabled(!empty, b).on_hover_text(&tip).on_disabled_hover_text(&tip);
            theme::mark(ui.ctx(), format!("foliage:preset:{}", p.key), r.rect);
            if r.clicked() {
                u.foliage.apply(p);
            }
        }
    });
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
    egui::Grid::new("foliage_grid").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(kb("Размер кисти"));
        ui.add(egui::DragValue::new(&mut u.foliage.radius).range(16.0..=4096.0).speed(4.0).suffix(" ед.")).on_hover_text("колесо над картой");
        ui.end_row();
        ui.label(kb("Плотность"));
        let r = ui.add(egui::DragValue::new(&mut u.foliage.density).range(0.005..=20.0).speed(0.005).max_decimals(3)).on_hover_text("штук на квадрат 100×100 единиц (около 1,9 × 1,9 м)");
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
    let r = ui.checkbox(&mut u.foliage.lean, "наклон по склону");
    theme::mark(ui.ctx(), "foliage:lean", r.rect);
    let r = ui.checkbox(&mut u.foliage.erase_any, "Shift стирает любые вещи").on_hover_text("Иначе Shift убирает только модели этой кисти");
    theme::mark(ui.ctx(), "foliage:erase_any", r.rect);
    if u.foliage.models.is_empty() {
        ui.colored_label(theme::WARN, "Выберите набор выше, щёлкните модель в каталоге ниже или Alt+щелчок по дереву на карте");
    } else {
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (k, m) in u.foliage.models.iter().enumerate() {
                let r = theme::chip(ui, &u.icons, Some(Icon::Close), &crate::names::short(m), None, true).on_hover_text(format!("{m}\nщелчок — убрать из кисти"));
                theme::mark(ui.ctx(), format!("foliage:model:{k}"), r.rect);
                if r.clicked() {
                    drop = Some(k);
                }
            }
        });
        if let Some(k) = drop {
            u.foliage.models.remove(k);
            u.foliage.preset = None;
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

/// «+37 вещей» beside the cursor while a stroke is going on.
pub fn cursor_label(mut contexts: EguiContexts, u: Option<Res<UiState>>, buttons: Res<ButtonInput<MouseButton>>) -> Result {
    let Some(u) = u else { return Ok(()) };
    if u.tool != Tool::Foliage || !buttons.pressed(MouseButton::Left) {
        return Ok(());
    }
    let t = &u.foliage_live.0;
    if t.placed == 0 && t.removed == 0 && t.refused.is_none() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let Some(at) = ctx.pointer_hover_pos() else { return Ok(()) };
    let words = stroke_words(t);
    let r = egui::Area::new(egui::Id::new("foliage_count")).order(egui::Order::Tooltip).fixed_pos(at + egui::vec2(18.0, 14.0)).interactable(false).show(&ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            if !words.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&words).size(13.0).color(theme::TEXT)).extend());
            }
            if let Some(w) = &t.refused {
                ui.set_max_width(320.0);
                ui.label(egui::RichText::new(w).size(12.0).color(theme::WARN));
            }
        });
    });
    theme::mark(&ctx, "foliage:count", r.response.rect);
    Ok(())
}
