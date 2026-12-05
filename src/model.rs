//! Studio model geometry through source-mdl, in model space as stored in the VVD (rest pose).

use source_mdl::{GeometryOptions, StudioModel};

use crate::vfs::Vfs;

pub struct SubMesh {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    /// Material path candidates (relative to materials/, no extension) per skin family.
    pub materials: Vec<Vec<String>>,
    /// Index into the model's texture table per skin family (what `materials` was found from).
    pub tex: Vec<usize>,
}

pub struct ModelData {
    pub meshes: Vec<SubMesh>,
    /// The texture table: name as stored in the MDL, and material path candidates.
    pub textures: Vec<(String, Vec<String>)>,
    pub static_prop: bool,
    pub physics_only: bool,
    pub skins: usize,
    pub lods: usize,
    pub tris: usize,
    /// Share of the triangles in loose pieces of at most `CARD_TRIS` triangles (leaf cards, grass blades).
    pub card_share: f32,
}

/// A loose piece this small is a flat card: edge collapse has nothing to merge in it.
pub const CARD_TRIS: usize = 8;

/// Share of triangles in loose pieces of at most CARD_TRIS triangles; pieces are joined by shared positions
/// (to a thousandth of a unit), so seams of the UV layout do not split them.
pub fn card_share(meshes: &[SubMesh]) -> f32 {
    let mut key = std::collections::HashMap::<[i64; 3], usize>::new();
    let mut parent: Vec<usize> = Vec::new();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut tri_v = Vec::new();
    for m in meshes {
        let ids: Vec<usize> = m
            .pos
            .iter()
            .map(|p| {
                let k = p.map(|c| (c as f64 * 1000.0).round() as i64);
                *key.entry(k).or_insert_with(|| {
                    parent.push(parent.len());
                    parent.len() - 1
                })
            })
            .collect();
        for t in m.idx.chunks_exact(3) {
            let (a, b, c) = (ids[t[0] as usize], ids[t[1] as usize], ids[t[2] as usize]);
            for (x, y) in [(a, b), (b, c)] {
                let (rx, ry) = (root(&mut parent, x), root(&mut parent, y));
                if rx != ry {
                    parent[rx] = ry;
                }
            }
            tri_v.push(a);
        }
    }
    if tri_v.is_empty() {
        return 0.0;
    }
    let mut size = std::collections::HashMap::<usize, usize>::new();
    let roots: Vec<usize> = tri_v.iter().map(|&v| root(&mut parent, v)).collect();
    for &r in &roots {
        *size.entry(r).or_default() += 1;
    }
    roots.iter().filter(|r| size[r] <= CARD_TRIS).count() as f32 / roots.len() as f32
}

pub enum ModelError {
    Missing(&'static str),
    Parse(String),
}

/// A model whose $keyvalues hold a prop_data block without "allowstatic" "1" (barrels, crates, furniture):
/// vbsp deletes it as a prop_static («must be used on a dynamic entity»).
pub fn physics_only(mdl: &[u8]) -> bool {
    let at = |o: usize| mdl.get(o..o + 4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
    // studiohdr_t keyvalueindex, keyvaluesize
    let (Some(ki), Some(ks)) = (at(312), at(316)) else { return false };
    if ki <= 0 || ks <= 0 {
        return false;
    }
    let Some(text) = mdl.get(ki as usize..(ki as usize).saturating_add(ks as usize)) else { return false };
    let text = String::from_utf8_lossy(text).to_ascii_lowercase();
    let Some(p) = text.find("prop_data") else { return false };
    let block = &text[p..];
    let block = &block[..block.find('}').unwrap_or(block.len())];
    let allow = block.split('"').map(str::trim).filter(|s| !s.is_empty()).collect::<Vec<_>>();
    !allow.windows(2).any(|w| w[0] == "allowstatic" && (w[1] == "1" || w[1] == "true"))
}

pub fn load(vfs: &Vfs, path: &str) -> Result<ModelData, ModelError> {
    let base = path.strip_suffix(".mdl").unwrap_or(path);
    let mdl = vfs.read(path).ok_or(ModelError::Missing("mdl"))?;
    let vvd = vfs.read(&format!("{base}.vvd")).ok_or(ModelError::Missing("vvd"))?;
    let vtx = ["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"]
        .iter()
        .find_map(|e| vfs.read(&format!("{base}.{e}")))
        .ok_or(ModelError::Missing("vtx"))?;
    let sm = StudioModel::from_bytes(&mdl, &vvd, &vtx).map_err(|e| ModelError::Parse(e.to_string()))?;

    let opts = GeometryOptions::default();
    let geo = sm.geometry(&opts).map_err(|e| ModelError::Parse(e.to_string()))?.into_ccw();
    let skins = sm.mdl().skins.len().max(1);
    let mut per_skin: Vec<Vec<(usize, Vec<String>)>> = Vec::new();
    for s in 0..skins {
        let o = GeometryOptions { skin: s, ..Default::default() };
        match sm.material_references(&o) {
            Ok(r) => per_skin.push(r.into_iter().map(|m| (m.index, m.path_candidates)).collect()),
            Err(_) => break,
        }
    }
    let textures = (0..sm.mdl().materials.len()).map(|i| (sm.mdl().materials[i].name.clone(), sm.mdl().material_path_candidates(i).unwrap_or_default())).collect();

    let mut meshes = Vec::new();
    let mut tris = 0;
    for (mi, gm) in geo.meshes.iter().enumerate() {
        if gm.indices.is_empty() {
            continue;
        }
        let mut remap = std::collections::HashMap::<u32, u32>::new();
        let mut m = SubMesh { pos: vec![], nrm: vec![], uv: vec![], idx: vec![], materials: vec![], tex: vec![] };
        for &i in &gm.indices {
            let ni = *remap.entry(i).or_insert_with(|| {
                let v = &geo.vertices[i as usize];
                m.pos.push(v.position);
                m.nrm.push(v.normal);
                m.uv.push(v.uv);
                (m.pos.len() - 1) as u32
            });
            m.idx.push(ni);
        }
        tris += m.idx.len() / 3;
        for s in &per_skin {
            let (i, c) = s.get(mi).cloned().unwrap_or_else(|| (gm.material.index, gm.material.path_candidates.clone()));
            m.materials.push(c);
            m.tex.push(i);
        }
        if m.materials.is_empty() {
            m.materials.push(gm.material.path_candidates.clone());
            m.tex.push(gm.material.index);
        }
        meshes.push(m);
    }
    Ok(ModelData {
        card_share: card_share(&meshes),
        meshes,
        textures,
        static_prop: sm.mdl().header.flags.contains(source_mdl::mdl::ModelFlags::STATIC_PROP),
        physics_only: physics_only(&mdl),
        skins,
        lods: sm.vtx().lod_count,
        tris,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mesh(pos: Vec<[f32; 3]>, idx: Vec<u32>) -> SubMesh {
        let n = pos.len();
        SubMesh { pos, nrm: vec![[0.0, 0.0, 1.0]; n], uv: vec![[0.0, 0.0]; n], idx, materials: vec![], tex: vec![] }
    }

    /// `n` loose quads, each two triangles on four vertices of its own.
    fn cards(n: usize) -> SubMesh {
        let mut pos = vec![];
        let mut idx = vec![];
        for k in 0..n {
            let x = k as f32 * 10.0;
            let b = pos.len() as u32;
            pos.extend([[x, 5.0, 0.0], [x + 1.0, 5.0, 0.0], [x + 1.0, 5.0, 1.0], [x, 5.0, 1.0]]);
            idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        mesh(pos, idx)
    }

    /// A connected strip of `n` quads, split along its middle into two meshes that only share positions.
    fn trunk(n: usize) -> Vec<SubMesh> {
        let half = |from: usize, to: usize| {
            let mut pos = vec![];
            let mut idx = vec![];
            for k in from..to {
                let b = pos.len() as u32;
                let x = k as f32;
                pos.extend([[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0], [x + 1.0, 0.0, 1.0], [x, 0.0, 1.0]]);
                idx.extend([b, b + 1, b + 2, b, b + 2, b + 3]);
            }
            mesh(pos, idx)
        };
        vec![half(0, n / 2), half(n / 2, n)]
    }

    #[test]
    fn loose_quads_are_cards_and_a_welded_strip_is_not() {
        assert_eq!(card_share(&[cards(50)]), 1.0);
        assert_eq!(card_share(&trunk(40)), 0.0);
        let mut both = trunk(40);
        both.push(cards(40));
        assert!((card_share(&both) - 0.5).abs() < 1e-6);
    }
}