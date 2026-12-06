//! «Фигуры»: blocks that start out as a ready shape — a triangle, a rhombus, a star, an arch, a pyramid, a
//! ball… — drawn by one drag of their footprint. A flat shape is an outline stood up (`polyblock`), so its
//! corners, turns, copies and cuts work as they do for any outline block; a pyramid, a cone or a ball is a
//! round block (`roundblock`). The entity keeps the shape's own numbers in [`KEY`] beside the recipe it was
//! built from: while that recipe is exactly what the numbers make, the card changes the numbers and rebuilds
//! the block; after a corner edit or a cut it is an ordinary outline block or build, as it would be anyway.
//!
//! A shape lies in its frame: the footprint is `0..w` along u and `0..d` along v, the block stands `0..h`
//! along n. On the ground u, v are the world's x, y; on a wall they are the wall's; an arch drawn on the
//! ground stands up: its u runs along the longer side of the footprint, v up and n across.

use crate::brushedit::Rigid;
use crate::build::geom::{V2, V3};
use crate::polyblock::{self, Frame, Recipe};
use crate::roundblock::{self, Round};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

pub const KEY: &str = "rh_figure";
/// Smallest side of a footprint, units.
pub const MIN_SIDE: f64 = 8.0;
/// How far from the middle a map reaches (Source's ±16384, with room for a map moved off it).
pub const REACH: f64 = 32768.0;
/// How far (units) a corner of the recipe may stand off the one the numbers make and still be that shape.
const SAME: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Tri,
    Rhomb,
    Trap,
    Poly,
    Star,
    Arrow,
    Cross,
    Sector,
    Arch,
    Pyr,
    Frustum,
    Cone,
    Ball,
}

/// One number of a shape on the card: which of `n`, `a`, `b` it is, its words, range and first value.
pub struct Num {
    pub key: char,
    pub label: &'static str,
    pub tip: &'static str,
    pub unit: &'static str,
    pub lo: f64,
    pub hi: f64,
    pub first: f64,
}

const fn num(key: char, label: &'static str, tip: &'static str, unit: &'static str, lo: f64, hi: f64, first: f64) -> Num {
    Num { key, label, tip, unit, lo, hi, first }
}

const TRI: [Num; 1] = [num('a', "Вершина", "Где над основанием стоит верхний угол: 0 — над левым краем, 50 — посередине, 100 — над правым", " %", 0.0, 100.0, 50.0)];
const TRAP: [Num; 1] = [num('a', "Верх", "Ширина верхней стороны: доля от нижней", " %", 10.0, 90.0, 50.0)];
const POLY: [Num; 1] = [num('n', "Углов", "Сколько углов у многоугольника", "", 3.0, 16.0, 6.0)];
const STAR: [Num; 2] = [
    num('n', "Лучей", "Сколько лучей у звезды", "", 3.0, 12.0, 5.0),
    num('a', "Впадины", "Насколько далеко от середины углы между лучами: меньше — лучи тоньше и острее", " %", 20.0, 80.0, 45.0),
];
const ARROW: [Num; 2] = [
    num('a', "Древко", "Толщина древка: доля от ширины наконечника", " %", 20.0, 80.0, 40.0),
    num('b', "Наконечник", "Длина наконечника: доля от длины стрелки", " %", 15.0, 80.0, 40.0),
];
const CROSS: [Num; 1] = [num('a', "Перекладина", "Толщина перекладин: доля от размера креста", " %", 15.0, 80.0, 34.0)];
const SECTOR: [Num; 2] = [
    num('a', "Угол", "Сколько градусов круга: 180 — полукруг, 90 — четверть", "°", 30.0, 330.0, 180.0),
    num('n', "Сторон", "Из скольких ровных сторон дуга: больше — круглее, но кусков больше", "", 3.0, 24.0, 8.0),
];
const ARCH: [Num; 3] = [
    num('a', "Проём", "Ширина проёма: доля от ширины арки", " %", 20.0, 90.0, 50.0),
    num('b', "Над проёмом", "Сколько стены над верхом проёма: доля от высоты арки", " %", 5.0, 60.0, 20.0),
    num('n', "Сторон", "Из скольких ровных сторон свод: больше — круглее, но кусков больше", "", 3.0, 16.0, 8.0),
];
const PYR: [Num; 1] = [num('n', "Сторон", "Сколько сторон у основания: 4 — квадрат во всю рамку", "", 3.0, 8.0, 4.0)];
const FRUSTUM: [Num; 2] = [
    num('n', "Сторон", "Сколько сторон у основания: 4 — квадрат во всю рамку", "", 3.0, 8.0, 4.0),
    num('a', "Верх", "Ширина верха: доля от основания", " %", 10.0, 90.0, 50.0),
];
const CONE: [Num; 1] = [num('n', "Сторон", "Сколько ровных граней по кругу: больше — круглее", "", 8.0, 32.0, 16.0)];
const BALL: [Num; 2] = [
    num('n', "Сторон", "Сколько ровных граней по кругу: больше — круглее, но тяжелее для карты", "", 6.0, 24.0, 12.0),
    num('a', "Колец", "Сколько поясов снизу доверху: больше — круглее, но кусков больше", "", 4.0, 16.0, 8.0),
];

impl Kind {
    pub const ALL: [Kind; 13] = [Kind::Tri, Kind::Rhomb, Kind::Trap, Kind::Poly, Kind::Star, Kind::Arrow, Kind::Cross, Kind::Sector, Kind::Arch, Kind::Pyr, Kind::Frustum, Kind::Cone, Kind::Ball];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Tri => "tri",
            Kind::Rhomb => "rhomb",
            Kind::Trap => "trap",
            Kind::Poly => "poly",
            Kind::Star => "star",
            Kind::Arrow => "arrow",
            Kind::Cross => "cross",
            Kind::Sector => "sector",
            Kind::Arch => "arch",
            Kind::Pyr => "pyr",
            Kind::Frustum => "frustum",
            Kind::Cone => "cone",
            Kind::Ball => "ball",
        }
    }

    pub fn of(code: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.code() == code)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Tri => "Треугольник",
            Kind::Rhomb => "Ромб",
            Kind::Trap => "Трапеция",
            Kind::Poly => "Многоугольник",
            Kind::Star => "Звезда",
            Kind::Arrow => "Стрелка",
            Kind::Cross => "Крест",
            Kind::Sector => "Сектор круга",
            Kind::Arch => "Арка",
            Kind::Pyr => "Пирамида",
            Kind::Frustum => "Усечённая пирамида",
            Kind::Cone => "Конус",
            Kind::Ball => "Шар",
        }
    }

    /// The name under its tile in the gallery.
    pub fn short(self) -> &'static str {
        match self {
            Kind::Poly => "Многоуг.",
            Kind::Sector => "Сектор",
            Kind::Frustum => "Усечённая",
            k => k.name(),
        }
    }

    /// A flat shape stood up: an outline block.
    pub fn flat(self) -> bool {
        !matches!(self, Kind::Pyr | Kind::Frustum | Kind::Cone | Kind::Ball)
    }

    pub fn nums(self) -> &'static [Num] {
        match self {
            Kind::Tri => &TRI,
            Kind::Rhomb => &[],
            Kind::Trap => &TRAP,
            Kind::Poly => &POLY,
            Kind::Star => &STAR,
            Kind::Arrow => &ARROW,
            Kind::Cross => &CROSS,
            Kind::Sector => &SECTOR,
            Kind::Arch => &ARCH,
            Kind::Pyr => &PYR,
            Kind::Frustum => &FRUSTUM,
            Kind::Cone => &CONE,
            Kind::Ball => &BALL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fig {
    pub kind: Kind,
    pub n: u32,
    pub a: f64,
    pub b: f64,
    pub w: f64,
    pub d: f64,
    pub h: f64,
    /// Its origin is a corner of the footprint.
    pub frame: Frame,
    /// An arch stood up from a footprint on the ground: laid back on it when it becomes another shape.
    pub up: bool,
}

/// What a shape is built as.
#[derive(Clone, Debug, PartialEq)]
pub enum Built {
    Outline(Recipe),
    Round(Round),
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn shoelace(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1]).sum::<f64>() / 2.0
}

/// Stretches `p` so that its box is `0..w` × `0..d`.
fn fill(p: Vec<V2>, w: f64, d: f64) -> Vec<V2> {
    let (lo, hi) = p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), q| ([l[0].min(q[0]), l[1].min(q[1])], [h[0].max(q[0]), h[1].max(q[1])]));
    let (sx, sy) = ((hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9));
    p.into_iter().map(|q| [(q[0] - lo[0]) / sx * w, (q[1] - lo[1]) / sy * d]).collect()
}

/// Whole units stay whole after a motion that has them only up to float noise.
fn tidy(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if (r - r.round()).abs() < 1e-3 { r.round() + 0.0 } else { r }
}

impl Fig {
    /// A shape with its first numbers on the footprint `w` × `d` of `frame`, `h` high.
    pub fn new(kind: Kind, frame: Frame, w: f64, d: f64, h: f64) -> Fig {
        let mut f = Fig { kind, n: 0, a: 0.0, b: 0.0, w, d, h, frame, up: false };
        for x in kind.nums() {
            f.set(x.key, x.first);
        }
        f
    }

    pub fn get(&self, key: char) -> f64 {
        match key {
            'n' => self.n as f64,
            'a' => self.a,
            _ => self.b,
        }
    }

    pub fn set(&mut self, key: char, v: f64) {
        match key {
            'n' => self.n = v.round().clamp(0.0, 1000.0) as u32,
            'a' => self.a = v,
            _ => self.b = v,
        }
    }

    /// A shape on the ground drawn from `lo` to `hi`: an arch stands up along the longer side, its height
    /// `h`, as thick as the shorter side.
    pub fn on_ground(kind: Kind, lo: V3, hi: V3, h: f64) -> Fig {
        let (x0, x1, y0, y1) = (lo[0].min(hi[0]), lo[0].max(hi[0]), lo[1].min(hi[1]), lo[1].max(hi[1]));
        let floor = Frame { o: [x0, y0, lo[2].min(hi[2])], ..Frame::FLOOR };
        let f = Fig::new(kind, floor, x1 - x0, y1 - y0, h);
        if kind == Kind::Arch { f.stood() } else { f }
    }

    /// On a wall or a slope: the footprint from `a` to `b` in the face's frame, standing `h` off it.
    pub fn on_face(kind: Kind, face: &Frame, a: V2, b: V2, h: f64) -> Fig {
        let lo = [a[0].min(b[0]), a[1].min(b[1])];
        let frame = Frame { o: face.at(lo, 0.0).map(tidy), ..*face };
        Fig::new(kind, frame, (a[0] - b[0]).abs(), (a[1] - b[1]).abs(), h)
    }

    /// The level footprint stood up: u along its longer side, v up, the block across the shorter one.
    fn stood(self) -> Fig {
        let f = self.frame;
        let (a, la, b, lb) = if self.w >= self.d { (f.u, self.w, f.v, self.d) } else { (f.v, self.d, f.u, self.w) };
        let up = [0.0, 0.0, 1.0];
        let n = cross(a, up);
        let o = if dot(n, b) > 0.0 { f.o } else { [0, 1, 2].map(|k| f.o[k] + b[k] * lb) };
        Fig { frame: Frame { o: o.map(tidy), u: a, v: up, n }, w: la, d: self.h, h: lb, up: true, ..self }
    }

    /// A stood up arch laid back on the footprint it stands on.
    fn laid(self) -> Fig {
        let f = self.frame;
        let up = [0.0, 0.0, 1.0];
        let v = cross(up, f.u);
        let o = if dot(f.n, v) > 0.0 { f.o } else { [0, 1, 2].map(|k| f.o[k] + f.n[k] * self.h) };
        Fig { frame: Frame { o: o.map(tidy), u: f.u, v, n: up }, w: self.w, d: self.h, h: self.d, up: false, ..self }
    }

    /// The same place and size as another shape, with that shape's first numbers.
    pub fn switched(&self, kind: Kind) -> Fig {
        if kind == self.kind {
            return *self;
        }
        let base = if self.up && kind != Kind::Arch { self.laid() } else { *self };
        let level = (base.frame.n[2] - 1.0).abs() < 1e-9;
        let f = Fig { kind, up: false, ..Fig::new(kind, base.frame, base.w, base.d, base.h) };
        if kind == Kind::Arch && level { f.stood() } else { f }
    }

    /// What is wrong with the numbers, in words for the card and the pointer.
    pub fn why_not_numbers(&self) -> Option<String> {
        let all = [self.w, self.d, self.h, self.a, self.b];
        if !all.iter().all(|x| x.is_finite()) || [self.frame.o, self.frame.u, self.frame.v, self.frame.n].iter().flatten().any(|x| !x.is_finite()) {
            return Some("Такой фигуры не бывает — нарисуйте заново".into());
        }
        if self.w < MIN_SIDE || self.d < MIN_SIDE {
            return Some(format!("Фигура уже {MIN_SIDE:.0} ед. — тяните шире"));
        }
        if self.h < 1.0 {
            return Some(if self.kind.flat() { "Толщина меньше единицы".into() } else { "Высота меньше единицы".into() });
        }
        for x in self.kind.nums() {
            let v = self.get(x.key);
            if v < x.lo - 1e-9 || v > x.hi + 1e-9 {
                return Some(format!("{}: от {} до {}{}", x.label, x.lo, x.hi, x.unit));
            }
        }
        None
    }

    pub fn why_not(&self) -> Option<String> {
        self.why_not_numbers().or_else(|| self.solids("X", counter()).err())
    }

    /// The outline of a flat shape in its frame, counter-clockwise, before the corners go to whole units.
    fn exact(&self) -> Result<Vec<V2>, String> {
        let (w, d) = (self.w, self.d);
        let (a, b) = (self.a / 100.0, self.b / 100.0);
        let n = self.n.max(3) as usize;
        Ok(match self.kind {
            Kind::Tri => vec![[0.0, 0.0], [w, 0.0], [w * a, d]],
            Kind::Rhomb => vec![[w / 2.0, 0.0], [w, d / 2.0], [w / 2.0, d], [0.0, d / 2.0]],
            Kind::Trap => {
                let t = w * a;
                vec![[0.0, 0.0], [w, 0.0], [(w + t) / 2.0, d], [(w - t) / 2.0, d]]
            }
            Kind::Poly => {
                // a flat side at the bottom
                let p = (0..n).map(|k| {
                    let f = -FRAC_PI_2 + TAU * (k as f64 + 0.5) / n as f64;
                    [f.cos(), f.sin()]
                });
                fill(p.collect(), w, d)
            }
            Kind::Star => {
                // a ray straight up
                let p = (0..2 * n).map(|k| {
                    let f = FRAC_PI_2 + PI * k as f64 / n as f64;
                    let r = if k % 2 == 0 { 1.0 } else { a };
                    [r * f.cos(), r * f.sin()]
                });
                fill(p.collect(), w, d)
            }
            Kind::Arrow => {
                // pointing along u
                let (s0, s1, x) = (d * (1.0 - a) / 2.0, d * (1.0 + a) / 2.0, w * (1.0 - b));
                vec![[0.0, s0], [x, s0], [x, 0.0], [w, d / 2.0], [x, d], [x, s1], [0.0, s1]]
            }
            Kind::Cross => {
                let (x0, x1, y0, y1) = (w * (1.0 - a) / 2.0, w * (1.0 + a) / 2.0, d * (1.0 - a) / 2.0, d * (1.0 + a) / 2.0);
                vec![[x0, 0.0], [x1, 0.0], [x1, y0], [w, y0], [w, y1], [x1, y1], [x1, d], [x0, d], [x0, y1], [0.0, y1], [0.0, y0], [x0, y0]]
            }
            Kind::Sector => {
                // the middle of the circle and its arc, open towards v
                let span = self.a.to_radians();
                let mut p = vec![[0.0, 0.0]];
                p.extend((0..=n).map(|k| {
                    let f = FRAC_PI_2 - span / 2.0 + span * k as f64 / n as f64;
                    [f.cos(), f.sin()]
                }));
                fill(p, w, d)
            }
            Kind::Arch => {
                let ow = w * a;
                let rr = ow / 2.0;
                let ys = d - d * b - rr;
                if ys < 1.0 {
                    return Err("Проём не помещается в арку — сделайте её выше или проём уже".into());
                }
                let (xa, xb) = ((w - ow) / 2.0, (w + ow) / 2.0);
                let mut p = vec![[0.0, 0.0], [xa, 0.0], [xa, ys]];
                // the vault from the left over the top to the right
                p.extend((1..n).map(|k| {
                    let f = PI - PI * k as f64 / n as f64;
                    [w / 2.0 + rr * f.cos(), ys + rr * f.sin()]
                }));
                p.extend([[xb, ys], [xb, 0.0], [w, 0.0], [w, d], [0.0, d]]);
                p
            }
            _ => return Err("не плоская фигура".into()),
        })
    }

    /// The outline of a flat shape as the block has it: corners on whole units of its frame.
    pub fn outline(&self) -> Result<Vec<V2>, String> {
        let p: Vec<V2> = self.exact()?.into_iter().map(|q| q.map(|x| x.round() + 0.0)).collect();
        polyblock::clean(&p).map_err(String::from)
    }

    pub fn build(&self) -> Result<Built, String> {
        if let Some(w) = self.why_not_numbers() {
            return Err(w);
        }
        let f = self.frame;
        if self.kind.flat() {
            let pts = self.outline()?;
            let level = (f.n[2] - 1.0).abs() < 1e-9 && f.u[2].abs() < 1e-9 && f.v[2].abs() < 1e-9;
            return Ok(Built::Outline(if level {
                let pts = pts.iter().map(|p| { let q = f.at(*p, 0.0); [tidy(q[0]), tidy(q[1])] }).collect::<Vec<_>>();
                Recipe { pts: polyblock::clean(&pts).map_err(String::from)?, z0: f.o[2], z1: f.o[2] + self.h, frame: None }
            } else {
                Recipe { pts, z0: 0.0, z1: self.h, frame: Some(f) }
            }));
        }
        let (kind, top, rings) = match self.kind {
            Kind::Cone => (roundblock::Kind::Cone, 0.0, roundblock::DEFAULT_RINGS),
            Kind::Pyr => (roundblock::Kind::Cone, 0.0, roundblock::DEFAULT_RINGS),
            Kind::Frustum => (roundblock::Kind::Cone, self.a / 100.0, roundblock::DEFAULT_RINGS),
            _ => (roundblock::Kind::Ball, 0.0, self.a.round() as u32),
        };
        // four sides fill the footprint to its corners
        let s = if matches!(self.kind, Kind::Pyr | Kind::Frustum) && self.n == 4 { std::f64::consts::SQRT_2 } else { 1.0 };
        let o = f.at([self.w / 2.0, self.d / 2.0], 0.0).map(tidy);
        Ok(Built::Round(Round { kind, frame: Frame { o, ..f }, r: [self.w / 2.0 * s, self.d / 2.0 * s], h: self.h, sides: self.n, rings, wall: 0.0, arc: 360, top }))
    }

    pub fn solids(&self, material: &str, fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
        match self.build()? {
            Built::Outline(r) => {
                let s = r.solids(material, fresh)?;
                // a sharp ray or a narrow leg can leave a piece thinner than vbsp takes
                if s.iter().any(|t| crate::freecut::fault(t).is_some()) {
                    return Err(self.sliver());
                }
                Ok(s)
            }
            Built::Round(r) => r.solids(material, fresh),
        }
    }

    fn sliver(&self) -> String {
        match self.kind {
            Kind::Star => "Лучи выходят тоньше единицы — сделайте звезду больше, лучей меньше или впадины глубже".into(),
            Kind::Arch | Kind::Sector => "Кусок свода выходит тоньше единицы — сделайте фигуру больше или сторон меньше".into(),
            _ => "Кусок фигуры выходит тоньше единицы — сделайте её больше".into(),
        }
    }

    /// How many blocks it is made of.
    pub fn pieces(&self) -> Option<usize> {
        match self.build().ok()? {
            Built::Outline(r) => polyblock::pieces(&r.pts).ok().map(|p| p.len()),
            Built::Round(r) => Some(r.count()),
        }
    }

    /// The volume of the shape the numbers describe, before the corners go to whole units.
    pub fn true_volume(&self) -> f64 {
        if self.kind.flat() {
            return self.exact().map_or(0.0, |p| shoelace(&p).abs() * self.h);
        }
        match self.build() {
            Ok(Built::Round(r)) => r.true_volume(),
            _ => 0.0,
        }
    }

    pub fn ghost(&self) -> Vec<(V3, V3)> {
        match self.build() {
            Ok(Built::Outline(r)) => polyblock::ghost_in(&r.frame(), &r.pts, r.z0, r.z1),
            Ok(Built::Round(r)) => r.ghost(),
            Err(_) => match self.exact() {
                // a flat shape refused still shows where it would go
                Ok(p) => polyblock::ghost_in(&self.frame, &p, 0.0, self.h.max(1.0)),
                Err(_) => Vec::new(),
            },
        }
    }
}

fn counter() -> impl FnMut() -> u64 {
    let mut id = 0;
    move || {
        id += 1;
        id
    }
}

fn fmt(v: f64) -> String {
    crate::brushedit::fmt(v, 6)
}

pub fn format(f: &Fig) -> String {
    let v = |a: V3| a.map(|x| crate::brushedit::fmt(x, 9)).join(",");
    let fr = &f.frame;
    format!(
        "fig1 k={} n={} a={} b={} w={} d={} h={} s={} f={};{};{};{}",
        f.kind.code(),
        f.n,
        fmt(f.a),
        fmt(f.b),
        fmt(f.w),
        fmt(f.d),
        fmt(f.h),
        f.up as u8,
        v(fr.o),
        v(fr.u),
        v(fr.v),
        v(fr.n)
    )
}

pub fn parse(s: &str) -> Option<Fig> {
    let mut it = s.split_whitespace();
    if it.next()? != "fig1" {
        return None;
    }
    let nums = |t: &str| t.split(',').map(|x| x.trim().parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>();
    let one = |t: &str| t.parse::<f64>().ok().filter(|x| x.is_finite());
    let (mut kind, mut n, mut a, mut b, mut w, mut d, mut h, mut up, mut frame) = (None, Some(0), Some(0.0), Some(0.0), None, None, None, false, None);
    for tok in it {
        let (k, v) = tok.split_once('=')?;
        match k {
            "k" => kind = Kind::of(v),
            "n" => n = v.parse().ok(),
            "a" => a = one(v),
            "b" => b = one(v),
            "w" => w = one(v),
            "d" => d = one(v),
            "h" => h = one(v),
            "s" => up = v == "1",
            "f" => {
                let q: Vec<V3> = v.split(';').map(|q| nums(q).filter(|n| n.len() == 3).map(|n| [n[0], n[1], n[2]])).collect::<Option<Vec<V3>>>()?;
                if q.len() != 4 {
                    return None;
                }
                frame = Some(Frame { o: q[0], u: q[1], v: q[2], n: q[3] });
            }
            _ => {}
        }
    }
    let f = Fig { kind: kind?, n: n?, a: a?, b: b?, w: w?, d: d?, h: h?, frame: frame?, up };
    let sizes = [f.w, f.d, f.h].iter().all(|x| *x > 0.0 && *x <= 2.0 * REACH);
    (sizes && f.frame.sound() && f.why_not_numbers().is_none()).then_some(f)
}

/// Every corner of the block a recipe makes, in the world.
fn corners(b: &Built) -> Vec<V3> {
    match b {
        Built::Outline(r) => {
            let f = r.frame();
            r.pts.iter().flat_map(|p| [f.at(*p, r.z0), f.at(*p, r.z1)]).collect()
        }
        Built::Round(r) => r.corners(),
    }
}

/// Whether two recipes make the same block: the same corners, whichever way round they are listed.
fn same(a: &Built, b: &Built) -> bool {
    if let (Built::Round(x), Built::Round(y)) = (a, b) {
        if x.kind != y.kind || x.sides != y.sides || (x.kind == roundblock::Kind::Ball && x.rings != y.rings) {
            return false;
        }
    }
    let (p, q) = (corners(a), corners(b));
    let near = |x: &V3, y: &V3| (0..3).all(|k| (x[k] - y[k]).abs() < SAME);
    p.len() == q.len() && p.iter().all(|x| q.iter().any(|y| near(x, y))) && q.iter().all(|y| p.iter().any(|x| near(x, y)))
}

/// The shape a brush entity's pieces still are, if they are: its numbers are in [`KEY`], the recipe beside
/// them is what the numbers make, and the pieces are what the recipe makes.
pub fn live(kv: &[(String, String)], texts: &[&str]) -> Option<Fig> {
    let f = kv.iter().find(|(k, _)| k == KEY).and_then(|(_, v)| parse(v))?;
    let made = f.build().ok()?;
    let stored = match &made {
        Built::Outline(_) => Built::Outline(polyblock::recipe_of(kv)?),
        Built::Round(_) => Built::Round(roundblock::recipe_of(kv)?),
    };
    let fits = match &stored {
        Built::Outline(r) => polyblock::fits(r, texts),
        Built::Round(r) => roundblock::fits(r, texts),
    };
    (same(&made, &stored) && fits).then_some(f)
}

/// The shape's keys after all its blocks moved by `m`: its frame goes along.
pub fn carry(h: &mut crate::doc::Head, m: &Rigid) {
    let Some(f) = h.get(KEY).and_then(parse) else { return };
    h.set(KEY, format(&Fig { frame: f.frame.moved(m), ..f }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vol(s: &[String]) -> f64 {
        s.iter().map(|t| crate::reshape::volume(t).unwrap()).sum()
    }

    fn floor(kind: Kind) -> Fig {
        Fig::on_ground(kind, [0.0, 0.0, 0.0], [256.0, 192.0, 0.0], 128.0)
    }

    #[test]
    fn damaged_sizes_and_frames_are_no_shape() {
        let f = floor(Kind::Star);
        assert_eq!(parse(&format(&f)), Some(f));
        let mut skew = f;
        skew.frame.v = [0.6, 0.0, 0.8];
        let mut far = f;
        far.frame.o = [1e9, 0.0, 0.0];
        let mut huge = f;
        huge.w = 1e12;
        for bad in [skew, far, huge] {
            assert!(parse(&format(&bad)).is_none(), "{}", format(&bad));
        }
    }

    /// Every number of every shape over its range, at a few sizes.
    fn sweep(kind: Kind) -> Vec<Fig> {
        let mut out = Vec::new();
        for (w, d, h) in [(64.0, 64.0, 16.0), (256.0, 192.0, 128.0), (1024.0, 512.0, 8.0)] {
            let base = Fig::on_ground(kind, [0.0, 0.0, 0.0], [w, d, 0.0], h);
            let nums = kind.nums();
            let steps = |x: &Num| -> Vec<f64> { let k = if x.key == 'n' { (x.hi - x.lo) as usize } else { 6 }; (0..=k).map(|i| x.lo + (x.hi - x.lo) * i as f64 / k.max(1) as f64).map(|v| if x.key == 'n' { v.round() } else { v }).collect() };
            let mut figs = vec![base];
            for x in nums {
                figs = figs.into_iter().flat_map(|f| steps(x).into_iter().map(move |v| { let mut g = f; g.set(x.key, v); g })).collect();
            }
            out.extend(figs);
        }
        out
    }

    #[test]
    fn every_shape_over_its_numbers_is_closed_convex_pieces_or_says_why() {
        for kind in Kind::ALL {
            let (mut made, mut refused) = (0, 0);
            for f in sweep(kind) {
                match f.solids("X", counter()) {
                    Ok(s) => {
                        made += 1;
                        for t in &s {
                            assert!(crate::freecut::fault(t).is_none(), "{kind:?} {f:?}: {:?}", crate::freecut::fault(t));
                            // no piece is a sliver vbsp would drop
                            let cs = crate::reshape::corners(t);
                            for kv in crate::brushedit::side_kvs(t) {
                                let (n, d) = polyblock::side_plane(&kv).unwrap();
                                let depth = cs.iter().map(|c| d - dot(n, *c)).fold(0.0, f64::max);
                                assert!(depth >= 1.0 - 1e-6, "{kind:?} {f:?}: a piece {depth} thin");
                                // every corner on the plane of a face it belongs to lies exactly on it
                                for c in &cs {
                                    let off = dot(n, *c) - d;
                                    assert!(off < 0.01, "{kind:?}: a corner {off} outside a face");
                                }
                            }
                        }
                        let v = vol(&s);
                        let want = f.true_volume();
                        // a corner goes at most half a unit to the whole one: the area moves by at most half the outline's length
                        let tol = if kind.flat() {
                            let p = f.exact().unwrap();
                            let len: f64 = (0..p.len()).map(|i| { let (a, b) = (p[i], p[(i + 1) % p.len()]); (a[0] - b[0]).hypot(a[1] - b[1]) }).sum();
                            0.5 * len * f.h / want + 1e-9
                        } else {
                            // the pieces are written with rounded numbers
                            1e-4
                        };
                        assert!((v - want).abs() <= want * tol, "{kind:?} {f:?}: {v} of {want}");
                    }
                    Err(w) => {
                        refused += 1;
                        assert!(!w.is_empty());
                    }
                }
            }
            assert!(made > 0, "{kind:?}: none made ({refused} refused)");
        }
    }

    #[test]
    fn the_first_numbers_make_every_shape_at_its_usual_size() {
        for kind in Kind::ALL {
            let f = floor(kind);
            assert!(f.why_not().is_none(), "{kind:?}: {:?}", f.why_not());
            let s = f.solids("X", counter()).unwrap();
            let v = vol(&s);
            assert!((v - f.true_volume()).abs() < f.true_volume() * 0.01, "{kind:?}: {v} of {}", f.true_volume());
        }
    }

    #[test]
    fn piece_counts_stay_small() {
        let count = |f: Fig| f.pieces().unwrap();
        assert_eq!(count(floor(Kind::Tri)), 1);
        assert_eq!(count(floor(Kind::Rhomb)), 1);
        assert_eq!(count(floor(Kind::Trap)), 1);
        assert_eq!(count(floor(Kind::Poly)), 1);
        assert_eq!(count(floor(Kind::Pyr)), 1);
        assert_eq!(count(floor(Kind::Cone)), 1);
        // the outline splitter carries a side on at each inner corner: the head comes in two
        assert_eq!(count(floor(Kind::Arrow)), 3);
        assert_eq!(count(floor(Kind::Cross)), 3, "one bar and two halves of the other");
        for n in 3..=12 {
            let star = Fig { n, ..floor(Kind::Star) };
            assert!(count(star) <= n as usize + 1, "star of {n}: {}", count(star));
        }
        for n in 3..=16 {
            let arch = Fig { n, ..floor(Kind::Arch) };
            assert!(count(arch) <= n as usize + 2, "arch of {n}: {}", count(arch));
        }
        let sector = Fig { a: 270.0, ..floor(Kind::Sector) };
        assert!(count(sector) <= 3, "three quarters: {}", count(sector));
        assert_eq!(count(floor(Kind::Ball)), 8);
    }

    #[test]
    fn a_flat_shape_fills_its_footprint_and_an_arch_stands_up() {
        let f = floor(Kind::Star);
        let Built::Outline(r) = f.build().unwrap() else { panic!() };
        let (lo, hi) = r.pts.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), q| ([l[0].min(q[0]), l[1].min(q[1])], [h[0].max(q[0]), h[1].max(q[1])]));
        assert_eq!((lo, hi), ([0.0, 0.0], [256.0, 192.0]));
        assert!(r.frame.is_none() && r.z0 == 0.0 && r.z1 == 128.0);
        assert!(r.pts.iter().all(|p| p.iter().all(|x| *x == x.round())), "whole corners");
        let a = floor(Kind::Arch);
        let Built::Outline(r) = a.build().unwrap() else { panic!() };
        let cs = corners(&Built::Outline(r));
        let (lo, hi) = cs.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), q| ([0, 1, 2].map(|k| l[k].min(q[k])), [0, 1, 2].map(|k| h[k].max(q[k]))));
        assert_eq!((lo, hi), ([0.0, 0.0, 0.0], [256.0, 192.0, 128.0]), "the arch stands on its footprint, as high as the block");
        // along the shorter side the other way
        let b = Fig::on_ground(Kind::Arch, [0.0, 0.0, 0.0], [64.0, 256.0, 0.0], 200.0);
        let cs = corners(&b.build().unwrap());
        let (lo, hi) = cs.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), q| ([0, 1, 2].map(|k| l[k].min(q[k])), [0, 1, 2].map(|k| h[k].max(q[k]))));
        assert_eq!((lo, hi), ([0.0, 0.0, 0.0], [64.0, 256.0, 200.0]));
        let p = Fig::on_ground(Kind::Pyr, [0.0, 0.0, 0.0], [256.0, 192.0, 0.0], 100.0);
        let cs = corners(&p.build().unwrap());
        for c in [[0.0, 0.0, 0.0], [256.0, 192.0, 0.0], [128.0, 96.0, 100.0]] {
            assert!(cs.iter().any(|q| (0..3).all(|k| (q[k] - c[k]).abs() < 1e-6)), "a pyramid of four fills its footprint: {c:?} in {cs:?}");
        }
    }

    #[test]
    fn switching_keeps_place_and_size() {
        let star = floor(Kind::Star);
        for kind in Kind::ALL {
            let f = star.switched(kind);
            assert_eq!(f.kind, kind);
            let cs = corners(&f.build().unwrap());
            let (lo, hi) = cs.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), q| ([0, 1, 2].map(|k| l[k].min(q[k])), [0, 1, 2].map(|k| h[k].max(q[k]))));
            assert!((0..3).all(|k| lo[k] > -0.01 && hi[k] < [256.0, 192.0, 128.0][k] + 0.01), "{kind:?}: {lo:?}..{hi:?}");
            assert!((hi[0] - lo[0]) > 150.0 && (hi[1] - lo[1]) > 150.0 && (hi[2] - lo[2]) > 100.0, "{kind:?}: {lo:?}..{hi:?}");
            let back = f.switched(Kind::Star);
            assert_eq!(corners(&back.build().unwrap()).len(), corners(&star.build().unwrap()).len());
            assert!(same(&back.build().unwrap(), &star.build().unwrap()), "{kind:?} and back");
        }
    }

    #[test]
    fn the_numbers_follow_the_block_through_turns_and_mirrors() {
        for kind in [Kind::Star, Kind::Arch, Kind::Tri, Kind::Cone, Kind::Ball, Kind::Pyr] {
            let f = floor(kind);
            let made = f.build().unwrap();
            let texts = f.solids("X", counter()).unwrap();
            let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
            let rkey = match &made { Built::Outline(r) => (polyblock::KEY, polyblock::format(r)), Built::Round(r) => (roundblock::KEY, roundblock::format(r)) };
            let kv = vec![(KEY.to_string(), format(&f)), (rkey.0.to_string(), rkey.1.clone())];
            assert_eq!(live(&kv, &texts), Some(f), "{kind:?}");
            for m in [Rigid::rot_z(30.0, [100.0, 50.0, 0.0]), Rigid { r: [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], t: [500.0, 0.0, 0.0], lock: true }] {
                let mut h = crate::doc::Head::default();
                for (k, v) in &kv {
                    h.set(k, v.clone());
                }
                carry(&mut h, &m);
                crate::polyblock::carry(&mut h, &m);
                crate::roundblock::carry(&mut h, &m);
                let moved: Vec<String> = texts.iter().map(|t| crate::brushedit::transform(t, &m)).collect();
                let moved: Vec<&str> = moved.iter().map(String::as_str).collect();
                let kv2: Vec<(String, String)> = h.kv.clone();
                let g = live(&kv2, &moved);
                if g.is_none() {
                    let f2 = parse(kv2.iter().find(|x| x.0 == KEY).unwrap().1.as_str());
                    let built = f2.map(|f| f.build());
                    let po = polyblock::recipe_of(&kv2);
                    let fitsp = po.as_ref().map(|r| polyblock::fits(r, &moved));
                    let ro = roundblock::recipe_of(&kv2);
                    let fitsr = ro.as_ref().map(|r| roundblock::fits(r, &moved));
                    let sm = match (&built, &po, &ro) { (Some(Ok(b)), Some(r), _) => Some(same(b, &Built::Outline(r.clone()))), (Some(Ok(b)), _, Some(r)) => Some(same(b, &Built::Round(r.clone()))), _ => None };
                    panic!("{kind:?} after {m:?}: fig {f2:?} built {built:?} fitsp {fitsp:?} fitsr {fitsr:?} same {sm:?}");
                }
                let g = g.unwrap();
                // and a rebuild there gives the moved pieces back
                assert!(same(&g.build().unwrap(), &match &made { Built::Outline(_) => Built::Outline(polyblock::recipe_of(&kv2).unwrap()), Built::Round(_) => Built::Round(roundblock::recipe_of(&kv2).unwrap()) }));
            }
            // a corner moved by hand: no longer the shape
            let mut kv3 = kv.clone();
            if let Built::Outline(r) = &made {
                let mut r = r.clone();
                r.pts[0][0] += 16.0;
                kv3[1].1 = polyblock::format(&r);
                assert!(live(&kv3, &texts).is_none(), "{kind:?}");
            }
        }
    }

    #[test]
    fn damaged_numbers_are_no_shape() {
        let f = floor(Kind::Star);
        let s = format(&f);
        assert_eq!(parse(&s), Some(f));
        for bad in ["n=5 ", "a=45 ", "w=256 "] {
            let t = s.replace(bad, &bad.replace(|c: char| c.is_ascii_digit(), "").replace('=', "=nan"));
            assert!(parse(&t).is_none(), "{t}");
        }
        assert!(parse(&s.replace("n=5", "n=40")).is_none(), "out of range");
        assert!(parse(&s.replace("k=star", "k=blob")).is_none());
        assert!(parse(&s.replace("fig1", "fig2")).is_none());
        assert!(parse("fig1 k=star").is_none());
        let mut tall = floor(Kind::Arch);
        tall.b = 60.0;
        tall.a = 90.0;
        assert!(tall.why_not().is_some_and(|w| w.contains("Проём")), "{:?}", tall.why_not());
    }
}
