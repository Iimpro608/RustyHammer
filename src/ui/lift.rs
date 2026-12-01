//! Height while placing. With a ghost under the cursor («Поставить», «Свет», «Блок») holding Alt pins the ghost
//! over the ground point it was at, and moving the mouse up or down lifts or lowers it, by grid steps unless Ctrl
//! is held. Letting Alt go keeps the height: the ghost follows the cursor again that much above the ground, and
//! the next things of the same tool go up there too until the height is reset — a short tap of Alt, or «На землю»
//! on the chip that shows while a height is set. Only the interface changes here; the click that puts the thing
//! down is the one undo step, as before.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tool, UiState, theme};
use crate::MainCam;
use crate::editor::ViewState;

/// Furthest a thing goes up or down from the ground this way, Source units.
const LIMIT: f32 = 16384.0;
/// Alt let go this soon, with the mouse still, resets the height.
const TAP: Duration = Duration::from_millis(500);
/// Window points the mouse may wander during a tap.
const TAP_PX: f32 = 3.0;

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

    fn idx(self) -> usize {
        self as usize
    }

    pub fn code(self) -> &'static str {
        match self {
            Which::Place => "place",
            Which::Light => "light",
            Which::Block => "block",
        }
    }
}

/// Alt is down: where the thing is pinned and how the mouse maps to height.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    which: Which,
    /// Ground point and normal under the cursor when Alt went down.
    hit: (Vec3, Vec3),
    px0: Vec2,
    base: f32,
    /// World units per window point of vertical mouse travel.
    unit: f32,
    at: Instant,
    moved: bool,
    /// Another key or a button went down during the hold: letting Alt go is then no tap.
    used: bool,
    /// «Блок»: the base being dragged, as it was when Alt went down.
    pub block: Option<([f64; 3], [f64; 3], [bool; 4])>,
}

#[derive(Default)]
pub struct Lift {
    by: [f32; 3],
    pub hold: Option<Hold>,
    /// The ground point and the lifted one this frame, for the line between them.
    pub line: Option<(Vec3, Vec3)>,
    /// The map the heights were set on (`Loaded::at`).
    map: Option<Instant>,
}

impl Lift {
    /// Heights belong to one map: another one opened or made starts everything on the ground.
    pub fn follow_map(&mut self, at: Option<Instant>) {
        if self.map != at {
            *self = Lift { map: at, ..Default::default() };
        }
    }

    pub fn by(&self, w: Which) -> f32 {
        self.by[w.idx()]
    }

    pub fn reset(&mut self, w: Which) {
        self.by[w.idx()] = 0.0;
        self.hold = None;
    }

    pub fn holding(&self) -> bool {
        self.hold.is_some()
    }

    pub fn json(&self, tool: &Tool) -> serde_json::Value {
        let w = Which::of(tool);
        serde_json::json!({
            "tool": w.map(|w| w.code()),
            "by": w.map(|w| self.by(w)),
            "holding": self.hold.is_some(),
            "all": {"place": self.by[0], "light": self.by[1], "block": self.by[2]},
            "line": self.line.map(|(a, b)| [crate::scene::to_source(a), crate::scene::to_source(b)]),
        })
    }
}

/// Height in words: «+48 (0,9 м)».
pub fn words(v: f32) -> String {
    let m = crate::names::num((v / crate::tools::UNITS_PER_M) as f64, 1);
    format!("{}{} ({m} м)", if v > 0.0 { "+" } else { "" }, crate::names::num(v as f64, 0))
}

/// World units one window point of vertical mouse travel lifts a thing at `at`: up the screen as fast as the
/// cursor where the vertical shows on screen, by the ground's scale where it does not (looking straight down).
fn unit_at(world: &mut World, at: Vec3) -> f32 {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let Ok((cam, gt)) = q.single(world) else { return 1.0 };
    let side = gt.right().as_vec3();
    let (Ok(a), Ok(up), Ok(across)) = (cam.world_to_viewport(gt, at), cam.world_to_viewport(gt, at + Vec3::Y * 64.0), cam.world_to_viewport(gt, at + side * 64.0)) else { return 1.0 };
    64.0 / screen_len((up - a).length(), (across - a).length())
}

/// Window points that 64 units of height take, from how long 64 units look upright (`dv`) and across (`dh`).
/// The vertical fades in between a quarter and 0.45 of the across length, so tilting the camera never
/// makes the same mouse move suddenly lift several times more.
fn screen_len(dv: f32, dh: f32) -> f32 {
    let t = ((dv / dh.max(1e-3) - 0.25) / 0.2).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    (dh + (dv - dh) * t).max(1e-3)
}

/// One frame of a placing tool: starts, follows and ends the Alt hold. Returns the ground hit the tool should
/// use — the pinned one while Alt is down.
pub fn frame(world: &mut World, which: Which, hit: Option<(Vec3, Vec3)>, over_ui: bool) -> Option<(Vec3, Vec3)> {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let other = keys.get_just_pressed().any(|k| !matches!(k, KeyCode::AltLeft | KeyCode::AltRight)) || world.resource::<ButtonInput<MouseButton>>().get_just_pressed().next().is_some();
    let pointer = world.resource::<crate::input::Pointer>().pos;
    let step = {
        let v = world.resource::<ViewState>();
        (v.snap && !ctrl).then(|| if which == Which::Block { v.block_grid() } else { v.grid }.max(1.0))
    };
    let mut lift = std::mem::take(&mut world.resource_mut::<UiState>().lift);
    lift.line = None;
    if lift.hold.is_some_and(|h| h.which != which) {
        lift.hold = None;
    }
    let mut said = None;
    if let Some(h) = lift.hold.as_mut() {
        h.used |= other;
        if !alt {
            if !h.moved && !h.used && h.at.elapsed() < TAP && lift.by[which.idx()] != 0.0 {
                lift.by[which.idx()] = 0.0;
                said = Some("Высота сброшена: снова на земле");
            }
            lift.hold = None;
        } else if let Some(p) = pointer {
            h.moved |= (p - h.px0).length() > TAP_PX;
            let raw = h.base + (h.px0.y - p.y) * h.unit;
            let v = match step {
                Some(s) => (raw / s).round() * s,
                None => raw.round(),
            };
            lift.by[which.idx()] = v.clamp(-LIMIT, LIMIT) + 0.0;
        }
    } else if alt && !over_ui {
        if let (Some(h), Some(p)) = (hit, pointer) {
            let base = lift.by[which.idx()];
            // taken once: the camera may move during the hold, the feel of the mouse should not
            let unit = unit_at(world, h.0 + Vec3::Y * base);
            lift.hold = Some(Hold { which, hit: h, px0: p, base, unit, at: Instant::now(), moved: false, used: false, block: None });
        }
    }
    let out = lift.hold.map(|h| h.hit).or(hit);
    let holding = lift.hold.is_some();
    world.resource_mut::<UiState>().lift = lift;
    if holding {
        world.resource_mut::<UiState>().hit = out;
    }
    if let Some(s) = said {
        world.resource_mut::<crate::actions::Actions>().last_ui = Some(s.into());
    }
    out
}

/// Not a placing tool: no hold, no line.
pub fn idle(u: &mut UiState) {
    u.lift.hold = None;
    u.lift.line = None;
}

/// The thin line from the ground up to the lifted thing.
pub fn gizmos(l: &Lift, g: &mut Gizmos) {
    let Some((a, b)) = l.line else { return };
    let c = Color::srgb(0.98, 0.82, 0.45);
    g.line(a, b, c);
    g.line(a - Vec3::X * 10.0, a + Vec3::X * 10.0, c);
    g.line(a - Vec3::Z * 10.0, a + Vec3::Z * 10.0, c);
}

/// Over the 3D view: the chip that says a height is set (with the way back to the ground) and, next to the
/// cursor, the height while Alt is down and the one line on what to press.
pub fn overlay(ctx: &egui::Context, u: &mut UiState, view: egui::Rect, hints: bool) {
    let Some(which) = Which::of(&u.tool) else { return };
    let by = u.lift.by(which);
    if by != 0.0 {
        let mut down = false;
        let r = egui::Area::new(egui::Id::new("lift_chip")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_TOP).fixed_pos(egui::pos2(view.center().x, view.top() + 10.0)).constrain_to(view).show(ctx, |ui| {
            theme::over_view_frame().inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let what = match which {
                        Which::Place => "Вещи встанут выше земли",
                        Which::Light => "Свет встанет выше обычного",
                        Which::Block => "Блоки встанут выше земли",
                    };
                    let t = ui.label(egui::RichText::new(format!("Высота {}", words(by))).size(13.5).color(theme::ACCENT)).on_hover_text(format!("{what}: на столько единиц. Alt + мышь вверх-вниз — поменять, короткое нажатие Alt — на землю"));
                    theme::mark(ui.ctx(), "lift:chip_text", t.rect);
                    let b = ui.button("На землю").on_hover_text("Следующие встанут на землю, как обычно (или коротко нажмите Alt)");
                    theme::mark(ui.ctx(), "lift:reset", b.rect);
                    down = b.clicked();
                });
            });
        });
        theme::mark(ctx, "lift:chip", r.response.rect);
        if down {
            u.lift.reset(which);
        }
    }
    let Some(c) = u.cursor else { return };
    let zoom = u.zoom.max(0.1);
    let cp = egui::pos2(c.x / zoom, c.y / zoom);
    if u.over_ui || !view.contains(cp) {
        return;
    }
    let mut lines: Vec<(String, egui::Color32, f32)> = Vec::new();
    if u.lift.holding() {
        lines.push((format!("Высота {}", words(u.lift.by(which))), theme::TEXT, 14.0));
        lines.push(("мышь вверх-вниз · Ctrl — без шага · отпустите Alt — высота останется".into(), theme::OVER_VIEW_DIM, 12.0));
    } else if hints {
        let what = match which {
            Which::Block => "тяните — блок",
            _ => "щелчок — поставить",
        };
        lines.push((format!("{what} · зажмите Alt и ведите мышь вверх-вниз — высота · Esc — хватит"), theme::OVER_VIEW_DIM, 12.0));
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
        assert_eq!(words(48.0), "+48 (0,9 м)");
        assert!(words(-16.0).starts_with("-16 ("), "{}", words(-16.0));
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
    fn heights_stay_with_their_map() {
        let a = Instant::now();
        let mut l = Lift::default();
        l.follow_map(Some(a));
        l.by = [48.0, 16.0, 64.0];
        l.follow_map(Some(a));
        assert_eq!(l.by(Which::Place), 48.0);
        l.follow_map(Some(a + Duration::from_secs(1)));
        assert_eq!(l.by, [0.0; 3]);
        assert!(!l.holding());
    }
}
