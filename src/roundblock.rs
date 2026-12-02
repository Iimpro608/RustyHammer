//! «Труба» and «Купол»: round blocks made of convex pieces under one brush entity, the way an outline block is
//! (see `polyblock`). The entity keeps what the block was made from in [`KEY`], so its card can change the
//! numbers later and rebuild it in one step.
//!
//! A pipe is a ring of wedges between an outer and an inner polygon. Every face of a wedge holds two lines
//! along the pipe's axis (or is a cap across it), so while the axis runs along a world axis the corners are
//! rounded to whole units and stay exact. A dome is rings of frustums (solid) or of curved tiles (hollow);
//! each of its faces is planar only through the symmetry of the sphere, so its corners are kept as they are.
//!
//! The shapes of «Фигуры» that are not an outline stood up stand here too: a cone (a pyramid when it has few
//! sides, cut flat at the top when `top` is above 0) is one piece; a ball is rings of frustums from a point at
//! the bottom to a point at the top. Their footprint may be an ellipse: a quad between two rings has two
//! parallel sides, so it stays flat.

use crate::brushedit::Rigid;
use crate::build::geom::{V2, V3};
use crate::polyblock::Frame;
use std::f64::consts::{FRAC_PI_2, TAU};

pub const KEY: &str = "rh_round";
pub const SIDES: [u32; 4] = [8, 12, 16, 24];
/// Degrees of the circle a pipe takes, with the card's words.
pub const ARCS: [(u32, &str); 3] = [(360, "целая"), (180, "половина"), (90, "четверть")];
pub const RINGS: std::ops::RangeInclusive<u32> = 2..=8;
pub const DEFAULT_SIDES: u32 = 12;
pub const DEFAULT_RINGS: u32 = 4;
/// Smallest radius and wall, units: thinner pieces make vbsp drop faces.
const MIN_R: f64 = 8.0;
const MIN_WALL: f64 = 2.0;
/// No piece may be thinner across any of its faces, nor have two corners closer: vbsp drops such slivers
/// or mixes up their faces.
const MIN_PIECE: f64 = 1.0;
/// What a recipe read from a file may hold at most; the card offers far less.
const MAX_SIDES: u32 = 64;
const MAX_RINGS: u32 = 32;
/// Sides of a cone or pyramid, rings of a ball from the bottom to the top.
pub const CONE_SIDES: std::ops::RangeInclusive<u32> = 3..=32;
pub const BALL_SIDES: std::ops::RangeInclusive<u32> = 6..=24;
pub const BALL_RINGS: std::ops::RangeInclusive<u32> = 4..=16;
/// The top of a cut cone as a share of its base, at most.
pub const MAX_TOP: f64 = 0.95;
/// A round block taking more than this share of what a build accepts for the whole map is called heavy.
const HEAVY_SHARE: f64 = 0.004;

const NODRAW: &str = crate::build::geom::NODRAW;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Pipe,
    Dome,
    Cone,
    Ball,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Pipe => "pipe",
            Kind::Dome => "dome",
            Kind::Cone => "cone",
            Kind::Ball => "ball",
        }
    }

    pub fn of(code: &str) -> Option<Kind> {
        match code {
            "pipe" => Some(Kind::Pipe),
            "dome" => Some(Kind::Dome),
            "cone" => Some(Kind::Cone),
            "ball" => Some(Kind::Ball),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Pipe => "Труба",
            Kind::Dome => "Купол",
            Kind::Cone => "Конус",
            Kind::Ball => "Шар",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Round {
    pub kind: Kind,
    /// Its origin is the middle of the base; x, y of the footprint along u, v; up along n.
    pub frame: Frame,
    /// Radii along u and v; a dome is round, both the same.
    pub r: V2,
    pub h: f64,
    pub sides: u32,
    /// Rings of a dome from the base to the top.
    pub rings: u32,
    /// Thickness of the wall; 0 makes a dome solid.
    pub wall: f64,
    /// Degrees of the circle a pipe takes, from its own +x towards +y.
    pub arc: u32,
    /// The top of a cone as a share of its base: 0 comes to a point.
    pub top: f64,
}

/// Where a corner of a piece lies: on which surface, at which step round and at which level.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tag {
    outer: bool,
    k: usize,
    j: usize,
}

struct Piece {
    pts: Vec<(V3, Tag)>,
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

fn dist(a: V3, b: V3) -> f64 {
    dot(sub(a, b), sub(a, b)).sqrt()
}

fn local(a: f64, rx: f64, ry: f64) -> [f64; 2] {
    [(rx * a.cos()).round() + 0.0, (ry * a.sin()).round() + 0.0]
}

/// A strictly convex outline, one way round, no corner on a straight line.
fn convex(q: &[[f64; 2]]) -> bool {
    let n = q.len();
    let turns: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b, c) = (q[i], q[(i + 1) % n], q[(i + 2) % n]);
            (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
        })
        .collect();
    turns.iter().all(|t| *t > 0.5) || turns.iter().all(|t| *t < -0.5)
}

impl Round {
    /// A new pipe or dome on the footprint `lo`..`hi` (x, y) standing at `lo[2]`, `h` high.
    pub fn new(kind: Kind, lo: V3, hi: V3, h: f64, sides: u32, rings: u32, wall: f64, arc: u32) -> Round {
        let (x0, x1, y0, y1) = (lo[0].min(hi[0]), lo[0].max(hi[0]), lo[1].min(hi[1]), lo[1].max(hi[1]));
        let mut o = [(x0 + x1) / 2.0, (y0 + y1) / 2.0, lo[2].min(hi[2])];
        if kind == Kind::Pipe {
            // a whole middle keeps the snapped corners whole in the world
            o = o.map(|x| x.round() + 0.0);
        }
        let r = match kind {
            Kind::Pipe => [(x1 - x0) / 2.0, (y1 - y0) / 2.0],
            Kind::Dome => {
                let r = (x1 - x0).min(y1 - y0) / 2.0;
                [r, r]
            }
            Kind::Cone | Kind::Ball => [(x1 - x0) / 2.0, (y1 - y0) / 2.0],
        };
        Round { kind, frame: Frame { o, ..Frame::FLOOR }, r, h, sides, rings, wall, arc, top: 0.0 }
    }

    fn steps(&self) -> usize {
        match self.kind {
            Kind::Pipe => (self.sides as u64 * self.arc.min(360) as u64 / 360) as usize,
            _ => self.sides as usize,
        }
    }

    /// Numbers its pieces can be worked out from at all, whether or not the block may be made.
    fn sane(&self) -> bool {
        (3..=MAX_SIDES).contains(&self.sides)
            && (1..=MAX_RINGS).contains(&self.rings)
            && (1..=360).contains(&self.arc)
            && [self.r[0], self.r[1], self.h, self.wall, self.top].iter().all(|x| x.is_finite())
            && (0.0..1.0).contains(&self.top)
    }

    fn whole(&self) -> bool {
        self.kind != Kind::Pipe || self.arc >= 360
    }

    /// Rings of corners from the bottom to the top, as many as there are levels of faces.
    fn levels(&self) -> usize {
        match self.kind {
            Kind::Pipe | Kind::Cone => 2,
            Kind::Dome | Kind::Ball => self.rings as usize + 1,
        }
    }

    /// The radius (a share of `r`) and the height of ring `j` of a cone or a ball.
    fn ring(&self, j: usize) -> (f64, f64) {
        let m = self.rings as usize;
        match self.kind {
            Kind::Cone => if j == 0 { (1.0, 0.0) } else { (self.top, self.h) },
            _ if j == 0 => (0.0, 0.0),
            _ if j >= m => (0.0, self.h),
            _ => {
                let f = -FRAC_PI_2 + std::f64::consts::PI * j as f64 / m as f64;
                (f.cos(), self.h / 2.0 * (1.0 + f.sin()))
            }
        }
    }

    /// Whether ring `j` is a single point.
    fn point(&self, j: usize) -> bool {
        match self.kind {
            Kind::Cone => j == 1 && self.top <= 0.0,
            Kind::Ball => j == 0 || j >= self.rings as usize,
            _ => false,
        }
    }

    /// The angle of step `k` round the axis; round a whole circle the last step is the first.
    fn angle(&self, k: usize) -> f64 {
        let step = TAU / self.sides as f64;
        if self.whole() {
            let k = k % self.sides.max(1) as usize;
            // a flat side faces -y, as the cylinder's does
            (k as f64 + 0.5) * step - FRAC_PI_2
        } else {
            k as f64 * step
        }
    }

    /// Whether a pipe's corners go to whole units of its own frame (whole in the world too while the frame
    /// lies along the world axes, its middle being whole). Each wedge is then a prism over four snapped
    /// corners, so its sides stay flat however the pipe is turned, and a rebuild after any turn gives back
    /// the turned pieces. Taken only when every snapped outline is still convex; a tiny thin pipe keeps
    /// exact corners.
    fn snaps(&self) -> bool {
        if self.kind != Kind::Pipe {
            return false;
        }
        let (rx, ry, t) = (self.r[0], self.r[1], self.wall);
        (0..self.steps()).all(|k| {
            let (a, b) = (self.angle(k), self.angle(k + 1));
            convex(&[local(a, rx, ry), local(b, rx, ry), local(b, rx - t, ry - t), local(a, rx - t, ry - t)])
        })
    }

    /// A corner of the pipe: snapped in its frame when the pipe snaps.
    fn corner(&self, round: bool, a: f64, rx: f64, ry: f64, z: f64) -> V3 {
        if round { self.frame.at(local(a, rx, ry), z.round() + 0.0) } else { self.at(a, rx, ry, z) }
    }

    fn at(&self, a: f64, rx: f64, ry: f64, z: f64) -> V3 {
        self.frame.at([rx * a.cos(), ry * a.sin()], z)
    }

    /// Why this block cannot be made, in words for the card and the pointer.
    pub fn why_not(&self) -> Option<String> {
        self.why_not_numbers().or_else(|| self.built().err())
    }

    /// What is wrong with the numbers themselves, before any piece is made.
    fn why_not_numbers(&self) -> Option<String> {
        if !self.sane() {
            return Some("Такой формы не бывает — нарисуйте заново".into());
        }
        let rmin = self.r[0].min(self.r[1]);
        if rmin < MIN_R {
            return Some("Слишком маленький круг — тяните шире".into());
        }
        if self.h < 1.0 {
            return Some("Высота меньше единицы".into());
        }
        match self.kind {
            Kind::Pipe | Kind::Dome if !SIDES.contains(&self.sides) => {
                return Some(format!("Сторон бывает {}", SIDES.map(|s| s.to_string()).join(", ")));
            }
            Kind::Cone if !CONE_SIDES.contains(&self.sides) => {
                return Some(format!("Сторон бывает от {} до {}", CONE_SIDES.start(), CONE_SIDES.end()));
            }
            Kind::Ball if !BALL_SIDES.contains(&self.sides) => {
                return Some(format!("Сторон бывает от {} до {}", BALL_SIDES.start(), BALL_SIDES.end()));
            }
            _ => {}
        }
        match self.kind {
            Kind::Pipe => {
                if !ARCS.iter().any(|a| a.0 == self.arc) {
                    return Some("Отрезок — целая, половина или четверть".into());
                }
                if self.wall < MIN_WALL {
                    return Some(format!("Стенка тоньше {MIN_WALL:.0} ед."));
                }
                if self.wall > rmin - MIN_WALL {
                    return Some("Стенка толще половины трубы — сделайте её тоньше или трубу шире".into());
                }
            }
            Kind::Dome => {
                if !RINGS.contains(&self.rings) {
                    return Some(format!("Колец бывает от {} до {}", RINGS.start(), RINGS.end()));
                }
                if self.wall > 0.0 && self.wall < MIN_WALL {
                    return Some(format!("Стенка тоньше {MIN_WALL:.0} ед.; 0 — купол сплошной"));
                }
                if self.wall > 0.0 && self.wall > rmin.min(self.h) - MIN_WALL {
                    return Some("Стенка толще самого купола — сделайте её тоньше или купол сплошным (0)".into());
                }
            }
            Kind::Cone => {
                if self.top > MAX_TOP {
                    return Some(format!("Верх шире {:.0} % низа — это уже не усечённая фигура, а столб", MAX_TOP * 100.0));
                }
            }
            Kind::Ball => {
                if !BALL_RINGS.contains(&self.rings) {
                    return Some(format!("Колец бывает от {} до {}", BALL_RINGS.start(), BALL_RINGS.end()));
                }
                if self.h < 2.0 * MIN_R {
                    return Some("Шар слишком низкий — сделайте его выше".into());
                }
            }
        }
        None
    }

    fn pieces(&self) -> Vec<Piece> {
        let n = self.steps();
        let mut out = Vec::new();
        match self.kind {
            Kind::Pipe => {
                let (rx, ry, t) = (self.r[0], self.r[1], self.wall);
                let round = self.snaps();
                for k in 0..n {
                    let mut pts = Vec::new();
                    for (kk, a) in [(k, self.angle(k)), (k + 1, self.angle(k + 1))] {
                        for (outer, (ax, ay)) in [(true, (rx, ry)), (false, (rx - t, ry - t))] {
                            for (j, z) in [(0, 0.0), (1, self.h)] {
                                pts.push((self.corner(round, a, ax, ay, z), Tag { outer, k: kk % self.sides as usize, j }));
                            }
                        }
                    }
                    out.push(Piece { pts });
                }
            }
            Kind::Dome => {
                let m = self.rings as usize;
                let ring = |j: usize, r: f64, h: f64| -> (f64, f64) {
                    if j == m {
                        return (0.0, h);
                    }
                    let f = FRAC_PI_2 * j as f64 / m as f64;
                    (r * f.cos(), h * f.sin())
                };
                let (r, h) = (self.r[0], self.h);
                if self.wall <= 0.0 {
                    for j in 0..m {
                        let mut pts = Vec::new();
                        for jj in [j, j + 1] {
                            let (rho, z) = ring(jj, r, h);
                            if jj == m {
                                pts.push((self.frame.at([0.0, 0.0], z), Tag { outer: true, k: usize::MAX, j: jj }));
                                continue;
                            }
                            for k in 0..n {
                                pts.push((self.at(self.angle(k), rho, rho, z), Tag { outer: true, k, j: jj }));
                            }
                        }
                        out.push(Piece { pts });
                    }
                } else {
                    let (ri, hi) = (r - self.wall, h - self.wall);
                    for j in 0..m {
                        for k in 0..n {
                            let mut pts: Vec<(V3, Tag)> = Vec::new();
                            for jj in [j, j + 1] {
                                for (outer, (rr, hh)) in [(true, (r, h)), (false, (ri, hi))] {
                                    let (rho, z) = ring(jj, rr, hh);
                                    for kk in [k, (k + 1) % n] {
                                        let p = self.at(self.angle(kk), rho, rho, z);
                                        // the top ring of tiles meets in one point on each surface
                                        if !pts.iter().any(|q| dist(q.0, p) < 1e-6) {
                                            pts.push((p, Tag { outer, k: if jj == m { usize::MAX } else { kk }, j: jj }));
                                        }
                                    }
                                }
                            }
                            out.push(Piece { pts });
                        }
                    }
                }
            }
            Kind::Cone | Kind::Ball => {
                let (rx, ry) = (self.r[0], self.r[1]);
                for j in 0..self.levels() - 1 {
                    let mut pts = Vec::new();
                    for jj in [j, j + 1] {
                        let (rho, z) = self.ring(jj);
                        if self.point(jj) {
                            pts.push((self.frame.at([0.0, 0.0], z), Tag { outer: true, k: usize::MAX, j: jj }));
                            continue;
                        }
                        for k in 0..n {
                            pts.push((self.at(self.angle(k), rx * rho, ry * rho, z), Tag { outer: true, k, j: jj }));
                        }
                    }
                    out.push(Piece { pts });
                }
            }
        }
        out
    }

    /// Every corner of every piece, in the world.
    pub(crate) fn corners(&self) -> Vec<V3> {
        self.pieces().into_iter().flat_map(|p| p.pts.into_iter().map(|q| q.0)).collect()
    }

    pub fn count(&self) -> usize {
        match self.kind {
            Kind::Pipe => self.steps(),
            Kind::Dome if self.wall <= 0.0 => self.rings as usize,
            Kind::Dome => (self.rings as usize).saturating_mul(self.sides as usize),
            Kind::Cone => 1,
            Kind::Ball => self.rings as usize,
        }
    }

    /// Sides of all its pieces, as a build counts them: the top ring of a dome comes to a point, so its
    /// pieces have a side less.
    pub fn side_count(&self) -> usize {
        let (m, n) = (self.rings as usize, self.sides as usize);
        match self.kind {
            Kind::Dome if self.wall <= 0.0 => m.saturating_mul(n + 2).saturating_sub(1),
            Kind::Dome => self.count().saturating_mul(6).saturating_sub(n),
            Kind::Pipe => self.count().saturating_mul(6),
            Kind::Cone => n + 1 + (self.top > 0.0) as usize,
            // two rings end in a point
            Kind::Ball => m.saturating_mul(n + 2).saturating_sub(2),
        }
    }

    /// The pieces, the curved faces smoothed and textured on round, the joints between pieces hidden.
    pub fn solids(&self, material: &str, fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
        if let Some(w) = self.why_not_numbers() {
            return Err(w);
        }
        self.make(material, fresh)
    }

    /// The pieces, once the numbers are good: refused when one of them comes out a sliver.
    fn built(&self) -> Result<Vec<String>, String> {
        let mut id = 0;
        self.make("X", || {
            id += 1;
            id
        })
    }

    fn make(&self, material: &str, mut fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        let n = self.steps();
        let lengths = self.arc_lengths();
        for p in self.pieces() {
            let pts: Vec<V3> = p.pts.iter().map(|q| q.0).collect();
            let thin = match self.kind {
                Kind::Pipe => "Стенка слишком тонкая для стольких сторон — сделайте её толще или сторон меньше",
                Kind::Dome => "Кусок купола не вышел ровным — сделайте стенку тоньше, сторон или колец меньше",
                Kind::Cone => "Фигура не вышла ровной — сделайте её шире или выше",
                Kind::Ball => "Кусок шара не вышел ровным — сделайте шар больше или колец меньше",
            };
            let mut t = crate::reshape::solid_from_points(&pts, material, &mut fresh).ok_or(thin)?;
            if slimmest(&t) < MIN_PIECE {
                return Err(self.sliver());
            }
            for (i, kv) in crate::brushedit::side_kvs(&t.clone()).iter().enumerate() {
                let Some((nn, d)) = crate::polyblock::side_plane(kv) else { continue };
                let on: Vec<&(V3, Tag)> = p.pts.iter().filter(|q| (dot(nn, q.0) - d).abs() < 0.05).collect();
                if on.len() < 3 {
                    continue;
                }
                let same = |f: &dyn Fn(&Tag) -> usize| on.iter().all(|q| f(&q.1) == f(&on[0].1));
                let surface = same(&|t: &Tag| t.outer as usize);
                let level = same(&|t: &Tag| t.j);
                let mut ks: Vec<usize> = on.iter().map(|q| q.1.k).filter(|k| *k != usize::MAX).collect();
                ks.dedup();
                let step = ks.len() == 1;
                let set: Vec<(&str, String)> = if level {
                    // a cap of the pipe, the base of the dome, or a joint between rings
                    let j = on[0].1.j;
                    let shows = match self.kind {
                        Kind::Pipe | Kind::Cone => true,
                        Kind::Dome => j == 0,
                        Kind::Ball => false,
                    };
                    if shows { vec![] } else { vec![("material", NODRAW.to_string())] }
                } else if surface && !level {
                    let outer = on[0].1.outer;
                    let mut d = self.dress(&on, outer, &lengths, nn);
                    // a pyramid shows its edges
                    if self.kind == Kind::Cone && self.sides < 8 {
                        d.retain(|kv| kv.0 != "smoothing_groups");
                    }
                    d
                } else if step && !level {
                    // a joint between neighbours round the axis; an open pipe shows its two ends
                    let k = on.iter().map(|q| q.1.k).find(|k| *k != usize::MAX).unwrap_or(0);
                    let end = !self.whole() && (k == 0 || k == n);
                    if end { vec![] } else { vec![("material", NODRAW.to_string())] }
                } else {
                    vec![]
                };
                if !set.is_empty() {
                    t = crate::brushedit::set_side(&t, i, &set);
                }
            }
            out.push(t);
        }
        Ok(out)
    }

    /// Said when a piece comes out thinner than [`MIN_PIECE`]: fewer rings when they help.
    fn sliver(&self) -> String {
        match self.kind {
            Kind::Pipe => "Куски трубы выходят тоньше единицы — сделайте стенку толще, сторон меньше или трубу круглее".into(),
            Kind::Dome => {
                let fewer = (*RINGS.start()..self.rings).rev().find(|&m| {
                    let d = Round { rings: m, ..self.clone() };
                    d.why_not_numbers().is_none() && d.built().is_ok()
                });
                match fewer {
                    Some(m) => format!("Купол слишком низкий или мал для {} колец — поставьте не больше {m}", self.rings),
                    None if self.wall <= 0.0 => "Купол слишком низкий или маленький — сделайте его выше или шире".into(),
                    None => "Стенка купола выходит тоньше единицы — сделайте купол выше, сторон или колец меньше, или сплошным (0)".into(),
                }
            }
            Kind::Cone => "Фигура выходит тоньше единицы — сделайте её шире, выше или сторон меньше".into(),
            Kind::Ball => "Куски шара выходят тоньше единицы — сделайте шар больше или колец меньше".into(),
        }
    }

    /// Lengths round the outer and inner surface at each level up to each step, for textures that run on.
    fn arc_lengths(&self) -> Vec<[Vec<f64>; 2]> {
        let levels = self.levels();
        let n = self.steps();
        (0..levels)
            .map(|j| {
                [true, false].map(|outer| {
                    let mut s = vec![0.0];
                    for k in 0..n {
                        let (a, b) = (self.surface_point(outer, k, j), self.surface_point(outer, k + 1, j));
                        s.push(s[k] + dist(a, b));
                    }
                    s
                })
            })
            .collect()
    }

    fn surface_point(&self, outer: bool, k: usize, j: usize) -> V3 {
        let t = if outer { 0.0 } else { self.wall };
        match self.kind {
            Kind::Pipe => {
                self.corner(self.snaps(), self.angle(k), self.r[0] - t, self.r[1] - t, if j == 0 { 0.0 } else { self.h })
            }
            Kind::Dome => {
                let m = self.rings as usize;
                let f = FRAC_PI_2 * j as f64 / m as f64;
                let (r, h) = (self.r[0] - t, self.h - t);
                let (rho, z) = if j == m { (0.0, h) } else { (r * f.cos(), h * f.sin()) };
                self.at(self.angle(k), rho, rho, z)
            }
            Kind::Cone | Kind::Ball => {
                let (rho, z) = self.ring(j);
                self.at(self.angle(k), self.r[0] * rho, self.r[1] * rho, z)
            }
        }
    }

    /// Texture axes of a curved face: across along the ring, running on from the neighbour, down along the
    /// surface; seen from inside it does not come out mirrored.
    fn dress(&self, on: &[&(V3, Tag)], outer: bool, lengths: &[[Vec<f64>; 2]], n: V3) -> Vec<(&'static str, String)> {
        // the ring the face starts from; a point has no step round
        let j = on.iter().filter(|q| q.1.k != usize::MAX).map(|q| q.1.j).min().unwrap_or(0);
        let k = on.iter().filter(|q| q.1.j == j && q.1.k != usize::MAX).map(|q| q.1.k).collect::<Vec<_>>();
        let (Some(&k0), Some(&k1)) = (k.iter().min(), k.iter().max()) else { return vec![("smoothing_groups", "1".into())] };
        // the step that wraps round comes last
        let k0 = if k1 - k0 > 1 { k1 } else { k0 };
        let a = self.surface_point(outer, k0, j);
        let b = self.surface_point(outer, k0 + 1, j);
        // in a mirrored frame the steps go round the other way
        let f = &self.frame;
        let hand = dot([f.u[1] * f.v[2] - f.u[2] * f.v[1], f.u[2] * f.v[0] - f.u[0] * f.v[2], f.u[0] * f.v[1] - f.u[1] * f.v[0]], f.n).signum();
        let side = if outer { hand } else { -hand };
        let u = unit(sub(b, a)).map(|x| x * side);
        // down the face, across u
        let c = unit([n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]]);
        let v = if dot(c, self.frame.n) > 0.0 { c.map(|x| -x) } else { c };
        let s = lengths.get(j).map_or(0.0, |l| l[!outer as usize].get(k0).copied().unwrap_or(0.0));
        // how far up the surface this ring is, so the rings of a dome go on from each other
        let up: f64 = (0..j).map(|i| dist(self.surface_point(outer, k0, i), self.surface_point(outer, k0, i + 1))).sum();
        let scale = crate::build::geom::TEX_SCALE;
        let uoff = (side * s - dot(a, u)) / scale;
        let voff = (-up - dot(a, v)) / scale;
        let f = |x: f64| crate::brushedit::fmt(x, 4);
        vec![
            ("uaxis", format!("[{} {} {} {}] {scale}", f(u[0]), f(u[1]), f(u[2]), f(uoff))),
            ("vaxis", format!("[{} {} {} {}] {scale}", f(v[0]), f(v[1]), f(v[2]), f(voff))),
            ("smoothing_groups", "1".into()),
        ]
    }

    /// The edges of the block for the ghost: its rings and the lines between them.
    pub fn ghost(&self) -> Vec<(V3, V3)> {
        let mut out = Vec::new();
        if !self.sane() {
            return out;
        }
        let n = self.steps();
        let levels = self.levels();
        let surfaces: &[bool] = if self.wall > 0.0 { &[true, false] } else { &[true] };
        for &outer in surfaces {
            for j in 0..levels {
                for k in 0..n {
                    out.push((self.surface_point(outer, k, j), self.surface_point(outer, k + 1, j)));
                }
            }
            for k in 0..=n {
                if self.whole() && k == n {
                    break;
                }
                for j in 0..levels - 1 {
                    out.push((self.surface_point(outer, k, j), self.surface_point(outer, k, j + 1)));
                }
            }
        }
        if !self.whole() {
            for k in [0, n] {
                for j in 0..levels {
                    out.push((self.surface_point(true, k, j), self.surface_point(false, k, j)));
                }
            }
        }
        out
    }

    /// The analytic volume of the shape the pieces stand for.
    pub fn true_volume(&self) -> f64 {
        use std::f64::consts::PI;
        match self.kind {
            Kind::Pipe => {
                let t = self.wall;
                PI * (self.r[0] * self.r[1] - (self.r[0] - t) * (self.r[1] - t)) * self.h * self.arc as f64 / 360.0
            }
            Kind::Dome => {
                let full = 2.0 / 3.0 * PI * self.r[0] * self.r[0] * self.h;
                if self.wall <= 0.0 {
                    full
                } else {
                    let (r, h) = (self.r[0] - self.wall, self.h - self.wall);
                    full - 2.0 / 3.0 * PI * r * r * h
                }
            }
            // the pieces' own solid: frustums over the polygon of the rings
            Kind::Cone | Kind::Ball => {
                let n = self.sides as f64;
                let base = n / 2.0 * self.r[0] * self.r[1] * (TAU / n).sin();
                (0..self.levels() - 1)
                    .map(|j| {
                        let ((a, za), (b, zb)) = (self.ring(j), self.ring(j + 1));
                        let (sa, sb) = (base * a * a, base * b * b);
                        (zb - za) / 3.0 * (sa + sb + (sa * sb).sqrt())
                    })
                    .sum()
            }
        }
    }

    /// Said on the card when the block takes a noticeable part of what a build accepts for the whole map.
    pub fn heavy(&self) -> Option<String> {
        let limit = |id: &str| crate::limits::DEFS.iter().find(|d| d.id == id).and_then(|d| d.limit).unwrap_or(u64::MAX) as f64;
        let (bl, sl) = (limit("brushes"), limit("brushsides"));
        let (b, s) = (self.count() as f64, self.side_count() as f64);
        let share = (b / bl).max(s / sl);
        (share > HEAVY_SHARE).then(|| {
            let pct = crate::names::num(share * 100.0, 1);
            let what = match self.kind {
                Kind::Pipe | Kind::Cone => "сторон",
                Kind::Dome | Kind::Ball => "сторон или колец",
            };
            format!(
                "Тяжёлый: {} кусков, {} сторон — {pct} % того, что сборка примет на всю карту ({} блоков, {} сторон). Меньше {what} — легче.",
                self.count(),
                self.side_count(),
                crate::limits::fmt_n(bl),
                crate::limits::fmt_n(sl)
            )
        })
    }
}

fn num(v: f64) -> String {
    crate::build::geom::fmt(v)
}

pub fn format(r: &Round) -> String {
    let v = |a: V3| a.map(|x| crate::brushedit::fmt(x, 9)).join(",");
    let f = &r.frame;
    let top = if r.kind == Kind::Cone { format!(" p={}", crate::brushedit::fmt(r.top, 6)) } else { String::new() };
    format!(
        "round1 k={} r={},{} h={} n={} m={} t={} a={}{top} f={};{};{};{}",
        r.kind.code(),
        num(r.r[0]),
        num(r.r[1]),
        num(r.h),
        r.sides,
        r.rings,
        num(r.wall),
        r.arc,
        v(f.o),
        v(f.u),
        v(f.v),
        v(f.n)
    )
}

pub fn parse(s: &str) -> Option<Round> {
    let mut it = s.split_whitespace();
    if it.next()? != "round1" {
        return None;
    }
    let nums = |t: &str| t.split(',').map(|x| x.trim().parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>();
    let (mut kind, mut r, mut h, mut sides, mut rings, mut wall, mut arc, mut frame, mut top) = (None, None, None, None, DEFAULT_RINGS, 0.0, 360, None, 0.0);
    for tok in it {
        let (k, v) = tok.split_once('=')?;
        match k {
            "k" => kind = Kind::of(v),
            "r" => r = nums(v).filter(|n| n.len() == 2).map(|n| [n[0], n[1]]),
            "h" => h = v.parse().ok(),
            "n" => sides = v.parse().ok(),
            "m" => rings = v.parse().ok()?,
            "t" => wall = v.parse().ok()?,
            "a" => arc = v.parse().ok()?,
            "p" => top = v.parse().ok()?,
            "f" => {
                let a: Vec<V3> = v.split(';').map(|q| nums(q).filter(|n| n.len() == 3).map(|n| [n[0], n[1], n[2]])).collect::<Option<Vec<V3>>>()?;
                if a.len() != 4 {
                    return None;
                }
                frame = Some(Frame { o: a[0], u: a[1], v: a[2], n: a[3] });
            }
            _ => {}
        }
    }
    let r = Round { kind: kind?, frame: frame?, r: r?, h: h?, sides: sides?, rings, wall, arc, top };
    let f = &r.frame;
    let unit_axes = [f.u, f.v, f.n].iter().all(|a| (dot(*a, *a) - 1.0).abs() < 1e-3);
    (r.sane() && unit_axes && r.r[0] > 0.0 && r.r[1] > 0.0 && r.h > 0.0 && r.wall >= 0.0).then_some(r)
}

/// The round block in a brush entity's keyvalues, if it still is one.
pub fn recipe_of(kv: &[(String, String)]) -> Option<Round> {
    kv.iter().find(|(k, _)| k == KEY).and_then(|(_, v)| parse(v))
}

/// Whether a brush entity is an outline or a round block still made from its recipe.
pub fn shaped(kv: &[(String, String)]) -> bool {
    crate::polyblock::recipe_of(kv).is_some() || recipe_of(kv).is_some() || kv.iter().any(|(k, v)| k == crate::textblock::KEY && v != crate::textblock::PLAIN)
}

/// The entity's block is cut or reshaped: it keeps its pieces but no longer its recipe.
pub fn make_plain(h: &mut crate::doc::Head) {
    for key in [crate::polyblock::KEY, KEY, crate::figure::KEY, crate::textblock::KEY] {
        if h.get(key).is_some() {
            h.set(key, crate::polyblock::PLAIN.to_string());
        }
    }
}

/// How far (units) a corner may stand off the rebuilt one: a free turn writes the pieces through rounded corners.
const FIT: f64 = 1.0;

/// Whether `texts` still are the pieces the recipe makes, piece for piece.
pub fn fits(r: &Round, texts: &[&str]) -> bool {
    r.why_not_numbers().is_none() && r.built().is_ok_and(|made| crate::polyblock::same_pieces(&made, texts, FIT))
}

/// How thin a closed piece is: the least of its depth behind each face and of the distance between two
/// of its corners.
fn slimmest(t: &str) -> f64 {
    let cs = crate::reshape::corners(t);
    let mut least = f64::MAX;
    for kv in crate::brushedit::side_kvs(t) {
        if let Some((n, d)) = crate::polyblock::side_plane(&kv) {
            least = least.min(cs.iter().map(|c| d - dot(n, *c)).fold(0.0, f64::max));
        }
    }
    for (i, a) in cs.iter().enumerate() {
        // corners nearer than this are one corner, met by its faces a little apart in the file's numbers
        for b in cs[i + 1..].iter().filter(|b| dist(*a, **b) > 0.1) {
            least = least.min(dist(*a, *b));
        }
    }
    least
}

/// The recipe after the block moved rigidly by `m`: its frame goes along.
pub fn moved(r: &Round, m: &Rigid) -> Round {
    Round { frame: r.frame.moved(m), ..r.clone() }
}

/// A brush entity's keys after all its blocks moved by `m`.
pub fn carry(h: &mut crate::doc::Head, m: &Rigid) {
    let Some(r) = h.get(KEY).and_then(parse) else { return };
    h.set(KEY, format(&moved(&r, m)));
}

/// `new`, a piece of the rebuilt block, dressed like the old pieces: a side on the very plane of an old one
/// takes its whole look, a side facing the same way as an old one takes its material; hidden joints stay
/// hidden and give nothing.
pub fn repaint(new: &str, old: &[&str]) -> String {
    let tool = |kv: &[(String, String)]| kv.iter().any(|(k, m)| k == "material" && m.to_ascii_uppercase().starts_with("TOOLS/"));
    let olds: Vec<((V3, f64), Vec<(String, String)>)> = old.iter().flat_map(|t| crate::brushedit::side_kvs(t)).filter(|kv| !tool(kv)).filter_map(|kv| crate::polyblock::side_plane(&kv).map(|p| (p, kv))).collect();
    let mut out = new.to_string();
    for (i, kv) in crate::brushedit::side_kvs(new).iter().enumerate() {
        if tool(kv) {
            continue;
        }
        let Some((n, d)) = crate::polyblock::side_plane(kv) else { continue };
        let Some((pl, like)) = olds.iter().filter(|((m, _), _)| dot(n, *m) > 0.9999).min_by(|a, b| (a.0 .1 - d).abs().total_cmp(&(b.0 .1 - d).abs())) else { continue };
        let keys: &[&str] = if (pl.1 - d).abs() < 0.01 { &["material", "uaxis", "vaxis", "rotation", "lightmapscale"] } else { &["material", "lightmapscale"] };
        let set: Vec<(&str, String)> = keys.iter().filter_map(|k| like.iter().find(|(kk, _)| kk == k).map(|(_, v)| (*k, v.clone()))).collect();
        out = crate::brushedit::set_side(&out, i, &set);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> impl FnMut() -> u64 {
        let mut n = 0;
        move || {
            n += 1;
            n
        }
    }

    fn vol(s: &[String]) -> f64 {
        s.iter().map(|t| crate::reshape::volume(t).unwrap()).sum()
    }

    fn mats(s: &[String]) -> Vec<String> {
        s.iter().flat_map(|t| crate::brushedit::side_kvs(t)).filter_map(|kv| kv.iter().find(|(k, _)| k == "material").map(|x| x.1.clone())).collect()
    }

    fn pipe(arc: u32) -> Round {
        Round::new(Kind::Pipe, [-128.0, -128.0, 0.0], [128.0, 128.0, 0.0], 192.0, 12, 4, 16.0, arc)
    }

    #[test]
    fn a_pipe_is_closed_convex_wedges_on_whole_units() {
        for arc in [360, 180, 90] {
            let p = pipe(arc);
            let s = p.solids("DEV/DEV_MEASUREGENERIC01B", ids()).unwrap();
            assert_eq!(s.len(), (12 * arc / 360) as usize);
            assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
            assert!(s.iter().flat_map(|t| crate::reshape::corners(t)).all(|c| c.iter().all(|x| (x - x.round()).abs() < 1e-6)), "whole corners");
            let v = vol(&s);
            let want = p.true_volume();
            assert!(v < want && v > want * 0.93, "{arc}: {v} of {want}");
            let nodraw = mats(&s).iter().filter(|m| *m == NODRAW).count();
            // every joint between two neighbours is hidden on both sides; an open pipe shows its ends
            let joints = if arc == 360 { 12 } else { 12 * arc as usize / 360 - 1 };
            assert_eq!(nodraw, 2 * joints, "{arc}");
            assert!(fits(&p, &s.iter().map(String::as_str).collect::<Vec<_>>()));
        }
    }

    #[test]
    fn curved_faces_are_smoothed_and_their_texture_runs_on() {
        let p = pipe(360);
        let s = p.solids("X", ids()).unwrap();
        let mut seen = 0;
        for t in &s {
            for kv in crate::brushedit::side_kvs(t) {
                let get = |k: &str| kv.iter().find(|(a, _)| a == k).map(|x| x.1.clone()).unwrap();
                if get("smoothing_groups") == "1" {
                    seen += 1;
                    let u: Vec<f64> = get("uaxis").split(|c: char| c == '[' || c == ']' || c == ' ').filter_map(|x| x.parse().ok()).collect();
                    assert!(u[2].abs() < 1e-9, "the texture runs level round the pipe: {u:?}");
                }
            }
        }
        assert_eq!(seen, 24, "outer and inner face of each wedge");
        // the u coordinate where two neighbouring outer faces meet is the same on both
        let u_at = |t: &str, p: V3| -> Vec<f64> {
            crate::brushedit::side_kvs(t)
                .iter()
                .filter(|kv| kv.iter().any(|(k, v)| k == "smoothing_groups" && v == "1"))
                .filter_map(|kv| {
                    let (n, d) = crate::polyblock::side_plane(kv)?;
                    ((dot(n, p) - d).abs() < 0.01).then(|| {
                        let u: Vec<f64> = kv.iter().find(|(k, _)| k == "uaxis").unwrap().1.split(|c: char| c == '[' || c == ']' || c == ' ').filter_map(|x| x.parse().ok()).collect();
                        dot([u[0], u[1], u[2]], p) / u[4] + u[3]
                    })
                })
                .collect()
        };
        let edge = p.pieces()[1].pts[0].0;
        let mut us = u_at(&s[0], edge);
        us.extend(u_at(&s[1], edge));
        assert!(us.len() >= 2 && us.windows(2).all(|w| (w[0] - w[1]).abs() < 0.6), "{us:?}");
    }

    #[test]
    fn a_dome_solid_and_hollow() {
        let solid = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 12, 4, 0.0, 360);
        let s = solid.solids("X", ids()).unwrap();
        assert_eq!(s.len(), 4);
        assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
        let v = vol(&s);
        assert!(v < solid.true_volume() && v > solid.true_volume() * 0.8, "{v} of {}", solid.true_volume());
        assert_eq!(mats(&s).iter().filter(|m| *m == NODRAW).count(), 6, "the three joints between rings, both sides");
        let hollow = Round { wall: 16.0, ..solid.clone() };
        let s = hollow.solids("X", ids()).unwrap();
        assert_eq!(s.len(), 48);
        assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
        let v = vol(&s);
        assert!(v < hollow.true_volume() * 1.02 && v > hollow.true_volume() * 0.8, "{v} of {}", hollow.true_volume());
        assert!(fits(&hollow, &s.iter().map(String::as_str).collect::<Vec<_>>()));
        assert!(!fits(&solid, &s.iter().map(String::as_str).collect::<Vec<_>>()));
        for n in SIDES {
            for m in RINGS {
                for t in [0.0, 8.0, 32.0] {
                    let d = Round { sides: n, rings: m, wall: t, ..solid.clone() };
                    let s = d.solids("X", ids());
                    assert!(s.is_ok(), "{n} sides, {m} rings, wall {t}: {s:?}");
                }
            }
        }
    }

    #[test]
    fn the_recipe_reads_back_and_follows_the_block() {
        let p = pipe(180);
        assert_eq!(parse(&format(&p)), Some(p.clone()));
        let m = Rigid::rot_z(90.0, [0.0, 0.0, 0.0]);
        let q = moved(&p, &m);
        let before = p.solids("X", ids()).unwrap();
        let turned: Vec<String> = before.iter().map(|t| crate::brushedit::transform(t, &m)).collect();
        assert!(fits(&q, &turned.iter().map(String::as_str).collect::<Vec<_>>()));
        assert!(!fits(&p, &turned.iter().map(String::as_str).collect::<Vec<_>>()));
        assert!(Round { wall: 200.0, ..p.clone() }.why_not().is_some());
        assert!(Round { sides: 10, ..p }.why_not().is_some());
    }

    /// Every wedge is a closed convex piece whose corners are exactly the eight it was made from, so no face
    /// was bent by the snapping: all sides, cuts, walls, at a small and a large radius.
    #[test]
    fn snapped_wedges_keep_flat_faces() {
        let mut snapped = 0;
        for n in SIDES {
            for (arc, _) in ARCS {
                for r in [10.0, 13.0, 37.0, 100.0, 1000.0] {
                    for wall in [2.0, 3.0, 8.0, 16.0, 64.0] {
                        let p = Round::new(Kind::Pipe, [-r, -r * 0.8, 0.0], [r, r * 0.8, 0.0], 64.0, n, 4, wall, arc);
                        if p.why_not().is_some() {
                            continue;
                        }
                        snapped += p.snaps() as usize;
                        let s = p.solids("X", ids()).unwrap_or_else(|e| panic!("{n} {arc} {r} {wall}: {e}"));
                        for (t, piece) in s.iter().zip(p.pieces()) {
                            assert!(crate::freecut::fault(t).is_none(), "{n} {arc} {r} {wall}");
                            let cs = crate::reshape::corners(t);
                            assert_eq!(cs.len(), 8, "{n} {arc} {r} {wall}: {cs:?}");
                            assert!(piece.pts.iter().all(|q| cs.iter().any(|c| dist(*c, q.0) < 1e-3)), "{n} {arc} {r} {wall}: a corner left its face");
                            if p.snaps() {
                                assert!(cs.iter().all(|c| c.iter().all(|x| (x - x.round()).abs() < 1e-6)));
                            }
                        }
                    }
                }
            }
        }
        assert!(snapped > 200, "most pipes snap: {snapped}");
    }

    /// Turned 30 degrees and then made taller and thicker on the card: every corner is the turned corner of
    /// the pipe snapped in its own frame, within a unit of the turned circle; the dome the same.
    #[test]
    fn a_turn_by_any_angle_keeps_the_shape() {
        let p = pipe(360);
        let m = Rigid::rot_z(30.0, [0.0, 0.0, 0.0]);
        let q = moved(&p, &m);
        assert!(q.snaps());
        let turned: Vec<String> = p.solids("X", ids()).unwrap().iter().map(|t| crate::brushedit::transform(t, &m)).collect();
        assert!(fits(&q, &turned.iter().map(String::as_str).collect::<Vec<_>>()));
        let taller = Round { h: 256.0, wall: 24.0, ..q.clone() };
        let s = taller.solids("X", ids()).unwrap();
        let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let (mut want, mut circle) = (Vec::new(), Vec::new());
        for k in 0..12 {
            let a = taller.angle(k);
            for r in [128.0, 104.0] {
                let ([x, y], (ex, ey)) = (local(a, r, r), (r * a.cos(), r * a.sin()));
                for z in [0.0, 256.0] {
                    want.push([x * c - y * sn, x * sn + y * c, z]);
                    circle.push([ex * c - ey * sn, ex * sn + ey * c, z]);
                }
            }
        }
        for t in &s {
            assert!(crate::freecut::fault(t).is_none());
            for cc in crate::reshape::corners(t) {
                assert!(want.iter().any(|w| dist(*w, cc) < 1e-3), "a corner off its snapped turned place: {cc:?}");
                assert!(circle.iter().any(|w| dist(*w, cc) < 1.0), "a corner far from the turned circle: {cc:?}");
            }
        }
        // the card's rebuild right after the turn gives back the turned pieces
        let again = q.solids("X", ids()).unwrap();
        for (a, b) in again.iter().zip(&turned) {
            let (ca, cb) = (crate::reshape::corners(a), crate::reshape::corners(b));
            assert!(ca.iter().all(|x| cb.iter().any(|y| dist(*x, *y) < 1e-3)));
        }
        let back = moved(&q, &Rigid::rot_z(-30.0, [0.0, 0.0, 0.0]));
        assert!(back.snaps(), "turned back square it snaps again: {:?}", back.frame);
        let d = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 12, 4, 16.0, 360);
        let dt = moved(&d, &m);
        let ds: Vec<String> = d.solids("X", ids()).unwrap().iter().map(|t| crate::brushedit::transform(t, &m)).collect();
        assert!(fits(&dt, &ds.iter().map(String::as_str).collect::<Vec<_>>()));
        let lower = Round { h: 128.0, ..dt };
        assert!(lower.solids("X", ids()).unwrap().iter().all(|t| crate::freecut::fault(t).is_none()));
    }

    fn strs(s: &[String]) -> Vec<&str> {
        s.iter().map(String::as_str).collect()
    }

    /// Pieces missing, doubled or split are not the block the recipe makes, though as many pieces with
    /// nearly the same volume and every corner on a corner of the recipe may be left.
    #[test]
    fn pieces_gone_doubled_or_split_do_not_fit() {
        let d = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 16, 6, 16.0, 360);
        let mut s = d.solids("X", ids()).unwrap();
        assert!(fits(&d, &strs(&s)));
        // the top ring of tiles: drop one, split the next through its own corners
        let top = d.pieces().into_iter().skip(5 * 16).collect::<Vec<_>>();
        let q: Vec<V3> = top[1].pts.iter().map(|x| x.0).collect();
        assert_eq!(q.len(), 6);
        let a = crate::reshape::solid_from_points(&[q[0], q[1], q[4], q[2]], "X", ids()).unwrap();
        let b = crate::reshape::solid_from_points(&[q[1], q[4], q[2], q[3], q[5]], "X", ids()).unwrap();
        let split = crate::reshape::volume(&a).unwrap() + crate::reshape::volume(&b).unwrap();
        let tile = crate::reshape::volume(&s[5 * 16 + 1]).unwrap();
        assert!((split - tile).abs() < tile * 1e-4, "{split} of {tile}: {q:?}");
        s.remove(5 * 16 + 1);
        s.remove(5 * 16);
        s.push(a);
        s.push(b);
        assert_eq!(s.len(), 16 * 6);
        assert!(!fits(&d, &strs(&s)), "a tile gone and one split");
        let p = pipe(360);
        let mut w = p.solids("X", ids()).unwrap();
        w[0] = w[1].clone();
        assert!(!fits(&p, &strs(&w)), "wedge 0 gone, wedge 1 twice");
    }

    /// The thinnest a piece is across any of its faces, and its shortest edge.
    fn slimmest(s: &[String]) -> (f64, f64) {
        let mut thin = f64::MAX;
        let mut edge = f64::MAX;
        for t in s {
            let cs = crate::reshape::corners(t);
            for kv in crate::brushedit::side_kvs(t) {
                let (n, d) = crate::polyblock::side_plane(&kv).unwrap();
                thin = thin.min(cs.iter().map(|c| d - dot(n, *c)).fold(0.0, f64::max));
            }
            for (i, a) in cs.iter().enumerate() {
                for b in &cs[i + 1..] {
                    if dist(*a, *b) > 0.1 {
                        edge = edge.min(dist(*a, *b));
                    }
                }
            }
        }
        (thin, edge)
    }

    /// Too low, too flat or too small for its rings, sides and wall: refused with a reason, never made with
    /// pieces thinner than a unit.
    #[test]
    fn slivers_are_refused() {
        let dome = |r: f64, h: f64, n: u32, m: u32, t: f64| Round::new(Kind::Dome, [-r, -r, 0.0], [r, r, 0.0], h, n, m, t, 360);
        // 2 high its top cap would be 0.04 high, and no count of rings helps
        assert!(dome(128.0, 2.0, 12, 8, 0.0).why_not().is_some_and(|w| w.contains("низкий")));
        // 8 high three rings still fit
        let why = dome(128.0, 8.0, 12, 8, 0.0).why_not().unwrap_or_default();
        assert!(why.contains("не больше 3"), "{why}");
        assert!(dome(128.0, 8.0, 12, 3, 0.0).why_not().is_none());
        for d in [dome(1024.0, 4.0, 12, 4, 2.0), dome(8.0, 8.0, 24, 4, 6.0)] {
            assert!(d.why_not().is_some(), "{d:?}: {:?}", d.solids("X", ids()).map(|s| slimmest(&s)));
        }
        // 1280 × 16 with a wall of 2: its snapped wedges stay a unit thick; made only so
        let flat = Round::new(Kind::Pipe, [-640.0, -8.0, 0.0], [640.0, 8.0, 0.0], 64.0, 24, 4, 2.0, 360);
        assert!(flat.why_not().is_some() || slimmest(&flat.solids("X", ids()).unwrap()).0 >= 1.0);
        // whatever is let through has no piece thinner than a unit
        for n in SIDES {
            for (r, h) in [(8.0, 8.0), (16.0, 4.0), (64.0, 3.0), (128.0, 2.0), (192.0, 192.0), (1024.0, 6.0)] {
                for m in RINGS {
                    for t in [0.0, 2.0, 6.0, 16.0] {
                        let d = dome(r, h, n, m, t);
                        if d.why_not().is_none() {
                            let (thin, edge) = slimmest(&d.solids("X", ids()).unwrap());
                            assert!(thin >= 1.0 && edge >= 1.0, "{d:?}: {thin} {edge}");
                        }
                    }
                }
            }
            for (rx, ry) in [(640.0, 8.0), (300.0, 20.0), (128.0, 128.0), (64.0, 24.0), (10.0, 8.0)] {
                for t in [2.0, 3.0, 6.0] {
                    for (arc, _) in ARCS {
                        let p = Round::new(Kind::Pipe, [-rx, -ry, 0.0], [rx, ry, 0.0], 64.0, n, 4, t, arc);
                        if p.why_not().is_none() {
                            let (thin, edge) = slimmest(&p.solids("X", ids()).unwrap());
                            assert!(thin >= 1.0 && edge >= 1.0, "{p:?}: {thin} {edge}");
                        }
                    }
                }
            }
        }
    }

    /// A damaged recipe reads as none, and whatever numbers a recipe holds its counts, ghost and weight
    /// never panic.
    #[test]
    fn damaged_recipes_are_safe() {
        let good = format(&pipe(360));
        for (from, to) in [(" n=12", " n=0"), (" m=4", " m=0"), (" h=192", " h=NaN"), (" r=128,128", " r=inf,128"), (" n=12", " n=4000000000"), (" a=360", " a=4000000000"), (" t=16", " t=-1")] {
            let bad = good.replacen(from, to, 1);
            assert_ne!(bad, good, "{from}");
            assert_eq!(parse(&bad), None, "{bad}");
        }
        for (sides, rings, arc) in [(0, 0, 0), (3, 1, 90), (u32::MAX, u32::MAX, u32::MAX)] {
            for kind in [Kind::Pipe, Kind::Dome] {
                let r = Round { kind, sides, rings, arc, ..pipe(360) };
                let _ = (r.count(), r.side_count(), r.heavy(), r.why_not());
            }
        }
    }

    /// The count of sides the weight uses is the count the pieces have.
    #[test]
    fn side_count_is_the_sides_made() {
        let d = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 16, 6, 0.0, 360);
        for r in [pipe(360), pipe(90), d.clone(), Round { wall: 16.0, ..d }] {
            let s = r.solids("X", ids()).unwrap();
            let made: usize = s.iter().map(|t| crate::brushedit::side_kvs(t).len()).sum();
            assert_eq!(r.side_count(), made, "{r:?}");
        }
    }

    /// Seen from outside (and from inside) the texture of a curved face is not mirrored, mirrored block or not.
    #[test]
    fn a_mirrored_block_keeps_its_texture_unmirrored() {
        let hand = |s: &[String]| -> Vec<f64> {
            s.iter()
                .flat_map(|t| crate::brushedit::side_kvs(t))
                .filter(|kv| kv.iter().any(|(k, v)| k == "smoothing_groups" && v == "1"))
                .map(|kv| {
                    let ax = |k: &str| -> V3 {
                        let v: Vec<f64> = kv.iter().find(|(a, _)| a == k).unwrap().1.split(|c: char| c == '[' || c == ']' || c == ' ').filter_map(|x| x.parse().ok()).collect();
                        [v[0], v[1], v[2]]
                    };
                    let (u, v) = (ax("uaxis"), ax("vaxis"));
                    let n = crate::polyblock::side_plane(&kv).unwrap().0;
                    dot([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]], n)
                })
                .collect()
        };
        let mut mirror = Rigid::translate([0.0; 3]);
        mirror.r = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let d = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 12, 4, 16.0, 360);
        for r in [pipe(360), pipe(180), d] {
            let plain = hand(&r.solids("X", ids()).unwrap());
            let back = hand(&moved(&r, &mirror).solids("X", ids()).unwrap());
            assert!(plain.iter().all(|x| *x < -0.99), "{r:?}: {plain:?}");
            assert!(back.iter().all(|x| *x < -0.99), "mirrored {r:?}: {back:?}");
        }
    }

    /// Round the seam the last step's angle is the first one's, so the corners there are the very same.
    #[test]
    fn the_seam_closes_exactly() {
        for n in SIDES {
            // a pipe too small to snap keeps its exact corners
            let p = Round::new(Kind::Pipe, [-9.3, -9.1, 0.0], [9.3, 9.1, 0.0], 64.0, n, 4, 2.0, 360);
            assert_eq!(p.angle(p.steps()).to_bits(), p.angle(0).to_bits(), "{n}");
            let ps = p.pieces();
            let (last, first) = (&ps[ps.len() - 1].pts, &ps[0].pts);
            for (a, b) in last[4..].iter().zip(&first[..4]) {
                assert_eq!(a.0.map(f64::to_bits), b.0.map(f64::to_bits), "{n} sides: {a:?} {b:?}");
            }
        }
    }

    #[test]
    fn heavy_only_when_big() {
        let d = Round::new(Kind::Dome, [-192.0, -192.0, 0.0], [192.0, 192.0, 0.0], 192.0, 12, 4, 16.0, 360);
        assert!(d.heavy().is_none());
        assert!(Round { sides: 24, rings: 8, ..d }.heavy().is_some());
    }
}
