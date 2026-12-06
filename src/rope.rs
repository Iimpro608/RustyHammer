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
    /// The spans drawn, as indices into `ids`: each node to the next for a plain chain.
    pub spans: Vec<(usize, usize)>,
    /// Not one plain chain (a name twice, a node named by two, a ring): shown as it is, never rewritten.
    pub odd: bool,
}

/// What the card says of a rope that is shown but not edited.
pub const ODD_NOTE: &str = "Эту верёвку сделали в другом редакторе необычным способом — здесь её можно только посмотреть.";

impl Rope {
    pub fn slack(&self) -> f64 {
        self.slacks.first().copied().unwrap_or(25.0)
    }

    pub fn kind(&self) -> Option<&'static Kind> {
        kind_of_material(&self.material)
    }

    pub fn length(&self) -> f64 {
        self.spans.iter().map(|(a, b)| dist(self.pts[*a], self.pts[*b])).fold(0.0, |a, b| a + b)
    }

    /// How low each span hangs in its middle.
    pub fn sags(&self) -> Vec<f64> {
        self.spans.iter().map(|(a, b)| sag_depth(dist(self.pts[*a], self.pts[*b]), self.slacks[*a])).collect()
    }

    /// The rope as it hangs: one line for a plain chain, a line a span otherwise.
    pub fn pieces(&self) -> Vec<Vec<[f64; 3]>> {
        if self.odd {
            self.spans.iter().map(|(a, b)| span(self.pts[*a], self.pts[*b], self.slacks[*a])).collect()
        } else {
            vec![curve(&self.pts, &self.slacks)]
        }
    }
}

fn num(e: &Ent, k: &str, or: f64) -> f64 {
    e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(or)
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
            slacks: order.iter().map(|i| num(nodes[*i].1, "Slack", 25.0)).collect(),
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

fn put_on(doc: &Doc, node: &mut Ent, at: [f64; 3], on: Option<u64>, things: &mut OnThings) {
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
    let class = doc.head(tid).map(|h| h.class().to_ascii_lowercase()).unwrap_or_default();
    if !MOVING.contains(&class.as_str()) {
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
            put_on(doc, &mut e, *p, on.get(i).copied().flatten(), &mut things);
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
    let moving = h.as_ref().is_some_and(|h| MOVING.contains(&h.class().to_ascii_lowercase().as_str()));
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
                let moving = h.as_ref().is_some_and(|h| MOVING.contains(&h.class().to_ascii_lowercase().as_str()));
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

/// The ropes as drawn: one mesh per material, and each rope's curve for picking and handles.
#[derive(Resource, Default)]
pub struct Drawn {
    rev: u64,
    parts: Vec<Entity>,
    pub ropes: Vec<Rope>,
    /// Each rope's lines as it hangs (one for a plain chain, one a span otherwise).
    pub curves: Vec<Vec<Vec<[f64; 3]>>>,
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
    let curves: Vec<Vec<Vec<[f64; 3]>>> = ropes.iter().map(Rope::pieces).collect();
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
}
