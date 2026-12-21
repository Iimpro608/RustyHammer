//! Loads a VMF and everything it references into CPU-side buffers in Bevy space.
//! Source is Z-up (x forward, y left); Bevy is Y-up: (x, y, z) -> (x, z, -y), units unchanged.
//! Assets are keyed by their content path, so later loads (a model placed from the catalogue) only
//! bring what is not on the GPU yet.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::math::{EulerRot, Mat3, Quat, Vec3};
use rayon::prelude::*;
use source_vmf::VmfFile;

use crate::brush;
use crate::doc::Doc;
use crate::material::{self, MatDesc};
use crate::model;
use crate::pick::Bvh;
use crate::texture::{self, TexData};
use crate::vfs::{Vfs, normalize};

pub fn to_bevy(p: [f64; 3]) -> [f32; 3] {
    [p[0] as f32, p[2] as f32, -p[1] as f32]
}
pub fn to_bevy32(p: [f32; 3]) -> [f32; 3] {
    [p[0], p[2], -p[1]]
}
pub fn to_source(v: Vec3) -> [f32; 3] {
    [v.x, -v.z, v.y]
}
pub fn src_basis() -> Mat3 {
    Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y)
}

/// Source `angles` (pitch yaw roll, degrees) as a rotation in Bevy space.
pub fn angles_to_quat(pitch: f32, yaw: f32, roll: f32) -> Quat {
    let m = Mat3::from_rotation_z(yaw.to_radians()) * Mat3::from_rotation_y(pitch.to_radians()) * Mat3::from_rotation_x(roll.to_radians());
    let c = src_basis();
    Quat::from_mat3(&(c * m * c.transpose())).normalize()
}

/// Inverse of [`angles_to_quat`]: Source pitch yaw roll in degrees.
pub fn quat_to_angles(q: Quat) -> [f32; 3] {
    let c = src_basis();
    let m = c.transpose() * Mat3::from_quat(q) * c;
    let m = Quat::from_mat3(&m);
    let (yaw, pitch, roll) = m.to_euler(EulerRot::ZYX);
    let w = |a: f32| {
        let d = a.to_degrees();
        let d = (d * 100.0).round() / 100.0;
        if d == -0.0 { 0.0 } else { d }
    };
    [w(pitch), w(yaw), w(roll)]
}

/// View direction in Bevy space for Source camera angles.
pub fn view_dir(pitch: f32, yaw: f32) -> Vec3 {
    let (p, y) = (pitch.to_radians(), yaw.to_radians());
    let f = [(p.cos() * y.cos()) as f64, (p.cos() * y.sin()) as f64, (-p.sin()) as f64];
    Vec3::from_array(to_bevy(f))
}

#[derive(Default, Clone)]
pub struct Progress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub lines: Vec<String>,
    pub finished: bool,
    pub failed: Option<String>,
    /// When each stage began, seconds from the first one.
    pub timings: Vec<(String, f32)>,
    pub t0: Option<std::time::Instant>,
}

pub type SharedProgress = Arc<Mutex<Progress>>;

fn set_stage(p: Option<&SharedProgress>, stage: &str, total: usize) {
    let Some(p) = p else { return };
    let mut g = p.lock().unwrap();
    g.stage = stage.to_string();
    g.done = 0;
    g.total = total;
    let t0 = *g.t0.get_or_insert_with(std::time::Instant::now);
    g.timings.push((stage.to_string(), t0.elapsed().as_secs_f32()));
    eprintln!("[wfedit] {stage}");
}
fn log(p: Option<&SharedProgress>, line: String) {
    let Some(p) = p else { return };
    eprintln!("[wfedit] {line}");
    p.lock().unwrap().lines.push(line);
}
fn tick(p: Option<&SharedProgress>, n: usize) {
    if let Some(p) = p {
        p.lock().unwrap().done += n;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Opaque,
    Mask(f32),
    Blend,
    Add,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TexRef {
    Checker,
    White,
    Path(String),
}

/// Relief and shine parameters resolved from a material's `.vmt`, preserved even when built with
/// relief off so switching relief on later only loads the needed normal/mask textures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReliefSpec {
    pub bump: Option<String>,
    pub envmap_mask: Option<String>,
    pub shine: f32,
    pub shine_mask: material::ShineMask,
}

impl ReliefSpec {
    pub fn has_any(&self) -> bool {
        self.bump.is_some() || self.shine > 0.0
    }
}

pub struct MatCpu {
    pub tex1: TexRef,
    pub tex2: Option<String>,
    pub tint: [f32; 4],
    pub mode: Mode,
    pub xf1: [f32; 6],
    pub xf2: [f32; 6],
    /// Drawn at its texture colour in game light (UnlitGeneric, sprites, sky, additive).
    pub unlit: bool,
    /// tex2 multiplies tex1 rather than blending by vertex alpha.
    pub multiply2: bool,
    /// `$nofog`: fog passes it by.
    pub nofog: bool,
    /// Texture key of the relief map (ends in [`LINEAR`]).
    pub bump: Option<String>,
    /// Texture key of the separate `$envmapmask` (ends in [`LINEAR`]).
    pub envmap_mask: Option<String>,
    /// Detail texture key (ends in [`LINEAR`]), scale and blend factor.
    pub detail: Option<(String, f32, f32)>,
    /// Reflection strength, 0 = matte.
    pub shine: f32,
    /// Where per-texel reflection masking is sampled from.
    pub shine_mask: material::ShineMask,
    /// Resolved relief/shine spec before the viewport relief toggle is applied.
    pub relief_spec: Option<ReliefSpec>,
    /// `$selfillum`: lit by itself.
    pub glow: bool,
    /// Picture widths a second along u and v and degrees a second about its middle; zero = still.
    pub motion: [f32; 3],
    /// An animated picture: frames stacked in its texture, and frames a second; [1, 0] = still.
    pub anim: [f32; 2],
    /// See-through glass ([`material::MatDesc::glass`]): drawn with a least opacity and a reflection.
    pub glass: bool,
    /// Texture key (ends in [`LINEAR`]) of the blend's `$blendmodulatetexture` and its `$blendmasktransform`.
    pub blendmod: Option<(String, [f32; 6])>,
}

/// Marks a texture key whose data is not colour: the same file is uploaded without the sRGB curve.
pub const LINEAR: &str = "\u{1}lin";
/// Marks a stock/addon normal-map key uploaded at reduced mip size (`GAME_BUMP_MAX_DIM`).
pub const SMALL: &str = "\u{1}sm";
/// Marks a texture key loaded with all its frames stacked (an animated own picture).
pub const STRIP: &str = "\u{1}strip";

/// Max mip side for stock/addon normal maps so big maps stay fast to load and light in VRAM; own materials keep full size.
const GAME_BUMP_MAX_DIM: u32 = 256;

/// The texture key of a material's picture: an animated one loads with its frames stacked.
fn base_key(d: &material::MatDesc) -> Option<String> {
    d.base.as_ref().map(|b| if d.anim_fps.is_some() { format!("{b}{STRIP}") } else { b.clone() })
}

fn bump_key(path: &str, own: bool) -> String {
    if own { format!("{path}{LINEAR}") } else { format!("{path}{SMALL}{LINEAR}") }
}

/// Texture key for linear data maps (normals, MRAO, masks): full resolution for own materials, capped for stock/addon.
pub(crate) fn data_key(path: &str, own: bool) -> String {
    bump_key(path, own)
}

/// The file a texture key reads.
pub fn tex_file(key: &str) -> &str {
    key.trim_end_matches(LINEAR).trim_end_matches(SMALL).trim_end_matches(STRIP)
}

pub struct MeshCpu {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub color: Option<Vec<[f32; 4]>>,
    pub idx: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub ok: bool,
    pub static_prop: bool,
    /// vbsp deletes it as prop_static: it has to be prop_physics.
    pub physics_only: bool,
    /// Preview state of the cached sequence-0 frame-0 pose when used in stationary override mode.
    pub pose_preview: model::PosePreview,
    pub skins: usize,
    /// Bevy-space bounds of the rest pose.
    pub min: Vec3,
    pub max: Vec3,
    /// How far above a surface the model is set down (`ground::rest_lift`).
    pub rest_lift: f32,
    pub tris: usize,
    /// Levels of detail in the VTX (1: the model has none).
    pub lods: usize,
    /// Share of the triangles in leaf-card sized loose pieces (model::card_share).
    pub card_share: f32,
    pub error: Option<String>,
    /// The texture table: the name as the MDL stores it, and the material the game finds for it (empty: none).
    pub textures: Vec<(String, String)>,
    /// Per part (in the order of `ModelEntry::parts`), its texture index in each skin family.
    pub part_tex: Vec<Vec<usize>>,
}

pub struct ModelEntry {
    /// One mesh per part with the material key for each skin.
    pub parts: Vec<(MeshCpu, Vec<String>)>,
    pub info: ModelInfo,
    pub bvh: Arc<Bvh>,
}

/// Bevy-space geometry, bounds and picking BVH for an alternate model pose (sequence 0, frame 0).
pub struct ModelPoseEntry {
    pub parts: Vec<MeshCpu>,
    pub min: Vec3,
    pub max: Vec3,
    pub rest_lift: f32,
    pub bvh: Arc<Bvh>,
}

pub enum ModelPoseBuild {
    Identical,
    Posed(ModelPoseEntry),
    Fallback,
}

/// Lazily builds Bevy-space sequence-0 frame-0 meshes, bounds and picking BVH for one model
/// without reloading materials or textures.
pub fn build_model_seq0(vfs: &Vfs, path: &str) -> ModelPoseBuild {
    match model::load_seq0(vfs, path) {
        model::Seq0Load::Identical => ModelPoseBuild::Identical,
        model::Seq0Load::Unsupported(_) => ModelPoseBuild::Fallback,
        model::Seq0Load::Posed(meshes) => {
            let mut parts = Vec::with_capacity(meshes.len());
            let mut lo = Vec3::splat(f32::MAX);
            let mut hi = Vec3::splat(f32::MIN);
            let mut tris = Vec::new();
            let mut up_face = f32::MAX;
            for sm in meshes {
                let pos: Vec<[f32; 3]> = sm.pos.iter().map(|p| to_bevy32(*p)).collect();
                let nrm: Vec<[f32; 3]> = sm.nrm.iter().map(|p| to_bevy32(*p)).collect();
                for v in &pos {
                    lo = lo.min(Vec3::from_array(*v));
                    hi = hi.max(Vec3::from_array(*v));
                }
                for t in sm.idx.chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(pos[t[k] as usize]));
                    let up = (0..3).filter_map(|k| nrm.get(t[k] as usize)).map(|n| n[1]).sum::<f32>() / 3.0;
                    if up > 0.5 {
                        up_face = up_face.min(a.y.max(b.y).max(c.y));
                    }
                    tris.push([a, b, c]);
                }
                parts.push(MeshCpu { pos, nrm, uv: sm.uv, color: None, idx: sm.idx });
            }
            if lo.x > hi.x {
                lo = Vec3::ZERO;
                hi = Vec3::ZERO;
            }
            let rest_lift = crate::ground::rest_lift(up_face - lo.y);
            ModelPoseBuild::Posed(ModelPoseEntry { parts, min: lo, max: hi, rest_lift, bvh: Arc::new(Bvh::new(tris)) })
        }
    }
}

pub const MISSING_MODEL_MAT: &str = "__missing_model";

#[derive(Default)]
pub struct AssetBatch {
    pub textures: Vec<(String, TexData)>,
    pub tex_sizes: HashMap<String, (u32, u32)>,
    /// Active VTF dimensions per material (including VTFs whose pixel format fell back to checker).
    pub mat_sizes: HashMap<String, (u32, u32)>,
    pub materials: Vec<(String, MatCpu)>,
    pub models: Vec<(String, ModelEntry)>,
    /// Value of `material_relief` this batch was built with (`None` for synthetic batches).
    pub built_relief: Option<bool>,
    /// `Lib::tex_gen()` captured before the worker read files (`None` for fresh/synchronous loads).
    pub tex_gen: Option<u64>,
}

#[derive(Default, Debug, Clone)]
pub struct Stats {
    pub vmf_parse_s: f32,
    pub vfs_s: f32,
    pub models_s: f32,
    pub materials_s: f32,
    pub textures_s: f32,
    pub brushes_s: f32,
    pub total_s: f32,
    pub vfs_files: usize,
    pub vfs_roots: usize,
    pub vfs_vpks: usize,
    pub missing_roots: Vec<String>,
    pub entities: usize,
    pub solids: usize,
    pub brush_faces: usize,
    pub disp_faces: usize,
    pub bad_disp: usize,
    pub skipped_tool_faces: usize,
    pub props: usize,
    pub props_by_class: BTreeMap<String, usize>,
    pub models_unique: usize,
    pub models_ok: usize,
    pub models_missing: Vec<String>,
    pub models_failed: Vec<String>,
    pub models_no_staticprop_as_static: Vec<String>,
    pub prop_tris: usize,
    pub materials_unique: usize,
    pub materials_missing: Vec<String>,
    pub textures_unique: usize,
    pub textures_ok: usize,
    pub textures_missing: Vec<String>,
    pub textures_unsupported: Vec<String>,
    pub texture_formats: BTreeMap<String, usize>,
    pub texture_bytes: usize,
    pub world_tris: usize,
}

/// Material, spatial cell in Source axes and displacement flag. Keep whole faces together:
/// actual mesh bounds, not the cell boundaries, decide whether a piece is visible.
pub type ChunkKey = (String, [i32; 3], bool);

fn render_cell(p: [f64; 3]) -> [i32; 3] {
    p.map(|v| (v / 2048.0).floor() as i32)
}

#[derive(Default, Clone)]
pub struct Acc {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub col: Vec<[f32; 4]>,
    pub idx: Vec<u32>,
    /// Displacements only: per vertex, the sum of its own triangles' normals, unscaled. A border vertex is
    /// lit by the sum over every square that shares it (`weld_disp_normals`); one square's fan alone breaks
    /// the shading along each border.
    pub fan: Vec<[f32; 3]>,
}

impl Acc {
    pub fn append(&mut self, a: &Acc) {
        let base = self.pos.len() as u32;
        self.pos.extend_from_slice(&a.pos);
        self.nrm.extend_from_slice(&a.nrm);
        self.uv.extend_from_slice(&a.uv);
        self.col.extend_from_slice(&a.col);
        self.fan.extend_from_slice(&a.fan);
        self.idx.extend(a.idx.iter().map(|i| i + base));
    }

    pub fn into_mesh(self, disp: bool) -> MeshCpu {
        MeshCpu { pos: self.pos, nrm: self.nrm, uv: self.uv, color: disp.then_some(self.col), idx: self.idx }
    }
}

/// What meshing a brush needs to know about materials.
#[derive(Clone, Default)]
pub struct BrushCtx {
    pub sizes: HashMap<String, (u32, u32)>,
    pub known: HashSet<String>,
    /// Translucent materials: drawn, but not ground for picking.
    pub blend: HashSet<String>,
}

#[derive(Default)]
pub struct MeshCount {
    pub faces: usize,
    pub disp: usize,
    pub bad_disp: usize,
    pub skipped: usize,
}

pub fn cell_of(p: [f64; 3]) -> (i32, i32) {
    ((p[0] / 4096.0).floor() as i32, (p[1] / 4096.0).floor() as i32)
}

/// The drawn faces of one solid, by chunk. Tool faces are left out; on a displacement brush only the
/// displaced side is drawn.
pub fn mesh_solid(solid: &source_vmf::prelude::Solid, ctx: &BrushCtx, out: &mut HashMap<ChunkKey, Acc>, n: &mut MeshCount) {
    let has_disp = solid.sides.iter().any(|s| s.dispinfo.is_some());
    let (faces, _) = brush::solid_faces(solid);
    for f in faces {
        let side = &solid.sides[f.side_index];
        let mname = normalize(&side.material);
        if has_disp && side.dispinfo.is_none() {
            continue;
        }
        if mname.starts_with("tools/") && !crate::layers::shown_tool(&mname) {
            n.skipped += 1;
            continue;
        }
        if !ctx.known.contains(mname.as_str()) {
            continue;
        }
        let (tw, th) = ctx.sizes.get(&mname).copied().unwrap_or((512, 512));
        let tw = tw.max(1) as f64;
        let th = th.max(1) as f64;
        let uvf = |p: [f64; 3]| {
            let t = brush::texel_uv(side, p);
            [(t[0] / tw) as f32, (t[1] / th) as f32]
        };
        let nb = to_bevy(f.normal);
        if let Some(info) = &side.dispinfo {
            let Some(d) = brush::build_disp(&f, info) else {
                n.bad_disp += 1;
                continue;
            };
            n.disp += 1;
            let c = render_cell(d.pos[d.pos.len() / 2]);
            let acc = out.entry((mname.clone(), c, true)).or_default();
            let base = acc.pos.len() as u32;
            let mut normals = vec![[0.0f64; 3]; d.pos.len()];
            for t in &d.tris {
                let nn = brush::tri_normal(d.pos[t[0] as usize], d.pos[t[1] as usize], d.pos[t[2] as usize]);
                for &k in t {
                    let a = &mut normals[k as usize];
                    a[0] += nn[0];
                    a[1] += nn[1];
                    a[2] += nn[2];
                }
            }
            for k in 0..d.pos.len() {
                acc.pos.push(to_bevy(d.pos[k]));
                acc.nrm.push(to_bevy(brush::normalize3(normals[k])));
                acc.fan.push(to_bevy(normals[k]));
                acc.uv.push(uvf(d.flat[k]));
                acc.col.push([1.0, 1.0, 1.0, d.alpha[k]]);
            }
            for t in &d.tris {
                acc.idx.extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
            }
        } else {
            n.faces += 1;
            let ctr = f.verts.iter().fold([0.0; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]);
            let k = f.verts.len() as f64;
            let c = render_cell(ctr.map(|v| v / k));
            let acc = out.entry((mname.clone(), c, false)).or_default();
            let base = acc.pos.len() as u32;
            for v in &f.verts {
                acc.pos.push(to_bevy(*v));
                acc.nrm.push(nb);
                acc.uv.push(uvf(*v));
            }
            for i in 1..f.verts.len() as u32 - 1 {
                acc.idx.extend_from_slice(&[base, base + i, base + i + 1]);
            }
        }
    }
}

/// Where displacement vertices of different squares meet (same point within 1/8 unit), each gets the normal of
/// all their triangles together, so the light runs on across the border. With `only`, just the points of those
/// meshes are rewritten (in every mesh that has them): the caller passes every square touching them.
pub fn weld_disp_normals(meshes: &mut [&mut Acc], only: Option<&[usize]>) {
    let q = |p: [f32; 3]| ((p[0] * 8.0).round() as i64, (p[1] * 8.0).round() as i64, (p[2] * 8.0).round() as i64);
    let rewrite: Vec<bool> = (0..meshes.len()).map(|i| only.is_none_or(|o| o.contains(&i))).collect();
    let mut wanted: HashMap<(i64, i64, i64), [f32; 3]> = HashMap::new();
    for (i, m) in meshes.iter().enumerate() {
        if !rewrite[i] {
            continue;
        }
        for p in &m.pos[..m.fan.len()] {
            wanted.entry(q(*p)).or_insert([0.0; 3]);
        }
    }
    let mut seen: HashMap<(i64, i64, i64), u32> = HashMap::new();
    for m in meshes.iter() {
        for (p, f) in m.pos.iter().zip(&m.fan) {
            if let Some(s) = wanted.get_mut(&q(*p)) {
                s[0] += f[0];
                s[1] += f[1];
                s[2] += f[2];
                *seen.entry(q(*p)).or_default() += 1;
            }
        }
    }
    for m in meshes.iter_mut() {
        for k in 0..m.fan.len() {
            let key = q(m.pos[k]);
            if seen.get(&key).copied().unwrap_or(0) < 2 {
                continue;
            }
            let Some(&s) = wanted.get(&key) else { continue };
            let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            if l > 1e-12 {
                m.nrm[k] = [s[0] / l, s[1] / l, s[2] / l];
            }
        }
    }
    // a finer square's point inside a coarser square's edge: the coarser one shades that edge by blending its two
    // end normals, so the point takes that blend
    let set: Vec<(usize, usize, [f32; 3])> = {
        let view: Vec<&Acc> = meshes.iter().map(|m| &**m).collect();
        disp_tjoins(&view)
            .into_iter()
            .filter(|j| rewrite[j.0] || rewrite[j.2])
            .map(|(mi, v, mj, a, b, t)| (mi, v, edge_normal(view[mj], a, b, t)))
            .collect()
    };
    for (mi, v, n) in set {
        meshes[mi].nrm[v] = n;
    }
}

/// The normal a mesh's edge a-b is shaded with at fraction `t`.
pub fn edge_normal(m: &Acc, a: usize, b: usize, t: f32) -> [f32; 3] {
    let (x, y) = (m.nrm[a], m.nrm[b]);
    let s = [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t, x[2] + (y[2] - x[2]) * t];
    let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt().max(1e-12);
    [s[0] / l, s[1] / l, s[2] / l]
}

/// Border points of one displacement mesh that lie inside a border edge of another (a finer square against a
/// coarser one), in Bevy space: (mesh, point, other mesh, edge start, edge end, fraction along the edge).
pub fn disp_tjoins(meshes: &[&Acc]) -> Vec<(usize, usize, usize, usize, usize, f32)> {
    const CELL: f32 = 64.0;
    let cell = |x: f32, z: f32| ((x / CELL).floor() as i64, (z / CELL).floor() as i64);
    let mut edges: Vec<(usize, usize, usize)> = Vec::new();
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut border: Vec<(usize, usize)> = Vec::new();
    for (mi, m) in meshes.iter().enumerate() {
        if m.fan.is_empty() {
            continue;
        }
        // a border edge belongs to one triangle only
        let mut count: HashMap<(u32, u32), u32> = HashMap::new();
        for t in m.idx.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut on = std::collections::BTreeSet::new();
        for ((a, b), c) in count {
            if c != 1 {
                continue;
            }
            on.insert(a as usize);
            on.insert(b as usize);
            let (pa, pb) = (m.pos[a as usize], m.pos[b as usize]);
            let (lo, hi) = (cell(pa[0].min(pb[0]), pa[2].min(pb[2])), cell(pa[0].max(pb[0]), pa[2].max(pb[2])));
            for x in lo.0..=hi.0 {
                for z in lo.1..=hi.1 {
                    grid.entry((x, z)).or_default().push(edges.len());
                }
            }
            edges.push((mi, a as usize, b as usize));
        }
        border.extend(on.into_iter().map(|v| (mi, v)));
    }
    let mut out = Vec::new();
    for (mi, v) in border {
        let p = meshes[mi].pos[v];
        let Some(list) = grid.get(&cell(p[0], p[2])) else { continue };
        for &k in list {
            let (mj, a, b) = edges[k];
            if mj == mi {
                continue;
            }
            let (pa, pb) = (meshes[mj].pos[a], meshes[mj].pos[b]);
            let d = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let l2 = d[0] * d[0] + d[2] * d[2];
            if l2 < 1e-6 {
                continue;
            }
            let t = ((p[0] - pa[0]) * d[0] + (p[2] - pa[2]) * d[2]) / l2;
            if t <= 1e-3 || t >= 1.0 - 1e-3 {
                continue;
            }
            // same spot across, and the same floor: a cliff foot under its top is far below
            let f = [pa[0] + d[0] * t, pa[1] + d[1] * t, pa[2] + d[2] * t];
            if (p[0] - f[0]).abs() <= 0.125 && (p[2] - f[2]).abs() <= 0.125 && (p[1] - f[1]).abs() <= 16.0 {
                out.push((mi, v, mj, a, b, t));
            }
        }
    }
    out
}

/// Shape of a brush for picking and the structure search: vertex box (Source units) and planes.
#[derive(Clone, Debug)]
pub struct SolidGeo {
    pub id: u64,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    /// Outward normal and distance of each side.
    pub planes: Vec<([f64; 3], f64)>,
    pub disp: bool,
    /// Every side a tool texture (clips, nodraw, skybox): not drawn, not pickable.
    pub tools: bool,
    /// A tool brush with the trigger texture: a zone, drawn see-through and picked like a block.
    pub trigger: bool,
    /// A tool brush with a clip texture: an invisible wall, drawn see-through and picked like a block.
    pub clip: bool,
    /// Some side is water: the brush belongs to the «Вода» layer, not «Блоки мира».
    pub water: bool,
}

pub fn solid_geo(s: &source_vmf::prelude::Solid) -> SolidGeo {
    let (faces, planes) = brush::solid_faces(s);
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for v in faces.iter().flat_map(|f| f.verts.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    if lo[0] > hi[0] {
        lo = [0.0; 3];
        hi = [0.0; 3];
    }
    SolidGeo {
        id: s.id,
        lo,
        hi,
        planes: planes.into_iter().flatten().map(|p| (p.n, p.d)).collect(),
        disp: s.sides.iter().any(|d| d.dispinfo.is_some()),
        tools: s.sides.iter().all(|d| normalize(&d.material).starts_with("tools/")),
        trigger: s.sides.iter().all(|d| normalize(&d.material).starts_with("tools/")) && s.sides.iter().any(|d| normalize(&d.material) == crate::mech::TRIGGER_MATERIAL),
        clip: s.sides.iter().all(|d| normalize(&d.material).starts_with("tools/")) && s.sides.iter().any(|d| matches!(normalize(&d.material).as_str(), crate::layers::CLIP_PLAYERS | crate::layers::CLIP_ALL | "tools/toolsnpcclip")),
        water: s.sides.iter().any(|d| crate::layers::of_world(&d.material) == crate::layers::Layer::Water),
    }
}

/// Brushes kept apart from the merged chunks so they can be edited: their faces by chunk.
pub struct BrushSet {
    pub ctx: BrushCtx,
    pub pieces: Vec<(u64, Vec<(ChunkKey, Acc)>)>,
    /// Picking triangles that never change: the displacements.
    pub static_tris: Vec<[Vec3; 3]>,
    /// Each brush with its comparison key and owner, worked out here rather than on the main thread.
    pub geo: Vec<(SolidGeo, crate::brushedit::SolidKey, crate::doc::SolidOwner)>,
}

pub struct Scene {
    pub doc: Doc,
    pub terrain: crate::terrain::Terrain,
    pub vfs: Arc<Vfs>,
    pub batch: AssetBatch,
    /// World-space draws: mesh and chunk key (material first).
    pub world: Vec<(MeshCpu, ChunkKey)>,
    pub world_bvh: Arc<Bvh>,
    /// Water surfaces only, so brushes can leave them out.
    pub water_bvh: Arc<Bvh>,
    pub spawn: Option<(Vec3, f32, f32)>,
    pub stats: Stats,
    /// Source-space box of every solid brush except displacements and tool-only ones, for the flat views.
    pub brush_boxes: Vec<([f32; 3], [f32; 3])>,
    pub brushes: BrushSet,
    /// Value of `settings::material_relief()` used while building this scene's materials.
    pub relief: bool,
}

pub struct LoadArgs {
    pub vmf: PathBuf,
    pub mount_cfg: PathBuf,
    pub gmod: PathBuf,
}

const SKIP_BRUSH_CLASSES: &[&str] =
    &["func_areaportal", "func_areaportalwindow", "func_viscluster", "func_occluder", "func_ladder", "func_clip_vphysics"];

/// Where the first view stands, best first: maps of other games and modes (DM, TTT, CS:S, TF2) often
/// have no info_player_start at all.
const SPAWN_CLASSES: &[&str] = &["info_player_start", "info_player_deathmatch", "info_player_terrorist", "info_player_counterterrorist", "info_player_teamspawn"];

pub const IDENT: [f32; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

pub fn is_prop_class(class: &str) -> bool {
    class.to_ascii_lowercase().starts_with("prop_")
}

/// Model path of a point entity that is drawn as a model.
pub fn prop_model(e: &crate::doc::Ent) -> Option<String> {
    if !is_prop_class(e.class()) {
        return None;
    }
    let m = e.get("model")?;
    m.to_ascii_lowercase().ends_with(".mdl").then(|| normalize(m))
}

pub fn open_vfs(mount_cfg: &Path, gmod: &Path) -> Vfs {
    let roots = crate::vfs::read_mount_cfg(mount_cfg);
    Vfs::new(&roots, gmod)
}

pub fn load(args: &LoadArgs, prog: SharedProgress, vfs: Option<Arc<Vfs>>) -> anyhow::Result<Scene> {
    let t0 = Instant::now();
    let p = Some(&prog);
    let mut st = Stats::default();

    set_stage(p, "Чтение VMF", 1);
    let t = Instant::now();
    let disk = crate::doc::stamp(&args.vmf);
    let text = std::fs::read_to_string(&args.vmf).map_err(|e| anyhow::anyhow!("{}: {e}", args.vmf.display()))?;
    let mut doc = Doc::from_text(args.vmf.clone(), text.clone()).map_err(|e| anyhow::anyhow!("VMF: {e}"))?;
    doc.disk = disk;
    let vmf = VmfFile::parse(&text).map_err(|e| anyhow::anyhow!("VMF: {e}"))?;
    st.vmf_parse_s = t.elapsed().as_secs_f32();
    st.entities = vmf.entities.len();
    log(p, format!("VMF: {} сущностей, {} блоков мира, {:.1} с", vmf.entities.len(), vmf.world.solids.len(), st.vmf_parse_s));

    let vfs = match vfs {
        Some(v) => v,
        None => {
            set_stage(p, "Индекс контента (mount.cfg + Garry's Mod)", 1);
            let t = Instant::now();
            let v = Arc::new(open_vfs(&args.mount_cfg, &args.gmod));
            st.vfs_s = t.elapsed().as_secs_f32();
            v
        }
    };
    st.vfs_files = vfs.file_count();
    st.vfs_roots = vfs.roots.len();
    st.vfs_vpks = vfs.vpk_paths.len();
    st.missing_roots = vfs.missing_roots.iter().map(|p| p.display().to_string()).collect();
    let gma = if vfs.gma_paths.is_empty() { String::new() } else { format!(", {} GMA", vfs.gma_paths.len()) };
    log(p, format!("Контент: {} корней, {} VPK{gma}, {} файлов, {:.1} с", st.vfs_roots, st.vfs_vpks, st.vfs_files, st.vfs_s));

    let mut solids: Vec<&source_vmf::prelude::Solid> = vmf.world.solids.iter().collect();
    for e in vmf.entities.iter() {
        let class = e.classname().unwrap_or("").to_ascii_lowercase();
        if let Some(ss) = &e.solids {
            // zones load as blocks too: drawn see-through and picked like the ones drawn here
            if !SKIP_BRUSH_CLASSES.contains(&class.as_str()) {
                solids.extend(ss.iter());
            }
        }
    }
    st.solids = solids.len();
    let geo: Vec<SolidGeo> = solids.par_iter().map(|s| solid_geo(s)).collect();
    let brush_boxes: Vec<([f32; 3], [f32; 3])> = geo
        .iter()
        .filter(|g| !g.disp && !g.tools && g.lo != g.hi)
        .map(|g| ([g.lo[0] as f32, g.lo[1] as f32, g.lo[2] as f32], [g.hi[0] as f32, g.hi[1] as f32, g.hi[2] as f32]))
        .collect();

    // rank in SPAWN_CLASSES, origin, angles
    let mut spawn: Option<(usize, [f32; 3], [f32; 3])> = None;
    let mut model_set: HashSet<String> = HashSet::new();
    let mut static_users: HashSet<String> = HashSet::new();
    let mut brush_mats: HashSet<String> = HashSet::new();
    for (_, e) in doc.points() {
        let class = e.class().to_ascii_lowercase();
        if let Some(m) = crate::decal::material(e) {
            brush_mats.insert(normalize(m));
        }
        if let Some(rank) = SPAWN_CLASSES.iter().position(|c| *c == class) {
            if spawn.is_none_or(|s| rank < s.0) {
                if let Some(o) = e.vec3("origin") {
                    spawn = Some((rank, o, e.vec3("angles").unwrap_or([0.0; 3])));
                }
            }
        }
        if let Some(m) = prop_model(e) {
            *st.props_by_class.entry(class.clone()).or_default() += 1;
            st.props += 1;
            if class == "prop_static" {
                static_users.insert(m.clone());
            }
            model_set.insert(m);
        }
    }
    let mut model_paths: Vec<String> = model_set.into_iter().collect();
    model_paths.sort();

    for s in &solids {
        for side in &s.sides {
            brush_mats.insert(normalize(&side.material));
        }
    }
    let mut brush_mats: Vec<String> = brush_mats.into_iter().collect();
    brush_mats.sort();

    let relief = crate::settings::material_relief();
    let batch = build_assets(&vfs, &model_paths, &brush_mats, &HashSet::new(), &HashSet::new(), relief, p, &mut st);
    for (path, m) in &batch.models {
        if m.info.ok && !m.info.static_prop && static_users.contains(path) {
            st.models_no_staticprop_as_static.push(path.clone());
        }
    }

    // brushes and displacements, merged per material and 4096-unit cell
    set_stage(p, "Блоки и дисплейсменты", solids.len());
    let t = Instant::now();
    let mat_size = |name: &str| -> (u32, u32) {
        batch
            .mat_sizes
            .get(name)
            .copied()
            .or_else(|| {
                batch.materials.iter().find(|(n, _)| n == name).and_then(|(_, m)| match &m.tex1 {
                    TexRef::Path(p) => batch.tex_sizes.get(p).copied(),
                    _ => None,
                })
            })
            .unwrap_or((512, 512))
    };
    let sizes: HashMap<String, (u32, u32)> = brush_mats.iter().map(|n| (n.clone(), mat_size(n))).collect();
    let known: HashSet<String> = batch.materials.iter().map(|(n, _)| n.clone()).collect();
    let blend: HashSet<String> = batch.materials.iter().filter(|(_, m)| m.mode == Mode::Blend).map(|(n, _)| n.clone()).collect();
    let ctx = BrushCtx { sizes, known, blend };
    type Key = ChunkKey;
    struct Partial {
        map: HashMap<Key, Acc>,
        pieces: Vec<(u64, Vec<(Key, Acc)>)>,
        n: MeshCount,
    }
    let partials: Vec<Partial> = solids
        .par_chunks(256)
        .map(|chunk| {
            let mut out = Partial { map: HashMap::new(), pieces: Vec::new(), n: MeshCount::default() };
            // terrain too: a brush edited later is taken out of its merged chunk, or the old surface stays drawn
            // over the new one (a lowered or repainted patch would not show)
            for solid in chunk {
                let mut own = HashMap::new();
                mesh_solid(solid, &ctx, &mut own, &mut out.n);
                let mut v: Vec<(Key, Acc)> = own.into_iter().collect();
                v.sort_by(|a, b| a.0.cmp(&b.0));
                out.pieces.push((solid.id, v));
            }
            tick(Some(&prog), chunk.len());
            out
        })
        .collect();

    let mut merged: HashMap<Key, Acc> = HashMap::new();
    let mut pieces = Vec::new();
    for p in partials {
        st.brush_faces += p.n.faces;
        st.disp_faces += p.n.disp;
        st.bad_disp += p.n.bad_disp;
        st.skipped_tool_faces += p.n.skipped;
        for (k, a) in p.map {
            merged.entry(k).or_default().append(&a);
        }
        pieces.extend(p.pieces);
    }
    {
        let mut disp: Vec<&mut Acc> = pieces.iter_mut().flat_map(|(_, v)| v.iter_mut().filter(|(k, _)| k.2).map(|(_, a)| a)).collect();
        weld_disp_normals(&mut disp, None);
    }
    for (_, v) in &pieces {
        for (k, a) in v {
            merged.entry(k.clone()).or_default().append(a);
        }
    }
    let mut world = Vec::new();
    let mut keys: Vec<Key> = merged.keys().cloned().collect();
    keys.sort();
    let mut world_tris = Vec::new();
    let mut water_tris = Vec::new();
    let mut static_tris = Vec::new();
    for k in keys {
        let a = merged.remove(&k).unwrap();
        st.world_tris += a.idx.len() / 3;
        let blend = batch.materials.iter().find(|(n, _)| *n == k.0).map(|(_, m)| m.mode == Mode::Blend).unwrap_or(false);
        // water and other see-through surfaces are not ground
        let water = crate::layers::of_world(&k.0) == crate::layers::Layer::Water;
        if water {
            for t in a.idx.chunks_exact(3) {
                water_tris.push([Vec3::from_array(a.pos[t[0] as usize]), Vec3::from_array(a.pos[t[1] as usize]), Vec3::from_array(a.pos[t[2] as usize])]);
            }
        }
        // zones and invisible walls are not ground: nothing is placed on them
        if !blend && crate::layers::of_world(&k.0) != crate::layers::Layer::Helpers {
            for t in a.idx.chunks_exact(3) {
                let tri = [Vec3::from_array(a.pos[t[0] as usize]), Vec3::from_array(a.pos[t[1] as usize]), Vec3::from_array(a.pos[t[2] as usize])];
                if k.2 {
                    static_tris.push(tri);
                }
                world_tris.push(tri);
            }
        }
        let disp = k.2;
        world.push((a.into_mesh(disp), k));
    }
    let world_bvh = Arc::new(Bvh::new(world_tris));
    let water_bvh = Arc::new(Bvh::new(water_tris));
    st.brushes_s = t.elapsed().as_secs_f32();
    log(p, format!("Блоки: {} граней, {} дисплейсментов, {} треугольников, {:.1} с", st.brush_faces, st.disp_faces, st.world_tris, st.brushes_s));

    let spawn = spawn.map(|(_, o, a)| (Vec3::from_array(to_bevy32([o[0], o[1], o[2] + 64.0])), a[0], a[1]));
    st.total_s = t0.elapsed().as_secs_f32();
    st.models_missing.sort();
    st.models_failed.sort();
    st.materials_missing.sort();
    st.textures_missing.sort();
    st.textures_unsupported.sort();
    log(p, format!("Готово за {:.1} с", st.total_s));
    let geo = geo
        .into_par_iter()
        .filter_map(|g| {
            let key = crate::brushedit::key(doc.solid(g.id)?);
            let owner = doc.solid_owner(g.id)?.clone();
            Some((g, key, owner))
        })
        .collect();
    let brushes = BrushSet { ctx, pieces, static_tris, geo };
    let terrain = crate::terrain::Terrain::build(&doc);
    Ok(Scene { doc, terrain, vfs, batch, world, world_bvh, water_bvh, spawn, stats: st, brush_boxes, brushes, relief })
}

/// Loads only linear relief/mask textures (`$bumpmap` and `$envmapmask`) in parallel using the same
/// size cap as [`build_assets`], stopping before reading or decoding remaining keys once `cancel` is set.
/// Returns `None` for missing or unreadable textures.
pub fn load_relief_textures_cancelable(
    vfs: &Vfs,
    keys: &[String],
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Vec<(String, Option<TexData>)> {
    use std::sync::atomic::Ordering;
    keys.par_iter()
        .filter_map(|p| {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return None;
            }
            let linear = p.ends_with(LINEAR);
            let small = p.trim_end_matches(LINEAR).ends_with(SMALL);
            let loaded = vfs.read(tex_file(p)).and_then(|b| {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    return None;
                }
                let r = if small { texture::load_max(&b, GAME_BUMP_MAX_DIM) } else { texture::load(&b) };
                r.ok().map(|t| texture::TexData { linear, ..t })
            });
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return None;
            }
            Some((p.clone(), loaded))
        })
        .collect()
}

/// Models, the materials they and `extra_mats` need, and those materials' textures, minus what is
/// already loaded (`have_mats`, `have_tex`).
pub fn build_assets(
    vfs: &Vfs,
    model_paths: &[String],
    extra_mats: &[String],
    have_mats: &HashSet<String>,
    have_tex: &HashSet<String>,
    relief: bool,
    prog: Option<&SharedProgress>,
    st: &mut Stats,
) -> AssetBatch {
    let mut out = AssetBatch { built_relief: Some(relief), ..Default::default() };
    st.models_unique += model_paths.len();
    set_stage(prog, "Модели", model_paths.len());
    let t = Instant::now();
    let loaded: Vec<(String, Result<model::ModelData, model::ModelError>)> = model_paths
        .par_iter()
        .map(|p| {
            let r = model::load(vfs, p);
            tick(prog, 1);
            (p.clone(), r)
        })
        .collect();
    st.models_s += t.elapsed().as_secs_f32();

    let mut mat_names: HashSet<String> = extra_mats.iter().cloned().collect();
    let mut choice: HashMap<Vec<String>, String> = HashMap::new();
    for (_, r) in &loaded {
        if let Ok(m) = r {
            for sm in &m.meshes {
                for cands in &sm.materials {
                    if choice.contains_key(cands) {
                        continue;
                    }
                    let pick = cands
                        .iter()
                        .find(|c| vfs.exists(&material::vmt_path(c)))
                        .cloned()
                        .unwrap_or_else(|| cands.first().cloned().unwrap_or_default());
                    let pick = normalize(&pick);
                    mat_names.insert(pick.clone());
                    choice.insert(cands.clone(), pick);
                }
            }
        }
    }
    let mut mat_names: Vec<String> = mat_names.into_iter().filter(|n| !have_mats.contains(n)).collect();
    mat_names.sort();
    set_stage(prog, "Материалы", mat_names.len());
    let t = Instant::now();
    let descs: Vec<(String, MatDesc, Option<ReliefSpec>, bool)> = mat_names
        .par_iter()
        .map(|n| {
            let own = material::is_own(vfs, n);
            let mut d = material::resolve(vfs, n);
            let spec = ReliefSpec {
                bump: d.bump.as_ref().map(|b| bump_key(b, own)),
                envmap_mask: d.envmap_mask.as_ref().map(|m| bump_key(m, own)),
                shine: d.shine,
                shine_mask: d.shine_mask,
            };
            let relief_spec = spec.has_any().then_some(spec);
            if !relief {
                d.bump = None;
                d.envmap_mask = None;
                d.shine = 0.0;
                d.shine_mask = material::ShineMask::None;
            }
            if !own {
                // Keep bump/envmapmask (capped at GAME_BUMP_MAX_DIM) and shine on stock/addon materials when relief is on;
                // drop detail, selfillum and animated/scrolling proxies so stock materials stay light and static.
                d.detail = None;
                d.selfillum = false;
                // a moving stock material (water, conveyors) would keep the view drawing every frame
                d.motion = None;
                d.anim_fps = None;
            }
            tick(prog, 1);
            (n.clone(), d, relief_spec, own)
        })
        .collect();
    st.materials_s += t.elapsed().as_secs_f32();
    st.materials_unique += descs.len();

    let mut tex_paths: HashSet<String> = HashSet::new();
    for (_, d, _, own) in &descs {
        // the game reads relief, envmap mask and detail without the sRGB curve: all are data, not colour
        let bump = d.bump.as_ref().map(|b| bump_key(b, *own));
        let envmap_mask = d.envmap_mask.as_ref().map(|m| bump_key(m, *own));
        let detail = d.detail.as_ref().map(|x| format!("{}{LINEAR}", x.0));
        let blendmod = d.blendmod.as_ref().map(|x| format!("{x}{LINEAR}"));
        let base = base_key(d);
        for b in [base.as_ref(), d.base2.as_ref(), bump.as_ref(), envmap_mask.as_ref(), detail.as_ref(), blendmod.as_ref()].into_iter().flatten() {
            if !have_tex.contains(b) {
                tex_paths.insert(b.clone());
            }
        }
    }
    let mut tex_paths: Vec<String> = tex_paths.into_iter().collect();
    tex_paths.sort();
    st.textures_unique += tex_paths.len();
    set_stage(prog, "Текстуры", tex_paths.len());
    let t = Instant::now();
    enum TexRes {
        Ok(TexData, u32),
        Missing,
        Bad(String),
    }
    let tex_loaded: Vec<(String, TexRes)> = tex_paths
        .par_iter()
        .map(|p| {
            let linear = p.ends_with(LINEAR);
            let small = p.trim_end_matches(LINEAR).ends_with(SMALL);
            let r = match vfs.read(tex_file(p)) {
                None => TexRes::Missing,
                Some(b) if p.ends_with(STRIP) && texture::frame_count(&b) > 1 => match texture::load_strip(&b) {
                    Some((t, n)) => TexRes::Ok(t, n),
                    None => TexRes::Bad("кадры анимации не читаются".into()),
                },
                Some(b) => {
                    let loaded = if small { texture::load_max(&b, GAME_BUMP_MAX_DIM) } else { texture::load(&b) };
                    match loaded {
                        Ok(t) => TexRes::Ok(texture::TexData { linear, ..t }, 1),
                        Err(texture::TexError::Unsupported(f)) => TexRes::Bad(format!("{f:?}")),
                        Err(texture::TexError::Parse(e)) => TexRes::Bad(e),
                    }
                }
            };
            tick(prog, 1);
            (p.clone(), r)
        })
        .collect();
    st.textures_s += t.elapsed().as_secs_f32();
    let mut tex_ok: HashSet<String> = have_tex.clone();
    let mut strip_frames: HashMap<String, u32> = HashMap::new();
    for (p, r) in tex_loaded {
        match r {
            TexRes::Ok(t, frames) => {
                *st.texture_formats.entry(format!("{:?}", t.src_format)).or_default() += 1;
                st.texture_bytes += t.data.len();
                st.textures_ok += 1;
                out.tex_sizes.insert(p.clone(), (t.src_width, t.src_height));
                if p.ends_with(STRIP) {
                    // faces map the picture by the file's size, whichever way the view loads it
                    out.tex_sizes.insert(tex_file(&p).to_string(), (t.src_width, t.src_height));
                    strip_frames.insert(p.clone(), frames);
                }
                tex_ok.insert(p.clone());
                out.textures.push((p, t));
            }
            TexRes::Missing => st.textures_missing.push(p),
            TexRes::Bad(e) => {
                if let Some(b) = vfs.read(tex_file(&p)) {
                    if let Some(sz) = texture::header_size(&b) {
                        out.tex_sizes.insert(p.clone(), sz);
                    }
                }
                st.textures_unsupported.push(format!("{p} ({e})"));
            }
        }
    }
    if prog.is_some() {
        log(prog, format!("Текстуры: {} из {} загружены, {:.1} с, {} МБ", st.textures_ok, st.textures_unique, st.textures_s, st.texture_bytes / 1_048_576));
    }

    for (name, d, relief_spec, own) in &descs {
        if !d.found {
            st.materials_missing.push(name.clone());
        }
        let mode = if d.additive {
            Mode::Add
        } else if let Some(r) = d.alphatest {
            Mode::Mask(r)
        } else if d.translucent {
            Mode::Blend
        } else {
            Mode::Opaque
        };
        let base = base_key(d);
        if let Some(sz) = base.as_ref().and_then(|b| out.tex_sizes.get(b).or_else(|| out.tex_sizes.get(tex_file(b))).copied()) {
            out.mat_sizes.insert(name.clone(), sz);
        }
        let tex1 = match &base {
            Some(b) if tex_ok.contains(b) => TexRef::Path(b.clone()),
            None if d.found => TexRef::White,
            _ => TexRef::Checker,
        };
        let tex2 = d.base2.clone().filter(|b| tex_ok.contains(b));
        let bump = d.bump.as_ref().map(|b| bump_key(b, *own)).filter(|b| tex_ok.contains(b));
        let envmap_mask = d.envmap_mask.as_ref().map(|m| bump_key(m, *own)).filter(|m| tex_ok.contains(m));
        let (shine, shine_mask) = match d.shine_mask {
            material::ShineMask::BumpAlpha if bump.is_none() => (0.0, material::ShineMask::None),
            material::ShineMask::EnvmapMask if envmap_mask.is_none() => (0.0, material::ShineMask::None),
            mask => (d.shine, mask),
        };
        let detail = d.detail.clone().map(|(p, s, f)| (format!("{p}{LINEAR}"), s, f)).filter(|x| tex_ok.contains(&x.0));
        let blendmod = d.blendmod.as_ref().map(|p| format!("{p}{LINEAR}")).filter(|k| tex2.is_some() && tex_ok.contains(k)).map(|k| (k, d.xfm.unwrap_or(IDENT)));
        out.materials.push((
            name.clone(),
            MatCpu {
                tex1,
                tex2,
                tint: [d.tint[0], d.tint[1], d.tint[2], d.alpha],
                mode,
                xf1: d.xf1.unwrap_or(IDENT),
                xf2: d.xf2.unwrap_or(IDENT),
                unlit: material::is_unlit(d),
                multiply2: d.multiply2,
                nofog: d.nofog,
                bump,
                envmap_mask,
                detail,
                shine,
                shine_mask,
                relief_spec: relief_spec.clone(),
                glow: d.selfillum,
                motion: d.motion.unwrap_or_default(),
                anim: match (&base, d.anim_fps) {
                    (Some(b), Some(fps)) => [strip_frames.get(b).copied().or_else(|| vfs.read(tex_file(b)).map(|x| texture::frame_count(&x))).unwrap_or(1) as f32, fps],
                    _ => [1.0, 0.0],
                },
                glass: d.glass,
                blendmod,
            },
        ));
    }

    set_stage(prog, "Сборка моделей", loaded.len());
    let built: Vec<(String, ModelEntry, Option<String>)> = loaded
        .into_par_iter()
        .map(|(path, r)| match r {
            Ok(m) => {
                let mut parts = Vec::new();
                let mut lo = Vec3::splat(f32::MAX);
                let mut hi = Vec3::splat(f32::MIN);
                let mut tris = Vec::new();
                // the lowest top of any face that looks up: a floor ornament or a rug has one at its very bottom
                let mut up_face = f32::MAX;
                let textures: Vec<(String, String)> = m.textures.iter().map(|(n, c)| (n.clone(), c.iter().find(|c| vfs.exists(&material::vmt_path(c))).map(|c| normalize(c)).unwrap_or_default())).collect();
                let part_tex: Vec<Vec<usize>> = m.meshes.iter().map(|sm| sm.tex.clone()).collect();
                for sm in m.meshes {
                    let mats: Vec<String> = sm.materials.iter().map(|c| choice.get(c).cloned().unwrap_or_default()).collect();
                    let pos: Vec<[f32; 3]> = sm.pos.iter().map(|p| to_bevy32(*p)).collect();
                    let nrm: Vec<[f32; 3]> = sm.nrm.iter().map(|p| to_bevy32(*p)).collect();
                    for v in &pos {
                        lo = lo.min(Vec3::from_array(*v));
                        hi = hi.max(Vec3::from_array(*v));
                    }
                    for t in sm.idx.chunks_exact(3) {
                        let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(pos[t[k] as usize]));
                        let up = (0..3).filter_map(|k| nrm.get(t[k] as usize)).map(|n| n[1]).sum::<f32>() / 3.0;
                        if up > 0.5 {
                            up_face = up_face.min(a.y.max(b.y).max(c.y));
                        }
                        tris.push([a, b, c]);
                    }
                    let mesh = MeshCpu { pos, nrm, uv: sm.uv, color: None, idx: sm.idx };
                    parts.push((mesh, mats));
                }
                if lo.x > hi.x {
                    lo = Vec3::ZERO;
                    hi = Vec3::ZERO;
                }
                let rest_lift = crate::ground::rest_lift(up_face - lo.y);
                let info = ModelInfo { ok: true, static_prop: m.static_prop, physics_only: m.physics_only, pose_preview: model::PosePreview::Pending, skins: m.skins, min: lo, max: hi, rest_lift, tris: m.tris, lods: m.lods, card_share: m.card_share, error: None, textures, part_tex };
                (path, ModelEntry { parts, info, bvh: Arc::new(Bvh::new(tris)) }, None)
            }
            Err(e) => {
                let msg = match e {
                    model::ModelError::Missing(what) => format!("нет файла {what}"),
                    model::ModelError::Parse(err) => err,
                };
                let cube = cube_mesh(24.0);
                let bvh = Arc::new(Bvh::from_indexed(&cube.pos, &cube.idx));
                let info = ModelInfo {
                    ok: false,
                    static_prop: true,
                    physics_only: false,
                    pose_preview: model::PosePreview::Pending,
                    skins: 1,
                    min: Vec3::new(-24.0, 0.0, -24.0),
                    max: Vec3::new(24.0, 48.0, 24.0),
                    tris: 12,
                    lods: 1,
                    card_share: 0.0,
                    rest_lift: 0.0,
                    error: Some(msg.clone()),
                    textures: vec![],
                    part_tex: vec![],
                };
                (path, ModelEntry { parts: vec![(cube, vec![MISSING_MODEL_MAT.to_string()])], info, bvh }, Some(msg))
            }
        })
        .collect();
    for (path, entry, err) in built {
        match err {
            None => {
                st.models_ok += 1;
                st.prop_tris += entry.info.tris;
            }
            Some(e) if e.starts_with("нет файла") => st.models_missing.push(format!("{path} ({e})")),
            Some(e) => st.models_failed.push(format!("{path}: {e}")),
        }
        out.models.push((path, entry));
    }
    out
}

pub fn checker() -> TexData {
    let n = 64usize;
    let mut data = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let on = ((x / 8) + (y / 8)) % 2 == 0;
            data.extend_from_slice(if on { &[255, 0, 255, 255] } else { &[20, 20, 20, 255] });
        }
    }
    TexData {
        width: n as u32,
        height: n as u32,
        src_width: n as u32,
        src_height: n as u32,
        format: texture::GpuFormat::Rgba8,
        mip_count: 1,
        data,
        src_format: source_vtf::ImageFormat::Rgba8888,
        linear: false,
    }
}

pub fn cube_mesh(h: f32) -> MeshCpu {
    let mut m = MeshCpu { pos: vec![], nrm: vec![], uv: vec![], color: None, idx: vec![] };
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    for (n, a, b) in faces {
        let base = m.pos.len() as u32;
        for (s, t) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = [(n[0] + a[0] * s + b[0] * t) * h, (n[1] + a[1] * s + b[1] * t) * h + h, (n[2] + a[2] * s + b[2] * t) * h];
            m.pos.push(p);
            m.nrm.push(n);
            m.uv.push([(s + 1.0) * 0.5, (t + 1.0) * 0.5]);
        }
        m.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

pub struct Paths {
    pub vmf: PathBuf,
    pub mount_cfg: PathBuf,
    pub gmod: PathBuf,
    pub python: PathBuf,
    /// The Hammer palette scripts the model catalogue is exported with.
    pub palette_tools: PathBuf,
    /// Prefix of the per-map state files (bookmarks, autosaves); changing it orphans what users have.
    pub map_name: String,
}

pub fn default_paths() -> Paths {
    let hb = PathBuf::from("C:/Users/user/Desktop/gmod-server/maps_src/widows_field/build_hammer");
    Paths {
        vmf: PathBuf::new(),
        mount_cfg: hb.join("hammer_game/cfg/mount.cfg"),
        gmod: PathBuf::from("C:/Program Files (x86)/Steam/steamapps/common/GarrysMod"),
        python: Some(PathBuf::from("C:/Users/user/AppData/Local/Microsoft/WindowsApps/python.exe")).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("python")),
        palette_tools: hb.join("tools"),
        map_name: "rp_widowsfield_a1".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_cells_separate_floors_and_negative_coordinates() {
        assert_eq!(render_cell([-0.01, 2048.0, -8192.0]), [-1, 1, -4]);
        assert_ne!(render_cell([16.0, 32.0, 70.0]), render_cell([16.0, 32.0, -8100.0]));
    }

    fn square(pos: Vec<[f32; 3]>, fan: Vec<[f32; 3]>) -> Acc {
        let nrm = fan.iter().map(|f| {
            let l = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
            [f[0] / l, f[1] / l, f[2] / l]
        }).collect();
        Acc { pos, nrm, fan, ..Default::default() }
    }

    #[test]
    fn a_shared_point_is_lit_by_both_squares() {
        // a ridge along the border: each square alone leans its border normal away from the other
        let mut a = square(vec![[0.0, 10.0, 0.0], [-64.0, 0.0, 0.0]], vec![[0.3, 1.0, 0.0], [0.3, 1.0, 0.0]]);
        let mut b = square(vec![[0.0, 10.0, 0.0], [64.0, 0.0, 0.0]], vec![[-0.3, 1.0, 0.0], [-0.3, 1.0, 0.0]]);
        let mut c = square(vec![[640.0, 0.0, 0.0]], vec![[0.5, 1.0, 0.0]]);
        weld_disp_normals(&mut [&mut a, &mut b, &mut c], None);
        assert_eq!(a.nrm[0], b.nrm[0]);
        assert!((a.nrm[0][1] - 1.0).abs() < 1e-6, "the two fans cancel sideways: {:?}", a.nrm[0]);
        // points no other square has keep their own normal
        assert!(a.nrm[1][0] > 0.2 && b.nrm[1][0] < -0.2 && c.nrm[0][0] > 0.4);
    }

    #[test]
    fn rewelding_one_square_reads_the_neighbours_own_fans() {
        let mut a = square(vec![[0.0, 0.0, 0.0]], vec![[1.0, 1.0, 0.0]]);
        let mut b = square(vec![[0.0, 0.0, 0.0]], vec![[-1.0, 1.0, 0.0]]);
        weld_disp_normals(&mut [&mut a, &mut b], None);
        // a changes; welding again from a alone gives the same as from scratch, not a drift toward the old value
        a.fan[0] = [3.0, 1.0, 0.0];
        weld_disp_normals(&mut [&mut a, &mut b], Some(&[0]));
        let want = brush::normalize3([2.0, 2.0, 0.0]);
        assert!((b.nrm[0][0] as f64 - want[0]).abs() < 1e-6 && a.nrm[0] == b.nrm[0], "{:?}", b.nrm[0]);
    }

    #[test]
    fn angles_round_trip() {
        for a in [[0.0, 0.0, 0.0], [0.0, 90.0, 0.0], [10.0, -135.0, 5.0], [-30.0, 270.0, 0.0], [45.0, 12.5, -80.0]] {
            let q = angles_to_quat(a[0], a[1], a[2]);
            let b = quat_to_angles(q);
            let q2 = angles_to_quat(b[0], b[1], b[2]);
            assert!(q.angle_between(q2) < 1e-3, "{a:?} -> {b:?}");
        }
        let b = quat_to_angles(angles_to_quat(0.0, 90.0, 0.0));
        assert!((b[1] - 90.0).abs() < 0.01 && b[0].abs() < 0.01 && b[2].abs() < 0.01, "{b:?}");
    }

    #[test]
    fn build_assets_uses_passed_relief_flag_not_global_setting() {
        let dir = std::env::temp_dir().join(format!("rh_scene_relief_arg_{}", std::process::id()));
        let mats = dir.join("materials/test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&mats).unwrap();
        let vtf = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]))).bytes;
        std::fs::write(mats.join("w.vtf"), &vtf).unwrap();
        std::fs::write(mats.join("w_n.vtf"), &vtf).unwrap();
        std::fs::write(mats.join("w.vmt"), "\"LightmappedGeneric\" { \"$basetexture\" \"test/w\" \"$bumpmap\" \"test/w_n\" \"$envmap\" \"env_cubemap\" }\n").unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);

        let prev = crate::settings::material_relief();
        // Global is true, explicit arg is false: no bump loaded, but relief_spec is recorded.
        crate::settings::set_material_relief(true);
        let mut st = Stats::default();
        let b_off = build_assets(&vfs, &[], &["test/w".into()], &HashSet::new(), &HashSet::new(), false, None, &mut st);
        assert_eq!(b_off.built_relief, Some(false));
        assert!(b_off.materials[0].1.bump.is_none());
        assert_eq!(b_off.materials[0].1.shine, 0.0);
        assert!(b_off.materials[0].1.relief_spec.as_ref().is_some_and(|s| s.bump.is_some() && s.shine > 0.5));
        assert!(!b_off.textures.iter().any(|(k, _)| k.ends_with(LINEAR)));

        // Global is false, explicit arg is true: bump is loaded.
        crate::settings::set_material_relief(false);
        let mut st2 = Stats::default();
        let b_on = build_assets(&vfs, &[], &["test/w".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st2);
        assert_eq!(b_on.built_relief, Some(true));
        assert!(b_on.materials[0].1.bump.is_some());
        assert!(b_on.materials[0].1.shine > 0.5);

        crate::settings::set_material_relief(prev);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
