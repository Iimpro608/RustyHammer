//! Outline around selected models, drawn around the silhouette of the whole selection.
//!
//! Selected meshes get a twin on [`MASK_LAYER`] drawn flat white (alpha-tested like the original, so tree
//! cards cut out their leaves) by a camera that follows the main one into a mask texture. A full-window
//! UI node then paints a ring where the mask is empty but something within a few pixels is not, so a
//! tree gets one line around its crown instead of a line around every card. Large selections keep only
//! the boxes.

use std::collections::HashMap;

use bevy::asset::embedded_asset;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::NotShadowCaster;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureFormat};
use bevy::shader::ShaderRef;
use bevy::ui_render::prelude::{MaterialNode, UiMaterial, UiMaterialPlugin};

use crate::editor::{Ents, Selection, ViewState};
use crate::render::{WfMaterial, WfParams};
use crate::MainCam;

/// Selections larger than this are outlined by boxes only.
pub const MAX_OUTLINED: usize = 400;
const MASK_LAYER: usize = 30;
/// Ring width in window pixels.
const WIDTH: f32 = 2.5;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct MaskMaterial {
    #[uniform(0)]
    pub params: WfParams,
    #[texture(1)]
    #[sampler(2)]
    pub tex1: Handle<Image>,
}

impl Material for MaskMaterial {
    fn fragment_shader() -> ShaderRef {
        concat!("embedded://", env!("CARGO_CRATE_NAME"), "/outline_mask.wgsl").into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct EdgeMaterial {
    /// rgb + alpha of the ring.
    #[uniform(0)]
    pub color: LinearRgba,
    /// x: width in mask pixels.
    #[uniform(0)]
    pub width: Vec4,
    #[texture(1)]
    #[sampler(2)]
    pub mask: Handle<Image>,
}

impl UiMaterial for EdgeMaterial {
    fn fragment_shader() -> ShaderRef {
        concat!("embedded://", env!("CARGO_CRATE_NAME"), "/outline_edge.wgsl").into()
    }
}

#[derive(Component)]
pub struct OutlineTwin;

#[derive(Component)]
pub(crate) struct MaskCam;

#[derive(Component)]
struct EdgeNode;

#[derive(Resource, Default)]
struct Outlined {
    /// Entity id → the root it was built for and its twins.
    by_id: HashMap<u64, (Entity, Vec<Entity>)>,
    /// One mask material per model material, so cut-outs match.
    mats: HashMap<AssetId<WfMaterial>, Handle<MaskMaterial>>,
    mask: Option<(Handle<Image>, UVec2)>,
    edge: Option<Handle<EdgeMaterial>>,
}

pub fn add(app: &mut App) {
    embedded_asset!(app, "outline_mask.wgsl");
    embedded_asset!(app, "outline_edge.wgsl");
    app.add_plugins((MaterialPlugin::<MaskMaterial>::default(), UiMaterialPlugin::<EdgeMaterial>::default()))
        .init_resource::<Outlined>()
        .add_systems(PostUpdate, (sync, follow).chain());
}

/// Keeps the mask the size of the main view, its camera on the main camera's lens, and shows the ring
/// only while something is outlined.
fn follow(world: &mut World) {
    let (main, size, proj) = {
        let mut q = world.query_filtered::<(Entity, &Camera, &Projection), With<MainCam>>();
        let Ok((e, cam, proj)) = q.single(world) else { return };
        let Some(size) = cam.physical_target_size() else { return };
        (e, size, proj.clone())
    };
    let have = world.resource::<Outlined>().mask.clone();
    match have {
        Some((_, s)) if s == size => {}
        _ => {
            let img = Image::new_target_texture(size.x.max(1), size.y.max(1), TextureFormat::Rgba8Unorm, None);
            let h = world.resource_mut::<Assets<Image>>().add(img);
            world.resource_mut::<Outlined>().mask = Some((h.clone(), size));
            let mut q = world.query_filtered::<Entity, With<MaskCam>>();
            let cams: Vec<Entity> = q.iter(world).collect();
            if cams.is_empty() {
                world.spawn((
                        Camera3d::default(),
                        Camera { order: -1, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
                        proj.clone(),
                        Tonemapping::None,
                        Msaa::Off,
                        RenderTarget::Image(h.clone().into()),
                        RenderLayers::layer(MASK_LAYER),
                        Transform::IDENTITY,
                        MaskCam,
                        ChildOf(main),
                    ));
            } else {
                for c in cams {
                    world.entity_mut(c).insert(RenderTarget::Image(h.clone().into()));
                }
            }
            let edge = world.resource::<Outlined>().edge.clone();
            match edge {
                Some(m) => {
                    if let Some(mut mat) = world.resource_mut::<Assets<EdgeMaterial>>().get_mut(&m) {
                        mat.mask = h.clone();
                    }
                }
                None => {
                    let m = world.resource_mut::<Assets<EdgeMaterial>>().add(EdgeMaterial {
                        color: LinearRgba::rgb(1.0, 0.72, 0.25),
                        width: Vec4::new(WIDTH, 0.0, 0.0, 0.0),
                        mask: h.clone(),
                    });
                    world.resource_mut::<Outlined>().edge = Some(m.clone());
                    world.spawn((
                        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
                        MaterialNode(m),
                        bevy::ui::UiTargetCamera(main),
                        Pickable::IGNORE,
                        Visibility::Hidden,
                        EdgeNode,
                    ));
                }
            }
        }
    }
    let active = !world.resource::<Outlined>().by_id.is_empty();
    let mut q = world.query_filtered::<(&mut Projection, &mut Camera), With<MaskCam>>();
    for (mut p, mut c) in q.iter_mut(world) {
        let same = match (&*p, &proj) {
            (Projection::Perspective(a), Projection::Perspective(b)) => a.fov == b.fov && a.near == b.near && a.far == b.far && a.aspect_ratio == b.aspect_ratio,
            _ => false,
        };
        if !same {
            *p = proj.clone();
        }
        if c.is_active != active {
            c.is_active = active;
        }
    }
    let vis = if active { Visibility::Inherited } else { Visibility::Hidden };
    let mut q = world.query_filtered::<&mut Visibility, With<EdgeNode>>();
    for mut v in q.iter_mut(world) {
        if *v != vis {
            *v = vis;
        }
    }
}

fn mask_for(world: &mut World, src: &Handle<WfMaterial>) -> Option<Handle<MaskMaterial>> {
    if let Some(h) = world.resource::<Outlined>().mats.get(&src.id()) {
        return Some(h.clone());
    }
    let m = world.resource::<Assets<WfMaterial>>().get(src)?.clone();
    let h = world.resource_mut::<Assets<MaskMaterial>>().add(MaskMaterial { params: m.params, tex1: m.tex1 });
    world.resource_mut::<Outlined>().mats.insert(src.id(), h.clone());
    Some(h)
}

fn sync(world: &mut World) {
    let mut want: Vec<(u64, Entity)> = {
        let sel = world.resource::<Selection>();
        let ents = world.resource::<Ents>();
        let view = world.resource::<ViewState>();
        if sel.ids.len() > MAX_OUTLINED {
            vec![]
        } else {
            sel.ids
                .iter()
                .filter(|id| !view.hidden.contains(id) && ents.pick.get(id).is_some_and(|p| p.model.is_some()))
                .filter_map(|id| ents.roots.get(id).map(|e| (*id, *e)))
                .collect()
        }
    };
    let brushes = crate::brushes::outline_targets(world);
    if brushes.len() + want.len() <= MAX_OUTLINED {
        want.extend(brushes);
    }
    let mut have = std::mem::take(&mut world.resource_mut::<Outlined>().by_id);
    // drop twins of deselected or respawned entities
    let keep: HashMap<u64, Entity> = want.iter().copied().collect();
    have.retain(|id, (root, twins)| {
        let ok = keep.get(id) == Some(root) && world.get_entity(*root).is_ok();
        if !ok {
            for t in twins.iter() {
                if let Ok(e) = world.get_entity_mut(*t) {
                    e.despawn();
                }
            }
        }
        ok
    });
    for (id, root) in want {
        if have.contains_key(&id) {
            continue;
        }
        let meshes: Vec<(Entity, Handle<Mesh>, Handle<WfMaterial>)> = {
            let Some(children) = world.get::<Children>(root) else { continue };
            children
                .iter()
                .filter_map(|c| {
                    let mat = world.get::<MeshMaterial3d<WfMaterial>>(c)?.0.clone();
                    world.get::<Mesh3d>(c).map(|m| (c, m.0.clone(), mat))
                })
                .collect()
        };
        let mut twins = Vec::new();
        for (parent, mesh, src) in meshes {
            let Some(mat) = mask_for(world, &src) else { continue };
            twins.push(world.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::IDENTITY, NotShadowCaster, RenderLayers::layer(MASK_LAYER), OutlineTwin, ChildOf(parent))).id());
        }
        have.insert(id, (root, twins));
    }
    world.resource_mut::<Outlined>().by_id = have;
}
