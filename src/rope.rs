//! «Верёвка»: a rope, wire, chain or steel cable hung between points. In the map it is a chain of the engine's
//! rope entities — move_rope at the first point, keyframe_rope at each next one, each naming the next in
//! `NextKey` — and the rope between two nodes takes the first node's sag, width and material. The editor never
//! shows the nodes: a rope is one thing, read from any map the same way and drawn as the game hangs it.
//!
//! An end put on a thing remembers which thing and where on it (`rh_rope_on`); when the thing moves the end
//! follows in the same undo step. On a thing that moves in the game (a door, a lift) the end is also parented
//! to it, so the rope goes along in the game.

use std::collections::{HashMap, HashSet};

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
    "prop_dynamic", "prop_dynamic_override", "prop_physics", "prop_physics_multiplayer", "prop_door_rotating",
];

pub fn is_node(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case(START) || e.class().eq_ignore_ascii_case(NODE)
}

/// One rope: its nodes in order and what they say.
#[derive(Clone, Debug, PartialEq)]
pub struct Rope {
    pub ids: Vec<u64>,
    pub pts: Vec<[f64; 3]>,
    /// The sag of the span that starts at each node, in engine units of extra length.
    pub slacks: Vec<f64>,
    pub width: f64,
    pub material: String,
    pub wind: bool,
    /// Made here: carries the kind.
    pub ours: bool,
    /// The thing each node is put on.
    pub on: Vec<Option<u64>>,
}

impl Rope {
    pub fn slack(&self) -> f64 {
        self.slacks.first().copied().unwrap_or(25.0)
    }

    pub fn kind(&self) -> Option<&'static Kind> {
        kind_of_material(&self.material)
    }

    pub fn length(&self) -> f64 {
        self.pts.windows(2).map(|w| dist(w[0], w[1])).sum()
    }
}

fn num(e: &Ent, k: &str, or: f64) -> f64 {
    e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(or)
}

fn origin(e: &Ent) -> [f64; 3] {
    e.vec3("origin").map_or([0.0; 3], |o| [o[0] as f64, o[1] as f64, o[2] as f64])
}

pub fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn on_of(e: &Ent) -> Option<(u64, [f64; 3])> {
    let v: Vec<f64> = e.get(ON_KEY)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 4).then(|| (v[0] as u64, [v[1], v[2], v[3]]))
}

/// Every rope of the map: chains from a node nobody names as next, two nodes or more.
pub fn ropes(doc: &Doc) -> Vec<Rope> {
    let nodes: Vec<(u64, &Ent)> = doc.points().filter(|(_, e)| is_node(e)).collect();
    if nodes.is_empty() {
        return Vec::new();
    }
    let mut by_name: HashMap<String, u64> = HashMap::new();
    for (id, e) in &nodes {
        if let Some(n) = e.get("targetname").filter(|n| !n.is_empty()) {
            by_name.entry(n.to_ascii_lowercase()).or_insert(*id);
        }
    }
    let ent: HashMap<u64, &Ent> = nodes.iter().copied().collect();
    let next = |e: &Ent| e.get("NextKey").filter(|n| !n.is_empty()).and_then(|n| by_name.get(&n.to_ascii_lowercase()).copied());
    let named: HashSet<u64> = nodes.iter().filter_map(|(_, e)| next(e)).collect();
    let mut starts: Vec<u64> = nodes.iter().filter(|(id, _)| !named.contains(id)).map(|(id, _)| *id).collect();
    starts.sort_unstable();
    let mut out = Vec::new();
    let mut seen: HashSet<u64> = HashSet::new();
    for s in starts {
        let mut ids = vec![s];
        seen.insert(s);
        let mut cur = s;
        while let Some(n) = next(ent[&cur]).filter(|n| !seen.contains(n)) {
            ids.push(n);
            seen.insert(n);
            cur = n;
        }
        if ids.len() < 2 {
            continue;
        }
        let first = ent[&ids[0]];
        out.push(Rope {
            pts: ids.iter().map(|i| origin(ent[i])).collect(),
            slacks: ids.iter().map(|i| num(ent[i], "Slack", 25.0)).collect(),
            width: num(first, "Width", 2.0),
            material: first.get("RopeMaterial").unwrap_or("cable/cable.vmt").to_string(),
            wind: num(first, "NoWind", 0.0) == 0.0,
            ours: first.get(MARK).is_some(),
            on: ids.iter().map(|i| on_of(ent[i]).map(|o| o.0)).collect(),
            ids,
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

/// How deep a span of straight length `d` with `slack` extra length hangs in the middle: a parabola of that length.
pub fn sag_depth(d: f64, slack: f64) -> f64 {
    (3.0 * d.max(1.0) * slack.max(0.0) / 8.0).sqrt()
}

/// Points along one span as it hangs.
pub fn span(a: [f64; 3], b: [f64; 3], slack: f64) -> Vec<[f64; 3]> {
    let d = dist(a, b);
    let h = sag_depth(d, slack);
    // even, so the lowest point is one of them
    let n = ((d / 24.0).ceil() as usize).clamp(6, 32).next_multiple_of(2);
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64;
            let drop = 4.0 * h * t * (1.0 - t);
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t - drop]
        })
        .collect()
}

/// The whole rope as it hangs, every span after the other.
pub fn curve(pts: &[[f64; 3]], slacks: &[f64]) -> Vec<[f64; 3]> {
    let mut out: Vec<[f64; 3]> = Vec::new();
    for (i, w) in pts.windows(2).enumerate() {
        let s = span(w[0], w[1], slacks.get(i).copied().unwrap_or(25.0));
        out.extend(if out.is_empty() { &s[..] } else { &s[1..] });
    }
    out
}

/// What a node's place is measured from on the thing it is put on: a thing's origin, a brush thing's middle.
pub fn anchor(doc: &Doc, id: u64) -> Option<[f64; 3]> {
    if let Some(e) = doc.get(id) {
        return e.vec3("origin").map(|o| [o[0] as f64, o[1] as f64, o[2] as f64]);
    }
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
    (n > 0.0).then(|| sum.map(|s| s / n))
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

fn put_on(doc: &Doc, node: &mut Ent, at: [f64; 3], on: Option<u64>, things: &mut OnThings) {
    let Some(tid) = on.filter(|t| doc.get(*t).is_some_and(|e| !is_node(e)) || doc.is_brush_ent(*t)) else {
        node.remove(ON_KEY);
        node.remove("parentname");
        return;
    };
    let Some(a) = anchor(doc, tid) else {
        node.remove(ON_KEY);
        return;
    };
    node.set(ON_KEY, format!("{tid} {} {} {}", fmtn(at[0] - a[0]), fmtn(at[1] - a[1]), fmtn(at[2] - a[2])));
    let class = doc.head(tid).map(|h| h.class().to_ascii_lowercase()).unwrap_or_default();
    if !MOVING.contains(&class.as_str()) {
        node.remove("parentname");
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
            let n = crate::mech::ensure_name(doc, tid, &mut h);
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
pub fn make(world: &mut World, pts: &[[f64; 3]], key: &str, on: &[Option<u64>]) -> ActionResult {
    if pts.len() < 2 {
        return Err("нужны две точки: где верёвка начинается и где кончается".into());
    }
    if pts.windows(2).any(|w| dist(w[0], w[1]) < 4.0) {
        return Err("две точки верёвки почти в одном месте".into());
    }
    let k = kind(key).ok_or("вид: rope, wire, chain, cable")?;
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
            if i + 1 < pts.len() {
                e.set("NextKey", tn[i + 1].clone());
            }
            if i == 0 {
                e.set(MARK, k.key);
                e.set(crate::mech::NAME_KEY, plain.clone());
            }
            put_on(doc, &mut e, *p, on.get(i).copied().flatten(), &mut things);
            nodes.push((ids[i], Some(e)));
        }
        (nodes, things, ids)
    };
    apply(world, "Верёвка", nodes, things)?;
    world.resource_mut::<crate::editor::Selection>().ids = start.iter().copied().collect();
    Ok(json!({"rope": start[0], "ids": start}))
}

/// The rope's numbers changed on every node: sag, width, kind, wind. Nothing else of the chain is touched.
pub fn set(world: &mut World, id: u64, slack: Option<f64>, width: Option<f64>, key: Option<&str>, wind: Option<bool>) -> ActionResult {
    let (nodes, start) = {
        let ed = world.resource::<Editor>();
        let r = rope_of(&ed.doc, id).ok_or("это не верёвка")?;
        let k = key.map(|k| kind(k).ok_or("вид: rope, wire, chain, cable")).transpose()?;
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
    let (nodes, things, ids) = {
        let mut ed = world.resource_mut::<Editor>();
        let r = rope_of(&ed.doc, id).ok_or("это не верёвка")?;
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
                put_on(doc, &mut e, *p, now_on, &mut things);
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
        "sag": r.pts.windows(2).zip(&r.slacks).map(|(w, s)| sag_depth(dist(w[0], w[1]), *s)).collect::<Vec<_>>(),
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

/// Copies of rope nodes get names of their own and point at each other; a copy hangs free of the things the
/// original was on.
pub fn copied(doc: &Doc, states: &mut [(u64, Option<Ent>)]) {
    let mut names = crate::mech::Names::of(doc);
    let mut map: HashMap<String, String> = HashMap::new();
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
        e.remove(ON_KEY);
        e.remove("parentname");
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

/// Ends on a thing that moved go after it. Joined to the step that moved the thing.
pub fn follow(world: &mut World, mut seen: Local<u64>) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if ed.revision == *seen {
        return;
    }
    let mut fix = Vec::new();
    for (id, e) in ed.doc.points().filter(|(_, e)| is_node(e)) {
        let Some((tid, d)) = on_of(e) else { continue };
        let Some(a) = anchor(&ed.doc, tid) else { continue };
        let want = [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
        if dist(origin(e), want) > 0.5 {
            let mut n = e.clone();
            n.set("origin", fmt3(want));
            fix.push((id, Some(n)));
        }
    }
    if !fix.is_empty() {
        let _ = crate::editor::join_states(world, fix);
    }
    *seen = world.resource::<Editor>().revision;
}

// ------------------------------------------------------------------------------------------------ drawing

/// The ropes as drawn: one mesh per material, and each rope's curve for picking and handles.
#[derive(Resource, Default)]
pub struct Drawn {
    rev: u64,
    parts: Vec<Entity>,
    pub ropes: Vec<Rope>,
    pub curves: Vec<Vec<[f64; 3]>>,
    /// Ropes shown, built at `rev`; rebuild time in ms, for the perf check.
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
    let rev = ed.revision + 1;
    if world.resource::<Drawn>().rev == rev {
        return;
    }
    let t0 = std::time::Instant::now();
    let hidden = world.resource::<crate::editor::ViewState>().hidden.clone();
    let ropes: Vec<Rope> = ropes(&world.resource::<Editor>().doc).into_iter().filter(|r| !r.ids.iter().any(|i| hidden.contains(i))).collect();
    let curves: Vec<Vec<[f64; 3]>> = ropes.iter().map(|r| curve(&r.pts, &r.slacks)).collect();
    let old = std::mem::take(&mut world.resource_mut::<Drawn>().parts);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    let mut by_mat: HashMap<String, crate::scene::MeshCpu> = HashMap::new();
    for (r, c) in ropes.iter().zip(&curves) {
        let m = crate::vfs::normalize(r.material.trim().trim_end_matches(".vmt"));
        let mesh = by_mat.entry(m).or_insert_with(|| crate::scene::MeshCpu { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), color: None, idx: Vec::new() });
        tube(c, r.width, mesh);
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
    d.ropes = ropes;
    d.curves = curves;
    d.rev = rev;
    d.build_ms = t0.elapsed().as_secs_f32() * 1000.0;
}

pub fn add(app: &mut App) {
    app.init_resource::<Drawn>().add_systems(Update, (follow, refresh).chain().after(crate::actions::run_actions));
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn it_hangs_by_its_slack() {
        let s = span([0.0, 0.0, 100.0], [200.0, 0.0, 100.0], 50.0);
        let low = s.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        let h = sag_depth(200.0, 50.0);
        assert!((100.0 - low - h).abs() < 0.5, "{low} {h}");
        // the parabola's length is the straight length and the slack
        let len: f64 = s.windows(2).map(|w| dist(w[0], w[1])).sum();
        assert!((len - 250.0).abs() < 10.0, "{len}");
        assert_eq!(span([0.0; 3], [100.0, 0.0, 0.0], 0.0).iter().map(|p| p[2]).fold(0.0, f64::min), 0.0);
    }

    #[test]
    fn copies_point_at_each_other() {
        let d = map("");
        let mut st: Vec<(u64, Option<Ent>)> = [2u64, 4, 6].iter().map(|i| (*i + 100, d.get(*i).cloned())).collect();
        copied(&d, &mut st);
        let n: Vec<String> = st.iter().map(|(_, e)| e.as_ref().unwrap().get("targetname").unwrap().to_string()).collect();
        assert!(n.iter().all(|x| !["a", "b", "c"].contains(&x.as_str())), "{n:?}");
        let e = |i: usize| st[i].1.as_ref().unwrap();
        assert_eq!(e(0).get("NextKey"), Some(n[1].as_str()));
        assert_eq!(e(1).get("NextKey"), Some(n[2].as_str()));
        assert_eq!(e(2).get("NextKey"), None);
    }
}
