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
}

pub struct ModelData {
    pub meshes: Vec<SubMesh>,
    pub static_prop: bool,
    pub skins: usize,
    pub lods: usize,
    pub tris: usize,
}

pub enum ModelError {
    Missing(&'static str),
    Parse(String),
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
    let mut per_skin: Vec<Vec<Vec<String>>> = Vec::new();
    for s in 0..skins {
        let o = GeometryOptions { skin: s, ..Default::default() };
        match sm.material_references(&o) {
            Ok(r) => per_skin.push(r.into_iter().map(|m| m.path_candidates).collect()),
            Err(_) => break,
        }
    }

    let mut meshes = Vec::new();
    let mut tris = 0;
    for (mi, gm) in geo.meshes.iter().enumerate() {
        if gm.indices.is_empty() {
            continue;
        }
        let mut remap = std::collections::HashMap::<u32, u32>::new();
        let mut m = SubMesh { pos: vec![], nrm: vec![], uv: vec![], idx: vec![], materials: vec![] };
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
            m.materials.push(s.get(mi).cloned().unwrap_or_else(|| gm.material.path_candidates.clone()));
        }
        if m.materials.is_empty() {
            m.materials.push(gm.material.path_candidates.clone());
        }
        meshes.push(m);
    }
    Ok(ModelData {
        meshes,
        static_prop: sm.mdl().header.flags.contains(source_mdl::mdl::ModelFlags::STATIC_PROP),
        skins,
        lods: sm.vtx().lod_count,
        tris,
    })
}
