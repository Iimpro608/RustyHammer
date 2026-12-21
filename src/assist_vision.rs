//! Pictures of the open map for an outside assistant: `render_view` and `pick`.
//!
//! The colour picture is drawn by the GPU through an offscreen camera, like `shot`: the person's view, camera,
//! selection and settings stay as they are. Depth, normals, the object map, the labelled picture and `pick` are
//! traced on the CPU, on background threads, against a snapshot of what the view draws (blocks, terrain, models;
//! model-less things as their boxes). The ray of each pixel is the one the GPU camera uses, so both line up.
//!
//! Coordinates are Source units, x east, y north, z up. Pixels count from the top-left corner; pixel (i, j)
//! covers [i, i+1) x [j, j+1) and its centre is (i + 0.5, j + 0.5).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::camera::visibility::RenderLayers;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{ActionResult, Pending};
use crate::layers::Layer;
use crate::pick::{self, Bvh};
use crate::scene::{to_bevy, to_source};

type D3 = [f64; 3];

/// Longest side of a picture, pixels.
pub const MAX_SIDE: u32 = 1920;
const MIN_SIDE: u32 = 16;
/// Perspective far plane, as the main view's.
const FAR: f64 = 60000.0;
const NEAR: f32 = 4.0;

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct LookAt {
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub point: Option<[f32; 3]>,
    #[serde(default)]
    pub min: Option<[f32; 3]>,
    #[serde(default)]
    pub max: Option<[f32; 3]>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Ortho {
    Named(String),
    Axis([f32; 3]),
}

/// Arguments of `render_view` and `pick`; the camera fields are shared.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct VisionReq {
    #[serde(default)]
    pub pos: Option<[f32; 3]>,
    #[serde(default)]
    pub ang: Option<[f32; 2]>,
    #[serde(default)]
    pub look_at: Option<LookAt>,
    #[serde(default)]
    pub dist: Option<f32>,
    #[serde(default)]
    pub fov: Option<f32>,
    #[serde(default)]
    pub ortho: Option<Ortho>,
    #[serde(default)]
    pub units_per_px: Option<f32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    // render_view
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub inline: bool,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub depth_range: Option<[f32; 2]>,
    #[serde(default)]
    pub objects: Option<bool>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub max_objects: Option<usize>,
    // pick
    #[serde(default)]
    pub view_id: Option<u64>,
    #[serde(default)]
    pub x: Option<f32>,
    #[serde(default)]
    pub y: Option<f32>,
    #[serde(default)]
    pub points: Option<Vec<[f32; 2]>>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub isolate: Option<Isolate>,
    /// A camera worked out in full by the caller (the tiles of a plan), used as it is.
    #[serde(skip)]
    pub preset: Option<View>,
    /// `pick` along one exact ray instead of through pixels.
    #[serde(skip)]
    pub ray: Option<RaySpec>,
}

/// A ray in Source space: start, unit direction, length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RaySpec {
    pub o: D3,
    pub d: D3,
    pub max: f64,
}

/// Only these objects and what stands within `margin` of their box go into the picture.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct Isolate {
    #[serde(default)]
    pub ids: Vec<u64>,
    #[serde(default)]
    pub margin: Option<f64>,
    /// A box kept besides the ids.
    #[serde(default)]
    pub min: Option<[f64; 3]>,
    #[serde(default)]
    pub max: Option<[f64; 3]>,
}

/// Units around an isolated object's box that are kept with it.
pub const ISOLATE_MARGIN: f64 = 64.0;

impl VisionReq {
    fn has_camera(&self) -> bool {
        self.preset.is_some() || self.pos.is_some() || self.ang.is_some() || self.look_at.is_some() || self.ortho.is_some() || self.fov.is_some() || self.width.is_some() || self.height.is_some()
    }
}

// ------------------------------------------------------------------------------------------ camera math

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Proj {
    /// Vertical field of view, radians.
    Persp { fov_y: f64 },
    /// Source units per pixel.
    Ortho { upp: f64 },
}

/// A camera in Source space. For an orthographic view `pos` is the centre of the camera plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pos: D3,
    pub fwd: D3,
    pub right: D3,
    pub up: D3,
    pub w: u32,
    pub h: u32,
    pub proj: Proj,
    /// How far along the view rays anything is drawn.
    pub far: f64,
}

fn add(a: D3, b: D3) -> D3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: D3, b: D3) -> D3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: D3, k: f64) -> D3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: D3, b: D3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: D3, b: D3) -> D3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: D3) -> D3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { mul(a, 1.0 / l) } else { a }
}
fn d3(v: [f32; 3]) -> D3 {
    [v[0] as f64, v[1] as f64, v[2] as f64]
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r2v(v: D3) -> [f64; 3] {
    [r2(v[0]), r2(v[1]), r2(v[2])]
}

/// Source view direction of pitch (down positive) and yaw (from +x towards +y), degrees.
pub fn dir_of(pitch: f64, yaw: f64) -> D3 {
    let (p, y) = (pitch.to_radians(), yaw.to_radians());
    [p.cos() * y.cos(), p.cos() * y.sin(), -p.sin()]
}

/// Right and up of a view looking along `fwd`, z up; straight up or down the picture's top is `heading`.
pub fn basis(fwd: D3, heading: D3) -> (D3, D3) {
    let fwd = norm(fwd);
    let upref = if fwd[2].abs() > 0.9999 { heading } else { [0.0, 0.0, 1.0] };
    let right = norm(cross(fwd, upref));
    (right, cross(right, fwd))
}

impl View {
    fn aspect(&self) -> f64 {
        self.w as f64 / self.h as f64
    }

    /// Half extents of the picture: tangents for a perspective, Source units for an orthographic view.
    fn half(&self) -> (f64, f64) {
        match self.proj {
            Proj::Persp { fov_y } => {
                let ty = (fov_y / 2.0).tan();
                (ty * self.aspect(), ty)
            }
            Proj::Ortho { upp } => (self.w as f64 * upp / 2.0, self.h as f64 * upp / 2.0),
        }
    }

    /// Ray through a picture point (pixel coordinates, centres at +0.5): origin and unit direction.
    pub fn ray(&self, px: f64, py: f64) -> (D3, D3) {
        let nx = 2.0 * px / self.w as f64 - 1.0;
        let ny = 1.0 - 2.0 * py / self.h as f64;
        let (hx, hy) = self.half();
        match self.proj {
            Proj::Persp { .. } => (self.pos, norm(add(self.fwd, add(mul(self.right, nx * hx), mul(self.up, ny * hy))))),
            Proj::Ortho { .. } => (add(self.pos, add(mul(self.right, nx * hx), mul(self.up, ny * hy))), self.fwd),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Picture point of a Source point and its depth along the view axis; none behind a perspective camera.
    pub fn project(&self, p: D3) -> Option<[f64; 3]> {
        let v = sub(p, self.pos);
        let (x, y, z) = (dot(v, self.right), dot(v, self.up), dot(v, self.fwd));
        let (hx, hy) = self.half();
        let (nx, ny) = match self.proj {
            Proj::Persp { .. } => {
                if z <= 1e-6 {
                    return None;
                }
                (x / (z * hx), y / (z * hy))
            }
            Proj::Ortho { .. } => (x / hx, y / hy),
        };
        Some([(nx + 1.0) / 2.0 * self.w as f64, (1.0 - ny) / 2.0 * self.h as f64, z])
    }

    pub fn json(&self) -> Value {
        let (hx, hy) = self.half();
        match self.proj {
            Proj::Persp { fov_y } => {
                let fov_x = 2.0 * hx.atan();
                let pitch = -self.fwd[2].clamp(-1.0, 1.0).asin().to_degrees();
                let yaw = self.fwd[1].atan2(self.fwd[0]).to_degrees();
                json!({
                    "projection": "perspective",
                    "pos": r2v(self.pos), "ang": [r2(pitch), r2(yaw)],
                    "forward": r2v4(self.fwd), "right": r2v4(self.right), "up": r2v4(self.up),
                    "fov_x": r2(fov_x.to_degrees()), "fov_y": r2(fov_y.to_degrees()),
                    "width": self.w, "height": self.h,
                    "pixel_to_ray": "nx = 2*px/width - 1, ny = 1 - 2*py/height (pixel centres at +0.5); dir = normalize(forward + nx*tan(fov_x/2)*right + ny*tan(fov_y/2)*up); point = pos + dir*distance",
                })
            }
            Proj::Ortho { upp } => {
                let origin = add(self.pos, add(mul(self.right, -hx), mul(self.up, hy)));
                json!({
                    "projection": "orthographic",
                    "pos": r2v(self.pos), "forward": r2v4(self.fwd), "right": r2v4(self.right), "up": r2v4(self.up),
                    "units_per_px": upp, "width": self.w, "height": self.h, "depth": r2(self.far),
                    "origin": r2v(origin),
                    "axis_x": r2v4(mul(self.right, upp)), "axis_y": r2v4(mul(self.up, -upp)),
                    "pixel_to_source": "point = origin + px*axis_x + py*axis_y + depth*forward (px, py continuous, pixel centres at +0.5; origin is the top-left corner of the picture on the camera plane, depth from that plane)",
                })
            }
        }
    }

    /// The camera the GPU draws this view with.
    fn camera(&self) -> (Transform, Projection) {
        let tf = Transform::from_translation(Vec3::from_array(to_bevy(self.pos))).looking_to(Vec3::from_array(to_bevy(self.fwd)), Vec3::from_array(to_bevy(self.up)));
        let proj = match self.proj {
            Proj::Persp { fov_y } => Projection::Perspective(PerspectiveProjection { fov: fov_y as f32, aspect_ratio: self.aspect() as f32, near: NEAR, far: self.far.max(FAR) as f32, ..default() }),
            Proj::Ortho { upp } => Projection::Orthographic(OrthographicProjection {
                near: 0.0,
                far: self.far as f32,
                scaling_mode: ScalingMode::Fixed { width: (self.w as f64 * upp) as f32, height: (self.h as f64 * upp) as f32 },
                ..OrthographicProjection::default_3d()
            }),
        };
        (tf, proj)
    }
}

fn r2v4(v: D3) -> [f64; 3] {
    let r = |x: f64| (x * 10000.0).round() / 10000.0;
    [r(v[0]), r(v[1]), r(v[2])]
}

/// Named orthographic views: (looking along, picture's top when looking straight up or down).
fn ortho_axis(o: &Ortho) -> Result<(D3, D3), String> {
    let n = match o {
        Ortho::Axis(a) => {
            let d = norm(d3(*a));
            if dot(d, d) < 0.5 {
                return Err("ortho axis is zero".into());
            }
            return Ok((d, [0.0, 1.0, 0.0]));
        }
        Ortho::Named(n) => n.as_str(),
    };
    Ok(match n {
        "top" => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        "bottom" => ([0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        "front" => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        "back" => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        "right" | "side" => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        "left" => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        _ => return Err(format!("ortho: unknown view {n:?}; top, bottom, front, back, right (side), left or an [x, y, z] direction")),
    })
}

fn corners(lo: D3, hi: D3) -> [D3; 8] {
    std::array::from_fn(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }])
}

/// Picture size: given sides kept, a missing one from the aspect, the longer side clamped to `MAX_SIDE`.
fn sides(w: Option<u32>, h: Option<u32>, aspect: f64, longest: u32) -> (u32, u32) {
    let (w, h) = match (w, h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, (w as f64 / aspect).round() as u32),
        (None, Some(h)) => ((h as f64 * aspect).round() as u32, h),
        (None, None) if aspect >= 1.0 => (longest, (longest as f64 / aspect).round() as u32),
        (None, None) => ((longest as f64 * aspect).round() as u32, longest),
    };
    let k = (MAX_SIDE as f64 / w.max(h) as f64).min(1.0);
    (((w as f64 * k).round() as u32).clamp(MIN_SIDE, MAX_SIDE), ((h as f64 * k).round() as u32).clamp(MIN_SIDE, MAX_SIDE))
}

/// An orthographic view of a box: the picture covers its extent across the view, the depth its extent along.
pub fn ortho_view(dir: D3, heading: D3, lo: D3, hi: D3, upp: Option<f64>, w: Option<u32>, h: Option<u32>) -> View {
    let fwd = norm(dir);
    let (right, up) = basis(fwd, heading);
    let c = mul(add(lo, hi), 0.5);
    let (mut ex, mut ey, mut ez) = (0.0f64, 0.0f64, 0.0f64);
    for p in corners(lo, hi) {
        let v = sub(p, c);
        ex = ex.max(dot(v, right).abs());
        ey = ey.max(dot(v, up).abs());
        ez = ez.max(dot(v, fwd).abs());
    }
    let (wr, hr) = ((2.0 * ex).max(1.0), (2.0 * ey).max(1.0));
    let (w, h, upp) = match (upp.filter(|u| *u > 0.0), w, h) {
        (Some(u), None, None) => {
            let (w, h) = sides(Some((wr / u).ceil() as u32), Some((hr / u).ceil() as u32), wr / hr, 1024);
            // clamped: the box still fits
            (w, h, u.max(wr / w as f64).max(hr / h as f64))
        }
        (Some(u), w, h) => {
            let (w, h) = sides(w.or(Some((wr / u).ceil() as u32)), h.or(Some((hr / u).ceil() as u32)), wr / hr, 1024);
            (w, h, u)
        }
        (None, w, h) => {
            let (w, h) = sides(w, h, wr / hr, 1024);
            (w, h, (wr / w as f64).max(hr / h as f64))
        }
    };
    let margin = 8.0;
    View { pos: sub(c, mul(fwd, ez + margin)), fwd, right, up, w, h, proj: Proj::Ortho { upp }, far: 2.0 * (ez + margin) }
}

/// A perspective view from `ang` that holds the whole box; `dist` overrides the distance from its centre.
pub fn look_view(ang: [f64; 2], lo: D3, hi: D3, fov_y: f64, w: u32, h: u32, dist: Option<f64>) -> View {
    let fwd = dir_of(ang[0], ang[1]);
    let (right, up) = basis(fwd, dir_of(0.0, ang[1]));
    let c = mul(add(lo, hi), 0.5);
    // the nearest distance at which every corner of the box is inside the picture, with a 5 % border
    let ty = (fov_y / 2.0).tan() * 0.95;
    let tx = ty * w as f64 / h as f64;
    let (mut fit, mut back) = (0.0f64, 0.0f64);
    for p in corners(lo, hi) {
        let v = sub(p, c);
        let (x, y, z) = (dot(v, right), dot(v, up), dot(v, fwd));
        fit = fit.max(x.abs() / tx - z).max(y.abs() / ty - z).max(NEAR as f64 * 2.0 - z);
        back = back.max(z);
    }
    let d = dist.unwrap_or(fit.max(16.0)).max(1.0);
    View { pos: sub(c, mul(fwd, d)), fwd, right, up, w, h, proj: Proj::Persp { fov_y }, far: FAR.max((d + back) * 1.05 + 64.0) }
}

pub fn eye_view(pos: D3, ang: [f64; 2], fov_y: f64, w: u32, h: u32) -> View {
    let fwd = dir_of(ang[0], ang[1]);
    let (right, up) = basis(fwd, dir_of(0.0, ang[1]));
    View { pos, fwd, right, up, w, h, proj: Proj::Persp { fov_y }, far: FAR }
}

fn fov_y_of(fov_x_deg: f64, w: u32, h: u32) -> f64 {
    2.0 * ((fov_x_deg.clamp(1.0, 170.0).to_radians() / 2.0).tan() * h as f64 / w as f64).atan()
}

// ------------------------------------------------------------------------------------------ encodings

/// Depth PNG value: 0 where nothing was hit, else 1..=65535 from near to far.
pub fn depth_code(d: f32, near: f32, far: f32) -> u16 {
    if !d.is_finite() {
        return 0;
    }
    let k = ((d - near) / (far - near).max(1e-6)).clamp(0.0, 1.0);
    1 + (k * 65534.0).round() as u16
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn depth_decode(v: u16, near: f32, far: f32) -> Option<f32> {
    (v != 0).then(|| near + (v - 1) as f32 / 65534.0 * (far - near))
}

const ID_MUL: u32 = 0x9E3779;

/// Colour of object `n` (1-based) in the object map; 0, nothing hit, is black. A bijection on 24 bits.
pub fn id_color(n: u32) -> [u8; 3] {
    let c = n.wrapping_mul(ID_MUL) & 0xFF_FFFF;
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn color_id(c: [u8; 3]) -> u32 {
    // inverse of the odd multiplier modulo 2^24, by Newton's iteration
    let mut inv: u32 = ID_MUL;
    for _ in 0..5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(ID_MUL.wrapping_mul(inv)));
    }
    let v = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
    v.wrapping_mul(inv) & 0xFF_FFFF
}

pub fn normal_rgb(n: [f32; 3]) -> [u8; 3] {
    std::array::from_fn(|k| ((n[k].clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8)
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ the scene

#[derive(Clone, Debug)]
pub struct Obj {
    pub kind: &'static str,
    pub id: u64,
    pub class: String,
    pub model: Option<String>,
    pub name: Option<String>,
    /// A block's brush entity.
    pub entity: Option<u64>,
    /// A terrain patch's side of its brush.
    pub side: Option<usize>,
    pub material: Option<String>,
    pub lo: D3,
    pub hi: D3,
    /// What it does to a player: solid, clip, trigger, water, ground, model, nonsolid (a model without
    /// collision) or box (a thing without a model).
    pub tag: &'static str,
}

impl Obj {
    fn json(&self) -> Value {
        let mut v = json!({"kind": self.kind, "id": self.id, "class": self.class, "min": r2v(self.lo), "max": r2v(self.hi)});
        if let Some(m) = &self.model {
            v["model"] = json!(m);
        }
        if let Some(n) = &self.name {
            v["name"] = json!(n);
        }
        if let Some(e) = self.entity {
            v["entity"] = json!(e);
        }
        if let Some(s) = self.side {
            v["side"] = json!(s);
        }
        if let Some(m) = &self.material {
            v["material"] = json!(m);
        }
        v
    }
}

struct Inst {
    /// A model's triangles in its own space; none for a thing drawn as an icon, traced as its box.
    bvh: Option<Arc<Bvh>>,
    world_from_local: Mat4,
    lo: Vec3,
    hi: Vec3,
    obj: u32,
}

#[derive(Default)]
struct Raw {
    tris: Vec<[Vec3; 3]>,
    tags: Vec<u64>,
    insts: Vec<Inst>,
    objs: Vec<Obj>,
}

#[derive(Clone, Copy)]
struct INode {
    lo: Vec3,
    hi: Vec3,
    /// leaf: first instance index and count; inner: left child, right is left + 1
    start: u32,
    count: u32,
}

/// What the view draws, frozen for tracing on other threads. Bevy space inside, object numbers 1-based.
pub struct Scene {
    tris: Bvh,
    insts: Vec<Inst>,
    nodes: Vec<INode>,
    pub objs: Vec<Obj>,
}

#[derive(Clone, Copy, Debug)]
pub struct Tr {
    pub t: f32,
    /// Bevy space, facing the ray.
    pub n: Vec3,
    pub obj: u32,
}

impl Scene {
    fn build(raw: Raw) -> Scene {
        let Raw { tris, tags, mut insts, objs } = raw;
        let tris = Bvh::tagged(tris, tags);
        let mut nodes = Vec::new();
        if !insts.is_empty() {
            let n = insts.len();
            nodes.push(INode { lo: Vec3::ZERO, hi: Vec3::ZERO, start: 0, count: n as u32 });
            let mut stack = vec![0usize];
            while let Some(ni) = stack.pop() {
                let (s, c) = (nodes[ni].start as usize, nodes[ni].count as usize);
                let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                for i in &insts[s..s + c] {
                    lo = lo.min(i.lo);
                    hi = hi.max(i.hi);
                }
                nodes[ni].lo = lo;
                nodes[ni].hi = hi;
                if c <= 4 {
                    continue;
                }
                let ext = hi - lo;
                let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
                let mid = c / 2;
                insts[s..s + c].select_nth_unstable_by(mid, |a, b| (a.lo[axis] + a.hi[axis]).total_cmp(&(b.lo[axis] + b.hi[axis])));
                let left = nodes.len();
                nodes.push(INode { lo: Vec3::ZERO, hi: Vec3::ZERO, start: s as u32, count: mid as u32 });
                nodes.push(INode { lo: Vec3::ZERO, hi: Vec3::ZERO, start: (s + mid) as u32, count: (c - mid) as u32 });
                nodes[ni].start = left as u32;
                nodes[ni].count = 0;
                stack.push(left);
                stack.push(left + 1);
            }
        }
        Scene { tris, insts, nodes, objs }
    }

    /// The nearest surface on a Bevy-space ray with a unit direction.
    pub fn trace(&self, o: Vec3, d: Vec3, max_t: f32) -> Option<Tr> {
        let mut best = self.tris.ray_tag(o, d, max_t).map(|(h, tag)| Tr { t: h.t, n: h.normal, obj: tag as u32 });
        if self.nodes.is_empty() {
            return best;
        }
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let n = self.nodes[ni as usize];
            let limit = best.map_or(max_t, |b| b.t);
            match pick::slab(o, inv, n.lo, n.hi) {
                Some(t0) if t0 < limit => {}
                _ => continue,
            }
            if n.count == 0 {
                stack.push(n.start);
                stack.push(n.start + 1);
                continue;
            }
            for i in &self.insts[n.start as usize..(n.start + n.count) as usize] {
                let limit = best.map_or(max_t, |b| b.t);
                let Some(t0) = pick::slab(o, inv, i.lo, i.hi) else { continue };
                if t0 >= limit {
                    continue;
                }
                let hit = match &i.bvh {
                    Some(b) => pick::ray_model(b, &i.world_from_local, o, d, limit).map(|h| (h.t, h.normal)),
                    // a camera inside an icon's box does not see it
                    None if t0 > 0.0 => Some((t0, box_normal(o + d * t0, i.lo, i.hi))),
                    None => None,
                };
                if let Some((t, nrm)) = hit.filter(|h| h.0 < limit && h.0 > 0.0) {
                    best = Some(Tr { t, n: nrm, obj: i.obj });
                }
            }
        }
        best
    }

    /// Every surface on a Bevy-space ray with a unit direction up to `max_t`, nearest first: distance, normal
    /// facing the ray, object, and whether the ray goes into the object there (false: comes out of it).
    pub fn trace_all(&self, o: Vec3, d: Vec3, max_t: f32) -> Vec<(f32, Vec3, u32, bool)> {
        let mut out = Vec::new();
        let mut tri = Vec::new();
        self.tris.ray_all_tag(o, d, max_t, &mut tri);
        out.extend(tri.into_iter().map(|(h, tag)| (h.t, h.normal, tag as u32, !h.along)));
        let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
        for i in &self.insts {
            let Some((t0, t1)) = pick::slab_span(o, inv, i.lo, i.hi) else { continue };
            if t0 >= max_t {
                continue;
            }
            match &i.bvh {
                Some(b) => {
                    let mut hits = Vec::new();
                    pick::ray_model_all(b, &i.world_from_local, o, d, max_t, &mut hits);
                    out.extend(hits.into_iter().map(|h| (h.t, h.normal, i.obj, !h.along)));
                }
                None => {
                    if t0 > 0.0 {
                        out.push((t0, box_normal(o + d * t0, i.lo, i.hi), i.obj, true));
                    }
                    if t1 < max_t {
                        out.push((t1, -box_normal(o + d * t1, i.lo, i.hi), i.obj, false));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        // a ray through an edge shared by two triangles of one face meets it twice
        out.dedup_by(|b, a| a.2 == b.2 && a.3 == b.3 && (b.0 - a.0).abs() <= 1e-3 * a.0.abs().max(1.0));
        out
    }

    #[cfg(test)]
    pub fn for_tests(objs: Vec<Obj>) -> Scene {
        Scene { tris: Bvh::new(vec![]), insts: vec![], nodes: vec![], objs }
    }

    /// Triangles in Bevy space, each tagged with its object number.
    #[cfg(test)]
    pub fn for_tests_tris(tris: Vec<[Vec3; 3]>, tags: Vec<u64>, objs: Vec<Obj>) -> Scene {
        Scene::build(Raw { tris, tags, insts: vec![], objs })
    }

    pub fn obj(&self, n: u32) -> Option<&Obj> {
        n.checked_sub(1).and_then(|i| self.objs.get(i as usize))
    }
}

/// Outward normal of the box face a point lies on.
fn box_normal(p: Vec3, lo: Vec3, hi: Vec3) -> Vec3 {
    let c = (lo + hi) / 2.0;
    let e = ((hi - lo) / 2.0).max(Vec3::splat(1e-3));
    let q = (p - c) / e;
    let a = q.abs();
    if a.x >= a.y && a.x >= a.z {
        Vec3::X * q.x.signum()
    } else if a.y >= a.z {
        Vec3::Y * q.y.signum()
    } else {
        Vec3::Z * q.z.signum()
    }
}

pub(crate) fn src_box(lo: Vec3, hi: Vec3) -> (D3, D3) {
    let (a, b) = (d3(to_source(lo)), d3(to_source(hi)));
    (std::array::from_fn(|k| a[k].min(b[k])), std::array::from_fn(|k| a[k].max(b[k])))
}

/// What goes into the snapshot.
#[derive(Clone, Debug, PartialEq, Hash)]
struct Filter {
    helpers: bool,
    /// Only these layers, instead of what the view shows.
    layers: Option<BTreeSet<&'static str>>,
    only: Option<Only>,
    /// The collision pass: what a player bumps into, so nodraw walls come in and models are their .phy hulls.
    collision: bool,
}

/// An isolated picture: these ids, and whatever box meets `area` (whole units, min then max).
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct Only {
    pub ids: BTreeSet<u64>,
    pub area: Option<[i64; 6]>,
}

impl Filter {
    fn of(world: &World, r: &VisionReq) -> Result<Filter, String> {
        let layers = match &r.layers {
            None => None,
            Some(v) => Some(v.iter().map(|s| Layer::from_code(s).map(|l| l.code()).ok_or_else(|| format!("layers: unknown layer {s:?}"))).collect::<Result<_, String>>()?),
        };
        let only = match &r.isolate {
            None => None,
            Some(i) => Some(only_of(world, i)?),
        };
        let collision = r.passes.as_ref().is_some_and(|p| p.iter().any(|s| s == "collision"));
        Ok(Filter { helpers: r.helpers.unwrap_or(true), layers, only, collision })
    }

    /// Whether an object with these ids (its own, its brush entity's) and box goes into an isolated picture.
    fn keeps(&self, ids: &[u64], lo: D3, hi: D3) -> bool {
        let Some(o) = &self.only else { return true };
        ids.iter().any(|i| o.ids.contains(i)) || o.area.is_some_and(|a| (0..3).all(|k| lo[k] <= a[k + 3] as f64 && hi[k] >= a[k] as f64))
    }

    fn shows(&self, l: Layer, by_view: bool) -> bool {
        match &self.layers {
            Some(s) => s.contains(l.code()),
            None => by_view,
        }
    }
}

fn mix(mut x: u64) -> u64 {
    // splitmix64 finaliser
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Hash of a set of ids that does not depend on their order.
pub fn set_hash(ids: impl Iterator<Item = u64>) -> u64 {
    ids.fold(0u64, |a, id| a.wrapping_add(mix(id)))
}

/// What the map holds for a view with this filter: changes with an edit, another map or tab, a thing or a
/// block hidden or shown, a layer switched. Not with the foliage distance, which follows the person's camera.
fn content_key(world: &World, f: &Filter) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    f.hash(&mut h);
    world.resource::<crate::Loaded>().at.hash(&mut h);
    let ed = world.resource::<crate::editor::Editor>();
    (ed.revision, &ed.doc.path).hash(&mut h);
    if let Some(t) = world.get_resource::<crate::terrain::Terrain>() {
        (t.rev, t.patches.len()).hash(&mut h);
    }
    let v = world.resource::<crate::editor::ViewState>();
    (set_hash(v.hidden.iter().copied()), v.only_mine).hash(&mut h);
    let mut off: Vec<&str> = v.layers_off.iter().map(|l| l.code()).collect();
    off.sort();
    off.hash(&mut h);
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        let off = set_hash(b.info.keys().filter(|id| !b.layer_on(**id)).copied());
        (set_hash(b.hidden.iter().copied()), b.info.len(), off).hash(&mut h);
    }
    let ents = world.resource::<crate::editor::Ents>();
    (ents.pick.len(), set_hash(ents.backstage.iter().copied())).hash(&mut h);
    h.finish()
}

/// [`content_key`] and the things the foliage distance leaves out now: the key of a snapshot.
fn scene_key(world: &World, f: &Filter) -> u64 {
    let culled = if f.layers.is_none() { set_hash(world.resource::<crate::editor::ViewState>().culled.iter().copied()) } else { 0 };
    content_key(world, f) ^ mix(culled ^ 0x5EED)
}

fn owner_class(doc: &crate::doc::Doc, o: &crate::doc::SolidOwner) -> (String, Option<u64>, Option<String>) {
    use crate::doc::SolidOwner;
    match o {
        SolidOwner::World => ("worldspawn".into(), None, None),
        SolidOwner::Entity(id) => {
            let e = doc.get(*id);
            (e.map_or("".into(), |e| e.class().to_string()), Some(*id), e.and_then(|e| e.get("targetname")).map(str::to_string))
        }
        SolidOwner::New { id, kv, .. } => {
            let g = |k: &str| kv.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
            (g("classname").unwrap_or_default(), Some(*id), g("targetname"))
        }
    }
}

/// Copies the drawn scene a slice per frame, so a big map does not stall the person's view; the copy is
/// thrown away and begun again if the map changes meanwhile.
struct Snap {
    f: Filter,
    key: u64,
    stage: u8,
    ids: Vec<u64>,
    i: usize,
    raw: Raw,
    /// Collision shapes read so far, by model path.
    shapes: HashMap<String, Option<Arc<crate::phy::Shape>>>,
}

impl Snap {
    fn new(world: &World, f: Filter) -> Snap {
        let key = scene_key(world, &f);
        let mut ids: Vec<u64> = world.get_resource::<crate::brushes::Brushes>().map(|b| b.info.keys().copied().collect()).unwrap_or_default();
        ids.sort_unstable();
        Snap { f, key, stage: 0, ids, i: 0, raw: Raw::default(), shapes: HashMap::new() }
    }

    fn shape(&mut self, world: &World, model: &str) -> Option<Arc<crate::phy::Shape>> {
        let key = model.to_ascii_lowercase().replace('\\', "/");
        self.shapes
            .entry(key.clone())
            .or_insert_with(|| {
                let path = format!("{}.phy", key.strip_suffix(".mdl").unwrap_or(&key));
                let vfs = world.get_resource::<crate::assets::Lib>()?.vfs.clone();
                vfs.read(&path).and_then(|b| crate::phy::parse(&b)).map(Arc::new)
            })
            .clone()
    }

    /// Copies for about `budget`; true once all is copied.
    fn step(&mut self, world: &World, budget: Duration) -> bool {
        let t0 = Instant::now();
        loop {
            let n = match self.stage {
                0 => self.ids.len(),
                1 => world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.patches.len()),
                2 => self.ids.len(),
                _ => return true,
            };
            while self.i < n {
                match self.stage {
                    0 => self.brush(world, self.ids[self.i]),
                    1 => self.patch(world, self.i),
                    _ => self.thing(world, self.ids[self.i]),
                }
                self.i += 1;
                if self.i % 32 == 0 && t0.elapsed() >= budget {
                    return false;
                }
            }
            self.stage += 1;
            self.i = 0;
            if self.stage == 2 {
                let mut ids: Vec<u64> = world.resource::<crate::editor::Ents>().pick.keys().copied().collect();
                ids.sort_unstable();
                self.ids = ids;
            }
        }
    }

    fn brush(&mut self, world: &World, id: u64) {
        let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return };
        let Some(i) = b.info.get(&id) else { return };
        let (f, raw) = (&self.f, &mut self.raw);
        let helper = i.geo.trigger || i.geo.clip;
        if i.geo.disp || b.hidden.contains(&id) || (helper && !f.helpers) {
            return;
        }
        // what a player feels, as the walking checks see it: nodraw still stops, func_illusionary does not
        let feel = if f.collision && !i.geo.trigger { crate::assist_space::player_kind(&world.resource::<crate::editor::Editor>().doc, id, i.geo.water) } else { None };
        let nodraw = i.geo.tools && !helper;
        if nodraw && !feel.is_some_and(|k| k.1) {
            return;
        }
        let layer = if helper { Layer::Helpers } else if i.geo.water { Layer::Water } else { Layer::Brushes };
        if !f.shows(layer, b.layer_on(id)) {
            return;
        }
        let own = [id, i.owner.entity().unwrap_or(id)];
        if !f.keeps(&own, i.geo.lo, i.geo.hi) {
            return;
        }
        let n0 = raw.tris.len();
        crate::brushes::brush_tris(b, id, &mut raw.tris);
        let ed = world.resource::<crate::editor::Editor>();
        if raw.tris.len() == n0 && feel.is_some() {
            // faces the view does not draw (nodraw and the like): from the brush's planes
            if let Some(solid) = ed.doc.solid(id).and_then(crate::brushedit::parse) {
                for face in crate::brush::solid_faces(&solid).0 {
                    let v: Vec<Vec3> = face.verts.iter().map(|p| Vec3::from_array(to_bevy(*p))).collect();
                    for k in 1..v.len().saturating_sub(1) {
                        raw.tris.push([v[0], v[k], v[k + 1]]);
                    }
                }
            }
        }
        if raw.tris.len() == n0 {
            return;
        }
        let (class, entity, name) = owner_class(&ed.doc, &i.owner);
        let tag = match feel {
            _ if i.geo.trigger => "trigger",
            Some(("water", _)) => "water",
            Some(("clip", true)) => "clip",
            Some((_, false)) => "passable",
            Some(_) if nodraw => "nodraw",
            Some(_) => "solid",
            None if i.geo.clip => "clip",
            None if i.geo.water => "water",
            None => "solid",
        };
        raw.objs.push(Obj { kind: "block", id, class, model: None, name, entity, side: None, material: None, lo: i.geo.lo, hi: i.geo.hi, tag });
        raw.tags.resize(raw.tris.len(), raw.objs.len() as u64);
    }

    fn patch(&mut self, world: &World, k: usize) {
        let Some(p) = world.get_resource::<crate::terrain::Terrain>().and_then(|t| t.patches.get(k)) else { return };
        let ed = world.resource::<crate::editor::Editor>();
        let owner = ed.doc.solid_owner(p.solid).and_then(|o| o.entity()).unwrap_or(p.solid);
        if world.get_resource::<crate::brushes::Brushes>().is_some_and(|b| b.hidden.contains(&p.solid)) || !self.f.keeps(&[p.solid, owner], p.lo, p.hi) {
            return;
        }
        let raw = &mut self.raw;
        let v = |k: u32| Vec3::from_array(to_bevy(p.pos[k as usize]));
        raw.tris.extend(p.tris.iter().map(|t| [v(t[0]), v(t[1]), v(t[2])]));
        let class = ed.doc.solid_owner(p.solid).map_or("worldspawn".into(), |o| owner_class(&ed.doc, o).0);
        raw.objs.push(Obj { kind: "terrain", id: p.solid, class, model: None, name: None, entity: None, side: Some(p.side), material: Some(p.material.clone()), lo: p.lo, hi: p.hi, tag: "ground" });
        raw.tags.resize(raw.tris.len(), raw.objs.len() as u64);
    }

    fn thing(&mut self, world: &World, id: u64) {
        let ents = world.resource::<crate::editor::Ents>();
        let view = world.resource::<crate::editor::ViewState>();
        let f = &self.f;
        let Some(p) = ents.pick.get(&id) else { return };
        if view.hidden.contains(&id) || ents.backstage.contains(&id) {
            return;
        }
        let shown = match (&f.layers, ents.layer.get(&id)) {
            (Some(_), Some(l)) => f.shows(*l, true),
            (Some(_), None) => false,
            (None, _) => !view.culled.contains(&id),
        };
        if !shown {
            return;
        }
        let pose = ents.poses.get(&id).copied().unwrap_or(crate::model::ModelPose::Rest);
        let bvh = p.model.as_ref().and_then(|m| world.resource::<crate::assets::Lib>().models.get(m)).map(|rt| rt.bvh_for(pose).clone());
        if bvh.is_none() && !f.helpers {
            return;
        }
        let Some(e) = world.resource::<crate::editor::Editor>().doc.get(id) else { return };
        let (lo, hi) = src_box(p.lo, p.hi);
        if !f.keeps(&[id], lo, hi) {
            return;
        }
        let collides = e.get("model").is_some_and(|m| crate::assist_space::thing_collides(e, m));
        let mut hulls: Vec<[Vec3; 3]> = Vec::new();
        if self.f.collision && collides && bvh.is_some() {
            let e = e.clone();
            if let Some(s) = e.get("model").and_then(|m| self.shape(world, m)) {
                for h in crate::assist_scene::thing_hulls(&e, &s) {
                    let v: Vec<Vec3> = h.iter().map(|p| Vec3::from_array(to_bevy(*p))).collect();
                    for t in crate::assist_scene::hull_tris(&h).unwrap_or_default() {
                        hulls.push(t.map(|k| v[k]));
                    }
                }
            }
        }
        let tag = match &bvh {
            None => "box",
            Some(_) if !collides => "nonsolid",
            Some(_) if self.f.collision && hulls.is_empty() => "unknown",
            Some(_) => "model",
        };
        let raw = &mut self.raw;
        raw.objs.push(Obj {
            kind: "thing",
            id,
            class: e.class().to_string(),
            model: e.get("model").map(str::to_string),
            name: e.get("targetname").map(str::to_string),
            entity: None,
            side: None,
            material: None,
            lo,
            hi,
            tag,
        });
        if hulls.is_empty() {
            raw.insts.push(Inst { bvh, world_from_local: p.world_from_local, lo: p.lo, hi: p.hi, obj: raw.objs.len() as u32 });
        } else {
            // the collision pass draws a model as the game's physics sees it
            raw.tris.extend(hulls);
            raw.tags.resize(raw.tris.len(), raw.objs.len() as u64);
        }
    }
}

// ------------------------------------------------------------------------------------------ tracing

/// Per pixel: distance along the ray (infinite where nothing), the Source normal as `normal_rgb`, object number.
/// 11 bytes a pixel.
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub t: Vec<f32>,
    pub n: Vec<[u8; 3]>,
    pub obj: Vec<u32>,
}

fn ray_bevy(v: &View, px: f64, py: f64) -> (Vec3, Vec3) {
    let (o, d) = v.ray(px, py);
    (Vec3::from_array(to_bevy(o)), Vec3::from_array(to_bevy(d)))
}

fn threads() -> usize {
    (crate::bg::workers() / 2).clamp(1, 6)
}

fn trace_frame(scene: &Scene, v: &View) -> Frame {
    let (w, h) = (v.w as usize, v.h as usize);
    let mut t = vec![f32::INFINITY; w * h];
    let mut n = vec![[0u8; 3]; w * h];
    let mut obj = vec![0u32; w * h];
    let next = AtomicUsize::new(0);
    let rows: Vec<Mutex<(&mut [f32], &mut [[u8; 3]], &mut [u32])>> =
        t.chunks_mut(w).zip(n.chunks_mut(w)).zip(obj.chunks_mut(w)).map(|((a, b), c)| Mutex::new((a, b, c))).collect();
    std::thread::scope(|s| {
        for _ in 0..threads() {
            s.spawn(|| {
                crate::bg::lower();
                loop {
                    let y = next.fetch_add(1, Ordering::Relaxed);
                    if y >= h {
                        break;
                    }
                    let mut row = rows[y].lock().unwrap();
                    for x in 0..w {
                        let (o, d) = ray_bevy(v, x as f64 + 0.5, y as f64 + 0.5);
                        if let Some(hit) = scene.trace(o, d, v.far as f32) {
                            row.0[x] = hit.t;
                            row.1[x] = normal_rgb(to_source(hit.n));
                            row.2[x] = hit.obj;
                        }
                    }
                }
            });
        }
    });
    drop(rows);
    Frame { w: v.w, h: v.h, t, n, obj }
}

/// An object as seen in a frame.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub pixels: u32,
    pub rect: [u32; 4],
    /// The pixel to write its label on: the one of its own nearest its pixels' centre.
    pub label: [u32; 2],
    pub nearest: f32,
}

pub fn seen(f: &Frame) -> HashMap<u32, Seen> {
    let mut acc: HashMap<u32, (Seen, f64, f64)> = HashMap::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let i = (y * f.w + x) as usize;
            let o = f.obj[i];
            if o == 0 {
                continue;
            }
            let e = acc.entry(o).or_insert_with(|| (Seen { pixels: 0, rect: [x, y, x, y], label: [x, y], nearest: f32::INFINITY }, 0.0, 0.0));
            e.0.pixels += 1;
            e.0.rect = [e.0.rect[0].min(x), e.0.rect[1].min(y), e.0.rect[2].max(x), e.0.rect[3].max(y)];
            e.0.nearest = e.0.nearest.min(f.t[i]);
            e.1 += x as f64;
            e.2 += y as f64;
        }
    }
    let centre: HashMap<u32, (f64, f64)> = acc.iter().map(|(k, v)| (*k, (v.1 / v.0.pixels as f64, v.2 / v.0.pixels as f64))).collect();
    let mut best: HashMap<u32, f64> = HashMap::new();
    for y in 0..f.h {
        for x in 0..f.w {
            let o = f.obj[(y * f.w + x) as usize];
            let Some(c) = centre.get(&o) else { continue };
            let d = (x as f64 - c.0).powi(2) + (y as f64 - c.1).powi(2);
            if best.get(&o).is_none_or(|b| d < *b) {
                best.insert(o, d);
                acc.get_mut(&o).unwrap().0.label = [x, y];
            }
        }
    }
    acc.into_iter().map(|(k, v)| (k, v.0)).collect()
}

// ------------------------------------------------------------------------------------------ pictures

fn save_depth(f: &Frame, path: &Path, range: Option<[f32; 2]>) -> Result<(f32, f32), String> {
    let [near, far] = range.unwrap_or_else(|| {
        let hits = f.t.iter().filter(|t| t.is_finite());
        let (lo, hi) = hits.fold((f32::MAX, f32::MIN), |a, t| (a.0.min(*t), a.1.max(*t)));
        if lo > hi { [0.0, 1.0] } else { [lo.floor(), hi.ceil().max(lo.floor() + 1.0)] }
    });
    let data: Vec<u16> = f.t.iter().map(|t| depth_code(*t, near, far)).collect();
    let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(f.w, f.h, data).ok_or("depth buffer size")?;
    img.save(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((near, far))
}

fn save_rgb(f: &Frame, path: &Path, px: impl Fn(usize) -> [u8; 3]) -> Result<(), String> {
    let mut img = image::RgbImage::new(f.w, f.h);
    for (i, p) in img.pixels_mut().enumerate() {
        *p = image::Rgb(px(i));
    }
    img.save(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// 3x5 digits, rows top to bottom, bit 2 the left column.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Label background by kind: block blue, thing red, terrain green.
fn kind_color(kind: &str) -> [u8; 3] {
    match kind {
        "block" => [30, 70, 170],
        "terrain" => [30, 120, 50],
        _ => [170, 30, 30],
    }
}

const SCALE: u32 = 2;

fn label_size(text: &str) -> (u32, u32) {
    (text.len() as u32 * 4 * SCALE + 2 * SCALE, 5 * SCALE + 2 * SCALE)
}

fn draw_label(img: &mut image::RgbImage, at: [u32; 2], text: &str, bg: [u8; 3]) -> [u32; 4] {
    let (w, h) = label_size(text);
    let x0 = at[0].saturating_sub(w / 2).min(img.width().saturating_sub(w));
    let y0 = at[1].saturating_sub(h / 2).min(img.height().saturating_sub(h));
    for y in y0..(y0 + h).min(img.height()) {
        for x in x0..(x0 + w).min(img.width()) {
            img.put_pixel(x, y, image::Rgb(bg));
        }
    }
    for (k, ch) in text.bytes().enumerate() {
        let Some(g) = ch.checked_sub(b'0').and_then(|d| DIGITS.get(d as usize)) else { continue };
        for (row, bits) in g.iter().enumerate() {
            for col in 0..3u32 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                for sy in 0..SCALE {
                    for sx in 0..SCALE {
                        let x = x0 + SCALE + (k as u32 * 4 + col) * SCALE + sx;
                        let y = y0 + SCALE + row as u32 * SCALE + sy;
                        if x < img.width() && y < img.height() {
                            img.put_pixel(x, y, image::Rgb([255, 255, 255]));
                        }
                    }
                }
            }
        }
    }
    [x0, y0, x0 + w, y0 + h]
}

/// Outlines of the objects over a base picture and their ids, biggest first, none over another label.
fn labelled(base: &mut image::RgbImage, f: &Frame, scene: &Scene, seen: &HashMap<u32, Seen>) -> Vec<u32> {
    let (w, h) = (f.w, f.h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let o = f.obj[i];
            let edge = (x + 1 < w && f.obj[i + 1] != o) || (y + 1 < h && f.obj[i + w as usize] != o);
            if edge {
                base.put_pixel(x, y, image::Rgb([255, 230, 0]));
            }
        }
    }
    let mut order: Vec<(&u32, &Seen)> = seen.iter().collect();
    order.sort_by(|a, b| b.1.pixels.cmp(&a.1.pixels).then(a.0.cmp(b.0)));
    let mut taken: Vec<[u32; 4]> = Vec::new();
    let mut out = Vec::new();
    let min_px = 60;
    for (n, s) in order {
        let Some(o) = scene.obj(*n) else { continue };
        let text = o.id.to_string();
        let (lw, lh) = label_size(&text);
        if s.pixels < min_px || s.pixels < lw * lh / 3 {
            continue;
        }
        let x0 = s.label[0].saturating_sub(lw / 2).min(w.saturating_sub(lw));
        let y0 = s.label[1].saturating_sub(lh / 2).min(h.saturating_sub(lh));
        let r = [x0, y0, x0 + lw, y0 + lh];
        if taken.iter().any(|t| r[0] < t[2] && t[0] < r[2] && r[1] < t[3] && t[1] < r[3]) {
            continue;
        }
        taken.push(draw_label(base, s.label, &text, kind_color(o.kind)));
        out.push(*n);
    }
    out
}

// ------------------------------------------------------------------------------------------ jobs

/// Pixels traced on the CPU for one picture (11 bytes each), and pixels of all pictures of one request.
pub const MAX_TRACE_PX: u64 = 1920 * 1080;
pub const MAX_PX: u64 = 1920 * 1080 * 5;
/// Views kept for `pick`, enough for a whole series of pictures. Views share their scene while the map stays
/// the same, so it is the scenes that are counted: the newest few keep theirs, older views must be rendered again.
const KEEP_VIEWS: usize = 48;
const KEEP_SCENES: usize = 3;
/// Requests waiting behind the one being made; more are refused as busy.
const MAX_WAITING: usize = 4;
/// Objects listed in a reply unless asked for more: the biggest in the picture first.
const DEFAULT_OBJECTS: usize = 300;
/// Main-thread time a frame for copying the scene.
const SNAP_BUDGET: Duration = Duration::from_millis(3);
/// Gizmos (handles, frames of things without a model, axis and grid lines) draw on this layer alone: the
/// person's view sees it, a picture with `helpers: false` does not.
pub const HELPER_LAYER: usize = 28;

#[derive(Resource, Default)]
pub struct Vision {
    cache: Option<(u64, Arc<Scene>)>,
    views: VecDeque<Shown>,
    next_view: u64,
    job: Option<Job>,
    waiting: VecDeque<(bool, VisionReq, Pending)>,
    count: u32,
}

/// A picture `pick` can ask about.
struct Shown {
    id: u64,
    view: View,
    filter: Filter,
    content: u64,
    loaded_at: Option<Instant>,
    scene: Option<Arc<Scene>>,
}

struct Gpu {
    cam: Entity,
    image: Handle<Image>,
    path: PathBuf,
    frames: u32,
    requested: bool,
    captured: Arc<Mutex<bool>>,
    done_at: Option<Instant>,
}

enum CpuWork {
    None,
    Frame,
    Points(Vec<[f64; 2]>),
    Ray(RaySpec),
}

enum CpuOut {
    None,
    Frame(Frame),
    Points(Vec<Option<Tr>>),
    Ray(Vec<(f32, Vec3, u32, bool)>),
}

enum What {
    Render { files: Files, passes: Vec<String>, look: &'static str, notes: Vec<String>, view_id: u64, qa: crate::assist_look::Qa },
    Pick { view_id: Option<u64> },
}

pub struct Job {
    p: Pending,
    what: What,
    req: VisionReq,
    view: View,
    filter: Filter,
    /// What to trace; taken when the tracing starts.
    work: Option<CpuWork>,
    started: Instant,
    loaded_at: Option<Instant>,
    gpu: Option<Gpu>,
    snap: Option<Snap>,
    restarts: u32,
    /// Snapshot key and content key of the scene being traced.
    keys: Option<(u64, u64)>,
    scene: Option<Arc<Scene>>,
    cpu: Option<Mutex<mpsc::Receiver<(Arc<Scene>, CpuOut, f64)>>>,
    out: Option<CpuOut>,
    cpu_ms: f64,
}

struct Files {
    dir: PathBuf,
    stem: String,
    /// Written to a scratch folder for the inline reply only, removed after.
    temp: bool,
}

impl Files {
    fn path(&self, pass: &str) -> PathBuf {
        self.dir.join(format!("{}_{pass}.png", self.stem))
    }
}

fn answer(p: Pending, r: ActionResult) {
    if let Some(tx) = p.reply {
        let _ = tx.send(r);
    }
}

pub const PASSES: [&str; 10] = ["color", "depth", "normals", "ids", "labels", "shaded", "wire", "collision", "overlaps", "texel"];

/// A picture name: letters, digits, `_`, `-` and single dots inside, so it stays a plain file name.
pub fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && !s.starts_with('.') && !s.ends_with('.') && !s.contains("..") && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
}

fn view_of(world: &mut World, r: &VisionReq) -> Result<View, String> {
    let main = {
        let mut q = world.query_filtered::<(&Transform, &Projection), (With<crate::MainCam>, Without<crate::actions::ShotCam>)>();
        q.single(world).ok().map(|(t, p)| (*t, p.clone()))
    };
    let (main_tf, main_proj) = main.ok_or("no camera")?;
    let main_fov_y = if let Projection::Perspective(p) = &main_proj { p.fov as f64 } else { 62f64.to_radians() };
    let main_pos = d3(to_source(main_tf.translation));
    let mf = d3(to_source(main_tf.forward().as_vec3()));
    let main_ang = [-mf[2].clamp(-1.0, 1.0).asin().to_degrees(), mf[1].atan2(mf[0]).to_degrees()];
    if let Some(v) = r.preset {
        return Ok(v);
    }
    let target = match &r.look_at {
        Some(l) => Some(target_box(world, l)?),
        None => None,
    };
    if let Some(o) = &r.ortho {
        let (dir, heading) = ortho_axis(o)?;
        let (lo, hi) = match target {
            Some(b) => b,
            None => map_box(world).ok_or("the map is empty: give look_at")?,
        };
        return Ok(ortho_view(dir, heading, lo, hi, r.units_per_px.map(|u| u as f64), r.width, r.height));
    }
    let (w, h) = sides(r.width, r.height, 16.0 / 9.0, 1280);
    let fov_y = r.fov.map_or(main_fov_y, |f| fov_y_of(f as f64, w, h));
    let ang = r.ang.map_or(if target.is_some() { [35.0, 45.0] } else { main_ang }, |a| [a[0] as f64, a[1] as f64]);
    if !(-90.0..=90.0).contains(&ang[0]) {
        return Err("ang: pitch must be within -90..90".into());
    }
    Ok(match (target, r.pos) {
        (Some((lo, hi)), None) => look_view(ang, lo, hi, fov_y, w, h, r.dist.map(|d| d as f64)),
        (Some((lo, hi)), Some(p)) => {
            // from a given point towards the target's centre
            let pos = d3(p);
            let c = mul(add(lo, hi), 0.5);
            let d = norm(sub(c, pos));
            if dot(d, d) < 0.5 {
                return Err("pos is at the look_at centre".into());
            }
            eye_view(pos, [-d[2].asin().to_degrees(), d[1].atan2(d[0]).to_degrees()], fov_y, w, h)
        }
        (None, p) => eye_view(p.map_or(main_pos, d3), ang, fov_y, w, h),
    })
}

/// Source box of the objects, point or box named.
pub fn target_box(world: &World, l: &LookAt) -> Result<(D3, D3), String> {
    if let (Some(a), Some(b)) = (l.min, l.max) {
        let (a, b) = (d3(a), d3(b));
        return Ok((std::array::from_fn(|k| a[k].min(b[k])), std::array::from_fn(|k| a[k].max(b[k]))));
    }
    if let Some(p) = l.point {
        let p = d3(p);
        return Ok((sub(p, [64.0; 3]), add(p, [64.0; 3])));
    }
    let ids = l.ids.as_ref().filter(|v| !v.is_empty()).ok_or("look_at: give ids, point, or min and max")?;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for id in ids {
        let b = any_box(world, *id).ok_or_else(|| format!("look_at: no object {id}"))?;
        lo = std::array::from_fn(|k| lo[k].min(b.0[k]));
        hi = std::array::from_fn(|k| hi[k].max(b.1[k]));
    }
    Ok((lo, hi))
}

/// Box of an entity, a block or a terrain brush by id.
pub fn obj_box(world: &World, id: u64) -> Option<(D3, D3)> {
    if let Some(p) = world.resource::<crate::editor::Ents>().pick.get(&id) {
        return Some(src_box(p.lo, p.hi));
    }
    if let Some(i) = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.info.get(&id)) {
        if !i.geo.disp {
            return Some((i.geo.lo, i.geo.hi));
        }
    }
    let t = world.get_resource::<crate::terrain::Terrain>()?;
    let ps = t.by_solid.get(&id)?;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for &i in ps {
        let p = &t.patches[i];
        lo = std::array::from_fn(|k| lo[k].min(p.lo[k]));
        hi = std::array::from_fn(|k| hi[k].max(p.hi[k]));
    }
    (!ps.is_empty()).then_some((lo, hi))
}

/// Box of an object by id, a brush entity's being the box of its blocks.
pub fn any_box(world: &World, id: u64) -> Option<(D3, D3)> {
    if let Some(b) = obj_box(world, id) {
        return Some(b);
    }
    let bs = world.get_resource::<crate::brushes::Brushes>()?;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (bid, i) in bs.info.iter().filter(|(_, i)| i.owner.entity() == Some(id)) {
        // a terrain brush stands where its ground is, not where its flat block was
        let b = if i.geo.disp { obj_box(world, *bid).unwrap_or((i.geo.lo, i.geo.hi)) } else { (i.geo.lo, i.geo.hi) };
        lo = std::array::from_fn(|k| lo[k].min(b.0[k]));
        hi = std::array::from_fn(|k| hi[k].max(b.1[k]));
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

fn only_of(world: &World, i: &Isolate) -> Result<Only, String> {
    if i.ids.is_empty() && (i.min.is_none() || i.max.is_none()) {
        return Err("isolate: give ids, or min and max".into());
    }
    if i.ids.len() > 10000 {
        return Err("isolate: at most 10000 ids".into());
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    if let (Some(a), Some(b)) = (i.min, i.max) {
        lo = std::array::from_fn(|k| a[k].min(b[k]));
        hi = std::array::from_fn(|k| a[k].max(b[k]));
    }
    for id in &i.ids {
        let b = any_box(world, *id).ok_or_else(|| format!("isolate: no object {id}"))?;
        lo = std::array::from_fn(|k| lo[k].min(b.0[k]));
        hi = std::array::from_fn(|k| hi[k].max(b.1[k]));
    }
    let m = i.margin.unwrap_or(ISOLATE_MARGIN);
    if !m.is_finite() || m < 0.0 {
        return Err("isolate: margin is a distance of 0 or more".into());
    }
    let boxed = i.min.is_some() && i.max.is_some();
    let area = (m > 0.0 || boxed).then(|| [(lo[0] - m).floor() as i64, (lo[1] - m).floor() as i64, (lo[2] - m).floor() as i64, (hi[0] + m).ceil() as i64, (hi[1] + m).ceil() as i64, (hi[2] + m).ceil() as i64]);
    Ok(Only { ids: i.ids.iter().copied().collect(), area })
}

pub fn map_box(world: &World) -> Option<(D3, D3)> {
    let (lo, hi) = world.resource::<crate::editor::Editor>().world_bvh.bounds()?;
    let (mut lo, mut hi) = src_box(lo, hi);
    for p in world.resource::<crate::editor::Ents>().pick.values() {
        let b = src_box(p.lo, p.hi);
        lo = std::array::from_fn(|k| lo[k].min(b.0[k]));
        hi = std::array::from_fn(|k| hi[k].max(b.1[k]));
    }
    Some((lo, hi))
}

fn files_of(world: &mut World, r: &VisionReq, passes: &[String]) -> Result<Files, String> {
    let n = {
        let mut v = world.get_resource_or_insert_with(Vision::default);
        v.count += 1;
        v.count
    };
    let stem = match &r.name {
        Some(s) if safe_name(s) => s.clone(),
        Some(s) => return Err(format!("name {s:?}: up to 64 letters, digits, _ - and single dots inside")),
        None => format!("view{}_{n}", std::process::id()),
    };
    let files = match &r.dir {
        Some(d) if d.is_dir() => Files { dir: d.clone(), stem, temp: false },
        Some(d) => return Err(format!("{}: folder does not exist", d.display())),
        None => {
            let d = std::env::temp_dir().join("rusty_hammer_view");
            std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
            Files { dir: d, stem, temp: true }
        }
    };
    // the colour picture is the base of the labelled one, written under its own name even when not asked for
    let mut names: Vec<&str> = passes.iter().map(String::as_str).collect();
    if names.contains(&"labels") && !names.contains(&"color") {
        names.push("color");
    }
    for pass in names {
        let p = files.path(pass);
        if std::fs::symlink_metadata(&p).is_ok() {
            if !r.overwrite && !files.temp {
                return Err(format!("{} exists; pass overwrite: true or another name", p.display()));
            }
            // unlinked first: a link standing there is not followed
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    Ok(files)
}

/// `render_view` and `pick`: one is made at a time, the rest wait their turn.
pub fn request(world: &mut World, pick: bool, r: VisionReq, p: Pending) {
    let mut v = world.get_resource_or_insert_with(Vision::default);
    if v.waiting.len() >= MAX_WAITING {
        answer(p, Err("busy: other pictures are waiting; try again shortly".into()));
        return;
    }
    v.waiting.push_back((pick, r, p));
}

/// Something is being made: the editor keeps drawing frames.
pub fn busy(world: &World) -> bool {
    world.get_resource::<Vision>().is_some_and(|v| v.job.is_some() || !v.waiting.is_empty())
}

/// Every frame, from the action runner.
pub fn tick(world: &mut World) {
    helper_gizmos(world);
    if !world.contains_resource::<Vision>() {
        return;
    }
    let mut job = world.resource_mut::<Vision>().job.take();
    if job.is_none() {
        let ready = world.resource::<crate::Loaded>().done && world.contains_resource::<crate::editor::Editor>();
        let next = if ready { world.resource_mut::<Vision>().waiting.pop_front() } else { None };
        if let Some((pick, r, p)) = next {
            job = if pick { pick_start(world, r, p) } else { render_start(world, r, p) };
        }
    }
    let left = job.and_then(|j| step(world, j));
    world.resource_mut::<Vision>().job = left;
}

fn helper_gizmos(world: &mut World) {
    use bevy::gizmos::config::GizmoConfigStore;
    let want = RenderLayers::layer(HELPER_LAYER);
    let Some(store) = world.get_resource::<GizmoConfigStore>() else { return };
    if store.iter().all(|(_, c, _)| c.render_layers == want) {
        return;
    }
    let mut store = world.resource_mut::<GizmoConfigStore>();
    for (_, c, _) in store.iter_mut() {
        c.render_layers = want.clone();
    }
}

fn render_start(world: &mut World, r: VisionReq, p: Pending) -> Option<Job> {
    match render_job(world, r) {
        Ok(f) => Some(f(p)),
        Err(e) => {
            answer(p, Err(e));
            None
        }
    }
}

fn render_job(world: &mut World, mut r: VisionReq) -> Result<impl FnOnce(Pending) -> Job, String> {
    if r.x.is_some() || r.y.is_some() || r.points.is_some() || r.all || r.view_id.is_some() {
        return Err("x, y, points, all and view_id belong to pick".into());
    }
    let passes: Vec<String> = r.passes.clone().unwrap_or_else(|| vec!["color".into()]);
    if let Some(bad) = passes.iter().find(|s| !PASSES.contains(&s.as_str())) {
        return Err(format!("passes: unknown {bad:?}; {}", PASSES.join(", ")));
    }
    if passes.is_empty() {
        return Err("passes is empty".into());
    }
    r.passes = Some(passes.clone());
    let view = view_of(world, &r)?;
    let filter = Filter::of(world, &r)?;
    let isolated = filter.only.is_some();
    let px = view.w as u64 * view.h as u64;
    let traced = passes.iter().any(|s| s != "color") || r.objects == Some(true) || isolated;
    if px * passes.len() as u64 > MAX_PX {
        return Err(format!("{}x{} with {} passes is over {} pixels in all; fewer passes or a smaller picture", view.w, view.h, passes.len(), MAX_PX));
    }
    if traced && px > MAX_TRACE_PX {
        return Err(format!("every pass but color (and color when isolated) goes up to {MAX_TRACE_PX} pixels (1920x1080); this picture is {}x{}", view.w, view.h));
    }
    let look = match r.look.as_deref().unwrap_or("editor") {
        "editor" => "editor",
        "view" => "view",
        "game" => "game",
        other => return Err(format!("look: unknown {other:?}; editor, view or game")),
    };
    let files = files_of(world, &r, &passes)?;
    let mut notes = Vec::new();
    let mut look_used = look;
    if look == "game" && world.get_resource::<crate::lit::Lit>().is_none_or(|l| l.mode == crate::lit::Mode::Flat) {
        notes.push("game light is off in the editor (light panel on «Ровный свет»), so the picture is in the view's even light; turn on «Как в игре» to get the game light".to_string());
        look_used = "view";
    }
    let colored = passes.iter().any(|s| s == "color" || s == "labels");
    if r.layers.is_some() && colored && !isolated {
        notes.push("layers apply to depth, normals, ids, labels' borders and pick; the colour picture shows the view's layers".to_string());
    }
    if isolated && colored {
        notes.push("isolated: the colour picture is drawn on the CPU like `shaded` (flat colours by material, simple light), since the GPU view cannot leave objects out".to_string());
    }
    if filter.collision && passes.iter().any(|s| s != "collision" && s != "color") {
        notes.push("with the collision pass every traced pass of this picture shows what a player feels: nodraw walls included, models as their collision hulls".to_string());
    }
    let qa = crate::assist_look::qa_of(world, &r, &passes, &view, filter.only.clone(), &mut notes);
    let gpu = if colored && !isolated { Some(spawn_gpu(world, &view, files.path("color"), look_used == "editor", filter.helpers)) } else { None };
    let view_id = {
        let mut v = world.resource_mut::<Vision>();
        v.next_view += 1;
        v.next_view
    };
    let loaded_at = world.resource::<crate::Loaded>().at;
    let work = if traced { CpuWork::Frame } else { CpuWork::None };
    Ok(move |p| Job {
        p,
        what: What::Render { files, passes, look: look_used, notes, view_id, qa },
        req: r,
        view,
        filter,
        work: Some(work),
        started: Instant::now(),
        loaded_at,
        gpu,
        snap: None,
        restarts: 0,
        keys: None,
        scene: None,
        cpu: None,
        out: None,
        cpu_ms: 0.0,
    })
}

fn pick_start(world: &mut World, r: VisionReq, p: Pending) -> Option<Job> {
    match pick_job(world, r) {
        Ok(f) => Some(f(p)),
        Err(e) => {
            answer(p, Err(e));
            None
        }
    }
}

fn pick_job(world: &mut World, r: VisionReq) -> Result<Box<dyn FnOnce(Pending) -> Job>, String> {
    if r.passes.is_some() || r.dir.is_some() || r.name.is_some() || r.look.is_some() || r.inline || r.overwrite || r.depth_range.is_some() || r.objects.is_some() {
        return Err("passes, dir, name, look, inline, overwrite, depth_range and objects belong to render_view".into());
    }
    let loaded_at = world.resource::<crate::Loaded>().at;
    if let Some(ray) = r.ray {
        // the camera only names the ray in the reply; the trace follows the ray itself
        let view = eye_view(ray.o, [-ray.d[2].clamp(-1.0, 1.0).asin().to_degrees(), ray.d[1].atan2(ray.d[0]).to_degrees()], 90f64.to_radians(), MIN_SIDE, MIN_SIDE);
        let filter = Filter::of(world, &r)?;
        return Ok(Box::new(move |p| Job {
            p,
            what: What::Pick { view_id: None },
            req: r,
            view,
            filter,
            work: Some(CpuWork::Ray(ray)),
            started: Instant::now(),
            loaded_at,
            gpu: None,
            snap: None,
            restarts: 0,
            keys: None,
            scene: None,
            cpu: None,
            out: None,
            cpu_ms: 0.0,
        }));
    }
    let (view, filter, scene, view_id, content) = if r.has_camera() {
        if r.view_id.is_some() {
            return Err("give view_id or a camera, not both".into());
        }
        let view = view_of(world, &r)?;
        if r.all && view.w as u64 * view.h as u64 > MAX_TRACE_PX {
            return Err(format!("all goes up to {MAX_TRACE_PX} pixels (1920x1080)"));
        }
        (view, Filter::of(world, &r)?, None, None, None)
    } else {
        if r.layers.is_some() || r.helpers.is_some() || r.isolate.is_some() {
            return Err("layers, helpers and isolate come from the picture's render_view; give them with a camera instead".into());
        }
        let v = world.get_resource::<Vision>().ok_or("no render_view yet: render first, or give a camera (pos/ang, look_at or ortho)")?;
        let shown = match r.view_id {
            Some(id) => v.views.iter().find(|s| s.id == id).ok_or_else(|| format!("view {id} is not kept (only the last {KEEP_VIEWS}); render again"))?,
            None => v.views.back().ok_or("no render_view yet: render first, or give a camera (pos/ang, look_at or ortho)")?,
        };
        let stale = || format!("view {} is stale: the map changed since it was rendered; render again", shown.id);
        if shown.loaded_at != loaded_at || content_key(world, &shown.filter) != shown.content {
            return Err(stale());
        }
        let scene = shown.scene.clone().ok_or_else(|| format!("view {} is too old to pick in; render again", shown.id))?;
        (shown.view, shown.filter.clone(), Some(scene), Some(shown.id), Some(shown.content))
    };
    let work = if r.all {
        CpuWork::Frame
    } else {
        let mut pts: Vec<[f64; 2]> = r.points.iter().flatten().map(|p| [p[0] as f64, p[1] as f64]).collect();
        if let (Some(x), Some(y)) = (r.x, r.y) {
            pts.insert(0, [x as f64, y as f64]);
        }
        if pts.is_empty() {
            return Err("give x and y, points, or all".into());
        }
        if pts.len() > 10000 {
            return Err("at most 10000 points".into());
        }
        if let Some(q) = pts.iter().find(|q| !(0.0..=view.w as f64).contains(&q[0]) || !(0.0..=view.h as f64).contains(&q[1])) {
            return Err(format!("point {:?} is outside the {}x{} picture", q, view.w, view.h));
        }
        CpuWork::Points(pts)
    };
    let keys = content.map(|c| (0, c));
    Ok(Box::new(move |p| Job {
        p,
        what: What::Pick { view_id },
        req: r,
        view,
        filter,
        work: Some(work),
        started: Instant::now(),
        loaded_at,
        gpu: None,
        snap: None,
        restarts: 0,
        keys,
        scene,
        cpu: None,
        out: None,
        cpu_ms: 0.0,
    }))
}

fn spawn_gpu(world: &mut World, view: &View, path: PathBuf, even: bool, helpers: bool) -> Gpu {
    let (tf, proj) = view.camera();
    // same format as the window swap chain, so the window's pipelines are reused
    let mut img = Image::new_target_texture(view.w, view.h, TextureFormat::Bgra8UnormSrgb, None);
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = world.resource_mut::<Assets<Image>>().add(img);
    let main = {
        let mut q = world.query_filtered::<Entity, (With<crate::MainCam>, Without<crate::actions::ShotCam>)>();
        q.single(world).ok()
    };
    let (fog, sky) = match (even, main) {
        (false, Some(m)) => crate::env::copy_view_env(world, m),
        _ => (None, None),
    };
    let clear = if even { ClearColorConfig::Custom(world.resource::<crate::env::EnvState>().day_clear) } else { ClearColorConfig::default() };
    let mut layers = if even { RenderLayers::layer(0) } else { crate::env::main_layers() };
    if helpers {
        layers = layers.with(HELPER_LAYER);
    }
    let cam = world
        .spawn((
            Camera3d::default(),
            Camera { order: -1, clear_color: clear, ..default() },
            proj,
            Tonemapping::None,
            tf,
            RenderTarget::Image(image.clone().into()),
            layers,
            crate::actions::ShotCam,
        ))
        .id();
    if even {
        // the even editor light, as `shot` with `even`
        world.entity_mut(cam).insert((AmbientLight { color: Color::linear_rgba(0.0, 0.0, 0.0, -3.0), brightness: 1.0, ..default() }, crate::actions::EvenShot));
    }
    if let Some(f) = fog {
        world.entity_mut(cam).insert(f);
    }
    if let Some(s) = sky {
        world.entity_mut(cam).insert(s);
    }
    Gpu { cam, image, path, frames: 0, requested: false, captured: Arc::new(Mutex::new(false)), done_at: None }
}

fn drop_gpu(world: &mut World, g: &Gpu) {
    if let Ok(e) = world.get_entity_mut(g.cam) {
        e.despawn();
    }
    world.resource_mut::<Assets<Image>>().remove(&g.image);
}

fn fail(world: &mut World, job: Job, e: String) -> Option<Job> {
    if let Some(g) = &job.gpu {
        drop_gpu(world, g);
    }
    answer(job.p, Err(e));
    None
}

/// The tracing on a background thread: the scene built from the copy, or the one at hand.
fn spawn_cpu(job: &mut Job, raw: Option<Raw>) {
    let scene = job.scene.clone();
    let work = job.work.take().unwrap_or(CpuWork::None);
    let view = job.view;
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || {
        let t0 = Instant::now();
        let scene = scene.unwrap_or_else(|| Arc::new(Scene::build(raw.unwrap_or_default())));
        let out = match work {
            CpuWork::None => CpuOut::None,
            CpuWork::Frame => CpuOut::Frame(trace_frame(&scene, &view)),
            CpuWork::Points(pts) => CpuOut::Points(
                pts.iter()
                    .map(|p| {
                        let (o, d) = ray_bevy(&view, p[0], p[1]);
                        scene.trace(o, d, view.far as f32)
                    })
                    .collect(),
            ),
            CpuWork::Ray(r) => CpuOut::Ray(scene.trace_all(Vec3::from_array(to_bevy(r.o)), Vec3::from_array(to_bevy(r.d)).normalize(), r.max as f32)),
        };
        let _ = tx.send((scene, out, t0.elapsed().as_secs_f64() * 1000.0));
    });
    job.cpu = Some(Mutex::new(rx));
}

/// One frame of a job; the job back while it is not done.
fn step(world: &mut World, mut job: Job) -> Option<Job> {
    let timeout = job.started.elapsed() > Duration::from_secs(300);
    if world.resource::<crate::Loaded>().at != job.loaded_at || !world.contains_resource::<crate::editor::Editor>() {
        return fail(world, job, "another map was opened; render again".into());
    }
    if timeout {
        return fail(world, job, "the picture was not made in time".into());
    }
    if let Some(g) = job.gpu.as_mut().filter(|g| g.done_at.is_none()) {
        g.frames += 1;
        let warm = world.resource::<crate::Loaded>().at.is_some_and(|a| a.elapsed() >= world.resource::<crate::actions::Actions>().warmup);
        if !g.requested && warm && g.frames >= 10 && job.started.elapsed() >= Duration::from_millis(500) {
            let flag = g.captured.clone();
            world.spawn(Screenshot::image(g.image.clone())).observe(save_to_disk(g.path.clone())).observe(move |_: On<ScreenshotCaptured>| *flag.lock().unwrap() = true);
            g.requested = true;
        }
        if *g.captured.lock().unwrap() && g.path.is_file() {
            g.done_at = Some(Instant::now());
        }
    }
    if let Some(g) = job.gpu.as_ref().filter(|g| g.done_at.is_some() && g.requested) {
        drop_gpu(world, g);
        job.gpu.as_mut().unwrap().requested = false;
    }
    if job.scene.is_none() && job.cpu.is_none() {
        if job.snap.is_none() {
            let key = scene_key(world, &job.filter);
            let cached = world.resource::<Vision>().cache.as_ref().filter(|c| c.0 == key).map(|c| c.1.clone());
            match cached {
                Some(s) => {
                    job.keys = Some((key, content_key(world, &job.filter)));
                    job.scene = Some(s);
                }
                None => job.snap = Some(Snap::new(world, job.filter.clone())),
            }
        }
        if let Some(s) = job.snap.as_mut() {
            if s.step(world, SNAP_BUDGET) {
                let s = job.snap.take().unwrap();
                if scene_key(world, &s.f) != s.key {
                    job.restarts += 1;
                    if job.restarts > 3 {
                        return fail(world, job, "the map kept changing while it was being copied; try again".into());
                    }
                    job.snap = Some(Snap::new(world, job.filter.clone()));
                } else {
                    job.keys = Some((s.key, content_key(world, &s.f)));
                    spawn_cpu(&mut job, Some(s.raw));
                }
            }
        }
    }
    if job.scene.is_some() && job.cpu.is_none() && job.work.is_some() {
        spawn_cpu(&mut job, None);
    }
    if let Some(rx) = &job.cpu {
        let got = rx.lock().unwrap().try_recv();
        match got {
            Ok((scene, out, ms)) => {
                if let (Some((key, _)), false) = (job.keys, matches!(job.what, What::Pick { view_id: Some(_) })) {
                    world.resource_mut::<Vision>().cache = Some((key, scene.clone()));
                }
                job.scene = Some(scene);
                job.out = Some(out);
                job.cpu_ms = ms;
                job.cpu = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => return fail(world, job, "tracing the picture failed".into()),
        }
    }
    let gpu_done = job.gpu.as_ref().is_none_or(|g| g.done_at.is_some());
    if !gpu_done || job.out.is_none() {
        return Some(job);
    }
    match &job.what {
        What::Render { view_id, .. } => {
            let view_id = *view_id;
            if let (What::Render { qa, .. }, Some(CpuOut::Frame(f)), Some(scene)) = (&mut job.what, &job.out, &job.scene) {
                if qa.need_texts {
                    qa.texts = crate::assist_look::texts_of(world, f, scene);
                }
            }
            let mut v = world.resource_mut::<Vision>();
            v.views.push_back(Shown { id: view_id, view: job.view, filter: job.filter.clone(), content: job.keys.map_or(0, |k| k.1), loaded_at: job.loaded_at, scene: job.scene.clone() });
            while v.views.len() > KEEP_VIEWS {
                v.views.pop_front();
            }
            forget_old_scenes(&mut v.views);
            // encoding the PNGs takes a few frames' time at full size: off the main thread
            crate::bg::spawn(move || {
                let r = finish_render(&job);
                answer(job.p, r);
            });
        }
        What::Pick { .. } => {
            // the texts of the blocks hit, for their face materials
            let mut texts = HashMap::new();
            let objs: Vec<u32> = match &job.out {
                Some(CpuOut::Points(hits)) => hits.iter().flatten().map(|h| h.obj).collect(),
                Some(CpuOut::Ray(hits)) => hits.iter().map(|h| h.2).collect(),
                _ => Vec::new(),
            };
            if let Some(scene) = &job.scene {
                let doc = &world.resource::<crate::editor::Editor>().doc;
                for n in objs {
                    if let Some(o) = scene.obj(n).filter(|o| o.kind == "block") {
                        if !texts.contains_key(&o.id) {
                            if let Some(t) = doc.solid(o.id) {
                                texts.insert(o.id, t.to_string());
                            }
                        }
                    }
                }
            }
            crate::bg::spawn(move || {
                let r = finish_pick(&job, &texts);
                answer(job.p, r);
            });
        }
    }
    None
}

/// Keeps the scenes of the newest views, up to `KEEP_SCENES` different ones; older views lose theirs.
fn forget_old_scenes(views: &mut VecDeque<Shown>) {
    let mut kept: Vec<*const Scene> = Vec::new();
    for s in views.iter_mut().rev() {
        let Some(sc) = &s.scene else { continue };
        let p = Arc::as_ptr(sc);
        if !kept.contains(&p) {
            if kept.len() >= KEEP_SCENES {
                s.scene = None;
                continue;
            }
            kept.push(p);
        }
    }
}

/// Which of these pictures `pick` can still ask about by view_id.
pub fn pickable(world: &World, ids: &[u64]) -> Vec<u64> {
    let Some(v) = world.get_resource::<Vision>() else { return Vec::new() };
    let at = world.resource::<crate::Loaded>().at;
    ids.iter()
        .copied()
        .filter(|id| v.views.iter().any(|s| s.id == *id && s.scene.is_some() && s.loaded_at == at && content_key(world, &s.filter) == s.content))
        .collect()
}

fn hit_json(texts: &HashMap<u64, String>, scene: &Scene, view: &View, px: f64, py: f64, hit: Option<Tr>) -> Value {
    let (o, d) = view.ray(px, py);
    let Some(h) = hit else { return json!({"x": px, "y": py, "hit": false}) };
    let point = add(o, mul(d, h.t as f64));
    let n = d3(to_source(h.n));
    let mut v = json!({"x": px, "y": py, "hit": true, "point": r2v(point), "normal": r2v4(n), "distance": r2(h.t as f64)});
    if let Some(ob) = scene.obj(h.obj) {
        let oj = ob.json();
        for (k, x) in oj.as_object().unwrap() {
            v[k] = x.clone();
        }
        if let Some((side, m)) = texts.get(&ob.id).filter(|_| ob.kind == "block").and_then(|t| face_of(t, point, n)) {
            v["side"] = json!(side);
            v["material"] = json!(m);
        }
    }
    v
}

/// Side index and material of the block face that holds `p` and lies across the hit triangle's normal `n`
/// (either way round: a camera inside a block sees its faces from behind).
pub fn face_of(text: &str, p: D3, n: D3) -> Option<(usize, String)> {
    let solid = crate::brushedit::parse(text)?;
    let (_, planes) = crate::brush::solid_faces(&solid);
    let side = planes
        .iter()
        .enumerate()
        .filter_map(|(i, pl)| pl.as_ref().map(|pl| (i, pl)))
        .filter(|(_, pl)| dot(pl.n, n).abs() > 0.999)
        .map(|(i, pl)| (i, (dot(pl.n, p) - pl.d).abs()))
        .min_by(|a, b| a.1.total_cmp(&b.1))?
        .0;
    let m = crate::brushedit::side_kvs(text).get(side)?.iter().find(|(k, _)| k.eq_ignore_ascii_case("material"))?.1.clone();
    Some((side, m))
}

fn objects_json(scene: &Scene, view: &View, f: &Frame, seen: &HashMap<u32, Seen>, labelled: &[u32]) -> Vec<Value> {
    let mut order: Vec<(&u32, &Seen)> = seen.iter().collect();
    order.sort_by(|a, b| b.1.pixels.cmp(&a.1.pixels).then(a.0.cmp(b.0)));
    order
        .into_iter()
        .filter_map(|(n, s)| {
            let o = scene.obj(*n)?;
            let mut v = o.json();
            v["color"] = json!(format!("#{:02x}{:02x}{:02x}", id_color(*n)[0], id_color(*n)[1], id_color(*n)[2]));
            v["pixels"] = json!(s.pixels);
            v["rect"] = json!(s.rect);
            // the pixel's centre, ready for pick
            v["label_at"] = json!([s.label[0] as f64 + 0.5, s.label[1] as f64 + 0.5]);
            v["labelled"] = json!(labelled.contains(n));
            let (o3, d) = view.ray(s.label[0] as f64 + 0.5, s.label[1] as f64 + 0.5);
            let t = f.t[(s.label[1] * f.w + s.label[0]) as usize] as f64;
            v["label_point"] = json!(r2v(add(o3, mul(d, t))));
            v["nearest"] = json!(r2(s.nearest as f64));
            Some(v)
        })
        .collect()
}

fn finish_pick(job: &Job, texts: &HashMap<u64, String>) -> ActionResult {
    let (Some(scene), Some(out)) = (&job.scene, &job.out) else { return Err("no trace".into()) };
    let mut v = json!({"camera": job.view.json(), "ms": r2(job.cpu_ms)});
    if let What::Pick { view_id: Some(id) } = job.what {
        v["view_id"] = json!(id);
    }
    match out {
        CpuOut::Points(hits) => {
            let mut pts: Vec<[f32; 2]> = job.req.points.clone().unwrap_or_default();
            if let (Some(x), Some(y)) = (job.req.x, job.req.y) {
                pts.insert(0, [x, y]);
            }
            let list: Vec<Value> = pts.iter().zip(hits).map(|(q, h)| hit_json(texts, scene, &job.view, q[0] as f64, q[1] as f64, *h)).collect();
            v["hits"] = json!(list);
        }
        CpuOut::Frame(f) => {
            let s = seen(f);
            let mut list = objects_json(scene, &job.view, f, &s, &[]);
            v["objects_total"] = json!(list.len());
            list.truncate(job.req.max_objects.unwrap_or(DEFAULT_OBJECTS));
            v["objects"] = json!(list);
        }
        CpuOut::Ray(hits) => {
            let ray = job.req.ray.ok_or("no ray")?;
            v["hits"] = json!(ray_hits_json(texts, scene, &ray, hits));
        }
        CpuOut::None => {}
    }
    Ok(v)
}

/// The surfaces along an exact ray, in order; distances and points from the unrounded hits.
pub fn ray_hits_json(texts: &HashMap<u64, String>, scene: &Scene, ray: &RaySpec, hits: &[(f32, Vec3, u32, bool)]) -> Vec<Value> {
    hits.iter()
        .map(|&(t, nb, obj, enter)| {
            let t = t as f64;
            let point = add(ray.o, mul(ray.d, t));
            let n = d3(to_source(nb));
            let mut v = json!({"distance": r2(t), "point": r2v(point), "normal": r2v4(n), "enter": enter});
            if let Some(ob) = scene.obj(obj) {
                for (k, x) in ob.json().as_object().unwrap() {
                    v[k] = x.clone();
                }
                if let Some((side, m)) = texts.get(&ob.id).filter(|_| ob.kind == "block").and_then(|t| face_of(t, point, n)) {
                    v["side"] = json!(side);
                    v["material"] = json!(m);
                }
            }
            v
        })
        .collect()
}

fn finish_render(job: &Job) -> ActionResult {
    let What::Render { files, passes, look, notes, view_id, qa } = &job.what else { return Err("not a picture".into()) };
    let has = |s: &str| passes.iter().any(|p| p == s);
    let mut images = serde_json::Map::new();
    let mut out = json!({"view_id": view_id, "camera": job.view.json(), "look": look});
    let mut written: Vec<PathBuf> = Vec::new();
    let color = files.path("color");
    if job.gpu.is_some() {
        written.push(color.clone());
        if has("color") {
            images.insert("color".into(), json!({"path": color.display().to_string()}));
        }
    }
    let gpu_ms = job.gpu.as_ref().and_then(|g| g.done_at).map(|t| t.duration_since(job.started).as_secs_f64() * 1000.0);
    let mut steps: Vec<(&'static str, f64)> = Vec::new();
    let mut lap = Instant::now();
    let mut mark = |name: &'static str| {
        steps.push((name, lap.elapsed().as_secs_f64() * 1000.0));
        lap = Instant::now();
    };
    let res = (|| -> Result<(), String> {
        let (Some(scene), Some(CpuOut::Frame(f))) = (&job.scene, &job.out) else { return Ok(()) };
        if has("depth") {
            let p = files.path("depth");
            let (near, far) = save_depth(f, &p, job.req.depth_range)?;
            written.push(p.clone());
            mark("depth");
            images.insert(
                "depth".into(),
                json!({"path": p.display().to_string(), "near": near, "far": far, "format": "PNG 16-bit grey",
                    "decode": match job.view.proj {
                        Proj::Persp { .. } => "v == 0: nothing hit; else distance from the camera along the pixel's ray = near + (v - 1) / 65534 * (far - near), Source units",
                        Proj::Ortho { .. } => "v == 0: nothing hit; else depth from the camera plane along forward = near + (v - 1) / 65534 * (far - near), Source units",
                    }}),
            );
        }
        if has("normals") {
            let p = files.path("normals");
            save_rgb(f, &p, |i| if f.obj[i] == 0 { [0, 0, 0] } else { f.n[i] })?;
            mark("normals");
            written.push(p.clone());
            images.insert("normals".into(), json!({"path": p.display().to_string(), "decode": "black: nothing hit; else Source normal (x, y, z) = (r, g, b) / 255 * 2 - 1, facing the camera"}));
        }
        if has("ids") {
            let p = files.path("ids");
            save_rgb(f, &p, |i| id_color(f.obj[i]))?;
            mark("ids");
            written.push(p.clone());
            images.insert("ids".into(), json!({"path": p.display().to_string(), "decode": "black: nothing hit; every other colour is one object, see objects[].color"}));
        }
        let mut faces: Option<Arc<crate::assist_look::FaceMap>> = None;
        let mut faces_of = || faces.get_or_insert_with(|| Arc::new(crate::assist_look::face_map(f, scene, &job.view, &qa.texts))).clone();
        if qa.cpu_color && (has("color") || has("labels")) {
            let img = crate::assist_look::paint("shaded", f, scene, &job.view, &faces_of(), qa);
            img.save(&color).map_err(|e| format!("{}: {e}", color.display()))?;
            written.push(color.clone());
            mark("color");
            if has("color") {
                images.insert("color".into(), json!({"path": color.display().to_string(), "drawn": "cpu, shaded: the picture is isolated"}));
            }
        }
        for pass in crate::assist_look::QA_PASSES.iter().filter(|p| has(p)) {
            let p = files.path(pass);
            let img = crate::assist_look::paint(pass, f, scene, &job.view, &faces_of(), qa);
            img.save(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            mark(*pass);
            written.push(p.clone());
            let mut v = crate::assist_look::pass_info(pass);
            v["path"] = json!(p.display().to_string());
            images.insert((*pass).into(), v);
        }
        if has("overlaps") {
            out["overlaps"] = json!(qa.pairs);
            out["overlaps_search"] = qa.search.clone();
        }
        let s = seen(f);
        mark("seen");
        let mut done_labels = Vec::new();
        if has("labels") {
            let p = files.path("labels");
            let mut base = image::open(&color).map_err(|e| format!("{}: {e}", color.display()))?.to_rgb8();
            if base.dimensions() != (f.w, f.h) {
                return Err("colour picture has another size".into());
            }
            done_labels = labelled(&mut base, f, scene, &s);
            base.save(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            mark("labels");
            written.push(p.clone());
            images.insert("labels".into(), json!({"path": p.display().to_string(), "decode": "yellow lines: object borders; boxes: object id, blue block, red thing, green terrain"}));
        }
        let listed = match job.req.objects {
            Some(o) => o,
            None => has("ids") || has("labels"),
        };
        if listed {
            let mut list = objects_json(scene, &job.view, f, &s, &done_labels);
            out["objects_total"] = json!(list.len());
            list.truncate(job.req.max_objects.unwrap_or(DEFAULT_OBJECTS));
            out["objects"] = json!(list);
            mark("objects");
        }
        Ok(())
    })();
    let cleanup = |w: &[PathBuf]| {
        if files.temp {
            for p in w {
                let _ = std::fs::remove_file(p);
            }
        }
    };
    if let Err(e) = res {
        cleanup(&written);
        return Err(e);
    }
    if !has("color") && (job.gpu.is_some() || qa.cpu_color) {
        let _ = std::fs::remove_file(&color);
    }
    if job.req.inline || files.temp {
        for (k, v) in images.iter_mut() {
            let p = PathBuf::from(v["path"].as_str().unwrap_or_default());
            match std::fs::read(&p) {
                Ok(b) => v["png_base64"] = json!(base64(&b)),
                Err(e) => {
                    cleanup(&written);
                    return Err(format!("{}: {e} ({k})", p.display()));
                }
            }
        }
    }
    cleanup(&written);
    if files.temp {
        for v in images.values_mut() {
            v.as_object_mut().unwrap().remove("path");
        }
    } else if let Some(first) = passes.iter().find_map(|p| images.get(p)).and_then(|v| v["path"].as_str()) {
        out["path"] = json!(first);
    }
    out["images"] = Value::Object(images);
    let mut ms = json!({"total": r2(job.started.elapsed().as_secs_f64() * 1000.0), "gpu": gpu_ms.map(r2), "cpu": r2(job.cpu_ms)});
    for (k, v) in steps {
        ms[k] = json!(r2(v));
    }
    out["ms"] = ms;
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ descriptions

/// Names, descriptions and argument schemas of the commands here, for the assistant's tool list.
pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let v3 = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let camera = json!({
        "pos": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Camera position, Source units (x east, y north, z up). With look_at: the camera looks from here at the target's centre."},
        "ang": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "[pitch, yaw] degrees, Source convention: pitch positive looks down (-90..90), yaw 0 looks along +x, 90 along +y. Default: the editor view's angles, or [35, 45] with look_at."},
        "look_at": {"type": "object", "additionalProperties": false, "description": "Frame a target: entity/block/terrain-brush ids, a point (framed as a 128-unit box), or a Source box min/max. Perspective: the camera backs off along ang until the box fits; orthographic: the picture covers the box.",
            "properties": {"ids": {"type": "array", "items": {"type": "integer"}}, "point": v3, "min": v3, "max": v3}},
        "dist": {"type": "number", "description": "With look_at: camera distance from the target centre, Source units, instead of the automatic fit."},
        "fov": {"type": "number", "description": "Horizontal field of view, degrees (perspective). Default: the editor view's (62 degrees vertical)."},
        "ortho": {"description": "Orthographic view instead of perspective: 'top' (looking down, picture right = +x, up = +y), 'bottom', 'front' (looking along +y, right = +x, up = +z), 'back', 'right'/'side' (looking along -x, right = +y), 'left', or a view direction [x, y, z]. Area: look_at, else the whole map. Only geometry within the area's extent along the view axis is drawn.",
            "anyOf": [{"type": "string", "enum": ["top", "bottom", "front", "back", "right", "side", "left"]}, v3]},
        "units_per_px": {"type": "number", "description": "Orthographic scale, Source units per pixel. Default: fit the area into the picture (1024 px on the longer side)."},
        "width": {"type": "integer", "minimum": 16, "maximum": 1920, "description": "Picture width, px (max 1920). Perspective default 1280x720. Width x height x passes is at most 1920x1080x5; depth/normals/ids/labels/objects/all at most 1920x1080 pixels."},
        "height": {"type": "integer", "minimum": 16, "maximum": 1920},
        "helpers": {"type": "boolean", "description": "Editor helpers, default true. false: the colour picture leaves out the editor's line overlays (handles, frames of things without a model, axis and grid lines), and depth/normals/ids/pick leave out things without a model (lights, spawns; otherwise traced as their boxes) and invisible walls/zones."},
        "layers": {"type": "array", "items": {"type": "string", "enum": ["trees", "plants", "rocks", "buildings", "furniture", "lights", "other", "brushes", "water", "helpers"]},
            "description": "Only these layers in depth/normals/ids/labels/pick (terrain is always in). Default: what the editor view shows. The colour picture always shows the view's layers."},
    });
    let mut render = camera.clone();
    let r = render.as_object_mut().unwrap();
    r.insert("dir".into(), json!({"type": "string", "description": "Existing folder for the PNG files; through the assistant link only the assistant's folder (%LOCALAPPDATA%\\RustyHammer\\assist) or a folder inside it. Without it the images come back inline only: through the link as image content, one per pass."}));
    r.insert("name".into(), json!({"type": "string", "description": "File name stem (letters, digits, _ - .); files are <name>_<pass>.png."}));
    r.insert("inline".into(), json!({"type": "boolean", "description": "Also return every image as base64 PNG (images.<pass>.png_base64)."}));
    r.insert("look".into(), json!({"type": "string", "enum": ["editor", "view", "game"], "description": "Colour picture: 'editor' even editor light without fog (default); 'view' exactly as the editor view is lit now (light mode, fog, sky); 'game' the game light (moon, sky, lamps, shadows, PBR) when the editor's light is set to «Как в игре», otherwise as 'view' with a note."}));
    r.insert("passes".into(), json!({"type": "array", "items": {"type": "string", "enum": PASSES},
        "description": "Pictures to make, default ['color']. depth: 16-bit grey PNG, 0 = nothing hit, else near + (v-1)/65534*(far-near) Source units (near/far in the reply). normals: RGB = (n+1)/2*255 of the Source normal facing the camera, black = nothing. ids: one flat colour per object, black = nothing; table in objects[]. labels: the colour picture with object borders and id boxes (blue block, red thing, green terrain). Quality passes, traced on the CPU (how to read each, with legends, in images.<pass>): shaded (no textures, a flat colour per material, simple light), wire (shaded with every face edge), collision (what a player bumps into: blocks, clips, triggers, water, models with and without collision), overlaps (objects overlapping another one in red; pairs in overlaps[]), texel (texture density by colour)."}));
    r.insert("depth_range".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "[near, far] for the depth encoding, Source units. Default: the nearest and farthest hit in the picture."}));
    r.insert("objects".into(), json!({"type": "boolean", "description": "List the objects seen in the picture (objects[]: the id-colour table among them). Default: when ids or labels are made; true adds it to other passes, false leaves it out."}));
    r.insert("max_objects".into(), json!({"type": "integer", "minimum": 0, "description": "Most objects listed, biggest on screen first (default 300); objects_total is the full count."}));
    r.insert("overwrite".into(), json!({"type": "boolean", "description": "Replace files of the same names; without it an existing file is an error."}));
    r.insert("isolate".into(), json!({"type": "object", "additionalProperties": false,
        "description": "Only these objects, and whatever stands within margin of their box (default 64 units; 0: only them), go into the picture; the user's view is not touched. The colour picture is then drawn on the CPU like `shaded`.",
        "properties": {"ids": {"type": "array", "items": {"type": "integer"}}, "margin": {"type": "number", "minimum": 0}, "min": v3, "max": v3}}));
    let mut pick = camera;
    let q = pick.as_object_mut().unwrap();
    q.insert("x".into(), json!({"type": "number", "description": "Picture x, px from the left edge, continuous: pixel i spans [i, i+1), its centre is i + 0.5."}));
    q.insert("y".into(), json!({"type": "number", "description": "Picture y, px from the top."}));
    q.insert("points".into(), json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": "Several [x, y] points (up to 10000)."}));
    q.insert("view_id".into(), json!({"type": "integer", "description": "Which render_view picture (its reply's view_id; the last 48 are kept, those of the 3 newest scene snapshots can be picked in: a whole series made on an unchanged map stays pickable). Default: the last one. A picture taken before the map changed (an edit, another map or tab, something hidden or shown) is stale: render again."}));
    q.insert("max_objects".into(), json!({"type": "integer", "minimum": 0, "description": "With all: most objects listed, biggest on screen first (default 300); objects_total is the full count."}));
    q.insert("all".into(), json!({"type": "boolean", "description": "Every object visible in the picture with its pixel count and screen rectangle [x0, y0, x1, y1] (inclusive), instead of points."}));
    vec![
        (
            "render_view",
            "Render pictures of the open map offscreen without touching the user's view, camera, selection or settings. Perspective from pos/ang or framing look_at; or orthographic (top/front/side/any axis) over a box with a known scale. Passes: colour (GPU, editor/view/game look), depth, normals, object-id map and a labelled picture (traced on the CPU with the same camera). Units are Source units (x east, y north, z up). The reply's camera block gives the exact pixel-to-ray (perspective) or pixel-to-Source (orthographic: point = origin + px*axis_x + py*axis_y + depth*forward) mapping; objects[] lists what is visible: kind (block/thing/terrain), id, class, model, name, min/max box, id colour, pixels, rect (inclusive pixel indices), label_at (a pixel centre inside the object, ready for pick). The reply's view_id names the picture for pick. One request is made at a time, up to 4 wait; ~0.5-1 s for colour. The colour picture always shows the editor view's layers and the foliage the person's camera leaves in.",
            json!({"type": "object", "additionalProperties": false, "properties": render}),
        ),
        (
            "pick",
            "What is under pixels of the last render_view picture (or of a camera given with the same arguments as render_view): for each point the kind (block/thing/terrain), id, class, model, name, box (min/max), hit point and normal in Source coordinates, distance from the camera (Source units), and for blocks and terrain the face material (blocks also the side index). With all=true: every object visible in the picture with its screen rectangle and pixel count.",
            json!({"type": "object", "additionalProperties": false, "properties": pick}),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: D3, b: D3, eps: f64) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= eps)
    }

    #[test]
    fn perspective_pixel_round_trip() {
        let v = eye_view([100.0, -200.0, 300.0], [20.0, 130.0], 62f64.to_radians(), 1280, 720);
        for (px, py) in [(0.5, 0.5), (640.0, 360.0), (1000.25, 77.75), (1279.5, 719.5)] {
            let (o, d) = v.ray(px, py);
            let p = add(o, mul(d, 873.0));
            let q = v.project(p).unwrap();
            assert!((q[0] - px).abs() < 1e-6 && (q[1] - py).abs() < 1e-6, "{px} {py} -> {q:?}");
        }
        // the centre ray is the view direction, and pitch 20 looks down
        let (_, d) = v.ray(640.0, 360.0);
        assert!(close(d, dir_of(20.0, 130.0), 1e-9));
        assert!(d[2] < 0.0);
        // right of the picture is to the right of the heading: yaw 0 looks along +x, right is -y
        let v0 = eye_view([0.0; 3], [0.0, 0.0], 1.0, 100, 100);
        assert!(close(v0.right, [0.0, -1.0, 0.0], 1e-9) && close(v0.up, [0.0, 0.0, 1.0], 1e-9));
        assert!(v.project(sub(v.pos, v.fwd)).is_none(), "behind the camera");
    }

    #[test]
    fn horizontal_fov_is_kept() {
        let fy = fov_y_of(90.0, 1600, 900);
        let v = eye_view([0.0; 3], [0.0, 0.0], fy, 1600, 900);
        let j = v.json();
        assert!((j["fov_x"].as_f64().unwrap() - 90.0).abs() < 0.01);
        // the left edge ray is 45 degrees off the axis
        let (_, d) = v.ray(0.0, 450.0);
        assert!((dot(d, v.fwd) - 45f64.to_radians().cos()).abs() < 1e-9);
    }

    #[test]
    fn top_view_maps_pixels_to_source() {
        let v = ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [-512.0, -256.0, 0.0], [512.0, 256.0, 128.0], Some(4.0), None, None);
        assert_eq!((v.w, v.h), (256, 128));
        let j = v.json();
        let origin: Vec<f64> = j["origin"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert_eq!(&origin[..2], &[-512.0, 256.0], "top-left is west-north");
        // pixel centre (10.5, 20.5) is x = -512 + 42, y = 256 - 82
        let (o, d) = v.ray(10.5, 20.5);
        assert!(close([o[0], o[1], 0.0], [-470.0, 174.0, 0.0], 1e-9), "{o:?}");
        assert!(close(d, [0.0, 0.0, -1.0], 1e-12));
        // the camera plane is above the box, the depth covers it
        assert!(o[2] > 128.0 && o[2] - v.far < 0.0);
        let q = v.project([-470.0, 174.0, 50.0]).unwrap();
        assert!((q[0] - 10.5).abs() < 1e-9 && (q[1] - 20.5).abs() < 1e-9);
        let x: Vec<f64> = j["axis_x"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        let y: Vec<f64> = j["axis_y"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
        assert_eq!((x, y), (vec![4.0, 0.0, 0.0], vec![0.0, -4.0, 0.0]));
    }

    #[test]
    fn ortho_sizes() {
        // fit into 1024 on the longer side
        let v = ortho_view([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0], [2048.0, 100.0, 512.0], None, None, None);
        assert_eq!((v.w, v.h), (1024, 256));
        assert!(matches!(v.proj, Proj::Ortho { upp } if (upp - 2.0).abs() < 1e-9));
        assert!(close(v.right, [1.0, 0.0, 0.0], 1e-9) && close(v.up, [0.0, 0.0, 1.0], 1e-9));
        // too fine a scale is clamped to 1920 and coarsened so the box still fits
        let v = ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0; 3], [8000.0, 4000.0, 10.0], Some(1.0), None, None);
        assert_eq!(v.w, 1920);
        let Proj::Ortho { upp } = v.proj else { panic!() };
        assert!(v.w as f64 * upp >= 8000.0 - 1e-6 && v.h as f64 * upp >= 4000.0 - 1e-6);
        // side views
        let (d, hd) = ortho_axis(&Ortho::Named("side".into())).unwrap();
        let (r, u) = basis(d, hd);
        assert!(close(r, [0.0, 1.0, 0.0], 1e-9) && close(u, [0.0, 0.0, 1.0], 1e-9));
        assert!(ortho_axis(&Ortho::Named("diag".into())).is_err());
    }

    #[test]
    fn look_at_fits_the_box() {
        let (lo, hi) = ([-100.0, -100.0, 0.0], [100.0, 100.0, 200.0]);
        let v = look_view([30.0, 60.0], lo, hi, 62f64.to_radians(), 1280, 720, None);
        for c in corners(lo, hi) {
            let q = v.project(c).unwrap();
            assert!((0.0..=1280.0).contains(&q[0]) && (0.0..=720.0).contains(&q[1]), "{c:?} -> {q:?}");
        }
        let q = v.project([0.0, 0.0, 100.0]).unwrap();
        assert!((q[0] - 640.0).abs() < 1e-6 && (q[1] - 360.0).abs() < 1e-6, "centre in the middle");
        // straight down still has a picture top
        let v = look_view([90.0, 0.0], lo, hi, 1.0, 100, 100, Some(500.0));
        assert!(close(v.up, [1.0, 0.0, 0.0], 1e-9), "{:?}", v.up);
    }

    /// A long flat object seen from its end fills the picture by its own outline, not by a sphere around it;
    /// a huge one is not cut by the far plane.
    #[test]
    fn look_at_frames_by_the_box_corners() {
        let (lo, hi) = ([0.0, -32.0, 0.0], [4000.0, 32.0, 16.0]);
        let v = look_view([25.0, 0.0], lo, hi, 62f64.to_radians(), 384, 288, None);
        let qs: Vec<[f64; 3]> = corners(lo, hi).iter().map(|c| v.project(*c).unwrap()).collect();
        let (mut fill_x, mut fill_y) = (0.0f64, 0.0f64);
        for q in &qs {
            assert!((0.0..=384.0).contains(&q[0]) && (0.0..=288.0).contains(&q[1]), "{q:?}");
            fill_x = fill_x.max((q[0] / 192.0 - 1.0).abs());
            fill_y = fill_y.max((q[1] / 144.0 - 1.0).abs());
        }
        assert!(fill_x.max(fill_y) > 0.9, "the box reaches the picture's edge: {fill_x} {fill_y}");
        let (lo, hi) = ([-50000.0, -50000.0, 0.0], [50000.0, 50000.0, 100.0]);
        let v = look_view([30.0, 45.0], lo, hi, 62f64.to_radians(), 640, 480, None);
        let far = corners(lo, hi).iter().map(|c| v.project(*c).unwrap()[2]).fold(0.0, f64::max);
        assert!(v.far > far, "far {} under {far}", v.far);
    }

    fn cube(lo: D3, hi: D3) -> Vec<[Vec3; 3]> {
        let c = Vec3::from_array(to_bevy(mul(add(lo, hi), 0.5)));
        let p = |i: usize| Vec3::from_array(to_bevy(corners(lo, hi)[i]));
        let quads = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
        let mut out = Vec::new();
        for q in quads {
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let mut tri = t.map(p);
                // wound to face outwards
                if (tri[1] - tri[0]).cross(tri[2] - tri[0]).dot((tri[0] + tri[1] + tri[2]) / 3.0 - c) < 0.0 {
                    tri.swap(1, 2);
                }
                out.push(tri);
            }
        }
        out
    }

    fn block(id: u64, lo: D3, hi: D3) -> Obj {
        Obj { kind: "block", id, class: "worldspawn".into(), model: None, name: None, entity: None, side: None, material: None, lo, hi, tag: "solid" }
    }

    #[test]
    fn a_ray_meets_every_surface_in_and_out() {
        // a wall 0.02 thick, then a room-sized box
        let mut tris = cube([100.0, -64.0, 0.0], [100.02, 64.0, 128.0]);
        let mut tags = vec![1; tris.len()];
        let room = cube([200.0, -64.0, 0.0], [400.0, 64.0, 128.0]);
        tags.extend(vec![2; room.len()]);
        tris.extend(room);
        let s = Scene::for_tests_tris(tris, tags, vec![block(11, [100.0, -64.0, 0.0], [100.02, 64.0, 128.0]), block(12, [200.0, -64.0, 0.0], [400.0, 64.0, 128.0])]);
        let go = |o: D3, d: D3| {
            let r = RaySpec { o, d, max: 10000.0 };
            let hits = s.trace_all(Vec3::from_array(to_bevy(o)), Vec3::from_array(to_bevy(d)), 10000.0);
            ray_hits_json(&HashMap::new(), &s, &r, &hits)
        };
        let h = go([0.0, 0.0, 64.0], [1.0, 0.0, 0.0]);
        let seq: Vec<(u64, bool)> = h.iter().map(|x| (x["id"].as_u64().unwrap(), x["enter"].as_bool().unwrap())).collect();
        assert_eq!(seq, vec![(11, true), (11, false), (12, true), (12, false)], "{h:?}");
        assert!((h[1]["point"][0].as_f64().unwrap() - 100.02).abs() < 0.01);
        // from inside the room: the first surface is its way out
        let h = go([300.0, 0.0, 64.0], [1.0, 0.0, 0.0]);
        assert_eq!((h[0]["id"].as_u64(), h[0]["enter"].as_bool()), (Some(12), Some(false)));
        assert!((h[0]["distance"].as_f64().unwrap() - 100.0).abs() < 0.01);
        // straight down: the hit stays exactly under the start
        let h = go([300.0, 10.0, 1000.0], [0.0, 0.0, -1.0]);
        assert_eq!(h[0]["point"], json!([300.0, 10.0, 128.0]));
        assert_eq!(h[0]["enter"], true);
    }

    #[test]
    fn a_whole_series_keeps_its_scene() {
        let shared = Arc::new(Scene::for_tests(vec![]));
        let f = Filter { helpers: true, layers: None, only: None, collision: false };
        let shown = |id: u64, s: Arc<Scene>| Shown { id, view: eye_view([0.0; 3], [0.0, 0.0], 1.0, 16, 16), filter: f.clone(), content: 0, loaded_at: None, scene: Some(s) };
        let mut views: VecDeque<Shown> = VecDeque::new();
        let old: Vec<Arc<Scene>> = (0..3).map(|_| Arc::new(Scene::for_tests(vec![]))).collect();
        for (k, s) in old.iter().enumerate() {
            views.push_back(shown(k as u64, s.clone()));
        }
        for id in 10..42 {
            views.push_back(shown(id, shared.clone()));
            forget_old_scenes(&mut views);
        }
        assert!(views.iter().filter(|v| v.id >= 10).all(|v| v.scene.is_some()), "every picture of the series can still be picked in");
        assert!(views[0].scene.is_none(), "the oldest other scene is let go");
        assert_eq!(views.iter().filter_map(|v| v.scene.as_ref().map(Arc::as_ptr)).collect::<std::collections::HashSet<_>>().len(), KEEP_SCENES);
    }

    #[test]
    fn camera_transform_matches_the_math() {
        let v = eye_view([10.0, 20.0, 30.0], [-15.0, 200.0], 1.0, 640, 480);
        let (tf, _) = v.camera();
        let f = d3(to_source(tf.forward().as_vec3()));
        let r = d3(to_source(tf.right().as_vec3()));
        let u = d3(to_source(tf.up().as_vec3()));
        assert!(close(f, v.fwd, 1e-5) && close(r, v.right, 1e-5) && close(u, v.up, 1e-5));
        let v = ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0; 3], [100.0; 3], None, None, None);
        let (tf, _) = v.camera();
        assert!(close(d3(to_source(tf.right().as_vec3())), [1.0, 0.0, 0.0], 1e-5));
        assert!(close(d3(to_source(tf.up().as_vec3())), [0.0, 1.0, 0.0], 1e-5));
    }

    #[test]
    fn depth_encoding() {
        assert_eq!(depth_code(f32::INFINITY, 10.0, 20.0), 0);
        assert_eq!(depth_code(10.0, 10.0, 20.0), 1);
        assert_eq!(depth_code(20.0, 10.0, 20.0), 65535);
        assert_eq!(depth_decode(0, 10.0, 20.0), None);
        for d in [10.0f32, 12.345, 19.99, 20.0] {
            let back = depth_decode(depth_code(d, 10.0, 20.0), 10.0, 20.0).unwrap();
            assert!((back - d).abs() <= 10.0 / 65534.0, "{d} -> {back}");
        }
        // big range: error under a tenth of a unit across 5000 units
        let back = depth_decode(depth_code(3210.7, 100.0, 5100.0), 100.0, 5100.0).unwrap();
        assert!((back - 3210.7).abs() < 0.05);
    }

    #[test]
    fn id_colours_round_trip() {
        assert_eq!(id_color(0), [0, 0, 0]);
        let mut seen = std::collections::HashSet::new();
        for n in (1..5000).chain([65535, 1 << 20, 0xFF_FFFF]) {
            let c = id_color(n);
            assert_ne!(c, [0, 0, 0]);
            assert_eq!(color_id(c), n);
            assert!(seen.insert(c));
        }
        // neighbours far apart in colour
        let (a, b) = (id_color(1), id_color(2));
        assert!((0..3).map(|k| (a[k] as i32 - b[k] as i32).abs()).sum::<i32>() > 60);
        assert_eq!(normal_rgb([0.0, 0.0, 1.0]), [128, 128, 255]);
        assert_eq!(normal_rgb([-1.0, 1.0, 0.0]), [0, 255, 128]);
    }

    #[test]
    fn scene_traces_tris_and_models() {
        // a floor (object 1) and a model box over part of it (object 2), Bevy space
        let q = |y: f32| {
            let p = |x: f32, z: f32| Vec3::new(x, y, z);
            vec![[p(-100.0, -100.0), p(100.0, -100.0), p(100.0, 100.0)], [p(-100.0, -100.0), p(100.0, 100.0), p(-100.0, 100.0)]]
        };
        let model = Arc::new(Bvh::new(q(0.0)));
        let raw = Raw {
            tris: q(0.0),
            tags: vec![1, 1],
            insts: vec![
                Inst { bvh: Some(model), world_from_local: Mat4::from_scale_rotation_translation(Vec3::splat(0.1), Quat::IDENTITY, Vec3::new(0.0, 50.0, 0.0)), lo: Vec3::new(-10.0, 50.0, -10.0), hi: Vec3::new(10.0, 50.0, 10.0), obj: 2 },
                Inst { bvh: None, world_from_local: Mat4::IDENTITY, lo: Vec3::new(50.0, 0.0, 50.0), hi: Vec3::new(60.0, 10.0, 60.0), obj: 3 },
            ],
            objs: vec![],
        };
        let s = Scene::build(raw);
        let at = |x: f32, z: f32| s.trace(Vec3::new(x, 100.0, z), Vec3::NEG_Y, 1e6).map(|h| (h.obj, (h.t * 100.0).round() / 100.0, h.n));
        assert_eq!(at(0.0, 0.0).map(|h| (h.0, h.1)), Some((2, 50.0)));
        assert_eq!(at(50.0, 0.0).map(|h| (h.0, h.1)), Some((1, 100.0)));
        let h = at(55.0, 55.0).unwrap();
        assert_eq!((h.0, h.1), (3, 90.0));
        let h = s.trace(Vec3::new(55.0, 100.0, 55.0), Vec3::NEG_Y, 1e6).unwrap();
        assert!(h.n.y > 0.99);
        assert!(s.trace(Vec3::new(500.0, 100.0, 0.0), Vec3::NEG_Y, 1e6).is_none());
    }

    #[test]
    fn labels_and_seen() {
        let (w, h) = (40u32, 20u32);
        let mut obj = vec![0u32; (w * h) as usize];
        for y in 2..18 {
            for x in 5..30 {
                obj[(y * w + x) as usize] = 1;
            }
        }
        let f = Frame { w, h, t: obj.iter().map(|o| if *o == 0 { f32::INFINITY } else { 7.0 }).collect(), n: vec![[0; 3]; (w * h) as usize], obj };
        let s = seen(&f);
        let a = &s[&1];
        assert_eq!((a.pixels, a.rect), (16 * 25, [5, 2, 29, 17]));
        assert_eq!(a.nearest, 7.0);
        assert!((16..=18).contains(&a.label[0]) && (9..=10).contains(&a.label[1]), "{:?}", a.label);
        let scene = Scene { tris: Bvh::new(vec![]), insts: vec![], nodes: vec![], objs: vec![Obj { kind: "block", id: 42, class: "worldspawn".into(), model: None, name: None, entity: None, side: None, material: None, lo: [0.0; 3], hi: [1.0; 3], tag: "solid" }] };
        let mut img = image::RgbImage::new(w, h);
        assert_eq!(labelled(&mut img, &f, &scene, &s), vec![1]);
        assert_eq!(img.get_pixel(5, 1).0, [255, 230, 0], "border above the region");
        assert_eq!(img.get_pixel(a.label[0], a.label[1]).0.len(), 3);
    }

    fn box_text(lo: D3, hi: D3) -> String {
        let p = |x: f64, y: f64, z: f64| format!("({x} {y} {z})");
        let ([x0, y0, z0], [x1, y1, z1]) = (lo, hi);
        let sides = [
            ("TOP", [p(x0, y1, z1), p(x1, y1, z1), p(x1, y0, z1)]),
            ("BOTTOM", [p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0)]),
            ("WEST", [p(x0, y1, z1), p(x0, y0, z1), p(x0, y0, z0)]),
            ("EAST", [p(x1, y1, z0), p(x1, y0, z0), p(x1, y0, z1)]),
            ("NORTH", [p(x1, y1, z1), p(x0, y1, z1), p(x0, y1, z0)]),
            ("SOUTH", [p(x1, y0, z0), p(x0, y0, z0), p(x0, y0, z1)]),
        ];
        let mut t = String::from("solid\n{\n\"id\" \"7\"\n");
        for (i, (m, pts)) in sides.iter().enumerate() {
            t += &format!("side\n{{\n\"id\" \"{}\"\n\"plane\" \"{} {} {}\"\n\"material\" \"T/{m}\"\n\"uaxis\" \"[1 0 0 0] 0.25\"\n\"vaxis\" \"[0 -1 0 0] 0.25\"\n\"rotation\" \"0\"\n\"lightmapscale\" \"16\"\n\"smoothing_groups\" \"0\"\n}}\n", i + 1, pts[0], pts[1], pts[2]);
        }
        t + "}\n"
    }

    #[test]
    fn face_from_the_hit_triangle() {
        let t = box_text([0.0, 0.0, 0.0], [128.0, 64.0, 32.0]);
        // from outside onto the top, the normal facing up
        assert_eq!(face_of(&t, [10.0, 10.0, 32.0], [0.0, 0.0, 1.0]).unwrap().1, "T/TOP");
        // from inside the block towards +x: the east face seen from behind, its normal facing back west
        assert_eq!(face_of(&t, [128.0, 30.0, 10.0], [-1.0, 0.0, 0.0]).unwrap().1, "T/EAST");
        assert_eq!(face_of(&t, [0.0, 30.0, 10.0], [1.0, 0.0, 0.0]).unwrap().1, "T/WEST");
        assert_eq!(face_of(&t, [5.0, 0.0, 10.0], [0.0, 1.0, 0.0]).unwrap().1, "T/SOUTH");
    }

    #[test]
    fn names_stay_file_names() {
        for ok in ["view", "a_b-c.d", "x1"] {
            assert!(safe_name(ok), "{ok}");
        }
        for bad in ["", "..", "a..b", ".hidden", "a/b", "a\\b", "c:x", "x.", "name with space", &"x".repeat(65)] {
            assert!(!safe_name(bad), "{bad}");
        }
    }

    #[test]
    fn id_sets_hash_by_content() {
        let a = set_hash([1u64, 2, 3].into_iter());
        assert_eq!(a, set_hash([3u64, 1, 2].into_iter()));
        // same size, another member: another hash
        assert_ne!(a, set_hash([1u64, 2, 4].into_iter()));
        assert_ne!(set_hash(std::iter::empty()), set_hash([0u64].into_iter()));
    }

    #[test]
    fn frame_memory_is_bounded() {
        // 11 bytes a traced pixel, at most 1920x1080 of them
        let bytes = MAX_TRACE_PX * (4 + 3 + 4) as u64;
        assert!(bytes < 24 << 20, "{bytes}");
        assert_eq!(MAX_PX, MAX_TRACE_PX * 5);
    }

    #[test]
    fn base64_matches() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn tool_schemas_are_objects() {
        let t = tools();
        assert_eq!(t.iter().map(|t| t.0).collect::<Vec<_>>(), vec!["render_view", "pick"]);
        for (_, d, s) in &t {
            assert!(d.len() > 100);
            assert_eq!(s["type"], "object");
            assert!(s["properties"]["look_at"].is_object());
        }
        // the schema's properties are the request's fields
        let names: Vec<String> = t[0].2["properties"].as_object().unwrap().keys().cloned().collect();
        let mut probe = serde_json::Map::new();
        for n in &names {
            probe.insert(n.clone(), Value::Null);
        }
        if let Err(e) = serde_json::from_value::<VisionReq>(Value::Object(probe)) {
            assert!(!e.to_string().contains("unknown field"), "{e}");
        }
    }
}
