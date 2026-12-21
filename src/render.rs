//! The map material and the conversion of CPU meshes and textures into Bevy assets.

use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::reflect::TypePath;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension,
    TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::scene::MeshCpu;
use crate::texture::{GpuFormat, TexData};

#[derive(ShaderType, Clone, Copy, Debug, Default, PartialEq)]
pub struct WfParams {
    pub tint: Vec4,
    pub xf1a: Vec4,
    pub xf1b: Vec4,
    pub xf2a: Vec4,
    pub xf2b: Vec4,
    pub flags: Vec4,
    /// x: 1 = relief map in tex3, y: detail scale over the base (0 = no detail), z: detail blend factor,
    /// w: shine ($envmap strength, 0 = matte)
    pub extra: Vec4,
    /// x, y: the base picture scrolls this many widths a second along u and v; z: turns this many degrees a
    /// second about its middle (own materials' Proxies); w (DX12 preview): which normal map alphas are parallax
    /// heights, 1 = layer 1 (tex3), 2 = layer 2 (tex7), 3 = both
    pub motion: Vec4,
    /// x: frames stacked in the base texture (1 = still), y: frames a second,
    /// z: shine mask source (0 = none, 1 = tex3 alpha, 2 = tex1 alpha, 3 = 1 - tex1 alpha, 4 = tex5),
    /// w: DX12 PBR parallax center in [0, 1] when `pbr.w > 0` (0 otherwise)
    pub anim: Vec4,
    /// DX12 PBR preview parameters:
    /// x: 1 = DX12 PBR preview active (0 = ordinary stock shading),
    /// y: 1 = relief and shine stage enabled (`settings.material_relief`), 0 = color + AO only,
    /// z: 1 = layer 2 normal map bound in tex7 (2-layer `PBR_Brush` blend with relief on),
    /// w: DX12 PBR parallax depth in UV space (> 0 = opaque POM on the heights `motion.w` names, `anim.w` center; 0 = flat)
    pub pbr: Vec4,
    /// `$blendmodulatetexture` (tex9) read at (u, v, 1)·xyz of these two rows; `bma.w` 1 = on (`heightmix`)
    pub bma: Vec4,
    pub bmb: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone, Debug)]
pub struct WfMaterial {
    #[uniform(0)]
    pub params: WfParams,
    #[texture(1)]
    #[sampler(2)]
    pub tex1: Handle<Image>,
    #[texture(3)]
    #[sampler(4)]
    pub tex2: Handle<Image>,
    /// Game-light data and lightmap atlas, the same for every material (lit.rs).
    #[storage(5, read_only)]
    pub lit: Handle<bevy::render::storage::ShaderBuffer>,
    #[texture(6, dimension = "2d_array")]
    #[sampler(7)]
    pub lightmap: Handle<Image>,
    /// The build areas the view dims around (cordon.rs), the same for every material.
    #[storage(8, read_only)]
    pub dim: Handle<bevy::render::storage::ShaderBuffer>,
    /// Relief (normal) map, uploaded linear; white when the material has none.
    #[texture(9)]
    #[sampler(10)]
    pub tex3: Handle<Image>,
    /// Detail texture ($detail); white when none.
    #[texture(11)]
    #[sampler(12)]
    pub tex4: Handle<Image>,
    /// Separate reflection mask ($envmapmask), uploaded linear; white when none.
    #[texture(13)]
    #[sampler(14)]
    pub tex5: Handle<Image>,
    /// DX12 preview layer 1 MRAO map (linear R=metal, G=roughness, B=AO); default neutral when unused.
    #[texture(15)]
    pub tex6: Handle<Image>,
    /// DX12 preview layer 2 normal map (linear, 2-layer `PBR_Brush`); white when unused.
    #[texture(16)]
    pub tex7: Handle<Image>,
    /// DX12 preview layer 2 MRAO map (linear, 2-layer `PBR_Brush`); default neutral when unused.
    #[texture(17)]
    pub tex8: Handle<Image>,
    /// Blend modulation texture (linear, red = half width of the turn, green = where it turns); white when unused.
    #[texture(18)]
    pub tex9: Handle<Image>,
    pub mode: AlphaMode,
}

impl Material for WfMaterial {
    fn fragment_shader() -> ShaderRef {
        concat!("embedded://", env!("CARGO_CRATE_NAME"), "/wf.wgsl").into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        concat!("embedded://", env!("CARGO_CRATE_NAME"), "/wf_prepass.wgsl").into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.mode
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // foliage cards and thin props are single planes; Source draws $nocull for them
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub fn sampler() -> ImageSampler {
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    })
}

pub fn make_image(t: TexData) -> Image {
    let fmt = match (t.format, t.linear) {
        (GpuFormat::Bc1, false) => TextureFormat::Bc1RgbaUnormSrgb,
        (GpuFormat::Bc1, true) => TextureFormat::Bc1RgbaUnorm,
        (GpuFormat::Bc2, false) => TextureFormat::Bc2RgbaUnormSrgb,
        (GpuFormat::Bc2, true) => TextureFormat::Bc2RgbaUnorm,
        (GpuFormat::Bc3, false) => TextureFormat::Bc3RgbaUnormSrgb,
        (GpuFormat::Bc3, true) => TextureFormat::Bc3RgbaUnorm,
        (GpuFormat::Bc4, _) => TextureFormat::Bc4RUnorm,
        (GpuFormat::Bc5, _) => TextureFormat::Bc5RgUnorm,
        (GpuFormat::Rgba8, false) => TextureFormat::Rgba8UnormSrgb,
        (GpuFormat::Rgba8, true) => TextureFormat::Rgba8Unorm,
    };
    let mut img = Image::new_uninit(
        Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
        TextureDimension::D2,
        fmt,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.mip_level_count = t.mip_count.max(1);
    img.data = Some(t.data);
    img.sampler = sampler();
    img
}

pub fn make_mesh(m: MeshCpu) -> (Mesh, Aabb) {
    make_mesh_with(m, RenderAssetUsages::RENDER_WORLD)
}

/// World brush meshes keep a CPU copy: the game-light view re-cuts them along the compiled faces.
pub fn make_world_mesh(m: MeshCpu) -> (Mesh, Aabb) {
    make_mesh_with(m, RenderAssetUsages::default())
}

fn make_mesh_with(m: MeshCpu, usage: RenderAssetUsages) -> (Mesh, Aabb) {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for p in &m.pos {
        let v = Vec3::from_array(*p);
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if m.pos.is_empty() {
        lo = Vec3::ZERO;
        hi = Vec3::ZERO;
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, usage);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, m.pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, m.nrm);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, m.uv);
    if let Some(c) = m.color {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
    }
    mesh.insert_indices(Indices::U32(m.idx));
    (mesh, Aabb::from_min_max(lo, hi))
}
