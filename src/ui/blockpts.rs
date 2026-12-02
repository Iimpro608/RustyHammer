//! «Блок» in the form «По точкам»: clicks on the ground put the corners of the outline, a click on the first
//! corner or Enter closes it, and a block of the card's height stands on it. Holding the button on the first
//! corner with Alt down sets the height as Alt does for any new block (`lift`); letting go puts the block.
//! Backspace takes the last corner back, the right button or Esc starts over. The corners are snapped to the
//! block grid; the geometry is `polyblock`, which takes any list of corners.
//!
//! «Править углы» on the card of an outline block brings its corners back as handles: drag one, click a side
//! for a new corner, Backspace or Delete takes away the corner under the pointer; every change is one step.

use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, theme};
use crate::actions::{Action, Actions};
use crate::brush::V3;
use crate::build::geom::V2;
use crate::editor::{Editor, ViewState};
use crate::scene::{to_bevy, to_source};

/// How near the first corner (screen points) a click closes the outline.
const CLOSE_PX: f32 = 14.0;
/// How near a corner or a side (screen points) the pointer takes it while the corners are edited.
const GRAB_PX: f32 = 10.0;

/// The corners of a standing outline block being edited.
pub struct Edit {
    /// The block's outline as its recipe last said, and its bottom and top.
    base: Vec<V2>,
    pub z0: f64,
    pub z1: f64,
    /// The corners as shown: the recipe's, with the change in hand.
    pub pts: Vec<V2>,
    /// The corner being dragged, and whether it has moved off where it was.
    pub drag: Option<(usize, bool)>,
    pub hover: Option<usize>,
    /// The side under the pointer (from corner k to k + 1) and where on it a new corner would go.
    pub side: Option<(usize, V2)>,
    /// The form the card had before.
    prev_shape: &'static str,
    /// A change sent, until the recipe shows it.
    sent: Option<Instant>,
}

#[derive(Default)]
pub struct OutlineUi {
    pub pts: Vec<V3>,
    /// Where the next corner would go.
    pub pointer: Option<V3>,
    /// The pointer is on the first corner: a click closes.
    pub closing: bool,
    /// The button went down on the first corner: letting it go puts the block, Alt meanwhile sets its height.
    pub armed: bool,
    pub why: Option<String>,
    pub last: Option<String>,
    pub enter: bool,
    pub back: bool,
    pub edit: Option<Edit>,
    /// The outline last checked and what was wrong with it: the check runs again only when the corners or
    /// the snapped pointer change, not every frame.
    checked: Option<(Vec<V2>, Option<String>)>,
}

impl OutlineUi {
    pub fn busy(&self) -> bool {
        !self.pts.is_empty() || self.edit.is_some()
    }

    pub fn reset(&mut self) {
        *self = OutlineUi::default();
    }

    /// The outline as it would be closed now: the corners, and the pointer as one more unless it closes.
    fn shown(&self) -> Vec<V3> {
        let mut p = self.pts.clone();
        if let Some(q) = self.pointer.filter(|_| !self.closing && !self.armed && self.pts.len() < crate::polyblock::MAX_CORNERS) {
            p.push(q);
        }
        p
    }

    /// What is wrong with `pts` as a block, checked again only when they change.
    fn check(&mut self, pts: Vec<V2>) {
        if self.checked.as_ref().is_none_or(|c| c.0 != pts) {
            let why = if pts.len() >= 3 { crate::polyblock::pieces(&pts).err().map(String::from) } else { None };
            self.checked = Some((pts, why));
        }
        self.why = self.checked.as_ref().and_then(|c| c.1.clone());
    }
}

fn flat(p: &[V3]) -> Vec<V2> {
    p.iter().map(|q| [q[0], q[1]]).collect()
}

fn base_z(p: &[V3]) -> f64 {
    p.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min)
}

fn finish(world: &mut World) {
    let (pts, height, material) = {
        let u = world.resource::<UiState>();
        (u.outline.pts.clone(), u.block_height as f64, u.block_material.clone())
    };
    world.resource_mut::<UiState>().outline.armed = false;
    if pts.len() < 3 {
        world.resource_mut::<UiState>().outline.last = Some("Нужно хотя бы три угла".into());
        return;
    }
    if let Err(e) = crate::polyblock::pieces(&flat(&pts)) {
        world.resource_mut::<UiState>().outline.last = Some(e.into());
        return;
    }
    world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "outline".into(), from: Some(pts), dist: Some(height), material: Some(material), ..Default::default() }));
    world.resource_mut::<UiState>().outline.reset();
}

fn screen_of(world: &mut World, p: V3) -> Option<Vec2> {
    super::shapecut::screen_of(world, p)
}

fn step(world: &World, ctrl: bool) -> f64 {
    let v = world.resource::<ViewState>();
    if v.snap && !ctrl { (v.block_grid() as f64).max(1.0) } else { 1.0 }
}

/// Esc: a height being set by Alt goes back and the button held on the first corner lets go of it; else
/// the corners go, and editing a standing block ends. Returns whether Esc was taken.
pub fn escape(u: &mut UiState) -> bool {
    if u.outline.edit.is_some() {
        leave(u);
        return true;
    }
    if u.lift.holding() || u.outline.armed {
        if let Some(h) = u.lift.cancel() {
            u.block_height = h;
        }
        u.outline.armed = false;
        return true;
    }
    if u.outline.busy() {
        u.outline.reset();
        return true;
    }
    false
}

/// The corners of the selected outline block as handles.
pub fn start_edit(u: &mut UiState) {
    let prev_shape = u.block_shape;
    u.outline.reset();
    u.outline.edit = Some(Edit { base: Vec::new(), z0: 0.0, z1: 0.0, pts: Vec::new(), drag: None, hover: None, side: None, prev_shape, sent: None });
    u.block_shape = "outline";
    u.tool = Tool::Block;
}

pub fn leave(u: &mut UiState) {
    if let Some(e) = u.outline.edit.take() {
        u.block_shape = e.prev_shape;
    }
    u.outline.reset();
    u.tool = Tool::Select;
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, ground: Option<Vec3>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if world.resource::<UiState>().outline.edit.is_some() {
        edit_viewport(world, ray, over_ui, buttons, ctrl);
        return;
    }
    let screen = ray.map(|r| r.0);
    if buttons.just_pressed(MouseButton::Right) && world.resource::<UiState>().outline.busy() {
        world.resource_mut::<UiState>().outline.reset();
        return;
    }
    if std::mem::take(&mut world.resource_mut::<UiState>().outline.back) {
        let mut u = world.resource_mut::<UiState>();
        u.outline.pts.pop();
        u.outline.last = None;
    }
    if std::mem::take(&mut world.resource_mut::<UiState>().outline.enter) {
        finish(world);
        return;
    }
    let step = step(world, ctrl);
    let armed = world.resource::<UiState>().outline.armed;
    let here = ground.filter(|_| !over_ui).map(|g| {
        let p = to_source(g);
        [((p[0] as f64) / step).round() * step, ((p[1] as f64) / step).round() * step, (p[2] as f64).round()]
    });
    let first = world.resource::<UiState>().outline.pts.first().copied();
    // while the button is held on the first corner the mouse sets the height, the outline is closed
    let closing = armed
        || match (first, screen, world.resource::<UiState>().outline.pts.len() >= 3) {
            (Some(f), Some(s), true) => screen_of(world, f).is_some_and(|fs| fs.distance(s) / world.resource::<UiState>().zoom.max(0.1) <= CLOSE_PX),
            _ => false,
        };
    {
        let mut u = world.resource_mut::<UiState>();
        if !armed {
            u.outline.pointer = here;
        }
        u.outline.closing = closing;
        let shown = flat(&u.outline.shown());
        u.outline.check(shown);
        // the line from the bottom to the top while Alt sets the height, from the middle of the outline
        if u.lift.holding() && u.outline.pts.len() >= 3 {
            let pts = &u.outline.pts;
            let n = pts.len() as f64;
            let c = [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n, base_z(pts)];
            let h = u.block_height as f64;
            u.lift.line = Some((v3(c), v3([c[0], c[1], c[2] + h])));
        }
    }
    if armed {
        if buttons.just_released(MouseButton::Left) {
            finish(world);
        }
        return;
    }
    if !(buttons.just_pressed(MouseButton::Left) && !over_ui) {
        return;
    }
    if closing {
        world.resource_mut::<UiState>().outline.armed = true;
        return;
    }
    let Some(q) = here else {
        world.resource_mut::<UiState>().outline.last = Some("Поставьте угол: {mouse:left} по земле или по верху блока".into());
        return;
    };
    let mut u = world.resource_mut::<UiState>();
    if u.outline.pts.len() >= crate::polyblock::MAX_CORNERS {
        u.outline.last = Some(format!("Углов уже {} — больше нельзя. Замкните контур: {{mouse:left}} по первому углу или Enter", crate::polyblock::MAX_CORNERS));
        return;
    }
    if u.outline.pts.last().is_some_and(|l| (l[0] - q[0]).hypot(l[1] - q[1]) < 0.5) {
        return;
    }
    u.outline.pts.push(q);
    u.outline.last = None;
}

/// Where the pointer's ray meets the level `z`, snapped.
fn on_level(ray: Ray3d, z: f64, step: f64) -> Option<V2> {
    let y = to_bevy([0.0, 0.0, z])[1];
    let d = ray.direction.y;
    if d.abs() < 1e-4 {
        return None;
    }
    let t = (y - ray.origin.y) / d;
    if t <= 0.0 {
        return None;
    }
    let p = to_source(ray.origin + *ray.direction * t);
    Some([((p[0] as f64) / step).round() * step, ((p[1] as f64) / step).round() * step])
}

fn send(world: &mut World, pts: &[V2], z0: f64) {
    let id = world.resource::<crate::brushes::BrushSel>().ids.iter().next().copied();
    let from: Vec<V3> = pts.iter().map(|p| [p[0], p[1], z0]).collect();
    world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "outline_edit".into(), brush: id, from: Some(from), ..Default::default() }));
}

/// A change of the corners: checked, then sent as one step, or refused with the reason.
fn commit(world: &mut World, pts: Vec<V2>) {
    let why = crate::polyblock::pieces(&pts).err();
    let mut u = world.resource_mut::<UiState>();
    let Some(e) = u.outline.edit.as_mut() else { return };
    if let Some(w) = why {
        e.pts = e.base.clone();
        u.outline.last = Some(format!("Так нельзя: {w}"));
        return;
    }
    e.pts = pts.clone();
    e.sent = Some(Instant::now());
    let z0 = e.z0;
    u.outline.last = None;
    send(world, &pts, z0);
}

fn edit_viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    let view = {
        let ids = world.resource::<crate::brushes::BrushSel>().ids.clone();
        crate::brushes::outline_view(world.resource::<Editor>(), &ids)
    };
    let Some(view) = view.filter(|v| v.editable) else {
        let mut u = world.resource_mut::<UiState>();
        let sent = u.outline.edit.as_ref().and_then(|e| e.sent).is_some_and(|t| t.elapsed().as_secs_f32() < 1.0);
        // the pieces are written again under the selection: a frame or two without it is no reason to stop
        if !sent {
            leave(&mut u);
            u.outline.last = None;
            world.resource_mut::<Actions>().last_ui = Some("Править углы: выберите блок, поставленный по точкам".into());
        }
        return;
    };
    let step = step(world, ctrl);
    let zoom = world.resource::<UiState>().zoom.max(0.1);
    {
        let mut u = world.resource_mut::<UiState>();
        let Some(e) = u.outline.edit.as_mut() else { return };
        // the recipe changed (the edit landed, an undo, a typed height): show what it says now
        if e.base != view.pts || e.z0 != view.z0 || e.z1 != view.z1 {
            if e.drag.is_none() {
                e.pts = view.pts.clone();
            }
            e.base = view.pts.clone();
            (e.z0, e.z1) = (view.z0, view.z1);
            e.sent = None;
        } else if e.sent.is_some_and(|t| t.elapsed().as_secs_f32() > 1.0) {
            // refused on the way: back to what the block is
            e.pts = e.base.clone();
            e.sent = None;
        }
    }
    let (pts, z1, drag) = {
        let e = world.resource::<UiState>().outline.edit.as_ref().map(|e| (e.pts.clone(), e.z1, e.drag));
        let Some(x) = e else { return };
        x
    };
    let at = ray.and_then(|r| on_level(r.1, z1, step));
    let screen = ray.map(|r| r.0);
    // the handles stand on the top corners
    let spots: Vec<Option<Vec2>> = pts.iter().map(|p| screen_of(world, [p[0], p[1], z1])).collect();
    let near = |a: Option<Vec2>, s: Vec2| a.map_or(f32::MAX, |a| a.distance(s) / zoom);
    let hover = screen.filter(|_| !over_ui).and_then(|s| (0..pts.len()).map(|i| (i, near(spots[i], s))).filter(|x| x.1 <= GRAB_PX).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0));
    let side = match (screen.filter(|_| !over_ui && hover.is_none()), at) {
        (Some(s), Some(q)) => (0..pts.len())
            .filter_map(|i| {
                let (a, b) = (spots[i]?, spots[(i + 1) % pts.len()]?);
                let ab = b - a;
                let t = ((s - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let d = (a + ab * t).distance(s) / zoom;
                (d <= GRAB_PX && t > 0.05 && t < 0.95).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| (i, q)),
        _ => None,
    };
    if let Some(e) = world.resource_mut::<UiState>().outline.edit.as_mut() {
        e.hover = if drag.is_some() { drag.map(|d| d.0) } else { hover };
        e.side = side;
    }
    // Backspace or Delete: the corner under the pointer goes
    if std::mem::take(&mut world.resource_mut::<UiState>().outline.back) {
        match hover {
            Some(_) if pts.len() <= 3 => world.resource_mut::<UiState>().outline.last = Some("Нужно хотя бы три угла".into()),
            Some(i) => {
                let mut p = pts.clone();
                p.remove(i);
                commit(world, p);
            }
            None => world.resource_mut::<UiState>().outline.last = Some("Наведите мышь на угол, который убрать".into()),
        }
        return;
    }
    world.resource_mut::<UiState>().outline.enter = false;
    if let Some((i, moved)) = drag {
        let mut p = pts.clone();
        let mut moved = moved;
        if let Some(q) = at {
            if p[i] != q {
                p[i] = q;
                moved = true;
            }
        }
        {
            let mut u = world.resource_mut::<UiState>();
            u.outline.check(p.clone());
            if let Some(e) = u.outline.edit.as_mut() {
                e.pts = p.clone();
                e.drag = Some((i, moved));
            }
        }
        if !buttons.pressed(MouseButton::Left) {
            let base = world.resource::<UiState>().outline.edit.as_ref().map(|e| e.base.clone()).unwrap_or_default();
            if let Some(e) = world.resource_mut::<UiState>().outline.edit.as_mut() {
                e.drag = None;
            }
            if moved && crate::polyblock::clean(&p).ok() != crate::polyblock::clean(&base).ok() {
                commit(world, p);
            } else if let Some(e) = world.resource_mut::<UiState>().outline.edit.as_mut() {
                // released where it was taken (a side pressed and let go): nothing changes
                e.pts = base;
            }
        }
        return;
    }
    {
        let mut u = world.resource_mut::<UiState>();
        let p = u.outline.edit.as_ref().map(|e| e.pts.clone()).unwrap_or_default();
        u.outline.check(p);
    }
    if !(buttons.just_pressed(MouseButton::Left) && !over_ui) {
        return;
    }
    if let Some(i) = hover {
        if let Some(e) = world.resource_mut::<UiState>().outline.edit.as_mut() {
            e.drag = Some((i, false));
        }
        world.resource_mut::<UiState>().outline.last = None;
        return;
    }
    if let Some((k, q)) = side {
        if pts.len() >= crate::polyblock::MAX_CORNERS {
            world.resource_mut::<UiState>().outline.last = Some(format!("Углов уже {} — больше нельзя", crate::polyblock::MAX_CORNERS));
            return;
        }
        let mut p = pts.clone();
        p.insert(k + 1, q);
        let mut u = world.resource_mut::<UiState>();
        if let Some(e) = u.outline.edit.as_mut() {
            e.pts = p;
            e.drag = Some((k + 1, false));
        }
        u.outline.last = None;
    }
}

fn v3(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

/// The outline so far and the block it gives, drawn as lines.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    let on = u.tool == Tool::Block && u.block_shape == "outline";
    if !on {
        if let Some(e) = u.outline.edit.take() {
            u.block_shape = e.prev_shape;
        }
        if u.outline.busy() {
            u.outline.reset();
        }
        return;
    }
    let s = &u.outline;
    let ok = Color::srgb(0.45, 0.95, 0.55);
    let bad = Color::srgb(1.0, 0.45, 0.35);
    let yellow = Color::srgb(1.0, 0.9, 0.3);
    let lift = |p: V3| [p[0], p[1], p[2] + 0.5];
    if let Some(e) = &s.edit {
        let col = if s.why.is_none() { ok } else { bad };
        for (a, b) in crate::polyblock::ghost(&e.pts, e.z0, e.z1 - e.z0) {
            g.line(v3(a), v3(b), col.with_alpha(0.85));
        }
        for (k, p) in e.pts.iter().enumerate() {
            let hot = e.hover == Some(k);
            g.sphere(Isometry3d::from_translation(v3([p[0], p[1], e.z1 + 0.5])), if hot { 6.0 } else { 3.5 }, if hot { Color::WHITE } else { yellow });
        }
        if let Some((k, q)) = e.side {
            let (a, b) = (e.pts[k], e.pts[(k + 1) % e.pts.len()]);
            g.line(v3([a[0], a[1], e.z1 + 0.5]), v3([b[0], b[1], e.z1 + 0.5]), Color::WHITE);
            g.sphere(Isometry3d::from_translation(v3([q[0], q[1], e.z1 + 0.5])), 3.0, Color::WHITE.with_alpha(0.7));
        }
        return;
    }
    for (k, p) in s.pts.iter().enumerate() {
        let r = if k == 0 && s.closing { 4.0 } else { 2.0 };
        g.sphere(Isometry3d::from_translation(v3(lift(*p))), r, yellow);
    }
    for w in s.pts.windows(2) {
        g.line(v3(lift(w[0])), v3(lift(w[1])), yellow);
    }
    if let (Some(l), Some(p)) = (s.pts.last(), s.pointer.filter(|_| !s.closing)) {
        g.line(v3(lift(*l)), v3(lift(p)), yellow.with_alpha(0.7));
    }
    let shown = s.shown();
    if shown.len() >= 3 {
        let col = if s.why.is_none() { ok } else { bad };
        let z = base_z(&shown);
        for (a, b) in crate::polyblock::ghost(&flat(&shown), z, u.block_height as f64) {
            g.line(v3(a), v3(b), col.with_alpha(0.8));
        }
    }
}

/// The words by the pointer.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if !(u.tool == Tool::Block && u.block_shape == "outline") {
        return;
    }
    let s = &u.outline;
    if actions.ui_report.is_object() {
        actions.ui_report["outline"] = serde_json::json!({
            "points": s.pts, "pointer": s.pointer, "closing": s.closing, "armed": s.armed, "why": s.why, "last": s.last, "height": u.block_height,
            "edit": s.edit.as_ref().map(|e| serde_json::json!({"points": e.pts, "z": [e.z0, e.z1], "drag": e.drag.map(|d| d.0), "hover": e.hover, "side": e.side.map(|x| x.0)})),
        });
    }
    // the height in words is said by `lift` while Alt sets it
    if u.over_ui || u.lift.holding() {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let base = if let Some(e) = &s.edit {
        match (e.drag, e.hover, e.side) {
            (Some(_), _, _) => "Отпустите — угол встанет здесь".to_string(),
            (None, Some(_), _) => "{mouse:drag} за угол — сдвинуть · Backspace или Delete — убрать его".to_string(),
            (None, None, Some(_)) => "{mouse:left} — новый угол на этой стороне".to_string(),
            _ => "Правка углов: {mouse:drag} за угол — сдвинуть, за сторону — новый угол · Esc — готово".to_string(),
        }
    } else {
        match (s.pts.len(), s.closing, s.armed) {
            (0, _, _) => "{mouse:left} по земле — первый угол".to_string(),
            (1 | 2, _, _) => "{mouse:left} — следующий угол\nBackspace — убрать последний, {mouse:right} — заново".to_string(),
            (_, _, true) => "Отпустите — поставить блок\nс Alt ведите мышь вверх-вниз — высота · Esc — отмена".to_string(),
            (_, true, false) => "{mouse:left} — замкнуть и поставить блок\nAlt + {mouse:drag} вверх-вниз — задать высоту".to_string(),
            (n, false, false) => format!("Углов: {n}. {{mouse:left}} — следующий угол\n{{mouse:left}} по первому углу или Enter — поставить блок"),
        }
    };
    let (text, warn) = match s.why.as_ref().or(s.last.as_ref()) {
        Some(w) => (format!("{base}\n{w}"), s.why.is_some()),
        None => (base, false),
    };
    let zoom = u.zoom.max(0.1);
    let at = egui::pos2(c.x / zoom + 18.0, c.y / zoom + 20.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("blockpts_hint")));
    let g = painter.layout_no_wrap(crate::cmds::fill(&text), egui::FontId::proportional(13.0), if warn { theme::WARN } else { theme::TEXT });
    let r = egui::Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(190));
    painter.galley(at, g, theme::TEXT);
    theme::mark(ctx, "outline:hint", r);
}
