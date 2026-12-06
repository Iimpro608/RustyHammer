//! «Блок» in the form «Надпись»: the words are typed in the panel, the letters follow the pointer as a ghost
//! on what is under it (a wall, the top of a block, the ground), a click puts them there. The letters
//! themselves are `textblock`.

use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tool, UiState, blockpts, prop, theme};
use crate::actions::{Action, Actions};
use crate::brush::V3;
use crate::polyblock::Frame;
use crate::scene::{to_bevy, to_source};
use crate::textblock::{Align, Font, Mode, Text};

pub struct TextUi {
    pub s: String,
    pub mode: Mode,
    pub font: Font,
    pub h: f64,
    pub d: f64,
    pub gap: f64,
    pub align: Align,
    pub turn: f64,
    pub q: u8,
    /// A paint (`paint:<file>`) for the letters; None: the face's own material.
    pub mat: Option<String>,
    pub back: Option<String>,
    /// The plate under raised letters: margin past them and thickness (units).
    pub pad: f64,
    pub plate: f64,
    /// What a click would make, and the block it would be cut into.
    pub shown: Option<Text>,
    pub host: Option<u64>,
    pub why: Option<String>,
    pub pieces: Option<usize>,
    checked: Option<(String, Option<String>, Option<usize>)>,
}

impl Default for TextUi {
    fn default() -> Self {
        TextUi { s: "ВХОД".into(), mode: Mode::Raised, font: Font::Sans, h: 48.0, d: 4.0, gap: 0.0, align: Align::Center, turn: 0.0, q: 0, mat: None, back: None, pad: 8.0, plate: crate::textblock::PLATE, shown: None, host: None, why: None, pieces: None, checked: None }
    }
}

impl TextUi {
    /// The text placed but not made yet goes; what it says and how it looks stay.
    pub fn drop_held(&mut self) {
        self.shown = None;
        self.host = None;
        self.why = None;
        self.pieces = None;
        self.checked = None;
    }
    /// The text in hand at `frame`, its letters in `mat`.
    fn text(&self, frame: Frame, mat: String) -> Text {
        let plated = self.mode == Mode::Raised && self.back.is_some();
        Text { s: self.s.clone(), mode: self.mode, font: self.font, h: self.h.round(), d: self.d.round(), gap: self.gap, align: self.align, turn: self.turn, q: self.q, frame, mat, back: self.back.clone().filter(|_| self.mode != Mode::Apart), pad: plated.then_some(self.pad.round()), plate: plated.then_some(self.plate.round().max(1.0)), host: None }
    }

    fn check(&mut self, t: &Text) {
        let key = crate::textblock::format(t);
        if self.checked.as_ref().is_none_or(|c| c.0 != key) {
            let sh = crate::textblock::shape(t);
            self.checked = Some((key, sh.as_ref().err().cloned(), sh.ok().map(|s| s.count())));
        }
        let c = self.checked.as_ref().expect("set above");
        (self.why, self.pieces) = (c.1.clone(), c.2);
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// What the pointer is on: the block (if any), its face's outward normal and plane, the point.
fn under(world: &World, ray: Ray3d, hit: (Vec3, Vec3)) -> (Option<u64>, V3, f64, V3) {
    let p = to_source(hit.0).map(f64::from);
    let hn = to_source(hit.1).map(f64::from);
    let ground = (None, hn, dot(hn, p), p);
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return ground };
    let (o, d) = (to_source(ray.origin).map(f64::from), to_source(*ray.direction).map(f64::from));
    let Some((id, t)) = b.ray(o, d, &std::collections::HashSet::new(), false) else { return ground };
    if ((t as f32) - ray.origin.distance(hit.0)).abs() > 2.0 {
        return ground;
    }
    let Some(text) = world.resource::<crate::editor::Editor>().doc.solid(id) else { return ground };
    if crate::brushedit::has_disp(text) {
        return ground;
    }
    let off = |pl: &(V3, f64)| (dot(pl.0, p) - pl.1).abs();
    match crate::brushedit::side_kvs(text).iter().filter_map(|kv| crate::polyblock::side_plane(kv)).filter(|(n, _)| dot(*n, hn) > 0.98).min_by(|a, b| off(a).total_cmp(&off(b))) {
        Some((n, dd)) => (Some(id), n, dd, p),
        None => ground,
    }
}

fn face_material(world: &World, id: u64, n: V3, d: f64) -> Option<String> {
    let text = world.resource::<crate::editor::Editor>().doc.solid(id)?;
    crate::brushedit::side_kvs(text)
        .iter()
        .find(|kv| crate::polyblock::side_plane(kv).is_some_and(|(m, e)| dot(m, n) > 0.9999 && (e - d).abs() < 0.5))
        .and_then(|kv| kv.iter().find(|(k, _)| k == "material").map(|(_, v)| v.clone()))
        .filter(|m| !m.to_ascii_uppercase().starts_with("TOOLS/"))
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, hit: Option<(Vec3, Vec3)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    let step = blockpts::step(world, ctrl);
    let (Some(r), Some(h)) = (ray.filter(|_| !over_ui), hit) else {
        let mut u = world.resource_mut::<UiState>();
        (u.text.shown, u.text.host, u.text.why, u.text.pieces) = (None, None, None, None);
        return;
    };
    let (id, n, dist, p) = under(world, r.1, h);
    let mode = world.resource::<UiState>().text.mode;
    let mut why: Option<String> = None;
    let frame = if mode == Mode::Apart {
        if n[2] < 0.7 {
            why = Some("Отдельные буквы ставятся на пол, землю или верх блока — для стены возьмите «Выпуклый» или «Вырезанный»".into());
        }
        // the letters stand up facing the camera, on the point under the pointer
        let o = to_source(r.1.origin).map(f64::from);
        let mut toward = [o[0] - p[0], o[1] - p[1], 0.0];
        let l = toward[0].hypot(toward[1]);
        toward = if l < 1e-6 { [0.0, -1.0, 0.0] } else { [toward[0] / l, toward[1] / l, 0.0] };
        // the nearest of the eight level directions, so the letters keep whole corners
        let a = (toward[1].atan2(toward[0]) / std::f64::consts::FRAC_PI_4).round() * std::f64::consts::FRAC_PI_4;
        let nn = [a.cos(), a.sin(), 0.0].map(|x| if x.abs() < 1e-9 { 0.0 } else { x });
        let at = [(p[0] / step).round() * step, (p[1] / step).round() * step, p[2].round()];
        Frame { o: at, ..Frame::on_face(nn, dot(nn, at)) }
    } else {
        let f = Frame::on_face(n, dist);
        let l = f.local(p);
        Frame { o: f.at([(l[0] / step).round() * step, (l[1] / step).round() * step], 0.0), ..f }
    };
    let mat = {
        let u = world.resource::<UiState>();
        u.text.mat.clone()
    }
    .or_else(|| id.and_then(|i| face_material(world, i, n, dist)))
    .unwrap_or_else(|| world.resource::<UiState>().block_material.clone());
    let mut t = world.resource::<UiState>().text.text(frame, mat);
    let host = if mode == Mode::Cut {
        match id.and_then(|i| world.resource::<crate::editor::Editor>().doc.solid(i).map(String::from)) {
            Some(text) => {
                if let Err(e) = crate::textblock::on_host(&mut t, &text) {
                    why = why.or(Some(e));
                }
                id
            }
            None => {
                why = why.or(Some("Вырезать можно только в блоке — наведите на его грань".into()));
                None
            }
        }
    } else {
        None
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.text.check(&t);
        if why.is_some() {
            u.text.why = why;
        }
        u.text.shown = Some(t.clone());
        u.text.host = host;
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let why = world.resource::<UiState>().text.why.clone();
    if let Some(w) = why {
        world.resource_mut::<UiState>().round.refused = Some((format!("Надпись: {w}"), Instant::now()));
        return;
    }
    world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "lettering".into(), txt: Some(crate::textblock::format(&t)), brush: host, ..Default::default() }));
}

fn v3(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

/// The letters a click would make, drawn as lines.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    if !(u.tool == Tool::Block && u.block_shape == "text") {
        if u.text.shown.is_some() {
            u.text.shown = None;
        }
        return;
    }
    let Some(t) = u.text.shown.as_ref() else { return };
    let col = if u.text.why.is_none() { Color::srgb(0.45, 0.95, 0.55) } else { Color::srgb(1.0, 0.45, 0.35) };
    let n = t.frame.n;
    let off = |p: V3| [p[0] + n[0] * 0.5, p[1] + n[1] * 0.5, p[2] + n[2] * 0.5];
    for (a, b) in crate::textblock::ghost(t) {
        g.line(v3(off(a)), v3(off(b)), col.with_alpha(0.85));
    }
}

pub fn report(u: Res<UiState>, mut actions: ResMut<Actions>) {
    if !(u.tool == Tool::Block && u.block_shape == "text") || !actions.ui_report.is_object() {
        return;
    }
    let s = &u.text;
    actions.ui_report["text"] = serde_json::json!({
        "s": s.s, "mode": s.mode.code(), "font": s.font.code(), "h": s.h, "d": s.d, "gap": s.gap, "align": s.align.code(), "turn": s.turn, "q": s.q,
        "mat": s.mat, "back": s.back, "shown": s.shown.as_ref().map(crate::textblock::format), "why": s.why, "pieces": s.pieces, "host": s.host,
        "normal": s.shown.as_ref().map(|t| t.frame.n), "origin": s.shown.as_ref().map(|t| t.frame.o),
    });
}

/// The panel of «Надпись».
pub fn panel(ui: &mut egui::Ui, u: &mut UiState) {
    prop::note(ui, "Напишите текст, наведите мышь на стену, пол или блок — буквы покажутся там. {mouse:left} — поставить. Потом надпись можно выбрать и поправить на карточке.");
    let r = ui.add(egui::TextEdit::singleline(&mut u.text.s).desired_width(f32::INFINITY).char_limit(crate::textblock::MAX_CHARS).hint_text("Текст надписи"));
    theme::mark(ui.ctx(), "block:text", r.rect);
    ui.horizontal_wrapped(|ui| {
        for m in Mode::ALL {
            let b = ui.selectable_label(u.text.mode == m, m.name()).on_hover_text(m.tip());
            theme::mark(ui.ctx(), format!("block:text_mode:{}", m.code()), b.rect);
            if b.clicked() {
                u.text.mode = m;
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim("Шрифт"));
        for f in Font::ALL {
            let b = ui.selectable_label(u.text.font == f, f.name());
            theme::mark(ui.ctx(), format!("block:text_font:{}", f.code()), b.rect);
            if b.clicked() {
                u.text.font = f;
            }
        }
    });
    prop::row(ui, "Высота букв", "Высота заглавной буквы", |ui| {
        prop::field(ui, "block:text_h", &mut u.text.h, crate::textblock::MIN_H..=crate::textblock::MAX_H, 1.0, prop::Unit::Metres, true);
    });
    let (name, tip) = match u.text.mode {
        Mode::Raised => ("Выступ", "Насколько буквы выступят из грани"),
        Mode::Cut => ("Глубина", "Насколько буквы уйдут в блок; на всю его толщину — насквозь, как трафарет"),
        Mode::Apart => ("Толщина", "Толщина стоящих букв"),
    };
    prop::row(ui, name, tip, |ui| {
        prop::field(ui, "block:text_d", &mut u.text.d, crate::textblock::MIN_D..=crate::textblock::MAX_D, 0.5, prop::Unit::Metres, true);
    });
    prop::row(ui, "Между буквами", "Сколько места добавить между буквами, в долях высоты букв", |ui| {
        prop::field(ui, "block:text_gap", &mut u.text.gap, 0.0..=200.0, 0.5, prop::Unit::Plain(" %", 0), false);
    });
    prop::row(ui, "Поворот", "Наклон строки, против часовой стрелки", |ui| {
        prop::field(ui, "block:text_turn", &mut u.text.turn, -360.0..=360.0, 1.0, prop::Unit::Degrees, false);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim("Ровнять"));
        for a in Align::ALL {
            let b = ui.selectable_label(u.text.align == a, a.name());
            theme::mark(ui.ctx(), format!("block:text_align:{}", a.code()), b.rect);
            if b.clicked() {
                u.text.align = a;
            }
        }
    });
    ui.label(theme::dim(if u.text.mode == Mode::Cut { "Цвет внутри букв" } else { "Цвет букв" }));
    if let Some(m) = crate::brushes::paint_row(ui, "block:text_mat", u.text.mat.as_deref(), Some("как у грани")) {
        u.text.mat = m;
    }
    if u.text.mode != Mode::Apart {
        ui.label(theme::dim(if u.text.mode == Mode::Cut { "Фон — грань вокруг букв" } else { "Фон — табличка под буквами" }));
        let none = if u.text.mode == Mode::Cut { "как у блока" } else { "без таблички" };
        if let Some(b) = crate::brushes::paint_row(ui, "block:text_back", u.text.back.as_deref(), Some(none)) {
            u.text.back = b;
        }
        if u.text.mode == Mode::Raised && u.text.back.is_some() {
            prop::row(ui, "Поля таблички", "Насколько табличка шире букв с каждой стороны", |ui| {
                prop::field(ui, "block:text_pad", &mut u.text.pad, 0.0..=crate::textblock::MAX_PAD, 0.5, prop::Unit::Metres, false);
            });
            prop::row(ui, "Толщина таблички", "Насколько табличка выступает из грани; буквы стоят на ней", |ui| {
                prop::field(ui, "block:text_plate", &mut u.text.plate, 1.0..=crate::textblock::MAX_PLATE, 0.5, prop::Unit::Metres, false);
            });
        }
    }
    let sample = u.text.shown.clone().unwrap_or_else(|| u.text.text(Frame::on_face([0.0, -1.0, 0.0], 0.0), "X".into()));
    // the sample has no block to be cut into: its count is the raised one
    let sample = if sample.mode == Mode::Cut && sample.host.is_none() { Text { mode: Mode::Raised, ..sample } } else { sample };
    if crate::brushes::text_count(ui, "block:text_pieces", &sample) {
        u.text.q += 1;
    }
    if u.text.q > 0 {
        let b = ui.small_button("Изгибы как в шрифте").on_hover_text("Вернуть буквам плавные изгибы — блоков станет больше");
        theme::mark(ui.ctx(), "block:text_finer", b.rect);
        if b.clicked() {
            u.text.q = 0;
        }
    }
}

/// The word under the pointer for `lift`'s hint line.
pub fn hint(u: &UiState) -> String {
    match u.text.mode {
        Mode::Raised => crate::cmds::fill("{mouse:left} по стене, полу или блоку — там встанет надпись. Esc — хватит"),
        Mode::Cut => crate::cmds::fill("{mouse:left} по грани блока — буквы вырежутся в нём. Esc — хватит"),
        Mode::Apart => crate::cmds::fill("{mouse:left} по полу или верху блока — там встанут буквы, лицом к вам. Esc — хватит"),
    }
}
