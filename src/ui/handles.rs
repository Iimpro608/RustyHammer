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
use crate::names;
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
    /// The ring about the vertical (yaw).
    Ring,
    /// The pitch and roll rings: world Source Y/X for blocks, local side/forward axes for point things.
    Pitch,
    Roll,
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
            Part::Pitch => "ring_pitch",
            Part::Roll => "ring_roll",
            Part::Body => "body",
        }
    }
}

const AXES: [Part; 3] = [Part::X, Part::Y, Part::Z];
/// Rings by the Source axis they turn about: roll about X, pitch about Y, yaw about Z; each is drawn in
/// the colour of that axis's arrow.
const RINGS: [Part; 3] = [Part::Roll, Part::Pitch, Part::Ring];

fn ring_of(p: Part) -> Option<usize> {
    RINGS.iter().position(|r| *r == p)
}

/// Which of the Source `angles` (pitch, yaw, roll) a ring changes.
const RING_ANGLE: [usize; 3] = [2, 0, 1];
const PLANES: [(Part, usize, usize); 3] = [(Part::XY, 0, 1), (Part::XZ, 0, 2), (Part::YZ, 1, 2)];

/// Source X, Y, Z in the 3D view's axes.
fn axis(i: usize) -> Vec3 {
    [Vec3::X, Vec3::NEG_Z, Vec3::Y][i]
}

const WORLD_AXES: [Vec3; 3] = [Vec3::X, Vec3::NEG_Z, Vec3::Y];

/// The arrows' directions in the 3D view: the selection's frame, the same axes «Расставить» goes along. A
/// selection standing turned about the vertical gets its own X and Y; Z is always up.
fn move_axes(world: &World) -> [Vec3; 3] {
    let f = crate::arrange::frame(world);
    if !f.turned() {
        return WORLD_AXES;
    }
    [0, 1, 2].map(|k| Vec3::from_array(crate::scene::to_bevy(f.axis(k))))
}

fn turned(axes: &[Vec3; 3]) -> bool {
    *axes != WORLD_AXES
}

/// The drag goes along turned arrows: off the world's axes.
fn off_world(d: &Drag) -> bool {
    turned(&d.axes) && matches!(d.part, Part::X | Part::Y | Part::XY | Part::XZ | Part::YZ)
}

impl Handles {
    /// Lets go of a drag or a press without doing anything.
    pub fn drop_held(&mut self) {
        self.drag = None;
        self.press = None;
    }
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
    /// What the snapping does in the drag going on, for the status line.
    pub drag_hint: Option<String>,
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
        for p in s.tips.iter().flatten().chain(s.planes.iter().flatten().flatten()).chain(s.rings.iter().flatten()) {
            r.extend_with(egui::pos2(p.x, p.y));
        }
        Some(egui::Rect::from_min_max((r.min.to_vec2() / zoom).to_pos2(), (r.max.to_vec2() / zoom).to_pos2()).expand(GRAB * k))
    }

    pub fn json(&self) -> serde_json::Value {
        let v = |p: Vec2| serde_json::json!([p.x, p.y]);
        let ring = |i: usize| self.shape.as_ref().filter(|s| !s.rings[i].is_empty()).map(|s| s.rings[i].iter().step_by(8).map(|p| v(*p)).collect::<Vec<_>>());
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
            "ring": ring(2),
            "ring_pitch": ring(1),
            "ring_roll": ring(0),
            "drag_hint": self.drag_hint,
        })
    }
}

#[derive(Clone)]
pub struct Shape {
    pub pivot: Vec3,
    pub centre: Vec2,
    /// Arrow tips of Source X, Y, Z; none when that axis points at the eye.
    pub tips: [Option<Vec2>; 3],
    /// The directions of those arrows in the view: see [`move_axes`].
    pub axes: [Vec3; 3],
    /// XY, XZ, YZ squares; none when seen edge-on.
    pub planes: [Option<[Vec2; 4]>; 3],
    /// Rings about Source X, Y, Z (roll, pitch, yaw) on screen, 65 points each; empty when not offered.
    pub rings: [Vec<Vec2>; 3],
    /// Each ring's axis and the two directions it is drawn from: point(a) = u cos a + v sin a.
    pub basis: [(Vec3, Vec3, Vec3); 3],
    /// World units per window pixel at the pivot.
    pub unit: f32,
    /// The Z arrow points straight up the screen because the real one points at the eye (seen from above).
    pub z_on_screen: bool,
    /// Share of the Z arrow's length covered by the selected thing on screen; the arrow is drawn and
    /// taken only past it, the part over the thing belongs to the thing.
    pub z_from: f32,
}

/// The drag of blocks going on, for the others in shared editing: offset, pivot, turn axis and angle (Bevy
/// space). Blocks and what they carry are only shown moved until let go; point things move in the map as
/// they are dragged, so the others see those anyway.
pub fn moving(world: &World) -> Option<crate::collab::proto::Moving> {
    let d = world.get_resource::<UiState>()?.hd.drag.as_ref()?;
    if !matches!(d.target, Target::Brushes) {
        return None;
    }
    Some(crate::collab::proto::Moving { t: d.t.to_array(), pivot: d.pivot.to_array(), axis: d.axis.to_array(), angle: d.yaw })
}

/// A drag going on as the guides round it need it: the pivot where it began and the move so far (Bevy), the
/// box of what moves where it began (Bevy), whether that is blocks, an Alt lift.
pub(super) struct DragNow {
    pub part: Part,
    pub pivot: Vec3,
    pub t: Vec3,
    pub start_box: Option<(Vec3, Vec3)>,
    pub blocks: bool,
    pub lifting: bool,
}

pub(super) fn drag_now(world: &World) -> Option<DragNow> {
    let d = world.get_resource::<UiState>()?.hd.drag.as_ref()?;
    Some(DragNow { part: d.part, pivot: d.pivot, t: d.t, start_box: d.start_box, blocks: matches!(d.target, Target::Brushes), lifting: d.lifting })
}

/// The box of what a drag carries where it began, Bevy; found once, as the drag starts.
fn start_box(world: &World, d: &Drag) -> Option<(Vec3, Vec3)> {
    if matches!(d.target, Target::Brushes) {
        let s = world.get_resource::<crate::brushes::BrushSel>()?;
        let ids: std::collections::BTreeSet<u64> = s.ids.iter().chain(&s.carried_solids).copied().collect();
        world.get_resource::<crate::brushes::Brushes>()?.bounds(&ids).map(|(lo, hi)| {
            let (a, b) = (Vec3::from_array(crate::scene::to_bevy(lo)), Vec3::from_array(crate::scene::to_bevy(hi)));
            (a.min(b), a.max(b))
        })
    } else {
        start_boxes(world, d).into_iter().reduce(|(a, b), (l, h)| (a.min(l), b.max(h)))
    }
}

pub struct Drag {
    pub part: Part,
    pivot: Vec3,
    target: Target,
    /// The arrows' directions when it began.
    axes: [Vec3; 3],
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
    /// Ring drags: the axis turned about and its drawing directions, the angle on the ring where the drag
    /// began, the last angle on the ring's plane and the last screen angle around the pivot.
    axis: Vec3,
    ring_u: Vec3,
    ring_v: Vec3,
    phi0: f32,
    prev_plane: Option<f32>,
    prev_screen: f32,
    centre_px: Vec2,
    /// The turn so far, radians about `axis`.
    yaw: f32,
    /// A kit piece stands flush against a neighbour on its floor: not dropped onto the surface at the end.
    against: bool,
    /// Alt was down when the drag began: copies go where it ends, the originals stay.
    copy: bool,
    /// Alt still held from that press: it lifts only once let go and pressed again.
    alt_from_press: bool,
    /// The move as the pointer has it, before the step: neighbours are looked for from here, so one is
    /// caught whatever the step.
    free: Vec3,
    /// The move of the blocks as last shown, Source: an axis laid on a neighbour off whole units keeps its
    /// fraction when the drag goes on along another one (Alt lifts, say).
    exact: Option<[f64; 3]>,
    /// What it carries, boxed where it began: see [`start_box`].
    start_box: Option<(Vec3, Vec3)>,
}

enum Target {
    Ents(Vec<(u64, Entity, Transform)>),
    Brushes,
}

fn camera(world: &mut World) -> Option<(Camera, GlobalTransform)> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    q.iter(world).next().map(|(c, g)| (c.clone(), *g))
}

/// Which ring axes Tool::Rotate offers for the current selection.
#[derive(Clone, Copy, PartialEq, Debug)]
enum RingFrame {
    /// Only the turn about the vertical (yaw).
    YawOnly,
    /// Three stable world axes: roll about Source X, pitch about Source Y, yaw about Source Z.
    World,
    /// Three rings following the selected point thing's Source Euler angles.
    Local([f32; 3]),
}

/// Point things that only turn about the vertical: spot lights and the sun (separate `pitch` key the
/// rings would not change), and player starts (which the game stands upright anyway).
fn yaw_only_ent(e: &crate::doc::Ent) -> bool {
    e.get("pitch").is_some() || e.class().to_ascii_lowercase().starts_with("info_player")
}

/// Ring frame for the current selection:
/// - ordinary brush-bearing selections get the three world axes (Source X/Y/Z), staying yaw-only when
///   they include displacements, water, point-driven shapes, mirrors/screens, or transformed yaw-only
///   point things;
/// - point-entity-only selections follow the first selected thing's Source angles unless any selected
///   thing is yaw-only.
/// The selection may be tipped over, not only turned about the vertical.
pub(crate) fn tilts(world: &World) -> bool {
    matches!(ring_frame(world), RingFrame::World)
}

fn ring_frame(world: &World) -> RingFrame {
    let Some(ed) = world.get_resource::<editor::Editor>() else { return RingFrame::YawOnly };
    if crate::brushes::handle_pivot(world).is_some() {
        if world.get_resource::<crate::brushes::BrushView>().is_some_and(|v| v.water.is_some() || v.road.is_some() || !v.whole.is_empty() || v.mirror.is_some() || v.screen.is_some()) {
            return RingFrame::YawOnly;
        }
        let brushes = world.get_resource::<crate::brushes::Brushes>();
        let bsel = world.get_resource::<crate::brushes::BrushSel>();
        if let Some(s) = bsel {
            for id in s.ids.iter().chain(&s.carried_solids).take(4000) {
                let yaw_only = brushes
                    .and_then(|b| b.info.get(id))
                    .map_or_else(|| ed.doc.solid(*id).is_some_and(crate::brushedit::has_disp), |i| i.geo.disp || i.geo.water)
                    || ed.doc.solid_owner(*id).is_some_and(|o| crate::modeldoor::is_controller_solid(&ed.doc, *id, o));
                if yaw_only {
                    return RingFrame::YawOnly;
                }
            }
        }
        let view = world.get_resource::<ViewState>();
        let sel_ents = world.get_resource::<Selection>().into_iter().flat_map(|s| s.ids.iter());
        let carried_ents = bsel.into_iter().flat_map(|s| s.carried.iter());
        for id in sel_ents.chain(carried_ents).take(4000) {
            if view.is_some_and(|v| v.hidden.contains(id)) || !ed.doc.is_point(*id) {
                continue;
            }
            if ed.doc.get(*id).is_some_and(yaw_only_ent) || crate::modeldoor::controller_of(&ed.doc, *id).is_some() {
                return RingFrame::YawOnly;
            }
        }
        return RingFrame::World;
    }
    let Some(sel) = world.get_resource::<Selection>() else { return RingFrame::YawOnly };
    let mut first = None;
    for id in sel.ids.iter().take(4000) {
        let Some(e) = ed.doc.get(*id) else { continue };
        if yaw_only_ent(e) || crate::modeldoor::controller_of(&ed.doc, *id).is_some() {
            return RingFrame::YawOnly;
        }
        first.get_or_insert_with(|| e.vec3("angles").unwrap_or([0.0; 3]));
    }
    first.map_or(RingFrame::YawOnly, RingFrame::Local)
}

fn pivot(world: &World) -> Option<Vec3> {
    if let Some(p) = crate::pivot::get(world) {
        return Some(p);
    }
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

/// Turning point for rotation rings: explicit pivot first, then the snapped brush turn pivot
/// (matching `brushes::drag_end`) for brush-bearing selections, else the usual selection pivot.
fn rotate_pivot(world: &World) -> Option<Vec3> {
    if let Some(p) = crate::pivot::get(world) {
        return Some(p);
    }
    if crate::brushes::handle_pivot(world).is_some() {
        if let Some(c) = crate::brushes::turn_pivot(world) {
            return Some(Vec3::from_array(crate::scene::to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32])));
        }
    }
    pivot(world)
}

/// The drawing frame of each ring: its axis in the 3D view, and two directions across it. The yaw ring
/// starts from +Z of the view so that its angle is the one the drag has always measured.
fn ring_basis(frame: RingFrame) -> [(Vec3, Vec3, Vec3); 3] {
    let yaw = (Vec3::Y, Vec3::Z, Vec3::X);
    let make = |n: Vec3, hint: Vec3| {
        let u = (hint - n * hint.dot(n)).normalize_or(n.any_orthonormal_vector());
        (n, u, n.cross(u))
    };
    match frame {
        RingFrame::YawOnly => [yaw; 3],
        RingFrame::World => [make(axis(0), Vec3::Y), make(axis(1), Vec3::Y), yaw],
        RingFrame::Local(a) => {
            // pitch turns about the side axis after the yaw, roll about the forward axis after yaw and pitch
            let pitch_n = (crate::scene::angles_to_quat(0.0, a[1], 0.0) * axis(1)).normalize();
            let roll_n = (crate::scene::angles_to_quat(a[0], a[1], 0.0) * Vec3::X).normalize();
            [make(roll_n, Vec3::Y), make(pitch_n, Vec3::Y), yaw]
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn shape(cam: &Camera, gt: &GlobalTransform, pivot: Vec3, rotate: bool, zoom: f32, frame: RingFrame, only: Option<usize>, axes: [Vec3; 3]) -> Option<Shape> {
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
    let basis = ring_basis(frame);
    let mut s = Shape { pivot, centre: c, tips: [None; 3], axes, planes: [None; 3], rings: Default::default(), basis, unit, z_on_screen: false, z_from: 0.22 };
    if rotate {
        let r = RING * k;
        for (i, (_, u, v)) in basis.iter().enumerate() {
            let shown = if frame != RingFrame::YawOnly { only.is_none_or(|o| o == i) } else { i == 2 };
            if !shown {
                continue;
            }
            let pts: Vec<Vec2> = (0..=64).filter_map(|j| {
                let a = j as f32 / 64.0 * TAU;
                w2v(pivot + (*u * a.cos() + *v * a.sin()) * r)
            }).collect();
            if pts.len() == 65 {
                s.rings[i] = pts;
            }
        }
        return Some(s);
    }
    for i in 0..3 {
        if let Some(t) = w2v(pivot + axes[i] * ARM * k) {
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
        let (a, b) = (axes[*i], axes[*j]);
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
            // view_rect is kept in window pixels already
            let (min, max) = (Vec2::new(r.min.x, r.min.y), Vec2::new(r.max.x, r.max.y));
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
    if s.rings.iter().any(|r| !r.is_empty()) {
        // where rings cross, the turn about the vertical wins a tie
        let mut best: Option<(f32, Part)> = None;
        for i in [2, 1, 0] {
            let d = s.rings[i].windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min);
            if d <= grab && best.is_none_or(|b| d < b.0) {
                best = Some((d, RINGS[i]));
            }
        }
        return best.map(|b| b.1);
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

fn plane_normal(p: Part, axes: &[Vec3; 3]) -> Vec3 {
    match p {
        Part::XY => axes[2],
        Part::XZ => axes[1],
        _ => axes[0],
    }
}

/// A ray close to vertical: along the vertical it gives no usable height, the pointer's travel does.
fn steep(ray: Ray3d) -> bool {
    ray.direction.y.abs() > 0.9
}

fn snap(v: f32, step: f32) -> f32 {
    (v / step).round() * step
}

/// An offset `v` from `o` snapped so that `o + v` lies on the grid (or the offset itself, with `abs` off).
/// No offset yet stays none: a press without a move must not shift the thing.
fn on_grid(abs: bool, o: f32, v: f32, step: f32) -> f32 {
    if !abs {
        snap(v, step)
    } else if v.abs() < 1e-3 {
        0.0
    } else {
        snap(o + v, step) - o
    }
}

pub fn update(world: &mut World) {
    // things falling are the fall's until they lie still
    if world.get_resource::<crate::drop::Dropping>().is_some_and(|d| d.active()) {
        let mut u = world.resource_mut::<UiState>();
        u.hd.hover = None;
        u.hd.shape = None;
        u.hd.press = None;
        u.hd.readout = None;
        return;
    }
    // drawing new water or new ground takes the mouse: a press on a thing must not grab it
    if world.resource::<crate::water::WaterDraw>().armed || world.get_resource::<crate::disp_new::TerrainDraw>().is_some_and(|d| d.armed) {
        return;
    }
    // water made by points moves by its points: shifting its pieces would leave the bed behind
    if world.get_resource::<crate::shape::ShapeDraw>().is_some_and(|d| d.armed || d.sel.is_some()) {
        let mut u = world.resource_mut::<UiState>();
        u.hd.hover = None;
        u.hd.shape = None;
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
        if keys.just_pressed(KeyCode::Escape) || super::flyhold::cancels(world) {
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
        let (piv, only) = world.resource::<UiState>().hd.drag.as_ref().map(|d| (Some(d.pivot + d.t), ring_of(d.part))).unwrap_or((None, None));
        let frame = if rotate { ring_frame(world) } else { RingFrame::YawOnly };
        let axes = world.resource::<UiState>().hd.drag.as_ref().map_or(WORLD_AXES, |d| d.axes);
        let s = match (piv.or_else(|| if rotate { rotate_pivot(world) } else { pivot(world) }), cam.as_ref()) {
            // while a ring is dragged only that ring is drawn
            (Some(pv), Some((c, gt))) => shape(c, gt, pv, rotate, k, frame, only.or(Some(3)), axes).map(|mut s| {
                clear_z(world, &mut s, c, gt, k);
                s
            }),
            _ => None,
        };
        world.resource_mut::<UiState>().hd.shape = s;
        return;
    }

    let on = matches!(tool, Tool::Select | Tool::Move | Tool::Rotate);
    let frame = if rotate { ring_frame(world) } else { RingFrame::YawOnly };
    let pv = on.then(|| if rotate { rotate_pivot(world) } else { pivot(world) }).flatten();
    let axes = if on && !rotate { move_axes(world) } else { WORLD_AXES };
    let s = match (pv, cam.as_ref()) {
        (Some(pv), Some((c, gt))) => shape(c, gt, pv, rotate, k, frame, None, axes).map(|mut s| {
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
    // Shift+click adds what is under the pointer: over another brush or entity the selected handles give way
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if let (true, Some(_), Some(r)) = (shift, hover, ray) {
        let o = crate::scene::to_source(r.origin);
        let d = crate::scene::to_source(*r.direction);
        let other = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_ray([o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64]));
        let other_ent = pointer.and_then(|p| overlay::candidates(world, p, Some(r)).first().copied());
        if other.is_some_and(|(id, _)| world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.contains(&id)))
            || other_ent.is_some_and(|id| !world.resource::<Selection>().ids.contains(&id))
        {
            hover = None;
        }
    }
    // Alt over the selection itself with the rings shown: the click is for the turning point, the rings give way
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    if let (Tool::Rotate, true, Some(_), Some(r)) = (&tool, alt, hover, ray) {
        let o = crate::scene::to_source(r.origin);
        let d = crate::scene::to_source(*r.direction);
        let block = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_ray([o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64]));
        let on_block = block.is_some_and(|(id, _)| world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| s.ids.contains(&id)));
        let on_thing = pointer.and_then(|p| overlay::candidates(world, p, Some(r)).first().copied()).is_some_and(|id| world.resource::<Selection>().ids.contains(&id));
        if on_block || on_thing {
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
    let has_brushes = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
    let drag_ids = if selected && has_brushes {
        None
    } else if selected {
        Some(world.resource::<Selection>().ids.iter().copied().collect())
    } else {
        let expanded = world.get_resource::<crate::tools::Groups>().map_or_else(|| vec![id], |g| g.expand(&[id]));
        let (pts, sols) = crate::tools::split_members(&world.resource::<editor::Editor>().doc, &expanded);
        if !sols.is_empty() && world.contains_resource::<crate::brushes::Brushes>() {
            crate::brushes::select(world, sols.clone(), false, sols.first().copied(), None);
            world.resource_mut::<Selection>().ids = pts.into_iter().collect();
            None
        } else {
            let a = select_one(Some(id), false);
            world.resource_mut::<Actions>().push(a);
            Some(if pts.is_empty() { vec![id] } else { pts })
        }
    };
    let Ok(r0) = c.viewport_to_world(gt, p0) else { return };
    start(world, Part::Body, r0, drag_ids, Some(p0), alt_at_press);
    if let Some(r) = ray {
        drag_to(world, r, p, &keys);
    }
}

fn start(world: &mut World, part: Part, ray: Ray3d, ids: Option<Vec<u64>>, at: Option<Vec2>, alt_at_press: bool) {
    if crate::collab::client::viewer(world) {
        crate::collab::client::viewer_refusal(world);
        return;
    }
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
        Target::Brushes if ring_of(part).is_some() => rotate_pivot(world).unwrap_or(Vec3::ZERO),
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
    let (basis, centre_px) = world
        .resource::<UiState>()
        .hd
        .shape
        .as_ref()
        .map(|s| (s.basis, s.centre))
        .unwrap_or_else(|| (ring_basis(if ring_of(part).is_some() { ring_frame(world) } else { RingFrame::YawOnly }), Vec2::ZERO));
    let axes = if ring_of(part).is_some() { WORLD_AXES } else { world.resource::<UiState>().hd.shape.as_ref().map_or_else(|| move_axes(world), |s| s.axes) };
    let mut d = Drag {
        part,
        pivot,
        axes,
        target,
        anchor: pivot,
        s0: 0.0,
        t: Vec3::ZERO,
        base: Vec3::ZERO,
        lifting: false,
        lifted: false,
        by_px: None,
        facing: None,
        axis: Vec3::Y,
        ring_u: Vec3::Z,
        ring_v: Vec3::X,
        phi0: 0.0,
        prev_plane: None,
        prev_screen: 0.0,
        centre_px,
        yaw: 0.0,
        against: false,
        copy: false,
        alt_from_press: false,
        free: Vec3::ZERO,
        exact: None,
        start_box: None,
    };
    d.start_box = start_box(world, &d);
    if matches!(part, Part::Centre | Part::Body) && matches!(d.target, Target::Ents(_)) {
        d.copy = alt_at_press;
        let k = world.resource::<ButtonInput<KeyCode>>();
        d.alt_from_press = alt_at_press && (k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight));
    }
    match part {
        Part::Z if drawn_z || axis_param(ray, pivot, Vec3::Y).is_none() => d.by_px = at.map(|p| (p, unit, zdir)),
        Part::X | Part::Y | Part::Z => {
            let i = AXES.iter().position(|a| *a == part).unwrap();
            d.s0 = axis_param(ray, pivot, d.axes[i]).unwrap_or(0.0);
        }
        Part::XY | Part::XZ | Part::YZ => d.anchor = ray_plane(ray, pivot, plane_normal(part, &d.axes)).unwrap_or(pivot),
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
        Part::Ring | Part::Pitch | Part::Roll => {
            let (n, u, v) = basis[ring_of(part).unwrap()];
            (d.axis, d.ring_u, d.ring_v) = (n, u, v);
            d.prev_plane = ring_angle(&d, ray);
            d.phi0 = d.prev_plane.unwrap_or(0.0);
            d.prev_screen = at.map(|p| screen_angle(&d, p)).unwrap_or(0.0);
        }
    }
    let mut u = world.resource_mut::<UiState>();
    u.drag = Some(false);
    u.hd.hover = None;
    u.hd.drag = Some(d);
    // a drag means the choice is made
    u.overlay.pick = None;
}

/// Where the pointer's ray meets a ring's plane, as an angle on the ring; none when the plane is seen
/// nearly edge-on, where a pixel would sweep tens of degrees.
fn ring_angle(d: &Drag, ray: Ray3d) -> Option<f32> {
    if d.axis.dot(*ray.direction).abs() < 0.2 {
        return None;
    }
    let h = ray_plane(ray, d.pivot, d.axis)? - d.pivot;
    Some(h.dot(d.ring_v).atan2(h.dot(d.ring_u)))
}

/// The pointer's angle around the pivot on screen, turned into the ring's sense: a turn that looks
/// anticlockwise is positive about an axis pointing at the eye (window y runs down).
fn screen_angle(d: &Drag, p: Vec2) -> f32 {
    let q = p - d.centre_px;
    -q.y.atan2(q.x)
}

fn wrap_pi(a: f32) -> f32 {
    (a + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0
}

fn drag_to(world: &mut World, ray: Ray3d, p: Vec2, keys: &ButtonInput<KeyCode>) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let Some(mut d) = world.resource_mut::<UiState>().hd.drag.take() else { return };
    let (grid, snap_on, angle_snap, hint) = steps(world, &d, ctrl);
    // things land on the grid itself, not a whole number of steps from where they stood; blocks snap
    // their own way when the drag ends
    let abs = matches!(d.target, Target::Ents(_));
    match d.part {
        Part::Z if d.by_px.is_some() => {
            let (p0, unit, dir) = d.by_px.unwrap();
            let mut v = (p - p0).dot(dir) * unit;
            d.free = Vec3::Y * v;
            if snap_on {
                v = on_grid(abs, d.pivot.y, v, grid);
            }
            d.t = Vec3::Y * v;
        }
        Part::X | Part::Y | Part::Z => {
            let i = AXES.iter().position(|a| *a == d.part).unwrap();
            let ax = d.axes[i];
            if let Some(s) = axis_param(ray, d.pivot, ax) {
                let mut v = s - d.s0;
                d.free = ax * v;
                if snap_on {
                    v = on_grid(abs, d.pivot.dot(ax), v, grid);
                } else if !abs && turned(&d.axes) {
                    v = v.round();
                }
                d.t = ax * v;
            }
        }
        Part::XY | Part::XZ | Part::YZ if off_world(&d) => {
            // along the selection's own axes: each of the two is stepped by itself
            if let Some(h) = ray_plane(ray, d.pivot, plane_normal(d.part, &d.axes)) {
                let t = h - d.anchor;
                d.free = t;
                let (i, j) = PLANES.iter().find(|p| p.0 == d.part).map(|p| (p.1, p.2)).unwrap();
                let (a, b) = (d.axes[i], d.axes[j]);
                let (mut u, mut v) = (t.dot(a), t.dot(b));
                if snap_on {
                    u = on_grid(abs, d.pivot.dot(a), u, grid);
                    v = on_grid(abs, d.pivot.dot(b), v, grid);
                } else if !abs {
                    (u, v) = (u.round(), v.round());
                }
                d.t = a * u + b * v;
            }
        }
        Part::XY | Part::XZ | Part::YZ => {
            if let Some(h) = ray_plane(ray, d.pivot, plane_normal(d.part, &d.axes)) {
                let mut t = h - d.anchor;
                match d.part {
                    Part::XY => t.y = 0.0,
                    Part::XZ => t.z = 0.0,
                    Part::YZ => t.x = 0.0,
                    _ => {}
                }
                d.free = t;
                if snap_on {
                    if d.part != Part::YZ {
                        t.x = on_grid(abs, d.pivot.x, t.x, grid);
                    }
                    if d.part != Part::XY {
                        t.y = on_grid(abs, d.pivot.y, t.y, grid);
                    }
                    if d.part != Part::XZ {
                        t.z = on_grid(abs, d.pivot.z, t.z, grid);
                    }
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
                    d.free = d.base + Vec3::Y * v;
                    if snap_on {
                        v = snap(v, grid);
                    }
                    d.t = d.base + Vec3::Y * v;
                } else if let Some(s) = axis_param(ray, d.pivot + d.base, Vec3::Y) {
                    let mut v = s - d.s0;
                    d.free = d.base + Vec3::Y * v;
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
                    d.free = t;
                    if snap_on {
                        t.x = on_grid(abs, d.pivot.x, t.x, grid);
                        t.z = on_grid(abs, d.pivot.z, t.z, grid);
                    }
                    d.t = t;
                }
            }
        }
        Part::Ring | Part::Pitch | Part::Roll => {
            // on the ring's plane while it faces the eye enough; seen edge-on, by the pointer going round
            // the pivot on screen
            let plane = ring_angle(&d, ray);
            let screen = screen_angle(&d, p);
            let dp = match (plane, d.prev_plane) {
                (Some(a), Some(b)) => wrap_pi(a - b),
                _ => wrap_pi(screen - d.prev_screen) * if d.axis.dot(-*ray.direction) >= 0.0 { 1.0 } else { -1.0 },
            };
            d.prev_plane = plane;
            d.prev_screen = screen;
            d.yaw += dp;
        }
    }
    // blocks stay on whole units without snapping too: the drop rounds there, the preview shows it already
    if !snap_on && matches!(d.target, Target::Brushes) && ring_of(d.part).is_none() && !off_world(&d) {
        d.t = d.t.round();
    }
    stick_carried(world, &mut d, ctrl, shift);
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
    let readout = if let Some(i) = ring_of(d.part) {
        let deg = yaw.to_degrees();
        let already = world.get_resource::<crate::brushes::BrushView>().is_some_and(|v| v.off_turn > 0);
        let off = matches!(d.target, Target::Brushes) && (already || (yaw.to_degrees() / 90.0 - (yaw.to_degrees() / 90.0).round()).abs() > 1e-4);
        let deg = if angle_snap > 0.0 && angle_snap.fract() == 0.0 { format!("{:+.0}", deg + 0.0) } else { format!("{:+.1}", deg + 0.0).replace('.', ",") };
        // a block turned off the right angle has its corners off the grid: said while it can still be changed
        format!("{} {deg}°{}", ["крен", "наклон", "поворот"][i], if off { " · не прямой угол: углы не на сетке" } else { "" })
    } else {
        // rounded before printing, so a hair below zero does not show as "-0"
        // a block laid on a neighbour off whole units moves by a fraction: shown as it is, not rounded away
        let n = |v: f32| {
            let r = (v * 100.0).round() / 100.0 + 0.0;
            if r.fract() == 0.0 { format!("{r:+.0}") } else { format!("{r:+}").replace('.', ",") }
        };
        let s = to_source(d.t);
        let len = d.t.length();
        format!("{}сдвиг  X {}  Y {}  Z {}   ·   {} ед. ({:.1} м)", if d.copy { "копия · " } else { "" }, n(s[0]), n(s[1]), n(s[2]), n(len).trim_start_matches('+'), len / crate::tools::UNITS_PER_M)
    };
    let mut u = world.resource_mut::<UiState>();
    u.hd.readout = Some((p, readout));
    u.hd.drag_hint = Some(hint);
    u.hd.drag = Some(d);
}

/// The move step, whether moving snaps, the angle step (0 = free) and what to say about it in the status
/// line. Ctrl means «without snapping» here as everywhere else in the editor.
fn steps(world: &World, d: &Drag, ctrl: bool) -> (f32, bool, f32, String) {
    let v = world.resource::<ViewState>();
    let blocks = matches!(d.target, Target::Brushes);
    let grid = v.block_grid();
    let snap = v.snap && !ctrl;
    // blocks keep a step of their own: a 5° step suits a crate, not a wall
    let step = if blocks { world.get_resource::<crate::settings::Settings>().map_or(15.0, |s| s.block_turn) } else { v.angle_snap };
    let angle = if snap { step } else { 0.0 };
    let turn = ring_of(d.part).is_some();
    let what = if turn { format!("{}°", names::num(step as f64, 0)) } else { editor::step_words(grid) };
    // blocks never go off whole units: «free» for them is the finest step there is
    let free = if turn { "плавно" } else if blocks { "по 1 ед." } else { "плавно" };
    let hint = match (v.snap, ctrl) {
        (true, false) if !turn && grid <= 1.0 => format!("шаг {what} — самый мелкий; крупнее — «+» в полоске шага"),
        (true, false) => format!("шаг {what} · Ctrl — без привязки, {free}"),
        (true, true) => format!("Ctrl — без привязки, {free}; отпустите — снова шаг {what}"),
        (false, _) => format!("привязка выключена — {free}"),
    };
    (grid, snap, angle, hint)
}

/// Kit pieces carried by their body: the whole group's box after this move, pulled against the pieces around it.
/// None when no carried model is a kit piece.
fn kit_snap(world: &World, d: &Drag, yaw: f32) -> Option<crate::kit::Hit> {
    let Target::Ents(items) = &d.target else { return None };
    let rot = Quat::from_axis_angle(d.axis, yaw);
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

/// Lays the moving sides of what is carried on a neighbour's face, its level or the ground when they come
/// within a few pixels of it. Blocks keep the exact move for the drop, so a neighbour off whole units is
/// met with no gap.
fn stick_carried(world: &mut World, d: &mut Drag, ctrl: bool, shift: bool) {
    crate::stick::set_move(None);
    // along turned arrows the move is off the world's axes: it goes as it is, the drop must not round it
    // to whole units on each world axis, and the neighbours' faces below are looked for along the world's
    if off_world(d) {
        crate::stick::clear();
        if matches!(d.target, Target::Brushes) {
            let s = to_source(d.t);
            d.exact = Some(s.map(|v| v as f64));
            crate::stick::set_move(Some(s.map(|v| v as f64)));
        }
        return;
    }
    // Shift keeps a carry on one ground axis: only that one may be pulled to a neighbour
    let one = if d.free.x.abs() >= d.free.z.abs() { &[0][..] } else { &[1][..] };
    let axes: &[usize] = match d.part {
        Part::X => &[0],
        Part::Y => &[1],
        Part::Z => &[2],
        Part::XY => &[0, 1],
        Part::XZ => &[0, 2],
        Part::YZ => &[1, 2],
        Part::Centre | Part::Body if d.lifting => &[2],
        Part::Centre | Part::Body if shift => one,
        Part::Centre | Part::Body => &[0, 1],
        _ => &[],
    };
    // the boxes below are the unturned ones; a carry turned with R is left to the step
    let turned = (d.yaw / TAU - (d.yaw / TAU).round()).abs() > 1e-4;
    if axes.is_empty() || turned || !crate::stick::on(world, ctrl) {
        crate::stick::clear();
        return;
    }
    let blocks = matches!(d.target, Target::Brushes);
    let (lo0, hi0, skip) = if blocks {
        let s = world.resource::<crate::brushes::BrushSel>();
        let ids: std::collections::BTreeSet<u64> = s.ids.iter().chain(&s.carried_solids).copied().collect();
        let Some((lo, hi)) = world.resource::<crate::brushes::Brushes>().bounds(&ids) else { return };
        (lo, hi, ids.into_iter().collect::<std::collections::HashSet<u64>>())
    } else {
        let boxes = start_boxes(world, d);
        if boxes.is_empty() {
            return;
        }
        let (a, b) = boxes.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(a, b), (l, h)| (a.min(*l), b.max(*h)));
        let (sa, sb) = (to_source(a), to_source(b));
        let lo = [0, 1, 2].map(|k| sa[k].min(sb[k]) as f64);
        let hi = [0, 1, 2].map(|k| sa[k].max(sb[k]) as f64);
        (lo, hi, Default::default())
    };
    let t = to_source(d.t).map(|v| v as f64);
    let t = if blocks { t.map(f64::round) } else { t };
    let t = [0, 1, 2].map(|k| if axes.contains(&k) { t[k] } else { d.exact.map_or(t[k], |e| e[k]) });
    // a press that has not moved yet must not pull anything onto a wall
    if t.iter().all(|v| v.abs() < 1e-6) && to_source(d.free).iter().all(|v| v.abs() < 0.5) {
        crate::stick::clear();
        return;
    }
    // looked for from where the pointer is; an axis that catches nothing keeps its step
    let free = to_source(d.free).map(|v| v as f64);
    let free = if blocks { free.map(f64::round) } else { free };
    let free = [0, 1, 2].map(|k| if axes.contains(&k) { free[k] } else { t[k] });
    let (lo, hi) = ([0, 1, 2].map(|k| lo0[k] + free[k]), [0, 1, 2].map(|k| hi0[k] + free[k]));
    let mid = Vec3::from_array(crate::scene::to_bevy32([((lo[0] + hi[0]) / 2.0) as f32, ((lo[1] + hi[1]) / 2.0) as f32, ((lo[2] + hi[2]) / 2.0) as f32]));
    let Some(reach) = crate::stick::reach_in(world, mid) else { return };
    let mut sides = [[false; 2]; 3];
    for k in axes {
        sides[*k] = [true, true];
    }
    let b = world.resource::<crate::brushes::Brushes>();
    let planes = crate::stick::around(b, lo, hi, &skip);
    let ground = sides[2][0].then(|| b.ground_z((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2] + reach.max(8.0), reach.max(64.0), &skip)).flatten();
    let (by, caught) = crate::stick::snap(&planes, lo, hi, sides, reach, ground);
    let mv = [0, 1, 2].map(|k| if caught.iter().any(|c| c.axis == k) { free[k] + by[k] } else { t[k] });
    let (lo1, hi1) = ([0, 1, 2].map(|k| lo0[k] + mv[k]), [0, 1, 2].map(|k| hi0[k] + mv[k]));
    crate::stick::show(caught.clone(), lo1, hi1);
    if blocks {
        d.exact = Some(mv);
    }
    if caught.is_empty() {
        if blocks && mv.iter().any(|v| v.fract() != 0.0) {
            crate::stick::set_move(Some(mv));
        }
        return;
    }
    d.t = Vec3::from_array(crate::scene::to_bevy32(mv.map(|v| v as f32)));
    if blocks {
        crate::stick::set_move(Some(mv));
    }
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

/// A ring turn written as the one angle it changes, when for this thing that is the whole turn: the
/// thing the rings were drawn for, or one standing the same way. A round trip through the quaternion
/// would also be right, but past 90° of pitch it rewrites all three numbers.
fn own_angle(e: &crate::doc::Ent, ring: usize, turn: f32, now: Quat) -> Option<[f32; 3]> {
    let mut a = e.vec3("angles").unwrap_or([0.0; 3]);
    let k = RING_ANGLE[ring];
    let v = a[k] + turn.to_degrees();
    let v = ((v + 180.0).rem_euclid(360.0) - 180.0) * 100.0;
    a[k] = v.round() / 100.0 + 0.0;
    let q = crate::scene::angles_to_quat(a[0], a[1], a[2]);
    (q.angle_between(now) < 2e-3).then_some(a)
}

fn shown_yaw(d: &Drag, step_deg: f32) -> f32 {
    if step_deg > 0.0 {
        snap(d.yaw.to_degrees(), step_deg).to_radians()
    } else {
        d.yaw
    }
}

fn apply(world: &mut World, d: &Drag, yaw: f32) {
    let rot = Quat::from_axis_angle(d.axis, yaw);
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

/// Drops a drag in progress without applying it: what it carried goes back.
pub(super) fn cancel(world: &mut World) {
    if world.resource::<UiState>().hd.drag.is_some() {
        end(world, false);
    }
    world.resource_mut::<UiState>().hd.press = None;
}

fn restore_preview(world: &mut World, items: &[(u64, Entity, Transform)]) {
    let shared = crate::collab::active(world);
    for (id, root, start) in items {
        let map_tf = if shared { world.get_resource::<editor::Editor>().and_then(|e| e.doc.get(*id)).map(editor::ent_transform) } else { None };
        if let Some(mut tf) = world.get_mut::<Transform>(*root) {
            *tf = map_tf.unwrap_or(*start);
        }
    }
}

fn should_surface_snap(part: Part, surface_snap: bool, lifted: bool, against: bool, count: usize) -> bool {
    surface_snap && !against && !lifted && count == 1 && matches!(part, Part::X | Part::Y | Part::XY | Part::Centre | Part::Body)
}

fn end(world: &mut World, commit: bool) {
    let Some(d) = world.resource_mut::<UiState>().hd.drag.take() else { return };
    crate::stick::clear();
    {
        let mut u = world.resource_mut::<UiState>();
        u.drag = None;
        u.hd.readout = None;
        u.hd.drag_hint = None;
    }
    let angle_snap = {
        let keys = world.resource::<ButtonInput<KeyCode>>();
        steps(world, &d, keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight)).2
    };
    let yaw = shown_yaw(&d, angle_snap);
    let ring = ring_of(d.part);
    match d.target {
        Target::Brushes => crate::brushes::drag_end(world, d.pivot, Quat::from_axis_angle(d.axis, yaw), d.t, commit),
        Target::Ents(items) => {
            if !commit {
                restore_preview(world, &items);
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
                let angles = rot_changed.then(|| ring.and_then(|i| own_angle(&ent, i, yaw, tf.rotation)).unwrap_or_else(|| quat_to_angles(tf.rotation)));
                out.push(TfItem { id: *id, origin: pos_changed.then(|| to_source(tf.translation)), angles, scale: None });
            }
            if out.is_empty() {
                restore_preview(world, &items);
                return;
            }
            // Ordinary horizontal moves keep each object's world Z; multi-selections keep one rigid translation.
            // Only the explicit surface-snap setting drops a single unlifted object onto the surface below.
            let mut notice = None;
            if should_surface_snap(d.part, world.resource::<Settings>().surface_snap, d.lifted, d.against, out.len()) {
                notice = surface_snap(world, &mut out);
            }
            // A queued move can lose permission before it runs. Its preview must end with the drag.
            if d.copy || crate::collab::active(world) {
                restore_preview(world, &items);
            }
            if d.copy {
                world.resource_mut::<Actions>().push(Action::CopyTo { items: out });
            } else {
                world.resource_mut::<Actions>().push(Action::Transform { items: out, notice });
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
        Part::Ring => "повернуть вокруг вертикали",
        Part::Pitch => "наклонить вперёд или назад",
        Part::Roll => "завалить на бок",
    }
}

fn label(painter: &egui::Painter, at: egui::Pos2, text: &str, col: Color32, view: egui::Rect) {
    let g = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(13.0), Color32::WHITE);
    let mut r = egui::Rect::from_min_size(at, g.size()).expand2(egui::vec2(7.0, 3.0));
    let dx = (view.max.x - 4.0 - r.max.x).min(0.0) + (view.min.x + 4.0 - r.min.x).max(0.0);
    let dy = (view.max.y - 4.0 - r.max.y).min(0.0) + (view.min.y + 4.0 - r.min.y).max(0.0);
    r = r.translate(egui::vec2(dx, dy));
    painter.rect(r, 5.0, theme::OVER_VIEW, Stroke::new(1.5, col), egui::StrokeKind::Inside);
    painter.galley(r.min + egui::vec2(7.0, 3.0), g, Color32::WHITE);
}

pub fn paint(ctx: &egui::Context, h: &mut Handles, zoom: f32, view: egui::Rect) {
    if let (Some(a), Some(s), None) = (h.above, &h.shape, &h.drag) {
        // a raised thing says so, and is set down with one click
        let at = egui::pos2(s.centre.x / zoom, s.centre.y / zoom) + egui::vec2(-20.0, 22.0) * h.size.max(0.5);
        let mut down = false;
        egui::Area::new(egui::Id::new("lift_tag")).order(egui::Order::Middle).pivot(egui::Align2::RIGHT_TOP).fixed_pos(at).show(ctx, |ui| {
            theme::over_view_frame().inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let r = ui.label(egui::RichText::new(format!("над землёй: {}", crate::names::num(a as f64, 0))).size(12.5).color(theme::TEXT));
                    theme::mark(ui.ctx(), "lift:tag", r.rect);
                    let b = ui.small_button("на землю").on_hover_text(crate::cmds::fill("Опустить на то, что под ней ({key:sel.ground})"));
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
    if s.rings.iter().any(|r| !r.is_empty()) {
        let mut order: Vec<usize> = (0..3).filter(|i| !s.rings[*i].is_empty()).collect();
        // the active ring last, on top
        order.sort_by_key(|i| active == Some(RINGS[*i]));
        for i in order {
            let ring = &s.rings[i];
            let on = active == Some(RINGS[i]);
            let col = COL[i];
            let pts: Vec<egui::Pos2> = ring.iter().map(|p| pt(*p)).collect();
            if on {
                painter.add(egui::Shape::line(pts.clone(), Stroke::new(18.0 * sz, col.gamma_multiply(0.3))));
            }
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(if on { 10.0 } else { 7.0 } * sz, shadow)));
            painter.add(egui::Shape::line(pts.clone(), Stroke::new(if on { 7.0 } else { 4.0 } * sz, if on { lighten(col) } else { col })));
            if on && h.drag.is_none() {
                let top = pts.iter().copied().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or(c);
                hint = Some((top + egui::vec2(10.0, -26.0), col));
            }
            if let Some(d) = h.drag.as_ref().filter(|d| d.part == RINGS[i]) {
                // where the turn started and where it is now
                let n = ring.len() - 1;
                let at = |a: f32| {
                    let j = ((a.rem_euclid(TAU) / TAU) * n as f32).round() as usize % n;
                    pt(ring[j])
                };
                painter.line_segment([c, at(d.phi0)], Stroke::new(1.5, theme::TEXT_DIM));
                painter.line_segment([c, at(d.phi0 + d.yaw)], Stroke::new(2.5, col));
            }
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
        theme::over_view_box(&painter, r, 5.0);
        painter.galley(at, galley, theme::TEXT);
        theme::mark(ctx, "handles:readout", r);
    }
}

/// The grab areas as they are tested, and the last press with the part it went to.
fn paint_debug(ctx: &egui::Context, h: &Handles, s: &Shape, zoom: f32, view: egui::Rect) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("wf_handles_debug"))).with_clip_rect(view);
    let k = zoom * h.size.max(0.5);
    let pt = |v: Vec2| egui::pos2(v.x / zoom, v.y / zoom);
    let grab = GRAB * k / zoom;
    let zone = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 60);
    if s.rings.iter().any(|r| !r.is_empty()) {
        for (i, r) in s.rings.iter().enumerate().filter(|(_, r)| !r.is_empty()) {
            p.add(egui::Shape::line(r.iter().map(|v| pt(*v)).collect(), Stroke::new(2.0 * grab, zone(COL[i]))));
        }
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
            axes: WORLD_AXES,
            planes: [Some(sq(Vec2::X, -Vec2::Y)), None, None],
            rings: Default::default(),
            basis: ring_basis(RingFrame::YawOnly),
            unit: 1.0,
            z_on_screen: false,
            z_from: 0.22,
        }
    }

    #[test]
    fn collab_viewer_drops_the_drag_preview() {
        use crate::collab::{client::Collab, client::Phase, proto::Role};
        let mut world = World::new();
        world.insert_resource(UiState::new());
        world.init_resource::<Ents>();
        world.init_resource::<ViewState>();
        world.init_resource::<ButtonInput<KeyCode>>();
        let start_tf = Transform::from_xyz(1.0, 2.0, 3.0);
        let root = world.spawn(start_tf).id();
        world.resource_mut::<Ents>().roots.insert(10, root);
        let ray = Ray3d::new(Vec3::splat(12.0), Dir3::NEG_Y);
        start(&mut world, Part::Body, ray, Some(vec![10]), None, false);
        assert!(world.resource::<UiState>().carrying());
        world.get_mut::<Transform>(root).unwrap().translation.x += 20.0;

        world.init_resource::<Collab>();
        let mut c = world.resource_mut::<Collab>();
        c.phase = Phase::Live;
        c.role = Role::Viewer;
        assert!(super::super::modebar::put_down_edits(&mut world));
        assert_eq!(world.get::<Transform>(root).unwrap(), &start_tf);
        start(&mut world, Part::Body, ray, Some(vec![10]), None, false);
        assert!(!world.resource::<UiState>().carrying());
        assert_eq!(world.resource::<Collab>().viewer_refused, 1);
        assert_eq!(world.resource::<UiState>().mode_note.as_ref().unwrap().text, crate::collab::client::VIEWER_TEXT);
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

    /// Each ring turns exactly its own number of the Source angles.
    #[test]
    fn rings_change_their_own_angle() {
        let a0 = [10.0, 40.0, 5.0];
        let q0 = crate::scene::angles_to_quat(a0[0], a0[1], a0[2]);
        let basis = ring_basis(RingFrame::Local(a0));
        for i in 0..3 {
            let q = Quat::from_axis_angle(basis[i].0, 30f32.to_radians()) * q0;
            let got = quat_to_angles(q);
            let mut want = a0;
            want[RING_ANGLE[i]] += 30.0;
            for k in 0..3 {
                assert!((got[k] - want[k]).abs() < 0.05, "ring {i}: {got:?} vs {want:?}");
            }
        }
        // the yaw ring's frame is the one the drag has always measured in
        assert_eq!(basis[2], (Vec3::Y, Vec3::Z, Vec3::X));
    }

    #[test]
    fn brush_world_rings_are_distinct_source_axes_with_existing_yaw_origin() {
        let basis = ring_basis(RingFrame::World);
        let want_src = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for (i, (n, u, v)) in basis.iter().enumerate() {
            let s = to_source(*n);
            for k in 0..3 {
                assert!((s[k] - want_src[i][k]).abs() < 1e-6, "ring {i}: {s:?} vs {:?}", want_src[i]);
            }
            assert!((u.length() - 1.0).abs() < 1e-6 && (v.length() - 1.0).abs() < 1e-6);
            assert!(u.dot(*v).abs() < 1e-6 && u.cross(*v).distance(*n) < 1e-6);
        }
        // mutually independent axes, identical to zero-angle basis, and exact existing yaw origin
        assert!(basis[0].0.dot(basis[1].0).abs() < 1e-6);
        assert!(basis[1].0.dot(basis[2].0).abs() < 1e-6);
        assert!(basis[0].0.dot(basis[2].0).abs() < 1e-6);
        assert_eq!(basis[2], (Vec3::Y, Vec3::Z, Vec3::X));
        let zero = ring_basis(RingFrame::Local([0.0; 3]));
        for i in 0..3 {
            assert!(basis[i].0.distance(zero[i].0) < 1e-6);
            assert!(basis[i].1.distance(zero[i].1) < 1e-6);
            assert!(basis[i].2.distance(zero[i].2) < 1e-6);
        }
        assert_eq!(ring_basis(RingFrame::YawOnly), [(Vec3::Y, Vec3::Z, Vec3::X); 3]);
    }

    fn ring_test_world() -> World {
        let mut nid = 9u64;
        let plain = crate::brushedit::box_solid([0.0, 0.0, 0.0], [64.0, 32.0, 16.0], "DEV/X", || {
            nid += 1;
            nid
        });
        let mut wid = 19u64;
        let water = crate::brushedit::box_solid([128.0, 0.0, 0.0], [192.0, 64.0, 16.0], "NATURE/WATER_COAST01", || {
            wid += 1;
            wid
        });
        let mut did = 29u64;
        let disp_box = crate::brushedit::box_solid([256.0, 0.0, 0.0], [320.0, 64.0, 16.0], "DEV/X", || {
            did += 1;
            did
        });
        let disp = disp_box.replacen(
            "\t\t\t\"smoothing_groups\" \"0\"\n",
            "\t\t\t\"smoothing_groups\" \"0\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\t\"startposition\" \"[256 64 16]\"\n\t\t\t}\n",
            1,
        );
        let vmf = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{plain}{water}{disp}}}\n\
             entity\n{{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"200 100 0\"\n\t\"angles\" \"10 40 5\"\n}}\n\
             entity\n{{\n\t\"id\" \"41\"\n\t\"classname\" \"light_spot\"\n\t\"origin\" \"200 100 64\"\n\t\"angles\" \"0 90 0\"\n\t\"pitch\" \"-45\"\n}}\n\
             entity\n{{\n\t\"id\" \"42\"\n\t\"classname\" \"info_player_start\"\n\t\"origin\" \"300 0 0\"\n\t\"angles\" \"0 180 0\"\n}}\n"
        );
        let doc = crate::doc::Doc::from_text(std::path::PathBuf::from("__test_handles_rings.vmf"), vmf).unwrap();
        let geo = [(plain.as_str(), false), (water.as_str(), false), (disp_box.as_str(), true)]
            .into_iter()
            .map(|(text, is_disp)| {
                let solid = crate::brushedit::parse(text).unwrap();
                let mut g = crate::scene::solid_geo(&solid);
                g.disp = is_disp;
                (g, crate::brushedit::key(text), crate::doc::SolidOwner::World)
            })
            .collect();
        let mut world = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(editor::Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: std::collections::HashSet::new(),
            found: std::collections::HashMap::new(),
        });
        world.insert_resource(crate::AppPaths(crate::scene::default_paths()));
        world.insert_resource(Settings::default());
        world.insert_resource(UiState::new());
        world.insert_resource(ViewState { snap: true, grid: 16.0, ..Default::default() });
        world.init_resource::<Ents>();
        world.init_resource::<Selection>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::brushes::BrushView>();
        crate::brushes::install(&mut world, crate::scene::BrushSet { ctx: Default::default(), pieces: Vec::new(), static_tris: Vec::new(), geo });
        let prop_pos = Vec3::from_array(crate::scene::to_bevy32([200.0, 100.0, 0.0]));
        let prop_e = world.spawn(Transform::from_translation(prop_pos)).id();
        {
            let mut ents = world.resource_mut::<Ents>();
            ents.roots.insert(40, prop_e);
            ents.pick.insert(40, editor::PickInfo {
                world_from_local: Mat4::from_translation(prop_pos),
                model: None,
                lo: prop_pos - Vec3::splat(16.0),
                hi: prop_pos + Vec3::splat(16.0),
                local_min: Vec3::splat(-16.0),
                local_max: Vec3::splat(16.0),
            });
        }
        world
    }

    #[test]
    fn ring_frame_separates_brushes_props_and_yaw_only_exclusions() {
        let mut world = ring_test_world();

        // props-only keeps exact local Euler frame
        world.resource_mut::<Selection>().ids.insert(40);
        assert_eq!(ring_frame(&world), RingFrame::Local([10.0, 40.0, 5.0]));

        // pitch-key light and player start stay yaw-only (alone and mixed with a prop)
        world.resource_mut::<Selection>().ids = [41].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<Selection>().ids = [42].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<Selection>().ids = [40, 41].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);

        // ordinary brush alone gets world axes
        world.resource_mut::<Selection>().ids.clear();
        world.resource_mut::<crate::brushes::BrushSel>().ids.insert(10);
        assert_eq!(ring_frame(&world), RingFrame::World);

        // ordinary mixed brush + prop gets world axes (not the prop's local Euler angles)
        world.resource_mut::<Selection>().ids.insert(40);
        assert_eq!(ring_frame(&world), RingFrame::World);

        // mixed brush + yaw-only point entity (selected or auto-carried) stays yaw-only
        world.resource_mut::<Selection>().ids = [41].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<Selection>().ids = [42].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<Selection>().ids.clear();
        world.resource_mut::<crate::brushes::BrushSel>().carried = vec![41];
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<crate::brushes::BrushSel>().carried.clear();

        // water, displacement, and point-driven shapes stay yaw-only
        world.resource_mut::<crate::brushes::BrushSel>().ids = [20].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<crate::brushes::BrushSel>().ids = [30].into_iter().collect();
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
        world.resource_mut::<crate::brushes::BrushSel>().ids = [10].into_iter().collect();
        world.resource_mut::<crate::brushes::BrushView>().whole = vec![("Дорога", 2)];
        assert_eq!(ring_frame(&world), RingFrame::YawOnly);
    }

    #[test]
    fn mixed_brush_prop_rotation_uses_snapped_turn_pivot_without_moving_translation_gizmo() {
        let mut world = ring_test_world();
        world.resource_mut::<crate::brushes::BrushSel>().ids.insert(10);
        world.resource_mut::<Selection>().ids.insert(40);
        {
            let mut v = world.resource_mut::<crate::brushes::BrushView>();
            v.lo = [0.0, 0.0, 0.0];
            v.hi = [64.0, 32.0, 16.0];
        }
        let turn = crate::brushes::turn_pivot(&world).unwrap();
        let want_rot = Vec3::from_array(crate::scene::to_bevy32([turn[0] as f32, turn[1] as f32, turn[2] as f32]));
        // translation gizmo stays on the mixed AABB bottom, while rotation rings use snapped turn_pivot
        let move_piv = pivot(&world).unwrap();
        assert!(move_piv.distance(want_rot) > 10.0, "{move_piv:?} vs {want_rot:?}");
        assert_eq!(rotate_pivot(&world), Some(want_rot));

        // starting a pitch ring drag takes the exact same pivot and Source Y axis
        let ray = Ray3d::new(want_rot + Vec3::new(0.0, 0.0, 200.0), Dir3::NEG_Z);
        start(&mut world, Part::Pitch, ray, None, None, false);
        {
            let d = world.resource::<UiState>().hd.drag.as_ref().unwrap();
            assert_eq!(d.pivot, want_rot);
            assert_eq!(d.axis, Vec3::NEG_Z);
        }
        world.resource_mut::<UiState>().hd.drag = None;

        // remembered brush turn pivot is retained on rotate_pivot
        crate::brushes::set_turn_pivot(&mut world, Some([16.0, 8.0, 0.0]));
        assert_eq!(rotate_pivot(&world), Some(Vec3::from_array(crate::scene::to_bevy32([16.0, 8.0, 0.0]))));

        // model-only selection keeps exact usual pivot
        world.resource_mut::<crate::brushes::BrushSel>().ids.clear();
        assert_eq!(rotate_pivot(&world), pivot(&world));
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

    #[test]
    fn horizontal_move_never_surface_snaps_by_default_or_for_multi_selection() {
        for part in [Part::Body, Part::Centre, Part::X, Part::Y, Part::XY, Part::Z, Part::XZ, Part::YZ] {
            // default setting (surface_snap = false) never shoves moved objects onto the floor
            assert!(!should_surface_snap(part, false, false, false, 1), "{part:?}");
            assert!(!should_surface_snap(part, false, false, false, 2), "{part:?}");
            // multi-selection / group always preserves relative heights even if surface_snap is enabled
            assert!(!should_surface_snap(part, true, false, false, 2), "{part:?}");
        }
        // explicit surface_snap opt-in only applies to a single unlifted, non-against horizontal move
        assert!(should_surface_snap(Part::Body, true, false, false, 1));
        assert!(should_surface_snap(Part::XY, true, false, false, 1));
        assert!(!should_surface_snap(Part::Z, true, false, false, 1));
        assert!(!should_surface_snap(Part::Body, true, true, false, 1));
        assert!(!should_surface_snap(Part::Body, true, false, true, 1));
    }

    #[test]
    fn horizontal_drag_preserves_world_z_and_rigid_group_offsets_with_grid_snap() {
        let mut world = World::new();
        world.insert_resource(UiState::new());
        world.init_resource::<Ents>();
        world.init_resource::<Selection>();
        world.insert_resource(ViewState { snap: true, grid: 16.0, ..Default::default() });
        world.insert_resource(Settings { stick: false, ..Default::default() });
        world.init_resource::<ButtonInput<KeyCode>>();

        // elevated single prop at Source (64, 64, 160) -> Bevy (64, 160, -64)
        let prop_start = Transform::from_translation(Vec3::from_array(crate::scene::to_bevy32([64.0, 64.0, 160.0])));
        let prop_e = world.spawn(prop_start).id();
        // lower prop at Source (64, 64, 32) -> Bevy (64, 32, -64), relative Z offset = 128
        let low_start = Transform::from_translation(Vec3::from_array(crate::scene::to_bevy32([64.0, 64.0, 32.0])));
        let low_e = world.spawn(low_start).id();
        world.resource_mut::<Ents>().roots.insert(10, prop_e);
        world.resource_mut::<Ents>().roots.insert(11, low_e);

        let keys = ButtonInput::<KeyCode>::default();
        // elevated single prop horizontal drag across lower floor (y=0) keeps exact Z=160 and snaps XY to 16
        let r0 = Ray3d::new(Vec3::new(64.0, 400.0, -64.0), Dir3::NEG_Y);
        start(&mut world, Part::XY, r0, Some(vec![10]), None, false);
        let r1 = Ray3d::new(Vec3::new(134.0, 400.0, -90.0), Dir3::NEG_Y);
        drag_to(&mut world, r1, Vec2::ZERO, &keys);
        let moved1 = to_source(world.get::<Transform>(prop_e).unwrap().translation);
        assert_eq!(moved1[2], 160.0);
        assert_eq!(moved1[0] % 16.0, 0.0);
        assert_eq!(moved1[1] % 16.0, 0.0);
        assert!(moved1[0] > 100.0);
        world.resource_mut::<UiState>().hd.drag = None;

        // repeated drag from the new position keeps exact Z=160
        let cur_b = world.get::<Transform>(prop_e).unwrap().translation;
        let r2 = Ray3d::new(Vec3::new(cur_b.x, 400.0, cur_b.z), Dir3::NEG_Y);
        start(&mut world, Part::Body, r2, Some(vec![10]), None, false);
        let r3 = Ray3d::new(Vec3::new(cur_b.x + 50.0, 400.0, cur_b.z - 30.0), Dir3::NEG_Y);
        drag_to(&mut world, r3, Vec2::ZERO, &keys);
        let moved2 = to_source(world.get::<Transform>(prop_e).unwrap().translation);
        assert_eq!(moved2[2], 160.0);
        assert!(moved2[0] > moved1[0]);
        world.resource_mut::<UiState>().hd.drag = None;

        // multi-selection horizontal drag applies one rigid translation preserving relative offset (0, 0, 128)
        *world.get_mut::<Transform>(prop_e).unwrap() = prop_start;
        *world.get_mut::<Transform>(low_e).unwrap() = low_start;
        let r_start = Ray3d::new(Vec3::new(64.0, 400.0, -64.0), Dir3::NEG_Y);
        start(&mut world, Part::Body, r_start, Some(vec![10, 11]), None, false);
        let r_end = Ray3d::new(Vec3::new(146.0, 400.0, -110.0), Dir3::NEG_Y);
        drag_to(&mut world, r_end, Vec2::ZERO, &keys);
        let hi_after = to_source(world.get::<Transform>(prop_e).unwrap().translation);
        let lo_after = to_source(world.get::<Transform>(low_e).unwrap().translation);
        assert_eq!(hi_after[2], 160.0);
        assert_eq!(lo_after[2], 32.0);
        assert!((hi_after[0] - lo_after[0]).abs() < 1e-4);
        assert!((hi_after[1] - lo_after[1]).abs() < 1e-4);
        assert_eq!(hi_after[2] - lo_after[2], 128.0);
        world.resource_mut::<UiState>().hd.drag = None;

        // explicit vertical move along Z applies exact grid-snapped vertical delta
        let r_z0 = Ray3d::new(Vec3::new(0.0, 96.0, 200.0), Dir3::NEG_Z);
        start(&mut world, Part::Z, r_z0, Some(vec![10, 11]), None, false);
        let r_z1 = Ray3d::new(Vec3::new(0.0, 144.0, 200.0), Dir3::NEG_Z);
        drag_to(&mut world, r_z1, Vec2::ZERO, &keys);
        let hi_z = to_source(world.get::<Transform>(prop_e).unwrap().translation);
        let lo_z = to_source(world.get::<Transform>(low_e).unwrap().translation);
        assert_eq!(hi_z[2] - lo_z[2], 128.0);
        assert_eq!(hi_z[2], 208.0);
        assert_eq!(lo_z[2], 80.0);
    }
}
