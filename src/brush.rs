//! Brush and displacement geometry from VMF solids.
//! The face-clipping and displacement-grid approach follows plumber_core's solid_builder
//! (github.com/lasa01/plumber_core, MIT/Apache-2.0), reimplemented for this viewer.

use source_vmf::vmf::world::{DispInfo, Side, Solid};

pub type V3 = [f64; 3];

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
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { mul(a, 1.0 / l) } else { a }
}
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, mul(sub(b, a), t))
}

fn nums(s: &str) -> Vec<f64> {
    s.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '[' || c == ']')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect()
}

pub struct Axis {
    pub dir: V3,
    pub shift: f64,
    pub scale: f64,
}

pub fn parse_axis(s: &str) -> Option<Axis> {
    let v = nums(s);
    if v.len() < 5 {
        return None;
    }
    let scale = if v[4].abs() < 1e-6 { 0.25 } else { v[4] };
    Some(Axis { dir: [v[0], v[1], v[2]], shift: v[3], scale })
}

pub struct Plane {
    pub n: V3,
    pub d: f64,
}

pub fn parse_plane(s: &str) -> Option<(Plane, [V3; 3])> {
    let v = nums(s);
    if v.len() < 9 {
        return None;
    }
    let p0 = [v[0], v[1], v[2]];
    let p1 = [v[3], v[4], v[5]];
    let p2 = [v[6], v[7], v[8]];
    let n = cross(sub(p2, p0), sub(p1, p0));
    if dot(n, n) < 1e-12 {
        return None;
    }
    let n = norm(n);
    Some((Plane { n, d: dot(n, p0) }, [p0, p1, p2]))
}

/// Polygon of one side, counter-clockwise seen from outside the brush.
fn base_winding(p: &Plane) -> Vec<V3> {
    let up = if p.n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let r = norm(cross(up, p.n));
    let u = cross(p.n, r);
    let c = mul(p.n, p.d);
    let s = 131072.0;
    vec![
        add(c, add(mul(r, -s), mul(u, -s))),
        add(c, add(mul(r, s), mul(u, -s))),
        add(c, add(mul(r, s), mul(u, s))),
        add(c, add(mul(r, -s), mul(u, s))),
    ]
}

/// Keeps the part of `poly` behind `p` (n·x <= d).
fn clip(poly: &[V3], p: &Plane, eps: f64) -> Vec<V3> {
    let mut out = Vec::with_capacity(poly.len() + 2);
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let da = dot(p.n, a) - p.d;
        let db = dot(p.n, b) - p.d;
        if da <= eps {
            out.push(a);
        }
        if (da < -eps && db > eps) || (da > eps && db < -eps) {
            let t = da / (da - db);
            out.push(lerp(a, b, t));
        }
    }
    out
}

pub struct Face {
    pub side_index: usize,
    pub verts: Vec<V3>,
    pub normal: V3,
}

pub fn solid_faces(solid: &Solid) -> (Vec<Face>, Vec<Option<Plane>>) {
    let planes: Vec<Option<Plane>> = solid.sides.iter().map(|s| parse_plane(&s.plane).map(|p| p.0)).collect();
    let mut faces = Vec::new();
    for (i, p) in planes.iter().enumerate() {
        let Some(p) = p else { continue };
        let mut poly = base_winding(p);
        for (j, q) in planes.iter().enumerate() {
            if i == j {
                continue;
            }
            let Some(q) = q else { continue };
            // identical plane from a duplicate side: keep the first one only
            if dot(p.n, q.n) > 0.999999 && (p.d - q.d).abs() < 1e-4 {
                if j < i {
                    poly.clear();
                    break;
                }
                continue;
            }
            poly = clip(&poly, q, 0.01);
            if poly.len() < 3 {
                break;
            }
        }
        // weld near-duplicate points produced by clipping
        let mut w: Vec<V3> = Vec::with_capacity(poly.len());
        for v in poly {
            if w.last().map(|l| dot(sub(*l, v), sub(*l, v)) > 1e-6).unwrap_or(true) {
                w.push(v);
            }
        }
        while w.len() > 1 && dot(sub(w[0], *w.last().unwrap()), sub(w[0], *w.last().unwrap())) <= 1e-6 {
            w.pop();
        }
        if w.len() >= 3 {
            faces.push(Face { side_index: i, verts: w, normal: p.n });
        }
    }
    (faces, planes)
}

/// Texture coordinates in texels (divide by the texture size afterwards).
pub fn texel_uv(side: &Side, p: V3) -> [f64; 2] {
    let ua = parse_axis(&side.u_axis);
    let va = parse_axis(&side.v_axis);
    match (ua, va) {
        (Some(u), Some(v)) => [dot(p, u.dir) / u.scale + u.shift, dot(p, v.dir) / v.scale + v.shift],
        _ => [0.0, 0.0],
    }
}

fn disp_rows(rows: &[String], per: usize, n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n * n * per];
    for (r, row) in rows.iter().enumerate().take(n) {
        let v = nums(row);
        for (k, x) in v.iter().enumerate().take(n * per) {
            out[r * n * per + k] = *x;
        }
    }
    out
}

pub struct DispMesh {
    pub pos: Vec<V3>,
    pub flat: Vec<V3>,
    pub alpha: Vec<f32>,
    pub tris: Vec<[u32; 3]>,
}

fn parse_v3(s: &str) -> Option<V3> {
    let v = nums(s);
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

pub fn build_disp(face: &Face, info: &DispInfo) -> Option<DispMesh> {
    if face.verts.len() != 4 {
        return None;
    }
    let power = info.power.clamp(1, 4) as u32;
    let n = (1usize << power) + 1;
    let start = parse_v3(&info.start_position)?;
    let si = (0..4)
        .min_by(|&a, &b| {
            let da = dot(sub(face.verts[a], start), sub(face.verts[a], start));
            let db = dot(sub(face.verts[b], start), sub(face.verts[b], start));
            da.total_cmp(&db)
        })
        .unwrap();
    let c = |k: usize| face.verts[(si + k) % 4];
    let (c0, c1, c2, c3) = (c(0), c(1), c(2), c(3));

    let normals = disp_rows(&info.normals.rows, 3, n);
    let dists = disp_rows(&info.distances.rows, 1, n);
    let offsets = disp_rows(&info.offsets.rows, 3, n);
    let alphas = disp_rows(&info.alphas.rows, 1, n);
    let elev = info.elevation as f64;

    let last = (n - 1) as f64;
    let mut pos = Vec::with_capacity(n * n);
    let mut flat = Vec::with_capacity(n * n);
    let mut alpha = Vec::with_capacity(n * n);
    for r in 0..n {
        let t = r as f64 / last;
        let left = lerp(c0, c3, t);
        let right = lerp(c1, c2, t);
        for col in 0..n {
            let base = lerp(left, right, col as f64 / last);
            let i = r * n + col;
            let nv = [normals[i * 3], normals[i * 3 + 1], normals[i * 3 + 2]];
            let ov = [offsets[i * 3], offsets[i * 3 + 1], offsets[i * 3 + 2]];
            let p = add(add(add(base, ov), mul(nv, dists[i])), mul(face.normal, elev));
            pos.push(p);
            flat.push(base);
            alpha.push((alphas[i] / 255.0).clamp(0.0, 1.0) as f32);
        }
    }

    let idx = |r: usize, c: usize| (r * n + c) as u32;
    let mut tris = Vec::with_capacity((n - 1) * (n - 1) * 2);
    for r in 0..n - 1 {
        for col in 0..n - 1 {
            let (a, b, cc, d) = (idx(r, col), idx(r, col + 1), idx(r + 1, col + 1), idx(r + 1, col));
            if (r + col) % 2 == 0 {
                tris.push([a, b, cc]);
                tris.push([a, cc, d]);
            } else {
                tris.push([a, b, d]);
                tris.push([b, cc, d]);
            }
        }
    }
    // orient against the undisplaced surface so the result faces the side normal
    let [a, b, cc] = tris[0];
    let fnrm = cross(sub(flat[b as usize], flat[a as usize]), sub(flat[cc as usize], flat[a as usize]));
    if dot(fnrm, face.normal) < 0.0 {
        for t in &mut tris {
            t.swap(1, 2);
        }
    }
    Some(DispMesh { pos, flat, alpha, tris })
}

pub fn tri_normal(a: V3, b: V3, c: V3) -> V3 {
    cross(sub(b, a), sub(c, a))
}

pub fn normalize3(v: V3) -> V3 {
    norm(v)
}
