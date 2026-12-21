//! Scene commands for an outside assistant working on the open map: what the person selected, what stands in a
//! region (with paging), free space for a new object, collisions, a one-call map check, and the few edits the
//! older commands lack (a block from points, moving corners and faces, face looks by explicit faces, ground
//! heights and blend), and what makes the map slow with the editor's fixes for it. Every edit goes through the
//! editor's own history, so undo and «Онлайн» work as for a person's edit.
//!
//! All positions and sizes are Source units (1 unit = 1 inch), axes as in Hammer: +x east, +y north, +z up.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::brushes::Brushes;
use crate::doc::SolidOwner;
use crate::editor::{self, Editor, Ents, Selection};
use crate::scene::to_source;

pub type V3 = [f64; 3];

// ------------------------------------------------------------------------------------------ vectors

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
fn unit(a: V3) -> Option<V3> {
    let l = len(a);
    (l > 1e-9).then(|| mul(a, 1.0 / l))
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r2v(v: V3) -> V3 {
    [r2(v[0]), r2(v[1]), r2(v[2])]
}
fn src(v: Vec3) -> V3 {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}
fn bevy(p: V3) -> Vec3 {
    Vec3::from_array(crate::scene::to_bevy(p))
}

fn bounds_of(pts: &[V3]) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn boxes_touch(a: (V3, V3), b: (V3, V3), margin: f64) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] + margin && b.0[k] <= a.1[k] + margin)
}

// ------------------------------------------------------------------------------------------ convex bodies

/// A convex body for overlap tests: its corners, and the face normals and edge directions that can separate it
/// from another one. A point cloud (a model's collision piece) has corners only.
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub pts: Vec<V3>,
    pub normals: Vec<V3>,
    pub edges: Vec<V3>,
    pub lo: V3,
    pub hi: V3,
}

fn push_dir(list: &mut Vec<V3>, d: V3) {
    let Some(u) = unit(d) else { return };
    if !list.iter().any(|q| dot(*q, u).abs() > 1.0 - 1e-6) {
        list.push(u);
    }
}

impl Body {
    pub fn from_box(lo: V3, hi: V3) -> Body {
        let pts: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
        let axes = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        Body { pts, normals: axes.clone(), edges: axes, lo, hi }
    }

    /// A turned box: its eight corners and its three axes.
    pub fn from_obb(corners: Vec<V3>, axes: [V3; 3]) -> Body {
        let (lo, hi) = bounds_of(&corners);
        let mut n = Vec::new();
        for a in axes {
            push_dir(&mut n, a);
        }
        Body { pts: corners, normals: n.clone(), edges: n, lo, hi }
    }

    pub fn from_points(pts: Vec<V3>, axes: &[V3]) -> Body {
        let (lo, hi) = bounds_of(&pts);
        let mut n = Vec::new();
        for a in axes {
            push_dir(&mut n, *a);
        }
        Body { pts, normals: n, edges: Vec::new(), lo, hi }
    }

    /// A point cloud's convex hull with its real faces and edges, so separating axes give the true depth; a cloud
    /// without volume keeps its points and the given axes only.
    pub fn from_hull(pts: Vec<V3>, axes: &[V3]) -> Body {
        let tris = hull_tris(&pts);
        Body::from_tris(pts, tris.as_deref(), axes)
    }

    /// [`Body::from_hull`] with the hull's triangles already known (they stay valid under any placement).
    pub fn from_tris(pts: Vec<V3>, tris: Option<&[[usize; 3]]>, axes: &[V3]) -> Body {
        let Some(tris) = tris.filter(|t| t.iter().flatten().all(|i| *i < pts.len())) else { return Body::from_points(pts, axes) };
        let mut used: Vec<usize> = tris.iter().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        let mut normals = Vec::new();
        let mut edges = Vec::new();
        for t in tris {
            let [a, b, c] = t.map(|i| pts[i]);
            push_dir(&mut normals, cross(sub(b, a), sub(c, a)));
            for (p, q) in [(a, b), (b, c), (c, a)] {
                push_dir(&mut edges, sub(q, p));
            }
        }
        let hull: Vec<V3> = used.into_iter().map(|i| pts[i]).collect();
        let (lo, hi) = bounds_of(&hull);
        Body { pts: hull, normals, edges, lo, hi }
    }

    pub fn moved(&self, v: V3) -> Body {
        Body { pts: self.pts.iter().map(|p| add(*p, v)).collect(), normals: self.normals.clone(), edges: self.edges.clone(), lo: add(self.lo, v), hi: add(self.hi, v) }
    }

    /// A body with every face and edge known: separating axes then measure the true depth.
    pub fn exact(&self) -> bool {
        !self.edges.is_empty()
    }

    /// The body of a brush from its face polygons.
    pub fn from_faces(faces: &[(Vec<V3>, V3)]) -> Option<Body> {
        let mut pts: Vec<V3> = Vec::new();
        let mut normals = Vec::new();
        let mut edges = Vec::new();
        for (poly, n) in faces {
            push_dir(&mut normals, *n);
            for (i, p) in poly.iter().enumerate() {
                if !pts.iter().any(|q| len(sub(*q, *p)) < 1e-3) {
                    pts.push(*p);
                }
                push_dir(&mut edges, sub(poly[(i + 1) % poly.len()], *p));
            }
        }
        if pts.len() < 4 {
            return None;
        }
        let (lo, hi) = bounds_of(&pts);
        Some(Body { pts, normals, edges, lo, hi })
    }

    fn span(&self, n: V3) -> (f64, f64) {
        self.pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| {
            let d = dot(*p, n);
            (a.min(d), b.max(d))
        })
    }

    fn support(&self, d: V3) -> V3 {
        *self.pts.iter().max_by(|a, b| dot(**a, d).total_cmp(&dot(**b, d))).unwrap_or(&[0.0; 3])
    }
}

/// How deep `a` goes into `b` and which way `a` should move to come out, by separating axes: the faces of both,
/// the world axes and the crossings of their edges. None when an axis separates them. For two polyhedra with
/// their edges this is exact; a point cloud without edges may report a shallow overlap that is not there, which
/// [`gjk`] then rules out.
pub fn sat(a: &Body, b: &Body) -> Option<(f64, V3)> {
    let mut axes: Vec<V3> = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for n in a.normals.iter().chain(&b.normals) {
        push_dir(&mut axes, *n);
    }
    if crosses_fit(a, b) {
        for ea in &a.edges {
            for eb in &b.edges {
                push_dir(&mut axes, cross(*ea, *eb));
            }
        }
    }
    let mut best: Option<(f64, V3)> = None;
    for n in axes {
        let (a0, a1) = a.span(n);
        let (b0, b1) = b.span(n);
        let up = b1 - a0;
        let down = a1 - b0;
        if up <= 0.0 || down <= 0.0 {
            return None;
        }
        let (d, dir) = if up < down { (up, n) } else { (down, mul(n, -1.0)) };
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, dir));
        }
    }
    best
}

/// Whether two convex point sets meet (Gilbert–Johnson–Keerthi on their Minkowski difference).
pub fn gjk(a: &Body, b: &Body) -> bool {
    let s = |d: V3| sub(a.support(d), b.support(mul(d, -1.0)));
    let ca = mul(a.pts.iter().fold([0.0; 3], |x, p| add(x, *p)), 1.0 / a.pts.len().max(1) as f64);
    let cb = mul(b.pts.iter().fold([0.0; 3], |x, p| add(x, *p)), 1.0 / b.pts.len().max(1) as f64);
    let mut d = sub(ca, cb);
    if len(d) < 1e-9 {
        d = [1.0, 0.0, 0.0];
    }
    let mut simplex: Vec<V3> = vec![s(d)];
    d = mul(simplex[0], -1.0);
    for _ in 0..96 {
        if len(d) < 1e-9 {
            return true;
        }
        let p = s(d);
        if dot(p, d) < 1e-9 {
            return false;
        }
        simplex.push(p);
        if next_simplex(&mut simplex, &mut d) {
            return true;
        }
    }
    true
}

fn line_case(simplex: &mut Vec<V3>, d: &mut V3, b: V3, a: V3) -> bool {
    let ab = sub(b, a);
    let ao = mul(a, -1.0);
    if dot(ab, ao) > 0.0 {
        let n = cross(cross(ab, ao), ab);
        if len(n) < 1e-12 {
            // the origin lies on the segment
            return true;
        }
        *simplex = vec![b, a];
        *d = n;
    } else {
        *simplex = vec![a];
        *d = ao;
    }
    false
}

fn tri_case(simplex: &mut Vec<V3>, d: &mut V3, c: V3, b: V3, a: V3) -> bool {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ao = mul(a, -1.0);
    let abc = cross(ab, ac);
    if len(abc) < 1e-12 {
        let far = if len(ab) >= len(ac) { b } else { c };
        return line_case(simplex, d, far, a);
    }
    if dot(cross(abc, ac), ao) > 0.0 {
        if dot(ac, ao) > 0.0 {
            *simplex = vec![c, a];
            *d = cross(cross(ac, ao), ac);
            if len(*d) < 1e-12 {
                return true;
            }
            false
        } else {
            line_case(simplex, d, b, a)
        }
    } else if dot(cross(ab, abc), ao) > 0.0 {
        line_case(simplex, d, b, a)
    } else {
        let side = dot(abc, ao);
        if side.abs() < 1e-12 {
            return true;
        }
        if side > 0.0 {
            *simplex = vec![c, b, a];
            *d = abc;
        } else {
            *simplex = vec![b, c, a];
            *d = mul(abc, -1.0);
        }
        false
    }
}

fn next_simplex(simplex: &mut Vec<V3>, d: &mut V3) -> bool {
    match simplex.len() {
        2 => {
            let (b, a) = (simplex[0], simplex[1]);
            line_case(simplex, d, b, a)
        }
        3 => {
            let (c, b, a) = (simplex[0], simplex[1], simplex[2]);
            tri_case(simplex, d, c, b, a)
        }
        _ => {
            let (dd, c, b, a) = (simplex[0], simplex[1], simplex[2], simplex[3]);
            let ao = mul(a, -1.0);
            let vol = dot(sub(dd, a), cross(sub(b, a), sub(c, a)));
            if vol.abs() < 1e-12 {
                return tri_case(simplex, d, c, b, a);
            }
            // each face through the newest point, its normal turned away from the corner opposite it
            for (p, q, opp) in [(b, c, dd), (c, dd, b), (dd, b, c)] {
                let mut n = cross(sub(p, a), sub(q, a));
                if dot(n, sub(opp, a)) > 0.0 {
                    n = mul(n, -1.0);
                }
                if dot(n, ao) > 0.0 {
                    return tri_case(simplex, d, q, p, a);
                }
            }
            true
        }
    }
}

/// Depth and way out when `a` and `b` really overlap by more than `tol`.
pub fn overlap(a: &Body, b: &Body, tol: f64) -> Option<(f64, V3)> {
    if !boxes_touch((a.lo, a.hi), (b.lo, b.hi), 0.0) {
        return None;
    }
    let (depth, dir) = sat(a, b)?;
    if depth <= tol {
        return None;
    }
    gjk(a, b).then_some((depth, dir))
}

/// Edge crossings past this many are not tried: the depth found is then only an upper bound.
const MAX_CROSSES: usize = 40_000;

fn crosses_fit(a: &Body, b: &Body) -> bool {
    a.edges.len() * b.edges.len() <= MAX_CROSSES
}

/// Whether [`sat`] tries every axis that can separate the two, so its depth is the true one.
pub fn depth_exact(a: &Body, b: &Body) -> bool {
    a.exact() && b.exact() && crosses_fit(a, b)
}

/// Triangles of the convex hull of `pts` by index, wound outward; None when the points span no volume.
pub fn hull_tris(pts: &[V3]) -> Option<Vec<[usize; 3]>> {
    let n = pts.len();
    if !(4..=4096).contains(&n) {
        return None;
    }
    let (lo, hi) = bounds_of(pts);
    let eps = 1e-6 * len(sub(hi, lo)).max(1.0);
    let far = |from: &dyn Fn(V3) -> f64| (0..n).max_by(|i, j| from(pts[*i]).total_cmp(&from(pts[*j]))).unwrap_or(0);
    let i0 = 0;
    let i1 = far(&|p| len(sub(p, pts[i0])));
    let line = unit(sub(pts[i1], pts[i0]))?;
    let i2 = far(&|p| len(cross(sub(p, pts[i0]), line)));
    let pn = unit(cross(sub(pts[i1], pts[i0]), sub(pts[i2], pts[i0])))?;
    let i3 = far(&|p| dot(sub(p, pts[i0]), pn).abs());
    if dot(sub(pts[i3], pts[i0]), pn).abs() <= eps {
        return None;
    }
    let inner = mul(add(add(pts[i0], pts[i1]), add(pts[i2], pts[i3])), 0.25);
    let normal = |f: &[usize; 3]| unit(cross(sub(pts[f[1]], pts[f[0]]), sub(pts[f[2]], pts[f[0]])));
    let mut faces: Vec<[usize; 3]> = Vec::new();
    for mut f in [[i0, i1, i2], [i0, i1, i3], [i0, i2, i3], [i1, i2, i3]] {
        let nf = normal(&f)?;
        if dot(nf, sub(inner, pts[f[0]])) > 0.0 {
            f.swap(1, 2);
        }
        faces.push(f);
    }
    for p in 0..n {
        if [i0, i1, i2, i3].contains(&p) {
            continue;
        }
        let sees = |f: &[usize; 3]| normal(f).is_some_and(|nf| dot(nf, sub(pts[p], pts[f[0]])) > eps);
        if !faces.iter().any(|f| sees(f)) {
            continue;
        }
        let (seen, kept): (Vec<[usize; 3]>, Vec<[usize; 3]>) = std::mem::take(&mut faces).into_iter().partition(|f| sees(f));
        let edges: HashSet<(usize, usize)> = seen.iter().flat_map(|f| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])]).collect();
        faces = kept;
        for &(a, b) in &edges {
            if !edges.contains(&(b, a)) {
                faces.push([a, b, p]);
            }
        }
    }
    Some(faces)
}

/// How two things made of convex pieces overlap: the deepest pair of pieces, whether that depth is the true one,
/// and one straight move of `a` that clears every piece of `b`, checked again against all of them.
#[derive(Clone, Debug)]
pub struct Contact {
    pub depth: f64,
    pub exact: bool,
    pub mv: Option<V3>,
}

pub fn contact(a: &[Body], b: &[Body], tol: f64) -> Option<Contact> {
    let mut hits: Vec<(f64, V3, bool)> = Vec::new();
    for x in a {
        for y in b {
            if let Some((d, dir)) = overlap(x, y, tol) {
                hits.push((d, dir, depth_exact(x, y)));
            }
        }
    }
    if hits.is_empty() {
        return None;
    }
    let depth = hits.iter().map(|h| h.0).fold(0.0, f64::max);
    let exact = hits.iter().all(|h| h.2);
    let mut dirs: Vec<V3> = Vec::new();
    for h in &hits {
        push_signed(&mut dirs, h.1);
    }
    for k in 0..3 {
        let mut e = [0.0; 3];
        e[k] = 1.0;
        push_signed(&mut dirs, e);
        push_signed(&mut dirs, mul(e, -1.0));
    }
    let clear = |v: V3| a.iter().all(|x| {
        let m = x.moved(v);
        b.iter().all(|y| overlap(&m, y, tol).is_none())
    });
    let mut best: Option<V3> = None;
    for d in dirs {
        // along d the pieces of a must pass every piece of b they overlap now; a piece met on the way adds its own span
        let mut dist = 0.0f64;
        for _ in 0..4 {
            let v = mul(d, dist + if dist > 0.0 { 0.5 } else { 0.0 });
            let mut need = 0.0f64;
            for x in a {
                let m = x.moved(v);
                for y in b {
                    if overlap(&m, y, tol).is_some() {
                        need = need.max(y.span(d).1 - m.span(d).0);
                    }
                }
            }
            if need <= 0.0 {
                break;
            }
            dist += need;
        }
        let v = mul(d, dist + 0.5);
        if dist > 0.0 && best.is_none_or(|b| len(v) < len(b)) && clear(v) {
            best = Some(v);
        }
    }
    Some(Contact { depth, exact, mv: best })
}

fn push_signed(list: &mut Vec<V3>, d: V3) {
    let Some(u) = unit(d) else { return };
    if !list.iter().any(|q| dot(*q, u) > 1.0 - 1e-6) {
        list.push(u);
    }
}

// ------------------------------------------------------------------------------------------ areas and paging

/// A box or a ball the command looks in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub lo: V3,
    pub hi: V3,
    pub ball: Option<(V3, f64)>,
}

impl Area {
    pub fn new(min: Option<V3>, max: Option<V3>, center: Option<V3>, radius: Option<f64>) -> Result<Option<Area>, String> {
        match (min, max, center, radius) {
            (Some(a), Some(b), None, None) => {
                let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
                let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
                Ok(Some(Area { lo, hi, ball: None }))
            }
            (None, None, Some(c), Some(r)) if r > 0.0 => Ok(Some(Area { lo: sub(c, [r; 3]), hi: add(c, [r; 3]), ball: Some((c, r)) })),
            (None, None, None, None) => Ok(None),
            _ => Err("give either min and max, or center and radius (radius > 0)".into()),
        }
    }

    /// Whether a box `lo`..`hi` reaches into the area.
    pub fn touches(&self, lo: V3, hi: V3) -> bool {
        if !boxes_touch((self.lo, self.hi), (lo, hi), 0.0) {
            return false;
        }
        match self.ball {
            None => true,
            Some((c, r)) => {
                let d: f64 = (0..3).map(|k| (c[k] - c[k].clamp(lo[k], hi[k])).powi(2)).sum();
                d <= r * r
            }
        }
    }

    pub fn holds(&self, p: V3) -> bool {
        self.touches(p, p)
    }

    fn json(&self) -> Value {
        match self.ball {
            Some((c, r)) => json!({"center": c, "radius": r, "min": self.lo, "max": self.hi}),
            None => json!({"min": self.lo, "max": self.hi}),
        }
    }
}

/// One page of `items`: from `offset`, at most `limit` of them and about `max_bytes` of JSON (always at least
/// one). Returns the page, the offset of the next page, and whether the byte budget cut it short.
pub fn page(items: Vec<Value>, offset: usize, limit: usize, max_bytes: usize) -> (Vec<Value>, Option<usize>, bool) {
    let total = items.len();
    let mut out = Vec::new();
    let mut bytes = 0usize;
    let mut cut = false;
    for v in items.into_iter().skip(offset).take(limit) {
        let n = serde_json::to_string(&v).map_or(0, |s| s.len()) + 1;
        if !out.is_empty() && bytes + n > max_bytes {
            cut = true;
            break;
        }
        bytes += n;
        out.push(v);
    }
    let next = offset + out.len();
    (out, (next < total).then_some(next), cut)
}

/// [`page`] over a list whose rows are made only when the page takes them.
pub fn page_lazy<T>(items: &[T], offset: usize, limit: usize, max_bytes: usize, make: impl Fn(&T) -> Value) -> (Vec<Value>, Option<usize>, bool) {
    let total = items.len();
    let mut out = Vec::new();
    let mut bytes = 0usize;
    let mut cut = false;
    for it in items.iter().skip(offset).take(limit) {
        let v = make(it);
        let n = serde_json::to_string(&v).map_or(0, |s| s.len()) + 1;
        if !out.is_empty() && bytes + n > max_bytes {
            cut = true;
            break;
        }
        bytes += n;
        out.push(v);
    }
    let next = offset + out.len();
    (out, (next < total).then_some(next), cut)
}

// ------------------------------------------------------------------------------------------ the scene as data

/// A brush as the commands see it.
struct Block {
    id: u64,
    lo: V3,
    hi: V3,
    disp: bool,
    /// Clips, nodraw hulls, skybox, triggers: no body in the way of a thing.
    tool: bool,
    water: bool,
    owner: Option<u64>,
}

fn blocks(world: &World) -> Vec<Block> {
    let Some(b) = world.get_resource::<Brushes>() else { return Vec::new() };
    let ed = world.resource::<Editor>();
    let mut out: Vec<Block> = b
        .info
        .iter()
        .map(|(id, i)| Block {
            id: *id,
            lo: i.geo.lo,
            hi: i.geo.hi,
            disp: i.geo.disp,
            tool: i.geo.tools || i.geo.trigger || i.geo.clip,
            water: i.geo.water,
            owner: ed.doc.solid_owner(*id).and_then(|o| o.entity()),
        })
        .collect();
    out.sort_by_key(|b| b.id);
    out
}

/// A point entity: its place, and its drawn box when it has one.
struct Thing {
    id: u64,
    lo: V3,
    hi: V3,
    model: Option<String>,
    corners: Option<(Vec<V3>, [V3; 3])>,
}

fn things(world: &World) -> Vec<Thing> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let mut out: Vec<Thing> = ed
        .doc
        .points()
        .filter(|(id, _)| !ents.backstage.contains(id))
        .map(|(id, e)| {
            let o = e.vec3("origin").map_or([0.0; 3], |v| [v[0] as f64, v[1] as f64, v[2] as f64]);
            match ents.pick.get(&id) {
                Some(p) => {
                    let m = p.world_from_local;
                    let (a, b) = (p.local_min, p.local_max);
                    let corners: Vec<V3> = (0..8)
                        .map(|i| src(m.transform_point3(Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }))))
                        .collect();
                    let axes = [src(m.transform_vector3(Vec3::X)), src(m.transform_vector3(Vec3::Y)), src(m.transform_vector3(Vec3::Z))];
                    let (lo, hi) = bounds_of(&corners);
                    Thing { id, lo, hi, model: p.model.clone(), corners: Some((corners, axes)) }
                }
                None => Thing { id, lo: o, hi: o, model: None, corners: None },
            }
        })
        .collect();
    out.sort_by_key(|t| t.id);
    out
}

pub(crate) fn is_light(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    c.starts_with("light") || c == "point_spotlight" || c == "env_sun" || c == "env_projectedtexture"
}

/// The direction an entity faces, from `angles` with a `pitch` key taking over the pitch (lights write it so).
fn facing(e: &crate::doc::Ent) -> V3 {
    let a = e.vec3("angles").unwrap_or([0.0; 3]);
    let pitch = e.get("pitch").and_then(|p| p.trim().parse::<f32>().ok()).unwrap_or(a[0]) as f64;
    let (p, y) = (pitch.to_radians(), (a[1] as f64).to_radians());
    r2v([p.cos() * y.cos(), p.cos() * y.sin(), -p.sin()])
}

fn light_json(id: u64, e: &crate::doc::Ent) -> Value {
    let nums = |k: &str| e.get(k).map(|v| v.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect::<Vec<_>>());
    let num = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f64>().ok());
    let class = e.class().to_ascii_lowercase();
    let light = nums("_light").unwrap_or_default();
    let mut v = json!({
        "id": id,
        "class": e.class(),
        "origin": e.vec3("origin"),
        "name": e.get("targetname"),
        "color": light.get(..3),
        "brightness": light.get(3),
    });
    if let Some(d) = num("distance").or_else(|| num("_distance")).filter(|d| *d > 0.0) {
        v["radius"] = json!(d);
    }
    if let Some(z) = num("_zero_percent_distance").filter(|d| *d > 0.0) {
        v["zero_percent_distance"] = json!(z);
    }
    if class == "light_spot" || class == "point_spotlight" || class == "light_dynamic" || class == "env_projectedtexture" {
        v["inner_cone"] = json!(num("_inner_cone"));
        v["cone"] = json!(num("_cone").or_else(|| num("spotlightwidth")));
        v["direction"] = json!(facing(e));
    }
    if class == "light_environment" || class == "env_sun" {
        // pointing from the ground towards the sun: pitch -90 is the sun straight overhead
        v["to_sun"] = json!(facing(e));
        v["ambient"] = json!(nums("_ambient"));
    }
    v
}

fn keys_json(kv: &[(String, String)]) -> Value {
    let m: serde_json::Map<String, Value> = kv.iter().filter(|(k, _)| k != "id").map(|(k, v)| (k.clone(), json!(v))).collect();
    Value::Object(m)
}

/// Sides of a brush text: index, side id, material, texture axes, and the face polygon when the side has one.
fn sides_json(text: &str, geometry: bool) -> (Vec<String>, Vec<Value>) {
    let kvs = crate::brushedit::side_kvs(text);
    let mut mats: Vec<String> = Vec::new();
    for kv in &kvs {
        if let Some(m) = kv.iter().find(|(k, _)| k == "material").map(|(_, v)| v.clone()) {
            if !mats.contains(&m) {
                mats.push(m);
            }
        }
    }
    if !geometry {
        return (mats, Vec::new());
    }
    let solid = crate::brushedit::parse(text);
    let faces = solid.as_ref().map(|s| crate::brush::solid_faces(s).0).unwrap_or_default();
    let corners = crate::reshape::corners(text);
    let get = |kv: &Vec<(String, String)>, k: &str| kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
    let axis = |s: Option<String>| {
        s.and_then(|s| crate::brush::parse_axis(&s)).map(|a| json!({"dir": r2v(a.dir), "shift": r2(a.shift), "scale": a.scale}))
    };
    let out = kvs
        .iter()
        .enumerate()
        .map(|(i, kv)| {
            let f = faces.iter().find(|f| f.side_index == i);
            let plane = f.map(|f| (f.normal, dot(f.normal, f.verts[0])));
            json!({
                "side": i,
                "side_id": get(kv, "id").and_then(|v| v.parse::<u64>().ok()),
                "material": get(kv, "material"),
                "normal": plane.map(|p| r2v(p.0)),
                "dist": plane.map(|p| r2(p.1)),
                "verts": f.map(|f| f.verts.iter().map(|v| r2v(*v)).collect::<Vec<_>>()),
                "corner_ids": f.map(|f| f.verts.iter().filter_map(|v| corners.iter().position(|c| len(sub(*c, *v)) < 0.05)).collect::<Vec<_>>()),
                "u": axis(get(kv, "uaxis")),
                "v": axis(get(kv, "vaxis")),
                "rotation": get(kv, "rotation").and_then(|r| r.trim().parse::<f64>().ok()),
                "lightmapscale": get(kv, "lightmapscale").and_then(|r| r.trim().parse::<f64>().ok()),
            })
        })
        .collect();
    (mats, out)
}

fn owner_json(world: &World, id: u64) -> Value {
    let ed = world.resource::<Editor>();
    let Some(o) = ed.doc.solid_owner(id) else { return Value::Null };
    match o {
        SolidOwner::World => json!({"class": "worldspawn"}),
        other => {
            let kv = ed.doc.owner_kv(other).unwrap_or_default();
            let get = |k: &str| kv.iter().rev().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone());
            json!({"id": other.entity(), "class": get("classname"), "name": get("targetname")})
        }
    }
}

fn group_of(world: &World, id: u64) -> Option<u32> {
    world.get_resource::<crate::tools::Groups>().and_then(|g| g.of.get(&id).copied())
}

fn block_json(world: &World, b: &Block, level: Level) -> Value {
    let ed = world.resource::<Editor>();
    let text = ed.doc.solid(b.id).unwrap_or("");
    let (mats, sides) = sides_json(text, level == Level::Geometry);
    let mut v = json!({
        "kind": if b.disp { "ground" } else { "block" },
        "id": b.id,
        "min": r2v(b.lo),
        "max": r2v(b.hi),
        "materials": mats,
        "entity": owner_json(world, b.id),
    });
    if b.tool {
        v["tool"] = json!(true);
    }
    if b.water {
        v["water"] = json!(true);
    }
    if let Some(g) = group_of(world, b.id) {
        v["group"] = json!(g);
    }
    if level == Level::Geometry {
        v["corners"] = json!(crate::reshape::corners(text).iter().map(|c| r2v(*c)).collect::<Vec<_>>());
        v["sides"] = json!(sides);
    }
    v
}

fn patch_json(p: &crate::terrain::Patch, level: Level, step: usize) -> Value {
    let (amin, amax) = p.alpha.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
    let mut v = json!({
        "kind": "ground_face",
        "id": [p.solid, p.side],
        "brush": p.solid,
        "side": p.side,
        "power": p.power,
        "verts_per_row": p.n,
        "material": p.material,
        "min": r2v(p.lo),
        "max": r2v(p.hi),
        "alpha_range": [r2(amin), r2(amax)],
        "paint_on_block": p.sheet,
    });
    if level == Level::Geometry {
        let n = p.n;
        let step = step.clamp(1, n - 1);
        let idx: Vec<usize> = (0..n).step_by(step).chain(((n - 1) % step != 0).then_some(n - 1)).collect();
        let rows = |f: &dyn Fn(usize) -> f64| idx.iter().map(|r| idx.iter().map(|c| (f(r * n + c) * 10.0).round() / 10.0).collect::<Vec<_>>()).collect::<Vec<_>>();
        v["grid"] = json!({
            "step": step,
            "rows_cols": idx,
            // row r runs from the start corner along the side's fourth edge, column c along its first edge
            "corners": [r2v(p.flat[0]), r2v(p.flat[n - 1]), r2v(p.flat[n * n - 1]), r2v(p.flat[(n - 1) * n])],
            "x": rows(&|k| p.pos[k][0]),
            "y": rows(&|k| p.pos[k][1]),
            "z": rows(&|k| p.pos[k][2]),
            "alpha": rows(&|k| p.alpha[k]),
        });
        v["normal"] = json!(r2v(p.normal));
    }
    v
}

fn thing_json(world: &World, t: &Thing, level: Level, shapes: &HashMap<String, Option<std::sync::Arc<crate::phy::Shape>>>) -> Value {
    let ed = world.resource::<Editor>();
    let Some(e) = ed.doc.get(t.id) else { return Value::Null };
    let mut v = crate::actions::ent_json(t.id, e, world);
    v["kind"] = json!(if is_light(e.class()) { "light" } else { "thing" });
    v["name"] = json!(e.get("targetname"));
    if t.corners.is_some() {
        v["min"] = json!(r2v(t.lo));
        v["max"] = json!(r2v(t.hi));
    }
    let conn = crate::outputs::rows(&e.conn());
    if !conn.is_empty() {
        v["outputs"] = json!(conn.iter().map(crate::outputs::row_json).collect::<Vec<_>>());
    }
    if level == Level::Geometry {
        v["keys"] = keys_json(&e.kv);
        if let Some((c, axes)) = &t.corners {
            v["oriented_box"] = json!({"corners": c.iter().map(|p| r2v(*p)).collect::<Vec<_>>(), "axes": axes.iter().map(|a| r2v(unit(*a).unwrap_or(*a))).collect::<Vec<_>>()});
        }
        if let Some(m) = &t.model {
            v["collision"] = match shapes.get(m).cloned().flatten() {
                Some(s) => {
                    let hulls: Vec<Value> = thing_hulls(e, &s)
                        .iter()
                        .map(|h| {
                            let (lo, hi) = bounds_of(h);
                            json!({"min": r2v(lo), "max": r2v(hi), "points": h.len()})
                        })
                        .collect();
                    json!({"source": "phy", "pieces": hulls, "mass_kg": s.mass})
                }
                None => json!({"source": "drawn_box"}),
            };
        }
    } else {
        let keys: Vec<(String, String)> = e.kv.iter().filter(|(k, _)| !matches!(k.to_ascii_lowercase().as_str(), "id" | "classname" | "origin" | "angles" | "model" | "skin" | "targetname" | "modelscale" | "uniformscale")).cloned().collect();
        if !keys.is_empty() && keys.len() <= 24 {
            v["keys"] = keys_json(&keys);
        }
    }
    v
}

/// The collision pieces of a placed model, in map space.
pub(crate) fn thing_hulls(e: &crate::doc::Ent, s: &crate::phy::Shape) -> Vec<Vec<V3>> {
    const INCH: f32 = 39.370_08;
    let tf = editor::ent_transform(e);
    s.hulls.iter().map(|h| h.iter().map(|p| src(tf.transform_point(Vec3::from_array(*p) * INCH))).collect()).collect()
}

fn shapes_for(world: &mut World, models: impl Iterator<Item = String>) -> HashMap<String, Option<std::sync::Arc<crate::phy::Shape>>> {
    let mut out = HashMap::new();
    if !world.contains_resource::<crate::drop::Dropping>() || !world.contains_resource::<crate::assets::Lib>() {
        return out;
    }
    for m in models {
        if !out.contains_key(&m) {
            let s = crate::drop::shape_of(world, &m);
            out.insert(m, s);
        }
    }
    out
}

/// The bodies a thing is made of: its collision pieces when the model has them, else its drawn box.
fn thing_bodies(world: &World, t: &Thing, shapes: &HashMap<String, Option<std::sync::Arc<crate::phy::Shape>>>, tris: &mut HashMap<String, Vec<Option<Vec<[usize; 3]>>>>) -> Vec<Body> {
    let Some((corners, axes)) = &t.corners else { return Vec::new() };
    if let (Some(m), Some(e)) = (&t.model, world.resource::<Editor>().doc.get(t.id)) {
        if let Some(Some(s)) = shapes.get(m) {
            // the hull's faces are found once per model, in its own space
            let tl = tris.entry(m.clone()).or_insert_with(|| s.hulls.iter().map(|h| hull_tris(&h.iter().map(|p| p.map(|x| x as f64)).collect::<Vec<V3>>())).collect());
            let hs: Vec<Body> = thing_hulls(e, s).into_iter().enumerate().filter(|(_, h)| h.len() >= 4).map(|(i, h)| Body::from_tris(h, tl.get(i).and_then(|x| x.as_deref()), axes)).collect();
            if !hs.is_empty() {
                return hs;
            }
        }
    }
    vec![Body::from_obb(corners.clone(), *axes)]
}

fn block_body(world: &World, id: u64) -> Option<Body> {
    let text = world.resource::<Editor>().doc.solid(id)?;
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    Body::from_faces(&faces.into_iter().map(|f| (f.verts, f.normal)).collect::<Vec<_>>())
}

// ------------------------------------------------------------------------------------------ materials and links

fn material_json(world: &World, name: &str, uses: usize) -> Value {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return json!({"name": name, "uses": uses}) };
    let vfs = &lib.vfs;
    let d = crate::material::resolve(vfs, name);
    let (w, h) = crate::brushes::tex_size(world, name);
    let mut v = json!({
        "name": name,
        "uses": uses,
        "found": d.found,
        "shader": d.shader,
        "base_texture": d.base,
        "bump": d.bump,
        "texture_size": [w, h],
        "translucent": d.translucent,
        "alphatest": d.alphatest,
        "self_illum": d.selfillum,
    });
    if let Some((_, params)) = crate::material::shader_params(vfs, name) {
        let get = |k: &str| params.iter().rev().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        v["surface"] = json!(get("$surfaceprop"));
        if let Some(s) = get("$surfaceprop2") {
            v["surface2"] = json!(s);
        }
        if let Some(b) = get("$basetexture2") {
            v["base_texture2"] = json!(b);
        }
    }
    if let Some(p) = crate::material::resolve_dx12(vfs, name) {
        v["pbr"] = json!({"companion": p.companion, "shader": p.shader, "base": p.base, "normal": p.bump, "mrao": p.mrao, "base2": p.base2, "mrao2": p.mrao2, "parallax_depth": p.parallax.map(|x| x.depth)});
    }
    v
}

/// Every name an entity carries, lower case, to the ids that carry it.
fn name_index(world: &World) -> HashMap<String, Vec<u64>> {
    let ed = world.resource::<Editor>();
    let mut out: HashMap<String, Vec<u64>> = HashMap::new();
    for (id, e) in ed.doc.points() {
        if let Some(n) = e.get("targetname").filter(|n| !n.is_empty()) {
            out.entry(n.to_ascii_lowercase()).or_default().push(id);
        }
    }
    // heads() lists point entities too
    for (id, h) in ed.doc.heads().into_iter().filter(|(id, _)| !ed.doc.is_point(*id)) {
        if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
            out.entry(n.to_ascii_lowercase()).or_default().push(id);
        }
    }
    out
}

/// Targets the engine finds without a name.
fn special_target(t: &str) -> bool {
    t.starts_with('!') || t.is_empty()
}

fn resolve_target(names: &HashMap<String, Vec<u64>>, classes: &HashMap<String, Vec<u64>>, target: &str) -> Vec<u64> {
    let mut out: Vec<u64> = match target.strip_suffix('*') {
        Some(p) => {
            let p = p.to_ascii_lowercase();
            names.iter().filter(|(n, _)| n.starts_with(&p)).flat_map(|(_, v)| v.clone()).collect()
        }
        None => names.get(&target.to_ascii_lowercase()).cloned().unwrap_or_default(),
    };
    if out.is_empty() {
        // a target may also name a class
        out = classes.get(&target.to_ascii_lowercase()).cloned().unwrap_or_default();
    }
    out.sort_unstable();
    out.dedup();
    out
}

fn class_index(world: &World) -> HashMap<String, Vec<u64>> {
    let ed = world.resource::<Editor>();
    let mut out: HashMap<String, Vec<u64>> = HashMap::new();
    for (id, e) in ed.doc.points() {
        out.entry(e.class().to_ascii_lowercase()).or_default().push(id);
    }
    // heads() lists point entities too
    for (id, h) in ed.doc.heads().into_iter().filter(|(id, _)| !ed.doc.is_point(*id)) {
        out.entry(h.class().to_ascii_lowercase()).or_default().push(id);
    }
    out
}

/// Outputs of every entity: (from id, output).
fn all_outputs(world: &World) -> Vec<(u64, crate::outputs::Output)> {
    let ed = world.resource::<Editor>();
    let mut out = Vec::new();
    for (id, e) in ed.doc.points() {
        out.extend(crate::outputs::rows(&e.conn()).into_iter().map(|o| (id, o)));
    }
    // heads() lists point entities too
    for (id, h) in ed.doc.heads().into_iter().filter(|(id, _)| !ed.doc.is_point(*id)) {
        out.extend(crate::outputs::rows(&h.conn).into_iter().map(|o| (id, o)));
    }
    out
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Summary,
    #[default]
    Objects,
    Geometry,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct SelReq {
    /// The selection's objects in full geometry, as get_region's geometry level.
    #[serde(default)]
    pub geometry: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct RegionReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub level: Level,
    /// Which kinds: block, ground, thing, light (default all).
    #[serde(default)]
    pub kinds: Option<Vec<String>>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
    /// Ground grids at the geometry level: every n-th vertex.
    #[serde(default)]
    pub grid_step: Option<usize>,
    /// Leave out tool brushes (clips, triggers, nodraw hulls).
    #[serde(default)]
    pub no_tools: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct SpaceReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    pub size: V3,
    #[serde(default)]
    pub max_slope: Option<f64>,
    #[serde(default)]
    pub step: Option<f64>,
    #[serde(default)]
    pub count: Option<usize>,
    #[serde(default)]
    pub clearance: Option<f64>,
    #[serde(default)]
    pub ignore: Option<Vec<u64>>,
    #[serde(default)]
    pub grid: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct CollideReq {
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub tolerance: Option<f64>,
    /// Which pairs: thing_thing, thing_block, block_block; and support (floating, sunk), outside. Default all.
    #[serde(default)]
    pub checks: Option<Vec<String>>,
    #[serde(default)]
    pub limit: Option<usize>,
    /// Count tool brushes (clips, triggers) as solid.
    #[serde(default)]
    pub tools: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ValidateReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub limit: Option<usize>,
    /// Severities to keep: error, warning, info (default all).
    #[serde(default)]
    pub severity: Option<Vec<String>>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct BlockReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    /// Corners of a convex solid instead of a box.
    #[serde(default)]
    pub points: Option<Vec<V3>>,
    /// block (default), wedge, gable, cylinder, spike: filling min..max.
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub sides: Option<u32>,
    #[serde(default)]
    pub material: Option<String>,
    /// Per side by direction: top, bottom, north (+y), south (-y), east (+x), west (-x).
    #[serde(default)]
    pub materials: Option<BTreeMap<String, String>>,
    /// Brush entity class (func_detail by default; "world" for a world brush that seals the map).
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub keys: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub select: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct VertMove {
    pub index: usize,
    #[serde(default)]
    pub delta: Option<V3>,
    #[serde(default)]
    pub to: Option<V3>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct FaceMove {
    pub side: usize,
    #[serde(default)]
    pub delta: Option<V3>,
    /// Along the side's outward normal.
    #[serde(default)]
    pub dist: Option<f64>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct MeshReq {
    pub brush: u64,
    #[serde(default)]
    pub verts: Vec<VertMove>,
    #[serde(default)]
    pub faces: Vec<FaceMove>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct PaintReq {
    /// [brush, side] pairs.
    #[serde(default)]
    pub faces: Option<Vec<[u64; 2]>>,
    /// Every side of these brushes.
    #[serde(default)]
    pub brushes: Option<Vec<u64>>,
    #[serde(default)]
    pub material: Option<String>,
    /// "world" or "face".
    #[serde(default)]
    pub align: Option<String>,
    #[serde(default)]
    pub scale: Option<[f64; 2]>,
    #[serde(default)]
    pub shift: Option<[f64; 2]>,
    #[serde(default)]
    pub rotation: Option<f64>,
    #[serde(default)]
    pub fit: bool,
    /// [h, v]: h left|center|right, v top|center|bottom.
    #[serde(default)]
    pub justify: Option<[String; 2]>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct GroundReq {
    /// create, heights, brush.
    pub op: String,
    /// create: [brush, side] faces to turn into ground.
    #[serde(default)]
    pub faces: Option<Vec<[u64; 2]>>,
    #[serde(default)]
    pub power: Option<u32>,
    /// heights: one ground face.
    #[serde(default)]
    pub brush: Option<u64>,
    #[serde(default)]
    pub side: Option<usize>,
    /// heights: n×n numbers, row by row as get_region gives them (`z` absolute, or offsets with mode add).
    #[serde(default)]
    pub heights: Option<Vec<f64>>,
    #[serde(default)]
    pub alphas: Option<Vec<f64>>,
    /// heights: set (default) or add. brush: raise, lower, smooth, flatten, paint.
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    #[serde(default)]
    pub radius: Option<f64>,
    /// raise/lower: units at the centre; smooth/flatten/paint: 0..1 of the way.
    #[serde(default)]
    pub strength: Option<f64>,
    /// flatten: the height to level to (default: the ground at the centre); paint: the alpha 0..255.
    #[serde(default)]
    pub level: Option<f64>,
}

// ------------------------------------------------------------------------------------------ get_selection

pub fn get_selection(world: &mut World, r: SelReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("no map is open".into());
    }
    let level = if r.geometry { Level::Geometry } else { Level::Objects };
    let ents: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    let bsel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    let fsel: Vec<(u64, usize)> = world.get_resource::<crate::faces::FaceSel>().map(|f| f.faces.iter().copied().collect()).unwrap_or_default();
    let gsel: Vec<u64> = world.get_resource::<crate::groundsel::GroundSel>().map(|g| g.ids.iter().copied().collect()).unwrap_or_default();
    let all_things = things(world);
    let models = all_things.iter().filter(|t| ents.contains(&t.id)).filter_map(|t| t.model.clone()).collect::<Vec<_>>();
    let shapes = if level == Level::Geometry { shapes_for(world, models.into_iter()) } else { HashMap::new() };
    let world = &*world;
    let mut boxes: Vec<(V3, V3)> = Vec::new();
    let things_out: Vec<Value> = all_things
        .iter()
        .filter(|t| ents.contains(&t.id))
        .map(|t| {
            boxes.push((t.lo, t.hi));
            thing_json(world, t, level, &shapes)
        })
        .collect();
    let all_blocks = blocks(world);
    let blocks_out: Vec<Value> = all_blocks
        .iter()
        .filter(|b| bsel.contains(&b.id) || gsel.contains(&b.id))
        .map(|b| {
            boxes.push((b.lo, b.hi));
            block_json(world, b, level)
        })
        .collect();
    let faces_out: Vec<Value> = {
        let ed = world.resource::<Editor>();
        fsel.iter()
            .filter_map(|(id, side)| {
                let text = ed.doc.solid(*id)?;
                let (_, sides) = sides_json(text, true);
                let mut s = sides.get(*side)?.clone();
                s["brush"] = json!(id);
                if let Some(v) = s.get("verts").and_then(|v| v.as_array()) {
                    let pts: Vec<V3> = v.iter().filter_map(|p| serde_json::from_value(p.clone()).ok()).collect();
                    if !pts.is_empty() {
                        boxes.push(bounds_of(&pts));
                    }
                }
                Some(s)
            })
            .collect()
    };
    let total = (!boxes.is_empty()).then(|| boxes.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), (a, b)| ([0, 1, 2].map(|k| lo[k].min(a[k])), [0, 1, 2].map(|k| hi[k].max(b[k])))));
    let areas: Vec<Value> = world
        .get_resource::<crate::cordon::CordonUi>()
        .map(|c| c.c.list.iter().map(|a| json!({"name": a.name, "active": a.active && c.c.active, "boxes": a.boxes.iter().map(|b| json!({"min": b.lo, "max": b.hi})).collect::<Vec<_>>()})).collect())
        .unwrap_or_default();
    let region = match total {
        Some((lo, hi)) => json!({"source": "selection_box", "min": r2v(lo), "max": r2v(hi)}),
        None => Value::Null,
    };
    Ok(json!({
        "things": things_out,
        "blocks": blocks_out,
        "faces": faces_out,
        "ground_selected": gsel,
        "count": ents.len() + bsel.len() + fsel.len() + gsel.len(),
        "box": total.map(|(lo, hi)| json!({"min": r2v(lo), "max": r2v(hi)})),
        "region": region,
        "areas": areas,
        "note": "The editor has no drawn selection region; `region` is the box around the selection, `areas` are the build areas (cordons).",
    }))
}

// ------------------------------------------------------------------------------------------ get_region

fn kinds_of(k: &Option<Vec<String>>) -> Result<HashSet<String>, String> {
    let all = ["block", "ground", "thing", "light"];
    match k {
        None => Ok(all.iter().map(|s| s.to_string()).collect()),
        Some(list) => list
            .iter()
            .map(|s| {
                let s = s.to_ascii_lowercase();
                if all.contains(&s.as_str()) { Ok(s) } else { Err(format!("kind {s}: one of {}", all.join(", "))) }
            })
            .collect(),
    }
}

pub fn get_region(world: &mut World, r: RegionReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("no map is open".into());
    }
    let area = Area::new(r.min, r.max, r.center, r.radius)?;
    if area.is_none() && r.ids.is_none() {
        return Err("give min and max, center and radius, or ids".into());
    }
    ids_fit(r.ids.as_ref())?;
    let kinds = kinds_of(&r.kinds)?;
    let ids: Option<HashSet<u64>> = r.ids.as_ref().map(|v| {
        let ed = world.resource::<Editor>();
        let mut set: HashSet<u64> = v.iter().copied().collect();
        // a brush entity stands for its brushes
        for (sid, o) in ed.doc.solids() {
            if o.entity().is_some_and(|e| set.contains(&e)) {
                set.insert(sid);
            }
        }
        set
    });
    let wanted = |id: u64, lo: V3, hi: V3| ids.as_ref().map_or(true, |s| s.contains(&id)) && area.as_ref().map_or(true, |a| a.touches(lo, hi));
    let all_blocks: Vec<Block> = blocks(world).into_iter().filter(|b| wanted(b.id, b.lo, b.hi) && !(r.no_tools && b.tool)).collect();
    let all_things: Vec<Thing> = things(world).into_iter().filter(|t| wanted(t.id, t.lo, t.hi)).collect();
    let patches: Vec<usize> = world
        .get_resource::<crate::terrain::Terrain>()
        .map(|t| t.patches.iter().enumerate().filter(|(_, p)| wanted(p.solid, p.lo, p.hi)).map(|(i, _)| i).collect())
        .unwrap_or_default();
    let light_ids: HashSet<u64> = {
        let ed = world.resource::<Editor>();
        all_things.iter().filter(|t| ed.doc.get(t.id).is_some_and(|e| is_light(e.class()))).map(|t| t.id).collect()
    };
    let level = r.level;
    // what the list holds, in order; only the asked page is turned into JSON
    enum Item {
        Block(usize),
        Ground(usize),
        Thing(usize),
    }
    let mut order: Vec<Item> = Vec::new();
    if kinds.contains("block") {
        order.extend(all_blocks.iter().enumerate().filter(|(_, b)| !b.disp).map(|(i, _)| Item::Block(i)));
    }
    if kinds.contains("ground") {
        order.extend(patches.iter().map(|&i| Item::Ground(i)));
    }
    for (i, t) in all_things.iter().enumerate() {
        let light = light_ids.contains(&t.id);
        if (light && kinds.contains("light")) || (!light && kinds.contains("thing")) {
            order.push(Item::Thing(i));
        }
    }
    let offset = r.offset.unwrap_or(0);
    let limit = r.limit.unwrap_or(if level == Level::Geometry { 40 } else { 300 }).clamp(1, if level == Level::Geometry { 400 } else { 3000 });
    let shapes = if level == Level::Geometry {
        let window = order.iter().skip(offset).take(limit);
        shapes_for(world, window.filter_map(|it| if let Item::Thing(i) = it { all_things[*i].model.clone() } else { None }))
    } else {
        HashMap::new()
    };
    let world = &*world;
    let ed = world.resource::<Editor>();

    // materials of the region and how often each is used
    let mut mat_uses: BTreeMap<String, usize> = BTreeMap::new();
    for b in &all_blocks {
        if let Some(t) = ed.doc.solid(b.id) {
            for kv in crate::brushedit::side_kvs(t) {
                if let Some((_, m)) = kv.iter().find(|(k, _)| k == "material") {
                    *mat_uses.entry(m.to_ascii_uppercase()).or_default() += 1;
                }
            }
        }
    }
    let mut classes: BTreeMap<String, usize> = BTreeMap::new();
    for t in &all_things {
        if let Some(e) = ed.doc.get(t.id) {
            *classes.entry(e.class().to_ascii_lowercase()).or_default() += 1;
        }
    }
    let terrain = world.get_resource::<crate::terrain::Terrain>();
    let (mut zlo, mut zhi) = (f64::MAX, f64::MIN);
    if let Some(t) = terrain {
        for &i in &patches {
            zlo = zlo.min(t.patches[i].lo[2]);
            zhi = zhi.max(t.patches[i].hi[2]);
        }
    }
    let brush_ents: BTreeSet<u64> = all_blocks.iter().filter_map(|b| b.owner).collect();
    let region_ents: HashSet<u64> = all_things.iter().map(|t| t.id).chain(brush_ents.iter().copied()).collect();

    // links that start or end in the region
    let names = name_index(world);
    let classes_ix = class_index(world);
    let mut region_names: HashSet<String> = HashSet::new();
    for id in &region_ents {
        let n = ed.doc.get(*id).and_then(|e| e.get("targetname").map(str::to_string)).or_else(|| ed.doc.head(*id).and_then(|h| h.get("targetname").map(str::to_string)));
        if let Some(n) = n.filter(|n| !n.is_empty()) {
            region_names.insert(n.to_ascii_lowercase());
        }
    }
    let links: Vec<Value> = all_outputs(world)
        .into_iter()
        .filter_map(|(from, o)| {
            let to = resolve_target(&names, &classes_ix, &o.target);
            let inside = region_ents.contains(&from) || to.iter().any(|t| region_ents.contains(t)) || region_names.contains(&o.target.to_ascii_lowercase());
            inside.then(|| {
                let mut v = crate::outputs::row_json(&o);
                v["from"] = json!(from);
                v["to"] = json!(to);
                v["resolved"] = json!(!to.is_empty() || special_target(&o.target));
                v
            })
        })
        .collect();

    let counts = json!({
        "blocks": all_blocks.iter().filter(|b| !b.disp).count(),
        "ground_brushes": all_blocks.iter().filter(|b| b.disp).count(),
        "ground_faces": patches.len(),
        "things": all_things.len() - light_ids.len(),
        "lights": light_ids.len(),
        "brush_entities": brush_ents.len(),
        "links": links.len(),
        "materials": mat_uses.len(),
    });
    let mut out = json!({
        "area": area.map(|a| a.json()),
        "level": r.level,
        "counts": counts,
    });
    if zlo <= zhi {
        out["ground_z"] = json!([r2(zlo), r2(zhi)]);
    }
    if r.level == Level::Summary {
        let mut top: Vec<(&String, &usize)> = mat_uses.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1));
        out["materials"] = json!(top.iter().take(60).map(|(m, n)| json!([m, n])).collect::<Vec<_>>());
        out["classes"] = json!(classes);
        let all: Vec<(V3, V3)> = all_blocks.iter().map(|b| (b.lo, b.hi)).chain(all_things.iter().map(|t| (t.lo, t.hi))).collect();
        if !all.is_empty() {
            let lo = [0, 1, 2].map(|k| all.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min));
            let hi = [0, 1, 2].map(|k| all.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max));
            out["contents_box"] = json!({"min": r2v(lo), "max": r2v(hi)});
        }
        out["lights"] = json!(all_things.iter().filter(|t| light_ids.contains(&t.id)).filter_map(|t| ed.doc.get(t.id).map(|e| light_json(t.id, e))).take(50).collect::<Vec<_>>());
        return Ok(out);
    }

    let step = r.grid_step.unwrap_or(1);
    let total = order.len();
    let max_bytes = r.max_bytes.unwrap_or(400_000).max(4_000);
    let mut budget = max_bytes;
    if offset == 0 {
        let mats: Vec<Value> = mat_uses.iter().map(|(m, n)| material_json(world, m, *n)).collect();
        let lights: Vec<Value> = all_things.iter().filter(|t| light_ids.contains(&t.id)).filter_map(|t| ed.doc.get(t.id).map(|e| light_json(t.id, e))).collect();
        let bents: Vec<Value> = brush_ents
            .iter()
            .filter_map(|e| {
                let h = ed.doc.head(*e)?;
                let solids: Vec<u64> = all_blocks.iter().filter(|b| b.owner == Some(*e)).map(|b| b.id).collect();
                Some(json!({"id": e, "class": h.class(), "name": h.get("targetname"), "keys": keys_json(&h.kv), "brushes": solids, "outputs": crate::outputs::rows(&h.conn).iter().map(crate::outputs::row_json).collect::<Vec<_>>()}))
            })
            .collect();
        let extra = json!({"materials": mats, "lights": lights, "brush_entities": bents, "links": links});
        budget = budget.saturating_sub(serde_json::to_string(&extra).map_or(0, |s| s.len())).max(2_000);
        for k in ["materials", "lights", "brush_entities", "links"] {
            out[k] = extra[k].clone();
        }
    }
    let json_of = |it: &Item| match it {
        Item::Block(i) => block_json(world, &all_blocks[*i], level),
        Item::Ground(i) => terrain.map_or(Value::Null, |t| patch_json(&t.patches[*i], level, step)),
        Item::Thing(i) => thing_json(world, &all_things[*i], level, &shapes),
    };
    let (page_items, next, cut) = page_lazy(&order, offset, limit, budget, json_of);
    out["total"] = json!(total);
    out["offset"] = json!(offset);
    out["returned"] = json!(page_items.len());
    out["next_offset"] = json!(next);
    out["cut_by_size"] = json!(cut);
    out["items"] = json!(page_items);
    Ok(out)
}

// ------------------------------------------------------------------------------------------ find_space

/// One place a box of the asked size fits.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub center: [f64; 2],
    pub base: f64,
    pub slope: f64,
    pub range: f64,
}

/// Ground heights on a grid: `h[j * nx + i]` at (x0 + i·step, y0 + j·step), None where nothing is under it.
pub struct Ground {
    pub x0: f64,
    pub y0: f64,
    pub step: f64,
    pub nx: usize,
    pub ny: usize,
    pub h: Vec<Option<f64>>,
}

impl Ground {
    /// The heights under a footprint centred at grid node (i, j), `rx`×`ry` nodes either side.
    fn under(&self, i: usize, j: usize, rx: usize, ry: usize) -> Option<(f64, f64)> {
        if i < rx || j < ry || i + rx >= self.nx || j + ry >= self.ny {
            return None;
        }
        let mut lo = f64::MAX;
        let mut hi = f64::MIN;
        for jj in j - ry..=j + ry {
            for ii in i - rx..=i + rx {
                let z = self.h[jj * self.nx + ii]?;
                lo = lo.min(z);
                hi = hi.max(z);
            }
        }
        Some((lo, hi))
    }

    /// Steepest step between neighbouring nodes under the footprint, degrees.
    fn steepest(&self, i: usize, j: usize, rx: usize, ry: usize) -> f64 {
        let mut m: f64 = 0.0;
        for jj in j - ry..=j + ry {
            for ii in i - rx..=i + rx {
                let z = self.h[jj * self.nx + ii].unwrap_or(0.0);
                if ii < i + rx {
                    m = m.max((self.h[jj * self.nx + ii + 1].unwrap_or(z) - z).abs());
                }
                if jj < j + ry {
                    m = m.max((self.h[(jj + 1) * self.nx + ii].unwrap_or(z) - z).abs());
                }
            }
        }
        (m / self.step).atan().to_degrees()
    }
}

/// Free places for a box `size` on `ground`: footprints whose ground is no steeper than `max_slope` and where
/// `blocked(lo, hi)` says nothing is in the way. The flattest come first, then the nearest to `prefer`;
/// the places returned do not overlap each other. Also returns a map of every node: '.' free, '#' something in
/// the way, '/' too steep, ' ' no ground or too near the edge.
pub fn free_spots(ground: &Ground, size: V3, max_slope: f64, prefer: [f64; 2], count: usize, blocked: &dyn Fn(V3, V3) -> bool) -> (Vec<Spot>, Vec<String>) {
    let rx = ((size[0] / 2.0) / ground.step).ceil() as usize;
    let ry = ((size[1] / 2.0) / ground.step).ceil() as usize;
    let mut map = vec![vec![b' '; ground.nx]; ground.ny];
    let mut cands: Vec<Spot> = Vec::new();
    for j in 0..ground.ny {
        for i in 0..ground.nx {
            let Some((lo, hi)) = ground.under(i, j, rx, ry) else { continue };
            let cx = ground.x0 + i as f64 * ground.step;
            let cy = ground.y0 + j as f64 * ground.step;
            let slope = ((hi - lo) / size[0].min(size[1]).max(1.0)).atan().to_degrees().max(ground.steepest(i, j, rx, ry));
            if slope > max_slope {
                map[j][i] = b'/';
                continue;
            }
            // a hair above the highest ground point, so standing on the ground is not an overlap
            let blo = [cx - size[0] / 2.0, cy - size[1] / 2.0, hi + 0.5];
            let bhi = [cx + size[0] / 2.0, cy + size[1] / 2.0, hi + size[2]];
            if blocked(blo, bhi) {
                map[j][i] = b'#';
                continue;
            }
            map[j][i] = b'.';
            cands.push(Spot { center: [cx, cy], base: hi, slope, range: hi - lo });
        }
    }
    let dist = |s: &Spot| ((s.center[0] - prefer[0]).powi(2) + (s.center[1] - prefer[1]).powi(2)).sqrt();
    cands.sort_by(|a, b| {
        let ka = (a.slope / 2.0).floor();
        let kb = (b.slope / 2.0).floor();
        ka.total_cmp(&kb).then(dist(a).total_cmp(&dist(b)))
    });
    let mut out: Vec<Spot> = Vec::new();
    for c in cands {
        if out.len() >= count {
            break;
        }
        let apart = out.iter().all(|o| (o.center[0] - c.center[0]).abs() >= size[0] || (o.center[1] - c.center[1]).abs() >= size[1]);
        if apart {
            out.push(c);
        }
    }
    (out, map.into_iter().map(|r| String::from_utf8(r).unwrap_or_default()).collect())
}

pub fn find_space(world: &mut World, r: SpaceReq) -> ActionResult {
    if !world.contains_resource::<Editor>() || !world.contains_resource::<Brushes>() {
        return Err("no map is open".into());
    }
    let area = Area::new(r.min, r.max, r.center, r.radius)?.ok_or("give min and max, or center and radius")?;
    if r.size.iter().any(|s| *s <= 0.0) {
        return Err("size: three positive numbers (x, y, z units)".into());
    }
    let clear = r.clearance.unwrap_or(0.0).max(0.0);
    let size = [r.size[0] + 2.0 * clear, r.size[1] + 2.0 * clear, r.size[2]];
    let span = [area.hi[0] - area.lo[0], area.hi[1] - area.lo[1]];
    let mut step = r.step.unwrap_or_else(|| (size[0].min(size[1]) / 2.0).clamp(8.0, 128.0)).max(4.0);
    // at most about 160×160 ground probes
    while span[0] / step > 160.0 || span[1] / step > 160.0 {
        step *= 1.5;
    }
    let nx = (span[0] / step).floor() as usize + 1;
    let ny = (span[1] / step).floor() as usize + 1;
    let ignore: HashSet<u64> = r.ignore.clone().unwrap_or_default().into_iter().collect();
    let shapes = {
        let ts = things(world);
        shapes_for(world, ts.into_iter().filter(|t| area.touches(t.lo, t.hi) && !ignore.contains(&t.id)).filter_map(|t| t.model))
    };
    let world = &*world;
    let t0 = std::time::Instant::now();
    let b = world.resource::<Brushes>();
    let top = area.hi[2];
    let skip: HashSet<u64> = ignore.clone();
    let mut h = Vec::with_capacity(nx * ny);
    for j in 0..ny {
        for i in 0..nx {
            let x = area.lo[0] + i as f64 * step;
            let y = area.lo[1] + j as f64 * step;
            let z = b.ground_z(x, y, top, 0.0, &skip).filter(|z| *z >= area.lo[2] - size[2]);
            h.push(z.filter(|_| area.ball.is_none() || area.holds([x, y, (area.lo[2] + area.hi[2]) / 2.0])));
        }
    }
    let ground = Ground { x0: area.lo[0], y0: area.lo[1], step, nx, ny, h };
    // what may be in the way: blocks other than ground and tools, and the bodies of things
    let mut obstacles: Vec<Body> = Vec::new();
    for bl in blocks(world) {
        if bl.disp || bl.tool || bl.water || ignore.contains(&bl.id) || bl.owner.is_some_and(|o| ignore.contains(&o)) || !area.touches(sub(bl.lo, [size[0]; 3]), add(bl.hi, [size[0]; 3])) {
            continue;
        }
        if let Some(body) = block_body(world, bl.id) {
            obstacles.push(body);
        }
    }
    let mut tris = HashMap::new();
    for t in things(world) {
        if ignore.contains(&t.id) || t.model.is_none() || !area.touches(sub(t.lo, [size[0]; 3]), add(t.hi, [size[0]; 3])) {
            continue;
        }
        obstacles.extend(thing_bodies(world, &t, &shapes, &mut tris));
    }
    let grid = Grid2::new(128.0, obstacles.iter().enumerate().map(|(i, o)| (i, o.lo, o.hi)));
    let blocked = |lo: V3, hi: V3| {
        let me = Body::from_box(lo, hi);
        grid.near(lo, hi).into_iter().any(|i| overlap(&me, &obstacles[i], 0.25).is_some())
    };
    let prefer = r.center.map_or([(area.lo[0] + area.hi[0]) / 2.0, (area.lo[1] + area.hi[1]) / 2.0], |c| [c[0], c[1]]);
    let (spots, map) = free_spots(&ground, size, r.max_slope.unwrap_or(30.0), prefer, r.count.unwrap_or(5).clamp(1, 100), &blocked);
    let spots_json: Vec<Value> = spots
        .iter()
        .map(|s| {
            let lo = [s.center[0] - r.size[0] / 2.0, s.center[1] - r.size[1] / 2.0, s.base];
            let hi = [s.center[0] + r.size[0] / 2.0, s.center[1] + r.size[1] / 2.0, s.base + r.size[2]];
            json!({"origin": r2v([s.center[0], s.center[1], s.base]), "min": r2v(lo), "max": r2v(hi), "slope_deg": r2(s.slope), "ground_range": r2(s.range)})
        })
        .collect();
    let free = map.iter().map(|row| row.bytes().filter(|c| *c == b'.').count()).sum::<usize>();
    let mut out = json!({
        "spots": spots_json,
        "found": spots.len(),
        "free_nodes": free,
        "grid": {"origin": [area.lo[0], area.lo[1]], "step": step, "nx": nx, "ny": ny},
        "ms": t0.elapsed().as_millis() as u64,
    });
    if r.grid {
        out["grid"]["map_rows_south_to_north"] = json!(map);
        out["grid"]["heights"] = json!(ground.h.chunks(nx).map(|row| row.iter().map(|z| z.map(|z| (z * 10.0).round() / 10.0)).collect::<Vec<_>>()).collect::<Vec<_>>());
        out["grid"]["legend"] = json!({".": "free", "#": "something in the way", "/": "too steep", " ": "no ground or too near the edge"});
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ check_collisions

fn want_check(checks: &Option<Vec<String>>, k: &str) -> bool {
    checks.as_ref().map_or(true, |c| c.iter().any(|x| x.eq_ignore_ascii_case(k)))
}

/// Objects one collision check takes at once: past it the editor would stall, so the request is refused.
pub const MAX_CHECKED: usize = 30_000;
/// Ids one request may name.
pub const MAX_IDS: usize = 20_000;
/// Things one collision check looks under for support.
pub const MAX_SUPPORT: usize = 400;

fn ids_fit(ids: Option<&Vec<u64>>) -> Result<(), String> {
    match ids {
        Some(v) if v.len() > MAX_IDS => Err(format!("ids: {} of them; at most {MAX_IDS} in one request, ask in parts", v.len())),
        _ => Ok(()),
    }
}

fn pair_json(kind: &str, a: u64, b: u64, c: &Contact) -> Value {
    let mut v = json!({"kind": kind, "a": a, "b": b, "depth": r2(c.depth), "depth_exact": c.exact});
    match c.mv {
        Some(m) => {
            v["move_a"] = json!(r2v(m));
            v["hint"] = json!(format!("move {a} by {:?} (or {b} the opposite way) to part them", r2v(m)));
        }
        None => v["hint"] = json!("no single straight move clears every piece of the other: move one of them by hand, or delete it"),
    }
    if !c.exact {
        v["depth_note"] = json!("a model piece has too many faces to measure exactly: depth is at most this much; move_a was checked and does part them");
    }
    v
}

/// The first surface straight above a point: its height and whether it is ground (a ground face is the surface
/// itself; a block is hit on its underside).
fn surface_above(b: &Brushes, x: f64, y: f64, from: f64, skip: &HashSet<u64>) -> Option<(f64, bool)> {
    let ground = b.terrain().and_then(|t| t.ray(bevy([x, y, from]), Vec3::Y, 1e6)).map(|h| from + h.t as f64);
    let block = b.cast([x, y, from], [0.0, 0.0, 1.0], skip, false, false).map(|h| from + h.1);
    match (ground, block) {
        (Some(g), Some(k)) if k < g => Some((k, false)),
        (Some(g), _) => Some((g, true)),
        (None, Some(k)) => Some((k, false)),
        (None, None) => None,
    }
}

pub fn check_collisions(world: &mut World, r: CollideReq) -> ActionResult {
    if !world.contains_resource::<Editor>() || !world.contains_resource::<Brushes>() {
        return Err("no map is open".into());
    }
    ids_fit(r.ids.as_ref())?;
    let area = Area::new(r.min, r.max, r.center, r.radius)?;
    let focus: Option<HashSet<u64>> = r.ids.as_ref().map(|v| {
        let ed = world.resource::<Editor>();
        let mut set: HashSet<u64> = v.iter().copied().collect();
        for (sid, o) in ed.doc.solids() {
            if o.entity().is_some_and(|e| set.contains(&e)) {
                set.insert(sid);
            }
        }
        set
    });
    if area.is_none() && focus.is_none() {
        return Err("give ids, or min and max, or center and radius".into());
    }
    let tol = r.tolerance.unwrap_or(0.5).max(0.0);
    let limit = r.limit.unwrap_or(200).clamp(1, 2000);
    let t0 = std::time::Instant::now();
    let all_things = things(world);
    let all_blocks = blocks(world);
    // the focus' own box, widened: what could touch it
    let focus_box = focus.as_ref().map(|f| {
        let bs: Vec<(V3, V3)> = all_things.iter().filter(|t| f.contains(&t.id)).map(|t| (t.lo, t.hi)).chain(all_blocks.iter().filter(|b| f.contains(&b.id)).map(|b| (b.lo, b.hi))).collect();
        let lo = [0, 1, 2].map(|k| bs.iter().map(|b| b.0[k]).fold(f64::MAX, f64::min) - 1.0);
        let hi = [0, 1, 2].map(|k| bs.iter().map(|b| b.1[k]).fold(f64::MIN, f64::max) + 1.0);
        (lo, hi)
    });
    let near = |lo: V3, hi: V3| area.as_ref().map_or(true, |a| a.touches(lo, hi)) && focus_box.map_or(true, |fb| boxes_touch(fb, (lo, hi), 0.0));
    let things_in: Vec<&Thing> = all_things.iter().filter(|t| t.model.is_some() && near(t.lo, t.hi)).collect();
    let blocks_in: Vec<&Block> = all_blocks.iter().filter(|b| !b.disp && !b.water && (r.tools || !b.tool) && near(b.lo, b.hi)).collect();
    let n = things_in.len() + blocks_in.len();
    if n > MAX_CHECKED {
        return Err(format!("{n} objects in reach: at most {MAX_CHECKED} are checked in one request, or the editor would stall; give a smaller area or ids"));
    }
    let shapes = shapes_for(world, things_in.iter().filter_map(|t| t.model.clone()));
    let world = &*world;
    let is_focus = |id: u64| focus.as_ref().map_or(true, |f| f.contains(&id));
    // objects: the things first, then the blocks
    let nt = things_in.len();
    let id_of = |i: usize| if i < nt { things_in[i].id } else { blocks_in[i - nt].id };
    let boxes: Vec<(V3, V3)> = things_in.iter().map(|t| (t.lo, t.hi)).chain(blocks_in.iter().map(|b| (b.lo, b.hi))).collect();
    let grid = Grid2::new(256.0, boxes.iter().enumerate().map(|(i, (lo, hi))| (i, *lo, *hi)));
    let want = [want_check(&r.checks, "thing_thing"), want_check(&r.checks, "thing_block"), want_check(&r.checks, "block_block")];
    let mut tris = HashMap::new();
    let mut bodies: Vec<Option<Vec<Body>>> = vec![None; n];
    let mut found: Vec<Value> = Vec::new();
    let mut full = false;
    let mut tested = 0usize;
    'pairs: for i in 0..n {
        if !want.iter().any(|w| *w) {
            break;
        }
        for j in grid.near(boxes[i].0, boxes[i].1) {
            if j <= i {
                continue;
            }
            let k = match (i < nt, j < nt) {
                (true, true) => 0,
                (true, false) => 1,
                _ => 2,
            };
            if !want[k] || !(is_focus(id_of(i)) || is_focus(id_of(j))) || !boxes_touch(boxes[i], boxes[j], 0.0) {
                continue;
            }
            for x in [i, j] {
                if bodies[x].is_none() {
                    bodies[x] = Some(if x < nt { thing_bodies(world, things_in[x], &shapes, &mut tris) } else { block_body(world, blocks_in[x - nt].id).into_iter().collect() });
                }
            }
            tested += 1;
            let (Some(a), Some(b)) = (&bodies[i], &bodies[j]) else { continue };
            let Some(c) = contact(a, b, tol) else { continue };
            let mut v = pair_json(["thing_thing", "thing_block", "block_block"][k], id_of(i), id_of(j), &c);
            if k == 1 {
                v["block_entity"] = json!(blocks_in[j - nt].owner);
            } else if k == 2 {
                let (oa, ob) = (blocks_in[i - nt].owner, blocks_in[j - nt].owner);
                v["same_entity"] = json!(oa.is_some() && oa == ob);
            }
            found.push(v);
            if found.len() >= limit {
                full = true;
                break 'pairs;
            }
        }
    }
    if !full && want_check(&r.checks, "support") {
        let b = world.resource::<Brushes>();
        for (k, t) in things_in.iter().filter(|t| is_focus(t.id)).enumerate() {
            // each thing costs a handful of rays: past this many the request would hold the frame too long
            if found.len() >= limit || k >= MAX_SUPPORT {
                full = true;
                break;
            }
            let height = t.hi[2] - t.lo[2];
            let inset = |a: f64, b: f64| (a + (b - a) * 0.25, b - (b - a) * 0.25);
            let (x0, x1) = inset(t.lo[0], t.hi[0]);
            let (y0, y1) = inset(t.lo[1], t.hi[1]);
            let mid = [(t.lo[0] + t.hi[0]) / 2.0, (t.lo[1] + t.hi[1]) / 2.0];
            let skip_self: HashSet<u64> = [t.id].into_iter().collect();
            let support = |x: f64, y: f64| -> Option<f64> {
                let from = t.hi[2] + 1.0;
                let mut z = b.ground_z(x, y, from, 0.0, &HashSet::new());
                // another thing under its bottom counts as support too; one it overlaps is a thing_thing pair
                let low = t.lo[2] + 1.0;
                if let Some(hit) = editor::cast(world, bevy([x, y, low]), Vec3::NEG_Y, &skip_self, true) {
                    if hit.id.is_some() {
                        let hz = low - hit.t as f64;
                        z = Some(z.map_or(hz, |g| g.max(hz)));
                    }
                }
                z
            };
            let pts = [mid, [x0, y0], [x1, y0], [x0, y1], [x1, y1]];
            let gaps: Vec<Option<f64>> = pts.iter().map(|p| support(p[0], p[1]).map(|z| t.lo[2] - z)).collect();
            let Some(center_gap) = gaps[0] else {
                // nothing below the middle: under the ground or under a block rather than over the void
                match surface_above(b, mid[0], mid[1], t.lo[2], &HashSet::new()) {
                    Some((z, true)) => found.push(json!({"kind": "buried", "a": t.id, "depth": r2(z - t.hi[2]), "move_a": [0.0, 0.0, r2(z - t.lo[2])], "hint": "the whole thing is under the ground: raise it by move_a, or use `ground`"})),
                    Some((z, false)) => found.push(json!({"kind": "under_block", "a": t.id, "block_bottom": r2(z), "hint": "nothing under it and a block above: it is inside or under that block; how far to raise it is not known, move it by hand"})),
                    None => found.push(json!({"kind": "no_ground", "a": t.id, "hint": "nothing under this thing: it hangs over the void"})),
                }
                continue;
            };
            let min_gap = gaps.iter().flatten().fold(f64::MAX, |a, g| a.min(*g));
            let ground_at_mid = t.lo[2] - center_gap;
            if t.hi[2] < ground_at_mid - tol {
                found.push(json!({"kind": "buried", "a": t.id, "depth": r2(ground_at_mid - t.hi[2]), "move_a": [0.0, 0.0, r2(center_gap.abs())], "hint": "the whole thing is under the ground: raise it or use `ground`"}));
            } else if min_gap > 2.0 + tol {
                found.push(json!({"kind": "floating", "a": t.id, "gap": r2(min_gap), "move_a": [0.0, 0.0, -r2(min_gap)], "hint": "hangs in the air: lower it by the gap, or run `ground` with its id"}));
            } else if center_gap < -(tol + (height * 0.25).max(8.0)) {
                found.push(json!({"kind": "sunk", "a": t.id, "depth": r2(-center_gap), "move_a": [0.0, 0.0, r2(-center_gap)], "hint": "sunk deep into what it stands on: raise it, or run `ground` with its id"}));
            }
        }
    }
    if !full && want_check(&r.checks, "outside") {
        // the sky walls count: a thing anywhere in the sealed box is inside the map
        let hull = all_blocks.iter().fold(None, |acc: Option<(V3, V3)>, b| {
            Some(match acc {
                None => (b.lo, b.hi),
                Some((lo, hi)) => ([0, 1, 2].map(|k| lo[k].min(b.lo[k])), [0, 1, 2].map(|k| hi[k].max(b.hi[k]))),
            })
        });
        const EDGE: f64 = 16384.0;
        let beyond = |lo: V3, hi: V3| (0..3).any(|k| lo[k] < -EDGE || hi[k] > EDGE);
        let list: Vec<(u64, V3, V3, bool)> = all_things.iter().filter(|t| is_focus(t.id) && near(t.lo, t.hi)).map(|t| (t.id, t.lo, t.hi, true)).chain(blocks_in.iter().filter(|b| is_focus(b.id)).map(|b| (b.id, b.lo, b.hi, false))).collect();
        for (id, lo, hi, thing) in list {
            if found.len() >= limit {
                full = true;
                break;
            }
            if beyond(lo, hi) {
                found.push(json!({"kind": "outside_engine_limit", "a": id, "hint": "beyond ±16384 units, the engine's edge: the build drops it"}));
            } else if thing && hull.is_some_and(|(hl, hh)| (0..3).any(|k| hi[k] < hl[k] - 1.0 || lo[k] > hh[k] + 1.0)) {
                found.push(json!({"kind": "outside_map", "a": id, "hint": "outside the box of every block of the map"}));
            }
        }
    }
    Ok(json!({
        "tolerance": tol,
        "returned": found.len(),
        "complete": !full,
        "items": found,
        "checked": {"things": nt, "blocks": n - nt, "pairs_tested": tested},
        "ms": t0.elapsed().as_millis() as u64,
        "note": if full { "stopped at the limit: there may be more; fix these, raise limit or narrow the area and ask again" } else { "depth is how far the two overlap along the shortest way out (units); move_a moves `a` clear of every piece of `b`. Things use their model's collision pieces when it has them, else the drawn box." },
    }))
}

// ------------------------------------------------------------------------------------------ validate_map

/// One finding of a brush text's own checks: kind, severity, message, where.
pub fn brush_faults(text: &str) -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    let Some(solid) = crate::brushedit::parse(text) else {
        out.push(("bad_brush", "error", "the brush text cannot be read".to_string()));
        return out;
    };
    let bad_planes = solid.sides.iter().filter(|s| crate::brush::parse_plane(&s.plane).is_none()).count();
    if bad_planes > 0 {
        out.push(("degenerate_side", "error", format!("{bad_planes} side(s) have three plane points on one line")));
    }
    let (faces, _) = crate::brush::solid_faces(&solid);
    if faces.len() < 4 {
        out.push(("degenerate_brush", "error", format!("the sides enclose no volume ({} face(s) left)", faces.len())));
        return out;
    }
    let lost = solid.sides.len() - faces.len() - bad_planes.min(solid.sides.len() - faces.len());
    if lost > 0 {
        out.push(("redundant_side", "warning", format!("{lost} side(s) lie outside the solid and make no face")));
    }
    let pts: Vec<V3> = faces.iter().flat_map(|f| f.verts.iter().copied()).collect();
    let (lo, hi) = bounds_of(&pts);
    let thin = (0..3).map(|k| hi[k] - lo[k]).fold(f64::MAX, f64::min);
    if thin < 1.0 {
        out.push(("thin_brush", "warning", format!("only {thin:.2} units thick: the build may drop its faces")));
    }
    // corners from different sides must agree: a face whose corners leave another side's plane is not convex
    for f in &faces {
        for p in &f.verts {
            for g in &faces {
                let d = dot(g.normal, *p) - dot(g.normal, g.verts[0]);
                if d > 0.05 {
                    out.push(("not_convex", "error", "a corner lies outside another side: the solid is not convex".into()));
                    return out;
                }
            }
        }
    }
    for s in &solid.sides {
        if s.material.trim().is_empty() {
            out.push(("no_material", "error", "a side has no material".into()));
            break;
        }
    }
    out
}

fn finding(kind: &str, severity: &str, id: Option<u64>, at: Option<V3>, message: String, fix: &str) -> Value {
    json!({"kind": kind, "severity": severity, "id": id, "at": at.map(r2v), "message": message, "fix": fix})
}

/// What the older problem kinds mean, in English, and the command that fixes them.
fn problem_words(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "floating" => ("the thing hangs above the surface under it", "ground {ids:[id]} or problems {fix:[id], kind:\"floating\"}"),
        "sunk" => ("the thing is sunk into the surface under it", "ground {ids:[id]} or problems {fix:[id], kind:\"sunk\"}"),
        "twin" => ("two identical things stand in the same place", "delete {ids:[id]}"),
        "banned" => ("the model is on the list of models this map must not use", "delete {ids:[id]} or set its model"),
        "not_static" => ("a prop_static whose model cannot be static: the build drops or freezes it", "set {ids:[id], kv:{classname:\"prop_dynamic\"}}"),
        "outside" => ("the thing stands outside the map", "move it inside or delete it"),
        "no_spawn" => ("the map has no player spawn point", "place {class:\"info_player_start\", pos:[x,y,z]}"),
        "spawn_stuck" => ("a spawn point is in the ground, inside a block or under a low ceiling", "move it to open floor (find_space with size [32,32,72])"),
        "broken_link" => ("an output is aimed at a name no entity carries", "io: fix the target name, or name an entity so"),
        "tilted_hinge" => ("a hinged door is turned off the grid axes: the engine turns it about the nearest axis", "rotate the door to a multiple of 90 degrees"),
        "portal" => ("an area portal is not closed on every edge by walls, or its door is missing", "move the portal into the opening"),
        "lost_decal" => ("a decal (info_overlay) whose faces are gone", "decal {op:\"reattach\"} or delete it"),
        "no_model" => ("the model file is missing: the build drops it", "set another model, or add the model to the project's content"),
        _ => ("see the editor's problem list", "problems"),
    }
}

/// The editor's problem weight (2 breaks the map in the game, 1 is easy to see, 0 is tidiness) as a word.
pub fn problem_severity(w: u8) -> &'static str {
    match w {
        2.. => "error",
        1 => "warning",
        0 => "info",
    }
}

pub fn validate_map(world: &mut World, r: ValidateReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("no map is open".into());
    }
    let area = Area::new(r.min, r.max, r.center, r.radius)?;
    let limit = r.limit.unwrap_or(300).max(1);
    let keep_sev = |s: &str| r.severity.as_ref().map_or(true, |v| v.iter().any(|x| x.eq_ignore_ascii_case(s)));
    let t0 = std::time::Instant::now();
    let mut items: Vec<Value> = Vec::new();
    let origin_of = |world: &World, id: u64| -> Option<V3> {
        let ed = world.resource::<Editor>();
        if let Some(e) = ed.doc.get(id) {
            if let Some(o) = e.vec3("origin") {
                return Some([o[0] as f64, o[1] as f64, o[2] as f64]);
            }
        }
        let b = world.get_resource::<Brushes>()?;
        let ids: BTreeSet<u64> = ed.doc.solids().filter(|(s, o)| *s == id || o.entity() == Some(id)).map(|(s, _)| s).collect();
        b.bounds(&ids).map(|(lo, hi)| mul(add(lo, hi), 0.5))
    };
    let in_area = |at: Option<V3>| area.as_ref().map_or(true, |a| at.is_some_and(|p| a.holds(p)));

    // the editor's own problem list
    // the whole typed list: the JSON of the scan stops at 300 rows, before any area is applied
    let scanned = crate::work::scan(world).err();
    let list: Vec<crate::work::Problem> = world.get_resource::<crate::work::Problems>().map(|p| p.items.clone()).unwrap_or_default();
    for p in &list {
        let kind = p.kind.code();
        if kind == "broken_link" {
            continue;
        }
        let id = Some(p.id).filter(|i| *i != 0);
        let at = id.and_then(|i| origin_of(world, i));
        if id.is_some() && !in_area(at) {
            continue;
        }
        let (what, fix) = problem_words(kind);
        items.push(finding(kind, problem_severity(p.kind.severity()), id, at, if p.detail.is_empty() { what.to_string() } else { format!("{what} ({})", p.detail) }, fix));
    }
    if let Some(e) = scanned {
        items.push(finding("scan_failed", "warning", None, None, format!("the editor's problem list could not be made: {e}"), "problems"));
    }

    // brushes: shape and materials
    {
        let ed = world.resource::<Editor>();
        let b = world.get_resource::<Brushes>();
        let lib = world.get_resource::<crate::assets::Lib>();
        let mut missing: BTreeMap<String, Vec<u64>> = BTreeMap::new();
        let mut known: HashMap<String, bool> = HashMap::new();
        let ids: Vec<u64> = ed.doc.solids().map(|(id, _)| id).collect();
        for id in ids {
            let geo = b.and_then(|b| b.info.get(&id)).map(|i| (i.geo.lo, i.geo.hi));
            if let (Some(a), Some((lo, hi))) = (&area, geo) {
                if !a.touches(lo, hi) {
                    continue;
                }
            }
            let Some(text) = ed.doc.solid(id) else { continue };
            let at = geo.map(|(lo, hi)| mul(add(lo, hi), 0.5));
            for (kind, sev, msg) in brush_faults(text) {
                let fix = match kind {
                    "no_material" => "paint_faces {brushes:[id], material:\"...\"}",
                    "thin_brush" | "redundant_side" => "edit_mesh, or delete the brush",
                    _ => "delete the brush and make it again with make_block",
                };
                items.push(finding(kind, sev, Some(id), at, msg, fix));
            }
            if let Some(lib) = lib {
                for kv in crate::brushedit::side_kvs(text) {
                    let Some((_, m)) = kv.iter().find(|(k, _)| k == "material") else { continue };
                    let key = m.to_ascii_uppercase();
                    if key.is_empty() {
                        continue;
                    }
                    let ok = *known.entry(key.clone()).or_insert_with(|| crate::material::resolve(&lib.vfs, &key).found);
                    if !ok {
                        let v = missing.entry(key).or_default();
                        if !v.contains(&id) {
                            v.push(id);
                        }
                    }
                }
            }
        }
        for (m, ids) in missing {
            let at = b.and_then(|b| b.bounds(&ids.iter().copied().collect())).map(|(lo, hi)| mul(add(lo, hi), 0.5));
            items.push(json!({
                "kind": "missing_material", "severity": "warning", "id": ids[0], "ids": ids.iter().take(50).collect::<Vec<_>>(), "count": ids.len(), "at": at.map(r2v),
                "message": format!("material {m} is not in the game's or the project's content: it shows as a checkerboard"),
                "fix": "paint_faces {brushes:[ids], material:\"<existing material>\"}, or add the material to the project",
            }));
        }
    }

    // outputs aimed at nothing, and names given twice where that is an error
    {
        let names = name_index(world);
        let classes = class_index(world);
        for (from, o) in all_outputs(world) {
            if special_target(&o.target) || !resolve_target(&names, &classes, &o.target).is_empty() {
                continue;
            }
            let at = origin_of(world, from);
            if !in_area(at) {
                continue;
            }
            items.push(finding("broken_link", "error", Some(from), at, format!("output {} -> {}.{} aims at a name no entity carries", o.event, o.target, o.input), "io: change the target, or give an entity the name"));
        }
        // these classes are fired by name as one thing: a second one with the name doubles every input
        const ONE_OF: &[&str] = &["logic_relay", "logic_timer", "logic_case", "logic_branch", "logic_compare", "math_counter", "point_template", "env_entity_maker", "game_text", "point_camera", "logic_auto", "point_servercommand", "ambient_generic"];
        let ed = world.resource::<Editor>();
        let class_of = |id: u64| ed.doc.get(id).map(|e| e.class().to_ascii_lowercase()).or_else(|| ed.doc.head(id).map(|h| h.class().to_ascii_lowercase())).unwrap_or_default();
        for (name, ids) in &names {
            if ids.len() < 2 {
                continue;
            }
            let cls: BTreeSet<String> = ids.iter().map(|i| class_of(*i)).collect();
            let doubled = cls.iter().any(|c| ONE_OF.contains(&c.as_str()));
            let mixed = cls.len() > 1 && !cls.iter().all(|c| c.starts_with("light") || c.starts_with("func_") || c.starts_with("prop_"));
            if !(doubled || mixed) {
                continue;
            }
            let at = origin_of(world, ids[0]);
            if !in_area(at) {
                continue;
            }
            let sev = if doubled { "error" } else { "warning" };
            let what = if doubled { "a logic entity's name is used by more than one entity: every input to the name reaches all of them" } else { "one name is shared by entities of different kinds: inputs aimed at it reach all of them" };
            items.push(json!({"kind": "duplicate_name", "severity": sev, "id": ids[0], "ids": ids, "classes": cls, "at": at.map(r2v), "message": format!("{what} (\"{name}\")"), "fix": "set {ids:[id], kv:{targetname:\"<unique>\"}} or io"}));
        }
    }

    // ground: cracks where neighbouring faces' borders do not meet
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        let mut spots: HashMap<(i64, i64), Vec<(usize, f64)>> = HashMap::new();
        for (pi, p) in t.patches.iter().enumerate() {
            if !p.floor() || area.as_ref().is_some_and(|a| !a.touches(p.lo, p.hi)) {
                continue;
            }
            for e in p.edges() {
                for k in e {
                    let v = p.pos[k];
                    spots.entry(((v[0] * 2.0).round() as i64, (v[1] * 2.0).round() as i64)).or_default().push((pi, v[2]));
                }
            }
        }
        let mut cracks: BTreeMap<(u64, u64), (f64, V3)> = BTreeMap::new();
        for ((x, y), list) in &spots {
            let (lo, hi) = list.iter().fold((f64::MAX, f64::MIN), |(a, b), (_, z)| (a.min(*z), b.max(*z)));
            // faces stacked far apart (a cave under a hill) are not neighbours
            if hi - lo > 1.0 && hi - lo < 256.0 {
                let a = t.patches[list[0].0].solid;
                let b = list.iter().map(|(pi, _)| t.patches[*pi].solid).find(|s| *s != a).unwrap_or(a);
                let key = (a.min(b), a.max(b));
                let e = cracks.entry(key).or_insert((0.0, [0.0; 3]));
                if hi - lo > e.0 {
                    *e = (hi - lo, [*x as f64 / 2.0, *y as f64 / 2.0, lo]);
                }
            }
        }
        for ((a, b), (gap, at)) in cracks {
            items.push(json!({"kind": "ground_crack", "severity": "warning", "id": a, "ids": [a, b], "at": r2v(at), "message": format!("ground faces of brushes {a} and {b} do not meet at their shared border: a crack up to {gap:.1} units"), "fix": "disp {op:\"sew\"} on those faces, or ground_edit heights to match"}));
        }
    }

    // engine limits, the leak trail of the last build, the «Проверить карту» window
    let limits = crate::limits::action(world, None, false, None).ok();
    if let Some(l) = &limits {
        let ids = |k: &str| l.get(k).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect::<Vec<_>>()).unwrap_or_default();
        let rows = l.get("limits").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        for (sev, list) in [("error", ids("over")), ("warning", ids("close"))] {
            for id in list {
                let row = rows.iter().find(|r| r.get("id").and_then(|v| v.as_str()) == Some(id.as_str()));
                let num = |k: &str| row.and_then(|r| r.get(k)).cloned().unwrap_or(Value::Null);
                let title = row.and_then(|r| r.get("title")).and_then(|t| t.as_str()).unwrap_or("");
                let what = if sev == "error" { "over" } else { "close to" };
                items.push(json!({"kind": "engine_limit", "severity": sev, "id": null, "limit": id, "title": title, "estimate": num("estimate"), "last_build": num("last_build"), "max": num("limit"), "at": null, "message": format!("{id} is {what} the engine's limit"), "fix": format!("limits {{id:\"{id}\"}} shows what uses it")}));
            }
        }
    }
    let leak = crate::leak::state_json();
    if leak.get("trail").and_then(|v| v.as_bool()).unwrap_or(false) {
        items.push(json!({"kind": "leak", "severity": "error", "id": null, "at": leak.get("point").or(leak.get("at")), "message": "the last build found a leak: the void outside reaches an entity, so lighting and visibility are not built", "fix": "leak {op:\"show\"} to see the trail, then close the hole with make_block"}));
    }
    let ready = crate::ready::state_json(world);

    items.retain(|v| keep_sev(v.get("severity").and_then(|s| s.as_str()).unwrap_or("")));
    let rank = |v: &Value| match v.get("severity").and_then(|s| s.as_str()) {
        Some("error") => 0,
        Some("warning") => 1,
        _ => 2,
    };
    items.sort_by_key(rank);
    let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
    for v in &items {
        *by_kind.entry(v.get("kind").and_then(|k| k.as_str()).unwrap_or("").to_string()).or_default() += 1;
    }
    let total = items.len();
    let errors = items.iter().filter(|v| rank(v) == 0).count();
    items.truncate(limit);
    Ok(json!({
        "area": area.map(|a| a.json()),
        "total": total,
        "errors": errors,
        "by_kind": by_kind,
        "returned": items.len(),
        "items": items,
        "leak": leak,
        "map_check": ready,
        "ms": t0.elapsed().as_millis() as u64,
    }))
}

// ------------------------------------------------------------------------------------------ edits

pub(crate) fn refuse_held(world: &World, ids: &[u64]) -> Result<(), String> {
    if !crate::collab::client::shared() {
        return Ok(());
    }
    if let Some(c) = world.get_resource::<crate::collab::client::Collab>() {
        if let Some(id) = ids.iter().find(|id| c.holds.contains_key(id)) {
            return Err(format!("{id} is being edited by another participant in «Онлайн»: try again when they let go of it"));
        }
    }
    Ok(())
}

/// Which side a direction word names: its outward normal.
fn dir_word(w: &str) -> Option<V3> {
    Some(match w.to_ascii_lowercase().as_str() {
        "top" | "up" | "+z" => [0.0, 0.0, 1.0],
        "bottom" | "down" | "-z" => [0.0, 0.0, -1.0],
        "north" | "+y" => [0.0, 1.0, 0.0],
        "south" | "-y" => [0.0, -1.0, 0.0],
        "east" | "+x" => [1.0, 0.0, 0.0],
        "west" | "-x" => [-1.0, 0.0, 0.0],
        _ => return None,
    })
}

/// A brush text's sides that face most along `n`, out of those within 45° of it.
fn sides_facing(text: &str, n: V3) -> Vec<usize> {
    let Some(solid) = crate::brushedit::parse(text) else { return Vec::new() };
    let (faces, _) = crate::brush::solid_faces(&solid);
    faces.iter().filter(|f| dot(f.normal, n) > 0.7071).map(|f| f.side_index).collect()
}

fn faces_out(text: &str) -> Vec<Value> {
    let (_, sides) = sides_json(text, true);
    sides.into_iter().map(|s| json!({"side": s["side"], "normal": s["normal"], "material": s["material"], "corner_ids": s["corner_ids"]})).collect()
}

/// Corners a block made from points may have: the hull is found by trying every triple of them.
pub const MAX_POINTS: usize = 64;

pub fn make_block(world: &mut World, r: BlockReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("no map is open".into());
    }
    let mat = r.material.clone().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
    let mut mats: Vec<String> = vec![mat.clone()];
    if let Some(m) = &r.materials {
        for (k, v) in m {
            dir_word(k).ok_or_else(|| format!("materials: {k} is not a side (top, bottom, north, south, east, west)"))?;
            mats.push(v.clone());
        }
    }
    for m in &mats {
        if !crate::brushes::ensure_material(world, m) {
            return Err(format!("no material {m}"));
        }
    }
    let text = {
        let mut ed = world.resource_mut::<Editor>();
        match (&r.points, r.min, r.max) {
            (Some(p), None, None) => {
                if p.len() < 4 || p.len() > MAX_POINTS {
                    return Err(format!("points: from four to {MAX_POINTS} corners of a convex solid"));
                }
                crate::reshape::solid_from_points(p, &mat, || ed.doc.alloc_id()).ok_or("points: they do not span a volume, or one of them is not a corner of their convex hull")?
            }
            (None, Some(a), Some(b)) => {
                if (0..3).any(|k| (a[k] - b[k]).abs() < crate::brushes::BOX_MIN) {
                    return Err(format!("every side needs at least {} unit", crate::brushes::BOX_MIN));
                }
                let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
                let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
                match r.shape.as_deref().unwrap_or("block") {
                    "block" | "box" => crate::brushedit::box_solid(lo, hi, &mat, || ed.doc.alloc_id()),
                    s => {
                        if r.sides.is_some_and(|n| n as usize > MAX_POINTS / 2) {
                            return Err(format!("sides: at most {}", MAX_POINTS / 2));
                        }
                        let pts = crate::reshape::shape_points(s, lo, hi, r.sides.unwrap_or(8)).ok_or_else(|| format!("shape is one of {}", crate::reshape::SHAPES.map(|s| s.0).join(", ")))?;
                        let t = crate::reshape::solid_from_points(&pts, &mat, || ed.doc.alloc_id()).ok_or("the shape did not come out: the base is too small for so many sides")?;
                        if s == "cylinder" { crate::reshape::smooth_round(&t) } else { t }
                    }
                }
            }
            _ => return Err("give min and max, or points".into()),
        }
    };
    let mut text = text;
    if let Some(m) = &r.materials {
        for (k, v) in m {
            for s in sides_facing(&text, dir_word(k).unwrap_or([0.0; 3])) {
                text = crate::paint::set_material(&text, s, v);
            }
        }
    }
    let sid = crate::brushedit::key_id(&text).ok_or("the new brush has no id")?;
    let owner = {
        let mut ed = world.resource_mut::<Editor>();
        match r.class.as_deref() {
            Some("world") | Some("worldspawn") => SolidOwner::World,
            c => {
                let mut kv = vec![("classname".to_string(), c.unwrap_or("func_detail").to_string())];
                for (k, v) in r.keys.iter().flatten() {
                    if !k.eq_ignore_ascii_case("classname") && !k.eq_ignore_ascii_case("id") {
                        kv.push((k.clone(), v.clone()));
                    }
                }
                SolidOwner::New { id: ed.doc.alloc_id(), kv, conn: String::new() }
            }
        }
    };
    let ent = owner.entity();
    editor::apply_mixed(world, "Новый блок", Vec::new(), vec![(sid, Some(text.clone()), owner)])?;
    if r.select {
        let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "select".into(), ids: Some(vec![sid]), exact: true, ..Default::default() });
    }
    let (lo, hi) = bounds_of(&crate::reshape::corners(&text));
    Ok(json!({"created": sid, "entity": ent, "min": r2v(lo), "max": r2v(hi), "corners": crate::reshape::corners(&text).iter().map(|c| r2v(*c)).collect::<Vec<_>>(), "faces": faces_out(&text), "undo": "one step: undo"}))
}

/// The corner moves an edit asks for: corner index to new place. Moves of faces add up at shared corners.
pub fn mesh_targets(text: &str, verts: &[VertMove], faces: &[FaceMove]) -> Result<Vec<(V3, V3)>, String> {
    let corners = crate::reshape::corners(text);
    let solid = crate::brushedit::parse(text).ok_or("the brush text cannot be read")?;
    let (polys, _) = crate::brush::solid_faces(&solid);
    let mut delta: BTreeMap<usize, V3> = BTreeMap::new();
    for f in faces {
        let poly = polys.iter().find(|p| p.side_index == f.side).ok_or_else(|| format!("side {}: no such face (sides with a face: {:?})", f.side, polys.iter().map(|p| p.side_index).collect::<Vec<_>>()))?;
        let d = match (f.delta, f.dist) {
            (Some(d), None) => d,
            (None, Some(t)) => mul(poly.normal, t),
            _ => return Err(format!("side {}: give delta or dist", f.side)),
        };
        for v in &poly.verts {
            let i = corners.iter().position(|c| len(sub(*c, *v)) < 0.05).ok_or("a face corner is not among the brush's corners")?;
            let e = delta.entry(i).or_insert([0.0; 3]);
            *e = add(*e, d);
        }
    }
    let mut to: BTreeMap<usize, V3> = BTreeMap::new();
    for v in verts {
        let c = *corners.get(v.index).ok_or_else(|| format!("corner {}: the brush has {} corners", v.index, corners.len()))?;
        let t = match (v.delta, v.to) {
            (Some(d), None) => add(c, d),
            (None, Some(t)) => t,
            _ => return Err(format!("corner {}: give delta or to", v.index)),
        };
        to.insert(v.index, t);
    }
    for (i, d) in delta {
        let base = to.get(&i).copied().unwrap_or(corners[i]);
        to.insert(i, add(base, d));
    }
    Ok(to.into_iter().filter(|(i, t)| len(sub(*t, corners[*i])) > 1e-6).map(|(i, t)| (corners[i], t)).collect())
}

fn refusal_words(r: &crate::reshape::Refusal) -> &'static str {
    use crate::reshape::Refusal;
    match r {
        Refusal::NoBrush => "this brush cannot be reshaped by corners (ground faces are changed with ground_edit)",
        Refusal::Merged => "two corners would meet: stop before reaching the neighbouring corner",
        Refusal::Flat => "the solid would have no volume left: keep at least 1 unit of thickness",
        Refusal::Concave => "the solid would not be convex (a corner would end up inside, on a face or on an edge): move it outward, or split the brush",
        _ => "the move is not possible",
    }
}

fn side_id_of(kv: &[(String, String)]) -> Option<u64> {
    kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("id")).and_then(|(_, v)| v.trim().parse().ok())
}

/// Side ids with the outward normal of each side's face.
fn side_normals(text: &str) -> Vec<(Option<u64>, Option<V3>)> {
    let faces = crate::brushedit::parse(text).map(|s| crate::brush::solid_faces(&s).0).unwrap_or_default();
    crate::brushedit::side_kvs(text).iter().enumerate().map(|(i, kv)| (side_id_of(kv), faces.iter().find(|f| f.side_index == i).map(|f| f.normal))).collect()
}

/// After a reshape: a side that got a new id while exactly one new side came from it (a face moved or tilted)
/// takes its old id back, so decals, overlays and wall paint stay on it. A side that became several gives the
/// map from its old id to theirs, for whatever was tied to it.
pub fn keep_side_ids(before: &str, after: &str) -> (String, BTreeMap<u64, Vec<u64>>) {
    let old = side_normals(before);
    let new = side_normals(after);
    let old_ids: HashSet<u64> = old.iter().filter_map(|s| s.0).collect();
    let new_ids: HashSet<u64> = new.iter().filter_map(|s| s.0).collect();
    // a fresh side comes from the old side it faces most nearly, as the reshape chose its texture
    let mut from: BTreeMap<u64, Vec<(usize, u64)>> = BTreeMap::new();
    for (i, (id, n)) in new.iter().enumerate() {
        let (Some(id), Some(n)) = (id, n) else { continue };
        if old_ids.contains(id) {
            continue;
        }
        let src = old.iter().filter_map(|(oid, on)| Some(((*oid)?, dot((*on)?, *n)))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        if let Some(s) = src.filter(|s| !new_ids.contains(s)) {
            from.entry(s).or_default().push((i, *id));
        }
    }
    let mut kvs = crate::brushedit::side_kvs(after);
    let mut split: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    let mut renamed = false;
    for (old_id, list) in from {
        if let [(i, _)] = list[..] {
            if let Some(v) = kvs[i].iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("id")) {
                v.1 = old_id.to_string();
                renamed = true;
            }
        } else {
            split.insert(old_id, list.iter().map(|x| x.1).collect());
        }
    }
    let text = if renamed { crate::reshape::with_sides(after, &kvs) } else { after.to_string() };
    (text, split)
}

/// How close the solid comes to being a sliver: the least distance from a corner to the plane of a side it is not
/// a corner of. A slab half a unit thick, even with a raised corner, gives 0.5; a sharp wedge edge, where the
/// sides meet in the corner itself, does not count.
pub fn thickness(text: &str) -> Option<f64> {
    let s = crate::brushedit::parse(text)?;
    let faces = crate::brush::solid_faces(&s).0;
    let mut pts: Vec<V3> = Vec::new();
    for p in faces.iter().flat_map(|f| f.verts.iter()) {
        if !pts.iter().any(|q| len(sub(*q, *p)) < 1e-3) {
            pts.push(*p);
        }
    }
    if pts.len() < 4 || faces.len() < 4 {
        return None;
    }
    let mut least = f64::MAX;
    for f in &faces {
        let d = dot(f.normal, *f.verts.first()?);
        for p in &pts {
            if f.verts.iter().any(|v| len(sub(*v, *p)) < 1e-3) {
                continue;
            }
            least = least.min(d - dot(f.normal, *p));
        }
    }
    Some(least)
}

/// An overlay's side list after its sides split: each gone id gives way to the ids that came from it.
pub fn overlay_sides_after(sides: &str, split: &BTreeMap<u64, Vec<u64>>) -> Option<String> {
    let ids: Vec<u64> = sides.split_whitespace().filter_map(|s| s.parse().ok()).collect();
    if !ids.iter().any(|i| split.contains_key(i)) {
        return None;
    }
    let mut out: Vec<u64> = Vec::new();
    for i in ids {
        for n in split.get(&i).cloned().unwrap_or_else(|| vec![i]) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    Some(out.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" "))
}

pub fn edit_mesh(world: &mut World, r: MeshReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("no map is open".into());
    }
    if r.verts.is_empty() && r.faces.is_empty() {
        return Err("give verts and/or faces to move".into());
    }
    refuse_held(world, &[r.brush])?;
    let (text, owner) = {
        let ed = world.resource::<Editor>();
        let (Some(t), Some(o)) = (ed.doc.solid(r.brush), ed.doc.solid_owner(r.brush)) else { return Err(format!("{}: no such brush", r.brush)) };
        (t.to_string(), o.clone())
    };
    if crate::brushedit::has_disp(&text) {
        return Err("a ground brush: change its heights with ground_edit".into());
    }
    let pairs = mesh_targets(&text, &r.verts, &r.faces)?;
    if pairs.is_empty() {
        return Err("nothing moves".into());
    }
    let (from, to): (Vec<V3>, Vec<V3>) = pairs.into_iter().unzip();
    let out = {
        let mut ed = world.resource_mut::<Editor>();
        crate::reshape::move_corners(&text, &from, &to, || ed.doc.alloc_id())
    };
    let out = out.map_err(|e| format!("refused, nothing changed: {}", refusal_words(&e)))?;
    if thickness(&out).is_none_or(|t| t < 1.0) {
        return Err(format!("refused, nothing changed: {}", refusal_words(&crate::reshape::Refusal::Flat)));
    }
    let (out, split) = keep_side_ids(&text, &out);
    // overlays on a side that split now name its pieces
    let ents: Vec<(u64, Option<crate::doc::Ent>)> = if split.is_empty() {
        Vec::new()
    } else {
        world
            .resource::<Editor>()
            .doc
            .points()
            .filter(|(_, e)| e.class().to_ascii_lowercase().starts_with("info_overlay"))
            .filter_map(|(id, e)| {
                let s = overlay_sides_after(e.get("sides")?, &split)?;
                let mut n = e.clone();
                n.set("sides", s);
                Some((id, Some(n)))
            })
            .collect()
    };
    let mut held: Vec<u64> = ents.iter().map(|e| e.0).collect();
    held.extend(owner.entity());
    refuse_held(world, &held)?;
    let moved_decals: Vec<u64> = ents.iter().map(|e| e.0).collect();
    let (ids, parts) = crate::brushes::apply_hand_edit_ents(world, "Вершины блока", vec![(r.brush, Some(out), owner)], &[r.brush], ents)?;
    let id = ids.first().copied().unwrap_or(r.brush);
    let now = world.resource::<Editor>().doc.solid(id).unwrap_or("").to_string();
    let (lo, hi) = bounds_of(&crate::reshape::corners(&now));
    let mut v = json!({"brush": id, "min": r2v(lo), "max": r2v(hi), "corners": crate::reshape::corners(&now).iter().map(|c| r2v(*c)).collect::<Vec<_>>(), "faces": faces_out(&now), "undo": "one step: undo"});
    if id != r.brush {
        v["renamed_from"] = json!(r.brush);
    }
    if !moved_decals.is_empty() {
        v["decals_reattached"] = json!(moved_decals);
    }
    if parts > 0 {
        v["notice"] = json!("the brush was part of a building made with the build tool; it is a plain brush now");
    }
    Ok(v)
}

pub fn paint_faces(world: &mut World, r: PaintReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("no map is open".into());
    }
    ids_fit(r.brushes.as_ref())?;
    if r.faces.as_ref().is_some_and(|f| f.len() > MAX_IDS) {
        return Err(format!("faces: at most {MAX_IDS} in one request, ask in parts"));
    }
    let mut targets: BTreeMap<u64, BTreeSet<usize>> = BTreeMap::new();
    {
        let ed = world.resource::<Editor>();
        for [b, s] in r.faces.iter().flatten() {
            targets.entry(*b).or_default().insert(*s as usize);
        }
        for b in r.brushes.iter().flatten() {
            let n = ed.doc.solid(*b).map(|t| crate::brushedit::side_kvs(t).len()).ok_or_else(|| format!("{b}: no such brush"))?;
            targets.entry(*b).or_default().extend(0..n);
        }
    }
    if targets.is_empty() {
        return Err("give faces ([brush, side] pairs) or brushes".into());
    }
    refuse_held(world, &targets.keys().copied().collect::<Vec<_>>())?;
    if let Some(m) = &r.material {
        if !crate::brushes::ensure_material(world, m) {
            return Err(format!("no material {m}"));
        }
    }
    let align = match r.align.as_deref() {
        None => None,
        Some("world") => Some(false),
        Some("face") => Some(true),
        Some(o) => return Err(format!("align: world or face, not {o}")),
    };
    let justify = match &r.justify {
        None => None,
        Some([h, v]) => {
            let c = |s: &str, ok: &[&str]| if ok.contains(&s) { Ok(s.chars().next()) } else { Err(format!("justify: {s} is not one of {}", ok.join(", "))) };
            Some((c(h, &["left", "center", "right"])?, c(v, &["top", "center", "bottom"])?))
        }
    };
    let look = crate::faces::Look { material: r.material.clone(), align, shift: r.shift, scale: r.scale, rotation: r.rotation, fit: r.fit, justify };
    let mut solids = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for (id, sides) in &targets {
            let (Some(text), Some(owner)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { return Err(format!("{id}: no such brush")) };
            if crate::brushedit::has_disp(text) && r.material.is_none() {
                skipped.push(json!({"brush": id, "why": "ground brush: only its material can be set"}));
                continue;
            }
            let mut t = text.to_string();
            for s in sides {
                match crate::faces::restyle(world, &t, *s, &look) {
                    Some(x) => t = x,
                    None => skipped.push(json!({"brush": id, "side": s, "why": "no such face"})),
                }
            }
            if t != text {
                solids.push((*id, Some(t), owner.clone()));
            }
        }
    }
    let n = solids.len();
    editor::apply_mixed(world, "Текстура грани", Vec::new(), solids)?;
    let ed = world.resource::<Editor>();
    let after: Vec<Value> = targets
        .iter()
        .map(|(id, sides)| {
            let (_, all) = sides_json(ed.doc.solid(*id).unwrap_or(""), true);
            json!({"brush": id, "sides": all.into_iter().filter(|s| s["side"].as_u64().is_some_and(|k| sides.contains(&(k as usize)))).map(|s| json!({"side": s["side"], "material": s["material"], "u": s["u"], "v": s["v"], "rotation": s["rotation"]})).collect::<Vec<_>>()})
        })
        .collect();
    Ok(json!({"changed_brushes": n, "faces": after, "skipped": skipped, "undo": "one step: undo"}))
}

/// Brush weight at distance `d` of radius `r`: 1 at the centre, 0 at the rim, smooth at both.
pub fn falloff(d: f64, r: f64) -> f64 {
    if d >= r {
        return 0.0;
    }
    let x = d / r;
    (1.0 - x * x).powi(2)
}

pub fn ground_edit(world: &mut World, r: GroundReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() || !world.contains_resource::<crate::terrain::Terrain>() {
        return Err("no map is open".into());
    }
    match r.op.as_str() {
        "create" => {
            if crate::collab::client::shared() {
                return Err("in «Онлайн» new ground cannot be made from blocks yet: the others would not see it".into());
            }
            let faces = r.faces.clone().filter(|f| !f.is_empty()).ok_or("create: give faces, [brush, side] pairs")?;
            refuse_held(world, &faces.iter().map(|f| f[0]).collect::<Vec<_>>())?;
            let req = crate::disp_make::DispReq { op: "make".into(), power: r.power, faces: Some(faces.clone()), ..Default::default() };
            let v = crate::disp_make::op(world, req)?;
            let t = world.resource::<crate::terrain::Terrain>();
            let made: Vec<Value> = faces
                .iter()
                .filter_map(|[b, s]| t.by_solid.get(b).and_then(|l| l.iter().find(|&&i| t.patches[i].side == *s as usize)).map(|&i| json!({"brush": b, "side": s, "power": t.patches[i].power, "verts_per_row": t.patches[i].n})))
                .collect();
            Ok(json!({"made": made, "editor": v, "undo": "one step: undo"}))
        }
        "heights" => {
            let (Some(b), Some(s)) = (r.brush, r.side) else { return Err("heights: give brush and side".into()) };
            refuse_held(world, &[b])?;
            let pi = {
                let t = world.resource::<crate::terrain::Terrain>();
                t.by_solid.get(&b).and_then(|l| l.iter().copied().find(|&i| t.patches[i].side == s)).ok_or_else(|| format!("{b} side {s}: not a ground face"))?
            };
            let add_mode = match r.mode.as_deref() {
                None | Some("set") => false,
                Some("add") => true,
                Some(o) => return Err(format!("heights: mode set or add, not {o}")),
            };
            if r.heights.is_none() && r.alphas.is_none() {
                return Err("heights: give heights and/or alphas".into());
            }
            let mut touched = BTreeSet::new();
            {
                let mut t = world.resource_mut::<crate::terrain::Terrain>();
                // the seams are found on the surface as it was: after the edit its borders no longer meet
                t.links();
                let n = t.patches[pi].n;
                for (what, v) in [("heights", &r.heights), ("alphas", &r.alphas)] {
                    if let Some(v) = v.as_ref().filter(|v| v.len() != n * n) {
                        return Err(format!("{what}: {} numbers for a face of {n}×{n} vertices", v.len()));
                    }
                }
                let p = &mut t.patches[pi];
                for (k, z) in r.heights.iter().flatten().enumerate() {
                    let z = if add_mode { p.pos[k][2] + z } else { *z };
                    p.set_z(k, z);
                }
                for (k, x) in r.alphas.iter().flatten().enumerate() {
                    p.alpha[k] = x.clamp(0.0, 255.0);
                }
                p.bounds();
                touched.insert(pi);
            }
            write_ground(world, touched, "Рельеф", r.heights.is_some(), r.alphas.is_some())
        }
        "brush" => {
            let c = r.center.ok_or("brush: give center [x, y]")?;
            let rad = r.radius.filter(|x| *x > 0.0 && *x <= 8192.0).ok_or("brush: give radius above 0 and up to 8192")?;
            let mode = r.mode.clone().unwrap_or_else(|| "raise".into());
            if !matches!(mode.as_str(), "raise" | "lower" | "smooth" | "flatten" | "paint") {
                return Err(format!("brush: mode raise, lower, smooth, flatten or paint, not {mode}"));
            }
            let strength = r.strength.unwrap_or(if matches!(mode.as_str(), "raise" | "lower") { 16.0 } else { 0.5 });
            let ids: Vec<u64> = {
                let t = world.resource::<crate::terrain::Terrain>();
                t.patches.iter().filter(|p| p.floor() && p.lo[0] <= c[0] + rad && p.hi[0] >= c[0] - rad && p.lo[1] <= c[1] + rad && p.hi[1] >= c[1] - rad).map(|p| p.solid).collect()
            };
            refuse_held(world, &ids)?;
            let touched = {
                let mut t = world.resource_mut::<crate::terrain::Terrain>();
                t.links();
                let level = match (mode.as_str(), r.level) {
                    ("flatten", Some(l)) => l,
                    ("flatten", None) => t.height_at(c[0], c[1], 1e6).ok_or("flatten: no ground under the centre; give level")?,
                    _ => r.level.unwrap_or(255.0),
                };
                brush_patches(&mut t.patches, c, rad, &mode, strength, level)?
            };
            if touched.is_empty() {
                return Err("no ground face under the brush".into());
            }
            write_ground(world, touched, "Рельеф", mode != "paint", mode == "paint")
        }
        o => Err(format!("ground_edit: op is create, heights or brush, not {o}")),
    }
}

/// The brush applied to every floor face it reaches. Returns the faces it changed.
pub fn brush_patches(patches: &mut [crate::terrain::Patch], c: [f64; 2], rad: f64, mode: &str, strength: f64, level: f64) -> Result<BTreeSet<usize>, String> {
    let mut touched = BTreeSet::new();
    for (pi, p) in patches.iter_mut().enumerate() {
        if !p.floor() || p.lo[0] > c[0] + rad || p.hi[0] < c[0] - rad || p.lo[1] > c[1] + rad || p.hi[1] < c[1] - rad {
            continue;
        }
        let n = p.n;
        let before: Vec<f64> = p.pos.iter().map(|v| v[2]).collect();
        let mut any = false;
        for k in 0..n * n {
            let v = p.pos[k];
            let w = falloff(((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt(), rad);
            if w <= 0.0 {
                continue;
            }
            let f = (strength * w).clamp(0.0, 1.0);
            match mode {
                "raise" => p.set_z(k, v[2] + strength * w),
                "lower" => p.set_z(k, v[2] - strength * w),
                "flatten" => p.set_z(k, v[2] + (level - v[2]) * f),
                "smooth" => {
                    let (r, col) = (k / n, k % n);
                    let mut sum = 0.0;
                    let mut cnt = 0.0;
                    for (dr, dc) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                        let (rr, cc) = (r as i64 + dr, col as i64 + dc);
                        if rr >= 0 && cc >= 0 && (rr as usize) < n && (cc as usize) < n {
                            sum += before[rr as usize * n + cc as usize];
                            cnt += 1.0;
                        }
                    }
                    if cnt > 0.0 {
                        p.set_z(k, v[2] + (sum / cnt - v[2]) * f);
                    }
                }
                "paint" => p.alpha[k] = (p.alpha[k] + (level.clamp(0.0, 255.0) - p.alpha[k]) * f).clamp(0.0, 255.0),
                o => return Err(format!("brush: mode raise, lower, smooth, flatten or paint, not {o}")),
            }
            any = true;
        }
        if any {
            p.bounds();
            touched.insert(pi);
        }
    }
    Ok(touched)
}

/// Writes changed ground faces back into their brushes as one undo step; on a refusal the faces are read again
/// from the map, so what is shown stays what is there.
/// The faces an edit of `changed` ends up changing once the seams are closed again.
pub fn ground_final(t: &mut crate::terrain::Terrain, changed: &BTreeSet<usize>, shape: bool, paint: bool, pairs: &[crate::paint::Pair]) -> BTreeSet<usize> {
    let mut all = changed.clone();
    if shape {
        all.extend(t.close_seams(changed));
    }
    if paint {
        let of = |m: &str| crate::paint::pair_of(pairs, m).map(|q| (q.a.clone(), q.b.clone()));
        all.extend(t.weld_alpha(changed, &of));
    }
    all
}

/// `shape`: heights changed, so the neighbours' borders follow; `paint`: alphas changed, so the blend is evened
/// out across the seams. Everything that ends up changed, neighbours included, is checked against «Онлайн» holds
/// before anything is written.
fn write_ground(world: &mut World, changed: BTreeSet<usize>, label: &str, shape: bool, paint: bool) -> ActionResult {
    let pairs: Vec<crate::paint::Pair> = world.get_resource::<crate::paint::Palette>().map(|p| p.pairs.clone()).unwrap_or_default();
    let touched = ground_final(&mut world.resource_mut::<crate::terrain::Terrain>(), &changed, shape, paint, &pairs);
    let mut by_solid: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    {
        let t = world.resource::<crate::terrain::Terrain>();
        for &pi in &touched {
            by_solid.entry(t.patches[pi].solid).or_default().push(pi);
        }
    }
    let ids: Vec<u64> = by_solid.keys().copied().collect();
    if let Err(e) = refuse_held(world, &ids) {
        crate::terrain::changed(world, &ids);
        return Err(e);
    }
    let solids: Vec<_> = {
        let t = world.resource::<crate::terrain::Terrain>();
        let ed = world.resource::<Editor>();
        by_solid
            .iter()
            .filter_map(|(sid, list)| {
                let mut text = ed.doc.solid(*sid)?.to_string();
                for &pi in list {
                    text = crate::sculpt::write_patch(&text, &t.patches[pi]);
                }
                let before = ed.doc.solid(*sid)?;
                (text != before).then(|| Some((*sid, Some(text), ed.doc.solid_owner(*sid)?.clone()))).flatten()
            })
            .collect()
    };
    if solids.is_empty() {
        crate::terrain::changed(world, &ids);
        return Ok(json!({"changed_faces": 0, "message": "nothing changed in the map: painting needs a ground material that blends two textures, and heights must differ from what is there"}));
    }
    let written: BTreeSet<u64> = solids.iter().map(|s| s.0).collect();
    if let Err(e) = editor::apply_mixed(world, label, Vec::new(), solids) {
        crate::terrain::changed(world, &ids);
        return Err(e);
    }
    let t = world.resource::<crate::terrain::Terrain>();
    let faces: Vec<Value> = touched.iter().filter_map(|&pi| t.patches.get(pi)).filter(|p| written.contains(&p.solid)).map(|p| json!({"brush": p.solid, "side": p.side, "min": r2v(p.lo), "max": r2v(p.hi)})).collect();
    Ok(json!({"changed_faces": faces.len(), "faces": faces, "undo": "one step: undo"}))
}

// ------------------------------------------------------------------------------------------ tool descriptions

/// Name, description and argument schema of every command here, for the assistant's tool list.
// ------------------------------------------------------------------------------------------ what makes the map slow

use crate::opt::hidden::Look;

/// A thing as the optimisation report needs it, copied off the map for the worker.
#[derive(Clone, Debug, Default)]
pub struct OptThing {
    pub id: u64,
    pub class: String,
    pub model: Option<String>,
    pub at: V3,
    pub ang: V3,
    pub lo: V3,
    pub hi: V3,
    /// Model size times the copy's scale, units; 0 when unknown.
    pub size: f64,
    pub tris: usize,
    pub fade: bool,
    /// Named or parented: may be a moving part the map's logic drives.
    pub busy: bool,
    pub light: Option<OptLight>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct OptLight {
    pub radius: f64,
    pub estimated: bool,
    pub dynamic: bool,
    pub shadows: bool,
    /// A named light the map switches: each one costs a lightmap page of its own on the faces it reaches.
    pub switchable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct OptPatch {
    pub solid: u64,
    pub side: usize,
    pub power: u32,
    pub n: usize,
    pub pos: Vec<V3>,
    pub alpha: Vec<f64>,
    /// The flat face's corners at vertex 0, n-1 and n*(n-1): the grid's frame.
    pub frame: [V3; 3],
    pub lo: V3,
    pub hi: V3,
    pub floor: bool,
}

#[derive(Default)]
pub struct OptInput {
    pub rev: (u64, u64),
    pub solids: Vec<crate::opt::detail::SolidIn>,
    pub things: Vec<OptThing>,
    pub patches: Vec<OptPatch>,
    pub overlay_sides: HashSet<u64>,
    pub decals: Vec<V3>,
    pub leak: Vec<V3>,
    /// Props the editor's «Модели» fixes would make static / take the shadow from.
    pub still: Vec<u64>,
    pub shadows: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    World,
    Detail,
    Entity,
}

#[derive(Clone, Debug)]
pub struct OptBlock {
    pub id: u64,
    pub role: Role,
    pub class: Option<String>,
    pub lo: V3,
    pub hi: V3,
    pub sides: usize,
    /// Some side is drawn opaque; none is a tool texture, glass or water.
    pub solid: bool,
    pub water: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct OverPair {
    /// The block that is spare (inside, twin) or goes into the other.
    pub a: u64,
    pub b: u64,
    pub what: &'static str,
    pub vol: f64,
    pub lo: V3,
    pub hi: V3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceHit {
    pub brush: u64,
    pub side: usize,
    pub area: f64,
    pub at: V3,
    pub scale: f64,
}

#[derive(Clone, Debug, Default)]
pub struct OptPatchInfo {
    pub solid: u64,
    pub side: usize,
    pub power: u32,
    pub lo: V3,
    pub hi: V3,
    pub lower: bool,
    pub hidden: bool,
}

/// What the worker found on the whole map; requests filter it by region and ids.
#[derive(Default)]
pub struct Analysis {
    pub rev: (u64, u64),
    pub ms: u64,
    pub main_ms: u64,
    pub blocks: Vec<OptBlock>,
    pub pairs: Vec<OverPair>,
    pub hidden: Vec<FaceHit>,
    pub covered: Vec<FaceHit>,
    pub buried: Vec<FaceHit>,
    pub void: Vec<FaceHit>,
    pub fine_lightmap: Vec<FaceHit>,
    pub luxels: f64,
    pub hint: Vec<FaceHit>,
    pub detail_cands: Vec<(u64, V3, V3)>,
    pub slanted: Vec<(u64, V3, V3)>,
    pub detail_leak: Vec<(u64, V3, V3)>,
    pub things: Vec<OptThing>,
    pub in_block: Vec<(u64, u64)>,
    pub under_ground: Vec<(u64, f64)>,
    pub thing_twins: Vec<(u64, u64)>,
    pub no_fade: Vec<u64>,
    pub light_crowd: HashMap<u64, Vec<u64>>,
    pub patches: Vec<OptPatchInfo>,
    pub open_share: Option<f64>,
    pub still: Vec<u64>,
    pub shadows: Vec<u64>,
}

fn cells2(lo: V3, hi: V3, cell: f64) -> impl Iterator<Item = (i32, i32)> {
    let c = move |v: f64| (v / cell).floor() as i32;
    let (x0, x1, y0, y1) = (c(lo[0]), c(hi[0]), c(lo[1]), c(hi[1]));
    (x0..=x1).flat_map(move |x| (y0..=y1).map(move |y| (x, y)))
}

/// Boxes by the cells of a flat grid they cover.
struct Grid2 {
    cell: f64,
    map: HashMap<(i32, i32), Vec<usize>>,
}

impl Grid2 {
    fn new(cell: f64, boxes: impl Iterator<Item = (usize, V3, V3)>) -> Grid2 {
        let mut map: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, lo, hi) in boxes {
            for c in cells2(lo, hi, cell) {
                map.entry(c).or_default().push(i);
            }
        }
        Grid2 { cell, map }
    }

    fn near(&self, lo: V3, hi: V3) -> Vec<usize> {
        let mut v: Vec<usize> = cells2(lo, hi, self.cell).flat_map(|c| self.map.get(&c).into_iter().flatten().copied()).collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

fn inside_planes(planes: &[(V3, f64)], p: V3, margin: f64) -> bool {
    planes.iter().all(|(n, d)| dot(*n, p) - d <= margin)
}

/// Ground height under a point from the floor faces: the highest one there.
struct GroundAt<'a> {
    patches: &'a [OptPatch],
    grid: Grid2,
}

impl<'a> GroundAt<'a> {
    fn new(patches: &'a [OptPatch]) -> GroundAt<'a> {
        let grid = Grid2::new(512.0, patches.iter().enumerate().filter(|(_, p)| p.floor).map(|(i, p)| (i, p.lo, p.hi)));
        GroundAt { patches, grid }
    }

    fn z(&self, x: f64, y: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for i in self.grid.near([x, y, 0.0], [x, y, 0.0]) {
            let p = &self.patches[i];
            let [o, a, b] = p.frame;
            let (u, v) = ([a[0] - o[0], a[1] - o[1]], [b[0] - o[0], b[1] - o[1]]);
            let det = u[0] * v[1] - u[1] * v[0];
            if det.abs() < 1e-6 || p.n < 2 {
                continue;
            }
            let q = [x - o[0], y - o[1]];
            let s = (q[0] * v[1] - q[1] * v[0]) / det;
            let t = (u[0] * q[1] - u[1] * q[0]) / det;
            if !(-1e-3..=1.0 + 1e-3).contains(&s) || !(-1e-3..=1.0 + 1e-3).contains(&t) {
                continue;
            }
            let m = (p.n - 1) as f64;
            let (c, r) = ((s.clamp(0.0, 1.0) * m), (t.clamp(0.0, 1.0) * m));
            let (c0, r0) = ((c.floor() as usize).min(p.n - 2), (r.floor() as usize).min(p.n - 2));
            let (fc, fr) = (c - c0 as f64, r - r0 as f64);
            let z = |r: usize, c: usize| p.pos.get(r * p.n + c).map_or(0.0, |v| v[2]);
            let h = (z(r0, c0) * (1.0 - fc) + z(r0, c0 + 1) * fc) * (1.0 - fr) + (z(r0 + 1, c0) * (1.0 - fc) + z(r0 + 1, c0 + 1) * fc) * fr;
            best = Some(best.map_or(h, |b: f64| b.max(h)));
        }
        best
    }
}

/// Whether every second row and column of the grid could go without moving a vertex more than a unit or its
/// paint more than 8 of 255: the rule the editor's «Облегчить рельеф» uses for one step.
pub fn patch_could_lower(p: &OptPatch) -> bool {
    if p.power < 3 || p.pos.len() != p.n * p.n {
        return false;
    }
    let n = p.n;
    let between = |i: usize| if i % 2 == 0 { (i, i, 0.0) } else { (i - 1, i + 1, 0.5) };
    for r in 0..n {
        for c in 0..n {
            if r % 2 == 0 && c % 2 == 0 {
                continue;
            }
            let (r0, r1, fr) = between(r);
            let (c0, c1, fc) = between(c);
            let at = |r: usize, c: usize| p.pos[r * n + c];
            let mix = |a: V3, b: V3, f: f64| add(mul(a, 1.0 - f), mul(b, f));
            let want = mix(mix(at(r0, c0), at(r0, c1), fc), mix(at(r1, c0), at(r1, c1), fc), fr);
            if len(sub(at(r, c), want)) > 1.0 {
                return false;
            }
            if p.alpha.len() == n * n {
                let al = |r: usize, c: usize| p.alpha[r * n + c];
                let a = (al(r0, c0) * (1.0 - fc) + al(r0, c1) * fc) * (1.0 - fr) + (al(r1, c0) * (1.0 - fc) + al(r1, c1) * fc) * fr;
                if (al(r, c) - a).abs() > 8.0 {
                    return false;
                }
            }
        }
    }
    true
}

/// How far a light reaches: its own zero-light distance when set, else an estimate from the brightness.
fn light_reach(e: &crate::doc::Ent) -> (f64, bool) {
    let num = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v > 0.0);
    if let Some(z) = num("_zero_percent_distance") {
        return (z, false);
    }
    if let Some(f) = num("_fifty_percent_distance") {
        return (f * 2.0, true);
    }
    if let Some(d) = num("distance").or_else(|| num("_distance")) {
        return (d, false);
    }
    let b = e.get("_light").and_then(|v| v.split_whitespace().nth(3)).and_then(|v| v.parse::<f64>().ok()).unwrap_or(200.0).max(1.0);
    // quadratic falloff down to about one step of 255
    (b.sqrt() * 16.0, true)
}

fn is_prop_class(c: &str) -> bool {
    c.starts_with("prop_") && c != "prop_door_rotating"
}

/// The worker's part: everything found on the whole map. `look` says how a material hides, `water` whether it
/// is water.
pub fn analyse(inp: OptInput, look: &dyn Fn(&str) -> Look, water: &dyn Fn(&str) -> bool) -> Analysis {
    use crate::opt::overlap::{self, Convex};
    let t0 = std::time::Instant::now();
    let mut lap: Vec<(&str, u128)> = Vec::new();
    let mut a = Analysis { rev: inp.rev, still: inp.still.clone(), shadows: inp.shadows.clone(), ..Default::default() };
    let mat_of = |kv: &Vec<(String, String)>| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| v.to_ascii_lowercase()).unwrap_or_default();

    // blocks
    let mut cvs: Vec<Option<Convex>> = Vec::new();
    let mut kvs_all: Vec<Vec<Vec<(String, String)>>> = Vec::new();
    for s in &inp.solids {
        if crate::brushedit::has_disp(&s.text) {
            continue;
        }
        let Some(cv) = Convex::of_text(&s.text) else { continue };
        let kvs = crate::brushedit::side_kvs(&s.text);
        let looks: Vec<Look> = kvs.iter().map(|kv| look(&mat_of(kv))).collect();
        let role = match s.class.as_deref() {
            None => Role::World,
            Some("func_detail") => Role::Detail,
            Some(_) => Role::Entity,
        };
        let wet = kvs.iter().any(|kv| water(&mat_of(kv)));
        a.blocks.push(OptBlock {
            id: s.id,
            role,
            class: s.class.clone(),
            lo: cv.lo,
            hi: cv.hi,
            sides: cv.faces.len(),
            solid: looks.iter().all(|l| *l != Look::Other) && looks.iter().any(|l| *l == Look::Solid),
            water: wet,
        });
        cvs.push(Some(cv));
        kvs_all.push(kvs);
    }
    let bgrid = Grid2::new(256.0, a.blocks.iter().enumerate().map(|(i, b)| (i, b.lo, b.hi)));
    let walls: Vec<usize> = (0..a.blocks.len()).filter(|i| a.blocks[*i].solid && a.blocks[*i].role != Role::Entity).collect();
    let is_wall: HashSet<usize> = walls.iter().copied().collect();

    lap.push(("parse", t0.elapsed().as_millis()));
    // blocks in blocks: world and func_detail, opaque ones
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for &i in &walls {
        let b = &a.blocks[i];
        for j in bgrid.near(b.lo, b.hi) {
            if j <= i || !is_wall.contains(&j) || !seen.insert((i, j)) {
                continue;
            }
            let (Some(ci), Some(cj)) = (&cvs[i], &cvs[j]) else { continue };
            let Some(c) = ci.common(cj) else { continue };
            let (ai, aj) = (a.blocks[i].id, a.blocks[j].id);
            let (hi_, hj) = (ci.holds(cj), cj.holds(ci));
            let (what, x, y) = match (hi_, hj) {
                (true, true) => ("twin", aj.max(ai), aj.min(ai)),
                (true, false) => ("inside", aj, ai),
                (false, true) => ("inside", ai, aj),
                // the smaller block is the one that goes into the other
                _ if ci.vol <= cj.vol => ("into", ai, aj),
                _ => ("into", aj, ai),
            };
            a.pairs.push(OverPair { a: x, b: y, what, vol: c.vol, lo: c.lo, hi: c.hi });
        }
    }

    lap.push(("pairs", t0.elapsed().as_millis()));
    // faces nobody sees and how the lightmap is spent on them
    let ground = GroundAt::new(&inp.patches);
    let (mut wlo, mut whi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for b in a.blocks.iter().filter(|b| b.role == Role::World) {
        for k in 0..3 {
            wlo[k] = wlo[k].min(b.lo[k]);
            whi[k] = whi[k].max(b.hi[k]);
        }
    }
    for (i, b) in a.blocks.iter().enumerate() {
        let Some(cv) = &cvs[i] else { continue };
        let kvs = &kvs_all[i];
        for (k, poly) in &cv.faces {
            let s = cv.side[*k];
            let Some(kv) = kvs.get(s) else { continue };
            let m = mat_of(kv);
            let n = cv.planes[*k].0;
            let ar = overlap::area(poly);
            let mut at = [0.0; 3];
            for p in poly {
                at = add(at, *p);
            }
            at = mul(at, 1.0 / poly.len().max(1) as f64);
            let scale = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("lightmapscale")).and_then(|(_, v)| v.trim().parse::<f64>().ok()).filter(|v| *v > 0.0).unwrap_or(16.0);
            let hit = FaceHit { brush: b.id, side: s, area: ar, at: r2v(at), scale };
            if m == "tools/toolshint" || m == "tools/toolsskip" {
                a.hint.push(hit.clone());
                continue;
            }
            if look(&m) != Look::Solid {
                continue;
            }
            if b.role != Role::Entity {
                a.luxels += (ar / (scale * scale)).ceil();
            }
            if scale < 16.0 && ar > 128.0 * 128.0 {
                a.fine_lightmap.push(hit.clone());
            }
            if b.role == Role::World && (0..3).any(|ax| (n[ax] > 0.999 && (at[ax] - whi[ax]).abs() < 1.0) || (n[ax] < -0.999 && (at[ax] - wlo[ax]).abs() < 1.0)) {
                a.void.push(hit.clone());
                continue;
            }
            if n[2] < -0.9 && b.role != Role::Entity {
                if let Some(g) = ground.z(at[0], at[1]) {
                    if at[2] <= g + 1.0 {
                        a.buried.push(hit);
                    }
                }
            }
        }
    }
    lap.push(("faces", t0.elapsed().as_millis()));
    // Only a world face that func_detail covers is offered. Each world block with detail beside it is scanned with
    // its neighbours alone, and only when they could cover one of its faces at all: one scan of the whole map clips
    // a big floor slab against every block standing on it.
    let hb = crate::opt::hidden::brushes_from(&inp.solids);
    let hb_at: HashMap<u64, usize> = hb.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
    let cover = |j: usize| a.blocks[j].solid && a.blocks[j].role != Role::Entity;
    for (i, b) in a.blocks.iter().enumerate() {
        let Some(cv) = &cvs[i] else { continue };
        if b.role != Role::World || !b.solid || !hb_at.contains_key(&b.id) {
            continue;
        }
        let near: Vec<usize> = bgrid.near(sub(b.lo, [1.0; 3]), add(b.hi, [1.0; 3])).into_iter().filter(|j| *j != i && cover(*j) && boxes_touch((a.blocks[*j].lo, a.blocks[*j].hi), (b.lo, b.hi), 1.0)).collect();
        if !near.iter().any(|j| a.blocks[*j].role == Role::Detail) {
            continue;
        }
        let could = cv.faces.iter().any(|(k, poly)| {
            let n = cv.planes[*k].0;
            let ax = (0..3).max_by(|x, y| n[*x].abs().total_cmp(&n[*y].abs())).unwrap_or(2);
            let (u, v) = ((ax + 1) % 3, (ax + 2) % 3);
            let (lo, hi) = bounds_of(poly);
            let plane = (lo[ax] + hi[ax]) * 0.5;
            let need = crate::opt::overlap::area(poly) * n[ax].abs();
            let got: f64 = near
                .iter()
                .map(|j| &a.blocks[*j])
                .filter(|o| o.lo[ax] <= plane + 1.0 && o.hi[ax] >= plane - 1.0)
                .map(|o| (o.hi[u].min(hi[u]) - o.lo[u].max(lo[u])).max(0.0) * (o.hi[v].min(hi[v]) - o.lo[v].max(lo[v])).max(0.0))
                .sum();
            got >= need * 0.99
        });
        if !could {
            continue;
        }
        let part: Vec<crate::opt::hidden::BrushIn> = std::iter::once(b.id)
            .chain(near.iter().map(|j| a.blocks[*j].id))
            .filter_map(|id| hb_at.get(&id).map(|k| &hb[*k]))
            .map(|x| crate::opt::hidden::BrushIn { id: x.id, kind: x.kind, text: x.text.clone() })
            .collect();
        for f in crate::opt::hidden::scan(&part, look, &inp.overlay_sides, &inp.decals).found.into_iter().filter(|f| f.brush == b.id) {
            let (lo, hi) = bounds_of(&f.poly);
            a.hidden.push(FaceHit { brush: f.brush, side: f.side, area: f.area, at: r2v(mul(add(lo, hi), 0.5)), scale: 16.0 });
        }
    }
    lap.push(("hidden", t0.elapsed().as_millis()));
    let (bl, _) = overlap::blocks(&overlap::blocks_from(&inp.solids), look);
    for (id, s) in overlap::covered_sides(&bl, look) {
        let Some(b) = bl.iter().find(|b| b.id == id) else { continue };
        let Some((_, poly)) = b.cv.faces.iter().find(|(k, _)| b.cv.side[*k] == s) else { continue };
        let (lo, hi) = bounds_of(poly);
        a.covered.push(FaceHit { brush: id, side: s, area: overlap::area(poly), at: r2v(mul(add(lo, hi), 0.5)), scale: 16.0 });
    }

    lap.push(("covered", t0.elapsed().as_millis()));
    // what cuts visibility for nothing, and detail that may be sealing
    let cands = crate::opt::detail::candidates_in(&inp.solids, look);
    let cand_ids: HashSet<u64> = cands.iter().map(|c| c.id).collect();
    a.detail_cands = cands.iter().map(|c| (c.id, c.lo, c.hi)).collect();
    for (i, b) in a.blocks.iter().enumerate() {
        let Some(cv) = &cvs[i] else { continue };
        if b.role != Role::World || !b.solid || cand_ids.contains(&b.id) {
            continue;
        }
        let size = sub(b.hi, b.lo);
        let slanted = cv.planes.iter().any(|(n, _)| n.iter().all(|c| c.abs() < 0.999));
        if slanted && size.iter().all(|s| *s <= 512.0) {
            a.slanted.push((b.id, b.lo, b.hi));
        }
    }
    if !inp.leak.is_empty() {
        let mut pts: Vec<V3> = Vec::new();
        for w in inp.leak.windows(2) {
            let d = len(sub(w[1], w[0]));
            let steps = (d / 16.0).ceil().max(1.0) as usize;
            for k in 0..=steps {
                pts.push(add(w[0], mul(sub(w[1], w[0]), k as f64 / steps as f64)));
            }
        }
        for b in a.blocks.iter().filter(|b| b.role == Role::Detail) {
            if pts.iter().any(|p| (0..3).all(|k| p[k] >= b.lo[k] - 32.0 && p[k] <= b.hi[k] + 32.0)) {
                a.detail_leak.push((b.id, b.lo, b.hi));
            }
        }
    }

    lap.push(("detail", t0.elapsed().as_millis()));
    // things
    let mut twins: HashMap<(String, String, [i64; 3], [i64; 3]), u64> = HashMap::new();
    let mut things = inp.things;
    things.sort_by_key(|t| t.id);
    for t in &things {
        let c = mul(add(t.lo, t.hi), 0.5);
        if t.light.is_none() {
            for j in bgrid.near(c, c) {
                let b = &a.blocks[j];
                if b.role == Role::Entity || !b.solid {
                    continue;
                }
                if let Some(cv) = &cvs[j] {
                    if inside_planes(&cv.planes, c, -1.0) {
                        a.in_block.push((t.id, b.id));
                        break;
                    }
                }
            }
            if t.hi[2] > t.lo[2] {
                if let Some(g) = ground.z(c[0], c[1]) {
                    if t.hi[2] < g - 1.0 {
                        a.under_ground.push((t.id, r2(g - t.hi[2])));
                    }
                }
            }
        }
        let key = (
            t.class.clone(),
            t.model.clone().unwrap_or_default(),
            [0, 1, 2].map(|k| (t.at[k] * 2.0).round() as i64),
            [0, 1, 2].map(|k| t.ang[k].rem_euclid(360.0).round() as i64 % 360),
        );
        match twins.get(&key) {
            Some(first) => a.thing_twins.push((t.id, *first)),
            None => {
                twins.insert(key, t.id);
            }
        }
        if is_prop_class(&t.class) && !t.fade && !t.busy && crate::opt::props::fade_for(t.size as f32).is_some() {
            a.no_fade.push(t.id);
        }
    }
    lap.push(("things", t0.elapsed().as_millis()));
    let lights: Vec<&OptThing> = things.iter().filter(|t| t.light.is_some()).collect();
    let lgrid = Grid2::new(512.0, lights.iter().enumerate().map(|(i, t)| {
        let r = t.light.map_or(0.0, |l| l.radius.min(4096.0));
        (i, sub(t.at, [r; 3]), add(t.at, [r; 3]))
    }));
    for (i, t) in lights.iter().enumerate() {
        let ri = t.light.map_or(0.0, |l| l.radius);
        let near: Vec<u64> = lgrid
            .near(t.at, t.at)
            .into_iter()
            .filter(|j| *j != i)
            .filter(|j| {
                let o = lights[*j];
                let rj = o.light.map_or(0.0, |l| l.radius);
                len(sub(o.at, t.at)) < ri.min(rj)
            })
            .map(|j| lights[j].id)
            .collect();
        if !near.is_empty() {
            a.light_crowd.insert(t.id, near);
        }
    }

    lap.push(("lights", t0.elapsed().as_millis()));
    // ground
    for p in &inp.patches {
        let mut hidden = !p.pos.is_empty();
        if hidden {
            let near = bgrid.near(p.lo, p.hi);
            hidden = p.pos.iter().all(|v| near.iter().any(|j| a.blocks[*j].solid && a.blocks[*j].role != Role::Entity && cvs[*j].as_ref().is_some_and(|cv| inside_planes(&cv.planes, *v, 0.5))));
        }
        a.patches.push(OptPatchInfo { solid: p.solid, side: p.side, power: p.power, lo: p.lo, hi: p.hi, lower: patch_could_lower(p), hidden });
    }

    lap.push(("ground", t0.elapsed().as_millis()));
    // how open the map is: the share of its ground plan no tall wall stands on
    if whi[0] > wlo[0] && whi[1] > wlo[1] {
        let cell = ((whi[0] - wlo[0]).max(whi[1] - wlo[1]) / 200.0).max(128.0);
        let tall = Grid2::new(cell, walls.iter().filter(|i| a.blocks[**i].hi[2] - a.blocks[**i].lo[2] >= 96.0 && a.blocks[**i].role == Role::World).map(|i| (*i, a.blocks[*i].lo, a.blocks[*i].hi)));
        let (nx, ny) = (((whi[0] - wlo[0]) / cell).ceil() as usize, ((whi[1] - wlo[1]) / cell).ceil() as usize);
        let (mut open, mut all) = (0usize, 0usize);
        for x in 0..nx {
            for y in 0..ny {
                let p = [wlo[0] + (x as f64 + 0.5) * cell, wlo[1] + (y as f64 + 0.5) * cell, 0.0];
                let Some(g) = ground.z(p[0], p[1]) else { continue };
                all += 1;
                let shut = tall.near(p, p).iter().any(|i| {
                    let b = &a.blocks[*i];
                    b.lo[0] <= p[0] && p[0] <= b.hi[0] && b.lo[1] <= p[1] && p[1] <= b.hi[1] && b.hi[2] > g + 64.0
                });
                if !shut {
                    open += 1;
                }
            }
        }
        if all > 0 {
            a.open_share = Some(r2(open as f64 / all as f64));
        }
    }
    a.things = things;
    lap.push(("open", t0.elapsed().as_millis()));
    a.ms = t0.elapsed().as_millis() as u64;
    crate::wlog!("assistant map analysis: {} blocks, {} things, {} ms; by stage (ms from start) {:?}", a.blocks.len(), a.things.len(), a.ms, lap);
    a
}

// ------------------------------------------------------------------------------------------ the report job

struct OptJob {
    key: (u64, u64),
    started: std::time::Instant,
    main_ms: u64,
    slot: std::sync::Arc<std::sync::Mutex<Option<Analysis>>>,
}

#[derive(Default)]
struct OptCache {
    done: Option<std::sync::Arc<Analysis>>,
    job: Option<OptJob>,
}

fn opt_cache() -> &'static std::sync::Mutex<OptCache> {
    static C: std::sync::OnceLock<std::sync::Mutex<OptCache>> = std::sync::OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(OptCache::default()))
}

/// Overlay sides and decal points: a hidden face under one of them stays drawn.
fn marks(doc: &crate::doc::Doc) -> (HashSet<u64>, Vec<V3>) {
    let mut sides = HashSet::new();
    let mut decals = Vec::new();
    for (_, e) in doc.points() {
        let c = e.class().to_ascii_lowercase();
        if c == "info_overlay" || c == "info_overlay_transition" {
            for k in ["sides", "sides2"] {
                if let Some(v) = e.get(k) {
                    sides.extend(v.split_whitespace().filter_map(|s| s.parse::<u64>().ok()));
                }
            }
        } else if c == "infodecal" {
            if let Some(o) = e.vec3("origin") {
                decals.push([o[0] as f64, o[1] as f64, o[2] as f64]);
            }
        }
    }
    (sides, decals)
}

/// The map copied off for the worker. Runs on the main thread: model facts may need loading.
fn opt_input(world: &mut World) -> Result<OptInput, String> {
    let facts = crate::opt::props::facts(world);
    let boxes: HashMap<u64, (V3, V3)> = things(world).into_iter().map(|t| (t.id, (t.lo, t.hi))).collect();
    let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
    let doc = &ed.doc;
    let (overlay_sides, decals) = marks(doc);
    let mut out = OptInput {
        rev: (doc.epoch, ed.revision),
        solids: crate::opt::detail::solids_of(doc),
        overlay_sides,
        decals,
        leak: crate::leak::get().map(|t| t.pts).unwrap_or_default(),
        still: crate::opt::props::changes(doc, &facts, crate::opt::props::Kind::Static).into_iter().map(|c| c.0).collect(),
        shadows: crate::opt::props::changes(doc, &facts, crate::opt::props::Kind::Shadows).into_iter().map(|c| c.0).collect(),
        ..Default::default()
    };
    for (id, e) in doc.points() {
        let class = e.class().to_ascii_lowercase();
        let at = e.vec3("origin").map_or([0.0; 3], |v| [v[0] as f64, v[1] as f64, v[2] as f64]);
        let ang = e.vec3("angles").map_or([0.0; 3], |v| [v[0] as f64, v[1] as f64, v[2] as f64]);
        let model = e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".mdl")).map(crate::vfs::normalize);
        let f = model.as_ref().and_then(|m| facts.get(m)).copied().unwrap_or_default();
        let set = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).is_some_and(|v| v != 0.0);
        let pos = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).is_some_and(|v| v > 0.0);
        let named = |k: &str| e.get(k).is_some_and(|v| !v.trim().is_empty());
        let light = is_light(&class).then(|| {
            let (radius, estimated) = light_reach(e);
            let dynamic = class == "light_dynamic" || class == "env_projectedtexture" || class == "point_spotlight";
            let shadows = class == "env_projectedtexture" && e.get("enableshadows").is_some_and(|v| v.trim() == "1");
            let switchable = (class == "light" || class == "light_spot") && named("targetname");
            OptLight { radius, estimated, dynamic, shadows, switchable }
        });
        let (lo, hi) = boxes.get(&id).copied().unwrap_or((at, at));
        out.things.push(OptThing {
            id,
            class,
            model,
            at,
            ang,
            lo,
            hi,
            size: (f.size * editor::ent_scale(e)) as f64,
            tris: f.tris,
            // -1 is Hammer's "no fade"
            fade: pos("fademaxdist") || pos("fademindist") || set("screenspacefade"),
            busy: named("targetname") || named("parentname"),
            light,
        });
    }
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        for p in &t.patches {
            let n = p.n;
            let frame = if p.flat.len() == n * n && n >= 2 { [p.flat[0], p.flat[n - 1], p.flat[n * (n - 1)]] } else { [[0.0; 3]; 3] };
            out.patches.push(OptPatch { solid: p.solid, side: p.side, power: p.power, n, pos: p.pos.clone(), alpha: p.alpha.clone(), frame, lo: p.lo, hi: p.hi, floor: p.floor() });
        }
    }
    Ok(out)
}

fn start_analysis(world: &mut World, key: (u64, u64)) -> Result<(), String> {
    let t = std::time::Instant::now();
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("the game's content is not read yet")?;
    let inp = opt_input(world)?;
    let main_ms = t.elapsed().as_millis() as u64;
    let slot = std::sync::Arc::new(std::sync::Mutex::new(None));
    let put = slot.clone();
    std::thread::Builder::new()
        .name("wfedit-assist-opt".into())
        .spawn(move || {
            let mut mats: HashMap<String, (Look, bool)> = HashMap::new();
            for s in &inp.solids {
                for kv in crate::brushedit::side_kvs(&s.text) {
                    let Some((_, m)) = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")) else { continue };
                    let m = m.to_ascii_lowercase();
                    if !mats.contains_key(&m) {
                        let l = crate::opt::hidden::look_of(&vfs, &m);
                        let w = crate::material::resolve(&vfs, &crate::vfs::normalize(&m)).shader.to_ascii_lowercase().contains("water");
                        mats.insert(m, (l, w));
                    }
                }
            }
            let mut a = analyse(inp, &|m| mats.get(m).map_or(Look::Other, |x| x.0), &|m| mats.get(m).is_some_and(|x| x.1));
            a.main_ms = main_ms;
            *put.lock().unwrap() = Some(a);
        })
        .map_err(|e| e.to_string())?;
    opt_cache().lock().unwrap().job = Some(OptJob { key, started: std::time::Instant::now(), main_ms, slot });
    Ok(())
}

/// The analysis of the map as it is now, or how long it has been counting.
fn current_analysis(world: &mut World) -> Result<Result<std::sync::Arc<Analysis>, Value>, String> {
    let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
    let key = (ed.doc.epoch, ed.revision);
    {
        let mut c = opt_cache().lock().unwrap();
        let finished = c.job.as_ref().and_then(|j| j.slot.lock().unwrap().take());
        if let Some(a) = finished {
            c.job = None;
            c.done = Some(std::sync::Arc::new(a));
        }
        if let Some(a) = c.done.as_ref().filter(|a| a.rev == key) {
            return Ok(Ok(a.clone()));
        }
        if let Some(j) = c.job.as_ref().filter(|j| j.key == key) {
            let ms = j.started.elapsed().as_millis() as u64;
            return Ok(Err(json!({"busy": true, "counting_ms": ms, "main_ms": j.main_ms, "retry_ms": (ms / 2).clamp(200, 2000), "message": "counting in the background; call again"})));
        }
    }
    start_analysis(world, key)?;
    Ok(Err(json!({"busy": true, "counting_ms": 0, "retry_ms": 300, "message": "counting started in the background; call again"})))
}

// ------------------------------------------------------------------------------------------ optimize_report

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct OptReportReq {
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    /// summary (default) or full.
    #[serde(default)]
    pub detail: Option<String>,
    /// Parts to answer: overlaps, faces, visibility, things, ground, lights, entities, limits, build, density.
    #[serde(default)]
    pub only: Option<Vec<String>>,
    /// Density cell, units.
    #[serde(default)]
    pub cell: Option<f64>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub const OPT_PARTS: [&str; 10] = ["overlaps", "faces", "visibility", "things", "ground", "lights", "entities", "limits", "build", "density"];

struct Finding {
    part: &'static str,
    kind: &'static str,
    severity: &'static str,
    items: Vec<(Value, V3, V3)>,
    why: &'static str,
    fix: String,
    auto: bool,
    extra: Value,
}

fn sev_rank(s: &str) -> u8 {
    match s {
        "error" => 0,
        "warning" => 1,
        _ => 2,
    }
}

/// The findings and counts for what the request looks at.
fn build_findings(a: &Analysis, inside: &dyn Fn(Option<u64>, V3, V3) -> bool) -> (Vec<Finding>, Value) {
    let mut out: Vec<Finding> = Vec::new();
    let mut f = |part, kind, severity, items: Vec<(Value, V3, V3)>, why, fix: String, auto, extra: Value| {
        if !items.is_empty() {
            out.push(Finding { part, kind, severity, items, why, fix, auto, extra });
        }
    };
    let blocks: Vec<&OptBlock> = a.blocks.iter().filter(|b| inside(Some(b.id), b.lo, b.hi)).collect();
    let pair_in = |p: &OverPair| inside(Some(p.a), p.lo, p.hi) || inside(Some(p.b), p.lo, p.hi);
    let pairs: Vec<&OverPair> = a.pairs.iter().filter(|p| pair_in(p)).collect();
    for (what, kind, why, sev) in [
        ("inside", "block_inside", "a block wholly inside another is never seen and holds nothing up; it still costs brushes, sides and planes", "warning"),
        ("twin", "block_twin", "two identical blocks in one place: one is spare, its faces fight (z-fighting) and double the cost", "warning"),
        ("into", "block_into", "blocks going into each other: the hidden part still costs sides and splits faces in the build", "info"),
    ] {
        let items: Vec<(Value, V3, V3)> = pairs.iter().filter(|p| p.what == what).map(|p| (json!({"a": p.a, "b": p.b, "volume": p.vol.round()}), p.lo, p.hi)).collect();
        let vol: f64 = pairs.iter().filter(|p| p.what == what).map(|p| p.vol).sum();
        let sev = if what == "into" && items.len() > 50 { "warning" } else { sev };
        let fix = format!("optimize_fix {{op:\"fix_overlaps\", kind:\"{what}\", ids:[a ...]}}{}", if what == "into" { " trims the hidden part when it is cheap (else paints the buried sides nodraw)" } else { " removes the spare block" });
        f("overlaps", kind, sev, items, why, fix, true, json!({"volume": vol.round()}));
    }
    // the heaviest spots of overlapping blocks
    let mut spots: HashMap<(i32, i32), (usize, f64, HashSet<u64>)> = HashMap::new();
    for p in &pairs {
        let c = mul(add(p.lo, p.hi), 0.5);
        let e = spots.entry(((c[0] / 512.0).floor() as i32, (c[1] / 512.0).floor() as i32)).or_default();
        e.0 += 1;
        e.1 += p.vol;
        e.2.insert(p.a);
        e.2.insert(p.b);
    }
    let mut spots: Vec<_> = spots.into_iter().filter(|(_, v)| v.0 >= 3).collect();
    spots.sort_by(|x, y| y.1.0.cmp(&x.1.0).then(y.1.1.total_cmp(&x.1.1)));
    let items: Vec<(Value, V3, V3)> = spots
        .iter()
        .map(|((x, y), (n, v, ids))| {
            let lo = [*x as f64 * 512.0, *y as f64 * 512.0, 0.0];
            let hi = [lo[0] + 512.0, lo[1] + 512.0, 0.0];
            let mut ids: Vec<u64> = ids.iter().copied().collect();
            ids.sort_unstable();
            (json!({"min": [lo[0], lo[1]], "max": [hi[0], hi[1]], "pairs": n, "volume": v.round(), "blocks": ids}), lo, hi)
        })
        .collect();
    f("overlaps", "overlap_cluster", "info", items, "many blocks overlap in one 512-unit square: usually a pile of copies or a messy join", "optimize_report {only:[\"overlaps\"], min, max} lists them; optimize_fix {op:\"fix_overlaps\", min, max}".into(), true, Value::Null);

    // faces
    let face = |h: &FaceHit| (json!([h.brush, h.side]), h.at, h.at);
    let face_in = |h: &FaceHit| inside(Some(h.brush), h.at, h.at);
    let pick = |v: &[FaceHit]| -> (Vec<(Value, V3, V3)>, f64) { (v.iter().filter(|h| face_in(h)).map(face).collect(), v.iter().filter(|h| face_in(h)).map(|h| h.area).sum()) };
    let (items, ar) = pick(&a.hidden);
    f("faces", "hidden_face", if items.len() > 20 { "warning" } else { "info" }, items, "world faces covered all over by func_detail: the build keeps them (it only drops faces hidden by world), they cost lightmap and draw calls", "optimize_fix {op:\"nodraw_hidden\"} (restorable with opt {op:\"hidden_restore\"}) or paint_faces {faces, material:\"TOOLS/TOOLSNODRAW\"}".into(), true, json!({"area": ar.round()}));
    let (items, ar) = pick(&a.covered);
    f("faces", "covered_detail_face", "info", items, "func_detail sides pressed against or inside other blocks: never seen, still built", "optimize_fix {op:\"fix_overlaps\", kind:\"covered\"} or paint_faces with TOOLS/TOOLSNODRAW".into(), true, json!({"area": ar.round()}));
    let (items, ar) = pick(&a.buried);
    f("faces", "face_on_ground", "info", items, "block bottoms lying on or under the ground: the ground does not seal or cut them, so they are built and lit for nothing", "paint_faces {faces, material:\"TOOLS/TOOLSNODRAW\"}".into(), true, json!({"area": ar.round()}));
    let (items, ar) = pick(&a.void);
    f("faces", "face_to_void", "info", items, "world faces on the outer hull facing out of the map: a sealed map drops them, so they matter only while it leaks; nodraw keeps the texture count down", "paint_faces {faces, material:\"TOOLS/TOOLSNODRAW\"}".into(), true, json!({"area": ar.round()}));
    let items: Vec<(Value, V3, V3)> = a.fine_lightmap.iter().filter(|h| face_in(h)).map(|h| (json!({"face": [h.brush, h.side], "area": h.area.round(), "lightmapscale": h.scale, "luxels": (h.area / (h.scale * h.scale)).ceil()}), h.at, h.at)).collect();
    f("faces", "fine_lightmap", "warning", items, "large faces with a lightmap scale under 16: lightmap memory and build time grow with the square of 16/scale", "face {op:\"set\", lightmapscale:16} on those faces, or 32 on faces far from the player".into(), false, Value::Null);

    // visibility
    let world_in: Vec<&&OptBlock> = blocks.iter().filter(|b| b.role == Role::World).collect();
    let items: Vec<(Value, V3, V3)> = a.detail_cands.iter().filter(|(id, lo, hi)| inside(Some(*id), *lo, *hi)).map(|(id, lo, hi)| (json!(id), *lo, *hi)).collect();
    let sev = if items.len() > 50 { "warning" } else { "info" };
    f("visibility", "detail_candidate", sev, items, "small world blocks (crates, steps, beams) split the map into visibility leaves; as func_detail they look and collide the same and vvis gets faster", "optimize_fix {op:\"to_detail\", ids} (check the map for leaks after: ready {op:\"holes\"})".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.slanted.iter().filter(|(id, lo, hi)| inside(Some(*id), *lo, *hi)).map(|(id, lo, hi)| (json!(id), *lo, *hi)).collect();
    f("visibility", "slanted_world_block", "info", items, "slanted world blocks cut leaves along odd planes and add planes and portals; unless they seal the map they are better as func_detail", "optimize_fix {op:\"to_detail\", ids, force:true} when the block does not seal the map".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.detail_leak.iter().filter(|(id, lo, hi)| inside(Some(*id), *lo, *hi)).map(|(id, lo, hi)| (json!(id), *lo, *hi)).collect();
    f("visibility", "detail_on_leak", "warning", items, "func_detail next to the last build's leak trail: detail never seals, a wall here must be world", "optimize_fix {op:\"to_world\", ids}".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.hint.iter().filter(|h| face_in(h)).map(face).collect();
    let n_hint = items.len();
    let portals: Vec<&&OptBlock> = blocks.iter().filter(|b| b.class.as_deref().is_some_and(|c| c.starts_with("func_areaportal"))).collect();
    let occluders: Vec<&&OptBlock> = blocks.iter().filter(|b| b.class.as_deref() == Some("func_occluder")).collect();
    let clusters: Vec<&&OptBlock> = blocks.iter().filter(|b| b.class.as_deref() == Some("func_viscluster")).collect();
    let vis = json!({
        "hint_faces": n_hint, "areaportal_brushes": portals.len(), "occluder_brushes": occluders.len(), "viscluster_brushes": clusters.len(),
        "world_blocks": world_in.len(), "open_share": a.open_share,
    });
    if a.open_share.is_some_and(|s| s > 0.7) && portals.is_empty() && occluders.is_empty() && n_hint == 0 {
        let (lo, hi) = a.blocks.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), b| ([0, 1, 2].map(|k| lo[k].min(b.lo[k])), [0, 1, 2].map(|k| hi[k].max(b.hi[k]))));
        f("visibility", "open_map", "info", vec![(json!({"open_share": a.open_share}), lo, hi)], "most of the ground plan has no tall wall: from almost anywhere almost everything is in view, so vvis can hide little; distance fade on models, occluders and areaportals in doorways do the hiding", "optimize_fix {op:\"fade\"}; opt {op:\"portal_scan\"}".into(), false, Value::Null);
    }

    // things
    let things: Vec<&OptThing> = a.things.iter().filter(|t| inside(Some(t.id), t.lo, t.hi)).collect();
    let tid: HashSet<u64> = things.iter().map(|t| t.id).collect();
    let tbox: HashMap<u64, (V3, V3)> = a.things.iter().map(|t| (t.id, (t.lo, t.hi))).collect();
    let tb = |id: &u64| tbox.get(id).copied().unwrap_or(([0.0; 3], [0.0; 3]));
    let items: Vec<(Value, V3, V3)> = a.no_fade.iter().filter(|id| tid.contains(id)).map(|id| (json!(id), tb(id).0, tb(id).1)).collect();
    let tris: usize = a.no_fade.iter().filter(|id| tid.contains(id)).filter_map(|id| a.things.iter().find(|t| t.id == *id)).map(|t| t.tris).sum();
    let sev = if items.len() > 20 { "warning" } else { "info" };
    f("things", "prop_no_fade", sev, items, "small and middle-sized models without a fade distance are drawn across the whole map", "optimize_fix {op:\"fade\", ids} (distance by size, or metres)".into(), true, json!({"tris": tris}));
    let items: Vec<(Value, V3, V3)> = a.in_block.iter().filter(|(t, _)| tid.contains(t)).map(|(t, b)| (json!({"thing": t, "block": b}), tb(t).0, tb(t).1)).collect();
    f("things", "thing_in_block", "warning", items, "a thing whose middle is inside a solid block: never seen, still drawn and simulated (and a prop there can leak light)", "delete {ids} or move it out (check_collisions gives a way out)".into(), false, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.under_ground.iter().filter(|(t, _)| tid.contains(t)).map(|(t, d)| (json!({"id": t, "depth": d}), tb(t).0, tb(t).1)).collect();
    f("things", "thing_under_ground", "warning", items, "a thing wholly under the ground: never seen, still costs", "delete {ids} or place it on the ground (ground {ids})".into(), false, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.thing_twins.iter().filter(|(t, _)| tid.contains(t)).map(|(t, k)| (json!({"id": t, "same_as": k}), tb(t).0, tb(t).1)).collect();
    f("things", "thing_twin", "warning", items, "the same model in the same place and pose twice: one is drawn for nothing and they flicker", "optimize_fix {op:\"delete_duplicates\", ids}".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.still.iter().filter(|id| tid.contains(id)).map(|id| (json!(id), tb(id).0, tb(id).1)).collect();
    f("things", "dynamic_could_be_static", "info", items, "props placed as movable that nothing moves or names: each is an entity the server networks; as prop_static they look the same", "optimize_fix {op:\"props_static\", ids}".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = a.shadows.iter().filter(|id| tid.contains(id)).map(|id| (json!(id), tb(id).0, tb(id).1)).collect();
    f("things", "tiny_prop_shadow", "info", items, "palm-sized props cast nearly invisible baked shadows that cost light build time", "optimize_fix {op:\"props_shadows\", ids}".into(), true, Value::Null);
    let mut heaps: HashMap<(i32, i32), Vec<u64>> = HashMap::new();
    for t in things.iter().filter(|t| is_prop_class(&t.class)) {
        heaps.entry(((t.at[0] / 256.0).floor() as i32, (t.at[1] / 256.0).floor() as i32)).or_default().push(t.id);
    }
    let mut heaps: Vec<_> = heaps.into_iter().filter(|(_, v)| v.len() >= 20).collect();
    heaps.sort_by(|x, y| y.1.len().cmp(&x.1.len()));
    let items: Vec<(Value, V3, V3)> = heaps
        .into_iter()
        .map(|((x, y), ids)| {
            let lo = [x as f64 * 256.0, y as f64 * 256.0, 0.0];
            let hi = [lo[0] + 256.0, lo[1] + 256.0, 0.0];
            let tris: usize = ids.iter().filter_map(|id| a.things.iter().find(|t| t.id == *id)).map(|t| t.tris).sum();
            (json!({"min": [lo[0], lo[1]], "max": [hi[0], hi[1]], "count": ids.len(), "tris": tris, "ids": ids}), lo, hi)
        })
        .collect();
    f("things", "prop_heap", "warning", items, "20 or more models in one 256-unit square: a heap draws every copy, and copies hidden inside the heap still cost", "delete the inner copies, optimize_fix {op:\"fade\"} on them, or merge into one model".into(), false, Value::Null);
    let mut models: HashMap<String, (usize, usize)> = HashMap::new();
    let mut classes = [0usize; 4];
    for t in &things {
        if is_prop_class(&t.class) {
            let m = models.entry(t.model.clone().unwrap_or_default()).or_default();
            m.0 += 1;
            m.1 += t.tris;
            let k = match t.class.as_str() {
                "prop_static" => 0,
                c if c.starts_with("prop_physics") => 2,
                c if c.starts_with("prop_dynamic") => 1,
                _ => 3,
            };
            classes[k] += 1;
        }
    }
    let mut models: Vec<_> = models.into_iter().collect();
    models.sort_by(|x, y| y.1.1.cmp(&x.1.1).then(y.1.0.cmp(&x.1.0)));
    let things_counts = json!({
        "things": things.len(), "props": classes.iter().sum::<usize>(), "prop_static": classes[0], "prop_dynamic": classes[1], "prop_physics": classes[2], "other_props": classes[3],
        "model_tris": models.iter().map(|m| m.1.1).sum::<usize>(),
        "models": models.iter().take(20).map(|(m, (n, t))| json!({"model": m, "copies": n, "tris": t})).collect::<Vec<_>>(),
    });

    // ground
    let patches: Vec<&OptPatchInfo> = a.patches.iter().filter(|p| inside(Some(p.solid), p.lo, p.hi)).collect();
    let mut powers: BTreeMap<u32, usize> = BTreeMap::new();
    for p in &patches {
        *powers.entry(p.power).or_default() += 1;
    }
    let items: Vec<(Value, V3, V3)> = patches.iter().filter(|p| p.lower).map(|p| (json!({"face": [p.solid, p.side], "power": p.power}), p.lo, p.hi)).collect();
    let sev = if items.len() > 100 { "warning" } else { "info" };
    f("ground", "ground_too_fine", sev, items, "ground faces flat enough that a coarser grid gives the same shape: each power step is 4x the triangles", "optimize_fix {op:\"lower_ground\"} (whole map; neighbours change together so no seams open)".into(), true, Value::Null);
    let items: Vec<(Value, V3, V3)> = patches.iter().filter(|p| p.hidden).map(|p| (json!([p.solid, p.side]), p.lo, p.hi)).collect();
    f("ground", "ground_under_blocks", "warning", items, "ground faces wholly inside blocks: never seen, still built, lit and collided", "delete the ground brush, or ground_edit to lower power".into(), false, Value::Null);
    let ground_counts = json!({"faces": patches.len(), "by_power": powers, "tris": patches.iter().map(|p| 2usize << (2 * p.power)).sum::<usize>()});

    // lights
    let lights: Vec<&&OptThing> = things.iter().filter(|t| t.light.is_some()).collect();
    let items: Vec<(Value, V3, V3)> = lights.iter().filter_map(|t| a.light_crowd.get(&t.id).filter(|v| v.len() >= 4).map(|v| (json!({"id": t.id, "overlaps": v}), t.at, t.at))).collect();
    f("lights", "light_crowd", "info", items, "lights reaching four or more other lights' centres: overlapping lights add build time and wash the lighting flat", "delete some or lower their brightness (set {ids, kv:{_light:...}})".into(), false, Value::Null);
    let items: Vec<(Value, V3, V3)> = lights.iter().filter(|t| t.light.is_some_and(|l| l.radius > 2048.0)).map(|t| (json!({"id": t.id, "radius": t.light.map(|l| l.radius.round())}), t.at, t.at)).collect();
    f("lights", "light_huge", "warning", items, "lights reaching more than 2048 units: vrad works on every face in reach", "set _zero_percent_distance (and _fifty_percent_distance) to what the light should cover".into(), false, Value::Null);
    let dynamic: Vec<&&&OptThing> = lights.iter().filter(|t| t.light.is_some_and(|l| l.dynamic)).collect();
    let items: Vec<(Value, V3, V3)> = dynamic.iter().map(|t| (json!({"id": t.id, "class": t.class, "shadows": t.light.is_some_and(|l| l.shadows)}), t.at, t.at)).collect();
    let sev = if dynamic.iter().filter(|t| t.light.is_some_and(|l| l.shadows)).count() > 1 || dynamic.len() > 8 { "warning" } else { "info" };
    f("lights", "light_dynamic", sev, items, "dynamic lights are drawn every frame; a projected texture with shadows renders the scene again; more than one at a time is expensive", "replace with a static light where it never changes".into(), false, Value::Null);
    let switch: Vec<&&&OptThing> = lights.iter().filter(|t| t.light.is_some_and(|l| l.switchable)).collect();
    let items: Vec<(Value, V3, V3)> = switch.iter().map(|t| (json!(t.id), t.at, t.at)).collect();
    let sev = if switch.len() > 32 { "warning" } else { "info" };
    f("lights", "light_switchable", sev, items, "named lights get a light style of their own: each adds a lightmap page on every face it reaches; the engine allows 64 styles", "clear targetname on lights nothing switches".into(), false, Value::Null);
    let lights_counts = json!({"lights": lights.len(), "dynamic": dynamic.len(), "switchable": switch.len(), "estimated_radius": lights.iter().filter(|t| t.light.is_some_and(|l| l.estimated)).count()});

    // entities by kind
    let count = |pred: &dyn Fn(&str) -> bool| things.iter().filter(|t| pred(&t.class)).count();
    let water: Vec<u64> = blocks.iter().filter(|b| b.water).map(|b| b.id).collect();
    let ents = json!({
        "point_entities": things.len(),
        "water_brushes": water.len(),
        "decals": count(&|c| c == "infodecal"),
        "overlays": count(&|c| c.starts_with("info_overlay")),
        "ropes": count(&|c| c == "move_rope" || c == "keyframe_rope"),
        "particles": count(&|c| c == "info_particle_system"),
        "sounds": count(&|c| c == "ambient_generic" || c.starts_with("env_soundscape")),
        "cubemaps": count(&|c| c == "env_cubemap"),
    });

    let counts = json!({
        "blocks": blocks.len(),
        "world_blocks": blocks.iter().filter(|b| b.role == Role::World).count(),
        "detail_blocks": blocks.iter().filter(|b| b.role == Role::Detail).count(),
        "entity_blocks": blocks.iter().filter(|b| b.role == Role::Entity).count(),
        "block_sides": blocks.iter().map(|b| b.sides).sum::<usize>(),
        "overlap_pairs": pairs.len(),
        "inside": pairs.iter().filter(|p| p.what == "inside").count(),
        "twins": pairs.iter().filter(|p| p.what == "twin").count(),
        "into": pairs.iter().filter(|p| p.what == "into").count(),
        "hidden_faces": a.hidden.iter().filter(|h| face_in(h)).count(),
        "luxels_estimate": a.luxels,
        "visibility": vis,
        "things": things_counts,
        "ground": ground_counts,
        "lights": lights_counts,
        "entities": ents,
    });
    (out, counts)
}

fn opt_area_filter<'a>(area: Option<Area>, ids: Option<&'a HashSet<u64>>) -> impl Fn(Option<u64>, V3, V3) -> bool + 'a {
    move |id, lo, hi| {
        if let Some(ids) = ids {
            return id.is_some_and(|i| ids.contains(&i));
        }
        area.is_none_or(|a| a.touches(lo, hi))
    }
}

/// Every block each of `ids` goes into, with the common volume.
fn overlaps_of(a: &Analysis, ids: &[u64]) -> Vec<Value> {
    ids.iter()
        .map(|id| {
            let with: Vec<Value> = a
                .pairs
                .iter()
                .filter(|p| p.a == *id || p.b == *id)
                .map(|p| {
                    let other = if p.a == *id { p.b } else { p.a };
                    let role = match p.what {
                        "inside" if p.a == *id => "inside_other",
                        "inside" => "holds_other",
                        w => w,
                    };
                    json!({"id": other, "volume": p.vol.round(), "what": role})
                })
                .collect();
            json!({"id": id, "count": with.len(), "with": with})
        })
        .collect()
}

/// Blocks, sides, things, model triangles and ground faces by square cells of the plan.
pub fn density(a: &Analysis, cell: f64, inside: &dyn Fn(Option<u64>, V3, V3) -> bool) -> Vec<Value> {
    #[derive(Default)]
    struct C {
        blocks: usize,
        sides: usize,
        things: usize,
        tris: usize,
        ground: usize,
        overlaps: usize,
        lights: usize,
    }
    let mut m: HashMap<(i64, i64), C> = HashMap::new();
    let key = |p: V3| ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
    for b in a.blocks.iter().filter(|b| inside(Some(b.id), b.lo, b.hi)) {
        let c = m.entry(key(mul(add(b.lo, b.hi), 0.5))).or_default();
        c.blocks += 1;
        c.sides += b.sides;
    }
    for t in a.things.iter().filter(|t| inside(Some(t.id), t.lo, t.hi)) {
        let c = m.entry(key(t.at)).or_default();
        c.things += 1;
        c.tris += t.tris;
        c.lights += t.light.is_some() as usize;
    }
    for p in a.patches.iter().filter(|p| inside(Some(p.solid), p.lo, p.hi)) {
        m.entry(key(mul(add(p.lo, p.hi), 0.5))).or_default().ground += 1;
    }
    for p in a.pairs.iter().filter(|p| inside(Some(p.a), p.lo, p.hi)) {
        m.entry(key(mul(add(p.lo, p.hi), 0.5))).or_default().overlaps += 1;
    }
    let mut v: Vec<((i64, i64), C)> = m.into_iter().collect();
    // a rough frame cost: a side and a ground face are a few triangles, a model copy a draw call
    let load = |c: &C| c.sides as f64 * 2.0 + c.ground as f64 * 32.0 + c.things as f64 * 20.0 + c.tris as f64 / 50.0;
    v.sort_by(|x, y| load(&y.1).total_cmp(&load(&x.1)).then(x.0.cmp(&y.0)));
    v.into_iter()
        .map(|((x, y), c)| {
            json!({
                "min": [x as f64 * cell, y as f64 * cell], "max": [(x + 1) as f64 * cell, (y + 1) as f64 * cell],
                "load": load(&c).round(), "blocks": c.blocks, "sides": c.sides, "things": c.things, "model_tris": c.tris, "ground_faces": c.ground, "overlaps": c.overlaps, "lights": c.lights,
            })
        })
        .collect()
}

/// Items from `offset`, at most `limit`, and where the next page starts.
pub fn page_list(items: Vec<Value>, offset: usize, limit: usize) -> (Vec<Value>, Option<usize>) {
    let total = items.len();
    let page: Vec<Value> = items.into_iter().skip(offset).take(limit).collect();
    let next = (offset + page.len() < total).then_some(offset + page.len());
    (page, next)
}

pub fn optimize_report(world: &mut World, r: OptReportReq) -> ActionResult {
    ids_fit(r.ids.as_ref())?;
    let area = Area::new(r.min, r.max, r.center, r.radius)?;
    let full = match r.detail.as_deref().unwrap_or("summary") {
        "summary" => false,
        "full" => true,
        d => return Err(format!("detail: summary or full, not {d}")),
    };
    let only: Option<HashSet<String>> = match &r.only {
        Some(v) => {
            for p in v {
                if !OPT_PARTS.contains(&p.as_str()) {
                    return Err(format!("only: {p} is not a part; parts: {}", OPT_PARTS.join(", ")));
                }
            }
            Some(v.iter().cloned().collect())
        }
        None => None,
    };
    let want = |p: &str| only.as_ref().is_none_or(|o| o.contains(p));
    let a = match current_analysis(world)? {
        Ok(a) => a,
        Err(busy) => return Ok(busy),
    };
    let ids: Option<HashSet<u64>> = r.ids.as_ref().map(|v| {
        let ed = world.resource::<Editor>();
        let mut s: HashSet<u64> = v.iter().copied().collect();
        // a brush entity stands for its brushes
        for (sid, o) in ed.doc.solids() {
            if o.entity().is_some_and(|e| s.contains(&e)) {
                s.insert(sid);
            }
        }
        s
    });
    let inside = opt_area_filter(area, ids.as_ref());
    let (mut found, counts) = build_findings(&a, &inside);
    found.retain(|f| want(f.part));
    let offset = r.offset.unwrap_or(0);
    let limit = r.limit.unwrap_or(if full { 500 } else { 20 }).max(1);

    // limits and the build come from the editor's own counters
    let mut extra: Vec<(Value, &'static str)> = Vec::new();
    let mut limits_out = Value::Null;
    if want("limits") {
        if let Ok(l) = crate::limits::action(world, None, false, None) {
            let mut rows: Vec<Value> = l["limits"].as_array().cloned().unwrap_or_default();
            rows.retain(|x| x["percent"].is_number());
            rows.sort_by(|x, y| y["percent"].as_f64().unwrap_or(0.0).total_cmp(&x["percent"].as_f64().unwrap_or(0.0)));
            for x in &rows {
                let lvl = x["level"].as_str().unwrap_or("");
                let sev = match lvl {
                    "over" => "error",
                    "close" => "warning",
                    _ => continue,
                };
                let id = x["id"].as_str().unwrap_or("").to_string();
                extra.push((
                    json!({"part": "limits", "kind": "engine_limit", "severity": sev, "count": 1, "limit": id, "percent": x["percent"], "max": x["limit"], "estimate": x["estimate"], "last_build": x["last_build"],
                        "why": format!("{} at {}% of the engine's limit", x["title"].as_str().unwrap_or(""), x["percent"]), "fix": format!("limits {{id:\"{id}\"}} lists what uses it most"), "auto": false, "ids": x["top"]["groups"]}),
                    sev,
                ));
            }
            limits_out = json!({
                "first_to_fill": rows.first().map(|x| json!({"id": x["id"], "percent": x["percent"]})),
                "rows": rows.iter().take(if full { 64 } else { 8 }).map(|x| json!({"id": x["id"], "percent": x["percent"], "estimate": x["estimate"], "last_build": x["last_build"], "max": x["limit"], "level": x["level"]})).collect::<Vec<_>>(),
                "over": l["over"], "close": l["close"], "bsp": l["bsp"],
            });
        }
    }
    let mut build = Value::Null;
    if want("build") {
        let plan = crate::plainbuild::plan(world);
        let bsp = limits_out["bsp"].as_str().map(std::path::PathBuf::from).or_else(|| crate::limits::action(world, None, false, None).ok().and_then(|l| l["bsp"].as_str().map(std::path::PathBuf::from)));
        let size = bsp.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
        build = json!({
            "seconds": {"draft": plan["draft"]["total"], "full": plan["full"]["total"]},
            "measured": plan["full"]["measured"],
            "last_bsp_bytes": size,
            "lightmap_bytes_estimate": (a.luxels * 4.0 * 4.0).round(),
        });
    }
    if want("visibility") {
        let troubles = crate::opt::portal::troubles(world);
        if !troubles.is_empty() {
            let items: Vec<Value> = troubles.iter().map(|(id, why)| json!({"id": id, "why": why})).collect();
            extra.push((json!({"part": "visibility", "kind": "portal_trouble", "severity": "error", "count": items.len(), "ids": items, "why": "area portals that do not close against the walls, or have no door to open them: they either leak visibility or stay shut", "fix": "opt {op:\"portal_problems\"}; fix or delete them", "auto": false}), "error"));
        }
        let doors: Vec<u64> = crate::opt::portal::find(world).0.iter().filter(|d| d.portal.is_ok()).map(|d| d.door).filter(|d| ids.as_ref().is_none_or(|s| s.contains(d))).collect();
        if !doors.is_empty() {
            extra.push((json!({"part": "visibility", "kind": "door_without_portal", "severity": "info", "count": doors.len(), "ids": doors, "why": "doors whose opening the walls close all round: an area portal there hides everything behind the shut door", "fix": "optimize_fix {op:\"door_portals\", ids}", "auto": true}), "info"));
        }
    }

    let mut items: Vec<(u8, Value)> = Vec::new();
    for f in found {
        let total = f.items.len();
        let (lo, hi) = f.items.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), (_, a, b)| ([0, 1, 2].map(|k| lo[k].min(a[k])), [0, 1, 2].map(|k| hi[k].max(b[k]))));
        let (page, next) = page_list(f.items.into_iter().map(|x| x.0).collect(), offset, limit);
        let mut v = json!({
            "part": f.part, "kind": f.kind, "severity": f.severity, "count": total, "ids": page, "ids_next": next,
            "box": {"min": r2v(lo), "max": r2v(hi)}, "why": f.why, "fix": f.fix, "auto": f.auto,
        });
        if !f.extra.is_null() {
            v["extra"] = f.extra;
        }
        items.push((sev_rank(f.severity), v));
    }
    for (v, sev) in extra {
        items.push((sev_rank(sev), v));
    }
    items.sort_by_key(|x| x.0);
    let mut out = json!({
        "rev": a.rev.1, "worker_ms": a.ms, "main_ms": a.main_ms,
        "region": area.map(|x| x.json()), "ids": r.ids,
        "findings": items.into_iter().map(|x| x.1).collect::<Vec<_>>(),
        "counts": counts,
        "editor_panel": crate::opt::summary::with(|s| s.counts).map(|c| json!({"hidden": c.hidden, "overlap": c.overlap, "detail": c.detail, "portals": c.portals, "fade": c.fade, "still": c.still})),
    });
    if !limits_out.is_null() {
        out["limits"] = limits_out;
    }
    if !build.is_null() {
        out["build"] = build;
    }
    if want("overlaps") {
        if let Some(v) = &r.ids {
            out["overlaps_of"] = json!(overlaps_of(&a, v));
        }
    }
    if want("density") && (full || only.as_ref().is_some_and(|o| o.contains("density"))) {
        let cell = r.cell.unwrap_or(1024.0).max(64.0);
        let cells = density(&a, cell, &inside);
        let total = cells.len();
        let (page, next) = page_list(cells, offset, limit);
        out["density"] = json!({"cell": cell, "cells": total, "next_offset": next, "top": page, "load": "sides*2 + ground_faces*32 + things*20 + model_tris/50"});
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ optimize_fix

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct OptFixReq {
    pub op: String,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub min: Option<V3>,
    #[serde(default)]
    pub max: Option<V3>,
    #[serde(default)]
    pub center: Option<V3>,
    #[serde(default)]
    pub radius: Option<f64>,
    /// fix_overlaps: into, inside, twin or covered.
    #[serde(default)]
    pub kind: Option<String>,
    /// fade: the distance for every copy, metres.
    #[serde(default)]
    pub metres: Option<f64>,
    /// to_detail: also blocks the editor would not offer; fade: also copies that already fade.
    #[serde(default)]
    pub force: bool,
}

pub const FIX_OPS: [&str; 10] = ["nodraw_hidden", "fix_overlaps", "delete_duplicates", "to_detail", "to_world", "fade", "props_static", "props_shadows", "lower_ground", "door_portals"];

/// What a fix works on: blocks and things by ids (an entity stands for its brushes) or in an area; None = all.
struct Targets {
    blocks: Option<HashSet<u64>>,
    things: Option<HashSet<u64>>,
}

fn fix_targets(world: &World, r: &OptFixReq) -> Result<Targets, String> {
    let area = Area::new(r.min, r.max, r.center, r.radius)?;
    let ed = world.resource::<Editor>();
    if let Some(ids) = &r.ids {
        let want: HashSet<u64> = ids.iter().copied().collect();
        let mut blocks: HashSet<u64> = HashSet::new();
        for (sid, o) in ed.doc.solids() {
            if want.contains(&sid) || o.entity().is_some_and(|e| want.contains(&e)) {
                blocks.insert(sid);
            }
        }
        let things: HashSet<u64> = ed.doc.points().map(|(id, _)| id).filter(|id| want.contains(id)).collect();
        return Ok(Targets { blocks: Some(blocks), things: Some(things) });
    }
    let Some(area) = area else { return Ok(Targets { blocks: None, things: None }) };
    let blocks: HashSet<u64> = world.get_resource::<Brushes>().map(|b| b.info.iter().filter(|(_, i)| area.touches(i.geo.lo, i.geo.hi)).map(|(id, _)| *id).collect()).unwrap_or_default();
    let things = things(world).into_iter().filter(|t| area.touches(t.lo, t.hi)).map(|t| t.id).collect();
    Ok(Targets { blocks: Some(blocks), things: Some(things) })
}

/// Blocks a search over `targets` needs: the targets and every block whose box meets theirs.
fn solids_near(world: &World, targets: Option<&HashSet<u64>>) -> Vec<crate::opt::detail::SolidIn> {
    let ed = world.resource::<Editor>();
    let all = crate::opt::detail::solids_of(&ed.doc);
    let Some(t) = targets else { return all };
    let Some(b) = world.get_resource::<Brushes>() else { return all };
    let boxes: Vec<(V3, V3)> = t.iter().filter_map(|id| b.info.get(id)).map(|i| (i.geo.lo, i.geo.hi)).collect();
    let grid = Grid2::new(256.0, boxes.iter().enumerate().map(|(i, (lo, hi))| (i, sub(*lo, [1.0; 3]), add(*hi, [1.0; 3]))));
    all.into_iter()
        .filter(|s| {
            t.contains(&s.id)
                || b.info.get(&s.id).is_some_and(|i| grid.near(i.geo.lo, i.geo.hi).iter().any(|k| boxes_touch(boxes[*k], (i.geo.lo, i.geo.hi), 1.0)))
        })
        .collect()
}

fn vfs_now(world: &World) -> Result<std::sync::Arc<crate::vfs::Vfs>, String> {
    world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or_else(|| "the game's content is not read yet".to_string())
}

/// Blocks one to_detail or to_world call rewrites.
const MAX_REBUILT: usize = 300;

/// Above this many blocks in reach, the search behind a fix runs on a thread and the request answers busy until
/// it is done; below it the search takes well under a frame.
const FIX_INLINE_MAX: usize = 1500;

struct FixJob {
    key: String,
    rev: (u64, u64),
    started: std::time::Instant,
    slot: std::sync::Arc<std::sync::Mutex<Option<Box<dyn std::any::Any + Send>>>>,
}

fn fix_job() -> &'static std::sync::Mutex<Option<FixJob>> {
    static J: std::sync::OnceLock<std::sync::Mutex<Option<FixJob>>> = std::sync::OnceLock::new();
    J.get_or_init(|| std::sync::Mutex::new(None))
}

/// The result of `work` for this request and this state of the map: done here when `n` is small, else on a thread,
/// answering busy (`Err`) until the same request comes again after it is ready. The change itself is always made
/// by the request that takes the result, within that call.
pub(crate) fn offload<T: Send + 'static>(world: &World, key: String, n: usize, work: impl FnOnce() -> T + Send + 'static) -> Result<Result<T, Value>, String> {
    if n <= FIX_INLINE_MAX {
        return Ok(Ok(work()));
    }
    let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
    let rev = (ed.doc.epoch, ed.revision);
    let mut j = fix_job().lock().unwrap();
    if let Some(job) = j.as_ref().filter(|x| x.key == key && x.rev == rev) {
        let done = job.slot.lock().unwrap().take();
        if let Some(v) = done {
            *j = None;
            return v.downcast::<T>().map(|b| Ok(*b)).map_err(|_| "the background search gave another kind of answer".to_string());
        }
        let ms = job.started.elapsed().as_millis() as u64;
        return Ok(Err(json!({"busy": true, "counting_ms": ms, "retry_ms": (ms / 2).clamp(200, 2000), "message": "searching in the background; send the same request again"})));
    }
    let slot: std::sync::Arc<std::sync::Mutex<Option<Box<dyn std::any::Any + Send>>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
    let put = slot.clone();
    std::thread::Builder::new()
        .name("wfedit-assist-fix".into())
        .spawn(move || {
            let v = work();
            *put.lock().unwrap() = Some(Box::new(v));
        })
        .map_err(|e| e.to_string())?;
    *j = Some(FixJob { key, rev, started: std::time::Instant::now(), slot });
    Ok(Err(json!({"busy": true, "counting_ms": 0, "retry_ms": 300, "message": "search started in the background; send the same request again"})))
}

/// Refuses, in «Онлайн», a change whose things or blocks (or the brush entities of those blocks) another
/// participant holds: the whole set the change writes, checked before it is written.
pub(crate) fn refuse_held_changes(world: &World, ents: &[(u64, Option<crate::doc::Ent>)], solids: &[(u64, Option<String>, SolidOwner)]) -> Result<(), String> {
    let ed = world.resource::<Editor>();
    let mut ids: Vec<u64> = ents.iter().map(|e| e.0).collect();
    for (id, _, o) in solids {
        ids.push(*id);
        ids.extend(o.entity());
        ids.extend(ed.doc.solid_owner(*id).and_then(|o| o.entity()));
    }
    refuse_held(world, &ids)
}

fn fix_overlaps(world: &mut World, t: &Targets, only: Option<crate::opt::overlap::What>, things_too: bool, key: String) -> Result<Value, String> {
    use crate::opt::overlap;
    let vfs = vfs_now(world)?;
    let solids = solids_near(world, t.blocks.as_ref());
    let n = solids.len();
    let found = offload(world, key, n, move || {
        let input = overlap::blocks_from(&solids);
        let looks = overlap::looks_of(&vfs, &input);
        overlap::fix_all(&input, &|m| looks.get(m).copied().unwrap_or(Look::Other), only, None)
    })?;
    let mut out = match found {
        Ok(o) => o,
        Err(busy) => return Ok(busy),
    };
    if let Some(b) = &t.blocks {
        out.changed.retain(|id, _| b.contains(id));
    }
    let removed: Vec<u64> = out.changed.iter().filter(|(_, v)| v.is_none()).map(|(k, _)| *k).collect();
    let reshaped: Vec<u64> = out.changed.iter().filter(|(_, v)| v.is_some()).map(|(k, _)| *k).collect();
    // spare copies of things: the same class, model, place and pose
    let mut ents: Vec<(u64, Option<crate::doc::Ent>)> = Vec::new();
    if things_too {
        let ed = world.resource::<Editor>();
        let mut first: HashMap<(String, String, [i64; 3], [i64; 3]), u64> = HashMap::new();
        let mut pts: Vec<(u64, &crate::doc::Ent)> = ed.doc.points().filter(|(id, _)| t.things.as_ref().is_none_or(|s| s.contains(id))).collect();
        pts.sort_by_key(|p| p.0);
        for (id, e) in pts {
            let v = |k: &str| e.vec3(k).map_or([0.0; 3], |v| [v[0] as f64, v[1] as f64, v[2] as f64]);
            let (o, a) = (v("origin"), v("angles"));
            let key = (e.class().to_ascii_lowercase(), e.get("model").map(crate::vfs::normalize).unwrap_or_default(), [0, 1, 2].map(|k| (o[k] * 2.0).round() as i64), [0, 1, 2].map(|k| a[k].rem_euclid(360.0).round() as i64 % 360));
            if first.contains_key(&key) {
                ents.push((id, None));
            } else {
                first.insert(key, id);
            }
        }
    }
    if out.changed.is_empty() && ents.is_empty() {
        return Ok(json!({"changed": 0, "message": "nothing to fix here"}));
    }
    let solids = overlap::changes_of(&mut world.resource_mut::<Editor>().doc, &out);
    refuse_held_changes(world, &ents, &solids)?;
    crate::brushes::ensure_material(world, crate::opt::hidden::NODRAW);
    let label = if things_too { "Убрать дубли" } else { overlap::LABEL_ALL };
    editor::apply_mixed(world, label, ents.clone(), solids)?;
    Ok(json!({
        "changed": out.changed.len() + ents.len(), "removed_blocks": removed, "reshaped_blocks": reshaped, "removed_things": ents.iter().map(|e| e.0).collect::<Vec<_>>(),
        "pieces_added": out.pieces_added, "nodraw_sides": out.nodraw, "left": out.kept, "undo": "one step",
    }))
}

pub fn optimize_fix(world: &mut World, r: OptFixReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("no map is open".into());
    }
    if !FIX_OPS.contains(&r.op.as_str()) {
        return Err(format!("op: one of {}", FIX_OPS.join(", ")));
    }
    ids_fit(r.ids.as_ref())?;
    let t = fix_targets(world, &r)?;
    let rev = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)).unwrap_or_default();
    let key = format!("{r:?}");
    match r.op.as_str() {
        "fix_overlaps" => {
            let only = r.kind.as_deref().map(|k| crate::opt::overlap::What::from_code(k).ok_or_else(|| format!("kind: into, inside, twin or covered, not {k}"))).transpose()?;
            fix_overlaps(world, &t, only, false, key)
        }
        "delete_duplicates" => fix_overlaps(world, &t, Some(crate::opt::overlap::What::Twin), true, key),
        "nodraw_hidden" => {
            // the faces the background analysis found, each scanned again with its own neighbours only: one scan of
            // the whole map clips a big floor against every block on it
            let a = match current_analysis(world)? {
                Ok(a) => a,
                Err(busy) => return Ok(busy),
            };
            let want: BTreeMap<u64, BTreeSet<usize>> = a.hidden.iter().filter(|h| t.blocks.as_ref().is_none_or(|b| b.contains(&h.brush))).fold(BTreeMap::new(), |mut m, h| {
                m.entry(h.brush).or_default().insert(h.side);
                m
            });
            let vfs = vfs_now(world)?;
            let keys: HashSet<u64> = want.keys().copied().collect();
            let solids = solids_near(world, Some(&keys));
            let looks = crate::opt::overlap::looks_of(&vfs, &crate::opt::overlap::blocks_from(&solids));
            let (sides, decals) = marks(&world.resource::<Editor>().doc);
            let hb = crate::opt::hidden::brushes_from(&solids);
            let boxes: HashMap<u64, (V3, V3)> = world.get_resource::<Brushes>().map(|b| hb.iter().filter_map(|x| b.info.get(&x.id).map(|i| (x.id, (i.geo.lo, i.geo.hi)))).collect()).unwrap_or_default();
            let mut found = Vec::new();
            for (id, want_sides) in &want {
                let Some(own) = boxes.get(id).copied() else { continue };
                let part: Vec<crate::opt::hidden::BrushIn> = hb
                    .iter()
                    .filter(|x| x.id == *id || boxes.get(&x.id).is_some_and(|bx| boxes_touch(own, *bx, 1.0)))
                    .map(|x| crate::opt::hidden::BrushIn { id: x.id, kind: x.kind, text: x.text.clone() })
                    .collect();
                found.extend(crate::opt::hidden::scan(&part, &|m| looks.get(m).copied().unwrap_or(Look::Other), &sides, &decals).found.into_iter().filter(|f| f.brush == *id && want_sides.contains(&f.side)));
            }
            if found.is_empty() {
                return Ok(json!({"changed": 0, "message": "no hidden faces here"}));
            }
            let brushes: Vec<u64> = found.iter().map(|f| f.brush).collect();
            let owners: Vec<u64> = brushes.iter().filter_map(|b| world.resource::<Editor>().doc.solid_owner(*b).and_then(|o| o.entity())).collect();
            refuse_held(world, &[brushes, owners].concat())?;
            let faces: Vec<Value> = found.iter().map(|f| json!([f.brush, f.side])).collect();
            let area: f64 = found.iter().map(|f| f.area).sum();
            crate::opt::hidden::with(|h| {
                h.rev = rev;
                h.found = found;
                h.scanned = true;
            });
            let n = crate::opt::hidden::op(world, "hidden_apply", None, None)?;
            Ok(json!({"changed": n["applied"], "faces": faces, "area": area.round(), "undo": "one step; opt {op:\"hidden_restore\"} also gives the materials back after a save"}))
        }
        "to_detail" | "to_world" => {
            let detail = r.op == "to_detail";
            let ed = world.resource::<Editor>();
            let mut ids: Vec<u64> = ed
                .doc
                .solids()
                .filter(|(id, _)| t.blocks.as_ref().is_none_or(|b| b.contains(id)))
                .filter(|(id, o)| {
                    let class = ed.doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.to_ascii_lowercase()));
                    let text = ed.doc.solid(*id).unwrap_or("");
                    !crate::brushedit::has_disp(text) && if detail { matches!(o, SolidOwner::World) } else { class.as_deref() == Some("func_detail") }
                })
                .map(|(id, _)| id)
                .collect();
            if detail && !r.force {
                let vfs = vfs_now(world)?;
                let ed = world.resource::<Editor>();
                let wanted: HashSet<u64> = ids.iter().copied().collect();
                let solids: Vec<crate::opt::detail::SolidIn> = crate::opt::detail::solids_of(&ed.doc).into_iter().filter(|s| wanted.contains(&s.id) || s.class.is_some()).collect();
                let n = solids.len();
                let ok = offload(world, key, n, move || {
                    let looks = crate::opt::overlap::looks_of(&vfs, &crate::opt::overlap::blocks_from(&solids));
                    crate::opt::detail::candidates_in(&solids, &|m| looks.get(m).copied().unwrap_or(Look::Other)).into_iter().map(|c| c.id).collect::<HashSet<u64>>()
                })?;
                let ok = match ok {
                    Ok(o) => o,
                    Err(busy) => return Ok(busy),
                };
                ids.retain(|id| ok.contains(id));
            }
            ids.sort_unstable();
            // every block is taken out and written anew: a few hundred at a time keeps the frame short
            let left = ids.len().saturating_sub(MAX_REBUILT);
            ids.truncate(MAX_REBUILT);
            if ids.is_empty() {
                return Ok(json!({"changed": 0, "message": if detail { "no world blocks to turn into detail here (force:true takes blocks the editor would not offer)" } else { "no func_detail blocks here" }}));
            }
            let changes = {
                let mut ed = world.resource_mut::<Editor>();
                if detail {
                    crate::opt::detail::to_detail(&mut ed.doc, &ids)?
                } else {
                    let mut ch = Vec::new();
                    for &id in &ids {
                        let own = ed.doc.solid_owner(id).cloned().ok_or_else(|| format!("brush {id} is gone"))?;
                        let text = ed.doc.solid(id).ok_or_else(|| format!("brush {id} is gone"))?.to_string();
                        let doc = &mut ed.doc;
                        let (fresh, nid) = crate::brushedit::renumber(&text, || doc.alloc_id());
                        ch.push((id, None, own));
                        ch.push((nid, Some(fresh), SolidOwner::World));
                    }
                    ch
                }
            };
            refuse_held_changes(world, &[], &changes)?;
            let new_ids: Vec<u64> = changes.iter().filter(|c| c.1.is_some()).map(|c| c.0).collect();
            editor::apply_mixed(world, if detail { crate::opt::detail::LABEL } else { "Сделать стеной" }, Vec::new(), changes)?;
            Ok(json!({"changed": ids.len(), "left": left, "old_ids": ids, "new_ids": new_ids, "undo": "one step; with left above 0 send the same request again for the rest", "note": if detail { "detail does not seal the map: run ready {op:\"holes\"} to check for leaks" } else { "" }}))
        }
        "fade" => {
            let facts = crate::opt::props::facts(world);
            let ed = world.resource::<Editor>();
            let mut ents = Vec::new();
            let mut skipped = 0usize;
            for (id, e) in ed.doc.points() {
                if t.things.as_ref().is_some_and(|s| !s.contains(&id)) || !is_prop_class(&e.class().to_ascii_lowercase()) {
                    continue;
                }
                let set = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).is_some_and(|v| v > 0.0);
                if !r.force && (set("fademaxdist") || set("fademindist")) {
                    skipped += 1;
                    continue;
                }
                let end = match r.metres {
                    Some(m) if m > 0.0 => m / 0.01905,
                    Some(_) => return Err("metres must be above 0".into()),
                    None => {
                        let size = e.get("model").map(crate::vfs::normalize).and_then(|m| facts.get(&m).copied()).filter(|f| f.ok).map(|f| f.size * editor::ent_scale(e));
                        match size.and_then(crate::opt::props::fade_for) {
                            Some((_, b)) => b as f64,
                            None => {
                                skipped += 1;
                                continue;
                            }
                        }
                    }
                };
                let mut n = e.clone();
                n.set("fademindist", format!("{}", (end * 0.8).round()));
                n.set("fademaxdist", format!("{}", end.round()));
                if e.get("screenspacefade").is_some_and(|v| v.trim() != "0") {
                    n.set("screenspacefade", "0");
                }
                ents.push((id, Some(n)));
            }
            if ents.is_empty() {
                return Ok(json!({"changed": 0, "skipped": skipped, "message": "no props to give a fade distance (big models keep none unless metres is given; ones that fade already need force)"}));
            }
            let ids: Vec<u64> = ents.iter().map(|e| e.0).collect();
            refuse_held(world, &ids)?;
            editor::apply_mixed(world, crate::opt::fade::LABEL, ents, Vec::new())?;
            Ok(json!({"changed": ids.len(), "ids": ids, "skipped": skipped, "undo": "one step"}))
        }
        "props_static" | "props_shadows" => {
            let kind = if r.op == "props_static" { crate::opt::props::Kind::Static } else { crate::opt::props::Kind::Shadows };
            let facts = crate::opt::props::facts(world);
            let list: Vec<(u64, crate::doc::Ent)> = crate::opt::props::changes(&world.resource::<Editor>().doc, &facts, kind).into_iter().filter(|(id, _)| t.things.as_ref().is_none_or(|s| s.contains(id))).collect();
            if list.is_empty() {
                return Ok(json!({"changed": 0, "message": "no props here that this fix would change"}));
            }
            let ids: Vec<u64> = list.iter().map(|x| x.0).collect();
            refuse_held(world, &ids)?;
            let n = crate::opt::props::apply(world, kind, list)?;
            Ok(json!({"changed": n, "ids": ids, "undo": "one step"}))
        }
        "lower_ground" => {
            if t.blocks.is_some() {
                return Err("lower_ground works on the whole map only: neighbouring ground faces change together so no seam opens; call it without ids or region".into());
            }
            if crate::collab::client::shared() {
                return Err("lower_ground is not available in «Онлайн»: it rewrites the ground grid of many faces at once".into());
            }
            let plan = crate::opt::disp::plan(&world.resource::<Editor>().doc);
            if plan.changes.is_empty() {
                return Ok(json!({"changed": 0, "plan": crate::opt::disp::json_of(&plan), "message": "no ground face can get coarser without a visible change"}));
            }
            let n = crate::opt::disp::apply(world)?;
            Ok(json!({"changed": n, "plan": crate::opt::disp::json_of(&plan), "undo": "one step"}))
        }
        "door_portals" => {
            let found = crate::opt::portal::find(world).0;
            // a door is a brush entity: it is in reach when one of its brushes is
            let reach: Option<HashSet<u64>> = t.blocks.as_ref().map(|b| {
                let ed = world.resource::<Editor>();
                b.iter().filter_map(|x| ed.doc.solid_owner(*x).and_then(|o| o.entity())).collect()
            });
            let mut doors = Vec::new();
            let list: Vec<_> = found
                .into_iter()
                .map(|mut f| {
                    f.on = f.portal.is_ok() && reach.as_ref().is_none_or(|s| s.contains(&f.door));
                    if f.on {
                        doors.push(f.door);
                    }
                    f
                })
                .collect();
            if doors.is_empty() {
                return Ok(json!({"changed": 0, "message": "no door here whose opening the walls close all round"}));
            }
            refuse_held(world, &doors)?;
            crate::opt::portal::with(|p| {
                p.rev = rev;
                p.found = list;
                p.scanned = true;
            });
            let v = crate::opt::portal::op(world, "portal_apply", None, None)?;
            Ok(json!({"changed": v["applied"], "doors": doors, "undo": "one step"}))
        }
        _ => unreachable!(),
    }
}

pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let v3 = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let area = |extra: Value| {
        let mut p = json!({
            "min": {"description": "Lower corner of the box, Source units [x, y, z].", "type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
            "max": {"description": "Upper corner of the box, Source units [x, y, z].", "type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
            "center": {"description": "Centre of a ball, Source units (use with radius instead of min/max).", "type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3},
            "radius": {"description": "Radius of the ball, Source units.", "type": "number", "exclusiveMinimum": 0},
        });
        if let (Some(p), Some(e)) = (p.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                p.insert(k.clone(), v.clone());
            }
        }
        p
    };
    let obj = |props: Value, required: &[&str]| json!({"type": "object", "properties": props, "required": required, "additionalProperties": false});
    vec![
        (
            "get_selection",
            "What the person has selected in the editor right now: things (point entities: id, class, model, name, origin, angles, scale, skin, box, group), blocks (brushes: id, box, materials, owning brush entity), faces picked with the face tool (brush, side, material, texture axes, polygon), and selected ground. Also the box around all of it (`box`/`region`) and the build areas (cordons) as `areas`; the editor has no separate drawn region. Units: Source units, +z up. `geometry: true` adds full brush faces, corners and model collision pieces.",
            obj(json!({"geometry": {"type": "boolean", "description": "Include full geometry (faces, corners, collision pieces)."}}), &[]),
        ),
        (
            "get_region",
            "Everything in a box (min/max), a ball (center/radius) or a list of ids. level summary: counts, classes, top materials, lights, ground height range. level objects (default): one item per block (`kind: block`, id, min/max, materials, entity), ground face (`ground_face`: [brush, side], power, material, box, alpha range), thing or light (ent fields, keys, outputs). level geometry adds: block corners and sides (side index, side_id, plane normal and dist, polygon verts, corner_ids, material, u/v texture axes {dir, shift, scale}, rotation, lightmapscale), ground grids (x/y/z/alpha rows every grid_step-th vertex; alpha 0..255 is the blend toward the second texture), thing oriented box and collision pieces (from the model's .phy, else the drawn box). The first page (offset 0) also has materials (shader, base texture, bump, PBR companion maps, texture size in pixels, surface property), lights (color, brightness, radius, cone, direction or to_sun), brush entities, and links (outputs from/to the region with resolved target ids). Paged: items are ordered blocks, ground, things; use offset/limit (at most 3000 a page, geometry 400); a page also stops near max_bytes (default 400000); next_offset is null on the last page. At most 20000 ids.",
            obj(
                area(json!({
                    "ids": {"type": "array", "items": {"type": "integer"}, "description": "Only these ids (things, brushes, brush entities — an entity stands for its brushes)."},
                    "level": {"type": "string", "enum": ["summary", "objects", "geometry"]},
                    "kinds": {"type": "array", "items": {"type": "string", "enum": ["block", "ground", "thing", "light"]}},
                    "offset": {"type": "integer", "minimum": 0},
                    "limit": {"type": "integer", "minimum": 1, "description": "Items per page (default 300, geometry 40)."},
                    "max_bytes": {"type": "integer", "minimum": 4000},
                    "grid_step": {"type": "integer", "minimum": 1, "description": "Ground grids: every n-th vertex (default 1)."},
                    "no_tools": {"type": "boolean", "description": "Leave out tool brushes (clips, triggers, nodraw hulls)."}
                })),
                &[],
            ),
        ),
        (
            "find_space",
            "Free places for an object of size [x, y, z] (Source units, an axis-aligned box) standing on the ground inside a region (min/max or center/radius). The ground is the first surface below the region's top (max z), so keep the top under any ceiling. A place is free when the box, set on the highest ground point under its footprint, meets no block (tool brushes, water and ground ignored) and no thing's collision; the ground under it may not be steeper than max_slope degrees (default 30). Returns spots (origin = footprint centre at ground height, min/max of the box, slope_deg, ground_range = height difference under the footprint), flattest first, then nearest to center; spots do not overlap. `grid: true` adds the probe grid: heights and a map row by row from south (min y) to north, '.' free, '#' blocked, '/' too steep, ' ' no ground.",
            obj(
                area(json!({
                    "size": {"type": "array", "items": {"type": "number", "exclusiveMinimum": 0}, "minItems": 3, "maxItems": 3, "description": "Object size x, y, z in Source units."},
                    "max_slope": {"type": "number", "description": "Degrees, default 30."},
                    "step": {"type": "number", "description": "Probe spacing in units (default: half the smaller footprint side, 8..128)."},
                    "count": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Spots wanted (default 5)."},
                    "clearance": {"type": "number", "description": "Extra free margin around the footprint, units."},
                    "ignore": {"type": "array", "items": {"type": "integer"}, "description": "Ids not counted as obstacles (e.g. the object being moved)."},
                    "grid": {"type": "boolean"}
                })),
                &["size"],
            ),
        ),
        (
            "check_collisions",
            "Overlaps among things and blocks, for the given ids (against everything near them) or within a region. Kinds: thing_thing and thing_block (model collision pieces from .phy, else the drawn box), block_block (exact overlap of the convex solids, not just boxes), and per thing: floating (gap above what is under it), sunk (deeper than a quarter of its height or 8 units), buried (entirely under the ground), no_ground; outside_map / outside_engine_limit (beyond ±16384). Each pair: a, b, depth (units along the shortest way out; depth_exact false when a model piece has too many faces to measure and depth is an upper bound), move_a (one straight move of a that clears every piece of b, checked; missing when none does), hint. A thing with nothing under it but ground above is buried (move_a raises it onto the ground); under_block when a block is above it. Overlaps up to `tolerance` units (default 0.5) are ignored, so touching faces are not reported. Ground brushes and water are not solids here; tool brushes only with tools: true. Stops at limit (complete: false, ask again after fixing or with a smaller area); more than 30000 objects in reach is refused; support is looked at for at most 400 things a call.",
            obj(
                area(json!({
                    "ids": {"type": "array", "items": {"type": "integer"}},
                    "tolerance": {"type": "number", "minimum": 0},
                    "checks": {"type": "array", "items": {"type": "string", "enum": ["thing_thing", "thing_block", "block_block", "support", "outside"]}},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 2000, "description": "Most items returned (default 200)."},
                    "tools": {"type": "boolean"}
                })),
                &[],
            ),
        ),
        (
            "validate_map",
            "One call that checks the map (or a region of it): the editor's problem list (floating/sunk things, twins, missing models, things outside the map, spawn points, area portals, lost decals), brushes (unreadable, degenerate side planes, no volume, sides that make no face, thinner than 1 unit, not convex, sides without material), materials missing from the content, outputs aimed at names nothing carries, names shared where that is an error, cracks between ground faces, engine limits near or over (from the last build and an estimate), the last build's leak, and the state of the editor's own map check. Each item: kind, severity (error, warning, info), id, at [x, y, z], message, fix (the command that fixes it). Errors come first.",
            obj(
                area(json!({
                    "limit": {"type": "integer", "minimum": 1, "description": "Most items returned (default 300)."},
                    "severity": {"type": "array", "items": {"type": "string", "enum": ["error", "warning", "info"]}}
                })),
                &[],
            ),
        ),
        (
            "make_block",
            "Create one brush: a box (min/max), a shape filling the box (shape: wedge, gable, cylinder, spike; sides for a cylinder), or the convex hull of points (each point must be a corner). material for every side (default STONE/STONEWALL006A), materials per side by direction {top, bottom, north (+y), south (-y), east (+x), west (-x)}. class: brush entity class (default func_detail; \"world\" for a world brush that seals the map) with keys. Texture axes are world-aligned at scale 0.25. One undo step; works in «Онлайн». Returns created (brush id), entity, corners (indices used by edit_mesh), faces (side, normal, material).",
            obj(
                json!({
                    "min": v3, "max": v3,
                    "points": {"type": "array", "items": v3, "minItems": 4, "maxItems": 64},
                    "shape": {"type": "string", "enum": ["block", "wedge", "gable", "cylinder", "spike"]},
                    "sides": {"type": "integer", "minimum": 3, "maximum": 32},
                    "material": {"type": "string"},
                    "materials": {"type": "object", "additionalProperties": {"type": "string"}},
                    "class": {"type": "string"},
                    "keys": {"type": "object", "additionalProperties": {"type": "string"}},
                    "select": {"type": "boolean"}
                }),
                &[],
            ),
        ),
        (
            "edit_mesh",
            "Move corners and/or faces of one brush. verts: [{index, delta:[x,y,z]} or {index, to:[x,y,z]}] with corner indices as get_region (geometry) or make_block return them; faces: [{side, delta:[x,y,z]} or {side, dist}] (dist along the side's outward normal; a face's corners all move). Moves at a shared corner add up. The result must stay a convex solid with every corner a real corner and at least 1 unit thick; otherwise nothing changes and the reason is returned. Texture of unchanged sides stays; a moved or tilted face keeps its side id, so decals, overlays and side paint stay on it, and overlays on a face that splits name its pieces (decals_reattached). One undo step. Ground brushes are refused (use ground_edit).",
            obj(
                json!({
                    "brush": {"type": "integer"},
                    "verts": {"type": "array", "items": {"type": "object", "properties": {"index": {"type": "integer", "minimum": 0}, "delta": v3, "to": v3}, "required": ["index"], "additionalProperties": false}},
                    "faces": {"type": "array", "items": {"type": "object", "properties": {"side": {"type": "integer", "minimum": 0}, "delta": v3, "dist": {"type": "number"}}, "required": ["side"], "additionalProperties": false}}
                }),
                &["brush"],
            ),
        ),
        (
            "paint_faces",
            "Set the material and texture alignment of explicit faces ([brush, side] pairs) or every side of brushes, in one undo step, without touching the person's face selection. Applied in this order: material, align (world: axes from the world planes; face: axes in the face plane), rotation (degrees), scale [u, v] (texture units per pixel, 0.25 is the usual), shift [u, v] (pixels), fit (stretch once over the face), justify [left|center|right, top|center|bottom]. Ground brushes: only material.",
            obj(
                json!({
                    "faces": {"type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 2, "maxItems": 2}},
                    "brushes": {"type": "array", "items": {"type": "integer"}},
                    "material": {"type": "string"},
                    "align": {"type": "string", "enum": ["world", "face"]},
                    "scale": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2},
                    "shift": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2},
                    "rotation": {"type": "number"},
                    "fit": {"type": "boolean"},
                    "justify": {"type": "array", "items": {"type": "string"}, "minItems": 2, "maxItems": 2}
                }),
                &[],
            ),
        ),
        (
            "ground_edit",
            "Ground (displacements). op create: turn brush faces [brush, side] into ground of power 2..4 (refused in «Онлайн»). op heights: one ground face (brush, side): heights = n×n numbers row by row in the order get_region geometry gives (absolute z with mode set, offsets with mode add) and/or alphas n×n (0..255, blend toward the second texture). op brush: a round brush at center [x, y] with radius (units) over every ground face it reaches: mode raise/lower (strength = units at the centre, default 16), smooth (strength 0..1), flatten (toward level, default the ground height at the centre; strength 0..1), paint (alpha toward level 0..255; strength 0..1). Falloff is smooth to the rim. Borders shared with neighbouring faces are kept closed and paint is evened across them; in «Онлайн» the edit is refused when any face it reaches, neighbours included, is held by someone. One undo step; heights and brush work in «Онлайн».",
            obj(
                json!({
                    "op": {"type": "string", "enum": ["create", "heights", "brush"]},
                    "faces": {"type": "array", "items": {"type": "array", "items": {"type": "integer"}, "minItems": 2, "maxItems": 2}},
                    "power": {"type": "integer", "minimum": 2, "maximum": 4},
                    "brush": {"type": "integer"},
                    "side": {"type": "integer"},
                    "heights": {"type": "array", "items": {"type": "number"}},
                    "alphas": {"type": "array", "items": {"type": "number"}},
                    "mode": {"type": "string", "enum": ["set", "add", "raise", "lower", "smooth", "flatten", "paint"]},
                    "center": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2},
                    "radius": {"type": "number", "exclusiveMinimum": 0, "maximum": 8192},
                    "strength": {"type": "number"},
                    "level": {"type": "number"}
                }),
                &["op"],
            ),
        ),
        (
            "optimize_report",
            "What makes the map slow and why, in figures and id lists, for the whole map, a region (min/max or center/radius) or ids. Counted on a background thread once per map revision: while it counts the answer is {busy: true, retry_ms} - call again. Findings (each: part, kind, severity error|warning|info, count, ids (paged by offset/limit; ids_next), box, why, fix = the command that fixes it, auto = whether optimize_fix does it): overlaps - block_inside (spare block wholly inside another), block_twin (two identical blocks), block_into (with common volume), overlap_cluster (512-unit squares with 3+ overlapping pairs); faces - hidden_face (world faces covered by func_detail, kept by the build), covered_detail_face, face_on_ground (block bottoms on or under the ground), face_to_void (outer hull faces), fine_lightmap (big faces with lightmapscale under 16); visibility - detail_candidate (small world blocks better as func_detail), slanted_world_block, detail_on_leak (func_detail on the last leak trail), open_map, portal_trouble, door_without_portal; things - prop_no_fade, thing_in_block, thing_under_ground, thing_twin, dynamic_could_be_static, tiny_prop_shadow, prop_heap (20+ models in a 256-unit square); ground - ground_too_fine (could be a power lower with the same shape), ground_under_blocks; lights - light_crowd, light_huge (reach over 2048), light_dynamic, light_switchable; limits - engine_limit (over = error, close = warning). Also counts (blocks by role, sides, overlap pairs, things by class, top models by triangles, ground faces by power, lights, water, decals, overlays, ropes, particles, sounds, cubemaps, hint/areaportal/occluder brushes, open_share = share of the ground plan without tall walls), limits (percent used of each engine limit, first_to_fill), build (estimated seconds of a draft and a full build, last .bsp size, lightmap estimate). With ids: overlaps_of = for each id the blocks it goes into, with volumes (how many blocks are in each other). only: [parts] answers just those parts (overlaps, faces, visibility, things, ground, lights, entities, limits, build, density). density (with only density or detail full): load per square cell of `cell` units (default 1024): blocks, sides, things, model triangles, ground faces, overlaps, lights; hottest first, paged. Units: Source units, +z up.",
            obj(
                area(json!({
                    "ids": {"type": "array", "items": {"type": "integer"}, "description": "Only these blocks, things or brush entities (an entity stands for its brushes)."},
                    "detail": {"type": "string", "enum": ["summary", "full"], "description": "summary (default): up to 20 ids per finding; full: up to 500 and the density grid."},
                    "only": {"type": "array", "items": {"type": "string", "enum": ["overlaps", "faces", "visibility", "things", "ground", "lights", "entities", "limits", "build", "density"]}},
                    "cell": {"type": "number", "minimum": 64, "description": "Density cell size, units (default 1024)."},
                    "offset": {"type": "integer", "minimum": 0, "description": "Skip this many ids in every finding (and density cells)."},
                    "limit": {"type": "integer", "minimum": 1, "description": "Ids per finding on this page."}
                })),
                &[],
            ),
        ),
        (
            "optimize_fix",
            "Apply one of the editor's optimisation fixes to ids (blocks, things or brush entities), a region (min/max or center/radius) or, with neither, the whole map. One undo step; answers what changed (ids). ops: nodraw_hidden - paint TOOLS/TOOLSNODRAW on world faces covered by func_detail (old materials kept beside the map: opt {op:\"hidden_restore\"} gives them back); fix_overlaps - blocks in blocks: remove spare blocks inside others and twins, trim a block's hidden part or paint buried sides nodraw (kind: into, inside, twin or covered to do one kind; world blocks give way only to world so the map stays sealed); delete_duplicates - twin blocks and things of the same class, model, place and pose (the lowest id stays); to_detail - world blocks into one func_detail (only small blocks the editor offers unless force: true; detail does not seal, check leaks after with ready {op:\"holes\"}); to_world - func_detail blocks back into the world (to_detail and to_world rewrite at most 300 blocks a call: left says how many remain, send the same request again); fade - fademindist/fademaxdist on props: by model size (small and middle models), or metres for every copy; force also redoes copies that already fade; props_static - movable props nothing drives become prop_static; props_shadows - palm-sized props stop casting baked shadows; lower_ground - ground faces that keep their shape on a coarser grid get it (whole map only, refused in «Онлайн»); door_portals - an area portal in the opening of each door the walls close all round. On a big map the search behind fix_overlaps, delete_duplicates and to_detail runs in the background and nodraw_hidden waits for the report's analysis: the answer is then {busy: true, retry_ms}; send the same request again, and the change is made by the call that gets the result. In «Онлайн» the change is refused when anything it writes is held by another participant. At most 20000 ids.",
            obj(
                area(json!({
                    "op": {"type": "string", "enum": ["nodraw_hidden", "fix_overlaps", "delete_duplicates", "to_detail", "to_world", "fade", "props_static", "props_shadows", "lower_ground", "door_portals"]},
                    "ids": {"type": "array", "items": {"type": "integer"}},
                    "kind": {"type": "string", "enum": ["into", "inside", "twin", "covered"]},
                    "metres": {"type": "number", "exclusiveMinimum": 0},
                    "force": {"type": "boolean"}
                })),
                &["op"],
            ),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: V3, hi: V3) -> Body {
        Body::from_box(lo, hi)
    }

    fn turned_box(c: V3, half: f64, deg: f64) -> Body {
        let (s, co) = deg.to_radians().sin_cos();
        let ax = [co, s, 0.0];
        let ay = [-s, co, 0.0];
        let az = [0.0, 0.0, 1.0];
        let mut pts = Vec::new();
        for i in 0..8 {
            let sx = if i & 1 == 0 { -half } else { half };
            let sy = if i & 2 == 0 { -half } else { half };
            let sz = if i & 4 == 0 { -half } else { half };
            pts.push(add(c, add(add(mul(ax, sx), mul(ay, sy)), mul(az, sz))));
        }
        Body::from_obb(pts, [ax, ay, az])
    }

    #[test]
    fn boxes_overlap_with_depth_and_way_out() {
        let a = cube([0.0; 3], [64.0; 3]);
        let b = cube([48.0, 0.0, 0.0], [112.0, 64.0, 64.0]);
        let (d, dir) = overlap(&a, &b, 0.5).unwrap();
        assert!((d - 16.0).abs() < 1e-9, "{d}");
        assert_eq!(dir, [-1.0, 0.0, 0.0]);
        // touching faces are not an overlap
        let c = cube([64.0, 0.0, 0.0], [128.0, 64.0, 64.0]);
        assert!(overlap(&a, &c, 0.5).is_none());
        assert!(overlap(&a, &cube([200.0; 3], [300.0; 3]), 0.5).is_none());
    }

    #[test]
    fn turned_boxes_apart_though_their_boxes_meet() {
        // two diamonds corner to corner: their bounding boxes overlap, the solids do not
        let a = turned_box([0.0, 0.0, 0.0], 32.0, 45.0);
        let b = turned_box([64.0, 64.0, 0.0], 32.0, 45.0);
        assert!(boxes_touch((a.lo, a.hi), (b.lo, b.hi), 0.0));
        assert!(overlap(&a, &b, 0.0).is_none());
        let b = turned_box([40.0, 40.0, 0.0], 32.0, 45.0);
        let (d, _) = overlap(&a, &b, 0.0).unwrap();
        assert!(d > 1.0, "{d}");
    }

    #[test]
    fn model_pieces_get_their_real_faces_and_the_true_depth() {
        // a cube's corners with points inside: the hull keeps the corners and finds the six faces
        let mut pts: Vec<V3> = (0..8).map(|i| [if i & 1 == 0 { 0.0 } else { 64.0 }, if i & 2 == 0 { 0.0 } else { 64.0 }, if i & 4 == 0 { 0.0 } else { 64.0 }]).collect();
        pts.extend([[32.0; 3], [10.0, 20.0, 30.0], [32.0, 0.0, 32.0]]);
        let tris = hull_tris(&pts).unwrap();
        assert_eq!(tris.len(), 12, "{tris:?}");
        for t in &tris {
            let n = cross(sub(pts[t[1]], pts[t[0]]), sub(pts[t[2]], pts[t[0]]));
            assert!(dot(n, sub(pts[t[0]], [32.0; 3])) > 0.0, "outward");
        }
        let h = Body::from_hull(pts.clone(), &[]);
        assert!(h.exact());
        assert_eq!(h.pts.len(), 8);
        // a tetrahedron's corner into the cube's corner region: the point cloud without faces overstates the
        // depth, the hull with its faces gives the true one
        let tet = vec![[60.0, 60.0, 60.0], [120.0, 60.0, 60.0], [60.0, 120.0, 60.0], [60.0, 60.0, 120.0]];
        let bare = Body::from_points(tet.clone(), &[]);
        let real = Body::from_hull(tet.clone(), &[]);
        let (d_real, _) = overlap(&h, &real, 0.0).unwrap();
        let (d_bare, _) = overlap(&h, &bare, 0.0).unwrap();
        assert!(d_real <= d_bare + 1e-9, "{d_real} {d_bare}");
        assert!(depth_exact(&h, &real) && !depth_exact(&h, &bare));
        // the same tetrahedron as brush faces agrees with its hull
        let faces: Vec<(Vec<V3>, V3)> = hull_tris(&tet).unwrap().iter().map(|t| (t.iter().map(|i| tet[*i]).collect(), unit(cross(sub(tet[t[1]], tet[t[0]]), sub(tet[t[2]], tet[t[0]]))).unwrap())).collect();
        let brush = Body::from_faces(&faces).unwrap();
        let (d_brush, _) = overlap(&h, &brush, 0.0).unwrap();
        assert!((d_brush - d_real).abs() < 1e-6, "{d_brush} {d_real}");
        assert!(hull_tris(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]]).is_none(), "flat: no volume");
    }

    #[test]
    fn the_move_clears_every_piece_not_just_the_deepest() {
        let a = vec![cube([0.0; 3], [10.0; 3])];
        // a thing of two pieces: one overlaps `a` by 2 on its -x side, the other stands 1 unit off its +x side
        let b = vec![cube([-20.0, 0.0, 0.0], [2.0, 10.0, 10.0]), cube([11.0, 0.0, 0.0], [30.0, 10.0, 10.0])];
        let (_, dir) = overlap(&a[0], &b[0], 0.5).unwrap();
        let naive = mul(dir, 2.5);
        assert!(b.iter().any(|y| overlap(&a[0].moved(naive), y, 0.5).is_some()), "the deepest pair alone pushes it into the other piece");
        let c = contact(&a, &b, 0.5).unwrap();
        assert!((c.depth - 2.0).abs() < 1e-9 && c.exact);
        let mv = c.mv.unwrap();
        assert!(b.iter().all(|y| overlap(&a[0].moved(mv), y, 0.5).is_none()), "{mv:?}");
        // boxed in on every side: no straight move is offered
        let walls = vec![cube([-5.0, -5.0, -5.0], [15.0, 15.0, 15.0])];
        let inside = vec![cube([0.0; 3], [10.0; 3])];
        let c = contact(&inside, &walls, 0.5).unwrap();
        let mv = c.mv.unwrap();
        assert!(overlap(&inside[0].moved(mv), &walls[0], 0.5).is_none());
    }

    #[test]
    fn severities_of_the_editors_problems_are_words() {
        assert_eq!(problem_severity(crate::work::Trouble::NoSpawn.severity()), "error");
        assert_eq!(problem_severity(crate::work::Trouble::NoModel.severity()), "error");
        assert_eq!(problem_severity(crate::work::Trouble::Floating.severity()), "warning");
        assert_eq!(problem_severity(crate::work::Trouble::Sunk.severity()), "info");
    }

    #[test]
    fn pages_make_only_their_rows_and_requests_have_caps() {
        let made = std::cell::Cell::new(0usize);
        let rows: Vec<usize> = (0..10_000).collect();
        let (p, next, _) = page_lazy(&rows, 100, 5, 1 << 20, |i| {
            made.set(made.get() + 1);
            json!(i)
        });
        assert_eq!(p.len(), 5);
        assert_eq!(next, Some(105));
        assert_eq!(made.get(), 5);
        assert!(ids_fit(Some(&vec![1; MAX_IDS + 1])).is_err());
        assert!(ids_fit(Some(&vec![1; 10])).is_ok());
        assert!(matches!(offload(&World::new(), "k".into(), 3, || 7), Ok(Ok(7))));
    }

    fn top_side(text: &str) -> u64 {
        side_normals(text).into_iter().find(|(_, n)| n.is_some_and(|n| n[2] > 0.99)).and_then(|s| s.0).unwrap()
    }

    #[test]
    fn a_moved_face_keeps_its_side_and_a_split_one_hands_on_its_decal() {
        let mut next = 100u64;
        let mut fresh = || {
            next += 1;
            next
        };
        let text = crate::brushedit::box_solid([0.0; 3], [64.0, 64.0, 64.0], "DEV/DEV_MEASUREGENERIC01B", &mut fresh);
        let top = top_side(&text);
        let decal_sides = format!("{top}");
        // the top face lifted: one new face where the old one was
        let ups: Vec<V3> = crate::reshape::corners(&text).into_iter().filter(|c| c[2] > 63.0).collect();
        let to: Vec<V3> = ups.iter().map(|c| add(*c, [0.0, 0.0, 16.0])).collect();
        let moved = crate::reshape::move_corners(&text, &ups, &to, &mut fresh).unwrap();
        assert_ne!(top_side(&moved), top, "the reshape alone gives the moved face a new id");
        let (kept, split) = keep_side_ids(&text, &moved);
        assert_eq!(top_side(&kept), top);
        assert!(split.is_empty());
        assert_eq!(overlay_sides_after(&decal_sides, &split), None, "the decal needs no change");
        assert!((thickness(&kept).unwrap() - 64.0).abs() < 1e-6);
        // one corner of the top raised: the top becomes two faces, the decal names both
        let c = ups[0];
        let moved = crate::reshape::move_corners(&text, &[c], &[add(c, [0.0, 0.0, 16.0])], &mut fresh).unwrap();
        let (kept, split) = keep_side_ids(&text, &moved);
        let pieces = split.get(&top).cloned().unwrap_or_default();
        assert_eq!(pieces.len(), 2, "{split:?}");
        let after = overlay_sides_after(&decal_sides, &split).unwrap();
        let named: BTreeSet<u64> = after.split_whitespace().map(|s| s.parse().unwrap()).collect();
        let have: BTreeSet<u64> = side_normals(&kept).into_iter().filter_map(|s| s.0).collect();
        assert!(named.iter().all(|i| have.contains(i)), "{named:?} {have:?}");
        // the other sides keep their ids
        let before: BTreeSet<u64> = side_normals(&text).into_iter().filter_map(|s| s.0).collect();
        assert_eq!(before.difference(&have).copied().collect::<Vec<_>>(), vec![top]);
    }

    #[test]
    fn thickness_is_measured_between_supporting_planes() {
        let mut n = 0u64;
        let mut fresh = || {
            n += 1;
            n
        };
        let slab = crate::brushedit::box_solid([0.0; 3], [64.0, 64.0, 0.5], "DEV/DEV_MEASUREGENERIC01B", &mut fresh);
        assert!((thickness(&slab).unwrap() - 0.5).abs() < 1e-9);
        // a sharp wedge is not a sliver: its sides meet in the edge itself
        let wedge = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0], [64.0, 64.0, 0.0], [0.0, 0.0, 64.0], [0.0, 64.0, 64.0]], "DEV/DEV_MEASUREGENERIC01B", &mut fresh).unwrap();
        assert!(thickness(&wedge).unwrap() > 1.0, "{:?}", thickness(&wedge));
        // the same wedge ending in a face half a unit tall is
        let blunt = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0], [64.0, 64.0, 0.0], [0.0, 0.0, 64.0], [0.0, 64.0, 64.0], [64.0, 0.0, 0.5], [64.0, 64.0, 0.5]], "DEV/DEV_MEASUREGENERIC01B", &mut fresh).unwrap();
        assert!(thickness(&blunt).unwrap() < 0.5 + 1e-6, "{:?}", thickness(&blunt));
        // a slab half a unit thick with one corner raised high is still a sliver over most of it
        let bump = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0], [64.0, 64.0, 0.0], [0.0, 0.0, 0.5], [64.0, 0.0, 0.5], [0.0, 64.0, 0.5], [64.0, 64.0, 24.0]], "DEV/DEV_MEASUREGENERIC01B", &mut fresh).unwrap();
        assert!(thickness(&bump).unwrap() < 1.0, "{:?}", thickness(&bump));
    }

    #[test]
    fn ground_edits_reach_the_neighbours_seams_heights_and_paint() {
        let mut t = crate::terrain::Terrain::default();
        let mut a = flat_patch(0.0, 5, 256.0);
        a.solid = 1;
        let mut b = flat_patch(256.0, 5, 256.0);
        b.solid = 2;
        t.patches = vec![a, b];
        t.by_solid.insert(1, vec![0]);
        t.by_solid.insert(2, vec![1]);
        t.links();
        let k = t.patches[0].pos.iter().position(|v| (v[0] - 256.0).abs() < 1e-6 && (v[1] - 128.0).abs() < 1e-6).unwrap();
        t.patches[0].set_z(k, 40.0);
        t.patches[0].alpha[k] = 200.0;
        let changed: BTreeSet<usize> = [0].into_iter().collect();
        let shape_only = ground_final(&mut t, &changed, true, false, &[]);
        assert!(shape_only.contains(&1), "the neighbour's border follows");
        let j = t.patches[1].pos.iter().position(|v| (v[0] - 256.0).abs() < 1e-6 && (v[1] - 128.0).abs() < 1e-6).unwrap();
        assert!((t.patches[1].pos[j][2] - t.patches[0].pos[k][2]).abs() < 1e-6 && t.patches[1].pos[j][2] > 1.0, "the border meets again");
        assert_eq!(t.patches[1].alpha[j], 0.0, "heights alone leave the paint");
        let painted = ground_final(&mut t, &changed, false, true, &[]);
        assert!(painted.contains(&1));
        assert!((t.patches[1].alpha[j] - 100.0).abs() < 1e-6 && (t.patches[0].alpha[k] - 100.0).abs() < 1e-6, "the blend is even across the seam");
    }

    #[test]
    fn gjk_agrees_with_point_clouds() {
        let tet = |c: V3| Body::from_points(vec![c, add(c, [32.0, 0.0, 0.0]), add(c, [0.0, 32.0, 0.0]), add(c, [0.0, 0.0, 32.0])], &[]);
        let a = tet([0.0; 3]);
        assert!(gjk(&a, &tet([10.0, 10.0, 0.0])));
        // past the slanted face: the boxes meet, the tetrahedra do not
        let b = tet([20.0, 20.0, 1.0]);
        assert!(boxes_touch((a.lo, a.hi), (b.lo, b.hi), 0.0));
        assert!(!gjk(&a, &b));
        assert!(overlap(&a, &b, 0.0).is_none());
    }

    #[test]
    fn brush_solids_overlap_exactly() {
        let mut n = 0;
        let mut id = || {
            n += 1;
            n
        };
        let a = crate::brushedit::box_solid([0.0; 3], [64.0; 3], "DEV/DEV_MEASUREGENERIC01B", &mut id);
        let wedge = crate::reshape::shape_points("wedge", [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], 8).unwrap();
        let w = crate::reshape::solid_from_points(&wedge, "DEV/DEV_MEASUREGENERIC01B", &mut id).unwrap();
        let body = |t: &str| {
            let s = crate::brushedit::parse(t).unwrap();
            let (f, _) = crate::brush::solid_faces(&s);
            Body::from_faces(&f.into_iter().map(|f| (f.verts, f.normal)).collect::<Vec<_>>()).unwrap()
        };
        let (ba, bw) = (body(&a), body(&w));
        assert!(overlap(&ba, &bw, 0.5).is_none(), "side by side");
        let a2 = crate::brushedit::box_solid([40.0, 0.0, 0.0], [100.0, 64.0, 8.0], "DEV/DEV_MEASUREGENERIC01B", &mut id);
        let (d, _) = overlap(&body(&a2), &bw, 0.5).unwrap();
        assert!(d > 0.5);
    }

    #[test]
    fn area_box_ball_and_errors() {
        let a = Area::new(Some([0.0; 3]), Some([100.0; 3]), None, None).unwrap().unwrap();
        assert!(a.touches([90.0; 3], [200.0; 3]));
        assert!(!a.touches([101.0; 3], [200.0; 3]));
        let b = Area::new(None, None, Some([0.0; 3]), Some(10.0)).unwrap().unwrap();
        // the box corner region of the ball's bounding box is outside the ball
        assert!(!b.touches([8.0, 8.0, 8.0], [9.0, 9.0, 9.0]));
        assert!(b.touches([5.0, 0.0, 0.0], [6.0, 1.0, 1.0]));
        assert!(Area::new(Some([0.0; 3]), None, None, None).is_err());
        assert!(Area::new(None, None, None, None).unwrap().is_none());
    }

    #[test]
    fn pages_by_count_and_by_size() {
        let items: Vec<Value> = (0..10).map(|i| json!({"id": i, "pad": "x".repeat(100)})).collect();
        let (p, next, cut) = page(items.clone(), 0, 4, 1 << 20);
        assert_eq!(p.len(), 4);
        assert_eq!(next, Some(4));
        assert!(!cut);
        let (p, next, _) = page(items.clone(), 8, 4, 1 << 20);
        assert_eq!(p.len(), 2);
        assert_eq!(next, None);
        let (p, next, cut) = page(items.clone(), 0, 100, 300);
        assert_eq!(p.len(), 2, "about 120 bytes each");
        assert_eq!(next, Some(2));
        assert!(cut);
        // one item always goes, however big
        let (p, _, _) = page(items, 0, 100, 10);
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn free_spots_skip_slopes_and_obstacles() {
        // 0..512 by 0..512, step 32; a ramp rising 1:1 east of x = 384, a wall at x 128..160
        let step = 32.0;
        let n = 17;
        let h: Vec<Option<f64>> = (0..n * n)
            .map(|k| {
                let x = (k % n) as f64 * step;
                Some(if x > 384.0 { x - 384.0 } else { 0.0 })
            })
            .collect();
        let g = Ground { x0: 0.0, y0: 0.0, step, nx: n, ny: n, h };
        let wall = Body::from_box([128.0, 0.0, 0.0], [160.0, 512.0, 128.0]);
        let blocked = |lo: V3, hi: V3| overlap(&Body::from_box(lo, hi), &wall, 0.25).is_some();
        let (spots, map) = free_spots(&g, [64.0, 64.0, 64.0], 20.0, [256.0, 256.0], 50, &blocked);
        assert!(!spots.is_empty());
        for s in &spots {
            assert!(s.slope <= 20.0);
            assert!(s.center[0] + 32.0 <= 128.0 || s.center[0] - 32.0 >= 160.0, "{s:?} is in the wall");
            assert!(s.center[0] + 32.0 <= 384.0 + 1e-9, "{s:?} is on the ramp");
        }
        // spots do not overlap one another
        for (i, a) in spots.iter().enumerate() {
            for b in &spots[i + 1..] {
                assert!((a.center[0] - b.center[0]).abs() >= 64.0 || (a.center[1] - b.center[1]).abs() >= 64.0);
            }
        }
        assert!(map.iter().any(|r| r.contains('#')));
        assert!(map.iter().any(|r| r.contains('/')));
        // the first is the nearest flat one to the preferred point
        let d = |s: &Spot| ((s.center[0] - 256.0).powi(2) + (s.center[1] - 256.0).powi(2)).sqrt();
        assert!(spots.iter().all(|s| d(&spots[0]) <= d(s) + 1e-9));
    }

    #[test]
    fn mesh_moves_keep_or_refuse_convexity() {
        let mut n = 100;
        let text = crate::brushedit::box_solid([0.0; 3], [64.0; 3], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        let corners = crate::reshape::corners(&text);
        let top: Vec<usize> = (0..corners.len()).filter(|i| corners[*i][2] > 32.0).collect();
        // one top corner up: still convex (the top becomes slanted sides)
        let pairs = mesh_targets(&text, &[VertMove { index: top[0], delta: Some([0.0, 0.0, 32.0]), to: None }], &[]).unwrap();
        let (from, to): (Vec<V3>, Vec<V3>) = pairs.into_iter().unzip();
        let mut m = 500;
        assert!(crate::reshape::move_corners(&text, &from, &to, || {
            m += 1;
            m
        })
        .is_ok());
        // one top corner pushed down into the box: a dent, refused
        let pairs = mesh_targets(&text, &[VertMove { index: top[0], to: Some([32.0, 32.0, 32.0]), delta: None }], &[]).unwrap();
        let (from, to): (Vec<V3>, Vec<V3>) = pairs.into_iter().unzip();
        assert!(crate::reshape::move_corners(&text, &from, &to, || {
            m += 1;
            m
        })
        .is_err());
        // the top face up by 16 along its normal moves its four corners
        let solid = crate::brushedit::parse(&text).unwrap();
        let (faces, _) = crate::brush::solid_faces(&solid);
        let up = faces.iter().find(|f| f.normal[2] > 0.9).unwrap().side_index;
        let pairs = mesh_targets(&text, &[], &[FaceMove { side: up, delta: None, dist: Some(16.0) }]).unwrap();
        assert_eq!(pairs.len(), 4);
        assert!(pairs.iter().all(|(a, b)| (b[2] - a[2] - 16.0).abs() < 1e-9));
        let (from, to): (Vec<V3>, Vec<V3>) = pairs.into_iter().unzip();
        let out = crate::reshape::move_corners(&text, &from, &to, || {
            m += 1;
            m
        })
        .unwrap();
        let (lo, hi) = bounds_of(&crate::reshape::corners(&out));
        assert_eq!((lo[2], hi[2]), (0.0, 80.0));
        assert!(brush_faults(&out).is_empty(), "{:?}", brush_faults(&out));
        assert!(mesh_targets(&text, &[VertMove { index: 99, delta: Some([1.0; 3]), to: None }], &[]).is_err());
    }

    #[test]
    fn brush_faults_find_broken_brushes() {
        let mut n = 0;
        let good = crate::brushedit::box_solid([0.0; 3], [64.0; 3], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        assert!(brush_faults(&good).is_empty());
        // all six planes of a box squashed onto one plane: no volume
        let flat = good.replace("64", "0");
        assert!(brush_faults(&flat).iter().any(|f| f.1 == "error"), "{:?}", brush_faults(&flat));
        let nomat = good.replacen("DEV/DEV_MEASUREGENERIC01B", "", 1);
        assert!(brush_faults(&nomat).iter().any(|f| f.0 == "no_material"));
        let thin = crate::brushedit::box_solid([0.0; 3], [64.0, 64.0, 0.5], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        assert!(brush_faults(&thin).iter().any(|f| f.0 == "thin_brush"));
    }

    fn flat_patch(x0: f64, n: usize, size: f64) -> crate::terrain::Patch {
        let mut p = crate::terrain::Patch { n, power: 2, normal: [0.0, 0.0, 1.0], ..Default::default() };
        for r in 0..n {
            for c in 0..n {
                let v = [x0 + c as f64 * size / (n - 1) as f64, r as f64 * size / (n - 1) as f64, 0.0];
                p.flat.push(v);
                p.pos.push(v);
                p.base.push(v);
                p.nrm.push([0.0, 0.0, 1.0]);
                p.dist.push(0.0);
                p.alpha.push(0.0);
            }
        }
        p.bounds();
        p
    }

    #[test]
    fn ground_brush_raises_flattens_and_paints() {
        let mut ps = vec![flat_patch(0.0, 5, 256.0), flat_patch(256.0, 5, 256.0)];
        let t = brush_patches(&mut ps, [256.0, 128.0], 128.0, "raise", 32.0, 0.0).unwrap();
        assert_eq!(t.len(), 2, "the brush on the shared border reaches both faces");
        // the shared border vertex at the centre rose by the full strength on both faces
        let at = |p: &crate::terrain::Patch, x: f64, y: f64| p.pos.iter().find(|v| (v[0] - x).abs() < 1e-6 && (v[1] - y).abs() < 1e-6).unwrap()[2];
        assert!((at(&ps[0], 256.0, 128.0) - 32.0).abs() < 1e-9);
        assert!((at(&ps[1], 256.0, 128.0) - 32.0).abs() < 1e-9);
        assert_eq!(at(&ps[0], 0.0, 0.0), 0.0, "outside the radius nothing moves");
        brush_patches(&mut ps, [256.0, 128.0], 512.0, "flatten", 1.0, 10.0).unwrap();
        assert!((at(&ps[0], 256.0, 128.0) - 10.0).abs() < 1e-9);
        brush_patches(&mut ps, [0.0, 0.0], 64.0, "paint", 1.0, 255.0).unwrap();
        assert!((ps[0].alpha[0] - 255.0).abs() < 1e-9);
        assert!(brush_patches(&mut ps, [0.0, 0.0], 64.0, "dig", 1.0, 0.0).is_err());
        assert_eq!(falloff(0.0, 10.0), 1.0);
        assert_eq!(falloff(10.0, 10.0), 0.0);
    }

    #[test]
    fn tools_have_unique_names_and_object_schemas() {
        let t = tools();
        let names: HashSet<&str> = t.iter().map(|x| x.0).collect();
        assert_eq!(names.len(), t.len());
        for (n, d, s) in &t {
            assert!(!d.is_empty(), "{n}");
            assert_eq!(s["type"], "object", "{n}");
            assert!(crate::actions::Action::NAMES.contains(n), "{n} is not a command");
        }
    }

    #[test]
    fn requests_parse_as_commands() {
        let a: crate::actions::Action = serde_json::from_value(json!({"cmd": "get_region", "min": [0, 0, 0], "max": [10, 10, 10], "level": "geometry"})).unwrap();
        assert!(matches!(a, crate::actions::Action::GetRegion(RegionReq { level: Level::Geometry, .. })));
        let a: crate::actions::Action = serde_json::from_value(json!({"cmd": "get_selection"})).unwrap();
        assert!(matches!(a, crate::actions::Action::GetSelection(_)));
        let a: crate::actions::Action = serde_json::from_value(json!({"cmd": "edit_mesh", "brush": 5, "verts": [{"index": 1, "delta": [0, 0, 8]}]})).unwrap();
        assert!(matches!(a, crate::actions::Action::EditMesh(_)));
        assert!(serde_json::from_value::<crate::actions::Action>(json!({"cmd": "find_space", "min": [0, 0, 0], "max": [1, 1, 1]})).is_err(), "size is required");
        assert!(serde_json::from_value::<crate::actions::Action>(json!({"cmd": "check_collisions", "bogus": 1})).is_err());
        let a: crate::actions::Action = serde_json::from_value(json!({"cmd": "optimize_report", "only": ["overlaps", "density"], "cell": 512, "detail": "full"})).unwrap();
        assert!(matches!(a, crate::actions::Action::OptimizeReport(_)));
        let a: crate::actions::Action = serde_json::from_value(json!({"cmd": "optimize_fix", "op": "fix_overlaps", "kind": "inside", "ids": [3]})).unwrap();
        assert!(matches!(a, crate::actions::Action::OptimizeFix(_)));
        assert!(serde_json::from_value::<crate::actions::Action>(json!({"cmd": "optimize_fix"})).is_err(), "op is required");
    }

    fn opt_box(id: u64, lo: V3, hi: V3, class: Option<&str>) -> crate::opt::detail::SolidIn {
        let mut n = id * 100;
        let text = crate::brushedit::box_solid(lo, hi, "CONCRETE/CONCRETEFLOOR001A", || {
            n += 1;
            n
        });
        crate::opt::detail::SolidIn { id, text, class: class.map(String::from) }
    }

    fn opt_look(m: &str) -> Look {
        if m == "tools/toolsnodraw" {
            Look::Nodraw
        } else if m.starts_with("tools/") {
            Look::Other
        } else {
            Look::Solid
        }
    }

    fn opt_run(solids: Vec<crate::opt::detail::SolidIn>, things: Vec<OptThing>, patches: Vec<OptPatch>) -> Analysis {
        analyse(OptInput { solids, things, patches, ..Default::default() }, &opt_look, &|_| false)
    }

    #[test]
    fn blocks_in_blocks_twins_and_joins_are_told_apart() {
        let a = opt_run(
            vec![
                opt_box(1, [0.0; 3], [256.0; 3], None),
                opt_box(2, [64.0; 3], [128.0; 3], None),
                opt_box(3, [1000.0, 0.0, 0.0], [1064.0, 64.0, 64.0], None),
                opt_box(4, [1000.0, 0.0, 0.0], [1064.0, 64.0, 64.0], Some("func_detail")),
                opt_box(5, [200.0, 0.0, 0.0], [400.0, 64.0, 64.0], None),
                opt_box(6, [2000.0, 0.0, 0.0], [2064.0, 64.0, 64.0], None),
            ],
            vec![],
            vec![],
        );
        let find = |x: u64, y: u64| a.pairs.iter().find(|p| (p.a, p.b) == (x, y)).map(|p| (p.what, p.vol.round()));
        assert_eq!(find(2, 1), Some(("inside", 64.0 * 64.0 * 64.0)));
        assert_eq!(find(4, 3), Some(("twin", 64.0 * 64.0 * 64.0)));
        assert_eq!(find(5, 1), Some(("into", 56.0 * 64.0 * 64.0)));
        assert!(a.pairs.iter().all(|p| p.a != 6 && p.b != 6), "a block alone overlaps nothing");
        assert_eq!(a.pairs.len(), 3, "{:?}", a.pairs);
        let per = overlaps_of(&a, &[1]);
        assert_eq!(per[0]["count"], 2);
    }

    #[test]
    fn a_world_floor_under_detail_is_a_hidden_face() {
        let a = opt_run(vec![opt_box(1, [0.0, 0.0, -16.0], [512.0, 512.0, 0.0], None), opt_box(2, [0.0, 0.0, 0.0], [512.0, 512.0, 16.0], Some("func_detail"))], vec![], vec![]);
        assert_eq!(a.hidden.len(), 1, "{:?}", a.hidden);
        assert_eq!(a.hidden[0].brush, 1);
        assert!((a.hidden[0].at[2]).abs() < 0.01 && (a.hidden[0].area - 512.0 * 512.0).abs() < 1.0);
        // the platform's bottom lies on the world floor: the build drops it, it is not offered
        assert!(a.hidden.iter().all(|h| h.brush != 2));
    }

    fn opt_patch(power: u32, z: impl Fn(usize, usize) -> f64) -> OptPatch {
        let n = (1usize << power) + 1;
        let step = 512.0 / (n - 1) as f64;
        let mut pos = Vec::new();
        for r in 0..n {
            for c in 0..n {
                pos.push([c as f64 * step, r as f64 * step, z(r, c)]);
            }
        }
        OptPatch { solid: 9, side: 0, power, n, pos, alpha: vec![0.0; n * n], frame: [[0.0, 0.0, 0.0], [512.0, 0.0, 0.0], [0.0, 512.0, 0.0]], lo: [0.0, 0.0, -64.0], hi: [512.0, 512.0, 64.0], floor: true }
    }

    #[test]
    fn ground_that_a_coarser_grid_keeps_is_found() {
        assert!(patch_could_lower(&opt_patch(4, |_, _| 0.0)));
        assert!(patch_could_lower(&opt_patch(3, |r, _| r as f64 * 4.0)), "an even slope survives");
        assert!(!patch_could_lower(&opt_patch(3, |r, c| if r == 3 && c == 3 { 20.0 } else { 0.0 })), "a bump on a dropped vertex stays");
        assert!(!patch_could_lower(&opt_patch(2, |_, _| 0.0)), "power 2 is the coarsest");
        let p = opt_patch(3, |r, _| r as f64 * 4.0);
        let g = GroundAt::new(std::slice::from_ref(&p));
        assert!((g.z(100.0, 256.0).unwrap() - 16.0).abs() < 0.01, "row 4 of 8 at 4 units a row");
        assert!(g.z(600.0, 10.0).is_none());
    }

    #[test]
    fn things_twins_in_blocks_under_ground_and_without_fade() {
        let thing = |id: u64, at: V3, half: f64| OptThing { id, class: "prop_static".into(), model: Some("models/a.mdl".into()), at, lo: sub(at, [half; 3]), hi: add(at, [half; 3]), size: 40.0, tris: 300, ..Default::default() };
        let mut things = vec![thing(10, [700.0, 0.0, 10.0], 8.0), thing(11, [700.0, 0.0, 10.0], 8.0), thing(12, [64.0, 64.0, 64.0], 8.0), thing(13, [900.0, 100.0, -100.0], 8.0)];
        things[1].fade = true;
        let a = opt_run(vec![opt_box(1, [0.0; 3], [128.0; 3], None)], things, vec![opt_patch(2, |_, _| 0.0)]);
        assert_eq!(a.thing_twins, vec![(11, 10)]);
        assert_eq!(a.in_block, vec![(12, 1)]);
        assert!(a.under_ground.is_empty(), "no ground under x=900");
        assert_eq!(a.no_fade, vec![10, 12, 13], "the copy that fades is left out");
        let a2 = opt_run(vec![], vec![thing(20, [256.0, 256.0, -40.0], 8.0)], vec![opt_patch(2, |_, _| 0.0)]);
        assert_eq!(a2.under_ground.len(), 1);
    }

    #[test]
    fn density_ranks_cells_and_pages() {
        let mut solids = Vec::new();
        for i in 0..5 {
            solids.push(opt_box(i + 1, [i as f64 * 70.0, 0.0, 0.0], [i as f64 * 70.0 + 64.0, 64.0, 64.0], None));
        }
        solids.push(opt_box(9, [5000.0, 5000.0, 0.0], [5064.0, 5064.0, 64.0], None));
        let a = opt_run(solids, vec![], vec![]);
        let all = |_: Option<u64>, _: V3, _: V3| true;
        let cells = density(&a, 1024.0, &all);
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[0]["blocks"], 5);
        assert_eq!(cells[0]["sides"], 30);
        assert_eq!(cells[1]["min"], json!([4096.0, 4096.0]));
        let (p, next) = page_list(cells.clone(), 0, 1);
        assert_eq!((p.len(), next), (1, Some(1)));
        let (p, next) = page_list(cells, 1, 5);
        assert_eq!((p.len(), next), (1, None));
        // a region keeps only what touches it
        let area = Area::new(Some([4000.0, 4000.0, -10.0]), Some([6000.0, 6000.0, 100.0]), None, None).unwrap();
        let only = opt_area_filter(area, None);
        assert_eq!(density(&a, 1024.0, &only).len(), 1);
        let (f, counts) = build_findings(&a, &only);
        assert!(f.iter().all(|x| x.part != "overlaps"));
        assert_eq!(counts["blocks"], 1);
    }

    #[test]
    fn findings_carry_kind_fix_and_paged_ids() {
        let mut solids = vec![opt_box(1, [0.0; 3], [512.0; 3], None)];
        for i in 0..3 {
            solids.push(opt_box(10 + i, [32.0 + i as f64 * 100.0, 32.0, 32.0], [96.0 + i as f64 * 100.0, 96.0, 96.0], None));
        }
        let a = opt_run(solids, vec![], vec![]);
        let all = |_: Option<u64>, _: V3, _: V3| true;
        let (f, counts) = build_findings(&a, &all);
        let inside = f.iter().find(|x| x.kind == "block_inside").unwrap();
        assert_eq!(inside.items.len(), 3);
        assert!(inside.auto && inside.fix.contains("fix_overlaps"));
        assert_eq!(counts["inside"], 3);
        let ids = Some([11u64].into_iter().collect::<HashSet<u64>>());
        let one = opt_area_filter(None, ids.as_ref());
        let (f, _) = build_findings(&a, &one);
        assert_eq!(f.iter().find(|x| x.kind == "block_inside").unwrap().items.len(), 1, "a pair counts when either block is asked for");
    }
}
