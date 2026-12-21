//! Static model instances use Bevy's indirect mesh batches. The editor keeps one
//! transform and pick target per placement, even when the GPU draws them together.
use std::any::TypeId;
use std::collections::HashMap;

use bevy::camera::{
    CameraUpdateSystems,
    visibility::{RenderLayers, VisibilitySystems},
};
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::pbr::{RenderGpuCulledEntities, RenderMeshInstances, collect_gpu_culled_meshes};
use bevy::prelude::*;
use bevy::render::{
    Render, RenderApp, RenderSystems,
    batching::gpu_preprocessing::GpuPreprocessingSupport,
    occlusion_culling::OcclusionCulling,
    view::{RenderShadowMapVisibleEntities, RenderVisibleEntities},
};

use crate::{MainCam, render::WfMaterial};

pub struct MapRendering;
mod tiles;

#[derive(Component)]
pub struct StaticPart;

#[derive(Resource)]
struct Options {
    gpu_only: bool,
    gpu_batching: bool,
    occlusion: bool,
    tiles: bool,
}

impl Plugin for MapRendering {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            clip_depth
                .after(CameraUpdateSystems)
                .before(VisibilitySystems::UpdateFrusta),
        );
    }

    fn finish(&self, app: &mut App) {
        let supported = app.get_sub_app(RenderApp).is_some_and(|r| {
            r.world()
                .get_resource::<GpuPreprocessingSupport>()
                .is_some_and(|s| s.is_culling_supported())
                && matches!(
                    r.world().get_resource::<RenderMeshInstances>(),
                    Some(RenderMeshInstances::GpuBuilding(_))
                )
        });
        // With many views it costs more to feed all instances to every depth
        // pass. Keep CPU rejection ahead of the indirect batches by default.
        let gpu_only = supported && std::env::var("WF_GPU_ONLY").as_deref() == Ok("1");
        let occlusion = supported && std::env::var("WF_OCCLUSION").as_deref() == Ok("1");
        let tiles = !gpu_only && std::env::var("WF_TILES").as_deref() != Ok("0");
        if gpu_only {
            app.sub_app_mut(RenderApp).add_systems(
                Render,
                seed_views
                    .in_set(RenderSystems::PrepareMeshes)
                    .after(collect_gpu_culled_meshes),
            );
        }
        app.insert_resource(Options {
            gpu_only,
            gpu_batching: supported,
            occlusion,
            tiles,
        });
        if tiles {
            tiles::install(app);
        }
        if std::env::var("WF_OCCLUSION").as_deref() != Ok("0") {
            app.add_systems(PostUpdate, enable_depth.before(CameraUpdateSystems));
        }
        crate::wlog!(
            "GPU: пакетная отрисовка {supported}, отбор только на GPU {gpu_only}, пирамида глубины {occlusion}, отсечение по стенам {tiles}"
        );
    }
}

pub fn gpu_only(world: &World) -> bool {
    world.get_resource::<Options>().is_some_and(|o| o.gpu_only)
}

pub fn instance_material(m: &WfMaterial) -> bool {
    matches!(m.mode, AlphaMode::Opaque | AlphaMode::Mask(_))
        && m.params.motion.truncate() == Vec3::ZERO
        && m.params.anim.x <= 1.0
}

fn enable_depth(
    mut commands: Commands,
    options: Res<Options>,
    lit: Res<crate::lit::Lit>,
    cams: Query<(Entity, Has<DepthPrepass>), With<MainCam>>,
) {
    for (cam, enabled) in &cams {
        let want = options.occlusion || lit.mode == crate::lit::Mode::Fast;
        if enabled != want {
            if want {
                commands.entity(cam).insert(DepthPrepass);
                if options.occlusion {
                    commands.entity(cam).insert(OcclusionCulling);
                }
            } else {
                commands.entity(cam).remove::<DepthPrepass>();
            }
        }
    }
}

// Bevy 0.19 submits only the changes to the GPU instance list. A minimap,
// shot camera or shadow cascade created after the map needs the existing entries too.
fn seed_views(
    gpu: Res<RenderGpuCulledEntities>,
    mut views: Query<
        (Option<&RenderLayers>, &mut RenderVisibleEntities),
        Added<RenderVisibleEntities>,
    >,
    mut lights: Query<(Option<&RenderLayers>, &mut RenderShadowMapVisibleEntities)>,
) {
    if gpu.entities.is_empty() {
        return;
    }
    let seed = |view: &mut RenderVisibleEntities, mask: Option<&RenderLayers>| {
        if mask.is_some_and(|m| !m.intersects(&RenderLayers::default())) {
            return;
        }
        let meshes = view.classes.entry(TypeId::of::<Mesh3d>()).or_default();
        if meshes.entities_gpu_culling.len() == gpu.entities.len() {
            return;
        }
        for (&id, layers) in gpu.entities.iter() {
            if mask.is_none_or(|m| m.intersects(layers))
                && meshes
                    .entities_gpu_culling
                    .insert(id, Entity::PLACEHOLDER)
                    .is_none()
            {
                meshes.add_entity((Entity::PLACEHOLDER, id));
            }
        }
        meshes.sort_added_entities();
    };
    for (mask, mut view) in &mut views {
        seed(&mut view, mask);
    }
    for (mask, mut light) in &mut lights {
        for view in light.subviews.values_mut() {
            seed(view, mask);
        }
    }
}

// The map shader discards fragments beyond farz. An opaque depth-only pass
// doesn't run that shader, so it must clip at the same plane or it hides the sky.
fn depth_terms(near: f32, far: Option<f32>) -> (f32, f32) {
    let Some(far) = far.filter(|d| d.is_finite() && *d > near) else {
        return (0.0, near);
    };
    let scale = near / (far - near);
    (scale, far * scale)
}

fn clip_depth(
    lit: Res<crate::lit::Lit>,
    mut cams: Query<(&mut Camera, &Projection), With<MainCam>>,
) {
    for (mut camera, projection) in &mut cams {
        let Projection::Perspective(p) = projection else {
            continue;
        };
        let far = lit.farz.filter(|_| lit.mode != crate::lit::Mode::Flat);
        let (a, b) = depth_terms(p.near, far);
        let m = &mut camera.bypass_change_detection().computed.clip_from_view;
        m.z_axis.z = a;
        m.w_axis.z = b;
    }
}

/// Count compatible instance inputs on request, not GPU draw calls (the GPU
/// can discard members of a batch after submission).
pub fn stats(world: &mut World) -> serde_json::Value {
    let mut groups = HashMap::new();
    let mut parts =
        world.query_filtered::<(&Mesh3d, &MeshMaterial3d<WfMaterial>), With<StaticPart>>();
    for (mesh, mat) in parts.iter(world) {
        *groups.entry((mesh.0.id(), mat.0.id())).or_insert(0usize) += 1;
    }
    let chunks = world
        .query::<&crate::brushes::WorldChunk>()
        .iter(world)
        .count();
    let prepass = world
        .query_filtered::<Entity, (With<MainCam>, With<DepthPrepass>)>()
        .iter(world)
        .next()
        .is_some();
    serde_json::json!({
        "gpu_instances": world.get_resource::<Options>().is_some_and(|o| o.gpu_batching),
        "gpu_only": gpu_only(world),
        "prepass": prepass,
        "gpu_occlusion": world.get_resource::<Options>().is_some_and(|o| o.occlusion),
        "tiles": world.get_resource::<Options>().is_some_and(|o| o.tiles),
        "rejected": tiles::rejected(world),
        "parts": groups.values().sum::<usize>(),
        "mesh_material_pairs": groups.len(),
        "shared_parts": groups.values().filter(|&&n| n > 1).sum::<usize>(),
        "world_chunks": chunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_camera_gets_existing_instances_but_not_the_outline_layer() {
        let mut app = App::new();
        let model = app.world_mut().spawn_empty().id();
        let mut gpu = RenderGpuCulledEntities::default();
        gpu.entities.insert(model.into(), RenderLayers::default());
        app.insert_resource(gpu).add_systems(Update, seed_views);
        let map = app.world_mut().spawn(RenderVisibleEntities::default()).id();
        let mask = app
            .world_mut()
            .spawn((RenderVisibleEntities::default(), RenderLayers::layer(7)))
            .id();
        app.update();
        app.update();
        let meshes = &app
            .world()
            .get::<RenderVisibleEntities>(map)
            .unwrap()
            .classes[&TypeId::of::<Mesh3d>()];
        assert_eq!(meshes.entities_gpu_culling.len(), 1);
        assert_eq!(meshes.added_entities.len(), 1);
        assert!(
            app.world()
                .get::<RenderVisibleEntities>(mask)
                .unwrap()
                .classes
                .is_empty()
        );
    }

    #[test]
    fn reverse_depth_matches_the_fog_cut_and_restores_infinite_view() {
        let (a, b) = depth_terms(4.0, Some(4352.0));
        let z = |d: f32| b / d - a;
        assert!((z(4.0) - 1.0).abs() < 1e-6);
        assert!(z(4351.0) > 0.0 && z(4353.0) < 0.0);
        for far in [None, Some(-1.0), Some(4.0), Some(f32::NAN)] {
            assert_eq!(depth_terms(4.0, far), (0.0, 4.0));
        }
    }
}
