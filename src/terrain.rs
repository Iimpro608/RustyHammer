//! Terrain: the displacement patches of the map as editable grids, their picking, and the «Рельеф» view
//! (each patch tinted, its borders drawn).
//!
//! A patch is one brush side with a `dispinfo` block. Vertex (row r, column c) sits at
//! flat + normal * distance + offset + side normal * elevation, rows running from the start corner along the
//! side's fourth edge, columns along its first edge (see `brush::build_disp`, which this follows).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::brush::{self, V3};
use crate::editor::Editor;
use crate::scene::{to_bevy, to_source};
use crate::MainCam;

#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub solid: u64,
    /// Index of the displaced side in the brush text.
    pub side: usize,
    pub power: u32,
    /// Vertices per row: 2^power + 1.
    pub n: usize,
    pub material: String,
    pub normal: V3,
    pub flat: Vec<V3>,
    pub pos: Vec<V3>,
    /// Per vertex: the point the displacement vector starts from (flat + offset + elevation), the unit
    /// direction and the length as written in `normals` and `distances`.
    pub base: Vec<V3>,
    pub nrm: Vec<V3>,
    pub dist: Vec<f64>,
    /// Blend alpha as written, 0..255.
    pub alpha: Vec<f64>,
    pub tris: Vec<[u32; 3]>,
    pub lo: V3,
    pub hi: V3,
    /// Paint laid over a side of a block (`wallpaint`): flat, never sculpted, joined only to other such sheets.
    pub sheet: bool,
}

impl Patch {
    /// Ground the height tools work on: facing up and not paint on a block.
    pub fn floor(&self) -> bool {
        self.normal[2] >= 0.5 && !self.sheet
    }

    /// Moves vertex `k` to height `z`, straight up or down, and keeps `nrm`/`dist` in step.
    pub fn set_z(&mut self, k: usize, z: f64) {
        let b = self.base[k];
        let n = self.nrm[k];
        let v = [self.pos[k][0] - b[0], self.pos[k][1] - b[1], z - b[2]];
        if n[0].abs() < 1e-9 && n[1].abs() < 1e-9 && n[2].abs() > 0.5 {
            self.dist[k] = v[2] / n[2];
        } else {
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if l < 1e-6 {
                self.dist[k] = 0.0;
            } else {
                self.nrm[k] = [v[0] / l, v[1] / l, v[2] / l];
                self.dist[k] = l;
            }
        }
        let (n, d) = (self.nrm[k], self.dist[k]);
        self.pos[k] = [b[0] + n[0] * d, b[1] + n[1] * d, b[2] + n[2] * d];
    }

    /// Height of the surface straight above or below (x, y), the hit nearest to `near_z`.
    pub fn height_at(&self, x: f64, y: f64, near_z: f64) -> Option<f64> {
        if x < self.lo[0] - 0.01 || x > self.hi[0] + 0.01 || y < self.lo[1] - 0.01 || y > self.hi[1] + 0.01 {
            return None;
        }
        height_in(&self.pos, &self.tris, x, y, near_z)
    }

    pub fn bounds(&mut self) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        self.lo = lo;
        self.hi = hi;
    }

    /// Nearest hit of a Source-space ray on the patch surface.
    pub fn ray(&self, o: V3, d: V3, max_t: f64) -> Option<f64> {
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut t0 = 0.0f64;
        let mut t1 = max_t;
        for k in 0..3 {
            let (a, b) = ((self.lo[k] - 0.5 - o[k]) * inv[k], (self.hi[k] + 0.5 - o[k]) * inv[k]);
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            if a.is_nan() || b.is_nan() {
                if o[k] < self.lo[k] - 0.5 || o[k] > self.hi[k] + 0.5 {
                    return None;
                }
                continue;
            }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
        let mut best: Option<f64> = None;
        for t in &self.tris {
            if let Some(h) = tri_hit(o, d, self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]) {
                if h > 1e-6 && h < max_t && best.is_none_or(|b| h < b) {
                    best = Some(h);
                }
            }
        }
        best
    }

    /// The four border rows of vertices, each from corner to corner.
    pub fn edges(&self) -> [Vec<usize>; 4] {
        let n = self.n;
        [
            (0..n).collect(),
            (0..n).map(|r| r * n + n - 1).collect(),
            (0..n).map(|c| (n - 1) * n + c).collect(),
            (0..n).map(|r| r * n).collect(),
        ]
    }

    /// The same surface at twice the density (power + 1); None at power 4. Cells are split along alternating
    /// diagonals (`brush::build_disp`), so at twice the density each old cell holds both of its diagonals: with the
    /// cell's centre on its own diagonal every new triangle lies inside an old one and nothing on the ground moves.
    /// Alpha is taken the same way, as the engine blends it linearly over each triangle.
    pub fn refined(&self) -> Option<Patch> {
        if self.power >= 4 || self.n < 2 {
            return None;
        }
        let (n, m) = (self.n, 2 * self.n - 1);
        let at = |r: usize, c: usize| r * n + c;
        let src = |rr: usize, cc: usize| -> [usize; 2] {
            let (r, c) = (rr / 2, cc / 2);
            match (rr % 2, cc % 2) {
                (0, 0) => [at(r, c); 2],
                (0, _) => [at(r, c), at(r, c + 1)],
                (_, 0) => [at(r, c), at(r + 1, c)],
                _ if (r + c) % 2 == 0 => [at(r, c), at(r + 1, c + 1)],
                _ => [at(r, c + 1), at(r + 1, c)],
            }
        };
        let lerp = |a: V3, b: V3, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        let l = (self.normal[0].powi(2) + self.normal[1].powi(2) + self.normal[2].powi(2)).sqrt().max(1e-12);
        let up = [self.normal[0] / l, self.normal[1] / l, self.normal[2] / l];
        let c = [self.flat[0], self.flat[n - 1], self.flat[n * n - 1], self.flat[(n - 1) * n]];
        let mut q = Patch { solid: self.solid, side: self.side, power: self.power + 1, n: m, material: self.material.clone(), normal: self.normal, sheet: self.sheet, ..Default::default() };
        let last = (m - 1) as f64;
        for rr in 0..m {
            let (left, right) = (lerp(c[0], c[3], rr as f64 / last), lerp(c[1], c[2], rr as f64 / last));
            for cc in 0..m {
                let [i, j] = src(rr, cc);
                let pos = lerp(self.pos[i], self.pos[j], 0.5);
                let flat = lerp(left, right, cc as f64 / last);
                let d = (pos[0] - flat[0]) * up[0] + (pos[1] - flat[1]) * up[1] + (pos[2] - flat[2]) * up[2];
                q.base.push([pos[0] - up[0] * d, pos[1] - up[1] * d, pos[2] - up[2] * d]);
                q.nrm.push(up);
                q.dist.push(d);
                q.pos.push(pos);
                q.flat.push(flat);
                q.alpha.push((self.alpha[i] + self.alpha[j]) / 2.0);
            }
        }
        let idx = |r: usize, c: usize| (r * m + c) as u32;
        for r in 0..m - 1 {
            for col in 0..m - 1 {
                let (a, b, cc, d) = (idx(r, col), idx(r, col + 1), idx(r + 1, col + 1), idx(r + 1, col));
                if (r + col) % 2 == 0 {
                    q.tris.extend([[a, b, cc], [a, cc, d]]);
                } else {
                    q.tris.extend([[a, b, d], [b, cc, d]]);
                }
            }
        }
        let [a, b, cc] = q.tris[0].map(|k| q.flat[k as usize]);
        let f = brush::tri_normal(a, b, cc);
        if f[0] * up[0] + f[1] * up[1] + f[2] * up[2] < 0.0 {
            q.tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        q.bounds();
        Some(q)
    }
}

/// Height of a triangle list straight above or below (x, y), the hit nearest to `near_z`.
pub fn height_in(pos: &[V3], tris: &[[u32; 3]], x: f64, y: f64, near_z: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for t in tris {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let d = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1]);
        if d.abs() < 1e-12 {
            continue;
        }
        let l1 = ((b[1] - c[1]) * (x - c[0]) + (c[0] - b[0]) * (y - c[1])) / d;
        let l2 = ((c[1] - a[1]) * (x - c[0]) + (a[0] - c[0]) * (y - c[1])) / d;
        let l3 = 1.0 - l1 - l2;
        if l1 < -1e-7 || l2 < -1e-7 || l3 < -1e-7 {
            continue;
        }
        let z = l1 * a[2] + l2 * b[2] + l3 * c[2];
        if best.is_none_or(|h| (z - near_z).abs() < (h - near_z).abs()) {
            best = Some(z);
        }
    }
    best
}

fn rows(rows: &[String], per: usize, n: usize) -> Vec<f64> {
    let mut out = vec![0.0; n * n * per];
    for (r, row) in rows.iter().enumerate().take(n) {
        for (k, x) in row.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).enumerate().take(n * per) {
            out[r * n * per + k] = x;
        }
    }
    out
}

fn tri_hit(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<f64> {
    let sub = |x: V3, y: V3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let cross = |x: V3, y: V3| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let dot = |x: V3, y: V3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, a);
    // a ray right on an edge shared by two triangles must not slip between them
    const EDGE: f64 = 1e-9;
    let u = dot(s, p) * inv;
    if !(-EDGE..=1.0 + EDGE).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < -EDGE || u + v > 1.0 + EDGE {
        return None;
    }
    Some(dot(e2, q) * inv)
}

/// The patches of one brush text; none when it has no displaced side or the side is not a quad.
pub fn patches_of(id: u64, text: &str) -> Vec<Patch> {
    let Some(solid) = crate::brushedit::parse(text) else { return vec![] };
    let (faces, _) = brush::solid_faces(&solid);
    let mut out = Vec::new();
    for f in faces {
        let side = &solid.sides[f.side_index];
        let Some(info) = &side.dispinfo else { continue };
        let Some(d) = brush::build_disp(&f, info) else { continue };
        let power = info.power.clamp(1, 4) as u32;
        let n = (1usize << power) + 1;
        let nr = rows(&info.normals.rows, 3, n);
        let dist = rows(&info.distances.rows, 1, n);
        let alpha = rows(&info.alphas.rows, 1, n);
        let nrm: Vec<V3> = (0..n * n).map(|i| [nr[i * 3], nr[i * 3 + 1], nr[i * 3 + 2]]).collect();
        let base: Vec<V3> = (0..n * n)
            .map(|i| {
                let (p, nv, dd) = (d.pos[i], nrm[i], dist[i]);
                [p[0] - nv[0] * dd, p[1] - nv[1] * dd, p[2] - nv[2] * dd]
            })
            .collect();
        let mut p = Patch {
            solid: id,
            side: f.side_index,
            power,
            n,
            material: crate::vfs::normalize(&side.material),
            normal: f.normal,
            flat: d.flat,
            pos: d.pos,
            base,
            nrm,
            dist,
            alpha,
            tris: d.tris,
            lo: [0.0; 3],
            hi: [0.0; 3],
            sheet: false,
        };
        p.sheet = crate::wallpaint::is_sheet(&solid, f.side_index, &p);
        p.bounds();
        out.push(p);
    }
    out
}

#[derive(Resource, Default)]
pub struct Terrain {
    pub patches: Vec<Patch>,
    /// Brush id -> indices into `patches`.
    pub by_solid: HashMap<u64, Vec<usize>>,
    pub rev: u64,
    links: Option<Links>,
    /// Links built on a thread after loading, for the `rev` they were started at: the first stroke
    /// would otherwise spend ~200 ms on them.
    links_job: Option<(u64, std::sync::Mutex<std::sync::mpsc::Receiver<Links>>)>,
    /// The picking and ground meshes still hold the old surface.
    tris_dirty: bool,
    /// A stroke is under way: the picking mesh waits for its end.
    pub busy: bool,
}

/// A vertex of a patch: (patch index, vertex index).
pub type VRef = (u32, u32);

/// What keeps neighbouring patches closed: border vertices at the same spot move together, and a border
/// vertex of a finer patch that lies on a coarser patch's border edge stays on that edge.
#[derive(Default)]
pub struct Links {
    pub groups: Vec<Vec<VRef>>,
    /// T-junctions: vertex v sits on the segment a-b of another patch's border, at fraction t.
    pub tjoints: Vec<(VRef, VRef, VRef, f64)>,
    groups_of: Vec<Vec<u32>>,
    tj_of: Vec<Vec<u32>>,
    /// Patches that share a border with each patch.
    pub adj: Vec<Vec<u32>>,
}

/// Same spot: horizontal and vertical tolerance (units). The generator leaves gaps of a few units between
/// patches; a cliff top over its foot or a cave under a hill is much farther apart.
const WELD_XY: f64 = 0.05;
const WELD_Z: f64 = 16.0;

impl Links {
    pub fn build(patches: &[Patch]) -> Links {
        let mut verts: Vec<VRef> = Vec::new();
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (pi, p) in patches.iter().enumerate() {
            let mut seen = std::collections::HashSet::new();
            for e in p.edges() {
                for k in e {
                    if seen.insert(k) {
                        let v = p.pos[k];
                        grid.entry((v[0].floor() as i64, v[1].floor() as i64)).or_default().push(verts.len());
                        verts.push((pi as u32, k as u32));
                    }
                }
            }
        }
        let at = |r: VRef| patches[r.0 as usize].pos[r.1 as usize];
        let near = |x: f64, y: f64| {
            let (cx, cy) = (x.floor() as i64, y.floor() as i64);
            let mut out = Vec::new();
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = grid.get(&(cx + dx, cy + dy)) {
                        out.extend_from_slice(v);
                    }
                }
            }
            out
        };
        // coincident border vertices of different patches
        let mut group_id: Vec<Option<u32>> = vec![None; verts.len()];
        let mut groups: Vec<Vec<VRef>> = Vec::new();
        for i in 0..verts.len() {
            if group_id[i].is_some() {
                continue;
            }
            let p = at(verts[i]);
            let sheet = patches[verts[i].0 as usize].sheet;
            let mut members = vec![i];
            for j in near(p[0], p[1]) {
                if j == i || group_id[j].is_some() || verts[j].0 == verts[i].0 || patches[verts[j].0 as usize].sheet != sheet {
                    continue;
                }
                let q = at(verts[j]);
                // paint on a wall has its vertices stacked straight up: the same spot there is the same in height too
                let dz = if sheet { WELD_XY } else { WELD_Z };
                if (q[0] - p[0]).abs() <= WELD_XY && (q[1] - p[1]).abs() <= WELD_XY && (q[2] - p[2]).abs() <= dz {
                    members.push(j);
                }
            }
            if members.len() > 1 {
                let g = groups.len() as u32;
                for &m in &members {
                    group_id[m] = Some(g);
                }
                groups.push(members.iter().map(|&m| verts[m]).collect());
            }
        }
        // border vertices lying inside another patch's border segment
        let mut tjoints = Vec::new();
        for (pi, p) in patches.iter().enumerate() {
            for e in p.edges() {
                for w in e.windows(2) {
                    let (a, b) = (p.pos[w[0]], p.pos[w[1]]);
                    let (lx, hx) = (a[0].min(b[0]) - 1.0, a[0].max(b[0]) + 1.0);
                    let (ly, hy) = (a[1].min(b[1]) - 1.0, a[1].max(b[1]) + 1.0);
                    if p.sheet {
                        sheet_tjoints(patches, &verts, &grid, pi, w, (lx, hx, ly, hy), &mut tjoints);
                        continue;
                    }
                    let len2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
                    if len2 < 1e-6 {
                        continue;
                    }
                    let mut cand = Vec::new();
                    for gx in lx.floor() as i64..=hx.floor() as i64 {
                        for gy in ly.floor() as i64..=hy.floor() as i64 {
                            if let Some(v) = grid.get(&(gx, gy)) {
                                cand.extend_from_slice(v);
                            }
                        }
                    }
                    for j in cand {
                        let r = verts[j];
                        if r.0 as usize == pi || patches[r.0 as usize].sheet {
                            continue;
                        }
                        let q = at(r);
                        let t = ((q[0] - a[0]) * (b[0] - a[0]) + (q[1] - a[1]) * (b[1] - a[1])) / len2;
                        if t <= 1e-4 || t >= 1.0 - 1e-4 {
                            continue;
                        }
                        let (fx, fy) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                        let fz = a[2] + (b[2] - a[2]) * t;
                        if (q[0] - fx).abs() <= WELD_XY && (q[1] - fy).abs() <= WELD_XY && (q[2] - fz).abs() <= WELD_Z {
                            tjoints.push((r, (pi as u32, w[0] as u32), (pi as u32, w[1] as u32), t));
                        }
                    }
                }
            }
        }
        let mut groups_of = vec![Vec::new(); patches.len()];
        for (g, m) in groups.iter().enumerate() {
            for r in m {
                if groups_of[r.0 as usize].last() != Some(&(g as u32)) {
                    groups_of[r.0 as usize].push(g as u32);
                }
            }
        }
        let mut tj_of = vec![Vec::new(); patches.len()];
        for (k, (v, a, _, _)) in tjoints.iter().enumerate() {
            tj_of[v.0 as usize].push(k as u32);
            if a.0 != v.0 {
                tj_of[a.0 as usize].push(k as u32);
            }
        }
        let mut adj = vec![Vec::new(); patches.len()];
        let mut link = |a: u32, b: u32| {
            if a != b && !adj[a as usize].contains(&b) {
                adj[a as usize].push(b);
                adj[b as usize].push(a);
            }
        };
        for m in &groups {
            for x in m {
                for y in m {
                    link(x.0, y.0);
                }
            }
        }
        for (v, a, _, _) in &tjoints {
            link(v.0, a.0);
        }
        Links { groups, tjoints, groups_of, tj_of, adj }
    }
}

/// T-junctions on the border segment `w` of sheet `pi`: border vertices of other sheets lying on it, measured in
/// all three axes (a wall's segments may run straight up).
fn sheet_tjoints(patches: &[Patch], verts: &[VRef], grid: &HashMap<(i64, i64), Vec<usize>>, pi: usize, w: &[usize], (lx, hx, ly, hy): (f64, f64, f64, f64), out: &mut Vec<(VRef, VRef, VRef, f64)>) {
    let p = &patches[pi];
    let (a, b) = (p.pos[w[0]], p.pos[w[1]]);
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
    if len2 < 1e-6 {
        return;
    }
    for gx in lx.floor() as i64..=hx.floor() as i64 {
        for gy in ly.floor() as i64..=hy.floor() as i64 {
            for &j in grid.get(&(gx, gy)).into_iter().flatten() {
                let r = verts[j];
                if r.0 as usize == pi || !patches[r.0 as usize].sheet {
                    continue;
                }
                let q = patches[r.0 as usize].pos[r.1 as usize];
                let t = ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1] + (q[2] - a[2]) * d[2]) / len2;
                if t <= 1e-4 || t >= 1.0 - 1e-4 {
                    continue;
                }
                if (0..3).all(|k| (q[k] - (a[k] + d[k] * t)).abs() <= WELD_XY) {
                    out.push((r, (pi as u32, w[0] as u32), (pi as u32, w[1] as u32), t));
                }
            }
        }
    }
}

impl Terrain {
    pub fn links(&mut self) -> &Links {
        if self.links.is_none() {
            self.links = Some(Links::build(&self.patches));
        }
        self.links.as_ref().unwrap()
    }

    /// `f` over the patches with the links that join them; the patches may change, their places may not.
    pub fn with_links<R>(&mut self, f: impl FnOnce(&mut [Patch], &Links) -> R) -> R {
        self.links();
        let links = self.links.take().unwrap();
        let r = f(&mut self.patches, &links);
        self.links = Some(links);
        r
    }

    /// Puts patch `i` at twice its density; false when it is already at power 4. The links are rebuilt on next use.
    pub fn refine(&mut self, i: usize) -> bool {
        let Some(q) = self.patches[i].refined() else { return false };
        self.patches[i] = q;
        self.links = None;
        self.rev += 1;
        self.tris_dirty = true;
        true
    }

    /// Closes the seams around the patches in `changed` after their vertices moved: coincident border vertices
    /// take their mean height, T-junction vertices go back onto the coarser edge. Returns every patch touched.
    pub fn close_seams(&mut self, changed: &std::collections::BTreeSet<usize>) -> std::collections::BTreeSet<usize> {
        self.links();
        let links = self.links.take().unwrap();
        let mut touched = changed.clone();
        let mut gs: Vec<u32> = changed.iter().flat_map(|&p| links.groups_of[p].iter().copied()).collect();
        gs.sort_unstable();
        gs.dedup();
        let z = |t: &Terrain, r: VRef| t.patches[r.0 as usize].pos[r.1 as usize][2];
        for &g in &gs {
            let m = &links.groups[g as usize];
            let mean = m.iter().map(|&r| z(self, r)).sum::<f64>() / m.len() as f64;
            for &r in m {
                if (z(self, r) - mean).abs() > 1e-9 {
                    self.patches[r.0 as usize].set_z(r.1 as usize, mean);
                    touched.insert(r.0 as usize);
                }
            }
        }
        let mut tjs: Vec<u32> = touched.iter().flat_map(|&p| links.tj_of[p].iter().copied()).collect();
        tjs.sort_unstable();
        tjs.dedup();
        for &k in &tjs {
            let (v, a, b, t) = links.tjoints[k as usize];
            let want = z(self, a) + (z(self, b) - z(self, a)) * t;
            if (z(self, v) - want).abs() > 1e-9 {
                self.patches[v.0 as usize].set_z(v.1 as usize, want);
                touched.insert(v.0 as usize);
                // the same spot on another fine patch
                for &g in &links.groups_of[v.0 as usize] {
                    let m = &links.groups[g as usize];
                    if m.contains(&v) {
                        for &r in m {
                            if r != v {
                                self.patches[r.0 as usize].set_z(r.1 as usize, want);
                                touched.insert(r.0 as usize);
                            }
                        }
                    }
                }
            }
        }
        self.links = Some(links);
        touched
    }

    /// Blend alphas of coincident border vertices take their mean, so painting shows no line at a seam.
    /// `pair` gives a material's two textures. Alpha means "how much of the second texture", so it is averaged
    /// only between faces whose two textures are the same (turned over where their order is swapped); a face of
    /// another blend at the same spot keeps its own.
    pub fn weld_alpha(&mut self, changed: &std::collections::BTreeSet<usize>, pair: &dyn Fn(&str) -> Option<(String, String)>) -> std::collections::BTreeSet<usize> {
        self.links();
        let links = self.links.take().unwrap();
        let mut touched = changed.clone();
        let mut gs: Vec<u32> = changed.iter().flat_map(|&p| links.groups_of[p].iter().copied()).collect();
        gs.sort_unstable();
        gs.dedup();
        for &g in &gs {
            let m = &links.groups[g as usize];
            let Some(&first) = m.iter().find(|r| changed.contains(&(r.0 as usize))) else { continue };
            let key = |t: &Terrain, r: VRef| {
                let mat = &t.patches[r.0 as usize].material;
                pair(mat).unwrap_or_else(|| (mat.to_ascii_uppercase(), String::new()))
            };
            let (ra, rb) = key(self, first);
            // Some(turned over) for the faces that blend the same two textures
            let side = |t: &Terrain, r: VRef| {
                let (a, b) = key(t, r);
                if (&a, &b) == (&ra, &rb) {
                    Some(false)
                } else if !rb.is_empty() && (&a, &b) == (&rb, &ra) {
                    Some(true)
                } else {
                    None
                }
            };
            let a = |t: &Terrain, r: VRef, flip: bool| {
                let v = t.patches[r.0 as usize].alpha[r.1 as usize];
                if flip { 255.0 - v } else { v }
            };
            let same: Vec<(VRef, bool)> = m.iter().filter_map(|&r| side(self, r).map(|f| (r, f))).collect();
            let mean = same.iter().map(|&(r, f)| a(self, r, f)).sum::<f64>() / same.len() as f64;
            for &(r, f) in &same {
                if (a(self, r, f) - mean).abs() > 1e-9 {
                    self.patches[r.0 as usize].alpha[r.1 as usize] = if f { 255.0 - mean } else { mean };
                    touched.insert(r.0 as usize);
                }
            }
        }
        // a finer face's vertex inside a coarser face's edge: the coarser face blends straight along that edge, so
        // the vertex takes the blend from there, or a line shows along the seam
        let key = |t: &Terrain, r: VRef| {
            let mat = &t.patches[r.0 as usize].material;
            pair(mat).unwrap_or_else(|| (mat.to_ascii_uppercase(), String::new()))
        };
        let mut tjs: Vec<u32> = touched.iter().flat_map(|&p| links.tj_of[p].iter().copied()).collect();
        tjs.sort_unstable();
        tjs.dedup();
        for &k in &tjs {
            let (v, ea, eb, t) = links.tjoints[k as usize];
            let (kv, ke) = (key(self, v), key(self, ea));
            let flip = if kv == ke {
                false
            } else if !kv.1.is_empty() && (&kv.1, &kv.0) == (&ke.0, &ke.1) {
                true
            } else {
                continue;
            };
            let al = |r: VRef| self.patches[r.0 as usize].alpha[r.1 as usize];
            let want = al(ea) + (al(eb) - al(ea)) * t;
            let want = if flip { 255.0 - want } else { want };
            if (al(v) - want).abs() > 1e-9 {
                self.patches[v.0 as usize].alpha[v.1 as usize] = want;
                touched.insert(v.0 as usize);
            }
        }
        self.links = Some(links);
        touched
    }

    /// The surface a brush at `c` (radius `r`) works on: the patch under it and the patches joined to it
    /// by their borders inside the circle, floors only, so a cave under a hill is not lifted with the hill.
    pub fn surface(&mut self, start: usize, c: crate::brush::V3, r: f64) -> Vec<usize> {
        self.links();
        let links = self.links.as_ref().unwrap();
        let overlaps = |p: &Patch| !(p.hi[0] < c[0] - r || p.lo[0] > c[0] + r || p.hi[1] < c[1] - r || p.lo[1] > c[1] + r);
        let mut seen = std::collections::HashSet::from([start]);
        let mut out = vec![start];
        let mut i = 0;
        while i < out.len() {
            for &n in &links.adj[out[i]] {
                let n = n as usize;
                // walls and ceilings carry the brush no further: past them lie caves and other layers
                if seen.insert(n) && overlaps(&self.patches[n]) && self.patches[n].floor() {
                    out.push(n);
                }
            }
            i += 1;
        }
        out
    }

    /// The sheets of paint on blocks a brush at `c` (radius `r`) on sheet `start` reaches: those within the ball and
    /// not turned away from the one under the brush, so the far side of a thin wall stays as it is.
    pub fn sheet_surface(&self, start: usize, c: crate::brush::V3, r: f64) -> Vec<usize> {
        let n0 = self.patches[start].normal;
        let mut out = vec![start];
        for (i, p) in self.patches.iter().enumerate() {
            if i == start || !p.sheet || p.normal[0] * n0[0] + p.normal[1] * n0[1] + p.normal[2] * n0[2] < -0.01 {
                continue;
            }
            let d2: f64 = (0..3).map(|k| (c[k] - c[k].clamp(p.lo[k], p.hi[k])).powi(2)).sum();
            if d2 < r * r {
                out.push(i);
            }
        }
        out
    }

    /// Height of the terrain at (x, y), the surface nearest to `near_z`.
    pub fn height_at(&self, x: f64, y: f64, near_z: f64) -> Option<f64> {
        let mut best: Option<f64> = None;
        for p in self.patches.iter().filter(|p| !p.sheet) {
            if let Some(h) = p.height_at(x, y, near_z) {
                if best.is_none_or(|b| (h - near_z).abs() < (b - near_z).abs()) {
                    best = Some(h);
                }
            }
        }
        best
    }

    /// Re-reads the patches of brushes whose text changed.
    fn reread(&mut self, ed: &Editor, ids: &[u64]) {
        let mut structural = false;
        let mut any = false;
        for id in ids {
            let fresh = ed.doc.solid(*id).filter(|t| crate::brushedit::has_disp(t)).map(|t| patches_of(*id, t)).unwrap_or_default();
            let old = self.by_solid.get(id).cloned().unwrap_or_default();
            if fresh.is_empty() && old.is_empty() {
                continue;
            }
            any = true;
            if fresh.len() == old.len() && fresh.iter().zip(&old).all(|(f, &o)| f.n == self.patches[o].n && f.side == self.patches[o].side) {
                for (f, &o) in fresh.into_iter().zip(&old) {
                    self.patches[o] = f;
                }
            } else {
                structural = true;
                let keep: Vec<Patch> = std::mem::take(&mut self.patches).into_iter().filter(|p| p.solid != *id).collect();
                self.patches = keep;
                self.patches.extend(fresh);
                self.by_solid.clear();
                for (i, p) in self.patches.iter().enumerate() {
                    self.by_solid.entry(p.solid).or_default().push(i);
                }
            }
        }
        if any {
            if structural {
                self.links = None;
            }
            self.rev += 1;
            self.tris_dirty = true;
        }
    }

    /// Triangles of every patch in Bevy space, by material, for the picking and ground meshes.
    fn tris(&self) -> Vec<(String, Vec<[Vec3; 3]>)> {
        self.patches
            .iter()
            .map(|p| {
                let v = |k: u32| Vec3::from_array(to_bevy(p.pos[k as usize]));
                (p.material.clone(), p.tris.iter().map(|t| [v(t[0]), v(t[1]), v(t[2])]).collect())
            })
            .collect()
    }

    pub fn mark_changed(&mut self) {
        self.rev += 1;
        self.tris_dirty = true;
    }
    pub fn build(doc: &crate::doc::Doc) -> Terrain {
        let ids: Vec<(u64, String)> = doc.solids().filter_map(|(id, _)| doc.solid(id).filter(|t| crate::brushedit::has_disp(t)).map(|t| (id, t.to_string()))).collect();
        use rayon::prelude::*;
        let lists: Vec<Vec<Patch>> = ids.par_iter().map(|(id, t)| patches_of(*id, t)).collect();
        let mut t = Terrain { rev: 1, ..Default::default() };
        for p in lists.into_iter().flatten() {
            t.by_solid.entry(p.solid).or_default().push(t.patches.len());
            t.patches.push(p);
        }
        t
    }

    /// Nearest ground patch hit by a Bevy-space ray: (patch index, distance). Paint on blocks is not ground.
    pub fn pick(&self, o: Vec3, d: Vec3) -> Option<(usize, f32)> {
        self.pick_with(o, d, false)
    }

    /// [`Self::pick`], the sheets of paint on blocks too when `sheets`.
    pub fn pick_with(&self, o: Vec3, d: Vec3, sheets: bool) -> Option<(usize, f32)> {
        let os = to_source(o);
        let ds = to_source(d);
        let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
        let mut best: Option<(usize, f64)> = None;
        for (i, p) in self.patches.iter().enumerate().filter(|(_, p)| sheets || !p.sheet) {
            if let Some(t) = p.ray(os, ds, best.map_or(1e7, |b| b.1)) {
                best = Some((i, t));
            }
        }
        best.map(|(i, t)| (i, t as f32))
    }
}

/// After brushes changed in the document (an edit, undo, redo): their patches are read again.
pub fn changed(world: &mut World, ids: &[u64]) {
    if !world.contains_resource::<Terrain>() {
        return;
    }
    world.resource_scope(|world, mut t: Mut<Terrain>| t.reread(world.resource::<Editor>(), ids));
}

/// Once no stroke is under way, the picking and ground meshes get the new surface.
fn sync_tris(world: &mut World) {
    if world.get_resource::<Terrain>().is_some_and(|t| t.links_job.is_some()) {
        let mut t = world.resource_mut::<Terrain>();
        let got = t.links_job.as_ref().and_then(|(_, rx)| rx.lock().ok().and_then(|r| r.try_recv().ok()));
        if let Some(l) = got {
            let (rev, _) = t.links_job.take().unwrap();
            if rev == t.rev && t.links.is_none() {
                t.links = Some(l);
            }
        }
    }
    let Some(t) = world.get_resource::<Terrain>() else { return };
    if !t.tris_dirty || t.busy {
        return;
    }
    let tris = t.tris();
    world.resource_mut::<Terrain>().tris_dirty = false;
    crate::brushes::replace_terrain(world, tris);
}

/// Counts terrains installed, so a press begun on one map is not finished on the next.
pub static LOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Builds the patch list once the map is on screen.
/// `t` is built with the scene, off the main thread.
pub fn install(world: &mut World, mut t: Terrain) {
    crate::wlog!("рельеф: {} участков", t.patches.len());
    let (tx, rx) = std::sync::mpsc::channel();
    let patches = t.patches.clone();
    if std::thread::Builder::new().name("wfedit-terrain-links".into()).spawn(move || {
        crate::bg::lower();
        let _ = tx.send(Links::build(&patches));
    }).is_ok() {
        t.links_job = Some((t.rev, std::sync::Mutex::new(rx)));
    }
    LOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    world.insert_resource(t);
    world.insert_resource(TintState::default());
}

// ------------------------------------------------------------------------------------------ «Рельеф» view

/// The «Рельеф» view: patches tinted and outlined.
#[derive(Resource, Default)]
pub struct TerrainView {
    pub on: bool,
}

#[derive(Resource, Default)]
struct TintState {
    built: Option<u64>,
    ents: Vec<Entity>,
    mat: Option<Handle<StandardMaterial>>,
}

/// Outlines over the ground, also where a hump hides part of the border.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct Borders;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(Borders, GizmoConfig { depth_bias: -0.0005, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<TerrainView>().add_systems(Update, (tint, borders, sync_tris));
}

/// A colour per patch that differs from its neighbours'.
pub fn patch_color(i: usize) -> [f32; 3] {
    let h = (i as u32).wrapping_mul(2_654_435_761) >> 8;
    let hue = (h % 360) as f32;
    let c = Color::hsl(hue, 0.75, 0.55).to_srgba();
    [c.red, c.green, c.blue]
}

/// Lifts the tint off the ground so it does not flicker against the terrain it covers (units).
const TINT_LIFT: f64 = 1.5;

fn tint(world: &mut World) {
    let (on, rev, busy) = match (world.get_resource::<TerrainView>(), world.get_resource::<Terrain>()) {
        (Some(v), Some(t)) => (v.on, t.rev, t.busy),
        _ => return,
    };
    let built = world.resource::<TintState>().built;
    // the whole map's tint is rebuilt once a stroke ends, not every frame of it
    if on && (built == Some(rev) || (busy && built.is_some())) {
        return;
    }
    let old: Vec<Entity> = std::mem::take(&mut world.resource_mut::<TintState>().ents);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.resource_mut::<TintState>().built = None;
    if !on {
        return;
    }
    // one mesh per 4096-unit cell, vertex colours per patch
    let mut cells: HashMap<(i32, i32), crate::scene::Acc> = HashMap::new();
    {
        let t = world.resource::<Terrain>();
        for (i, p) in t.patches.iter().enumerate() {
            let c = crate::scene::cell_of(p.flat[p.flat.len() / 2]);
            let acc = cells.entry(c).or_default();
            let base = acc.pos.len() as u32;
            let col = patch_color(i);
            let mut nrm = vec![[0.0f64; 3]; p.pos.len()];
            for t in &p.tris {
                let nn = brush::tri_normal(p.pos[t[0] as usize], p.pos[t[1] as usize], p.pos[t[2] as usize]);
                for &k in t {
                    for a in 0..3 {
                        nrm[k as usize][a] += nn[a];
                    }
                }
            }
            for (k, v) in p.pos.iter().enumerate() {
                let nn = brush::normalize3(nrm[k]);
                let q = [v[0] + nn[0] * TINT_LIFT, v[1] + nn[1] * TINT_LIFT, v[2] + nn[2] * TINT_LIFT];
                acc.pos.push(to_bevy(q));
                acc.nrm.push(to_bevy(nn));
                acc.uv.push([0.0, 0.0]);
                acc.col.push([col[0], col[1], col[2], 0.38]);
            }
            for t in &p.tris {
                acc.idx.extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
            }
        }
    }
    let mat = match world.resource::<TintState>().mat.clone() {
        Some(m) => m,
        None => {
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            world.resource_mut::<TintState>().mat = Some(m.clone());
            m
        }
    };
    let mut ents = Vec::new();
    for (_, acc) in cells {
        let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(true));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        ents.push(world.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), Transform::IDENTITY, aabb, TerrainTint)).id());
    }
    let mut st = world.resource_mut::<TintState>();
    st.ents = ents;
    st.built = Some(rev);
}

#[derive(Component)]
pub struct TerrainTint;

/// Patch borders near the camera, following the surface.
fn borders(view: Option<Res<TerrainView>>, t: Option<Res<Terrain>>, cam: Query<&GlobalTransform, With<MainCam>>, mut g: Gizmos<Borders>) {
    let (Some(view), Some(t)) = (view, t) else { return };
    if !view.on {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    let c = to_source(cam.translation());
    let reach = 6000.0f64;
    for (i, p) in t.patches.iter().enumerate() {
        let near = (0..2).all(|k| (c[k] as f64) > p.lo[k] - reach && (c[k] as f64) < p.hi[k] + reach);
        if !near {
            continue;
        }
        let col = patch_color(i);
        let color = Color::srgb(col[0] * 0.5 + 0.5, col[1] * 0.5 + 0.5, col[2] * 0.5 + 0.5);
        // paint on a wall stands off it along its face, ground straight up
        let up = if p.sheet { brush::normalize3(p.normal) } else { [0.0, 0.0, 1.0] };
        for e in p.edges() {
            let pts: Vec<Vec3> = e.iter().map(|&k| {
                let v = p.pos[k];
                Vec3::from_array(to_bevy([v[0] + up[0] * 2.0, v[1] + up[1] * 2.0, v[2] + up[2] * 2.0]))
            }).collect();
            g.linestrip(pts, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A power-3 square 512 across, bumpy and with a mottled blend.
    fn bumpy() -> (String, Patch) {
        let sides: Vec<u64> = (2..8).collect();
        let t = crate::water::box_text(1, &sides, [0.0, 0.0, -64.0], [512.0, 512.0, 0.0], "NATURE/BLENDDIRTGRASS001A", "\n");
        let rows: Vec<Vec<f64>> = (0..9).map(|r| (0..9).map(|c| ((r * 7 + c * 13) % 11) as f64 * 9.0 - 40.0).collect()).collect();
        let t = crate::disp_make::with_disp_rows(&t, 0, 3, Some(&rows)).unwrap();
        let al: Vec<Vec<f64>> = (0..9).map(|r| (0..9).map(|c| ((r * 5 + c * 3) % 9) as f64 * 30.0).collect()).collect();
        let t = crate::disp_make::set_alpha_rows(&t, &al);
        let p = patches_of(1, &t).into_iter().next().unwrap();
        (t, p)
    }

    /// The blend at (x, y), as the engine spreads it over the triangles.
    fn blend_at(p: &Patch, x: f64, y: f64) -> f64 {
        let pos: Vec<V3> = p.pos.iter().zip(&p.alpha).map(|(v, a)| [v[0], v[1], *a]).collect();
        height_in(&pos, &p.tris, x, y, 0.0).unwrap()
    }

    #[test]
    fn twice_as_dense_keeps_the_surface_and_the_blend() {
        let (_, p) = bumpy();
        assert_eq!(p.power, 3);
        let q = p.refined().unwrap();
        assert_eq!((q.power, q.n, q.tris.len()), (4, 17, 512));
        for i in 0..=64 {
            for j in 0..=64 {
                let (x, y) = (i as f64 * 8.0, j as f64 * 8.0);
                let (a, b) = (p.height_at(x, y, 0.0).unwrap(), q.height_at(x, y, 0.0).unwrap());
                assert!((a - b).abs() < 1e-6, "height at ({x}, {y}): {a} against {b}");
                let (a, b) = (blend_at(&p, x, y), blend_at(&q, x, y));
                assert!((a - b).abs() < 1e-6, "blend at ({x}, {y}): {a} against {b}");
            }
        }
        assert!(q.refined().is_none(), "power 4 is the top");
    }

    #[test]
    fn a_refined_square_is_written_and_read_back_the_same() {
        let (t, p) = bumpy();
        let q = p.refined().unwrap();
        let text = crate::disp_make::rewrite_disp(&t, &q).unwrap();
        assert_eq!(crate::disp_make::side_power(&text, 0), Some(4));
        let r = patches_of(1, &text).into_iter().next().unwrap();
        assert_eq!(r.n, 17);
        assert_eq!(r.tris, q.tris);
        for k in 0..r.pos.len() {
            for a in 0..3 {
                assert!((r.pos[k][a] - q.pos[k][a]).abs() < 1e-4, "vertex {k}: {:?} against {:?}", r.pos[k], q.pos[k]);
            }
            assert!((r.alpha[k] - q.alpha[k]).abs() < 1e-4);
        }
        // the rest of the brush is kept as it was
        assert_eq!(text.lines().filter(|l| l.trim() == "side").count(), t.lines().filter(|l| l.trim() == "side").count());
    }
}