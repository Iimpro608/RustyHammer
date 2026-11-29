//! Ray casts against the world brushes and the prop models, on the CPU.
//! Each model and the world get a bounding volume hierarchy over their triangles.

use bevy::math::{Mat4, Vec3};

#[derive(Clone, Copy)]
struct Node {
    min: Vec3,
    max: Vec3,
    /// leaf: first triangle and count; inner: index of the left child, right is left + 1
    start: u32,
    count: u32,
}

pub struct Bvh {
    nodes: Vec<Node>,
    tris: Vec<[Vec3; 3]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    pub normal: Vec3,
}

const LEAF: usize = 4;

impl Bvh {
    pub fn tris(&self) -> &[[Vec3; 3]] {
        &self.tris
    }

    pub fn new(mut tris: Vec<[Vec3; 3]>) -> Bvh {
        let mut nodes = Vec::with_capacity(tris.len() / LEAF * 2 + 1);
        if tris.is_empty() {
            return Bvh { nodes, tris };
        }
        let mut cent: Vec<Vec3> = tris.iter().map(|t| (t[0] + t[1] + t[2]) / 3.0).collect();
        nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, start: 0, count: tris.len() as u32 });
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let (s, c) = (nodes[ni].start as usize, nodes[ni].count as usize);
            let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            let (mut clo, mut chi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for i in s..s + c {
                for v in tris[i] {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                clo = clo.min(cent[i]);
                chi = chi.max(cent[i]);
            }
            nodes[ni].min = lo;
            nodes[ni].max = hi;
            if c <= LEAF {
                continue;
            }
            let ext = chi - clo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            if ext[axis] <= 0.0 {
                continue;
            }
            let mid = c / 2;
            // partial sort around the median along the axis
            let mut idx: Vec<usize> = (s..s + c).collect();
            idx.select_nth_unstable_by(mid, |a, b| cent[*a][axis].total_cmp(&cent[*b][axis]));
            let t2: Vec<[Vec3; 3]> = idx.iter().map(|&i| tris[i]).collect();
            let c2: Vec<Vec3> = idx.iter().map(|&i| cent[i]).collect();
            tris[s..s + c].copy_from_slice(&t2);
            cent[s..s + c].copy_from_slice(&c2);
            let left = nodes.len();
            nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, start: s as u32, count: mid as u32 });
            nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, start: (s + mid) as u32, count: (c - mid) as u32 });
            nodes[ni].start = left as u32;
            nodes[ni].count = 0;
            stack.push(left);
            stack.push(left + 1);
        }
        Bvh { nodes, tris }
    }

    /// Box around all triangles; `None` when empty.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let n = self.nodes.first()?;
        if self.tris.is_empty() {
            return None;
        }
        Some((n.min, n.max))
    }

    pub fn from_indexed(pos: &[[f32; 3]], idx: &[u32]) -> Bvh {
        let tris = idx
            .chunks_exact(3)
            .filter_map(|t| {
                let g = |i: u32| pos.get(i as usize).map(|p| Vec3::from_array(*p));
                Some([g(t[0])?, g(t[1])?, g(t[2])?])
            })
            .collect();
        Bvh::new(tris)
    }

    /// Closest hit along `o + t * d` with `t` in `(0, max_t)`; both sides of a triangle count.
    pub fn ray(&self, o: Vec3, d: Vec3, max_t: f32) -> Option<Hit> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut best: Option<Hit> = None;
        let mut best_t = max_t;
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let n = self.nodes[stack[sp] as usize];
            match slab(o, inv, n.min, n.max) {
                Some(t0) if t0 < best_t => {}
                _ => continue,
            }
            if n.count > 0 {
                for tri in &self.tris[n.start as usize..(n.start + n.count) as usize] {
                    if let Some(t) = tri_hit(o, d, tri) {
                        if t < best_t && t > 1e-4 {
                            best_t = t;
                            let nrm = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                            best = Some(Hit { t, normal: if nrm.dot(d) > 0.0 { -nrm } else { nrm } });
                        }
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = n.start;
                stack[sp + 1] = n.start + 1;
                sp += 2;
            }
        }
        best
    }
}

/// Entry distance of a ray into a box, or `None` when it misses.
pub fn slab(o: Vec3, inv: Vec3, min: Vec3, max: Vec3) -> Option<f32> {
    let (mut enter, mut exit) = (0.0f32, f32::INFINITY);
    for k in 0..3 {
        if inv[k].is_infinite() {
            // parallel to this pair of planes: inside or on them it never leaves, outside it never enters
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let a = (min[k] - o[k]) * inv[k];
        let b = (max[k] - o[k]) * inv[k];
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (exit >= enter).then_some(enter)
}

fn tri_hit(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let e1 = t[1] - t[0];
    let e2 = t[2] - t[0];
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let inv = 1.0 / det;
    let s = o - t[0];
    let u = s.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(e2.dot(q) * inv)
}

/// A ray in world space tested against a model placed with `world_from_local`.
pub fn ray_model(bvh: &Bvh, world_from_local: &Mat4, o: Vec3, d: Vec3, max_t: f32) -> Option<Hit> {
    let inv = world_from_local.inverse();
    let lo = inv.transform_point3(o);
    let ld = inv.transform_vector3(d);
    // t stays comparable because the local direction is not renormalised
    let h = bvh.ray(lo, ld, max_t)?;
    let n = world_from_local.inverse().transpose().transform_vector3(h.normal).normalize_or_zero();
    Some(Hit { t: h.t, normal: n })
}

/// World-space box of a local box under a transform.
pub fn transform_aabb(m: &Mat4, min: Vec3, max: Vec3) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for i in 0..8 {
        let c = Vec3::new(
            if i & 1 == 0 { min.x } else { max.x },
            if i & 2 == 0 { min.y } else { max.y },
            if i & 4 == 0 { min.z } else { max.z },
        );
        let w = m.transform_point3(c);
        lo = lo.min(w);
        hi = hi.max(w);
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_ray_on_the_box_edge() {
        let tri = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(100.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 100.0)];
        let b = Bvh::new(vec![tri]);
        for x in [0.0, 0.01, 50.0] {
            assert!(b.ray(Vec3::new(x, 50.0, 5.0), Vec3::NEG_Y, 1e5).is_some(), "x {x}");
        }
        assert!(b.ray(Vec3::new(-0.01, 50.0, 5.0), Vec3::NEG_Y, 1e5).is_none());
        let inv = Vec3::new(f32::INFINITY, -1.0, f32::INFINITY);
        assert_eq!(slab(Vec3::new(0.0, 5.0, 0.0), inv, Vec3::ZERO, Vec3::ZERO), Some(5.0), "flat box hit on its corner");
    }

    #[test]
    fn hits_floor() {
        let mut tris = Vec::new();
        for i in 0..100 {
            let x = i as f32 * 10.0;
            tris.push([Vec3::new(x, 0.0, 0.0), Vec3::new(x + 10.0, 0.0, 0.0), Vec3::new(x, 0.0, 10.0)]);
            tris.push([Vec3::new(x + 10.0, 0.0, 0.0), Vec3::new(x + 10.0, 0.0, 10.0), Vec3::new(x, 0.0, 10.0)]);
        }
        let b = Bvh::new(tris);
        let h = b.ray(Vec3::new(503.0, 50.0, 5.0), Vec3::NEG_Y, 1e9).unwrap();
        assert!((h.t - 50.0).abs() < 1e-3);
        assert!(h.normal.y > 0.99);
        assert!(b.ray(Vec3::new(2000.0, 50.0, 5.0), Vec3::NEG_Y, 1e9).is_none());
    }
}
