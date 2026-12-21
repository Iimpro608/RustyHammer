//! Flat-view arithmetic kept apart from drawing: the views' axes, the outline and edges of a block as a view
//! sees it, the frame's handles, resizing and turning by the step, the box a drag draws, and the split of the
//! work area between the 3D view and the flat ones.

use bevy::math::{UVec2, Vec2};
use bevy_egui::egui::{Pos2, Rect, pos2};

pub type P2 = [f32; 2];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Axis {
    Top,
    Front,
    Side,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::Top, Axis::Front, Axis::Side];

    pub fn title(self) -> &'static str {
        match self {
            Axis::Top => "2D: сверху",
            Axis::Front => "2D: спереди",
            Axis::Side => "2D: сбоку",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Axis::Top => "top",
            Axis::Front => "front",
            Axis::Side => "side",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    /// Map axis of the view's across and up, and the one it looks along.
    pub fn axes(self) -> (usize, usize, usize) {
        match self {
            Axis::Top => (0, 1, 2),
            Axis::Front => (0, 2, 1),
            Axis::Side => (1, 2, 0),
        }
    }

    /// Source point to the view's (across, up).
    pub fn flat(self, s: [f32; 3]) -> (f32, f32) {
        let (h, v, _) = self.axes();
        (s[h], s[v])
    }

    pub fn flat64(self, s: [f64; 3]) -> P2 {
        let (h, v, _) = self.axes();
        [s[h] as f32, s[v] as f32]
    }

    /// The coordinate the view looks along.
    pub fn depth(self, s: [f32; 3]) -> f32 {
        s[self.axes().2]
    }

    pub fn lift(self, h: f32, v: f32) -> [f32; 3] {
        self.lift3(h as f64, v as f64, 0.0).map(|x| x as f32)
    }

    /// The map point at (across, up) and `d` along the view.
    pub fn lift3(self, h: f64, v: f64, d: f64) -> [f64; 3] {
        let (a, b, c) = self.axes();
        let mut p = [0.0; 3];
        p[a] = h;
        p[b] = v;
        p[c] = d;
        p
    }

    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Axis::Top => ("x", "y"),
            Axis::Front => ("x", "z"),
            Axis::Side => ("y", "z"),
        }
    }

    /// The direction out of the screen toward the viewer: a turn about it by a positive angle goes
    /// counter-clockwise on the screen.
    pub fn toward_viewer(self) -> [f64; 3] {
        let (h, v, _) = self.axes();
        let (mut a, mut b) = ([0.0; 3], [0.0; 3]);
        a[h] = 1.0;
        b[v] = 1.0;
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }
}

/// A block as a flat view sees it, in map units of the view's plane.
#[derive(Clone, Default, Debug)]
pub struct Flat {
    /// The outline round it, counter-clockwise.
    pub hull: Vec<P2>,
    /// Every edge once; edges seen end-on are left out.
    pub segs: Vec<[P2; 2]>,
    /// Its corners as they fall on the view, each once.
    pub dots: Vec<P2>,
}

fn d3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Every edge of the convex solid the planes bound (outward normal, distance), each once.
pub fn solid_edges(planes: &[([f64; 3], f64)], lo: [f64; 3], hi: [f64; 3]) -> Vec<[[f64; 3]; 2]> {
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let size = (0..3).map(|k| hi[k] - lo[k]).fold(1.0, f64::max) * 2.0 + 16.0;
    let mut out: Vec<[[f64; 3]; 2]> = Vec::new();
    for f in crate::build::geom::hull_faces(planes, c, size) {
        for i in 0..f.len() {
            let (a, b) = (f[i], f[(i + 1) % f.len()]);
            if d3(a, b) < 1e-3 {
                continue;
            }
            if !out.iter().any(|e| (d3(e[0], a) < 1e-3 && d3(e[1], b) < 1e-3) || (d3(e[0], b) < 1e-3 && d3(e[1], a) < 1e-3)) {
                out.push([a, b]);
            }
        }
    }
    out
}

fn near2(a: P2, b: P2) -> bool {
    (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01
}

/// The edges as `a` sees them.
pub fn flatten(a: Axis, edges: &[[[f64; 3]; 2]]) -> Flat {
    let mut f = Flat::default();
    for e in edges {
        let (p, q) = (a.flat64(e[0]), a.flat64(e[1]));
        for x in [p, q] {
            if !f.dots.iter().any(|d| near2(*d, x)) {
                f.dots.push(x);
            }
        }
        if near2(p, q) || f.segs.iter().any(|s| (near2(s[0], p) && near2(s[1], q)) || (near2(s[0], q) && near2(s[1], p))) {
            continue;
        }
        f.segs.push([p, q]);
    }
    f.hull = convex_hull(&f.dots);
    f
}

fn cross(o: P2, a: P2, b: P2) -> f32 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Counter-clockwise outline round the points, without repeats.
pub fn convex_hull(pts: &[P2]) -> Vec<P2> {
    let mut p: Vec<P2> = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| near2(*a, *b));
    if p.len() < 3 {
        return p;
    }
    let mut lower: Vec<P2> = Vec::new();
    for &x in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], x) <= 0.0 {
            lower.pop();
        }
        lower.push(x);
    }
    let mut upper: Vec<P2> = Vec::new();
    for &x in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], x) <= 0.0 {
            upper.pop();
        }
        upper.push(x);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Inside or on a counter-clockwise outline.
pub fn inside(hull: &[P2], p: P2) -> bool {
    hull.len() >= 3 && (0..hull.len()).all(|i| cross(hull[i], hull[(i + 1) % hull.len()], p) >= -1e-3)
}

/// A handle of the selection's frame: -1, 0 or 1 across and up (up is the view's up, not the screen's).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Grip {
    pub x: i8,
    pub y: i8,
}

impl Grip {
    pub const ALL: [Grip; 8] = [
        Grip { x: -1, y: 1 },
        Grip { x: 0, y: 1 },
        Grip { x: 1, y: 1 },
        Grip { x: 1, y: 0 },
        Grip { x: 1, y: -1 },
        Grip { x: 0, y: -1 },
        Grip { x: -1, y: -1 },
        Grip { x: -1, y: 0 },
    ];

    pub fn code(self) -> &'static str {
        match (self.x, self.y) {
            (-1, 1) => "nw",
            (0, 1) => "n",
            (1, 1) => "ne",
            (1, 0) => "e",
            (1, -1) => "se",
            (0, -1) => "s",
            (-1, -1) => "sw",
            _ => "w",
        }
    }

    pub fn corner(self) -> bool {
        self.x != 0 && self.y != 0
    }

    /// Where it sits on the frame drawn as `r` (screen, y down).
    pub fn at(self, r: Rect) -> Pos2 {
        let x = match self.x {
            -1 => r.left(),
            0 => r.center().x,
            _ => r.right(),
        };
        let y = match self.y {
            1 => r.top(),
            0 => r.center().y,
            _ => r.bottom(),
        };
        pos2(x, y)
    }

    /// The point of the frame `lo`..`hi` (view plane) it pulls.
    pub fn point(self, lo: P2, hi: P2) -> P2 {
        let pick = |g: i8, l: f32, h: f32| match g {
            -1 => l,
            0 => (l + h) / 2.0,
            _ => h,
        };
        [pick(self.x, lo[0], hi[0]), pick(self.y, lo[1], hi[1])]
    }
}

/// The handle within `reach` of `p` on a frame drawn as `r`: a corner before a side, and no side handles on a
/// frame too small to tell them from the corners.
pub fn grip_under(r: Rect, p: Pos2, reach: f32) -> Option<Grip> {
    let sides = r.width() >= reach * 3.0 && r.height() >= reach * 3.0;
    let mut best: Option<(f32, Grip)> = None;
    for g in Grip::ALL {
        if !g.corner() && !sides {
            continue;
        }
        let d = g.at(r).distance(p);
        let rank = if g.corner() { d - 0.5 } else { d };
        if d <= reach && best.is_none_or(|b| rank < b.0) {
            best = Some((rank, g));
        }
    }
    best.map(|b| b.1)
}

/// The frame `lo`..`hi` with handle `g` pulled to `to`: each side it moves goes by whole steps from where it was
/// (a block off the grid keeps its offset), and stays at least a unit off the opposite side. True when a side had to be held there.
pub fn pull(lo: P2, hi: P2, g: Grip, to: P2, step: f32) -> (P2, P2, bool) {
    let (mut lo, mut hi) = (lo, hi);
    let mut held = false;
    let step = step.max(1.0);
    for (k, gk) in [g.x, g.y].into_iter().enumerate() {
        let orig = if gk > 0 { hi[k] } else { lo[k] };
        let want = orig + ((to[k] - orig) / step).round() * step;
        if gk > 0 {
            if want < lo[k] + 1.0 {
                hi[k] = lo[k] + 1.0;
                held = true;
            } else {
                hi[k] = want;
            }
        } else if gk < 0 {
            if want > hi[k] - 1.0 {
                lo[k] = hi[k] - 1.0;
                held = true;
            } else {
                lo[k] = want;
            }
        }
    }
    (lo, hi, held)
}

/// A point of the frame `lo`..`hi` carried along as the frame becomes `nlo`..`nhi`.
pub fn refit(p: P2, lo: P2, hi: P2, nlo: P2, nhi: P2) -> P2 {
    let f = |k: usize| {
        let w = hi[k] - lo[k];
        if w.abs() < 1e-6 { p[k] + (nlo[k] - lo[k]) } else { nlo[k] + (p[k] - lo[k]) / w * (nhi[k] - nlo[k]) }
    };
    [f(0), f(1)]
}

/// The direction from `c` to `p`, degrees counter-clockwise from across.
pub fn angle(c: P2, p: P2) -> f32 {
    (p[1] - c[1]).atan2(p[0] - c[0]).to_degrees()
}

/// A turn by whole steps, between -180 and 180.
pub fn snap_angle(deg: f32, step: f32) -> f32 {
    let d = if step > 0.0 { (deg / step).round() * step } else { deg };
    let d = if d > 180.0 || d <= -180.0 { (d + 180.0).rem_euclid(360.0) - 180.0 } else { d };
    if d == -180.0 { 180.0 } else { d + 0.0 }
}

pub fn turn(p: P2, c: P2, deg: f32) -> P2 {
    let (s, co) = deg.to_radians().sin_cos();
    let (x, y) = (p[0] - c[0], p[1] - c[1]);
    [c[0] + x * co - y * s, c[1] + x * s + y * co]
}

/// The turn by `deg` about the unit `axis` through `pivot`, as rows and an offset: p' = r·p + t. Quarter turns
/// come out exact.
pub fn turn_about(axis: [f64; 3], deg: f64, pivot: [f64; 3]) -> ([[f64; 3]; 3], [f64; 3]) {
    let q = deg / 90.0;
    let (c, s) = if (q - q.round()).abs() < 1e-9 {
        match (q.round() as i64).rem_euclid(4) {
            0 => (1.0, 0.0),
            1 => (0.0, 1.0),
            2 => (-1.0, 0.0),
            _ => (0.0, -1.0),
        }
    } else {
        let a = deg.to_radians();
        (a.cos(), a.sin())
    };
    let [x, y, z] = axis;
    let t = 1.0 - c;
    let r = [
        [c + x * x * t, x * y * t - z * s, x * z * t + y * s],
        [y * x * t + z * s, c + y * y * t, y * z * t - x * s],
        [z * x * t - y * s, z * y * t + x * s, c + z * z * t],
    ];
    let rp = [0, 1, 2].map(|i| r[i][0] * pivot[0] + r[i][1] * pivot[1] + r[i][2] * pivot[2]);
    (r.map(|row| row.map(|v| v + 0.0)), [pivot[0] - rp[0], pivot[1] - rp[1], pivot[2] - rp[2]])
}

/// The block a drag from `p0` to `p1` draws in view `a`: both corners on the step, `depth` along the view.
/// None while a side is still under a step.
pub fn drawn_box(a: Axis, p0: P2, p1: P2, step: f32, depth: (f64, f64)) -> Option<([f64; 3], [f64; 3])> {
    let step = step.max(1.0) as f64;
    let s = |v: f32| ((v as f64) / step).round() * step;
    let (x0, x1) = (s(p0[0].min(p1[0])), s(p0[0].max(p1[0])));
    let (y0, y1) = (s(p0[1].min(p1[1])), s(p0[1].max(p1[1])));
    if x1 - x0 < 1.0 || y1 - y0 < 1.0 || depth.1 - depth.0 < 1.0 {
        return None;
    }
    let (l, h) = (a.lift3(x0, y0, depth.0), a.lift3(x1, y1, depth.1));
    Some(([l[0].min(h[0]), l[1].min(h[1]), l[2].min(h[2])], [l[0].max(h[0]), l[1].max(h[1]), l[2].max(h[2])]))
}

/// A length for the size labels: units with the real size beside.
pub fn size_words(units: f64) -> String {
    crate::editor::step_words(units.abs().round() as f32)
}

/// The drawn grid at `scale` points per unit: the snapping step doubled until lines are at least `min_px`
/// apart, and the spacing of the bold lines.
pub fn grid_lines(step: f32, scale: f32, min_px: f32) -> (f32, f32) {
    let mut s = step.max(1.0);
    while s * scale < min_px {
        s *= 2.0;
    }
    (s, s * 8.0)
}

/// How the work area is shared between the 3D view and the flat ones.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Only3d,
    Top,
    Four,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Only3d, Layout::Top, Layout::Four];

    pub fn code(self) -> &'static str {
        match self {
            Layout::Only3d => "3d",
            Layout::Top => "top",
            Layout::Four => "four",
        }
    }

    pub fn parse(s: &str) -> Layout {
        Layout::ALL.into_iter().find(|l| l.code() == s).unwrap_or(Layout::Only3d)
    }

    pub fn label(self) -> &'static str {
        match self {
            Layout::Only3d => "Только 3D",
            Layout::Top => "3D и вид сверху",
            Layout::Four => "Четыре вида",
        }
    }

    /// The flat views it docks.
    pub fn docked(self) -> &'static [Axis] {
        match self {
            Layout::Only3d => &[],
            Layout::Top => &[Axis::Top],
            Layout::Four => &[Axis::Top, Axis::Front, Axis::Side],
        }
    }
}

/// Least room the 3D view and a docked flat view keep, points.
pub const MIN_3D: [f32; 2] = [280.0, 200.0];
pub const MIN_FLAT: [f32; 2] = [220.0, 160.0];

/// The width of the flat views' column and the height of the lower row, as asked, kept so each view in `area`
/// (what the side panels leave) has its room.
pub fn dock_sizes(area: Vec2, w: f32, h: f32) -> (f32, f32) {
    // the 3D view stays the main one: at least two fifths of the area each way
    // in a cramped area the floor gives way too, so the 3D view is never pushed out
    let w = w.min(area.x - MIN_3D[0].max(area.x * 0.4)).max(MIN_FLAT[0].min(area.x * 0.5)).max(0.0);
    let h = h.min(area.y - MIN_3D[1].max(area.y * 0.4)).max(MIN_FLAT[1].min(area.y * 0.5)).max(0.0);
    (w.round(), h.round())
}

/// The cells of `area` in a layout: the 3D view, then the docked views in [`Layout::docked`] order.
#[cfg(test)]
pub fn cells(area: Rect, l: Layout, w: f32, h: f32) -> Vec<Rect> {
    let (w, h) = dock_sizes(Vec2::new(area.width(), area.height()), w, h);
    let col = area.right() - w;
    let row = area.bottom() - h;
    match l {
        Layout::Only3d => vec![area],
        Layout::Top => vec![Rect::from_min_max(area.min, pos2(col, area.bottom())), Rect::from_min_max(pos2(col, area.top()), area.max)],
        Layout::Four => vec![
            Rect::from_min_max(area.min, pos2(col, row)),
            Rect::from_min_max(pos2(col, area.top()), pos2(area.right(), row)),
            Rect::from_min_max(pos2(area.left(), row), pos2(col, area.bottom())),
            Rect::from_min_max(pos2(col, row), area.max),
        ],
    }
}

/// The camera's sub-view that makes `view` (window pixels) the whole lens: its middle and its height of view
/// are the view's, while the camera still covers the window `win`. None for a view too small to matter.
pub fn lens(win: Vec2, view: Rect) -> Option<(UVec2, Vec2, UVec2)> {
    if view.width() < 8.0 || view.height() < 8.0 || win.x < 8.0 || win.y < 8.0 {
        return None;
    }
    // sizes are whole numbers: four to the pixel keeps the rounding under a quarter pixel
    const K: f32 = 4.0;
    let full = UVec2::new((view.width() * K).round() as u32, (view.height() * K).round() as u32);
    let size = UVec2::new((win.x * K).round() as u32, (win.y * K).round() as u32);
    Some((full, Vec2::new(-view.min.x * K, -view.min.y * K), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], f64)> {
        vec![
            ([-1.0, 0.0, 0.0], -lo[0]),
            ([1.0, 0.0, 0.0], hi[0]),
            ([0.0, -1.0, 0.0], -lo[1]),
            ([0.0, 1.0, 0.0], hi[1]),
            ([0.0, 0.0, -1.0], -lo[2]),
            ([0.0, 0.0, 1.0], hi[2]),
        ]
    }

    #[test]
    fn a_box_has_twelve_edges_and_four_from_above() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [64.0, 32.0, 128.0]);
        let e = solid_edges(&cube(lo, hi), lo, hi);
        assert_eq!(e.len(), 12);
        let f = flatten(Axis::Top, &e);
        assert_eq!(f.segs.len(), 4, "upright edges are end-on, top and bottom fall together");
        assert_eq!(f.hull.len(), 4);
        assert!(inside(&f.hull, [10.0, 10.0]) && !inside(&f.hull, [70.0, 10.0]));
        let s = flatten(Axis::Side, &e);
        assert!(s.hull.iter().all(|p| p[0] >= 0.0 && p[0] <= 32.0 && p[1] >= 0.0 && p[1] <= 128.0));
    }

    #[test]
    fn a_turned_block_shows_its_slant_and_a_wedge_its_slope() {
        // a 64-square block turned 45°: from above a diamond, not its box
        let h = 32.0 * 2f64.sqrt();
        let n = std::f64::consts::FRAC_1_SQRT_2;
        let planes = vec![([n, n, 0.0], 32.0), ([-n, -n, 0.0], 32.0), ([n, -n, 0.0], 32.0), ([-n, n, 0.0], 32.0), ([0.0, 0.0, 1.0], 64.0), ([0.0, 0.0, -1.0], 0.0)];
        let f = flatten(Axis::Top, &solid_edges(&planes, [-h, -h, 0.0], [h, h, 64.0]));
        assert_eq!(f.hull.len(), 4);
        assert!(f.hull.iter().any(|p| p[0].abs() < 0.1 && (p[1] - h as f32).abs() < 0.1), "{:?}", f.hull);
        assert!(!inside(&f.hull, [h as f32 - 2.0, h as f32 - 2.0]), "the box's corner is outside the diamond");
        // a wedge rising along +x: from the front a triangle
        let s = std::f64::consts::FRAC_1_SQRT_2;
        let wedge = vec![([-1.0, 0.0, 0.0], 0.0), ([0.0, -1.0, 0.0], 0.0), ([0.0, 1.0, 0.0], 64.0), ([0.0, 0.0, -1.0], 0.0), ([-s, 0.0, s], 0.0), ([1.0, 0.0, 0.0], 64.0)];
        let f = flatten(Axis::Front, &solid_edges(&wedge, [0.0; 3], [64.0, 64.0, 64.0]));
        assert_eq!(f.hull.len(), 3, "{:?}", f.hull);
    }

    #[test]
    fn handles_are_found_corners_first() {
        let r = Rect::from_min_max(pos2(100.0, 100.0), pos2(200.0, 160.0));
        assert_eq!(grip_under(r, pos2(101.0, 99.0), 8.0), Some(Grip { x: -1, y: 1 }));
        assert_eq!(grip_under(r, pos2(150.0, 161.0), 8.0), Some(Grip { x: 0, y: -1 }));
        assert_eq!(grip_under(r, pos2(203.0, 130.0), 8.0), Some(Grip { x: 1, y: 0 }));
        assert_eq!(grip_under(r, pos2(150.0, 130.0), 8.0), None);
        // too small for side handles: the corners only
        let small = Rect::from_min_max(pos2(0.0, 0.0), pos2(14.0, 14.0));
        assert!(grip_under(small, pos2(7.0, 0.0), 8.0).is_some_and(|g| g.corner()));
        assert_eq!(Grip { x: 1, y: 1 }.at(r), pos2(200.0, 100.0));
        assert_eq!(Grip { x: 1, y: 1 }.point([0.0, 0.0], [64.0, 32.0]), [64.0, 32.0]);
    }

    #[test]
    fn pulling_goes_by_the_step_and_keeps_a_unit() {
        let (lo, hi) = ([0.0, 0.0], [64.0, 64.0]);
        assert_eq!(pull(lo, hi, Grip { x: 1, y: 0 }, [101.0, 500.0], 16.0), ([0.0, 0.0], [96.0, 64.0], false));
        assert_eq!(pull(lo, hi, Grip { x: -1, y: 1 }, [-20.0, 90.0], 16.0), ([-16.0, 0.0], [64.0, 96.0], false));
        // past the opposite side the block is held a unit thick
        assert_eq!(pull(lo, hi, Grip { x: 1, y: 0 }, [-50.0, 0.0], 16.0), ([0.0, 0.0], [1.0, 64.0], true));
        assert_eq!(pull(lo, hi, Grip { x: 0, y: -1 }, [0.0, 70.0], 16.0), ([0.0, 63.0], [64.0, 64.0], true));
        // off the grid: a small block grows by a step, and a corner moved along x leaves y where it was
        assert_eq!(pull([3.0, 3.0], [7.0, 7.0], Grip { x: 1, y: 0 }, [16.0, 5.0], 16.0), ([3.0, 3.0], [23.0, 7.0], false));
        assert_eq!(pull([0.0, 0.0], [67.0, 67.0], Grip { x: 1, y: 1 }, [100.0, 68.0], 16.0), ([0.0, 0.0], [99.0, 67.0], false));
        // a stretched frame carries its points along
        assert_eq!(refit([32.0, 64.0], lo, hi, [0.0, 0.0], [128.0, 64.0]), [64.0, 64.0]);
    }

    #[test]
    fn turning_snaps_and_quarter_turns_are_exact() {
        assert_eq!(snap_angle(22.0, 15.0), 15.0);
        assert_eq!(snap_angle(-97.0, 45.0), -90.0);
        assert_eq!(snap_angle(185.0, 5.0), -175.0);
        assert_eq!(snap_angle(179.0, 90.0), 180.0);
        assert_eq!(snap_angle(12.3, 0.0), 12.3);
        assert!((angle([0.0, 0.0], [0.0, 5.0]) - 90.0).abs() < 1e-4);
        let p = turn([10.0, 0.0], [0.0, 0.0], 90.0);
        assert!(p[0].abs() < 1e-4 && (p[1] - 10.0).abs() < 1e-4);
        // a quarter turn about the vertical through (100, 0, 0): (110, 0, 5) goes to (100, 10, 5)
        let (r, t) = turn_about(Axis::Top.toward_viewer(), 90.0, [100.0, 0.0, 0.0]);
        let q = [0, 1, 2].map(|i| r[i][0] * 110.0 + r[i][2] * 5.0 + t[i]);
        assert_eq!(q, [100.0, 10.0, 5.0]);
        // counter-clockwise on the screen in every view
        for a in Axis::ALL {
            let (r, _) = turn_about(a.toward_viewer(), 90.0, [0.0; 3]);
            let x = a.lift3(1.0, 0.0, 0.0);
            let y = [0, 1, 2].map(|i| r[i][0] * x[0] + r[i][1] * x[1] + r[i][2] * x[2]);
            assert_eq!(a.flat64(y), [0.0, 1.0], "{a:?}");
        }
    }

    #[test]
    fn a_drag_draws_a_block_on_the_step() {
        let b = drawn_box(Axis::Top, [3.0, 70.0], [-61.0, 1.0], 16.0, (8.0, 136.0)).unwrap();
        assert_eq!(b, ([-64.0, 0.0, 8.0], [0.0, 64.0, 136.0]));
        let f = drawn_box(Axis::Front, [0.0, 0.0], [32.0, 48.0], 16.0, (-64.0, 64.0)).unwrap();
        assert_eq!(f, ([0.0, -64.0, 0.0], [32.0, 64.0, 48.0]));
        let s = drawn_box(Axis::Side, [0.0, 0.0], [32.0, 48.0], 16.0, (10.0, 20.0)).unwrap();
        assert_eq!(s, ([10.0, 0.0, 0.0], [20.0, 32.0, 48.0]));
        assert!(drawn_box(Axis::Top, [0.0, 0.0], [5.0, 40.0], 16.0, (0.0, 64.0)).is_none(), "under a step across");
    }

    #[test]
    fn sizes_read_in_units_and_metres() {
        assert_eq!(size_words(128.0), "128 ед. (≈2,4 м)");
        assert_eq!(size_words(-16.0), "16 ед. (≈30 см)");
        assert_eq!(grid_lines(16.0, 0.05, 8.0), (256.0, 2048.0));
        assert_eq!(grid_lines(16.0, 2.0, 8.0), (16.0, 128.0));
    }

    #[test]
    fn layouts_share_the_area_and_the_lens_follows_the_3d_cell() {
        let area = Rect::from_min_max(pos2(80.0, 60.0), pos2(1500.0, 860.0));
        let c = cells(area, Layout::Top, 600.0, 300.0);
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].right(), c[1].left());
        assert_eq!(c[1].width(), 600.0);
        let c = cells(area, Layout::Four, 600.0, 300.0);
        assert_eq!(c.len(), 4);
        assert_eq!(c[0].bottom(), c[2].top());
        assert_eq!(c[1].bottom(), c[3].top());
        assert_eq!(c[2].height(), 300.0);
        // asked for more than the area has: the 3D view keeps its room
        let (w, h) = dock_sizes(Vec2::new(700.0, 500.0), 900.0, 900.0);
        assert_eq!((w, h), (700.0 - MIN_3D[0], 500.0 - MIN_3D[1]));
        assert_eq!(dock_sizes(Vec2::new(2000.0, 1000.0), 10.0, 10.0), (MIN_FLAT[0], MIN_FLAT[1]));
        assert_eq!(dock_sizes(Vec2::new(1000.0, 800.0), 900.0, 700.0), (600.0, 480.0));
        // cramped: neither side takes more than half
        assert_eq!(dock_sizes(Vec2::new(300.0, 200.0), 560.0, 340.0), (150.0, 100.0));
        assert_eq!(dock_sizes(Vec2::new(0.0, 0.0), 560.0, 340.0), (0.0, 0.0));
        assert_eq!(Layout::parse("four"), Layout::Four);
        assert_eq!(Layout::parse("?"), Layout::Only3d);
        // the lens: the 3D cell is the full picture, the window a piece of it shifted by the cell's corner
        let (full, off, size) = lens(Vec2::new(1600.0, 900.0), Rect::from_min_max(pos2(80.0, 60.0), pos2(880.0, 860.0))).unwrap();
        assert_eq!(full, UVec2::new(3200, 3200));
        assert_eq!(off, Vec2::new(-320.0, -240.0));
        assert_eq!(size, UVec2::new(6400, 3600));
        assert!(lens(Vec2::new(1600.0, 900.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(4.0, 900.0))).is_none());
    }
}
