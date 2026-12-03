//! The «Новая карта» card: name, size, ground and time of day as big tiles, then «Создать».

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
use crate::actions::{Action, Actions};
use crate::app::Session;
use crate::app::newmap::{self, GROUNDS, NewMapReq, SIZES, TIMES};

pub struct NewMapUi {
    name: String,
    size: usize,
    ground: usize,
    time: usize,
    /// The ground from a heightmap picture, laid on right after the map opens.
    image: bool,
    focus: bool,
}

impl Default for NewMapUi {
    fn default() -> Self {
        Self { name: "Новая карта".into(), size: 0, ground: 0, time: 1, image: false, focus: true }
    }
}

/// A tile that is one choice of a row; true when clicked.
fn tile(ui: &mut egui::Ui, size: egui::Vec2, on: bool, mark: String, paint: impl FnOnce(&egui::Painter, egui::Rect, bool)) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    theme::mark(ui.ctx(), mark, rect);
    let hov = resp.hovered();
    let p = ui.painter();
    let fill = if on { ACCENT_BG } else if hov { SURFACE_HI } else { SURFACE };
    let stroke = if on { egui::Stroke::new(2.0, ACCENT) } else { egui::Stroke::new(1.0, theme::LINE) };
    p.rect(rect, 8, fill, stroke, egui::StrokeKind::Inside);
    paint(p, rect, on);
    resp.clicked()
}

fn row_title(ui: &mut egui::Ui, t: &str, tight: bool) {
    ui.add_space(if tight { 4.0 } else { 10.0 });
    ui.label(egui::RichText::new(t).size(15.0).color(TEXT_DIM));
    ui.add_space(4.0);
}

fn card(ui: &mut egui::Ui, st: &mut NewMapUi, s: &Session, actions: &mut Actions) -> bool {
    let mut close = false;
    // the dialog's margins and frame take 46 points of the window's width
    let w = 640.0_f32.min(ui.ctx().content_rect().width() - 60.0).max(320.0);
    // a short window (or a large interface scale) gets lower tiles, so the card never runs off the screen
    let tight = ui.ctx().viewport_rect().height() < 720.0;
    let (size_h, ground_h, swatch_h, time_h) = if tight { (60.0, 60.0, 24.0, 40.0) } else { (88.0, 88.0, 44.0, 60.0) };
    ui.set_width(w);
    ui.label(egui::RichText::new("Новая карта").size(24.0).color(TEXT));
    if !tight {
        ui.label(theme::dim("Земля, небо, солнце и место появления игрока будут готовы сразу. Остальное — потом, кистями."));
    }

    // the dialog is centred: room for the choices is the window's height less the title, the buttons and the
    // margins; below that they scroll and «Создать» stays in sight
    let bottom = ui.cursor().top() + ui.ctx().content_rect().height() - 190.0;
    theme::fit_scroll(ui, "new_map", bottom, |ui| {
    row_title(ui, "Название", tight);
    let r = ui.add(egui::TextEdit::singleline(&mut st.name).font(egui::FontId::proportional(18.0)).desired_width(w).margin(egui::vec2(10.0, 8.0)));
    theme::mark(ui.ctx(), "newmap:name", r.rect);
    if st.focus {
        r.request_focus();
        st.focus = false;
    }
    let dir = newmap::maps_dir();
    let target = newmap::target(&dir, &st.name);
    let folder = target.parent().map(|d| d.display().to_string()).unwrap_or_default();
    let n = folder.chars().count();
    let folder = if n > 56 { format!("…{}", folder.chars().skip(n - 55).collect::<String>()) } else { folder };
    let file = target.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    ui.label(theme::faint(format!("Файл {file} в папке {folder}"))).on_hover_text(target.display().to_string());

    row_title(ui, "Размер", tight);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tw = (w - 20.0) / 3.0;
        for (k, sz) in SIZES.iter().enumerate() {
            let on = st.size == k;
            if tile(ui, egui::vec2(tw, size_h), on, format!("newmap:size:{}", sz.key), |p, r, on| {
                // the square drawn to scale against the largest
                let full = (size_h - 40.0).min(52.0);
                let side = full * (sz.side / SIZES[2].side).sqrt() as f32;
                let sq = egui::Rect::from_center_size(egui::pos2(r.left() + 18.0 + full / 2.0, r.center().y), egui::vec2(side, side));
                p.rect_filled(sq, 3, if on { ACCENT } else { egui::Color32::from_rgb(96, 100, 92) });
                let x = r.left() + 30.0 + full;
                p.text(egui::pos2(x, r.top() + if tight { 16.0 } else { 22.0 }), egui::Align2::LEFT_CENTER, sz.label, egui::FontId::proportional(18.0), if on { ACCENT } else { TEXT });
                let g = p.layout(sz.about.to_string(), egui::FontId::proportional(12.5), TEXT_DIM, r.right() - x - 8.0);
                p.galley(egui::pos2(x, r.top() + if tight { 28.0 } else { 38.0 }), g, TEXT_DIM);
            }) {
                st.size = k;
            }
        }
    });

    row_title(ui, "Земля", tight);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tw = (w - 50.0) / 6.0;
        for (k, g) in GROUNDS.iter().enumerate() {
            let on = st.ground == k;
            if tile(ui, egui::vec2(tw, ground_h), on, format!("newmap:ground:{}", g.key), |p, r, on| {
                let sw = egui::Rect::from_min_size(r.min + egui::vec2(10.0, 10.0), egui::vec2(r.width() - 20.0, swatch_h));
                p.rect_filled(sw, 5, egui::Color32::from_rgb(g.rgb[0], g.rgb[1], g.rgb[2]));
                p.text(egui::pos2(r.center().x, r.bottom() - 17.0), egui::Align2::CENTER_CENTER, g.label, egui::FontId::proportional(15.0), if on { ACCENT } else { TEXT });
            }) {
                st.ground = k;
            }
        }
    });

    row_title(ui, "Рельеф", tight);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tw = (w - 10.0) / 2.0;
        let rh = if tight { 40.0 } else { 52.0 };
        for (on_image, key, label, about) in [(false, "flat", "Ровная земля", "лепить потом кистью"), (true, "image", "Из картинки высот…", "горы по серой картинке")] {
            if tile(ui, egui::vec2(tw, rh), st.image == on_image, format!("newmap:relief:{key}"), |p, r, on| {
                p.text(egui::pos2(r.left() + 16.0, r.center().y - if tight { 0.0 } else { 8.0 }), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(17.0), if on { ACCENT } else { TEXT });
                if !tight {
                    p.text(egui::pos2(r.left() + 16.0, r.center().y + 12.0), egui::Align2::LEFT_CENTER, about, egui::FontId::proportional(12.5), TEXT_DIM);
                }
            }) {
                st.image = on_image;
            }
        }
    });

    row_title(ui, "Время суток", tight);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let tw = (w - 20.0) / 3.0;
        for (k, t) in TIMES.iter().enumerate() {
            let on = st.time == k;
            if tile(ui, egui::vec2(tw, time_h), on, format!("newmap:time:{}", t.key), |p, r, on| {
                let band = egui::Rect::from_min_size(r.min + egui::vec2(10.0, 10.0), egui::vec2(44.0, r.height() - 20.0));
                let c = egui::Color32::from_rgb(t.rgb[0], t.rgb[1], t.rgb[2]);
                p.rect_filled(band, 5, c);
                p.text(egui::pos2(band.right() + 14.0, r.center().y), egui::Align2::LEFT_CENTER, t.label, egui::FontId::proportional(18.0), if on { ACCENT } else { TEXT });
            }) {
                st.time = k;
            }
        }
    });
    });

    if let Some(e) = &s.new_map_error {
        ui.add_space(8.0);
        ui.colored_label(theme::ERROR, egui::RichText::new(e).size(14.0));
    }
    ui.add_space(if tight { 8.0 } else { 14.0 });
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        let create = ui.add(egui::Button::new(egui::RichText::new("Создать").size(18.0).color(egui::Color32::from_rgb(30, 24, 16))).fill(ACCENT).min_size(egui::vec2(200.0, 46.0)));
        theme::mark(ui.ctx(), "newmap:create", create.rect);
        if create.clicked() || enter {
            actions.push(Action::NewMap(NewMapReq {
                name: st.name.clone(),
                size: Some(SIZES[st.size].key.into()),
                ground: Some(GROUNDS[st.ground].key.into()),
                time: Some(TIMES[st.time].key.into()),
                relief: Some(if st.image { "image" } else { "flat" }.into()),
                ..Default::default()
            }));
        }
        let cancel = ui.add(egui::Button::new(egui::RichText::new("Отмена").size(16.0)).min_size(egui::vec2(120.0, 46.0)));
        theme::mark(ui.ctx(), "newmap:cancel", cancel.rect);
        if cancel.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        let tiles = newmap::Spec::of(&NewMapReq { size: Some(SIZES[st.size].key.into()), ..Default::default() }).map(|s| s.tiles()).unwrap_or(0);
        ui.label(egui::RichText::new(format!("{tiles} участков земли")).size(12.5).color(TEXT_FAINT));
    });
    close
}

pub fn system(mut contexts: EguiContexts, mut s: ResMut<Session>, mut actions: ResMut<Actions>, mut st: Local<NewMapUi>) -> Result {
    if !s.new_map {
        if !st.focus {
            *st = NewMapUi::default();
        }
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut close = false;
    egui::Modal::new(egui::Id::new("new_map")).frame(egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).inner_margin(22).corner_radius(12)).show(&ctx, |ui| {
        close = card(ui, &mut st, &s, &mut actions);
    });
    if close {
        s.new_map = false;
        s.new_map_error = None;
    }
    Ok(())
}
