//! The card of the build tool and the hint next to the cursor.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme;
use crate::build::{BuildUi, Kind, Slot, UNITS_PER_M};
use crate::faces::FaceUi;
use crate::icons::{Icon, IconSet};
use crate::vfs::Vfs;

fn metres(u: f64) -> String {
    format!("{:.2} м", u / UNITS_PER_M).replace('.', ",")
}

/// A number dragged or typed, with ready values next to it so nothing needs typing.
fn number(ui: &mut egui::Ui, label: &str, mark: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, presets: &[(f64, &str)]) {
    ui.label(theme::dim(label));
    ui.horizontal(|ui| {
        let r = ui.add(egui::DragValue::new(v).range(range).speed(1.0).max_decimals(1).suffix(" ед."));
        theme::mark(ui.ctx(), format!("build:{mark}"), r.rect);
        ui.label(theme::faint(metres(*v)));
    });
    ui.end_row();
    ui.label("");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (x, name) in presets {
            let on = (*v - *x).abs() < 0.01;
            let r = ui.selectable_label(on, *name);
            theme::mark(ui.ctx(), format!("build:{mark}:{x}"), r.rect);
            if r.clicked() {
                *v = *x;
            }
        }
    });
    ui.end_row();
}

fn material_row(ui: &mut egui::Ui, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>, slot: Slot, label: &str, tip: &str) {
    let name = match slot {
        Slot::Out => b.mats.out.clone(),
        Slot::In => b.mats.inn.clone(),
        Slot::Edge => b.mats.edge.clone(),
    };
    ui.horizontal(|ui| {
        let side = 40.0;
        let tex = vfs.and_then(|v| f.thumb(ui.ctx(), v, &crate::vfs::normalize(&name)));
        let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
        match tex {
            Some(t) => {
                ui.painter().image(t, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(r, 3.0, theme::BG);
            }
        }
        let active = b.picking == Some(slot);
        ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(if active { 2.0 } else { 1.0 }, if active || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        let mark = match slot {
            Slot::Out => "out",
            Slot::In => "in",
            Slot::Edge => "edge",
        };
        theme::mark(ui.ctx(), format!("build:mat:{mark}"), r);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(label).size(13.0));
            let short = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
            ui.add(egui::Label::new(theme::faint(short)).truncate());
        });
        if resp.on_hover_text(format!("{tip}\nЩелчок — выбрать другой материал")).clicked() {
            b.picking = Some(slot);
            f.target = true;
            f.browser = true;
        }
    });
}

/// The browser picked a material for the card.
pub fn take_pick(b: &mut BuildUi, f: &mut FaceUi) {
    if !f.browser && f.target {
        f.target = false;
        b.picking = None;
    }
    let Some(n) = f.picked.take() else { return };
    match b.picking.take() {
        Some(Slot::Out) => b.mats.out = n,
        Some(Slot::In) => b.mats.inn = n,
        Some(Slot::Edge) => b.mats.edge = n,
        None => {}
    }
}

pub fn card(ui: &mut egui::Ui, set: &IconSet, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>) {
    let frame = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10));
    frame.show(ui, |ui| {
        theme::section(ui, "Строить");
        let kinds = [(Icon::BuildWall, Kind::Wall.name(), "Тяните по земле — стена; щелчками — цепочка стен")];
        let cur = match b.kind {
            Kind::Wall => 0,
        };
        if let Some(k) = theme::segmented(ui, set, &kinds, cur) {
            b.kind = [Kind::Wall][k];
            b.draw = None;
        }
        ui.add_space(6.0);
        egui::Grid::new("build_nums").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            number(ui, "Высота", "height", &mut b.height, 16.0..=1024.0, &[(128.0, "2,4 м"), (144.0, "2,7 м"), (176.0, "3,4 м"), (256.0, "4,9 м")]);
            number(ui, "Толщина", "thick", &mut b.thick, 2.0..=128.0, &[(8.0, "доска"), (12.0, "сруб"), (16.0, "камень"), (32.0, "крепость")]);
            number(ui, "В землю на", "sink", &mut b.sink, 0.0..=256.0, &[(0.0, "нет"), (16.0, "16"), (48.0, "48")]);
        });
        ui.label(theme::faint("Низ стены уходит под самую низкую землю вдоль неё на эту глубину; верх ровный."));
    });
    ui.add_space(8.0);
    frame.show(ui, |ui| {
        theme::section(ui, "Материал");
        material_row(ui, b, f, vfs, Slot::Out, "Снаружи", "Лицевая сторона: справа, если смотреть вдоль стены от начала к концу");
        material_row(ui, b, f, vfs, Slot::In, "Внутри", "Сторона слева; у комнаты — внутри");
        material_row(ui, b, f, vfs, Slot::Edge, "Торец и верх", "Открытые концы, верх стены, откосы проёмов");
        if b.picking.is_some() {
            ui.colored_label(theme::ACCENT, "Выберите материал в окне «Материалы»");
        }
    });
    ui.add_space(8.0);
    frame.show(ui, |ui| {
        theme::section(ui, "Уровень");
        let text = match b.level {
            None => "по земле: стена встаёт туда, где щёлкнули".to_string(),
            Some(z) => format!("этаж на высоте {z:.0} ед."),
        };
        ui.label(theme::dim(text));
        ui.horizontal(|ui| {
            let up = ui.add(egui::Button::new("Этаж выше")).on_hover_text("Рабочий уровень — верх последней стены");
            theme::mark(ui.ctx(), "build:level_up", up.rect);
            if up.clicked() {
                b.level = Some(match (b.level, b.last_top) {
                    (None, Some(t)) => t,
                    (l, _) => l.or(b.last_base).unwrap_or(0.0) + b.height,
                });
                b.draw = None;
            }
            if b.level.is_some() {
                let down = ui.button("Этаж ниже");
                theme::mark(ui.ctx(), "build:level_down", down.rect);
                if down.clicked() {
                    b.level = b.level.map(|z| z - b.height);
                    b.draw = None;
                }
                let ground = ui.button("По земле");
                theme::mark(ui.ctx(), "build:level_ground", ground.rect);
                if ground.clicked() {
                    b.level = None;
                    b.draw = None;
                }
            }
        });
    });
    ui.add_space(8.0);
    if let Some(e) = &b.error {
        ui.colored_label(theme::ERROR, e);
    }
    ui.label(theme::faint(&b.hint));
    ui.label(theme::faint("Ctrl — без привязки к сетке и углам · Ctrl+Z отменяет стену целиком"));
}

/// The hint and the length next to the cursor, over the 3D view.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, b: Res<BuildUi>) {
    if u.tool != super::Tool::Build || u.over_ui {
        return;
    }
    let Some(px) = b.cursor_px else { return };
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let zoom = u.zoom.max(0.1);
    let at = egui::pos2(px.x / zoom + 18.0, px.y / zoom + 20.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("build_hint")));
    let mut lines: Vec<(String, egui::Color32, f32)> = Vec::new();
    if let Some(r) = &b.readout {
        lines.push((r.clone(), theme::TEXT, 14.0));
    }
    if let Some(e) = &b.error {
        lines.push((e.clone(), theme::ERROR, 12.5));
    }
    if !b.hint.is_empty() {
        lines.push((b.hint.clone(), theme::TEXT_DIM, 12.0));
    }
    let galleys: Vec<_> = lines.into_iter().map(|(t, c, size)| (painter.layout_no_wrap(t, egui::FontId::proportional(size), c), c)).collect();
    let w = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    // keep the label inside the 3D view: to the left of the cursor near the right edge
    let right = u.view_rect.map(|r| r.right() / zoom).unwrap_or(f32::MAX);
    let x = if at.x + w + 8.0 > right { (px.x / zoom - 18.0 - w).max(4.0) } else { at.x };
    let mut y = at.y;
    for (g, c) in galleys {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), g.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(170));
        painter.galley(egui::pos2(x, y), g, c);
        y += r.height() + 2.0;
    }
}
