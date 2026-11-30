//! The note over a map made elsewhere: what in it the editor does not show, and that saving keeps it.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme::{self, ACCENT, TEXT, TEXT_DIM};

pub fn system(mut contexts: EguiContexts, u: Res<UiState>, s: Res<crate::app::Session>, mut more: Local<bool>) -> Result {
    let Some((_, items)) = crate::foreign::note() else { return Ok(()) };
    if s.start || u.extra.tour.is_some() {
        return Ok(());
    }
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let mut ok = false;
    egui::Area::new(egui::Id::new("foreign_note"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::LEFT_TOP)
        .fixed_pos(egui::pos2(view.left() + 12.0, view.top() + 12.0))
        .show(&ctx, |ui| {
            let r = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.label(egui::RichText::new("Неизвестное, сохранено как есть").size(14.5).color(ACCENT));
                ui.label(egui::RichText::new("В карте есть то, что редактор не показывает или не правит. Оно не теряется: при сохранении записывается так, как было в файле.").size(12.5).color(TEXT_DIM));
                if *more {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                        for i in &items {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{}", i.count)).size(12.5).color(TEXT).strong());
                                ui.label(egui::RichText::new(&i.label).size(12.5).color(TEXT));
                            });
                        }
                    });
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let r = ui.button(if *more { "Свернуть" } else { "Что именно?" });
                    theme::mark(ui.ctx(), "foreign:more", r.rect);
                    if r.clicked() {
                        *more = !*more;
                    }
                    let r = ui.button("Понятно");
                    theme::mark(ui.ctx(), "foreign:ok", r.rect);
                    if r.clicked() {
                        ok = true;
                    }
                });
            });
            theme::mark(ui.ctx(), "foreign:note", r.response.rect);
        });
    if ok {
        *more = false;
        crate::foreign::close_note();
    }
    Ok(())
}
