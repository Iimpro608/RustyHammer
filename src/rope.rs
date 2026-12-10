//! «Верёвка»: a rope, wire, chain or steel cable hung between points. In the map it is a chain of the engine's
//! rope entities — move_rope at the first point, keyframe_rope at each next one, each naming the next in
//! `NextKey` — and the rope between two nodes takes the first node's sag, width and material. The editor never
//! shows the nodes: a rope is one thing, read from any map the same way and drawn as the game hangs it.
//!
//! An end put on a thing remembers which thing and where on it (`rh_rope_on`); when the thing moves the end
//! follows in the same undo step. On a thing that moves in the game (a door, a lift) the end is also parented
//! to it, so the rope goes along in the game.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Doc, Ent, Head};
use crate::editor::Editor;

pub const START: &str = "move_rope";
pub const NODE: &str = "keyframe_rope";
/// On the first node of a rope made here: its kind («rope», «wire», «chain», «cable»).
pub const MARK: &str = "rh_rope";
/// On a node put on a thing: "<thing id> dx dy dz", the node's place from the thing's anchor.
pub const ON_KEY: &str = "rh_rope_on";

pub struct Kind {
    pub key: &'static str,
    pub label: &'static str,
    /// Game material, without `materials/` and `.vmt`; all four ship with Garry's Mod.
    pub material: &'static str,
    pub width: f64,
    pub slack: f64,
    pub what: &'static str,
}

pub static KINDS: &[Kind] = &[
    Kind { key: "rope", label: "Верёвка", material: "cable/rope", width: 2.0, slack: 40.0, what: "Пеньковая верёвка: мост, качели, ограда на столбиках." },
    Kind { key: "wire", label: "Провод", material: "cable/cable", width: 1.0, slack: 60.0, what: "Тонкий чёрный провод между столбами или домами." },
    Kind { key: "chain", label: "Цепь", material: "cable/chain", width: 4.0, slack: 20.0, what: "Железная цепь: на воротах, под балкой, у причала." },
    Kind { key: "cable", label: "Трос", material: "cable/cable2", width: 1.5, slack: 10.0, what: "Стальной трос: натянут почти прямо, держит мост или вышку." },
];

pub fn kind(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// The kind a material belongs to, for ropes read from any map.
pub fn kind_of_material(m: &str) -> Option<&'static Kind> {
    let m = crate::vfs::normalize(m.trim().trim_end_matches(".vmt"));
    KINDS.iter().find(|k| k.material == m)
}

/// Things that move in the game: a rope end on one of them is parented to it.
const MOVING: &[&str] = &[
    "func_door", "func_door_rotating", "func_movelinear", "func_rotating", "func_tracktrain", "func_train", "func_rot_button", "func_button", "func_physbox",
    "prop_physics", "prop_physics_override", "prop_physics_multiplayer", "prop_door_rotating",
];

/// Whether a thing moves in the game, so that an end on it must be parented to it. A prop_dynamic stands
/// where it is put unless it rides on a parent of its own; an end on it is a fixed point in the world like
/// one on a wall, and giving it a name for the rope would only take away its «Неподвижная» mode.
pub fn moves(h: &Head) -> bool {
    let class = h.class().to_ascii_lowercase();
    if MOVING.contains(&class.as_str()) {
        return true;
    }
    matches!(class.as_str(), "prop_dynamic" | "prop_dynamic_override") && h.get("parentname").is_some_and(|p| !p.trim().is_empty())
}

/// The name of thing `id` when nothing on the map uses it but rope ends: what older versions of the editor
/// gave a model a rope was put on. `None` when the thing has no name, no rope is on it or by that name, or
/// anything else (a wire, a key of another thing) may reach it.
pub fn rope_only_name(doc: &Doc, id: u64) -> Option<String> {
    let me = doc.head(id)?;
    let name = me.get("targetname").map(str::trim).filter(|n| !n.is_empty())?.to_string();
    let low = name.to_ascii_lowercase();
    let mut roped = false;
    for (hid, h) in doc.heads() {
        if hid == id {
            continue;
        }
        let node = is_node_head(&h);
        if node && on_of_head(&h).is_some_and(|(t, _)| t == id) {
            roped = true;
        }
        if h.conn.to_ascii_lowercase().contains(&low) {
            return None;
        }
        for (k, v) in &h.kv {
            let k = k.to_ascii_lowercase();
            if matches!(k.as_str(), "id" | "classname" | "targetname" | "origin" | "angles") || k == crate::mech::NAME_KEY {
                continue;
            }
            let v = v.trim().to_ascii_lowercase();
            let hit = v == low || v.strip_suffix('*').is_some_and(|w| low.starts_with(w));
            if !hit {
                continue;
            }
            if node && k == "parentname" {
                roped = true;
                continue;
            }
            return None;
        }
    }
    roped.then_some(name)
}

fn is_node_head(h: &Head) -> bool {
    h.class().eq_ignore_ascii_case(START) || h.class().eq_ignore_ascii_case(NODE)
}

fn on_of_head(h: &Head) -> Option<(u64, [f64; 3])> {
    let v: Vec<f64> = h.get(ON_KEY)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 4 && v.iter().all(|x| x.is_finite())).then(|| (v[0] as u64, [v[1], v[2], v[3]]))
}

pub fn is_node(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case(START) || e.class().eq_ignore_ascii_case(NODE)
}

/// Per-span physics and subdivision parameters from its starting node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpanSpec {
    pub slack: f64,
    pub nodes: usize,
    pub subdiv: usize,
}

impl SpanSpec {
    /// Default parameters of a rope created by this editor (`Type 0` -> 10 nodes, `Subdiv 2`).
    pub const fn editor_default(slack: f64) -> Self {
        Self { slack, nodes: MAX_NODES, subdiv: DEFAULT_SUBDIV }
    }
}

/// One rope: its nodes in order and what they say.
#[derive(Clone, Debug, PartialEq)]
pub struct Rope {
    pub ids: Vec<u64>,
    pub pts: Vec<[f64; 3]>,
    /// The sag of the span that starts at each node, in engine units of extra length.
    pub slacks: Vec<f64>,
    /// Physics node count of the span starting at each node (`Type`: omitted->5, 0->10, 1->4, else->2).
    pub nodes: Vec<usize>,
    /// Render subdivisions per segment of the span starting at each node (`Subdiv`: omitted->2, clamped 0..=8).
    pub subdivs: Vec<usize>,
    pub width: f64,
    pub material: String,
    pub wind: bool,
    /// Made here: carries the kind.
    pub ours: bool,
    /// The thing each node is put on.
    pub on: Vec<Option<u64>>,
    /// The spans drawn, as indices into `ids`: each node to the next for a plain chain.
    pub spans: Vec<(usize, usize)>,
    /// Not one plain chain (a name twice, a node named by two, a ring): shown as it is, never rewritten.
    pub odd: bool,
}

/// What the card says of a rope that is shown but not edited.
pub const ODD_NOTE: &str = "Эту верёвку сделали в другом редакторе необычным способом — здесь её можно только посмотреть.";

impl Rope {
    pub fn slack(&self) -> f64 {
        self.slacks.first().copied().unwrap_or(0.0)
    }

    pub fn kind(&self) -> Option<&'static Kind> {
        kind_of_material(&self.material)
    }

    pub fn length(&self) -> f64 {
        self.spans.iter().map(|(a, b)| dist(self.pts[*a], self.pts[*b])).fold(0.0, |a, b| a + b)
    }

    /// Parameters of the span starting at node `i`.
    pub fn span_spec(&self, i: usize) -> SpanSpec {
        SpanSpec {
            slack: self.slacks.get(i).copied().unwrap_or(0.0),
            nodes: self.nodes.get(i).copied().unwrap_or(DEFAULT_NODES),
            subdiv: self.subdivs.get(i).copied().unwrap_or(DEFAULT_SUBDIV),
        }
    }

    /// True when every span of this rope is rigid (`nodes <= 2`, e.g. `Type 2`).
    pub fn is_rigid(&self) -> bool {
        !self.spans.is_empty() && self.spans.iter().all(|(a, _)| self.span_spec(*a).nodes <= 2)
    }

    /// How low each span hangs below its straight chord, from the common resting strip model.
    pub fn sags(&self) -> Vec<f64> {
        self.spans.iter().map(|&(a, b)| span_sag(self.pts[a], self.pts[b], self.span_spec(a))).collect()
    }

    /// Deepest vertical drop across all spans of this rope.
    pub fn max_sag(&self) -> f64 {
        self.sags().into_iter().fold(0.0, f64::max)
    }

    /// Deepest vertical drop if every span used `slack` while keeping each span's endpoints, `Type`, and `Subdiv`.
    /// Uses the uncached provisional path so live slider drags never pollute the settled shape cache.
    pub fn max_sag_with_slack(&self, slack: f64) -> f64 {
        let fast = self.spans.len() > PROVISIONAL_FULL_LIMIT;
        self.spans
            .iter()
            .map(|&(a, b)| span_sag_provisional(self.pts[a], self.pts[b], SpanSpec { slack, ..self.span_spec(a) }, fast))
            .fold(0.0, f64::max)
    }

    /// The rope as it hangs: one strip per span, shared by mesh, picking, overlays, and summary.
    pub fn pieces(&self) -> Vec<Vec<[f64; 3]>> {
        self.spans.iter().map(|&(a, b)| span_with(self.pts[a], self.pts[b], self.span_spec(a))).collect()
    }
}

fn num(e: &Ent, k: &str, or: f64) -> f64 {
    e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(or)
}

/// Deterministic C-style leading-integer parsing (matching `atoi` for Source keyvalues).
fn parse_c_int(s: &str) -> i32 {
    let s = s.trim_start();
    let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let mut val: i64 = 0;
    let mut any = false;
    for b in rest.bytes() {
        if b.is_ascii_digit() {
            any = true;
            val = val.saturating_mul(10).saturating_add((b - b'0') as i64);
            if val > (i32::MAX as i64) + 1 {
                val = (i32::MAX as i64) + 1;
            }
        } else {
            break;
        }
    }
    if !any {
        return 0;
    }
    if neg {
        (-val).clamp(i32::MIN as i64, i32::MAX as i64) as i32
    } else {
        val.clamp(i32::MIN as i64, i32::MAX as i64) as i32
    }
}

/// Source `Type` keyvalue mapped to physics node count: omitted -> 5, 0 -> 10, 1 -> 4, else -> 2.
pub fn nodes_from_type(raw: Option<&str>) -> usize {
    match raw {
        None => DEFAULT_NODES,
        Some(v) => match parse_c_int(v) {
            0 => MAX_NODES,
            1 => 4,
            _ => 2,
        },
    }
}

/// Source `Subdiv` keyvalue mapped to render subdivisions per segment: omitted -> 2, clamped to `0..=8`.
pub fn subdiv_from_raw(raw: Option<&str>) -> usize {
    match raw {
        None => DEFAULT_SUBDIV,
        Some(v) => parse_c_int(v).clamp(0, MAX_SUBDIV as i32) as usize,
    }
}

fn slack_of(e: &Ent) -> f64 {
    match e.get("Slack") {
        None => 0.0,
        Some(v) => v.trim().parse::<f64>().ok().filter(|x| x.is_finite()).unwrap_or_else(|| parse_c_int(v) as f64),
    }
}

fn origin(e: &Ent) -> [f64; 3] {
    e.vec3("origin").map_or([0.0; 3], |o| [o[0] as f64, o[1] as f64, o[2] as f64])
}

pub fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn on_of(e: &Ent) -> Option<(u64, [f64; 3])> {
    let v: Vec<f64> = e.get(ON_KEY)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 4 && v.iter().all(|x| x.is_finite())).then(|| (v[0] as u64, [v[1], v[2], v[3]]))
}

fn root(g: &mut [usize], mut i: usize) -> usize {
    while g[i] != i {
        g[i] = g[g[i]];
        i = g[i];
    }
    i
}

/// Every rope of the map: nodes joined by NextKey, two nodes or more. A plain chain runs from the node nobody
/// names as next; anything else (a name on two nodes, a node named by two, a ring) is shown as it is.
pub fn ropes(doc: &Doc) -> Vec<Rope> {
    let mut nodes: Vec<(u64, &Ent)> = doc.points().filter(|(_, e)| is_node(e)).collect();
    if nodes.is_empty() {
        return Vec::new();
    }
    nodes.sort_unstable_by_key(|n| n.0);
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (_, e)) in nodes.iter().enumerate() {
        if let Some(n) = e.get("targetname").filter(|n| !n.is_empty()) {
            by_name.entry(n.to_ascii_lowercase()).or_default().push(i);
        }
    }
    let n = nodes.len();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut indeg = vec![0usize; n];
    for (i, (_, e)) in nodes.iter().enumerate() {
        let Some(t) = e.get("NextKey").filter(|t| !t.is_empty()) else { continue };
        for &j in by_name.get(&t.to_ascii_lowercase()).map(Vec::as_slice).unwrap_or(&[]) {
            if j != i {
                out_edges[i].push(j);
                indeg[j] += 1;
            }
        }
    }
    // a rope is a group of nodes joined either way
    let mut group: Vec<usize> = (0..n).collect();
    for i in 0..n {
        for k in 0..out_edges[i].len() {
            let (a, b) = (root(&mut group, i), root(&mut group, out_edges[i][k]));
            if a != b {
                group[a.max(b)] = a.min(b);
            }
        }
    }
    let mut members: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = root(&mut group, i);
        members.entry(r).or_default().push(i);
    }
    let mut out = Vec::new();
    for (_, m) in members {
        if m.len() < 2 {
            continue;
        }
        let named: Vec<String> = m.iter().filter_map(|i| nodes[*i].1.get("targetname").filter(|t| !t.is_empty()).map(str::to_ascii_lowercase)).collect();
        let names_twice = named.iter().collect::<HashSet<_>>().len() < named.len();
        let starts: Vec<usize> = m.iter().copied().filter(|i| indeg[*i] == 0).collect();
        let plain = !names_twice && starts.len() == 1 && m.iter().all(|i| indeg[*i] <= 1 && out_edges[*i].len() <= 1);
        let order: Vec<usize> = if plain {
            let mut o = vec![starts[0]];
            while let Some(&nx) = out_edges[*o.last().unwrap()].first() {
                o.push(nx);
            }
            o
        } else {
            // from the starts (a ring has none: from its lowest id) along the names, then whatever is left
            let mut o: Vec<usize> = Vec::new();
            let mut seen: HashSet<usize> = HashSet::new();
            for s in starts.iter().chain(m.iter()) {
                let mut cur = *s;
                while seen.insert(cur) {
                    o.push(cur);
                    match out_edges[cur].first() {
                        Some(&nx) => cur = nx,
                        None => break,
                    }
                }
            }
            o
        };
        let pos: HashMap<usize, usize> = order.iter().enumerate().map(|(k, i)| (*i, k)).collect();
        let spans: Vec<(usize, usize)> = if plain {
            (0..order.len() - 1).map(|k| (k, k + 1)).collect()
        } else {
            order.iter().flat_map(|i| out_edges[*i].iter().map(|j| (pos[i], pos[j])).collect::<Vec<_>>()).collect()
        };
        let first = nodes[order[0]].1;
        out.push(Rope {
            pts: order.iter().map(|i| origin(nodes[*i].1)).collect(),
            slacks: order.iter().map(|i| slack_of(nodes[*i].1)).collect(),
            nodes: order.iter().map(|i| nodes_from_type(nodes[*i].1.get("Type"))).collect(),
            subdivs: order.iter().map(|i| subdiv_from_raw(nodes[*i].1.get("Subdiv"))).collect(),
            width: num(first, "Width", 2.0),
            material: first.get("RopeMaterial").unwrap_or("cable/cable.vmt").to_string(),
            wind: num(first, "NoWind", 0.0) == 0.0,
            ours: first.get(MARK).is_some(),
            on: order.iter().map(|i| on_of(nodes[*i].1).map(|o| o.0)).collect(),
            ids: order.iter().map(|i| nodes[*i].0).collect(),
            spans,
            odd: !plain,
        });
    }
    out
}

/// The rope a node belongs to.
pub fn rope_of(doc: &Doc, id: u64) -> Option<Rope> {
    ropes(doc).into_iter().find(|r| r.ids.contains(&id))
}

/// The rope when the selection is exactly the nodes of one rope.
pub fn selected(doc: &Doc, ids: &std::collections::BTreeSet<u64>) -> Option<Rope> {
    let first = *ids.iter().next()?;
    doc.get(first).filter(|e| is_node(e))?;
    rope_of(doc, first).filter(|r| r.ids.len() == ids.len() && r.ids.iter().all(|i| ids.contains(i)))
}

// Resting gravity-only rope solver matching Source's fixed-step Verlet integration (50 Hz, damp 0.98,
// gravity -1500 u/s^2 -> -0.3 Z per step, 3 forward spring-clipping sweeps pinning outer anchors after each
// sweep, 250 steps for 5 s) followed by endpoint-duplicated Catmull-Rom subdivision.
//
// Because gravity acts strictly along -Z and springs depend only on Euclidean distance, every 3D span
// `a -> b` reduces exactly to a 2D problem in its vertical plane `(0, 0) -> (horiz, dz)` (with `horiz >= 0`).
// This makes the settled shape cache strictly invariant under 3D translation and horizontal rotation (including
// horizontal reversals), while signed `dz` preserves asymmetry for unequal heights and forward sweeps.
const DAMP: f64 = 0.98;
const GRAVITY_STEP: f64 = 0.3;
const CONSTRAINT_SWEEPS: usize = 3;
const SETTLE_STEPS: usize = 250;
const PROVISIONAL_STEPS: usize = 80;
const PROVISIONAL_DAMP: f64 = 0.88;
const MAX_NODES: usize = 10;
const DEFAULT_NODES: usize = 5;
const DEFAULT_SUBDIV: usize = 2;
const MAX_SUBDIV: usize = 8;
const MAX_CACHE_ENTRIES: usize = 2048;
/// Above this many simultaneously moving spans, live provisional previews use the bounded fast step budget.
pub const PROVISIONAL_FULL_LIMIT: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct SpanShapeKey {
    horiz: u64,
    dz: u64,
    slack: i64,
    nodes: u8,
    subdiv: u8,
}

#[derive(Clone, Debug)]
struct CachedShape {
    /// Subdivided 2D points `[r, z]` relative to endpoint `a`, from `(0, 0)` to `(horiz, dz)`.
    pts: Vec<[f64; 2]>,
    /// Derived maximum vertical drop below the straight chord `(0, 0) -> (horiz, dz)`.
    sag: f64,
}

#[derive(Default)]
struct ShapeCache {
    map: HashMap<SpanShapeKey, Arc<CachedShape>>,
    order: VecDeque<SpanShapeKey>,
    #[cfg(test)]
    hits: u64,
    #[cfg(test)]
    misses: u64,
}

impl ShapeCache {
    fn get(&mut self, key: &SpanShapeKey) -> Option<Arc<CachedShape>> {
        let hit = self.map.get(key).cloned()?;
        #[cfg(test)]
        {
            self.hits += 1;
        }
        Some(hit)
    }

    fn get_or_insert(&mut self, key: SpanShapeKey, build: impl FnOnce() -> CachedShape) -> Arc<CachedShape> {
        if let Some(hit) = self.get(&key) {
            return hit;
        }
        let shape = Arc::new(build());
        while self.map.len() >= MAX_CACHE_ENTRIES {
            let Some(old) = self.order.pop_front() else { break };
            self.map.remove(&old);
        }
        self.order.push_back(key);
        self.map.insert(key, shape.clone());
        #[cfg(test)]
        {
            self.misses += 1;
        }
        shape
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

fn shape_cache() -> &'static Mutex<ShapeCache> {
    static CACHE: OnceLock<Mutex<ShapeCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ShapeCache::default()))
}

/// Drops cached settled rope shapes (called when switching maps).
pub fn clear_cache() {
    if let Ok(mut c) = shape_cache().lock() {
        c.clear();
    }
}

fn canon_f64(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

fn slack_to_i64(slack: f64) -> i64 {
    if slack.is_finite() { slack.clamp(-1.0e9, 1.0e9).trunc() as i64 } else { 0 }
}

/// Spring rest length per segment: `max(0, (trunc(|b - a|) + trunc(slack) - 100) / (nodes - 1))`
/// using signed integer division toward zero.
pub fn spring_rest(d: f64, slack: f64, nodes: usize) -> f64 {
    if nodes < 2 || !d.is_finite() {
        return 0.0;
    }
    let int_dist = d.abs().min(1.0e9).trunc() as i64;
    let int_slack = slack_to_i64(slack);
    let numer = int_dist.saturating_add(int_slack).saturating_sub(100);
    (numer / (nodes - 1) as i64).max(0) as f64
}

fn catmull_rom(p0: f64, p1: f64, p2: f64, p3: f64, t: f64) -> f64 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2 + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

fn subdivide_2d(nodes: &[[f64; 2]], subdiv: usize) -> Vec<[f64; 2]> {
    let n = nodes.len();
    if n <= 2 {
        return nodes.to_vec();
    }
    let steps = subdiv.min(MAX_SUBDIV) + 1;
    let mut out = Vec::with_capacity((n - 1) * steps + 1);
    for i in 0..n - 1 {
        let p0 = nodes[i.saturating_sub(1)];
        let p1 = nodes[i];
        let p2 = nodes[i + 1];
        let p3 = nodes[(i + 2).min(n - 1)];
        out.push(p1);
        for s in 1..steps {
            let t = s as f64 / steps as f64;
            out.push([catmull_rom(p0[0], p1[0], p2[0], p3[0], t), catmull_rom(p0[1], p1[1], p2[1], p3[1], t)]);
        }
    }
    out.push(nodes[n - 1]);
    out
}

/// Vertical drop of a 2D span strip below its straight chord `(0, 0) -> (horiz, dz)`.
fn sag_of_2d(horiz: f64, dz: f64, pts: &[[f64; 2]]) -> f64 {
    if pts.len() <= 2 {
        return 0.0;
    }
    let len_sq = horiz * horiz + dz * dz;
    let use_horiz = horiz > 1e-3 && horiz >= dz.abs();
    let mut best = 0.0f64;
    for &[r, z] in pts {
        if !r.is_finite() || !z.is_finite() {
            continue;
        }
        let chord_z = if use_horiz {
            dz * (r / horiz).clamp(0.0, 1.0)
        } else if len_sq > 1e-12 && len_sq.is_finite() {
            dz * ((r * horiz + z * dz) / len_sq).clamp(0.0, 1.0)
        } else {
            dz.min(0.0)
        };
        let drop = chord_z - z;
        if drop > best {
            best = drop;
        }
    }
    best
}

fn compute_shape_2d(horiz: f64, dz: f64, slack_i: i64, nodes: usize, subdiv: usize, steps: usize, damp: f64) -> CachedShape {
    let n = nodes.clamp(2, MAX_NODES);
    let end = [horiz, dz];
    if n <= 2 || !horiz.is_finite() || !dz.is_finite() {
        return CachedShape { pts: vec![[0.0, 0.0], end], sag: 0.0 };
    }
    let d = horiz.hypot(dz);
    if !d.is_finite() {
        return CachedShape { pts: vec![[0.0, 0.0], end], sag: 0.0 };
    }
    let int_dist = d.abs().min(1.0e9).trunc() as i64;
    let rest = (int_dist.saturating_add(slack_i).saturating_sub(100) / (n - 1) as i64).max(0) as f64;
    let rest_sq = rest * rest;

    let mut p = [[0.0f64; 2]; MAX_NODES];
    let mut prev = [[0.0f64; 2]; MAX_NODES];
    let inv = 1.0 / (n - 1) as f64;
    for i in 0..n {
        let t = i as f64 * inv;
        p[i] = [horiz * t, dz * t];
        prev[i] = p[i];
    }

    for _ in 0..steps {
        for i in 0..n {
            let old = p[i];
            p[i][0] = old[0] + (old[0] - prev[i][0]) * damp;
            p[i][1] = old[1] + (old[1] - prev[i][1]) * damp - GRAVITY_STEP;
            prev[i] = old;
        }
        for _ in 0..CONSTRAINT_SWEEPS {
            for j in 0..n - 1 {
                let dr = p[j + 1][0] - p[j][0];
                let dz_s = p[j + 1][1] - p[j][1];
                let len_sq = dr * dr + dz_s * dz_s;
                let len = if len_sq.is_finite() {
                    if len_sq <= rest_sq {
                        continue;
                    }
                    len_sq.sqrt()
                } else {
                    let l = dr.hypot(dz_s);
                    if !l.is_finite() || l <= rest {
                        continue;
                    }
                    l
                };
                if len > 1e-12 {
                    let f = 0.5 * (1.0 - rest / len);
                    let mr = dr * f;
                    let mz = dz_s * f;
                    p[j][0] += mr;
                    p[j][1] += mz;
                    p[j + 1][0] -= mr;
                    p[j + 1][1] -= mz;
                }
            }
            p[0] = [0.0, 0.0];
            p[n - 1] = end;
        }
    }

    let pts = subdivide_2d(&p[..n], subdiv.min(MAX_SUBDIV));
    let sag = sag_of_2d(horiz, dz, &pts);
    CachedShape { pts, sag }
}

fn span_2d_params(a: [f64; 3], b: [f64; 3], spec: SpanSpec) -> Option<(f64, f64, SpanShapeKey)> {
    if !a.iter().chain(b.iter()).all(|v| v.is_finite()) {
        return None;
    }
    let horiz = (b[0] - a[0]).hypot(b[1] - a[1]);
    let dz = b[2] - a[2];
    if !horiz.is_finite() || !dz.is_finite() {
        return None;
    }
    let key = SpanShapeKey {
        horiz: canon_f64(horiz).to_bits(),
        dz: canon_f64(dz).to_bits(),
        slack: slack_to_i64(spec.slack),
        nodes: spec.nodes.clamp(2, MAX_NODES) as u8,
        subdiv: spec.subdiv.min(MAX_SUBDIV) as u8,
    };
    Some((horiz, dz, key))
}

fn settled_shape_2d(horiz: f64, dz: f64, key: SpanShapeKey) -> Arc<CachedShape> {
    if let Ok(mut cache) = shape_cache().lock() {
        if let Some(hit) = cache.get(&key) {
            return hit;
        }
    }
    let built = compute_shape_2d(horiz, dz, key.slack, key.nodes as usize, key.subdiv as usize, SETTLE_STEPS, DAMP);
    if let Ok(mut cache) = shape_cache().lock() {
        cache.get_or_insert(key, || built)
    } else {
        Arc::new(built)
    }
}

fn lift_2d(a: [f64; 3], b: [f64; 3], horiz: f64, pts: &[[f64; 2]]) -> Vec<[f64; 3]> {
    let (ux, uy) = if horiz > 1e-12 && horiz.is_finite() { ((b[0] - a[0]) / horiz, (b[1] - a[1]) / horiz) } else { (0.0, 0.0) };
    let mut out: Vec<[f64; 3]> = pts.iter().map(|&[r, z]| [a[0] + ux * r, a[1] + uy * r, a[2] + z]).collect();
    if let Some(first) = out.first_mut() {
        *first = a;
    }
    if let Some(last) = out.last_mut() {
        *last = b;
    }
    out
}

/// Resting vertical drop of a span `a -> b` with parameters `spec`, using the settled shape cache.
pub fn span_sag(a: [f64; 3], b: [f64; 3], spec: SpanSpec) -> f64 {
    let Some((horiz, dz, key)) = span_2d_params(a, b, spec) else { return 0.0 };
    if key.nodes <= 2 {
        return 0.0;
    }
    settled_shape_2d(horiz, dz, key).sag
}

/// Provisional vertical drop of a span without writing into the settled shape cache.
pub fn span_sag_provisional(a: [f64; 3], b: [f64; 3], spec: SpanSpec, fast: bool) -> f64 {
    let Some((horiz, dz, key)) = span_2d_params(a, b, spec) else { return 0.0 };
    if key.nodes <= 2 {
        return 0.0;
    }
    let (steps, damp) = if fast { (PROVISIONAL_STEPS, PROVISIONAL_DAMP) } else { (SETTLE_STEPS, DAMP) };
    compute_shape_2d(horiz, dz, key.slack, key.nodes as usize, key.subdiv as usize, steps, damp).sag
}

/// Settled 3D strip along one span `a -> b` with parameters `spec`, backed by the invariant shape cache.
pub fn span_with(a: [f64; 3], b: [f64; 3], spec: SpanSpec) -> Vec<[f64; 3]> {
    let Some((horiz, dz, key)) = span_2d_params(a, b, spec) else {
        return if a.iter().chain(b.iter()).all(|v| v.is_finite()) { vec![a, b] } else { Vec::new() };
    };
    if key.nodes <= 2 {
        return vec![a, b];
    }
    let shape = settled_shape_2d(horiz, dz, key);
    lift_2d(a, b, horiz, &shape.pts)
}

/// Provisional 3D strip along one span during interactive drags without polluting the settled shape cache.
pub fn span_provisional(a: [f64; 3], b: [f64; 3], spec: SpanSpec, fast: bool) -> Vec<[f64; 3]> {
    let Some((horiz, dz, key)) = span_2d_params(a, b, spec) else {
        return if a.iter().chain(b.iter()).all(|v| v.is_finite()) { vec![a, b] } else { Vec::new() };
    };
    if key.nodes <= 2 {
        return vec![a, b];
    }
    let (steps, damp) = if fast { (PROVISIONAL_STEPS, PROVISIONAL_DAMP) } else { (SETTLE_STEPS, DAMP) };
    let shape = compute_shape_2d(horiz, dz, key.slack, key.nodes as usize, key.subdiv as usize, steps, damp);
    lift_2d(a, b, horiz, &shape.pts)
}

/// Resting drop of a horizontal span of length `d` with editor defaults (`Type 0`, `Subdiv 2`) and `slack`.
pub fn sag_depth(d: f64, slack: f64) -> f64 {
    if !d.is_finite() {
        return 0.0;
    }
    span_sag([0.0, 0.0, 0.0], [d.max(0.0), 0.0, 0.0], SpanSpec::editor_default(slack))
}

/// Points along one span as it hangs at rest with editor defaults (`Type 0`, `Subdiv 2`).
pub fn span(a: [f64; 3], b: [f64; 3], slack: f64) -> Vec<[f64; 3]> {
    span_with(a, b, SpanSpec::editor_default(slack))
}

/// The whole rope as it hangs, every span after the other (editor defaults).
pub fn curve(pts: &[[f64; 3]], slacks: &[f64]) -> Vec<[f64; 3]> {
    let mut out: Vec<[f64; 3]> = Vec::new();
    for (i, w) in pts.windows(2).enumerate() {
        let s = span(w[0], w[1], slacks.get(i).copied().unwrap_or(0.0));
        if out.is_empty() {
            out.extend_from_slice(&s);
        } else if s.len() > 1 {
            out.extend_from_slice(&s[1..]);
        }
    }
    out
}

/// What a node's place is measured from on the thing it is put on: a thing's origin, a brush thing's middle.
pub fn anchor(doc: &Doc, id: u64) -> Option<[f64; 3]> {
    // a brush thing is where its blocks are, whether it was made here or read from the file (with or
    // without an origin key); a point thing is its origin
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for (sid, o) in doc.solids() {
        if o.entity() != Some(id) {
            continue;
        }
        let Some(t) = doc.solid(sid) else { continue };
        let (_, _, mid) = crate::limits::solid_stats(t);
        for k in 0..3 {
            sum[k] += mid[k];
        }
        n += 1.0;
    }
    if n > 0.0 {
        return Some(sum.map(|s| s / n));
    }
    doc.get(id).and_then(|e| e.vec3("origin")).map(|o| [o[0] as f64, o[1] as f64, o[2] as f64])
}

fn fmt3(p: [f64; 3]) -> String {
    crate::doc::fmt_vec3([p[0] as f32, p[1] as f32, p[2] as f32])
}

fn fmtn(v: f64) -> String {
    crate::doc::fmt_num(v as f32)
}

/// The things the ends go on, named where they move in the game, and the node keys that say so.
struct OnThings {
    points: Vec<(u64, Option<Ent>)>,
    heads: Vec<(u64, Head, Head)>,
}

fn put_on(doc: &Doc, names: &mut crate::mech::Names, node: &mut Ent, at: [f64; 3], on: Option<u64>, things: &mut OnThings) {
    // a parent the node had of its own (a rope of another map) stays; one this editor gave goes with the thing
    let ours = node.get(ON_KEY).is_some();
    let Some((tid, a)) = on.filter(|t| doc.get(*t).is_some_and(|e| !is_node(e)) || doc.is_brush_ent(*t)).and_then(|t| anchor(doc, t).map(|a| (t, a))) else {
        node.remove(ON_KEY);
        if ours {
            node.remove("parentname");
        }
        return;
    };
    node.set(ON_KEY, format!("{tid} {} {} {}", fmtn(at[0] - a[0]), fmtn(at[1] - a[1]), fmtn(at[2] - a[2])));
    if !doc.head(tid).is_some_and(|h| moves(&h)) {
        if ours {
            node.remove("parentname");
        }
        return;
    }
    // a thing named in this call already
    let named = things.points.iter().find(|p| p.0 == tid).and_then(|p| p.1.as_ref()).and_then(|e| e.get("targetname").map(str::to_string))
        .or_else(|| things.heads.iter().find(|h| h.0 == tid).and_then(|h| h.2.get("targetname").map(str::to_string)));
    let name = match named {
        Some(n) => n,
        None => {
            let Some(before) = doc.head(tid) else { return };
            let mut h = before.clone();
            // names given in this same edit are taken too: two things named at once must not share one
            let n = crate::mech::ensure_name_among(names, &mut h);
            if h != before {
                if let Some(e) = doc.get(tid) {
                    let mut e = e.clone();
                    e.kv = h.kv.clone();
                    things.points.push((tid, Some(e)));
                } else {
                    things.heads.push((tid, before, h));
                }
            }
            n
        }
    };
    node.set("parentname", name);
}

fn new_node(id: u64, class: &str, name: &str, at: [f64; 3], k: &Kind, slack: f64, width: f64, wind: bool) -> Ent {
    let mut e = Ent { kv: vec![("id".into(), id.to_string()), ("classname".into(), class.into()), ("targetname".into(), name.into())], subs: String::new() };
    e.set("origin", fmt3(at));
    e.set("Slack", fmtn(slack));
    e.set("Width", fmtn(width));
    e.set("RopeMaterial", format!("{}.vmt", k.material));
    e.set("Subdiv", "2");
    e.set("Type", "0");
    e.set("TextureScale", "1");
    e.set("MoveSpeed", "64");
    e.set("NoWind", if wind { "0" } else { "1" });
    e.set("Collide", "0");
    e.set("Barbed", "0");
    e.set("Dangling", "0");
    e.set("Breakable", "0");
    e.set("spawnflags", "0");
    if class == START {
        e.set("PositionInterpolator", "2");
    }
    e
}

fn apply(world: &mut World, label: &str, nodes: Vec<(u64, Option<Ent>)>, things: OnThings) -> Result<(), String> {
    let mut states = nodes;
    states.extend(things.points);
    crate::editor::apply_full(world, label, states, things.heads, None)?;
    Ok(())
}

/// A new rope of `kind` through `pts` (two or more), each point put on the thing in `on`.
pub fn make(world: &mut World, pts: &[[f64; 3]], key: &str, on: &[Option<u64>], material: Option<&str>) -> ActionResult {
    if pts.len() < 2 {
        return Err("нужны две точки: где верёвка начинается и где кончается".into());
    }
    if pts.iter().flatten().any(|v| !v.is_finite()) {
        return Err("точка верёвки не число".into());
    }
    if pts.windows(2).any(|w| dist(w[0], w[1]) < 4.0) {
        return Err("две точки верёвки почти в одном месте".into());
    }
    let k = kind(key).ok_or("вид: rope, wire, chain, cable")?;
    let own = material.map(own_name).transpose()?.filter(|m| !m.is_empty());
    let (nodes, things, start) = {
        let mut ed = world.resource_mut::<Editor>();
        let ids: Vec<u64> = pts.iter().map(|_| ed.doc.alloc_id()).collect();
        let doc = &ed.doc;
        let mut names = crate::mech::Names::of(doc);
        let (plain, base) = names.fresh(k.label);
        let tn: Vec<String> = (0..pts.len()).map(|i| if i == 0 { base.clone() } else { names.unique(&format!("{base}_{}", i + 1)) }).collect();
        let mut things = OnThings { points: Vec::new(), heads: Vec::new() };
        let mut nodes = Vec::new();
        for (i, p) in pts.iter().enumerate() {
            let mut e = new_node(ids[i], if i == 0 { START } else { NODE }, &tn[i], *p, k, k.slack, k.width, true);
            if let Some(m) = &own {
                e.set("RopeMaterial", format!("{m}.vmt"));
            }
            if i + 1 < pts.len() {
                e.set("NextKey", tn[i + 1].clone());
            }
            if i == 0 {
                e.set(MARK, k.key);
                e.set(crate::mech::NAME_KEY, plain.clone());
            }
            put_on(doc, &mut names, &mut e, *p, on.get(i).copied().flatten(), &mut things);
            nodes.push((ids[i], Some(e)));
        }
        (nodes, things, ids)
    };
    apply(world, "Верёвка", nodes, things)?;
    world.resource_mut::<crate::editor::Selection>().ids = start.iter().copied().collect();
    Ok(json!({"rope": start[0], "ids": start}))
}

/// What a change of a rope sets; `None` leaves it.
#[derive(Default)]
pub struct Change<'a> {
    pub slack: Option<f64>,
    pub width: Option<f64>,
    pub key: Option<&'a str>,
    pub wind: Option<bool>,
    /// An own material from the material window; empty gives back the kind's.
    pub material: Option<&'a str>,
}

/// A material's name as a rope node keeps it: lower case, no `materials/` and no `.vmt`.
pub fn own_name(m: &str) -> Result<String, String> {
    let m = crate::vfs::normalize(m.trim().trim_end_matches(".vmt").trim_end_matches(".VMT")).to_ascii_lowercase();
    if m.contains(['"', '\n', '\r']) {
        return Err("в имени материала не может быть кавычек".into());
    }
    Ok(m.trim_start_matches("materials/").to_string())
}

/// The rope's numbers changed on every node: sag, width, kind, wind, material. Nothing else of the chain is
/// touched.
pub fn set(world: &mut World, id: u64, c: Change) -> ActionResult {
    let Change { slack, width, key, wind, material } = c;
    let (nodes, start) = {
        let ed = world.resource::<Editor>();
        let r = rope_of(&ed.doc, id).ok_or("это не верёвка")?;
        if r.odd {
            return Err(ODD_NOTE.into());
        }
        if slack.iter().chain(width.iter()).any(|v| !v.is_finite()) {
            return Err("провис и толщина — числа".into());
        }
        let k = key.map(|k| kind(k).ok_or("вид: rope, wire, chain, cable")).transpose()?;
        // an own material that is a kind's is that kind; none at all is the kind the rope was made as
        let own = match material.map(own_name).transpose()? {
            Some(m) if m.is_empty() => Some(ed.doc.get(r.ids[0]).and_then(|e| e.get(MARK)).and_then(kind).unwrap_or(&KINDS[0]).material.to_string()),
            m => m,
        };
        let mut nodes = Vec::new();
        for (i, nid) in r.ids.iter().enumerate() {
            let mut e = ed.doc.get(*nid).cloned().ok_or("нет узла")?;
            let before = e.clone();
            if let Some(s) = slack {
                e.set("Slack", fmtn(s.clamp(0.0, 4096.0)));
            }
            if let Some(w) = width {
                e.set("Width", fmtn(w.clamp(0.5, 64.0)));
            }
            if let Some(k) = k {
                e.set("RopeMaterial", format!("{}.vmt", k.material));
                if i == 0 && r.ours {
                    e.set(MARK, k.key);
                }
            }
            if let Some(m) = &own {
                e.set("RopeMaterial", format!("{m}.vmt"));
            }
            if let Some(w) = wind {
                e.set("NoWind", if w { "0" } else { "1" });
            }
            if e != before {
                nodes.push((*nid, Some(e)));
            }
        }
        (nodes, r.ids[0])
    };
    if !nodes.is_empty() {
        apply(world, "Верёвка", nodes, OnThings { points: Vec::new(), heads: Vec::new() })?;
    }
    Ok(json!({"rope": start}))
}

/// The rope through new points: nodes kept in order and moved, the ones past the end gone, new ones made like
/// the last node. `on` gives the thing each point is on (all points; when absent the old ones stay).
pub fn points(world: &mut World, id: u64, pts: &[[f64; 3]], on: Option<&[Option<u64>]>) -> ActionResult {
    if pts.len() < 2 {
        return Err("у верёвки остаётся не меньше двух точек".into());
    }
    if pts.iter().flatten().any(|v| !v.is_finite()) {
        return Err("точка верёвки не число".into());
    }
    let (nodes, things, ids) = {
        let mut ed = world.resource_mut::<Editor>();
        let r = rope_of(&ed.doc, id).ok_or("это не верёвка")?;
        if r.odd {
            return Err(ODD_NOTE.into());
        }
        let extra: Vec<u64> = (r.ids.len()..pts.len()).map(|_| ed.doc.alloc_id()).collect();
        let doc = &ed.doc;
        let mut names = crate::mech::Names::of(doc);
        let last = doc.get(*r.ids.last().unwrap()).cloned().ok_or("нет узла")?;
        let base = doc.get(r.ids[0]).and_then(|e| e.get("targetname").map(str::to_string)).filter(|n| !n.is_empty()).unwrap_or_else(|| names.unique("rope"));
        let mut things = OnThings { points: Vec::new(), heads: Vec::new() };
        let mut nodes: Vec<(u64, Option<Ent>)> = Vec::new();
        let mut ids: Vec<u64> = Vec::new();
        let mut ents: Vec<(u64, Ent, Ent)> = Vec::new();
        for (i, p) in pts.iter().enumerate() {
            let (nid, before, mut e) = if i < r.ids.len() {
                let e = doc.get(r.ids[i]).cloned().ok_or("нет узла")?;
                (r.ids[i], e.clone(), e)
            } else {
                let nid = extra[i - r.ids.len()];
                let mut e = last.clone();
                e.set("id", nid.to_string());
                e.set("classname", NODE);
                e.remove(MARK);
                e.remove(crate::mech::NAME_KEY);
                e.set("targetname", names.unique(&format!("{base}_{}", i + 1)));
                (nid, Ent { kv: Vec::new(), subs: String::new() }, e)
            };
            // the point moved, or a new one: written; one where it was stays as written
            if dist(origin(&e), *p) > 0.01 {
                e.set("origin", fmt3(*p));
            }
            let was_on = r.on.get(i).copied().flatten();
            let now_on = on.and_then(|o| o.get(i).copied()).unwrap_or(was_on);
            if dist(origin(&before), *p) > 0.01 || now_on != was_on || i >= r.ids.len() {
                put_on(doc, &mut names, &mut e, *p, now_on, &mut things);
            }
            ents.push((nid, before, e));
            ids.push(nid);
        }
        // the chain: each names the next, the last none
        let names_of: Vec<String> = ents.iter().map(|(_, _, e)| e.get("targetname").unwrap_or("").to_string()).collect();
        for (i, (nid, before, e)) in ents.iter_mut().enumerate() {
            match names_of.get(i + 1) {
                Some(n) if e.get("NextKey") != Some(n.as_str()) => e.set("NextKey", n.clone()),
                None => e.remove("NextKey"),
                _ => {}
            }
            if e != before {
                nodes.push((*nid, Some(e.clone())));
            }
        }
        for gone in r.ids.iter().skip(pts.len()) {
            nodes.push((*gone, None));
        }
        (nodes, things, ids)
    };
    if !nodes.is_empty() || !things.points.is_empty() || !things.heads.is_empty() {
        apply(world, "Точки верёвки", nodes, things)?;
    }
    world.resource_mut::<crate::editor::Selection>().ids = ids.iter().copied().collect();
    Ok(json!({"rope": ids[0], "ids": ids}))
}

pub fn rope_json(r: &Rope) -> Value {
    json!({
        "ids": r.ids, "points": r.pts, "slack": r.slack(), "slacks": r.slacks, "width": r.width, "material": r.material,
        "kind": r.kind().map(|k| k.key), "wind": r.wind, "ours": r.ours, "on": r.on,
        "sag": r.sags(), "spans": r.spans, "odd": r.odd,
    })
}

/// Every rope, and what the view drew of them: how many, the parts (one per material), the last rebuild in ms.
pub fn list(world: &World) -> Value {
    let d = world.get_resource::<Drawn>();
    json!({
        "ropes": ropes(&world.resource::<Editor>().doc).iter().map(rope_json).collect::<Vec<_>>(),
        "drawn": d.map(|d| d.ropes.len()), "parts": d.map(|d| d.parts.len()), "build_ms": d.map(|d| (d.build_ms * 100.0).round() / 100.0),
    })
}

/// A thing copied along with rope nodes: its copy's id, and its name before and in the copy.
pub struct Copied {
    pub id: u64,
    pub was: Option<String>,
    pub name: Option<String>,
}

/// Copies of rope nodes get names of their own and point at each other. An end on a thing copied too goes on
/// the copy (and its parent is the copy); on a thing not copied it hangs free.
pub fn copied(doc: &Doc, states: &mut [(u64, Option<Ent>)], things: &HashMap<u64, Copied>) {
    copied_with(&mut crate::mech::Names::of(doc), states, things);
}

/// [`copied`] with names already handed out to the batch, so nodes and things copied together never share one.
pub fn copied_with(names: &mut crate::mech::Names, states: &mut [(u64, Option<Ent>)], things: &HashMap<u64, Copied>) {
    let mut map: HashMap<String, String> = HashMap::new();
    let same = |a: Option<&str>, b: &Option<String>| a.zip(b.as_deref()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    for (_, e) in states.iter_mut() {
        let Some(e) = e.as_mut().filter(|e| is_node(e)) else { continue };
        if let Some(old) = e.get("targetname").filter(|n| !n.is_empty()).map(str::to_string) {
            let new = names.unique(&old);
            map.insert(old.to_ascii_lowercase(), new.clone());
            e.set("targetname", new);
        }
        if e.get(crate::mech::NAME_KEY).is_some() {
            let word = e.get(MARK).and_then(kind).map_or("Верёвка", |k| k.label);
            e.set(crate::mech::NAME_KEY, names.fresh(word).0);
        }
        match on_of(e) {
            Some((tid, d)) => match things.get(&tid) {
                Some(c) => {
                    e.set(ON_KEY, format!("{} {} {} {}", c.id, fmtn(d[0]), fmtn(d[1]), fmtn(d[2])));
                    if same(e.get("parentname"), &c.was) {
                        match &c.name {
                            Some(n) => e.set("parentname", n.clone()),
                            None => e.remove("parentname"),
                        }
                    }
                }
                None => {
                    e.remove(ON_KEY);
                    e.remove("parentname");
                }
            },
            // a parent of a rope from another map: the copy of that thing when it was copied too
            None => {
                if let Some(c) = things.values().find(|c| same(e.get("parentname"), &c.was)) {
                    if let Some(n) = &c.name {
                        e.set("parentname", n.clone());
                    }
                }
            }
        }
    }
    // a node whose next one was not copied ends the copy, it must not run on into the original
    for (_, e) in states.iter_mut() {
        let Some(e) = e.as_mut().filter(|e| is_node(e)) else { continue };
        match e.get("NextKey").filter(|n| !n.is_empty()).map(|n| map.get(&n.to_ascii_lowercase()).cloned()) {
            Some(Some(n)) => e.set("NextKey", n),
            Some(None) => e.remove("NextKey"),
            None => {}
        }
    }
}

/// What a copy of `ids` takes along: a rope whole when any node of it is picked or both its ends are on things
/// copied. In the order given, the rope nodes after.
pub fn copy_set(doc: &Doc, ids: &[u64]) -> Vec<u64> {
    let things: HashSet<u64> = ids.iter().copied().filter(|i| !doc.get(*i).is_some_and(is_node)).collect();
    let mut all = ids.to_vec();
    for r in ropes(doc) {
        if r.ids.iter().any(|i| ids.contains(i)) {
            all.extend(r.ids.iter().copied());
        }
    }
    all.extend(going_with(doc, &things).0);
    let mut seen = HashSet::new();
    all.retain(|i| seen.insert(*i));
    all
}

/// Copies of `src` (map id and entity) as one batch, each set in place by `place` (its index in `src`). Every
/// way of copying things goes through here: named things get names of their own and links inside the batch
/// follow them (`repeat::rename_copies`), rope nodes get theirs and hang on the copies of their things.
pub fn copy_batch(world: &mut World, names: &mut crate::mech::Names, src: &[(u64, Ent)], place: impl Fn(usize, &mut Ent)) -> Vec<(u64, Option<Ent>)> {
    let ids: Vec<u64> = src.iter().map(|_| world.resource_mut::<crate::editor::Editor>().doc.alloc_id()).collect();
    let doc = &world.resource::<crate::editor::Editor>().doc;
    let mut copies: Vec<Ent> = src
        .iter()
        .enumerate()
        .map(|(k, (_, e))| {
            let mut c = crate::editor::clone_for_copy(e);
            place(k, &mut c);
            c
        })
        .collect();
    let plain: Vec<usize> = (0..copies.len()).filter(|k| !is_node(&copies[*k])).collect();
    let mut named: Vec<Ent> = plain.iter().map(|k| copies[*k].clone()).collect();
    crate::repeat::rename_copies(doc, names, &mut named);
    for (k, e) in plain.iter().zip(named) {
        copies[*k] = e;
    }
    let mut things = HashMap::new();
    for (k, (sid, was)) in src.iter().enumerate() {
        if !is_node(was) {
            things.insert(*sid, Copied { id: ids[k], was: was.get("targetname").map(str::to_string), name: copies[k].get("targetname").map(str::to_string) });
        }
    }
    let mut states: Vec<(u64, Option<Ent>)> = ids.into_iter().zip(copies).map(|(i, e)| (i, Some(e))).collect();
    copied_with(names, &mut states, &things);
    states
}

/// The nodes that go with `things` when they move or are copied: every node of a rope whose two ends are on
/// them, and the ends on them of other ropes (`whole` false: those stretch, they are not copied).
pub fn going_with(doc: &Doc, things: &HashSet<u64>) -> (Vec<u64>, Vec<u64>) {
    let (mut whole, mut ends) = (Vec::new(), Vec::new());
    if things.is_empty() {
        return (whole, ends);
    }
    for r in ropes(doc) {
        let on = |i: usize| r.on.get(i).copied().flatten().is_some_and(|t| things.contains(&t));
        if !r.odd && on(0) && on(r.ids.len() - 1) {
            whole.extend(r.ids.iter().copied());
        } else {
            ends.extend(r.ids.iter().enumerate().filter(|(i, _)| on(*i)).map(|(_, id)| *id));
        }
    }
    (whole, ends)
}

/// A node moved by `m` with what it is on: its place from the thing stays the same on the moved thing.
pub fn moved(doc: &Doc, id: u64, m: &dyn Fn([f64; 3]) -> [f64; 3]) -> Option<Ent> {
    let mut e = doc.get(id).filter(|e| is_node(e))?.clone();
    let p = m(origin(&e));
    e.set("origin", fmt3(p));
    if let Some((tid, _)) = on_of(&e) {
        if let Some(a) = anchor(doc, tid).map(m) {
            e.set(ON_KEY, format!("{tid} {} {} {}", fmtn(p[0] - a[0]), fmtn(p[1] - a[1]), fmtn(p[2] - a[2])));
        }
    }
    Some(e)
}

/// What an end on `tid` says of it: where on it, and the parent when the thing moves in the game and has a name.
fn attach(doc: &Doc, e: &mut Ent, tid: u64, a: [f64; 3]) {
    let p = origin(e);
    e.set(ON_KEY, format!("{tid} {} {} {}", fmtn(p[0] - a[0]), fmtn(p[1] - a[1]), fmtn(p[2] - a[2])));
    let h = doc.head(tid);
    let moving = h.as_ref().is_some_and(moves);
    match h.as_ref().and_then(|h| h.get("targetname")).filter(|n| moving && !n.is_empty()) {
        Some(n) => e.set("parentname", n),
        None => e.remove("parentname"),
    }
}

/// The ends on `old` things that the edit just made into `new` (a pole made a door, a door made plain blocks:
/// the same blocks under a new entity) hang on `new` now, in the same place; with no `new` (the blocks went to
/// the world) they hang free. Joined to that edit's undo step.
pub fn rehang(world: &mut World, old: &HashSet<u64>, new: Option<u64>) {
    let doc = &world.resource::<Editor>().doc;
    let a = new.and_then(|t| anchor(doc, t).map(|a| (t, a)));
    let mut fix = Vec::new();
    for (id, e) in doc.points().filter(|(_, e)| is_node(e)) {
        let Some((tid, _)) = on_of(e) else { continue };
        if !old.contains(&tid) || anchor(doc, tid).is_some() {
            continue;
        }
        let mut n = e.clone();
        match a {
            Some((t, a)) => attach(doc, &mut n, t, a),
            None => {
                n.remove(ON_KEY);
                n.remove("parentname");
            }
        }
        fix.push((id, Some(n)));
    }
    if !fix.is_empty() {
        let _ = crate::editor::join_states(world, fix);
    }
}

/// Ends on a thing go after it: moved, renamed, or gone (the end stays where it was, free). Joined to the step that did it, so one undo takes both back.
pub fn follow(world: &mut World, mut seen: Local<u64>) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if ed.revision == *seen {
        return;
    }
    let doc = &ed.doc;
    let mut fix = Vec::new();
    for (id, e) in doc.points().filter(|(_, e)| is_node(e)) {
        let Some((tid, d)) = on_of(e) else { continue };
        let mut n = e.clone();
        match anchor(doc, tid) {
            Some(a) => {
                let want = [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
                if dist(origin(&n), want) > 0.5 {
                    n.set("origin", fmt3(want));
                }
                let h = doc.head(tid);
                let moving = h.as_ref().is_some_and(moves);
                match h.as_ref().and_then(|h| h.get("targetname")).filter(|t| moving && !t.is_empty()) {
                    Some(t) if n.get("parentname") != Some(t) => n.set("parentname", t),
                    None if n.get("parentname").is_some() => n.remove("parentname"),
                    _ => {}
                }
            }
            // the thing is gone: the end hangs free where it is (a thing made into another is rehung by that edit)
            None => {
                n.remove(ON_KEY);
                n.remove("parentname");
            }
        }
        if &n != e {
            fix.push((id, Some(n)));
        }
    }
    if !fix.is_empty() {
        let _ = crate::editor::join_states(world, fix);
    }
    *seen = world.resource::<Editor>().revision;
}

// ------------------------------------------------------------------------------------------------ drawing

/// The ropes as drawn: one mesh per material, and each rope's per-span strips for picking and handles.
#[derive(Resource, Default)]
pub struct Drawn {
    epoch: Option<u64>,
    opened: Option<u64>,
    heads_rev: u64,
    hidden: HashSet<u64>,
    parts: Vec<Entity>,
    pub ropes: Vec<Rope>,
    /// Each rope's strips as it hangs: one strip per span in `Rope::spans`.
    pub curves: Vec<Vec<Vec<[f64; 3]>>>,
    /// Ropes shown, built at the last change; rebuild time in ms, for the perf check.
    pub build_ms: f32,
}

/// A tube of `sides` round the curve, `w` wide, texture along it.
fn tube(c: &[[f64; 3]], w: f64, m: &mut crate::scene::MeshCpu) {
    const SIDES: usize = 6;
    if c.len() < 2 {
        return;
    }
    let r = (w / 2.0).max(0.25) as f32;
    let mut along = 0.0f32;
    let base = m.pos.len() as u32;
    for (i, p) in c.iter().enumerate() {
        let p = Vec3::from_array(crate::scene::to_bevy(*p));
        let q = |j: usize| Vec3::from_array(crate::scene::to_bevy(c[j]));
        let t = if i == 0 { q(1) - p } else if i + 1 == c.len() { p - q(i - 1) } else { q(i + 1) - q(i - 1) }.normalize_or(Vec3::X);
        if i > 0 {
            along += p.distance(q(i - 1));
        }
        let side = t.cross(Vec3::Y).normalize_or(Vec3::Z);
        let up = side.cross(t).normalize_or(Vec3::Y);
        for s in 0..=SIDES {
            let a = s as f32 / SIDES as f32 * std::f32::consts::TAU;
            let n = side * a.cos() + up * a.sin();
            m.pos.push((p + n * r).to_array());
            m.nrm.push(n.to_array());
            m.uv.push([s as f32 / SIDES as f32, along / (r * 8.0).max(4.0)]);
        }
    }
    let ring = (SIDES + 1) as u32;
    for i in 0..(c.len() as u32 - 1) {
        for s in 0..SIDES as u32 {
            let a = base + i * ring + s;
            let b = a + ring;
            m.idx.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
}

pub fn refresh(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let epoch = ed.doc.epoch;
    let opened = ed.doc.opened;
    let heads_rev = ed.doc.heads_rev();
    let (same, map_changed) = {
        let d = world.resource::<Drawn>();
        let h = &world.resource::<crate::editor::ViewState>().hidden;
        let same = d.epoch == Some(epoch) && d.heads_rev == heads_rev && d.hidden == *h;
        let map_changed = d.opened.is_some_and(|o| o != opened);
        (same, map_changed)
    };
    if same {
        return;
    }
    if map_changed {
        clear_cache();
    }
    let t0 = std::time::Instant::now();
    let hidden = world.resource::<crate::editor::ViewState>().hidden.clone();
    let new_ropes: Vec<Rope> = ropes(&world.resource::<Editor>().doc).into_iter().filter(|r| !r.ids.iter().any(|i| hidden.contains(i))).collect();
    if !map_changed && world.resource::<Drawn>().opened == Some(opened) && new_ropes == world.resource::<Drawn>().ropes {
        let mut d = world.resource_mut::<Drawn>();
        d.epoch = Some(epoch);
        d.heads_rev = heads_rev;
        d.hidden = hidden;
        return;
    }
    let curves: Vec<Vec<Vec<[f64; 3]>>> = new_ropes.iter().map(Rope::pieces).collect();
    let old = std::mem::take(&mut world.resource_mut::<Drawn>().parts);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    let mut by_mat: HashMap<String, crate::scene::MeshCpu> = HashMap::new();
    for (r, c) in new_ropes.iter().zip(&curves) {
        let m = crate::vfs::normalize(r.material.trim().trim_end_matches(".vmt"));
        let mesh = by_mat.entry(m).or_insert_with(|| crate::scene::MeshCpu { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), color: None, idx: Vec::new() });
        for piece in c {
            tube(piece, r.width, mesh);
        }
    }
    let mut parts = Vec::new();
    for (m, mesh) in by_mat {
        if mesh.idx.is_empty() || !crate::brushes::ensure_material(world, &m) {
            continue;
        }
        let Some(h) = world.resource::<crate::assets::Lib>().mats.get(&m).cloned() else { continue };
        let (mesh, aabb) = crate::render::make_mesh(mesh);
        let mh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        parts.push(world.spawn((Mesh3d(mh), MeshMaterial3d::<crate::render::WfMaterial>(h), Transform::IDENTITY, aabb, bevy::light::NotShadowCaster)).id());
    }
    let mut d = world.resource_mut::<Drawn>();
    d.parts = parts;
    d.ropes = new_ropes;
    d.curves = curves;
    d.epoch = Some(epoch);
    d.opened = Some(opened);
    d.heads_rev = heads_rev;
    d.hidden = hidden;
    d.build_ms = t0.elapsed().as_secs_f32() * 1000.0;
}

pub fn add(app: &mut App) {
    app.init_resource::<Drawn>().add_systems(Update, (follow, refresh).chain().after(crate::actions::run_actions));
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn map(extra: &str) -> Doc {
        let node = |id: u32, class: &str, name: &str, next: &str, at: &str| {
            let next = if next.is_empty() { String::new() } else { format!("\t\"NextKey\" \"{next}\"\n") };
            format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n{next}\t\"Slack\" \"80\"\n\t\"Width\" \"3\"\n\t\"RopeMaterial\" \"cable/chain.vmt\"\n\t\"origin\" \"{at}\"\n}}\n")
        };
        let text = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{}{}{}{extra}",
            node(4, NODE, "b", "c", "100 0 100"),
            node(2, START, "a", "b", "0 0 100"),
            node(6, NODE, "c", "", "200 0 50"),
        );
        Doc::from_text("t.vmf".into(), text).unwrap()
    }

    #[test]
    fn a_chain_reads_in_its_order() {
        let r = ropes(&map(""));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].ids, [2, 4, 6]);
        assert_eq!(r[0].pts[2], [200.0, 0.0, 50.0]);
        assert_eq!((r[0].slack(), r[0].width), (80.0, 3.0));
        assert_eq!(r[0].kind().map(|k| k.key), Some("chain"));
        assert!(!r[0].ours && r[0].wind);
    }

    #[test]
    fn a_lonely_node_is_no_rope_and_a_loop_ends() {
        let lone = "entity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"move_rope\"\n\t\"targetname\" \"z\"\n\t\"origin\" \"0 0 0\"\n}\n";
        assert_eq!(ropes(&map(lone)).len(), 1);
        let back = "entity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"keyframe_rope\"\n\t\"targetname\" \"y\"\n\t\"NextKey\" \"a\"\n\t\"origin\" \"0 0 0\"\n}\n";
        let r = ropes(&map(back));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].ids, [9, 2, 4, 6]);
    }

    #[test]
    fn source_sdk_reference_sags_match() {
        // 400 u horizontal, Type 0 (10 nodes), Subdiv 2: gravity-only 5 s reference values.
        let a = [0.0, 0.0, 200.0];
        let b = [400.0, 0.0, 200.0];
        let s0 = span_sag(a, b, SpanSpec::editor_default(0.0));
        let s40 = span_sag(a, b, SpanSpec::editor_default(40.0));
        let s60 = span_sag(a, b, SpanSpec::editor_default(60.0));
        let s160 = span_sag(a, b, SpanSpec::editor_default(160.0));
        assert!((s0 - 4.41).abs() < 0.75, "slack 0: {s0}");
        assert!((s40 - 6.73).abs() < 1.0, "hemp slack 40: {s40}");
        assert!((s60 - 11.08).abs() < 1.5, "wire slack 60: {s60}");
        assert!((s160 - 103.62).abs() < 4.0, "slack 160: {s160}");
        assert!(s0 < s40 && s40 < s60 && s60 < s160);

        // Strip geometry and summary sag agree on the exact same drop.
        let strip = span_with(a, b, SpanSpec::editor_default(160.0));
        assert_eq!(strip.first().copied(), Some(a));
        assert_eq!(strip.last().copied(), Some(b));
        let low = strip.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        assert!(((a[2] - low) - s160).abs() < 1e-9, "{low} vs {s160}");

        // Rigid Type 2 (2 locked nodes): exact zero sag regardless of Slack.
        let rigid_doc = doc_of(&[
            node(2, START, "a", "b", "0 0 200", "\t\"Slack\" \"160\"\n\t\"Type\" \"2\"\n"),
            node(3, NODE, "b", "", "400 0 200", ""),
        ]);
        let rigid = &ropes(&rigid_doc)[0];
        assert!(rigid.is_rigid());
        assert_eq!(rigid.sags(), vec![0.0]);
        assert_eq!(rigid.max_sag(), 0.0);
        assert_eq!(rigid.max_sag_with_slack(300.0), 0.0);
        assert_eq!(rigid.pieces(), vec![vec![a, b]]);

        // Unequal Type 1 (4 nodes) from (425, 300, 330) to (425, 685, 300), Slack 150.
        let unequal_doc = doc_of(&[
            node(2, START, "a", "b", "425 300 330", "\t\"Slack\" \"150\"\n\t\"Type\" \"1\"\n"),
            node(3, NODE, "b", "", "425 685 300", ""),
        ]);
        let unequal = &ropes(&unequal_doc)[0];
        assert_eq!(unequal.nodes[0], 4);
        let u_sag = unequal.sags()[0];
        assert!((u_sag - 90.86).abs() < 3.0, "unequal Type 1: {u_sag}");
        let u_strip = &unequal.pieces()[0];
        assert_eq!(u_strip.first().copied(), Some([425.0, 300.0, 330.0]));
        assert_eq!(u_strip.last().copied(), Some([425.0, 685.0, 300.0]));

        // Omitted Slack/Type/Subdiv on 260 u horizontal: native defaults Slack=0, 5 nodes, Subdiv=2.
        let omitted_doc = doc_of(&[
            node(2, START, "a", "b", "0 0 100", ""),
            node(3, NODE, "b", "", "260 0 100", ""),
        ]);
        let omitted = &ropes(&omitted_doc)[0];
        assert_eq!((omitted.slack(), omitted.nodes[0], omitted.subdivs[0]), (0.0, 5, 2));
        let o_sag = omitted.sags()[0];
        assert!((o_sag - 0.64).abs() < 0.35, "omitted keys 260 u: {o_sag}");
    }

    #[test]
    fn no_next_key_does_not_simulate_and_both_classes_match() {
        // Standalone move_rope or keyframe_rope with no NextKey produces no rope/span.
        let lonely = doc_of(&[
            node(2, START, "a", "", "0 0 100", "\t\"Slack\" \"200\"\n\t\"Type\" \"0\"\n"),
            node(3, NODE, "b", "", "100 0 100", "\t\"Slack\" \"200\"\n\t\"Type\" \"0\"\n"),
        ]);
        assert!(ropes(&lonely).is_empty());

        // Tail node without NextKey does not simulate or override the starter's span.
        let mv = doc_of(&[
            node(2, START, "a", "b", "0 0 200", "\t\"Slack\" \"40\"\n\t\"Type\" \"0\"\n"),
            node(3, NODE, "b", "", "400 0 200", "\t\"Slack\" \"500\"\n\t\"Type\" \"2\"\n"),
        ]);
        let kf = doc_of(&[
            node(2, NODE, "a", "b", "0 0 200", "\t\"Slack\" \"40\"\n\t\"Type\" \"0\"\n"),
            node(3, START, "b", "", "400 0 200", "\t\"Slack\" \"500\"\n\t\"Type\" \"2\"\n"),
        ]);
        let rm = &ropes(&mv)[0];
        let rk = &ropes(&kf)[0];
        assert_eq!(rm.spans, vec![(0, 1)]);
        assert_eq!(rm.pieces().len(), 1);
        assert_eq!(rm.sags(), rk.sags());
        assert_eq!(rm.pieces(), rk.pieces());
    }

    #[test]
    fn vertical_coincident_and_extreme_spans_stay_finite() {
        for (a, b, slack) in [
            ([0.0, 0.0, 100.0], [0.0, 0.0, 500.0], 160.0),
            ([0.0, 0.0, 500.0], [0.0, 0.0, 100.0], 160.0),
            ([10.0, 20.0, 30.0], [10.0, 20.0, 30.0], 0.0),
            ([10.0, 20.0, 30.0], [10.0, 20.0, 30.0], 200.0),
            ([0.0, 0.0, 0.0], [1e-5, 0.0, 0.0], 40.0),
            ([0.0, 0.0, 0.0], [1e6, 0.0, 0.0], 1e6),
            ([0.0, 0.0, 100.0], [400.0, 0.0, 100.0], -10000.0),
            ([0.0, 0.0, 100.0], [400.0, 0.0, 100.0], f64::NAN),
        ] {
            let spec = SpanSpec::editor_default(slack);
            let pts = span_with(a, b, spec);
            assert!(pts.len() >= 2);
            assert_eq!(pts.first().copied(), Some(a));
            assert_eq!(pts.last().copied(), Some(b));
            assert!(pts.iter().flatten().all(|v| v.is_finite()), "{a:?}->{b:?} slack={slack}: {pts:?}");
            let s = span_sag(a, b, spec);
            assert!(s.is_finite() && s >= 0.0, "{a:?}->{b:?} slack={slack}: sag={s}");
        }
        // Negative rest clamps to zero cleanly (50 + (-20) - 100 = -70 -> 0).
        assert_eq!(spring_rest(50.0, -20.0, 10), 0.0);
        // C++ integer division toward zero + decimal truncation.
        assert_eq!(spring_rest(400.9, 140.9, 10), 48.0);
    }

    #[test]
    fn multi_span_per_node_parameters_and_foreign_fields() {
        let d = doc_of(&[
            node(2, START, "a", "b", "0 0 200", "\t\"SLACK\" \"160\"\n\t\"TYPE\" \"0\"\n\t\"SUBDIV\" \"2\"\n"),
            node(3, NODE, "b", "c", "400 0 200", "\t\"Slack\" \"160\"\n\t\"Type\" \"2\"\n"),
            node(4, NODE, "c", "d", "800 0 200", "\t\"Slack\" \"140.9\"\n\t\"Type\" \"0\"\n"),
            node(5, NODE, "d", "e", "1200 0 200", "\t\"Slack\" \"-20\"\n\t\"Type\" \"abc\"\n\t\"Subdiv\" \"bad\"\n"),
            node(6, NODE, "e", "", "1600 0 200", "\t\"Slack\" \"999\"\n"),
        ]);
        let r = &ropes(&d)[0];
        assert_eq!(r.spans, vec![(0, 1), (1, 2), (2, 3), (3, 4)]);
        assert_eq!(r.slacks, vec![160.0, 160.0, 140.9, -20.0, 999.0]);
        assert_eq!(r.nodes, vec![10, 2, 10, 10, 5]);
        assert_eq!(r.subdivs, vec![2, 2, 2, 0, 2]);
        let sags = r.sags();
        assert_eq!(sags.len(), 4);
        assert!((sags[0] - 103.62).abs() < 4.0, "span 0 Type 0 Slack 160: {}", sags[0]);
        assert_eq!(sags[1], 0.0, "span 1 rigid Type 2 must stay 0");
        // Decimal 140.9 truncates toward zero to 140 identically to integer 140.
        assert_eq!(sags[2], span_sag([800.0, 0.0, 200.0], [1200.0, 0.0, 200.0], SpanSpec::editor_default(140.0)));
        assert!(sags[3].is_finite() && sags[3] >= 0.0);
        assert_eq!(r.pieces().len(), 4);
        assert_eq!(r.pieces()[1], vec![[400.0, 0.0, 200.0], [800.0, 0.0, 200.0]]);
    }

    #[test]
    fn preview_never_mutates_document() {
        let d = doc_of(&[
            node(2, START, "a", "b", "0 0 200", "\t\"SLACK\" \"-20\"\n\t\"TYPE\" \"0\"\n\t\"parentname\" \"mover\"\n"),
            node(3, NODE, "b", "c", "400 0 200", "\t\"Slack\" \"140.9\"\n"),
            node(4, NODE, "c", "", "660 0 200", ""),
        ]);
        let before_digest = d.digest();
        let rs = ropes(&d);
        assert_eq!(rs.len(), 1);
        let r = &rs[0];
        let _ = r.pieces();
        let _ = r.sags();
        let _ = r.max_sag();
        let _ = r.max_sag_with_slack(200.0);
        let _ = rope_json(r);
        assert!(!d.is_dirty());
        assert_eq!(d.digest(), before_digest);
        assert_eq!(d.get(2).and_then(|e| e.get("Slack")), Some("-20"));
        assert_eq!(d.get(3).and_then(|e| e.get("Slack")), Some("140.9"));
        assert_eq!(d.get(3).and_then(|e| e.get("Type")), None);
        assert_eq!(d.get(4).and_then(|e| e.get("Slack")), None);
    }

    #[test]
    fn shape_cache_is_invariant_and_bounded() {
        let spec = SpanSpec::editor_default(60.0);
        let base_a = [0.0, 0.0, 100.0];
        let base_b = [400.0, 0.0, 100.0];
        let shift = [1234.0, -567.0, 250.0];
        let shifted_a = [base_a[0] + shift[0], base_a[1] + shift[1], base_a[2] + shift[2]];
        let shifted_b = [base_b[0] + shift[0], base_b[1] + shift[1], base_b[2] + shift[2]];
        let p_base = span_with(base_a, base_b, spec);
        let p_shift = span_with(shifted_a, shifted_b, spec);
        assert_eq!(p_base.len(), p_shift.len());
        for (u, v) in p_base.iter().zip(&p_shift) {
            for k in 0..3 {
                assert!((u[k] + shift[k] - v[k]).abs() < 1e-9);
            }
        }
        // Horizontal rotation and reversal share the same 2D shape key and sag.
        let mut local = ShapeCache::default();
        let (_, _, k0) = span_2d_params(base_a, base_b, spec).unwrap();
        let (_, _, k_shift) = span_2d_params(shifted_a, shifted_b, spec).unwrap();
        let (_, _, k_rot) = span_2d_params([0.0, 0.0, 100.0], [0.0, 400.0, 100.0], spec).unwrap();
        let (_, _, k_rev) = span_2d_params(base_b, base_a, spec).unwrap();
        assert_eq!(k0, k_shift);
        assert_eq!(k0, k_rot);
        assert_eq!(k0, k_rev);
        let _ = local.get_or_insert(k0, || compute_shape_2d(400.0, 0.0, 60, 10, 2, SETTLE_STEPS, DAMP));
        let _ = local.get_or_insert(k_shift, || panic!("translated span should hit cache"));
        let _ = local.get_or_insert(k_rot, || panic!("rotated span should hit cache"));
        let _ = local.get_or_insert(k_rev, || panic!("reversed horizontal span should hit cache"));
        assert_eq!((local.misses, local.hits), (1, 3));
        // Unequal heights with reversed endpoints keep distinct signed dz keys.
        let (_, _, k_down) = span_2d_params([0.0, 0.0, 330.0], [385.0, 0.0, 300.0], SpanSpec { slack: 150.0, nodes: 4, subdiv: 2 }).unwrap();
        let (_, _, k_up) = span_2d_params([385.0, 0.0, 300.0], [0.0, 0.0, 330.0], SpanSpec { slack: 150.0, nodes: 4, subdiv: 2 }).unwrap();
        assert_ne!(k_down, k_up);
        // Bounding evicts oldest entries cleanly without exceeding MAX_CACHE_ENTRIES.
        for i in 0..(MAX_CACHE_ENTRIES + 32) {
            let k = SpanShapeKey { horiz: (100.0 + i as f64).to_bits(), dz: 0.0f64.to_bits(), slack: 0, nodes: 5, subdiv: 2 };
            let _ = local.get_or_insert(k, || CachedShape { pts: vec![[0.0, 0.0], [100.0, 0.0]], sag: 0.0 });
        }
        assert!(local.map.len() <= MAX_CACHE_ENTRIES);
        local.clear();
        assert!(local.map.is_empty());
    }

    fn node(id: u32, class: &str, name: &str, next: &str, at: &str, more: &str) -> String {
        let next = if next.is_empty() { String::new() } else { format!("\t\"NextKey\" \"{next}\"\n") };
        format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n{next}\t\"origin\" \"{at}\"\n{more}}}\n")
    }

    fn doc_of(ents: &[String]) -> Doc {
        Doc::from_text("t.vmf".into(), format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{}", ents.concat())).unwrap()
    }

    #[test]
    fn odd_chains_are_shown_as_they_are() {
        // a ring: no start, every node drawn, closed
        let ring = doc_of(&[node(2, START, "a", "b", "0 0 0", ""), node(3, NODE, "b", "c", "100 0 0", ""), node(4, NODE, "c", "a", "100 100 0", "")]);
        let r = ropes(&ring);
        assert_eq!(r.len(), 1);
        assert!(r[0].odd && r[0].ids.len() == 3 && r[0].spans.len() == 3, "{:?}", r[0]);
        // a node named by two
        let fork = doc_of(&[node(2, START, "a", "c", "0 0 0", ""), node(3, START, "b", "c", "0 100 0", ""), node(4, NODE, "c", "", "100 0 0", "")]);
        let r = ropes(&fork);
        assert!(r.len() == 1 && r[0].odd && r[0].spans.len() == 2, "{r:?}");
        // one name on two nodes
        let twice = doc_of(&[node(2, START, "a", "b", "0 0 0", ""), node(3, NODE, "b", "", "100 0 0", ""), node(4, NODE, "b", "", "0 100 0", "")]);
        let r = ropes(&twice);
        assert!(r.len() == 1 && r[0].odd && r[0].ids.len() == 3, "{r:?}");
        // a plain chain is not odd
        assert!(!ropes(&map(""))[0].odd);
    }

    #[test]
    fn a_brush_thing_from_the_file_holds_its_ends() {
        // a door read from a file has no origin key: it is where its blocks are
        let side = |id: u32, p: &str| format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{id}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t}}\n");
        let planes = [
            "(0 0 100) (0 10 100) (10 10 100)",
            "(0 10 0) (0 0 0) (10 0 0)",
            "(0 0 0) (0 10 0) (0 10 100)",
            "(10 10 0) (10 0 0) (10 0 100)",
            "(10 0 0) (0 0 0) (0 0 100)",
            "(0 10 0) (10 10 0) (10 10 100)",
        ];
        let sides: String = planes.iter().enumerate().map(|(i, p)| side(30 + i as u32, p)).collect();
        let door = format!("entity\n{{\n\t\"id\" \"8\"\n\t\"classname\" \"func_door\"\n\t\"targetname\" \"door\"\n\tsolid\n\t{{\n\t\t\"id\" \"20\"\n{sides}\t}}\n}}\n");
        let d = doc_of(&[door, node(2, START, "a", "b", "5 5 100", "\t\"rh_rope_on\" \"8 0 0 50\"\n\t\"parentname\" \"door\"\n"), node(3, NODE, "b", "", "300 0 100", "")]);
        let a = anchor(&d, 8).unwrap();
        assert!((0..3).all(|k| a[k] > 0.0 && a[k] < [10.0, 10.0, 100.0][k]), "{a:?}");
        assert_eq!(ropes(&d)[0].on[0], Some(8));
    }

    #[test]
    fn a_copy_hangs_on_the_copied_thing() {
        let d = doc_of(&[
            node(2, START, "a", "b", "0 0 100", "\t\"rh_rope_on\" \"8 0 0 4\"\n\t\"parentname\" \"door\"\n"),
            node(3, NODE, "b", "", "100 0 100", "\t\"rh_rope_on\" \"9 0 0 4\"\n"),
        ]);
        let mut st: Vec<(u64, Option<Ent>)> = [2u64, 3].iter().map(|i| (*i + 100, d.get(*i).cloned())).collect();
        let mut things = HashMap::new();
        things.insert(8, Copied { id: 58, was: Some("door".into()), name: Some("door_2".into()) });
        copied(&d, &mut st, &things);
        let e = |i: usize| st[i].1.as_ref().unwrap();
        assert_eq!(e(0).get(ON_KEY), Some("58 0 0 4"));
        assert_eq!(e(0).get("parentname"), Some("door_2"));
        // the other end's thing was not copied: that end hangs free
        assert_eq!((e(1).get(ON_KEY), e(1).get("parentname")), (None, None));
    }

    #[test]
    fn copies_point_at_each_other() {
        let d = map("");
        let mut st: Vec<(u64, Option<Ent>)> = [2u64, 4, 6].iter().map(|i| (*i + 100, d.get(*i).cloned())).collect();
        copied(&d, &mut st, &HashMap::new());
        let n: Vec<String> = st.iter().map(|(_, e)| e.as_ref().unwrap().get("targetname").unwrap().to_string()).collect();
        assert!(n.iter().all(|x| !["a", "b", "c"].contains(&x.as_str())), "{n:?}");
        let e = |i: usize| st[i].1.as_ref().unwrap();
        assert_eq!(e(0).get("NextKey"), Some(n[1].as_str()));
        assert_eq!(e(1).get("NextKey"), Some(n[2].as_str()));
        assert_eq!(e(2).get("NextKey"), None);
    }

    fn prop(id: u32, class: &str, at: &str, more: &str) -> String {
        format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"angles\" \"0 90 0\"\n\t\"model\" \"models/woodenboat.mdl\"\n\t\"origin\" \"{at}\"\n{more}}}\n")
    }

    fn edit_world(doc: Doc) -> World {
        let mut world = World::new();
        let bvh = Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
            unrecorded: None,
            forget: Vec::new(),
            recorded: Default::default(),
            opened_recorded: None,
        });
        world.init_resource::<crate::editor::Selection>();
        world.init_resource::<crate::editor::Ents>();
        world.init_resource::<crate::editor::ViewState>();
        world.init_resource::<crate::editor::History>();
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::brushes::BrushView>();
        world.init_resource::<crate::tools::Groups>();
        world
    }

    fn node_on(world: &World, thing: u64) -> Ent {
        let doc = &world.resource::<Editor>().doc;
        doc.points().find(|(_, e)| is_node(e) && on_of(e).is_some_and(|(t, _)| t == thing)).map(|(_, e)| e.clone()).unwrap()
    }

    #[test]
    fn a_rope_on_still_things_leaves_them_untouched() {
        let boat = prop(8, "prop_dynamic", "0 0 0", "\t\"DefaultAnim\" \"\"\n\t\"RandomAnimation\" \"0\"\n");
        let ring = prop(9, "prop_dynamic_override", "200 0 0", "\t\"rh_still\" \"1\"\n\t\"RandomAnimation\" \"0\"\n");
        let rock = prop(10, "prop_static", "400 0 0", "");
        let mut world = edit_world(doc_of(&[boat, ring, rock]));
        let before: Vec<Ent> = [8, 9, 10].iter().map(|i| world.resource::<Editor>().doc.get(*i).cloned().unwrap()).collect();
        make(&mut world, &[[10.0, 0.0, 40.0], [200.0, 0.0, 10.0], [400.0, 0.0, 30.0]], "rope", &[Some(8), Some(9), Some(10)], None).unwrap();
        let doc = &world.resource::<Editor>().doc;
        for (i, id) in [8u64, 9, 10].iter().enumerate() {
            assert_eq!(doc.get(*id), Some(&before[i]), "thing {id} changed");
        }
        assert!(crate::things::is_still_override(doc.get(9).unwrap()));
        for id in [8, 9, 10] {
            let n = node_on(&world, id);
            assert_eq!(n.get("parentname"), None, "end on {id}");
        }
    }

    #[test]
    fn an_end_is_parented_only_to_its_own_moving_thing() {
        let a = prop(8, "prop_physics", "0 0 0", "");
        let b = prop(9, "prop_physics", "300 0 0", "");
        let still = prop(10, "prop_dynamic", "600 0 0", "");
        let riding = prop(11, "prop_dynamic", "900 0 0", "\t\"targetname\" \"boat\"\n\t\"parentname\" \"train\"\n");
        let mut world = edit_world(doc_of(&[a, b, still, riding]));
        let pts = [[0.0, 0.0, 40.0], [300.0, 0.0, 40.0], [600.0, 0.0, 40.0], [900.0, 0.0, 40.0]];
        make(&mut world, &pts, "rope", &[Some(8), Some(9), Some(10), Some(11)], None).unwrap();
        let doc = &world.resource::<Editor>().doc;
        let name = |id: u64| doc.get(id).and_then(|e| e.get("targetname")).map(str::to_string);
        let (na, nb) = (name(8).unwrap(), name(9).unwrap());
        // both named in one edit, and not alike: a shared name would parent one end to the other thing
        assert_ne!(na.to_ascii_lowercase(), nb.to_ascii_lowercase());
        assert_eq!(node_on(&world, 8).get("parentname"), Some(na.as_str()));
        assert_eq!(node_on(&world, 9).get("parentname"), Some(nb.as_str()));
        assert_eq!(name(10), None);
        assert_eq!(node_on(&world, 10).get("parentname"), None);
        assert_eq!(node_on(&world, 11).get("parentname"), Some("boat"));
    }

    /// The boat of the report: a prop_dynamic named only by the rope, a stationary ring given the same name in
    /// the same edit, and both ends parented to that name.
    fn named_by_rope() -> Doc {
        doc_of(&[
            prop(8, "prop_dynamic", "0 0 0", "\t\"DefaultAnim\" \"\"\n\t\"RandomAnimation\" \"0\"\n\t\"spawnflags\" \"0\"\n\t\"rh_name\" \"Модель 1\"\n\t\"targetname\" \"model_1\"\n"),
            prop(9, "prop_dynamic_override", "200 0 0", "\t\"RandomAnimation\" \"0\"\n\t\"spawnflags\" \"0\"\n\t\"rh_still\" \"1\"\n\t\"rh_name\" \"Модель 1\"\n\t\"targetname\" \"model_1\"\n"),
            node(2, START, "verevka_2", "verevka_2_2", "10 0 40", "\t\"rh_rope_on\" \"8 10 0 40\"\n\t\"parentname\" \"model_1\"\n"),
            node(3, NODE, "verevka_2_2", "", "200 0 10", "\t\"rh_rope_on\" \"9 0 0 10\"\n\t\"parentname\" \"model_1\"\n"),
        ])
    }

    fn boat_info() -> crate::scene::ModelInfo {
        crate::scene::ModelInfo {
            ok: true,
            static_prop: false,
            physics_only: false,
            pose_preview: crate::model::PosePreview::Matched,
            skins: 1,
            min: Vec3::splat(-1.0),
            max: Vec3::splat(1.0),
            rest_lift: 0.0,
            tris: 1,
            lods: 1,
            card_share: 0.0,
            error: None,
            textures: vec![],
            part_tex: vec![],
        }
    }

    #[test]
    fn a_name_only_ropes_use_is_found_and_a_real_one_is_kept() {
        let d = named_by_rope();
        assert_eq!(rope_only_name(&d, 8).as_deref(), Some("model_1"));
        assert_eq!(rope_only_name(&d, 9).as_deref(), Some("model_1"));
        // a wire to it, or no rope at all: the name is the map's
        let relay = "entity\n{\n\t\"id\" \"12\"\n\t\"classname\" \"logic_relay\"\n\t\"origin\" \"0 0 0\"\n\tconnections\n\t{\n\t\t\"OnTrigger\" \"model_1,Kill,,0,-1\"\n\t}\n}\n";
        let wired = doc_of(&[prop(8, "prop_dynamic", "0 0 0", "\t\"targetname\" \"model_1\"\n"), node(2, START, "a", "b", "0 0 40", "\t\"rh_rope_on\" \"8 0 0 40\"\n"), node(3, NODE, "b", "", "90 0 40", ""), relay.to_string()]);
        assert_eq!(rope_only_name(&wired, 8), None);
        let lone = doc_of(&[prop(8, "prop_dynamic", "0 0 0", "\t\"targetname\" \"model_1\"\n")]);
        assert_eq!(rope_only_name(&lone, 8), None);
    }

    #[test]
    fn a_roped_model_switches_to_still_and_keeps_its_ropes() {
        let mut world = edit_world(named_by_rope());
        let boat = world.resource::<Editor>().doc.get(8).cloned().unwrap();
        let rope_name = rope_only_name(&world.resource::<Editor>().doc, 8).is_some();
        assert_eq!(crate::things::still_conflict(&boat), Some(crate::things::StillConflict::Named));
        assert_eq!(crate::things::still_conflict_for(&boat, rope_name), None);
        let plan = crate::things::model_kind_plan_for(&boat, rope_name, &boat_info(), Some(true), 0).unwrap();
        assert_eq!(plan.class, "prop_dynamic_override");
        let mut e = boat.clone();
        e.set("classname", plan.class.clone());
        for (k, v) in plan.kv.unwrap() {
            match v {
                serde_json::Value::Null => e.remove(&k),
                v => e.set(&k, v.as_str().unwrap().to_string()),
            }
        }
        crate::editor::apply(&mut world, "Свойства", vec![(8, Some(e))]).unwrap();
        world.run_system_once(follow).unwrap();
        let doc = &world.resource::<Editor>().doc;
        let now = doc.get(8).unwrap();
        assert!(crate::things::is_still_override(now), "{now:?}");
        assert_eq!((now.get("angles"), now.get("origin")), (Some("0 90 0"), Some("0 0 0")));
        for (id, on) in [(2u64, 8u64), (3, 9)] {
            let n = doc.get(id).unwrap();
            assert_eq!(on_of(n).map(|o| o.0), Some(on), "the end stays on its thing");
            assert_eq!(n.get("parentname"), None, "a still thing is no parent");
        }
        assert_eq!(ropes(doc)[0].pts[0], [10.0, 0.0, 40.0]);
        // the ring the same edit once named can come back to «Неподвижная» the same way
        assert_eq!(rope_only_name(doc, 9).as_deref(), Some("model_1"));
        // one undo step takes the switch and the ends back together
        crate::editor::undo(&mut world, false);
        let doc = &world.resource::<Editor>().doc;
        assert_eq!(doc.get(3).unwrap().get("parentname"), Some("model_1"));
        assert_eq!(doc.get(8).unwrap().class(), "prop_dynamic");
    }

    #[test]
    fn what_moves_in_the_game() {
        let h = |kv: &[(&str, &str)]| Head { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), conn: String::new() };
        assert!(moves(&h(&[("classname", "prop_physics")])));
        assert!(moves(&h(&[("classname", "func_door")])));
        assert!(!moves(&h(&[("classname", "prop_static")])));
        assert!(!moves(&h(&[("classname", "prop_dynamic")])));
        assert!(!moves(&h(&[("classname", "prop_dynamic_override"), ("rh_still", "1")])));
        assert!(moves(&h(&[("classname", "prop_dynamic"), ("parentname", "cart")])));
    }
}
