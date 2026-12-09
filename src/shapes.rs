//! «Склон» and «Штамп»: shapes laid on the ground with clicks instead of strokes. A ramp joins two points of the
//! ground with an even slope of the chosen width; a stamp presses a hill, a mound, a pit, a crater or a ditch into
//! the ground where it is clicked. A ditch can also be led: pressed and dragged, it runs along the cursor's path.
//! All of them only move existing vertices and are one undo step each.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;

use crate::brush::V3;
use crate::scene::to_bevy;
use crate::sculpt::Brush;
use crate::terrain::Terrain;
use crate::ui::UiState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    Hill,
    Mound,
    Pit,
    Crater,
    Ditch,
}

impl Stamp {
    pub const ALL: [Stamp; 5] = [Stamp::Hill, Stamp::Mound, Stamp::Pit, Stamp::Crater, Stamp::Ditch];

    pub fn label(self) -> &'static str {
        match self {
            Stamp::Hill => "Холм",
            Stamp::Mound => "Курган",
            Stamp::Pit => "Яма",
            Stamp::Crater => "Воронка",
            Stamp::Ditch => "Канава",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Stamp::Hill => "hill",
            Stamp::Mound => "mound",
            Stamp::Pit => "pit",
            Stamp::Crater => "crater",
            Stamp::Ditch => "ditch",
        }
    }
}

pub const WIDTH: std::ops::RangeInclusive<f32> = 64.0..=1024.0;

/// What the shapes did, for the control port.
#[derive(Resource, Default)]
pub struct Shapes {
    pub ramps: u32,
    pub stamps: u32,
    pub ditches: u32,
    /// Vertices the last shape moved.
    pub moved: usize,
    /// Length of the last ditch led along a path.
    pub ditch_len: f64,
    /// Ditches dropped before release (right button, Esc, the tool or the window left, another map).
    pub ditch_dropped: u32,
    /// The ditch being led while the button is held.
    lead: Option<Lead>,
}

impl Shapes {
    pub fn leading(&self) -> bool {
        self.lead.is_some()
    }
}

/// A ditch being led: the patch under the press, the points kept along the drag, and the cursor now.
struct Lead {
    under: usize,
    pts: Vec<V3>,
    tail: V3,
}

impl Lead {
    fn line(&self) -> Vec<V3> {
        let mut pts = self.pts.clone();
        let last = pts[pts.len() - 1];
        if dist(last, self.tail) > 1.0 {
            pts.push(self.tail);
        }
        pts
    }
}

/// Share of the stamp height that is the ditch's depth, and share of the radius that is half its width.
const DITCH_DEPTH: f64 = 0.6;
const DITCH_HALF: f64 = 0.3;

fn dist(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn bell(q: f64) -> f64 {
    if q < 1.0 {
        (std::f64::consts::FRAC_PI_2 * q).cos().powi(2)
    } else {
        0.0
    }
}

/// The ditch's cross-section: how far it lowers the ground `d` units from its middle line.
pub fn ditch_dz(r: f64, h: f64, d: f64) -> f64 {
    -h * DITCH_DEPTH * bell(d / (DITCH_HALF * r))
}

/// The drag's points with the corners cut (Chaikin, twice), so bends come out round. The ends stay.
pub fn ditch_line(pts: &[V3]) -> Vec<V3> {
    let mut line = pts.to_vec();
    for _ in 0..2 {
        if line.len() < 3 {
            break;
        }
        let mut out = vec![line[0]];
        for w in line.windows(2) {
            let mix = |f: f64| [w[0][0] + (w[1][0] - w[0][0]) * f, w[0][1] + (w[1][1] - w[0][1]) * f, w[0][2] + (w[1][2] - w[0][2]) * f];
            out.push(mix(0.25));
            out.push(mix(0.75));
        }
        out.push(line[line.len() - 1]);
        line = out;
    }
    line
}

/// Distance to a long line, looked up only in the runs of it near the point: a long drag with a small ditch has
/// thousands of segments, and every vertex of its box asks.
pub struct Near<'a> {
    line: &'a [V3],
    runs: Vec<([f64; 4], usize)>,
}

const RUN: usize = 32;

impl<'a> Near<'a> {
    /// `reach`: no point farther than this from the line needs an answer.
    pub fn new(line: &'a [V3], reach: f64) -> Self {
        let runs = (0..line.len().saturating_sub(1))
            .step_by(RUN)
            .map(|s| {
                let pts = &line[s..(s + RUN + 1).min(line.len())];
                let b = pts.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, v| [b[0].min(v[0]), b[1].min(v[1]), b[2].max(v[0]), b[3].max(v[1])]);
                ([b[0] - reach, b[1] - reach, b[2] + reach, b[3] + reach], s)
            })
            .collect();
        Self { line, runs }
    }

    /// (distance, index of the nearest sample), or None past the reach.
    pub fn at(&self, x: f64, y: f64) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        for &(b, s) in &self.runs {
            if x < b[0] || y < b[1] || x > b[2] || y > b[3] {
                continue;
            }
            let (d, i) = crate::trail::nearest(&self.line[s..(s + RUN + 1).min(self.line.len())], x, y);
            if best.is_none_or(|q| d < q.0) {
                best = Some((d, s + i));
            }
        }
        best
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct ShapeLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(ShapeLines, GizmoConfig { depth_bias: -0.001, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<Shapes>().add_systems(Update, ghost);
    // before the hotkeys see Esc (it would close the tool) and the view sees the right button (it would look around)
    app.add_systems(PreUpdate, guard_lead.after(bevy::input::InputSystems));
}

/// Ends a ditch being led without digging it: the right button or Esc cancel it; leaving the tool or the window,
/// another map, or a release the tool did not see drop it, so a path is never dug later than the release that
/// ended it.
fn guard_lead(
    mut shapes: ResMut<Shapes>,
    ui: Option<ResMut<UiState>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut focus: MessageReader<bevy::window::WindowFocused>,
    terrain: Option<Res<Terrain>>,
) {
    let lost_focus = focus.read().any(|f| !f.focused);
    if shapes.lead.is_none() {
        return;
    }
    let Some(mut ui) = ui else {
        shapes.lead = None;
        return;
    };
    let cancel = keys.clear_just_pressed(KeyCode::Escape) | mouse.clear_just_pressed(MouseButton::Right);
    let ditch = ui.tool == crate::ui::Tool::Terrain && ui.terrain.brush == Brush::Stamp && ui.terrain.stamp == Stamp::Ditch;
    let missed = !mouse.pressed(MouseButton::Left) && !mouse.just_released(MouseButton::Left);
    let gone = terrain.is_none_or(|t| t.is_added());
    if cancel || !ditch || lost_focus || missed || gone {
        shapes.lead = None;
        shapes.ditch_dropped += 1;
        if cancel {
            ui.terrain.wheel_said = Some(("Канава отменена — ничего не выкопано".into(), std::time::Instant::now()));
        }
    }
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The ramp from `a` to `b` at (x, y): (height of the ramp there, how fully the ground takes it). Full across the
/// width, fading over a shoulder at the sides and past the ends; None outside.
pub fn ramp_at(a: V3, b: V3, width: f64, x: f64, y: f64) -> Option<(f64, f64)> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(1e-6);
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (x - a[0], y - a[1]);
    let along = px * ux + py * uy;
    let side = (px * uy - py * ux).abs();
    let half = width / 2.0;
    let shoulder = half.max(64.0);
    let past = if along < 0.0 { -along } else { (along - len).max(0.0) };
    let w = (1.0 - smooth(half, half + shoulder, side)) * (1.0 - smooth(0.0, shoulder, past));
    if w <= 0.0 {
        return None;
    }
    let t = (along / len).clamp(0.0, 1.0);
    Some((a[2] + (b[2] - a[2]) * t, w))
}

/// How far a stamp of radius `r` and height `h` turned by `yaw` degrees moves the ground at (dx, dy) from its centre.
pub fn stamp_dz(s: Stamp, yaw: f64, r: f64, h: f64, dx: f64, dy: f64) -> f64 {
    let (c, sn) = (yaw.to_radians().cos(), yaw.to_radians().sin());
    // along and across the stamp's own axis
    let (x, y) = (dx * c + dy * sn, -dx * sn + dy * c);
    let d = (dx * dx + dy * dy).sqrt() / r;
    match s {
        // a little longer than wide, so turning it shows
        Stamp::Hill => h * bell(((x / r).powi(2) + (y / (0.7 * r)).powi(2)).sqrt()),
        Stamp::Mound => h * 0.6 * (1.0 - smooth(0.45, 1.0, d)),
        Stamp::Pit => -h * bell(d),
        Stamp::Crater => -h * 0.8 * bell(d / 0.7) + h * 0.35 * (-((d - 0.78) / 0.12).powi(2)).exp() * (1.0 - smooth(0.9, 1.0, d)),
        Stamp::Ditch => ditch_dz(r, h, y.abs()) * (1.0 - smooth(0.7, 1.0, x.abs() / r)),
    }
}

/// Stamp height for the brush radius and strength (35, the default, gives a third of the radius).
pub fn stamp_height(r: f64, strength: f64) -> f64 {
    r * 0.35 * strength / 35.0
}

/// Called by the «Рельеф» tool's viewport while «Склон» or «Штамп» is the brush. «Канава» is led: a press
/// starts it, the drag draws its path and the release digs it; a press without a drag sets one piece, as the
/// other stamps do.
pub fn viewport(world: &mut World, under: Option<usize>, at: Option<V3>, over_ui: bool, pressed: bool, just_pressed: bool) {
    let ditch = {
        let t = &world.resource::<UiState>().terrain;
        t.brush == Brush::Stamp && t.stamp == Stamp::Ditch
    };
    if world.resource::<Shapes>().lead.is_some() {
        if !ditch {
            world.resource_mut::<Shapes>().lead = None;
            return;
        }
        if pressed {
            if let Some(c) = at {
                let r = world.resource::<UiState>().terrain.radius as f64;
                let step = (DITCH_HALF * r * 0.5).max(8.0);
                let mut s = world.resource_mut::<Shapes>();
                let lead = s.lead.as_mut().unwrap();
                lead.tail = c;
                if dist(lead.pts[lead.pts.len() - 1], c) >= step {
                    lead.pts.push(c);
                }
            }
            return;
        }
        let mut lead = world.resource_mut::<Shapes>().lead.take().unwrap();
        if let Some(c) = at {
            lead.tail = c;
        }
        let (r, strength, yaw) = {
            let t = &world.resource::<UiState>().terrain;
            (t.radius as f64, t.strength as f64, t.stamp_yaw as f64)
        };
        let line = lead.line();
        let len: f64 = line.windows(2).map(|w| dist(w[0], w[1])).sum();
        // a hand that clicks moves a little; less than a quarter of the ditch's width is a click
        if len < (DITCH_HALF * r * 0.5).max(12.0) {
            lay_stamp(world, lead.under, lead.pts[0], Stamp::Ditch, yaw, r, strength);
        } else {
            lay_ditch(world, &line, r, strength);
        }
        return;
    }
    if !just_pressed || over_ui {
        return;
    }
    let (Some(under), Some(c)) = (under, at) else { return };
    if ditch {
        world.resource_mut::<Shapes>().lead = Some(Lead { under, pts: vec![c], tail: c });
        return;
    }
    let t = world.resource::<UiState>().terrain.clone();
    match t.brush {
        Brush::Ramp => match t.ramp_a {
            None => {
                let mut u = world.resource_mut::<UiState>();
                u.terrain.ramp_a = Some(c);
                u.terrain.ramp_said = None;
            }
            Some(a) => {
                world.resource_mut::<UiState>().terrain.ramp_a = None;
                lay_ramp(world, under, a, c, t.ramp_width as f64);
            }
        },
        Brush::Stamp => {
            lay_stamp(world, under, c, t.stamp, t.stamp_yaw as f64, t.radius as f64, t.strength as f64);
        }
        _ => {}
    }
}

/// «Склон» from `a` to `c` over the surface of patch `under` (the one under `c`): one undo step. Points closer
/// than 8 units are a double click and do nothing.
pub fn lay_ramp(world: &mut World, under: usize, a: V3, c: V3, w: f64) -> usize {
    if ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt() < 8.0 {
        return 0;
    }
    let mid = [(a[0] + c[0]) / 2.0, (a[1] + c[1]) / 2.0, (a[2] + c[2]) / 2.0];
    let reach = ((a[0] - c[0]).powi(2) + (a[1] - c[1]).powi(2)).sqrt() / 2.0 + w;
    let band = (a[2] - c[2]).abs() / 2.0 + w + 64.0;
    // the ramp's sides are seen from its middle line
    let walls = crate::blockwall::near(world, [mid[0] - reach, mid[1] - reach], [mid[0] + reach, mid[1] + reach]);
    let n = reshape(world, under, mid, reach, band, "Склон", |v| {
        if walls.as_ref().is_some_and(|wl| !wl.open(crate::blockwall::on_segment(a, c, v[0], v[1]), v)) {
            return None;
        }
        ramp_at(a, c, w, v[0], v[1]).map(|(z, f)| v[2] + (z - v[2]) * f)
    });
    let mut s = world.resource_mut::<Shapes>();
    s.ramps += 1;
    s.moved = n;
    if n == 0 {
        world.resource_mut::<UiState>().terrain.ramp_said = Some("Земля между точками уже такая — склону нечего менять. Поставьте концы на разной высоте".into());
    }
    n
}

/// «Штамп» `shape` at `c`, turned `yaw` degrees, radius `r`, height from `strength` as on the card.
pub fn lay_stamp(world: &mut World, under: usize, c: V3, shape: Stamp, yaw: f64, r: f64, strength: f64) -> usize {
    let h = stamp_height(r, strength);
    let walls = crate::blockwall::near(world, [c[0] - r, c[1] - r], [c[0] + r, c[1] + r]);
    let n = reshape(world, under, c, r, r + h + 64.0, "Штамп", |v| {
        if walls.as_ref().is_some_and(|w| !w.open(c, v)) {
            return None;
        }
        let dz = stamp_dz(shape, yaw, r, h, v[0] - c[0], v[1] - c[1]);
        (dz.abs() > 1e-6).then_some(v[2] + dz)
    });
    let mut s = world.resource_mut::<Shapes>();
    s.stamps += 1;
    s.moved = n;
    n
}

/// «Канава» along the points `pts` of a drag: the stamp's own cross-section and depth all the way, round at the
/// ends and on bends. Each vertex is lowered once, by its distance to the nearest part of the path, so where the
/// path doubles back or crosses itself the ditch is no deeper. One undo step. Returns how many vertices moved.
pub fn lay_ditch(world: &mut World, pts: &[V3], r: f64, strength: f64) -> usize {
    let h = stamp_height(r, strength);
    let half = DITCH_HALF * r;
    let mut line = ditch_line(pts);
    if line.len() < 2 {
        return 0;
    }
    let reach = half + 64.0;
    let surf: Vec<usize> = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let mut out = BTreeSet::new();
        let mut last: Option<usize> = None;
        let mut walked = f64::MAX;
        let n = line.len();
        for k in 0..n {
            if k > 0 {
                walked += dist(line[k - 1], line[k]);
            }
            if let Some(z) = t.height_at(line[k][0], line[k][1], line[k][2]) {
                line[k][2] = z;
            }
            if walked < half.max(128.0) && k + 1 != n {
                continue;
            }
            walked = 0.0;
            let s = line[k];
            let Some(p) = crate::trail::patch_at(&t, s[0], s[1], s[2]).or(last) else { continue };
            last = Some(p);
            out.extend(t.surface(p, s, reach));
        }
        out.into_iter().collect()
    });
    let lo = line.iter().fold([f64::MAX; 2], |b, v| [b[0].min(v[0] - reach), b[1].min(v[1] - reach)]);
    let hi = line.iter().fold([f64::MIN; 2], |b, v| [b[0].max(v[0] + reach), b[1].max(v[1] + reach)]);
    let band = h + 128.0;
    let near = Near::new(&line, half);
    // each side of the ditch is seen from its middle line
    let walls = crate::blockwall::near(world, lo, hi);
    let mut before: HashMap<usize, Vec<V3>> = HashMap::new();
    let mut moved = 0;
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        // decided before anything moves: a square already dug would hide its neighbour's border
        let goals: Vec<Vec<Option<f64>>> = surf
            .iter()
            .map(|&pi| {
                let p = &t.patches[pi];
                if p.hi[0] < lo[0] || p.lo[0] > hi[0] || p.hi[1] < lo[1] || p.lo[1] > hi[1] {
                    return Vec::new();
                }
                p.pos
                    .iter()
                    .map(|v| {
                        let (d, i) = near.at(v[0], v[1])?;
                        if d >= half || (v[2] - line[i][2]).abs() > band || crate::sculpt::covered(&t, &surf, pi, *v, line[i][2]) {
                            return None;
                        }
                        if walls.as_ref().is_some_and(|w| !w.open(line[i], *v)) {
                            return None;
                        }
                        Some(v[2] + ditch_dz(r, h, d))
                    })
                    .collect()
            })
            .collect();
        let mut changed = BTreeSet::new();
        for (&pi, goal) in surf.iter().zip(&goals) {
            let p = &mut t.patches[pi];
            let old = p.pos.clone();
            for (k, g) in goal.iter().enumerate() {
                let Some(nz) = *g else { continue };
                if (nz - p.pos[k][2]).abs() > 1e-6 {
                    before.entry(pi).or_insert_with(|| old.clone());
                    p.set_z(k, nz);
                    moved += 1;
                    changed.insert(pi);
                }
            }
        }
        if changed.is_empty() {
            return changed;
        }
        t.close_seams(&changed)
    });
    {
        let mut s = world.resource_mut::<Shapes>();
        s.ditches += 1;
        s.moved = moved;
        s.ditch_len = line.windows(2).map(|w| dist(w[0], w[1])).sum();
    }
    if touched.is_empty() {
        return 0;
    }
    let id = Some(crate::tools::seed_now());
    // the tool's name, as for a ditch set by a click: the lessons count steps by it
    crate::sculpt::write_as(world, &touched, id, "Штамп");
    if world.resource::<UiState>().terrain.follow {
        crate::sculpt::follow_ground(world, &before, id, "Штамп");
    }
    moved
}

/// The ground a click straight down at (x, y) lands on: the topmost terrain there. (patch, point)
pub fn ground_at(world: &World, x: f64, y: f64) -> Option<(usize, V3)> {
    let t = world.get_resource::<Terrain>()?;
    let top = 65536.0;
    let o = Vec3::from_array(to_bevy([x, y, top]));
    let d = Vec3::from_array(to_bevy([0.0, 0.0, -1.0]));
    let (i, dist) = t.pick(o, d)?;
    Some((i, [x, y, top - dist as f64]))
}

/// Moves the vertices of the surface under `c` (within `reach` across and `band` in height) to `to(v)`, closes the
/// seams and writes it all, with things standing on the ground, as one undo step. Returns how many vertices moved.
pub(crate) fn reshape(world: &mut World, under: usize, c: V3, reach: f64, band: f64, label: &str, to: impl Fn(V3) -> Option<f64>) -> usize {
    reshape_as(world, under, c, reach, band, label, crate::tools::seed_now(), to)
}

/// `reshape` as part of undo step `id`: another change with the same id and label joins it.
pub(crate) fn reshape_as(world: &mut World, under: usize, c: V3, reach: f64, band: f64, label: &str, id: u64, to: impl Fn(V3) -> Option<f64>) -> usize {
    let mut before: HashMap<usize, Vec<V3>> = HashMap::new();
    let mut moved = 0;
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let surf = t.surface(under, c, reach);
        let mut changed = BTreeSet::new();
        // decided before anything moves: a square already moved would hide its neighbour's border from the shape
        let hidden: Vec<Vec<bool>> = surf.iter().map(|&pi| t.patches[pi].pos.iter().map(|v| crate::sculpt::covered(&t, &surf, pi, *v, c[2])).collect()).collect();
        for (&pi, hidden) in surf.iter().zip(&hidden) {
            let p = &mut t.patches[pi];
            let old = p.pos.clone();
            for k in 0..p.pos.len() {
                let v = p.pos[k];
                if hidden[k] || (v[2] - c[2]).abs() > band || ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt() > reach {
                    continue;
                }
                let Some(nz) = to(v) else { continue };
                if (nz - v[2]).abs() > 1e-6 {
                    before.entry(pi).or_insert_with(|| old.clone());
                    p.set_z(k, nz);
                    moved += 1;
                }
            }
            if before.contains_key(&pi) {
                changed.insert(pi);
            }
        }
        if changed.is_empty() {
            return changed;
        }
        t.close_seams(&changed)
    });
    if touched.is_empty() {
        return 0;
    }
    let id = Some(id);
    crate::sculpt::write_as(world, &touched, id, label);
    if world.resource::<UiState>().terrain.follow {
        crate::sculpt::follow_ground(world, &before, id, label);
    }
    moved
}

/// The shape before it is laid: the ramp from its first point to the cursor, the stamp pressed into the ground.
fn ghost(
    ui: Option<Res<UiState>>,
    stroke: Res<crate::sculpt::Stroke>,
    t: Option<Res<Terrain>>,
    shapes: Res<Shapes>,
    mut g: Gizmos<ShapeLines>,
    mut bright: Gizmos<crate::sculpt::BrushRing>,
    mut shade: Gizmos<crate::sculpt::BrushShade>,
) {
    let (Some(ui), Some(t)) = (ui, t) else { return };
    if ui.tool != crate::ui::Tool::Terrain {
        return;
    }
    let col = Color::srgb(1.0, 0.82, 0.35);
    let ground = |x: f64, y: f64, near: f64| t.height_at(x, y, near).unwrap_or(near);
    let pt = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy([x, y, z + 3.0]));
    if let Some(lead) = &shapes.lead {
        // the ditch being led: its outline on the ground, where it will be dug, and its middle line
        let half = DITCH_HALF * ui.terrain.radius as f64;
        let line = ditch_line(&lead.line());
        if line.len() < 2 {
            return;
        }
        let n = line.len();
        let every = (n / 400).max(1);
        let idx: Vec<usize> = (0..n).step_by(every).chain(((n - 1) % every != 0).then_some(n - 1)).collect();
        let near = Near::new(&line, half * 2.0);
        // runs of points outside the ditch: an edge that falls inside it (the inner side of a bend, a leg that
        // comes back) is not drawn, so the outline is the ditch's true border
        let mut draw = |cand: Vec<(f64, f64, f64)>| {
            let mut run: Vec<Vec3> = Vec::new();
            for (x, y, z) in cand {
                if near.at(x, y).is_some_and(|(d, _)| d < half * 0.97) {
                    if run.len() >= 2 {
                        crate::sculpt::two_tone(&mut bright, &mut shade, std::mem::take(&mut run), col);
                    }
                    run.clear();
                    continue;
                }
                run.push(pt(x, y, ground(x, y, z)));
            }
            if run.len() >= 2 {
                crate::sculpt::two_tone(&mut bright, &mut shade, run, col);
            }
        };
        for off in [-1.0, 1.0] {
            draw(idx
                .iter()
                .map(|&i| {
                    let (p, q) = (line[i.saturating_sub(1)], line[(i + 1).min(n - 1)]);
                    let l = dist(p, q).max(1e-6);
                    (line[i][0] - (q[1] - p[1]) / l * half * off, line[i][1] + (q[0] - p[0]) / l * half * off, line[i][2])
                })
                .collect());
        }
        for e in [line[0], line[n - 1]] {
            draw((0..=36).map(|k| {
                let a = k as f64 / 36.0 * std::f64::consts::TAU;
                (e[0] + half * a.cos(), e[1] + half * a.sin(), e[2])
            }).collect());
        }
        let mid: Vec<Vec3> = idx.iter().map(|&i| pt(line[i][0], line[i][1], ground(line[i][0], line[i][1], line[i][2]))).collect();
        crate::sculpt::two_tone(&mut bright, &mut shade, mid, col.with_alpha(0.55));
        return;
    }
    match ui.terrain.brush {
        Brush::Ramp => {
            let half = ui.terrain.ramp_width as f64 / 2.0;
            let Some(c) = stroke.at else { return };
            let Some(a) = ui.terrain.ramp_a else {
                // where the ramp would start: its width across the cursor
                let pts: Vec<Vec3> = (0..=48)
                    .map(|k| {
                        let ang = k as f64 / 48.0 * std::f64::consts::TAU;
                        let (x, y) = (c[0] + half * ang.cos(), c[1] + half * ang.sin());
                        pt(x, y, ground(x, y, c[2]))
                    })
                    .collect();
                g.linestrip(pts, col.with_alpha(0.8));
                return;
            };
            let (dx, dy) = (c[0] - a[0], c[1] - a[1]);
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            let (nx, ny) = (-dy / len * half, dx / len * half);
            for (off, alpha) in [(-1.0, 1.0), (0.0, 0.5), (1.0, 1.0)] {
                let pts: Vec<Vec3> = (0..=32)
                    .map(|k| {
                        let f = k as f64 / 32.0;
                        pt(a[0] + dx * f + nx * off, a[1] + dy * f + ny * off, a[2] + (c[2] - a[2]) * f)
                    })
                    .collect();
                g.linestrip(pts, col.with_alpha(alpha));
            }
            for (p, z) in [(a, a[2]), (c, c[2])] {
                g.line(pt(p[0] - nx, p[1] - ny, z), pt(p[0] + nx, p[1] + ny, z), col);
            }
        }
        Brush::Stamp => {
            let Some(c) = stroke.at else { return };
            let r = ui.terrain.radius as f64;
            let h = stamp_height(r, ui.terrain.strength as f64);
            let (shape, yaw) = (ui.terrain.stamp, ui.terrain.stamp_yaw as f64);
            let at = |x: f64, y: f64| {
                let z = ground(x, y, c[2]);
                pt(x, y, z + stamp_dz(shape, yaw, r, h, x - c[0], y - c[1]))
            };
            // rings and spokes over the pressed ground; the spokes turn with the stamp
            for k in 1..=5 {
                let rr = r * k as f64 / 5.0;
                let pts: Vec<Vec3> = (0..=64)
                    .map(|j| {
                        let ang = j as f64 / 64.0 * std::f64::consts::TAU;
                        at(c[0] + rr * ang.cos(), c[1] + rr * ang.sin())
                    })
                    .collect();
                g.linestrip(pts, col.with_alpha(if k == 5 { 1.0 } else { 0.55 }));
            }
            for k in 0..12 {
                let ang = (yaw + k as f64 * 30.0).to_radians();
                let pts: Vec<Vec3> = (0..=24).map(|j| at(c[0] + r * j as f64 / 24.0 * ang.cos(), c[1] + r * j as f64 / 24.0 * ang.sin())).collect();
                g.linestrip(pts, col.with_alpha(if k == 0 { 1.0 } else { 0.4 }));
            }
        }
        _ => {}
    }
}

pub fn report(world: &World) -> serde_json::Value {
    let s = world.resource::<Shapes>();
    let lead = s.lead.as_ref().map(|l| l.pts.len());
    serde_json::json!({ "ramps": s.ramps, "stamps": s.stamps, "ditches": s.ditches, "ditch_len": s.ditch_len, "ditch_dropped": s.ditch_dropped, "moved": s.moved, "leading": lead })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_is_even_and_fades_out() {
        let (a, b) = ([0.0, 0.0, 0.0], [1000.0, 0.0, 200.0], );
        let (z, w) = ramp_at(a, b, 200.0, 500.0, 50.0).unwrap();
        assert!((z - 100.0).abs() < 1e-9 && w == 1.0);
        let (_, w) = ramp_at(a, b, 200.0, 500.0, 150.0).unwrap();
        assert!(w > 0.0 && w < 1.0);
        assert!(ramp_at(a, b, 200.0, 500.0, 300.0).is_none());
        assert!(ramp_at(a, b, 200.0, -200.0, 0.0).is_none());
        assert_eq!(ramp_at(a, b, 200.0, 1050.0, 0.0).unwrap().0, 200.0);
    }

    #[test]
    fn stamps_have_their_shapes() {
        let (r, h) = (256.0, 90.0);
        assert!((stamp_dz(Stamp::Hill, 0.0, r, h, 0.0, 0.0) - h).abs() < 1e-9);
        assert!(stamp_dz(Stamp::Pit, 0.0, r, h, 0.0, 0.0) < -h * 0.99);
        // a crater: a bowl with a raised rim, nothing at the edge
        assert!(stamp_dz(Stamp::Crater, 0.0, r, h, 0.0, 0.0) < -h * 0.7);
        assert!(stamp_dz(Stamp::Crater, 0.0, r, h, 0.78 * r, 0.0) > h * 0.25);
        // a mound has a flat top
        assert!((stamp_dz(Stamp::Mound, 0.0, r, h, 0.3 * r, 0.0) - stamp_dz(Stamp::Mound, 0.0, r, h, 0.0, 0.0)).abs() < 1e-9);
        for s in Stamp::ALL {
            assert!(stamp_dz(s, 30.0, r, h, r * 1.01, 0.0).abs() < 1e-9, "{s:?} reaches past its radius");
        }
        // a ditch runs along its axis; turned a quarter it runs across
        assert!(stamp_dz(Stamp::Ditch, 0.0, r, h, 0.5 * r, 0.0) < -h * 0.5);
        assert!(stamp_dz(Stamp::Ditch, 0.0, r, h, 0.0, 0.5 * r).abs() < 1e-9);
        assert!(stamp_dz(Stamp::Ditch, 90.0, r, h, 0.0, 0.5 * r) < -h * 0.5);
    }

    #[test]
    fn a_led_ditch_is_one_depth_everywhere() {
        let (r, h) = (256.0, 90.0);
        let depth = h * DITCH_DEPTH;
        // an L that comes back over its first leg, as a drag by hand would
        let raw: Vec<V3> = (0..=20).map(|k| [k as f64 * 50.0, 0.0, 0.0]).chain((1..=20).map(|k| [1000.0, k as f64 * 50.0, 0.0])).chain((1..=10).map(|k| [1000.0 - k as f64 * 60.0, 30.0, 0.0])).collect();
        let line = ditch_line(&raw);
        assert_eq!(line[0], raw[0]);
        assert_eq!(line[line.len() - 1], raw[raw.len() - 1]);
        let dz = |x: f64, y: f64| ditch_dz(r, h, crate::trail::nearest(&line, x, y).0);
        assert!((dz(500.0, 0.0) + depth).abs() < 1e-6);
        assert!((dz(1000.0, 600.0) + depth).abs() < 1e-6);
        let mut deepest: f64 = 0.0;
        for i in -40..=240 {
            for j in -40..=240 {
                deepest = deepest.min(dz(i as f64 * 5.0, j as f64 * 5.0));
            }
        }
        assert!(deepest >= -depth - 1e-9, "{deepest}");
        // the width across is the single stamp's
        assert!(dz(200.0, DITCH_HALF * r + 1.0) == 0.0 && dz(200.0, DITCH_HALF * r - 8.0) < 0.0);
        assert!((stamp_dz(Stamp::Ditch, 0.0, r, h, 0.0, 30.0) - ditch_dz(r, h, 30.0)).abs() < 1e-9);
    }
}
