//! The «Сузить кверху» window. The outline of what the settings give is worked out by `taper::refresh`.

use bevy_egui::egui;

use super::theme;
use crate::actions::{Action, Actions};
use crate::taper::{FORM, TaperReq};

pub fn dialog(ctx: &egui::Context, actions: &mut Actions) {
    let mut guard = FORM.lock().unwrap_or_else(|e| e.into_inner());
    let Some(f) = guard.as_mut() else { return };
    let mut open = true;
    let mut close = false;
    let title = if f.opts.down { "Сузить книзу" } else { "Сузить кверху" };
    egui::Window::new(title).id(egui::Id::new("taper_form")).collapsible(false).resizable(false).open(&mut open).default_pos([360.0, 120.0]).show(ctx, |ui| {
        ui.set_width(340.0);
        let intro = if f.opts.down {
            "Низ каждого выбранного блока станет меньше на «Отступ» с каждой стороны, бока наклонятся, верх останется на месте. Жёлтый контур показывает, что выйдет."
        } else {
            "Верх каждого выбранного блока станет меньше на «Отступ» с каждой стороны, бока наклонятся, низ останется на месте. Жёлтый контур показывает, что выйдет."
        };
        ui.add(egui::Label::new(theme::dim(intro)).wrap());
        ui.add_space(6.0);
        match &f.check {
            None => {
                ui.label(theme::faint("Считаю…"));
            }
            Some(Ok(t)) => {
                let r = ui.add(egui::Label::new(theme::dim(t)).wrap());
                theme::mark(ui.ctx(), "taper:what", r.rect);
            }
            Some(Err(e)) => {
                let r = ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                theme::mark(ui.ctx(), "taper:why", r.rect);
            }
        }
        ui.add_space(6.0);
        egui::Grid::new("taper_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            if f.opts.split {
                ui.label("Отступ по длине");
                let r = ui.add(egui::DragValue::new(&mut f.opts.along).range(-512.0..=512.0).speed(1.0).suffix(" ед.")).on_hover_text("С коротких концов блока. Меньше нуля — наоборот, шире");
                theme::mark(ui.ctx(), "taper:along", r.rect);
                ui.end_row();
                ui.label("Отступ по ширине");
                let r = ui.add(egui::DragValue::new(&mut f.opts.across).range(-512.0..=512.0).speed(1.0).suffix(" ед.")).on_hover_text("С длинных боков блока. Меньше нуля — наоборот, шире");
                theme::mark(ui.ctx(), "taper:across", r.rect);
                ui.end_row();
            } else {
                ui.label("Отступ");
                let r = ui.add(egui::DragValue::new(&mut f.opts.inset).range(-512.0..=512.0).speed(1.0).suffix(" ед.")).on_hover_text("С каждой стороны. Меньше нуля — наоборот, шире");
                theme::mark(ui.ctx(), "taper:inset", r.rect);
                ui.end_row();
            }
        });
        let was = f.opts.split;
        let r = ui.checkbox(&mut f.opts.split, "Отдельно по длине и по ширине");
        theme::mark(ui.ctx(), "taper:split", r.rect);
        if f.opts.split && !was {
            f.opts.along = f.opts.inset;
            f.opts.across = f.opts.inset;
        }
        let r = ui.checkbox(&mut f.opts.down, "Сузить книзу").on_hover_text("Меньше станет низ блока, а верх останется");
        theme::mark(ui.ctx(), "taper:down", r.rect);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ok = ui.add_enabled(matches!(f.check, Some(Ok(_))), egui::Button::new(if f.opts.down { "Сузить книзу" } else { "Сузить кверху" }));
            theme::mark(ui.ctx(), "taper:make", ok.rect);
            if ok.clicked() {
                actions.push(Action::Taper(TaperReq::Make { opts: Some(f.opts.clone()) }));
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
