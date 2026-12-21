//! «Блок» in the form «Фигуры»: a gallery of ready shapes, and the drag that puts one down. The drag goes
//! from corner to corner of the shape's footprint, on the ground or on a wall or slope (the plane is taken
//! from the face under the press, as «По точкам» takes it); Alt sets the height as for any new block. The
//! shape itself is `figure`.

use std::collections::HashMap;
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tool, UiState, blockpts, prop, theme};
use crate::actions::{Action, Actions};
use crate::brush::V3;
use crate::figure::{Fig, Kind};
use crate::polyblock::Frame;
use crate::scene::{to_bevy, to_source};

pub struct Drag {
    /// The face the footprint is drawn on; None on the ground.
    plane: Option<Frame>,
    start: V3,
}

pub struct FigUi {
    pub kind: Kind,
    /// Each shape's numbers as last set, so going back to a shape finds them as they were.
    nums: HashMap<Kind, (u32, f64, f64)>,
    pub drag: Option<Drag>,
    /// What letting the button go would make.
    pub shown: Option<Fig>,
    pub why: Option<String>,
    pub pieces: Option<usize>,
    /// The wall under the pointer before the press.
    pub face: Option<Frame>,
    /// Alt set the height during this drag: a ball then keeps it instead of being as high as it is wide.
    alt: bool,
    checked: Option<(String, Option<String>, Option<usize>)>,
}

impl Default for FigUi {
    fn default() -> Self {
        FigUi { kind: Kind::Tri, nums: HashMap::new(), drag: None, shown: None, why: None, pieces: None, face: None, alt: false, checked: None }
    }
}

impl FigUi {
    /// The figure being dragged out and its preview go; the kind and its numbers stay.
    pub fn drop_held(&mut self) {
        self.drag = None;
        self.shown = None;
        self.why = None;
        self.pieces = None;
        self.face = None;
        self.checked = None;
    }
    /// The shape with this card's numbers on a footprint.
    fn dressed(&self, mut f: Fig) -> Fig {
        if let Some((n, a, b)) = self.nums.get(&f.kind) {
            (f.n, f.a, f.b) = (*n, *a, *b);
        }
        f
    }

    /// A number of the shape in hand, as the panel shows it.
    pub fn num(&self, key: char) -> f64 {
        let first = Fig::new(self.kind, Frame::FLOOR, 256.0, 256.0, 128.0);
        self.dressed(first).get(key)
    }

    pub fn set_num(&mut self, key: char, v: f64) {
        let mut f = self.dressed(Fig::new(self.kind, Frame::FLOOR, 256.0, 256.0, 128.0));
        f.set(key, v);
        self.nums.insert(self.kind, (f.n, f.a, f.b));
    }

    fn check(&mut self, f: &Fig) {
        let key = crate::figure::format(f);
        if self.checked.as_ref().is_none_or(|c| c.0 != key) {
            self.checked = Some((key, f.why_not(), f.pieces()));
        }
        let c = self.checked.as_ref().expect("set above");
        (self.why, self.pieces) = (c.1.clone(), c.2);
    }

    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// The face the figure goes on (the one the drag began on, else the one under the pointer; None on the
    /// ground) and where the drag began.
    pub fn plane_now(&self) -> (Option<Frame>, Option<V3>) {
        match &self.drag {
            Some(d) => (d.plane, Some(d.start)),
            None => (self.face, None),
        }
    }
}

/// Esc: a height being set by Alt goes back; else the drag is given up. Returns whether Esc was taken.
pub fn escape(u: &mut UiState) -> bool {
    if u.lift.holding() {
        if let Some(h) = u.lift.cancel() {
            u.block_height = h;
        }
        return true;
    }
    if u.fig.drag.take().is_some() {
        u.fig.shown = None;
        u.fig.why = None;
        return true;
    }
    false
}

fn snapped(p: V3, step: f64) -> V3 {
    [(p[0] / step).round() * step, (p[1] / step).round() * step, p[2].round()]
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, hit: Option<(Vec3, Vec3)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    let step = blockpts::step(world, ctrl);
    let press = buttons.just_pressed(MouseButton::Left) && !over_ui;
    if world.resource::<UiState>().fig.drag.is_none() {
        let face = match (ray, hit) {
            (Some(r), Some(h)) if !over_ui => blockpts::face_under(world, r.1, h),
            _ => None,
        };
        let mut u = world.resource_mut::<UiState>();
        u.fig.face = face;
        u.fig.shown = None;
        u.fig.why = None;
        if !press {
            return;
        }
        let here = match face {
            Some(f) => ray.and_then(|r| blockpts::on_plane(r.1, &f, 0.0, step)).map(|l| f.at(l, 0.0)),
            None => hit.map(|(g, _)| snapped(to_source(g).map(f64::from), step)),
        };
        let Some(start) = here else {
            drop(u);
            world.resource_mut::<Actions>().last_ui = Some("Фигура: начните на земле, на верху блока или на стене".into());
            return;
        };
        u.fig.drag = Some(Drag { plane: face, start });
        u.fig.alt = false;
        u.round.refused = None;
        return;
    }
    let holding = world.resource::<UiState>().lift.holding();
    let height = world.resource::<UiState>().block_height as f64;
    let (plane, start) = {
        let d = world.resource::<UiState>().fig.drag.as_ref().map(|d| (d.plane, d.start)).expect("checked above");
        d
    };
    let mut shown = world.resource::<UiState>().fig.shown;
    if holding {
        world.resource_mut::<UiState>().fig.alt = true;
        // the footprint stays, only the height follows the mouse
        if let Some(f) = shown.as_mut() {
            if f.up {
                f.d = height;
            } else {
                f.h = height;
            }
        }
    } else {
        let kind = world.resource::<UiState>().fig.kind;
        shown = match plane {
            Some(f) => ray.and_then(|r| blockpts::on_plane(r.1, &f, 0.0, step)).map(|b| {
                let a = f.local(start);
                Fig::on_face(kind, &f, [a[0], a[1]], b, height)
            }),
            None => ray.and_then(|r| {
                // the far corner on the level of the first, wherever the pointer meets the ground beyond
                let (o, d) = (to_source(r.1.origin).map(f64::from), to_source(*r.1.direction).map(f64::from));
                let t = (start[2] - o[2]) / d[2];
                (d[2].abs() > 1e-3 && t > 0.0 && t < 60000.0).then(|| snapped([o[0] + d[0] * t, o[1] + d[1] * t, start[2]], step))
            }).map(|b| Fig::on_ground(kind, start, b, height)),
        }
        .map(|f| world.resource::<UiState>().fig.dressed(f))
        .filter(|f| f.w >= 1.0 && f.d >= 1.0);
        let alt = world.resource::<UiState>().fig.alt;
        if let Some(f) = shown.as_mut() {
            // a ball is first as high as it is wide
            if f.kind == Kind::Ball && !alt {
                f.h = f.w.min(f.d).round();
            }
        }
    }
    {
        let mut u = world.resource_mut::<UiState>();
        u.fig.shown = shown;
        match shown {
            Some(f) => u.fig.check(&f),
            None => (u.fig.why, u.fig.pieces) = (None, None),
        }
        if holding {
            u.lift.line = shown.map(|f| {
                let (a, b) = if f.up { (f.frame.at([f.w / 2.0, 0.0], f.h / 2.0), f.frame.at([f.w / 2.0, f.d], f.h / 2.0)) } else { (f.frame.at([f.w / 2.0, f.d / 2.0], 0.0), f.frame.at([f.w / 2.0, f.d / 2.0], f.h)) };
                (Vec3::from_array(to_bevy(a)), Vec3::from_array(to_bevy(b)))
            });
        }
    }
    if !buttons.just_released(MouseButton::Left) {
        return;
    }
    let (shown, why, material) = {
        let mut u = world.resource_mut::<UiState>();
        u.fig.drag = None;
        let s = u.fig.shown.take();
        (s, u.fig.why.take(), u.block_material.clone())
    };
    let Some(f) = shown.filter(|f| f.w >= crate::figure::MIN_SIDE && f.d >= crate::figure::MIN_SIDE) else {
        world.resource_mut::<Actions>().last_ui = Some(format!("Фигура: тяните дальше — она уже {} ед.", crate::figure::MIN_SIDE));
        return;
    };
    if let Some(w) = why {
        world.resource_mut::<UiState>().round.refused = Some((format!("{}: {w}", f.kind.name()), Instant::now()));
        return;
    }
    world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "figure".into(), fig: Some(crate::figure::format(&f)), material: Some(material), ..Default::default() }));
}

fn v3(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

/// The shape the drag would make, drawn as lines.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    if !(u.tool == Tool::Block && u.block_shape == "figure") {
        if u.fig.busy() {
            u.fig.drag = None;
            u.fig.shown = None;
        }
        return;
    }
    let Some(f) = u.fig.shown else { return };
    let col = if u.fig.why.is_none() { Color::srgb(0.45, 0.95, 0.55) } else { Color::srgb(1.0, 0.45, 0.35) };
    // a little off the face it is drawn on, so the lines are not hidden in it
    let n = f.frame.n;
    let off = |p: V3| [p[0] + n[0] * 0.5, p[1] + n[1] * 0.5, p[2] + n[2] * 0.5];
    for (a, b) in f.ghost() {
        g.line(v3(off(a)), v3(off(b)), col.with_alpha(0.85));
    }
}

/// The state for the control port.
pub fn report(u: Res<UiState>, mut actions: ResMut<Actions>) {
    if !(u.tool == Tool::Block && u.block_shape == "figure") || !actions.ui_report.is_object() {
        return;
    }
    let s = &u.fig;
    actions.ui_report["figure"] = serde_json::json!({
        "kind": s.kind.code(), "n": s.num('n'), "a": s.num('a'), "b": s.num('b'), "dragging": s.drag.is_some(),
        "shown": s.shown.map(|f| crate::figure::format(&f)), "why": s.why, "pieces": s.pieces, "face": s.face.map(|f| f.n),
    });
}

/// A small picture of a shape drawn from its own outline: a flat one as seen square to its plane, a solid
/// one from the side and a little above.
pub fn paint_shape(p: &egui::Painter, r: egui::Rect, f: &Fig, col: egui::Color32) {
    let lines: Vec<([f64; 2], [f64; 2])> = if f.kind.flat() {
        let Ok(o) = f.outline() else { return };
        (0..o.len()).map(|i| (o[i], o[(i + 1) % o.len()])).collect()
    } else {
        // the shape about its own frame, seen from the front and above
        let fr = f.frame;
        f.ghost().into_iter().map(|(a, b)| {
            let q = |x: V3| { let l = fr.local(x); [l[0] + 0.35 * l[1], l[2] + 0.35 * l[1]] };
            (q(a), q(b))
        }).collect()
    };
    let (lo, hi) = lines.iter().flat_map(|l| [l.0, l.1]).fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), q| ([l[0].min(q[0]), l[1].min(q[1])], [h[0].max(q[0]), h[1].max(q[1])]));
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-6);
    let s = (r.width().min(r.height()) as f64 - 8.0) / span;
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let at = |q: [f64; 2]| egui::pos2(r.center().x + ((q[0] - c[0]) * s) as f32, r.center().y - ((q[1] - c[1]) * s) as f32);
    let stroke = egui::Stroke::new(1.4, col);
    for (a, b) in lines {
        p.line_segment([at(a), at(b)], stroke);
    }
}

/// A picture of each shape of the gallery, on a footprint as wide as it is deep.
pub fn sample(kind: Kind) -> Fig {
    let mut f = Fig::new(kind, Frame::FLOOR, 100.0, 100.0, if kind.flat() { 40.0 } else { 90.0 });
    if kind == Kind::Arrow {
        f.d = 70.0;
    }
    f
}

/// The gallery: a tile for each shape with its picture and name; returns the shape clicked.
pub fn gallery(ui: &mut egui::Ui, prefix: &str, cur: Option<Kind>, pics: &dyn Fn(Kind) -> Fig) -> Option<Kind> {
    let room = ui.available_width();
    let cols = ((room + 4.0) / 62.0).floor().clamp(3.0, 6.0) as usize;
    let w = (room - 4.0 * (cols as f32 - 1.0)) / cols as f32;
    let mut out = None;
    egui::Grid::new(("fig_gallery", prefix)).spacing([4.0, 4.0]).show(ui, |ui| {
        for (i, k) in Kind::ALL.into_iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(w, w * 0.9), egui::Sense::click());
            let on = cur == Some(k);
            let p = ui.painter();
            let bg = if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::BG };
            let edge = if on { theme::ACCENT.gamma_multiply(0.8) } else { theme::LINE };
            p.rect(r, 4, bg, egui::Stroke::new(1.0, edge), egui::StrokeKind::Inside);
            let pic = egui::Rect::from_min_max(r.min + egui::vec2(4.0, 3.0), egui::pos2(r.max.x - 4.0, r.max.y - 15.0));
            paint_shape(p, pic, &pics(k), if on { theme::ACCENT } else { egui::Color32::from_gray(205) });
            let name = k.name();
            p.text(egui::pos2(r.center().x, r.max.y - 8.0), egui::Align2::CENTER_CENTER, if w < 80.0 { k.short() } else { name }, egui::FontId::proportional(10.5), if on { theme::TEXT } else { theme::TEXT_DIM });
            theme::mark(ui.ctx(), format!("{prefix}:{}", k.code()), r);
            let resp = resp.on_hover_text(name);
            if resp.clicked() {
                out = Some(k);
            }
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
    out
}

/// The panel of «Фигуры»: the gallery, the numbers of the shape in hand and the height.
pub fn panel(ui: &mut egui::Ui, u: &mut UiState) {
    prop::note(ui, "Выберите фигуру, {mouse:drag} от угла до угла — по земле или по стене ляжет её основание. Чтобы задать высоту, зажмите Alt и ведите мышь вверх или вниз. Потом фигуру можно выбрать и поменять её числа на карточке.");
    let fu = &u.fig;
    let picked = gallery(ui, "block:fig", Some(fu.kind), &|k| fu.dressed(sample(k)));
    if let Some(k) = picked {
        u.fig.kind = k;
    }
    let kind = u.fig.kind;
    for x in kind.nums() {
        let mut v = u.fig.num(x.key);
        let r = prop::row(ui, x.label, x.tip, |ui| {
            prop::field(ui, &format!("block:fig_{}", x.key), &mut v, x.lo..=x.hi, if x.key == 'n' { 0.1 } else { 0.5 }, prop::Unit::Plain(x.unit, 0), false)
        });
        if r.changed() {
            u.fig.set_num(x.key, v);
        }
    }
    let wall = u.fig.face.is_some() || u.fig.drag.as_ref().is_some_and(|d| d.plane.is_some());
    let (name, tip) = match kind {
        Kind::Arch if !wall => ("Высота", "Высота арки; толщина — ширина того, что вы протянули поперёк"),
        _ if wall => ("Толщина", "Насколько фигура выйдет из стены"),
        Kind::Ball => ("Высота", "Сначала шар высотой в свою ширину; зажмите Alt во время протягивания, чтобы задать свою"),
        _ => ("Высота", "Высота фигуры"),
    };
    prop::row(ui, name, tip, |ui| {
        prop::field(ui, "block:height", &mut u.block_height, 1.0..=4096.0, 1.0, prop::Unit::Metres, false);
    });
    match (&u.fig.shown, u.fig.pieces) {
        (Some(_), Some(n)) => {
            let l = ui.label(theme::dim(format!("Выйдет {}", crate::names::count(n, "блок", "блока", "блоков"))));
            theme::mark(ui.ctx(), "block:fig_pieces", l.rect);
        }
        _ => {
            if let Some(n) = u.fig.dressed(sample(kind)).pieces() {
                let l = ui.label(theme::faint(format!("Из {}", crate::names::count(n, "блока", "блоков", "блоков"))));
                theme::mark(ui.ctx(), "block:fig_pieces", l.rect);
            }
        }
    }
    if kind.flat() {
        prop::note(ui, "Углы фигуры потом можно тянуть кнопкой «Править углы» на карточке — но тогда она станет обычным блоком по контуру и её числа уйдут.");
    }
}

/// The words by the pointer are said by `lift`; this keeps them right for a shape drawn on a wall.
pub fn on_wall(u: &UiState) -> bool {
    u.fig.drag.as_ref().map_or(u.fig.face.is_some(), |d| d.plane.is_some())
}
