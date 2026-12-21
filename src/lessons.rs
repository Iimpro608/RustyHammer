//! «Обучение»: lessons that lead through a real build on a fresh map made by «Новая карта». A step is one
//! short sentence, a highlight on the button or place it is about, and a condition on the editor's state;
//! the step is done when the condition holds, so there is no «Далее» to press. «Показать» does the step
//! with the same requests the control port takes; «Пропустить» and «Назад» move by hand.
//!
//! Lessons are JSON files: built-in ones from `assets/lessons`, more from a `lessons` folder next to the
//! program, same format (see `assets/lessons/README.md`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::{Action, Actions};
use crate::app::Session;
use crate::ui::{UiState, theme};

const BUILT_IN: &[&str] = &[
    include_str!("../assets/lessons/basics.json"),
    include_str!("../assets/lessons/home.json"),
    include_str!("../assets/lessons/blockwork.json"),
    include_str!("../assets/lessons/forms.json"),
    include_str!("../assets/lessons/land.json"),
    include_str!("../assets/lessons/objects.json"),
    include_str!("../assets/lessons/mechs.json"),
    include_str!("../assets/lessons/mapgame.json"),
    include_str!("../assets/lessons/together.json"),
];

/// The short lessons the course had before the long ones took them in: each one is in exactly one `replaces`.
#[cfg(test)]
const OLD_IDS: &[&str] = &[
    "look", "place", "copy", "drop", "turn", "build", "house2", "new", "blocks", "opening", "shapes", "points", "figures", "faces", "ground", "road", "light", "things",
    "prefab", "mech", "mech2", "areas", "history", "keys", "game",
];

#[derive(Deserialize, Clone, Debug)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub minutes: u32,
    /// The part of the course the lesson belongs to: the picker puts a heading over each run of lessons with
    /// the same part, in the order of the list.
    #[serde(default)]
    pub part: String,
    /// Picture on the tile: an icon name from the editor's set.
    #[serde(default)]
    pub picture: String,
    #[serde(default)]
    pub map: MapSpec,
    /// Control-port requests run once on the fresh practice map, before the first step.
    #[serde(default)]
    pub setup: Vec<Value>,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// What the end card says was learned, one short line each.
    #[serde(default)]
    pub learned: Vec<String>,
    /// The lesson the end card offers next.
    #[serde(default)]
    pub next: Option<String>,
    /// Tool ids whose «Справочник» cards the end card links to, and which link back here.
    #[serde(default)]
    pub guide: Vec<String>,
    /// Tool rows that offer this lesson the first time they are taken.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Ids of earlier, shorter lessons this one took in: when all of them were finished, so is this one.
    #[serde(default)]
    pub replaces: Vec<String>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct MapSpec {
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub ground: Option<String>,
    #[serde(default)]
    pub time: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Step {
    /// One short sentence.
    pub say: String,
    /// Marks to outline; the first one on screen wins.
    #[serde(default)]
    pub point: Vec<String>,
    pub done: Done,
    /// Control-port requests that do the step for the user.
    #[serde(default)]
    pub show: Vec<Value>,
    /// The step is left out when no tool row has this id (a tool another build may not have yet).
    #[serde(default)]
    pub needs: Option<String>,
    /// What the step asks for, drawn in the view where it belongs: same requests as `show`. Without it the
    /// picture is taken from `show`, so what is drawn is what «Показать» would build.
    #[serde(default)]
    pub ghost: Option<Vec<Value>>,
    /// A long lesson goes in parts: the step that opens one carries its name.
    #[serde(default)]
    pub chapter: Option<String>,
    /// On the step that opens a part: requests run whenever the lesson comes into that part (a view of the
    /// part's corner of the map), so a lesson picked up again or taken back a part starts out looking there.
    #[serde(default)]
    pub begin: Vec<Value>,
}

impl Step {
    pub fn available(&self) -> bool {
        self.needs.as_deref().is_none_or(|id| crate::ui::toolgroups::TOOLS.iter().any(|t| t.id == id))
    }
}

/// All given parts must hold.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Done {
    /// The group whose row is open: things, build, ground, light.
    #[serde(default)]
    pub group: Option<String>,
    /// The tool row in hand, as `tool_row` in the ui report (build.room, terrain.paint…).
    #[serde(default)]
    pub row: Option<String>,
    /// The «Рельеф» brush in hand, by its code (path, ramp, stamp, plateau…).
    #[serde(default)]
    pub brush: Option<String>,
    /// At least `n` undo steps with this label.
    #[serde(default)]
    pub label: Option<String>,
    /// At least `n` built parts of this kind (wall, roof, stairs, fence, found…).
    #[serde(default)]
    pub house: Option<String>,
    /// At least `n` point entities whose model path contains this; `a|b` takes either.
    #[serde(default)]
    pub model: Option<String>,
    /// At least `n` point entities of this class.
    #[serde(default)]
    pub class: Option<String>,
    /// A mark is on screen (a window or card is open).
    #[serde(default)]
    pub mark: Option<String>,
    /// The map is saved.
    #[serde(default)]
    pub saved: Option<bool>,
    /// The last build finished without error.
    #[serde(default)]
    pub built: Option<bool>,
    /// At least `n` openings of this kind (door, window, arch, gate) in built walls.
    #[serde(default)]
    pub opening: Option<String>,
    /// The map's weather is this «Мир» tile (day, dusk, moon_night, misty_morning, storm), however it
    /// was set: by the tile, by «Показать», or back to it after another one.
    #[serde(default)]
    pub weather: Option<String>,
    /// Only what stands where it belongs counts for `house`, `model` and `class`: a part's foot on the
    /// ground under it, a roof on the tops of walls, a thing with its origin at the ground.
    #[serde(default)]
    pub ground: bool,
    /// Somewhere the ground stands at least this much above where the map made it (a hill really grew).
    #[serde(default)]
    pub rise: Option<f64>,
    /// Somewhere the ground lies at least this much below where the map made it (a pit, a ditch).
    #[serde(default)]
    pub dig: Option<f64>,
    /// The ground's blend really changed somewhere since the step began.
    #[serde(default)]
    pub painted: bool,
    /// A stair counts only when its top end is at a door and its top step at the door's sill.
    #[serde(default)]
    pub to_door: bool,
    /// The view turned at least this many degrees since the step began.
    #[serde(default)]
    pub turn: Option<f32>,
    /// The view flew at least this many units since the step began.
    #[serde(default)]
    pub fly: Option<f32>,
    /// The view is within `within` units of a thing whose model contains this.
    #[serde(default)]
    pub near: Option<String>,
    #[serde(default)]
    pub within: Option<f32>,
    /// A thing whose model contains this is selected.
    #[serde(default)]
    pub picked: Option<String>,
    /// A thing (of `model`, when given) stands at least this far from where it stood when the step began.
    #[serde(default)]
    pub moved: Option<f64>,
    /// The work mode, by its code (models, blocks, ground…).
    #[serde(default)]
    pub mode: Option<String>,
    /// At least this many faces picked with «Грани».
    #[serde(default)]
    pub faces: Option<u64>,
    /// The step only tells something: «Понятно» on the card moves on.
    #[serde(default)]
    pub ack: bool,
    /// Only what lies where the step's picture shows it counts for `house`, `opening`, `model` and `class`:
    /// the picture is the place, so a wall drawn elsewhere does not pass.
    #[serde(default)]
    pub in_ghost: bool,
    /// A hole went through a block where the step's picture puts a ring: some point close to a ring that
    /// was inside a block when the step began is in the open now.
    #[serde(default)]
    pub hole: bool,
    /// At least `n` openings of this kind (window, hatch, dormer) in built roofs; with `in_ghost`, only in the
    /// picture.
    #[serde(default)]
    pub roof_hole: Option<String>,
    /// One side of a built wall (out, in) has a new material since the step began, and its other sides kept
    /// theirs.
    #[serde(default)]
    pub side_mat: Option<String>,
    /// The selected road has its own material on this part (road, edge).
    #[serde(default)]
    pub road_mat: Option<String>,
    /// A new prefab was saved since the step began.
    #[serde(default)]
    pub prefab_saved: bool,
    /// The command with this id has a key of the user's own.
    #[serde(default)]
    pub bound: Option<String>,
    /// This button or window is no longer on screen: a window closed.
    #[serde(default)]
    pub gone: Option<String>,
    /// A build area holds this map point `[x, y]`.
    #[serde(default)]
    pub area: Option<[f64; 2]>,
    /// Drawing build areas is on (the «Области» tool).
    #[serde(default)]
    pub drawing_areas: bool,
    /// The command with this id is back on its usual key.
    #[serde(default)]
    pub unbound: Option<String>,
    /// At least this many blocks made since the step began; with `in_ghost`, only those in the picture.
    #[serde(default)]
    pub block: Option<usize>,
    /// At least this many things or blocks are selected.
    #[serde(default)]
    pub selected: Option<usize>,
    /// A prefab is in hand, ready to be put down.
    #[serde(default)]
    pub prefab_held: bool,
    /// The ground itself is selected (a click on it with «Выбор»).
    #[serde(default)]
    pub ground_picked: bool,
    /// Only what was done on this step counts for `label`, `model` and `class`: in a long lesson the same kind of
    /// thing made in an earlier part does not pass the step.
    #[serde(default)]
    pub fresh: bool,
    #[serde(default = "one")]
    pub n: usize,
}

/// A history label against a pattern where `*` stands for any text (a prefab's or an inscription's own name).
fn label_is(label: &str, pat: &str) -> bool {
    let mut parts = pat.split('*');
    let first = parts.next().unwrap_or("");
    let Some(mut rest) = label.strip_prefix(first) else { return false };
    let tail: Vec<&str> = parts.collect();
    let Some((last, mid)) = tail.split_last() else { return rest.is_empty() };
    for m in mid {
        let Some(i) = rest.find(m) else { return false };
        rest = &rest[i + m.len()..];
    }
    rest.ends_with(last)
}

/// The side planes of every fixed block (the world and details).
fn fixed_solids(world: &World) -> Vec<Vec<crate::brush::Plane>> {
    let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return Vec::new() };
    ed.doc
        .solids()
        .filter(|(_, owner)| {
            // a door leaf, a pane or a hatch lid stands in the opening it came with: only fixed blocks close a hole
            let class = ed.doc.owner_kv(owner).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|x| x.1));
            class.is_none_or(|c| c.eq_ignore_ascii_case("func_detail"))
        })
        .filter_map(|(id, _)| {
            let text = ed.doc.solid(id)?;
            let planes: Vec<crate::brush::Plane> = text.lines().filter(|l| l.trim_start().starts_with("\"plane\"")).filter_map(|l| crate::brush::parse_plane(l.trim_start().trim_start_matches("\"plane\"")).map(|x| x.0)).collect();
            (planes.len() >= 4).then_some(planes)
        })
        .collect()
}

/// Whether a map point is inside any of these blocks.
fn inside_any(solids: &[Vec<crate::brush::Plane>], p: [f64; 3]) -> bool {
    solids.iter().any(|planes| {
        let side = |pl: &crate::brush::Plane| pl.n[0] * p[0] + pl.n[1] * p[1] + pl.n[2] * p[2] - pl.d;
        // the winding of a side's points decides which way its normal faces: inside is on one side of all
        planes.iter().all(|pl| side(pl) < -0.5) || planes.iter().all(|pl| side(pl) > 0.5)
    })
}

/// Points round the rings of a picture where a hole is looked for: a hand misses the middle by a little, and
/// cut letters are thin strokes, so the grid is fine across the face.
fn hole_probes(ghost: &[Ghost]) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for g in ghost.iter().filter(|g| g.kind == GhostKind::Ring) {
        let Some(c) = g.pts.first() else { continue };
        for dz in [-16.0, -8.0, 0.0, 8.0, 16.0] {
            for dx in [-32.0, -24.0, -16.0, -8.0, 0.0, 8.0, 16.0, 24.0, 32.0] {
                for dy in [-20.0, 0.0, 20.0] {
                    out.push([c[0] + dx, c[1] + dy, c[2] + dz]);
                }
            }
        }
    }
    out
}

/// Materials of every built wall: out, in, edge, by where the wall stands.
fn wall_mats(world: &mut World) -> std::collections::HashMap<String, Vec<String>> {
    let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
    let parts = info.ok().and_then(|v| v.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
    parts
        .iter()
        .filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall"))
        .filter_map(|p| Some((format!("{} {}", p.get("a")?, p.get("b")?), p.get("mats")?.as_array()?.iter().map(|m| m.as_str().unwrap_or("").to_string()).collect())))
        .collect()
}

/// Height of the ground (terrain) under a Source point, from straight above.
fn ground_at(world: &World, x: f64, y: f64) -> Option<f64> {
    const TOP: f64 = 32768.0;
    crate::disp_make::pick(world, [x, y, TOP], [0.0, 0.0, -1.0]).map(|(_, _, d)| TOP - d)
}

/// Above this a foot is floating (a room's walls stand on its stone plinth, 16–32 high); walls and steps
/// also sink up to `SINK` into the ground on purpose.
const FLOAT: f64 = 40.0;
const SINK: f64 = 128.0;

fn rests(world: &World, z: f64, pts: &[[f64; 2]]) -> bool {
    let gs: Vec<f64> = pts.iter().filter_map(|p| ground_at(world, p[0], p[1])).collect();
    // no ground under it to measure against (a map without terrain): not judged
    let Some(low) = gs.iter().copied().reduce(f64::min) else { return true };
    z <= low + FLOAT && z >= low - SINK
}

fn v2(v: Option<&Value>) -> Option<[f64; 2]> {
    v.and_then(|x| serde_json::from_value::<[f64; 2]>(x.clone()).ok())
}

/// Doors of the built walls: (centre on the wall line, sill height).
fn doors(parts: &[Value]) -> Vec<([f64; 2], f64)> {
    openings_of(parts, "door")
}

/// Openings of a kind in the built walls: (centre on the wall line, sill height).
fn openings_of(parts: &[Value], kind: &str) -> Vec<([f64; 2], f64)> {
    let mut out = Vec::new();
    for w in parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")) {
        let (Some(a), Some(b), Some(base)) = (v2(w.get("a")), v2(w.get("b")), w.get("base").and_then(|x| x.as_f64())) else { continue };
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
        for o in w.get("ops").and_then(|o| o.as_array()).into_iter().flatten() {
            if o.get("kind").and_then(|k| k.as_str()) != Some(kind) {
                continue;
            }
            let at = o.get("at").and_then(|x| x.as_f64()).unwrap_or(0.0);
            let z0 = o.get("z0").and_then(|x| x.as_f64()).unwrap_or(0.0);
            out.push(([a[0] + (b[0] - a[0]) * at / len, a[1] + (b[1] - a[1]) * at / len], base + z0));
        }
    }
    out
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
    (p[0] - a[0] - d[0] * t).hypot(p[1] - a[1] - d[1] * t)
}

/// A stair whose top end stands at a door and whose top step is level with its sill: one can walk in.
fn stair_to_door(p: &Value, parts: &[Value]) -> bool {
    let (Some(b), Some(z1)) = (v2(p.get("b")), p.get("z").and_then(|z| z.get(2)).and_then(|x| x.as_f64())) else { return false };
    doors(parts).iter().any(|(c, sill)| (b[0] - c[0]).hypot(b[1] - c[1]) < 72.0 && (z1 - sill).abs() <= 16.0)
}

/// Whether a built part (as the house info lists it) sits where it should.
fn part_ok(world: &World, p: &Value, parts: &[Value]) -> bool {
    let f = |k: &str| p.get(k).and_then(|x| x.as_f64());
    let z = |i: usize| p.get("z").and_then(|x| x.get(i)).and_then(|x| x.as_f64());
    let poly: Vec<[f64; 2]> = p.get("poly").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|q| v2(Some(q))).collect()).unwrap_or_default();
    let centre = |pts: &[[f64; 2]]| [pts.iter().map(|q| q[0]).sum::<f64>() / pts.len().max(1) as f64, pts.iter().map(|q| q[1]).sum::<f64>() / pts.len().max(1) as f64];
    match p.get("kind").and_then(|k| k.as_str()).unwrap_or("") {
        "wall" | "fence" | "stair" => {
            let (Some(a), Some(b)) = (v2(p.get("a")), v2(p.get("b"))) else { return false };
            let foot = f("bottom").or_else(|| z(0));
            let Some(foot) = foot else { return false };
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            // a stair stands with its low end on the ground; its top end rests on what it climbs to
            let pts = if p.get("kind").and_then(|k| k.as_str()) == Some("stair") { vec![a] } else { vec![a, mid, b] };
            rests(world, foot, &pts)
        }
        "roof" => {
            let Some(zb) = f("z") else { return false };
            let lo = [poly.iter().map(|q| q[0]).fold(f64::MAX, f64::min) - 64.0, poly.iter().map(|q| q[1]).fold(f64::MAX, f64::min) - 64.0];
            let hi = [poly.iter().map(|q| q[0]).fold(f64::MIN, f64::max) + 64.0, poly.iter().map(|q| q[1]).fold(f64::MIN, f64::max) + 64.0];
            parts.iter().filter(|w| w.get("kind").and_then(|k| k.as_str()) == Some("wall")).any(|w| {
                let (Some(a), Some(b), Some(top)) = (v2(w.get("a")), v2(w.get("b")), w.get("top").and_then(|x| x.as_f64())) else { return false };
                let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                (top - zb).abs() < 2.0 && (lo[0]..=hi[0]).contains(&m[0]) && (lo[1]..=hi[1]).contains(&m[1])
            })
        }
        // floors, ceilings and foundations: the lowest slab of a room is on the ground, upper ones are not judged
        _ if !poly.is_empty() => {
            let Some(z0) = z(0) else { return false };
            let c = centre(&poly);
            let lowest = parts.iter().filter(|q| q.get("group") == p.get("group") && q.get("poly").is_some()).filter_map(|q| q.get("z").and_then(|x| x.get(0)).and_then(|x| x.as_f64())).fold(f64::MAX, f64::min);
            z0 > lowest + 1.0 || rests(world, z0, &[c])
        }
        _ => true,
    }
}

/// Where a built part stands on the map, seen from above: the middle of a wall or stair, the centre of a roof
/// or floor outline.
fn part_at(p: &Value) -> Option<[f64; 2]> {
    if let (Some(a), Some(b)) = (v2(p.get("a")), v2(p.get("b"))) {
        return Some([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    }
    let poly: Vec<[f64; 2]> = p.get("poly").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|q| v2(Some(q))).collect()).unwrap_or_default();
    (!poly.is_empty()).then(|| [poly.iter().map(|q| q[0]).sum::<f64>() / poly.len() as f64, poly.iter().map(|q| q[1]).sum::<f64>() / poly.len() as f64])
}

/// Whether a point of the map (from above) lies in the step's picture: inside the outline of any of its
/// parts, with room for a hand that missed by a little (a ring stands for a place, so it is wider).
fn in_picture(ghost: &[Ghost], p: [f64; 2]) -> bool {
    ghost.iter().filter(|g| g.kind != GhostKind::Swipe && !g.pts.is_empty()).any(|g| {
        let pad = if g.kind == GhostKind::Ring { 128.0 } else { 96.0 };
        let (lo, hi) = g.pts.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
        p[0] >= lo[0] - pad && p[0] <= hi[0] + pad && p[1] >= lo[1] - pad && p[1] <= hi[1] + pad
    })
}

fn one() -> usize {
    1
}

/// Keys of lesson requests that hold a map point `[x, y(, z)]`, and those that hold a list of them.
const POINT_KEYS: &[&str] = &["lo", "hi", "at", "a", "b", "near", "pos", "tap", "rtap", "from", "to"];
const POINTS_KEYS: &[&str] = &["pts", "drag"];

/// Every map point of a lesson request, by the keys above; a `cam` gives its position, not its angles.
fn each_point(v: &mut Value, f: &mut impl FnMut(&mut Vec<Value>)) {
    let point = |p: &mut Value, f: &mut dyn FnMut(&mut Vec<Value>)| {
        if let Value::Array(a) = p {
            if a.len() >= 2 && a[..2].iter().all(Value::is_number) {
                f(a);
            }
        }
    };
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if POINT_KEYS.contains(&k.as_str()) {
                    point(x, f);
                } else if POINTS_KEYS.contains(&k.as_str()) {
                    if let Value::Array(a) = x {
                        a.iter_mut().for_each(|p| point(p, f));
                    }
                } else if k == "cam" {
                    if let Some(p) = x.get_mut(0) {
                        point(p, f);
                    }
                } else {
                    each_point(x, f);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| each_point(x, f)),
        _ => {}
    }
}

/// Every request of a lesson that can hold map points.
fn requests_mut(x: &mut Lesson) -> impl Iterator<Item = &mut Value> {
    x.setup.iter_mut().chain(x.steps.iter_mut().flat_map(|s| s.show.iter_mut().chain(s.begin.iter_mut()).chain(s.ghost.iter_mut().flatten())))
}

/// The lesson moved by `o` on the map: its setup, pictures, «Показать» and views all go along, so a lesson
/// run after another one on the same map works at a free place of its own.
pub fn shifted(x: &Lesson, o: [f64; 2]) -> Lesson {
    let mut y = x.clone();
    if o == [0.0, 0.0] {
        return y;
    }
    for v in requests_mut(&mut y) {
        each_point(v, &mut |a: &mut Vec<Value>| {
            for i in 0..2 {
                a[i] = serde_json::json!(a[i].as_f64().unwrap_or(0.0) + o[i]);
            }
        });
    }
    for s in &mut y.steps {
        if let Some(p) = s.done.area.as_mut() {
            *p = [p[0] + o[0], p[1] + o[1]];
        }
    }
    y
}

/// The ground a lesson works on, from above: every map point it uses.
fn footprint(x: &Lesson) -> Option<([f64; 2], [f64; 2])> {
    let mut y = x.clone();
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for v in requests_mut(&mut y) {
        // the views look at the work from aside: they are not ground the lesson takes
        let mut v = v.clone();
        if let Some(m) = v.as_object_mut() {
            m.remove("cam");
        }
        each_point(&mut v, &mut |a: &mut Vec<Value>| {
            for i in 0..2 {
                let c = a[i].as_f64().unwrap_or(0.0);
                lo[i] = lo[i].min(c);
                hi[i] = hi[i].max(c);
            }
        });
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// Where a lesson goes on a map that has work of earlier lessons on it: the nearest place to the middle,
/// on whole 256 units, where all it uses fits on the ground clear of blocks and things already there.
/// None when the map has no such room.
fn free_spot(world: &World, x: &Lesson) -> Option<[f64; 2]> {
    const PAD: f64 = 256.0;
    // what a new map brings by itself, near its middle, and is no work of anyone's
    const MAP_OWN: &[&str] = &["info_player_start", "light_environment", "env_sun", "env_fog_controller", "shadow_control"];
    let (flo, fhi) = footprint(x)?;
    let ed = world.get_resource::<crate::editor::Editor>()?;
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let mut ground: Option<([f64; 2], [f64; 2])> = None;
    let mut taken: Vec<([f64; 2], [f64; 2])> = Vec::new();
    for (id, info) in &b.info {
        let (lo, hi) = ([info.geo.lo[0], info.geo.lo[1]], [info.geo.hi[0], info.geo.hi[1]]);
        if ed.doc.solid(*id).is_some_and(crate::brushedit::has_disp) {
            ground = Some(ground.map_or((lo, hi), |(a, c)| ([a[0].min(lo[0]), a[1].min(lo[1])], [c[0].max(hi[0]), c[1].max(hi[1])])));
        } else if hi[0] - lo[0] < 3000.0 && hi[1] - lo[1] < 3000.0 {
            // the sky shell round the map is no work: it stands round everything
            taken.push((lo, hi));
        }
    }
    for (_, e) in ed.doc.points() {
        if MAP_OWN.iter().any(|c| e.get("classname").is_some_and(|k| k == *c)) {
            continue;
        }
        if let Some(o) = e.vec3("origin") {
            let (x, y) = (o[0] as f64, o[1] as f64);
            taken.push(([x - 64.0, y - 64.0], [x + 64.0, y + 64.0]));
        }
    }
    let (glo, ghi) = ground.unwrap_or(([-2048.0; 2], [2048.0; 2]));
    let n = ((ghi[0] - glo[0]).max(ghi[1] - glo[1]) / 256.0).ceil() as i32;
    let mut spots: Vec<[f64; 2]> = (-n..=n).flat_map(|i| (-n..=n).map(move |j| [i as f64 * 256.0, j as f64 * 256.0])).collect();
    spots.sort_by(|a, c| a[0].hypot(a[1]).total_cmp(&c[0].hypot(c[1])));
    spots.into_iter().find(|o| {
        let (lo, hi) = ([flo[0] + o[0] - PAD, flo[1] + o[1] - PAD], [fhi[0] + o[0] + PAD, fhi[1] + o[1] + PAD]);
        lo[0] >= glo[0] && lo[1] >= glo[1] && hi[0] <= ghi[0] && hi[1] <= ghi[1] && !taken.iter().any(|(a, c)| a[0] < hi[0] && lo[0] < c[0] && a[1] < hi[1] && lo[1] < c[1])
    })
}

/// Where each lesson stopped, kept in the settings: the step and the map it runs on.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub step: usize,
    pub map: Option<PathBuf>,
    pub finished: bool,
    /// The lesson's own things are on `map` already.
    #[serde(default)]
    pub ready: bool,
    /// Where on `map` the lesson works: moved off the middle when earlier lessons' work is there.
    #[serde(default)]
    pub at: [f64; 2],
}

/// What the view and the things were like when the step began: `turn`, `fly` and `moved` count from it.
struct Snap {
    at: (usize, usize),
    pos: Vec3,
    ang: [f32; 2],
    turned: f32,
    flown: f32,
    origins: std::collections::HashMap<u64, [f64; 3]>,
    /// For `hole`: the probes round the picture's rings and which of them were inside a block, taken the
    /// first time the step is judged (its picture is drawn by then).
    solid0: Option<(Vec<[f64; 3]>, Vec<bool>)>,
    /// For `side_mat`: the walls' materials when the step began.
    mats0: Option<std::collections::HashMap<String, Vec<String>>>,
    /// For `prefab_saved`: how many prefabs there were.
    prefabs0: usize,
    /// For `block`: the blocks there were.
    solids0: std::collections::HashSet<u64>,
}

/// The middle of a block, from the points of its planes (seen from above).
fn solid_mid(world: &World, id: u64) -> Option<[f64; 2]> {
    let ed = world.get_resource::<crate::editor::Editor>()?;
    let text = ed.doc.solid(id)?;
    let pts: Vec<[f64; 3]> = text.lines().filter(|l| l.trim_start().starts_with("\"plane\"")).filter_map(|l| crate::brush::parse_plane(l.trim_start().trim_start_matches("\"plane\"")).map(|x| x.1)).flatten().collect();
    let (lo, hi) = pts.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
    (!pts.is_empty()).then(|| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
}

fn solid_ids(world: &World) -> std::collections::HashSet<u64> {
    world.get_resource::<crate::editor::Editor>().map_or_else(Default::default, |ed| ed.doc.solids().map(|(id, _)| id).collect())
}

/// The view camera: where it is (Source) and its pitch and yaw in degrees.
fn view_cam(world: &mut World) -> Option<(Vec3, [f32; 2], Vec3)> {
    let mut q = world.query_filtered::<&Transform, (With<crate::MainCam>, Without<crate::actions::ShotCam>)>();
    let tf = *q.iter(world).next()?;
    let v = crate::actions::camera_json(&tf, world.resource::<crate::CamCtl>());
    let ang = v.get("ang").and_then(|a| serde_json::from_value::<[f32; 2]>(a.clone()).ok())?;
    let p = tf.translation;
    let f = tf.forward().as_vec3();
    Some((Vec3::new(p.x, -p.z, p.y), ang, Vec3::new(f.x, -f.z, f.y)))
}

fn origins(world: &World) -> std::collections::HashMap<u64, [f64; 3]> {
    world.get_resource::<crate::editor::Editor>().map_or_else(Default::default, |ed| ed.doc.points().filter_map(|(id, e)| e.vec3("origin").map(|o| (id, [o[0] as f64, o[1] as f64, o[2] as f64]))).collect())
}

fn model_has(e: &crate::doc::Ent, pat: &str) -> bool {
    e.get("model").is_some_and(|x| {
        let x = x.to_lowercase();
        pat.split('|').any(|w| x.contains(&w.to_lowercase()))
    })
}

#[derive(Resource, Default)]
pub struct Lessons {
    pub list: Vec<Lesson>,
    /// The lesson and step last written to the settings: «Пропустить» and «Назад» move the step outside
    /// the frame system, which saves when this falls behind.
    pub saved: Option<(usize, usize)>,
    /// Problems reading lesson files, shown in the picker.
    pub errors: Vec<String>,
    pub picker: bool,
    pub run: Option<Run>,
    /// A lesson waiting for its map to open.
    pub pending: Option<String>,
    /// «Назад» on a map opened again, where undo has nothing of the lesson: a fresh map is on its way, built
    /// up to this step from the lesson's own «Показать»; the map being left is not the one to wait for.
    rebuild: Option<(usize, Option<std::path::PathBuf>)>,
    /// «Показать» of the earlier steps still to run on a rebuilt map, one step at a time (a ground stroke
    /// takes frames of its own).
    replay: Vec<Vec<Value>>,
    /// The picker was opened from «С чего начать» on an empty map: the lesson runs on that map.
    pub here: bool,
    /// «Показать» was pressed: the step's requests, resolved against the map before they run.
    show_req: Option<Vec<Value>>,
    /// A ground stroke being shown: the request, when its phase began, the phase, how long its input runs (s).
    stroke: Option<(Value, std::time::Instant, u8, f32)>,
    /// A step being shown by hand: the moves still to make, when the last one began and how long it runs (s),
    /// how long the current one has waited for its button to come on screen.
    hand: Option<(Vec<Value>, std::time::Instant, f32)>,
    /// Ground heights per patch when the current step began: `rise` and `dig` count from these, since a new
    /// map's ground need not lie on the brush faces.
    ground0: Option<((usize, usize), Vec<Vec<f64>>, Vec<Vec<f64>>)>,
    /// Since the step began: most the ground rose, sank, and most a blend alpha moved (shown to checks).
    moved: [f64; 3],
    /// For `hole`, shown to checks: probes round the rings, how many were in a block, how many are open now.
    probes: [usize; 3],
    /// The step the work mode was last switched for: once per step, so a user who leaves the mode keeps it.
    mode_for: Option<(usize, usize)>,
    snap: Option<Snap>,
    /// The lesson just finished: its end card is up.
    pub ended: Option<usize>,
    /// The lesson offered for the tool in hand, and that tool's row.
    offer: Option<(usize, String)>,
    /// The map open now: a lesson picked up again on it goes on without opening it anew.
    open_map: Option<PathBuf>,
    /// The map that was open when a lesson asked for its own: the lesson waits until it is gone, so it never
    /// starts on that map while the question about saving it is still up. The flag: that question was seen.
    leave: Option<(Option<PathBuf>, bool)>,
    /// The step's picture on screen, the free part of the view and the whole window, when the picture does not
    /// fit the free part: the camera is moved once per step so it does (`fit_picture`).
    fit_req: Option<(egui::Rect, egui::Rect, egui::Rect)>,
    /// The step whose picture was fitted or found in view already.
    fitted: Option<(usize, usize)>,
    /// The step on the card and since when: its own camera (a part's `begin`) comes in first.
    shown_since: Option<((usize, usize), std::time::Instant)>,
    /// The mouse was pressed over the view since the step came up: the person has begun, the view stays put.
    begun: bool,
    /// Undo depth of the map when each step of the running lesson began: a step whose work was undone is
    /// found by it, and «Назад» and «Начать шаг заново» undo back to it.
    depth: Vec<Option<usize>>,
    /// «Назад» or «Начать шаг заново» pressed on the card: handled where the map can be changed.
    go: Option<Go>,
    /// The picture of the step in the view, in map points.
    pub ghost: Vec<Ghost>,
    /// The part of the running lesson whose `begin` ran last: (lesson, the step that opens the part).
    framed: Option<(usize, usize)>,
    /// Records of the lessons the course had before were read into the ones that took them in.
    migrated: bool,
    /// The map on its way is the lesson's own practice map: its tab closes with the lesson. With the map that was
    /// open when it was asked for, which is not the one.
    mark: Option<Option<PathBuf>>,
    /// The lessons as their files have them; `list` holds the running one moved to its place on the map.
    base: Vec<Lesson>,
    /// Where on the map the running lesson works (`Progress::at`).
    pub origin: [f64; 2],
    /// The lesson on its way goes on the learning map that is open, at a free place of it.
    chain: bool,
    /// «Начать на чистой карте» is ticked in the picker: the next lesson gets a fresh map all the same.
    clean: bool,
}

/// The part a step belongs to: (its number from 1, how many parts, its name, the step that opens it). None
/// for a lesson that is not cut into parts.
pub fn chapter_of(lesson: &Lesson, si: usize) -> Option<(usize, usize, &str, usize)> {
    let starts: Vec<usize> = lesson.steps.iter().enumerate().filter(|(_, s)| s.chapter.is_some()).map(|(i, _)| i).collect();
    let k = starts.iter().rposition(|&i| i <= si)?;
    let at = starts[k];
    Some((k + 1, starts.len(), lesson.steps[at].chapter.as_deref().unwrap_or(""), at))
}

/// Where a step is inside its part: «шаг 2 из 4» of that part, counting only the steps this build has tools for.
fn place_in_chapter(lesson: &Lesson, si: usize) -> (usize, usize) {
    let Some((_, _, _, at)) = chapter_of(lesson, si) else { return place_of(lesson, si) };
    let end = lesson.steps.iter().enumerate().skip(at + 1).find(|(_, s)| s.chapter.is_some()).map_or(lesson.steps.len(), |(i, _)| i);
    let part = &lesson.steps[at..end];
    let si = si.min(end.saturating_sub(1));
    (part.iter().take(si - at).filter(|s| s.available()).count() + 1, part.iter().filter(|s| s.available()).count())
}

/// A lesson that took in earlier ones counts as finished when every one of them was: someone who went through
/// the old short lessons is not sent through the same steps again. A lesson with a record of its own keeps it.
pub fn migrate(list: &[Lesson], s: &mut crate::settings::Settings) -> bool {
    let done: Vec<String> = list
        .iter()
        .filter(|x| !x.replaces.is_empty() && !s.lessons.contains_key(&x.id))
        .filter(|x| x.replaces.iter().all(|old| s.lessons.get(old).is_some_and(|p| p.finished)))
        .map(|x| x.id.clone())
        .collect();
    for id in &done {
        s.lessons.insert(id.clone(), Progress { step: 0, map: None, finished: true, ready: false, at: [0.0, 0.0] });
    }
    !done.is_empty()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Go {
    Back,
    Again,
}

/// A part of a step's picture: a line (with an arrow head at its end when `arrow`), a filled outline, or a
/// ring around a point.
#[derive(Clone, Debug)]
pub struct Ghost {
    pub pts: Vec<[f64; 3]>,
    pub kind: GhostKind,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum GhostKind {
    Line,
    Arrow,
    Fill,
    Ring,
    /// An arrow across the middle of the view, for a move of the view itself: `pts[0]` is the direction on
    /// screen (x right, y down).
    Swipe,
}

/// Per patch: vertex heights and blend alphas.
fn ground_now(world: &World) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    world.get_resource::<crate::terrain::Terrain>().map_or_else(Default::default, |t| t.patches.iter().map(|p| (p.pos.iter().map(|q| q[2]).collect(), p.alpha.clone())).unzip())
}

impl Lessons {
    /// A lesson is on screen or about to start.
    pub fn active(&self) -> bool {
        self.run.is_some() || self.pending.is_some() || self.picker || self.ended.is_some()
    }

    /// The marks the running step points at.
    pub fn pointing(&self) -> &[String] {
        self.run.as_ref().and_then(|r| self.list.get(r.lesson)?.steps.get(r.step)).map_or(&[], |s| &s.point)
    }
}

pub struct Run {
    pub lesson: usize,
    pub step: usize,
    /// The step's condition held last frame; it moves on when it holds again after a short pause.
    pub held: Option<std::time::Instant>,
    /// The editor's last message when the step began: a newer refusal is shown on the card as the reason.
    pub said: Option<Option<String>>,
    /// What the step asks for is there, but not where it belongs (hanging above the ground).
    pub wrong: Option<&'static str>,
    /// «Понятно» was pressed on a step that only tells something.
    pub ack: bool,
    /// One plain line about why the lesson moved back, kept until the step is done.
    pub note: Option<&'static str>,
    /// Something else than the step asks for was done since it began: what, by its history label.
    pub stray: Option<String>,
    /// Come to by «Назад»: the step waits until its condition has been off once, so a tool still in hand
    /// does not carry the lesson straight forward again.
    pub stay: bool,
}

pub fn load() -> Lessons {
    let mut l = Lessons::default();
    let mut texts: Vec<(String, String)> = BUILT_IN.iter().map(|t| ("встроенный".to_string(), t.to_string())).collect();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("lessons"))) {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "json") {
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        texts.push((p.display().to_string(), t));
                    }
                }
            }
        }
    }
    for (from, t) in texts {
        match serde_json::from_str::<Lesson>(&t) {
            Ok(x) => {
                // a file next to the program replaces the built-in lesson of the same id
                l.list.retain(|y| y.id != x.id);
                l.list.push(x);
            }
            Err(e) => l.errors.push(format!("{from}: {e}")),
        }
    }
    l.base = l.list.clone();
    l
}

/// Undo depth the running step began at.
fn step_began(world: &World) -> usize {
    let l = world.resource::<Lessons>();
    l.run.as_ref().and_then(|r| l.depth.get(r.step).copied().flatten()).unwrap_or_else(|| undo_depth(world))
}

/// Whether the step's condition holds now.
fn holds(world: &mut World, d: &Done) -> bool {
    let n = d.n.max(1);
    // what the map was like when the step began, taken before any condition below can stop early
    if d.hole && world.resource::<Lessons>().snap.as_ref().is_some_and(|s| s.solid0.is_none()) {
        let probes = hole_probes(&world.resource::<Lessons>().ghost);
        let fixed = fixed_solids(world);
        let was: Vec<bool> = probes.iter().map(|p| inside_any(&fixed, *p)).collect();
        if let Some(s) = world.resource_mut::<Lessons>().snap.as_mut() {
            s.solid0 = Some((probes, was));
        }
    }
    if d.side_mat.is_some() && world.resource::<Lessons>().snap.as_ref().is_some_and(|s| s.mats0.is_none()) {
        let now = wall_mats(world);
        if let Some(s) = world.resource_mut::<Lessons>().snap.as_mut() {
            s.mats0 = Some(now);
        }
    }
    if let Some(g) = &d.group {
        let u = world.resource::<UiState>();
        // a work mode lays its group out on the strip itself
        let m = crate::modes::current(world);
        let in_mode = m != crate::modes::Mode::All && m.def().groups.iter().any(|x| x.code() == g.as_str());
        if !in_mode && u.tg.shown().map(|x| x.code()) != Some(g.as_str()) {
            return false;
        }
    }
    if let Some(r) = &d.row {
        if world.resource::<UiState>().tg.held_row() != Some(r.as_str()) {
            return false;
        }
    }
    if let Some(b) = &d.brush {
        let u = world.resource::<UiState>();
        if !matches!(u.tool, crate::ui::Tool::Terrain) || u.terrain.brush.code() != b.as_str() {
            return false;
        }
    }
    if let Some(m) = &d.mark {
        if !world.resource::<UiState>().extra.rects.iter().any(|(k, _, _)| k == m || (m.contains('*') && label_is(k, m))) {
            return false;
        }
    }
    if let Some(m) = &d.gone {
        if world.resource::<UiState>().extra.rects.iter().any(|(k, _, _)| k == m) {
            return false;
        }
    }
    if let Some(lab) = &d.label {
        let since = if d.fresh { step_began(world) } else { 0 };
        let c = world.get_resource::<crate::editor::History>().map_or(0, |h| h.undo.iter().skip(since).filter(|g| label_is(&g.label, lab)).count());
        if c < n {
            return false;
        }
    }
    if d.painted {
        let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return false };
        let Some((_, _, a0)) = &world.resource::<Lessons>().ground0 else { return false };
        // a stroke that really blended: some vertex moved at least a quarter of the way between the two textures
        let moved = a0.len() == t.patches.len() && t.patches.iter().zip(a0).any(|(p, a0)| p.alpha.iter().zip(a0).any(|(a, b)| (a - b).abs() >= 64.0));
        if !moved {
            return false;
        }
    }
    if d.rise.is_some() || d.dig.is_some() {
        let Some(t) = world.get_resource::<crate::terrain::Terrain>() else { return false };
        let l = world.resource::<Lessons>();
        let Some((_, z0, _)) = &l.ground0 else { return false };
        let (mut up, mut down) = (0.0f64, 0.0f64);
        // a patch count that changed means new ground: nothing to compare with yet
        if z0.len() == t.patches.len() {
            for (p, z0) in t.patches.iter().zip(z0) {
                for (q, z0) in p.pos.iter().zip(z0) {
                    up = up.max(q[2] - z0);
                    down = down.max(z0 - q[2]);
                }
            }
        }
        if d.rise.is_some_and(|r| up < r) || d.dig.is_some_and(|r| down < r) {
            return false;
        }
    }
    if d.house.is_some() || d.opening.is_some() {
        let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
        let parts = info.ok().and_then(|v| v.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
        if let Some(k) = &d.house {
            let ghost = &world.resource::<Lessons>().ghost;
            let c = parts
                .iter()
                .filter(|p| p.get("kind").and_then(|x| x.as_str()) == Some(k.as_str()))
                .filter(|p| !d.ground || part_ok(world, p, &parts))
                .filter(|p| !d.to_door || stair_to_door(p, &parts))
                .filter(|p| !d.in_ghost || part_at(p).is_some_and(|q| in_picture(ghost, q)))
                .count();
            if c < n {
                return false;
            }
        }
        if let Some(k) = &d.opening {
            let ghost = &world.resource::<Lessons>().ghost;
            let placed = d.in_ghost && openings_of(&parts, k).iter().all(|(c, _)| !in_picture(ghost, *c));
            if placed {
                return false;
            }
            let c: usize = parts
                .iter()
                .filter(|p| p.get("kind").and_then(|x| x.as_str()) == Some("wall"))
                .filter(|p| !d.ground || part_ok(world, p, &parts))
                .map(|p| p.get("ops").and_then(|o| o.as_array()).map_or(0, |o| o.iter().filter(|o| o.get("kind").and_then(|x| x.as_str()) == Some(k.as_str())).count()))
                .sum();
            if c < n {
                return false;
            }
        }
    }
    if d.model.is_some() || d.class.is_some() || d.moved.is_some() {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        let hits: Vec<[f64; 3]> = ed
            .doc
            .points()
            .filter(|(_, e)| d.class.as_ref().is_none_or(|c| e.class().eq_ignore_ascii_case(c)))
            .filter(|(_, e)| d.model.as_ref().is_none_or(|m| model_has(e, m)))
            .filter_map(|(id, e)| e.vec3("origin").map(|o| (id, [o[0] as f64, o[1] as f64, o[2] as f64])))
            .collect::<Vec<_>>()
            .into_iter()
            .filter(|(id, _)| !d.fresh || world.resource::<Lessons>().snap.as_ref().is_some_and(|s| !s.origins.contains_key(id)))
            .filter(|(id, o)| {
                // `moved`: only what went at least that far from where the step found it counts
                d.moved.is_none_or(|far| world.resource::<Lessons>().snap.as_ref().and_then(|s| s.origins.get(id)).is_some_and(|o0| (o[0] - o0[0]).hypot(o[1] - o0[1]).hypot(o[2] - o0[2]) >= far))
            })
            .map(|(_, o)| o)
            .collect();
        // a model's origin is at or a little under its foot: well above the ground it is hanging
        let ghost = &world.resource::<Lessons>().ghost;
        let c = hits.iter().filter(|o| !d.ground || rests(world, o[2], &[[o[0], o[1]]])).filter(|o| !d.in_ghost || in_picture(ghost, [o[0], o[1]])).count();
        if c < n {
            return false;
        }
    }
    if d.turn.is_some() || d.fly.is_some() {
        let Some(s) = world.resource::<Lessons>().snap.as_ref() else { return false };
        if d.turn.is_some_and(|t| s.turned < t) || d.fly.is_some_and(|f| s.flown < f) {
            return false;
        }
    }
    if let Some(m) = &d.picked {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        let sel = &world.resource::<crate::editor::Selection>().ids;
        if !ed.doc.points().any(|(id, e)| sel.contains(&id) && model_has(e, m)) {
            return false;
        }
    }
    if let Some(m) = &d.near {
        let within = d.within.unwrap_or(600.0) as f64;
        let Some((cam, _, _)) = view_cam(world) else { return false };
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        let close = ed.doc.points().filter(|(_, e)| model_has(e, m)).filter_map(|(_, e)| e.vec3("origin")).any(|o| (cam.x as f64 - o[0] as f64).hypot(cam.y as f64 - o[1] as f64).hypot(cam.z as f64 - o[2] as f64) <= within);
        if !close {
            return false;
        }
    }
    if let Some(m) = &d.mode {
        if crate::modes::current(world).def().code != m.as_str() {
            return false;
        }
    }
    if let Some(f) = d.faces {
        if crate::faces::info(world).get("selected").and_then(|x| x.as_u64()).unwrap_or(0) < f {
            return false;
        }
    }
    if d.ack && !world.resource::<Lessons>().run.as_ref().is_some_and(|r| r.ack) {
        return false;
    }
    if d.hole {
        let Some((probes, was)) = world.resource::<Lessons>().snap.as_ref().and_then(|s| s.solid0.clone()) else { return false };
        let fixed = fixed_solids(world);
        let opened = probes.iter().zip(&was).filter(|(p, w)| **w && !inside_any(&fixed, **p)).count();
        world.resource_mut::<Lessons>().probes = [probes.len(), was.iter().filter(|w| **w).count(), opened];
        if opened == 0 {
            return false;
        }
    }
    if let Some(k) = &d.roof_hole {
        let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
        let parts = info.ok().and_then(|v| v.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
        let ghost = world.resource::<Lessons>().ghost.clone();
        let c = parts
            .iter()
            .filter(|p| p.get("kind").and_then(|x| x.as_str()) == Some("roof"))
            .flat_map(|p| p.get("holes").and_then(|h| h.as_array()).cloned().unwrap_or_default())
            .filter(|h| h.get("kind").and_then(|x| x.as_str()) == Some(k.as_str()))
            .filter(|h| !d.in_ghost || v2(h.get("placed").and_then(|p| p.get("c"))).is_some_and(|c| in_picture(&ghost, c)))
            .count();
        if c < n {
            return false;
        }
    }
    if let Some(side) = &d.side_mat {
        let now = wall_mats(world);
        let Some(m0) = world.resource::<Lessons>().snap.as_ref().and_then(|s| s.mats0.clone()) else { return false };
        let i = if side == "in" { 1 } else { 0 };
        let changed = now.iter().any(|(k, m)| m0.get(k).is_some_and(|o| o.len() == m.len() && m.len() > i && o[i] != m[i] && (0..m.len()).filter(|j| *j != i).all(|j| o[j] == m[j])));
        if !changed {
            return false;
        }
    }
    if let Some(part) = &d.road_mat {
        let ok = world.get_resource::<crate::shape::ShapeDraw>().is_some_and(|s| s.sel.as_ref().is_some_and(|(_, spec, _)| spec.what.code() == "road" && spec.mats.contains_key(part.as_str())));
        if !ok {
            return false;
        }
    }
    if d.prefab_saved {
        let n0 = world.resource::<Lessons>().snap.as_ref().map_or(usize::MAX, |s| s.prefabs0);
        if crate::prefab::items().len() <= n0 {
            return false;
        }
    }
    if let Some(want) = d.block {
        let Some(old) = world.resource::<Lessons>().snap.as_ref().map(|s| s.solids0.clone()) else { return false };
        let ghost = world.resource::<Lessons>().ghost.clone();
        let c = solid_ids(world).into_iter().filter(|id| !old.contains(id)).filter(|id| !d.in_ghost || solid_mid(world, *id).is_some_and(|m| in_picture(&ghost, m))).count();
        if c < want {
            return false;
        }
    }
    if d.selected.is_some_and(|k| world.resource::<crate::editor::Selection>().ids.len() < k) {
        return false;
    }
    if d.prefab_held && !matches!(world.resource::<UiState>().tool, crate::ui::Tool::Prefab(_)) {
        return false;
    }
    if d.ground_picked && !world.get_resource::<crate::groundsel::GroundSel>().is_some_and(|g| !g.ids.is_empty()) {
        return false;
    }
    if let Some(id) = &d.bound {
        if !world.resource::<crate::settings::Settings>().keys.0.contains_key(id.as_str()) {
            return false;
        }
    }
    if d.drawing_areas && !world.get_resource::<crate::cordon::CordonUi>().is_some_and(|u| u.edit) {
        return false;
    }
    if let Some([x, y]) = d.area {
        let holds = world.get_resource::<crate::cordon::CordonUi>().is_some_and(|u| {
            u.c.list.iter().flat_map(|c| &c.boxes).any(|b| (b.lo[0] as f64) < x && x < b.hi[0] as f64 && (b.lo[1] as f64) < y && y < b.hi[1] as f64)
        });
        if !holds {
            return false;
        }
    }
    if let Some(id) = &d.unbound {
        if world.resource::<crate::settings::Settings>().keys.0.contains_key(id.as_str()) {
            return false;
        }
    }
    if let Some(w) = &d.weather {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        if crate::world::weather_now(ed) != Some(w.as_str()) {
            return false;
        }
    }
    if let Some(s) = d.saved {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        if ed.needs_save() == s {
            return false;
        }
    }
    if d.built == Some(true) {
        let ok = world.get_resource::<crate::buildjob::BuildUi>().and_then(|b| b.job.as_ref().map(|j| j.state.lock().is_ok_and(|s| s.exit == Some(0) && s.error.is_none()))).unwrap_or(false);
        if !ok {
            return false;
        }
    }
    true
}

fn stroke_pts(v: &Value) -> Vec<[f64; 2]> {
    v.get("pts").and_then(|p| p.as_array()).map(|a| a.iter().filter_map(|q| v2(Some(q))).collect()).unwrap_or_default()
}

/// «Показать» for a ground brush, which has no one-call request: the view turns to the place, then the
/// strokes are played as mouse input, so the brush does exactly what a hand would.
/// `{"cmd":"stroke","brush":"ramp","pts":[[x,y],…],"taps":true,"stamp":"ditch","apply":true}`:
/// `taps` clicks each point (ramp, stamp, path), otherwise one drag through them; `apply` lays the path.
fn begin_stroke(world: &mut World, v: Value) {
    let pts = stroke_pts(&v);
    if pts.is_empty() {
        return;
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &pts {
        lo = [lo[0].min(p[0]), lo[1].min(p[1])];
        hi = [hi[0].max(p[0]), hi[1].max(p[1])];
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let r = ((hi[0] - lo[0]).hypot(hi[1] - lo[1]) / 2.0).max(320.0);
    let gz = ground_at(world, c[0], c[1]).unwrap_or(0.0);
    let water = v.get("water").and_then(|t| t.as_bool()).unwrap_or(false);
    let mut a = world.resource_mut::<Actions>();
    if !water {
        a.push(Action::Tool { name: "terrain".into(), model: None, kind: None, sound: None });
    }
    // from the south, looking down at 55°: every point well inside the view and clear of the side panels
    a.push(Action::Camera { pos: Some([c[0] as f32, (c[1] - r * 1.15) as f32, (gz + r * 1.65) as f32]), ang: Some([55.0, 90.0]) });
    world.resource_mut::<Lessons>().stroke = Some((v, std::time::Instant::now(), 0, 0.0));
}

fn other_layer(world: &World, pts: &[[f64; 2]]) -> Option<String> {
    let t = world.get_resource::<crate::terrain::Terrain>()?;
    let pal = world.get_resource::<crate::paint::Palette>()?;
    let n = pts.len().max(1) as f64;
    let c = [pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n];
    let p = t.patches.iter().find(|p| p.lo[0] <= c[0] && c[0] <= p.hi[0] && p.lo[1] <= c[1] && c[1] <= p.hi[1])?;
    let pair = crate::paint::pair_of(&pal.pairs, &p.material)?;
    let mean = p.alpha.iter().sum::<f64>() / p.alpha.len().max(1) as f64;
    // the texture the paint would move the blend furthest toward, by the paint's own plan
    let gap = |s: &str| match crate::paint::plan(&pal.pairs, &p.material, &p.alpha, s, &[]) {
        crate::paint::Plan::Alpha(to) => (to - mean).abs(),
        _ => -1.0,
    };
    Some(if gap(&pair.a) >= gap(&pair.b) { pair.a.clone() } else { pair.b.clone() })
}

fn drive_stroke(world: &mut World) {
    let Some((v, at, phase, dur)) = world.resource::<Lessons>().stroke.clone() else { return };
    let el = at.elapsed().as_secs_f32();
    if phase == 0 && el > 0.4 {
        if v.get("water").and_then(|t| t.as_bool()).unwrap_or(false) {
            let mut w = world.resource_mut::<crate::water::WaterDraw>();
            w.armed = true;
            w.start = None;
        }
        let brush = v.get("brush").and_then(|b| b.as_str()).and_then(crate::sculpt::Brush::from_code);
        let stamp = v.get("stamp").and_then(|b| b.as_str()).and_then(|s| crate::shapes::Stamp::ALL.into_iter().find(|x| x.code() == s));
        if let (Some(b), Some(mut u)) = (brush, world.get_resource_mut::<UiState>()) {
            u.terrain.brush = b;
        }
        // `"swatch": "other"`: the texture of the ground's pair that shows less under the stroke, so the paint is seen
        let want_other = v.get("swatch").and_then(|s| s.as_str()) == Some("other");
        if want_other {
            crate::paint::build(world);
        }
        let other = want_other.then(|| other_layer(world, &stroke_pts(&v))).flatten();
        // the palette is read once «Красить» is open: give it a moment before painting without a colour
        if want_other && other.is_none() && el < 3.0 {
            return;
        }
        if let Some(mut u) = world.get_resource_mut::<UiState>() {
            if let Some(o) = other {
                u.terrain.swatch = Some(o);
            }
            if let Some(b) = brush {
                u.terrain.brush = b;
            }
            if let Some(s) = stamp {
                u.terrain.stamp = s;
            }
            // `swatch`: the palette tile by its place, as the card points at it
            if let Some(i) = v.get("swatch").and_then(|s| s.as_u64()) {
                u.terrain.swatch = u.terrain.swatches.get(i as usize).map(|s| s.0.clone());
            }
            u.terrain.ramp_a = None;
            u.terrain.path_pts.clear();
        }
        let ground: Vec<[f64; 3]> = stroke_pts(&v).into_iter().map(|p| [p[0], p[1], ground_at(world, p[0], p[1]).unwrap_or(0.0)]).collect();
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
        let screen: Option<Vec<[f32; 2]>> = q.single(world).ok().and_then(|(cam, gt)| ground.iter().map(|p| cam.world_to_viewport(gt, Vec3::from_array(crate::scene::to_bevy(*p))).ok().map(|s| [s.x, s.y])).collect());
        let Some(screen) = screen else {
            crate::wlog!("урок: место мазка не видно");
            world.resource_mut::<Lessons>().stroke = None;
            return;
        };
        use crate::input::Step;
        let mut steps = Vec::new();
        let mut ms = 0u32;
        if v.get("taps").and_then(|t| t.as_bool()).unwrap_or(false) {
            for s in &screen {
                steps.extend([Step::Move(*s), Step::Sleep(150), Step::Click("left".into()), Step::Sleep(300)]);
                ms += 450;
            }
        } else {
            // `hold`: ms the button stays down at each point; raise and lower work by time, a quick pass barely moves the ground
            let hold = v.get("hold").and_then(|h| h.as_u64()).unwrap_or(0) as u32;
            steps.extend([Step::Move(screen[0]), Step::Sleep(150), Step::Press("left".into()), Step::Sleep(hold)]);
            ms += hold;
            for s in &screen[1..] {
                steps.extend([Step::Drag { to: *s, frames: 0, ms: 350 }, Step::Sleep(hold)]);
                ms += 350 + hold;
            }
            steps.extend([Step::Sleep(150), Step::Release("left".into())]);
            ms += 300;
        }
        world.resource_mut::<Actions>().push(Action::Input { steps });
        world.resource_mut::<Lessons>().stroke = Some((v, std::time::Instant::now(), 1, ms as f32 / 1000.0 + 0.5));
    } else if phase == 1 && el > dur {
        if v.get("apply").and_then(|t| t.as_bool()).unwrap_or(false) {
            if let Some(mut u) = world.get_resource_mut::<UiState>() {
                u.terrain.path_apply = true;
            }
        }
        world.resource_mut::<Lessons>().stroke = None;
    }
}

/// Where map points are in the window for «Показать» to click them. A click that lands on a card or panel does
/// nothing on the map, and on a large interface the light switch, the keys panel or a tool card can sit right
/// over the point: then the view camera first steps back, aside or up (same angles) until every point is open.
fn open_screen(world: &mut World, pts: &[[f64; 3]]) -> Option<Vec<[f32; 2]>> {
    let (zoom, view) = {
        let u = world.resource::<UiState>();
        (u.zoom.max(0.1), u.view_rect)
    };
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    let (cam, gt) = q.single(world).ok().map(|(c, g)| (c.clone(), *g))?;
    let mut cq = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
    let ctx = cq.iter_mut(world).next().map(|mut c| c.get_mut().clone());
    let at = |g: &GlobalTransform| -> Option<Vec<[f32; 2]>> {
        pts.iter().map(|p| cam.world_to_viewport(g, Vec3::from_array(crate::scene::to_bevy(*p))).ok().map(|s| [s.x, s.y])).collect()
    };
    let open = |s: &[f32; 2]| {
        // the click jiggles a point aside, and a ring is wider than its centre
        [[0.0, 0.0], [14.0, 0.0], [-14.0, 0.0], [0.0, 14.0], [0.0, -14.0]].iter().all(|d: &[f32; 2]| {
            let p = egui::pos2(s[0] + d[0], s[1] + d[1]);
            view.is_none_or(|v| v.shrink(4.0).contains(p))
                && !ctx.as_ref().is_some_and(|c| c.layer_id_at(egui::pos2(p.x / zoom, p.y / zoom)).is_some_and(|l| l.order != egui::Order::Background))
        })
    };
    let here = at(&gt)?;
    if here.iter().all(open) {
        return Some(here);
    }
    let t = gt.compute_transform();
    let (fwd, side) = (t.forward().as_vec3(), t.right().as_vec3());
    let mut tries: Vec<Vec3> = Vec::new();
    for up in [0.0, 200.0, 450.0] {
        for back in [0.0, 200.0, 450.0, 800.0] {
            for aside in [0.0, 150.0, -150.0, 300.0, -300.0, 500.0, -500.0] {
                tries.push(-fwd * back + side * aside + Vec3::Y * up);
            }
        }
    }
    tries.sort_by(|a, b| a.length().total_cmp(&b.length()));
    for d in tries {
        let g = GlobalTransform::from(t.with_translation(t.translation + d));
        if let Some(s) = at(&g).filter(|s| s.iter().all(open)) {
            let pos = crate::scene::to_source(t.translation + d);
            world.resource_mut::<Actions>().push(Action::Camera { pos: Some(pos), ang: None });
            return Some(s);
        }
    }
    crate::wlog!("урок: точку показа закрывают панели, показ идёт как есть");
    Some(here)
}

/// The top of whatever stands at a map point (a roof, a block), from straight above.
fn top_at(world: &World, x: f64, y: f64) -> Option<f64> {
    const TOP: f64 = 32768.0;
    let o = Vec3::from_array(crate::scene::to_bevy([x, y, TOP]).map(|c| c as f32));
    let d = Vec3::from_array(crate::scene::to_bevy([0.0, 0.0, -1.0]).map(|c| c as f32)).normalize_or_zero();
    crate::editor::cast(world, o, d, &std::collections::HashSet::new(), false).map(|h| TOP - h.t as f64)
}

/// A point of a hand request: `[x, y]` lies on the ground (on top of what stands there with `top`),
/// `[x, y, z]` counts from the ground when `ground`.
fn hand_pt(world: &World, p: &Value, on_ground: bool, top: bool) -> Option<[f64; 3]> {
    if let Some(q) = v3(Some(p)) {
        return Some(if on_ground { [q[0], q[1], q[2] + ground_at(world, q[0], q[1]).unwrap_or(0.0)] } else { q });
    }
    let z = |q: [f64; 2]| if top { top_at(world, q[0], q[1]).or_else(|| ground_at(world, q[0], q[1])) } else { ground_at(world, q[0], q[1]) };
    v2(Some(p)).map(|q| [q[0], q[1], z(q).unwrap_or(0.0) + 2.0])
}

/// «Показать» by hand, for a step no single request can do (a hole where the pointer is, a button on a card):
/// `{"cmd":"hand","ground":true,"cam":[[x,y,z],[pitch,yaw]],"do":[…]}` plays the step through the same input a
/// user gives. Moves: `{"row":"build.opening"}` takes a tool row, `{"mark":"build:op:door"}` clicks a button by
/// its mark, `{"tap":p}` clicks a map point, `{"rtap":p}` right-clicks it, `{"drag":[a,b]}`, `{"key":"Enter"}`,
/// `{"text":"…"}`, `{"wait":s}`. Points and the camera's place are taken as in a picture.
fn begin_hand(world: &mut World, v: Value) {
    let on_ground = v.get("ground").and_then(|g| g.as_bool()) == Some(true);
    let top = v.get("top").and_then(|g| g.as_bool()) == Some(true);
    let mut moves: Vec<Value> = v.get("do").and_then(|d| d.as_array()).cloned().unwrap_or_default();
    for m in moves.iter_mut() {
        for k in ["tap", "rtap"] {
            if let Some(p) = m.get(k).and_then(|p| hand_pt(world, p, on_ground, top)) {
                m[k] = serde_json::json!(p);
            }
        }
        if let Some([a, b]) = m.get("drag").and_then(|d| d.as_array()).filter(|d| d.len() == 2).map(|d| [d[0].clone(), d[1].clone()]) {
            if let (Some(a), Some(b)) = (hand_pt(world, &a, on_ground, top), hand_pt(world, &b, on_ground, top)) {
                m["drag"] = serde_json::json!([a, b]);
            }
        }
    }
    let mut wait = 0.1;
    if let Some(c) = v.get("cam").and_then(|c| c.as_array()).filter(|c| c.len() == 2) {
        if let (Some(p), Some(ang)) = (hand_pt(world, &c[0], on_ground, top), v2(Some(&c[1]))) {
            world.resource_mut::<Actions>().push(Action::Camera { pos: Some([p[0] as f32, p[1] as f32, p[2] as f32]), ang: Some([ang[0] as f32, ang[1] as f32]) });
            wait = 0.6;
        }
    }
    world.resource_mut::<Lessons>().hand = Some((moves, std::time::Instant::now(), wait));
}

fn drive_hand(world: &mut World) {
    use crate::input::Step;
    let Some((mut moves, at, wait)) = world.resource::<Lessons>().hand.clone() else { return };
    if at.elapsed().as_secs_f32() < wait {
        return;
    }
    if moves.is_empty() {
        world.resource_mut::<Lessons>().hand = None;
        return;
    }
    let mut m = moves.remove(0);
    let click = |s: [f32; 2], button: &str| {
        let up = |b: &str| if b == "left" { Step::Click(b.into()) } else { Step::Release(b.into()) };
        let mut v = vec![Step::Move(s), Step::Sleep(250), Step::Move([s[0] + 1.0, s[1]]), Step::Sleep(150)];
        if button != "left" {
            v.extend([Step::Press(button.into()), Step::Sleep(60)]);
        }
        v.push(up(button));
        v
    };
    let mut next = 0.3f32;
    let mut steps: Vec<Step> = Vec::new();
    if let Some(id) = m.get("row").and_then(|r| r.as_str()) {
        if let Some(d) = crate::ui::toolgroups::def(id) {
            let mut u = world.resource_mut::<UiState>();
            u.extra.cmds.push(d.cmd);
            u.tg.mode_req = d.mode;
        }
        next = 0.5;
    } else if let Some(name) = m.get("mark").and_then(|r| r.as_str()).map(str::to_string) {
        // `"mark": "mat:*"` takes the first button whose mark fits, past the ones under `not`
        let not: Vec<String> = m.get("not").and_then(|n| n.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let fits = |k: &str| if name.contains('*') { label_is(k, &name) && !not.iter().any(|x| label_is(k, x)) } else { k == name };
        let rects = &world.resource::<UiState>().extra.rects;
        // with `last`, the one drawn last: the bottom row of a list
        let first = name.contains('*') && m.get("last").and_then(|x| x.as_bool()) != Some(true);
        let found = if first { rects.iter().find(|(k, _, _)| fits(k)) } else { rects.iter().rev().find(|(k, _, _)| fits(k)) }.map(|(_, r, z)| (*r, *z));
        // marks are not clipped: a button below the fold of its scrolling panel (`in`) is wheeled up first
        let area = m.get("in").and_then(|a| a.as_str()).and_then(|a| rects.iter().rev().find(|(k, _, _)| k == a)).map(|(_, r, _)| *r);
        let scrolls = m.get("scrolls").and_then(|t| t.as_u64()).unwrap_or(0);
        let fold = match (found, area) {
            (Some((r, _)), Some(a)) if scrolls < 30 && (r.bottom() > a.bottom() + 1.0 || r.top() < a.top() - 1.0) => Some((a, r.bottom() > a.bottom())),
            _ => None,
        };
        let r = found.map(|(r, z)| [r.center().x * z, r.center().y * z]);
        if let Some((a, down)) = fold {
            let z = found.map_or(1.0, |f| f.1);
            m["scrolls"] = serde_json::json!(scrolls + 1);
            moves.insert(0, m);
            world.resource_mut::<Lessons>().hand = Some((moves, std::time::Instant::now(), 0.12));
            world.resource_mut::<Actions>().push(Action::Input { steps: vec![Step::Move([a.center().x * z, a.center().y * z]), Step::Sleep(30), Step::Wheel(if down { -2.0 } else { 2.0 })] });
            return;
        }
        // a wheeled panel glides on for a moment: take the button's place once it stands still
        if scrolls > 0 && m.get("still").is_none() {
            m["still"] = serde_json::json!(true);
            moves.insert(0, m);
            world.resource_mut::<Lessons>().hand = Some((moves, std::time::Instant::now(), 0.4));
            return;
        }
        match r {
            Some(c) => {
                steps = click(c, if m.get("right").and_then(|x| x.as_bool()) == Some(true) { "right" } else { "left" });
                next = 0.7;
            }
            None => {
                // a card or menu is drawn a frame or two after what opens it: try again for a while
                let tries = m.get("tries").and_then(|t| t.as_u64()).unwrap_or(0);
                if tries < 20 {
                    m["tries"] = serde_json::json!(tries + 1);
                    moves.insert(0, m);
                    next = 0.15;
                } else {
                    crate::wlog!("урок: кнопки «{name}» не видно");
                }
            }
        }
    } else if let Some(p) = m.get("tap").or_else(|| m.get("rtap")).and_then(|p| v3(Some(p))) {
        if let Some(s) = open_screen(world, &[p]).and_then(|s| s.first().copied()) {
            steps = click(s, if m.get("rtap").is_some() { "right" } else { "left" });
        }
        next = 0.8;
    } else if let Some(d) = m.get("drag").and_then(|d| d.as_array()).filter(|d| d.len() == 2) {
        if let (Some(a), Some(b)) = (v3(Some(&d[0])), v3(Some(&d[1]))) {
            if let Some(&[a, b]) = open_screen(world, &[a, b]).as_deref() {
                steps = vec![Step::Move(a), Step::Sleep(250), Step::Move([a[0] + 1.0, a[1]]), Step::Sleep(100), Step::Press("left".into()), Step::Sleep(100), Step::Drag { to: b, frames: 0, ms: 600 }, Step::Sleep(250), Step::Release("left".into())];
            }
        }
        next = 1.6;
    } else if let Some(k) = m.get("key").and_then(|k| k.as_str()) {
        steps = vec![Step::Key(k.into())];
        next = 0.4;
    } else if let Some([held, k]) = m.get("chord").and_then(|c| serde_json::from_value::<[String; 2]>(c.clone()).ok()) {
        steps = vec![Step::KeyDown(held.clone()), Step::Key(k), Step::KeyUp(held)];
        next = 0.4;
    } else if let Some(t) = m.get("text").and_then(|k| k.as_str()) {
        steps = vec![Step::Text(t.into())];
        next = 0.6;
    } else if let Some(w) = m.get("wait").and_then(|w| w.as_f64()) {
        next = w as f32;
    }
    if !steps.is_empty() {
        world.resource_mut::<Actions>().push(Action::Input { steps });
    }
    world.resource_mut::<Lessons>().hand = Some((moves, std::time::Instant::now(), next));
}

/// A lesson file cannot know the ids the map will give its walls, so an opening is asked for by a point
/// `near` the wall: the nearest built wall takes it, at the foot of that point along the wall.
fn resolve(world: &mut World, mut v: Value) -> Value {
    if v.get("cmd").and_then(|c| c.as_str()) == Some("select") {
        if let Some(m) = v.get("model").and_then(|m| m.as_str()).map(str::to_string) {
            // `near` takes the one closest to that point: a lesson map keeps the same model for later parts too
            let near = v2(v.get("near"));
            let found: Vec<(u64, f64)> = world.get_resource::<crate::editor::Editor>().map_or_else(Vec::new, |ed| {
                ed.doc
                    .points()
                    .filter(|(_, e)| model_has(e, &m))
                    .map(|(id, e)| (id, match (near, e.vec3("origin")) { (Some(n), Some(o)) => (o[0] as f64 - n[0]).hypot(o[1] as f64 - n[1]), _ => 0.0 }))
                    .collect()
            });
            let ids: Vec<u64> = match near {
                Some(_) => found.iter().min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0).into_iter().collect(),
                None => found.iter().map(|f| f.0).collect(),
            };
            if let Some(o) = v.as_object_mut() {
                o.remove("model");
                o.remove("near");
                o.insert("ids".into(), serde_json::json!(ids));
            }
        }
        return v;
    }
    // a foliage stroke names the card's set (`preset`), so it plants what the beginner sees on that tile
    if v.get("cmd").and_then(|c| c.as_str()) == Some("foliage") {
        if let Some(key) = v.get("preset").and_then(|k| k.as_str()).map(str::to_string) {
            let p = world.get_resource::<crate::foliage::Presets>().and_then(|ps| ps.list.iter().find(|p| p.key == key).cloned());
            if let Some(o) = v.as_object_mut() {
                o.remove("preset");
                if let Some(p) = p {
                    o.insert("models".into(), serde_json::json!(p.models));
                    o.insert("density".into(), serde_json::json!(p.density));
                    o.insert("spacing".into(), serde_json::json!(p.spacing));
                    o.insert("scale".into(), serde_json::json!(p.scale));
                }
            }
        }
        return v;
    }
    // a block asked for `ground`: its box heights count from the ground under its middle (a hill, a plateau);
    // so does the point a block is picked by (`at`) and the line of a cut
    if v.get("cmd").and_then(|c| c.as_str()) == Some("brush") && v.get("ground").and_then(|g| g.as_bool()) == Some(true) {
        let get = |k: &str| v.get(k).and_then(|x| serde_json::from_value::<[f64; 3]>(x.clone()).ok());
        let (lo, hi, at) = (get("lo"), get("hi"), get("at"));
        if let (Some(lo), Some(hi)) = (lo, hi) {
            let z = ground_at(world, (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0).unwrap_or(0.0).round();
            if let Some(o) = v.as_object_mut() {
                o.insert("lo".into(), serde_json::json!([lo[0], lo[1], lo[2] + z]));
                o.insert("hi".into(), serde_json::json!([hi[0], hi[1], hi[2] + z]));
            }
        }
        if let Some(at) = at {
            let z = ground_at(world, at[0], at[1]).unwrap_or(0.0).round();
            if let Some(o) = v.as_object_mut() {
                o.insert("at".into(), serde_json::json!([at[0], at[1], at[2] + z]));
            }
        }
        if let Some(o) = v.as_object_mut() {
            o.remove("ground");
        }
        return v;
    }
    // a stair asked `door`: it rises from the ground to the sill of the door nearest its top end
    if v.get("cmd").and_then(|c| c.as_str()) == Some("house") && v.get("op").and_then(|c| c.as_str()) == Some("stair") && v.get("door").is_some() {
        let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
        let parts = info.ok().and_then(|i| i.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
        let (mut a, mut b) = (v2(v.get("a")), v2(v.get("b")));
        let near = b.and_then(|b| doors(&parts).into_iter().min_by(|x, y| (x.0[0] - b[0]).hypot(x.0[1] - b[1]).total_cmp(&(y.0[0] - b[0]).hypot(y.0[1] - b[1]))));
        // the door the user made may be on another wall than the lesson's: the stair goes to that door,
        // from outside, its run as long as the lesson's
        if let (Some((c, _)), Some(a0), Some(b0)) = (near, a, b) {
            let walls: Vec<[f64; 2]> = parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")).filter_map(|w| Some({ let (p, q) = (v2(w.get("a"))?, v2(w.get("b"))?); [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0] })).collect();
            let mid = [walls.iter().map(|p| p[0]).sum::<f64>() / walls.len().max(1) as f64, walls.iter().map(|p| p[1]).sum::<f64>() / walls.len().max(1) as f64];
            let wall = parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")).filter_map(|w| Some((v2(w.get("a"))?, v2(w.get("b"))?))).min_by(|x, y| seg_dist(c, x.0, x.1).total_cmp(&seg_dist(c, y.0, y.1)));
            if let Some((p, q)) = wall {
                let len = (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-6);
                let mut n = [-(q[1] - p[1]) / len, (q[0] - p[0]) / len];
                if (c[0] - mid[0]) * n[0] + (c[1] - mid[1]) * n[1] < 0.0 {
                    n = [-n[0], -n[1]];
                }
                let run = (b0[0] - a0[0]).hypot(b0[1] - a0[1]).max(64.0);
                let top = [c[0] + n[0] * 10.0, c[1] + n[1] * 10.0];
                b = Some(top);
                a = Some([top[0] + n[0] * run, top[1] + n[1] * run]);
            }
        }
        let g = a.and_then(|a| ground_at(world, a[0], a[1]));
        if let Some(o) = v.as_object_mut() {
            o.remove("door");
            if let (Some(a), Some(b)) = (a, b) {
                o.insert("a".into(), serde_json::json!(a));
                o.insert("b".into(), serde_json::json!(b));
            }
            if let (Some((_, s)), Some(g)) = (near, g) {
                o.insert("h".into(), serde_json::json!((s - g).max(8.0)));
            }
        }
        return v;
    }
    let is_opening = v.get("cmd").and_then(|c| c.as_str()) == Some("house") && v.get("op").and_then(|c| c.as_str()) == Some("opening");
    let Some(near) = v.get("near").and_then(|n| serde_json::from_value::<[f64; 2]>(n.clone()).ok()).filter(|_| is_opening) else { return v };
    if let Some(o) = v.as_object_mut() {
        o.remove("near");
    }
    let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
    let parts = info.ok().and_then(|i| i.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
    let mut best: Option<(f64, u64, f64)> = None;
    for p in parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")) {
        let (Some(e), Some(a), Some(b)) = (
            p.get("ent").and_then(|x| x.as_u64()),
            p.get("a").and_then(|x| serde_json::from_value::<[f64; 2]>(x.clone()).ok()),
            p.get("b").and_then(|x| serde_json::from_value::<[f64; 2]>(x.clone()).ok()),
        ) else {
            continue;
        };
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len < 1.0 {
            continue;
        }
        let u = (((near[0] - a[0]) * d[0] + (near[1] - a[1]) * d[1]) / len).clamp(0.0, len);
        let foot = [a[0] + d[0] * u / len, a[1] + d[1] * u / len];
        let dist = (near[0] - foot[0]).hypot(near[1] - foot[1]);
        // a point off the wall's end would put the opening into the corner: the middle of the wall then
        let u = if u <= 0.0 || u >= len { len / 2.0 } else { u };
        if best.is_none_or(|x| dist < x.0) {
            best = Some((dist, e, u));
        }
    }
    if let (Some((_, e, u)), Some(o)) = (best, v.as_object_mut()) {
        o.insert("ent".into(), serde_json::json!(e));
        o.insert("u".into(), serde_json::json!(u.round()));
    }
    v
}

fn v3(v: Option<&Value>) -> Option<[f64; 3]> {
    v.and_then(|x| serde_json::from_value::<[f64; 3]>(x.clone()).ok())
}

/// The picture of a step from its requests: a see-through box where a block goes, the wall or room on the
/// ground with an arrow along the drag, the cut line, a ring where to press. Heights are taken from the
/// ground the same way the requests take them.
fn ghost_of(world: &World, reqs: &[Value]) -> Vec<Ghost> {
    let mut out = Vec::new();
    let g = |x: f64, y: f64| ground_at(world, x, y).unwrap_or(0.0);
    let line = |pts: Vec<[f64; 3]>, kind| Ghost { pts, kind };
    for v in reqs {
        let cmd = v.get("cmd").and_then(|c| c.as_str()).unwrap_or("");
        let op = v.get("op").and_then(|c| c.as_str()).unwrap_or("");
        let on_ground = v.get("ground").and_then(|x| x.as_bool()) == Some(true);
        let top = v.get("top").and_then(|x| x.as_bool()) == Some(true);
        // a point as [x, y] lies on the ground; [x, y, z] counts from the ground when `ground` is set
        let pt = |k: &str| -> Option<[f64; 3]> {
            match v3(v.get(k)) {
                Some(p) if on_ground => Some([p[0], p[1], p[2] + g(p[0], p[1])]),
                Some(p) => Some(p),
                None if top => v2(v.get(k)).map(|p| [p[0], p[1], top_at(world, p[0], p[1]).unwrap_or_else(|| g(p[0], p[1])) + 4.0]),
                None => v2(v.get(k)).map(|p| [p[0], p[1], g(p[0], p[1]) + 4.0]),
            }
        };
        match (cmd, op) {
            ("arrow", _) => {
                let path: Vec<[f64; 3]> = stroke_pts(v).iter().map(|p| [p[0], p[1], g(p[0], p[1]) + 4.0]).collect();
                if path.len() >= 2 {
                    out.push(line(path, GhostKind::Arrow));
                } else if let (Some(a), Some(b)) = (pt("from"), pt("to")) {
                    out.push(line(vec![a, b], GhostKind::Arrow));
                }
            }
            ("hand", _) => {
                for m in v.get("do").and_then(|d| d.as_array()).into_iter().flatten() {
                    if let Some(p) = m.get("tap").or_else(|| m.get("rtap")).and_then(|p| hand_pt(world, p, on_ground, top)) {
                        out.push(line(vec![p], GhostKind::Ring));
                    }
                    if let Some(d) = m.get("drag").and_then(|d| d.as_array()).filter(|d| d.len() == 2) {
                        if let (Some(a), Some(b)) = (hand_pt(world, &d[0], on_ground, top), hand_pt(world, &d[1], on_ground, top)) {
                            out.push(line(vec![a, b], GhostKind::Arrow));
                        }
                    }
                }
            }
            ("swipe", _) => {
                if let Some(d) = v2(v.get("dir")) {
                    out.push(line(vec![[d[0], d[1], 0.0]], GhostKind::Swipe));
                }
            }
            ("ring", _) => {
                if let Some(a) = pt("at") {
                    out.push(line(vec![a], GhostKind::Ring));
                }
            }
            ("brush", "clip") => {
                if let (Some(a), Some(b)) = (v3(v.get("lo")), v3(v.get("hi"))) {
                    out.push(line(vec![a, b], GhostKind::Arrow));
                    out.push(line(vec![a], GhostKind::Ring));
                }
            }
            ("brush" | "box", _) => {
                let (Some(mut lo), Some(mut hi)) = (v3(v.get("lo")), v3(v.get("hi"))) else { continue };
                if v.get("ground").and_then(|x| x.as_bool()) == Some(true) {
                    let z = g((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0).round();
                    lo[2] += z;
                    hi[2] += z;
                }
                let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
                out.push(line((0..8).map(c).collect(), GhostKind::Fill));
                for (a, b) in [(0, 1), (1, 3), (3, 2), (2, 0), (4, 5), (5, 7), (7, 6), (6, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    out.push(line(vec![c(a), c(b)], GhostKind::Line));
                }
                // the drag goes corner to corner over the ground
                out.push(line(vec![c(0), c(3)], GhostKind::Arrow));
            }
            ("house", "opening") => {
                if let Some(n) = v2(v.get("near")) {
                    out.push(line(vec![[n[0], n[1], g(n[0], n[1]) + 56.0]], GhostKind::Ring));
                }
            }
            ("house", _) => {
                let (Some(a), Some(b)) = (v2(v.get("a")), v2(v.get("b"))) else { continue };
                let (za, zb) = (g(a[0], a[1]), g(b[0], b[1]));
                let h = v.get("h").and_then(|x| x.as_f64()).unwrap_or(128.0);
                match op {
                    "room" | "found" | "floor" | "roof" => {
                        let z = za.max(zb) + 2.0;
                        let q = vec![[a[0], a[1], z], [b[0], a[1], z], [b[0], b[1], z], [a[0], b[1], z]];
                        out.push(line(q.iter().flat_map(|p| [*p, [p[0], p[1], p[2] + h]]).collect(), GhostKind::Fill));
                        for i in 0..4 {
                            out.push(line(vec![q[i], q[(i + 1) % 4]], GhostKind::Line));
                        }
                    }
                    _ => out.push(line(vec![[a[0], a[1], za], [b[0], b[1], zb], [b[0], b[1], zb + h], [a[0], a[1], za + h]], GhostKind::Fill)),
                }
                out.push(line(vec![[a[0], a[1], za + 2.0], [b[0], b[1], zb + 2.0]], GhostKind::Arrow));
            }
            _ => {
                let pts: Vec<[f64; 2]> = stroke_pts(v);
                if !pts.is_empty() {
                    let p3: Vec<[f64; 3]> = pts.iter().map(|p| [p[0], p[1], g(p[0], p[1]) + 4.0]).collect();
                    if v.get("taps").and_then(|t| t.as_bool()).unwrap_or(false) || p3.len() == 1 {
                        out.extend(p3.into_iter().map(|p| line(vec![p], GhostKind::Ring)));
                    } else {
                        out.push(line(p3, GhostKind::Arrow));
                    }
                    continue;
                }
                if cmd == "camera" || cmd == "look" {
                    continue;
                }
                if let Some(o) = pt("origin").or_else(|| pt("pos")).or_else(|| pt("at")) {
                    out.push(line(vec![o], GhostKind::Ring));
                }
            }
        }
    }
    out
}

fn undo_depth(world: &World) -> usize {
    world.get_resource::<crate::editor::History>().map_or(0, |h| h.undo.len())
}

/// Takes the map back to the undo depth a step began at.
fn undo_to(world: &mut World, depth: usize) {
    while undo_depth(world) > depth {
        if crate::editor::undo(world, false).is_none() {
            break;
        }
    }
}

/// Moves the running lesson to step `to` from scratch: its counters start again from the map as it is now.
fn enter(world: &mut World, to: usize, note: Option<&'static str>) {
    let mut l = world.resource_mut::<Lessons>();
    l.depth.truncate(to + 1);
    l.snap = None;
    l.ground0 = None;
    l.mode_for = None;
    if let Some(r) = l.run.as_mut() {
        r.step = to;
        r.held = None;
        r.said = None;
        r.wrong = None;
        r.ack = false;
        r.note = note;
        r.stray = None;
        r.stay = false;
    }
}

/// A step that asks only for something on screen (a tool in hand, a turn of the view): any change of the
/// map made on it was not what it asked for.
fn screen_only(d: &Done) -> bool {
    d.label.is_none() && d.house.is_none() && d.opening.is_none() && d.model.is_none() && d.class.is_none() && d.moved.is_none() && d.rise.is_none() && d.dig.is_none() && !d.painted && d.weather.is_none() && d.saved.is_none() && d.built.is_none() && !d.hole && d.roof_hole.is_none() && d.side_mat.is_none() && d.road_mat.is_none() && d.block.is_none() && d.area.is_none()
}

/// A step that needs a tool of another work mode switches there by itself, once.
fn follow_mode(world: &mut World, at: (usize, usize), d: &Done, point: &[String]) {
    use crate::modes::{self, Mode};
    if world.resource::<Lessons>().mode_for == Some(at) {
        return;
    }
    world.resource_mut::<Lessons>().mode_for = Some(at);
    let cur = modes::current(world);
    if cur == Mode::All {
        return;
    }
    let group = d.group.as_deref().and_then(|g| crate::ui::toolgroups::Group::ALL.into_iter().find(|x| x.code() == g));
    let fits_group = group.is_none_or(|g| cur.def().groups.contains(&g));
    // the tool of the step: the row it waits for, or else a tile it points at by name
    let row = d.row.as_deref().or_else(|| {
        point.iter().filter_map(|m| m.strip_prefix("tool:")).find_map(|l| crate::ui::toolgroups::TOOLS.iter().find(|t| t.label == l).map(|t| t.id))
    });
    // a row folded into another entry («Проём» into «Проём / вырез») is on the strip as that entry
    let row = row.map(crate::ui::toolgroups::merged);
    let fits_row = row.is_none_or(|r| modes::tools(cur, false).iter().any(|t| t.id == r));
    if fits_group && fits_row {
        return;
    }
    let home = match (row, group) {
        (Some(r), _) => modes::MODES.iter().find(|m| m.mode != Mode::All && modes::tools(m.mode, false).iter().any(|t| t.id == r)).map(|m| m.mode),
        (None, Some(g)) => modes::home_of_group(g),
        _ => None,
    };
    world.resource_mut::<UiState>().mode_req = Some(home.unwrap_or(Mode::All));
}

/// Requests of «Показать» and of a lesson's setup. Besides the control port's own there are three that only
/// lessons use: `look` (`by` [pitch, yaw] degrees, `fly` units ahead, `focus` — what F does), `mode` (the
/// work mode by code) and `select` by `model` (every thing whose model contains it).
fn run_requests(world: &mut World, reqs: Vec<Value>) {
    for v in reqs {
        match v.get("cmd").and_then(|c| c.as_str()) {
            Some("stroke") => {
                begin_stroke(world, v);
                continue;
            }
            Some("hand") => {
                begin_hand(world, v);
                continue;
            }
            Some("look") => {
                if v.get("focus").and_then(|f| f.as_bool()) == Some(true) {
                    world.resource_mut::<UiState>().extra.cmds.push(crate::cmds::Cmd::Focus);
                    continue;
                }
                let Some((pos, ang, dir)) = view_cam(world) else { continue };
                let by = v.get("by").and_then(|b| serde_json::from_value::<[f32; 2]>(b.clone()).ok()).unwrap_or([0.0, 0.0]);
                let fly = v.get("fly").and_then(|f| f.as_f64()).unwrap_or(0.0) as f32;
                let to = pos + dir * fly;
                world.resource_mut::<Actions>().push(Action::Camera { pos: Some(to.to_array()), ang: Some([(ang[0] + by[0]).clamp(-89.0, 89.0), ang[1] + by[1]]) });
                continue;
            }
            Some("mode") => {
                let code = v.get("mode").and_then(|m| m.as_str()).unwrap_or("all");
                if let Some(m) = crate::modes::MODES.iter().find(|m| m.code == code) {
                    world.resource_mut::<UiState>().mode_req = Some(m.mode);
                }
                continue;
            }
            // built at once: an opening `near` a wall finds its wall only once the room before it stands
            Some("house") => {
                match serde_json::from_value::<Action>(resolve(world, v)) {
                    Ok(Action::House(req)) => {
                        if let Err(e) = crate::build::op(world, req) {
                            crate::wlog!("урок: шаг не показать: {e}");
                        }
                    }
                    Ok(a) => world.resource_mut::<Actions>().push(a),
                    Err(e) => crate::wlog!("урок: шаг не показать: {e}"),
                }
                continue;
            }
            _ => {}
        }
        let v = resolve(world, v);
        match serde_json::from_value::<Action>(v) {
            Ok(a) => world.resource_mut::<Actions>().push(a),
            Err(e) => crate::wlog!("урок: шаг не показать: {e}"),
        }
    }
}

/// Moves the camera once per step so the step's picture lies in the free part of the view: back along the look
/// until it is small enough, then sideways and up or down until its middle is the free part's middle. The
/// angles stay. A step played by «Показать» or a stroke moves the camera itself and is let be.
fn fit_picture(world: &mut World) {
    let Some((g, free, screen)) = world.resource_mut::<Lessons>().fit_req.take() else { return };
    // with flat views docked the camera's picture is the 3D view, not the window
    let screen = if crate::ui::ortho::lens_on(world) { {
        let u = world.resource::<crate::ui::UiState>();
        u.view_rect.map_or(screen, |r| egui::Rect::from_min_max((r.min.to_vec2() / u.zoom).to_pos2(), (r.max.to_vec2() / u.zoom).to_pos2()))
    } } else { screen };
    let (at, pts) = {
        let l = world.resource::<Lessons>();
        let Some(at) = l.run.as_ref().map(|r| (r.lesson, r.step)) else { return };
        (at, l.ghost.iter().filter(|g| g.kind != GhostKind::Swipe).flat_map(|g| g.pts.clone()).collect::<Vec<_>>())
    };
    world.resource_mut::<Lessons>().fitted = Some(at);
    if pts.is_empty() || free.width() < 40.0 || free.height() < 40.0 {
        return;
    }
    let mut q = world.query_filtered::<(&Transform, &Projection), (With<crate::MainCam>, Without<crate::actions::ShotCam>)>();
    let Some((tf, proj)) = q.iter(world).next().map(|(t, p)| (*t, p.clone())) else { return };
    let Projection::Perspective(pp) = proj else { return };
    let Some((pos, ang, fwd)) = view_cam(world) else { return };
    let map = |v: Vec3| Vec3::new(v.x, -v.z, v.y);
    let (right, up) = (map(tf.right().as_vec3()), map(tf.up().as_vec3()));
    let n = pts.len() as f32;
    let mid = pts.iter().fold(Vec3::ZERO, |a, p| a + Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32)) / n;
    let rel = mid - pos;
    let d = rel.dot(fwd);
    // points per map unit at depth 1: the camera draws over the whole window
    let f = screen.height() / 2.0 / (pp.fov / 2.0).tan();
    // a picture beside or behind the camera (the view flown past it) is put at a plain working distance
    let depth = if d > 50.0 {
        let s = (g.width() / free.width()).max(g.height() / free.height());
        if s > 1.0 { d * s * 1.15 } else { d }
    } else {
        600.0
    };
    // its middle onto the middle of the free part, the angles kept
    let c = screen.center();
    let (want_x, want_y) = ((free.center().x - c.x) * depth / f, (c.y - free.center().y) * depth / f);
    let to = pos - fwd * (depth - d) + right * (rel.dot(right) - want_x) + up * (rel.dot(up) - want_y);
    // a step aside can put the view behind a block of an earlier part: the picture is then drawn over it but
    // the click lands on the block. Without the step down, or straight back, the view keeps the sight line the person already had
    let seen = |world: &World, from: Vec3| {
        let o = Vec3::from(crate::scene::to_bevy32(from.to_array()));
        pts.iter().all(|p| {
            let t = Vec3::from(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
            let len = o.distance(t);
            len < 1.0 || crate::editor::cast(world, o, (t - o) / len, &Default::default(), false).is_none_or(|h| h.t > len - 4.0)
        })
    };
    let back = pos - fwd * (depth - d).max(0.0);
    let side = back + right * (rel.dot(right) - want_x);
    let to = [to, side, back].into_iter().find(|&p| seen(world, p)).unwrap_or(to);
    crate::wlog!("урок: картинка шага не в свободной части вида, вид отодвинут на {:.0}", to.distance(pos));
    world.resource_mut::<Actions>().push(Action::Camera { pos: Some(to.to_array()), ang: Some(ang) });
}

/// The step's starting point for `turn`, `fly` and `moved`, taken when it begins; the most turned and flown since.
fn track(world: &mut World, at: (usize, usize)) {
    let Some((pos, ang, _)) = view_cam(world) else { return };
    let fresh = world.resource::<Lessons>().snap.as_ref().is_none_or(|s| s.at != at);
    if fresh {
        let origins = origins(world);
        let prefabs0 = crate::prefab::items().len();
        let solids0 = solid_ids(world);
        world.resource_mut::<Lessons>().snap = Some(Snap { at, pos, ang, turned: 0.0, flown: 0.0, origins, solid0: None, mats0: None, prefabs0, solids0 });
        return;
    }
    let mut l = world.resource_mut::<Lessons>();
    let Some(s) = l.snap.as_mut() else { return };
    let dyaw = (ang[1] - s.ang[1] + 540.0).rem_euclid(360.0) - 180.0;
    s.turned = s.turned.max(dyaw.abs().hypot(ang[0] - s.ang[0]));
    s.flown = s.flown.max(pos.distance(s.pos));
}

/// Starts a pending lesson once its map is open, and moves a running one on when its step is done.
pub fn check(world: &mut World) {
    let here = (crate::app::has_map(world) && !world.resource::<Session>().start).then(|| world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone())).flatten();
    world.resource_mut::<Lessons>().open_map = here;
    // a map being opened comes with an empty undo: where the steps began is lost with the old one
    if !world.get_resource::<crate::Loaded>().is_some_and(|x| x.done) {
        world.resource_mut::<Lessons>().depth.clear();
        return;
    }
    drive_stroke(world);
    drive_hand(world);
    fit_picture(world);
    if let Some(reqs) = world.resource_mut::<Lessons>().show_req.take() {
        run_requests(world, reqs);
    }
    let open = crate::app::has_map(world) && !world.resource::<Session>().start;
    let pending = world.resource::<Lessons>().pending.clone();
    // the map open when the lesson was asked for must go first: while the question about saving it is up the
    // lesson waits, and «Отмена» there leaves that map and drops the lesson
    if let (Some(_), Some((old, asked))) = (pending.as_ref(), world.resource::<Lessons>().leave.clone()) {
        let path = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
        let s = world.resource::<Session>();
        let (asking, busy) = (s.confirm.is_some(), s.opening.is_some() || s.new_map);
        if path != old {
            world.resource_mut::<Lessons>().leave = None;
        } else if asking {
            world.resource_mut::<Lessons>().leave = Some((old, true));
            return;
        } else if asked && !busy {
            let mut l = world.resource_mut::<Lessons>();
            l.leave = None;
            l.pending = None;
            return;
        } else {
            return;
        }
    }
    let pending = world.resource::<Lessons>().pending.clone();
    if let Some(id) = pending {
        let loaded = world.get_resource::<crate::Loaded>().is_some_and(|x| x.done);
        let left = world.resource::<Lessons>().rebuild.as_ref().map(|r| r.1.clone());
        let fresh = left.is_none_or(|old| old.is_none() || world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone()) != old);
        // the setup builds on the ground: a house placed before the ground probe is ready finds no ground
        let ground = world.get_resource::<crate::brushes::Brushes>().is_none_or(|b| b.ground_ready());
        // while the open map's unsaved work is being asked about, the lesson's own map is not there yet
        let asking = world.resource::<Session>().confirm.is_some();
        if open && loaded && fresh && ground && !asking && world.get_resource::<crate::editor::Editor>().is_some() {
            let mut l = world.resource_mut::<Lessons>();
            l.pending = None;
            l.ended = None;
            if let Some(i) = l.list.iter().position(|x| x.id == id) {
                let chain = std::mem::take(&mut l.chain);
                let base = l.base.get(i).cloned().unwrap_or_else(|| l.list[i].clone());
                let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
                let was = world.resource::<crate::settings::Settings>().lessons.get(&id).filter(|p| p.map == map).cloned();
                let step = was.as_ref().filter(|p| !p.finished).map_or(0, |p| p.step);
                // the lesson's own things go on its map once; a lesson picked up again finds them there. Gone
                // on to after another one on the same map, it takes a free place beside the work already done
                let again = was.as_ref().is_some_and(|p| p.ready && !(chain && p.finished));
                let at = match &was {
                    Some(p) if again => p.at,
                    _ if chain => free_spot(world, &base).unwrap_or_else(|| {
                        crate::wlog!("урок: на карте нет свободного места под «{}», он встанет посередине", base.title);
                        [0.0, 0.0]
                    }),
                    _ => [0.0, 0.0],
                };
                let lesson = shifted(&base, at);
                let setup = lesson.setup.clone();
                {
                    let mut l = world.resource_mut::<Lessons>();
                    l.list[i] = lesson;
                    l.origin = at;
                }
                if !again {
                    run_requests(world, setup);
                }
                let mut l = world.resource_mut::<Lessons>();
                l.depth.clear();
                let (step, note) = match l.rebuild.take() {
                    Some((to, _)) => {
                        l.replay = l.list[i].steps[..to].iter().filter(|s| s.available()).map(|s| s.show.clone()).filter(|s| !s.is_empty()).collect();
                        (to, Some("Карта собрана заново до этого шага."))
                    }
                    None => (step, None),
                };
                l.framed = None;
                l.run = Some(Run { lesson: i, step, held: None, said: None, wrong: None, ack: false, note, stray: None, stay: note.is_some() });
                save_progress(world);
                // only a practice map the lesson made: not the map it was asked from, not the person's own
                if let Some(from) = world.resource_mut::<Lessons>().mark.take() {
                    if let Some(m) = map.as_ref().filter(|m| from.as_ref() != Some(*m) && is_practice(m)) {
                        crate::tabs::mark_lesson(m);
                    }
                }
            }
        }
        return;
    }
    let Some((li, si)) = world.resource::<Lessons>().run.as_ref().map(|r| (r.lesson, r.step)) else {
        world.resource_mut::<Lessons>().ghost.clear();
        return;
    };
    if open && world.resource::<Lessons>().saved != Some((li, si)) {
        save_progress(world);
    }
    if !open {
        world.resource_mut::<Lessons>().run = None;
        return;
    }
    if !world.resource::<Lessons>().replay.is_empty() {
        if world.resource::<Lessons>().stroke.is_none() && world.resource::<Lessons>().hand.is_none() {
            let next = world.resource_mut::<Lessons>().replay.remove(0);
            run_requests(world, next);
        }
        return;
    }

    let Some(step) = world.resource::<Lessons>().list.get(li).and_then(|l| l.steps.get(si)).cloned() else {
        finish(world);
        return;
    };
    if !step.available() {
        if let Some(r) = world.resource_mut::<Lessons>().run.as_mut() {
            r.step += 1;
        }
        return;
    }
    let len = undo_depth(world);
    if let Some(go) = world.resource_mut::<Lessons>().go.take() {
        let steps = world.resource::<Lessons>().list[li].steps.clone();
        let to = match go {
            Go::Again => si,
            // back over the steps this build leaves out, to the last one that was on screen
            Go::Back => (0..si).rev().find(|&s| steps[s].available()).unwrap_or(si),
        };
        match world.resource::<Lessons>().depth.get(to).copied().flatten() {
            Some(d) => undo_to(world, d),
            // the map was opened again since that step began: undo has nothing of it
            None if to < si => {
                let here = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
                let req = {
                    let mut l = world.resource_mut::<Lessons>();
                    l.rebuild = Some((to, here));
                    l.pending = Some(l.list[li].id.clone());
                    l.mark = Some(l.rebuild.as_ref().and_then(|r| r.1.clone()));
                    l.run = None;
                    new_map_req(&l.list[li], true)
                };
                world.resource_mut::<Actions>().push(Action::NewMap(req));
                return;
            }
            None => {}
        }
        enter(world, to, None);
        if let Some(r) = world.resource_mut::<Lessons>().run.as_mut() {
            r.stay = go == Go::Back;
        }
        return;
    }
    {
        let mut l = world.resource_mut::<Lessons>();
        if l.depth.len() <= si {
            l.depth.resize(si + 1, None);
        }
        let began = l.depth[si];
        match began {
            None => l.depth[si] = Some(len),
            Some(d) if len < d && si == 0 => l.depth[0] = Some(len),
            // the map went back past where this step began: what an earlier step made is undone
            Some(d) if len < d => {
                let to = (0..si).rev().find(|&s| l.depth[s].is_some_and(|x| x <= len)).unwrap_or(0);
                drop(l);
                enter(world, to, Some("Этот шаг отменён — сделаем его ещё раз."));
                return;
            }
            _ => {}
        }
    }
    // a new part: its own view first, then the step is judged from there (a move of the view is not the user's)
    let part = world.resource::<Lessons>().list.get(li).and_then(|x| chapter_of(x, si).map(|c| (c.3, x.steps[c.3].begin.clone())));
    if let Some((at, begin)) = part {
        if world.resource::<Lessons>().framed != Some((li, at)) {
            let mut l = world.resource_mut::<Lessons>();
            l.framed = Some((li, at));
            l.snap = None;
            drop(l);
            run_requests(world, begin);
            return;
        }
    }
    follow_mode(world, (li, si), &step.done, &step.point);
    track(world, (li, si));
    if (step.done.rise.is_some() || step.done.dig.is_some() || step.done.painted) && world.resource::<Lessons>().ground0.as_ref().is_none_or(|(k, z, _)| *k != (li, si) || z.len() != world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.patches.len())) {
        let (z, a) = ground_now(world);
        world.resource_mut::<Lessons>().ground0 = Some(((li, si), z, a));
    }
    if let (Some(t), Some((_, z0, a0))) = (world.get_resource::<crate::terrain::Terrain>(), &world.resource::<Lessons>().ground0) {
        let mut m = [0.0f64; 3];
        if z0.len() == t.patches.len() && a0.len() == t.patches.len() {
            for ((p, z0), a0) in t.patches.iter().zip(z0).zip(a0) {
                for (q, z) in p.pos.iter().zip(z0) {
                    m[0] = m[0].max(q[2] - z);
                    m[1] = m[1].max(z - q[2]);
                }
                for (a, b) in p.alpha.iter().zip(a0) {
                    m[2] = m[2].max((a - b).abs());
                }
            }
        }
        world.resource_mut::<Lessons>().moved = m;
    }
    let ghost = ghost_of(world, step.ghost.as_deref().unwrap_or(&step.show));
    world.resource_mut::<Lessons>().ghost = ghost;
    let ok = holds(world, &step.done);
    // a change of the map that is not the one the step waits for: say what it was and how to take it back
    let since = world.resource::<Lessons>().depth.get(si).copied().flatten().unwrap_or(len);
    let stray = (!ok && !step.done.ack && len > since)
        .then(|| world.get_resource::<crate::editor::History>().and_then(|h| h.undo.last().map(|g| g.label.clone())))
        .flatten()
        .filter(|lab| match &step.done.label {
            Some(want) => !lab.starts_with(want.as_str()) && !label_is(lab, want),
            None => screen_only(&step.done),
        });
    // present but misplaced: the same condition without the place holds
    let wrong = if ok {
        None
    } else if step.done.to_door && holds(world, &Done { to_door: false, ..step.done.clone() }) {
        Some("Лестница стоит, но не ведёт к двери: верх ступеней должен быть вровень с порогом, а верхний край — у двери. {key:edit.undo}, потом зажмите {mouse:left} на земле и тяните прямо к двери.")
    } else if step.done.painted && holds(world, &Done { painted: false, ..step.done.clone() }) {
        Some("Земля почти не перекрасилась. Водите кистью по одному месту ещё, пока цвет не сменится.")
    } else if (step.done.rise.is_some() || step.done.dig.is_some()) && holds(world, &Done { rise: None, dig: None, ..step.done.clone() }) {
        Some(if step.done.dig.is_some() {
            "Земля почти не изменилась. Водите кистью туда-сюда по одному месту с зажатой кнопкой: на месте она опускает землю только чуть-чуть."
        } else {
            "Земля почти не изменилась. Водите кистью туда-сюда по одному месту с зажатой кнопкой: на месте она поднимает землю только чуть-чуть."
        })
    } else if step.done.hole && holds(world, &Done { hole: false, ..step.done.clone() }) {
        Some("Дыра есть, но не там, где показано. {key:edit.undo} и нажмите в отмеченном месте.")
    } else if step.done.side_mat.is_some() && holds(world, &Done { side_mat: None, ..step.done.clone() }) {
        Some("Материал сменился не на одной стороне стены. {key:edit.undo}, потом {mouse:right} по стене и пункт «Материал: …».")
    } else if step.done.in_ghost && holds(world, &Done { in_ghost: false, ..step.done.clone() }) {
        Some("Сделано, но не там, где показано. {key:edit.undo} и повторите в отмеченном месте.")
    } else if step.done.ground && holds(world, &Done { ground: false, ..step.done.clone() }) {
        Some("Сделано, но не на земле — висит в воздухе. {key:edit.undo} и повторите на земле.")
    } else {
        None
    };
    let mut l = world.resource_mut::<Lessons>();
    let opens_part = l.list.get(li).and_then(|x| x.steps.get(si + 1)).is_some_and(|s| s.chapter.is_some());
    let Some(r) = l.run.as_mut() else { return };
    r.wrong = wrong;
    r.stray = stray;
    if !ok {
        r.stay = false;
    }
    if !ok || r.stay {
        r.held = None;
        return;
    }
    // a short beat on the done state, so the user sees what the step did before the next sentence
    match r.held {
        None => r.held = Some(std::time::Instant::now()),
        Some(t) if t.elapsed().as_secs_f32() > 0.6 => {
            r.step += 1;
            r.held = None;
            r.said = None;
            r.ack = false;
            r.note = opens_part.then_some(PART_DONE);
            r.stray = None;
            save_progress(world);
        }
        _ => {}
    }
}

/// Said on the first step of the next part, so a long lesson has places to stop.
const PART_DONE: &str = "Часть пройдена. Можно сделать перерыв: «Закончить» запомнит, где вы остановились.";

fn finish(world: &mut World) {
    let id = {
        let l = world.resource::<Lessons>();
        l.run.as_ref().and_then(|r| l.list.get(r.lesson)).map(|x| x.id.clone())
    };
    if let Some(id) = id {
        let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
        let at = world.resource::<Lessons>().origin;
        let mut s = world.resource_mut::<crate::settings::Settings>();
        s.lessons.insert(id, Progress { step: 0, map, finished: true, ready: true, at });
        let _ = s.save();
    }
    let mut l = world.resource_mut::<Lessons>();
    l.ended = l.run.take().map(|r| r.lesson);
}

fn save_progress(world: &mut World) {
    let (id, step) = {
        let l = world.resource::<Lessons>();
        let Some(r) = l.run.as_ref() else { return };
        let Some(x) = l.list.get(r.lesson) else { return };
        (x.id.clone(), r.step)
    };
    let at = world.resource::<Lessons>().run.as_ref().map(|r| (r.lesson, r.step));
    world.resource_mut::<Lessons>().saved = at;
    let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
    let origin = world.resource::<Lessons>().origin;
    let mut s = world.resource_mut::<crate::settings::Settings>();
    s.lessons.insert(id, Progress { step, map, finished: false, ready: true, at: origin });
    let _ = s.save();
}

/// Starts a lesson: a fresh map from its spec, or the map it stopped on.
pub fn start(l: &mut Lessons, i: usize, settings: &crate::settings::Settings, actions: &mut Actions) {
    let Some(x) = l.list.get(i) else { return };
    l.picker = false;
    l.ended = None;
    l.offer = None;
    l.pending = Some(x.id.clone());
    let clean = std::mem::take(&mut l.clean);
    l.chain = false;
    // the empty map that is open already is the lesson's map; it is the person's own and stays a tab
    if std::mem::take(&mut l.here) {
        return;
    }
    l.mark = Some(l.open_map.clone());
    if let Some(p) = settings.lessons.get(&x.id).filter(|p| !p.finished && p.step > 0) {
        if p.map.is_some() && p.map == l.open_map {
            return;
        }
    }
    // lesson after lesson on one learning map: the next one takes a free place on it, nothing new opens and
    // what was built stays. A map of the person's own is never used for it
    if on_learning_map(l, settings) && !clean {
        actions.push(Action::Save { path: None });
        l.mark = None;
        l.chain = true;
        return;
    }
    // the map the person works on comes back when the lesson ends
    crate::tabs::set_back_to(l.open_map.as_deref());
    // a lesson's own map is saved as it is, without a question: going from lesson to lesson is not leaving work
    let lesson_map = l.open_map.is_some() && settings.lessons.values().any(|p| p.map == l.open_map);
    if lesson_map {
        actions.push(Action::Save { path: None });
    }
    l.leave = Some((l.open_map.clone(), false));
    if let Some(m) = settings.lessons.get(&x.id).filter(|p| !p.finished && p.step > 0).and_then(|p| p.map.clone()).filter(|m| m.exists()) {
        actions.push(Action::Open { path: m, force: lesson_map });
        return;
    }
    actions.push(Action::NewMap(new_map_req(x, lesson_map)));
}

/// The open map is a learning map: one a lesson made or ran on, never a map of the person's own.
fn on_learning_map(l: &Lessons, settings: &crate::settings::Settings) -> bool {
    l.open_map.as_deref().is_some_and(|m| is_practice(m) || crate::tabs::is_lesson(m) || settings.lessons.values().any(|p| p.map.as_deref() == Some(m)))
}

/// The person kept the open map instead of the one a starting lesson asked for: the lesson does not start.
pub fn map_refused(world: &mut World) {
    let mut l = world.resource_mut::<Lessons>();
    if l.pending.is_some() && l.mark.is_some() {
        l.pending = None;
        l.mark = None;
        l.rebuild = None;
    }
}

/// A fresh map for a lesson, in a folder of its own. `force` leaves the map open now without asking to save
/// it: «Назад» drops only the step being taken back.
fn new_map_req(x: &Lesson, force: bool) -> crate::app::newmap::NewMapReq {
    let stamp = chrono_free_stamp();
    crate::app::newmap::NewMapReq {
        name: format!("Урок {} {stamp}", x.title.split_whitespace().next().unwrap_or("урок")),
        // room for the lessons that follow on the same map, each at a place of its own
        size: Some(x.map.size.clone().filter(|s| s != "small").unwrap_or_else(|| "medium".into())),
        ground: x.map.ground.clone(),
        time: x.map.time.clone(),
        force,
        ..Default::default()
    }
}

/// A map made for a lesson by [`new_map_req`], by its file name (`urok_…`).
fn is_practice(map: &std::path::Path) -> bool {
    let pre = crate::app::newmap::file_stem("Урок x");
    let pre = pre.trim_end_matches('x');
    map.file_stem().is_some_and(|s| s.to_string_lossy().starts_with(pre))
}

/// Day of the month, hours and minutes from the system clock, so each lesson map gets its own folder.
fn chrono_free_stamp() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}{:02}{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

const POINTED: &str = "wf_lesson_point";

/// Whether the step of the running lesson points at this widget (as of the last frame).
pub fn points_at(ctx: &egui::Context, name: &str) -> bool {
    ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new(POINTED))).is_some_and(|p| p.iter().any(|m| names(m, name)))
}

/// Whether the step points at any widget whose name starts so: a folded card opens for its step.
pub fn points_into(ctx: &egui::Context, prefix: &str) -> bool {
    ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new(POINTED))).is_some_and(|p| p.iter().any(|m| m.starts_with(prefix)))
}

const LEAD: &str = "wf_lesson_lead";

/// The control the step's highlight is on (as of the last frame).
fn lead(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::new(LEAD))).flatten()
}

/// A step's pointer `m` names this mark: exactly, or by a prefix ending in `*` (rows a list numbers itself).
fn names(m: &str, name: &str) -> bool {
    m.strip_suffix('*').map_or(m == name, |p| name.starts_with(p))
}

const SEEN: &str = "wf_lesson_point_seen";

/// A control the step points at, as it is named: when its scrolling card or list has it out of sight, the
/// list scrolls to it, so the step never asks for a button a newcomer would have to look for below the fold.
/// Whether it was fully in sight goes into the port report (`lesson.point`) for the checks. Only the control
/// with the highlight scrolls (see `lead`); once it is in sight, the first other one out of sight scrolls in
/// as little as it can (a tile the step names under a search field). When that pushes the lead out, the
/// pair at that distance is given up, and the lead keeps the list.
pub fn bring_into_view(ctx: &egui::Context, name: &str, r: egui::Rect) {
    type Seen = std::collections::HashMap<String, (u64, Option<bool>)>;
    let pass = ctx.cumulative_pass_nr();
    // the widget just placed with this rect; its interact rect is the part its clip (the scroll area) leaves
    let hit = ctx.viewport(|v| v.this_pass.widgets.layers().find_map(|(_, ws)| ws.iter().rev().find(|w| w.rect == r).map(|w| (w.id, w.interact_rect))));
    // a field sized to the panel can run a few points past its side clip; no list scrolls that way
    let seen = hit.map(|(_, ir)| ir.width() >= r.width() - 8.0 && ir.height() >= r.height() - 1.0);
    let lead = lead(ctx);
    let (lead_at, last_extra) = (egui::Id::new("wf_lesson_lead_at"), egui::Id::new("wf_lesson_extra_scroll"));
    let given_up = egui::Id::new("wf_lesson_extra_given_up");
    if lead.as_deref() == Some(name) {
        ctx.data_mut(|d| {
            d.insert_temp(lead_at, r);
            // the lead went out of sight right after another control scrolled in: they do not fit together
            if seen == Some(false) {
                if let Some((_, key)) = d.get_temp::<(u64, (String, i32))>(last_extra).filter(|(p, _)| pass.saturating_sub(*p) <= 3) {
                    d.get_temp_mut_or_default::<Vec<(String, i32)>>(given_up).push(key);
                    d.remove::<(u64, (String, i32))>(last_extra);
                }
            }
        });
        if let (Some(false), Some((id, _))) = (seen, hit) {
            if let Some(resp) = ctx.read_response(id) {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
        }
    } else if seen == Some(false) {
        let key = ctx.data(|d| d.get_temp::<egui::Rect>(lead_at)).map(|l| (name.to_string(), ((r.center().y - l.center().y) / 8.0).round() as i32));
        let go = key.as_ref().is_some_and(|key| {
            ctx.data(|d| {
                let (Some(m), Some(pointed)) = (d.get_temp::<Seen>(egui::Id::new(SEEN)), d.get_temp::<Vec<String>>(egui::Id::new(POINTED))) else { return false };
                let fresh = |n: &(u64, Option<bool>)| pass.saturating_sub(n.0) <= 2;
                let lead_seen = lead.as_deref().and_then(|l| m.get(l)).filter(|e| fresh(e)).and_then(|e| e.1) == Some(true);
                // the first, in the step's order, of the other controls drawn and cut
                let first = m.iter().filter(|(n, e)| fresh(e) && e.1 == Some(false) && Some(n.as_str()) != lead.as_deref()).filter_map(|(n, _)| pointed.iter().position(|q| names(q, n)).map(|i| (i, n.clone()))).min();
                lead_seen && first.is_none_or(|(_, n)| n == name) && !d.get_temp::<Vec<(String, i32)>>(given_up).is_some_and(|g| g.contains(key))
            })
        });
        if let (true, Some(key), Some((id, _))) = (go, key, hit) {
            if let Some(resp) = ctx.read_response(id) {
                resp.scroll_to_me(None);
                ctx.data_mut(|d| d.insert_temp(last_extra, (pass, key)));
            }
        }
    }
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<std::collections::HashMap<String, (u64, Option<bool>)>>(egui::Id::new(SEEN)).insert(name.to_string(), (pass, seen));
    });
}

/// The marks the step up names (as of the last frame).
pub fn pointed(ctx: &egui::Context) -> Vec<String> {
    ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new(POINTED))).unwrap_or_default()
}

/// Whether a lesson step is up (as of the last frame), pointing at something or not.
pub fn pointing(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new(POINTED))).is_some()
}

const LINKS: &str = "wf_lesson_links";
pub const ASK: &str = "wf_start_lesson";
/// Id, title and what it is about of every lesson, for the command search.
pub const TITLES: &str = "wf_lesson_titles";

/// The lessons that teach each tool, for its «Справочник» card: (tool id, lesson id, lesson title).
pub fn links(ctx: &egui::Context) -> Vec<(String, String, String)> {
    ctx.data(|d| d.get_temp::<Vec<(String, String, String)>>(egui::Id::new(LINKS))).unwrap_or_default()
}

/// Starts a lesson by its id from anywhere in the interface.
pub fn ask(ctx: &egui::Context, id: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ASK), id.to_string()));
}

/// Where a lesson is on its way: «шаг 2 из 5», counting only the steps this build has tools for.
fn place_of(lesson: &Lesson, si: usize) -> (usize, usize) {
    let shown = |s: &Step| s.available();
    (lesson.steps.iter().take(si).filter(|s| shown(s)).count() + 1, lesson.steps.iter().filter(|s| shown(s)).count())
}

fn offers_on(s: &crate::settings::Settings, cli: Option<&crate::Cli>) -> bool {
    s.lesson_offers.unwrap_or_else(|| cli.is_none_or(|c| c.control_port.is_none()))
}

/// The picker, the step card with its highlight, the end card and the offer of a lesson.
#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut l: ResMut<Lessons>,
    u: Option<Res<UiState>>,
    mut settings: ResMut<crate::settings::Settings>,
    mut actions: ResMut<Actions>,
    presets: Res<crate::foliage::Presets>,
    cli: Option<Res<crate::Cli>>,
    cam: Query<(&Camera, &GlobalTransform), With<crate::MainCam>>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if !l.migrated {
        l.migrated = true;
        if migrate(&l.list, &mut settings) {
            let _ = settings.save();
        }
    }
    // the key screen covers everything; a lesson card over it would still take clicks
    if !crate::license::ok() {
        return Ok(());
    }
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("wf_open_lessons"))).unwrap_or(false) {
        l.picker = true;
        l.ended = None;
        l.offer = None;
    }
    if let Some(id) = ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new(ASK))) {
        if let Some(i) = l.list.iter().position(|x| x.id == id) {
            start(&mut l, i, &settings, &mut actions);
        }
    }
    let links: Vec<(String, String, String)> = l.list.iter().flat_map(|x| x.guide.iter().map(move |g| (g.clone(), x.id.clone(), x.title.clone()))).collect();
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(LINKS), links));
    let titles = egui::Id::new(TITLES);
    if ctx.data(|d| d.get_temp::<std::sync::Arc<Vec<(String, String, String)>>>(titles)).is_none_or(|t| t.len() != l.list.len()) {
        let t: Vec<(String, String, String)> = l.list.iter().map(|x| (x.id.clone(), x.title.clone(), x.about.clone())).collect();
        ctx.data_mut(|d| d.insert_temp(titles, std::sync::Arc::new(t)));
    }
    if l.picker {
        picker(&ctx, &mut l, &settings, &mut actions);
    }
    if actions.ui_report.is_object() {
        // the controls the step points at that were named in the last two passes: true when fully in sight,
        // null when no widget carries the name's rect (a whole panel or group)
        let pass = ctx.cumulative_pass_nr();
        let seen = ctx.data(|d| d.get_temp::<std::collections::HashMap<String, (u64, Option<bool>)>>(egui::Id::new(SEEN))).unwrap_or_default();
        let st = l.run.as_ref().and_then(|r| {
            l.list.get(r.lesson).map(|x| {
                let ch = chapter_of(x, r.step);
                // by the step's own pointer; one with `*` is in sight when any of its rows is
                let pts = x.steps.get(r.step).map_or(&[][..], |s| &s.point[..]);
                let point: serde_json::Map<String, Value> = pts
                    .iter()
                    .filter_map(|m| {
                        let rows: Vec<Option<bool>> = seen.iter().filter(|(n, (p, _))| p + 2 >= pass && names(m, n)).map(|(_, (_, v))| *v).collect();
                        (!rows.is_empty()).then(|| (m.clone(), if rows.contains(&Some(true)) { Value::Bool(true) } else if rows.contains(&Some(false)) { Value::Bool(false) } else { Value::Null }))
                    })
                    .collect();
                serde_json::json!({"id": x.id, "step": r.step, "of": x.steps.len(), "moved": l.moved, "probes": l.probes, "ghost": l.ghost.len(), "say": x.steps.get(r.step).map(|s| crate::cmds::fill(&s.say)),
                    "point": point, "lead": lead(&ctx), "part": ch.map(|c| c.0), "parts": ch.map(|c| c.1), "part_name": ch.map(|c| c.2.to_string()), "part_at": ch.map(|c| c.3), "framed": l.fitted == Some((r.lesson, r.step)), "at": l.origin})
            })
        });
        actions.ui_report["lesson"] = st.unwrap_or(Value::Null);
        actions.ui_report["lesson_end"] = l.ended.and_then(|i| l.list.get(i)).map_or(Value::Null, |x| Value::from(x.id.clone()));
        actions.ui_report["lesson_offer"] = l.offer.as_ref().and_then(|(i, _)| l.list.get(*i)).map_or(Value::Null, |x| Value::from(x.id.clone()));
    }
    ctx.data_mut(|d| d.remove_temp::<Vec<String>>(egui::Id::new(POINTED)));
    theme::set_keep_clear(None);
    ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::new(GHOST_AT)));
    let Some(u) = u else { return Ok(()) };
    if let Some(li) = l.ended {
        end_card(&ctx, &mut l, li, &u, &settings, &mut actions);
        return Ok(());
    }
    if l.run.is_none() {
        let on = offers_on(&settings, cli.as_deref());
        offer(&ctx, &mut l, &u, &mut settings, &mut actions, on);
        return Ok(());
    }
    let Some((li, si)) = l.run.as_ref().map(|r| (r.lesson, r.step)) else { return Ok(()) };
    let Some(lesson) = l.list.get(li).cloned() else { return Ok(()) };
    let Some(step) = lesson.steps.get(si) else { return Ok(()) };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(POINTED), step.point.clone()));
    // the full layout keeps the kinds inside the folded filter block
    if !u.simple && step.point.iter().any(|m| m.starts_with("kind:")) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("wf_open_filters"), true));
    }
    // only the first pointer that is drawn is scrolled to: two pointers at the two ends of one long list would
    // pull it back and forth
    let lead = step.point.iter().find_map(|m| u.extra.rects.iter().rev().find(|(k, _, _)| names(m, k)).map(|(k, r, _)| (k.clone(), *r)));
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(LEAD), lead.as_ref().map(|x| x.0.clone())));
    let last = |name: &str| u.extra.rects.iter().rev().find(|(k, _, _)| k == name).map(|(_, r, _)| *r);
    // a button scrolled out of its card is not ringed, a half-shown one only where it shows
    let target = step.point.iter().filter(|m| last(&format!("hidden:{m}")).is_none()).find_map(|m| last(&format!("seen:{m}")).or_else(|| last(m)));
    if let Some(t) = target {        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "lesson_ring".into()));
        let k = (ctx.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
        p.rect_stroke(t.expand(3.0 + 3.0 * k), 6.0, egui::Stroke::new(2.5, theme::ACCENT), egui::StrokeKind::Outside);
        ctx.request_repaint();
    }
    if let (Ok((cam, gt)), Some(vr)) = (cam.single(), u.view_rect) {
        draw_ghost(&ctx, &l.ghost, cam, gt, vr);
    }
    let view = u.extra.marks.get("view").copied().unwrap_or(ctx.content_rect());
    let empty_kit = step.point.iter().filter_map(|m| m.strip_prefix("foliage:preset:")).find_map(|k| presets.list.iter().find(|p| p.key == k && p.models.is_empty()).map(|p| p.label));
    let now = actions.last_ui.clone();
    let (note, stray) = l.run.as_ref().map_or((None, None), |r| (r.note, r.stray.clone()));
    let (wrong, refusal) = match l.run.as_mut() {
        Some(r) => {
            let base = r.said.get_or_insert_with(|| now.clone()).clone();
            // only messages that refuse: confirmations go through the same line
            let refuses = |m: &str| {
                let m = m.to_lowercase();
                ["сначала", "нельзя", "не вышл", "нет ", " не ", "не найден", "ошибка", "только"].iter().any(|w| m.contains(w)) || m.starts_with("не ")
            };
            let refusal = now.filter(|m| Some(m) != base.as_ref() && refuses(m)).map(|m| {
                // the card says «Не вышло:» itself; a message that already starts so is not said twice
                let m = m.trim_end_matches('.');
                m.strip_prefix("Не вышло:").map_or(m, str::trim_start).to_string()
            });
            (r.wrong, refusal)
        }
        None => (None, None),
    };
    let mut skip = false;
    let mut back = false;
    let mut show = false;
    let mut stop = false;
    let mut ack = false;
    let mut again = false;
    let chapter = chapter_of(&lesson, si);
    let (at, of) = if chapter.is_some() { place_in_chapter(&lesson, si) } else { place_of(&lesson, si) };
    // the view's corner less the margins: a large interface leaves a narrow view
    let mut w = (view.width() - 50.0).min(380.0).max(160.0);
    let mut corner = (egui::Align2::LEFT_BOTTOM, egui::pos2(view.left() + 12.0, view.bottom() - 12.0));
    // a dialog the card would cover (its buttons sit low, where the card is): the card narrows to the wider
    // side of it; the frame and margins take 36 of the width
    // a modal's area is the whole window (its backdrop): the dialog itself is what its widgets cover
    let screen = ctx.content_rect();
    let modal = ctx.memory(|m| m.top_modal_layer()).and_then(|l| {
        ctx.viewport(|v| {
            v.prev_pass.widgets.get_layer(l).map(|w| w.rect).filter(|r| r.width() < screen.width() * 0.9 || r.height() < screen.height() * 0.9).reduce(|a, b| a.union(b))
        })
    }).map(|r| r.expand(12.0));
    let was = ctx.memory(|m| m.area_rect(egui::Id::new("lesson_card")));
    // a window that is not modal steps the card aside too when the step points into it: the step is worked in
    // that window, all of it («Собрать» low in the build window, the tiles under the search of «Материалы»)
    let home_of = |c: egui::Rect| egui::Rect::from_min_size(egui::pos2(view.left() + 12.0, view.bottom() - 12.0 - c.height()), egui::vec2(w + 36.0, c.height()));
    let pointed_win = was.and_then(|_| {
        let hit: Vec<egui::Rect> = u.extra.rects.iter().filter(|(k, _, _)| step.point.iter().any(|m| names(m, k))).map(|(_, r, _)| *r).collect();
        // the view and the side panels lie under everything: only a window or card over them moves the card
        ctx.viewport(|v| {
            v.prev_pass.widgets.layers().find_map(|(l, ws)| {
                (l.order != egui::Order::Background && l.id != egui::Id::new("lesson_card") && ws.iter().any(|x| hit.contains(&x.rect))).then_some(*l)
            })
        })
    }).and_then(|l| ctx.memory(|m| m.area_rect(l.id))).map(|r| r.expand(12.0));
    let blocks_panels = modal.is_some();
    let modal = modal.or(pointed_win);
    // the step's picture (the frame to draw, the ring to press) under the card in its corner: the card takes the
    // other bottom corner of the view when the picture is clear of it there
    if let (Some(g), Some(c)) = (ghost_at(&ctx), was) {
        let home = home_of(c);
        let other = egui::Rect::from_min_size(egui::pos2(view.right() - 12.0 - home.width(), home.top()), home.size());
        if g.intersects(home) && !g.intersects(other) {
            corner = (egui::Align2::RIGHT_BOTTOM, egui::pos2(view.right() - 12.0, view.bottom() - 12.0));
        }
    }
    // a small interface (1.5 on a 1280×800 window leaves about 850×530): the card keeps one line of the step and
    // its buttons, and opens in full on request; the first step of a part adds one line of which part it is
    let small = screen.height() < 600.0;
    let open_id = egui::Id::new("wf_lesson_card_open");
    // opened for this step only: the next step is short again
    let opened = ctx.data(|d| d.get_temp::<(usize, usize)>(open_id)) == Some((li, si));
    let mut compact = small && !opened;
    let mut room = view;
    let mut behind = false;
    if let (Some(m), Some(c)) = (modal, was) {
        // where the card stands when nothing is in the way, not where it stood last frame: else it would flicker
        if m.intersects(home_of(c)) {
            compact |= small;
            // the side panels are blocked by a dialog anyway: at a large interface scale the view alone leaves
            // no room beside it. Beside a window the step works in, the panels stay usable and the card keeps to
            // the view while it fits there
            let beside = |room: egui::Rect| (m.left() - room.left() - 12.0 - 36.0 - 8.0, room.right() - m.right() - 12.0 - 36.0 - 8.0);
            room = if !blocks_panels && { let (l, r) = beside(view); l.max(r) >= 160.0 } { view } else { screen };
            let (left, right) = beside(room);
            let (below, above) = (screen.bottom() - m.bottom() - 8.0, m.top() - screen.top() - 8.0);
            if right > left && right >= 160.0 {
                w = w.min(right);
                corner = (egui::Align2::RIGHT_BOTTOM, egui::pos2(room.right() - 12.0, view.bottom() - 12.0));
            } else if left >= 160.0 {
                w = w.min(left);
                corner = (egui::Align2::LEFT_BOTTOM, egui::pos2(room.left() + 12.0, view.bottom() - 12.0));
            } else if below >= c.height() {
                corner = (egui::Align2::CENTER_BOTTOM, egui::pos2(m.center().x, screen.bottom() - 4.0));
            } else if above >= c.height() {
                corner = (egui::Align2::CENTER_BOTTOM, egui::pos2(m.center().x, m.top() - 4.0));
            } else {
                // no free spot at all: the dialog wins, the card waits behind it until it closes
                room = view;
                behind = true;
            }
        }
    }
    // over a modal window too: a step can ask to close one, and «Показать» must still be pressable
    let r = egui::Area::new(egui::Id::new("lesson_card"))
        .order(if behind { egui::Order::Middle } else { egui::Order::Tooltip })
        .pivot(corner.0)
        .fixed_pos(corner.1)
        .constrain_to(room)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).corner_radius(8).inner_margin(12).stroke(egui::Stroke::new(1.0, theme::ACCENT)).show(ui, |ui| {
                ui.set_max_width(w);
                if compact {
                    let say = crate::cmds::fill(&step.say);
                    let main = say.split_once('\n').map_or(say.as_str(), |(m, _)| m);
                    if let (Some((k, n, name, _)), 1) = (&chapter, at) {
                        let h = ui.add(egui::Label::new(theme::faint(format!("Часть {k} из {n}: {name}"))).truncate());
                        theme::mark(ui.ctx(), "lesson:part", h.rect);
                    }
                    if let Some(n) = note {
                        let b = ui.add(egui::Label::new(egui::RichText::new(n).color(theme::ACCENT)).truncate());
                        theme::mark(ui.ctx(), "lesson:note", b.rect);
                    }
                    // the whole instruction shows on hover and under «…»
                    ui.add(egui::Label::new(egui::RichText::new(main).size(15.5)).truncate());
                    let why = if let Some(name) = empty_kit.as_ref() {
                        Some(format!("В наборе «{name}» пусто: найдите дерево в каталоге справа и нажмите на него."))
                    } else if let Some(w) = wrong {
                        Some(crate::cmds::fill(w))
                    } else if let Some(m) = refusal.as_ref() {
                        Some(format!("Не вышло: {m}."))
                    } else {
                        stray.as_ref().map(|m| crate::cmds::fill(&format!("Сделано «{m}» — шаг просит другое. Вернуть: {{key:edit.undo}}.")))
                    };
                    if let Some(t) = why {
                        let b = ui.add(egui::Label::new(egui::RichText::new(t).color(theme::WARN)).truncate());
                        theme::mark(ui.ctx(), "lesson:why", b.rect);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if step.done.ack {
                            let b = ui.add(egui::Button::new(egui::RichText::new("Понятно").color(theme::TEXT)).fill(theme::ACCENT_BG).stroke(egui::Stroke::new(1.0, theme::ACCENT)));
                            theme::mark(ui.ctx(), "lesson:ack", b.rect);
                            ack = b.clicked();
                        }
                        if !step.show.is_empty() {
                            let b = ui.button("Показать").on_hover_text(crate::cmds::fill("Сделать этот шаг за вас; {key:edit.undo} отменит"));
                            theme::mark(ui.ctx(), "lesson:show", b.rect);
                            show = b.clicked();
                        }
                        let b = ui.button("Пропустить");
                        theme::mark(ui.ctx(), "lesson:skip", b.rect);
                        skip = b.clicked();
                        if si > 0 {
                            let b = ui.button("Назад");
                            theme::mark(ui.ctx(), "lesson:back", b.rect);
                            back = b.clicked();
                        }
                        let b = ui.button("Закончить");
                        theme::mark(ui.ctx(), "lesson:stop", b.rect);
                        stop = b.clicked();
                        let b = ui.button("…").on_hover_text(format!("Подробнее: {} · шаг {at} из {of}", lesson.title));
                        theme::mark(ui.ctx(), "lesson:more", b.rect);
                        if b.clicked() {
                            ui.ctx().data_mut(|d| d.insert_temp(open_id, (li, si)));
                        }
                    });
                    return;
                }
                match chapter {
                    Some((k, n, name, _)) => {
                        let h = ui.label(theme::faint(format!("{} · часть {k} из {n}", lesson.title)));
                        theme::mark(ui.ctx(), "lesson:part", h.rect);
                        let h = ui.label(egui::RichText::new(format!("{name} · шаг {at} из {of}")).color(theme::ACCENT));
                        theme::mark(ui.ctx(), "lesson:part_name", h.rect);
                    }
                    None => {
                        ui.label(theme::faint(format!("{} · шаг {at} из {of}", lesson.title)));
                    }
                }
                if let Some(n) = note {
                    let b = ui.colored_label(theme::ACCENT, n);
                    theme::mark(ui.ctx(), "lesson:note", b.rect);
                }
                // the instruction, then an optional line of why on its own, quieter
                let say = crate::cmds::fill(&step.say);
                let (main, why) = say.split_once('\n').map_or((say.as_str(), None), |(m, w)| (m, Some(w)));
                ui.label(egui::RichText::new(main).size(15.5));
                if let Some(w) = why {
                    ui.label(theme::dim(w.trim()));
                }
                // why the step does not count yet, so a click that did nothing is never a dead end
                let fix = if step.show.is_empty() { "" } else { " «Показать» сделает шаг за вас." };
                if let Some(name) = empty_kit.as_ref() {
                    let b = ui.colored_label(theme::WARN, format!("В наборе «{name}» пока пусто: на этой карте нет таких растений. Найдите дерево в каталоге справа и нажмите на него — оно ляжет в кисть."));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                } else if let Some(w) = wrong {
                    let b = ui.colored_label(theme::WARN, format!("{}{fix}", crate::cmds::fill(w)));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                } else if let Some(m) = refusal.as_ref() {
                    let b = ui.colored_label(theme::WARN, format!("Не вышло: {m}.{fix}"));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                } else if let Some(m) = stray.as_ref() {
                    let b = ui.colored_label(theme::WARN, crate::cmds::fill(&format!("Сделано «{m}» — шаг просит другое. Вернуть как было: {{key:edit.undo}}.")));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                }
                ui.add_space(6.0);
                // wraps when the card steps aside from a dialog and gets narrow
                ui.horizontal_wrapped(|ui| {
                    if step.done.ack {
                        let b = ui.add(egui::Button::new(egui::RichText::new("Понятно").color(theme::TEXT)).fill(theme::ACCENT_BG).stroke(egui::Stroke::new(1.0, theme::ACCENT)));
                        theme::mark(ui.ctx(), "lesson:ack", b.rect);
                        ack = b.clicked();
                    }
                    if !step.show.is_empty() {
                        let b = ui.button("Показать").on_hover_text(crate::cmds::fill("Сделать этот шаг за вас; {key:edit.undo} отменит"));
                        theme::mark(ui.ctx(), "lesson:show", b.rect);
                        show = b.clicked();
                    }
                    let b = ui.button("Пропустить");
                    theme::mark(ui.ctx(), "lesson:skip", b.rect);
                    skip = b.clicked();
                    if si > 0 {
                        let b = ui.button("Назад");
                        theme::mark(ui.ctx(), "lesson:back", b.rect);
                        back = b.clicked();
                    }
                    let b = ui.button("Закончить");
                    theme::mark(ui.ctx(), "lesson:stop", b.rect);
                    stop = b.clicked();
                });
                ui.horizontal(|ui| {
                    let b = ui.link(theme::faint("Начать шаг заново")).on_hover_text("Отменить всё, что сделано на этом шаге, и сделать его снова");
                    theme::mark(ui.ctx(), "lesson:again", b.rect);
                    again = b.clicked();
                    if small {
                        let b = ui.link(theme::faint("Свернуть"));
                        theme::mark(ui.ctx(), "lesson:less", b.rect);
                        if b.clicked() {
                            ui.ctx().data_mut(|d| d.remove_temp::<(usize, usize)>(open_id));
                        }
                    }
                });
            });
        });
    theme::mark(&ctx, "lesson:card", r.response.rect);
    theme::set_keep_clear(Some(r.response.rect));
    // the picture of a new step: in the free part of the view (above the card, inside the side panels) or the
    // camera is moved once to bring it there, whatever the window's size
    if l.shown_since.is_none_or(|(at, _)| at != (li, si)) {
        l.shown_since = Some(((li, si), std::time::Instant::now()));
        l.begun = false;
    }
    // moving the view under a drag already started would put the work somewhere else than aimed
    let (pressed, down, at) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_down(), i.pointer.press_origin()));
    // a press on a card or window over the view (a tool's card, a row of tools) is not work on the map
    if pressed && at.is_some_and(|p| view.contains(p) && !r.response.rect.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background)) {
        l.begun = true;
    }
    // the step's own camera, a stroke or a hand being played moves the view first
    let settled = l.shown_since.is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 0.8) && l.hand.is_none() && l.stroke.is_none() && !l.begun && !down;
    if l.fitted != Some((li, si)) && settled {
        if let Some(g) = ghost_at(&ctx) {
            let c = r.response.rect;
            // the card, the tool cards over the view («Дорога по точкам», «Создать воду»), the keys and the open
            // tool column (it stays up while the step names one of its tools) are taken out of the view; the
            // largest part left is where the picture goes. The card's own corner counts as taken too: a card
            // moved aside for the picture comes back once the picture is clear of its corner, and would then
            // stand on a picture fitted only around where it was
            let home = egui::Rect::from_min_size(egui::pos2(view.left() + 12.0, view.bottom() - 12.0 - c.height()), c.size());
            let over: Vec<egui::Rect> = [c, home]
                .into_iter()
                .chain(u.extra.rects.iter().filter(|(k, _, _)| {
                    let k: &str = k;
                    k == "shape:card" || k == "water:card" || k == "keys:panel" || k.starts_with("group:row:") || k.starts_with("daylight:")
                }).map(|(_, r, _)| *r))
                .collect();
            let free = free_part(view.shrink(12.0), &over);
            if free.contains_rect(g) {
                l.fitted = Some((li, si));
            } else {
                l.fit_req = Some((g, free, ctx.content_rect()));
            }
        }
    }
    if show {
        l.show_req = Some(step.show.clone());
    }
    if let Some(run) = l.run.as_mut() {
        if ack {
            run.ack = true;
        }
        if skip {
            run.step += 1;
            run.held = None;
            run.said = None;
            run.ack = false;
            run.note = None;
            run.stray = None;
        }
    }
    if back {
        l.go = Some(Go::Back);
    } else if again {
        l.go = Some(Go::Again);
    }
    if stop {
        l.run = None;
        // the practice map keeps what was done, so the lesson picks up from here; then it closes
        actions.push(Action::Save { path: None });
        actions.push(Action::Tabs(crate::tabs::TabsReq::LessonOver));
    }
    Ok(())
}

/// The step's picture over the 3D view, under the panels: a see-through fill and dashed edges for what is
/// to be made, a solid arrow for the drag, a pulsing ring where to press.
fn draw_ghost(ctx: &egui::Context, ghost: &[Ghost], cam: &Camera, gt: &GlobalTransform, vr: egui::Rect) {
    if ghost.is_empty() {
        return;
    }
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((vr.min.to_vec2() / zoom).to_pos2(), (vr.max.to_vec2() / zoom).to_pos2());
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("lesson_ghost"))).with_clip_rect(view);
    let k = (ctx.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
    let col = theme::ACCENT;
    let soft = egui::Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 64);
    let mut shown = 0;
    let mut at = egui::Rect::NOTHING;
    for gh in ghost {
        if gh.kind == GhostKind::Swipe {
            at = at.union(egui::Rect::from_center_size(view.center() - egui::vec2(0.0, view.height() * 0.12), egui::vec2(240.0, 240.0)));
            let Some(d) = gh.pts.first().map(|d| egui::vec2(d[0] as f32, d[1] as f32).normalized()).filter(|d| d.is_finite()) else { continue };
            let c = view.center() - egui::vec2(0.0, view.height() * 0.12);
            // the arrow slides along its way, so it reads as a motion of the hand
            let run = 70.0 + 40.0 * k;
            let (a, b) = (c - d * run, c + d * run);
            p.add(egui::Shape::line_segment([a, b], egui::Stroke::new(5.0, col)));
            let n = egui::vec2(-d.y, d.x);
            p.add(egui::Shape::convex_polygon(vec![b + d * 6.0, b - d * 20.0 + n * 13.0, b - d * 20.0 - n * 13.0], col, egui::Stroke::NONE));
            p.circle_filled(a, 7.0, col);
            shown += 1;
            continue;
        }
        let Some(pts): Option<Vec<egui::Pos2>> = gh.pts.iter().map(|q| cam.world_to_viewport(gt, Vec3::from_array(crate::scene::to_bevy(*q))).ok().map(|s| egui::pos2(s.x / zoom, s.y / zoom))).collect() else { continue };
        shown += 1;
        // the ring's circle and an arrow's head reach past their points
        at = at.union(egui::Rect::from_points(&pts).expand(if gh.kind == GhostKind::Ring { 20.0 } else { 8.0 }));
        match gh.kind {
            GhostKind::Fill => {
                let hull = hull(&pts);
                if hull.len() >= 3 {
                    p.add(egui::Shape::convex_polygon(hull.clone(), soft, egui::Stroke::NONE));
                    p.add(egui::Shape::closed_line(hull, egui::Stroke::new(1.5, col.gamma_multiply(0.7))));
                }
            }
            GhostKind::Line => {
                p.extend(egui::Shape::dashed_line(&pts, egui::Stroke::new(1.5, col.gamma_multiply(0.8)), 7.0, 5.0));
            }
            GhostKind::Arrow => {
                let stroke = egui::Stroke::new(3.0, col);
                p.add(egui::Shape::line(pts.clone(), stroke));
                if let [.., a, b] = pts.as_slice() {
                    let d = (*b - *a).normalized();
                    if d.is_finite() {
                        let n = egui::vec2(-d.y, d.x);
                        p.add(egui::Shape::convex_polygon(vec![*b, *b - d * 16.0 + n * 8.0, *b - d * 16.0 - n * 8.0], col, egui::Stroke::NONE));
                    }
                }
                if let Some(a) = pts.first() {
                    p.circle_filled(*a, 5.0, col);
                }
            }
            GhostKind::Ring => {
                if let Some(c) = pts.first() {
                    p.circle_stroke(*c, 14.0 + 5.0 * k, egui::Stroke::new(2.5, col));
                    p.circle_filled(*c, 4.0, col);
                }
            }
            GhostKind::Swipe => {}
        }
    }
    if shown > 0 {
        theme::mark(ctx, "lesson:ghost", view);
        // where the picture lies on screen: the card and the keys stand clear of it, and checks ask for it
        theme::mark(ctx, "lesson:ghost_at", at);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(GHOST_AT), at));
        crate::ui::keypanel::claim(ctx, "lesson picture", Some(at));
        ctx.request_repaint();
    } else {
        ctx.data_mut(|d| d.remove::<egui::Rect>(egui::Id::new(GHOST_AT)));
        crate::ui::keypanel::claim(ctx, "lesson picture", None);
    }
}

const GHOST_AT: &str = "wf_lesson_ghost_at";

/// The largest rectangle of `view` clear of every rect of `over`: each one cuts the free parts it lies on into
/// the strips above, below, left and right of it.
fn free_part(view: egui::Rect, over: &[egui::Rect]) -> egui::Rect {
    let mut parts = vec![view];
    for o in over.iter().map(|o| o.expand(8.0)) {
        let mut next = Vec::new();
        for p in parts {
            if !p.intersects(o) {
                next.push(p);
                continue;
            }
            next.extend([
                egui::Rect::from_min_max(p.min, egui::pos2(p.max.x, o.min.y)),
                egui::Rect::from_min_max(egui::pos2(p.min.x, o.max.y), p.max),
                egui::Rect::from_min_max(p.min, egui::pos2(o.min.x, p.max.y)),
                egui::Rect::from_min_max(egui::pos2(o.max.x, p.min.y), p.max),
            ].into_iter().filter(|r| r.width() >= 60.0 && r.height() >= 60.0));
        }
        parts = next;
    }
    parts.into_iter().max_by(|a, b| a.area().total_cmp(&b.area())).unwrap_or(view)
}

/// Where the step's picture lay on screen last frame, while a lesson draws one.
pub fn ghost_at(ctx: &egui::Context) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(GHOST_AT)))
}

/// Convex hull of screen points, counter-clockwise.
fn hull(pts: &[egui::Pos2]) -> Vec<egui::Pos2> {
    let mut v: Vec<egui::Pos2> = pts.to_vec();
    v.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    v.dedup();
    if v.len() < 3 {
        return v;
    }
    let cross = |o: egui::Pos2, a: egui::Pos2, b: egui::Pos2| (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
    let mut h: Vec<egui::Pos2> = Vec::new();
    for pass in 0..2 {
        let start = h.len();
        let it: Box<dyn Iterator<Item = &egui::Pos2>> = if pass == 0 { Box::new(v.iter()) } else { Box::new(v.iter().rev()) };
        for &q in it {
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], q) <= 0.0 {
                h.pop();
            }
            h.push(q);
        }
        h.pop();
    }
    h
}

/// A small card at the bottom left of the view, where the step card goes.
fn corner_card<R>(ctx: &egui::Context, u: &UiState, id: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    let view = u.extra.marks.get("view").copied().unwrap_or(ctx.content_rect());
    let r = egui::Area::new(egui::Id::new(id))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(view.left() + 12.0, view.bottom() - 12.0))
        .constrain_to(view)
        .show(ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).corner_radius(8).inner_margin(12).stroke(egui::Stroke::new(1.0, theme::ACCENT)).show(ui, |ui| {
                ui.set_max_width((view.width() - 50.0).min(400.0).max(160.0));
                add(ui)
            })
        });
    egui::InnerResponse::new(r.inner.inner, r.response)
}

fn strong_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(egui::RichText::new(text).color(theme::TEXT)).fill(theme::ACCENT_BG).stroke(egui::Stroke::new(1.0, theme::ACCENT)))
}

/// What the lesson taught, its cards in «Справочник» and the lesson to take next.
fn end_card(ctx: &egui::Context, l: &mut Lessons, li: usize, u: &UiState, settings: &crate::settings::Settings, actions: &mut Actions) {
    let Some(lesson) = l.list.get(li).cloned() else {
        l.ended = None;
        return;
    };
    let next = lesson.next.as_ref().and_then(|n| l.list.iter().position(|x| &x.id == n));
    let titles = crate::ui::guide::items();
    let mut go_next = false;
    let mut close = false;
    let mut guide = None;
    let r = corner_card(ctx, u, "lesson_end", |ui| {
        ui.label(egui::RichText::new(format!("Урок «{}» пройден", lesson.title)).size(15.5).color(theme::ACCENT));
        if !lesson.learned.is_empty() {
            ui.add_space(4.0);
            ui.label(theme::dim("Теперь вы умеете:"));
            for line in &lesson.learned {
                ui.horizontal_top(|ui| {
                    ui.label(egui::RichText::new("•").color(theme::ACCENT));
                    ui.add(egui::Label::new(crate::cmds::fill(line)).wrap());
                });
            }
        }
        let cards: Vec<(&str, &str)> = lesson.guide.iter().filter_map(|g| titles.iter().find(|it| it.id == g).map(|it| (it.id, it.label))).collect();
        if !cards.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::dim("В справочнике:"));
                for (id, label) in cards {
                    let b = ui.link(label).on_hover_text(crate::cmds::fill("Открыть карточку этого инструмента в «Справочнике» ({key:view.help})"));
                    theme::mark(ui.ctx(), format!("lesson:guide:{id}"), b.rect);
                    if b.clicked() {
                        guide = Some(label.to_string());
                    }
                }
            });
        }
        ui.add_space(8.0);
        // a long next title fills a narrow card: «Закрыть» goes to the next line, not past the card's edge
        ui.horizontal_wrapped(|ui| {
            if let Some(n) = next.and_then(|n| l.list.get(n)) {
                let b = strong_button(ui, &format!("Дальше: «{}»", n.title)).on_hover_text(format!("{} — около {} мин", n.about, n.minutes.max(1)));
                theme::mark(ui.ctx(), "lesson:next", b.rect);
                go_next = b.clicked();
            } else {
                ui.label(theme::dim("Это последний урок."));
            }
            let b = ui.button("Закрыть");
            theme::mark(ui.ctx(), "lesson:end_close", b.rect);
            close = b.clicked();
        });
    });
    theme::mark(ctx, "lesson:end", r.response.rect);
    if let Some(q) = guide {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("wf_guide_query"), crate::lang::tr(&q).into_owned());
            d.insert_temp(egui::Id::new("wf_open_guide"), true);
        });
    }
    if close {
        l.ended = None;
        actions.push(Action::Save { path: None });
        actions.push(Action::Tabs(crate::tabs::TabsReq::LessonOver));
    }
    if go_next {
        if let Some(n) = next {
            // saved, the finished map leaves nothing behind when the next lesson's map takes its place
            actions.push(Action::Save { path: None });
            start(l, n, settings, actions);
        }
    }
}

/// «Показать, как этим пользоваться?» the first time a tool a lesson teaches is taken, and on the very first
/// start an offer of the first lesson.
fn offer(ctx: &egui::Context, l: &mut Lessons, u: &UiState, s: &mut crate::settings::Settings, actions: &mut Actions, on: bool) {
    if l.pending.is_some() || l.picker || !u.extra.marks.contains_key("view") {
        l.offer = None;
        return;
    }
    let row = u.tg.held_row().map(str::to_string);
    if l.offer.is_none() {
        // a run without offers (the control port) leaves the first-start offer for a real start
        if !s.tour_done && on {
            s.tour_done = true;
            let _ = s.save();
            if l.list.first().is_some_and(|x| !s.lessons.get(&x.id).is_some_and(|p| p.finished)) {
                l.offer = Some((0, String::new()));
            }
        } else if let Some(r) = row.as_ref().filter(|r| on && !s.lessons_offered.contains(r)) {
            let found = l.list.iter().position(|x| x.tools.contains(r) && !s.lessons.get(&x.id).is_some_and(|p| p.finished));
            if let Some(i) = found {
                // offered once for all the tools of that lesson
                for t in &l.list[i].tools {
                    if !s.lessons_offered.contains(t) {
                        s.lessons_offered.push(t.clone());
                    }
                }
                let _ = s.save();
                l.offer = Some((i, r.clone()));
            }
        }
    }
    let Some((li, for_row)) = l.offer.clone() else { return };
    // a tool's offer goes when the tool is put down
    if !for_row.is_empty() && row.as_deref() != Some(for_row.as_str()) {
        l.offer = None;
        return;
    }
    let Some(lesson) = l.list.get(li).cloned() else {
        l.offer = None;
        return;
    };
    let first = for_row.is_empty();
    let (mut yes, mut no, mut never) = (false, false, false);
    let r = corner_card(ctx, u, "lesson_offer", |ui| {
        if first {
            ui.label(egui::RichText::new("Впервые в редакторе?").size(15.5));
            ui.add(egui::Label::new(format!("Короткий урок «{}» покажет, как осмотреться: около {} мин, на отдельной карте.", lesson.title, lesson.minutes.max(1))).wrap());
        } else {
            ui.label(egui::RichText::new("Показать, как этим пользоваться?").size(15.5));
            ui.add(egui::Label::new(theme::dim(format!("Урок «{}»: около {} мин, на отдельной карте. Эта карта останется как есть.", lesson.title, lesson.minutes.max(1)))).wrap());
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = strong_button(ui, if first { "Начать урок" } else { "Показать" });
            theme::mark(ui.ctx(), "lesson:offer:yes", b.rect);
            yes = b.clicked();
            let b = ui.button("Не сейчас");
            theme::mark(ui.ctx(), "lesson:offer:no", b.rect);
            no = b.clicked();
            if !first {
                let b = ui.link(theme::faint("Больше не предлагать")).on_hover_text("Уроки останутся в «Обучении» наверху; включить снова — в настройках");
                theme::mark(ui.ctx(), "lesson:offer:never", b.rect);
                never = b.clicked();
            }
        });
    });
    theme::mark(ctx, "lesson:offer", r.response.rect);
    if never {
        s.lesson_offers = Some(false);
        let _ = s.save();
    }
    if no || never {
        l.offer = None;
    }
    if yes {
        start(l, li, s, actions);
    }
}

const TILE: egui::Vec2 = egui::vec2(300.0, 100.0);

/// The list cut into runs of lessons of the same part, in list order.
fn runs_of_parts(list: &[Lesson]) -> Vec<(String, std::ops::Range<usize>)> {
    let mut out: Vec<(String, std::ops::Range<usize>)> = Vec::new();
    for (i, x) in list.iter().enumerate() {
        match out.last_mut() {
            Some((p, r)) if *p == x.part => r.end = i + 1,
            _ => out.push((x.part.clone(), i..i + 1)),
        }
    }
    out
}

fn picker(ctx: &egui::Context, l: &mut Lessons, settings: &crate::settings::Settings, actions: &mut Actions) {
    let mut open = true;
    let mut pick = None;
    let r = egui::Window::new("Обучение").open(&mut open).collapsible(false).resizable(false).default_width(640.0).order(egui::Order::Foreground).constrain_to(ctx.content_rect()).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        let going_on = !l.here && on_learning_map(l, settings);
        let on = if l.here { "на этой карте" } else if going_on && !l.clean { "на открытой учебной карте, рядом с тем, что уже построено" } else { "на своей учебной карте" };
        ui.label(theme::dim(format!("Каждый урок — одна тема по частям, {on}. Шаг засчитывается сам, когда вы его сделали; после любой части урок можно оставить и продолжить потом.")));
        if going_on {
            let r = ui.checkbox(&mut l.clean, "Начать на чистой карте");
            theme::mark(ui.ctx(), "lesson:clean", r.rect);
        }
        ui.add_space(8.0);
        let room = (ctx.content_rect().height() - 220.0).max(200.0);
        // all the tiles when the screen has room: a window grows to its content only a little each frame
        let parts = runs_of_parts(&l.list);
        let need = parts.iter().map(|(_, r)| r.len().div_ceil(2) as f32 * (TILE.y + 10.0) + 28.0).sum::<f32>();
        egui::ScrollArea::vertical().id_salt("lesson_list").max_height(room).min_scrolled_height(need.min(room)).show(ui, |ui| {
            theme::mark(ui.ctx(), "lesson:list", ui.clip_rect());
            // two tiles a row: a scroll area shrinks to its content, and wrapped tiles would stand in one column
            ui.set_width(2.0 * TILE.x + 10.0);
            for (part, run) in &parts {
            if !part.is_empty() {
                ui.add_space(4.0);
                let h = ui.label(egui::RichText::new(part.as_str()).size(14.0).color(theme::ACCENT));
                theme::mark(ui.ctx(), format!("lesson:part:{part}"), h.rect);
            }
            ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            for (i, x) in run.clone().map(|i| (i, &l.list[i])) {
                let ready = !x.steps.is_empty();
                let p = settings.lessons.get(&x.id);
                let state = match p {
                    _ if !ready => "готовится".to_string(),
                    Some(p) if p.finished => "пройден".to_string(),
                    Some(p) if p.step > 0 => match chapter_of(x, p.step) {
                        Some((k, n, _, _)) => format!("продолжить: часть {k} из {n}"),
                        None => {
                            let (at, of) = place_of(x, p.step);
                            format!("продолжить: шаг {at} из {of}")
                        }
                    },
                    _ => format!("около {} мин", x.minutes.max(1)),
                };
                let (rect, resp) = ui.allocate_exact_size(TILE, if ready { egui::Sense::click() } else { egui::Sense::hover() });
                let hov = resp.hovered() && ready;
                let pa = ui.painter();
                pa.rect(rect, 8, if hov { theme::SURFACE } else { theme::PANEL }, egui::Stroke::new(1.0, if hov { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
                let col = if ready { theme::TEXT } else { theme::TEXT_DIM };
                // the picture sits in a square on the left; the text starts after it
                let left = match crate::icons::Icon::from_id(&x.picture) {
                    Some(icon) => {
                        let sq = egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0), egui::vec2(48.0, 48.0));
                        pa.rect_filled(sq, 8, theme::SURFACE);
                        crate::icons::paint_vector(pa, sq.shrink(10.0), icon, if hov { theme::ACCENT } else { col });
                        theme::mark(ui.ctx(), format!("lesson:picture:{}", x.id), sq);
                        70.0
                    }
                    None => 14.0,
                };
                let title = ui.painter().layout(format!("{}. {}", i + 1, x.title), egui::FontId::proportional(15.5), col, rect.width() - left - 14.0);
                let th = title.size().y;
                pa.galley(rect.min + egui::vec2(left, 10.0), title, col);
                // the description stops above the time line; what does not fit is on hover
                let rows = ((rect.height() - 14.0 - th - 26.0) / 16.0).floor().max(1.0) as usize;
                let mut job = egui::text::LayoutJob::simple(x.about.clone(), egui::FontId::proportional(12.5), theme::TEXT_DIM, rect.width() - left - 14.0);
                job.wrap.max_rows = rows;
                job.wrap.overflow_character = Some('…');
                let about = ui.painter().layout_job(job);
                let cut = about.elided;
                pa.galley(rect.min + egui::vec2(left, 14.0 + th), about, theme::TEXT_DIM);
                let resp = if cut { resp.on_hover_text(x.about.clone()) } else { resp };
                pa.text(rect.right_bottom() - egui::vec2(12.0, 10.0), egui::Align2::RIGHT_BOTTOM, &state, egui::FontId::proportional(12.0), if ready { theme::ACCENT } else { theme::TEXT_FAINT });
                theme::mark(ui.ctx(), format!("lesson:pick:{}", x.id), rect);
                if resp.clicked() && ready {
                    pick = Some(i);
                }
            }
            });
            ui.add_space(6.0);
            }
        });
        for e in &l.errors {
            ui.colored_label(theme::WARN, format!("Урок не прочитан: {e}"));
        }
    });
    if let Some(r) = r {
        theme::mark(ctx, "lesson:picker", r.response.rect);
    }
    if !open {
        l.picker = false;
        l.here = false;
        l.clean = false;
    }
    if let Some(i) = pick {
        start(l, i, settings, actions);
    }
}

pub fn add(app: &mut App) {
    app.insert_resource(load()).add_systems(Update, check.after(crate::actions::run_actions));
}

/// Progress kept across sessions.
pub type ProgressMap = BTreeMap<String, Progress>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_goes_to_the_largest_part_left_by_the_cards() {
        let r = |a: f32, b: f32, c: f32, d: f32| egui::Rect::from_min_max(egui::pos2(a, b), egui::pos2(c, d));
        let view = r(0.0, 0.0, 600.0, 600.0);
        // a tool card along the top and the lesson card in the bottom left: the strip right of the lesson card
        let free = free_part(view, &[r(40.0, 20.0, 560.0, 300.0), r(10.0, 400.0, 380.0, 590.0)]);
        assert_eq!(free, r(388.0, 308.0, 600.0, 600.0));
        assert_eq!(free_part(view, &[]), view);
    }

    #[test]
    fn the_next_lesson_goes_on_on_the_learning_map_and_never_on_ones_own() {
        let mut l = load();
        let settings = |map: &str| {
            let mut s = crate::settings::Settings::default();
            s.lessons.insert("basics".into(), Progress { step: 20, map: Some(PathBuf::from(map)), finished: true, ready: true, at: [0.0, 0.0] });
            s
        };
        let next = l.list.iter().position(|x| x.id == "home").expect("home lesson");
        // from the map of the lesson just finished: saved, and the next lesson goes on there
        l.open_map = Some(PathBuf::from("lesson_basics.vmf"));
        let mut a = Actions::new(std::time::Duration::ZERO);
        start(&mut l, next, &settings("lesson_basics.vmf"), &mut a);
        let q = a.queued();
        assert!(matches!(q.as_slice(), [Action::Save { path: None }]), "{q:?}");
        assert!(l.chain && l.leave.is_none() && l.mark.is_none());
        assert_eq!(l.pending.as_deref(), Some("home"));
        // «Начать на чистой карте»: saved first, then the new map without the question
        l.chain = false;
        l.clean = true;
        let mut a = Actions::new(std::time::Duration::ZERO);
        start(&mut l, next, &settings("lesson_basics.vmf"), &mut a);
        let q = a.queued();
        assert!(matches!(q.as_slice(), [Action::Save { path: None }, Action::NewMap(r)] if r.force), "{q:?}");
        assert!(!l.chain && !l.clean);
        assert_eq!(l.leave, Some((Some(PathBuf::from("lesson_basics.vmf")), false)));
        // from a map of one's own: nothing is saved behind the user's back, the usual question may come
        l.open_map = Some(PathBuf::from("my_map.vmf"));
        let mut a = Actions::new(std::time::Duration::ZERO);
        start(&mut l, next, &settings("lesson_basics.vmf"), &mut a);
        let q = a.queued();
        assert!(matches!(q.as_slice(), [Action::NewMap(r)] if !r.force), "{q:?}");
        assert!(!l.chain);
    }

    #[test]
    fn a_lesson_moved_on_the_map_takes_all_its_places_along() {
        let l = load();
        let home = l.list.iter().find(|x| x.id == "home").expect("home lesson");
        let moved = shifted(home, [2048.0, -512.0]);
        let (lo, hi) = footprint(home).expect("home uses the map");
        let (mlo, mhi) = footprint(&moved).expect("so does the moved one");
        assert_eq!([mlo[0] - lo[0], mlo[1] - lo[1], mhi[0] - hi[0], mhi[1] - hi[1]], [2048.0, -512.0, 2048.0, -512.0]);
        assert_eq!(moved.setup[0]["a"], serde_json::json!([2888.0, 60.0]));
        // a view goes along, its angles do not; heights stay
        let cam = moved.steps.iter().flat_map(|s| &s.begin).find_map(|r| r.get("cam")).expect("a view");
        let cam0 = home.steps.iter().flat_map(|s| &s.begin).find_map(|r| r.get("cam")).expect("a view");
        assert_eq!(cam[0][0].as_f64().unwrap() - cam0[0][0].as_f64().unwrap(), 2048.0);
        assert_eq!(cam[0][2], cam0[0][2]);
        assert_eq!(cam[1], cam0[1]);
        for (s, s0) in moved.steps.iter().zip(&home.steps) {
            if let (Some(a), Some(a0)) = (s.done.area, s0.done.area) {
                assert_eq!([a[0] - a0[0], a[1] - a0[1]], [2048.0, -512.0]);
            }
        }
    }

    #[test]
    fn built_in_lessons_hold_together() {
        let list: Vec<Lesson> = BUILT_IN.iter().map(|t| serde_json::from_str(t).expect("lesson parses")).collect();
        let tools: Vec<&str> = crate::ui::guide::items().iter().map(|it| it.id).collect();
        // the picker heads each part once: a part split in two would show up twice
        let mut seen: Vec<String> = Vec::new();
        for (p, _) in runs_of_parts(&list) {
            assert!(!p.is_empty() && !seen.contains(&p), "part «{p}» is empty or split");
            seen.push(p);
        }
        // the end cards lead through the course in the order of the list
        for w in list.windows(2) {
            assert_eq!(w[0].next.as_deref(), Some(w[1].id.as_str()), "{}: next lesson", w[0].id);
        }
        for (i, l) in list.iter().enumerate() {
            assert!(list.iter().skip(i + 1).all(|x| x.id != l.id), "{}: id twice", l.id);
            assert!(!l.steps.is_empty() && !l.learned.is_empty(), "{}: steps and what was learned", l.id);
            if let Some(n) = &l.next {
                assert!(list.iter().any(|x| &x.id == n), "{}: next lesson {n} is not there", l.id);
            }
            for id in l.guide.iter().chain(&l.tools) {
                assert!(tools.contains(&id.as_str()), "{}: no tool {id}", l.id);
            }
            for s in &l.steps {
                assert!(!s.say.is_empty(), "{}: a step says nothing", l.id);
                if let Some(r) = &s.done.row {
                    assert!(tools.contains(&r.as_str()), "{}: no tool row {r}", l.id);
                }
                for v in s.show.iter().chain(&l.setup).chain(&s.begin) {
                    assert!(v.get("cmd").and_then(|c| c.as_str()).is_some(), "{}: a request without cmd", l.id);
                }
                assert!(s.chapter.is_some() || s.begin.is_empty(), "{}: `begin` on a step that opens no part", l.id);
                // `moved` counts only what the step found there, `fresh` only what it did not: never both
                assert!(!(s.done.fresh && s.done.moved.is_some()), "{}: `fresh` with `moved` can never hold", l.id);
            }
            // a long lesson goes in parts that each have something to do, the first one from its first step
            if l.steps.len() > 8 {
                assert!(l.steps[0].chapter.is_some(), "{}: long, but the first step opens no part", l.id);
                let starts: Vec<usize> = l.steps.iter().enumerate().filter(|(_, s)| s.chapter.is_some()).map(|(i, _)| i).collect();
                assert!(starts.len() >= 2, "{}: one part only", l.id);
                for w in starts.windows(2) {
                    assert!(l.steps[w[0]..w[1]].iter().any(|s| s.available()), "{}: an empty part at step {}", l.id, w[0] + 1);
                }
            }
            assert!(l.steps.len() <= 24, "{}: {} steps is too long for one sitting", l.id, l.steps.len());
        }
        // nothing of the old course is lost: every old lesson lives in exactly one new one
        for old in OLD_IDS {
            let n = list.iter().filter(|l| l.replaces.iter().any(|r| r == old)).count();
            assert_eq!(n, 1, "old lesson {old} is taken in by {n} lessons");
            assert!(list.iter().all(|l| l.id != *old), "old id {old} reused: its saved step numbers would point into another lesson");
        }
        assert!(list.len() <= 9, "{} lessons", list.len());
    }

    fn lesson(id: &str, steps: &[(Option<&str>, Option<&str>)]) -> Lesson {
        let steps: Vec<Value> = steps.iter().map(|(c, needs)| serde_json::json!({"say": "x", "done": {"ack": true}, "chapter": c, "needs": needs})).collect();
        serde_json::from_value(serde_json::json!({"id": id, "title": "t", "steps": steps})).unwrap()
    }

    #[test]
    fn parts_count_their_own_steps() {
        let l = lesson("a", &[(Some("Один"), None), (None, None), (Some("Два"), None), (None, Some("no.such.tool")), (None, None)]);
        assert_eq!(chapter_of(&l, 0).map(|c| (c.0, c.1, c.2, c.3)), Some((1, 2, "Один", 0)));
        assert_eq!(chapter_of(&l, 1).map(|c| c.0), Some(1));
        assert_eq!(chapter_of(&l, 4).map(|c| (c.0, c.3)), Some((2, 2)));
        assert_eq!(place_in_chapter(&l, 1), (2, 2));
        // a step this build has no tool for is not counted
        assert_eq!(place_in_chapter(&l, 4), (2, 2));
        let flat = lesson("b", &[(None, None), (None, None)]);
        assert!(chapter_of(&flat, 1).is_none());
    }

    #[test]
    fn old_records_finish_a_lesson_only_when_all_were_finished() {
        let mut list = vec![lesson("big", &[(Some("x"), None)]), lesson("other", &[(Some("x"), None)])];
        list[0].replaces = vec!["a".into(), "b".into()];
        list[1].replaces = vec!["c".into()];
        let mut s = crate::settings::Settings::default();
        let done = Progress { step: 0, map: None, finished: true, ready: true, at: [0.0, 0.0] };
        s.lessons.insert("a".into(), done.clone());
        s.lessons.insert("b".into(), done.clone());
        s.lessons.insert("c".into(), Progress { step: 2, map: None, finished: false, ready: true, at: [0.0, 0.0] });
        assert!(migrate(&list, &mut s));
        assert!(s.lessons.get("big").is_some_and(|p| p.finished && p.step == 0));
        assert!(!s.lessons.contains_key("other"), "half done is not done");
        // a record of the new lesson's own is never overwritten
        s.lessons.insert("other".into(), Progress { step: 3, map: None, finished: false, ready: true, at: [0.0, 0.0] });
        s.lessons.insert("c".into(), done);
        assert!(!migrate(&list, &mut s));
        assert_eq!(s.lessons.get("other").map(|p| p.step), Some(3));
    }
}
