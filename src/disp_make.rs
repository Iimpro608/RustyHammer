//! Faces into terrain and back: «Сделать рельефом» puts a flat displacement on a selected face (a big face of a
//! box is cut into squares of at most TILE first), «Убрать рельеф» takes it off, «Сшить» makes the borders of the
//! selected terrain meet the terrain around it. What vbsp++ refuses is refused here, in Russian.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use bevy_egui::{egui, EguiContexts};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::actions::{Action, ActionResult, Actions};
use crate::brush::V3;
use crate::brushes::Brushes;
use crate::doc::SolidOwner;
use crate::editor::Editor;
use crate::faces::FaceSel;
use crate::terrain::Terrain;
use crate::ui::theme;

/// Longest side of one displacement made from a big face.
pub const TILE: f64 = 512.0;
/// Heights farther apart than this are not taken as one border by «Сшить».
const SEW_Z: f64 = 32.0;

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct DispReq {
    pub op: String,
    #[serde(default)]
    pub power: Option<u32>,
    /// [brush id, side index]; default: the faces selected with «Грани».
    #[serde(default)]
    pub faces: Option<Vec<[u64; 2]>>,
    /// «Новый рельеф»: [x0, y0, x1, y1] and the height the drag started on; `on` arms or disarms the drawing.
    #[serde(default)]
    pub rect: Option<[f64; 4]>,
    #[serde(default)]
    pub at: Option<f64>,
    #[serde(default)]
    pub on: Option<bool>,
    /// `path_apply`: the points clicked, [x, y] each; `ramp_apply`: its two ends. Heights are the ground's.
    #[serde(default)]
    pub points: Option<Vec<[f64; 2]>>,
    /// Path or ramp width; the card's when left out.
    #[serde(default)]
    pub width: Option<f64>,
    /// `stamp_apply`: hill, mound, pit, crater or ditch, at `pos`, radius `size`, turned `turn` degrees,
    /// height from `strength`; the card's for whatever is left out.
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub pos: Option<[f64; 2]>,
    #[serde(default)]
    pub size: Option<f64>,
    #[serde(default)]
    pub turn: Option<f64>,
    #[serde(default)]
    pub strength: Option<f64>,
    /// `paint_add`: the material whose texture joins the «Красить» palette of this map.
    #[serde(default)]
    pub material: Option<String>,
}

/// What the «Рельеф» block of the faces card shows.
#[derive(Clone, Default, Debug)]
pub struct DispView {
    pub faces: usize,
    pub displaced: usize,
    /// Faces that can be made into terrain, and why the others cannot.
    pub ready: usize,
    pub refusals: Vec<String>,
    /// How many squares the ready faces become.
    pub tiles: usize,
}

#[derive(Resource)]
pub struct DispUi {
    pub power: u32,
    seen: (u64, BTreeSet<(u64, usize)>),
    pub view: DispView,
}

impl Default for DispUi {
    fn default() -> Self {
        DispUi { power: 3, seen: (u64::MAX, BTreeSet::new()), view: DispView::default() }
    }
}

const VIEW: &str = "disp_make_view";

pub fn add(app: &mut App) {
    app.init_resource::<DispUi>().add_systems(Update, (refresh.after(crate::actions::run_actions), publish.after(refresh)));
}

// ------------------------------------------------------------------------------------------ brush text

/// A side block of a brush text by lines: where it is, its material and plane, the span of its dispinfo.
pub(crate) struct SideSpan {
    pub start: usize,
    pub end: usize,
    pub material: String,
    pub plane: String,
    pub disp: Option<(usize, usize)>,
    pub power: Option<String>,
}

pub(crate) fn kv(line: &str) -> Option<(&str, &str)> {
    let t = line.trim().strip_prefix('"')?;
    let (k, rest) = t.split_once('"')?;
    let v = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some((k, v))
}

pub(crate) fn side_spans(lines: &[&str]) -> Vec<SideSpan> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "side" {
            i += 1;
            continue;
        }
        let mut s = SideSpan { start: i, end: i, material: String::new(), plane: String::new(), disp: None, power: None };
        let mut depth = 0i32;
        let mut j = i + 1;
        let mut disp_at = None;
        while j < lines.len() {
            let l = lines[j].trim();
            if l == "{" {
                depth += 1;
            } else if l == "}" {
                depth -= 1;
                if depth == 1 {
                    if let Some(a) = disp_at.take() {
                        s.disp = Some((a, j));
                    }
                }
                if depth == 0 {
                    break;
                }
            } else if depth == 1 {
                if l == "dispinfo" {
                    disp_at = Some(j);
                } else if let Some((k, v)) = kv(l) {
                    match k {
                        "material" => s.material = v.to_string(),
                        "plane" => s.plane = v.to_string(),
                        _ => {}
                    }
                }
            } else if depth == 2 && disp_at.is_some() {
                if let Some(("power", v)) = kv(l) {
                    s.power = Some(v.to_string());
                }
            }
            j += 1;
        }
        s.end = j;
        out.push(s);
        i = j + 1;
    }
    out
}

fn nl_of(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn num(v: f64) -> String {
    crate::sculpt::fmt(if v.abs() < 1e-9 { 0.0 } else { v }, 6)
}

/// A flat dispinfo block as Hammer and the generator write it.
fn dispinfo(start: V3, normal: V3, power: u32, depth: usize, nl: &str, dist: Option<&[Vec<f64>]>) -> String {
    let n = (1usize << power) + 1;
    let t = "\t".repeat(depth);
    let rows = |name: &str, row: &str, count: usize| {
        let mut s = format!("{t}\t{name}{nl}{t}\t{{{nl}");
        for r in 0..count {
            s.push_str(&format!("{t}\t\t\"row{r}\" \"{row}\"{nl}"));
        }
        s.push_str(&format!("{t}\t}}{nl}"));
        s
    };
    let nrm = format!("{} {} {}", num(normal[0]), num(normal[1]), num(normal[2]));
    let rep = |x: &str, k: usize| vec![x; k].join(" ");
    let tag = if normal[2] >= 0.7 { "9" } else { "1" };
    let mut s = format!("{t}dispinfo{nl}{t}{{{nl}");
    for (k, v) in [
        ("power", power.to_string()),
        ("startposition", format!("[{} {} {}]", num(start[0]), num(start[1]), num(start[2]))),
        ("flags", "0".into()),
        ("elevation", "0".into()),
        ("subdiv", "0".into()),
    ] {
        s.push_str(&format!("{t}\t\"{k}\" \"{v}\"{nl}"));
    }
    s.push_str(&rows("normals", &rep(&nrm, n), n));
    match dist {
        Some(d) => {
            s.push_str(&format!("{t}\tdistances{nl}{t}\t{{{nl}"));
            for (r, row) in d.iter().enumerate() {
                let v: Vec<String> = row.iter().map(|x| num(*x)).collect();
                s.push_str(&format!("{t}\t\t\"row{r}\" \"{}\"{nl}", v.join(" ")));
            }
            s.push_str(&format!("{t}\t}}{nl}"));
        }
        None => s.push_str(&rows("distances", &rep("0", n), n)),
    }
    s.push_str(&rows("offsets", &rep("0 0 0", n), n));
    s.push_str(&rows("offset_normals", &rep(&nrm, n), n));
    s.push_str(&rows("alphas", &rep("0", n), n));
    s.push_str(&rows("triangle_tags", &rep(tag, 2 * (n - 1)), n - 1));
    s.push_str(&format!("{t}\tallowed_verts{nl}{t}\t{{{nl}{t}\t\t\"10\" \"{}\"{nl}{t}\t}}{nl}", rep("-1", 10)));
    s.push_str(&format!("{t}}}"));
    s
}

/// The power of side `side`'s displacement as written.
pub(crate) fn side_power(text: &str, side: usize) -> Option<u32> {
    let lines: Vec<&str> = text.split(nl_of(text)).collect();
    side_spans(&lines).into_iter().nth(side)?.power?.trim().parse().ok()
}

/// The text with side `p.side`'s dispinfo written whole from the patch, for a patch whose power changed. The start
/// corner, flags and subdivision stay; the elevation is folded into the offsets.
pub(crate) fn rewrite_disp(text: &str, p: &crate::terrain::Patch) -> Option<String> {
    let nl = nl_of(text);
    let lines: Vec<&str> = text.split(nl).collect();
    let (a, b) = side_spans(&lines).into_iter().nth(p.side)?.disp?;
    let old = |k: &str| lines[a..=b].iter().find_map(|l| kv(l).filter(|(x, _)| *x == k).map(|(_, v)| v.to_string()));
    let start = old("startposition")?;
    let t = &lines[a][..lines[a].len() - lines[a].trim_start().len()];
    let n = p.n;
    let v3 = |v: V3| format!("{} {} {}", num(v[0]), num(v[1]), num(v[2]));
    let mut s = vec![format!("{t}dispinfo"), format!("{t}{{")];
    for (k, v) in [
        ("power", p.power.to_string()),
        ("startposition", start),
        ("flags", old("flags").unwrap_or_else(|| "0".into())),
        ("elevation", "0".into()),
        ("subdiv", old("subdiv").unwrap_or_else(|| "0".into())),
    ] {
        s.push(format!("{t}\t\"{k}\" \"{v}\""));
    }
    let mut block = |name: &str, rows: Vec<String>| {
        s.push(format!("{t}\t{name}"));
        s.push(format!("{t}\t{{"));
        for (r, row) in rows.iter().enumerate() {
            s.push(format!("{t}\t\t\"row{r}\" \"{row}\""));
        }
        s.push(format!("{t}\t}}"));
    };
    let per = |f: &dyn Fn(usize) -> String| (0..n).map(|r| (0..n).map(|c| f(r * n + c)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    block("normals", per(&|i| v3(p.nrm[i])));
    block("distances", per(&|i| num(p.dist[i])));
    block("offsets", per(&|i| v3([p.base[i][0] - p.flat[i][0], p.base[i][1] - p.flat[i][1], p.base[i][2] - p.flat[i][2]])));
    block("offset_normals", per(&|_| v3(p.normal)));
    block("alphas", per(&|i| num(p.alpha[i].clamp(0.0, 255.0))));
    let tag = if p.normal[2] >= 0.7 { "9" } else { "1" };
    block("triangle_tags", vec![vec![tag; 2 * (n - 1)].join(" "); n - 1]);
    s.push(format!("{t}\tallowed_verts"));
    s.push(format!("{t}\t{{"));
    s.push(format!("{t}\t\t\"10\" \"{}\"", vec!["-1"; 10].join(" ")));
    s.push(format!("{t}\t}}"));
    s.push(format!("{t}}}"));
    let mut out: Vec<String> = lines[..a].iter().map(|l| l.to_string()).collect();
    out.extend(s);
    out.extend(lines[b + 1..].iter().map(|l| l.to_string()));
    Some(out.join(nl))
}

/// The `alphas` rows of the solid's displacement replaced by `rows` (0 shows $basetexture, 255 $basetexture2).
pub(crate) fn set_alpha_rows(text: &str, rows: &[Vec<f64>]) -> String {
    let nl = nl_of(text);
    let mut out: Vec<String> = Vec::new();
    let mut state = 0;
    for line in text.split(nl) {
        let s = line.trim();
        match state {
            0 if s == "alphas" => state = 1,
            1 if s == "{" => state = 2,
            2 if s == "}" => state = 3,
            2 => {
                if let Some(r) = s.strip_prefix("\"row").and_then(|r| r.split('"').next()).and_then(|r| r.parse::<usize>().ok()) {
                    if let Some(row) = rows.get(r) {
                        let ind = &line[..line.len() - line.trim_start().len()];
                        let v: Vec<String> = row.iter().map(|a| num(a.clamp(0.0, 255.0))).collect();
                        out.push(format!("{ind}\"row{r}\" \"{}\"", v.join(" ")));
                        continue;
                    }
                }
            }
            _ => {}
        }
        out.push(line.to_string());
    }
    out.join(nl)
}

/// Every alpha of the solid's displacement set to `a`.
pub(crate) fn set_alphas(text: &str, a: f64) -> String {
    let n = text.lines().find_map(|l| l.trim().strip_prefix("\"power\" \"").and_then(|p| p.trim_end_matches('"').parse::<u32>().ok())).map_or(0, |p| (1usize << p) + 1);
    set_alpha_rows(text, &vec![vec![a; n]; n])
}

/// The alpha most of the solid's displacement vertices carry.
pub(crate) fn main_alpha(text: &str) -> Option<f64> {
    let mut seen = false;
    let mut count: std::collections::BTreeMap<i64, usize> = std::collections::BTreeMap::new();
    let mut inside = false;
    for l in text.lines() {
        let s = l.trim();
        if s == "alphas" {
            seen = true;
            continue;
        }
        if seen && s == "{" {
            inside = true;
            continue;
        }
        if inside && s == "}" {
            break;
        }
        if inside {
            if let Some(v) = s.split('"').nth(3) {
                for x in v.split_whitespace().filter_map(|t| t.parse::<f64>().ok()) {
                    *count.entry(x.round() as i64).or_default() += 1;
                }
            }
        }
    }
    count.into_iter().max_by_key(|(_, c)| *c).map(|(a, _)| a as f64)
}

/// The face polygon and normal of side `side`.
fn face(text: &str, side: usize) -> Option<(Vec<V3>, V3)> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    faces.into_iter().find(|f| f.side_index == side).map(|f| (f.verts, f.normal))
}

/// The side of `text` whose plane points are those of `plane` (as written).
fn side_index(text: &str, plane: &str) -> Option<usize> {
    let lines: Vec<&str> = text.split(nl_of(text)).collect();
    side_spans(&lines).iter().position(|s| s.plane == plane)
}

fn with_disp(text: &str, side: usize, power: u32) -> Result<String, String> {
    with_disp_rows(text, side, power, None)
}

/// A displacement on side `side`, with these distances (rows along the face's second axis from the start corner)
/// or flat.
pub(crate) fn with_disp_rows(text: &str, side: usize, power: u32, dist: Option<&[Vec<f64>]>) -> Result<String, String> {
    let nl = nl_of(text);
    let (poly, normal) = face(text, side).ok_or("грань не читается")?;
    // the corner nearest −∞ on every axis, as the generator does (min x, min y on the ground): rows then run the
    // same way as on the generator's terrain
    let start = *poly.iter().min_by(|a, b| (a[0] + a[1] + a[2]).total_cmp(&(b[0] + b[1] + b[2]))).ok_or("пустая грань")?;
    let start = start.map(|c| (c * 1000.0).round() / 1000.0);
    let lines: Vec<&str> = text.split(nl).collect();
    let spans = side_spans(&lines);
    let s = spans.get(side).ok_or("нет такой стороны")?;
    let depth = lines[s.start].len() - lines[s.start].trim_start_matches('\t').len() + 1;
    let block = dispinfo(start, normal, power, depth, nl, dist);
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    out.insert(s.end, block);
    Ok(out.join(nl))
}

fn without_disp(text: &str, side: usize) -> Option<String> {
    let nl = nl_of(text);
    let lines: Vec<&str> = text.split(nl).collect();
    let s = side_spans(&lines).into_iter().nth(side)?;
    let (a, b) = s.disp?;
    let mut out: Vec<&str> = lines.clone();
    out.drain(a..=b);
    Some(out.join(nl))
}

/// Why this face cannot be made into terrain, in the owner's words; None when it can.
fn refusal(world: &World, id: u64, side: usize) -> Option<String> {
    let ed = world.resource::<Editor>();
    let Some(text) = ed.doc.solid(id) else { return Some("блока больше нет".into()) };
    match ed.doc.solid_owner(id) {
        Some(SolidOwner::World) => {}
        Some(o) => {
            let class = match o {
                SolidOwner::New { kv, .. } => kv.iter().find(|(k, _)| k == "classname").map(|(_, v)| v.clone()),
                SolidOwner::Entity(e) => ed.doc.owner_kv(&SolidOwner::Entity(*e)).and_then(|kv| kv.iter().find(|(k, _)| k == "classname").map(|(_, c)| c.clone())),
                SolidOwner::World => None,
            };
            return Some(format!("блок входит в «{}»: рельеф бывает только у блоков мира, такой карта не соберёт", class.unwrap_or_else(|| "сущность".into())));
        }
        None => return Some("блока больше нет".into()),
    }
    let lines: Vec<&str> = text.split(nl_of(text)).collect();
    let spans = side_spans(&lines);
    let s = spans.get(side)?;
    if s.disp.is_some() {
        return Some("эта грань уже рельеф".into());
    }
    let m = s.material.to_uppercase();
    if m.starts_with("TOOLS/") {
        return Some("грань служебная (nodraw и другие TOOLS): на ней рельеф не строится — сначала смените материал".into());
    }
    let Some((poly, _)) = face(text, side) else { return Some("грань не читается".into()) };
    if poly.len() != 4 {
        return Some(format!("у грани {} углов: рельеф делается только из четырёхугольной", poly.len()));
    }
    None
}

/// The box cut into squares of at most TILE across the face; one text when it needs no cut or is not a box.
fn tiles(b: &Brushes, id: u64, text: &str, side: usize) -> Vec<String> {
    let Some(info) = b.info.get(&id) else { return vec![text.to_string()] };
    let g = &info.geo;
    if !crate::water::is_box(g) {
        return vec![text.to_string()];
    }
    let Some((_, normal)) = face(text, side) else { return vec![text.to_string()] };
    let up = (0..3).max_by(|a, c| normal[*a].abs().total_cmp(&normal[*c].abs())).unwrap();
    let axes: Vec<usize> = (0..3).filter(|k| *k != up).collect();
    let cuts = |k: usize| {
        let (lo, hi) = (g.lo[k], g.hi[k]);
        let n = ((hi - lo) / TILE - 1e-6).ceil().max(1.0) as usize;
        (0..=n).map(|i| if i == n { hi } else { (lo + (hi - lo) * i as f64 / n as f64).round() }).collect::<Vec<f64>>()
    };
    let (ca, cb) = (cuts(axes[0]), cuts(axes[1]));
    if ca.len() == 2 && cb.len() == 2 {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    for wa in ca.windows(2) {
        for wb in cb.windows(2) {
            let Some(t) = crate::water::move_coord(text, axes[0], &[(g.lo[axes[0]], wa[0]), (g.hi[axes[0]], wa[1])]) else { return vec![text.to_string()] };
            let Some(t) = crate::water::move_coord(&t, axes[1], &[(g.lo[axes[1]], wb[0]), (g.hi[axes[1]], wb[1])]) else { return vec![text.to_string()] };
            out.push(t);
        }
    }
    out
}

fn selected(world: &World, r: &DispReq) -> Vec<(u64, usize)> {
    match &r.faces {
        Some(f) => f.iter().map(|[a, b]| (*a, *b as usize)).collect(),
        None => world.resource::<FaceSel>().faces.iter().copied().collect(),
    }
}

fn is_disp(world: &World, id: u64, side: usize) -> bool {
    let ed = world.resource::<Editor>();
    ed.doc.solid(id).is_some_and(|t| {
        let lines: Vec<&str> = t.split(nl_of(t)).collect();
        side_spans(&lines).get(side).is_some_and(|s| s.disp.is_some())
    })
}

/// The terrain face a Source ray meets first, and how far along the ray: (brush, side, distance).
pub fn pick(world: &World, o: V3, d: V3) -> Option<(u64, usize, f64)> {
    let t = world.get_resource::<Terrain>()?;
    let (ob, db) = (crate::scene::to_bevy(o), crate::scene::to_bevy(d));
    let (i, dist) = t.pick(Vec3::from_array(ob), Vec3::from_array(db))?;
    let p = &t.patches[i];
    Some((p.solid, p.side, dist as f64))
}

// ------------------------------------------------------------------------------------------ operations

/// «Тропа», «Склон» and «Штамп» as the clicks lay them, for lessons' «Показать»: the same functions, label and
/// single undo step; values given here are set on the card first, as the owner would before clicking.
fn lay_shape(world: &mut World, r: &DispReq) -> ActionResult {
    use crate::shapes::{ground_at, Stamp};
    use crate::ui::UiState;
    let on_ground = |world: &World, p: [f64; 2]| ground_at(world, p[0], p[1]).ok_or_else(|| format!("нет земли под точкой {:.0}, {:.0}", p[0], p[1]));
    let undo0 = world.resource::<crate::editor::History>().undo.len();
    let mut out = json!({});
    match r.op.as_str() {
        "path_apply" => {
            let pts = r.points.as_ref().filter(|p| p.len() >= 2).ok_or("points: две точки или больше")?;
            let pts: Vec<V3> = pts.iter().map(|p| on_ground(world, *p).map(|g| g.1)).collect::<Result<_, _>>()?;
            let (moved, painted) = crate::trail::lay_points(world, pts, r.width);
            out = json!({"moved": moved, "painted": painted, "refined": world.resource::<crate::trail::Trails>().refined, "note": world.resource::<crate::trail::Trails>().note});
        }
        "ramp_apply" => {
            let p = r.points.as_ref().filter(|p| p.len() == 2).ok_or("points: два конца склона")?;
            let a = on_ground(world, p[0])?.1;
            let (under, c) = on_ground(world, p[1])?;
            let w = {
                let t = &mut world.resource_mut::<UiState>().terrain;
                if let Some(w) = r.width {
                    t.ramp_width = (w as f32).clamp(*crate::shapes::WIDTH.start(), *crate::shapes::WIDTH.end());
                }
                t.ramp_a = None;
                t.ramp_width as f64
            };
            let moved = crate::shapes::lay_ramp(world, under, a, c, w);
            out = json!({"moved": moved, "note": world.resource::<UiState>().terrain.ramp_said});
        }
        _ => {
            let (under, c) = on_ground(world, r.pos.ok_or("pos")?)?;
            let (shape, yaw, rad, strength) = {
                let t = &mut world.resource_mut::<UiState>().terrain;
                if let Some(k) = &r.kind {
                    t.stamp = *Stamp::ALL.iter().find(|s| s.code() == k).ok_or_else(|| format!("kind: hill, mound, pit, crater или ditch, не {k}"))?;
                }
                if let Some(y) = r.turn {
                    t.stamp_yaw = y.rem_euclid(360.0) as f32;
                }
                if let Some(s) = r.size {
                    t.radius = (s as f32).clamp(*crate::sculpt::RADIUS.start(), *crate::sculpt::RADIUS.end());
                }
                if let Some(s) = r.strength {
                    t.strength = (s as f32).clamp(*crate::sculpt::STRENGTH.start(), *crate::sculpt::STRENGTH.end());
                }
                (t.stamp, t.stamp_yaw as f64, t.radius as f64, t.strength as f64)
            };
            let moved = crate::shapes::lay_stamp(world, under, c, shape, yaw, rad, strength);
            out = json!({"moved": moved});
        }
    }
    let undo = world.resource::<crate::editor::History>().undo.len();
    out["steps"] = json!(undo - undo0);
    Ok(out)
}

pub fn op(world: &mut World, r: DispReq) -> ActionResult {
    match r.op.as_str() {
        "info" => Ok(info(world, &r)),
        "draw" | "new" | "replace" => crate::disp_new::op(world, &r),
        "palette" | "paint_add" => crate::paint::op(world, &r),
        "auto" => Ok(crate::autopaint::report(world)),
        "shapes" => Ok(crate::shapes::report(world)),
        "path" => Ok(crate::trail::report(world)),
        "path_apply" | "ramp_apply" | "stamp_apply" => lay_shape(world, &r),
        "seams" => Ok(crate::brushes::seams(world, r.rect.ok_or("rect")?)),
        "make" => make(world, &r),
        "remove" => remove(world, &r),
        "sew" => sew(world, &r),
        "wall_make" | "wall_remove" | "wall_seams" | "wall_info" => crate::wallpaint::op(world, &r),
        "power" => {
            let p = r.power.ok_or("power")?;
            if !(2..=4).contains(&p) {
                return Err("густота рельефа — 2, 3 или 4".into());
            }
            world.resource_mut::<DispUi>().power = p;
            Ok(info(world, &r))
        }
        o => Err(format!("unknown disp op {o}")),
    }
}

fn info(world: &mut World, r: &DispReq) -> Value {
    let faces = selected(world, r);
    let v = view(world, &faces);
    json!({
        "faces": faces.iter().map(|f| [f.0, f.1 as u64]).collect::<Vec<_>>(),
        "displaced": v.displaced, "ready": v.ready, "tiles": v.tiles, "refusals": v.refusals,
        "power": world.resource::<DispUi>().power,
    })
}

fn view(world: &World, faces: &[(u64, usize)]) -> DispView {
    let mut v = DispView { faces: faces.len(), ..Default::default() };
    let b = world.get_resource::<Brushes>();
    for &(id, side) in faces {
        if is_disp(world, id, side) {
            v.displaced += 1;
            continue;
        }
        match refusal(world, id, side) {
            Some(why) => {
                if !v.refusals.contains(&why) {
                    v.refusals.push(why);
                }
            }
            None => {
                v.ready += 1;
                let text = world.resource::<Editor>().doc.solid(id).unwrap_or_default().to_string();
                v.tiles += b.map_or(1, |b| tiles(b, id, &text, side).len());
            }
        }
    }
    v
}

fn make(world: &mut World, r: &DispReq) -> ActionResult {
    let power = r.power.unwrap_or(world.resource::<DispUi>().power);
    if !(2..=4).contains(&power) {
        return Err("густота рельефа — 2, 3 или 4".into());
    }
    let faces = selected(world, r);
    if faces.is_empty() {
        return Err("выберите грань (инструмент «Грани»)".into());
    }
    let mut by_brush: HashMap<u64, Vec<usize>> = HashMap::new();
    for &(id, side) in &faces {
        if let Some(why) = refusal(world, id, side) {
            return Err(why);
        }
        by_brush.entry(id).or_default().push(side);
    }
    let mut plan = Vec::new();
    for (id, sides) in by_brush {
        let (text, owner) = {
            let ed = world.resource::<Editor>();
            (ed.doc.solid(id).unwrap().to_string(), ed.doc.solid_owner(id).unwrap().clone())
        };
        let planes: Vec<String> = {
            let lines: Vec<&str> = text.split(nl_of(&text)).collect();
            let spans = side_spans(&lines);
            sides.iter().map(|s| spans[*s].plane.clone()).collect()
        };
        // one face of a box cut into squares; several faces of one brush stay whole
        let parts = if sides.len() == 1 { tiles(world.resource::<Brushes>(), id, &text, sides[0]) } else { vec![text.clone()] };
        plan.push((id, sides, owner, planes, parts));
    }
    let adding: usize = plan.iter().map(|p| p.1.len() * p.4.len()).sum();
    crate::disp_new::budget(world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.patches.len()), adding)?;
    let mut solids = Vec::new();
    let mut made: Vec<(u64, usize)> = Vec::new();
    for (id, sides, owner, planes, parts) in plan {
        for (k, part) in parts.into_iter().enumerate() {
            let mut t = part;
            let mut on = Vec::new();
            for (s, plane) in sides.iter().zip(&planes) {
                // a cut moves the plane points of the face, so find it again by its normal
                let si = side_index(&t, plane).unwrap_or(*s);
                t = with_disp(&t, si, power)?;
                on.push(si);
            }
            let sid = if k == 0 {
                id
            } else {
                let mut ed = world.resource_mut::<Editor>();
                let (nt, first) = crate::brushedit::renumber(&t, || ed.doc.alloc_id());
                t = nt;
                first
            };
            made.extend(on.iter().map(|s| (sid, *s)));
            solids.push((sid, Some(t), owner.clone()));
        }
    }
    let n = solids.len();
    crate::editor::apply_mixed(world, "Сделать рельефом", vec![], solids)?;
    world.resource_mut::<FaceSel>().faces = made.iter().copied().collect();
    let mut v = info(world, &DispReq::default());
    v["made"] = json!(n);
    Ok(v)
}

fn remove(world: &mut World, r: &DispReq) -> ActionResult {
    let faces: Vec<(u64, usize)> = selected(world, r).into_iter().filter(|(id, s)| is_disp(world, *id, *s)).collect();
    if faces.is_empty() {
        return Err("среди выбранных граней нет рельефа".into());
    }
    let mut texts: HashMap<u64, (String, SolidOwner)> = HashMap::new();
    for (id, side) in &faces {
        let e = texts.entry(*id).or_insert_with(|| {
            let ed = world.resource::<Editor>();
            (ed.doc.solid(*id).unwrap().to_string(), ed.doc.solid_owner(*id).unwrap().clone())
        });
        e.0 = without_disp(&e.0, *side).ok_or("рельеф не читается")?;
    }
    let solids = texts.into_iter().map(|(id, (t, o))| (id, Some(t), o)).collect();
    crate::editor::apply_mixed(world, "Убрать рельеф", vec![], solids)?;
    Ok(info(world, r))
}

/// Border vertices of the chosen patches meet the terrain around them: a vertex at the same spot as one of
/// another patch takes the mean height; a vertex on the middle of another patch's edge goes onto that edge, and
/// the other way round.
fn sew(world: &mut World, r: &DispReq) -> ActionResult {
    let faces: BTreeSet<(u64, usize)> = selected(world, r).into_iter().filter(|(id, s)| is_disp(world, *id, *s)).collect();
    if faces.is_empty() {
        return Err("среди выбранных граней нет рельефа".into());
    }
    let mut touched = BTreeSet::new();
    world.resource_scope(|_, mut t: Mut<Terrain>| {
        let chosen: Vec<usize> = (0..t.patches.len()).filter(|&i| faces.contains(&(t.patches[i].solid, t.patches[i].side))).collect();
        let border = |t: &Terrain, i: usize| -> Vec<usize> {
            let mut v: Vec<usize> = t.patches[i].edges().iter().flatten().copied().collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let near = |a: V3, b: V3| (a[0] - b[0]).abs() <= 0.05 && (a[1] - b[1]).abs() <= 0.05 && (a[2] - b[2]).abs() <= SEW_Z;
        // same spots
        let mut spots: Vec<Vec<(usize, usize)>> = Vec::new();
        for &i in &chosen {
            for k in border(&t, i) {
                let p = t.patches[i].pos[k];
                if spots.iter().any(|g| g.contains(&(i, k))) {
                    continue;
                }
                let mut g = vec![(i, k)];
                for j in 0..t.patches.len() {
                    if j == i || !(t.patches[j].lo[0] - 1.0 <= p[0] && p[0] <= t.patches[j].hi[0] + 1.0 && t.patches[j].lo[1] - 1.0 <= p[1] && p[1] <= t.patches[j].hi[1] + 1.0) {
                        continue;
                    }
                    for q in border(&t, j) {
                        if near(t.patches[j].pos[q], p) {
                            g.push((j, q));
                        }
                    }
                }
                if g.len() > 1 {
                    spots.push(g);
                }
            }
        }
        for g in &spots {
            let mean = g.iter().map(|&(i, k)| t.patches[i].pos[k][2]).sum::<f64>() / g.len() as f64;
            for &(i, k) in g {
                if (t.patches[i].pos[k][2] - mean).abs() > 1e-9 {
                    t.patches[i].set_z(k, mean);
                    touched.insert(i);
                }
            }
        }
        // a vertex inside another patch's edge
        let all: Vec<usize> = (0..t.patches.len()).collect();
        for &i in &all {
            let is_chosen = chosen.contains(&i);
            for e in t.patches[i].edges() {
                for w in e.windows(2) {
                    let (a, b) = (t.patches[i].pos[w[0]], t.patches[i].pos[w[1]]);
                    let len2 = (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
                    if len2 < 1e-6 {
                        continue;
                    }
                    for &j in &all {
                        if j == i || !(is_chosen || chosen.contains(&j)) {
                            continue;
                        }
                        let pj = &t.patches[j];
                        if pj.hi[0] < a[0].min(b[0]) - 1.0 || pj.lo[0] > a[0].max(b[0]) + 1.0 || pj.hi[1] < a[1].min(b[1]) - 1.0 || pj.lo[1] > a[1].max(b[1]) + 1.0 {
                            continue;
                        }
                        let mut fix = Vec::new();
                        for q in border(&t, j) {
                            let v = t.patches[j].pos[q];
                            let s = ((v[0] - a[0]) * (b[0] - a[0]) + (v[1] - a[1]) * (b[1] - a[1])) / len2;
                            if s <= 1e-4 || s >= 1.0 - 1e-4 {
                                continue;
                            }
                            let (fx, fy, fz) = (a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, a[2] + (b[2] - a[2]) * s);
                            if (v[0] - fx).abs() <= 0.05 && (v[1] - fy).abs() <= 0.05 && (v[2] - fz).abs() <= SEW_Z && (v[2] - fz).abs() > 1e-9 {
                                fix.push((q, fz));
                            }
                        }
                        for (q, z) in fix {
                            t.patches[j].set_z(q, z);
                            touched.insert(j);
                        }
                    }
                }
            }
        }
    });
    if touched.is_empty() {
        let mut v = info(world, r);
        v["sewn"] = json!(0);
        return Ok(v);
    }
    let solids = {
        let t = world.resource::<Terrain>();
        let ed = world.resource::<Editor>();
        let mut by: HashMap<u64, Vec<usize>> = HashMap::new();
        for &i in &touched {
            by.entry(t.patches[i].solid).or_default().push(i);
        }
        let mut out = Vec::new();
        for (sid, list) in by {
            let (Some(text), Some(o)) = (ed.doc.solid(sid), ed.doc.solid_owner(sid)) else { continue };
            let mut text = text.to_string();
            for i in list {
                text = crate::sculpt::write_patch(&text, &t.patches[i]);
            }
            out.push((sid, Some(text), o.clone()));
        }
        out
    };
    let n = touched.len();
    crate::editor::apply_mixed(world, "Сшить рельеф", vec![], solids)?;
    let mut v = info(world, r);
    v["sewn"] = json!(n);
    Ok(v)
}

// ------------------------------------------------------------------------------------------ card

/// Keeps the card's view current: recomputed when the map or the face selection changes.
fn refresh(world: &mut World) {
    let (Some(rev), Some(faces)) = (world.get_resource::<Editor>().map(|e| e.revision), world.get_resource::<FaceSel>().map(|f| f.faces.clone())) else { return };
    if world.get_resource::<Brushes>().is_none() || world.resource::<DispUi>().seen == (rev, faces.clone()) {
        return;
    }
    let list: Vec<(u64, usize)> = faces.iter().copied().collect();
    let v = view(world, &list);
    let mut u = world.resource_mut::<DispUi>();
    u.view = v;
    u.seen = (rev, faces);
}

fn publish(mut contexts: EguiContexts, u: Res<DispUi>) -> Result {
    let ctx = contexts.ctx_mut()?;
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(VIEW), (DispViewT(u.view.clone()), u.power)));
    Ok(())
}

/// The «Рельеф» block of the faces card.
pub fn card(ui: &mut egui::Ui, actions: &mut Actions) {
    let Some((v, power)) = ui.ctx().data(|d| d.get_temp::<(DispViewT, u32)>(egui::Id::new(VIEW))) else { return };
    let v = v.0;
    if v.faces == 0 {
        return;
    }
    use crate::ui::prop;
    prop::section(ui, "Рельеф");
    if v.ready > 0 {
        prop::row(ui, "Густота", "Сколько точек у рельефа на грани", |ui| {
            let opts = [(2, "5×5", "Грубо: точка через ¼ стороны"), (3, "9×9", "Средне, как у земли карты"), (4, "17×17", "Мелко: для крутых мест")];
            let cells: Vec<prop::Cell> = opts.iter().map(|(p, l, t)| prop::Cell::new(*l, format!("disp:power{p}")).tip(*t)).collect();
            if let Some(k) = prop::choice(ui, "disp_power", &cells, opts.iter().position(|o| o.0 == power)) {
                actions.push(Action::Disp(DispReq { op: "power".into(), power: Some(opts[k].0), ..Default::default() }));
            }
        });
        let label = if v.tiles > v.ready { format!("Сделать рельефом ({} квадрата по ≤{} ед.)", v.tiles, TILE as i64) } else { "Сделать рельефом".to_string() };
        let b = ui.button(label).on_hover_text("Грань станет ровной землёй, которую можно лепить кистью «Рельеф». Остальные грани этого блока в игре не видны.");
        theme::mark(ui.ctx(), "disp:make", b.rect);
        if b.clicked() {
            actions.push(Action::Disp(DispReq { op: "make".into(), ..Default::default() }));
        }
    }
    if v.displaced > 0 {
        prop::buttons(ui, |ui| {
            let s = ui.button("Сшить").on_hover_text("Края выбранного рельефа встанут вровень с соседним: щели и ступеньки на стыках закроются");
            theme::mark(ui.ctx(), "disp:sew", s.rect);
            if s.clicked() {
                actions.push(Action::Disp(DispReq { op: "sew".into(), ..Default::default() }));
            }
            let r = ui.button("Убрать рельеф").on_hover_text(crate::cmds::fill("Грань снова станет плоской стороной блока; вылепленное на ней пропадёт ({key:edit.undo} вернёт)"));
            theme::mark(ui.ctx(), "disp:remove", r.rect);
            if r.clicked() {
                actions.push(Action::Disp(DispReq { op: "remove".into(), ..Default::default() }));
            }
        });
    }
    for why in &v.refusals {
        prop::warn(ui, why.as_str());
    }
}

#[derive(Clone, Default)]
struct DispViewT(DispView);
