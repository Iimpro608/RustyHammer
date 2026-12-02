//! «Блок» in the form «По точкам»: clicks on the ground put the corners of the outline, a click on the first
//! corner or Enter closes it, and a block of the card's height stands on it. Backspace takes the last corner
//! back, the right button or Esc starts over. The corners are snapped to the block grid; the geometry is
//! `polyblock`, which takes any list of corners.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, theme};
use crate::actions::{Action, Actions};
use crate::brush::V3;
use crate::editor::ViewState;
use crate::scene::{to_bevy, to_source};

/// How near the first corner (screen points) a click closes the outline.
const CLOSE_PX: f32 = 14.0;

#[derive(Default)]
pub struct OutlineUi {
    pub pts: Vec<V3>,
    /// Where the next corner would go.
    pub pointer: Option<V3>,
    /// The pointer is on the first corner: a click closes.
    pub closing: bool,
    pub why: Option<String>,
    pub last: Option<String>,
    pub enter: bool,
    pub back: bool,
    /// The outline last checked and what was wrong with it: the check runs again only when the corners or
    /// the snapped pointer change, not every frame.
    checked: Option<(Vec<V3>, Option<String>)>,
}

impl OutlineUi {
    pub fn busy(&self) -> bool {
        !self.pts.is_empty()
    }

    pub fn reset(&mut self) {
        *self = OutlineUi::default();
    }

    /// The outline as it would be closed now: the corners, and the pointer as one more unless it closes.
    fn shown(&self) -> Vec<V3> {
        let mut p = self.pts.clone();
        if let Some(q) = self.pointer.filter(|_| !self.closing && self.pts.len() < crate::polyblock::MAX_CORNERS) {
            p.push(q);
        }
        p
    }
}

fn flat(p: &[V3]) -> Vec<crate::build::geom::V2> {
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

pub fn viewport(world: &mut World, screen: Option<Vec2>, ground: Option<Vec3>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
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
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.block_grid() as f64).max(1.0) } else { 1.0 }
    };
    let here = ground.filter(|_| !over_ui).map(|g| {
        let p = to_source(g);
        [((p[0] as f64) / step).round() * step, ((p[1] as f64) / step).round() * step, (p[2] as f64).round()]
    });
    let first = world.resource::<UiState>().outline.pts.first().copied();
    let closing = match (first, screen, world.resource::<UiState>().outline.pts.len() >= 3) {
        (Some(f), Some(s), true) => screen_of(world, f).is_some_and(|fs| fs.distance(s) / world.resource::<UiState>().zoom.max(0.1) <= CLOSE_PX),
        _ => false,
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.outline.pointer = here;
        u.outline.closing = closing;
        let shown = u.outline.shown();
        if u.outline.checked.as_ref().is_none_or(|c| c.0 != shown) {
            let why = if shown.len() >= 3 { crate::polyblock::pieces(&flat(&shown)).err().map(String::from) } else { None };
            u.outline.checked = Some((shown, why));
        }
        u.outline.why = u.outline.checked.as_ref().and_then(|c| c.1.clone());
    }
    if !(buttons.just_pressed(MouseButton::Left) && !over_ui) {
        return;
    }
    if closing {
        finish(world);
        return;
    }
    let Some(q) = here else {
        world.resource_mut::<UiState>().outline.last = Some("Щёлкните по земле или по верху блока".into());
        return;
    };
    let mut u = world.resource_mut::<UiState>();
    if u.outline.pts.len() >= crate::polyblock::MAX_CORNERS {
        u.outline.last = Some(format!("Углов уже {} — больше нельзя. Замкните контур: щелчок по первому углу или Enter", crate::polyblock::MAX_CORNERS));
        return;
    }
    if u.outline.pts.last().is_some_and(|l| (l[0] - q[0]).hypot(l[1] - q[1]) < 0.5) {
        return;
    }
    u.outline.pts.push(q);
    u.outline.last = None;
}

fn v3(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

/// The outline so far and the block it gives, drawn as lines.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    let on = u.tool == Tool::Block && u.block_shape == "outline";
    if !on {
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
            "points": s.pts, "pointer": s.pointer, "closing": s.closing, "why": s.why, "last": s.last, "height": u.block_height,
        });
    }
    if u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let base = match (s.pts.len(), s.closing) {
        (0, _) => "Щёлкните по земле — первый угол".to_string(),
        (1 | 2, _) => "Щёлкните следующий угол\nBackspace — убрать последний, правая кнопка — заново".to_string(),
        (_, true) => "Щелчок — замкнуть и поставить блок".to_string(),
        (n, false) => format!("Углов: {n}. Следующий угол — щелчок\nЩелчок по первому углу или Enter — поставить блок"),
    };
    let (text, warn) = match s.why.as_ref().or(s.last.as_ref()) {
        Some(w) => (format!("{base}\n{w}"), s.why.is_some()),
        None => (base, false),
    };
    let zoom = u.zoom.max(0.1);
    let at = egui::pos2(c.x / zoom + 18.0, c.y / zoom + 20.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("blockpts_hint")));
    let g = painter.layout_no_wrap(text, egui::FontId::proportional(13.0), if warn { theme::WARN } else { theme::TEXT });
    let r = egui::Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(190));
    painter.galley(at, g, theme::TEXT);
}
