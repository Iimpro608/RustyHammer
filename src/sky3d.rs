//! What the game draws beyond the world, shown in the 3D view whenever the map's sky is:
//! - the 3D sky (sky_camera): the small room under the map, seen from `origin + eye / scale` by a camera of
//!   its own behind the main one, with the 2D sky and the room's own fog. The main camera then draws only
//!   the world over it, so the sky room shows wherever the world has sky;
//! - the moon or sun disc of env_sun: two additive cards on the sky as the client draws them
//!   (c_sun.h, glow_overlay.cpp). The core is `size` units across at 100 units from the eye, in
//!   `material`; the halo is 6 × `overlaysize` in `overlaymaterial`, at 0.75 of `overlaycolor` when
//!   looked at straight and gone 26° off. The game fades both when something stands in front of the
//!   centre; here the world in front simply covers them.

use std::collections::HashMap;
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{NotShadowCaster, Skybox};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use serde_json::{Value, json};

use crate::MainCam;
use crate::editor::Editor;
use crate::scene::to_bevy32;

pub const SKY_LAYER: usize = 29;
/// The disc cards stand this far from the eye: past the world, inside the far plane.
const DISC_DIST: f32 = 30000.0;
const DEFAULT_SPRITE: &str = "sprites/light_glow02_add_noz";

#[derive(Component)]
pub(crate) struct SkyCam;

#[derive(Component)]
struct SkyPart;

#[derive(Component)]
struct Disc;

#[derive(Clone, Debug, PartialEq)]
struct Room {
    lo: [f64; 3],
    hi: [f64; 3],
    origin: [f32; 3],
    scale: f32,
    /// colour 0..1, start, end, max density — in the room's own units
    fog: Option<([f32; 3], f32, f32, f32)>,
}

#[derive(Resource, Default)]
pub struct Sky3d {
    pub cam: Option<Entity>,
    room: Option<Room>,
    built: Option<(Option<Instant>, u64)>,
    last: Option<Instant>,
    /// Model parts inside the room, drawn by the sky camera as well.
    tagged: Vec<Entity>,
    parts: usize,
    discs: Option<[(Entity, Handle<StandardMaterial>); 2]>,
    sprites: HashMap<String, Option<Handle<Image>>>,
    disc_key: Option<String>,
    disc_info: Value,
}

/// The sky room around `at`: the nearest all-tool brushes in the six directions. None when a side is
/// open or the box holds the player start (the camera then stands in the map itself).
fn find_room(br: &crate::brushes::Brushes, ed: &Editor, at: [f64; 3]) -> Option<([f64; 3], [f64; 3])> {
    let mut lo = [f64::MIN; 3];
    let mut hi = [f64::MAX; 3];
    for i in br.info.values() {
        let g = &i.geo;
        if !g.tools || (0..3).all(|k| g.lo[k] <= at[k] && at[k] <= g.hi[k]) {
            continue;
        }
        for k in 0..3 {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            if !(g.lo[a] <= at[a] && at[a] <= g.hi[a] && g.lo[b] <= at[b] && at[b] <= g.hi[b]) {
                continue;
            }
            if g.lo[k] >= at[k] {
                hi[k] = hi[k].min(g.lo[k]);
            } else if g.hi[k] <= at[k] {
                lo[k] = lo[k].max(g.hi[k]);
            }
        }
    }
    if lo.iter().chain(hi.iter()).any(|v| v.abs() == f64::MAX) {
        return None;
    }
    let inside = |p: [f32; 3]| (0..3).all(|k| lo[k] <= p[k] as f64 && (p[k] as f64) <= hi[k]);
    if ed.doc.points().any(|(_, e)| e.class().eq_ignore_ascii_case("info_player_start") && e.vec3("origin").is_some_and(inside)) {
        return None;
    }
    Some((lo, hi))
}

fn num(e: &crate::doc::Ent, k: &str, d: f32) -> f32 {
    e.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(d)
}

fn rgb(e: &crate::doc::Ent, k: &str) -> Option<[f32; 3]> {
    let n = crate::world::nums(e.get(k));
    (n.len() >= 3).then(|| [n[0] / 255.0, n[1] / 255.0, n[2] / 255.0])
}

fn read_room(world: &World) -> Option<Room> {
    let ed = world.get_resource::<Editor>()?;
    let br = world.get_resource::<crate::brushes::Brushes>()?;
    let (_, cam) = crate::world::find(ed, "sky_camera")?;
    let origin = cam.vec3("origin")?;
    let (lo, hi) = find_room(br, ed, [origin[0] as f64, origin[1] as f64, origin[2] as f64])?;
    let scale = num(&cam, "scale", 16.0).max(1.0);
    let fog = (cam.get("fogenable").is_some_and(|v| v.trim() != "0")).then(|| {
        let c = rgb(&cam, "fogcolor").unwrap_or([0.0; 3]);
        (c, num(&cam, "fogstart", 0.0), num(&cam, "fogend", 1000.0), num(&cam, "fogmaxdensity", 1.0).clamp(0.0, 1.0))
    });
    Some(Room { lo, hi, origin, scale, fog })
}

/// Inside of the 3D sky room (between its tool walls), Source units; none when the map has no such room.
pub fn room_box(world: &World) -> Option<([f64; 3], [f64; 3])> {
    read_room(world).map(|r| (r.lo, r.hi))
}

/// Rebuilds the sky room's own meshes and marks the models inside it.
fn build_room(world: &mut World, st: &mut Sky3d) {
    for e in world.query_filtered::<Entity, With<SkyPart>>().iter(world).collect::<Vec<_>>() {
        world.despawn(e);
    }
    let sky_only = RenderLayers::layer(SKY_LAYER);
    for e in std::mem::take(&mut st.tagged) {
        if let Ok(mut em) = world.get_entity_mut(e) {
            let keep = em.get::<RenderLayers>().map(|l| l.clone().without(SKY_LAYER));
            match keep {
                Some(l) if l == RenderLayers::layer(0) || l == RenderLayers::default() => {
                    em.remove::<RenderLayers>();
                }
                Some(l) => {
                    em.insert(l);
                }
                None => {}
            }
        }
    }
    st.parts = 0;
    let Some(room) = st.room.clone() else { return };
    let within = |lo: [f64; 3], hi: [f64; 3]| (0..3).all(|k| lo[k] >= room.lo[k] - 1.0 && hi[k] <= room.hi[k] + 1.0);
    let mut by_mat: HashMap<(String, bool), crate::scene::Acc> = HashMap::new();
    {
        let br = world.resource::<crate::brushes::Brushes>();
        for (id, i) in &br.info {
            if i.geo.tools || br.hidden.contains(id) || !within(i.geo.lo, i.geo.hi) {
                continue;
            }
            for (k, a) in br.faces(*id).map(|v| v.as_slice()).unwrap_or(&[]) {
                by_mat.entry((k.0.clone(), k.2)).or_default().append(a);
            }
        }
    }
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return };
    let missing = lib.mats.get(crate::scene::MISSING_MODEL_MAT).cloned();
    let list: Vec<_> = by_mat.into_iter().filter_map(|((m, disp), a)| Some((lib.mats.get(&m).cloned().or_else(|| missing.clone())?, disp, a))).collect();
    for (mat, disp, a) in list {
        if a.idx.is_empty() {
            continue;
        }
        let (mesh, aabb) = crate::render::make_mesh(a.into_mesh(disp));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        world.spawn((Mesh3d(h), MeshMaterial3d(mat), Transform::IDENTITY, aabb, sky_only.clone(), NotShadowCaster, SkyPart));
        st.parts += 1;
    }
    // models in the room: their parts are seen by both cameras
    let roots: Vec<Entity> = {
        let ed = world.resource::<Editor>();
        let ents = world.resource::<crate::editor::Ents>();
        ed.doc
            .points()
            .filter(|(_, e)| e.vec3("origin").is_some_and(|o| within([o[0] as f64, o[1] as f64, o[2] as f64], [o[0] as f64, o[1] as f64, o[2] as f64])))
            .filter_map(|(id, _)| ents.roots.get(&id).copied())
            .collect()
    };
    let mut stack = roots;
    while let Some(e) = stack.pop() {
        if let Some(ch) = world.get::<Children>(e) {
            stack.extend(ch.iter());
        }
        if world.get::<Mesh3d>(e).is_some() {
            let l = world.get::<RenderLayers>(e).cloned().unwrap_or_default().with(SKY_LAYER);
            world.entity_mut(e).insert(l);
            st.tagged.push(e);
        }
    }
}

/// Keeps the sky camera where the game puts its skybox view, or takes it away.
fn camera(world: &mut World, st: &mut Sky3d, main: Entity, want: bool) {
    if !want {
        if let Some(c) = st.cam.take() {
            // the 2D sky goes back to the main view
            let sb = world.get::<Skybox>(c).cloned();
            world.despawn(c);
            if let Some(sb) = sb {
                world.entity_mut(main).insert(sb);
            }
            if let Some(mut cam) = world.get_mut::<Camera>(main) {
                cam.clear_color = ClearColorConfig::Default;
            }
        }
        return;
    }
    let Some(room) = st.room.clone() else { return };
    let tf = world.get::<Transform>(main).copied().unwrap_or_default();
    let proj = world.get::<Projection>(main).cloned().unwrap_or_default();
    let msaa = world.get::<Msaa>(main).copied().unwrap_or_default();
    let target = world.get::<RenderTarget>(main).cloned();
    let at = Vec3::from_array(to_bevy32(room.origin)) + tf.translation / room.scale;
    let proj = match proj {
        Projection::Perspective(mut p) => {
            p.near = (p.near / room.scale).max(0.05);
            Projection::Perspective(p)
        }
        p => p,
    };
    let c = match st.cam {
        Some(c) if world.get_entity(c).is_ok() => c,
        _ => {
            let c = world
                .spawn((Camera3d::default(), Camera { order: -50, ..default() }, Tonemapping::None, RenderLayers::layer(SKY_LAYER), SkyCam, Transform::default()))
                .id();
            if let Some(sb) = world.entity_mut(main).take::<Skybox>() {
                world.entity_mut(c).insert(sb);
            }
            st.cam = Some(c);
            c
        }
    };
    let mut e = world.entity_mut(c);
    e.insert((Transform { translation: at, rotation: tf.rotation, scale: Vec3::ONE }, proj, msaa));
    if let Some(t) = target {
        e.insert(t);
    }
    match room.fog {
        Some((col, start, end, dens)) => {
            e.insert(DistanceFog { color: Color::srgba(col[0], col[1], col[2], dens), falloff: FogFalloff::Linear { start, end }, ..default() });
        }
        None => {
            e.remove::<DistanceFog>();
        }
    }
    if let Some(mut cam) = world.get_mut::<Camera>(main) {
        if !matches!(cam.clear_color, ClearColorConfig::None) {
            cam.clear_color = ClearColorConfig::None;
        }
    }
}

fn load_sprite(world: &mut World, st: &mut Sky3d, name: &str) -> Option<Handle<Image>> {
    if let Some(h) = st.sprites.get(name) {
        return h.clone();
    }
    let h = (|| {
        let vfs = world.get_resource::<crate::assets::Lib>()?.vfs.clone();
        let d = crate::material::resolve(&vfs, name);
        let path = d.base.unwrap_or_else(|| crate::material::vtf_path(name));
        let (w, h, px) = crate::texture::load_rgba(&vfs.read(&path)?)?;
        let mut img = Image::new(Extent3d { width: w, height: h, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor { address_mode_u: ImageAddressMode::ClampToEdge, address_mode_v: ImageAddressMode::ClampToEdge, ..ImageSamplerDescriptor::linear() });
        Some(world.resource_mut::<Assets<Image>>().add(img))
    })();
    if h.is_none() {
        crate::wlog!("диск луны: нет картинки {name}");
    }
    st.sprites.insert(name.to_string(), h.clone());
    h
}

/// Where env_sun puts the disc, as a Source direction towards it (sun.cpp, SetupLightNormalFromProps).
fn sun_dir(ed: &Editor, e: &crate::doc::Ent) -> Option<Vec3> {
    if e.get("use_angles").is_some_and(|v| v.trim() == "1") {
        let ang = crate::world::nums(e.get("angles"));
        let yaw = Some(num(e, "angle", 0.0)).filter(|v| *v != 0.0).unwrap_or(ang.get(1).copied().unwrap_or(0.0));
        let pitch = Some(num(e, "pitch", 0.0)).filter(|v| *v != 0.0).unwrap_or(ang.first().copied().unwrap_or(0.0));
        let (p, y) = (pitch.to_radians(), yaw.to_radians());
        return Some(-Vec3::new(p.cos() * y.cos(), p.cos() * y.sin(), p.sin()));
    }
    let at = Vec3::from_array(e.vec3("origin")?);
    let name = e.get("target")?;
    let t = ed.doc.points().find(|(_, x)| x.get("targetname").is_some_and(|n| n.eq_ignore_ascii_case(name)))?;
    (at - Vec3::from_array(t.1.vec3("origin")?)).try_normalize()
}

struct DiscWant {
    dir: Vec3,
    core: (String, [f32; 3], f32),
    glow: (String, [f32; 3], f32),
}

fn disc_want(world: &World) -> Option<DiscWant> {
    let ed = world.get_resource::<Editor>()?;
    let (_, e) = crate::world::find(ed, "env_sun")?;
    let dir = sun_dir(ed, &e)?;
    let main = rgb(&e, "rendercolor").unwrap_or([1.0; 3]);
    let m = main[0].max(main[1]).max(main[2]);
    // the client keeps the core opaque: only the hue of rendercolor counts
    let core = if m <= 0.0 { [1.0; 3] } else { main.map(|c| c / m) };
    let over = rgb(&e, "overlaycolor").filter(|c| c.iter().any(|v| *v > 0.0)).unwrap_or(core);
    let size = num(&e, "size", 16.0).max(0.0);
    let osize = Some(num(&e, "overlaysize", -1.0)).filter(|v| *v >= 0.0).unwrap_or(size);
    let mat = |k: &str| e.get(k).map(|s| s.trim().trim_end_matches(".vmt").to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_SPRITE.to_string());
    Some(DiscWant { dir: Vec3::from_array(to_bevy32(dir.to_array())), core: (mat("material"), core, size), glow: (mat("overlaymaterial"), over, osize * 6.0) })
}

fn discs(world: &mut World, st: &mut Sky3d, main: Entity, show: bool) {
    let want = if show { disc_want(world) } else { None };
    let Some(w) = want else {
        if let Some(d) = st.discs.take() {
            for (e, _) in d {
                world.despawn(e);
            }
        }
        st.disc_key = None;
        st.disc_info = Value::Null;
        return;
    };
    let key = format!("{}|{}", w.core.0, w.glow.0);
    if st.disc_key.as_deref() != Some(key.as_str()) {
        if let Some(d) = st.discs.take() {
            for (e, _) in d {
                world.despawn(e);
            }
        }
        let quad = world.resource_mut::<Assets<Mesh>>().add(Rectangle::new(2.0, 2.0));
        let mut out = Vec::new();
        for name in [&w.core.0, &w.glow.0] {
            let tex = load_sprite(world, st, name);
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::BLACK,
                base_color_texture: tex,
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                fog_enabled: false,
                ..default()
            });
            let e = world.spawn((Mesh3d(quad.clone()), MeshMaterial3d(m.clone()), Transform::default(), RenderLayers::layer(crate::env::MOON_LAYER), NotShadowCaster, Disc)).id();
            out.push((e, m));
        }
        st.discs = Some([out[0].clone(), out[1].clone()]);
        st.disc_key = Some(key);
    }
    let Some(tf) = world.get::<Transform>(main).copied() else { return };
    let fwd = tf.forward().as_vec3();
    let dot = w.dir.dot(fwd);
    let glow_a = ((dot - 0.9) / 0.1 * 0.75).clamp(0.0, 0.75);
    let up = if w.dir.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
    let at = tf.translation + w.dir * DISC_DIST;
    let Some(d) = st.discs.clone() else { return };
    for ((e, m), (col, half, a)) in d.iter().zip([(w.core.1, w.core.2, 1.0), (w.glow.1, w.glow.2, glow_a)]) {
        let s = (half * DISC_DIST / 100.0).max(0.001);
        world.entity_mut(*e).insert(Transform::from_translation(at).looking_to(-w.dir, up).with_scale(Vec3::splat(s)));
        let c = Color::srgb(col[0] * a, col[1] * a, col[2] * a);
        if let Some(mut mm) = world.resource_mut::<Assets<StandardMaterial>>().get_mut(m) {
            if mm.base_color != c {
                mm.base_color = c;
            }
        }
    }
    let src = crate::scene::to_source(w.dir);
    st.disc_info = json!({
        "dir_source": src.map(|v| (v * 1000.0).round() / 1000.0),
        "core": {"material": w.core.0, "texture": st.sprites.get(&w.core.0).is_some_and(|h| h.is_some()), "half_deg": (w.core.2 / 100.0).atan().to_degrees(), "color": w.core.1},
        "glow": {"material": w.glow.0, "texture": st.sprites.get(&w.glow.0).is_some_and(|h| h.is_some()), "half_deg": (w.glow.2 / 100.0).atan().to_degrees(), "color": w.glow.1, "alpha": glow_a},
        "looking_at": dot,
    });
}

fn update(world: &mut World) {
    let mut st = world.remove_resource::<Sky3d>().unwrap_or_default();
    run(world, &mut st);
    world.insert_resource(st);
}

fn run(world: &mut World, st: &mut Sky3d) {
    let Some(main) = world.query_filtered::<Entity, With<MainCam>>().iter(world).next() else { return };
    let loaded = world.get_resource::<Editor>().is_some() && world.get_resource::<crate::brushes::Brushes>().is_some();
    let sig = loaded.then(|| (world.resource::<crate::Loaded>().at, world.resource::<Editor>().revision));
    let new_map = sig.map(|s| s.0) != st.built.map(|s| s.0);
    // a dragged slider is an edit per frame: the room is looked at again a few times a second
    if sig != st.built && (new_map || st.last.is_none_or(|t| t.elapsed().as_secs_f32() > 0.3)) {
        st.built = sig;
        st.last = Some(Instant::now());
        // any edit may touch the room's brushes or respawn its models; the room is a handful of meshes
        st.room = if loaded { read_room(world) } else { None };
        build_room(world, st);
    }
    let (sky_on, no_fog) = world.get_resource::<crate::env::EnvState>().map(|e| (e.sky_shown(), e.no_fog)).unwrap_or((false, false));
    let perspective = matches!(world.get::<Projection>(main), Some(Projection::Perspective(_)));
    let want = loaded && sky_on && !no_fog && perspective && st.room.is_some();
    camera(world, st, main, want);
    discs(world, st, main, loaded && sky_on);
}

/// What the view shows beyond the world, for the checks.
pub fn info(world: &World) -> Value {
    let Some(st) = world.get_resource::<Sky3d>() else { return Value::Null };
    let room = st.room.as_ref().map(|r| {
        json!({"lo": r.lo, "hi": r.hi, "origin": r.origin, "scale": r.scale,
               "fog": r.fog.map(|(c, s, e, d)| json!({"color": c.map(|v| (v * 255.0).round()), "start": s, "end": e, "max_density": d}))})
    });
    let cam = st.cam.and_then(|c| world.get::<Transform>(c)).map(|t| crate::scene::to_source(t.translation).map(|v| v.round()));
    json!({
        "room": room,
        "room_meshes": st.parts,
        "room_models": st.tagged.len(),
        "camera": cam,
        "camera_fog": st.cam.and_then(|c| world.get::<DistanceFog>(c)).is_some(),
        "sky_on_camera": st.cam.and_then(|c| world.get::<Skybox>(c)).is_some(),
        "disc": st.disc_info,
    })
}

/// The skybox component wherever it is drawn now: the sky camera's while the 3D sky is up.
pub fn skybox(world: &World) -> Option<Skybox> {
    world.get_resource::<Sky3d>()?.cam.and_then(|c| world.get::<Skybox>(c)).cloned()
}

/// The camera the 2D sky belongs on.
pub fn sky_target(world: &World, main: Entity) -> Entity {
    world.get_resource::<Sky3d>().and_then(|s| s.cam).filter(|c| world.get_entity(*c).is_ok()).unwrap_or(main)
}

pub fn add(app: &mut App) {
    app.init_resource::<Sky3d>().add_systems(PostUpdate, update.before(bevy::transform::TransformSystems::Propagate));
}
