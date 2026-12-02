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

#[derive(ShaderType, Clone, Copy, Debug, Default)]
pub struct WfParams {
    pub tint: Vec4,
    pub xf1a: Vec4,
    pub xf1b: Vec4,
    pub xf2a: Vec4,
    pub xf2b: Vec4,
    pub flags: Vec4,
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
    let fmt = match t.format {
        GpuFormat::Bc1 => TextureFormat::Bc1RgbaUnormSrgb,
        GpuFormat::Bc2 => TextureFormat::Bc2RgbaUnormSrgb,
        GpuFormat::Bc3 => TextureFormat::Bc3RgbaUnormSrgb,
        GpuFormat::Bc4 => TextureFormat::Bc4RUnorm,
        GpuFormat::Bc5 => TextureFormat::Bc5RgUnorm,
        GpuFormat::Rgba8 => TextureFormat::Rgba8UnormSrgb,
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
