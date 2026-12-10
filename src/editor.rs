//! Point entities on screen, selection, picking and the undoable edit operations.
//! Every change of the document goes through [`apply`], which records it for undo and redraws the
//! touched entities.

use std::collections::{BTreeSet, HashMap, HashSet};

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use crate::assets::Lib;
use crate::doc::{Doc, Ent, fmt_num, fmt_vec3};
use crate::layers::{self, Layer};
use crate::pick::{self, Bvh, Hit};
use crate::render::WfMaterial;
use crate::scene::{self, angles_to_quat, prop_model, quat_to_angles, to_bevy32, to_source};

#[derive(Resource)]
pub struct Editor {
    pub doc: Doc,
    pub world_bvh: std::sync::Arc<Bvh>,
    pub water_bvh: std::sync::Arc<Bvh>,
    /// Bumped on every change, so autosave and the UI know when to look again.
    pub revision: u64,
    pub saved_revision: u64,
    /// Entities that differ from how this session found them, saved or not ("my edits" together with the edits mark).
    pub touched: HashSet<u64>,
    /// How this session found each entity it changed, so undoing back to it clears the mark.
    pub found: HashMap<u64, Option<Ent>>,
    /// The file was written but edits.py did not record it: regeneration still uses the older log.
    pub unrecorded: Option<String>,
    /// Brush records (or rec:hash) to drop from the owner edits on the next save.
    pub forget: Vec<String>,
    /// Entities with a record in the owner edits that already had one when the map was opened; a record made
    /// this session counts through `touched`, so an undo past the save takes the thing back off «моё».
    pub recorded: HashSet<u64>,
    /// The records found at open; `None` until the first read.
    pub opened_recorded: Option<HashSet<u64>>,
}

impl Editor {
    /// Re-mark one entity after a change or an undo; `prev` is its state just before.
    pub(crate) fn retouch(&mut self, id: u64, prev: &Option<Ent>) {
        self.found.entry(id).or_insert_with(|| prev.clone());
        self.refresh_touch(id);
    }

    pub(crate) fn refresh_touch(&mut self, id: u64) {
        let Some(found) = self.found.get(&id) else { return };
        if self.doc.get(id) == found.as_ref() {
            self.touched.remove(&id);
        } else {
            self.touched.insert(id);
        }
    }

    /// Something is not yet durable: unwritten changes, or written but not recorded.
    pub fn needs_save(&self) -> bool {
        // a shared map is saved by its server; this copy is only what this editor sees of it
        if crate::collab::client::shared() {
            return false;
        }
        self.doc.is_dirty() || self.unrecorded.is_some() || !self.forget.is_empty()
    }
}

#[derive(Component)]
pub struct EntRoot {
    pub id: u64,
}

#[derive(Component, Clone, PartialEq, Debug)]
pub enum Kind {
    /// `mats`: materials drawn in place of the model's own textures («Материалы модели»).
    Model { path: String, skin: usize, mats: Vec<crate::slots::Swap> },
    Marker([u8; 3]),
}

#[derive(Component, Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct EntPose(pub crate::model::ModelPose);

#[derive(Component)]
pub struct WorldPart(pub Layer);

#[derive(Clone)]
pub struct PickInfo {
    pub world_from_local: Mat4,
    pub model: Option<String>,
    pub lo: Vec3,
    pub hi: Vec3,
    pub local_min: Vec3,
    pub local_max: Vec3,
}

#[derive(Resource, Default)]
pub struct Ents {
    pub roots: HashMap<u64, Entity>,
    pub pick: HashMap<u64, PickInfo>,
    pub layer: HashMap<u64, Layer>,
    /// Added or changed by the owner: the edits mark from the working copy, or touched this session.
    pub mine: HashSet<u64>,
    /// Point entities without a model, drawn as icons.
    pub markers: HashSet<u64>,
    /// The work-mode kind of each thing, see `modes::thing_of_ent`.
    pub thing: HashMap<u64, crate::modes::Thing>,
    /// Helpers a card stands for (the counter of «По счёту»): never drawn or picked in the view.
    pub backstage: HashSet<u64>,
    /// Active non-rest skeleton pose per spawned model entity (for raycasts and bounds).
    pub poses: HashMap<u64, crate::model::ModelPose>,
}

#[derive(Resource, Default)]
pub struct Selection {
    pub ids: BTreeSet<u64>,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub id: u64,
    pub before: Option<Ent>,
    pub after: Option<Ent>,
}

#[derive(Clone, Debug)]
pub struct SolidChange {
    pub id: u64,
    pub before: Option<String>,
    pub after: Option<String>,
    pub owner: crate::doc::SolidOwner,
}

/// A brush entity as a step found it: id, head, and its children other than brushes and connections.
pub type Shell = (u64, crate::doc::Head, String);

const GONE: &str = "Этот шаг уже не отменить: часть, к которой он относится, убрана из файла при сохранении";
const CHANGED: &str = "Этот шаг уже не отменить: карта с тех пор изменилась";

impl SolidChange {
    /// The owner to put the brush back under: its entity while it is still the one the step knew (same
    /// class), or the same entity written anew from `shells` once a save dropped it. `heads` are the step's own
    /// key changes: a class the step itself changed is not someone else's entity.
    fn owner_now(&self, doc: &crate::doc::Doc, shells: &[Shell], heads: &[(u64, crate::doc::Head, crate::doc::Head)]) -> Option<crate::doc::SolidOwner> {
        let crate::doc::SolidOwner::Entity(e) = &self.owner else { return Some(self.owner.clone()) };
        let shell = shells.iter().find(|s| s.0 == *e).map(|s| &s.1);
        let class = |h: &crate::doc::Head| h.get("classname").map(str::to_ascii_lowercase);
        // the same keys and outputs as one side of the step's own change, not merely the same class
        let keys = |h: &crate::doc::Head| {
            let mut kv: Vec<(String, String)> = h.kv.iter().filter(|(k, _)| k != "id").map(|(k, v)| (k.to_ascii_lowercase(), v.clone())).collect();
            kv.sort();
            (kv, h.conn.clone())
        };
        let own = |now: &crate::doc::Head| heads.iter().any(|(id, b, a)| id == e && [b, a].iter().any(|h| keys(h) == keys(now)));
        if doc.has_slot(*e) || doc.head(*e).is_some() {
            let now = doc.head(*e)?;
            return match shell {
                Some(h) if class(h) != class(&now) && !own(&now) => None,
                _ if doc.has_slot(*e) => Some(self.owner.clone()),
                // brought back earlier in this same step
                _ => Some(crate::doc::SolidOwner::New { id: *e, kv: now.kv.into_iter().filter(|(k, _)| k != "id").collect(), conn: now.conn }),
            };
        }
        let h = shell?;
        Some(crate::doc::SolidOwner::New { id: *e, kv: h.kv.iter().filter(|(k, _)| k != "id").cloned().collect(), conn: h.conn.clone() })
    }
}

#[derive(Clone, Debug, Default)]
pub struct Group {
    pub label: String,
    pub changes: Vec<Change>,
    pub solids: Vec<SolidChange>,
    /// A brush stroke's dabs share one step.
    pub stroke: Option<u64>,
    /// Brush records this step queued for dropping at save.
    pub forget: Vec<String>,
    /// World keyvalues (the sky): key, before, after.
    pub world: Vec<(String, Option<String>, Option<String>)>,
    /// Keyvalues and outputs of brush entities: id, before, after.
    pub heads: Vec<(u64, crate::doc::Head, crate::doc::Head)>,
    /// The build areas' block text (cordon.rs): before, after.
    pub cordons: Option<(Option<String>, Option<String>)>,
    /// The brush entities whose brushes the step changes, as they were before it: keyvalues and every child
    /// block but the brushes. A save drops an entity whose last brush went; undo writes it again from this.
    pub shells: Vec<Shell>,
    /// Groups («Сгруппировать») created atomically by this step (canonical sorted member id lists).
    pub groups: Vec<Vec<u64>>,
    /// Strict atomic ground-size transaction: requires exact server seq and full solid states in Online.
    pub strict_ground_size: bool,
    /// Unique id of a strict step so a server refusal can unwind its exact undo/redo entry.
    pub strict_id: Option<u64>,
}

static STRICT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Group {
    /// Text the step holds, about what it costs in memory.
    pub fn bytes(&self) -> usize {
        let ent = |e: &Option<Ent>| e.as_ref().map_or(0, |e| e.subs.len() + e.kv.iter().map(|(k, v)| k.len() + v.len() + 48).sum::<usize>());
        let s = |t: &Option<String>| t.as_ref().map_or(0, |t| t.len());
        let head = |h: &crate::doc::Head| h.conn.len() + h.kv.iter().map(|(k, v)| k.len() + v.len() + 48).sum::<usize>();
        self.changes.iter().map(|c| ent(&c.before) + ent(&c.after) + 32).sum::<usize>()
            + self.solids.iter().map(|c| s(&c.before) + s(&c.after) + 48).sum::<usize>()
            + self.heads.iter().map(|(_, a, b)| head(a) + head(b) + 16).sum::<usize>()
            + self.shells.iter().map(|(_, h, r)| head(h) + r.len() + 16).sum::<usize>()
            + self.groups.iter().map(|ids| ids.len() * std::mem::size_of::<u64>() + 24).sum::<usize>()
    }
}

/// Undo keeps steps until together they pass this; the oldest go first, the newest
/// [`HISTORY_MIN_STEPS`] always stay. One move of all 1200 Widows Field world brushes holds ~20 MB.
pub const HISTORY_BYTES: usize = 320 << 20;
pub const HISTORY_MIN_STEPS: usize = 20;

/// Drops the oldest undo steps over [`HISTORY_BYTES`], and the hide steps counted against them.
pub fn trim_history(mut h: ResMut<History>, mut hide: ResMut<crate::hidden::HideSteps>, mut seen: Local<(usize, usize)>) {
    let at = (h.undo.len(), h.redo.len());
    if *seen == at || !h.is_changed() {
        return;
    }
    let sizes: Vec<usize> = h.undo.iter().map(Group::bytes).collect();
    let mut total: usize = sizes.iter().sum::<usize>() + h.redo.iter().map(Group::bytes).sum::<usize>();
    let mut drop = 0;
    while total > HISTORY_BYTES && h.undo.len() - drop > HISTORY_MIN_STEPS {
        total -= sizes[drop];
        drop += 1;
    }
    if drop > 0 {
        h.undo.drain(..drop);
        hide.forget_oldest(drop);
        info!("undo: dropped the {drop} oldest steps, {} MB kept", total >> 20);
    }
    *seen = (h.undo.len(), h.redo.len());
}

#[derive(Resource, Default)]
pub struct History {
    pub undo: Vec<Group>,
    pub redo: Vec<Group>,
    /// Why the last undo/redo could not be applied; the step stays where it was.
    pub failed: Option<String>,
    /// Bumped by every new step: what was undone before it can no longer be redone.
    pub branch: u64,
}

#[derive(Resource)]
pub struct ViewState {
    pub hidden: HashSet<u64>,
    pub layers_off: HashSet<Layer>,
    pub only_mine: bool,
    /// Not drawn because of a layer, the only-mine filter or the foliage distance; not pickable.
    pub culled: HashSet<u64>,
    /// Trees and bushes farther than this from the camera are not drawn; 0 = no limit.
    pub foliage_distance: f32,
    pub snap: bool,
    pub grid: f32,
    pub angle_snap: f32,
    /// The work mode: what the strip offers and what a click picks; kept per map.
    pub mode: crate::modes::Mode,
    /// The map has more zones than a view can show without clutter.
    pub many_zones: bool,
}

impl ViewState {
    /// Zones are left out of the view: many of them and not «Игровое», where the mechanisms are.
    pub fn zones_quiet(&self) -> bool {
        self.many_zones && self.mode != crate::modes::Mode::Game
    }
}

impl Default for ViewState {
    fn default() -> Self {
        Self { hidden: HashSet::new(), layers_off: HashSet::new(), only_mine: false, culled: HashSet::new(), foliage_distance: 0.0, snap: true, grid: 1.0, angle_snap: 5.0, mode: Default::default(), many_zones: false }
    }
}

pub const GRID_STEPS: [f32; 9] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0];
pub const ANGLE_STEPS: [f32; 5] = [1.0, 5.0, 15.0, 45.0, 90.0];
/// Turning steps offered for blocks.
pub const BLOCK_TURN_STEPS: [f32; 4] = [5.0, 15.0, 45.0, 90.0];

fn next_step(steps: &[f32], v: f32, bigger: bool) -> f32 {
    let i = steps.iter().position(|s| *s >= v).unwrap_or(steps.len() - 1);
    // a value between two steps goes to the nearer one in the asked direction
    let j = if bigger { if steps[i] > v { i } else { (i + 1).min(steps.len() - 1) } } else { i.saturating_sub(1) };
    steps[j]
}

/// The next grid step down or up, as `[` and `]` change it.
pub fn grid_step(g: f32, bigger: bool) -> f32 {
    next_step(&GRID_STEPS, g, bigger)
}

pub fn angle_step(a: f32, bigger: bool) -> f32 {
    next_step(&ANGLE_STEPS, a, bigger)
}

/// How far a copy made with nothing else to go by lands from its original: a fine step would leave it on top.
pub const COPY_GAP: f32 = 16.0;

impl ViewState {
    /// The step for drawing, resizing and moving blocks, walls and new ground: the chosen one, but never under a
    /// whole unit. Corners on whole units are what keeps neighbouring blocks free of cracks, not a coarse step.
    pub fn block_grid(&self) -> f32 {
        self.grid.round().max(1.0)
    }

    /// The step of a block drag: the chosen one while snapping is on and Ctrl is up, else a whole unit.
    pub fn move_step(&self, ctrl: bool) -> f32 {
        if self.snap && !ctrl { self.block_grid() } else { 1.0 }
    }

    /// The move step in words for the status line and the step strip.
    pub fn step_words(&self) -> String {
        if self.snap { format!("шаг {}", step_words(self.block_grid())) } else { "без шага: блоки — по 1 ед., вещи — плавно".into() }
    }

    /// Degrees per wheel notch or Z/X press when turning a thing being placed: a 1° step would take
    /// ninety notches for a quarter turn.
    pub fn place_turn_step(&self) -> f32 {
        if self.angle_snap > 0.0 { self.angle_snap.max(5.0) } else { 15.0 }
    }
}

/// A length in units with its size in centimetres or metres beside, so «16» means something: «16 ед. (≈30 см)».
pub fn step_words(units: f32) -> String {
    let m = units / crate::tools::UNITS_PER_M;
    let real = if m < 1.0 { format!("≈{} см", crate::names::num((m * 100.0).round() as f64, 0)) } else { format!("≈{} м", crate::names::num(m as f64, 1)) };
    format!("{} ед. ({real})", crate::names::num(units as f64, if units < 1.0 { 2 } else { 0 }))
}

/// Name test for trees and plants when the catalogue has not classified a model.
pub fn looks_like_foliage(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    const DIRS: &[&str] = &["/trees", "props_foliage/", "/flora/", "/foliage/", "/vegetation/"];
    const KEYS: &[&str] = &[
        "tree", "pine", "spruce", "fir", "ash0", "ash_", "maple", "poplar", "oak", "birch", "aspen", "willow", "bush", "shrub", "fern", "plant",
        "grass", "flower", "hedge", "ivy", "reed", "weed", "baum", "foliage", "cypress", "cedar", "trunk", "bulrush",
    ];
    DIRS.iter().any(|d| path.contains(d)) || KEYS.iter().any(|k| name.contains(k))
}

/// vbsp++ scales static props by `uniformscale`; the engine scales other props by `modelscale`.
pub fn scale_key(e: &Ent) -> &'static str {
    if e.class().eq_ignore_ascii_case("prop_static") { "uniformscale" } else { "modelscale" }
}

pub fn ent_scale(e: &Ent) -> f32 {
    e.get(scale_key(e)).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| *v > 0.0).unwrap_or(1.0)
}

/// After a class change the scale moves to the key the new class reads.
pub fn fix_scale_key(e: &mut Ent) {
    let other = if scale_key(e) == "uniformscale" { "modelscale" } else { "uniformscale" };
    if let Some(v) = e.get(other).map(|v| v.to_string()) {
        e.remove(other);
        if e.get(scale_key(e)).is_none() {
            e.set(scale_key(e), v);
        }
    }
}

pub fn ent_transform(e: &Ent) -> Transform {
    let o = e.vec3("origin").unwrap_or([0.0; 3]);
    let a = e.vec3("angles").unwrap_or([0.0; 3]);
    let s = ent_scale(e);
    Transform { translation: Vec3::from_array(to_bevy32(o)), rotation: angles_to_quat(a[0], a[1], a[2]), scale: Vec3::splat(s) }
}

/// Writes a transform back into the keyvalues, keeping the old text where the value did not really change.
pub fn set_transform(e: &mut Ent, t: &Transform) {
    let o = to_source(t.translation);
    let old_o = e.vec3("origin");
    if old_o.map(|p| p.iter().zip(o.iter()).any(|(a, b)| (a - b).abs() > 0.005)).unwrap_or(true) {
        e.set("origin", fmt_vec3(o));
    }
    let old_q = {
        let a = e.vec3("angles").unwrap_or([0.0; 3]);
        angles_to_quat(a[0], a[1], a[2])
    };
    if old_q.angle_between(t.rotation) > 1e-4 {
        e.set("angles", fmt_vec3(quat_to_angles(t.rotation)));
    }
    let s = t.scale.x;
    if (s - ent_scale(e)).abs() > 1e-4 {
        e.set(scale_key(e), fmt_num(s));
    }
}

fn marker_color(e: &Ent) -> [u8; 3] {
    let c = e.class().to_ascii_lowercase();
    if c == "light" || c == "light_spot" {
        if let Some(v) = e.vec3("_light") {
            return [v[0].clamp(0.0, 255.0) as u8, v[1].clamp(0.0, 255.0) as u8, v[2].clamp(0.0, 255.0) as u8];
        }
        return [255, 220, 150];
    }
    if c.starts_with("light") {
        return [255, 240, 120];
    }
    if c.starts_with("info_player") {
        return [90, 220, 110];
    }
    if c.starts_with("prop_") {
        return [255, 0, 255];
    }
    if c.starts_with("ambient") || c.starts_with("env_sound") {
        return [120, 180, 255];
    }
    [150, 160, 190]
}

pub fn kind_of(e: &Ent) -> Kind {
    match prop_model(e).or_else(|| crate::things::world_model(e)) {
        Some(path) => Kind::Model {
            path,
            skin: e.get("skin").and_then(|s| s.trim().parse::<i64>().ok()).unwrap_or(0).max(0) as usize,
            mats: crate::slots::swaps(e),
        },
        None => Kind::Marker(marker_color(e)),
    }
}

/// The pose the game shows the prop in. vbsp bakes a prop_static from the vertices as stored (the rest pose);
/// every other prop is an animating entity and stands in frame 0 of its first sequence, which on many models
/// turns the root bone (a model made in Blender often lies a quarter turn off its rest pose there).
pub fn pose_of(e: &Ent) -> crate::model::ModelPose {
    let class = e.class();
    if crate::things::is_regular_prop_class(class) && !class.eq_ignore_ascii_case("prop_static") {
        crate::model::ModelPose::Seq0
    } else {
        crate::model::ModelPose::Rest
    }
}

/// Spawns the visual of one model at a transform; returns the root. Used for map props, the placement
/// preview and catalogue thumbnails.
pub fn spawn_model(world: &mut World, path: &str, skin: usize, tf: Transform, layers: Option<RenderLayers>) -> Entity {
    spawn_model_with(world, path, skin, &[], crate::model::ModelPose::Rest, (tf, Visibility::default()), layers)
}

/// [`spawn_model`] in the pose the model will stand in once placed with its default class: a model that can
/// be a prop_static at rest, any other as the animating prop it becomes ([`pose_of`]).
pub fn spawn_placed_model(world: &mut World, path: &str, tf: Transform) -> Entity {
    let e = spawn_model(world, path, 0, tf, None);
    let posed = world.get_resource::<Lib>().and_then(|l| l.models.get(path)).is_some_and(|m| m.info.ok && (!m.info.static_prop || m.info.physics_only));
    if !posed {
        return e;
    }
    world.entity_mut(e).despawn();
    spawn_model_with(world, path, 0, &[], crate::model::ModelPose::Seq0, (tf, Visibility::default()), None)
}

/// [`spawn_model`] with the root's own components given at once, so the root is not moved between
/// archetypes as they are added one by one. `swaps` put other materials on the parts of some textures.
fn spawn_model_with(
    world: &mut World,
    path: &str,
    skin: usize,
    swaps: &[crate::slots::Swap],
    pose: crate::model::ModelPose,
    root: impl Bundle,
    layers: Option<RenderLayers>,
) -> Entity {
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        let mut over: Vec<(usize, Handle<WfMaterial>)> = Vec::new();
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|_, mut mats: Mut<Assets<WfMaterial>>| {
                    lib.ensure(&[path.to_string()], &mut images, &mut meshes, &mut mats);
                    if pose == crate::model::ModelPose::Seq0 {
                        lib.ensure_seq0(path, &mut meshes);
                    }
                    // a swap made for another state of the model is not drawn: the build leaves it out too
                    let fit: Vec<&crate::slots::Swap> = swaps.iter().filter(|s| crate::slots::fits(s, &lib.models[path].info.textures)).collect();
                    for s in fit {
                        let h = lib.model_material(&s.mat, &mut images, &mut meshes, &mut mats);
                        over.push((s.index, h));
                    }
                })
            })
        });
        let rt = &lib.models[path];
        let parts: Vec<_> = rt
            .parts
            .iter()
            .enumerate()
            .map(|(i, (m, aabb, skins))| {
                let (m, aabb) = rt.mesh_part(pose, i).unwrap_or_else(|| (m.clone(), *aabb));
                let tex = rt.info.part_tex.get(i).and_then(|t| t.get(skin).or_else(|| t.first())).copied();
                let own = skins.get(skin).or_else(|| skins.first()).cloned().unwrap();
                let mat = tex.and_then(|t| over.iter().find(|(k, _)| *k == t)).map(|(_, h)| h.clone()).unwrap_or(own);
                (m, aabb, mat)
            })
            .collect();
        let root = world.spawn(root).id();
        if let Some(l) = &layers {
            world.entity_mut(root).insert(l.clone());
        }
        for (m, aabb, mat) in parts {
            let mut c = world.spawn((Mesh3d(m), MeshMaterial3d(mat), aabb, ChildOf(root)));
            if let Some(l) = &layers {
                c.insert(l.clone());
            }
        }
        root
    })
}

fn spawn_ent(world: &mut World, id: u64, e: &Ent) -> Entity {
    let tf = ent_transform(e);
    let kind = kind_of(e);
    let pose = pose_of(e);
    let vis = if world.resource::<ViewState>().hidden.contains(&id) { Visibility::Hidden } else { Visibility::default() };
    let bundle = (tf, vis, EntRoot { id }, kind.clone(), EntPose(pose));
    let root = match &kind {
        Kind::Model { path, skin, mats } => spawn_model_with(world, path, *skin, mats, pose, bundle, None),
        // drawn as icons over the view; the pick box stands in for the body
        Kind::Marker(_) => world.spawn(bundle).id(),
    };
    update_pick(world, id, &tf, &kind, pose);
    root
}

fn update_pick(world: &mut World, id: u64, tf: &Transform, kind: &Kind, pose: crate::model::ModelPose) {
    let (model, lmin, lmax) = match kind {
        Kind::Model { path, .. } => {
            let lib = world.resource::<Lib>();
            let (lo, hi) = lib.models[path].bounds_for(pose);
            (Some(path.clone()), lo, hi)
        }
        Kind::Marker(_) => {
            let (lo, hi) = world.resource::<Editor>().doc.get(id).map_or((Vec3::splat(-8.0), Vec3::splat(8.0)), |e| crate::things::marker_bounds(e.class()));
            (None, lo, hi)
        }
    };
    let m = tf.to_matrix();
    let (lo, hi) = pick::transform_aabb(&m, lmin, lmax);
    let (layer, mine, thing, backstage) = {
        let ed = world.resource::<Editor>();
        let cat = world.get_resource::<crate::catalog::Catalog>().filter(|c| c.ready());
        match ed.doc.get(id) {
            Some(e) => (layers::of(e, cat), e.get(crate::owner::MARK).is_some() || ed.touched.contains(&id) || ed.recorded.contains(&id), crate::modes::thing_of_ent(e), crate::mechcount::backstage(e) || crate::rope::is_node(e)),
            None => (Layer::Other, false, crate::modes::Thing::Game, false),
        }
    };
    let marker = model.is_none();
    let mut ents = world.resource_mut::<Ents>();
    ents.pick.insert(id, PickInfo { world_from_local: m, model, lo, hi, local_min: lmin, local_max: lmax });
    if !marker && pose != crate::model::ModelPose::Rest {
        ents.poses.insert(id, pose);
    } else {
        ents.poses.remove(&id);
    }
    ents.layer.insert(id, layer);
    ents.thing.insert(id, thing);
    if mine {
        ents.mine.insert(id);
    } else {
        ents.mine.remove(&id);
    }
    if marker {
        ents.markers.insert(id);
    } else {
        ents.markers.remove(&id);
    }
    if backstage {
        ents.backstage.insert(id);
    } else {
        ents.backstage.remove(&id);
    }
}

/// Layers again once the catalogue knows the models.
pub fn relayer(world: &mut World) {
    // the catalogue may finish while the start screen is up and no map is open
    if !world.contains_resource::<Editor>() || !world.contains_resource::<Ents>() {
        return;
    }
    let list: Vec<(u64, Layer)> = {
        let ed = world.resource::<Editor>();
        let cat = world.get_resource::<crate::catalog::Catalog>().filter(|c| c.ready());
        world.resource::<Ents>().pick.keys().filter_map(|id| ed.doc.get(*id).map(|e| (*id, layers::of(e, cat)))).collect()
    };
    let mut ents = world.resource_mut::<Ents>();
    for (id, l) in list {
        ents.layer.insert(id, l);
    }
}

/// Brings the visual of one entity in line with the document.
pub fn sync(world: &mut World, id: u64) {
    if !world.contains_resource::<Ents>() {
        return;
    }
    let want = {
        let ed = world.resource::<Editor>();
        if ed.doc.is_point(id) { ed.doc.get(id).cloned() } else { None }
    };
    let have = world.resource::<Ents>().roots.get(&id).copied();
    match (have, want) {
        (None, None) => {}
        (Some(root), None) => {
            world.entity_mut(root).despawn();
            let mut ents = world.resource_mut::<Ents>();
            ents.roots.remove(&id);
            ents.pick.remove(&id);
            ents.layer.remove(&id);
            ents.thing.remove(&id);
            ents.mine.remove(&id);
            ents.markers.remove(&id);
            ents.backstage.remove(&id);
            ents.poses.remove(&id);
        }
        (have, Some(e)) => {
            let kind = kind_of(&e);
            if matches!(kind, Kind::Model { .. }) && !world.contains_resource::<Lib>() {
                return;
            }
            let pose = pose_of(&e);
            if let Some(root) = have {
                let same = world.get::<Kind>(root).map(|k| *k == kind).unwrap_or(false)
                    && world.get::<EntPose>(root).map(|p| p.0 == pose).unwrap_or(false);
                if same {
                    let tf = ent_transform(&e);
                    world.entity_mut(root).insert(tf);
                    update_pick(world, id, &tf, &kind, pose);
                    return;
                }
                world.entity_mut(root).despawn();
            }
            let root = spawn_ent(world, id, &e);
            world.resource_mut::<Ents>().roots.insert(id, root);
        }
    }
}

/// Reads which entities have a record in the owner edits (the id map edits.py keeps next to the working
/// copy) and marks them as mine; other documents have none.
pub fn read_recorded(world: &mut World) {
    let file = {
        let paths = &world.resource::<crate::AppPaths>().0;
        let ed = world.resource::<Editor>();
        crate::app::recent::same_path(&ed.doc.path, &paths.edit_vmf()).then(|| paths.edit_dir.join(".snapshot.json"))
    };
    let ids: HashSet<u64> = file
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&t).ok())
        .map(|m| m.keys().filter_map(|k| k.parse().ok()).collect())
        .unwrap_or_default();
    let ids: HashSet<u64> = {
        let mut ed = world.resource_mut::<Editor>();
        let at_open = ed.opened_recorded.get_or_insert_with(|| ids.clone());
        ids.intersection(at_open).copied().collect()
    };
    let mine: Vec<(u64, bool)> = {
        let ed = world.resource::<Editor>();
        let all: HashSet<u64> = ed.recorded.union(&ids).copied().collect();
        all.into_iter().map(|id| (id, ids.contains(&id) || ed.touched.contains(&id) || ed.doc.get(id).is_some_and(|e| e.get(crate::owner::MARK).is_some()))).collect()
    };
    world.resource_mut::<Editor>().recorded = ids;
    let mut ents = world.resource_mut::<Ents>();
    for (id, m) in mine {
        if !ents.pick.contains_key(&id) {
            continue;
        }
        if m {
            ents.mine.insert(id);
        } else {
            ents.mine.remove(&id);
        }
    }
}

pub fn spawn_all(world: &mut World) {
    let list: Vec<(u64, Ent)> = world.resource::<Editor>().doc.points().map(|(id, e)| (id, e.clone())).collect();
    for (id, e) in list {
        let root = spawn_ent(world, id, &e);
        world.resource_mut::<Ents>().roots.insert(id, root);
    }
}

/// Applies new states and records them as one undo step. Returns the changed ids.
pub fn apply(world: &mut World, label: &str, states: Vec<(u64, Option<Ent>)>) -> Result<Vec<u64>, String> {
    apply_stroke(world, label, states, None)
}

/// [`apply`] that adds to the previous undo step when it belongs to the same stroke.
pub fn apply_stroke(world: &mut World, label: &str, states: Vec<(u64, Option<Ent>)>, stroke: Option<u64>) -> Result<Vec<u64>, String> {
    apply_full(world, label, states, Vec::new(), stroke)
}

/// [`apply_stroke`] with keyvalues and outputs of brush entities in the same step: (id, before, after).
pub fn apply_full(world: &mut World, label: &str, states: Vec<(u64, Option<Ent>)>, heads: Vec<(u64, crate::doc::Head, crate::doc::Head)>, stroke: Option<u64>) -> Result<Vec<u64>, String> {
    apply_mixed_inner(world, label, states, Vec::new(), heads, stroke, Vec::new(), None).map(|(_, _, ids)| ids)
}

/// Keyvalues of brush entities changed as part of the last undo step (their brushes moved in it).
pub fn join_heads(world: &mut World, heads: Vec<(u64, crate::doc::Head, crate::doc::Head)>) -> Result<(), String> {
    if heads.is_empty() {
        return Ok(());
    }
    crate::collab::client::allow_edit(world)?;
    let mut brushes = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        for (id, _, after) in &heads {
            brushes.extend(ed.doc.set_head(*id, after)?);
        }
        ed.revision += 1;
    }
    if !brushes.is_empty() {
        crate::brushes::changed(world, &brushes);
    }
    let mut h = world.resource_mut::<History>();
    match h.undo.last_mut() {
        Some(g) => {
            for (id, before, after) in heads {
                match g.heads.iter_mut().find(|c| c.0 == id) {
                    Some(c) => c.2 = after,
                    None => g.heads.push((id, before, after)),
                }
            }
        }
        None => {
            h.redo.clear();
            h.branch += 1;
            h.undo.push(Group { label: "Ключи".into(), heads, ..Default::default() });
        }
    }
    Ok(())
}

/// Point entities changed as part of the last undo step: what goes with an edit the person made.
pub fn join_states(world: &mut World, states: Vec<(u64, Option<Ent>)>) -> Result<(), String> {
    if states.is_empty() {
        return Ok(());
    }
    crate::collab::client::allow_edit(world)?;
    if crate::collab::client::waiting_for_ids(world) {
        check_existing(&world.resource::<Editor>().doc, &states, &[])?;
    }
    let mut changes = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        for (id, after) in states {
            let before = ed.doc.get(id).cloned();
            if before == after {
                continue;
            }
            ed.doc.put(id, after.clone())?;
            changes.push(Change { id, before, after });
        }
        if changes.is_empty() {
            return Ok(());
        }
        ed.revision += 1;
        for c in &changes {
            ed.retouch(c.id, &c.before);
        }
        for c in changes.iter_mut() {
            c.after = ed.doc.get(c.id).cloned();
        }
    }
    for c in &changes {
        sync(world, c.id);
        if c.after.is_none() {
            world.resource_mut::<Selection>().ids.remove(&c.id);
        }
    }
    let mut h = world.resource_mut::<History>();
    match h.undo.last_mut() {
        Some(g) => g.changes.extend(changes),
        None => {
            h.redo.clear();
            h.branch += 1;
            h.undo.push(Group { label: "Счёт".into(), changes, ..Default::default() });
        }
    }
    Ok(())
}

/// Point entities and brushes changed as one undo step: (id, new state) for each.
pub fn apply_mixed(world: &mut World, label: &str, ents: Vec<(u64, Option<Ent>)>, solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>) -> Result<(), String> {
    apply_mixed_inner(world, label, ents, solids, Vec::new(), None, Vec::new(), None).map(|_| ())
}

/// Like [`apply_mixed`], marking the undo step as a strict structural ground-size transaction.
/// Returns the step's unique `strict_id` if anything changed, or `None` for a no-op.
pub fn apply_mixed_strict(
    world: &mut World,
    label: &str,
    ents: Vec<(u64, Option<Ent>)>,
    solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>,
) -> Result<Option<u64>, String> {
    let sid = STRICT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (_, changed, _) = apply_mixed_inner(world, label, ents, solids, Vec::new(), None, Vec::new(), Some(sid))?;
    Ok(changed.then_some(sid))
}

/// Like [`apply_mixed`], also creating `groups` atomically inside the same revision and undo step.
/// Returns the number of groups actually created.
pub fn apply_mixed_groups(
    world: &mut World,
    label: &str,
    ents: Vec<(u64, Option<Ent>)>,
    solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>,
    groups: Vec<Vec<u64>>,
) -> Result<usize, String> {
    apply_mixed_inner(world, label, ents, solids, Vec::new(), None, groups, None).map(|(n, _, _)| n)
}

fn check_existing(doc: &Doc, ents: &[(u64, Option<Ent>)], solids: &[(u64, Option<String>, crate::doc::SolidOwner)]) -> Result<(), String> {
    let wait = crate::collab::client::WAIT_IDS;
    if ents.iter().any(|(id, e)| e.is_some() && !doc.has_slot(*id)) {
        return Err(wait.into());
    }
    let existing: HashSet<_> = solids.iter().filter_map(|(id, _, _)| doc.solid(*id).or_else(|| doc.solid_orig(*id)))
        .flat_map(crate::doc::text_ids).collect();
    for (id, text, _) in solids {
        let Some(text) = text else { continue };
        if doc.solid_owner(*id).is_none() || crate::doc::text_ids(text).iter().any(|i| !existing.contains(i)) {
            return Err(wait.into());
        }
    }
    Ok(())
}

/// Like apply_mixed; changes with the same `stroke` as the last step join it (a dragged number is one undo).
pub fn apply_mixed_stroke(
    world: &mut World,
    label: &str,
    ents: Vec<(u64, Option<Ent>)>,
    solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>,
    stroke: Option<u64>,
) -> Result<(), String> {
    apply_mixed_inner(world, label, ents, solids, Vec::new(), stroke, Vec::new(), None).map(|_| ())
}

fn apply_mixed_inner(
    world: &mut World,
    label: &str,
    ents: Vec<(u64, Option<Ent>)>,
    solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)>,
    heads: Vec<(u64, crate::doc::Head, crate::doc::Head)>,
    stroke: Option<u64>,
    groups: Vec<Vec<u64>>,
    strict_id: Option<u64>,
) -> Result<(usize, bool, Vec<u64>), String> {
    if ents.is_empty() && solids.is_empty() && heads.is_empty() {
        return Ok((0, false, Vec::new()));
    }
    crate::collab::client::allow_edit(world)?;
    let mut changes = Vec::new();
    let mut sch = Vec::new();
    let mut head_changes: Vec<(u64, crate::doc::Head, crate::doc::Head)> = Vec::new();
    let mut head_brushes: Vec<u64> = Vec::new();
    let mut shells: Vec<Shell> = Vec::new();
    let mut ents = ents;
    let mut solids = solids;
    let mut heads = heads;
    let mut groups = groups;
    let wait = crate::collab::client::waiting_for_ids(world);
    let door_infos = crate::modeldoor::preload_infos(world, &ents, &solids, &heads);
    let mut added_groups: Vec<Vec<u64>> = Vec::new();
    let mut group_res = world.remove_resource::<crate::tools::Groups>();
    let apply_res: Result<(), String> = (|| {
        let mut ed = world.resource_mut::<Editor>();
        crate::ladder::follow(&mut ed.doc, &mut ents);
        crate::modeldoor::follow(&mut ed.doc, &door_infos, &mut ents, &mut solids, &mut heads, &mut groups)?;
        if wait { check_existing(&ed.doc, &ents, &solids)?; }
        for (id, after) in ents {
            let before = ed.doc.get(id).cloned();
            if before.is_some() && after.is_none() && !ed.doc.is_point(id) {
                return Err(format!("{id}: a brush entity goes away with its brushes"));
            }
            if before != after {
                changes.push(Change { id, before, after });
            }
        }
        for (id, after, owner) in solids {
            let before = ed.doc.solid(id).map(str::to_string);
            // a brush already there stays under its entity whatever the change names: undo checks against that
            let owner = ed.doc.solid_owner(id).cloned().unwrap_or(owner);
            if before != after {
                if let crate::doc::SolidOwner::Entity(e) = owner {
                    if !shells.iter().any(|s| s.0 == e) {
                        if let Some((h, rest)) = ed.doc.shell(e) {
                            shells.push((e, h, rest));
                        }
                    }
                }
                sch.push(SolidChange { id, before, after, owner });
            }
        }
        for (id, before, after) in heads {
            if before != after {
                head_changes.push((id, before, after));
            }
        }
        // all of it or none: what went in is taken back when a later part fails
        let mut put = 0;
        let mut res = changes.iter().try_for_each(|c| {
            ed.doc.put(c.id, c.after.clone())?;
            put += 1;
            Ok::<(), String>(())
        });
        let mut done: Vec<&SolidChange> = Vec::new();
        if res.is_ok() {
            res = sch.iter().try_for_each(|c| {
                if ed.doc.solid_owner(c.id).is_some() {
                    ed.doc.put_solid(c.id, c.after.clone())?;
                } else if let Some(t) = &c.after {
                    ed.doc.add_solid(c.id, t.clone(), c.owner.clone())?;
                } else {
                    return Ok(());
                }
                done.push(c);
                Ok(())
            });
        }
        // after the brushes: a new brush entity lives in its brushes
        let mut heads_done = 0;
        if res.is_ok() {
            res = head_changes.iter().try_for_each(|(id, _, h)| {
                let s = ed.doc.set_head(*id, h)?;
                head_brushes.extend(s);
                heads_done += 1;
                Ok(())
            });
        }
        let mut before_groups = None;
        if res.is_ok() && !groups.is_empty() {
            let gr = group_res.get_or_insert_with(Default::default);
            before_groups = Some((gr.list.clone(), gr.of.clone()));
            added_groups = gr.add_groups(&ed.doc, &groups);
            if !added_groups.is_empty() {
                res = crate::tools::persist_groups(gr, &mut ed.doc);
            }
        }
        if let Err(e) = res {
            if let (Some(gr), Some((list, of))) = (group_res.as_mut(), before_groups) {
                gr.list = list;
                gr.of = of;
            }
            for (id, before, _) in head_changes[..heads_done].iter().rev() {
                let _ = ed.doc.set_head(*id, before);
            }
            for c in done.into_iter().rev() {
                let _ = ed.doc.put_solid(c.id, c.before.clone());
                if c.before.is_none() {
                    ed.doc.discard_refused_slot(&crate::doc::NetKey::Solid(c.id));
                }
            }
            for c in changes[..put].iter().rev() {
                let _ = ed.doc.put(c.id, c.before.clone());
                if c.before.is_none() {
                    ed.doc.discard_refused_slot(&crate::doc::NetKey::Ent(c.id));
                }
            }
            ed.doc.prune_unchanged_net();
            return Err(e);
        }
        if !changes.is_empty() || !sch.is_empty() || !head_changes.is_empty() || !added_groups.is_empty() {
            ed.revision += 1;
        }
        for c in &changes {
            ed.retouch(c.id, &c.before);
        }
        for c in changes.iter_mut() {
            c.after = ed.doc.get(c.id).cloned();
        }
        Ok(())
    })();
    if let Some(gr) = group_res {
        world.insert_resource(gr);
    }
    apply_res?;
    let ids: Vec<u64> = changes.iter().map(|c| c.id).collect();
    for id in &ids {
        sync(world, *id);
    }
    let mut sids: Vec<u64> = sch.iter().map(|c| c.id).collect();
    for id in head_brushes {
        if !sids.contains(&id) {
            sids.push(id);
        }
    }
    if !sids.is_empty() {
        let _s = info_span!("brushes_changed", n = sids.len()).entered();
        crate::brushes::changed(world, &sids);
    }
    if let Some(mut sel) = world.get_resource_mut::<Selection>() {
        for c in &changes {
            if c.after.is_none() {
                sel.ids.remove(&c.id);
            }
        }
    }
    if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
        for c in &sch {
            if c.after.is_none() {
                bs.ids.remove(&c.id);
            }
        }
    }
    let group_count = added_groups.len();
    let changed = !changes.is_empty() || !sch.is_empty() || !head_changes.is_empty() || !added_groups.is_empty();
    if changed {
        let mut h = world.resource_mut::<History>();
        h.redo.clear();
        h.branch += 1;
        match h.undo.last_mut() {
            Some(g) if strict_id.is_none() && !g.strict_ground_size && stroke.is_some() && g.stroke == stroke && g.label == label => {
                g.changes.extend(changes);
                g.groups.extend(added_groups);
                for sh in shells {
                    if !g.shells.iter().any(|s| s.0 == sh.0) {
                        g.shells.push(sh);
                    }
                }
                let mut at: HashMap<u64, usize> = g.solids.iter().enumerate().map(|(i, o)| (o.id, i)).collect();
                for c in sch {
                    match at.get(&c.id) {
                        Some(&i) => g.solids[i].after = c.after,
                        None => {
                            at.insert(c.id, g.solids.len());
                            g.solids.push(c);
                        }
                    }
                }
                for (id, before, after) in head_changes {
                    match g.heads.iter_mut().find(|c| c.0 == id) {
                        Some(c) => c.2 = after,
                        None => g.heads.push((id, before, after)),
                    }
                }
            }
            _ => h.undo.push(Group {
                label: label.to_string(),
                changes,
                solids: sch,
                heads: head_changes,
                stroke,
                shells,
                groups: added_groups,
                strict_ground_size: strict_id.is_some(),
                strict_id,
                ..Default::default()
            }),
        }
    }
    Ok((group_count, changed, ids))
}

/// A world keyvalue (the sky) changed as one undo step.
pub fn apply_world_key(world: &mut World, label: &str, key: &str, value: String) -> Result<(), String> {
    apply_world_key_stroke(world, label, key, Some(value), None)
}

/// A world keyvalue set (or dropped) as part of the last undo step when that step has the same stroke and
/// label, else as a step of its own.
pub fn apply_world_key_stroke(world: &mut World, label: &str, key: &str, value: Option<String>, stroke: Option<u64>) -> Result<(), String> {
    crate::collab::client::allow_edit(world)?;
    let before = {
        let mut ed = world.resource_mut::<Editor>();
        let before = ed.doc.world_key(key);
        if before == value {
            return Ok(());
        }
        ed.doc.set_world_key(key, value.clone())?;
        ed.revision += 1;
        before
    };
    let mut h = world.resource_mut::<History>();
    h.redo.clear();
    h.branch += 1;
    match h.undo.last_mut() {
        Some(g) if stroke.is_some() && g.stroke == stroke && g.label == label => g.world.push((key.to_string(), before, value)),
        _ => h.undo.push(Group { label: label.to_string(), stroke, world: vec![(key.to_string(), before, value)], ..Default::default() }),
    }
    Ok(())
}

/// A step that only queues brush records for dropping at save (or adds them to the step just made).
pub fn queue_forget(world: &mut World, label: &str, keys: Vec<String>, join_last: bool) {
    let mut ed = world.resource_mut::<Editor>();
    let keys: Vec<String> = keys.into_iter().filter(|k| !ed.forget.contains(k)).collect();
    if keys.is_empty() {
        return;
    }
    ed.forget.extend(keys.iter().cloned());
    ed.revision += 1;
    let mut h = world.resource_mut::<History>();
    match h.undo.last_mut() {
        Some(g) if join_last => g.forget.extend(keys),
        _ => {
            h.redo.clear();
            h.branch += 1;
            h.undo.push(Group { label: label.to_string(), forget: keys, ..Default::default() });
        }
    }
}

/// What undo did to the document, to take it back when the rest of the step cannot be applied.
enum Back {
    Ent(u64, Option<Ent>),
    World(String, Option<String>),
    Solid(u64, Option<String>),
    Head(u64, crate::doc::Head),
    Extra(u64, Option<String>),
    Cordons(Option<String>),
}

pub fn undo(world: &mut World, redo: bool) -> Option<String> {
    if let Err(text) = crate::collab::client::allow_edit(world) {
        world.resource_mut::<History>().failed = Some(text);
        return None;
    }
    let g = {
        let mut h = world.resource_mut::<History>();
        h.failed = None;
        if redo { h.redo.pop() } else { h.undo.pop() }
    }?;
    // after a save the file is re-read: a brush gone from it comes back as a new one, inside its own entity,
    // which a save may have dropped too and which then comes back with its id and keyvalues
    let blocked = {
        let ed = world.resource::<Editor>();
        g.solids.iter().find_map(|c| {
            let state = if redo { &c.after } else { &c.before };
            if state.is_none() || ed.doc.solid_owner(c.id).is_some() || c.owner_now(&ed.doc, &g.shells, &g.heads).is_some() {
                return None;
            }
            let there = c.owner.entity().is_some_and(|e| ed.doc.has_slot(e) || ed.doc.head(e).is_some());
            Some(if there { CHANGED } else { GONE }.to_string())
        })
    };
    // a save already dropped these records from the owner edits: nothing left to take back
    let blocked = blocked.or_else(|| {
        let ed = world.resource::<Editor>();
        (!redo && !g.forget.is_empty() && !g.forget.iter().any(|k| ed.forget.contains(k))).then(|| "правки блоков уже удалены из файла правок при сохранении".to_string())
    });
    // in shared editing a step goes back only over the things as it left them
    let blocked = blocked.or_else(|| crate::collab::client::undo_refusal(world, &g, redo));
    if let Some(why) = blocked {
        let mut h = world.resource_mut::<History>();
        h.failed = Some(why);
        if redo { h.redo.push(g) } else { h.undo.push(g) }
        return None;
    }
    let strict_base = (g.strict_ground_size && crate::collab::client::active(world)).then(|| crate::collab::client::current_seq(world));
    let mut head_brushes: Vec<u64> = Vec::new();
    let mut group_res = if !g.groups.is_empty() {
        Some(world.remove_resource::<crate::tools::Groups>().unwrap_or_default())
    } else {
        None
    };
    let apply_err: Option<String> = {
        let mut ed = world.resource_mut::<Editor>();
        // all of the step or none of it: what went in is taken back in reverse when a part fails
        let mut back: Vec<Back> = Vec::new();
        let mut touched: Vec<(u64, Option<Ent>)> = Vec::new();
        let mut before_groups = None;
        let res = (|| -> Result<(), String> {
            // one step may change an entity more than once (a stroke): undo walks back, redo forward
            let order: Box<dyn Iterator<Item = &Change>> = if redo { Box::new(g.changes.iter()) } else { Box::new(g.changes.iter().rev()) };
            for c in order {
                let state = if redo { c.after.clone() } else { c.before.clone() };
                let prev = ed.doc.get(c.id).cloned();
                ed.doc.put(c.id, state)?;
                back.push(Back::Ent(c.id, prev.clone()));
                touched.push((c.id, prev));
            }
            let order: Box<dyn Iterator<Item = &(String, Option<String>, Option<String>)>> = if redo { Box::new(g.world.iter()) } else { Box::new(g.world.iter().rev()) };
            for (k, before, after) in order {
                let prev = ed.doc.world_key(k);
                ed.doc.set_world_key(k, if redo { after.clone() } else { before.clone() })?;
                back.push(Back::World(k.clone(), prev));
            }
            let order: Box<dyn Iterator<Item = &SolidChange>> = if redo { Box::new(g.solids.iter()) } else { Box::new(g.solids.iter().rev()) };
            for c in order {
                let mut state = if redo { c.after.clone() } else { c.before.clone() };
                let prev = ed.doc.solid(c.id).map(str::to_string);
                // in shared editing others may have worked the same ground since: a stroke puts back its own numbers
                if crate::collab::client::shared() && !g.strict_ground_size {
                    if let Some(t) = prev.as_deref().filter(|p| Some(*p) != (if redo { c.before.as_deref() } else { c.after.as_deref() })) {
                        if let Some(merged) = crate::collab::client::ground_step(t, c.before.as_deref(), c.after.as_deref(), redo) {
                            state = Some(merged);
                        }
                    }
                }
                if let Some(now) = ed.doc.solid_owner(c.id) {
                    // a brush moved under another entity since: its old text does not belong there
                    if now.entity() != c.owner.entity() {
                        return Err(CHANGED.to_string());
                    }
                    ed.doc.put_solid(c.id, state)?;
                } else if let Some(t) = state {
                    let o = c.owner_now(&ed.doc, &g.shells, &g.heads).ok_or(GONE)?;
                    if let (crate::doc::SolidOwner::New { id, .. }, Some(sh)) = (&o, g.shells.iter().find(|s| Some(s.0) == c.owner.entity())) {
                        if !ed.doc.has_slot(*id) {
                            back.push(Back::Extra(*id, ed.doc.extra(*id).map(str::to_string)));
                            ed.doc.set_extra(*id, sh.2.clone());
                        }
                    }
                    ed.doc.add_solid(c.id, t, o)?;
                } else {
                    continue;
                }
                back.push(Back::Solid(c.id, prev));
            }
            // after the brushes: a new brush entity lives in its brushes
            let order: Box<dyn Iterator<Item = &(u64, crate::doc::Head, crate::doc::Head)>> = if redo { Box::new(g.heads.iter()) } else { Box::new(g.heads.iter().rev()) };
            for (id, before, after) in order {
                let prev = ed.doc.head(*id);
                head_brushes.extend(ed.doc.set_head(*id, if redo { after } else { before })?);
                if let Some(p) = prev {
                    back.push(Back::Head(*id, p));
                }
            }
            if let Some((before, after)) = &g.cordons {
                back.push(Back::Cordons(ed.doc.cordons_text()));
                ed.doc.set_cordons(if redo { after.clone() } else { before.clone() });
            }
            if let Some(gr) = group_res.as_mut() {
                before_groups = Some((gr.list.clone(), gr.of.clone()));
                let changed = if redo {
                    !gr.add_groups(&ed.doc, &g.groups).is_empty()
                } else {
                    gr.remove_groups(&g.groups)
                };
                if changed {
                    crate::tools::persist_groups(gr, &mut ed.doc)?;
                }
            }
            Ok(())
        })();
        match res {
            Ok(()) => {
                for (id, prev) in &touched {
                    ed.retouch(*id, prev);
                }
                None
            }
            Err(e) => {
                warn!("undo: step «{}» not applied, taken back: {e}", g.label);
                if let (Some(gr), Some((list, of))) = (group_res.as_mut(), before_groups) {
                    gr.list = list;
                    gr.of = of;
                }
                for b in back.into_iter().rev() {
                    let _ = match b {
                        Back::Ent(id, prev) => {
                            let r = ed.doc.put(id, prev.clone());
                            if prev.is_none() {
                                ed.doc.discard_refused_slot(&crate::doc::NetKey::Ent(id));
                            }
                            r
                        }
                        Back::World(k, prev) => ed.doc.set_world_key(&k, prev),
                        Back::Solid(id, prev) => {
                            let r = ed.doc.put_solid(id, prev.clone());
                            if prev.is_none() {
                                ed.doc.discard_refused_slot(&crate::doc::NetKey::Solid(id));
                            }
                            r
                        }
                        Back::Head(id, prev) => ed.doc.set_head(id, &prev).map(|_| ()),
                        Back::Extra(id, prev) => {
                            ed.doc.set_extra(id, prev.unwrap_or_default());
                            Ok(())
                        }
                        Back::Cordons(prev) => {
                            ed.doc.set_cordons(prev);
                            Ok(())
                        }
                    };
                }
                ed.doc.prune_unchanged_net();
                Some(if e.starts_with("группы не записаны:") { e } else { CHANGED.to_string() })
            }
        }
    };
    if let Some(gr) = group_res {
        world.insert_resource(gr);
    }
    if let Some(why) = apply_err {
        let mut h = world.resource_mut::<History>();
        h.failed = Some(why);
        if redo { h.redo.push(g) } else { h.undo.push(g) }
        return None;
    }
    {
        let mut ed = world.resource_mut::<Editor>();
        if redo {
            for k in &g.forget {
                if !ed.forget.contains(k) {
                    ed.forget.push(k.clone());
                }
            }
        } else {
            ed.forget.retain(|k| !g.forget.contains(k));
        }
        ed.revision += 1;
    }
    if !g.forget.is_empty() {
        world.resource_mut::<crate::brushes::Brushes>().rev += 1;
    }
    let mut sids: Vec<u64> = g.solids.iter().map(|c| c.id).collect();
    sids.extend(head_brushes.into_iter().filter(|id| !g.solids.iter().any(|c| c.id == *id)));
    if !sids.is_empty() {
        crate::brushes::changed(world, &sids);
    }
    let mut seen = HashSet::new();
    for c in &g.changes {
        if seen.insert(c.id) {
            sync(world, c.id);
        }
    }
    if let Some(mut sel) = world.get_resource_mut::<Selection>() {
        for c in &g.changes {
            let exists = if redo { c.after.is_some() } else { c.before.is_some() };
            if !exists {
                sel.ids.remove(&c.id);
            }
        }
    }
    if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
        for c in &g.solids {
            let exists = if redo { c.after.is_some() } else { c.before.is_some() };
            if !exists {
                bs.ids.remove(&c.id);
            }
        }
    }
    // redo of an addition picks what came back, as the addition itself did
    if redo && !g.strict_ground_size {
        let ents: BTreeSet<u64> = g.changes.iter().filter(|c| c.before.is_none() && c.after.is_some()).map(|c| c.id).collect();
        let mut solids: BTreeSet<u64> = g.solids.iter().filter(|c| c.before.is_none() && c.after.is_some()).map(|c| c.id).collect();
        // a brush entity that grew (a text with more letters) is picked whole
        {
            let ed = world.resource::<Editor>();
            let grown: BTreeSet<u64> = solids.iter().filter_map(|id| ed.doc.solid_owner(*id).and_then(|o| o.entity())).collect();
            if !grown.is_empty() {
                solids.extend(ed.doc.solids().filter(|(_, o)| o.entity().is_some_and(|e| grown.contains(&e))).map(|(s, _)| s));
            }
        }
        if !ents.is_empty() || !solids.is_empty() {
            if let Some(mut sel) = world.get_resource_mut::<Selection>() {
                sel.ids = ents;
            }
            if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
                bs.ids = solids;
                bs.seed = None;
                bs.reach = None;
            }
        }
    }
    if g.strict_ground_size && world.contains_resource::<crate::groundsel::GroundSel>() && world.contains_resource::<crate::terrain::Terrain>() {
        let mut cur = world.resource::<crate::groundsel::GroundSel>().ids.clone();
        if !cur.is_empty() {
            for c in &g.solids {
                let target = if redo { &c.after } else { &c.before };
                if target.is_some() {
                    cur.insert(c.id);
                } else {
                    cur.remove(&c.id);
                }
            }
            crate::groundsel::reselect(world, cur);
        }
    }
    let label = g.label.clone();
    let strict_id = g.strict_id;
    let mut h = world.resource_mut::<History>();
    if redo { h.undo.push(g) } else { h.redo.push(g) }
    drop(h);
    if let Some(base_seq) = strict_base {
        let hist = strict_id.map(|id| if redo { crate::collab::client::StrictHistory::Redo(id) } else { crate::collab::client::StrictHistory::Undo(id) });
        crate::collab::client::flush_strict(world, base_seq, hist);
    }
    Some(label)
}

pub struct RayHit {
    pub t: f32,
    pub normal: Vec3,
    pub id: Option<u64>,
}

/// Closest hit of a world-space ray on brushes and visible entities, skipping `skip`.
pub fn cast(world: &World, o: Vec3, d: Vec3, skip: &HashSet<u64>, with_entities: bool) -> Option<RayHit> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let lib = world.resource::<Lib>();
    let view = world.resource::<ViewState>();
    let mut best: Option<RayHit> = ed.world_bvh.ray(o, d, 1e7).map(|h| RayHit { t: h.t, normal: h.normal, id: None });
    if !with_entities {
        return best;
    }
    let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
    let mut cands: Vec<(f32, u64)> = ents
        .pick
        .iter()
        .filter(|(id, _)| !skip.contains(id) && !view.hidden.contains(id) && !view.culled.contains(id))
        .filter_map(|(id, p)| pick::slab(o, inv, p.lo, p.hi).map(|t| (t, *id)))
        .collect();
    cands.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (t0, id) in cands {
        if best.as_ref().map(|b| t0 > b.t).unwrap_or(false) {
            break;
        }
        let p = &ents.pick[&id];
        let pose = ents.poses.get(&id).copied().unwrap_or(crate::model::ModelPose::Rest);
        let hit: Option<Hit> = match &p.model {
            Some(m) => lib.models.get(m).and_then(|rt| pick::ray_model(rt.bvh_for(pose), &p.world_from_local, o, d, 1e7)),
            None => Some(Hit { t: t0, normal: -d, along: false }),
        };
        if let Some(h) = hit {
            if best.as_ref().map(|b| h.t < b.t).unwrap_or(true) {
                best = Some(RayHit { t: h.t, normal: h.normal, id: Some(id) });
            }
        }
    }
    best
}

/// New origin that puts the entity's lowest point on the surface under its footprint (see `ground`).
pub fn ground_origin(world: &World, id: u64, skip: &HashSet<u64>) -> Option<Vec3> {
    let p = world.resource::<Ents>().pick.get(&id)?.clone();
    let g = crate::ground::under(world, id, skip)?;
    let origin = p.world_from_local.transform_point3(Vec3::ZERO);
    Some(origin + Vec3::Y * (g.y + crate::ground::lift_of(world, id) - p.lo.y))
}

pub fn snap_value(v: f32, step: f32) -> f32 {
    if step <= 0.0 { v } else { (v / step).round() * step }
}

/// Keyvalues for a new prop of a model, the way the palette and Hammer write them.
pub fn new_prop(class: &str, model: &str, origin: [f32; 3], angles: [f32; 3], skin: usize) -> Ent {
    let mut kv: Vec<(String, String)> = vec![
        ("classname".into(), class.into()),
        ("angles".into(), fmt_vec3(angles)),
        ("fademindist".into(), "-1".into()),
        ("fadescale".into(), "1".into()),
        ("model".into(), model.into()),
        ("skin".into(), skin.to_string()),
        ("solid".into(), "6".into()),
        ("disableshadows".into(), "0".into()),
    ];
    if class == "prop_static" {
        kv.push(("screenspacefade".into(), "0".into()));
    } else {
        kv.push(("DefaultAnim".into(), String::new()));
        kv.push(("RandomAnimation".into(), "0".into()));
        kv.push(("spawnflags".into(), "0".into()));
    }
    kv.push(("origin".into(), fmt_vec3(origin)));
    Ent { kv, subs: String::new() }
}

pub fn new_light(origin: [f32; 3], color: [u8; 3], brightness: f32) -> Ent {
    let kv = vec![
        ("classname".into(), "light".into()),
        ("_light".into(), format!("{} {} {} {}", color[0], color[1], color[2], fmt_num(brightness))),
        ("_lightHDR".into(), "-1 -1 -1 1".into()),
        ("_lightscaleHDR".into(), "1".into()),
        ("_quadratic_attn".into(), "1".into()),
        ("_fifty_percent_distance".into(), "110".into()),
        ("_zero_percent_distance".into(), "380".into()),
        ("origin".into(), fmt_vec3(origin)),
    ];
    Ent { kv, subs: String::new() }
}

/// Copy of an entity without its identity: the id is assigned on insert, the edit mark belongs to the original.
pub fn clone_for_copy(e: &Ent) -> Ent {
    let mut c = e.clone();
    c.remove("id");
    c.remove("hammerid");
    c.remove("wf_edit");
    c
}

pub fn model_info(world: &mut World, path: &str) -> Option<scene::ModelInfo> {
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|_, mut mats: Mut<Assets<WfMaterial>>| {
                    lib.ensure(&[path.to_string()], &mut images, &mut meshes, &mut mats);
                })
            })
        });
        lib.models.get(path).map(|m| m.info.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::SolidOwner;

    const MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\t\"targetname\" \"mine\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n\teditor\n\t{\n\t\t\"visgroupid\" \"3\"\n\t}\n}\n";

    #[test]
    fn undo_puts_a_brush_back_only_under_its_own_entity() {
        let mut d = Doc::from_text("x.vmf".into(), MAP.into()).unwrap();
        let (h, rest) = d.shell(9).unwrap();
        let shells = vec![(9, h, rest)];
        let c = SolidChange { id: 10, before: d.solid(10).map(str::to_string), after: None, owner: SolidOwner::Entity(9) };
        assert_eq!(c.owner_now(&d, &shells, &[]), Some(SolidOwner::Entity(9)));
        // the save dropped it: written anew with its keys
        d.put_solid(10, None).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        match c.owner_now(&d, &shells, &[]) {
            Some(SolidOwner::New { id: 9, kv, .. }) => assert!(kv.iter().any(|(k, v)| k == "targetname" && v == "mine")),
            o => panic!("{o:?}"),
        }
        // the file changed outside and id 9 is now a light: never under that
        let other = MAP.replace("\t\"classname\" \"func_detail\"\n\t\"targetname\" \"mine\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n", "\t\"classname\" \"light\"\n\t\"origin\" \"0 0 0\"\n");
        let d = Doc::from_text("x.vmf".into(), other).unwrap();
        assert!(d.has_slot(9));
        assert_eq!(c.owner_now(&d, &shells, &[]), None);
    }

    fn world_with(d: Doc, g: Group) -> World {
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc: d,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: HashSet::new(),
            found: HashMap::new(),
            unrecorded: None,
            forget: Vec::new(),
            recorded: HashSet::new(),
            opened_recorded: None,
        });
        let mut h = History::default();
        h.undo.push(g);
        w.insert_resource(h);
        w
    }

    fn step(solids: Vec<SolidChange>, shells: Vec<Shell>) -> Group {
        Group { label: "t".into(), solids, shells, ..Default::default() }
    }

    /// Brush 10 under entity 11 instead of 9; entity 9 is not in the file.
    fn moved_map() -> String {
        MAP.replace("\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\t\"targetname\" \"mine\"\n", "\t\"id\" \"11\"\n\t\"classname\" \"func_detail\"\n\t\"targetname\" \"other\"\n")
    }

    #[test]
    fn undo_leaves_a_brush_that_went_under_another_entity() {
        let d = Doc::from_text("x.vmf".into(), moved_map()).unwrap();
        let now = d.solid(10).unwrap().to_string();
        let c = SolidChange { id: 10, before: Some(now.replace("\"id\" \"10\"", "\"id\" \"10\"\n\t\t\"x\" \"1\"")), after: Some(now.clone()), owner: SolidOwner::Entity(9) };
        let mut w = world_with(d, step(vec![c], Vec::new()));
        assert!(undo(&mut w, false).is_none());
        assert_eq!(w.resource::<History>().failed.as_deref(), Some(CHANGED));
        assert_eq!(w.resource::<History>().undo.len(), 1, "the step stays to be tried again");
        let ed = w.resource::<Editor>();
        assert_eq!(ed.doc.solid(10), Some(now.as_str()));
        assert_eq!(ed.doc.solid_owner(10).and_then(|o| o.entity()), Some(11));
    }

    #[test]
    fn a_failed_undo_takes_back_the_entity_it_wrote_again() {
        // the step brings back brush 20 in entity 9, which a save dropped, then meets brush 10 under 11
        let d = Doc::from_text("x.vmf".into(), moved_map()).unwrap();
        let now = d.solid(10).unwrap().to_string();
        let back = now.replace("\"id\" \"10\"", "\"id\" \"20\"");
        let head = crate::doc::Head { kv: vec![("id".into(), "9".into()), ("classname".into(), "func_detail".into()), ("targetname".into(), "mine".into())], conn: String::new() };
        let shells = vec![(9, head, "\teditor\n\t{\n\t\t\"visgroupid\" \"3\"\n\t}\n".to_string())];
        let fail = SolidChange { id: 10, before: Some(back.replace("20", "10").replace("\"id\" \"10\"", "\"id\" \"10\"\n\t\t\"x\" \"1\"")), after: Some(now), owner: SolidOwner::Entity(9) };
        let again = SolidChange { id: 20, before: Some(back), after: None, owner: SolidOwner::Entity(9) };
        let mut w = world_with(d, step(vec![fail, again], shells));
        assert!(undo(&mut w, false).is_none());
        let ed = w.resource::<Editor>();
        assert!(ed.doc.solid(20).is_none(), "brush 20 taken back");
        assert_eq!(ed.doc.extra(9), None, "and the editor block it set for entity 9");
        assert!(!ed.doc.render().contains("\"targetname\" \"mine\""));
    }

    #[test]
    fn one_step_that_changed_the_class_and_dropped_a_brush_undoes_after_a_save() {
        // parked work laid back as one step: entity 9 became func_brush and lost brush 12; then the map was saved
        let map = MAP.replace("\t{\n\t\t\"id\" \"10\"\n\t}\n", "\t{\n\t\t\"id\" \"10\"\n\t}\n\tsolid\n\t{\n\t\t\"id\" \"12\"\n\t}\n");
        let mut d = Doc::from_text("x.vmf".into(), map).unwrap();
        let (h, rest) = d.shell(9).unwrap();
        let before = d.head(9).unwrap();
        let mut after = before.clone();
        for kv in after.kv.iter_mut().filter(|(k, _)| k == "classname") {
            kv.1 = "func_brush".into();
        }
        let gone = SolidChange { id: 12, before: d.solid(12).map(str::to_string), after: None, owner: SolidOwner::Entity(9) };
        d.put_solid(12, None).unwrap();
        d.set_head(9, &after).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        assert!(d.solid(12).is_none());
        let mut g = step(vec![gone], vec![(9, h, rest)]);
        g.heads = vec![(9, before, after)];
        let mut w = world_with(d, g);
        w.insert_resource(Ents::default());
        w.insert_resource(Selection::default());
        w.insert_resource(crate::brushes::BrushSel::default());
        undo(&mut w, false);
        assert_eq!(w.resource::<History>().failed, None);
        let ed = w.resource::<Editor>();
        assert_eq!(ed.doc.solid_owner(12).and_then(|o| o.entity()), Some(9));
        assert_eq!(ed.doc.head(9).and_then(|h| h.get("classname").map(str::to_string)).as_deref(), Some("func_detail"));
    }

    #[test]
    fn a_class_change_does_not_let_a_brush_go_under_an_entity_changed_since() {
        // as above, but entity 9 was given other keys after the step: it is not the one the step left
        let map = MAP.replace("\t{\n\t\t\"id\" \"10\"\n\t}\n", "\t{\n\t\t\"id\" \"10\"\n\t}\n\tsolid\n\t{\n\t\t\"id\" \"12\"\n\t}\n");
        let mut d = Doc::from_text("x.vmf".into(), map).unwrap();
        let (h, rest) = d.shell(9).unwrap();
        let before = d.head(9).unwrap();
        let mut after = before.clone();
        for kv in after.kv.iter_mut().filter(|(k, _)| k == "classname") {
            kv.1 = "func_brush".into();
        }
        let gone = SolidChange { id: 12, before: d.solid(12).map(str::to_string), after: None, owner: SolidOwner::Entity(9) };
        d.put_solid(12, None).unwrap();
        d.set_head(9, &named(&after, "someone_else")).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        let mut g = step(vec![gone], vec![(9, h, rest)]);
        g.heads = vec![(9, before, after)];
        let mut w = world_with(d, g);
        w.insert_resource(Ents::default());
        w.insert_resource(Selection::default());
        w.insert_resource(crate::brushes::BrushSel::default());
        undo(&mut w, false);
        let ed = w.resource::<Editor>();
        assert_ne!(ed.doc.solid_owner(12).and_then(|o| o.entity()), Some(9));
        assert_eq!(ed.doc.head(9).and_then(|h| h.get("targetname").map(str::to_string)).as_deref(), Some("someone_else"));
    }

    fn live(d: Doc) -> World {
        let mut w = world_with(d, step(Vec::new(), Vec::new()));
        w.resource_mut::<History>().undo.clear();
        w.insert_resource(Ents::default());
        w.insert_resource(Selection::default());
        w.insert_resource(crate::brushes::BrushSel::default());
        w
    }

    fn named(h: &crate::doc::Head, name: &str) -> crate::doc::Head {
        let mut h = h.clone();
        h.kv.retain(|(k, _)| k != "targetname");
        h.kv.push(("targetname".into(), name.into()));
        h
    }

    fn save(w: &mut World) {
        let mut ed = w.resource_mut::<Editor>();
        let t = ed.doc.render();
        ed.doc.rebase(t).unwrap();
    }

    #[test]
    fn undo_of_a_new_brush_entity_with_its_keys_joined_takes_it_away() {
        let mut w = live(Doc::from_text("x.vmf".into(), MAP.into()).unwrap());
        let brush = w.resource::<Editor>().doc.solid(10).unwrap().replace("\"id\" \"10\"", "\"id\" \"51\"");
        let owner = SolidOwner::New { id: 50, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() };
        apply_mixed(&mut w, "new", Vec::new(), vec![(51, Some(brush), owner)]).unwrap();
        let h0 = w.resource::<Editor>().doc.head(50).unwrap();
        join_heads(&mut w, vec![(50, h0.clone(), named(&h0, "door"))]).unwrap();
        save(&mut w);
        assert!(w.resource::<Editor>().doc.render().contains("\"targetname\" \"door\""));
        undo(&mut w, false);
        assert_eq!(w.resource::<History>().failed, None);
        let ed = w.resource::<Editor>();
        assert!(ed.doc.solid(51).is_none());
        assert!(!ed.doc.render().contains("\"door\""), "{}", ed.doc.render());
        // and redo brings it back named
        undo(&mut w, true);
        assert_eq!(w.resource::<History>().failed, None);
        assert!(w.resource::<Editor>().doc.render().contains("\"targetname\" \"door\""));
    }

    #[test]
    fn a_mixed_edit_that_cannot_add_its_brush_changes_nothing() {
        let mut w = live(Doc::from_text("x.vmf".into(), MAP.into()).unwrap());
        let before = w.resource::<Editor>().doc.render();
        let mut e = w.resource::<Editor>().doc.get(9).cloned().unwrap();
        e.kv.retain(|(k, _)| k != "targetname");
        e.kv.push(("targetname".into(), "changed".into()));
        let brush = w.resource::<Editor>().doc.solid(10).unwrap().replace("\"id\" \"10\"", "\"id\" \"9\"");
        // id 9 is the entity's own
        assert!(apply_mixed(&mut w, "m", vec![(9, Some(e))], vec![(9, Some(brush), SolidOwner::World)]).is_err());
        assert_eq!(w.resource::<Editor>().doc.render(), before);
        assert!(w.resource::<History>().undo.is_empty());
    }

    #[test]
    fn a_joined_change_with_nothing_to_join_is_a_new_step() {
        let mut w = live(Doc::from_text("x.vmf".into(), MAP.into()).unwrap());
        let h0 = w.resource::<Editor>().doc.head(9).unwrap();
        join_heads(&mut w, vec![(9, h0.clone(), named(&h0, "a"))]).unwrap();
        undo(&mut w, false);
        assert_eq!(w.resource::<History>().redo.len(), 1);
        let b0 = w.resource::<History>().branch;
        join_heads(&mut w, vec![(9, h0.clone(), named(&h0, "b"))]).unwrap();
        let h = w.resource::<History>();
        assert!(h.redo.is_empty(), "redo would put «a» back over «b»");
        assert!(h.branch > b0);
        undo(&mut w, false);
        let mut e = w.resource::<Editor>().doc.get(9).cloned().unwrap();
        assert_eq!(e.get("targetname"), Some("mine"));
        e.kv.retain(|(k, _)| k != "targetname");
        e.kv.push(("targetname".into(), "c".into()));
        join_states(&mut w, vec![(9, Some(e))]).unwrap();
        let h = w.resource::<History>();
        assert!(h.redo.is_empty(), "the same for entity states");
    }

    #[test]
    fn history_counts_what_a_step_keeps_of_entities() {
        let h = crate::doc::Head { kv: vec![("classname".into(), "func_detail".into())], conn: "x".repeat(1000) };
        let g = Group { label: String::new(), changes: Vec::new(), solids: Vec::new(), stroke: None, forget: Vec::new(), world: Vec::new(), heads: vec![(1, h.clone(), h.clone())], cordons: None, shells: vec![(1, h, "y".repeat(500))], groups: Vec::new(), strict_ground_size: false, strict_id: None };
        assert!(g.bytes() >= 3500, "{}", g.bytes());
    }

    #[test]
    fn prop_scale_key_moves_cleanly_across_class_changes() {
        let mut e = Ent {
            kv: vec![
                ("classname".into(), "prop_static".into()),
                ("origin".into(), "10 20 30".into()),
                ("uniformscale".into(), "1.5".into()),
            ],
            subs: String::new(),
        };
        assert_eq!(scale_key(&e), "uniformscale");
        assert!((ent_scale(&e) - 1.5).abs() < 1e-6);
        assert!((ent_transform(&e).scale.x - 1.5).abs() < 1e-6);

        // prop_static -> prop_dynamic moves uniformscale to modelscale and removes stale uniformscale
        e.set("classname", "prop_dynamic");
        fix_scale_key(&mut e);
        assert_eq!(scale_key(&e), "modelscale");
        assert_eq!(e.get("modelscale"), Some("1.5"));
        assert_eq!(e.get("uniformscale"), None);
        assert!((ent_scale(&e) - 1.5).abs() < 1e-6);

        // rescaling as prop_dynamic updates modelscale, then switching back to prop_static moves it back
        let mut tf = ent_transform(&e);
        tf.scale = Vec3::splat(2.25);
        set_transform(&mut e, &tf);
        assert_eq!(e.get("modelscale"), Some("2.25"));
        assert_eq!(e.get("uniformscale"), None);

        e.set("classname", "prop_static");
        fix_scale_key(&mut e);
        assert_eq!(e.get("uniformscale"), Some("2.25"));
        assert_eq!(e.get("modelscale"), None);
        assert!((ent_scale(&e) - 2.25).abs() < 1e-6);

        // prop_physics reads modelscale and rejects invalid <= 0 scale
        e.set("classname", "prop_physics");
        fix_scale_key(&mut e);
        assert_eq!(e.get("modelscale"), Some("2.25"));
        assert_eq!(e.get("uniformscale"), None);
        e.set("modelscale", "0");
        assert_eq!(ent_scale(&e), 1.0);
    }

    #[test]
    fn still_dynamic_override_scale_key_and_undo_roundtrip() {
        let vmf = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"20\"\n\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/props/barrel.mdl\"\n\t\"origin\" \"10 20 30\"\n\t\"angles\" \"0 45 0\"\n\t\"modelscale\" \"1.75\"\n\t\"solid\" \"6\"\n}\n";
        let mut w = live(Doc::from_text("x.vmf".into(), vmf.into()).unwrap());
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let lib = Lib::new(std::sync::Arc::new(crate::vfs::Vfs::build(&[])), &mut images, &mut meshes, &mut mats);
        w.insert_resource(ViewState::default());
        w.insert_resource(images);
        w.insert_resource(meshes);
        w.insert_resource(mats);
        w.insert_resource(lib);
        let mut frozen = w.resource::<Editor>().doc.get(20).cloned().unwrap();
        frozen.set("classname", "prop_dynamic_override");
        fix_scale_key(&mut frozen);
        frozen.set(crate::things::STILL_KEY, "1");
        frozen.set("RandomAnimation", "0");
        assert_eq!(scale_key(&frozen), "modelscale");
        assert_eq!(frozen.get("modelscale"), Some("1.75"));

        apply_mixed(&mut w, "Свойства", vec![(20, Some(frozen))], Vec::new()).unwrap();
        save(&mut w);
        let cur = w.resource::<Editor>().doc.get(20).unwrap();
        assert!(crate::things::is_still_override(cur));
        assert_eq!(cur.get("origin"), Some("10 20 30"));
        assert_eq!(cur.get("angles"), Some("0 45 0"));
        assert_eq!(cur.get("modelscale"), Some("1.75"));

        undo(&mut w, false);
        assert_eq!(w.resource::<History>().failed, None);
        let back = w.resource::<Editor>().doc.get(20).unwrap();
        assert_eq!(back.class(), "prop_physics");
        assert_eq!(back.get(crate::things::STILL_KEY), None);
        assert_eq!(back.get("modelscale"), Some("1.75"));

        undo(&mut w, true);
        assert_eq!(w.resource::<History>().failed, None);
        let redone = w.resource::<Editor>().doc.get(20).unwrap();
        assert!(crate::things::is_still_override(redone));
        assert_eq!(redone.get("DefaultAnim"), None);
        assert_eq!(redone.get("RandomAnimation"), Some("0"));
    }

    #[test]
    fn the_preview_pose_follows_the_class_written() {
        let path = "models/test/posed.mdl";
        let vmf = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n\
             entity\n{{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"{path}\"\n\t\"origin\" \"0 0 0\"\n}}\n\
             entity\n{{\n\t\"id\" \"11\"\n\t\"classname\" \"prop_dynamic_override\"\n\t\"model\" \"{path}\"\n\t\"origin\" \"0 0 0\"\n\t\"rh_still\" \"1\"\n}}\n"
        );
        let mut w = live(Doc::from_text("x.vmf".into(), vmf).unwrap());
        let (mut images, mut meshes, mut mats) = (Assets::<Image>::default(), Assets::<Mesh>::default(), Assets::<WfMaterial>::default());
        let mut lib = Lib::new(std::sync::Arc::new(crate::vfs::Vfs::build(&[])), &mut images, &mut meshes, &mut mats);
        let mat_h = lib.mats[scene::MISSING_MODEL_MAT].clone();

        let mut tri_mesh = |x0: f32| -> (Handle<Mesh>, bevy::camera::primitives::Aabb, std::sync::Arc<Bvh>, Vec3, Vec3) {
            let p0 = [x0, 0.0, 0.0];
            let p1 = [x0 + 10.0, 0.0, 0.0];
            let p2 = [x0, 10.0, 2.0];
            let cpu = scene::MeshCpu {
                pos: vec![p0, p1, p2],
                nrm: vec![[0.0, 0.0, 1.0]; 3],
                uv: vec![[0.0, 0.0]; 3],
                color: None,
                idx: vec![0, 1, 2],
            };
            let (m, aabb) = crate::render::make_mesh(cpu);
            let h = meshes.add(m);
            let bvh = std::sync::Arc::new(Bvh::new(vec![[Vec3::from_array(p0), Vec3::from_array(p1), Vec3::from_array(p2)]]));
            (h, aabb, bvh, Vec3::new(x0, 0.0, 0.0), Vec3::new(x0 + 10.0, 10.0, 2.0))
        };
        let (rest_h, rest_aabb, rest_bvh, rest_min, rest_max) = tri_mesh(0.0);
        let (seq0_h, seq0_aabb, seq0_bvh, seq0_min, seq0_max) = tri_mesh(100.0);
        lib.models.insert(
            path.to_string(),
            crate::assets::ModelRt {
                parts: vec![(rest_h.clone(), rest_aabb, vec![mat_h.clone()])],
                info: scene::ModelInfo {
                    ok: true,
                    static_prop: false,
                    physics_only: false,
                    pose_preview: crate::model::PosePreview::Matched,
                    skins: 1,
                    min: rest_min,
                    max: rest_max,
                    rest_lift: 0.0,
                    tris: 1,
                    lods: 1,
                    card_share: 0.0,
                    error: None,
                    textures: vec![],
                    part_tex: vec![vec![0]],
                },
                bvh: rest_bvh,
                seq0: Some(crate::assets::Seq0Cache::Ready(crate::assets::ModelPoseRt {
                    parts: vec![(seq0_h.clone(), seq0_aabb)],
                    min: seq0_min,
                    max: seq0_max,
                    rest_lift: 0.0,
                    bvh: seq0_bvh,
                })),
            },
        );
        w.insert_resource(ViewState::default());
        w.insert_resource(images);
        w.insert_resource(meshes);
        w.insert_resource(mats);
        w.insert_resource(lib);

        spawn_all(&mut w);
        let child_mesh_and_mat = |w: &mut World, root: Entity| -> (Handle<Mesh>, Handle<WfMaterial>) {
            let mut q = w.query::<(&ChildOf, &Mesh3d, &MeshMaterial3d<WfMaterial>)>();
            q.iter(w)
                .find_map(|(ChildOf(p), Mesh3d(m), MeshMaterial3d(mat))| (*p == root).then(|| (m.clone(), mat.clone())))
                .unwrap()
        };

        let root10 = w.resource::<Ents>().roots[&10];
        let root11 = w.resource::<Ents>().roots[&11];
        assert_eq!(child_mesh_and_mat(&mut w, root10), (rest_h.clone(), mat_h.clone()));
        assert_eq!(child_mesh_and_mat(&mut w, root11), (seq0_h.clone(), mat_h.clone()));
        assert_eq!(w.resource::<Ents>().pick[&10].local_min, rest_min);
        assert_eq!(w.resource::<Ents>().pick[&11].local_min, seq0_min);

        // Raycasts hit entity 10 in Rest pose and entity 11 in Seq0 pose
        let ray_dir = Vec3::new(0.01, 0.01, -1.0).normalize();
        let hit_rest = cast(&w, Vec3::new(2.0, 2.0, 20.0), ray_dir, &HashSet::new(), true).unwrap();
        let hit_seq0 = cast(&w, Vec3::new(102.0, 2.0, 20.0), ray_dir, &HashSet::new(), true).unwrap();
        assert_eq!(hit_rest.id, Some(10));
        assert_eq!(hit_seq0.id, Some(11));

        // thumbnails stay at rest; the placement ghost of a model with no $staticprop stands as it will once placed
        let thumb_root = spawn_model(&mut w, path, 0, Transform::IDENTITY, None);
        assert_eq!(child_mesh_and_mat(&mut w, thumb_root).0, rest_h);
        let ghost = spawn_placed_model(&mut w, path, Transform::IDENTITY);
        assert_eq!(child_mesh_and_mat(&mut w, ghost).0, seq0_h);

        // a prop_dynamic plays its first sequence in the game just as the stationary override does
        let mut back_dyn = w.resource::<Editor>().doc.get(11).cloned().unwrap();
        back_dyn.set("classname", "prop_dynamic");
        back_dyn.remove(crate::things::STILL_KEY);
        apply(&mut w, "Свойства", vec![(11, Some(back_dyn))]).unwrap();
        let root11_dyn = w.resource::<Ents>().roots[&11];
        assert_eq!(child_mesh_and_mat(&mut w, root11_dyn).0, seq0_h);
        assert_eq!(w.resource::<Ents>().pick[&11].local_min, seq0_min);
        for class in ["prop_physics", "prop_dynamic_override"] {
            let mut e = w.resource::<Editor>().doc.get(11).cloned().unwrap();
            e.set("classname", class);
            assert_eq!(pose_of(&e), crate::model::ModelPose::Seq0, "{class}");
        }

        // a prop_static is baked from the stored vertices: rest pose; undo brings the posed one back
        let mut to_static = w.resource::<Editor>().doc.get(11).cloned().unwrap();
        to_static.set("classname", "prop_static");
        apply(&mut w, "Свойства", vec![(11, Some(to_static))]).unwrap();
        let root11_rest = w.resource::<Ents>().roots[&11];
        assert_eq!(child_mesh_and_mat(&mut w, root11_rest).0, rest_h);
        assert_eq!(w.resource::<Ents>().pick[&11].local_min, rest_min);
        assert!(cast(&w, Vec3::new(102.0, 2.0, 20.0), ray_dir, &HashSet::new(), true).is_none());

        undo(&mut w, false);
        let root11_seq0 = w.resource::<Ents>().roots[&11];
        assert_eq!(child_mesh_and_mat(&mut w, root11_seq0).0, seq0_h);
        assert_eq!(w.resource::<Ents>().pick[&11].local_min, seq0_min);
        assert_eq!(cast(&w, Vec3::new(102.0, 2.0, 20.0), ray_dir, &HashSet::new(), true).unwrap().id, Some(11));
    }
}
