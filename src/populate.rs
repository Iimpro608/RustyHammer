//! «Заселить»: fills an area by a recipe instead of painting by hand. A recipe is rows of «что · где»: a
//! model set, how it is laid out (groups, a fringe around an earlier row, or loose) and rules for the
//! ground (flat, slope, near water, height band, away from buildings and paths, not under a roof).
//!
//! The plan is computed on its own thread from a snapshot of the ground, so a whole map does not stop the
//! window; it is a preview until «Применить», which lays it as one undo step. The same seed and inputs give
//! the same plan. Painted paths (terrain blend alpha), water and existing things are always kept clear.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::editor::{self, Editor, Ents, Selection};
use crate::foliage::{self, Kind, STATIC_RESERVE, static_count, static_limit};
use crate::layers::Layer;
use crate::pick::Bvh;
use crate::scene::{to_bevy32, to_source};
use crate::tools::Rng;

/// Source units in a metre.
pub const METRE: f32 = 52.49;
const MAX_SLOPE_DEG: f32 = 42.0;
const FLAT_DEG: f32 = 14.0;
const SLOPE_MIN_DEG: f32 = 16.0;
const ROOF_CHECK: f32 = 1024.0;
/// Grid of the distance fields (water, buildings and paths).
const CELL: f32 = 64.0;
/// A painted path keeps things this far off.
const PATH_CLEAR: f32 = 40.0;
/// How far a blend vertex leans to the path texture before it counts as path (alpha 0..255).
const PATH_SHARE: f64 = 0.62;

/// Which side of a blend material is a path: Some(true) when the second texture (alpha 255) is dirt or
/// road, Some(false) when the first one (alpha 0) is, None when neither looks like a path.
fn path_side(vfs: &crate::vfs::Vfs, material: &str) -> Option<bool> {
    let pathy = |t: &Option<String>| t.as_deref().is_some_and(|t| ["dirt", "road", "path", "mud", "gravel", "trail"].iter().any(|k| t.to_ascii_lowercase().contains(k)));
    let side = |a: &Option<String>, b: &Option<String>| match (pathy(a), pathy(b)) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    };
    // the surface sounds say it plainly (dirt / grass); texture names only when they do not
    let (s1, s2) = (crate::material::param(vfs, material, "$surfaceprop"), crate::material::param(vfs, material, "$surfaceprop2"));
    let d = crate::material::resolve(vfs, material);
    side(&s1, &s2).or_else(|| side(&d.base, &d.base2))
}
const MAX_ITEMS: usize = 60_000;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Groups of a few, like trees in a stand.
    #[default]
    Groups,
    /// A fringe around the things of an earlier row (bushes at a forest edge).
    Edge,
    /// Loose, one by one.
    Loose,
}

impl Layout {
    pub const ALL: [Layout; 3] = [Layout::Groups, Layout::Edge, Layout::Loose];
    pub fn label(self) -> &'static str {
        match self {
            Layout::Groups => "группами",
            Layout::Edge => "по краю",
            Layout::Loose => "вразброс",
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Rules {
    #[serde(default)]
    pub flat: bool,
    #[serde(default)]
    pub slope: bool,
    /// Metres from water at most.
    #[serde(default)]
    pub near_water: Option<f32>,
    /// Ground height (Source z) at least / at most.
    #[serde(default)]
    pub above: Option<f32>,
    #[serde(default)]
    pub below: Option<f32>,
    /// Metres from buildings and painted paths at least.
    #[serde(default)]
    pub away: Option<f32>,
    #[serde(default = "yes")]
    pub no_roof: bool,
}

fn yes() -> bool {
    true
}

impl Default for Rules {
    fn default() -> Self {
        Rules { flat: false, slope: false, near_water: None, above: None, below: None, away: None, no_roof: true }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Row {
    /// A «Растения» set key (forest, edge, bushes, rocks, wet) or `kit:<name>` for the owner's own.
    pub set: String,
    /// Explicit models; when empty the set's are used.
    #[serde(default)]
    pub models: Vec<String>,
    /// Things per 100×100 units.
    pub density: f32,
    pub spacing: f32,
    #[serde(default = "scale_default")]
    pub scale: [f32; 2],
    #[serde(default)]
    pub lean: bool,
    #[serde(default)]
    pub layout: Layout,
    /// Group radius, or for Edge the farthest a thing stands from the row it fringes.
    #[serde(default = "group_default")]
    pub reach: f32,
    /// For Edge: the row it fringes.
    #[serde(default)]
    pub edge_of: usize,
    #[serde(default)]
    pub rules: Rules,
}

fn scale_default() -> [f32; 2] {
    [0.85, 1.2]
}
fn group_default() -> f32 {
    6.0 * METRE
}

pub struct Recipe {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub rows: Vec<Row>,
}

fn row(set: &str, density: f32, spacing: f32, scale: [f32; 2], lean: bool, layout: Layout, reach: f32, rules: Rules) -> Row {
    Row { set: set.into(), models: Vec::new(), density, spacing, scale, lean, layout, reach, edge_of: 0, rules }
}

pub fn recipes() -> Vec<Recipe> {
    let r = Rules::default;
    vec![
        Recipe {
            key: "forest_edge",
            label: "Лес с опушкой",
            hint: "Деревья группами, по краю леса кусты, кое-где камни; дома и тропы обходит",
            rows: vec![
                row("forest", 0.06, 170.0, [0.85, 1.25], false, Layout::Groups, 7.0 * METRE, Rules { away: Some(4.0), ..r() }),
                row("bushes", 0.04, 80.0, [0.7, 1.25], true, Layout::Edge, 9.0 * METRE, Rules { away: Some(2.0), ..r() }),
                row("rocks", 0.004, 120.0, [0.6, 1.3], true, Layout::Loose, 0.0, Rules { away: Some(2.0), ..r() }),
            ],
        },
        Recipe {
            key: "sparse",
            label: "Редколесье",
            hint: "Редкие деревья по два-три, кусты вразброс",
            rows: vec![
                row("forest", 0.009, 260.0, [0.85, 1.3], false, Layout::Groups, 4.0 * METRE, Rules { away: Some(5.0), ..r() }),
                row("bushes", 0.008, 100.0, [0.7, 1.2], true, Layout::Loose, 0.0, Rules { away: Some(2.0), ..r() }),
            ],
        },
        Recipe {
            key: "rocky",
            label: "Каменистый склон",
            hint: "Камни кучками на склонах, редкие кусты между ними",
            rows: vec![
                row("rocks", 0.04, 90.0, [0.6, 1.5], true, Layout::Groups, 3.5 * METRE, Rules { slope: true, away: Some(2.0), ..r() }),
                row("bushes", 0.008, 90.0, [0.7, 1.1], true, Layout::Loose, 0.0, Rules { slope: true, away: Some(2.0), ..r() }),
            ],
        },
        Recipe {
            key: "shore",
            label: "Берег",
            hint: "Трава и камыш у самой воды, камни по кромке",
            rows: vec![
                row("wet", 0.3, 36.0, [0.8, 1.3], true, Layout::Groups, 2.5 * METRE, Rules { near_water: Some(5.0), away: Some(1.0), ..r() }),
                row("rocks", 0.012, 100.0, [0.6, 1.2], true, Layout::Loose, 0.0, Rules { near_water: Some(3.0), away: Some(1.0), ..r() }),
            ],
        },
        Recipe {
            key: "meadow",
            label: "Луг",
            hint: "Трава пятнами по ровному, редкие кусты и одинокие деревья",
            rows: vec![
                row("wet", 0.08, 40.0, [0.8, 1.3], true, Layout::Groups, 3.0 * METRE, Rules { flat: true, away: Some(1.5), ..r() }),
                row("bushes", 0.003, 120.0, [0.7, 1.2], true, Layout::Loose, 0.0, Rules { flat: true, away: Some(3.0), ..r() }),
                row("forest", 0.0012, 500.0, [0.9, 1.3], false, Layout::Loose, 0.0, Rules { flat: true, away: Some(6.0), ..r() }),
            ],
        },
    ]
}

pub fn recipe(key: &str) -> Option<Recipe> {
    recipes().into_iter().find(|r| r.key == key)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum AreaKind {
    /// A rectangle dragged on the ground.
    #[default]
    Rect,
    /// The selected ground (terrain patches and blocks).
    Selected,
    Map,
    /// A closed outline clicked by points.
    Outline,
}

/// What a plan is made from.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub area: AreaKind,
    /// Source x0, y0, x1, y1 for Rect.
    pub rect: Option<[f32; 4]>,
    /// Source x, y corners for Outline.
    pub poly: Option<Vec<[f32; 2]>>,
    pub recipe: String,
    pub rows: Vec<Row>,
    pub density: f32,
    pub seed: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub row: u8,
    pub kind: u16,
    pub pos: Vec3,
    pub n: Vec3,
    pub yaw: f32,
    pub scale: f32,
}

pub struct Plan {
    pub items: Vec<Item>,
    pub by_row: Vec<usize>,
    pub rejected: BTreeMap<&'static str, usize>,
    pub ms: u128,
}

struct Job {
    rx: Mutex<mpsc::Receiver<Plan>>,
    progress: Arc<AtomicU32>,
    cancel: Arc<AtomicBool>,
}

pub struct Ready {
    pub spec: Spec,
    pub rev: u64,
    pub plan: Plan,
    pub kinds: Vec<Vec<Kind>>,
    pub lean: Vec<bool>,
    /// The area outline on the ground, for the preview.
    pub outline: Vec<Vec3>,
}

#[derive(Resource, Default)]
pub struct Populate {
    job: Option<(Job, Spec, u64, Vec<Vec<Kind>>, Vec<bool>, Vec<Vec3>)>,
    pub ready: Option<Ready>,
    pub error: Option<String>,
    /// Set after «Применить»: how many were laid, or why not.
    pub applied: Option<usize>,
    pub refused: Option<String>,
    laying: Option<Laying>,
}

/// An applied plan being laid a portion a frame, all of it one undo step.
struct Laying {
    queue: std::collections::VecDeque<(u64, crate::doc::Ent)>,
    total: usize,
    done: usize,
    stroke: u64,
    /// The map revision the last portion left; anything else changing the map stops the laying.
    rev: u64,
}

/// Main-thread time a frame may spend laying, and at most this many things a frame: each new thing also
/// costs its spawn in the scene later in the frame (about 0.2 ms), which the timer here does not see.
const LAY_BUDGET: std::time::Duration = std::time::Duration::from_millis(8);
const LAY_CHUNK: usize = 48;
const LAY_PER_FRAME: usize = 96;

impl Populate {
    pub fn laying(&self) -> Option<(usize, usize)> {
        self.laying.as_ref().map(|l| (l.done, l.total))
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn progress(&self) -> f32 {
        self.job.as_ref().map(|j| j.0.progress.load(Ordering::Relaxed) as f32 / 1000.0).unwrap_or(0.0)
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Populate>().add_systems(Update, (poll, lay, preview).after(crate::actions::run_actions));
}

// ------------------------------------------------------------------------------------------ ground

/// What the planner thread knows of the map: ground and water traces, and boxes and points to keep off.
struct Ground {
    world: Arc<Bvh>,
    water: Arc<Bvh>,
    /// Tool-only brushes (clip, nodraw, sky): traces pass through them.
    tools: Vec<(Vec3, Vec3)>,
    houses: Vec<(Vec3, Vec3)>,
    /// Only these xz boxes count as the area (selected ground); empty = the whole rectangle.
    mask: Vec<(Vec2, Vec2)>,
    /// Only inside this xz polygon (an outline by points); empty = no outline.
    poly: Vec<Vec2>,
    lo: Vec2,
    hi: Vec2,
    top: f32,
    bottom: f32,
    /// Existing things with a model, for spacing; existing trees, for fringes.
    props: Vec<Vec3>,
    trees: Vec<Vec3>,
    paths: Vec<Vec2>,
}

/// Distance in units to the nearest marked cell, over a grid covering the area.
struct Field {
    lo: Vec2,
    w: usize,
    h: usize,
    d: Vec<f32>,
}

impl Field {
    fn new(lo: Vec2, hi: Vec2) -> Field {
        let w = (((hi.x - lo.x) / CELL).ceil() as usize).max(1) + 1;
        let h = (((hi.y - lo.y) / CELL).ceil() as usize).max(1) + 1;
        Field { lo, w, h, d: vec![f32::MAX; w * h] }
    }
    fn cell(&self, p: Vec2) -> Option<usize> {
        let x = ((p.x - self.lo.x) / CELL).floor();
        let y = ((p.y - self.lo.y) / CELL).floor();
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h).then(|| y as usize * self.w + x as usize)
    }
    fn mark(&mut self, p: Vec2) {
        if let Some(i) = self.cell(p) {
            self.d[i] = 0.0;
        }
    }
    fn mark_box(&mut self, a: Vec2, b: Vec2) {
        let (x0, y0) = (((a.x - self.lo.x) / CELL).floor().max(0.0) as usize, ((a.y - self.lo.y) / CELL).floor().max(0.0) as usize);
        let (x1, y1) = (((b.x - self.lo.x) / CELL).floor(), ((b.y - self.lo.y) / CELL).floor());
        if x1 < 0.0 || y1 < 0.0 {
            return;
        }
        for y in y0..=(y1 as usize).min(self.h - 1) {
            for x in x0..=(x1 as usize).min(self.w - 1) {
                self.d[y * self.w + x] = 0.0;
            }
        }
    }
    /// Two-pass chamfer distance (3-4 weights), in units.
    fn spread(&mut self) {
        let (w, h) = (self.w, self.h);
        let (a, b) = (CELL, CELL * std::f32::consts::SQRT_2);
        let d = &mut self.d;
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let mut v = d[i];
                if x > 0 {
                    v = v.min(d[i - 1] + a);
                }
                if y > 0 {
                    v = v.min(d[i - w] + a);
                    if x > 0 {
                        v = v.min(d[i - w - 1] + b);
                    }
                    if x + 1 < w {
                        v = v.min(d[i - w + 1] + b);
                    }
                }
                d[i] = v;
            }
        }
        for y in (0..h).rev() {
            for x in (0..w).rev() {
                let i = y * w + x;
                let mut v = d[i];
                if x + 1 < w {
                    v = v.min(d[i + 1] + a);
                }
                if y + 1 < h {
                    v = v.min(d[i + w] + a);
                    if x + 1 < w {
                        v = v.min(d[i + w + 1] + b);
                    }
                    if x > 0 {
                        v = v.min(d[i + w - 1] + b);
                    }
                }
                d[i] = v;
            }
        }
    }
    fn at(&self, p: Vec2) -> f32 {
        self.cell(p).map(|i| self.d[i]).unwrap_or(f32::MAX)
    }
}

fn inside(boxes: &[(Vec3, Vec3)], p: Vec3, pad: f32) -> bool {
    boxes.iter().any(|(lo, hi)| p.x > lo.x - pad && p.x < hi.x + pad && p.z > lo.z - pad && p.z < hi.z + pad && p.y > lo.y - pad && p.y < hi.y + pad)
}

impl Ground {
    /// The ground straight below (x, z), or why nothing may stand there.
    fn sample(&self, x: f32, z: f32, rules: &Rules) -> Result<(Vec3, Vec3), &'static str> {
        let mut top = Vec3::new(x, self.top, z);
        for _ in 0..8 {
            let Some(h) = self.world.ray(top, Vec3::NEG_Y, top.y - self.bottom) else { return Err("no_ground") };
            let p = top + Vec3::NEG_Y * h.t;
            if inside(&self.tools, p, 2.0) {
                top = p + Vec3::NEG_Y * 1.0;
                continue;
            }
            if self.water.ray(top, Vec3::NEG_Y, h.t + 1.0).is_some() {
                return Err("water");
            }
            let n = if h.normal.y < 0.0 { -h.normal } else { h.normal };
            let deg = n.y.clamp(-1.0, 1.0).acos().to_degrees();
            if deg > MAX_SLOPE_DEG {
                return Err("too_steep");
            }
            if rules.flat && deg > FLAT_DEG {
                return Err("not_flat");
            }
            if rules.slope && deg < SLOPE_MIN_DEG {
                return Err("not_slope");
            }
            if rules.above.is_some_and(|a| p.y < a) || rules.below.is_some_and(|b| p.y > b) {
                return Err("height");
            }
            if rules.no_roof {
                if let Some(r) = self.world.ray(p + Vec3::Y * 4.0, Vec3::Y, ROOF_CHECK) {
                    if !inside(&self.tools, p + Vec3::Y * (4.0 + r.t), 2.0) {
                        return Err("under_roof");
                    }
                }
            }
            if inside(&self.houses, p, 16.0) {
                return Err("in_building");
            }
            return Ok((p, n));
        }
        Err("no_ground")
    }

    fn in_area(&self, x: f32, z: f32) -> bool {
        x >= self.lo.x
            && x <= self.hi.x
            && z >= self.lo.y
            && z <= self.hi.y
            && (self.mask.is_empty() || self.mask.iter().any(|(a, b)| x >= a.x && x <= b.x && z >= a.y && z <= b.y))
            && (self.poly.is_empty() || in_poly(&self.poly, x, z))
    }
}

fn in_poly(poly: &[Vec2], x: f32, z: f32) -> bool {
    let mut c = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > z) != (b.y > z) && x < (b.x - a.x) * (z - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
        j = i;
    }
    c
}

/// Points in a coarse hash, for «no closer than».
struct Near {
    cells: HashMap<(i32, i32), Vec<Vec2>>,
}

const NEAR_CELL: f32 = 128.0;

impl Near {
    fn key(p: Vec2) -> (i32, i32) {
        ((p.x / NEAR_CELL).floor() as i32, (p.y / NEAR_CELL).floor() as i32)
    }
    fn add(&mut self, p: Vec2) {
        self.cells.entry(Self::key(p)).or_default().push(p);
    }
    fn clear(&self, p: Vec2, r: f32) -> bool {
        let k = Self::key(p);
        let n = (r / NEAR_CELL).ceil() as i32;
        for dy in -n..=n {
            for dx in -n..=n {
                if let Some(v) = self.cells.get(&(k.0 + dx, k.1 + dy)) {
                    if v.iter().any(|q| q.distance_squared(p) < r * r) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

fn plan(g: Ground, rows: Vec<Row>, kinds: Vec<usize>, density: f32, seed: u64, progress: Arc<AtomicU32>, cancel: Arc<AtomicBool>) -> Plan {
    let t0 = Instant::now();
    let margin = rows.iter().filter_map(|r| r.rules.near_water.map(|m| m * METRE)).fold(0.0f32, f32::max) + 256.0;
    let (flo, fhi) = (g.lo - Vec2::splat(margin), g.hi + Vec2::splat(margin));
    // water: cells under an upward water face
    let mut water = Field::new(flo, fhi);
    for t in g.water.tris() {
        let nrm = (t[1] - t[0]).cross(t[2] - t[0]);
        if nrm.length_squared() < 1e-6 || nrm.normalize().y.abs() < 0.5 {
            continue;
        }
        let a = [Vec2::new(t[0].x, t[0].z), Vec2::new(t[1].x, t[1].z), Vec2::new(t[2].x, t[2].z)];
        let (lo, hi) = (a[0].min(a[1]).min(a[2]), a[0].max(a[1]).max(a[2]));
        if hi.x < flo.x || hi.y < flo.y || lo.x > fhi.x || lo.y > fhi.y {
            continue;
        }
        let side = |p: Vec2, q: Vec2, r: Vec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
        let mut y = (lo.y / CELL).floor() * CELL + CELL * 0.5;
        while y <= hi.y {
            let mut x = (lo.x / CELL).floor() * CELL + CELL * 0.5;
            while x <= hi.x {
                let p = Vec2::new(x, y);
                let (s0, s1, s2) = (side(a[0], a[1], p), side(a[1], a[2], p), side(a[2], a[0], p));
                if (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0) {
                    water.mark(p);
                }
                x += CELL;
            }
            y += CELL;
        }
        // thin strips narrower than a cell still count
        for v in a {
            water.mark(v);
        }
    }
    water.spread();
    // buildings and painted paths
    let mut keep = Field::new(flo, fhi);
    for (lo, hi) in &g.houses {
        keep.mark_box(Vec2::new(lo.x, lo.z), Vec2::new(hi.x, hi.z));
    }
    for p in &g.paths {
        keep.mark(*p);
    }
    keep.spread();
    let mut path_near = Near { cells: HashMap::new() };
    for p in &g.paths {
        path_near.add(*p);
    }
    let mut near = Near { cells: HashMap::new() };
    for p in &g.props {
        near.add(Vec2::new(p.x, p.z));
    }
    let area = {
        let full = (g.hi.x - g.lo.x).max(0.0) * (g.hi.y - g.lo.y).max(0.0);
        if !g.poly.is_empty() {
            // counted by the same rule as in_poly, so a crossed outline gets its real area
            let k = 64;
            let hits = (0..k * k)
                .filter(|i| {
                    let (fx, fz) = (((i % k) as f32 + 0.5) / k as f32, ((i / k) as f32 + 0.5) / k as f32);
                    in_poly(&g.poly, g.lo.x + (g.hi.x - g.lo.x) * fx, g.lo.y + (g.hi.y - g.lo.y) * fz)
                })
                .count();
            full * hits as f32 / (k * k) as f32
        } else if g.mask.is_empty() {
            full
        } else {
            g.mask
                .iter()
                .map(|(a, b)| (b.x.min(g.hi.x) - a.x.max(g.lo.x)).max(0.0) * (b.y.min(g.hi.y) - a.y.max(g.lo.y)).max(0.0))
                .sum::<f32>()
                .min(full)
        }
    };
    let mut items: Vec<Item> = Vec::new();
    let mut by_row = vec![0usize; rows.len()];
    let mut rejected: BTreeMap<&'static str, usize> = BTreeMap::new();
    let total: f32 = rows.iter().map(|r| r.density).sum::<f32>().max(1e-6);
    let mut done_share = 0.0f32;
    for (ri, r) in rows.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut rng = Rng::new(seed ^ (ri as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407));
        let want = ((r.density * density * area / 10_000.0).round() as usize).min(MAX_ITEMS.saturating_sub(items.len()));
        if want == 0 || kinds[ri] == 0 {
            continue;
        }
        let kinds_n = kinds[ri];
        let try_at = |x: f32, z: f32, rng: &mut Rng, items: &mut Vec<Item>, near: &mut Near, rejected: &mut BTreeMap<&'static str, usize>| -> bool {
            if !g.in_area(x, z) {
                *rejected.entry("outside").or_default() += 1;
                return false;
            }
            let q = Vec2::new(x, z);
            if !path_near.clear(q, PATH_CLEAR) {
                *rejected.entry("path").or_default() += 1;
                return false;
            }
            if let Some(m) = r.rules.near_water {
                if water.at(q) > m * METRE {
                    *rejected.entry("far_from_water").or_default() += 1;
                    return false;
                }
            }
            if let Some(m) = r.rules.away {
                if keep.at(q) < m * METRE {
                    *rejected.entry("near_buildings").or_default() += 1;
                    return false;
                }
            }
            if !near.clear(q, r.spacing) {
                *rejected.entry("too_close").or_default() += 1;
                return false;
            }
            match g.sample(x, z, &r.rules) {
                Ok((p, n)) => {
                    let kind = (rng.next() % kinds_n as u64) as u16;
                    let (a, b) = (r.scale[0].min(r.scale[1]), r.scale[0].max(r.scale[1]));
                    let scale = if (b - a).abs() < 1e-4 { a } else { rng.range(a, b) };
                    items.push(Item { row: ri as u8, kind, pos: p, n, yaw: rng.range(0.0, 360.0), scale });
                    near.add(q);
                    true
                }
                Err(w) => {
                    *rejected.entry(w).or_default() += 1;
                    false
                }
            }
        };
        let mut placed = 0usize;
        let budget = want * 6 + 16;
        let mut tries = 0usize;
        let share = r.density / total;
        let tick = |tries: usize| {
            let f = done_share + share * (tries as f32 / budget as f32).min(1.0);
            progress.store((f * 1000.0) as u32, Ordering::Relaxed);
        };
        match r.layout {
            Layout::Loose => {
                while placed < want && tries < budget {
                    tries += 1;
                    let (x, z) = (rng.range(g.lo.x, g.hi.x), rng.range(g.lo.y, g.hi.y));
                    if try_at(x, z, &mut rng, &mut items, &mut near, &mut rejected) {
                        placed += 1;
                    }
                    if tries % 256 == 0 {
                        tick(tries);
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                }
            }
            Layout::Groups => {
                // a group holds as many as fit its disc at the row's spacing, a few at most
                let per = ((std::f32::consts::PI * r.reach * r.reach) / (r.spacing * r.spacing).max(1.0) * 0.5).round().clamp(3.0, 14.0) as usize;
                while placed < want && tries < budget {
                    let c = Vec2::new(rng.range(g.lo.x, g.hi.x), rng.range(g.lo.y, g.hi.y));
                    let size = (per as f32 * rng.range(0.6, 1.4)).round().max(1.0) as usize;
                    let mut got = 0;
                    for _ in 0..size * 4 {
                        if got >= size || placed >= want {
                            break;
                        }
                        tries += 1;
                        let a = rng.range(0.0, std::f32::consts::TAU);
                        // denser in the middle of the group (sqrt would be even over the disc)
                        let d = r.reach * rng.f().powf(0.7);
                        if try_at(c.x + d * a.cos(), c.y + d * a.sin(), &mut rng, &mut items, &mut near, &mut rejected) {
                            got += 1;
                            placed += 1;
                        }
                    }
                    tries += 1;
                    if tries % 64 < 12 {
                        tick(tries);
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                }
            }
            Layout::Edge => {
                let mut base: Vec<Vec2> = items.iter().filter(|it| it.row as usize == r.edge_of && it.row as usize != ri).map(|it| Vec2::new(it.pos.x, it.pos.z)).collect();
                if base.is_empty() {
                    base = g.trees.iter().map(|p| Vec2::new(p.x, p.z)).filter(|p| g.in_area(p.x, p.y)).collect();
                }
                if base.is_empty() {
                    *rejected.entry("no_edge").or_default() += 1;
                } else {
                    let mut trees = Near { cells: HashMap::new() };
                    for p in &base {
                        trees.add(*p);
                    }
                    let inner = (r.reach * 0.3).max(r.spacing);
                    while placed < want && tries < budget {
                        tries += 1;
                        let b = base[(rng.next() % base.len() as u64) as usize];
                        let a = rng.range(0.0, std::f32::consts::TAU);
                        let d = rng.range(inner, r.reach.max(inner + 1.0));
                        let q = b + Vec2::new(a.cos(), a.sin()) * d;
                        // the fringe faces out: a point with a tree closer than `inner` is inside the stand
                        if !trees.clear(q, inner) {
                            *rejected.entry("inside_stand").or_default() += 1;
                            continue;
                        }
                        if try_at(q.x, q.y, &mut rng, &mut items, &mut near, &mut rejected) {
                            placed += 1;
                        }
                        if tries % 256 == 0 {
                            tick(tries);
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                        }
                    }
                }
            }
        }
        by_row[ri] = placed;
        done_share += share;
        progress.store((done_share * 1000.0) as u32, Ordering::Relaxed);
    }
    Plan { items, by_row, rejected, ms: t0.elapsed().as_millis() }
}

// ------------------------------------------------------------------------------------------ main side

fn row_models(world: &World, r: &Row) -> Vec<String> {
    if !r.models.is_empty() {
        return r.models.clone();
    }
    if let Some(k) = r.set.strip_prefix("kit:") {
        return world.get_resource::<crate::catalog::Catalog>().and_then(|c| c.kits.get(k).cloned()).unwrap_or_default();
    }
    world.resource::<foliage::Presets>().list.iter().find(|p| p.key == r.set).map(|p| p.models.clone()).unwrap_or_default()
}

/// The area as Source x0, y0, x1, y1 and, for selected ground, the boxes of the selection.
fn area_of(world: &World, spec: &Spec) -> Result<([f32; 4], Vec<(Vec2, Vec2)>), String> {
    let ed = world.resource::<Editor>();
    match spec.area {
        AreaKind::Rect => {
            let r = spec.rect.ok_or_else(|| crate::cmds::fill("зажмите {mouse:left} и протяните рамку по земле"))?;
            let (x0, x1, y0, y1) = (r[0].min(r[2]), r[0].max(r[2]), r[1].min(r[3]), r[1].max(r[3]));
            if x1 - x0 < 64.0 || y1 - y0 < 64.0 {
                return Err("рамка слишком мала: растяните её шире".to_string());
            }
            Ok(([x0, y0, x1, y1], Vec::new()))
        }
        AreaKind::Outline => {
            let p = spec.poly.as_ref().filter(|p| p.len() >= 3).ok_or_else(|| crate::cmds::fill("поставьте углы: {mouse:left} по земле, хотя бы три"))?;
            let x0 = p.iter().map(|v| v[0]).fold(f32::MAX, f32::min);
            let y0 = p.iter().map(|v| v[1]).fold(f32::MAX, f32::min);
            let x1 = p.iter().map(|v| v[0]).fold(f32::MIN, f32::max);
            let y1 = p.iter().map(|v| v[1]).fold(f32::MIN, f32::max);
            if x1 - x0 < 64.0 || y1 - y0 < 64.0 {
                return Err("контур слишком мал: ставьте углы шире".into());
            }
            Ok(([x0, y0, x1, y1], Vec::new()))
        }
        AreaKind::Map => {
            let (lo, hi) = ed.world_bvh.bounds().ok_or("на карте нет земли")?;
            let a = to_source(lo);
            let b = to_source(hi);
            Ok(([a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])], Vec::new()))
        }
        AreaKind::Selected => {
            let sel = world.resource::<Selection>();
            let brushes = world.get_resource::<crate::brushes::Brushes>();
            let ents = world.resource::<Ents>();
            let mut boxes = Vec::new();
            for id in &sel.ids {
                if let Some(i) = brushes.and_then(|b| b.info.get(id)) {
                    boxes.push(([i.geo.lo[0] as f32, i.geo.lo[1] as f32], [i.geo.hi[0] as f32, i.geo.hi[1] as f32]));
                } else if let Some(p) = ents.pick.get(id) {
                    let (a, b) = (to_source(p.lo), to_source(p.hi));
                    boxes.push(([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]));
                }
            }
            if boxes.is_empty() {
                return Err("ничего не выделено: выделите землю (участки рельефа или блоки) или выберите рамку".into());
            }
            let x0 = boxes.iter().map(|b| b.0[0]).fold(f32::MAX, f32::min);
            let y0 = boxes.iter().map(|b| b.0[1]).fold(f32::MAX, f32::min);
            let x1 = boxes.iter().map(|b| b.1[0]).fold(f32::MIN, f32::max);
            let y1 = boxes.iter().map(|b| b.1[1]).fold(f32::MIN, f32::max);
            // Source x, y -> bevy x, z = (x, -y)
            let mask = boxes.iter().map(|(a, b)| (Vec2::new(a[0], -b[1]), Vec2::new(b[0], -a[1]))).collect();
            Ok(([x0, y0, x1, y1], mask))
        }
    }
}

fn xz(src: [f32; 2]) -> Vec2 {
    let b = to_bevy32([src[0], src[1], 0.0]);
    Vec2::new(b[0], b[2])
}

/// The area's border on the ground, every 128 units.
fn outline(ed: &Editor, lo: Vec2, hi: Vec2, top: f32, bottom: f32) -> Vec<Vec3> {
    let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y), lo];
    let mut out = Vec::new();
    for w in corners.windows(2) {
        let n = ((w[1] - w[0]).length() / 128.0).ceil().clamp(1.0, 400.0) as usize;
        for k in 0..n {
            let p = w[0].lerp(w[1], k as f32 / n as f32);
            let o = Vec3::new(p.x, top, p.y);
            let y = ed.world_bvh.ray(o, Vec3::NEG_Y, top - bottom).map(|h| top - h.t).unwrap_or(bottom);
            out.push(Vec3::new(p.x, y + 8.0, p.y));
        }
    }
    if let Some(f) = out.first().copied() {
        out.push(f);
    }
    out
}

/// An outline's border on the ground, every 128 units.
fn ring(ed: &Editor, poly: &[Vec2], top: f32, bottom: f32) -> Vec<Vec3> {
    let mut out = Vec::new();
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let n = ((b - a).length() / 128.0).ceil().clamp(1.0, 400.0) as usize;
        for k in 0..n {
            let p = a.lerp(b, k as f32 / n as f32);
            let o = Vec3::new(p.x, top, p.y);
            let y = ed.world_bvh.ray(o, Vec3::NEG_Y, top - bottom).map(|h| top - h.t).unwrap_or(bottom);
            out.push(Vec3::new(p.x, y + 8.0, p.y));
        }
    }
    if let Some(f) = out.first().copied() {
        out.push(f);
    }
    out
}

/// Starts a plan on its own thread; a running one is dropped.
pub fn start(world: &mut World, spec: Spec) -> ActionResult {
    if world.resource::<Populate>().laying.is_some() {
        return Err("ещё кладу прошлый план".into());
    }
    if !(spec.density > 0.0 && spec.density <= 5.0) {
        return Err("density must be above 0 and at most 5".into());
    }
    if spec.rows.is_empty() {
        return Err("в рецепте нет ни одной строки".into());
    }
    if let Some((j, ..)) = world.resource_mut::<Populate>().job.take() {
        j.cancel.store(true, Ordering::Relaxed);
    }
    let (rect, mask_src) = area_of(world, &spec)?;
    let mut kinds = Vec::new();
    let mut lean = Vec::new();
    for r in &spec.rows {
        let models: Vec<String> = row_models(world, r).into_iter().filter(|m| foliage::natural(m) || !r.models.is_empty()).collect();
        kinds.push(foliage::kinds(world, &models)?);
        lean.push(r.lean);
    }
    if kinds.iter().all(|k| k.is_empty()) {
        return Err("в наборах рецепта нет моделей на этой карте: возьмите свой набор".into());
    }
    let ed = world.resource::<Editor>();
    let (wlo, whi) = ed.world_bvh.bounds().ok_or("на карте нет земли")?;
    let (a, b) = (xz([rect[0], rect[1]]), xz([rect[2], rect[3]]));
    let (lo, hi) = (a.min(b), a.max(b));
    let (top, bottom) = (whi.y + 16.0, wlo.y - 16.0);
    let tools: Vec<(Vec3, Vec3)> = world
        .get_resource::<crate::brushes::Brushes>()
        .map(|br| {
            let mut v: Vec<(u64, Vec3, Vec3)> = br
                .info
                .iter()
                .filter(|(_, i)| !i.key.mats.is_empty() && i.key.mats.iter().all(|m| m.starts_with("TOOLS/")))
                .map(|(id, i)| {
                    let (p, q) = (Vec3::from_array(to_bevy32([i.geo.lo[0] as f32, i.geo.lo[1] as f32, i.geo.lo[2] as f32])), Vec3::from_array(to_bevy32([i.geo.hi[0] as f32, i.geo.hi[1] as f32, i.geo.hi[2] as f32])));
                    (*id, p.min(q), p.max(q))
                })
                .filter(|(_, p, q)| q.x > lo.x - 64.0 && p.x < hi.x + 64.0 && q.z > lo.y - 64.0 && p.z < hi.y + 64.0)
                .collect();
            v.sort_by_key(|x| x.0);
            v.into_iter().map(|(_, p, q)| (p, q)).collect()
        })
        .unwrap_or_default();
    let ents = world.resource::<Ents>();
    let near_area = |p: Vec3, m: f32| p.x > lo.x - m && p.x < hi.x + m && p.z > lo.y - m && p.z < hi.y + m;
    let mut ids: Vec<&u64> = ents.pick.keys().collect();
    ids.sort_unstable();
    let mut houses = Vec::new();
    let mut props = Vec::new();
    let mut trees = Vec::new();
    let reach = 64.0 * METRE;
    for id in ids {
        let p = &ents.pick[id];
        let layer = ents.layer.get(id).copied();
        if layer == Some(Layer::Buildings) {
            if near_area((p.lo + p.hi) * 0.5, reach + (p.hi - p.lo).length()) {
                houses.push((p.lo, p.hi));
            }
            continue;
        }
        if p.model.is_none() {
            continue;
        }
        let o = p.world_from_local.w_axis.truncate();
        if near_area(o, 1024.0) {
            props.push(o);
            if layer == Some(Layer::Trees) {
                trees.push(o);
            }
        }
    }
    let mut paths = Vec::new();
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
        let mut side: HashMap<&str, Option<bool>> = HashMap::new();
        // per material: path points in reach, path vertices, all vertices
        let mut found: HashMap<&str, (Vec<Vec2>, usize, usize)> = HashMap::new();
        for patch in &t.patches {
            let Some(second) = *side.entry(patch.material.as_str()).or_insert_with(|| path_side(&vfs, &patch.material)) else { continue };
            let f = found.entry(patch.material.as_str()).or_default();
            f.2 += patch.alpha.len();
            for (k, a) in patch.alpha.iter().enumerate() {
                let lean = if second { *a / 255.0 } else { 1.0 - *a / 255.0 };
                if lean >= PATH_SHARE {
                    f.1 += 1;
                    let v = patch.pos[k];
                    let q = xz([v[0] as f32, v[1] as f32]);
                    if q.x > lo.x - reach && q.x < hi.x + reach && q.y > lo.y - reach && q.y < hi.y + reach {
                        f.0.push(q);
                    }
                }
            }
        }
        // a path is painted into the ground; a blend left all on its dirt side (a new map's ground,
        // NATURE/BLENDDIRTGRASS001A says only "dirt") is the ground itself
        for (_, (pts, on, all)) in found {
            if on * 2 < all {
                paths.extend(pts);
            }
        }
    }
    let poly: Vec<Vec2> = if spec.area == AreaKind::Outline { spec.poly.iter().flatten().map(|p| xz(*p)).collect() } else { Vec::new() };
    let line = if poly.is_empty() { outline(ed, lo, hi, top, bottom) } else { ring(ed, &poly, top, bottom) };
    let ground = Ground { world: ed.world_bvh.clone(), water: ed.water_bvh.clone(), tools, houses, mask: mask_src, poly, lo, hi, top, bottom, props, trees, paths };
    let rev = ed.revision;
    let progress = Arc::new(AtomicU32::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (rows, n, d, seed, p2, c2) = (spec.rows.clone(), kinds.iter().map(|k| k.len()).collect::<Vec<_>>(), spec.density, spec.seed, progress.clone(), cancel.clone());
    std::thread::Builder::new()
        .name("populate".into())
        .spawn(move || {
            let p = plan(ground, rows, n, d, seed, p2, c2.clone());
            if !c2.load(Ordering::Relaxed) {
                let _ = tx.send(p);
            }
        })
        .map_err(|e| e.to_string())?;
    let mut st = world.resource_mut::<Populate>();
    st.job = Some((Job { rx: Mutex::new(rx), progress, cancel }, spec, rev, kinds, lean, line));
    st.ready = None;
    st.error = None;
    st.applied = None;
    st.refused = None;
    Ok(json!({"planning": true, "rect": rect}))
}

fn poll(world: &mut World) {
    let got = {
        let st = world.resource::<Populate>();
        st.job.as_ref().and_then(|j| j.0.rx.lock().unwrap().try_recv().ok())
    };
    let Some(plan) = got else { return };
    let mut st = world.resource_mut::<Populate>();
    let Some((_, spec, rev, kinds, lean, outline)) = st.job.take() else { return };
    crate::wlog!("заселить: {} вещей за {} мс", plan.items.len(), plan.ms);
    st.ready = Some(Ready { spec, rev, plan, kinds, lean, outline });
}

pub fn cancel(world: &mut World) {
    let mut st = world.resource_mut::<Populate>();
    if let Some((j, ..)) = st.job.take() {
        j.cancel.store(true, Ordering::Relaxed);
    }
    st.ready = None;
    st.refused = None;
}

/// Room for more static models before the reserve.
fn room(world: &World) -> (usize, usize, usize) {
    let have = world.get_resource::<Editor>().map(static_count).unwrap_or(0);
    let limit = static_limit();
    (have, limit, limit.saturating_sub(STATIC_RESERVE).saturating_sub(have))
}

pub fn apply(world: &mut World) -> ActionResult {
    if world.resource::<Populate>().laying.is_some() {
        return Err("ещё кладу прошлый план".into());
    }
    let rev = world.resource::<Editor>().revision;
    let taken = world.resource_mut::<Populate>().ready.take();
    let Some(r) = taken else {
        return Err(if world.resource::<Populate>().busy() { "план ещё считается".into() } else { "сначала рассчитайте план".into() });
    };
    if r.rev != rev {
        // the map changed under the preview: plan again on the new one
        let spec = r.spec.clone();
        start(world, spec)?;
        return Err("карта изменилась после расчёта: план пересчитывается, примените ещё раз".into());
    }
    let (have, limit, room) = room(world);
    let statics = r.plan.items.iter().filter(|it| r.kinds[it.row as usize][it.kind as usize].1 == "prop_static").count();
    if statics > room {
        let why = format!(
            "не влезает: план кладёт {statics} статичных моделей, а до предела {limit} осталось место для {room} (на карте {have}, {STATIC_RESERVE} в запасе для карты). Уменьшите густоту или область"
        );
        let mut st = world.resource_mut::<Populate>();
        st.refused = Some(why.clone());
        st.ready = Some(r);
        return Err(why);
    }
    if r.plan.items.is_empty() {
        world.resource_mut::<Populate>().ready = Some(r);
        return Err("план пуст: здесь ничего не подходит под правила рецепта".into());
    }
    let mut states = Vec::with_capacity(r.plan.items.len());
    for it in &r.plan.items {
        let kind = &r.kinds[it.row as usize][it.kind as usize];
        let e = foliage::make_prop(kind, it.pos, it.n, it.yaw, it.scale, r.lean[it.row as usize]);
        let id = world.resource_mut::<Editor>().doc.alloc_id();
        states.push((id, Some(e)));
    }
    let n = states.len();
    let rev = world.resource::<Editor>().revision;
    let queue = states.into_iter().filter_map(|(id, e)| e.map(|e| (id, e))).collect();
    let mut st = world.resource_mut::<Populate>();
    st.laying = Some(Laying { queue, total: n, done: 0, stroke: crate::tools::seed_now() | 1, rev });
    st.applied = None;
    st.refused = None;
    Ok(json!({"laying": n, "static_props": have + statics, "static_limit": limit}))
}

/// Lays the queue in portions so a big plan never stops the window; the portions join one undo step.
fn lay(world: &mut World) {
    let Some(mut l) = world.resource_mut::<Populate>().laying.take() else { return };
    if world.resource::<Editor>().revision != l.rev {
        let why = format!(
            "прервано: карта изменилась, пока клал. Положено {} из {}; {} уберёт положенное одним шагом",
            l.done,
            l.total,
            crate::cmds::kt(crate::cmds::Cmd::Undo)
        );
        crate::wlog!("заселить: {why}");
        let mut st = world.resource_mut::<Populate>();
        st.refused = Some(why);
        st.applied = Some(l.done);
        return;
    }
    let t0 = Instant::now();
    let mut this_frame = 0;
    while !l.queue.is_empty() && t0.elapsed() < LAY_BUDGET && this_frame < LAY_PER_FRAME {
        let k = l.queue.len().min(LAY_CHUNK).min(LAY_PER_FRAME - this_frame);
        this_frame += k;
        let part: Vec<(u64, Option<crate::doc::Ent>)> = l.queue.drain(..k).map(|(id, e)| (id, Some(e))).collect();
        match editor::apply_stroke(world, "Заселить", part, Some(l.stroke)) {
            Ok(ids) => l.done += ids.len(),
            Err(e) => {
                let mut st = world.resource_mut::<Populate>();
                st.refused = Some(format!("не положено: {e}. Положено {} из {}", l.done, l.total));
                st.applied = Some(l.done);
                return;
            }
        }
    }
    l.rev = world.resource::<Editor>().revision;
    let mut st = world.resource_mut::<Populate>();
    if l.queue.is_empty() {
        crate::wlog!("заселить: положено {}", l.done);
        st.applied = Some(l.done);
    } else {
        st.laying = Some(l);
    }
}

pub fn status(world: &World) -> Value {
    summary(world, false)
}

/// The state for the card; `items` adds every planned point as [row, Source x, y, z].
pub fn summary(world: &World, items: bool) -> Value {
    let st = world.resource::<Populate>();
    let (have, limit, room) = room(world);
    let mut v = json!({
        "state": if st.laying.is_some() { "laying" } else if st.busy() { "planning" } else if st.ready.is_some() { "ready" } else { "idle" },
        "laid": st.laying().map(|l| json!([l.0, l.1])),
        "progress": st.progress(),
        "applied": st.applied,
        "refused": st.refused,
        "error": st.error,
        "static_props": have,
        "static_limit": limit,
        "room": room,
        "rev": world.get_resource::<Editor>().map(|e| e.revision),
    });
    if let Some(r) = &st.ready {
        let statics = r.plan.items.iter().filter(|it| r.kinds[it.row as usize][it.kind as usize].1 == "prop_static").count();
        v["count"] = json!(r.plan.items.len());
        v["by_row"] = json!(r.plan.by_row);
        v["rejected"] = json!(r.plan.rejected);
        v["ms"] = json!(r.plan.ms as u64);
        v["seed"] = json!(r.spec.seed);
        v["rect"] = json!(r.spec.rect);
        v["recipe"] = json!(r.spec.recipe);
        v["density"] = json!(r.spec.density);
        v["static_after"] = json!(have + statics);
        v["fits"] = json!(statics <= room);
        v["stale"] = json!(world.get_resource::<Editor>().is_some_and(|e| e.revision != r.rev));
        if items {
            v["items"] = json!(r.plan.items.iter().map(|it| { let s = to_source(it.pos); [it.row as f32, (s[0]).round(), (s[1]).round(), (s[2]).round()] }).collect::<Vec<_>>());
        }
    }
    v
}

/// Row colours of the preview dots.
pub const ROW_COLORS: [[f32; 3]; 6] = [[0.35, 0.85, 0.4], [0.95, 0.75, 0.3], [0.7, 0.7, 0.75], [0.4, 0.75, 1.0], [0.95, 0.45, 0.8], [0.9, 0.9, 0.4]];

fn preview(st: Res<Populate>, mut g: Gizmos) {
    let Some(r) = &st.ready else { return };
    if r.outline.len() > 1 {
        g.linestrip(r.outline.iter().copied(), Color::srgb(0.95, 0.85, 0.35));
    }
    for it in &r.plan.items {
        let c = ROW_COLORS[it.row as usize % ROW_COLORS.len()];
        let rad = match r.spec.rows.get(it.row as usize) {
            Some(row) => (row.spacing * 0.3).clamp(10.0, 60.0),
            None => 20.0,
        };
        // lifted so slopes and grass do not cut the ring
        let lift = 4.0 + rad * 0.6;
        g.circle(Isometry3d::new(it.pos + Vec3::Y * lift, Quat::from_rotation_arc(Vec3::Z, Vec3::Y)), rad, Color::srgb(c[0], c[1], c[2])).resolution(10);
        g.line(it.pos, it.pos + Vec3::Y * (rad * 1.5 + lift), Color::srgb(c[0], c[1], c[2]));
    }
}

pub fn reason_words(w: &str) -> &'static str {
    match w {
        "outside" => "вне области",
        "path" => "на тропе",
        "far_from_water" => "далеко от воды",
        "near_buildings" => "у построек и троп",
        "too_close" => "тесно",
        "water" => "вода",
        "too_steep" => "слишком круто",
        "not_flat" => "не ровно",
        "not_slope" => "не склон",
        "height" => "не та высота",
        "under_roof" => "под крышей",
        "in_building" => "в постройке",
        "inside_stand" => "внутри леса",
        "no_edge" => "нет леса, вдоль которого сажать",
        _ => "нет земли",
    }
}
