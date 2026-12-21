//! Faces of brushes: picking them, their material, and the texture mapping — shift, scale, turn, fit to
//! the face, world or face alignment, justify — plus the eyedropper that takes a face's look.
//! Every change rewrites only the side keys it touches (material, uaxis, vaxis, rotation).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult, Actions};
use crate::brush::{self, V3};
use crate::brushedit::{self, fmt};
use crate::brushes::{self, Brushes};
use crate::editor::{self, Editor};
use crate::icons::{Icon, IconSet};
use crate::scene::{to_bevy32, to_source};
use crate::ui::{prop, theme};
use crate::vfs::Vfs;

#[derive(Resource, Default)]
pub struct FaceSel {
    /// (brush id, side index)
    pub faces: BTreeSet<(u64, usize)>,
    /// The face picked first of those picked now: «Синхронизировать» lays the rest after it.
    first: Option<(u64, usize)>,
    pub hover: Option<(u64, usize)>,
    /// The next click takes the look of the clicked face instead of selecting it.
    pub eyedrop: bool,
    press: Option<Vec2>,
    rev: u64,
    /// «Кисть»: every click on a face, or a drag across faces, lays this material.
    pub paint: Option<String>,
    /// The stroke being painted and the faces it has already covered.
    stroke: Option<(u64, BTreeSet<(u64, usize)>)>,
    strokes: u64,
    /// True while `Tool::Faces` is active so leaving it clears face selection and highlight.
    was_faces: bool,
    /// «Синхронизировать» is on: every change of the laying on picked faces is run on over the rest of their
    /// blocks.
    pub wrap: bool,
    /// Seams the last laying left, and the editor revision it made: shown until the map changes again.
    seams: Vec<[V3; 2]>,
    seams_rev: u64,
}

/// Texture axes of a side: texel = (p · u) / scale + shift.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapping {
    pub u: V3,
    pub v: V3,
    pub shift: [f64; 2],
    pub scale: [f64; 2],
    pub rot: f64,
}

#[derive(Resource, Default, Clone)]
pub struct FaceView {
    pub count: usize,
    /// None when the selected faces differ.
    pub material: Option<String>,
    pub map: Option<Mapping>,
    pub size: (u32, u32),
    pub polys: Vec<Vec<Vec3>>,
    pub hover: Option<Vec<Vec3>>,
    pub eyedrop: bool,
    /// Selected brushes: with no face picked the material goes onto all their sides.
    pub brushes: usize,
    /// Brush materials of the map, for the browser's first section.
    pub map_mats: Vec<String>,
    /// «Кисть» and its material.
    pub paint: Option<String>,
    /// «Синхронизировать» is on.
    pub wrap: bool,
    /// Seams the last laying left, to be marked in the view.
    pub seams: Vec<[Vec3; 2]>,
    /// «Заменить везде»: the material and how many faces of the map have it.
    pub replace: Option<(String, usize)>,
    seen: (u64, u64, Option<(u64, usize)>, usize),
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct FaceReq {
    pub op: String,
    #[serde(default)]
    pub brush: Option<u64>,
    #[serde(default)]
    pub side: Option<usize>,
    /// Source origin and direction of a pick ray.
    #[serde(default)]
    pub ray: Option<[f32; 6]>,
    #[serde(default)]
    pub add: bool,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub shift_u: Option<f64>,
    #[serde(default)]
    pub shift_v: Option<f64>,
    #[serde(default)]
    pub scale_u: Option<f64>,
    #[serde(default)]
    pub scale_v: Option<f64>,
    #[serde(default)]
    pub rot: Option<f64>,
    /// align: "world" or "face".
    #[serde(default)]
    pub mode: Option<String>,
    /// justify: "left" / "center" / "right" and "top" / "center" / "bottom".
    #[serde(default)]
    pub h: Option<String>,
    #[serde(default)]
    pub v: Option<String>,
    /// Changes with the same stroke are one undo step (a dragged number).
    #[serde(default)]
    pub stroke: Option<u64>,
    #[serde(default)]
    pub on: Option<bool>,
    /// nudge: the scale is multiplied by this (2 — the texture twice as large on the face).
    #[serde(default)]
    pub grow: Option<f64>,
    /// nudge: a shift in parts of the texture's own width and height, so it means the same on every face.
    #[serde(default)]
    pub frac: Option<[f64; 2]>,
    /// replace_all: the material that goes away.
    #[serde(default)]
    pub from_mat: Option<String>,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct FaceLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(FaceLines, GizmoConfig { depth_bias: -0.02, ..default() });
    app.init_resource::<FaceSel>().init_resource::<FaceView>().init_resource::<FaceUi>().add_systems(Update, (refresh.after(crate::actions::run_actions), draw.after(refresh), keep_choice));
}

// ------------------------------------------------------------------------------------------ mapping

fn nums(s: &str) -> Vec<f64> {
    s.split(|c: char| c.is_whitespace() || c == '[' || c == ']').filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect()
}

fn get<'a>(kv: &'a [(String, String)], k: &str) -> Option<&'a str> {
    kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, b)| b.as_str())
}

pub fn mapping(kv: &[(String, String)]) -> Option<Mapping> {
    let u = nums(get(kv, "uaxis")?);
    let v = nums(get(kv, "vaxis")?);
    if u.len() < 5 || v.len() < 5 {
        return None;
    }
    let sc = |x: f64| if x.abs() < 1e-6 { 0.25 } else { x };
    Some(Mapping {
        u: [u[0], u[1], u[2]],
        v: [v[0], v[1], v[2]],
        shift: [u[3], v[3]],
        scale: [sc(u[4]), sc(v[4])],
        rot: get(kv, "rotation").and_then(|r| r.trim().parse().ok()).unwrap_or(0.0),
    })
}

fn axis_text(d: V3, shift: f64, scale: f64) -> String {
    format!("[{} {} {} {}] {}", fmt(d[0], 6), fmt(d[1], 6), fmt(d[2], 6), fmt(shift, 3), fmt(scale, 6))
}

pub(crate) fn mapping_kvs(m: &Mapping) -> Vec<(&'static str, String)> {
    vec![
        ("uaxis", axis_text(m.u, m.shift[0], m.scale[0])),
        ("vaxis", axis_text(m.v, m.shift[1], m.scale[1])),
        ("rotation", fmt(m.rot.rem_euclid(360.0), 3)),
    ]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l] } else { a }
}

/// Turns `x` about the unit axis `n` by `deg`.
fn turn(x: V3, n: V3, deg: f64) -> V3 {
    let (s, c) = deg.to_radians().sin_cos();
    let k = cross(n, x);
    let d = dot(n, x) * (1.0 - c);
    [x[0] * c + k[0] * s + n[0] * d, x[1] * c + k[1] * s + n[1] * d, x[2] * c + k[2] * s + n[2] * d]
}

/// Hammer's world alignment for a face facing `n`.
pub fn world_axes(n: V3) -> (V3, V3) {
    let a = [n[0].abs(), n[1].abs(), n[2].abs()];
    if a[2] >= a[0] && a[2] >= a[1] {
        ([1.0, 0.0, 0.0], [0.0, -1.0, 0.0])
    } else if a[0] >= a[1] {
        ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0])
    } else {
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0])
    }
}

/// Axes lying in the face, closest to the world ones.
pub fn face_axes(n: V3) -> (V3, V3) {
    let (wu, wv) = world_axes(n);
    let u = unit([wu[0] - dot(wu, n) * n[0], wu[1] - dot(wu, n) * n[1], wu[2] - dot(wu, n) * n[2]]);
    let mut v = unit(cross(n, u));
    if dot(v, wv) < 0.0 {
        v = [-v[0], -v[1], -v[2]];
    }
    (u, v)
}

fn span(poly: &[V3], axis: V3) -> (f64, f64) {
    poly.iter().map(|p| dot(*p, axis)).fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)))
}

/// What a change does to one face, given its mapping, polygon, normal and texture size.
#[derive(Clone, Debug)]
enum Edit {
    Material(String),
    /// The material on a whole block: a side whose axes leave it is laid flat too, or the new picture shows
    /// stretched there.
    MaterialFlat(String),
    /// A picture made to cover a face once: the material, stretched to the face.
    MaterialFit(String),
    Set { shift: [Option<f64>; 2], scale: [Option<f64>; 2], rot: Option<f64> },
    Nudge { shift: [f64; 2], frac: [f64; 2], scale: [f64; 2], rot: f64, grow: f64 },
    Fit,
    Align(bool),
    Justify(Option<char>, Option<char>),
    Reset,
    Look { material: String, scale: [f64; 2], rot: f64 },
}

fn wrap(x: f64, size: u32) -> f64 {
    let s = size.max(1) as f64;
    let r = x.rem_euclid(s);
    if (r - s).abs() < 1e-6 { 0.0 } else { r }
}

/// The side keys an edit writes, from the side as it is now.
fn apply_edit(e: &Edit, m: &Mapping, poly: &[V3], n: V3, size: (u32, u32)) -> Vec<(&'static str, String)> {
    let mut m = m.clone();
    let turn_to = |m: &mut Mapping, rot: f64| {
        let d = rot - m.rot;
        // turning the axes one way turns the picture the other: keep the number and the picture together
        m.u = turn(m.u, n, -d);
        m.v = turn(m.v, n, -d);
        m.rot = rot;
    };
    match e {
        Edit::Material(name) => return vec![("material", name.to_ascii_uppercase())],
        Edit::MaterialFlat(name) => {
            let mut kv = vec![("material", name.to_ascii_uppercase())];
            if crate::texlay::stretched(m.u, m.v, n) {
                (m.u, m.v) = crate::texlay::into_plane(m.u, m.v, n);
                kv.extend(mapping_kvs(&m));
            }
            return kv;
        }
        Edit::MaterialFit(name) => {
            let mut kv = apply_edit(&Edit::Fit, &m, poly, n, size);
            kv.insert(0, ("material", name.to_ascii_uppercase()));
            return kv;
        }
        Edit::Look { material, scale, rot } => {
            m.scale = *scale;
            turn_to(&mut m, *rot);
            let mut kv = mapping_kvs(&m);
            kv.insert(0, ("material", material.to_ascii_uppercase()));
            return kv;
        }
        Edit::Set { shift, scale, rot } => {
            for k in 0..2 {
                if let Some(s) = shift[k] {
                    m.shift[k] = s;
                }
                if let Some(s) = scale[k] {
                    if s.abs() > 1e-4 {
                        m.scale[k] = s;
                    }
                }
            }
            if let Some(r) = rot {
                turn_to(&mut m, *r);
            }
        }
        Edit::Nudge { shift, frac, scale, rot, grow } => {
            let tex = [size.0.max(1) as f64, size.1.max(1) as f64];
            for k in 0..2 {
                let x = m.shift[k] + shift[k] + frac[k] * tex[k];
                let s = if k == 0 { size.0 } else { size.1 };
                m.shift[k] = if s > 1 { wrap(x, s) } else { x };
                let s = (m.scale[k] + scale[k]) * grow;
                if s.abs() > 1e-4 {
                    m.scale[k] = s;
                }
            }
            if rot.abs() > 1e-9 {
                let r = m.rot + rot;
                turn_to(&mut m, r);
            }
        }
        Edit::Fit => {
            for (k, axis, tex) in [(0, m.u, size.0), (1, m.v, size.1)] {
                let (lo, hi) = span(poly, axis);
                if hi - lo > 1e-6 {
                    m.scale[k] = (hi - lo) / tex.max(1) as f64;
                    m.shift[k] = -lo / m.scale[k];
                }
            }
        }
        Edit::Align(face) => {
            let (u, v) = if *face { face_axes(n) } else { world_axes(n) };
            m.u = u;
            m.v = v;
            m.rot = 0.0;
        }
        Edit::Justify(h, v) => {
            for (k, axis, tex, side) in [(0, m.u, size.0, *h), (1, m.v, size.1, *v)] {
                let Some(side) = side else { continue };
                let (lo, hi) = span(poly, axis);
                let t = tex.max(1) as f64;
                m.shift[k] = match side {
                    'l' | 't' => -lo / m.scale[k],
                    'r' | 'b' => t - hi / m.scale[k],
                    _ => t / 2.0 - (lo + hi) / 2.0 / m.scale[k],
                };
            }
        }
        Edit::Reset => {
            let (u, v) = world_axes(n);
            m = Mapping { u, v, shift: [0.0, 0.0], scale: [0.25, 0.25], rot: 0.0 };
        }
    }
    m.shift = [wrap(m.shift[0], size.0), wrap(m.shift[1], size.1)];
    mapping_kvs(&m)
}

/// A face look asked for by a caller that names its faces itself (the assistant's `paint_faces`).
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub material: Option<String>,
    /// Axes from the world planes (false) or in the face plane (true).
    pub align: Option<bool>,
    pub shift: Option<[f64; 2]>,
    pub scale: Option<[f64; 2]>,
    pub rotation: Option<f64>,
    pub fit: bool,
    /// 'l' / 'c' / 'r' and 't' / 'c' / 'b'.
    pub justify: Option<(Option<char>, Option<char>)>,
}

/// Side `side` of a brush text with `look` laid on: material, axes, numbers, fit, justify, in that order. A ground
/// side takes only the material. None when the side has no face.
pub(crate) fn restyle(world: &World, text: &str, side: usize, look: &Look) -> Option<String> {
    restyle_with(text, side, look, |m| brushes::tex_size(world, m))
}

pub(crate) fn restyle_with(text: &str, side: usize, look: &Look, size_of: impl Fn(&str) -> (u32, u32)) -> Option<String> {
    let (poly, n) = face_poly(text, side)?;
    let mut steps: Vec<Edit> = Vec::new();
    let ground = brushedit::has_disp(text);
    if let Some(m) = &look.material {
        steps.push(if ground { Edit::Material(m.clone()) } else { Edit::MaterialFlat(m.clone()) });
    }
    if !ground {
        if let Some(f) = look.align {
            steps.push(Edit::Align(f));
        }
        if look.shift.is_some() || look.scale.is_some() || look.rotation.is_some() {
            let two = |v: Option<[f64; 2]>| [v.map(|s| s[0]), v.map(|s| s[1])];
            steps.push(Edit::Set { shift: two(look.shift), scale: two(look.scale), rot: look.rotation });
        }
        if look.fit {
            steps.push(Edit::Fit);
        }
        if let Some((h, v)) = look.justify {
            steps.push(Edit::Justify(h, v));
        }
    }
    let mut t = text.to_string();
    for e in &steps {
        let kvs = brushedit::side_kvs(&t);
        let kv = kvs.get(side)?;
        let m = mapping(kv)?;
        let size = size_of(get(kv, "material").unwrap_or(""));
        t = brushedit::set_side(&t, side, &apply_edit(e, &m, &poly, n, size));
    }
    Some(t)
}

// ------------------------------------------------------------------------------------------ geometry

/// Polygon and outward normal of side `side` of a brush text.
pub(crate) fn face_poly(text: &str, side: usize) -> Option<(Vec<V3>, V3)> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    faces.into_iter().find(|f| f.side_index == side).map(|f| (f.verts, f.normal))
}

/// The face a Source ray meets first.
pub fn pick(world: &World, o: V3, d: V3) -> Option<(u64, usize)> {
    let b = world.get_resource::<Brushes>()?;
    let hit = b.pick_ray(o, d);
    // terrain is not in the brush picking: its face wins when it is nearer
    if let Some((id, side, td)) = crate::disp_make::pick(world, o, d) {
        if hit.is_none_or(|(_, t)| td < t) {
            return Some((id, side));
        }
    }
    let (id, t) = hit?;
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let text = world.resource::<Editor>().doc.solid(id)?.to_string();
    let solid = brushedit::parse(&text)?;
    let (faces, planes) = brush::solid_faces(&solid);
    faces
        .iter()
        .filter(|f| dot(f.normal, d) < 0.0)
        .filter_map(|f| planes[f.side_index].as_ref().map(|pl| (f.side_index, (dot(pl.n, p) - pl.d).abs())))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(s, _)| (id, s))
}

fn ray_of(v: [f32; 6]) -> (V3, V3) {
    ([v[0] as f64, v[1] as f64, v[2] as f64], [v[3] as f64, v[4] as f64, v[5] as f64])
}

// ------------------------------------------------------------------------------------------ edits

/// The selected faces, or every side of the selected brushes when `whole`.
fn targets(world: &World, whole: bool) -> Vec<(u64, usize)> {
    if whole {
        let ids: Vec<u64> = world.resource::<brushes::BrushSel>().ids.iter().copied().collect();
        let ed = world.resource::<Editor>();
        ids.iter().flat_map(|id| (0..ed.doc.solid(*id).map(|t| brushedit::side_kvs(t).len()).unwrap_or(0)).map(move |s| (*id, s))).collect()
    } else {
        world.resource::<FaceSel>().faces.iter().copied().collect()
    }
}

/// Rewrites the selected faces (or every side of the selected brushes when `whole`) as one step.
fn edit(world: &mut World, label: &str, e: &Edit, stroke: Option<u64>, whole: bool) -> ActionResult {
    let targets = targets(world, whole);
    edit_on(world, label, e, stroke, targets)
}

/// «Синхронизировать»: the faces' texture laid flat in each face and run on across shared edges, corners and
/// planes, as one step. Of picked faces, the one picked first keeps its look and the rest follow it.
fn wrap_on(world: &mut World, targets: Vec<(u64, usize)>) -> ActionResult {
    if targets.is_empty() {
        return Err("no faces selected".into());
    }
    let mut texts: Vec<(u64, String, crate::doc::SolidOwner)> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        let mut ids: Vec<u64> = targets.iter().map(|t| t.0).collect();
        ids.sort_unstable();
        ids.dedup();
        for id in ids {
            let (Some(text), Some(owner)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { continue };
            texts.push((id, text.to_string(), owner.clone()));
        }
    }
    let size = |m: &str| brushes::tex_size(world, m);
    let habit = |m: &str| usual_scale(world, m);
    let ids: Vec<u64> = texts.iter().map(|t| t.0).collect();
    let cover = around(world, &ids);
    let sel = world.resource::<FaceSel>();
    let leads: HashSet<(u64, usize)> = sel.first.filter(|f| sel.faces.contains(f) && targets.contains(f)).into_iter().collect();
    let (laid, n, seams) = wrapped(&texts.iter().map(|(id, t, _)| (*id, t.as_str())).collect::<Vec<_>>(), &targets, &leads, &size, &habit, &cover);
    if n == 0 {
        return Err("no faces selected".into());
    }
    let solids: Vec<_> = texts.into_iter().filter_map(|(id, t, o)| laid.get(&id).filter(|x| **x != t).map(|x| (id, Some(x.clone()), o))).collect();
    if !solids.is_empty() {
        editor::apply_mixed_stroke(world, "Синхронизировать текстуру", vec![], solids, None)?;
    }
    keep_seams(world, &seams);
    if !seams.is_empty() {
        crate::ui::modebar::say(
            world,
            format!("Осталось швов: {}. Стены замыкаются в кольцо, и рисунок не ложится на него целое число раз, а растянуть незаметно нельзя: шов оставлен там, где его меньше всего видно, и отмечен красным", seams.len()),
            None,
        );
    }
    let list: Vec<Value> = seams.iter().map(|s| json!({"a": s.a, "b": s.b, "texels": s.texels})).collect();
    Ok(json!({"faces": n, "seams": seams.len(), "seam_list": list}))
}

/// Seams of the laying just done, marked in the view until the map changes.
fn keep_seams(world: &mut World, seams: &[crate::texlay::Seam]) {
    let rev = world.resource::<Editor>().revision;
    let mut s = world.resource_mut::<FaceSel>();
    s.seams = seams.iter().map(|x| [x.a, x.b]).collect();
    s.seams_rev = rev;
    s.rev += 1;
}

/// Blocks of the map standing close to `ids` that are not among them: they hide faces of the laid ones (a
/// joint against them shows no seam) and stay as they are. Tool blocks, water and ground hide nothing.
fn around(world: &World, ids: &[u64]) -> Vec<crate::texlay::Solid> {
    let Some(b) = world.get_resource::<Brushes>() else { return Vec::new() };
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for id in ids {
        if let Some(i) = b.info.get(id) {
            for k in 0..3 {
                lo[k] = lo[k].min(i.geo.lo[k]);
                hi[k] = hi[k].max(i.geo.hi[k]);
            }
        }
    }
    if lo[0] > hi[0] {
        return Vec::new();
    }
    let picked: HashSet<u64> = ids.iter().copied().collect();
    let mut keys: Vec<&u64> = b.info.keys().filter(|id| !picked.contains(id)).collect();
    keys.sort_unstable();
    keys.into_iter()
        .filter_map(|id| b.info.get(id))
        .map(|i| &i.geo)
        .filter(|g| !(g.disp || g.tools || g.trigger || g.clip || g.water) && (0..3).all(|k| g.lo[k] <= hi[k] + 8.0 && g.hi[k] >= lo[k] - 8.0))
        .map(|g| crate::texlay::Solid { planes: g.planes.clone(), lo: g.lo, hi: g.hi })
        .collect()
}

/// The scale `material` has most often on the map's faces where its picture is neither stretched nor fitted to
/// the face: the size the mapper chose for it.
fn usual_scale(world: &World, material: &str) -> Option<f64> {
    let want = crate::vfs::normalize(material);
    let tex = brushes::tex_size(world, &want);
    let ed = world.resource::<Editor>();
    let b = world.get_resource::<Brushes>()?;
    let mut count: HashMap<u64, (usize, f64)> = HashMap::new();
    for id in b.info.keys() {
        let Some(text) = ed.doc.solid(*id) else { continue };
        if !text.to_ascii_lowercase().contains(&want) {
            continue;
        }
        let Some(solid) = brushedit::parse(text) else { continue };
        let (faces, _) = brush::solid_faces(&solid);
        for (i, kv) in brushedit::side_kvs(text).iter().enumerate() {
            if crate::vfs::normalize(get(kv, "material").unwrap_or("")) != want {
                continue;
            }
            let Some(m) = mapping(kv) else { continue };
            if faces.iter().find(|f| f.side_index == i).is_some_and(|f| crate::texlay::fitted_face(&f.verts, &m, tex)) {
                continue;
            }
            // a ring of walls laid in sync may stretch one axis by a few hundredths: the other keeps the size
            let s = m.scale[1].abs();
            if (s - m.scale[0].abs()).abs() <= 0.045 * s.max(1e-9) {
                count.entry((s * 1e4).round() as u64).or_insert((0, s)).0 += 1;
            }
        }
    }
    count.into_values().max_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1))).map(|(_, s)| s)
}

/// The brush texts with sides `targets` laid in sync («Синхронизировать»), how many faces took part, and the
/// seams left. Ground patches are left out. `leads` were just laid by hand and the rest follows them; `habit`
/// is the scale a material usually has on the map; `cover`, blocks close by that only hide faces.
fn wrapped(texts: &[(u64, &str)], targets: &[(u64, usize)], leads: &HashSet<(u64, usize)>, size: &dyn Fn(&str) -> (u32, u32), habit: &dyn Fn(&str) -> Option<f64>, cover: &[crate::texlay::Solid]) -> (HashMap<u64, String>, usize, Vec<crate::texlay::Seam>) {
    let mut keys: Vec<(u64, usize)> = Vec::new();
    let mut pieces: Vec<crate::texlay::Piece> = Vec::new();
    let mut solids: Vec<crate::texlay::Solid> = Vec::new();
    for (id, text) in texts {
        if brushedit::has_disp(text) {
            continue;
        }
        let Some(solid) = brushedit::parse(text) else { continue };
        let (faces, planes) = brush::solid_faces(&solid);
        let block = solids.len();
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in faces.iter().flat_map(|f| f.verts.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        solids.push(crate::texlay::Solid { planes: planes.iter().flatten().map(|p| (p.n, p.d)).collect(), lo, hi });
        let kvs = brushedit::side_kvs(text);
        let mut sides: Vec<usize> = targets.iter().filter(|t| t.0 == *id).map(|t| t.1).collect();
        sides.sort_unstable();
        sides.dedup();
        for s in sides {
            let (Some(kv), Some(f)) = (kvs.get(s), faces.iter().find(|f| f.side_index == s)) else { continue };
            let Some(m) = mapping(kv) else { continue };
            let mat = crate::vfs::normalize(get(kv, "material").unwrap_or(""));
            pieces.push(crate::texlay::Piece { poly: f.verts.clone(), n: f.normal, map: m, tex: size(&mat), group: mat, lead: leads.contains(&(*id, s)), block });
            keys.push((*id, s));
        }
    }
    solids.extend(cover.iter().cloned());
    let (laid, seams) = crate::texlay::sync(&pieces, &solids, habit);
    let mut out: HashMap<u64, String> = HashMap::new();
    for (((id, s), mut m), p) in keys.iter().zip(laid).zip(&pieces) {
        m.shift = [wrap(m.shift[0], p.tex.0), wrap(m.shift[1], p.tex.1)];
        let t = out.entry(*id).or_insert_with(|| texts.iter().find(|x| x.0 == *id).map(|x| x.1.to_string()).unwrap_or_default());
        *t = brushedit::set_side(t, *s, &mapping_kvs(&m));
    }
    (out, keys.len(), seams)
}

/// Rewrites the given faces as one step; a step with the same `stroke` joins the last one.
fn edit_on(world: &mut World, label: &str, e: &Edit, stroke: Option<u64>, targets: Vec<(u64, usize)>) -> ActionResult {
    if targets.is_empty() {
        return Err("no faces selected".into());
    }
    let mut by: HashMap<u64, Vec<usize>> = HashMap::new();
    for (id, s) in &targets {
        by.entry(*id).or_default().push(*s);
    }
    let mut solids = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for (id, sides) in &by {
            let (Some(text), Some(owner)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { continue };
            if brushedit::has_disp(text) {
                continue;
            }
            let kvs = brushedit::side_kvs(text);
            let mut t = text.to_string();
            for s in sides {
                let Some(kv) = kvs.get(*s) else { continue };
                let Some(m) = mapping(kv) else { continue };
                let Some((poly, n)) = face_poly(text, *s) else { continue };
                let mat = match e {
                    Edit::MaterialFit(new) => new.as_str(),
                    _ => get(kv, "material").unwrap_or(""),
                };
                let size = brushes::tex_size(world, mat);
                t = brushedit::set_side(&t, *s, &apply_edit(e, &m, &poly, n, size));
            }
            solids.push((*id, Some(t), owner.clone()));
        }
    }
    let wrap = world.resource::<FaceSel>().wrap && !solids.is_empty();
    if wrap {
        solids = run_on(world, solids, &targets);
    }
    let n = targets.len();
    editor::apply_mixed_stroke(world, label, vec![], solids, stroke)?;
    if wrap {
        let seams = std::mem::take(&mut world.resource_mut::<FaceSel>().seams);
        let rev = world.resource::<Editor>().revision;
        let mut s = world.resource_mut::<FaceSel>();
        (s.seams, s.seams_rev) = (seams, rev);
    }
    world.resource_mut::<FaceSel>().rev += 1;
    Ok(json!({"faces": n}))
}

/// With «Синхронизировать» on: the edited brush texts laid on from the faces just changed. Picked faces: only
/// they are laid again, the other sides of their blocks only hide. Whole blocks picked: every side of them
/// with a material just changed.
fn run_on(world: &mut World, mut solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>, changed: &[(u64, usize)]) -> Vec<(u64, Option<String>, crate::doc::SolidOwner)> {
    let marked: Vec<(u64, usize)> = world.resource::<FaceSel>().faces.iter().copied().collect();
    if !marked.is_empty() {
        let mut t: Vec<(u64, usize)> = marked;
        t.extend(changed.iter().copied());
        t.sort_unstable();
        t.dedup();
        return lay_on(world, solids, &t, changed);
    }
    // a wall of several blocks runs on as one: a face edited on one of them carries the others along
    let picked: Vec<u64> = world.get_resource::<brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    if picked.len() <= MAX_RUN_ON {
        let ed = world.resource::<Editor>();
        for id in picked {
            if solids.iter().any(|s| s.0 == id) {
                continue;
            }
            if let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) {
                solids.push((id, Some(t.to_string()), o.clone()));
            }
        }
    }
    let mats: HashSet<String> = solids
        .iter()
        .filter_map(|(id, t, _)| t.as_ref().map(|t| (*id, t)))
        .flat_map(|(id, t)| {
            let kvs = brushedit::side_kvs(t);
            changed.iter().filter(move |c| c.0 == id).filter_map(move |c| kvs.get(c.1).map(|kv| crate::vfs::normalize(get(kv, "material").unwrap_or(""))))
        })
        .collect();
    let all: Vec<(u64, usize)> = solids
        .iter()
        .filter_map(|(id, t, _)| t.as_ref().map(|t| (*id, t)))
        .flat_map(|(id, t)| brushedit::side_kvs(t).into_iter().enumerate().filter(|(_, kv)| mats.contains(&crate::vfs::normalize(get(kv, "material").unwrap_or("")))).map(move |(s, _)| (id, s)).collect::<Vec<_>>())
        .collect();
    lay_on(world, solids, &all, changed)
}

/// The brush texts with sides `targets` laid on from the faces `changed` just now; the texts the laying left
/// as they were stay out, unless changed by hand.
fn lay_on(world: &mut World, mut solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>, targets: &[(u64, usize)], changed: &[(u64, usize)]) -> Vec<(u64, Option<String>, crate::doc::SolidOwner)> {
    {
        let ed = world.resource::<Editor>();
        for (id, _) in targets {
            if solids.iter().any(|s| s.0 == *id) {
                continue;
            }
            if let (Some(t), Some(o)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) {
                solids.push((*id, Some(t.to_string()), o.clone()));
            }
        }
    }
    let texts: Vec<(u64, String)> = solids.iter().filter_map(|(id, t, _)| t.clone().map(|t| (*id, t))).collect();
    let leads: HashSet<(u64, usize)> = changed.iter().copied().collect();
    let size = |m: &str| brushes::tex_size(world, m);
    let habit = |m: &str| usual_scale(world, m);
    let ids: Vec<u64> = texts.iter().map(|t| t.0).collect();
    let cover = around(world, &ids);
    let (laid, _, seams) = wrapped(&texts.iter().map(|(id, t)| (*id, t.as_str())).collect::<Vec<_>>(), targets, &leads, &size, &habit, &cover);
    world.resource_mut::<FaceSel>().seams = seams.iter().map(|x| [x.a, x.b]).collect();
    let before: HashMap<u64, String> = texts.into_iter().collect();
    // a selected block the laying did not change stays out of the step
    solids
        .into_iter()
        .map(|(id, t, o)| (id, laid.get(&id).cloned().or(t), o))
        .filter(|(id, t, _)| changed.iter().any(|c| c.0 == *id) || t.as_ref() != before.get(id))
        .collect()
}

/// More selected blocks than this are not re-laid on every hand edit of a face.
const MAX_RUN_ON: usize = 200;

/// Every side of the selected brushes gets `name`, as one step called `label`.
pub fn material_whole(world: &mut World, label: &str, name: &str) -> ActionResult {
    let name = crate::vfs::normalize(name);
    if !brushes::ensure_material(world, &name) {
        return Err(format!("нет материала {name}"));
    }
    edit(world, label, &Edit::MaterialFlat(name), None, true)
}

/// With no face picked, a texture change goes to every side of the selected brushes.
fn no_faces(world: &World) -> bool {
    world.resource::<FaceSel>().faces.is_empty()
}

pub fn op(world: &mut World, r: FaceReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("the map is not loaded".into());
    }
    let target = |world: &World, r: &FaceReq| -> Option<(u64, usize)> {
        match (r.brush, r.side, r.ray) {
            (Some(b), Some(s), _) => Some((b, s)),
            (_, _, Some(v)) => {
                let (o, d) = ray_of(v);
                pick(world, o, d)
            }
            _ => None,
        }
    };
    let whole = no_faces(world);
    match r.op.as_str() {
        "select" => {
            let f = target(world, &r);
            let mut s = world.resource_mut::<FaceSel>();
            if !r.add {
                s.faces.clear();
            }
            if let Some(f) = f {
                if r.add && s.faces.contains(&f) {
                    s.faces.remove(&f);
                } else {
                    s.faces.insert(f);
                }
            }
            if s.first.is_none_or(|x| !s.faces.contains(&x)) {
                let first = f.filter(|x| s.faces.contains(x));
                s.first = first;
            }
            s.rev += 1;
            Ok(json!({"face": f.map(|f| json!([f.0, f.1])), "selected": s.faces.len()}))
        }
        "clear" => {
            let mut s = world.resource_mut::<FaceSel>();
            s.faces.clear();
            s.hover = None;
            s.press = None;
            s.eyedrop = false;
            s.paint = None;
            s.stroke = None;
            s.rev += 1;
            drop(s);
            if let Some(mut v) = world.get_resource_mut::<FaceView>() {
                clear_view(&mut v);
            }
            Ok(json!({"selected": 0}))
        }
        "eyedrop" => {
            let mut s = world.resource_mut::<FaceSel>();
            s.eyedrop = r.on.unwrap_or(!s.eyedrop);
            s.rev += 1;
            Ok(json!({"eyedrop": s.eyedrop}))
        }
        "pick" => {
            let Some((id, side)) = target(world, &r) else { return Err("no face there".into()) };
            let kv = world.resource::<Editor>().doc.solid(id).and_then(|t| brushedit::side_kvs(t).into_iter().nth(side)).ok_or("no such face")?;
            let m = mapping(&kv).ok_or("the face has no texture axes")?;
            let material = get(&kv, "material").unwrap_or("").to_string();
            world.resource_mut::<FaceSel>().eyedrop = false;
            // with «Кисть» on, Alt+click only loads the brush
            if world.resource::<FaceSel>().paint.is_some() {
                let mut s = world.resource_mut::<FaceSel>();
                s.paint = Some(crate::vfs::normalize(&material));
                s.rev += 1;
                world.resource_mut::<FaceUi>().remember(&material);
                return Ok(json!({"material": material, "paint": true}));
            }
            let n = world.resource::<FaceSel>().faces.len();
            let applied = if n > 0 {
                brushes::ensure_material(world, &material);
                edit(world, "Вид грани", &Edit::Look { material: material.clone(), scale: m.scale, rot: m.rot }, None, false)?;
                n
            } else {
                0
            };
            world.resource_mut::<FaceUi>().remember(&material);
            Ok(json!({"material": material, "scale": m.scale, "rot": m.rot, "applied": applied}))
        }
        "material" => {
            let name = r.material.clone().ok_or("material is required")?;
            let name = crate::vfs::normalize(&name);
            if !brushes::ensure_material(world, &name) {
                return Err(format!("no material {name}"));
            }
            let fit = crate::content::library::note_of(&name).is_some_and(|n| n.fit);
            let e = if fit {
                Edit::MaterialFit(name.clone())
            } else if whole {
                Edit::MaterialFlat(name.clone())
            } else {
                Edit::Material(name.clone())
            };
            let res = edit(world, if fit { "Материал по размеру грани" } else { "Материал" }, &e, None, whole)?;
            world.resource_mut::<FaceUi>().remember(&name);
            Ok(res)
        }
        "set" => edit(world, "Текстура грани", &Edit::Set { shift: [r.shift_u, r.shift_v], scale: [r.scale_u, r.scale_v], rot: r.rot }, r.stroke, false),
        "nudge" => edit(
            world,
            "Текстура грани",
            &Edit::Nudge { shift: [r.shift_u.unwrap_or(0.0), r.shift_v.unwrap_or(0.0)], frac: r.frac.unwrap_or([0.0; 2]), scale: [r.scale_u.unwrap_or(0.0), r.scale_v.unwrap_or(0.0)], rot: r.rot.unwrap_or(0.0), grow: r.grow.filter(|g| g.is_finite() && *g > 1e-3).unwrap_or(1.0) },
            r.stroke,
            whole,
        ),
        "fit" => edit(world, "По размеру грани", &Edit::Fit, None, whole),
        // on, or again while on: the picked faces or blocks are laid on at once; `on: false` turns it off
        "wrap" => {
            let on = r.on != Some(false);
            {
                let mut s = world.resource_mut::<FaceSel>();
                s.wrap = on;
                s.rev += 1;
            }
            let t = targets(world, whole);
            if !on || t.is_empty() {
                return Ok(json!({"wrap": on, "faces": 0}));
            }
            let mut v = wrap_on(world, t)?;
            v["wrap"] = json!(on);
            Ok(v)
        }
        "align" => {
            let face = match r.mode.as_deref() {
                Some("face") => true,
                Some("world") | None => false,
                Some(o) => return Err(format!("align mode {o}: world or face")),
            };
            edit(world, if face { "По грани" } else { "По миру" }, &Edit::Align(face), None, whole)
        }
        "justify" => {
            let c = |s: &Option<String>| s.as_deref().and_then(|x| x.chars().next());
            edit(world, "Выравнивание текстуры", &Edit::Justify(c(&r.h), c(&r.v)), None, whole)
        }
        "reset" => edit(world, "Сброс текстуры", &Edit::Reset, None, whole),
        "paint_mode" => {
            // on with a material, on with the faces' own material or the last one used, or off
            let want = r.on.unwrap_or(true);
            let m = if want {
                let m = r
                    .material
                    .clone()
                    .map(|m| crate::vfs::normalize(&m))
                    .or_else(|| world.resource::<FaceView>().material.clone())
                    .or_else(|| {
                        let vfs = world.get_resource::<crate::assets::Lib>().map(|l| &l.vfs);
                        let mine = crate::content::library::mine_catalog();
                        world
                            .resource::<FaceUi>()
                            .recent
                            .iter()
                            .find(|n| {
                                let r = format!("materials/{n}.vmt");
                                let exists = vfs.is_none_or(|v| v.exists(&r));
                                let archived = vfs.is_some_and(|v| is_archived_mine(v, &mine, n));
                                exists && !archived
                            })
                            .cloned()
                    });
                let m = m.ok_or_else(|| crate::cmds::fill("Сначала выберите материал: «Сменить…» или Alt + {mouse:left} по грани"))?;
                if !brushes::ensure_material(world, &m) {
                    return Err(format!("нет материала {m}"));
                }
                world.resource_mut::<FaceUi>().remember(&m);
                Some(m)
            } else {
                None
            };
            let mut s = world.resource_mut::<FaceSel>();
            s.paint = m.clone();
            s.stroke = None;
            s.eyedrop = false;
            if m.is_some() {
                s.faces.clear();
            }
            s.rev += 1;
            Ok(json!({"paint": m}))
        }
        "paint" => {
            // one dab of a stroke: dabs of the same stroke are one undo step
            let Some(f) = target(world, &r) else { return Err("no face there".into()) };
            let m = r.material.clone().map(|m| crate::vfs::normalize(&m)).or_else(|| world.resource::<FaceSel>().paint.clone()).ok_or("«Кисть» выключена")?;
            if !brushes::ensure_material(world, &m) {
                return Err(format!("нет материала {m}"));
            }
            edit_on(world, "Покрасить грани", &Edit::Material(m), r.stroke, vec![f])
        }
        "replace_all" => {
            let (Some(from), Some(to)) = (r.from_mat.clone(), r.material.clone()) else { return Err("replace_all: give from_mat and material".into()) };
            let (from, to) = (crate::vfs::normalize(&from), crate::vfs::normalize(&to));
            if !brushes::ensure_material(world, &to) {
                return Err(format!("нет материала {to}"));
            }
            let targets = faces_with(world, &from);
            let n = targets.len();
            if n == 0 {
                return Err(format!("на карте нет граней с {from}"));
            }
            edit_on(world, "Заменить материал везде", &Edit::Material(to), None, targets)?;
            world.resource_mut::<FaceUi>().replace_from = None;
            Ok(json!({"faces": n}))
        }
        "count" => {
            let m = crate::vfs::normalize(&r.material.clone().ok_or("count: give material")?);
            Ok(json!({"faces": faces_with(world, &m).len()}))
        }
        "material_info" => {
            let m = crate::vfs::normalize(&r.material.clone().ok_or("material_info: give material")?);
            let lib = world.get_resource::<crate::assets::Lib>().ok_or("content is still loading")?;
            let mats = world.resource::<Assets<crate::render::WfMaterial>>();
            let wf = lib.mats.get(&m).and_then(|h| mats.get(h));
            let mask = |v: f32| match v.round() as i32 {
                1 => "bump_alpha",
                2 => "base_alpha",
                3 => "base_alpha_inv",
                4 => "envmap_mask",
                _ => "none",
            };
            Ok(match wf {
                Some(wf) => json!({
                    "material": m,
                    "loaded": true,
                    "relief": wf.params.extra.x > 0.5,
                    "shine": wf.params.extra.w,
                    "shine_mask": mask(wf.params.anim.z),
                }),
                None => json!({"material": m, "loaded": false, "relief": false, "shine": 0.0, "shine_mask": "none"}),
            })
        }
        "replace_from" => {
            world.resource_mut::<FaceUi>().replace_from = r.material.clone().map(|m| crate::vfs::normalize(&m));
            world.resource_mut::<FaceSel>().rev += 1;
            Ok(info(world))
        }
        "info" => Ok(info(world)),
        other => Err(format!("unknown face op {other}")),
    }
}

/// Every face of the map's blocks with material `m` (normalised); ground patches are left alone.
fn faces_with(world: &World, m: &str) -> Vec<(u64, usize)> {
    let ed = world.resource::<Editor>();
    let Some(b) = world.get_resource::<Brushes>() else { return Vec::new() };
    let mut out = Vec::new();
    let mut ids: Vec<u64> = b.info.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let Some(text) = ed.doc.solid(id) else { continue };
        if brushedit::has_disp(text) {
            continue;
        }
        for (s, kv) in brushedit::side_kvs(text).iter().enumerate() {
            if get(kv, "material").is_some_and(|x| crate::vfs::normalize(x) == m) {
                out.push((id, s));
            }
        }
    }
    out
}

pub fn info(world: &mut World) -> Value {
    refresh_now(world);
    let v = world.resource::<FaceView>();
    let s = world.resource::<FaceSel>();
    json!({
        "selected": v.count,
        "faces": s.faces.iter().take(64).map(|f| json!([f.0, f.1])).collect::<Vec<_>>(),
        "material": v.material,
        "size": [v.size.0, v.size.1],
        "map": v.map.as_ref().map(|m| json!({"u": m.u, "v": m.v, "shift": m.shift, "scale": m.scale, "rot": m.rot})),
        "hover": s.hover.map(|f| json!([f.0, f.1])),
        "drawn_polys": v.polys.len(),
        "hover_drawn": v.hover.is_some(),
        "eyedrop": s.eyedrop,
        "wrap": s.wrap,
        "seams": v.seams.len(),
        "paint": s.paint,
        "replace": v.replace.as_ref().map(|(m, n)| json!({"material": m, "faces": n})),
    })
}

fn clear_view(v: &mut FaceView) {
    v.count = 0;
    v.polys.clear();
    v.hover = None;
    v.eyedrop = false;
    v.paint = None;
    v.seen = (0, 0, None, 0);
}

/// Clears selected faces and transient highlight state without changing object selection.
pub fn clear_sel(s: &mut FaceSel, v: &mut FaceView) {
    if !s.faces.is_empty() || s.hover.is_some() || s.press.is_some() || s.eyedrop || s.paint.is_some() || s.stroke.is_some() {
        s.faces.clear();
        s.hover = None;
        s.press = None;
        s.eyedrop = false;
        s.paint = None;
        s.stroke = None;
        s.rev += 1;
    }
    clear_view(v);
}

/// Dismisses face selection, hover and tool-only pickers when leaving `Tool::Faces`.
pub fn leave_res(s: &mut FaceSel, v: &mut FaceView, f: &mut FaceUi) {
    s.was_faces = false;
    clear_sel(s, v);
    if !f.target {
        f.browser = false;
        f.paint_pick = false;
        f.replace_pick = false;
    }
}

/// World-based counterpart of [`leave_res`] for tool switches and mode changes.
pub fn leave(world: &mut World) {
    if let Some(mut s) = world.get_resource_mut::<FaceSel>() {
        s.was_faces = false;
        if !s.faces.is_empty() || s.hover.is_some() || s.press.is_some() || s.eyedrop || s.paint.is_some() || s.stroke.is_some() {
            s.faces.clear();
            s.hover = None;
            s.press = None;
            s.eyedrop = false;
            s.paint = None;
            s.stroke = None;
            s.rev += 1;
        }
    }
    if let Some(mut v) = world.get_resource_mut::<FaceView>() {
        clear_view(&mut v);
    }
    if let Some(mut f) = world.get_resource_mut::<FaceUi>() {
        if !f.target {
            f.close_browser();
        }
    }
}

/// Another map is open: no faces picked, no brush armed, no replacement waiting.
pub fn forget(world: &mut World) {
    if let Some(mut s) = world.get_resource_mut::<FaceSel>() {
        s.faces.clear();
        s.paint = None;
        s.stroke = None;
        s.eyedrop = false;
        s.hover = None;
        s.press = None;
        s.was_faces = false;
        s.rev += 1;
    }
    if let Some(mut v) = world.get_resource_mut::<FaceView>() {
        clear_view(&mut v);
    }
    if let Some(mut f) = world.get_resource_mut::<FaceUi>() {
        f.replace_from = None;
        f.replace_to = None;
        f.picked = None;
        f.close_browser();
    }
}

/// Clears any pending material-browser confirmation (called on map switch or close).
pub fn clear_pending(world: &mut World) {
    if let Some(mut f) = world.get_resource_mut::<FaceUi>() {
        f.pending_action = None;
    }
}

/// Refreshes material-picker state after a project material is removed.
/// Always evicts the cached local thumbnail so any stock/library fallback re-reads live VFS.
pub(crate) fn on_material_removed(world: &mut World, material: &str, still_in_vfs: bool) {
    let m = crate::vfs::normalize(material);
    if let Some(mut f) = world.get_resource_mut::<FaceUi>() {
        f.thumbs.remove(&m);
        f.all.clear();
        if matches!(&f.pending_action, Some(PendingMatAction::RemoveProject { material, .. } | PendingMatAction::ArchiveMine { material, .. } | PendingMatAction::DeleteMine { material, .. }) if *material == m) {
            f.pending_action = None;
        }
        if !still_in_vfs {
            f.recent.retain(|x| x != &m);
            if f.picked.as_deref() == Some(m.as_str()) {
                f.picked = None;
            }
            if f.replace_to.as_deref() == Some(m.as_str()) {
                f.replace_to = None;
            }
            if f.replace_from.as_deref() == Some(m.as_str()) {
                f.replace_from = None;
            }
        }
    }
    if !still_in_vfs {
        if let Some(mut s) = world.get_resource_mut::<FaceSel>() {
            if s.paint.as_deref() == Some(m.as_str()) {
                s.paint = None;
                s.stroke = None;
                s.rev += 1;
            }
        }
        if let Some(mut v) = world.get_resource_mut::<FaceView>() {
            v.map_mats.retain(|x| x != &m);
            if v.paint.as_deref() == Some(m.as_str()) {
                v.paint = None;
            }
        }
        if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
            if crate::vfs::normalize(&u.block_material) == m {
                u.block_material = crate::brushes::BOX_MATERIAL.to_string();
            }
        }
    }
}

/// Cleans stale picker candidates after a personal «Мои текстуры» material is archived.
pub(crate) fn on_material_archived(world: &mut World, material: &str) {
    let m = crate::vfs::normalize(material);
    if let Some(mut f) = world.get_resource_mut::<FaceUi>() {
        f.recent.retain(|x| x != &m);
        if f.picked.as_deref() == Some(m.as_str()) {
            f.picked = None;
        }
        if f.replace_to.as_deref() == Some(m.as_str()) {
            f.replace_to = None;
        }
        if matches!(&f.pending_action, Some(PendingMatAction::ArchiveMine { material, .. }) if *material == m) {
            f.pending_action = None;
        }
    }
    if let Some(mut s) = world.get_resource_mut::<FaceSel>() {
        if s.paint.as_deref() == Some(m.as_str()) {
            s.paint = None;
            s.stroke = None;
            s.rev += 1;
        }
    }
    if let Some(mut v) = world.get_resource_mut::<FaceView>() {
        if v.paint.as_deref() == Some(m.as_str()) {
            v.paint = None;
        }
    }
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        if crate::vfs::normalize(&u.block_material) == m {
            u.block_material = crate::brushes::BOX_MATERIAL.to_string();
        }
    }
}

// ------------------------------------------------------------------------------------------ view

fn to_bevy_poly(poly: &[V3]) -> Vec<Vec3> {
    poly.iter().map(|p| Vec3::from_array(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))).collect()
}

fn refresh_now(world: &mut World) {
    if let Some(u) = world.get_resource::<crate::ui::UiState>() {
        let in_faces = u.tool == crate::ui::Tool::Faces;
        if in_faces {
            world.resource_mut::<FaceSel>().was_faces = true;
        } else if world.resource::<FaceSel>().was_faces {
            leave(world);
        }
    }
    let rev = world.resource::<Editor>().revision;
    let (srev, hover) = {
        let s = world.resource::<FaceSel>();
        (s.rev, s.hover)
    };
    let picked: Vec<u64> = world.get_resource::<brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    let brushes = picked.len();
    // which brushes, not only how many: another pick of the same count has other materials
    let key = picked.iter().fold(brushes, |h, id| h.wrapping_mul(1_000_003).wrapping_add(*id as usize));
    if world.resource::<FaceView>().seen == (rev, srev, hover, key) {
        return;
    }
    let replace = world.resource::<FaceUi>().replace_from.clone().map(|m| {
        let n = faces_with(world, &m).len();
        (m, n)
    });
    // faces of brushes that are gone drop out
    let alive: BTreeSet<(u64, usize)> = {
        let ed = world.resource::<Editor>();
        world.resource::<FaceSel>().faces.iter().copied().filter(|(id, _)| ed.doc.solid(*id).is_some()).collect()
    };
    world.resource_mut::<FaceSel>().faces = alive.clone();
    let mut v = FaceView { count: alive.len(), brushes, seen: (rev, srev, hover, key), eyedrop: world.resource::<FaceSel>().eyedrop, paint: world.resource::<FaceSel>().paint.clone(), wrap: world.resource::<FaceSel>().wrap, replace, ..default() };
    {
        let s = world.resource::<FaceSel>();
        if s.seams_rev == rev {
            v.seams = s.seams.iter().map(|x| to_bevy_poly(x)).filter(|p| p.len() == 2).map(|p| [p[0], p[1]]).collect();
        }
    }
    v.map_mats = world.resource::<FaceView>().map_mats.clone();
    if v.map_mats.is_empty() {
        if let Some(b) = world.get_resource::<Brushes>() {
            let mut m: Vec<String> = b.material_names();
            m.sort();
            v.map_mats = m;
        }
    }
    let mut mats: BTreeSet<String> = BTreeSet::new();
    {
        let ed = world.resource::<Editor>();
        for (id, s) in &alive {
            let Some(text) = ed.doc.solid(*id) else { continue };
            let kvs = brushedit::side_kvs(text);
            let Some(kv) = kvs.get(*s) else { continue };
            mats.insert(crate::vfs::normalize(get(kv, "material").unwrap_or("")));
            if v.map.is_none() {
                v.map = mapping(kv);
            }
            if let Some((poly, _)) = face_poly(text, *s) {
                v.polys.push(to_bevy_poly(&poly));
            }
        }
        // no face picked: the card speaks of all sides of the selected brushes
        if alive.is_empty() {
            for id in &picked {
                let Some(text) = ed.doc.solid(*id) else { continue };
                for kv in brushedit::side_kvs(text) {
                    let m = crate::vfs::normalize(get(&kv, "material").unwrap_or(""));
                    if !m.starts_with("tools/") {
                        mats.insert(m);
                    }
                }
            }
        }
        if let Some((id, s)) = hover {
            if let Some(text) = ed.doc.solid(id) {
                v.hover = face_poly(text, s).map(|(p, _)| to_bevy_poly(&p));
            }
        }
    }
    if mats.len() == 1 {
        let m = mats.into_iter().next().unwrap();
        v.size = brushes::tex_size(world, &m);
        v.material = Some(m);
    }
    world.insert_resource(v);
}

fn refresh(world: &mut World) {
    if world.contains_resource::<Editor>() && world.contains_resource::<Brushes>() {
        refresh_now(world);
    }
}

fn draw(mut g: Gizmos<FaceLines>, v: Res<FaceView>, u: Option<Res<crate::ui::UiState>>) {
    let in_faces = u.is_some_and(|u| u.tool == crate::ui::Tool::Faces);
    if !in_faces && v.polys.is_empty() {
        return;
    }
    if in_faces {
        // a seam the laying left: a red line along it, with a bar across each end so a short one still shows
        let red = Color::srgb(0.95, 0.15, 0.1);
        for [a, b] in &v.seams {
            let d = (*b - *a).normalize_or_zero();
            let side = d.cross(Vec3::Y).normalize_or(d.cross(Vec3::X).normalize_or_zero()) * 4.0;
            g.line(*a, *b, red);
            g.line(*a + side * 0.25, *b + side * 0.25, red);
            for p in [*a, *b] {
                g.line(p - side, p + side, red);
            }
        }
    }
    let sel = Color::srgb(1.0, 0.62, 0.2);
    for p in &v.polys {
        let c = p.iter().copied().sum::<Vec3>() / p.len().max(1) as f32;
        // an inner ring too, so the face reads apart from its neighbour's edge
        let inner: Vec<Vec3> = p.iter().map(|x| *x + (c - *x).normalize_or_zero() * 2.0f32.min((c - *x).length() * 0.2)).collect();
        for ring in [p, &inner] {
            g.linestrip(ring.iter().copied().chain(ring.first().copied()), sel);
        }
    }
    if in_faces {
        if let Some(h) = &v.hover {
            g.linestrip(h.iter().copied().chain(h.first().copied()), Color::srgba(1.0, 1.0, 1.0, 0.7));
        }
    }
}

/// The face tool in the 3D view: hover, click to select (Shift adds), Alt-click or the eyedropper takes a look.
pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, left_pressed: bool, left_down: bool, left_released: bool, shift: bool, alt: bool) {
    let src = ray.filter(|_| !over_ui).map(|(p, r)| {
        let o = to_source(r.origin);
        let d = to_source(*r.direction);
        (p, [o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64])
    });
    let hover = src.and_then(|(_, o, d)| pick(world, o, d));
    if world.resource::<FaceSel>().hover != hover {
        world.resource_mut::<FaceSel>().hover = hover;
    }
    let Some((p, o, d)) = src else {
        world.resource_mut::<FaceSel>().press = None;
        return;
    };
    // «Кисть»: a press starts a stroke, every face the held button passes over is painted once
    if world.resource::<FaceSel>().paint.is_some() && !alt {
        let mut s = world.resource_mut::<FaceSel>();
        if left_pressed {
            s.strokes += 1;
            let id = s.strokes;
            s.stroke = Some((id, BTreeSet::new()));
        }
        // a press and release within one frame still paints the face under it
        let mut paint = None;
        if let (Some(f), Some((id, done))) = (hover, s.stroke.as_mut()) {
            if (left_down || left_pressed) && done.insert(f) {
                paint = Some((f, *id));
            }
        }
        if !left_down || left_released {
            s.stroke = None;
        }
        if let Some((f, id)) = paint {
            world.resource_mut::<Actions>().push(Action::Face(FaceReq { op: "paint".into(), brush: Some(f.0), side: Some(f.1), stroke: Some(id), ..default() }));
        }
        return;
    }
    if left_pressed {
        world.resource_mut::<FaceSel>().press = Some(p);
    }
    if left_released {
        let Some(p0) = world.resource_mut::<FaceSel>().press.take() else { return };
        if p0.distance(p) >= 5.0 {
            return;
        }
        let ray = Some([o[0] as f32, o[1] as f32, o[2] as f32, d[0] as f32, d[1] as f32, d[2] as f32]);
        let look = alt || world.resource::<FaceSel>().eyedrop;
        let req = FaceReq { op: if look { "pick" } else { "select" }.into(), ray, add: shift, ..default() };
        world.resource_mut::<Actions>().push(Action::Face(req));
    }
}

// ------------------------------------------------------------------------------------------ interface

enum Thumb {
    Pending,
    Ready(egui::TextureHandle),
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PickContext {
    target: bool,
    for_model: bool,
    paint_pick: bool,
    replace_pick: bool,
    replace_from: Option<String>,
    face_count: usize,
    face_material: Option<String>,
}

impl PickContext {
    fn now(f: &FaceUi, v: &FaceView) -> Self {
        Self {
            target: f.target,
            for_model: f.for_model,
            paint_pick: f.paint_pick,
            replace_pick: f.replace_pick,
            replace_from: f.replace_from.clone(),
            face_count: v.count,
            face_material: v.material.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PendingMatAction {
    ArchiveMine {
        material: String,
        title: String,
        vfs_ptr: usize,
        pick_ctx: PickContext,
    },
    RemoveProject {
        material: String,
        rel: String,
        title: String,
        root: PathBuf,
        vfs_ptr: usize,
        pick_ctx: PickContext,
    },
    DeleteMine {
        material: String,
        title: String,
        vfs_ptr: usize,
        pick_ctx: PickContext,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum TileAction {
    ArchiveMine,
    RestoreMine,
    RemoveProject { rel: String, used: usize },
}

/// The face card and the material browser: thumbnails, the material list, recent picks.
#[derive(Resource, Default)]
pub struct FaceUi {
    pub browser: bool,
    pub query: String,
    /// «Порядок» and «Показывать», kept in the settings by [`keep_choice`].
    pub order: MatOrder,
    pub show: MatShow,
    all: Vec<String>,
    recent: Vec<String>,
    thumbs: HashMap<String, Thumb>,
    loader: Option<crate::thumbq::Loader>,
    /// Ready pictures and the egui pass each was last drawn in, for letting go of the ones scrolled away.
    thumb_used: HashMap<String, u64>,
    thumb_pass: u64,
    /// Owner's names of materials, read with `all`: a search looks thousands of them up.
    titles: HashMap<String, String>,
    /// The filtered list and what it was worked out for: reading the content index for every material is
    /// far too slow to do every frame.
    listed: Option<(ListKey, Arc<BrowserList>)>,
    /// Library packs for the source list (folder name, name, on) and the library revision they are of.
    packs_seen: Option<(u64, Vec<(String, String, bool)>)>,
    stroke: u64,
    dragging: Option<u64>,
    /// Another tool asked for a material: a pick goes to `picked` instead of onto faces.
    pub target: bool,
    pub picked: Option<String>,
    /// «Заменить везде»: the material to be replaced, while its new one is being chosen and confirmed.
    pub replace_from: Option<String>,
    /// «Кисть» was asked for with no material: the catalogue's pick loads it.
    pub paint_pick: bool,
    /// The catalogue is choosing the new material for «Заменить везде», and the choice.
    pub replace_pick: bool,
    pub replace_to: Option<String>,
    own_rev: u64,
    /// Where the browser's materials come from: "" all, "game", "project", or a library pack's folder name.
    pub pack: String,
    /// No map and no project behind the browser: see [`browser_body`].
    pub bare: bool,
    /// The pick goes on a model: materials made for models are offered too.
    pub for_model: bool,
    /// Materials shown by the browser right now (capped) and total count before capping.
    pub shown: Vec<String>,
    pub shown_total: usize,
    /// Show archived personal «Мои текстуры» materials in the browser so they can be restored.
    pub show_archived: bool,
    /// Pending explicit confirmation modal for archiving a personal material or deleting a project material.
    pending_action: Option<PendingMatAction>,
    /// VFS pointer used for the cached list and thumbnail worker; changing map/project resets both.
    vfs_ptr: usize,
    /// Own materials seen on the previous revision, so removing a project override evicts its cached local thumbnail.
    own_seen: HashSet<String>,
    /// Ground blends the painter wrote by itself, read with `all`: never offered in the window.
    auto_blends: HashSet<String>,
    /// Materials that answer each word of the query by meaning («кирпич» → brick/…), one bit per word; for
    /// (query, list length).
    meant: Option<((String, usize), HashMap<String, u64>)>,
}

/// Folders of materials that never go on a brush.
const NOT_BRUSH: &[&str] = &["models/", "decals/", "effects/", "particle/", "particles/", "sprites/", "vgui/", "console/", "hud/", "skybox/", "overlays/", "debug/", "editor/", "voice/", "engine/", "cable/", "shadertest/"];

impl FaceUi {
    pub fn confirm_open(&self) -> bool {
        self.pending_action.is_some()
    }

    pub fn confirm_kind(&self) -> Option<&'static str> {
        match &self.pending_action {
            Some(PendingMatAction::ArchiveMine { .. }) => Some("archive_mine"),
            Some(PendingMatAction::RemoveProject { .. }) => Some("remove_project"),
            Some(PendingMatAction::DeleteMine { .. }) => Some("delete_mine"),
            None => None,
        }
    }

    pub fn close_browser(&mut self) {
        self.browser = false;
        self.target = false;
        self.for_model = false;
        self.paint_pick = false;
        self.replace_pick = false;
        self.pending_action = None;
    }

    fn sync_vfs(&mut self, vfs: &Vfs) {
        let ptr = vfs as *const Vfs as usize;
        if self.vfs_ptr != ptr {
            self.vfs_ptr = ptr;
            self.all.clear();
            self.thumbs.clear();
            self.thumb_used.clear();
            self.own_seen.clear();
            self.loader = None;
            self.listed = None;
            self.pending_action = None;
        }
    }

    fn remember(&mut self, name: &str) {
        let n = crate::vfs::normalize(name);
        self.recent.retain(|x| *x != n);
        self.recent.insert(0, n);
        self.recent.truncate(RECENT_KEEP);
    }

    fn list(&mut self, vfs: &Vfs) -> &[String] {
        self.sync_vfs(vfs);
        // an import or removal changes materials: the list is read again, and pictures of own/previously-own materials are redrawn
        let rev = crate::content::rev() ^ (crate::content::library::rev() << 32);
        if self.own_rev != rev {
            self.own_rev = rev;
            self.all.clear();
            self.listed = None;
            let prev_own = std::mem::take(&mut self.own_seen);
            self.thumbs.retain(|n, _| {
                let r = format!("materials/{n}.vmt");
                !(prev_own.contains(n) || vfs.is_project(&r) || vfs.is_library(&r))
            });
            let thumbs = &self.thumbs;
            self.thumb_used.retain(|n, _| thumbs.contains_key(n));
        }
        if self.all.is_empty() {
            let read = |m: &str| vfs.read(&format!("materials/{m}.vmt")).map(|d| String::from_utf8_lossy(&d).into_owned());
            let names: Vec<String> = vfs
                .list("materials/")
                .into_iter()
                .filter_map(|p| p.strip_suffix(".vmt").map(|s| s.trim_start_matches("materials/").to_string()))
                .filter(|n| n.starts_with("models/") || !NOT_BRUSH.iter().any(|x| n.starts_with(x)))
                .collect();
            self.auto_blends = names.iter().filter(|n| crate::paint::is_auto_blend(n, read)).map(|n| crate::vfs::normalize(n)).collect();
            let auto = &self.auto_blends;
            self.all = names
                .into_iter()
                .filter(|n| !auto.contains(&crate::vfs::normalize(n)))
                .filter(|n| !crate::content::import::is_pbr_part(n, read))
                .collect();
            self.own_seen = self
                .all
                .iter()
                .filter(|n| {
                    let r = format!("materials/{n}.vmt");
                    vfs.is_project(&r) || vfs.is_library(&r)
                })
                .cloned()
                .collect();
            self.titles = crate::content::material_titles();
        }
        &self.all
    }

    fn title(&self, name: &str) -> Option<&str> {
        self.titles.get(name).map(String::as_str)
    }

    pub fn thumb(&mut self, ctx: &egui::Context, vfs: &Arc<Vfs>, name: &str) -> Option<egui::TextureId> {
        self.sync_vfs(vfs);
        if self.loader.is_none() {
            let vfs = vfs.clone();
            let workers = (crate::bg::workers() / 4).clamp(1, 3);
            self.loader = Some(crate::thumbq::Loader::new(workers, move |n| material_thumb(&vfs, n)));
        }
        let pass = ctx.cumulative_pass_nr();
        if pass != self.thumb_pass {
            self.thumb_pass = pass;
            self.take_thumbs(ctx);
        }
        match self.thumbs.get(name) {
            Some(Thumb::Ready(t)) => {
                let id = t.id();
                match self.thumb_used.get_mut(name) {
                    Some(u) => *u = pass,
                    None => {
                        self.thumb_used.insert(name.to_string(), pass);
                    }
                }
                Some(id)
            }
            Some(_) => None,
            None => {
                if let Some(l) = &self.loader {
                    // requests that fell off the queue are asked for again once their tile shows
                    for gone in l.ask(name.to_string()) {
                        if matches!(self.thumbs.get(&gone), Some(Thumb::Pending)) {
                            self.thumbs.remove(&gone);
                        }
                    }
                }
                self.thumbs.insert(name.to_string(), Thumb::Pending);
                None
            }
        }
    }

    /// Once per pass: a few decoded pictures onto the GPU, and the ones not drawn for a while let go.
    fn take_thumbs(&mut self, ctx: &egui::Context) {
        let Some(l) = self.loader.as_mut() else { return };
        l.collect();
        let mut made = 0;
        while made < crate::thumbq::UPLOADS_PER_FRAME {
            let Some((n, img)) = l.arrived.pop_front() else { break };
            // evicted or re-read since it was asked for
            if !matches!(self.thumbs.get(&n), Some(Thumb::Pending)) {
                continue;
            }
            let t = match img {
                Some((w, h, px)) => {
                    made += 1;
                    self.thumb_used.insert(n.clone(), self.thumb_pass);
                    Thumb::Ready(ctx.load_texture(format!("mat:{n}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR))
                }
                None => Thumb::None,
            };
            self.thumbs.insert(n, t);
        }
        if !l.arrived.is_empty() {
            ctx.request_repaint();
        }
        if self.thumb_used.len() > crate::thumbq::KEEP {
            for n in crate::thumbq::stale(&self.thumb_used, crate::thumbq::KEEP, self.thumb_pass.saturating_sub(120)) {
                self.thumb_used.remove(&n);
                self.thumbs.remove(&n);
            }
        }
    }
}

/// The picture a material shows in lists. A see-through one lies over a light checker: its own colour over the
/// dark panel reads as black. A pane with no picture of its own (`Refract`, a mirror) shows its tint.
fn material_thumb(vfs: &Vfs, name: &str) -> Option<(u32, u32, Vec<u8>)> {
    let d = crate::material::resolve(vfs, name);
    let (w, h, mut px) = match d.base.as_ref() {
        Some(p) => crate::texture::load_small_rgba(&vfs.read(p)?, 96).map(|(w, h, px, _)| (w, h, px))?,
        None if d.found && (d.glass || d.shader == "lightmappedreflective") => {
            let c = d.tint.map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8);
            (16, 16, [c[0], c[1], c[2], 255].repeat(16 * 16))
        }
        None => return None,
    };
    if d.translucent && !d.additive {
        over_checker(&mut px, w, d.alpha, if d.glass { crate::material::GLASS_MIN_ALPHA } else { 0.0 });
    }
    Some((w, h, px))
}

/// Lays RGBA pixels (`w` wide) over a light checker, opacity scaled by `alpha` and kept at least `floor`.
fn over_checker(px: &mut [u8], w: u32, alpha: f32, floor: f32) {
    let w = w.max(1);
    let cell = (w / 6).max(2);
    for (i, p) in px.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let back = if (x / cell + y / cell) % 2 == 0 { 236.0 } else { 196.0 };
        let a = (f32::from(p[3]) / 255.0 * alpha).max(floor).clamp(0.0, 1.0);
        for c in &mut p[..3] {
            *c = (f32::from(*c) * a + back * (1.0 - a)).round() as u8;
        }
        p[3] = 255;
    }
}

pub(crate) fn swatch(ui: &mut egui::Ui, tex: Option<egui::TextureId>, side: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    match tex {
        Some(t) => {
            ui.painter().image(t, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        None => {
            ui.painter().rect_filled(r, 3.0, theme::BG);
        }
    }
    ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
    resp
}

fn req(op: &str) -> FaceReq {
    FaceReq { op: op.into(), ..default() }
}

/// One number of the mapping: dragging it is one undo step.
fn num(ui: &mut egui::Ui, f: &mut FaceUi, w: f32, prefix: &str, mark: &str, val: f64, speed: f64, suffix: &str) -> Option<(f64, Option<u64>)> {
    let mut x = val;
    let resp = ui.add_sized([w, 24.0], egui::DragValue::new(&mut x).update_while_editing(false).speed(speed).max_decimals(3).prefix(prefix).suffix(suffix));
    theme::mark(ui.ctx(), format!("face:{mark}"), resp.rect);
    if resp.drag_started() {
        f.stroke += 1;
        f.dragging = Some(f.stroke);
    }
    let stroke = if resp.dragged() || resp.drag_stopped() { f.dragging } else { None };
    if resp.drag_stopped() {
        f.dragging = None;
    }
    (resp.changed() && (x - val).abs() > 1e-9).then_some((x, stroke))
}

/// Buttons that each do one thing to the faces, laid as an even grid of cells.
fn deeds(ui: &mut egui::Ui, id: &str, items: Vec<(String, String, &str, FaceReq)>, out: &mut Vec<FaceReq>) {
    deeds_lit(ui, id, items, &|_| false, out);
}

/// `deeds` with the cells for which `lit` holds drawn as switched on.
fn deeds_lit(ui: &mut egui::Ui, id: &str, items: Vec<(String, String, &str, FaceReq)>, lit: &dyn Fn(usize) -> bool, out: &mut Vec<FaceReq>) {
    let cells: Vec<prop::Cell> = items.iter().map(|(t, m, tip, _)| prop::Cell::new(t.clone(), m.clone()).tip(*tip)).collect();
    if let Some(k) = prop::grid(ui, id, &cells, lit) {
        out.push(items[k].3.clone());
    }
}

/// The right panel while the face tool is on.
pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut Actions, v: &FaceView, f: &mut FaceUi, vfs: &Arc<Vfs>) {
    prop::frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        card_rows(ui, set, actions, v, f, vfs);
    });
}

fn card_rows(ui: &mut egui::Ui, set: &IconSet, actions: &mut Actions, v: &FaceView, f: &mut FaceUi, vfs: &Arc<Vfs>) {
    prop::title(ui, "Грани и материал");
    if v.count == 0 {
        prop::note(ui, "Нажмите {mouse:left} по грани постройки или стены. Shift + {mouse:left} — добавить ещё, Alt + {mouse:left} — взять вид этой грани.");
        if v.brushes > 0 {
            prop::note(ui, format!("Пока грани не выбраны, материал и кнопки ниже меняют все стороны выбранных блоков ({}).", v.brushes));
        }
    } else {
        prop::note(ui, format!("Выбрано граней: {}", v.count));
    }
    prop::section(ui, "Материал");
    prop::row(ui, "Картинка", "", |ui| {
        ui.horizontal(|ui| {
            let tex = v.material.as_ref().and_then(|m| f.thumb(ui.ctx(), vfs, m));
            let r = swatch(ui, tex, 56.0).on_hover_text("Выбрать материал");
            theme::mark(ui.ctx(), "face:swatch", r.rect);
            if r.clicked() {
                f.browser = true;
            }
            ui.vertical(|ui| {
                let name = match (&v.material, v.count) {
                    (_, 0) if v.brushes == 0 => "—".to_string(),
                    (Some(m), _) => m.rsplit('/').next().unwrap_or(m).to_string(),
                    (None, _) => "разные материалы".into(),
                };
                let l = ui.add(egui::Label::new(egui::RichText::new(name).size(13.0)).truncate());
                if let Some(m) = &v.material {
                    l.on_hover_text(m.as_str());
                    ui.label(theme::faint(format!("{}×{} точек", v.size.0, v.size.1)));
                }
            });
        });
    });
    prop::bare(ui, |ui| {
        ui.horizontal(|ui| {
            let b = ui.button("Сменить…").on_hover_text("Каталог материалов");
            theme::mark(ui.ctx(), "face:browse", b.rect);
            if b.clicked() {
                f.browser = true;
            }
            let e = ui.selectable_label(v.eyedrop, "Пипетка").on_hover_text(crate::cmds::fill("Следующее нажатие {mouse:left} по грани берёт её материал, масштаб и поворот (то же — Alt + {mouse:left})"));
            theme::mark(ui.ctx(), "face:eyedrop", e.rect);
            if e.clicked() {
                actions.push(Action::Face(FaceReq { op: "eyedrop".into(), on: Some(!v.eyedrop), ..default() }));
            }
        });
        ui.add_space(4.0);
        let b = ui
            .button("Окно-картинка")
            .on_hover_text(crate::cmds::fill("Окно, нарисованное на стене, без проёма: в игре дом не рисует комнату за ним, это быстро. Потом нажмите {mouse:left} по стене, куда его поставить."));
        theme::mark(ui.ctx(), "face:window", b.rect);
        if b.clicked() {
            if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "assets", "op": "windows", "take": true})) {
                actions.push(a);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        let on = v.paint.is_some();
        let b = theme::chip(ui, set, Some(Icon::ToolFaces), "Кисть", None, on).on_hover_text(crate::cmds::fill("Красить по граням: каждое нажатие {mouse:left} по грани или {mouse:drag} по граням кладёт материал кисти. Alt + {mouse:left} берёт материал с грани в кисть. {key:edit.undo} отменяет весь мазок. Esc — выключить"));
        theme::mark(ui.ctx(), "face:paint", b.rect);
        if b.clicked() {
            let mine = crate::content::library::mine_catalog();
            let has_recent = f.recent.iter().any(|n| {
                let r = format!("materials/{n}.vmt");
                vfs.exists(&r) && !is_archived_mine(vfs, &mine, n)
            });
            if !on && v.material.is_none() && !has_recent {
                // nothing to paint with yet: the catalogue first, its tile loads the brush
                f.browser = true;
                f.paint_pick = true;
            } else {
                actions.push(Action::Face(FaceReq { op: "paint_mode".into(), on: Some(!on), ..default() }));
            }
        }
        if let (Some(m), Some(count)) = (&v.material, (v.count > 0).then_some(())) {
            let _ = count;
            let b = theme::chip(ui, set, Some(Icon::ReplaceMat), "Заменить везде на карте…", None, f.replace_from.is_some()).on_hover_text("Этот материал на всех гранях карты сменится на тот, что вы выберете; сначала покажется, сколько граней");
            theme::mark(ui.ctx(), "face:replace", b.rect);
            if b.clicked() {
                f.replace_to = None;
                f.replace_pick = true;
                f.browser = true;
                actions.push(Action::Face(FaceReq { op: "replace_from".into(), material: Some(m.clone()), ..default() }));
            }
        }
    });
    if let Some(m) = &v.paint {
        let r = ui.label(egui::RichText::new(format!("Кисть: {} — {}", m.rsplit('/').next().unwrap_or(m), crate::cmds::fill("{mouse:left} или {mouse:drag} по граням — красить. Esc — выключить"))).color(theme::ACCENT));
        theme::mark(ui.ctx(), "face:paint_note", r.rect);
    }
    if let (Some((from, n)), Some(to)) = (&v.replace, f.replace_to.clone()) {
        let short = |m: &str| m.rsplit('/').next().unwrap_or(m).to_string();
        let r = ui.label(egui::RichText::new(format!("«{}» на {} гранях карты станет «{}».", short(from), n, short(&to))).color(theme::ACCENT));
        theme::mark(ui.ctx(), "face:replace_note", r.rect);
        ui.horizontal(|ui| {
            let b = ui.button(format!("Заменить ({n})"));
            theme::mark(ui.ctx(), "face:replace_go", b.rect);
            if b.clicked() {
                actions.push(Action::Face(FaceReq { op: "replace_all".into(), from_mat: Some(from.clone()), material: Some(to.clone()), ..default() }));
                f.replace_to = None;
            }
            let b = ui.button("Отмена");
            theme::mark(ui.ctx(), "face:replace_cancel", b.rect);
            if b.clicked() {
                f.replace_to = None;
                actions.push(Action::Face(FaceReq { op: "replace_from".into(), ..default() }));
            }
        });
    } else if v.replace.is_some() && !f.browser && !f.replace_pick {
        // the catalogue was closed without a choice
        actions.push(Action::Face(FaceReq { op: "replace_from".into(), ..default() }));
    }
    crate::disp_make::card(ui, actions);
    crate::wallpaint::card(ui, actions);
    if v.map.is_none() && v.brushes == 0 {
        return;
    }
    crate::ui::tone::section(ui, actions, v, vfs);
    let mut out: Vec<FaceReq> = Vec::new();
    prop::section(ui, "Уложить");
    let s = |t: &str| t.to_string();
    deeds_lit(
        ui,
        "face_lay",
        vec![
            (s("По размеру"), s("face:По размеру"), "Текстура ровно один раз на грань", req("fit")),
            (s("По миру"), s("face:По миру"), "Оси текстуры по осям мира, как у соседних стен", FaceReq { mode: Some("world".into()), ..req("align") }),
            (s("По грани"), s("face:По грани"), "Оси в плоскости грани — для скатов и наклонных стен", FaceReq { mode: Some("face".into()), ..req("align") }),
            (
                s("Синхронизировать"),
                s("face:Синхронизировать"),
                "Рисунок на выбранных блоках ложится как на одном куске: без разрывов на стыках и углах. Пока включено, поворот, сдвиг и масштаб одной грани сразу переходят на все выбранные блоки",
                FaceReq { on: Some(!v.wrap), ..req("wrap") },
            ),
            (s("Сброс"), s("face:Сброс"), "По миру, масштаб 0.25, без сдвига и поворота", req("reset")),
        ],
        &|k| k == 3 && v.wrap,
        &mut out,
    );
    prop::row(ui, "К краю", "Прижать текстуру к краю грани", |ui| {
        let items = [("←", Some("left"), None), ("→", Some("right"), None), ("↑", None, Some("top")), ("↓", None, Some("bottom")), ("центр", Some("center"), Some("center"))]
            .into_iter()
            .map(|(label, h, vv)| (s(label), format!("face:just_{label}"), "Прижать текстуру к краю грани", FaceReq { op: "justify".into(), h: h.map(Into::into), v: vv.map(Into::into), ..default() }))
            .collect();
        deeds(ui, "face_just", items, &mut out);
    });
    // the same without numbers: a step is an eighth of the texture, so a pattern lines up again after eight
    prop::row(ui, "Сдвинуть", "На 1/8 текстуры", |ui| {
        deeds(
            ui,
            "face_nudge",
            vec![
                (s("Левее"), s("face:nudge_l"), "Сдвинуть на 1/8 текстуры", FaceReq { frac: Some([0.125, 0.0]), ..req("nudge") }),
                (s("Правее"), s("face:nudge_r"), "Сдвинуть на 1/8 текстуры", FaceReq { frac: Some([-0.125, 0.0]), ..req("nudge") }),
                (s("Выше"), s("face:nudge_u"), "Сдвинуть на 1/8 текстуры", FaceReq { frac: Some([0.0, 0.125]), ..req("nudge") }),
                (s("Ниже"), s("face:nudge_d"), "Сдвинуть на 1/8 текстуры", FaceReq { frac: Some([0.0, -0.125]), ..req("nudge") }),
            ],
            &mut out,
        );
    });
    prop::row(ui, "Повернуть", "", |ui| {
        deeds(
            ui,
            "face_turn",
            vec![
                (s("⟲ 90°"), s("face:rot_l90"), "Повернуть на четверть оборота", FaceReq { rot: Some(90.0), ..req("nudge") }),
                (s("⟳ 90°"), s("face:rot_r90"), "Повернуть на четверть оборота", FaceReq { rot: Some(-90.0), ..req("nudge") }),
            ],
            &mut out,
        );
    });
    prop::row(ui, "Рисунок", "", |ui| {
        deeds(
            ui,
            "face_grow",
            vec![
                (s("Крупнее"), s("face:grow"), "Рисунок вдвое крупнее", FaceReq { grow: Some(2.0), ..req("nudge") }),
                (s("Мельче"), s("face:shrink"), "Рисунок вдвое мельче", FaceReq { grow: Some(0.5), ..req("nudge") }),
            ],
            &mut out,
        );
    });
    if let Some(m) = v.map.clone() {
        prop::section(ui, "Точно, числами");
        let half = |ui: &egui::Ui| ((ui.available_width() - 4.0) / 2.0).min(prop::FIELD_W);
        prop::row(ui, "Сдвиг", "Сдвиг текстуры поперёк (U) и вдоль (V), в точках текстуры", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = half(ui);
                if let Some((x, s)) = num(ui, f, w, "U ", "shift_u", m.shift[0], 1.0, "") {
                    out.push(FaceReq { op: "set".into(), shift_u: Some(x), stroke: s, ..default() });
                }
                if let Some((x, s)) = num(ui, f, w, "V ", "shift_v", m.shift[1], 1.0, "") {
                    out.push(FaceReq { op: "set".into(), shift_v: Some(x), stroke: s, ..default() });
                }
            });
        });
        prop::row(ui, "Масштаб", "Меньше — рисунок мельче", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = half(ui);
                if let Some((x, s)) = num(ui, f, w, "U ", "scale_u", m.scale[0], 0.005, "") {
                    out.push(FaceReq { op: "set".into(), scale_u: Some(x), stroke: s, ..default() });
                }
                if let Some((x, s)) = num(ui, f, w, "V ", "scale_v", m.scale[1], 0.005, "") {
                    out.push(FaceReq { op: "set".into(), scale_v: Some(x), stroke: s, ..default() });
                }
            });
        });
        prop::row(ui, "Поворот", "", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let w = half(ui);
                if let Some((x, s)) = num(ui, f, w, "", "rot", m.rot, 0.5, "°") {
                    out.push(FaceReq { op: "set".into(), rot: Some(x), stroke: s, ..default() });
                }
                for (t, d) in [("−15°", -15.0), ("+15°", 15.0)] {
                    let b = ui.add_sized([((w - 4.0) / 2.0).max(30.0), 24.0], egui::Button::new(t));
                    theme::mark(ui.ctx(), format!("face:rot{t}"), b.rect);
                    if b.clicked() {
                        out.push(FaceReq { op: "nudge".into(), rot: Some(d), ..default() });
                    }
                }
            });
        });
    }
    for r in out {
        actions.push(Action::Face(r));
    }
}

fn is_archived_mine(vfs: &Vfs, mine: &crate::content::library::MineCatalog, name: &str) -> bool {
    mine.on
        && mine.archived.contains(name)
        && vfs.library_pack(&format!("materials/{name}.vmt")).as_ref().map(|(id, _)| id.as_str()) == Some(crate::content::library::MINE)
}

fn tile_action(
    name: &str,
    vfs: &Vfs,
    bare: bool,
    viewer: bool,
    mine: &crate::content::library::MineCatalog,
    proj: &crate::content::ProjectMaterials,
) -> Option<TileAction> {
    if bare || viewer {
        return None;
    }
    let r_vmt = format!("materials/{name}.vmt");
    if vfs.library_pack(&r_vmt).as_ref().map(|(id, _)| id.as_str()) == Some(crate::content::library::MINE) {
        if mine.on && mine.authored.contains(name) {
            return Some(if mine.archived.contains(name) { TileAction::RestoreMine } else { TileAction::ArchiveMine });
        }
        return None;
    }
    if vfs.is_project(&r_vmt) && proj.root.is_some() {
        if let Some((rel, used)) = proj.by_name.get(name) {
            if *rel == r_vmt {
                return Some(TileAction::RemoveProject { rel: rel.clone(), used: *used });
            }
        }
    }
    None
}

fn pending_valid(
    pending: &PendingMatAction,
    f: &FaceUi,
    v: &FaceView,
    vfs: &Vfs,
    viewer: bool,
    mine: &crate::content::library::MineCatalog,
    proj: &crate::content::ProjectMaterials,
) -> bool {
    if !f.browser || f.bare || viewer {
        return false;
    }
    let cur_vfs = vfs as *const Vfs as usize;
    let cur_ctx = PickContext::now(f, v);
    match pending {
        PendingMatAction::ArchiveMine { material, vfs_ptr, pick_ctx, .. } => {
            *vfs_ptr == cur_vfs
                && *pick_ctx == cur_ctx
                && tile_action(material, vfs, f.bare, viewer, mine, proj) == Some(TileAction::ArchiveMine)
        }
        PendingMatAction::RemoveProject { material, rel, root, vfs_ptr, pick_ctx, .. } => {
            *vfs_ptr == cur_vfs
                && *pick_ctx == cur_ctx
                && proj.root.as_deref().is_some_and(|r| crate::content::same_path(r, root))
                && matches!(tile_action(material, vfs, f.bare, viewer, mine, proj), Some(TileAction::RemoveProject { rel: cur_rel, used: 0 }) if cur_rel == *rel)
        }
        PendingMatAction::DeleteMine { material, vfs_ptr, pick_ctx, .. } => {
            *vfs_ptr == cur_vfs
                && *pick_ctx == cur_ctx
                && matches!(tile_action(material, vfs, f.bare, viewer, mine, proj), Some(TileAction::ArchiveMine | TileAction::RestoreMine))
        }
    }
}

fn archived_badge(p: &egui::Painter, r: egui::Rect) {
    p.rect_filled(r, 3.0, egui::Color32::from_black_alpha(135));
    let g = p.layout_no_wrap("убран".into(), egui::FontId::proportional(10.5), theme::TEXT);
    let rr = egui::Rect::from_min_size(r.left_top() + egui::vec2(3.0, 3.0), g.size() + egui::vec2(8.0, 2.0));
    p.rect_filled(rr, 3.0, theme::SURFACE);
    p.rect_stroke(rr, 3.0, egui::Stroke::new(1.0, theme::WARN), egui::StrokeKind::Inside);
    p.galley(rr.min + egui::vec2(4.0, 1.0), g, theme::TEXT);
}

/// Which materials mean each word of the query, worked out once per query.
fn meant_materials(f: &mut FaceUi, vfs: &Vfs) {
    let q = f.query.trim().to_lowercase();
    let n = f.list(vfs).len();
    if f.meant.as_ref().is_none_or(|(k, _)| k.0 != q || k.1 != n) {
        let d = crate::findwords::dict();
        let query = crate::findwords::Query::new(&q, d);
        let alts: Vec<_> = query.words.iter().map(|w| w.alternatives(d)).collect();
        let mut m = HashMap::new();
        if query.words.iter().any(|w| w.has_meaning()) {
            for name in &f.all {
                let title = f.titles.get(name).map(String::as_str).unwrap_or_default();
                let mut bits = 0u64;
                for (k, (w, a)) in query.words.iter().zip(&alts).enumerate().take(64) {
                    if w.has_meaning() && (w.in_text(d, a, name) || (!title.is_empty() && w.in_text(d, a, title))) {
                        bits |= 1 << k;
                    }
                }
                if bits != 0 {
                    m.insert(name.clone(), bits);
                }
            }
        }
        f.meant = Some(((q, n), m));
    }
}

/// «Порядок» of the material window; the code is what the settings file keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MatOrder {
    #[default]
    Usual,
    Newest,
    Name,
    Recent,
}

impl MatOrder {
    pub const ALL: [MatOrder; 4] = [MatOrder::Usual, MatOrder::Newest, MatOrder::Name, MatOrder::Recent];

    pub fn code(self) -> &'static str {
        match self {
            MatOrder::Usual => "",
            MatOrder::Newest => "new",
            MatOrder::Name => "name",
            MatOrder::Recent => "recent",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|o| o.code() == s).unwrap_or_default()
    }

    fn label(self) -> &'static str {
        match self {
            MatOrder::Usual => "Обычный",
            MatOrder::Newest => "Новые сначала",
            MatOrder::Name => "По названию",
            MatOrder::Recent => "Недавно выбранные",
        }
    }
}

/// «Показывать» of the material window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MatShow {
    #[default]
    All,
    Mine,
    Map,
    Pbr,
}

impl MatShow {
    pub const ALL: [MatShow; 4] = [MatShow::All, MatShow::Mine, MatShow::Map, MatShow::Pbr];

    pub fn code(self) -> &'static str {
        match self {
            MatShow::All => "",
            MatShow::Mine => "mine",
            MatShow::Map => "map",
            MatShow::Pbr => "pbr",
        }
    }

    pub fn parse(s: &str) -> Self {
        Self::ALL.into_iter().find(|o| o.code() == s).unwrap_or_default()
    }

    fn label(self) -> &'static str {
        match self {
            MatShow::All => "Все",
            MatShow::Mine => "Мои",
            MatShow::Map => "На этой карте",
            MatShow::Pbr => "Со светом и рельефом",
        }
    }
}

/// Reads «Порядок» and «Показывать» from the settings once, then writes each change back, so every place the
/// material window opens from shows the same order and the choice outlives the session.
fn keep_choice(mut f: ResMut<FaceUi>, set: Option<ResMut<crate::settings::Settings>>, mut read: Local<bool>) {
    let Some(mut set) = set else { return };
    if !*read {
        *read = true;
        f.order = MatOrder::parse(&set.mat_order);
        f.show = MatShow::parse(&set.mat_show);
        return;
    }
    if set.mat_order != f.order.code() {
        set.mat_order = f.order.code().into();
    }
    if set.mat_show != f.show.code() {
        set.mat_show = f.show.code().into();
    }
}

/// Recent picks kept for «Недавно выбранные»; the usual order puts only the first few at the top.
const RECENT_KEEP: usize = 60;
const RECENT_LEAD: usize = 12;

/// Sort key for «По названию»: case folded, ё with е, runs of digits compared as numbers («2» before «10»).
/// Latin letters come before Cyrillic, each in alphabet order, as their code points already are.
fn name_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut digits = String::new();
    let flush = |digits: &mut String, out: &mut String| {
        if !digits.is_empty() {
            let d = digits.trim_start_matches('0');
            out.push_str(&format!("{:0>12}", if d.is_empty() { "0" } else { d }));
            digits.clear();
        }
    };
    for c in s.trim().chars().flat_map(char::to_lowercase) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        flush(&mut digits, &mut out);
        out.push(if c == 'ё' { 'е' } else { c });
    }
    flush(&mut digits, &mut out);
    out
}

/// Puts the browser's tiles in `order`. `list` comes in the usual order, which stays among equals.
/// `title` is the name shown on a tile, `added` when an own material was added (stock ones have none),
/// `recent` the picks, newest first.
fn order_tiles(list: &mut [String], order: MatOrder, title: impl Fn(&str) -> String, added: impl Fn(&str) -> Option<u64>, recent: &[String]) {
    match order {
        MatOrder::Usual => {}
        MatOrder::Newest => list.sort_by_cached_key(|n| added(n).map_or((1, 0), |t| (0, u64::MAX - t))),
        MatOrder::Name => list.sort_by_cached_key(|n| (name_key(&title(n)), n.clone())),
        MatOrder::Recent => list.sort_by_cached_key(|n| recent.iter().position(|r| r == n).unwrap_or(usize::MAX)),
    }
}

/// What the browser's list depends on besides the content index itself (its revision is in `rev`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ListKey {
    query: String,
    pack: String,
    order: MatOrder,
    show: MatShow,
    for_model: bool,
    show_archived: bool,
    rev: u64,
    mine_rev: u64,
    /// Recent picks and the map's own materials, hashed: they head the list.
    heads: u64,
}

impl ListKey {
    fn now(f: &FaceUi, v: &FaceView, mine: &crate::content::library::MineCatalog, show_archived: bool) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        f.recent.hash(&mut h);
        v.map_mats.hash(&mut h);
        mine.archived.hash(&mut h);
        mine.on.hash(&mut h);
        ListKey {
            query: f.query.clone(),
            pack: f.pack.clone(),
            order: f.order,
            show: f.show,
            for_model: f.for_model,
            show_archived,
            rev: f.own_rev,
            mine_rev: mine.rev,
            heads: h.finish(),
        }
    }
}

/// The browser's tiles in order: own materials, recent picks and the map's, then the rest.
#[derive(Debug, Default)]
struct BrowserList {
    list: Vec<String>,
    own: HashSet<String>,
    /// How many of the tiles are own materials.
    n_own: usize,
}

/// [`build_browser_list`] once per change of what it depends on.
fn collect_browser_list(
    f: &mut FaceUi,
    v: &FaceView,
    vfs: &Vfs,
    mine: &crate::content::library::MineCatalog,
    show_archived: bool,
) -> Arc<BrowserList> {
    // brings `own_rev` up to date before the key is taken
    f.list(vfs);
    let key = ListKey::now(f, v, mine, show_archived);
    if let Some((k, l)) = &f.listed {
        if *k == key {
            return l.clone();
        }
    }
    let l = Arc::new(build_browser_list(f, v, vfs, mine, show_archived));
    f.shown_total = l.list.len();
    f.shown = l.list.iter().take(64).cloned().collect();
    f.listed = Some((key, l.clone()));
    l
}

fn build_browser_list(
    f: &mut FaceUi,
    v: &FaceView,
    vfs: &Vfs,
    mine: &crate::content::library::MineCatalog,
    show_archived: bool,
) -> BrowserList {
    let words: Vec<String> = f.query.to_lowercase().split_whitespace().map(str::to_string).collect();
    meant_materials(f, vfs);
    let f = &*f;
    let none = HashMap::new();
    let meant = f.meant.as_ref().map_or(&none, |(_, m)| m);
    let pack = f.pack.as_str();
    let from = |r: &str| -> bool {
        match pack {
            "" => true,
            "game" => !vfs.is_project(r) && !vfs.is_library(r),
            "project" => vfs.is_project(r),
            id => vfs.library_pack(r).is_some_and(|(p, _)| p == id),
        }
    };
    let for_model = f.for_model;
    let is_own = |n: &str| {
        let r = format!("materials/{n}.vmt");
        vfs.is_project(&r) || vfs.is_library(&r)
    };
    let on_map: HashSet<String> = v.map_mats.iter().map(|m| crate::vfs::normalize(m)).collect();
    let shows = |n: &str| match f.show {
        MatShow::All => true,
        MatShow::Mine => is_own(n),
        MatShow::Map => on_map.contains(&crate::vfs::normalize(n)),
        // an imported texture with light-and-relief maps carries them in its `<name>_pbr` companion
        MatShow::Pbr => vfs.exists(&format!("materials/{n}_pbr.vmt")),
    };
    let hit = |n: &str| {
        let r = format!("materials/{n}.vmt");
        shows(n)
            && vfs.exists(&r)
            && !f.auto_blends.contains(&crate::vfs::normalize(n))
            && !crate::tone::is_variant(n)
            && (show_archived || !is_archived_mine(vfs, mine, n))
            && (for_model || !n.starts_with("models/"))
            && words.iter().enumerate().all(|(k, w)| {
                n.contains(w.as_str())
                    || f.title(n).or_else(|| f.title(&n.to_ascii_lowercase())).is_some_and(|t| t.to_lowercase().contains(w.as_str()))
                    || meant.get(n).is_some_and(|m| m & (1 << k.min(63)) != 0)
            })
            && from(&r)
    };
    let mut own: Vec<&String> = f.all.iter().filter(|n| is_own(n)).collect();
    if show_archived {
        // Put archived personal materials first so toggling «Показать убранные» reveals them immediately.
        own.sort_by_key(|n| !is_archived_mine(vfs, mine, n));
    }
    let mut list: Vec<String> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut n_own = 0;
    let recent = &f.recent[..f.recent.len().min(if f.order == MatOrder::Recent { RECENT_KEEP } else { RECENT_LEAD })];
    for (k, n) in own.iter().copied().chain(recent.iter()).chain(v.map_mats.iter()).enumerate() {
        let hits = hit(n);
        if k < own.len() && hits {
            n_own += 1;
        }
        if hits && seen.insert(n.as_str()) {
            list.push(n.clone());
        }
    }
    if f.show != MatShow::Map {
        let rest: Vec<String> = f.all.iter().filter(|n| !seen.contains(n.as_str()) && hit(n)).take(4000).cloned().collect();
        list.extend(rest);
    }
    if f.order != MatOrder::Usual {
        let own_set: HashSet<&str> = own.iter().map(|n| n.as_str()).collect();
        let added = |n: &str| -> Option<u64> {
            own_set.contains(n).then(|| {
                vfs.own_file(&format!("materials/{n}.vmt"))
                    .and_then(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok())
                    .map_or(0, crate::app::time::unix)
            })
        };
        let title = |n: &str| f.title(n).or_else(|| f.title(&n.to_ascii_lowercase())).map(str::to_string).unwrap_or_else(|| n.rsplit('/').next().unwrap_or(n).to_string());
        order_tiles(&mut list, f.order, title, added, &f.recent);
    }
    BrowserList { own: own.into_iter().cloned().collect(), list, n_own }
}

/// The material browser window: this map's materials first, then everything the game has.
pub fn browser(
    ctx: &egui::Context,
    v: &FaceView,
    f: &mut FaceUi,
    actions: &mut Actions,
    vfs: &Arc<Vfs>,
    viewer: bool,
    project_root: Option<&Path>,
) {
    if !f.browser {
        f.shown.clear();
        f.shown_total = 0;
        f.listed = None;
        f.pending_action = None;
        return;
    }
    if !f.bare {
        crate::content::watch();
    }
    f.sync_vfs(vfs);
    let mine = if f.bare {
        Arc::new(crate::content::library::MineCatalog::default())
    } else {
        crate::content::library::mine_catalog()
    };
    let proj = if f.bare || viewer {
        crate::content::ProjectMaterials::default()
    } else {
        crate::content::project_materials_snapshot(vfs, project_root)
    };
    if !f.bare {
        f.recent.retain(|n| vfs.exists(&format!("materials/{n}.vmt")) && !is_archived_mine(vfs, &mine, n));
        if f.picked.as_deref().is_some_and(|m| !vfs.exists(&format!("materials/{m}.vmt")) || is_archived_mine(vfs, &mine, m)) {
            f.picked = None;
        }
        if f.replace_to.as_deref().is_some_and(|m| !vfs.exists(&format!("materials/{m}.vmt")) || is_archived_mine(vfs, &mine, m)) {
            f.replace_to = None;
        }
    }
    if viewer || f.bare || mine.archived.is_empty() {
        f.show_archived = false;
    }
    let mut open = true;
    let mut pick: Option<String> = None;
    egui::Window::new("Материалы").constrain_to(crate::ui::theme::work_rect()).open(&mut open).default_size(crate::ui::theme::fit_size([620.0, 560.0])).collapsible(false).show(ctx, |ui| {
        pick = browser_body_with(ui, v, f, actions, vfs, viewer, &mine, &proj);
    });
    if let Some(n) = pick {
        f.pending_action = None;
        if f.replace_pick {
            f.remember(&n);
            f.replace_to = Some(n);
            f.replace_pick = false;
            f.browser = false;
        } else if f.target {
            f.remember(&n);
            f.picked = Some(n);
            f.target = false;
            f.for_model = false;
            f.browser = false;
        } else if v.paint.is_some() || f.paint_pick {
            f.paint_pick = false;
            f.browser = false;
            actions.push(Action::Face(FaceReq { op: "paint_mode".into(), on: Some(true), material: Some(n), ..default() }));
        } else {
            actions.push(Action::Face(FaceReq { op: "material".into(), material: Some(n), ..default() }));
        }
    }
    if !open {
        f.close_browser();
    }
    confirm_mat_action(ctx, v, f, actions, vfs, viewer, &mine, &proj);
}

fn confirm_mat_action(
    ctx: &egui::Context,
    v: &FaceView,
    f: &mut FaceUi,
    actions: &mut Actions,
    vfs: &Arc<Vfs>,
    viewer: bool,
    mine: &crate::content::library::MineCatalog,
    proj: &crate::content::ProjectMaterials,
) {
    let Some(pending) = f.pending_action.clone() else { return };
    if !pending_valid(&pending, f, v, vfs, viewer, mine, proj) {
        f.pending_action = None;
        return;
    }
    let mut done = false;
    egui::Modal::new(egui::Id::new("confirm_mat_action")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        match &pending {
            PendingMatAction::ArchiveMine { material, title, .. } => {
                ui.label(egui::RichText::new("Убрать материал из каталога?").strong().size(16.0));
                ui.add_space(4.0);
                let shown = if title.eq_ignore_ascii_case(material) {
                    format!("«{material}»")
                } else {
                    format!("«{title}» ({material})")
                };
                ui.label(shown);
                ui.label(theme::dim("На картах, где материал уже использован, ничего не изменится. Файлы останутся на диске, а материал можно вернуть через «Показать убранные»."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let yes = ui.button("Убрать из каталога");
                    theme::mark(ui.ctx(), "mat:archive:yes", yes.rect);
                    if yes.clicked() {
                        if pending_valid(&pending, f, v, vfs, viewer, mine, proj) {
                            actions.push(Action::Assets(crate::content::AssetsReq::ArchiveMine {
                                material: material.clone(),
                                archived: true,
                            }));
                        }
                        done = true;
                    }
                    let no = ui.button("Отмена");
                    theme::mark(ui.ctx(), "mat:archive:no", no.rect);
                    if no.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = true;
                    }
                });
            }
            PendingMatAction::RemoveProject { material, rel, title, root, .. } => {
                ui.label(egui::RichText::new("Удалить материал?").strong().size(16.0));
                ui.add_space(4.0);
                let shown = if title.eq_ignore_ascii_case(material) {
                    format!("«{material}»")
                } else {
                    format!("«{title}» ({material})")
                };
                ui.label(shown);
                ui.label(theme::dim("Материал и его неиспользуемые файлы будут удалены из папки ресурсов проекта."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let yes = ui.button(egui::RichText::new("Удалить материал").color(theme::ERROR));
                    theme::mark(ui.ctx(), "mat:remove:yes", yes.rect);
                    if yes.clicked() {
                        if pending_valid(&pending, f, v, vfs, viewer, mine, proj) {
                            actions.push(Action::Assets(crate::content::AssetsReq::Remove {
                                rel: rel.clone(),
                                root: Some(root.clone()),
                            }));
                        }
                        done = true;
                    }
                    let no = ui.button("Отмена");
                    theme::mark(ui.ctx(), "mat:remove:no", no.rect);
                    if no.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = true;
                    }
                });
            }
            PendingMatAction::DeleteMine { material, title, .. } => {
                ui.label(egui::RichText::new("Удалить текстуру совсем?").strong().size(16.0));
                ui.add_space(4.0);
                let shown = if title.eq_ignore_ascii_case(material) {
                    format!("«{material}»")
                } else {
                    format!("«{title}» ({material})")
                };
                ui.label(shown);
                ui.add(egui::Label::new(theme::dim(crate::content::DELETE_MINE_WARNING)).wrap());
                if let Some(n) = crate::content::things_with(material).filter(|n| *n > 0) {
                    let w = ui.label(egui::RichText::new(format!("Она лежит на открытой карте — мест: {}. Они сразу станут шахматкой.", n)).color(theme::WARN));
                    theme::mark(ui.ctx(), "mat:delete:used", w.rect);
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let yes = ui.button(egui::RichText::new("Удалить совсем").color(theme::ERROR));
                    theme::mark(ui.ctx(), "mat:delete:yes", yes.rect);
                    if yes.clicked() {
                        if pending_valid(&pending, f, v, vfs, viewer, mine, proj) {
                            actions.push(Action::Assets(crate::content::AssetsReq::DeleteMine { material: material.clone() }));
                        }
                        done = true;
                    }
                    let no = ui.button("Отмена");
                    theme::mark(ui.ctx(), "mat:delete:no", no.rect);
                    if no.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = true;
                    }
                });
            }
        }
    });
    if done {
        f.pending_action = None;
    }
}

/// What the material window holds: search, sources, the grid of pictures. Returns the material clicked. With
/// `f.bare` there is no map and no project yet (the «Новая карта» card): nothing of a map or of importing.
pub fn browser_body(ui: &mut egui::Ui, v: &FaceView, f: &mut FaceUi, actions: &mut Actions, vfs: &Arc<Vfs>) -> Option<String> {
    let mine = Arc::new(crate::content::library::MineCatalog::default());
    let proj = crate::content::ProjectMaterials::default();
    browser_body_with(ui, v, f, actions, vfs, false, &mine, &proj)
}

fn browser_body_with(
    ui: &mut egui::Ui,
    v: &FaceView,
    f: &mut FaceUi,
    actions: &mut Actions,
    vfs: &Arc<Vfs>,
    viewer: bool,
    mine: &crate::content::library::MineCatalog,
    proj: &crate::content::ProjectMaterials,
) -> Option<String> {
    let mut pick: Option<String> = None;
    let show_archived_btn = !f.bare && !viewer && (!mine.archived.is_empty() || f.show_archived);
    let gap = 6.0;
    ui.spacing_mut().item_spacing.x = gap;
    ui.horizontal(|ui| {
        let combos = if f.bare { 0.0 } else { 2.0 * 150.0 + 2.0 * gap };
        let archived_w = if show_archived_btn { 150.0 + gap } else { 0.0 };
        let search_w = (ui.available_width() - combos - archived_w).clamp(160.0, 360.0);
        let r = ui.add(egui::TextEdit::singleline(&mut f.query).hint_text("Поиск: кирпич, wood, stone…").desired_width(search_w));
        theme::mark(ui.ctx(), "mat:search", r.rect);
        if f.bare {
            return;
        }
        let c = egui::ComboBox::from_id_salt("mat_order").selected_text(format!("Порядок: {}", f.order.label())).width(150.0).show_ui(ui, |ui| {
            for o in MatOrder::ALL {
                let r = ui.selectable_label(f.order == o, o.label());
                theme::mark(ui.ctx(), format!("matwin:order:{}", o.code()), r.rect);
                if r.clicked() {
                    f.order = o;
                }
            }
        });
        theme::mark(ui.ctx(), "matwin:order", c.response.rect);
        let c = egui::ComboBox::from_id_salt("mat_show").selected_text(f.show.label()).width(150.0).show_ui(ui, |ui| {
            for s in MatShow::ALL {
                let r = ui.selectable_label(f.show == s, s.label());
                theme::mark(ui.ctx(), format!("matwin:show:{}", s.code()), r.rect);
                if r.clicked() {
                    f.show = s;
                }
            }
        });
        theme::mark(ui.ctx(), "matwin:show", c.response.rect);
        if show_archived_btn {
            let a = ui
                .selectable_label(f.show_archived, format!("Показать убранные ({})", mine.archived.len()))
                .on_hover_text("Показать скрытые материалы из «Моих текстур», чтобы вернуть их в каталог");
            theme::mark(ui.ctx(), "mat:show_archived", a.rect);
            if a.clicked() {
                f.show_archived = !f.show_archived;
                if f.show_archived {
                    if f.show == MatShow::Map {
                        f.show = MatShow::All;
                    }
                    if !f.pack.is_empty() && f.pack != crate::content::library::MINE {
                        f.pack.clear();
                    }
                }
            }
        }
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        let lib_rev = crate::content::library::rev();
        if f.packs_seen.as_ref().is_none_or(|(r, _)| *r != lib_rev) {
            f.packs_seen = Some((lib_rev, crate::content::library::packs().into_iter().map(|p| (p.id, p.m.name, p.m.on)).collect()));
        }
        let packs = f.packs_seen.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
        // a pack switched off or removed since it was chosen: back to all of them, as the label already says
        if !matches!(f.pack.as_str(), "" | "game" | "project") && !packs.iter().any(|p| p.0 == f.pack && p.2) {
            f.pack.clear();
        }
        if f.bare && f.pack == "project" {
            f.pack.clear();
        }
        let label = |code: &str| match code {
            "" => "Все наборы".to_string(),
            "game" => "Игра".to_string(),
            "project" => "Свои ресурсы проекта".to_string(),
            id => packs.iter().find(|p| p.0 == id).map(|p| format!("Набор «{}»", p.1)).unwrap_or_else(|| "Все наборы".into()),
        };
        let c = egui::ComboBox::from_id_salt("mat_pack").selected_text(label(&f.pack)).width(190.0).show_ui(ui, |ui| {
            let mut codes: Vec<String> = vec!["".into(), "game".into()];
            if !f.bare {
                codes.push("project".into());
            }
            codes.extend(packs.iter().filter(|p| p.2).map(|p| p.0.clone()));
            for code in codes {
                let r = ui.selectable_label(f.pack == code, label(&code));
                theme::mark(ui.ctx(), format!("mat:pack:{code}"), r.rect);
                if r.clicked() {
                    f.pack = code;
                }
            }
        });
        theme::mark(ui.ctx(), "mat:pack", c.response.rect);
        if f.bare {
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = ui.button("Вставить из буфера").on_hover_text(crate::cmds::fill("Картинка, скопированная в браузере («Копировать изображение»), снимок экрана или файл картинки из папки станет своей текстурой. То же — {key:edit.paste}"));
            theme::mark(ui.ctx(), "mat:paste_picture", b.rect);
            if b.clicked() {
                if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "assets", "op": "paste_picture"})) {
                    actions.push(a);
                }
            }
            let b = ui.button("Своя текстура из картинки…").on_hover_text("PNG, JPG или TGA с диска станет текстурой для стен и полов. Картинку можно и просто перетащить в окно.");
            theme::mark(ui.ctx(), "mat:own_picture", b.rect);
            if b.clicked() {
                if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "assets", "op": "pick_picture"})) {
                    actions.push(a);
                }
            }
            // the picked face wears a texture made from a picture: its card opens again
            if let Some(m) = v.material.as_ref().filter(|m| crate::content::can_edit(m)) {
                let b = ui.button("Изменить свою текстуру…").on_hover_text("Открыть карточку текстуры выбранной грани: рельеф, блеск, свечение, звук шагов. Текстура поменяется везде, где лежит.");
                theme::mark(ui.ctx(), "mat:edit_own", b.rect);
                if b.clicked() {
                    if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "assets", "op": "edit_own", "material": m})) {
                        actions.push(a);
                    }
                }
            } else if let Some(m) = v.material.as_ref().filter(|m| !m.to_ascii_lowercase().starts_with("tools/")) {
                // a game texture: a copy of its own in another colour, the game's relief and shine kept
                let b = ui.button("Сделать свою копию…").on_hover_text("Своя текстура из текстуры выбранной грани, другого цвета: оттенок, насыщенность, светлее или темнее. Рельеф, блеск и звук шагов останутся как у текстуры игры.");
                theme::mark(ui.ctx(), "mat:copy_stock", b.rect);
                if b.clicked() {
                    if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "assets", "op": "copy_stock", "material": m})) {
                        actions.push(a);
                    }
                }
            }
        });
    });
    let show_archived = !f.bare && !viewer && f.show_archived;
    let listed = collect_browser_list(f, v, vfs, mine, show_archived);
    let (list, n_own) = (&listed.list, listed.n_own);
    let count = if n_own > 0 && !f.bare { format!("Всего {} · своих {n_own}", list.len()) } else { format!("Всего {}", list.len()) };
    ui.label(theme::faint(count));
    if list.is_empty() {
        let why = if !f.query.trim().is_empty() {
            "Ничего не нашлось — попробуйте другое слово или «Показывать: Все»."
        } else {
            match f.show {
                MatShow::Mine => "Своих текстур пока нет — нажмите «Своя текстура из картинки…» или перетащите картинку в окно.",
                MatShow::Map => "На этой карте пока нет материалов.",
                MatShow::Pbr => "Текстур со светом и рельефом пока нет.",
                MatShow::All => "Материалов нет.",
            }
        };
        ui.add_space(12.0);
        ui.label(theme::dim(why));
        return pick;
    }
    let current = if f.target {
        f.picked.clone()
    } else if f.replace_pick {
        f.replace_to.clone()
    } else {
        v.paint.clone().or_else(|| v.material.clone())
    }
    .map(|m| crate::vfs::normalize(&m));
    // the tiles fill the width with equal gaps: as many as fit at the smallest size, then stretched to the edge
    let avail = ui.available_width() - 14.0;
    let cols = (((avail + gap) / (100.0 + gap)).floor() as usize).max(1);
    let side = ((avail - gap * (cols - 1) as f32) / cols as f32).clamp(72.0, 160.0);
    let name_h = 30.0;
    let row_h = side + name_h + if show_archived { 26.0 } else { 0.0 };
    let rows = list.len().div_ceil(cols);
    ui.spacing_mut().item_spacing.y = gap;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows, |ui, range| {
        for row in range {
            ui.horizontal_top(|ui| {
                for n in list.iter().skip(row * cols).take(cols) {
                    ui.vertical(|ui| {
                        ui.set_width(side);
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let tex = f.thumb(ui.ctx(), vfs, n);
                        let r = swatch(ui, tex, side);
                        if current.as_deref() == Some(n.as_str()) {
                            ui.painter().rect_stroke(r.rect, 3.0, egui::Stroke::new(2.5, theme::ACCENT), egui::StrokeKind::Inside);
                        }
                        let act = tile_action(n, vfs, f.bare, viewer, mine, proj);
                        let archived = matches!(act, Some(TileAction::RestoreMine));
                        if archived {
                            archived_badge(ui.painter(), r.rect);
                        } else if listed.own.contains(n.as_str()) {
                            crate::ui::resources::own_badge(ui.painter(), r.rect);
                        }
                        theme::mark(ui.ctx(), format!("mat:{n}"), r.rect);
                        let title = f.title(n).map(str::to_string);
                        let short = title.clone().unwrap_or_else(|| n.rsplit('/').next().unwrap_or(n).to_string());
                        let (nr, _) = ui.allocate_exact_size(egui::vec2(side, name_h - 2.0), egui::Sense::hover());
                        let mut job = egui::text::LayoutJob::simple(short.clone(), egui::FontId::proportional(11.5), theme::TEXT_DIM, side);
                        job.wrap.max_rows = 2;
                        job.wrap.break_anywhere = true;
                        job.halign = egui::Align::Center;
                        let g = ui.painter().layout_job(job);
                        ui.painter().galley(egui::pos2(nr.center().x, nr.top()), g, theme::TEXT_DIM);
                        // built only under the pointer: the pack lookups and key names cost too much for every tile
                        let r = r.on_hover_ui(|ui| {
                            let r_vmt = format!("materials/{n}.vmt");
                            let whence = match vfs.library_pack(&r_vmt) {
                                Some((_, p)) => format!("набор «{p}»"),
                                None if vfs.is_project(&r_vmt) => "свои ресурсы проекта".into(),
                                None => "игра".into(),
                            };
                            let fit = crate::content::library::note_of(n).is_some_and(|x| x.fit);
                            let hint = match &act {
                                Some(TileAction::RestoreMine) => Some(crate::cmds::fill("Убран из каталога · чтобы снова выбирать, нажмите «Вернуть в каталог» или {mouse:right}")),
                                Some(TileAction::RemoveProject { used, .. }) if *used > 0 => Some(crate::cmds::fill("Используется на карте · {mouse:right} — ещё")),
                                _ if !viewer && !f.bare => Some(crate::cmds::fill("{mouse:right} — изменить, убрать и другое")),
                                _ => None,
                            };
                            ui.label(format!(
                                "{}{n}\nоткуда: {whence}{}{}",
                                title.as_ref().map(|t| format!("{t}\n")).unwrap_or_default(),
                                if fit { "\nложится одной картинкой на всю грань" } else { "" },
                                hint.map(|h| format!("\n{h}")).unwrap_or_default(),
                            ));
                        });
                        if !viewer && !f.bare {
                            r.context_menu(|ui| tile_menu(ui, n, &short, act.as_ref(), f, v, vfs, proj, actions));
                        }
                        if !archived && f.pending_action.is_none() && r.clicked() {
                            pick = Some(n.clone());
                        }
                        if archived && !viewer {
                            let b = ui.add_sized([side, 22.0], egui::Button::new(egui::RichText::new("Вернуть в каталог").size(11.0)));
                            theme::mark(ui.ctx(), format!("mat:restore:{n}"), b.rect);
                            if b.clicked() {
                                actions.push(Action::Assets(crate::content::AssetsReq::ArchiveMine {
                                    material: n.clone(),
                                    archived: false,
                                }));
                            }
                        }
                    });
                }
            });
        }
    });
    pick
}

/// The right-click menu of a tile, the same wherever the window was opened from.
fn tile_menu(
    ui: &mut egui::Ui,
    name: &str,
    title: &str,
    act: Option<&TileAction>,
    f: &mut FaceUi,
    v: &FaceView,
    vfs: &Arc<Vfs>,
    proj: &crate::content::ProjectMaterials,
    actions: &mut Actions,
) {
    let assets = |op: &str| serde_json::from_value::<Action>(json!({"cmd": "assets", "op": op, "material": name})).ok();
    if crate::content::can_edit(name) {
        let b = ui.button("Изменить…").on_hover_text("Открыть карточку текстуры: название, для чего она, рельеф и блеск, звук шагов");
        theme::mark(ui.ctx(), "mat:menu:edit", b.rect);
        if b.clicked() {
            if let Some(a) = assets("edit_own") {
                actions.push(a);
            }
            ui.close();
        }
    } else if act.is_none() && !name.starts_with("tools/") {
        let b = ui.button("Сделать свою копию…").on_hover_text("Своя текстура из этой, другого цвета. Рельеф, блеск и звук шагов останутся прежними.");
        theme::mark(ui.ctx(), "mat:menu:copy", b.rect);
        if b.clicked() {
            if let Some(a) = assets("copy_stock") {
                actions.push(a);
            }
            ui.close();
        }
    }
    match act {
        Some(TileAction::ArchiveMine) => {
            let b = ui.button("Убрать из каталога");
            theme::mark(ui.ctx(), "mat:menu:archive", b.rect);
            if b.clicked() {
                let pick_ctx = PickContext::now(f, v);
                f.pending_action = Some(PendingMatAction::ArchiveMine {
                    material: name.to_string(),
                    title: title.to_string(),
                    vfs_ptr: Arc::as_ptr(vfs) as usize,
                    pick_ctx,
                });
                ui.close();
            }
        }
        Some(TileAction::RestoreMine) => {
            let b = ui.button("Вернуть в каталог");
            theme::mark(ui.ctx(), "mat:menu:restore", b.rect);
            if b.clicked() {
                actions.push(Action::Assets(crate::content::AssetsReq::ArchiveMine { material: name.to_string(), archived: false }));
                ui.close();
            }
        }
        _ => {}
    }
    if matches!(act, Some(TileAction::ArchiveMine | TileAction::RestoreMine)) {
        let together = crate::collab::client::shared();
        let b = ui
            .add_enabled(!together, egui::Button::new(egui::RichText::new("Удалить совсем…").color(theme::ERROR)))
            .on_hover_text("Файлы текстуры удалятся с компьютера. Там, где она лежит, станет фиолетово-чёрная шахматка")
            .on_disabled_hover_text("Во время совместной работы текстуру не удалить: она уже у товарищей");
        theme::mark(ui.ctx(), "mat:menu:delete", b.rect);
        if b.clicked() {
            let pick_ctx = PickContext::now(f, v);
            f.pending_action = Some(PendingMatAction::DeleteMine {
                material: name.to_string(),
                title: title.to_string(),
                vfs_ptr: Arc::as_ptr(vfs) as usize,
                pick_ctx,
            });
            ui.close();
        }
    }
    if let Some(TileAction::RemoveProject { rel, used }) = act {
        if *used > 0 {
            let b = ui.add_enabled(false, egui::Button::new("Удалить материал")).on_disabled_hover_text("Материал используется на карте — сначала уберите его оттуда");
            theme::mark(ui.ctx(), "mat:menu:remove", b.rect);
            let w = ui.label(egui::RichText::new("Используется на карте — сначала уберите со всех граней и моделей").size(12.0).color(theme::WARN));
            theme::mark(ui.ctx(), "mat:menu:remove_used", w.rect);
        } else {
            let b = ui.button("Удалить материал");
            theme::mark(ui.ctx(), "mat:menu:remove", b.rect);
            if b.clicked() {
                if let Some(root) = proj.root.clone() {
                    let pick_ctx = PickContext::now(f, v);
                    f.pending_action = Some(PendingMatAction::RemoveProject {
                        material: name.to_string(),
                        rel: rel.clone(),
                        title: title.to_string(),
                        root,
                        vfs_ptr: Arc::as_ptr(vfs) as usize,
                        pick_ctx,
                    });
                }
                ui.close();
            }
        }
    }
    let b = ui.button("Скопировать название");
    theme::mark(ui.ctx(), "mat:menu:copy_name", b.rect);
    if b.clicked() {
        ui.ctx().copy_text(name.to_string());
        ui.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: &str = "\tsolid\n\t{\n\t\t\"id\" \"5\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"6\"\n\t\t\t\"plane\" \"(0 64 64) (128 64 64) (128 0 64)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"7\"\n\t\t\t\"plane\" \"(0 0 0) (128 0 0) (128 64 0)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t\t\"plane\" \"(0 64 64) (0 0 64) (0 0 0)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"9\"\n\t\t\t\"plane\" \"(128 64 0) (128 0 0) (128 0 64)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"10\"\n\t\t\t\"plane\" \"(128 64 64) (0 64 64) (0 64 0)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"11\"\n\t\t\t\"plane\" \"(128 0 0) (0 0 0) (0 0 64)\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t}\n";

    #[test]
    fn see_through_thumbnails_lie_over_a_light_checker() {
        // a clear, a half and a solid pixel in one row
        let mut px = vec![0, 0, 0, 0, 94, 99, 103, 128, 10, 20, 30, 255];
        over_checker(&mut px, 3, 1.0, 0.0);
        assert_eq!(&px[0..4], &[236, 236, 236, 255]);
        assert_eq!((px[4], px[7]), (165, 255));
        assert_eq!(&px[8..12], &[10, 20, 30, 255]);
        let mut clear = vec![50, 60, 70, 0];
        over_checker(&mut clear, 1, 1.0, crate::material::GLASS_MIN_ALPHA);
        assert_eq!(clear, vec![203, 204, 206, 255]);
    }

    #[test]
    fn set_side_touches_only_that_side() {
        let t = brushedit::set_side(BOX, 0, &[("material", "BRICK/B".into()), ("rotation", "15".into())]);
        let kv = brushedit::side_kvs(&t);
        assert_eq!(get(&kv[0], "material"), Some("BRICK/B"));
        assert_eq!(get(&kv[0], "rotation"), Some("15"));
        assert_eq!(get(&kv[1], "material"), Some("DEV/A"));
        // nothing else moved: undoing the two keys gives the text back
        let back = brushedit::set_side(&t, 0, &[("material", "DEV/A".into())]);
        assert_eq!(back.replace("\t\t\t\"rotation\" \"15\"\n", ""), BOX);
        assert_eq!(brushedit::key(&t).sides, 6);
    }

    #[test]
    fn fit_and_justify() {
        let kv = brushedit::side_kvs(BOX);
        let m = mapping(&kv[0]).unwrap();
        let (poly, n) = face_poly(BOX, 0).unwrap();
        assert!((n[2] - 1.0).abs() < 1e-9);
        let out = apply_edit(&Edit::Fit, &m, &poly, n, (256, 128));
        let fit = mapping(&out.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Vec<_>>()).unwrap();
        // 128 x 64 units onto 256 x 128 texels: 0.5 a texel; the face starts at texel 0
        assert!((fit.scale[0] - 0.5).abs() < 1e-9 && (fit.scale[1] - 0.5).abs() < 1e-9, "{fit:?}");
        assert!(fit.shift[0].abs() < 1e-9);
        let out = apply_edit(&Edit::Justify(Some('r'), None), &m, &poly, n, (256, 128));
        let j = mapping(&out.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Vec<_>>()).unwrap();
        // the face's right edge (x = 128 -> 512 texels at 0.25) lands on the texture's right edge
        assert!(((128.0 / 0.25 + j.shift[0]) % 256.0).abs() < 1e-6, "{j:?}");
    }

    #[test]
    fn turn_keeps_axes_on_the_face_and_counts_degrees() {
        let kv = brushedit::side_kvs(BOX);
        let m = mapping(&kv[0]).unwrap();
        let (poly, n) = face_poly(BOX, 0).unwrap();
        let out = apply_edit(&Edit::Set { shift: [None, None], scale: [None, None], rot: Some(90.0) }, &m, &poly, n, (256, 256));
        let r = mapping(&out.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Vec<_>>()).unwrap();
        assert_eq!(r.rot, 90.0);
        assert!(dot(r.u, n).abs() < 1e-9 && (dot(r.u, m.u)).abs() < 1e-6, "{r:?}");
        let (u, v) = face_axes([0.0, -0.6, 0.8]);
        assert!(dot(u, [0.0, -0.6, 0.8]).abs() < 1e-9 && dot(v, [0.0, -0.6, 0.8]).abs() < 1e-9);
    }

    /// BOX turned 30° about z with its texture axes left as they were: its long sides show the picture
    /// stretched.
    fn turned_box() -> String {
        let mut m = brushedit::Rigid::rot_z(30.0, [64.0, 32.0, 0.0]);
        m.lock = false;
        brushedit::transform(BOX, &m)
    }

    fn texel(m: &Mapping, p: V3) -> [f64; 2] {
        [dot(p, m.u) / m.scale[0] + m.shift[0], dot(p, m.v) / m.scale[1] + m.shift[1]]
    }

    #[test]
    fn wrap_lays_a_turned_block_flat_upright_and_unbroken() {
        let t = turned_box();
        let kv = brushedit::side_kvs(&t);
        let (_, n) = face_poly(&t, 4).unwrap();
        let before = mapping(&kv[4]).unwrap();
        assert!(crate::texlay::stretched(before.u, before.v, n));
        let all: Vec<(u64, usize)> = (0..6).map(|s| (5, s)).collect();
        let (out, n_faces, _) = wrapped(&[(5, t.as_str())], &all, &HashSet::new(), &|_| (128, 128), &|_| None, &[]);
        assert_eq!(n_faces, 6);
        let w = &out[&5];
        let kv = brushedit::side_kvs(w);
        let laid: Vec<(Mapping, Vec<V3>, V3)> = (0..6)
            .map(|s| {
                let (poly, n) = face_poly(w, s).unwrap();
                (mapping(&kv[s]).unwrap(), poly, n)
            })
            .collect();
        for (m, _, n) in &laid {
            assert!(!crate::texlay::stretched(m.u, m.v, *n), "{m:?} on {n:?}");
            assert_eq!(m.scale, [0.25, 0.25]);
            if n[2].abs() < 0.5 {
                assert!(dot(m.v, [0.0, 0.0, -1.0]) > 0.999, "picture upside down or tilted: {m:?}");
            }
        }
        // the four sides run on into each other round the vertical edges, the top over at least one edge
        let mut joined = 0;
        for i in 0..6 {
            for j in i + 1..6 {
                let common: Vec<V3> = laid[i].1.iter().filter(|p| laid[j].1.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-3))).copied().collect();
                if common.len() != 2 {
                    continue;
                }
                let same = |p: V3| {
                    let (a, b) = (texel(&laid[i].0, p), texel(&laid[j].0, p));
                    // shifts are kept within one tile, so a seam that runs on differs by whole tiles
                    let d = [(a[0] - b[0]) / 128.0, (a[1] - b[1]) / 128.0];
                    d.iter().all(|x| (x - x.round()).abs() < 1e-3)
                };
                if same(common[0]) && same(common[1]) {
                    joined += 1;
                }
            }
        }
        assert!(joined >= 5, "{joined}");
        // the rest of the text is as it was
        assert_eq!(brushedit::key(w).hash, brushedit::key(&t).hash);
    }

    #[test]
    fn wrap_continues_tops_of_neighbouring_blocks_and_leaves_unpicked_faces() {
        let a = BOX.to_string();
        let b = brushedit::set_side(&brushedit::transform(BOX, &brushedit::Rigid::translate([128.0, 0.0, 0.0])), 0, &[("uaxis", "[1 0 0 40] 0.25".into())]);
        let (out, n, _) = wrapped(&[(5, a.as_str()), (6, b.as_str())], &[(5, 0), (6, 0)], &HashSet::new(), &|_| (256, 256), &|_| None, &[]);
        assert_eq!(n, 2);
        let (ma, mb) = (mapping(&brushedit::side_kvs(&out[&5])[0]).unwrap(), mapping(&brushedit::side_kvs(&out[&6])[0]).unwrap());
        let p = [128.0, 32.0, 64.0];
        assert_eq!(texel(&ma, p), texel(&mb, p));
        // only the top was picked: the other sides keep their text
        for s in 1..6 {
            assert_eq!(brushedit::side_kvs(&out[&6])[s], brushedit::side_kvs(&b)[s]);
        }
    }

    #[test]
    fn material_on_a_whole_block_lays_stretched_sides_flat_only() {
        let t = turned_box();
        let kv = brushedit::side_kvs(&t);
        let (poly, n) = face_poly(&t, 4).unwrap();
        let out = apply_edit(&Edit::MaterialFlat("brick/b".into()), &mapping(&kv[4]).unwrap(), &poly, n, (128, 128));
        let m = mapping(&out.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<Vec<_>>()).unwrap();
        assert!(!crate::texlay::stretched(m.u, m.v, n));
        let (poly, n) = face_poly(BOX, 0).unwrap();
        let out = apply_edit(&Edit::MaterialFlat("brick/b".into()), &mapping(&brushedit::side_kvs(BOX)[0]).unwrap(), &poly, n, (128, 128));
        assert_eq!(out, vec![("material", "BRICK/B".to_string())]);
    }

    fn face_world() -> World {
        let vmf = format!("versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{BOX}}}\nentity\n{{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/crate.mdl\"\n\t\"origin\" \"64 32 128\"\n}}\n");
        let doc = crate::doc::Doc::from_text(std::path::PathBuf::from("faces_test.vmf"), vmf).unwrap();
        let bvh = Arc::new(crate::pick::Bvh::new(Vec::new()));
        let mut world = World::new();
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: Default::default(),
            found: Default::default(),
        });
        world.insert_resource(crate::ui::UiState::new_for_test());
        world.init_resource::<FaceSel>();
        world.init_resource::<FaceView>();
        world.init_resource::<FaceUi>();
        world.init_resource::<crate::editor::Selection>();
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::editor::ViewState>();
        world.init_resource::<crate::editor::History>();
        world
    }

    fn sides_of(world: &World, id: u64) -> Vec<Vec<(String, String)>> {
        brushedit::side_kvs(world.resource::<Editor>().doc.solid(id).unwrap())
    }

    #[test]
    fn an_edit_while_syncing_lays_again_only_the_marked_faces_in_one_step() {
        let mut world = face_world();
        let before = sides_of(&world, 5);
        {
            let mut s = world.resource_mut::<FaceSel>();
            s.wrap = true;
            s.faces.extend([(5, 0), (5, 4), (5, 5)]);
            s.first = Some((5, 0));
        }
        let e = Edit::Set { shift: [Some(37.0), Some(11.0)], scale: [None, None], rot: None };
        edit_on(&mut world, "Сдвиг", &e, None, vec![(5, 0)]).unwrap();
        let once = sides_of(&world, 5);
        for k in [1, 2, 3] {
            assert_eq!(once[k], before[k], "side {k}");
        }
        assert_ne!(once[0], before[0]);
        // the same edit again leaves everything as it is
        edit_on(&mut world, "Сдвиг", &e, None, vec![(5, 0)]).unwrap();
        assert_eq!(sides_of(&world, 5), once);
        // one undo per edit
        crate::editor::undo(&mut world, false);
        crate::editor::undo(&mut world, false);
        assert_eq!(sides_of(&world, 5), before);
    }

    #[test]
    fn syncing_keeps_the_face_marked_first_as_it_is() {
        let mut world = face_world();
        let e = Edit::Set { shift: [Some(37.0), Some(11.0)], scale: [None, None], rot: None };
        edit_on(&mut world, "Сдвиг", &e, None, vec![(5, 4)]).unwrap();
        let lead = sides_of(&world, 5)[4].clone();
        {
            let mut s = world.resource_mut::<FaceSel>();
            s.faces.extend([(5, 0), (5, 4), (5, 5)]);
            s.first = Some((5, 4));
        }
        wrap_on(&mut world, vec![(5, 0), (5, 4), (5, 5)]).unwrap();
        assert_eq!(sides_of(&world, 5)[4], lead);
    }

    #[test]
    fn face_selection_clears_on_escape_and_tool_switch_while_keeping_object_selection() {
        let mut world = face_world();
        world.resource_mut::<crate::brushes::BrushSel>().ids.insert(5);
        world.resource_mut::<crate::editor::Selection>().ids.insert(10);
        world.resource_mut::<crate::ui::UiState>().tool = crate::ui::Tool::Faces;

        // select two actual faces and a hovered face
        {
            let mut s = world.resource_mut::<FaceSel>();
            s.faces.insert((5, 0));
            s.faces.insert((5, 2));
            s.hover = Some((5, 4));
            s.rev += 1;
        }
        refresh_now(&mut world);
        assert_eq!(world.resource::<FaceView>().count, 2);
        assert_eq!(world.resource::<FaceView>().polys.len(), 2);
        assert!(world.resource::<FaceView>().hover.is_some());

        // Escape in Faces clears face selection and drawn highlight polygons
        world.resource_scope(|world, mut s: Mut<FaceSel>| {
            let mut v = world.resource_mut::<FaceView>();
            clear_sel(&mut s, &mut v);
        });
        assert!(world.resource::<FaceSel>().faces.is_empty());
        assert!(world.resource::<FaceSel>().hover.is_none());
        assert_eq!(world.resource::<FaceView>().count, 0);
        assert!(world.resource::<FaceView>().polys.is_empty());
        assert!(world.resource::<FaceView>().hover.is_none());
        assert!(world.resource::<crate::brushes::BrushSel>().ids.contains(&5));
        assert!(world.resource::<crate::editor::Selection>().ids.contains(&10));

        // Re-select faces, leave Faces via tool command (Q -> Select): face state and highlight dismiss, objects stay selected
        {
            let mut s = world.resource_mut::<FaceSel>();
            s.faces.insert((5, 0));
            s.faces.insert((5, 1));
            s.hover = Some((5, 3));
            s.eyedrop = true;
            s.paint = Some("dev/a".into());
            s.rev += 1;
            let mut f = world.resource_mut::<FaceUi>();
            f.browser = true;
            f.target = false;
        }
        refresh_now(&mut world);
        assert_eq!(world.resource::<FaceView>().polys.len(), 2);

        assert!(crate::ui::ui_command(&mut world, crate::cmds::Cmd::ToolSelect));
        assert_eq!(world.resource::<crate::ui::UiState>().tool, crate::ui::Tool::Select);
        assert!(world.resource::<FaceSel>().faces.is_empty());
        assert!(world.resource::<FaceSel>().hover.is_none());
        assert!(!world.resource::<FaceSel>().eyedrop);
        assert!(world.resource::<FaceSel>().paint.is_none());
        assert!(!world.resource::<FaceUi>().browser);
        assert_eq!(world.resource::<FaceView>().count, 0);
        assert!(world.resource::<FaceView>().polys.is_empty());
        assert!(world.resource::<FaceView>().hover.is_none());
        assert!(world.resource::<crate::brushes::BrushSel>().ids.contains(&5));
        assert!(world.resource::<crate::editor::Selection>().ids.contains(&10));

        // Leaving Faces when FaceUi.browser is picking for another tool keeps target picker open
        world.resource_mut::<crate::ui::UiState>().tool = crate::ui::Tool::Faces;
        refresh_now(&mut world);
        {
            let mut s = world.resource_mut::<FaceSel>();
            s.faces.insert((5, 0));
            s.rev += 1;
            let mut f = world.resource_mut::<FaceUi>();
            f.browser = true;
            f.target = true;
        }
        refresh_now(&mut world);
        world.resource_mut::<crate::ui::UiState>().tool = crate::ui::Tool::Block;
        refresh_now(&mut world);
        assert!(world.resource::<FaceSel>().faces.is_empty());
        assert!(world.resource::<FaceView>().polys.is_empty());
        assert!(world.resource::<FaceUi>().browser);
    }

    #[test]
    fn browser_list_hides_own_pbr_companion_but_keeps_handwritten_pbr() {
        let dir = std::env::temp_dir().join(format!("wf_faces_pbr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mats = dir.join("materials/own");
        std::fs::create_dir_all(&mats).unwrap();
        std::fs::write(
            mats.join("brick.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"own/brick\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"own/brick_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("brick_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"own/brick\"\n\t\"$bumpmap\" \"own/brick_normal\"\n\t\"$mraotexture\" \"own/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$surfaceprop\" \"rock\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("hand.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"own/hand\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"own/hand_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("hand_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"own/hand\"\n\t\"$emissiontexture\" \"own/hand_emit\"\n}\n",
        )
        .unwrap();
        // Hand-written PBR_Brush using only allowed keys (custom parallax depth 0.05): must stay visible
        std::fs::write(
            mats.join("tuned.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"own/tuned\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"own/tuned_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("tuned_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"own/tuned\"\n\t\"$bumpmap\" \"own/tuned_normalh\"\n\t\"$mraotexture\" \"own/tuned_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.05\"\n\t\"$parallaxcenter\" \"0.5\"\n}\n",
        )
        .unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let mut ui = FaceUi::default();
        let list = ui.list(&vfs).to_vec();
        assert!(list.iter().any(|n| n == "own/brick"), "{list:?}");
        assert!(!list.iter().any(|n| n == "own/brick_pbr"), "own companion must be hidden: {list:?}");
        assert!(list.iter().any(|n| n == "own/hand"), "{list:?}");
        assert!(list.iter().any(|n| n == "own/hand_pbr"), "hand-written _pbr must stay visible: {list:?}");
        assert!(list.iter().any(|n| n == "own/tuned_pbr"), "hand-tuned allowed-keys _pbr must stay visible: {list:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn browser_never_offers_blends_the_painter_wrote_but_keeps_hand_made_and_ready_grounds() {
        let dir = std::env::temp_dir().join(format!("wf_faces_auto_blend_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let own = dir.join("materials/rh_demo");
        std::fs::create_dir_all(&own).unwrap();
        let auto = crate::paint::blend_vmt("nature/grass", "grass", "nature/dirt", "dirt");
        std::fs::write(own.join("blend_auto_111111.vmt"), &auto).unwrap();
        std::fs::write(own.join("blend_hand.vmt"), auto.replace("}\r\n", "\t\"$detail\" \"x\"\r\n}\r\n")).unwrap();
        std::fs::write(own.join("ground_sand.vmt"), crate::paint::blend_vmt("nature/sand", "sand", "nature/dirt", "dirt")).unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let mut f = FaceUi::default();
        let list = f.list(&vfs).to_vec();
        assert!(!list.iter().any(|n| n == "rh_demo/blend_auto_111111"), "{list:?}");
        assert!(list.iter().any(|n| n == "rh_demo/blend_hand") && list.iter().any(|n| n == "rh_demo/ground_sand"), "{list:?}");
        let mine = crate::content::library::MineCatalog::default();
        for show in MatShow::ALL {
            f.show = show;
            let v = FaceView { map_mats: vec!["rh_demo/blend_auto_111111".into(), "rh_demo/ground_sand".into()], ..Default::default() };
            let l = build_browser_list(&mut f, &v, &vfs, &mine, false);
            assert!(!l.list.iter().any(|n| n == "rh_demo/blend_auto_111111"), "{show:?}: {:?}", l.list);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tile_action_and_pending_guards_cover_ownership_viewer_bare_and_stale_changes() {
        let dir = std::env::temp_dir().join(format!("wf_faces_guards_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stock = dir.join("stock");
        let proj_a = dir.join("proj_a");
        let proj_b = dir.join("proj_b");
        let mine_dir = dir.join("mine");
        let peer_dir = dir.join("peer");
        let srv_dir = dir.join("srv");
        for p in [
            stock.join("materials/game/wall.vmt"),
            proj_a.join("materials/own/unused.vmt"),
            proj_a.join("materials/own/used.vmt"),
            proj_a.join("materials/mytex_1/shadowed.vmt"),
            mine_dir.join("materials/mytex_1/card.vmt"),
            mine_dir.join("materials/mytex_1/archived.vmt"),
            mine_dir.join("materials/mytex_1/loose.vmt"),
            mine_dir.join("materials/mytex_1/shadowed.vmt"),
            peer_dir.join("materials/peer/mat.vmt"),
            srv_dir.join("materials/srv/mat.vmt"),
        ] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "\"LightmappedGeneric\" {}").unwrap();
        }
        std::fs::create_dir_all(&proj_b).unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(stock.clone())]);
        vfs.set_project(Some(proj_a.clone()));
        vfs.set_library(vec![
            (crate::content::library::MINE.into(), crate::content::library::MINE_NAME.into(), mine_dir.clone()),
            ("peer_pack".into(), "Чужой набор".into(), peer_dir.clone()),
            ("server-room1".into(), "Сервер".into(), srv_dir.clone()),
        ]);

        let mine = crate::content::library::MineCatalog {
            rev: 1,
            on: true,
            authored: ["mytex_1/card", "mytex_1/archived", "mytex_1/shadowed"].into_iter().map(String::from).collect(),
            archived: ["mytex_1/archived"].into_iter().map(String::from).collect(),
        };
        let mut proj = crate::content::ProjectMaterials {
            root: Some(proj_a.clone()),
            rev: 1,
            by_name: HashMap::new(),
        };
        proj.by_name.insert("own/unused".into(), ("materials/own/unused.vmt".into(), 0));
        proj.by_name.insert("own/used".into(), ("materials/own/used.vmt".into(), 2));
        proj.by_name.insert("mytex_1/shadowed".into(), ("materials/mytex_1/shadowed.vmt".into(), 0));

        // Eligibility checks
        assert_eq!(tile_action("mytex_1/card", &vfs, false, false, &mine, &proj), Some(TileAction::ArchiveMine));
        assert_eq!(tile_action("mytex_1/archived", &vfs, false, false, &mine, &proj), Some(TileAction::RestoreMine));
        assert_eq!(tile_action("mytex_1/loose", &vfs, false, false, &mine, &proj), None);
        assert_eq!(tile_action("peer/mat", &vfs, false, false, &mine, &proj), None);
        assert_eq!(tile_action("srv/mat", &vfs, false, false, &mine, &proj), None);
        assert_eq!(tile_action("game/wall", &vfs, false, false, &mine, &proj), None);
        assert_eq!(tile_action("own/missing", &vfs, false, false, &mine, &proj), None);
        assert_eq!(tile_action("own/unused", &vfs, false, false, &mine, &proj), Some(TileAction::RemoveProject { rel: "materials/own/unused.vmt".into(), used: 0 }));
        assert_eq!(tile_action("own/used", &vfs, false, false, &mine, &proj), Some(TileAction::RemoveProject { rel: "materials/own/used.vmt".into(), used: 2 }));
        // Project override of a MINE id resolves as project material, not MINE.
        assert_eq!(tile_action("mytex_1/shadowed", &vfs, false, false, &mine, &proj), Some(TileAction::RemoveProject { rel: "materials/mytex_1/shadowed.vmt".into(), used: 0 }));
        // Bare pre-project catalog and viewers never get actions.
        assert_eq!(tile_action("mytex_1/card", &vfs, true, false, &mine, &proj), None);
        assert_eq!(tile_action("own/unused", &vfs, true, false, &mine, &proj), None);
        assert_eq!(tile_action("mytex_1/card", &vfs, false, true, &mine, &proj), None);
        assert_eq!(tile_action("own/unused", &vfs, false, true, &mine, &proj), None);

        // Stale pending-confirmation guards
        let mut f = FaceUi { browser: true, ..Default::default() };
        let mut v = FaceView::default();
        let p_proj = PendingMatAction::RemoveProject {
            material: "own/unused".into(),
            rel: "materials/own/unused.vmt".into(),
            title: "unused".into(),
            root: proj_a.clone(),
            vfs_ptr: &vfs as *const Vfs as usize,
            pick_ctx: PickContext::now(&f, &v),
        };
        assert!(pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj));
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, true, &mine, &proj), "viewer invalidates confirmation");
        f.browser = false;
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj), "closed browser invalidates confirmation");
        f.browser = true;
        f.target = true;
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj), "changed picker target invalidates confirmation");
        f.target = false;
        v.material = Some("game/wall".into());
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj), "changed face selection invalidates confirmation");
        v.material = None;

        let vfs_other = Vfs::build(&[]);
        assert!(!pending_valid(&p_proj, &f, &v, &vfs_other, false, &mine, &proj), "switched VFS invalidates confirmation");

        let mut proj_repointed = proj.clone();
        proj_repointed.root = Some(proj_b.clone());
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj_repointed), "repointed project root invalidates confirmation");

        let mut proj_now_used = proj.clone();
        proj_now_used.by_name.insert("own/unused".into(), ("materials/own/unused.vmt".into(), 1));
        assert!(!pending_valid(&p_proj, &f, &v, &vfs, false, &mine, &proj_now_used), "newly used material invalidates confirmation");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn browser_list_hides_archived_mine_and_stale_removed_and_evicts_stock_fallback_thumb() {
        let dir = std::env::temp_dir().join(format!("wf_faces_list_arch_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stock = dir.join("stock");
        let proj = dir.join("proj");
        let mine_dir = dir.join("mine");
        for p in [
            stock.join("materials/brick/wall.vmt"),
            proj.join("materials/brick/wall.vmt"),
            mine_dir.join("materials/mytex_1/kirpich.vmt"),
            mine_dir.join("materials/mytex_1/kirpich_2.vmt"),
        ] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "\"LightmappedGeneric\" {}").unwrap();
        }
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(stock.clone())]);
        vfs.set_project(Some(proj.clone()));
        vfs.set_library(vec![(crate::content::library::MINE.into(), crate::content::library::MINE_NAME.into(), mine_dir.clone())]);

        let mine = crate::content::library::MineCatalog {
            rev: 1,
            on: true,
            authored: ["mytex_1/kirpich", "mytex_1/kirpich_2"].into_iter().map(String::from).collect(),
            archived: ["mytex_1/kirpich"].into_iter().map(String::from).collect(),
        };
        let mut f = FaceUi::default();
        f.recent = vec!["mytex_1/kirpich".into(), "own/deleted_missing".into()];
        let v = FaceView { map_mats: vec!["mytex_1/kirpich".into(), "own/deleted_missing".into()], ..Default::default() };

        // Normal list hides archived MINE card even when in recent & map_mats, hides deleted missing entries, keeps same-prefix id2.
        let list = collect_browser_list(&mut f, &v, &vfs, &mine, false).list.clone();
        assert!(!list.iter().any(|n| n == "mytex_1/kirpich"), "archived card hidden in normal list: {list:?}");
        assert!(!list.iter().any(|n| n == "own/deleted_missing"), "missing material hidden: {list:?}");
        assert!(list.iter().any(|n| n == "mytex_1/kirpich_2"), "sibling MINE card stays visible: {list:?}");

        // Search also hides archived card unless show_archived is enabled.
        f.query = "kirpich".into();
        let q_normal = collect_browser_list(&mut f, &v, &vfs, &mine, false).list.clone();
        assert!(!q_normal.iter().any(|n| n == "mytex_1/kirpich"), "{q_normal:?}");
        assert!(q_normal.iter().any(|n| n == "mytex_1/kirpich_2"), "{q_normal:?}");
        // «kirpich» is кирпич in Latin letters: brick materials answer it by meaning
        assert!(q_normal.iter().any(|n| n == "brick/wall"), "{q_normal:?}");
        let q_arch = collect_browser_list(&mut f, &v, &vfs, &mine, true).list.clone();
        assert_eq!(q_arch.first().map(String::as_str), Some("mytex_1/kirpich"));
        assert!(q_arch.iter().any(|n| n == "mytex_1/kirpich_2"));

        // Removing a project override of a stock material evicts its cached local thumbnail on revision change.
        f.query.clear();
        f.thumbs.insert("brick/wall".into(), Thumb::None);
        let _ = f.list(&vfs);
        assert!(f.own_seen.contains("brick/wall"));
        std::fs::remove_file(proj.join("materials/brick/wall.vmt")).unwrap();
        vfs.rescan_project();
        assert!(!vfs.is_project("materials/brick/wall.vmt"));
        assert!(vfs.exists("materials/brick/wall.vmt"), "stock fallback still exists in live VFS");
        f.own_rev ^= 1;
        let _ = f.list(&vfs);
        assert!(!f.thumbs.contains_key("brick/wall"), "stale local thumbnail evicted so live stock thumbnail reloads");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn browser_list_is_reused_until_what_it_depends_on_changes() {
        let dir = std::env::temp_dir().join(format!("wf_faces_list_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for n in ["brick/wall", "brick/old", "wood/floor", "models/props/crate"] {
            let p = dir.join(format!("materials/{n}.vmt"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "\"LightmappedGeneric\" {}").unwrap();
        }
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let mine = crate::content::library::MineCatalog::default();
        let mut f = FaceUi::default();
        let mut v = FaceView::default();

        let a = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        let b = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        assert!(Arc::ptr_eq(&a, &b), "same inputs reuse the list");
        assert_eq!(f.shown_total, a.list.len());
        assert!(!a.list.iter().any(|n| n.starts_with("models/")));

        f.query = "wood".into();
        let c = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        assert!(!Arc::ptr_eq(&b, &c));
        assert_eq!(c.list, vec!["wood/floor".to_string()]);
        assert_eq!(f.shown_total, 1);

        f.query.clear();
        f.for_model = true;
        let d = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        assert!(d.list.iter().any(|n| n == "models/props/crate"));

        // the map's materials lead the list
        f.for_model = false;
        v.map_mats = vec!["wood/floor".into()];
        let e = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        assert_eq!(e.list.first().map(String::as_str), Some("wood/floor"));

        // a change of the content index reads the list again
        f.own_rev ^= 1;
        let g = collect_browser_list(&mut f, &v, &vfs, &mine, false);
        assert!(!Arc::ptr_eq(&e, &g));
        assert_eq!(e.list, g.list);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn names(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn tiles_order_by_name_time_and_recent_picks() {
        let titles: HashMap<&str, &str> = [("own/b", "Ёлка"), ("own/a", "Брусчатка 10"), ("own/c", "брусчатка 2"), ("stock/wood", "")].into_iter().collect();
        let title = |n: &str| titles.get(n).filter(|t| !t.is_empty()).map_or_else(|| n.rsplit('/').next().unwrap().to_string(), |t| t.to_string());
        let added = |n: &str| match n {
            "own/a" => Some(30),
            "own/b" => Some(10),
            "own/c" => Some(20),
            _ => None,
        };
        let usual = names(&["stock/wood", "own/b", "stock/brick", "own/a", "own/c"]);

        let mut l = usual.clone();
        order_tiles(&mut l, MatOrder::Usual, title, added, &[]);
        assert_eq!(l, usual);

        // own ones newest first, the game's after them in their usual order
        let mut l = usual.clone();
        order_tiles(&mut l, MatOrder::Newest, title, added, &[]);
        assert_eq!(l, names(&["own/a", "own/c", "own/b", "stock/wood", "stock/brick"]));

        // Latin before Cyrillic, case and ё ignored, numbers as numbers
        let mut l = usual.clone();
        order_tiles(&mut l, MatOrder::Name, title, added, &[]);
        assert_eq!(l, names(&["stock/brick", "stock/wood", "own/c", "own/a", "own/b"]));

        let recent = names(&["own/c", "stock/brick"]);
        let mut l = usual.clone();
        order_tiles(&mut l, MatOrder::Recent, title, added, &recent);
        assert_eq!(l, names(&["own/c", "stock/brick", "stock/wood", "own/b", "own/a"]));
    }

    #[test]
    fn name_key_folds_case_yo_and_digits() {
        assert_eq!(name_key("Ёж"), name_key("еж"));
        assert!(name_key("плитка 2") < name_key("Плитка 10"));
        assert!(name_key("Zinc") < name_key("арка"));
        assert!(name_key("арка") < name_key("Ёлка") && name_key("Ёлка") < name_key("жесть"));
    }

    #[test]
    fn choice_codes_read_back_and_unknown_is_usual() {
        for o in MatOrder::ALL {
            assert_eq!(MatOrder::parse(o.code()), o);
        }
        for s in MatShow::ALL {
            assert_eq!(MatShow::parse(s.code()), s);
        }
        assert_eq!(MatOrder::parse("junk"), MatOrder::Usual);
        assert_eq!(MatShow::parse("junk"), MatShow::All);
    }

    #[test]
    fn show_filter_keeps_mine_map_or_relief_materials() {
        let dir = std::env::temp_dir().join(format!("wf_faces_show_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        for (root, n) in [(&game, "brick/wall"), (&game, "wood/floor"), (&game, "metal/sheet"), (&game, "metal/sheet_pbr"), (&proj, "own/rock")] {
            let p = root.join(format!("materials/{n}.vmt"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "\"LightmappedGeneric\" {}").unwrap();
        }
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs.set_project(Some(proj.clone()));
        let mine = crate::content::library::MineCatalog::default();
        let mut f = FaceUi::default();
        let v = FaceView { map_mats: vec!["wood/floor".into()], ..Default::default() };

        f.show = MatShow::Mine;
        assert_eq!(collect_browser_list(&mut f, &v, &vfs, &mine, false).list, vec!["own/rock".to_string()]);
        f.show = MatShow::Map;
        assert_eq!(collect_browser_list(&mut f, &v, &vfs, &mine, false).list, vec!["wood/floor".to_string()]);
        f.show = MatShow::Pbr;
        assert_eq!(collect_browser_list(&mut f, &v, &vfs, &mine, false).list, vec!["metal/sheet".to_string()]);
        f.show = MatShow::All;
        f.order = MatOrder::Name;
        let all = collect_browser_list(&mut f, &v, &vfs, &mine, false).list.clone();
        // no titles here: by the file name, whatever folder it is in
        assert_eq!(all, names(&["wood/floor", "own/rock", "metal/sheet", "metal/sheet_pbr", "brick/wall"]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
