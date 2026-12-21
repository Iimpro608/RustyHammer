//! Guides in the 3D view while something is drawn, pulled, placed or moved: a grid of the snapping step on the
//! plane the work goes on, the point that lands on it, the length, width and height along the edges of what is
//! made, and how far a move has gone along each axis. The grid covers a patch round the work and fades out to its
//! edge; its lines are worked out again only when the plane, the patch or the step shown changes.
//!
//! Blocks, their grips and the move arrows are read here; every other tool says what it does through a
//! [`Guide`] of its own (see [`GUIDES`]), and the grid only draws it.
//!
//! The lines run through the point the snapping counts from: the world's origin where things land on whole
//! steps (a new block, a thing moved), the start of the move where blocks and their sides go by whole steps from
//! where they stood. So the marked point always sits on a line, whatever the block's own place.

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui;

use super::grips::Kind;
use super::handles::Part;
use super::{Tool, UiState, theme};
use crate::MainCam;
use crate::editor::{Editor, ViewState};
use crate::scene::{to_bevy, to_source};
use crate::settings::Settings;

type V3 = [f64; 3];

const M: f64 = crate::tools::UNITS_PER_M as f64;
/// Lines closer than this on screen (logical pixels) are left out for the next coarser level.
const MIN_PX: f64 = 7.0;
/// Cells from the middle of the patch to its edge, at most.
const MAX_CELLS: f64 = 24.0;
/// Pieces a line is cut into, so its brightness can fall off towards the edge of the patch.
const PIECES: usize = 10;
/// Off the plane towards the eye, units: a grid lying on a floor or a face would flicker in it.
const LIFT: f64 = 0.6;
/// Logical pixels; gizmo widths are physical, so they follow the window's scale.
const MINOR_W: f32 = 1.0;
const MAJOR_W: f32 = 1.7;
const MARK_W: f32 = 2.0;
/// Selected blocks past this many get no quiet sizes: a whole map selected is not a box worth measuring.
const QUIET_MAX: usize = 4000;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub(crate) struct GridMinor;

#[derive(Default, Reflect, GizmoConfigGroup)]
pub(crate) struct GridMajor;

/// The snap point and the legs of a move: over everything, as the handles are.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub(crate) struct GridMark;

pub fn add(app: &mut App) {
    app.init_resource::<WorkGrid>()
        .insert_gizmo_config(GridMinor, GizmoConfig { depth_bias: -0.002, line: GizmoLineConfig { width: MINOR_W, ..default() }, ..default() })
        .insert_gizmo_config(GridMajor, GizmoConfig { depth_bias: -0.002, line: GizmoLineConfig { width: MAJOR_W, ..default() }, ..default() })
        .insert_gizmo_config(GridMark, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: MARK_W, ..default() }, ..default() })
        .add_systems(Update, (gather, draw, widths).chain().after(crate::actions::run_actions))
        .add_systems(bevy_egui::EguiPrimaryContextPass, labels.after(super::ui_system).run_if(|s: Res<crate::app::Session>| !s.start));
}

// ------------------------------------------------------------------------------------------ sums

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn mul(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn mid(lo: V3, hi: V3) -> V3 {
    mul(add3(lo, hi), 0.5)
}

/// A plane with its own two directions, Source: the grid's lines run along `u` and `v` through `o`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame3 {
    pub o: V3,
    pub u: V3,
    pub v: V3,
    pub n: V3,
}

impl Frame3 {
    pub fn at(&self, a: f64, b: f64) -> V3 {
        add3(self.o, add3(mul(self.u, a), mul(self.v, b)))
    }

    /// `p` along u, along v, and off the plane.
    pub fn local(&self, p: V3) -> V3 {
        let q = sub3(p, self.o);
        [dot(q, self.u), dot(q, self.v), dot(q, self.n)]
    }

    /// `p` put down onto the plane.
    pub fn onto(&self, p: V3) -> V3 {
        let l = self.local(p);
        self.at(l[0], l[1])
    }

    /// `p` on the plane, on the nearest node of a grid of `step`.
    pub fn snap(&self, p: V3, step: f64) -> V3 {
        let l = self.local(p);
        self.at((l[0] / step).round() * step, (l[1] / step).round() * step)
    }

    /// Level at height `z`, its lines turned `yaw` degrees and running through `origin`.
    pub fn level(z: f64, yaw: f64, origin: V3) -> Frame3 {
        let (s, c) = yaw.to_radians().sin_cos();
        Frame3 { o: [origin[0], origin[1], z], u: [c, s, 0.0], v: [-s, c, 0.0], n: [0.0, 0.0, 1.0] }
    }

    /// Upright, square to the level direction `n`, on the side of a box (`mid`, `half` along `n`) away from the
    /// eye: it stands behind what is worked on instead of cutting through it. Lines through `origin`.
    pub fn upright_on(n: V3, along: V3, eye: V3, mid: V3, half: f64, origin: V3) -> Frame3 {
        let side = if dot(sub3(eye, mid), n) > 0.0 { -half } else { half };
        let p = add3(mid, mul(n, side));
        let o = add3(origin, mul(n, dot(sub3(p, origin), n)));
        Frame3 { o, u: along, v: [0.0, 0.0, 1.0], n }
    }

    /// Upright, square to whichever of a box's level directions (the box turned `yaw`) the eye looks along more.
    pub fn upright(yaw: f64, look: V3, eye: V3, mid: V3, size: V3, origin: V3) -> Frame3 {
        let (s, c) = yaw.to_radians().sin_cos();
        let (a, b) = ([c, s, 0.0], [-s, c, 0.0]);
        if dot(look, a).abs() >= dot(look, b).abs() {
            Frame3::upright_on(a, b, eye, mid, size[0] / 2.0, origin)
        } else {
            Frame3::upright_on(b, a, eye, mid, size[1] / 2.0, origin)
        }
    }
}

/// The round patch of a plane the grid covers: its middle in the plane's own coordinates and its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plane {
    pub f: Frame3,
    pub centre: [f64; 2],
    pub radius: f64,
}

/// One piece of a grid line, Source, with the brightness at its two ends (0 at the edge of the patch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seg {
    pub a: V3,
    pub b: V3,
    pub fa: f32,
    pub fb: f32,
    pub major: bool,
}

/// A box measured along its edges: its middle, its turn about the vertical (degrees), its width, depth and
/// height along that turn. Bright while it is drawn or pulled, faint for a block that is only selected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sizes {
    pub mid: V3,
    pub yaw: f64,
    pub size: V3,
    pub quiet: bool,
    pub stuck: bool,
}

impl Sizes {
    pub(crate) fn of_box(lo: V3, hi: V3, quiet: bool) -> Sizes {
        Sizes { mid: mid(lo, hi), yaw: 0.0, size: sub3(hi, lo), quiet, stuck: false }
    }

    /// A point given in the box's own directions from its middle.
    fn world(&self, l: V3) -> V3 {
        let (s, c) = self.yaw.to_radians().sin_cos();
        [self.mid[0] + l[0] * c - l[1] * s, self.mid[1] + l[0] * s + l[1] * c, self.mid[2] + l[2]]
    }

    fn own(&self, p: V3) -> V3 {
        let (s, c) = self.yaw.to_radians().sin_cos();
        let q = sub3(p, self.mid);
        [q[0] * c + q[1] * s, -q[0] * s + q[1] * c, q[2]]
    }

    pub(crate) fn corners(&self) -> Vec<V3> {
        let h = mul(self.size, 0.5);
        let mut out = Vec::with_capacity(8);
        for x in [-h[0], h[0]] {
            for y in [-h[1], h[1]] {
                for z in [-h[2], h[2]] {
                    out.push(self.world([x, y, z]));
                }
            }
        }
        out
    }

    fn bottom(&self) -> f64 {
        self.mid[2] - self.size[2] / 2.0
    }

    /// A low corner: its grid is counted from there.
    fn corner(&self) -> V3 {
        self.world([-self.size[0] / 2.0, -self.size[1] / 2.0, -self.size[2] / 2.0])
    }
}

/// The three edges sizes are written along, Source: width and depth on the bottom edges nearest the eye, height on
/// one of the two upright edges beside the nearest corner, `side` picking which.
pub(crate) fn size_edges(s: &Sizes, eye: V3, side: bool) -> [(V3, V3); 3] {
    let e = s.own(eye);
    let h = mul(s.size, 0.5);
    let near = |k: usize| if e[k] > 0.0 { h[k] } else { -h[k] };
    let far = |k: usize| -near(k);
    let z = -h[2];
    let (x, y) = if side { (far(0), near(1)) } else { (near(0), far(1)) };
    let w = |l: V3| s.world(l);
    [(w([-h[0], near(1), z]), w([h[0], near(1), z])), (w([near(0), -h[1], z]), w([near(0), h[1], z])), (w([x, y, -h[2]]), w([x, y, h[2]]))]
}

/// Spacing of the lines drawn and of the brighter ones, from the snapping step, logical pixels per unit at the
/// patch and its radius. Lines too close on screen, or too many across the patch, give way to every second
/// one, and so on; the bright ones are four to eight of the drawn cells apart and stay on the snapping step's
/// multiples, so they keep their places when the view comes nearer.
pub(crate) fn levels(step: f64, ppu: f64, radius: f64) -> (f64, f64) {
    let step = step.max(1.0);
    let mut minor = step;
    let mut n = 0;
    while (minor * ppu < MIN_PX || radius / minor > MAX_CELLS) && n < 24 {
        minor *= 2.0;
        n += 1;
    }
    (minor, step * 2f64.powi((n + 2).max(3)))
}

/// Logical pixels one unit takes at `dist` from the eye. A minimised window has no height: never zero, so
/// nothing divided by it runs off to infinity.
pub(crate) fn per_unit(view_h: f64, fov: f64, dist: f64) -> f64 {
    (view_h.max(1.0) / (2.0 * (fov / 2.0).tan().max(1e-3) * dist.max(1.0))).max(1e-6)
}

/// Radius of the patch: round what is worked on and a little past it; while working, also a fair part of
/// what the eye sees from `dist`, so a small block far off still has cells round it.
pub(crate) fn patch_radius(box_r: f64, dist: f64, step: f64, quiet: bool) -> f64 {
    let r = if quiet { (box_r * 1.15 + 2.0 * step).max(4.0 * step) } else { (box_r * 1.2 + 3.0 * step).max(dist * 0.3).max(6.0 * step) };
    r.min(30000.0)
}

/// How bright a line is at `x` of the patch's radius from its middle.
fn fade(x: f64) -> f32 {
    let t = (1.0 - x * x).max(0.0);
    (t * t.sqrt()) as f32
}

/// The grid lines of a patch, cut into pieces that fade towards its round edge.
pub(crate) fn lines(p: &Plane, minor: f64, major: f64) -> Vec<Seg> {
    let r = p.radius;
    let mut out = Vec::new();
    if r <= 0.0 || minor <= 0.0 {
        return out;
    }
    for (along, across) in [(0, 1), (1, 0)] {
        let c = p.centre[along];
        let k0 = ((c - r) / minor).ceil() as i64;
        let k1 = ((c + r) / minor).floor() as i64;
        for k in k0..=k1 {
            let x = k as f64 * minor;
            let off = x - c;
            let half = (r * r - off * off).max(0.0).sqrt();
            if half < minor * 0.5 {
                continue;
            }
            let is_major = ((x / major).round() * major - x).abs() < 1e-6 * major.max(1.0);
            let at = |s: f64| {
                let mut l = [0.0; 2];
                l[along] = x;
                l[across] = p.centre[across] + s;
                p.f.at(l[0], l[1])
            };
            let f = |s: f64| fade((off * off + s * s).sqrt() / r);
            for i in 0..PIECES {
                let s0 = -half + 2.0 * half * i as f64 / PIECES as f64;
                let s1 = -half + 2.0 * half * (i + 1) as f64 / PIECES as f64;
                out.push(Seg { a: at(s0), b: at(s1), fa: f(s0), fb: f(s1), major: is_major });
            }
        }
    }
    out
}

/// A length as the editor shows it to a beginner: units, and metres beside them, «128 ед. ≈ 2,4 м».
pub(crate) fn len_text(u: f64) -> String {
    let u = (u * 100.0).round() / 100.0;
    let m = u / M;
    let places = if (u - u.round()).abs() > 1e-6 { 2 } else { 0 };
    format!("{} ед. ≈ {} м", crate::names::num(u, places), crate::names::num(m, if m < 1.0 { 2 } else { 1 }))
}

/// A move along one axis: «X +64».
pub(crate) fn shift_text(axis: usize, v: f64) -> String {
    let r = (v * 100.0).round() / 100.0 + 0.0;
    let n = crate::names::num(r.abs(), 2);
    format!("{} {}{n}", ["X", "Y", "Z"][axis], if r < 0.0 { "−" } else { "+" })
}

/// Sizes of a pipe or a dome as it will be made: round, and a tall dome as high as half its width.
pub(crate) fn round_sizes(r: &crate::roundblock::Round) -> Sizes {
    let o = r.frame.o;
    Sizes { mid: [o[0], o[1], o[2] + r.h / 2.0], yaw: 0.0, size: [2.0 * r.r[0], 2.0 * r.r[1], r.h], quiet: false, stuck: false }
}

/// `r` moved inside `view`; none when it does not fit there at all.
pub(crate) fn inside(r: egui::Rect, view: egui::Rect) -> Option<egui::Rect> {
    if r.width() > view.width() || r.height() > view.height() {
        return None;
    }
    let dx = (view.min.x - r.min.x).max(0.0) + (view.max.x - r.max.x).min(0.0);
    let dy = (view.min.y - r.min.y).max(0.0) + (view.max.y - r.max.y).min(0.0);
    Some(r.translate(egui::vec2(dx, dy)))
}

fn src(v: Vec3) -> V3 {
    to_source(v).map(|x| x as f64)
}

fn bevy(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

// ------------------------------------------------------------------------------------------ what goes on

/// What the work going on is, before the patch is fitted to the view.
#[derive(Clone, Debug, PartialEq)]
struct Work {
    f: Frame3,
    /// What is worked on, in the plane's coordinates: the patch is centred on it and covers it.
    lo: [f64; 2],
    hi: [f64; 2],
    step: f64,
    mark: Option<V3>,
    sizes: Option<Sizes>,
    /// A move: where the pivot was and how far it went.
    shift: Option<(V3, V3)>,
    quiet: bool,
    /// Moving goes freely, not by the step: the grid only shows the step, paler, and nothing is marked.
    free: bool,
    notes: Vec<Note>,
    /// Told by a tool's guide: its step and whether it snaps are its own, not the blocks' ones.
    own: bool,
}

impl Work {
    fn new(f: Frame3, pts: &[V3], step: f64) -> Work {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in pts {
            let l = f.local(*p);
            for k in 0..2 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(l[k]);
            }
        }
        if lo[0] > hi[0] {
            (lo, hi) = ([0.0; 2], [0.0; 2]);
        }
        Work { f, lo, hi, step, mark: None, sizes: None, shift: None, quiet: false, free: false, notes: Vec::new(), own: false }
    }
}

/// What the eye and the keys are doing this frame, for the tools' guides.
pub(crate) struct Look {
    pub eye: V3,
    pub look: V3,
    pub ray: Option<Ray3d>,
    pub ctrl: bool,
    pub alt: bool,
}

/// Words beside a line from `a` to `b` (a point when they meet), Source; `line` draws the line too.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Note {
    pub a: V3,
    pub b: V3,
    pub text: String,
    pub line: bool,
}

/// What a tool tells the grid about the work it does now: the plane it goes on, its lines running through where
/// the tool counts its steps from, the points worked on, the step really in force, the point that lands on the
/// grid, and what to measure.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Guide {
    pub f: Frame3,
    pub pts: Vec<V3>,
    pub step: f64,
    /// The tool does not go by the step now (snapping off, Ctrl held): the grid paler, nothing marked.
    pub free: bool,
    pub mark: Option<V3>,
    pub sizes: Option<Sizes>,
    pub notes: Vec<Note>,
}

impl Guide {
    pub fn new(f: Frame3, pts: Vec<V3>, step: f64) -> Guide {
        Guide { f, pts, step: step.max(1.0), free: false, mark: None, sizes: None, notes: Vec::new() }
    }

    /// Level at the height of `p`, lines through `origin`, `p` itself marked where it lands on them.
    pub fn level_at(p: V3, origin: V3, step: f64, free: bool) -> Guide {
        let f = Frame3::level(p[2], 0.0, origin);
        let mut g = Guide::new(f, vec![p], step);
        g.free = free;
        g.mark = (!free).then(|| f.onto(p));
        g
    }

    fn work(self) -> Work {
        let mut pts = self.pts;
        if let Some(s) = &self.sizes {
            pts.extend(s.corners());
        }
        pts.extend(self.mark);
        let mut w = Work::new(self.f, &pts, self.step);
        w.mark = self.mark.filter(|_| !self.free);
        w.free = self.free;
        w.sizes = self.sizes;
        w.notes = self.notes;
        w.own = true;
        w
    }
}

/// The tools that tell the grid what they do, asked in turn: the first that has work going on wins.
const GUIDES: &[fn(&World, &Look) -> Option<Guide>] = &[
    crate::build::guide,
    crate::shape::guide,
    crate::water::guide,
    super::guides::place,
    super::guides::thing,
    super::guides::ladder,
    super::guides::clip,
    super::guides::shapecut,
    super::cutout::guide,
    super::guides::ground_add,
    super::guides::ground_new,
    super::guides::ground_size,
    super::guides::cordon,
    super::guides::outline_edit,
];

/// Map, document revision and the blocks: a box found for them holds until one of these changes. The map's
/// own number keeps another map, where block ids start over, from taking this one's box.
type ShapeKey = (u64, u64, usize, u64, u64);

pub(crate) fn shape_key(epoch: u64, revision: u64, ids: &BTreeSet<u64>) -> ShapeKey {
    (epoch, revision, ids.len(), ids.first().copied().unwrap_or(0), ids.last().copied().unwrap_or(0))
}

/// Blocks as the sizes need them: their world box and, for one block, its own turned box.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    bounds: Option<(V3, V3)>,
    own: Option<(f64, V3, V3)>,
}

impl Shape {
    fn sizes(&self, quiet: bool) -> Option<Sizes> {
        match (self.own, self.bounds) {
            (Some((yaw, size, mid)), _) => Some(Sizes { mid, yaw, size, quiet, stuck: false }),
            (None, Some((lo, hi))) => Some(Sizes::of_box(lo, hi, quiet)),
            _ => None,
        }
    }
}

fn shape(world: &World, ids: &BTreeSet<u64>, kept: &Option<(ShapeKey, Shape)>, fresh: &mut Option<(ShapeKey, Shape)>) -> Option<Shape> {
    let ed = world.get_resource::<Editor>()?;
    let key = shape_key(ed.doc.epoch, ed.revision, ids);
    if let Some((k, s)) = kept.as_ref().or(fresh.as_ref()) {
        if *k == key {
            return Some(*s);
        }
    }
    let bounds = world.get_resource::<crate::brushes::Brushes>()?.bounds(ids);
    let own = match ids.iter().next() {
        Some(id) if ids.len() == 1 => ed.doc.solid(*id).filter(|t| !crate::brushedit::has_disp(t)).and_then(crate::reshape::own_frame),
        _ => None,
    };
    let s = Shape { bounds, own };
    *fresh = Some((key, s));
    Some(s)
}

fn camera(world: &mut World) -> Option<(Camera, GlobalTransform, f32)> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform, &Projection), With<MainCam>>();
    q.iter(world).next().map(|(c, g, p)| (c.clone(), *g, if let Projection::Perspective(p) = p { p.fov } else { 1.0 }))
}

/// Where a ray meets a plane.
fn ray_meets(f: &Frame3, ray: Option<Ray3d>) -> Option<V3> {
    let r = ray?;
    let (o, d) = (src(r.origin), src(*r.direction));
    let den = dot(f.n, d);
    if den.abs() < 1e-4 {
        return None;
    }
    let t = dot(f.n, sub3(f.o, o)) / den;
    (t > 0.0 && t < 60000.0).then(|| add3(o, mul(d, t)))
}

pub(crate) fn frame_of(f: &crate::polyblock::Frame) -> Frame3 {
    Frame3 { o: f.o, u: f.u, v: f.v, n: f.n }
}

/// With Ctrl or no snapping things go a unit at a time: a grid that fine is mostly too dense to draw, and a coarser one
/// would put the point between its lines. So the grid stays at the snapping step, paler, with nothing marked on it.
fn work(world: &World, eye: V3, look: V3, ray: Option<Ray3d>, kept: &Option<(ShapeKey, Shape)>, fresh: &mut Option<(ShapeKey, Shape)>) -> Option<Work> {
    let mut w = going_on(world, eye, look, ray, kept, fresh)?;
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let view = world.resource::<ViewState>();
    if !w.quiet && !w.own && view.move_step(ctrl) < view.block_grid() {
        w.free = true;
        w.mark = None;
        w.step = view.block_grid() as f64;
    }
    Some(w)
}

fn going_on(world: &World, eye: V3, look: V3, ray: Option<Ray3d>, kept: &Option<(ShapeKey, Shape)>, fresh: &mut Option<(ShapeKey, Shape)>) -> Option<Work> {
    let u = world.resource::<UiState>();
    if u.browser.big {
        return None;
    }
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let view = world.resource::<ViewState>();
    let block_step = view.move_step(ctrl) as f64;

    if let Some(d) = super::handles::drag_now(world) {
        if matches!(d.part, Part::Ring | Part::Pitch | Part::Roll) {
            return None;
        }
        let t = src(d.t);
        let p0 = src(d.pivot);
        let p1 = add3(p0, t);
        let (lo0, hi0) = match d.start_box {
            Some((a, b)) => {
                let (a, b) = (src(a), src(b));
                ([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])))
            }
            None => (p0, p0),
        };
        let (lo, hi) = (add3(lo0, t), add3(hi0, t));
        // blocks go by whole steps from where they stood, things land on the steps themselves
        let (step, origin) = if d.blocks { (block_step, lo0) } else { (view.block_grid() as f64, [0.0; 3]) };
        let (m, size) = (mid(lo, hi), sub3(hi, lo));
        let f = match d.part {
            Part::Z => Frame3::upright(0.0, look, eye, m, size, origin),
            Part::Centre | Part::Body if d.lifting => Frame3::upright(0.0, look, eye, m, size, origin),
            Part::XZ => Frame3::upright_on([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], eye, m, size[1] / 2.0, origin),
            Part::YZ => Frame3::upright_on([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], eye, m, size[0] / 2.0, origin),
            _ if d.blocks => Frame3::level(lo[2], 0.0, origin),
            // a thing stands by its origin: the grid is where it would be put down
            _ => Frame3::level(p1[2], 0.0, origin),
        };
        let mut w = Work::new(f, &Sizes::of_box(lo, hi, false).corners(), step);
        // laid against a neighbour, the move goes by the neighbour's face and not by the step: no point on the grid then
        let caught = d.blocks && crate::stick::current().is_some_and(|s| s.catches.iter().any(|c| f.n[c.axis].abs() < 0.5));
        w.mark = (!caught).then(|| f.onto(if d.blocks { lo } else { p1 }));
        w.shift = t.iter().any(|v| v.abs() >= 0.01).then_some((p0, t));
        return Some(w);
    }

    if let Some(d) = &u.grips.drag {
        let origin = src(d.grip.center);
        match d.grip.kind {
            Kind::Face(_) | Kind::Stretch(_) => {
                let ids: BTreeSet<u64> = match d.grip.kind {
                    Kind::Face(_) => [d.brush].into(),
                    _ => world.resource::<crate::brushes::BrushSel>().ids.clone(),
                };
                let mut s = shape(world, &ids, kept, fresh)?.sizes(false)?;
                let n = src(d.grip.normal);
                let nl = s.own(add3(s.mid, n));
                let along = (0..3).find(|k| nl[*k].abs() > 1.0 - 1e-4);
                let dist = d.dist as f64;
                if let Some(k) = along {
                    s.size[k] += dist;
                    s.mid = add3(s.mid, mul(n, dist / 2.0));
                }
                let upright = along == Some(2) || (along.is_none() && n[2].abs() > 0.7);
                let f = if upright { Frame3::upright(s.yaw, look, eye, s.mid, s.size, origin) } else { Frame3::level(s.bottom(), s.yaw, origin) };
                let mut w = Work::new(f, &s.corners(), block_step);
                w.mark = Some(f.onto(add3(origin, mul(n, dist))));
                // a slanted side changes no size along the box's own edges
                w.sizes = along.filter(|_| s.size.iter().all(|v| *v > 0.0)).map(|_| s);
                return Some(w);
            }
            Kind::Corner(_) | Kind::Edge(..) => {
                let p = src(d.grip.center + d.off);
                let up = alt != u.grips.slope;
                let f = if up { Frame3::upright(0.0, look, eye, p, [0.0; 3], origin) } else { Frame3::level(p[2], 0.0, origin) };
                let mut w = Work::new(f, &[p, origin], block_step);
                w.mark = Some(f.onto(p));
                return Some(w);
            }
        }
    }

    let lk = Look { eye, look, ray, ctrl, alt };
    if let Some(g) = GUIDES.iter().find_map(|g| g(world, &lk)) {
        return Some(g.work());
    }

    if u.tool == Tool::Block {
        let step = block_step;
        let hit = u.hit.filter(|_| !u.over_ui).map(|(p, n)| (src(p), src(n)));
        match u.block_shape {
            "text" => return None,
            "outline" => {
                if u.outline.edit.is_some() {
                    return None;
                }
                let o = &u.outline;
                let (f, mark) = match o.plane.or(o.face) {
                    // corners on a wall go by the grid of the wall's own plane
                    Some(fr) => {
                        let f = frame_of(&fr);
                        (f, o.pointer.or_else(|| hit.map(|h| f.snap(h.0, step))))
                    }
                    None => {
                        let p = o.pointer.or_else(|| hit.map(|h| [(h.0[0] / step).round() * step, (h.0[1] / step).round() * step, h.0[2]]))?;
                        let z = o.pts.first().map_or(p[2], |q| q[2]);
                        (Frame3::level(z, 0.0, [0.0; 3]), Some(p))
                    }
                };
                let pts: Vec<V3> = o.pts.iter().copied().chain(mark).collect();
                if pts.is_empty() {
                    return None;
                }
                let mut w = Work::new(f, &pts, step);
                w.mark = mark.map(|m| f.onto(m));
                return Some(w);
            }
            "figure" => {
                let (face, start) = u.fig.plane_now();
                let f = match face {
                    Some(fr) => frame_of(&fr),
                    None => Frame3::level(start.map(|s| s[2]).or(hit.map(|h| h.0[2]))?, 0.0, [0.0; 3]),
                };
                let mark = ray_meets(&f, ray).map(|p| f.snap(p, step));
                let pts: Vec<V3> = start.into_iter().chain(mark).collect();
                if pts.is_empty() {
                    return None;
                }
                let mut w = Work::new(f, &pts, step);
                w.mark = mark;
                return Some(w);
            }
            _ => {}
        }
        if let Some((lo, hi)) = u.block_box {
            // the corner the pointer pulls: the one away from where the drag began
            let start = u.block.map(src).unwrap_or(lo);
            let pulled = |k: usize| if (start[k] - lo[k]).abs() < (start[k] - hi[k]).abs() { hi[k] } else { lo[k] };
            let sizes = match u.round.recipe(u.block_shape, lo, hi, u.block_height) {
                Some(r) => round_sizes(&r),
                None => Sizes::of_box(lo, hi, false),
            };
            let sizes = Sizes { stuck: u.block_stuck.iter().any(|s| *s), ..sizes };
            // Alt sets the height: the grid stands behind the block and the mark rides on its top
            let (f, mark) = if u.lift.holding() {
                let f = Frame3::upright(0.0, look, eye, sizes.mid, sizes.size, [0.0; 3]);
                (f, f.onto([pulled(0), pulled(1), sizes.mid[2] + sizes.size[2] / 2.0]))
            } else {
                (Frame3::level(lo[2], 0.0, [0.0; 3]), [pulled(0), pulled(1), lo[2]])
            };
            let mut w = Work::new(f, &sizes.corners(), step);
            w.mark = (!sizes.stuck).then_some(mark);
            w.sizes = Some(sizes);
            return Some(w);
        }
        let p = u.block.map(src).or(hit.map(|h| h.0))?;
        let f = Frame3::level(p[2], 0.0, [0.0; 3]);
        let q = f.snap(p, step);
        let mut w = Work::new(f, &[q], step);
        w.mark = Some(q);
        return Some(w);
    }

    if matches!(u.tool, Tool::Select | Tool::Move) && u.hd.drag.is_none() {
        let sel = world.get_resource::<crate::brushes::BrushSel>()?;
        if sel.ids.is_empty() || sel.ids.len() > QUIET_MAX {
            return None;
        }
        let s = shape(world, &sel.ids, kept, fresh)?.sizes(true)?;
        let f = Frame3::level(s.bottom(), s.yaw, s.corner());
        let mut w = Work::new(f, &s.corners(), view.block_grid() as f64);
        w.sizes = Some(s);
        w.quiet = true;
        return Some(w);
    }
    None
}

#[derive(PartialEq, Clone, Copy)]
struct Key {
    frame: [i64; 12],
    centre: [i64; 2],
    radius: i64,
    minor: i64,
    major: i64,
}

#[derive(Resource, Default)]
pub struct WorkGrid {
    key: Option<Key>,
    pub(crate) plane: Option<Plane>,
    /// The step things go by; the lines drawn may be coarser.
    pub(crate) step: f64,
    pub(crate) minor: f64,
    pub(crate) major: f64,
    segs: Vec<Seg>,
    /// Brightness of the whole grid: low when only selected, or when the move does not go by the step.
    dim: f32,
    /// Off the plane towards the eye.
    lift: V3,
    pub(crate) mark: Option<V3>,
    /// Units per logical pixel at the mark, for its size on screen.
    mark_upp: f64,
    pub(crate) sizes: Option<Sizes>,
    pub(crate) shift: Option<(V3, V3)>,
    pub(crate) notes: Vec<Note>,
    /// Sizes told by a tool's guide, not a block's: marked under their own name for the checks.
    own: bool,
    /// Blocks' boxes, kept until the map, the document or the blocks change.
    shape: Option<(ShapeKey, Shape)>,
}

impl WorkGrid {
    fn clear(&mut self) {
        let shape = self.shape.take();
        *self = WorkGrid { shape, ..default() };
    }
}

fn gather(world: &mut World) {
    // the start screen, or no map open: nothing of the last map may stay
    if world.get_resource::<crate::app::Session>().is_none_or(|s| s.start) || !world.contains_resource::<Editor>() {
        if let Some(mut g) = world.get_resource_mut::<WorkGrid>() {
            *g = WorkGrid::default();
        }
        return;
    }
    let (grid_on, sizes_on) = {
        let s = world.resource::<Settings>();
        (s.work_grid, s.block_sizes)
    };
    let cam = camera(world);
    let view_h = cam.as_ref().and_then(|c| c.0.logical_viewport_size()).map_or(0.0, |s| s.y as f64);
    // a minimised window has a view of no size: nothing to draw into
    let (Some((c, gt, fov)), true, true) = (cam, grid_on || sizes_on, view_h >= 1.0) else {
        world.resource_mut::<WorkGrid>().clear();
        return;
    };
    let eye = src(gt.translation());
    let look = src(gt.forward().as_vec3());
    let ray = world.resource::<UiState>().cursor.and_then(|p| c.viewport_to_world(&gt, p).ok());
    let kept = world.resource::<WorkGrid>().shape;
    let mut fresh = None;
    let w = work(world, eye, look, ray, &kept, &mut fresh);
    if fresh.is_some() {
        world.resource_mut::<WorkGrid>().shape = fresh;
    }
    let Some(w) = w else {
        world.resource_mut::<WorkGrid>().clear();
        return;
    };
    let dist = |p: V3| dot(sub3(p, eye), sub3(p, eye)).sqrt();
    let centre = [(w.lo[0] + w.hi[0]) / 2.0, (w.lo[1] + w.hi[1]) / 2.0];
    let box_r = ((w.hi[0] - w.lo[0]).powi(2) + (w.hi[1] - w.lo[1]).powi(2)).sqrt() / 2.0;
    let d = dist(w.f.at(centre[0], centre[1]));
    let ppu = per_unit(view_h, fov as f64, d);
    let radius0 = patch_radius(box_r, d, w.step, w.quiet);
    let (minor, major) = levels(w.step, ppu, radius0);
    // the patch moves and grows by whole cells: no new lines for every pixel the work or the eye goes
    let q = |x: f64| (x / minor).round() as i64;
    let radius = (radius0 / minor).ceil() * minor;
    let fb = |v: V3, k: f64| v.map(|x| (x * k).round() as i64);
    let fr = [fb(w.f.o, 16.0), fb(w.f.u, 1e4), fb(w.f.v, 1e4), fb(w.f.n, 1e4)];
    let key = Key { frame: [fr[0], fr[1], fr[2], fr[3]].concat().try_into().unwrap_or([0; 12]), centre: [q(centre[0]), q(centre[1])], radius: q(radius), minor: minor as i64, major: major as i64 };
    let mark_upp = w.mark.map_or(1.0, |m| 1.0 / per_unit(view_h, fov as f64, dist(m)));
    let side = if dot(sub3(eye, w.f.o), w.f.n) >= 0.0 { LIFT } else { -LIFT };
    let mut g = world.resource_mut::<WorkGrid>();
    g.lift = mul(w.f.n, side);
    g.dim = if w.quiet || w.free { 0.45 } else { 1.0 };
    g.mark = w.mark.filter(|_| grid_on);
    g.mark_upp = mark_upp;
    g.step = w.step;
    g.sizes = w.sizes.filter(|_| sizes_on);
    g.shift = w.shift.filter(|_| sizes_on);
    g.notes = if sizes_on { w.notes } else { Vec::new() };
    g.own = w.own;
    if !grid_on {
        g.key = None;
        g.plane = None;
        g.segs.clear();
        return;
    }
    if g.key == Some(key) {
        return;
    }
    let plane = Plane { f: w.f, centre: [key.centre[0] as f64 * minor, key.centre[1] as f64 * minor], radius };
    g.segs = lines(&plane, minor, major);
    g.plane = Some(plane);
    g.minor = minor;
    g.major = major;
    g.key = Some(key);
}

// ------------------------------------------------------------------------------------------ drawing

fn draw(g: Res<WorkGrid>, mut minor: Gizmos<GridMinor>, mut major: Gizmos<GridMajor>, mut mark: Gizmos<GridMark>) {
    let k = g.dim;
    if g.plane.is_some() {
        for s in &g.segs {
            let (a, b) = (bevy(add3(s.a, g.lift)), bevy(add3(s.b, g.lift)));
            if s.major {
                major.line_gradient(a, b, Color::srgba(1.0, 1.0, 1.0, 0.8 * k * s.fa), Color::srgba(1.0, 1.0, 1.0, 0.8 * k * s.fb));
            } else {
                minor.line_gradient(a, b, Color::srgba(0.85, 0.92, 1.0, 0.42 * k * s.fa), Color::srgba(0.85, 0.92, 1.0, 0.42 * k * s.fb));
            }
        }
    }
    if let (Some(m), Some(p)) = (g.mark, &g.plane) {
        // pale yellow: reads on the orange of a missing texture, on grass and on stone alike
        let c = Color::srgb(1.0, 0.95, 0.55);
        let at = bevy(m);
        let n = (bevy(p.f.n) - bevy([0.0; 3])).normalize_or(Vec3::Y);
        let turn = Quat::from_rotation_arc(Vec3::Z, n);
        mark.circle(Isometry3d::new(at, turn), (g.mark_upp * 7.0) as f32, c);
        mark.circle(Isometry3d::new(at, turn), (g.mark_upp * 2.5) as f32, c);
        for dir in [p.f.u, p.f.v] {
            let d = bevy(mul(dir, g.mark_upp * 12.0)) - bevy([0.0; 3]);
            mark.line(at - d, at + d, c);
        }
    }
    for n in g.notes.iter().filter(|n| n.line) {
        mark.line(bevy(n.a), bevy(n.b), Color::srgba(1.0, 0.95, 0.55, 0.8));
    }
    if let Some((p0, t)) = g.shift {
        // along X, then Y, then Z: each leg in the colour of its arrow
        let mut a = p0;
        for k in 0..3 {
            if t[k].abs() < 0.01 {
                continue;
            }
            let mut b = a;
            b[k] += t[k];
            let col = theme::AXIS[k];
            mark.line(bevy(a), bevy(b), Color::srgb_u8(col.r(), col.g(), col.b()));
            a = b;
        }
    }
}

/// Line widths follow the window's scale; the store is touched only when that changes.
fn widths(win: Query<&Window, With<bevy::window::PrimaryWindow>>, mut store: ResMut<GizmoConfigStore>, mut last: Local<f32>) {
    let s = win.iter().next().map_or(1.0, |w| w.scale_factor());
    if (*last - s).abs() < 1e-4 {
        return;
    }
    *last = s;
    store.config_mut::<GridMinor>().0.line.width = MINOR_W * s;
    store.config_mut::<GridMajor>().0.line.width = MAJOR_W * s;
    store.config_mut::<GridMark>().0.line.width = MARK_W * s;
}

/// Where a label goes beside a line on screen: off its middle, square to it, away from `from` (the middle of
/// what it measures), `push` points further out.
fn beside(a: egui::Pos2, b: egui::Pos2, from: egui::Pos2, size: egui::Vec2, push: f32) -> egui::Rect {
    let m = a + (b - a) * 0.5;
    let e = (b - a).normalized();
    let mut n = egui::vec2(-e.y, e.x);
    if !n.x.is_finite() || n.length_sq() < 0.5 {
        n = (m - from).normalized();
    }
    if n.dot(m - from) < 0.0 {
        n = -n;
    }
    if !n.x.is_finite() || n.length_sq() < 0.5 {
        n = egui::vec2(0.0, 1.0);
    }
    let reach = 6.0 + push + n.x.abs() * size.x / 2.0 + n.y.abs() * size.y / 2.0;
    egui::Rect::from_center_size(m + n * reach, size)
}

fn labels(
    mut contexts: bevy_egui::EguiContexts,
    g: Res<WorkGrid>,
    u: Res<UiState>,
    cam: Query<(&Camera, &GlobalTransform), With<MainCam>>,
    mut actions: ResMut<crate::actions::Actions>,
) -> Result {
    let mut report = serde_json::json!({
        "plane": g.plane.map(|p| serde_json::json!({"o": p.f.o, "u": p.f.u, "v": p.f.v, "n": p.f.n, "centre": p.centre, "radius": p.radius})),
        "minor": g.minor, "major": g.major, "step": g.step, "lines": g.segs.len() / PIECES, "mark": g.mark, "dim": g.dim,
        "shift": g.shift.map(|(_, t)| t), "tool": g.own,
    });
    let done = |actions: &mut crate::actions::Actions, report: serde_json::Value| {
        if actions.ui_report.is_object() {
            actions.ui_report["work_grid"] = report;
        }
    };
    let (Some(view), Ok((cam, gt))) = (u.view_rect, cam.single()) else {
        done(&mut actions, report);
        return Ok(());
    };
    if g.sizes.is_none() && g.shift.is_none() && g.notes.is_empty() {
        done(&mut actions, report);
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2()).shrink(4.0);
    let at = |p: V3| cam.world_to_viewport(gt, bevy(p)).ok().map(|s| egui::pos2(s.x / zoom, s.y / zoom));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("work_grid_sizes")));
    // the words by the pointer and the move's readout keep their place: the sizes go round them
    // the interface pass of this frame hands its marks over as it ends
    let mut taken: Vec<egui::Rect> = u.extra.rects.iter().filter(|m| m.0.ends_with(":hint") || m.0 == "handles:readout").map(|m| m.1.expand(2.0)).collect();
    let mut put = |text: String, a: egui::Pos2, b: egui::Pos2, from: egui::Pos2, quiet: bool, edge: Option<egui::Color32>| -> Option<egui::Rect> {
        let (size, col) = if quiet { (11.5, theme::TEXT_DIM) } else { (13.0, egui::Color32::WHITE) };
        let gal = painter.layout_no_wrap(text, egui::FontId::proportional(size), col);
        let sz = gal.size() + egui::vec2(10.0, 4.0);
        // beside the edge; if something is there already, a step further out
        let r = [0.0, sz.y + 4.0].into_iter().filter_map(|push| inside(beside(a, b, from, sz, push), view)).find(|r| !taken.iter().any(|t| t.intersects(*r)))?;
        taken.push(r);
        if quiet {
            painter.rect_filled(r, 3.0, egui::Color32::from_black_alpha(110));
        } else {
            theme::over_view_box(&painter, r, 4.0);
            if let Some(c) = edge {
                painter.rect_stroke(r, 4.0, egui::Stroke::new(1.0, c), egui::StrokeKind::Inside);
            }
        }
        painter.galley(r.min + egui::vec2(5.0, 2.0), gal, col);
        Some(r)
    };
    let eye = src(gt.translation());
    let mut size_report = serde_json::Value::Null;
    if let Some(s) = g.sizes {
        let from = at(s.mid);
        // the upright edge further out to the side on screen
        let pick = |side: bool| at(size_edges(&s, eye, side)[2].0).zip(from).map(|(p, f)| (p.x - f.x).abs()).unwrap_or(0.0);
        let side = pick(true) >= pick(false);
        let edges = size_edges(&s, eye, side);
        let mut texts = Vec::new();
        let mut all: Option<egui::Rect> = None;
        let big = from.is_some() && {
            let corners: Vec<egui::Pos2> = s.corners().into_iter().filter_map(at).collect();
            let r = egui::Rect::from_points(&corners);
            r.width().max(r.height()) > 48.0
        };
        if let Some(from) = from.filter(|_| !s.quiet || big) {
            for (k, (a, b)) in edges.iter().enumerate() {
                // a flat rectangle has no height to tell
                if s.size[k] < 0.5 {
                    continue;
                }
                let text = len_text(s.size[k]);
                texts.push(text.clone());
                if let (Some(pa), Some(pb)) = (at(*a), at(*b)) {
                    if let Some(r) = put(text, pa, pb, from, s.quiet, None) {
                        all = Some(all.map_or(r, |x| x.union(r)));
                    }
                }
            }
            if s.stuck {
                if let Some(p) = at(add3(s.mid, [0.0, 0.0, s.size[2] / 2.0])) {
                    let up = p - egui::vec2(0.0, 18.0);
                    if let Some(r) = put("прижат к соседнему блоку".into(), up, up, p, false, Some(theme::ACCENT)) {
                        all = Some(all.map_or(r, |x| x.union(r)));
                    }
                }
            }
        }
        if let (Some(r), false) = (all, s.quiet) {
            theme::mark(&ctx, if g.own { "work:size" } else { "block:size" }, r);
        }
        size_report = serde_json::json!({"mid": s.mid, "yaw": s.yaw, "size": s.size, "quiet": s.quiet, "texts": texts, "shown": all.is_some(), "rect": all.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y])});
    }
    report["sizes"] = size_report;
    if let Some((p0, t)) = g.shift {
        let mut a = p0;
        let end = at(add3(p0, t));
        let mut shown = Vec::new();
        for k in 0..3 {
            if t[k].abs() < 0.01 {
                continue;
            }
            let mut b = a;
            b[k] += t[k];
            if let (Some(pa), Some(pb), Some(e)) = (at(a), at(b), end) {
                // on the side away from where the thing now is
                if put(shift_text(k, t[k]), pa, pb, e, false, Some(theme::AXIS[k])).is_some() {
                    shown.push(shift_text(k, t[k]));
                }
            }
            a = b;
        }
        report["shift_texts"] = serde_json::json!(shown);
    }
    let mut notes = Vec::new();
    for (k, n) in g.notes.iter().enumerate() {
        let (Some(pa), Some(pb)) = (at(n.a), at(n.b)) else { continue };
        let from = at(mid(n.a, n.b)).unwrap_or(pa);
        // off the line's middle, on the side away from the pointer and the hint beside it
        let away = u.cursor.map(|c| egui::pos2(c.x / zoom, c.y / zoom)).filter(|c| c.distance(from) > 1.0).unwrap_or(from);
        let shown = put(n.text.clone(), pa, pb, away, false, None);
        if let Some(r) = shown {
            theme::mark(&ctx, format!("work:note:{k}"), r);
        }
        notes.push(serde_json::json!({"text": n.text, "shown": shown.is_some()}));
    }
    report["notes"] = serde_json::json!(notes);
    done(&mut actions, report);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
    }

    #[test]
    fn an_upright_plane_stands_behind_the_box_facing_the_eye() {
        let (m, size) = ([0.0, 0.0, 64.0], [64.0, 64.0, 128.0]);
        // looking mostly along +Y from -Y: square to Y, on the far (+Y) side
        let f = Frame3::upright(0.0, [0.2, 0.9, -0.3], [0.0, -500.0, 200.0], m, size, [5.0, -32.0, 0.0]);
        assert!(close(f.n, [0.0, 1.0, 0.0]) || close(f.n, [0.0, -1.0, 0.0]));
        assert!((f.o[1] - 32.0).abs() < 1e-9 && (f.o[0] - 5.0).abs() < 1e-9);
        // from the other side, the other face
        let f = Frame3::upright(0.0, [0.2, -0.9, -0.3], [0.0, 500.0, 200.0], m, size, [5.0, -32.0, 0.0]);
        assert!((f.o[1] + 32.0).abs() < 1e-9);
        // looking along X: square to X
        let f = Frame3::upright(0.0, [0.9, 0.1, -0.3], [-500.0, 0.0, 200.0], m, size, [0.0; 3]);
        assert!((f.n[0].abs() - 1.0).abs() < 1e-9 && (f.o[0] - 32.0).abs() < 1e-9);
        // a block turned 45°: the plane is square to one of its own sides
        let f = Frame3::upright(45.0, [0.7, 0.7, -0.2], [-500.0, -500.0, 200.0], m, size, [0.0; 3]);
        assert!((f.n[0].abs() - 0.5f64.sqrt()).abs() < 1e-9 && (f.n[1].abs() - 0.5f64.sqrt()).abs() < 1e-9);
    }

    #[test]
    fn the_grid_runs_through_where_the_move_counts_from() {
        // a block off the grid at x = 5 moves by whole steps of 16: lines at 5 + 16 k, and 21 snaps onto one
        let f = Frame3::level(0.0, 0.0, [5.0, 3.0, 0.0]);
        let p = Plane { f, centre: [0.0, 0.0], radius: 100.0 };
        let segs = lines(&p, 16.0, 128.0);
        assert!(segs.iter().all(|s| ((s.a[0] - 5.0) / 16.0).fract().abs() < 1e-9 || ((s.a[1] - 3.0) / 16.0).fract().abs() < 1e-9));
        assert!(close(f.snap([22.0, 4.0, 7.0], 16.0), [21.0, 3.0, 0.0]));
        // a turned level grid keeps to the block's own sides
        let f = Frame3::level(10.0, 90.0, [0.0; 3]);
        assert!(close(f.at(16.0, 0.0), [0.0, 16.0, 10.0]));
        assert!(close(f.local(f.at(3.0, 4.0)), [3.0, 4.0, 0.0]));
    }

    #[test]
    fn fine_steps_give_way_with_distance() {
        assert_eq!(levels(16.0, 1.0, 200.0), (16.0, 128.0));
        let (minor, major) = levels(16.0, 0.1, 200.0);
        assert_eq!(minor, 128.0);
        assert!(major > minor && (major / 16.0).fract() == 0.0);
        let (minor, _) = levels(1.0, 50.0, 1000.0);
        assert!(1000.0 / minor <= MAX_CELLS);
        for ppu in [0.01, 0.05, 0.3, 2.0] {
            let (minor, major) = levels(8.0, ppu, 600.0);
            assert_eq!((minor / 8.0).fract(), 0.0);
            assert_eq!((major / minor).fract(), 0.0);
        }
    }

    #[test]
    fn a_window_of_no_size_gives_finite_numbers() {
        for h in [0.0, 0.5, 900.0] {
            let p = per_unit(h, 1.08, 500.0);
            assert!(p.is_finite() && p > 0.0 && (1.0 / p).is_finite());
        }
        assert!(per_unit(900.0, 1.08, 0.0).is_finite());
        let (minor, major) = levels(16.0, per_unit(0.0, 1.08, 500.0), 200.0);
        assert!(minor.is_finite() && major.is_finite());
    }

    #[test]
    fn the_patch_covers_the_work_and_fades_out() {
        let r = patch_radius(100.0, 400.0, 16.0, false);
        assert!(r >= 100.0 + 16.0);
        assert!(patch_radius(10.0, 4000.0, 16.0, false) >= 1200.0);
        assert!(patch_radius(10.0, 4000.0, 16.0, true) < 200.0);
        let p = Plane { f: Frame3::level(32.0, 0.0, [0.0; 3]), centre: [100.0, 100.0], radius: 160.0 };
        let segs = lines(&p, 16.0, 128.0);
        assert!(!segs.is_empty());
        for s in &segs {
            for (q, f) in [(s.a, s.fa), (s.b, s.fb)] {
                assert_eq!(q[2], 32.0);
                let d = ((q[0] - 100.0).powi(2) + (q[1] - 100.0).powi(2)).sqrt();
                assert!(d <= 160.0 + 1e-6);
                assert!((0.0..=1.0).contains(&f));
            }
        }
        assert!(segs.iter().any(|s| s.fa > 0.9));
        assert!(segs.iter().any(|s| s.fa < 0.05));
        assert!(segs.iter().filter(|s| s.major).all(|s| (s.a[0] / 128.0).fract() == 0.0 || (s.a[1] / 128.0).fract() == 0.0));
        assert!(segs.len() / PIECES <= 2 * (2 * 10 + 1));
    }

    #[test]
    fn sizes_read_as_the_editor_says_them() {
        assert_eq!(len_text(128.0), "128 ед. ≈ 2,4 м");
        assert_eq!(len_text(16.0), "16 ед. ≈ 0,3 м");
        assert_eq!(len_text(1024.0), "1024 ед. ≈ 19,5 м");
        assert_eq!(len_text(12.5), "12,5 ед. ≈ 0,24 м");
        assert_eq!(shift_text(0, 64.0), "X +64");
        assert_eq!(shift_text(2, -16.0), "Z −16");
        assert_eq!(shift_text(1, 0.5), "Y +0,5");
    }

    #[test]
    fn sizes_sit_on_the_near_edges() {
        let s = Sizes::of_box([0.0, 0.0, 0.0], [256.0, 128.0, 64.0], false);
        let eye = [600.0, -400.0, 300.0];
        let e = size_edges(&s, eye, true);
        assert!(close(e[0].0, [0.0, 0.0, 0.0]) && close(e[0].1, [256.0, 0.0, 0.0]));
        assert!(close(e[1].0, [256.0, 0.0, 0.0]) && close(e[1].1, [256.0, 128.0, 0.0]));
        assert!(close(e[2].0, [0.0, 0.0, 0.0]) && close(e[2].1, [0.0, 0.0, 64.0]));
        let e = size_edges(&s, eye, false);
        assert!(close(e[2].0, [256.0, 128.0, 0.0]));
    }

    #[test]
    fn a_turned_block_is_measured_along_its_own_sides() {
        // 128 × 32 turned 45°: its world box is about 113 square, its edges are still 128 and 32 long
        let s = Sizes { mid: [0.0, 0.0, 64.0], yaw: 45.0, size: [128.0, 32.0, 128.0], quiet: true, stuck: false };
        let e = size_edges(&s, [500.0, -300.0, 400.0], true);
        let len = |(a, b): (V3, V3)| dot(sub3(b, a), sub3(b, a)).sqrt();
        assert!((len(e[0]) - 128.0).abs() < 1e-6 && (len(e[1]) - 32.0).abs() < 1e-6 && (len(e[2]) - 128.0).abs() < 1e-6);
        assert!((e[0].0[2]).abs() < 1e-9);
        let w = s.corners().iter().map(|c| c[0]).fold(f64::MIN, f64::max) * 2.0;
        assert!((w - 113.137).abs() < 0.01);
    }

    #[test]
    fn a_dome_is_measured_as_it_will_be_made() {
        let ui = super::super::RoundUi::default();
        let r = ui.recipe("dome", [0.0, 0.0, 0.0], [512.0, 512.0, 128.0], 128.0).expect("a dome");
        let s = round_sizes(&r);
        assert!(close(s.size, [512.0, 512.0, 256.0]), "{:?}", s.size);
        assert!(close(s.mid, [256.0, 256.0, 128.0]));
        // a plain box is no round recipe
        assert!(ui.recipe("box", [0.0; 3], [64.0; 3], 64.0).is_none());
    }

    #[test]
    fn another_map_never_shares_a_box() {
        let ids: BTreeSet<u64> = [2].into();
        assert_ne!(shape_key(1, 5, &ids), shape_key(2, 5, &ids));
        assert_ne!(shape_key(1, 5, &ids), shape_key(1, 6, &ids));
        assert_eq!(shape_key(1, 5, &ids), shape_key(1, 5, &[2].into()));
    }

    #[test]
    fn a_tool_guide_becomes_the_work_shown() {
        // snapped: the point lands on the grid through where the tool counts from
        let g = Guide::level_at([37.0, 50.0, 12.0], [5.0, 0.0, 0.0], 16.0, false);
        assert!(close(g.mark.unwrap(), [37.0, 50.0, 12.0]));
        assert!(close(g.f.snap([40.0, 41.0, 0.0], 16.0), [37.0, 48.0, 12.0]));
        let mut g = Guide::level_at([0.0, 0.0, 0.0], [0.0; 3], 32.0, false);
        g.sizes = Some(Sizes::of_box([0.0, 0.0, 0.0], [512.0, 256.0, 0.0], false));
        let w = g.work();
        assert!(w.own && !w.free && w.mark.is_some());
        // the patch covers the rectangle measured, not only the point
        assert!(w.hi[0] >= 512.0 && w.hi[1] >= 256.0);
        // free: pale, nothing marked, whatever the tool said
        let mut g = Guide::level_at([3.0, 4.0, 0.0], [0.0; 3], 1.0, true);
        g.mark = Some([3.0, 4.0, 0.0]);
        let w = g.work();
        assert!(w.free && w.mark.is_none() && w.step >= 1.0);
    }

    #[test]
    fn new_water_is_measured_as_it_will_be_made() {
        let r = crate::water::rect_on([130.0, 10.0, 0.0], [-7.0, 250.0, 0.0], 64.0);
        assert_eq!(r, [0.0, 0.0, 128.0, 256.0]);
        assert_eq!(crate::water::rect_on([1.4, 2.6, 0.0], [10.0, 3.0, 0.0], 1.0), [1.0, 3.0, 10.0, 3.0]);
    }

    #[test]
    fn labels_are_kept_inside_the_view() {
        let view = egui::Rect::from_min_max(egui::pos2(100.0, 50.0), egui::pos2(700.0, 500.0));
        let r = inside(egui::Rect::from_min_size(egui::pos2(660.0, 30.0), egui::vec2(100.0, 20.0)), view).unwrap();
        assert!(view.contains_rect(r));
        assert_eq!(r.size(), egui::vec2(100.0, 20.0));
        let r = inside(egui::Rect::from_min_size(egui::pos2(60.0, 490.0), egui::vec2(100.0, 20.0)), view).unwrap();
        assert!(view.contains_rect(r));
        assert!(inside(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 20.0)), view).is_none());
    }
}
