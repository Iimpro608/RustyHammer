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
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use serde_json::{Value, json};

use crate::editor::{Editor, WorldPart};

const LONG_SIDE: u32 = 1536;

#[derive(Resource, Default)]
pub struct Minimap {
    /// The picture on show. A redraw keeps it until the new one has come out right.
    pub image: Option<Handle<Image>>,
    /// Source x/y of the image's left-bottom and right-top corners.
    pub min: Vec2,
    pub max: Vec2,
    pub size: (u32, u32),
    pub show: bool,
    pub rendered_rev: Option<u64>,
    /// The cached PNG of the picture on show, once it is written.
    pub map_file: Option<PathBuf>,
    /// A drawing is in flight (camera, capture or writing the cache).
    pub busy: bool,
    /// The UI asked for a picture and the action has not run yet; only `request` sets `busy`.
    pub queued: bool,
    pub render_ms: Option<f32>,
    /// The cached picture is older than the map file: shown, and redrawn when the window opens.
    pub outdated: bool,
    /// Why the last drawing failed, in words for the window.
    pub error: Option<String>,
    from_disk: bool,
    job: Option<Job>,
}

struct Job {
    cam: Entity,
    target: Handle<Image>,
    min: Vec2,
    max: Vec2,
    size: (u32, u32),
    rev: u64,
    frames: u32,
    /// Frame of the next capture; pushed back after each empty one.
    capture_at: u32,
    captures: u32,
    started: std::time::Instant,
    got: Arc<Mutex<Option<Shot>>>,
    writing: Option<Arc<Mutex<Option<Result<(), String>>>>>,
}

enum Shot {
    Empty,
    Picture(Image),
}

#[derive(Component)]
pub struct MinimapCam;

/// First capture after this many frames, then again this far apart while frames come out empty.
const FIRST_CAPTURE: u32 = 6;
const RETRY_EVERY: u32 = 10;
const CAPTURES: u32 = 8;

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

/// A frame drawn before the pipelines are ready is the clear colour, or nearly all of it.
fn mostly_one_colour(img: &Image) -> bool {
    let Some(d) = img.data.as_deref() else { return true };
    let px = d.len() / 4;
    if px == 0 {
        return true;
    }
    let first = &d[..4];
    let step = (px / 8192).max(1);
    let (mut same, mut n) = (0usize, 0usize);
    for i in (0..px).step_by(step) {
        n += 1;
        if &d[i * 4..i * 4 + 4] == first {
            same += 1;
        }
    }
    same * 100 >= n * 97
}

impl Minimap {
    pub fn stale(&self, world_rev: u64) -> bool {
        self.image.is_none() || self.outdated || self.rendered_rev.map(|r| r != world_rev).unwrap_or(!self.from_disk)
    }

    pub fn json(&self) -> Value {
        json!({"ready": self.image.is_some() && !self.busy, "busy": self.busy, "queued": self.queued, "min": [self.min.x, self.min.y], "max": [self.max.x, self.max.y],
               "size": [self.size.0, self.size.1], "show": self.show, "from_disk_cache": self.from_disk, "outdated": self.outdated, "render_ms": self.render_ms,
               "error": self.error, "captures": self.job.as_ref().map(|j| j.captures),
               "cache": self.map_file.as_ref().map(|p| p.display().to_string())})
    }
}

/// Shows the cached picture. One older than the map file is still shown, marked outdated, so the window
/// has something at once while the new one is drawn.
pub fn try_disk(world: &mut World) {
    let (path, map) = {
        let ed = world.resource::<Editor>();
        (ed.doc.path.clone(), world.resource::<crate::AppPaths>().0.map_name.clone())
    };
    let png = cache_png(&map, &path);
    let meta = png.with_extension("json");
    let Ok(t) = std::fs::read_to_string(&meta) else { return };
    let Ok(v) = serde_json::from_str::<Value>(&t) else { return };
    if v["map"].as_str() != Some(&path.display().to_string()) {
        return;
    }
    let Ok(bytes) = std::fs::read(&png) else { return };
    let Ok(img) = Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::all()) else {
        return;
    };
    if mostly_one_colour(&img) {
        return;
    }
    let f = |k: &str, i: usize| v[k][i].as_f64().unwrap_or(0.0) as f32;
    let size = (img.width(), img.height());
    let h = world.resource_mut::<Assets<Image>>().add(img);
    let mut m = world.resource_mut::<Minimap>();
    m.image = Some(h);
    m.min = Vec2::new(f("min", 0), f("min", 1));
    m.max = Vec2::new(f("max", 0), f("max", 1));
    m.size = size;
    m.from_disk = true;
    m.outdated = v["map_mtime"].as_u64().is_none() || v["map_mtime"].as_u64() != mtime(&path);
    m.rendered_rev = Some(0);
    m.map_file = Some(png);
}

/// After a save, a picture drawn from the current state matches the file again.
pub fn on_saved(world: &mut World) {
    let rev = world.resource::<Editor>().revision;
    let path = world.resource::<Editor>().doc.path.clone();
    let m = world.resource::<Minimap>();
    if m.busy || m.outdated || m.from_disk || m.rendered_rev != Some(rev) {
        return;
    }
    let Some(png) = m.map_file.clone() else { return };
    let meta = json!({"map": path.display().to_string(), "map_mtime": mtime(&path), "min": [m.min.x, m.min.y], "max": [m.max.x, m.max.y]});
    let _ = std::fs::write(png.with_extension("json"), meta.to_string());
}

/// Drops a drawing that never finished, so the next request starts over. The picture on show stays.
pub fn cancel(world: &mut World) {
    let job = {
        let mut m = world.resource_mut::<Minimap>();
        m.busy = false;
        m.queued = false;
        m.job.take()
    };
    if let Some(j) = job {
        if let Ok(e) = world.get_entity_mut(j.cam) {
            e.despawn();
        }
        world.resource_mut::<Assets<Image>>().remove(&j.target);
    }
}

/// Starts drawing the picture; [`drive`] finishes it a few frames later.
pub fn request(world: &mut World) -> Result<(), String> {
    world.resource_mut::<Minimap>().queued = false;
    if world.resource::<Minimap>().job.is_some() {
        return Ok(());
    }
    let Some((lo, hi)) = world_bounds(world) else {
        let mut m = world.resource_mut::<Minimap>();
        m.busy = false;
        m.error = Some("на карте нет геометрии мира".into());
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
    let target = world.resource_mut::<Assets<Image>>().add(img);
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
        .spawn((Camera3d::default(), Camera { order: -2, ..default() }, proj, Tonemapping::None, tf, RenderTarget::Image(target.clone().into()), RenderLayers::layer(0), MinimapCam))
        .id();
    let rev = world.resource::<Editor>().revision;
    let mut m = world.resource_mut::<Minimap>();
    m.job = Some(Job {
        cam,
        target,
        min: Vec2::new(c.x - w_units / 2.0, -(c.z + d_units / 2.0)),
        max: Vec2::new(c.x + w_units / 2.0, -(c.z - d_units / 2.0)),
        size: (w, h),
        rev,
        frames: 0,
        capture_at: FIRST_CAPTURE,
        captures: 0,
        started: std::time::Instant::now(),
        got: Arc::new(Mutex::new(None)),
        writing: None,
    });
    m.busy = true;
    m.error = None;
    Ok(())
}

fn finish(world: &mut World, error: Option<String>) {
    let Some(j) = world.resource_mut::<Minimap>().job.take() else { return };
    if let Ok(e) = world.get_entity_mut(j.cam) {
        e.despawn();
    }
    if error.is_some() {
        world.resource_mut::<Assets<Image>>().remove(&j.target);
    }
    if let Some(e) = &error {
        crate::wlog!("карта сверху не нарисована: {e}");
    }
    let mut m = world.resource_mut::<Minimap>();
    m.busy = false;
    m.render_ms = Some(j.started.elapsed().as_secs_f32() * 1000.0);
    m.error = error;
}

/// Lets the camera draw, captures the target until a frame with the map in it comes out, then shows it
/// and writes the cache in the background.
pub fn drive(world: &mut World) {
    let Some((frames, capture_at, captures)) = world.resource_mut::<Minimap>().job.as_mut().map(|j| {
        j.frames += 1;
        (j.frames, j.capture_at, j.captures)
    }) else {
        return;
    };

    // the picture is already on show; the cache file is being written
    let writing = world.resource::<Minimap>().job.as_ref().and_then(|j| j.writing.clone());
    if let Some(w) = writing {
        let done = w.lock().unwrap().take();
        match done {
            Some(Ok(())) => finish(world, None),
            Some(Err(e)) => {
                crate::wlog!("карта сверху: кэш не записан: {e}");
                world.resource_mut::<Minimap>().map_file = None;
                finish(world, None);
            }
            None if frames > 4000 => finish(world, None),
            None => {}
        }
        return;
    }

    let got = world.resource::<Minimap>().job.as_ref().and_then(|j| j.got.lock().unwrap().take());
    match got {
        Some(Shot::Empty) => {
            if captures >= CAPTURES {
                finish(world, Some("кадр вышел пустым: видеокарта не успела подготовить отрисовку".into()));
            } else if let Some(j) = world.resource_mut::<Minimap>().job.as_mut() {
                j.capture_at = frames + RETRY_EVERY;
            }
            return;
        }
        Some(Shot::Picture(img)) => {
            let (map, path, unsaved) = {
                let ed = world.resource::<Editor>();
                (world.resource::<crate::AppPaths>().0.map_name.clone(), ed.doc.path.clone(), ed.revision != ed.saved_revision || ed.doc.is_dirty())
            };
            let png = cache_png(&map, &path);
            let (target, min, max, size, rev) = {
                let j = world.resource::<Minimap>().job.as_ref().unwrap();
                (j.target.clone(), j.min, j.max, j.size, j.rev)
            };
            let old = {
                let mut m = world.resource_mut::<Minimap>();
                m.min = min;
                m.max = max;
                m.size = size;
                m.rendered_rev = Some(rev);
                m.from_disk = false;
                m.outdated = false;
                m.map_file = Some(png.clone());
                m.image.replace(target)
            };
            if let Some(old) = old {
                world.resource_mut::<Assets<Image>>().remove(&old);
            }
            // a picture of unsaved edits does not match the file on disk: the next session redraws it
            let stamp = if unsaved { None } else { mtime(&path) };
            let meta = json!({"map": path.display().to_string(), "map_mtime": stamp, "min": [min.x, min.y], "max": [max.x, max.y]});
            let flag = Arc::new(Mutex::new(None));
            let f2 = flag.clone();
            std::thread::spawn(move || *f2.lock().unwrap() = Some(write_cache(&png, img, &meta)));
            if let Some(j) = world.resource_mut::<Minimap>().job.as_mut() {
                j.writing = Some(flag);
            }
            return;
        }
        None => {}
    }

    if frames == capture_at {
        let (target, flag) = {
            let mut m = world.resource_mut::<Minimap>();
            let j = m.job.as_mut().unwrap();
            j.captures += 1;
            (j.target.clone(), j.got.clone())
        };
        world.spawn(Screenshot::image(target)).observe(move |ev: On<ScreenshotCaptured>| {
            let shot = if mostly_one_colour(&ev.image) { Shot::Empty } else { Shot::Picture(ev.image.clone()) };
            *flag.lock().unwrap() = Some(shot);
        });
    }
    if frames > capture_at + 240 {
        finish(world, Some("кадр карты не пришёл от видеокарты".into()));
    }
}

/// PNG first, under a temporary name, then the description, so a half-written file is never taken.
fn write_cache(png: &std::path::Path, img: Image, meta: &Value) -> Result<(), String> {
    let dir = png.parent().ok_or("no folder")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let rgb = img.try_into_dynamic().map_err(|e| e.to_string())?.to_rgb8();
    let tmp = png.with_extension("tmp.png");
    rgb.save(&tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(png.with_extension("json"));
    std::fs::rename(&tmp, png).map_err(|e| e.to_string())?;
    std::fs::write(png.with_extension("json"), meta.to_string()).map_err(|e| e.to_string())
}

/// Source x/y under a point of the picture given in 0..1 from its top-left corner.
pub fn to_source(m: &Minimap, u: f32, v: f32) -> [f32; 2] {
    [m.min.x + u * (m.max.x - m.min.x), m.max.y - v * (m.max.y - m.min.y)]
}

/// Picture position (0..1 from top-left) of a Source x/y.
pub fn to_picture(m: &Minimap, x: f32, y: f32) -> (f32, f32) {
    ((x - m.min.x) / (m.max.x - m.min.x), (m.max.y - y) / (m.max.y - m.min.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(px: impl Fn(usize) -> [u8; 4]) -> Image {
        let mut i = Image::default();
        i.data = Some((0..64 * 64).flat_map(px).collect());
        i
    }

    #[test]
    fn clear_colour_frame_is_empty() {
        assert!(mostly_one_colour(&img(|_| [0x91, 0x85, 0x78, 255])));
        // a few stray pixels do not make it a picture
        assert!(mostly_one_colour(&img(|i| if i % 50 == 7 { [0, 0, 0, 255] } else { [0x91, 0x85, 0x78, 255] })));
        assert!(!mostly_one_colour(&img(|i| [(i % 251) as u8, (i / 7 % 256) as u8, 40, 255])));
    }
}
