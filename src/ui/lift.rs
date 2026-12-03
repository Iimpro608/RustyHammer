//! Height of a new block with Alt. With «Блок» in hand, holding Alt and moving the mouse up or down makes the
//! block taller or lower: its base stays on the ground where it is, only its top follows the mouse, by grid
//! steps unless Ctrl is held. Letting Alt go keeps that height for the next blocks too, as the card's height
//! field does. Nothing is lifted into the air while it is being made: things go down on the ground, and are
//! raised afterwards with the vertical arrow. Only the interface changes here; the drag that makes the block
//! is the one undo step, as before.

use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tool, UiState, theme};
use crate::MainCam;
use crate::editor::ViewState;

/// Tallest and lowest block Alt makes, Source units.
const MAX_H: f32 = 8192.0;

/// Tools that put a thing down where the pointer is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Place,
    Light,
    Block,
}

impl Which {
    pub fn of(t: &Tool) -> Option<Which> {
        match t {
            Tool::Place(_) => Some(Which::Place),
            Tool::Light => Some(Which::Light),
            Tool::Block => Some(Which::Block),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Which::Place => "place",
            Which::Light => "light",
            Which::Block => "block",
        }
    }
}

/// Alt is down over «Блок»: where the block is pinned and how the mouse maps to its height.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    /// Ground point and normal under the cursor when Alt went down.
    hit: (Vec3, Vec3),
    px0: Vec2,
    /// The height when Alt went down.
    base: f32,
    /// World units per window point of vertical mouse travel.
    unit: f32,
    pub at: Instant,
    /// The base being dragged, as it was when Alt went down.
    pub block: Option<([f64; 3], [f64; 3], [bool; 4])>,
}

#[derive(Default)]
pub struct Lift {
    pub hold: Option<Hold>,
    /// The block's base and top while its height is set, for the line between them.
    pub line: Option<(Vec3, Vec3)>,
    /// The map the hold started on (`Loaded::at`).
    map: Option<Instant>,
    /// Esc gave the hold up: Alt starts no new one until it is let go.
    stopped: bool,
}

impl Lift {
    /// Another map opened or made drops a hold in progress.
    pub fn follow_map(&mut self, at: Option<Instant>) {
        if self.map != at {
            *self = Lift { map: at, ..Default::default() };
        }
    }

    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }

    /// Esc during a hold: the height it started from, to put back.
    pub fn cancel(&mut self) -> Option<f32> {
        self.line = None;
        let h = self.hold.take()?;
        self.stopped = true;
        Some(h.base)
    }

    pub fn json(&self, tool: &Tool, block_height: f32) -> serde_json::Value {
        let w = Which::of(tool);
        serde_json::json!({
            "tool": w.map(|w| w.code()),
            "holding": self.hold.is_some(),
            "block_height": block_height,
            "line": self.line.map(|(a, b)| [crate::scene::to_source(a), crate::scene::to_source(b)]),
        })
    }
}

/// A height in words: «128 (2,4 м)».
pub fn words(v: f32) -> String {
    let m = crate::names::num((v / crate::tools::UNITS_PER_M) as f64, 1);
    format!("{} ({m} м)", crate::names::num(v as f64, 0))
}

/// World units one window point of vertical mouse travel adds at `at`: up the screen as fast as the cursor
/// where the vertical shows on screen, by the ground's scale where it does not (looking straight down).
pub(crate) fn unit_at(world: &mut World, at: Vec3) -> f32 {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let Ok((cam, gt)) = q.single(world) else { return 1.0 };
    let side = gt.right().as_vec3();
    let (Ok(a), Ok(up), Ok(across)) = (cam.world_to_viewport(gt, at), cam.world_to_viewport(gt, at + Vec3::Y * 64.0), cam.world_to_viewport(gt, at + side * 64.0)) else { return 1.0 };
    64.0 / screen_len((up - a).length(), (across - a).length())
}

/// Window points that 64 units of height take, from how long 64 units look upright (`dv`) and across (`dh`).
/// The vertical fades in between a quarter and 0.45 of the across length, so tilting the camera never
/// makes the same mouse move suddenly change the height several times faster.
fn screen_len(dv: f32, dh: f32) -> f32 {
    let t = ((dv / dh.max(1e-3) - 0.25) / 0.2).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    (dh + (dv - dh) * t).max(1e-3)
}

/// The block height for a mouse travel: whole grid steps (whole units with Ctrl), never under one step.
pub(crate) fn height_for(base: f32, travel: f32, unit: f32, step: Option<f32>) -> f32 {
    let raw = base + travel * unit;
    let v = match step {
        Some(s) => (raw / s).round() * s,
        None => raw.round(),
    };
    v.clamp(step.unwrap_or(1.0), MAX_H)
}

/// One frame of «Блок»: starts, follows and ends the Alt hold and sets the block height from it. Returns the
/// ground hit the tool should use — the pinned one while Alt is down.
pub fn frame(world: &mut World, which: Which, hit: Option<(Vec3, Vec3)>, over_ui: bool) -> Option<(Vec3, Vec3)> {
    if which != Which::Block {
        idle(&mut world.resource_mut::<UiState>());
        return hit;
    }
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let pointer = world.resource::<crate::input::Pointer>().pos;
    let step = {
        let v = world.resource::<ViewState>();
        (v.snap && !ctrl).then(|| v.block_grid().max(1.0))
    };
    let pressed = world.resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Left);
    let mut lift = std::mem::take(&mut world.resource_mut::<UiState>().lift);
    lift.line = None;
    // a block started with Alt already down starts under the cursor, not where Alt went down
    if pressed && lift.hold.is_some_and(|h| h.block.is_none()) {
        lift.hold = None;
    }
    let mut height = None;
    if !alt {
        lift.stopped = false;
    }
    if let Some(h) = lift.hold.as_mut() {
        if !alt {
            lift.hold = None;
        } else if let Some(p) = pointer {
            height = Some(height_for(h.base, h.px0.y - p.y, h.unit, step));
        }
    } else if alt && !over_ui && !lift.stopped {
        if let (Some(h), Some(p)) = (hit, pointer) {
            let base = world.resource::<UiState>().block_height;
            // taken once: the camera may move during the hold, the feel of the mouse should not
            let unit = unit_at(world, h.0 + Vec3::Y * base);
            lift.hold = Some(Hold { hit: h, px0: p, base, unit, at: Instant::now(), block: None });
        }
    }
    let out = lift.hold.map(|h| h.hit).or(hit);
    let holding = lift.hold.is_some();
    let mut u = world.resource_mut::<UiState>();
    u.lift = lift;
    if let Some(v) = height {
        u.block_height = v;
    }
    if holding {
        u.hit = out;
    }
    out
}

/// Not «Блок»: no hold, no line.
pub fn idle(u: &mut UiState) {
    u.lift.hold = None;
    u.lift.line = None;
}

/// The thin line from the block's base up to its top while Alt sets the height.
pub fn gizmos(l: &Lift, g: &mut Gizmos) {
    let Some((a, b)) = l.line else { return };
    mark(a, b, g);
}

/// A height being set: a line from base to top with a cross at each end. Walls in «Строить» show the same.
pub fn mark<C: GizmoConfigGroup>(a: Vec3, b: Vec3, g: &mut Gizmos<C>) {
    let c = Color::srgb(0.98, 0.82, 0.45);
    g.line(a, b, c);
    g.line(a - Vec3::X * 10.0, a + Vec3::X * 10.0, c);
    g.line(a - Vec3::Z * 10.0, a + Vec3::Z * 10.0, c);
    g.line(b - Vec3::X * 10.0, b + Vec3::X * 10.0, c);
    g.line(b - Vec3::Z * 10.0, b + Vec3::Z * 10.0, c);
}

/// How long a refused shape keeps its reason by the pointer.
pub const REFUSED_SECS: f32 = 4.0;

/// Next to the cursor over the 3D view: the height while Alt is down, and the one line on what to press.
pub fn overlay(ctx: &egui::Context, u: &mut UiState, view: egui::Rect, hints: bool) {
    let Some(which) = Which::of(&u.tool) else { return };
    // corners clicked one by one have their own words by the pointer
    if which == Which::Block && u.block_shape == "outline" && !u.lift.holding() {
        return;
    }
    let Some(c) = u.cursor else { return };
    let zoom = u.zoom.max(0.1);
    let cp = egui::pos2(c.x / zoom, c.y / zoom);
    if u.over_ui || !view.contains(cp) {
        return;
    }
    let mut lines: Vec<(String, egui::Color32, f32)> = Vec::new();
    let wall = which == Which::Block && ((u.block_shape == "outline" && u.outline.plane.is_some()) || (u.block_shape == "figure" && super::figdraw::on_wall(u) && u.fig.busy()));
    let arch = which == Which::Block && u.block_shape == "figure" && u.fig.shown.is_some_and(|f| f.up);
    if u.lift.holding() && wall {
        lines.push((format!("Толщина блока {}", words(u.block_height)), theme::TEXT, 14.0));
        lines.push(("мышь вверх — толще, вниз — тоньше · сторона у стены стоит на месте · Ctrl — без шага · отпустите Alt — толщина останется".into(), theme::OVER_VIEW_DIM, 12.0));
    } else if u.lift.holding() && arch {
        lines.push((format!("Высота арки {}", words(u.block_height)), theme::TEXT, 14.0));
        lines.push(("мышь вверх — выше, вниз — ниже · низ стоит на месте · Ctrl — без шага · отпустите Alt — высота останется".into(), theme::OVER_VIEW_DIM, 12.0));
    } else if u.lift.holding() {
        lines.push((format!("Высота блока {}", words(u.block_height)), theme::TEXT, 14.0));
        lines.push(("мышь вверх — выше, вниз — ниже · основание стоит на месте · Ctrl — без шага · отпустите Alt — высота останется".into(), theme::OVER_VIEW_DIM, 12.0));
    } else if hints {
        let line = match which {
            Which::Block if u.block_shape == "pipe" => crate::cmds::fill(&format!("{{mouse:drag}} от края до края — ляжет круг трубы. Зажмите Alt и ведите мышь вверх-вниз — высота трубы ({}). Esc — хватит", words(u.block_height))),
            Which::Block if u.block_shape == "text" => super::textdraw::hint(u),
            Which::Block if u.block_shape == "figure" && super::figdraw::on_wall(u) => crate::cmds::fill(&format!("{{mouse:drag}} по стене от угла до угла — из неё выйдет {}. Зажмите Alt и ведите мышь вверх-вниз — толщина ({}). Esc — хватит", u.fig.kind.name().to_lowercase(), words(u.block_height))),
            Which::Block if u.block_shape == "figure" => crate::cmds::fill(&format!("{{mouse:drag}} от угла до угла — ляжет {}. Зажмите Alt и ведите мышь вверх-вниз — высота ({}). Esc — хватит", u.fig.kind.name().to_lowercase(), words(u.block_height))),
            Which::Block if u.block_shape == "dome" => crate::cmds::fill("{mouse:drag} от края до края — ляжет круг купола. Зажмите Alt и ведите мышь вверх-вниз — своя высота купола. Esc — хватит"),
            Which::Block => crate::cmds::fill(&format!("{{mouse:drag}} — блок · зажмите Alt и ведите мышь вверх-вниз — высота блока ({}) · Esc — хватит", words(u.block_height))),
            _ => crate::cmds::fill("{mouse:left} — поставить на землю · поднять выше — потом, стрелкой вверх · Esc — хватит"),
        };
        lines.push((line, theme::OVER_VIEW_DIM, 12.0));
    }
    let refused = u.round.refused.as_ref().filter(|r| which == Which::Block && u.block.is_none() && r.1.elapsed().as_secs_f32() < REFUSED_SECS).map(|r| r.0.clone());
    let shape = u.fig.why.as_ref().filter(|_| which == Which::Block && u.block_shape == "figure" && u.fig.busy()).cloned().or_else(|| u.text.why.clone().filter(|_| which == Which::Block && u.block_shape == "text" && u.text.shown.is_some()));
    if let Some(w) = u.round.why.as_ref().filter(|_| which == Which::Block && u.block.is_some()).cloned().or(shape).or(refused) {
        lines.insert(0, (format!("Так нельзя: {w}"), egui::Color32::from_rgb(255, 120, 110), 14.0));
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    if lines.is_empty() {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("lift_hint")));
    let galleys: Vec<_> = lines.into_iter().map(|(t, col, size)| (painter.layout_no_wrap(t, egui::FontId::proportional(size), col), col)).collect();
    let w = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    let h: f32 = galleys.iter().map(|g| g.0.size().y + 8.0).sum();
    // under the cursor and to the right; turned back inside the view near its edges
    let mut x = cp.x + 18.0;
    if x + w + 8.0 > view.right() {
        x = (cp.x - 18.0 - w).max(view.left() + 4.0);
    }
    let mut y = cp.y + 22.0;
    if y + h > view.bottom() - 4.0 {
        y = cp.y - 22.0 - h;
    }
    let top = y;
    for (g, col) in galleys {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), g.size()).expand2(egui::vec2(6.0, 3.0));
        theme::over_view_box(&painter, r, 4.0);
        painter.galley(egui::pos2(x, y), g, col);
        y += r.height() + 2.0;
    }
    theme::mark(ctx, "lift:hint", egui::Rect::from_min_max(egui::pos2(x - 6.0, top - 3.0), egui::pos2(x + w + 6.0, y)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_words() {
        assert_eq!(words(128.0), "128 (2,4 м)");
    }

    #[test]
    fn mouse_scale_has_no_jump() {
        let dh = 100.0;
        let mut prev = screen_len(0.0, dh);
        for i in 1..=2000 {
            let dv = i as f32 * 0.1;
            let now = screen_len(dv, dh);
            // a hard switch at 0.35 would jump by 65 here
            assert!((now - prev).abs() < 1.0, "jump at dv {dv}: {prev} -> {now}");
            prev = now;
        }
        // looking down the ground scale counts, side-on the upright one
        assert_eq!(screen_len(5.0, dh), dh);
        assert_eq!(screen_len(80.0, dh), 80.0);
    }

    #[test]
    fn height_follows_the_mouse_and_stays_a_block() {
        // up the screen is taller, by whole grid steps
        assert_eq!(height_for(128.0, 40.0, 2.0, Some(16.0)), 208.0);
        assert_eq!(height_for(128.0, -40.0, 2.0, Some(16.0)), 48.0);
        // never flat or turned inside out
        assert_eq!(height_for(128.0, -400.0, 2.0, Some(16.0)), 16.0);
        assert_eq!(height_for(128.0, -400.0, 2.0, None), 1.0);
        assert_eq!(height_for(128.0, 3.3, 1.0, None), 131.0);
    }

    #[test]
    fn a_new_map_drops_the_hold() {
        let a = Instant::now();
        let mut l = Lift::default();
        l.follow_map(Some(a));
        l.line = Some((Vec3::ZERO, Vec3::Y));
        l.follow_map(Some(a));
        assert!(l.line.is_some());
        l.follow_map(Some(a + std::time::Duration::from_secs(1)));
        assert!(l.line.is_none() && !l.holding());
    }
}
