//! The map's own light around the 3D view: moon, ambient, distance fog, clear colour and the 2D sky.
//!
//! One function, `sync`, owns all of it. It derives the picture from the inputs every time one of them
//! changes, so any order of switching ends in the same frame:
//! - the light mode of lit.rs. The game-light views show what the map itself sets: its light_environment
//!   (sun or moon, ambient), env_fog_controller and skyname, day or night alike, so «Ночь» / «Небо карты»
//!   are locked there;
//! - «Ночь» and «Небо карты», the work-light choices of the flat view;
//! - the map's light_environment, env_fog_controller and skyname, re-read on every edit.
//!
//! The moon sits on its own render layer, so thumbnails and the top-down map stay in daylight; with
//! shadows on it also takes layer 0, where the shadow casters are.

use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{CascadeShadowConfigBuilder, Skybox};
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use serde_json::{Value, json};

use crate::MainCam;
use crate::assets::Lib;
use crate::editor::Editor;
use crate::scene;

pub const MOON_LAYER: usize = 31;

#[derive(Component)]
pub struct Moon;

#[derive(Resource)]
pub struct EnvState {
    /// «Ночь» for the flat view.
    pub night: bool,
    /// «Небо карты» for the flat view.
    pub sky: bool,
    /// A game-light view is on: night and sky are forced, the two switches are locked.
    pub game: bool,
    /// «Весь мир» of the «Мир» panel: the whole map in view, without the fog that would hide it.
    pub no_fog: bool,
    /// «Туман» of the light bar switched off: the person's view, not the map.
    pub fog_off: bool,
    pub day_clear: Color,
    sky_image: Option<Handle<Image>>,
    sky_error: Option<String>,
    /// The skyname the sky image was built for: another one rebuilds it.
    sky_name: Option<String>,
    /// The sky's files changed under the same name: build it again at the next sync.
    sky_stale: bool,
    applied: Option<View>,
    pub info: Value,
}

impl Default for EnvState {
    fn default() -> Self {
        Self {
            night: false,
            sky: false,
            game: false,
            no_fog: false,
            fog_off: false,
            day_clear: Color::srgb(0.47, 0.52, 0.57),
            sky_image: None,
            sky_error: None,
            sky_name: None,
            sky_stale: false,
            applied: None,
            info: json!({"night": false, "sky": false}),
        }
    }
}

impl EnvState {
    /// The map's own sky is in the view now.
    pub fn sky_shown(&self) -> bool {
        self.applied.is_some_and(|v| v.sky)
    }
}

/// Why «Ночь» and «Небо карты» do nothing in the game-light views.
pub const GAME_LOCK: &str = "В виде «Как в игре» свет, небо и туман берутся из самой карты. День или ночь на карте — «Время суток…» на полосе «Свет»; «Ночь» и «Небо карты» работают только в «Ровном свете»";

/// Everything the picture depends on. `sync` rebuilds the light whenever this differs from the last one.
#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    map: Option<Instant>,
    rev: u64,
    cam: Option<Entity>,
    moon: bool,
    game: bool,
    sky: bool,
    moon_shadow: bool,
    /// Средне and below: moon shadows end at 3500 in two cascades, a quarter of the frame cheaper in the forest.
    moon_short: bool,
    no_fog: bool,
    fog_off: bool,
}

pub fn main_layers() -> RenderLayers {
    RenderLayers::from_layers(&[0, MOON_LAYER])
}

fn rgb(v: Option<String>, def: [f32; 4]) -> [f32; 4] {
    let n: Vec<f32> = v.unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if n.len() < 3 {
        return def;
    }
    [n[0], n[1], n[2], n.get(3).copied().unwrap_or(def[3])]
}

struct NightParams {
    ray: Vec3,
    moon: [f32; 4],
    ambient: [f32; 4],
    fog: Option<([f32; 3], f32, f32, f32)>,
}

/// Light travel direction in Bevy space: vrad's `SetupLightNormalFromProps` for a map's
/// `light_environment`, or the flat «Ночь» fallback direction when the map has none.
fn moon_ray(le: Option<&crate::doc::Ent>) -> Vec3 {
    match le {
        Some(e) => {
            let angles = e.vec3("angles").filter(|a| a.iter().all(|v| v.is_finite())).unwrap_or([0.0; 3]);
            let num = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(0.0);
            let n = crate::litbake::light_normal(angles, num("angle"), num("pitch"));
            Vec3::from_array(scene::to_bevy32(n.to_array()))
        }
        None => scene::view_dir(0.0, 35.0),
    }
}

/// The light the map sets. Without a light_environment the game has no sun and no ambient, so a game view
/// gets none; the flat «Ночь» preview falls back to a plain moonlit night.
fn read_params(ed: &Editor, game: bool) -> NightParams {
    let find = |cls: &str| ed.doc.points().find(|(_, e)| e.class().eq_ignore_ascii_case(cls)).map(|(_, e)| e.clone());
    let le = find("light_environment");
    let off = if game && le.is_none() { Some([0.0, 0.0, 0.0, 0.0]) } else { None };
    let fogc = crate::world::fog_controller(&ed.doc).map(|(_, e)| e.clone());
    let get = |e: &Option<crate::doc::Ent>, k: &str| e.as_ref().and_then(|e| e.get(k).map(|s| s.to_string()));
    let ray = moon_ray(le.as_ref());
    let moon = off.unwrap_or_else(|| rgb(get(&le, "_light"), [170.0, 185.0, 215.0, 180.0]));
    let ambient = off.unwrap_or_else(|| rgb(get(&le, "_ambient"), [105.0, 120.0, 150.0, 50.0]));
    let fog = fogc.as_ref().filter(|e| e.get("fogenable").map(|v| v.trim() != "0").unwrap_or(true)).map(|e| {
        let c = rgb(e.get("fogcolor").map(|s| s.to_string()), [33.0, 38.0, 48.0, 0.0]);
        let num = |k: &str, d: f32| e.get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(d);
        ([c[0], c[1], c[2]], num("fogstart", 650.0), num("fogend", 5200.0), num("fogmaxdensity", 1.0).clamp(0.0, 1.0))
    });
    NightParams { ray, moon, ambient, fog }
}

/// The map sets its own light or fog, so the flat view has something of the map's to show.
pub fn has_weather(ed: &Editor) -> bool {
    ed.doc.points().any(|(_, e)| e.class().eq_ignore_ascii_case("light_environment") || e.class().eq_ignore_ascii_case("env_fog_controller"))
}

fn lin(c: f32) -> f32 {
    (c / 255.0).clamp(0.0, 1.0).powf(2.2)
}

/// The flat view's choices, as the menu and the N key set them. Refused in the game-light views.
pub fn set_choice(world: &mut World, night: Option<bool>, sky: Option<bool>) -> Result<Value, String> {
    if world.resource::<EnvState>().game && (night.is_some() || sky.is_some()) {
        return Err(GAME_LOCK.into());
    }
    let mut st = world.resource_mut::<EnvState>();
    if let Some(n) = night {
        st.night = n;
    }
    if let Some(s) = sky {
        st.sky = s;
    }
    sync(world);
    Ok(world.resource::<EnvState>().info.clone())
}

/// The sky's faces came or changed on disk (a teammate's own sky): it is built again, the failed try forgotten.
pub fn reload_sky(world: &mut World) {
    if let Some(mut st) = world.get_resource_mut::<EnvState>() {
        st.sky_image = None;
        st.sky_error = None;
        st.sky_stale = true;
    }
}

/// The map's weather in view: the fast game light from the flat view; the game-light views show it anyway.
pub fn show_weather(world: &mut World) {
    if !world.resource::<EnvState>().game {
        game_view(world);
    }
}

/// «Как в игре» from the flat view: the fast game light, with the map's moon, lamps, fog and sky. The flat
/// view's «Ночь» shows the moon alone and on a night lit by lamps is far darker than the game.
pub fn game_view(world: &mut World) {
    if let Some(mut l) = world.get_resource_mut::<crate::lit::Lit>() {
        if l.mode == crate::lit::Mode::Flat && l.want.is_none_or(|m| m == crate::lit::Mode::Flat) {
            l.want = Some(crate::lit::Mode::Fast);
        }
    }
}

fn want(world: &mut World) -> View {
    let cam = world.query_filtered::<Entity, With<MainCam>>().iter(world).next();
    let (map, rev) = match world.get_resource::<Editor>() {
        Some(ed) => (world.resource::<crate::Loaded>().at, ed.revision),
        None => (None, 0),
    };
    let has_map = map.is_some();
    let game = has_map && world.get_resource::<crate::lit::Lit>().is_some_and(|l| l.mode != crate::lit::Mode::Flat);
    let st = world.resource::<EnvState>();
    View {
        map,
        rev,
        cam,
        moon: has_map && (game || st.night),
        game,
        sky: has_map && (game || st.sky),
        moon_shadow: game && world.get_resource::<crate::lit::Lit>().is_some_and(|l| l.moon_shadow()),
        moon_short: world.get_resource::<crate::lit::Lit>().is_some_and(|l| l.moon_shadow() && l.quality <= 1),
        no_fog: st.no_fog,
        fog_off: st.fog_off,
    }
}

/// Brings moon, ambient, fog, clear colour and sky in line with the inputs; does nothing when they
/// have not changed since the last call.
pub fn sync(world: &mut World) {
    let mut v = want(world);
    if world.resource::<EnvState>().applied == Some(v) && !world.resource::<EnvState>().sky_stale {
        return;
    }
    world.resource_mut::<EnvState>().sky_stale = false;
    let map_changed = world.resource::<EnvState>().applied.is_none_or(|a| a.map != v.map);
    if map_changed {
        // a freshly opened map shows its own weather at once, unless this person edits in even light: in the
        // flat view's night preview, which costs next to nothing; the game light with its lamps is one click away
        // (the corner switch offers it once), on a big map it can halve the frame rate
        let daylight = world.get_resource::<crate::settings::Settings>().is_some_and(|s| s.daylight);
        let weather = v.map.is_some() && !daylight && world.get_resource::<Editor>().is_some_and(has_weather);
        let mut st = world.resource_mut::<EnvState>();
        st.sky_image = None;
        st.sky_error = None;
        st.night = weather;
        st.sky = weather;
        // the view's own switches belong to the map they were set on
        st.fog_off = false;
        if let Some(mut l) = world.get_resource_mut::<crate::lit::Lit>() {
            l.set_brighter(false);
            // a pending choice (the light bar, WF_LIGHT_MODE) stands; a view left over from the last map does not
            if l.want.is_none() && v.map.is_some() && l.mode != crate::lit::Mode::Flat {
                l.want = Some(crate::lit::Mode::Flat);
            }
        }
        v = want(world);
    }
    world.resource_mut::<EnvState>().game = v.game;
    let params = if v.moon { world.get_resource::<Editor>().map(|ed| read_params(ed, v.game)) } else { None };
    let mut info = json!({"night": v.moon, "night_choice": world.resource::<EnvState>().night, "sky_choice": world.resource::<EnvState>().sky, "game": v.game});

    // moon: exactly one while it is wanted
    let moons: Vec<Entity> = world.query_filtered::<Entity, With<Moon>>().iter(world).collect();
    let keep = if params.is_some() { moons.first().copied() } else { None };
    for e in moons.into_iter().filter(|e| Some(*e) != keep) {
        world.entity_mut(e).despawn();
    }
    let mut clear = world.resource::<EnvState>().day_clear;
    let mut fog = None;
    match &params {
        Some(p) => {
            // moon and ambient in the shader's linear units, scaled by their brightness (the fourth number);
            // the factors are matched to this map's 180 and 50 against its build
            let moon = Vec3::new(lin(p.moon[0]), lin(p.moon[1]), lin(p.moon[2])) * 0.85 * (p.moon[3].max(0.0) / 180.0);
            let amb = Vec3::new(lin(p.ambient[0]), lin(p.ambient[1]), lin(p.ambient[2])) * 0.9 * (p.ambient[3].max(0.0) / 50.0);
            let light = DirectionalLight { color: Color::linear_rgb(moon.x, moon.y, moon.z), illuminance: 1.0, shadow_maps_enabled: v.moon_shadow, ..default() };
            let tf = Transform::IDENTITY.looking_to(p.ray, if p.ray.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y });
            // the 3D sky's camera takes the moon too, but not its shadow maps
            let layers = if v.moon_shadow { RenderLayers::from_layers(&[0, MOON_LAYER]) } else { RenderLayers::from_layers(&[MOON_LAYER, crate::sky3d::SKY_LAYER]) };
            let (nc, first, maxd) = if v.moon_short { (2, 900.0, 3500.0) } else { (3, 900.0, 7000.0) };
            let cascades = CascadeShadowConfigBuilder { num_cascades: nc, first_cascade_far_bound: first, maximum_distance: maxd, ..default() }.build();
            match keep {
                Some(e) => {
                    world.entity_mut(e).insert((light, tf, layers, cascades));
                }
                None => {
                    world.spawn((light, tf, layers, cascades, Moon));
                }
            }
            world.insert_resource(GlobalAmbientLight { color: Color::linear_rgb(amb.x, amb.y, amb.z), brightness: 1.0, affects_lightmapped_meshes: true });
            info["moon_dir_source"] = json!(scene::to_source(-p.ray).map(|v| (v * 1000.0).round() / 1000.0));
            info["moon"] = json!(p.moon);
            info["ambient"] = json!(p.ambient);
            info["moon_shadow"] = json!(v.moon_shadow);
            clear = Color::srgb(0.05, 0.06, 0.08);
            if let Some((c, start, end, dens)) = p.fog.filter(|_| !v.no_fog && !v.fog_off) {
                fog = Some(DistanceFog { color: Color::srgba(c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, dens), falloff: FogFalloff::Linear { start, end }, ..default() });
                clear = Color::srgb(c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
                info["fog"] = json!({"color": c, "start": start, "end": end, "max_density": dens, "from": "env_fog_controller"});
            } else {
                info["fog"] = Value::Null;
                // switched off in the view only: a fog of no density instead of none, since adding or removing the
                // component respecialises every mesh pipeline, a stall of up to seconds on a big map
                if let Some((c, start, end, _)) = p.fog {
                    fog = Some(DistanceFog { color: Color::srgba(c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, 0.0), falloff: FogFalloff::Linear { start, end }, ..default() });
                }
            }
        }
        None => {
            world.insert_resource(GlobalAmbientLight::default());
        }
    }
    world.insert_resource(ClearColor(clear));
    if let Some(cam) = v.cam {
        match fog {
            Some(f) => {
                world.entity_mut(cam).insert(f);
            }
            None => {
                world.entity_mut(cam).remove::<DistanceFog>();
            }
        }
    }
    info["sky"] = sky(world, v);
    let mut st = world.resource_mut::<EnvState>();
    st.info = info;
    st.applied = Some(v);
}

/// Source sky faces as a cubemap. Source names them rt=+X, lf=-X, bk=+Y, ft=-Y, up=+Z, dn=-Z (unlike Quake,
/// lf and bk trade places: in the stock skies rt runs on into ft, ft into lf, lf into bk); the side
/// faces line up with the cube faces as they are, up and down need a quarter turn.
fn build_sky(world: &mut World) -> Result<Handle<Image>, String> {
    let name = world.resource::<Editor>().doc.world_key("skyname").ok_or("the map has no skyname")?;
    let vfs = world.resource::<Lib>().vfs.clone();
    let face = |suf: &str| -> Result<(u32, u32, Vec<u8>), String> {
        let vmt = format!("skybox/{name}{suf}");
        let d = crate::material::resolve(&vfs, &vmt);
        let path = d.base.unwrap_or_else(|| crate::material::vtf_path(&vmt));
        let bytes = vfs.read(&path).ok_or_else(|| format!("{path}: not found"))?;
        crate::texture::load_rgba(&bytes).ok_or_else(|| format!("{path}: unsupported format"))
    };
    // wgpu face order +X -X +Y -Y +Z -Z in the cube's frame; Bevy samples with z negated, which makes
    // that frame Source x, z, y
    let order: [(&str, u8); 6] = [("rt", 0), ("lf", 0), ("up", 1), ("dn", 2), ("bk", 0), ("ft", 0)];
    let faces: Vec<(u32, u32, Vec<u8>)> = order.iter().map(|(s, _)| face(s)).collect::<Result<_, _>>()?;
    let n = faces.iter().map(|f| f.0.max(f.1)).max().unwrap_or(256).clamp(16, 1024);
    let mut data = Vec::with_capacity((n * n * 4 * 6) as usize);
    // a side face half as tall as wide (most Half-Life 2 skies) is the upper half; below the horizon one
    // even haze, the average of the horizon rows, so the faces meet without seams
    let half_face = |(w, h, _): &(u32, u32, Vec<u8>), turn: u8| turn == 0 && h * 2 <= *w;
    let mut sum = [0u64; 3];
    let mut cnt = 0u64;
    for (f, (_, turn)) in faces.iter().zip(order.iter()) {
        if half_face(f, *turn) {
            let (w, h, px) = f;
            for x in 0..*w {
                let k = (((h - 1) * w + x) * 4) as usize;
                for c in 0..3 {
                    sum[c] += px[k + c] as u64;
                }
                cnt += 1;
            }
        }
    }
    let haze = sum.map(|s| (s / cnt.max(1)) as u8);
    for (f, (_, turn)) in faces.iter().zip(order.iter()) {
        let half = half_face(f, *turn);
        let (w, h, px) = f;
        for j in 0..n {
            for i in 0..n {
                let up = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                let vp = (j as f32 + 0.5) / n as f32 * 2.0 - 1.0;
                if half && vp > 0.0 {
                    data.extend_from_slice(&[haze[0], haze[1], haze[2], 255]);
                    continue;
                }
                let vp = if half { vp * 2.0 + 1.0 } else { vp };
                let (u, v) = match turn {
                    1 => (-vp, up),
                    2 => (vp, -up),
                    _ => (up, vp),
                };
                let x = (((u + 1.0) * 0.5 * *w as f32) as u32).min(w - 1);
                let y = (((v + 1.0) * 0.5 * *h as f32) as u32).min(h - 1);
                let k = ((y * w + x) * 4) as usize;
                data.extend_from_slice(&[px[k], px[k + 1], px[k + 2], 255]);
            }
        }
    }
    let mut img = Image::new(
        Extent3d { width: n, height: n, depth_or_array_layers: 6 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::Cube), ..default() });
    Ok(world.resource_mut::<Assets<Image>>().add(img))
}

fn sky(world: &mut World, v: View) -> Value {
    let Some(main) = v.cam else { return json!(false) };
    // behind the 3D sky the 2D sky is drawn by the sky camera
    let cam = crate::sky3d::sky_target(world, main);
    if cam != main {
        world.entity_mut(main).remove::<Skybox>();
    }
    if !v.sky {
        world.entity_mut(cam).remove::<Skybox>();
        return json!(false);
    }
    let name = world.get_resource::<Editor>().and_then(|ed| ed.doc.world_key("skyname").map(|s| s.to_string()));
    if world.resource::<EnvState>().sky_name != name {
        let mut st = world.resource_mut::<EnvState>();
        st.sky_image = None;
        st.sky_error = None;
        st.sky_name = name;
    }
    let fresh = {
        let st = world.resource::<EnvState>();
        st.sky_image.is_none() && st.sky_error.is_none()
    };
    if fresh && world.contains_resource::<Editor>() {
        match build_sky(world) {
            Ok(h) => world.resource_mut::<EnvState>().sky_image = Some(h),
            Err(e) => {
                crate::wlog!("небо не собрано: {e}");
                world.resource_mut::<EnvState>().sky_error = Some(e);
            }
        }
    }
    let st = world.resource::<EnvState>();
    match st.sky_image.clone() {
        Some(h) => {
            // the game draws the 2D sky unlit, in its own colours; the flat night preview dims it
            let b = sky_brightness(v.moon && !v.game);
            world.entity_mut(cam).insert(Skybox { image: Some(h), brightness: b, ..default() });
            json!(true)
        }
        None => {
            let err = st.sky_error.clone();
            world.entity_mut(cam).remove::<Skybox>();
            json!({"error": err})
        }
    }
}

/// A shot camera sees what the main view sees.
pub fn copy_view_env(world: &World, from: Entity) -> (Option<DistanceFog>, Option<Skybox>) {
    (world.get::<DistanceFog>(from).cloned(), world.get::<Skybox>(from).cloned().or_else(|| crate::sky3d::skybox(world)))
}

/// The skybox pass multiplies by the camera exposure (default EV100 9.7); the rest of the scene is
/// drawn unlit and ignores it, so the sky is scaled back to its own texture colours.
pub fn sky_brightness(dim: bool) -> f32 {
    let k = 1.0 / bevy::camera::Exposure::default().exposure();
    if dim { k * 0.22 } else { k }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(kv: &[(&str, &str)]) -> crate::doc::Ent {
        let mut pairs = vec![("classname".to_string(), "light_environment".to_string())];
        pairs.extend(kv.iter().map(|&(k, v)| (k.to_string(), v.to_string())));
        crate::doc::Ent { kv: pairs, subs: String::new() }
    }

    fn assert_env_ray(kv: &[(&str, &str)], expected_source_ray: Vec3) {
        let e = ent(kv);
        let ray = moon_ray(Some(&e));
        let got_source_ray = Vec3::from_array(scene::to_source(ray));
        assert!(
            (got_source_ray - expected_source_ray).length() < 1e-4,
            "kv={kv:?}: source ray {got_source_ray:?} != {expected_source_ray:?}"
        );
        // `env::sync` publishes `to_source(-ray)` as the direction toward the light, matching `litbake::parse_sun`
        let get = |k: &str| e.get(k).map(|s| s.to_string());
        let sun = crate::litbake::parse_sun(&get);
        let got_to_light = Vec3::from_array(scene::to_source(-ray));
        assert!(
            (got_to_light - sun.dir_to_light).length() < 1e-6,
            "kv={kv:?}: to_light {got_to_light:?} != {:?}",
            sun.dir_to_light
        );
    }

    #[test]
    fn moon_ray_matches_vrad_light_environment_rules() {
        // explicit angle overrides angles yaw
        assert_env_ray(
            &[("angles", "-40 0 0"), ("angle", "135"), ("pitch", "-40")],
            Vec3::new(-0.541675, 0.541675, -0.642788),
        );
        // explicit zero angle and pitch fall back to angles yaw/pitch
        assert_env_ray(
            &[("angles", "-40 35 0"), ("angle", "0"), ("pitch", "0")],
            Vec3::new(0.627507, 0.439385, -0.642788),
        );
        // conventional non-conflicting angles + pitch
        assert_env_ray(
            &[("angles", "0 35 0"), ("pitch", "-38")],
            Vec3::new(0.64550066, 0.45198444, -0.6156615),
        );
        // vrad specials: -1 = straight up (+Z), -2 = straight down (-Z), ignoring angles/pitch
        assert_env_ray(
            &[("angles", "-40 35 0"), ("angle", "-1"), ("pitch", "-40")],
            Vec3::new(0.0, 0.0, 1.0),
        );
        assert_env_ray(
            &[("angles", "-40 35 0"), ("angle", "-2"), ("pitch", "-40")],
            Vec3::new(0.0, 0.0, -1.0),
        );
        // present light_environment with omitted direction keys defaults to [0 0 0] -> +X ray
        assert_env_ray(&[], Vec3::new(1.0, 0.0, 0.0));
        // absent light_environment preserves the flat night preview fallback direction
        assert_eq!(moon_ray(None), scene::view_dir(0.0, 35.0));
    }

    #[test]
    fn moon_ray_ignores_nonfinite_angle() {
        let conventional = ent(&[("angles", "0 35 0"), ("pitch", "-38")]);
        let with_nan_angle = ent(&[("angles", "0 35 0"), ("angle", "NaN"), ("pitch", "-38")]);
        let ray = moon_ray(Some(&with_nan_angle));
        assert!(ray.is_finite(), "non-finite ray: {ray:?}");
        assert_eq!(ray, moon_ray(Some(&conventional)));
        let got_source_ray = Vec3::from_array(scene::to_source(ray));
        let expected_source_ray = Vec3::new(0.64550066, 0.45198444, -0.6156615);
        assert!(
            (got_source_ray - expected_source_ray).length() < 1e-4,
            "source ray {got_source_ray:?} != {expected_source_ray:?}"
        );
    }
}
