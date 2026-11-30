//! What spends the compiled map's tables: every face of the last BSP is traced back to the brush
//! of the document it came from, brushes that touch are joined into structures, and each
//! structure, material and area gets its share of each limit.
//!
//! t-junctions: vbsp turns a face that got even one extra vertex on an edge into a triangle list
//! of 3 × (vertices − 2) indices (lump 39). So the share of a face is exact, and a structure's
//! share is the sum over its faces. A face vbsp merged from several coplanar brushes is shared
//! equally between them.

use std::collections::HashMap;

use serde::Serialize;

use crate::bsp::Bsp;

pub type V3 = [f64; 3];

/// Grid of the brush index, units.
const GRID: f64 = 256.0;
/// How far a face may lie from its brush side (vbsp snaps planes and vertices), units.
const ON_SIDE: f64 = 0.6;
/// Area cells for «Места», units.
pub const AREA: f64 = 2048.0;
/// A structure wider than this is split into area cells (the world's ground, a long wall).
const WIDE: f64 = 3072.0;
/// Most points of a face tried against the brushes.
const SAMPLES: usize = 9;

fn le_i32(b: &[u8], o: usize) -> i32 {
    b.get(o..o + 4).map(|s| i32::from_le_bytes(s.try_into().unwrap())).unwrap_or(0)
}
fn le_u16(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map(|s| u16::from_le_bytes(s.try_into().unwrap())).unwrap_or(0)
}
fn le_i16(b: &[u8], o: usize) -> i16 {
    le_u16(b, o) as i16
}
fn le_f32(b: &[u8], o: usize) -> f32 {
    b.get(o..o + 4).map(|s| f32::from_le_bytes(s.try_into().unwrap())).unwrap_or(0.0)
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// One face of the BSP (lump 7) with what it costs.
#[derive(Clone, Debug)]
pub struct BspFace {
    pub pts: Vec<[f32; 3]>,
    pub n: [f32; 3],
    pub d: f32,
    pub mat: u32,
    /// t-junction indices of this face (0 for a face without patches).
    pub tj: u32,
    pub disp: bool,
}

#[derive(Clone, Debug, Default)]
pub struct BspFaces {
    pub faces: Vec<BspFace>,
    pub mats: Vec<String>,
    /// Indices of the whole lump 39.
    pub tj_lump: u64,
    /// Indices of patches no face refers to (vbsp leaves them after merging faces).
    pub tj_orphan: u64,
}

pub fn read_faces(b: &Bsp) -> Result<BspFaces, String> {
    for i in [1usize, 2, 3, 6, 7, 12, 13, 37, 39, 43, 44] {
        if !b.lumps[i].plain() {
            return Err("карта сжата (bspzip -compress) — нужна несжатая сборка".into());
        }
    }
    let planes = b.bytes(1);
    let verts = b.bytes(3);
    let edges = b.bytes(12);
    let surf = b.bytes(13);
    let texinfo = b.bytes(6);
    let texdata = b.bytes(2);
    let tab = b.bytes(44);
    let sdata = b.bytes(43);
    let prims = b.bytes(37);
    let nprims = prims.len() / 10;
    let mut used = vec![false; nprims];
    let mut out = BspFaces::default();
    let mut mat_of_td: HashMap<i32, u32> = HashMap::new();
    let fl = b.bytes(7);
    for f in 0..fl.len() / 56 {
        let o = f * 56;
        let pn = le_u16(fl, o) as usize;
        let fe = le_i32(fl, o + 4).max(0) as usize;
        let ne = le_i16(fl, o + 8).max(0) as usize;
        let ti = le_i16(fl, o + 10);
        let di = le_i16(fl, o + 12);
        let nprim = le_u16(fl, o + 48) as usize;
        let fprim = le_u16(fl, o + 50) as usize;
        let mut tj = 0u32;
        for k in fprim..(fprim + nprim).min(nprims) {
            tj += le_u16(prims, k * 10 + 4) as u32;
            used[k] = true;
        }
        let mut pts = Vec::with_capacity(ne);
        for k in 0..ne {
            let e = le_i32(surf, (fe + k) * 4);
            let v = if e >= 0 { le_u16(edges, e as usize * 4) } else { le_u16(edges, (-e) as usize * 4 + 2) } as usize;
            pts.push([le_f32(verts, v * 12), le_f32(verts, v * 12 + 4), le_f32(verts, v * 12 + 8)]);
        }
        // the face normal is its plane's as stored; the side byte does not flip it here
        let n = [le_f32(planes, pn * 20), le_f32(planes, pn * 20 + 4), le_f32(planes, pn * 20 + 8)];
        let d = le_f32(planes, pn * 20 + 12);
        let mat = if ti >= 0 {
            let td = le_i32(texinfo, ti as usize * 72 + 68);
            let next = mat_of_td.len() as u32;
            *mat_of_td.entry(td).or_insert_with(|| {
                let si = le_i32(texdata, td.max(0) as usize * 32 + 12).max(0) as usize;
                let so = le_i32(tab, si * 4).max(0) as usize;
                let end = sdata.get(so..).and_then(|s| s.iter().position(|&c| c == 0)).map(|p| so + p).unwrap_or(so);
                out.mats.push(String::from_utf8_lossy(sdata.get(so..end).unwrap_or(&[])).to_ascii_uppercase());
                next
            })
        } else {
            u32::MAX
        };
        out.faces.push(BspFace { pts, n, d, mat, tj, disp: di >= 0 });
    }
    out.tj_lump = (b.lumps[39].size() / 2) as u64;
    out.tj_orphan = (0..nprims).filter(|k| !used[*k]).map(|k| le_u16(prims, k * 10 + 4) as u64).sum();
    Ok(out)
}

/// A brush of the document as the tracer needs it.
#[derive(Clone, Debug)]
pub struct SolidIn {
    pub id: u64,
    /// 0 for the world, else the owning entity's id.
    pub owner: u64,
    /// The owner's class (worldspawn, func_detail, …).
    pub class: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct SolidGeo {
    pub id: u64,
    pub owner: u64,
    pub detail: bool,
    pub planes: Vec<(V3, f64)>,
    pub mats: Vec<String>,
    pub lo: V3,
    pub hi: V3,
    /// Only tool materials (nodraw, clip, skip…): a hull, not a thing on the map.
    pub hull: bool,
}

pub fn is_tool(m: &str) -> bool {
    m.starts_with("TOOLS/")
}

pub fn parse_solid(s: &SolidIn) -> Option<SolidGeo> {
    if crate::brushedit::has_disp(&s.text) {
        return None;
    }
    let mut planes = Vec::new();
    let mut mats = Vec::new();
    for side in crate::brushedit::side_kvs(&s.text) {
        let get = |k: &str| side.iter().find(|(kk, _)| kk.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str());
        let p = crate::brushedit::plane_points(get("plane").unwrap_or(""));
        if p.len() != 3 {
            continue;
        }
        let n = cross(sub(p[2], p[0]), sub(p[1], p[0]));
        let l = dot(n, n).sqrt();
        if l < 1e-9 {
            continue;
        }
        let n = [n[0] / l, n[1] / l, n[2] / l];
        planes.push((n, dot(n, p[0])));
        mats.push(get("material").unwrap_or("").to_ascii_uppercase());
    }
    let k = planes.len();
    if k < 4 {
        return None;
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for i in 0..k {
        for j in i + 1..k {
            let cij = cross(planes[i].0, planes[j].0);
            for l in j + 1..k {
                let det = dot(planes[l].0, cij);
                if det.abs() < 1e-9 {
                    continue;
                }
                let cjl = cross(planes[j].0, planes[l].0);
                let cli = cross(planes[l].0, planes[i].0);
                let x: V3 = [0, 1, 2].map(|c| (planes[i].1 * cjl[c] + planes[j].1 * cli[c] + planes[l].1 * cij[c]) / det);
                if planes.iter().any(|(n, d)| dot(*n, x) - d > 0.05) {
                    continue;
                }
                for c in 0..3 {
                    lo[c] = lo[c].min(x[c]);
                    hi[c] = hi[c].max(x[c]);
                }
            }
        }
    }
    if lo[0] > hi[0] {
        return None;
    }
    let hull = mats.iter().all(|m| is_tool(m));
    Some(SolidGeo { id: s.id, owner: s.owner, detail: s.class.eq_ignore_ascii_case("func_detail"), planes, mats, lo, hi, hull })
}

fn cell(v: f64) -> i64 {
    (v / GRID).floor() as i64
}

struct Index {
    grid: HashMap<(i64, i64), Vec<u32>>,
}

impl Index {
    fn new(s: &[SolidGeo]) -> Index {
        let mut grid: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (i, g) in s.iter().enumerate() {
            for x in cell(g.lo[0])..=cell(g.hi[0]) {
                for y in cell(g.lo[1])..=cell(g.hi[1]) {
                    grid.entry((x, y)).or_default().push(i as u32);
                }
            }
        }
        Index { grid }
    }

    /// The brush whose side the point lies on, facing `n`.
    fn side_at(&self, s: &[SolidGeo], p: V3, n: V3, d: f64) -> Option<usize> {
        for &i in self.grid.get(&(cell(p[0]), cell(p[1])))? {
            let g = &s[i as usize];
            if (0..3).any(|c| p[c] < g.lo[c] - ON_SIDE || p[c] > g.hi[c] + ON_SIDE) {
                continue;
            }
            if !g.planes.iter().any(|(pn, pd)| dot(*pn, n) > 0.999 && (pd - d).abs() < ON_SIDE) {
                continue;
            }
            if g.planes.iter().all(|(pn, pd)| dot(*pn, p) <= pd + ON_SIDE) {
                return Some(i as usize);
            }
        }
        None
    }
}

/// Points spread over a face: its middle and the middles of its fan triangles.
fn samples(pts: &[[f32; 3]]) -> Vec<V3> {
    let v: Vec<V3> = pts.iter().map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]).collect();
    let n = v.len().max(1) as f64;
    let mut out = vec![[0, 1, 2].map(|c| v.iter().map(|p| p[c]).sum::<f64>() / n)];
    if v.len() >= 3 {
        let step = ((v.len() - 2) / (SAMPLES - 1)).max(1);
        let mut k = 1;
        while k + 1 < v.len() && out.len() < SAMPLES {
            out.push([0, 1, 2].map(|c| (v[0][c] + v[k][c] + v[k + 1][c]) / 3.0));
            k += step;
        }
    }
    out
}

/// What one thing on the map costs.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Cost {
    pub tj: f64,
    pub faces: f64,
    pub brushes: usize,
    pub sides: usize,
    pub planes: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct Piece {
    /// "structure", "area" (part of something wide, cut by the area grid) or "material".
    pub kind: &'static str,
    pub cost: Cost,
    pub solids: Vec<u64>,
    pub lo: V3,
    pub hi: V3,
    /// Visible materials by sides, most first.
    pub mats: Vec<(String, usize)>,
    /// Brushes that belong to the world (not func_detail): they cut the BSP tree.
    pub world: usize,
    /// Others of the same make (brush count, main material and size).
    pub same: usize,
    /// Faces of the BSP that belong to it, for the heat map.
    #[serde(skip)]
    pub faces: Vec<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub tj_lump: u64,
    pub tj_orphan: u64,
    pub tj_faces: u64,
    pub tj_untraced: f64,
    pub faces: usize,
    pub solids: usize,
    pub pieces: Vec<Piece>,
    pub materials: Vec<Piece>,
    /// Models the compiler could not load in that build: their copies are missing from the map.
    pub lost_models: Vec<String>,
    #[serde(skip)]
    pub bsp: BspFaces,
    /// Per BSP face, the share of the hottest structure it belongs to, 0…1, for colouring.
    #[serde(skip)]
    pub heat: Vec<f32>,
}

struct Uf(Vec<u32>);
impl Uf {
    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] as usize != x {
            let p = self.0[x] as usize;
            self.0[x] = self.0[p];
            x = p;
        }
        x
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a] = b as u32;
        }
    }
}

fn touch(a: &SolidGeo, b: &SolidGeo) -> bool {
    (0..3).all(|c| a.lo[c] - 1.0 <= b.hi[c] && b.lo[c] - 1.0 <= a.hi[c])
}

fn plane_key(n: V3, d: f64) -> (i64, i64, i64, i64) {
    ((n[0] * 1000.0).round() as i64, (n[1] * 1000.0).round() as i64, (n[2] * 1000.0).round() as i64, (d * 10.0).round() as i64)
}

pub fn analyse(bsp: BspFaces, solids: &[SolidIn]) -> Report {
    let geo: Vec<SolidGeo> = solids.iter().filter_map(parse_solid).collect();
    let idx = Index::new(&geo);
    let mut per_solid = vec![Cost::default(); geo.len()];
    let mut face_owners: Vec<Vec<u32>> = vec![Vec::new(); bsp.faces.len()];
    let mut untraced = 0.0;
    let mut mat_cost: HashMap<u32, (f64, f64, Vec<u32>)> = HashMap::new();
    for (fi, f) in bsp.faces.iter().enumerate() {
        if f.disp || f.pts.len() < 3 {
            continue;
        }
        let n = [f.n[0] as f64, f.n[1] as f64, f.n[2] as f64];
        let mut hit: Vec<usize> = Vec::new();
        for p in samples(&f.pts) {
            if let Some(i) = idx.side_at(&geo, p, n, f.d as f64) {
                if !hit.contains(&i) {
                    hit.push(i);
                }
            }
        }
        let m = mat_cost.entry(f.mat).or_default();
        m.0 += f.tj as f64;
        m.1 += 1.0;
        if f.tj > 0 {
            m.2.push(fi as u32);
        }
        if hit.is_empty() {
            untraced += f.tj as f64;
            continue;
        }
        let share = 1.0 / hit.len() as f64;
        for &i in &hit {
            per_solid[i].tj += f.tj as f64 * share;
            per_solid[i].faces += share;
        }
        face_owners[fi] = hit.iter().map(|&i| i as u32).collect();
    }
    // structures: brushes of one owner that touch; hulls stay alone
    let mut uf = Uf((0..geo.len() as u32).collect());
    for ids in idx.grid.values() {
        for a in 0..ids.len() {
            let ga = &geo[ids[a] as usize];
            if ga.hull {
                continue;
            }
            for b in a + 1..ids.len() {
                let gb = &geo[ids[b] as usize];
                if !gb.hull && ga.owner == gb.owner && touch(ga, gb) {
                    uf.join(ids[a] as usize, ids[b] as usize);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for i in 0..geo.len() {
        let r = uf.find(i);
        groups.entry(r).or_default().push(i);
    }
    let mut lists: Vec<(&'static str, Vec<usize>)> = Vec::new();
    for (_, ids) in groups {
        let (lo, hi) = bounds(&geo, &ids);
        if hi[0] - lo[0] > WIDE || hi[1] - lo[1] > WIDE {
            let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
            for i in ids {
                let g = &geo[i];
                let k = (((g.lo[0] + g.hi[0]) * 0.5 / AREA).floor() as i64, ((g.lo[1] + g.hi[1]) * 0.5 / AREA).floor() as i64);
                cells.entry(k).or_default().push(i);
            }
            lists.extend(cells.into_values().map(|v| ("area", v)));
        } else {
            lists.push(("structure", ids));
        }
    }
    let mut solid_piece = vec![usize::MAX; geo.len()];
    let mut pieces: Vec<Piece> = Vec::new();
    for (kind, ids) in lists {
        let (lo, hi) = bounds(&geo, &ids);
        let mut cost = Cost::default();
        let mut mats: HashMap<&str, usize> = HashMap::new();
        let mut planes = std::collections::HashSet::new();
        for &i in &ids {
            let g = &geo[i];
            cost.tj += per_solid[i].tj;
            cost.faces += per_solid[i].faces;
            cost.brushes += 1;
            cost.sides += g.planes.len();
            for (k, (n, d)) in g.planes.iter().enumerate() {
                planes.insert(plane_key(*n, *d));
                if !is_tool(&g.mats[k]) {
                    *mats.entry(g.mats[k].as_str()).or_default() += 1;
                }
            }
        }
        cost.planes = planes.len();
        let mut mats: Vec<(String, usize)> = mats.into_iter().map(|(m, n)| (m.to_string(), n)).collect();
        mats.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let world = ids.iter().filter(|&&i| !geo[i].detail).count();
        for &i in &ids {
            solid_piece[i] = pieces.len();
        }
        pieces.push(Piece { kind, cost, solids: ids.iter().map(|&i| geo[i].id).collect(), lo, hi, mats, world, same: 0, faces: Vec::new() });
    }
    for (fi, owners) in face_owners.iter().enumerate() {
        let mut seen: Vec<usize> = Vec::new();
        for &o in owners {
            let p = solid_piece[o as usize];
            if p != usize::MAX && !seen.contains(&p) {
                seen.push(p);
                pieces[p].faces.push(fi as u32);
            }
        }
    }
    // same make: brush count within a tenth, main material, size to 32 units
    let sig = |p: &Piece| {
        let mut s = [p.hi[0] - p.lo[0], p.hi[1] - p.lo[1]];
        s.sort_by(f64::total_cmp);
        (p.mats.first().map(|m| m.0.clone()).unwrap_or_default(), (s[0] / 32.0).round() as i64, (s[1] / 32.0).round() as i64, ((p.hi[2] - p.lo[2]) / 32.0).round() as i64, (p.cost.brushes as f64).log(1.1).round() as i64)
    };
    let mut makes: HashMap<_, usize> = HashMap::new();
    for p in pieces.iter().filter(|p| p.kind == "structure" && p.cost.brushes >= 8) {
        *makes.entry(sig(p)).or_default() += 1;
    }
    for p in pieces.iter_mut().filter(|p| p.kind == "structure" && p.cost.brushes >= 8) {
        p.same = makes.get(&sig(p)).copied().unwrap_or(1).saturating_sub(1);
    }
    pieces.retain(|p| p.cost.brushes > 0 && (p.cost.tj > 0.0 || p.cost.faces > 0.0 || !p.mats.is_empty()));
    pieces.sort_by(|a, b| b.cost.tj.total_cmp(&a.cost.tj).then(b.cost.faces.total_cmp(&a.cost.faces)));
    let mut heat = vec![0f32; bsp.faces.len()];
    let top = bsp.faces.iter().map(|f| f.tj).max().unwrap_or(1).max(1) as f32;
    for (fi, f) in bsp.faces.iter().enumerate() {
        heat[fi] = f.tj as f32 / top;
    }
    let mut materials: Vec<Piece> = mat_cost
        .into_iter()
        .filter(|(m, _)| (*m as usize) < bsp.mats.len())
        .map(|(m, (tj, faces, fl))| Piece {
            kind: "material",
            cost: Cost { tj, faces, ..Default::default() },
            solids: Vec::new(),
            lo: [0.0; 3],
            hi: [0.0; 3],
            mats: vec![(bsp.mats[m as usize].clone(), faces as usize)],
            world: 0,
            same: 0,
            faces: fl,
        })
        .collect();
    materials.sort_by(|a, b| b.cost.tj.total_cmp(&a.cost.tj).then(b.cost.faces.total_cmp(&a.cost.faces)));
    for m in &mut materials {
        let (lo, hi) = face_bounds(&bsp, &m.faces);
        m.lo = lo;
        m.hi = hi;
    }
    Report {
        tj_lump: bsp.tj_lump,
        tj_orphan: bsp.tj_orphan,
        tj_faces: bsp.faces.iter().map(|f| f.tj as u64).sum(),
        tj_untraced: untraced,
        faces: bsp.faces.len(),
        solids: geo.len(),
        pieces,
        materials,
        lost_models: Vec::new(),
        heat,
        bsp,
    }
}

fn bounds(geo: &[SolidGeo], ids: &[usize]) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for &i in ids {
        for c in 0..3 {
            lo[c] = lo[c].min(geo[i].lo[c]);
            hi[c] = hi[c].max(geo[i].hi[c]);
        }
    }
    (lo, hi)
}

pub fn face_bounds(b: &BspFaces, faces: &[u32]) -> (V3, V3) {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for &f in faces {
        for p in &b.faces[f as usize].pts {
            for c in 0..3 {
                lo[c] = lo[c].min(p[c] as f64);
                hi[c] = hi[c].max(p[c] as f64);
            }
        }
    }
    (lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(id: u64, owner: u64, lo: V3, hi: V3, mat: &str) -> SolidIn {
        let f = |v: f64| crate::brushedit::fmt(v, 3);
        let (x0, y0, z0, x1, y1, z1) = (f(lo[0]), f(lo[1]), f(lo[2]), f(hi[0]), f(hi[1]), f(hi[2]));
        // Hammer winding: the normal of (p0, p1, p2) by (p2 - p0) × (p1 - p0) points out
        let sides = [
            format!("({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})"),
            format!("({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})"),
            format!("({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})"),
            format!("({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})"),
            format!("({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})"),
            format!("({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})"),
        ];
        let mut t = format!("solid\n{{\n\t\"id\" \"{id}\"\n");
        for (k, s) in sides.iter().enumerate() {
            t += &format!("\tside\n\t{{\n\t\t\"id\" \"{}\"\n\t\t\"plane\" \"{s}\"\n\t\t\"material\" \"{mat}\"\n\t}}\n", id * 10 + k as u64);
        }
        t += "}\n";
        SolidIn { id, owner, class: if owner == 0 { "worldspawn".into() } else { "func_detail".into() }, text: t }
    }

    #[test]
    fn cube_planes_point_out() {
        let g = parse_solid(&cube(1, 0, [0.0, 0.0, 0.0], [64.0, 32.0, 16.0], "A")).unwrap();
        assert_eq!(g.lo, [0.0, 0.0, 0.0]);
        assert_eq!(g.hi, [64.0, 32.0, 16.0]);
        assert!(g.planes.iter().all(|(n, d)| dot(*n, [32.0, 16.0, 8.0]) < *d), "the middle is inside every side");
    }

    #[test]
    fn faces_trace_to_brushes_and_structures_join() {
        let solids = vec![
            cube(1, 5, [0.0, 0.0, 0.0], [64.0, 8.0, 8.0], "WOOD/BEAM"),
            cube(2, 5, [28.0, 0.0, 8.0], [36.0, 8.0, 64.0], "WOOD/BEAM"),
            cube(3, 0, [500.0, 0.0, 0.0], [564.0, 64.0, 64.0], "STONE/WALL"),
        ];
        // the top of the beam, patched by the post's corners: 6 vertices, 12 indices
        let top = BspFace { pts: vec![[0.0, 0.0, 8.0], [0.0, 8.0, 8.0], [28.0, 8.0, 8.0], [36.0, 8.0, 8.0], [64.0, 8.0, 8.0], [64.0, 0.0, 8.0]], n: [0.0, 0.0, 1.0], d: 8.0, mat: 0, tj: 12, disp: false };
        let wall = BspFace { pts: vec![[500.0, 0.0, 64.0], [564.0, 0.0, 64.0], [564.0, 64.0, 64.0], [500.0, 64.0, 64.0]], n: [0.0, 0.0, 1.0], d: 64.0, mat: 1, tj: 0, disp: false };
        let b = BspFaces { faces: vec![top, wall], mats: vec!["WOOD/BEAM".into(), "STONE/WALL".into()], tj_lump: 20, tj_orphan: 8 };
        let r = analyse(b, &solids);
        assert_eq!(r.solids, 3);
        assert_eq!(r.tj_untraced, 0.0);
        let frame = r.pieces.iter().find(|p| p.solids.contains(&1)).unwrap();
        assert!(frame.solids.contains(&2), "beam and post touch: one structure");
        assert_eq!(frame.cost.tj, 12.0);
        assert_eq!(frame.world, 0);
        let stone = r.pieces.iter().find(|p| p.solids.contains(&3)).unwrap();
        assert_eq!(stone.cost.faces, 1.0);
        assert_eq!(stone.world, 1);
        assert_eq!(r.materials[0].mats[0].0, "WOOD/BEAM");
    }
}
