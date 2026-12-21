//! GPU-side asset library: images, materials and models by content path, filled from [`AssetBatch`]es.
//! Models not on the map yet are loaded on demand when they are placed or previewed.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use crate::material::{Dx12MatDesc, Dx12Parallax, MaterialPreview};
use crate::pick::Bvh;
use crate::render::{self, WfMaterial, WfParams};
use crate::scene::{self, AssetBatch, MatCpu, Mode, ModelInfo, ReliefSpec, TexRef};
use crate::vfs::Vfs;

pub struct ModelPoseRt {
    pub parts: Vec<(Handle<Mesh>, Aabb)>,
    pub min: Vec3,
    pub max: Vec3,
    pub rest_lift: f32,
    pub bvh: Arc<Bvh>,
}

pub enum Seq0Cache {
    Identical,
    Ready(ModelPoseRt),
    Fallback,
}

pub struct ModelRt {
    pub parts: Vec<(Handle<Mesh>, Aabb, Vec<Handle<WfMaterial>>)>,
    pub info: ModelInfo,
    pub bvh: Arc<Bvh>,
    /// Lazily populated only when an entity spawns in stationary override mode (`ModelPose::Seq0`).
    pub seq0: Option<Seq0Cache>,
}

impl ModelRt {
    pub fn pose_rt(&self, pose: crate::model::ModelPose) -> Option<&ModelPoseRt> {
        match pose {
            crate::model::ModelPose::Rest => None,
            crate::model::ModelPose::Seq0 => match self.seq0.as_ref() {
                Some(Seq0Cache::Ready(p)) => Some(p),
                _ => None,
            },
        }
    }

    pub fn bounds_for(&self, pose: crate::model::ModelPose) -> (Vec3, Vec3) {
        match self.pose_rt(pose) {
            Some(p) => (p.min, p.max),
            None => (self.info.min, self.info.max),
        }
    }

    pub fn bvh_for(&self, pose: crate::model::ModelPose) -> &Arc<Bvh> {
        match self.pose_rt(pose) {
            Some(p) => &p.bvh,
            None => &self.bvh,
        }
    }

    pub fn mesh_part(&self, pose: crate::model::ModelPose, index: usize) -> Option<(Handle<Mesh>, Aabb)> {
        if let Some(p) = self.pose_rt(pose) {
            if let Some((m, aabb)) = p.parts.get(index) {
                return Some((m.clone(), *aabb));
            }
        }
        self.parts.get(index).map(|(m, aabb, _)| (m.clone(), *aabb))
    }
}

/// Max relief/mask images uploaded to `Assets<Image>` per frame when applying a background relief load.
const RELIEF_UPLOAD_BUDGET: usize = 8;
/// Max DX12 companion images uploaded to `Assets<Image>` per frame when switching to DX12 preview.
const PREVIEW_UPLOAD_BUDGET: usize = 8;

#[derive(Clone, Debug, PartialEq)]
struct Dx12Spec {
    base: String,
    base2: Option<String>,
    xf1: [f32; 6],
    xf2: [f32; 6],
    alphatest: Option<f32>,
    translucent: bool,
    nofog: bool,
    tint: [f32; 3],
    alpha: f32,
    bump: Option<String>,
    bump2: Option<String>,
    mrao: Option<String>,
    mrao2: Option<String>,
    parallax: Option<Dx12Parallax>,
    parallax_layers: [bool; 2],
}

impl Dx12Spec {
    fn from_desc(d: Dx12MatDesc, own: bool) -> Self {
        Self {
            base: d.base,
            base2: d.base2,
            xf1: d.xf1.unwrap_or(scene::IDENT),
            xf2: d.xf2.unwrap_or(scene::IDENT),
            alphatest: d.alphatest,
            translucent: d.translucent,
            nofog: d.nofog,
            tint: d.tint,
            alpha: d.alpha,
            bump: d.bump.map(|p| scene::data_key(&p, own)),
            bump2: d.bump2.map(|p| scene::data_key(&p, own)),
            mrao: d.mrao.map(|p| scene::data_key(&p, own)),
            mrao2: d.mrao2.map(|p| scene::data_key(&p, own)),
            parallax: d.parallax,
            parallax_layers: d.parallax_layers,
        }
    }

    fn required_keys(&self, with_relief: bool) -> Vec<&str> {
        let mut out = Vec::with_capacity(6);
        out.push(self.base.as_str());
        if let Some(p) = self.base2.as_deref() {
            out.push(p);
        }
        if let Some(p) = self.mrao.as_deref() {
            out.push(p);
        }
        if let Some(p) = self.mrao2.as_deref() {
            out.push(p);
        }
        if with_relief {
            if let Some(p) = self.bump.as_deref() {
                out.push(p);
            }
            if let Some(p) = self.bump2.as_deref() {
                out.push(p);
            }
        }
        out
    }

    fn all_keys(&self) -> impl Iterator<Item = &str> {
        [
            Some(self.base.as_str()),
            self.base2.as_deref(),
            self.bump.as_deref(),
            self.bump2.as_deref(),
            self.mrao.as_deref(),
            self.mrao2.as_deref(),
        ]
        .into_iter()
        .flatten()
    }
}

struct PreviewJobDone {
    specs: Vec<(String, Option<Dx12Spec>)>,
    textures: Vec<(String, Option<crate::texture::TexData>)>,
}

struct PreviewJob {
    rx: Mutex<mpsc::Receiver<PreviewJobDone>>,
    inspect_names: Vec<String>,
    tex_keys: Vec<String>,
    started_gen: u64,
    cancel: Arc<AtomicBool>,
}

struct PendingPreview {
    key: String,
    data: Option<crate::texture::TexData>,
    loose: bool,
    is_bump: bool,
    started_gen: u64,
}

struct ReliefJob {
    rx: Mutex<mpsc::Receiver<Vec<(String, Option<crate::texture::TexData>)>>>,
    keys: Vec<String>,
    loose_keys: HashSet<String>,
    started_gen: u64,
    cancel: Arc<AtomicBool>,
}

struct PendingRelief {
    key: String,
    data: Option<crate::texture::TexData>,
    loose: bool,
    started_gen: u64,
}

#[derive(Resource)]
pub struct Lib {
    pub vfs: Arc<Vfs>,
    pub tex: HashMap<String, Handle<Image>>,
    /// Content signature of each cached texture, so reopening a map replaces changed files and skips unchanged ones.
    tex_sig: HashMap<String, u64>,
    pub mats: HashMap<String, Handle<WfMaterial>>,
    pub models: HashMap<String, ModelRt>,
    pub checker: Handle<Image>,
    pub white: Handle<Image>,
    /// 1x1 linear neutral MRAO placeholder (metal=0, roughness=0.8, ao=1) for DX12 preview layers without MRAO.
    pub default_mrao: Handle<Image>,
    /// Plain colour materials for entity markers, by RGB.
    pub stats: scene::Stats,
    /// Textures and materials first loaded for catalogue thumbnails; [`Lib::drop_loose`] lets them go
    /// once nothing else holds them.
    loose_tex: HashSet<String>,
    loose_mats: HashSet<String>,
    /// Relief and shine metadata per loaded material, retained while relief is off so toggling back on
    /// only loads the needed normal/mask textures instead of re-parsing every VMT.
    relief_specs: HashMap<String, ReliefSpec>,
    /// Linear normal/envmap-mask texture keys that failed to load; skipped on subsequent toggles until invalidated.
    missing_relief_tex: HashSet<String>,
    /// Relief texture keys whose worker disconnected/panicked during this session; skipped until invalidated.
    failed_relief_tex: HashSet<String>,
    /// Monotonic invalidation counter bumped whenever texture files or materials are invalidated.
    inv_gen: u64,
    /// Normalized `.vtf` file path -> invalidation generation when it was last invalidated.
    file_inv_gen: HashMap<String, u64>,
    /// Canonical material name -> invalidation generation when it was last uploaded/reloaded.
    mat_inv_gen: HashMap<String, u64>,
    /// Background job loading normal/mask textures when relief is enabled.
    relief_job: Option<ReliefJob>,
    /// Decoded relief textures waiting for the per-frame upload budget.
    pending_relief: VecDeque<PendingRelief>,
    /// True while switching relief ON is still loading or uploading textures.
    relief_activating: bool,
    /// Value of `settings::material_relief()` last applied to loaded materials.
    pub relief_applied: bool,
    /// Cached DX12 preview lookup per loaded canonical material (`None` = ordinary only, no supported companion).
    dx12_specs: HashMap<String, Option<Dx12Spec>>,
    /// Saved canonical ordinary `WfMaterial` only for materials currently overridden by DX12 preview.
    ordinary_backup: HashMap<String, WfMaterial>,
    /// Preview texture keys that failed decode or worker execution; skipped until invalidated.
    failed_preview_tex: HashSet<String>,
    /// Canonical material names whose preview inspection worker disconnected; skipped until reloaded.
    failed_preview_mats: HashSet<String>,
    /// Background job inspecting uncached materials and decoding only needed DX12 companion textures.
    preview_job: Option<PreviewJob>,
    /// Decoded DX12 companion textures waiting for the per-frame upload budget.
    pending_preview: VecDeque<PendingPreview>,
    /// True while switching to DX12 preview (or refreshing DX12 materials) is in progress.
    preview_activating: bool,
    /// Editor material preview mode last settled on loaded materials.
    pub preview_applied: MaterialPreview,
    /// Value of `material_relief` last applied to active DX12 preview materials.
    preview_relief_applied: bool,
}

fn tex_sig(t: &crate::texture::TexData) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(t.width as u64);
    mix(t.height as u64);
    mix(t.format as u64);
    mix(t.mip_count as u64);
    mix(u64::from(t.linear));
    mix(t.data.len() as u64);
    let mut chunks = t.data.chunks_exact(8);
    for c in chunks.by_ref() {
        mix(u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]));
    }
    if !chunks.remainder().is_empty() {
        let mut tail = [0u8; 8];
        tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
        mix(u64::from_le_bytes(tail));
    }
    h
}

fn spec_from_mat(m: &MatCpu) -> Option<ReliefSpec> {
    if let Some(spec) = m.relief_spec.clone() {
        return spec.has_any().then_some(spec);
    }
    let spec = ReliefSpec {
        bump: m.bump.clone(),
        envmap_mask: m.envmap_mask.clone(),
        shine: m.shine,
        shine_mask: m.shine_mask,
    };
    spec.has_any().then_some(spec)
}

fn params(m: &MatCpu, textured: bool, two: bool) -> (WfParams, AlphaMode) {
    let (mode, cutoff) = match m.mode {
        Mode::Opaque => (AlphaMode::Opaque, 0.0),
        Mode::Mask(r) => (AlphaMode::Mask(r), r),
        // negative: the depth and shadow passes cut at this alpha, the colour pass blends
        Mode::Blend => (AlphaMode::Blend, -0.5),
        // Bevy blends Add as premultiplied alpha: the shader must zero alpha (wf.wgsl reads this mark)
        Mode::Add => (AlphaMode::Add, -2.0),
    };
    // VMT colours are gamma-space; the shader works in linear light
    let lin = |c: f32| c.max(0.0).powf(2.2);
    let p = WfParams {
        tint: Vec4::new(lin(m.tint[0]), lin(m.tint[1]), lin(m.tint[2]), m.tint[3]),
        xf1a: Vec4::new(m.xf1[0], m.xf1[1], m.xf1[2], 0.0),
        // w: $selfillum (wf.wgsl adds the picture itself, masked by its alpha)
        xf1b: Vec4::new(m.xf1[3], m.xf1[4], m.xf1[5], if m.glow { 1.0 } else { 0.0 }),
        // w: least opacity of see-through glass (0 = not glass); wf.wgsl adds its reflection too
        xf2a: Vec4::new(m.xf2[0], m.xf2[1], m.xf2[2], if m.glass && m.mode == Mode::Blend { crate::material::GLASS_MIN_ALPHA } else { 0.0 }),
        xf2b: Vec4::new(m.xf2[3], m.xf2[4], m.xf2[5], 0.0),
        // z: 1 blends the second texture by vertex alpha, 2 multiplies by it
        flags: Vec4::new(cutoff, if textured { 1.0 } else { 0.0 }, if two { if m.multiply2 { 2.0 } else { 1.0 } } else { 0.0 }, match (m.unlit, m.nofog) {
            (true, true) => 2.0,
            (true, false) => 1.0,
            (false, true) => -1.0,
            (false, false) => 0.0,
        }),
        extra: Vec4::new(if m.bump.is_some() { 1.0 } else { 0.0 }, m.detail.as_ref().map_or(0.0, |d| d.1), m.detail.as_ref().map_or(0.0, |d| d.2), m.shine),
        motion: Vec4::new(m.motion[0], m.motion[1], m.motion[2], 0.0),
        anim: Vec4::new(
            m.anim[0].max(1.0),
            m.anim[1],
            match m.shine_mask {
                crate::material::ShineMask::None => 0.0,
                crate::material::ShineMask::BumpAlpha => 1.0,
                crate::material::ShineMask::BaseAlpha => 2.0,
                crate::material::ShineMask::BaseAlphaInv => 3.0,
                crate::material::ShineMask::EnvmapMask => 4.0,
            },
            0.0,
        ),
        pbr: Vec4::ZERO,
        bma: Vec4::ZERO,
        bmb: Vec4::ZERO,
    };
    (p, mode)
}

fn wf_mat_same(a: &WfMaterial, b: &WfMaterial) -> bool {
    a.params == b.params
        && a.mode == b.mode
        && a.tex1.id() == b.tex1.id()
        && a.tex2.id() == b.tex2.id()
        && a.tex3.id() == b.tex3.id()
        && a.tex4.id() == b.tex4.id()
        && a.tex5.id() == b.tex5.id()
        && a.tex6.id() == b.tex6.id()
        && a.tex7.id() == b.tex7.id()
        && a.tex8.id() == b.tex8.id()
        && a.tex9.id() == b.tex9.id()
}

/// Key suffix of a model's copy of a material blocks may use too (see [`Lib::model_mat`]).
pub const MODEL_COPY: &str = "\u{1}model";

impl Lib {
    pub fn new(vfs: Arc<Vfs>, images: &mut Assets<Image>, _meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) -> Lib {
        let white = images.add({
            let mut i = Image::new(
                bevy::render::render_resource::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                vec![255, 255, 255, 255],
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            );
            i.sampler = render::sampler();
            i
        });
        let checker = images.add(render::make_image(scene::checker()));
        let default_mrao = images.add({
            let mut i = Image::new(
                bevy::render::render_resource::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                vec![0, 204, 255, 255],
                bevy::render::render_resource::TextureFormat::Rgba8Unorm,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            );
            i.sampler = render::sampler();
            i
        });
        let relief_on = crate::settings::material_relief();
        let mut lib = Lib {
            vfs,
            tex: HashMap::new(),
            tex_sig: HashMap::new(),
            mats: HashMap::new(),
            models: HashMap::new(),
            checker,
            white,
            default_mrao,
            stats: scene::Stats::default(),
            loose_tex: HashSet::new(),
            loose_mats: HashSet::new(),
            relief_specs: HashMap::new(),
            missing_relief_tex: HashSet::new(),
            failed_relief_tex: HashSet::new(),
            inv_gen: 0,
            file_inv_gen: HashMap::new(),
            mat_inv_gen: HashMap::new(),
            relief_job: None,
            pending_relief: VecDeque::new(),
            relief_activating: false,
            relief_applied: relief_on,
            dx12_specs: HashMap::new(),
            ordinary_backup: HashMap::new(),
            failed_preview_tex: HashSet::new(),
            failed_preview_mats: HashSet::new(),
            preview_job: None,
            pending_preview: VecDeque::new(),
            preview_activating: false,
            preview_applied: MaterialPreview::Ordinary,
            preview_relief_applied: relief_on,
        };
        let missing = MatCpu { tex1: TexRef::White, tex2: None, tint: [1.0, 0.0, 1.0, 1.0], mode: Mode::Opaque, xf1: scene::IDENT, xf2: scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, envmap_mask: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, relief_spec: None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0], blendmod: None, glass: false };
        let h = lib.make_mat(scene::MISSING_MODEL_MAT, &missing, mats);
        lib.mats.insert(scene::MISSING_MODEL_MAT.to_string(), h);
        lib
    }

    pub fn tex_gen(&self) -> u64 {
        self.inv_gen
    }

    /// True when either the canonical material or its per-vertex model copy is cached.
    pub fn has_material(&self, name: &str) -> bool {
        self.mats.contains_key(name) || self.mats.contains_key(&format!("{name}{MODEL_COPY}"))
    }

    pub fn relief_busy(&self) -> bool {
        self.relief_job.is_some() || !self.pending_relief.is_empty()
    }

    pub fn preview_busy(&self) -> bool {
        self.preview_job.is_some() || !self.pending_preview.is_empty()
    }

    /// Number of cached materials that resolved a supported DX12 preview companion.
    pub fn supported_dx12_count(&self) -> usize {
        self.dx12_specs.values().filter(|s| s.is_some()).count()
    }

    /// Number of cached materials currently rendered with an active DX12 preview override.
    pub fn active_dx12_count(&self) -> usize {
        self.ordinary_backup.len()
    }

    fn is_stale_since(&self, key: &str, started_gen: u64) -> bool {
        self.file_inv_gen.get(scene::tex_file(key)).is_some_and(|&g| g > started_gen)
    }

    fn is_mat_stale_since(&self, name: &str, started_gen: u64) -> bool {
        self.mat_inv_gen.get(name).is_some_and(|&g| g > started_gen)
    }

    fn tex_settled(&self, key: &str) -> bool {
        self.tex.contains_key(key)
            || self.missing_relief_tex.contains(key)
            || self.failed_relief_tex.contains(key)
    }

    fn preview_tex_settled(&self, key: &str) -> bool {
        self.tex.contains_key(key) || self.failed_preview_tex.contains(key)
    }

    fn dx12_spec_settled(&self, spec: &Dx12Spec, with_relief: bool) -> bool {
        spec.required_keys(with_relief).into_iter().all(|k| self.preview_tex_settled(k))
    }

    fn dx12_spec_failed(&self, spec: &Dx12Spec, with_relief: bool) -> bool {
        spec.required_keys(with_relief).into_iter().any(|k| self.failed_preview_tex.contains(k))
    }

    fn material_relief_ready(&self, spec: &ReliefSpec) -> bool {
        spec.bump.as_deref().is_none_or(|k| self.tex_settled(k))
            && spec.envmap_mask.as_deref().is_none_or(|k| self.tex_settled(k))
    }

    /// Drops cached textures and pending relief/preview data for the given `.vtf` paths and stamps them so
    /// in-flight background reads started before this call cannot reinstall stale pixels or missing markers.
    pub fn invalidate_tex_files<I, S>(&mut self, files: I)
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let set: HashSet<String> = files.into_iter().map(|s| crate::vfs::normalize(s.as_ref())).collect();
        if set.is_empty() {
            return;
        }
        self.inv_gen = self.inv_gen.wrapping_add(1);
        let stamp = self.inv_gen;
        for f in &set {
            self.file_inv_gen.insert(f.clone(), stamp);
        }
        let hit = |k: &str| set.contains(scene::tex_file(k));
        self.tex.retain(|k, _| !hit(k));
        self.tex_sig.retain(|k, _| !hit(k));
        self.loose_tex.retain(|k| !hit(k));
        self.missing_relief_tex.retain(|k| !hit(k));
        self.failed_relief_tex.retain(|k| !hit(k));
        self.pending_relief.retain(|item| !hit(&item.key));
        self.failed_preview_tex.retain(|k| !hit(k));
        self.pending_preview.retain(|item| !hit(&item.key));
    }

    fn prune_relief_markers(&mut self) {
        if !self.missing_relief_tex.is_empty() || !self.failed_relief_tex.is_empty() {
            let live: HashSet<&str> = self
                .relief_specs
                .values()
                .flat_map(|s| s.bump.as_deref().into_iter().chain(s.envmap_mask.as_deref()))
                .collect();
            self.missing_relief_tex.retain(|k| live.contains(k.as_str()));
            self.failed_relief_tex.retain(|k| live.contains(k.as_str()));
        }
        if !self.failed_preview_tex.is_empty() {
            let live_dx12: HashSet<&str> = self
                .dx12_specs
                .values()
                .flatten()
                .flat_map(Dx12Spec::all_keys)
                .collect();
            self.failed_preview_tex.retain(|k| live_dx12.contains(k.as_str()));
        }
    }

    fn install_tex(&mut self, p: String, t: crate::texture::TexData, sig: u64, loose: bool, images: &mut Assets<Image>) {
        self.missing_relief_tex.remove(&p);
        self.failed_relief_tex.remove(&p);
        self.failed_preview_tex.remove(&p);
        if let Some(h) = self.tex.get(&p).cloned() {
            if self.tex_sig.get(&p) != Some(&sig) {
                if let Some(mut dst) = images.get_mut(&h) {
                    *dst = render::make_image(t);
                } else {
                    let h = images.add(render::make_image(t));
                    self.tex.insert(p.clone(), h);
                }
                self.tex_sig.insert(p.clone(), sig);
            }
            if !loose {
                self.loose_tex.remove(&p);
            }
        } else {
            let h = images.add(render::make_image(t));
            self.tex.insert(p.clone(), h);
            self.tex_sig.insert(p.clone(), sig);
            if loose {
                self.loose_tex.insert(p);
            }
        }
    }

    fn cancel_relief_job(&mut self) {
        if let Some(job) = self.relief_job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.pending_relief.clear();
    }

    fn cancel_preview_job(&mut self) {
        if let Some(job) = self.preview_job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
        self.pending_preview.clear();
    }

    fn relief_fields(&self, spec: Option<&ReliefSpec>, apply: bool) -> (Handle<Image>, Handle<Image>, f32, f32, f32) {
        let Some(s) = spec.filter(|_| apply) else {
            return (self.white.clone(), self.white.clone(), 0.0, 0.0, 0.0);
        };
        let tex3 = s.bump.as_ref().and_then(|p| self.tex.get(p).cloned());
        let tex5 = s.envmap_mask.as_ref().and_then(|p| self.tex.get(p).cloned());
        let has_bump = tex3.is_some();
        let has_mask = tex5.is_some();
        let extra_x = if has_bump { 1.0 } else { 0.0 };
        let (extra_w, anim_z) = match s.shine_mask {
            crate::material::ShineMask::None => (s.shine, 0.0),
            crate::material::ShineMask::BumpAlpha if has_bump => (s.shine, 1.0),
            crate::material::ShineMask::BumpAlpha => (0.0, 0.0),
            crate::material::ShineMask::BaseAlpha => (s.shine, 2.0),
            crate::material::ShineMask::BaseAlphaInv => (s.shine, 3.0),
            crate::material::ShineMask::EnvmapMask if has_mask => (s.shine, 4.0),
            crate::material::ShineMask::EnvmapMask => (0.0, 0.0),
        };
        (
            tex3.unwrap_or_else(|| self.white.clone()),
            tex5.unwrap_or_else(|| self.white.clone()),
            extra_x,
            extra_w,
            anim_z,
        )
    }

    fn build_wf_mat(&self, name: &str, m: &MatCpu, apply_relief: bool) -> WfMaterial {
        let (tex1, textured) = match &m.tex1 {
            TexRef::Path(p) => (self.tex.get(p).cloned().unwrap_or_else(|| self.checker.clone()), true),
            TexRef::Checker => (self.checker.clone(), true),
            TexRef::White => (self.white.clone(), false),
        };
        let tex2 = m.tex2.as_ref().and_then(|p| self.tex.get(p).cloned());
        let (mut p, mode) = params(m, textured, tex2.is_some());
        // models are lit per vertex in the game, with no lightmap: wf.wgsl reads this mark (xf1a.w)
        if name == scene::MISSING_MODEL_MAT || name.starts_with("models/") {
            p.xf1a.w = 1.0;
        }
        let fallback_spec = if self.relief_specs.contains_key(name) { None } else { spec_from_mat(m) };
        let spec = self.relief_specs.get(name).or(fallback_spec.as_ref());
        let ready = apply_relief && spec.is_none_or(|s| self.material_relief_ready(s));
        let (tex3, tex5, extra_x, extra_w, anim_z) = self.relief_fields(spec, ready);
        p.extra.x = extra_x;
        p.extra.w = extra_w;
        p.anim.z = anim_z;
        let tex4 = m.detail.as_ref().and_then(|d| self.tex.get(&d.0).cloned());
        if tex4.is_none() {
            p.extra.y = 0.0;
        }
        let tex9 = m.blendmod.as_ref().filter(|_| tex2.is_some()).and_then(|(k, xf)| Some((self.tex.get(k).cloned()?, xf)));
        if let Some((_, xf)) = &tex9 {
            p.bma = Vec4::new(xf[0], xf[1], xf[2], 1.0);
            p.bmb = Vec4::new(xf[3], xf[4], xf[5], 0.0);
        }
        WfMaterial {
            params: p,
            tex1,
            tex2: tex2.unwrap_or_else(|| self.white.clone()),
            lit: crate::lit::BUFFER,
            lightmap: crate::lit::ATLAS,
            dim: crate::cordon::DIM,
            tex3,
            tex4: tex4.unwrap_or_else(|| self.white.clone()),
            tex5,
            tex6: self.white.clone(),
            tex7: self.white.clone(),
            tex8: self.white.clone(),
            tex9: tex9.map_or_else(|| self.white.clone(), |t| t.0),
            mode,
        }
    }

    fn build_dx12_wf_mat(&self, name: &str, spec: &Dx12Spec, apply_relief: bool) -> Option<WfMaterial> {
        let tex1 = self.tex.get(&spec.base)?.clone();
        let tex2 = match &spec.base2 {
            Some(p) => Some(self.tex.get(p)?.clone()),
            None => None,
        };
        let mrao1 = match &spec.mrao {
            Some(p) => self.tex.get(p)?.clone(),
            None => self.default_mrao.clone(),
        };
        let mrao2 = match &spec.mrao2 {
            Some(p) => self.tex.get(p)?.clone(),
            None => self.default_mrao.clone(),
        };
        let (tex3, has_bump1, tex7, has_bump2) = if apply_relief {
            let b1 = match &spec.bump {
                Some(p) => Some(self.tex.get(p)?.clone()),
                None => None,
            };
            let b2 = match &spec.bump2 {
                Some(p) => Some(self.tex.get(p)?.clone()),
                None => None,
            };
            (
                b1.clone().unwrap_or_else(|| self.white.clone()),
                b1.is_some(),
                b2.clone().unwrap_or_else(|| self.white.clone()),
                b2.is_some(),
            )
        } else {
            (self.white.clone(), false, self.white.clone(), false)
        };
        let (mode, cutoff) = if let Some(r) = spec.alphatest {
            (AlphaMode::Mask(r), r)
        } else if spec.translucent {
            (AlphaMode::Blend, -0.5)
        } else {
            (AlphaMode::Opaque, 0.0)
        };
        let lin = |c: f32| c.max(0.0).powf(2.2);
        let is_model = name == scene::MISSING_MODEL_MAT || name.starts_with("models/");
        let height1 = spec.parallax_layers[0] && has_bump1;
        let height2 = spec.parallax_layers[1] && has_bump2 && tex2.is_some();
        let parallax = (apply_relief
            && (height1 || height2)
            && spec.alphatest.is_none()
            && !spec.translucent
            && spec.alpha >= 1.0)
            .then_some(spec.parallax)
            .flatten();
        let (parallax_depth, parallax_center, height_mask) = match parallax {
            Some(px) => (px.depth, px.center, f32::from(u8::from(height1) | u8::from(height2) << 1)),
            None => (0.0, 0.0, 0.0),
        };
        let p = WfParams {
            tint: Vec4::new(lin(spec.tint[0]), lin(spec.tint[1]), lin(spec.tint[2]), spec.alpha),
            xf1a: Vec4::new(spec.xf1[0], spec.xf1[1], spec.xf1[2], if is_model { 1.0 } else { 0.0 }),
            xf1b: Vec4::new(spec.xf1[3], spec.xf1[4], spec.xf1[5], 0.0),
            xf2a: Vec4::new(spec.xf2[0], spec.xf2[1], spec.xf2[2], 0.0),
            xf2b: Vec4::new(spec.xf2[3], spec.xf2[4], spec.xf2[5], 0.0),
            flags: Vec4::new(cutoff, 1.0, if tex2.is_some() { 1.0 } else { 0.0 }, if spec.nofog { -1.0 } else { 0.0 }),
            extra: Vec4::new(if has_bump1 { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0),
            motion: Vec4::new(0.0, 0.0, 0.0, height_mask),
            anim: Vec4::new(1.0, 0.0, 0.0, parallax_center),
            pbr: Vec4::new(1.0, if apply_relief { 1.0 } else { 0.0 }, if has_bump2 { 1.0 } else { 0.0 }, parallax_depth),
            // PBR_Brush has no blend modulation: the game blends its two layers smoothly
            bma: Vec4::ZERO,
            bmb: Vec4::ZERO,
        };
        Some(WfMaterial {
            params: p,
            tex1,
            tex2: tex2.unwrap_or_else(|| self.white.clone()),
            lit: crate::lit::BUFFER,
            lightmap: crate::lit::ATLAS,
            dim: crate::cordon::DIM,
            tex3,
            tex4: self.white.clone(),
            tex5: self.white.clone(),
            tex6: mrao1,
            tex7,
            tex8: mrao2,
            tex9: self.white.clone(),
            mode,
        })
    }

    fn make_mat(&self, name: &str, m: &MatCpu, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        mats.add(self.build_wf_mat(name, m, self.relief_applied))
    }

    /// A model part's material, marked as lit per vertex. A model may use a material outside `models/`, maybe
    /// one blocks use too: it gets a marked copy of its own.
    pub fn model_mat(&mut self, name: &str, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        if name.starts_with("models/") {
            return self.mats.get(name).cloned().unwrap_or_else(|| self.mats[scene::MISSING_MODEL_MAT].clone());
        }
        let key = format!("{name}{MODEL_COPY}");
        if let Some(c) = self.mats.get(&key) {
            return c.clone();
        }
        let Some(h) = self.mats.get(name).cloned() else { return self.mats[scene::MISSING_MODEL_MAT].clone() };
        let Some(mut m) = mats.get(&h).cloned() else { return h };
        m.params.xf1a.w = 1.0;
        let c = mats.add(m);
        if self.loose_mats.contains(name) {
            self.loose_mats.insert(key.clone());
        }
        self.mats.insert(key, c.clone());
        c
    }

    pub fn have_mats(&self) -> HashSet<String> {
        self.mats.keys().cloned().collect()
    }

    pub fn have_tex(&self) -> HashSet<String> {
        self.tex.keys().cloned().collect()
    }

    /// [`Lib::upload`] for thumbnails: what it adds is let go again by [`Lib::drop_loose`].
    pub fn upload_loose(&mut self, batch: AssetBatch, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        self.upload_inner(batch, true, images, meshes, mats);
    }

    /// Thumbnail-only materials, then textures, that no model, mesh or material holds any more. Paging
    /// through the whole catalogue otherwise keeps every texture it ever drew (over 1 GB of video memory).
    /// A material lets its textures go a frame after it is dropped, so they leave on a later call.
    pub fn drop_loose(&mut self) -> (usize, usize) {
        fn alone<A: Asset>(h: &Handle<A>) -> bool {
            matches!(h, Handle::Strong(a) if Arc::strong_count(a) == 1)
        }
        let mats: Vec<String> = self.loose_mats.iter().filter(|n| self.mats.get(*n).is_none_or(alone)).cloned().collect();
        for n in &mats {
            self.mats.remove(n);
            self.loose_mats.remove(n);
            let base = n.strip_suffix(MODEL_COPY).unwrap_or(n);
            let copy_key = format!("{base}{MODEL_COPY}");
            if !self.mats.contains_key(base) && !self.mats.contains_key(&copy_key) {
                self.relief_specs.remove(base);
                self.dx12_specs.remove(base);
                self.ordinary_backup.remove(base);
                self.failed_preview_mats.remove(base);
            }
        }
        if !mats.is_empty() {
            self.prune_relief_markers();
        }
        let tex: Vec<String> = self.loose_tex.iter().filter(|p| self.tex.get(*p).is_none_or(alone)).cloned().collect();
        for p in &tex {
            self.tex.remove(p);
            self.tex_sig.remove(p);
            self.loose_tex.remove(p);
        }
        (mats.len(), tex.len())
    }

    pub fn upload(&mut self, batch: AssetBatch, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        self.upload_inner(batch, false, images, meshes, mats);
    }

    fn upload_inner(&mut self, batch: AssetBatch, loose: bool, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        let started_gen = batch.tex_gen;
        let want_relief = self.relief_applied || self.relief_activating;
        let want_dx12 = self.preview_applied == MaterialPreview::Dx12 || self.preview_activating;
        let mut stale_seen = false;
        let mut arriving_specs: Vec<String> = Vec::new();
        let mut mat_touched = false;
        for (name, m) in &batch.materials {
            if loose && self.mats.contains_key(name) {
                continue;
            }
            if !mat_touched {
                self.inv_gen = self.inv_gen.wrapping_add(1);
                mat_touched = true;
            }
            self.mat_inv_gen.insert(name.clone(), self.inv_gen);
            self.dx12_specs.remove(name);
            self.ordinary_backup.remove(name);
            self.failed_preview_mats.remove(name);
            match spec_from_mat(m) {
                Some(spec) => {
                    self.relief_specs.insert(name.clone(), spec);
                    arriving_specs.push(name.clone());
                }
                None => {
                    self.relief_specs.remove(name);
                }
            }
            // A batch built with relief ON already tried every spec key in the VFS; any key cleared on
            // `m` is missing/unreadable unless that file was invalidated after the batch started.
            if batch.built_relief == Some(true) {
                if let Some(spec) = &m.relief_spec {
                    if let Some(k) = &spec.bump {
                        if m.bump.is_none() && !self.tex.contains_key(k) {
                            if started_gen.is_some_and(|g| self.is_stale_since(k, g)) {
                                stale_seen = true;
                            } else {
                                self.missing_relief_tex.insert(k.clone());
                            }
                        }
                    }
                    if let Some(k) = &spec.envmap_mask {
                        if m.envmap_mask.is_none() && !self.tex.contains_key(k) {
                            if started_gen.is_some_and(|g| self.is_stale_since(k, g)) {
                                stale_seen = true;
                            } else {
                                self.missing_relief_tex.insert(k.clone());
                            }
                        }
                    }
                }
            }
        }

        // Drop relief-only textures from a late batch built while relief was ON if relief is OFF now.
        let skip_tex: HashSet<String> = if !want_relief {
            let mut non_relief: HashSet<&str> = HashSet::new();
            let mut relief_only: HashSet<&str> = HashSet::new();
            for (_, m) in &batch.materials {
                if let TexRef::Path(p) = &m.tex1 {
                    non_relief.insert(p.as_str());
                }
                if let Some(p) = &m.tex2 {
                    non_relief.insert(p.as_str());
                }
                if let Some(d) = &m.detail {
                    non_relief.insert(d.0.as_str());
                }
                for k in m
                    .bump
                    .as_deref()
                    .into_iter()
                    .chain(m.envmap_mask.as_deref())
                    .chain(m.relief_spec.as_ref().and_then(|s| s.bump.as_deref()))
                    .chain(m.relief_spec.as_ref().and_then(|s| s.envmap_mask.as_deref()))
                {
                    relief_only.insert(k);
                }
            }
            relief_only.into_iter().filter(|k| !non_relief.contains(k)).map(str::to_string).collect()
        } else {
            HashSet::new()
        };

        for (p, t) in batch.textures {
            if skip_tex.contains(&p) {
                continue;
            }
            if started_gen.is_some_and(|g| self.is_stale_since(&p, g)) {
                stale_seen = true;
                continue;
            }
            let sig = tex_sig(&t);
            self.install_tex(p, t, sig, loose, images);
        }

        for (name, m) in &batch.materials {
            if loose && self.mats.contains_key(name) {
                continue;
            }
            let wf = self.build_wf_mat(name, m, want_relief);
            let copy_key = format!("{name}{MODEL_COPY}");
            if !loose {
                self.loose_mats.remove(name);
                self.loose_mats.remove(&copy_key);
                if let TexRef::Path(p) = &m.tex1 {
                    self.loose_tex.remove(p);
                }
                if let Some(p) = &m.tex2 {
                    self.loose_tex.remove(p);
                }
                if let Some(d) = &m.detail {
                    self.loose_tex.remove(&d.0);
                }
                if let Some(spec) = self.relief_specs.get(name) {
                    if let Some(p) = &spec.bump {
                        self.loose_tex.remove(p);
                    }
                    if let Some(p) = &spec.envmap_mask {
                        self.loose_tex.remove(p);
                    }
                }
            }
            // Update the model copy whenever it exists, even if loose eviction already removed the canonical entry.
            let copy_h = self.mats.get(&copy_key).cloned().filter(|_| !loose || self.loose_mats.contains(&copy_key));
            let copy_wf = copy_h.as_ref().map(|_| {
                let mut c = wf.clone();
                c.params.xf1a.w = 1.0;
                c
            });
            // Never replace a cached handle: update in place so live entities keep seeing changes and toggles.
            if let Some(h) = self.mats.get(name).cloned() {
                if let Some(mut dst) = mats.get_mut(&h) {
                    *dst = wf;
                }
            } else {
                let h = mats.add(wf);
                if loose {
                    self.loose_mats.insert(name.clone());
                }
                self.mats.insert(name.clone(), h);
            }
            if let (Some(copy_h), Some(copy_wf)) = (copy_h, copy_wf) {
                if let Some(mut dst_copy) = mats.get_mut(&copy_h) {
                    *dst_copy = copy_wf;
                }
            }
        }
        for (path, entry) in batch.models {
            let mut parts = Vec::new();
            for (mesh, mat_names) in entry.parts {
                let (mesh, aabb) = render::make_mesh(mesh);
                let handles: Vec<Handle<WfMaterial>> = mat_names.iter().map(|n| self.model_mat(n, mats)).collect();
                parts.push((meshes.add(mesh), aabb, handles));
            }
            self.models.insert(path, ModelRt { parts, info: entry.info, bvh: entry.bvh, seq0: None });
        }

        // Missing relief/mask textures from a late batch (or dropped due to invalidation) load off the main thread.
        if want_relief && ((batch.built_relief.is_some() && !arriving_specs.is_empty()) || stale_seen) && !self.relief_busy() {
            let (need, loose_keys) = self.collect_relief_needed();
            if !need.is_empty() {
                self.spawn_relief_job(need, loose_keys);
            }
        }
        // Newly arrived or reloaded materials follow active DX12 preview off the main thread.
        if want_dx12 && !self.preview_busy() {
            let (inspect, need_tex) = self.collect_preview_work(want_relief);
            if !inspect.is_empty() || !need_tex.is_empty() {
                self.preview_activating = true;
                self.spawn_preview_job(inspect, need_tex, want_relief);
            }
        }
    }

    /// Loads models that are not in the library yet, on the calling thread.
    pub fn ensure(&mut self, paths: &[String], images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        let need: Vec<String> = paths.iter().filter(|p| !self.models.contains_key(*p)).cloned().collect();
        if need.is_empty() {
            return;
        }
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&self.vfs, &need, &[], &self.have_mats(), &self.have_tex(), self.relief_applied, None, &mut st);
        self.upload(batch, images, meshes, mats);
    }

    /// Lazily builds and caches the sequence-0 frame-0 geometry variant for one already-loaded model,
    /// without mutating its shared rest mesh/BVH or duplicating uploads across props, skins or materials.
    pub fn ensure_seq0(&mut self, path: &str, meshes: &mut Assets<Mesh>) {
        let (already, ok, part_count) = match self.models.get(path) {
            Some(rt) => (rt.seq0.is_some(), rt.info.ok, rt.parts.len()),
            None => return,
        };
        if already {
            return;
        }
        if !ok {
            if let Some(rt) = self.models.get_mut(path) {
                rt.seq0 = Some(Seq0Cache::Fallback);
                rt.info.pose_preview = crate::model::PosePreview::Fallback;
            }
            return;
        }
        let built = scene::build_model_seq0(&self.vfs, path);
        let Some(rt) = self.models.get_mut(path) else { return };
        match built {
            scene::ModelPoseBuild::Identical => {
                rt.seq0 = Some(Seq0Cache::Identical);
                rt.info.pose_preview = crate::model::PosePreview::Identical;
            }
            scene::ModelPoseBuild::Posed(entry) if entry.parts.len() == part_count => {
                let parts = entry
                    .parts
                    .into_iter()
                    .map(|mesh| {
                        let (mesh, aabb) = render::make_mesh(mesh);
                        (meshes.add(mesh), aabb)
                    })
                    .collect();
                rt.seq0 = Some(Seq0Cache::Ready(ModelPoseRt {
                    parts,
                    min: entry.min,
                    max: entry.max,
                    rest_lift: entry.rest_lift,
                    bvh: entry.bvh,
                }));
                rt.info.pose_preview = crate::model::PosePreview::Matched;
            }
            scene::ModelPoseBuild::Posed(_) | scene::ModelPoseBuild::Fallback => {
                rt.seq0 = Some(Seq0Cache::Fallback);
                rt.info.pose_preview = crate::model::PosePreview::Fallback;
            }
        }
    }

    /// The model-lit material `name`, loaded on the calling thread when the library does not have it yet.
    pub fn model_material(&mut self, name: &str, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        if !self.mats.contains_key(name) {
            let mut st = scene::Stats::default();
            let batch = scene::build_assets(&self.vfs, &[], &[name.to_string()], &self.have_mats(), &self.have_tex(), self.relief_applied, None, &mut st);
            self.upload(batch, images, meshes, mats);
        }
        self.model_mat(name, mats)
    }

    /// Re-resolves one material from the VFS and updates its cached handle (and model copy) in place.
    pub fn reload_one(&mut self, name: &str, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        let mut have_m = self.have_mats();
        have_m.remove(name);
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&self.vfs, &[], &[name.to_string()], &have_m, &self.have_tex(), self.relief_applied, None, &mut st);
        self.upload(batch, images, meshes, mats);
    }

    fn collect_relief_needed(&self) -> (Vec<String>, HashSet<String>) {
        let mut ref_by_perm: HashSet<&str> = HashSet::new();
        let mut ref_by_any: HashSet<&str> = HashSet::new();
        for (name, spec) in &self.relief_specs {
            if self.ordinary_backup.contains_key(name) {
                continue;
            }
            let copy_key = format!("{name}{MODEL_COPY}");
            let has_base = self.mats.contains_key(name);
            let has_copy = self.mats.contains_key(&copy_key);
            if !has_base && !has_copy {
                continue;
            }
            let is_perm = (has_base && !self.loose_mats.contains(name)) || (has_copy && !self.loose_mats.contains(&copy_key));
            for k in spec.bump.as_deref().into_iter().chain(spec.envmap_mask.as_deref()) {
                if !self.tex_settled(k) {
                    ref_by_any.insert(k);
                    if is_perm {
                        ref_by_perm.insert(k);
                    }
                }
            }
        }
        let mut need: Vec<String> = ref_by_any.iter().map(|s| (*s).to_string()).collect();
        need.sort();
        let loose_keys: HashSet<String> = ref_by_any.into_iter().filter(|k| !ref_by_perm.contains(k)).map(str::to_string).collect();
        (need, loose_keys)
    }

    /// Switches on relief/shine for every material whose required normal/mask images are already in (or settled).
    fn apply_ready_relief(&mut self, mats: &mut Assets<WfMaterial>) {
        for (name, spec) in &self.relief_specs {
            if self.ordinary_backup.contains_key(name) {
                continue;
            }
            if !self.material_relief_ready(spec) {
                continue;
            }
            let (tex3, tex5, extra_x, extra_w, anim_z) = self.relief_fields(Some(spec), true);
            let copy_key = format!("{name}{MODEL_COPY}");
            for key in [name.as_str(), copy_key.as_str()] {
                let Some(h) = self.mats.get(key) else { continue };
                let changed = mats.get(h).is_some_and(|cur| {
                    cur.tex3.id() != tex3.id()
                        || cur.tex5.id() != tex5.id()
                        || cur.params.extra.x != extra_x
                        || cur.params.extra.w != extra_w
                        || cur.params.anim.z != anim_z
                });
                if changed {
                    if let Some(mut dst) = mats.get_mut(h) {
                        dst.tex3 = tex3.clone();
                        dst.tex5 = tex5.clone();
                        dst.params.extra.x = extra_x;
                        dst.params.extra.w = extra_w;
                        dst.params.anim.z = anim_z;
                    }
                }
            }
        }
    }

    fn clear_relief_now(&mut self, mats: &mut Assets<WfMaterial>) {
        self.cancel_relief_job();
        self.relief_activating = false;
        for name in self.relief_specs.keys() {
            if self.ordinary_backup.contains_key(name) {
                continue;
            }
            let copy_key = format!("{name}{MODEL_COPY}");
            for key in [name.as_str(), copy_key.as_str()] {
                let Some(h) = self.mats.get(key) else { continue };
                let changed = mats.get(h).is_some_and(|cur| {
                    cur.tex3.id() != self.white.id()
                        || cur.tex5.id() != self.white.id()
                        || cur.params.extra.x != 0.0
                        || cur.params.extra.w != 0.0
                        || cur.params.anim.z != 0.0
                });
                if changed {
                    if let Some(mut dst) = mats.get_mut(h) {
                        dst.tex3 = self.white.clone();
                        dst.tex5 = self.white.clone();
                        dst.params.extra.x = 0.0;
                        dst.params.extra.w = 0.0;
                        dst.params.anim.z = 0.0;
                    }
                }
            }
        }
        // Active DX12 preview materials keep companion color and MRAO ambient occlusion, skipping bump and shine.
        for name in self.ordinary_backup.keys() {
            let copy_key = format!("{name}{MODEL_COPY}");
            for key in [name.as_str(), copy_key.as_str()] {
                let Some(h) = self.mats.get(key) else { continue };
                let changed = mats.get(h).is_some_and(|cur| {
                    cur.params.pbr.x > 0.5
                        && (cur.tex3.id() != self.white.id()
                            || cur.tex7.id() != self.white.id()
                            || cur.params.extra.x != 0.0
                            || cur.params.pbr.y != 0.0
                            || cur.params.pbr.z != 0.0
                            || cur.params.pbr.w != 0.0
                            || cur.params.anim.w != 0.0
                            || cur.params.motion.w != 0.0)
                });
                if changed {
                    if let Some(mut dst) = mats.get_mut(h) {
                        dst.tex3 = self.white.clone();
                        dst.tex7 = self.white.clone();
                        dst.params.extra.x = 0.0;
                        dst.params.pbr.y = 0.0;
                        dst.params.pbr.z = 0.0;
                        dst.params.pbr.w = 0.0;
                        dst.params.anim.w = 0.0;
                        dst.params.motion.w = 0.0;
                    }
                }
            }
        }
        self.pending_preview.retain(|item| !item.is_bump);
        self.preview_relief_applied = false;
        let drop_keys: Vec<String> = self
            .tex
            .iter()
            .filter(|(k, h)| k.ends_with(scene::LINEAR) && matches!(h, Handle::Strong(a) if Arc::strong_count(a) == 1))
            .map(|(k, _)| k.clone())
            .collect();
        for k in drop_keys {
            self.tex.remove(&k);
            self.tex_sig.remove(&k);
            self.loose_tex.remove(&k);
        }
        self.relief_applied = false;
    }

    fn spawn_relief_job(&mut self, need: Vec<String>, loose_keys: HashSet<String>) {
        let vfs = self.vfs.clone();
        let keys = need.clone();
        let started_gen = self.inv_gen;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        crate::bg::spawn_waited(move || {
            let loaded = scene::load_relief_textures_cancelable(&vfs, &need, Some(&worker_cancel));
            if !worker_cancel.load(Ordering::Relaxed) {
                let _ = tx.send(loaded);
                crate::idle::wake();
            }
        });
        self.relief_job = Some(ReliefJob { rx: Mutex::new(rx), keys, loose_keys, started_gen, cancel });
    }

    fn start_relief_reload(&mut self, mats: &mut Assets<WfMaterial>) {
        let (need, loose_keys) = self.collect_relief_needed();
        if need.is_empty() {
            self.apply_ready_relief(mats);
            self.relief_activating = false;
            self.relief_applied = true;
        } else {
            self.relief_activating = true;
            self.apply_ready_relief(mats);
            self.spawn_relief_job(need, loose_keys);
        }
    }

    fn poll_relief_reload(&mut self, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>) {
        if let Some(job) = self.relief_job.as_ref() {
            let poll = match job.rx.lock() {
                Ok(rx) => rx.try_recv(),
                Err(_) => Err(mpsc::TryRecvError::Disconnected),
            };
            match poll {
                Ok(loaded) => {
                    let job = self.relief_job.take().unwrap();
                    for (key, data) in loaded {
                        if self.is_stale_since(&key, job.started_gen) {
                            continue;
                        }
                        let loose = job.loose_keys.contains(&key);
                        self.pending_relief.push_back(PendingRelief {
                            key,
                            data,
                            loose,
                            started_gen: job.started_gen,
                        });
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    // Worker failed: mark its pending keys failed for this session so the idle loop does not spin.
                    let job = self.relief_job.take().unwrap();
                    for key in job.keys {
                        if !self.is_stale_since(&key, job.started_gen) && !self.tex.contains_key(&key) {
                            self.failed_relief_tex.insert(key);
                        }
                    }
                }
            }
        }

        let mut uploaded = 0usize;
        let mut touched = false;
        while let Some(front) = self.pending_relief.front() {
            if front.data.is_some() && uploaded >= RELIEF_UPLOAD_BUDGET {
                break;
            }
            let item = self.pending_relief.pop_front().unwrap();
            if self.is_stale_since(&item.key, item.started_gen) {
                touched = true;
                continue;
            }
            match item.data {
                Some(t) => {
                    let sig = tex_sig(&t);
                    let unchanged = self.tex.contains_key(&item.key) && self.tex_sig.get(&item.key) == Some(&sig);
                    if !unchanged {
                        self.install_tex(item.key, t, sig, item.loose, images);
                        uploaded += 1;
                    } else if !item.loose {
                        self.loose_tex.remove(&item.key);
                    }
                    touched = true;
                }
                None => {
                    self.missing_relief_tex.insert(item.key);
                    touched = true;
                }
            }
        }

        if !self.relief_applied && !self.relief_activating {
            return;
        }
        if touched {
            self.apply_ready_relief(mats);
        }
        if self.relief_job.is_none() && self.pending_relief.is_empty() {
            let (more, more_loose) = self.collect_relief_needed();
            if more.is_empty() {
                self.apply_ready_relief(mats);
                self.relief_activating = false;
                self.relief_applied = true;
            } else {
                self.spawn_relief_job(more, more_loose);
            }
        }
    }

    fn canonical_mat_names(&self) -> Vec<String> {
        let mut names: HashSet<&str> = HashSet::new();
        for key in self.mats.keys() {
            let base = key.strip_suffix(MODEL_COPY).unwrap_or(key.as_str());
            if base != scene::MISSING_MODEL_MAT {
                names.insert(base);
            }
        }
        let mut out: Vec<String> = names.into_iter().map(str::to_string).collect();
        out.sort();
        out
    }

    fn is_mat_perm(&self, name: &str) -> bool {
        let copy_key = format!("{name}{MODEL_COPY}");
        (self.mats.contains_key(name) && !self.loose_mats.contains(name))
            || (self.mats.contains_key(&copy_key) && !self.loose_mats.contains(&copy_key))
    }

    fn is_preview_tex_loose(&self, key: &str) -> bool {
        let mut any = false;
        for (name, spec) in &self.dx12_specs {
            let Some(spec) = spec else { continue };
            if !spec.all_keys().any(|k| k == key) {
                continue;
            }
            let copy_key = format!("{name}{MODEL_COPY}");
            if !self.mats.contains_key(name) && !self.mats.contains_key(&copy_key) {
                continue;
            }
            any = true;
            if self.is_mat_perm(name) {
                return false;
            }
        }
        any
    }

    fn is_preview_tex_bump_only(&self, key: &str) -> bool {
        let mut seen_bump = false;
        for spec in self.dx12_specs.values().flatten() {
            if spec.base == key
                || spec.base2.as_deref() == Some(key)
                || spec.mrao.as_deref() == Some(key)
                || spec.mrao2.as_deref() == Some(key)
            {
                return false;
            }
            if spec.bump.as_deref() == Some(key) || spec.bump2.as_deref() == Some(key) {
                seen_bump = true;
            }
        }
        seen_bump
    }

    fn collect_preview_work(&self, with_relief: bool) -> (Vec<String>, Vec<String>) {
        let to_inspect: Vec<String> = self
            .canonical_mat_names()
            .into_iter()
            .filter(|n| !self.dx12_specs.contains_key(n) && !self.failed_preview_mats.contains(n))
            .collect();
        let mut need_set: HashSet<&str> = HashSet::new();
        for (name, spec) in &self.dx12_specs {
            let Some(spec) = spec else { continue };
            let copy_key = format!("{name}{MODEL_COPY}");
            if !self.mats.contains_key(name) && !self.mats.contains_key(&copy_key) {
                continue;
            }
            for k in spec.required_keys(with_relief) {
                if !self.preview_tex_settled(k) {
                    need_set.insert(k);
                }
            }
        }
        let mut need_tex: Vec<String> = need_set.into_iter().map(str::to_string).collect();
        need_tex.sort();
        (to_inspect, need_tex)
    }

    fn restore_one_ordinary(&mut self, name: &str, mats: &mut Assets<WfMaterial>) {
        let Some(mut base_wf) = self.ordinary_backup.remove(name) else { return };
        let want_relief = self.relief_applied || self.relief_activating;
        let spec = self.relief_specs.get(name);
        let ready = want_relief && spec.is_none_or(|s| self.material_relief_ready(s));
        let (tex3, tex5, extra_x, extra_w, anim_z) = self.relief_fields(spec, ready);
        base_wf.tex3 = tex3;
        base_wf.tex5 = tex5;
        base_wf.params.extra.x = extra_x;
        base_wf.params.extra.w = extra_w;
        base_wf.params.anim.z = anim_z;
        base_wf.tex6 = self.white.clone();
        base_wf.tex7 = self.white.clone();
        base_wf.tex8 = self.white.clone();
        base_wf.params.anim.w = 0.0;
        base_wf.params.pbr = Vec4::ZERO;
        if let Some(h) = self.mats.get(name) {
            if let Some(mut dst) = mats.get_mut(h) {
                *dst = base_wf.clone();
            }
        }
        let copy_key = format!("{name}{MODEL_COPY}");
        if let Some(h) = self.mats.get(&copy_key) {
            if let Some(mut dst) = mats.get_mut(h) {
                let mut c = base_wf;
                c.params.xf1a.w = 1.0;
                *dst = c;
            }
        }
    }

    fn apply_ready_dx12(&mut self, mats: &mut Assets<WfMaterial>) {
        let apply_relief = self.relief_applied || self.relief_activating;
        let names: Vec<String> = self
            .dx12_specs
            .iter()
            .filter_map(|(k, v)| v.is_some().then(|| k.clone()))
            .collect();
        for name in names {
            let Some(spec) = self.dx12_specs.get(&name).and_then(|s| s.as_ref()).cloned() else {
                continue;
            };
            let copy_key = format!("{name}{MODEL_COPY}");
            if !self.mats.contains_key(&name) && !self.mats.contains_key(&copy_key) {
                continue;
            }
            if self.dx12_spec_failed(&spec, apply_relief) {
                self.restore_one_ordinary(&name, mats);
                continue;
            }
            if !self.dx12_spec_settled(&spec, apply_relief) {
                continue;
            }
            let Some(dx_wf) = self.build_dx12_wf_mat(&name, &spec, apply_relief) else {
                self.restore_one_ordinary(&name, mats);
                continue;
            };
            if !self.ordinary_backup.contains_key(&name) {
                let snap = self
                    .mats
                    .get(&name)
                    .and_then(|h| mats.get(h).cloned())
                    .or_else(|| {
                        self.mats.get(&copy_key).and_then(|h| mats.get(h).cloned()).map(|mut c| {
                            c.params.xf1a.w = if name.starts_with("models/") { 1.0 } else { 0.0 };
                            c
                        })
                    });
                if let Some(s) = snap {
                    self.ordinary_backup.insert(name.clone(), s);
                }
            }
            if let Some(h) = self.mats.get(&name) {
                let changed = mats.get(h).is_none_or(|cur| !wf_mat_same(cur, &dx_wf));
                if changed {
                    if let Some(mut dst) = mats.get_mut(h) {
                        *dst = dx_wf.clone();
                    }
                }
            }
            if let Some(h) = self.mats.get(&copy_key) {
                let mut copy_wf = dx_wf;
                copy_wf.params.xf1a.w = 1.0;
                let changed = mats.get(h).is_none_or(|cur| !wf_mat_same(cur, &copy_wf));
                if changed {
                    if let Some(mut dst) = mats.get_mut(h) {
                        *dst = copy_wf;
                    }
                }
            }
        }
    }

    fn clear_dx12_now(&mut self, mats: &mut Assets<WfMaterial>) {
        self.cancel_preview_job();
        self.preview_activating = false;
        let names: Vec<String> = self.ordinary_backup.keys().cloned().collect();
        for name in names {
            self.restore_one_ordinary(&name, mats);
        }
        self.preview_applied = MaterialPreview::Ordinary;
        self.preview_relief_applied = self.relief_applied;
        if !self.relief_applied {
            let drop_keys: Vec<String> = self
                .tex
                .iter()
                .filter(|(k, h)| k.ends_with(scene::LINEAR) && matches!(h, Handle::Strong(a) if Arc::strong_count(a) == 1))
                .map(|(k, _)| k.clone())
                .collect();
            for k in drop_keys {
                self.tex.remove(&k);
                self.tex_sig.remove(&k);
                self.loose_tex.remove(&k);
            }
        }
    }

    fn spawn_preview_job(&mut self, to_inspect: Vec<String>, need_tex: Vec<String>, with_relief: bool) {
        let vfs = self.vfs.clone();
        let have_tex: HashSet<String> = self
            .tex
            .keys()
            .chain(self.failed_preview_tex.iter())
            .cloned()
            .collect();
        let inspect_names = to_inspect.clone();
        let tex_keys = need_tex.clone();
        let started_gen = self.inv_gen;
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let (tx, rx) = mpsc::channel();
        crate::bg::spawn_waited(move || {
            use rayon::prelude::*;
            let specs: Vec<(String, Option<Dx12Spec>)> = to_inspect
                .par_iter()
                .filter_map(|name| {
                    if worker_cancel.load(Ordering::Relaxed) {
                        return None;
                    }
                    let own = crate::material::is_own(&vfs, name);
                    let spec = crate::material::resolve_dx12(&vfs, name).map(|d| Dx12Spec::from_desc(d, own));
                    Some((name.clone(), spec))
                })
                .collect();
            if worker_cancel.load(Ordering::Relaxed) {
                return;
            }
            let mut all_need: HashSet<String> = need_tex.into_iter().collect();
            for (_, spec) in &specs {
                if let Some(spec) = spec {
                    for k in spec.required_keys(with_relief) {
                        if !have_tex.contains(k) {
                            all_need.insert(k.to_string());
                        }
                    }
                }
            }
            let mut sorted: Vec<String> = all_need.into_iter().collect();
            sorted.sort();
            let textures = if sorted.is_empty() {
                Vec::new()
            } else {
                scene::load_relief_textures_cancelable(&vfs, &sorted, Some(&worker_cancel))
            };
            if !worker_cancel.load(Ordering::Relaxed) {
                let _ = tx.send(PreviewJobDone { specs, textures });
                crate::idle::wake();
            }
        });
        self.preview_job = Some(PreviewJob {
            rx: Mutex::new(rx),
            inspect_names,
            tex_keys,
            started_gen,
            cancel,
        });
    }

    fn start_dx12_reload(&mut self, mats: &mut Assets<WfMaterial>) {
        let want_relief = self.relief_applied || self.relief_activating;
        let (to_inspect, need_tex) = self.collect_preview_work(want_relief);
        if to_inspect.is_empty() && need_tex.is_empty() {
            self.apply_ready_dx12(mats);
            self.preview_activating = false;
            self.preview_applied = MaterialPreview::Dx12;
            self.preview_relief_applied = want_relief;
        } else {
            self.preview_activating = true;
            self.apply_ready_dx12(mats);
            self.spawn_preview_job(to_inspect, need_tex, want_relief);
        }
    }

    fn ensure_dx12_up_to_date(&mut self, mats: &mut Assets<WfMaterial>) {
        let want_relief = self.relief_applied || self.relief_activating;
        let (to_inspect, need_tex) = self.collect_preview_work(want_relief);
        if !to_inspect.is_empty() || !need_tex.is_empty() {
            self.preview_activating = true;
            self.spawn_preview_job(to_inspect, need_tex, want_relief);
        } else if self.preview_relief_applied != want_relief {
            self.apply_ready_dx12(mats);
            self.preview_relief_applied = want_relief;
        }
    }

    fn poll_preview_reload(&mut self, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>) {
        let want_relief = self.relief_applied || self.relief_activating;
        let mut job_finished = false;
        if let Some(job) = self.preview_job.as_ref() {
            let poll = match job.rx.lock() {
                Ok(rx) => rx.try_recv(),
                Err(_) => Err(mpsc::TryRecvError::Disconnected),
            };
            match poll {
                Ok(done) => {
                    let job = self.preview_job.take().unwrap();
                    job_finished = true;
                    for (name, spec) in done.specs {
                        if self.is_mat_stale_since(&name, job.started_gen) {
                            continue;
                        }
                        let copy_key = format!("{name}{MODEL_COPY}");
                        if self.mats.contains_key(&name) || self.mats.contains_key(&copy_key) {
                            self.failed_preview_mats.remove(&name);
                            self.dx12_specs.insert(name, spec);
                        }
                    }
                    for (key, data) in done.textures {
                        if self.is_stale_since(&key, job.started_gen) {
                            continue;
                        }
                        let is_bump = self.is_preview_tex_bump_only(&key);
                        if is_bump && !want_relief {
                            continue;
                        }
                        let loose = self.is_preview_tex_loose(&key);
                        self.pending_preview.push_back(PendingPreview {
                            key,
                            data,
                            loose,
                            is_bump,
                            started_gen: job.started_gen,
                        });
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    let job = self.preview_job.take().unwrap();
                    job_finished = true;
                    for name in job.inspect_names {
                        if !self.is_mat_stale_since(&name, job.started_gen) && !self.dx12_specs.contains_key(&name) {
                            self.failed_preview_mats.insert(name);
                        }
                    }
                    for key in job.tex_keys {
                        if !self.is_stale_since(&key, job.started_gen) && !self.tex.contains_key(&key) {
                            self.failed_preview_tex.insert(key);
                        }
                    }
                }
            }
        }

        let mut uploaded = 0usize;
        let mut touched = job_finished;
        while let Some(front) = self.pending_preview.front() {
            if front.data.is_some() && uploaded >= PREVIEW_UPLOAD_BUDGET {
                break;
            }
            let item = self.pending_preview.pop_front().unwrap();
            if item.is_bump && !want_relief {
                continue;
            }
            if self.is_stale_since(&item.key, item.started_gen) {
                touched = true;
                continue;
            }
            match item.data {
                Some(t) => {
                    let sig = tex_sig(&t);
                    let unchanged = self.tex.contains_key(&item.key) && self.tex_sig.get(&item.key) == Some(&sig);
                    if !unchanged {
                        self.install_tex(item.key, t, sig, item.loose, images);
                        uploaded += 1;
                    } else if !item.loose {
                        self.loose_tex.remove(&item.key);
                    }
                    touched = true;
                }
                None => {
                    self.failed_preview_tex.insert(item.key);
                    touched = true;
                }
            }
        }

        if self.preview_applied != MaterialPreview::Dx12 && !self.preview_activating {
            return;
        }
        if touched {
            self.apply_ready_dx12(mats);
        }
        if self.preview_job.is_none() && self.pending_preview.is_empty() {
            let (more_inspect, more_tex) = self.collect_preview_work(want_relief);
            if more_inspect.is_empty() && more_tex.is_empty() {
                self.apply_ready_dx12(mats);
                self.preview_activating = false;
                self.preview_applied = MaterialPreview::Dx12;
                self.preview_relief_applied = want_relief;
            } else {
                self.spawn_preview_job(more_inspect, more_tex, want_relief);
            }
        }
    }
}

/// Applies `settings.material_relief` and `lit.material_preview` changes to loaded materials without stalling the main thread.
pub fn reload_materials_on_setting(
    set: Res<crate::settings::Settings>,
    lit: Option<Res<crate::lit::Lit>>,
    mut lib: Option<ResMut<Lib>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<WfMaterial>>,
) {
    let Some(lib) = lib.as_mut() else { return };
    let want_preview = lit.map_or(MaterialPreview::Ordinary, |l| l.material_preview);

    if !set.material_relief && (lib.relief_applied || lib.relief_activating || lib.relief_busy()) {
        crate::settings::set_material_relief(false);
        lib.clear_relief_now(&mut mats);
    } else {
        lib.poll_relief_reload(&mut images, &mut mats);
        if set.material_relief && !lib.relief_applied && !lib.relief_activating && !lib.relief_busy() {
            crate::settings::set_material_relief(true);
            lib.start_relief_reload(&mut mats);
        }
    }

    match want_preview {
        MaterialPreview::Ordinary => {
            if lib.preview_applied != MaterialPreview::Ordinary || lib.preview_activating || lib.preview_busy() {
                lib.clear_dx12_now(&mut mats);
                if set.material_relief && !lib.relief_busy() {
                    let (need, loose) = lib.collect_relief_needed();
                    if !need.is_empty() {
                        lib.relief_activating = true;
                        lib.relief_applied = false;
                        lib.spawn_relief_job(need, loose);
                    }
                }
            }
        }
        MaterialPreview::Dx12 => {
            lib.poll_preview_reload(&mut images, &mut mats);
            if lib.preview_applied != MaterialPreview::Dx12 && !lib.preview_activating && !lib.preview_busy() {
                lib.start_dx12_reload(&mut mats);
            } else if lib.preview_applied == MaterialPreview::Dx12 && !lib.preview_busy() {
                lib.ensure_dx12_up_to_date(&mut mats);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rh_assets_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/test")).unwrap();
        dir
    }

    #[test]
    fn only_blended_glass_gets_a_least_opacity() {
        let m = |mode: Mode, glass: bool| MatCpu { tex1: TexRef::White, tex2: None, tint: [1.0; 4], mode, xf1: scene::IDENT, xf2: scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, envmap_mask: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, relief_spec: None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0], blendmod: None, glass };
        let floor = |mode: Mode, glass: bool| params(&m(mode, glass), true, false).0.xf2a.w;
        assert_eq!(floor(Mode::Blend, true), crate::material::GLASS_MIN_ALPHA);
        assert_eq!(floor(Mode::Blend, false), 0.0);
        assert_eq!(floor(Mode::Opaque, true), 0.0);
        assert_eq!(floor(Mode::Mask(0.5), true), 0.0);
        assert_eq!(floor(Mode::Add, true), 0.0);
        let (p, mode) = params(&m(Mode::Blend, true), true, false);
        assert_eq!((p.flags.x, mode), (-0.5, AlphaMode::Blend));
    }

    #[test]
    fn a_model_material_outside_models_gets_a_marked_copy() {
        let vfs = Arc::new(Vfs::new(&[], std::path::Path::new("no_such_game")));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        let m = || MatCpu { tex1: TexRef::White, tex2: None, tint: [1.0; 4], mode: Mode::Opaque, xf1: scene::IDENT, xf2: scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, envmap_mask: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, relief_spec: None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0], blendmod: None, glass: false };
        let batch = AssetBatch { materials: vec![("props/crate".into(), m()), ("models/barrel".into(), m())], ..Default::default() };
        lib.upload(batch, &mut images, &mut meshes, &mut mats);
        let mark = |h: &Handle<WfMaterial>, mats: &Assets<WfMaterial>| mats.get(h).unwrap().params.xf1a.w;
        let block = lib.mats["props/crate"].clone();
        let model = lib.model_mat("props/crate", &mut mats);
        assert_ne!(model.id(), block.id());
        assert_eq!((mark(&block, &mats), mark(&model, &mats)), (0.0, 1.0));
        assert_eq!(lib.model_mat("props/crate", &mut mats).id(), model.id());
        let barrel = lib.mats["models/barrel"].clone();
        assert_eq!(lib.model_mat("models/barrel", &mut mats).id(), barrel.id());
        assert_eq!(mark(&barrel, &mats), 1.0);
    }

    #[test]
    fn reloading_materials_only_changes_relief_fields_and_round_trips() {
        let dir = test_dir("reload");
        let mats_dir = dir.join("materials/test");
        let vtf_bytes = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]))).bytes;
        std::fs::write(mats_dir.join("plain.vtf"), &vtf_bytes).unwrap();
        std::fs::write(mats_dir.join("plain.vmt"), "\"LightmappedGeneric\" { \"$basetexture\" \"test/plain\" }\n").unwrap();
        std::fs::write(mats_dir.join("bumped.vtf"), &vtf_bytes).unwrap();
        std::fs::write(mats_dir.join("bumped_n.vtf"), &vtf_bytes).unwrap();
        std::fs::write(
            mats_dir.join("bumped.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/bumped\" \"$bumpmap\" \"test/bumped_n\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.5 .5 .5]\" \"$normalmapalphaenvmapmask\" \"1\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/plain".into(), "test/bumped".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let plain_h = lib.mats["test/plain"].clone();
        let bump_h = lib.mats["test/bumped"].clone();
        let bump_model_h = lib.model_mat("test/bumped", &mut mats);
        // Simulate a non-relief field set on a live material after creation; reload must preserve it
        let custom_tint = Vec4::new(0.25, 0.5, 0.75, 1.0);
        mats.get_mut(&bump_h).unwrap().params.tint = custom_tint;

        let plain_before = mats.get(&plain_h).unwrap().params;
        let plain_tex1 = mats.get(&plain_h).unwrap().tex1.id();
        let plain_tex3 = mats.get(&plain_h).unwrap().tex3.id();
        let bump_before = mats.get(&bump_h).unwrap().params;
        let bump_tex1 = mats.get(&bump_h).unwrap().tex1.id();
        let bump_model_before = mats.get(&bump_model_h).unwrap().params;
        assert_eq!(plain_before.extra.x, 0.0);
        assert_eq!(bump_before.extra.x, 1.0);
        assert!(bump_before.extra.w > 0.4);
        assert_eq!(bump_before.anim.z, 1.0);
        assert_eq!(bump_model_before.xf1a.w, 1.0);

        // Reload with relief OFF: plain material stays untouched; bumped loses relief/shine only
        set_relief(&mut lib, &mut images, &mut mats, false);
        let plain_off = mats.get(&plain_h).unwrap();
        assert_eq!(plain_off.params, plain_before);
        assert_eq!(plain_off.tex1.id(), plain_tex1);
        assert_eq!(plain_off.tex3.id(), plain_tex3);
        assert_eq!(plain_off.lit.id(), crate::lit::BUFFER.id());
        assert_eq!(plain_off.lightmap.id(), crate::lit::ATLAS.id());
        assert_eq!(plain_off.dim.id(), crate::cordon::DIM.id());

        let bump_off = mats.get(&bump_h).unwrap();
        let bump_model_off = mats.get(&bump_model_h).unwrap();
        assert_eq!(bump_off.params.extra.x, 0.0);
        assert_eq!(bump_off.params.extra.w, 0.0);
        assert_eq!(bump_off.params.anim.z, 0.0);
        assert_eq!(bump_off.tex3.id(), lib.white.id());
        assert_eq!(bump_off.params.tint, custom_tint);
        assert_eq!(bump_off.tex1.id(), bump_tex1);
        assert_eq!(bump_model_off.params.xf1a.w, 1.0);
        assert!(!lib.tex.keys().any(|k| k.ends_with(scene::LINEAR)));

        // Reload back ON: WfParams match the initial ON state for both materials and the model copy
        set_relief(&mut lib, &mut images, &mut mats, true);
        let plain_back = mats.get(&plain_h).unwrap();
        let bump_back = mats.get(&bump_h).unwrap();
        let bump_model_back = mats.get(&bump_model_h).unwrap();
        assert_eq!(plain_back.params, plain_before);
        assert_eq!(bump_back.params, bump_before);
        assert_eq!(bump_model_back.params, bump_model_before);
        assert_ne!(bump_back.tex3.id(), lib.white.id());
        assert_eq!(bump_back.tex3.id(), bump_model_back.tex3.id());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn late_loose_batch_matches_current_relief_and_keeps_cached_handle() {
        let dir = test_dir("late_batch");
        let mats_dir = dir.join("materials/test");
        let vtf_bytes = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]))).bytes;
        std::fs::write(mats_dir.join("a.vtf"), &vtf_bytes).unwrap();
        std::fs::write(mats_dir.join("a_n.vtf"), &vtf_bytes).unwrap();
        std::fs::write(
            mats_dir.join("a.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/a\" \"$bumpmap\" \"test/a_n\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.5 .5 .5]\" \"$normalmapalphaenvmapmask\" \"1\" }\n",
        )
        .unwrap();
        std::fs::write(mats_dir.join("b.vtf"), &vtf_bytes).unwrap();
        std::fs::write(mats_dir.join("b_n.vtf"), &vtf_bytes).unwrap();
        std::fs::write(
            mats_dir.join("b.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/b\" \"$bumpmap\" \"test/b_n\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.5 .5 .5]\" \"$normalmapalphaenvmapmask\" \"1\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        let mut st = scene::Stats::default();

        // Worker built `test/a` while relief was ON, but relief was turned OFF before upload_loose arrived
        let batch_on = scene::build_assets(&lib.vfs, &[], &["test/a".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.relief_applied = false;
        lib.upload_loose(batch_on, &mut images, &mut meshes, &mut mats);
        let a_h = lib.mats["test/a"].clone();
        let a_mat = mats.get(&a_h).unwrap();
        assert_eq!(a_mat.params.extra.x, 0.0);
        assert_eq!(a_mat.params.extra.w, 0.0);
        assert_eq!(a_mat.params.anim.z, 0.0);
        assert_eq!(a_mat.tex3.id(), lib.white.id());
        assert!(!lib.tex.keys().any(|k| k.ends_with(scene::LINEAR)));

        // Worker built `test/b` while relief was OFF, then relief was turned ON before upload_loose arrived:
        // upload_loose must queue the missing normal on the background job instead of reading on the main thread.
        let batch_off = scene::build_assets(&lib.vfs, &[], &["test/b".into()], &HashSet::new(), &HashSet::new(), false, None, &mut st);
        lib.relief_applied = true;
        lib.upload_loose(batch_off, &mut images, &mut meshes, &mut mats);
        let b_h = lib.mats["test/b"].clone();
        assert!(lib.relief_busy());
        assert_eq!(mats.get(&b_h).unwrap().params.extra.x, 0.0);
        drain_relief_jobs(&mut lib, &mut images, &mut mats);
        let b_mat = mats.get(&b_h).unwrap();
        assert_eq!(b_mat.params.extra.x, 1.0);
        assert!(b_mat.params.extra.w > 0.4);
        assert_eq!(b_mat.params.anim.z, 1.0);
        assert_ne!(b_mat.tex3.id(), lib.white.id());
        assert!(lib.loose_tex.iter().any(|k| k.contains("b_n.vtf")));

        // Re-uploading an already-cached material updates the existing handle (and model copy) in place
        let b_model_h = lib.model_mat("test/b", &mut mats);
        let batch_again = scene::build_assets(&lib.vfs, &[], &["test/b".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(batch_again, &mut images, &mut meshes, &mut mats);
        assert_eq!(lib.mats["test/b"].id(), b_h.id());
        assert_eq!(lib.mats[&format!("test/b{MODEL_COPY}")].id(), b_model_h.id());
        assert_eq!(mats.get(&b_model_h).unwrap().params.xf1a.w, 1.0);
        // Late loose upload for an already-cached material does not replace the cached handle either
        let batch_late_b = scene::build_assets(&lib.vfs, &[], &["test/b".into()], &HashSet::new(), &HashSet::new(), false, None, &mut st);
        lib.upload_loose(batch_late_b, &mut images, &mut meshes, &mut mats);
        assert_eq!(lib.mats["test/b"].id(), b_h.id());
        assert_eq!(mats.get(&b_h).unwrap().params.extra.x, 1.0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_relief_off_reads_no_files_and_on_tracks_loose_relief_textures() {
        let dir = test_dir("toggle_io");
        let mats_dir = dir.join("materials/test");
        let vtf_bytes = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]))).bytes;
        for stem in ["perm", "loose"] {
            std::fs::write(mats_dir.join(format!("{stem}.vtf")), &vtf_bytes).unwrap();
            std::fs::write(mats_dir.join(format!("{stem}_n.vtf")), &vtf_bytes).unwrap();
            std::fs::write(
                mats_dir.join(format!("{stem}.vmt")),
                format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"test/{stem}\" \"$bumpmap\" \"test/{stem}_n\" }}\n"),
            )
            .unwrap();
        }

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let b_perm = scene::build_assets(&lib.vfs, &[], &["test/perm".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(b_perm, &mut images, &mut meshes, &mut mats);
        let b_loose = scene::build_assets(&lib.vfs, &[], &["test/loose".into()], &lib.have_mats(), &lib.have_tex(), true, None, &mut st);
        lib.upload_loose(b_loose, &mut images, &mut meshes, &mut mats);

        let perm_h = lib.mats["test/perm"].clone();
        let loose_h = lib.mats["test/loose"].clone();

        // Remove VMT files before toggling OFF -> ON: neither OFF nor ON re-reads VMTs
        std::fs::remove_file(mats_dir.join("perm.vmt")).unwrap();
        std::fs::remove_file(mats_dir.join("loose.vmt")).unwrap();
        set_relief(&mut lib, &mut images, &mut mats, false);
        assert_eq!(mats.get(&perm_h).unwrap().params.extra.x, 0.0);
        assert_eq!(mats.get(&loose_h).unwrap().params.extra.x, 0.0);
        assert!(!lib.tex.keys().any(|k| k.ends_with(scene::LINEAR)));

        set_relief(&mut lib, &mut images, &mut mats, true);
        assert_eq!(mats.get(&perm_h).unwrap().params.extra.x, 1.0);
        assert_eq!(mats.get(&loose_h).unwrap().params.extra.x, 1.0);
        // Normal map reloaded for a loose material must be registered in loose_tex; permanent one must not
        assert!(lib.loose_tex.iter().any(|k| k.contains("loose_n.vtf")));
        assert!(!lib.loose_tex.iter().any(|k| k.contains("perm_n.vtf")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn separate_envmap_mask_binds_tex5_and_missing_mask_disables_shine() {
        let dir = test_dir("envmask");
        let mats_dir = dir.join("materials/test");
        let vtf_bytes = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([180, 180, 180, 255]))).bytes;
        std::fs::write(mats_dir.join("m.vtf"), &vtf_bytes).unwrap();
        std::fs::write(mats_dir.join("m_mask.vtf"), &vtf_bytes).unwrap();
        std::fs::write(
            mats_dir.join("has_mask.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/m\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[0.6 0.6 0.6]\" \"$envmapmask\" \"test/m_mask\" }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("no_mask.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/m\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[0.6 0.6 0.6]\" \"$envmapmask\" \"test/missing_mask\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/has_mask".into(), "test/no_mask".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let ok_h = lib.mats["test/has_mask"].clone();
        let ok_m = mats.get(&ok_h).unwrap();
        assert_ne!(ok_m.tex5.id(), lib.white.id());
        assert_eq!(ok_m.params.anim.z, 4.0);
        assert!(ok_m.params.extra.w > 0.55);

        let bad_h = lib.mats["test/no_mask"].clone();
        let bad_m = mats.get(&bad_h).unwrap();
        assert_eq!(bad_m.tex5.id(), lib.white.id());
        assert_eq!(bad_m.params.anim.z, 0.0);
        assert_eq!(bad_m.params.extra.w, 0.0);
        assert!(lib.missing_relief_tex.iter().any(|k| k.contains("missing_mask.vtf")));

        set_relief(&mut lib, &mut images, &mut mats, false);
        assert_eq!(mats.get(&ok_h).unwrap().tex5.id(), lib.white.id());
        assert_eq!(mats.get(&ok_h).unwrap().params.extra.w, 0.0);
        assert_eq!(mats.get(&ok_h).unwrap().params.anim.z, 0.0);

        set_relief(&mut lib, &mut images, &mut mats, true);
        assert_ne!(mats.get(&ok_h).unwrap().tex5.id(), lib.white.id());
        assert_eq!(mats.get(&ok_h).unwrap().params.anim.z, 4.0);
        assert!(mats.get(&ok_h).unwrap().params.extra.w > 0.55);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn set_relief(lib: &mut Lib, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>, on: bool) {
        if on {
            lib.start_relief_reload(mats);
            drain_relief_jobs(lib, images, mats);
        } else {
            lib.clear_relief_now(mats);
        }
    }

    fn drain_relief_jobs(lib: &mut Lib, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lib.relief_busy() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for relief job");
            lib.poll_relief_reload(images, mats);
            if lib.relief_busy() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }

    fn vtf_solid(rgba: [u8; 4]) -> Vec<u8> {
        crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba(rgba))).bytes
    }

    #[test]
    fn invalidation_drops_stale_job_pixels_and_missing_markers() {
        let dir = test_dir("inv_stale");
        let mats_dir = dir.join("materials/test");
        let old_a_bytes = vtf_solid([10, 20, 255, 255]);
        let new_a_bytes = vtf_solid([200, 210, 255, 255]);
        let new_a2_bytes = vtf_solid([77, 88, 255, 255]);
        let new_b_bytes = vtf_solid([50, 150, 255, 255]);
        std::fs::write(mats_dir.join("a.vtf"), vtf_solid([100, 100, 100, 255])).unwrap();
        std::fs::write(mats_dir.join("a_n.vtf"), &old_a_bytes).unwrap();
        std::fs::write(
            mats_dir.join("a.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/a\" \"$bumpmap\" \"test/a_n\" }\n",
        )
        .unwrap();
        std::fs::write(mats_dir.join("b.vtf"), vtf_solid([100, 100, 100, 255])).unwrap();
        std::fs::write(
            mats_dir.join("b.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/b\" \"$bumpmap\" \"test/b_n\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[]));
        vfs.set_project(Some(dir.clone()));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = false;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/a".into(), "test/b".into()], &HashSet::new(), &HashSet::new(), false, None, &mut st);
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let a_key = lib.relief_specs["test/a"].bump.clone().unwrap();
        let b_key = lib.relief_specs["test/b"].bump.clone().unwrap();
        let want_a1 = crate::texture::load(&new_a_bytes).unwrap().data;
        let want_a2 = crate::texture::load(&new_a2_bytes).unwrap().data;
        let want_b = crate::texture::load(&new_b_bytes).unwrap().data;

        // Simulate a background relief job that read old `a_n` pixels and saw `b_n` missing at gen 0.
        let started_gen = lib.tex_gen();
        let old_a_tex = crate::texture::load(&old_a_bytes).unwrap();
        let old_a_tex = crate::texture::TexData { linear: true, ..old_a_tex };
        let (tx, rx) = mpsc::channel();
        tx.send(vec![(a_key.clone(), Some(old_a_tex)), (b_key.clone(), None)]).unwrap();
        lib.relief_activating = true;
        lib.relief_job = Some(ReliefJob {
            rx: Mutex::new(rx),
            keys: vec![a_key.clone(), b_key.clone()],
            loose_keys: HashSet::new(),
            started_gen,
            cancel: Arc::new(AtomicBool::new(false)),
        });

        // Before the job result is consumed, both files are updated on disk and invalidated.
        std::fs::write(mats_dir.join("a_n.vtf"), &new_a_bytes).unwrap();
        std::fs::write(mats_dir.join("b_n.vtf"), &new_b_bytes).unwrap();
        lib.vfs.rescan_project();
        lib.invalidate_tex_files(["materials/test/a_n.vtf", "materials/test/b_n.vtf"]);

        // First poll drops the stale result and starts a fresh job reading the new files.
        lib.poll_relief_reload(&mut images, &mut mats);
        assert!(!lib.missing_relief_tex.contains(&b_key));
        assert!(!lib.tex.contains_key(&a_key));
        assert!(lib.relief_busy());

        // Drain the fresh job: both materials receive the new pixels, never the stale ones or missing marker.
        drain_relief_jobs(&mut lib, &mut images, &mut mats);
        assert!(lib.relief_applied);
        assert!(!lib.missing_relief_tex.contains(&b_key));
        let a_img = images.get(&lib.tex[&a_key]).unwrap();
        let b_img = images.get(&lib.tex[&b_key]).unwrap();
        assert_eq!(a_img.data.as_deref(), Some(want_a1.as_slice()));
        assert_eq!(b_img.data.as_deref(), Some(want_b.as_slice()));

        // Also verify a stale AssetBatch with an older tex_gen does not install old pixels or a stale missing marker.
        let stale_gen = lib.tex_gen();
        let mut stale_batch = scene::build_assets(&lib.vfs, &[], &["test/a".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        stale_batch.tex_gen = Some(stale_gen);
        std::fs::write(mats_dir.join("a_n.vtf"), &new_a2_bytes).unwrap();
        lib.invalidate_tex_files(["materials/test/a_n.vtf"]);
        lib.upload(stale_batch, &mut images, &mut meshes, &mut mats);
        assert!(!lib.tex.contains_key(&a_key), "stale batch must not install old pixels");
        drain_relief_jobs(&mut lib, &mut images, &mut mats);
        let a_img2 = images.get(&lib.tex[&a_key]).unwrap();
        assert_eq!(a_img2.data.as_deref(), Some(want_a2.as_slice()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn surviving_model_copy_refreshes_when_canonical_entry_was_evicted() {
        let dir = test_dir("model_copy");
        let mats_dir = dir.join("materials/props");
        std::fs::create_dir_all(&mats_dir).unwrap();
        let old_base = vtf_solid([40, 60, 80, 255]);
        let new_base = vtf_solid([210, 120, 30, 255]);
        let want_new_base = crate::texture::load(&new_base).unwrap().data;
        std::fs::write(mats_dir.join("crate.vtf"), &old_base).unwrap();
        std::fs::write(
            mats_dir.join("crate.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"props/crate\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[]));
        vfs.set_project(Some(dir.clone()));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["props/crate".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload_loose(batch, &mut images, &mut meshes, &mut mats);

        // A prop holds MODEL_COPY, while nothing holds the canonical material; loose eviction drops canonical only.
        let copy_h = lib.model_mat("props/crate", &mut mats);
        let old_base_id = mats.get(&copy_h).unwrap().tex1.id();
        lib.drop_loose();
        assert!(!lib.mats.contains_key("props/crate"));
        assert!(lib.mats.contains_key(&format!("props/crate{MODEL_COPY}")));
        assert!(lib.has_material("props/crate"));

        // Updated base and newly arrived normal map on disk: invalidate + reload_one must refresh MODEL_COPY in place.
        std::fs::write(mats_dir.join("crate.vtf"), &new_base).unwrap();
        std::fs::write(mats_dir.join("crate_n.vtf"), vtf_solid([128, 128, 255, 255])).unwrap();
        std::fs::write(
            mats_dir.join("crate.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"props/crate\" \"$bumpmap\" \"props/crate_n\" }\n",
        )
        .unwrap();
        lib.vfs.rescan_project();
        lib.invalidate_tex_files(["materials/props/crate.vtf", "materials/props/crate_n.vtf"]);
        lib.reload_one("props/crate", &mut images, &mut meshes, &mut mats);

        assert_eq!(lib.model_mat("props/crate", &mut mats).id(), copy_h.id());
        let refreshed = mats.get(&copy_h).unwrap();
        assert_eq!(refreshed.params.xf1a.w, 1.0);
        assert_eq!(refreshed.params.extra.x, 1.0);
        assert_ne!(refreshed.tex3.id(), lib.white.id());
        assert_ne!(refreshed.tex1.id(), old_base_id);
        assert_eq!(images.get(&refreshed.tex1).unwrap().data.as_deref(), Some(want_new_base.as_slice()));
        assert!(lib.tex.values().chain([&lib.checker, &lib.white]).all(|h| h.id() != old_base_id));
        for (name, h) in &lib.mats {
            let m = mats.get(h).unwrap();
            for image in [&m.tex1, &m.tex2, &m.tex3, &m.tex4, &m.tex5, &m.lightmap] {
                assert_ne!(image.id(), old_base_id, "{name} still references the old base image");
            }
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopening_a_map_replaces_changed_texture_pixels_on_same_lib() {
        let dir = test_dir("reopen_tex");
        let mats_dir = dir.join("materials/test");
        let old_base = vtf_solid([20, 40, 60, 255]);
        let old_bump = vtf_solid([128, 128, 255, 255]);
        let new_base = vtf_solid([220, 180, 90, 255]);
        let new_bump = vtf_solid([64, 192, 255, 255]);
        let want_old_base = crate::texture::load(&old_base).unwrap().data;
        let want_old_bump = crate::texture::load(&old_bump).unwrap().data;
        let want_new_base = crate::texture::load(&new_base).unwrap().data;
        let want_new_bump = crate::texture::load(&new_bump).unwrap().data;
        assert_ne!(want_old_base, want_new_base);
        assert_ne!(want_old_bump, want_new_bump);

        std::fs::write(mats_dir.join("wall.vtf"), &old_base).unwrap();
        std::fs::write(mats_dir.join("wall_n.vtf"), &old_bump).unwrap();
        std::fs::write(
            mats_dir.join("wall.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/wall\" \"$bumpmap\" \"test/wall_n\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let b1 = scene::build_assets(&lib.vfs, &[], &["test/wall".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(b1, &mut images, &mut meshes, &mut mats);

        let mat_h = lib.mats["test/wall"].clone();
        let base_h = mats.get(&mat_h).unwrap().tex1.clone();
        let bump_h = mats.get(&mat_h).unwrap().tex3.clone();
        assert_eq!(images.get(&base_h).unwrap().data.as_deref(), Some(want_old_base.as_slice()));
        assert_eq!(images.get(&bump_h).unwrap().data.as_deref(), Some(want_old_bump.as_slice()));

        // Replace loose VTFs at the same paths and reopen the map without changing VFS mounts.
        std::fs::write(mats_dir.join("wall.vtf"), &new_base).unwrap();
        std::fs::write(mats_dir.join("wall_n.vtf"), &new_bump).unwrap();
        let b2 = scene::build_assets(&lib.vfs, &[], &["test/wall".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(b2, &mut images, &mut meshes, &mut mats);

        let m2 = mats.get(&mat_h).unwrap();
        assert_eq!(images.get(&m2.tex1).unwrap().data.as_deref(), Some(want_new_base.as_slice()));
        assert_eq!(images.get(&m2.tex3).unwrap().data.as_deref(), Some(want_new_bump.as_slice()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn relief_upload_respects_per_frame_budget_and_switches_ready_materials_only() {
        let dir = test_dir("budget");
        let mats_dir = dir.join("materials/test");
        let total = RELIEF_UPLOAD_BUDGET + 2;
        let mut names = Vec::new();
        for i in 0..total {
            std::fs::write(mats_dir.join(format!("m{i}.vtf")), vtf_solid([128, 128, 128, 255])).unwrap();
            std::fs::write(mats_dir.join(format!("m{i}_n.vtf")), vtf_solid([128, 128, 255, 255])).unwrap();
            std::fs::write(
                mats_dir.join(format!("m{i}.vmt")),
                format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"test/m{i}\" \"$bumpmap\" \"test/m{i}_n\" }}\n"),
            )
            .unwrap();
            names.push(format!("test/m{i}"));
        }

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = false;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &names, &HashSet::new(), &HashSet::new(), false, None, &mut st);
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        lib.start_relief_reload(&mut mats);
        assert!(lib.relief_busy());
        // Wait for worker to deliver results into the channel, then poll once to test one frame's budget.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lib.relief_job.is_some() {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for worker");
            lib.poll_relief_reload(&mut images, &mut mats);
            if lib.relief_job.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        // After the first application frame, at most RELIEF_UPLOAD_BUDGET linear textures are uploaded and switched on.
        let lin_count = lib.tex.keys().filter(|k| k.ends_with(scene::LINEAR)).count();
        let on_count = names.iter().filter(|n| mats.get(&lib.mats[*n]).unwrap().params.extra.x > 0.5).count();
        assert_eq!(lin_count, RELIEF_UPLOAD_BUDGET);
        assert_eq!(on_count, RELIEF_UPLOAD_BUDGET);
        assert!(lib.relief_busy());
        assert!(!lib.relief_applied);

        // Next frame finishes the remaining 2 textures and switches all materials ON.
        lib.poll_relief_reload(&mut images, &mut mats);
        let lin_count2 = lib.tex.keys().filter(|k| k.ends_with(scene::LINEAR)).count();
        let on_count2 = names.iter().filter(|n| mats.get(&lib.mats[*n]).unwrap().params.extra.x > 0.5).count();
        assert_eq!(lin_count2, total);
        assert_eq!(on_count2, total);
        assert!(!lib.relief_busy());
        assert!(lib.relief_applied);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn evicting_loose_materials_bounds_missing_relief_markers() {
        let dir = test_dir("prune_missing");
        let mats_dir = dir.join("materials/test");
        std::fs::write(mats_dir.join("l.vtf"), vtf_solid([128, 128, 128, 255])).unwrap();
        std::fs::write(
            mats_dir.join("l.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/l\" \"$bumpmap\" \"test/missing_l_n\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/l".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload_loose(batch, &mut images, &mut meshes, &mut mats);
        assert!(lib.missing_relief_tex.iter().any(|k| k.contains("missing_l_n.vtf")));

        lib.drop_loose();
        assert!(lib.missing_relief_tex.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disconnected_relief_worker_marks_keys_failed_and_stops_loop() {
        let dir = test_dir("dead_worker");
        let mats_dir = dir.join("materials/test");
        std::fs::write(mats_dir.join("w.vtf"), vtf_solid([128, 128, 128, 255])).unwrap();
        std::fs::write(mats_dir.join("w_n.vtf"), vtf_solid([128, 128, 255, 255])).unwrap();
        std::fs::write(
            mats_dir.join("w.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/w\" \"$bumpmap\" \"test/w_n\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = false;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/w".into()], &HashSet::new(), &HashSet::new(), false, None, &mut st);
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let w_key = lib.relief_specs["test/w"].bump.clone().unwrap();
        let (tx, rx) = mpsc::channel();
        drop(tx);
        lib.relief_activating = true;
        lib.relief_job = Some(ReliefJob {
            rx: Mutex::new(rx),
            keys: vec![w_key.clone()],
            loose_keys: HashSet::new(),
            started_gen: lib.tex_gen(),
            cancel: Arc::new(AtomicBool::new(false)),
        });

        lib.poll_relief_reload(&mut images, &mut mats);
        assert!(!lib.relief_busy(), "must not restart a dead worker in a loop");
        assert!(lib.relief_applied, "toggle settles so idle loop can sleep");
        assert!(lib.failed_relief_tex.contains(&w_key));
        assert_eq!(mats.get(&lib.mats["test/w"]).unwrap().params.extra.x, 0.0);

        // Polling again does not restart any job.
        lib.poll_relief_reload(&mut images, &mut mats);
        assert!(!lib.relief_busy());

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn drain_preview_jobs(lib: &mut Lib, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lib.preview_busy() || lib.preview_activating {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for preview job");
            lib.poll_preview_reload(images, mats);
            if lib.preview_busy() || lib.preview_activating {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }

    fn set_preview(lib: &mut Lib, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>, mode: MaterialPreview) {
        match mode {
            MaterialPreview::Ordinary => lib.clear_dx12_now(mats),
            MaterialPreview::Dx12 => {
                lib.start_dx12_reload(mats);
                drain_preview_jobs(lib, images, mats);
            }
        }
    }

    fn vtf_data(rgb: [u8; 3]) -> Vec<u8> {
        crate::content::vtf::encode_data(&image::RgbaImage::from_pixel(4, 4, image::Rgba([rgb[0], rgb[1], rgb[2], 255]))).bytes
    }

    #[test]
    fn dx12_preview_applies_wall_ground_model_copy_and_restores_ordinary_reversibly() {
        let dir = test_dir("dx12_roundtrip");
        let mats_dir = dir.join("materials/test");

        // Wall with distinct companion base, normalh and MRAO
        std::fs::write(mats_dir.join("wall.vtf"), vtf_solid([120, 120, 120, 255])).unwrap();
        std::fs::write(mats_dir.join("wall_dx.vtf"), vtf_solid([200, 80, 60, 255])).unwrap();
        std::fs::write(mats_dir.join("wall_n.vtf"), vtf_solid([128, 128, 255, 255])).unwrap();
        std::fs::write(mats_dir.join("wall_nh.vtf"), vtf_solid([140, 120, 255, 180])).unwrap();
        std::fs::write(mats_dir.join("wall_mrao.vtf"), vtf_data([220, 64, 180])).unwrap();
        std::fs::write(
            mats_dir.join("wall.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"test/wall\"\n\t\"$bumpmap\" \"test/wall_n\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"test/wall_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("wall_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"test/wall_dx\"\n\t\"$bumpmap\" \"test/wall_nh\"\n\t\"$mraotexture\" \"test/wall_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        )
        .unwrap();

        // 2-layer ground blend with layer 2 transform, bump2, layer 1 MRAO, layer 2 dev/default_mrao
        std::fs::write(mats_dir.join("dirt.vtf"), vtf_solid([90, 70, 50, 255])).unwrap();
        std::fs::write(mats_dir.join("grass.vtf"), vtf_solid([50, 140, 60, 255])).unwrap();
        std::fs::write(mats_dir.join("dirt_n.vtf"), vtf_solid([128, 128, 255, 255])).unwrap();
        std::fs::write(mats_dir.join("grass_n.vtf"), vtf_solid([132, 124, 255, 255])).unwrap();
        std::fs::write(mats_dir.join("dirt_mrao.vtf"), vtf_data([10, 210, 200])).unwrap();
        std::fs::write(
            mats_dir.join("ground.vmt"),
            "\"WorldVertexTransition\"\n{\n\t\"$basetexture\" \"test/dirt\"\n\t\"$basetexture2\" \"test/grass\"\n\t\"$bumpmap\" \"test/dirt_n\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"test/ground_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("ground_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"test/dirt\"\n\t\"$basetexture2\" \"test/grass\"\n\t\"$basetexturetransform2\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n\t\"$bumpmap\" \"test/dirt_n\"\n\t\"$bumpmap2\" \"test/grass_n\"\n\t\"$mraotexture\" \"test/dirt_mrao\"\n\t\"$mraotexture2\" \"dev/default_mrao\"\n}\n",
        )
        .unwrap();

        // Ordinary control without any DX12 companion
        std::fs::write(mats_dir.join("plain.vtf"), vtf_solid([180, 180, 180, 255])).unwrap();
        std::fs::write(mats_dir.join("plain.vmt"), "\"LightmappedGeneric\" { \"$basetexture\" \"test/plain\" }\n").unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(
            &lib.vfs,
            &[],
            &["test/wall".into(), "test/ground".into(), "test/plain".into()],
            &HashSet::new(),
            &HashSet::new(),
            true,
            None,
            &mut st,
        );
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let wall_h = lib.mats["test/wall"].clone();
        let wall_model_h = lib.model_mat("test/wall", &mut mats);
        let ground_h = lib.mats["test/ground"].clone();
        let plain_h = lib.mats["test/plain"].clone();

        let wall_ord = mats.get(&wall_h).unwrap().clone();
        let wall_model_ord = mats.get(&wall_model_h).unwrap().clone();
        let ground_ord = mats.get(&ground_h).unwrap().clone();
        let plain_ord = mats.get(&plain_h).unwrap().clone();

        // Switch to DX12 preview: handles remain stable, wall/ground/model_copy switch, plain control stays untouched.
        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Dx12);
        assert_eq!(lib.preview_applied, MaterialPreview::Dx12);
        assert_eq!(lib.supported_dx12_count(), 2);
        assert_eq!(lib.active_dx12_count(), 2);
        assert_eq!(lib.mats["test/wall"].id(), wall_h.id());
        assert_eq!(lib.mats[&format!("test/wall{MODEL_COPY}")].id(), wall_model_h.id());

        let wall_dx = mats.get(&wall_h).unwrap();
        assert_eq!(wall_dx.params.pbr.x, 1.0);
        assert_eq!(wall_dx.params.pbr.y, 1.0);
        assert_eq!(wall_dx.params.extra.x, 1.0);
        assert_ne!(wall_dx.tex1.id(), wall_ord.tex1.id(), "companion base texture must be bound");
        assert_ne!(wall_dx.tex3.id(), wall_ord.tex3.id(), "companion normalh must replace stock bump");
        assert_ne!(wall_dx.tex6.id(), lib.default_mrao.id(), "real MRAO must be bound in tex6");
        assert_ne!(wall_dx.tex6.id(), lib.white.id());

        let wall_model_dx = mats.get(&wall_model_h).unwrap();
        assert_eq!(wall_model_dx.params.xf1a.w, 1.0);
        assert_eq!(wall_model_dx.params.pbr.x, 1.0);
        assert_eq!(wall_model_dx.tex6.id(), wall_dx.tex6.id());

        let ground_dx = mats.get(&ground_h).unwrap();
        assert_eq!(ground_dx.params.pbr.x, 1.0);
        assert_eq!(ground_dx.params.pbr.y, 1.0);
        assert_eq!(ground_dx.params.pbr.z, 1.0, "layer 2 bump must be active");
        assert_eq!(ground_dx.params.flags.z, 1.0, "2-layer WVT blend flag must stay active");
        assert!((ground_dx.params.xf2a.x - 2.0).abs() < 1e-5, "layer 2 UV transform must be applied");
        assert_ne!(ground_dx.tex6.id(), lib.default_mrao.id(), "layer 1 MRAO must be bound");
        assert_ne!(ground_dx.tex7.id(), lib.white.id(), "layer 2 bump must be bound");
        assert_eq!(ground_dx.tex8.id(), lib.default_mrao.id(), "dev/default_mrao binds neutral default");

        let plain_dx = mats.get(&plain_h).unwrap();
        assert!(wf_mat_same(plain_dx, &plain_ord), "ordinary control must remain completely unchanged");

        // Turn material_relief OFF while in DX12 preview: companion base + MRAO stay, bump + shine turn off.
        set_relief(&mut lib, &mut images, &mut mats, false);
        let wall_no_rel = mats.get(&wall_h).unwrap();
        assert_eq!(wall_no_rel.params.pbr.x, 1.0);
        assert_eq!(wall_no_rel.params.pbr.y, 0.0);
        assert_eq!(wall_no_rel.params.extra.x, 0.0);
        assert_eq!(wall_no_rel.tex3.id(), lib.white.id());
        assert_ne!(wall_no_rel.tex1.id(), wall_ord.tex1.id(), "companion color stays with relief off");
        assert_ne!(wall_no_rel.tex6.id(), lib.default_mrao.id(), "MRAO stays bound for AO with relief off");
        let ground_no_rel = mats.get(&ground_h).unwrap();
        assert_eq!(ground_no_rel.params.pbr.y, 0.0);
        assert_eq!(ground_no_rel.params.pbr.z, 0.0);
        assert_eq!(ground_no_rel.tex7.id(), lib.white.id());

        // Turn material_relief back ON while in DX12 preview: bumps reload and re-enable.
        set_relief(&mut lib, &mut images, &mut mats, true);
        lib.ensure_dx12_up_to_date(&mut mats);
        drain_preview_jobs(&mut lib, &mut images, &mut mats);
        assert_eq!(mats.get(&wall_h).unwrap().params.pbr.y, 1.0);
        assert_eq!(mats.get(&wall_h).unwrap().params.extra.x, 1.0);
        assert_eq!(mats.get(&ground_h).unwrap().params.pbr.z, 1.0);

        // Switch back to Ordinary: exact restoration even if companion VMTs are gone from disk.
        std::fs::remove_file(mats_dir.join("wall_pbr.vmt")).unwrap();
        std::fs::remove_file(mats_dir.join("ground_pbr.vmt")).unwrap();
        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Ordinary);
        assert_eq!(lib.preview_applied, MaterialPreview::Ordinary);
        assert_eq!(lib.active_dx12_count(), 0);
        assert!(wf_mat_same(mats.get(&wall_h).unwrap(), &wall_ord));
        assert!(wf_mat_same(mats.get(&wall_model_h).unwrap(), &wall_model_ord));
        assert!(wf_mat_same(mats.get(&ground_h).unwrap(), &ground_ord));
        assert!(wf_mat_same(mats.get(&plain_h).unwrap(), &plain_ord));

        // Repeated toggle back to DX12 still works from cached specs without re-reading removed VMTs.
        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Dx12);
        assert_eq!(mats.get(&wall_h).unwrap().params.pbr.x, 1.0);
        assert_eq!(mats.get(&ground_h).unwrap().params.pbr.x, 1.0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dx12_preview_fails_closed_on_corrupt_companion_vtf_and_converges_late_loose_batches() {
        let dir = test_dir("dx12_corrupt_and_late");
        let mats_dir = dir.join("materials/test");

        std::fs::write(mats_dir.join("bad.vtf"), vtf_solid([100, 150, 200, 255])).unwrap();
        std::fs::write(mats_dir.join("bad_mrao.vtf"), b"NOT_A_VTF").unwrap();
        std::fs::write(
            mats_dir.join("bad.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/bad\" \">=DX120\" { \"$fallbackmaterial\" \"test/bad_pbr\" } }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("bad_pbr.vmt"),
            "\"PBR_Brush\" { \"$basetexture\" \"test/bad\" \"$mraotexture\" \"test/bad_mrao\" }\n",
        )
        .unwrap();

        std::fs::write(mats_dir.join("late.vtf"), vtf_solid([80, 120, 160, 255])).unwrap();
        std::fs::write(mats_dir.join("late_mrao.vtf"), vtf_data([180, 90, 220])).unwrap();
        std::fs::write(
            mats_dir.join("late.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/late\" \">=DX120\" { \"$fallbackmaterial\" \"test/late_pbr\" } }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("late_pbr.vmt"),
            "\"PBR_Brush\" { \"$basetexture\" \"test/late\" \"$mraotexture\" \"test/late_mrao\" }\n",
        )
        .unwrap();

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let b1 = scene::build_assets(&lib.vfs, &[], &["test/bad".into()], &HashSet::new(), &HashSet::new(), true, None, &mut st);
        lib.upload(b1, &mut images, &mut meshes, &mut mats);

        let bad_h = lib.mats["test/bad"].clone();
        let bad_ord = mats.get(&bad_h).unwrap().clone();

        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Dx12);
        assert!(wf_mat_same(mats.get(&bad_h).unwrap(), &bad_ord), "corrupt companion MRAO must fail closed to ordinary");
        assert_ne!(mats.get(&bad_h).unwrap().tex1.id(), lib.checker.id());
        assert_eq!(lib.active_dx12_count(), 0);

        // Late loose batch arriving while DX12 preview is active automatically upgrades to DX12.
        let b_late = scene::build_assets(&lib.vfs, &[], &["test/late".into()], &lib.have_mats(), &lib.have_tex(), true, None, &mut st);
        lib.upload_loose(b_late, &mut images, &mut meshes, &mut mats);
        assert!(lib.preview_busy());
        drain_preview_jobs(&mut lib, &mut images, &mut mats);
        let late_h = lib.mats["test/late"].clone();
        assert_eq!(mats.get(&late_h).unwrap().params.pbr.x, 1.0);
        assert_ne!(mats.get(&late_h).unwrap().tex6.id(), lib.default_mrao.id());

        // Dropping the last handle and running drop_loose cleans up loose preview cache entries too.
        drop(late_h);
        lib.drop_loose();
        assert!(!lib.dx12_specs.contains_key("test/late"));
        assert!(!lib.ordinary_backup.contains_key("test/late"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dx12_preview_carries_parallax_params_respects_relief_toggle_and_restores_ordinary() {
        let dir = test_dir("dx12_parallax");
        let mats_dir = dir.join("materials/test");

        let flat_n = image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]));
        let varying_h = [24u8, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232];
        let const_h = [180u8; 16];
        let nh_var = crate::content::vtf::encode_normal_map(&flat_n, false, Some(&varying_h)).bytes;
        let nh_const = crate::content::vtf::encode_normal_map(&flat_n, false, Some(&const_h)).bytes;

        std::fs::write(mats_dir.join("par.vtf"), vtf_solid([150, 120, 100, 255])).unwrap();
        std::fs::write(mats_dir.join("par_nh.vtf"), &nh_var).unwrap();
        std::fs::write(mats_dir.join("flat_nh.vtf"), &nh_const).unwrap();
        std::fs::write(mats_dir.join("par_mrao.vtf"), vtf_data([0, 180, 240])).unwrap();

        std::fs::write(
            mats_dir.join("par.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/par\" \">=DX120\" { \"$fallbackmaterial\" \"test/par_pbr\" } }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("par_pbr.vmt"),
            "\"PBR_Brush\" { \"$basetexture\" \"test/par\" \"$bumpmap\" \"test/par_nh\" \"$mraotexture\" \"test/par_mrao\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" \"$parallaxcenter\" \"0.5\" }\n",
        )
        .unwrap();

        std::fs::write(
            mats_dir.join("flat.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/par\" \">=DX120\" { \"$fallbackmaterial\" \"test/flat_pbr\" } }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("flat_pbr.vmt"),
            "\"PBR_Brush\" { \"$basetexture\" \"test/par\" \"$bumpmap\" \"test/flat_nh\" \"$mraotexture\" \"test/par_mrao\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" \"$parallaxcenter\" \"0.5\" }\n",
        )
        .unwrap();

        std::fs::write(
            mats_dir.join("cut.vmt"),
            "\"LightmappedGeneric\" { \"$basetexture\" \"test/par\" \">=DX120\" { \"$fallbackmaterial\" \"test/cut_pbr\" } }\n",
        )
        .unwrap();
        std::fs::write(
            mats_dir.join("cut_pbr.vmt"),
            "\"PBR_Brush\" { \"$basetexture\" \"test/par\" \"$bumpmap\" \"test/par_nh\" \"$mraotexture\" \"test/par_mrao\" \"$alphatest\" \"1\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n",
        )
        .unwrap();
        // two-layer blends: the height mask in motion.w names the layers whose alpha is a height
        for (name, b1, b2) in [("mix1", "par_nh", "flat_nh"), ("mix2", "flat_nh", "par_nh")] {
            std::fs::write(
                mats_dir.join(format!("{name}.vmt")),
                format!("\"WorldVertexTransition\" {{ \"$basetexture\" \"test/par\" \"$basetexture2\" \"test/par\" \">=DX120\" {{ \"$fallbackmaterial\" \"test/{name}_pbr\" }} }}\n"),
            )
            .unwrap();
            std::fs::write(
                mats_dir.join(format!("{name}_pbr.vmt")),
                format!("\"PBR_Brush\" {{ \"$basetexture\" \"test/par\" \"$basetexture2\" \"test/par\" \"$bumpmap\" \"test/{b1}\" \"$bumpmap2\" \"test/{b2}\" \"$mraotexture\" \"test/par_mrao\" \"$mraotexture2\" \"test/par_mrao\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.02\" \"$parallaxcenter\" \"0.4\" }}\n"),
            )
            .unwrap();
        }

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        lib.relief_applied = true;
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(
            &lib.vfs,
            &[],
            &["test/par".into(), "test/flat".into(), "test/cut".into(), "test/mix1".into(), "test/mix2".into()],
            &HashSet::new(),
            &HashSet::new(),
            true,
            None,
            &mut st,
        );
        lib.upload(batch, &mut images, &mut meshes, &mut mats);

        let par_h = lib.mats["test/par"].clone();
        let par_model_h = lib.model_mat("test/par", &mut mats);
        let flat_h = lib.mats["test/flat"].clone();
        let cut_h = lib.mats["test/cut"].clone();
        let mix1_h = lib.mats["test/mix1"].clone();
        let mix2_h = lib.mats["test/mix2"].clone();
        let par_ord = mats.get(&par_h).unwrap().clone();
        let par_model_ord = mats.get(&par_model_h).unwrap().clone();

        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Dx12);
        let par_dx = mats.get(&par_h).unwrap();
        assert_eq!(par_dx.params.pbr.x, 1.0);
        assert_eq!(par_dx.params.pbr.y, 1.0);
        assert_eq!(par_dx.params.extra.x, 1.0);
        assert!((par_dx.params.pbr.w - 0.03).abs() < 1e-6);
        assert!((par_dx.params.anim.w - 0.5).abs() < 1e-6);

        let par_model_dx = mats.get(&par_model_h).unwrap();
        assert_eq!(par_model_dx.params.xf1a.w, 1.0);
        assert!((par_model_dx.params.pbr.w - 0.03).abs() < 1e-6);
        assert!((par_model_dx.params.anim.w - 0.5).abs() < 1e-6);

        // Constant-alpha and alpha-tested companions stay active DX12 but flat (pbr.w == 0, anim.w == 0).
        let flat_dx = mats.get(&flat_h).unwrap();
        assert_eq!(flat_dx.params.pbr.x, 1.0);
        assert_eq!(flat_dx.params.pbr.w, 0.0);
        assert_eq!(flat_dx.params.anim.w, 0.0);
        let cut_dx = mats.get(&cut_h).unwrap();
        assert_eq!(cut_dx.params.pbr.x, 1.0);
        assert_eq!(cut_dx.params.pbr.w, 0.0);
        assert_eq!(cut_dx.params.anim.w, 0.0);
        assert_eq!(par_dx.params.motion.w, 1.0, "a single layer marks only layer 1");
        for (h, mask) in [(&mix1_h, 1.0), (&mix2_h, 2.0)] {
            let m = mats.get(h).unwrap();
            assert_eq!(m.params.flags.z, 1.0, "two-layer blend");
            assert_eq!(m.params.pbr.z, 1.0, "layer 2 normal map bound");
            assert!((m.params.pbr.w - 0.02).abs() < 1e-6);
            assert!((m.params.anim.w - 0.4).abs() < 1e-6);
            assert_eq!(m.params.motion.w, mask);
        }

        // Disabling material_relief disables parallax immediately on both brush and model copy.
        set_relief(&mut lib, &mut images, &mut mats, false);
        for h in [&par_h, &par_model_h, &mix1_h] {
            let m = mats.get(h).unwrap();
            assert_eq!(m.params.pbr.x, 1.0);
            assert_eq!(m.params.pbr.y, 0.0);
            assert_eq!(m.params.pbr.w, 0.0);
            assert_eq!(m.params.anim.w, 0.0);
            assert_eq!(m.params.motion.w, 0.0);
            assert_eq!(m.params.extra.x, 0.0);
            assert_eq!(m.tex3.id(), lib.white.id());
        }

        // Re-enabling material_relief restores parallax params.
        set_relief(&mut lib, &mut images, &mut mats, true);
        lib.ensure_dx12_up_to_date(&mut mats);
        drain_preview_jobs(&mut lib, &mut images, &mut mats);
        for h in [&par_h, &par_model_h] {
            let m = mats.get(h).unwrap();
            assert_eq!(m.params.pbr.y, 1.0);
            assert!((m.params.pbr.w - 0.03).abs() < 1e-6);
            assert!((m.params.anim.w - 0.5).abs() < 1e-6);
        }
        let m = mats.get(&mix1_h).unwrap();
        assert!((m.params.pbr.w - 0.02).abs() < 1e-6);
        assert_eq!(m.params.motion.w, 1.0);

        // Switching back to Ordinary restores exact original materials.
        set_preview(&mut lib, &mut images, &mut mats, MaterialPreview::Ordinary);
        assert!(wf_mat_same(mats.get(&par_h).unwrap(), &par_ord));
        assert!(wf_mat_same(mats.get(&par_model_h).unwrap(), &par_model_ord));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
