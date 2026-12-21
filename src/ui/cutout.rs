//! The «Проём» tool: a shape picked on the card, a drag on a wall's face gives the hole's place and size.
//! The hole let go of waits on the wall: moved from inside, sized by its sides and corners, until «Вырезать»,
//! Enter or «Готово» cuts it through the wall (`brushes` op `cut_add`).

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::shapecut::Hot;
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
    /// The hole let go of and not cut yet.
    pub placed: Option<Drag>,
    pub hot: Option<Hot>,
    grab: Option<Grab>,
    pub enter: bool,
    leave: bool,
    /// Screen point (window pixels) beside the waiting hole where its «Вырезать» / «Заново» bar goes.
    pub bar_at: Option<Vec2>,
    pub last: Option<String>,
}

impl CutUi {
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.placed.is_some()
    }

    pub fn drop_hole(&mut self) {
        self.drag = None;
        self.placed = None;
        self.hot = None;
        self.grab = None;
        self.bar_at = None;
        self.enter = false;
        self.leave = false;
    }

    /// Asks for the waiting hole to be cut on the next frame; `leave` also ends the tool once it is cut.
    pub fn ask(&mut self, leave: bool) {
        self.enter = true;
        self.leave = leave;
    }

    /// The cut of the waiting hole; the reason while it cannot be cut.
    fn request(&self) -> Result<Option<BrushReq>, String> {
        let Some(d) = &self.placed else { return Ok(None) };
        if self.grab.is_some() {
            return Err("сначала закончите перетаскивание".into());
        }
        let (Some((lo, hi)), Some(_), None) = (&d.rect, &d.poly, &d.why) else {
            return Err(d.why.clone().unwrap_or_else(|| "такой формы здесь не выйдет".into()));
        };
        let f = d.frame;
        let req = BrushReq {
            op: "cut_add".into(),
            brush: Some(d.brush),
            normal: Some(f.n),
            lo: Some(f.at(*lo, f.front)),
            hi: Some(f.at(*hi, f.front)),
            shape: Some(self.shape.code().into()),
            sides: Some(self.sides),
            ..Default::default()
        };
        Ok(Some(req))
    }

    /// What is being dragged or waits on the wall goes (another map tab taken); its shape and sides stay.
    pub fn drop_held(&mut self) {
        self.drop_hole();
    }
}

/// The waiting hole cut when asked: tried on the wall first, so a cut the wall refuses (another opening in the
/// way, too close to its edge) keeps the hole where it is, with the reason.
fn cut_asked(world: &mut World) {
    let (req, leave) = {
        let mut u = world.resource_mut::<UiState>();
        if !std::mem::take(&mut u.cut.enter) {
            return;
        }
        (u.cut.request(), std::mem::take(&mut u.cut.leave))
    };
    let tried = req.and_then(|r| {
        let Some(r) = r else { return Ok(None) };
        let (Some(id), Some(n), Some(lo), Some(hi)) = (r.brush, r.normal, r.lo, r.hi) else { return Ok(None) };
        let shape = world.resource::<UiState>().cut.shape;
        let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
        cut::plan_add(b, ed, id, n, lo, hi, shape, r.sides.unwrap_or(0)).map(|_| Some(r))
    });
    match tried {
        Ok(r) => {
            if let Some(r) = r {
                world.resource_mut::<Actions>().push(Action::Brush(r));
            }
            world.resource_mut::<UiState>().cut.drop_hole();
            if leave {
                world.resource_mut::<Actions>().tool_req = Some(ToolReq::Select);
            }
        }
        Err(why) => world.resource_mut::<UiState>().cut.last = Some(format!("Проём не вырезан: {why}")),
    }
}

/// A side or corner of the waiting hole taken with the mouse.
#[derive(Clone)]
struct Grab {
    hot: Hot,
    from: [f64; 2],
    lo: [f64; 2],
    hi: [f64; 2],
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

/// The grid on the face a hole is drawn on, its lines through the wall's own (u, v) zero, and the corner the
/// pointer pulls; the hole's size is said by the pointer. A wall at a slant has no straight grid of its own.
pub(crate) fn guide(world: &World, lk: &super::workgrid::Look) -> Option<super::workgrid::Guide> {
    use super::workgrid::{Frame3, Guide};
    let u = world.get_resource::<UiState>()?;
    if u.tool != super::Tool::Cutout {
        return None;
    }
    let d = u.cut.drag.as_ref()?;
    let fr = d.frame;
    if dot(fr.n, fr.t).abs() > 1e-6 {
        return None;
    }
    let f = Frame3 { o: fr.at([0.0, 0.0], fr.front), u: fr.t, v: [0.0, 0.0, 1.0], n: fr.n };
    let v = world.resource::<ViewState>();
    let step = if v.snap && !lk.ctrl { (v.grid as f64).max(1.0) } else { 1.0 };
    let (lo, hi) = d.rect?;
    let far = |k: usize| if (d.press[k] - lo[k]).abs() < (d.press[k] - hi[k]).abs() { hi[k] } else { lo[k] };
    let at = fr.at([far(0), far(1)], fr.front);
    let mut g = Guide::new(f, vec![fr.at(lo, fr.front), fr.at(hi, fr.front)], step);
    g.free = step <= 1.0;
    g.mark = Some(at);
    Some(g)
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
    keep(d, [u0, v0], [u1, v1], shape, [b[0] >= a[0], b[1] >= a[1]])
}

/// `lo`..`hi` kept `MARGIN` inside the wall, a bottom near the wall's bottom taken right down to it. A circle
/// stays square: on an axis marked in `up` it keeps its low end, else its high end.
fn keep(d: &Drag, lo: [f64; 2], hi: [f64; 2], shape: Shape, up: [bool; 2]) -> ([f64; 2], [f64; 2]) {
    let (mut u0, mut v0, mut u1, mut v1) = (lo[0], lo[1], hi[0], hi[1]);
    let m = cut::MARGIN;
    u0 = u0.max((d.lo[0] + m).ceil());
    u1 = u1.min((d.hi[0] - m).floor());
    v1 = v1.min((d.hi[1] - m).floor());
    if v0 < d.lo[1] + m {
        v0 = d.lo[1].round();
    }
    if shape == Shape::Circle {
        let s = (u1 - u0).min(v1 - v0);
        if up[0] { u1 = u0 + s } else { u0 = u1 - s }
        if up[1] || v0 == d.lo[1].round() { v1 = v0 + s } else { v0 = v1 - s }
    }
    ([u0, v0], [u1, v1])
}

/// The hole `lo`..`hi` on the drag: its outline, and what is wrong with it if anything.
fn judge(d: &mut Drag, lo: [f64; 2], hi: [f64; 2], shape: Shape, sides: u32) {
    d.rect = Some((lo, hi));
    d.poly = cut::outline(shape, lo, hi, sides);
    d.why = if hi[0] - lo[0] < cut::MIN_SIZE || hi[1] - lo[1] < cut::MIN_SIZE {
        Some(format!("проём от {:.0} ед. — сделайте больше", cut::MIN_SIZE))
    } else if d.poly.is_none() {
        Some("такой формы здесь не выйдет — сделайте проём больше".into())
    } else {
        None
    };
}

/// Where the pointer meets the plane of the face pressed, even off the wall's edge.
fn on_face(f: &Frame, o: [f64; 3], d: [f64; 3]) -> Option<[f64; 2]> {
    let dn = dot(f.n, d);
    if dn.abs() < 1e-6 {
        return None;
    }
    let t = (f.front - dot(f.n, o)) / dn;
    (t > 0.0).then(|| f.uv([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]))
}

fn corners(lo: [f64; 2], hi: [f64; 2]) -> [[f64; 2]; 4] {
    [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if super::flyhold::cancels(world) && world.resource::<UiState>().cut.busy() {
        world.resource_mut::<UiState>().cut.drop_hole();
        return;
    }
    cut_asked(world);
    let Some((screen, r)) = ray else {
        // a button let go outside the view still ends the drag, at the last place it had
        if !buttons.pressed(MouseButton::Left) {
            let mut u = world.resource_mut::<UiState>();
            u.cut.grab = None;
            if let Some(d) = u.cut.drag.take().filter(|d| d.rect.is_some()) {
                u.cut.placed = Some(d);
            }
        }
        place_bar(world);
        return;
    };
    let (o, d) = (src(r.origin), src(*r.direction));
    let (shape, sides) = {
        let u = world.resource::<UiState>();
        (u.cut.shape, u.cut.sides)
    };
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    if world.resource::<UiState>().cut.placed.is_some() {
        edit_placed(world, screen, o, d, buttons, over_ui, step);
        place_bar(world);
        return;
    }
    world.resource_mut::<UiState>().cut.bar_at = None;
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        start(world, o, d);
    }
    let Some(mut drag) = world.resource::<UiState>().cut.drag.clone() else { return };
    if let Some(p) = on_face(&drag.frame, o, d) {
        let (lo, hi) = rect_of(&drag, p, step, shape);
        judge(&mut drag, lo, hi, shape, sides);
    }
    // not only the release itself: one that came while the pointer was over a panel ends the drag too
    if !buttons.pressed(MouseButton::Left) {
        let mut u = world.resource_mut::<UiState>();
        u.cut.drag = None;
        if drag.rect.is_some() {
            u.cut.placed = Some(drag);
            u.cut.last = None;
        }
        return;
    }
    world.resource_mut::<UiState>().cut.drag = Some(drag);
}

/// One frame of the waiting hole: what is under the pointer, a part taken and dragged, let go.
fn edit_placed(world: &mut World, screen: Vec2, o: [f64; 3], d: [f64; 3], buttons: &ButtonInput<MouseButton>, over_ui: bool, step: f64) {
    let (placed, shape, sides) = {
        let u = world.resource::<UiState>();
        (u.cut.placed.clone(), u.cut.shape, u.cut.sides)
    };
    let Some(mut p) = placed else { return };
    let Some((lo, hi)) = p.rect else { return };
    let snap = |x: f64| (x / step).round() * step;
    let raw = on_face(&p.frame, o, d);
    let here = raw.map(|q| [snap(q[0]), snap(q[1])]);
    let grab = world.resource::<UiState>().cut.grab.clone();
    let Some(g) = grab else {
        let hot = if over_ui {
            None
        } else {
            let pts: Vec<[f64; 3]> = corners(lo, hi).iter().map(|q| p.frame.at(*q, p.frame.front)).collect();
            super::shapecut::hot_on(world, &pts, screen).or_else(|| raw.filter(|q| (lo[0]..=hi[0]).contains(&q[0]) && (lo[1]..=hi[1]).contains(&q[1])).map(|_| Hot::Inside))
        };
        let mut u = world.resource_mut::<UiState>();
        u.cut.hot = hot;
        if buttons.just_pressed(MouseButton::Left) && !over_ui {
            match (hot, here) {
                (Some(h), Some(q)) => {
                    u.cut.grab = Some(Grab { hot: h, from: q, lo, hi });
                    u.cut.last = None;
                }
                _ => u.cut.last = Some(crate::cmds::fill(WAITING)),
            }
        }
        return;
    };
    if let (Some(q), true) = (here, buttons.pressed(MouseButton::Left)) {
        let dq = [q[0] - snap(g.from[0]), q[1] - snap(g.from[1])];
        let (nlo, nhi) = match g.hot {
            Hot::Inside => {
                // moved whole: kept on the wall by sliding, not by shrinking; near the bottom it sits on it
                let m = cut::MARGIN;
                let du = dq[0].max((p.lo[0] + m).ceil() - g.lo[0]).min((p.hi[0] - m).floor() - g.hi[0]);
                let mut dv = dq[1].min((p.hi[1] - m).floor() - g.hi[1]);
                if g.lo[1] + dv < p.lo[1] + m {
                    dv = p.lo[1].round() - g.lo[1];
                }
                ([g.lo[0] + du, g.lo[1] + dv], [g.hi[0] + du, g.hi[1] + dv])
            }
            h => {
                // which ends of the box follow the pointer: [u low, u high, v low, v high]
                let ends = match h {
                    Hot::Point(0) => [true, false, true, false],
                    Hot::Point(1) => [false, true, true, false],
                    Hot::Point(2) => [false, true, false, true],
                    Hot::Point(_) => [true, false, false, true],
                    Hot::Edge(0) => [false, false, true, false],
                    Hot::Edge(1) => [false, true, false, false],
                    Hot::Edge(2) => [false, false, false, true],
                    _ => [true, false, false, false],
                };
                let (mut a, mut b) = (g.lo, g.hi);
                if ends[0] { a[0] = q[0] }
                if ends[1] { b[0] = q[0] }
                if ends[2] { a[1] = q[1] }
                if ends[3] { b[1] = q[1] }
                if shape == Shape::Circle {
                    let s = if ends[0] || ends[1] { if ends[2] || ends[3] { (b[0] - a[0]).abs().max((b[1] - a[1]).abs()) } else { (b[0] - a[0]).abs() } } else { (b[1] - a[1]).abs() };
                    if ends[0] { a[0] = b[0] - s } else { b[0] = a[0] + s }
                    if ends[2] { a[1] = b[1] - s } else { b[1] = a[1] + s }
                }
                let (lo, hi) = ([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]);
                keep(&p, lo, hi, shape, [!ends[0], !ends[2]])
            }
        };
        judge(&mut p, nlo, nhi, shape, sides);
        world.resource_mut::<UiState>().cut.placed = Some(p);
    }
    if !buttons.pressed(MouseButton::Left) {
        world.resource_mut::<UiState>().cut.grab = None;
    }
}

const WAITING: &str = "Проём ждёт: «Вырезать», Enter или «Готово» — вырезать; {mouse:right}, Esc или «Заново» — убрать. {mouse:drag} внутри — двигать, за край или угол — размер";

/// Where the waiting hole's bar goes on screen: right of its highest point.
fn place_bar(world: &mut World) {
    let pts = world.resource::<UiState>().cut.placed.as_ref().and_then(|p| p.rect.map(|(lo, hi)| corners(lo, hi).iter().map(|q| p.frame.at(*q, p.frame.front)).collect::<Vec<_>>()));
    let px: Vec<Vec2> = pts.unwrap_or_default().into_iter().filter_map(|q| super::shapecut::screen_of(world, q)).collect();
    let at = (!px.is_empty()).then(|| Vec2::new(px.iter().map(|p| p.x).fold(f32::MIN, f32::max), px.iter().map(|p| p.y).fold(f32::MAX, f32::min)));
    world.resource_mut::<UiState>().cut.bar_at = at;
}

/// The hole being dragged, outlined on both faces of the wall.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    if u.tool != Tool::Cutout {
        if u.cut.busy() {
            u.cut.drop_hole();
        }
        return;
    }
    let Some(d) = u.cut.drag.as_ref().or(u.cut.placed.as_ref()) else { return };
    let f = d.frame;
    let col = if d.why.is_none() { Color::srgb(0.45, 0.95, 0.55) } else { Color::srgb(1.0, 0.45, 0.35) };
    let at = |q: [f64; 2], w: f64| Vec3::from_array(to_bevy(f.at(q, w)));
    let pts: Vec<[f64; 2]> = match (&d.poly, &d.rect) {
        (Some(p), _) => p.clone(),
        (None, Some((lo, hi))) => corners(*lo, *hi).to_vec(),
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
    // the waiting hole's handles: its box, a dot on each corner and side, the one under the pointer lit
    let (Some((lo, hi)), true) = (d.rect, u.cut.drag.is_none()) else { return };
    let box_ = corners(lo, hi);
    let w = f.front + 0.6;
    let hot = u.cut.hot;
    for i in 0..4 {
        let (a, b) = (box_[i], box_[(i + 1) % 4]);
        let lit = hot == Some(Hot::Edge(i));
        g.line(at(a, w), at(b, w), if lit { Color::WHITE } else { col.with_alpha(0.45) });
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        g.sphere(Isometry3d::from_translation(at(mid, w)), if lit { 3.0 } else { 2.0 }, if lit { Color::WHITE } else { col });
        let lit = hot == Some(Hot::Point(i));
        g.sphere(Isometry3d::from_translation(at(a, w)), if lit { 3.0 } else { 2.0 }, if lit { Color::WHITE } else { col });
    }
}

fn metres(u: f64) -> String {
    format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The size by the pointer while dragging, and the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, mut ur: ResMut<UiState>, mut actions: ResMut<Actions>) {
    if ur.tool != Tool::Cutout {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let zoom = ur.zoom.max(0.1);
    // «Вырезать» and «Заново» right beside the waiting hole
    if let (Some(at), true) = (ur.cut.bar_at, ur.cut.placed.is_some()) {
        let u = &mut *ur;
        let why = u.cut.placed.as_ref().and_then(|p| p.why.clone());
        let can = why.is_none() && u.cut.grab.is_none();
        let view = u.view_rect.map(|v| egui::Rect::from_min_max((v.min.to_vec2() / zoom).to_pos2(), (v.max.to_vec2() / zoom).to_pos2())).unwrap_or_else(theme::work_rect);
        let width = ctx.memory(|m| m.area_rect(egui::Id::new("cut_bar"))).map_or(220.0, |r| r.width());
        let x = (at.x / zoom + 14.0).min(view.right() - width - 6.0).max(view.left() + 6.0);
        let y = (at.y / zoom - 40.0).max(view.top() + 6.0);
        let r = egui::Area::new(egui::Id::new("cut_bar")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).constrain_to(view).show(ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let b = ui.add_enabled(can, egui::Button::new(egui::RichText::new("Вырезать  Enter").strong())).on_hover_text(crate::cmds::fill("Прорезать проём насквозь. {key:edit.undo} вернёт как было")).on_disabled_hover_text(why.unwrap_or_default());
                    theme::mark(ui.ctx(), "cut:bar:go", b.rect);
                    if can && taken(&b) {
                        u.cut.ask(false);
                    }
                    let b = ui.button("Заново  Esc").on_hover_text("Убрать проём, ничего не вырезая, и нарисовать другой");
                    theme::mark(ui.ctx(), "cut:bar:again", b.rect);
                    if taken(&b) {
                        u.cut.drop_hole();
                    }
                });
            });
        });
        theme::mark(ctx, "cut:bar", r.response.rect);
    }
    let u = &*ur;
    if actions.ui_report.is_object() {
        let d = u.cut.drag.as_ref().or(u.cut.placed.as_ref());
        actions.ui_report["cut"] = serde_json::json!({
            "shape": u.cut.shape.code(), "sides": u.cut.sides, "last": u.cut.last,
            "dragging": u.cut.drag.is_some(), "placed": u.cut.placed.is_some(), "hot": u.cut.hot.map(|h| h.code()), "moving": u.cut.grab.is_some(),
            "rect": d.and_then(|d| d.rect), "corners": d.and_then(|d| d.poly.as_ref().map(|p| p.len())), "why": d.and_then(|d| d.why.clone()),
            "brush": d.map(|d| d.brush), "normal": d.map(|d| d.frame.n),
        });
    }
    if u.over_ui {
        return;
    }
    let Some(c) = u.cursor else { return };
    let waiting = u.cut.placed.is_some() && u.cut.drag.is_none();
    let (text, warn) = match u.cut.drag.as_ref().or(u.cut.placed.as_ref()).and_then(|d| d.rect.map(|r| (d, r))) {
        Some((d, (lo, hi))) => {
            let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
            let floor = lo[1] - d.lo[1];
            let mut t = format!("{} · {} × {} м · {w:.0} × {h:.0} ед.", u.cut.shape.label(), metres(w), metres(h));
            t += &if floor < 0.5 { "\nдо самого низа".to_string() } else { format!("\nот низа блока {} м", metres(floor)) };
            if waiting && u.cut.grab.is_none() {
                t += match u.cut.hot {
                    Some(Hot::Inside) => "\n{mouse:drag} — двигать",
                    Some(Hot::Edge(_)) => "\n{mouse:drag} — двигать эту сторону",
                    Some(Hot::Point(_)) => "\n{mouse:drag} — двигать этот угол",
                    None => "",
                };
                t += "\nEnter или «Вырезать» — вырезать · {mouse:right} или Esc — заново";
            }
            match (&d.why, &u.cut.last) {
                (Some(why), _) => (format!("{t}\n{why}"), true),
                (None, Some(l)) if waiting => (format!("{t}\n{l}"), true),
                _ => (t, false),
            }
        }
        None => (format!("{}: зажмите {{mouse:left}} на блоке и тяните", u.cut.shape.label()), false),
    };
    theme::cursor_hint(ctx, "cut_hint", egui::pos2(c.x / zoom, c.y / zoom), crate::cmds::fill(&text), if warn { theme::WARN } else { theme::TEXT }, "cutout:hint");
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
    super::cutpick::bar(ui, u, crate::build::Kind::Edit);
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
    // the waiting hole takes a shape or sides changed on the card
    let (shape, sides) = (u.cut.shape, u.cut.sides);
    if let Some(p) = u.cut.placed.as_mut() {
        if let Some((lo, hi)) = p.rect {
            let (lo, hi) = if shape == Shape::Circle { keep(p, lo, hi, shape, [true, true]) } else { (lo, hi) };
            judge(p, lo, hi, shape, sides);
        }
    }
    let waiting = u.cut.placed.is_some();
    prop::note(
        ui,
        if waiting {
            "Проём ждёт на стене: {mouse:drag} внутри — двигать, за сторону или угол — размер, по сетке; Ctrl — без сетки. «Вырезать», Enter или «Готово» — прорезать. {mouse:right}, Esc или «Заново» — убрать."
        } else {
            "Зажмите {mouse:left} на стене или любом блоке в одном углу проёма и тяните до другого. Отпущенный проём ещё можно двигать и тянуть за края; «Вырезать», Enter или «Готово» — прорезать насквозь. Размер идёт по сетке; Ctrl — без сетки. Esc — хватит."
        },
    );
    if let Some(e) = &u.cut.last {
        prop::warn(ui, e.as_str());
    }
    prop::buttons(ui, |ui| {
        let b = ui.button("Готово").on_hover_text(if waiting { "Прорезать ждущий проём и закончить" } else { "Закончить" });
        theme::mark(ui.ctx(), "cut:done", b.rect);
        if b.clicked() {
            if waiting {
                u.cut.ask(true);
            } else {
                actions.tool_req = Some(ToolReq::Select);
            }
        }
        if waiting {
            let b = ui.button("Заново").on_hover_text("Убрать проём, ничего не вырезая (Esc)");
            theme::mark(ui.ctx(), "cut:again", b.rect);
            if taken(&b) {
                u.cut.drop_hole();
            }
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
