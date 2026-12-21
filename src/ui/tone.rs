//! «Яркость и цвет» in the faces card: sliders that give the selected faces a lighter, darker or tinted copy of
//! their material.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy_egui::egui;

use crate::actions::{Action, Actions};
use crate::faces::FaceView;
use crate::tone::{self, ToneReq};
use crate::ui::{prop, theme};
use crate::vfs::Vfs;

/// Drag strokes of these sliders, apart from the numbers of the card.
static STROKE: AtomicU64 = AtomicU64::new(1 << 40);

/// One slider: a change while dragging joins the drag's undo step.
fn slide(ui: &mut egui::Ui, mark: &str, v: &mut i32, range: std::ops::RangeInclusive<i32>, step: i32, suffix: &str) -> Option<Option<u64>> {
    let was = *v;
    let r = prop::slider(ui, &format!("tone:{mark}"), v, range, step as f64, suffix);
    let id = egui::Id::new(("tone_drag", mark));
    if r.drag_started() {
        let s = STROKE.fetch_add(1, Ordering::Relaxed);
        ui.data_mut(|d| d.insert_temp(id, s));
    }
    let stroke = if r.dragged() || r.drag_stopped() { ui.data(|d| d.get_temp::<u64>(id)) } else { None };
    (r.changed() && *v != was).then_some(stroke)
}

pub fn section(ui: &mut egui::Ui, actions: &mut Actions, v: &FaceView, vfs: &Arc<Vfs>) {
    if v.count == 0 && v.brushes == 0 {
        return;
    }
    prop::section(ui, "Яркость и цвет");
    if let Some(m) = &v.material {
        if !tone::tonable(vfs, m) {
            prop::note(ui, "У этого материала нет картинки, которую можно перекрасить.");
            return;
        }
    }
    let now = v.material.as_deref().map(tone::tone_of).unwrap_or_default();
    let mut t = now;
    let mut req: Option<ToneReq> = None;
    let mut ask = |r: ToneReq| req = Some(r);
    if let Some((src, _)) = v.material.as_deref().and_then(tone::split) {
        let short = src.rsplit('/').next().unwrap_or(&src).to_string();
        prop::note(ui, format!("Своя копия материала «{short}»")).on_hover_text(src);
    }
    prop::row(ui, "Темнее — светлее", "Вся картинка темнее или светлее", |ui| {
        if let Some(s) = slide(ui, "light", &mut t.light, tone::LIGHT, tone::STEP, "") {
            ask(ToneReq { op: "set".into(), light: Some(t.light), stroke: s, ..Default::default() });
        }
    });
    prop::row(ui, "Контраст", "Больше — тёмное темнее, светлое светлее", |ui| {
        if let Some(s) = slide(ui, "contrast", &mut t.contrast, tone::CONTRAST, tone::STEP, "") {
            ask(ToneReq { op: "set".into(), contrast: Some(t.contrast), stroke: s, ..Default::default() });
        }
    });
    prop::row(ui, "Насыщенность", "Меньше — ближе к серому, больше — ярче цвета", |ui| {
        if let Some(s) = slide(ui, "saturation", &mut t.saturation, tone::SATURATION, tone::STEP, "") {
            ask(ToneReq { op: "set".into(), saturation: Some(t.saturation), stroke: s, ..Default::default() });
        }
    });
    prop::row(ui, "Оттенок", "Цвет, в который окрасить картинку", |ui| {
        ui.horizontal(|ui| {
            let c = tone::hsv(t.hue as f32, 0.6, 1.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 3.0, egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
            // the hue is kept only with some strength: show the one picked even at none
            let mut hue = if t.tint == 0 { ui.data(|d| d.get_temp::<i32>(egui::Id::new("tone_hue"))).unwrap_or(30) } else { t.hue };
            if let Some(s) = slide(ui, "hue", &mut hue, 0..=345, tone::HUE_STEP, "°") {
                ui.data_mut(|d| d.insert_temp(egui::Id::new("tone_hue"), hue));
                if t.tint > 0 {
                    ask(ToneReq { op: "set".into(), hue: Some(hue), stroke: s, ..Default::default() });
                }
            }
            t.hue = hue;
        });
    });
    prop::row(ui, "Сила оттенка", "0 — без оттенка", |ui| {
        if let Some(s) = slide(ui, "tint", &mut t.tint, tone::TINT, tone::STEP, " %") {
            ask(ToneReq { op: "set".into(), hue: Some(t.hue), tint: Some(t.tint), stroke: s, ..Default::default() });
        }
    });
    let cells = [
        prop::Cell::new("Теплее", "tone:warm").tip("Слегка жёлто-оранжевый оттенок"),
        prop::Cell::new("Холоднее", "tone:cold").tip("Слегка голубой оттенок"),
        prop::Cell::new("Как было", "tone:reset").tip("Вернуть исходный материал без перекраски"),
    ];
    match prop::grid(ui, "tone_presets", &cells, &|_| false) {
        Some(0) => ask(ToneReq { op: "set".into(), hue: Some(30), tint: Some(25), ..Default::default() }),
        Some(1) => ask(ToneReq { op: "set".into(), hue: Some(210), tint: Some(25), ..Default::default() }),
        Some(2) => ask(ToneReq { op: "reset".into(), ..Default::default() }),
        _ => {}
    }
    if let Some(m) = &v.material {
        let b = ui.button("Так везде, где этот материал").on_hover_text("Все грани карты с этим материалом (и с его перекрашенными копиями) станут такими же. Отменяется одним шагом");
        theme::mark(ui.ctx(), "tone:everywhere", b.rect);
        if b.clicked() {
            ask(ToneReq { op: "everywhere".into(), material: Some(m.clone()), light: Some(now.light), contrast: Some(now.contrast), saturation: Some(now.saturation), hue: Some(now.hue), tint: Some(now.tint), ..Default::default() });
        }
    }
    let (n, bytes) = *tone::STATS.lock().unwrap();
    if n > 0 {
        let mb = bytes as f64 / 1_048_576.0;
        let size = if mb < 0.1 { "меньше 0.1".to_string() } else { format!("{mb:.1}") };
        prop::note(ui, format!("Вариантов на карте: {n}, добавят к карте около {size} МБ")).on_hover_text("Редактор сам делает перекрашенные копии текстур и кладёт их в папку своих ресурсов карты; при сборке они упаковываются в карту");
    }
    if let Some(r) = req {
        actions.push(Action::Tone(r));
    }
}
