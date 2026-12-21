//! Brush text: identity hash, rigid moves with texture lock, fresh ids.
//! gen/owner_edits.py replays the same moves on every generated map, so the hash and the number
//! formatting here must stay the same as there (solid_key, fmt, transform_solid_text).

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

/// p' = r p + t; `lock` turns the texture axes with the brush and shifts them with the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub r: M3,
    pub t: V3,
    pub lock: bool,
}

const I3: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl Rigid {
    pub fn translate(t: V3) -> Rigid {
        Rigid { r: I3, t, lock: true }
    }

    /// A turn about the vertical through `pivot`. Multiples of 90 degrees come out exact.
    pub fn rot_z(deg: f64, pivot: V3) -> Rigid {
        let q = deg / 90.0;
        let (c, s) = if (q - q.round()).abs() < 1e-9 {
            match (q.round() as i64).rem_euclid(4) {
                0 => (1.0, 0.0),
                1 => (0.0, 1.0),
                2 => (-1.0, 0.0),
                _ => (0.0, -1.0),
            }
        } else {
            let a = deg.to_radians();
            (a.cos(), a.sin())
        };
        let r = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
        let rp = mul(&r, pivot);
        Rigid { r, t: [pivot[0] - rp[0], pivot[1] - rp[1], pivot[2] - rp[2]], lock: true }
    }

    /// `self`, then `next`.
    pub fn then(&self, next: &Rigid) -> Rigid {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = (0..3).map(|k| next.r[i][k] * self.r[k][j]).sum();
            }
        }
        Rigid { r, t: next.point(self.t), lock: self.lock && next.lock }
    }

    pub fn point(&self, p: V3) -> V3 {
        let q = mul(&self.r, p);
        [q[0] + self.t[0], q[1] + self.t[1], q[2] + self.t[2]]
    }

    pub fn dir(&self, d: V3) -> V3 {
        mul(&self.r, d)
    }

    /// Turns space inside out: a mirror, alone or with a turn.
    pub fn mirrors(&self) -> bool {
        let r = &self.r;
        r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0]) + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]) < 0.0
    }

    pub fn is_identity(&self) -> bool {
        self.r == I3 && self.t.iter().all(|c| c.abs() < 1e-9)
    }
}

fn mul(r: &M3, p: V3) -> V3 {
    [
        r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2],
        r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2],
        r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2],
    ]
}

/// `nd` decimals, trailing zeros dropped, no "-0".
pub fn fmt(v: f64, nd: usize) -> String {
    let mut t = format!("{v:.nd$}");
    if t.contains('.') {
        t = t.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if t == "-0" || t.is_empty() { "0".into() } else { t }
}

fn nums(s: &str) -> Vec<f64> {
    s.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '[' || c == ']')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// The three points of a `plane` value.
pub fn plane_points(s: &str) -> Vec<V3> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find('(') {
        let Some(b) = rest[a..].find(')') else { break };
        let v = nums(&rest[a + 1..a + b]);
        if v.len() == 3 {
            out.push([v[0], v[1], v[2]]);
        }
        rest = &rest[a + b + 1..];
    }
    out
}

fn tf_points(m: &Rigid, pts: &[V3], nd: usize) -> String {
    // a mirror turns the winding round, and the plane would face inward: two points swap back
    let mut pts = pts.to_vec();
    if pts.len() == 3 && m.mirrors() {
        pts.swap(1, 2);
    }
    pts.iter()
        .map(|p| {
            let q = m.point(*p);
            format!("({} {} {})", fmt(q[0], nd), fmt(q[1], nd), fmt(q[2], nd))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

const CORNER_EPS: f64 = 0.01;
const CORNER_MAX_SIDES: usize = 64;

/// Per side, three corners of its face spread as far apart as the face allows, in the side's winding;
/// the given points where the brush is not closed. corner_points in owner_edits.py does the same, step
/// for step, so the replay picks the same corners.
pub fn corner_points(planes: &[Vec<V3>]) -> Vec<Vec<V3>> {
    let keep = || planes.to_vec();
    if planes.len() > CORNER_MAX_SIDES || planes.iter().any(|p| p.len() != 3) {
        return keep();
    }
    let mut ns: Vec<(V3, f64)> = Vec::with_capacity(planes.len());
    for p in planes {
        let n = cross(sub(p[0], p[1]), sub(p[2], p[1]));
        let ln = dot(n, n).sqrt();
        if ln < 1e-12 {
            return keep();
        }
        let n = [n[0] / ln, n[1] / ln, n[2] / ln];
        ns.push((n, dot(n, p[1])));
    }
    let k = ns.len();
    let mut verts: Vec<V3> = Vec::new();
    for i in 0..k {
        for j in i + 1..k {
            let cij = cross(ns[i].0, ns[j].0);
            for l in j + 1..k {
                let det = dot(ns[l].0, cij);
                if det.abs() < 1e-9 {
                    continue;
                }
                let cjl = cross(ns[j].0, ns[l].0);
                let cli = cross(ns[l].0, ns[i].0);
                let x: V3 = [0, 1, 2].map(|c| (ns[i].1 * cjl[c] + ns[j].1 * cli[c] + ns[l].1 * cij[c]) / det);
                if ns.iter().any(|(n, d)| dot(*n, x) - d > CORNER_EPS) {
                    continue;
                }
                if verts.iter().any(|v| (0..3).map(|c| (v[c] - x[c]).abs()).fold(0.0, f64::max) < 1e-3) {
                    continue;
                }
                verts.push(x);
            }
        }
    }
    let mut out = Vec::with_capacity(k);
    for ((n, d), pts) in ns.iter().zip(planes) {
        let on: Vec<V3> = verts.iter().copied().filter(|v| (dot(*n, *v) - d).abs() <= CORNER_EPS).collect();
        if on.len() < 3 {
            out.push(pts.clone());
            continue;
        }
        let (mut best, mut a, mut b) = (-1.0, 0, 1);
        for x in 0..on.len() {
            for y in x + 1..on.len() {
                let e = sub(on[y], on[x]);
                if dot(e, e) > best + 1e-6 {
                    (best, a, b) = (dot(e, e), x, y);
                }
            }
        }
        let (mut best, mut c) = (-1.0, usize::MAX);
        let e = sub(on[b], on[a]);
        for z in 0..on.len() {
            if z == a || z == b {
                continue;
            }
            let w = cross(e, sub(on[z], on[a]));
            if dot(w, w) > best + 1e-6 {
                (best, c) = (dot(w, w), z);
            }
        }
        if best < 1e-6 {
            out.push(pts.clone());
            continue;
        }
        let (q0, mut q1, mut q2) = (on[a], on[b], on[c]);
        if dot(cross(sub(q0, q1), sub(q2, q1)), *n) < 0.0 {
            std::mem::swap(&mut q1, &mut q2);
        }
        out.push(vec![q0, q1, q2]);
    }
    out
}

/// Not a quarter turn: the planes are then written through the face corners, with a fourth decimal,
/// so touching faces of different sizes stay within 0.001 of each other.
pub fn free_turn(m: &Rigid) -> bool {
    m.r.iter().flatten().any(|x| *x != -1.0 && *x != 0.0 && *x != 1.0)
}

/// Faces the brush really has: sides whose plane is sound and leaves a polygon of at least three corners.
pub fn face_count(text: &str) -> usize {
    parse(text).map_or(0, |s| crate::brush::solid_faces(&s).0.len())
}

/// "[x y z shift] scale" moved with the brush: the texture stays where it was on the surface.
fn tf_axis(m: &Rigid, s: &str) -> String {
    let Some(close) = s.find(']') else { return s.to_string() };
    let v = nums(&s[..close]);
    let scale_txt = s[close + 1..].trim();
    if v.len() != 4 || scale_txt.is_empty() {
        return s.to_string();
    }
    let scale = scale_txt.parse::<f64>().ok().filter(|x| *x != 0.0).unwrap_or(0.25);
    let d = m.dir([v[0], v[1], v[2]]);
    let shift = v[3] - (d[0] * m.t[0] + d[1] * m.t[1] + d[2] * m.t[2]) / scale;
    format!("[{} {} {} {}] {}", fmt(d[0], 6), fmt(d[1], 6), fmt(d[2], 6), fmt(shift, 3), scale_txt)
}

pub use crate::doc::kv_parts;

/// The brush text with its planes (and, with lock, texture axes) moved; every other byte kept.
pub fn transform(text: &str, m: &Rigid) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let free = free_turn(m);
    let mut corners = if free {
        let planes: Vec<Vec<V3>> = side_values(text, "plane").iter().map(|p| plane_points(p)).collect();
        corner_points(&planes).into_iter()
    } else {
        Vec::new().into_iter()
    };
    let nd = if free { 4 } else { 3 };
    for line in text.split_inclusive('\n') {
        if let Some((ind, k, v, tail)) = kv_parts(line) {
            let nv = match k {
                "plane" => Some(tf_points(m, &corners.next().unwrap_or_else(|| plane_points(v)), nd)),
                "uaxis" | "vaxis" if m.lock => Some(tf_axis(m, v)),
                _ => None,
            };
            if let Some(nv) = nv {
                out.push_str(&format!("{ind}\"{k}\" \"{nv}\"{tail}"));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

/// Keyvalues of each side, in order: (key, value) pairs straight from the text.
pub fn side_kvs(text: &str) -> Vec<Vec<(String, String)>> {
    let mut out: Vec<Vec<(String, String)>> = Vec::new();
    let mut depth = 0i32;
    let mut pending_side = false;
    let mut in_side = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "{" {
            depth += 1;
            if pending_side && depth == 2 {
                in_side = true;
                out.push(Vec::new());
            }
            pending_side = false;
            continue;
        }
        if t == "}" {
            if in_side && depth == 2 {
                in_side = false;
            }
            depth -= 1;
            continue;
        }
        pending_side = depth == 1 && t == "side";
        if in_side && depth == 2 {
            if let Some((_, k, v, _)) = kv_parts(line) {
                out.last_mut().unwrap().push((k.to_string(), v.to_string()));
            }
        }
    }
    out
}

/// The brush text with keys of side `idx` set; a key the side lacks goes after its last keyvalue.
/// Every other byte is kept.
pub fn set_side(text: &str, idx: usize, set: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut depth = 0i32;
    let mut pending_side = false;
    let mut side = -1i64;
    let mut done: Vec<bool> = vec![false; set.len()];
    let mut last_kv_end: Option<(usize, String, String)> = None; // (pos in out, indent, newline)
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
            if pending_side && depth == 2 {
                side += 1;
            }
            pending_side = false;
            out.push_str(line);
            continue;
        }
        if t == "}" {
            if depth == 2 && side == idx as i64 {
                // keys the side did not have yet
                if let Some((pos, ind, nl)) = last_kv_end.take() {
                    let mut add = String::new();
                    for (i, (k, v)) in set.iter().enumerate() {
                        if !done[i] {
                            add.push_str(&format!("{ind}\"{k}\" \"{v}\"{nl}"));
                            done[i] = true;
                        }
                    }
                    out.insert_str(pos, &add);
                }
            }
            depth -= 1;
            out.push_str(line);
            continue;
        }
        pending_side = depth == 1 && t == "side";
        if depth == 2 && side == idx as i64 {
            if let Some((ind, k, _, tail)) = kv_parts(line) {
                if let Some(i) = set.iter().position(|(sk, _)| *sk == k) {
                    out.push_str(&format!("{ind}\"{k}\" \"{}\"{tail}", set[i].1));
                    done[i] = true;
                } else {
                    out.push_str(line);
                }
                let nl = if line.ends_with("\r\n") { "\r\n" } else { "\n" };
                last_kv_end = Some((out.len(), ind.to_string(), nl.to_string()));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

pub fn fnv64(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct SolidKey {
    pub hash: String,
    pub mats: Vec<String>,
    pub sides: usize,
    pub center: V3,
    pub size: V3,
    pub disp: bool,
}

pub(crate) fn side_values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    text.lines().filter_map(|l| kv_parts(l)).filter(|(_, k, _, _)| *k == key).map(|(_, _, v, _)| v).collect()
}

/// Same as solid_key in owner_edits.py: hash of the sorted sides (material, plane points to 0.01).
pub fn key(text: &str) -> SolidKey {
    let planes = side_values(text, "plane");
    let mats = side_values(text, "material");
    let mut canon = Vec::new();
    let mut pts = Vec::new();
    let mut set = std::collections::BTreeSet::new();
    for (p, m) in planes.iter().zip(mats.iter()) {
        let up = m.to_ascii_uppercase();
        let pp = plane_points(p);
        let h: Vec<String> = pp.iter().flat_map(|q| q.iter()).map(|c| format!("{}", (c * 100.0 + 0.5).floor() as i64)).collect();
        canon.push(format!("{}|{}", up.to_ascii_lowercase(), h.join(",")));
        pts.extend(pp);
        set.insert(up);
    }
    canon.sort();
    if pts.is_empty() {
        pts.push([0.0; 3]);
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    SolidKey {
        hash: fnv64(&canon.join(";")),
        mats: set.into_iter().collect(),
        sides: canon.len(),
        center: [r2((lo[0] + hi[0]) / 2.0), r2((lo[1] + hi[1]) / 2.0), r2((lo[2] + hi[2]) / 2.0)],
        size: [r2(hi[0] - lo[0]), r2(hi[1] - lo[1]), r2(hi[2] - lo[2])],
        disp: has_disp(text),
    }
}

/// An axis-aligned block between two Source corners, as Hammer writes one: planes wound so the normal faces
/// out, world-aligned texture axes at 0.25 scale. Ids come from `fresh`: the solid first, then its six sides.
pub fn box_solid(lo: V3, hi: V3, material: &str, mut fresh: impl FnMut() -> u64) -> String {
    let (x0, y0, z0) = (lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2]));
    let (x1, y1, z1) = (lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2]));
    let p = |x: f64, y: f64, z: f64| format!("({} {} {})", fmt(x, 3), fmt(y, 3), fmt(z, 3));
    let floor = ("[1 0 0 0] 0.25", "[0 -1 0 0] 0.25");
    let side_x = ("[0 1 0 0] 0.25", "[0 0 -1 0] 0.25");
    let side_y = ("[1 0 0 0] 0.25", "[0 0 -1 0] 0.25");
    let faces = [
        (format!("{} {} {}", p(x0, y1, z1), p(x1, y1, z1), p(x1, y0, z1)), floor),
        (format!("{} {} {}", p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0)), floor),
        (format!("{} {} {}", p(x0, y1, z1), p(x0, y0, z1), p(x0, y0, z0)), side_x),
        (format!("{} {} {}", p(x1, y1, z0), p(x1, y0, z0), p(x1, y0, z1)), side_x),
        (format!("{} {} {}", p(x1, y1, z1), p(x0, y1, z1), p(x0, y1, z0)), side_y),
        (format!("{} {} {}", p(x1, y0, z0), p(x0, y0, z0), p(x0, y0, z1)), side_y),
    ];
    let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{}\"\n", fresh());
    for (plane, (u, v)) in faces {
        t += &format!(
            "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{material}\"\n\t\t\t\"uaxis\" \"{u}\"\n\t\t\t\"vaxis\" \"{v}\"\n\t\t\t\"rotation\" \"0\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t\t\"smoothing_groups\" \"0\"\n\t\t}}\n",
            fresh()
        );
    }
    t += "\t\teditor\n\t\t{\n\t\t\t\"color\" \"0 180 0\"\n\t\t\t\"visgroupshown\" \"1\"\n\t\t\t\"visgroupautoshown\" \"1\"\n\t\t}\n\t}\n";
    t
}

/// The solid's own id: the first `"id"` line of the text.
pub fn key_id(text: &str) -> Option<u64> {
    text.lines().find_map(|l| kv_parts(l).filter(|p| p.1 == "id").and_then(|p| p.2.parse().ok()))
}

/// The solid with side `side` pushed `dist` units along its outward normal (negative pulls it in). None when
/// the side has no face, or when afterwards any side would lose its face: the block would turn inside out or
/// another side would be cut away.
pub fn move_face(text: &str, side: usize, dist: f64) -> Option<String> {
    let solid = parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let n = faces.iter().find(|f| f.side_index == side)?.normal;
    let sides = side_kvs(text);
    let plane = sides.get(side)?.iter().find(|(k, _)| k == "plane")?.1.clone();
    let pts = plane_points(&format!("\"plane\" \"{plane}\""));
    if pts.len() != 3 {
        return None;
    }
    let moved: Vec<String> = pts.iter().map(|p| format!("({} {} {})", fmt(p[0] + n[0] * dist, 3), fmt(p[1] + n[1] * dist, 3), fmt(p[2] + n[2] * dist, 3))).collect();
    let out = set_side(text, side, &[("plane", moved.join(" "))]);
    let after = parse(&out)?;
    let (faces, _) = crate::brush::solid_faces(&after);
    let whole = (0..sides.len()).all(|i| faces.iter().any(|f| f.side_index == i && f.verts.len() >= 3));
    whole.then_some(out)
}

/// Sides whose face looks along `n`, within about a degree.
pub fn facing(text: &str, n: [f64; 3]) -> Vec<usize> {
    let Some(solid) = parse(text) else { return Vec::new() };
    let (faces, _) = crate::brush::solid_faces(&solid);
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
    faces.iter().filter(|f| (f.normal[0] as f64 * n[0] + f.normal[1] as f64 * n[1] + f.normal[2] as f64 * n[2]) / l > 0.9998).map(|f| f.side_index).collect()
}

/// The solid with every side that faces `n` pushed `dist` units along `n`. An outline edge split into two
/// nearly parallel sides moves as one: pushed alone, either would be cut away by the other.
/// None when no side faces `n`, or when a side would lose its face.
pub fn push_out(text: &str, n: [f64; 3], dist: f64) -> Option<String> {
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
    let n = [n[0] / l, n[1] / l, n[2] / l];
    let facing = facing(text, n);
    if facing.is_empty() {
        return None;
    }
    let sides = side_kvs(text);
    let mut out = text.to_string();
    for &side in &facing {
        let plane = sides.get(side)?.iter().find(|(k, _)| k == "plane")?.1.clone();
        let pts = plane_points(&format!("\"plane\" \"{plane}\""));
        if pts.len() != 3 {
            return None;
        }
        let moved: Vec<String> = pts.iter().map(|p| format!("({} {} {})", fmt(p[0] + n[0] * dist, 3), fmt(p[1] + n[1] * dist, 3), fmt(p[2] + n[2] * dist, 3))).collect();
        out = set_side(&out, side, &[("plane", moved.join(" "))]);
    }
    let after = parse(&out)?;
    let (faces, _) = crate::brush::solid_faces(&after);
    (0..sides.len()).all(|i| faces.iter().any(|f| f.side_index == i && f.verts.len() >= 3)).then_some(out)
}

pub fn has_disp(text: &str) -> bool {
    text.lines().any(|l| l.trim() == "dispinfo")
}

/// Every `"id"` value replaced by a fresh one (the brush and its sides), for a copy.
pub fn renumber(text: &str, mut fresh: impl FnMut() -> u64) -> (String, u64) {
    let mut out = String::with_capacity(text.len());
    let mut first = None;
    for line in text.split_inclusive('\n') {
        if let Some((ind, "id", _, tail)) = kv_parts(line) {
            let id = fresh();
            first.get_or_insert(id);
            out.push_str(&format!("{ind}\"id\" \"{id}\"{tail}"));
        } else {
            out.push_str(line);
        }
    }
    (out, first.unwrap_or(0))
}

/// The brush as the VMF crate reads it, for meshing.
pub fn parse(text: &str) -> Option<source_vmf::prelude::Solid> {
    let doc = format!("world\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n{text}}}\n");
    let v = source_vmf::prelude::VmfFile::parse(&doc).ok()?;
    v.world.solids.into_iter().next()
}

/// Every plane point of the brush is on a whole unit.
/// Plane coordinates that are whole numbers, and all of them.
pub fn integer_coords(text: &str) -> (usize, usize) {
    let mut n = (0, 0);
    for p in side_values(text, "plane") {
        for c in plane_points(&p).iter().flatten() {
            n.1 += 1;
            if (c - c.round()).abs() < 1e-9 {
                n.0 += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "\tsolid\n\t{\n\t\t\"id\" \"16360\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"16361\"\n\t\t\t\"plane\" \"(-8948 11738 636) (-8780 11738 636) (-8804.504 11850 636)\"\n\t\t\t\"material\" \"TOOLS/TOOLSNODRAW\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"16362\"\n\t\t\t\"plane\" \"(-8948 11850 600) (-8780 11850 600) (-8780.005 11738 600)\"\n\t\t\t\"material\" \"Wood/WoodWall009a\"\n\t\t\t\"uaxis\" \"[1 0 0 12.5] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 -3] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t}\n\t}\n";

    #[test]
    fn box_solid_closes() {
        let mut n = 100;
        let t = box_solid([0.0, 0.0, 0.0], [64.0, 32.0, 16.0], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        assert_eq!(key_id(&t), Some(101));
        let planes: Vec<Vec<V3>> = t.lines().filter(|l| l.contains("\"plane\"")).map(plane_points).collect();
        assert_eq!(planes.len(), 6);
        // every plane meets the other five at real corners of the block, so all planes face out
        let size = [64.0, 32.0, 16.0];
        let corners = corner_points(&planes);
        assert_eq!(corners.len(), 6);
        for p in corners.iter().flatten() {
            assert!((0..3).all(|k| p[k].abs() < 1e-9 || (p[k] - size[k]).abs() < 1e-9), "{corners:?}");
        }
        assert!(parse(&t).is_some());
    }

    #[test]
    fn an_edge_split_in_two_moves_out_as_one() {
        // the west edge is two sides a tenth of a degree apart
        let side = |p: &str| format!("	side
	{{
		\"id\" \"1\"
		\"plane\" \"{p}\"
		\"material\" \"A\"
		\"uaxis\" \"[1 0 0 0] 0.25\"
		\"vaxis\" \"[0 -1 0 0] 0.25\"
	}}
");
        let planes = [
            "(0 0 16) (0 512 16) (512 512 16)",
            "(0 0 0) (512 0 0) (512 512 0)",
            "(0 512 16) (0 256 16) (0 256 0)",
            "(0 256 16) (0.5 0 16) (0.5 0 0)",
            "(0.5 0 16) (512 0 16) (512 0 0)",
            "(512 0 16) (512 512 16) (512 512 0)",
            "(512 512 16) (0 512 16) (0 512 0)",
        ];
        let t = format!("solid
{{
	\"id\" \"9\"
{}}}
", planes.iter().map(|p| side(p)).collect::<String>());
        let (faces, _) = crate::brush::solid_faces(&parse(&t).unwrap());
        assert_eq!(faces.len(), 7);
        assert_eq!(facing(&t, [-1.0, 0.0, 0.0]), vec![2, 3]);
        assert!(move_face(&t, 2, 12.0).is_none());
        let out = push_out(&t, [-1.0, 0.0, 0.0], 12.0).expect("both sides move");
        assert!(out.contains("(-12 512 16) (-12 256 16) (-12 256 0)") && out.contains("(-12 256 16) (-11.5 0 16) (-11.5 0 0)"), "{out}");
        assert!(push_out(&t, [0.0, 0.7, 0.7], 4.0).is_none());
    }

    #[test]
    fn move_face_keeps_a_closed_block() {
        let mut n = 0;
        let t = box_solid([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        // side 0 is the top: up by 32
        let up = move_face(&t, 0, 32.0).expect("taller");
        assert!(up.contains("(0 64 96) (64 64 96) (64 0 96)"), "{up}");
        // pulled down past the bottom, the block would turn inside out
        assert!(move_face(&t, 0, -64.0).is_none());
        assert!(move_face(&t, 0, -80.0).is_none());
        assert!(move_face(&t, 0, -63.0).is_some());
        assert!(move_face(&t, 9, 8.0).is_none());
    }

    // values from owner_edits.py on the same text
    #[test]
    fn same_as_generator_side() {
        let k = key(S);
        assert_eq!(k.hash, "bf60cff7014e41f9");
        assert_eq!(k.mats, vec!["TOOLS/TOOLSNODRAW".to_string(), "WOOD/WOODWALL009A".to_string()]);
        assert_eq!(k.center, [-8864.0, 11794.0, 618.0]);
        let m = Rigid { r: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], t: [100.0, -50.0, 8.0], lock: true };
        let t = transform(S, &m);
        assert!(t.contains("\"plane\" \"(-11638 -8998 644) (-11638 -8830 644) (-11750 -8854.504 644)\""));
        assert!(t.contains("\"uaxis\" \"[0 1 0 212.5] 0.25\""));
        assert!(t.contains("\"vaxis\" \"[1 0 0 -403] 0.25\""));
        let a = 17f64.to_radians();
        let m = Rigid { r: [[a.cos(), -a.sin(), 0.0], [a.sin(), a.cos(), 0.0], [0.0, 0.0, 1.0]], t: [3.5, 0.0, 0.0], lock: true };
        let t = transform(S, &m);
        assert!(t.contains("\"plane\" \"(-12018.1197 8716.0693 600) (-11857.4605 8765.1878 600) (-11824.7196 8658.0802 600)\""), "{t}");
        assert!(t.contains("\"uaxis\" \"[0.956305 0.292372 0 -0.888] 0.25\""));
    }

    // a closed 512x64x64 box whose top was written through a tiny triangle; values from owner_edits.py
    #[test]
    fn free_turn_goes_through_corners() {
        let planes = [
            "(0 1 64) (1 1 64) (1 0 64)",
            "(0 0 0) (1 0 0) (1 1 0)",
            "(0 64 64) (0 0 64) (0 0 0)",
            "(512 64 0) (512 0 0) (512 0 64)",
            "(64 64 64) (0 64 64) (0 64 0)",
            "(64 0 0) (0 0 0) (0 0 64)",
        ];
        let mut b = String::from("\tsolid\n\t{\n\t\t\"id\" \"5\"\n");
        for (i, p) in planes.iter().enumerate() {
            b += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"DEV/X\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n", i + 6);
        }
        b += "\t}\n";
        let a = 17f64.to_radians();
        let m = Rigid { r: [[a.cos(), -a.sin(), 0.0], [a.sin(), a.cos(), 0.0], [0.0, 0.0, 1.0]], t: [3.5, 0.0, 0.0], lock: true };
        let got = side_values(&transform(&b, &m), "plane").into_iter().map(String::from).collect::<Vec<_>>();
        assert_eq!(
            got,
            [
                "(-15.2118 61.2035 64) (493.128 149.6943 64) (3.5 0 64)",
                "(-15.2118 61.2035 0) (3.5 0 0) (493.128 149.6943 0)",
                "(-15.2118 61.2035 64) (3.5 0 64) (3.5 0 0)",
                "(474.4162 210.8978 64) (493.128 149.6943 0) (493.128 149.6943 64)",
                "(-15.2118 61.2035 64) (474.4162 210.8978 0) (474.4162 210.8978 64)",
                "(3.5 0 64) (493.128 149.6943 64) (493.128 149.6943 0)",
            ]
        );
        // a quarter turn keeps the written points
        let q = transform(&b, &Rigid::rot_z(90.0, [0.0, 0.0, 0.0]));
        assert!(q.contains("\"plane\" \"(-1 0 64) (-1 1 64) (0 1 64)\""), "{q}");
    }

    #[test]
    fn a_mirrored_brush_keeps_its_planes_facing_out() {
        let b = box_solid([0.0, 0.0, 0.0], [64.0, 32.0, 16.0], "DEV/X", {
            let mut n = 0;
            move || {
                n += 1;
                n
            }
        });
        let facing = |text: &str, c: V3| -> Vec<f64> {
            side_values(text, "plane")
                .iter()
                .map(|p| {
                    let q = plane_points(p);
                    let n = cross(sub(q[0], q[1]), sub(q[2], q[1]));
                    dot(n, sub(c, q[1])).signum()
                })
                .collect()
        };
        let before = facing(&b, [32.0, 16.0, 8.0]);
        for k in 0..3 {
            let mut r = I3;
            r[k][k] = -1.0;
            let mut t = [0.0; 3];
            t[k] = 200.0;
            let m = Rigid { r, t, lock: true };
            assert!(m.mirrors());
            let c = m.point([32.0, 16.0, 8.0]);
            let after = transform(&b, &m);
            assert_eq!(facing(&after, c), before, "axis {k}: {after}");
            // the texture stays where it was on each face
            let (u0, u1) = (nums(side_values(&b, "uaxis")[0]), nums(side_values(&after, "uaxis")[0]));
            let p = [10.0, 20.0, 16.0];
            let q = m.point(p);
            let s0 = (p[0] * u0[0] + p[1] * u0[1] + p[2] * u0[2]) / u0[4] + u0[3];
            let s1 = (q[0] * u1[0] + q[1] * u1[1] + q[2] * u1[2]) / u1[4] + u1[3];
            assert!((s0 - s1).abs() < 1e-3, "{s0} {s1}");
        }
        assert!(!Rigid::rot_z(90.0, [0.0; 3]).mirrors());
    }

    #[test]
    fn quarter_turns_exact() {
        let m = Rigid::rot_z(90.0, [16.0, 8.0, 0.0]);
        assert_eq!(m.r, [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let back = m.then(&Rigid::rot_z(-90.0, [16.0, 8.0, 0.0]));
        assert!(back.is_identity());
        let t = transform(S, &Rigid::rot_z(270.0, [-8864.0, 11794.0, 0.0]));
        let planes = side_values(&t, "plane");
        // integer points of the source stay integer
        assert!(planes[0].starts_with("(") && !plane_points(planes[0])[0].iter().any(|c| c.fract() != 0.0));
    }

    #[test]
    fn lock_keeps_texture_on_surface() {
        let m = Rigid::rot_z(17.0, [100.0, 50.0, 0.0]).then(&Rigid::translate([33.0, -7.0, 12.0]));
        let t = transform(S, &m);
        let ua0 = nums(side_values(S, "uaxis")[1]);
        let ua1 = nums(side_values(&t, "uaxis")[1]);
        let p = [-8900.0, 11800.0, 600.0];
        let q = m.point(p);
        let s0 = (p[0] * ua0[0] + p[1] * ua0[1] + p[2] * ua0[2]) / ua0[4] + ua0[3];
        let s1 = (q[0] * ua1[0] + q[1] * ua1[1] + q[2] * ua1[2]) / ua1[4] + ua1[3];
        assert!((s0 - s1).abs() < 0.2, "{s0} {s1}");
    }

    #[test]
    fn copies_get_fresh_ids() {
        let mut n = 100;
        let (t, first) = renumber(S, || {
            n += 1;
            n
        });
        assert_eq!(first, 101);
        assert!(t.contains("\"id\" \"103\"") && !t.contains("16361"));
        assert_eq!(key(&t).hash, key(S).hash);
        assert!(parse(&t).is_some_and(|s| s.sides.len() == 2));
    }
}
