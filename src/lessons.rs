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
    include_str!("../assets/lessons/house.json"),
    include_str!("../assets/lessons/castle.json"),
    include_str!("../assets/lessons/nature.json"),
    include_str!("../assets/lessons/blocks.json"),
    include_str!("../assets/lessons/door.json"),
];

#[derive(Deserialize, Clone, Debug)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub minutes: u32,
    /// Picture on the tile: an icon name from the editor's set.
    #[serde(default)]
    pub picture: String,
    #[serde(default)]
    pub map: MapSpec,
    #[serde(default)]
    pub steps: Vec<Step>,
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
    #[serde(default = "one")]
    pub n: usize,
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
    let mut out = Vec::new();
    for w in parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")) {
        let (Some(a), Some(b), Some(base)) = (v2(w.get("a")), v2(w.get("b")), w.get("base").and_then(|x| x.as_f64())) else { continue };
        let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-6);
        for o in w.get("ops").and_then(|o| o.as_array()).into_iter().flatten() {
            if o.get("kind").and_then(|k| k.as_str()) != Some("door") {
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

fn one() -> usize {
    1
}

/// Where each lesson stopped, kept in the settings: the step and the map it runs on.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub step: usize,
    pub map: Option<PathBuf>,
    pub finished: bool,
}

#[derive(Resource, Default)]
pub struct Lessons {
    pub list: Vec<Lesson>,
    /// Problems reading lesson files, shown in the picker.
    pub errors: Vec<String>,
    pub picker: bool,
    pub run: Option<Run>,
    /// A lesson waiting for its map to open.
    pub pending: Option<String>,
    /// The picker was opened from «С чего начать» on an empty map: the lesson runs on that map.
    pub here: bool,
    /// «Показать» was pressed: the step's requests, resolved against the map before they run.
    show_req: Option<Vec<Value>>,
    /// A ground stroke being shown: the request, when its phase began, the phase, how long its input runs (s).
    stroke: Option<(Value, std::time::Instant, u8, f32)>,
    /// Ground heights per patch when the current step began: `rise` and `dig` count from these, since a new
    /// map's ground need not lie on the brush faces.
    ground0: Option<((usize, usize), Vec<Vec<f64>>, Vec<Vec<f64>>)>,
    /// Since the step began: most the ground rose, sank, and most a blend alpha moved (shown to checks).
    moved: [f64; 3],
    /// The step the work mode was last switched for: once per step, so a user who leaves the mode keeps it.
    mode_for: Option<(usize, usize)>,
}

/// Per patch: vertex heights and blend alphas.
fn ground_now(world: &World) -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
    world.get_resource::<crate::terrain::Terrain>().map_or_else(Default::default, |t| t.patches.iter().map(|p| (p.pos.iter().map(|q| q[2]).collect(), p.alpha.clone())).unzip())
}

impl Lessons {
    /// A lesson is on screen or about to start.
    pub fn active(&self) -> bool {
        self.run.is_some() || self.pending.is_some() || self.picker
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
    l
}

/// Whether the step's condition holds now.
fn holds(world: &mut World, d: &Done) -> bool {
    let n = d.n.max(1);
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
        if !world.resource::<UiState>().extra.rects.iter().any(|(k, _, _)| k == m) {
            return false;
        }
    }
    if let Some(lab) = &d.label {
        let c = world.get_resource::<crate::editor::History>().map_or(0, |h| h.undo.iter().filter(|g| g.label == *lab).count());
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
            let c = parts.iter().filter(|p| p.get("kind").and_then(|x| x.as_str()) == Some(k.as_str())).filter(|p| !d.ground || part_ok(world, p, &parts)).filter(|p| !d.to_door || stair_to_door(p, &parts)).count();
            if c < n {
                return false;
            }
        }
        if let Some(k) = &d.opening {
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
    if d.model.is_some() || d.class.is_some() {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        let hits: Vec<[f64; 3]> = ed
            .doc
            .points()
            .filter(|(_, e)| d.class.as_ref().is_none_or(|c| e.class().eq_ignore_ascii_case(c)))
            .filter(|(_, e)| d.model.as_ref().is_none_or(|m| e.get("model").is_some_and(|x| { let x = x.to_lowercase(); m.split('|').any(|w| x.contains(&w.to_lowercase())) })))
            .filter_map(|(_, e)| e.vec3("origin").map(|o| [o[0] as f64, o[1] as f64, o[2] as f64]))
            .collect();
        // a model's origin is at or a little under its foot: well above the ground it is hanging
        let c = hits.iter().filter(|o| !d.ground || rests(world, o[2], &[[o[0], o[1]]])).count();
        if c < n {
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

/// A lesson file cannot know the ids the map will give its walls, so an opening is asked for by a point
/// `near` the wall: the nearest built wall takes it, at the foot of that point along the wall.
fn resolve(world: &mut World, mut v: Value) -> Value {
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
    // a block asked for `ground`: its box heights count from the ground under its middle (a hill, a plateau)
    if v.get("cmd").and_then(|c| c.as_str()) == Some("brush") && v.get("ground").and_then(|g| g.as_bool()) == Some(true) {
        let get = |k: &str| v.get(k).and_then(|x| serde_json::from_value::<[f64; 3]>(x.clone()).ok());
        if let (Some(lo), Some(hi)) = (get("lo"), get("hi")) {
            let z = ground_at(world, (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0).unwrap_or(0.0).round();
            if let Some(o) = v.as_object_mut() {
                o.insert("lo".into(), serde_json::json!([lo[0], lo[1], lo[2] + z]));
                o.insert("hi".into(), serde_json::json!([hi[0], hi[1], hi[2] + z]));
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

/// A step that needs a tool of another work mode switches there by itself, once.
fn follow_mode(world: &mut World, at: (usize, usize), d: &Done) {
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
    let fits_row = d.row.as_deref().is_none_or(|r| modes::tools(cur, false).iter().any(|t| t.id == r));
    if fits_group && fits_row {
        return;
    }
    let home = match (d.row.as_deref(), group) {
        (Some(r), _) => modes::MODES.iter().find(|m| m.mode != Mode::All && modes::tools(m.mode, false).iter().any(|t| t.id == r)).map(|m| m.mode),
        (None, Some(g)) => modes::home_of_group(g),
        _ => None,
    };
    world.resource_mut::<UiState>().mode_req = Some(home.unwrap_or(Mode::All));
}

/// Starts a pending lesson once its map is open, and moves a running one on when its step is done.
pub fn check(world: &mut World) {
    drive_stroke(world);
    if let Some(reqs) = world.resource_mut::<Lessons>().show_req.take() {
        for v in reqs {
            if v.get("cmd").and_then(|c| c.as_str()) == Some("stroke") {
                begin_stroke(world, v);
                continue;
            }
            let v = resolve(world, v);
            match serde_json::from_value::<Action>(v) {
                Ok(a) => world.resource_mut::<Actions>().push(a),
                Err(e) => crate::wlog!("урок: шаг не показать: {e}"),
            }
        }
    }
    let open = crate::app::has_map(world) && !world.resource::<Session>().start;
    let pending = world.resource::<Lessons>().pending.clone();
    if let Some(id) = pending {
        if open && world.get_resource::<crate::editor::Editor>().is_some() {
            let mut l = world.resource_mut::<Lessons>();
            l.pending = None;
            if let Some(i) = l.list.iter().position(|x| x.id == id) {
                let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
                let step = world.resource::<crate::settings::Settings>().lessons.get(&id).filter(|p| p.map == map && !p.finished).map_or(0, |p| p.step);
                world.resource_mut::<Lessons>().run = Some(Run { lesson: i, step, held: None, said: None, wrong: None });
                save_progress(world);
            }
        }
        return;
    }
    let Some((li, si)) = world.resource::<Lessons>().run.as_ref().map(|r| (r.lesson, r.step)) else { return };
    if !open {
        world.resource_mut::<Lessons>().run = None;
        return;
    }
    let Some(step) = world.resource::<Lessons>().list.get(li).and_then(|l| l.steps.get(si)).cloned() else {
        finish(world);
        return;
    };
    follow_mode(world, (li, si), &step.done);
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
    let ok = holds(world, &step.done);
    // present but misplaced: the same condition without the place holds
    let wrong = if ok {
        None
    } else if step.done.to_door && holds(world, &Done { to_door: false, ..step.done.clone() }) {
        Some("Лестница стоит, но не ведёт к двери: верх ступеней должен быть вровень с порогом, а верхний край — у двери. Ctrl+Z и тяните от земли прямо к двери.")
    } else if step.done.painted && holds(world, &Done { painted: false, ..step.done.clone() }) {
        Some("Земля почти не перекрасилась. Водите кистью по одному месту ещё, пока цвет не сменится.")
    } else if (step.done.rise.is_some() || step.done.dig.is_some()) && holds(world, &Done { rise: None, dig: None, ..step.done.clone() }) {
        Some("Земля почти не изменилась. Водите кистью туда-сюда по одному месту с зажатой кнопкой: на месте она поднимает землю только чуть-чуть.")
    } else if step.done.ground && holds(world, &Done { ground: false, ..step.done.clone() }) {
        Some("Сделано, но не на земле — висит в воздухе. Ctrl+Z и повторите на земле.")
    } else {
        None
    };
    let mut l = world.resource_mut::<Lessons>();
    let Some(r) = l.run.as_mut() else { return };
    r.wrong = wrong;
    if !ok {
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
            save_progress(world);
        }
        _ => {}
    }
}

fn finish(world: &mut World) {
    let id = {
        let l = world.resource::<Lessons>();
        l.run.as_ref().and_then(|r| l.list.get(r.lesson)).map(|x| x.id.clone())
    };
    if let Some(id) = id {
        let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
        let mut s = world.resource_mut::<crate::settings::Settings>();
        s.lessons.insert(id, Progress { step: 0, map, finished: true });
        let _ = s.save();
    }
    world.resource_mut::<Lessons>().run = None;
}

fn save_progress(world: &mut World) {
    let (id, step) = {
        let l = world.resource::<Lessons>();
        let Some(r) = l.run.as_ref() else { return };
        let Some(x) = l.list.get(r.lesson) else { return };
        (x.id.clone(), r.step)
    };
    let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
    let mut s = world.resource_mut::<crate::settings::Settings>();
    s.lessons.insert(id, Progress { step, map, finished: false });
    let _ = s.save();
}

/// Starts a lesson: a fresh map from its spec, or the map it stopped on.
pub fn start(l: &mut Lessons, i: usize, settings: &crate::settings::Settings, actions: &mut Actions) {
    let Some(x) = l.list.get(i) else { return };
    l.picker = false;
    l.pending = Some(x.id.clone());
    // the empty map that is open already is the lesson's map
    if std::mem::take(&mut l.here) {
        return;
    }
    if let Some(p) = settings.lessons.get(&x.id).filter(|p| !p.finished && p.step > 0) {
        if let Some(m) = p.map.as_ref().filter(|m| m.exists()) {
            actions.push(Action::Open { path: Some(m.clone()), fresh: false, force: false });
            return;
        }
    }
    let stamp = chrono_free_stamp();
    actions.push(Action::NewMap(crate::app::newmap::NewMapReq {
        name: format!("Урок {} {stamp}", x.title.split_whitespace().next().unwrap_or("урок")),
        size: x.map.size.clone(),
        ground: x.map.ground.clone(),
        time: x.map.time.clone(),
        ..Default::default()
    }));
}

/// Day of the month, hours and minutes from the system clock, so each lesson map gets its own folder.
fn chrono_free_stamp() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}{:02}{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

const POINTED: &str = "wf_lesson_point";

/// Whether the step of the running lesson points at this widget (as of the last frame).
pub fn points_at(ctx: &egui::Context, name: &str) -> bool {
    ctx.data(|d| d.get_temp::<Vec<String>>(egui::Id::new(POINTED))).is_some_and(|p| p.iter().any(|m| m == name))
}

/// The picker window and the step card with its highlight.
pub fn system(mut contexts: EguiContexts, mut l: ResMut<Lessons>, u: Option<Res<UiState>>, settings: Res<crate::settings::Settings>, mut actions: ResMut<Actions>, presets: Res<crate::foliage::Presets>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("wf_open_lessons"))).unwrap_or(false) {
        l.picker = true;
    }
    if l.picker {
        picker(&ctx, &mut l, &settings, &mut actions);
    }
    if actions.ui_report.is_object() {
        let st = l.run.as_ref().and_then(|r| l.list.get(r.lesson).map(|x| serde_json::json!({"id": x.id, "step": r.step, "of": x.steps.len(), "moved": l.moved})));
        actions.ui_report["lesson"] = st.unwrap_or(Value::Null);
    }
    ctx.data_mut(|d| d.remove_temp::<Vec<String>>(egui::Id::new(POINTED)));
    let Some(u) = u else { return Ok(()) };
    let Some((li, si)) = l.run.as_ref().map(|r| (r.lesson, r.step)) else { return Ok(()) };
    let Some(lesson) = l.list.get(li).cloned() else { return Ok(()) };
    let Some(step) = lesson.steps.get(si) else { return Ok(()) };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(POINTED), step.point.clone()));
    // the full layout keeps the kinds inside the folded filter block
    if !u.simple && step.point.iter().any(|m| m.starts_with("kind:")) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("wf_open_filters"), true));
    }
    let target = step.point.iter().find_map(|m| u.extra.rects.iter().rev().find(|(k, _, _)| k == m).map(|(_, r, _)| *r));
    if let Some(t) = target {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "lesson_ring".into()));
        let k = (ctx.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
        p.rect_stroke(t.expand(3.0 + 3.0 * k), 6.0, egui::Stroke::new(2.5, theme::ACCENT), egui::StrokeKind::Outside);
        ctx.request_repaint();
    }
    let view = u.extra.marks.get("view").copied().unwrap_or(ctx.content_rect());
    let empty_kit = step.point.iter().filter_map(|m| m.strip_prefix("foliage:preset:")).find_map(|k| presets.list.iter().find(|p| p.key == k && p.models.is_empty()).map(|p| p.label));
    let now = actions.last_ui.clone();
    let (wrong, refusal) = match l.run.as_mut() {
        Some(r) => {
            let base = r.said.get_or_insert_with(|| now.clone()).clone();
            // only messages that refuse: confirmations go through the same line
            let refuses = |m: &str| {
                let m = m.to_lowercase();
                ["сначала", "нельзя", "не вышл", "нет ", " не ", "не найден", "ошибка", "только"].iter().any(|w| m.contains(w)) || m.starts_with("не ")
            };
            let refusal = now.filter(|m| Some(m) != base.as_ref() && refuses(m)).map(|m| m.trim_end_matches('.').to_string());
            (r.wrong, refusal)
        }
        None => (None, None),
    };
    let mut skip = false;
    let mut back = false;
    let mut show = false;
    let mut stop = false;
    let r = egui::Area::new(egui::Id::new("lesson_card"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(view.left() + 12.0, view.bottom() - 12.0))
        .constrain_to(view)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).corner_radius(8).inner_margin(12).stroke(egui::Stroke::new(1.0, theme::ACCENT)).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.label(theme::faint(format!("{} · шаг {} из {}", lesson.title, si + 1, lesson.steps.len())));
                ui.label(egui::RichText::new(&step.say).size(15.5));
                // why the step does not count yet, so a click that did nothing is never a dead end
                let fix = if step.show.is_empty() { "" } else { " «Показать» сделает шаг за вас." };
                if let Some(name) = empty_kit.as_ref() {
                    let b = ui.colored_label(theme::WARN, format!("В наборе «{name}» пока пусто: на этой карте нет таких растений. Найдите дерево в каталоге справа и щёлкните по нему — оно ляжет в кисть."));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                } else if let Some(w) = wrong {
                    let b = ui.colored_label(theme::WARN, format!("{w}{fix}"));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                } else if let Some(m) = refusal.as_ref() {
                    let b = ui.colored_label(theme::WARN, format!("Не вышло: {m}.{fix}"));
                    theme::mark(ui.ctx(), "lesson:why", b.rect);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !step.show.is_empty() {
                        let b = ui.button("Показать").on_hover_text("Сделать этот шаг за вас; Ctrl+Z отменит");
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
            });
        });
    theme::mark(&ctx, "lesson:card", r.response.rect);
    if show {
        l.show_req = Some(step.show.clone());
    }
    if let Some(run) = l.run.as_mut() {
        if skip {
            run.step += 1;
            run.held = None;
            run.said = None;
        }
        if back {
            run.step = run.step.saturating_sub(1);
            run.held = None;
            run.said = None;
        }
    }
    if stop {
        l.run = None;
    }
    Ok(())
}

fn picker(ctx: &egui::Context, l: &mut Lessons, settings: &crate::settings::Settings, actions: &mut Actions) {
    let mut open = true;
    let mut pick = None;
    let r = egui::Window::new("Обучение").open(&mut open).collapsible(false).resizable(false).default_width(640.0).order(egui::Order::Foreground).constrain_to(ctx.content_rect()).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        let on = if l.here { "на этой карте" } else { "на новой карте" };
        ui.label(theme::dim(format!("Выберите, что построить. Урок идёт {on}; шаг засчитывается сам, когда вы его сделали.")));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            for (i, x) in l.list.iter().enumerate() {
                let ready = !x.steps.is_empty();
                let p = settings.lessons.get(&x.id);
                let state = match p {
                    _ if !ready => "готовится".to_string(),
                    Some(p) if p.finished => "пройден".to_string(),
                    Some(p) if p.step > 0 => format!("шаг {} из {}", p.step + 1, x.steps.len()),
                    _ => format!("около {} мин", x.minutes.max(1)),
                };
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(300.0, 132.0), if ready { egui::Sense::click() } else { egui::Sense::hover() });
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
                let title = ui.painter().layout(x.title.clone(), egui::FontId::proportional(15.5), col, rect.width() - left - 14.0);
                let th = title.size().y;
                pa.galley(rect.min + egui::vec2(left, 10.0), title, col);
                let about = ui.painter().layout(x.about.clone(), egui::FontId::proportional(12.5), theme::TEXT_DIM, rect.width() - left - 14.0);
                pa.galley(rect.min + egui::vec2(left, 14.0 + th), about, theme::TEXT_DIM);
                pa.text(rect.right_bottom() - egui::vec2(12.0, 10.0), egui::Align2::RIGHT_BOTTOM, &state, egui::FontId::proportional(12.0), if ready { theme::ACCENT } else { theme::TEXT_FAINT });
                theme::mark(ui.ctx(), format!("lesson:pick:{}", x.id), rect);
                if resp.clicked() && ready {
                    pick = Some(i);
                }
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
