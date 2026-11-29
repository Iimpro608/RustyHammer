//! Moving corners of a brush. The moved corner set is wrapped in its convex hull again and the solid is
//! rebuilt from the hull's planes: sides whose plane is unchanged are kept as they were (id, material,
//! texture axes), new planes copy the look of the old side that faced the same way.

use crate::brush::{self, V3};
use crate::brushedit;

/// Two points closer than this are one corner; a point this near a plane lies on it.
const EPS: f64 = 0.01;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
fn near(a: V3, b: V3) -> bool {
    len(sub(a, b)) < EPS
}

/// The brush's corners, each once.
pub fn corners(text: &str) -> Vec<V3> {
    let Some(solid) = brushedit::parse(text) else { return Vec::new() };
    let (faces, _) = brush::solid_faces(&solid);
    let mut out: Vec<V3> = Vec::new();
    // clipping leaves float noise on the corners; the planes are written to a thousandth anyway
    let tidy = |v: f64| (v * 1000.0).round() / 1000.0;
    for f in &faces {
        for v in &f.verts {
            let v = [tidy(v[0]), tidy(v[1]), tidy(v[2])];
            if !out.iter().any(|o| near(*o, v)) {
                out.push(v);
            }
        }
    }
    out
}

/// Edges as pairs of corner indices: two corners that share two faces.
pub fn edges(text: &str) -> Vec<(usize, usize)> {
    let cs = corners(text);
    let Some(solid) = brushedit::parse(text) else { return Vec::new() };
    let (faces, _) = brush::solid_faces(&solid);
    let idx = |v: V3| cs.iter().position(|c| near(*c, v));
    let mut out = Vec::new();
    for f in &faces {
        for i in 0..f.verts.len() {
            let (Some(a), Some(b)) = (idx(f.verts[i]), idx(f.verts[(i + 1) % f.verts.len()])) else { continue };
            if a == b {
                continue;
            }
            let e = (a.min(b), a.max(b));
            if !out.contains(&e) {
                out.push(e);
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
struct Pl {
    n: V3,
    d: f64,
}

/// Outward planes of the convex hull, each once. Brushes have few corners, so every triple is tried.
fn hull(pts: &[V3]) -> Vec<Pl> {
    let mut out: Vec<Pl> = Vec::new();
    let n = pts.len();
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..n {
                let c = cross(sub(pts[j], pts[i]), sub(pts[k], pts[i]));
                let l = len(c);
                if l < 1e-6 {
                    continue;
                }
                let mut nn = [c[0] / l, c[1] / l, c[2] / l];
                let mut d = dot(nn, pts[i]);
                let (mut above, mut below) = (false, false);
                for p in pts {
                    let s = dot(nn, *p) - d;
                    above |= s > EPS;
                    below |= s < -EPS;
                }
                if above && below {
                    continue;
                }
                if above {
                    nn = [-nn[0], -nn[1], -nn[2]];
                    d = -d;
                }
                if !out.iter().any(|q| dot(q.n, nn) > 1.0 - 1e-9 && (q.d - d).abs() < EPS) {
                    out.push(Pl { n: nn, d });
                }
            }
        }
    }
    out
}

/// Three corners on the plane, spread wide, in the order Source reads as facing out.
fn plane_points(pl: &Pl, pts: &[V3]) -> Option<[V3; 3]> {
    let on: Vec<V3> = pts.iter().copied().filter(|p| (dot(pl.n, *p) - pl.d).abs() < EPS).collect();
    if on.len() < 3 {
        return None;
    }
    let mut best: Option<([V3; 3], f64)> = None;
    for i in 0..on.len() {
        for j in i + 1..on.len() {
            for k in j + 1..on.len() {
                let a = len(cross(sub(on[j], on[i]), sub(on[k], on[i])));
                if best.is_none_or(|b| a > b.1) {
                    best = Some(([on[i], on[j], on[k]], a));
                }
            }
        }
    }
    let ([a, mut b, mut c], area) = best?;
    if area < 1e-3 {
        return None;
    }
    // Source's normal is (c - a) x (b - a)
    if dot(cross(sub(c, a), sub(b, a)), pl.n) < 0.0 {
        std::mem::swap(&mut b, &mut c);
    }
    Some([a, b, c])
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

/// Why a move cannot be done, for the status line.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    NoBrush,
    Merged,
    Flat,
    Concave,
}

impl Refusal {
    pub fn text(&self) -> &'static str {
        match self {
            Refusal::NoBrush => "это не браш, который можно менять",
            Refusal::Merged => "вершины слились бы в одну",
            Refusal::Flat => "браш стал бы плоским",
            Refusal::Concave => "браш стал бы вогнутым: вершина ушла бы внутрь",
        }
    }
}

/// The solid with the corners at `from` moved to `to` (pairwise). `fresh` gives ids for new sides.
pub fn move_corners(text: &str, from: &[V3], to: &[V3], mut fresh: impl FnMut() -> u64) -> Result<String, Refusal> {
    if brushedit::has_disp(text) {
        return Err(Refusal::NoBrush);
    }
    let solid = brushedit::parse(text).ok_or(Refusal::NoBrush)?;
    let (_, old_planes) = brush::solid_faces(&solid);
    let mut pts = corners(text);
    if pts.len() < 4 {
        return Err(Refusal::NoBrush);
    }
    for (f, t) in from.iter().zip(to) {
        let i = pts.iter().position(|p| len(sub(*p, *f)) < 0.5).ok_or(Refusal::NoBrush)?;
        pts[i] = *t;
    }
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            if near(pts[i], pts[j]) {
                return Err(Refusal::Merged);
            }
        }
    }
    let planes = hull(&pts);
    if planes.len() < 4 {
        return Err(Refusal::Flat);
    }
    // every corner must stay a corner: one inside the hull, on a face or on an edge means a dent
    for p in &pts {
        if planes.iter().filter(|pl| (dot(pl.n, *p) - pl.d).abs() < EPS).count() < 3 {
            return Err(Refusal::Concave);
        }
    }

    let sides = brushedit::side_kvs(text);
    let mut out_sides: Vec<Vec<(String, String)>> = Vec::new();
    for pl in &planes {
        let [a, b, c] = plane_points(pl, &pts).ok_or(Refusal::Flat)?;
        let plane = format!("({} {} {}) ({} {} {}) ({} {} {})", num(a[0]), num(a[1]), num(a[2]), num(b[0]), num(b[1]), num(b[2]), num(c[0]), num(c[1]), num(c[2]));
        let same = old_planes.iter().position(|o| o.as_ref().is_some_and(|o| dot(o.n, pl.n) > 1.0 - 1e-9 && (o.d - pl.d).abs() < EPS));
        let mut kv = match same {
            Some(i) => sides[i].clone(),
            None => {
                let like = old_planes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.as_ref().map(|o| (i, dot(o.n, pl.n))))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                let mut kv = sides[like].clone();
                if let Some(id) = kv.iter_mut().find(|(k, _)| k == "id") {
                    id.1 = fresh().to_string();
                }
                kv
            }
        };
        match kv.iter_mut().find(|(k, _)| k == "plane") {
            Some(p) => p.1 = plane,
            None => kv.push(("plane".into(), plane)),
        }
        out_sides.push(kv);
    }
    let out = with_sides(text, &out_sides);
    let after = brushedit::parse(&out).ok_or(Refusal::Flat)?;
    let (faces, _) = brush::solid_faces(&after);
    if !(0..out_sides.len()).all(|i| faces.iter().any(|f| f.side_index == i && f.verts.len() >= 3)) {
        return Err(Refusal::Concave);
    }
    Ok(out)
}

/// The solid text with its side blocks replaced; everything else (id, editor block) is kept.
fn with_sides(text: &str, sides: &[Vec<(String, String)>]) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut depth = 0i32;
    let mut first: Option<usize> = None;
    let mut last_end = 0usize;
    let mut indent = String::from("\t\t");
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        if depth == 1 && t == "side" {
            if first.is_none() {
                first = Some(i);
                indent = lines[i][..lines[i].len() - lines[i].trim_start().len()].to_string();
            }
            // skip to the end of this side block
            let mut d = 0i32;
            let mut j = i + 1;
            while j < lines.len() {
                let tj = lines[j].trim();
                if tj == "{" {
                    d += 1;
                } else if tj == "}" {
                    d -= 1;
                    if d == 0 {
                        break;
                    }
                }
                j += 1;
            }
            last_end = j + 1;
            i = j + 1;
            continue;
        }
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        }
        i += 1;
    }
    let Some(first) = first else { return text.to_string() };
    let mut out: String = lines[..first].concat();
    for kv in sides {
        out += &format!("{indent}side{nl}{indent}{{{nl}");
        for (k, v) in kv {
            out += &format!("{indent}\t\"{k}\" \"{v}\"{nl}");
        }
        out += &format!("{indent}}}{nl}");
    }
    out += &lines[last_end.min(lines.len())..].concat();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> String {
        let mut n = 100;
        brushedit::box_solid([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        })
    }

    #[test]
    fn corners_and_edges_of_a_cube() {
        let t = cube();
        assert_eq!(corners(&t).len(), 8);
        assert_eq!(edges(&t).len(), 12);
    }

    #[test]
    fn a_top_corner_up_makes_a_sloped_top() {
        let t = cube();
        let mut n = 500;
        let out = move_corners(&t, &[[64.0, 64.0, 64.0]], &[[64.0, 64.0, 96.0]], || {
            n += 1;
            n
        })
        .expect("valid");
        let c = corners(&out);
        assert_eq!(c.len(), 8, "{out}");
        assert!(c.iter().any(|p| near(*p, [64.0, 64.0, 96.0])));
        // every side but the top keeps its id
        for id in ["103", "104", "105", "106", "107"] {
            assert!(out.contains(&format!("\"id\" \"{id}\"")), "side {id} kept: {out}");
        }
        assert!(brushedit::parse(&out).is_some());
    }

    #[test]
    fn a_corner_pushed_inside_is_refused() {
        let t = cube();
        let r = move_corners(&t, &[[64.0, 64.0, 64.0]], &[[32.0, 32.0, 32.0]], || 1);
        assert_eq!(r.unwrap_err(), Refusal::Concave);
        let r = move_corners(&t, &[[64.0, 64.0, 64.0]], &[[0.0, 64.0, 64.0]], || 1);
        assert_eq!(r.unwrap_err(), Refusal::Merged);
    }

    #[test]
    fn an_edge_moved_out_keeps_a_box_shape() {
        let t = cube();
        let mut n = 500;
        let out = move_corners(&t, &[[64.0, 0.0, 64.0], [64.0, 64.0, 64.0]], &[[96.0, 0.0, 64.0], [96.0, 64.0, 64.0]], || {
            n += 1;
            n
        })
        .expect("valid");
        assert_eq!(corners(&out).len(), 8);
        assert_eq!(edges(&out).len(), 12);
    }
}
