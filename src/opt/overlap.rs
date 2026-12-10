//! «Блоки друг в друге»: blocks that go into one another. A block wholly inside another is not seen and holds
//! nothing up, so it can go; of two blocks standing one in one, one is spare; a block that goes partly into
//! another is trimmed to the other's surface, so the hidden part is gone and the outside stays as it was.
//!
//! Only world blocks and func_detail are looked at, and only blocks whose every side is drawn opaque or
//! nodraw: glass, water, grates, tool blocks, ground and every other brush entity (doors, triggers, areaportals)
//! are left alone and hide nothing. A block that cuts or hides another must be closed: opaque all round, or
//! with its nodraw sides lying against other opaque blocks, else the player could look into it.
//!
//! The hull of the map stays sealed: world blocks give way only to world blocks, so the union of the world is
//! the same before and after; func_detail never seals. A world block inside func_detail stays.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::brush::{self, V3};
use crate::brushedit;
use crate::doc::Doc;
use crate::editor::{self, Editor};
use crate::ui::theme;

use super::hidden::{Look, NODRAW};

/// A point this close to a plane lies on it, units.
const EPS: f64 = 0.01;
/// Two blocks whose common part is thinner than this only touch, units.
const DEPTH: f64 = 0.1;
/// What is left of a polygon smaller than this is rounding, square units.
const SLIVER: f64 = 0.05;
/// A trim that makes more pieces than this of one block is not worth it: the buried sides go nodraw instead.
pub const MAX_PIECES: usize = 3;
/// Stand-in ids of pieces and sides until the document gives real ones.
const TEMP: u64 = 3_000_000_000;

pub const LABEL_ONE: &str = "Убрать блок из блока";
pub const LABEL_ALL: &str = "Убрать блоки друг из друга";

// ------------------------------------------------------------------------------------------ geometry

type Pl = (V3, f64);

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    [a[0] / l, a[1] / l, a[2] / l]
}

pub fn area(poly: &[V3]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut s = [0.0; 3];
    for i in 1..poly.len() - 1 {
        let c = cross(sub(poly[i], poly[0]), sub(poly[i + 1], poly[0]));
        s = [s[0] + c[0], s[1] + c[1], s[2] + c[2]];
    }
    dot(s, s).sqrt() * 0.5
}

/// The part of `poly` where n·x <= d (`below`) or n·x >= d.
fn clip(poly: &[V3], n: V3, d: f64, below: bool) -> Vec<V3> {
    let s = if below { 1.0 } else { -1.0 };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let da = s * (dot(n, a) - d);
        let db = s * (dot(n, b) - d);
        if da <= 0.0 {
            out.push(a);
        }
        if (da < 0.0 && db > 0.0) || (da > 0.0 && db < 0.0) {
            let t = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]);
        }
    }
    out
}

/// A big square on the plane, wound counter-clockwise seen from the outside.
fn winding(n: V3, d: f64) -> Vec<V3> {
    let up = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let r = norm(cross(up, n));
    let u = cross(n, r);
    let c = [n[0] * d, n[1] * d, n[2] * d];
    let s = 131072.0;
    let at = |a: f64, b: f64| [c[0] + r[0] * a + u[0] * b, c[1] + r[1] * a + u[1] * b, c[2] + r[2] * a + u[2] * b];
    vec![at(-s, -s), at(s, -s), at(s, s), at(-s, s)]
}

/// The faces of the convex block bounded by `planes` (outward normals): (index into planes, polygon).
fn faces_of(planes: &[Pl]) -> Vec<(usize, Vec<V3>)> {
    let mut out = Vec::new();
    for (i, (n, d)) in planes.iter().enumerate() {
        let mut poly = winding(*n, *d);
        for (j, (m, e)) in planes.iter().enumerate() {
            if i == j {
                continue;
            }
            if dot(*n, *m) > 1.0 - 1e-9 && (d - e).abs() < 1e-6 {
                // the same plane twice: the first one makes the face
                if j < i {
                    poly.clear();
                    break;
                }
                continue;
            }
            poly = clip(&poly, *m, *e, true);
            if poly.len() < 3 {
                break;
            }
        }
        if poly.len() >= 3 && area(&poly) > 1e-6 {
            out.push((i, poly));
        }
    }
    out
}

fn volume_of(faces: &[(usize, Vec<V3>)]) -> f64 {
    let mut v = 0.0;
    for (_, p) in faces {
        for i in 1..p.len().saturating_sub(1) {
            v += dot(p[0], cross(p[i], p[i + 1]));
        }
    }
    (v / 6.0).abs()
}

fn bounds(points: impl Iterator<Item = V3>) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

/// A brush as planes and faces.
#[derive(Clone, Debug)]
pub struct Convex {
    pub planes: Vec<Pl>,
    /// Per plane: which side of the brush text it is.
    pub side: Vec<usize>,
    pub faces: Vec<(usize, Vec<V3>)>,
    pub lo: V3,
    pub hi: V3,
    pub vol: f64,
}

impl Convex {
    pub fn of_planes(planes: Vec<Pl>, side: Vec<usize>) -> Option<Convex> {
        let faces = faces_of(&planes);
        if faces.len() < 4 {
            return None;
        }
        let (lo, hi) = bounds(faces.iter().flat_map(|f| f.1.iter().copied()));
        let vol = volume_of(&faces);
        Some(Convex { planes, side, faces, lo, hi, vol })
    }

    pub fn of_text(text: &str) -> Option<Convex> {
        let mut planes = Vec::new();
        let mut side = Vec::new();
        for (i, kv) in brushedit::side_kvs(text).iter().enumerate() {
            let Some(p) = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("plane")).and_then(|(_, v)| brush::parse_plane(v)) else { continue };
            planes.push((p.0.n, p.0.d));
            side.push(i);
        }
        Convex::of_planes(planes, side)
    }

    fn corners(&self) -> impl Iterator<Item = V3> + '_ {
        self.faces.iter().flat_map(|f| f.1.iter().copied())
    }

    /// Every corner of `o` is inside this block or on its surface.
    pub fn holds(&self, o: &Convex) -> bool {
        o.corners().all(|p| self.planes.iter().all(|(n, d)| dot(*n, p) - d <= EPS))
    }

    fn boxes_meet(&self, o: &Convex) -> bool {
        (0..3).all(|k| self.lo[k] < o.hi[k] - DEPTH && o.lo[k] < self.hi[k] - DEPTH)
    }

    /// The part the two have in common, when it is a real volume and not only a touch.
    pub fn common(&self, o: &Convex) -> Option<Convex> {
        if !self.boxes_meet(o) {
            return None;
        }
        let mut planes = self.planes.clone();
        planes.extend(o.planes.iter().copied());
        let side = vec![usize::MAX; planes.len()];
        let c = Convex::of_planes(planes, side)?;
        (c.depth() >= DEPTH && c.vol > 0.01).then_some(c)
    }

    /// How thick the block is at its thinnest: the least, over its faces, of the farthest corner behind it.
    pub fn depth(&self) -> f64 {
        self.faces.iter().map(|(i, _)| self.corners().map(|p| self.planes[*i].1 - dot(self.planes[*i].0, p)).fold(0.0, f64::max)).fold(f64::INFINITY, f64::min)
    }
}

/// `poly` (on a plane facing `fn_`) without the part inside `c`; the whole of it when `c` lies behind it on
/// its own plane, since the face then looks out of `c`.
fn minus(poly: &[V3], fn_: V3, c: &Convex) -> Vec<Vec<V3>> {
    let p0 = poly[0];
    for (n, d) in &c.planes {
        if dot(*n, fn_) > 1.0 - 1e-6 && (dot(*n, p0) - d).abs() < EPS {
            return vec![poly.to_vec()];
        }
    }
    let mut out = Vec::new();
    let mut inside = poly.to_vec();
    for (n, d) in &c.planes {
        // a cover a hair bigger than it is: float noise only, a real gap keeps the face
        let d = d + 0.001;
        let outside = clip(&inside, *n, d, false);
        if area(&outside) > SLIVER {
            out.push(outside);
        }
        inside = clip(&inside, *n, d, true);
        if area(&inside) <= SLIVER {
            return vec![poly.to_vec()];
        }
    }
    out
}

/// What of `poly` the blocks `covers` leave open.
fn open_part(poly: &[V3], n: V3, covers: &[&Convex]) -> Vec<Vec<V3>> {
    let mut left = vec![poly.to_vec()];
    for c in covers {
        if left.is_empty() {
            break;
        }
        let (lo, hi) = bounds(left.iter().flatten().copied());
        if (0..3).any(|k| c.lo[k] > hi[k] + EPS || lo[k] > c.hi[k] + EPS) {
            continue;
        }
        left = left.iter().flat_map(|p| minus(p, n, c)).collect();
    }
    left
}

// ------------------------------------------------------------------------------------------ the search

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub enum Role {
    World,
    Detail,
}

pub struct BlockIn {
    pub id: u64,
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Hash, PartialOrd, Ord)]
pub enum What {
    /// The block is wholly inside another.
    Inside,
    /// Two blocks stand one in one.
    Twin,
    /// The block goes partly into another.
    Into,
    /// Sides of a func_detail block that other blocks cover all over.
    Covered,
}

impl What {
    pub const ALL: [What; 4] = [What::Into, What::Inside, What::Twin, What::Covered];

    pub fn code(self) -> &'static str {
        match self {
            What::Inside => "inside",
            What::Twin => "twin",
            What::Into => "into",
            What::Covered => "covered",
        }
    }

    pub fn from_code(s: &str) -> Option<What> {
        What::ALL.into_iter().find(|w| w.code() == s)
    }

    pub fn title(self) -> &'static str {
        match self {
            What::Into => "Блок входит в другой блок",
            What::Inside => "Блок целиком внутри другого",
            What::Twin => "Два одинаковых блока на одном месте",
            What::Covered => "Сторона закрыта другим блоком",
        }
    }

    /// What it means and what fixing it gives, in a line for a newcomer.
    pub fn about(self) -> &'static str {
        match self {
            What::Into => {
                "Часть блока спрятана внутри соседнего. Её не видно, но редактор её рисует, а игра хранит лишние стороны. Обрезка убирает спрятанную часть: снаружи всё останется как было, ходить можно так же."
            }
            What::Inside => "Блок закрыт другим со всех сторон: его не видно и он ничего не держит. Его можно убрать — в игре ничего не изменится, на карте станет на блок меньше.",
            What::Twin => "Два блока стоят точно один в другом. Второй лишний: его стороны спорят с первыми и мерцают в редакторе. Один убирается, вид и проход остаются.",
            What::Covered => {
                "Сторона детали целиком прижата к другому блоку или спрятана в нём — её не видно ни откуда. Сборка убирает многие такие стороны сама, но не все. Закрасить «пустотой» — игра не будет её рисовать, вид не изменится."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// The block goes.
    Remove,
    /// The block is replaced by these pieces (the first keeps its id).
    Trim(Vec<String>),
    /// These sides of the block, buried in the other, go nodraw: cheaper than cutting it to many pieces.
    Nodraw(Vec<usize>),
    /// Nothing can be done safely, and why.
    Keep(&'static str),
}

#[derive(Clone, Debug)]
pub struct Found {
    pub what: What,
    /// The block the fix changes.
    pub block: u64,
    /// The block it goes into.
    pub other: u64,
    pub fix: Fix,
    /// Box round the common part.
    pub lo: V3,
    pub hi: V3,
    /// The common volume, cubic units.
    pub vol: f64,
    /// How many pieces a trim would cut the block into, when that was weighed.
    pub pieces: usize,
}

impl Found {
    pub fn fixable(&self) -> bool {
        !matches!(self.fix, Fix::Keep(_))
    }
}

#[derive(Default, Debug, Clone, Serialize)]
pub struct Left {
    /// Pairs where one of the two is glass, water, a tool block or ground: it hides nothing, nothing is done.
    pub see_through: usize,
    /// A world block in func_detail: the world closes the map off from the void, detail does not.
    pub world_in_detail: usize,
}

#[derive(Default)]
pub struct Scan {
    pub found: Vec<Found>,
    pub left: Left,
}

pub struct Blk {
    pub id: u64,
    pub role: Role,
    pub text: String,
    pub cv: Convex,
    /// Every side is drawn opaque or nodraw: the block may be changed.
    pub usable: bool,
    /// Opaque all round, or its nodraw sides lie against opaque blocks: nothing inside it can be seen.
    pub closed: bool,
}

/// The blocks of the search, with the look of their sides; `None` for one that is not a block (ground, broken).
pub fn blocks(input: &[BlockIn], look: &dyn Fn(&str) -> Look) -> (Vec<Blk>, usize) {
    let mut out = Vec::with_capacity(input.len());
    let mut nodraw_sides: Vec<Vec<usize>> = Vec::new();
    let mut ground = 0;
    for b in input {
        if brushedit::has_disp(&b.text) {
            ground += 1;
            continue;
        }
        let Some(cv) = Convex::of_text(&b.text) else { continue };
        let looks: Vec<Look> = brushedit::side_kvs(&b.text)
            .iter()
            .map(|kv| look(&kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| v.to_ascii_lowercase()).unwrap_or_default()))
            .collect();
        let usable = looks.iter().all(|l| *l != Look::Other) && looks.iter().any(|l| *l == Look::Solid);
        let nd: Vec<usize> = looks.iter().enumerate().filter(|(_, l)| **l == Look::Nodraw).map(|(i, _)| i).collect();
        out.push(Blk { id: b.id, role: b.role, text: b.text.clone(), cv, usable, closed: usable && nd.is_empty() });
        nodraw_sides.push(nd);
    }
    // a nodraw side is a window into the block unless opaque blocks lie over all of it
    let opaque: Vec<usize> = (0..out.len()).filter(|i| out[*i].closed).collect();
    for i in 0..out.len() {
        if !out[i].usable || nodraw_sides[i].is_empty() {
            continue;
        }
        let covers: Vec<&Convex> = opaque.iter().filter(|j| **j != i).map(|j| &out[*j].cv).collect();
        let cv = &out[i].cv;
        let shut = nodraw_sides[i].iter().all(|s| {
            let Some(k) = cv.side.iter().position(|x| x == s) else { return true };
            let Some((_, poly)) = cv.faces.iter().find(|(p, _)| *p == k) else { return true };
            let near: Vec<&Convex> = covers.iter().copied().filter(|c| (0..3).all(|a| c.lo[a] <= cv.hi[a] + EPS && cv.lo[a] <= c.hi[a] + EPS)).collect();
            open_part(poly, cv.planes[k].0, &near).iter().all(|p| area(p) <= SLIVER)
        });
        out[i].closed = shut;
    }
    (out, ground)
}

/// Sides of `cut` (indices into its text) whose face lies wholly inside `by` or against it from outside.
fn buried_sides(cut: &Blk, by: &Blk, look: &dyn Fn(&str) -> Look) -> Vec<usize> {
    let kvs = brushedit::side_kvs(&cut.text);
    let mut out = Vec::new();
    for (k, poly) in &cut.cv.faces {
        let n = cut.cv.planes[*k].0;
        let s = cut.cv.side[*k];
        let mat = kvs.get(s).and_then(|kv| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case("material")).map(|(_, v)| v.to_ascii_lowercase())).unwrap_or_default();
        if look(&mat) != Look::Solid {
            continue;
        }
        if open_part(poly, n, &[&by.cv]).is_empty() {
            out.push(s);
        }
    }
    out
}

fn plane_key(n: V3, d: f64) -> [i64; 4] {
    let q = |v: f64| (v * 1000.0).round() as i64;
    [q(n[0]), q(n[1]), q(n[2]), q(d)]
}

/// The pieces of `cut` outside `by`, every side made by the cut nodraw (it lies on `by` or on a
/// neighbouring piece, so it is never seen). Err with the reason when it cannot be done cleanly.
pub fn trim_pieces(cut: &Blk, by: &Blk, fresh: &mut dyn FnMut() -> u64) -> Result<Vec<String>, &'static str> {
    let raw = match crate::join::trim(&cut.text, &by.text, fresh) {
        Ok(Some(p)) => p,
        Ok(None) => return Err("блоки только касаются"),
        Err(_) => return Err("обрезка не сходится"),
    };
    let (pieces, thin, _) = crate::join::tidy(raw, fresh);
    if thin > 0 {
        return Err("остался бы кусок тоньше единицы");
    }
    let own: Vec<[i64; 4]> = cut.cv.planes.iter().map(|(n, d)| plane_key(*n, *d)).collect();
    let mut out = Vec::with_capacity(pieces.len());
    let mut vol = 0.0;
    for p in pieces {
        let Some(pc) = Convex::of_text(&p) else { return Err("кусок вышел не блоком") };
        // every side must make a face: a side without one is a broken brush for vbsp
        if pc.faces.len() != pc.planes.len() {
            return Err("кусок вышел не блоком");
        }
        if pc.common(&by.cv).is_some_and(|c| c.vol > 1.0) {
            return Err("кусок остался внутри другого блока");
        }
        vol += pc.vol;
        let mut t = p.clone();
        for (k, (n, d)) in pc.planes.iter().enumerate() {
            if !own.contains(&plane_key(*n, *d)) {
                t = brushedit::set_side(&t, pc.side[k], &[("material", NODRAW.to_string())]);
            }
        }
        out.push(t);
    }
    let kept = cut.cv.vol - cut.cv.common(&by.cv).map_or(0.0, |c| c.vol);
    if (vol - kept).abs() > 1.0_f64.max(cut.cv.vol * 1e-5) {
        return Err("куски не складываются в прежний блок");
    }
    Ok(out)
}

/// Whether `cut` may give way to `by`, and if not, why.
fn may_cut(cut: &Blk, by: &Blk) -> Result<(), &'static str> {
    if !cut.usable || !by.usable {
        return Err("сквозь один из блоков видно");
    }
    if !by.closed {
        return Err("у другого блока открытая сторона");
    }
    if cut.role == Role::World && by.role == Role::Detail {
        return Err("стена карты внутри детали: она закрывает карту от пустоты");
    }
    Ok(())
}

/// What to do with one pair that overlaps.
pub fn weigh(a: &Blk, b: &Blk, common: &Convex, look: &dyn Fn(&str) -> Look, max: usize, fresh: &mut dyn FnMut() -> u64) -> Option<Found> {
    let (lo, hi, vol) = (common.lo, common.hi, common.vol);
    let found = |what, block: &Blk, other: &Blk, fix, pieces| Found { what, block: block.id, other: other.id, fix, lo, hi, vol, pieces };
    let a_in_b = b.cv.holds(&a.cv);
    let b_in_a = a.cv.holds(&b.cv);
    if a_in_b && b_in_a {
        // the spare one is the detail one, else the later one; it must have no look of its own the other lacks
        let (go, stay) = if a.role == Role::Detail && b.role == Role::World { (a, b) } else if b.role == Role::Detail && a.role == Role::World { (b, a) } else if a.id > b.id { (a, b) } else { (b, a) };
        if !go.usable || !stay.usable {
            return None;
        }
        let fix = if same_look(go, stay) { Fix::Remove } else { Fix::Keep("у блоков разные материалы — какой из них виден в игре, решает сборка; уберите лишний сами") };
        return Some(found(What::Twin, go, stay, fix, 0));
    }
    if a_in_b || b_in_a {
        let (inner, outer) = if a_in_b { (a, b) } else { (b, a) };
        if !inner.usable || !outer.usable {
            return None;
        }
        let fix = match may_cut(inner, outer) {
            Ok(()) => Fix::Remove,
            Err(why) => Fix::Keep(why),
        };
        return Some(found(What::Inside, inner, outer, fix, 0));
    }
    if !a.usable || !b.usable {
        return None;
    }
    let mut best: Option<(&Blk, &Blk, Vec<String>)> = None;
    let mut why: &'static str = "";
    for (cut, by) in [(b, a), (a, b)] {
        if let Err(w) = may_cut(cut, by) {
            why = w;
            continue;
        }
        match trim_pieces(cut, by, fresh) {
            Ok(p) => {
                // fewer pieces first; at a tie the smaller block gives way
                let better = best.as_ref().is_none_or(|(c, _, q)| p.len() < q.len() || (p.len() == q.len() && cut.cv.vol < c.cv.vol));
                if better {
                    best = Some((cut, by, p));
                }
            }
            Err(w) => why = w,
        }
    }
    match best {
        Some((cut, by, p)) if p.len() <= max => {
            let n = p.len();
            Some(found(What::Into, cut, by, Fix::Trim(p), n))
        }
        Some((cut, by, p)) => {
            // nodraw on what is buried is the cheaper way; it may be on either of the two
            let n = p.len();
            for (c, o) in [(cut, by), (by, cut)] {
                if may_cut(c, o).is_err() {
                    continue;
                }
                let s = buried_sides(c, o, look);
                if !s.is_empty() {
                    return Some(found(What::Into, c, o, Fix::Nodraw(s), n));
                }
            }
            Some(found(What::Into, cut, by, Fix::Keep("обрезка разбила бы блок на много кусков, а закрашивать нечего"), n))
        }
        None => {
            for (c, o) in [(b, a), (a, b)] {
                if may_cut(c, o).is_err() {
                    continue;
                }
                let s = buried_sides(c, o, look);
                if !s.is_empty() {
                    return Some(found(What::Into, c, o, Fix::Nodraw(s), 0));
                }
            }
            let (block, other) = if a.cv.vol <= b.cv.vol { (a, b) } else { (b, a) };
            Some(found(What::Into, block, other, Fix::Keep(if why.is_empty() { "обрезка не сходится" } else { why }), 0))
        }
    }
}

fn same_look(a: &Blk, b: &Blk) -> bool {
    let mats = |t: &Blk| -> Vec<([i64; 4], String)> {
        let kvs = brushedit::side_kvs(&t.text);
        let mut v: Vec<([i64; 4], String)> = t
            .cv
            .planes
            .iter()
            .zip(&t.cv.side)
            .map(|((n, d), s)| (plane_key(*n, *d), kvs.get(*s).and_then(|kv| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, m)| m.to_ascii_lowercase())).unwrap_or_default()))
            .collect();
        v.sort();
        v
    };
    let (ma, mb) = (mats(a), mats(b));
    // every drawn side of the spare block has the stayer's side on the same plane in the same material
    ma.iter().all(|(k, m)| m == &NODRAW.to_ascii_lowercase() || mb.iter().any(|(k2, m2)| k2 == k && m2 == m))
}

/// Pairs whose boxes meet, by a grid.
fn pairs(bl: &[Blk]) -> Vec<(usize, usize)> {
    const CELL: f64 = 256.0;
    let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
    let c = |v: f64| (v / CELL).floor() as i32;
    for (i, b) in bl.iter().enumerate() {
        for x in c(b.cv.lo[0])..=c(b.cv.hi[0]) {
            for y in c(b.cv.lo[1])..=c(b.cv.hi[1]) {
                for z in c(b.cv.lo[2])..=c(b.cv.hi[2]) {
                    grid.entry((x, y, z)).or_default().push(i);
                }
            }
        }
    }
    let mut out: Vec<(usize, usize)> = Vec::new();
    for v in grid.values() {
        for (k, i) in v.iter().enumerate() {
            for j in &v[k + 1..] {
                let (a, b) = if i < j { (*i, *j) } else { (*j, *i) };
                if bl[a].cv.boxes_meet(&bl[b].cv) {
                    out.push((a, b));
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The search on blocks of the map.
pub fn scan(input: &[BlockIn], look: &dyn Fn(&str) -> Look) -> Scan {
    let (bl, _) = blocks(input, look);
    scan_blocks(&bl, look, MAX_PIECES)
}

fn scan_blocks(bl: &[Blk], look: &dyn Fn(&str) -> Look, max: usize) -> Scan {
    let mut out = Scan::default();
    let mut temp = TEMP;
    let mut fresh = || {
        temp += 1;
        temp
    };
    for (i, j) in pairs(bl) {
        let (a, b) = (&bl[i], &bl[j]);
        let Some(common) = a.cv.common(&b.cv) else { continue };
        if !a.usable || !b.usable {
            out.left.see_through += 1;
            continue;
        }
        if let Some(f) = weigh(a, b, &common, look, max, &mut fresh) {
            if f.fix == Fix::Keep("стена карты внутри детали: она закрывает карту от пустоты") {
                out.left.world_in_detail += 1;
            }
            out.found.push(f);
        }
    }
    out.found.extend(covered_places(bl, look));
    // the biggest hidden volume first: those matter most and are easiest to see
    out.found.sort_by(|x, y| x.what.cmp(&y.what).then(y.fixable().cmp(&x.fixable())).then(y.vol.total_cmp(&x.vol)));
    out
}

// ------------------------------------------------------------------------------------------ fixing

/// What the fixes do to the blocks of the map.
#[derive(Default, Debug)]
pub struct Outcome {
    /// Block id → what it becomes: `None` gone, else its pieces (the first keeps the id, the rest have stand-in ids).
    pub changed: BTreeMap<u64, Option<Vec<String>>>,
    pub removed: usize,
    pub trimmed: usize,
    pub nodraw: usize,
    /// Blocks more than before, from trims.
    pub pieces_added: usize,
    /// Places of the kind fixed that are left as they are.
    pub kept: usize,
}

fn key(a: u64, b: u64) -> (u64, u64) {
    (a.min(b), a.max(b))
}

/// The fixes, done one after another on the blocks as they stand after the fixes before: a trimmed block's
/// pieces are weighed again against every other block they go into. `only` keeps to one kind; `first` does
/// just the place of that pair of blocks (as found by a scan).
pub fn fix_all(input: &[BlockIn], look: &dyn Fn(&str) -> Look, only: Option<What>, first: Option<(u64, u64)>) -> Outcome {
    fix_with(input, look, only, first, MAX_PIECES)
}

fn fix_with(input: &[BlockIn], look: &dyn Fn(&str) -> Look, only: Option<What>, first: Option<(u64, u64)>, max: usize) -> Outcome {
    let (mut bl, _) = blocks(input, look);
    let mut out = Outcome::default();
    let mut temp = TEMP;
    let mut fresh = || {
        temp += 1;
        temp
    };
    let mut origin: HashMap<u64, u64> = bl.iter().map(|b| (b.id, b.id)).collect();
    let mut lives: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    let mut by_id: HashMap<u64, usize> = bl.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let mut alive: Vec<bool> = vec![true; bl.len()];
    let mut place: BTreeMap<(u64, u64), Found> = BTreeMap::new();
    let mut done: std::collections::HashSet<(u64, u64)> = std::collections::HashSet::new();
    for (i, j) in pairs(&bl) {
        let (a, b) = (&bl[i], &bl[j]);
        let Some(c) = a.cv.common(&b.cv) else { continue };
        if let Some(f) = weigh(a, b, &c, look, max, &mut fresh) {
            place.insert(key(a.id, b.id), f);
        }
    }
    let order = |f: &Found| (f.what, std::cmp::Reverse((f.vol * 1000.0) as i64));
    loop {
        let pick = place
            .values()
            .filter(|f| f.fixable() && only.is_none_or(|w| w == f.what) && first.is_none_or(|(a, b)| key(origin[&f.block], origin[&f.other]) == key(a, b)))
            .min_by_key(|f| order(f))
            .cloned();
        let Some(f) = pick else { break };
        let at = by_id[&f.block];
        let root = origin[&f.block];
        let ids = lives.entry(root).or_insert_with(|| vec![root]);
        // what changed, to be weighed again
        let mut fresh_blocks: Vec<usize> = Vec::new();
        match &f.fix {
            Fix::Remove => {
                alive[at] = false;
                ids.retain(|x| *x != f.block);
                out.removed += 1;
            }
            Fix::Trim(pieces) => {
                alive[at] = false;
                ids.retain(|x| *x != f.block);
                let (role, closed) = (bl[at].role, bl[at].closed);
                for p in pieces {
                    let id = fresh();
                    let text = with_id(p, id);
                    let Some(cv) = Convex::of_text(&text) else { continue };
                    bl.push(Blk { id, role, text, cv, usable: true, closed });
                    alive.push(true);
                    by_id.insert(id, bl.len() - 1);
                    origin.insert(id, root);
                    ids.push(id);
                    fresh_blocks.push(bl.len() - 1);
                }
                out.trimmed += 1;
                out.pieces_added += pieces.len().saturating_sub(1);
            }
            Fix::Nodraw(sides) => {
                let mut t = bl[at].text.clone();
                for s in sides {
                    t = brushedit::set_side(&t, *s, &[("material", NODRAW.to_string())]);
                }
                bl[at].text = t;
                out.nodraw += sides.len();
                done.insert(key(f.block, f.other));
                fresh_blocks.push(at);
            }
            Fix::Keep(_) => unreachable!("only fixable places are picked"),
        }
        place.retain(|k, _| k.0 != f.block && k.1 != f.block);
        for i in fresh_blocks {
            for j in 0..bl.len() {
                if i == j || !alive[j] || !alive[i] || done.contains(&key(bl[i].id, bl[j].id)) || !bl[i].cv.boxes_meet(&bl[j].cv) {
                    continue;
                }
                let Some(c) = bl[i].cv.common(&bl[j].cv) else { continue };
                if let Some(f) = weigh(&bl[i], &bl[j], &c, look, max, &mut fresh) {
                    place.insert(key(bl[i].id, bl[j].id), f);
                }
            }
        }
        if first.is_some() {
            break;
        }
    }
    out.kept = place.values().filter(|f| !f.fixable() && only.is_none_or(|w| w == f.what)).count();
    let covered_too = only.is_none_or(|w| w == What::Covered) && first.is_none_or(|(a, b)| a == b);
    if covered_too {
        let now: Vec<Blk> = bl.iter().zip(&alive).filter(|(_, a)| **a).map(|(b, _)| Blk { id: b.id, role: b.role, text: b.text.clone(), cv: b.cv.clone(), usable: b.usable, closed: b.closed }).collect();
        for f in covered_places(&now, look) {
            if first.is_some_and(|(a, _)| origin.get(&f.block) != Some(&a)) {
                continue;
            }
            let Fix::Nodraw(sides) = &f.fix else { continue };
            let at = by_id[&f.block];
            let mut t = bl[at].text.clone();
            for s in sides {
                t = brushedit::set_side(&t, *s, &[("material", NODRAW.to_string())]);
            }
            bl[at].text = t;
            out.nodraw += sides.len();
            lives.entry(origin[&f.block]).or_insert_with(|| vec![origin[&f.block]]);
        }
    }
    for (root, ids) in &lives {
        let ps: Vec<String> = ids.iter().filter_map(|i| by_id.get(i).filter(|k| alive[**k]).map(|k| bl[*k].text.clone())).collect();
        out.changed.insert(*root, if ps.is_empty() { None } else { Some(ps) });
    }
    out
}

/// The solid's own id set to `id`; its side ids stay.
fn with_id(text: &str, id: u64) -> String {
    let mut done = false;
    let mut depth = 0;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        } else if depth == 1 && !done && t.starts_with("\"id\"") {
            let indent = &line[..line.len() - line.trim_start().len()];
            let nl = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
            out.push_str(&format!("{indent}\"id\" \"{id}\"{nl}"));
            done = true;
            continue;
        }
        out.push_str(line);
    }
    out
}

// ------------------------------------------------------------------------------------------ the map

/// The world's blocks and func_detail; every other brush entity can move, switch off or break.
pub fn blocks_from(solids: &[super::detail::SolidIn]) -> Vec<BlockIn> {
    solids
        .iter()
        .filter_map(|s| {
            let role = match s.class.as_deref() {
                None => Role::World,
                Some("func_detail") => Role::Detail,
                Some(_) => return None,
            };
            Some(BlockIn { id: s.id, role, text: s.text.clone() })
        })
        .collect()
}

pub fn blocks_of(doc: &Doc) -> Vec<BlockIn> {
    blocks_from(&super::detail::solids_of(doc))
}

// ------------------------------------------------------------------------------------------ state

#[derive(Default)]
pub struct Overlap {
    /// The document the search ran on: (epoch, revision).
    pub rev: (u64, u64),
    pub found: Vec<Found>,
    pub left: Left,
    /// The place shown of each kind.
    pub cur: BTreeMap<What, usize>,
    pub ms: u64,
    pub busy: bool,
    pub scanned: bool,
    pub note: Option<String>,
    /// The place shown in the 3D view: the block changed, the other one and the common box.
    pub shown: Option<(What, usize)>,
    /// Corners of the two blocks shown, for the lines in the view.
    lines: Vec<(Vec<Vec<V3>>, bool)>,
}

type Slot = Arc<Mutex<Option<((u64, u64), Scan, u64)>>>;

fn cell() -> &'static Mutex<Overlap> {
    static C: OnceLock<Mutex<Overlap>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Overlap::default()))
}

fn job() -> &'static Mutex<Option<Slot>> {
    static J: OnceLock<Mutex<Option<Slot>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

pub fn with<R>(f: impl FnOnce(&mut Overlap) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

pub fn forget() {
    *job().lock().unwrap() = None;
    with(|o| *o = Overlap::default());
}

/// The look of every material on the blocks, read from the game's files.
pub fn looks_of(vfs: &crate::vfs::Vfs, input: &[BlockIn]) -> HashMap<String, Look> {
    let mut looks: HashMap<String, Look> = HashMap::new();
    for b in input {
        for kv in brushedit::side_kvs(&b.text) {
            if let Some((_, m)) = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")) {
                let m = m.to_ascii_lowercase();
                if !looks.contains_key(&m) {
                    let l = super::hidden::look_of(vfs, &m);
                    looks.insert(m, l);
                }
            }
        }
    }
    looks
}

fn vfs_of(world: &World) -> Result<Arc<crate::vfs::Vfs>, String> {
    world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or_else(|| "игра ещё не прочитана".to_string())
}

fn start(world: &mut World) -> Result<(), String> {
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = (ed.doc.epoch, ed.revision);
    let input = blocks_of(&ed.doc);
    let vfs = vfs_of(world)?;
    let slot: Slot = Arc::new(Mutex::new(None));
    *job().lock().unwrap() = Some(slot.clone());
    with(|o| o.busy = true);
    std::thread::Builder::new()
        .name("wfedit-overlap".into())
        .spawn(move || {
            let t = Instant::now();
            let looks = looks_of(&vfs, &input);
            let s = scan(&input, &|m| looks.get(m).copied().unwrap_or(Look::Other));
            *slot.lock().unwrap() = Some((rev, s, t.elapsed().as_millis() as u64));
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn drive(world: &mut World) {
    let done = {
        let j = job().lock().unwrap();
        j.as_ref().and_then(|s| s.lock().unwrap().take())
    };
    if let Some((rev, s, ms)) = done {
        *job().lock().unwrap() = None;
        crate::wlog!("блоки друг в друге: {} мест, {} можно исправить, {} мс", s.found.len(), s.found.iter().filter(|f| f.fixable()).count(), ms);
        with(|o| {
            o.rev = rev;
            o.found = s.found;
            o.left = s.left;
            o.cur.clear();
            o.ms = ms;
            o.busy = false;
            o.scanned = true;
            o.shown = None;
            o.lines.clear();
        });
    }
    // a search of a map that has changed since would show places that are no longer so
    let now = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    let stale_view = with(|o| o.scanned && Some(o.rev) != now && !o.busy);
    if stale_view && world.get_resource::<crate::editor::ViewState>().is_some_and(|v| v.mode == crate::modes::Mode::Opt) {
        // what the last fix did no longer holds after an undo or another edit
        with(|o| o.note = None);
        let _ = start(world);
    }
}

fn of_kind(o: &Overlap, w: What) -> Vec<usize> {
    o.found.iter().enumerate().filter(|(_, f)| f.what == w).map(|(i, _)| i).collect()
}

fn show(world: &mut World, w: What, i: usize) -> Result<Value, String> {
    let (f, k) = with(|o| {
        let list = of_kind(o, w);
        let k = i.min(list.len().saturating_sub(1));
        o.cur.insert(w, k);
        (list.get(k).map(|x| o.found[*x].clone()), k)
    });
    let f = f.ok_or("таких мест нет")?;
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let poly = |id: u64| ed.doc.solid(id).and_then(Convex::of_text).map(|c| c.faces.into_iter().map(|f| f.1).collect::<Vec<_>>()).unwrap_or_default();
    let mut lines = vec![(poly(f.block), true)];
    if f.other != f.block {
        lines.push((poly(f.other), false));
    }
    with(|o| {
        o.shown = Some((w, k));
        o.lines = lines;
    });
    let mut actions = world.resource_mut::<Actions>();
    if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "select", "ids": [f.block]})) {
        actions.push(a);
    }
    super::focus_box(world, f.lo, f.hi)
}

/// The fixes worked out on the map as it is now, put in as one undo step.
fn fix(world: &mut World, only: Option<What>, first: Option<(u64, u64)>, label: &str) -> Result<Outcome, String> {
    let vfs = vfs_of(world)?;
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let input = blocks_of(&ed.doc);
    let looks = looks_of(&vfs, &input);
    let out = fix_all(&input, &|m| looks.get(m).copied().unwrap_or(Look::Other), only, first);
    if out.changed.is_empty() {
        return Err("исправлять нечего: карта изменилась — поищите снова".into());
    }
    let solids = changes_of(&mut world.resource_mut::<Editor>().doc, &out);
    crate::brushes::ensure_material(world, NODRAW);
    editor::apply_mixed(world, label, Vec::new(), solids)?;
    let words = done_words(&out);
    with(|o| {
        o.found.clear();
        o.scanned = false;
        o.shown = None;
        o.lines.clear();
        o.note = Some(format!("{words}. Отменить — {}.", crate::cmds::kt(crate::cmds::Cmd::Undo)));
    });
    start(world)?;
    Ok(out)
}

/// The outcome as brush changes of the document: the first piece keeps the block's id, the others get new ids.
pub fn changes_of(doc: &mut Doc, out: &Outcome) -> Vec<crate::brushes::SolidChange> {
    let mut solids = Vec::new();
    for (root, v) in &out.changed {
        let Some(owner) = doc.solid_owner(*root).cloned() else { continue };
        match v {
            None => solids.push((*root, None, owner)),
            Some(ps) => {
                for (k, p) in ps.iter().enumerate() {
                    if k == 0 {
                        let t = crate::join::keep_ids(&with_id(p, *root), &mut || doc.alloc_id());
                        solids.push((*root, Some(t), owner.clone()));
                    } else {
                        let nid = doc.alloc_id();
                        let t = crate::reshape::with_new_ids(p, nid, || doc.alloc_id());
                        solids.push((nid, Some(t), owner.clone()));
                    }
                }
            }
        }
    }
    solids
}

/// Sides that other closed blocks cover all over: (block id, side index). Only func_detail: a world side
/// that world covers never reaches the map (vbsp makes world faces only between solid and air), and one that
/// only func_detail covers is «Невидимые грани»'s.
pub fn covered_sides(bl: &[Blk], look: &dyn Fn(&str) -> Look) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    for (i, b) in bl.iter().enumerate() {
        if !b.usable || b.role != Role::Detail {
            continue;
        }
        let near: Vec<&Convex> = bl.iter().enumerate().filter(|(j, o)| *j != i && o.closed && (0..3).all(|a| o.cv.lo[a] <= b.cv.hi[a] + EPS && b.cv.lo[a] <= o.cv.hi[a] + EPS)).map(|(_, o)| &o.cv).collect();
        if near.is_empty() {
            continue;
        }
        let kvs = brushedit::side_kvs(&b.text);
        for (k, poly) in &b.cv.faces {
            let s = b.cv.side[*k];
            let mat = kvs.get(s).and_then(|kv| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case("material")).map(|(_, v)| v.to_ascii_lowercase())).unwrap_or_default();
            if look(&mat) == Look::Solid && open_part(poly, b.cv.planes[*k].0, &near).iter().all(|p| area(p) <= SLIVER) {
                out.push((b.id, s));
            }
        }
    }
    out
}

/// One place per block with covered sides.
fn covered_places(bl: &[Blk], look: &dyn Fn(&str) -> Look) -> Vec<Found> {
    let mut by: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (id, s) in covered_sides(bl, look) {
        by.entry(id).or_default().push(s);
    }
    by.into_iter()
        .filter_map(|(id, sides)| {
            let b = bl.iter().find(|b| b.id == id)?;
            let area: f64 = b.cv.faces.iter().filter(|(k, _)| sides.contains(&b.cv.side[*k])).map(|(_, p)| area(p)).sum();
            Some(Found { what: What::Covered, block: id, other: id, fix: Fix::Nodraw(sides), lo: b.cv.lo, hi: b.cv.hi, vol: area, pieces: 0 })
        })
        .collect()
}

fn done_words(o: &Outcome) -> String {
    let mut parts = Vec::new();
    if o.trimmed > 0 {
        parts.push(format!("обрезано {}", words_ru(o.trimmed, "блок", "блока", "блоков")));
    }
    if o.removed > 0 {
        parts.push(format!("убрано {}", words_ru(o.removed, "блок", "блока", "блоков")));
    }
    if o.nodraw > 0 {
        parts.push(format!("закрашено «пустотой» {}", words_ru(o.nodraw, "сторона", "стороны", "сторон")));
    }
    let s = if parts.is_empty() { "Ничего не изменилось".to_string() } else { upper_first(&parts.join(", ")) };
    if o.pieces_added > 0 { format!("{s} (новых кусков: {})", o.pieces_added) } else { s }
}

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn words_ru(n: usize, one: &str, few: &str, many: &str) -> String {
    format!("{n} {}", crate::lang::plural(n, one, few, many))
}

fn fix_words(f: &Found) -> String {
    match &f.fix {
        Fix::Remove => "Что будет: блок уберётся.".into(),
        Fix::Trim(p) if p.len() == 1 => "Что будет: блок укоротится до края соседнего.".into(),
        Fix::Trim(p) => format!("Что будет: блок обрежется по соседнему и станет {}.", words_ru(p.len(), "куском", "кусками", "кусками")),
        Fix::Nodraw(s) if f.what == What::Covered => format!("Что будет: {} закрасится «пустотой».", words_ru(s.len(), "сторона", "стороны", "сторон")),
        Fix::Nodraw(s) if f.pieces > 0 => format!(
            "Что будет: обрезка разбила бы блок на {} кусков, поэтому дешевле закрасить «пустотой» {} внутри соседнего — так и сделаю.",
            f.pieces,
            words_ru(s.len(), "сторону", "стороны", "сторон")
        ),
        Fix::Nodraw(s) => format!("Что будет: обрезать чисто нельзя (остался бы кусок тоньше единицы), поэтому закрашу «пустотой» {} внутри соседнего.", words_ru(s.len(), "сторону", "стороны", "сторон")),
        Fix::Keep(why) => format!("Не трогаю: {why}."),
    }
}

fn json_found(f: &Found) -> Value {
    let (fix, n) = match &f.fix {
        Fix::Remove => ("remove", 0),
        Fix::Trim(p) => ("trim", p.len()),
        Fix::Nodraw(s) => ("nodraw", s.len()),
        Fix::Keep(_) => ("keep", 0),
    };
    json!({"what": f.what.code(), "block": f.block, "other": f.other, "fix": fix, "n": n, "pieces": f.pieces, "vol": f.vol.round(), "lo": f.lo, "hi": f.hi, "why": if let Fix::Keep(w) = &f.fix { Some(*w) } else { None }})
}

pub fn json_of(o: &Overlap) -> Value {
    let kinds: Vec<Value> = What::ALL
        .iter()
        .map(|w| {
            let list = of_kind(o, *w);
            json!({"what": w.code(), "count": list.len(), "fixable": list.iter().filter(|i| o.found[**i].fixable()).count(), "cur": o.cur.get(w).copied().unwrap_or(0)})
        })
        .collect();
    json!({
        "busy": o.busy, "scanned": o.scanned, "rev": o.rev.1, "ms": o.ms, "note": o.note,
        "count": o.found.len(), "fixable": o.found.iter().filter(|f| f.fixable()).count(),
        "left": o.left, "kinds": kinds, "shown": o.shown.map(|(w, k)| json!({"what": w.code(), "index": k})),
        "found": o.found.iter().take(2000).map(json_found).collect::<Vec<_>>(),
    })
}

/// The control port and the panel's buttons: overlap, overlap_scan, overlap_show, overlap_fix (one place),
/// overlap_fix_all (all of a kind, or everything without `kind`).
pub fn op(world: &mut World, op: &str, kind: Option<&str>, index: Option<usize>) -> Result<Value, String> {
    let what = kind.map(|k| What::from_code(k).ok_or_else(|| format!("kind: into, inside or twin, not {k}"))).transpose()?;
    let fresh_map = |world: &World| -> Result<(), String> {
        let now = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
        if with(|o| !o.scanned || Some(o.rev) != now) {
            return Err("карта изменилась после поиска — найдите заново".into());
        }
        Ok(())
    };
    match op {
        "overlap" => {}
        "overlap_scan" => {
            with(|o| o.note = None);
            start(world)?
        }
        "overlap_show" => {
            let w = what.unwrap_or(What::Into);
            return show(world, w, index.unwrap_or_else(|| with(|o| o.cur.get(&w).copied().unwrap_or(0))));
        }
        "overlap_fix" => {
            fresh_map(world)?;
            let w = what.unwrap_or(What::Into);
            let f = with(|o| {
                let list = of_kind(o, w);
                let k = index.unwrap_or_else(|| o.cur.get(&w).copied().unwrap_or(0));
                list.get(k).map(|i| o.found[*i].clone())
            })
            .ok_or("таких мест нет")?;
            if !f.fixable() {
                return Err(fix_words(&f));
            }
            let out = fix(world, Some(w), Some((f.block, f.other)), LABEL_ONE)?;
            return Ok(json!({"removed": out.removed, "trimmed": out.trimmed, "nodraw": out.nodraw, "pieces_added": out.pieces_added, "kept": out.kept}));
        }
        "overlap_fix_all" => {
            fresh_map(world)?;
            let out = fix(world, what, None, LABEL_ALL)?;
            return Ok(json!({"removed": out.removed, "trimmed": out.trimmed, "nodraw": out.nodraw, "pieces_added": out.pieces_added, "kept": out.kept}));
        }
        o => return Err(format!("unknown overlap op {o}")),
    }
    let now = world.get_resource::<Editor>().map(|e| e.revision);
    let mut v = with(|o| json_of(o));
    v["now"] = json!(now);
    Ok(v)
}

// ------------------------------------------------------------------------------------------ view

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct OverlapLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(OverlapLines, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.add_systems(Update, (drive, draw));
}

fn draw(mut g: Gizmos<OverlapLines>, view: Option<Res<crate::editor::ViewState>>, ed: Option<Res<Editor>>) {
    if view.is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let now = ed.map(|e| (e.doc.epoch, e.revision));
    let o = cell().lock().unwrap();
    if now != Some(o.rev) || o.shown.is_none() {
        return;
    }
    let to = |p: &V3| Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
    for (faces, changed) in &o.lines {
        let c = if *changed { Color::srgb(0.2, 0.95, 1.0) } else { Color::srgb(1.0, 0.55, 0.1) };
        for f in faces {
            for k in 0..f.len() {
                g.line(to(&f[k]), to(&f[(k + 1) % f.len()]), c);
            }
        }
    }
    if let Some((w, k)) = o.shown {
        if let Some(f) = of_kind(&o, w).get(k).map(|i| &o.found[*i]) {
            let (a, b) = (f.lo, f.hi);
            let c = Color::srgb(1.0, 0.2, 0.3);
            let p = |x: usize, y: usize, z: usize| to(&[if x == 0 { a[0] } else { b[0] }, if y == 0 { a[1] } else { b[1] }, if z == 0 { a[2] } else { b[2] }]);
            for (x, y, z, dx, dy, dz) in [(0, 0, 0, 1, 0, 0), (0, 1, 0, 1, 0, 0), (0, 0, 1, 1, 0, 0), (0, 1, 1, 1, 0, 0), (0, 0, 0, 0, 1, 0), (1, 0, 0, 0, 1, 0), (0, 0, 1, 0, 1, 0), (1, 0, 1, 0, 1, 0), (0, 0, 0, 0, 0, 1), (1, 0, 0, 0, 0, 1), (0, 1, 0, 0, 0, 1), (1, 1, 0, 0, 0, 1)] {
                g.line(p(x, y, z), p(x + dx, y + dy, z + dz), c);
            }
        }
    }
}

/// The «Блоки друг в друге» part of the «Оптимизация» panel.
pub fn panel(ui: &mut egui::Ui, ready: bool, rev: (u64, u64), actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, kind: Option<What>, index: Option<usize>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), kind: kind.map(|w| w.code().to_string()), index, ..Default::default() }));
    };
    let o = cell().lock().unwrap();
    if super::summary::take_focus("overlap") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    let h = ui.label(egui::RichText::new("Блоки друг в друге").strong());
    theme::mark(ui.ctx(), "opt:overlap:title", h.rect);
    ui.add(egui::Label::new(theme::faint("Блоки, которые заходят один в другой или стоят внутри другого. Спрятанное не видно, но остаётся на карте. Здесь его можно обрезать или убрать — снаружи всё останется как было. Смотрю стены карты и детали; стекло, воду, землю, служебные блоки и двери не трогаю.")).wrap());
    let b = ui.add_enabled(ready && !o.busy, egui::Button::new(if o.busy { "Ищу…" } else { "Найти блоки друг в друге" }).min_size(egui::vec2(ui.available_width(), 28.0)));
    theme::mark(ui.ctx(), "opt:overlap:scan", b.rect);
    if b.clicked() {
        send(actions, "overlap_scan", None, None);
    }
    if let Some(n) = &o.note {
        let r = ui.add(egui::Label::new(theme::dim(n)).wrap());
        theme::mark(ui.ctx(), "opt:overlap:note", r.rect);
    }
    if !o.scanned || o.busy {
        return;
    }
    let stale = o.rev != rev;
    if stale {
        ui.label(theme::dim("Карта изменилась после поиска — ищу заново…"));
        return;
    }
    let fixable = o.found.iter().filter(|f| f.fixable()).count();
    let head = if o.found.is_empty() {
        "Блоков друг в друге нет — здесь нечего обрезать.".to_string()
    } else if fixable == 0 {
        format!("Мест, где блок заходит в другой: {}. Исправить безопасно нельзя ни одно — почему, написано у каждого.", o.found.len())
    } else {
        format!("Мест, где блок заходит в другой: {} · можно исправить {fixable}", o.found.len())
    };
    let r = ui.add(egui::Label::new(egui::RichText::new(head).size(13.5)).wrap());
    theme::mark(ui.ctx(), "opt:overlap:head", r.rect);
    if fixable > 1 {
        let all = ui
            .add_enabled(ready, egui::Button::new(egui::RichText::new(format!("Исправить всё ({fixable})")).strong()).min_size(egui::vec2(ui.available_width(), 28.0)))
            .on_hover_text(crate::cmds::fill("Все места всех видов одним шагом: {key:edit.undo} вернёт всё сразу"));
        theme::mark(ui.ctx(), "opt:overlap:everything", all.rect);
        if all.clicked() {
            send(actions, "overlap_fix_all", None, None);
        }
    }
    for w in What::ALL {
        let list = of_kind(&o, w);
        if list.is_empty() {
            continue;
        }
        let can = list.iter().filter(|i| o.found[**i].fixable()).count();
        let k = o.cur.get(&w).copied().unwrap_or(0).min(list.len() - 1);
        let f = &o.found[list[k]];
        let code = w.code();
        egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let t = ui.add(egui::Label::new(egui::RichText::new(format!("{} · {}", w.title(), list.len())).strong()).wrap());
            theme::mark(ui.ctx(), format!("opt:overlap:{code}:title"), t.rect);
            ui.add(egui::Label::new(theme::faint(w.about())).wrap());
            ui.horizontal_wrapped(|ui| {
                let p = ui.add_enabled(k > 0, egui::Button::new("‹"));
                theme::mark(ui.ctx(), format!("opt:overlap:{code}:prev"), p.rect);
                if p.clicked() {
                    send(actions, "overlap_show", Some(w), Some(k - 1));
                }
                ui.label(format!("{} из {}", k + 1, list.len()));
                let n = ui.add_enabled(k + 1 < list.len(), egui::Button::new("›"));
                theme::mark(ui.ctx(), format!("opt:overlap:{code}:next"), n.rect);
                if n.clicked() {
                    send(actions, "overlap_show", Some(w), Some(k + 1));
                }
                let s = ui.button("Показать").on_hover_text("Камера летит к месту: блок, который изменится, обведён голубым, соседний — оранжевым, общая часть — красной рамкой");
                theme::mark(ui.ctx(), format!("opt:overlap:{code}:show"), s.rect);
                if s.clicked() {
                    send(actions, "overlap_show", Some(w), Some(k));
                }
            });
            let r = ui.add(egui::Label::new(theme::dim(&fix_words(f))).wrap());
            theme::mark(ui.ctx(), format!("opt:overlap:{code}:what"), r.rect);
            if can == 0 {
                return;
            }
            ui.horizontal_wrapped(|ui| {
                let one = ui.add_enabled(ready && f.fixable(), egui::Button::new("Исправить это место")).on_hover_text(crate::cmds::fill("Одним шагом: {key:edit.undo} вернёт"));
                theme::mark(ui.ctx(), format!("opt:overlap:{code}:fix"), one.rect);
                if one.clicked() {
                    send(actions, "overlap_fix", Some(w), Some(k));
                }
                let all = ui.add_enabled(ready && can > 0, egui::Button::new(format!("Исправить все ({can})"))).on_hover_text(crate::cmds::fill("Все места этого вида одним шагом: {key:edit.undo} вернёт всё сразу"));
                theme::mark(ui.ctx(), format!("opt:overlap:{code}:all"), all.rect);
                if all.clicked() {
                    send(actions, "overlap_fix_all", Some(w), None);
                }
            });
        });
        ui.add_space(4.0);
    }
    let l = &o.left;
    if l.see_through > 0 {
        let r = ui.add(egui::Label::new(theme::faint(&format!("Ещё {} — блок заходит в стекло, воду, решётку или служебный блок. Их не трогаю: сквозь них видно, что внутри.", words_ru(l.see_through, "место", "места", "мест")))).wrap());
        theme::mark(ui.ctx(), "opt:overlap:left", r.rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A material look without the game's files: tool textures and see-through names by name.
    pub(super) fn look(m: &str) -> Look {
        if m == "tools/toolsnodraw" {
            Look::Nodraw
        } else if m.starts_with("tools/") || m.contains("glass") || m.contains("water") || m.contains("window") {
            Look::Other
        } else {
            Look::Solid
        }
    }

    #[test]
    #[ignore = "needs OPTCUT_VMF: a copy of a map to count"]
    fn report_of_a_map() {
        let path = std::path::PathBuf::from(std::env::var("OPTCUT_VMF").expect("OPTCUT_VMF"));
        let text = std::fs::read_to_string(&path).unwrap();
        let doc = Doc::from_text(path, text).unwrap();
        let solids = super::super::detail::solids_of(&doc);
        let mut classes: BTreeMap<String, usize> = BTreeMap::new();
        for s in &solids {
            *classes.entry(s.class.clone().unwrap_or("world".into())).or_default() += 1;
        }
        println!("blocks by owner: {classes:?}");
        let input = blocks_from(&solids);
        let (bl, ground) = blocks(&input, &look);
        println!("looked at {} (ground {ground}), usable {}, closed {}", bl.len(), bl.iter().filter(|b| b.usable).count(), bl.iter().filter(|b| b.closed).count());
        let t = Instant::now();
        let s = scan_blocks(&bl, &look, MAX_PIECES);
        println!("scan {} ms; left {:?}", t.elapsed().as_millis(), s.left);
        let mut by: BTreeMap<(What, String), usize> = BTreeMap::new();
        for f in &s.found {
            let fx = match &f.fix {
                Fix::Remove => "remove".to_string(),
                Fix::Trim(p) => format!("trim to {}", p.len()),
                Fix::Nodraw(v) => format!("nodraw {}", v.len()),
                Fix::Keep(w) => format!("keep: {w}"),
            };
            *by.entry((f.what, fx)).or_default() += 1;
        }
        for ((w, fx), n) in &by {
            println!("  {w:?} {fx}: {n}");
        }
        for f in s.found.iter().take(12) {
            println!("    {:?} {} in {} vol {:.0} pieces {} box {:?}..{:?}", f.what, f.block, f.other, f.vol, f.pieces, f.lo, f.hi);
        }
        let hl = |m: &str| look(m);
        let h = super::super::hidden::scan(&super::super::hidden::brushes_from(&solids), &hl, &Default::default(), &[]);
        println!("hidden faces offered {}, dropped by the build {}", h.found.len(), h.skipped.compiler);
        // every pair of any blocks whose volumes meet, whatever they belong to
        let all: Vec<(u64, Option<String>, Convex)> = solids.iter().filter(|s| !brushedit::has_disp(&s.text)).filter_map(|s| Convex::of_text(&s.text).map(|c| (s.id, s.class.clone(), c))).collect();
        let mut census: BTreeMap<String, usize> = BTreeMap::new();
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                if let Some(_c) = all[i].2.common(&all[j].2) {
                    let n = |c: &Option<String>| c.clone().unwrap_or("world".into());
                    let mut k = [n(&all[i].1), n(&all[j].1)];
                    k.sort();
                    *census.entry(format!("{} + {}", k[0], k[1])).or_default() += 1;
                }
            }
        }
        println!("all overlapping pairs: {census:?}");
        let t = Instant::now();
        let o = fix_all(&input, &look, None, None);
        println!("fix all {} ms: removed {} trimmed {} nodraw {} pieces+ {} kept {}", t.elapsed().as_millis(), o.removed, o.trimmed, o.nodraw, o.pieces_added, o.kept);
    }

    fn cube(id: u64, lo: V3, hi: V3, mat: &str) -> String {
        let (a, b) = (lo, hi);
        let planes = [
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], b[0], b[1], b[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], a[0], a[1], b[2], a[0], a[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], a[2], b[0], a[1], a[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], b[2], a[0], b[1], b[2], a[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], a[1], a[2], a[0], a[1], a[2], a[0], a[1], b[2]),
        ];
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, p) in planes.iter().enumerate() {
            s += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"{mat}\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t\t\"smoothing_groups\" \"0\"\n\t\t}}\n", id * 10 + k as u64);
        }
        s + "\t}\n"
    }

    fn w(id: u64, lo: V3, hi: V3) -> BlockIn {
        BlockIn { id, role: Role::World, text: cube(id, lo, hi, "stone/a") }
    }
    fn d(id: u64, lo: V3, hi: V3) -> BlockIn {
        BlockIn { id, role: Role::Detail, text: cube(id, lo, hi, "stone/a") }
    }
    fn turned(b: BlockIn, deg: f64, pivot: V3) -> BlockIn {
        BlockIn { text: brushedit::transform(&b.text, &brushedit::Rigid::rot_z(deg, pivot)), ..b }
    }

    /// The blocks as they stand after the outcome.
    fn after(input: &[BlockIn], o: &Outcome) -> Vec<BlockIn> {
        let mut out = Vec::new();
        for b in input {
            match o.changed.get(&b.id) {
                None => out.push(BlockIn { id: b.id, role: b.role, text: b.text.clone() }),
                Some(None) => {}
                Some(Some(ps)) => out.extend(ps.iter().map(|t| BlockIn { id: b.id, role: b.role, text: t.clone() })),
            }
        }
        out
    }

    fn convexes(v: &[BlockIn]) -> Vec<Convex> {
        v.iter().map(|b| Convex::of_text(&b.text).expect("a valid block")).collect()
    }

    /// Points of a skewed grid inside and outside the blocks: the same set inside means the same solid space.
    fn inside_marks(v: &[BlockIn], lo: V3, hi: V3) -> Vec<bool> {
        let cs = convexes(v);
        let mut out = Vec::new();
        let n = 23;
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let f = |t: usize, a: usize| (t as f64 + 0.37 + 0.011 * a as f64) / n as f64;
                    let p = [lo[0] + (hi[0] - lo[0]) * f(i, 1), lo[1] + (hi[1] - lo[1]) * f(j, 2), lo[2] + (hi[2] - lo[2]) * f(k, 3)];
                    out.push(cs.iter().any(|c| c.planes.iter().all(|(n, d)| dot(*n, p) <= *d)));
                }
            }
        }
        out
    }

    /// Area of the drawn sides nobody covers, and the open pieces' centres. Two sides on one plane facing one
    /// way are one surface: the earlier block's side owns it.
    fn outer(v: &[BlockIn]) -> (f64, Vec<V3>) {
        let cs = convexes(v);
        let mut a = 0.0;
        let mut pts = Vec::new();
        for (i, (b, c)) in v.iter().zip(&cs).enumerate() {
            let kvs = brushedit::side_kvs(&b.text);
            for (k, poly) in &c.faces {
                let mat = kvs[c.side[*k]].iter().find(|(x, _)| x == "material").map(|(_, m)| m.to_ascii_lowercase()).unwrap();
                let fn_ = c.planes[*k].0;
                let fd = c.planes[*k].1;
                // an earlier block's side on this very plane: that block pushed out through it covers the face
                // just where its side is
                let lifted: Vec<Convex> = (0..i)
                    .map(|j| Convex { planes: cs[j].planes.iter().map(|(n, d)| if dot(*n, fn_) > 1.0 - 1e-6 && (d - fd).abs() < EPS { (*n, d + 1.0) } else { (*n, *d) }).collect(), ..cs[j].clone() })
                    .collect();
                let others: Vec<&Convex> = (0..cs.len()).filter(|j| *j != i).map(|j| if j < i { &lifted[j] } else { &cs[j] }).collect();
                for piece in open_part(poly, c.planes[*k].0, &others) {
                    let pa = area(&piece);
                    if pa <= SLIVER {
                        continue;
                    }
                    assert_ne!(mat, "tools/toolsnodraw", "a nodraw side is open: {piece:?}");
                    a += pa;
                    let n = piece.len() as f64;
                    pts.push([piece.iter().map(|p| p[0]).sum::<f64>() / n, piece.iter().map(|p| p[1]).sum::<f64>() / n, piece.iter().map(|p| p[2]).sum::<f64>() / n]);
                }
            }
        }
        (a, pts)
    }

    /// The outcome changes nothing that can be seen or walked into, and every block is a valid convex one.
    fn same_outside(before: &[BlockIn], o: &Outcome) -> Vec<BlockIn> {
        let now = after(before, o);
        for b in &now {
            let c = Convex::of_text(&b.text).expect("valid");
            assert_eq!(c.faces.len(), c.planes.len(), "every side makes a face");
            assert!(c.depth() >= 1.0, "no sliver piece");
        }
        let all = convexes(before);
        let (lo, hi) = bounds(all.iter().flat_map(|c| [c.lo, c.hi]));
        let (lo, hi) = ([lo[0] - 8.0, lo[1] - 8.0, lo[2] - 8.0], [hi[0] + 8.0, hi[1] + 8.0, hi[2] + 8.0]);
        assert_eq!(inside_marks(before, lo, hi), inside_marks(&now, lo, hi), "the solid space changed");
        let (a0, _) = outer(before);
        let (a1, p1) = outer(&now);
        assert!((a0 - a1).abs() < 0.5, "outer surface {a0} -> {a1}");
        // each open piece now lies on the outer surface as it was
        let cs = convexes(before);
        for p in p1 {
            assert!(cs.iter().any(|c| c.planes.iter().all(|(n, d)| dot(*n, p) <= d + 0.05) && c.planes.iter().any(|(n, d)| (dot(*n, p) - d).abs() < 0.05)), "{p:?} is not on the old surface");
        }
        now
    }

    fn run(v: &[BlockIn]) -> Scan {
        scan(v, &look)
    }

    #[test]
    fn a_wall_going_into_another_is_cut_back_to_one_piece() {
        let v = [w(1, [0.0, 0.0, 0.0], [256.0, 16.0, 128.0]), w(2, [240.0, -64.0, 0.0], [256.0 + 16.0, 128.0, 128.0])];
        let s = run(&v);
        assert_eq!(s.found.len(), 1);
        let f = &s.found[0];
        assert_eq!(f.what, What::Into);
        assert!(matches!(&f.fix, Fix::Trim(p) if p.len() == 1), "{:?}", f.fix);
        let o = fix_all(&v, &look, None, None);
        assert_eq!(o.trimmed, 1);
        assert_eq!(o.pieces_added, 0);
        let now = same_outside(&v, &o);
        assert!(run(&now).found.is_empty(), "nothing goes into anything after");
    }

    #[test]
    fn blocks_that_only_touch_are_not_counted() {
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), w(2, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0])];
        assert!(run(&v).found.is_empty());
        // an edge or a corner only
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), w(2, [64.0, 64.0, 0.0], [128.0, 128.0, 64.0])];
        assert!(run(&v).found.is_empty());
        // float noise of a hundredth is touching too
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), w(2, [63.99, 0.0, 0.0], [128.0, 64.0, 64.0])];
        assert!(run(&v).found.is_empty());
        // a turned block leaning on a face
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), turned(w(2, [0.0, 0.0, 64.0], [64.0, 64.0, 128.0]), 30.0, [32.0, 32.0, 0.0])];
        assert!(run(&v).found.is_empty());
    }

    #[test]
    fn a_block_wholly_inside_another_goes() {
        let v = [w(1, [0.0, 0.0, 0.0], [128.0, 128.0, 128.0]), w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        let s = run(&v);
        assert_eq!(s.found.len(), 1);
        assert_eq!((s.found[0].what, s.found[0].block, &s.found[0].fix), (What::Inside, 2, &Fix::Remove));
        let o = fix_all(&v, &look, None, None);
        assert_eq!((o.removed, o.changed.get(&2)), (1, Some(&None)));
        same_outside(&v, &o);
        // inside and flush with a side of the bigger one: still nothing of it shows
        let v = [w(1, [0.0, 0.0, 0.0], [128.0, 128.0, 128.0]), w(2, [0.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        assert_eq!(run(&v).found[0].fix, Fix::Remove);
        same_outside(&v, &fix_all(&v, &look, None, None));
    }

    #[test]
    fn of_two_blocks_one_in_one_the_spare_goes() {
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), d(2, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0])];
        let s = run(&v);
        assert_eq!((s.found.len(), s.found[0].what, s.found[0].block), (1, What::Twin, 2), "the detail copy is the spare one");
        assert_eq!(s.found[0].fix, Fix::Remove);
        same_outside(&v, &fix_all(&v, &look, None, None));
        // another look: which one shows in the game is the build's choice, so it is left to the person
        let v = [w(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), BlockIn { id: 2, role: Role::World, text: cube(2, [0.0; 3], [64.0; 3], "brick/b") }];
        assert!(matches!(run(&v).found[0].fix, Fix::Keep(_)));
    }

    #[test]
    fn glass_water_and_tool_blocks_hide_nothing_and_are_not_touched() {
        let glass = BlockIn { id: 2, role: Role::World, text: cube(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0], "glass/window01") };
        let v = [w(1, [0.0, 0.0, 0.0], [48.0, 128.0, 128.0]), glass];
        let s = run(&v);
        assert!(s.found.is_empty());
        assert_eq!(s.left.see_through, 1);
        // a block inside glass can be seen through it
        let v = [BlockIn { id: 1, role: Role::World, text: cube(1, [0.0; 3], [128.0; 3], "glass/window01") }, w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        assert!(run(&v).found.is_empty());
        let v = [BlockIn { id: 1, role: Role::World, text: cube(1, [0.0; 3], [128.0; 3], "tools/toolsclip") }, w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        assert!(run(&v).found.is_empty(), "a clip block is not a cover");
        // a nodraw side lets the player look into the block, unless something lies over it
        let mut open = cube(1, [0.0; 3], [128.0; 3], "stone/a");
        open = brushedit::set_side(&open, 0, &[("material", NODRAW.to_string())]);
        let v = [BlockIn { id: 1, role: Role::World, text: open.clone() }, w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        assert!(matches!(run(&v).found[0].fix, Fix::Keep(_)), "seen through the open top");
        let v = [BlockIn { id: 1, role: Role::World, text: open }, w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0]), w(3, [-16.0, -16.0, 128.0], [144.0, 144.0, 160.0])];
        assert_eq!(run(&v).found.iter().find(|f| f.block == 2).map(|f| &f.fix), Some(&Fix::Remove), "the top is under a roof slab");
    }

    #[test]
    fn brush_entities_are_left_out() {
        let solids = vec![
            super::super::detail::SolidIn { id: 1, text: cube(1, [0.0; 3], [128.0; 3], "stone/a"), class: None },
            super::super::detail::SolidIn { id: 2, text: cube(2, [32.0; 3], [64.0; 3], "stone/a"), class: Some("func_door".into()) },
            super::super::detail::SolidIn { id: 3, text: cube(3, [32.0; 3], [64.0; 3], "stone/a"), class: Some("trigger_multiple".into()) },
            super::super::detail::SolidIn { id: 4, text: cube(4, [32.0; 3], [64.0; 3], "stone/a"), class: Some("func_detail".into()) },
        ];
        let input = blocks_from(&solids);
        assert_eq!(input.iter().map(|b| b.id).collect::<Vec<_>>(), vec![1, 4], "a door or a trigger has a role in the game");
        let s = run(&input);
        let f: Vec<&Found> = s.found.iter().filter(|f| f.what != What::Covered).collect();
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].block, &f[0].fix), (4, &Fix::Remove), "detail inside the world goes");
    }

    #[test]
    fn the_world_never_gives_way_to_detail() {
        // a wall of the map inside a detail block closes the map off from the void: it stays
        let v = [d(1, [0.0, 0.0, 0.0], [128.0, 128.0, 128.0]), w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0])];
        let s = run(&v);
        assert!(matches!(s.found[0].fix, Fix::Keep(_)));
        assert_eq!(s.left.world_in_detail, 1);
        // going partly in: the detail one is cut, never the world
        let v = [w(1, [0.0, 0.0, 0.0], [256.0, 16.0, 128.0]), d(2, [240.0, -64.0, 0.0], [272.0, 128.0, 128.0])];
        let s = run(&v);
        assert_eq!(s.found[0].block, 2);
        assert!(matches!(&s.found[0].fix, Fix::Trim(_)));
        same_outside(&v, &fix_all(&v, &look, None, None));
    }

    #[test]
    fn a_turned_block_is_trimmed_as_well() {
        let beam = turned(w(2, [-64.0, 40.0, 16.0], [192.0, 88.0, 64.0]), 30.0, [64.0, 64.0, 0.0]);
        let v = [w(1, [0.0, 0.0, 0.0], [128.0, 128.0, 48.0]), beam];
        let s = run(&v);
        assert_eq!(s.found.len(), 1, "{:?}", s.found);
        assert_eq!(s.found[0].what, What::Into);
        assert!(s.found[0].fixable(), "{:?}", s.found[0].fix);
        let o = fix_all(&v, &look, None, None);
        let now = same_outside(&v, &o);
        assert!(run(&now).found.is_empty());
        // both turned
        let a = turned(w(1, [0.0, 0.0, 0.0], [128.0, 32.0, 64.0]), 15.0, [0.0; 3]);
        let b = turned(w(2, [96.0, -64.0, 0.0], [128.0, 96.0, 64.0]), 15.0, [0.0; 3]);
        let v = [a, b];
        let o = fix_all(&v, &look, None, None);
        assert_eq!(o.trimmed, 1);
        same_outside(&v, &o);
    }

    #[test]
    fn a_beam_through_a_wall_is_cut_in_two_not_the_wall_in_four() {
        let v = [w(1, [0.0, 0.0, 0.0], [16.0, 256.0, 128.0]), w(2, [-64.0, 96.0, 48.0], [80.0, 112.0, 64.0])];
        let s = run(&v);
        assert_eq!(s.found[0].block, 2);
        assert!(matches!(&s.found[0].fix, Fix::Trim(p) if p.len() == 2), "{:?}", s.found[0].fix);
        let o = fix_all(&v, &look, None, None);
        assert_eq!(o.pieces_added, 1);
        same_outside(&v, &o);
    }

    #[test]
    fn a_block_that_would_shatter_gets_nodraw_inside_instead() {
        let v = [w(1, [0.0, 0.0, 0.0], [16.0, 256.0, 128.0]), w(2, [-64.0, 96.0, 48.0], [80.0, 112.0, 64.0])];
        let (bl, _) = blocks(&v, &look);
        let c = bl[0].cv.common(&bl[1].cv).unwrap();
        let mut n = TEMP;
        let f = weigh(&bl[0], &bl[1], &c, &look, 1, &mut || {
            n += 1;
            n
        })
        .unwrap();
        // two pieces are more than one allowed here; the wall has no side wholly inside the beam, the beam none in the wall
        assert!(matches!(f.fix, Fix::Keep(_)), "{:?}", f.fix);
        // a slab sunk into a floor, with no trim allowed at all: its bottom lies inside the floor and goes nodraw
        let v = [w(1, [0.0, 0.0, 0.0], [256.0, 256.0, 64.0]), w(2, [32.0, 64.0, 32.0], [224.0, 128.0, 96.0])];
        let o = fix_with(&v, &look, None, None, 0);
        assert_eq!((o.trimmed, o.nodraw), (0, 1), "{o:?}");
        let now = same_outside(&v, &o);
        let kv = brushedit::side_kvs(&now.iter().find(|b| b.id == 2).unwrap().text);
        assert_eq!(kv.iter().filter(|s| s.iter().any(|(k, m)| k == "material" && m == NODRAW)).count(), 1, "the bottom of the slab");
    }

    #[test]
    fn fixing_everything_leaves_nothing_inside_anything_and_the_outside_as_it_was() {
        // a hand-built corner: walls running past each other, a post in the corner, a doubled block, a floor under all
        let v = [
            w(1, [0.0, 0.0, 0.0], [256.0, 16.0, 128.0]),
            w(2, [0.0, 0.0, 0.0], [16.0, 256.0, 128.0]),
            w(3, [-8.0, -8.0, 0.0], [24.0, 24.0, 160.0]),
            w(4, [100.0, 0.0, 0.0], [140.0, 16.0, 40.0]),
            d(5, [-32.0, -32.0, -16.0], [288.0, 288.0, 8.0]),
            d(6, [-32.0, -32.0, -16.0], [288.0, 288.0, 8.0]),
        ];
        let s = run(&v);
        assert!(s.found.len() >= 4, "{:?}", s.found.iter().map(|f| (f.what, f.block, f.other)).collect::<Vec<_>>());
        let o = fix_all(&v, &look, None, None);
        let now = same_outside(&v, &o);
        let left = run(&now);
        assert!(left.found.iter().all(|f| !f.fixable()), "{:?}", left.found.iter().map(|f| (f.what, f.block, &f.fix)).collect::<Vec<_>>());
        assert!(o.removed >= 2, "the post-in-wall piece or the doubled slab: {o:?}");
    }

    #[test]
    fn one_place_fixes_only_that_place() {
        let v = [w(1, [0.0, 0.0, 0.0], [128.0, 128.0, 128.0]), w(2, [32.0, 32.0, 32.0], [64.0, 64.0, 64.0]), w(3, [0.0, 0.0, 200.0], [128.0, 16.0, 300.0]), w(4, [100.0, -64.0, 200.0], [128.0, 64.0, 300.0])];
        let o = fix_all(&v, &look, None, Some((3, 4)));
        assert_eq!(o.changed.len(), 1);
        assert!(!o.changed.contains_key(&2));
        same_outside(&v, &o);
        let o = fix_all(&v, &look, Some(What::Inside), None);
        assert_eq!(o.changed.keys().copied().collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn the_common_part_of_two_turned_blocks_is_measured_right() {
        let a = Convex::of_text(&cube(1, [0.0; 3], [100.0; 3], "a")).unwrap();
        let b = Convex::of_text(&cube(2, [50.0, 50.0, 0.0], [150.0, 150.0, 100.0], "a")).unwrap();
        assert!((a.common(&b).unwrap().vol - 50.0 * 50.0 * 100.0).abs() < 1.0);
        // a cube turned 45° about its middle standing in another: an octagon prism
        let t = brushedit::transform(&cube(2, [0.0; 3], [100.0; 3], "a"), &brushedit::Rigid::rot_z(45.0, [50.0, 50.0, 0.0]));
        let b = Convex::of_text(&t).unwrap();
        let oct = 100.0 * 100.0 * (2.0 * (2.0f64).sqrt() - 2.0);
        assert!((a.common(&b).unwrap().vol - oct * 100.0).abs() < 10.0, "{}", a.common(&b).unwrap().vol);
        assert!(!a.holds(&b) && !b.holds(&a));
    }



    /// The map with every fix, and the map with every covered side nodraw, next to the copy: for a vbsp pass.
    #[test]
    #[ignore = "needs OPTCUT_VMF and OPTCUT_OUT"]
    fn write_fixed_maps() {
        let path = std::path::PathBuf::from(std::env::var("OPTCUT_VMF").expect("OPTCUT_VMF"));
        let out = std::path::PathBuf::from(std::env::var("OPTCUT_OUT").expect("OPTCUT_OUT"));
        let text = std::fs::read_to_string(&path).unwrap();
        let mut doc = Doc::from_text(path.clone(), text.clone()).unwrap();
        let input = blocks_of(&doc);
        let o = fix_all(&input, &look, None, None);
        for (id, t, owner) in changes_of(&mut doc, &o) {
            if doc.solid_owner(id).is_some() {
                doc.put_solid(id, t).unwrap();
            } else {
                doc.add_solid(id, t.unwrap(), owner).unwrap();
            }
        }
        // the copy a build compiles: the shell lowered under the lowest ground, as the editor's build does
        let sealed = |name: &str, text: String| {
            let (t, _) = crate::plainbuild::seal_under(&out.join(name), text).unwrap();
            std::fs::write(out.join(name), t).unwrap();
        };
        sealed("before.vmf", text.clone());
        sealed("fixed.vmf", doc.render());
        println!("fixed: removed {} trimmed {} nodraw {} pieces+ {} kept {}", o.removed, o.trimmed, o.nodraw, o.pieces_added, o.kept);
        let mut doc = Doc::from_text(path, text).unwrap();
        let (bl, _) = blocks(&input, &look);
        let cov = covered_sides(&bl, &look);
        let mut by: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        for (id, s) in &cov {
            by.entry(*id).or_default().push(*s);
        }
        for (id, sides) in by {
            let mut t = doc.solid(id).unwrap().to_string();
            for s in sides {
                t = brushedit::set_side(&t, s, &[("material", NODRAW.to_string())]);
            }
            doc.put_solid(id, Some(t)).unwrap();
        }
        sealed("covered.vmf", doc.render());
        println!("covered sides nodraw: {}", cov.len());
    }

    #[test]
    fn a_detail_side_pressed_on_another_block_is_offered_nodraw() {
        let v = [d(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), d(2, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0]), w(3, [-64.0, -64.0, -16.0], [192.0, 128.0, 0.0])];
        let s = run(&v);
        let c: Vec<(u64, Vec<usize>)> = s.found.iter().filter(|f| f.what == What::Covered).map(|f| (f.block, if let Fix::Nodraw(v) = &f.fix { v.clone() } else { vec![] })).collect();
        // +x of 1 and -x of 2 face each other, both bottoms stand on the world floor
        assert_eq!(c, vec![(1, vec![1, 3]), (2, vec![1, 2])], "{c:?}");
        let o = fix_all(&v, &look, Some(What::Covered), None);
        assert_eq!(o.nodraw, 4);
        same_outside(&v, &o);
        // the floor's top is the world's, and «Невидимые грани» has it; glass covers nothing
        let glass = BlockIn { id: 2, role: Role::Detail, text: cube(2, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "glass/window01") };
        let v = [d(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), glass];
        assert!(run(&v).found.is_empty());
        // only that block, when one place is fixed
        let v = [d(1, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), d(2, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0])];
        let o = fix_all(&v, &look, Some(What::Covered), Some((2, 2)));
        assert_eq!((o.nodraw, o.changed.keys().copied().collect::<Vec<_>>()), (1, vec![2]));
    }
}
