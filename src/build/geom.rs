//! Geometry of built parts: wall centrelines into convex prisms, joints between walls, openings cut
//! out of a wall, slabs, and the brush text. Pure functions; Source units, z up.

pub type V2 = [f64; 2];
pub type V3 = [f64; 3];

pub const NODRAW: &str = "TOOLS/TOOLSNODRAW";
pub const TEX_SCALE: f64 = 0.25;
/// Endpoints this close are one joint.
pub const JOIN_EPS: f64 = 0.5;
/// Narrowest pier between openings or next to a wall end, and the thinnest piece above or below one.
pub const MIN_PIECE: f64 = 4.0;
/// Below this angle between two walls a mitre would be a long spike: the ends stay square.
const MIN_MITRE_DEG: f64 = 25.0;

pub fn sub2(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn add2(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn mul2(a: V2, s: f64) -> V2 {
    [a[0] * s, a[1] * s]
}
pub fn dot2(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn len2(a: V2) -> f64 {
    dot2(a, a).sqrt()
}
pub fn unit2(a: V2) -> V2 {
    let l = len2(a);
    if l < 1e-12 { [0.0, 0.0] } else { [a[0] / l, a[1] / l] }
}
/// Turned a quarter to the left.
pub fn left(a: V2) -> V2 {
    [-a[1], a[0]]
}
pub fn cross2(a: V2, b: V2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn unit3(a: V3) -> V3 {
    let l = dot3(a, a).sqrt();
    if l < 1e-12 { a } else { [a[0] / l, a[1] / l, a[2] / l] }
}

/// Distance from `p` to the segment a–b, and where along it (0..1) the nearest point is.
pub fn seg_dist(p: V2, a: V2, b: V2) -> (f64, f64) {
    let ab = sub2(b, a);
    let l2 = dot2(ab, ab);
    let t = if l2 < 1e-12 { 0.0 } else { (dot2(sub2(p, a), ab) / l2).clamp(0.0, 1.0) };
    (len2(sub2(p, add2(a, mul2(ab, t)))), t)
}

// ------------------------------------------------------------------------------------------ parts

#[derive(Clone, Debug, PartialEq)]
pub struct Mats {
    pub out: String,
    pub inn: String,
    pub edge: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    /// door, window, arch: what the card calls it.
    pub kind: String,
    /// Centre along the wall from `a`.
    pub at: f64,
    pub w: f64,
    /// Bottom above the wall's base, and height.
    pub z0: f64,
    pub h: f64,
    pub arch: bool,
    /// A door, window or gate leaf model stands in it.
    pub leaf: bool,
    /// The leaf stands turned round, hinge at the other side: what a mirror makes of it, since a model
    /// cannot be mirrored.
    pub flip: bool,
}

impl Opening {
    pub fn u0(&self) -> f64 {
        self.at - self.w / 2.0
    }
    pub fn u1(&self) -> f64 {
        self.at + self.w / 2.0
    }
}

/// A straight wall: centreline a–b, buried bottom, floor level (`base`), top, thickness.
/// Looking from a to b, the inner side is on the left.
#[derive(Clone, Debug, PartialEq)]
pub struct Wall {
    pub a: V2,
    pub b: V2,
    pub bottom: f64,
    pub base: f64,
    pub top: f64,
    pub t: f64,
    pub mats: Mats,
    pub openings: Vec<Opening>,
    /// Battlements: merlon height above the top (the walkway), 0 for none.
    pub crenel: f64,
}

/// Merlons along a battlement: width and the gap between them.
pub const MERLON_W: f64 = 24.0;
pub const CRENEL_GAP: f64 = 16.0;

impl Wall {
    pub fn dir(&self) -> V2 {
        unit2(sub2(self.b, self.a))
    }
    pub fn len(&self) -> f64 {
        len2(sub2(self.b, self.a))
    }
    pub fn normal(&self) -> V2 {
        left(self.dir())
    }
    pub fn end(&self, k: usize) -> V2 {
        if k == 0 { self.a } else { self.b }
    }
    /// Direction from end `k` into the wall.
    pub fn leaving(&self, k: usize) -> V2 {
        if k == 0 { self.dir() } else { mul2(self.dir(), -1.0) }
    }
    fn overlaps_z(&self, o: &Wall) -> bool {
        self.bottom < o.top && o.bottom < self.top
    }
}

/// Two walls on the same line over a stretch: one would stand inside the other.
pub fn lies_along(w: &Wall, o: &Wall) -> bool {
    if !w.overlaps_z(o) {
        return false;
    }
    let (dw, d_o) = (w.dir(), o.dir());
    if cross2(dw, d_o).abs() > 0.02 {
        return false;
    }
    if dot2(sub2(w.a, o.a), o.normal()).abs() >= (w.t + o.t) / 2.0 - 0.01 {
        return false;
    }
    let s0 = dot2(sub2(w.a, o.a), d_o);
    let s1 = dot2(sub2(w.b, o.a), d_o);
    let (lo, hi) = (s0.min(s1), s0.max(s1));
    hi.min(o.len()) - lo.max(0.0) > 1.0
}

/// How a wall end is cut: the wall keeps dot(x - q, m) <= 0. `contact`: the cut face touches another
/// wall and is never seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndCut {
    pub q: V2,
    pub m: V2,
    pub contact: bool,
    /// Stops against another wall's face (a T).
    pub butt: bool,
}

fn free_end(w: &Wall, k: usize) -> EndCut {
    EndCut { q: w.end(k), m: mul2(w.leaving(k), -1.0), contact: false, butt: false }
}

/// The cut where wall `i` stops against the face of wall `j` that runs through its end point.
fn butt(walls: &[Wall], i: usize, k: usize, j: usize) -> EndCut {
    let (w, o) = (&walls[i], &walls[j]);
    let p = w.end(k);
    let n = o.normal();
    let inside = add2(p, w.leaving(k));
    let side = if dot2(sub2(inside, o.a), n) >= 0.0 { 1.0 } else { -1.0 };
    EndCut { q: add2(o.a, mul2(n, side * o.t / 2.0)), m: mul2(n, -side), contact: true, butt: true }
}

fn mitre(walls: &[Wall], i: usize, k: usize, other: V2) -> EndCut {
    let w = &walls[i];
    let p = w.end(k);
    let li = w.leaving(k);
    let s = add2(li, other);
    if len2(s) < 1e-6 {
        // straight on: a square end against the next wall's square end
        return EndCut { q: p, m: mul2(li, -1.0), contact: true, butt: false };
    }
    let b = unit2(s);
    let mut m = left(b);
    if dot2(m, li) > 0.0 {
        m = mul2(m, -1.0);
    }
    EndCut { q: p, m, contact: true, butt: false }
}

/// End cuts of every wall from the walls around it: two walls meeting at an end are mitred, a wall
/// ending on another one's side or at a straight pair stops against its face, a lone end is square.
pub fn joints(walls: &[Wall]) -> Vec<[EndCut; 2]> {
    let mut out = Vec::with_capacity(walls.len());
    for i in 0..walls.len() {
        let w = &walls[i];
        let mut cuts = [free_end(w, 0), free_end(w, 1)];
        for k in 0..2 {
            let p = w.end(k);
            let mut at_end: Vec<(usize, V2)> = Vec::new();
            let mut through: Option<usize> = None;
            for (j, o) in walls.iter().enumerate() {
                if j == i || !w.overlaps_z(o) || o.len() < 1e-6 {
                    continue;
                }
                let mut hit_end = false;
                for e in 0..2 {
                    if len2(sub2(o.end(e), p)) < JOIN_EPS {
                        at_end.push((j, o.leaving(e)));
                        hit_end = true;
                    }
                }
                if !hit_end {
                    let (d, t) = seg_dist(p, o.a, o.b);
                    let l = o.len();
                    if d < JOIN_EPS && t * l > JOIN_EPS && (1.0 - t) * l > JOIN_EPS {
                        through = Some(j);
                    }
                }
            }
            let li = w.leaving(k);
            cuts[k] = if let Some(j) = through {
                butt(walls, i, k, j)
            } else if at_end.len() == 1 {
                let (_, lj) = at_end[0];
                let ang = dot2(li, lj).clamp(-1.0, 1.0).acos().to_degrees();
                if ang < MIN_MITRE_DEG { free_end(w, k) } else { mitre(walls, i, k, lj) }
            } else if at_end.len() >= 2 {
                // the most nearly straight pair runs through; the others stop against it
                let mut all: Vec<(usize, V2)> = vec![(i, li)];
                all.extend(at_end.iter().copied());
                let mut best: Option<(usize, usize, f64)> = None;
                for x in 0..all.len() {
                    for y in x + 1..all.len() {
                        let c = dot2(all[x].1, all[y].1);
                        if best.is_none_or(|b| c < b.2) {
                            best = Some((x, y, c));
                        }
                    }
                }
                match best {
                    Some((x, y, c)) if c < -0.95 => {
                        if all[x].0 == i || all[y].0 == i {
                            EndCut { q: p, m: mul2(li, -1.0), contact: true, butt: false }
                        } else {
                            butt(walls, i, k, all[x].0)
                        }
                    }
                    _ => free_end(w, k),
                }
            } else {
                free_end(w, k)
            };
        }
        out.push(cuts);
    }
    out
}

/// Texture offset along each wall (units at its `a`), carried on along chains so the pattern runs on
/// round a corner.
pub fn tex_offsets(walls: &[Wall]) -> Vec<f64> {
    let n = walls.len();
    let mut off: Vec<Option<f64>> = vec![None; n];
    for s in 0..n {
        if off[s].is_some() {
            continue;
        }
        // walk back to the first wall of this chain
        let mut first = s;
        let mut seen = vec![];
        while let Some(p) = (0..n).find(|&j| j != first && !seen.contains(&j) && len2(sub2(walls[j].b, walls[first].a)) < JOIN_EPS && off[j].is_none()) {
            if p == s {
                // a closed loop starts where it was entered
                first = s;
                break;
            }
            first = p;
            seen.push(p);
        }
        let mut cur = first;
        let mut u = 0.0;
        loop {
            off[cur] = Some(u);
            u += walls[cur].len();
            let Some(nx) = (0..n).find(|&j| off[j].is_none() && len2(sub2(walls[j].a, walls[cur].b)) < JOIN_EPS) else { break };
            cur = nx;
        }
    }
    off.into_iter().map(|o| o.unwrap_or(0.0)).collect()
}

// ------------------------------------------------------------------------------------------ prisms

/// What a face of a piece is, for its material and mapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lab {
    Outer,
    Inner,
    End { contact: bool },
    Cut { reveal: bool },
    /// Side of a slab.
    Rim,
}

/// z = c + g·p over the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZPlane {
    pub c: f64,
    pub g: V2,
}

impl ZPlane {
    pub fn flat(z: f64) -> ZPlane {
        ZPlane { c: z, g: [0.0, 0.0] }
    }
    pub fn at(&self, p: V2) -> f64 {
        self.c + dot2(self.g, p)
    }
    fn is_flat(&self) -> bool {
        self.g[0].abs() < 1e-12 && self.g[1].abs() < 1e-12
    }
}

/// A convex prism: plan polygon (counter-clockwise from above, each point with the label of the edge
/// leaving it), bottom and top planes and their materials.
#[derive(Clone, Debug)]
pub struct Piece {
    pub poly: Vec<(V2, Lab)>,
    pub lo: ZPlane,
    pub hi: ZPlane,
    pub lo_mat: String,
    pub hi_mat: String,
}

/// Keeps the part of a convex polygon with dot(p - q, m) <= 0; the new edge gets `lab`.
pub fn clip_poly<L: Copy>(poly: &[(V2, L)], q: V2, m: V2, lab: L) -> Vec<(V2, L)> {
    let f = |p: V2| dot2(sub2(p, q), m);
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..n {
        let (p, l) = poly[i];
        let (p2, _) = poly[(i + 1) % n];
        let (a, b) = (f(p), f(p2));
        let ins = a <= 1e-9;
        let ins2 = b <= 1e-9;
        let cut = || {
            let t = a / (a - b);
            add2(p, mul2(sub2(p2, p), t))
        };
        match (ins, ins2) {
            (true, true) => out.push((p, l)),
            (true, false) => {
                out.push((p, l));
                out.push((cut(), lab));
            }
            (false, true) => out.push((cut(), l)),
            (false, false) => {}
        }
    }
    // weld points the cut left on top of each other
    let mut w: Vec<(V2, L)> = Vec::with_capacity(out.len());
    for (p, l) in out {
        if let Some(last) = w.last_mut() {
            if len2(sub2(last.0, p)) < 1e-6 {
                last.1 = l;
                continue;
            }
        }
        w.push((p, l));
    }
    while w.len() > 1 && len2(sub2(w[0].0, w[w.len() - 1].0)) < 1e-6 {
        let l = w.pop().unwrap().1;
        let _ = l;
    }
    w
}

pub fn area(poly: &[(V2, Lab)]) -> f64 {
    let n = poly.len();
    (0..n).map(|i| cross2(poly[i].0, poly[(i + 1) % n].0)).sum::<f64>() / 2.0
}

/// One side of a brush, ready for text.
#[derive(Clone, Debug)]
pub struct SideSpec {
    pub pts: [V3; 3],
    pub mat: String,
    pub u: (V3, f64),
    pub v: (V3, f64),
}

/// Hammer's world alignment for a face facing `n`.
pub fn world_axes(n: V3) -> (V3, V3) {
    // a near tie goes the same way whatever the rounding, so faces of one plane built from different
    // corners (a 45° wall's end) get the same axes
    let a = [n[0].abs(), n[1].abs(), n[2].abs()];
    let ge = |x: f64, y: f64| x >= y - 1e-6;
    if ge(a[2], a[0]) && ge(a[2], a[1]) {
        ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0])
    } else if ge(a[0], a[1]) {
        ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0])
    } else {
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0])
    }
}

/// Axes in the plane of a sloped face, closest to the world ones.
pub fn face_axes(n: V3) -> (V3, V3) {
    let (wu, wv) = world_axes(n);
    let k = dot3(wu, n);
    let u = unit3([wu[0] - k * n[0], wu[1] - k * n[1], wu[2] - k * n[2]]);
    let mut v = unit3(cross3(n, u));
    if dot3(v, wv) < 0.0 {
        v = [-v[0], -v[1], -v[2]];
    }
    (u, v)
}

/// World axes on a face that looks along a world axis, else axes in its plane: world axes on a turned wall or
/// a slope leave the face and stretch the picture.
pub fn lay_axes(n: V3) -> (V3, V3) {
    if n.iter().any(|c| c.abs() > 1.0 - 1e-6) { world_axes(n) } else { face_axes(n) }
}

/// Three points in the plane winding so that the plane faces `n` (Source: (p2-p0)×(p1-p0) is out).
pub fn oriented(p: [V3; 3], n: V3) -> [V3; 3] {
    let c = cross3(sub3(p[2], p[0]), sub3(p[1], p[0]));
    if dot3(c, n) >= 0.0 { p } else { [p[0], p[2], p[1]] }
}

/// Mapping of the vertical faces along a wall: `dir` and `shift` per face label, given by the caller.
pub type AlongMap<'a> = &'a dyn Fn(Lab, V3) -> Option<((V3, f64), (V3, f64))>;

/// Brush sides of a piece. `mat` names the material of each edge label.
pub fn piece_sides(pc: &Piece, mat: &dyn Fn(Lab) -> String, along: AlongMap) -> Vec<SideSpec> {
    let n = pc.poly.len();
    let mut zl = f64::MAX;
    let mut zh = f64::MIN;
    for (p, _) in &pc.poly {
        zl = zl.min(pc.lo.at(*p));
        zh = zh.max(pc.hi.at(*p));
    }
    let world = |nrm: V3| {
        let (u, v) = lay_axes(nrm);
        ((u, 0.0), (v, 0.0))
    };
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (p, l) = pc.poly[i];
        let p2 = pc.poly[(i + 1) % n].0;
        let e = sub2(p2, p);
        let nn = unit2([e[1], -e[0]]);
        let nrm = [nn[0], nn[1], 0.0];
        let pts = oriented([[p[0], p[1], zh], [p2[0], p2[1], zh], [p2[0], p2[1], zl]], nrm);
        let (u, v) = along(l, nrm).unwrap_or_else(|| world(nrm));
        out.push(SideSpec { pts, mat: mat(l), u, v });
    }
    // three plan points spread over the polygon for the caps
    let o = pc.poly[0].0;
    let mut far = 1;
    for k in 1..n {
        if len2(sub2(pc.poly[k].0, o)) > len2(sub2(pc.poly[far].0, o)) {
            far = k;
        }
    }
    let mut third = if far == 1 { 2 % n } else { 1 };
    let mut best = 0.0;
    for k in 1..n {
        let a = cross2(sub2(pc.poly[far].0, o), sub2(pc.poly[k].0, o)).abs();
        if a > best {
            best = a;
            third = k;
        }
    }
    let p3 = |z: &ZPlane, k: usize| {
        let p = pc.poly[k].0;
        [p[0], p[1], z.at(p)]
    };
    for (z, up, m) in [(&pc.hi, true, &pc.hi_mat), (&pc.lo, false, &pc.lo_mat)] {
        let g = z.g;
        let mut nrm = unit3([-g[0], -g[1], 1.0]);
        if !up {
            nrm = [-nrm[0], -nrm[1], -nrm[2]];
        }
        let pts = oriented([p3(z, 0), p3(z, far), p3(z, third)], nrm);
        let (u, v) = if z.is_flat() { world(nrm) } else { let (u, v) = face_axes(nrm); ((u, 0.0), (v, 0.0)) };
        out.push(SideSpec { pts, mat: m.clone(), u, v });
    }
    out
}

pub fn fmt(v: f64) -> String {
    crate::brushedit::fmt(v, 3)
}

fn axis_text(a: (V3, f64)) -> String {
    // an axis off by a thousandth moves the texture by a texel a few hundred units out: written as Hammer does
    let ax = |x: f64| crate::brushedit::fmt(x, 6);
    format!("[{} {} {} {}] {}", ax(a.0[0]), ax(a.0[1]), ax(a.0[2]), fmt(a.1), fmt(TEX_SCALE))
}

/// Brush text with ids from `fresh`, indented as the brushes of an entity.
pub fn solid_text(sides: &[SideSpec], nl: &str, fresh: &mut dyn FnMut() -> u64) -> (u64, String) {
    let sid = fresh();
    let mut t = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for s in sides {
        let id = fresh();
        let pts: Vec<String> = s.pts.iter().map(|p| format!("({} {} {})", fmt(p[0]), fmt(p[1]), fmt(p[2]))).collect();
        t.push_str(&format!("\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{id}\"{nl}"));
        t.push_str(&format!("\t\t\t\"plane\" \"{}\"{nl}", pts.join(" ")));
        t.push_str(&format!("\t\t\t\"material\" \"{}\"{nl}", s.mat));
        t.push_str(&format!("\t\t\t\"uaxis\" \"{}\"{nl}", axis_text(s.u)));
        t.push_str(&format!("\t\t\t\"vaxis\" \"{}\"{nl}", axis_text(s.v)));
        t.push_str(&format!("\t\t\t\"rotation\" \"0\"{nl}\t\t\t\"lightmapscale\" \"16\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}"));
        t.push_str(&format!("\t\t}}{nl}"));
    }
    t.push_str(&format!("\t}}{nl}"));
    (sid, t)
}

// ------------------------------------------------------------------------------------------ walls

/// Usable stretch along the wall between its two end cuts (on both faces).
pub fn usable(w: &Wall, cuts: &[EndCut; 2]) -> (f64, f64) {
    let foot = footprint(w, cuts);
    let d = w.dir();
    let mut ua = f64::MIN;
    let mut ub = f64::MAX;
    let n = foot.len();
    for i in 0..n {
        let (p, l) = foot[i];
        let prev = foot[(i + n - 1) % n].1;
        let u = dot2(sub2(p, w.a), d);
        let ends = |x: Lab| matches!(x, Lab::End { .. });
        if ends(l) || ends(prev) {
            if u < w.len() / 2.0 { ua = ua.max(u) } else { ub = ub.min(u) }
        }
    }
    (ua.max(0.0), ub.min(w.len()))
}

fn footprint(w: &Wall, cuts: &[EndCut; 2]) -> Vec<(V2, Lab)> {
    let d = w.dir();
    let n = w.normal();
    let big = w.len() + 4.0 * w.t + 64.0;
    let h = w.t / 2.0;
    let quad = vec![
        (add2(sub2(w.a, mul2(d, big)), mul2(n, -h)), Lab::Outer),
        (add2(add2(w.b, mul2(d, big)), mul2(n, -h)), Lab::End { contact: false }),
        (add2(add2(w.b, mul2(d, big)), mul2(n, h)), Lab::Inner),
        (add2(sub2(w.a, mul2(d, big)), mul2(n, h)), Lab::End { contact: false }),
    ];
    let mut p = quad;
    for c in cuts {
        p = clip_poly(&p, c.q, c.m, Lab::End { contact: c.contact });
    }
    p
}

/// What an edge of a wall piece is, seen in the wall's elevation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rim {
    /// The wall's top.
    Top,
    /// The buried foot.
    Foot,
    /// A jamb, sill or head of an opening.
    Reveal,
    /// A chord of an arch. Its texture runs on along the curve: v in units = dot((u, z), ax) + off.
    Chord { ax: V2, off: f64 },
    /// Against another piece of the same wall.
    Joint,
    /// Past the wall's end, where the end cut closes the piece instead.
    Beyond,
}

/// A convex piece of a wall drawn in the wall's elevation: (u along the wall from `a`, z), counter-clockwise,
/// each corner with the edge leaving it. It runs through the thickness between `band` (from the wall's middle
/// towards its inner side; ±t/2 are the faces). `back`: its inner side is seen above the wall top (the back of
/// a merlon on a thick wall's outer band); below the top it lies against the inner band, where vbsp drops it.
#[derive(Clone, Debug)]
pub struct Cell {
    pub elev: Vec<(V2, Rim)>,
    pub band: [f64; 2],
    pub back: bool,
}

/// Merlons along the stretch ua..ub between a wall's joints, the first and the last carried on to its ends.
fn merlon_spans(ua: f64, ub: f64) -> Vec<[f64; 2]> {
    let l = ub - ua;
    let k = (((l + CRENEL_GAP) / (MERLON_W + CRENEL_GAP)).round() as usize).max(1);
    let mw = (l - (k - 1) as f64 * CRENEL_GAP) / k as f64;
    (0..k)
        .map(|i| {
            let s = i as f64 * (mw + CRENEL_GAP);
            let a = if i == 0 { f64::NEG_INFINITY } else { ua + s.round() };
            let b = if i + 1 == k { f64::INFINITY } else { ua + (s + mw).round() };
            [a, b]
        })
        .collect()
}

/// Strictly convex: a corner lying on the line of its two neighbours would sit on the next piece's edge.
fn convex_elev(p: &[V2]) -> bool {
    let n = p.len();
    n >= 3 && (0..n).all(|i| cross2(sub2(p[(i + 1) % n], p[i]), sub2(p[(i + 2) % n], p[(i + 1) % n])) > 1e-6) && {
        let a: f64 = (0..n).map(|i| cross2(p[i], p[(i + 1) % n])).sum();
        a > 1e-6
    }
}

/// A wall cut into pieces: the body and the merlons on its top.
#[derive(Clone, Debug)]
pub struct WallCut {
    pub cells: Vec<Cell>,
    pub merlons: Vec<Piece>,
}

/// One side of an opening as the pier beside it sees it.
#[derive(Clone, Copy)]
struct Jamb {
    u: f64,
    /// Sill top, None when the opening goes down to the foot.
    f: Option<f64>,
    /// Head (the springing of an arch), None when the opening goes up to the top.
    s: Option<f64>,
    /// Where the joint from the sill corner reaches the foot, and the one from the head corner the top.
    foot_at: f64,
    top_at: f64,
}

fn elev_area(p: &[(V2, Rim)]) -> f64 {
    let n = p.len();
    (0..n).map(|i| cross2(p[i].0, p[(i + 1) % n].0)).sum::<f64>() / 2.0
}

/// Drops repeated corners (the later edge stays) and corners in the middle of a straight run of one kind.
fn tidy(mut p: Vec<(V2, Rim)>) -> Vec<(V2, Rim)> {
    let mut i = 0;
    while p.len() >= 3 && i < p.len() {
        let n = p.len();
        let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
        let (ab, bc) = (sub2(b.0, a.0), sub2(c.0, b.0));
        let same = len2(ab) < 1e-9;
        // one plane makes one side: the part that shows decides what it is
        let straight = cross2(ab, bc).abs() < 1e-9 && dot2(ab, bc) > 0.0;
        if same || straight {
            let shows = |r: Rim| matches!(r, Rim::Top | Rim::Reveal | Rim::Chord { .. });
            // the corner before goes on with the edge that left the dropped one
            p[(i + n - 1) % n].1 = if same || shows(b.1) || !shows(a.1) { b.1 } else { a.1 };
            p.remove(i);
            i = 0;
        } else {
            i += 1;
        }
    }
    p
}

/// Corners of an arch's curve from (u0, spring) to (u1, spring): whole units from the opening's middle,
/// the same on both halves, the springings and the crown exact.
pub fn arch_corners(o: &Opening, floor: f64) -> (f64, Vec<V2>) {
    let ru = o.w / 2.0;
    let rz = ru.min(o.h);
    let head = floor + o.h;
    let spring = head - rz;
    let segs = 2 * arch_chords(ru);
    let mut out: Vec<V2> = Vec::with_capacity(segs + 1);
    for k in 0..=segs {
        let p = if k == 0 {
            [o.u0(), spring]
        } else if k == segs {
            [o.u1(), spring]
        } else if 2 * k == segs {
            [o.at, head]
        } else {
            let th = std::f64::consts::PI * (1.0 - k as f64 / segs as f64);
            [o.at + (ru * th.cos()).round(), spring + (rz * th.sin()).round().min(rz).max(0.0)]
        };
        if out.last().is_none_or(|q: &V2| p[0] > q[0] + 0.5) {
            out.push(p);
        } else if k == segs {
            // a rounded corner on top of the springing gives way to it
            out.pop();
            out.push(p);
        }
    }
    (spring, out)
}

/// Convex pieces of a wall with its openings cut out. The pieces meet flush, every corner of one lies on
/// corners of the pieces beside it (no t-junction for vbsp to patch) and they share the wall's own planes,
/// so the wall reads as one surface: a joint goes at 45° from each corner of an opening to the top or the
/// foot (steeper when the next opening or the wall's end is nearer), an arch is cut upright at its
/// corners, and the piers between openings take what is left.
pub fn wall_pieces(w: &Wall, cuts: &[EndCut; 2]) -> Result<WallCut, String> {
    if w.len() < 1.0 {
        return Err("стена короче единицы".into());
    }
    if w.t < 1.0 {
        return Err("толщина меньше единицы".into());
    }
    if !(w.bottom <= w.base && w.base < w.top) {
        return Err("низ, пол и верх стены не по порядку".into());
    }
    let d = w.dir();
    let foot = footprint(w, cuts);
    if foot.len() < 3 || area(&foot) < 1.0 {
        return Err("стена вырождена".into());
    }
    let (ua, ub) = usable(w, cuts);
    let mut ops = w.openings.clone();
    ops.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut prev_end = ua;
    for (k, o) in ops.iter().enumerate() {
        if o.w < 8.0 || o.h < 8.0 || o.z0 < 0.0 {
            return Err(format!("проём {}: меньше 8 единиц", k + 1));
        }
        if o.u0() < prev_end + MIN_PIECE {
            return Err(format!("проём {} заходит на угол или на соседний проём", k + 1));
        }
        if w.base + o.z0 + o.h > w.top + 1e-6 {
            return Err(format!("проём {} выше стены", k + 1));
        }
        if o.arch && w.top - (w.base + o.z0 + o.h) < 1.0 {
            return Err(format!("арке {} нужен запас стены над ней", k + 1));
        }
        let over = w.top - (w.base + o.z0 + o.h);
        if over > 1e-6 && over < MIN_PIECE {
            return Err(format!("над проёмом {} остаётся меньше {MIN_PIECE} единиц", k + 1));
        }
        prev_end = o.u1();
    }
    if prev_end > ub - MIN_PIECE && !ops.is_empty() {
        return Err(format!("проём {} заходит на угол", ops.len()));
    }
    // A wall standing in a T at both ends (the one between two rooms) is RECESS short at the top and the
    // bottom, so its corners lie inside the other walls' faces instead of on their edges. Ceilings sit
    // 2·RECESS down, below it (see RECESS).
    let tee = cuts.iter().any(|c| c.butt) && cuts.iter().all(|c| c.butt || !c.contact);
    let shrink = if tee { RECESS } else { 0.0 };
    let (zb, zt) = (w.bottom + shrink, w.top - shrink);
    let us: Vec<f64> = foot.iter().map(|(p, _)| dot2(sub2(*p, w.a), d)).collect();
    let far_l = us.iter().copied().fold(f64::MAX, f64::min) - 1.0;
    let far_r = us.iter().copied().fold(f64::MIN, f64::max) + 1.0;

    struct Hole {
        u0: f64,
        u1: f64,
        f: Option<f64>,
        s: Option<f64>,
        arch: Vec<V2>,
    }
    let holes: Vec<Hole> = ops
        .iter()
        .map(|o| {
            let floor = w.base + o.z0;
            let f = (floor - zb >= 1.0).then_some(floor);
            let head = floor + o.h;
            let (s, arch) = if o.arch {
                let (spring, pts) = arch_corners(o, floor);
                (Some(spring), pts)
            } else {
                ((zt - head >= 1.0).then_some(head), Vec::new())
            };
            Hole { u0: o.u0(), u1: o.u1(), f, s, arch }
        })
        .collect();
    // Merlons stand on the top. A corner of the wall's top inside a merlon's foot would be a t-junction on
    // the merlon's face, so the joints reaching the top move to a merlon's edge, and the wall is cut upright
    // at every merlon edge, which puts a corner of the wall under each corner of a merlon.
    let full = w.t <= 20.0;
    let mut spans: Vec<[f64; 2]> = if w.crenel >= 1.0 { merlon_spans(ua, ub) } else { Vec::new() };
    // nothing stands over an opening that goes up through the top
    for h in holes.iter().filter(|h| h.s.is_none()) {
        spans = spans
            .into_iter()
            .flat_map(|s| [[s[0], s[1].min(h.u0)], [s[0].max(h.u1), s[1]]])
            .filter(|s| s[1] - s[0] >= MIN_PIECE)
            .collect();
    }
    let under = |x: f64| spans.iter().find(|s| x > s[0] + 1e-6 && x < s[1] - 1e-6).copied();
    let off_merlons = |x: f64, lo: f64, hi: f64| -> f64 {
        let Some(s) = under(x) else { return x };
        [s[0], s[1]].into_iter().filter(|c| c.is_finite() && *c >= lo - 1e-9 && *c <= hi + 1e-9).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap_or(x)
    };
    // the stretch each opening's joints may use: to the middle of the pier beside it, or the wall's end
    let mids: Vec<f64> = holes
        .windows(2)
        .map(|p| {
            let m = (p[0].u1 + p[1].u0) / 2.0;
            let r = m.round();
            off_merlons(if r > p[0].u1 && r < p[1].u0 { r } else { m }, p[0].u1 + 0.5, p[1].u0 - 0.5)
        })
        .collect();
    let jambs: Vec<[Jamb; 2]> = holes
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let lo = if i == 0 { ua } else { mids[i - 1] };
            let hi = if i + 1 == holes.len() { ub } else { mids[i] };
            [
                Jamb { u: h.u0, f: h.f, s: h.s, foot_at: h.f.map_or(h.u0, |f| (h.u0 - (f - zb)).max(lo)), top_at: h.s.map_or(h.u0, |s| off_merlons((h.u0 - (zt - s)).max(lo), lo, h.u0 - 0.5)) },
                Jamb { u: h.u1, f: h.f, s: h.s, foot_at: h.f.map_or(h.u1, |f| (h.u1 + (f - zb)).min(hi)), top_at: h.s.map_or(h.u1, |s| off_merlons((h.u1 + (zt - s)).min(hi), h.u1 + 0.5, hi)) },
            ]
        })
        .collect();

    let mut cells: Vec<Vec<(V2, Rim)>> = Vec::new();
    // piers: between the right jamb of one opening and the left jamb of the next (or the wall's ends)
    for k in 0..=holes.len() {
        let left = (k > 0).then(|| jambs[k - 1][1]);
        let right = (k < holes.len()).then(|| jambs[k][0]);
        let mut p: Vec<(V2, Rim)> = Vec::new();
        match left {
            Some(j) => match j.f {
                Some(f) => {
                    p.push(([j.u, f], Rim::Joint));
                    p.push(([j.foot_at, zb], Rim::Foot));
                }
                None => p.push(([j.u, zb], Rim::Foot)),
            },
            None => p.push(([far_l, zb], Rim::Foot)),
        }
        match right {
            Some(j) => match j.f {
                Some(f) => {
                    p.push(([j.foot_at, zb], Rim::Joint));
                    p.push(([j.u, f], Rim::Reveal));
                }
                None => p.push(([j.u, zb], Rim::Reveal)),
            },
            None => p.push(([far_r, zb], Rim::Beyond)),
        }
        match right {
            Some(j) => match j.s {
                Some(s) => {
                    p.push(([j.u, s], Rim::Joint));
                    p.push(([j.top_at, zt], Rim::Top));
                }
                None => p.push(([j.u, zt], Rim::Top)),
            },
            None => p.push(([far_r, zt], Rim::Top)),
        }
        match left {
            Some(j) => match j.s {
                Some(s) => {
                    p.push(([j.top_at, zt], Rim::Joint));
                    p.push(([j.u, s], Rim::Reveal));
                }
                None => p.push(([j.u, zt], Rim::Reveal)),
            },
            None => p.push(([far_l, zt], Rim::Beyond)),
        }
        cells.push(p);
    }
    // over and under each opening
    for (h, [jl, jr]) in holes.iter().zip(&jambs) {
        if let Some(f) = h.f {
            cells.push(vec![([jl.foot_at, zb], Rim::Foot), ([jr.foot_at, zb], Rim::Joint), ([h.u1, f], Rim::Reveal), ([h.u0, f], Rim::Joint)]);
        }
        let Some(s) = h.s else { continue };
        if h.arch.is_empty() {
            cells.push(vec![([h.u0, s], Rim::Reveal), ([h.u1, s], Rim::Joint), ([jr.top_at, zt], Rim::Top), ([jl.top_at, zt], Rim::Joint)]);
            continue;
        }
        let c = &h.arch;
        let n = c.len() - 1;
        let mut run = vec![0.0; n + 1];
        for k in 0..n {
            run[k + 1] = run[k] + len2(sub2(c[k + 1], c[k]));
        }
        // where the joint from each corner of the curve reaches the top: straight up, or leaning out onto
        // a merlon's edge as a voussoir's joint leans
        let mut tops: Vec<f64> = c.iter().map(|p| p[0]).collect();
        tops[0] = jl.top_at;
        tops[n] = jr.top_at;
        let piece = |k: usize, tops: &[f64]| {
            let mut p = vec![c[k], c[k + 1], [tops[k + 1], zt], [tops[k], zt]];
            p.dedup_by(|a, b| len2(sub2(*a, *b)) < 1e-9);
            p
        };
        if !spans.is_empty() {
            for k in 1..n {
                let Some(sp) = under(c[k][0]) else { continue };
                let tries = if 2 * k < n { [sp[0], sp[1]] } else { [sp[1], sp[0]] };
                for x in tries.into_iter().filter(|x| x.is_finite() && *x >= tops[k - 1] && *x <= tops[n]) {
                    let mut t = tops.clone();
                    t[k] = x;
                    if convex_elev(&piece(k - 1, &t)) {
                        tops[k] = x;
                        break;
                    }
                }
            }
            if !(0..n).all(|k| convex_elev(&piece(k, &tops))) {
                tops = c.iter().map(|p| p[0]).collect();
                (tops[0], tops[n]) = (jl.top_at, jr.top_at);
            }
        }
        for k in 0..n {
            let dir = unit2(sub2(c[k + 1], c[k]));
            // texture down the jambs and up to the crown from both sides
            let (sign, from) = if 2 * k < n { (1.0, run[k]) } else { (-1.0, run[n] - run[k]) };
            let rim = Rim::Chord { ax: mul2(dir, -sign), off: -(s + from) + sign * dot2(c[k], dir) };
            cells.push(vec![(c[k], rim), (c[k + 1], Rim::Joint), ([tops[k + 1], zt], Rim::Top), ([tops[k], zt], Rim::Joint)]);
        }
    }
    // a corner of the top no joint could move off stays under a merlon: the merlon is parted there instead,
    // two merlons side by side with no gap
    let mut parts: Vec<f64> = cells
        .iter()
        .flat_map(|p| p.iter())
        .filter(|(q, _)| (q[1] - zt).abs() < 1e-6 && q[0] > ua - 1e-6 && q[0] < ub + 1e-6 && under(q[0]).is_some())
        .map(|(q, _)| q[0])
        .collect();
    parts.sort_by(f64::total_cmp);
    parts.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    let mut stones: Vec<[f64; 2]> = Vec::with_capacity(spans.len() + parts.len());
    for s in &spans {
        let mut from = s[0];
        for &x in parts.iter().filter(|x| **x > s[0] + 1e-6 && **x < s[1] - 1e-6) {
            stones.push([from, x]);
            from = x;
        }
        stones.push([from, s[1]]);
    }
    // Every merlon edge needs a corner of the wall under it. The piece whose top runs under the edge is split
    // there by one cut down to a corner it already has, or to a new one on the foot (never seen), so no other
    // piece is touched. Under a merlon on plain wall the two cuts lean in and meet on the foot: the column
    // narrows to a point and the gap beside it widens downwards, and the merlon then makes one convex piece
    // with its column, its corners on the top being the column's own. A wall takes a piece per merlon and one
    // per gap that way. On a turned wall the planes are written to a thousandth off whole units and a leaning
    // cut would carry that into the corners on the top: there the cut is upright through the whole wall.
    let square = d[0].abs() < 1e-9 || d[1].abs() < 1e-9;
    let half = (MERLON_W / 2.0).round();
    for s in &spans {
        let m = match (s[0].is_finite(), s[1].is_finite()) {
            (true, true) => ((s[0] + s[1]) / 2.0).round(),
            (false, true) => s[1] - half,
            (true, false) => s[0] + half,
            (false, false) => continue,
        };
        for e in [s[0], s[1]].into_iter().filter(|e| e.is_finite() && *e > ua + 0.5 && *e < ub - 0.5) {
            let p = [e, zt];
            let under = (0..cells.len()).find(|&i| {
                let c = &cells[i];
                (0..c.len()).any(|k| {
                    let (a, b) = (c[k], c[(k + 1) % c.len()].0);
                    a.1 == Rim::Top && (a.0[1] - zt).abs() < 1e-6 && (b[1] - zt).abs() < 1e-6 && e > a.0[0].min(b[0]) + 1e-6 && e < a.0[0].max(b[0]) - 1e-6
                })
            });
            if square {
                let Some(i) = under else { continue };
                let c = &cells[i];
                let n = c.len();
                let on_foot = (0..n).any(|k| c[k].1 == Rim::Foot && seg_dist([m, zb], c[k].0, c[(k + 1) % n].0).0 < 1e-6);
                let q = if on_foot {
                    [m, zb]
                } else {
                    let Some(v) = c.iter().map(|(v, _)| *v).filter(|v| v[1] < zt - 1e-6).min_by(|a, b| (a[0] - e).abs().total_cmp(&(b[0] - e).abs()).then(a[1].total_cmp(&b[1]))) else { continue };
                    v
                };
                let c = cells.swap_remove(i);
                let side = [q[1] - p[1], p[0] - q[0]];
                for k in [1.0, -1.0] {
                    let mut part = clip_poly(&c, p, mul2(side, k), Rim::Joint);
                    for v in part.iter_mut() {
                        for x in [p, q] {
                            if len2(sub2(v.0, x)) < 1e-6 {
                                v.0 = x;
                            }
                        }
                    }
                    cells.push(part);
                }
                continue;
            }
            cells = cells
                .into_iter()
                .flat_map(|p| {
                    let (lo, hi) = p.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (q, _)| (lo.min(q[0]), hi.max(q[0])));
                    if lo < e - 1e-6 && hi > e + 1e-6 {
                        vec![clip_poly(&p, [e, 0.0], [1.0, 0.0], Rim::Joint), clip_poly(&p, [e, 0.0], [-1.0, 0.0], Rim::Joint)]
                    } else {
                        vec![p]
                    }
                })
                .collect();
        }
    }
    let h2 = w.t / 2.0;
    let depth = if full { w.t } else { (w.t * 0.35).clamp(8.0, 16.0) };
    // on a thick wall the parapet's back stands on the top: the wall is cut along it too
    let bands: Vec<[f64; 2]> = if spans.is_empty() || full { vec![[-h2, h2]] } else { vec![[-h2, depth - h2], [depth - h2, h2]] };
    let elevs: Vec<Vec<(V2, Rim)>> = cells.into_iter().map(tidy).filter(|p| p.len() >= 3 && elev_area(p) > 0.5).collect();
    // a side against the next merlon with no gap between is never seen
    let open = |x: f64| stones.iter().filter(|o| (o[0] - x).abs() < 1e-6 || (o[1] - x).abs() < 1e-6).count() < 2;
    let side = |x: f64| if !x.is_finite() { Rim::Beyond } else if open(x) { Rim::Reveal } else { Rim::Joint };
    let mut topped: Vec<Option<Vec<(V2, Rim)>>> = vec![None; elevs.len()];
    let mut alone = vec![true; stones.len()];
    for (k, s) in stones.iter().enumerate() {
        // At an end a corner of the top would lie on the edge of a face the merlon went down with: the inner
        // band's on a thick wall's end, the next wall's top at a corner (its merlon there may stand alone).
        let end_ok = |k: usize| if s[k].is_finite() { s[k] > ua + 0.5 && s[k] < ub - 0.5 } else { bands.len() == 1 && !cuts[k].contact };
        if !(end_ok(0) && end_ok(1)) {
            continue;
        }
        for (i, e) in elevs.iter().enumerate() {
            if topped[i].is_none() {
                if let Some(t) = with_merlon(e, *s, zt, zt + w.crenel, side(s[0]), side(s[1]), (ua, ub)) {
                    topped[i] = Some(t);
                    alone[k] = false;
                    break;
                }
            }
        }
    }
    let mut cells: Vec<Cell> = Vec::with_capacity(elevs.len() * bands.len());
    for (elev, top) in elevs.into_iter().zip(topped) {
        for (k, b) in bands.iter().enumerate() {
            match (&top, k) {
                // the merlon stands on the outer band; its back, over the walkway, is the band's inner side
                (Some(t), 0) => cells.push(Cell { elev: t.clone(), band: *b, back: bands.len() > 1 }),
                _ => cells.push(Cell { elev: elev.clone(), band: *b, back: false }),
            }
        }
    }
    let stones: Vec<[f64; 2]> = stones.iter().zip(&alone).filter(|(_, a)| **a).map(|(s, _)| *s).collect();
    let merlons = merlons(w, &foot, zt, &stones, depth, &open);
    Ok(WallCut { cells, merlons })
}

/// The piece `elev` with the merlon over `s` on it, when the merlon's foot is exactly the piece's top edge and
/// the two stay one convex piece with the merlon's corners on the top as corners of their own.
fn with_merlon(elev: &[(V2, Rim)], s: [f64; 2], zt: f64, zm: f64, left: Rim, right: Rim, (ua, ub): (f64, f64)) -> Option<Vec<(V2, Rim)>> {
    let n = elev.len();
    let i = (0..n).find(|&i| {
        let (a, b) = (elev[i], elev[(i + 1) % n]);
        let at = |x: V2, end: f64, far: bool| (x[1] - zt).abs() < 1e-6 && if end.is_finite() { (x[0] - end).abs() < 1e-6 } else if far { x[0] > ub - 1e-6 } else { x[0] < ua + 1e-6 };
        a.1 == Rim::Top && at(a.0, s[1], true) && at(b.0, s[0], false)
    })?;
    let (a, b) = (elev[i].0, elev[(i + 1) % n].0);
    let mut p: Vec<(V2, Rim)> = Vec::with_capacity(n + 2);
    for k in 0..n {
        let (v, r) = elev[(i + 1 + k) % n];
        if k + 1 == n {
            p.push((v, right));
            p.push(([a[0], zm], Rim::Top));
            p.push(([b[0], zm], left));
        } else {
            p.push((v, r));
        }
    }
    let p = tidy(p);
    let pts: Vec<V2> = p.iter().map(|(v, _)| *v).collect();
    let kept = |x: f64| !x.is_finite() || pts.iter().any(|v| (v[0] - x).abs() < 1e-6 && (v[1] - zt).abs() < 1e-6);
    (convex_elev(&pts) && kept(s[0]) && kept(s[1])).then_some(p)
}

/// Merlons standing on the wall top along its outer face over `spans`: the full thickness on a thin wall,
/// an outer parapet `depth` deep on a thick one so the top stays a walkway. Their faces are the wall's own:
/// flush with its faces and meeting the next wall's merlons on the joint.
fn merlons(w: &Wall, foot: &[(V2, Lab)], z0: f64, spans: &[[f64; 2]], depth: f64, open: &dyn Fn(f64) -> bool) -> Vec<Piece> {
    let (d, n, h) = (w.dir(), w.normal(), w.t / 2.0);
    let strip = if depth >= w.t { foot.to_vec() } else { clip_poly(foot, add2(w.a, mul2(n, depth - h)), n, Lab::Cut { reveal: true }) };
    if strip.len() < 3 {
        return Vec::new();
    }
    let at = |u: f64| add2(w.a, mul2(d, u));
    let (lo, hi) = (ZPlane::flat(z0), ZPlane::flat(z0 + w.crenel));
    spans
        .iter()
        .map(|s| {
            let mut p = strip.clone();
            if s[0].is_finite() {
                p = clip_poly(&p, at(s[0]), mul2(d, -1.0), Lab::Cut { reveal: open(s[0]) });
            }
            if s[1].is_finite() {
                p = clip_poly(&p, at(s[1]), d, Lab::Cut { reveal: open(s[1]) });
            }
            Piece { poly: p, lo, hi, lo_mat: NODRAW.into(), hi_mat: w.mats.edge.clone() }
        })
        .filter(|p| p.poly.len() >= 3 && area(&p.poly) > 0.5)
        .collect()
}

/// Floor and ceiling corners stand this far off the edges of the walls' faces, and a wall standing in a T at
/// both ends is this much short at the top and the foot. A corner on the edge of a neighbour's face is a
/// t-junction vbsp has to patch (BSP lump 39, nearly full on Widows Field); half a unit off it lies inside
/// that face instead.
pub const RECESS: f64 = 0.5;

/// A floor or ceiling polygon inside a wall loop with its corners cut back by `RECESS`: a slab corner
/// on the edge where two walls' faces meet is a t-junction (see `RECESS`). Convex corners get a small
/// bevel, reflex ones step back along their bisector.
pub fn clear_corners(poly: &[V2]) -> Vec<V2> {
    let n = poly.len();
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let (p, v, q) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
        let (a, b) = (unit2(sub2(p, v)), unit2(sub2(q, v)));
        if cross2(sub2(v, p), sub2(q, v)) >= 0.0 {
            out.push(add2(v, mul2(a, RECESS)));
            out.push(add2(v, mul2(b, RECESS)));
        } else {
            out.push(add2(v, mul2(unit2(add2(a, b)), -RECESS)));
        }
    }
    out
}

/// Chords per side of an arch of half-width `ru`: 6–8 over openings wider than 96, 4 on narrower ones,
/// fewer when the piece by the springing would come out under 2 units wide.
pub fn arch_chords(ru: f64) -> usize {
    let most = if ru > 48.0 { 8 } else { 4 };
    (2..=most).rev().find(|n| ru * (1.0 - (std::f64::consts::FRAC_PI_2 / *n as f64).cos()) >= 2.0).unwrap_or(2)
}

/// Plane of three points as Source reads them: outward normal and distance.
pub fn plane_of(p: &[V3; 3]) -> (V3, f64) {
    let n = unit3(cross3(sub3(p[2], p[0]), sub3(p[1], p[0])));
    (n, dot3(n, p[0]))
}

fn add3(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul3(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// Keeps the part of a polygon with dot(x, m) <= e.
fn clip3(poly: &[V3], m: V3, e: f64) -> Vec<V3> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (a, b) = (dot3(p, m) - e, dot3(q, m) - e);
        if a <= 1e-7 {
            out.push(p);
        }
        if (a <= 1e-7) != (b <= 1e-7) {
            out.push(add3(p, mul3(sub3(q, p), a / (a - b))));
        }
    }
    out
}

pub fn area3(p: &[V3]) -> f64 {
    let mut s = [0.0; 3];
    for i in 0..p.len() {
        s = add3(s, cross3(p[i], p[(i + 1) % p.len()]));
    }
    dot3(s, s).sqrt() / 2.0
}

/// The face each plane makes on the convex solid the planes bound (dot(n, x) <= d for all), found from a
/// square of half size `size` around `near`; empty where a plane makes no face.
pub fn hull_faces(planes: &[(V3, f64)], near: V3, size: f64) -> Vec<Vec<V3>> {
    planes
        .iter()
        .enumerate()
        .map(|(i, &(n, dd))| {
            let t = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
            let u = unit3(cross3(n, t));
            let v = cross3(n, u);
            let c = sub3(near, mul3(n, dot3(n, near) - dd));
            let mut poly: Vec<V3> = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(a, b)| add3(c, add3(mul3(u, a * size), mul3(v, b * size)))).collect();
            for (j, &(m, e)) in planes.iter().enumerate() {
                if j != i {
                    poly = clip3(&poly, m, e);
                    if poly.len() < 3 {
                        return Vec::new();
                    }
                }
            }
            poly
        })
        .collect()
}

/// Sides of every piece of wall `w`; `uoff` is its texture offset along the chain. Every piece takes the
/// wall's faces, ends and joints as the same planes written the same way, and every face continues one
/// texture projection: along the wall on its faces, the world's on its top and reveals, along the curve
/// under an arch.
pub fn wall_sides(w: &Wall, cuts: &[EndCut; 2], uoff: f64) -> Result<Vec<Vec<SideSpec>>, String> {
    let cut = wall_pieces(w, cuts)?;
    let d = w.dir();
    let n = w.normal();
    let h = w.t / 2.0;
    let d3 = [d[0], d[1], 0.0];
    let n3 = [n[0], n[1], 0.0];
    let ad = dot2(w.a, d);
    let mats = w.mats.clone();
    let mat = move |l: Lab| match l {
        Lab::Outer => mats.out.clone(),
        Lab::Inner => mats.inn.clone(),
        Lab::End { contact: true } | Lab::Cut { reveal: false } => NODRAW.into(),
        Lab::End { contact: false } | Lab::Cut { reveal: true } | Lab::Rim => mats.edge.clone(),
    };
    let down = ([0.0, 0.0, -1.0], 0.0);
    let along = move |l: Lab, _n: V3| match l {
        Lab::Outer => Some(((d3, (uoff - ad) / TEX_SCALE), down)),
        Lab::Inner => Some((([-d3[0], -d3[1], 0.0], (ad - uoff) / TEX_SCALE), down)),
        _ => None,
    };
    let world = |nrm: V3| {
        let (u, v) = lay_axes(nrm);
        ((u, 0.0), (v, 0.0))
    };
    let (zl, zh) = (w.bottom, w.top);
    let up = |p: V2, z: f64| [p[0], p[1], z];
    // the wall's faces, the planes it is cut along through its thickness, and its end cuts, written the same
    // way for every piece
    let lengthwise = |s: f64, sign: f64, seen: bool| {
        let (p, q) = (add2(w.a, mul2(n, s)), add2(w.b, mul2(n, s)));
        let out = mul3(n3, sign);
        let pts = oriented([up(p, zh), up(q, zh), up(q, zl)], out);
        if (s.abs() - h).abs() < 1e-9 && s.signum() == sign {
            let lab = if sign < 0.0 { Lab::Outer } else { Lab::Inner };
            let (u, v) = along(lab, out).unwrap();
            SideSpec { pts, mat: mat(lab), u, v }
        } else {
            let (u, v) = world(out);
            SideSpec { pts, mat: if seen { w.mats.edge.clone() } else { NODRAW.into() }, u, v }
        }
    };
    let mut own: Vec<SideSpec> = Vec::new();
    let foot = footprint(w, cuts);
    for i in 0..foot.len() {
        let (p, l) = foot[i];
        if !matches!(l, Lab::End { .. }) {
            continue;
        }
        let q = foot[(i + 1) % foot.len()].0;
        let e = sub2(q, p);
        let nn = unit2([e[1], -e[0]]);
        let out = [nn[0], nn[1], 0.0];
        let (u, v) = world(out);
        own.push(SideSpec { pts: oriented([up(p, zh), up(q, zh), up(q, zl)], out), mat: mat(l), u, v });
    }
    let at3 = |e: V2| [w.a[0] + d[0] * e[0], w.a[1] + d[1] * e[0], e[1]];
    let size = 2.0 * (w.len() + (w.top - w.bottom) + w.t) + 1024.0;
    // across the wall's thickness, which lies in every arch face: on a turned wall a world axis does not
    let jamb_u = if dot3(world_axes(d3).0, n3) >= 0.0 { n3 } else { mul3(n3, -1.0) };
    let mut out = Vec::with_capacity(cut.cells.len() + cut.merlons.len());
    for c in &cut.cells {
        let mut sides = own.clone();
        sides.push(lengthwise(c.band[0], -1.0, false));
        sides.push(lengthwise(c.band[1], 1.0, c.back));
        let k = c.elev.len();
        for i in 0..k {
            let (p, rim) = c.elev[i];
            let q = c.elev[(i + 1) % k].0;
            if rim == Rim::Beyond {
                continue;
            }
            // both pieces on a joint write it through the same three points
            let (lo, hi) = if (p[0], p[1]) <= (q[0], q[1]) { (p, q) } else { (q, p) };
            let en = if rim == Rim::Top { [0.0, 1.0] } else { unit2([q[1] - p[1], p[0] - q[0]]) };
            let nrm = [d3[0] * en[0], d3[1] * en[0], en[1]];
            let pts = oriented([at3(lo), at3(hi), add3(at3(lo), mul3(n3, 64.0))], nrm);
            let m = match rim {
                Rim::Top | Rim::Reveal | Rim::Chord { .. } => w.mats.edge.clone(),
                _ => NODRAW.into(),
            };
            let (u, v) = match rim {
                Rim::Chord { ax, off } => ((jamb_u, 0.0), ([d3[0] * ax[0], d3[1] * ax[0], ax[1]], (off - ax[0] * ad) / TEX_SCALE)),
                _ => world(nrm),
            };
            sides.push(SideSpec { pts, mat: m, u, v });
        }
        let planes: Vec<(V3, f64)> = sides.iter().map(|s| plane_of(&s.pts)).collect();
        let mid = c.elev.iter().fold([0.0, 0.0], |s, (p, _)| add2(s, *p));
        let near = at3(mul2(mid, 1.0 / k as f64));
        let faces = hull_faces(&planes, near, size);
        let kept: Vec<SideSpec> = sides.into_iter().zip(&faces).filter(|(_, f)| f.len() >= 3 && area3(f) > 0.01).map(|(s, _)| s).collect();
        if kept.len() < 4 {
            return Err("стена вырождена".into());
        }
        out.push(kept);
    }
    out.extend(cut.merlons.iter().map(|p| piece_sides(p, &mat, &along)));
    stagger(&mut out, size);
    Ok(out)
}

/// A texture shift in texels that leaves any power-of-two texture up to 4096 looking the same.
pub const SHIFT_PERIOD: f64 = 4096.0;

/// vbsp merges coplanar faces of one texinfo across brushes and drops the corners where they met; a corner
/// the next piece keeps there is a t-junction after all. Pieces whose faces of one material meet in one
/// plane get texture shifts a whole number of periods apart: the texinfo differs and the face looks the same.
pub fn stagger(pieces: &mut [Vec<SideSpec>], size: f64) {
    let drawn: Vec<Vec<(V3, f64, String, Vec<V3>)>> = pieces
        .iter()
        .map(|sides| {
            let planes: Vec<(V3, f64)> = sides.iter().map(|s| plane_of(&s.pts)).collect();
            let all: Vec<V3> = sides.iter().flat_map(|s| s.pts).collect();
            let near = mul3(all.iter().fold([0.0; 3], |a, p| add3(a, *p)), 1.0 / all.len().max(1) as f64);
            sides
                .iter()
                .zip(planes.iter().zip(hull_faces(&planes, near, size)))
                .filter(|(s, (_, f))| s.mat != NODRAW && f.len() >= 3)
                .map(|(s, ((n, d), f))| (*n, *d, s.mat.clone(), f))
                .collect()
        })
        .collect();
    let meet = |a: &[(V3, f64, String, Vec<V3>)], b: &[(V3, f64, String, Vec<V3>)]| {
        a.iter().any(|(na, da, ma, fa)| {
            b.iter().any(|(nb, db, mb, fb)| ma == mb && dot3(*na, *nb) > 1.0 - 1e-9 && (da - db).abs() < 1e-4 && share_edge(fa, fb))
        })
    };
    let mut colour = vec![0usize; pieces.len()];
    for i in 0..pieces.len() {
        let taken: Vec<usize> = (0..i).filter(|&j| meet(&drawn[i], &drawn[j])).map(|j| colour[j]).collect();
        colour[i] = (0..).find(|c| !taken.contains(c)).unwrap();
    }
    for (sides, c) in pieces.iter_mut().zip(colour) {
        for s in sides.iter_mut().filter(|s| s.mat != NODRAW) {
            s.u.1 += c as f64 * SHIFT_PERIOD;
            s.v.1 += c as f64 * SHIFT_PERIOD;
        }
    }
}

/// Two faces of one plane have a stretch of edge in common.
pub fn share_edge(a: &[V3], b: &[V3]) -> bool {
    let on = |p: V3, s: V3, e: V3| {
        let se = sub3(e, s);
        let l2 = dot3(se, se);
        let t = if l2 < 1e-12 { 0.0 } else { (dot3(sub3(p, s), se) / l2).clamp(0.0, 1.0) };
        let q = sub3(p, add3(s, mul3(se, t)));
        dot3(q, q) < 1e-6
    };
    (0..a.len()).any(|i| {
        let (p, q) = (a[i], a[(i + 1) % a.len()]);
        (0..b.len()).any(|k| {
            let (r, s) = (b[k], b[(k + 1) % b.len()]);
            // collinear, and the overlap has length
            let pts: Vec<V3> = [r, s].into_iter().filter(|x| on(*x, p, q)).chain([p, q].into_iter().filter(|x| on(*x, r, s))).collect();
            pts.iter().any(|x| pts.iter().any(|y| dot3(sub3(*x, *y), sub3(*x, *y)) > 1e-4))
        })
    })
}

// ------------------------------------------------------------------------------------------ slabs

/// Polygon offset inwards by `d` (counter-clockwise input), or none when it collapses.
pub fn inset(poly: &[V2], d: f64) -> Option<Vec<V2>> {
    let n = poly.len();
    if n < 3 {
        return None;
    }
    let lines: Vec<(V2, V2)> = (0..n)
        .map(|i| {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            let e = unit2(sub2(b, a));
            let nn = left(e);
            (add2(a, mul2(nn, d)), e)
        })
        .collect();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (p1, e1) = lines[(i + n - 1) % n];
        let (p2, e2) = lines[i];
        let den = cross2(e1, e2);
        if den.abs() < 1e-9 {
            out.push(p2);
            continue;
        }
        let t = cross2(sub2(p2, p1), e2) / den;
        out.push(add2(p1, mul2(e1, t)));
    }
    let a: f64 = (0..n).map(|i| cross2(out[i], out[(i + 1) % n])).sum::<f64>() / 2.0;
    (a > 1.0).then_some(out)
}

/// A flat slab over a convex counter-clockwise polygon.
pub fn slab_sides(poly: &[V2], z0: f64, z1: f64, top: &str, bottom: &str, rim: &str) -> Vec<SideSpec> {
    let pc = Piece { poly: poly.iter().map(|p| (*p, Lab::Rim)).collect(), lo: ZPlane::flat(z0), hi: ZPlane::flat(z1), lo_mat: bottom.into(), hi_mat: top.into() };
    let rim = rim.to_string();
    piece_sides(&pc, &move |_| rim.clone(), &|_, _| None)
}

/// Not drawn, not solid, but vrad stops light at it.
pub const BLOCKLIGHT: &str = "TOOLS/TOOLSBLOCKLIGHT";

/// Convex pieces of convex `poly` outside convex `hole` (both counter-clockwise): piece i is what lies
/// beyond hole edge i and inside the edges before it. Slivers under a unit wide are dropped.
pub fn minus_convex(poly: &[V2], hole: &[V2]) -> Vec<Vec<V2>> {
    // the hole's edge lines would still cut a slab it misses
    if overlap_area(poly, hole) < 1e-6 {
        return vec![poly.to_vec()];
    }
    let mut rest: Vec<(V2, Lab)> = poly.iter().map(|p| (*p, Lab::Rim)).collect();
    let mut out = Vec::new();
    let n = hole.len();
    for i in 0..n {
        let a = hole[i];
        let e = sub2(hole[(i + 1) % n], a);
        let outward = [e[1], -e[0]];
        let beyond = clip_poly(&rest, a, mul2(outward, -1.0), Lab::Rim);
        if beyond.len() >= 3 && sliver_free(&beyond) {
            out.push(beyond.iter().map(|p| p.0).collect());
        }
        rest = clip_poly(&rest, a, outward, Lab::Rim);
        if rest.len() < 3 {
            break;
        }
    }
    out
}

/// Area over half the perimeter: about the width of a thin piece.
fn sliver_free(p: &[(V2, Lab)]) -> bool {
    let n = p.len();
    let per: f64 = (0..n).map(|i| len2(sub2(p[(i + 1) % n].0, p[i].0))).sum();
    area(p) / (per / 2.0).max(1e-9) >= 1.0
}

/// Area of the overlap of two convex counter-clockwise polygons.
pub fn overlap_area(poly: &[V2], other: &[V2]) -> f64 {
    let mut rest: Vec<(V2, Lab)> = poly.iter().map(|p| (*p, Lab::Rim)).collect();
    let n = other.len();
    for i in 0..n {
        let a = other[i];
        let e = sub2(other[(i + 1) % n], a);
        rest = clip_poly(&rest, a, [e[1], -e[0]], Lab::Rim);
        if rest.len() < 3 {
            return 0.0;
        }
    }
    area(&rest)
}

/// A slab's convex pieces once its holes are cut out.
pub fn slab_pieces(poly: &[V2], holes: &[Vec<V2>]) -> Vec<Vec<V2>> {
    let mut pieces = vec![poly.to_vec()];
    for h in holes {
        pieces = pieces.iter().flat_map(|p| minus_convex(p, h)).collect();
    }
    pieces
}

pub fn is_convex_ccw(poly: &[V2]) -> bool {
    let n = poly.len();
    n >= 3 && (0..n).all(|i| cross2(sub2(poly[(i + 1) % n], poly[i]), sub2(poly[(i + 2) % n], poly[(i + 1) % n])) > -1e-9)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_cut_slabs() {
        let sq = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let hole = vec![[40.0, 40.0], [60.0, 40.0], [60.0, 60.0], [40.0, 60.0]];
        let p = slab_pieces(&sq, &[hole.clone()]);
        let a: f64 = p.iter().map(|x| area(&x.iter().map(|q| (*q, Lab::Rim)).collect::<Vec<_>>())).sum();
        assert_eq!(p.len(), 4);
        assert!((a - 9600.0).abs() < 1e-6, "{a}");
        assert!(p.iter().all(|x| is_convex_ccw(x)));
        // a hole off the slab leaves it whole; one over its edge trims it
        assert_eq!(slab_pieces(&sq, &[vec![[200.0, 0.0], [220.0, 0.0], [220.0, 20.0], [200.0, 20.0]]]), vec![sq.clone()]);
        let p = slab_pieces(&sq, &[vec![[90.0, 40.0], [120.0, 40.0], [120.0, 60.0], [90.0, 60.0]]]);
        let a: f64 = p.iter().map(|x| area(&x.iter().map(|q| (*q, Lab::Rim)).collect::<Vec<_>>())).sum();
        assert!((a - 9800.0).abs() < 1e-6, "{a}");
        assert!((overlap_area(&sq, &hole) - 400.0).abs() < 1e-6);
        // a hole half a unit from the edge leaves no sliver
        let p = slab_pieces(&sq, &[vec![[0.5, 40.0], [60.0, 40.0], [60.0, 60.0], [0.5, 60.0]]]);
        assert_eq!(p.len(), 3);
    }

    fn mats() -> Mats {
        Mats { out: "O".into(), inn: "I".into(), edge: "E".into() }
    }

    fn wall(a: V2, b: V2) -> Wall {
        Wall { a, b, bottom: -16.0, base: 0.0, top: 128.0, t: 8.0, mats: mats(), openings: vec![], crenel: 0.0 }
    }

    #[test]
    fn battlements_stand_on_the_top() {
        for t in [12.0, 48.0] {
            let ws = vec![
                Wall { t, crenel: 24.0, ..wall([0.0, 0.0], [200.0, 0.0]) },
                Wall { t, crenel: 24.0, ..wall([200.0, 0.0], [200.0, 160.0]) },
            ];
            let cuts = joints(&ws);
            let p = wall_pieces(&ws[0], &cuts[0]).unwrap();
            // laid out between the free end and the inner corner, the last one carried on to the outer corner;
            // on a plain wall each one is the top of the column under it: a piece per merlon and per gap; the
            // one at the corner stays a block of its own, on a thick wall the one at the free end too
            let topped: Vec<&Cell> = p.cells.iter().filter(|c| c.band[0] < -t / 2.0 + 1e-9 && c.elev.iter().any(|(q, _)| (q[1] - 152.0).abs() < 1e-9)).collect();
            let alone = if t > 20.0 { 2 } else { 1 };
            assert_eq!((topped.len(), p.merlons.len()), (5 - alone, alone), "merlons on 200 units at t={t}");
            assert_eq!(p.cells.len(), if t > 20.0 { 18 } else { 9 }, "pieces at t={t}");
            assert!(topped.iter().all(|c| c.back == (t > 20.0)));
            for x in &p.merlons {
                assert!((x.lo.c - 128.0).abs() < 1e-9 && (x.hi.c - 152.0).abs() < 1e-9);
                for (q, _) in &x.poly {
                    // flush with the outer face, a parapet on the outer side of a thick wall
                    let off = q[1];
                    assert!(off >= -t / 2.0 - 1e-9 && (off <= t / 2.0 + 1e-9), "{off}");
                    assert!(t <= 20.0 || off <= -t / 2.0 + 16.0 + 1e-9, "{off}");
                }
                assert!(x.poly.iter().any(|(q, _)| (q[1] + t / 2.0).abs() < 1e-9));
            }
            let sides = wall_sides(&ws[0], &cuts[0], 0.0).unwrap();
            for s in &sides {
                corners(s);
            }
        }
    }

    /// Corners of a brush from its sides, through the editor's own face builder.
    fn corners(sides: &[SideSpec]) -> Vec<V3> {
        let mut nl = 0;
        let (_, t) = solid_text(sides, "\n", &mut || {
            nl += 1;
            nl
        });
        let s = crate::brushedit::parse(&t).expect("parses");
        let (faces, _) = crate::brush::solid_faces(&s);
        assert_eq!(faces.len(), sides.len(), "every side has a face: {t}");
        faces.into_iter().flat_map(|f| f.verts).collect()
    }

    #[test]
    fn square_corner_is_mitred_without_overlap() {
        let ws = vec![wall([0.0, 0.0], [256.0, 0.0]), wall([256.0, 0.0], [256.0, 256.0])];
        let j = joints(&ws);
        assert!(j[0][1].contact && j[1][0].contact);
        assert!(!j[0][0].contact && !j[1][1].contact);
        let s0 = wall_sides(&ws[0], &j[0], 0.0).unwrap();
        let s1 = wall_sides(&ws[1], &j[1], 0.0).unwrap();
        assert_eq!((s0.len(), s1.len()), (1, 1));
        let c0 = corners(&s0[0]);
        let c1 = corners(&s1[0]);
        // the outer corner (260, -4) belongs to both, the inner (252, 4) too: they share the mitre face
        let has = |c: &[V3], x: f64, y: f64| c.iter().any(|p| (p[0] - x).abs() < 1e-6 && (p[1] - y).abs() < 1e-6);
        assert!(has(&c0, 260.0, -4.0) && has(&c0, 252.0, 4.0));
        assert!(has(&c1, 260.0, -4.0) && has(&c1, 252.0, 4.0));
        // nothing of wall 0 lies beyond the mitre line x - y = 256
        assert!(c0.iter().all(|p| p[0] - p[1] <= 256.0 + 1e-6 + 8.0 && p[0] <= 260.0 + 1e-6));
        // the mitre side is nodraw, the free end shows the edge material
        assert!(s0[0].iter().any(|s| s.mat == NODRAW));
        assert!(s0[0].iter().filter(|s| s.mat == "E").count() >= 2);
    }

    #[test]
    fn tee_stops_at_the_face() {
        let ws = vec![wall([0.0, 0.0], [256.0, 0.0]), wall([128.0, 0.0], [128.0, 128.0])];
        let j = joints(&ws);
        assert!(!j[0][0].contact && !j[0][1].contact);
        let c = corners(&wall_sides(&ws[1], &j[1], 0.0).unwrap()[0]);
        let ymin = c.iter().map(|p| p[1]).fold(f64::MAX, f64::min);
        assert!((ymin - 4.0).abs() < 1e-6, "{ymin}");
    }

    #[test]
    fn door_and_window_split_into_boxes() {
        let mut w = wall([0.0, 0.0], [256.0, 0.0]);
        w.openings.push(Opening { kind: "door".into(), at: 64.0, w: 48.0, z0: 0.0, h: 96.0, arch: false, leaf: false, flip: false });
        w.openings.push(Opening { kind: "window".into(), at: 180.0, w: 40.0, z0: 48.0, h: 40.0, arch: false, leaf: false, flip: false });
        let j = joints(std::slice::from_ref(&w));
        let p = wall_pieces(&w, &j[0]).unwrap();
        // 3 piers, door: threshold + lintel, window: sill + lintel
        assert_eq!(p.cells.len() + p.merlons.len(), 7);
        for s in wall_sides(&w, &j[0], 0.0).unwrap() {
            corners(&s);
        }
        let bad = Opening { kind: "door".into(), at: 10.0, w: 48.0, z0: 0.0, h: 96.0, arch: false, leaf: false, flip: false };
        w.openings.push(bad);
        assert!(wall_pieces(&w, &j[0]).is_err());
    }

    #[test]
    fn arch_wedges_are_valid_brushes() {
        let mut w = wall([0.0, 0.0], [256.0, 0.0]);
        w.openings.push(Opening { kind: "arch".into(), at: 128.0, w: 64.0, z0: 0.0, h: 100.0, arch: true, leaf: false, flip: false });
        let j = joints(std::slice::from_ref(&w));
        let sides = wall_sides(&w, &j[0], 0.0).unwrap();
        assert_eq!(sides.len(), 2 + 1 + 2 * arch_chords(32.0));
        assert_eq!(arch_chords(32.0), 4);
        assert!((6..=8).contains(&arch_chords(64.0)), "gate: {}", arch_chords(64.0));
        assert!((6..=8).contains(&arch_chords(60.0)));
        for s in &sides {
            corners(s);
        }
    }

    /// Every point of the wall above the arch's curve is inside one of its brushes.
    #[test]
    fn arch_crown_is_closed() {
        for (ow, oh) in [(64.0, 100.0), (56.0, 112.0), (128.0, 112.0), (200.0, 120.0)] {
            let mut w = wall([0.0, 0.0], [256.0, 0.0]);
            w.openings.push(Opening { kind: "arch".into(), at: 128.0, w: ow, z0: 0.0, h: oh, arch: true, leaf: false, flip: false });
            let j = joints(std::slice::from_ref(&w));
            let solids: Vec<Vec<crate::brush::Face>> = wall_sides(&w, &j[0], 0.0)
                .unwrap()
                .iter()
                .map(|s| {
                    let mut nl = 0;
                    let (_, t) = solid_text(s, "\n", &mut || {
                        nl += 1;
                        nl
                    });
                    crate::brush::solid_faces(&crate::brushedit::parse(&t).unwrap()).0
                })
                .collect();
            let inside = |p: V3| solids.iter().any(|fs| fs.iter().all(|f| dot3(f.normal, sub3(p, f.verts[0])) <= 0.01));
            let (ru, rz) = (ow / 2.0, (ow / 2.0f64).min(oh));
            for i in 0..=40 {
                let u = 128.0 - ru + ow * i as f64 / 40.0;
                let x = (u - 128.0) / ru;
                let curve = oh - rz + rz * (1.0 - x * x).max(0.0).sqrt();
                for z in [curve + 1.5, (curve + w.top) / 2.0, w.top - 0.5] {
                    if z < w.top {
                        assert!(inside([u, 0.0, z]), "{ow}x{oh}: hole at u {u:.1} z {z:.1}");
                    }
                }
            }
        }
    }

    type Brush = Vec<(Vec<V3>, V3, SideSpec)>;

    /// Every brush of the walls as written and read back: faces with their side.
    fn brushes(ws: &[Wall]) -> Vec<(usize, Brush)> {
        let cuts = joints(ws);
        let offs = tex_offsets(ws);
        let mut out = vec![];
        for (i, w) in ws.iter().enumerate() {
            for sides in wall_sides(w, &cuts[i], offs[i]).unwrap() {
                let mut nl = 0;
                let (_, t) = solid_text(&sides, "\n", &mut || {
                    nl += 1;
                    nl
                });
                let (faces, _) = crate::brush::solid_faces(&crate::brushedit::parse(&t).unwrap());
                assert_eq!(faces.len(), sides.len(), "every side has a face: {t}");
                out.push((i, faces.into_iter().map(|f| (f.verts.clone(), f.normal, sides[f.side_index].clone())).collect()));
            }
        }
        out
    }

    fn texel(s: &SideSpec, p: V3) -> (f64, f64) {
        (dot3(p, s.u.0) / TEX_SCALE + s.u.1, dot3(p, s.v.0) / TEX_SCALE + s.v.1)
    }

    fn seg_d3(p: V3, a: V3, b: V3) -> (f64, f64) {
        let ab = sub3(b, a);
        let l2 = dot3(ab, ab);
        let t = if l2 < 1e-12 { 0.0 } else { (dot3(sub3(p, a), ab) / l2).clamp(0.0, 1.0) };
        let q = add3(a, mul3(ab, t));
        let e = sub3(p, q);
        (dot3(e, e).sqrt(), t)
    }

    /// The opening's outline over `u`: from its sill (or the foot) to its head (or the top).
    fn in_hole(w: &Wall, zb: f64, zt: f64, u: f64, z: f64) -> bool {
        w.openings.iter().any(|o| {
            let floor = w.base + o.z0;
            let f = if floor - zb >= 1.0 { floor } else { f64::MIN };
            if u <= o.u0() || u >= o.u1() || z <= f {
                return false;
            }
            let top = if o.arch {
                let (_, c) = arch_corners(o, floor);
                let k = c.windows(2).position(|p| u >= p[0][0] && u <= p[1][0]).unwrap();
                let (p, q) = (c[k], c[k + 1]);
                p[1] + (q[1] - p[1]) * (u - p[0]) / (q[0] - p[0])
            } else if zt - (floor + o.h) >= 1.0 {
                floor + o.h
            } else {
                f64::MAX
            };
            z < top
        })
    }

    /// What `walls_are_one_surface` asserts on a set of walls: the pieces of each wall fill it outside its
    /// openings once and nothing inside them, no corner of a seen face lies on an edge of another seen face,
    /// a wall's outer faces are one plane, and the texture runs on across every joint of faces at under 60°.
    fn one_surface(ws: &[Wall], label: &str) -> usize {
        let bs = brushes(ws);
        let cuts = joints(ws);
        // union = wall minus openings
        for (i, w) in ws.iter().enumerate() {
            let tee = cuts[i].iter().any(|c| c.butt) && cuts[i].iter().all(|c| c.butt || !c.contact);
            let sh = if tee { RECESS } else { 0.0 };
            let (zb, zt) = (w.bottom + sh, w.top - sh);
            let (d, n, h) = (w.dir(), w.normal(), w.t / 2.0);
            let mine: Vec<&Brush> = bs.iter().filter(|(k, _)| *k == i).map(|(_, b)| b).collect();
            let mut u = -h - 8.0 + 0.137;
            while u < w.len() + h + 8.0 {
                for s in [-h + 0.31, 0.123, h - 0.29] {
                    let xy = add2(add2(w.a, mul2(d, u)), mul2(n, s));
                    if cuts[i].iter().any(|c| dot2(sub2(xy, c.q), c.m) >= -1e-3) {
                        continue;
                    }
                    let mut z = zb + 0.21;
                    while z < zt {
                        let p = [xy[0], xy[1], z];
                        let near = mine.iter().any(|b| b.iter().any(|(v, nn, _)| dot3(*nn, sub3(p, v[0])).abs() < 1e-3));
                        if !near {
                            let k = mine.iter().filter(|b| b.iter().all(|(v, nn, _)| dot3(*nn, sub3(p, v[0])) < 0.0)).count();
                            let want = if in_hole(w, zb, zt, u, z) { 0 } else { 1 };
                            assert_eq!(k, want, "{label}: wall {i} at u {u:.2} s {s:.2} z {z:.2}");
                        }
                        z += 2.7;
                    }
                }
                u += 2.9;
            }
            // the outer faces are one plane
            let outer: Vec<(V3, f64)> = mine.iter().flat_map(|b| b.iter()).filter(|(_, _, s)| s.mat == "O").map(|(_, _, s)| plane_of(&s.pts)).collect();
            for p in &outer {
                assert!((dot3(p.0, outer[0].0) - 1.0).abs() < 1e-9 && (p.1 - outer[0].1).abs() < 1e-3, "{label}: wall {i} outer faces off one plane");
            }
        }
        // t-junctions between seen faces
        let seen: Vec<(usize, &Vec<V3>, &SideSpec, V3)> = bs.iter().enumerate().flat_map(|(bi, (_, b))| b.iter().filter(|(_, _, s)| s.mat != NODRAW).map(move |(v, nn, s)| (bi, v, s, *nn))).collect();
        let mut tj = 0;
        for (fi, (_, fv, fs, _)) in seen.iter().enumerate() {
            for e in 0..fv.len() {
                let (a, b) = (fv[e], fv[(e + 1) % fv.len()]);
                for (gi, (_, gv, _, _)) in seen.iter().enumerate() {
                    if gi == fi {
                        continue;
                    }
                    for v in gv.iter() {
                        let (dd, _) = seg_d3(*v, a, b);
                        let ends = seg_d3(*v, a, a).0.min(seg_d3(*v, b, b).0);
                        if dd < 0.01 && ends > 0.01 {
                            tj += 1;
                            if tj <= 3 {
                                eprintln!("{label}: corner {v:?} on an edge of a {} face {a:?}-{b:?}", fs.mat);
                            }
                        }
                    }
                }
            }
        }
        // texture runs on across joints
        for (fi, (bf, fv, fs, fnrm)) in seen.iter().enumerate() {
            for (bg, gv, gs, gnrm) in seen.iter().skip(fi + 1).filter(|(bg, _, gs, _)| bg != bf && gs.mat == fs.mat) {
                if dot3(*fnrm, *gnrm) < 0.5 {
                    continue;
                }
                for e in 0..fv.len() {
                    let (a, b) = (fv[e], fv[(e + 1) % fv.len()]);
                    for k in 0..gv.len() {
                        let (c, dd) = (gv[k], gv[(k + 1) % gv.len()]);
                        // a shared stretch: both ends of one edge on the other's line
                        if seg_d3(c, a, b).0 < 0.01 && seg_d3(dd, a, b).0 < 0.01 && seg_d3(c, dd, dd).0 > 0.01 {
                            // whole periods apart look the same
                            let same = |a: f64, b: f64| {
                                let k = (a - b) / SHIFT_PERIOD;
                                (k - k.round()).abs() * SHIFT_PERIOD < 0.05
                            };
                            for p in [c, dd] {
                                let (x, y) = (texel(fs, p), texel(gs, p));
                                assert!(same(x.0, y.0) && same(x.1, y.1), "{label}: texture jumps at {p:?}: {x:?} vs {y:?} ({})", fs.mat);
                            }
                            // one wall's pieces meeting in a plane must not merge in vbsp
                            let (pf, pg) = (plane_of(&fs.pts), plane_of(&gs.pts));
                            if bs[*bf].0 == bs[*bg].0 &&dot3(pf.0, pg.0) > 1.0 - 1e-9 && (pf.1 - pg.1).abs() < 1e-4 {
                                assert!(fs.u.1 != gs.u.1, "{label}: two pieces meet in one plane with one texinfo at {c:?}-{dd:?} ({})", fs.mat);
                            }
                        }
                    }
                }
            }
        }
        tj
    }

    #[test]
    fn walls_are_one_surface() {
        let op = |at: f64, w: f64, z0: f64, h: f64, arch: bool| Opening { kind: if arch { "arch" } else { "window" }.into(), at, w, z0, h, arch, leaf: false, flip: false };
        let sets: Vec<(&str, Vec<Opening>)> = vec![
            ("none", vec![]),
            ("door", vec![op(100.0, 56.0, 0.0, 112.0, false)]),
            ("window", vec![op(100.0, 40.0, 48.0, 48.0, false)]),
            ("arch", vec![op(150.0, 64.0, 0.0, 120.0, true)]),
            ("gate", vec![op(192.0, 128.0, 0.0, 128.0, true)]),
            ("narrow arch", vec![op(150.5, 33.0, 0.0, 90.0, true)]),
            ("three", vec![op(80.0, 56.0, 0.0, 112.0, false), op(190.0, 40.0, 48.0, 48.0, false), op(300.0, 56.0, 0.0, 112.0, true)]),
            ("near the top", vec![op(100.0, 40.0, 48.0, 108.0, false)]),
            ("full height", vec![op(100.0, 48.0, 0.0, 160.0, false)]),
            ("close pair", vec![op(100.0, 48.0, 0.0, 120.0, true), op(156.0, 48.0, 0.0, 120.0, true)]),
        ];
        for t in [12.0, 64.0] {
            for bottom in [-16.0, 0.0] {
                for crenel in [0.0, 24.0] {
                    for (name, ops) in &sets {
                        let w0 = Wall { a: [0.0, 0.0], b: [384.0, 0.0], bottom, base: 0.0, top: 160.0, t, mats: mats(), openings: ops.clone(), crenel };
                        let label = format!("{name} t {t} bottom {bottom} merlons {crenel}");
                        let alone = one_surface(std::slice::from_ref(&w0), &format!("{label}, alone"));
                        // a corner and a wall standing in a T between two others
                        let w1 = Wall { a: [384.0, 0.0], b: [384.0, 320.0], openings: vec![], ..w0.clone() };
                        let corner = one_surface(&[w0.clone(), w1], &format!("{label}, corner"));
                        let tee = vec![
                            Wall { a: [0.0, -200.0], b: [0.0, 200.0], openings: vec![], ..w0.clone() },
                            Wall { a: [400.0, 200.0], b: [400.0, -200.0], openings: vec![], ..w0.clone() },
                            Wall { b: [400.0, 0.0], ..w0.clone() },
                        ];
                        let between = one_surface(&tee, &format!("{label}, between"));
                        // turned 45°
                        let k = std::f64::consts::FRAC_1_SQRT_2;
                        let turned = one_surface(&[Wall { b: [384.0 * k, 384.0 * k], ..w0.clone() }], &format!("{label}, 45°"));
                        assert_eq!(alone + corner + between + turned, 0, "{label}: t-junctions alone {alone} corner {corner} between {between} turned {turned}");
                    }
                }
            }
        }
    }

    #[test]
    fn closed_room_mitres_all_corners_and_texture_runs_on() {
        let r = [[0.0, 0.0], [256.0, 0.0], [256.0, 192.0], [0.0, 192.0]];
        let ws: Vec<Wall> = (0..4).map(|i| wall(r[i], r[(i + 1) % 4])).collect();
        let j = joints(&ws);
        assert!(j.iter().all(|c| c[0].contact && c[1].contact));
        assert_eq!(tex_offsets(&ws), vec![0.0, 256.0, 448.0, 704.0]);
        let inner = inset(&r, 4.0).unwrap();
        assert_eq!(inner[0], [4.0, 4.0]);
        corners(&slab_sides(&inner, -8.0, 0.0, "F", "E", "E"));
    }

    #[test]
    fn diagonal_wall_brush_parses() {
        let ws = vec![wall([0.0, 0.0], [128.0, 128.0]), wall([128.0, 128.0], [256.0, 128.0])];
        let j = joints(&ws);
        for (w, c) in ws.iter().zip(&j) {
            corners(&wall_sides(w, c, 0.0).unwrap()[0]);
        }
    }
}
