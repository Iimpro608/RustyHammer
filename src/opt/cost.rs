//! «Во что обходятся настройки» in the build window: each stage's seconds in a draft and in a full build, what it
//! changes in the game, and the relief fix that makes every build cheaper.

use bevy_egui::egui;
use serde_json::{Value, json};

use crate::ui::theme;

/// A stage's name and how the full build differs from the draft in the game, in words for a beginner.
fn what(stage: &str) -> (&'static str, &'static str) {
    match stage {
        "vbsp" => ("Геометрия", "одинаково"),
        "vvis" => ("Видимость", "в черновике рисуется лишнее за стенами, FPS ниже"),
        "vrad" => ("Свет", "в черновике нет HDR, тени жёстче"),
        "pack" => ("Упаковка", "в полной файл карты сжат"),
        _ => ("Шаг", ""),
    }
}

fn secs(v: Option<f64>) -> String {
    match v {
        Some(s) if s >= 90.0 => format!("{:.0} мин", s / 60.0),
        Some(s) => format!("{s:.0} с"),
        None => "—".into(),
    }
}

/// Seconds of a stage in a mode's plan; None when the plan leaves it out (taken from the last build).
fn est(plan: &Value, mode: &str, stage: &str) -> Option<f64> {
    plan.get(mode)?.get("estimate")?.get(stage)?.as_f64()
}

pub fn summary(ui: &mut egui::Ui, plan: Option<&Value>, plain: bool, actions: &mut crate::actions::Actions) {
    let r = egui::CollapsingHeader::new(egui::RichText::new("Во что обходятся настройки").size(13.5)).id_salt("build_cost").default_open(false).show(ui, |ui| {
        let Some(plan) = plan else {
            ui.label(theme::faint("Считаю…"));
            return;
        };
        let stages: &[&str] = if plain { &["vbsp", "vvis", "vrad"] } else { &["vbsp", "vvis", "vrad", "pack"] };
        egui::Grid::new("build_cost_grid").num_columns(4).spacing(egui::vec2(12.0, 4.0)).striped(true).show(ui, |ui| {
            for h in ["", "черновик", "полная", "разница в игре"] {
                ui.label(theme::faint(h));
            }
            ui.end_row();
            for s in stages {
                let (name, diff) = what(s);
                let (d, f) = (est(plan, "draft", s), est(plan, "full", s));
                ui.label(egui::RichText::new(name).size(13.0));
                ui.label(egui::RichText::new(secs(d)).size(13.0));
                ui.label(egui::RichText::new(secs(f)).size(13.0));
                ui.label(egui::RichText::new(diff).size(12.0).color(theme::TEXT_DIM));
                ui.end_row();
            }
        });
        let measured = plan.get("draft").and_then(|m| m.get("measured")).and_then(Value::as_bool).unwrap_or(!plain);
        ui.label(theme::faint(if measured {
            "Секунды — по прошлым сборкам этой карты на этом компьютере. «—» — шаг не нужен: возьмётся из прошлой сборки."
        } else {
            "Секунды — прикидка по размеру карты; после первой сборки здесь будут замеры."
        }));
        if !plain {
            ui.label(egui::RichText::new("«Щадящий режим»: сборка на половине ядер и с низким приоритетом — примерно вдвое дольше (прикидка, не замер).").size(12.0).color(theme::TEXT_DIM));
        }
        if let Some(p) = super::disp::cached().filter(|p| p.lowered > 0) {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let b = ui.button(super::disp::LABEL);
                theme::mark(ui.ctx(), "build:cost:disp", b.rect);
                if b.on_hover_text(super::DISP_WHAT).clicked() {
                    if let Ok(a) = serde_json::from_value::<crate::actions::Action>(json!({"cmd": "opt", "op": "disp_apply"})) {
                        actions.push(a);
                    }
                }
                ui.label(egui::RichText::new(format!("рельеф гуще, чем видно: {}", super::disp_gain(&p))).size(12.5).color(theme::ACCENT));
            });
        }
    });
    theme::mark(ui.ctx(), "build:cost", r.header_response.rect);
    // just opened: keep the growing body in view while it unfolds
    let id = egui::Id::new("build_cost_opened");
    let now = ui.input(|i| i.time);
    if r.header_response.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(id, now));
    }
    let since: Option<f64> = ui.ctx().data(|d| d.get_temp(id));
    if let (Some(t), Some(body)) = (since, r.body_response.as_ref()) {
        if now - t < 0.5 {
            ui.scroll_to_rect(body.rect, Some(egui::Align::BOTTOM));
            ui.ctx().request_repaint();
        }
    }
}
