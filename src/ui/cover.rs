//! The «Накрыть сверху» window. What the settings give is worked out by `cover::refresh` on the map; the
//! window only shows it and keeps the settings.

use bevy_egui::egui;

use super::theme;
use crate::actions::{Action, Actions};
use crate::cover::{CoverReq, FORM, Top};

pub fn dialog(ctx: &egui::Context, actions: &mut Actions) {
    let mut guard = FORM.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = guard.as_mut() else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Накрыть сверху").id(egui::Id::new("cover_form")).collapsible(false).resizable(false).open(&mut open).default_pos([360.0, 120.0]).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.add(egui::Label::new(theme::dim("Сверху на выбранные блоки ляжет плита ровно по их форме, в том числе по согнутому углу. Жёлтый контур в окне показывает, как она ляжет.")).wrap());
        ui.add_space(6.0);
        if f.can_ring {
            ui.horizontal_wrapped(|ui| {
                let r = ui.selectable_label(!f.ring, "Каждый блок сверху").on_hover_text("Плита на верх каждого выбранного блока");
                theme::mark(ui.ctx(), "cover:blocks", r.rect);
                if r.clicked() {
                    f.ring = false;
                    f.check = None;
                }
                let r = ui.selectable_label(f.ring, "Закрыть проём внутри").on_hover_text("Выбранные блоки замыкают кольцо стен: внутри ляжет плита вровень с верхом стен — пол или крыша");
                theme::mark(ui.ctx(), "cover:ring", r.rect);
                if r.clicked() {
                    f.ring = true;
                    f.check = None;
                }
            });
            ui.add_space(4.0);
        }
        match &f.check {
            None => {
                ui.label(theme::faint("Считаю…"));
            }
            Some(Ok(t)) => {
                let r = ui.add(egui::Label::new(theme::dim(t)).wrap());
                theme::mark(ui.ctx(), "cover:what", r.rect);
            }
            Some(Err(e)) => {
                let r = ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                theme::mark(ui.ctx(), "cover:why", r.rect);
            }
        }
        if f.old > 0 {
            let r = ui.add(egui::Label::new(egui::RichText::new(format!("Сверху уже лежит плита ({}). «Заменить» уберёт её и положит новую.", crate::names::count(f.old, "блок", "блока", "блоков"))).color(theme::WARN)).wrap());
            theme::mark(ui.ctx(), "cover:old", r.rect);
        }
        ui.add_space(6.0);
        egui::Grid::new("cover_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("Толщина");
            let r = ui.add(egui::DragValue::new(&mut f.opts.h).range(1.0..=1024.0).speed(1.0).suffix(" ед.")).on_hover_text("Толщина плиты");
            theme::mark(ui.ctx(), "cover:h", r.rect);
            ui.end_row();
        });
        let mut mat_pick: Option<String> = None;
        let chosen = super::matrow::row(ui, "Материал", "cover:mat", &[("как у блока", "")], &f.opts.mat, "Тот же материал, что сверху у блока", |name| Action::Cover(CoverReq::Material { name: Some(name) }));
        if chosen == Some(0) {
            mat_pick = Some(String::new());
        }
        if let Some(m) = mat_pick {
            f.opts.mat = m;
        }
        let more = egui::CollapsingHeader::new("Ещё").id_salt("cover_more").default_open(f.more).show(ui, |ui| {
            egui::Grid::new("cover_more_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                ui.label("Свес");
                let r = ui.add(egui::DragValue::new(&mut f.opts.over).range(0.0..=256.0).speed(1.0).suffix(" ед.")).on_hover_text("На сколько плита шире блока с каждой стороны; на стыке блоков свеса нет");
                theme::mark(ui.ctx(), "cover:over", r.rect);
                ui.end_row();
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Верх");
                for t in Top::ALL {
                    let r = ui.selectable_label(f.opts.top == t, t.name()).on_hover_text(t.tip());
                    theme::mark(ui.ctx(), format!("cover:top:{t:?}").to_lowercase(), r.rect);
                    if r.clicked() {
                        f.opts.top = t;
                    }
                }
            });
            if f.opts.top != Top::Flat {
                ui.horizontal(|ui| {
                    let bevel = f.opts.top == Top::Bevel;
                    ui.label(if bevel { "Отступ верха" } else { "Высота верха" });
                    let tip = if bevel { "На сколько верх плиты меньше низа с каждой наружной стороны" } else { "На сколько скаты поднимаются над прямой частью плиты" };
                    let r = ui.add(egui::DragValue::new(&mut f.opts.rise).range(1.0..=512.0).speed(1.0).suffix(" ед.")).on_hover_text(tip);
                    theme::mark(ui.ctx(), "cover:rise", r.rect);
                });
            }
        });
        f.more = more.fully_open();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can = matches!(f.check, Some(Ok(_)));
            let replace = f.old > 0 && !f.ring;
            let ok = ui.add_enabled(can, egui::Button::new(if f.ring { "Закрыть проём" } else if replace { "Заменить" } else { "Накрыть" }));
            theme::mark(ui.ctx(), "cover:make", ok.rect);
            if ok.clicked() {
                actions.push(Action::Cover(CoverReq::Make { opts: Some(f.opts.clone()), ring: f.ring, replace }));
                close = true;
            }
            if ui.button("Отмена").clicked() {
                close = true;
            }
        });
    });
    if !open || close {
        *guard = None;
    }
}
