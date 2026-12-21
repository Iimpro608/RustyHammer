//! «Накрыть сверху»: a plain slab over the tops of the chosen blocks, in their shape.
//!
//! Every chosen block with a level top gets a slab of its own over it. Blocks that touch side by side with
//! their tops at one height are one shape: the edges they share are not grown by the overhang, and the
//! two slabs meet on the line through the grown outline's corners at both ends of the shared edge. On a
//! mitred bend of a wall that is the bisector, so the overhang meets in a mitre with no gap and no overlap;
//! on a butt joint it is the line that keeps the two pieces exactly filling the grown outline. A slab is the
//! intersection of half-spaces, so every piece is convex.
//!
//! A closed ring of walls can instead be closed inside: a slab over the room the walls make, flush with
//! their tops, laid the way «Строить» lays a floor in a room of hand-made walls (`build::handbuilt`).

use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::brush;
use crate::brushedit;
use crate::build::geom::{V2, V3, add2, cross2, dot2, len2, mul2, sub2, unit2};
use crate::doc::SolidOwner;
use crate::editor::Editor;

/// Two points of a plan nearer than this are one.
const EPS: f64 = 0.05;
/// Up component of a top's normal that still counts as level: about 1.8°.
const LEVEL: f64 = 0.9995;
/// Tops this close in height are one level.
const SAME_Z: f64 = 0.5;
/// Shortest shared stretch of two tops that joins them.
const MIN_SHARE: f64 = 0.5;
/// A side this close to the ridge line (sine of the angle) slopes on a two-sided top.
const ALONG: f64 = 0.26;

// ------------------------------------------------------------------------------------------ settings

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Top {
    #[default]
    Flat,
    Bevel,
    Gable,
    Tent,
}

impl Top {
    pub const ALL: [Top; 4] = [Top::Flat, Top::Bevel, Top::Gable, Top::Tent];

    pub fn name(self) -> &'static str {
        match self {
            Top::Flat => "Плоский",
            Top::Bevel => "Скос по краям",
            Top::Gable => "Двускатный",
            Top::Tent => "Шатёр",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Top::Flat => "Ровная плита",
            Top::Bevel => "Бока скошены от низа до верха: верх меньше на «Отступ» с каждой наружной стороны",
            Top::Gable => "Два ската с коньком вдоль длинной стороны; на согнутом углу коньки сходятся",
            Top::Tent => "Скаты со всех сторон: у одиночного блока — к середине, у составного — по частям",
        }
    }
}

/// What the slab is like; kept in the settings between uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opts {
    /// How far the slab reaches past the blocks' edges, units.
    pub over: f64,
    /// Height of its straight part, units.
    pub h: f64,
    pub top: Top,
    /// Height of the sloped part above the straight one; on «Скос по краям» how far the top is drawn in.
    pub rise: f64,
    /// Material; empty — the block's own.
    pub mat: String,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { over: 0.0, h: 8.0, top: Top::Flat, rise: 8.0, mat: String::new() }
    }
}

impl Opts {
    pub fn clamped(mut self) -> Opts {
        self.over = if self.over.is_finite() { self.over.clamp(0.0, 256.0) } else { 0.0 };
        self.h = if self.h.is_finite() { self.h.clamp(1.0, 1024.0) } else { 8.0 };
        self.rise = if self.rise.is_finite() { self.rise.clamp(1.0, 512.0) } else { 8.0 };
        self
    }
}

// ------------------------------------------------------------------------------------------ the tops

/// The level top of a chosen block: its outline in plan, counter-clockwise, and its height.
#[derive(Clone, Debug)]
pub struct Base {
    pub id: u64,
    pub poly: Vec<V2>,
    pub z: f64,
}

fn area(p: &[V2]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum::<f64>() / 2.0
}

/// The outline without repeated points and straight-through corners.
fn tidy_poly(p: &[V2]) -> Vec<V2> {
    let mut out: Vec<V2> = Vec::with_capacity(p.len());
    for q in p {
        if out.last().is_none_or(|l| len2(sub2(*l, *q)) > EPS) {
            out.push(*q);
        }
    }
    while out.len() > 1 && len2(sub2(out[0], *out.last().unwrap())) <= EPS {
        out.pop();
    }
    let mut changed = true;
    while changed && out.len() > 3 {
        changed = false;
        let n = out.len();
        for i in 0..n {
            let (a, b, c) = (out[(i + n - 1) % n], out[i], out[(i + 1) % n]);
            if cross2(unit2(sub2(b, a)), unit2(sub2(c, b))).abs() < 1e-6 && dot2(sub2(b, a), sub2(c, b)) > 0.0 {
                out.remove(i);
                changed = true;
                break;
            }
        }
    }
    out
}

/// The level top of a block, or why it has none.
pub fn base_of(id: u64, text: &str) -> Result<Base, &'static str> {
    if brushedit::has_disp(text) {
        return Err("это земля с рельефом");
    }
    let solid = brushedit::parse(text).ok_or("блок не читается")?;
    let (faces, _) = brush::solid_faces(&solid);
    let hi = faces.iter().flat_map(|f| f.verts.iter()).fold(f64::MIN, |a, v| a.max(v[2]));
    let top = faces.iter().filter(|f| f.normal[2] > LEVEL && f.verts.len() >= 3).max_by(|a, b| {
        let za = a.verts.iter().fold(f64::MIN, |m, v| m.max(v[2]));
        let zb = b.verts.iter().fold(f64::MIN, |m, v| m.max(v[2]));
        za.total_cmp(&zb)
    });
    let Some(top) = top else { return Err("у блока нет ровного верха") };
    let z = top.verts.iter().fold(f64::MIN, |m, v| m.max(v[2]));
    if hi > z + SAME_Z {
        return Err("у блока нет ровного верха");
    }
    let mut poly: Vec<V2> = top.verts.iter().map(|v| [v[0], v[1]]).collect();
    if area(&poly) < 0.0 {
        poly.reverse();
    }
    let poly = tidy_poly(&poly);
    if poly.len() < 3 || area(&poly) < 1.0 {
        return Err("у блока нет ровного верха");
    }
    Ok(Base { id, poly, z })
}

// ------------------------------------------------------------------------------------------ shapes

/// A stretch of edge `e` of top `a` that lies on an edge of top `b`, from `t0` to `t1` along it.
#[derive(Clone, Debug)]
struct Share {
    a: usize,
    e: usize,
    t0: f64,
    t1: f64,
}

/// A stretch of the shape's outline: nobody's neighbour lies along it.
#[derive(Clone, Debug)]
struct Seg {
    p: V2,
    q: V2,
    /// Outward normal.
    n: V2,
}

fn edge(p: &[V2], e: usize) -> (V2, V2, V2, f64) {
    let (a, b) = (p[e], p[(e + 1) % p.len()]);
    let d = unit2(sub2(b, a));
    (a, d, [d[1], -d[0]], len2(sub2(b, a)))
}

fn bbox(p: &[V2]) -> (V2, V2) {
    p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), q| ([l[0].min(q[0]), l[1].min(q[1])], [h[0].max(q[0]), h[1].max(q[1])]))
}

/// For each top, the tops at its height whose outlines' boxes touch its own: the only ones it can share an edge
/// with. Swept along x, so a thousand tops apart do not make a million pairs.
fn neighbours(bases: &[Base]) -> Vec<Vec<usize>> {
    let boxes: Vec<(V2, V2)> = bases.iter().map(|b| bbox(&b.poly)).collect();
    let mut order: Vec<usize> = (0..bases.len()).collect();
    order.sort_by(|a, b| boxes[*a].0[0].total_cmp(&boxes[*b].0[0]));
    let mut out = vec![Vec::new(); bases.len()];
    for (k, &a) in order.iter().enumerate() {
        for &b in &order[k + 1..] {
            if boxes[b].0[0] > boxes[a].1[0] + EPS {
                break;
            }
            if boxes[b].0[1] > boxes[a].1[1] + EPS || boxes[b].1[1] < boxes[a].0[1] - EPS || (bases[a].z - bases[b].z).abs() > SAME_Z {
                continue;
            }
            out[a].push(b);
            out[b].push(a);
        }
    }
    for v in &mut out {
        v.sort_unstable();
    }
    out
}

fn shares(bases: &[Base], near: &[Vec<usize>]) -> Vec<Share> {
    let mut out = Vec::new();
    for (a, ba) in bases.iter().enumerate() {
        for e in 0..ba.poly.len() {
            let (p0, d, _, l) = edge(&ba.poly, e);
            for &b in &near[a] {
                let bb = &bases[b];
                for f in 0..bb.poly.len() {
                    let (q0, g, _, m) = edge(&bb.poly, f);
                    if dot2(d, g) > -1.0 + 1e-6 || cross2(d, sub2(q0, p0)).abs() > EPS {
                        continue;
                    }
                    let (s, t) = (dot2(sub2(q0, p0), d), dot2(sub2(add2(q0, mul2(g, m)), p0), d));
                    let (t0, t1) = (s.min(t).max(0.0), s.max(t).min(l));
                    if t1 - t0 >= MIN_SHARE {
                        out.push(Share { a, e, t0, t1 });
                    }
                }
            }
        }
    }
    out
}

/// Tops that touch side by side, numbered by shape.
fn shapes_of(n: usize, sh: &[Share], bases: &[Base], near: &[Vec<usize>]) -> Vec<usize> {
    let mut g: Vec<usize> = (0..n).collect();
    fn root(g: &mut [usize], i: usize) -> usize {
        let mut r = i;
        while g[r] != r {
            r = g[r];
        }
        g[i] = r;
        r
    }
    for s in sh {
        // the neighbour is whoever lies on the same stretch facing the other way
        let (p0, d, _, _) = edge(&bases[s.a].poly, s.e);
        let mid = add2(p0, mul2(d, (s.t0 + s.t1) / 2.0));
        for &b in &near[s.a] {
            let bb = &bases[b];
            let on = (0..bb.poly.len()).any(|f| {
                let (q0, g2, _, m) = edge(&bb.poly, f);
                let t = dot2(sub2(mid, q0), g2);
                dot2(d, g2) < -1.0 + 1e-6 && cross2(g2, sub2(mid, q0)).abs() < EPS && t > -EPS && t < m + EPS
            });
            if on {
                let (ra, rb) = (root(&mut g, s.a), root(&mut g, b));
                g[ra] = rb;
            }
        }
    }
    let mut ids: Vec<usize> = Vec::new();
    (0..n)
        .map(|i| {
            let r = root(&mut g, i);
            match ids.iter().position(|x| *x == r) {
                Some(k) => k,
                None => {
                    ids.push(r);
                    ids.len() - 1
                }
            }
        })
        .collect()
}

/// The parts of every edge no neighbour lies along.
fn outline_segs(bases: &[Base], by_top: &[Vec<&Share>]) -> Vec<(usize, Seg)> {
    let mut out = Vec::new();
    for (a, b) in bases.iter().enumerate() {
        for e in 0..b.poly.len() {
            let (p0, d, n, l) = edge(&b.poly, e);
            let mut cut: Vec<(f64, f64)> = by_top[a].iter().filter(|s| s.e == e).map(|s| (s.t0, s.t1)).collect();
            cut.sort_by(|x, y| x.0.total_cmp(&y.0));
            let mut t = 0.0;
            for (c0, c1) in cut.into_iter().chain(std::iter::once((l, l))) {
                if c0 - t > EPS {
                    out.push((a, Seg { p: add2(p0, mul2(d, t)), q: add2(p0, mul2(d, c0)), n }));
                }
                t = t.max(c1);
            }
        }
    }
    out
}

fn snap(p: V2) -> V2 {
    p.map(|x| (x * 1000.0).round() / 1000.0)
}

/// Where the grown outline has the point `s` of the outline: the corner of the two grown sides meeting there,
/// pushed straight out on a straight stretch, or `s` itself inside the shape.
fn grown_at(s: V2, segs: &[&Seg], over: f64) -> V2 {
    let touch: Vec<&Seg> = segs.iter().copied().filter(|g| len2(sub2(g.p, s)) < EPS || len2(sub2(g.q, s)) < EPS).collect();
    match touch.len() {
        0 => s,
        1 => add2(s, mul2(touch[0].n, over)),
        _ => {
            let mut best = (touch[0].n, touch[1].n);
            for i in 0..touch.len() {
                for j in i + 1..touch.len() {
                    if dot2(touch[i].n, touch[j].n) < dot2(best.0, best.1) {
                        best = (touch[i].n, touch[j].n);
                    }
                }
            }
            let (n1, n2) = best;
            let det = cross2(n1, n2);
            if det.abs() < 1e-9 {
                add2(s, mul2(n1, over))
            } else {
                add2(s, mul2([(n2[1] - n1[1]) / det, (n1[0] - n2[0]) / det], over))
            }
        }
    }
}

/// A half-plane in plan: inside where n·x ≤ c. `out` sides are the shape's own, which slopes may run up from.
#[derive(Clone, Copy, Debug)]
struct Con {
    n: V2,
    c: f64,
    out: bool,
}

fn clip(poly: &[V2], c: &Con) -> Vec<V2> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let (da, db) = (dot2(c.n, a) - c.c, dot2(c.n, b) - c.c);
        if da <= 1e-9 {
            out.push(a);
        }
        if (da < -1e-9 && db > 1e-9) || (da > 1e-9 && db < -1e-9) {
            out.push(add2(a, mul2(sub2(b, a), da / (da - db))));
        }
    }
    out
}

/// One slab to make: over which block (none for the inside of a ring), in which shape, its corners.
#[derive(Clone, Debug)]
pub struct Piece {
    pub base: Option<u64>,
    pub shape: usize,
    /// Outward planes n·x ≤ d, and the corners they make.
    pub planes: Vec<(V3, f64)>,
    pub corners: Vec<V3>,
    pub plan: Vec<V2>,
}

/// Planes of an upright prism over a convex counter-clockwise outline.
fn prism_planes(poly: &[V2], z0: f64, z1: f64) -> Vec<(V3, f64)> {
    let mut out = vec![([0.0, 0.0, -1.0], -z0), ([0.0, 0.0, 1.0], z1)];
    for e in 0..poly.len() {
        let (p0, _, n, _) = edge(poly, e);
        out.push(([n[0], n[1], 0.0], dot2(n, p0)));
    }
    out
}

/// The plane through three points, facing away from `inside`.
fn plane3(a: V3, b: V3, c: V3, inside: V3) -> Option<(V3, f64)> {
    let n = cross3(sub3(b, a), sub3(c, a));
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l < 1e-9 {
        return None;
    }
    let mut n = [n[0] / l, n[1] / l, n[2] / l];
    let mut d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
    if n[0] * inside[0] + n[1] * inside[1] + n[2] * inside[2] > d {
        n = [-n[0], -n[1], -n[2]];
        d = -d;
    }
    Some((n, d))
}

/// A solid written from its planes, each through the three of `corners` on it that lie widest apart. A plane
/// holding fewer than three corners, or the same corners as one before it, is no side of it.
pub fn from_planes(planes: &[(V3, f64)], corners: &[V3], material: &str, fresh: &mut dyn FnMut() -> u64) -> Option<String> {
    let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{}\"\n", fresh());
    let mut seen: Vec<Vec<usize>> = Vec::new();
    let mut sides = 0;
    for (n, d) in planes {
        let on: Vec<usize> = (0..corners.len()).filter(|&i| (n[0] * corners[i][0] + n[1] * corners[i][1] + n[2] * corners[i][2] - d).abs() < 0.02).collect();
        if on.len() < 3 || seen.contains(&on) {
            continue;
        }
        let mut best: Option<([V3; 3], f64)> = None;
        for i in 0..on.len() {
            for j in i + 1..on.len() {
                for k in j + 1..on.len() {
                    let (a, b, c) = (corners[on[i]], corners[on[j]], corners[on[k]]);
                    let c2 = cross3(sub3(b, a), sub3(c, a));
                    let s = (c2[0] * c2[0] + c2[1] * c2[1] + c2[2] * c2[2]).sqrt();
                    if best.is_none_or(|x| s > x.1) {
                        best = Some(([a, b, c], s));
                    }
                }
            }
        }
        let ([a, mut b, mut c], s) = best?;
        if s < 1e-3 {
            continue;
        }
        seen.push(on);
        // Source reads a side's outward normal as (p2 - p0) x (p1 - p0)
        let m = cross3(sub3(c, a), sub3(b, a));
        if m[0] * n[0] + m[1] * n[1] + m[2] * n[2] < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        let num = crate::reshape::num;
        let plane = [a, b, c].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
        let (u, v) = crate::reshape::world_axes(*n, "0.25", "0.25");
        t += &format!(
            "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{material}\"\n\t\t\t\"uaxis\" \"{u}\"\n\t\t\t\"vaxis\" \"{v}\"\n\t\t\t\"rotation\" \"0\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t\t\"smoothing_groups\" \"0\"\n\t\t}}\n",
            fresh()
        );
        sides += 1;
    }
    t += "\t\teditor\n\t\t{\n\t\t\t\"color\" \"0 180 0\"\n\t\t\t\"visgroupshown\" \"1\"\n\t\t\t\"visgroupautoshown\" \"1\"\n\t\t}\n\t}\n";
    let solid = brushedit::parse(&t)?;
    let (faces, _) = brush::solid_faces(&solid);
    (sides >= 4 && (0..sides).all(|i| faces.iter().any(|f| f.side_index == i && f.verts.len() >= 3))).then_some(t)
}

fn tidy3(p: V3) -> V3 {
    p.map(|x| {
        let r = (x * 1000.0).round() / 1000.0;
        if (r - r.round()).abs() < 2e-3 { r.round() } else { r }
    })
}

/// Corners of the solid n·x ≤ d over all `planes`.
fn corners_of(planes: &[(V3, f64)]) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    let m = planes.len();
    for i in 0..m {
        for j in i + 1..m {
            for k in j + 1..m {
                let (a, b, c) = (planes[i].0, planes[j].0, planes[k].0);
                let bc = [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]];
                let det = a[0] * bc[0] + a[1] * bc[1] + a[2] * bc[2];
                if det.abs() < 1e-9 {
                    continue;
                }
                let ca = [c[1] * a[2] - c[2] * a[1], c[2] * a[0] - c[0] * a[2], c[0] * a[1] - c[1] * a[0]];
                let ab = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
                let (di, dj, dk) = (planes[i].1, planes[j].1, planes[k].1);
                let p = [0, 1, 2].map(|q| (di * bc[q] + dj * ca[q] + dk * ab[q]) / det);
                if planes.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] <= d + 1e-6) {
                    let p = tidy3(p);
                    if !out.iter().any(|o| (0..3).all(|q| (o[q] - p[q]).abs() < 2e-3)) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn upright(c: &Con) -> (V3, f64) {
    ([c.n[0], c.n[1], 0.0], c.c)
}

/// The plane over a side sloping in at `k` (rise per unit in) from height `z` on the side's line.
fn slope(c: &Con, k: f64, z: f64) -> (V3, f64) {
    let n = [k * c.n[0], k * c.n[1], 1.0];
    let l = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
    ([n[0] / l, n[1] / l, n[2] / l], (z + k * c.c) / l)
}

/// The slabs over `bases`: one per top, joined to the neighbours of its shape.
pub fn pieces(bases: &[Base], o: &Opts) -> Vec<Piece> {
    let o = o.clone().clamped();
    let near = neighbours(bases);
    let sh = shares(bases, &near);
    let shape = shapes_of(bases.len(), &sh, bases, &near);
    let mut by_top: Vec<Vec<&Share>> = vec![Vec::new(); bases.len()];
    for s in &sh {
        by_top[s.a].push(s);
    }
    let segs = outline_segs(bases, &by_top);
    let shapes = shape.iter().max().map_or(0, |m| m + 1);
    let mut by_shape: Vec<Vec<&Seg>> = vec![Vec::new(); shapes];
    for (x, s) in &segs {
        by_shape[shape[*x]].push(s);
    }
    let mut size = vec![0usize; shapes];
    for s in &shape {
        size[*s] += 1;
    }
    let mut plans: Vec<(Vec<Con>, Vec<V2>, V2)> = Vec::new();
    for (a, b) in bases.iter().enumerate() {
        let own: &[&Seg] = &by_shape[shape[a]];
        let mut cons: Vec<Con> = Vec::new();
        let mut axis = (0.0, [1.0, 0.0]);
        let mut any_out = (0.0, [1.0, 0.0]);
        for e in 0..b.poly.len() {
            let (p0, d, n, l) = edge(&b.poly, e);
            let mine: Vec<&Share> = by_top[a].iter().copied().filter(|s| s.e == e).collect();
            let shared: f64 = mine.iter().map(|s| s.t1 - s.t0).sum();
            if l > any_out.0 {
                any_out = (l, d);
            }
            if shared < l - EPS {
                cons.push(Con { n, c: dot2(n, p0) + o.over, out: true });
                if l > axis.0 {
                    axis = (l, d);
                }
            }
            for s in mine {
                let (s0, s1) = (snap(add2(p0, mul2(d, s.t0))), snap(add2(p0, mul2(d, s.t1))));
                // the same two points from either side give the same line
                let (s0, s1) = if (s0[0], s0[1]) <= (s1[0], s1[1]) { (s0, s1) } else { (s1, s0) };
                let (m0, m1) = (grown_at(s0, own, o.over), grown_at(s1, own, o.over));
                let j = sub2(m1, m0);
                let mut nj = if len2(j) < 1e-6 { n } else { unit2([j[1], -j[0]]) };
                if dot2(nj, n) < 0.0 {
                    nj = mul2(nj, -1.0);
                }
                cons.push(Con { n: nj, c: dot2(nj, m0), out: false });
            }
        }
        let axis = if axis.0 > 0.0 { axis.1 } else { any_out.1 };
        let (lo, hi) = bbox(&b.poly);
        let r = o.over * 4.0 + 64.0;
        let mut poly = vec![[lo[0] - r, lo[1] - r], [hi[0] + r, lo[1] - r], [hi[0] + r, hi[1] + r], [lo[0] - r, hi[1] + r]];
        for c in &cons {
            poly = clip(&poly, c);
            if poly.len() < 3 {
                break;
            }
        }
        plans.push((cons, poly, axis));
    }
    let across = |poly: &[V2], axis: V2| {
        let w = [-axis[1], axis[0]];
        let (a, b) = poly.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(dot2(*p, w)), b.max(dot2(*p, w))));
        (b - a).max(0.0) / 2.0
    };
    let alone = |a: usize| size[shape[a]] == 1;
    let mut out = Vec::new();
    for (a, (cons, poly, axis)) in plans.into_iter().enumerate() {
        if poly.len() < 3 || area(&poly) < 1.0 {
            continue;
        }
        let z0 = bases[a].z;
        let z1 = z0 + o.h;
        let planes = if o.top == Top::Tent && alone(a) {
            // a single block's tent rises to its middle
            let ar = area(&poly);
            let n = poly.len();
            let mut c = [0.0, 0.0];
            for i in 0..n {
                let (p, q) = (poly[i], poly[(i + 1) % n]);
                let x = cross2(p, q);
                c = [c[0] + (p[0] + q[0]) * x, c[1] + (p[1] + q[1]) * x];
            }
            let c = [c[0] / (6.0 * ar), c[1] / (6.0 * ar)];
            let apex = [c[0], c[1], z1 + o.rise];
            let inside = [c[0], c[1], z0 + 0.5];
            let mut planes = prism_planes(&poly, z0, z1 + o.rise);
            planes.remove(1);
            for i in 0..n {
                let (p, q) = (poly[i], poly[(i + 1) % n]);
                planes.extend(plane3([p[0], p[1], z1], [q[0], q[1], z1], apex, inside));
            }
            planes
        } else {
            let mut planes: Vec<(V3, f64)> = vec![([0.0, 0.0, -1.0], -z0)];
            planes.extend(cons.iter().map(upright));
            match o.top {
                Top::Flat => planes.push(([0.0, 0.0, 1.0], z1)),
                // the same shape «Сузить кверху» gives a block: every outer side leans in by ise over the height
                Top::Bevel => {
                    planes.push(([0.0, 0.0, 1.0], z1));
                    planes.extend(cons.iter().filter(|c| c.out).map(|c| slope(c, o.h / o.rise, z0)));
                }
                _ => {
                    planes.push(([0.0, 0.0, 1.0], z1 + o.rise));
                    // every part rises by the same height over its own half width: on a joint the two parts run
                    // from the shared eave corner to the shared middle, so their slopes meet with no step even
                    // where the walls differ in width
                    let k = o.rise / across(&poly, axis).max(1.0);
                    for c in cons.iter().filter(|c| c.out) {
                        if o.top == Top::Gable && dot2(c.n, axis).abs() > ALONG {
                            continue;
                        }
                        planes.push(slope(c, k, z1));
                    }
                }
            }
            planes
        };
        let corners = corners_of(&planes);
        out.push(Piece { base: Some(bases[a].id), shape: shape[a], planes, corners, plan: poly });
    }
    out
}

/// The slabs closing the inside of a ring of walls, flush with their lowest top: `h` thick, in convex pieces.
pub fn ring_pieces(texts: &[(u64, &str)], h: f64) -> Result<Vec<Piece>, String> {
    use crate::build::handbuilt;
    let mut blocks = Vec::new();
    for (id, t) in texts {
        let Some(s) = brushedit::parse(t) else { continue };
        if let Some(b) = handbuilt::Block::new(*id, brush::solid_faces(&s).0.into_iter().map(|f| f.verts).collect()) {
            blocks.push(b);
        }
    }
    if blocks.len() < 3 {
        return Err(NO_RING.into());
    }
    let n = blocks.len() as f64;
    let at = blocks.iter().fold([0.0, 0.0], |c, b| [c[0] + (b.lo[0] + b.hi[0]) / 2.0 / n, c[1] + (b.lo[1] + b.hi[1]) / 2.0 / n]);
    let z = blocks.iter().fold(f64::MAX, |m, b| m.min(b.hi[2])) - 2.0;
    let want = handbuilt::Want { only: blocks.iter().map(|b| b.id).collect(), ..Default::default() };
    let o = handbuilt::find(&blocks, at, z, &want).map_err(|_| NO_RING.to_string())?;
    if o.open || o.sides.iter().any(|s| s.guessed) {
        return Err(NO_RING.into());
    }
    let parts = handbuilt::slab_pieces(&o)?;
    let top = o.low;
    Ok(parts
        .into_iter()
        .map(|p| {
            let planes = prism_planes(&p, top - h, top);
            Piece { base: None, shape: 0, corners: corners_of(&planes), planes, plan: p }
        })
        .collect())
}

pub const NO_RING: &str = "выбранные блоки не замыкают кольцо стен";

// ------------------------------------------------------------------------------------------ blocks

/// The side of `text` that gives a slab over it its look: the top, else the largest side, tool sides left out.
fn look_side(text: &str) -> Option<Vec<(String, String)>> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let kvs = brushedit::side_kvs(text);
    let drawn = |i: usize| kvs.get(i).and_then(|kv| kv.iter().find(|(k, _)| k == "material")).is_some_and(|(_, m)| !m.to_ascii_uppercase().starts_with("TOOLS/"));
    let size = |f: &brush::Face| {
        let mut a = [0.0; 3];
        for i in 1..f.verts.len().saturating_sub(1) {
            let (u, v) = (sub3(f.verts[i], f.verts[0]), sub3(f.verts[i + 1], f.verts[0]));
            let c = cross3(u, v);
            a = [a[0] + c[0], a[1] + c[1], a[2] + c[2]];
        }
        (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
    };
    let top = faces.iter().filter(|f| f.normal[2] > LEVEL && drawn(f.side_index)).max_by(|a, b| size(a).total_cmp(&size(b)));
    let side = top.or_else(|| faces.iter().filter(|f| drawn(f.side_index)).max_by(|a, b| size(a).total_cmp(&size(b))))?;
    kvs.get(side.side_index).cloned()
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn kv_get<'a>(kv: &'a [(String, String)], k: &str) -> &'a str {
    kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str()).unwrap_or("")
}

/// The solid of a piece in `material`, texture axes lined up with the world at the scale of `like` (a side's
/// keys). Err with a plain reason when it would not be a sound block.
pub fn solid(p: &Piece, material: &str, like: Option<&[(String, String)]>, fresh: &mut dyn FnMut() -> u64) -> Result<String, &'static str> {
    let text = from_planes(&p.planes, &p.corners, material, &mut *fresh).ok_or("плита не сложилась")?;
    let (lu, lv) = like.map(|kv| (kv_get(kv, "uaxis").to_string(), kv_get(kv, "vaxis").to_string())).unwrap_or_else(|| ("0.25".into(), "0.25".into()));
    let mut out = text.clone();
    for (i, kv) in brushedit::side_kvs(&text).iter().enumerate() {
        let p = brushedit::plane_points(kv_get(kv, "plane"));
        if p.len() < 3 {
            continue;
        }
        let n = cross3(sub3(p[2], p[0]), sub3(p[1], p[0]));
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l < 1e-9 {
            continue;
        }
        let (u, v) = crate::reshape::world_axes([n[0] / l, n[1] / l, n[2] / l], &lu, &lv);
        out = brushedit::set_side(&out, i, &[("uaxis", u), ("vaxis", v)]);
    }
    if let Some(why) = crate::freecut::fault(&out) {
        return Err(why);
    }
    Ok(out)
}

/// The texture of `texts` laid in sync, as «Синхронизировать» lays it: the picture runs on over every slab
/// as over one piece. `around` are blocks that only hide faces.
pub fn lay(texts: &[String], around: &[String], size: &dyn Fn(&str) -> (u32, u32)) -> Vec<String> {
    let mut pieces: Vec<crate::texlay::Piece> = Vec::new();
    let mut keys: Vec<(usize, usize)> = Vec::new();
    let mut solids: Vec<crate::texlay::Solid> = Vec::new();
    for (k, text) in texts.iter().chain(around.iter()).enumerate() {
        let Some(s) = brushedit::parse(text) else { continue };
        let (faces, planes) = brush::solid_faces(&s);
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in faces.iter().flat_map(|f| f.verts.iter()) {
            for q in 0..3 {
                lo[q] = lo[q].min(p[q]);
                hi[q] = hi[q].max(p[q]);
            }
        }
        let block = solids.len();
        solids.push(crate::texlay::Solid { planes: planes.iter().flatten().map(|p| (p.n, p.d)).collect(), lo, hi });
        if k >= texts.len() {
            continue;
        }
        let kvs = brushedit::side_kvs(text);
        for f in &faces {
            let Some(kv) = kvs.get(f.side_index) else { continue };
            let Some(m) = crate::faces::mapping(kv) else { continue };
            let mat = crate::vfs::normalize(kv_get(kv, "material"));
            pieces.push(crate::texlay::Piece { poly: f.verts.clone(), n: f.normal, map: m, tex: size(&mat), group: mat, lead: false, block });
            keys.push((k, f.side_index));
        }
    }
    let (laid, _) = crate::texlay::sync(&pieces, &solids, &|_| None);
    let mut out: Vec<String> = texts.to_vec();
    let fmt = brushedit::fmt;
    let wrap = |x: f64, s: u32| {
        let s = s.max(1) as f64;
        let r = x.rem_euclid(s);
        if (r - s).abs() < 1e-6 { 0.0 } else { r }
    };
    for (((k, side), m), p) in keys.iter().zip(laid).zip(&pieces) {
        let shift = [wrap(m.shift[0], p.tex.0), wrap(m.shift[1], p.tex.1)];
        let axis = |d: V3, sh: f64, sc: f64| format!("[{} {} {} {}] {}", fmt(d[0], 6), fmt(d[1], 6), fmt(d[2], 6), fmt(sh, 3), fmt(sc, 6));
        out[*k] = brushedit::set_side(&out[*k], *side, &[("uaxis", axis(m.u, shift[0], m.scale[0])), ("vaxis", axis(m.v, shift[1], m.scale[1])), ("rotation", fmt(m.rot.rem_euclid(360.0), 3))]);
    }
    out
}

/// Edges of a piece, for the outline shown before it is made.
fn piece_lines(p: &Piece) -> Vec<(V3, V3)> {
    let mut n = 0;
    let Some(t) = from_planes(&p.planes, &p.corners, "TOOLS/TOOLSNODRAW", &mut || {
        n += 1;
        n
    }) else {
        return Vec::new();
    };
    let cs = crate::reshape::corners(&t);
    crate::reshape::edges(&t).into_iter().map(|(a, b)| (cs[a], cs[b])).collect()
}

// ------------------------------------------------------------------------------------------ the map

/// The key a slab laid here carries in its own solid, so that «Заменить» takes away only slabs, never a block
/// the mapper stood on top. A solid's own keys other than its id are skipped by vbsp and Hammer.
pub const KEY: &str = "rh_cover";

/// The slab marked as laid by «Накрыть сверху».
fn marked(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 24);
    let mut done = false;
    for line in text.split_inclusive('\n') {
        out.push_str(line);
        if !done && crate::doc::kv_parts(line).is_some_and(|p| p.1 == "id") {
            let indent = &line[..line.len() - line.trim_start().len()];
            let nl = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
            out.push_str(&format!("{indent}\"{KEY}\" \"1\"{nl}"));
            done = true;
        }
    }
    out
}

/// Whether the block is a slab laid by «Накрыть сверху».
pub fn is_slab(text: &str) -> bool {
    let mut depth = 0;
    for line in text.lines() {
        match line.trim() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ if depth == 1 => {
                if crate::doc::kv_parts(line).is_some_and(|p| p.1 == KEY) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Where a block stands: the height of its bottom and top, the outline of its bottom.
struct Foot {
    lo: f64,
    hi: f64,
    poly: Vec<V2>,
    bounds: (V2, V2),
}

fn foot(text: &str) -> Option<Foot> {
    let s = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&s);
    let (lo, hi) = faces.iter().flat_map(|f| f.verts.iter()).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v[2]), h.max(v[2])));
    let bottom = faces.iter().find(|f| f.normal[2] < -LEVEL)?;
    let mut poly: Vec<V2> = bottom.verts.iter().map(|v| [v[0], v[1]]).collect();
    if area(&poly) < 0.0 {
        poly.reverse();
    }
    Some(Foot { lo, hi, bounds: bbox(&poly), poly })
}

/// A block standing on the top `b` that covers most of it, low enough to be a slab.
fn stands_on(f: &Foot, b: &Base) -> bool {
    if (f.lo - b.z).abs() > 0.1 || f.hi - f.lo > 64.0 + 0.1 {
        return false;
    }
    let a = area(&b.poly);
    let (blo, bhi) = bbox(&b.poly);
    let reach = 48.0 + a.sqrt();
    let (flo, fhi) = f.bounds;
    let inside = flo[0] > blo[0] - reach && fhi[0] < bhi[0] + reach && flo[1] > blo[1] - reach && fhi[1] < bhi[1] + reach;
    let touch = flo[0] < bhi[0] && fhi[0] > blo[0] && flo[1] < bhi[1] && fhi[1] > blo[1];
    inside && touch && crate::build::geom::overlap_area(&f.poly, &b.poly) >= 0.5 * a
}

/// Indices of `bases` from the lowest top up.
fn by_height(bases: &[Base]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..bases.len()).collect();
    v.sort_by(|a, b| bases[*a].z.total_cmp(&bases[*b].z));
    v
}

/// Whether block `id` standing on `f` lies on one of the tops other than its own.
fn on_a_top(f: &Foot, id: u64, bases: &[Base], by_z: &[usize]) -> bool {
    let from = by_z.partition_point(|k| bases[*k].z < f.lo - 0.1);
    by_z[from..].iter().take_while(|k| bases[**k].z <= f.lo + 0.1).any(|k| bases[*k].id != id && stands_on(f, &bases[*k]))
}

/// The most blocks looked at for a ring of walls while the window is open: finding one is slow, and a ring is
/// never this many pieces.
const RING_MOST: usize = 256;

/// A slab laid on the top `b` before: marked as one, and lying there.
fn sits_on(text: &str, b: &Base) -> bool {
    is_slab(text) && foot(text).is_some_and(|f| stands_on(&f, b))
}

/// What the chosen blocks would give, worked out on the map as it is.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The new blocks: text, the block under it (none inside a ring), its shape.
    pub made: Vec<(String, Option<u64>, usize)>,
    pub lines: Vec<(V3, V3)>,
    /// Blocks left out, and why.
    pub skipped: Vec<(u64, String)>,
    /// Slabs already lying on the chosen blocks.
    pub old: Vec<u64>,
    pub shapes: usize,
    /// The chosen blocks close a ring: its inside can be closed.
    pub ring: bool,
    pub bases: Vec<u64>,
}

/// Works out the slabs for the selected blocks. `ring`: the inside of the ring instead.
pub fn plan(world: &World, o: &Opts, ring: bool, mut fresh: impl FnMut() -> u64) -> Result<Plan, String> {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    let ids: Vec<u64> = world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect();
    if ids.is_empty() {
        return Err("Выберите блоки, которые надо накрыть".into());
    }
    let texts: Vec<(u64, &str)> = ids.iter().filter_map(|id| ed.doc.solid(*id).map(|t| (*id, t))).collect();
    let mut pl = Plan::default();
    let mut bases: Vec<Base> = Vec::new();
    for (id, t) in &texts {
        match base_of(*id, t) {
            Ok(b) => bases.push(b),
            Err(e) => pl.skipped.push((*id, e.to_string())),
        }
    }
    // a slab chosen along with the block it lies on is the old one, not a block to cover
    let old_sel: HashSet<u64> = {
        let by_z = by_height(&bases);
        texts.iter().filter(|(id, t)| is_slab(t) && foot(t).is_some_and(|f| on_a_top(&f, *id, &bases, &by_z))).map(|(id, _)| *id).collect()
    };
    bases.retain(|b| !old_sel.contains(&b.id));
    pl.skipped.retain(|(id, _)| !old_sel.contains(id));
    pl.old.extend(old_sel.iter().copied());
    let plain: Vec<(u64, &str)> = texts.iter().filter(|(id, _)| !old_sel.contains(id)).copied().collect();
    pl.ring = (3..=RING_MOST).contains(&plain.len()) && ring_pieces(&plain, o.h).is_ok();
    let custom = (!o.mat.trim().is_empty()).then(|| o.mat.trim().to_string());
    if ring {
        let ps = ring_pieces(&plain, o.h.clamp(1.0, 1024.0))?;
        let look = plain.iter().find_map(|(_, t)| look_side(t));
        let mat = custom.clone().or_else(|| look.as_ref().map(|kv| kv_get(kv, "material").to_string())).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
        for p in &ps {
            pl.lines.extend(piece_lines(p));
            let t = solid(p, &mat, look.as_deref(), &mut fresh).map_err(|e| format!("Плита внутри кольца не сложилась: {e}"))?;
            pl.made.push((t, None, 0));
        }
        pl.shapes = 1;
        pl.bases = plain.iter().map(|x| x.0).collect();
        return Ok(pl);
    }
    if bases.is_empty() {
        return Err(match pl.skipped.first() {
            Some((_, e)) => format!("Накрыть нечего: {e}"),
            None => "Выберите блоки, которые надо накрыть".into(),
        });
    }
    // slabs already on the chosen blocks, among the blocks round them
    if let Some(bs) = world.get_resource::<crate::brushes::Brushes>() {
        let chosen: HashSet<u64> = ids.iter().copied().collect();
        let by_z = by_height(&bases);
        let at_a_top = |z: f64| by_z.get(by_z.partition_point(|k| bases[*k].z < z - 0.1)).is_some_and(|k| bases[*k].z <= z + 0.1);
        for (id, i) in &bs.info {
            if !at_a_top(i.geo.lo[2]) || chosen.contains(id) || i.geo.disp || i.geo.tools {
                continue;
            }
            let Some(t) = ed.doc.solid(*id).filter(|t| is_slab(t)) else { continue };
            if foot(t).is_some_and(|f| on_a_top(&f, *id, &bases, &by_z)) {
                pl.old.push(*id);
            }
        }
    }
    pl.old.sort_unstable();
    let ps = pieces(&bases, o);
    let mut shapes: BTreeSet<usize> = BTreeSet::new();
    for p in &ps {
        let Some(bid) = p.base else { continue };
        let text = texts.iter().find(|x| x.0 == bid).map(|x| x.1).unwrap_or("");
        let look = look_side(text);
        let mat = custom.clone().or_else(|| look.as_ref().map(|kv| kv_get(kv, "material").to_string())).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
        match solid(p, &mat, look.as_deref(), &mut fresh) {
            Ok(t) => {
                pl.lines.extend(piece_lines(p));
                pl.made.push((t, Some(bid), p.shape));
                shapes.insert(p.shape);
            }
            Err(e) => pl.skipped.push((bid, e.to_string())),
        }
    }
    pl.shapes = shapes.len();
    pl.bases = bases.iter().map(|b| b.id).collect();
    if pl.made.is_empty() {
        return Err(match pl.skipped.first() {
            Some((_, e)) => format!("Накрыть не вышло: {e}"),
            None => "Накрыть не вышло".into(),
        });
    }
    Ok(pl)
}

/// A line about the plan for the window.
pub fn words(p: &Plan) -> String {
    let n = p.made.len();
    let mut s = if p.bases.is_empty() || p.made.iter().all(|m| m.1.is_none()) {
        format!("Внутри кольца ляжет плита: {}", crate::names::count(n, "кусок", "куска", "кусков"))
    } else if p.shapes == n {
        format!("Плит: {n}, по одной на блок")
    } else {
        format!("Плит: {n}; из них составных по форме: {}", p.shapes)
    };
    if !p.skipped.is_empty() {
        let why = p.skipped.first().map(|x| x.1.clone()).unwrap_or_default();
        s.push_str(&format!(". Пропущу {}: {why}", crate::names::count(p.skipped.len(), "блок", "блока", "блоков")));
    }
    s
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CoverReq {
    /// Opens the window.
    Open,
    /// What the selection would give with these settings (the saved ones where left out).
    Check {
        #[serde(default)]
        opts: Option<Opts>,
        #[serde(default)]
        ring: bool,
    },
    /// Lays the slabs; `replace` takes away the slabs already lying there.
    Make {
        #[serde(default)]
        opts: Option<Opts>,
        #[serde(default)]
        ring: bool,
        #[serde(default)]
        replace: bool,
    },
    /// The window's own material: a name, or none for the block's own.
    Material {
        #[serde(default)]
        name: Option<String>,
    },
}

/// The brush card and the command search ask for the window here: they have no hold of its state.
static ASK: AtomicBool = AtomicBool::new(false);

pub fn ask() {
    ASK.store(true, Ordering::Relaxed);
}

/// The window's settings and what they give, shared between the window and the system that works it out.
#[derive(Clone, Debug, Default)]
pub struct Form {
    pub opts: Opts,
    pub ring: bool,
    pub more: bool,
    /// What the selection gives: the line for the window, or why it cannot be done.
    pub check: Option<Result<String, String>>,
    pub old: usize,
    pub can_ring: bool,
}

pub static FORM: Mutex<Option<Form>> = Mutex::new(None);
static LINES: Mutex<Vec<(V3, V3)>> = Mutex::new(Vec::new());

fn form<R>(f: impl FnOnce(&mut Option<Form>) -> R) -> R {
    f(&mut FORM.lock().unwrap_or_else(|e| e.into_inner()))
}

fn saved(world: &World) -> Opts {
    world.get_resource::<crate::settings::Settings>().map(|s| s.cover.clone()).unwrap_or_default()
}

pub fn action(world: &mut World, r: CoverReq) -> crate::actions::ActionResult {
    match r {
        CoverReq::Open => {
            ask();
            Ok(json!({"ok": true}))
        }
        CoverReq::Check { opts, ring } => {
            let o = opts.unwrap_or_else(|| saved(world));
            Ok(match plan(world, &o, ring, counter()) {
                Ok(p) => report(&p),
                Err(e) => json!({"ok": false, "why": e}),
            })
        }
        CoverReq::Make { opts, ring, replace } => {
            let o = opts.unwrap_or_else(|| saved(world)).clamped();
            make(world, o, ring, replace)
        }
        CoverReq::Material { name } => {
            let name = name.unwrap_or_default();
            form(|f| {
                if let Some(f) = f.as_mut() {
                    f.opts.mat = name.clone();
                }
            });
            if let Some(mut s) = world.get_resource_mut::<crate::settings::Settings>() {
                s.cover.mat = name.clone();
            }
            Ok(json!({"material": name}))
        }
    }
}

fn counter() -> impl FnMut() -> u64 {
    let mut n = 0;
    move || {
        n += 1;
        n
    }
}

fn report(p: &Plan) -> Value {
    json!({"ok": true, "blocks": p.made.len(), "shapes": p.shapes, "old": p.old, "ring": p.ring, "skipped": p.skipped.iter().map(|(id, w)| json!({"id": id, "why": w})).collect::<Vec<_>>(), "text": words(p)})
}

fn make(world: &mut World, o: Opts, ring: bool, replace: bool) -> crate::actions::ActionResult {
    let mut p = plan(world, &o, ring, counter())?;
    if !p.old.is_empty() && !replace && !ring {
        return Err(format!("Сверху уже лежит плита ({}). Нажмите «Заменить» — старая уйдёт, ляжет новая", crate::names::count(p.old.len(), "блок", "блока", "блоков")));
    }
    {
        let mut ed = world.resource_mut::<Editor>();
        for m in p.made.iter_mut() {
            let id = ed.doc.alloc_id();
            m.0 = crate::reshape::with_new_ids(&m.0, id, || ed.doc.alloc_id());
        }
    }
    let mut mats: Vec<String> = p.made.iter().flat_map(|m| brushedit::side_kvs(&m.0)).map(|kv| kv_get(&kv, "material").to_string()).collect();
    mats.sort();
    mats.dedup();
    for m in mats {
        crate::brushes::ensure_material(world, &m);
    }
    let texts: Vec<String> = p.made.iter().map(|m| m.0.clone()).collect();
    let around: Vec<String> = {
        let ed = world.resource::<Editor>();
        p.bases.iter().filter_map(|id| ed.doc.solid(*id).map(str::to_string)).collect()
    };
    let laid = {
        let size = |m: &str| crate::brushes::tex_size(world, m);
        lay(&texts, &around, &size)
    };
    // owners and groups, shape by shape
    let (ent_kv, groups_taken, plain_bases) = {
        let ed = world.resource::<Editor>();
        let groups = world.get_resource::<crate::tools::Groups>();
        let taken: HashSet<u64> = p.bases.iter().copied().filter(|b| groups.is_some_and(|g| g.of.contains_key(b))).collect();
        let plain: HashSet<u64> = p
            .bases
            .iter()
            .copied()
            .filter(|b| match ed.doc.solid_owner(*b) {
                None => false,
                Some(o) if o.entity().is_none() => true,
                Some(o) => ed.doc.owner_kv(o).is_some_and(|kv| {
                    kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("classname") && v.eq_ignore_ascii_case("func_detail")) && !kv.iter().any(|(k, _)| k.to_ascii_lowercase().starts_with("rh_"))
                }),
            })
            .collect();
        (vec![("classname".to_string(), "func_detail".to_string())], taken, plain)
    };
    let mut shapes: Vec<usize> = p.made.iter().map(|m| m.2).collect();
    shapes.sort_unstable();
    shapes.dedup();
    let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    let mut groups: Vec<Vec<u64>> = Vec::new();
    let mut new_ids: Vec<u64> = Vec::new();
    for s in shapes {
        let of: Vec<usize> = (0..p.made.len()).filter(|i| p.made[*i].2 == s).collect();
        let under: Vec<u64> = if ring { p.bases.clone() } else { of.iter().filter_map(|i| p.made[*i].1).collect() };
        let in_world = {
            let ed = world.resource::<Editor>();
            under.iter().all(|b| ed.doc.solid_owner(*b).is_none_or(|o| o.entity().is_none()))
        };
        let owner = if in_world { SolidOwner::World } else { SolidOwner::New { id: world.resource_mut::<Editor>().doc.alloc_id(), kv: ent_kv.clone(), conn: String::new() } };
        let mut ids = Vec::new();
        for i in of {
            let t = if ring { laid[i].clone() } else { marked(&laid[i]) };
            let Some(id) = brushedit::key_id(&t) else { continue };
            solids.push((id, Some(t), owner.clone()));
            ids.push(id);
        }
        if !ring && !ids.is_empty() && under.iter().all(|b| plain_bases.contains(b) && !groups_taken.contains(b)) {
            let mut g = under.clone();
            g.extend(ids.iter().copied());
            groups.push(g);
        }
        new_ids.extend(ids);
    }
    if replace {
        let ed = world.resource::<Editor>();
        for id in &p.old {
            if let Some(o) = ed.doc.solid_owner(*id) {
                solids.push((*id, None, o.clone()));
            }
        }
    }
    let label = if ring { "Закрыть проём внутри" } else { "Накрыть сверху" };
    crate::editor::apply_mixed_groups(world, label, Vec::new(), solids, groups)?;
    form(|f| *f = None);
    if let Some(mut s) = world.get_resource_mut::<crate::settings::Settings>() {
        if s.cover != o {
            s.cover = o.clone();
        }
    }
    crate::brushes::select(world, new_ids.clone(), false, new_ids.first().copied(), None);
    let mut said = if ring { format!("Проём закрыт: {}", crate::names::count(new_ids.len(), "кусок", "куска", "кусков")) } else { format!("Накрыто: {}", crate::names::count(new_ids.len(), "плита", "плиты", "плит")) };
    if replace && !p.old.is_empty() {
        said.push_str(&format!(", старых убрано: {}", p.old.len()));
    }
    if !p.skipped.is_empty() {
        said.push_str(&format!(". Пропущено {}: {}", crate::names::count(p.skipped.len(), "блок", "блока", "блоков"), p.skipped[0].1));
    }
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(said.clone());
    crate::wlog!("накрыто сверху: {} блоков", new_ids.len());
    Ok(json!({"brushes": new_ids, "removed": if replace { p.old.clone() } else { Vec::new() }, "skipped": p.skipped.len(), "text": said}))
}

// ------------------------------------------------------------------------------------------ the window's work

/// Opens the window on request and keeps what it shows in step with the selection and its settings.
/// What a worked-out plan depends on: the selection, the map, the blocks' places, the window's settings.
#[derive(PartialEq)]
struct Inputs {
    sel: u64,
    rev: u64,
    blocks: u64,
    opts: Opts,
    ring: bool,
}

fn inputs(world: &World, f: &Form) -> Inputs {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Some(s) = world.get_resource::<crate::brushes::BrushSel>() {
        s.ids.iter().for_each(|id| id.hash(&mut h));
    }
    Inputs {
        sel: h.finish(),
        rev: world.get_resource::<Editor>().map_or(0, |e| e.revision),
        blocks: world.get_resource::<crate::brushes::Brushes>().map_or(0, |b| b.rev),
        opts: f.opts.clone(),
        ring: f.ring,
    }
}

/// Opens the window on request and keeps what it shows in step with the selection and its settings; works the plan
/// out again only when something it depends on changed.
fn refresh(world: &mut World, mut last: Local<Option<Inputs>>) {
    if ASK.swap(false, Ordering::Relaxed) {
        let opts = saved(world);
        form(|f| *f = Some(Form { opts, ..Default::default() }));
    }
    let Some(mut f) = form(|f| f.clone()) else {
        *last = None;
        let mut l = LINES.lock().unwrap_or_else(|e| e.into_inner());
        if !l.is_empty() {
            l.clear();
        }
        return;
    };
    let now = inputs(world, &f);
    if f.check.is_some() && last.as_ref() == Some(&now) {
        return;
    }
    *last = Some(now);
    let r = plan(world, &f.opts, f.ring, counter());
    match r {
        Ok(p) => {
            f.can_ring = p.ring;
            f.old = if f.ring { 0 } else { p.old.len() };
            f.check = Some(Ok(words(&p)));
            *LINES.lock().unwrap_or_else(|e| e.into_inner()) = p.lines;
        }
        Err(e) => {
            if f.ring {
                f.ring = false;
            }
            f.old = 0;
            f.check = Some(Err(e));
            LINES.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }
    form(|g| {
        if let Some(g) = g.as_mut() {
            g.check = f.check;
            g.old = f.old;
            g.can_ring = f.can_ring;
            if !f.can_ring {
                g.ring = false;
            }
        }
    });
}

fn draw(mut g: Gizmos) {
    let l = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if l.is_empty() {
        return;
    }
    let c = Color::srgb(1.0, 0.82, 0.2);
    let v = |p: V3| Vec3::from_array(crate::scene::to_bevy([p[0], p[1], p[2]]));
    for (a, b) in l.iter() {
        g.line(v(*a), v(*b), c);
    }
}

pub fn add(app: &mut App) {
    app.add_systems(Update, (refresh.after(crate::actions::run_actions), draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3, n: &mut u64) -> String {
        brushedit::box_solid(lo, hi, "BRICK/BRICKWALL001A", || {
            *n += 1;
            *n
        })
    }

    fn prism(pts: &[V2], z0: f64, z1: f64, n: &mut u64) -> String {
        let mut c: Vec<V3> = pts.iter().map(|p| [p[0], p[1], z0]).collect();
        c.extend(pts.iter().map(|p| [p[0], p[1], z1]));
        crate::reshape::solid_from_points(&c, "BRICK/BRICKWALL001A", || {
            *n += 1;
            *n
        })
        .unwrap()
    }

    fn bases(texts: &[String]) -> Vec<Base> {
        texts.iter().enumerate().map(|(i, t)| base_of(i as u64 + 1, t).unwrap()).collect()
    }

    fn opts(over: f64, top: Top) -> Opts {
        Opts { over, h: 8.0, top, rise: 8.0, mat: String::new() }
    }

    fn sound(ps: &[Piece]) -> Vec<String> {
        let mut n = 1000;
        ps.iter()
            .map(|p| {
                solid(p, "BRICK/BRICKWALL001A", None, &mut || {
                    n += 1;
                    n
                })
                .unwrap_or_else(|e| panic!("{e}: {:?}", p.corners))
            })
            .collect()
    }

    fn ccw(p: &[V2]) -> Vec<V2> {
        let mut p = p.to_vec();
        if area(&p) < 0.0 {
            p.reverse();
        }
        p
    }

    #[test]
    fn box_gets_its_overhang() {
        let mut n = 0;
        let t = boxed([0.0, 0.0, 0.0], [64.0, 16.0, 32.0], &mut n);
        let ps = pieces(&bases(&[t]), &opts(4.0, Top::Flat));
        assert_eq!(ps.len(), 1);
        let p = &ps[0];
        assert!((area(&p.plan) - 72.0 * 24.0).abs() < 1e-6);
        assert!(p.corners.iter().all(|c| c.iter().all(|x| x.fract() == 0.0)), "{:?}", p.corners);
        let lo = p.corners.iter().fold([f64::MAX; 3], |l, c| [l[0].min(c[0]), l[1].min(c[1]), l[2].min(c[2])]);
        let hi = p.corners.iter().fold([f64::MIN; 3], |l, c| [l[0].max(c[0]), l[1].max(c[1]), l[2].max(c[2])]);
        assert_eq!((lo, hi), ([-4.0, -4.0, 32.0], [68.0, 20.0, 40.0]));
        sound(&ps);
        // with no overhang the slab is the top exactly
        let mut n = 0;
        let t = boxed([0.0, 0.0, 0.0], [64.0, 16.0, 32.0], &mut n);
        let ps = pieces(&bases(&[t]), &opts(0.0, Top::Flat));
        assert!((area(&ps[0].plan) - 64.0 * 16.0).abs() < 1e-6);
    }

    #[test]
    fn pentagon_grows_on_every_side() {
        let mut n = 0;
        let pent = vec![[0.0, 0.0], [32.0, 0.0], [48.0, 16.0], [48.0, 48.0], [0.0, 48.0]];
        let t = prism(&pent, 0.0, 16.0, &mut n);
        let ps = pieces(&bases(&[t]), &opts(4.0, Top::Flat));
        let want = crate::build::handbuilt::grow(&pent, &[4.0; 5]);
        assert!((area(&ps[0].plan) - area(&want)).abs() < 1e-3, "{} {}", area(&ps[0].plan), area(&want));
        for top in Top::ALL {
            sound(&pieces(&bases(&[prism(&pent, 0.0, 16.0, &mut n)]), &opts(4.0, top)));
        }
    }

    /// A wall bent by 45° at the outer corner (0, 0): one part along -x, the other along 45°, `t` thick.
    fn bend(mitre: bool, n: &mut u64) -> (Vec<String>, Vec<V2>) {
        let t = 16.0;
        let r2 = std::f64::consts::SQRT_2;
        let d2 = [1.0 / r2, 1.0 / r2];
        let n2 = [-1.0 / r2, 1.0 / r2];
        let inner_corner = [t * (1.0 - r2), t];
        let far2 = mul2(d2, 48.0);
        let far2i = add2(far2, mul2(n2, t));
        let (a, b) = if mitre {
            // both cut on the bisector through the outer and the inner corner
            (vec![[-48.0, 0.0], [0.0, 0.0], inner_corner, [-48.0, t]], vec![[0.0, 0.0], far2, far2i, inner_corner])
        } else {
            // the first part runs square to the corner, the second butts its end against it
            (vec![[-48.0, 0.0], [0.0, 0.0], [0.0, t], [-48.0, t]], vec![[0.0, 0.0], far2, far2i, [0.0, t * r2]])
        };
        let (a, b) = (ccw(&a), ccw(&b));
        // the outline of both together
        let union = if mitre { ccw(&[[-48.0, 0.0], [0.0, 0.0], far2, far2i, inner_corner, [-48.0, t]]) } else { ccw(&[[-48.0, 0.0], [0.0, 0.0], far2, far2i, [0.0, t * r2], [0.0, t], [-48.0, t]]) };
        (vec![prism(&a, 0.0, 32.0, n), prism(&b, 0.0, 32.0, n)], union)
    }

    fn overlap(a: &[V2], b: &[V2]) -> f64 {
        crate::build::geom::overlap_area(&ccw(a), &ccw(b))
    }

    #[test]
    fn bent_wall_meets_without_gap_or_overlap() {
        for mitre in [true, false] {
            let mut n = 0;
            let (texts, union) = bend(mitre, &mut n);
            let bs = bases(&texts);
            for top in Top::ALL {
                let ps = pieces(&bs, &opts(4.0, top));
                assert_eq!(ps.len(), 2);
                assert_eq!(ps[0].shape, ps[1].shape, "one shape");
                let a = overlap(&ps[0].plan, &ps[1].plan);
                assert!(a < 1e-3, "mitre {mitre}: overlap {a}");
                let grown = crate::build::handbuilt::grow(&union, &vec![4.0; union.len()]);
                let sum = area(&ps[0].plan) + area(&ps[1].plan);
                assert!((sum - area(&grown)).abs() < 1e-2, "mitre {mitre}: {sum} vs {}", area(&grown));
                // the grown outer corner is a corner of both
                let r2 = std::f64::consts::SQRT_2;
                let corner = [4.0 * (r2 - 1.0), -4.0];
                for p in &ps {
                    assert!(p.plan.iter().any(|q| len2(sub2(*q, corner)) < 1e-3), "mitre {mitre}: {:?}", p.plan);
                }
                let made = sound(&ps);
                let v: f64 = made.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
                assert!(v > 0.0);
            }
        }
    }

    #[test]
    fn mitred_ridges_meet_on_the_joint() {
        let mut n = 0;
        let (texts, _) = bend(true, &mut n);
        let ps = pieces(&bases(&texts), &opts(4.0, Top::Gable));
        let top = |p: &Piece| p.corners.iter().fold(f64::MIN, |m, c| m.max(c[2]));
        assert!((top(&ps[0]) - 48.0).abs() < 1e-3 && (top(&ps[1]) - 48.0).abs() < 1e-3);
        let ridge = |p: &Piece| p.corners.iter().filter(|c| (c[2] - 48.0).abs() < 1e-3).map(|c| [c[0], c[1]]).collect::<Vec<_>>();
        let (a, b) = (ridge(&ps[0]), ridge(&ps[1]));
        assert!(a.iter().any(|p| b.iter().any(|q| len2(sub2(*p, *q)) < 1e-3)), "{a:?} {b:?}");
    }

    #[test]
    fn separate_blocks_get_one_slab_each() {
        let mut n = 0;
        let texts: Vec<String> = (0..4).map(|i| boxed([i as f64 * 64.0, 0.0, 0.0], [i as f64 * 64.0 + 32.0, 16.0, 32.0], &mut n)).collect();
        let ps = pieces(&bases(&texts), &opts(4.0, Top::Gable));
        assert_eq!(ps.len(), 4);
        let shapes: HashSet<usize> = ps.iter().map(|p| p.shape).collect();
        assert_eq!(shapes.len(), 4);
        for p in &ps {
            assert!((area(&p.plan) - 40.0 * 24.0).abs() < 1e-6);
        }
        sound(&ps);
    }

    #[test]
    fn turned_block_works() {
        let mut n = 0;
        let (s, c) = 30f64.to_radians().sin_cos();
        let pts: Vec<V2> = [[0.0, 0.0], [64.0, 0.0], [64.0, 16.0], [0.0, 16.0]].iter().map(|p| [p[0] * c - p[1] * s + 100.0, p[0] * s + p[1] * c + 50.0]).collect();
        let t = prism(&pts, 0.0, 32.0, &mut n);
        for top in Top::ALL {
            let ps = pieces(&bases(std::slice::from_ref(&t)), &opts(4.0, top));
            assert!((area(&ps[0].plan) - 72.0 * 24.0).abs() < 0.1, "{}", area(&ps[0].plan));
            sound(&ps);
        }
    }

    #[test]
    fn needs_a_level_top() {
        let mut n = 0;
        let wedge = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [64.0, 64.0, 0.0], [0.0, 64.0, 0.0], [0.0, 0.0, 32.0], [0.0, 64.0, 32.0]], "BRICK/BRICKWALL001A", || {
            n += 1;
            n
        })
        .unwrap();
        assert_eq!(base_of(1, &wedge).unwrap_err(), "у блока нет ровного верха");
        assert!(base_of(1, &boxed([0.0; 3], [8.0; 3], &mut n)).is_ok());
    }

    #[test]
    fn a_slab_laid_before_is_seen() {
        let mut n = 0;
        let t = boxed([0.0, 0.0, 0.0], [64.0, 16.0, 32.0], &mut n);
        let b = base_of(1, &t).unwrap();
        let made = sound(&pieces(std::slice::from_ref(&b), &opts(4.0, Top::Bevel)));
        assert!(sits_on(&marked(&made[0]), &b));
        // the same shape not laid here is someone's block
        assert!(!sits_on(&made[0], &b));
        // a block standing beside it, or a tall one on it, is not a slab even when marked
        assert!(!sits_on(&marked(&boxed([64.0, 0.0, 32.0], [128.0, 16.0, 40.0], &mut n)), &b));
        assert!(!sits_on(&marked(&boxed([0.0, 0.0, 32.0], [64.0, 16.0, 200.0], &mut n)), &b));
        assert!(!sits_on(&t, &b));
    }

    #[test]
    fn the_mark_keeps_through_the_map_file_and_edits() {
        let mut n = 0;
        let t = marked(&boxed([0.0, 0.0, 32.0], [64.0, 16.0, 40.0], &mut n));
        assert!(is_slab(&t) && !is_slab(&boxed([0.0; 3], [8.0; 3], &mut n)));
        assert_eq!(t.matches(KEY).count(), 1, "{t}");
        assert_eq!(brushedit::key_id(&t), Some(1));
        assert!(brushedit::parse(&t).is_some_and(|s| s.sides.len() == 6), "the map reader takes it");
        // moved, given new ids, retextured: still a slab
        let moved = brushedit::transform(&t, &brushedit::Rigid::translate([64.0, 0.0, 0.0]));
        let copy = crate::reshape::with_new_ids(&moved, 500, || 600);
        assert!(is_slab(&moved) && is_slab(&copy) && is_slab(&brushedit::set_side(&copy, 0, &[("material", "X/Y".into())])));
        // written into the map and read back
        let vmf = format!("world\r\n{{\r\n\t\"id\" \"9000\"\r\n\t\"classname\" \"worldspawn\"\r\n{}}}\r\n", t.replace('\n', "\r\n"));
        let doc = crate::doc::Doc::from_text("t.vmf".into(), vmf).unwrap();
        let again = crate::doc::Doc::from_text("t.vmf".into(), doc.render()).unwrap();
        assert!(again.solid(1).is_some_and(is_slab));
        assert!(source_vmf::prelude::VmfFile::parse(&again.render()).is_ok_and(|v| v.world.solids.len() == 1));
    }

    fn map_world(solids: &[String], sel: &[u64]) -> World {
        let body: String = solids.concat();
        let vmf = format!("world\n{{\n\t\"id\" \"9000\"\n\t\"classname\" \"worldspawn\"\n{body}}}\n");
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc: crate::doc::Doc::from_text("t.vmf".into(), vmf).unwrap(),
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        let mut s = crate::brushes::BrushSel::default();
        s.ids.extend(sel.iter().copied());
        w.insert_resource(s);
        w
    }

    #[test]
    fn a_block_stood_on_a_block_is_never_taken_for_a_slab() {
        let mut n = 0;
        let base = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], &mut n);
        let mut n = 100;
        let top = boxed([0.0, 0.0, 64.0], [64.0, 64.0, 96.0], &mut n);
        let o = opts(0.0, Top::Flat);
        // the lower one chosen, or both: nothing to take away, both are blocks to cover
        let p = plan(&map_world(&[base.clone(), top.clone()], &[1]), &o, false, counter()).unwrap();
        assert!(p.old.is_empty() && p.bases == vec![1]);
        let p = plan(&map_world(&[base.clone(), top.clone()], &[1, 101]), &o, false, counter()).unwrap();
        assert!(p.old.is_empty(), "{:?}", p.old);
        assert_eq!(p.bases, vec![1, 101]);
        // a slab laid there before is seen as one when chosen with its block
        let slab = marked(&top);
        let p = plan(&map_world(&[base.clone(), slab], &[1, 101]), &o, false, counter()).unwrap();
        assert_eq!((p.old.clone(), p.bases.clone()), (vec![101], vec![1]));
    }

    /// Two walls 16 and 32 thick meeting in a mitre at a turn of 30°, outer corner at the origin, tops at 32.
    fn uneven_bend(n: &mut u64) -> (Vec<String>, V2, V2) {
        let (s, c) = 30f64.to_radians().sin_cos();
        let d2 = [c, s];
        let n2 = [-s, c];
        // the inner corner: on y = 16 and on the second wall's inner side, 32 in from its outer one
        let k = (16.0 - 32.0 * n2[1]) / d2[1];
        let inner = [32.0 * n2[0] + k * d2[0], 16.0];
        let far = mul2(d2, 96.0);
        let a = ccw(&[[-96.0, 0.0], [0.0, 0.0], inner, [-96.0, 16.0]]);
        let b = ccw(&[[0.0, 0.0], far, add2(far, mul2(n2, 32.0)), inner]);
        (vec![prism(&a, 0.0, 32.0, n), prism(&b, 0.0, 32.0, n)], [0.0, 0.0], inner)
    }

    /// Height of the top of a piece over plan point `p`.
    fn roof_at(pc: &Piece, p: V2) -> f64 {
        pc.planes.iter().filter(|(n, _)| n[2] > 1e-6).map(|(n, d)| (d - n[0] * p[0] - n[1] * p[1]) / n[2]).fold(f64::MAX, f64::min)
    }

    #[test]
    fn ridges_of_walls_of_two_widths_meet_without_a_step() {
        let mut n = 0;
        let (texts, outer, inner) = uneven_bend(&mut n);
        for over in [0.0, 4.0] {
            let ps = pieces(&bases(&texts), &Opts { over, h: 8.0, top: Top::Gable, rise: 8.0, mat: String::new() });
            assert_eq!(ps.len(), 2);
            assert_eq!(ps[0].shape, ps[1].shape);
            sound(&ps);
            // along the joint, from the grown outer corner to the grown inner one, both slabs stand at one height
            let ends: Vec<V2> = ps[0].plan.iter().copied().filter(|p| ps[1].plan.iter().any(|q| len2(sub2(*p, *q)) < 1e-3)).collect();
            assert_eq!(ends.len(), 2, "{:?} {:?}", ps[0].plan, ps[1].plan);
            let (m0, m1) = if len2(sub2(ends[0], outer)) < len2(sub2(ends[1], outer)) { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
            assert!(len2(sub2(m1, inner)) < over * 3.0 + 1e-3);
            let mid = mul2(add2(m0, m1), 0.5);
            for t in [0.0, 0.1, 0.25, 0.4, 0.5, 0.6, 0.75, 0.9, 1.0] {
                let p = add2(m0, mul2(sub2(m1, m0), t));
                let (a, b) = (roof_at(&ps[0], p), roof_at(&ps[1], p));
                assert!((a - b).abs() < 1e-3, "over {over}, at {t}: {a} and {b}");
            }
            assert!((roof_at(&ps[0], mid) - 48.0).abs() < 1e-3 && (roof_at(&ps[1], mid) - 48.0).abs() < 1e-3, "both rise the full 8 in the middle");
        }
    }

    #[test]
    fn a_thousand_blocks_apart_are_worked_out_quickly() {
        let mut n = 0;
        let texts: Vec<String> = (0..1000).map(|i| {
            let (x, y) = ((i % 40) as f64 * 48.0, (i / 40) as f64 * 48.0);
            boxed([x, y, 0.0], [x + 32.0, y + 16.0, 32.0], &mut n)
        }).collect();
        let bs = bases(&texts);
        let near = neighbours(&bs);
        assert!(near.iter().all(|v| v.is_empty()), "none touch");
        let at = std::time::Instant::now();
        let ps = pieces(&bs, &opts(4.0, Top::Gable));
        assert_eq!(ps.len(), 1000);
        assert!(at.elapsed().as_secs_f64() < 2.0, "{:?}", at.elapsed());
        // touching ones are still found
        let row: Vec<String> = (0..3).map(|i| boxed([i as f64 * 32.0, 0.0, 0.0], [i as f64 * 32.0 + 32.0, 16.0, 32.0], &mut n)).collect();
        let near = neighbours(&bases(&row));
        assert_eq!(near, vec![vec![1], vec![0, 2], vec![1]]);
    }

    #[test]
    fn texture_runs_on_over_the_parts() {
        let mut n = 0;
        let (texts, _) = bend(true, &mut n);
        let made = sound(&pieces(&bases(&texts), &opts(4.0, Top::Flat)));
        let laid = lay(&made, &texts, &|_| (512, 512));
        assert_eq!(laid.len(), 2);
        for t in &laid {
            assert!(crate::freecut::fault(t).is_none());
        }
    }

    #[test]
    fn ring_inside_is_closed() {
        let mut n = 0;
        // four walls round a 128 square room, 16 thick
        let walls = [
            boxed([-16.0, -16.0, 0.0], [144.0, 0.0, 64.0], &mut n),
            boxed([-16.0, 128.0, 0.0], [144.0, 144.0, 64.0], &mut n),
            boxed([-16.0, 0.0, 0.0], [0.0, 128.0, 64.0], &mut n),
            boxed([128.0, 0.0, 0.0], [144.0, 128.0, 64.0], &mut n),
        ];
        let texts: Vec<(u64, &str)> = walls.iter().enumerate().map(|(i, t)| (i as u64 + 1, t.as_str())).collect();
        let ps = ring_pieces(&texts, 8.0).unwrap();
        let a: f64 = ps.iter().map(|p| area(&p.plan)).sum();
        assert!(a > 120.0 * 120.0 && a <= 128.0 * 128.0 + 1e-6, "{a}");
        assert!(ps.iter().all(|p| p.corners.iter().all(|c| c[2] == 56.0 || c[2] == 64.0)));
        sound(&ps);
        // two walls are no ring
        assert!(ring_pieces(&texts[..2], 8.0).is_err());
    }
}
