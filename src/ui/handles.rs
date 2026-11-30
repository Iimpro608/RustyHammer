//! Move and turn handles over the 3D view, and dragging a thing straight by its body.
//!
//! The handles are drawn by egui above the markers and keep one size on screen. Their hit areas are wider
//! than what is drawn, and a press on them always beats picking in the world; where grab areas meet, the
//! part nearest the pointer wins. Positions here are window pixels (logical); egui draws in points, window
//! pixels divided by the interface scale. Every size is also multiplied by the handle size setting.

use std::f32::consts::TAU;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Stroke};

use super::{Tool, UiState, overlay, select_one, surface_snap, theme};
use crate::actions::{Action, Actions, TfItem};
use crate::editor::{self, Ents, Selection, ViewState};
use crate::scene::{quat_to_angles, to_source};
use crate::settings::Settings;
use crate::MainCam;

/// Arrow length, interface points.
const ARM: f32 = 110.0;
/// Grab margin around every part; the drawn line is much thinner.
const GRAB: f32 = 18.0;
const PLANE_LO: f32 = 30.0;
const PLANE_HI: f32 = 56.0;
const CENTRE: f32 = 13.0;
const RING: f32 = 125.0;
/// Around an arrow's tip the arrow keeps the press even over the selected thing's body, points.
const TIP_GRAB: f32 = 30.0;
/// A press that travels less than this is a click, not a drag.
const MOVE_PX: f32 = 5.0;

const COL: [Color32; 3] = [Color32::from_rgb(232, 86, 76), Color32::from_rgb(98, 196, 98), Color32::from_rgb(82, 152, 245)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    X,
    Y,
    Z,
    XY,
    XZ,
    YZ,
    Centre,
    Ring,
    Body,
}

impl Part {
    pub fn code(self) -> &'static str {
        match self {
            Part::X => "x",
            Part::Y => "y",
            Part::Z => "z",
            Part::XY => "xy",
            Part::XZ => "xz",
            Part::YZ => "yz",
            Part::Centre => "centre",
            Part::Ring => "ring",
            Part::Body => "body",
        }
    }
}

const AXES: [Part; 3] = [Part::X, Part::Y, Part::Z];
const PLANES: [(Part, usize, usize); 3] = [(Part::XY, 0, 1), (Part::XZ, 0, 2), (Part::YZ, 1, 2)];

/// Source X, Y, Z in the 3D view's axes.
fn axis(i: usize) -> Vec3 {
    [Vec3::X, Vec3::NEG_Z, Vec3::Y][i]
}

#[derive(Default)]
pub struct Handles {
    pub shape: Option<Shape>,
    pub hover: Option<Part>,
    pub drag: Option<Drag>,
    /// A press on a thing, until it is known whether it is a click or the start of a drag; and whether
    /// Alt was down at the press (a copy), since the drag only begins a few pixels later.
    press: Option<(Vec2, u64, bool)>,
    pub readout: Option<(Vec2, String)>,
    /// Handle size setting, as used for the shape this frame.
    pub size: f32,
    /// Draw the grab areas and the last press.
    pub debug: bool,
    /// Where the last left press in the 3D view landed and which part took it.
    pub last_press: Option<(Vec2, Option<Part>)>,
    /// When that press was: the second press of a double click belongs to the world, not to handles that
    /// the first one brought up under it.
    last_press_at: Option<std::time::Instant>,
    /// Height of the one selected thing above the surface under it, when it is raised; and a press on
    /// the tag's «на землю».
    pub above: Option<f32>,
    pub ground_req: bool,
}

impl Handles {
    /// Whether the pointer belongs to the handles this frame: the 3D view leaves its press alone.
    pub fn busy(&self) -> bool {
        self.hover.is_some() || self.drag.is_some()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Where the handles are on screen, points; the bar beside the selection keeps out of it.
    pub fn screen_box(&self, zoom: f32) -> Option<egui::Rect> {
        let s = self.shape.as_ref()?;
        let k = self.size.max(0.5);
        let mut r = egui::Rect::from_center_size(egui::pos2(s.centre.x, s.centre.y), egui::vec2(2.0 * CENTRE * k * zoom, 2.0 * CENTRE * k * zoom));
        for p in s.tips.iter().flatten().chain(s.planes.iter().flatten().flatten()).chain(s.ring.iter()) {
            r.extend_with(egui::pos2(p.x, p.y));
        }
        Some(egui::Rect::from_min_max((r.min.to_vec2() / zoom).to_pos2(), (r.max.to_vec2() / zoom).to_pos2()).expand(GRAB * k))
    }

    pub fn json(&self) -> serde_json::Value {
        let v = |p: Vec2| serde_json::json!([p.x, p.y]);
        serde_json::json!({
            "hover": self.hover.map(Part::code),
            "drag": self.drag.as_ref().map(|d| d.part.code()),
            "readout": self.readout.as_ref().map(|r| r.1.clone()),
            "size": self.size,
            "above": self.above,
            "debug": self.debug,
            "last_press": self.last_press.map(|(p, part)| serde_json::json!({"at": [p.x, p.y], "part": part.map(Part::code)})),
            "pivot": self.shape.as_ref().map(|s| to_source(s.pivot)),
            "centre": self.shape.as_ref().map(|s| v(s.centre)),
            "tips": self.shape.as_ref().map(|s| s.tips.iter().map(|t| t.map(v)).collect::<Vec<_>>()),
            "z_from": self.shape.as_ref().map(|s| s.z_from),
            "z_on_screen": self.shape.as_ref().map(|s| s.z_on_screen),
            "planes": self.shape.as_ref().map(|s| s.planes.iter().map(|q| q.map(|q| v((q[0] + q[1] + q[2] + q[3]) / 4.0))).collect::<Vec<_>>()),
            "ring": self.shape.as_ref().filter(|s| !s.ring.is_empty()).map(|s| s.ring.iter().step_by(8).map(|p| v(*p)).collect::<Vec<_>>()),
        })
    }
}

#[derive(Clone)]
pub struct Shape {
    pub pivot: Vec3,
    pub centre: Vec2,
    /// Arrow tips of Source X, Y, Z; none when that axis points at the eye.
    pub tips: [Option<Vec2>; 3],
    /// XY, XZ, YZ squares; none when seen edge-on.
    pub planes: [Option<[Vec2; 4]>; 3],
    pub ring: Vec<Vec2>,
    /// World units per window pixel at the pivot.
    pub unit: f32,
    /// The Z arrow points straight up the screen because the real one points at the eye (seen from above).
    pub z_on_screen: bool,
    /// Share of the Z arrow's length covered by the selected thing on screen; the arrow is drawn and
    /// taken only past it, the part over the thing belongs to the thing.
    pub z_from: f32,
}

pub struct Drag {
    pub part: Part,
    pivot: Vec3,
    target: Target,
    /// Grab point: on the axis as a parameter `s0`, or in the world as `anchor`.
    anchor: Vec3,
    s0: f32,
    /// Offset so far, and the offset when the grab point was last taken (modifiers re-take it).
    t: Vec3,
    base: Vec3,
    lifting: bool,
    /// Alt was held at some point: the drag lifted the thing, and it is not set down at the end.
    lifted: bool,
    /// Height by pointer travel, for a lift seen from above where no ray runs along the vertical:
    /// the window point it was taken from and world units per pixel.
    by_px: Option<(Vec2, f32, Vec2)>,
    /// Normal of the upright plane a body drag runs in when the level one runs along the view.
    facing: Option<Vec3>,
    phi: f32,
    yaw: f32,
    /// A kit piece stands flush against a neighbour on its floor: not dropped onto the surface at the end.
    against: bool,
    /// Alt was down when the drag began: copies go where it ends, the originals stay.
    copy: bool,
    /// Alt still held from that press: it lifts only once let go and pressed again.
    alt_from_press: bool,
}

enum Target {
    Ents(Vec<(u64, Entity, Transform)>),
    Brushes,
}

fn camera(world: &mut World) -> Option<(Camera, GlobalTransform)> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    q.iter(world).next().map(|(c, g)| (c.clone(), *g))
}

fn pivot(world: &World) -> Option<Vec3> {
    if let Some(p) = crate::brushes::handle_pivot(world) {
        return Some(p);
    }
    let sel = world.resource::<Selection>();
    let view = world.resource::<ViewState>();
    let ents = world.resource::<Ents>();
    let (mut sum, mut n) = (Vec3::ZERO, 0usize);
    for id in sel.ids.iter().filter(|id| !view.hidden.contains(id) && ents.roots.contains_key(id)).take(4000) {
        if let Some(p) = ents.pick.get(id) {
            sum += p.world_from_local.w_axis.truncate();
            n += 1;
        }
    }
    (n > 0).then(|| sum / n as f32)
}

fn shape(cam: &Camera, gt: &GlobalTransform, pivot: Vec3, rotate: bool, zoom: f32) -> Option<Shape> {
    let fwd = gt.forward().as_vec3();
    if (pivot - gt.translation()).dot(fwd) < 8.0 {
        return None;
    }
    let w2v = |p: Vec3| -> Option<Vec2> {
        ((p - gt.translation()).dot(fwd) > 1.0).then(|| cam.world_to_viewport(gt, p).ok()).flatten()
    };
    let c = w2v(pivot)?;
    let px = (w2v(pivot + gt.right().as_vec3())? - c).length();
    if px < 1e-5 {
        return None;
    }
    // world units for one window pixel at the pivot
    let unit = 1.0 / px;
    let k = zoom * unit;
    let mut s = Shape { pivot, centre: c, tips: [None; 3], planes: [None; 3], ring: Vec::new(), unit, z_on_screen: false, z_from: 0.22 };
    if rotate {
        let r = RING * k;
        s.ring = (0..=64).filter_map(|i| {
            let a = i as f32 / 64.0 * TAU;
            w2v(pivot + Vec3::new(a.sin(), 0.0, a.cos()) * r)
        }).collect();
        if s.ring.len() < 65 {
            s.ring.clear();
        }
        return Some(s);
    }
    for i in 0..3 {
        if let Some(t) = w2v(pivot + axis(i) * ARM * k) {
            // an axis pointing at the eye is too short to aim at
            if (t - c).length() > 0.28 * ARM * zoom {
                s.tips[i] = Some(t);
            }
        }
    }
    // seen from above the Z arrow would be a dot under the thing: it is drawn up the screen instead, so
    // lifting is never out of reach
    if s.tips[2].is_none() {
        // into the empty quarter, away from the X and Y arrows and the square between them
        let away = -[s.tips[0], s.tips[1]].iter().flatten().map(|t| (*t - c).normalize_or_zero()).sum::<Vec2>();
        let dir = if away.length() > 0.3 { away.normalize() } else { Vec2::NEG_Y };
        s.tips[2] = Some(c + dir * 0.8 * ARM * zoom);
        s.z_on_screen = true;
    }
    for (n, (_, i, j)) in PLANES.iter().enumerate() {
        let (lo, hi) = (PLANE_LO * k, PLANE_HI * k);
        let (a, b) = (axis(*i), axis(*j));
        let q = [w2v(pivot + a * lo + b * lo), w2v(pivot + a * hi + b * lo), w2v(pivot + a * hi + b * hi), w2v(pivot + a * lo + b * hi)];
        if let [Some(p0), Some(p1), Some(p2), Some(p3)] = q {
            let area = ((p2 - p0).perp_dot(p3 - p1)).abs() * 0.5;
            let full = ((PLANE_HI - PLANE_LO) * zoom).powi(2);
            if area > 0.12 * full {
                s.planes[n] = Some([p0, p1, p2, p3]);
            }
        }
    }
    Some(s)
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn in_quad(p: Vec2, q: &[Vec2; 4]) -> bool {
    let mut sign = 0.0f32;
    for i in 0..4 {
        let c = (q[(i + 1) % 4] - q[i]).perp_dot(p - q[i]);
        if c.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = c.signum();
        } else if c.signum() != sign {
            return false;
        }
    }
    true
}

/// Where an arrow's grab area starts and ends on screen.
fn arrow_span(s: &Shape, t: Vec2, k: f32) -> (Vec2, Vec2) {
    let from = if Some(t) == s.tips[2] { s.z_from } else { 0.22 };
    (s.centre + (t - s.centre) * from, t + (t - s.centre).normalize_or_zero() * 8.0 * k)
}

/// Lengthens the Z arrow past the selected things as seen on screen, so a clear part of it always sticks
/// out of a tall or near thing to lift it by.
fn clear_z(world: &World, s: &mut Shape, cam: &Camera, gt: &GlobalTransform, k: f32) {
    let Some(t) = s.tips[2] else { return };
    let dir = (t - s.centre).normalize_or_zero();
    let len = (t - s.centre).length();
    let fwd = gt.forward().as_vec3();
    let ents = world.resource::<Ents>();
    let mut reach = 0.0f32;
    for id in world.resource::<Selection>().ids.iter().take(64) {
        let Some(p) = ents.pick.get(id) else { continue };
        for i in 0..8 {
            let v = Vec3::new(if i & 1 == 0 { p.lo.x } else { p.hi.x }, if i & 2 == 0 { p.lo.y } else { p.hi.y }, if i & 4 == 0 { p.lo.z } else { p.hi.z });
            if (v - gt.translation()).dot(fwd) <= 1.0 {
                continue;
            }
            if let Ok(q) = cam.world_to_viewport(gt, v) {
                reach = reach.max((q - s.centre).dot(dir));
            }
        }
    }
    if reach <= 0.22 * len {
        return;
    }
    // at least half an arrow sticks out past the thing, inside the view; when that does not fit (a tree
    // filling the screen) the arrow keeps its length and wins over the thing along all of it
    let full = len.max(reach + 0.5 * ARM * k);
    let room = {
        let u = world.resource::<UiState>();
        u.view_rect.map(|r| {
            let (min, max) = (Vec2::new(r.min.x, r.min.y) * u.zoom, Vec2::new(r.max.x, r.max.y) * u.zoom);
            let along = |c: f32, d: f32, lo: f32, hi: f32| if d > 1e-4 { (hi - c) / d } else if d < -1e-4 { (lo - c) / d } else { f32::MAX };
            along(s.centre.x, dir.x, min.x, max.x).min(along(s.centre.y, dir.y, min.y, max.y)) - 24.0 * u.zoom
        })
    };
    if room.is_some_and(|room| full > room) {
        return;
    }
    s.tips[2] = Some(s.centre + dir * full);
    s.z_from = (reach / full).clamp(0.22, 0.9);
}

fn quad_dist(p: Vec2, q: &[Vec2; 4]) -> f32 {
    if in_quad(p, q) {
        return 0.0;
    }
    (0..4).map(|i| seg_dist(p, q[i], q[(i + 1) % 4])).fold(f32::MAX, f32::min)
}

/// The part under a window point. `k` is window pixels per handle point (interface scale times handle size).
/// Every part reaches `GRAB` past what is drawn; where those areas overlap, the nearest drawn part wins, the
/// centre first on a tie, then arrows, then squares.
fn hit(s: &Shape, p: Vec2, k: f32) -> Option<Part> {
    let grab = GRAB * k;
    if !s.ring.is_empty() {
        let d = s.ring.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min);
        return (d <= grab).then_some(Part::Ring);
    }
    let mut best: Option<(f32, u8, Part)> = None;
    let mut offer = |d: f32, rank: u8, part: Part| {
        if d <= grab && best.is_none_or(|b| d < b.0 || (d == b.0 && rank < b.1)) {
            best = Some((d, rank, part));
        }
    };
    // inside the centre disc or a plane square that part wins outright: the Z arrow
    // often projects across the XY square and would otherwise steal it
    let c = p.distance(s.centre) - CENTRE * k;
    offer(if c <= 0.0 { -2.0 } else { c }, 0, Part::Centre);
    for (i, t) in s.tips.iter().enumerate() {
        let Some(t) = t else { continue };
        let (a, b) = arrow_span(s, *t, k);
        // the drawn shaft is a few points wide: on it counts as on target
        offer((seg_dist(p, a, b) - 4.0 * k).max(0.0), 1, AXES[i]);
    }
    for (n, q) in s.planes.iter().enumerate() {
        if let Some(q) = q {
            let d = quad_dist(p, q);
            offer(if d <= 0.0 { -1.0 } else { d }, 2, PLANES[n].0);
        }
    }
    best.map(|b| b.2)
}

/// Closest point on the line through `o` along `a` to the ray, as a distance along `a`.
fn axis_param(ray: Ray3d, o: Vec3, a: Vec3) -> Option<f32> {
    let d = *ray.direction;
    let w = ray.origin - o;
    let b = a.dot(d);
    let den = 1.0 - b * b;
    if den < 1e-4 {
        return None;
    }
    Some((a.dot(w) - b * d.dot(w)) / den)
}

fn ray_plane(ray: Ray3d, o: Vec3, n: Vec3) -> Option<Vec3> {
    let d = *ray.direction;
    let den = n.dot(d);
    if den.abs() < 1e-4 {
        return None;
    }
    let t = n.dot(o - ray.origin) / den;
    (t > 0.0).then(|| ray.origin + d * t)
}

fn plane_normal(p: Part) -> Vec3 {
    match p {
        Part::XY => Vec3::Y,
        Part::XZ => Vec3::NEG_Z,
        _ => Vec3::X,
    }
}

/// A ray close to vertical: along the vertical it gives no usable height, the pointer's travel does.
fn steep(ray: Ray3d) -> bool {
    ray.direction.y.abs() > 0.9
}

fn snap(v: f32, step: f32) -> f32 {
    (v / step).round() * step
}

pub fn update(world: &mut World) {
    // drawing new water or new ground takes the mouse: a press on a thing must not grab it
    if world.resource::<crate::water::WaterDraw>().armed || world.get_resource::<crate::disp_new::TerrainDraw>().is_some_and(|d| d.armed) {
        return;
    }
    let tool = world.resource::<UiState>().tool.clone();
    let pointer = world.resource::<crate::input::Pointer>().pos;
    let over_ui = world.resource::<UiState>().over_ui;
    let zoom = world.resource::<UiState>().zoom.max(0.1);
    let size = world.resource::<Settings>().handle_size.clamp(0.5, 3.0);
    world.resource_mut::<UiState>().hd.size = size;
    let k = zoom * size;
    let buttons = world.resource::<ButtonInput<MouseButton>>().clone();
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    let cam = camera(world);
    let ray = match (pointer, cam.as_ref()) {
        (Some(p), Some((c, gt))) => c.viewport_to_world(gt, p).ok(),
        _ => None,
    };
    let rotate = tool == Tool::Rotate;

    if std::mem::take(&mut world.resource_mut::<UiState>().hd.ground_req) {
        world.resource_mut::<Actions>().push(Action::Ground { ids: None });
    }
    let above = {
        let ids: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
        match (ids.as_slice(), world.resource::<UiState>().hd.drag.is_none()) {
            ([id], true) => super::height_above(world, *id, &ids.iter().copied().collect()).filter(|h| *h > super::RESTING),
            _ => None,
        }
    };
    world.resource_mut::<UiState>().hd.above = above;

    if world.resource::<UiState>().hd.drag.is_some() {
        if keys.just_pressed(KeyCode::Escape) || buttons.just_pressed(MouseButton::Right) {
            end(world, false);
        } else if !buttons.pressed(MouseButton::Left) {
            // a move or a modifier change in the release frame is part of the drag: take it before committing
            if let (Some(r), Some(p)) = (ray, pointer) {
                drag_to(world, r, p, &keys);
            }
            end(world, true);
        } else if let (Some(r), Some(p)) = (ray, pointer) {
            drag_to(world, r, p, &keys);
        }
        let piv = world.resource::<UiState>().hd.drag.as_ref().map(|d| d.pivot + d.t);
        let s = match (piv.or_else(|| pivot(world)), cam.as_ref()) {
            (Some(pv), Some((c, gt))) => shape(c, gt, pv, rotate, k).map(|mut s| {
                clear_z(world, &mut s, c, gt, k);
                s
            }),
            _ => None,
        };
        world.resource_mut::<UiState>().hd.shape = s;
        return;
    }

    let on = matches!(tool, Tool::Select | Tool::Move | Tool::Rotate);
    let s = match (on.then(|| pivot(world)).flatten(), cam.as_ref()) {
        (Some(pv), Some((c, gt))) => shape(c, gt, pv, rotate, k).map(|mut s| {
            if crate::brushes::handle_pivot(world).is_none() {
                clear_z(world, &mut s, c, gt, k);
            }
            s
        }),
        _ => None,
    };
    let mut hover = match (&s, pointer, over_ui) {
        (Some(s), Some(p), false) => hit(s, p, k),
        _ => None,
    };
    // An arrow drawn across the selected thing gives way to the thing: a press on its body drags it over
    // the ground. The outer part of the arrow, by the tip, stays the arrow.
    // The Z arrow is taken only past the thing (clear_z), so it never gives way.
    if let (Some(part @ (Part::X | Part::Y)), Some(s), Some(p), Some(r)) = (hover, &s, pointer, ray) {
        let i = AXES.iter().position(|a| *a == part).unwrap();
        if let Some(t) = s.tips[i] {
            let along = (p - s.centre).dot(t - s.centre) / (t - s.centre).length_squared().max(1.0);
            let by_tip = along > 0.72 || p.distance(t) <= TIP_GRAB * k;
            if !by_tip && crate::brushes::handle_pivot(world).is_none() {
                let under = overlay::candidates(world, p, Some(r)).first().copied();
                if under.is_some_and(|id| world.resource::<Selection>().ids.contains(&id)) {
                    hover = None;
                }
            }
        }
    }
    let on_grip = matches!(tool, Tool::Select | Tool::Move) && pointer.is_some_and(|p| world.resource::<UiState>().grips.near(p));
    if on_grip {
        hover = None;
    }
    // Shift+click adds what is under the pointer: over another brush the selected one's handles give way,
    // or a doorway block standing in the middle of a wall could never be added to it
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if let (true, Some(_), Some(r)) = (shift, hover, ray) {
        let o = crate::scene::to_source(r.origin);
        let d = crate::scene::to_source(*r.direction);
        let other = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_ray([o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64]));
        if other.is_some_and(|(id, _)| world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.contains(&id))) {
            hover = None;
        }
    }
    {
        let mut u = world.resource_mut::<UiState>();
        u.hd.shape = s;
        u.hd.hover = hover;
    }

    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        let now = std::time::Instant::now();
        if let Some(p) = pointer {
            let mut u = world.resource_mut::<UiState>();
            let second = u.hd.last_press.zip(u.hd.last_press_at).is_some_and(|((q, part), t)| part.is_none() && q.distance(p) < 8.0 && t.elapsed().as_secs_f32() < 0.5);
            if second {
                hover = None;
                u.hd.hover = None;
            }
            u.hd.last_press = Some((p, hover));
            u.hd.last_press_at = Some(now);
        }
        if let (Some(part), Some(r)) = (hover, ray) {
            let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
            start(world, part, r, None, pointer, alt);
            world.resource_mut::<UiState>().press = None;
            return;
        } else if matches!(tool, Tool::Select | Tool::Move) && !on_grip {
            if let (Some(p), Some(r)) = (pointer, ray) {
                let under = overlay::candidates(world, p, Some(r)).first().copied();
                let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
                world.resource_mut::<UiState>().hd.press = under.map(|id| (p, id, alt));
            }
        }
    }
    let Some((p0, id, alt_at_press)) = world.resource::<UiState>().hd.press else { return };
    if !buttons.pressed(MouseButton::Left) {
        world.resource_mut::<UiState>().hd.press = None;
        return;
    }
    let (Some(p), Some((c, gt))) = (pointer, cam.as_ref()) else { return };
    if p.distance(p0) < MOVE_PX {
        return;
    }
    // the press became a drag: the thing under it moves, with the rest of the selection if it was part of it
    {
        let mut u = world.resource_mut::<UiState>();
        u.hd.press = None;
        u.press = None;
        u.overlay.pick = None;
    }
    let selected = world.resource::<Selection>().ids.contains(&id);
    let ids: Vec<u64> = if selected { world.resource::<Selection>().ids.iter().copied().collect() } else { vec![id] };
    if !selected {
        let a = select_one(Some(id), false);
        world.resource_mut::<Actions>().push(a);
    }
    let Ok(r0) = c.viewport_to_world(gt, p0) else { return };
    start(world, Part::Body, r0, Some(ids), Some(p0), alt_at_press);
    if let Some(r) = ray {
        drag_to(world, r, p, &keys);
    }
}

fn start(world: &mut World, part: Part, ray: Ray3d, ids: Option<Vec<u64>>, at: Option<Vec2>, alt_at_press: bool) {
    let brushes = ids.is_none() && crate::brushes::handle_pivot(world).is_some();
    let target = if brushes {
        crate::brushes::drag_begin(world);
        Target::Brushes
    } else {
        let ids: Vec<u64> = ids.unwrap_or_else(|| world.resource::<Selection>().ids.iter().copied().collect());
        let ents = world.resource::<Ents>();
        let view = world.resource::<ViewState>();
        let items: Vec<(u64, Entity)> = ids.iter().filter(|id| !view.hidden.contains(id)).filter_map(|id| ents.roots.get(id).map(|e| (*id, *e))).collect();
        Target::Ents(items.into_iter().filter_map(|(id, e)| world.get::<Transform>(e).map(|t| (id, e, *t))).collect())
    };
    let pivot = match &target {
        Target::Ents(v) if part == Part::Body => v.iter().map(|x| x.2.translation).sum::<Vec3>() / v.len().max(1) as f32,
        _ => pivot(world).unwrap_or(Vec3::ZERO),
    };
    // the pointer's travel stands for height only on the Z arrow drawn up the screen when the real one
    // points at the eye; an arrow seen in the view, however steep, follows the pointer's ray: perspective
    // makes a unit longer on screen as the thing comes nearer, and one factor from the press runs ahead
    let (drawn_z, unit, zdir) = world
        .resource::<UiState>()
        .hd
        .shape
        .as_ref()
        .map(|s| (s.z_on_screen, s.unit, s.tips[2].map(|t| (t - s.centre).normalize_or(Vec2::NEG_Y)).unwrap_or(Vec2::NEG_Y)))
        .unwrap_or((steep(ray), 1.0, Vec2::NEG_Y));
    let mut d = Drag { part, pivot, target, anchor: pivot, s0: 0.0, t: Vec3::ZERO, base: Vec3::ZERO, lifting: false, lifted: false, by_px: None, facing: None, phi: 0.0, yaw: 0.0, against: false, copy: false, alt_from_press: false };
    if matches!(part, Part::Centre | Part::Body) && matches!(d.target, Target::Ents(_)) {
        d.copy = alt_at_press;
        let k = world.resource::<ButtonInput<KeyCode>>();
        d.alt_from_press = alt_at_press && (k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight));
    }
    match part {
        Part::Z if drawn_z || axis_param(ray, pivot, Vec3::Y).is_none() => d.by_px = at.map(|p| (p, unit, zdir)),
        Part::X | Part::Y | Part::Z => {
            let i = AXES.iter().position(|a| *a == part).unwrap();
            d.s0 = axis_param(ray, pivot, axis(i)).unwrap_or(0.0);
        }
        Part::XY | Part::XZ | Part::YZ => d.anchor = ray_plane(ray, pivot, plane_normal(part)).unwrap_or(pivot),
        // a level plane through the thing, not the ground behind it: at a grazing view the ground
        // hit runs off by hundreds of units per pixel
        Part::Centre | Part::Body => {
            // under about 12 degrees between the eye and the thing a pixel moves it tens of units
            let off = pivot - ray.origin;
            let level = off.y.abs() > 0.2 * Vec2::new(off.x, off.z).length();
            match ray_plane(ray, pivot, Vec3::Y).filter(|_| level) {
                Some(h) => d.anchor = h,
                // the thing is near eye level and its level plane runs along the view: it is carried
                // across the screen instead, in the upright plane facing the eye
                None => {
                    let f = Vec3::new(ray.direction.x, 0.0, ray.direction.z).normalize_or(Vec3::X);
                    d.facing = Some(f);
                    d.anchor = ray_plane(ray, pivot, f).unwrap_or(pivot);
                }
            }
        }
        Part::Ring => {
            let h = ray_plane(ray, pivot, Vec3::Y).unwrap_or(pivot + Vec3::Z);
            d.phi = (h.x - pivot.x).atan2(h.z - pivot.z);
        }
    }
    let mut u = world.resource_mut::<UiState>();
    u.drag = Some(false);
    u.hd.hover = None;
    u.hd.drag = Some(d);
    // a drag means the choice is made
    u.overlay.pick = None;
}

fn drag_to(world: &mut World, ray: Ray3d, p: Vec2, keys: &ButtonInput<KeyCode>) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let (grid, snap_on, angle_snap) = {
        let v = world.resource::<ViewState>();
        (v.grid.max(1.0), v.snap || ctrl, if ctrl { 15.0 } else if v.snap { v.angle_snap } else { 0.0 })
    };
    let Some(mut d) = world.resource_mut::<UiState>().hd.drag.take() else { return };
    match d.part {
        Part::Z if d.by_px.is_some() => {
            let (p0, unit, dir) = d.by_px.unwrap();
            let mut v = (p - p0).dot(dir) * unit;
            if snap_on {
                v = snap(v, grid);
            }
            d.t = Vec3::Y * v;
        }
        Part::X | Part::Y | Part::Z => {
            let i = AXES.iter().position(|a| *a == d.part).unwrap();
            if let Some(s) = axis_param(ray, d.pivot, axis(i)) {
                let mut v = s - d.s0;
                if snap_on {
                    v = snap(v, grid);
                }
                d.t = axis(i) * v;
            }
        }
        Part::XY | Part::XZ | Part::YZ => {
            if let Some(h) = ray_plane(ray, d.pivot, plane_normal(d.part)) {
                let mut t = h - d.anchor;
                if snap_on {
                    t = Vec3::new(snap(t.x, grid), snap(t.y, grid), snap(t.z, grid));
                }
                d.t = t;
            }
        }
        Part::Centre | Part::Body => {
            if !alt {
                d.alt_from_press = false;
            }
            if alt && !d.alt_from_press {
                if !d.lifting {
                    d.lifting = true;
                    d.lifted = true;
                    d.base = d.t;
                    d.s0 = axis_param(ray, d.pivot + d.base, Vec3::Y).unwrap_or(0.0);
                    let unit = world.resource::<UiState>().hd.shape.as_ref().map(|s| s.unit).unwrap_or(1.0);
                    d.by_px = steep(ray).then_some((p, unit, Vec2::NEG_Y));
                }
                if let Some((p0, unit, dir)) = d.by_px {
                    let mut v = (p - p0).dot(dir) * unit;
                    if snap_on {
                        v = snap(v, grid);
                    }
                    d.t = d.base + Vec3::Y * v;
                } else if let Some(s) = axis_param(ray, d.pivot + d.base, Vec3::Y) {
                    let mut v = s - d.s0;
                    if snap_on {
                        v = snap(v, grid);
                    }
                    d.t = d.base + Vec3::Y * v;
                }
            } else {
                if d.lifting {
                    d.lifting = false;
                    d.by_px = None;
                    d.base = d.t;
                    d.anchor = ray_plane(ray, d.pivot + d.t, d.facing.unwrap_or(Vec3::Y)).unwrap_or(d.anchor);
                }
                if let Some(h) = ray_plane(ray, d.anchor, d.facing.unwrap_or(Vec3::Y)) {
                    let mut m = h - d.anchor;
                    m.y = 0.0;
                    if shift {
                        // along whichever ground axis the drag has gone further
                        let full = d.base + m;
                        if full.x.abs() >= full.z.abs() {
                            m.z = -d.base.z;
                        } else {
                            m.x = -d.base.x;
                        }
                    }
                    let mut t = d.base + m;
                    if snap_on {
                        t.x = snap(t.x, grid);
                        t.z = snap(t.z, grid);
                    }
                    d.t = t;
                }
            }
        }
        Part::Ring => {
            if let Some(h) = ray_plane(ray, d.pivot, Vec3::Y) {
                let phi = (h.x - d.pivot.x).atan2(h.z - d.pivot.z);
                let mut dp = phi - d.phi;
                if dp > TAU / 2.0 {
                    dp -= TAU;
                } else if dp < -TAU / 2.0 {
                    dp += TAU;
                }
                d.phi = phi;
                d.yaw += dp;
            }
        }
    }
    let carried = matches!(d.part, Part::Centre | Part::Body) && !d.lifting;
    // R turns a carried thing a quarter, Shift+R an eighth
    if carried && keys.just_pressed(KeyCode::KeyR) {
        d.yaw += if shift { TAU / 8.0 } else { TAU / 4.0 };
    }
    let yaw = shown_yaw(&d, angle_snap);
    d.against = false;
    let kit = if carried && !ctrl && super::kitbar::building() { kit_snap(world, &d, yaw) } else { None };
    if let Some(h) = &kit {
        d.t += h.by;
        d.against = h.against;
    }
    crate::kit::set_last(kit);
    if d.copy {
        crate::kit::set_stay(start_boxes(world, &d));
    }
    apply(world, &d, yaw);
    let readout = if d.part == Part::Ring {
        format!("поворот {:+.0}°", yaw.to_degrees())
    } else {
        // rounded before printing, so a hair below zero does not show as "-0"
        let s = to_source(d.t).map(|v| v.round() + 0.0);
        let len = d.t.length();
        format!("{}сдвиг  X {:+.0}  Y {:+.0}  Z {:+.0}   ·   {:.0} ед. ({:.1} м)", if d.copy { "копия · " } else { "" }, s[0], s[1], s[2], len, len / crate::tools::UNITS_PER_M)
    };
    let mut u = world.resource_mut::<UiState>();
    u.hd.readout = Some((p, readout));
    u.hd.drag = Some(d);
}

/// Kit pieces carried by their body: the whole group's box after this move, pulled against the pieces around it.
/// None when no carried model is a kit piece.
fn kit_snap(world: &World, d: &Drag, yaw: f32) -> Option<crate::kit::Hit> {
    let Target::Ents(items) = &d.target else { return None };
    let rot = Quat::from_rotation_y(yaw);
    let ents = world.resource::<Ents>();
    let (mut lo, mut hi, mut step) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN), None::<f32>);
    for (id, _, st) in items {
        let p = ents.pick.get(id).filter(|p| p.model.is_some())?;
        let tf = Transform { translation: rot * (st.translation - d.pivot) + d.pivot + d.t, rotation: rot * st.rotation, scale: st.scale };
        let (a, b) = crate::pick::transform_aabb(&tf.to_matrix(), p.local_min, p.local_max);
        lo = lo.min(a);
        hi = hi.max(b);
        if let Some(g) = crate::kit::step_of(a, b) {
            step = Some(step.map_or(g, |s: f32| s.max(g)));
        }
    }
    let g = step?;
    let skip = items.iter().map(|x| x.0).collect();
    let around = crate::kit::around(world, lo, hi, &skip);
    Some(crate::kit::snap(lo, hi, g, &around))
}

/// World boxes of the dragged things where the drag began; a thing without a model gets a small cube.
fn start_boxes(world: &World, d: &Drag) -> Vec<(Vec3, Vec3)> {
    let Target::Ents(items) = &d.target else { return Vec::new() };
    let ents = world.resource::<Ents>();
    items
        .iter()
        .map(|(id, _, st)| match ents.pick.get(id).filter(|p| p.model.is_some()) {
            Some(p) => crate::pick::transform_aabb(&st.to_matrix(), p.local_min, p.local_max),
            None => (st.translation - Vec3::splat(8.0), st.translation + Vec3::splat(8.0)),
        })
        .collect()
}

fn shown_yaw(d: &Drag, step_deg: f32) -> f32 {
    if step_deg > 0.0 {
        snap(d.yaw.to_degrees(), step_deg).to_radians()
    } else {
        d.yaw
    }
}

fn apply(world: &mut World, d: &Drag, yaw: f32) {
    let rot = Quat::from_rotation_y(yaw);
    match &d.target {
        Target::Brushes => crate::brushes::drag_apply(world, d.pivot, rot, d.t),
        Target::Ents(items) => {
            for (_, e, st) in items {
                if let Some(mut tf) = world.get_mut::<Transform>(*e) {
                    tf.translation = rot * (st.translation - d.pivot) + d.pivot + d.t;
                    tf.rotation = rot * st.rotation;
                }
            }
        }
    }
}

fn end(world: &mut World, commit: bool) {
    let Some(d) = world.resource_mut::<UiState>().hd.drag.take() else { return };
    {
        let mut u = world.resource_mut::<UiState>();
        u.drag = None;
        u.hd.readout = None;
    }
    let angle_snap = {
        let keys = world.resource::<ButtonInput<KeyCode>>();
        let v = world.resource::<ViewState>();
        if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight) { 15.0 } else if v.snap { v.angle_snap } else { 0.0 }
    };
    let yaw = shown_yaw(&d, angle_snap);
    match d.target {
        Target::Brushes => crate::brushes::drag_end(world, d.pivot, Quat::from_rotation_y(yaw), d.t, commit),
        Target::Ents(items) => {
            if !commit {
                for (_, e, st) in &items {
                    if let Some(mut tf) = world.get_mut::<Transform>(*e) {
                        *tf = *st;
                    }
                }
                return;
            }
            let mut out = Vec::new();
            for (id, e, _) in &items {
                let Some(tf) = world.get::<Transform>(*e).copied() else { continue };
                let Some(ent) = world.resource::<editor::Editor>().doc.get(*id).cloned() else { continue };
                let old = editor::ent_transform(&ent);
                let pos_changed = old.translation.distance(tf.translation) > 0.01;
                let rot_changed = old.rotation.angle_between(tf.rotation) > 1e-4;
                if !(pos_changed || rot_changed) {
                    continue;
                }
                out.push(TfItem { id: *id, origin: pos_changed.then(|| to_source(tf.translation)), angles: rot_changed.then(|| quat_to_angles(tf.rotation)), scale: None });
            }
            if out.is_empty() {
                return;
            }
            // along an arrow or the ground square the thing may drop onto what is under it; lifting is meant
            if !d.against && (world.resource::<Settings>().surface_snap && matches!(d.part, Part::X | Part::Y | Part::XY) || (matches!(d.part, Part::Centre | Part::Body) && !d.lifted)) {
                surface_snap(world, &mut out);
            }
            if d.copy {
                // the originals go back; copies stand where the drag ended
                for (_, e, st) in &items {
                    if let Some(mut tf) = world.get_mut::<Transform>(*e) {
                        *tf = *st;
                    }
                }
                world.resource_mut::<Actions>().push(Action::CopyTo { items: out });
            } else {
                world.resource_mut::<Actions>().push(Action::Transform { items: out });
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ drawing

fn lighten(c: Color32) -> Color32 {
    let f = |v: u8| v.saturating_add(((255 - v) as f32 * 0.45) as u8);
    Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
}

/// What dragging this part does, in words for the label beside it.
fn part_hint(p: Part) -> &'static str {
    match p {
        Part::X => "тянуть вдоль X",
        Part::Y => "тянуть вдоль Y",
        Part::Z => "поднять или опустить",
        Part::XY => "двигать по земле",
        Part::XZ => "двигать в стене X–Z",
        Part::YZ => "двигать в стене Y–Z",
        Part::Centre | Part::Body => "двигать по земле за мышью · Alt при нажатии — копия, Alt в пути — выше/ниже",
        Part::Ring => "повернуть",
    }
}

fn label(painter: &egui::Painter, at: egui::Pos2, text: &str, col: Color32, view: egui::Rect) {
    let g = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), Color32::WHITE);
    let mut r = egui::Rect::from_min_size(at, g.size()).expand2(egui::vec2(7.0, 3.0));
    let dx = (view.max.x - 4.0 - r.max.x).min(0.0) + (view.min.x + 4.0 - r.min.x).max(0.0);
    let dy = (view.max.y - 4.0 - r.max.y).min(0.0) + (view.min.y + 4.0 - r.min.y).max(0.0);
    r = r.translate(egui::vec2(dx, dy));
    painter.rect(r, 5.0, Color32::from_rgba_unmultiplied(20, 21, 24, 235), Stroke::new(1.5, col), egui::StrokeKind::Inside);
    painter.galley(r.min + egui::vec2(7.0, 3.0), g, Color32::WHITE);
}

pub fn paint(ctx: &egui::Context, h: &mut Handles, zoom: f32, view: egui::Rect) {
    if let (Some(a), Some(s), None) = (h.above, &h.shape, &h.drag) {
        // a raised thing says so, and is set down with one click
        let at = egui::pos2(s.centre.x / zoom, s.centre.y / zoom) + egui::vec2(-20.0, 22.0) * h.size.max(0.5);
        let mut down = false;
        egui::Area::new(egui::Id::new("lift_tag")).order(egui::Order::Middle).pivot(egui::Align2::RIGHT_TOP).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::new().fill(Color32::from_rgba_unmultiplied(20, 21, 24, 225)).corner_radius(5).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.label(egui::RichText::new(format!("над землёй: {}", crate::names::num(a as f64, 0))).size(12.5).color(theme::TEXT));
                    theme::mark(ui.ctx(), "lift:tag", r.rect);
                    let b = ui.small_button("на землю").on_hover_text("Опустить на то, что под ней (End)");
                    theme::mark(ui.ctx(), "lift:ground", b.rect);
                    down = b.clicked();
                });
            });
        });
        h.ground_req |= down;
    }
    let h = &*h;
    let Some(s) = &h.shape else { return };
    let sz = h.size.max(0.5);
    match (&h.drag, h.hover) {
        (Some(_), _) => ctx.set_cursor_icon(egui::CursorIcon::Grabbing),
        (None, Some(_)) => ctx.set_cursor_icon(egui::CursorIcon::Grab),
        _ => {}
    }
    // the ring can be wider than the view; the panels stay on top of it
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("wf_handles"))).with_clip_rect(view);
    let pt = |p: Vec2| egui::pos2(p.x / zoom, p.y / zoom);
    let active = h.drag.as_ref().map(|d| d.part).or(h.hover);
    let shadow = Color32::from_black_alpha(150);
    let c = pt(s.centre);
    let mut hint: Option<(egui::Pos2, Color32)> = None;
    if !s.ring.is_empty() {
        let on = active == Some(Part::Ring);
        let pts: Vec<egui::Pos2> = s.ring.iter().map(|p| pt(*p)).collect();
        if on {
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(18.0 * sz, theme::ACCENT.gamma_multiply(0.25))));
        }
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(if on { 10.0 } else { 7.0 } * sz, shadow)));
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(if on { 7.0 } else { 4.0 } * sz, if on { lighten(theme::ACCENT) } else { theme::ACCENT })));
        if on && h.drag.is_none() {
            let top = pts.iter().copied().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(c);
            hint = Some((top + egui::vec2(10.0, -26.0), theme::ACCENT));
        }
        if let Some(d) = h.drag.as_ref().filter(|d| d.part == Part::Ring) {
            // where the turn started and where it is now
            let n = s.ring.len() - 1;
            let at = |a: f32| {
                let i = ((a.rem_euclid(TAU) / TAU) * n as f32).round() as usize % n;
                pt(s.ring[i])
            };
            let a0 = d.phi - d.yaw;
            painter.line_segment([c, at(a0)], Stroke::new(1.5, theme::TEXT_DIM));
            painter.line_segment([c, at(d.phi)], Stroke::new(2.5, theme::ACCENT));
        }
        painter.circle_filled(c, 4.0 * sz, theme::ACCENT);
    } else {
        for (n, q) in s.planes.iter().enumerate() {
            let Some(q) = q else { continue };
            let (part, i, j) = PLANES[n];
            let k = 3 - i - j;
            let on = active == Some(part);
            let col = COL[k];
            let fill = if on { Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 200) } else { Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 90) };
            let poly: Vec<egui::Pos2> = q.iter().map(|p| pt(*p)).collect();
            painter.add(egui::Shape::convex_polygon(poly.clone(), fill, Stroke::new(if on { 3.0 } else { 1.0 }, if on { Color32::WHITE } else { col })));
            if on && h.drag.is_none() {
                let mid = poly.iter().fold(egui::Vec2::ZERO, |a, p| a + p.to_vec2()) / 4.0;
                hint = Some((mid.to_pos2() + egui::vec2(16.0, -10.0), col));
            }
        }
        let mut order: Vec<usize> = (0..3).filter(|i| s.tips[*i].is_some()).collect();
        // the active arrow last, on top
        order.sort_by_key(|i| active == Some(AXES[*i]));
        for i in order {
            let tip = pt(s.tips[i].unwrap());
            let dir = (tip - c).normalized();
            let on = active == Some(AXES[i]);
            let col = if on { lighten(COL[i]) } else { COL[i] };
            let w = if on { 8.0 } else { 4.5 } * sz;
            let cone = 17.0 * sz;
            let mut from = c + dir * (CENTRE + 3.0) * sz;
            if i == 2 && s.z_from > 0.23 {
                // over the thing only a thin lead; the arrow proper starts past it
                let start = c + (tip - c) * s.z_from;
                painter.line_segment([from, start], Stroke::new(1.5 * sz, col.gamma_multiply(0.7)));
                from = start;
            }
            let base = tip - dir * cone;
            if on {
                // a soft wide glow so the grabbed arrow cannot be mistaken
                painter.line_segment([from, tip], Stroke::new(w + 14.0 * sz, COL[i].gamma_multiply(0.3)));
            }
            painter.line_segment([from, base], Stroke::new(w + 3.0, shadow));
            painter.line_segment([from, base], Stroke::new(w, col));
            let side = egui::vec2(-dir.y, dir.x) * (if on { 10.0 } else { 7.0 }) * sz;
            let tri = vec![tip + dir * 1.5, base + side * 1.25, base - side * 1.25];
            painter.add(egui::Shape::convex_polygon(tri.clone(), shadow, Stroke::NONE));
            painter.add(egui::Shape::convex_polygon(vec![tip, base + side, base - side], col, Stroke::NONE));
            let letter = ["X", "Y", "Z"][i];
            painter.text(tip + dir * 11.0 * sz, egui::Align2::CENTER_CENTER, letter, egui::FontId::proportional(12.0 * sz.max(1.0)), if on { Color32::WHITE } else { col });
            if on && h.drag.is_none() {
                hint = Some((tip + dir * 18.0 * sz + egui::vec2(4.0, -8.0), COL[i]));
            }
        }
        let on = active == Some(Part::Centre) || active == Some(Part::Body);
        if on {
            painter.circle_filled(c, (CENTRE + 7.0) * sz, theme::ACCENT.gamma_multiply(0.3));
        }
        painter.circle(c, CENTRE * sz, if on { theme::ACCENT } else { Color32::from_rgba_unmultiplied(20, 21, 24, 200) }, Stroke::new(2.5, if on { Color32::WHITE } else { Color32::from_gray(225) }));
        if active == Some(Part::Centre) && h.drag.is_none() {
            hint = Some((c + egui::vec2(18.0, -30.0) * sz, theme::ACCENT));
        }
    }
    if let (Some((at, col)), Some(part)) = (hint, h.hover) {
        let lp = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wf_handles_hint")));
        label(&lp, at, part_hint(part), col, view);
    }
    if h.debug {
        paint_debug(ctx, h, s, zoom, view);
    }
    if let Some((p, text)) = &h.readout {
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wf_handles_readout")));
        let galley = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(14.0), theme::TEXT);
        let mut at = pt(*p) + egui::vec2(18.0, 20.0);
        if at.x + galley.size().x + 10.0 > view.max.x {
            at.x = pt(*p).x - 18.0 - galley.size().x;
        }
        if at.y + galley.size().y + 6.0 > view.max.y {
            at.y = pt(*p).y - 20.0 - galley.size().y;
        }
        let r = egui::Rect::from_min_size(at, galley.size()).expand2(egui::vec2(8.0, 4.0));
        painter.rect_filled(r, 5.0, Color32::from_rgba_unmultiplied(20, 21, 24, 235));
        painter.galley(at, galley, theme::TEXT);
    }
}

/// The grab areas as they are tested, and the last press with the part it went to.
fn paint_debug(ctx: &egui::Context, h: &Handles, s: &Shape, zoom: f32, view: egui::Rect) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wf_handles_debug"))).with_clip_rect(view);
    let k = zoom * h.size.max(0.5);
    let pt = |v: Vec2| egui::pos2(v.x / zoom, v.y / zoom);
    let grab = GRAB * k / zoom;
    let zone = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 60);
    if !s.ring.is_empty() {
        p.add(egui::Shape::line(s.ring.iter().map(|v| pt(*v)).collect(), Stroke::new(2.0 * grab, zone(theme::ACCENT))));
    } else {
        p.circle_filled(pt(s.centre), CENTRE * k / zoom + grab, zone(Color32::WHITE));
        for (i, t) in s.tips.iter().enumerate() {
            let Some(t) = t else { continue };
            let (a, b) = arrow_span(s, *t, k);
            let r = grab + 4.0 * k / zoom;
            p.line_segment([pt(a), pt(b)], Stroke::new(2.0 * r, zone(COL[i])));
            p.circle_filled(pt(a), r, zone(COL[i]));
            p.circle_filled(pt(b), r, zone(COL[i]));
        }
        for (n, q) in s.planes.iter().enumerate() {
            let Some(q) = q else { continue };
            let (_, i, j) = PLANES[n];
            let col = COL[3 - i - j];
            let poly: Vec<egui::Pos2> = q.iter().map(|v| pt(*v)).collect();
            let mut ring = poly.clone();
            ring.push(poly[0]);
            p.add(egui::Shape::line(ring, Stroke::new(2.0 * grab, zone(col))));
        }
    }
    if let Some((at, part)) = h.last_press {
        let q = pt(at);
        let col = if part.is_some() { Color32::from_rgb(120, 255, 140) } else { Color32::from_rgb(255, 120, 120) };
        p.line_segment([q - egui::vec2(9.0, 0.0), q + egui::vec2(9.0, 0.0)], Stroke::new(2.0, col));
        p.line_segment([q - egui::vec2(0.0, 9.0), q + egui::vec2(0.0, 9.0)], Stroke::new(2.0, col));
        p.text(q + egui::vec2(12.0, 10.0), egui::Align2::LEFT_TOP, part.map(Part::code).unwrap_or("мимо"), egui::FontId::monospace(12.0), col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// X to the right, Y up the screen, Z drawn short towards the eye.
    fn flat() -> Shape {
        let c = Vec2::new(500.0, 500.0);
        let sq = |ax: Vec2, ay: Vec2| [c + ax * PLANE_LO + ay * PLANE_LO, c + ax * PLANE_HI + ay * PLANE_LO, c + ax * PLANE_HI + ay * PLANE_HI, c + ax * PLANE_LO + ay * PLANE_HI];
        Shape {
            pivot: Vec3::ZERO,
            centre: c,
            tips: [Some(c + Vec2::X * ARM), Some(c - Vec2::Y * ARM), Some(c + Vec2::new(-0.3, 0.3) * ARM)],
            planes: [Some(sq(Vec2::X, -Vec2::Y)), None, None],
            ring: Vec::new(),
            unit: 1.0,
            z_on_screen: false,
            z_from: 0.22,
        }
    }

    #[test]
    fn nearest_part_wins() {
        let s = flat();
        let c = s.centre;
        assert_eq!(hit(&s, c, 1.0), Some(Part::Centre));
        assert_eq!(hit(&s, c + Vec2::new(80.0, 15.0), 1.0), Some(Part::X));
        assert_eq!(hit(&s, c + Vec2::new(80.0, 21.0), 1.0), Some(Part::X));
        assert_eq!(hit(&s, c + Vec2::new(43.0, -43.0), 1.0), Some(Part::XY));
        // between the X arrow and the square: whichever is closer
        assert_eq!(hit(&s, c + Vec2::new(45.0, -9.0), 1.0), Some(Part::X));
        assert_eq!(hit(&s, c + Vec2::new(45.0, -24.0), 1.0), Some(Part::XY));
        // just past the tip still takes the arrow
        assert_eq!(hit(&s, c + Vec2::new(ARM + 20.0, 0.0), 1.0), Some(Part::X));
        assert_eq!(hit(&s, c + Vec2::new(300.0, 300.0), 1.0), None);
    }

    #[test]
    fn square_beats_arrow_across_it() {
        let mut s = flat();
        let c = s.centre;
        s.tips[2] = Some(c + Vec2::new(90.0, -90.0));
        assert_eq!(hit(&s, c + Vec2::new(43.0, -43.0), 1.0), Some(Part::XY));
        assert_eq!(hit(&s, c + Vec2::new(85.0, -85.0), 1.0), Some(Part::Z));
    }

    #[test]
    fn grab_area_scales() {
        let s = flat();
        assert_eq!(hit(&s, s.centre + Vec2::new(80.0, 30.0), 1.0), None);
        let mut big = flat();
        let c = big.centre;
        for t in big.tips.iter_mut().flatten() {
            *t = c + (*t - c) * 1.5;
        }
        big.planes = [None, None, None];
        assert_eq!(hit(&big, c + Vec2::new(120.0, 30.0), 1.5), Some(Part::X));
    }
}
