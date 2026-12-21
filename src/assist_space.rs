//! Read-only spatial queries in Source coordinates. The worker owns the index and all geometry.
use crate::{
    actions::ActionResult,
    assist_scene::{self as scene, Body, V3},
    editor::{Editor, Ents, PickInfo},
};
use bevy::{
    math::DVec3 as V,
    prelude::{Resource, Vec3, World},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

const EPS: f64 = 0.001;
const MAX_CELLS: usize = 65536;
const MAX_ROWS: usize = 100_000;
const LIMIT: &str = "too much geometry or too many cells; use a smaller box or larger cell";

fn v(p: V3) -> V {
    V::from_array(p)
}
fn round(x: f64) -> f64 {
    (x * 1000.).round() / 1000.
}
fn xyz(p: V) -> V3 {
    p.to_array().map(round)
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Bounds {
    min: V3,
    max: V3,
}

impl Bounds {
    fn new(a: V, b: V) -> Self {
        Self {
            min: a.to_array(),
            max: b.to_array(),
        }
    }
    fn lo(self) -> V {
        v(self.min)
    }
    fn hi(self) -> V {
        v(self.max)
    }
    fn mid(self) -> V {
        (self.lo() + self.hi()) * 0.5
    }
    fn size(self) -> V {
        self.hi() - self.lo()
    }
    fn expand(self, d: f64) -> Self {
        Self::new(self.lo() - V::splat(d), self.hi() + V::splat(d))
    }
    fn hits(self, b: Self) -> bool {
        self.lo().cmple(b.hi()).all() && b.lo().cmple(self.hi()).all()
    }
    fn contains(self, p: V) -> bool {
        self.lo().cmple(p).all() && p.cmple(self.hi()).all()
    }
    fn dimensions(self, cell: f64, layers: bool) -> Result<[usize; 3], String> {
        let mut n = self.size().to_array().map(|x| (x / cell).ceil() as usize);
        if !layers {
            n[2] = 1;
        }
        if n.contains(&0) || n.into_iter().fold(1usize, usize::saturating_mul) > MAX_CELLS {
            return Err(LIMIT.into());
        }
        Ok(n)
    }
}

#[derive(Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Request {
    #[serde(rename = "box")]
    area: Option<Bounds>,
    from: Option<V3>,
    to: Option<V3>,
    point: Option<V3>,
    object_id: Option<u64>,
    radius: Option<f64>,
    cell: Option<f64>,
    layers: bool,
    jump: bool,
    gap: Option<f64>,
    threshold: Option<f64>,
    offset: usize,
    limit: Option<usize>,
}
impl Request {
    fn cell(&self) -> f64 {
        self.cell.unwrap_or(16.)
    }
    fn validate(&mut self, cmd: &str) -> Result<(), String> {
        if self.limit.is_some_and(|n| !(1..=500).contains(&n))
            || self.offset > MAX_ROWS
            || !(0.0..=64.).contains(&self.gap.unwrap_or(2.))
            || !(1.01..=100.).contains(&self.threshold.unwrap_or(2.))
        {
            return Err("limit 1..500, offset 0..100000, gap 0..64, threshold 1.01..100".into());
        }
        if cmd == "nearby"
            && (self.object_id.is_some() == self.point.is_some()
                || !self.radius.is_some_and(|d| (0.0..=8192.).contains(&d)))
        {
            return Err("give either object_id or point and radius 0..8192".into());
        }
        if cmd == "walk_path" {
            let (a, b) = (
                v(self.from.ok_or("from required")?),
                v(self.to.ok_or("to required")?),
            );
            self.area
                .get_or_insert(Bounds::new(a.min(b), a.max(b)).expand(256.));
        }
        if let Some(b) = self.area {
            if b.size().min_element() <= 0.
                || !b.size().is_finite()
                || b.lo().abs().max(b.hi().abs()).max_element() > 1e6
            {
                return Err("invalid box min/max".into());
            }
            if cmd.starts_with("walk_") || cmd == "describe_area" || cmd == "region_grid" {
                let max = if cmd == "region_grid" { 4096. } else { 32. };
                if !(4.0..=max).contains(&self.cell()) {
                    return Err(format!("cell must be 4..{max}"));
                }
                b.dimensions(self.cell(), self.layers)?;
                if [self.from, self.to]
                    .into_iter()
                    .flatten()
                    .any(|p| !b.contains(v(p)))
                {
                    return Err("endpoints outside box".into());
                }
            }
        } else if matches!(cmd, "region_grid" | "describe_area" | "walk_map") {
            return Err("box required".into());
        }
        Ok(())
    }
    fn page(&self, mut meta: Value, items: Vec<Value>) -> Value {
        meta["total"] = json!(items.len());
        let (rows, next, _) = scene::page(items, self.offset, self.limit.unwrap_or(100), 44000);
        meta["items"] = json!(rows);
        meta["next_offset"] = json!(next);
        meta
    }
}

struct Brush {
    id: u64,
    text: String,
    water: bool,
    disp: bool,
    /// Classname and `solidity` of the brush entity the brush belongs to.
    owner: Option<(String, String)>,
}

struct Snapshot {
    blocks: Vec<Brush>,
    things: Vec<(u64, crate::doc::Ent, Option<PickInfo>)>,
    patches: Vec<crate::terrain::Patch>,
    vfs: Option<Arc<crate::vfs::Vfs>>,
}

// Tool brushes a player walks through.
const PASS: &[&str] = &[
    "tools/toolshint",
    "tools/toolsskip",
    "tools/toolsareaportal",
    "tools/toolsoccluder",
    "tools/toolsblocklight",
    "tools/toolsblock_los",
    "tools/toolsblockbullets",
    "tools/toolsfog",
    "tools/toolsorigin",
    "tools/toolsinvisibleladder",
    "tools/toolsnpcclip",
];
// Brush entities without player collision whatever their textures.
const GHOSTS: &[&str] = &[
    "func_illusionary",
    "func_dustmotes",
    "func_dustcloud",
    "func_precipitation",
    "func_smokevolume",
    "func_ladder",
    "func_areaportal",
    "func_areaportalwindow",
    "func_occluder",
    "func_viscluster",
    "func_clip_vphysics",
    "func_buyzone",
    "func_bomb_target",
    "func_hostage_rescue",
    "func_nobuild",
    "func_fog_volume",
];

/// Kind, class and player collision of a brush; `None` for brushes that are neither seen nor felt.
fn brush_kind(
    mats: &[String],
    water: bool,
    owner: Option<&(String, String)>,
) -> Option<(&'static str, String, bool)> {
    let class = owner.map(|o| o.0.to_ascii_lowercase());
    if water || class.as_deref() == Some("func_water_analog") {
        return Some(("water", "water".into(), false));
    }
    if class.as_deref().is_some_and(|c| c.starts_with("trigger_")) {
        return None;
    }
    let tools = !mats.is_empty() && mats.iter().all(|m| m.starts_with("tools/"));
    let (kind, mut name, mut collide) = if !tools {
        ("block", "block".to_owned(), true)
    } else if mats.iter().any(|m| m == crate::mech::TRIGGER_MATERIAL) {
        return None;
    } else if let Some(m) = mats
        .iter()
        .find(|m| *m == crate::layers::CLIP_PLAYERS || *m == crate::layers::CLIP_ALL)
    {
        ("clip", m[6..].to_owned(), true)
    } else if mats.iter().any(|m| m == "tools/toolsnpcclip") {
        ("clip", "toolsnpcclip".to_owned(), false)
    } else if let Some(m) = mats.iter().find(|m| !PASS.contains(&m.as_str())) {
        // nodraw, invisible, skybox: not drawn, still a wall
        ("block", m[6..].to_owned(), true)
    } else {
        return None;
    };
    if let Some(c) = class {
        let (_, solidity) = owner.unwrap();
        if GHOSTS.contains(&c.as_str())
            || c.starts_with("env_")
            || (c == "func_brush" && solidity.trim() == "1")
        {
            collide = false;
        }
        name = c;
    }
    Some((kind, name, collide))
}

/// Materials of a brush's sides, lower case with forward slashes, as [`brush_kind`] takes them.
fn side_materials(text: &str) -> Vec<String> {
    crate::brushedit::side_kvs(text)
        .iter()
        .map(|kv| {
            kv.iter()
                .find(|(k, _)| k == "material")
                .map_or(String::new(), |(_, m)| m.to_ascii_lowercase().replace('\\', "/"))
        })
        .collect()
}

/// Classname and `solidity` of the brush entity a brush belongs to.
fn brush_owner(doc: &crate::doc::Doc, id: u64) -> Option<(String, String)> {
    let o = doc.solid_owner(id)?;
    o.entity()?;
    let kv = doc.owner_kv(o).unwrap_or_default();
    let get = |k: &str| kv.iter().rev().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|x| x.1.clone()).unwrap_or_default();
    Some((get("classname"), get("solidity")))
}

/// What a brush is to a walking player, the same way the walking checks see it: kind (block, clip, water) and
/// whether it stops the player. `None` for triggers and brushes that are neither seen nor felt.
pub(crate) fn player_kind(doc: &crate::doc::Doc, id: u64, water: bool) -> Option<(&'static str, bool)> {
    let text = doc.solid(id)?;
    let owner = brush_owner(doc, id);
    brush_kind(&side_materials(text), water, owner.as_ref()).map(|(k, _, c)| (k, c))
}

/// Texels per unit along a face's two main directions, most and least: the singular values of the
/// surface-to-UV map. `u` and `v` are the texture axes divided by their scales.
pub(crate) fn principal_density(u: [f64; 3], w: [f64; 3], normal: [f64; 3]) -> (f64, f64) {
    let n = v(normal).normalize_or_zero();
    let tangent = |d: V| d - n * d.dot(n);
    let (u, w) = (tangent(v(u)), tangent(v(w)));
    let (a, b, c) = (u.dot(u), u.dot(w), w.dot(w));
    let root = (((a - c) * 0.5).powi(2) + b * b).sqrt();
    let most = ((a + c) * 0.5 + root).max(0.).sqrt().max(1e-8);
    let least = ((a + c) * 0.5 - root).max(0.).sqrt().max(1e-8);
    (most, least)
}

/// Whether a model entity stops a player: `solid 0`, debris and ragdolls do not.
pub(crate) fn thing_collides(e: &crate::doc::Ent, model: &str) -> bool {
    let class = e.class().to_ascii_lowercase();
    let flags = e
        .get("spawnflags")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    model.to_ascii_lowercase().ends_with(".mdl")
        && !e.get("solid").is_some_and(|s| s.trim() == "0")
        && class != "prop_ragdoll"
        && !(class.starts_with("prop_physics") && flags & 4 != 0)
}

impl Snapshot {
    fn take(world: &World) -> Result<Self, String> {
        let doc = &world.resource::<Editor>().doc;
        let brushes = world
            .get_resource::<crate::brushes::Brushes>()
            .ok_or("no brushes")?;
        let ents = world.get_resource::<Ents>().ok_or("no entities")?;
        let patches = world
            .get_resource::<crate::terrain::Terrain>()
            .map(|t| t.patches.as_slice())
            .unwrap_or_default();
        if brushes.info.len() + ents.pick.len() > 60000
            || patches.iter().map(|p| p.tris.len()).sum::<usize>() > 400000
        {
            return Err("map exceeds spatial index budget".into());
        }
        let mut blocks = Vec::new();
        let mut bytes = 0;
        let mut owners = HashMap::<u64, (String, String)>::new();
        for (&id, b) in &brushes.info {
            let g = &b.geo;
            if g.trigger {
                continue;
            }
            if let Some(t) = doc.solid(id) {
                bytes += t.len();
                if bytes > 128 * 1024 * 1024 {
                    return Err("brush text exceeds spatial index budget".into());
                }
                let owner = doc.solid_owner(id).and_then(|o| {
                    let key = o.entity()?;
                    let found = owners.entry(key).or_insert_with(|| {
                        let kv = doc.owner_kv(o).unwrap_or_default();
                        let get = |k: &str| {
                            kv.iter()
                                .rev()
                                .find(|(a, _)| a.eq_ignore_ascii_case(k))
                                .map(|x| x.1.clone())
                                .unwrap_or_default()
                        };
                        (get("classname"), get("solidity"))
                    });
                    Some(found.clone())
                });
                blocks.push(Brush {
                    id,
                    text: t.to_owned(),
                    water: g.water,
                    disp: g.disp,
                    owner,
                });
            }
        }
        let things = doc
            .points()
            .filter(|(id, _)| !ents.backstage.contains(id))
            .map(|(id, e)| (id, e.clone(), ents.pick.get(&id).cloned()))
            .take(60001)
            .collect::<Vec<_>>();
        if things.len() > 60000 {
            return Err("too many entities".into());
        }
        Ok(Self {
            blocks,
            things,
            patches: patches.iter().filter(|p| !p.sheet).cloned().collect(),
            vfs: world
                .get_resource::<crate::assets::Lib>()
                .map(|l| l.vfs.clone()),
        })
    }
}

type Job = (&'static str, Request);
#[derive(Resource)]
struct Worker {
    /// Map, document revision and model geometry the index was built from.
    rev: (u64, u64, u64),
    /// Dropped once the snapshot is stale, so the thread ends after its current job.
    send: Option<mpsc::Sender<Job>>,
    recv: Mutex<mpsc::Receiver<(Job, ActionResult)>>,
    queue: Vec<Job>,
    done: VecDeque<(Job, ActionResult)>,
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

/// Changes when a model gets its real shape or is spawned again without an edit to the map,
/// as when its files arrive later in «Онлайн».
fn models_version(world: &World) -> u64 {
    use std::hash::{BuildHasher, Hash, Hasher};
    let Some(ents) = world.get_resource::<Ents>() else {
        return 0;
    };
    let state =
        std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default();
    // Summed per entry so the map's iteration order does not matter.
    let mut sum = 0u64;
    for (id, p) in &ents.pick {
        let mut h = state.build_hasher();
        id.hash(&mut h);
        p.model.hash(&mut h);
        for x in p.world_from_local.to_cols_array() {
            x.to_bits().hash(&mut h);
        }
        for x in [p.local_min, p.local_max] {
            x.to_array().map(f32::to_bits).hash(&mut h);
        }
        sum = sum.wrapping_add(h.finish());
    }
    for (id, e) in &ents.roots {
        let mut h = state.build_hasher();
        (id, e.to_bits()).hash(&mut h);
        sum = sum.wrapping_add(h.finish());
    }
    let vfs = world
        .get_resource::<crate::assets::Lib>()
        .map_or(0, |l| Arc::as_ptr(&l.vfs) as usize as u64);
    sum ^ vfs.rotate_left(17)
}

pub fn request(world: &mut World, cmd: &'static str, mut r: Request) -> ActionResult {
    r.validate(cmd)?;
    let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
    let rev = (ed.doc.epoch, ed.revision, models_version(world));
    let job = (cmd, r);
    let busy = json!({"busy":true,"retry_ms":150});
    if let Some(mut worker) = world.get_resource_mut::<Worker>() {
        loop {
            let reply = worker.recv.get_mut().unwrap().try_recv();
            match reply {
                Ok((key, value)) => {
                    worker.queue.retain(|k| *k != key);
                    worker.done.push_back((key, value));
                    if worker.done.len() > 8 {
                        worker.done.pop_front();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) if worker.send.is_none() => break,
                Err(_) => {
                    world.remove_resource::<Worker>();
                    return Err("spatial worker stopped".into());
                }
            }
        }
        if worker.rev == rev
            && let Some(send) = worker.send.clone()
        {
            if let Some((_, answer)) = worker.done.iter().find(|(k, _)| k == &job) {
                return answer.clone();
            }
            if worker.queue.len() < 8 && !worker.queue.contains(&job) {
                send.send(job.clone()).map_err(|e| e.to_string())?;
                worker.queue.push(job);
            }
            return Ok(busy);
        }
        // Questions about the old snapshot are dropped. While the same map is being edited
        // one build runs at a time; another map starts at once.
        worker.stop.store(true, Ordering::Relaxed);
        worker.send = None;
        worker.queue.clear();
        if worker.rev.0 == rev.0 && !worker.thread.is_finished() {
            return Ok(busy);
        }
    }
    let snap = Snapshot::take(world)?;
    let (send, inbox) = mpsc::channel::<Job>();
    let (out, recv) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let halt = stop.clone();
    let thread = std::thread::Builder::new()
        .name("wfedit-assist-space".into())
        .spawn(move || {
            let index = Index::build(snap);
            for (cmd, r) in inbox {
                if halt.load(Ordering::Relaxed) {
                    break;
                }
                let mut result = index.run(cmd, &r);
                if let Ok(data) = &mut result {
                    data["revision"] = json!(rev.1);
                }
                if out.send(((cmd, r), result)).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    send.send(job.clone()).map_err(|e| e.to_string())?;
    world.insert_resource(Worker {
        rev,
        send: Some(send),
        recv: Mutex::new(recv),
        queue: vec![job],
        done: VecDeque::new(),
        stop,
        thread,
    });
    Ok(busy)
}

// Slabs on face normals and edge cross products give an exact intersection
// with an axis-aligned player hull, including sloping faces and turned props.
struct Part {
    body: Body,
    planes: Vec<(V, f64, f64)>,
    terrain_normal: Option<V>,
}
impl Part {
    fn new(body: Body, terrain_normal: Option<V>) -> Self {
        let mut axes = vec![V::X, V::Y, V::Z];
        for d in body.normals.iter().copied().map(v).chain(
            body.edges
                .iter()
                .flat_map(|e| [V::X, V::Y, V::Z].map(|a| a.cross(v(*e)))),
        ) {
            let n = d.normalize_or_zero();
            if n != V::ZERO && !axes.iter().any(|a| a.dot(n).abs() > 0.999999) {
                axes.push(n)
            }
        }
        let planes = axes
            .into_iter()
            .map(|n| {
                let (lo, hi) = body
                    .pts
                    .iter()
                    .map(|p| v(*p).dot(n))
                    .fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
                (n, lo, hi)
            })
            .collect();
        Self {
            body,
            planes,
            terrain_normal,
        }
    }
    fn bounds(&self) -> Bounds {
        Bounds {
            min: self.body.lo,
            max: self.body.hi,
        }
    }
    fn inside(&self, p: V) -> bool {
        self.planes
            .iter()
            .all(|&(n, l, h)| (l - EPS..=h + EPS).contains(&n.dot(p)))
    }
    fn column(&self, p: V, half: V) -> Option<(f64, f64, f64)> {
        let mut bottom = f64::MIN;
        let mut top = f64::MAX;
        let mut slope = 1.;
        for &(n, lo, hi) in &self.planes {
            let c = n.x * p.x + n.y * p.y;
            let r = n.x.abs() * half.x + n.y.abs() * half.y;
            if n.z.abs() < 1e-8 {
                if c < lo - r - EPS || c > hi + r + EPS {
                    return None;
                }
            } else {
                let a = (lo - r - c) / n.z;
                let b = (hi + r - c) / n.z;
                bottom = bottom.max(a.min(b));
                if a.max(b) < top {
                    top = a.max(b);
                    slope = n.z.abs();
                }
                if bottom > top + EPS {
                    return None;
                }
            }
        }
        Some((bottom, top, self.terrain_normal.map_or(slope, |n| n.z)))
    }
}

struct Face {
    side: usize,
    mat: String,
    u: V,
    v: V,
    scales: [f64; 2],
    normal: V,
    at: V,
}
struct Object {
    id: u64,
    kind: &'static str,
    class: String,
    bounds: Bounds,
    parts: Vec<Part>,
    faces: Vec<Face>,
    /// Stops a walking player; what is seen and what is felt differ for clips, nodraw and props.
    collide: bool,
    /// A model without a collision shape (.phy): stands in as its drawn box.
    approx: bool,
}
impl Object {
    /// Something that can stand or rest on something else.
    fn solid(&self) -> bool {
        !matches!(self.kind, "water" | "clip") && !self.parts.is_empty()
    }
    fn block(&self) -> bool {
        self.kind == "block"
    }
    fn make(id: u64, kind: &'static str, parts: Vec<Part>, at: V) -> Self {
        let bounds = parts
            .iter()
            .map(Part::bounds)
            .reduce(|a, b| Bounds::new(a.lo().min(b.lo()), a.hi().max(b.hi())))
            .unwrap_or(Bounds::new(at, at));
        Self {
            id,
            kind,
            class: kind.into(),
            bounds,
            collide: kind != "water" && !parts.is_empty(),
            parts,
            faces: vec![],
            approx: false,
        }
    }
    fn columns(&self, p: V, half: V) -> impl Iterator<Item = (f64, f64, f64)> + '_ {
        self.parts.iter().filter_map(move |s| s.column(p, half))
    }
}

#[derive(Default)]
struct Index {
    objects: Vec<Object>,
    grid: HashMap<(i32, i32), Vec<usize>>,
    large: Vec<usize>,
}
fn cells(b: Bounds) -> Option<impl Iterator<Item = (i32, i32)>> {
    let [x, y, _] = b.min.map(|d| (d / 256.).floor() as i32);
    let [u, w, _] = b.max.map(|d| (d / 256.).floor() as i32);
    ((i64::from(u) - i64::from(x) + 1).saturating_mul(i64::from(w) - i64::from(y) + 1) <= 1024)
        .then(|| (x..=u).flat_map(move |i| (y..=w).map(move |j| (i, j))))
}
impl Index {
    fn insert(&mut self, o: Object) {
        let i = self.objects.len();
        if let Some(list) = cells(o.bounds) {
            for key in list {
                self.grid.entry(key).or_default().push(i)
            }
        } else {
            self.large.push(i)
        }
        self.objects.push(o)
    }
    fn near(&self, b: Bounds) -> Vec<usize> {
        let mut ids = if let Some(list) = cells(b) {
            let mut ids = self.large.clone();
            for key in list {
                if let Some(group) = self.grid.get(&key) {
                    ids.extend(group)
                }
            }
            ids.sort_unstable();
            ids.dedup();
            ids
        } else {
            (0..self.objects.len()).collect()
        };
        ids.retain(|&i| b.hits(self.objects[i].bounds));
        ids
    }
    fn build(mut s: Snapshot) -> Self {
        let mut index = Self::default();
        let mut terrain = HashMap::<u64, Vec<_>>::new();
        for p in s.patches {
            terrain.entry(p.solid).or_default().push(p);
        }
        s.blocks.sort_unstable_by_key(|b| b.id);
        for Brush {
            id,
            text,
            water,
            disp,
            owner,
        } in s.blocks
        {
            let kvs = crate::brushedit::side_kvs(&text);
            let mats = side_materials(&text);
            let (kind, class, collide) = match brush_kind(&mats, water, owner.as_ref()) {
                Some(k) => k,
                None if disp => ("block", "block".to_owned(), true),
                None => continue,
            };
            let Some(solid) = crate::brushedit::parse(&text) else {
                continue;
            };
            let (faces, _) = crate::brush::solid_faces(&solid);
            let mut uv = vec![];
            for f in &faces {
                let Some(kv) = kvs.get(f.side_index) else {
                    continue;
                };
                let get = |key: &str| {
                    kv.iter()
                        .find(|(k, _)| k == key)
                        .map(|(_, s)| s.as_str())
                        .unwrap_or("")
                };
                let axis = |key| {
                    crate::brush::parse_axis(get(key))
                        .map_or((V::ZERO, 0.25), |a| (v(a.dir) / a.scale, a.scale))
                };
                let (u, su) = axis("uaxis");
                let (w, sv) = axis("vaxis");
                uv.push(Face {
                    side: f.side_index,
                    mat: get("material").to_owned(),
                    u,
                    v: w,
                    scales: [su, sv],
                    normal: v(f.normal),
                    at: v(f.verts[0]),
                });
            }
            if disp && let Some(patches) = terrain.remove(&id) {
                let mut parts = vec![];
                let mut samples = vec![];
                for patch in patches {
                    let base = uv.iter().find(|f| f.side == patch.side);
                    for t in patch.tris {
                        let pts = t.map(|k| patch.pos[k as usize]);
                        let [a, b, c] = pts.map(v);
                        let normal = (b - a).cross(c - a).normalize_or_zero();
                        let mut body = Body::from_points(pts.to_vec(), &[normal.to_array()]);
                        body.edges =
                            vec![(b - a).to_array(), (c - b).to_array(), (a - c).to_array()];
                        parts.push(Part::new(body, Some(normal)));
                        if let Some(f) = base {
                            let [x, y, z] = t.map(|k| v(patch.flat[k as usize]));
                            // UVs stay attached to the undeformed vertices.
                            let grad = |d: V| {
                                let area = (b - a).cross(c - a).length().max(1e-10);
                                ((c - a).cross(normal) * d.dot(y - x)
                                    + normal.cross(b - a) * d.dot(z - x))
                                    / area
                            };
                            samples.push(Face {
                                side: f.side,
                                mat: f.mat.clone(),
                                u: grad(f.u),
                                v: grad(f.v),
                                scales: f.scales,
                                normal,
                                at: (a + b + c) / 3.,
                            });
                        }
                    }
                }
                let mut o = Object::make(id, "ground", parts, V::ZERO);
                o.faces = samples;
                index.insert(o);
            } else if let Some(body) = Body::from_faces(
                &faces
                    .into_iter()
                    .map(|f| (f.verts, f.normal))
                    .collect::<Vec<_>>(),
            ) {
                let mut o = Object::make(id, kind, vec![Part::new(body, None)], V::ZERO);
                o.faces = uv;
                o.class = class;
                o.collide = collide;
                index.insert(o);
            }
        }
        let mut models = HashMap::new();
        for (id, e, pick) in s.things {
            let at = v(e.vec3("origin").unwrap_or_default().map(f64::from));
            let mut parts = vec![];
            let mut collide = false;
            let mut approx = false;
            if let Some(p) = pick
                && let Some(model) = &p.model
            {
                collide = thing_collides(&e, model);
                let key = model.to_ascii_lowercase().replace('\\', "/");
                let shape = models.entry(key.clone()).or_insert_with(|| {
                    let path = format!("{}.phy", key.strip_suffix(".mdl").unwrap_or(&key));
                    s.vfs
                        .as_ref()?
                        .read(&path)
                        .and_then(|b| crate::phy::parse(&b))
                });
                if let Some(shape) = shape {
                    for hull in scene::thing_hulls(&e, shape)
                        .into_iter()
                        .filter(|h| h.len() >= 4)
                    {
                        parts.push(Part::new(Body::from_hull(hull, &[]), None))
                    }
                }
                if parts.is_empty() {
                    let m = p.world_from_local;
                    let src = |p| crate::scene::to_source(p).map(f64::from);
                    let corners = (0..8)
                        .map(|i| {
                            let a = Vec3::from_array([0, 1, 2].map(|k| {
                                if i & (1 << k) == 0 {
                                    p.local_min[k]
                                } else {
                                    p.local_max[k]
                                }
                            }));
                            src(m.transform_point3(a))
                        })
                        .collect();
                    let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|d| src(m.transform_vector3(d)));
                    parts.push(Part::new(Body::from_obb(corners, axes), None));
                    approx = true;
                }
            }
            let mut o = Object::make(id, "thing", parts, at);
            o.class = e.class().to_owned();
            o.collide &= collide;
            o.approx = approx && o.collide;
            index.insert(o)
        }
        index
    }
}

// Nearest points on a pair of convex pieces. Keep both witnesses when
// reducing the Minkowski simplex so the gap also has a position on the map.
#[derive(Clone, Copy)]
struct Pair(V, V);
impl Pair {
    fn d(self) -> V {
        self.1 - self.0
    }
    fn mix(self, b: Pair, t: f64) -> Pair {
        Pair(self.0.lerp(b.0, t), self.1.lerp(b.1, t))
    }
}
fn nearest(a: &Part, b: &Part) -> Pair {
    let x = a.bounds();
    let y = b.bounds();
    let mid = (x.lo().max(y.lo()) + x.hi().min(y.hi())) * 0.5;
    let bounds = Pair(mid.clamp(x.lo(), x.hi()), mid.clamp(y.lo(), y.hi()));
    if a.inside(bounds.0) && b.inside(bounds.1) {
        return bounds;
    }
    let support = |s: &Part, d: V| {
        s.body
            .pts
            .iter()
            .copied()
            .map(v)
            .max_by(|x, y| x.dot(d).total_cmp(&y.dot(d)))
            .unwrap()
    };
    let mut closest = Pair(v(a.body.pts[0]), v(b.body.pts[0]));
    let mut simplex = vec![closest];
    for _ in 0..48 {
        let d = closest.d();
        let p = Pair(support(a, d), support(b, -d));
        if d.length_squared() < 1e-10 || d.dot(d - p.d()) < 1e-9 {
            break;
        }
        let mut next = vec![p];
        let mut best = p;
        for (i, &q) in simplex.iter().enumerate() {
            let u = q.d() - p.d();
            let t = -p.d().dot(u) / u.length_squared();
            if (0.0..=1.).contains(&t)
                && p.mix(q, t).d().length_squared() < best.d().length_squared()
            {
                best = p.mix(q, t);
                next = vec![p, q]
            }
            for &r in &simplex[..i] {
                let w = r.d() - p.d();
                let n = u.cross(w);
                let x = -p.d().dot(w.cross(n)) / n.length_squared();
                let y = -p.d().dot(n.cross(u)) / n.length_squared();
                if x >= 0. && y >= 0. && x + y <= 1. {
                    let point = Pair(
                        p.0 + (q.0 - p.0) * x + (r.0 - p.0) * y,
                        p.1 + (q.1 - p.1) * x + (r.1 - p.1) * y,
                    );
                    if point.d().length_squared() < best.d().length_squared() {
                        best = point;
                        next = vec![p, q, r];
                    }
                }
            }
        }
        if best.d().length_squared() >= d.length_squared() {
            break;
        }
        closest = best;
        simplex = next;
    }
    closest
}
fn separation(a: &Object, b: &Object, radius: f64) -> Option<(Pair, bool)> {
    let point = |o: &Object| Part::new(Body::from_box(o.bounds.min, o.bounds.max), None);
    let pa = a.parts.is_empty().then(|| point(a));
    let pb = b.parts.is_empty().then(|| point(b));
    let mut best = None;
    let mut distance = radius + EPS;
    for x in a.parts.iter().chain(&pa) {
        if !x.bounds().expand(distance).hits(b.bounds) {
            continue;
        }
        for y in b.parts.iter().chain(&pb) {
            if !x.bounds().expand(distance).hits(y.bounds()) {
                continue;
            }
            if scene::overlap(&x.body, &y.body, EPS).is_some() {
                let at = (x.bounds().lo().max(y.bounds().lo())
                    + x.bounds().hi().min(y.bounds().hi()))
                    * 0.5;
                return Some((Pair(at, at), true));
            }
            let pair = nearest(x, y);
            if pair.d().length() < distance {
                distance = pair.d().length();
                best = Some((pair, false))
            }
        }
    }
    best
}
/// Range of one coordinate over the part cut to a box. The part's slabs bound it exactly, so the
/// corners of the cut piece are where three of those planes meet.
fn clipped_range(part: &Part, clip: Bounds, axis: usize) -> Option<(f64, f64)> {
    let mut planes: Vec<(V, f64)> = vec![];
    for &(n, lo, hi) in &part.planes {
        planes.push((n, hi));
        planes.push((-n, -lo));
    }
    for k in 0..3 {
        let mut e = V::ZERO;
        e[k] = 1.;
        planes.push((e, clip.max[k]));
        planes.push((-e, -clip.min[k]));
    }
    let mut range: Option<(f64, f64)> = None;
    for i in 0..planes.len() {
        for j in i + 1..planes.len() {
            let bc = planes[i].0.cross(planes[j].0);
            if bc.length_squared() < 1e-12 {
                continue;
            }
            for l in j + 1..planes.len() {
                let [(a, da), (b, db), (c, dc)] = [planes[i], planes[j], planes[l]];
                let det = a.dot(b.cross(c));
                if det.abs() < 1e-9 {
                    continue;
                }
                let p = (b.cross(c) * da + c.cross(a) * db + a.cross(b) * dc) / det;
                if planes.iter().all(|&(n, d)| n.dot(p) <= d + 1e-6) {
                    let t = p[axis];
                    range = Some(range.map_or((t, t), |(lo, hi)| (lo.min(t), hi.max(t))));
                }
            }
        }
    }
    range
}
fn span(part: &Part, n: V) -> (f64, f64) {
    part.body
        .pts
        .iter()
        .map(|p| v(*p).dot(n))
        .fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)))
}
/// How `a` meets `b` within `gap`: 1 when `a` rests on top of `b`, -1 when `a` holds `b` up,
/// 0 for a side contact or none. The contact normal is the separating axis with the largest
/// separation, so a block on a slope rests on the slope, not on the hill's highest point.
fn rests(a: &Object, b: &Object, gap: f64) -> i32 {
    let mut found = 0;
    for x in &a.parts {
        if !x.bounds().expand(gap + EPS).hits(b.bounds) {
            continue;
        }
        for y in &b.parts {
            if !x.bounds().expand(gap + EPS).hits(y.bounds()) {
                continue;
            }
            let mut best: Option<(f64, V, i32)> = None;
            for &(n, _, _) in x.planes.iter().chain(&y.planes) {
                let n = if n.z < 0. { -n } else { n };
                let (alo, ahi) = span(x, n);
                let (blo, bhi) = span(y, n);
                let (sep, side) = if alo - bhi >= blo - ahi {
                    (alo - bhi, 1)
                } else {
                    (blo - ahi, -1)
                };
                if best.is_none_or(|(s, m, _)| sep > s + EPS || (sep > s - EPS && n.z > m.z)) {
                    best = Some((sep, n, side))
                }
            }
            let Some((sep, n, side)) = best else { continue };
            if sep > gap + EPS {
                continue;
            }
            if n.z >= 0.7071 {
                if side == 1 {
                    return 1;
                }
                found = -1;
            }
        }
    }
    found
}
fn inside(a: &Object, b: &Object) -> bool {
    let has = |p| b.parts.iter().any(|s| s.inside(p));
    if a.parts.is_empty() {
        has(a.bounds.mid())
    } else {
        a.parts
            .iter()
            .all(|s| s.body.pts.iter().all(|p| has(v(*p))))
    }
}
impl Index {
    fn nearby(&self, r: &Request) -> ActionResult {
        let point = Object::make(0, "point", vec![], v(r.point.unwrap_or_default()));
        let a = if let Some(id) = r.object_id {
            self.objects
                .iter()
                .find(|x| x.id == id)
                .ok_or("unknown object_id")?
        } else {
            &point
        };
        let radius = r.radius.unwrap();
        let mut rows = vec![];
        for i in self.near(a.bounds.expand(radius)) {
            let b = &self.objects[i];
            if Some(b.id) == r.object_id {
                continue;
            }
            let Some((pair, overlap)) = separation(a, b, radius) else {
                continue;
            };
            let distance = pair.d().length();
            let touching = distance <= EPS;
            let delta = if touching {
                b.bounds.mid() - a.bounds.mid()
            } else {
                pair.d()
            };
            let mut directions = vec![];
            for (k, (neg, pos)) in [("west", "east"), ("south", "north"), ("below", "above")]
                .into_iter()
                .enumerate()
            {
                if delta[k].abs() > EPS {
                    directions.push(if delta[k] < 0. { neg } else { pos })
                }
            }
            let relation = if inside(a, b) {
                "inside"
            } else if inside(b, a) {
                "contains"
            } else if overlap {
                "intersects"
            } else if !touching {
                "gap"
            } else if a.parts.is_empty() {
                if (a.bounds.min[2] - b.bounds.max[2]).abs() < EPS {
                    "stands_on"
                } else {
                    "adjacent"
                }
            } else {
                match rests(a, b, EPS) {
                    1 => "stands_on",
                    -1 => "supports",
                    _ => "adjacent",
                }
            };
            rows.push((distance,json!({"id":b.id,"kind":b.kind,"class":b.class,"distance":round(distance),"direction":directions,
              "contact":if overlap{"intersects"}else if touching{"touches"}else{"gap"},"relation":relation,"at":xyz(pair.1)})));
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(r.page(json!({}), rows.into_iter().map(|x| x.1).collect()))
    }
    fn gaps(&self, ids: &[usize], r: &Request) -> Result<Vec<Value>, String> {
        let mut out = vec![];
        let gap = r.gap.unwrap_or(2.);
        let mut checks = 0;
        for &i in ids {
            let a = &self.objects[i];
            if !a.block() {
                continue;
            }
            let b = a.bounds;
            let neighbors = self.near(b.expand(gap.max(2.)));
            checks += neighbors.len();
            if checks > 2_000_000 || out.len() > MAX_ROWS {
                return Err(LIMIT.into());
            }
            for &j in &neighbors {
                let other = &self.objects[j];
                if i >= j || !other.block() {
                    continue;
                }
                let Some((p, false)) = separation(a, other, gap) else {
                    continue;
                };
                let width = p.d().length();
                let mut at = (p.0 + p.1) * 0.5;
                if width <= EPS {
                    continue;
                }
                // Parallel faces have no single nearest pair: move the point along the seam
                // to the box when both faces still border the gap there.
                if let Some(area) = r.area
                    && !area.contains(at)
                {
                    let g = p.d() / width;
                    let c = area.mid();
                    let m = c - g * g.dot(c - at);
                    let side = |o: &Object, q: V| o.parts.iter().any(|s| s.inside(q));
                    if !(area.contains(m)
                        && side(a, m - g * (width * 0.5))
                        && side(other, m + g * (width * 0.5)))
                    {
                        continue;
                    }
                    at = m;
                }
                if neighbors.iter().any(|&k| {
                    k != i
                        && k != j
                        && self.objects[k].block()
                        && self.objects[k].parts[0].inside(at)
                }) {
                    continue;
                }
                out.push(json!({"kind":"seam","ids":[a.id,other.id],"at":xyz(at),"gap":round(p.d().length()),"move_first":xyz(p.d())}));
            }
            // A wall should cover the edge of the slab. Coplanar adjoining
            // floors continue the room, so subtract those intervals too.
            if r.area.is_none() || b.size().z > b.size().x.min(b.size().y) * 0.5 {
                continue;
            }
            let mut sides = vec![];
            let mut walls = 0;
            for k in 0..2 {
                let t = 1 - k;
                for edge in [b.min[k], b.max[k]] {
                    let mut spans = vec![];
                    for &j in &neighbors {
                        let wall = &self.objects[j];
                        if i == j || !wall.block() {
                            continue;
                        }
                        let c = wall.bounds;
                        if c.min[k] > edge + EPS
                            || c.max[k] < edge - EPS
                            || c.min[t] >= b.max[t]
                            || c.max[t] <= b.min[t]
                        {
                            continue;
                        }
                        let tall = c.max[2] > b.max[2] + 18. && c.min[2] <= b.max[2] + EPS;
                        if !tall && (c.max[2] - b.max[2]).abs() > EPS {
                            continue;
                        }
                        // What the wall really covers on the edge line just above the slab,
                        // not its bounding box: a turned wall may touch it with a corner only.
                        let mut clip = b;
                        clip.min[k] = edge - EPS;
                        clip.max[k] = edge + EPS;
                        clip.min[2] = b.max[2] - EPS;
                        clip.max[2] = b.max[2] + 18.;
                        let Some((lo, hi)) = wall
                            .parts
                            .iter()
                            .filter_map(|s| clipped_range(s, clip, t))
                            .reduce(|x, y| (x.0.min(y.0), x.1.max(y.1)))
                        else {
                            continue;
                        };
                        walls += usize::from(tall);
                        spans.push((lo, hi, wall.id));
                    }
                    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
                    sides.push((k, t, edge, spans));
                }
            }
            if walls < 2 {
                continue;
            }
            for (k, t, edge, mut spans) in sides {
                let mut end = b.min[t];
                let mut prev = a.id;
                spans.push((b.max[t], b.max[t], a.id));
                for (start, stop, id) in spans {
                    let width = start - end;
                    let mut at = b.hi();
                    at[t] = (start + end) * 0.5;
                    at[k] = edge;
                    if width > gap && r.area.unwrap().contains(at) {
                        out.push(json!({"kind":"open_edge","ids":[a.id,prev,id],"at":xyz(at),"gap":round(width),"fill_axis":t,"fill_length":round(width)}));
                    }
                    if stop > end {
                        end = stop;
                        prev = id
                    }
                }
            }
        }
        Ok(out)
    }
    fn stretched(&self, ids: &[usize], r: &Request) -> Vec<Value> {
        let mut rows = vec![];
        for &i in ids {
            let o = &self.objects[i];
            let mut worst = std::collections::BTreeMap::new();
            for f in &o.faces {
                if o.kind == "ground" && r.area.is_some_and(|b| !b.contains(f.at)) {
                    continue;
                }
                let tangent = |d: V| d - f.normal * d.dot(f.normal);
                let u = tangent(f.u);
                let w = tangent(f.v);
                let x = u.length().max(1e-8);
                let y = w.length().max(1e-8);
                let cosine = (u.dot(w) / (x * y)).abs().min(1.);
                let skew = cosine.asin().to_degrees();
                // Row lengths miss a stretch turned against the UV axes.
                let (most, least) = principal_density(f.u.to_array(), f.v.to_array(), f.normal.to_array());
                let ratio = most / least;
                let score = ratio.max(most / 4.).max(4. / least);
                if score < r.threshold.unwrap_or(2.) {
                    continue;
                }
                if worst
                    .get(&f.side)
                    .is_none_or(|(s, _): &(f64, Value)| *s < score)
                {
                    worst.insert(f.side,(score,json!({"id":o.id,"side":f.side,"material":f.mat,"at":xyz(f.at),
                        "texels":[round(x),round(y)],"density":[round(most),round(least)],"ratio":round(ratio),"skew_deg":round(skew),"scale":[round(x*f.scales[0]*0.25),round(y*f.scales[1]*0.25)],
                        "slope_deg":round(f.normal.z.abs().min(1.).acos().to_degrees())})));
                }
            }
            rows.extend(worst.into_values().map(|x| x.1));
        }
        rows
    }
}

impl Index {
    fn floating(&self, ids: &[usize], r: &Request) -> Result<Vec<Value>, String> {
        let gap = r.gap.unwrap_or(0.5);
        let n = self.objects.len();
        let mut children = vec![vec![]; n];
        let mut connected = vec![vec![]; n];
        let mut anchored = vec![false; n];
        let mut queue = VecDeque::new();
        let mut checks = 0;
        let terrain = self.objects.iter().any(|o| o.kind == "ground");
        let base = self
            .objects
            .iter()
            .filter(|o| o.block())
            .map(|o| o.bounds.min[2])
            .fold(0., f64::min);
        for (i, a) in self.objects.iter().enumerate() {
            if !a.solid() {
                continue;
            }
            if a.kind == "ground" || (!terrain && a.bounds.min[2] <= base + gap) {
                anchored[i] = true;
                queue.push_back(i);
            }
            if a.kind == "ground" {
                continue;
            }
            let neighbors = self.near(a.bounds.expand(gap + EPS));
            checks += neighbors.len();
            if checks > 2_000_000 {
                return Err(LIMIT.into());
            }
            for j in neighbors {
                let b = &self.objects[j];
                if !b.solid() || j == i || (j < i && b.kind != "ground") {
                    continue;
                }
                if separation(a, b, gap).is_none() {
                    continue;
                }
                let below = |a: &Object, b: &Object| a.bounds.max[2] <= b.bounds.min[2] + gap + EPS;
                let side = a.block() && b.block() && !below(a, b) && !below(b, a);
                if b.kind == "ground" {
                    // Ground holds only what lies on it, not what touches an overhang or a cliff.
                    if rests(a, b, gap) == 1 {
                        children[j].push(i)
                    }
                } else {
                    if below(b, a) || side || (b.bounds.mid().z < a.bounds.mid().z && !below(a, b))
                    {
                        children[j].push(i)
                    }
                    if below(a, b) || side || (a.bounds.mid().z < b.bounds.mid().z && !below(b, a))
                    {
                        children[i].push(j)
                    }
                }
                connected[i].push(j);
                connected[j].push(i);
            }
        }
        while let Some(i) = queue.pop_front() {
            for &j in &children[i] {
                if !anchored[j] {
                    anchored[j] = true;
                    queue.push_back(j)
                }
            }
        }
        let mut group = vec![None; n];
        let mut out = vec![];
        for &i in ids {
            let a = &self.objects[i];
            if anchored[i] || !a.solid() {
                continue;
            }
            if group[i].is_none() {
                let mut members = vec![i];
                group[i] = Some(i);
                queue.push_back(i);
                while let Some(k) = queue.pop_front() {
                    for &j in &connected[k] {
                        if !anchored[j] && group[j].is_none() {
                            group[j] = Some(i);
                            members.push(j);
                            queue.push_back(j)
                        }
                    }
                }
                let key = members.iter().map(|&j| self.objects[j].id).min().unwrap();
                for j in members {
                    group[j] = Some(key as usize)
                }
            }
            let mut scan = a.bounds;
            scan.min[2] = -1e7;
            let mut best = None;
            for j in self.near(scan) {
                let b = &self.objects[j];
                if !b.solid() || group[j] == group[i] {
                    continue;
                }
                for (_, z, _) in b.columns(a.bounds.mid(), a.bounds.size() * 0.5) {
                    if z <= a.bounds.min[2] + EPS && best.is_none_or(|(h, _)| z > h) {
                        best = Some((z, b.id))
                    }
                }
            }
            out.push(json!({"id":a.id,"group":group[i],"kind":a.kind,"at":xyz(a.bounds.mid()),"below":best.map(|x|x.1),"height":best.map(|x|round(a.bounds.min[2]-x.0))}));
        }
        Ok(out)
    }
    fn grid(&self, r: &Request) -> ActionResult {
        let b = r.area.unwrap();
        let cell = r.cell();
        let dims = b.dimensions(cell, r.layers)?;
        let [nx, ny, nz] = dims;
        let mut rows = vec![];
        let total = nx * ny * nz;
        for i in (r.offset..total).take(r.limit.unwrap_or(100)) {
            let loc = [i % nx, (i / nx) % ny, i / (nx * ny)];
            let lo = b.lo() + v(loc.map(|n| n as f64)) * cell;
            let mut hi = (lo + V::splat(cell)).min(b.hi());
            if !r.layers {
                hi.z = b.max[2]
            }
            let area = Bounds::new(lo, hi);
            let mut kinds = vec![];
            let mut top: Option<f64> = None;
            for j in self.near(area) {
                let o = &self.objects[j];
                let half = (area.size() * 0.5 - V::splat(EPS)).max(V::ZERO);
                let mut record = |z: f64| {
                    if !kinds.contains(&o.kind) {
                        kinds.push(o.kind)
                    }
                    top = Some(top.unwrap_or(f64::MIN).max(z.min(hi.z)));
                };
                // A point on a shared border goes to the cell that starts there; the box's far side stays in.
                let p = o.bounds.mid();
                if o.parts.is_empty()
                    && (0..3).all(|k| p[k] >= lo[k] && (p[k] < hi[k] || hi[k] >= b.max[k]))
                {
                    record(p.z)
                }
                for (bottom, z, _) in o.columns(area.mid(), half) {
                    if bottom < hi.z && z >= lo.z && (z > lo.z || bottom == z) {
                        record(z)
                    }
                }
            }
            if kinds.is_empty() {
                kinds.push("empty")
            }
            rows.push(json!({"cell":loc,"kinds":kinds,"top":top.map(round)}))
        }
        let (items, _, _) = scene::page(rows, 0, 500, 44000);
        let next = r.offset + items.len();
        Ok(
            json!({"origin":b.min,"cell":cell,"dimensions":dims,"total":total,"items":items,"next_offset":(next<total).then_some(next)}),
        )
    }
}

const HALF: f64 = 16.;
const STEP: f64 = 18.;
const JUMP: f64 = 56.;
const CROUCH: f64 = 36.;
const STAND: f64 = 72.;
const WALKABLE: f64 = 0.7071;
// Half-Life 2 movement: the jump itself lifts the feet 21 units, tucking the legs in the air
// gives the rest of the 56. Running speed is the Garry's Mod default without sprint.
const GRAVITY: f64 = 600.;
const LIFT: f64 = 21.;
const RUN: f64 = 200.;
// Spacing of the hull positions checked between two places, Source units.
const SAMPLE: f64 = 4.;

/// Longest running jump, between feet, that lands `rise` higher.
fn reach(rise: f64) -> f64 {
    let up = (2. * GRAVITY * LIFT).sqrt();
    // with the legs tucked the body lands that much lower than the ledge
    let body = (rise - (JUMP - LIFT)).max(0.);
    if body > LIFT + EPS {
        return 0.;
    }
    let fall = (up * up - 2. * GRAVITY * body.min(LIFT)).max(0.).sqrt();
    RUN * (up + fall) / GRAVITY
}

/// Height of the body over the take-off, `s` of the way along a jump that lands `rise` higher:
/// the jump's fixed lift, falling back to where the tucked legs reach the ledge.
fn arc(rise: f64, s: f64) -> f64 {
    let up = (2. * GRAVITY * LIFT).sqrt();
    let body = (rise - (JUMP - LIFT)).clamp(0., LIFT);
    let land = (up + (up * up - 2. * GRAVITY * body).max(0.).sqrt()) / GRAVITY;
    let t = land * s.clamp(0., 1.);
    (up * t - 0.5 * GRAVITY * t * t).max(0.)
}

/// Solid in the column under a player's 32×32 footprint: bottom, top, steepness of the top
/// (normal z) and the object at the top.
type Layer = (f64, f64, f64, u64);

/// Floor and roof within a step of height `z` where a crouching player fits.
fn stand(layers: &[Layer], z: f64) -> Option<(f64, f64)> {
    layers
        .iter()
        .enumerate()
        .filter_map(|(k, l)| {
            let roof = layers.get(k + 1).map_or(f64::INFINITY, |n| n.0);
            ((l.1 - z).abs() <= STEP + EPS && l.2 >= WALKABLE && roof - l.1 >= CROUCH - EPS)
                .then_some((l.1, roof))
        })
        .min_by(|a, b| (a.0 - z).abs().total_cmp(&(b.0 - z).abs()))
}

struct Node {
    at: V,
    roof: f64,
    /// Neighbour and whether getting there takes a jump.
    edges: Vec<(usize, bool)>,
    zone: usize,
    water: f64,
}
struct Walk {
    nodes: Vec<Node>,
    columns: Vec<Vec<usize>>,
    dims: [usize; 2],
    problems: Vec<Value>,
    zones: Vec<usize>,
    origin: V,
    cell: f64,
    jump: bool,
}

impl Index {
    /// Layers met by the footprint at `p` between heights `lo` and `hi`, and the lowest
    /// walkable top among the pieces before merging.
    fn layers(
        &self,
        p: V,
        lo: f64,
        hi: f64,
        checks: &mut usize,
    ) -> Result<(Vec<Layer>, Option<f64>), String> {
        let half = V::new(HALF - EPS * 2., HALF - EPS * 2., 0.);
        let scan = Bounds::new((p - half).with_z(lo), (p + half).with_z(hi));
        let mut spans = vec![];
        let mut floor: Option<f64> = None;
        for j in self.near(scan) {
            let obj = &self.objects[j];
            if !obj.collide {
                continue;
            }
            *checks += obj.parts.len();
            if *checks > 30_000_000 {
                return Err(LIMIT.into());
            }
            for (a, b, slope) in obj.columns(p, half) {
                if b < lo || a > hi {
                    continue;
                }
                if slope >= WALKABLE && floor.is_none_or(|z| b < z) {
                    floor = Some(b)
                }
                spans.push((a, b, slope, obj.id));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<Layer> = vec![];
        for s in spans {
            if let Some(last) = merged.last_mut()
                && s.0 <= last.1 + EPS
            {
                if s.1 > last.1 {
                    *last = (last.0, s.1, s.2, s.3)
                }
            } else {
                merged.push(s)
            }
        }
        Ok((merged, floor))
    }
    /// Walking from `a` to `b` on the ground: every hull position on the way has a floor
    /// within a step of the previous one and room to crouch, and the walk ends on `b`'s floor.
    fn walks(&self, a: V, b: V, checks: &mut usize) -> Result<bool, String> {
        let n = ((b - a).with_z(0.).length() / SAMPLE).ceil().max(1.) as usize;
        let lo = a.z.min(b.z) - STEP - 1.;
        let hi = a.z.max(b.z) + STEP + CROUCH + 1.;
        let mut z = a.z;
        for i in 1..=n {
            let q = a.lerp(b, i as f64 / n as f64);
            let (layers, _) = self.layers(q, lo, hi, checks)?;
            let Some((floor, _)) = stand(&layers, z) else {
                return Ok(false);
            };
            z = floor;
        }
        Ok((z - b.z).abs() <= EPS)
    }
    /// A running jump between `low` (with its roof) and the higher `high`: within a crouch
    /// jump's height and arc, with room for the hull all along the arc.
    fn leaps(&self, low: V, roof: f64, high: V, checks: &mut usize) -> Result<bool, String> {
        let rise = high.z - low.z;
        let d = (high - low).with_z(0.).length();
        if rise > JUMP + EPS || d > reach(rise) + EPS || roof < high.z + CROUCH - EPS {
            return Ok(false);
        }
        let n = (d / SAMPLE).ceil().max(1.) as usize;
        for i in 0..=n {
            let s = i as f64 / n as f64;
            let q = low.lerp(high, s);
            // the head follows the jump's arc; the legs tuck up to a crouch where the way rises
            let top = low.z + STAND + arc(rise, s);
            let bottom = high.z.min(top - CROUCH);
            let (layers, _) = self.layers(q, bottom + EPS, top - EPS, checks)?;
            if !layers.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// How a player gets between two places: `Some(false)` walking, `Some(true)` jumping.
    fn link(&self, a: (V, f64), b: (V, f64), checks: &mut usize) -> Result<Option<bool>, String> {
        if (a.0.z - b.0.z).abs() > JUMP + EPS {
            return Ok(None);
        }
        if self.walks(a.0, b.0, checks)? {
            return Ok(Some(false));
        }
        let (low, high) = if a.0.z <= b.0.z { (a, b) } else { (b, a) };
        Ok(self.leaps(low.0, low.1, high.0, checks)?.then_some(true))
    }
    /// Depth of water over feet standing at `p`.
    fn water(&self, p: V) -> f64 {
        let mut depth = 0f64;
        for j in self.near(Bounds::new(p, p)) {
            let o = &self.objects[j];
            if o.kind != "water" {
                continue;
            }
            for (lo, hi, _) in o.columns(p, V::ZERO) {
                if lo <= p.z + EPS && p.z < hi {
                    depth = depth.max(hi - p.z)
                }
            }
        }
        depth
    }
    fn walk(&self, r: &Request) -> Result<Walk, String> {
        let area = r.area.unwrap();
        let cell = r.cell();
        let [nx, ny, _] = area.dimensions(cell, false)?;
        let mut map = Walk {
            nodes: vec![],
            columns: vec![vec![]; nx * ny],
            dims: [nx, ny],
            problems: vec![],
            zones: vec![],
            origin: area.lo(),
            cell,
            jump: r.jump,
        };
        let mut checks = 0;
        let (zlo, zhi) = (area.min[2] - EPS, area.max[2] + STAND);
        type Probe = (Vec<(V, f64)>, Vec<Value>, Option<f64>, Option<u64>);
        let probe = |q: V, checks: &mut usize| -> Result<Probe, String> {
            let (layers, floor) = self.layers(q, zlo, zhi, checks)?;
            let mut spots = vec![];
            let mut problems = vec![];
            for (k, &(_, z, slope, id)) in layers.iter().enumerate() {
                if z > area.max[2] + EPS {
                    continue;
                }
                let roof = layers.get(k + 1).map_or(f64::INFINITY, |s| s.0);
                if slope < WALKABLE || roof - z < CROUCH - EPS {
                    problems.push(json!({"kind":if slope<WALKABLE{"steep"}else{"low_ceiling"},"at":xyz(q.with_z(z)),"id":id}));
                    continue;
                }
                spots.push((q.with_z(z), roof));
            }
            let floor = floor.filter(|z| *z <= area.max[2] + EPS);
            Ok((spots, problems, floor, layers.first().map(|x| x.3)))
        };
        for i in 0..nx * ny {
            let start = area.lo() + V::new((i % nx) as f64, (i / nx) as f64, 0.) * cell;
            let end = (start + V::splat(cell)).min(area.hi());
            let p = (start + end) * 0.5;
            let (mut spots, mut problems, floor, first) = probe(p, &mut checks)?;
            if spots.is_empty() && floor.is_some() {
                // A passage off the grid's centres, like a corridor exactly 32 wide: try the
                // positions where the hull just clears a nearby obstacle's side.
                let around = Bounds::new(
                    (start - V::splat(HALF)).with_z(zlo),
                    (end + V::splat(HALF)).with_z(zhi),
                );
                let mut tries = vec![];
                for j in self.near(around) {
                    let o = &self.objects[j];
                    if !o.collide {
                        continue;
                    }
                    for k in 0..2 {
                        for w in [o.bounds.min[k] - HALF, o.bounds.max[k] + HALF] {
                            if w >= start[k] && w <= end[k] && (w - p[k]).abs() > EPS {
                                let mut q = p;
                                q[k] = w;
                                tries.push(q)
                            }
                        }
                    }
                }
                tries.sort_by(|a, b| a.distance(p).total_cmp(&b.distance(p)));
                tries.dedup_by(|a, b| a.distance(*b) < EPS);
                for q in tries.into_iter().take(16) {
                    let found = probe(q, &mut checks)?.0;
                    if !found.is_empty() {
                        spots = found;
                        problems.clear();
                        break;
                    }
                }
            }
            map.problems.extend(problems);
            for &(at, roof) in &spots {
                if map.nodes.len() >= MAX_CELLS {
                    return Err(LIMIT.into());
                }
                map.columns[i].push(map.nodes.len());
                map.nodes.push(Node {
                    at,
                    roof,
                    edges: vec![],
                    zone: usize::MAX,
                    water: self.water(at),
                });
            }
            if let Some(z) = floor
                && !spots.iter().any(|(at, _)| at.z <= z + JUMP + EPS)
            {
                map.problems
                    .push(json!({"kind":"blocked","at":xyz(p.with_z(z)),"id":first}));
            }
            if map.problems.len() > MAX_ROWS {
                return Err(LIMIT.into());
            }
        }
        let place = |map: &Walk, k: usize| (map.nodes[k].at, map.nodes[k].roof);
        for i in 0..nx * ny {
            for j in [(i % nx > 0).then(|| i - 1), (i >= nx).then(|| i - nx)]
                .into_iter()
                .flatten()
            {
                for ai in 0..map.columns[i].len() {
                    for bi in 0..map.columns[j].len() {
                        let (a, b) = (map.columns[i][ai], map.columns[j][bi]);
                        let Some(jump) = self.link(place(&map, a), place(&map, b), &mut checks)?
                        else {
                            continue;
                        };
                        let (x, y) = (map.nodes[a].at, map.nodes[b].at);
                        if jump {
                            map.problems.push(json!({"kind":"jump","at":xyz((x+y)*0.5),"rise":round((x.z-y.z).abs())}));
                            if !r.jump {
                                continue;
                            }
                        }
                        map.nodes[a].edges.push((b, jump));
                        map.nodes[b].edges.push((a, jump));
                    }
                }
            }
        }
        if r.jump {
            // Across a gap wider than one cell: from a ledge with no walk onward, to the
            // nearest place along the row or column a running jump reaches.
            let far = (reach(0.) / cell).floor() as usize + 1;
            for i in 0..nx * ny {
                let (cx, cy) = (i % nx, i / nx);
                for (dx, dy) in [(1, 0), (0, 1)] {
                    let next = |d: usize| {
                        let (x, y) = (cx + dx * d, cy + dy * d);
                        (x < nx && y < ny).then_some(x + y * nx)
                    };
                    let Some(first) = next(1) else { continue };
                    for ai in 0..map.columns[i].len() {
                        let a = map.columns[i][ai];
                        if map.columns[first]
                            .iter()
                            .any(|b| map.nodes[a].edges.iter().any(|e| e.0 == *b && !e.1))
                        {
                            continue;
                        }
                        'out: for d in 2..=far {
                            let Some(j) = next(d) else { break };
                            for bi in 0..map.columns[j].len() {
                                let b = map.columns[j][bi];
                                if map.nodes[a].edges.iter().any(|e| e.0 == b) {
                                    continue;
                                }
                                let (x, y) = (place(&map, a), place(&map, b));
                                if (x.0.z - y.0.z).abs() > JUMP + EPS {
                                    continue;
                                }
                                let (low, high) = if x.0.z <= y.0.z { (x, y) } else { (y, x) };
                                if self.leaps(low.0, low.1, high.0, &mut checks)? {
                                    map.problems.push(json!({"kind":"jump","at":xyz((x.0+y.0)*0.5),"rise":round((x.0.z-y.0.z).abs()),"length":round((x.0-y.0).with_z(0.).length())}));
                                    map.nodes[a].edges.push((b, true));
                                    map.nodes[b].edges.push((a, true));
                                    break 'out;
                                }
                            }
                        }
                    }
                }
            }
        }
        if map.nodes.len() + map.problems.len() > MAX_ROWS {
            return Err(LIMIT.into());
        }
        for i in 0..map.nodes.len() {
            if map.nodes[i].zone != usize::MAX {
                continue;
            }
            let group = map.zones.len();
            let mut count = 0;
            let mut q = vec![i];
            map.nodes[i].zone = group;
            while let Some(k) = q.pop() {
                count += 1;
                for (j, _) in map.nodes[k].edges.clone() {
                    if map.nodes[j].zone == usize::MAX {
                        map.nodes[j].zone = group;
                        q.push(j)
                    }
                }
            }
            map.zones.push(count);
        }
        Ok(map)
    }
}

/// A given spot: where the player stands there, the roof, and the grid places reached from it.
type Spot = (V, f64, Vec<(usize, bool)>);

impl Walk {
    fn cell_of(&self, p: V) -> (usize, usize) {
        let [nx, ny] = self.dims;
        let d = (p - self.origin) / self.cell;
        (
            (d.x.max(0.) as usize).min(nx - 1),
            (d.y.max(0.) as usize).min(ny - 1),
        )
    }
    /// The player placed exactly at `p`: a floor within a step of its height with room for the
    /// hull right there, not just in the middle of the cell.
    fn endpoint(&self, index: &Index, p: V, checks: &mut usize) -> Result<Option<Spot>, String> {
        let (layers, _) = index.layers(p, p.z - STEP - 1., p.z + STEP + CROUCH + 1., checks)?;
        let Some((z, roof)) = stand(&layers, p.z) else {
            return Ok(None);
        };
        let at = p.with_z(z);
        let [nx, ny] = self.dims;
        let (cx, cy) = self.cell_of(p);
        let mut links = vec![];
        for y in cy.saturating_sub(1)..=(cy + 1).min(ny - 1) {
            for x in cx.saturating_sub(1)..=(cx + 1).min(nx - 1) {
                for &k in &self.columns[x + y * nx] {
                    let n = &self.nodes[k];
                    if let Some(jump) = index.link((at, roof), (n.at, n.roof), checks)?
                        && (self.jump || !jump)
                    {
                        links.push((k, jump))
                    }
                }
            }
        }
        Ok(Some((at, roof, links)))
    }
    fn path(&self, index: &Index, r: &Request) -> Result<Value, String> {
        use std::cmp::Reverse;
        let mut checks = 0;
        let from = v(r.from.unwrap());
        let to = v(r.to.unwrap());
        let Some((start, start_roof, first)) = self.endpoint(index, from, &mut checks)? else {
            return Ok(
                json!({"reachable":false,"reason":"start blocked or no floor","at":xyz(from)}),
            );
        };
        let Some((end, end_roof, last)) = self.endpoint(index, to, &mut checks)? else {
            return Ok(
                json!({"reachable":false,"reason":"destination blocked or no floor","at":xyz(to)}),
            );
        };
        // Two extra places for the given spots; walks prefer the ground over jumps.
        let n = self.nodes.len();
        let (s, e) = (n, n + 1);
        let goal: HashMap<usize, bool> = last.iter().copied().collect();
        let direct = if start.distance(end) <= self.cell * 2. {
            index.link((start, start_roof), (end, end_roof), &mut checks)?
        } else {
            None
        }
        .filter(|&jump| self.jump || !jump);
        let pos = |k: usize| {
            if k == s {
                start
            } else if k == e {
                end
            } else {
                self.nodes[k].at
            }
        };
        let mut cost = vec![f64::INFINITY; n + 2];
        let mut prev = vec![(usize::MAX, false); n + 2];
        let mut heap = std::collections::BinaryHeap::from([Reverse((0u64, s))]);
        cost[s] = 0.;
        while let Some(Reverse((c, k))) = heap.pop() {
            let c = f64::from_bits(c);
            if c > cost[k] {
                continue;
            }
            if k == e {
                break;
            }
            let mut next = if k == s {
                let mut list = first.clone();
                list.extend(direct.map(|jump| (e, jump)));
                list
            } else {
                self.nodes[k].edges.clone()
            };
            if let Some(&jump) = goal.get(&k) {
                next.push((e, jump))
            }
            for (j, jump) in next {
                let total = c + pos(k).distance(pos(j)) + if jump { self.cell * 2. } else { 0. };
                if total < cost[j] {
                    cost[j] = total;
                    prev[j] = (k, jump);
                    heap.push(Reverse((total.to_bits(), j)))
                }
            }
        }
        if !cost[e].is_finite() {
            let p = (0..n)
                .filter(|&k| cost[k].is_finite())
                .map(|k| self.nodes[k].at)
                .chain([start])
                .min_by(|a, b| a.distance(to).total_cmp(&b.distance(to)))
                .unwrap();
            let next = p + (to - p).with_z(0.).normalize_or_zero() * self.cell;
            let barrier = self
                .problems
                .iter()
                .filter_map(|row| {
                    let at: V3 = serde_json::from_value(row["at"].clone()).ok()?;
                    let d = v(at).distance(next);
                    (d <= self.cell + JUMP * 0.5).then_some((d, row))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let mut out = match barrier {
                Some((_, row)) => {
                    json!({"reachable":false,"reason":row["kind"],"at":row["at"],"obstacle":row,"last_free":xyz(p)})
                }
                None => {
                    json!({"reachable":false,"reason":"no connected floor","at":xyz(next),"last_free":xyz(p)})
                }
            };
            self.mark_approx(index, r, &mut out);
            return Ok(out);
        }
        let mut rows = vec![];
        let mut wet = 0;
        let mut k = e;
        loop {
            let (at, roof, water) = if k == s {
                (start, start_roof, index.water(start))
            } else if k == e {
                (end, end_roof, index.water(end))
            } else {
                let node = &self.nodes[k];
                (node.at, node.roof, node.water)
            };
            let mut row = json!({"at":xyz(at),"crouch":roof-at.z<STAND,"jump":k != s && prev[k].1});
            if water > EPS {
                wet += 1;
                row["water"] = json!(round(water));
            }
            rows.push(row);
            if k == s {
                break;
            }
            k = prev[k].0
        }
        rows.reverse();
        let mut meta = json!({"reachable":true,"cell":self.cell,"in_water":wet});
        self.mark_approx(index, r, &mut meta);
        Ok(r.page(meta, rows))
    }
    /// Models in the area that collide but have no collision shape: they were walked against as their
    /// drawn box, so the answer near them is approximate.
    fn mark_approx(&self, index: &Index, r: &Request, out: &mut Value) {
        let Some(area) = r.area else { return };
        let ids: Vec<u64> = index
            .near(area)
            .into_iter()
            .filter(|&j| index.objects[j].approx)
            .map(|j| index.objects[j].id)
            .take(64)
            .collect();
        if !ids.is_empty() {
            out["approx"] = json!({"models": ids, "note": "these models have no .phy collision shape; they were taken as their drawn box"});
        }
    }
    fn report(&self, index: &Index, r: &Request) -> Result<Value, String> {
        let main = if let Some(p) = r.from {
            let mut checks = 0;
            self.endpoint(index, v(p), &mut checks)?
                .and_then(|(_, _, links)| links.first().map(|l| self.nodes[l.0].zone))
        } else {
            self.zones
                .iter()
                .enumerate()
                .max_by_key(|(_, n)| **n)
                .map(|x| x.0)
        };
        let mut rows = vec![];
        let mut seen = vec![false; self.zones.len()];
        let mut narrow = 0;
        let mut dead = 0;
        let mut crouch = 0;
        let mut wet = 0;
        for n in &self.nodes {
            let z = n.zone;
            if !seen[z] {
                seen[z] = true;
                rows.push(json!({"kind":"zone","zone":z,"cells":self.zones[z],"at":xyz(n.at),"island":Some(z)!=main}));
            }
            if n.water > EPS {
                wet += 1;
            }
            let count = n.edges.len();
            let kind = if count <= 1 {
                dead += 1;
                "dead_end"
            } else if count == 2
                && (self.nodes[n.edges[0].0].at + self.nodes[n.edges[1].0].at - 2. * n.at)
                    .with_z(0.)
                    .length()
                    < EPS
            {
                narrow += 1;
                "narrow"
            } else if n.roof - n.at.z < STAND {
                crouch += 1;
                "crouch"
            } else {
                continue;
            };
            rows.push(json!({"kind":kind,"zone":z,"at":xyz(n.at)}));
        }
        let stats = json!({"cell":self.cell,"walkable":self.nodes.len(),"zones":self.zones.len(),"islands":self.zones.len()-usize::from(main.is_some()),
            "main":main,"narrow":narrow,"dead_ends":dead,"crouch":crouch,"in_water":wet,"obstacles":self.problems.len()});
        rows.extend(self.problems.iter().cloned());
        Ok(r.page(stats, rows))
    }
}

fn top(counts: HashMap<String, usize>) -> Vec<(String, usize)> {
    let mut counts: Vec<_> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    counts.truncate(12);
    counts
}
impl Index {
    fn run(&self, cmd: &str, r: &Request) -> ActionResult {
        match cmd {
            "nearby" => return self.nearby(r),
            "region_grid" => return self.grid(r),
            "walk_map" => return self.walk(r)?.report(self, r),
            "walk_path" => return self.walk(r)?.path(self, r),
            _ => {}
        }
        let ids = r
            .area
            .map_or_else(|| (0..self.objects.len()).collect(), |b| self.near(b));
        let rows = match cmd {
            // A box lying inside a seam touches neither side of it.
            "find_gaps" => match r.area {
                Some(b) => self.gaps(&self.near(b.expand(r.gap.unwrap_or(2.) + EPS)), r)?,
                None => self.gaps(&ids, r)?,
            },
            "find_stretched" => self.stretched(&ids, r),
            "find_floating" => self.floating(&ids, r)?,
            "describe_area" => {
                let mut classes = HashMap::new();
                let mut materials = HashMap::new();
                let mut lights = 0;
                let mut kinds = HashMap::new();
                for &i in &ids {
                    let o = &self.objects[i];
                    *classes.entry(o.class.clone()).or_default() += 1;
                    *kinds.entry(o.kind).or_insert(0usize) += 1;
                    if scene::is_light(&o.class) {
                        lights += 1
                    }
                    let mut last = None;
                    for f in &o.faces {
                        if last != Some(f.side) {
                            *materials.entry(f.mat.clone()).or_default() += 1;
                        }
                        last = Some(f.side)
                    }
                }
                let walk = self.walk(r)?;
                let stats = walk.report(self, r)?;
                let mut floors = HashMap::new();
                let mut roof = 0;
                for n in &walk.nodes {
                    *floors.entry(n.at.z.round().to_string()).or_default() += 1;
                    if n.roof.is_finite() {
                        roof += 1
                    }
                }
                let place = if walk.nodes.is_empty() {
                    "no walkable floor"
                } else if roof == 0 {
                    "open"
                } else if roof == walk.nodes.len() {
                    "covered"
                } else {
                    "partly covered"
                };
                let passages = walk
                    .problems
                    .iter()
                    .filter(|p| p["kind"] == "jump")
                    .take(8)
                    .collect::<Vec<_>>();
                let summary = format!(
                    "{} objects, {} lights, {} walkable zones, {}.",
                    ids.len(),
                    lights,
                    walk.zones.len(),
                    place
                );
                return Ok(
                    json!({"summary":summary,"size":xyz(r.area.unwrap().size()),"objects":ids.len(),"kinds":kinds,"classes":top(classes),
                    "materials":top(materials),"lights":lights,"floor_levels":top(floors),"space":place,"zones":walk.zones.len(),"jump_passages":passages,
                    "issues":{"gaps":self.gaps(&ids,r)?.len(),"stretched":self.stretched(&ids,r).len(),"floating":self.floating(&ids,r)?.len(),
                    "obstacles":stats["obstacles"],"islands":stats["islands"],"dead_ends":stats["dead_ends"],"narrow":stats["narrow"]}}),
                );
            }
            _ => return Err("unknown spatial command".into()),
        };
        if rows.len() > MAX_ROWS {
            return Err(LIMIT.into());
        }
        Ok(r.page(json!({}), rows))
    }
}

pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let point = json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3});
    let props = json!({
        "box":{"type":"object","required":["min","max"],"additionalProperties":false,"properties":{"min":point,"max":point},"description":"Source bounds min/max [x east, y north, z up]."},
        "cell":{"type":"number","minimum":4,"default":16,"description":"Source units, max 32 for walking, 4096 for grid. Max 65536 cells."},
        "jump":{"type":"boolean","default":false,"description":"Allow jumps: rises over 18 up to 56 and gaps a running jump clears."},
        "layers":{"type":"boolean","default":false,"description":"Split Z into layers of cell height."},
        "gap":{"type":"number","minimum":0,"maximum":64},
        "threshold":{"type":"number","minimum":1.01,"maximum":100,"default":2},
        "from":point,"to":point,"object_id":{"type":"integer"},"point":point,"radius":{"type":"number","minimum":0,"maximum":8192},
        "offset":{"type":"integer","minimum":0,"maximum":100000},"limit":{"type":"integer","minimum":1,"maximum":500,"default":100}
    });
    let schema = |fields: &str, required: &[&str]| {
        let mut properties = json!({});
        for key in fields.split_whitespace() {
            properties[key] = props[key].clone();
        }
        json!({"type":"object","additionalProperties":false,"properties":properties,"required":required})
    };
    vec![
        (
            "find_gaps",
            "Block seams up to gap (default 2 Source units) and possible open slab edges in box. items: ids, at, gap, move_first or fill_axis/length. Page with next_offset; retry busy after retry_ms.",
            schema("box gap offset limit", &[]),
        ),
        (
            "find_stretched",
            "Worst texture distortion per side in box including slopes. threshold is factor vs 4 texels/unit or stretch between the surface's main directions. items: id, side, texels U/V, density (texels/unit along main directions, high/low), ratio, skew_deg, suggested scale. Retry busy after retry_ms.",
            schema("box threshold offset limit", &[]),
        ),
        (
            "walk_map",
            "Source player grid 32 wide, 72 high, crouch 36, step 18, slope 45 degrees, jump up to 56 high along a running arc. Collision as in game: clips and nodraw block, npcclip, non-solid props and func_illusionary do not; water is walkable and counted in in_water. Zones, islands relative to from or largest zone, narrow cells, dead ends, obstacles at feet positions. Retry busy after retry_ms.",
            schema("box cell jump from offset limit", &["box"]),
        ),
        (
            "walk_path",
            "Route for the player hull between feet from/to in Source units, checked along the way. Default box extends 256 around endpoints. Returns reachable and items with at/crouch/jump/water depth or reason and obstruction at. Retry busy after retry_ms.",
            schema("box cell jump from to offset limit", &["from", "to"]),
        ),
        (
            "find_floating",
            "Unsupported blocks and props in box, contact tolerance gap (default 0.5). items: id, group, at, height in Source units, below id or null. Retry busy after retry_ms.",
            schema("box gap offset limit", &[]),
        ),
        (
            "nearby",
            "Neighbors within radius of object_id or point [x,y,z]. items by surface distance in Source units: id, direction, contact, relation of query to neighbor. Retry busy after retry_ms.",
            schema("object_id point radius offset limit", &["radius"]),
        ),
        (
            "describe_area",
            "Summary of box: size in Source units, floor levels by grid cells, cover, zones, jump passages, object classes, materials, lights and issue counts. Retry busy after retry_ms.",
            schema("box cell", &["box"]),
        ),
        (
            "region_grid",
            "Box occupancy by cell in Source units from min, X fastest. items: cell [i,j,k], kinds empty/block/clip/ground/thing/water, top clipped to layer or null. Page with next_offset. Retry busy after retry_ms.",
            schema("box cell layers offset limit", &["box", "cell"]),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area() -> Request {
        Request {
            area: Some(Bounds {
                min: [0., 0., 0.],
                max: [128., 64., 80.],
            }),
            ..Default::default()
        }
    }
    fn add(s: &mut Index, id: u64, a: V3, b: V3) {
        s.insert(Object::make(
            id,
            "block",
            vec![Part::new(Body::from_box(a, b), None)],
            V::ZERO,
        ))
    }
    fn room() -> Index {
        let mut s = Index::default();
        add(&mut s, 1, [0., 0., -8.], [128., 64., 0.]);
        s
    }
    fn query(s: &Index, name: &str, mut r: Request) -> Value {
        r.validate(name).unwrap();
        s.run(name, &r).unwrap()
    }
    #[test]
    fn one_unit_seam() {
        let mut s = Index::default();
        add(&mut s, 1, [0., 0., 0.], [60., 8., 80.]);
        add(&mut s, 2, [61., 0., 0.], [128., 8., 80.]);
        let result = query(&s, "find_gaps", area());
        assert_eq!(result["items"][0]["gap"], 1.);
        assert_eq!(result["items"][0]["move_first"], json!([1., 0., 0.]));
    }
    #[test]
    fn missing_wall() {
        let mut s = room();
        add(&mut s, 2, [0., 0., 0.], [128., 8., 96.]);
        add(&mut s, 3, [0., 56., 0.], [128., 64., 96.]);
        let result = query(&s, "find_gaps", area());
        assert!(
            result["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["kind"] == "open_edge" && x["gap"] == 48.)
        );
    }
    #[test]
    fn eightfold_stretch() {
        let text = crate::brushedit::box_solid([0.; 3], [32.; 3], "brick", || 1)
            .replacen("] 0.25", "] 2", 1);
        let s = Index::build(Snapshot {
            blocks: vec![brush(42, text)],
            things: vec![],
            patches: vec![],
            vfs: None,
        });
        let result = query(&s, "find_stretched", area());
        assert_eq!(result["total"], 1);
        assert_eq!(result["items"][0]["ratio"], 8.);
        assert_eq!(result["items"][0]["scale"], json!([0.25, 0.25]));
    }
    #[test]
    fn steep_ground_stretches_uv_and_blocks_walk() {
        let text = crate::brushedit::box_solid([0., 0., -8.], [32., 32., 0.], "rock", || 1);
        let patch = crate::terrain::Patch {
            solid: 1,
            side: 0,
            flat: vec![[0.; 3], [32., 0., 0.], [0., 32., 0.]],
            pos: vec![[0.; 3], [32., 0., 64.], [0., 32., 0.]],
            tris: vec![[0, 1, 2]],
            ..Default::default()
        };
        let s = Index::build(Snapshot {
            blocks: vec![Brush {
                disp: true,
                ..brush(1, text)
            }],
            things: vec![],
            patches: vec![patch],
            vfs: None,
        });
        let stretch = query(&s, "find_stretched", area());
        assert_eq!(stretch["items"][0]["ratio"], 2.236);
        let map = query(&s, "walk_map", area());
        assert_eq!(map["walkable"], 0);
        assert_eq!(map["items"][0]["kind"], "steep");
    }
    #[test]
    fn low_prop_requires_crouching() {
        let mut s = room();
        let model = Part::new(Body::from_box([40., 0., 44.], [64., 64., 100.]), None);
        s.insert(Object::make(2, "thing", vec![model], V::ZERO));
        let path = query(
            &s,
            "walk_path",
            Request {
                from: Some([8., 24., 0.]),
                to: Some([120., 24., 0.]),
                ..area()
            },
        );
        assert_eq!(path["reachable"], true);
        assert!(
            path["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["crouch"] == true)
        );
    }
    #[test]
    fn nearby_surface_and_support() {
        let mut s = room();
        add(&mut s, 2, [4., 4., 0.], [16., 16., 10.]);
        let r = Request {
            object_id: Some(2),
            radius: Some(0.),
            ..Default::default()
        };
        let data = query(&s, "nearby", r);
        assert_eq!(data["items"][0]["relation"], "stands_on");
        let r = Request {
            point: Some([127., 48., 3.]),
            radius: Some(4.),
            ..Default::default()
        };
        assert_eq!(query(&s, "nearby", r)["items"][0]["distance"], 3.);
    }
    #[test]
    fn unsupported_group() {
        let mut s = room();
        add(&mut s, 2, [4., 4., 10.], [16., 16., 20.]);
        add(&mut s, 3, [16., 4., 10.], [32., 16., 20.]);
        let result = query(&s, "find_floating", area());
        assert_eq!(result["total"], 2);
        assert_eq!(result["items"][0]["below"], 1);
        assert_eq!(result["items"][1]["height"], 10.);
        assert_eq!(result["items"][1]["group"], 2);
        add(&mut s, 4, [32., 4., 0.], [44., 16., 20.]);
        assert_eq!(query(&s, "find_floating", area())["total"], 0);
    }
    #[test]
    fn corridor_too_narrow() {
        let mut s = room();
        add(&mut s, 2, [0., 0., 0.], [128., 17., 100.]);
        add(&mut s, 3, [0., 47., 0.], [128., 64., 100.]);
        let w = query(&s, "walk_map", area());
        assert_eq!(w["walkable"], 0);
        assert!(w["obstacles"].as_u64().unwrap() > 0);
    }
    #[test]
    fn step_twenty_needs_jump() {
        let mut s = room();
        add(&mut s, 2, [64., 0., 0.], [128., 64., 20.]);
        let mut r = Request {
            from: Some([24., 24., 0.]),
            to: Some([104., 24., 20.]),
            ..area()
        };
        let blocked = query(&s, "walk_path", r.clone());
        assert_eq!(blocked["reachable"], false);
        assert_eq!(blocked["reason"], "jump");
        r.jump = true;
        assert_eq!(query(&s, "walk_path", r)["reachable"], true);
    }
    #[test]
    fn grid_layers_and_pages() {
        let mut s = room();
        add(&mut s, 2, [0.; 3], [12., 12., 9.]);
        let mut r = Request {
            layers: true,
            limit: Some(1),
            ..area()
        };
        let result = query(&s, "region_grid", r.clone());
        assert_eq!(result["items"][0]["top"], 9.);
        assert_eq!(result["next_offset"], 1);
        r.offset = 1;
        assert_eq!(
            query(&s, "region_grid", r)["items"][0]["kinds"],
            json!(["empty"])
        );
    }
    #[test]
    fn area_summary() {
        let s = room();
        let data = query(&s, "describe_area", area());
        assert_eq!(data["zones"], 1);
        assert_eq!(data["space"], "open");
        assert_eq!(data["issues"]["floating"], 0);
        assert_eq!(data["objects"], 1);
    }
    fn brush(id: u64, text: String) -> Brush {
        Brush {
            id,
            text,
            water: false,
            disp: false,
            owner: None,
        }
    }
    fn cube(id: u64, lo: V3, hi: V3, material: &str) -> Brush {
        let mut side = id * 100;
        brush(
            id,
            crate::brushedit::box_solid(lo, hi, material, || {
                side += 1;
                side
            }),
        )
    }
    fn built(blocks: Vec<Brush>) -> Index {
        Index::build(Snapshot {
            blocks,
            things: vec![],
            patches: vec![],
            vfs: None,
        })
    }
    fn corridor() -> Request {
        Request {
            from: Some([8., 32., 0.]),
            to: Some([120., 32., 0.]),
            ..area()
        }
    }
    fn turned(id: u64, at: V, u: V, w: V, size: V) -> Object {
        let corners = (0..8)
            .map(|i| {
                let k = |b: usize| if i & b == 0 { 0. } else { 1. };
                (at + u * (size.x * k(1)) + w * (size.y * k(2)) + V::Z * (size.z * k(4))).to_array()
            })
            .collect();
        let body = Body::from_obb(corners, [u.to_array(), w.to_array(), [0., 0., 1.]]);
        Object::make(id, "block", vec![Part::new(body, None)], V::ZERO)
    }
    fn triangle(pts: [V3; 3]) -> Part {
        let [a, b, c] = pts.map(v);
        let normal = (b - a).cross(c - a).normalize();
        let mut body = Body::from_points(pts.to_vec(), &[normal.to_array()]);
        body.edges = vec![(b - a).to_array(), (c - b).to_array(), (a - c).to_array()];
        Part::new(body, Some(normal))
    }
    #[test]
    fn floor_gap_is_a_jump_not_a_step() {
        // Centres at x=12 and x=28 each have floor under their edge; between them the hull hangs over nothing.
        let mut s = Index::default();
        add(&mut s, 1, [-64., 0., -8.], [0., 64., 0.]);
        add(&mut s, 2, [40., 0., -8.], [160., 64., 0.]);
        let mut r = Request {
            area: Some(Bounds {
                min: [4., 0., 0.],
                max: [132., 64., 80.],
            }),
            from: Some([12., 32., 0.]),
            to: Some([100., 32., 0.]),
            ..Default::default()
        };
        assert_eq!(query(&s, "walk_path", r.clone())["reachable"], false);
        r.jump = true;
        let path = query(&s, "walk_path", r);
        assert_eq!(path["reachable"], true);
        assert!(
            path["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["jump"] == true)
        );
    }
    #[test]
    fn wide_gap_takes_a_running_jump() {
        let mut s = Index::default();
        add(&mut s, 1, [0., 0., -8.], [32., 64., 0.]);
        add(&mut s, 2, [136., 0., -8.], [256., 64., 0.]);
        let r = Request {
            area: Some(Bounds {
                min: [0., 0., 0.],
                max: [256., 64., 80.],
            }),
            from: Some([16., 32., 0.]),
            to: Some([200., 32., 0.]),
            jump: true,
            ..Default::default()
        };
        // 104 of void: the last and first places with floor are 80 apart, a running jump makes 106
        assert_eq!(query(&s, "walk_path", r.clone())["reachable"], true);
        let mut s = Index::default();
        add(&mut s, 1, [0., 0., -8.], [32., 64., 0.]);
        add(&mut s, 2, [176., 0., -8.], [256., 64., 0.]);
        assert_eq!(query(&s, "walk_path", r)["reachable"], false);
        assert!((reach(0.) - 105.83).abs() < 0.01);
        assert!((reach(JUMP) - 52.92).abs() < 0.01);
        assert_eq!(reach(JUMP + 1.), 0.);
    }
    #[test]
    fn no_jump_under_a_low_ceiling() {
        // the floor gap of floor_gap_is_a_jump_not_a_step, under a ceiling 80 up: a player stands there,
        // but the jump's arc lifts the head to 93
        let gap = |roof: f64| {
            let mut s = Index::default();
            add(&mut s, 1, [-64., 0., -8.], [0., 64., 0.]);
            add(&mut s, 2, [40., 0., -8.], [160., 64., 0.]);
            add(&mut s, 3, [-64., 0., roof], [160., 64., roof + 8.]);
            let r = Request {
                area: Some(Bounds { min: [4., 0., 0.], max: [132., 64., 70.] }),
                from: Some([12., 32., 0.]),
                to: Some([100., 32., 0.]),
                jump: true,
                ..Default::default()
            };
            query(&s, "walk_path", r)["reachable"].clone()
        };
        assert_eq!(gap(80.), false);
        assert_eq!(gap(100.), true);
        assert!((arc(0., 0.5) - LIFT).abs() < 1e-9, "a level jump peaks halfway");
        assert!(arc(0., 1.) < 1e-9 && arc(JUMP, 1.) > LIFT - 1e-9);
    }
    #[test]
    fn collision_kind_of_a_brush_by_its_document() {
        let solid = |id: u64, mat: &str| {
            let mut n = id * 10;
            crate::brushedit::box_solid([0.; 3], [64.; 3], mat, || {
                n += 1;
                if n == id * 10 + 1 { id } else { n }
            })
        };
        let vmf = format!(
            "world\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n{}{}}}\nentity\n{{\n\"id\" \"9\"\n\"classname\" \"func_illusionary\"\n{}}}\n",
            solid(2, "TOOLS/TOOLSNODRAW"),
            solid(3, "BRICK/A"),
            solid(4, "BRICK/A")
        );
        let doc = crate::doc::Doc::from_text("x.vmf".into(), vmf).unwrap();
        assert_eq!(player_kind(&doc, 2, false), Some(("block", true)), "nodraw is not drawn, still a wall");
        assert_eq!(player_kind(&doc, 3, false), Some(("block", true)));
        assert_eq!(player_kind(&doc, 4, false), Some(("block", false)), "func_illusionary is walked through");
        assert_eq!(principal_density([4., 0., 0.], [0., 4., 0.], [0., 0., 1.]), (4., 4.));
        let (a, b) = principal_density([4., 0., 0.], [0., 1., 0.], [0., 0., 1.]);
        assert!((a - 4.).abs() < 1e-9 && (b - 1.).abs() < 1e-9);
    }
    #[test]
    fn corridor_exactly_one_player_wide() {
        let mut s = room();
        add(&mut s, 2, [0., 0., 0.], [128., 16., 100.]);
        add(&mut s, 3, [0., 48., 0.], [128., 64., 100.]);
        let path = query(&s, "walk_path", corridor());
        assert_eq!(path["reachable"], true);
        assert!(
            path["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|x| x["at"][1] == 32.)
        );
    }
    #[test]
    fn endpoint_in_a_wall_is_blocked() {
        let mut s = room();
        add(&mut s, 2, [0., 0., 0.], [128., 20., 100.]);
        let r = Request {
            from: Some([60., 12., 0.]),
            to: Some([60., 50., 0.]),
            ..area()
        };
        // the cell centre at y=40 is clear, the given spot is not
        assert_eq!(
            query(&s, "walk_path", r)["reason"],
            "start blocked or no floor"
        );
    }
    #[test]
    fn collision_by_material_and_owner() {
        let wall = |material: &str| {
            let floor = cube(1, [0., 0., -8.], [128., 64., 0.], "dev/floor");
            built(vec![
                floor,
                cube(2, [60., 0., 0.], [68., 64., 100.], material),
            ])
        };
        for (material, open) in [
            ("TOOLS/TOOLSNODRAW", false),
            ("tools/toolsplayerclip", false),
            ("tools/toolsnpcclip", true),
            ("tools/toolsskip", true),
            ("dev/wall", false),
        ] {
            let got = query(&wall(material), "walk_path", corridor());
            assert_eq!(got["reachable"], open, "{material}");
        }
        let ghost = |class: &str, solidity: &str| {
            let floor = cube(1, [0., 0., -8.], [128., 64., 0.], "dev/floor");
            let w = Brush {
                owner: Some((class.into(), solidity.into())),
                ..cube(2, [60., 0., 0.], [68., 64., 100.], "dev/wall")
            };
            query(&built(vec![floor, w]), "walk_path", corridor())["reachable"].clone()
        };
        assert_eq!(ghost("func_illusionary", ""), true);
        assert_eq!(ghost("func_brush", "1"), true);
        assert_eq!(ghost("func_brush", "2"), false);
        assert_eq!(ghost("func_door", ""), false);
        let ent = |kv: &[(&str, &str)]| crate::doc::Ent {
            kv: kv
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            subs: String::new(),
        };
        let m = "models/props_c17/oildrum001.mdl";
        assert!(thing_collides(&ent(&[("classname", "prop_dynamic")]), m));
        assert!(!thing_collides(
            &ent(&[("classname", "prop_dynamic"), ("solid", "0")]),
            m
        ));
        assert!(!thing_collides(
            &ent(&[("classname", "prop_physics"), ("spawnflags", "4")]),
            m
        ));
        assert!(!thing_collides(
            &ent(&[("classname", "env_sprite")]),
            "sprites/glow01.vmt"
        ));
    }
    #[test]
    fn route_through_water_is_marked() {
        let floor = cube(1, [0., 0., -8.], [128., 64., 0.], "dev/floor");
        let pool = Brush {
            water: true,
            ..cube(2, [40., 0., 0.], [90., 64., 40.], "nature/water")
        };
        let path = query(&built(vec![floor, pool]), "walk_path", corridor());
        assert_eq!(path["reachable"], true);
        assert!(path["in_water"].as_u64().unwrap() > 0);
        assert!(
            path["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["water"] == 40.)
        );
    }
    #[test]
    fn seam_seen_from_a_box_inside_it() {
        let mut s = Index::default();
        add(&mut s, 1, [0., 0., 0.], [60., 8., 80.]);
        add(&mut s, 2, [61., 0., 0.], [128., 8., 80.]);
        let r = Request {
            area: Some(Bounds {
                min: [60.2, 2., 2.],
                max: [60.8, 6., 6.],
            }),
            ..Default::default()
        };
        assert_eq!(query(&s, "find_gaps", r)["items"][0]["gap"], 1.);
        // the same seam between walls turned 45 degrees
        let (c, d) = (0.5f64.sqrt(), V::new(64., 0., 0.));
        let (u, w) = (V::new(c, c, 0.), V::new(-c, c, 0.));
        let mut s = Index::default();
        s.insert(turned(1, d, u, w, V::new(64., 8., 64.)));
        s.insert(turned(2, d + w * 9., u, w, V::new(64., 8., 64.)));
        let m = d + u * 32. + w * 8.5 + V::Z * 32.;
        let r = Request {
            area: Some(Bounds::new(m - V::splat(0.3), m + V::splat(0.3))),
            ..Default::default()
        };
        let got = query(&s, "find_gaps", r);
        assert_eq!(got["total"], 1);
        assert_eq!(got["items"][0]["gap"], 1.);
    }
    #[test]
    fn open_edge_counts_what_a_turned_wall_covers() {
        let mut s = room();
        add(&mut s, 2, [0., 0., 0.], [128., 8., 96.]);
        // a square column turned 45 degrees touching the north edge with one corner at x=64
        let c = 0.5f64.sqrt();
        let side = 24. / c;
        let (u, w) = (V::new(c, c, 0.), V::new(-c, c, 0.));
        let corner = V::new(64., 64., 0.);
        s.insert(turned(3, corner, u, w, V::new(side, side, 96.)));
        let got = query(&s, "find_gaps", area());
        let north = got["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["kind"] == "open_edge" && x["at"][1] == 64.)
            .map(|x| x["gap"].as_f64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(north.len(), 2, "{got}");
        assert!(north.iter().all(|g| *g > 63.9), "{north:?}");
    }
    #[test]
    fn ground_holds_only_from_below() {
        let slope = triangle([[0., 0., 0.], [64., 0., 32.], [0., 64., 0.]]);
        let mut s = Index::default();
        s.insert(Object::make(1, "ground", vec![slope], V::ZERO));
        // resting on the slope by its uphill edge; the hill rises above its bottom
        add(&mut s, 2, [8., 8., 8.], [16., 16., 16.]);
        let r = Request {
            object_id: Some(2),
            radius: Some(0.),
            ..Default::default()
        };
        assert_eq!(query(&s, "nearby", r)["items"][0]["relation"], "stands_on");
        assert_eq!(query(&s, "find_floating", area())["total"], 0);
        // touching an overhang from below is not support
        let roof = triangle([[0., 0., 20.], [0., 64., 20.], [64., 0., 20.]]);
        let mut s = Index::default();
        s.insert(Object::make(1, "ground", vec![roof], V::ZERO));
        add(&mut s, 2, [8., 8., 10.], [16., 16., 20.]);
        let got = query(&s, "find_floating", area());
        assert_eq!(got["total"], 1);
        assert_eq!(got["items"][0]["id"], 2);
    }
    #[test]
    fn stretch_turned_against_uv_axes() {
        // Main densities 4 and 1.9 texels per unit, the UV axes turned 45 degrees to them:
        // both rows are about 3.13 long.
        let c = 0.5f64.sqrt();
        let mut s = Index::default();
        let mut o = Object::make(1, "block", vec![], V::ZERO);
        o.faces.push(Face {
            side: 0,
            mat: "brick".into(),
            u: V::new(4. * c, -1.9 * c, 0.),
            v: V::new(4. * c, 1.9 * c, 0.),
            scales: [0.25, 0.25],
            normal: V::Z,
            at: V::new(8., 8., 0.),
        });
        s.insert(o);
        let got = query(&s, "find_stretched", area());
        assert_eq!(got["total"], 1);
        assert_eq!(got["items"][0]["density"], json!([4., 1.9]));
        assert_eq!(got["items"][0]["ratio"], 2.105);
    }
    #[test]
    fn grid_point_on_border_counted_once() {
        let mut s = Index::default();
        s.insert(Object::make(5, "thing", vec![], V::new(16., 16., 0.)));
        let r = Request {
            area: Some(Bounds {
                min: [0., 0., 0.],
                max: [32., 32., 16.],
            }),
            cell: Some(16.),
            ..Default::default()
        };
        let got = query(&s, "region_grid", r);
        let hits = got["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|x| x["kinds"] == json!(["thing"]))
            .map(|x| x["cell"].clone())
            .collect::<Vec<_>>();
        assert_eq!(hits, vec![json!([1, 1, 0])]);
    }
    #[test]
    fn requests_bounded_and_registered() {
        let mut r = area();
        r.area.as_mut().unwrap().max = [1e6; 3];
        assert!(r.validate("walk_map").is_err());
        for (name, _, _) in tools() {
            assert!(crate::actions::Action::NAMES.contains(&name));
            let a = serde_json::from_value::<crate::actions::Action>(json!({"cmd":name})).unwrap();
            assert!(!crate::collab::client::viewer_action(&World::new(), &a));
        }
    }
}
