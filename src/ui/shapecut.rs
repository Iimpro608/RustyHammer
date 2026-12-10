//! «Вырезать форму»: an outline put on a face of a block — a ready shape dragged from its middle, or points
//! clicked one by one — then a hole through the block along that face, or the block cut down to the
//! outline (`brushes` op `shape_cut`).

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, theme};
use crate::actions::{Action, Actions, ToolReq};
use crate::brushes::{BrushReq, Brushes};
use crate::build::geom::V2;
use crate::editor::{Editor, ViewState};
use crate::icons::Icon;
use crate::scene::{to_bevy, to_source};
use crate::shapecut::{self as sc, Kind, Outcome, Plane};

/// Smoothness of a circle or an arch: sides of the full circle.
pub const SMOOTH: [u32; 5] = [8, 12, 16, 24, 32];
pub const POLY: [u32; 6] = [3, 4, 5, 6, 8, 12];
/// A click this close to the first point (screen pixels) closes the outline.
const CLOSE_PX: f32 = 12.0;

pub struct ShapeUi {
    pub kind: Kind,
    pub smooth: u32,
    pub sides: u32,
    pub face: Option<Face>,
    /// The ready shape's middle while it is dragged.
    pub centre: Option<V2>,
    pub pointer: Option<V2>,
    pub points: Vec<V2>,
    /// The outline put down, waiting for what to do with it.
    pub outline: Option<Vec<V2>>,
    pub preview: Vec<String>,
    pub preview_for: Option<Outcome>,
    pub why: Option<String>,
    pub last: Option<String>,
    last_click: Option<(std::time::Instant, V2)>,
    pub enter: bool,
    pub pop: bool,
    /// «Отверстие»: a plain hole (circle, square, arch) of a size, right through or `depth` deep (0: through).
    pub hole: bool,
    pub depth: f64,
    pub size: f64,
    /// Sides of a round hole, 0: picked from its size.
    pub hole_sides: u32,
    /// Where the hole put down has its middle, for a size typed after.
    pub hole_at: Option<V2>,
    /// The part of the sketch under the pointer, and the part being dragged.
    pub hot: Option<Hot>,
    grab: Option<Grab>,
    /// The block's text when the sketch was put on it: an edit made with another tool is caught on return.
    face_text: Option<String>,
    /// Screen point (window pixels) beside the sketch where its «Вырезать» / «Отмена» bar goes.
    pub bar_at: Option<Vec2>,
    /// The other way («Отверстие» or «Своя форма») with its own sketch and settings, waiting to be taken back.
    other: Option<Box<ShapeUi>>,
    /// A cut asked for before its preview was worked out: made as soon as it is.
    want: Option<Outcome>,
    /// «Готово» pressed while that cut waited: the tool is left once it is made.
    leave: bool,
    /// What a drawn circle, rectangle or arch is, while it is still one: its handles size it as a whole.
    pub made: Option<Made>,
}

/// A sketch that is still the shape it was drawn as.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Made {
    Round { c: V2, r: f64 },
    Box { lo: V2, hi: V2 },
}

impl Made {
    fn of(kind: Kind, c: V2, p: V2) -> Option<Made> {
        let d = [(p[0] - c[0]).abs(), (p[1] - c[1]).abs()];
        match kind {
            Kind::Circle => Some(Made::Round { c, r: d[0].hypot(d[1]).round() }),
            Kind::Rect | Kind::Arch => Some(Made::Box { lo: [c[0] - d[0], c[1] - d[1]], hi: [c[0] + d[0], c[1] + d[1]] }),
            _ => None,
        }
    }

    fn outline(self, kind: Kind, sides: u32) -> Option<Vec<V2>> {
        match (self, kind) {
            (Made::Round { c, r }, _) => crate::cutout::outline(crate::cutout::Shape::Circle, [c[0] - r, c[1] - r], [c[0] + r, c[1] + r], sides.max(8)),
            (Made::Box { lo, hi }, _) if hi[0] - lo[0] < sc::MIN_SIZE || hi[1] - lo[1] < sc::MIN_SIZE => None,
            (Made::Box { lo, hi }, Kind::Arch) => crate::cutout::outline(crate::cutout::Shape::Arch, lo, hi, sides.max(8)),
            (Made::Box { lo, hi }, _) => Some(vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]),
        }
    }

    fn moved(self, d: V2) -> Made {
        match self {
            Made::Round { c, r } => Made::Round { c: [c[0] + d[0], c[1] + d[1]], r },
            Made::Box { lo, hi } => Made::Box { lo: [lo[0] + d[0], lo[1] + d[1]], hi: [hi[0] + d[0], hi[1] + d[1]] },
        }
    }

    /// The corners and sides the handles are on: the box, or the circle's own outline.
    fn handles(self, outline: &[V2]) -> Vec<V2> {
        match self {
            Made::Round { .. } => outline.to_vec(),
            Made::Box { lo, hi } => vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]],
        }
    }
}

/// A part of a sketch put down.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hot {
    Point(usize),
    Edge(usize),
    Inside,
}

impl Hot {
    pub fn code(self) -> String {
        match self {
            Hot::Point(i) => format!("point:{i}"),
            Hot::Edge(i) => format!("edge:{i}"),
            Hot::Inside => "inside".into(),
        }
    }
}

#[derive(Clone)]
struct Grab {
    hot: Hot,
    from: V2,
    orig: Vec<V2>,
    centre: Option<V2>,
    /// The hole's size when it was taken.
    size: f64,
    made: Option<Made>,
}

/// Pointer reach of a sketch's point and line, interface points.
const POINT_PX: f32 = 10.0;
const EDGE_PX: f32 = 7.0;

impl Default for ShapeUi {
    fn default() -> Self {
        ShapeUi {
            kind: Kind::Circle,
            smooth: 16,
            sides: 6,
            face: None,
            centre: None,
            pointer: None,
            points: Vec::new(),
            outline: None,
            preview: Vec::new(),
            preview_for: None,
            why: None,
            last: None,
            last_click: None,
            enter: false,
            pop: false,
            hole: false,
            depth: 0.0,
            size: 64.0,
            hole_sides: 0,
            hole_at: None,
            hot: None,
            grab: None,
            face_text: None,
            bar_at: None,
            other: None,
            want: None,
            leave: false,
            made: None,
        }
    }
}

/// Size of a hole dragged from its middle `c` to `p`: a circle across, a square or an arch as wide as twice
/// the larger reach.
fn hole_size(kind: Kind, c: V2, p: V2) -> f64 {
    let (dx, dy) = ((p[0] - c[0]).abs(), (p[1] - c[1]).abs());
    match kind {
        Kind::Circle => 2.0 * dx.hypot(dy),
        _ => 2.0 * dx.max(dy),
    }
}

/// The outline being dragged now.
fn live(s: &ShapeUi) -> Option<Vec<V2>> {
    let (c, p) = (s.centre?, s.pointer?);
    if s.hole {
        sc::hole_outline(s.kind, c, hole_size(s.kind, c, p), s.hole_sides)
    } else {
        sc::ready(s.kind, c, p, sides_for(s))
    }
}

#[derive(Clone)]
pub struct Face {
    pub brush: u64,
    pub plane: Plane,
    pub poly: Vec<V2>,
    /// The far side of the block along the face's normal.
    pub back: f64,
}

impl ShapeUi {
    /// Something is being drawn: Esc drops it before leaving the tool.
    pub fn busy(&self) -> bool {
        self.centre.is_some() || !self.points.is_empty() || self.outline.is_some()
    }

    pub fn reset(&mut self) {
        self.face = None;
        self.hole_at = None;
        self.centre = None;
        self.points.clear();
        self.outline = None;
        self.preview.clear();
        self.preview_for = None;
        self.why = None;
        self.last_click = None;
        self.hot = None;
        self.grab = None;
        self.face_text = None;
        self.bar_at = None;
        self.want = None;
        self.leave = false;
        self.made = None;
    }

    /// The sketch is put down and waits for «Вырезать» or «Отмена».
    pub fn placed(&self) -> bool {
        self.outline.is_some() && self.centre.is_none() && self.points.is_empty()
    }

    /// Both sketches dropped: the map they were drawn on is gone.
    pub fn forget(&mut self) {
        self.reset();
        self.other = None;
    }

    /// Another map tab taken: whatever was drawn on this one goes, never to be cut into that map; the kind
    /// and sizes stay.
    pub fn drop_held(&mut self) {
        self.forget();
        self.pointer = None;
        self.enter = false;
        self.pop = false;
    }

    /// Takes a variant from a tile, the card or a command. «Отверстие» and «Своя форма» each keep their own
    /// sketch: switching puts this one aside and brings back the other's as it was left.
    pub fn take(&mut self, hole: bool) {
        if self.hole != hole {
            let mut next = self.other.take().map(|b| *b).unwrap_or_default();
            next.hole = hole;
            let mut prev = std::mem::replace(self, next);
            prev.grab = None;
            prev.hot = None;
            prev.bar_at = None;
            prev.pointer = None;
            prev.enter = false;
            prev.pop = false;
            prev.want = None;
            prev.leave = false;
            self.other = Some(Box::new(prev));
        }
        if hole && !matches!(self.kind, Kind::Circle | Kind::Rect | Kind::Arch) {
            self.kind = Kind::Circle;
        }
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn src(v: Vec3) -> [f64; 3] {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}

/// Where the ray enters a convex brush, if it does.
pub(super) fn ray_into(text: &str, o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let (mut t0, mut t1) = (0.0_f64, f64::MAX);
    for f in &faces {
        let (dn, on) = (dot(f.normal, d), dot(f.normal, f.verts[0]) - dot(f.normal, o));
        if dn.abs() < 1e-12 {
            if on < 0.0 {
                return None;
            }
            continue;
        }
        let t = on / dn;
        if dn < 0.0 { t0 = t0.max(t) } else { t1 = t1.min(t) }
    }
    (t0 > 0.0 && t0 <= t1).then_some(t0)
}

/// The face of a block under the ray: of a selected block when blocks are selected (the tool was opened
/// from that block's card), else of any.
pub(super) fn face_hit(world: &World, o: [f64; 3], d: [f64; 3]) -> Option<Result<(Face, [f64; 3]), &'static str>> {
    let (b, ed) = (world.get_resource::<Brushes>()?, world.get_resource::<Editor>()?);
    let picked: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    // the selected blocks first (one hidden behind another can be cut); past them any block under the pointer
    let mine = picked.iter().filter_map(|i| Some((*i, ray_into(ed.doc.solid(*i)?, o, d)?))).min_by(|a, b| a.1.total_cmp(&b.1));
    let hit = mine.or_else(|| b.ray(o, d, &HashSet::new(), false));
    let (id, t) = hit?;
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let text = ed.doc.solid(id)?;
    if crate::brushedit::has_disp(text) {
        return Some(Err("Это рельеф, а не блок: форму вырезают в блоках"));
    }
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let face = faces.iter().filter(|f| dot(f.normal, d) < 0.0).min_by(|a, b| (dot(a.normal, p) - dot(a.normal, a.verts[0])).abs().total_cmp(&(dot(b.normal, p) - dot(b.normal, b.verts[0])).abs()))?;
    let (plane, poly) = sc::face_of(text, face.normal)?;
    let back = faces.iter().flat_map(|f| f.verts.iter()).map(|v| dot(plane.n, *v)).fold(f64::MAX, f64::min);
    Some(Ok((Face { brush: id, plane, poly, back }, p)))
}

pub(super) fn snap(q: V2, step: f64) -> V2 {
    let s = |x: f64| ((x / step).round() * step).round();
    [s(q[0]), s(q[1])]
}

/// Where the ray meets the plane of the face being drawn on.
pub(super) fn on_plane(f: &Face, o: [f64; 3], d: [f64; 3]) -> Option<V2> {
    let dn = dot(f.plane.n, d);
    if dn.abs() < 1e-6 {
        return None;
    }
    let t = (f.plane.w - dot(f.plane.n, o)) / dn;
    (t > 0.0).then(|| f.plane.uv([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]))
}

fn sides_for(u: &ShapeUi) -> u32 {
    if u.kind == Kind::Polygon { u.sides } else { u.smooth }
}

/// The outline put down: checked and its result worked out for the preview.
fn finish(world: &mut World, outline: Vec<V2>) {
    let (face, outcome) = {
        let u = world.resource::<UiState>();
        (u.shape.face.clone(), u.shape.preview_for.unwrap_or(Outcome::Hole))
    };
    let Some(face) = face else { return };
    let text = world.resource::<Editor>().doc.solid(face.brush).map(str::to_string);
    let checked = sc::drawn(&outline);
    let mut u = world.resource_mut::<UiState>();
    u.shape.preview_for = Some(outcome);
    // a sketch that cannot be cut stays as drawn: its points can be dragged until it can
    match checked {
        Ok(p) => {
            u.shape.outline = Some(p);
            u.shape.why = None;
        }
        Err(e) => {
            u.shape.why = Some(e);
            u.shape.outline = Some(outline);
        }
    }
    u.shape.face_text = text;
    u.shape.centre = None;
    u.shape.points.clear();
    drop(u);
    refresh_preview(world, &face);
}

/// The pieces the chosen outcome would give, or the reason it cannot be done.
fn refresh_preview(world: &mut World, face: &Face) {
    let (outline, outcome, depth) = {
        let u = world.resource::<UiState>();
        (u.shape.outline.clone(), u.shape.preview_for.unwrap_or(Outcome::Hole), if u.shape.hole { u.shape.depth } else { 0.0 })
    };
    let Some(outline) = outline else { return };
    // the outline as the cut itself takes it: a point dragged across turns it the other way round
    let outline = match sc::drawn(&outline) {
        Ok(p) => p,
        Err(e) => {
            let mut u = world.resource_mut::<UiState>();
            u.shape.preview.clear();
            u.shape.why = Some(e);
            return;
        }
    };
    let res = {
        let ed = world.resource::<Editor>();
        let Some(text) = ed.doc.solid(face.brush) else { return };
        let mut n = 1_000_000_000u64;
        let mut fresh = || {
            n += 1;
            n
        };
        if let Some(w) = crate::shape::by_points(ed, [face.brush]) {
            Err(w.to_string())
        } else if depth > 0.0 && outcome == Outcome::Hole { sc::cut_to_depth(text, face.plane.n, &outline, depth, &mut fresh) } else { sc::cut(text, face.plane.n, &outline, outcome, &mut fresh) }
    };
    let mut u = world.resource_mut::<UiState>();
    match res {
        Ok(c) => {
            u.shape.preview = c.pieces;
            u.shape.why = None;
        }
        Err(e) => {
            u.shape.preview.clear();
            u.shape.why = Some(e);
        }
    }
}

/// The outline cut with `outcome`.
pub fn apply(u: &mut ShapeUi, actions: &mut Actions, outcome: Outcome) {
    // a click lands in the same frame the pointer reaches the button: the preview shown is still of the other
    // outcome or not worked out yet. The request waits for it and is cut by `refresh`, so no click is lost.
    if u.preview_for.unwrap_or(Outcome::Hole) != outcome {
        u.preview_for = Some(outcome);
        u.preview.clear();
        u.why = None;
        u.want = Some(outcome);
        return;
    }
    match cut_now(u, outcome) {
        Some(a) => actions.push(a),
        None if u.why.is_none() && u.grab.is_none() && u.preview.is_empty() && u.outline.is_some() => u.want = Some(outcome),
        None => {}
    }
}

/// The cut of the sketch put down, which is then dropped; nothing while it cannot be cut.
fn cut_now(u: &mut ShapeUi, outcome: Outcome) -> Option<Action> {
    let (Some(face), Some(outline)) = (u.face.clone(), u.outline.clone()) else { return None };
    // only what the preview has shown to cut: a preview not yet worked out for this outcome is no promise
    if u.why.is_some() || u.grab.is_some() || u.preview.is_empty() || u.preview_for.unwrap_or(Outcome::Hole) != outcome {
        return None;
    }
    let from: Vec<[f64; 3]> = outline.iter().map(|q| face.plane.at(*q, face.plane.w)).collect();
    let dist = u.hole.then_some(u.depth);
    u.reset();
    Some(Action::Brush(BrushReq { op: "shape_cut".into(), brush: Some(face.brush), normal: Some(face.plane.n), from: Some(from), shape: Some(outcome.code().into()), dist, ..Default::default() }))
}

/// The sketch's part under the pointer at `screen` (window pixels), `here` on its plane.
fn hot_at(world: &mut World, face: &Face, outline: &[V2], screen: Vec2, here: Option<V2>) -> Option<Hot> {
    let pts: Vec<[f64; 3]> = outline.iter().map(|q| face.plane.at(*q, face.plane.w)).collect();
    if let Some(h) = hot_on(world, &pts, screen) {
        return Some(h);
    }
    let q = here?;
    crate::points::inside(outline, q[0], q[1]).then_some(Hot::Inside)
}

/// The corner or the side of the closed outline `pts` (Source points) under the pointer at `screen`.
pub(super) fn hot_on(world: &mut World, pts: &[[f64; 3]], screen: Vec2) -> Option<Hot> {
    let zoom = world.resource::<UiState>().zoom.max(0.1);
    let px: Vec<Option<Vec2>> = pts.iter().map(|p| screen_of(world, *p)).collect();
    let near = px.iter().enumerate().filter_map(|(i, p)| p.map(|p| (i, p.distance(screen) / zoom))).filter(|(_, d)| *d <= POINT_PX).min_by(|a, b| a.1.total_cmp(&b.1));
    let n = px.len();
    let edge = (0..n)
        .filter_map(|i| {
            let (a, b) = (px[i]?, px[(i + 1) % n]?);
            let ab = b - a;
            let t = ((screen - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            Some((i, (a + ab * t).distance(screen) / zoom))
        })
        .filter(|(_, d)| *d <= EDGE_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1));
    // a side seen short (far off or at a slant) has its corners close by its middle: the corner is taken only
    // right on it, or when the pointer is not plainly on the side
    match (near, edge) {
        (Some((i, dp)), Some((_, de))) if dp <= POINT_PX / 2.0 || dp <= de + 3.0 => Some(Hot::Point(i)),
        (_, Some((i, _))) => Some(Hot::Edge(i)),
        (Some((i, _)), None) => Some(Hot::Point(i)),
        (None, None) => None,
    }
}

/// One frame of a sketch put down: what is under the pointer, a part taken and dragged, let go.
fn edit_placed(world: &mut World, screen: Vec2, here: Option<V2>, buttons: &ButtonInput<MouseButton>, over_ui: bool, step: f64) {
    let (face, outline, hole, made) = {
        let u = world.resource::<UiState>();
        let (Some(f), Some(o)) = (u.shape.face.clone(), u.shape.outline.clone()) else { return };
        (f, o, u.shape.hole, u.shape.made)
    };
    let grab = world.resource::<UiState>().shape.grab.clone();
    let Some(g) = grab else {
        let hot = if over_ui {
            None
        } else if let Some(m) = made {
            let pts: Vec<[f64; 3]> = m.handles(&outline).iter().map(|q| face.plane.at(*q, face.plane.w)).collect();
            hot_on(world, &pts, screen).or_else(|| here.filter(|q| crate::points::inside(&outline, q[0], q[1])).map(|_| Hot::Inside))
        } else {
            hot_at(world, &face, &outline, screen, here)
        };
        let centre = world.resource::<UiState>().shape.hole_at;
        let mut u = world.resource_mut::<UiState>();
        u.shape.hot = hot;
        if buttons.just_pressed(MouseButton::Left) && !over_ui {
            match (hot, here) {
                (Some(h), Some(q)) => {
                    let mut orig = outline.clone();
                    let hot = match h {
                        // a press on a line of a shape drawn by points puts a new point there
                        Hot::Edge(i) if !hole && made.is_none() => {
                            orig.insert(i + 1, q);
                            u.shape.outline = Some(orig.clone());
                            Hot::Point(i + 1)
                        }
                        h => h,
                    };
                    let size = u.shape.size;
                    u.shape.grab = Some(Grab { hot, from: q, orig, centre, size, made });
                    u.shape.hot = Some(hot);
                    u.shape.last = None;
                }
                _ => u.shape.last = Some(crate::cmds::fill(PLACED_ELSEWHERE)),
            }
        }
        return;
    };
    // let go (also while another tool was in hand): the shape stays where the last drag frame left it
    let held = buttons.pressed(MouseButton::Left);
    let mut moved = false;
    if let (Some(q), true) = (here, held) {
        let d = [q[0] - g.from[0], q[1] - g.from[1]];
        let mut u = world.resource_mut::<UiState>();
        let was = u.shape.outline.clone();
        let (kind, sides) = (u.shape.kind, sides_for(&u.shape));
        match (g.hot, hole, g.centre, g.made) {
            (Hot::Inside, _, c, m) => {
                u.shape.outline = Some(g.orig.iter().map(|p| [p[0] + d[0], p[1] + d[1]]).collect());
                if let Some(c) = c {
                    u.shape.hole_at = Some([c[0] + d[0], c[1] + d[1]]);
                }
                u.shape.made = m.map(|m| m.moved(d));
            }
            // the edge of a ready hole scales it about its middle by how much farther the pointer went: a press
            // and release in place leaves it as it was, wherever on the edge it was taken
            (_, true, Some(c), _) => {
                let (r0, r1) = ((g.from[0] - c[0]).hypot(g.from[1] - c[1]), (q[0] - c[0]).hypot(q[1] - c[1]));
                let unit = 2.0 * step;
                let size = if r0 < 1.0 { g.size } else { (g.size * r1 / r0 / unit).round() * unit };
                // only a size the outline can be drawn at: below it the hole stays as it was
                let drawable = sc::hole_outline(u.shape.kind, c, size, u.shape.hole_sides).is_some();
                if drawable && size >= sc::MIN_SIZE && size != u.shape.size {
                    u.shape.size = size;
                    hole_again(&mut u.shape);
                }
            }
            // a circle's rim grows by how much farther from the middle the pointer went, on the grid: a corner
            // of the many-sided outline stands farther out than the radius, and held still it changes nothing
            (_, false, _, Some(Made::Round { c, r: r0 })) => {
                let out = (q[0] - c[0]).hypot(q[1] - c[1]) - (g.from[0] - c[0]).hypot(g.from[1] - c[1]);
                let r = if out.abs() < 1e-9 { r0 } else { ((r0 + out) / step).round() * step };
                let m = Made::Round { c, r };
                if let Some(o) = (2.0 * r >= sc::MIN_SIZE).then(|| m.outline(kind, sides)).flatten() {
                    u.shape.outline = Some(sc::drawn(&o).unwrap_or(o));
                    u.shape.made = Some(m);
                }
            }
            // a side of a rectangle or an arch moves that side, a corner both of its sides
            (h, false, _, Some(Made::Box { lo, hi })) => {
                let (mut a, mut b) = (lo, hi);
                match h {
                    Hot::Point(0) => a = q,
                    Hot::Point(1) => (b[0], a[1]) = (q[0], q[1]),
                    Hot::Point(2) => b = q,
                    Hot::Point(_) => (a[0], b[1]) = (q[0], q[1]),
                    Hot::Edge(0) => a[1] = q[1],
                    Hot::Edge(1) => b[0] = q[0],
                    Hot::Edge(2) => b[1] = q[1],
                    _ => a[0] = q[0],
                }
                let m = Made::Box { lo: [a[0].min(b[0]), a[1].min(b[1])], hi: [a[0].max(b[0]), a[1].max(b[1])] };
                if let Some(o) = m.outline(kind, sides) {
                    u.shape.outline = Some(sc::drawn(&o).unwrap_or(o));
                    u.shape.made = Some(m);
                }
            }
            (Hot::Point(i), false, _, None) => {
                let mut o = g.orig.clone();
                if i < o.len() {
                    o[i] = q;
                }
                u.shape.outline = Some(o);
            }
            _ => {}
        }
        moved = u.shape.outline != was;
    }
    // the pieces and the reason worked out as it goes, not only once it is let go
    if moved || !held {
        if !held {
            world.resource_mut::<UiState>().shape.grab = None;
        }
        refresh_preview(world, &face);
    }
}

const PLACED_ELSEWHERE: &str = "Набросок ждёт: «Вырезать», Enter или «Готово» — вырезать; {mouse:right}, Esc или «Заново» — убрать. Двигать — {mouse:drag} внутри него";

/// Where the sketch's bar goes on screen: right of its highest point.
fn place_bar(world: &mut World) {
    let u = world.resource::<UiState>();
    let (face, outline) = match (u.shape.face.clone(), u.shape.outline.clone()) {
        (Some(f), Some(o)) if u.shape.placed() => (f, o),
        _ => {
            world.resource_mut::<UiState>().shape.bar_at = None;
            return;
        }
    };
    let px: Vec<Vec2> = outline.iter().filter_map(|q| screen_of(world, face.plane.at(*q, face.plane.w))).collect();
    let at = (!px.is_empty()).then(|| Vec2::new(px.iter().map(|p| p.x).fold(f32::MIN, f32::max), px.iter().map(|p| p.y).fold(f32::MAX, f32::min)));
    world.resource_mut::<UiState>().shape.bar_at = at;
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if super::flyhold::cancels(world) && world.resource::<UiState>().shape.busy() {
        world.resource_mut::<UiState>().shape.reset();
        return;
    }
    // Delete takes the point under the pointer now, not the one it was over a frame ago
    let fresh = {
        let s = &world.resource::<UiState>().shape;
        (s.pop && s.placed() && !s.hole && s.grab.is_none()).then(|| s.face.clone().zip(s.outline.clone())).flatten()
    };
    if let (Some((f, o)), Some((screen, r))) = (fresh, ray.as_ref()) {
        let here = on_plane(&f, src(r.origin), src(*r.direction));
        let hot = hot_at(world, &f, &o, *screen, here);
        world.resource_mut::<UiState>().shape.hot = hot;
    }
    // the right button turns the camera: a sketch stays through it, only Esc or «Отмена» drop it
    if std::mem::take(&mut world.resource_mut::<UiState>().shape.pop) {
        let mut u = world.resource_mut::<UiState>();
        if !u.shape.points.is_empty() {
            u.shape.points.pop();
            if u.shape.points.is_empty() {
                u.shape.face = None;
            }
        } else if let (true, false, Some(Hot::Point(i))) = (u.shape.placed(), u.shape.hole, u.shape.hot) {
            let n = u.shape.outline.as_ref().map_or(0, |o| o.len());
            if n > 3 && i < n && u.shape.grab.is_none() {
                if let Some(o) = u.shape.outline.as_mut() {
                    o.remove(i);
                }
                // a point taken out of a circle or a box leaves a shape of points
                u.shape.made = None;
                u.shape.hot = None;
                u.shape.why = None;
                let f = u.shape.face.clone();
                drop(u);
                if let Some(f) = f {
                    refresh_preview(world, &f);
                }
            } else if n <= 3 {
                u.shape.last = Some("У формы должно остаться хотя бы три точки".into());
            }
        }
    }
    if std::mem::take(&mut world.resource_mut::<UiState>().shape.enter) {
        let (pts, placed) = {
            let u = world.resource::<UiState>();
            (u.shape.points.clone(), u.shape.placed())
        };
        if pts.len() >= 3 {
            finish(world, pts);
        } else if placed {
            // Enter is always the hole: keeping only the shape is asked for by its own button. A preview of
            // something else (the pointer on «Оставить только это») is worked out again for the hole first.
            let redo = {
                let s = &world.resource::<UiState>().shape;
                (s.preview_for.unwrap_or(Outcome::Hole) != Outcome::Hole || s.preview.is_empty()).then(|| s.face.clone()).flatten()
            };
            if let Some(f) = redo {
                {
                    let mut u = world.resource_mut::<UiState>();
                    u.shape.preview_for = Some(Outcome::Hole);
                    u.shape.why = None;
                }
                refresh_preview(world, &f);
            }
            let a = cut_now(&mut world.resource_mut::<UiState>().shape, Outcome::Hole);
            match a {
                Some(a) => world.resource_mut::<Actions>().push(a),
                None => {
                    let mut u = world.resource_mut::<UiState>();
                    let why = u.shape.why.clone().unwrap_or_default();
                    u.shape.last = Some(format!("Не вырезано: {why}"));
                }
            }
        }
    }
    let Some((screen, r)) = ray else {
        // a handle let go outside the view: the sketch stays as the last drag frame left it
        let let_go = {
            let s = &world.resource::<UiState>().shape;
            (s.grab.is_some() && !buttons.pressed(MouseButton::Left)).then(|| s.face.clone()).flatten()
        };
        if let Some(f) = let_go {
            world.resource_mut::<UiState>().shape.grab = None;
            refresh_preview(world, &f);
        }
        place_bar(world);
        return;
    };
    if world.resource::<UiState>().shape.placed() {
        let (o, d) = (src(r.origin), src(*r.direction));
        let step = {
            let v = world.resource::<ViewState>();
            if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
        };
        let here = world.resource::<UiState>().shape.face.as_ref().and_then(|f| on_plane(f, o, d)).map(|q| snap(q, step));
        world.resource_mut::<UiState>().shape.pointer = here;
        edit_placed(world, screen, here, buttons, over_ui, step);
        place_bar(world);
        return;
    }
    world.resource_mut::<UiState>().shape.bar_at = None;
    let (o, d) = (src(r.origin), src(*r.direction));
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    let kind = world.resource::<UiState>().shape.kind;
    let face = world.resource::<UiState>().shape.face.clone();
    // the pointer on the face being drawn on, else on the face under it
    let here = match &face {
        Some(f) => on_plane(f, o, d).map(|q| snap(q, step)),
        None => match face_hit(world, o, d) {
            Some(Ok((f, p))) => Some(snap(f.plane.uv(p), step)),
            _ => None,
        },
    };
    // a size drag let go while another tool was in hand ends where the pointer last was while held; turned
    // away from the face while drawing, the outline keeps the last point on it
    let ended = world.resource::<UiState>().shape.centre.is_some() && !buttons.pressed(MouseButton::Left);
    let last = world.resource::<UiState>().shape.pointer;
    let here = if ended { last.or(here) } else { here.or_else(|| world.resource::<UiState>().shape.centre.and(last)) };
    world.resource_mut::<UiState>().shape.pointer = here;
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        let drawing_points = kind == Kind::Points && face.is_some() && !world.resource::<UiState>().shape.points.is_empty();
        if drawing_points {
            let Some(q) = here else { return };
            let (pts, last) = {
                let u = world.resource::<UiState>();
                (u.shape.points.clone(), u.shape.last_click)
            };
            let f = face.as_ref().unwrap();
            let first_px = screen_of(world, f.plane.at(pts[0], f.plane.w));
            let zoom = world.resource::<UiState>().zoom.max(0.1);
            let near_first = first_px.is_some_and(|p| p.distance(screen) / zoom <= CLOSE_PX) || (pts[0][0] - q[0]).abs() < 0.5 && (pts[0][1] - q[1]).abs() < 0.5;
            let double = last.is_some_and(|(at, p)| at.elapsed().as_secs_f32() < 0.4 && (p[0] - q[0]).abs() < 0.5 && (p[1] - q[1]).abs() < 0.5);
            if (near_first || double) && pts.len() >= 3 {
                finish(world, pts);
                return;
            }
            let mut u = world.resource_mut::<UiState>();
            if !pts.last().is_some_and(|l| (l[0] - q[0]).abs() < 0.5 && (l[1] - q[1]).abs() < 0.5) {
                u.shape.points.push(q);
            }
            u.shape.last_click = Some((std::time::Instant::now(), q));
            return;
        }
        // a new outline starts on the face under the pointer
        match face_hit(world, o, d) {
            Some(Ok((f, p))) => {
                let q = snap(f.plane.uv(p), step);
                // the block as it is now: a change to it before the outline is closed is caught like one after
                let text = world.resource::<Editor>().doc.solid(f.brush).map(str::to_string);
                let mut u = world.resource_mut::<UiState>();
                u.shape.reset();
                u.shape.face = Some(f);
                u.shape.face_text = text;
                u.shape.last = None;
                if kind == Kind::Points {
                    u.shape.points.push(q);
                    u.shape.last_click = Some((std::time::Instant::now(), q));
                } else {
                    u.shape.centre = Some(q);
                    u.shape.pointer = Some(q);
                }
            }
            Some(Err(e)) => world.resource_mut::<UiState>().shape.last = Some(e.into()),
            None => world.resource_mut::<UiState>().shape.last = Some("Наведите на грань блока".into()),
        }
        return;
    }
    let centre = world.resource::<UiState>().shape.centre;
    if let (Some(c), Some(q)) = (centre, here) {
        let ol = live(&world.resource::<UiState>().shape);
        // not only the release itself: one that came while another tool was in hand ends the drag too
        if !buttons.pressed(MouseButton::Left) {
            match ol {
                Some(p) => {
                    let mut u = world.resource_mut::<UiState>();
                    if u.shape.hole {
                        u.shape.size = (hole_size(kind, c, q) / 2.0).round() * 2.0;
                        u.shape.hole_at = Some(c);
                    } else {
                        u.shape.made = Made::of(kind, c, q);
                    }
                    drop(u);
                    finish(world, p)
                }
                None => {
                    let mut u = world.resource_mut::<UiState>();
                    u.shape.centre = None;
                    u.shape.face = None;
                    u.shape.why = Some(format!("Форма слишком мала: тяните дальше от середины (от {:.0} ед.)", sc::MIN_SIZE));
                }
            }
        }
    }
}

/// Where a Source point shows in the window, logical pixels.
pub(crate) fn screen_of(world: &mut World, p: [f64; 3]) -> Option<Vec2> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    cam.world_to_viewport(gt, Vec3::from_array(to_bevy(p))).ok()
}

/// The outline being drawn and the result's pieces, on the block.
pub fn draw(mut g: Gizmos, u: Res<UiState>) {
    // a sketch left when another tool is taken waits, unseen, for this one to come back
    if u.tool != Tool::ShapeCut {
        return;
    }
    let s = &u.shape;
    let ok = Color::srgb(0.45, 0.95, 0.55);
    let bad = Color::srgb(1.0, 0.45, 0.35);
    if let Some(p) = s.pointer {
        if let Some(f) = &s.face {
            let c = Vec3::from_array(to_bevy(f.plane.at(p, f.plane.w + 0.5)));
            g.sphere(Isometry3d::from_translation(c), 1.5, Color::srgb(1.0, 0.9, 0.3));
        }
    }
    let Some(f) = &s.face else { return };
    let at = |q: V2, w: f64| Vec3::from_array(to_bevy(f.plane.at(q, w)));
    let lift = f.plane.w + 0.5;
    // the face drawn on
    let mut rim: Vec<Vec3> = f.poly.iter().map(|q| at(*q, lift)).collect();
    rim.push(rim[0]);
    g.linestrip(rim, Color::srgba(0.5, 0.8, 1.0, 0.6));
    let line: Option<(Vec<V2>, bool)> = if let Some(o) = &s.outline {
        Some((o.clone(), true))
    } else if s.centre.is_some() && s.pointer.is_some() {
        live(s).map(|o| (o, true))
    } else if !s.points.is_empty() {
        let mut o = s.points.clone();
        if let Some(p) = s.pointer {
            o.push(p);
        }
        Some((o, false))
    } else {
        None
    };
    let col = if s.why.is_none() { ok } else { bad };
    if let Some((o, closed)) = line {
        let mut strip: Vec<Vec3> = o.iter().map(|q| at(*q, lift)).collect();
        if closed {
            strip.push(strip[0]);
        }
        g.linestrip(strip, col);
        let placed = s.placed();
        let made = s.made.filter(|_| placed);
        for (i, q) in o.iter().enumerate() {
            let hot = placed && made.is_none() && matches!(s.hot, Some(Hot::Point(k)) if k == i);
            g.sphere(Isometry3d::from_translation(at(*q, lift)), if hot { 3.0 } else if placed && made.is_none() { 2.0 } else { 1.0 }, if hot { Color::WHITE } else { col });
        }
        match made {
            None => {
                if let (true, Some(Hot::Edge(i))) = (placed, s.hot) {
                    let n = o.len();
                    if n > 1 {
                        g.line(at(o[i % n], lift + 0.3), at(o[(i + 1) % n], lift + 0.3), Color::WHITE);
                    }
                }
            }
            // the rim is one handle: lit whole, with a dot where it is easy to take
            Some(Made::Round { c, r }) => {
                let lit = matches!(s.hot, Some(Hot::Point(_) | Hot::Edge(_)));
                if lit {
                    let mut strip: Vec<Vec3> = o.iter().map(|q| at(*q, lift + 0.3)).collect();
                    strip.push(strip[0]);
                    g.linestrip(strip, Color::WHITE);
                }
                g.sphere(Isometry3d::from_translation(at([c[0] + r, c[1]], lift)), if lit { 3.0 } else { 2.0 }, if lit { Color::WHITE } else { col });
            }
            // the box's corners and sides, the one under the pointer lit
            Some(Made::Box { lo, hi }) => {
                let b = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
                for i in 0..4 {
                    let (p, q) = (b[i], b[(i + 1) % 4]);
                    let lit = s.hot == Some(Hot::Edge(i));
                    g.line(at(p, lift + 0.3), at(q, lift + 0.3), if lit { Color::WHITE } else { col.with_alpha(0.45) });
                    g.sphere(Isometry3d::from_translation(at([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], lift)), if lit { 3.0 } else { 2.0 }, if lit { Color::WHITE } else { col });
                    let lit = s.hot == Some(Hot::Point(i));
                    g.sphere(Isometry3d::from_translation(at(p, lift)), if lit { 3.0 } else { 2.0 }, if lit { Color::WHITE } else { col });
                }
            }
        }
        if closed {
            // what goes away: right through, or to the depth asked; red while it would be cut away
            let gone = if s.why.is_none() && s.preview_for != Some(Outcome::Keep) { Color::srgb(1.0, 0.35, 0.3) } else { col };
            let bottom = if s.hole && s.depth > 0.0 && f.plane.w - s.depth > f.back + 1.0 { f.plane.w - s.depth } else { f.back - 0.5 };
            let mut back: Vec<Vec3> = o.iter().map(|q| at(*q, bottom)).collect();
            back.push(back[0]);
            g.linestrip(back, gone.with_alpha(0.6));
            for q in &o {
                g.line(at(*q, lift), at(*q, bottom), gone.with_alpha(0.5));
            }
            // a lattice across the front, so what is removed reads as a filled area
            if s.why.is_none() && o.len() >= 3 {
                let (lo, hi) = sc::bbox(&o);
                let step = ((hi[1] - lo[1]) / 8.0).max(4.0);
                let mut v = lo[1] + step / 2.0;
                while v < hi[1] {
                    let mut xs: Vec<f64> = Vec::new();
                    for k in 0..o.len() {
                        let (a, b) = (o[k], o[(k + 1) % o.len()]);
                        if (a[1] > v) != (b[1] > v) {
                            xs.push(a[0] + (v - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                        }
                    }
                    xs.sort_by(f64::total_cmp);
                    for p in xs.chunks(2) {
                        if let [x0, x1] = p {
                            g.line(at([*x0, v], lift), at([*x1, v], lift), gone.with_alpha(0.35));
                        }
                    }
                    v += step;
                }
            }
        }
    }
    // the pieces the cut gives, their edges
    for t in &s.preview {
        let cs = crate::reshape::corners(t);
        for (a, b) in crate::reshape::edges(t) {
            if let (Some(a), Some(b)) = (cs.get(a), cs.get(b)) {
                g.line(Vec3::from_array(to_bevy(*a)), Vec3::from_array(to_bevy(*b)), Color::srgba(1.0, 0.85, 0.3, 0.8));
            }
        }
    }
}

fn metres(u: f64) -> String {
    format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The size of the sketch put down while it is still a hole, a circle or a box, and the pieces it gives.
fn placed_size(s: &ShapeUi) -> Option<String> {
    if !s.placed() {
        return None;
    }
    let size = if s.hole {
        Some(format!("{} · поперёк {} м · {:.0} ед.", hole_label(s.kind), metres(s.size), s.size))
    } else {
        match s.made {
            Some(Made::Round { r, .. }) => Some(format!("{} · поперёк {} м · {:.0} ед.", s.kind.label(), metres(2.0 * r), 2.0 * r)),
            Some(Made::Box { lo, hi }) => {
                let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
                Some(format!("{} · {} × {} м · {w:.0} × {h:.0} ед.", s.kind.label(), metres(w), metres(h)))
            }
            None => None,
        }
    };
    let pieces = (!s.preview.is_empty()).then(|| format!("выйдет кусков: {}", s.preview.len()));
    match (size, pieces) {
        (Some(a), Some(b)) => Some(format!("{a} · {b}")),
        (a, b) => a.or(b),
    }
}

fn size_text(s: &ShapeUi) -> Option<String> {
    if let (true, Some(c), Some(p)) = (s.hole, s.centre, s.pointer) {
        let w = (hole_size(s.kind, c, p) / 2.0).round() * 2.0;
        let sides = live(s).map(|o| o.len()).unwrap_or(0);
        let round = if matches!(s.kind, Kind::Circle | Kind::Arch) { format!(" · граней {sides}") } else { String::new() };
        return Some(format!("{} · поперёк {} м · {w:.0} ед.{round}", hole_label(s.kind), metres(w)));
    }
    if let (Some(c), Some(p)) = (s.centre, s.pointer) {
        let o = sc::ready(s.kind, c, p, sides_for(s));
        let (lo, hi) = o.as_ref().map(|o| sc::bbox(o)).unwrap_or(([0.0; 2], [0.0; 2]));
        let (w, h) = (hi[0] - lo[0], hi[1] - lo[1]);
        return Some(match s.kind {
            Kind::Circle | Kind::Polygon => format!("{} · поперёк {} м · {w:.0} ед.", s.kind.label(), metres(w)),
            _ => format!("{} · {} × {} м · {w:.0} × {h:.0} ед.", s.kind.label(), metres(w), metres(h)),
        });
    }
    if let (Some(l), Some(p), Some(f)) = (s.points.last(), s.pointer, &s.face) {
        let at = |q: V2| f.plane.at(q, f.plane.w);
        let prev = (s.points.len() >= 2).then(|| at(s.points[s.points.len() - 2]));
        let mut t = format!("точек {} · эта линия {}", s.points.len(), super::linelabel::words(at(*l), at(p), prev));
        if s.points.len() >= 3 {
            t += "\n{mouse:left} по первой точке, Enter или {mouse:double} — замкнуть";
        }
        return Some(t);
    }
    None
}

/// The size by the pointer, and the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, mut ur: ResMut<UiState>, mut actions: ResMut<Actions>) {
    if ur.tool != Tool::ShapeCut {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let zoom = ur.zoom.max(0.1);
    // «Вырезать» and «Отмена» right beside the sketch put down
    if let (Some(at), true) = (ur.shape.bar_at, ur.shape.placed()) {
        let u = &mut *ur;
        let can = u.shape.why.is_none() && u.shape.grab.is_none();
        // inside the 3D view: a sketch by its right edge must not push the bar over the card beside it
        let view = u.view_rect.map(|v| egui::Rect::from_min_max((v.min.to_vec2() / zoom).to_pos2(), (v.max.to_vec2() / zoom).to_pos2())).unwrap_or_else(theme::work_rect);
        let width = ctx.memory(|m| m.area_rect(egui::Id::new("shape_bar"))).map_or(240.0, |r| r.width());
        let x = (at.x / zoom + 14.0).min(view.right() - width - 6.0).max(view.left() + 6.0);
        let y = (at.y / zoom - 40.0).max(view.top() + 6.0);
        let r = egui::Area::new(egui::Id::new("shape_bar")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y)).constrain_to(view).show(ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let b = ui.add_enabled(can, egui::Button::new(egui::RichText::new("Вырезать  Enter").strong())).on_hover_text(crate::cmds::fill("Вырезать по наброску. {key:edit.undo} вернёт как было")).on_disabled_hover_text(u.shape.why.clone().unwrap_or_default());
                    theme::mark(ui.ctx(), "shape:bar:go", b.rect);
                    if can && super::cutout::taken(&b) {
                        apply(&mut u.shape, &mut actions, Outcome::Hole);
                    }
                    let b = ui.button("Заново  Esc").on_hover_text("Убрать набросок, ничего не вырезая, и нарисовать другой");
                    theme::mark(ui.ctx(), "shape:bar:cancel", b.rect);
                    if super::cutout::taken(&b) {
                        u.shape.reset();
                    }
                });
            });
        });
        theme::mark(ctx, "shape:bar", r.response.rect);
    }
    let u = &*ur;
    let s = &u.shape;
    if actions.ui_report.is_object() {
        actions.ui_report["shape"] = serde_json::json!({
            "kind": s.kind.code(), "smooth": s.smooth, "sides": s.sides,
            "brush": s.face.as_ref().map(|f| f.brush), "normal": s.face.as_ref().map(|f| f.plane.n),
            "centre": s.centre, "pointer": s.pointer, "points": s.points, "outline": s.outline,
            "preview": s.preview.len(), "why": s.why, "last": s.last,
            "hole": s.hole, "depth": s.depth, "size": s.size, "hole_sides": s.hole_sides,
            "placed": s.placed(), "hot": s.hot.map(|h| h.code()), "dragging": s.grab.is_some(),
            "outline_px": s.bar_at.map(|p| [p.x, p.y]),
            "made": s.made.map(|m| match m {
                Made::Round { c, r } => serde_json::json!({ "c": c, "r": r }),
                Made::Box { lo, hi } => serde_json::json!({ "lo": lo, "hi": hi }),
            }),
        });
    }
    if u.over_ui {
        return;
    }
    let Some(c) = u.cursor else { return };
    let placed_words = |hole: bool| -> String {
        let how = match (hole, s.made, s.hot) {
            (_, _, Some(Hot::Inside)) => "{mouse:drag} — двигать всю форму",
            (true, _, Some(_)) => "{mouse:drag} — размер отверстия",
            (true, _, None) => "{mouse:drag} внутри — двигать, за край — размер",
            (false, Some(Made::Round { .. }), Some(_)) => "{mouse:drag} — размер круга",
            (false, Some(Made::Round { .. }), None) => "{mouse:drag} внутри — двигать, за край — размер круга",
            (false, Some(Made::Box { .. }), Some(Hot::Edge(_))) => "{mouse:drag} — двигать эту сторону",
            (false, Some(Made::Box { .. }), Some(_)) => "{mouse:drag} — двигать этот угол",
            (false, Some(Made::Box { .. }), None) => "{mouse:drag} внутри — двигать, за сторону или угол — размер",
            (false, None, Some(Hot::Point(_))) => "{mouse:drag} — тянуть точку · Delete — убрать её",
            (false, None, Some(_)) => "{mouse:drag} — новая точка на линии",
            (false, None, None) => "{mouse:drag} внутри — двигать, за точку — тянуть её, по линии — новая точка; Delete — убрать точку под мышью",
        };
        let size = placed_size(s).map(|t| t + "\n").unwrap_or_default();
        size + &format!("{how}\nEnter или «Вырезать» — вырезать · {{mouse:right}}, Esc или «Заново» — убрать\n{{mouse:rdrag}} — осмотреться, набросок останется")
    };
    let (text, warn) = match (size_text(s), &s.why) {
        (Some(t), Some(w)) => (format!("{t}\n{w}"), true),
        (Some(t), None) => (t, false),
        (None, Some(w)) if s.placed() => (format!("{w}\n{}", placed_words(s.hole)), true),
        (None, Some(w)) => (w.clone(), true),
        (None, None) if s.placed() && s.last.is_some() => (s.last.clone().unwrap_or_default(), true),
        (None, None) if s.placed() => (placed_words(s.hole), false),
        (None, None) if s.outline.is_some() && s.hole => ("Размер и глубину можно поправить на карточке; «Вырезать отверстие» — готово".into(), false),
        (None, None) if s.hole => ("Отверстие: нажмите в середине на грани блока и тяните — размер".into(), false),
        (None, None) if s.outline.is_some() => ("Выберите на карточке, что сделать с формой".into(), false),
        (None, None) => (if s.kind == Kind::Points { "Ставьте точки: {mouse:left} по каждой точке на грани блока".to_string() } else { format!("{}: зажмите {{mouse:left}} в середине формы на грани и тяните", s.kind.label()) }, false),
    };
    theme::cursor_hint(ctx, "shape_hint", egui::pos2(c.x / zoom, c.y / zoom), crate::cmds::fill(&text), if warn { theme::WARN } else { theme::TEXT }, "shapecut:hint");
}

/// Plain words for what each limit means, for the card.
pub const LIMITS: &str = "Форма должна целиком лежать на одной грани блока. Режется прямо насквозь, поперёк этой грани. Блок рельефа не режется. Совсем маленькая форма или слишком много кусков — откажет и скажет почему.";

fn hole_label(k: Kind) -> &'static str {
    match k {
        Kind::Rect => "Квадрат",
        Kind::Arch => "Арка",
        _ => "Круг",
    }
}

/// The outline put down, made again for a size, shape or smoothness changed on the card.
fn hole_again(s: &mut ShapeUi) {
    let (Some(c), Some(_)) = (s.hole_at, s.outline.as_ref()) else { return };
    // below the smallest a shape can be drawn at, the outline would stay the old, larger one
    s.size = s.size.max(hole_min(s.kind));
    match sc::hole_outline(s.kind, c, s.size, s.hole_sides).map(|o| sc::drawn(&o)) {
        Some(Ok(o)) => {
            s.outline = Some(o);
            s.why = None;
        }
        Some(Err(e)) => s.why = Some(e),
        None => s.why = Some(format!("Отверстие слишком мало: от {:.0} ед.", sc::MIN_SIZE)),
    }
    s.preview.clear();
}

/// The smallest plain hole of a kind: a circle and an arch need the room of a round outline.
fn hole_min(k: Kind) -> f64 {
    if k == Kind::Rect { sc::MIN_SIZE } else { crate::cutout::MIN_SIZE }
}

/// «Отверстие»: the shape, how deep, the size, the smoothness, and the cut.
fn hole_options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    use super::cutout::taken;
    use super::prop;
    prop::title(ui, "Отверстие");
    let placed = u.shape.outline.is_some();
    let step = if placed { 1 } else { 0 };
    for (k, s) in [
        "1. Нажмите в середине будущего отверстия на грани блока и тяните — размер виден у курсора.",
        "2. Поправьте: {mouse:drag} внутри — двигать, за край — размер, по сетке (Ctrl — без сетки); размер и глубина — ниже. {mouse:rdrag} — осмотреться: отверстие останется.",
        "3. «Вырезать отверстие», Enter или «Готово». Передумали — «Заново», {mouse:right} или Esc.",
    ]
    .iter()
    .enumerate()
    {
        let s = crate::cmds::fill(s);
        let t = if k == step || (k == 2 && step == 1) { egui::RichText::new(s).color(theme::ACCENT) } else { theme::faint(s) };
        ui.add(egui::Label::new(t).wrap());
    }
    let mut again = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (k, icon) in [(Kind::Circle, Icon::ShapeCircle), (Kind::Rect, Icon::ShapeRect), (Kind::Arch, Icon::ShapeArch)] {
            let r = theme::chip(ui, &u.icons, Some(icon), hole_label(k), None, u.shape.kind == k);
            theme::mark(ui.ctx(), format!("hole:kind:{}", k.code()), r.rect);
            if taken(&r) && u.shape.kind != k {
                u.shape.kind = k;
                again = true;
            }
        }
    });
    let cells = [prop::Cell::new("Насквозь", "hole:through").tip("Дыра через весь блок"), prop::Cell::new("На глубину", "hole:deep").tip("Углубление: у отверстия есть дно")];
    if let Some(k) = prop::choice(ui, "hole_depth", &cells, Some(usize::from(u.shape.depth > 0.0))) {
        let want = if k == 1 { if u.shape.depth > 0.0 { u.shape.depth } else { 16.0 } } else { 0.0 };
        if want != u.shape.depth {
            u.shape.depth = want;
            u.shape.preview.clear();
            u.shape_refresh = true;
        }
    }
    if u.shape.depth > 0.0 {
        prop::row(ui, "Глубина", "Насколько вглубь от грани. Глубже блока — насквозь", |ui| {
            let r = prop::field(ui, "hole:depth", &mut u.shape.depth, 1.0..=4096.0, 1.0, prop::Unit::Units, true);
            if r.changed() {
                u.shape.preview.clear();
                u.shape_refresh = true;
            }
        });
    }
    prop::row(ui, "Размер", "Поперёк: у круга — диаметр, у квадрата и арки — ширина", |ui| {
        let r = prop::field(ui, "hole:size", &mut u.shape.size, hole_min(u.shape.kind)..=4096.0, 2.0, prop::Unit::Units, true);
        if r.changed() {
            again = true;
        }
    });
    if matches!(u.shape.kind, Kind::Circle | Kind::Arch) {
        prop::row(ui, "Граней", "Из скольких ровных граней сложен круг: «авто» берёт столько, чтобы при этом размере он выглядел круглым", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                let auto = crate::cutout::auto_sides(u.shape.size / 2.0, u.shape.size / 2.0);
                for n in std::iter::once(0).chain(SMOOTH) {
                    let label = if n == 0 { format!("авто ({auto})") } else { n.to_string() };
                    let r = ui.selectable_label(u.shape.hole_sides == n, label);
                    theme::mark(ui.ctx(), format!("hole:sides:{n}"), r.rect);
                    if taken(&r) && u.shape.hole_sides != n {
                        u.shape.hole_sides = n;
                        again = true;
                    }
                }
            });
        });
    }
    if again {
        hole_again(&mut u.shape);
        u.shape_refresh = true;
    }
    if placed {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let r = theme::chip(ui, &u.icons, Some(Icon::Hole), "Вырезать отверстие", None, false).on_hover_text(crate::cmds::fill("Стена перестроится ровными кусками без швов. {key:edit.undo} вернёт как было"));
            theme::mark(ui.ctx(), "hole:go", r.rect);
            if taken(&r) && u.shape.why.is_none() {
                apply(&mut u.shape, actions, Outcome::Hole);
            }
            let r = ui.button("Заново").on_hover_text("Убрать отверстие, ничего не вырезая (Esc)");
            theme::mark(ui.ctx(), "hole:again", r.rect);
            if taken(&r) {
                u.shape.reset();
            }
        });
        if !u.shape.preview.is_empty() {
            prop::note(ui, format!("Выйдет кусков: {}. Они останутся одним целым при выборе.", u.shape.preview.len()));
        }
    }
    if let Some(e) = u.shape.why.as_ref().or(u.shape.last.as_ref()) {
        ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
    }
    prop::note(ui, "Отверстие должно целиком лежать на одной грани блока. Дыра другой формы — «Своя форма» вверху карточки.");
    done_button(ui, u, actions);
}

pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    use super::cutout::taken;
    super::cutpick::bar(ui, u, crate::build::Kind::Edit);
    if u.shape.hole {
        hole_options(ui, u, actions);
        return;
    }
    theme::section(ui, "Вырезать форму");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for k in Kind::ALL {
            let icon = match k {
                Kind::Circle => Icon::ShapeCircle,
                Kind::Rect => Icon::ShapeRect,
                Kind::Arch => Icon::ShapeArch,
                Kind::Polygon => Icon::ShapePolygon,
                Kind::Points => Icon::ShapePoints,
            };
            let r = theme::chip(ui, &u.icons, Some(icon), k.label(), None, u.shape.kind == k);
            theme::mark(ui.ctx(), format!("shape:kind:{}", k.code()), r.rect);
            if taken(&r) && u.shape.kind != k {
                u.shape.kind = k;
                u.shape.reset();
            }
        }
    });
    match u.shape.kind {
        Kind::Circle | Kind::Arch => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(theme::dim("Гладкость")).on_hover_text("Из скольких ровных граней сложен круг: больше — круглее, но и кусков больше");
                for n in SMOOTH {
                    let r = ui.selectable_label(u.shape.smooth == n, n.to_string());
                    theme::mark(ui.ctx(), format!("shape:smooth:{n}"), r.rect);
                    if taken(&r) && u.shape.smooth != n {
                        u.shape.smooth = n;
                        remake(&mut u.shape);
                        u.shape_refresh = true;
                    }
                }
            });
        }
        Kind::Polygon => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(theme::dim("Углов"));
                for n in POLY {
                    let r = ui.selectable_label(u.shape.sides == n, n.to_string());
                    theme::mark(ui.ctx(), format!("shape:sides:{n}"), r.rect);
                    if taken(&r) {
                        u.shape.sides = n;
                    }
                }
            });
        }
        _ => {}
    }
    let first = match u.shape.kind {
        Kind::Points => "1. Нарисуйте форму: {mouse:left} по каждому углу на грани блока; замкнуть — {mouse:left} по первой точке, Enter или {mouse:double}. Backspace — убрать последнюю точку.",
        _ => "1. Нарисуйте форму: зажмите {mouse:left} в её середине на грани блока и тяните. Размер идёт по сетке, Ctrl — без сетки.",
    };
    let steps = [
        first,
        "2. Поправьте набросок: {mouse:drag} внутри — двигать; за край — размер круга, за сторону или угол — размер прямоугольника и арки; у многоугольника и формы по точкам — за точку, по линии — новая точка, Delete — убрать точку. По сетке, Ctrl — без сетки. {mouse:rdrag} — осмотреться: набросок останется.",
        "3. «Вырезать», Enter или «Готово». Передумали — «Заново», {mouse:right} или Esc.",
    ];
    let step = if u.shape.placed() { 1 } else { 0 };
    for (k, s) in steps.iter().enumerate() {
        let t = crate::cmds::fill(s);
        let t = if k == step || (k == 2 && step == 1) { egui::RichText::new(t).color(theme::ACCENT) } else { theme::faint(t) };
        ui.add(egui::Label::new(t).wrap());
    }
    let ready = u.shape.outline.is_some();
    if ready {
        ui.add_space(4.0);
        theme::section(ui, "Что сделать с формой");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let mut hovered = None;
            for (o, label, tip) in [
                (Outcome::Hole, "Вырезать дыру", "Дыра насквозь через блок по этой форме"),
                (Outcome::Keep, "Оставить только это", "От блока останется только то, что внутри формы"),
            ] {
                let r = theme::chip(ui, &u.icons, None, label, None, u.shape.preview_for == Some(o)).on_hover_text(tip);
                theme::mark(ui.ctx(), format!("shape:do:{}", o.code()), r.rect);
                if r.hovered() {
                    hovered = Some(o);
                }
                // a reason shown for the other outcome does not stop this one: apply works it out afresh
                if taken(&r) && (u.shape.why.is_none() || u.shape.preview_for != Some(o)) {
                    apply(&mut u.shape, actions, o);
                }
            }
            // the preview follows the button under the pointer and goes back to the hole once it leaves
            let want = u.shape.want.or(hovered).unwrap_or(Outcome::Hole);
            if u.shape.outline.is_some() && u.shape.preview_for.unwrap_or(Outcome::Hole) != want {
                u.shape.preview_for = Some(want);
                u.shape.preview.clear();
                u.shape_refresh = true;
            }
        });
        if !u.shape.preview.is_empty() {
            ui.label(theme::faint(format!("Выйдет кусков: {}. Они останутся одним целым при выборе.", u.shape.preview.len())));
        }
        let r = ui.button("Заново").on_hover_text("Убрать набросок, ничего не вырезая (Esc)");
        theme::mark(ui.ctx(), "shape:again", r.rect);
        if taken(&r) {
            u.shape.reset();
        }
    }
    if let Some(e) = u.shape.why.as_ref().or(u.shape.last.as_ref()) {
        ui.label(egui::RichText::new(e).color(theme::WARN));
    }
    ui.label(theme::faint(LIMITS));
    done_button(ui, u, actions);
}

/// «Готово»: a sketch put down is cut first and the tool left once it is; one that cannot be cut stays,
/// with the reason.
fn done_button(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    let placed = u.shape.placed();
    let b = ui.button("Готово").on_hover_text(if placed { "Вырезать набросок и закончить" } else { "Закончить" });
    theme::mark(ui.ctx(), "shape:done", b.rect);
    if !b.clicked() {
        return;
    }
    if !placed {
        actions.tool_req = Some(ToolReq::Select);
        return;
    }
    if let Some(why) = u.shape.why.clone() {
        u.shape.last = Some(format!("Не вырезано: {why}"));
        return;
    }
    // the hole always: keeping only the shape has its own button
    u.shape.preview_for.get_or_insert(Outcome::Hole);
    if u.shape.preview_for != Some(Outcome::Hole) {
        u.shape.preview_for = Some(Outcome::Hole);
        u.shape.preview.clear();
    }
    match cut_now(&mut u.shape, Outcome::Hole) {
        Some(a) => {
            actions.push(a);
            actions.tool_req = Some(ToolReq::Select);
        }
        None => {
            u.shape.want = Some(Outcome::Hole);
            u.shape.leave = true;
            u.shape_refresh = true;
        }
    }
}

/// The circle, box or arch put down, drawn again with the smoothness changed on the card.
fn remake(s: &mut ShapeUi) {
    let (Some(m), true) = (s.made, s.placed()) else { return };
    if let Some(o) = m.outline(s.kind, sides_for(s)) {
        s.outline = Some(sc::drawn(&o).unwrap_or(o));
        s.preview.clear();
    }
}

/// The preview worked out again after the outcome changed on the card.
pub fn refresh(world: &mut World) {
    // the block went away under the outline (deleted, undone): nothing left to cut
    let gone = world.resource::<UiState>().shape.face.as_ref().map(|f| f.brush).is_some_and(|b| world.resource::<Editor>().doc.solid(b).is_none());
    if gone {
        world.resource_mut::<UiState>().shape.reset();
        return;
    }
    // the block was changed while another tool was in hand: the sketch stays if its face is still there
    let changed = {
        let u = world.resource::<UiState>();
        match (&u.shape.face, &u.shape.face_text) {
            (Some(f), Some(t)) => world.resource::<Editor>().doc.solid(f.brush).filter(|now| *now != t.as_str()).map(|now| (now.to_string(), f.plane.n, f.plane.w)),
            _ => None,
        }
    };
    if let Some((text, n, w)) = changed {
        let again = sc::face_of(&text, n).filter(|(pl, _)| (pl.w - w).abs() < 0.01);
        let mut u = world.resource_mut::<UiState>();
        match (again, u.shape.face.clone()) {
            (Some((plane, poly)), Some(f)) => {
                let back = crate::brushedit::parse(&text).map(|s| crate::brush::solid_faces(&s).0.iter().flat_map(|g| g.verts.iter()).map(|v| dot(plane.n, *v)).fold(f64::MAX, f64::min)).unwrap_or(f.back);
                u.shape.face = Some(Face { brush: f.brush, plane, poly, back });
                u.shape.face_text = Some(text);
                u.shape.preview.clear();
                u.shape_refresh = true;
            }
            _ => {
                u.shape.reset();
                u.shape.last = Some("Блок изменился, и грани наброска больше нет — нарисуйте форму заново".into());
                return;
            }
        }
    }
    // a sketch brought back from the other way with no preview yet (put aside mid-drag) gets one now
    let stale = {
        let s = &world.resource::<UiState>().shape;
        s.placed() && s.preview.is_empty() && s.why.is_none() && s.grab.is_none()
    };
    if !std::mem::take(&mut world.resource_mut::<UiState>().shape_refresh) && !stale {
        return;
    }
    let Some(face) = world.resource::<UiState>().shape.face.clone() else { return };
    refresh_preview(world, &face);
    // the cut clicked before this preview: made now, or refused in words
    let mut u = world.resource_mut::<UiState>();
    let Some(o) = u.shape.want.take() else { return };
    let leave = std::mem::take(&mut u.shape.leave);
    match cut_now(&mut u.shape, o) {
        Some(a) => {
            drop(u);
            let mut actions = world.resource_mut::<Actions>();
            actions.push(a);
            if leave {
                actions.tool_req = Some(ToolReq::Select);
            }
        }
        None => {
            let why = u.shape.why.clone().unwrap_or_default();
            u.shape.last = Some(format!("Не вырезано: {why}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_keeps_its_own_sketch() {
        let mut s = ShapeUi::default();
        s.take(true);
        s.outline = Some(vec![[0.0, 0.0], [64.0, 0.0], [64.0, 64.0]]);
        s.size = 96.0;
        s.take(false);
        assert!(!s.hole && s.outline.is_none(), "«Своя форма» starts with nothing drawn");
        s.kind = Kind::Points;
        s.outline = Some(vec![[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0]]);
        s.take(true);
        assert!(s.hole && s.size == 96.0 && s.outline.as_ref().map(|o| o.len()) == Some(3), "the hole comes back as it was left");
        s.take(false);
        assert!(s.kind == Kind::Points && s.outline.as_ref().map(|o| o.len()) == Some(4), "and so does the own shape");
        s.forget();
        s.take(true);
        assert!(s.outline.is_none(), "forgotten with the map");
    }
}
