//! Ray casts against the world brushes and the prop models, on the CPU.
//! Each model and the world get a bounding volume hierarchy over their triangles.

use std::collections::HashSet;
use std::sync::Arc;

use bevy::math::{Mat4, Vec3};

#[derive(Clone, Copy)]
struct Node {
    min: Vec3,
    max: Vec3,
    /// leaf: first triangle and count; inner: index of the left child, right is left + 1
    start: u32,
    count: u32,
}

struct Core {
    nodes: Vec<Node>,
    tris: Vec<[Vec3; 3]>,
    /// The brush each triangle came from, 0 for the rest; empty when the triangles were not tagged.
    ids: Vec<u64>,
}

/// A hierarchy over triangles, optionally patched: the triangles of brushes in `skip` are passed over and
/// `extra` holds those brushes as they are now. A rebuild of the whole world runs in the background; the
/// patch keeps picking in step with the edits meanwhile.
#[derive(Clone)]
pub struct Bvh {
    core: Arc<Core>,
    skip: Arc<HashSet<u64>>,
    extra: Option<Arc<Core>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub t: f32,
    /// Facing the ray's origin.
    pub normal: Vec3,
    /// The triangle's wound front faces along the ray: against a hit whose front faces the ray, one side is
    /// going into a solid and the other coming out.
    pub along: bool,
}

const LEAF: usize = 4;

impl Bvh {
    pub fn new(tris: Vec<[Vec3; 3]>) -> Bvh {
        Bvh::plain(Core::build(tris, Vec::new()))
    }

    /// Triangles tagged with the brush they belong to, so a patch can pass over them later.
    pub fn tagged(tris: Vec<[Vec3; 3]>, ids: Vec<u64>) -> Bvh {
        debug_assert_eq!(tris.len(), ids.len());
        Bvh::plain(Core::build(tris, ids))
    }

    fn plain(core: Core) -> Bvh {
        Bvh { core: Arc::new(core), skip: Arc::new(HashSet::new()), extra: None }
    }

    /// The same triangles without the brushes in `skip`, plus `extra`. Replaces any earlier patch.
    pub fn patched(&self, skip: HashSet<u64>, extra: Vec<[Vec3; 3]>) -> Bvh {
        if skip.is_empty() && extra.is_empty() {
            return Bvh { core: self.core.clone(), skip: Arc::new(HashSet::new()), extra: None };
        }
        Bvh { core: self.core.clone(), skip: Arc::new(skip), extra: (!extra.is_empty()).then(|| Arc::new(Core::build(extra, Vec::new()))) }
    }

    /// Whether brushes can be passed over: false for an untagged hierarchy.
    pub fn is_tagged(&self) -> bool {
        !self.core.ids.is_empty() || self.core.tris.is_empty()
    }

    /// Every triangle as traced: brushes passed over left out, the patch's extra ones added.
    pub fn tris(&self) -> impl Iterator<Item = &[Vec3; 3]> {
        let (core, skip) = (&self.core, &self.skip);
        core.tris
            .iter()
            .enumerate()
            .filter(move |(i, _)| skip.is_empty() || core.ids.get(*i).is_none_or(|id| !skip.contains(id)))
            .map(|(_, t)| t)
            .chain(self.extra.iter().flat_map(|x| x.tris.iter()))
    }

    /// Box around all triangles; `None` when empty.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        match (self.core.bounds(), self.extra.as_ref().and_then(|e| e.bounds())) {
            (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
            (a, b) => a.or(b),
        }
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
        let skip = (!self.skip.is_empty() && !self.core.ids.is_empty()).then_some(self.skip.as_ref());
        let a = self.core.ray(o, d, max_t, skip);
        let Some(e) = &self.extra else { return a };
        let b = e.ray(o, d, a.map_or(max_t, |h| h.t), None);
        b.or(a)
    }

    /// [`Self::ray`] with the tag of the triangle hit: 0 for an untagged one or the patch's extra triangles.
    pub fn ray_tag(&self, o: Vec3, d: Vec3, max_t: f32) -> Option<(Hit, u64)> {
        let skip = (!self.skip.is_empty() && !self.core.ids.is_empty()).then_some(self.skip.as_ref());
        let a = self.core.ray_at(o, d, max_t, skip).map(|(h, i)| (h, self.core.ids.get(i).copied().unwrap_or(0)));
        let Some(e) = &self.extra else { return a };
        let b = e.ray_at(o, d, a.map_or(max_t, |h| h.0.t), None).map(|(h, _)| (h, 0));
        b.or(a)
    }

    /// Every hit along `o + t * d` with `t` in `(0, max_t)`, unsorted, with the triangle's tag.
    pub fn ray_all_tag(&self, o: Vec3, d: Vec3, max_t: f32, out: &mut Vec<(Hit, u64)>) {
        let skip = (!self.skip.is_empty() && !self.core.ids.is_empty()).then_some(self.skip.as_ref());
        self.core.ray_all(o, d, max_t, skip, out);
        if let Some(e) = &self.extra {
            let n = out.len();
            e.ray_all(o, d, max_t, None, out);
            for h in &mut out[n..] {
                h.1 = 0;
            }
        }
    }
}

impl Core {
    fn build(mut tris: Vec<[Vec3; 3]>, mut ids: Vec<u64>) -> Core {
        let mut nodes = Vec::with_capacity(tris.len() / LEAF * 2 + 1);
        if tris.is_empty() {
            return Core { nodes, tris, ids };
        }
        let tagged = ids.len() == tris.len();
        if !tagged {
            ids.clear();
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
            if tagged {
                let i2: Vec<u64> = idx.iter().map(|&i| ids[i]).collect();
                ids[s..s + c].copy_from_slice(&i2);
            }
            let left = nodes.len();
            nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, start: s as u32, count: mid as u32 });
            nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, start: (s + mid) as u32, count: (c - mid) as u32 });
            nodes[ni].start = left as u32;
            nodes[ni].count = 0;
            stack.push(left);
            stack.push(left + 1);
        }
        Core { nodes, tris, ids }
    }

    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let n = self.nodes.first()?;
        if self.tris.is_empty() {
            return None;
        }
        Some((n.min, n.max))
    }

    fn ray(&self, o: Vec3, d: Vec3, max_t: f32, skip: Option<&HashSet<u64>>) -> Option<Hit> {
        self.ray_at(o, d, max_t, skip).map(|h| h.0)
    }

    /// The closest hit and the index of its triangle.
    fn ray_at(&self, o: Vec3, d: Vec3, max_t: f32, skip: Option<&HashSet<u64>>) -> Option<(Hit, usize)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut best: Option<(Hit, usize)> = None;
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
                for i in n.start as usize..(n.start + n.count) as usize {
                    if skip.is_some_and(|s| s.contains(&self.ids[i])) {
                        continue;
                    }
                    let tri = &self.tris[i];
                    if let Some(t) = tri_hit(o, d, tri) {
                        if t < best_t && t > 1e-4 {
                            best_t = t;
                            let nrm = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                            best = Some((Hit { t, normal: if nrm.dot(d) > 0.0 { -nrm } else { nrm }, along: nrm.dot(d) > 0.0 }, i));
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

    fn ray_all(&self, o: Vec3, d: Vec3, max_t: f32, skip: Option<&HashSet<u64>>, out: &mut Vec<(Hit, u64)>) {
        if self.nodes.is_empty() {
            return;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let n = self.nodes[ni as usize];
            match slab(o, inv, n.min, n.max) {
                Some(t0) if t0 < max_t => {}
                _ => continue,
            }
            if n.count == 0 {
                stack.push(n.start);
                stack.push(n.start + 1);
                continue;
            }
            for i in n.start as usize..(n.start + n.count) as usize {
                if skip.is_some_and(|s| s.contains(&self.ids[i])) {
                    continue;
                }
                let tri = &self.tris[i];
                if let Some(t) = tri_hit(o, d, tri).filter(|t| *t > 1e-4 && *t < max_t) {
                    let nrm = (tri[1] - tri[0]).cross(tri[2] - tri[0]).normalize_or_zero();
                    let along = nrm.dot(d) > 0.0;
                    out.push((Hit { t, normal: if along { -nrm } else { nrm }, along }, self.ids.get(i).copied().unwrap_or(0)));
                }
            }
        }
    }
}

/// Every hit of a ray on a model placed with `world_from_local`, `t` along the world ray.
pub fn ray_model_all(bvh: &Bvh, world_from_local: &Mat4, o: Vec3, d: Vec3, max_t: f32, out: &mut Vec<Hit>) {
    let inv = world_from_local.inverse();
    let (lo, ld) = (inv.transform_point3(o), inv.transform_vector3(d));
    let nm = inv.transpose();
    let flip = world_from_local.determinant() < 0.0;
    let mut hits = Vec::new();
    bvh.ray_all_tag(lo, ld, max_t, &mut hits);
    out.extend(hits.into_iter().map(|(h, _)| Hit { t: h.t, normal: nm.transform_vector3(h.normal).normalize_or_zero(), along: h.along != flip }));
}

/// Entry and exit distances of a ray through a box, entry clamped at 0; `None` when it misses.
pub fn slab_span(o: Vec3, inv: Vec3, min: Vec3, max: Vec3) -> Option<(f32, f32)> {
    let (mut enter, mut exit) = (f32::NEG_INFINITY, f32::INFINITY);
    for k in 0..3 {
        if inv[k].is_infinite() {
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
    (exit >= enter && exit > 0.0).then_some((enter, exit))
}

#[cfg(test)]
mod all_hits_tests {
    use super::*;

    #[test]
    fn every_surface_of_a_thin_slab_is_found() {
        // two faces 0.01 apart: stepping past the first by a fixed nudge would jump the second
        let q = |z: f32, up: bool| {
            let (a, b, c) = (Vec3::new(-1.0, -1.0, z), Vec3::new(1.0, -1.0, z), Vec3::new(0.0, 1.0, z));
            if up { [a, b, c] } else { [a, c, b] }
        };
        let b = Bvh::new(vec![q(10.0, false), q(10.01, true)]);
        let mut out = Vec::new();
        b.ray_all_tag(Vec3::ZERO, Vec3::Z, 100.0, &mut out);
        out.sort_by(|a, b| a.0.t.total_cmp(&b.0.t));
        assert_eq!(out.len(), 2);
        assert!((out[1].0.t - out[0].0.t - 0.01).abs() < 1e-4);
        assert_ne!(out[0].0.along, out[1].0.along, "one going in, one coming out");
        assert_eq!(slab_span(Vec3::ZERO, Vec3::new(1.0, f32::INFINITY, f32::INFINITY), Vec3::splat(-1.0), Vec3::splat(1.0)), Some((-1.0, 1.0)));
    }
}

#[cfg(test)]
mod patch_tests {
    use super::*;

    fn quad(z: f32) -> [[Vec3; 3]; 2] {
        let p = |x: f32, y: f32| Vec3::new(x, y, z);
        [[p(-10.0, -10.0), p(10.0, -10.0), p(10.0, 10.0)], [p(-10.0, -10.0), p(10.0, 10.0), p(-10.0, 10.0)]]
    }

    #[test]
    fn a_patch_hides_a_brush_and_shows_its_new_place() {
        let (floor, lid) = (quad(0.0), quad(50.0));
        let mut tris = floor.to_vec();
        tris.extend(lid);
        let mut more: Vec<[Vec3; 3]> = (0..40).map(|k| quad(-100.0 - k as f32)[0]).collect();
        let n = more.len();
        tris.append(&mut more);
        let ids: Vec<u64> = [vec![0, 0, 7, 7], vec![0; n]].concat();
        let b = Bvh::tagged(tris, ids);
        assert!(b.is_tagged());
        let (o, d) = (Vec3::new(0.0, 0.0, 100.0), Vec3::NEG_Z);
        assert_eq!(b.ray(o, d, 1e6).unwrap().t, 50.0);
        // brush 7 moved up to z 80
        let p = b.patched([7].into_iter().collect(), quad(80.0).to_vec());
        assert_eq!(p.ray(o, d, 1e6).unwrap().t, 20.0);
        // and then deleted
        let p = b.patched([7].into_iter().collect(), Vec::new());
        assert_eq!(p.ray(o, d, 1e6).unwrap().t, 100.0);
        assert_eq!(b.ray(o, d, 1e6).unwrap().t, 50.0, "the base stays as it was");
        assert!(!Bvh::new(quad(0.0).to_vec()).is_tagged());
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
    // a ray right on an edge shared by two triangles must not slip between them
    const EDGE: f32 = 1e-5;
    let u = s.dot(p) * inv;
    if !(-EDGE..=1.0 + EDGE).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -EDGE || u + v > 1.0 + EDGE {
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
    // a mirroring placement turns the winding over
    Some(Hit { t: h.t, normal: n, along: h.along != (world_from_local.determinant() < 0.0) })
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
    fn ray_on_a_shared_edge_hits() {
        // the diagonal of a ground cell, met by slanted rays the way a camera looks at it
        let (a, b, c, d) = (Vec3::new(-512.0, 0.0, -512.0), Vec3::new(0.0, 0.0, -512.0), Vec3::new(0.0, 0.0, 0.0), Vec3::new(-512.0, 0.0, 0.0));
        let cell = [[a, b, c], [a, c, d]];
        let o = Vec3::new(0.0, 1000.0, 1400.0);
        for i in 0..200 {
            let k = i as f32 / 200.0;
            let p = a.lerp(c, 0.05 + 0.9 * k);
            let dir = (p - o).normalize();
            assert!(cell.iter().any(|t| tri_hit(o, dir, t).is_some()), "missed at {p}");
        }
    }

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
