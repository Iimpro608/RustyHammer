//! Free cuts of blocks. «Отрезать по линии»: a block cut by the plane through a line drawn on one of its faces,
//! square to that face or tilted about the line. «Срезать угол»: an edge cut off by one plane or rounded by
//! several.
//!
//! Every result is the old solid with sides added, so it stays convex and its old sides keep their id,
//! material and texture axes. Only the new sides are made: in the material of the drawn side that faces most
//! the same way, texture lined up with the world.

use crate::brush::{self, V3};
use crate::brushedit;
use crate::reshape::{self, num};

type Kv = Vec<(String, String)>;

/// A point this near a plane lies on it.
const EPS: f64 = 0.01;
/// Thinnest piece a cut may leave, Source units: vbsp drops thinner ones or splits them badly.
pub const MIN_THICK: f64 = 1.0;
/// Shortest edge of a piece: a cut passing a hair away from a corner leaves a sliver face there.
pub const MIN_EDGE: f64 = 0.5;
/// Steepest tilt of a cut away from square to its face, degrees.
pub const MAX_TILT: f64 = 80.0;
/// Most faces in a rounded edge.
pub const MAX_ROUND: u32 = 12;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}
fn norm(a: V3) -> V3 {
    let l = len(a).max(1e-12);
    mul(a, 1.0 / l)
}

/// A cutting plane: three points as written to the file, and its normal, which points to the left of the
/// drawn line seen from outside the face it was drawn on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CutPlane {
    pub pts: [V3; 3],
    pub n: V3,
    pub d: f64,
}

impl CutPlane {
    fn from_pts(pts: [V3; 3]) -> Option<CutPlane> {
        let c = cross(sub(pts[1], pts[0]), sub(pts[2], pts[0]));
        if len(c) < 1e-6 {
            return None;
        }
        let n = norm(c);
        Some(CutPlane { pts, n, d: dot(n, pts[0]) })
    }

    pub fn side(&self, p: V3) -> f64 {
        dot(self.n, p) - self.d
    }
}

/// The plane through the line `a`–`b` drawn on a face facing `face_n`: square to the face, turned `tilt`
/// degrees about the line. The third point goes 256 units into the block and is rounded to whole units, so
/// a line on the grid gives a plane through whole-unit points (the tilt then lands within a fraction of a
/// degree). None when the line is shorter than a unit or runs along the face's normal.
pub fn line_plane(a: V3, b: V3, face_n: V3, tilt: f64) -> Option<CutPlane> {
    let e = sub(b, a);
    if len(e) < 1.0 {
        return None;
    }
    let eh = norm(e);
    let inward = mul(norm(face_n), -1.0);
    let q0 = sub(inward, mul(eh, dot(inward, eh)));
    if len(q0) < 1e-6 {
        return None;
    }
    let q0 = norm(q0);
    let t = tilt.clamp(-MAX_TILT, MAX_TILT).to_radians();
    let q = add(mul(q0, t.cos()), mul(cross(eh, q0), t.sin()));
    let c = add(a, mul(q, 256.0).map(f64::round));
    CutPlane::from_pts([a, b, c])
}

/// The plane through three points (`c` gives the tilt), normal to the left of `a`→`b` seen from where
/// `c` is not. For the `brush` command.
pub fn three_points(a: V3, b: V3, c: V3) -> Option<CutPlane> {
    CutPlane::from_pts([a, b, c])
}

/// A side on the plane through `pts` facing `out`, looking like the drawn side of `text` that faces most the
/// same way.
fn new_side(text: &str, out: V3, pts: [V3; 3], id: u64, smooth: u32) -> Option<Kv> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let sides = brushedit::side_kvs(text);
    let drawn = |kv: &Kv| kv.iter().any(|(k, v)| k == "material" && !v.to_ascii_uppercase().starts_with("TOOLS/"));
    let like = faces
        .iter()
        .filter(|f| f.verts.len() >= 3)
        .filter_map(|f| sides.get(f.side_index).map(|kv| (dot(f.normal, out), drawn(kv), kv)))
        .max_by(|x, y| x.1.cmp(&y.1).then(x.0.total_cmp(&y.0)))
        .map(|x| x.2.clone())
        .or_else(|| sides.first().cloned())?;
    let get = |k: &str| like.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let (u, v) = reshape::world_axes(out, &get("uaxis"), &get("vaxis"));
    // Source reads a side's outward normal as (p2 - p0) x (p1 - p0)
    let [p0, mut p1, mut p2] = pts;
    if dot(cross(sub(p2, p0), sub(p1, p0)), out) < 0.0 {
        std::mem::swap(&mut p1, &mut p2);
    }
    let plane = [p0, p1, p2].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
    let mut kv: Kv = like.into_iter().filter(|(k, _)| k != "dispinfo").collect();
    for key in ["id", "plane", "uaxis", "vaxis", "rotation", "smoothing_groups"] {
        let val = match key {
            "id" => id.to_string(),
            "plane" => plane.clone(),
            "uaxis" => u.clone(),
            "vaxis" => v.clone(),
            "rotation" => "0".into(),
            _ => smooth.to_string(),
        };
        match kv.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = val,
            None if key == "smoothing_groups" && smooth == 0 => {}
            None => kv.push((key.into(), val)),
        }
    }
    Some(kv)
}

/// What is wrong with a piece for vbsp, in plain words; None when it is a fine block.
pub fn fault(text: &str) -> Option<&'static str> {
    let Some(solid) = brushedit::parse(text) else { return Some("кусок не читается") };
    let (faces, _) = brush::solid_faces(&solid);
    let n = brushedit::side_kvs(text).len();
    if faces.len() < 4 || !(0..n).all(|i| faces.iter().any(|f| f.side_index == i && f.verts.len() >= 3)) {
        return Some("у куска осталась бы пустая сторона");
    }
    if reshape::volume(text).is_none_or(|v| v < 1.0) || reshape::thickness(text) < MIN_THICK - 1e-6 {
        return Some("кусок вышел бы тоньше единицы — сдвиньте линию на клетку");
    }
    let cs = reshape::corners(text);
    for (a, b) in reshape::edges(text) {
        if len(sub(cs[a], cs[b])) < MIN_EDGE {
            return Some("разрез прошёл бы почти через угол блока — сдвиньте линию на клетку");
        }
    }
    None
}

/// `text` cut by `pl`: the part left of the plane (on its normal's side) and the part right of it. A side
/// the plane does not reach is None (the whole block is on the other side). The left part keeps the solid's
/// ids, the right part's sides come from `fresh` (its own id is set by the caller).
pub fn split(text: &str, pl: &CutPlane, fresh: &mut dyn FnMut() -> u64) -> Result<(Option<String>, Option<String>), String> {
    if brushedit::has_disp(text) {
        return Err("это рельеф, а не блок".into());
    }
    let cs = reshape::corners(text);
    if cs.len() < 4 {
        return Err("это не блок".into());
    }
    let s: Vec<f64> = cs.iter().map(|p| pl.side(*p)).collect();
    if s.iter().all(|x| *x >= -EPS) {
        return Ok((Some(text.to_string()), None));
    }
    if s.iter().all(|x| *x <= EPS) {
        return Ok((None, Some(text.to_string())));
    }
    let left_side = new_side(text, mul(pl.n, -1.0), pl.pts, fresh(), 0).ok_or("блок не читается")?;
    let right_side = new_side(text, pl.n, pl.pts, fresh(), 0).ok_or("блок не читается")?;
    let left = reshape::with_extra_side(text, left_side);
    let right = reshape::with_extra_side(text, right_side);
    match (left, right) {
        (Some(l), Some(r)) => {
            let ids: Vec<u64> = std::iter::repeat_with(&mut *fresh).take(brushedit::side_kvs(&r).len()).collect();
            let mut it = ids.into_iter();
            let r = reshape::with_new_ids(&r, brushedit::key_id(text).unwrap_or(0), || it.next().unwrap_or(0));
            Ok((Some(l), Some(r)))
        }
        // the plane only grazed it
        (Some(_), None) => Ok((Some(text.to_string()), None)),
        (None, Some(_)) => Ok((None, Some(text.to_string()))),
        (None, None) => Err("разрез не сложился".into()),
    }
}

/// The two sides of `text` that meet along the edge `e0`–`e1`: (outward normal, middle of the face).
fn edge_faces(text: &str, e0: V3, e1: V3) -> Option<[(V3, V3); 2]> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let on = |f: &brush::Face, p: V3| f.verts.iter().any(|v| len(sub(*v, p)) < 0.05);
    let two: Vec<(V3, V3)> = faces
        .iter()
        .filter(|f| f.verts.len() >= 3 && on(f, e0) && on(f, e1))
        .map(|f| {
            let k = f.verts.len() as f64;
            (f.normal, [0, 1, 2].map(|a| f.verts.iter().map(|v| v[a]).sum::<f64>() / k))
        })
        .collect();
    (two.len() == 2).then(|| [two[0], two[1]])
}

/// How wide a cut-off edge may be: the narrower of its two faces measured across the edge.
pub fn bevel_room(text: &str, e0: V3, e1: V3) -> Option<f64> {
    let [(n1, _), (n2, _)] = edge_faces(text, e0, e1)?;
    let t = norm(sub(e1, e0));
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let width = |n: V3| -> f64 {
        let w = norm(cross(n, t));
        let f = faces.iter().find(|f| dot(f.normal, n) > 1.0 - 1e-9).unwrap();
        let s: Vec<f64> = f.verts.iter().map(|v| dot(w, sub(*v, e0))).collect();
        s.iter().fold(0.0_f64, |a, x| a.max(x.abs()))
    };
    Some(width(n1).min(width(n2)))
}

/// `text` with the edge `e0`–`e1` cut off `size` units back along both faces: by one plane (`segs` 1) or
/// rounded by `segs` planes touching an arc that meets both faces there. Rounded faces are smoothed as one.
pub fn bevel(text: &str, e0: V3, e1: V3, size: f64, segs: u32, fresh: &mut dyn FnMut() -> u64) -> Result<String, String> {
    bevel_many(text, &[(e0, e1)], size, segs, fresh)
}

/// Several edges of `text` cut off at once. Every cut is measured on the block as it is, so edges meeting at
/// a corner do not lose their ends to each other's cut.
pub fn bevel_many(text: &str, edges: &[(V3, V3)], size: f64, segs: u32, fresh: &mut dyn FnMut() -> u64) -> Result<String, String> {
    if brushedit::has_disp(text) {
        return Err("это рельеф, а не блок".into());
    }
    let mut cuts = Vec::new();
    for &(e0, e1) in edges {
        cuts.extend(bevel_cuts(text, e0, e1, size, segs)?);
    }
    let smooth = if segs > 1 { 1 } else { 0 };
    let mut out = text.to_string();
    for (nn, pts) in &cuts {
        let side = new_side(&out, *nn, *pts, fresh(), smooth).ok_or("блок не читается")?;
        out = reshape::with_extra_side(&out, side).ok_or("от блока ничего не осталось бы")?;
    }
    let sides = brushedit::side_kvs(&out).len();
    let before = brushedit::side_kvs(text).len();
    if sides < before + cuts.len() {
        return Err("срез съел бы целую грань — возьмите меньше".into());
    }
    if let Some(why) = fault(&out) {
        return Err(why.into());
    }
    Ok(out)
}

/// The planes cutting the edge `e0`–`e1` off `text`: outward normal and three points of each.
fn bevel_cuts(text: &str, e0: V3, e1: V3, size: f64, segs: u32) -> Result<Vec<(V3, [V3; 3])>, String> {
    let [(n1, c1), (n2, c2)] = edge_faces(text, e0, e1).ok_or("это не ребро блока")?;
    if size < 1.0 {
        return Err("срез меньше единицы".into());
    }
    let t = sub(e1, e0);
    if len(t) < 1.0 {
        return Err("ребро короче единицы".into());
    }
    let th = norm(t);
    // into each face, square to the edge
    let into = |n: V3, c: V3| {
        let w = norm(cross(n, th));
        if dot(w, sub(c, e0)) < 0.0 { mul(w, -1.0) } else { w }
    };
    let (w1, w2) = (into(n1, c1), into(n2, c2));
    let phi = dot(w1, w2).clamp(-1.0, 1.0).acos();
    if phi > 175f64.to_radians() {
        return Err("здесь нет угла: грани почти в одной плоскости".into());
    }
    let room = bevel_room(text, e0, e1).unwrap_or(0.0);
    if size > room - MIN_EDGE {
        return Err(format!("срез шире грани — можно до {:.0} ед.", (room - MIN_EDGE).floor().max(0.0)));
    }
    let segs = segs.clamp(1, MAX_ROUND);
    let tidy = |p: V3| p.map(|x| if (x - x.round()).abs() < 1e-6 { x.round() } else { x });
    let arc: Vec<V3> = if segs == 1 {
        vec![tidy(add(e0, mul(w1, size))), tidy(add(e0, mul(w2, size)))]
    } else {
        // the circle touching both faces `size` from the edge
        let r = size * (phi / 2.0).tan();
        let c = sub(add(e0, mul(w1, size)), mul(n1, r));
        let ang = dot(n1, n2).clamp(-1.0, 1.0).acos();
        (0..=segs)
            .map(|i| {
                let k = i as f64 / segs as f64;
                let (a, b) = (((1.0 - k) * ang).sin() / ang.sin(), (k * ang).sin() / ang.sin());
                tidy(add(c, mul(add(mul(n1, a), mul(n2, b)), r)))
            })
            .collect()
    };
    let outward = norm(add(n1, n2));
    Ok(arc
        .windows(2)
        .map(|w| {
            let (p, q) = (w[0], w[1]);
            let mut nn = norm(cross(th, sub(q, p)));
            if dot(nn, outward) < 0.0 {
                nn = mul(nn, -1.0);
            }
            (nn, [p, add(p, t), q])
        })
        .collect())
}

/// The edges of `text` with both ends, for picking one.
pub fn edge_list(text: &str) -> Vec<(V3, V3)> {
    let cs = reshape::corners(text);
    reshape::edges(text).into_iter().map(|(a, b)| (cs[a], cs[b])).collect()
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

    fn faces(text: &str) -> Vec<brush::Face> {
        brush::solid_faces(&brushedit::parse(text).unwrap()).0
    }

    fn inside(text: &str, p: V3) -> bool {
        faces(text).iter().all(|f| dot(f.normal, p) - dot(f.normal, f.verts[0]) < -1e-6)
    }

    /// Closed (every side has a face), convex (every corner behind every side), at least a unit thick.
    fn sound(text: &str) {
        assert!(fault(text).is_none(), "{:?}", fault(text));
        let cs = reshape::corners(text);
        for f in faces(text) {
            let d = dot(f.normal, f.verts[0]);
            assert!(cs.iter().all(|c| dot(f.normal, *c) - d < 1e-3), "not convex");
        }
    }

    /// The sides of `before` are all still in `after` with the same material and texture axes, unless the
    /// cut took the whole side away.
    fn kept_looks(before: &str, after: &str) {
        let a = brushedit::side_kvs(after);
        for kv in brushedit::side_kvs(before) {
            let get = |kv: &Kv, k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone());
            if let Some(same) = a.iter().find(|x| get(x, "plane") == get(&kv, "plane")) {
                for key in ["material", "uaxis", "vaxis"] {
                    assert_eq!(get(same, key), get(&kv, key), "{key} changed");
                }
            }
        }
    }

    fn sample(lo: V3, hi: V3) -> Vec<V3> {
        let mut out = Vec::new();
        for i in 0..13 {
            for j in 0..11 {
                for k in 0..9 {
                    out.push([
                        lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.37) / 13.0,
                        lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.41) / 11.0,
                        lo[2] + (hi[2] - lo[2]) * (k as f64 + 0.29) / 9.0,
                    ]);
                }
            }
        }
        out
    }

    fn halves_fill(whole: &str, l: &str, r: &str, lo: V3, hi: V3) {
        let (vw, vl, vr) = (reshape::volume(whole).unwrap(), reshape::volume(l).unwrap(), reshape::volume(r).unwrap());
        assert!((vl + vr - vw).abs() < 0.05_f64.max(vw * 1e-6), "volumes {vl} + {vr} != {vw}");
        // no gap and no overlap: every sampled point of the block in exactly one half
        for p in sample(lo, hi) {
            let n = usize::from(inside(l, p)) + usize::from(inside(r, p));
            let on = [l, r].iter().any(|t| faces(t).iter().any(|f| (dot(f.normal, p) - dot(f.normal, f.verts[0])).abs() < 1e-6));
            if !on {
                assert_eq!(n, usize::from(inside(whole, p)), "point {p:?} in {n} halves");
            }
        }
    }

    #[test]
    fn a_line_on_the_top_cuts_straight_down() {
        let mut id = 0;
        let (lo, hi) = ([0.0, 0.0, 0.0], [256.0, 64.0, 128.0]);
        let b = boxed(lo, hi, &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        let pl = line_plane([96.0, -32.0, 128.0], [96.0, 96.0, 128.0], [0.0, 0.0, 1.0], 0.0).unwrap();
        assert!(pl.pts.iter().all(|p| p.iter().all(|x| x.fract() == 0.0)), "whole-unit points {:?}", pl.pts);
        let (l, r) = split(&b, &pl, &mut fresh).unwrap();
        let (l, r) = (l.unwrap(), r.unwrap());
        sound(&l);
        sound(&r);
        halves_fill(&b, &l, &r, lo, hi);
        // the left of a line going +y, seen from above, is -x
        assert!(inside(&l, [50.0, 30.0, 60.0]) && inside(&r, [150.0, 30.0, 60.0]));
        assert!((reshape::volume(&l).unwrap() - 96.0 * 64.0 * 128.0).abs() < 0.01);
        kept_looks(&b, &l);
        kept_looks(&b, &r);
        assert_eq!(brushedit::key_id(&l), brushedit::key_id(&b));
    }

    #[test]
    fn any_face_any_tilt() {
        let mut id = 0;
        let (lo, hi) = ([-64.0, -32.0, 0.0], [192.0, 96.0, 160.0]);
        let b = boxed(lo, hi, &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        // a diagonal line on the front (-y face), square to it, then tilted both ways
        for tilt in [0.0, 15.0, -30.0, 45.0, 60.0] {
            let pl = line_plane([-64.0, -32.0, 32.0], [192.0, -32.0, 128.0], [0.0, -1.0, 0.0], tilt).unwrap();
            let (l, r) = split(&b, &pl, &mut fresh).unwrap();
            let (l, r) = (l.unwrap(), r.unwrap());
            sound(&l);
            sound(&r);
            halves_fill(&b, &l, &r, lo, hi);
            kept_looks(&b, &l);
            kept_looks(&b, &r);
            // the new face takes the block's material, with world-lined axes
            let new: Vec<Kv> = brushedit::side_kvs(&l).into_iter().filter(|kv| !brushedit::side_kvs(&b).iter().any(|o| o.iter().find(|x| x.0 == "plane") == kv.iter().find(|x| x.0 == "plane"))).collect();
            assert_eq!(new.len(), 1);
            assert!(new[0].iter().any(|(k, v)| k == "material" && v == "BRICK/BRICKWALL001A"));
        }
        // on a side face, a level line: a level cut
        let pl = line_plane([192.0, -32.0, 64.0], [192.0, 96.0, 64.0], [1.0, 0.0, 0.0], 0.0).unwrap();
        assert!(pl.n[2].abs() > 0.999);
        let (l, r) = split(&b, &pl, &mut fresh).unwrap();
        halves_fill(&b, &l.unwrap(), &r.unwrap(), lo, hi);
    }

    #[test]
    fn a_plane_that_misses_leaves_the_block_whole() {
        let mut id = 0;
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        let pl = line_plane([200.0, 0.0, 64.0], [200.0, 64.0, 64.0], [0.0, 0.0, 1.0], 0.0).unwrap();
        let (l, r) = split(&b, &pl, &mut fresh).unwrap();
        assert_eq!(l.as_deref(), Some(b.as_str()));
        assert!(r.is_none());
        // along a face: nothing cut either
        let pl = line_plane([64.0, 0.0, 64.0], [64.0, 64.0, 64.0], [0.0, 0.0, 1.0], 0.0).unwrap();
        let (l, r) = split(&b, &pl, &mut fresh).unwrap();
        assert!(l.is_some() != r.is_some());
    }

    #[test]
    fn a_sliver_is_named() {
        let mut id = 0;
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        let pl = line_plane([0.5, 0.0, 64.0], [0.5, 64.0, 64.0], [0.0, 0.0, 1.0], 0.0).unwrap();
        let (l, r) = split(&b, &pl, &mut fresh).unwrap();
        assert!(fault(&l.unwrap()).is_some() || fault(&r.unwrap()).is_some());
    }

    #[test]
    fn a_cylinder_cut_keeps_round_sides_smooth_and_the_cut_flat() {
        let mut id = 0;
        let pts = reshape::shape_points("cylinder", [0.0, 0.0, 0.0], [128.0, 128.0, 96.0], 12).unwrap();
        let c = reshape::smooth_round(&reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", || {
            id += 1;
            id
        }).unwrap());
        let mut fresh = || {
            id += 1;
            id
        };
        let pl = line_plane([0.0, 40.0, 96.0], [128.0, 88.0, 96.0], [0.0, 0.0, 1.0], 20.0).unwrap();
        let (l, r) = split(&c, &pl, &mut fresh).unwrap();
        let (l, r) = (l.unwrap(), r.unwrap());
        sound(&l);
        sound(&r);
        halves_fill(&c, &l, &r, [0.0, 0.0, 0.0], [128.0, 128.0, 96.0]);
        let cut = brushedit::side_kvs(&l).into_iter().last().unwrap();
        assert!(cut.iter().all(|(k, v)| k != "smoothing_groups" || v == "0"));
    }

    #[test]
    fn a_bevel_cuts_one_face_off_an_edge() {
        let mut id = 0;
        let (lo, hi) = ([0.0, 0.0, 0.0], [128.0, 64.0, 96.0]);
        let b = boxed(lo, hi, &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        // the top front edge
        let (e0, e1) = ([0.0, 0.0, 96.0], [128.0, 0.0, 96.0]);
        let out = bevel(&b, e0, e1, 16.0, 1, &mut fresh).unwrap();
        sound(&out);
        kept_looks(&b, &out);
        let want = 128.0 * 64.0 * 96.0 - 128.0 * 16.0 * 16.0 / 2.0;
        assert!((reshape::volume(&out).unwrap() - want).abs() < 0.01);
        assert!(reshape::corners(&out).iter().all(|p| p.iter().all(|x| x.fract() == 0.0)), "corners on whole units");
        assert_eq!(brushedit::side_kvs(&out).len(), 7);
        // too wide
        assert!(bevel(&b, e0, e1, 70.0, 1, &mut fresh).is_err());
        // not an edge
        assert!(bevel(&b, [0.0, 0.0, 0.0], [128.0, 64.0, 96.0], 8.0, 1, &mut fresh).is_err());
    }

    #[test]
    fn a_rounded_edge_is_convex_smooth_and_hugs_the_arc() {
        let mut id = 0;
        let b = boxed([0.0, 0.0, 0.0], [128.0, 64.0, 96.0], &mut id);
        let mut fresh = || {
            id += 1;
            id
        };
        let (e0, e1) = ([0.0, 64.0, 0.0], [0.0, 64.0, 96.0]);
        for segs in [2u32, 4, 6, 8] {
            let out = bevel(&b, e0, e1, 32.0, segs, &mut fresh).unwrap();
            sound(&out);
            kept_looks(&b, &out);
            let kv = brushedit::side_kvs(&out);
            assert_eq!(kv.len(), 6 + segs as usize);
            let smooth = kv.iter().filter(|s| s.iter().any(|(k, v)| k == "smoothing_groups" && v == "1")).count();
            assert_eq!(smooth, segs as usize);
            // between the flat cut and the full corner: a quarter circle of radius 32 takes 32² (1 - π/4) off
            let full = 128.0 * 64.0 * 96.0;
            let v = reshape::volume(&out).unwrap();
            let round = full - 32.0 * 32.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 96.0;
            let flat = full - 32.0 * 32.0 / 2.0 * 96.0;
            assert!(v > flat && v < round + 1.0, "{segs}: {v} not between {flat} and {round}");
        }
    }

    #[test]
    fn a_bevel_on_a_slanted_edge() {
        let mut id = 0;
        let pts = reshape::shape_points("wedge", [0.0, 0.0, 0.0], [128.0, 128.0, 64.0], 8).unwrap();
        let w = reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", || {
            id += 1;
            id
        })
        .unwrap();
        let mut fresh = || {
            id += 1;
            id
        };
        let edges = edge_list(&w);
        let mut done = 0;
        for (a, b) in edges {
            for segs in [1, 3] {
                if let Ok(out) = bevel(&w, a, b, 8.0, segs, &mut fresh) {
                    sound(&out);
                    assert!(reshape::volume(&out).unwrap() < reshape::volume(&w).unwrap());
                    done += 1;
                }
            }
        }
        assert!(done >= 12, "only {done} bevels on a wedge");
    }
}
