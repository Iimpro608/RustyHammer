//! The map from above: an orthographic picture rendered once into an image (and cached on disk next to
//! the other editor caches), redrawn on request when the map has changed since.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use serde_json::{Value, json};

use crate::editor::{Editor, WorldPart};

const LONG_SIDE: u32 = 1536;

#[derive(Resource, Default)]
pub struct Minimap {
    pub image: Option<Handle<Image>>,
    /// Source x/y of the image's left-bottom and right-top corners.
    pub min: Vec2,
    pub max: Vec2,
    pub size: (u32, u32),
    pub show: bool,
    pub rendered_rev: Option<u64>,
    pub map_file: Option<PathBuf>,
    pub busy: bool,
    /// The UI asked for a picture and the action has not run yet; only `request` sets `busy`.
    pub queued: bool,
    pub render_ms: Option<f32>,
    cam: Option<Entity>,
    frames: u32,
    started: Option<std::time::Instant>,
    saving: Option<Arc<Mutex<bool>>>,
    from_disk: bool,
}

#[derive(Component)]
pub struct MinimapCam;

fn cache_png(map: &str, file: &std::path::Path) -> PathBuf {
    crate::catalog::cache_dir().join("minimap").join(format!("{}.png", crate::catalog::copy_key(map, file)))
}

fn mtime(p: &std::path::Path) -> Option<u64> {
    std::fs::metadata(p).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// World geometry extent in Source x/y, with a small margin.
fn world_bounds(world: &mut World) -> Option<(Vec3, Vec3)> {
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    let mut q = world.query_filtered::<&bevy::camera::primitives::Aabb, With<WorldPart>>();
    for a in q.iter(world) {
        let c = Vec3::from(a.center);
        let h = Vec3::from(a.half_extents);
        lo = lo.min(c - h);
        hi = hi.max(c + h);
    }
    (lo.x <= hi.x).then_some((lo, hi))
}

impl Minimap {
    pub fn stale(&self, world_rev: u64) -> bool {
        self.image.is_none() || self.rendered_rev.map(|r| r != world_rev).unwrap_or(!self.from_disk)
    }

    pub fn json(&self) -> Value {
        json!({"ready": self.image.is_some() && !self.busy, "busy": self.busy, "min": [self.min.x, self.min.y], "max": [self.max.x, self.max.y],
               "size": [self.size.0, self.size.1], "show": self.show, "from_disk_cache": self.from_disk, "render_ms": self.render_ms,
               "cache": self.map_file.as_ref().map(|p| p.display().to_string())})
    }
}

/// Uses the cached picture when it is newer than the map file and the map has not changed since loading.
pub fn try_disk(world: &mut World) {
    let (path, map) = {
        let ed = world.resource::<Editor>();
        (ed.doc.path.clone(), world.resource::<crate::AppPaths>().0.map_name.clone())
    };
    let png = cache_png(&map, &path);
    let meta = png.with_extension("json");
    let Ok(t) = std::fs::read_to_string(&meta) else { return };
    let Ok(v) = serde_json::from_str::<Value>(&t) else { return };
    if v["map"].as_str() != Some(&path.display().to_string()) || v["map_mtime"].as_u64() != mtime(&path) {
        return;
    }
    let Ok(bytes) = std::fs::read(&png) else { return };
    let Ok(img) = Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::all()) else {
        return;
    };
    let f = |k: &str, i: usize| v[k][i].as_f64().unwrap_or(0.0) as f32;
    let size = (img.width(), img.height());
    let h = world.resource_mut::<Assets<Image>>().add(img);
    let mut m = world.resource_mut::<Minimap>();
    m.image = Some(h);
    m.min = Vec2::new(f("min", 0), f("min", 1));
    m.max = Vec2::new(f("max", 0), f("max", 1));
    m.size = size;
    m.from_disk = true;
    m.rendered_rev = Some(0);
    m.map_file = Some(png);
}

/// Drops a drawing that never finished, so the next request starts over.
pub fn cancel(world: &mut World) {
    let cam = {
        let mut m = world.resource_mut::<Minimap>();
        m.busy = false;
        m.queued = false;
        m.started = None;
        m.cam.take()
    };
    if let Some(c) = cam {
        if let Ok(e) = world.get_entity_mut(c) {
            e.despawn();
        }
    }
}

/// Starts drawing the picture; [`drive`] finishes it a few frames later.
pub fn request(world: &mut World) -> Result<(), String> {
    // `busy` is also set by the UI when it only queued the request, so only a live camera means in flight
    world.resource_mut::<Minimap>().queued = false;
    if world.resource::<Minimap>().cam.is_some() {
        return Ok(());
    }
    let Some((lo, hi)) = world_bounds(world) else {
        world.resource_mut::<Minimap>().busy = false;
        return Err("no world geometry".into());
    };
    let pad = 128.0;
    let (w_units, d_units) = (hi.x - lo.x + 2.0 * pad, hi.z - lo.z + 2.0 * pad);
    let (w, h) = if w_units >= d_units {
        (LONG_SIDE, ((LONG_SIDE as f32 * d_units / w_units).round() as u32).max(64))
    } else {
        (((LONG_SIDE as f32 * w_units / d_units).round() as u32).max(64), LONG_SIDE)
    };
    let mut img = Image::new_target_texture(w, h, TextureFormat::Bgra8UnormSrgb, None);
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let handle = world.resource_mut::<Assets<Image>>().add(img);
    let c = (lo + hi) * 0.5;
    let top = hi.y + 2000.0;
    let proj = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::Fixed { width: w_units, height: d_units },
        near: 1.0,
        far: hi.y - lo.y + 4000.0,
        ..OrthographicProjection::default_3d()
    });
    // looking down with Source north (+y, Bevy -z) at the top of the picture
    let tf = Transform::from_xyz(c.x, top, c.z).looking_to(Vec3::NEG_Y, Vec3::NEG_Z);
    let cam = world
        .spawn((Camera3d::default(), Camera { order: -2, ..default() }, proj, Tonemapping::None, tf, RenderTarget::Image(handle.clone().into()), RenderLayers::layer(0), MinimapCam))
        .id();
    let rev = world.resource::<Editor>().revision;
    let old = world.resource_mut::<Minimap>().image.replace(handle);
    if let Some(old) = old {
        world.resource_mut::<Assets<Image>>().remove(&old);
    }
    let mut m = world.resource_mut::<Minimap>();
    m.min = Vec2::new(c.x - w_units / 2.0, -(c.z + d_units / 2.0));
    m.max = Vec2::new(c.x + w_units / 2.0, -(c.z - d_units / 2.0));
    m.size = (w, h);
    m.cam = Some(cam);
    m.frames = 0;
    m.busy = true;
    m.from_disk = false;
    m.rendered_rev = Some(rev);
    m.started = Some(std::time::Instant::now());
    Ok(())
}

/// Lets the camera draw a few frames, then stops it (the image keeps the picture) and writes the cache.
pub fn drive(world: &mut World) {
    let Some(cam) = world.resource::<Minimap>().cam else { return };
    let frames = {
        let mut m = world.resource_mut::<Minimap>();
        m.frames += 1;
        m.frames
    };
    if frames == 6 {
        let (img, map, path) = {
            let m = world.resource::<Minimap>();
            (m.image.clone().unwrap(), world.resource::<crate::AppPaths>().0.map_name.clone(), world.resource::<Editor>().doc.path.clone())
        };
        let png = cache_png(&map, &path);
        let _ = std::fs::create_dir_all(png.parent().unwrap());
        let m = world.resource::<Minimap>();
        let meta = json!({"map": path.display().to_string(), "map_mtime": mtime(&path), "min": [m.min.x, m.min.y], "max": [m.max.x, m.max.y]});
        let _ = std::fs::write(png.with_extension("json"), meta.to_string());
        let flag = Arc::new(Mutex::new(false));
        let f2 = flag.clone();
        world.spawn(Screenshot::image(img)).observe(save_to_disk(png.clone())).observe(move |_: On<ScreenshotCaptured>| *f2.lock().unwrap() = true);
        let mut m = world.resource_mut::<Minimap>();
        m.saving = Some(flag);
        m.map_file = Some(png);
    }
    let saved = world.resource::<Minimap>().saving.as_ref().map(|f| *f.lock().unwrap()).unwrap_or(false);
    if saved || frames > 240 {
        if let Ok(e) = world.get_entity_mut(cam) {
            e.despawn();
        }
        let mut m = world.resource_mut::<Minimap>();
        m.cam = None;
        m.busy = false;
        m.saving = None;
        m.render_ms = m.started.map(|t| t.elapsed().as_secs_f32() * 1000.0);
    }
}

/// Source x/y under a point of the picture given in 0..1 from its top-left corner.
pub fn to_source(m: &Minimap, u: f32, v: f32) -> [f32; 2] {
    [m.min.x + u * (m.max.x - m.min.x), m.max.y - v * (m.max.y - m.min.y)]
}

/// Picture position (0..1 from top-left) of a Source x/y.
pub fn to_picture(m: &Minimap, x: f32, y: f32) -> (f32, f32) {
    ((x - m.min.x) / (m.max.x - m.min.x), (m.max.y - y) / (m.max.y - m.min.y))
}
