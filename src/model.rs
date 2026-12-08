//! Studio model geometry through source-mdl, in model space as stored in the VVD (rest pose),
//! plus a conservative lazy sequence-0 frame-0 pose path for marked stationary overrides.

use source_mdl::{GeometryOptions, StudioModel};

use crate::vfs::Vfs;

/// Which skeleton pose of a model is shown and picked in the editor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ModelPose {
    /// VVD bind/rest pose (default for all non-stationary modes, thumbnails, ghosts).
    #[default]
    Rest,
    /// Cached sequence 0, frame 0 pose for marked stationary overrides (`rh_still`).
    Seq0,
}

/// Preview state of a model's sequence-0 frame-0 pose when used in stationary override mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PosePreview {
    /// Not yet evaluated (no stationary override of this model has been spawned).
    #[default]
    Pending,
    /// Sequence 0 frame 0 is reliably identical to the VVD rest pose (reuses rest geometry).
    Identical,
    /// Sequence 0 frame 0 differs from rest and is actively previewed with cached posed geometry.
    Matched,
    /// Unsupported sequence/skeleton features or parse failure: falls back to rest pose.
    Fallback,
}

/// Outcome of lazily extracting sequence-0 frame-0 geometry for a model.
pub enum Seq0Load {
    /// Reliably identical to the VVD rest pose; no duplicate geometry needed.
    Identical,
    /// Distinct supported sequence-0 frame-0 geometry (one `SubMesh` per non-empty mesh part).
    Posed(Vec<SubMesh>),
    /// Conservatively unsupported or failed; caller falls back to rest geometry.
    Unsupported(&'static str),
}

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

const MIN_STUDIOHDR_SIZE: usize = 360;
const STUDIOHDR_V48_SIZE: usize = 408;
const HDR_NUMLOCALPOSEPARAMETERS_OFF: usize = 300;
const HDR_LOCALPOSEPARAMINDEX_OFF: usize = 304;
const MSTUDIOBONE_SIZE: usize = 216;
const MSTUDIOPOSEPARAMDESC_SIZE: usize = 20;
const MSTUDIOSEQDESC_SIZE: usize = 212;
const SEQ_FLAGS_OFF: usize = 12;
const SEQ_GROUPSIZE0_OFF: usize = 68;
const SEQ_GROUPSIZE1_OFF: usize = 72;
const SEQ_PARAMINDEX0_OFF: usize = 76;
const SEQ_PARAMINDEX1_OFF: usize = 80;
const SEQ_PARAMPARENT_OFF: usize = 100;
const SEQ_WEIGHTLISTINDEX_OFF: usize = 156;
const SEQ_POSEKEYINDEX_OFF: usize = 160;
const MSTUDIOANIMDESC_SIZE: usize = 100;
const MSTUDIOANIMDESC_MIN_SIZE: usize = 80;

const STUDIO_AUTOPLAY: i32 = 0x0008;
const STUDIO_ALLZEROS: i32 = 0x0020;
const STUDIO_CYCLEPOSE: i32 = 0x0080;

const SEQ_FLAGS_ALLOWED: i32 = 0x0001 // STUDIO_LOOPING
    | 0x0002 // STUDIO_SNAP
    | STUDIO_ALLZEROS
    | 0x0200 // STUDIO_LOCAL
    | 0x1000 // STUDIO_ACTIVITY
    | 0x2000 // STUDIO_EVENT
    | 0x8000; // STUDIO_NOFORCELOOP

const ANIM_FLAGS_ALLOWED: i32 = 0x0001 // STUDIO_LOOPING
    | 0x0002 // STUDIO_SNAP
    | STUDIO_ALLZEROS
    | 0x0040 // STUDIO_FRAMEANIM (still gated by anim.unsupported.is_none())
    | 0x0200 // STUDIO_LOCAL
    | 0x1000 // STUDIO_ACTIVITY
    | 0x2000 // STUDIO_EVENT
    | 0x8000; // STUDIO_NOFORCELOOP

fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4).map(|s| i32::from_le_bytes(s.try_into().unwrap()))
}

fn f32_at(b: &[u8], o: usize) -> Option<f32> {
    b.get(o..o.checked_add(4)?).map(|s| f32::from_le_bytes(s.try_into().unwrap()))
}

fn read_model_files(vfs: &Vfs, path: &str) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), ModelError> {
    let base = path.strip_suffix(".mdl").unwrap_or(path);
    let mdl = vfs.read(path).ok_or(ModelError::Missing("mdl"))?;
    let vvd = vfs.read(&format!("{base}.vvd")).ok_or(ModelError::Missing("vvd"))?;
    let vtx = ["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"]
        .iter()
        .find_map(|e| vfs.read(&format!("{base}.{e}")))
        .ok_or(ModelError::Missing("vtx"))?;
    Ok((mdl, vvd, vtx))
}

macro_rules! extract_meshes {
    ($sm:expr, $opts:expr, $per_skin:expr) => {{
        match $sm.geometry($opts) {
            Err(e) => Err(ModelError::Parse(e.to_string())),
            Ok(raw) => {
                let geo = raw.into_ccw();
                let per_skin: &[Vec<(usize, Vec<String>)>] = $per_skin;
                let mut meshes = Vec::new();
                let mut tris = 0usize;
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
                    for s in per_skin {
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
                Ok::<(Vec<SubMesh>, usize), ModelError>((meshes, tris))
            }
        }
    }};
}

fn all_finite(meshes: &[SubMesh]) -> bool {
    meshes.iter().all(|m| {
        m.pos.iter().all(|p| p.iter().all(|c| c.is_finite()))
            && m.nrm.iter().all(|n| n.iter().all(|c| c.is_finite()))
    })
}

fn meshes_identical(rest: &[SubMesh], posed: &[SubMesh]) -> bool {
    if rest.len() != posed.len() {
        return false;
    }
    const POS_EPS: f32 = 1e-4;
    const NRM_EPS: f32 = 1e-3;
    rest.iter().zip(posed.iter()).all(|(a, b)| {
        a.pos.len() == b.pos.len()
            && a.nrm.len() == b.nrm.len()
            && a.idx == b.idx
            && a.pos.iter().zip(b.pos.iter()).all(|(pa, pb)| {
                (pa[0] - pb[0]).abs() <= POS_EPS
                    && (pa[1] - pb[1]).abs() <= POS_EPS
                    && (pa[2] - pb[2]).abs() <= POS_EPS
            })
            && a.nrm.iter().zip(b.nrm.iter()).all(|(na, nb)| {
                (na[0] - nb[0]).abs() <= NRM_EPS
                    && (na[1] - nb[1]).abs() <= NRM_EPS
                    && (na[2] - nb[2]).abs() <= NRM_EPS
            })
    })
}

/// Requires an explicit, in-bounds per-bone weightlist for sequence 0 with exact `1.0` for every bone.
fn check_seq0_weights(mdl: &[u8], data_len: usize, seqs_start: usize, numbones: usize) -> Result<(), &'static str> {
    if numbones == 0 {
        return Err("missing sequence weights");
    }
    let data = mdl.get(..data_len).ok_or("truncated sequence weights")?;
    if seqs_start.checked_add(MSTUDIOSEQDESC_SIZE).is_none_or(|e| e > data.len()) {
        return Err("truncated sequence weights");
    }
    let weightlistindex = i32_at(data, seqs_start + SEQ_WEIGHTLISTINDEX_OFF).ok_or("truncated sequence weights")?;
    if weightlistindex == 0 {
        return Err("missing sequence weights");
    }
    if weightlistindex < MSTUDIOSEQDESC_SIZE as i32 {
        return Err("invalid sequence weights");
    }
    let weights_start = seqs_start.checked_add(weightlistindex as usize).ok_or("truncated sequence weights")?;
    let weights_end = numbones
        .checked_mul(4)
        .and_then(|n| weights_start.checked_add(n))
        .ok_or("truncated sequence weights")?;
    if weights_end > data.len() {
        return Err("truncated sequence weights");
    }
    for i in 0..numbones {
        let w = f32_at(data, weights_start + i * 4).ok_or("truncated sequence weights")?;
        if !w.is_finite() || w.to_bits() != 1.0_f32.to_bits() {
            return Err("non-full sequence weights");
        }
    }
    Ok(())
}

/// Permits declared local pose parameters only when the pose-parameter table is valid and in bounds
/// and sequence 0 does not reference any pose parameter.
fn check_seq0_pose_params(
    mdl: &[u8],
    data_len: usize,
    min_hdr: usize,
    seqs_start: usize,
) -> Result<(), &'static str> {
    if min_hdr < MIN_STUDIOHDR_SIZE {
        return Err("invalid mdl header");
    }
    let data = mdl.get(..data_len).ok_or("invalid mdl length")?;
    if data.len() < min_hdr {
        return Err("invalid mdl header");
    }
    let numposeparams = i32_at(data, HDR_NUMLOCALPOSEPARAMETERS_OFF).ok_or("invalid mdl header")?;
    if numposeparams == 0 {
        return Ok(());
    }
    if numposeparams < 0 {
        return Err("invalid pose parameter table");
    }
    let poseparamindex = i32_at(data, HDR_LOCALPOSEPARAMINDEX_OFF).ok_or("invalid mdl header")?;
    if poseparamindex < min_hdr as i32 {
        return Err("invalid pose parameter table");
    }
    let pose_start = poseparamindex as usize;
    let pose_end = (numposeparams as usize)
        .checked_mul(MSTUDIOPOSEPARAMDESC_SIZE)
        .and_then(|n| pose_start.checked_add(n))
        .ok_or("invalid pose parameter table")?;
    if pose_end > data.len() {
        return Err("invalid pose parameter table");
    }
    if seqs_start < min_hdr || seqs_start.checked_add(MSTUDIOSEQDESC_SIZE).is_none_or(|e| e > data.len()) {
        return Err("invalid sequence table");
    }
    let seq0_flags = i32_at(data, seqs_start + SEQ_FLAGS_OFF).ok_or("invalid seq0")?;
    if (seq0_flags & STUDIO_CYCLEPOSE) != 0 {
        return Err("pose parameters");
    }
    if i32_at(data, seqs_start + SEQ_GROUPSIZE0_OFF) != Some(1)
        || i32_at(data, seqs_start + SEQ_GROUPSIZE1_OFF) != Some(1)
    {
        return Err("pose parameters");
    }
    if i32_at(data, seqs_start + SEQ_PARAMINDEX0_OFF) != Some(-1)
        || i32_at(data, seqs_start + SEQ_PARAMINDEX1_OFF) != Some(-1)
    {
        return Err("pose parameters");
    }
    if i32_at(data, seqs_start + SEQ_PARAMPARENT_OFF) != Some(0)
        || i32_at(data, seqs_start + SEQ_POSEKEYINDEX_OFF) != Some(0)
    {
        return Err("pose parameters");
    }
    Ok(())
}

/// Conservative gate for exact sequence-0 frame-0 preview: accepts only models whose sequence 0
/// has a sole local single-blend `[1, 1]` animation with absolute tracks, full bone weights, and
/// no external/included sequences, active pose parameters on sequence 0, bone controllers,
/// procedural bones, IK, autolayers, autoplay, movements, or flags conflicting with simple frame-0
/// evaluation.
fn check_seq0_supported(mdl: &[u8], sm: &StudioModel) -> Result<usize, &'static str> {
    if mdl.len() < MIN_STUDIOHDR_SIZE || mdl.get(0..4) != Some(b"IDST") {
        return Err("invalid mdl header");
    }
    let version = i32_at(mdl, 4).unwrap_or(0);
    if !(44..=49).contains(&version) {
        return Err("unsupported mdl version");
    }
    let min_hdr = if version >= 48 { STUDIOHDR_V48_SIZE } else { MIN_STUDIOHDR_SIZE };
    if mdl.len() < min_hdr {
        return Err("invalid mdl header");
    }
    let length = i32_at(mdl, 76).unwrap_or(0);
    if length < min_hdr as i32 || (length as usize) > mdl.len() {
        return Err("invalid mdl length");
    }
    let data_len = length as usize;
    let numbones = i32_at(mdl, 156).unwrap_or(0);
    let boneindex = i32_at(mdl, 160).unwrap_or(0);
    if numbones < 1 || numbones as usize != sm.mdl().bones.len() {
        return Err("invalid bone count");
    }
    if i32_at(mdl, 164).unwrap_or(0) != 0 {
        return Err("bone controllers");
    }
    if i32_at(mdl, 284).unwrap_or(0) != 0 {
        return Err("ik chains");
    }
    if i32_at(mdl, 320).unwrap_or(0) != 0 {
        return Err("ik autoplay locks");
    }
    if i32_at(mdl, 336).unwrap_or(0) != 0 {
        return Err("included models");
    }
    let szanimblocknameindex = i32_at(mdl, 348).unwrap_or(0);
    let numanimblocks = i32_at(mdl, 352).unwrap_or(0);
    if numanimblocks > 1 {
        return Err("external anim blocks");
    }
    if szanimblocknameindex > 0 {
        match mdl.get(szanimblocknameindex as usize) {
            Some(0) => {}
            _ => return Err("external ani file"),
        }
    }

    // Procedural bones (mstudiobone_t +164 proctype, +168 procindex)
    if boneindex < min_hdr as i32 {
        return Err("invalid bone table");
    }
    let bones_start = boneindex as usize;
    let bones_end = (numbones as usize)
        .checked_mul(MSTUDIOBONE_SIZE)
        .and_then(|n| bones_start.checked_add(n))
        .ok_or("invalid bone table")?;
    if bones_end > data_len {
        return Err("invalid bone table");
    }
    for i in 0..numbones as usize {
        let off = bones_start + i * MSTUDIOBONE_SIZE;
        if i32_at(mdl, off + 164) != Some(0) || i32_at(mdl, off + 168) != Some(0) {
            return Err("procedural bones");
        }
    }

    // Local sequences (mstudioseqdesc_t, 212 bytes)
    let numlocalseq = i32_at(mdl, 188).unwrap_or(0);
    let localseqindex = i32_at(mdl, 192).unwrap_or(0);
    if numlocalseq < 1 || localseqindex < min_hdr as i32 {
        return Err("no local sequences");
    }
    let seqs_start = localseqindex as usize;
    let seqs_end = (numlocalseq as usize)
        .checked_mul(MSTUDIOSEQDESC_SIZE)
        .and_then(|n| seqs_start.checked_add(n))
        .ok_or("invalid sequence table")?;
    if seqs_end > data_len {
        return Err("invalid sequence table");
    }
    // Any autoplay sequence in the model layers on top of sequence 0 at spawn.
    for i in 0..numlocalseq as usize {
        let off = seqs_start + i * MSTUDIOSEQDESC_SIZE;
        let flags = i32_at(mdl, off + 12).ok_or("invalid sequence flags")?;
        if (flags & STUDIO_AUTOPLAY) != 0 {
            return Err("autoplay sequence");
        }
    }
    let seq0_flags = i32_at(mdl, seqs_start + SEQ_FLAGS_OFF).ok_or("invalid seq0")?;
    if (seq0_flags & !SEQ_FLAGS_ALLOWED) != 0 {
        return Err("unsupported sequence flags");
    }
    if i32_at(mdl, seqs_start + SEQ_GROUPSIZE0_OFF) != Some(1)
        || i32_at(mdl, seqs_start + SEQ_GROUPSIZE1_OFF) != Some(1)
    {
        return Err("multi-blend sequence");
    }
    if i32_at(mdl, seqs_start + 144) != Some(0) {
        return Err("sequence ik rules");
    }
    if i32_at(mdl, seqs_start + 148) != Some(0) {
        return Err("sequence autolayers");
    }
    if i32_at(mdl, seqs_start + 164) != Some(0) {
        return Err("sequence ik locks");
    }
    check_seq0_pose_params(mdl, data_len, min_hdr, seqs_start)?;
    check_seq0_weights(mdl, data_len, seqs_start, numbones as usize)?;

    // Parsed sequence 0 from source-mdl
    let seq0 = sm.mdl().sequences.first().ok_or("missing parsed sequence 0")?;
    if (seq0.flags & !SEQ_FLAGS_ALLOWED) != 0 {
        return Err("unsupported sequence flags");
    }
    if seq0.blend_size != [1, 1] || seq0.animations.len() != 1 {
        return Err("multi-blend sequence");
    }
    let anim_idx = seq0.animations[0];

    // Local animation referenced by sequence 0 (mstudioanimdesc_t: 100 bytes in v48-v49;
    // for v44-v47 only index 0 is validated against the shared leading 80-byte layout).
    let numlocalanim = i32_at(mdl, 180).unwrap_or(0);
    let localanimindex = i32_at(mdl, 184).unwrap_or(0);
    if numlocalanim < 1 || localanimindex < min_hdr as i32 || anim_idx >= numlocalanim as usize {
        return Err("invalid local animation");
    }
    if anim_idx > 0 && version < 48 {
        return Err("unsupported animdesc layout");
    }
    let anim_min_size = if version >= 48 { MSTUDIOANIMDESC_SIZE } else { MSTUDIOANIMDESC_MIN_SIZE };
    let anim_off = anim_idx
        .checked_mul(MSTUDIOANIMDESC_SIZE)
        .and_then(|n| (localanimindex as usize).checked_add(n))
        .ok_or("invalid anim table")?;
    if anim_off.checked_add(anim_min_size).is_none_or(|e| e > data_len) {
        return Err("invalid anim table");
    }
    let anim_flags = i32_at(mdl, anim_off + 12).ok_or("invalid anim flags")?;
    if (anim_flags & !ANIM_FLAGS_ALLOWED) != 0 {
        return Err("unsupported animation flags");
    }
    if i32_at(mdl, anim_off + 16).unwrap_or(0) < 1 {
        return Err("empty animation");
    }
    if i32_at(mdl, anim_off + 20) != Some(0) {
        return Err("animation root movement");
    }
    if i32_at(mdl, anim_off + 52) != Some(0) {
        return Err("external animation block");
    }
    if i32_at(mdl, anim_off + 60) != Some(0) {
        return Err("animation ik rules");
    }
    if i32_at(mdl, anim_off + 72) != Some(0) {
        return Err("animation local hierarchy");
    }

    // Parsed animation from source-mdl
    let anim0 = sm.mdl().animations.get(anim_idx).ok_or("missing parsed animation")?;
    if anim0.unsupported.is_some() {
        return Err("unsupported animation encoding");
    }
    if anim0.frame_count == 0 {
        return Err("empty animation");
    }
    if anim0.tracks.iter().any(|t| t.delta) {
        return Err("delta bone track");
    }
    Ok(anim_idx)
}

pub(crate) fn load_seq0_bytes(mdl: &[u8], vvd: &[u8], vtx: &[u8]) -> Seq0Load {
    let Ok(sm) = StudioModel::from_bytes(mdl, vvd, vtx) else {
        return Seq0Load::Unsupported("parse failed");
    };
    if let Err(why) = check_seq0_supported(mdl, &sm) {
        return Seq0Load::Unsupported(why);
    }
    let Ok(pose) = source_mdl::Pose::from_sequence(sm.mdl(), 0, 0) else {
        return Seq0Load::Unsupported("pose unavailable");
    };
    let skinning = pose.skinning(sm.mdl());
    if skinning.len() != sm.mdl().bones.len() {
        return Seq0Load::Unsupported("skinning bone count mismatch");
    }
    let Ok((rest_meshes, _)) = extract_meshes!(&sm, &GeometryOptions::default(), &[]) else {
        return Seq0Load::Unsupported("rest geometry failed");
    };
    let opts = GeometryOptions { skinning, ..Default::default() };
    let Ok((posed_meshes, _)) = extract_meshes!(&sm, &opts, &[]) else {
        return Seq0Load::Unsupported("posed geometry failed");
    };
    if posed_meshes.len() != rest_meshes.len() || !all_finite(&posed_meshes) {
        return Seq0Load::Unsupported("invalid posed geometry");
    }
    if meshes_identical(&rest_meshes, &posed_meshes) {
        return Seq0Load::Identical;
    }
    Seq0Load::Posed(posed_meshes)
}

/// Lazily extracts sequence-0 frame-0 geometry for a model when supported.
pub fn load_seq0(vfs: &Vfs, path: &str) -> Seq0Load {
    let Ok((mdl, vvd, vtx)) = read_model_files(vfs, path) else {
        return Seq0Load::Unsupported("missing files");
    };
    load_seq0_bytes(&mdl, &vvd, &vtx)
}

pub fn load(vfs: &Vfs, path: &str) -> Result<ModelData, ModelError> {
    let (mdl, vvd, vtx) = read_model_files(vfs, path)?;
    let sm = StudioModel::from_bytes(&mdl, &vvd, &vtx).map_err(|e| ModelError::Parse(e.to_string()))?;

    let skins = sm.mdl().skins.len().max(1);
    let mut per_skin: Vec<Vec<(usize, Vec<String>)>> = Vec::new();
    for s in 0..skins {
        let o = GeometryOptions { skin: s, ..Default::default() };
        match sm.material_references(&o) {
            Ok(r) => per_skin.push(r.into_iter().map(|m| (m.index, m.path_candidates)).collect()),
            Err(_) => break,
        }
    }
    let textures = (0..sm.mdl().materials.len())
        .map(|i| (sm.mdl().materials[i].name.clone(), sm.mdl().material_path_candidates(i).unwrap_or_default()))
        .collect();
    let (meshes, tris) = extract_meshes!(&sm, &GeometryOptions::default(), &per_skin)?;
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

    #[test]
    fn seq0_helpers_detect_distinct_pose_and_reject_bad_bytes_conservatively() {
        let a = mesh(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], vec![0, 1, 2]);
        let same = mesh(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], vec![0, 1, 2]);
        let moved = mesh(vec![[0.0, 0.0, 12.0], [10.0, 0.0, 12.0], [0.0, 10.0, 12.0]], vec![0, 1, 2]);
        let nan = mesh(vec![[f32::NAN, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], vec![0, 1, 2]);
        assert!(meshes_identical(&[a], &[same]));
        assert!(!meshes_identical(&[moved], &[mesh(vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]], vec![0, 1, 2])]));
        assert!(!all_finite(&[nan]));
        assert!(matches!(load_seq0_bytes(b"NOT_MDL", b"", b""), Seq0Load::Unsupported(_)));
    }

    #[test]
    fn seq0_weights_require_in_bounds_finite_full_weights() {
        let make = |weightlistindex: i32, weights: &[f32]| {
            let seqs_start = STUDIOHDR_V48_SIZE;
            let mut buf = vec![0u8; seqs_start + MSTUDIOSEQDESC_SIZE];
            buf[seqs_start + SEQ_WEIGHTLISTINDEX_OFF..seqs_start + SEQ_WEIGHTLISTINDEX_OFF + 4]
                .copy_from_slice(&weightlistindex.to_le_bytes());
            for w in weights {
                buf.extend_from_slice(&w.to_le_bytes());
            }
            buf
        };
        let s = STUDIOHDR_V48_SIZE;
        let rel = MSTUDIOSEQDESC_SIZE as i32;

        let full1 = make(rel, &[1.0]);
        assert_eq!(check_seq0_weights(&full1, full1.len(), s, 1), Ok(()));
        let full2 = make(rel, &[1.0, 1.0]);
        assert_eq!(check_seq0_weights(&full2, full2.len(), s, 2), Ok(()));

        let frac = make(rel, &[1.0, 0.5]);
        assert_eq!(check_seq0_weights(&frac, frac.len(), s, 2), Err("non-full sequence weights"));

        let nan = make(rel, &[1.0, f32::NAN]);
        assert_eq!(check_seq0_weights(&nan, nan.len(), s, 2), Err("non-full sequence weights"));
        let inf = make(rel, &[f32::INFINITY]);
        assert_eq!(check_seq0_weights(&inf, inf.len(), s, 1), Err("non-full sequence weights"));

        let missing = make(0, &[1.0]);
        assert_eq!(check_seq0_weights(&missing, missing.len(), s, 1), Err("missing sequence weights"));
        let neg = make(-4, &[1.0]);
        assert_eq!(check_seq0_weights(&neg, neg.len(), s, 1), Err("invalid sequence weights"));

        let trunc = make(rel, &[1.0]);
        assert_eq!(check_seq0_weights(&trunc, trunc.len(), s, 2), Err("truncated sequence weights"));
        assert_eq!(check_seq0_weights(&full2, full2.len() - 4, s, 2), Err("truncated sequence weights"));
    }

    #[test]
    fn seq0_pose_params_allow_unused_declarations_and_reject_active_or_invalid() {
        fn put_i32(buf: &mut [u8], off: usize, v: i32) {
            buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
        let s = STUDIOHDR_V48_SIZE;
        let pose_off = s + MSTUDIOSEQDESC_SIZE;
        let make = |numpose: i32, params: [i32; 2]| {
            let pose_bytes = numpose.max(0) as usize * MSTUDIOPOSEPARAMDESC_SIZE;
            let mut buf = vec![0u8; pose_off + pose_bytes];
            put_i32(&mut buf, HDR_NUMLOCALPOSEPARAMETERS_OFF, numpose);
            if numpose > 0 {
                put_i32(&mut buf, HDR_LOCALPOSEPARAMINDEX_OFF, pose_off as i32);
            }
            put_i32(&mut buf, s + SEQ_GROUPSIZE0_OFF, 1);
            put_i32(&mut buf, s + SEQ_GROUPSIZE1_OFF, 1);
            put_i32(&mut buf, s + SEQ_PARAMINDEX0_OFF, params[0]);
            put_i32(&mut buf, s + SEQ_PARAMINDEX1_OFF, params[1]);
            buf
        };

        let none = make(0, [-1, -1]);
        assert_eq!(check_seq0_pose_params(&none, none.len(), s, s), Ok(()));
        let none_zero_params = make(0, [0, 0]);
        assert_eq!(check_seq0_pose_params(&none_zero_params, none_zero_params.len(), s, s), Ok(()));

        let declared_unused = make(2, [-1, -1]);
        assert_eq!(check_seq0_pose_params(&declared_unused, declared_unused.len(), s, s), Ok(()));

        for active in [[0, -1], [-1, 1], [0, 1], [-2, -1]] {
            let buf = make(2, active);
            assert_eq!(check_seq0_pose_params(&buf, buf.len(), s, s), Err("pose parameters"));
        }

        let mut cyclepose = make(2, [-1, -1]);
        put_i32(&mut cyclepose, s + SEQ_FLAGS_OFF, STUDIO_CYCLEPOSE);
        assert_eq!(check_seq0_pose_params(&cyclepose, cyclepose.len(), s, s), Err("pose parameters"));

        let mut multiblend = make(2, [-1, -1]);
        put_i32(&mut multiblend, s + SEQ_GROUPSIZE0_OFF, 2);
        assert_eq!(check_seq0_pose_params(&multiblend, multiblend.len(), s, s), Err("pose parameters"));

        let mut paramparent = make(2, [-1, -1]);
        put_i32(&mut paramparent, s + SEQ_PARAMPARENT_OFF, 1);
        assert_eq!(check_seq0_pose_params(&paramparent, paramparent.len(), s, s), Err("pose parameters"));

        let mut posekey = make(2, [-1, -1]);
        put_i32(&mut posekey, s + SEQ_POSEKEYINDEX_OFF, MSTUDIOSEQDESC_SIZE as i32);
        assert_eq!(check_seq0_pose_params(&posekey, posekey.len(), s, s), Err("pose parameters"));

        let neg = make(-1, [-1, -1]);
        assert_eq!(check_seq0_pose_params(&neg, neg.len(), s, s), Err("invalid pose parameter table"));

        let mut bad_idx = make(2, [-1, -1]);
        put_i32(&mut bad_idx, HDR_LOCALPOSEPARAMINDEX_OFF, (s - 4) as i32);
        assert_eq!(check_seq0_pose_params(&bad_idx, bad_idx.len(), s, s), Err("invalid pose parameter table"));

        assert_eq!(
            check_seq0_pose_params(&declared_unused, declared_unused.len() - 4, s, s),
            Err("invalid pose parameter table")
        );
    }
}