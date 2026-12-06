//! «Надпись»: letters of a font made of blocks. Raised off a face, cut into it, or standing on their own.
//! A glyph's outline is flattened (the tolerance follows the letter height), put on the unit grid, its holes
//! (О, А, Б, Р, 8) bridged to the outside and the whole cut into triangles that are merged back into as few
//! convex pieces as stay convex. The brush entity of the letters keeps what it was made from in [`KEY`].
//!
//! Cut text takes the block's face apart: the block keeps a back wall (it still seals the map) and in front
//! of it a layer of the face's thickness `d` with the letters left out. That layer is cut into columns at
//! the gaps between letters, so a column holds one letter (or a few that touch) and stays small.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::build::geom::{V2, cross2, sub2};
use crate::polyblock::Frame;

type V3 = [f64; 3];

pub const KEY: &str = "rh_text";
pub const PLAIN: &str = "plain";
/// Letter height (units): below it a stroke would be thinner than the grid.
pub const MIN_H: f64 = 24.0;
pub const MAX_H: f64 = 2048.0;
pub const MIN_D: f64 = 1.0;
pub const MAX_D: f64 = 512.0;
/// Letters at most: the whole recipe has to stay under the 1024 bytes a keyvalue may hold in vbsp.
pub const MAX_CHARS: usize = 60;
/// From this many blocks on the card offers «Проще».
pub const MANY: usize = 400;
/// A plate under raised letters is this thick unless told otherwise.
pub const PLATE: f64 = 2.0;
pub const MAX_PAD: f64 = 1024.0;
pub const MAX_PLATE: f64 = 256.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Raised,
    Cut,
    Apart,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Raised, Mode::Cut, Mode::Apart];
    pub fn code(self) -> &'static str {
        match self {
            Mode::Raised => "raised",
            Mode::Cut => "cut",
            Mode::Apart => "apart",
        }
    }
    pub fn of(s: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.code() == s)
    }
    pub fn name(self) -> &'static str {
        match self {
            Mode::Raised => "Выпуклый",
            Mode::Cut => "Вырезанный",
            Mode::Apart => "Отдельно",
        }
    }
    pub fn tip(self) -> &'static str {
        match self {
            Mode::Raised => "Буквы выступают из стены или пола на глубину",
            Mode::Cut => "Буквы вырезаны в блоке на глубину; на всю толщину блока — насквозь, как трафарет",
            Mode::Apart => "Буквы стоят сами, как вывеска: на земле или на верху блока, лицом к вам",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    Sans,
    Mono,
}

impl Font {
    pub const ALL: [Font; 2] = [Font::Sans, Font::Mono];
    pub fn code(self) -> &'static str {
        match self {
            Font::Sans => "sans",
            Font::Mono => "mono",
        }
    }
    pub fn of(s: &str) -> Option<Font> {
        Font::ALL.into_iter().find(|f| f.code() == s)
    }
    pub fn name(self) -> &'static str {
        match self {
            Font::Sans => "Обычный",
            Font::Mono => "Ровный, как на машинке",
        }
    }
    fn bytes(self) -> &'static [u8] {
        match self {
            Font::Sans => include_bytes!("../assets/FiraSans-Regular.ttf"),
            Font::Mono => include_bytes!("../assets/fonts/Hack-Regular.ttf"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    pub const ALL: [Align; 3] = [Align::Left, Align::Center, Align::Right];
    pub fn code(self) -> &'static str {
        match self {
            Align::Left => "l",
            Align::Center => "c",
            Align::Right => "r",
        }
    }
    pub fn of(s: &str) -> Option<Align> {
        Align::ALL.into_iter().find(|a| a.code() == s)
    }
    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "От точки вправо",
            Align::Center => "По середине",
            Align::Right => "До точки",
        }
    }
}

/// The block cut text was cut into: its face outline in the text's frame, its thickness behind the face,
/// the face's own material (it comes back when the text is taken away).
#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    pub pts: Vec<V2>,
    pub t: f64,
    pub mat: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub s: String,
    pub mode: Mode,
    pub font: Font,
    /// Height of a capital letter (units).
    pub h: f64,
    /// How far the letters stand out, how deep they are cut, how thick they stand.
    pub d: f64,
    /// Extra room between letters, percent of the height.
    pub gap: f64,
    pub align: Align,
    /// Degrees the line turns in the face, counter-clockwise seen from the front.
    pub turn: f64,
    /// 0: as drawn; 1, 2: rounder curves cut coarser, fewer blocks.
    pub q: u8,
    /// `o` the point the text hangs on; `u` along the line before turning, `v` up the letters, `n` out of the face.
    pub frame: Frame,
    /// The letters' material: raised and standing letters all over, cut ones inside the cut.
    pub mat: String,
    /// «Фон»: the face around cut letters, a plate under raised ones. None: cut text keeps the block's face,
    /// raised text has no plate.
    pub back: Option<String>,
    /// The plate under raised letters: how far it reaches past them and how thick it is (units); None: the
    /// usual ones.
    pub pad: Option<f64>,
    pub plate: Option<f64>,
    pub host: Option<Host>,
}

fn area(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| cross2(p[i], p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

fn tolerance(h: f64, q: u8) -> f64 {
    (h * [0.012, 0.03, 0.07][q.min(2) as usize]).max(0.5)
}

// ---- glyph outlines

struct Pen {
    s: f64,
    tol: f64,
    cur: Vec<V2>,
    out: Vec<Vec<V2>>,
}

impl Pen {
    fn last(&self) -> V2 {
        *self.cur.last().unwrap_or(&[0.0, 0.0])
    }
    fn finish(&mut self) {
        if self.cur.len() >= 3 {
            self.out.push(std::mem::take(&mut self.cur));
        }
        self.cur.clear();
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.finish();
        self.cur.push([x as f64 * self.s, y as f64 * self.s]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.cur.push([x as f64 * self.s, y as f64 * self.s]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, c, b) = (self.last(), [x1 as f64 * self.s, y1 as f64 * self.s], [x as f64 * self.s, y as f64 * self.s]);
        let err = (a[0] - 2.0 * c[0] + b[0]).hypot(a[1] - 2.0 * c[1] + b[1]) / 4.0;
        let n = ((err / self.tol).sqrt().ceil() as usize).clamp(1, 16);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let m = 1.0 - t;
            self.cur.push([m * m * a[0] + 2.0 * m * t * c[0] + t * t * b[0], m * m * a[1] + 2.0 * m * t * c[1] + t * t * b[1]]);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let s = self.s;
        let (a, c1, c2, b) = (self.last(), [x1 as f64 * s, y1 as f64 * s], [x2 as f64 * s, y2 as f64 * s], [x as f64 * s, y as f64 * s]);
        let e1 = (a[0] - 2.0 * c1[0] + c2[0]).hypot(a[1] - 2.0 * c1[1] + c2[1]);
        let e2 = (c1[0] - 2.0 * c2[0] + b[0]).hypot(c1[1] - 2.0 * c2[1] + b[1]);
        let n = (((0.75 * e1.max(e2)) / self.tol).sqrt().ceil() as usize).clamp(1, 24);
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let m = 1.0 - t;
            let w = [m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t];
            self.cur.push([0, 1].map(|k| w[0] * a[k] + w[1] * c1[k] + w[2] * c2[k] + w[3] * b[k]));
        }
    }
    fn close(&mut self) {
        self.finish();
    }
}

/// A ring of grid points with repeats, corners on a straight line and spikes gone; a corner standing less
/// than `off` from the line through its neighbours goes too (it would only leave slivers).
fn tidy_off(pts: &[V2], off: f64) -> Vec<V2> {
    let mut p = tidy(pts);
    let mut changed = true;
    while changed && p.len() > 3 {
        changed = false;
        let n = p.len();
        let mut best: Option<(f64, usize)> = None;
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let e = sub2(c, a);
            let d = cross2(e, sub2(b, a)).abs() / e[0].hypot(e[1]).max(1e-12);
            if d < off && best.is_none_or(|x| d < x.0) {
                best = Some((d, i));
            }
        }
        if let Some((_, i)) = best {
            p.remove(i);
            changed = true;
        }
    }
    p
}

/// A ring of grid points with repeats, corners on a straight line and spikes gone.
fn tidy(pts: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = Vec::new();
    for q in pts {
        let q = [q[0].round(), q[1].round()];
        if p.last() != Some(&q) {
            p.push(q);
        }
    }
    while p.len() > 1 && p.first() == p.last() {
        p.pop();
    }
    let mut changed = true;
    while changed && p.len() >= 3 {
        changed = false;
        let n = p.len();
        for i in 0..n {
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            if a == c || cross2(sub2(b, a), sub2(c, b)) == 0.0 {
                p.remove(i);
                changed = true;
                break;
            }
        }
    }
    if p.len() < 3 { Vec::new() } else { p }
}

/// Whether segments ab and cd share any point.
fn meet(a: V2, b: V2, c: V2, d: V2) -> bool {
    let side = |p: V2, q: V2, r: V2| cross2(sub2(q, p), sub2(r, p));
    let on = |p: V2, q: V2, r: V2| side(p, q, r) == 0.0 && r[0] >= p[0].min(q[0]) && r[0] <= p[0].max(q[0]) && r[1] >= p[1].min(q[1]) && r[1] <= p[1].max(q[1]);
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    (((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))) || on(c, d, a) || on(c, d, b) || on(a, b, c) || on(a, b, d)
}

/// Whether segments ab and cd cross or overlap anywhere but at an end they share.
fn cross_inside(a: V2, b: V2, c: V2, d: V2) -> bool {
    let shared = |p: V2| p == c || p == d;
    if (shared(a) || shared(b)) && !((a == c && b == d) || (a == d && b == c)) {
        // one end in common: only a run along the same line meets elsewhere
        let (o, p, q) = if a == c { (a, b, d) } else if a == d { (a, b, c) } else if b == c { (b, a, d) } else { (b, a, c) };
        let (u, v) = (sub2(p, o), sub2(q, o));
        return cross2(u, v) == 0.0 && u[0] * v[0] + u[1] * v[1] > 0.0;
    }
    if (a == c && b == d) || (a == d && b == c) {
        return true;
    }
    meet(a, b, c, d)
}

/// Whether the rings are simple and keep clear of each other.
fn clear(cs: &[Vec<V2>]) -> bool {
    let edges: Vec<(usize, usize, V2, V2)> = cs.iter().enumerate().flat_map(|(r, c)| (0..c.len()).map(move |i| (r, i, c[i], c[(i + 1) % c.len()]))).collect();
    for (x, &(r1, i1, a, b)) in edges.iter().enumerate() {
        for &(r2, i2, c, d) in &edges[x + 1..] {
            let n = cs[r1].len();
            let next = r1 == r2 && (i2 == (i1 + 1) % n || i1 == (i2 + 1) % n);
            if next {
                continue;
            }
            if meet(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

fn inside(p: V2, ring: &[V2]) -> bool {
    let mut c = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
            c = !c;
        }
    }
    c
}

/// Direction `d` from corner `p` (between `a` before and `b` after) points into the filled side, which
/// lies left of every edge.
fn into(a: V2, p: V2, b: V2, d: V2) -> bool {
    let ang = |v: V2| v[1].atan2(v[0]);
    let tau = std::f64::consts::TAU;
    let base = ang(sub2(b, p));
    let rel = |v: V2| (ang(v) - base).rem_euclid(tau);
    let (rd, ra) = (rel(d), rel(sub2(a, p)));
    rd > 1e-12 && rd < ra - 1e-12
}

/// One ring: the outside (counter-clockwise) with its holes (clockwise) joined in by cuts there and back.
fn bridge(outer: &[V2], holes: &[Vec<V2>]) -> Option<Vec<V2>> {
    let mut poly = outer.to_vec();
    let mut left: Vec<Vec<V2>> = holes.to_vec();
    left.sort_by(|a, b| {
        let mx = |h: &Vec<V2>| h.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
        mx(b).total_cmp(&mx(a))
    });
    while !left.is_empty() {
        let hole = left.remove(0);
        let mi = (0..hole.len()).max_by(|&i, &j| hole[i][0].total_cmp(&hole[j][0]).then(hole[j][1].total_cmp(&hole[i][1])))?;
        let m = hole[mi];
        let hn = hole.len();
        let (ha, hb) = (hole[(mi + hn - 1) % hn], hole[(mi + 1) % hn]);
        let n = poly.len();
        let mut best: Option<(f64, usize)> = None;
        for pi in 0..n {
            let p = poly[pi];
            let dd = (p[0] - m[0]).hypot(p[1] - m[1]);
            if best.is_some_and(|b| b.0 <= dd) {
                continue;
            }
            let (pa, pb) = (poly[(pi + n - 1) % n], poly[(pi + 1) % n]);
            if !into(pa, p, pb, sub2(m, p)) || !into(ha, m, hb, sub2(p, m)) {
                continue;
            }
            let blocked = (0..n).any(|k| cross_inside(p, m, poly[k], poly[(k + 1) % n]))
                || (0..hn).any(|k| cross_inside(m, p, hole[k], hole[(k + 1) % hn]))
                || left.iter().any(|h| (0..h.len()).any(|k| meet(p, m, h[k], h[(k + 1) % h.len()])));
            if !blocked {
                best = Some((dd, pi));
            }
        }
        let (_, pi) = best?;
        let mut next = poly[..=pi].to_vec();
        next.extend((0..=hn).map(|k| hole[(mi + k) % hn]));
        next.push(poly[pi]);
        next.extend_from_slice(&poly[pi + 1..]);
        poly = next;
    }
    Some(poly)
}

fn in_tri(p: V2, a: V2, b: V2, c: V2) -> bool {
    let s1 = cross2(sub2(b, a), sub2(p, a));
    let s2 = cross2(sub2(c, b), sub2(p, b));
    let s3 = cross2(sub2(a, c), sub2(p, c));
    s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0
}

/// Triangles of a counter-clockwise ring that may touch itself along its cuts.
fn ears(ring: &[V2]) -> Option<Vec<[V2; 3]>> {
    let mut p = ring.to_vec();
    let mut out = Vec::new();
    while p.len() > 3 {
        let n = p.len();
        let mut done = false;
        // no corner, or a fold back along a cut: nothing to fill there. A corner met twice (an end of a cut)
        // stays until its twin is gone, or the ring would run through it.
        let twice = |i: usize| (0..n).any(|k| k != i && p[k] == p[i]);
        if let Some(i) = (0..n).find(|&i| cross2(sub2(p[i], p[(i + n - 1) % n]), sub2(p[(i + 1) % n], p[i])) == 0.0 && !twice(i)) {
            p.remove(i);
            continue;
        }
        // of all the ears the fullest: thin triangles would leave slivers no merge can take in
        let mut best: Option<(f64, usize)> = None;
        for i in 0..n {
            let (ia, ic) = ((i + n - 1) % n, (i + 1) % n);
            let (a, b, c) = (p[ia], p[i], p[ic]);
            let cr = cross2(sub2(b, a), sub2(c, b));
            if cr < 0.0 {
                continue;
            }
            let hit = (0..n).any(|k| k != ia && k != i && k != ic && p[k] != a && p[k] != b && p[k] != c && in_tri(p[k], a, b, c));
            if hit {
                continue;
            }
            let cut = (0..n).any(|k| {
                let k2 = (k + 1) % n;
                k != ia && k != i && k2 != i && k2 != ic && cross_inside(a, c, p[k], p[k2])
            });
            if cut {
                continue;
            }
            // a corner of the ring met again further on must not look into the triangle from there
            let peek = (0..n).any(|k| {
                if k == ia || k == ic || (p[k] != a && p[k] != c) {
                    return false;
                }
                let (pk, nk) = (p[(k + n - 1) % n], p[(k + 1) % n]);
                let mid = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0];
                into(pk, p[k], nk, sub2(mid, p[k]))
            });
            if peek {
                continue;
            }
            let long = [sub2(b, a), sub2(c, b), sub2(a, c)].iter().map(|e| e[0] * e[0] + e[1] * e[1]).fold(0.0, f64::max);
            let q = cr / long;
            if best.is_none_or(|x| q > x.0) {
                best = Some((q, i));
            }
        }
        if let Some((_, i)) = best {
            let n = p.len();
            out.push([p[(i + n - 1) % n], p[i], p[(i + 1) % n]]);
            p.remove(i);
            done = true;
        }
        if !done {
            return None;
        }
    }
    if p.len() == 3 && cross2(sub2(p[1], p[0]), sub2(p[2], p[1])) > 0.0 {
        out.push([p[0], p[1], p[2]]);
    }
    Some(out)
}

fn convex(p: &[V2]) -> bool {
    let n = p.len();
    n >= 3 && (0..n).all(|i| cross2(sub2(p[(i + 1) % n], p[i]), sub2(p[(i + 2) % n], p[(i + 1) % n])) > 0.0)
}

fn straighten(p: Vec<V2>) -> Vec<V2> {
    let mut p = p;
    let mut i = 0;
    while p.len() > 3 && i < p.len() {
        let n = p.len();
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        if cross2(sub2(b, a), sub2(c, b)) == 0.0 {
            p.remove(i);
        } else {
            i += 1;
        }
    }
    p
}

/// Triangles merged across their shared sides while the piece stays convex.
fn merge(tris: Vec<[V2; 3]>) -> Vec<Vec<V2>> {
    let mut polys: Vec<Option<Vec<V2>>> = tris.into_iter().map(|t| Some(t.to_vec())).collect();
    let mut again = true;
    while again {
        again = false;
        for i in 0..polys.len() {
            let Some(a) = polys[i].clone() else { continue };
            for j in 0..polys.len() {
                if i == j {
                    continue;
                }
                let Some(b) = polys[j].as_ref() else { continue };
                let (na, nb) = (a.len(), b.len());
                let shared = (0..na).find_map(|x| {
                    let (p, q) = (a[x], a[(x + 1) % na]);
                    (0..nb).find(|&y| b[y] == q && b[(y + 1) % nb] == p).map(|y| (x, y))
                });
                let Some((x, y)) = shared else { continue };
                // a from its edge's end round to its start, then b's corners between
                let mut m: Vec<V2> = (0..na).map(|k| a[(x + 1 + k) % na]).collect();
                m.extend((2..nb).map(|k| b[(y + k) % nb]));
                let m = straighten(m);
                if convex(&m) {
                    polys[i] = Some(m);
                    polys[j] = None;
                    again = true;
                    break;
                }
            }
            if again {
                break;
            }
        }
    }
    polys.into_iter().flatten().collect()
}

/// The convex pieces filling rings that keep clear of each other: a ring inside an even number of others
/// is filled, inside an odd number a hole.
fn fill(cs: &[Vec<V2>]) -> Option<Vec<Vec<V2>>> {
    let n = cs.len();
    let depth: Vec<usize> = (0..n).map(|i| (0..n).filter(|&j| j != i && inside(cs[i][0], &cs[j])).count()).collect();
    let mut out = Vec::new();
    for i in 0..n {
        if depth[i] % 2 == 1 {
            continue;
        }
        let mut outer = cs[i].clone();
        if area(&outer) < 0.0 {
            outer.reverse();
        }
        let holes: Vec<Vec<V2>> = (0..n)
            .filter(|&k| depth[k] == depth[i] + 1 && inside(cs[k][0], &cs[i]))
            .map(|k| {
                let mut h = cs[k].clone();
                if area(&h) > 0.0 {
                    h.reverse();
                }
                h
            })
            .collect();
        let ring = bridge(&outer, &holes)?;
        let tris = ears(&ring)?;
        let want = area(&outer) + holes.iter().map(|h| area(h)).sum::<f64>();
        let got: f64 = tris.iter().map(|t| area(t)).sum();
        if (got - want).abs() > 1e-6 {
            return None;
        }
        out.extend(merge(tris).into_iter().filter(|p| width(p) >= 1.0));
    }
    Some(out)
}

/// How thin a convex piece is: the least of its heights over its sides.
fn width(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            let e = sub2(b, a);
            let l = e[0].hypot(e[1]).max(1e-12);
            p.iter().map(|q| cross2(e, sub2(*q, a)).abs() / l).fold(0.0, f64::max)
        })
        .fold(f64::MAX, f64::min)
}

// ---- glyphs

thread_local! {
    static CELLS: RefCell<HashMap<String, Option<Vec<Vec<V2>>>>> = RefCell::new(HashMap::new());
}

/// [`fill`] of a column of cut text, remembered by its rings taken to the column's corner: the same letters
/// come back at every place the pointer passes.
fn cell_fill(rings: &[Vec<V2>]) -> Option<Vec<Vec<V2>>> {
    let o = rings[0][0];
    let key: String = rings.iter().map(|r| r.iter().map(|p| format!("{},{};", p[0] - o[0], p[1] - o[1])).collect::<String>() + "|").collect();
    let back = |ps: &Vec<Vec<V2>>| ps.iter().map(|p| shift(p, o[0], o[1])).collect::<Vec<_>>();
    if let Some(hit) = CELLS.with(|c| c.borrow().get(&key).cloned()) {
        return hit.as_ref().map(back);
    }
    let local: Vec<Vec<V2>> = rings.iter().map(|r| shift(r, -o[0], -o[1])).collect();
    let got = fill(&local);
    CELLS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 4096 {
            c.clear();
        }
        c.insert(key, got.clone());
    });
    got.as_ref().map(back)
}

#[derive(Clone, Debug)]
struct Glyph {
    rings: Vec<Vec<V2>>,
    pieces: Vec<Vec<V2>>,
    adv: f64,
    missing: bool,
    /// Its rings overlap: the stroke blocks overlap too, and a cut takes the blocks out rather than the rings.
    laid_over: bool,
}

thread_local! {
    static GLYPHS: RefCell<HashMap<(Font, char, u32, u8), Glyph>> = RefCell::new(HashMap::new());
}

fn face(f: Font) -> ttf_parser::Face<'static> {
    ttf_parser::Face::parse(f.bytes(), 0).expect("bundled font parses")
}

fn scale(f: &ttf_parser::Face, h: f64) -> f64 {
    let cap = f.capital_height().filter(|c| *c > 0).map_or(f.units_per_em() as f64 * 0.7, |c| c as f64);
    h / cap
}

/// A box with a hole: what a letter the font lacks looks like.
fn tofu(h: f64) -> Glyph {
    let w = (h * 0.6).round().max(4.0);
    let t = (h * 0.12).round().max(2.0);
    let side = (h * 0.08).round().max(1.0);
    let outer = vec![[side, 0.0], [side + w, 0.0], [side + w, h], [side, h]];
    let hole = vec![[side + t, t], [side + t, h - t], [side + w - t, h - t], [side + w - t, t]];
    let rings = vec![outer, hole];
    let pieces = fill(&rings).unwrap_or_default();
    Glyph { rings, pieces, adv: w + 2.0 * side, missing: true, laid_over: false }
}

fn make_glyph(font: Font, c: char, h: f64, q: u8) -> Glyph {
    let f = face(font);
    let s = scale(&f, h);
    let Some(gid) = f.glyph_index(c) else { return tofu(h) };
    let adv = f.glyph_hor_advance(gid).map_or(h * 0.6, |a| a as f64 * s);
    let mut pen = Pen { s, tol: tolerance(h, q), cur: Vec::new(), out: Vec::new() };
    if f.outline_glyph(gid, &mut pen).is_none() {
        // a space: room and nothing to build
        return Glyph { rings: Vec::new(), pieces: Vec::new(), adv, missing: false, laid_over: false };
    }
    pen.finish();
    let ring_set = |off: f64| -> Vec<Vec<V2>> { pen.out.iter().map(|r| if off > 0.0 { tidy_off(r, off) } else { tidy(r) }).filter(|r| r.len() >= 3 && area(r).abs() >= 2.0).collect() };
    // corners nearly on a line go when the outline stays clean without them
    let mut rings = ring_set(0.8);
    if !clear(&rings) {
        rings = ring_set(0.0);
    }
    if rings.is_empty() {
        return Glyph { adv: adv.max(h * 0.7), ..tofu(h) };
    }
    if !clear(&rings) {
        // a letter drawn as strokes laid over each other (К): each stroke on its own, the blocks overlap
        let alone = rings.iter().all(|r| clear(std::slice::from_ref(r)));
        let outers = rings.iter().all(|r| !rings.iter().any(|o| !std::ptr::eq(o, r) && inside(r[0], o)));
        let pieces: Option<Vec<Vec<V2>>> = (alone && outers).then(|| rings.iter().map(|r| fill(std::slice::from_ref(r))).collect::<Option<Vec<_>>>().map(|v| v.concat())).flatten();
        return match pieces {
            Some(pieces) => Glyph { rings, pieces, adv, missing: false, laid_over: true },
            None => Glyph { adv: adv.max(h * 0.7), ..tofu(h) },
        };
    }
    match fill(&rings) {
        Some(pieces) => Glyph { rings, pieces, adv, missing: false, laid_over: false },
        None => Glyph { adv: adv.max(h * 0.7), ..tofu(h) },
    }
}

fn glyph(font: Font, c: char, h: f64, q: u8) -> Glyph {
    let key = (font, c, h.round() as u32, q);
    GLYPHS.with(|g| {
        if let Some(x) = g.borrow().get(&key) {
            return x.clone();
        }
        let x = make_glyph(font, c, h.round(), q);
        g.borrow_mut().insert(key, x.clone());
        x
    })
}

/// Whether the font has a glyph for `c`, as a reader would see it (a space has none to draw and is fine).
pub fn has(font: Font, c: char) -> bool {
    c.is_whitespace() || face(font).glyph_index(c).is_some()
}

// ---- laying out

/// The letters on their line, in the text's own plane before it turns: x along, y up, the point the text
/// hangs on at 0, 0.
#[derive(Clone, Debug, Default)]
pub struct Laid {
    /// Per letter: its rings and its convex pieces, on the grid, and whether its rings overlap.
    pub letters: Vec<(Vec<Vec<V2>>, Vec<Vec<V2>>, bool)>,
    pub lo: V2,
    pub hi: V2,
    /// Characters the font does not have, drawn as boxes.
    pub missing: Vec<char>,
}

fn shift(r: &[V2], dx: f64, dy: f64) -> Vec<V2> {
    r.iter().map(|p| [p[0] + dx, p[1] + dy]).collect()
}

pub fn lay(t: &Text) -> Laid {
    let h = t.h.round();
    let gap = (t.gap * h / 100.0).round();
    let mut x = 0.0;
    let mut raw: Vec<(Vec<Vec<V2>>, Vec<Vec<V2>>, bool)> = Vec::new();
    let mut missing = Vec::new();
    for c in t.s.chars() {
        if c.is_control() {
            continue;
        }
        let g = glyph(t.font, c, h, t.q);
        if g.missing && !missing.contains(&c) {
            missing.push(c);
        }
        if !g.rings.is_empty() {
            raw.push((g.rings.iter().map(|r| shift(r, x, 0.0)).collect(), g.pieces.iter().map(|r| shift(r, x, 0.0)).collect(), g.laid_over));
        }
        x += g.adv.round() + gap;
    }
    let all = raw.iter().flat_map(|l| l.0.iter().flatten());
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in all {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if raw.is_empty() {
        return Laid { missing, ..Default::default() };
    }
    let dx = -match t.align {
        Align::Left => lo[0],
        Align::Center => ((lo[0] + hi[0]) / 2.0).round(),
        Align::Right => hi[0],
    };
    // standing letters stand on their lowest point; on a face the middle of the capitals is at the point
    let dy = if t.mode == Mode::Apart { -lo[1] } else { -(h / 2.0).round() };
    let letters = raw.into_iter().map(|(r, p, o)| (r.iter().map(|q| shift(q, dx, dy)).collect(), p.iter().map(|q| shift(q, dx, dy)).collect(), o)).collect();
    Laid { letters, lo: [lo[0] + dx, lo[1] + dy], hi: [hi[0] + dx, hi[1] + dy], missing }
}

impl Text {
    fn spin(&self, p: V2) -> V2 {
        if self.turn == 0.0 {
            return p;
        }
        let (s, c) = self.turn.to_radians().sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
    }

    fn spun(&self, r: &[V2]) -> Vec<V2> {
        r.iter().map(|p| self.spin(*p)).collect()
    }

    /// Why these numbers make no text, in words.
    pub fn why_not(&self) -> Option<String> {
        if self.s.trim().is_empty() {
            return Some("Напишите текст".into());
        }
        if self.s.chars().count() > MAX_CHARS {
            return Some(format!("Не больше {MAX_CHARS} знаков в одной надписи"));
        }
        if !(MIN_H..=MAX_H).contains(&self.h) {
            return Some(format!("Высота букв — от {} до {} м", crate::names::num(MIN_H / crate::tools::UNITS_PER_M as f64, 1), crate::names::num(MAX_H / crate::tools::UNITS_PER_M as f64, 0)));
        }
        if !(MIN_D..=MAX_D).contains(&self.d) {
            return Some("Глубина — от единицы".into());
        }
        if self.mode == Mode::Cut && self.host.is_none() {
            return Some(crate::cmds::fill("Вырезать можно только в блоке — {mouse:left} по его грани"));
        }
        let odd: Vec<String> = self.s.chars().filter(|c| unwritable(*c)).map(|c| if c.is_control() { format!("U+{:04X}", c as u32) } else { format!("«{c}»") }).collect();
        if !odd.is_empty() {
            return Some(format!("В шрифте нет {} — уберите их из надписи", odd.join(", ")));
        }
        if !self.gap.is_finite() || !self.turn.is_finite() || !(0.0..=200.0).contains(&self.gap) || self.turn.abs() > 360.0 {
            return Some("Промежуток или поворот надписи испорчены".into());
        }
        if !self.frame.sound() {
            return Some("Место надписи испорчено".into());
        }
        if self.pad.is_some_and(|m| !(0.0..=MAX_PAD).contains(&m)) || self.plate.is_some_and(|z| !(1.0..=MAX_PLATE).contains(&z)) {
            return Some("Поля таблички — до 20 м, толщина — от единицы до 5 м".into());
        }
        None
    }

    /// How far the plate under raised letters reaches past them.
    pub fn plate_pad(&self) -> f64 {
        self.pad.unwrap_or_else(|| (self.h * 0.15).round().max(2.0))
    }

    pub fn plate_depth(&self) -> f64 {
        self.plate.unwrap_or(PLATE)
    }
}

/// Characters a line of blocks cannot show: control characters (a tab, a new line), marks that sit on another
/// letter, and right-to-left scripts, which would come out mirrored.
fn unwritable(c: char) -> bool {
    let u = c as u32;
    c.is_control() || matches!(u, 0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x08FF | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200B..=0x200F | 0x202A..=0x202E | 0x20D0..=0x20FF | 0xFB1D..=0xFDFF | 0xFE20..=0xFE2F | 0xFE70..=0xFEFF)
}

/// The convex outlines of the pieces in the face's plane, and how far off it each runs.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub letters: Vec<Vec<V2>>,
    pub z: (f64, f64),
    /// Cut text: the layer around the letters, from `-d` to the face.
    pub around: Vec<Vec<V2>>,
    /// Cut text: the back wall, from the block's back to `-d`; none when cut right through.
    pub wall: Option<(Vec<V2>, f64, f64)>,
    pub plate: Option<(Vec<V2>, f64, f64)>,
    pub missing: Vec<char>,
}

impl Shape {
    pub fn count(&self) -> usize {
        self.letters.len() + self.around.len() + self.wall.is_some() as usize + self.plate.is_some() as usize
    }
}

fn rect(lo: V2, hi: V2) -> Vec<V2> {
    vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]]
}

/// How far a point is inside a convex ring (negative outside).
fn depth_in(p: V2, ring: &[V2]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let e = sub2(b, a);
            cross2(e, sub2(p, a)) / e[0].hypot(e[1]).max(1e-12)
        })
        .fold(f64::MAX, f64::min)
}

pub fn shape(t: &Text) -> Result<Shape, String> {
    if let Some(w) = t.why_not() {
        return Err(w);
    }
    let laid = lay(t);
    if laid.letters.is_empty() {
        return Err("В тексте нет ни одной буквы".into());
    }
    let d = t.d.round();
    let mut out = Shape { missing: laid.missing.clone(), ..Default::default() };
    match t.mode {
        Mode::Raised | Mode::Apart => {
            let base = if t.mode == Mode::Raised && t.back.is_some() { t.plate_depth() } else { 0.0 };
            out.letters = laid.letters.iter().flat_map(|l| l.1.iter().map(|p| t.spun(p))).collect();
            out.z = if t.mode == Mode::Apart { (-(d / 2.0).floor(), d - (d / 2.0).floor()) } else { (base, base + d) };
            if base > 0.0 {
                let m = t.plate_pad();
                let r = rect([laid.lo[0] - m, laid.lo[1] - m], [laid.hi[0] + m, laid.hi[1] + m]);
                out.plate = Some((t.spun(&r), 0.0, base));
            }
        }
        Mode::Cut => {
            let host = t.host.as_ref().ok_or("Вырезать можно только в блоке")?;
            let d = d.min(host.t);
            let m = 1.0;
            let (lo, hi) = ([laid.lo[0] - m, laid.lo[1] - m], [laid.hi[0] + m, laid.hi[1] + m]);
            let frame = t.spun(&rect(lo, hi));
            if frame.iter().any(|p| depth_in(*p, &host.pts) < 1.0 - 1e-6) {
                return Err("Надпись не помещается на этой грани — сделайте буквы меньше или выберите грань больше".into());
            }
            // the face around the text's box
            out.around = crate::build::geom::slab_pieces(&host.pts, &[frame]);
            // the box in columns that part at the gaps between letters
            let mut spans: Vec<(f64, f64, Vec<usize>)> = Vec::new();
            let mut order: Vec<usize> = (0..laid.letters.len()).collect();
            let span = |i: usize| {
                let xs = laid.letters[i].0.iter().flatten().map(|p| p[0]);
                xs.clone().fold(f64::MAX, f64::min)..=xs.fold(f64::MIN, f64::max)
            };
            order.sort_by(|a, b| span(*a).start().total_cmp(span(*b).start()));
            for i in order {
                let s = span(i);
                match spans.last_mut() {
                    Some(last) if *s.start() < last.1 + 2.0 => {
                        last.1 = last.1.max(*s.end());
                        last.2.push(i);
                    }
                    _ => spans.push((*s.start(), *s.end(), vec![i])),
                }
            }
            let mut cuts = vec![lo[0]];
            for w in spans.windows(2) {
                cuts.push(((w[0].1 + w[1].0) / 2.0).round());
            }
            cuts.push(hi[0]);
            for (k, sp) in spans.iter().enumerate() {
                let cell = rect([cuts[k], lo[1]], [cuts[k + 1], hi[1]]);
                let mut rings = vec![cell.clone()];
                for &i in &sp.2 {
                    rings.extend(laid.letters[i].0.iter().cloned());
                }
                // letters drawn as overlapping strokes leave their blocks out instead of their outlines
                let over = sp.2.iter().any(|&i| laid.letters[i].2);
                let pieces = if over { None } else { cell_fill(&rings) };
                let pieces = match pieces {
                    Some(p) => p,
                    None => {
                        let holes: Vec<Vec<V2>> = sp.2.iter().flat_map(|&i| laid.letters[i].1.iter().cloned()).collect();
                        crate::build::geom::slab_pieces(&cell, &holes).into_iter().filter(|p| width(p) >= 1.0).collect()
                    }
                };
                out.around.extend(pieces.iter().map(|p| t.spun(p)));
            }
            out.z = (-d, 0.0);
            if d < host.t {
                out.wall = Some((host.pts.clone(), -host.t, -d));
            }
        }
    }
    Ok(out)
}

/// The face of the block under the text is too slanted at its sides for letters cut into it: the block
/// must be a straight prism behind that face.
pub fn host_of(text: &str, n: V3, d: f64) -> Result<(Frame, Vec<V2>, f64), String> {
    let cs = crate::reshape::corners(text);
    if cs.is_empty() {
        return Err("Это не блок".into());
    }
    let frame = Frame::on_face(n, d);
    let local: Vec<V3> = cs.iter().map(|p| frame.local(*p)).collect();
    let back = local.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    let front: Vec<V2> = local.iter().filter(|p| p[2].abs() < 0.01).map(|p| [p[0], p[1]]).collect();
    let rear: Vec<V2> = local.iter().filter(|p| (p[2] - back).abs() < 0.01).map(|p| [p[0], p[1]]).collect();
    let straight = local.iter().all(|p| p[2].abs() < 0.01 || (p[2] - back).abs() < 0.01)
        && front.iter().all(|f| rear.iter().any(|r| (f[0] - r[0]).hypot(f[1] - r[1]) < 0.01))
        && rear.iter().all(|r| front.iter().any(|f| (f[0] - r[0]).hypot(f[1] - r[1]) < 0.01));
    if !straight || front.len() < 3 {
        return Err("Вырезать буквы можно в ровном блоке: у этого бока скошены — выберите другой".into());
    }
    let mut once: Vec<V2> = Vec::new();
    for f in front {
        if !once.iter().any(|q| (q[0] - f[0]).hypot(q[1] - f[1]) < 0.01) {
            once.push(f);
        }
    }
    let mid = once.iter().fold([0.0, 0.0], |m, p| [m[0] + p[0], m[1] + p[1]]).map(|x| x / once.len() as f64);
    once.sort_by(|a, b| (a[1] - mid[1]).atan2(a[0] - mid[0]).total_cmp(&(b[1] - mid[1]).atan2(b[0] - mid[0])));
    let ring = crate::polyblock::clean(&once).map_err(|_| "Грань этого блока слишком мала".to_string())?;
    Ok((frame, ring, -back))
}

/// The solids of the text, each made of `fresh` ids; `host` is the block cut text is cut into (or what is
/// left of it), its sides go to the new sides in their planes.
pub struct Solids {
    pub pieces: Vec<String>,
    /// Cut text: the block's back wall, which keeps the block's place and owner.
    pub wall: Option<String>,
}

fn prism(f: &Frame, p: &[V2], z0: f64, z1: f64, mat: &str, fresh: &mut dyn FnMut() -> u64) -> Result<String, String> {
    let cs: Vec<V3> = p.iter().flat_map(|q| [f.at(*q, z0), f.at(*q, z1)]).collect();
    let t = crate::reshape::solid_from_points(&cs, mat, &mut *fresh).ok_or("Кусок буквы вышел слишком узким — возьмите буквы крупнее")?;
    if let Some(why) = crate::freecut::fault(&t) {
        return Err(format!("Кусок буквы не годится ({why}) — возьмите буквы крупнее"));
    }
    Ok(t)
}

/// `new` takes material and texture from a side of `old` that lies in the same plane; a side facing out of
/// the face at its level takes `front`.
fn dress(new: &str, old: &[&str], frame: &Frame, front: Option<&str>) -> String {
    let olds: Vec<((V3, f64), Vec<(String, String)>)> = old.iter().flat_map(|t| crate::brushedit::side_kvs(t)).filter_map(|kv| crate::polyblock::side_plane(&kv).map(|p| (p, kv))).collect();
    let fd = frame.n[0] * frame.o[0] + frame.n[1] * frame.o[1] + frame.n[2] * frame.o[2];
    let mut out = new.to_string();
    for (i, kv) in crate::brushedit::side_kvs(new).iter().enumerate() {
        let Some((n, d)) = crate::polyblock::side_plane(kv) else { continue };
        let same = |m: V3| n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0.9999;
        let mut set: Vec<(&str, String)> = Vec::new();
        if let Some((_, like)) = olds.iter().find(|((m, e), _)| same(*m) && (e - d).abs() < 0.01) {
            set = ["material", "uaxis", "vaxis", "rotation", "lightmapscale"].iter().filter_map(|k| like.iter().find(|(kk, _)| kk == k).map(|(_, v)| (*k, v.clone()))).collect();
        }
        if let Some(m) = front.filter(|_| same(frame.n) && (fd - d).abs() < 0.01) {
            set.retain(|(k, _)| *k != "material");
            set.push(("material", m.to_string()));
        }
        if !set.is_empty() {
            out = crate::brushedit::set_side(&out, i, &set);
        }
    }
    out
}

pub fn solids(t: &Text, host: &[&str], mut fresh: impl FnMut() -> u64) -> Result<Solids, String> {
    let sh = shape(t)?;
    let letters = t.mat.as_str();
    let f = &t.frame;
    let mut pieces = Vec::new();
    for p in &sh.letters {
        pieces.push(prism(f, p, sh.z.0, sh.z.1, letters, &mut fresh)?);
    }
    if let Some((p, z0, z1)) = &sh.plate {
        pieces.push(prism(f, p, *z0, *z1, t.back.as_deref().unwrap_or(letters), &mut fresh)?);
    }
    let face = t.host.as_ref().map(|h| t.back.clone().unwrap_or_else(|| h.mat.clone()));
    for p in &sh.around {
        let raw = prism(f, p, sh.z.0, sh.z.1, letters, &mut fresh)?;
        pieces.push(dress(&raw, host, f, face.as_deref()));
    }
    let wall = match &sh.wall {
        Some((p, z0, z1)) => {
            let raw = prism(f, p, *z0, *z1, letters, &mut fresh)?;
            // the floor of the cut faces out at -d: the letters' look
            let fl = Frame { o: f.at([0.0, 0.0], *z1), ..*f };
            Some(dress(&dress(&raw, host, f, None), &[], &fl, Some(letters)))
        }
        None => None,
    };
    Ok(Solids { pieces, wall })
}

/// The back wall cut text leaves of its block, for finding that block again.
pub fn wall_text(t: &Text) -> Option<String> {
    let mut id = 0;
    solids(t, &[], || {
        id += 1;
        id
    })
    .ok()?
    .wall
}

/// Puts cut text on the block `host` (its solid) under the text's point: the frame takes the face's axes and
/// the text keeps the face's outline, thickness and material. Err says why letters cannot be cut there.
pub fn on_host(t: &mut Text, host: &str) -> Result<(), String> {
    if crate::brushedit::has_disp(host) {
        return Err(crate::cmds::fill("В рельефе буквы не вырезать — {mouse:left} по блоку"));
    }
    let n = t.frame.n;
    let d = n[0] * t.frame.o[0] + n[1] * t.frame.o[1] + n[2] * t.frame.o[2];
    let (f, pts, thick) = host_of(host, n, d)?;
    let at = f.local(t.frame.o);
    let mat = crate::brushedit::side_kvs(host)
        .iter()
        .find(|kv| crate::polyblock::side_plane(kv).is_some_and(|(m, e)| m[0] * n[0] + m[1] * n[1] + m[2] * n[2] > 0.9999 && (e - d).abs() < 0.01))
        .and_then(|kv| kv.iter().find(|(k, _)| k == "material").map(|(_, v)| v.clone()))
        .ok_or("У этой грани нет своего материала")?;
    t.frame = Frame { o: t.frame.o, u: f.u, v: f.v, n: f.n };
    t.host = Some(Host { pts: pts.iter().map(|p| [p[0] - at[0], p[1] - at[1]]).collect(), t: thick, mat });
    Ok(())
}

/// The block cut text was cut into, whole again: its back wall (or, cut right through, the pieces around
/// the letters) give it its sides, its face gets its own material back.
pub fn restored(t: &Text, old: &[&str], fresh: impl FnMut() -> u64) -> Result<String, String> {
    let host = t.host.as_ref().ok_or("Эта надпись не вырезана")?;
    let mut fresh = fresh;
    let raw = prism(&t.frame, &host.pts, -host.t, 0.0, &host.mat, &mut fresh)?;
    Ok(dress(&raw, old, &t.frame, Some(&host.mat)))
}

/// The area of the letters' faces (square units): their blocks' volume is this times their depth.
pub fn letters_area(t: &Text) -> f64 {
    lay(t).letters.iter().flat_map(|l| l.1.iter()).map(|p| area(p)).sum()
}

/// The edges of the letters for the ghost.
pub fn ghost(t: &Text) -> Vec<(V3, V3)> {
    let laid = lay(t);
    let d = t.d.round();
    let (z0, z1) = match t.mode {
        Mode::Raised => (0.0, d),
        Mode::Cut => (-d.min(t.host.as_ref().map_or(d, |h| h.t)), 0.0),
        Mode::Apart => (-(d / 2.0).floor(), d - (d / 2.0).floor()),
    };
    let mut out = Vec::new();
    for r in laid.letters.iter().flat_map(|l| l.0.iter()) {
        let r = t.spun(r);
        for i in 0..r.len() {
            let (a, b) = (r[i], r[(i + 1) % r.len()]);
            for z in [z0, z1] {
                out.push((t.frame.at(a, z), t.frame.at(b, z)));
            }
        }
    }
    out
}

// ---- the recipe

/// A material or the text in the recipe: `%`, quotes, backslashes, braces, spaces and control characters
/// as `%XX`; letters of any script stay as they are.
pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c == '%' || c == '"' || c == '\\' || c == '{' || c == '}' || c == ' ' || c == ';' || c == '=' || c.is_control() {
            let mut b = [0u8; 4];
            for x in c.encode_utf8(&mut b).bytes() {
                out += &format!("%{x:02X}");
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn unescape(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn num(v: f64) -> String {
    crate::build::geom::fmt(v)
}

pub fn format(t: &Text) -> String {
    let v = |a: V3| a.map(|x| crate::brushedit::fmt(x, 9)).join(",");
    let f = &t.frame;
    let mut s = format!(
        "text1 m={} f={} h={} d={} g={} a={} t={} q={} o={};{};{};{}",
        t.mode.code(),
        t.font.code(),
        num(t.h),
        num(t.d),
        num(t.gap),
        t.align.code(),
        num(t.turn),
        t.q,
        v(f.o),
        v(f.u),
        v(f.v),
        v(f.n)
    );
    s += &format!(" l={}", escape(&t.mat));
    if let Some(b) = &t.back {
        s += &format!(" b={}", escape(b));
    }
    if let Some(m) = t.pad {
        s += &format!(" bm={}", num(m));
    }
    if let Some(z) = t.plate {
        s += &format!(" bt={}", num(z));
    }
    if let Some(h) = &t.host {
        let p: Vec<String> = h.pts.iter().map(|q| format!("{},{}", num(q[0]), num(q[1]))).collect();
        s += &format!(" w={} e={} p={}", num(h.t), escape(&h.mat), p.join(";"));
    }
    s + &format!(" s={}", escape(&t.s))
}

pub fn parse(s: &str) -> Option<Text> {
    read(s).filter(|t| t.why_not().is_none() && (t.mode == Mode::Cut) == t.host.is_some())
}

/// A text asked for from the interface: read as it is, the checks come when it is made.
pub fn parse_new(s: &str) -> Option<Text> {
    read(s)
}

fn read(s: &str) -> Option<Text> {
    let mut it = s.split(' ');
    if it.next()? != "text1" {
        return None;
    }
    let nums = |t: &str| t.split(',').map(|x| x.trim().parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>();
    let (mut mode, mut font, mut h, mut d, mut gap, mut align, mut turn, mut q, mut frame, mut back, mut text) = (None, None, None, None, None, None, None, None, None, None, None);
    let (mut w, mut e, mut p, mut mat) = (None, None, None, None);
    let (mut pad, mut plate) = (None, None);
    for tok in it {
        let (k, v) = tok.split_once('=')?;
        match k {
            "m" => mode = Mode::of(v),
            "f" => font = Font::of(v),
            "h" => h = v.parse::<f64>().ok(),
            "d" => d = v.parse::<f64>().ok(),
            "g" => gap = v.parse::<f64>().ok(),
            "a" => align = Align::of(v),
            "t" => turn = v.parse::<f64>().ok(),
            "q" => q = v.parse::<u8>().ok().filter(|q| *q <= 2),
            "o" => {
                let a: Vec<V3> = v.split(';').map(|q| nums(q).filter(|n| n.len() == 3).map(|n| [n[0], n[1], n[2]])).collect::<Option<Vec<V3>>>()?;
                if a.len() != 4 {
                    return None;
                }
                frame = Some(Frame { o: a[0], u: a[1], v: a[2], n: a[3] });
            }
            "b" => back = Some(unescape(v)?),
            "bm" => pad = Some(v.parse::<f64>().ok().filter(|x| (0.0..=MAX_PAD).contains(x))?),
            "bt" => plate = Some(v.parse::<f64>().ok().filter(|x| (1.0..=MAX_PLATE).contains(x))?),
            "l" => mat = Some(unescape(v)?),
            "w" => w = v.parse::<f64>().ok(),
            "e" => e = Some(unescape(v)?),
            "p" => p = v.split(';').map(|q| nums(q).filter(|n| n.len() == 2).map(|n| [n[0], n[1]])).collect::<Option<Vec<V2>>>(),
            "s" => text = Some(unescape(v)?),
            _ => {}
        }
    }
    let frame = frame?;
    if [frame.u, frame.v, frame.n].iter().any(|a| ((a[0] * a[0] + a[1] * a[1] + a[2] * a[2]) - 1.0).abs() > 1e-3) {
        return None;
    }
    let host = match (w, e, p) {
        (Some(t), Some(mat), Some(pts)) if t >= 1.0 && pts.len() >= 3 && area(&pts) > 0.0 => Some(Host { pts, t, mat }),
        (None, None, None) => None,
        _ => return None,
    };
    Some(Text { s: text?, mode: mode?, font: font?, h: h?, d: d?, gap: gap?.clamp(0.0, 200.0), align: align?, turn: turn?, q: q?, frame, mat: mat.filter(|m: &String| !m.is_empty())?, back, pad, plate, host })
}

/// The text in a brush entity's keys, if its pieces still are what it makes.
pub fn live(kv: &[(String, String)], texts: &[&str]) -> Option<Text> {
    let t = kv.iter().find(|(k, _)| k == KEY).and_then(|(_, v)| parse(v))?;
    let mut id = 0;
    let made = solids(&t, &[], || {
        id += 1;
        id
    })
    .ok()?;
    crate::polyblock::same_pieces(&made.pieces, texts, 1.0).then_some(t)
}

/// The text's keys after all its blocks moved by `m`: its frame goes along. A mirror would turn the letters
/// back to front: the text is an ordinary group of blocks from then on.
pub fn carry(h: &mut crate::doc::Head, m: &crate::brushedit::Rigid) {
    let Some(t) = h.get(KEY).and_then(parse) else { return };
    if m.mirrors() {
        h.set(KEY, PLAIN.to_string());
        return;
    }
    h.set(KEY, format(&Text { frame: t.frame.moved(m), ..t }));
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

    fn wall_text(s: &str, mode: Mode) -> Text {
        Text { s: s.into(), mode, font: Font::Sans, h: 48.0, d: 8.0, gap: 0.0, align: Align::Center, turn: 0.0, q: 0, frame: Frame::on_face([0.0, -1.0, 0.0], 0.0), mat: "M".into(), back: None, pad: None, plate: None, host: None }
    }

    fn vol(ts: &[String]) -> f64 {
        ts.iter().map(|t| crate::reshape::volume(t).unwrap()).sum()
    }

    /// Every letter, digit and sign a sign would need, in both fonts, at small and large heights: rings
    /// that keep clear, convex pieces that fill them exactly, no piece thinner than the grid.
    #[test]
    fn every_glyph_is_convex_pieces_that_fill_it() {
        let chars: Vec<char> = ('A'..='Z').chain('a'..='z').chain('0'..='9').chain('А'..='я').chain("ЁёЙй№.,:;!?-+()\"'«»/%".chars()).collect();
        for font in Font::ALL {
            for h in [24.0, 32.0, 48.0, 200.0, 700.0] {
                for q in [0, 2] {
                    for &c in &chars {
                        let g = glyph(font, c, h, q);
                        assert!(!g.missing, "{font:?} {h} {c}: the font has it");
                        let want: f64 = {
                            let n = g.rings.len();
                            (0..n).map(|i| {
                                let dep = (0..n).filter(|&j| j != i && inside(g.rings[i][0], &g.rings[j])).count();
                                if dep % 2 == 0 { area(&g.rings[i]).abs() } else { -area(&g.rings[i]).abs() }
                            }).sum()
                        };
                        let got: f64 = g.pieces.iter().map(|p| area(p)).sum();
                        // only slivers thinner than the grid are left out, and few of them
                        let lost = if h < 48.0 { 0.05 } else { 0.015 };
                        assert!(got <= want + 1e-6 && got >= want * (1.0 - lost), "{font:?} {h} q{q} «{c}»: pieces {got} of {want}");
                        for p in &g.pieces {
                            assert!(convex(p), "{font:?} {h} «{c}»: {p:?}");
                            assert!(p.iter().all(|q| q[0].fract() == 0.0 && q[1].fract() == 0.0), "on the grid");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn holes_are_left_open_and_pieces_stay_few() {
        for (c, holes) in [('О', 1), ('А', 1), ('Б', 1), ('Р', 1), ('8', 2), ('В', 2), ('Ж', 0)] {
            let g = glyph(Font::Sans, c, 48.0, 0);
            assert_eq!(g.rings.len(), 1 + holes, "«{c}»");
            assert!(g.pieces.len() <= 40, "«{c}»: {} pieces", g.pieces.len());
        }
        // a simpler cut gives fewer blocks
        let fine: usize = "Склад №3".chars().map(|c| glyph(Font::Sans, c, 48.0, 0).pieces.len()).sum();
        let rough: usize = "Склад №3".chars().map(|c| glyph(Font::Sans, c, 48.0, 2).pieces.len()).sum();
        assert!(rough < fine, "{rough} < {fine}");
    }

    #[test]
    fn raised_and_standing_letters_are_proper_blocks() {
        for mode in [Mode::Raised, Mode::Apart] {
            for s in ["ВХОД 24", "Склад №3", "ёй 0-9 !?"] {
                let t = wall_text(s, mode);
                let sh = shape(&t).unwrap();
                let made = solids(&t, &[], ids()).unwrap();
                assert_eq!(made.pieces.len(), sh.count());
                for p in &made.pieces {
                    assert!(crate::freecut::fault(p).is_none(), "{s}: {:?}", crate::freecut::fault(p));
                }
                let area_all: f64 = sh.letters.iter().map(|p| area(p)).sum();
                assert!((vol(&made.pieces) - area_all * 8.0).abs() < 1e-3 * area_all, "{s}");
            }
        }
        // the middle of the capitals is on the point on a wall; standing letters stand on it
        let laid = lay(&wall_text("ВХОД", Mode::Raised));
        // «Д» hangs below the line
        assert!(laid.lo[1] >= -36.0 && laid.hi[1] <= 25.0, "{:?} {:?}", laid.lo, laid.hi);
        let laid = lay(&wall_text("ВХОД", Mode::Apart));
        assert_eq!(laid.lo[1], 0.0);
    }

    #[test]
    fn cut_text_keeps_a_back_wall_and_fills_the_face() {
        let host = brushedit_box([-256.0, 0.0, 0.0], [256.0, 32.0, 128.0]);
        let (frame, pts, thick) = host_of(&host, [0.0, -1.0, 0.0], 0.0).unwrap();
        assert_eq!(thick, 32.0);
        let o = frame.at([0.0, 64.0], 0.0);
        let mut t = wall_text("ВХОД 24", Mode::Cut);
        t.frame = Frame { o, ..frame };
        let local: Vec<V2> = pts.iter().map(|p| [p[0] - frame.local(o)[0], p[1] - frame.local(o)[1]]).collect();
        t.host = Some(Host { pts: local, t: thick, mat: "FACE".into() });
        t.mat = "IN".into();
        let made = solids(&t, &[&host], ids()).unwrap();
        let wall = made.wall.clone().unwrap();
        let sh = shape(&t).unwrap();
        let letters: f64 = lay(&t).letters.iter().map(|l| {
            let n = l.0.len();
            (0..n).map(|i| {
                let dep = (0..n).filter(|&j| j != i && inside(l.0[i][0], &l.0[j])).count();
                if dep % 2 == 0 { area(&l.0[i]).abs() } else { -area(&l.0[i]).abs() }
            }).sum::<f64>()
        }).sum();
        let whole = 512.0 * 128.0 * 32.0;
        let got = vol(&made.pieces) + crate::reshape::volume(&wall).unwrap();
        assert!((got - (whole - letters * 8.0)).abs() < 1.0, "{got} {}", whole - letters * 8.0);
        assert_eq!(made.pieces.len(), sh.around.len());
        for p in made.pieces.iter().chain([&wall]) {
            assert!(crate::freecut::fault(p).is_none());
        }
        // the face around keeps the block's look; the floor of the cut takes the letters'
        assert!(made.pieces.iter().all(|p| crate::brushedit::side_kvs(p).iter().any(|kv| kv.iter().any(|(k, v)| k == "material" && v == "FACE"))));
        assert!(crate::brushedit::side_kvs(&wall).iter().any(|kv| kv.iter().any(|(k, v)| k == "material" && v == "IN")));
        // right through: no wall, the letters open
        t.d = 40.0;
        let through = solids(&t, &[&host], ids()).unwrap();
        assert!(through.wall.is_none());
        let got = vol(&through.pieces);
        assert!((got - (whole - letters * 32.0)).abs() < 1.0);
        // taken away again: the block as it was
        let back = restored(&t, &[&wall], ids()).unwrap();
        assert!((crate::reshape::volume(&back).unwrap() - whole).abs() < 1e-6);
        // too big for the face
        t.h = 400.0;
        assert!(shape(&t).is_err());
        // a slanted block is refused
        let wedge = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 32.0, 0.0], [64.0, 32.0, 0.0], [0.0, 0.0, 64.0], [64.0, 0.0, 64.0], [0.0, 16.0, 64.0], [64.0, 16.0, 64.0]], "M", ids()).unwrap();
        assert!(host_of(&wedge, [0.0, 0.0, 1.0], 64.0).is_err());
    }

    fn brushedit_box(lo: V3, hi: V3) -> String {
        crate::brushedit::box_solid(lo, hi, "FACE", ids())
    }

    #[test]
    fn the_recipe_reads_back_with_any_characters() {
        let mut t = wall_text("«\"}{\\» ё й 0123 №3 — 50% = ;", Mode::Raised);
        t.back = Some("my mats/plate \"x\"".into());
        t.turn = 30.0;
        let s = format(&t);
        assert!(!s.contains('"') && !s.contains('\\') && !s.contains('{') && !s.contains('}'), "{s}");
        assert!(s.len() < 1000);
        assert_eq!(parse(&s), Some(t.clone()));
        let mut c = wall_text("Склад", Mode::Cut);
        c.host = Some(Host { pts: vec![[-100.0, -50.0], [100.0, -50.0], [100.0, 50.0], [-100.0, 50.0]], t: 16.0, mat: "BRICK/X".into() });
        assert_eq!(parse(&format(&c)), Some(c.clone()));
        // damaged keys are no text
        for bad in ["text1 m=raised", "text2 m=raised", &format(&c).replace("w=16 ", ""), &format(&t).replace("h=48", "h=2"), &format(&t).replace("s=", "s=%G")] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        assert!(unescape(&escape("ё")).as_deref() == Some("ё"));
        // the longest text still fits a keyvalue
        let long = Text { s: "Ж\"".repeat(MAX_CHARS / 2), ..t };
        assert!(format(&long).len() < 1024);
    }

    #[test]
    fn damaged_numbers_frames_and_odd_characters_are_refused() {
        let t = wall_text("ВХОД", Mode::Raised);
        let s = format(&t);
        for bad in [s.replace("g=0", "g=NaN"), s.replace("t=0", "t=inf")] {
            assert!(parse(&bad).is_none(), "{bad}");
        }
        // a frame whose axes are unit but not square to each other, or far off the map
        let mut skew = t.clone();
        skew.frame.v = [0.6, 0.0, 0.8];
        assert!(parse(&format(&skew)).is_none());
        let mut far = t.clone();
        far.frame.o = [1e9, 0.0, 0.0];
        assert!(parse(&format(&far)).is_none());
        for odd in ["А\tБ", "А\nБ", "е\u{301}", "שלום", "\u{202E}abc"] {
            let x = Text { s: odd.into(), ..t.clone() };
            assert!(x.why_not().is_some_and(|w| w.starts_with("В шрифте нет")), "{odd:?}");
        }
        // the plate keeps its own margin and thickness through the recipe
        let p = Text { back: Some("M".into()), pad: Some(20.0), plate: Some(6.0), ..t.clone() };
        assert_eq!(parse(&format(&p)), Some(p.clone()));
        let sh = shape(&p).unwrap();
        let (r, z0, z1) = sh.plate.clone().unwrap();
        assert_eq!((z0, z1, sh.z.0), (0.0, 6.0, 6.0));
        let lo = shape(&Text { pad: Some(0.0), ..p.clone() }).unwrap().plate.unwrap().0;
        let wide = |q: &[V2]| q.iter().map(|v| v[0]).fold(f64::MIN, f64::max) - q.iter().map(|v| v[0]).fold(f64::MAX, f64::min);
        assert!((wide(&r) - wide(&lo) - 40.0).abs() < 1e-6);
        assert!(parse(&format(&p).replace("bt=6", "bt=0")).is_none());
    }

    #[test]
    fn missing_characters_are_boxes_and_named() {
        let t = wall_text("A☃B", Mode::Raised);
        let laid = lay(&t);
        assert_eq!(laid.missing, vec!['☃']);
        assert_eq!(laid.letters.len(), 3);
        assert!(shape(&t).is_ok());
    }

    #[test]
    fn the_text_follows_its_block() {
        let t = wall_text("ВХОД 24", Mode::Raised);
        let made = solids(&t, &[], ids()).unwrap();
        let mut kv = vec![(KEY.to_string(), format(&t))];
        let texts: Vec<&str> = made.pieces.iter().map(|s| s.as_str()).collect();
        assert!(live(&kv, &texts).is_some());
        let m = crate::brushedit::Rigid::rot_z(90.0, [0.0, 0.0, 0.0]).then(&crate::brushedit::Rigid::translate([128.0, 64.0, 0.0]));
        let moved: Vec<String> = made.pieces.iter().map(|p| crate::brushedit::transform(p, &m)).collect();
        let mut h = crate::doc::Head { kv: kv.clone(), conn: String::new() };
        carry(&mut h, &m);
        kv = h.kv;
        let texts: Vec<&str> = moved.iter().map(|s| s.as_str()).collect();
        assert!(live(&kv, &texts).is_some(), "{kv:?}");
    }
}
