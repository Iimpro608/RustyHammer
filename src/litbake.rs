//! Light of the last compiled map laid onto the editor's meshes, and the engine's light rules the
//! game-light view needs (vrad's light entity parsing, static prop lighting). No ECS here: lit.rs drives it.
//!
//! Positions are Source units unless a name says otherwise.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bevy::math::Vec3;

use crate::litbsp::{self as bsp, Bsp, LightSet, LightType};
use crate::pick::Bvh;
use crate::scene::{to_bevy32, to_source};

pub const PAGE: u32 = 2048;

fn sv(p: [f32; 3]) -> Vec3 {
    Vec3::from_array(p)
}

/// Bevy-space point of a Source point.
pub fn bv(p: Vec3) -> Vec3 {
    Vec3::from_array(to_bevy32(p.to_array()))
}

/// Source-space point of a Bevy point.
pub fn src(p: Vec3) -> Vec3 {
    Vec3::from_array(to_source(p))
}

/// vbsp gives materials near a patched cubemap a copy under maps/<map>/…_x_y_z; the light is the same face's.
pub fn canon_material(name: &str) -> String {
    let mut s = name.replace('\\', "/").to_ascii_lowercase();
    if let Some(r) = s.strip_prefix("materials/") {
        s = r.to_string();
    }
    if let Some(r) = s.strip_prefix("maps/") {
        if let Some(k) = r.find('/') {
            s = r[k + 1..].to_string();
            let parts: Vec<&str> = s.rsplitn(4, '_').collect();
            if parts.len() == 4 && parts[..3].iter().all(|p| p.parse::<i32>().is_ok()) {
                s = parts[3].to_string();
            }
        }
    }
    s
}

pub struct LmFace {
    pub n: Vec3,
    pub d: f32,
    pub lm: [[f32; 4]; 2],
    pub mins: [i32; 2],
    pub size: [i32; 2],
    pub page: u32,
    pub x: u32,
    pub y: u32,
    /// Inward edge planes of the polygon.
    pub edges: Vec<(Vec3, f32)>,
    pub lo: Vec3,
    pub hi: Vec3,
}

impl LmFace {
    /// Atlas coordinates of a luxel position (luxel centres at whole numbers, as in the engine).
    fn atlas(&self, s: f32, t: f32) -> [f32; 2] {
        let s = s.clamp(0.0, self.size[0] as f32);
        let t = t.clamp(0.0, self.size[1] as f32);
        let u = (self.x as f32 + 1.5 + s) / PAGE as f32;
        let v = (self.y as f32 + 1.5 + t) / PAGE as f32;
        [self.page as f32 + u.min(0.99999), v]
    }

    fn uv_of(&self, p: Vec3) -> [f32; 2] {
        let s = p.dot(Vec3::new(self.lm[0][0], self.lm[0][1], self.lm[0][2])) + self.lm[0][3] - self.mins[0] as f32;
        let t = p.dot(Vec3::new(self.lm[1][0], self.lm[1][1], self.lm[1][2])) + self.lm[1][3] - self.mins[1] as f32;
        self.atlas(s, t)
    }
}

pub struct Baked {
    pub path: PathBuf,
    pub built: Option<SystemTime>,
    pub bsp: Bsp,
    pub pages: Vec<Vec<u32>>,
    pub faces: Vec<LmFace>,
    by_mat: HashMap<String, Vec<usize>>,
    /// Materials the build holds without a lightmap on any face (water, sky): the game lights them itself.
    no_lightmap: HashSet<String>,
    /// Displacement vertex positions (rounded) → (displacement, u, v); a point on the edge between two
    /// displacements is a vertex of both.
    disp_at: HashMap<[i32; 3], DispAt>,
    /// Per displacement: its lightmapped face and the vertex count per side.
    disps: Vec<(usize, usize)>,
    pub static_props: HashSet<(String, [i32; 3])>,
    pub light_origins: HashSet<[i32; 3]>,
    pub luxels: usize,
}

/// (displacement, u, v) of one vertex position. Most belong to a single displacement, so that one is kept
/// inline; only the vertices on a border between displacements get a list.
enum DispAt {
    One((u32, u16, u16)),
    Many(Vec<(u32, u16, u16)>),
}

impl DispAt {
    fn push(&mut self, d: (u32, u16, u16)) {
        match self {
            DispAt::One(a) => *self = DispAt::Many(vec![*a, d]),
            DispAt::Many(v) => v.push(d),
        }
    }

    fn as_slice(&self) -> &[(u32, u16, u16)] {
        match self {
            DispAt::One(a) => std::slice::from_ref(a),
            DispAt::Many(v) => v,
        }
    }
}

fn key3(p: Vec3) -> [i32; 3] {
    [p.x.round() as i32, p.y.round() as i32, p.z.round() as i32]
}

// ------------------------------------------------------------------------------------------ rgb9e5

/// Shared-exponent RGB as wgpu's Rgb9e5Ufloat stores it.
pub fn rgb9e5(c: [f32; 3]) -> u32 {
    const MAX: f32 = 65408.0;
    let r = c[0].clamp(0.0, MAX);
    let g = c[1].clamp(0.0, MAX);
    let b = c[2].clamp(0.0, MAX);
    let m = r.max(g).max(b);
    if m <= 0.0 {
        return 0;
    }
    let mut e = (m.log2().floor() as i32).max(-16) + 1 + 15;
    let mut denom = 2f32.powi(e - 15 - 9);
    if (m / denom + 0.5).floor() as i32 == 512 {
        denom *= 2.0;
        e += 1;
    }
    let q = |v: f32| ((v / denom + 0.5).floor() as u32).min(511);
    q(r) | (q(g) << 9) | (q(b) << 18) | ((e as u32) << 27)
}

pub fn unpack9e5(v: u32) -> [f32; 3] {
    let e = (v >> 27) as i32 - 15 - 9;
    let k = 2f32.powi(e);
    [(v & 511) as f32 * k, ((v >> 9) & 511) as f32 * k, ((v >> 18) & 511) as f32 * k]
}

// ------------------------------------------------------------------------------------------ loading

impl Baked {
    pub fn load(path: &Path) -> Result<Baked, String> {
        let bsp = Bsp::open(path)?;
        let built = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        let set = bsp.set(false).ok_or("в BSP нет света LDR (vrad не запускался?)")?;
        // sky and nodraw faces carry no lightmap
        let mut order: Vec<usize> = (0..set.faces.len()).filter(|&i| set.faces[i].light_ofs >= 0 && set.faces[i].styles[0] == 0).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(set.faces[i].lm_size[1]));
        let mut place: HashMap<usize, (u32, u32, u32)> = HashMap::new();
        let (mut page, mut x, mut y, mut shelf) = (0u32, 0u32, 0u32, 0u32);
        for &i in &order {
            let f = &set.faces[i];
            let w = f.lm_size[0] as u32 + 3;
            let h = f.lm_size[1] as u32 + 3;
            if w > PAGE || h > PAGE {
                continue;
            }
            if x + w > PAGE {
                x = 0;
                y += shelf;
                shelf = 0;
            }
            if y + h > PAGE {
                page += 1;
                x = 0;
                y = 0;
                shelf = 0;
            }
            place.insert(i, (page, x, y));
            x += w;
            shelf = shelf.max(h);
        }
        let npages = if place.is_empty() { 1 } else { page as usize + 1 };
        let mut pages = vec![vec![0u32; (PAGE * PAGE) as usize]; npages];
        let mut faces = Vec::new();
        let mut index_of: HashMap<usize, usize> = HashMap::new();
        let mut by_mat: HashMap<String, Vec<usize>> = HashMap::new();
        let mut luxels = 0;
        for &i in &order {
            let Some(&(pg, px, py)) = place.get(&i) else { continue };
            let f = &set.faces[i];
            let (w, h) = (f.lm_size[0] + 1, f.lm_size[1] + 1);
            luxels += (w * h) as usize;
            let img = &mut pages[pg as usize];
            for j in 0..h + 2 {
                for k in 0..w + 2 {
                    let c = bsp.luxel(set, f, (k - 1).clamp(0, w - 1), (j - 1).clamp(0, h - 1)).unwrap_or([0.0; 3]);
                    img[((py + j as u32) * PAGE + px + k as u32) as usize] = rgb9e5(c);
                }
            }
            let pl = &bsp.planes[f.plane as usize];
            // the plane a face references is already its own (corners wind clockwise around it); `side` is
            // only which side of the node plane it sits on
            let (n, d) = (sv(pl.n), pl.d);
            let ti = &bsp.texinfo[f.texinfo as usize];
            let poly: Vec<Vec3> = bsp.face_verts(f).into_iter().map(sv).collect();
            let (lo, hi) = bounds(&poly);
            let c = poly.iter().copied().sum::<Vec3>() / poly.len().max(1) as f32;
            let mut edges = Vec::new();
            for k in 0..poly.len() {
                let a = poly[k];
                let b = poly[(k + 1) % poly.len()];
                let mut en = n.cross(b - a).normalize_or_zero();
                if en.dot(c - a) < 0.0 {
                    en = -en;
                }
                edges.push((en, en.dot(a)));
            }
            let lf = LmFace { n, d, lm: ti.lm, mins: f.lm_mins, size: f.lm_size, page: pg, x: px, y: py, edges, lo, hi };
            index_of.insert(i, faces.len());
            by_mat.entry(canon_material(bsp.material(f))).or_default().push(faces.len());
            faces.push(lf);
        }
        let no_lightmap = set.faces.iter().map(|f| canon_material(bsp.material(f))).filter(|m| !by_mat.contains_key(m)).collect();
        // displacements: vertex positions as the engine builds them, corner 0 at the start position
        let mut disp_at: HashMap<[i32; 3], DispAt> = HashMap::new();
        let mut disps = Vec::new();
        for (di, dinfo) in bsp.disps.iter().enumerate() {
            let fi = set.faces.iter().position(|f| f.disp as i32 == di as i32);
            let Some(fi) = fi else {
                disps.push((usize::MAX, 0));
                continue;
            };
            let Some(&lf) = index_of.get(&fi) else {
                disps.push((usize::MAX, 0));
                continue;
            };
            let mut c: Vec<Vec3> = bsp.face_verts(&set.faces[fi]).into_iter().map(sv).collect();
            if c.len() != 4 {
                disps.push((usize::MAX, 0));
                continue;
            }
            let start = sv(dinfo.start);
            let k0 = (0..4).min_by(|&a, &b| c[a].distance_squared(start).total_cmp(&c[b].distance_squared(start))).unwrap();
            c.rotate_left(k0);
            let n = (1usize << dinfo.power) + 1;
            for v in 0..n {
                for u in 0..n {
                    let fv = v as f32 / (n - 1) as f32;
                    let fu = u as f32 / (n - 1) as f32;
                    let flat = c[0].lerp(c[1], fv).lerp(c[3].lerp(c[2], fv), fu);
                    let Some(dv) = bsp.disp_verts.get(dinfo.vert_start as usize + v * n + u) else { continue };
                    let p = flat + sv(dv.vec) * dv.dist;
                    let d = (di as u32, u as u16, v as u16);
                    disp_at.entry(key3(p)).and_modify(|a| a.push(d)).or_insert(DispAt::One(d));
                }
            }
            disps.push((lf, n));
        }
        let static_props = bsp.static_props.iter().map(|p| (p.model.to_ascii_lowercase(), key3(sv(p.origin)))).collect();
        let light_origins = set.worldlights.iter().filter(|l| matches!(l.kind, LightType::Point | LightType::Spot)).map(|l| key3(sv(l.origin))).collect();
        Ok(Baked { path: path.to_path_buf(), built, bsp, pages, faces, by_mat, no_lightmap, disp_at, disps, static_props, light_origins, luxels })
    }

    pub fn set(&self) -> &LightSet {
        self.bsp.set(false).expect("checked on load")
    }

    fn disp_lookup(&self, p: Vec3) -> &[(u32, u16, u16)] {
        let k = key3(p);
        if let Some(v) = self.disp_at.get(&k) {
            return v.as_slice();
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(v) = self.disp_at.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                        return v.as_slice();
                    }
                }
            }
        }
        &[]
    }
}

fn bounds(p: &[Vec3]) -> (Vec3, Vec3) {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for v in p {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    (lo, hi)
}

// ------------------------------------------------------------------------------------------ cutting meshes

/// A mesh as lit.rs reads it back from the asset (Bevy space, de-indexed on output).
#[derive(Default)]
pub struct MeshIn {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub col: Option<Vec<[f32; 4]>>,
    pub idx: Vec<u32>,
}

#[derive(Default)]
pub struct MeshOut {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub col: Option<Vec<[f32; 4]>>,
    pub uv_b: Vec<[f32; 2]>,
    pub baked_area: f32,
    pub unbaked_area: f32,
    /// Separate unbaked surfaces (by plane), for the change count.
    pub unbaked_faces: usize,
}

type Poly = Vec<(Vec3, Vec3)>;

fn clip(poly: &Poly, n: Vec3, d: f32, keep_front: bool) -> Poly {
    let mut out = Vec::with_capacity(poly.len() + 1);
    let side = |p: Vec3| {
        let s = n.dot(p) - d;
        if keep_front { s } else { -s }
    };
    for k in 0..poly.len() {
        let (a, ba) = poly[k];
        let (b, bb) = poly[(k + 1) % poly.len()];
        let sa = side(a);
        let sb = side(b);
        if sa >= 0.0 {
            out.push((a, ba));
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push((a.lerp(b, t), ba.lerp(bb, t)));
        }
    }
    out
}

fn area(p: &Poly) -> f32 {
    let mut s = Vec3::ZERO;
    for k in 1..p.len().saturating_sub(1) {
        s += (p[k].0 - p[0].0).cross(p[k + 1].0 - p[0].0);
    }
    s.length() * 0.5
}

const EPS: f32 = 0.05;
/// uv_b of a surface the build has, but without a lightmap; wf.wgsl gives it the fast light, unhatched.
const NO_LIGHTMAP: [f32; 2] = [-2.0, -2.0];

impl Baked {
    /// Re-cuts a world mesh along the compiled faces so every piece samples its own lightmap, as in game.
    /// `material` is the chunk's material; pieces no compiled face covers get uv_b = -1.
    pub fn cut(&self, m: &MeshIn, material: &str) -> MeshOut {
        let mut out = MeshOut { col: m.col.as_ref().map(|_| Vec::new()), ..Default::default() };
        let src_pos: Vec<Vec3> = m.pos.iter().map(|p| src(Vec3::from_array(*p))).collect();
        let (lo, hi) = bounds(&src_pos);
        let cands: Vec<usize> = self
            .by_mat
            .get(&canon_material(material))
            .map(|v| v.iter().copied().filter(|&i| overlap(&self.faces[i], lo, hi)).collect())
            .unwrap_or_default();
        let no_lightmap = self.no_lightmap.contains(&canon_material(material));
        let mut unbaked_planes: HashSet<[i32; 4]> = HashSet::new();
        let tris = m.idx.chunks_exact(3);
        for t in tris {
            let ix = [t[0] as usize, t[1] as usize, t[2] as usize];
            let p = [src_pos[ix[0]], src_pos[ix[1]], src_pos[ix[2]]];
            let tn = (p[1] - p[0]).cross(p[2] - p[0]);
            let ta = tn.length() * 0.5;
            if ta < 1e-4 {
                continue;
            }
            let tn = tn / (2.0 * ta);
            let emit = |poly: &Poly, uvb: &dyn Fn(Vec3, Vec3) -> [f32; 2], out: &mut MeshOut| {
                for k in 1..poly.len().saturating_sub(1) {
                    for &(q, b) in [poly[0], poly[k], poly[k + 1]].iter() {
                        out.pos.push(bv(q).to_array());
                        let nrm = Vec3::from_array(m.nrm[ix[0]]) * b.x + Vec3::from_array(m.nrm[ix[1]]) * b.y + Vec3::from_array(m.nrm[ix[2]]) * b.z;
                        out.nrm.push(nrm.normalize_or_zero().to_array());
                        let uv = |i: usize| bevy::math::Vec2::from_array(m.uv[ix[i]]);
                        out.uv.push((uv(0) * b.x + uv(1) * b.y + uv(2) * b.z).to_array());
                        if let (Some(c), Some(oc)) = (&m.col, out.col.as_mut()) {
                            let cv = |i: usize| bevy::math::Vec4::from_array(c[ix[i]]);
                            oc.push((cv(0) * b.x + cv(1) * b.y + cv(2) * b.z).to_array());
                        }
                        out.uv_b.push(uvb(q, b));
                    }
                }
            };
            if no_lightmap {
                let poly: Poly = vec![(p[0], Vec3::X), (p[1], Vec3::Y), (p[2], Vec3::Z)];
                emit(&poly, &|_, _| NO_LIGHTMAP, &mut out);
                continue;
            }
            // displacement: all three corners on the same compiled displacement
            // the one all three share: corners on a border between two belong to both
            let dl = [self.disp_lookup(p[0]), self.disp_lookup(p[1]), self.disp_lookup(p[2])];
            let shared = dl[0].iter().find_map(|a| {
                let b = dl[1].iter().find(|b| b.0 == a.0)?;
                let c = dl[2].iter().find(|c| c.0 == a.0)?;
                Some((*a, *b, *c))
            });
            if let Some((a, b, c)) = shared {
                if self.disps[a.0 as usize].0 != usize::MAX {
                    let (fi, n) = self.disps[a.0 as usize];
                    let f = &self.faces[fi];
                    let luv = |d: (u32, u16, u16)| {
                        let s = d.1 as f32 / (n - 1) as f32 * f.size[0] as f32;
                        let t = d.2 as f32 / (n - 1) as f32 * f.size[1] as f32;
                        (s, t)
                    };
                    let corner = [luv(a), luv(b), luv(c)];
                    let poly: Poly = vec![(p[0], Vec3::X), (p[1], Vec3::Y), (p[2], Vec3::Z)];
                    emit(&poly, &|_, bc| {
                        let s = corner[0].0 * bc.x + corner[1].0 * bc.y + corner[2].0 * bc.z;
                        let t = corner[0].1 * bc.x + corner[1].1 * bc.y + corner[2].1 * bc.z;
                        f.atlas(s, t)
                    }, &mut out);
                    out.baked_area += ta;
                    continue;
                }
            }
            let mut rest: Vec<Poly> = vec![vec![(p[0], Vec3::X), (p[1], Vec3::Y), (p[2], Vec3::Z)]];
            let td = tn.dot(p[0]);
            for &fi in &cands {
                let f = &self.faces[fi];
                if f.n.dot(tn) < 0.999 || (f.d - td).abs() > 1.0 {
                    continue;
                }
                let (tlo, thi) = bounds(&p);
                if !overlap(f, tlo, thi) {
                    continue;
                }
                let mut next = Vec::new();
                for poly in rest {
                    let mut cur = poly.clone();
                    let mut outs = Vec::new();
                    for &(en, ed) in &f.edges {
                        let o = clip(&cur, en, ed - EPS, false);
                        cur = clip(&cur, en, ed - EPS, true);
                        if o.len() >= 3 && area(&o) > 0.01 {
                            outs.push(o);
                        }
                        if cur.len() < 3 {
                            break;
                        }
                    }
                    if cur.len() >= 3 && area(&cur) > 0.01 {
                        out.baked_area += area(&cur);
                        emit(&cur, &|q, _| f.uv_of(q), &mut out);
                        next.extend(outs);
                    } else {
                        next.push(poly);
                    }
                }
                rest = next;
                if rest.is_empty() {
                    break;
                }
            }
            for poly in &rest {
                let a = area(poly);
                out.unbaked_area += a;
                if a > 64.0 {
                    unbaked_planes.insert([(tn.x * 100.0) as i32, (tn.y * 100.0) as i32, (tn.z * 100.0) as i32, (td / 8.0) as i32]);
                }
                emit(poly, &|_, _| [-1.0, -1.0], &mut out);
            }
        }
        out.unbaked_faces = unbaked_planes.len();
        if std::env::var_os("WF_LIGHT_DEBUG").is_some() && out.unbaked_area > out.baked_area {
            let near: Vec<&String> = self.by_mat.keys().filter(|k| k.contains(canon_material(material).rsplit('/').next().unwrap_or(""))).take(4).collect();
            crate::wlog!("не запечено: {material} ({}) кандидатов {} площадь {:.0}/{:.0}, похожие {near:?}", canon_material(material), cands.len(), out.unbaked_area, out.baked_area);
        }
        out
    }
}

fn overlap(f: &LmFace, lo: Vec3, hi: Vec3) -> bool {
    f.lo.x <= hi.x + 1.0 && f.hi.x >= lo.x - 1.0 && f.lo.y <= hi.y + 1.0 && f.hi.y >= lo.y - 1.0 && f.lo.z <= hi.z + 1.0 && f.hi.z >= lo.z - 1.0
}

// ------------------------------------------------------------------------------------------ props

/// Floats per prop record in the light buffer: 6 cube faces (Source +X −X +Y −Y +Z −Z), 2 spare, 4 lights × 10.
pub const PROP_REC: usize = 60;

struct Local {
    /// Bevy position (point) or Bevy direction toward the light (sky).
    at: Vec3,
    col: Vec3,
    attn: [f32; 3],
    sky: bool,
    /// Light reaching the lighting origin, for ranking.
    weight: f32,
    dir: Vec3,
}

const BOX: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];

impl Baked {
    /// Light of a static prop the way the engine builds it without per-vertex data: the leaf ambient cube at
    /// the lighting origin, the four strongest visible world lights as local lights, the rest added to the cube.
    /// `c` is the lighting origin (Source); `world` is the editor's world BVH in Bevy space.
    pub fn prop_record(&self, c: Vec3, world: &Bvh) -> [f32; PROP_REC] {
        // a lighting origin inside solid has no cluster: no light can see it and the leaf has no samples
        if self.bsp.leafs.get(self.bsp.leaf_at(c.to_array())).is_some_and(|l| l.contents & 1 != 0 || l.cluster < 0) {
            return [0.0; PROP_REC];
        }
        let set = self.set();
        let mut cube = self.bsp.ambient_cube(set, c.to_array()).unwrap_or([[0.0; 3]; 6]);
        let cb = bv(c);
        let mut locals: Vec<Local> = Vec::new();
        for l in &set.worldlights {
            match l.kind {
                LightType::Sky => {
                    let to = -sv(l.normal);
                    let d = bv(to).normalize();
                    if world.ray(cb, d, 60000.0).is_some() {
                        continue;
                    }
                    let col = sv(l.intensity);
                    locals.push(Local { at: d, col, attn: [1.0, 0.0, 0.0], sky: true, weight: col.max_element(), dir: to });
                }
                LightType::Point | LightType::Spot => {
                    let Some((ratio, dir)) = bsp::light_at(l, c.to_array()) else { continue };
                    let col = sv(l.intensity);
                    if ratio * col.max_element() < 0.0002 {
                        continue;
                    }
                    let lp = bv(sv(l.origin));
                    let dist = lp.distance(cb);
                    if dist > 2.0 && world.ray(cb, (lp - cb) / dist, dist - 1.0).is_some() {
                        continue;
                    }
                    // the spot cone is taken at the lighting origin; the shader keeps only the distance falloff
                    let cone = if l.kind == LightType::Spot {
                        let plain = 1.0 / (l.constant + l.linear * dist + l.quadratic * dist * dist).max(1e-6);
                        (ratio / plain).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    locals.push(Local { at: lp, col: col * cone, attn: [l.constant, l.linear, l.quadratic], sky: false, weight: ratio * col.max_element(), dir: sv(dir) });
                }
                _ => {}
            }
        }
        locals.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        let mut rec = [0.0f32; PROP_REC];
        for (k, l) in locals.iter().enumerate() {
            if k < 4 {
                let o = 20 + k * 10;
                rec[o..o + 3].copy_from_slice(&l.at.to_array());
                rec[o + 3..o + 6].copy_from_slice(&l.col.to_array());
                rec[o + 6..o + 9].copy_from_slice(&l.attn);
                rec[o + 9] = if l.sky { 3.0 } else { 1.0 };
            } else {
                let lit = if l.sky { l.col } else { l.col * (l.weight / l.col.max_element().max(1e-6)) };
                for (i, b) in BOX.iter().enumerate() {
                    let t = b.dot(l.dir);
                    if t > 0.0 {
                        for ch in 0..3 {
                            cube[i][ch] += lit[ch] * t;
                        }
                    }
                }
            }
        }
        for (i, f) in cube.iter().enumerate() {
            rec[i * 3..i * 3 + 3].copy_from_slice(f);
        }
        rec
    }
}

impl Baked {
    /// Lightmap value at a point of a compiled brush face (Source point and outward normal), nearest luxel.
    pub fn lightmap_at(&self, p: Vec3, n: Vec3) -> Option<Vec3> {
        let pad = Vec3::splat(2.0);
        for f in &self.faces {
            if f.n.dot(n) < 0.7 || (f.n.dot(p) - f.d).abs() > 2.0 || p.cmplt(f.lo - pad).any() || p.cmpgt(f.hi + pad).any() {
                continue;
            }
            if f.edges.iter().any(|&(en, ed)| en.dot(p) < ed - 1.0) {
                continue;
            }
            let [u, v] = f.uv_of(p);
            let page = u.floor();
            let x = (((u - page) * PAGE as f32) as usize).min(PAGE as usize - 1);
            let y = ((v * PAGE as f32) as usize).min(PAGE as usize - 1);
            let px = self.pages.get(page as usize)?.get(y * PAGE as usize + x)?;
            return Some(Vec3::from_array(unpack9e5(*px)));
        }
        None
    }

    /// Whether a Source point lies in solid space of the compiled map.
    pub fn solid_at(&self, p: Vec3) -> bool {
        let leaf = self.bsp.leaf_at(p.to_array());
        self.bsp.leafs.get(leaf).is_none_or(|l| l.contents & 1 != 0)
    }
}

/// Light a prop record gives a surface (Bevy point and normal); the same sum as wf.wgsl `prop_light`.
pub fn eval_record(rec: &[f32], p: Vec3, n: Vec3) -> Vec3 {
    let ns = Vec3::new(n.x, -n.z, n.y);
    let r3 = |o: usize| Vec3::new(rec[o], rec[o + 1], rec[o + 2]);
    let n2 = ns * ns;
    let x = if ns.x >= 0.0 { r3(0) } else { r3(3) };
    let y = if ns.y >= 0.0 { r3(6) } else { r3(9) };
    let z = if ns.z >= 0.0 { r3(12) } else { r3(15) };
    let mut light = n2.x * x + n2.y * y + n2.z * z;
    for k in 0..4 {
        let o = 20 + k * 10;
        let kind = rec[o + 9];
        if kind < 0.5 {
            continue;
        }
        let col = r3(o + 3);
        if kind > 2.5 {
            light += col * n.dot(r3(o)).max(0.0);
        } else {
            let d = r3(o) - p;
            let dist2 = d.length_squared().max(1.0);
            let dist = dist2.sqrt();
            let att = 1.0 / (rec[o + 6] + rec[o + 7] * dist + rec[o + 8] * dist2).max(1e-6);
            light += col * att * n.dot(d / dist).max(0.0);
        }
    }
    light
}

impl DocLight {
    /// Light reaching Bevy point `p` with normal `n`, unshadowed; the same as wf.wgsl `source_light`.
    pub fn at(&self, p: Vec3, n: Vec3) -> Vec3 {
        let d = bv(self.origin) - p;
        let dist2 = d.length_squared().max(1.0);
        let dist = dist2.sqrt();
        if dist > self.reach() || (self.radius > 0.0 && dist > self.radius) {
            return Vec3::ZERO;
        }
        let dir = d / dist;
        let ndl = n.dot(dir);
        if ndl <= 0.0 {
            return Vec3::ZERO;
        }
        let [c, l, q] = self.attn;
        let mut ratio = 1.0 / (c + l * dist + q * dist2).max(1e-6);
        if self.spot {
            let sd = -dir.dot(bv(self.dir));
            if sd <= self.stopdot2 {
                return Vec3::ZERO;
            }
            if sd < self.stopdot {
                let mut f = (sd - self.stopdot2) / (self.stopdot - self.stopdot2).max(1e-4);
                if self.exponent != 0.0 && self.exponent != 1.0 {
                    f = f.powf(self.exponent);
                }
                ratio *= f;
            }
        }
        let (fs, fe) = self.fade;
        if fe > fs && dist > fs {
            ratio *= ((fe - dist) / (fe - fs)).clamp(0.0, 1.0);
        }
        self.intensity * ratio * ndl
    }
}

// ------------------------------------------------------------------------------------------ vrad's light entities

/// A light as vrad turns an entity into a world light, plus vrad's hard-falloff fade.
#[derive(Clone, Debug)]
pub struct DocLight {
    pub id: u64,
    pub origin: Vec3,
    pub spot: bool,
    pub intensity: Vec3,
    pub attn: [f32; 3],
    pub radius: f32,
    pub dir: Vec3,
    pub stopdot: f32,
    pub stopdot2: f32,
    pub exponent: f32,
    pub fade: (f32, f32),
}

#[derive(Clone, Debug)]
pub struct DocSun {
    pub dir_to_light: Vec3,
    pub intensity: Vec3,
    pub ambient: Vec3,
}

/// `_light` "r g b brightness" in vrad's units, divided by 255 as the BSP stores it.
pub fn light_for_string(s: &str) -> Option<Vec3> {
    let v: Vec<f64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let v = if v.len() >= 8 { v[..4].to_vec() } else { v };
    if v.iter().any(|x| *x < 0.0) || v.is_empty() {
        return None;
    }
    let lin = |c: f64| (c / 255.0).powf(2.2) as f32;
    match v.len() {
        1 | 2 => Some(Vec3::splat(lin(v[0]))),
        3 => Some(Vec3::new(lin(v[0]), lin(v[1]), lin(v[2]))),
        _ => Some(Vec3::new(lin(v[0]), lin(v[1]), lin(v[2])) * (v[3] / 255.0) as f32),
    }
}

/// vrad's SetupLightNormalFromProps.
pub fn light_normal(angles: [f32; 3], angle: f32, pitch: f32) -> Vec3 {
    let mut n;
    if angle == -1.0 {
        n = Vec3::new(0.0, 0.0, 1.0);
    } else if angle == -2.0 {
        n = Vec3::new(0.0, 0.0, -1.0);
    } else {
        let a = if angle == 0.0 { angles[1] } else { angle }.to_radians();
        n = Vec3::new(a.cos(), a.sin(), 0.0);
    }
    if angle != -1.0 && angle != -2.0 {
        let p = if pitch == 0.0 { angles[0] } else { pitch }.to_radians();
        n.z = p.sin();
        n.x *= p.cos();
        n.y *= p.cos();
    }
    n
}

fn solve_inverse_quadratic(x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) -> Option<(f32, f32, f32)> {
    let det = (x1 - x2) * (x1 - x3) * (x2 - x3);
    if det == 0.0 {
        return None;
    }
    let a = (x3 * (-y1 + y2) + x2 * (y1 - y3) + x1 * (-y2 + y3)) / det;
    let b = (x3 * x3 * (y1 - y2) + x1 * x1 * (y2 - y3) + x2 * x2 * (-y1 + y3)) / det;
    let c = (x1 * x3 * (-x1 + x3) * y2 + x2 * x2 * (x3 * y1 - x1 * y3) + x2 * (-(x3 * x3 * y1) + x1 * x1 * y3)) / det;
    Some((a, b, c))
}

/// mathlib's SolveInverseQuadraticMonotonic for points already in ascending x.
fn solve_monotonic(x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) -> Option<(f32, f32, f32)> {
    let mut f = 0.0f32;
    let mut last = None;
    while f <= 1.0 {
        let lin = y1 + (y3 - y1) * (x2 - x1) / (x3 - x1);
        let ty2 = (1.0 - f) * y2 + f * lin;
        let (a, b, c) = solve_inverse_quadratic(x1, y1, x2, ty2, x3, y3)?;
        last = Some((a, b, c));
        let der = 2.0 * a + b;
        if y1 < y2 && y2 < y3 {
            if der >= 0.0 {
                return last;
            }
        } else if y1 > y2 && y2 > y3 {
            if der <= 0.0 {
                return last;
            }
        } else {
            return last;
        }
        f += 0.05;
    }
    last
}

/// vrad's ParseLightPoint / ParseLightSpot (LDR keys). `get` reads a keyvalue.
pub fn parse_light(id: u64, class: &str, get: &dyn Fn(&str) -> Option<String>) -> Option<DocLight> {
    let spot = class.eq_ignore_ascii_case("light_spot");
    if !spot && !class.eq_ignore_ascii_case("light") {
        return None;
    }
    let num = |k: &str| get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
    let v3 = |k: &str| {
        let v: Vec<f32> = get(k).unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() >= 3 { [v[0], v[1], v[2]] } else { [0.0; 3] }
    };
    let origin = Vec3::from_array(v3("origin"));
    let mut intensity = light_for_string(&get("_light").unwrap_or_default())?;
    let dir = light_normal(v3("angles"), num("angle"), num("pitch"));
    let (mut stopdot, mut stopdot2, mut exponent) = (0.0, 0.0, 0.0);
    let mut spot = spot;
    if spot {
        let mut inner = num("_inner_cone");
        if inner == 0.0 {
            inner = 10.0;
        }
        let mut outer = num("_cone");
        if outer == 0.0 {
            outer = inner;
        }
        outer = outer.max(inner);
        if inner == 180.0 && outer == 180.0 {
            spot = false;
        } else {
            stopdot = inner.min(90.0).to_radians().cos();
            stopdot2 = outer.min(90.0).to_radians().cos();
            exponent = num("_exponent");
        }
    }
    let d50 = num("_fifty_percent_distance");
    let mut fade = (0.0, -1.0);
    let attn;
    let mut radius = 0.0;
    if d50 != 0.0 {
        let mut d0 = num("_zero_percent_distance");
        if d0 < d50 {
            d0 = 2.0 * d50;
        }
        let (mut a, mut b, mut c) = solve_monotonic(0.0, 1.0, d50, 2.0, d0, 256.0).unwrap_or((0.0, 1.0, 0.0));
        let v50 = c + d50 * (b + d50 * a);
        let scale = 2.0 / v50;
        a *= scale;
        b *= scale;
        c *= scale;
        attn = [c, b, a];
        if num("_hardfalloff") != 0.0 {
            fade = (0.75 * d0 + 0.25 * d50, d0);
        } else if a < 0.0 {
            // the denominator peaks and turns back toward zero: fade out before the light would grow again
            let m = b / (-2.0 * a);
            if m > 0.0 {
                fade = (m, 10.0 * m);
            }
        }
    } else {
        let mut c = num("_constant_attn");
        let mut l = num("_linear_attn");
        let mut q = num("_quadratic_attn");
        radius = num("_distance");
        if c < 0.001 {
            c = 0.0;
        }
        if l < 0.001 {
            l = 0.0;
        }
        if q < 0.001 {
            q = 0.0;
        }
        if c == 0.0 && l == 0.0 && q == 0.0 {
            c = 1.0;
        }
        let ratio = c + 100.0 * l + 100.0 * 100.0 * q;
        if ratio > 0.0 {
            intensity *= ratio;
        }
        attn = [c, l, q];
    }
    Some(DocLight { id, origin, spot, intensity, attn, radius, dir, stopdot, stopdot2, exponent, fade })
}

/// light_environment: the moon (direction toward it) and the sky ambient, as vrad reads them.
pub fn parse_sun(get: &dyn Fn(&str) -> Option<String>) -> DocSun {
    let num = |k: &str| get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
    let v: Vec<f32> = get("angles").unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
    let angles = if v.len() >= 3 { [v[0], v[1], v[2]] } else { [0.0; 3] };
    let n = light_normal(angles, num("angle"), num("pitch"));
    let intensity = light_for_string(&get("_light").unwrap_or_default()).unwrap_or(Vec3::ZERO);
    let ambient = light_for_string(&get("_ambient").unwrap_or_default()).unwrap_or(intensity * 0.5);
    DocSun { dir_to_light: -n, intensity, ambient }
}

impl DocLight {
    /// Distance past which the light adds less than a hundredth of a step of an 8-bit pixel.
    pub fn reach(&self) -> f32 {
        let peak = self.intensity.max_element();
        let floor = 0.0005f32;
        let [c, l, q] = self.attn;
        // solve q d² + l d + c = peak / floor
        let k = peak / floor - c;
        let mut d = if q > 1e-9 {
            (-l + (l * l + 4.0 * q * k).max(0.0).sqrt()) / (2.0 * q)
        } else if l > 1e-9 {
            k / l
        } else {
            30000.0
        };
        d = d.clamp(16.0, 30000.0);
        if self.radius > 0.0 {
            d = d.min(self.radius);
        }
        if self.fade.1 > self.fade.0 {
            d = d.min(self.fade.1);
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb9e5_round_trip() {
        for c in [[0.0f32, 0.0, 0.0], [0.25, 0.031, 0.5], [4.7, 0.002, 1.0], [0.0003, 0.0002, 0.0001]] {
            let back = unpack9e5(rgb9e5(c));
            let m = c[0].max(c[1]).max(c[2]);
            for k in 0..3 {
                assert!((back[k] - c[k]).abs() <= m / 256.0 + 1e-7, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn moon_matches_the_compiled_world_light() {
        // light_environment "_light" "170 185 215 180" as vrad wrote it into rp_widowsfield_a1.bsp
        let v = light_for_string("170 185 215 180").unwrap();
        for (a, b) in v.to_array().iter().zip([0.28928876f32, 0.348435, 0.48496297]) {
            assert!((a - b).abs() < 1e-4, "{v:?}");
        }
        let n = light_normal([0.0, 35.0, 0.0], 0.0, -38.0);
        assert!((n - Vec3::new(0.64550066, 0.45198444, -0.6156615)).length() < 1e-4, "{n:?}");
    }

    #[test]
    fn cubemap_patched_material_names() {
        assert_eq!(canon_material("maps/rp_widowsfield_a1/darksouls/ds_bricks12_-1024_512_64"), "darksouls/ds_bricks12");
        assert_eq!(canon_material("Nature/BlendGrass"), "nature/blendgrass");
    }

    fn empty_build(no_lightmap: &[&str]) -> Baked {
        let bsp = Bsp {
            version: 20,
            map_revision: 0,
            flags: 0,
            planes: vec![],
            texinfo: vec![],
            texdata: vec![],
            verts: vec![],
            edges: vec![],
            surfedges: vec![],
            disps: vec![],
            disp_verts: vec![],
            models: vec![],
            nodes: vec![],
            leafs: vec![],
            ldr: None,
            hdr: None,
            entities: vec![],
            static_props: vec![],
            vhv: HashMap::new(),
        };
        Baked {
            path: PathBuf::new(),
            built: None,
            bsp,
            pages: vec![],
            faces: vec![],
            by_mat: HashMap::new(),
            no_lightmap: no_lightmap.iter().map(|m| canon_material(m)).collect(),
            disp_at: HashMap::new(),
            disps: vec![],
            static_props: HashSet::new(),
            light_origins: HashSet::new(),
            luxels: 0,
        }
    }

    #[test]
    fn water_of_the_build_is_drawn_unhatched() {
        // vbsp names the water after the cubemap it took: maps/<map>/nature/water_coast01_-3182_-47_60, all its
        // faces SURF_NOLIGHT (texinfo flags 0x3408), none with a lightmap
        let b = empty_build(&["maps/obschaya_karta_c294/nature/water_coast01_-3182_-47_60"]);
        let m = MeshIn { pos: vec![[0.0, -41.5, 0.0], [512.0, -41.5, 0.0], [0.0, -41.5, -512.0]], nrm: vec![[0.0, 1.0, 0.0]; 3], uv: vec![[0.0, 0.0]; 3], col: None, idx: vec![0, 1, 2] };
        let out = b.cut(&m, "nature/water_coast01");
        assert_eq!(out.uv_b.len(), 3);
        assert!(out.uv_b.iter().all(|u| *u == NO_LIGHTMAP), "{:?}", out.uv_b);
        assert_eq!((out.unbaked_area, out.unbaked_faces), (0.0, 0));
        // a block the build does not have is still told apart: hatched, not taken for water
        let out = b.cut(&m, "brick/wall");
        assert!(out.uv_b.iter().all(|u| *u != NO_LIGHTMAP && u[0] < 0.0), "{:?}", out.uv_b);
        assert!(out.unbaked_area > 0.0);
    }

    #[test]
    fn fifty_percent_falloff() {
        let get = |k: &str| match k {
            "origin" => Some("0 0 0".to_string()),
            "_light" => Some("255 128 64 200".to_string()),
            "_fifty_percent_distance" => Some("128".to_string()),
            "_zero_percent_distance" => Some("512".to_string()),
            _ => None,
        };
        let l = parse_light(1, "light", &get).unwrap();
        let at = |d: f32| 1.0 / (l.attn[0] + l.attn[1] * d + l.attn[2] * d * d);
        // vrad scales the curve so it is 1/2 at the fifty-percent distance
        assert!((at(128.0) - 0.5).abs() < 1e-3, "{:?}", l.attn);
    }

    #[test]
    fn pier_lamp_matches_the_world_light_vrad_wrote() {
        // a street lamp of obschaya_karta and its world light in the c294 build (lump 15)
        let get = |k: &str| match k {
            "origin" => Some("-2757 -177 137.46".to_string()),
            "_light" => Some("255 195 143 700".to_string()),
            "_quadratic_attn" => Some("1".to_string()),
            "_fifty_percent_distance" => Some("94".to_string()),
            "_zero_percent_distance" => Some("315".to_string()),
            "_hardfalloff" => Some("1".to_string()),
            _ => None,
        };
        let l = parse_light(1, "light", &get).unwrap();
        for (a, b) in l.intensity.to_array().iter().zip([2.745098f32, 1.5214078, 0.76896894]) {
            assert!((a - b).abs() < 1e-4, "{:?}", l.intensity);
        }
        for (a, b) in l.attn.iter().zip([0.08153756f32, 0.0010147946, 0.00020632318]) {
            assert!((a - b).abs() < 1e-6 + b * 1e-3, "{:?}", l.attn);
        }
        assert_eq!(l.fade, (259.75, 315.0));
        // straight under it on the deck, 112 units down: 0.62 before shadows, the value the fast view shows
        let deck = l.at(bv(Vec3::new(-2757.0, -177.0, 25.46)), Vec3::Y);
        assert!((crate::litcheck::lum(deck) - 0.63).abs() < 0.02, "{deck:?}");
        // past the zero-percent distance nothing
        assert_eq!(l.at(bv(Vec3::new(-2757.0, -177.0 - 320.0, 137.46)), Vec3::Z), Vec3::ZERO);
    }
}

