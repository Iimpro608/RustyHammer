//! «Уронить» and «Набросать»: chosen models fall by physics onto the blocks, the ground and the models around,
//! using the collision shapes of their .phy files. Fixed steps of 1/120 s, run as fast as the wall clock lets
//! (never by frame count), one thread: the same scene always lands the same way. Esc during the fall puts
//! everything back; the landing is one undo step. Models without a shape go straight down, as «На землю».

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use bevy::prelude::*;
use rapier3d::prelude as rp;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{ActionResult, Actions};
use crate::assets::Lib;
use crate::doc::{Ent, SolidOwner};
use crate::editor::{self, Editor, Ents, Selection};
use crate::phy::Shape;

/// The physics step, seconds.
pub const STEP: f32 = 1.0 / 120.0;
/// A fall stops after this many steps (12 s) even if something still rolls.
pub const MAX_STEPS: u32 = 1440;
const INCH: f32 = 39.370_08;
/// How far around the falling things blocks and models are taken in, inches.
const AROUND: f32 = 400.0;
/// Copies «Набросать» makes at most.
pub const MAX_COPIES: u32 = 200;
/// At rest: over the last REST_STEPS steps every thing moved less than REST_MOVE inches and turned less than
/// REST_TURN degrees. Measured over a window, not by speed: a pile keeps twitching on its contacts long after it
/// lies still, and a drum leaning on another may creep on at a couple of centimetres a second.
const REST_STEPS: u32 = 60;
const REST_MOVE: f32 = 1.0;
const REST_TURN: f32 = 2.0;
/// Wall time one frame may spend stepping, so the window stays responsive.
const FRAME_BUDGET_MS: f32 = 12.0;

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum DropReq {
    /// Drops the given things, else the selection.
    Start {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// `count` copies of the first chosen model over a circle of `radius` inches round it, then dropped.
    Scatter {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        count: u32,
        radius: f32,
        #[serde(default)]
        seed: u64,
    },
    Status,
    Cancel,
    /// The collision shape of a thing's model against its drawn model, both in the model's own frame (inches).
    Shape {
        ent: u64,
    },
}

struct Body {
    id: u64,
    h: rp::RigidBodyHandle,
    start: Transform,
    /// Fell below the map: taken out of the fall, put back at the end.
    lost: bool,
}

struct Run {
    pw: rp::PhysicsWorld,
    bodies: Vec<Body>,
    /// Without a shape: where «На землю» puts them, applied with the rest.
    straight: Vec<(u64, Transform)>,
    steps: u32,
    rest: Rest,
    t0: Instant,
    label: &'static str,
    /// The copies of «Набросать», already in the document as the first half of the undo step.
    made: Vec<u64>,
    stroke: Option<u64>,
    bounds: (Vec3, Vec3),
    /// The map the fall started on ([`MAP`] then).
    map: u64,
    /// What stood still around: counts and the time it took to gather.
    still: Value,
    /// The redo steps and history branch from before the copies were put in, for Esc to give back.
    kept: Option<(Vec<editor::Group>, u64)>,
}

/// Bumped whenever the open map is replaced or closed: a fall belongs to the map it started on.
static MAP: AtomicU64 = AtomicU64::new(0);

/// Said when something would change the map while things fall.
pub const WAIT: &str = "Подождите, пока вещи улягутся — или Esc";

#[derive(Resource, Default)]
pub struct Dropping {
    run: Option<Run>,
    pub last: Option<Value>,
    shapes: HashMap<String, Option<Arc<Shape>>>,
    /// Ctrl+S pressed while things fell: saved as soon as they lie still or are put back.
    save_after: bool,
}

/// Said when Ctrl+S comes while things fall.
pub const SAVE_AFTER: &str = "Сохраню, как только вещи улягутся";

impl Dropping {
    pub fn active(&self) -> bool {
        self.run.is_some()
    }
}

/// Whether `a` must wait for the fall to end: anything that changes the map, the selection or the history.
/// Opening or closing a map, or quitting, first puts everything back as Esc does.
pub fn refuses(world: &mut World, a: &crate::actions::Action) -> Option<String> {
    use crate::actions::Action as A;
    if !world.resource::<Dropping>().active() {
        return None;
    }
    if crate::actions::replaces_map(a)
        || matches!(
            a,
            A::Quit | A::Tabs(crate::tabs::TabsReq::Switch { .. } | crate::tabs::TabsReq::Next { .. } | crate::tabs::TabsReq::Close { .. })
        )
    {
        world.resource_mut::<Dropping>().save_after = false;
        cancel(world);
        return None;
    }
    if matches!(a, A::Save { path: None }) {
        world.resource_mut::<Dropping>().save_after = true;
        return Some(SAVE_AFTER.to_string());
    }
    let free = matches!(
        a,
        A::Status
            | A::Perf { .. }
            | A::Camera { .. }
            | A::Shot { .. }
            | A::WindowShot { .. }
            | A::List { .. }
            | A::Raycast { .. }
            | A::Focus { .. }
            | A::Goto { .. }
            | A::View { .. }
            | A::Where { .. }
            | A::Stats { .. }
            | A::Limits { .. }
            | A::Problems { .. }
            | A::Input { .. }
            | A::Ui(_)
            | A::Explain { .. }
            | A::Thumbs { .. }
            | A::Measure { .. }
            | A::Drop(DropReq::Status | DropReq::Cancel | DropReq::Shape { .. })
    ) || matches!(a, A::House(r) if r.op == "screen");
    (!free).then(|| WAIT.to_string())
}

/// The window's close button puts the things back first, so the question about unsaved changes is
/// asked about the map as it was before the fall.
pub fn on_close(world: &mut World, mut seen: Local<bevy::ecs::message::MessageCursor<bevy::window::WindowCloseRequested>>) {
    let asked = world.get_resource::<Messages<bevy::window::WindowCloseRequested>>().is_some_and(|m| seen.read(m).count() > 0);
    if asked && world.get_resource::<Dropping>().is_some_and(|d| d.active()) {
        world.resource_mut::<Dropping>().save_after = false;
        cancel(world);
    }
}

/// Whatever ends the program, a fall still running is put back before anything is written on the way out.
pub fn on_exit(world: &mut World) {
    let exiting = world.get_resource::<Messages<bevy::app::AppExit>>().is_some_and(|m| !m.is_empty());
    if exiting && world.get_resource::<Dropping>().is_some_and(|d| d.active()) {
        world.resource_mut::<Dropping>().save_after = false;
        cancel(world);
    }
}

/// The open map is about to be replaced or closed: a fall still running is dropped without writing anything.
pub fn map_replaced(world: &mut World) {
    MAP.fetch_add(1, Ordering::Relaxed);
    crate::groundsize::map_replaced(world);
    crate::build::map_replaced(world);
    crate::ui::map_replaced(world);
    crate::erosion::map_replaced(world);
    crate::sculpt::map_replaced(world);
    crate::groundsel::map_replaced(world);
    if let Some(mut a) = world.get_resource_mut::<crate::actions::Actions>() {
        let n = a.drop_old_map();
        if n > 0 {
            crate::wlog!("смена карты: отброшено действий прежней карты: {n}");
        }
    }
    if let Some(mut d) = world.get_resource_mut::<Dropping>() {
        d.save_after = false;
        if d.run.take().is_some() {
            d.last = Some(json!({"cancelled": true, "map_closed": true}));
        }
    }
}

/// The collision shape of a model, read once.
pub fn shape_of(world: &mut World, model: &str) -> Option<Arc<Shape>> {
    let key = model.to_ascii_lowercase().replace('\\', "/");
    if let Some(s) = world.resource::<Dropping>().shapes.get(&key) {
        return s.clone();
    }
    let s = world.get_resource::<Lib>().and_then(|l| {
        let phy = format!("{}.phy", key.strip_suffix(".mdl").unwrap_or(&key));
        l.vfs.read(&phy).and_then(|b| crate::phy::parse(&b)).map(Arc::new)
    });
    world.resource_mut::<Dropping>().shapes.insert(key, s.clone());
    s
}

/// The game's gravity for physics props, 600 units/s², in the metres the drop works in.
const GRAVITY: f32 = 600.0 / INCH;

fn world_new() -> rp::PhysicsWorld {
    let mut pw = rp::PhysicsWorld::new();
    pw.integration_parameters.dt = STEP;
    pw.gravity = rp::Vector::new(0.0, -GRAVITY, 0.0);
    pw
}

fn v(p: Vec3) -> rp::Vector {
    rp::Vector::new(p.x, p.y, p.z)
}

fn pose(tf: &Transform) -> rp::Pose {
    let q = tf.rotation;
    rp::Pose::from_parts(v(tf.translation / INCH), rp::Rotation::from_xyzw(q.x, q.y, q.z, q.w))
}

fn hulls(shape: &Shape, scale: f32) -> Vec<rp::SharedShape> {
    shape
        .hulls
        .iter()
        .filter_map(|h| {
            let pts: Vec<rp::Vector> = h.iter().map(|p| rp::Vector::new(p[0] * scale, p[1] * scale, p[2] * scale)).collect();
            rp::SharedShape::convex_hull(&pts)
        })
        .collect()
}

fn is_model(e: &Ent) -> bool {
    e.class().to_ascii_lowercase().starts_with("prop_") && e.get("model").is_some_and(|m| !m.is_empty())
}

/// Brush entities that things pass through in the game.
fn passable(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    c.starts_with("trigger_")
        || c.starts_with("func_areaportal")
        || matches!(c.as_str(), "func_illusionary" | "func_occluder" | "func_viscluster" | "func_dustmotes" | "func_dustcloud" | "func_smokevolume" | "func_precipitation" | "func_buyzone" | "func_bomb_target" | "func_hostage_rescue" | "func_ladder" | "func_useableladder" | "func_clip_vphysics_off" | "env_cubemap")
}

/// Tool faces nothing stands on.
fn passable_material(m: &str) -> bool {
    let m = m.to_ascii_uppercase();
    ["TOOLS/TOOLSTRIGGER", "TOOLS/TOOLSHINT", "TOOLS/TOOLSSKIP", "TOOLS/TOOLSAREAPORTAL", "TOOLS/TOOLSOCCLUDER", "TOOLS/TOOLSFOG", "TOOLS/TOOLSLIGHT", "TOOLS/TOOLSINVISIBLELADDER", "TOOLS/TOOLSPLAYERCLIP", "TOOLS/TOOLSNPCCLIP"]
        .iter()
        .any(|t| m == *t)
}

fn overlaps(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.x <= b.1.x && a.1.x >= b.0.x && a.0.y <= b.1.y && a.1.y >= b.0.y && a.0.z <= b.1.z && a.1.z >= b.0.z
}

/// The still world round `region` (Bevy inches): displacements as surfaces, solid brushes as solids, models
/// that are not falling by their shape (their box when the shape cannot be read). Water, triggers and other
/// brushes things pass through in the game are left out. Only what lies in the region is looked at closely:
/// the brushes and the ground are picked by their boxes first. Returns how many of each and the time taken.
fn add_still(world: &mut World, pw: &mut rp::PhysicsWorld, region: (Vec3, Vec3), falling: &HashSet<u64>) -> Value {
    let t0 = Instant::now();
    let fixed = pw.insert_body(rp::RigidBodyBuilder::fixed());
    let (verts, idx, candidates) = {
        let Some(b) = world.get_resource::<crate::brushes::Brushes>() else {
            return json!({"ground_tris": 0, "solids": 0, "models": 0, "ms": 0.0});
        };
        let mut verts: Vec<rp::Vector> = Vec::new();
        let mut idx: Vec<[u32; 3]> = Vec::new();
        for t in b.ground_tris() {
            let lo = t[0].min(t[1]).min(t[2]);
            let hi = t[0].max(t[1]).max(t[2]);
            if !overlaps((lo, hi), region) || (t[1] - t[0]).cross(t[2] - t[0]).length_squared() < 1e-6 {
                continue;
            }
            let n = verts.len() as u32;
            verts.extend(t.iter().map(|p| v(*p / INCH)));
            idx.push([n, n + 1, n + 2]);
        }
        // in id order: the same map always builds the same world
        let mut candidates: Vec<(u64, SolidOwner, bool)> = b
            .info
            .iter()
            .filter(|(_, i)| !i.geo.disp && !i.geo.water && !i.geo.trigger)
            .filter(|(_, i)| {
                let (a, c) = (Vec3::from_array(crate::scene::to_bevy(i.geo.lo)), Vec3::from_array(crate::scene::to_bevy(i.geo.hi)));
                overlaps((a.min(c), a.max(c)), region)
            })
            .map(|(id, i)| (*id, i.owner.clone(), i.geo.tools))
            .collect();
        candidates.sort_unstable_by_key(|c| c.0);
        (verts, idx, candidates)
    };
    let n_tris = idx.len();
    if !idx.is_empty() {
        if let Ok(c) = rp::ColliderBuilder::trimesh(verts, idx) {
            pw.insert_collider(c.friction(0.8), Some(fixed));
        }
    }
    let solids: Vec<Vec<rp::Vector>> = {
        let doc = &world.resource::<Editor>().doc;
        let mut out = Vec::new();
        for (sid, owner, tools) in candidates {
            if let SolidOwner::Entity(e) = owner {
                if doc.get(e).is_some_and(|x| passable(x.class())) {
                    continue;
                }
            }
            let Some(text) = doc.solid(sid) else { continue };
            if tools {
                let mats: Vec<&str> = text.lines().filter_map(|l| l.trim().strip_prefix("\"material\" \"")).map(|m| m.trim_end_matches('"')).collect();
                if !mats.is_empty() && mats.iter().all(|m| passable_material(m)) {
                    continue;
                }
            }
            let pts: Vec<rp::Vector> = crate::reshape::corners(text).into_iter().map(|c| v(Vec3::from_array(crate::scene::to_bevy(c)) / INCH)).collect();
            if pts.len() >= 4 {
                out.push(pts);
            }
        }
        out
    };
    let mut n_solids = 0;
    for pts in solids {
        if let Some(c) = rp::ColliderBuilder::convex_hull(&pts) {
            pw.insert_collider(c.friction(0.8), Some(fixed));
            n_solids += 1;
        }
    }
    let props: Vec<(String, Transform, Vec3, Vec3)> = {
        let ed = world.resource::<Editor>();
        let picks = &world.resource::<Ents>().pick;
        ed.doc
            .points()
            .filter(|(id, e)| !falling.contains(id) && is_model(e) && e.get("solid") != Some("0"))
            .filter_map(|(id, e)| picks.get(&id).filter(|p| overlaps((p.lo, p.hi), region)).map(|p| (e, p.local_min, p.local_max)))
            .map(|(e, a, b)| (e.get("model").unwrap_or_default().to_string(), editor::ent_transform(e), a, b))
            .collect()
    };
    let (mut n_props, mut n_boxes) = (0, 0);
    for (m, tf, a, c) in props {
        let b = pw.insert_body(rp::RigidBodyBuilder::fixed().pose(pose(&tf)));
        let pieces = shape_of(world, &m).map(|s| hulls(&s, tf.scale.x)).unwrap_or_default();
        if pieces.is_empty() {
            // no shape to read: its drawn box stands in, so nothing falls through it
            let (half, mid) = ((c - a) * tf.scale / 2.0 / INCH, (a + c) * tf.scale / 2.0 / INCH);
            if half.min_element() <= 0.0 {
                continue;
            }
            pw.insert_collider(rp::ColliderBuilder::cuboid(half.x, half.y, half.z).translation(v(mid)).friction(0.7), Some(b));
            n_boxes += 1;
            continue;
        }
        for h in pieces {
            pw.insert_collider(rp::ColliderBuilder::new(h).friction(0.7), Some(b));
        }
        n_props += 1;
    }
    json!({"ground_tris": n_tris, "solids": n_solids, "models": n_props, "model_boxes": n_boxes, "ms": t0.elapsed().as_secs_f64() * 1000.0})
}
/// Puts the falling things into a fresh physics world; things without a shape go to `straight`.
fn prepare(world: &mut World, ids: &[u64], label: &'static str, made: Vec<u64>, stroke: Option<u64>) -> ActionResult {
    if world.resource::<Dropping>().active() {
        return Err("Вещи ещё падают: подождите или нажмите Esc".into());
    }
    let mut ids: Vec<u64> = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    let ents: Vec<(u64, Ent)> = {
        let doc = &world.resource::<Editor>().doc;
        ids.iter().filter_map(|id| doc.get(*id).filter(|e| doc.is_point(*id) && is_model(e)).map(|e| (*id, e.clone()))).collect()
    };
    if ents.is_empty() {
        return Err("Уронить можно только модели: выберите бочку, ящик или другую вещь".into());
    }
    let falling: HashSet<u64> = ents.iter().map(|(id, _)| *id).collect();
    let mut pw = world_new();
    let mut bodies = Vec::new();
    let mut straight = Vec::new();
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    let mut dynamic: Vec<(u64, Transform, Arc<Shape>)> = Vec::new();
    for (id, e) in &ents {
        let tf = editor::ent_transform(e);
        lo = lo.min(tf.translation);
        hi = hi.max(tf.translation);
        if let Some(p) = world.resource::<Ents>().pick.get(id) {
            lo = lo.min(p.lo);
            hi = hi.max(p.hi);
        }
        match shape_of(world, e.get("model").unwrap_or_default()) {
            Some(s) => dynamic.push((*id, tf, s)),
            None => {
                let target = editor::ground_origin(world, *id, &falling).map(|o| Transform { translation: o, ..tf }).unwrap_or(tf);
                straight.push((*id, target));
            }
        }
    }
    let bounds = world.resource::<Editor>().world_bvh.bounds().unwrap_or((lo, hi));
    let region = (Vec3::new(lo.x - AROUND, bounds.0.y - 64.0, lo.z - AROUND), Vec3::new(hi.x + AROUND, hi.y + 64.0, hi.z + AROUND));
    let still = if dynamic.is_empty() { Value::Null } else { add_still(world, &mut pw, region, &falling) };
    for (id, tf, s) in dynamic {
        let pieces = hulls(&s, tf.scale.x);
        if pieces.is_empty() {
            straight.push((id, tf));
            continue;
        }
        let volume: f32 = pieces.iter().map(|h| h.mass_properties(1.0).mass()).sum::<f32>().max(1e-6);
        let mass = if s.mass > 0.0 { s.mass } else { 500.0 * volume };
        let density = mass / volume;
        let h = pw.insert_body(rp::RigidBodyBuilder::dynamic().pose(pose(&tf)).ccd_enabled(true).linear_damping(0.1).angular_damping(1.0));
        for piece in pieces {
            pw.insert_collider(rp::ColliderBuilder::new(piece).density(density).friction(0.7).restitution(0.1), Some(h));
        }
        bodies.push(Body { id, h, start: tf, lost: false });
    }
    let r = json!({"started": true, "falling": bodies.iter().map(|b| b.id).collect::<Vec<_>>(), "straight": straight.iter().map(|s| s.0).collect::<Vec<_>>(), "made": made, "still": still});
    let run = Run { pw, bodies, straight, steps: 0, rest: Rest::default(), t0: Instant::now(), label, made, stroke, bounds, map: MAP.load(Ordering::Relaxed), still: still.clone(), kept: None };
    let mut d = world.resource_mut::<Dropping>();
    d.run = Some(run);
    d.last = None;
    Ok(r)
}

/// The things a request is about: the ids given, else the chosen things.
fn chosen(world: &World, ids: Option<Vec<u64>>) -> Vec<u64> {
    ids.unwrap_or_else(|| world.resource::<Selection>().ids.iter().copied().collect())
}

/// A small fixed generator: the same seed scatters the same way.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

/// Where «Набросать» lets the copies go: over a circle of `radius` round `center`, in layers starting above
/// `base_y`; origins in a layer and between layers are two `reach` apart, so no two start inside each other
/// whatever their turn. A random turn each; the same seed gives the same spots.
fn layout(center: Vec3, base_y: f32, reach: f32, count: u32, radius: f32, seed: u64) -> Vec<(Vec3, Quat)> {
    let mut rng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
    let gap = 2.0 * reach + 2.0;
    let mut layer = 0u32;
    let mut spots: Vec<Vec2> = Vec::new();
    let mut out = Vec::new();
    for _ in 0..count {
        let mut at = None;
        for _ in 0..40 {
            let a = rng.next() * std::f32::consts::TAU;
            let r = radius * rng.next().sqrt();
            let p = Vec2::new(center.x + r * a.cos(), center.z + r * a.sin());
            if spots.iter().all(|s| s.distance(p) > gap) {
                at = Some(p);
                break;
            }
        }
        let p = at.unwrap_or_else(|| {
            layer += 1;
            spots.clear();
            Vec2::new(center.x, center.z)
        });
        spots.push(p);
        let turn = Quat::from_rotation_y(rng.next() * std::f32::consts::TAU) * Quat::from_rotation_x((rng.next() - 0.5) * 1.2);
        out.push((Vec3::new(p.x, base_y + reach + 2.0 + layer as f32 * gap, p.y), turn));
    }
    out
}

fn scatter(world: &mut World, ids: Option<Vec<u64>>, count: u32, radius: f32, seed: u64) -> ActionResult {
    if world.resource::<Dropping>().active() {
        return Err("Вещи ещё падают: подождите или нажмите Esc".into());
    }
    let count = count.clamp(1, MAX_COPIES);
    let radius = radius.clamp(0.0, 4096.0);
    let ids = chosen(world, ids);
    let (src_id, src) = {
        let doc = &world.resource::<Editor>().doc;
        ids.iter().find_map(|id| doc.get(*id).filter(|e| doc.is_point(*id) && is_model(e)).map(|e| (*id, e.clone()))).ok_or("Набросать можно модель: выберите одну вещь")?
    };
    let tf = editor::ent_transform(&src);
    let (hi_y, reach) = match world.resource::<Ents>().pick.get(&src_id) {
        Some(p) => {
            // the farthest the model reaches from its origin, however it is turned
            let corners = (0..8).map(|i| Vec3::new([p.local_min.x, p.local_max.x][i & 1], [p.local_min.y, p.local_max.y][(i >> 1) & 1], [p.local_min.z, p.local_max.z][(i >> 2) & 1]));
            (p.hi.y, corners.map(|c| (c * tf.scale).length()).fold(4.0f32, f32::max))
        }
        None => (tf.translation.y + 16.0, 16.0),
    };
    let spots = layout(tf.translation, hi_y, reach, count, radius, seed);
    let mut states = Vec::new();
    let mut made = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        for (at, turn) in spots {
            let mut t = tf;
            t.translation = at;
            t.rotation = turn * tf.rotation;
            let id = ed.doc.alloc_id();
            let mut e = editor::clone_for_copy(&src);
            e.set("id", id.to_string());
            editor::set_transform(&mut e, &t);
            states.push((id, Some(e)));
            made.push(id);
        }
    }
    let stroke = Some(0xd809_0000_0000 ^ seed.wrapping_add(made[0]));
    let kept = {
        let h = world.resource::<editor::History>();
        (h.redo.clone(), h.branch)
    };
    editor::apply_stroke(world, "Набросать", states, stroke)?;
    let made2 = made.clone();
    let r = prepare(world, &made2, "Набросать", made, stroke)?;
    if let Some(run) = world.resource_mut::<Dropping>().run.as_mut() {
        run.kept = Some(kept);
    }
    Ok(r)
}

/// What the pointer or the keyboard is in the middle of ends before a fall: a field being typed in is not
/// cut short, a drag goes back, a sculpt stroke is finished.
fn let_go(world: &mut World) -> Result<(), String> {
    if world.resource::<Dropping>().active() {
        return Err("Вещи ещё падают: подождите или нажмите Esc".into());
    }
    if world.get_resource::<crate::ui::UiState>().is_some_and(|u| u.typing()) {
        return Err("Сначала закончите ввод в поле (Enter), потом роняйте".into());
    }
    if world.contains_resource::<crate::ui::UiState>() {
        crate::ui::modebar::let_go(world);
    }
    Ok(())
}

pub fn action(world: &mut World, r: DropReq) -> ActionResult {
    match r {
        DropReq::Start { ids } => {
            let_go(world)?;
            let ids = chosen(world, ids);
            prepare(world, &ids, "Уронить", Vec::new(), None)
        }
        DropReq::Scatter { ids, count, radius, seed } => {
            let_go(world)?;
            scatter(world, ids, count, radius, seed)
        }
        DropReq::Status => {
            let d = world.resource::<Dropping>();
            Ok(json!({"active": d.active(), "steps": d.run.as_ref().map(|r| r.steps), "last": d.last}))
        }
        DropReq::Shape { ent: id } => {
            let (model, local) = {
                let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("нет такой вещи")?;
                let p = world.resource::<Ents>().pick.get(&id).map(|p| (p.local_min, p.local_max));
                (e.get("model").unwrap_or_default().to_string(), p)
            };
            let s = shape_of(world, &model);
            let hull = s.as_ref().map(|s| {
                let pts = s.hulls.iter().flatten();
                let lo = pts.clone().fold([f32::MAX; 3], |a, p| [0, 1, 2].map(|k| a[k].min(p[k] * INCH)));
                let hi = pts.fold([f32::MIN; 3], |a, p| [0, 1, 2].map(|k| a[k].max(p[k] * INCH)));
                json!({"lo": lo, "hi": hi, "pieces": s.hulls.len(), "mass": s.mass})
            });
            Ok(json!({"model": model, "hull": hull, "drawn": local.map(|(a, b)| json!({"lo": a.to_array(), "hi": b.to_array()}))}))
        }
        DropReq::Cancel => {
            cancel(world);
            Ok(json!({"cancelled": true}))
        }
    }
}

fn show(world: &mut World, id: u64, tf: Transform) {
    if let Some(root) = world.resource::<Ents>().roots.get(&id).copied() {
        if let Ok(mut e) = world.get_entity_mut(root) {
            if let Some(mut t) = e.get_mut::<Transform>() {
                *t = tf;
            }
        }
    }
}

fn now_of(run: &Run, b: &Body) -> Transform {
    let body = &run.pw.bodies[b.h];
    let p = body.translation().to_array();
    let q = body.rotation().to_array();
    Transform { translation: Vec3::from_array(p) * INCH, rotation: Quat::from_array(q).normalize(), scale: b.start.scale }
}

pub(crate) fn stop_preview(world: &mut World) -> bool {
    let Some(run) = world.get_resource_mut::<Dropping>().and_then(|mut d| d.run.take()) else { return false };
    for b in &run.bodies {
        if let Some(e) = world.resource::<Editor>().doc.get(b.id) {
            let tf = editor::ent_transform(e);
            show(world, b.id, tf);
        }
    }
    true
}

fn cancel(world: &mut World) {
    let Some(run) = world.resource_mut::<Dropping>().run.take() else { return };
    for b in &run.bodies {
        show(world, b.id, b.start);
    }
    if let (false, Some(stroke)) = (run.made.is_empty(), run.stroke) {
        take_back_copies(world, &run.made, stroke, run.kept);
    }
    world.resource_mut::<Actions>().last_ui = Some("Падение отменено: всё на прежних местах".into());
    world.resource_mut::<Dropping>().last = Some(json!({"cancelled": true}));
    save_if_asked(world);
}

fn save_if_asked(world: &mut World) {
    if std::mem::take(&mut world.resource_mut::<Dropping>().save_after) {
        world.resource_mut::<Actions>().push(crate::actions::Action::Save { path: None });
    }
}

/// Takes the copies of a cancelled «Набросать» out by its own undo step, wherever that step now is.
fn take_back_copies(world: &mut World, made: &[u64], stroke: u64, kept: Option<(Vec<editor::Group>, u64)>) {
    // without access the map stays as it is, copies included: they were made while it held
    if !crate::license::ok() {
        for id in made {
            editor::sync(world, *id);
        }
        return;
    }
    let at = world.resource::<editor::History>().undo.iter().rposition(|g| g.stroke == Some(stroke));
    let Some(at) = at else { return };
    if at + 1 == world.resource::<editor::History>().undo.len() {
        editor::undo(world, false);
        let mut h = world.resource_mut::<editor::History>();
        h.redo.pop();
        // nothing else came after the copies: what could be redone before still can
        if let Some((redo, branch)) = kept {
            h.redo = redo;
            h.branch = branch;
        }
        return;
    }
    world.resource_mut::<editor::History>().undo.remove(at);
    {
        let mut ed = world.resource_mut::<Editor>();
        for id in made {
            let prev = ed.doc.get(*id).cloned();
            if prev.is_some() {
                let _ = ed.doc.put(*id, None);
                ed.retouch(*id, &prev);
            }
        }
        ed.revision += 1;
    }
    for id in made {
        editor::sync(world, *id);
        world.resource_mut::<Selection>().ids.remove(id);
    }
}

fn finish(world: &mut World, run: Run) {
    let (blo, bhi) = (run.bounds.0 - Vec3::splat(16.0), run.bounds.1 + Vec3::splat(16.0));
    // no cap above: on a map without walls or sky the top of the world is the ground itself
    let inside = |p: Vec3| p.cmpge(blo).all() && p.x <= bhi.x && p.z <= bhi.z;
    let mut states = Vec::new();
    let mut outside = Vec::new();
    let mut shown = Vec::new();
    for b in &run.bodies {
        let mut tf = now_of(&run, b);
        if b.lost || !(tf.translation.is_finite() && tf.rotation.is_finite()) || !inside(tf.translation) {
            outside.push(b.id);
            tf = b.start;
        }
        shown.push((b.id, tf));
    }
    shown.extend(run.straight.iter().copied());
    {
        let doc = &world.resource::<Editor>().doc;
        for (id, tf) in &shown {
            if let Some(mut e) = doc.get(*id).cloned() {
                editor::set_transform(&mut e, tf);
                states.push((*id, Some(e)));
            }
        }
    }
    for (id, tf) in &shown {
        show(world, *id, *tf);
    }
    let res = editor::apply_stroke(world, run.label, states, run.stroke);
    let secs = run.steps as f32 * STEP;
    let wall = run.t0.elapsed().as_secs_f32();
    let calm = run.rest.calm;
    let lay = if calm { format!("легли за {secs:.1} с") } else { format!("за {secs:.0} с не все улеглись, оставлены как есть") };
    let landed = run.bodies.len() - outside.len();
    let mut said = Vec::new();
    if landed > 0 {
        said.push(if run.made.is_empty() { format!("Упало вещей: {landed} — {lay}") } else { format!("Набросано: {landed} — {lay}") });
    }
    if !run.straight.is_empty() {
        said.push(format!("без формы для столкновений — опущено прямо вниз: {}", run.straight.len()));
    }
    if !outside.is_empty() {
        said.push(format!("вылетело за край карты и возвращено на место: {}", outside.len()));
    }
    let text = said.join("; ");
    let mut cs = text.chars();
    let text = cs.next().map(|c| c.to_uppercase().chain(cs).collect::<String>()).unwrap_or(text);
    if let Err(e) = &res {
        said.push(format!("не записано: {e}"));
        // the scene shows the map as it is, not the fall that was not written
        for (id, _) in &shown {
            editor::sync(world, *id);
        }
    }
    world.resource_mut::<Actions>().last_ui = Some(text);
    if !run.made.is_empty() {
        world.resource_mut::<Selection>().ids = run.made.iter().copied().collect();
    }
    let still = calm;
    let (each, deepest) = contacts(&run);
    world.resource_mut::<Dropping>().last = Some(json!({
        "done": true, "steps": run.steps, "fastest": run.bodies.iter().map(|b| run.pw.bodies[b.h].linvel().length() * INCH).fold(0.0f32, f32::max), "sim_s": secs, "wall_s": wall, "settled": still, "outside": outside,
        "straight": run.straight.iter().map(|s| s.0).collect::<Vec<_>>(), "made": run.made, "error": res.err(),
        "bodies": each, "deepest": deepest, "still": run.still,
    }));
    save_if_asked(world);
}

/// How each fallen thing rests: its nearest contact (inches; about 0 when lying on something, negative when
/// sunk in) and its lowest point; and the deepest overlap of any two shapes.
fn contacts(run: &Run) -> (Vec<Value>, f32) {
    let mut near: HashMap<rp::RigidBodyHandle, f32> = HashMap::new();
    let mut deepest = 0.0f32;
    for pair in run.pw.contact_pairs() {
        let owner = |c: rp::ColliderHandle| run.pw.colliders.get(c).and_then(|c| c.parent());
        let (a, b) = (owner(pair.collider1), owner(pair.collider2));
        for m in pair.manifolds() {
            for p in &m.points {
                deepest = deepest.max(-p.dist * INCH);
                for h in [a, b].into_iter().flatten() {
                    let e = near.entry(h).or_insert(f32::MAX);
                    *e = e.min(p.dist * INCH);
                }
            }
        }
    }
    let each = run
        .bodies
        .iter()
        .map(|b| {
            let low = run.pw.bodies[b.h].colliders().iter().filter_map(|c| run.pw.colliders.get(*c)).map(|c| c.compute_aabb().mins.y).fold(f32::MAX, f32::min) * INCH;
            json!({"id": b.id, "touch": near.get(&b.h).copied().filter(|d| *d < f32::MAX), "low": low})
        })
        .collect();
    (each, deepest)
}
#[derive(Default)]
struct Rest {
    mark: Option<Vec<(Vec3, Quat)>>,
    calm: bool,
}

impl Rest {
    /// After step `step`: whether everything has been at rest over the last window.
    fn after(&mut self, step: u32, pw: &rp::PhysicsWorld, bodies: impl Iterator<Item = rp::RigidBodyHandle>) -> bool {
        if step % REST_STEPS != 0 {
            return self.calm;
        }
        let now: Vec<(Vec3, Quat)> = bodies.map(|h| (Vec3::from_array(pw.bodies[h].translation().to_array()) * INCH, Quat::from_array(pw.bodies[h].rotation().to_array()))).collect();
        self.calm = self.mark.as_ref().is_some_and(|m| m.len() == now.len() && m.iter().zip(&now).all(|(a, b)| a.0.distance(b.0) < REST_MOVE && a.1.angle_between(b.1).to_degrees() < REST_TURN));
        self.mark = Some(now);
        self.calm
    }
}

/// Steps the fall by the wall clock and shows it; ends it when everything lies still or the time is up.
pub fn tick(world: &mut World) {
    if !world.resource::<Dropping>().active() {
        return;
    }
    if world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.just_pressed(KeyCode::Escape)) {
        cancel(world);
        return;
    }
    let mut run = world.resource_mut::<Dropping>().run.take().unwrap();
    if run.map != MAP.load(Ordering::Relaxed) || !world.contains_resource::<Editor>() {
        world.resource_mut::<Dropping>().last = Some(json!({"cancelled": true, "map_closed": true}));
        return;
    }
    let due = ((run.t0.elapsed().as_secs_f32() / STEP) as u32).min(MAX_STEPS);
    let t = Instant::now();
    let mut settled = false;
    while run.steps < due && t.elapsed().as_secs_f32() * 1000.0 < FRAME_BUDGET_MS {
        run.pw.step();
        run.steps += 1;
        let floor = run.bounds.0.y / INCH - 2.0;
        for b in run.bodies.iter_mut().filter(|b| !b.lost) {
            if run.pw.bodies[b.h].translation().y < floor {
                b.lost = true;
                run.pw.bodies[b.h].set_enabled(false);
            }
        }
        if run.rest.after(run.steps, &run.pw, run.bodies.iter().map(|b| b.h)) {
            settled = true;
            break;
        }
    }
    let now: Vec<(u64, Transform)> = run.bodies.iter().map(|b| (b.id, now_of(&run, b))).collect();
    for (id, tf) in now {
        show(world, id, tf);
    }
    if settled || run.steps >= MAX_STEPS || run.bodies.is_empty() {
        finish(world, run);
    } else {
        world.resource_mut::<Dropping>().run = Some(run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world_with_floor() -> rp::PhysicsWorld {
        let mut pw = world_new();
        let f = pw.insert_body(rp::RigidBodyBuilder::fixed());
        // a floor 8 units thick, as a thin ground brush
        let half = 8.0 / INCH / 2.0;
        let mut pts = Vec::new();
        for x in [-5.0f32, 5.0] {
            for y in [-half * 2.0, 0.0] {
                for z in [-5.0f32, 5.0] {
                    pts.push(rp::Vector::new(x, y, z));
                }
            }
        }
        pw.insert_collider(rp::ColliderBuilder::convex_hull(&pts).unwrap(), Some(f));
        pw
    }

    fn drop_boxes(n: usize) -> Vec<[f32; 7]> {
        let shape = crate::phy::parse(&crate::phy::tests::box_phy([0.3, 0.45, 0.3], 30.0, true)).unwrap();
        let mut pw = world_with_floor();
        let mut hs = Vec::new();
        for i in 0..n {
            let tf = Transform { translation: Vec3::new((i % 3) as f32 * 10.0, 60.0 + i as f32 * 40.0, (i / 3) as f32 * 10.0), rotation: Quat::from_rotation_y(i as f32 * 0.7) * Quat::from_rotation_x(0.3), scale: Vec3::ONE };
            let h = pw.insert_body(rp::RigidBodyBuilder::dynamic().pose(pose(&tf)).ccd_enabled(true));
            for p in hulls(&shape, 1.0) {
                pw.insert_collider(rp::ColliderBuilder::new(p).density(30.0 / 0.162).friction(0.7), Some(h));
            }
            hs.push(h);
        }
        for _ in 0..MAX_STEPS {
            pw.step();
        }
        hs.iter()
            .map(|h| {
                let b = &pw.bodies[*h];
                let (p, q) = (b.translation().to_array(), b.rotation().to_array());
                [p[0], p[1], p[2], q[0], q[1], q[2], q[3]]
            })
            .collect()
    }

    /// A drum as its .phy has it: a 16-sided prism 28 units across and 45 high standing on its origin.
    fn drum() -> Vec<rp::Vector> {
        let mut pts = Vec::new();
        for i in 0..16 {
            let a = i as f32 / 16.0 * std::f32::consts::TAU;
            for y in [0.0, 45.0] {
                pts.push(rp::Vector::new(14.0 * a.cos(), y, 14.0 * a.sin()) / INCH);
            }
        }
        pts
    }

    fn walled_floor() -> rp::PhysicsWorld {
        let mut pw = world_new();
        let f = pw.insert_body(rp::RigidBodyBuilder::fixed());
        let slab = |lo: [f32; 3], hi: [f32; 3]| {
            let mut pts = Vec::new();
            for i in 0..8 {
                pts.push(rp::Vector::new([lo[0], hi[0]][i & 1], [lo[1], hi[1]][(i >> 1) & 1], [lo[2], hi[2]][(i >> 2) & 1]) / INCH);
            }
            rp::ColliderBuilder::convex_hull(&pts).unwrap()
        };
        for (lo, hi) in [([-272.0, -16.0, -272.0], [272.0, 0.0, 272.0]), ([-272.0, 0.0, -272.0], [-256.0, 256.0, 272.0]), ([256.0, 0.0, -272.0], [272.0, 256.0, 272.0]), ([-256.0, 0.0, -272.0], [256.0, 256.0, -256.0]), ([-256.0, 0.0, 256.0], [256.0, 256.0, 272.0])] {
            pw.insert_collider(slab(lo, hi).friction(0.8), Some(f));
        }
        pw
    }

    #[test]
    fn a_pile_of_thirty_settles_without_sinking_in() {
        let reach = (14.0f32 * 14.0 + 45.0 * 45.0).sqrt();
        for seed in [1u64, 7, 42, 1234567] {
            let mut pw = walled_floor();
            let mut hs = Vec::new();
            for (at, turn) in layout(Vec3::ZERO, 45.0, reach, 30, 105.0, seed) {
                let tf = Transform { translation: at, rotation: turn, scale: Vec3::ONE };
                let h = pw.insert_body(rp::RigidBodyBuilder::dynamic().pose(pose(&tf)).ccd_enabled(true).linear_damping(0.1).angular_damping(1.0));
                pw.insert_collider(rp::ColliderBuilder::convex_hull(&drum()).unwrap().density(300.0).friction(0.7).restitution(0.1), Some(h));
                hs.push(h);
            }
            let (mut steps, mut rest) = (0, Rest::default());
            while steps < MAX_STEPS && !rest.calm {
                pw.step();
                steps += 1;
                rest.after(steps, &pw, hs.iter().copied());
            }
            let worst = hs.iter().map(|h| { let b = &pw.bodies[*h]; (b.linvel().length(), b.angvel().length(), b.translation().y * INCH, b.is_sleeping()) }).fold((0.0f32, 0.0f32, 0.0f32, true), |a, x| if x.0 + x.1 > a.0 + a.1 { x } else { a });
            assert!(rest.calm, "seed {seed}: still moving after {steps} steps: fastest m/s, rad/s, height, asleep {worst:?}");
            let deepest = pw.contact_pairs().flat_map(|p| p.manifolds().iter().flat_map(|m| m.points.iter().map(|c| -c.dist * INCH))).fold(0.0f32, f32::max);
            assert!(deepest < 1.0, "seed {seed}: sunk in by {deepest}");
            assert!(hs.iter().all(|h| pw.bodies[*h].translation().y > -0.01), "seed {seed}: one went through the floor");
        }
    }

    #[test]
    fn the_same_drop_lands_the_same_and_on_the_floor() {
        let a = drop_boxes(6);
        let b = drop_boxes(6);
        assert_eq!(a, b, "two runs give the same numbers");
        // nothing fell through the thin floor
        assert!(a.iter().all(|p| p[1] > 0.0), "{a:?}");
    }
}
