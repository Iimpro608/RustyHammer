//! A block of any outline: corners clicked on one level, the block stands `height` above them. A Source
//! solid must be convex, so a concave outline is cut at its inner corners into convex pieces
//! (`build::room::convex_parts`); the pieces share one owner and are picked and undone together.
//!
//! The input is a plain list of corners, so any way of placing points can feed it.

use crate::brush::V3;
use crate::build::geom::{V2, cross2, sub2};

/// Corners closer than this (units) count as one.
const SAME: f64 = 0.5;

fn area(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| cross2(p[i], p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

/// Corners at most in one outline: the checks below compare every side with every other.
pub const MAX_CORNERS: usize = 64;

/// How far (units) a corner may be from a side and still count as on it.
const ON: f64 = 0.01;

fn dist_to_seg(p: V2, a: V2, b: V2) -> f64 {
    let ab = sub2(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 < 1e-12 { 0.0 } else { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) };
    (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
}

/// Whether two sides cross or touch anywhere: a crossing, a corner on the other side, or an overlap.
fn segs_meet(a: V2, b: V2, c: V2, d: V2) -> bool {
    let side = |p: V2, q: V2, r: V2| cross2(sub2(q, p), sub2(r, p));
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    let strict = ((d1 > 1e-9 && d2 < -1e-9) || (d1 < -1e-9 && d2 > 1e-9)) && ((d3 > 1e-9 && d4 < -1e-9) || (d3 < -1e-9 && d4 > 1e-9));
    strict || dist_to_seg(a, c, d) < ON || dist_to_seg(b, c, d) < ON || dist_to_seg(c, a, b) < ON || dist_to_seg(d, a, b) < ON
}

/// The outline as a block can have it: repeated corners and corners in the middle of a straight side
/// dropped, counter-clockwise. Err says in words what is wrong.
pub fn clean(pts: &[V2]) -> Result<Vec<V2>, &'static str> {
    if pts.len() > MAX_CORNERS {
        return Err("Слишком много углов — не больше 64");
    }
    let mut p: Vec<V2> = Vec::new();
    for q in pts {
        if p.last().is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) >= SAME) {
            p.push(*q);
        }
    }
    while p.len() > 1 && (p[0][0] - p[p.len() - 1][0]).hypot(p[0][1] - p[p.len() - 1][1]) < SAME {
        p.pop();
    }
    let mut changed = true;
    while changed && p.len() >= 3 {
        changed = false;
        for i in 0..p.len() {
            let n = p.len();
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v, w) = (sub2(b, a), sub2(c, b), sub2(c, a));
            // how far the corner stands off the line through its neighbours
            let lw = w[0].hypot(w[1]);
            let off = if lw < 1e-9 { 0.0 } else { cross2(u, v).abs() / lw };
            if off < ON {
                // straight on through the corner: it is not a corner; back along the side: the outline folds
                if u[0] * v[0] + u[1] * v[1] < 0.0 {
                    return Err("Контур идёт назад по своей же стороне — поставьте угол в другом месте");
                }
                p.remove(i);
                changed = true;
                break;
            }
        }
    }
    if p.len() < 3 {
        return Err("Нужно хотя бы три угла не на одной прямой");
    }
    let n = p.len();
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if segs_meet(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                return Err("Стороны контура пересекаются или касаются — обведите без перехлёстов");
            }
        }
    }
    let a = area(&p);
    if a.abs() < 16.0 {
        return Err("Контур слишком мал");
    }
    if a < 0.0 {
        p.reverse();
    }
    Ok(p)
}
/// The convex pieces of the outline.
pub fn pieces(pts: &[V2]) -> Result<Vec<Vec<V2>>, &'static str> {
    let p = clean(pts)?;
    let out = crate::build::room::convex_parts(&p);
    let total: f64 = out.iter().map(|q| area(q)).sum();
    if out.is_empty() || (total - area(&p)).abs() > 0.5 {
        return Err("Такой контур не делится на ровные куски — уберите острый выступ");
    }
    Ok(out)
}

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V3) -> V3 {
    let l = dot3(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l].map(clean_axis)
}

/// A component within float noise of 0 or ±1 is that number: an axis-aligned wall keeps whole corners.
fn clean_axis(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        0.0
    } else if (x.abs() - 1.0).abs() < 1e-9 {
        x.signum()
    } else {
        x
    }
}

/// The plane an outline is drawn in: a corner (x, y) at `z` off the plane stands at `o + u x + v y + n z`.
/// The ground has u, v, n along the world axes; on a wall n is the wall's outward normal, u runs level along
/// the wall and v up it, so the grid in the plane is the world grid on an upright wall.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub o: V3,
    pub u: V3,
    pub v: V3,
    pub n: V3,
}

impl Frame {
    pub const FLOOR: Frame = Frame { o: [0.0; 3], u: [1.0, 0.0, 0.0], v: [0.0, 1.0, 0.0], n: [0.0, 0.0, 1.0] };

    /// The frame of a face with outward normal `n` at distance `d` from the origin.
    pub fn on_face(n: V3, d: f64) -> Frame {
        let n = unit(n);
        let level = cross3([0.0, 0.0, 1.0], n);
        let u = if dot3(level, level) < 1e-12 { [1.0, 0.0, 0.0] } else { unit(level) };
        let v = unit(cross3(n, u));
        Frame { o: [n[0] * d, n[1] * d, n[2] * d].map(tidy), u, v, n }
    }

    /// Read back from a recipe: the corner inside the map's reach, the axes unit and square to each other.
    pub fn sound(&self) -> bool {
        let ax = [self.u, self.v, self.n];
        self.o.iter().all(|x| x.is_finite() && x.abs() <= crate::figure::REACH)
            && ax.iter().all(|a| a.iter().all(|x| x.is_finite()) && (dot3(*a, *a) - 1.0).abs() < 1e-3)
            && dot3(self.u, self.v).abs() < 1e-3
            && dot3(self.v, self.n).abs() < 1e-3
            && dot3(self.u, self.n).abs() < 1e-3
    }

    pub fn at(&self, p: V2, z: f64) -> V3 {
        [0, 1, 2].map(|k| self.o[k] + self.u[k] * p[0] + self.v[k] * p[1] + self.n[k] * z)
    }

    /// `p` in the frame: along u, along v, off the plane.
    pub fn local(&self, p: V3) -> V3 {
        let q = [p[0] - self.o[0], p[1] - self.o[1], p[2] - self.o[2]];
        [dot3(q, self.u), dot3(q, self.v), dot3(q, self.n)]
    }

    pub(crate) fn moved(&self, m: &crate::brushedit::Rigid) -> Frame {
        let d = |a: V3| m.dir(a).map(clean_axis);
        Frame { o: m.point(self.o).map(tidy), u: d(self.u), v: d(self.v), n: d(self.n) }
    }
}

/// The solids of a block of this outline from `z` up `height`, every side in `material`.
pub fn solids(pts: &[V2], z: f64, height: f64, material: &str, fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
    solids_in(&Frame::FLOOR, pts, z, z + height, material, fresh)
}

/// The solids of the outline `pts` drawn in `frame`, from `z0` to `z1` off its plane.
pub fn solids_in(frame: &Frame, pts: &[V2], z0: f64, z1: f64, material: &str, mut fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
    if z1 - z0 < 1.0 {
        return Err(if *frame == Frame::FLOOR { "Высота меньше единицы" } else { "Толщина меньше единицы" }.into());
    }
    let mut out = Vec::new();
    for piece in pieces(pts)? {
        let corners: Vec<V3> = piece.iter().flat_map(|q| [frame.at(*q, z0), frame.at(*q, z1)]).collect();
        let t = crate::reshape::solid_from_points(&corners, material, &mut fresh).ok_or("Кусок контура слишком узкий — раздвиньте углы")?;
        out.push(t);
    }
    Ok(out)
}

/// The edges of the block the outline gives, for the ghost: bottom and top rings and the uprights.
pub fn ghost(pts: &[V2], z: f64, height: f64) -> Vec<(V3, V3)> {
    ghost_in(&Frame::FLOOR, pts, z, z + height)
}

pub fn ghost_in(frame: &Frame, pts: &[V2], z0: f64, z1: f64) -> Vec<(V3, V3)> {
    let mut out = Vec::new();
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        for h in [z0, z1] {
            out.push((frame.at(a, h), frame.at(b, h)));
        }
        out.push((frame.at(a, z0), frame.at(a, z1)));
    }
    out
}

/// The brush entity of an outline block keeps its outline in this keyvalue, as a built part keeps its recipe
/// in `rh_part`: `outline1 p=x,y;x,y;... z=bottom,top`, drawn on a wall or tilted with its plane after
/// `f=o;u;v;n` (see [`Frame`]; none means the ground's). A block that was cut or reshaped by hand has
/// [`PLAIN`] there: it is an ordinary group of blocks now, whose corners are no longer edited.
pub const KEY: &str = "rh_outline";
pub const PLAIN: &str = "plain";
/// Said when the corners of a block can no longer be edited.
pub const NOT_OUTLINE: &str = "Углы этого блока больше не правятся: его резали или меняли по-другому — теперь это обычная постройка";

/// The material most sides of `texts` have, tool textures aside.
pub fn main_material(texts: &[&str]) -> Option<String> {
    let mut n: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for kv in texts.iter().flat_map(|t| crate::brushedit::side_kvs(t)) {
        if let Some((_, m)) = kv.iter().find(|(k, _)| k == "material").filter(|(_, m)| !m.to_ascii_uppercase().starts_with("TOOLS/")) {
            *n.entry(m.clone()).or_default() += 1;
        }
    }
    n.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|x| x.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub pts: Vec<V2>,
    pub z0: f64,
    pub z1: f64,
    /// None: on the ground, the corners in world x, y and the levels in world z.
    pub frame: Option<Frame>,
}

impl Recipe {
    pub fn frame(&self) -> Frame {
        self.frame.unwrap_or(Frame::FLOOR)
    }

    /// The pieces of the block, every side in `material`.
    pub fn solids(&self, material: &str, fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
        solids_in(&self.frame(), &self.pts, self.z0, self.z1, material, fresh)
    }
}

fn num(v: f64) -> String {
    crate::build::geom::fmt(v)
}

/// Whole units stay whole after a motion that has them only up to float noise.
fn tidy(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if (r - r.round()).abs() < 1e-3 { r.round() + 0.0 } else { r }
}

pub fn format(r: &Recipe) -> String {
    let p: Vec<String> = r.pts.iter().map(|q| format!("{},{}", num(q[0]), num(q[1]))).collect();
    let mut s = format!("outline1 p={} z={},{}", p.join(";"), num(r.z0), num(r.z1));
    if let Some(f) = &r.frame {
        let v = |a: V3| a.map(|x| crate::brushedit::fmt(x, 9)).join(",");
        s += &format!(" f={};{};{};{}", v(f.o), v(f.u), v(f.v), v(f.n));
    }
    s
}

pub fn parse(s: &str) -> Option<Recipe> {
    let mut it = s.split_whitespace();
    if it.next()? != "outline1" {
        return None;
    }
    let (mut pts, mut z, mut frame) = (None, None, None);
    for tok in it {
        let (k, v) = tok.split_once('=')?;
        let nums = |t: &str| t.split(',').map(|x| x.trim().parse::<f64>().ok().filter(|x| x.is_finite())).collect::<Option<Vec<f64>>>();
        match k {
            "p" => pts = v.split(';').map(|q| nums(q).filter(|n| n.len() == 2).map(|n| [n[0], n[1]])).collect::<Option<Vec<V2>>>(),
            "z" => z = nums(v).filter(|n| n.len() == 2),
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
    let (pts, z) = (pts?, z?);
    if frame.is_some_and(|f| [f.u, f.v, f.n].iter().any(|a| (dot3(*a, *a) - 1.0).abs() > 1e-3)) {
        return None;
    }
    // a file edited by hand may hold corners on a straight side: they are none
    let pts = clean(&pts).ok()?;
    (z[1] > z[0]).then(|| Recipe { pts, z0: z[0], z1: z[1], frame })
}

/// The recipe in a brush entity's keyvalues, if it still has one.
pub fn recipe_of(kv: &[(String, String)]) -> Option<Recipe> {
    kv.iter().find(|(k, _)| k == KEY).and_then(|(_, v)| parse(v))
}

/// How far (units) a corner may stand off the recipe and still be its corner: a free turn writes the
/// pieces through rounded corners.
const FIT: f64 = 1.0;

/// Whether the pieces `texts` still are the block the recipe makes, piece for piece. A piece moved,
/// stretched, split, doubled or taken away by a tool that did not keep the recipe in step makes it false.
pub fn fits(r: &Recipe, texts: &[&str]) -> bool {
    let mut id = 0;
    r.solids("X", || {
        id += 1;
        id
    })
    .is_ok_and(|made| same_pieces(&made, texts, FIT))
}

/// Whether `texts` are the pieces `made`, one for one: as many, and each matched by its own piece of
/// about the same volume whose corners lie within `fit` of its corners, both ways.
pub(crate) fn same_pieces(made: &[String], texts: &[&str], fit: f64) -> bool {
    if made.is_empty() || made.len() != texts.len() {
        return false;
    }
    let look = |t: &str| {
        let cs = crate::reshape::corners(t);
        let mid = cs.iter().fold([0.0; 3], |m, c| [m[0] + c[0], m[1] + c[1], m[2] + c[2]]).map(|x| x / cs.len().max(1) as f64);
        (cs, mid, crate::reshape::volume(t).unwrap_or(0.0))
    };
    let near = |a: &V3, b: &V3| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>() < fit * fit;
    let covers = |a: &[V3], b: &[V3]| a.iter().all(|p| b.iter().any(|q| near(p, q)));
    let got: Vec<_> = texts.iter().map(|t| look(t)).collect();
    let mut used = vec![false; got.len()];
    made.iter().all(|m| {
        let (cs, mid, vol) = look(m);
        let hit = (0..got.len()).find(|&i| {
            let (gc, gm, gv) = &got[i];
            !used[i] && near(&mid, gm) && (gv - vol).abs() <= 1.0 + vol * 0.005 && covers(&cs, gc) && covers(gc, &cs)
        });
        hit.inspect(|&i| used[i] = true).is_some()
    })
}

/// The recipe after the block moved rigidly by `m`. On the ground a level turn or an upside-down flip keeps
/// the corners in world x, y; any other motion carries the plane along. So does a level mirror: the
/// outline mirrored in world x, y would be cut into other pieces than the mirrored ones, in its own plane
/// it is the same outline.
pub fn moved(r: &Recipe, m: &crate::brushedit::Rigid) -> Option<Recipe> {
    let q = &m.r;
    let tilt = q[0][2].abs() + q[1][2].abs() + q[2][0].abs() + q[2][1].abs() + (q[2][2].abs() - 1.0).abs();
    if r.frame.is_some() || tilt > 1e-6 || (m.mirrors() && q[2][2] > 0.0) {
        return Some(Recipe { frame: Some(r.frame().moved(m)), ..r.clone() });
    }
    let pts = r.pts.iter().map(|p| {
        let w = m.point([p[0], p[1], 0.0]);
        [tidy(w[0]), tidy(w[1])]
    }).collect();
    let (a, b) = (tidy(q[2][2] * r.z0 + m.t[2]), tidy(q[2][2] * r.z1 + m.t[2]));
    Some(Recipe { pts, z0: a.min(b), z1: a.max(b), frame: None })
}

/// A brush entity's keys after all its blocks moved by `m`: the outline goes along.
pub fn carry(h: &mut crate::doc::Head, m: &crate::brushedit::Rigid) {
    let Some(r) = h.get(KEY).and_then(parse) else { return };
    h.set(KEY, moved(&r, m).map_or_else(|| PLAIN.to_string(), |n| format(&n)));
}

pub fn side_plane(kv: &[(String, String)]) -> Option<(V3, f64)> {
    let p = crate::brushedit::plane_points(&kv.iter().find(|(k, _)| k == "plane")?.1);
    if p.len() < 3 {
        return None;
    }
    let (a, b) = ([p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]], [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]]);
    // outward: (p2 - p0) x (p1 - p0)
    let n = [b[1] * a[2] - b[2] * a[1], b[2] * a[0] - b[0] * a[2], b[0] * a[1] - b[1] * a[0]];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l < 1e-9 {
        return None;
    }
    let n = [n[0] / l, n[1] / l, n[2] / l];
    Some((n, n[0] * p[0][0] + n[1] * p[0][1] + n[2] * p[0][2]))
}

/// Keys a side takes over from the old side in its place.
const LOOK: [&str; 6] = ["material", "uaxis", "vaxis", "rotation", "lightmapscale", "smoothing_groups"];

/// `new`, a piece of the rebuilt block, dressed like the old pieces: a side on the plane of an old side
/// takes its material and texture; one that moved along its normal (the top of a taller block, a side
/// pushed out) takes those of the old side facing the same way that was nearest. A side facing a new way
/// keeps the material it was made with.
pub fn repaint(new: &str, old: &[&str]) -> String {
    // a hidden joint (nodraw) neither gives its look to a side that shows nor takes one
    let tool = |kv: &[(String, String)]| kv.iter().any(|(k, m)| k == "material" && m.to_ascii_uppercase().starts_with("TOOLS/"));
    let olds: Vec<((V3, f64), Vec<(String, String)>)> = old.iter().flat_map(|t| crate::brushedit::side_kvs(t)).filter(|kv| !tool(kv)).filter_map(|kv| side_plane(&kv).map(|p| (p, kv))).collect();
    let mut out = new.to_string();
    for (i, kv) in crate::brushedit::side_kvs(new).iter().enumerate() {
        if tool(kv) {
            continue;
        }
        let Some((n, d)) = side_plane(kv) else { continue };
        let same_way = olds.iter().filter(|((m, _), _)| n[0] * m[0] + n[1] * m[1] + n[2] * m[2] > 0.9999);
        let Some((_, like)) = same_way.min_by(|a, b| (a.0.1 - d).abs().total_cmp(&(b.0.1 - d).abs())) else { continue };
        let set: Vec<(&str, String)> = LOOK.iter().filter_map(|k| like.iter().find(|(kk, _)| kk == k).map(|(_, v)| (*k, v.clone()))).collect();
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

    #[test]
    fn an_l_becomes_two_blocks() {
        let l = [[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]];
        let s = solids(&l, 0.0, 64.0, "DEV/DEV_MEASUREGENERIC01B", ids()).unwrap();
        assert_eq!(s.len(), 2);
        let vol: f64 = s.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
        assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
        assert!((vol - (256.0 * 256.0 - 128.0 * 128.0) * 64.0).abs() < 1.0, "{vol}");
    }

    #[test]
    fn clockwise_and_repeated_points_are_fine() {
        let sq = [[0.0, 0.0], [0.0, 128.0], [0.0, 128.0], [64.0, 128.0], [128.0, 128.0], [128.0, 0.0], [0.0, 0.0]];
        let p = clean(&sq).unwrap();
        assert_eq!(p.len(), 4);
        assert!(area(&p) > 0.0);
        assert_eq!(solids(&sq, 16.0, 32.0, "X", ids()).unwrap().len(), 1);
    }

    #[test]
    fn a_hexagon_is_one_block() {
        let hex: Vec<V2> = (0..6).map(|k| {
            let a = k as f64 * std::f64::consts::PI / 3.0;
            [(128.0 * a.cos()).round(), (128.0 * a.sin()).round()]
        }).collect();
        assert_eq!(solids(&hex, 0.0, 16.0, "X", ids()).unwrap().len(), 1);
    }

    fn in_poly(p: V2, poly: &[V2]) -> bool {
        let mut inside = false;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
        inside
    }

    fn in_convex(p: V2, poly: &[V2]) -> bool {
        (0..poly.len()).all(|i| cross2(sub2(poly[(i + 1) % poly.len()], poly[i]), sub2(p, poly[i])) > 1e-9)
    }

    /// The pieces cover the outline once: their areas add up to it, and every sample point inside the
    /// outline lies in exactly one convex piece, every point outside in none.
    #[test]
    fn pieces_partition_the_outline() {
        let outlines: Vec<Vec<V2>> = vec![
            vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]],
            vec![[0.0, 0.0], [300.0, 0.0], [300.0, 200.0], [200.0, 200.0], [200.0, 80.0], [100.0, 80.0], [100.0, 200.0], [0.0, 200.0]],
            vec![[0.0, 0.0], [160.0, 0.0], [160.0, 48.0], [96.0, 48.0], [96.0, 112.0], [160.0, 112.0], [160.0, 160.0], [0.0, 160.0]],
            vec![[0.0, 0.0], [200.0, -40.0], [120.0, 60.0], [240.0, 180.0], [40.0, 140.0]],
        ];
        for o in outlines {
            let clean = clean(&o).unwrap();
            let parts = pieces(&o).unwrap();
            let sum: f64 = parts.iter().map(|q| area(q)).sum();
            assert!((sum - area(&clean)).abs() < 0.5, "{o:?}: {sum} vs {}", area(&clean));
            assert!(parts.iter().all(|q| area(q) > 0.0 && (0..q.len()).all(|i| cross2(sub2(q[(i + 1) % q.len()], q[i]), sub2(q[(i + 2) % q.len()], q[(i + 1) % q.len()])) >= -1e-9)), "{o:?}: a piece is not convex");
            let (lo, hi) = clean.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
            for i in 0..60 {
                for j in 0..60 {
                    // off the grid of corners, so that no sample lies on a side
                    let p = [lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.37) / 60.0, lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.61) / 60.0];
                    let n = parts.iter().filter(|q| in_convex(p, q)).count();
                    assert_eq!(n, usize::from(in_poly(p, &clean)), "{o:?}: {p:?} lies in {n} pieces");
                }
            }
        }
    }

    #[test]
    fn touching_or_folding_outlines_are_refused() {
        // two sides that are not neighbours meet at (50, 0)
        assert!(clean(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [50.0, 0.0], [0.0, 100.0]]).is_err());
        // a side lying along another one
        assert!(clean(&[[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [150.0, 100.0], [150.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]).is_err());
        // back along its own side, at a corner and at the closing corner
        assert!(clean(&[[0.0, 0.0], [100.0, 0.0], [50.0, 0.0], [50.0, 100.0]]).is_err());
        assert!(clean(&[[50.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0], [0.0, 0.0], [80.0, 0.0]]).is_err());
        // a corner in the middle of a straight side is just dropped
        assert_eq!(clean(&[[0.0, 0.0], [50.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]).unwrap().len(), 4);
        assert!(clean(&vec![[0.0, 0.0]; MAX_CORNERS + 1]).is_err());
    }

    /// The outline kept with the block reads back, fits the pieces it made and stops fitting once a piece
    /// changes; a turn and a move carry it along, a tilt does not.
    #[test]
    fn the_recipe_follows_the_block() {
        let l = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]];
        let r = Recipe { pts: l.clone(), z0: 16.0, z1: 144.0, frame: None };
        assert_eq!(parse(&format(&r)), Some(r.clone()));
        assert_eq!(parse(PLAIN), None);
        let s = solids(&l, 16.0, 128.0, "X", ids()).unwrap();
        let texts: Vec<&str> = s.iter().map(String::as_str).collect();
        assert!(fits(&r, &texts));
        assert!(!fits(&Recipe { z1: 160.0, ..r.clone() }, &texts));
        assert!(!fits(&r, &texts[..1]));
        let m = crate::brushedit::Rigid::rot_z(90.0, [0.0, 0.0, 0.0]);
        let turned: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &m)).collect();
        let tr: Vec<&str> = turned.iter().map(String::as_str).collect();
        let rm = moved(&r, &m).unwrap();
        assert!(fits(&rm, &tr) && !fits(&r, &tr), "{rm:?}");
        assert_eq!(rm.pts[1], [0.0, 256.0]);
        let up = moved(&r, &crate::brushedit::Rigid::translate([8.0, 0.0, 32.0])).unwrap();
        assert_eq!((up.pts[0], up.z0, up.z1), ([8.0, 0.0], 48.0, 176.0));
        let mut tilt = crate::brushedit::Rigid::translate([0.0; 3]);
        tilt.r = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        let rt = moved(&r, &tilt).unwrap();
        let tilted: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &tilt)).collect();
        assert!(rt.frame.is_some() && fits(&rt, &tilted.iter().map(String::as_str).collect::<Vec<_>>()), "{rt:?}");
        assert_eq!(parse(&format(&rt)), Some(rt.clone()));
        // upside down about z = 100: the same outline between 56 and 184
        let mut flip = crate::brushedit::Rigid::translate([0.0, 0.0, 200.0]);
        flip.r = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
        let flipped: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &flip)).collect();
        let fl: Vec<&str> = flipped.iter().map(String::as_str).collect();
        let rf = moved(&r, &flip).unwrap();
        assert_eq!((rf.pts.clone(), rf.z0, rf.z1), (l.clone(), 56.0, 184.0));
        assert!(fits(&rf, &fl), "{rf:?}");
        // a level mirror keeps the outline in its own plane, so it is cut into the mirrored pieces
        let star: Vec<V2> = (0..10).map(|k| { let f = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / 5.0; let r = if k % 2 == 0 { 128.0 } else { 56.0 }; [(r * f.cos()).round(), (r * f.sin()).round()] }).collect();
        let rs = Recipe { pts: clean(&star).unwrap(), z0: 0.0, z1: 64.0, frame: None };
        let s = rs.solids("X", ids()).unwrap();
        let mirror = crate::arrange::mirror(0, 40.0);
        let mirrored: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &mirror)).collect();
        let rm = moved(&rs, &mirror).unwrap();
        assert!(rm.frame.is_some() && fits(&rm, &mirrored.iter().map(String::as_str).collect::<Vec<_>>()), "{rm:?}");
    }

    /// Turned 30 degrees, the outline and its height still rebuild the very block, on the ground and on a wall.
    #[test]
    fn a_turn_by_any_angle_keeps_the_outline() {
        let l = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]];
        let m = crate::brushedit::Rigid::rot_z(30.0, [64.0, 32.0, 0.0]);
        for frame in [None, Some(Frame::on_face([0.0, -1.0, 0.0], 256.0))] {
            let r = Recipe { pts: l.clone(), z0: 0.0, z1: 64.0, frame };
            let s = r.solids("X", ids()).unwrap();
            let turned: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &m)).collect();
            let rm = moved(&r, &m).unwrap();
            assert!(fits(&rm, &turned.iter().map(String::as_str).collect::<Vec<_>>()), "{rm:?}");
            assert_eq!(parse(&format(&rm)).map(|x| x.pts.len()), Some(l.len()));
            let thick = Recipe { z1: 96.0, ..rm.clone() };
            let st = thick.solids("X", ids()).unwrap();
            assert!(st.iter().all(|t| crate::freecut::fault(t).is_none()));
            let want: f64 = s.iter().map(|t| crate::reshape::volume(t).unwrap()).sum::<f64>() * 1.5;
            let got: f64 = st.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
            assert!((got - want).abs() < want * 1e-4, "{got} {want}");
        }
    }

    /// An outline on a wall: the corners in the wall's plane, the block grows out along the wall's normal;
    /// on an upright wall every corner is whole, on a slope the block still fits its recipe after the file.
    #[test]
    fn an_outline_on_a_wall() {
        let f = Frame::on_face([0.0, -1.0, 0.0], 256.0);
        assert_eq!((f.o, f.u, f.v, f.n), ([0.0, -256.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]));
        let sign = vec![[0.0, 64.0], [128.0, 64.0], [128.0, 96.0], [96.0, 128.0], [32.0, 128.0], [0.0, 96.0]];
        let r = Recipe { pts: sign.clone(), z0: 0.0, z1: 8.0, frame: Some(f) };
        assert_eq!(parse(&format(&r)), Some(r.clone()));
        let s = r.solids("X", ids()).unwrap();
        let texts: Vec<&str> = s.iter().map(String::as_str).collect();
        assert!(fits(&r, &texts));
        let cs: Vec<V3> = s.iter().flat_map(|t| crate::reshape::corners(t)).collect();
        assert!(cs.iter().all(|c| c.iter().all(|x| (x - x.round()).abs() < 1e-6) && (c[1] == -256.0 || c[1] == -264.0)), "{cs:?}");
        let vol: f64 = texts.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
        assert!((vol - area(&clean(&sign).unwrap()) * 8.0).abs() < 1.0);
        // a roof slope at 30°: the pieces stand on the slope, closed and convex, and keep fitting when read back
        let a = 30f64.to_radians();
        let slope = Frame::on_face([0.0, -a.sin(), a.cos()], 40.0);
        let r = Recipe { pts: vec![[0.0, 0.0], [96.0, 0.0], [96.0, 64.0], [48.0, 96.0], [0.0, 64.0]], z0: 0.0, z1: 16.0, frame: Some(slope) };
        let s = r.solids("X", ids()).unwrap();
        assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
        let back = parse(&format(&r)).unwrap();
        assert!(fits(&back, &s.iter().map(String::as_str).collect::<Vec<_>>()));
        // carried by a turn the wall's plane goes along
        let m = crate::brushedit::Rigid::rot_z(90.0, [0.0, 0.0, 0.0]);
        let turned: Vec<String> = s.iter().map(|t| crate::brushedit::transform(t, &m)).collect();
        assert!(fits(&moved(&r, &m).unwrap(), &turned.iter().map(String::as_str).collect::<Vec<_>>()));
    }

    /// A rebuilt block keeps the look of its old sides: the same plane takes the old side's material and
    /// texture, a side pushed out takes the one facing its way.
    #[test]
    fn a_rebuilt_block_keeps_its_paint() {
        let sq = [[0.0, 0.0], [128.0, 0.0], [128.0, 128.0], [0.0, 128.0]];
        let old = solids(&sq, 0.0, 64.0, "OLD/STONE", ids()).unwrap().remove(0);
        // paint the side facing +x
        let k = crate::brushedit::side_kvs(&old).iter().position(|kv| side_plane(kv).is_some_and(|(n, _)| n[0] > 0.99)).unwrap();
        let old = crate::brushedit::set_side(&old, k, &[("material", "NEW/BRICK".to_string()), ("uaxis", "[0 1 0 7] 0.5".to_string())]);
        let wider = solids(&[[0.0, 0.0], [192.0, 0.0], [192.0, 128.0], [0.0, 128.0]], 0.0, 96.0, "FRESH/X", ids()).unwrap().remove(0);
        let got = repaint(&wider, &[&old]);
        let look: Vec<(V3, String, String)> = crate::brushedit::side_kvs(&got).iter().map(|kv| {
            let g = |k: &str| kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone()).unwrap();
            (side_plane(kv).unwrap().0, g("material"), g("uaxis"))
        }).collect();
        for (n, m, u) in &look {
            if n[0] > 0.99 {
                assert_eq!((m.as_str(), u.as_str()), ("NEW/BRICK", "[0 1 0 7] 0.5"));
            } else {
                assert_eq!(m, "OLD/STONE", "{n:?}");
            }
        }
        assert_eq!(main_material(&[&old]).as_deref(), Some("OLD/STONE"));
    }

    /// A block split in two, or with a hole through it, is not the one its outline makes any more, though the
    /// volume is nearly the same and every corner still lies on its bottom or top inside the outline.
    #[test]
    fn a_split_or_holed_block_does_not_fit() {
        let sq = Recipe { pts: vec![[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]], z0: 0.0, z1: 64.0, frame: None };
        let halves: Vec<String> = [[[0.0, 0.0], [128.0, 0.0], [128.0, 256.0], [0.0, 256.0]], [[128.0, 0.0], [256.0, 0.0], [256.0, 256.0], [128.0, 256.0]]]
            .iter()
            .flat_map(|q| solids(q, 0.0, 64.0, "X", ids()).unwrap())
            .collect();
        assert!(!fits(&sq, &halves.iter().map(String::as_str).collect::<Vec<_>>()), "two halves of a cut are not the block");
        let slab = Recipe { pts: vec![[0.0, 0.0], [1024.0, 0.0], [1024.0, 1024.0], [0.0, 1024.0]], z0: 0.0, z1: 64.0, frame: None };
        // a 64 × 64 hole in the middle: four blocks round it
        let ring = [
            [[0.0, 0.0], [1024.0, 0.0], [1024.0, 480.0], [0.0, 480.0]],
            [[0.0, 544.0], [1024.0, 544.0], [1024.0, 1024.0], [0.0, 1024.0]],
            [[0.0, 480.0], [480.0, 480.0], [480.0, 544.0], [0.0, 544.0]],
            [[544.0, 480.0], [1024.0, 480.0], [1024.0, 544.0], [544.0, 544.0]],
        ];
        let holed: Vec<String> = ring.iter().flat_map(|q| solids(q, 0.0, 64.0, "X", ids()).unwrap()).collect();
        assert!(!fits(&slab, &holed.iter().map(String::as_str).collect::<Vec<_>>()), "a slab with a hole is not the slab");
        // a piece of the L moved inside the outline
        let l = Recipe { pts: vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]], z0: 0.0, z1: 64.0, frame: None };
        let s = l.solids("X", ids()).unwrap();
        assert!(fits(&l, &s.iter().map(String::as_str).collect::<Vec<_>>()));
    }

    /// A corner on a straight side, as a file edited by hand may keep, is no corner: a turn by any angle
    /// and the rounding after it keep the block one piece; a corner bent off its side by less than a
    /// hundredth of a unit is no corner either.
    #[test]
    fn a_corner_on_a_side_stays_no_corner_after_a_turn() {
        let r = parse("outline1 p=0,0;100,0;256,0;256,256;0,256 z=0,64").unwrap();
        assert_eq!(r.pts.len(), 4, "read back without the corner on the side: {:?}", r.pts);
        let raw = Recipe { pts: vec![[0.0, 0.0], [100.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]], z0: 0.0, z1: 64.0, frame: None };
        for deg in 1..90 {
            let m = crate::brushedit::Rigid::rot_z(deg as f64, [0.0, 0.0, 0.0]);
            let s = moved(&raw, &m).unwrap().solids("X", ids()).unwrap();
            assert_eq!(s.len(), 1, "{deg}°");
            assert_eq!(crate::brushedit::side_kvs(&s[0]).len(), 6, "{deg}°: no second plane next to a side");
        }
        assert_eq!(clean(&[[0.0, 0.0], [128.0, 0.004], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]]).unwrap().len(), 4);
        assert_eq!(clean(&[[0.0, 0.0], [128.0, 2.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]]).unwrap().len(), 5);
    }

    #[test]
    fn a_damaged_recipe_is_no_recipe() {
        for s in ["outline1 p=0,0;NaN,0;0,64 z=0,64", "outline1 p=0,0;64,0;0,64 z=0,inf", "outline1 p=0,0;64,0;0,64 z=0,64 f=0,0,0;1,0,0;0,1,0;0,0,NaN"] {
            assert_eq!(parse(s), None, "{s}");
        }
    }

    #[test]
    fn refused_outlines_say_why() {
        assert!(clean(&[[0.0, 0.0], [64.0, 0.0]]).is_err());
        assert!(clean(&[[0.0, 0.0], [64.0, 0.0], [128.0, 0.0]]).is_err());
        // a bow tie crosses itself
        assert!(clean(&[[0.0, 0.0], [128.0, 128.0], [128.0, 0.0], [0.0, 128.0]]).is_err());
    }
}
