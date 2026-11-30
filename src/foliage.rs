//! «Растения»: a paint brush for trees, bushes, grass and stones. A stroke lays the chosen models on open
//! ground inside the circle, with spacing, random turn and size and, if asked, leaning with the slope;
//! Shift erases the chosen models (or any thing) under the circle. One stroke is one undo step.
//!
//! Ground is terrain or an outdoor brush top: never water, tool textures, a roof or anything under one.

use std::collections::{BTreeMap, HashSet};

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::fmt_num;
use crate::editor::{self, Editor, Ents, ViewState};
use crate::layers::Layer;
use crate::scene::{angles_to_quat, quat_to_angles, to_bevy32, to_source};
use crate::tools::{Rng, seed_now};

/// GMod drops prop_static above this («clamping to 16384»).
pub const STATIC_LIMIT: usize = 16_384;
/// The limit the brush keeps to; WF_STATIC_LIMIT lowers it so checks can reach it without 16 000 props.
pub fn static_limit() -> usize {
    static L: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *L.get_or_init(|| std::env::var("WF_STATIC_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(STATIC_LIMIT).min(STATIC_LIMIT))
}

/// Kept free for everything else the map still needs.
pub const STATIC_RESERVE: usize = 384;
/// Anything above a sample within this height is a roof: nothing grows under it.
const ROOF_CHECK: f32 = 1024.0;
/// The steepest ground a thing is put on.
const MAX_SLOPE_DEG: f32 = 42.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Sparse,
    Medium,
    Dense,
}

impl Density {
    pub const ALL: [Density; 3] = [Density::Sparse, Density::Medium, Density::Dense];
    pub fn label(self) -> &'static str {
        match self {
            Density::Sparse => "редко",
            Density::Medium => "средне",
            Density::Dense => "густо",
        }
    }
    pub fn factor(self) -> f32 {
        match self {
            Density::Sparse => 0.45,
            Density::Medium => 1.0,
            Density::Dense => 2.2,
        }
    }
}

/// A ready-made set: which models, how far apart and how many per 100×100 units at «средне».
#[derive(Clone, Debug)]
pub struct Preset {
    pub key: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub models: Vec<String>,
    pub density: f32,
    pub spacing: f32,
    pub scale: [f32; 2],
    pub lean: bool,
    /// Where the models came from, one line for the tile: the map, a catalogue pack, the game's own.
    pub from: String,
    /// The catalogue kind tag a fitting model carries, for the «show in the catalogue» button of an empty set.
    pub kind: &'static str,
}

/// Where a set's models were found, in the order they are looked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    Map,
    Catalogue,
    Stock,
}

/// What a set wants from the catalogue: a kind, names that fit and names that do not, the largest side of the
/// model's box (no box known lets it through) and how many models.
struct Want {
    kind: &'static str,
    cat: &'static str,
    size: [f32; 2],
    fits: fn(&str) -> bool,
    skip: fn(&str) -> bool,
    n: usize,
}

fn name_of(m: &str) -> &str {
    m.rsplit('/').next().unwrap_or(m)
}

fn has(m: &str, keys: &[&str]) -> bool {
    keys.iter().any(|k| name_of(m).contains(k))
}

const STUMP: &[&str] = &["stump", "log", "dead", "fallen", "root"];
/// Trees made to hang off a cliff edge stand oddly on flat ground.
const CLIFF_TREE: &[&str] = &["cliff"];
const BUSHY: &[&str] = &["bush", "shrub", "hedge", "fern"];
const WET: &[&str] = &["grass", "reed", "bulrush", "fern", "weed", "cattail", "lily"];
const HUGE: &[&str] = &["cliff", "mountain", "wall"];
/// Lower-detail copies and grave or building stones a kind tag can still call a tree or a rock.
const NOT_PLANT: &[&str] = &["_lod", "-lod", "lod1", "lod2", "grave", "tomb", "brick", "statue", "touchplate", "hang"];

/// Models of this install's catalogue for a set the map has nothing for: the project's own folder first, then
/// the installed pack with most fitting models (all from one pack, so a set keeps one look); the game's
/// standard models come later, from `stock`. Returns the models and the pack's title.
fn from_catalogue(c: &crate::catalog::Catalog, w: &Want) -> (Vec<String>, String) {
    let fits: Vec<&crate::catalog::Item> = c
        .items
        .iter()
        // workshop models stay out: a map would need every player to have the same subscriptions
        .filter(|i| i.static_prop && !i.banned && i.pack != crate::stock::PACK && i.pack != crate::catalog::ADDON_PACK && natural(&i.path) && !has(&i.path, NOT_PLANT) && (w.fits)(&i.path) && !(w.skip)(&i.path))
        .filter(|i| {
            let d = (0..3).map(|k| i.hi[k] - i.lo[k]).fold(0.0f32, f32::max);
            d <= 0.0 || (w.size[0]..=w.size[1]).contains(&d)
        })
        .filter(|i| i.cat == w.cat || c.tags_of(&i.path).iter().any(|t| t == w.kind))
        .collect();
    let mut packs: BTreeMap<&str, usize> = BTreeMap::new();
    for i in &fits {
        *packs.entry(i.pack.as_str()).or_default() += 1;
    }
    let pick = if packs.contains_key(crate::catalog::OWN_PACK) {
        Some(crate::catalog::OWN_PACK)
    } else {
        packs.iter().max_by_key(|(p, k)| (**k, std::cmp::Reverse(*p))).map(|(p, _)| *p)
    };
    let Some(pack) = pick else { return (Vec::new(), String::new()) };
    let title = fits.iter().find(|i| i.pack == pack).map(|i| i.pack_title.clone()).unwrap_or_default();
    let of = |p: &str| -> Vec<String> {
        let mut v: Vec<String> = fits.iter().filter(|i| i.pack == p).map(|i| crate::vfs::normalize(&i.path)).collect();
        v.sort();
        v.dedup();
        // spread over the pack's list rather than its first few, which tend to be variants of one model
        let step = (v.len() / w.n.max(1)).max(1);
        v.into_iter().step_by(step).take(w.n).collect()
    };
    let mut v = of(pack);
    // a pack with one or two fitting models would give a set of clones: the next packs fill it up
    if v.len() < w.n.min(3) {
        let mut rest: Vec<(&str, usize)> = packs.iter().filter(|(p, _)| **p != pack).map(|(p, k)| (*p, *k)).collect();
        rest.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (p, _) in rest {
            for m in of(p) {
                if v.len() < w.n && !v.contains(&m) {
                    v.push(m);
                }
            }
        }
    }
    (v, title)
}

/// Brush settings, kept in UiState so the card and the input see the same values.
#[derive(Clone, Debug)]
pub struct Brush {
    pub models: Vec<String>,
    pub radius: f32,
    /// Items per 100×100 units.
    pub density: f32,
    pub level: Option<Density>,
    pub spacing: f32,
    pub scale: [f32; 2],
    pub lean: bool,
    pub erase_any: bool,
    pub preset: Option<&'static str>,
    /// The owner's own set (a catalogue kit) the brush was filled from.
    pub own: Option<String>,
}

impl Default for Brush {
    fn default() -> Self {
        Brush { models: Vec::new(), radius: 384.0, density: 0.1, level: Some(Density::Medium), spacing: 120.0, scale: [0.85, 1.2], lean: false, erase_any: false, preset: None, own: None }
    }
}

impl Brush {
    pub fn apply(&mut self, p: &Preset) {
        self.models = p.models.clone();
        self.spacing = p.spacing;
        self.scale = p.scale;
        self.lean = p.lean;
        self.preset = Some(p.key);
        self.own = None;
        self.density = p.density * self.level.unwrap_or(Density::Medium).factor();
    }
    pub fn set_level(&mut self, d: Density, presets: &[Preset]) {
        let base = self.preset.and_then(|k| presets.iter().find(|p| p.key == k)).map(|p| p.density).unwrap_or(0.1);
        self.level = Some(d);
        self.density = base * d.factor();
    }
}

/// What the stroke going on has done, for the live counter.
#[derive(Resource, Default, Clone, Debug)]
pub struct StrokeTally {
    pub id: u64,
    pub placed: usize,
    pub removed: usize,
    pub refused: Option<String>,
    pub why: BTreeMap<&'static str, usize>,
}

/// Ready-made sets built from what the open map already uses.
#[derive(Resource, Default)]
pub struct Presets {
    pub list: Vec<Preset>,
    rev: Option<(Option<std::time::Instant>, u64, bool, Option<u64>)>,
}

pub fn add(app: &mut App) {
    app.init_resource::<StrokeTally>().init_resource::<Presets>().add_systems(Update, refresh_presets.after(crate::actions::run_actions));
}

/// Words that keep guns, machines and modern things out of a dark-fantasy forest.
const NOT_NATURE: &[&str] = &[
    "gun", "rifle", "pistol", "ammo", "weapon", "car", "truck", "tire", "tyre", "computer", "monitor", "tv", "phone", "radio", "pipe", "barrel", "sign",
    "fence", "lamp", "pole", "wire", "metal", "plastic", "concrete", "trash", "bottle", "can_", "crate", "box",
];

pub fn natural(m: &str) -> bool {
    let n = m.rsplit('/').next().unwrap_or(m);
    !NOT_NATURE.iter().any(|w| n.contains(w))
}

fn refresh_presets(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    // the catalogue counts once it is read and tagged; until then a set the map lacks takes the game's own
    let cat = world.get_resource::<crate::catalog::Catalog>().filter(|c| c.ready() && c.tag_state != crate::catalog::TagState::Running);
    let key = (world.resource::<crate::Loaded>().at, ed.revision / 200, world.contains_resource::<crate::assets::Lib>(), cat.map(|c| c.rev));
    if world.resource::<Presets>().rev == Some(key) {
        return;
    }
    let ents = world.resource::<Ents>();
    let mut uses: BTreeMap<(Layer, String), usize> = BTreeMap::new();
    for (id, e) in ed.doc.points() {
        if !e.class().eq_ignore_ascii_case("prop_static") {
            continue;
        }
        let Some(m) = e.get("model") else { continue };
        let m = crate::vfs::normalize(m);
        let l = ents.layer.get(&id).copied().unwrap_or(Layer::Other);
        if matches!(l, Layer::Trees | Layer::Plants | Layer::Rocks) && natural(&m) {
            *uses.entry((l, m)).or_default() += 1;
        }
    }
    let top = |layer: Layer, want: &dyn Fn(&str) -> bool, skip: &dyn Fn(&str) -> bool, n: usize| -> Vec<String> {
        let mut v: Vec<(&String, usize)> = uses.iter().filter(|((l, m), _)| *l == layer && want(m) && !skip(m)).map(|((_, m), c)| (m, *c)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.into_iter().take(n).map(|(m, _)| m.clone()).collect()
    };
    let any = |_: &str| true;
    let none = |_: &str| false;
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
    let stock = |list: &[&str]| -> Vec<String> { list.iter().filter(|m| vfs.as_ref().is_some_and(|v| v.exists(m))).map(|m| m.to_string()).collect() };
    // the map's own models, else this install's catalogue (the owner's packs), else the game's standard ones
    let resolve = |own: Vec<String>, w: &Want, std: &[&str]| -> (Vec<String>, Source, String) {
        if !own.is_empty() {
            return (own, Source::Map, String::new());
        }
        if let Some(c) = cat {
            let (v, pack) = from_catalogue(c, w);
            if !v.is_empty() {
                return (v, Source::Catalogue, pack);
            }
        }
        (stock(std), Source::Stock, String::new())
    };
    let tree_want = Want { kind: "kind_tree", cat: "tree", size: [200.0, 3000.0], fits: |_| true, skip: |m| has(m, STUMP) || has(m, CLIFF_TREE), n: 5 };
    let (trees, t_src, t_pack) = resolve(top(Layer::Trees, &any, &|m: &str| has(m, STUMP), 5), &tree_want, crate::stock::FOREST);
    let (bushes, b_src, b_pack) = {
        let b = top(Layer::Plants, &|m: &str| has(m, BUSHY), &none, 4);
        let b = if b.is_empty() { top(Layer::Plants, &any, &|m: &str| has(m, WET), 4) } else { b };
        let r = resolve(b, &Want { kind: "kind_plant", cat: "plant", size: [24.0, 300.0], fits: |m| has(m, BUSHY), skip: |_| false, n: 4 }, crate::stock::BUSHES);
        if r.1 == Source::Stock && r.0.is_empty() {
            resolve(Vec::new(), &Want { kind: "kind_plant", cat: "plant", size: [24.0, 300.0], fits: |_| true, skip: |m| has(m, WET), n: 4 }, crate::stock::BUSHES)
        } else {
            r
        }
    };
    let mut edge: Vec<String> = trees.iter().take(2).cloned().collect();
    edge.extend(bushes.iter().take(3).cloned());
    let (rocks, r_src, r_pack) = resolve(top(Layer::Rocks, &any, &|m: &str| has(m, HUGE), 4), &Want { kind: "kind_rock", cat: "rock", size: [8.0, 300.0], fits: |_| true, skip: |m| has(m, HUGE), n: 4 }, crate::stock::ROCKS);
    let (grass, g_src, g_pack) = resolve(top(Layer::Plants, &|m: &str| has(m, WET), &none, 4), &Want { kind: "kind_plant", cat: "plant", size: [4.0, 150.0], fits: |m| has(m, WET), skip: |_| false, n: 4 }, crate::stock::GRASS);
    let from = |s: Source, pack: &str| match s {
        Source::Map => "с этой карты".to_string(),
        Source::Catalogue if pack.is_empty() => "из каталога".to_string(),
        Source::Catalogue => format!("из каталога: «{pack}»"),
        Source::Stock => "стандартные модели игры".to_string(),
    };
    let edge_from = if t_src == b_src && t_pack == b_pack { from(t_src, &t_pack) } else { format!("{}; кусты {}", from(t_src, &t_pack), from(b_src, &b_pack)) };
    let hint = |own: &'static str, other: &'static str, s: Source| if s == Source::Map { own } else { other };
    let list = vec![
        Preset { key: "forest", label: "Лес", hint: hint("Деревья, которые уже растут на карте, редко и вразнобой", "Деревья редко и вразнобой: своих на карте пока нет", t_src), models: trees, density: 0.05, spacing: 190.0, scale: [0.85, 1.25], lean: false, from: from(t_src, &t_pack), kind: "kind_tree" },
        Preset { key: "edge", label: "Опушка", hint: "Пара видов деревьев вперемешку с кустами", models: edge, density: 0.09, spacing: 130.0, scale: [0.8, 1.2], lean: false, from: edge_from, kind: "kind_tree" },
        Preset { key: "bushes", label: "Кусты", hint: "Кусты и папоротник", models: bushes, density: 0.22, spacing: 70.0, scale: [0.7, 1.3], lean: true, from: from(b_src, &b_pack), kind: "kind_plant" },
        Preset { key: "rocks", label: "Камни", hint: "Камни и валуны, без скал", models: rocks, density: 0.1, spacing: 90.0, scale: [0.6, 1.4], lean: true, from: from(r_src, &r_pack), kind: "kind_rock" },
        Preset { key: "wet", label: "Трава у воды", hint: "Трава, камыш и папоротник густо", models: grass, density: 0.6, spacing: 36.0, scale: [0.8, 1.3], lean: true, from: from(g_src, &g_pack), kind: "kind_plant" },
    ];
    let mut p = world.resource_mut::<Presets>();
    p.list = list;
    p.rev = Some(key);
}

pub fn static_count(ed: &Editor) -> usize {
    ed.doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case("prop_static")).count()
}

/// Why a ground sample is refused, or None when a thing may stand there.
fn ground_ok(world: &World, top: Vec3, depth: f32, houses: &[(Vec3, Vec3)]) -> Result<(Vec3, Vec3), &'static str> {
    use crate::ui::terrain::{Kind, surface_at};
    let ed = world.resource::<Editor>();
    let Some(h) = ed.world_bvh.ray(top, Vec3::NEG_Y, depth) else { return Err("no_ground") };
    let p = top + Vec3::NEG_Y * h.t;
    if ed.water_bvh.ray(top, Vec3::NEG_Y, h.t + 1.0).is_some() {
        return Err("water");
    }
    match surface_at(world, top, Vec3::NEG_Y) {
        Some(s) if s.kind == Kind::Water => return Err("water"),
        Some(s) if s.kind == Kind::Block => {
            // a brush top is ground only when it is a plain outdoor surface, not a tool brush
            let tools = world
                .get_resource::<crate::brushes::Brushes>()
                .and_then(|b| b.info.get(&s.solid))
                .is_some_and(|i| i.key.mats.iter().all(|m| m.starts_with("TOOLS/")));
            if tools {
                return Err("tool_texture");
            }
        }
        _ => {}
    }
    let n = if h.normal.y < 0.0 { -h.normal } else { h.normal };
    if n.y < MAX_SLOPE_DEG.to_radians().cos() {
        return Err("too_steep");
    }
    if ed.world_bvh.ray(p + Vec3::Y * 4.0, Vec3::Y, ROOF_CHECK).is_some() {
        return Err("under_roof");
    }
    if houses.iter().any(|(lo, hi)| p.x > lo.x && p.x < hi.x && p.z > lo.z && p.z < hi.z && p.y > lo.y - 16.0 && p.y < hi.y) {
        return Err("in_building");
    }
    Ok((p, n))
}

/// Building props are not in the world trace: their boxes near the circle, to keep out of.
fn houses(world: &World, cb: Vec3, radius: f32) -> Vec<(Vec3, Vec3)> {
    let ents = world.resource::<Ents>();
    let r = radius + 64.0;
    ents.pick
        .iter()
        .filter(|(id, _)| ents.layer.get(id) == Some(&Layer::Buildings))
        .map(|(_, p)| (p.lo, p.hi))
        .filter(|(lo, hi)| lo.x < cb.x + r && hi.x > cb.x - r && lo.z < cb.z + r && hi.z > cb.z - r)
        .collect()
}

fn lift(radius: f32) -> f32 {
    radius.min(512.0) * 0.85 + 48.0
}

/// Why nothing could grow under the brush here: the centre and eight points at half the radius are all
/// refused for the same kind of ground. None when any of them is fine.
pub fn blocked(world: &World, center: Vec3, radius: f32) -> Option<&'static str> {
    let houses = houses(world, center, radius);
    let lift = lift(radius);
    let mut why: BTreeMap<&'static str, usize> = BTreeMap::new();
    for k in 0..9 {
        let off = if k == 0 {
            Vec3::ZERO
        } else {
            let a = k as f32 / 8.0 * std::f32::consts::TAU;
            Vec3::new(a.cos(), 0.0, a.sin()) * radius * 0.5
        };
        match ground_ok(world, center + off + Vec3::Y * lift, lift * 2.0 + 512.0, &houses) {
            Ok(_) => return None,
            Err(w) => *why.entry(w).or_default() += 1,
        }
    }
    why.into_iter().max_by_key(|(_, n)| *n).map(|(w, _)| w)
}

pub fn reason_words(w: &str) -> &'static str {
    match w {
        "water" => "здесь вода",
        "tool_texture" => "здесь служебный браш, не земля",
        "too_steep" => "слишком круто",
        "under_roof" => "под крышей",
        "in_building" => "внутри постройки",
        _ => "нет земли под кистью",
    }
}

pub struct Paint {
    pub center: [f32; 3],
    pub models: Vec<String>,
    pub radius: f32,
    pub density: f32,
    pub spacing: f32,
    pub scale: [f32; 2],
    pub lean: bool,
    pub seed: Option<u64>,
    pub stroke: Option<u64>,
}

fn tally_begin(world: &mut World, stroke: Option<u64>) {
    let mut t = world.resource_mut::<StrokeTally>();
    let id = stroke.unwrap_or(0);
    if t.id != id || stroke.is_none() {
        *t = StrokeTally { id, ..default() };
    }
}

/// A model ready to be placed: path, prop class, rest-pose bounds.
pub type Kind = (String, String, crate::scene::ModelInfo);

pub fn kinds(world: &mut World, models: &[String]) -> Result<Vec<Kind>, String> {
    let mut v = Vec::new();
    for m in models {
        let m = crate::vfs::normalize(m);
        let cls = crate::actions::prop_class(world, &m, None)?;
        let info = editor::model_info(world, &m).ok_or_else(|| format!("{m}: not found"))?;
        v.push((m, cls, info));
    }
    Ok(v)
}

/// A prop standing on ground point `p` with normal `n`, turned by `yaw` degrees and scaled by `s`.
pub fn make_prop(kind: &Kind, p: Vec3, n: Vec3, yaw: f32, s: f32, lean: bool) -> crate::doc::Ent {
    let (m, cls, info) = kind;
    let turn = angles_to_quat(0.0, yaw, 0.0);
    // leaning follows only part of the slope: a full tilt makes trunks look pushed over
    let rot = if lean { Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(n, 0.6).normalize()) * turn } else { turn };
    let origin = p + rot * Vec3::Y * (-info.min.y * s);
    let ang = quat_to_angles(rot);
    let r2 = |v: f32| (v * 100.0).round() / 100.0;
    let mut e = editor::new_prop(cls, m, to_source(origin), [r2(ang[0]), r2(ang[1]), r2(ang[2])], 0);
    if (s - 1.0).abs() > 1e-3 {
        let k = editor::scale_key(&e);
        e.set(k, fmt_num((s * 100.0).round() / 100.0));
    }
    e
}

pub fn paint(world: &mut World, a: Paint) -> ActionResult {
    if a.models.is_empty() {
        return Err("для кисти не выбрано ни одной модели: возьмите набор или щёлкните с Alt по дереву на карте".into());
    }
    if !(a.radius >= 16.0 && a.radius <= 4096.0) {
        return Err("radius must be 16..4096".into());
    }
    if !(a.density > 0.0 && a.density <= 20.0) {
        return Err("density must be above 0 and at most 20 per 100x100 units".into());
    }
    tally_begin(world, a.stroke);
    let have = static_count(world.resource::<Editor>());
    let limit = static_limit();
    let room = limit.saturating_sub(STATIC_RESERVE).saturating_sub(have);
    if room == 0 {
        let why = format!("на карте уже {have} статичных моделей из {limit}, остальное место нужно карте: сначала уберите лишнее");
        world.resource_mut::<StrokeTally>().refused = Some(why.clone());
        return Err(why);
    }
    let (smin, smax) = (a.scale[0].min(a.scale[1]).clamp(0.1, 10.0), a.scale[0].max(a.scale[1]).clamp(0.1, 10.0));
    let kinds = kinds(world, &a.models)?;
    let mut rng = Rng::new(a.seed.unwrap_or_else(seed_now));
    let cb = Vec3::from_array(to_bevy32(a.center));
    // everything with a model already standing near the circle keeps the spacing too
    let mut near: Vec<Vec3> = {
        let ents = world.resource::<Ents>();
        let r = a.radius + a.spacing;
        ents.pick
            .values()
            .filter(|p| p.model.is_some())
            .map(|p| p.world_from_local.w_axis.truncate())
            .filter(|o| Vec2::new(o.x - cb.x, o.z - cb.z).length() <= r && (o.y - cb.y).abs() < r + 1024.0)
            .collect()
    };
    let houses = houses(world, cb, a.radius);
    let area = std::f32::consts::PI * a.radius * a.radius;
    let want = a.density * area / 10000.0;
    let mut count = want.floor() as usize;
    if rng.f() < want.fract() {
        count += 1;
    }
    let clamped = count > room;
    let count = count.min(room);
    let lift = lift(a.radius);
    let mut why: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut states = Vec::new();
    let mut tries = 0;
    while states.len() < count && tries < count * 8 + 6 {
        tries += 1;
        let r = a.radius * rng.f().sqrt();
        let t = rng.f() * std::f32::consts::TAU;
        let top = Vec3::new(cb.x + r * t.cos(), cb.y + lift, cb.z + r * t.sin());
        let (p, n) = match ground_ok(world, top, lift * 2.0 + 512.0, &houses) {
            Ok(x) => x,
            Err(w) => {
                *why.entry(w).or_default() += 1;
                continue;
            }
        };
        if near.iter().any(|o| Vec2::new(o.x - p.x, o.z - p.z).length() < a.spacing) {
            *why.entry("too_close").or_default() += 1;
            continue;
        }
        let kind = &kinds[(rng.next() % kinds.len() as u64) as usize];
        let s = if (smax - smin).abs() < 1e-4 { smin } else { rng.range(smin, smax) };
        let e = make_prop(kind, p, n, rng.range(0.0, 360.0), s, a.lean);
        let id = world.resource_mut::<Editor>().doc.alloc_id();
        states.push((id, Some(e)));
        near.push(p);
    }
    let placed = if states.is_empty() { Vec::new() } else { editor::apply_stroke(world, "Растения", states, a.stroke)? };
    let mut t = world.resource_mut::<StrokeTally>();
    t.placed += placed.len();
    for (k, v) in &why {
        *t.why.entry(k).or_default() += v;
    }
    if clamped {
        t.refused = Some(format!("у предела статичных моделей: мазок положил {} из {}, больше места нет", placed.len(), want.ceil() as usize));
    }
    Ok(json!({"placed": placed.len(), "ids": placed, "rejected": why, "static_props": have + placed.len(), "static_limit": limit}))
}

/// Things of the brush's models (or any thing with a model) inside the circle.
pub fn erase(world: &mut World, center: [f32; 3], radius: f32, models: &[String], any: bool, stroke: Option<u64>) -> ActionResult {
    if !(radius >= 16.0 && radius <= 4096.0) {
        return Err("radius must be 16..4096".into());
    }
    tally_begin(world, stroke);
    let want: HashSet<String> = models.iter().map(|m| crate::vfs::normalize(m)).collect();
    if want.is_empty() && !any {
        return Err("стирать нечего: у кисти нет моделей; включите «стирать любые вещи» или выберите набор".into());
    }
    let cb = Vec3::from_array(to_bevy32(center));
    let mut gone = Vec::new();
    {
        let ents = world.resource::<Ents>();
        let view = world.resource::<ViewState>();
        let ed = world.resource::<Editor>();
        for (id, p) in &ents.pick {
            let Some(m) = &p.model else { continue };
            if view.hidden.contains(id) || view.culled.contains(id) {
                continue;
            }
            if !any && !want.contains(&crate::vfs::normalize(m)) {
                continue;
            }
            // only props: lights and other entities with a marker model stay
            if !ed.doc.get(*id).is_some_and(|e| e.class().to_ascii_lowercase().starts_with("prop_")) {
                continue;
            }
            let o = p.world_from_local.w_axis.truncate();
            if Vec2::new(o.x - cb.x, o.z - cb.z).length() <= radius && (o.y - cb.y).abs() <= radius + 256.0 {
                gone.push(*id);
            }
        }
    }
    gone.sort_unstable();
    let removed = if gone.is_empty() { Vec::new() } else { editor::apply_stroke(world, "Растения: стереть", gone.iter().map(|id| (*id, None)).collect(), stroke)? };
    world.resource_mut::<StrokeTally>().removed += removed.len();
    Ok(json!({"removed": removed.len(), "ids": removed}))
}

/// How many of these models come from installed addons or workshop packages.
pub fn workshop_count(c: Option<&crate::catalog::Catalog>, models: &[String]) -> usize {
    let Some(c) = c else { return 0 };
    models.iter().filter(|m| c.item(m).is_some_and(|i| i.pack == crate::catalog::ADDON_PACK)).count()
}

pub fn status(world: &World) -> Value {
    let t = world.resource::<StrokeTally>();
    let have = world.get_resource::<Editor>().map(static_count).unwrap_or(0);
    let presets: Vec<Value> = world.resource::<Presets>().list.iter().map(|p| json!({"key": p.key, "label": p.label, "models": p.models, "from": p.from})).collect();
    let brush = world.get_resource::<crate::ui::UiState>().map(|u| {
        let b = &u.foliage;
        json!({"on": u.tool == crate::ui::Tool::Foliage, "models": b.models, "radius": b.radius, "density": b.density, "spacing": b.spacing,
            "workshop": workshop_count(world.get_resource::<crate::catalog::Catalog>(), &b.models), "scale": b.scale, "lean": b.lean, "erase_any": b.erase_any, "preset": b.preset, "own": b.own, "level": b.level.map(|d| d.label())})
    });
    json!({
        "brush": brush,
        "blocked": world.get_resource::<crate::ui::UiState>().and_then(|u| u.foliage_block),
        "stroke": t.id, "placed": t.placed, "removed": t.removed, "refused": t.refused, "rejected": t.why,
        "static_props": have, "static_limit": static_limit(), "presets": presets,
    })
}
