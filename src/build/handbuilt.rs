//! Buildings put together from any blocks. The room around a point is traced in plan at one height on a
//! fine grid, with gaps such as doors closed, and each side of the trace is laid back onto the face of the
//! block it runs along, so the outline has the blocks' own corners. Floors, ceilings and roofs then fit
//! walls the house tool never made: separate blocks of any thickness and height, overlapping or a little
//! apart at the corners, at any angle.

use std::collections::VecDeque;

use super::geom::{V2, V3, add2, cross2, dot2, left, len2, mul2, sub2, unit2};

/// A block as the search sees it: the corners of its faces.
#[derive(Clone, Debug)]
pub struct Block {
    pub id: u64,
    pub faces: Vec<Vec<V3>>,
    pub lo: V3,
    pub hi: V3,
}

impl Block {
    pub fn new(id: u64, faces: Vec<Vec<V3>>) -> Option<Block> {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for v in faces.iter().flatten() {
            for k in 0..3 {
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        (lo[0] < hi[0] && lo[1] < hi[1] && lo[2] < hi[2]).then_some(Block { id, faces, lo, hi })
    }

    /// An upright prism over a convex counter-clockwise footprint.
    pub fn prism(id: u64, foot: &[V2], z0: f64, z1: f64) -> Block {
        let n = foot.len();
        let mut faces = vec![foot.iter().map(|p| [p[0], p[1], z1]).collect(), foot.iter().rev().map(|p| [p[0], p[1], z0]).collect()];
        for i in 0..n {
            let (a, b) = (foot[i], foot[(i + 1) % n]);
            faces.push(vec![[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]]);
        }
        Block::new(id, faces).expect("a prism with area and height")
    }

    /// The cut through it at height `z`, counter-clockwise in plan.
    pub fn section(&self, z: f64) -> Option<Vec<V2>> {
        if z <= self.lo[2] + 1e-6 || z >= self.hi[2] - 1e-6 {
            return None;
        }
        let mut pts = Vec::new();
        for f in &self.faces {
            let n = f.len();
            for i in 0..n {
                let (a, b) = (f[i], f[(i + 1) % n]);
                if (a[2] - z) * (b[2] - z) < 0.0 {
                    let t = (z - a[2]) / (b[2] - a[2]);
                    pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
                } else if (a[2] - z).abs() < 1e-9 {
                    pts.push([a[0], a[1]]);
                }
            }
        }
        let h = hull(&pts);
        (h.len() >= 3 && area(&h) > 0.25).then_some(h)
    }

    /// Everything of it seen from above.
    pub fn plan(&self) -> Vec<V2> {
        hull(&self.faces.iter().flatten().map(|v| [v[0], v[1]]).collect::<Vec<_>>())
    }
}

/// Convex hull, counter-clockwise, without points on its sides.
pub fn hull(pts: &[V2]) -> Vec<V2> {
    let mut p: Vec<V2> = pts.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| len2(sub2(*a, *b)) < 1e-6);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: V2, a: V2, b: V2| cross2(sub2(a, o), sub2(b, o));
    let mut lo: Vec<V2> = Vec::new();
    for q in &p {
        while lo.len() >= 2 && turn(lo[lo.len() - 2], lo[lo.len() - 1], *q) <= 1e-9 {
            lo.pop();
        }
        lo.push(*q);
    }
    let mut up: Vec<V2> = Vec::new();
    for q in p.iter().rev() {
        while up.len() >= 2 && turn(up[up.len() - 2], up[up.len() - 1], *q) <= 1e-9 {
            up.pop();
        }
        up.push(*q);
    }
    lo.pop();
    up.pop();
    lo.extend(up);
    lo
}

pub fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// `p` inside a convex counter-clockwise polygon grown by `m` on every side.
fn in_convex(poly: &[V2], p: V2, m: f64) -> bool {
    let n = poly.len();
    (0..n).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let l = len2(sub2(b, a));
        l < 1e-9 || cross2(sub2(b, a), sub2(p, a)) / l >= -m
    })
}

/// What the person asked for beyond the guess: only these blocks (a selection), these too, not these.
#[derive(Clone, Debug, Default)]
pub struct Want {
    pub only: Vec<u64>,
    pub add: Vec<u64>,
    pub skip: Vec<u64>,
}

/// One side of an outline: the blocks it runs along, how thick and how high they are there; `guessed`
/// when no block stands there and the side only closes the outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub ids: Vec<u64>,
    pub thick: f64,
    pub top: f64,
    pub guessed: bool,
}

#[derive(Clone, Debug)]
pub struct Outline {
    /// The room's side of the walls and their outer faces, counter-clockwise; side `i` runs from point `i`
    /// to the next one of `inner`, and the same side of `outer`.
    pub inner: Vec<V2>,
    pub outer: Vec<V2>,
    pub sides: Vec<Side>,
    /// Every block the outline was laid on.
    pub taken: Vec<u64>,
    /// Lowest foot, highest and lowest top of those blocks.
    pub foot: f64,
    pub top: f64,
    pub low: f64,
    /// Openings in a wall the outline ran across (doors).
    pub doors: usize,
    /// Some side has no wall: the outline was closed by a guess.
    pub open: bool,
    /// Height it was traced at.
    pub level: f64,
}

pub const NONE: &str = "вокруг точки нет стен";

/// Widest gap closed along a wall, from each side: a door up to twice this wide does not let the room out.
const GAPS: [f64; 4] = [6.0, 16.0, 30.0, 52.0];
/// Grid cells across the window the room is looked for in.
const CELLS: f64 = 640.0;

struct Grid {
    x0: f64,
    y0: f64,
    c: f64,
    nx: usize,
    ny: usize,
}

impl Grid {
    fn at(&self, i: usize, j: usize) -> V2 {
        [self.x0 + (i as f64 + 0.5) * self.c, self.y0 + (j as f64 + 0.5) * self.c]
    }
    fn cell(&self, p: V2) -> Option<(usize, usize)> {
        let i = ((p[0] - self.x0) / self.c).floor();
        let j = ((p[1] - self.y0) / self.c).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.nx && (j as usize) < self.ny).then(|| (i as usize, j as usize))
    }
    fn corner(&self, i: isize, j: isize) -> V2 {
        [self.x0 + i as f64 * self.c, self.y0 + j as f64 * self.c]
    }
}

/// Distance in units from every cell to the nearest source cell (8-neighbour chamfer, within a few percent).
fn chamfer(g: &Grid, src: &[bool]) -> Vec<f32> {
    let (nx, ny) = (g.nx, g.ny);
    let (a, d) = (g.c as f32, (g.c * std::f64::consts::SQRT_2) as f32);
    let mut v: Vec<f32> = src.iter().map(|s| if *s { 0.0 } else { f32::MAX }).collect();
    for j in 0..ny {
        for i in 0..nx {
            let k = j * nx + i;
            let mut m = v[k];
            if i > 0 {
                m = m.min(v[k - 1] + a);
            }
            if j > 0 {
                m = m.min(v[k - nx] + a);
                if i > 0 {
                    m = m.min(v[k - nx - 1] + d);
                }
                if i + 1 < nx {
                    m = m.min(v[k - nx + 1] + d);
                }
            }
            v[k] = m;
        }
    }
    for j in (0..ny).rev() {
        for i in (0..nx).rev() {
            let k = j * nx + i;
            let mut m = v[k];
            if i + 1 < nx {
                m = m.min(v[k + 1] + a);
            }
            if j + 1 < ny {
                m = m.min(v[k + nx] + a);
                if i + 1 < nx {
                    m = m.min(v[k + nx + 1] + d);
                }
                if i > 0 {
                    m = m.min(v[k + nx - 1] + d);
                }
            }
            v[k] = m;
        }
    }
    v
}

/// Cells reachable from `seed` through cells `ok`, four ways; and whether they reach the grid's edge.
fn flood(g: &Grid, seed: usize, ok: &dyn Fn(usize) -> bool) -> (Vec<bool>, bool) {
    let mut seen = vec![false; g.nx * g.ny];
    let mut q = VecDeque::new();
    seen[seed] = true;
    q.push_back(seed);
    let mut edge = false;
    while let Some(k) = q.pop_front() {
        let (i, j) = (k % g.nx, k / g.nx);
        if i == 0 || j == 0 || i + 1 == g.nx || j + 1 == g.ny {
            edge = true;
        }
        let mut go = |n: usize| {
            if !seen[n] && ok(n) {
                seen[n] = true;
                q.push_back(n);
            }
        };
        if i > 0 {
            go(k - 1);
        }
        if i + 1 < g.nx {
            go(k + 1);
        }
        if j > 0 {
            go(k - g.nx);
        }
        if j + 1 < g.ny {
            go(k + g.nx);
        }
    }
    (seen, edge)
}

/// The outer boundary of a set of cells, counter-clockwise, through cell corners.
fn boundary(g: &Grid, on: &[bool]) -> Option<Vec<V2>> {
    let inside = |i: isize, j: isize| i >= 0 && j >= 0 && (i as usize) < g.nx && (j as usize) < g.ny && on[j as usize * g.nx + i as usize];
    let mut next: std::collections::HashMap<(isize, isize), Vec<(isize, isize)>> = Default::default();
    for j in 0..g.ny as isize {
        for i in 0..g.nx as isize {
            if !inside(i, j) {
                continue;
            }
            for (open, s, e) in [
                (!inside(i, j - 1), (i, j), (i + 1, j)),
                (!inside(i + 1, j), (i + 1, j), (i + 1, j + 1)),
                (!inside(i, j + 1), (i + 1, j + 1), (i, j + 1)),
                (!inside(i - 1, j), (i, j + 1), (i, j)),
            ] {
                if open {
                    next.entry(s).or_default().push(e);
                }
            }
        }
    }
    // loops; where two cells touch only at a corner the walk keeps the region on its left by taking the
    // rightmost way on
    let mut best: Option<Vec<V2>> = None;
    let mut best_a = 0.0;
    let mut used: std::collections::HashSet<((isize, isize), (isize, isize))> = Default::default();
    let starts: Vec<((isize, isize), (isize, isize))> = next.iter().flat_map(|(s, es)| es.iter().map(move |e| (*s, *e))).collect();
    for (s0, e0) in starts {
        if used.contains(&(s0, e0)) {
            continue;
        }
        let mut pts = Vec::new();
        let (mut s, mut e) = (s0, e0);
        let mut guard = 0;
        loop {
            used.insert((s, e));
            pts.push(g.corner(s.0, s.1));
            let d = (e.0 - s.0, e.1 - s.1);
            let outs = next.get(&e).cloned().unwrap_or_default();
            let pick = |want: (isize, isize)| outs.iter().find(|o| (o.0 - e.0, o.1 - e.1) == want && !used.contains(&(e, **o))).copied();
            let right = (d.1, -d.0);
            let l = (-d.1, d.0);
            let Some(n) = pick(right).or_else(|| pick(d)).or_else(|| pick(l)) else { break };
            s = e;
            e = n;
            guard += 1;
            if (s, e) == (s0, e0) || guard > 4 * (g.nx + g.ny) * 8 {
                break;
            }
        }
        let a = area(&pts);
        if a > best_a {
            best_a = a;
            best = Some(pts);
        }
    }
    best.map(|p| drop_straight(&p, 1e-9))
}

/// Points lying on the line between their neighbours dropped, and repeats.
fn drop_straight(p: &[V2], tol: f64) -> Vec<V2> {
    let mut v: Vec<V2> = p.to_vec();
    v.dedup_by(|a, b| len2(sub2(*a, *b)) < 1e-6);
    while v.len() > 1 && len2(sub2(v[0], v[v.len() - 1])) < 1e-6 {
        v.pop();
    }
    let mut changed = true;
    while changed && v.len() > 3 {
        changed = false;
        let n = v.len();
        for i in 0..n {
            let (a, b, c) = (v[(i + n - 1) % n], v[i], v[(i + 1) % n]);
            let l = len2(sub2(c, a));
            if l < 1e-9 || cross2(sub2(c, a), sub2(b, a)).abs() / l <= tol && dot2(sub2(b, a), sub2(c, b)) >= 0.0 {
                v.remove(i);
                changed = true;
                break;
            }
        }
    }
    v
}

/// Douglas–Peucker on a closed outline.
fn simplify_closed(p: &[V2], tol: f64) -> Vec<V2> {
    let n = p.len();
    if n <= 4 {
        return p.to_vec();
    }
    let far = (1..n).max_by(|&a, &b| len2(sub2(p[a], p[0])).total_cmp(&len2(sub2(p[b], p[0])))).unwrap_or(n / 2);
    fn dp(p: &[V2], tol: f64, out: &mut Vec<V2>) {
        let (a, b) = (p[0], p[p.len() - 1]);
        let (mut k, mut m) = (0, 0.0);
        for (i, q) in p.iter().enumerate().take(p.len() - 1).skip(1) {
            let d = super::geom::seg_dist(*q, a, b).0;
            if d > m {
                m = d;
                k = i;
            }
        }
        if m > tol {
            dp(&p[..=k], tol, out);
            dp(&p[k..], tol, out);
        } else {
            out.push(a);
        }
    }
    let mut out = Vec::new();
    let first: Vec<V2> = p[..=far].to_vec();
    let mut second: Vec<V2> = p[far..].to_vec();
    second.push(p[0]);
    dp(&first, tol, &mut out);
    dp(&second, tol, &mut out);
    drop_straight(&out, 1e-6)
}

/// A side of the trace laid on a block face: the face's line (a point and the direction along the
/// outline), how far along it the trace runs, and the wall.
#[derive(Clone, Debug)]
struct Run {
    a: V2,
    d: V2,
    s0: f64,
    s1: f64,
    walls: Vec<usize>,
    /// The trace between the run before and this one had sides on no face, this long.
    gap_before: f64,
    /// Where the faces it lies on start and end along it.
    f0: f64,
    f1: f64,
}

impl Run {
    /// Its start and end, carried to its faces' ends when the trace stops just short of them (it rounds
    /// the corner of a wall's end by a cell or two).
    fn ends(&self, c: f64) -> (V2, V2) {
        let s0 = if (self.s0 - self.f0).abs() <= 2.0 * c + 3.0 { self.f0 } else { self.s0 };
        let s1 = if (self.s1 - self.f1).abs() <= 2.0 * c + 3.0 { self.f1 } else { self.s1 };
        (add2(self.a, mul2(self.d, s0)), add2(self.a, mul2(self.d, s1)))
    }
}

fn meet(a: V2, d: V2, b: V2, e: V2) -> Option<V2> {
    let den = cross2(d, e);
    if den.abs() < (8.0f64).to_radians().sin() {
        return None;
    }
    let t = cross2(sub2(b, a), e) / den;
    Some(add2(a, mul2(d, t)))
}

/// A simple polygon: no two sides cross or touch away from their shared corners.
pub fn is_simple(p: &[V2]) -> bool {
    let n = p.len();
    if n < 3 {
        return false;
    }
    let hits = |a: V2, b: V2, c: V2, d: V2| {
        let o = |p: V2, q: V2, r: V2| cross2(sub2(q, p), sub2(r, p));
        let (d1, d2, d3, d4) = (o(c, d, a), o(c, d, b), o(a, b, c), o(a, b, d));
        (d1 > 1e-9 && d2 < -1e-9 || d1 < -1e-9 && d2 > 1e-9) && (d3 > 1e-9 && d4 < -1e-9 || d3 < -1e-9 && d4 > 1e-9)
    };
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if hits(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                return false;
            }
        }
    }
    true
}

/// Each side's line moved out by its own distance; neighbours meet where their lines cross.
pub fn grow(p: &[V2], by: &[f64]) -> Vec<V2> {
    let n = p.len();
    let line = |i: usize| {
        let d = unit2(sub2(p[(i + 1) % n], p[i]));
        let out = mul2(left(d), -by[i]);
        (add2(p[i], out), d)
    };
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let (a, d) = line((i + n - 1) % n);
        let (b, e) = line(i);
        let den = cross2(d, e);
        if den.abs() < 1e-6 {
            v.push(b);
        } else {
            let t = cross2(sub2(b, a), e) / den;
            v.push(add2(a, mul2(d, t)));
        }
    }
    v
}

/// The outline of the room around `p`, traced at height `z` among `blocks`.
pub fn find(blocks: &[Block], p: V2, z: f64, want: &Want) -> Result<Outline, String> {
    let mut walls: Vec<(usize, Vec<V2>)> = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        if want.skip.contains(&b.id) {
            continue;
        }
        let forced = want.only.contains(&b.id) || want.add.contains(&b.id);
        if !want.only.is_empty() && !forced {
            continue;
        }
        let s = match b.section(z) {
            Some(s) => s,
            None if forced => b.plan(),
            None => continue,
        };
        // a block the point is inside is under or over it: a floor, a roof, the ground; one it only touches
        // is the wall the pointer is on
        if s.len() < 3 || in_convex(&s, p, -0.5) {
            continue;
        }
        walls.push((i, s));
    }
    if walls.is_empty() {
        return Err(NONE.into());
    }
    // how far the walls are around the point, seen straight from it
    let mut seen_walls: Vec<usize> = Vec::new();
    let mut reach: f64 = 0.0;
    for k in 0..96 {
        let a = k as f64 / 96.0 * std::f64::consts::TAU;
        let d = [a.cos(), a.sin()];
        let mut best: Option<(f64, usize)> = None;
        for (wi, (_, s)) in walls.iter().enumerate() {
            let n = s.len();
            for i in 0..n {
                let (u, v) = (s[i], s[(i + 1) % n]);
                let e = sub2(v, u);
                let den = cross2(d, e);
                if den.abs() < 1e-12 {
                    continue;
                }
                let t = cross2(sub2(u, p), e) / den;
                let w = cross2(sub2(u, p), d) / den;
                if t > 0.0 && (0.0..=1.0).contains(&w) && best.is_none_or(|b| t < b.0) {
                    best = Some((t, wi));
                }
            }
        }
        if let Some((t, wi)) = best.filter(|b| b.0 < 6000.0) {
            reach = reach.max(t);
            if !seen_walls.contains(&wi) {
                seen_walls.push(wi);
            }
        }
    }
    if seen_walls.is_empty() {
        return Err(NONE.into());
    }
    let mut half = (reach * 1.25 + 96.0).clamp(256.0, 6144.0);
    for attempt in 0..4 {
        let last = attempt == 3;
        if let Some(o) = trace(blocks, &walls, &seen_walls, p, z, half, last)? {
            return Ok(o);
        }
        half = (half * 2.0).min(8192.0);
    }
    Err(NONE.into())
}

/// One try in a window `half` round the point; none when the room runs out of it. `close` shuts an open
/// outline along the hull of the walls seen from the point.
fn trace(blocks: &[Block], walls: &[(usize, Vec<V2>)], seen: &[usize], p: V2, z: f64, half: f64, close: bool) -> Result<Option<Outline>, String> {
    let c = (2.0 * half / CELLS).max(2.0);
    let n = (2.0 * half / c).ceil() as usize;
    let g = Grid { x0: p[0] - half, y0: p[1] - half, c, nx: n, ny: n };
    let mut owner: Vec<i32> = vec![-1; n * n];
    for (wi, (_, s)) in walls.iter().enumerate() {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for q in s {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let i0 = (((lo[0] - g.x0) / c).floor() - 1.0).max(0.0) as usize;
        let j0 = (((lo[1] - g.y0) / c).floor() - 1.0).max(0.0) as usize;
        let i1 = (((hi[0] - g.x0) / c).ceil() + 1.0).min(n as f64) as usize;
        let j1 = (((hi[1] - g.y0) / c).ceil() + 1.0).min(n as f64) as usize;
        for j in j0..j1 {
            for i in i0..i1 {
                if owner[j * n + i] < 0 && in_convex(s, g.at(i, j), 0.5 * c) {
                    owner[j * n + i] = wi as i32;
                }
            }
        }
    }
    // outside the hull of the walls seen from the point counts as wall when an open outline is closed
    let fence: Option<Vec<V2>> = close.then(|| hull(&seen.iter().flat_map(|wi| walls[*wi].1.iter().copied()).collect::<Vec<_>>()));
    let blocked: Vec<bool> = (0..n * n).map(|k| owner[k] >= 0 || fence.as_ref().is_some_and(|f| !in_convex(f, g.at(k % n, k / n), 0.0))).collect();
    let dist = chamfer(&g, &blocked);
    let Some((si, sj)) = g.cell(p) else { return Ok(None) };
    let seed0 = sj * n + si;
    let mut chosen: Option<(f64, Vec<bool>, usize)> = None;
    for gap in GAPS {
        let gap = gap.max(1.5 * c);
        // a point close to a wall starts from the most open cell near it
        let mut seed = seed0;
        if dist[seed] as f64 <= gap {
            let r = ((gap + 2.0 * c) / c).ceil() as isize;
            let mut best = (dist[seed], seed);
            for dj in -r..=r {
                for di in -r..=r {
                    let (i, j) = (si as isize + di, sj as isize + dj);
                    if i < 0 || j < 0 || i >= n as isize || j >= n as isize {
                        continue;
                    }
                    let k = j as usize * n + i as usize;
                    if dist[k] > best.0 && !blocked[k] {
                        best = (dist[k], k);
                    }
                }
            }
            if best.0 as f64 <= gap {
                continue;
            }
            seed = best.1;
        }
        let (core, edge) = flood(&g, seed, &|k| dist[k] as f64 > gap);
        if !edge {
            chosen = Some((gap, core, seed));
            break;
        }
    }
    let Some((gap, core, seed)) = chosen else { return Ok(None) };
    // the core grown back to the walls: the room, but for a sliver into each doorway
    let back = chamfer(&g, &core);
    let room_ok = |k: usize| !blocked[k] && (back[k] as f64) <= gap + 1.5 * c;
    let (room, _) = flood(&g, seed, &room_ok);
    let Some(trace) = boundary(&g, &room) else { return Ok(None) };
    let tol = 1.6 * c + 0.5;
    let line = simplify_closed(&trace, tol);
    if line.len() < 3 {
        return Ok(None);
    }
    // each piece of the trace on the face of a wall it runs along
    let m = line.len();
    let mut runs: Vec<Run> = Vec::new();
    let mut gap_len = 0.0;
    let mut first_gap = 0.0;
    let mut doors = 0;
    for i in 0..m {
        let (a, b) = (line[i], line[(i + 1) % m]);
        let l = len2(sub2(b, a));
        if l < 1e-6 {
            continue;
        }
        let d = mul2(sub2(b, a), 1.0 / l);
        let into = left(d);
        let mid = mul2(add2(a, b), 0.5);
        let mut cands: Vec<(f64, usize, V2, V2, f64)> = Vec::new();
        for (wi, (_, s)) in walls.iter().enumerate() {
            let k = s.len();
            for e in 0..k {
                let (u, v) = (s[e], s[(e + 1) % k]);
                let le = len2(sub2(v, u));
                if le < 0.5 {
                    continue;
                }
                let ed = mul2(sub2(v, u), 1.0 / le);
                // the face's outward normal looks into the room
                let nrm = [ed[1], -ed[0]];
                if dot2(nrm, into) < (15.0f64).to_radians().cos() {
                    continue;
                }
                let off = dot2(sub2(mid, u), nrm).abs();
                if off > 2.0 * c + 3.0 {
                    continue;
                }
                // overlap along the face
                let fd = mul2(ed, -1.0);
                let (f0, f1) = (dot2(v, fd), dot2(u, fd));
                let (t0, t1) = (dot2(a, fd), dot2(b, fd));
                let ov = t1.min(f1 + 2.0 * c) - t0.max(f0 - 2.0 * c);
                if ov < (0.3 * l).min(4.0) {
                    continue;
                }
                cands.push((off, wi, v, fd, le));
            }
        }
        let best = cands.iter().min_by(|x, y| x.0.total_cmp(&y.0)).copied();
        match best {
            Some((_, wi, fa, fd, le)) => {
                // blocks of one wall line a little out of line from each other all stand along this piece
                let along: Vec<usize> = cands.iter().filter(|x| x.1 != wi && same_line(fa, fd, x.2, x.3)).map(|x| x.1).collect();
                let (s0, s1) = (dot2(sub2(a, fa), fd), dot2(sub2(b, fa), fd));
                let same = runs.last().is_some_and(|r: &Run| same_line(r.a, r.d, fa, fd));
                if same && gap_len < 2.0 * gap + 4.0 * c + 16.0 {
                    let r = runs.last_mut().unwrap_or_else(|| unreachable!());
                    r.s1 = dot2(sub2(b, r.a), r.d);
                    let fs = dot2(sub2(fa, r.a), r.d);
                    r.f0 = r.f0.min(fs);
                    r.f1 = r.f1.max(fs + le);
                    for w in std::iter::once(wi).chain(along) {
                        if !r.walls.contains(&w) {
                            r.walls.push(w);
                        }
                    }
                    // the trace left the wall line and came back to it: an opening in the wall
                    if gap_len > 16.0 {
                        doors += 1;
                    }
                } else {
                    if runs.is_empty() {
                        first_gap = gap_len;
                    }
                    let mut walls = vec![wi];
                    walls.extend(along.into_iter().filter(|w| *w != wi));
                    walls.dedup();
                    runs.push(Run { a: fa, d: fd, s0, s1, walls, gap_before: gap_len, f0: 0.0, f1: le });
                }
                gap_len = 0.0;
            }
            None => gap_len += l,
        }
    }
    if runs.is_empty() {
        return Ok(None);
    }
    // the trace's end wraps round to its start
    runs[0].gap_before = gap_len + if runs.len() > 1 { 0.0 } else { first_gap };
    if runs.len() > 1 {
        let (l0, last) = (runs[0].clone(), runs[runs.len() - 1].clone());
        if same_line(last.a, last.d, l0.a, l0.d) && runs[0].gap_before < 2.0 * gap + 4.0 * c + 16.0 {
            let mut r = last.clone();
            r.s1 = dot2(sub2(add2(l0.a, mul2(l0.d, l0.s1)), r.a), r.d);
            let fs = dot2(sub2(l0.a, r.a), r.d);
            r.f0 = r.f0.min(fs + l0.f0);
            r.f1 = r.f1.max(fs + l0.f1);
            if runs[0].gap_before > 16.0 {
                doors += 1;
            }
            for w in l0.walls {
                if !r.walls.contains(&w) {
                    r.walls.push(w);
                }
            }
            runs.pop();
            runs[0] = r;
        }
    }
    // a run shorter than a cell that turns back on itself is noise of the trace
    runs.retain(|r| r.s1 - r.s0 > 0.5 * c);
    // the end of a wall standing a little into the room at an inner corner (up to a 40-unit jog): its
    // neighbours meet over it
    loop {
        let k = runs.len();
        if k <= 3 {
            break;
        }
        // one short face, or the two end faces of a wall corner standing in
        let short = (1..=2usize).filter(|w| k >= 3 + w).find_map(|w| {
            (0..k).find(|&i| {
                let rs: Vec<&Run> = (0..w).map(|j| &runs[(i + j) % k]).collect();
                let (p, q) = (&runs[(i + k - 1) % k], &runs[(i + w) % k]);
                rs.iter().map(|r| r.s1 - r.s0).sum::<f64>() < 40.0
                    && meet(p.a, p.d, q.a, q.d).is_some_and(|x| rs.iter().all(|r| {
                        let (a, b) = r.ends(c);
                        len2(sub2(x, a)) < 32.0 && len2(sub2(x, b)) < 32.0
                    }))
            })
            .map(|i| (i, w))
        });
        match short {
            Some((i, w)) => {
                for _ in 0..w {
                    let k = runs.len();
                    let at = i % k;
                    let g = runs[at].gap_before;
                    runs.remove(at);
                    let k = runs.len();
                    runs[at % k].gap_before += g;
                }
            }
            None => break,
        }
    }
    let k = runs.len();
    if k < 3 {
        return Ok(None);
    }
    // corners: where neighbouring faces' lines cross, or both ends joined straight
    let mut pts: Vec<V2> = Vec::new();
    let mut side_of: Vec<Option<usize>> = Vec::new();
    for i in 0..k {
        let (r, q) = (&runs[i], &runs[(i + 1) % k]);
        let end = r.ends(c).1;
        let start = q.ends(c).0;
        let far = (4.0 * gap).max(64.0) + 2.0 * c;
        match meet(r.a, r.d, q.a, q.d).filter(|x| len2(sub2(*x, end)) < far + q.gap_before && len2(sub2(*x, start)) < far + q.gap_before) {
            Some(x) => {
                pts.push(x);
                side_of.push(Some((i + 1) % k));
            }
            None => {
                pts.push(end);
                side_of.push(None);
                pts.push(start);
                side_of.push(Some((i + 1) % k));
            }
        }
    }
    // rotate so side i runs from pts[i]: the side after a corner is the face named there
    let mut inner: Vec<V2> = Vec::new();
    let mut from: Vec<Option<usize>> = Vec::new();
    for (q, s) in pts.iter().zip(&side_of) {
        if inner.last().is_some_and(|l| len2(sub2(*l, *q)) < 0.25) {
            *from.last_mut().unwrap_or_else(|| unreachable!()) = *s;
            continue;
        }
        inner.push(*q);
        from.push(*s);
    }
    while inner.len() > 3 && len2(sub2(inner[0], inner[inner.len() - 1])) < 0.25 {
        inner.pop();
        from.pop();
    }
    let n_in = inner.len();
    if n_in < 3 || area(&inner) < 256.0 || !is_simple(&inner) {
        return Err("не вышло обвести стены: выделите блоки стен и наведите ещё раз".into());
    }
    let mut sides: Vec<Side> = Vec::with_capacity(n_in);
    for i in 0..n_in {
        let (a, b) = (inner[i], inner[(i + 1) % n_in]);
        let l = len2(sub2(b, a));
        let side = match from[i] {
            Some(ri) => {
                let r = &runs[ri];
                let out = mul2(left(r.d), -1.0);
                let mut thick: f64 = 0.0;
                let mut top = f64::MIN;
                let mut ids = Vec::new();
                for wi in &r.walls {
                    let (bi, s) = &walls[*wi];
                    let ext = s.iter().map(|v| dot2(sub2(*v, a), out)).fold(0.0, f64::max);
                    thick = thick.max(ext.min(128.0));
                    top = top.max(blocks[*bi].hi[2]);
                    ids.push(blocks[*bi].id);
                }
                Side { ids, thick: thick.max(1.0), top, guessed: false }
            }
            None => Side { ids: Vec::new(), thick: 0.0, top: f64::MIN, guessed: l > 16.0 },
        };
        sides.push(side);
    }
    // a side with no wall takes its neighbours' thickness and height, so the outer outline stays whole
    for i in 0..n_in {
        if sides[i].ids.is_empty() {
            let (pv, nx) = (&sides[(i + n_in - 1) % n_in], &sides[(i + 1) % n_in]);
            let t = pv.thick.min(nx.thick).max(1.0);
            let top = pv.top.max(nx.top);
            sides[i].thick = t;
            sides[i].top = top;
        }
    }
    let by: Vec<f64> = sides.iter().map(|s| s.thick).collect();
    let mut outer = grow(&inner, &by);
    if !is_simple(&outer) || area(&outer) <= area(&inner) {
        let t = by.iter().copied().fold(f64::MAX, f64::min).max(1.0);
        outer = grow(&inner, &vec![t; n_in]);
        for s in &mut sides {
            s.thick = t;
        }
    }
    let mut taken: Vec<u64> = sides.iter().flat_map(|s| s.ids.iter().copied()).collect();
    taken.sort();
    taken.dedup();
    let of = |id: &u64| blocks.iter().find(|b| b.id == *id);
    let foot = taken.iter().filter_map(of).map(|b| b.lo[2]).fold(f64::MAX, f64::min);
    let top = taken.iter().filter_map(of).map(|b| b.hi[2]).fold(f64::MIN, f64::max);
    let low = taken.iter().filter_map(of).map(|b| b.hi[2]).fold(f64::MAX, f64::min);
    let open = sides.iter().any(|s| s.guessed) || close;
    Ok(Some(Outline { inner, outer, sides, taken, foot, top, low, doors, open, level: z }))
}

/// Sides within this of the building's own square directions are set exactly square.
const SNAP_DEG: f64 = 5.0;
/// Neighbouring sides closer than this to one line are one side.
const MERGE_DEG: f64 = 3.0;

/// A side as a line: a point on it, its direction, its length, and the sides of the traced outline it stands for.
#[derive(Clone, Debug)]
struct Line {
    a: V2,
    d: V2,
    len: f64,
    src: Vec<usize>,
}

/// Corners where neighbouring lines cross; two lines running the same way are joined by a step through the
/// point `at` they last met at.
fn corners(ls: &[Line], at: &[V2]) -> Option<(Vec<V2>, Vec<Option<usize>>)> {
    let n = ls.len();
    let mut pts = Vec::with_capacity(n);
    let mut of = Vec::with_capacity(n);
    for i in 0..n {
        let (p, q) = (&ls[(i + n - 1) % n], &ls[i]);
        match meet(p.a, p.d, q.a, q.d) {
            Some(x) => {
                pts.push(x);
                of.push(Some(i));
            }
            None => {
                let x = at[i];
                let on = |l: &Line| add2(l.a, mul2(l.d, dot2(sub2(x, l.a), l.d)));
                pts.push(on(p));
                of.push(None);
                pts.push(on(q));
                of.push(Some(i));
            }
        }
    }
    (pts.len() >= 3).then_some((pts, of))
}

/// The walls' centre line of a house put up by hand, tidied for a roof: steps shorter than `jog` (walls of
/// unequal thickness in one row, blocks overlapping at a corner) taken out along the longer wall's line,
/// neighbouring sides within a few degrees of one line made one, and sides within a few degrees of the
/// building's own square directions (those of its longest wall) set exactly square to them, so a house a
/// little out of true takes the gable of a rectangle, an L or a T at whatever angle it stands. Really slanted
/// sides keep their line. Also returns, per side, the sides of `p` it stands for (none for a step put in
/// between two parallel walls). `p` comes back unchanged when the tidied outline would not be simple or would
/// move a corner further than `jog` and a little more.
pub fn square_up(p: &[V2], jog: f64) -> (Vec<V2>, Vec<Vec<usize>>) {
    let n = p.len();
    let same = (p.to_vec(), (0..n).map(|i| vec![i]).collect::<Vec<_>>());
    if n < 3 || area(p) <= 0.0 {
        return same;
    }
    let mut ls: Vec<Line> = (0..n)
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % n]);
            Line { a: mul2(add2(a, b), 0.5), d: unit2(sub2(b, a)), len: len2(sub2(b, a)), src: vec![i] }
        })
        .collect();
    // the building's square directions: its longest side's, averaged over the sides near them
    let quarter = |d: V2| {
        let a = d[1].atan2(d[0]) * 4.0;
        [a.cos(), a.sin()]
    };
    let Some(long) = ls.iter().max_by(|x, y| x.len.total_cmp(&y.len)).map(|l| quarter(l.d)) else { return same };
    let near = (4.0 * SNAP_DEG).to_radians().cos();
    let sum = ls.iter().filter(|l| dot2(quarter(l.d), long) > near).fold([0.0, 0.0], |s, l| add2(s, mul2(quarter(l.d), l.len)));
    let base = sum[1].atan2(sum[0]) / 4.0;
    for l in &mut ls {
        let a = l.d[1].atan2(l.d[0]);
        let k = ((a - base) / std::f64::consts::FRAC_PI_2).round();
        let sq = base + k * std::f64::consts::FRAC_PI_2;
        if (a - sq).abs() <= SNAP_DEG.to_radians() {
            l.d = [sq.cos(), sq.sin()];
        }
    }
    // walls facing one way a step out of one line (the two shoulders of a T) go onto the longer one's line
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&x, &y| ls[y].len.total_cmp(&ls[x].len));
    for (k, &j) in order.iter().enumerate() {
        let (aj, dj) = (ls[j].a, ls[j].d);
        let line = order[..k].iter().map(|&i| (ls[i].a, ls[i].d)).find(|(a, d)| dot2(*d, dj) > 1.0 - 1e-12 && cross2(*d, sub2(aj, *a)).abs() <= jog);
        if let Some((a, d)) = line {
            ls[j].a = add2(a, mul2(d, dot2(sub2(aj, a), d)));
        }
    }
    // the last place each pair of neighbours met
    let mut at: Vec<V2> = p.to_vec();
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 4 * n + 8 || ls.len() < 3 {
            return same;
        }
        let k = ls.len();
        // two neighbours on about one line: the longer one's
        let merge = (0..k).find(|&i| {
            let (a, b) = (&ls[i], &ls[(i + 1) % k]);
            dot2(a.d, b.d) > MERGE_DEG.to_radians().cos() && {
                let (l, s) = if a.len >= b.len { (a, b) } else { (b, a) };
                cross2(l.d, sub2(s.a, l.a)).abs() <= jog + s.len / 2.0 * MERGE_DEG.to_radians().sin()
            }
        });
        if let Some(i) = merge {
            let j = (i + 1) % k;
            let (a, b) = (ls[i].clone(), ls[j].clone());
            let mut m = if a.len >= b.len { a.clone() } else { b.clone() };
            m.len = a.len + b.len;
            m.src = a.src.iter().chain(&b.src).copied().collect();
            ls[i] = m;
            ls.remove(j);
            at.remove(j);
            continue;
        }
        let Some((pts, of)) = corners(&ls, &at) else { return same };
        // a side shorter than a step: its neighbours meet, or run on as one line, over it
        let m = pts.len();
        let seg = |i: usize| {
            let s = of.iter().position(|x| *x == Some(i)).unwrap_or(0);
            (pts[s], pts[(s + 1) % m])
        };
        for (i, l) in ls.iter_mut().enumerate() {
            let (a, b) = seg(i);
            l.len = len2(sub2(b, a));
        }
        let short = (0..k).filter(|&i| ls[i].len < jog).min_by(|&x, &y| ls[x].len.total_cmp(&ls[y].len)).filter(|&i| {
            let (pv, nx) = (&ls[(i + k - 1) % k], &ls[(i + 1) % k]);
            let (a, b) = seg(i);
            let mid = mul2(add2(a, b), 0.5);
            match meet(pv.a, pv.d, nx.a, nx.d) {
                Some(x) => len2(sub2(x, mid)) <= 2.0 * jog,
                None => dot2(pv.d, nx.d) > 0.0 && cross2(pv.d, sub2(nx.a, pv.a)).abs() <= jog,
            }
        });
        if let Some(i) = short {
            let src = ls[i].src.clone();
            let h = (i + k - 1) % k;
            ls[h].src.extend(src);
            ls.remove(i);
            at.remove(i);
            continue;
        }
        let q = pts;
        if q.len() < 3 || area(&q) <= 0.0 || !is_simple(&q) {
            return same;
        }
        let reach = jog * 1.5 + 4.0;
        let far = q.iter().any(|v| (0..n).map(|i| super::geom::seg_dist(*v, p[i], p[(i + 1) % n]).0).fold(f64::MAX, f64::min) > reach);
        if far {
            return same;
        }
        // the side leaving corner `s` is the line `of[s]` names; a step put in stands for no side of `p`
        let src = of.iter().map(|x| x.map(|i| ls[i].src.clone()).unwrap_or_default()).collect();
        return (q, src);
    }
}

/// The line a roof stands on over a house put up by hand: the walls' centre line at the thickest wall's
/// thickness, tidied by [`square_up`]; the top of the walls under each of its sides; that thickness.
pub fn roof_outline(o: &Outline) -> (Vec<V2>, Vec<f64>, f64) {
    let wt = o.sides.iter().filter(|s| !s.guessed).map(|s| s.thick).fold(0.0, f64::max).clamp(4.0, 48.0);
    let (rect, src) = square_up(&grow(&o.inner, &vec![wt / 2.0; o.inner.len()]), (wt * 1.25).clamp(8.0, 48.0));
    let n = rect.len();
    // a side standing for several walls is carried up to the highest of them, so no band goes into a wall
    let mut tops: Vec<f64> = src.iter().map(|s| s.iter().map(|&i| o.sides[i].top).fold(f64::MIN, f64::max)).collect();
    let high = tops.iter().copied().fold(f64::MIN, f64::max);
    for i in 0..n {
        if src[i].is_empty() {
            tops[i] = tops[(i + n - 1) % n].max(tops[(i + 1) % n]);
            if tops[i] == f64::MIN {
                tops[i] = high;
            }
        }
    }
    (rect, tops, wt)
}

/// Two runs on one line: nearly the same way and a few units apart at most (blocks set a little out of line).
fn same_line(a: V2, d: V2, b: V2, e: V2) -> bool {
    dot2(d, e) > (2.5f64).to_radians().cos() && cross2(d, sub2(b, a)).abs() <= 4.0
}

// ------------------------------------------------------------------------------------------ convex pieces

/// About the width of a thin piece: area over half the perimeter.
pub fn width(p: &[V2]) -> f64 {
    let n = p.len();
    let per: f64 = (0..n).map(|i| len2(sub2(p[(i + 1) % n], p[i]))).sum();
    area(p) / (per / 2.0).max(1e-9)
}

/// A simple counter-clockwise polygon cut into convex ones without slivers: at each notch the cut runs on
/// along one of its two sides until it meets the outline, whichever leaves the wider pieces.
pub fn convex_cover(poly: &[V2]) -> Vec<Vec<V2>> {
    let mut out = Vec::new();
    let mut todo = vec![drop_straight(poly, 1e-6)];
    let mut guard = 0;
    while let Some(p) = todo.pop() {
        guard += 1;
        let n = p.len();
        let notch = |i: usize| cross2(sub2(p[i], p[(i + n - 1) % n]), sub2(p[(i + 1) % n], p[i])) < -1e-9;
        let Some(i) = (0..n).find(|&i| notch(i)).filter(|_| guard < 512) else {
            out.push(p);
            continue;
        };
        let mut best: Option<(f64, Vec<V2>, Vec<V2>)> = None;
        for back in [false, true] {
            if let Some((x, y)) = cut_at(&p, i, back) {
                let w = width(&x).min(width(&y));
                if best.as_ref().is_none_or(|b| w > b.0) {
                    best = Some((w, x, y));
                }
            }
        }
        match best {
            Some((_, x, y)) => {
                todo.push(x);
                todo.push(y);
            }
            None => out.push(p),
        }
    }
    out
}

/// The polygon split at notch `i` along its incoming side carried on (or the outgoing one carried back).
fn cut_at(p: &[V2], i: usize, back: bool) -> Option<(Vec<V2>, Vec<V2>)> {
    let n = p.len();
    let o = p[i];
    let d = if back { unit2(sub2(o, p[(i + 1) % n])) } else { unit2(sub2(o, p[(i + n - 1) % n])) };
    let mut best: Option<(f64, usize, V2)> = None;
    for j in 0..n {
        if j == i || (j + 1) % n == i {
            continue;
        }
        let (a, b) = (p[j], p[(j + 1) % n]);
        let e = sub2(b, a);
        let den = cross2(d, e);
        if den.abs() < 1e-12 {
            continue;
        }
        let t = cross2(sub2(a, o), e) / den;
        let u = cross2(sub2(a, o), d) / den;
        if t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u) && best.is_none_or(|x| t < x.0) {
            best = Some((t, j, add2(o, mul2(d, t))));
        }
    }
    let (_, j, q) = best?;
    let mut a = Vec::new();
    let mut k = i;
    loop {
        a.push(p[k]);
        if k == j {
            break;
        }
        k = (k + 1) % n;
    }
    a.push(q);
    let mut b = vec![q];
    let mut k = (j + 1) % n;
    loop {
        b.push(p[k]);
        if k == i {
            break;
        }
        k = (k + 1) % n;
    }
    let tidy = |x: Vec<V2>| {
        let x = drop_straight(&x, 1e-6);
        (x.len() >= 3 && area(&x) > 1e-6).then_some(x)
    };
    Some((tidy(a)?, tidy(b)?))
}

// ------------------------------------------------------------------------------------------ in the editor

/// A block read for the search, kept while its text stays the same: a hand-built house is looked for every
/// time the pointer goes into another room.
fn cached(id: u64, text: &str) -> Option<Block> {
    use std::hash::{Hash, Hasher};
    static SEEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u64, (u64, Option<Block>)>>> = std::sync::OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    let key = h.finish();
    let mut m = SEEN.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((k, b)) = m.get(&id) {
        if *k == key {
            return b.clone();
        }
    }
    let b = crate::brushedit::parse(text).and_then(|s| Block::new(id, crate::brush::solid_faces(&s).0.into_iter().map(|f| f.verts).collect()));
    m.insert(id, (key, b.clone()));
    b
}

/// Blocks within `r` of `p` the search may lean on: any block of the map, plain or built, but for tool
/// brushes (clips, triggers, sky, nodraw hulls), water, terrain, and roofs already built.
pub fn blocks_near(world: &bevy::prelude::World, p: V2, r: f64) -> Vec<Block> {
    let Some(bs) = world.get_resource::<crate::brushes::Brushes>() else { return Vec::new() };
    let roofs: std::collections::HashSet<u64> = world
        .resource::<super::BuiltCache>()
        .parts
        .iter()
        .filter(|f| matches!(f.built.part, super::parts::Part::Roof(_)))
        .flat_map(|f| f.solids.iter().copied())
        .collect();
    let doc = &world.resource::<crate::editor::Editor>().doc;
    let mut out = Vec::new();
    for (id, i) in &bs.info {
        let g = &i.geo;
        if g.tools || g.trigger || g.clip || g.water || g.disp || roofs.contains(id) || bs.hidden.contains(id) {
            continue;
        }
        if g.lo[0] > p[0] + r || g.hi[0] < p[0] - r || g.lo[1] > p[1] + r || g.hi[1] < p[1] - r {
            continue;
        }
        if let Some(b) = doc.solid(*id).and_then(|t| cached(*id, t)) {
            out.push(b);
        }
    }
    out.sort_by_key(|b| b.id);
    out
}

/// The outline round a point, looked for a little above the height it points at, then under it (it points
/// at a top laid over the walls), and past it along `toward` (it points at a wall). A closed outline from
/// any of them wins over an open one.
pub fn around(blocks: &[Block], at: V2, z: f64, toward: Option<V2>, want: &Want) -> Result<(Outline, V2), String> {
    let mut pts = vec![at];
    if let Some(d) = toward.filter(|d| len2(*d) > 0.5) {
        let d = unit2(d);
        pts.extend([32.0, 64.0, 128.0].map(|k| add2(at, mul2(d, k))));
    }
    let mut open: Option<(Outline, V2)> = None;
    let mut err = NONE.to_string();
    for p in pts {
        for probe in [z + 24.0, z - 24.0, z - 64.0] {
            match find(blocks, p, probe, want) {
                Ok(o) if !o.open => return Ok((o, p)),
                Ok(o) => {
                    if open.is_none() {
                        open = Some((o, p));
                    }
                }
                Err(e) => {
                    if e != NONE {
                        err = e;
                    }
                }
            }
        }
    }
    open.ok_or(err)
}

/// The outline the request names: traced at its height `z` when the tool found one, else looked for.
pub fn of_request(world: &bevy::prelude::World, r: &super::HouseReq) -> Result<(Vec<Block>, Outline), String> {
    let at = r.at.ok_or("at")?;
    let blocks = blocks_near(world, at, 3200.0);
    let want = want_of(r);
    let o = match r.z {
        Some(z) => find(&blocks, at, z, &want)?,
        None => {
            let z = super::ground(world, at, 1e5).unwrap_or(0.0);
            around(&blocks, at, z, None, &want)?.0
        }
    };
    Ok((blocks, o))
}

pub fn want_of(r: &super::HouseReq) -> Want {
    Want { only: r.blocks.clone().unwrap_or_default(), add: r.add.clone().unwrap_or_default(), skip: r.skip.clone().unwrap_or_default() }
}

/// Floor or ceiling pieces inside an outline, their corners off the walls' corners (see `geom::RECESS`).
pub fn slab_pieces(o: &Outline) -> Result<Vec<Vec<V2>>, String> {
    let inner = super::geom::clear_corners(&o.inner);
    let parts = convex_cover(&inner);
    let sum: f64 = parts.iter().map(|p| area(p)).sum();
    if (sum - area(&inner)).abs() > 1.0 || parts.iter().any(|p| !super::geom::is_convex_ccw(p)) {
        return Err("не вышло разрезать пол на выпуклые части".into());
    }
    Ok(parts)
}

/// Where the floor of the room stands: what is under the point below the walls' feet, when it is near them;
/// else on the walls' feet, as a board.
pub fn floor_level(world: &bevy::prelude::World, o: &Outline, at: V2) -> (f64, bool) {
    let Some(bs) = world.get_resource::<crate::brushes::Brushes>() else { return (o.foot, true) };
    let skip: std::collections::HashSet<u64> = o.taken.iter().copied().collect();
    match bs.ground_z(at[0], at[1], o.foot + 8.0, 0.0, &skip) {
        Some(g) if (g - o.foot).abs() <= 48.0 => (g.round(), false),
        _ => (o.foot, true),
    }
}

/// The material most of the blocks' faces have, tool textures left out.
pub fn wall_material(world: &bevy::prelude::World, ids: &[u64]) -> Option<String> {
    let doc = &world.resource::<crate::editor::Editor>().doc;
    let mut count: Vec<(String, usize)> = Vec::new();
    for id in ids {
        let Some(s) = doc.solid(*id).and_then(crate::brushedit::parse) else { continue };
        for side in &s.sides {
            let m = side.material.to_string();
            if m.to_ascii_uppercase().starts_with("TOOLS/") {
                continue;
            }
            match count.iter_mut().find(|c| c.0.eq_ignore_ascii_case(&m)) {
                Some(c) => c.1 += 1,
                None => count.push((m, 1)),
            }
        }
    }
    count.into_iter().max_by_key(|c| c.1).map(|c| c.0)
}

/// A block lying over the room just under `z` (a ceiling of planks put in by hand): no ceiling is laid then.
pub fn covered(blocks: &[Block], o: &Outline, z: f64) -> bool {
    let c = super::room::inner_point(&o.inner);
    blocks.iter().any(|b| !o.taken.contains(&b.id) && b.hi[2] <= z + 1.0 && b.hi[2] >= z - 16.0 && in_convex(&b.plan(), c, 0.0))
}

/// What the outline means for the person, in a sentence; none when it is what one would expect.
pub fn words(o: &Outline) -> Option<String> {
    let guessed = o.sides.iter().filter(|s| s.guessed).count();
    match guessed {
        0 if o.open => Some("Стены не сходятся — контур замкнут по их краям".into()),
        0 => None,
        1 => Some("Одной стены нет — там контур замкнут по прямой".into()),
        n => Some(format!("Стен нет на {n} сторонах — там контур замкнут по прямой")),
    }
}

/// Lines for the window: the outline on the floor and on the wall tops, and the top of every block taken.
pub fn lines(blocks: &[Block], o: &Outline, floor: f64, top: f64) -> Vec<([f64; 3], [f64; 3])> {
    let mut out = Vec::new();
    let ring = |p: &[V2], z: f64, out: &mut Vec<([f64; 3], [f64; 3])>| {
        let n = p.len();
        for i in 0..n {
            let (a, b) = (p[i], p[(i + 1) % n]);
            out.push(([a[0], a[1], z], [b[0], b[1], z]));
        }
    };
    ring(&o.inner, floor + 1.0, &mut out);
    ring(&o.outer, top + 1.0, &mut out);
    for b in blocks.iter().filter(|b| o.taken.contains(&b.id)) {
        ring(&b.plan(), b.hi[2] + 1.0, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(id: u64, x0: f64, y0: f64, x1: f64, y1: f64, z1: f64) -> Block {
        Block::prism(id, &[[x0, y0], [x1, y0], [x1, y1], [x0, y1]], 0.0, z1)
    }

    /// A wall block along a–b, `t` thick, centred on the line.
    fn wall(id: u64, a: V2, b: V2, t: f64, z1: f64) -> Block {
        let d = unit2(sub2(b, a));
        let n = mul2(left(d), t / 2.0);
        Block::prism(id, &[sub2(a, n), sub2(b, n), add2(b, n), add2(a, n)], 0.0, z1)
    }

    fn rot(p: V2, deg: f64) -> V2 {
        let (s, c) = deg.to_radians().sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
    }

    fn near_poly(got: &[V2], want: &[V2], tol: f64) -> bool {
        got.len() == want.len() && want.iter().all(|w| got.iter().any(|g| len2(sub2(*g, *w)) <= tol))
    }

    fn no_want() -> Want {
        Want::default()
    }

    /// Pieces convex, inside the polygon, together exactly its area, none overlapping another.
    pub fn assert_cover(poly: &[V2], parts: &[Vec<V2>]) {
        for p in parts {
            assert!(super::super::geom::is_convex_ccw(p), "not convex: {p:?}");
            assert!(width(p) >= 1.0, "a sliver: {p:?}");
        }
        let sum: f64 = parts.iter().map(|p| area(p)).sum();
        assert!((sum - area(poly)).abs() < 1e-3 * area(poly).max(1.0), "area {sum} vs {}", area(poly));
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let o = super::super::geom::overlap_area(&parts[i], &parts[j]);
                assert!(o < 1e-3, "pieces {i} and {j} overlap by {o}");
            }
        }
    }

    #[test]
    fn four_separate_blocks_make_a_rectangle() {
        // overlapping at the corners, 16 thick
        let bs = vec![bx(1, -256.0, -200.0, 256.0, -184.0, 128.0), bx(2, -256.0, 184.0, 256.0, 200.0, 128.0), bx(3, -256.0, -200.0, -240.0, 200.0, 128.0), bx(4, 240.0, -200.0, 256.0, 200.0, 128.0)];
        let o = find(&bs, [10.0, 20.0], 24.0, &no_want()).unwrap();
        assert!(near_poly(&o.inner, &[[-240.0, -184.0], [240.0, -184.0], [240.0, 184.0], [-240.0, 184.0]], 0.01), "{:?}", o.inner);
        assert!(near_poly(&o.outer, &[[-256.0, -200.0], [256.0, -200.0], [256.0, 200.0], [-256.0, 200.0]], 0.01), "{:?}", o.outer);
        assert_eq!(o.taken, vec![1, 2, 3, 4]);
        assert!(!o.open && o.sides.iter().all(|s| (s.thick - 16.0).abs() < 0.01 && s.top == 128.0));
        assert!(area(&o.inner) > 0.0 && area(&o.outer) > 0.0, "counter-clockwise");
    }

    #[test]
    fn butt_joints_and_a_corner_gap_of_a_few_units() {
        // walls butting into each other, one wall 3 units short of its corner and another set 2 out of line
        let bs = vec![
            bx(1, 0.0, 0.0, 400.0, 12.0, 144.0),
            bx(2, 388.0, 12.0, 400.0, 300.0, 144.0),
            bx(3, 0.0, 300.0, 397.0, 312.0, 144.0),
            bx(4, 2.0, 12.0, 14.0, 150.0, 144.0),
            bx(5, 0.0, 150.0, 12.0, 300.0, 144.0),
        ];
        let o = find(&bs, [200.0, 150.0], 30.0, &no_want()).unwrap();
        assert_eq!(o.inner.len(), 4, "{:?}", o.inner);
        assert!(o.inner.iter().all(|q| q[0] >= 11.9 && q[0] <= 388.1 && q[1] >= 11.9 && q[1] <= 300.1), "{:?}", o.inner);
        assert!(!o.open, "a gap of a few units is no missing wall");
        assert_eq!(o.taken.len(), 5);
    }

    #[test]
    fn l_shape_of_separate_walls() {
        let pts = [[0.0, 0.0], [600.0, 0.0], [600.0, 250.0], [250.0, 250.0], [250.0, 500.0], [0.0, 500.0]];
        let bs: Vec<Block> = (0..6).map(|i| wall(i as u64 + 1, pts[i], pts[(i + 1) % 6], 12.0, 160.0)).collect();
        // corners of the centreline walls overlap by half the thickness; the inner face is 6 in
        let o = find(&bs, [100.0, 100.0], 40.0, &no_want()).unwrap();
        let want = super::super::geom::inset(&pts, 6.0).unwrap();
        assert!(near_poly(&o.inner, &want, 0.01), "{:?}", o.inner);
        let out = super::super::geom::inset(&pts, -6.0).unwrap();
        assert!(near_poly(&o.outer, &out, 0.01), "{:?}", o.outer);
        // from the other wing the same outline
        let o2 = find(&bs, [120.0, 420.0], 40.0, &no_want()).unwrap();
        assert!(near_poly(&o2.inner, &want, 0.01));
    }

    #[test]
    fn t_shape_and_rotated_building() {
        let t = [[0.0, 0.0], [700.0, 0.0], [700.0, 220.0], [470.0, 220.0], [470.0, 560.0], [230.0, 560.0], [230.0, 220.0], [0.0, 220.0]];
        for deg in [0.0, 17.0, 45.0, 73.5] {
            let pts: Vec<V2> = t.iter().map(|p| rot(*p, deg)).collect();
            let bs: Vec<Block> = (0..8).map(|i| wall(i as u64 + 1, pts[i], pts[(i + 1) % 8], 16.0, 150.0)).collect();
            let o = find(&bs, rot([350.0, 300.0], deg), 20.0, &no_want()).unwrap();
            let want = super::super::geom::inset(&pts, 8.0).unwrap();
            assert!(near_poly(&o.inner, &want, 0.05), "{deg}°: {:?}", o.inner);
            assert!(!o.open);
        }
    }

    #[test]
    fn angled_wing_like_the_pier_house() {
        // the long box with one end cut off by three slanted walls, the middle one standing out past the box
        let pts = [[-2433.0, -532.0], [-2433.0, -1354.0], [-2538.0, -1459.0], [-2318.0, -1680.0], [-2188.0, -1549.0], [-1921.0, -1549.0], [-1921.0, -532.0]];
        let p: Vec<V2> = pts.to_vec();
        let bs: Vec<Block> = (0..7).map(|i| wall(i as u64 + 10, p[i], p[(i + 1) % 7], 12.0, 146.0)).collect();
        let o = find(&bs, [-2150.0, -1000.0], 42.0, &no_want()).unwrap();
        let want = super::super::geom::inset(&p, 6.0).unwrap();
        assert!(near_poly(&o.inner, &want, 0.05), "{:?}", o.inner);
        let o2 = find(&bs, [-2350.0, -1500.0], 42.0, &no_want()).unwrap();
        assert!(near_poly(&o2.inner, &want, 0.05), "from the wing: {:?}", o2.inner);
    }

    #[test]
    fn a_door_gap_is_closed_along_its_wall() {
        // the west wall in two pieces with a 64-wide door between them
        let bs = vec![
            bx(1, 0.0, 0.0, 400.0, 12.0, 144.0),
            bx(2, 388.0, 0.0, 400.0, 300.0, 144.0),
            bx(3, 0.0, 288.0, 400.0, 300.0, 144.0),
            bx(4, 0.0, 0.0, 12.0, 100.0, 144.0),
            bx(5, 0.0, 164.0, 12.0, 300.0, 144.0),
        ];
        let o = find(&bs, [200.0, 150.0], 30.0, &no_want()).unwrap();
        assert!(near_poly(&o.inner, &[[12.0, 12.0], [388.0, 12.0], [388.0, 288.0], [12.0, 288.0]], 0.01), "{:?}", o.inner);
        assert!(!o.open);
        assert_eq!(o.doors, 1);
        assert!(near_poly(&o.outer, &[[0.0, 0.0], [400.0, 0.0], [400.0, 300.0], [0.0, 300.0]], 0.01), "{:?}", o.outer);
    }

    #[test]
    fn an_open_outline_is_closed_and_said() {
        // three walls of a room, the east one missing
        let bs = vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 0.0, 288.0, 400.0, 300.0, 144.0), bx(3, 0.0, 0.0, 12.0, 300.0, 144.0)];
        let o = find(&bs, [200.0, 150.0], 30.0, &no_want()).unwrap();
        assert!(o.open);
        assert!(near_poly(&o.inner, &[[12.0, 12.0], [400.0, 12.0], [400.0, 288.0], [12.0, 288.0]], 0.01), "{:?}", o.inner);
        assert!(o.sides.iter().filter(|s| s.guessed).count() == 1);
    }

    #[test]
    fn unequal_heights_are_kept_per_side() {
        let bs = vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 388.0, 0.0, 400.0, 300.0, 200.0), bx(3, 0.0, 288.0, 400.0, 300.0, 144.0), bx(4, 0.0, 0.0, 12.0, 300.0, 120.0)];
        let o = find(&bs, [200.0, 150.0], 30.0, &no_want()).unwrap();
        assert_eq!((o.top, o.low), (200.0, 120.0));
        let mut tops: Vec<f64> = o.sides.iter().map(|s| s.top).collect();
        tops.sort_by(f64::total_cmp);
        assert_eq!(tops, vec![120.0, 144.0, 144.0, 200.0]);
        // traced above the lowest wall, that wall is gone and the outline is open there
        let o2 = find(&bs, [200.0, 150.0], 130.0, &no_want()).unwrap();
        assert!(o2.open);
    }

    #[test]
    fn a_skipped_block_and_a_selection() {
        let mut bs = vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 388.0, 0.0, 400.0, 300.0, 144.0), bx(3, 0.0, 288.0, 400.0, 300.0, 144.0), bx(4, 0.0, 0.0, 12.0, 300.0, 144.0)];
        // a crate in the room and a fence leaning on the east wall from outside
        bs.push(bx(5, 150.0, 100.0, 190.0, 140.0, 40.0));
        bs.push(bx(6, 400.0, 140.0, 700.0, 146.0, 60.0));
        let o = find(&bs, [100.0, 200.0], 30.0, &no_want()).unwrap();
        assert_eq!(o.taken, vec![1, 2, 3, 4], "the crate and the fence are not walls");
        let w = Want { skip: vec![2], ..Default::default() };
        assert!(find(&bs, [100.0, 200.0], 30.0, &w).unwrap().open);
        let w = Want { only: vec![1, 2, 3, 4], ..Default::default() };
        assert_eq!(find(&bs, [100.0, 200.0], 30.0, &w).unwrap().taken, vec![1, 2, 3, 4]);
    }

    #[test]
    fn pointing_at_a_wall_from_outside_finds_the_room_behind_it() {
        let bs = vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 388.0, 0.0, 400.0, 300.0, 144.0), bx(3, 0.0, 288.0, 400.0, 300.0, 144.0), bx(4, 0.0, 0.0, 12.0, 300.0, 144.0)];
        // the ray meets the outer face of the south wall, looking north
        let (o, _) = around(&bs, [200.0, 0.0], 90.0, Some([0.0, 1.0]), &no_want()).unwrap();
        assert!(!o.open && o.taken == vec![1, 2, 3, 4], "{:?} {:?}", o.inner, o.taken);
    }

    #[test]
    fn no_walls_no_outline() {
        let bs = vec![bx(1, -1000.0, -1000.0, 1000.0, 1000.0, 0.5)];
        assert!(find(&bs, [0.0, 0.0], 24.0, &no_want()).is_err());
    }

    /// Each case's floor in convex pieces making up the whole room, and its roof's brushes valid with the
    /// slopes making up the whole outline under the eaves.
    #[test]
    fn floors_and_roofs_of_every_case() {
        let l = [[0.0, 0.0], [600.0, 0.0], [600.0, 250.0], [250.0, 250.0], [250.0, 500.0], [0.0, 500.0]];
        let pier = [[-2433.0, -532.0], [-2433.0, -1354.0], [-2538.0, -1459.0], [-2318.0, -1680.0], [-2188.0, -1549.0], [-1921.0, -1549.0], [-1921.0, -532.0]];
        let rot_t: Vec<V2> = [[0.0, 0.0], [700.0, 0.0], [700.0, 220.0], [470.0, 220.0], [470.0, 560.0], [230.0, 560.0], [230.0, 220.0], [0.0, 220.0]].iter().map(|p| rot(*p, 17.0)).collect();
        let cases: Vec<(&str, Vec<Block>, V2)> = vec![
            ("rect", vec![bx(1, -256.0, -200.0, 256.0, -184.0, 128.0), bx(2, -256.0, 184.0, 256.0, 200.0, 128.0), bx(3, -256.0, -200.0, -240.0, 200.0, 128.0), bx(4, 240.0, -200.0, 256.0, 200.0, 128.0)], [10.0, 20.0]),
            ("l", (0..6).map(|i| wall(i as u64 + 1, l[i], l[(i + 1) % 6], 12.0, 160.0)).collect(), [100.0, 100.0]),
            ("t17", (0..8).map(|i| wall(i as u64 + 1, rot_t[i], rot_t[(i + 1) % 8], 16.0, 150.0)).collect(), rot([350.0, 300.0], 17.0)),
            ("pier", (0..7).map(|i| wall(i as u64 + 1, pier[i], pier[(i + 1) % 7], 12.0, 146.0 - if i == 3 { 30.0 } else { 0.0 })).collect(), [-2150.0, -1000.0]),
            ("door", vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 388.0, 0.0, 400.0, 300.0, 144.0), bx(3, 0.0, 288.0, 400.0, 300.0, 144.0), bx(4, 0.0, 0.0, 12.0, 100.0, 144.0), bx(5, 0.0, 164.0, 12.0, 300.0, 144.0)], [200.0, 150.0]),
            ("open", vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 0.0, 288.0, 400.0, 300.0, 144.0), bx(3, 0.0, 0.0, 12.0, 300.0, 144.0)], [200.0, 150.0]),
            ("heights", vec![bx(1, 0.0, 0.0, 400.0, 12.0, 144.0), bx(2, 388.0, 0.0, 400.0, 300.0, 200.0), bx(3, 0.0, 288.0, 400.0, 300.0, 144.0), bx(4, 0.0, 0.0, 12.0, 300.0, 120.0)], [200.0, 150.0]),
        ];
        for (name, bs, at) in cases {
            let o = find(&bs, at, 30.0, &no_want()).unwrap_or_else(|e| panic!("{name}: {e}"));
            let pieces = slab_pieces(&o).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_cover(&super::super::geom::clear_corners(&o.inner), &pieces);
            let n = o.inner.len();
            let wt = o.sides.iter().map(|s| s.thick).fold(0.0, f64::max);
            let rect = grow(&o.inner, &vec![wt / 2.0; n]);
            for shape in ["hip", "shed", "flat", "gable"] {
                let tops: Vec<f64> = o.sides.iter().map(|s| s.top).collect();
                let r = super::super::roof::Roof {
                    shape: super::super::roof::kind_for(&rect, shape).into(),
                    rect: rect.clone(),
                    side: 0,
                    zb: o.top,
                    pitch: 30.0,
                    over: 16.0,
                    thick: 8.0,
                    wt,
                    fill: true,
                    stop: vec![],
                    roof: "R".into(),
                    under: "U".into(),
                    edge: "E".into(),
                    out: "O".into(),
                    inn: "I".into(),
                    attic: "open".into(),
                    holes: vec![],
                    glass: String::new(),
                    frame: String::new(),
                    tops,
                };
                let b = super::super::roof::roof_brushes(&r).unwrap_or_else(|e| panic!("{name} {shape}: {e}"));
                for sides in &b {
                    let (_, t) = super::super::geom::solid_text(sides, "
", &mut || 1);
                    let solid = crate::brushedit::parse(&t).expect("parses");
                    assert_eq!(crate::brush::solid_faces(&solid).0.len(), sides.len(), "{name} {shape}: every side of every brush is a face");
                }
            }
        }
    }

    /// A block over the plan rectangle [x0, x1] × [y0, y1] turned `deg` about the origin.
    fn rbx(id: u64, x0: f64, y0: f64, x1: f64, y1: f64, z1: f64, deg: f64) -> Block {
        Block::prism(id, &[[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|q| rot(q, deg)), 0.0, z1)
    }

    /// The roof the tool puts over a house found among blocks, and whether the kind asked for had to change.
    fn hand_roof_of(o: &Outline, shape: &str, turn: usize) -> (super::super::roof::Roof, bool) {
        use super::super::roof;
        let (rect, tops, wt) = roof_outline(o);
        let kind = roof::kind_for(&rect, shape);
        let n = rect.len();
        let side = if kind == "gable" && !roof::ridged_exact(&rect) {
            turn
        } else if n == 4 {
            (if len2(sub2(rect[1], rect[0])) >= len2(sub2(rect[2], rect[1])) { 0 } else { 1 }) + turn
        } else {
            turn
        };
        let zb = tops.iter().copied().fold(f64::MIN, f64::max);
        let r = roof::Roof {
            shape: kind.into(),
            rect,
            side: side % n,
            zb,
            pitch: 30.0,
            over: 16.0,
            thick: 8.0,
            wt,
            fill: true,
            stop: vec![],
            roof: "R".into(),
            under: "U".into(),
            edge: "E".into(),
            out: "O".into(),
            inn: "I".into(),
            attic: "open".into(),
            holes: vec![],
            glass: String::new(),
            frame: String::new(),
            tops: if tops.iter().all(|t| (t - zb).abs() < 0.5) { vec![] } else { tops },
        };
        (r, kind != shape)
    }

    /// Every brush valid; the distinct planes of the roof's top; the fill brushes (wall material, standing
    /// above the wall tops).
    fn roof_planes(r: &super::super::roof::Roof) -> (Vec<[f64; 3]>, usize) {
        let b = super::super::roof::roof_brushes(r).unwrap_or_else(|e| panic!("{e}"));
        let mut normals: Vec<[f64; 3]> = Vec::new();
        let mut fills = 0;
        for sides in &b {
            let (_, t) = super::super::geom::solid_text(sides, "\n", &mut || 1);
            let solid = crate::brushedit::parse(&t).expect("parses");
            let faces = crate::brush::solid_faces(&solid).0;
            assert_eq!(faces.len(), sides.len(), "every side is a face");
            for f in &faces {
                let m = &sides[f.side_index].mat;
                if m == "R" && !normals.iter().any(|n| (n[0] - f.normal[0]).abs() + (n[1] - f.normal[1]).abs() + (n[2] - f.normal[2]).abs() < 3e-3) {
                    normals.push(f.normal);
                }
            }
            let top = faces.iter().flat_map(|f| f.verts.iter().map(|v| v[2])).fold(f64::MIN, f64::max);
            if sides.iter().any(|x| x.mat == "O") && top > r.zb + 8.0 {
                fills += 1;
            }
        }
        (normals, fills)
    }

    fn square_cornered(p: &[V2]) -> bool {
        let n = p.len();
        (0..n).all(|i| dot2(unit2(sub2(p[(i + 1) % n], p[i])), unit2(sub2(p[(i + 2) % n], p[(i + 1) % n]))).abs() < 1e-9)
    }

    #[test]
    fn unequal_walls_with_overlapping_corners_take_an_exact_gable() {
        for deg in [0.0, 17.0, 45.0] {
            // the south wall in two blocks 16 and 12 thick, the north one 20 thick and running past the
            // corners, the west 12 thick overlapping both, the east 20 thick
            let bs = vec![
                rbx(1, -256.0, -200.0, 0.0, -184.0, 128.0, deg),
                rbx(2, 0.0, -200.0, 256.0, -188.0, 128.0, deg),
                rbx(3, -270.0, 180.0, 270.0, 200.0, 128.0, deg),
                rbx(4, -256.0, -210.0, -244.0, 205.0, 128.0, deg),
                rbx(5, 236.0, -200.0, 256.0, 200.0, 128.0, deg),
            ];
            let o = find(&bs, rot([10.0, 20.0], deg), 24.0, &no_want()).unwrap_or_else(|e| panic!("{deg}°: {e}"));
            let (r, changed) = hand_roof_of(&o, "gable", 0);
            assert!(!changed, "{deg}°: no note, a gable: {:?}", r.rect);
            assert_eq!(r.rect.len(), 4, "{deg}°: {:?}", r.rect);
            assert!(square_cornered(&r.rect), "{deg}°: {:?}", r.rect);
            // the ridge along the long walls, in the house's own turned frame
            let long = (0..4).map(|i| sub2(r.rect[(i + 1) % 4], r.rect[i])).max_by(|a, b| len2(*a).total_cmp(&len2(*b))).unwrap();
            assert!(cross2(unit2(long), rot([1.0, 0.0], deg)).abs() < 1e-9, "{deg}°: {long:?}");
            let (normals, fills) = roof_planes(&r);
            assert_eq!(normals.len(), 2, "{deg}°: two slopes");
            for n in &normals {
                assert!(dot2([n[0], n[1]], rot([1.0, 0.0], deg)).abs() < 1e-3, "{deg}°: a slope falls toward an end: {n:?}");
            }
            assert!(fills >= 2, "{deg}°: the two gable ends are closed: {fills}");
            // the roof covers every block
            let eave = grow(&r.rect, &vec![r.wt / 2.0 + r.over; 4]);
            for b in &bs {
                for q in b.plan() {
                    assert!(super::super::room::inside(&eave, q), "{deg}°: wall corner {q:?} out from under the roof");
                }
            }
            // the ridge turned goes across
            let (t, _) = hand_roof_of(&o, "gable", 1);
            let (tn, _) = roof_planes(&t);
            assert_eq!(tn.len(), 2);
            for n in &tn {
                assert!(dot2([n[0], n[1]], rot([0.0, 1.0], deg)).abs() < 1e-3, "{deg}° turned: {n:?}");
            }
        }
    }

    #[test]
    fn l_and_t_a_little_out_of_true_take_an_exact_gable() {
        // corners moved 2–3° off square, and one wall in two blocks of unequal thickness
        let l = [[0.0, 0.0], [600.0, 22.0], [600.0, 250.0], [250.0, 250.0], [262.0, 500.0], [0.0, 500.0]];
        let t = [[0.0, 0.0], [700.0, 0.0], [700.0, 232.0], [470.0, 220.0], [470.0, 560.0], [230.0, 560.0], [222.0, 220.0], [0.0, 220.0]];
        for (name, pts, at, want) in [("L", l.to_vec(), [100.0, 100.0], 6), ("T", t.to_vec(), [350.0, 300.0], 8)] {
            for deg in [0.0, 17.0] {
                let pts: Vec<V2> = pts.iter().map(|q| rot(*q, deg)).collect();
                let n = pts.len();
                let mut bs: Vec<Block> = (1..n).map(|i| wall(i as u64 + 1, pts[i], pts[(i + 1) % n], 12.0, 150.0)).collect();
                let mid = mul2(add2(pts[0], pts[1]), 0.5);
                bs.push(wall(20, pts[0], mid, 12.0, 150.0));
                bs.push(wall(21, mid, pts[1], 16.0, 150.0));
                let o = find(&bs, rot(at, deg), 30.0, &no_want()).unwrap_or_else(|e| panic!("{name} {deg}°: {e}"));
                let (r, changed) = hand_roof_of(&o, "gable", 0);
                assert!(!changed && super::super::roof::ridged_exact(&r.rect), "{name} {deg}°: {:?} from {:?}", r.rect, o.inner);
                assert_eq!(r.rect.len(), want, "{name} {deg}°");
                let (normals, _) = roof_planes(&r);
                assert_eq!(normals.len(), 4, "{name} {deg}°: two slopes on each wing");
            }
        }
    }

    #[test]
    fn slanted_wing_and_trapezoid_from_blocks_take_a_gable() {
        let pier = [[-2433.0, -532.0], [-2433.0, -1354.0], [-2538.0, -1459.0], [-2318.0, -1680.0], [-2188.0, -1549.0], [-1921.0, -1549.0], [-1921.0, -532.0]];
        let trap = [[0.0, 0.0], [500.0, 0.0], [420.0, 300.0], [60.0, 300.0]];
        for (name, pts, at) in [("pier", pier.to_vec(), [-2150.0, -1000.0]), ("trapezoid", trap.to_vec(), [250.0, 150.0])] {
            let n = pts.len();
            let bs: Vec<Block> = (0..n).map(|i| wall(i as u64 + 1, pts[i], pts[(i + 1) % n], 12.0, 146.0)).collect();
            let o = find(&bs, at, 40.0, &no_want()).unwrap();
            let (r, changed) = hand_roof_of(&o, "gable", 0);
            assert!(!changed, "{name}: a gable, no note");
            // the slanted sides kept their line
            assert_eq!(r.rect.len(), n, "{name}: {:?}", r.rect);
            let (normals, fills) = roof_planes(&r);
            let ends = super::super::roof::gable_ends(&r.rect, 0);
            assert_eq!(ends.len(), 2, "{name}: {ends:?}");
            // one slope per side that is not an end: none falls toward an end
            assert_eq!(normals.len(), n - 2, "{name}: {normals:?}");
            for e in &ends {
                let d = unit2(sub2(r.rect[(e + 1) % n], r.rect[*e]));
                let out = [d[1], -d[0]];
                assert!(normals.iter().all(|m| dot2([m[0], m[1]], out) < 0.99 * (m[0] * m[0] + m[1] * m[1]).sqrt()), "{name}: a slope over end {e}");
            }
            assert!(fills >= 2, "{name}: the gable ends are closed: {fills}");
        }
    }

    #[test]
    fn really_slanted_sides_are_not_squared() {
        // a trapezoid's sides 15° off square keep their lines
        let slanted = vec![[0.0, 0.0], [500.0, 0.0], [420.0, 300.0], [60.0, 300.0]];
        assert!(near_poly(&square_up(&slanted, 15.0).0, &slanted, 1e-6));
        // one wall 10° off a rectangle stays so; the 2° one is set square
        let p = vec![[0.0, 0.0], [500.0, 0.0], [500.0 + 300.0 * (10f64).to_radians().tan(), 300.0], [0.0, 300.0]];
        let (q, _) = square_up(&p, 15.0);
        assert!(!square_cornered(&q), "{q:?}");
        let p = vec![[0.0, 0.0], [500.0, 0.0], [500.0 + 300.0 * (2f64).to_radians().tan(), 300.0], [0.0, 300.0]];
        let (q, src) = square_up(&p, 15.0);
        assert!(square_cornered(&q) && q.len() == 4, "{q:?}");
        assert_eq!(src, vec![vec![0], vec![1], vec![2], vec![3]]);
        let pier = vec![[-2427.0, -538.0], [-2427.0, -1356.0], [-2530.0, -1459.0], [-2318.0, -1670.0], [-2186.0, -1543.0], [-1927.0, -1543.0], [-1927.0, -538.0]];
        let (q, _) = square_up(&pier, 15.0);
        assert_eq!(q.len(), 7);
        assert!(near_poly(&q, &pier, 4.0), "{q:?}");
    }

    #[test]
    fn convex_cover_of_l_t_and_slanted_outlines() {
        let shapes: Vec<Vec<V2>> = vec![
            vec![[0.0, 0.0], [600.0, 0.0], [600.0, 250.0], [250.0, 250.0], [250.0, 500.0], [0.0, 500.0]],
            vec![[0.0, 0.0], [700.0, 0.0], [700.0, 220.0], [470.0, 220.0], [470.0, 560.0], [230.0, 560.0], [230.0, 220.0], [0.0, 220.0]],
            vec![[-1921.0, -532.0], [-2433.0, -532.0], [-2433.0, -1354.0], [-2538.0, -1459.0], [-2318.0, -1680.0], [-2188.0, -1549.0], [-1921.0, -1549.0]],
            vec![[0.0, 0.0], [500.0, 0.0], [500.0, 400.0], [380.0, 400.0], [380.0, 120.0], [120.0, 120.0], [120.0, 400.0], [0.0, 400.0]],
        ];
        for s in shapes {
            assert!(area(&s) > 0.0);
            let parts = convex_cover(&s);
            assert_cover(&s, &parts);
        }
    }
}
