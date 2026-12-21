//! Looking around the open map for an outside assistant, on top of `render_view` and `pick`: an object from
//! every side, a look at a target or from a point, an area from above and from its corners, a plan with a
//! coordinate grid, a walk at a player's eye height, and a ray through the map. Each command is a series of
//! ordinary pictures made one after another by assist_vision, put together into sheets on a background thread.
//!
//! Also here: the quality passes of `render_view` traced on the CPU (shaded, wire, collision, overlaps, texel)
//! and the shaded picture an isolated view gets instead of the GPU colour.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use image::{Rgb, RgbImage};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::actions::{Action, ActionResult, Pending};
use crate::assist_vision::{self as av, Frame, Isolate, LookAt, Only, Proj, Scene, View, VisionReq};
use crate::scene::to_bevy;

type D3 = [f64; 3];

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
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r2v(v: D3) -> [f64; 3] {
    [r2(v[0]), r2(v[1]), r2(v[2])]
}
fn d3(v: [f32; 3]) -> D3 {
    [v[0] as f64, v[1] as f64, v[2] as f64]
}

// ------------------------------------------------------------------------------------------ quality passes

pub const QA_PASSES: [&str; 5] = ["shaded", "wire", "collision", "overlaps", "texel"];

/// What the quality passes of one picture need besides its frame.
#[derive(Default)]
pub struct Qa {
    /// The colour picture is drawn here, shaded, because the picture is isolated.
    pub cpu_color: bool,
    pub only: Option<Only>,
    pub need_texts: bool,
    /// Block and terrain-brush texts of the objects seen, for their faces.
    pub texts: HashMap<u64, String>,
    pub pairs: Vec<Value>,
    pub over: HashSet<u64>,
    /// Where the overlaps were looked for and whether all of them there were found.
    pub search: Value,
}

/// On the main thread, when the picture is asked for: overlapping pairs are found now.
pub fn qa_of(world: &mut World, r: &VisionReq, passes: &[String], view: &View, only: Option<Only>, notes: &mut Vec<String>) -> Qa {
    let has = |s: &str| passes.iter().any(|p| p == s);
    let cpu_color = only.is_some();
    let need_texts = has("shaded") || has("wire") || has("texel") || (cpu_color && (has("color") || has("labels")));
    let mut qa = Qa { cpu_color, only, need_texts, ..Default::default() };
    if has("overlaps") {
        match overlap_pairs(world, r, view, qa.only.as_ref()) {
            Ok((pairs, over, search)) => {
                qa.pairs = pairs;
                qa.over = over;
                qa.search = search;
            }
            Err(e) => notes.push(format!("overlaps: {e}")),
        }
    }
    qa
}

/// How far in front of a perspective camera overlaps are looked for when the picture names no target.
const OVERLAP_REACH: f64 = 2048.0;

/// A box around what a view shows: all of an orthographic picture's volume, or a perspective picture's
/// view pyramid up to `OVERLAP_REACH`.
fn view_box(v: &View) -> (D3, D3) {
    let pts: Vec<D3> = match v.proj {
        Proj::Persp { .. } => {
            let reach = OVERLAP_REACH.min(v.far);
            let mut p = vec![v.pos];
            for (x, y) in [(0.0, 0.0), (v.w as f64, 0.0), (0.0, v.h as f64), (v.w as f64, v.h as f64)] {
                let (o, d) = v.ray(x, y);
                p.push(add(o, mul(d, reach / dot(d, v.fwd).max(1e-6))));
            }
            p
        }
        Proj::Ortho { .. } => [(0.0, 0.0), (v.w as f64, 0.0), (0.0, v.h as f64), (v.w as f64, v.h as f64)]
            .iter()
            .flat_map(|&(x, y)| {
                let (o, d) = v.ray(x, y);
                [o, add(o, mul(d, v.far))]
            })
            .collect(),
    };
    let lo = pts.iter().fold([f64::MAX; 3], |a, p| std::array::from_fn(|k| a[k].min(p[k])));
    let hi = pts.iter().fold([f64::MIN; 3], |a, p| std::array::from_fn(|k| a[k].max(p[k])));
    (lo, hi)
}

fn overlap_pairs(world: &mut World, r: &VisionReq, view: &View, only: Option<&Only>) -> Result<(Vec<Value>, HashSet<u64>, Value), String> {
    let mut q = crate::assist_scene::CollideReq { checks: Some(vec!["thing_thing".into(), "thing_block".into(), "block_block".into()]), limit: Some(500), ..Default::default() };
    let look_ids = r.look_at.as_ref().and_then(|l| l.ids.clone()).filter(|v| !v.is_empty());
    let mut search = json!({});
    if let Some(o) = only.filter(|o| !o.ids.is_empty() && o.area.is_none()) {
        q.ids = Some(o.ids.iter().copied().collect());
        search["ids"] = json!(q.ids);
    } else if let (Some(ids), None) = (look_ids, only) {
        q.ids = Some(ids);
        search["ids"] = json!(q.ids);
    } else {
        let (lo, hi, what) = match (only.and_then(|o| o.area), &r.look_at) {
            (Some(a), _) => ([a[0] as f64, a[1] as f64, a[2] as f64], [a[3] as f64, a[4] as f64, a[5] as f64], "the isolated area"),
            (None, Some(l)) => {
                let (lo, hi) = av::target_box(world, l)?;
                (lo, hi, "the picture's target")
            }
            (None, None) => {
                let (lo, hi) = view_box(view);
                (lo, hi, if matches!(view.proj, Proj::Persp { .. }) { "the view pyramid up to 2048 units from the camera: farther objects are not checked" } else { "the picture's volume" })
            }
        };
        q.min = Some(lo);
        q.max = Some(hi);
        search = json!({"min": r2v(lo), "max": r2v(hi), "covers": what});
    }
    let v = crate::assist_scene::check_collisions(world, q)?;
    search["complete"] = json!(v["complete"].as_bool().unwrap_or(false));
    if search["complete"] == false {
        search["note"] = json!("stopped at 500 pairs: there may be more; narrow the picture or use check_collisions");
    }
    let mut pairs = Vec::new();
    let mut over = HashSet::new();
    for it in v["items"].as_array().into_iter().flatten() {
        let (Some(a), Some(b)) = (it["a"].as_u64(), it["b"].as_u64()) else { continue };
        over.insert(a);
        over.insert(b);
        pairs.push(json!({"kind": it["kind"], "a": a, "b": b, "depth": it["depth"]}));
    }
    Ok((pairs, over, search))
}

/// The texts of the blocks and terrain brushes seen in a frame.
pub fn texts_of(world: &World, f: &Frame, scene: &Scene) -> HashMap<u64, String> {
    let seen: HashSet<u32> = f.obj.iter().copied().filter(|o| *o != 0).collect();
    let doc = &world.resource::<crate::editor::Editor>().doc;
    let mut out = HashMap::new();
    for n in seen {
        let Some(o) = scene.obj(n).filter(|o| o.kind == "block" || o.kind == "terrain") else { continue };
        if !out.contains_key(&o.id) {
            if let Some(t) = doc.solid(o.id) {
                out.insert(o.id, t.to_string());
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub material: String,
    /// Units per texel along u and v (the texture scale).
    pub scale: Option<(f64, f64)>,
    /// Texels per unit along the face's two main directions, most and least.
    pub density: Option<(f64, f64)>,
}

impl Face {
    fn none() -> Face {
        Face { material: String::new(), scale: None, density: None }
    }

    /// The density a texel picture shows: of the two main ones, the one farther from the usual 4 per unit.
    pub fn worst_density(&self) -> Option<f64> {
        let (a, b) = self.density.or_else(|| self.scale.map(|(u, v)| (1.0 / u.min(v), 1.0 / u.max(v))))?;
        let off = |d: f64| (d / 4.0).log2().abs();
        Some(if off(a) >= off(b) { a } else { b })
    }
}

/// The face each pixel shows, where it is known: an index into `faces`, one entry per block side or terrain patch.
pub struct FaceMap {
    pub face: Vec<u32>,
    pub faces: Vec<Face>,
}

const NONE: u32 = u32::MAX;

struct BlockFaces {
    planes: Vec<Option<(D3, f64)>>,
    first: u32,
}

fn axis_scale(s: &str) -> Option<f64> {
    s.rsplit(']').next()?.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v != 0.0).map(f64::abs)
}

/// A side's material and texture scale; with the side's normal, also its densities along its main directions.
fn side_face(kv: &[(String, String)], normal: Option<D3>) -> Face {
    let get = |k: &str| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str());
    let scale = match (get("uaxis").and_then(axis_scale), get("vaxis").and_then(axis_scale)) {
        (Some(u), Some(v)) => Some((u, v)),
        _ => None,
    };
    let axis = |k: &str| get(k).and_then(crate::brush::parse_axis).filter(|a| a.scale != 0.0).map(|a| mul(a.dir, 1.0 / a.scale));
    let density = match (axis("uaxis"), axis("vaxis"), normal) {
        (Some(u), Some(v), Some(n)) => Some(crate::assist_space::principal_density(u, v, n)),
        _ => None,
    };
    Face { material: get("material").unwrap_or("").to_string(), scale, density }
}

fn block_faces(text: &str, faces: &mut Vec<Face>) -> Option<BlockFaces> {
    let solid = crate::brushedit::parse(text)?;
    let (_, planes) = crate::brush::solid_faces(&solid);
    let kvs = crate::brushedit::side_kvs(text);
    let first = faces.len() as u32;
    for k in 0..planes.len() {
        faces.push(kvs.get(k).map(|kv| side_face(kv, planes[k].as_ref().map(|p| p.n))).unwrap_or_else(Face::none));
    }
    Some(BlockFaces { planes: planes.iter().map(|p| p.as_ref().map(|p| (p.n, p.d))).collect(), first })
}

fn decode(c: [u8; 3]) -> D3 {
    std::array::from_fn(|k| c[k] as f64 / 255.0 * 2.0 - 1.0)
}

pub fn face_map(f: &Frame, scene: &Scene, view: &View, texts: &HashMap<u64, String>) -> FaceMap {
    let mut faces = Vec::new();
    let mut blocks: HashMap<u32, Option<BlockFaces>> = HashMap::new();
    let mut patches: HashMap<u32, u32> = HashMap::new();
    let mut out = vec![NONE; f.obj.len()];
    for i in 0..f.obj.len() {
        let n = f.obj[i];
        let Some(o) = scene.obj(n) else { continue };
        match o.kind {
            "block" => {
                let bf = blocks.entry(n).or_insert_with(|| texts.get(&o.id).and_then(|t| block_faces(t, &mut faces)));
                let Some(bf) = bf else { continue };
                let (x, y) = ((i as u32 % f.w) as f64 + 0.5, (i as u32 / f.w) as f64 + 0.5);
                let (o3, d) = view.ray(x, y);
                let p = add(o3, mul(d, f.t[i] as f64));
                let nn = decode(f.n[i]);
                let best = bf
                    .planes
                    .iter()
                    .enumerate()
                    .filter_map(|(k, pl)| pl.map(|pl| (k, pl)))
                    .filter(|(_, pl)| dot(pl.0, nn).abs() > 0.95)
                    .map(|(k, pl)| (k, (dot(pl.0, p) - pl.1).abs()))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((k, _)) = best {
                    out[i] = bf.first + k as u32;
                }
            }
            "terrain" => {
                let k = *patches.entry(n).or_insert_with(|| {
                    let side = o.side.unwrap_or(0);
                    let mut face = texts
                        .get(&o.id)
                        .and_then(|t| {
                            // the texture lies on the flat side the ground was raised from
                            let normal = crate::brushedit::parse(t).and_then(|s| crate::brush::solid_faces(&s).1.get(side).and_then(|p| p.as_ref().map(|p| p.n)));
                            crate::brushedit::side_kvs(t).get(side).map(|kv| side_face(kv, normal))
                        })
                        .unwrap_or_else(Face::none);
                    if let Some(m) = &o.material {
                        face.material = m.clone();
                    }
                    faces.push(face);
                    (faces.len() - 1) as u32
                });
                out[i] = k;
            }
            _ => {}
        }
    }
    FaceMap { face: out, faces }
}

const BG: [u8; 3] = [28, 30, 34];
/// Towards the light of the shaded passes, Source axes: from above, a little east and north.
const SUN: D3 = [0.4472, 0.2981, 0.8433];

fn light(n: D3) -> f64 {
    (0.5 + 0.5 * dot(n, SUN)).clamp(0.28, 1.0)
}

fn shade(c: [u8; 3], l: f64) -> [u8; 3] {
    c.map(|v| (v as f64 * l).round().clamp(0.0, 255.0) as u8)
}

fn mix(a: [u8; 3], b: [u8; 3], k: f64) -> [u8; 3] {
    std::array::from_fn(|i| (a[i] as f64 * (1.0 - k) + b[i] as f64 * k).round() as u8)
}

fn hsv(h: f64, s: f64, v: f64) -> [u8; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0).round() as u8, ((g + m) * 255.0).round() as u8, ((b + m) * 255.0).round() as u8]
}

fn is_tool(m: &str) -> bool {
    m.to_ascii_lowercase().starts_with("tools/")
}

/// A flat colour per material: the same material always the same colour, tool textures by what they do.
pub fn material_color(m: &str) -> [u8; 3] {
    let l = m.to_ascii_lowercase();
    if l.contains("clip") && l.starts_with("tools/") {
        return [210, 70, 210];
    }
    if l.contains("trigger") {
        return [240, 160, 40];
    }
    if l.contains("skybox") {
        return [110, 160, 230];
    }
    if l.starts_with("tools/") {
        return [125, 125, 132];
    }
    if l.contains("water") {
        return [70, 120, 210];
    }
    let h = l.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    hsv((h % 360) as f64, 0.28 + (h >> 20 & 7) as f64 * 0.02, 0.84)
}

fn kind_color(o: &av::Obj) -> [u8; 3] {
    match (o.kind, o.tag) {
        ("terrain", _) => [125, 150, 95],
        (_, "box") => [200, 90, 90],
        (_, "model" | "nonsolid") => [205, 170, 125],
        _ => [180, 180, 180],
    }
}

/// Colours of the collision pass by what an object does to a player.
pub const COLLISION: [(&str, [u8; 3], &str); 11] = [
    ("solid", [165, 165, 165], "block, solid"),
    ("nodraw", [120, 100, 160], "block not drawn in the game (nodraw, invisible, sky textures), still a wall"),
    ("clip", [225, 70, 225], "invisible wall (clip block)"),
    ("passable", [150, 215, 225], "block a player walks through (func_illusionary, npc clip and the like)"),
    ("trigger", [245, 180, 40], "trigger zone, passes through"),
    ("water", [70, 130, 230], "water, swims through"),
    ("ground", [120, 150, 90], "terrain, solid"),
    ("model", [235, 125, 45], "model, solid, drawn as its collision hulls (.phy)"),
    ("unknown", [230, 40, 40], "model that collides, but its collision shape is unknown (no .phy): drawn as its mesh, the game may differ"),
    ("nonsolid", [110, 205, 120], "model without collision (solid 0, debris, ragdoll)"),
    ("box", [95, 95, 95], "thing without a model (light, spawn…): no collision"),
];

fn tag_color(tag: &str) -> [u8; 3] {
    COLLISION.iter().find(|c| c.0 == tag).map_or([165, 165, 165], |c| c.1)
}

/// Texel density colour: 1 texel per unit (scale 1) blue, 4 (scale 0.25, the usual) green, 16 (scale 0.0625) red.
pub fn texel_color(texels_per_unit: f64) -> [u8; 3] {
    const STOPS: [[f64; 3]; 5] = [[40.0, 80.0, 230.0], [40.0, 200.0, 220.0], [60.0, 200.0, 70.0], [235.0, 215.0, 50.0], [230.0, 50.0, 40.0]];
    let x = (texels_per_unit.max(1e-6).log2() / 4.0).clamp(0.0, 1.0) * 4.0;
    let i = (x.floor() as usize).min(3);
    let k = x - i as f64;
    std::array::from_fn(|c| (STOPS[i][c] * (1.0 - k) + STOPS[i + 1][c] * k).round() as u8)
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// One quality pass of a traced frame.
pub fn paint(pass: &str, f: &Frame, scene: &Scene, _view: &View, fm: &FaceMap, qa: &Qa) -> RgbImage {
    let mut img = RgbImage::from_pixel(f.w, f.h, Rgb(BG));
    let mat: Vec<[u8; 3]> = fm.faces.iter().map(|x| material_color(&x.material)).collect();
    let tex: Vec<[u8; 3]> = fm
        .faces
        .iter()
        .map(|x| match x.worst_density() {
            _ if is_tool(&x.material) => [70, 70, 70],
            Some(d) => texel_color(d),
            None => [110, 110, 110],
        })
        .collect();
    let focus = qa.only.as_ref().filter(|o| !o.ids.is_empty());
    for (i, px) in img.pixels_mut().enumerate() {
        let Some(o) = scene.obj(f.obj[i]) else { continue };
        let l = light(decode(f.n[i]));
        let face = fm.face.get(i).copied().unwrap_or(NONE);
        let c = match pass {
            "collision" => shade(tag_color(o.tag), l),
            "overlaps" => shade(if qa.over.contains(&o.id) { [235, 55, 45] } else { [175, 175, 175] }, l),
            "texel" => shade(if face == NONE { [110, 110, 110] } else { tex[face as usize] }, 0.65 + 0.35 * l),
            _ => {
                let c = shade(if face == NONE { kind_color(o) } else { mat[face as usize] }, l);
                match focus {
                    Some(fo) if !fo.ids.contains(&o.id) && !o.entity.is_some_and(|e| fo.ids.contains(&e)) => mix(c, [215, 215, 215], 0.55),
                    _ => c,
                }
            }
        };
        *px = Rgb(c);
    }
    if pass == "wire" {
        edges(&mut img, f, fm);
    }
    img
}

/// Dark lines where the object, the face or the distance changes from one pixel to the next.
fn edges(img: &mut RgbImage, f: &Frame, fm: &FaceMap) {
    let (w, h) = (f.w as usize, f.h as usize);
    let differs = |a: usize, b: usize| {
        if f.obj[a] != f.obj[b] {
            return true;
        }
        if f.obj[a] == 0 {
            return false;
        }
        let (fa, fb) = (fm.face[a], fm.face[b]);
        if fa != NONE && fb != NONE {
            return fa != fb;
        }
        let (ta, tb) = (f.t[a] as f64, f.t[b] as f64);
        (ta - tb).abs() > 0.04 * ta.min(tb) + 1.0 || dot(decode(f.n[a]), decode(f.n[b])) < 0.75
    };
    let mut mark = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if (x + 1 < w && differs(i, i + 1)) || (y + 1 < h && differs(i, i + w)) {
                mark[i] = true;
            }
        }
    }
    for (i, m) in mark.iter().enumerate() {
        if *m {
            img.put_pixel((i % w) as u32, (i / w) as u32, Rgb([18, 18, 22]));
        }
    }
}

/// How to read a quality pass, for the reply.
pub fn pass_info(pass: &str) -> Value {
    match pass {
        "shaded" => json!({"decode": "geometry without textures: one flat colour per material (the same material, the same colour; tool textures: clip magenta, trigger orange, nodraw grey, sky light blue; water blue), terrain green, models tan, things without a model red; lit by a fixed light from above. In an isolated picture the objects around the isolated ones are washed out."}),
        "wire" => json!({"decode": "as shaded, with dark lines on every face edge and object outline"}),
        "collision" => json!({"decode": "what a player bumps into, by colour; see legend. Clips and triggers are drawn only with helpers on (the default).",
            "legend": COLLISION.iter().map(|c| json!({"tag": c.0, "color": hex(c.1), "means": c.2})).collect::<Vec<_>>()}),
        "overlaps" => json!({"decode": "red: objects that overlap another one (pairs in overlaps[], as check_collisions finds them); grey: the rest. Where they were looked for and whether the list is complete: overlaps_search"}),
        "texel" => json!({"decode": "texture density of block and terrain faces, texels per Source unit along the face's own two main directions: the colour shows the one farther from the usual 4 (scale 0.25), so a face stretched one way shows its stretch; dark: tool textures; grey: models and unknown",
            "legend": ([0.5f64, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0].iter().map(|d| json!({"texels_per_unit": d, "scale": 1.0 / d, "color": hex(texel_color(*d))})).collect::<Vec<_>>())}),
        _ => json!({}),
    }
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct IsoSpec {
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub margin: Option<f64>,
}

/// `isolate`: true keeps the command's own target, or a list of ids with a margin.
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum IsoArg {
    On(bool),
    Spec(IsoSpec),
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct InspectReq {
    /// One object's id; `id` itself is the request number of the control port and the link.
    #[serde(default, rename = "object")]
    pub id: Option<u64>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub views: Option<Vec<String>>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub pitch: Option<f32>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<IsoArg>,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub files: bool,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct LookAtReq {
    /// One object's id; `id` itself is the request number of the control port and the link.
    #[serde(default, rename = "object")]
    pub id: Option<u64>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    #[serde(default)]
    pub point: Option<[f32; 3]>,
    #[serde(default)]
    pub from: Option<[f32; 3]>,
    #[serde(default)]
    pub distance: Option<f32>,
    #[serde(default)]
    pub yaw: Option<f32>,
    #[serde(default)]
    pub pitch: Option<f32>,
    #[serde(default)]
    pub fov: Option<f32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<IsoArg>,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub objects: Option<bool>,
    #[serde(default)]
    pub move_user_view: bool,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct FlyToReq {
    pub pos: [f32; 3],
    /// [pitch, yaw] or [pitch, yaw, roll]; roll is not used.
    #[serde(default)]
    pub angles: Option<Vec<f32>>,
    #[serde(default)]
    pub look_at: Option<LookAt>,
    #[serde(default)]
    pub fov: Option<f32>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<Isolate>,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub objects: Option<bool>,
    #[serde(default)]
    pub move_user_view: bool,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct AreaReq {
    /// [x, y] or [x, y, z]; without z the map's height range.
    #[serde(default)]
    pub min: Option<Vec<f64>>,
    #[serde(default)]
    pub max: Option<Vec<f64>>,
    #[serde(default)]
    pub tiles: Option<u32>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub units_per_px: Option<f64>,
    #[serde(default)]
    pub obliques: Option<bool>,
    #[serde(default)]
    pub oblique_size: Option<u32>,
    #[serde(default)]
    pub grid: Option<f64>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<IsoArg>,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub files: bool,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct TopReq {
    #[serde(default)]
    pub min: Option<Vec<f64>>,
    #[serde(default)]
    pub max: Option<Vec<f64>>,
    #[serde(default)]
    pub grid: Option<f64>,
    #[serde(default)]
    pub labels: Option<bool>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub units_per_px: Option<f64>,
    #[serde(default)]
    pub tiles: Option<u32>,
    #[serde(default)]
    pub max_objects: Option<usize>,
    #[serde(default)]
    pub isolate: Option<IsoArg>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct WalkReq {
    #[serde(default)]
    pub points: Option<Vec<[f32; 3]>>,
    #[serde(default)]
    pub from: Option<[f32; 3]>,
    #[serde(default)]
    pub to: Option<[f32; 3]>,
    #[serde(default)]
    pub eye: Option<f32>,
    #[serde(default)]
    pub step: Option<f32>,
    #[serde(default)]
    pub ground: Option<bool>,
    #[serde(default)]
    pub pitch: Option<f32>,
    #[serde(default)]
    pub fov: Option<f32>,
    #[serde(default)]
    pub size: Option<u32>,
    #[serde(default)]
    pub passes: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<Isolate>,
    #[serde(default)]
    pub look: Option<String>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub files: bool,
    #[serde(default)]
    pub dir: Option<PathBuf>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct RayReq {
    pub from: [f32; 3],
    #[serde(default)]
    pub dir: Option<[f32; 3]>,
    #[serde(default)]
    pub to: Option<[f32; 3]>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub max_hits: Option<usize>,
    #[serde(default)]
    pub helpers: Option<bool>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    #[serde(default)]
    pub isolate: Option<Isolate>,
}

#[derive(Debug, Clone)]
pub enum LookCmd {
    Inspect(InspectReq),
    LookAt(LookAtReq),
    FlyTo(FlyToReq),
    Area(AreaReq),
    Top(TopReq),
    Walk(WalkReq),
    Ray(RayReq),
}

// ------------------------------------------------------------------------------------------ plans

/// One picture of a command, or one ray step.
struct Sub {
    pick: bool,
    req: VisionReq,
    key: String,
    caption: String,
}

enum Layout {
    Sheet { cols: u32 },
    /// Top tiles stitched edge to edge, with a coordinate frame: `x0`, `y0` the top-left corner in Source.
    Tiles { nx: u32, ny: u32, tw: u32, th: u32, x0: f64, y0: f64, upp: f64, grid: Option<f64> },
}

struct Group {
    key: &'static str,
    subs: Vec<usize>,
    layout: Layout,
}

struct RayRun {
    all: bool,
    max_hits: usize,
}

enum Shape {
    /// One picture: its reply is the answer.
    Single { move_view: bool },
    Sheets { groups: Vec<Group>, objects: Option<usize> },
    Ray(RayRun),
}

struct Out {
    dir: Option<PathBuf>,
    name: Option<String>,
    overwrite: bool,
    inline: bool,
    files: bool,
}

struct Plan {
    subs: Vec<Sub>,
    shape: Shape,
    head: Value,
    passes: Vec<String>,
    out: Out,
    /// The target whose views are checked for a wall between the camera and it.
    occl: Option<(Vec<u64>, D3, D3)>,
}

/// Longest side of one picture of a series, and of a sheet's stitched top view.
const MAX_CELL: u32 = 1024;
const MAX_SHEET: u32 = 4096;
const MAX_FRAMES: usize = 32;

fn passes_of(p: &Option<Vec<String>>, default: &str) -> Result<Vec<String>, String> {
    let v = p.clone().unwrap_or_else(|| vec![default.to_string()]);
    if v.is_empty() {
        return Err("passes is empty".into());
    }
    if let Some(bad) = v.iter().find(|s| !av::PASSES.contains(&s.as_str())) {
        return Err(format!("passes: unknown {bad:?}; {}", av::PASSES.join(", ")));
    }
    let mut seen = HashSet::new();
    Ok(v.into_iter().filter(|s| seen.insert(s.clone())).collect())
}

fn iso_of(a: &Option<IsoArg>, own: &[u64]) -> Result<Option<Isolate>, String> {
    Ok(match a {
        None | Some(IsoArg::On(false)) => None,
        Some(IsoArg::On(true)) if own.is_empty() => return Err("isolate: true needs the command's ids; give isolate {ids: [...]}".into()),
        Some(IsoArg::On(true)) => Some(Isolate { ids: own.to_vec(), ..Default::default() }),
        Some(IsoArg::Spec(s)) => Some(Isolate { ids: s.ids.clone().unwrap_or_else(|| own.to_vec()), margin: s.margin, ..Default::default() }),
    })
}

fn out_of(dir: &Option<PathBuf>, name: &Option<String>, overwrite: bool, inline: bool, files: bool) -> Result<Out, String> {
    if let Some(n) = name.as_ref().filter(|n| !av::safe_name(n)) {
        return Err(format!("name {n:?}: up to 64 letters, digits, _ - and single dots inside"));
    }
    if let Some(d) = dir.as_ref().filter(|d| !d.is_dir()) {
        return Err(format!("{}: folder does not exist", d.display()));
    }
    Ok(Out { dir: dir.clone(), name: name.clone(), overwrite, inline, files })
}

fn ids_of(id: Option<u64>, ids: &Option<Vec<u64>>) -> Vec<u64> {
    let mut v: Vec<u64> = id.into_iter().chain(ids.iter().flatten().copied()).collect();
    let mut seen = HashSet::new();
    v.retain(|x| seen.insert(*x));
    v
}

fn union_box(world: &World, ids: &[u64]) -> Result<(D3, D3), String> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for id in ids {
        let b = av::any_box(world, *id).ok_or_else(|| format!("no object {id}"))?;
        lo = std::array::from_fn(|k| lo[k].min(b.0[k]));
        hi = std::array::from_fn(|k| hi[k].max(b.1[k]));
    }
    Ok((lo, hi))
}

fn box_json(lo: D3, hi: D3) -> Value {
    json!({"min": r2v(lo), "max": r2v(hi), "center": r2v(mul(add(lo, hi), 0.5)), "size": r2v(sub(hi, lo))})
}

/// Compass names of the inspect views: the side the camera stands on, degrees from east towards north.
const COMPASS: [(&str, f64); 8] = [("e", 0.0), ("ne", 45.0), ("n", 90.0), ("nw", 135.0), ("w", 180.0), ("sw", 225.0), ("s", 270.0), ("se", 315.0)];
const DEFAULT_VIEWS: [&str; 9] = ["n", "ne", "e", "se", "s", "sw", "w", "nw", "top"];

fn plan_inspect(world: &World, r: InspectReq) -> Result<Plan, String> {
    let ids = ids_of(r.id, &r.ids);
    if ids.is_empty() {
        return Err("give object or ids".into());
    }
    let (lo, hi) = union_box(world, &ids)?;
    let passes = passes_of(&r.passes, "color")?;
    let size = r.size.unwrap_or(384).clamp(64, MAX_CELL);
    let pitch = r.pitch.unwrap_or(25.0).clamp(-89.0, 89.0);
    let isolate = iso_of(&r.isolate, &ids)?;
    let names: Vec<String> = r.views.clone().unwrap_or_else(|| DEFAULT_VIEWS.iter().map(|s| s.to_string()).collect());
    if names.is_empty() || names.len() > 16 {
        return Err("views: 1 to 16 names".into());
    }
    let base = VisionReq { look_at: Some(LookAt { ids: Some(ids.clone()), ..Default::default() }), passes: Some(passes.clone()), look: r.look.clone(), helpers: r.helpers, isolate, ..Default::default() };
    let mut subs = Vec::new();
    for n in &names {
        let mut q = base.clone();
        let caption = if n == "top" {
            q.ortho = Some(av::Ortho::Named("top".into()));
            q.width = Some(size);
            "TOP (UP = NORTH)".to_string()
        } else {
            let az = COMPASS.iter().find(|c| c.0 == n).ok_or_else(|| format!("views: unknown {n:?}; n, ne, e, se, s, sw, w, nw, top"))?.1;
            let yaw = (az + 180.0) % 360.0;
            q.ang = Some([pitch, yaw as f32]);
            q.width = Some(size);
            q.height = Some(size * 3 / 4);
            format!("FROM {} YAW {}", n.to_uppercase(), yaw)
        };
        subs.push(Sub { pick: false, req: q, key: n.clone(), caption });
    }
    let cols = (subs.len() as f64).sqrt().ceil() as u32;
    let groups = vec![Group { key: "views", subs: (0..subs.len()).collect(), layout: Layout::Sheet { cols } }];
    let mut head = json!({"ids": ids, "box": box_json(lo, hi)});
    head["pitch"] = json!(pitch);
    let occl = base.isolate.is_none().then(|| (ids.clone(), lo, hi));
    Ok(Plan { subs, shape: Shape::Sheets { groups, objects: None }, head, passes, out: out_of(&r.dir, &r.name, r.overwrite, r.inline, r.files)?, occl })
}

fn single(q: VisionReq, move_view: bool, head: Value) -> Plan {
    let passes = q.passes.clone().unwrap_or_default();
    Plan { subs: vec![Sub { pick: false, req: q, key: "view".into(), caption: String::new() }], shape: Shape::Single { move_view }, head, passes, out: Out { dir: None, name: None, overwrite: false, inline: false, files: false }, occl: None }
}

fn plan_look_at(world: &World, r: LookAtReq) -> Result<Plan, String> {
    let ids = ids_of(r.id, &r.ids);
    let target = match (ids.is_empty(), r.point) {
        (false, None) => LookAt { ids: Some(ids.clone()), ..Default::default() },
        (true, Some(p)) => LookAt { point: Some(p), ..Default::default() },
        (false, Some(_)) => return Err("give object/ids or point, not both".into()),
        (true, None) => return Err("give object, ids or point".into()),
    };
    if !ids.is_empty() {
        union_box(world, &ids)?;
    }
    if r.from.is_some() && (r.distance.is_some() || r.yaw.is_some() || r.pitch.is_some()) {
        return Err("give from, or distance/yaw/pitch, not both".into());
    }
    let passes = passes_of(&r.passes, "color")?;
    let mut q = VisionReq {
        look_at: Some(target),
        fov: r.fov,
        width: r.width,
        height: r.height,
        passes: Some(passes),
        look: r.look.clone(),
        helpers: r.helpers,
        objects: r.objects,
        isolate: iso_of(&r.isolate, &ids)?,
        dir: r.dir.clone(),
        name: r.name.clone(),
        overwrite: r.overwrite,
        inline: r.inline,
        ..Default::default()
    };
    match r.from {
        Some(f) => q.pos = Some(f),
        None => {
            q.ang = Some([r.pitch.unwrap_or(25.0), r.yaw.unwrap_or(45.0)]);
            q.dist = r.distance;
        }
    }
    Ok(single(q, r.move_user_view, json!({})))
}

fn plan_fly_to(r: FlyToReq) -> Result<Plan, String> {
    let passes = passes_of(&r.passes, "color")?;
    let ang = match &r.angles {
        None => None,
        Some(a) if a.len() == 2 || a.len() == 3 => Some([a[0], a[1]]),
        Some(_) => return Err("angles: [pitch, yaw] or [pitch, yaw, roll]".into()),
    };
    if ang.is_some() == r.look_at.is_some() {
        return Err("give angles or look_at".into());
    }
    let q = VisionReq {
        pos: Some(r.pos),
        ang,
        look_at: r.look_at.clone(),
        fov: r.fov,
        width: r.width,
        height: r.height,
        passes: Some(passes),
        look: r.look.clone(),
        helpers: r.helpers,
        objects: r.objects,
        isolate: r.isolate.clone(),
        dir: r.dir.clone(),
        name: r.name.clone(),
        overwrite: r.overwrite,
        inline: r.inline,
        ..Default::default()
    };
    Ok(single(q, r.move_user_view, json!({})))
}

/// A box from [x, y(, z)] corners; a missing height is the map's.
fn area_box(world: &World, min: &Option<Vec<f64>>, max: &Option<Vec<f64>>) -> Result<(D3, D3), String> {
    let map = av::map_box(world);
    let (a, b) = match (min, max) {
        (Some(a), Some(b)) => (a, b),
        (None, None) => return map.ok_or_else(|| "the map is empty".to_string()),
        _ => return Err("give both min and max, or neither for the whole map".into()),
    };
    if !(2..=3).contains(&a.len()) || a.len() != b.len() {
        return Err("min and max: [x, y] or [x, y, z] each".into());
    }
    let (zl, zh) = match (a.get(2), b.get(2)) {
        (Some(x), Some(y)) => (*x, *y),
        _ => map.map_or((-1024.0, 4096.0), |m| (m.0[2], m.1[2])),
    };
    let lo = [a[0].min(b[0]), a[1].min(b[1]), zl.min(zh)];
    let hi = [a[0].max(b[0]), a[1].max(b[1]), zl.max(zh)];
    if hi[0] - lo[0] < 1.0 || hi[1] - lo[1] < 1.0 {
        return Err("the area is empty across x or y".into());
    }
    Ok((lo, hi))
}

/// The tiles of a top view: `nx` x `ny` tiles of `tw` x `th` pixels at `upp` units per pixel, the top-left
/// corner of the first at Source (`x0`, `y0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    pub nx: u32,
    pub ny: u32,
    pub tw: u32,
    pub th: u32,
    pub upp: f64,
    pub x0: f64,
    pub y0: f64,
}

/// Tiles of a top view of a box, each small enough for one picture as the renderer makes it: at most
/// `MAX_CELL` a side, and within its pixel limits for `passes` passes (traced or not). The split is chosen
/// before any camera, so every tile is drawn at exactly the scale and place the sheet's grid assumes.
pub fn tiling(lo: D3, hi: D3, size: Option<u32>, upp: Option<f64>, tiles: Option<u32>, passes: usize, traced: bool) -> Result<Tiling, String> {
    let (wx, wy) = (hi[0] - lo[0], hi[1] - lo[1]);
    let span = wx.max(wy);
    let size = size.unwrap_or(tiles.map_or(1024, |n| n * 1024)).clamp(64, MAX_SHEET);
    let upp = upp.filter(|u| *u > 0.0 && u.is_finite()).unwrap_or(span / size as f64);
    let (aw, ah) = ((wx / upp).ceil() as u32, (wy / upp).ceil() as u32);
    if aw > MAX_SHEET || ah > MAX_SHEET {
        return Err(format!("{aw}x{ah} px at {} units per px: over {MAX_SHEET} px a side; raise units_per_px or narrow the area", r2(upp)));
    }
    let side = MAX_CELL.min(av::MAX_SIDE);
    let mut px = av::MAX_PX / passes.max(1) as u64;
    if traced {
        px = px.min(av::MAX_TRACE_PX);
    }
    let want = tiles.unwrap_or(1).max(1);
    let (mut nx, mut ny) = (want.max(aw.div_ceil(side)), want.max(ah.div_ceil(side)));
    while aw.div_ceil(nx).max(16) as u64 * ah.div_ceil(ny).max(16) as u64 > px {
        if aw.div_ceil(nx) >= ah.div_ceil(ny) { nx += 1 } else { ny += 1 }
    }
    if nx > 8 || ny > 8 {
        return Err(format!("the plan needs {nx}x{ny} tiles, over 8 a side; raise units_per_px, narrow the area or use fewer passes"));
    }
    Ok(Tiling { nx, ny, tw: aw.div_ceil(nx).max(16), th: ah.div_ceil(ny).max(16), upp, x0: lo[0], y0: hi[1] })
}

impl Tiling {
    /// The orthographic camera of tile (i, j), counted from the top-left; its picture's top-left corner is
    /// (x0 + i*tw*upp, y0 - j*th*upp), its scale `upp`.
    pub fn view(&self, i: u32, j: u32, zlo: f64, zhi: f64) -> View {
        let tlo = [self.x0 + (i * self.tw) as f64 * self.upp, self.y0 - ((j + 1) * self.th) as f64 * self.upp, zlo];
        let thi = [self.x0 + ((i + 1) * self.tw) as f64 * self.upp, self.y0 - (j * self.th) as f64 * self.upp, zhi];
        av::ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], tlo, thi, Some(self.upp), Some(self.tw), Some(self.th))
    }
}

struct AreaSpec {
    lo: D3,
    hi: D3,
    size: Option<u32>,
    upp: Option<f64>,
    tiles: Option<u32>,
    grid: Option<f64>,
    obliques: bool,
    oblique_size: u32,
    passes: Vec<String>,
    top_passes: Vec<String>,
    isolate: Option<Isolate>,
    look: Option<String>,
    helpers: Option<bool>,
}

fn plan_area(s: AreaSpec) -> Result<(Vec<Sub>, Vec<Group>, Value), String> {
    let (lo, hi) = (s.lo, s.hi);
    let traced = s.isolate.is_some() || s.top_passes.iter().any(|p| p != "color");
    let t = tiling(lo, hi, s.size, s.upp, s.tiles, s.top_passes.len(), traced)?;
    let (nx, ny, tw, th, upp) = (t.nx, t.ny, t.tw, t.th, t.upp);
    let mut subs = Vec::new();
    let mut origin = (t.x0, t.y0);
    for j in 0..ny {
        for i in 0..nx {
            let view = t.view(i, j, lo[2], hi[2]);
            if (i, j) == (0, 0) {
                // the sheet's mapping is read off the first tile's own camera
                let o = add(view.pos, add(mul(view.right, -(view.w as f64) * upp / 2.0), mul(view.up, view.h as f64 * upp / 2.0)));
                origin = (o[0], o[1]);
            }
            let q = VisionReq { preset: Some(view), passes: Some(s.top_passes.clone()), helpers: s.helpers, isolate: s.isolate.clone(), ..Default::default() };
            subs.push(Sub { pick: false, req: q, key: format!("top_{i}_{j}"), caption: String::new() });
        }
    }
    let mut groups = vec![Group { key: "top", subs: (0..subs.len()).collect(), layout: Layout::Tiles { nx, ny, tw, th, x0: origin.0, y0: origin.1, upp, grid: s.grid } }];
    if s.obliques {
        let first = subs.len();
        let w = s.oblique_size.clamp(64, MAX_CELL);
        for (name, yaw) in [("sw", 45.0f32), ("se", 135.0), ("ne", 225.0), ("nw", 315.0)] {
            let q = VisionReq {
                look_at: Some(LookAt { min: Some(lo.map(|v| v as f32)), max: Some(hi.map(|v| v as f32)), ..Default::default() }),
                ang: Some([40.0, yaw]),
                width: Some(w),
                height: Some(w * 5 / 8),
                passes: Some(s.passes.clone()),
                look: s.look.clone(),
                helpers: s.helpers,
                isolate: s.isolate.clone(),
                ..Default::default()
            };
            subs.push(Sub { pick: false, req: q, key: format!("from_{name}"), caption: format!("FROM {} CORNER, YAW {yaw}", name.to_uppercase()) });
        }
        groups.push(Group { key: "obliques", subs: (first..subs.len()).collect(), layout: Layout::Sheet { cols: 2 } });
    }
    let head = json!({"box": box_json(lo, hi), "top": {"tiles": [nx, ny], "tile_px": [tw, th], "units_per_px": r2(upp * 10000.0) / 10000.0}});
    Ok((subs, groups, head))
}

fn area_iso(a: &Option<IsoArg>, lo: D3, hi: D3) -> Result<Option<Isolate>, String> {
    Ok(match a {
        None | Some(IsoArg::On(false)) => None,
        Some(IsoArg::On(true)) => Some(Isolate { min: Some(lo), max: Some(hi), margin: Some(0.0), ..Default::default() }),
        Some(IsoArg::Spec(s)) => iso_of(&Some(IsoArg::Spec(s.clone())), &[])?,
    })
}

fn plan_render_area(world: &World, r: AreaReq) -> Result<Plan, String> {
    let (lo, hi) = area_box(world, &r.min, &r.max)?;
    let passes = passes_of(&r.passes, "color")?;
    let spec = AreaSpec {
        lo,
        hi,
        size: r.size,
        upp: r.units_per_px,
        tiles: r.tiles,
        grid: r.grid,
        obliques: r.obliques.unwrap_or(true),
        oblique_size: r.oblique_size.unwrap_or(640),
        top_passes: passes.clone(),
        passes: passes.clone(),
        isolate: area_iso(&r.isolate, lo, hi)?,
        look: r.look.clone(),
        helpers: r.helpers,
    };
    let (subs, groups, head) = plan_area(spec)?;
    Ok(Plan { subs, shape: Shape::Sheets { groups, objects: None }, head, passes, out: out_of(&r.dir, &r.name, r.overwrite, r.inline, r.files)?, occl: None })
}

fn plan_top_view(world: &World, r: TopReq) -> Result<Plan, String> {
    let (lo, hi) = area_box(world, &r.min, &r.max)?;
    let pass = if r.labels.unwrap_or(true) { "labels" } else { "color" };
    let passes = vec![pass.to_string()];
    let spec = AreaSpec {
        lo,
        hi,
        size: r.size,
        upp: r.units_per_px,
        tiles: r.tiles,
        grid: r.grid,
        obliques: false,
        oblique_size: 0,
        top_passes: passes.clone(),
        passes: passes.clone(),
        isolate: area_iso(&r.isolate, lo, hi)?,
        look: None,
        helpers: r.helpers,
    };
    let (subs, groups, head) = plan_area(spec)?;
    let objects = (pass == "labels").then(|| r.max_objects.unwrap_or(100));
    Ok(Plan { subs, shape: Shape::Sheets { groups, objects }, head, passes, out: out_of(&r.dir, &r.name, r.overwrite, r.inline, false)?, occl: None })
}

/// Points every `step` units along a path, with the yaw of the stretch each lies on.
pub fn walk_points(path: &[D3], step: f64, max: usize) -> Result<Vec<(D3, f64)>, String> {
    if path.len() < 2 {
        return Err("a walk needs at least two points".into());
    }
    let yaw_of = |a: D3, b: D3| (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees();
    let mut out = Vec::new();
    let mut carry = 0.0;
    let mut last_yaw = 0.0;
    for w in path.windows(2) {
        let len = dot(sub(w[1], w[0]), sub(w[1], w[0])).sqrt();
        if len < 1e-6 {
            continue;
        }
        let yaw = yaw_of(w[0], w[1]);
        last_yaw = yaw;
        let mut s = carry;
        while s < len - 1e-6 {
            out.push((add(w[0], mul(sub(w[1], w[0]), s / len)), yaw));
            if out.len() > max {
                return Err(format!("more than {max} frames: raise step"));
            }
            s += step;
        }
        carry = s - len;
    }
    if out.is_empty() {
        return Err("the path has no length".into());
    }
    out.push((*path.last().unwrap(), last_yaw));
    if out.len() > max {
        return Err(format!("more than {max} frames: raise step"));
    }
    Ok(out)
}

/// Height of the floor under a point: the first block, ground or model a player stands on below `z + 32`.
fn floor_under(world: &World, x: f64, y: f64, z: f64) -> Option<f64> {
    use bevy::math::Vec3;
    let top = z + 32.0;
    let o = Vec3::from_array(to_bevy([x, y, top]));
    let d = Vec3::NEG_Y;
    let mut best = crate::editor::cast(world, o, d, &HashSet::new(), false).map(|h| h.t as f64);
    let mut take = |t: f64| best = Some(best.map_or(t, |b: f64| b.min(t)));
    if let Some(h) = crate::disp_make::pick(world, [x, y, top], [0.0, 0.0, -1.0]) {
        take(h.2);
    }
    // models with collision, as their mesh: the game's hulls stand close around it
    let (ents, lib, doc) = (world.resource::<crate::editor::Ents>(), world.resource::<crate::assets::Lib>(), &world.resource::<crate::editor::Editor>().doc);
    let view = world.resource::<crate::editor::ViewState>();
    let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
    for (id, p) in &ents.pick {
        let Some(m) = &p.model else { continue };
        if view.hidden.contains(id) || ents.backstage.contains(id) || crate::pick::slab(o, inv, p.lo, p.hi).is_none_or(|t| t > 4096.0) {
            continue;
        }
        if !doc.get(*id).is_some_and(|e| crate::assist_space::thing_collides(e, m)) {
            continue;
        }
        let pose = ents.poses.get(id).copied().unwrap_or(crate::model::ModelPose::Rest);
        if let Some(h) = lib.models.get(m).and_then(|rt| crate::pick::ray_model(rt.bvh_for(pose), &p.world_from_local, o, d, 4096.0)) {
            take(h.t as f64);
        }
    }
    best.filter(|t| *t <= 4096.0).map(|t| top - t)
}

/// Player hull half width and standing height, Source units.
const HULL_HALF: f64 = 16.0;
const HULL_TALL: f64 = 72.0;

/// What a player standing on `floor` at (x, y) with eyes `eye` up meets: a block holding the eye (the frame
/// would be inside a wall), or else a block cutting into the hull (too cramped to stand there).
fn body_room(world: &World, x: f64, y: f64, floor: f64, eye: f64) -> (Option<u64>, Option<u64>) {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return (None, None) };
    let doc = &world.resource::<crate::editor::Editor>().doc;
    let e = [x, y, floor + eye];
    let (lo, hi) = ([x - HULL_HALF, y - HULL_HALF, floor + 1.0], [x + HULL_HALF, y + HULL_HALF, floor + HULL_TALL]);
    let (mut inside, mut cramped) = (None, None);
    let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| !i.geo.disp && !i.geo.trigger && !i.geo.water && (0..3).all(|k| i.geo.lo[k] < hi[k].max(e[k]) && i.geo.hi[k] > lo[k].min(e[k]))).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    for id in ids {
        let i = &b.info[&id];
        if b.hidden.contains(&id) || !crate::assist_space::player_kind(doc, id, false).is_some_and(|k| k.1) {
            continue;
        }
        let planes = &i.geo.planes;
        if inside.is_none() && planes.iter().all(|(n, d)| dot(*n, e) < d - 0.01) {
            inside = Some(id);
        }
        // the box is clear of a convex block when it lies wholly outside one of its faces
        let clear = planes.iter().any(|(n, d)| {
            let near: D3 = std::array::from_fn(|k| if n[k] >= 0.0 { lo[k] } else { hi[k] });
            dot(*n, near) >= d - 0.01
        });
        if cramped.is_none() && !clear {
            cramped = Some(id);
        }
    }
    (inside, cramped)
}

fn plan_walk(world: &World, r: WalkReq) -> Result<Plan, String> {
    let path: Vec<D3> = match (&r.points, r.from, r.to) {
        (Some(p), None, None) => p.iter().map(|v| d3(*v)).collect(),
        (None, Some(a), Some(b)) => vec![d3(a), d3(b)],
        _ => return Err("give points, or from and to".into()),
    };
    let step = r.step.unwrap_or(128.0) as f64;
    if !(8.0..=100000.0).contains(&step) {
        return Err("step: 8 units or more".into());
    }
    let eye = r.eye.unwrap_or(64.0) as f64;
    let pts = walk_points(&path, step, MAX_FRAMES)?;
    let passes = passes_of(&r.passes, "color")?;
    let w = r.size.unwrap_or(480).clamp(64, MAX_CELL);
    let pitch = r.pitch.unwrap_or(0.0).clamp(-89.0, 89.0);
    let mut subs = Vec::new();
    let mut frames = Vec::new();
    let (mut lost, mut walled, mut tight) = (0, 0, 0);
    for (k, (p, yaw)) in pts.iter().enumerate() {
        let floor = if r.ground.unwrap_or(true) { floor_under(world, p[0], p[1], p[2]) } else { None };
        if r.ground.unwrap_or(true) && floor.is_none() {
            lost += 1;
        }
        let eye_at = [p[0], p[1], floor.unwrap_or(p[2]) + eye];
        let yaw = (yaw * 10.0).round() / 10.0;
        let (inside, cramped) = body_room(world, p[0], p[1], floor.unwrap_or(p[2]), eye);
        if let Some(id) = inside {
            walled += 1;
            frames.push(json!({"frame": k + 1, "eye": r2v(eye_at), "floor": floor.map(r2), "skipped": format!("the eye is inside block {id}: no picture")}));
            continue;
        }
        let q = VisionReq {
            pos: Some(eye_at.map(|v| v as f32)),
            ang: Some([pitch, yaw as f32]),
            fov: Some(r.fov.unwrap_or(90.0)),
            width: Some(w),
            height: Some(w * 9 / 16),
            passes: Some(passes.clone()),
            look: r.look.clone(),
            helpers: r.helpers,
            isolate: r.isolate.clone(),
            ..Default::default()
        };
        let caption = format!("{} ({}, {}, {}) YAW {}", k + 1, eye_at[0].round(), eye_at[1].round(), eye_at[2].round(), yaw);
        let mut fr = json!({"frame": k + 1, "eye": r2v(eye_at), "ang": [pitch, yaw], "floor": floor.map(r2)});
        if let Some(id) = cramped {
            tight += 1;
            fr["cramped"] = json!(format!("block {id} cuts into a standing player's body here"));
        }
        frames.push(fr);
        subs.push(Sub { pick: false, req: q, key: format!("frame{}", k + 1), caption });
    }
    if subs.is_empty() {
        return Err("every frame of the walk is inside a wall".into());
    }
    let cols = (subs.len() as u32).min(4);
    let groups = vec![Group { key: "frames", subs: (0..subs.len()).collect(), layout: Layout::Sheet { cols } }];
    let mut head = json!({"frames": frames, "step": step, "eye": eye});
    let mut notes = Vec::new();
    if lost > 0 {
        notes.push(format!("{lost} frames found no floor under them and stay at the path's height + eye"));
    }
    if walled > 0 {
        notes.push(format!("{walled} frames have the eye inside a wall and were left out (frames[].skipped)"));
    }
    if tight > 0 {
        notes.push(format!("{tight} frames have no room for a standing player (frames[].cramped)"));
    }
    if !notes.is_empty() {
        head["notes"] = json!(notes);
    }
    Ok(Plan { subs, shape: Shape::Sheets { groups, objects: None }, head, passes, out: out_of(&r.dir, &r.name, r.overwrite, r.inline, r.files)?, occl: None })
}

impl RayRun {
    /// The answer from the traced surfaces, nearest first: the first one, and with `all` up to `max_hits`.
    fn answer(&self, head: &Value, v: &Value) -> Value {
        let hits: Vec<Value> = v["hits"].as_array().cloned().unwrap_or_default();
        let mut out = head.clone();
        out["hit"] = json!(!hits.is_empty());
        out["first"] = hits.first().cloned().unwrap_or(Value::Null);
        // a ray that starts inside something meets its way out first
        if hits.first().is_some_and(|h| h["enter"] == false) {
            out["starts_inside"] = json!(hits[0]["id"]);
        }
        if self.all {
            out["hits_total"] = json!(hits.len());
            out["hits"] = json!(hits.into_iter().take(self.max_hits).collect::<Vec<_>>());
        }
        out
    }
}

fn plan_ray(r: RayReq) -> Result<Plan, String> {
    let o = d3(r.from);
    let (d, max) = match (r.dir, r.to) {
        (Some(d), None) => (d3(d), 60000.0),
        (None, Some(t)) => {
            let v = sub(d3(t), o);
            (v, dot(v, v).sqrt())
        }
        _ => return Err("give dir or to".into()),
    };
    let l = dot(d, d).sqrt();
    if l < 1e-9 {
        return Err("the ray has no direction".into());
    }
    let d = mul(d, 1.0 / l);
    let q = VisionReq { helpers: r.helpers, layers: r.layers.clone(), isolate: r.isolate.clone(), ray: Some(av::RaySpec { o, d, max }), ..Default::default() };
    let run = RayRun { all: r.all, max_hits: r.max_hits.unwrap_or(16).clamp(1, 64) };
    let head = json!({"from": r2v(o), "dir": [r2(d[0] * 1e4) / 1e4, r2(d[1] * 1e4) / 1e4, r2(d[2] * 1e4) / 1e4], "max_distance": r2(max)});
    Ok(Plan { subs: vec![Sub { pick: true, req: q, key: "ray".into(), caption: String::new() }], shape: Shape::Ray(run), head, passes: Vec::new(), out: Out { dir: None, name: None, overwrite: false, inline: false, files: false }, occl: None })
}

fn plan_of(world: &World, c: LookCmd) -> Result<Plan, String> {
    match c {
        LookCmd::Inspect(r) => plan_inspect(world, r),
        LookCmd::LookAt(r) => plan_look_at(world, r),
        LookCmd::FlyTo(r) => plan_fly_to(r),
        LookCmd::Area(r) => plan_render_area(world, r),
        LookCmd::Top(r) => plan_top_view(world, r),
        LookCmd::Walk(r) => plan_walk(world, r),
        LookCmd::Ray(r) => plan_ray(r),
    }
}

// ------------------------------------------------------------------------------------------ running

/// Commands waiting behind the one being made.
const MAX_WAITING: usize = 4;
/// All pictures of one series (pixels times passes), and one sheet put together from them.
const MAX_SERIES_PX: u64 = 48_000_000;
const MAX_SHEET_PX: u64 = 24_000_000;
const MAP_CHANGED: &str = "the map changed during the series (another map or tab, an edit, the map closed); nothing was finished, ask again";

#[derive(Resource, Default)]
pub struct Looks {
    waiting: VecDeque<(LookCmd, Pending)>,
    run: Option<Run>,
    count: u32,
    /// Sheets being put together on a background thread: one series at a time.
    composing: Option<Composing>,
}

struct Composing {
    done: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    bind: Bind,
}

/// The map and link a series was asked for. Every picture of it, its sheets and a move of the person's view
/// belong to that one opening of the map, at that revision, over that connection.
#[derive(Clone)]
struct Bind {
    opened: u64,
    loaded_at: Option<Instant>,
    revision: u64,
    assist: Option<crate::assist::Origin>,
}

impl Bind {
    fn now(world: &World, assist: Option<crate::assist::Origin>) -> Option<Bind> {
        let ed = world.get_resource::<crate::editor::Editor>()?;
        Some(Bind { opened: ed.doc.opened, loaded_at: world.resource::<crate::Loaded>().at, revision: ed.revision, assist })
    }

    fn check(&self, world: &World) -> Result<(), String> {
        if self.assist.as_ref().is_some_and(|o| !crate::assist::link_alive(o)) {
            return Err("the assistant was disconnected during the series".into());
        }
        match Bind::now(world, None) {
            Some(b) if b.opened == self.opened && b.loaded_at == self.loaded_at && b.revision == self.revision && !world.contains_resource::<crate::app::NoMap>() => Ok(()),
            _ => Err(MAP_CHANGED.into()),
        }
    }
}

struct Run {
    p: Pending,
    plan: Plan,
    next: usize,
    rx: Option<Mutex<mpsc::Receiver<ActionResult>>>,
    got: Vec<Value>,
    tmp: PathBuf,
    retry_at: Option<Instant>,
    n: u32,
    bind: Bind,
}

fn answer(p: Pending, r: ActionResult) {
    if let Some(tx) = p.reply {
        let _ = tx.send(r);
    }
}

pub fn request(world: &mut World, c: LookCmd, p: Pending) {
    let mut v = world.get_resource_or_insert_with(Looks::default);
    if v.waiting.len() >= MAX_WAITING {
        answer(p, Err("busy: other views are waiting; try again shortly".into()));
        return;
    }
    v.waiting.push_back((c, p));
}

pub fn busy(world: &World) -> bool {
    world.get_resource::<Looks>().is_some_and(|v| v.run.is_some() || !v.waiting.is_empty() || v.composing.is_some())
}

/// Every frame, from the action runner.
pub fn tick(world: &mut World) {
    if !world.contains_resource::<Looks>() {
        return;
    }
    let composing = world.resource::<Looks>().composing.as_ref().map(|c| (c.done.load(Ordering::Relaxed), c.bind.check(world).is_err()));
    match composing {
        Some((true, _)) => world.resource_mut::<Looks>().composing = None,
        // the sheets of a map that is gone are not finished
        Some((false, true)) => world.resource::<Looks>().composing.as_ref().unwrap().cancel.store(true, Ordering::Relaxed),
        _ => {}
    }
    let mut run = world.resource_mut::<Looks>().run.take();
    if run.is_none() {
        let ready = world.resource::<crate::Loaded>().done && world.contains_resource::<crate::editor::Editor>();
        let next = if ready { world.resource_mut::<Looks>().waiting.pop_front() } else { None };
        if let Some((c, p)) = next {
            run = start(world, c, p);
        }
    }
    let left = run.and_then(|r| step(world, r));
    world.resource_mut::<Looks>().run = left;
}

/// Pixels of one picture of a series as asked for; an orthographic picture of a box at most square.
fn sub_px(q: &VisionReq) -> u64 {
    if let Some(v) = &q.preset {
        return v.w as u64 * v.h as u64;
    }
    if q.ray.is_some() {
        return 0;
    }
    let w = q.width.unwrap_or(1280).min(av::MAX_SIDE) as u64;
    w * q.height.map_or(w, |h| h.min(av::MAX_SIDE) as u64)
}

/// The size of the biggest sheet a plan makes, and of all its pictures, before any is made.
fn plan_px(plan: &Plan) -> (u64, u64) {
    let passes = plan.passes.len().max(1) as u64;
    let all = plan.subs.iter().map(|s| sub_px(&s.req)).sum::<u64>() * passes;
    let Shape::Sheets { groups, .. } = &plan.shape else { return (0, all) };
    let sheet = groups
        .iter()
        .map(|g| match g.layout {
            Layout::Sheet { cols } => {
                let sizes: Vec<(u32, u32)> = g.subs.iter().map(|&i| {
                    let q = &plan.subs[i].req;
                    let w = q.width.unwrap_or(1280).min(av::MAX_SIDE);
                    (w, q.height.unwrap_or(w).min(av::MAX_SIDE))
                }).collect();
                let (w, h, _, _) = sheet_dims(&sizes, cols);
                w as u64 * h as u64
            }
            Layout::Tiles { nx, ny, tw, th, .. } => (nx * tw + FRAME_L + FRAME_R) as u64 * (ny * th + FRAME_T + FRAME_B) as u64,
        })
        .max()
        .unwrap_or(0);
    (sheet, all)
}

fn start(world: &mut World, c: LookCmd, p: Pending) -> Option<Run> {
    let plan = match plan_of(world, c) {
        Ok(p) => p,
        Err(e) => {
            answer(p, Err(e));
            return None;
        }
    };
    let (sheet, all) = plan_px(&plan);
    if sheet > MAX_SHEET_PX || all > MAX_SERIES_PX {
        answer(p, Err(format!("too big: a sheet of {sheet} pixels (at most {MAX_SHEET_PX}) and {all} pixels of pictures in all (at most {MAX_SERIES_PX}); fewer views, frames or passes, or a smaller size")));
        return None;
    }
    let Some(bind) = Bind::now(world, p.assist.clone()) else {
        answer(p, Err("no map is open".into()));
        return None;
    };
    let n = {
        let mut l = world.resource_mut::<Looks>();
        l.count += 1;
        l.count
    };
    let tmp = std::env::temp_dir().join("rusty_hammer_look").join(format!("{}_{n}", std::process::id()));
    if let Err(e) = std::fs::create_dir_all(&tmp) {
        answer(p, Err(format!("{}: {e}", tmp.display())));
        return None;
    }
    Some(Run { p, plan, next: 0, rx: None, got: Vec::new(), tmp, retry_at: None, n, bind })
}

fn fail(run: Run, e: String) -> Option<Run> {
    let _ = std::fs::remove_dir_all(&run.tmp);
    answer(run.p, Err(e));
    None
}

fn step(world: &mut World, mut run: Run) -> Option<Run> {
    // before every picture, on every answer and before the sheets: still the map the series was asked for
    if let Err(e) = run.bind.check(world) {
        return fail(run, e);
    }
    if run.rx.is_none() {
        if run.retry_at.is_some_and(|t| Instant::now() < t) {
            return Some(run);
        }
        if run.next >= run.plan.subs.len() {
            if matches!(run.plan.shape, Shape::Sheets { .. }) && world.resource::<Looks>().composing.is_some() {
                return Some(run);
            }
            return finish(world, run);
        }
        let sub = &run.plan.subs[run.next];
        let mut q = sub.req.clone();
        if !sub.pick && !matches!(run.plan.shape, Shape::Single { .. }) {
            q.dir = Some(run.tmp.clone());
            q.name = Some(sub.key.clone());
            q.overwrite = true;
            q.inline = false;
        }
        let (tx, rx) = mpsc::channel();
        let action = if sub.pick { Action::Pick(q.clone()) } else { Action::RenderView(q.clone()) };
        av::request(world, sub.pick, q, Pending { action, reply: Some(tx), from_view: false, assist: None });
        run.rx = Some(Mutex::new(rx));
        return Some(run);
    }
    let got = run.rx.as_ref().unwrap().lock().unwrap().try_recv();
    match got {
        Err(mpsc::TryRecvError::Empty) => Some(run),
        Err(mpsc::TryRecvError::Disconnected) => fail(run, "a picture of the series was dropped".into()),
        Ok(Err(e)) if e.starts_with("busy") => {
            run.rx = None;
            run.retry_at = Some(Instant::now() + Duration::from_millis(200));
            Some(run)
        }
        Ok(Err(e)) => {
            let what = &run.plan.subs[run.next];
            let e = if matches!(run.plan.shape, Shape::Single { .. } | Shape::Ray(_)) { e } else { format!("{} ({}): {e}", what.key, what.caption) };
            fail(run, e)
        }
        Ok(Ok(v)) => {
            run.rx = None;
            run.retry_at = None;
            run.next += 1;
            run.got.push(v);
            Some(run)
        }
    }
}

fn move_view(world: &mut World, cam: &Value) -> Result<(), String> {
    let pos = cam["pos"].as_array().filter(|a| a.len() == 3).ok_or("the picture has no camera position")?;
    let ang = cam["ang"].as_array().filter(|a| a.len() == 2).ok_or("only a perspective picture can move the view")?;
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let at = bevy::math::Vec3::from_array(to_bevy([f(&pos[0]), f(&pos[1]), f(&pos[2])]));
    let (cam_e, mut tf) = crate::actions::main_cam_pub(world).ok_or("no camera")?;
    world.resource_scope(|_, mut ctl: Mut<crate::CamCtl>| {
        crate::place_camera(&mut tf, &mut ctl, at, f(&ang[0]) as f32, f(&ang[1]) as f32);
        // a flight still coasting would carry the view off the place it was put
        ctl.vel = bevy::math::Vec3::ZERO;
    });
    world.entity_mut(cam_e).insert(tf);
    Ok(())
}

/// The first thing in the way along a Source ray before `max`, leaving out `skip` (blocks and brush
/// entities of the target, invisible tool blocks, triggers, water) and the target's own things.
fn first_blocker(world: &World, o: D3, d: D3, max: f64, skip: &HashSet<u64>, things: &HashSet<u64>) -> Option<u64> {
    use bevy::math::Vec3;
    let mut best: Option<(f64, u64)> = None;
    let mut take = |t: f64, id: u64| {
        if t > 0.0 && t < max && best.is_none_or(|b| t < b.0) {
            best = Some((t, id));
        }
    };
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        if let Some((id, t)) = b.ray(o, d, skip, false) {
            take(t, id);
        }
    }
    if let Some((solid, _, t)) = crate::disp_make::pick(world, o, d).filter(|h| !skip.contains(&h.0)) {
        take(t, solid);
    }
    let (ents, lib) = (world.resource::<crate::editor::Ents>(), world.resource::<crate::assets::Lib>());
    let view = world.resource::<crate::editor::ViewState>();
    let (ob, db) = (Vec3::from_array(to_bevy(o)), Vec3::from_array(to_bevy(d)));
    let inv = Vec3::new(1.0 / db.x, 1.0 / db.y, 1.0 / db.z);
    for (id, p) in &ents.pick {
        let Some(m) = &p.model else { continue };
        if things.contains(id) || view.hidden.contains(id) || view.culled.contains(id) || ents.backstage.contains(id) {
            continue;
        }
        if crate::pick::slab(ob, inv, p.lo, p.hi).is_none_or(|t| t as f64 >= max) {
            continue;
        }
        let pose = ents.poses.get(id).copied().unwrap_or(crate::model::ModelPose::Rest);
        if let Some(h) = lib.models.get(m).and_then(|rt| crate::pick::ray_model(rt.bvh_for(pose), &p.world_from_local, ob, db, max as f32)) {
            take(h.t as f64, *id);
        }
    }
    best.map(|b| b.1)
}

/// Whether a wall stands between a perspective picture's camera and its target: rays to the target's
/// centre and to eight points inside its box towards the corners.
fn occlusion(world: &World, cam: &Value, targets: &[u64], lo: D3, hi: D3) -> Value {
    let Some(pos) = cam["pos"].as_array().filter(|a| a.len() == 3 && cam["projection"] == "perspective").map(|a| -> D3 { std::array::from_fn(|k| a[k].as_f64().unwrap_or(0.0)) }) else {
        return Value::Null;
    };
    let things: HashSet<u64> = targets.iter().copied().collect();
    let mut skip = things.clone();
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        for (id, i) in &b.info {
            if i.geo.trigger || i.geo.clip || i.geo.tools || i.geo.water || i.owner.entity().is_some_and(|e| things.contains(&e)) {
                skip.insert(*id);
            }
        }
    }
    let c = mul(add(lo, hi), 0.5);
    let mut pts = vec![c];
    for k in 0..8 {
        let corner: D3 = std::array::from_fn(|a| if k >> a & 1 == 0 { lo[a] } else { hi[a] });
        pts.push(add(c, mul(sub(corner, c), 0.7)));
    }
    let mut by = Vec::new();
    let mut blocked = 0;
    for p in &pts {
        let v = sub(*p, pos);
        let l = dot(v, v).sqrt();
        if l < 1.0 {
            continue;
        }
        if let Some(id) = first_blocker(world, pos, mul(v, 1.0 / l), l - 1.0, &skip, &things) {
            blocked += 1;
            if !by.contains(&id) && by.len() < 5 {
                by.push(id);
            }
        }
    }
    let mut out = json!({"occluded": blocked * 2 > pts.len(), "blocked_rays": format!("{blocked} of {}", pts.len())});
    if !by.is_empty() {
        out["by"] = json!(by);
    }
    out
}

fn finish(world: &mut World, run: Run) -> Option<Run> {
    match &run.plan.shape {
        Shape::Single { move_view: mv } => {
            let mut v = run.got.last().cloned().unwrap_or(Value::Null);
            if *mv {
                match move_view(world, &v["camera"]) {
                    Ok(()) => v["user_view_moved"] = json!(true),
                    Err(e) => v["user_view_moved"] = json!(format!("no: {e}")),
                }
            }
            let _ = std::fs::remove_dir_all(&run.tmp);
            answer(run.p, Ok(v));
        }
        Shape::Ray(ray) => {
            let v = ray.answer(&run.plan.head, run.got.last().unwrap_or(&Value::Null));
            let _ = std::fs::remove_dir_all(&run.tmp);
            answer(run.p, Ok(v));
        }
        Shape::Sheets { .. } => {
            let ids: Vec<u64> = run.got.iter().filter_map(|v| v["view_id"].as_u64()).collect();
            let live = av::pickable(world, &ids);
            let occl: Vec<Value> = match &run.plan.occl {
                Some((t, lo, hi)) => run.got.iter().map(|v| occlusion(world, &v["camera"], t, *lo, *hi)).collect(),
                None => Vec::new(),
            };
            let (done, cancel) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
            world.resource_mut::<Looks>().composing = Some(Composing { done: done.clone(), cancel: cancel.clone(), bind: run.bind.clone() });
            let started = Instant::now();
            crate::bg::spawn(move || {
                let extra = Extra { live, occl };
                let r = compose(&run.plan, &run.got, run.n, &extra, &cancel).map(|mut v| {
                    v["ms_compose"] = json!(r2(started.elapsed().as_secs_f64() * 1000.0));
                    v
                });
                let _ = std::fs::remove_dir_all(&run.tmp);
                answer(run.p, r);
                done.store(true, Ordering::Relaxed);
            });
        }
    }
    None
}


// ------------------------------------------------------------------------------------------ sheets

/// 3x5 glyphs, rows top to bottom, bit 2 the left column.
fn glyph(c: char) -> [u8; 5] {
    match c.to_ascii_uppercase() {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [3, 4, 4, 4, 3],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [3, 4, 5, 5, 3],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'J' => [1, 1, 1, 5, 2],
        'K' => [5, 5, 6, 5, 5],
        'L' => [4, 4, 4, 4, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [6, 5, 5, 5, 5],
        'O' => [2, 5, 5, 5, 2],
        'P' => [6, 5, 6, 4, 4],
        'Q' => [2, 5, 5, 6, 3],
        'R' => [6, 5, 6, 5, 5],
        'S' => [3, 4, 2, 1, 6],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'V' => [5, 5, 5, 5, 2],
        'W' => [5, 5, 7, 7, 5],
        'X' => [5, 5, 2, 5, 5],
        'Y' => [5, 5, 2, 2, 2],
        'Z' => [7, 1, 2, 4, 7],
        '-' => [0, 0, 7, 0, 0],
        '.' => [0, 0, 0, 0, 2],
        ',' => [0, 0, 0, 2, 4],
        ':' => [0, 2, 0, 2, 0],
        '/' => [1, 1, 2, 4, 4],
        '(' => [2, 4, 4, 4, 2],
        ')' => [2, 1, 1, 1, 2],
        '=' => [0, 7, 0, 7, 0],
        '+' => [0, 2, 7, 2, 0],
        _ => [0; 5],
    }
}

const TEXT_SCALE: u32 = 2;

fn text_width(s: &str) -> u32 {
    s.chars().count() as u32 * 4 * TEXT_SCALE
}

/// Text with its top-left corner at (x, y); what falls outside is cut.
fn draw_text(img: &mut RgbImage, x: i64, y: i64, s: &str, fg: [u8; 3]) {
    for (k, ch) in s.chars().enumerate() {
        for (row, bits) in glyph(ch).iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) == 0 {
                    continue;
                }
                for sy in 0..TEXT_SCALE as i64 {
                    for sx in 0..TEXT_SCALE as i64 {
                        let px = x + ((k as i64 * 4 + col) * TEXT_SCALE as i64) + sx;
                        let py = y + row as i64 * TEXT_SCALE as i64 + sy;
                        if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                            img.put_pixel(px as u32, py as u32, Rgb(fg));
                        }
                    }
                }
            }
        }
    }
}

const SHEET_BG: [u8; 3] = [18, 18, 22];
const CAPTION: u32 = 16;
const GAP: u32 = 4;

/// Pictures in a grid, each under a caption bar; cells are as big as the biggest picture.
#[cfg(test)]
pub fn sheet(cells: &[(RgbImage, String)], cols: u32) -> RgbImage {
    let sizes: Vec<(u32, u32)> = cells.iter().map(|c| c.0.dimensions()).collect();
    let (w, h, cw, ch) = sheet_dims(&sizes, cols);
    let cols = cols.max(1).min(cells.len().max(1) as u32);
    let mut out = RgbImage::from_pixel(w, h, Rgb(SHEET_BG));
    for (k, (img, caption)) in cells.iter().enumerate() {
        put_cell(&mut out, k as u32, cols, cw, ch, img, caption);
    }
    out
}

/// A sheet of pictures of these sizes: its width and height, and the cell's (caption included).
fn sheet_dims(sizes: &[(u32, u32)], cols: u32) -> (u32, u32, u32, u32) {
    let cols = cols.max(1).min(sizes.len().max(1) as u32);
    let rows = (sizes.len() as u32).div_ceil(cols).max(1);
    let cw = sizes.iter().map(|s| s.0).max().unwrap_or(16);
    let ch = sizes.iter().map(|s| s.1).max().unwrap_or(16) + CAPTION;
    (cols * cw + (cols + 1) * GAP, rows * ch + (rows + 1) * GAP, cw, ch)
}

fn put_cell(out: &mut RgbImage, k: u32, cols: u32, cw: u32, ch: u32, img: &RgbImage, caption: &str) {
    let (c, r) = (k % cols, k / cols);
    let (x, y) = (GAP + c * (cw + GAP), GAP + r * (ch + GAP));
    draw_text(out, x as i64 + 2, y as i64 + 3, caption, [235, 235, 235]);
    let ox = x + cw.saturating_sub(img.width()) / 2;
    image::imageops::replace(out, img, ox as i64, (y + CAPTION) as i64);
}

/// The grid step: a power of two at least `min_px` pixels apart and giving at most about 12 lines.
pub fn grid_step(span: f64, upp: f64, min_px: f64) -> f64 {
    let want = (span / 12.0).max(upp * min_px);
    let mut s = 1.0;
    while s < want {
        s *= 2.0;
    }
    s
}

const FRAME_L: u32 = 60;
const FRAME_T: u32 = 18;
const FRAME_R: u32 = 60;
const FRAME_B: u32 = 34;

/// A top view in a frame: grid lines every `step` units with their coordinates on the edges, and a scale bar.
/// `x0`, `y0`: Source x and y of the picture's top-left corner.
pub fn grid_frame(img: &RgbImage, x0: f64, y0: f64, upp: f64, step: Option<f64>) -> (RgbImage, Value) {
    let (w, h) = img.dimensions();
    let span = (w.max(h) as f64) * upp;
    let step = match step.filter(|s| *s > 0.0) {
        Some(s) => s.max(upp * 4.0),
        None => grid_step(span, upp, 64.0),
    };
    let mut out = RgbImage::from_pixel(w + FRAME_L + FRAME_R, h + FRAME_T + FRAME_B, Rgb(SHEET_BG));
    image::imageops::replace(&mut out, img, FRAME_L as i64, FRAME_T as i64);
    let blend = |out: &mut RgbImage, x: u32, y: u32, k: f64| {
        let p = out.get_pixel(x, y).0;
        out.put_pixel(x, y, Rgb(mix(p, [255, 255, 255], k)));
    };
    let fg = [225, 225, 225];
    let mut last_end = i64::MIN;
    let k0 = (x0 / step).ceil() as i64;
    let k1 = ((x0 + w as f64 * upp) / step).floor() as i64;
    for k in k0..=k1 {
        let x = k as f64 * step;
        let px = ((x - x0) / upp).floor() as i64;
        if px < 0 || px >= w as i64 {
            continue;
        }
        for y in 0..h {
            blend(&mut out, FRAME_L + px as u32, FRAME_T + y, if k == 0 { 0.6 } else { 0.35 });
        }
        let label = format!("{}", x.round() as i64);
        let lx = FRAME_L as i64 + px - text_width(&label) as i64 / 2;
        if lx > last_end + 6 {
            draw_text(&mut out, lx, 3, &label, fg);
            draw_text(&mut out, lx, (FRAME_T + h + 4) as i64, &label, fg);
            last_end = lx + text_width(&label) as i64;
        }
    }
    let mut last_y = i64::MIN;
    let k0 = ((y0 - h as f64 * upp) / step).ceil() as i64;
    let k1 = (y0 / step).floor() as i64;
    for k in (k0..=k1).rev() {
        let y = k as f64 * step;
        let py = ((y0 - y) / upp).floor() as i64;
        if py < 0 || py >= h as i64 {
            continue;
        }
        for x in 0..w {
            blend(&mut out, FRAME_L + x, FRAME_T + py as u32, if k == 0 { 0.6 } else { 0.35 });
        }
        let label = format!("{}", y.round() as i64);
        let ly = FRAME_T as i64 + py - 5;
        if ly > last_y + 12 {
            draw_text(&mut out, FRAME_L as i64 - 4 - text_width(&label) as i64, ly, &label, fg);
            draw_text(&mut out, (FRAME_L + w + 4) as i64, ly, &label, fg);
            last_y = ly;
        }
    }
    // scale bar: one grid step
    let bar = ((step / upp).round() as u32).min(w);
    let by = FRAME_T + h + 20;
    for x in 0..bar {
        for dy in 0..3 {
            out.put_pixel(FRAME_L + x, by + dy, Rgb([255, 255, 255]));
        }
    }
    let text = format!("{} UNITS = {:.1} M, UP = NORTH (+Y)", step, step * 0.0254);
    draw_text(&mut out, (FRAME_L + bar + 8) as i64, by as i64 - 3, &text, fg);
    let meta = json!({
        "step": step, "units_per_px": upp, "left": FRAME_L, "top": FRAME_T, "x0": x0, "y0": y0,
        "pixel_to_source": "x = x0 + (px - left) * units_per_px, y = y0 - (py - top) * units_per_px (sheet pixels, continuous); grid lines every `step` units, the line through 0 brighter; the bar at the bottom is one step long",
    });
    (out, meta)
}

fn load(v: &Value, pass: &str) -> Result<RgbImage, String> {
    let p = v["images"][pass]["path"].as_str().ok_or_else(|| format!("no {pass} picture in a reply"))?;
    Ok(image::open(p).map_err(|e| format!("{p}: {e}"))?.to_rgb8())
}

fn png_bytes(img: &RgbImage) -> Result<Vec<u8>, String> {
    let mut b = std::io::Cursor::new(Vec::new());
    img.write_to(&mut b, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(b.into_inner())
}

/// Writes or encodes one picture of the reply.
fn emit(out: &Out, n: u32, key: &str, img: &RgbImage) -> Result<Value, String> {
    let mut v = json!({"width": img.width(), "height": img.height()});
    if let Some(d) = &out.dir {
        let stem = out.name.clone().unwrap_or_else(|| format!("look{}_{n}", std::process::id()));
        let p = d.join(format!("{stem}_{key}.png"));
        if std::fs::symlink_metadata(&p).is_ok() {
            if !out.overwrite {
                return Err(format!("{} exists; pass overwrite: true or another name", p.display()));
            }
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        img.save(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        v["path"] = json!(p.display().to_string());
    }
    if out.dir.is_none() || out.inline {
        v["png_base64"] = json!(av::base64(&png_bytes(img)?));
    }
    Ok(v)
}

/// What the main thread adds to the sheets: which pictures pick can still ask about, and per view whether a
/// wall hides the target.
struct Extra {
    live: Vec<u64>,
    occl: Vec<Value>,
}

fn size_of(v: &Value) -> (u32, u32) {
    let g = |k: &str| v["camera"][k].as_u64().unwrap_or(16) as u32;
    (g("width"), g("height"))
}

/// How to read the depth and ids pictures of a sheet: each picture has its own range and table.
fn sheet_pass_info(pass: &str) -> Option<Value> {
    match pass {
        "depth" => Some(json!({"decode": "16-bit grey per picture, each with its own range: views[].depth gives near and far; v == 0 nothing hit, else near + (v - 1) / 65534 * (far - near) Source units (from the camera along the pixel's ray; orthographic: from the camera plane). On a sheet the pictures are 8-bit copies: read the files of each view (files: true) for the full depth"})),
        "ids" => Some(json!({"decode": "one flat colour per object, black nothing; views[].ids maps each picture's colours to objects"})),
        _ => None,
    }
}

fn compose(plan: &Plan, got: &[Value], n: u32, extra: &Extra, cancel: &AtomicBool) -> ActionResult {
    let Shape::Sheets { groups, objects } = &plan.shape else { return Err("not a series".into()) };
    let stop = || if cancel.load(Ordering::Relaxed) { Err(MAP_CHANGED.to_string()) } else { Ok(()) };
    let mut images = Map::new();
    let mut out = plan.head.clone();
    let many = plan.passes.len() > 1;
    for g in groups {
        for pass in &plan.passes {
            let key = images_key(g.key, pass, many);
            // pictures are read one at a time, straight into the sheet
            let img = match &g.layout {
                Layout::Sheet { cols } => {
                    let sizes: Vec<(u32, u32)> = g.subs.iter().map(|&i| size_of(&got[i])).collect();
                    let (w, h, cw, ch) = sheet_dims(&sizes, *cols);
                    if w as u64 * h as u64 > MAX_SHEET_PX {
                        return Err(format!("the {key} sheet would be {w}x{h}, over {MAX_SHEET_PX} pixels; fewer views or a smaller size"));
                    }
                    let cols = (*cols).max(1).min(sizes.len().max(1) as u32);
                    let mut sheet = RgbImage::from_pixel(w, h, Rgb(SHEET_BG));
                    for (k, &i) in g.subs.iter().enumerate() {
                        stop()?;
                        put_cell(&mut sheet, k as u32, cols, cw, ch, &load(&got[i], pass)?, &plan.subs[i].caption);
                    }
                    sheet
                }
                Layout::Tiles { nx, ny, tw, th, x0, y0, upp, grid } => {
                    let mut whole = RgbImage::from_pixel(nx * tw, ny * th, Rgb(SHEET_BG));
                    for (k, &i) in g.subs.iter().enumerate() {
                        stop()?;
                        let t = load(&got[i], pass)?;
                        if t.dimensions() != (*tw, *th) {
                            return Err(format!("{}: the tile came out {}x{}, not {tw}x{th}", plan.subs[i].key, t.width(), t.height()));
                        }
                        image::imageops::replace(&mut whole, &t, ((k as u32 % nx) * tw) as i64, ((k as u32 / nx) * th) as i64);
                    }
                    let (framed, meta) = grid_frame(&whole, *x0, *y0, *upp, *grid);
                    out["grid"] = meta;
                    framed
                }
            };
            stop()?;
            images.insert(key.clone(), emit(&plan.out, n, &key, &img)?);
        }
        if plan.out.files {
            for &i in &g.subs {
                for pass in &plan.passes {
                    stop()?;
                    let key = format!("{}_{pass}", plan.subs[i].key);
                    images.insert(key.clone(), emit(&plan.out, n, &key, &load(&got[i], pass)?)?);
                }
            }
        }
    }
    let views: Vec<Value> = plan
        .subs
        .iter()
        .zip(got)
        .enumerate()
        .map(|(k, (s, v))| {
            let mut x = json!({"name": s.key, "view_id": v["view_id"], "camera": v["camera"]});
            if !s.caption.is_empty() {
                x["caption"] = json!(s.caption);
            }
            x["pickable"] = json!(v["view_id"].as_u64().is_some_and(|id| extra.live.contains(&id)));
            if let Some(o) = extra.occl.get(k).filter(|o| !o.is_null()) {
                x["occlusion"] = o.clone();
            }
            for k in ["overlaps", "overlaps_search"] {
                if let Some(o) = v.get(k) {
                    x[k] = o.clone();
                }
            }
            let d = &v["images"]["depth"];
            if d.is_object() {
                x["depth"] = json!({"near": d["near"], "far": d["far"]});
            }
            if v["images"]["ids"].is_object() {
                let table: Vec<Value> = v["objects"].as_array().into_iter().flatten().map(|o| json!({"color": o["color"], "id": o["id"], "kind": o["kind"]})).collect();
                x["ids"] = json!({"table": table, "total": v["objects_total"]});
            }
            x
        })
        .collect();
    out["views"] = json!(views);
    out["pick"] = json!({"view_ids": extra.live, "note": "these pictures can be asked about with pick and view_id while the map stays as it is"});
    if let Some(max) = objects {
        let mut seen = HashSet::new();
        let mut list: Vec<Value> = got
            .iter()
            .flat_map(|v| v["objects"].as_array().cloned().unwrap_or_default())
            .filter(|o| o["labelled"].as_bool() == Some(true))
            .filter(|o| o["id"].as_u64().is_some_and(|id| seen.insert(id)))
            .map(|o| {
                let mut m = Map::new();
                for k in ["kind", "id", "class", "model", "name", "min", "max", "pixels"] {
                    if let Some(x) = o.get(k) {
                        m.insert(k.into(), x.clone());
                    }
                }
                Value::Object(m)
            })
            .collect();
        list.sort_by_key(|o| std::cmp::Reverse(o["pixels"].as_u64().unwrap_or(0)));
        out["objects_total"] = json!(list.len());
        list.truncate(*max);
        out["objects"] = json!(list);
    }
    let mut notes: Vec<Value> = out["notes"].as_array().cloned().unwrap_or_default();
    for v in got {
        for n in v["notes"].as_array().into_iter().flatten() {
            if !notes.contains(n) {
                notes.push(n.clone());
            }
        }
    }
    if !notes.is_empty() {
        out["notes"] = json!(notes);
    }
    let infos: Map<String, Value> = plan
        .passes
        .iter()
        .filter_map(|p| if QA_PASSES.contains(&p.as_str()) { Some((p.clone(), pass_info(p))) } else { sheet_pass_info(p).map(|i| (p.clone(), i)) })
        .collect();
    if !infos.is_empty() {
        out["passes"] = Value::Object(infos);
    }
    out["images"] = Value::Object(images);
    Ok(out)
}


fn images_key(group: &str, pass: &str, many: bool) -> String {
    if many { format!("{group}_{pass}") } else { group.to_string() }
}

// ------------------------------------------------------------------------------------------ descriptions

#[cfg_attr(not(test), allow(dead_code))]
pub const NAMES: [&str; 7] = ["inspect_object", "look_at", "fly_to", "render_area", "top_view", "walkthrough", "trace_ray"];

/// Names, descriptions and argument schemas of the commands here, for the assistant's tool list.
pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let v3 = json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3});
    let v23 = json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3});
    let ids = json!({"type": "array", "items": {"type": "integer"}});
    let passes = json!({"type": "array", "items": {"type": "string", "enum": av::PASSES}, "description": "Pictures per view, as render_view's passes (default ['color']); one sheet per pass. Quality passes, traced on the CPU: shaded (no textures, flat colour per material, simple light), wire (shaded with face edges), collision (what a player bumps into: blocks, clips, triggers, water, models with and without collision), overlaps (objects that overlap another one in red), texel (texture density by colour, legend in the reply)."});
    let iso_ids = json!({"type": "object", "additionalProperties": false, "properties": {"ids": ids, "margin": {"type": "number", "minimum": 0, "description": "Units around their box whose objects are kept too (default 64; 0: only the ids)."}}});
    let iso = json!({"anyOf": [{"type": "boolean"}, iso_ids], "description": "Only the target (true) or these ids, and what stands within margin of them, in the pictures; the person's view is not touched. An isolated colour picture is drawn on the CPU like `shaded`."});
    let iso_strict = json!({"type": "object", "additionalProperties": false, "description": "Only these ids, and what stands within margin of them (default 64 units), in the pictures; the person's view is not touched. An isolated colour picture is drawn on the CPU like `shaded`.",
        "properties": {"ids": ids, "margin": {"type": "number", "minimum": 0}}, "required": ["ids"]});
    let look = json!({"type": "string", "enum": ["editor", "view", "game"], "description": "Colour picture's light, as render_view's look (default editor)."});
    let helpers = json!({"type": "boolean", "description": "Editor helpers and invisible walls/zones in the pictures (default true)."});
    let out = |m: &mut Map<String, Value>, files: bool| {
        m.insert("dir".into(), json!({"type": "string", "description": "Existing folder for the PNG files; without it the pictures come back inline."}));
        m.insert("name".into(), json!({"type": "string", "description": "File name stem; files are <name>_<picture>.png."}));
        m.insert("overwrite".into(), json!({"type": "boolean"}));
        m.insert("inline".into(), json!({"type": "boolean", "description": "Also return the pictures as base64 PNG when written to dir."}));
        if files {
            m.insert("files".into(), json!({"type": "boolean", "description": "Every view also as its own picture besides the sheet."}));
        }
    };
    let obj = |m: Map<String, Value>, req: &[&str]| json!({"type": "object", "additionalProperties": false, "properties": m, "required": req});

    let mut inspect = Map::new();
    inspect.insert("object".into(), json!({"type": "integer", "description": "Id of the entity, block or terrain brush."}));
    inspect.insert("ids".into(), json!({"type": "array", "items": {"type": "integer"}, "description": "Several objects, framed together."}));
    inspect.insert("views".into(), json!({"type": "array", "items": {"type": "string", "enum": ["n", "ne", "e", "se", "s", "sw", "w", "nw", "top"]}, "description": "Which sides the camera looks from (n: from the north, looking south), 'top' an orthographic plan of the object. Default all eight around and top."}));
    inspect.insert("size".into(), json!({"type": "integer", "minimum": 64, "maximum": 1024, "description": "Width of each view, px (default 384; height 3/4 of it)."}));
    inspect.insert("pitch".into(), json!({"type": "number", "description": "How far the side views look down, degrees (default 25)."}));
    inspect.insert("passes".into(), passes.clone());
    inspect.insert("isolate".into(), iso.clone());
    inspect.insert("look".into(), look.clone());
    inspect.insert("helpers".into(), helpers.clone());
    out(&mut inspect, true);

    let mut look_at = Map::new();
    look_at.insert("object".into(), json!({"type": "integer", "description": "Id of the object to look at."}));
    look_at.insert("ids".into(), ids.clone());
    look_at.insert("point".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "A Source point to look at (framed as a 128-unit box)."}));
    look_at.insert("from".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Camera position; it looks at the target's centre."}));
    look_at.insert("distance".into(), json!({"type": "number", "description": "Without from: distance from the target's centre (default: the target fills the picture)."}));
    look_at.insert("yaw".into(), json!({"type": "number", "description": "Without from: view direction, degrees, 0 along +x, 90 along +y (default 45)."}));
    look_at.insert("pitch".into(), json!({"type": "number", "description": "Without from: degrees, positive looks down (default 25)."}));
    for k in ["fov", "width", "height"] {
        look_at.insert(k.into(), json!({"type": if k == "fov" { "number" } else { "integer" }}));
    }
    look_at.insert("passes".into(), passes.clone());
    look_at.insert("isolate".into(), iso.clone());
    look_at.insert("look".into(), look.clone());
    look_at.insert("helpers".into(), helpers.clone());
    look_at.insert("objects".into(), json!({"type": "boolean", "description": "List the objects seen, as render_view's objects."}));
    look_at.insert("move_user_view".into(), json!({"type": "boolean", "description": "Also move the person's view to this camera (default false: their view stays)."}));
    out(&mut look_at, false);

    let mut fly = look_at.clone();
    for k in ["object", "ids", "point", "from", "distance", "yaw", "pitch", "isolate"] {
        fly.remove(k);
    }
    fly.insert("pos".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Camera position, Source units."}));
    fly.insert("angles".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3, "description": "[pitch, yaw] (or with roll, unused), degrees; or give look_at."}));
    fly.insert("look_at".into(), json!({"type": "object", "additionalProperties": false, "description": "Look from pos towards the centre of these ids, a point or a box.", "properties": {"ids": ids, "point": v3, "min": v3, "max": v3}}));
    fly.insert("isolate".into(), iso_strict.clone());

    let mut area = Map::new();
    area.insert("min".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3, "description": "Corner of the area, [x, y] or [x, y, z]; without z the map's height range."}));
    area.insert("max".into(), v23.clone());
    area.insert("tiles".into(), json!({"type": "integer", "minimum": 1, "maximum": 8, "description": "Tiles per side of the top view, at least (default: as many as 1024-px tiles need; more are used when the pictures' limits need them). The tiles are stitched into one picture with one grid."}));
    area.insert("size".into(), json!({"type": "integer", "minimum": 64, "maximum": 4096, "description": "Longer side of the whole top view, px (default 1024, or 1024 per tile)."}));
    area.insert("units_per_px".into(), json!({"type": "number", "description": "Scale of the top view instead of size."}));
    area.insert("grid".into(), json!({"type": "number", "description": "Grid step, units (default: a power of two, about 8-12 lines)."}));
    area.insert("obliques".into(), json!({"type": "boolean", "description": "Also four views from the corners, 40 degrees down, on one sheet (default true)."}));
    area.insert("oblique_size".into(), json!({"type": "integer", "minimum": 64, "maximum": 1024, "description": "Width of each corner view (default 640)."}));
    area.insert("passes".into(), passes.clone());
    area.insert("isolate".into(), json!({"anyOf": [{"type": "boolean"}, iso_ids], "description": "true: only what meets the area's box; or only these ids (and margin around them)."}));
    area.insert("look".into(), look.clone());
    area.insert("helpers".into(), helpers.clone());
    out(&mut area, true);

    let mut top = Map::new();
    top.insert("min".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 3, "description": "Corner of the area, [x, y] or [x, y, z]; without min and max the whole map."}));
    top.insert("max".into(), v23);
    top.insert("grid".into(), json!({"type": "number", "description": "Grid step, units (default: a power of two, about 8-12 lines)."}));
    top.insert("labels".into(), json!({"type": "boolean", "description": "Object outlines and id boxes of the bigger objects on the plan (default true)."}));
    top.insert("size".into(), json!({"type": "integer", "minimum": 64, "maximum": 4096, "description": "Longer side, px (default 1024)."}));
    top.insert("units_per_px".into(), json!({"type": "number"}));
    top.insert("tiles".into(), json!({"type": "integer", "minimum": 1, "maximum": 8}));
    top.insert("max_objects".into(), json!({"type": "integer", "minimum": 0, "description": "Most labelled objects listed (default 100)."}));
    top.insert("isolate".into(), json!({"anyOf": [{"type": "boolean"}, iso_ids]}));
    top.insert("helpers".into(), helpers.clone());
    out(&mut top, false);

    let mut walk = Map::new();
    walk.insert("points".into(), json!({"type": "array", "items": v3, "minItems": 2, "description": "The path, Source points on the floor (or anywhere with ground false)."}));
    walk.insert("from".into(), v3.clone());
    walk.insert("to".into(), v3.clone());
    walk.insert("eye".into(), json!({"type": "number", "description": "Eye height over the floor, units (default 64, a standing player)."}));
    walk.insert("step".into(), json!({"type": "number", "description": "Units between frames (default 128); at most 32 frames."}));
    walk.insert("ground".into(), json!({"type": "boolean", "description": "Put each frame on the floor under it (default true); false: the path's own height."}));
    walk.insert("pitch".into(), json!({"type": "number", "description": "Degrees, positive looks down (default 0)."}));
    walk.insert("fov".into(), json!({"type": "number", "description": "Horizontal field of view (default 90, as the game)."}));
    walk.insert("size".into(), json!({"type": "integer", "minimum": 64, "maximum": 1024, "description": "Frame width, px (default 480, 16:9)."}));
    walk.insert("passes".into(), passes);
    walk.insert("isolate".into(), iso_strict.clone());
    walk.insert("look".into(), look);
    walk.insert("helpers".into(), helpers.clone());
    out(&mut walk, true);

    let mut ray = Map::new();
    ray.insert("from".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Ray start, Source."}));
    ray.insert("dir".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "Direction (any length)."}));
    ray.insert("to".into(), json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": "End point instead of dir: nothing past it counts."}));
    ray.insert("all".into(), json!({"type": "boolean", "description": "Every surface the ray crosses (entering and leaving each object), not only the first."}));
    ray.insert("max_hits".into(), json!({"type": "integer", "minimum": 1, "maximum": 64, "description": "With all: most surfaces (default 16)."}));
    ray.insert("helpers".into(), helpers);
    ray.insert("layers".into(), json!({"type": "array", "items": {"type": "string", "enum": ["trees", "plants", "rocks", "buildings", "furniture", "lights", "other", "brushes", "water", "helpers"]}, "description": "Only these layers (terrain always). Default: what the view shows."}));
    ray.insert("isolate".into(), iso_strict);

    vec![
        (
            "inspect_object",
            "Look at an object (or several together) from every side in one call: the camera frames it by its box, eight views around (n: from the north) and an orthographic top view, on one sheet with a caption per view (one sheet per pass). Returns the box (min, max, center, size), and per view its view_id (for pick; pick.view_ids lists the ones still pickable), camera, and occlusion (occluded: a wall stands between the camera and the target; not checked with isolate). Without the user's view changing.",
            obj(inspect, &[]),
        ),
        (
            "look_at",
            "One picture looking at an object or point: from a point (from), or from a direction (yaw, pitch) at a distance (default: framed). The camera is worked out for you; the reply is render_view's (camera, view_id, images). move_user_view=true also moves the person's view there (default: their view stays).",
            obj(look_at, &[]),
        ),
        (
            "fly_to",
            "One picture from a position with angles [pitch, yaw], or from a position looking at ids/a point/a box. The reply is render_view's. move_user_view=true also moves the person's view there (default: their view stays).",
            obj(fly, &["pos"]),
        ),
        (
            "render_area",
            "Look over an area: an orthographic top view with a coordinate grid (Source x and y on the edges, a scale bar; a big area is made of tiles stitched into one picture), and four views from its corners 40 degrees down on one sheet. Returns grid (pixel-to-Source mapping of the top picture), views (view_id and camera of every tile and corner view) and the pictures.",
            obj(area, &[]),
        ),
        (
            "top_view",
            "A plan of an area or of the whole map from above: coordinate grid with x/y on the edges, scale bar, outlines and id boxes of the bigger objects (blue block, red thing, green terrain). Returns grid (pixel-to-Source mapping), the labelled objects (id, kind, class, model, name, box) and the picture.",
            obj(top, &[]),
        ),
        (
            "walkthrough",
            "Frames at a player's eye height along a path (points, or from and to), one every `step` units, each on the floor under it, looking along the path; on one sheet with each frame's number, position and yaw. Returns every frame's eye position and angles, view_id and camera.",
            obj(walk, &[]),
        ),
        (
            "trace_ray",
            "A ray through the map as it is drawn (blocks, terrain, models by their mesh, things without a model by their box): the first surface hit with object kind, id, class, model, face side and material, point, normal, distance and enter (true: the ray goes into the object there, false: comes out of it; a ray starting inside something meets its way out first, see starts_inside); with all=true every surface along the way, thin ones too, nearest first. One exact trace along the ray. Unlike raycast (what a click would pick) it sees what the pictures show and gives faces.",
            obj(ray, &["from"]),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_schemas_are_objects() {
        let t = tools();
        assert_eq!(t.iter().map(|t| t.0).collect::<Vec<_>>(), NAMES.to_vec());
        for (n, _, s) in &t {
            assert_eq!(s["type"], "object", "{n}");
            assert_eq!(s["additionalProperties"], false, "{n}");
        }
    }

    #[test]
    fn requests_parse() {
        let a: Action = serde_json::from_value(json!({"cmd": "inspect_object", "object": 5, "isolate": true})).unwrap();
        assert!(matches!(a, Action::InspectObject(InspectReq { id: Some(5), isolate: Some(IsoArg::On(true)), .. })));
        let a: Action = serde_json::from_value(json!({"cmd": "inspect_object", "ids": [5], "isolate": {"margin": 0}})).unwrap();
        assert!(matches!(a, Action::InspectObject(InspectReq { isolate: Some(IsoArg::Spec(IsoSpec { margin: Some(m), .. })), .. }) if m == 0.0));
        assert!(serde_json::from_value::<Action>(json!({"cmd": "look_at", "object": 5, "nope": 1})).is_err());
        let a: Action = serde_json::from_value(json!({"cmd": "fly_to", "pos": [0, 0, 64], "angles": [0, 90, 0]})).unwrap();
        assert!(matches!(a, Action::FlyTo(_)));
        let a: Action = serde_json::from_value(json!({"cmd": "render_area", "min": [0, 0], "max": [512, 512], "tiles": 2})).unwrap();
        assert!(matches!(a, Action::RenderArea(_)));
        let a: Action = serde_json::from_value(json!({"cmd": "top_view"})).unwrap();
        assert!(matches!(a, Action::TopView(_)));
        let a: Action = serde_json::from_value(json!({"cmd": "walkthrough", "from": [0, 0, 0], "to": [512, 0, 0]})).unwrap();
        assert!(matches!(a, Action::Walkthrough(_)));
        let a: Action = serde_json::from_value(json!({"cmd": "trace_ray", "from": [0, 0, 0], "dir": [1, 0, 0], "all": true})).unwrap();
        assert!(matches!(a, Action::TraceRay(_)));
        let a: Action = serde_json::from_value(json!({"cmd": "render_view", "passes": ["shaded", "texel"], "isolate": {"ids": [3], "margin": 10}})).unwrap();
        assert!(matches!(a, Action::RenderView(VisionReq { isolate: Some(_), .. })));
    }

    #[test]
    fn inspect_views_face_the_object() {
        // the camera on the north side looks south
        let yaw = (COMPASS.iter().find(|c| c.0 == "n").unwrap().1 + 180.0) % 360.0;
        let d = av::dir_of(0.0, yaw);
        assert!(d[1] < -0.99, "{d:?}");
        assert!(passes_of(&Some(vec!["shaded".into(), "shaded".into(), "wire".into()]), "color").unwrap() == vec!["shaded".to_string(), "wire".to_string()]);
        assert!(passes_of(&Some(vec!["nope".into()]), "color").is_err());
        assert!(iso_of(&Some(IsoArg::On(true)), &[]).is_err());
        assert_eq!(iso_of(&Some(IsoArg::On(true)), &[7]).unwrap().unwrap().ids, vec![7]);
    }

    #[test]
    fn tiles_cover_the_area() {
        let t = tiling([0.0, 0.0, 0.0], [4096.0, 2048.0, 100.0], Some(2048), None, None, 1, false).unwrap();
        assert_eq!((t.nx, t.ny), (2, 1));
        assert!((t.upp - 2.0).abs() < 1e-9);
        assert_eq!((t.tw, t.th), (1024, 1024));
        assert!((t.nx * t.tw) as f64 * t.upp >= 4096.0 && (t.ny * t.th) as f64 * t.upp >= 2048.0);
        let t = tiling([0.0; 3], [1000.0, 1000.0, 1.0], None, None, Some(3), 1, false).unwrap();
        assert_eq!((t.nx, t.ny), (3, 3));
        assert!(tiling([0.0; 3], [100000.0, 10.0, 1.0], None, Some(1.0), None, 1, false).is_err());
        // one tile asked for 4096 px: split so that no picture is shrunk by the renderer's limits
        let t = tiling([0.0; 3], [4096.0, 4096.0, 1.0], Some(4096), None, Some(1), 1, true).unwrap();
        assert!(t.tw <= av::MAX_SIDE && t.th <= av::MAX_SIDE && t.tw as u64 * t.th as u64 <= av::MAX_TRACE_PX, "{t:?}");
        // many passes: each tile within the pixels all passes of one picture may have
        let t = tiling([0.0; 3], [2048.0, 2048.0, 1.0], Some(2048), None, None, 10, true).unwrap();
        assert!(t.tw as u64 * t.th as u64 * 10 <= av::MAX_PX, "{t:?}");
    }

    /// A Source point through its tile's camera to a sheet pixel, and back by the sheet's own grid mapping:
    /// the same point within a pixel, for several sizes and areas, negative ones too.
    #[test]
    fn sheet_pixels_map_back_to_the_source_points() {
        let cases: [(D3, D3, Option<u32>, Option<f64>, Option<u32>); 5] = [
            ([0.0, 0.0, 0.0], [4096.0, 4096.0, 256.0], Some(4096), None, Some(1)),
            ([-3000.0, -1700.0, -64.0], [1234.5, 777.25, 300.0], Some(2500), None, None),
            ([-16384.0, -16384.0, 0.0], [-12000.0, -9000.0, 512.0], None, Some(3.3), None),
            ([10.0, 20.0, 0.0], [90.0, 50.0, 10.0], Some(64), None, Some(2)),
            ([-500.0, 300.0, 0.0], [700.0, 2900.0, 64.0], Some(1500), None, Some(3)),
        ];
        for (lo, hi, size, upp, tiles) in cases {
            let t = tiling(lo, hi, size, upp, tiles, 1, true).unwrap();
            let v00 = t.view(0, 0, lo[2], hi[2]);
            let o = add(v00.pos, add(mul(v00.right, -(v00.w as f64) * t.upp / 2.0), mul(v00.up, v00.h as f64 * t.upp / 2.0)));
            let (x0, y0) = (o[0], o[1]);
            assert!((x0 - lo[0]).abs() < 1e-6 && (y0 - hi[1]).abs() < 1e-6);
            for k in 0..60 {
                let f = |a: f64, b: f64, s: f64| a + (b - a) * ((s * 0.618_034).fract());
                let p = [f(lo[0], hi[0], k as f64 + 0.3), f(lo[1], hi[1], k as f64 * 1.7 + 0.1), (lo[2] + hi[2]) / 2.0];
                let (i, j) = (((p[0] - x0) / t.upp / t.tw as f64).floor() as u32, ((y0 - p[1]) / t.upp / t.th as f64).floor() as u32);
                let v = t.view(i.min(t.nx - 1), j.min(t.ny - 1), lo[2], hi[2]);
                assert_eq!((v.w, v.h), (t.tw, t.th), "the renderer keeps the tile's size");
                let q = v.project(p).unwrap();
                assert!((0.0..=t.tw as f64).contains(&q[0]) && (0.0..=t.th as f64).contains(&q[1]), "{p:?} -> {q:?}");
                let (sx, sy) = (i.min(t.nx - 1) as f64 * t.tw as f64 + q[0], j.min(t.ny - 1) as f64 * t.th as f64 + q[1]);
                let back = [x0 + sx * t.upp, y0 - sy * t.upp];
                assert!((back[0] - p[0]).abs() <= t.upp && (back[1] - p[1]).abs() <= t.upp, "{p:?} -> {back:?} at {}", t.upp);
            }
        }
    }

    #[test]
    fn plans_are_sized_before_they_run() {
        assert_eq!(sheet_dims(&[(40, 30), (20, 30), (40, 30)], 2), (2 * 40 + 3 * GAP, 2 * (30 + CAPTION) + 3 * GAP, 40, 30 + CAPTION));
        let sub = |w: u32| Sub { pick: false, req: VisionReq { width: Some(w), height: Some(w * 9 / 16), ..Default::default() }, key: "f".into(), caption: String::new() };
        let walk = |n: usize, w: u32, passes: usize| Plan {
            subs: (0..n).map(|_| sub(w)).collect(),
            shape: Shape::Sheets { groups: vec![Group { key: "frames", subs: (0..n).collect(), layout: Layout::Sheet { cols: 4 } }], objects: None },
            head: json!({}),
            passes: vec!["color".to_string(); passes],
            out: Out { dir: None, name: None, overwrite: false, inline: false, files: false },
            occl: None,
        };
        let (sheet, all) = plan_px(&walk(8, 480, 1));
        assert!(sheet < MAX_SHEET_PX && all == 8 * 480 * 270);
        let (_, all) = plan_px(&walk(32, 1024, 10));
        assert!(all > MAX_SERIES_PX, "32 big frames with 10 passes are refused before any is made");
    }

    #[test]
    fn texel_colour_follows_the_worse_direction() {
        // 4 texels a unit along u, 1 along v: the face is stretched, not "about right"
        let kv: Vec<(String, String)> = vec![("material".into(), "brick/a".into()), ("uaxis".into(), "[1 0 0 0] 0.25".into()), ("vaxis".into(), "[0 -1 0 0] 1".into())];
        let f = side_face(&kv, Some([0.0, 0.0, 1.0]));
        let (a, b) = f.density.unwrap();
        assert!((a - 4.0).abs() < 1e-9 && (b - 1.0).abs() < 1e-9, "{a} {b}");
        assert_eq!(f.worst_density(), Some(1.0));
        assert_eq!(texel_color(f.worst_density().unwrap()), texel_color(1.0));
        // the axes lying across the face: projected, the density along the face is what counts
        let kv: Vec<(String, String)> = vec![("uaxis".into(), "[1 0 0 0] 0.25".into()), ("vaxis".into(), "[0 0 1 0] 0.25".into())];
        let (a, b) = side_face(&kv, Some([0.0, 0.0, 1.0])).density.unwrap();
        assert!((a - 4.0).abs() < 1e-9 && b < 1e-6, "v runs along the normal: no texels across the face");
    }

    #[test]
    fn overlap_search_covers_the_view_pyramid() {
        let v = av::eye_view([100.0, -50.0, 64.0], [10.0, 30.0], 62f64.to_radians(), 640, 360);
        let (lo, hi) = view_box(&v);
        for (x, y) in [(0.5, 0.5), (639.5, 359.5), (320.0, 180.0), (10.0, 350.0)] {
            let (o, d) = v.ray(x, y);
            for t in [1.0, 500.0, 1900.0] {
                let p = add(o, mul(d, t));
                assert!((0..3).all(|k| p[k] >= lo[k] - 1e-6 && p[k] <= hi[k] + 1e-6), "{p:?} outside {lo:?} {hi:?}");
            }
        }
    }

    #[test]
    fn ray_answer_names_the_way_out() {
        let head = json!({"from": [0, 0, 0]});
        let v = json!({"hits": [{"id": 7, "enter": false, "distance": 3.0}, {"id": 8, "enter": true, "distance": 9.0}, {"id": 8, "enter": false, "distance": 9.01}]});
        let r = RayRun { all: true, max_hits: 2 };
        let a = r.answer(&head, &v);
        assert_eq!(a["starts_inside"], 7);
        assert_eq!(a["hits"].as_array().unwrap().len(), 2);
        assert_eq!(a["hits_total"], 3);
        assert_eq!(a["first"]["id"], 7);
        assert!(plan_ray(RayReq { from: [0.0; 3], ..Default::default() }).is_err());
        assert!(plan_ray(RayReq { from: [0.0; 3], to: Some([0.0; 3]), ..Default::default() }).is_err());
        // a vertical ray keeps exactly its direction: no camera in between
        let p = plan_ray(RayReq { from: [5.0, 6.0, 100.0], dir: Some([0.0, 0.0, -3.0]), ..Default::default() }).unwrap();
        assert_eq!(p.subs[0].req.ray.unwrap().d, [0.0, 0.0, -1.0]);
    }

    fn map_world(revision: u64) -> World {
        let mut w = World::new();
        let doc = crate::doc::Doc::from_text("x.vmf".into(), "world\n{\n\t\"id\" \"1\"\n}\n".into()).unwrap();
        let bvh = Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(crate::editor::Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision,
            saved_revision: 0,
            touched: HashSet::new(),
            found: HashMap::new(),
        });
        w.insert_resource(crate::Loaded { done: true, at: Some(Instant::now()), ..Default::default() });
        w
    }

    #[test]
    fn a_series_belongs_to_one_map() {
        let mut w = map_world(5);
        let b = Bind::now(&w, None).unwrap();
        assert!(b.check(&w).is_ok());
        // an edit between two pictures
        w.resource_mut::<crate::editor::Editor>().revision += 1;
        assert_eq!(b.check(&w), Err(MAP_CHANGED.to_string()));
        // another tab: another opening of a map
        let mut w = map_world(5);
        let b = Bind::now(&w, None).unwrap();
        w.resource_mut::<crate::editor::Editor>().doc.opened += 1;
        assert!(b.check(&w).is_err());
        // reloaded, or closed
        let mut w = map_world(5);
        let b = Bind::now(&w, None).unwrap();
        w.resource_mut::<crate::Loaded>().at = Some(Instant::now() + Duration::from_secs(1));
        assert!(b.check(&w).is_err());
        w.remove_resource::<crate::editor::Editor>();
        assert!(b.check(&w).is_err());
    }

    #[test]
    fn walk_points_every_step() {
        let p = walk_points(&[[0.0, 0.0, 0.0], [300.0, 0.0, 0.0], [300.0, 200.0, 0.0]], 100.0, 32).unwrap();
        let xs: Vec<[f64; 2]> = p.iter().map(|(q, _)| [q[0], q[1]]).collect();
        assert_eq!(xs, vec![[0.0, 0.0], [100.0, 0.0], [200.0, 0.0], [300.0, 0.0], [300.0, 100.0], [300.0, 200.0]]);
        assert_eq!(p[0].1, 0.0);
        assert_eq!(p[4].1, 90.0);
        assert_eq!(p[5].1, 90.0);
        assert!(walk_points(&[[0.0; 3], [10000.0, 0.0, 0.0]], 10.0, 32).is_err());
        assert!(walk_points(&[[0.0; 3]], 10.0, 32).is_err());
    }

    #[test]
    fn faces_and_colours() {
        assert_eq!(axis_scale("[1 0 0 12.5] 0.25"), Some(0.25));
        assert_eq!(axis_scale("[1 0 0 0] -0.5"), Some(0.5));
        assert_eq!(axis_scale("[1 0 0 0]"), None);
        assert_eq!(material_color("Wood/WoodWall009a"), material_color("WOOD/woodwall009a"));
        assert_ne!(material_color("wood/a"), material_color("brick/b"));
        assert_eq!(material_color("TOOLS/TOOLSPLAYERCLIP"), [210, 70, 210]);
        assert_eq!(texel_color(4.0), [60, 200, 70]);
        assert_eq!(texel_color(1.0), [40, 80, 230]);
        assert_eq!(texel_color(64.0), [230, 50, 40]);
        assert!(pass_info("texel")["legend"].as_array().unwrap().len() == 7);
        assert!(pass_info("collision")["legend"].as_array().unwrap().len() == COLLISION.len());
    }

    fn box_text(lo: D3, hi: D3, mat: &str, scale: f64) -> String {
        let p = |x: f64, y: f64, z: f64| format!("({x} {y} {z})");
        let side = |id: u32, plane: String| format!("side\n{{\n\"id\" \"{id}\"\n\"plane\" \"{plane}\"\n\"material\" \"{mat}\"\n\"uaxis\" \"[1 0 0 0] {scale}\"\n\"vaxis\" \"[0 -1 0 0] {scale}\"\n}}\n");
        let (a, b) = (lo, hi);
        let mut s = String::from("solid\n{\n\"id\" \"1\"\n");
        s += &side(2, format!("{} {} {}", p(a[0], b[1], b[2]), p(b[0], b[1], b[2]), p(b[0], a[1], b[2])));
        s += &side(3, format!("{} {} {}", p(a[0], a[1], a[2]), p(b[0], a[1], a[2]), p(b[0], b[1], a[2])));
        s += &side(4, format!("{} {} {}", p(a[0], b[1], b[2]), p(a[0], a[1], b[2]), p(a[0], a[1], a[2])));
        s += &side(5, format!("{} {} {}", p(b[0], b[1], a[2]), p(b[0], a[1], a[2]), p(b[0], a[1], b[2])));
        s += &side(6, format!("{} {} {}", p(b[0], b[1], b[2]), p(a[0], b[1], b[2]), p(a[0], b[1], a[2])));
        s += &side(7, format!("{} {} {}", p(b[0], a[1], a[2]), p(a[0], a[1], a[2]), p(a[0], a[1], b[2])));
        s + "}\n"
    }

    /// A 2x2 top view of a 64-unit box: every pixel on its top face, picked out as its side.
    #[test]
    fn face_map_finds_the_top_side() {
        let text = box_text([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "brick/a", 0.25);
        let solid = crate::brushedit::parse(&text).expect("box parses");
        let (_, planes) = crate::brush::solid_faces(&solid);
        let top = planes.iter().position(|p| p.as_ref().is_some_and(|p| p.n[2] > 0.99)).expect("a top plane");
        let view = av::ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], None, Some(16), Some(16));
        let (w, h) = (view.w, view.h);
        let n = (w * h) as usize;
        // the camera plane stands 8 units over the top (ortho_view's margin)
        let f = Frame { w, h, t: vec![8.0; n], n: vec![av::normal_rgb([0.0, 0.0, 1.0]); n], obj: vec![1; n] };
        let objs = vec![av::Obj { kind: "block", id: 11, class: "worldspawn".into(), model: None, name: None, entity: None, side: None, material: None, lo: [0.0; 3], hi: [64.0; 3], tag: "solid" }];
        let scene = Scene::for_tests(objs);
        let texts = HashMap::from([(11u64, text)]);
        let fm = face_map(&f, &scene, &view, &texts);
        assert!(fm.face.iter().all(|i| *i as usize == top), "{:?}", &fm.face[..4]);
        assert_eq!(fm.faces[top].material, "brick/a");
        assert_eq!(fm.faces[top].scale, Some((0.25, 0.25)));
        let qa = Qa::default();
        for pass in QA_PASSES {
            let img = paint(pass, &f, &scene, &view, &fm, &qa);
            assert_eq!(img.dimensions(), (w, h));
            assert_ne!(img.get_pixel(1, 1).0, BG, "{pass}");
        }
        let tex = paint("texel", &f, &scene, &view, &fm, &qa);
        assert_eq!(tex.get_pixel(0, 0).0, shade(texel_color(4.0), 0.65 + 0.35 * light(decode(av::normal_rgb([0.0, 0.0, 1.0])))));
        let wire = paint("wire", &f, &scene, &view, &fm, &qa);
        assert_eq!(wire.get_pixel(3, 3).0, paint("shaded", &f, &scene, &view, &fm, &qa).get_pixel(3, 3).0, "no edge inside one face");
    }

    #[test]
    fn sheets_and_grid() {
        let a = RgbImage::from_pixel(40, 30, Rgb([200, 0, 0]));
        let b = RgbImage::from_pixel(20, 30, Rgb([0, 200, 0]));
        let s = sheet(&[(a.clone(), "A".into()), (b.clone(), "B".into()), (a.clone(), "C".into())], 2);
        assert_eq!(s.dimensions(), (2 * 40 + 3 * GAP, 2 * (30 + CAPTION) + 3 * GAP));
        assert_eq!(s.get_pixel(GAP + 1, GAP + CAPTION + 1).0, [200, 0, 0]);
        assert_eq!(grid_step(4096.0, 4.0, 64.0), 512.0);
        assert_eq!(grid_step(100.0, 0.1, 64.0), 16.0);
        let img = RgbImage::from_pixel(256, 128, Rgb([0, 0, 0]));
        let (g, meta) = grid_frame(&img, -256.0, 128.0, 2.0, Some(128.0));
        assert_eq!(g.dimensions(), (256 + FRAME_L + FRAME_R, 128 + FRAME_T + FRAME_B));
        // x = 0 is 128 px in, a brighter line
        let on = g.get_pixel(FRAME_L + 128, FRAME_T + 10).0;
        let off = g.get_pixel(FRAME_L + 120, FRAME_T + 10).0;
        assert!(on[0] > 100 && off[0] == 0, "{on:?} {off:?}");
        assert_eq!(meta["step"], 128.0);
        // y = 0 lies 64 px down
        assert!(g.get_pixel(FRAME_L + 10, FRAME_T + 64).0[0] > 100);
        let mut t = RgbImage::new(40, 12);
        draw_text(&mut t, 0, 0, "N-1", [255, 255, 255]);
        assert_eq!(t.get_pixel(0, 0).0, [255, 255, 255]);
    }

    #[test]
    fn view_box_holds_the_ortho_area() {
        let v = av::ortho_view([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0], [100.0, 50.0, 10.0], Some(1.0), None, None);
        let (lo, hi) = view_box(&v);
        assert!(lo[0] <= 0.0 && lo[1] <= 0.0 && hi[0] >= 100.0 && hi[1] >= 50.0 && lo[2] <= 0.0 && hi[2] >= 10.0, "{lo:?} {hi:?}");
    }
}
