//! Water: a click on water takes the whole body (water brushes that touch), its level moves the tops of all of them
//! and keeps their bottoms, a drawn rectangle makes new water, and the card warns where the engine would show it wrong.

use std::collections::{BTreeSet, HashSet};

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Deserialize;
use serde_json::json;

use crate::actions::{Action, ActionResult};
use crate::brushes::{BrushReq, BrushSel, Brushes};
use crate::doc::SolidOwner;
use crate::editor::{self, Editor, ViewState};
use crate::icons::{Icon, IconSet};
use crate::scene::{to_bevy32, to_source};
use crate::ui::theme;

/// Boxes this close count as touching: the generator puts river pieces edge to edge.
const TOUCH: f64 = 1.0;
/// Other water this far from the body (horizontally) counts as seen together with it.
const SEEN_TOGETHER: f64 = 6000.0;
const MIN_SIDE: f64 = 16.0;
const MIN_DEPTH: f64 = 8.0;
const FALLBACK_MATERIAL: &str = "nature/water_coast01";

#[derive(Deserialize, Default, Clone, Debug)]
pub struct WaterReq {
    pub op: String,
    /// select: a water brush; the body around it is taken.
    #[serde(default)]
    pub brush: Option<u64>,
    /// level: the new height of the body's top.
    #[serde(default)]
    pub level: Option<f64>,
    /// create: x0 y0 x1 y1 (Source).
    #[serde(default)]
    pub rect: Option<[f64; 4]>,
    #[serde(default)]
    pub depth: Option<f64>,
    /// size: width (x) and length (y) of a one-piece body, around its centre.
    #[serde(default)]
    pub size: Option<[f64; 2]>,
    #[serde(default)]
    pub stroke: Option<u64>,
    /// draw: arm or disarm drawing a new water rectangle.
    #[serde(default)]
    pub on: Option<bool>,
    /// material: the one water material of the whole map.
    #[serde(default)]
    pub material: Option<String>,
    /// own: the look of the map's own water.
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub colour: Option<[u8; 3]>,
    #[serde(default)]
    pub see: Option<f32>,
    /// own: compass degrees the ripples run toward (0 east, 90 north); none — they drift as in the game's water.
    #[serde(default)]
    pub toward: Option<f32>,
    #[serde(default)]
    pub speed: Option<f32>,
    /// own: ripples from a picture; picture: the answer of the dialog, a path.
    #[serde(default)]
    pub ripples: Option<bool>,
    #[serde(default)]
    pub picture: Option<String>,
}

/// What the card shows about a selection made only of water.
#[derive(Clone, Debug, Default)]
pub struct WaterView {
    /// A selected piece: the owner of a number typed on the card.
    pub first: Option<u64>,
    pub count: usize,
    pub level: f64,
    pub bottom: f64,
    /// Width and length when the body is one box brush (it can be resized then).
    pub size: Option<[f64; 2]>,
    pub warnings: Vec<String>,
    /// Points of the edge that hang in the air (a few), for the checks.
    pub open_at: Vec<[f64; 3]>,
    /// Set when the water was made by points («Река по точкам»).
    pub shape: Option<crate::shape::CardInfo>,
    /// The map's water material, and the ground paints a bank can take: (texture, name).
    pub material: String,
    pub paints: Vec<(String, String)>,
    /// The look of that material for «Свой вид воды», and whether it is an own water already.
    pub look: Option<(crate::content::ownwater::WaterLook, bool)>,
}

/// Drawing new water: armed by «Создать воду», a drag on the ground gives the rectangle.
#[derive(Resource)]
pub struct WaterDraw {
    pub armed: bool,
    pub depth: f64,
    /// None: the level is the lowest point of the rectangle's edge (`rim`), so the water does not spill over.
    pub level: Option<f64>,
    pub rim: Option<f64>,
    pub start: Option<[f64; 3]>,
    pub cur: Option<[f64; 3]>,
    pub last: Option<String>,
    /// The look picked while the map has no water yet: its first water takes it.
    pub look: Option<String>,
}

impl Default for WaterDraw {
    fn default() -> Self {
        Self { armed: false, depth: 128.0, level: None, rim: None, start: None, cur: None, last: None, look: None }
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct WaterGizmo;

pub fn add(app: &mut App) {
    // drawn over the ground: the outline of a pool is mostly below the hills around it
    app.insert_gizmo_config(WaterGizmo, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<WaterDraw>().add_systems(Update, (preview, drop_on_tool_change));
}

/// Taking another tool while «Создать воду» or «Новый рельеф» waits for a drag puts that drawing away:
/// otherwise the next strokes of the new tool become a rectangle of water. The tool is read one frame after
/// arming, since a button may arm and switch the tool in the same frame.
fn drop_on_tool_change(u: Option<Res<crate::ui::UiState>>, mut w: ResMut<WaterDraw>, mut t: ResMut<crate::disp_new::TerrainDraw>, mut seen: Local<[Option<Option<crate::ui::Tool>>; 2]>) {
    let Some(u) = u else { return };
    for (k, armed) in [w.armed, t.armed].into_iter().enumerate() {
        if !armed {
            seen[k] = None;
            continue;
        }
        match &seen[k] {
            None => seen[k] = Some(None),
            Some(None) => seen[k] = Some(Some(u.tool.clone())),
            Some(Some(at)) if *at != u.tool => {
                if k == 0 {
                    w.armed = false;
                    w.start = None;
                } else {
                    t.armed = false;
                    t.start = None;
                }
                seen[k] = None;
            }
            _ => {}
        }
    }
}

pub fn is_water(b: &Brushes, id: u64) -> bool {
    b.info.get(&id).is_some_and(|i| i.geo.water && !i.geo.disp)
}

fn touch(a: &crate::scene::SolidGeo, b: &crate::scene::SolidGeo) -> bool {
    (0..3).all(|k| a.lo[k] <= b.hi[k] + TOUCH && b.lo[k] <= a.hi[k] + TOUCH)
}

/// The water brushes connected to `seed` through touching boxes; None when `seed` is not water.
pub fn body(b: &Brushes, seed: u64) -> Option<Vec<u64>> {
    if !is_water(b, seed) {
        return None;
    }
    let water: Vec<u64> = b.info.iter().filter(|(id, i)| i.geo.water && !i.geo.disp && !b.hidden.contains(id)).map(|(id, _)| *id).collect();
    let mut seen: BTreeSet<u64> = BTreeSet::from([seed]);
    let mut todo = vec![seed];
    while let Some(a) = todo.pop() {
        let ga = &b.info[&a].geo;
        for &o in &water {
            if !seen.contains(&o) && touch(ga, &b.info[&o].geo) {
                seen.insert(o);
                todo.push(o);
            }
        }
    }
    Some(seen.into_iter().collect())
}

/// Highest ground (terrain or a brush that is not water) under (x, y), probing down from `from`.
pub fn ground_top(b: &Brushes, x: f64, y: f64, from: f64, skip: &HashSet<u64>) -> Option<f64> {
    let mut best: Option<f64> = None;
    if let Some(t) = b.terrain() {
        let o = Vec3::from_array(to_bevy32([x as f32, y as f32, from as f32]));
        if let Some(h) = t.ray(o, Vec3::NEG_Y, 1e6) {
            best = Some(from - h.t as f64);
        }
    }
    if let Some((_, t)) = b.ray([x, y, from], [0.0, 0.0, -1.0], skip, true) {
        let z = from - t;
        best = Some(best.map_or(z, |v: f64| v.max(z)));
    }
    best
}

/// The card's numbers and warnings for a selection; None unless every selected brush is water.
pub fn view(b: &Brushes, ids: &BTreeSet<u64>) -> Option<WaterView> {
    if ids.is_empty() || !ids.iter().all(|id| is_water(b, *id)) {
        return None;
    }
    let geos: Vec<&crate::scene::SolidGeo> = ids.iter().map(|id| &b.info[id].geo).collect();
    // the box comes from f32 faces: back to the file's 3 decimals
    let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
    let level = r3(geos.iter().map(|g| g.hi[2]).fold(f64::MIN, f64::max));
    let bottom = r3(geos.iter().map(|g| g.lo[2]).fold(f64::MAX, f64::min));
    let size = (geos.len() == 1 && is_box(geos[0])).then(|| [geos[0].hi[0] - geos[0].lo[0], geos[0].hi[1] - geos[0].lo[1]]);
    let mut warnings = Vec::new();
    let tops: BTreeSet<i64> = geos.iter().map(|g| g.hi[2].round() as i64).collect();
    if tops.len() > 1 {
        warnings.push(format!("Части этой воды стоят на разной высоте ({} уровня). Сборка это пропускает; как такая вода выглядит в игре, здесь не проверено — надёжнее один уровень.", tops.len()));
    }
    // other water seen together with this one at another height
    let lo = [geos.iter().map(|g| g.lo[0]).fold(f64::MAX, f64::min), geos.iter().map(|g| g.lo[1]).fold(f64::MAX, f64::min)];
    let hi = [geos.iter().map(|g| g.hi[0]).fold(f64::MIN, f64::max), geos.iter().map(|g| g.hi[1]).fold(f64::MIN, f64::max)];
    let mut other: Option<f64> = None;
    let skip: HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    for (id, i) in &b.info {
        if !i.geo.water || i.geo.disp || ids.contains(id) || (i.geo.hi[2] - level).abs() < 1.0 {
            continue;
        }
        let dx = (i.geo.lo[0] - hi[0]).max(lo[0] - i.geo.hi[0]).max(0.0);
        let dy = (i.geo.lo[1] - hi[1]).max(lo[1] - i.geo.hi[1]).max(0.0);
        if dx.hypot(dy) >= SEEN_TOGETHER {
            continue;
        }
        // water under a roof of ground (a cave pool) is not seen from the open
        let (cx, cy) = ((i.geo.lo[0] + i.geo.hi[0]) / 2.0, (i.geo.lo[1] + i.geo.hi[1]) / 2.0);
        if ground_top(b, cx, cy, i.geo.hi[2] + 20000.0, &skip).is_some_and(|z| z > i.geo.hi[2] + 32.0) {
            continue;
        }
        if other.is_none_or(|o| (i.geo.hi[2] - level).abs() < (o - level).abs()) {
            other = Some(i.geo.hi[2]);
        }
    }
    if let Some(o) = other {
        let d = o - level;
        warnings.push(format!(
            "Рядом вода на другой высоте ({:.0} ед. {}). Сборка это пропускает; как две глади разной высоты выглядят вместе в игре, здесь не проверено — надёжнее один уровень, как у реки.",
            d.abs(),
            if d > 0.0 { "выше" } else { "ниже" }
        ));
    }
    // edges of the top that stand in the air: the water shows a wall there, or runs out over the ground
    let inside_body = |x: f64, y: f64| geos.iter().any(|g| x >= g.lo[0] - TOUCH && x <= g.hi[0] + TOUCH && y >= g.lo[1] - TOUCH && y <= g.hi[1] + TOUCH);
    let (mut open, mut total) = (0usize, 0usize);
    let mut open_at = Vec::new();
    for g in &geos {
        let step = 64.0;
        let mut pts = Vec::new();
        let nx = ((g.hi[0] - g.lo[0]) / step).ceil().max(1.0) as usize;
        let ny = ((g.hi[1] - g.lo[1]) / step).ceil().max(1.0) as usize;
        for k in 0..=nx {
            let x = g.lo[0] + (g.hi[0] - g.lo[0]) * k as f64 / nx as f64;
            pts.push((x, g.lo[1] - 4.0));
            pts.push((x, g.hi[1] + 4.0));
        }
        for k in 0..=ny {
            let y = g.lo[1] + (g.hi[1] - g.lo[1]) * k as f64 / ny as f64;
            pts.push((g.lo[0] - 4.0, y));
            pts.push((g.hi[0] + 4.0, y));
        }
        if !is_box(g) {
            // a slanted piece (water drawn by points): its box's ring lies off its edge, so each probe is pulled
            // toward the middle until it stands just outside the piece's own sides
            let c = ((g.lo[0] + g.hi[0]) / 2.0, (g.lo[1] + g.hi[1]) / 2.0);
            // side planes are vertical, so the height drops out of n·p − d
            let out = |x: f64, y: f64| g.planes.iter().filter(|(n, _)| n[2].abs() < 1e-6).map(|(n, d)| n[0] * x + n[1] * y - d).fold(f64::MIN, f64::max);
            pts = pts
                .into_iter()
                .filter_map(|(x, y)| {
                    let (mut a, mut b) = (0.0f64, 1.0f64);
                    let at = |t: f64| (c.0 + (x - c.0) * t, c.1 + (y - c.1) * t);
                    if out(at(1.0).0, at(1.0).1) < 4.0 {
                        return Some((x, y));
                    }
                    for _ in 0..24 {
                        let m = (a + b) / 2.0;
                        let (px, py) = at(m);
                        if out(px, py) < 4.0 { a = m } else { b = m }
                    }
                    Some(at(b))
                })
                .collect();
        }
        for (x, y) in pts {
            if inside_body(x, y) && geos.iter().any(|o| !std::ptr::eq(*o, *g) && x >= o.lo[0] - TOUCH && x <= o.hi[0] + TOUCH && y >= o.lo[1] - TOUCH && y <= o.hi[1] + TOUCH) {
                continue;
            }
            total += 1;
            let gz = ground_top(b, x, y, g.hi[2] + 256.0, &skip);
            if gz.is_none_or(|z| z < g.hi[2] - 1.0) {
                open += 1;
                if open_at.len() < 12 {
                    open_at.push([x, y, gz.unwrap_or(f64::NAN)]);
                }
            }
        }
    }
    if open > 0 {
        warnings.push(format!(
            "Край воды выше берега ({open} из {total} точек края): там гладь висит над землёй. Сборка это пропускает, но вода в игре всегда ровная и по склону не стекает. Опустите уровень или поднимите берег; для воды на склоне — несколько вод ступенями."
        ));
    }
    Some(WaterView { first: ids.first().copied(), count: ids.len(), level, bottom, size, warnings, open_at, shape: None, ..Default::default() })
}

/// Lowest ground along the edge of a rectangle (every 32 units), probing from `from` down.
fn rim_level(b: &Brushes, r: [f64; 4], from: f64) -> Option<f64> {
    let skip: HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    let [x0, y0, x1, y1] = r;
    let n = |a: f64, c: f64| ((c - a).abs() / 32.0).ceil().max(1.0) as usize;
    let mut low: Option<f64> = None;
    let mut probe = |x: f64, y: f64| {
        if let Some(z) = ground_top(b, x, y, from, &skip) {
            low = Some(low.map_or(z, |l: f64| l.min(z)));
        }
    };
    let (nx, ny) = (n(x0, x1), n(y0, y1));
    for k in 0..=nx {
        let x = x0 + (x1 - x0) * k as f64 / nx as f64;
        probe(x, y0);
        probe(x, y1);
    }
    for k in 0..=ny {
        let y = y0 + (y1 - y0) * k as f64 / ny as f64;
        probe(x0, y);
        probe(x1, y);
    }
    low
}

/// Lowest ground inside a rectangle, on a grid of at most 65×65 probes.
/// Ground lower than this under the probe height does not count as a pool's bed.
const DEEPEST: f64 = 576.0;

fn floor_level(b: &Brushes, r: [f64; 4], from: f64) -> Option<f64> {
    let skip: HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    let [x0, y0, x1, y1] = r;
    let n = |a: f64, c: f64| ((c - a).abs() / 32.0).ceil().clamp(1.0, 64.0) as usize;
    let (nx, ny) = (n(x0, x1), n(y0, y1));
    let mut low: Option<f64> = None;
    for i in 0..=nx {
        for j in 0..=ny {
            let (x, y) = (x0 + (x1 - x0) * i as f64 / nx as f64, y0 + (y1 - y0) * j as f64 / ny as f64);
            // a hole far down (a cave mouth, a gap in the ground) is not the pool's bed: the box would fill it
            if let Some(z) = ground_top(b, x, y, from, &skip).filter(|z| *z > from - DEEPEST) {
                low = Some(low.map_or(z, |l: f64| l.min(z)));
            }
        }
    }
    low
}

pub fn is_box(g: &crate::scene::SolidGeo) -> bool {
    g.planes.len() == 6 && g.planes.iter().all(|(n, _)| n.iter().filter(|c| c.abs() > 1e-6).count() == 1)
}

fn num(v: f64) -> String {
    if (v - v.round()).abs() < 1e-6 {
        format!("{}", v.round() as i64)
    } else {
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// The solid text with every plane-point coordinate `axis` equal to `from` (within 0.01) set to `to`.
pub fn move_coord(text: &str, axis: usize, pairs: &[(f64, f64)]) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let Some(at) = line.find("\"plane\" \"") else {
            out.push_str(line);
            continue;
        };
        let head = &line[..at + 9];
        let rest = &line[at + 9..];
        let end = rest.find('"')?;
        let mut pts = Vec::new();
        for p in rest[..end].split('(').skip(1) {
            let p = p.split(')').next()?;
            let mut c: Vec<f64> = p.split_whitespace().map(|x| x.parse().ok()).collect::<Option<Vec<f64>>>()?;
            if c.len() != 3 {
                return None;
            }
            for (from, to) in pairs {
                if (c[axis] - from).abs() < 0.01 {
                    c[axis] = *to;
                    break;
                }
            }
            pts.push(format!("({} {} {})", num(c[0]), num(c[1]), num(c[2])));
        }
        out.push_str(head);
        out.push_str(&pts.join(" "));
        out.push_str(&rest[end..]);
    }
    Some(out)
}

fn selected(world: &World) -> Vec<u64> {
    world.resource::<BrushSel>().ids.iter().copied().collect()
}

fn select(world: &mut World, ids: Vec<u64>) {
    let _ = crate::brushes::op(world, BrushReq { op: "select".into(), ids: Some(ids), ..Default::default() });
}

/// Every water side of a water brush in material `m`.
fn recolour(t: &str, m: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for l in t.split_inclusive('\n') {
        let body = l.trim_start();
        match body.strip_prefix("\"material\" \"").and_then(|r| r.split_once('"')) {
            // a water brush may carry other faces too: only its water changes
            Some((old, rest)) if crate::layers::of_world(old) == crate::layers::Layer::Water => {
                out.push_str(&l[..l.len() - body.len()]);
                out.push_str(&format!("\"material\" \"{m}\"{rest}"));
            }
            _ => out.push_str(l),
        }
    }
    out
}

/// The map's water material: the one most of its water brushes show on top.
pub(crate) fn water_material(world: &World) -> String {
    material_of(world.resource::<Brushes>(), world.resource::<Editor>(), world.get_resource::<WaterDraw>().and_then(|d| d.look.as_deref()))
}

/// The look of water material `m` for the card: an own water's settings, or a game water's as the start of one.
pub(crate) fn look_of(world: &World, m: &str) -> Option<(crate::content::ownwater::WaterLook, bool)> {
    use crate::content::ownwater;
    let vfs = world.get_resource::<crate::assets::Lib>()?.vfs.clone();
    let text = vfs.read(&format!("materials/{m}.vmt")).map(|b| String::from_utf8_lossy(&b).into_owned())?;
    if let Some(l) = ownwater::read(&text) {
        return Some((l, true));
    }
    let (shader, params) = crate::material::as_written(&vfs, m)?;
    let bottom = params.iter().any(|n| n.key.eq_ignore_ascii_case("$bottommaterial"));
    (shader.eq_ignore_ascii_case("water") && bottom).then(|| (ownwater::start(m, &params), false))
}

/// The picture the ripple dialog gave, with the water it was asked for; taken by that water's card.
static PICKED: std::sync::Mutex<Option<(String, std::path::PathBuf)>> = std::sync::Mutex::new(None);
/// The ripple dialogs asked for while WF_PICK_DRY is set (checks run hidden, a system dialog would wait).
static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The same from the brushes; `first` is the material picked for the first water of a map that has none.
pub(crate) fn material_of(b: &Brushes, ed: &Editor, first: Option<&str>) -> String {
    let mut n: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (id, i) in &b.info {
        if !i.geo.water || i.geo.disp {
            continue;
        }
        let Some(t) = ed.doc.solid(*id) else { continue };
        for l in t.lines() {
            if let Some(m) = l.trim().strip_prefix("\"material\" \"").and_then(|r| r.strip_suffix('"')) {
                if crate::layers::of_world(m) == crate::layers::Layer::Water {
                    *n.entry(m.to_string()).or_default() += 1;
                }
            }
        }
    }
    n.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|x| x.0).unwrap_or_else(|| first.unwrap_or(FALLBACK_MATERIAL).into())
}

pub fn box_text(sid: u64, side_ids: &[u64], lo: [f64; 3], hi: [f64; 3], top: &str, nl: &str) -> String {
    let [x0, y0, z0] = lo.map(num);
    let [x1, y1, z1] = hi.map(num);
    let sides = [
        (format!("({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})"), top, "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25"),
        (format!("({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})"), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25"),
        (format!("({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})"), "TOOLS/TOOLSNODRAW", "[0 1 0 0] 0.25", "[0 0 -1 0] 0.25"),
        (format!("({x1} {y0} {z1}) ({x1} {y1} {z1}) ({x1} {y1} {z0})"), "TOOLS/TOOLSNODRAW", "[0 1 0 0] 0.25", "[0 0 -1 0] 0.25"),
        (format!("({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})"), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25", "[0 0 -1 0] 0.25"),
        (format!("({x0} {y0} {z1}) ({x1} {y0} {z1}) ({x1} {y0} {z0})"), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25", "[0 0 -1 0] 0.25"),
    ];
    let mut t = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for ((plane, mat, u, v), id) in sides.iter().zip(side_ids) {
        t.push_str(&format!(
            "\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{id}\"{nl}\t\t\t\"plane\" \"{plane}\"{nl}\t\t\t\"material\" \"{mat}\"{nl}\t\t\t\"uaxis\" \"{u}\"{nl}\t\t\t\"vaxis\" \"{v}\"{nl}\t\t\t\"rotation\" \"0\"{nl}\t\t\t\"lightmapscale\" \"16\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}\t\t}}{nl}"
        ));
    }
    t.push_str(&format!("\t}}{nl}"));
    t
}

fn info(world: &mut World) -> ActionResult {
    let ids: BTreeSet<u64> = world.resource::<BrushSel>().ids.clone();
    let b = world.resource::<Brushes>();
    let d = world.resource::<WaterDraw>();
    let v = view(b, &ids);
    let mut out = json!({
        "water": v.as_ref().map(|v| json!({"count": v.count, "level": v.level, "bottom": v.bottom, "size": v.size, "warnings": v.warnings, "open_at": v.open_at})),
        "ids": ids.iter().collect::<Vec<_>>(),
        "drawing": d.armed, "depth": d.depth, "draw_level": d.level, "last": d.last,
        "asked_picture": ASKED.load(std::sync::atomic::Ordering::Relaxed),
    });
    let m = water_material(world);
    out["look"] = match look_of(world, &m) {
        Some((l, own)) => json!({"material": m, "own": own, "from": l.from, "colour": l.colour, "see": l.see, "toward": l.flow.map(|f| f.toward), "speed": l.flow.map(|f| f.speed), "ripples": l.picture}),
        None => json!({"material": m}),
    };
    Ok(out)
}

pub fn op(world: &mut World, r: WaterReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("the map is not loaded".into());
    }
    match r.op.as_str() {
        "select" => {
            let id = r.brush.ok_or("brush")?;
            if !is_water(world.resource::<Brushes>(), id) {
                return Err(format!("{id}: not water"));
            }
            let ids = crate::shape::body(world.resource::<Editor>(), id).or_else(|| body(world.resource::<Brushes>(), id)).ok_or_else(|| format!("{id}: not water"))?;
            select(world, ids);
            info(world)
        }
        "level" => {
            let level = r.level.ok_or("level")?;
            let ids = selected(world);
            still_selected(&ids, &r)?;
            let (solids, top) = {
                let b = world.resource::<Brushes>();
                if ids.is_empty() || !ids.iter().all(|id| is_water(b, *id)) {
                    return Err("выберите воду".into());
                }
                let top = ids.iter().map(|id| b.info[id].geo.hi[2]).fold(f64::MIN, f64::max);
                let dz = (level * 1000.0).round() / 1000.0 - top;
                let ed = world.resource::<Editor>();
                let mut solids = Vec::new();
                for id in &ids {
                    let g = &b.info[id].geo;
                    let to = g.hi[2] + dz;
                    if to < g.lo[2] + 1.0 {
                        return Err(format!("вода не может стоять ниже своего дна ({:.0} ед.)", g.lo[2]));
                    }
                    let t = ed.doc.solid(*id).ok_or("no brush text")?;
                    let new = move_coord(t, 2, &[(g.hi[2], to)]).ok_or("brush text not understood")?;
                    solids.push((*id, Some(new), ed.doc.solid_owner(*id).cloned().ok_or("owner")?));
                }
                (solids, top)
            };
            if (level - top).abs() > 1e-6 {
                editor::apply_mixed_stroke(world, "Уровень воды", vec![], solids, r.stroke)?;
            }
            info(world)
        }
        "size" => {
            let [w, l] = r.size.ok_or("size")?;
            if w < MIN_SIDE || l < MIN_SIDE {
                return Err(format!("вода не меньше {MIN_SIDE} ед. в ширину и длину"));
            }
            let ids = selected(world);
            still_selected(&ids, &r)?;
            let solid = {
                let b = world.resource::<Brushes>();
                let [id] = ids[..] else { return Err("размер меняется у воды из одного куска".into()) };
                let g = &b.info.get(&id).filter(|i| i.geo.water).ok_or("выберите воду")?.geo;
                if !is_box(g) {
                    return Err("размер меняется только у прямоугольной воды".into());
                }
                let c = [(g.lo[0] + g.hi[0]) / 2.0, (g.lo[1] + g.hi[1]) / 2.0];
                let (x0, x1) = ((c[0] - w / 2.0).round(), (c[0] + w / 2.0).round());
                let (y0, y1) = ((c[1] - l / 2.0).round(), (c[1] + l / 2.0).round());
                let ed = world.resource::<Editor>();
                let t = ed.doc.solid(id).ok_or("no brush text")?;
                let t = move_coord(t, 0, &[(g.lo[0], x0), (g.hi[0], x1)]).ok_or("brush text not understood")?;
                let t = move_coord(&t, 1, &[(g.lo[1], y0), (g.hi[1], y1)]).ok_or("brush text not understood")?;
                (id, Some(t), ed.doc.solid_owner(id).cloned().ok_or("owner")?)
            };
            editor::apply_mixed_stroke(world, "Размер воды", vec![], vec![solid], r.stroke)?;
            info(world)
        }
        "create" => {
            let [a, b, c, d] = r.rect.ok_or("rect")?;
            let depth = r.depth.unwrap_or(world.resource::<WaterDraw>().depth);
            let level = r.level.ok_or("level")?;
            let (snap, grid) = {
                let v = world.resource::<ViewState>();
                (v.snap, v.block_grid() as f64)
            };
            let st = if snap { grid } else { 1.0 };
            let q = |v: f64| (v / st).round() * st;
            let (x0, y0, x1, y1) = (q(a.min(c)), q(b.min(d)), q(a.max(c)), q(b.max(d)));
            // the bottom goes under the deepest ground inside, or a swimmer would come out under the water
            let floor = floor_level(world.resource::<Brushes>(), [x0, y0, x1, y1], level + 64.0);
            let bottom = floor.map_or(level - depth, |f| (level - depth).min(f - 16.0));
            let lo = [x0, y0, bottom.floor()];
            let hi = [x1, y1, level.round()];
            if hi[0] - lo[0] < MIN_SIDE || hi[1] - lo[1] < MIN_SIDE {
                return Err(format!("слишком маленький прямоугольник: нужно хотя бы {MIN_SIDE}×{MIN_SIDE} ед.").into());
            }
            if hi[2] - lo[2] < MIN_DEPTH {
                return Err(format!("глубина воды — не меньше {MIN_DEPTH} ед.").into());
            }
            let mat = water_material(world);
            // a map with no water yet has never loaded this material, and a brush without it is not drawn
            crate::brushes::ensure_material(world, &mat);
            let (sid, text) = {
                let mut ed = world.resource_mut::<Editor>();
                let sid = ed.doc.alloc_id();
                let side_ids: Vec<u64> = (0..6).map(|_| ed.doc.alloc_id()).collect();
                let nl = ed.doc.line_break();
                (sid, box_text(sid, &side_ids, lo, hi, &mat, nl))
            };
            editor::apply_mixed_stroke(world, "Создать воду", vec![], vec![(sid, Some(text), SolidOwner::World)], r.stroke)?;
            select(world, vec![sid]);
            world.resource_mut::<WaterDraw>().last = Some(format!("{sid}"));
            let mut v = info(world)?;
            v["created"] = json!(sid);
            v["material"] = json!(mat);
            Ok(v)
        }
        "draw" => {
            let on = r.on.unwrap_or(true);
            let mut d = world.resource_mut::<WaterDraw>();
            d.armed = on;
            d.start = None;
            d.cur = None;
            if let Some(dep) = r.depth {
                d.depth = dep.max(MIN_DEPTH);
            }
            info(world)
        }
        "material" => {
            // the engine shows one water height and reflection at a time and pays for every water material
            // a map has: the editor keeps one for all of its water
            let m = crate::vfs::normalize(r.material.as_deref().ok_or("material")?.trim().trim_end_matches(".vmt")).to_ascii_lowercase();
            if m.is_empty() || m.contains(['"', '\n']) {
                return Err("нет такого материала".into());
            }
            // the editor tells water by its material's name, as the rest of the map is read
            if crate::layers::of_world(&m) != crate::layers::Layer::Water {
                return Err("это не вода: выберите материал воды (в его имени есть water)".into());
            }
            crate::brushes::ensure_material(world, &m);
            let solids = {
                let b = world.resource::<Brushes>();
                let ed = world.resource::<Editor>();
                let mut out = Vec::new();
                let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| i.geo.water && !i.geo.disp).map(|(id, _)| *id).collect();
                ids.sort_unstable();
                for id in ids {
                    let Some(t) = ed.doc.solid(id) else { continue };
                    let new = recolour(t, &m);
                    if new != t {
                        out.push((id, Some(new), ed.doc.solid_owner(id).cloned().ok_or("owner")?));
                    }
                }
                out
            };
            if solids.is_empty() {
                let none = !world.resource::<Brushes>().info.values().any(|i| i.geo.water && !i.geo.disp);
                if none {
                    world.resource_mut::<WaterDraw>().look = Some(m.clone());
                    let mut v = info(world)?;
                    v["material"] = json!(m);
                    v["changed"] = json!(0);
                    return Ok(v);
                }
                return Err("вся вода карты уже такая".into());
            }
            let n = solids.len();
            editor::apply_mixed_stroke(world, "Материал воды", vec![], solids, None)?;
            let mut v = info(world)?;
            v["material"] = json!(m);
            v["changed"] = json!(n);
            Ok(v)
        }
        "own" => {
            use crate::content::ownwater::{Flow, WaterLook};
            let cur = water_material(world);
            let (was, own) = look_of(world, &cur).ok_or("у воды карты нет своего вида: сначала выберите вид воды игры")?;
            let from = r.from.clone().unwrap_or(was.from.clone());
            let look = WaterLook {
                from,
                colour: r.colour.unwrap_or(was.colour),
                see: r.see.unwrap_or(was.see),
                // the card sends the whole look: no direction is still water
                flow: r.toward.map(|t| Flow { toward: t, speed: r.speed.unwrap_or(crate::content::ownwater::SPEED_DEFAULT) }),
                picture: r.ripples.unwrap_or(was.picture),
            };
            let picture = r.picture.as_deref().map(std::path::PathBuf::from);
            let m = crate::content::make_water(world, &look, picture.as_deref(), own.then_some(cur.as_str()))?;
            crate::brushes::stale_view(world);
            let mut v = if m == cur {
                info(world)?
            } else {
                // a new own water becomes the map's water as one step of undo, like a look of the game's
                op(world, WaterReq { op: "material".into(), material: Some(m.clone()), ..Default::default() })?
            };
            v["made"] = json!(m);
            v["look"] = info(world)?["look"].clone();
            Ok(v)
        }
        "pick_picture" => {
            if std::env::var_os("WF_PICK_DRY").is_some() {
                ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let mut v = info(world)?;
                v["dry"] = json!(true);
                return Ok(v);
            }
            let m = water_material(world);
            crate::bg::spawn(move || {
                let r = rfd::FileDialog::new().set_title(crate::lang::tr("Картинка ряби")).add_filter(crate::lang::tr("Картинки"), &["png", "jpg", "jpeg", "tga", "bmp"]).pick_file();
                if let Some(p) = r {
                    *PICKED.lock().unwrap() = Some((m, p));
                }
            });
            info(world)
        }
        "picture" => {
            let p = std::path::PathBuf::from(r.picture.as_deref().ok_or("picture")?);
            if !p.is_file() {
                return Err(format!("{}: нет такого файла", p.display()));
            }
            *PICKED.lock().unwrap() = Some((water_material(world), p));
            info(world)
        }
        "info" => info(world),
        other => Err(format!("unknown water op {other}")),
    }
}

/// The step «create» puts the rectangle's corners on.
fn rect_step(v: &ViewState) -> f64 {
    if v.snap { v.block_grid() as f64 } else { 1.0 }
}

/// The rectangle from `s` to `c` as «create» makes it: x0, y0, x1, y1 on the grid of `st`.
pub(crate) fn rect_on(s: [f64; 3], c: [f64; 3], st: f64) -> [f64; 4] {
    let q = |v: f64| (v / st).round() * st;
    [q(s[0].min(c[0])), q(s[1].min(c[1])), q(s[0].max(c[0])), q(s[1].max(c[1]))]
}

/// The grid round new water: on the ground under the pointer before the press, on the surface while the
/// rectangle is pulled, which is measured along its sides as it will be made.
pub(crate) fn guide(world: &World, _: &crate::ui::workgrid::Look) -> Option<crate::ui::workgrid::Guide> {
    use crate::ui::workgrid::{Guide, Sizes};
    let d = world.get_resource::<WaterDraw>()?;
    if !d.armed {
        return None;
    }
    let c = d.cur?;
    let st = rect_step(world.resource::<ViewState>());
    let q = |v: f64| (v / st).round() * st;
    let Some(s) = d.start else {
        return Some(Guide::level_at([q(c[0]), q(c[1]), c[2]], [0.0; 3], st, st <= 1.0));
    };
    let z = d.level.or(d.rim).unwrap_or(s[2]);
    let r = rect_on(s, c, st);
    let mut g = Guide::level_at([q(c[0]), q(c[1]), z], [0.0; 3], st, st <= 1.0);
    g.sizes = (r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0).then(|| Sizes::of_box([r[0], r[1], z], [r[2], r[3], z], false));
    Some(g)
}

/// Input while «Создать воду» is armed; true when it took the input from the active tool.
pub fn viewport(world: &mut World, ray: Option<Ray3d>, over_ui: bool, pressed: bool, just_pressed: bool) -> bool {
    if !world.resource::<WaterDraw>().armed {
        return false;
    }
    let hit = match (ray, over_ui) {
        (Some(r), false) => world.resource::<Editor>().world_bvh.ray(r.origin, *r.direction, 1e7).map(|h| to_source(r.origin + *r.direction * h.t)),
        _ => None,
    };
    let at = hit.map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]);
    let started = world.resource::<WaterDraw>().start.is_some();
    if !started {
        world.resource_mut::<WaterDraw>().cur = at;
        if just_pressed && !over_ui {
            world.resource_mut::<WaterDraw>().start = at;
        }
        return true;
    }
    if pressed {
        if let Some(p) = at {
            let s = world.resource::<WaterDraw>().start.unwrap_or(p);
            let rim = rim_level(world.resource::<Brushes>(), [s[0], s[1], p[0], p[1]], s[2].max(p[2]) + 2048.0);
            let mut d = world.resource_mut::<WaterDraw>();
            d.cur = Some(p);
            d.rim = rim;
        }
        return true;
    }
    let (start, cur, level, depth, auto) = {
        let mut d = world.resource_mut::<WaterDraw>();
        let s = d.start.take();
        let auto = d.level.is_none() && d.rim.is_some();
        let l = d.level.or(d.rim).or(s.map(|s| s[2]));
        d.rim = None;
        (s, d.cur, l, d.depth, auto)
    };
    if let (Some(s), Some(c), Some(mut level)) = (start, cur, level) {
        // the rectangle as «create» snaps it, so the dug bank lies under the water's edge
        let rect = rect_on(s, c, rect_step(world.resource::<ViewState>()));
        let mut stroke = None;
        if auto {
            // a surface exactly at the rim lies on the ground around the dip and flickers with it
            level -= SINK;
            if floor_level(world.resource::<Brushes>(), rect, level + 64.0).is_none_or(|f| f > level - MIN_POND) {
                // flat ground: a pond needs a hollow, so the ground inside is dug out first, in the same step
                let id = crate::tools::seed_now();
                if dig(world, rect, level + SINK, id) > 0 {
                    stroke = Some(id);
                }
            }
        }
        let req = WaterReq { op: "create".into(), rect: Some([s[0], s[1], c[0], c[1]]), level: Some(level), depth: Some(depth), stroke, ..Default::default() };
        match op(world, req) {
            Ok(_) => world.resource_mut::<WaterDraw>().armed = false,
            Err(e) => world.resource_mut::<WaterDraw>().last = Some(e),
        }
    }
    true
}

/// Water drawn with its level from the rim sits this far under the rim.
const SINK: f64 = 4.0;
/// A hollow shallower than this under the level is no pond: the ground is dug.
const MIN_POND: f64 = 24.0;
/// Depth a dug pond gets in its middle, at most; small ponds get a quarter of their width.
const DIG: f64 = 96.0;

/// Digs a bowl into the ground inside `r`, from the border at `rim` down to its middle, as part of undo step `id`.
/// Returns how many vertices went down.
fn dig(world: &mut World, r: [f64; 4], rim: f64, id: u64) -> usize {
    let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    let Some((under, cz, step)) = world.get_resource::<crate::terrain::Terrain>().and_then(|t| {
        let (i, z) = crate::sculpt::floor_at(t, c[0], c[1], rim)?;
        let p = &t.patches[i];
        Some((i, z, (p.hi[0] - p.lo[0]).max(p.hi[1] - p.lo[1]) / (p.n - 1) as f64))
    }) else {
        return 0;
    };
    // one vertex step along the border stays at the rim: the triangles from it to the first dug vertex
    // would otherwise sink the bank under the water's edge
    let depth = DIG.min((r[2] - r[0]).min(r[3] - r[1]) * 0.25);
    let m = step + 1.0;
    let r = [r[0] + m, r[1] + m, r[2] - m, r[3] - m];
    if r[2] - r[0] < step || r[3] - r[1] < step {
        return 0;
    }
    let reach = ((r[2] - r[0]).powi(2) + (r[3] - r[1]).powi(2)).sqrt() / 2.0 + 1.0;
    let smooth = |a: f64, b: f64, x: f64| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    crate::shapes::reshape_as(world, under, [c[0], c[1], cz], reach, depth + 128.0, "Создать воду", id, |v| {
        if v[0] <= r[0] || v[0] >= r[2] || v[1] <= r[1] || v[1] >= r[3] {
            return None;
        }
        // a rounded square: 0 in the middle, 1 at the middle of each side
        let u = 2.0 * (v[0] - r[0]) / (r[2] - r[0]) - 1.0;
        let w = 2.0 * (v[1] - r[1]) / (r[3] - r[1]) - 1.0;
        let s = (u.powi(4) + w.powi(4)).powf(0.25);
        let goal = rim - depth * (1.0 - smooth(0.35, 1.0, s));
        (goal < v[2] - 0.5).then_some(goal)
    })
}

fn preview(d: Res<WaterDraw>, view: Res<ViewState>, mut g: Gizmos<WaterGizmo>) {
    if !d.armed {
        return;
    }
    let Some(c) = d.cur else { return };
    let col = Color::srgba(0.43, 0.67, 0.86, 0.9);
    let Some(s) = d.start else {
        let p = Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32 + 2.0]));
        g.circle(Isometry3d::new(p, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 24.0, col);
        return;
    };
    let z = d.level.or(d.rim).unwrap_or(s[2]);
    // drawn where «create» will put it
    let [x0, y0, x1, y1] = rect_on(s, c, rect_step(&view));
    let p = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy32([x as f32, y as f32, z as f32]));
    let bottom = z - d.depth;
    for zz in [z, bottom] {
        g.linestrip([p(x0, y0, zz), p(x1, y0, zz), p(x1, y1, zz), p(x0, y1, zz), p(x0, y0, zz)], col);
    }
    for (x, y) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        g.line(p(x, y, z), p(x, y, bottom), col);
    }
    // the surface as hatching, so the level reads against the ground
    let step = ((x1 - x0).max(y1 - y0) / 16.0).max(32.0);
    let mut x = x0 + step;
    while x < x1 {
        g.line(p(x, y0, z), p(x, y1, z), col.with_alpha(0.45));
        x += step;
    }
    let mut y = y0 + step;
    while y < y1 {
        g.line(p(x0, y, z), p(x1, y, z), col.with_alpha(0.45));
        y += step;
    }
}

/// The floating hint and settings while drawing new water.
pub fn overlay(ctx: &egui::Context, d: &mut WaterDraw, actions: &mut crate::actions::Actions, view: Option<egui::Rect>) {
    if !d.armed {
        return;
    }
    let (mut pos, mut w) = theme::over_view(view, 420.0);
    // the open tool column stays usable: the card stands beside it, or below it when the view has no room beside
    let col_id = egui::Id::new("tool_group_row");
    let col = ctx.memory(|m| m.area_rect(col_id).filter(|_| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle, col_id))));
    if let (Some(c), Some(v)) = (col, view) {
        let h = ctx.memory(|m| m.area_rect(egui::Id::new("water_draw"))).map_or(160.0, |r| r.height());
        let card = egui::Rect::from_min_size(pos, egui::vec2(w + 20.0, h));
        if card.intersects(c) {
            let beside = v.right() - 6.0 - (c.right() + 8.0) - 20.0;
            if beside >= 200.0 {
                pos.x = c.right() + 8.0;
                w = w.min(beside);
            } else {
                pos.y = c.bottom() + 8.0;
            }
        }
    }
    // a short view (a large interface) keeps the ground to draw on: one line of how, the rest on hover
    let roomy = view.is_none_or(|v| v.height() >= 620.0);
    const HOW: &str = "Зажмите {mouse:left} и протяните прямоугольник по земле. Уровень — чуть ниже самой низкой точки края: вода заполнит низину и не перельётся. На ровной земле яма под пруд выкопается сама.";
    let card = egui::Area::new(egui::Id::new("water_draw")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(w);
            ui.label(egui::RichText::new("Создать воду").strong());
            if roomy {
                ui.label(theme::dim(crate::cmds::fill(HOW)));
            } else {
                ui.add(egui::Label::new(theme::dim(crate::cmds::fill("{mouse:drag} по земле — прямоугольник воды"))).truncate()).on_hover_text(crate::cmds::fill(HOW));
            }
            ui.horizontal(|ui| {
                ui.label("Глубина");
                let r = ui.add(egui::DragValue::new(&mut d.depth).range(MIN_DEPTH..=4096.0).speed(4.0).suffix(" ед."));
                theme::mark(ui.ctx(), "water:depth", r.rect);
                ui.label("Уровень");
                let mut auto = d.level.is_none();
                if ui.checkbox(&mut auto, "по краю").changed() {
                    d.level = if auto { None } else { Some(d.rim.or(d.start.or(d.cur).map(|p| p[2])).map_or(0.0, |z| z.round())) };
                }
                if let Some(l) = d.level.as_mut() {
                    ui.add(egui::DragValue::new(l).speed(2.0).suffix(" ед."));
                }
            });
            if let Some(e) = d.last.as_ref().filter(|e| e.parse::<u64>().is_err()) {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            }
            let b = ui.button("Отмена (Esc)");
            theme::mark(ui.ctx(), "water:cancel", b.rect);
            if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(Action::Water(WaterReq { op: "draw".into(), on: Some(false), ..Default::default() }));
            }
        });
    });
    theme::mark(ctx, "water:card", card.response.rect);
}

/// A level or size asked for given water (a number typed on its card, written late) is made only while that
/// water is still selected.
fn still_selected(ids: &[u64], r: &WaterReq) -> Result<(), String> {
    match r.brush {
        Some(b) if !ids.contains(&b) => Err("выбрана другая вода".into()),
        _ => Ok(()),
    }
}

/// A dragged number is taken at every step of the drag; a typed one goes through `typed_metres`.
fn dragged(rs: &[&egui::Response]) -> bool {
    rs.iter().any(|r| r.changed() && (r.dragged() || r.drag_stopped()))
}

/// One undo step for a number dragged: an id kept while the field is dragged.
fn edit_stroke(ui: &egui::Ui, name: &str, rs: &[&egui::Response]) -> Option<u64> {
    let key = egui::Id::new(name);
    if rs.iter().any(|r| r.drag_started()) {
        ui.ctx().data_mut(|d| d.insert_temp(key, crate::tools::seed_now()));
    }
    let live = rs.iter().any(|r| r.dragged() || r.drag_stopped());
    if live { ui.ctx().data(|d| d.get_temp::<u64>(key)) } else { None }
}

/// A length of a water or road card in metres, its drag value `dv`: typed into the editor's own text (see
/// `ui::typing`) and written by `write` (game units in) whatever comes next. The caller handles the drag.
pub(crate) fn typed_metres(ui: &mut egui::Ui, owner: crate::ui::typing::Owner, key: &str, dv: egui::DragValue<'_>, cur: f64, write: impl FnOnce(f64) -> Option<Action> + Send + 'static) -> crate::ui::typing::Typed {
    use crate::ui::typing;
    let k = crate::tools::UNITS_PER_M as f64;
    typing::num(ui, owner, egui::Id::new(("metres", key)), dv, move || typing::comma(cur / k, 2, " м"), typing::parse_comma(" м"), move |m| write(m * k))
}

/// Game units as metres, «2,1 м».
pub fn metres(u: f64) -> String {
    format!("{:.1} м", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// A number field that holds game units and shows and takes metres.
pub(crate) fn in_metres(d: egui::DragValue<'_>) -> egui::DragValue<'_> {
    let k = crate::tools::UNITS_PER_M as f64;
    d.custom_formatter(move |v, _| format!("{:.2}", v / k).replace('.', ","))
        .custom_parser(move |s| crate::ui::prop::finite(&s.trim().trim_end_matches('м').trim().replace(',', ".")).map(|m| m * k))
        .suffix(" м")
}

/// A dragged number that rebuilds the body: kept while dragged, sent once on release.
pub(crate) fn settled(ui: &egui::Ui, name: &str, r: &egui::Response, v: &mut f64) -> bool {
    let key = egui::Id::new(name).with("typed");
    if r.changed() && r.dragged() {
        ui.ctx().data_mut(|d| d.insert_temp(key, *v));
        return false;
    }
    if r.drag_stopped() {
        if let Some(t) = ui.ctx().data_mut(|d| d.remove_temp::<f64>(key)) {
            *v = t;
            return true;
        }
    }
    false
}

/// Ready looks of water; the engine takes one for the whole map.
pub const LOOKS: [(&str, &str); 4] = [("Обычная", "nature/water_coast01"), ("Чистая", "nature/water_canals_water_clear"), ("Мутная", "nature/water_canals_water_murky"), ("Тёмная", "nature/sewer_waterdarkfog")];

/// The water's look: one material for every water of the map, said so on the row.
pub(crate) fn look_row(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, cur: &str) {
    let tip = crate::cmds::fill("Меняется у всей воды карты сразу. {key:edit.undo} — назад");
    let then = |n: String| Action::Water(WaterReq { op: "material".into(), material: Some(n), ..Default::default() });
    if let Some(k) = crate::ui::matrow::row(ui, "Вода", "water:look", &LOOKS, cur, &tip, then) {
        actions.push(Action::Water(WaterReq { op: "material".into(), material: Some(LOOKS[k].1.into()), ..Default::default() }));
    }
    ui.label(theme::faint("Вид воды один на всю карту: выбор меняет всю воду."));
}

/// What «Свой вид воды» holds while the person picks, before «Применить».
#[derive(Clone)]
struct OwnDraft {
    /// The water's look the draft started from: when that changes (applied, undone, another map) the draft goes.
    base: crate::content::ownwater::WaterLook,
    look: crate::content::ownwater::WaterLook,
    picture: Option<std::path::PathBuf>,
}

/// Ready colours of water, as the window shows them.
const COLOURS: [(&str, [u8; 3]); 6] =
    [("зеленоватая", [60, 112, 92]), ("синяя", [40, 92, 160]), ("бирюзовая", [40, 152, 152]), ("бурая", [132, 100, 60]), ("серая", [100, 104, 112]), ("почти чёрная", [24, 28, 28])];

/// «Свой вид воды»: colour, how far one sees in, flow and ripples of the map's water, made into an own water.
fn own_look(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, w: &WaterView) {
    use crate::content::ownwater::{self, Flow};
    let Some((cur, own)) = w.look.clone() else { return };
    let id = egui::Id::new("water_own").with(&w.material);
    let fresh = OwnDraft { base: cur.clone(), look: cur.clone(), picture: None };
    let mut d = ui.ctx().data(|m| m.get_temp::<OwnDraft>(id)).filter(|d| d.base == cur).unwrap_or_else(|| fresh.clone());
    {
        let mut picked = PICKED.lock().unwrap();
        if picked.as_ref().is_some_and(|(m, _)| *m == w.material) {
            d.picture = picked.take().map(|x| x.1);
            d.look.picture = true;
        }
    }
    let head = egui::CollapsingHeader::new("Свой вид воды").id_salt("water_own_head").show(ui, |ui| {
        egui::Grid::new("water_own").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label("Цвет");
            ui.horizontal_wrapped(|ui| {
                for (k, (name, c)) in COLOURS.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                    let on = d.look.colour == *c;
                    ui.painter().rect_filled(r, 3.0, egui::Color32::from_rgb(c[0], c[1], c[2]));
                    if on {
                        ui.painter().rect_stroke(r.expand(1.5), 3.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                    }
                    theme::mark(ui.ctx(), format!("water:own:colour:{k}"), r);
                    if resp.on_hover_text(*name).clicked() {
                        d.look.colour = *c;
                    }
                }
                let r = egui::widgets::color_picker::color_edit_button_srgb(ui, &mut d.look.colour).on_hover_text("Любой цвет");
                theme::mark(ui.ctx(), "water:own:colour", r.rect);
            });
            ui.end_row();
            ui.label("Видно вглубь");
            let mut see = d.look.see;
            let r = ui
                .add(egui::Slider::new(&mut see, ownwater::SEE_RANGE).logarithmic(true).custom_formatter(|v, _| metres(v)))
                .on_hover_text("Как далеко под водой видно дно и вещи: мутная вода — близко, чистая — далеко");
            theme::mark(ui.ctx(), "water:own:see", r.rect);
            d.look.see = see;
            ui.end_row();
            ui.label("Течение");
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let r = ui.radio(d.look.flow.is_none(), "стоит");
                    theme::mark(ui.ctx(), "water:own:still", r.rect);
                    if r.clicked() {
                        d.look.flow = None;
                    }
                    let r = ui.radio(d.look.flow.is_some(), "течёт");
                    theme::mark(ui.ctx(), "water:own:flow", r.rect);
                    if r.clicked() && d.look.flow.is_none() {
                        d.look.flow = Some(Flow { toward: 0.0, speed: ownwater::SPEED_DEFAULT });
                    }
                });
                if let Some(f) = d.look.flow.as_mut() {
                    ui.horizontal_wrapped(|ui| {
                        for (a, code, label) in [(90.0, "n", "на север"), (0.0, "e", "на восток"), (270.0, "s", "на юг"), (180.0, "w", "на запад")] {
                            let r = ui.radio((f.toward - a).abs() < 0.5, label).on_hover_text("Север — как на компасе в углу вида");
                            theme::mark(ui.ctx(), format!("water:own:to:{code}"), r.rect);
                            if r.clicked() {
                                f.toward = a;
                            }
                        }
                    });
                    let r = ui.add(egui::Slider::new(&mut f.speed, ownwater::SPEED_RANGE).show_value(false).text("быстрее")).on_hover_text("Как быстро бежит рябь");
                    theme::mark(ui.ctx(), "water:own:speed", r.rect);
                    // what flows is the picture of the ripples: worth saying where it is chosen
                    let r = ui.add(egui::Label::new("Течёт только рябь: вещи и людей вода не сносит. В окне вода стоит — бежит она в игре.").wrap());
                    theme::mark(ui.ctx(), "water:own:flow_note", r.rect);
                }
            });
            ui.end_row();
            ui.label("Рябь");
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let r = ui.radio(!d.look.picture, "как у воды игры");
                    theme::mark(ui.ctx(), "water:own:ripples:game", r.rect);
                    if r.clicked() {
                        d.look.picture = false;
                        d.picture = None;
                    }
                    let r = ui.radio(d.look.picture, "из своей картинки");
                    theme::mark(ui.ctx(), "water:own:ripples:own", r.rect);
                    if r.clicked() {
                        d.look.picture = true;
                    }
                });
                if d.look.picture {
                    ui.horizontal_wrapped(|ui| {
                        let b = ui.button("Выбрать картинку…").on_hover_text("Светлое на картинке станет гребнями волн, тёмное — впадинами");
                        theme::mark(ui.ctx(), "water:own:pick", b.rect);
                        if b.clicked() {
                            actions.push(Action::Water(WaterReq { op: "pick_picture".into(), ..Default::default() }));
                        }
                        match &d.picture {
                            Some(p) => ui.label(theme::dim(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
                            None if cur.picture => ui.label(theme::dim("своя картинка уже есть")),
                            None => ui.label(egui::RichText::new("картинка не выбрана").color(theme::WARN)),
                        };
                    });
                }
            });
            ui.end_row();
        });
        let changed = d.look != cur || d.picture.is_some();
        let ready = !d.look.picture || d.picture.is_some() || cur.picture;
        ui.horizontal(|ui| {
            let b = ui.add_enabled(changed && ready, egui::Button::new("Применить")).on_hover_text(crate::cmds::fill("Вся вода карты станет такой. {key:edit.undo} вернёт прежний вид воды, если он был из игры"));
            theme::mark(ui.ctx(), "water:own:apply", b.rect);
            if b.clicked() {
                actions.push(Action::Water(WaterReq {
                    op: "own".into(),
                    from: Some(d.look.from.clone()),
                    colour: Some(d.look.colour),
                    see: Some(d.look.see),
                    toward: d.look.flow.map(|f| f.toward),
                    speed: d.look.flow.map(|f| f.speed),
                    ripples: Some(d.look.picture),
                    picture: d.picture.as_ref().map(|p| p.display().to_string()),
                    ..Default::default()
                }));
            }
            let b = ui.add_enabled(changed, egui::Button::new("Как было"));
            theme::mark(ui.ctx(), "water:own:reset", b.rect);
            if b.clicked() {
                d = fresh.clone();
            }
        });
        let where_ = if own { "Это своя вода из «Мои текстуры»: на других картах с ней она изменится тоже." } else { "Станет своей водой в «Мои текстуры» и попадёт в карту при сборке." };
        ui.add(egui::Label::new(theme::faint(where_)).wrap());
    });
    theme::mark(ui.ctx(), "water:own", head.header_response.rect);
    ui.ctx().data_mut(|m| m.insert_temp(id, d));
}

/// The ground paint of the bank and the bed: the editor's pick or one of the ground's own paints.
fn bank_paint(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, w: &WaterView, s: &crate::shape::CardInfo) {
    if let Some(m) = bank_combo(ui, &w.paints, s.paint.as_deref()) {
        actions.push(Action::Shape(crate::shape::ShapeReq { op: "set".into(), rec: Some(s.rec), part: Some("bank".into()), material: Some(m), ..Default::default() }));
    }
}

/// The bank paint among the ground's `paints` (texture, name); `cur` None is the editor's pick. Returns the
/// paint chosen, empty for the editor's pick.
pub(crate) fn bank_combo(ui: &mut egui::Ui, paints: &[(String, String)], cur: Option<&str>) -> Option<String> {
    let name = |tex: &str| paints.iter().find(|(t, _)| t.eq_ignore_ascii_case(tex)).map_or_else(|| crate::ui::matrow::short(tex), |(_, n)| n.clone());
    let shown = cur.map_or_else(|| "сам подберу".to_string(), name);
    let mut pick: Option<String> = None;
    let c = egui::ComboBox::from_id_salt("shape_paint").selected_text(shown).width(160.0).show_ui(ui, |ui| {
        let r = ui.selectable_label(cur.is_none(), "сам подберу").on_hover_text("Земля без травы из красок этой земли: грязь, песок, гравий");
        theme::mark(ui.ctx(), "shape:paint:auto", r.rect);
        if r.clicked() && cur.is_some() {
            pick = Some(String::new());
        }
        for (k, (tex, n)) in paints.iter().enumerate() {
            let on = cur.is_some_and(|p| p.eq_ignore_ascii_case(tex));
            let r = ui.selectable_label(on, n).on_hover_text(tex.as_str());
            theme::mark(ui.ctx(), format!("shape:paint:{k}"), r.rect);
            if r.clicked() && !on {
                pick = Some(tex.clone());
            }
        }
    });
    theme::mark(ui.ctx(), "shape:paint", c.response.rect);
    c.response.on_hover_text("Чем покрашена земля у воды. Это краски самой земли, как у кисти «Краска»");
    pick
}

/// The card's part for water made by points: its own width, depth, bank and level, each a rebuild.
fn shape_card(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, w: &WaterView, s: &crate::shape::CardInfo) {
    let set = |actions: &mut crate::actions::Actions, r: crate::shape::ShapeReq| actions.push(Action::Shape(crate::shape::ShapeReq { op: "set".into(), ..r }));
    let rec = s.rec;
    let owner = crate::ui::typing::Owner::Ent(rec);
    let typed = move |q: crate::shape::ShapeReq| Some(Action::Shape(crate::shape::ShapeReq { op: "set".into(), rec: Some(rec), ..q }));
    egui::Grid::new("shape_card").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        if !s.closed {
            ui.label("Ширина");
            let mut v = ui.ctx().data(|d| d.get_temp::<f64>(egui::Id::new("shape_width").with("typed"))).unwrap_or(s.width);
            let dv = in_metres(egui::DragValue::new(&mut v).range(crate::shape::WIDTH).speed(4.0));
            let t = typed_metres(ui, owner, "shape_width", dv, s.width, move |x| typed(crate::shape::ShapeReq { width: Some(x), ..Default::default() }));
            let r = t.resp.on_hover_text("Ширина реки по всей длине; у точки — тащите её край, когда рисуете");
            theme::mark(ui.ctx(), "shape:width", r.rect);
            if !t.typing && settled(ui, "shape_width", &r, &mut v) {
                set(actions, crate::shape::ShapeReq { width: Some(v), ..Default::default() });
            }
            ui.end_row();
        }
        ui.label("Глубина");
        let mut v = ui.ctx().data(|d| d.get_temp::<f64>(egui::Id::new("shape_depth").with("typed"))).unwrap_or(s.depth);
        let dv = in_metres(egui::DragValue::new(&mut v).range(crate::shape::DEPTH).speed(2.0));
        let t = typed_metres(ui, owner, "shape_depth", dv, s.depth, move |x| typed(crate::shape::ShapeReq { depth: Some(x), ..Default::default() }));
        let r = t.resp.on_hover_text("Как глубоко выкопано русло под водой");
        theme::mark(ui.ctx(), "shape:depth", r.rect);
        if !t.typing && settled(ui, "shape_depth", &r, &mut v) {
            set(actions, crate::shape::ShapeReq { depth: Some(v), ..Default::default() });
        }
        ui.end_row();
        ui.label("Берег");
        ui.horizontal(|ui| {
            for (k, (name, _)) in crate::shape::BANKS.iter().enumerate() {
                let b = ui.selectable_label(s.bank == k, *name);
                theme::mark(ui.ctx(), format!("shape:bank:{k}"), b.rect);
                if b.clicked() && s.bank != k {
                    set(actions, crate::shape::ShapeReq { bank: Some(k), ..Default::default() });
                }
            }
        });
        ui.end_row();
        ui.label("Берег и дно");
        bank_paint(ui, actions, w, s);
        ui.end_row();
        ui.label("Уровень воды");
        ui.horizontal(|ui| {
            let mut v = ui.ctx().data(|d| d.get_temp::<f64>(egui::Id::new("shape_level").with("typed"))).unwrap_or(w.level);
            let dv = in_metres(egui::DragValue::new(&mut v).speed(1.0));
            let t = typed_metres(ui, owner, "shape_level", dv, w.level, move |x| typed(crate::shape::ShapeReq { level: Some(x), ..Default::default() }));
            let r = t.resp.on_hover_text("Высота глади; русло и берег пересоберутся под неё");
            theme::mark(ui.ctx(), "shape:level", r.rect);
            if !t.typing && settled(ui, "shape_level", &r, &mut v) {
                set(actions, crate::shape::ShapeReq { level: Some(v), ..Default::default() });
            }
            for (txt, d, mark) in [("ниже", -16.0, "shape:down"), ("выше", 16.0, "shape:up")] {
                let bt = ui.button(txt).on_hover_text(format!("на {}", metres(16.0)));
                theme::mark(ui.ctx(), mark, bt.rect);
                if bt.clicked() {
                    set(actions, crate::shape::ShapeReq { level: Some(w.level + d), ..Default::default() });
                }
            }
        });
        ui.end_row();
    });
    look_row(ui, actions, &w.material);
    own_look(ui, actions, w);
    ui.add_space(4.0);
    let b = ui.button("Править точки").on_hover_text(crate::cmds::fill("Вид сверху на всю воду: точки можно тащить, {mouse:left} по линии — новая точка"));
    theme::mark(ui.ctx(), "shape:points", b.rect);
    if b.clicked() {
        actions.push(Action::Shape(crate::shape::ShapeReq { op: "look".into(), ..Default::default() }));
    }
    if !w.warnings.is_empty() {
        ui.add_space(6.0);
        for t in &w.warnings {
            ui.label(egui::RichText::new(format!("⚠ {t}")).color(theme::WARN));
        }
    }
    ui.add_space(6.0);
    let del = ui.button("Удалить воду").on_hover_text(crate::cmds::fill("Вода уходит, выкопанное русло остаётся; {key:edit.undo} — назад"));
    theme::mark(ui.ctx(), "water:delete", del.rect);
    if del.clicked() {
        actions.push(Action::Brush(BrushReq { op: "delete".into(), ..Default::default() }));
    }
}

/// The card of a selection that is all water; false when it is not water (the brush card is shown then).
pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, w: Option<&WaterView>) -> bool {
    let Some(w) = w else { return false };
    let push = |actions: &mut crate::actions::Actions, r: WaterReq| actions.push(Action::Water(r));
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, Icon::KindWater, egui::Color32::from_rgb(110, 170, 220), set);
        ui.vertical(|ui| {
            match &w.shape {
                Some(s) => {
                    ui.label(egui::RichText::new(if s.closed { "Озеро" } else { "Река" }).size(17.0).strong());
                    let what = if s.closed { "берег" } else { "длина" };
                    ui.label(theme::dim(format!(
                        "из {} · {what} {} · глубина до {}",
                        crate::names::count(s.points, "точки", "точек", "точек"),
                        metres(s.length),
                        metres(w.level - w.bottom)
                    )));
                }
                None => {
                    ui.label(egui::RichText::new("Вода").size(17.0).strong());
                    let sub = if w.count == 1 { "одним куском".to_string() } else { format!("из {} частей", w.count) };
                    ui.label(theme::dim(format!("{sub} · глубина до {}", metres(w.level - w.bottom))));
                }
            }
        });
    });
    ui.add_space(6.0);
    if let Some(s) = &w.shape {
        shape_card(ui, actions, w, s);
        return true;
    }
    theme::section(ui, "Уровень воды");
    ui.horizontal(|ui| {
        // while typing, the field keeps the typed value: reset to the map's it would drop the edit text
        let mut level = ui.ctx().data(|d| d.get_temp::<f64>(egui::Id::new("water_level").with("typed"))).unwrap_or(w.level);
        let (first, was) = (w.first, w.level);
        let dv = in_metres(egui::DragValue::new(&mut level).speed(1.0));
        let t = match first {
            Some(b) => typed_metres(ui, crate::ui::typing::Owner::Brush(b), "water_level", dv, was, move |x| Some(Action::Water(WaterReq { op: "level".into(), brush: Some(b), level: Some(x), ..Default::default() }))),
            None => crate::ui::typing::Typed { resp: ui.add(dv), typing: false },
        };
        let r = t.resp.on_hover_text("Тяните мышью или впишите высоту. Дно остаётся на месте.");
        theme::mark(ui.ctx(), "water:level", r.rect);
        let stroke = edit_stroke(ui, "water_level_stroke", &[&r]);
        if !t.typing && dragged(&[&r]) {
            push(actions, WaterReq { op: "level".into(), level: Some(level), stroke, ..Default::default() });
        }
        for (txt, d, mark) in [("ниже", -16.0, "water:down"), ("выше", 16.0, "water:up")] {
            let bt = ui.button(txt).on_hover_text(format!("на {}", metres(16.0)));
            theme::mark(ui.ctx(), mark, bt.rect);
            if bt.clicked() {
                push(actions, WaterReq { op: "level".into(), level: Some(w.level + d), ..Default::default() });
            }
        }
    });
    look_row(ui, actions, &w.material);
    own_look(ui, actions, w);
    if let Some([sx, sy]) = w.size {
        theme::section(ui, "Размер");
        ui.horizontal(|ui| {
            let [mut a, mut b] = ui.ctx().data(|d| d.get_temp::<[f64; 2]>(egui::Id::new("water_size").with("typed"))).unwrap_or([sx, sy]);
            let first = w.first;
            let side = |ui: &mut egui::Ui, k: usize, v: &mut f64| {
                let dv = in_metres(egui::DragValue::new(v).range(MIN_SIDE..=32768.0).speed(4.0));
                match first {
                    Some(id) => typed_metres(ui, crate::ui::typing::Owner::Brush(id), ["water_size_x", "water_size_y"][k], dv, [sx, sy][k], move |x| {
                        let mut ab = [sx, sy];
                        ab[k] = x.max(MIN_SIDE);
                        Some(Action::Water(WaterReq { op: "size".into(), brush: Some(id), size: Some(ab), ..Default::default() }))
                    }),
                    None => crate::ui::typing::Typed { resp: ui.add(dv), typing: false },
                }
            };
            let ta = side(ui, 0, &mut a);
            ui.label("×");
            let tb = side(ui, 1, &mut b);
            theme::mark(ui.ctx(), "water:size_x", ta.resp.rect);
            theme::mark(ui.ctx(), "water:size_y", tb.resp.rect);
            let stroke = edit_stroke(ui, "water_size_stroke", &[&ta.resp, &tb.resp]);
            if !ta.typing && !tb.typing && dragged(&[&ta.resp, &tb.resp]) {
                push(actions, WaterReq { op: "size".into(), size: Some([a, b]), stroke, ..Default::default() });
            }
        });
    } else {
        ui.label(theme::faint("Двигать — стрелками, как постройку. Размер меняется у воды из одного куска."));
    }
    if !w.warnings.is_empty() {
        ui.add_space(6.0);
        for t in &w.warnings {
            ui.label(egui::RichText::new(format!("⚠ {t}")).color(theme::WARN));
        }
    }
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        if theme::icon_button(ui, set, Icon::Copy, &crate::cmds::fill("Копия рядом ({key:sel.duplicate})"), false, true).clicked() {
            actions.push(Action::Brush(BrushReq { op: "duplicate".into(), ..Default::default() }));
        }
        let del = theme::icon_button(ui, set, Icon::Delete, "Удалить воду", false, true);
        theme::mark(ui.ctx(), "water:delete", del.rect);
        if del.clicked() {
            actions.push(Action::Brush(BrushReq { op: "delete".into(), ..Default::default() }));
        }
        let mk = ui.button("Создать воду…");
        theme::mark(ui.ctx(), "water:create", mk.rect);
        if mk.clicked() {
            push(actions, WaterReq { op: "draw".into(), on: Some(true), ..Default::default() });
        }
    });
    true
}
