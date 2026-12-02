//! The «Проём» tool: a shape picked on the card, a drag on a wall's face gives the hole's place and size,
//! and the release cuts it through the wall (`brushes` op `cut_add`).

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, prop, theme};
use crate::actions::{Action, Actions, ToolReq};
use crate::brushes::{BrushReq, Brushes};
use crate::cutout::{self as cut, Frame, Shape};
use crate::editor::{Editor, ViewState};
use crate::scene::{to_bevy, to_source};

#[derive(Default)]
pub struct CutUi {
    pub shape: Shape,
    /// Sides of a round shape as a full circle; 0: as many as its size needs.
    pub sides: u32,
    pub drag: Option<Drag>,
    pub last: Option<String>,
}

#[derive(Clone)]
pub struct Drag {
    brush: u64,
    frame: Frame,
    press: [f64; 2],
    /// The wall's box in (u, v): the hole is kept on it.
    lo: [f64; 2],
    hi: [f64; 2],
    rect: Option<([f64; 2], [f64; 2])>,
    poly: Option<Vec<[f64; 2]>>,
    why: Option<String>,
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn src(v: Vec3) -> [f64; 3] {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}

/// A press on a block's upright face starts a hole there.
fn start(world: &mut World, o: [f64; 3], d: [f64; 3]) {
    let found = {
        let (Some(b), Some(ed)) = (world.get_resource::<Brushes>(), world.get_resource::<Editor>()) else { return };
        b.ray(o, d, &HashSet::new(), false).and_then(|(id, t)| {
            let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
            let text = ed.doc.solid(id)?;
            let solid = crate::brushedit::parse(text)?;
            let (faces, _) = crate::brush::solid_faces(&solid);
            let face = faces.iter().filter(|f| dot(f.normal, d) < 0.0).min_by(|a, b| (dot(a.normal, p) - dot(a.normal, a.verts[0])).abs().total_cmp(&(dot(b.normal, p) - dot(b.normal, b.verts[0])).abs()))?;
            let Some(frame) = cut::frame_of(text, face.normal) else {
                let back = faces.iter().any(|g| dot(g.normal, face.normal) < -0.9999);
                return Some(Err(if face.normal[2].abs() > 1e-4 {
                    "Проём режется сбоку: наведите на отвесную грань блока"
                } else if !back {
                    "Напротив этой грани у блока нет грани вровень — сквозной проём вышел бы косым. Проём насквозь в любой блок прорежет «Строить» → «Проём»; дыру на глубину сделает «Отверстие…»"
                } else {
                    "Этот блок слишком тонок для проёма"
                }));
            };
            let (lo, hi, _) = cut::extent(b, ed, id, &frame)?;
            Some(Ok(Drag { brush: id, frame, press: frame.uv(p), lo, hi, rect: None, poly: None, why: None }))
        })
    };
    let mut u = world.resource_mut::<UiState>();
    match found {
        Some(Ok(d)) => {
            u.cut.drag = Some(d);
            u.cut.last = None;
        }
        Some(Err(e)) => u.cut.last = Some(e.into()),
        None => u.cut.last = Some("Наведите на стену или блок".into()),
    }
}

/// The box a drag from `a` to `b` gives: on the grid, a square for a circle, kept `MARGIN` inside the wall;
/// a bottom near the wall's bottom goes right down to it, as a door.
fn rect_of(d: &Drag, b: [f64; 2], step: f64, shape: Shape) -> ([f64; 2], [f64; 2]) {
    let q = |x: f64| ((x / step).round() * step).round();
    let a = [q(d.press[0]), q(d.press[1])];
    let b = [q(b[0]), q(b[1])];
    let (mut u0, mut u1, mut v0, mut v1) = (a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1]));
    if shape == Shape::Circle {
        let s = (u1 - u0).max(v1 - v0);
        if b[0] >= a[0] { u1 = u0 + s } else { u0 = u1 - s }
        if b[1] >= a[1] { v1 = v0 + s } else { v0 = v1 - s }
    }
    let m = cut::MARGIN;
    u0 = u0.max((d.lo[0] + m).ceil());
    u1 = u1.min((d.hi[0] - m).floor());
    v1 = v1.min((d.hi[1] - m).floor());
    if v0 < d.lo[1] + m {
        v0 = d.lo[1].round();
    }
    if shape == Shape::Circle {
        let s = (u1 - u0).min(v1 - v0);
        if b[0] >= a[0] { u1 = u0 + s } else { u0 = u1 - s }
        if b[1] >= a[1] || v0 == d.lo[1].round() { v1 = v0 + s } else { v0 = v1 - s }
    }
    ([u0, v0], [u1, v1])
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if buttons.just_pressed(MouseButton::Right) && world.resource::<UiState>().cut.drag.is_some() {
        world.resource_mut::<UiState>().cut.drag = None;
        return;
    }
    let Some((_, r)) = ray else { return };
    let (o, d) = (src(r.origin), src(*r.direction));
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        start(world, o, d);
    }
    let Some(mut drag) = world.resource::<UiState>().cut.drag.clone() else { return };
    let (shape, sides) = {
        let u = world.resource::<UiState>();
        (u.cut.shape, u.cut.sides)
    };
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    // where the pointer meets the plane of the face pressed, even off the wall's edge
    let f = drag.frame;
    let dn = dot(f.n, d);
    if dn.abs() > 1e-6 {
        let t = (f.front - dot(f.n, o)) / dn;
        if t > 0.0 {
            let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
            let (lo, hi) = rect_of(&drag, f.uv(p), step, shape);
            drag.rect = Some((lo, hi));
            drag.poly = cut::outline(shape, lo, hi, sides);
            drag.why = if hi[0] - lo[0] < cut::MIN_SIZE || hi[1] - lo[1] < cut::MIN_SIZE {
                Some(format!("тяните дальше: проём от {:.0} ед.", cut::MIN_SIZE))
            } else if drag.poly.is_none() {
                Some("такой формы здесь не выйдет — сделайте проём больше".into())
            } else {
                None
            };
        }
    }
    if buttons.just_released(MouseButton::Left) {
        world.resource_mut::<UiState>().cut.drag = None;
        match (&drag.rect, &drag.poly, &drag.why) {
            (Some((lo, hi)), Some(_), None) => {
                let req = BrushReq {
                    op: "cut_add".into(),
                    brush: Some(drag.brush),
                    normal: Some(f.n),
                    lo: Some(f.at(*lo, f.front)),
                    hi: Some(f.at(*hi, f.front)),
                    shape: Some(shape.code().into()),
                    sides: Some(sides),
                    ..Default::default()
                };
                world.resource_mut::<Actions>().push(Action::Brush(req));
            }
            (_, _, Some(why)) => world.resource_mut::<UiState>().cut.last = Some(format!("Проём не вырезан: {why}")),
            _ => {}
        }
        return;
    }
    world.resource_mut::<UiState>().cut.drag = Some(drag);
}

/// The hole being dragged, outlined on both faces of the wall.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    if u.tool != Tool::Cutout {
        if u.cut.drag.is_some() {
            u.cut.drag = None;
        }
        return;
    }
    let Some(d) = &u.cut.drag else { return };
    let f = d.frame;
    let col = if d.why.is_none() { Color::srgb(0.45, 0.95, 0.55) } else { Color::srgb(1.0, 0.45, 0.35) };
    let at = |q: [f64; 2], w: f64| Vec3::from_array(to_bevy(f.at(q, w)));
    let pts: Vec<[f64; 2]> = match (&d.poly, &d.rect) {
        (Some(p), _) => p.clone(),
        (None, Some((lo, hi))) => vec![*lo, [hi[0], lo[1]], *hi, [lo[0], hi[1]]],
        _ => return,
    };
    for w in [f.front + 0.4, f.back - 0.4] {
        let mut strip: Vec<Vec3> = pts.iter().map(|q| at(*q, w)).collect();
        strip.push(strip[0]);
        g.linestrip(strip, col);
    }
    for q in &pts {
        g.line(at(*q, f.front + 0.4), at(*q, f.back - 0.4), col.with_alpha(0.5));
    }
}

fn metres(u: f64) -> String {
    format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The size by the pointer while dragging, and the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if u.tool != Tool::Cutout {
        return;
    }
    if actions.ui_report.is_object() {
        let d = u.cut.drag.as_ref();
        actions.ui_report["cut"] = serde_json::json!({
            "shape": u.cut.shape.code(), "sides": u.cut.sides, "last": u.cut.last,
            "dragging": d.is_some(), "rect": d.and_then(|d| d.rect), "corners": d.and_then(|d| d.poly.as_ref().map(|p| p.len())), "why": d.and_then(|d| d.why.clone()),
            "brush": d.map(|d| d.brush), "normal": d.map(|d| d.frame.n),
        });
    }
    if u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let zoom = u.zoom.max(0.1);
    let (text, warn) = match u.cut.drag.as_ref().and_then(|d| d.rect.map(|r| (d, r))) {
        Some((d, (lo, hi))) => {
            let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
            let floor = lo[1] - d.lo[1];
            let mut t = format!("{} · {} × {} м · {w:.0} × {h:.0} ед.", u.cut.shape.label(), metres(w), metres(h));
            t += &if floor < 0.5 { "\nдо самого низа".to_string() } else { format!("\nот низа блока {} м", metres(floor)) };
            match &d.why {
                Some(why) => (format!("{t}\n{why}"), true),
                None => (t, false),
            }
        }
        None => (format!("{}: зажмите {{mouse:left}} на блоке и тяните", u.cut.shape.label()), false),
    };
    let at = egui::pos2(c.x / zoom + 18.0, c.y / zoom + 20.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cut_hint")));
    let g = painter.layout_no_wrap(crate::cmds::fill(&text), egui::FontId::proportional(13.0), if warn { theme::WARN } else { theme::TEXT });
    let r = egui::Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(190));
    painter.galley(at, g, theme::TEXT);
}

/// A chip acts on the press itself: egui counts a click only when the button comes up within 0.8 s of its own
/// clock, so one slow frame between press and release on a busy machine would drop it. The release that follows
/// also reports a click, which would toggle a switch back or run a command twice: a pointer click counts only
/// when its press came in the same frame (and so was not taken), a keyboard one always.
pub(crate) fn taken(r: &egui::Response) -> bool {
    let pressed = r.ctx.input(|i| i.pointer.primary_pressed());
    let down_on = r.is_pointer_button_down_on();
    (down_on && pressed) || (r.clicked() && (!r.clicked_by(egui::PointerButton::Primary) || (pressed && !down_on)))
}

/// The tool's card: the shape, the sides of a round one, and the way to cut with a block of one's own.

pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    prop::title(ui, "Проём насквозь");
    prop::row(ui, "Форма", "", |ui| {
        let cells: Vec<prop::Cell> = Shape::ALL.iter().map(|s| prop::Cell::new(s.label(), format!("cut:shape:{}", s.code()))).collect();
        let cur = u.cut.shape;
        if let Some(k) = prop::grid(ui, "cut_shape", &cells, &|i| Shape::ALL[i] == cur) {
            u.cut.shape = Shape::ALL[k];
        }
    });
    let round = u.cut.shape.round();
    prop::row(ui, "Сторон", "На сколько ровных граней разбита кривая. «Само» — по размеру: круг выглядит круглым, а блоков немного", |ui| {
        ui.add_enabled_ui(round, |ui| {
            let sides = [0u32, 8, 12, 16, 24];
            let cells: Vec<prop::Cell> = sides.iter().map(|n| prop::Cell::new(if *n == 0 { "само".to_string() } else { n.to_string() }, format!("cut:sides:{n}"))).collect();
            if let Some(k) = prop::choice(ui, "cut_sides", &cells, sides.iter().position(|n| *n == u.cut.sides)) {
                u.cut.sides = sides[k];
            }
        });
    });
    prop::note(ui, "Зажмите {mouse:left} на стене или любом блоке в одном углу проёма и тяните до другого — он прорежется насквозь. Размер идёт по сетке; Ctrl — без сетки. {mouse:right} — отменить, Esc — хватит.");
    if let Some(e) = &u.cut.last {
        prop::warn(ui, e.as_str());
    }
    prop::buttons(ui, |ui| {
        let b = ui.button("Готово");
        theme::mark(ui.ctx(), "cut:done", b.rect);
        if b.clicked() {
            actions.tool_req = Some(ToolReq::Select);
        }
    });
    prop::section(ui, "Своей формой");
    prop::note(ui, "Поставьте блок нужной формы там, где нужна дыра. В «Выборе» нажмите {mouse:left} по стене или блоку, где нужна дыра, потом Shift + {mouse:left} по блоку формы и нажмите «Вычесть»: он вырежется и пропадёт.");
    prop::buttons(ui, |ui| {
        let b = ui.button("Вычесть").on_hover_text("Из выбранных блоков вырезается красный — меньший или выбранный последним");
        theme::mark(ui.ctx(), "cut:subtract", b.rect);
        if b.clicked() {
            actions.push(Action::Brush(BrushReq { op: "subtract".into(), ..Default::default() }));
        }
    });
}
