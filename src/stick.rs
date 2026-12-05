//! «Прилипание к соседним»: a dragged box, side or corner that comes within a few pixels of a neighbour's
//! face lands exactly on it — flush against it, on its level, or on the ground. Only faces square to an
//! axis catch, so a block turned by a right angle sticks by its sides, one turned by any other angle only by
//! its top and bottom. Works in Source units; the caller turns the correction into its own coordinates.

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use bevy::prelude::*;

use crate::brushes::Brushes;

/// Pointer distance, in logical pixels, inside which a side catches a neighbour.
pub const REACH_PX: f32 = 10.0;
/// A neighbour this far off sideways still offers its levels («на одном уровне»), Source units.
const LEVEL_NEAR: f64 = 128.0;
/// How far the neighbourhood is searched around the dragged box: reach plus the level window.
const LOOK: f64 = LEVEL_NEAR + 64.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// Faces touching from opposite sides: no gap, no overlap.
    Flush,
    /// The same plane as the neighbour's face, facing the same way.
    Level,
    /// The bottom on the ground under it.
    Ground,
}

/// A face plane of a neighbour, square to `axis`.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub axis: usize,
    pub at: f64,
    /// +1 when the neighbour lies below `at` (its high side), −1 when above.
    pub out: i8,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

/// What a side caught.
#[derive(Clone, Copy, Debug)]
pub struct Catch {
    pub axis: usize,
    pub at: f64,
    pub how: How,
    /// The neighbour's box, for the cue; the moved box for the ground.
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

impl Catch {
    pub fn words(&self) -> &'static str {
        match (self.how, self.axis) {
            (How::Ground, _) => "на земле",
            (How::Flush, 2) if self.lo[2] < self.at - 1e-6 => "стоит на соседнем",
            (How::Flush, 2) => "вплотную снизу к соседнему",
            (How::Flush, _) => "вплотную к соседнему",
            (How::Level, 2) => "на одном уровне по высоте",
            (How::Level, _) => "на одном уровне с краем соседнего",
        }
    }
}

/// Face planes square to an axis of the brushes around `lo`..`hi`, grown by `LOOK`, but not of `skip`.
pub fn around(b: &Brushes, lo: [f64; 3], hi: [f64; 3], skip: &HashSet<u64>) -> Vec<Plane> {
    let t0 = std::time::Instant::now();
    let (glo, ghi) = (lo.map(|v| v - LOOK), hi.map(|v| v + LOOK));
    let mut out = Vec::new();
    let ids = b.in_columns(glo, ghi);
    let looked = ids.len();
    for id in ids {
        if skip.contains(&id) || !b.pickable(id) {
            continue;
        }
        let Some(i) = b.info.get(&id) else { continue };
        let g = &i.geo;
        if g.tools || i.huge() || (0..3).any(|k| g.hi[k] < glo[k] || g.lo[k] > ghi[k]) {
            continue;
        }
        for (n, d) in &g.planes {
            for k in 0..3 {
                // a face tilted even a little is no use: far from the origin its offset is not its place
                if n[k].abs() > 1.0 - 1e-9 {
                    let s = n[k].signum();
                    out.push(Plane { axis: k, at: d * s, out: s as i8, lo: g.lo, hi: g.hi });
                }
            }
        }
    }
    *COST.lock().unwrap() = (t0.elapsed().as_secs_f64() * 1000.0, looked, out.len());
    out
}

/// The last neighbourhood lookup: milliseconds, brushes looked at, planes found.
static COST: Mutex<(f64, usize, usize)> = Mutex::new((0.0, 0, 0));

/// Gap between two ranges along an axis, 0 when they meet.
fn gap(a0: f64, a1: f64, b0: f64, b1: f64) -> f64 {
    (b0 - a1).max(a0 - b1).max(0.0)
}

/// The nearest catch for the sides of `lo`..`hi` that move: `sides[k]` says which of the low and high side
/// along axis k move (both for a carried box, one for a pulled side). `ground` is the ground height under
/// the box, for its bottom. Returns per axis the correction to add and what it caught; with both sides
/// moving the box keeps its size.
pub fn snap(planes: &[Plane], lo: [f64; 3], hi: [f64; 3], sides: [[bool; 2]; 3], reach: f64, ground: Option<f64>) -> ([f64; 3], Vec<Catch>) {
    let mut by = [0.0; 3];
    let mut caught = Vec::new();
    for k in 0..3 {
        let mut best: Option<(f64, Catch, f64)> = None;
        let offer = |d: f64, face: f64, c: Catch, best: &mut Option<(f64, Catch, f64)>| {
            // touching wins over lining up with something further off: a wall 6 units away beats a level line
            // through the pointer from a block across the room
            let score = d.abs() + if c.how == How::Level { 1e6 } else { 0.0 };
            if d.abs() <= reach && best.is_none_or(|(s, _, _)| score < s) {
                *best = Some((score, c, face));
            }
        };
        for (s, on) in sides[k].iter().enumerate() {
            if !on {
                continue;
            }
            let face = if s == 0 { lo[k] } else { hi[k] };
            for p in planes.iter().filter(|p| p.axis == k) {
                let d = p.at - face;
                if d.abs() > reach {
                    continue;
                }
                // the low side meets a neighbour's high side flush; the same side means one level
                let flush = (s == 0 && p.out > 0) || (s == 1 && p.out < 0);
                let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                let near = |m: usize| gap(lo[m], hi[m], p.lo[m], p.hi[m]);
                // contact only where the two sides really overlap; a neighbour just past the edge lines up
                let over = |m: usize| hi[m].min(p.hi[m]) - lo[m].max(p.lo[m]) > 1e-6;
                let touch = flush && lo != hi && over(a) && over(b);
                if touch || (near(a) <= LEVEL_NEAR && near(b) <= LEVEL_NEAR) {
                    let how = if touch { How::Flush } else { How::Level };
                    offer(d, face, Catch { axis: k, at: p.at, how, lo: p.lo, hi: p.hi }, &mut best);
                }
            }
            if k == 2 && s == 0 {
                if let Some(z) = ground {
                    offer(z - face, face, Catch { axis: 2, at: z, how: How::Ground, lo, hi }, &mut best);
                }
            }
        }
        if let Some((_, c, face)) = best {
            by[k] = c.at - face;
            caught.push(c);
        }
    }
    (by, caught)
}

/// Source units one `REACH_PX` stands for at `at` (Bevy) from the main camera; None off screen.
pub fn reach_at(cam: &Camera, gt: &GlobalTransform, at: Vec3) -> Option<f64> {
    let side = gt.right() * 64.0;
    let (a, b) = (cam.world_to_viewport(gt, at).ok()?, cam.world_to_viewport(gt, at + side).ok()?);
    let px = a.distance(b);
    (px > 0.01).then(|| (REACH_PX * 64.0 / px).clamp(0.25, 96.0) as f64)
}

/// Units per `REACH_PX` at a Bevy point, from the main camera of the world.
pub fn reach_in(world: &World, at: Vec3) -> Option<f64> {
    let mut q = world.try_query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>()?;
    let (c, g) = q.single(world).ok()?;
    reach_at(c, g, at)
}

/// On unless switched off in the settings; Ctrl held turns it off for the drag.
pub fn on(world: &World, ctrl: bool) -> bool {
    !ctrl && world.get_resource::<crate::settings::Settings>().is_none_or(|s| s.stick)
}

/// Something new being put down, its box `lo`..`hi` (Bevy) where the pointer is: the move from where the
/// step put it, `free` behind the pointer, that lays it against a neighbour along the ground; zero when
/// nothing is near. Shows the cue either way.
pub fn ground_axes(world: &World, ctrl: bool, lo: Vec3, hi: Vec3, free: Vec3, at: Vec3) -> Vec3 {
    let Some(reach) = on(world, ctrl).then(|| reach_in(world, at)).flatten() else {
        clear();
        return Vec3::ZERO;
    };
    let (a, b) = (crate::scene::to_source(lo), crate::scene::to_source(hi));
    let slo = [0, 1, 2].map(|k| a[k].min(b[k]) as f64);
    let shi = [0, 1, 2].map(|k| a[k].max(b[k]) as f64);
    let fs = crate::scene::to_source(free).map(|v| v as f64);
    let planes = around(world.resource::<Brushes>(), slo, shi, &HashSet::new());
    let (by, caught) = snap(&planes, slo, shi, [[true; 2], [true; 2], [false; 2]], reach, None);
    let mv = [0, 1, 2].map(|k| if caught.iter().any(|c| c.axis == k) { fs[k] + by[k] } else { 0.0 });
    show(caught, [0, 1, 2].map(|k| slo[k] - fs[k] + mv[k]), [0, 1, 2].map(|k| shi[k] - fs[k] + mv[k]));
    Vec3::new(mv[0] as f32, 0.0, -mv[1] as f32)
}

// ------------------------------------------------------------------------------------------------- cue

/// What the drag in progress caught, for the cue: the neighbours' faces, the moved face and the words.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub catches: Vec<Catch>,
    /// The moved box after the catch, Source.
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub frame: u64,
}

static FRAME: AtomicU64 = AtomicU64::new(0);
static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Sets the cue for this frame; a drag that caught nothing passes an empty list.
pub fn show(catches: Vec<Catch>, lo: [f64; 3], hi: [f64; 3]) {
    let frame = FRAME.load(Ordering::Relaxed);
    *SHOWN.lock().unwrap() = (!catches.is_empty()).then_some(Shown { catches, lo, hi, frame });
}

pub fn clear() {
    *SHOWN.lock().unwrap() = None;
}

static MOVE: Mutex<Option<[f64; 3]>> = Mutex::new(None);

/// The exact move of blocks carried onto a neighbour, Source; the drop takes it instead of rounding.
pub fn set_move(v: Option<[f64; 3]>) {
    *MOVE.lock().unwrap() = v;
}

pub fn take_move() -> Option<[f64; 3]> {
    MOVE.lock().unwrap().take()
}

/// The cue set this frame or the one before: a drag sets it every frame it runs.
pub fn current() -> Option<Shown> {
    let now = FRAME.load(Ordering::Relaxed);
    SHOWN.lock().unwrap().clone().filter(|s| s.frame + 2 >= now)
}

/// The words of the cue, joined.
pub fn words(s: &Shown) -> String {
    let mut w: Vec<&str> = Vec::new();
    for c in &s.catches {
        if !w.contains(&c.words()) {
            w.push(c.words());
        }
    }
    w.join(" · ")
}

/// Counts frames and draws the cue: the caught face of the neighbour and the moved face on it.
pub fn draw(gizmos: &mut Gizmos) {
    FRAME.fetch_add(1, Ordering::Relaxed);
    let Some(s) = current() else { return };
    let hit = Color::srgb(0.3, 0.95, 1.0);
    let at = |p: [f64; 3]| Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
    for c in &s.catches {
        let k = c.axis;
        let (a, b) = ((k + 1) % 3, (k + 2) % 3);
        let rect = |lo: [f64; 3], hi: [f64; 3]| {
            [(lo[a], lo[b]), (hi[a], lo[b]), (hi[a], hi[b]), (lo[a], hi[b])].map(|(u, v)| {
                let mut p = [0.0; 3];
                p[k] = c.at;
                p[a] = u;
                p[b] = v;
                at(p)
            })
        };
        let theirs = if c.how == How::Ground { rect(s.lo, s.hi) } else { rect(c.lo, c.hi) };
        let mine = rect(s.lo, s.hi);
        for i in 0..4 {
            gizmos.line(theirs[i], theirs[(i + 1) % 4], hit);
            gizmos.line(mine[i], mine[(i + 1) % 4], hit);
        }
        // a guide line along the shared plane, through both
        let (m, t) = (mine.iter().sum::<Vec3>() / 4.0, theirs.iter().sum::<Vec3>() / 4.0);
        if m.distance(t) > 1.0 {
            gizmos.line(m, t, hit);
        }
    }
}

/// The words next to the pointer while something is caught.
pub fn paint(ctx: &bevy_egui::egui::Context) {
    use bevy_egui::egui;
    let (Some(s), Some(p)) = (current(), ctx.input(|i| i.pointer.hover_pos())) else { return };
    let text = words(&s);
    egui::Area::new(egui::Id::new("stick_cue")).order(egui::Order::Foreground).interactable(false).fixed_pos(p + egui::vec2(16.0, -40.0)).constrain_to(crate::ui::theme::work_rect()).show(ctx, |ui| {
        egui::Frame::new().fill(egui::Color32::from_rgba_unmultiplied(10, 40, 48, 230)).corner_radius(4.0).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(egui::Color32::from_rgb(120, 240, 255)));
        });
    });
    crate::ui::theme::mark(ctx, "stick:cue", egui::Rect::from_min_size(p + egui::vec2(16.0, -40.0), egui::vec2(10.0, 10.0)));
}

/// The cue for the control port's `ui`.
pub fn report() -> serde_json::Value {
    let (ms, looked, planes) = *COST.lock().unwrap();
    let cost = serde_json::json!({"ms": ms, "brushes": looked, "planes": planes});
    match current() {
        Some(s) => serde_json::json!({
            "words": words(&s),
            "catches": s.catches.iter().map(|c| serde_json::json!({"axis": c.axis, "at": c.at, "how": format!("{:?}", c.how)})).collect::<Vec<_>>(),
            "lo": s.lo, "hi": s.hi, "cost": cost,
        }),
        None => serde_json::json!({"cost": cost}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxp(lo: [f64; 3], hi: [f64; 3]) -> Vec<Plane> {
        let mut v = Vec::new();
        for k in 0..3 {
            v.push(Plane { axis: k, at: lo[k], out: -1, lo, hi });
            v.push(Plane { axis: k, at: hi[k], out: 1, lo, hi });
        }
        v
    }

    const BOTH: [[bool; 2]; 3] = [[true, true], [true, true], [false, false]];

    #[test]
    fn a_carried_block_lands_flush_on_a_wall_off_the_grid() {
        // the wall's face at 100.37: the block's right side 3 units short of it catches, no gap and no overlap
        let wall = boxp([100.37, -200.0, 0.0], [116.0, 200.0, 128.0]);
        let (by, c) = snap(&wall, [0.0, 0.0, 0.0], [97.0, 64.0, 64.0], BOTH, 8.0, None);
        assert!((97.0 + by[0] - 100.37).abs() < 1e-9 && c[0].how == How::Flush, "{by:?} {c:?}");
        assert_eq!(by[1], 0.0);
    }

    #[test]
    fn out_of_reach_or_off_to_the_side_nothing_catches() {
        let wall = boxp([110.0, -200.0, 0.0], [116.0, 200.0, 128.0]);
        assert!(snap(&wall, [0.0; 3], [97.0, 64.0, 64.0], BOTH, 8.0, None).1.is_empty());
        // a block far along the wall is not against it
        let far = boxp([100.0, 900.0, 0.0], [116.0, 1000.0, 128.0]);
        let (by, c) = snap(&far, [0.0; 3], [97.0, 64.0, 64.0], BOTH, 8.0, None);
        assert!(c.iter().all(|c| c.how != How::Flush) && by[0] == 0.0, "{c:?}");
    }

    #[test]
    fn a_side_lines_up_with_a_neighbours_side_nearby() {
        // the neighbour 40 units behind, its left side at x = 3: the block's left side at 0 lines up
        let n = boxp([3.0, 104.0, 0.0], [60.0, 160.0, 64.0]);
        let (by, c) = snap(&n, [0.0; 3], [50.0, 64.0, 64.0], BOTH, 4.0, None);
        assert_eq!(by[0], 3.0);
        assert_eq!(c[0].how, How::Level);
    }

    #[test]
    fn a_pulled_top_stops_level_with_the_neighbours_top() {
        let n = boxp([64.0, 0.0, 0.0], [128.0, 64.0, 96.5]);
        let (by, c) = snap(&n, [0.0; 3], [64.0, 64.0, 93.0], [[false; 2], [false; 2], [false, true]], 6.0, None);
        assert_eq!(by[2], 3.5);
        assert_eq!(c[0].how, How::Level);
    }

    #[test]
    fn the_bottom_goes_onto_the_ground_or_onto_a_top() {
        let up = [[false; 2], [false; 2], [true, true]];
        let (by, c) = snap(&[], [0.0, 0.0, 5.0], [64.0, 64.0, 69.0], up, 8.0, Some(1.25));
        assert_eq!(by[2], -3.75);
        assert_eq!(c[0].how, How::Ground);
        let crate_ = boxp([0.0, 0.0, -40.0], [64.0, 64.0, 2.0]);
        let (by, c) = snap(&crate_, [0.0, 0.0, 5.0], [64.0, 64.0, 69.0], up, 8.0, Some(1.25));
        assert_eq!((by[2], c[0].how), (-3.0, How::Flush));
        assert_eq!(c[0].words(), "стоит на соседнем");
    }

    #[test]
    fn touching_wins_over_a_level_line_nearer_the_pointer() {
        let wall = boxp([100.0, -200.0, 0.0], [116.0, 200.0, 128.0]);
        let far = boxp([-50.0, 150.0, 0.0], [94.5, 200.0, 64.0]);
        let (by, c) = snap(&[wall, far].concat(), [0.0; 3], [94.0, 64.0, 64.0], BOTH, 8.0, None);
        assert_eq!((by[0], c[0].how), (6.0, How::Flush));
    }

    #[test]
    fn a_corner_takes_a_neighbours_level() {
        let n = boxp([100.0, 0.0, 0.0], [200.0, 64.0, 77.0]);
        let (by, c) = snap(&n, [64.0, 0.0, 74.0], [64.0, 0.0, 74.0], [[false; 2], [false; 2], [true, true]], 4.0, None);
        assert_eq!(by[2], 3.0);
        assert_eq!(c[0].how, How::Level);
    }
}
