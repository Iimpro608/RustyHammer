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

/// The block's own frame: its turn about the vertical (0..90°, from its largest upright side), its width, depth
/// and height along that turn, and the middle of that box. A cylinder's turn is that of its widest side.
pub fn own_frame(text: &str) -> Option<(f64, V3, V3)> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let mut best: Option<(f64, f64)> = None;
    for f in &faces {
        if f.normal[2].abs() > 0.01 || f.verts.len() < 3 {
            continue;
        }
        let mut a = [0.0; 3];
        for i in 1..f.verts.len() - 1 {
            let c = cross(sub(f.verts[i], f.verts[0]), sub(f.verts[i + 1], f.verts[0]));
            a = [a[0] + c[0], a[1] + c[1], a[2] + c[2]];
        }
        let area = len(a);
        // the widest side wins; among equal ones the turn nearest zero, so a plain box reads 0
        let deg = (f.normal[1].atan2(f.normal[0]).to_degrees().rem_euclid(90.0) * 1000.0).round() / 1000.0;
        let deg = if deg >= 90.0 { 0.0 } else { deg + 0.0 };
        let better = match best {
            None => true,
            Some((ba, bd)) => area > ba * 1.001 || (area > ba * 0.999 && deg.min(90.0 - deg) < bd.min(90.0 - bd)),
        };
        if better {
            best = Some((area, deg));
        }
    }
    let yaw = best.map_or(0.0, |b| b.1);
    let cs = corners(text);
    if cs.is_empty() {
        return None;
    }
    let (s, c) = (-yaw).to_radians().sin_cos();
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &cs {
        let q = [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]];
        for k in 0..3 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let (s, c) = yaw.to_radians().sin_cos();
    let centre = [mid[0] * c - mid[1] * s, mid[0] * s + mid[1] * c, mid[2]];
    Some((yaw, [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]], centre))
}

/// Corners of the block stretched to `size` along its own frame: the middle stays where it is, the bottom stays
/// down. Corners of an unturned block land on whole units.
pub fn resized(text: &str, size: V3) -> Option<(Vec<V3>, Vec<V3>)> {
    let (yaw, cur, mid) = own_frame(text)?;
    if (0..3).any(|k| cur[k] < 0.01 || size[k] < 1.0) {
        return None;
    }
    let from = corners(text);
    let z0 = from.iter().fold(f64::MAX, |a, p| a.min(p[2]));
    if yaw == 0.0 {
        // an unturned block keeps whole units: whole sides, the new low edge rounded once
        let size = size.map(f64::round);
        let lo = [0, 1].map(|k| from.iter().fold(f64::MAX, |a, p| a.min(p[k])));
        let lo2 = [0, 1].map(|k| (mid[k] - size[k] / 2.0).round());
        let to = from
            .iter()
            .map(|p| {
                let q = [lo2[0] + (p[0] - lo[0]) * size[0] / cur[0], lo2[1] + (p[1] - lo[1]) * size[1] / cur[1], z0 + (p[2] - z0) * size[2] / cur[2]];
                q.map(|x| (x * 1000.0).round() / 1000.0)
            })
            .collect();
        return Some((from, to));
    }
    let (s, c) = yaw.to_radians().sin_cos();
    let k = [size[0] / cur[0], size[1] / cur[1], size[2] / cur[2]];
    let to = from
        .iter()
        .map(|p| {
            let (dx, dy) = (p[0] - mid[0], p[1] - mid[1]);
            let (u, v) = ((dx * c + dy * s) * k[0], (-dx * s + dy * c) * k[1]);
            [mid[0] + u * c - v * s, mid[1] + u * s + v * c, z0 + (p[2] - z0) * k[2]].map(|x| (x * 1000.0).round() / 1000.0)
        })
        .collect();
    Some((from, to))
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

pub(crate) fn num(v: f64) -> String {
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
    Miss,
    Thin,
    Apart,
    Sliver,
}

/// Volume of a solid, cubic units.
pub(crate) fn volume(text: &str) -> Option<f64> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let mut v = 0.0;
    for f in &faces {
        let p = &f.verts;
        for i in 1..p.len().saturating_sub(1) {
            v += dot(p[0], cross(p[i], p[i + 1]));
        }
    }
    Some((v / 6.0).abs())
}

/// The pieces of `text` outside `cutter`, without touching any other brush: the solid is cut by each of
/// the cutter's planes in turn, the part outside a plane is a piece, the part inside goes on to the next
/// plane, and what is left in the end lies inside the cutter and is dropped. Every piece is convex, and its
/// planes are the solid's and the cutter's, so nothing goes off the grid that was not off it already. The
/// first piece keeps the solid's id. Ok(None) when the two do not overlap; Err(Thin) when a piece would be
/// thinner than a unit, which vbsp would drop or split badly.
pub fn subtract(text: &str, cutter: &str, mut new_id: impl FnMut() -> u64) -> Result<Option<Vec<String>>, Refusal> {
    if brushedit::has_disp(text) || brushedit::has_disp(cutter) {
        return Err(Refusal::NoBrush);
    }
    let solid = brushedit::parse(text).ok_or(Refusal::NoBrush)?;
    let (_, own) = brush::solid_faces(&solid);
    let cut = brushedit::parse(cutter).ok_or(Refusal::NoBrush)?;
    let (_, planes) = brush::solid_faces(&cut);
    let cut_sides = brushedit::side_kvs(cutter);
    let sides = brushedit::side_kvs(text);
    // a side lying on the cutter's plane, looking `n` way, in the solid's own material
    let mut side_on = |p: &[String; 3], n: V3, flip: bool| -> Vec<(String, String)> {
        let like = own.iter().enumerate().filter_map(|(i, o)| o.as_ref().map(|o| (i, dot(o.n, n)))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|(i, _)| i).unwrap_or(0);
        let mut kv = sides[like].clone();
        let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (u, v) = world_axes(n, &get("uaxis"), &get("vaxis"));
        // swapping two points turns the plane round
        let plane = if flip { format!("{} {} {}", p[0], p[2], p[1]) } else { format!("{} {} {}", p[0], p[1], p[2]) };
        let id = new_id();
        for (k, val) in kv.iter_mut() {
            match k.as_str() {
                "id" => *val = id.to_string(),
                "plane" => *val = plane.clone(),
                "uaxis" => *val = u.clone(),
                "vaxis" => *val = v.clone(),
                "rotation" => *val = "0".into(),
                _ => {}
            }
        }
        kv
    };
    let mut rest = text.to_string();
    let mut pieces: Vec<String> = Vec::new();
    for (pl, kv) in planes.iter().zip(&cut_sides) {
        let Some(pl) = pl else { continue };
        let Some(ptext) = kv.iter().find(|(k, _)| k == "plane").map(|(_, v)| v.clone()) else { continue };
        let pts: Vec<String> = ptext.split(')').map(|s| s.trim().trim_start_matches('(').trim()).filter(|s| !s.is_empty()).map(|s| format!("({s})")).collect();
        let Ok(p) = <[String; 3]>::try_from(pts) else { return Err(Refusal::NoBrush) };
        let c = corners(&rest);
        let s: Vec<f64> = c.iter().map(|q| dot(pl.n, *q) - pl.d).collect();
        if s.iter().all(|x| *x >= -EPS) {
            // what is left lies outside this plane, and the pieces cut so far outside the cutter: the two do
            // not overlap, and cutting the solid up would be for nothing
            return Ok(None);
        }
        if s.iter().all(|x| *x <= EPS) {
            continue;
        }
        let outside = side_on(&p, [-pl.n[0], -pl.n[1], -pl.n[2]], true);
        let inside = side_on(&p, pl.n, false);
        let piece = with_extra_side(&rest, outside).ok_or(Refusal::Flat)?;
        rest = with_extra_side(&rest, inside).ok_or(Refusal::Flat)?;
        pieces.push(piece);
    }
    if pieces.iter().any(|p| thickness(p) < 1.0) {
        return Err(Refusal::Sliver);
    }
    Ok(Some(pieces))
}

/// The smallest distance between a face of the solid and its farthest corner.
pub(crate) fn thickness(text: &str) -> f64 {
    let Some(solid) = brushedit::parse(text) else { return 0.0 };
    let (_, planes) = brush::solid_faces(&solid);
    let c = corners(text);
    planes.iter().flatten().map(|p| c.iter().map(|q| p.d - dot(p.n, *q)).fold(0.0, f64::max)).fold(f64::INFINITY, f64::min)
}

/// One solid in place of several that together fill exactly their convex hull: the hull's volume must be
/// the sum of theirs, so a gap, a step or an overlap is refused. A side keeps the material and texture of
/// a side of the parts on the same plane, else of the part's side facing most the same way. The first
/// text gives the solid its id.
pub fn merge(texts: &[String], mut fresh: impl FnMut() -> u64) -> Result<String, Refusal> {
    if texts.len() < 2 || texts.iter().any(|t| brushedit::has_disp(t)) {
        return Err(Refusal::NoBrush);
    }
    let mut pts: Vec<V3> = Vec::new();
    let mut sides: Vec<(Vec<(String, String)>, Pl)> = Vec::new();
    let mut sum = 0.0;
    for t in texts {
        let solid = brushedit::parse(t).ok_or(Refusal::NoBrush)?;
        let (_, planes) = brush::solid_faces(&solid);
        for (kv, pl) in brushedit::side_kvs(t).into_iter().zip(planes) {
            if let Some(pl) = pl {
                sides.push((kv, Pl { n: pl.n, d: pl.d }));
            }
        }
        for c in corners(t) {
            if !pts.iter().any(|p| near(*p, c)) {
                pts.push(c);
            }
        }
        sum += volume(t).ok_or(Refusal::NoBrush)?;
    }
    let planes = hull(&pts);
    if planes.len() < 4 {
        return Err(Refusal::Flat);
    }
    // corners where the parts meet are inside the hull or on its faces: only the hull's own corners stay
    let pts: Vec<V3> = pts.into_iter().filter(|p| planes.iter().filter(|pl| (dot(pl.n, *p) - pl.d).abs() < EPS).count() >= 3).collect();
    let mut out_sides: Vec<Vec<(String, String)>> = Vec::new();
    for pl in &planes {
        let [a, b, c] = plane_points(pl, &pts).ok_or(Refusal::Flat)?;
        let plane = format!("({} {} {}) ({} {} {}) ({} {} {})", num(a[0]), num(a[1]), num(a[2]), num(b[0]), num(b[1]), num(b[2]), num(c[0]), num(c[1]), num(c[2]));
        let same = sides.iter().find(|(_, o)| dot(o.n, pl.n) > 1.0 - 1e-9 && (o.d - pl.d).abs() < EPS);
        let like = same.or_else(|| sides.iter().max_by(|x, y| dot(x.1.n, pl.n).total_cmp(&dot(y.1.n, pl.n))));
        let mut kv = like.map(|s| s.0.clone()).ok_or(Refusal::NoBrush)?;
        if same.is_none() {
            if let Some(l) = like {
                crate::texlay::relay_side(&mut kv, l.1.n, pl.n);
            }
        }
        if let Some(id) = kv.iter_mut().find(|(k, _)| k == "id") {
            id.1 = fresh().to_string();
        }
        match kv.iter_mut().find(|(k, _)| k == "plane") {
            Some(p) => p.1 = plane,
            None => kv.push(("plane".into(), plane)),
        }
        out_sides.push(kv);
    }
    let out = with_sides(&texts[0], &out_sides);
    let whole = volume(&out).ok_or(Refusal::Flat)?;
    if (whole - sum).abs() > 1.0_f64.max(sum * 1e-6) {
        return Err(Refusal::Apart);
    }
    Ok(out)
}

impl Refusal {
    pub fn text(&self) -> &'static str {
        match self {
            Refusal::NoBrush => "это не блок, который можно менять",
            Refusal::Merged => "вершины слились бы в одну",
            Refusal::Flat => "блок стал бы плоским",
            Refusal::Concave => "блок стал бы вогнутым: вершина ушла бы внутрь",
            Refusal::Miss => "линия не проходит через блок",
            Refusal::Thin => "стены такой толщины заполнят блок целиком",
            Refusal::Sliver => "остался бы кусок тоньше единицы — сдвиньте вычитаемый блок по сетке",
            Refusal::Apart => "вместе они не складываются в один выпуклый блок: между ними щель или уступ, или они заходят друг в друга",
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
                if let Some(o) = &old_planes[like] {
                    crate::texlay::relay_side(&mut kv, o.n, pl.n);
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
pub(crate) fn with_sides(text: &str, sides: &[Vec<(String, String)>]) -> String {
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

/// Texture axes for a new face facing `n`, at the scale of `like` ("[x y z shift] scale"): lined up with the
/// world on a face along a world axis, else lying in the face, so a slanted cut is not stretched.
pub(crate) fn world_axes(n: V3, like_u: &str, like_v: &str) -> (String, String) {
    let scale = |s: &str| s.rsplit(' ').next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.25);
    let (su, sv) = (scale(like_u), scale(like_v));
    if !n.iter().any(|c| c.abs() > 1.0 - 1e-6) {
        let (u, v) = crate::build::geom::face_axes(n);
        return (crate::texlay::write_axis(u, 0.0, &num(su)), crate::texlay::write_axis(v, 0.0, &num(sv)));
    }
    let (u, v) = if n[2].abs() >= n[0].abs().max(n[1].abs()) {
        ("1 0 0", "0 -1 0")
    } else if n[0].abs() >= n[1].abs() {
        ("0 1 0", "0 0 -1")
    } else {
        ("1 0 0", "0 0 -1")
    };
    (format!("[{u} 0] {}", num(su)), format!("[{v} 0] {}", num(sv)))
}

/// The solid with one more side, sides left without a face dropped. None when less than a solid is left.
pub(crate) fn with_extra_side(text: &str, extra: Vec<(String, String)>) -> Option<String> {
    let mut sides = brushedit::side_kvs(text);
    sides.push(extra);
    let t = with_sides(text, &sides);
    let solid = brushedit::parse(&t)?;
    let (faces, _) = brush::solid_faces(&solid);
    let keep: Vec<Vec<(String, String)>> = sides.into_iter().enumerate().filter(|(i, _)| faces.iter().any(|f| f.side_index == *i && f.verts.len() >= 3)).map(|(_, s)| s).collect();
    if keep.len() < 4 {
        return None;
    }
    Some(with_sides(text, &keep))
}

/// `text` with every side wearing the look (material, texture axes) of the side of `sources` that lies the
/// same way: on the same plane over the same spot first, then on the same plane, then the same kind of side
/// (on the outline `lo`..`hi` or inside it, as an opening's reveal), then any facing that way. Texture axes
/// carry their shift in world terms, so a side on the same plane keeps its pattern where it was. Err with a
/// plain reason when a side has nothing facing its way to take the look from, or when a side on the outline
/// covers old sides that look different (brick on one half, plaster on the other): one look would paint over
/// the other.
pub fn dressed_like(text: &str, sources: &[String], lo: V3, hi: V3) -> Result<String, String> {
    let lost = || "Отделку стены не перенести на новые части — проём не тронут".to_string();
    struct Src {
        n: V3,
        d: f64,
        c: V3,
        lo: V3,
        hi: V3,
        kv: Vec<(String, String)>,
    }
    let polys = |t: &str| -> Option<Vec<(V3, f64, V3, V3, V3, usize)>> {
        let solid = brushedit::parse(t)?;
        let (faces, _) = brush::solid_faces(&solid);
        Some(
            faces
                .iter()
                .filter(|f| f.verts.len() >= 3)
                .map(|f| {
                    let k = f.verts.len() as f64;
                    let c = [0, 1, 2].map(|a| f.verts.iter().map(|v| v[a]).sum::<f64>() / k);
                    let l = [0, 1, 2].map(|a| f.verts.iter().map(|v| v[a]).fold(f64::MAX, f64::min));
                    let h = [0, 1, 2].map(|a| f.verts.iter().map(|v| v[a]).fold(f64::MIN, f64::max));
                    (f.normal, dot(f.normal, f.verts[0]), c, l, h, f.side_index)
                })
                .collect(),
        )
    };
    let mut src: Vec<Src> = Vec::new();
    for t in sources {
        let kvs = brushedit::side_kvs(t);
        for (n, d, c, l, h, i) in polys(t).ok_or_else(lost)? {
            if let Some(kv) = kvs.get(i) {
                src.push(Src { n, d, c, lo: l, hi: h, kv: kv.clone() });
            }
        }
    }
    let inner = |n: V3, c: V3| {
        let a = (0..3).max_by(|x, y| n[*x].abs().total_cmp(&n[*y].abs())).unwrap();
        c[a] > lo[a] + EPS && c[a] < hi[a] - EPS
    };
    let mut sides = brushedit::side_kvs(text);
    for (n, d, c, flo, fhi, i) in polys(text).ok_or_else(lost)? {
        if !inner(n, c) {
            let a = (0..3).max_by(|x, y| n[*x].abs().total_cmp(&n[*y].abs())).unwrap();
            let looks: std::collections::BTreeSet<(String, String, String)> = src
                .iter()
                .filter(|s| dot(s.n, n) > 0.999 && (s.d - d).abs() < EPS)
                .filter(|s| (0..3).filter(|k| *k != a).all(|k| s.hi[k].min(fhi[k]) - s.lo[k].max(flo[k]) > EPS))
                .map(|s| {
                    let get = |k: &str| s.kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
                    (get("material").to_ascii_uppercase(), get("uaxis"), get("vaxis"))
                })
                .collect();
            if looks.len() > 1 {
                return Err("С одной стороны у стены разная отделка — после сдвига одна закрасила бы другую. Проём не тронут".into());
            }
        }
        let tier = |s: &Src| {
            let plane = (s.d - d).abs() < EPS;
            if plane && (0..3).all(|a| c[a] > s.lo[a] - EPS && c[a] < s.hi[a] + EPS) {
                0
            } else if plane {
                1
            } else if inner(s.n, s.c) == inner(n, c) {
                2
            } else {
                3
            }
        };
        let best = src.iter().filter(|s| dot(s.n, n) > 0.999).min_by(|p, q| {
            tier(p).cmp(&tier(q)).then((p.d - d).abs().total_cmp(&(q.d - d).abs())).then(len(sub(p.c, c)).total_cmp(&len(sub(q.c, c))))
        }).ok_or_else(lost)?;
        let Some(side) = sides.get_mut(i) else { continue };
        for key in ["material", "uaxis", "vaxis", "rotation", "lightmapscale", "smoothing_groups"] {
            let Some(v) = best.kv.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()) else { continue };
            match side.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = v,
                None => side.push((key.to_string(), v)),
            }
        }
    }
    Ok(with_sides(text, &sides))
}

/// The solid under a new id, with new side ids.
pub fn with_new_ids(text: &str, id: u64, fresh: impl FnMut() -> u64) -> String {
    renumbered(text, id, fresh)
}

/// The solid's own id set to `id` and every side given a fresh one.
fn renumbered(text: &str, id: u64, mut fresh: impl FnMut() -> u64) -> String {
    let mut depth = 0i32;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        } else if t.starts_with("\"id\"") && (depth == 1 || depth == 2) {
            let indent = &line[..line.len() - line.trim_start().len()];
            let nl = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
            let v = if depth == 1 { id } else { fresh() };
            out.push_str(&format!("{indent}\"id\" \"{v}\"{nl}"));
            continue;
        }
        out.push_str(line);
    }
    out
}

/// The solid cut by the upright plane through `a` and `b` (Source units; their heights do not matter):
/// the part left of a→b seen from above keeps the solid's id, the right part gets `new_id`. Err(Miss) when
/// the line does not cross the solid.
pub fn clip(text: &str, a: V3, b: V3, new_id: u64, mut fresh: impl FnMut() -> u64) -> Result<(String, String), Refusal> {
    if brushedit::has_disp(text) {
        return Err(Refusal::NoBrush);
    }
    let solid = brushedit::parse(text).ok_or(Refusal::NoBrush)?;
    let (_, planes) = brush::solid_faces(&solid);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l = (dx * dx + dy * dy).sqrt();
    if l < 1.0 {
        return Err(Refusal::Miss);
    }
    let n: V3 = [dy / l, -dx / l, 0.0];
    let sides = brushedit::side_kvs(text);
    let up = [a[0], a[1], a[2] + 64.0];
    let mut side_for = |n: V3, flip: bool| -> Vec<(String, String)> {
        let like = planes.iter().enumerate().filter_map(|(i, p)| p.as_ref().map(|p| (i, dot(p.n, n)))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|(i, _)| i).unwrap_or(0);
        let mut kv = sides[like].clone();
        let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (u, v) = world_axes(n, &get("uaxis"), &get("vaxis"));
        // Source's normal is (p2 - p0) x (p1 - p0): a, up, b faces +n
        let pts = if flip { [a, b, up] } else { [a, up, b] };
        let plane = pts.iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
        let id = fresh().to_string();
        for (k, val) in kv.iter_mut() {
            match k.as_str() {
                "id" => *val = id.clone(),
                "plane" => *val = plane.clone(),
                "uaxis" => *val = u.clone(),
                "vaxis" => *val = v.clone(),
                "rotation" => *val = "0".into(),
                _ => {}
            }
        }
        kv
    };
    let left_side = side_for(n, false);
    let right_side = side_for([-n[0], -n[1], 0.0], true);
    let left = with_extra_side(text, left_side).ok_or(Refusal::Miss)?;
    let right = with_extra_side(text, right_side).ok_or(Refusal::Miss)?;
    // a line along a face leaves one side whole: nothing was cut
    let whole = |t: &str| {
        let (c, o) = (corners(t), corners(text));
        c.len() == o.len() && c.iter().all(|p| o.iter().any(|q| near(*p, *q)))
    };
    if whole(&left) || whole(&right) {
        return Err(Refusal::Miss);
    }
    Ok((left, renumbered(&right, new_id, fresh)))
}

/// Walls `t` thick in place of the solid: every face becomes a slab cut from the solid by the face's plane
/// moved `t` inward. Slabs meet with overlapping corners, as Hammer makes them. The first keeps the solid's
/// id, the rest take `new_id()` and fresh side ids. Err(Thin) when the walls would fill the solid.
pub fn hollow(text: &str, t: f64, mut new_id: impl FnMut() -> u64) -> Result<Vec<String>, Refusal> {
    if brushedit::has_disp(text) {
        return Err(Refusal::NoBrush);
    }
    if t < 1.0 {
        return Err(Refusal::Thin);
    }
    let solid = brushedit::parse(text).ok_or(Refusal::NoBrush)?;
    let (faces, planes) = brush::solid_faces(&solid);
    let sides = brushedit::side_kvs(text);
    let shifted = |i: usize, flip: bool| -> Option<String> {
        let n = planes.get(i)?.as_ref()?.n;
        let plane = sides[i].iter().find(|(k, _)| k == "plane")?.1.clone();
        let mut p = brushedit::plane_points(&format!("\"plane\" \"{plane}\""));
        if p.len() != 3 {
            return None;
        }
        for q in p.iter_mut() {
            *q = [q[0] - n[0] * t, q[1] - n[1] * t, q[2] - n[2] * t];
        }
        if flip {
            p.swap(1, 2);
        }
        Some(p.iter().map(|q| format!("({} {} {})", num(q[0]), num(q[1]), num(q[2]))).collect::<Vec<_>>().join(" "))
    };
    // the space left inside must still be a solid, or there is nothing to hollow
    let inner: Vec<Vec<(String, String)>> = (0..sides.len())
        .map(|i| {
            let mut kv = sides[i].clone();
            if let (Some(p), Some(slot)) = (shifted(i, false), kv.iter_mut().find(|(k, _)| k == "plane")) {
                slot.1 = p;
            }
            kv
        })
        .collect();
    let inside = with_sides(text, &inner);
    if corners(&inside).len() < 4 || !brushedit::parse(&inside).is_some_and(|s| brush::solid_faces(&s).0.len() >= 4) {
        return Err(Refusal::Thin);
    }
    let lo = |c: &[V3], k: usize| c.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
    let hi = |c: &[V3], k: usize| c.iter().map(|p| p[k]).fold(f64::MIN, f64::max);
    let ci = corners(&inside);
    if (0..3).any(|k| hi(&ci, k) - lo(&ci, k) < 1.0) {
        return Err(Refusal::Thin);
    }
    let mut out = Vec::new();
    for f in &faces {
        let i = f.side_index;
        if f.verts.len() < 3 {
            continue;
        }
        let Some(plane) = shifted(i, true) else { continue };
        let mut kv = sides[i].clone();
        for (k, v) in kv.iter_mut() {
            if k == "plane" {
                *v = plane.clone();
            }
        }
        let Some(wall) = with_extra_side(text, kv) else { continue };
        out.push(wall);
    }
    if out.len() < 4 {
        return Err(Refusal::Thin);
    }
    // ids: the first wall is the solid itself, every other one is new and so are its sides
    let first_id = brushedit::key_id(text).unwrap_or(0);
    let mut walls = Vec::new();
    for (k, w) in out.into_iter().enumerate() {
        let id = if k == 0 { first_id } else { new_id() };
        let mut side_ids = Vec::new();
        for _ in 0..brushedit::side_kvs(&w).len() {
            side_ids.push(new_id());
        }
        let mut it = side_ids.into_iter();
        walls.push(renumbered(&w, id, || it.next().unwrap_or(0)));
    }
    Ok(walls)
}

/// Edges of the convex hull of `pts`, as index pairs: two points that share two of its planes.
pub fn point_edges(pts: &[V3]) -> Vec<(usize, usize)> {
    let planes = hull(pts);
    let on = |p: V3| -> Vec<usize> { planes.iter().enumerate().filter(|(_, pl)| (dot(pl.n, p) - pl.d).abs() < EPS).map(|(i, _)| i).collect() };
    let sets: Vec<Vec<usize>> = pts.iter().map(|p| on(*p)).collect();
    let mut out = Vec::new();
    for i in 0..pts.len() {
        for j in i + 1..pts.len() {
            if sets[i].iter().filter(|k| sets[j].contains(k)).count() >= 2 {
                out.push((i, j));
            }
        }
    }
    out
}

/// Shapes the «Блок» tool can draw besides a plain block.
pub const SHAPES: [(&str, &str); 5] = [("block", "Блок"), ("wedge", "Клин"), ("gable", "Двускатная"), ("cylinder", "Цилиндр"), ("spike", "Пирамида")];

/// Corners of a shape filling the box `lo`..`hi`: a wedge rises towards +y («wedge-y», «wedge+x»,
/// «wedge-x» towards the others), a gable has its ridge over the middle along the longer side, a cylinder
/// of `sides` stands in the base's ellipse, a spike has its tip over the middle. Coordinates are whole units.
pub fn shape_points(shape: &str, lo: V3, hi: V3, sides: u32) -> Option<Vec<V3>> {
    let (x0, y0, z0, x1, y1, z1) = (lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]);
    let base = [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]];
    Some(match shape {
        "block" => base.iter().flat_map(|p| [*p, [p[0], p[1], z1]]).collect(),
        "wedge" | "wedge+y" | "wedge-y" | "wedge+x" | "wedge-x" => {
            let mut v = base.to_vec();
            v.extend(match shape {
                "wedge-y" => [[x0, y0, z1], [x1, y0, z1]],
                "wedge+x" => [[x1, y0, z1], [x1, y1, z1]],
                "wedge-x" => [[x0, y0, z1], [x0, y1, z1]],
                _ => [[x0, y1, z1], [x1, y1, z1]],
            });
            v
        }
        "gable" => {
            let mut v = base.to_vec();
            if x1 - x0 >= y1 - y0 {
                let ym = ((y0 + y1) / 2.0).round();
                v.extend([[x0, ym, z1], [x1, ym, z1]]);
            } else {
                let xm = ((x0 + x1) / 2.0).round();
                v.extend([[xm, y0, z1], [xm, y1, z1]]);
            }
            v
        }
        "spike" => {
            let mut v = base.to_vec();
            v.push([((x0 + x1) / 2.0).round(), ((y0 + y1) / 2.0).round(), z1]);
            v
        }
        "cylinder" => {
            let n = sides.clamp(3, 64) as usize;
            let (cx, cy, rx, ry) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
            let mut ring: Vec<[f64; 2]> = Vec::new();
            for k in 0..n {
                // a flat side faces -y, as Hammer starts them
                let a = std::f64::consts::TAU * (k as f64 + 0.5) / n as f64 - std::f64::consts::FRAC_PI_2;
                let p = [(cx + rx * a.cos()).round(), (cy + ry * a.sin()).round()];
                if !ring.iter().any(|q| (q[0] - p[0]).abs() < 0.5 && (q[1] - p[1]).abs() < 0.5) {
                    ring.push(p);
                }
            }
            if ring.len() < 3 {
                return None;
            }
            ring.iter().flat_map(|p| [[p[0], p[1], z0], [p[0], p[1], z1]]).collect()
        }
        _ => return None,
    })
}

/// Sides of `text` whose outward normal passes `pick` go into smoothing group `group`: the engine shades
/// their shared edges round, so the facets of a cylinder read as one curved surface.
pub fn smooth_sides(text: &str, group: u32, pick: impl Fn(V3) -> bool) -> String {
    let mut t = text.to_string();
    for (i, kv) in brushedit::side_kvs(text).iter().enumerate() {
        let Some((_, plane)) = kv.iter().find(|(k, _)| k == "plane") else { continue };
        let p = brushedit::plane_points(plane);
        if p.len() < 3 {
            continue;
        }
        let (a, b) = ([p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]], [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]]);
        // Hammer winds plane points so that (p2 - p0) x (p1 - p0) faces out
        let n = [b[1] * a[2] - b[2] * a[1], b[2] * a[0] - b[0] * a[2], b[0] * a[1] - b[1] * a[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if l > 1e-9 && pick([n[0] / l, n[1] / l, n[2] / l]) {
            t = brushedit::set_side(&t, i, &[("smoothing_groups", group.to_string())]);
        }
    }
    t
}

/// The upright sides of a cylinder, smoothed as one.
pub fn smooth_round(text: &str) -> String {
    smooth_sides(text, 1, |n| n[2].abs() < 0.01)
}

/// A solid wrapped round `pts`, every side in `material` with texture axes lined up with the world.
/// None when the points do not span a volume or one of them would not be a corner.
pub fn solid_from_points(pts: &[V3], material: &str, mut fresh: impl FnMut() -> u64) -> Option<String> {
    let planes = hull(pts);
    if planes.len() < 4 {
        return None;
    }
    // a point rounded off its ring onto a neighbour's side would leave a face that vbsp splits
    if pts.iter().any(|p| planes.iter().filter(|pl| (dot(pl.n, *p) - pl.d).abs() < EPS).count() < 3) {
        return None;
    }
    let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{}\"\n", fresh());
    for pl in &planes {
        let [a, b, c] = plane_points(pl, pts)?;
        let plane = format!("({} {} {}) ({} {} {}) ({} {} {})", num(a[0]), num(a[1]), num(a[2]), num(b[0]), num(b[1]), num(b[2]), num(c[0]), num(c[1]), num(c[2]));
        let (u, v) = world_axes(pl.n, "0.25", "0.25");
        t += &format!(
            "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{material}\"\n\t\t\t\"uaxis\" \"{u}\"\n\t\t\t\"vaxis\" \"{v}\"\n\t\t\t\"rotation\" \"0\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t\t\"smoothing_groups\" \"0\"\n\t\t}}\n",
            fresh()
        );
    }
    t += "\t\teditor\n\t\t{\n\t\t\t\"color\" \"0 180 0\"\n\t\t\t\"visgroupshown\" \"1\"\n\t\t\t\"visgroupautoshown\" \"1\"\n\t\t}\n\t}\n";
    let solid = brushedit::parse(&t)?;
    let (faces, _) = brush::solid_faces(&solid);
    (faces.len() == planes.len() && faces.iter().all(|f| f.verts.len() >= 3)).then_some(t)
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
    fn cylinder_sides_smoothed_caps_not() {
        let mut id = 0;
        let pts = shape_points("cylinder", [0.0, 0.0, 0.0], [128.0, 128.0, 64.0], 12).unwrap();
        let t = smooth_round(&solid_from_points(&pts, "dev/dev_measuregeneric01b", || {
            id += 1;
            id
        })
        .unwrap());
        let groups: Vec<String> = brushedit::side_kvs(&t).iter().map(|kv| kv.iter().find(|(k, _)| k == "smoothing_groups").unwrap().1.clone()).collect();
        assert_eq!(groups.len(), 14);
        assert_eq!(groups.iter().filter(|g| *g == "1").count(), 12, "{groups:?}");
        assert_eq!(groups.iter().filter(|g| *g == "0").count(), 2, "the caps stay sharp");
        assert!(brushedit::parse(&t).is_some());
    }

    #[test]
    fn own_frame_of_plain_and_turned_blocks() {
        let mut n = 10;
        let text = brushedit::box_solid([0.0, 0.0, 0.0], [128.0, 64.0, 32.0], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        let (yaw, size, mid) = own_frame(&text).unwrap();
        assert_eq!(yaw, 0.0);
        assert_eq!(size, [128.0, 64.0, 32.0]);
        assert_eq!(mid, [64.0, 32.0, 16.0]);
        let (from, to) = resized(&text, [200.0, 64.0, 32.0]).unwrap();
        let out = move_corners(&text, &from, &to, || {
            n += 1;
            n
        })
        .unwrap();
        let (yaw, size, mid) = own_frame(&out).unwrap();
        assert_eq!((yaw, size, mid), (0.0, [200.0, 64.0, 32.0], [64.0, 32.0, 16.0]));
        // turned by 30°: the frame reads the turn back and resizes along it
        let pts = shape_points("block", [-64.0, -32.0, 0.0], [64.0, 32.0, 32.0], 4).unwrap();
        let (s, c) = 30f64.to_radians().sin_cos();
        let turned: Vec<V3> = pts.iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]).collect();
        let text = solid_from_points(&turned, "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        })
        .unwrap();
        let (yaw, size, _) = own_frame(&text).unwrap();
        assert!((yaw - 30.0).abs() < 0.01, "{yaw}");
        assert!((size[0] - 128.0).abs() < 0.05 && (size[1] - 64.0).abs() < 0.05, "{size:?}");
        let (from, to) = resized(&text, [128.0, 96.0, 32.0]).unwrap();
        let out = move_corners(&text, &from, &to, || {
            n += 1;
            n
        })
        .unwrap();
        let (yaw, size, mid) = own_frame(&out).unwrap();
        assert!((yaw - 30.0).abs() < 0.01 && (size[1] - 96.0).abs() < 0.05 && mid[0].abs() < 0.05 && mid[1].abs() < 0.05, "{yaw} {size:?} {mid:?}");
    }

    fn boxed(lo: V3, hi: V3, mat: &str, n: &mut u64) -> String {
        brushedit::box_solid(lo, hi, mat, || {
            *n += 1;
            *n
        })
    }

    #[test]
    fn two_boxes_side_by_side_merge_into_one() {
        let mut n = 100;
        let a = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "A/A", &mut n);
        let b = boxed([64.0, 0.0, 0.0], [192.0, 64.0, 64.0], "B/B", &mut n);
        let out = merge(&[a.clone(), b], || {
            n += 1;
            n
        })
        .expect("one box");
        assert_eq!(brushedit::side_kvs(&out).len(), 6);
        assert_eq!(corners(&out).len(), 8);
        assert!((volume(&out).unwrap() - 192.0 * 64.0 * 64.0).abs() < 1e-3);
        assert_eq!(brushedit::key_id(&out), brushedit::key_id(&a));
        // the far end keeps the second box's material
        let mats: Vec<String> = brushedit::side_kvs(&out).iter().filter_map(|kv| kv.iter().find(|(k, _)| k == "material").map(|x| x.1.clone())).collect();
        assert!(mats.contains(&"B/B".to_string()) && mats.contains(&"A/A".to_string()));
    }

    #[test]
    fn a_door_cut_out_of_a_wall_leaves_three_pieces() {
        let mut n = 100;
        let wall = boxed([0.0, 0.0, 0.0], [192.0, 16.0, 128.0], "A/A", &mut n);
        let door = boxed([64.0, -8.0, 0.0], [128.0, 24.0, 96.0], "B/B", &mut n);
        let pieces = subtract(&wall, &door, || {
            n += 1;
            n
        })
        .expect("cut")
        .expect("they overlap");
        assert_eq!(pieces.len(), 3);
        let v: f64 = pieces.iter().map(|p| volume(p).unwrap()).sum();
        assert!((v - (192.0 * 128.0 - 64.0 * 96.0) * 16.0).abs() < 1e-3, "{v}");
        for p in &pieces {
            assert_eq!(corners(p).len(), 8);
            assert!(!p.contains("B/B"), "the pieces keep the wall's material");
        }
    }

    #[test]
    fn subtract_apart_or_into_a_sliver() {
        let mut n = 100;
        let wall = boxed([0.0, 0.0, 0.0], [192.0, 16.0, 128.0], "A/A", &mut n);
        let far = boxed([300.0, 0.0, 0.0], [364.0, 16.0, 128.0], "B/B", &mut n);
        assert_eq!(subtract(&wall, &far, || 0), Ok(None));
        let thin = boxed([0.5, -8.0, 0.0], [64.0, 24.0, 128.0], "B/B", &mut n);
        assert_eq!(subtract(&wall, &thin, || 0), Err(Refusal::Sliver));
        let all = boxed([-8.0, -8.0, -8.0], [200.0, 24.0, 136.0], "B/B", &mut n);
        assert_eq!(subtract(&wall, &all, || 0), Ok(Some(vec![])));
    }

    #[test]
    fn a_gap_a_step_or_an_overlap_is_refused() {
        let mut n = 100;
        let a = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "A/A", &mut n);
        let mut f = || 0;
        let gap = boxed([80.0, 0.0, 0.0], [144.0, 64.0, 64.0], "A/A", &mut n);
        assert_eq!(merge(&[a.clone(), gap], &mut f), Err(Refusal::Apart));
        let step = boxed([64.0, 0.0, 0.0], [128.0, 64.0, 32.0], "A/A", &mut n);
        assert_eq!(merge(&[a.clone(), step], &mut f), Err(Refusal::Apart));
        let over = boxed([32.0, 0.0, 0.0], [96.0, 64.0, 64.0], "A/A", &mut n);
        assert_eq!(merge(&[a, over], &mut f), Err(Refusal::Apart));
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
        // the new slopes take the top's look, laid into themselves: no stretched picture
        let (faces, _) = brush::solid_faces(&brushedit::parse(&out).unwrap());
        let kvs = brushedit::side_kvs(&out);
        for f in &faces {
            let ax = |k: &str| crate::texlay::read_axis(&kvs[f.side_index].iter().find(|(kk, _)| kk == k).unwrap().1).unwrap();
            let ((u, _, su), (v, _, sv)) = (ax("uaxis"), ax("vaxis"));
            assert!(!crate::texlay::stretched(u, v, f.normal), "side {} {:?}", f.side_index, f.normal);
            assert_eq!((su.as_str(), sv.as_str()), ("0.25", "0.25"));
        }
    }

    #[test]
    fn a_slanted_cut_gets_axes_in_its_face() {
        let n = [0.6, 0.0, 0.8];
        let (u, v) = world_axes(n, "[1 0 0 0] 0.5", "[0 -1 0 0] 0.5");
        let (u, _, su) = crate::texlay::read_axis(&u).unwrap();
        let (v, _, _) = crate::texlay::read_axis(&v).unwrap();
        assert!(!crate::texlay::stretched(u, v, n));
        assert_eq!(su, "0.5");
        assert_eq!(world_axes([0.0, 0.0, 1.0], "", ""), ("[1 0 0 0] 0.25".to_string(), "[0 -1 0 0] 0.25".to_string()));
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

    #[test]
    fn clip_halves_a_cube() {
        let t = cube();
        let mut n = 900;
        let (l, r) = clip(&t, [32.0, -10.0, 0.0], [32.0, 80.0, 0.0], 777, || {
            n += 1;
            n
        })
        .expect("cut");
        let xs = |t: &str| {
            let c = corners(t);
            (c.iter().map(|p| p[0]).fold(f64::MAX, f64::min), c.iter().map(|p| p[0]).fold(f64::MIN, f64::max), c.len())
        };
        // a->b runs along +y: left of it is -x
        assert_eq!(xs(&l), (0.0, 32.0, 8));
        assert_eq!(xs(&r), (32.0, 64.0, 8));
        assert!(r.contains("\"id\" \"777\""));
        assert!(!r.contains("\"id\" \"101\""), "the right part has its own id: {r}");
        assert!(l.contains("\"id\" \"101\""));
        assert_eq!(brushedit::side_kvs(&l).len(), 6);
        // a diagonal cut makes two wedges
        let (l, r) = clip(&t, [0.0, 0.0, 0.0], [64.0, 64.0, 0.0], 778, || 5).expect("diagonal");
        assert_eq!((corners(&l).len(), corners(&r).len()), (6, 6));
        assert_eq!(clip(&t, [100.0, 0.0, 0.0], [100.0, 64.0, 0.0], 779, || 5).unwrap_err(), Refusal::Miss);
        assert_eq!(clip(&t, [64.0, 0.0, 0.0], [64.0, 64.0, 0.0], 779, || 5).unwrap_err(), Refusal::Miss);
    }

    #[test]
    fn shapes_close() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [128.0, 96.0, 64.0]);
        let mut n = 0;
        let mut f = || {
            n += 1;
            n
        };
        for (shape, sides, faces, cs) in [("block", 8, 6, 8), ("wedge", 8, 5, 6), ("spike", 8, 5, 5), ("cylinder", 8, 10, 16), ("cylinder", 12, 14, 24), ("cylinder", 3, 5, 6)] {
            let pts = shape_points(shape, lo, hi, sides).unwrap();
            let t = solid_from_points(&pts, "DEV/DEV_MEASUREGENERIC01B", &mut f).unwrap_or_else(|| panic!("{shape} {sides}"));
            assert_eq!(brushedit::side_kvs(&t).len(), faces, "{shape} {sides}: {t}");
            assert_eq!(corners(&t).len(), cs, "{shape} {sides}");
            for c in corners(&t) {
                assert!(c.iter().all(|x| (x - x.round()).abs() < 1e-6), "{shape}: whole units {c:?}");
            }
        }
        assert!(shape_points("arch", lo, hi, 8).is_none());
    }

    #[test]
    fn hollow_makes_six_walls() {
        let t = cube();
        let mut n = 2000;
        let walls = hollow(&t, 16.0, || {
            n += 1;
            n
        })
        .expect("walls");
        assert_eq!(walls.len(), 6);
        assert!(walls[0].contains("\"id\" \"101\""));
        let mut ids = std::collections::HashSet::new();
        for w in &walls {
            assert_eq!(corners(w).len(), 8, "{w}");
            for kv in brushedit::side_kvs(w) {
                let id = kv.iter().find(|(k, _)| k == "id").unwrap().1.clone();
                assert!(ids.insert(id.clone()), "side id {id} twice");
            }
        }
        // the top wall is the upper 16 units
        let top = walls.iter().find(|w| corners(w).iter().all(|c| c[2] >= 48.0 - 1e-6)).expect("top wall");
        assert!(corners(top).iter().any(|c| c[2] == 48.0));
        assert_eq!(hollow(&t, 32.0, || 1).unwrap_err(), Refusal::Thin);
        assert_eq!(hollow(&t, 40.0, || 1).unwrap_err(), Refusal::Thin);
    }
}
