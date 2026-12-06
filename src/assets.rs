//! GPU-side asset library: images, materials and models by content path, filled from [`AssetBatch`]es.
//! Models not on the map yet are loaded on demand when they are placed or previewed.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use bevy::camera::primitives::Aabb;
use bevy::prelude::*;

use crate::pick::Bvh;
use crate::render::{self, WfMaterial, WfParams};
use crate::scene::{self, AssetBatch, MatCpu, Mode, ModelInfo, TexRef};
use crate::vfs::Vfs;

pub struct ModelRt {
    pub parts: Vec<(Handle<Mesh>, Aabb, Vec<Handle<WfMaterial>>)>,
    pub info: ModelInfo,
    pub bvh: Arc<Bvh>,
}

#[derive(Resource)]
pub struct Lib {
    pub vfs: Arc<Vfs>,
    pub tex: HashMap<String, Handle<Image>>,
    pub mats: HashMap<String, Handle<WfMaterial>>,
    pub models: HashMap<String, ModelRt>,
    pub checker: Handle<Image>,
    pub white: Handle<Image>,
    /// Plain colour materials for entity markers, by RGB.
    pub stats: scene::Stats,
    /// Textures and materials first loaded for catalogue thumbnails; [`Lib::drop_loose`] lets them go
    /// once nothing else holds them.
    loose_tex: HashSet<String>,
    loose_mats: HashSet<String>,
    /// Value of `settings::material_relief()` last applied to loaded materials.
    pub relief_applied: bool,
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
        xf2a: Vec4::new(m.xf2[0], m.xf2[1], m.xf2[2], 0.0),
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
            },
            0.0,
        ),
    };
    (p, mode)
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
        let mut lib = Lib {
            vfs,
            tex: HashMap::new(),
            mats: HashMap::new(),
            models: HashMap::new(),
            checker,
            white,
            stats: scene::Stats::default(),
            loose_tex: HashSet::new(),
            loose_mats: HashSet::new(),
            relief_applied: crate::settings::material_relief(),
        };
        let missing = MatCpu { tex1: TexRef::White, tex2: None, tint: [1.0, 0.0, 1.0, 1.0], mode: Mode::Opaque, xf1: scene::IDENT, xf2: scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0] };
        let h = lib.make_mat(scene::MISSING_MODEL_MAT, &missing, mats);
        lib.mats.insert(scene::MISSING_MODEL_MAT.to_string(), h);
        lib
    }

    fn relief_fields(&self, m: &MatCpu) -> (Handle<Image>, f32, f32, f32) {
        let tex3 = m.bump.as_ref().and_then(|p| self.tex.get(p).cloned());
        let has_bump = tex3.is_some();
        let extra_x = if has_bump { 1.0 } else { 0.0 };
        let anim_z = match m.shine_mask {
            crate::material::ShineMask::None => 0.0,
            crate::material::ShineMask::BumpAlpha if has_bump => 1.0,
            crate::material::ShineMask::BumpAlpha => 0.0,
            crate::material::ShineMask::BaseAlpha => 2.0,
        };
        (tex3.unwrap_or_else(|| self.white.clone()), extra_x, m.shine, anim_z)
    }

    fn build_wf_mat(&self, name: &str, m: &MatCpu) -> WfMaterial {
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
        let (tex3, extra_x, extra_w, anim_z) = self.relief_fields(m);
        p.extra.x = extra_x;
        p.extra.w = extra_w;
        p.anim.z = anim_z;
        let tex4 = m.detail.as_ref().and_then(|d| self.tex.get(&d.0).cloned());
        if tex4.is_none() {
            p.extra.y = 0.0;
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
            mode,
        }
    }

    fn make_mat(&self, name: &str, m: &MatCpu, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        mats.add(self.build_wf_mat(name, m))
    }

    /// A model part's material, marked as lit per vertex. A model may use a material outside `models/`, maybe
    /// one blocks use too: it gets a marked copy of its own.
    pub fn model_mat(&mut self, name: &str, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        let Some(h) = self.mats.get(name).cloned() else { return self.mats[scene::MISSING_MODEL_MAT].clone() };
        if name.starts_with("models/") {
            return h;
        }
        let key = format!("{name}{MODEL_COPY}");
        if let Some(c) = self.mats.get(&key) {
            return c.clone();
        }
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
        for p in batch.textures.iter().map(|t| &t.0).filter(|p| !self.tex.contains_key(*p)) {
            self.loose_tex.insert(p.clone());
        }
        for n in batch.materials.iter().map(|m| &m.0).filter(|n| !self.mats.contains_key(*n)) {
            self.loose_mats.insert(n.clone());
        }
        self.upload(batch, images, meshes, mats);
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
        }
        let tex: Vec<String> = self.loose_tex.iter().filter(|p| self.tex.get(*p).is_none_or(alone)).cloned().collect();
        for p in &tex {
            self.tex.remove(p);
            self.loose_tex.remove(p);
        }
        (mats.len(), tex.len())
    }

    pub fn upload(&mut self, batch: AssetBatch, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        for (p, t) in batch.textures {
            let h = images.add(render::make_image(t));
            self.tex.insert(p, h);
        }
        for (name, m) in &batch.materials {
            let h = self.make_mat(name, m, mats);
            self.mats.insert(name.clone(), h);
        }
        for (path, entry) in batch.models {
            let mut parts = Vec::new();
            for (mesh, mat_names) in entry.parts {
                let (mesh, aabb) = render::make_mesh(mesh);
                let handles: Vec<Handle<WfMaterial>> = mat_names.iter().map(|n| self.model_mat(n, mats)).collect();
                parts.push((meshes.add(mesh), aabb, handles));
            }
            self.models.insert(path, ModelRt { parts, info: entry.info, bvh: entry.bvh });
        }
    }

    /// Loads models that are not in the library yet, on the calling thread.
    pub fn ensure(&mut self, paths: &[String], images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) {
        let need: Vec<String> = paths.iter().filter(|p| !self.models.contains_key(*p)).cloned().collect();
        if need.is_empty() {
            return;
        }
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&self.vfs, &need, &[], &self.have_mats(), &self.have_tex(), None, &mut st);
        self.upload(batch, images, meshes, mats);
    }

    /// The model-lit material `name`, loaded on the calling thread when the library does not have it yet.
    pub fn model_material(&mut self, name: &str, images: &mut Assets<Image>, meshes: &mut Assets<Mesh>, mats: &mut Assets<WfMaterial>) -> Handle<WfMaterial> {
        if !self.mats.contains_key(name) {
            let mut st = scene::Stats::default();
            let batch = scene::build_assets(&self.vfs, &[], &[name.to_string()], &self.have_mats(), &self.have_tex(), None, &mut st);
            self.upload(batch, images, meshes, mats);
        }
        self.model_mat(name, mats)
    }

    /// Re-resolves loaded materials in place when the relief/shine setting changes.
    /// Existing handles stay valid so chunks, live brushes, models and decals update at once.
    pub fn reload_materials(&mut self, images: &mut Assets<Image>, mats: &mut Assets<WfMaterial>, relief: bool) {
        crate::settings::set_material_relief(relief);
        let names: Vec<String> = self
            .mats
            .keys()
            .filter(|k| !k.starts_with("__") && !k.ends_with(MODEL_COPY))
            .cloned()
            .collect();
        if !names.is_empty() {
            let mut st = scene::Stats::default();
            let batch = scene::build_assets(&self.vfs, &[], &names, &HashSet::new(), &self.have_tex(), None, &mut st);
            for (p, t) in batch.textures {
                let h = images.add(render::make_image(t));
                self.tex.insert(p, h);
            }
            for (name, m) in &batch.materials {
                let (tex3, extra_x, extra_w, anim_z) = self.relief_fields(m);
                let copy_key = format!("{name}{MODEL_COPY}");
                for key in [name.as_str(), copy_key.as_str()] {
                    let Some(h) = self.mats.get(key) else { continue };
                    let changed = mats.get(h).is_some_and(|cur| {
                        cur.tex3.id() != tex3.id()
                            || cur.params.extra.x != extra_x
                            || cur.params.extra.w != extra_w
                            || cur.params.anim.z != anim_z
                    });
                    if changed {
                        if let Some(mut dst) = mats.get_mut(h) {
                            dst.tex3 = tex3.clone();
                            dst.params.extra.x = extra_x;
                            dst.params.extra.w = extra_w;
                            dst.params.anim.z = anim_z;
                        }
                    }
                }
            }
        }
        if !relief {
            let drop_keys: Vec<String> = self
                .tex
                .iter()
                .filter(|(k, h)| k.ends_with(scene::LINEAR) && matches!(h, Handle::Strong(a) if Arc::strong_count(a) == 1))
                .map(|(k, _)| k.clone())
                .collect();
            for k in drop_keys {
                self.tex.remove(&k);
                self.loose_tex.remove(&k);
            }
        }
        self.relief_applied = relief;
    }
}

/// Reloads materials of the open map as soon as `settings.material_relief` changes.
pub fn reload_materials_on_setting(
    set: Res<crate::settings::Settings>,
    mut lib: Option<ResMut<Lib>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<WfMaterial>>,
) {
    let Some(lib) = lib.as_mut() else { return };
    if lib.relief_applied != set.material_relief {
        lib.reload_materials(&mut images, &mut mats, set.material_relief);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_material_outside_models_gets_a_marked_copy() {
        let vfs = Arc::new(Vfs::new(&[], std::path::Path::new("no_such_game")));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        let m = || MatCpu { tex1: TexRef::White, tex2: None, tint: [1.0; 4], mode: Mode::Opaque, xf1: scene::IDENT, xf2: scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0] };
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
        let dir = std::env::temp_dir().join(format!("rh_assets_reload_{}", std::process::id()));
        let mats_dir = dir.join("materials/test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&mats_dir).unwrap();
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

        let prev_relief = crate::settings::material_relief();
        crate::settings::set_material_relief(true);

        let vfs = Arc::new(Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]));
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(vfs, &mut images, &mut meshes, &mut mats);
        let mut st = scene::Stats::default();
        let batch = scene::build_assets(&lib.vfs, &[], &["test/plain".into(), "test/bumped".into()], &HashSet::new(), &HashSet::new(), None, &mut st);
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
        lib.reload_materials(&mut images, &mut mats, false);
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
        lib.reload_materials(&mut images, &mut mats, true);
        let plain_back = mats.get(&plain_h).unwrap();
        let bump_back = mats.get(&bump_h).unwrap();
        let bump_model_back = mats.get(&bump_model_h).unwrap();
        assert_eq!(plain_back.params, plain_before);
        assert_eq!(bump_back.params, bump_before);
        assert_eq!(bump_model_back.params, bump_model_before);
        assert_ne!(bump_back.tex3.id(), lib.white.id());
        assert_eq!(bump_back.tex3.id(), bump_model_back.tex3.id());

        crate::settings::set_material_relief(prev_relief);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
