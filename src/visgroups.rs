//! Hammer's visgroups as switches in «Слои». The `visgroups` block and the `editor { "visgroupid" }` lines
//! stay in the file as they are; turning a group off only hides its things in the view, like the eye in Hammer.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::editor::{Editor, ViewState};

#[derive(Clone, Debug, Default)]
pub struct Group {
    pub id: u64,
    pub name: String,
    pub color: [u8; 3],
    pub parent: Option<u64>,
    pub depth: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Tree {
    /// In file order, parents before their children.
    pub groups: Vec<Group>,
    pub ents: BTreeMap<u64, BTreeSet<u64>>,
    pub solids: BTreeMap<u64, BTreeSet<u64>>,
}

fn kv(t: &str) -> Option<(&str, &str)> {
    let r = t.strip_prefix('"')?;
    let ke = r.find('"')?;
    let rest = r[ke + 1..].trim_start().strip_prefix('"')?;
    Some((&r[..ke], &rest[..rest.rfind('"')?]))
}

struct Frame {
    name: String,
    id: Option<u64>,
    group: Option<usize>,
    solids: Vec<u64>,
    vis: Vec<u64>,
}

/// Groups and members as Hammer writes them; hidden-wrapped things count as well.
pub fn scan(text: &str) -> Tree {
    let mut t = Tree::default();
    let mut stack: Vec<Frame> = Vec::new();
    let mut pending = String::new();
    for line in text.lines() {
        let s = line.trim();
        if s == "{" {
            let name = std::mem::take(&mut pending);
            let mut group = None;
            if name == "visgroup" && stack.first().is_some_and(|f| f.name == "visgroups") {
                let parent = stack.iter().rev().find_map(|f| f.group);
                let depth = stack.iter().filter(|f| f.group.is_some()).count();
                t.groups.push(Group { parent: parent.map(|p| p as u64), depth, ..Default::default() });
                group = Some(t.groups.len() - 1);
            }
            stack.push(Frame { name, id: None, group, solids: Vec::new(), vis: Vec::new() });
            continue;
        }
        if s == "}" {
            let Some(f) = stack.pop() else { continue };
            match f.name.as_str() {
                "solid" => {
                    if let (Some(id), Some(owner)) = (f.id, stack.iter_mut().rev().find(|p| p.name == "entity")) {
                        owner.solids.push(id);
                    }
                }
                // a brush entity counts by its brushes
                "entity" if !f.solids.is_empty() => {
                    for vg in &f.vis {
                        t.solids.entry(*vg).or_default().extend(f.solids.iter().copied());
                        if let (Some(set), Some(id)) = (t.ents.get_mut(vg), f.id) {
                            set.remove(&id);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let Some((k, v)) = kv(s) else {
            if !s.is_empty() {
                pending = s.to_string();
            }
            continue;
        };
        let Some(top) = stack.last_mut() else { continue };
        if let Some(g) = top.group {
            match k {
                "visgroupid" => t.groups[g].id = v.parse().unwrap_or(0),
                "name" => t.groups[g].name = v.to_string(),
                "color" => {
                    let c: Vec<u8> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                    if c.len() == 3 {
                        t.groups[g].color = [c[0], c[1], c[2]];
                    }
                }
                _ => {}
            }
            continue;
        }
        if k == "id" && top.id.is_none() {
            top.id = v.parse().ok();
            continue;
        }
        if k == "visgroupid" && top.name == "editor" {
            let Ok(vg) = v.parse::<u64>() else { continue };
            let n = stack.len();
            if n < 2 {
                continue;
            }
            let owner = &mut stack[n - 2];
            match (owner.name.as_str(), owner.id) {
                ("solid", Some(id)) => {
                    t.solids.entry(vg).or_default().insert(id);
                }
                ("entity", Some(id)) => {
                    t.ents.entry(vg).or_default().insert(id);
                    owner.vis.push(vg);
                }
                _ => {}
            }
        }
    }
    // parents were stored as indices while reading
    let ids: Vec<u64> = t.groups.iter().map(|g| g.id).collect();
    for g in &mut t.groups {
        g.parent = g.parent.map(|i| ids[i as usize]);
    }
    t
}

impl Tree {
    /// The group and every group under it.
    fn family(&self, id: u64) -> BTreeSet<u64> {
        let mut out = BTreeSet::from([id]);
        loop {
            let n = out.len();
            for g in &self.groups {
                if g.parent.is_some_and(|p| out.contains(&p)) {
                    out.insert(g.id);
                }
            }
            if out.len() == n {
                return out;
            }
        }
    }

    /// Parents of a group, the topmost first.
    fn ancestors(&self, id: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut at = self.groups.iter().find(|g| g.id == id).and_then(|g| g.parent);
        while let Some(p) = at {
            if out.contains(&p) {
                break;
            }
            out.push(p);
            at = self.groups.iter().find(|g| g.id == p).and_then(|g| g.parent);
        }
        out.reverse();
        out
    }

    fn members(&self, id: u64) -> (BTreeSet<u64>, BTreeSet<u64>) {
        let (mut e, mut s) = (BTreeSet::new(), BTreeSet::new());
        for g in self.family(id) {
            e.extend(self.ents.get(&g).into_iter().flatten().copied());
            s.extend(self.solids.get(&g).into_iter().flatten().copied());
        }
        (e, s)
    }
}

#[derive(Resource, Default)]
pub struct Visgroups {
    epoch: u64,
    path: std::path::PathBuf,
    pub tree: Tree,
    pub off: BTreeSet<u64>,
    hid_e: BTreeSet<u64>,
    hid_s: BTreeSet<u64>,
}

/// One row of the «Слои» list, for the menu that only sees a snapshot.
#[derive(Clone)]
pub struct Row {
    pub id: u64,
    pub name: String,
    pub depth: usize,
    pub on: bool,
    pub count: usize,
    pub color: [u8; 3],
}

static ROWS: Mutex<Vec<Row>> = Mutex::new(Vec::new());

pub fn rows() -> Vec<Row> {
    ROWS.lock().unwrap().clone()
}

pub fn add(app: &mut App) {
    app.init_resource::<Visgroups>().add_systems(Update, refresh);
}

fn refresh(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else {
        if !world.resource::<Visgroups>().tree.groups.is_empty() {
            *world.resource_mut::<Visgroups>() = Visgroups::default();
            ROWS.lock().unwrap().clear();
        }
        return;
    };
    if ed.doc.epoch == world.resource::<Visgroups>().epoch {
        return;
    }
    let (epoch, path) = (ed.doc.epoch, ed.doc.path.clone());
    let tree = scan(ed.doc.source());
    let mut v = world.resource_mut::<Visgroups>();
    let same = v.path == path;
    v.epoch = epoch;
    v.path = path;
    v.tree = tree;
    if !same {
        v.off.clear();
        v.hid_e.clear();
        v.hid_s.clear();
    } else {
        let known: BTreeSet<u64> = v.tree.groups.iter().map(|g| g.id).collect();
        v.off.retain(|g| known.contains(g));
    }
    snapshot(&v);
    if same {
        apply(world);
    }
}

/// «Показать всё» brings back what the groups hid as well: every group on.
pub fn all_on(world: &mut World) {
    if let Some(mut v) = world.get_resource_mut::<Visgroups>() {
        v.off.clear();
        v.hid_e.clear();
        v.hid_s.clear();
        snapshot(&v);
    }
}

fn snapshot(v: &Visgroups) {
    let rows = v
        .tree
        .groups
        .iter()
        .map(|g| {
            let (e, s) = v.tree.members(g.id);
            Row { id: g.id, name: g.name.clone(), depth: g.depth, on: !v.off.iter().any(|o| v.tree.family(*o).contains(&g.id)), count: e.len() + s.len(), color: g.color }
        })
        .collect();
    *ROWS.lock().unwrap() = rows;
}

/// Hides what the switched-off groups hold and shows again what they no longer do; things hidden by hand
/// stay as they are.
fn apply(world: &mut World) {
    let (want_e, want_s) = {
        let v = world.resource::<Visgroups>();
        let (mut e, mut s) = (BTreeSet::new(), BTreeSet::new());
        for g in &v.off {
            let (a, b) = v.tree.members(*g);
            e.extend(a);
            s.extend(b);
        }
        (e, s)
    };
    let (old_e, old_s) = {
        let v = world.resource::<Visgroups>();
        (v.hid_e.clone(), v.hid_s.clone())
    };
    let ed = world.resource::<Editor>();
    let hide_e: Vec<u64> = want_e.difference(&old_e).copied().filter(|id| ed.doc.get(*id).is_some() && ed.doc.is_point(*id)).collect();
    let show_e: Vec<u64> = old_e.difference(&want_e).copied().collect();
    let hide_s: Vec<u64> = want_s.difference(&old_s).copied().filter(|id| ed.doc.solid(*id).is_some()).collect();
    let show_s: Vec<u64> = old_s.difference(&want_s).copied().collect();
    for id in &hide_e {
        world.resource_mut::<ViewState>().hidden.insert(*id);
        if let Some(r) = world.resource::<crate::editor::Ents>().roots.get(id).copied() {
            world.entity_mut(r).insert(Visibility::Hidden);
        }
        world.resource_mut::<crate::editor::Selection>().ids.remove(id);
    }
    for id in &show_e {
        world.resource_mut::<ViewState>().hidden.remove(id);
        if let Some(r) = world.resource::<crate::editor::Ents>().roots.get(id).copied() {
            world.entity_mut(r).insert(Visibility::Inherited);
        }
    }
    if world.contains_resource::<crate::brushes::Brushes>() {
        if !hide_s.is_empty() {
            let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "hide".into(), ids: Some(hide_s.clone()), ..Default::default() });
        }
        if !show_s.is_empty() {
            let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "show".into(), ids: Some(show_s.clone()), ..Default::default() });
        }
    }
    let mut v = world.resource_mut::<Visgroups>();
    v.hid_e.extend(hide_e);
    v.hid_s.extend(hide_s);
    for id in show_e {
        v.hid_e.remove(&id);
    }
    for id in show_s {
        v.hid_s.remove(&id);
    }
    // ids that were wanted but are gone from the map are not tracked
    let keep_e = want_e.clone();
    v.hid_e.retain(|id| keep_e.contains(id));
    let keep_s = want_s;
    v.hid_s.retain(|id| keep_s.contains(id));
    snapshot(&v);
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct VisReq {
    /// list, hide, show (ids), only (ids: all other groups off), all (every group on)
    #[serde(default = "list")]
    pub op: String,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
}

fn list() -> String {
    "list".into()
}

pub fn action(world: &mut World, r: VisReq) -> Result<Value, String> {
    if world.get_resource::<Editor>().is_none() {
        return Err("the map is not loaded".into());
    }
    refresh(world);
    let ids = r.ids.clone().unwrap_or_default();
    {
        let mut v = world.resource_mut::<Visgroups>();
        let known: BTreeSet<u64> = v.tree.groups.iter().map(|g| g.id).collect();
        if let Some(bad) = ids.iter().find(|i| !known.contains(i)) {
            return Err(format!("no visgroup {bad}"));
        }
        match r.op.as_str() {
            "list" => {}
            "hide" => v.off.extend(ids.iter().copied()),
            "show" => {
                for id in &ids {
                    // a group inside a switched-off parent: the parent comes on, its other children stay off
                    for a in v.tree.ancestors(*id) {
                        if v.off.remove(&a) {
                            let others: Vec<u64> = v.tree.groups.iter().filter(|g| g.parent == Some(a) && !v.tree.family(g.id).contains(id)).map(|g| g.id).collect();
                            v.off.extend(others);
                        }
                    }
                    v.off.remove(id);
                }
            }
            "only" => {
                let keep: BTreeSet<u64> = ids.iter().flat_map(|i| v.tree.family(*i)).collect();
                let anc: BTreeSet<u64> = v.tree.groups.iter().filter(|g| ids.iter().any(|i| v.tree.family(g.id).contains(i))).map(|g| g.id).collect();
                v.off = v.tree.groups.iter().map(|g| g.id).filter(|g| !keep.contains(g) && !anc.contains(g)).collect();
            }
            "all" => v.off.clear(),
            o => return Err(format!("op: list, hide, show, only, all (not {o})")),
        }
    }
    if r.op != "list" {
        apply(world);
    }
    let v = world.resource::<Visgroups>();
    let groups: Vec<Value> = v
        .tree
        .groups
        .iter()
        .map(|g| {
            let (e, s) = v.tree.members(g.id);
            json!({"id": g.id, "name": g.name, "parent": g.parent, "depth": g.depth, "off": v.off.contains(&g.id), "entities": e.len(), "brushes": s.len()})
        })
        .collect();
    Ok(json!({"groups": groups, "hidden_entities": v.hid_e.len(), "hidden_brushes": v.hid_s.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "visgroups\n{\n\tvisgroup\n\t{\n\t\t\"name\" \"Town\"\n\t\t\"visgroupid\" \"7\"\n\t\t\"color\" \"1 2 3\"\n\t\tvisgroup\n\t\t{\n\t\t\t\"name\" \"Roofs\"\n\t\t\t\"visgroupid\" \"8\"\n\t\t\t\"color\" \"4 5 6\"\n\t\t}\n\t}\n\tvisgroup\n\t{\n\t\t\"name\" \"Props\"\n\t\t\"visgroupid\" \"9\"\n\t\t\"color\" \"7 8 9\"\n\t}\n}\nworld\n{\n\t\"id\" \"1\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t\teditor\n\t\t{\n\t\t\t\"visgroupid\" \"8\"\n\t\t}\n\t}\n\thidden\n\t{\n\t\tsolid\n\t\t{\n\t\t\t\"id\" \"3\"\n\t\t\teditor\n\t\t\t{\n\t\t\t\t\"visgroupid\" \"7\"\n\t\t\t}\n\t\t}\n\t}\n}\nentity\n{\n\t\"id\" \"4\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"5\"\n\t}\n\teditor\n\t{\n\t\t\"visgroupid\" \"9\"\n\t\t\"visgroupid\" \"7\"\n\t}\n}\nentity\n{\n\t\"id\" \"6\"\n\t\"classname\" \"prop_static\"\n\teditor\n\t{\n\t\t\"visgroupid\" \"9\"\n\t}\n}\n";

    #[test]
    fn groups_and_members() {
        let t = scan(T);
        let names: Vec<(&str, u64, Option<u64>, usize)> = t.groups.iter().map(|g| (g.name.as_str(), g.id, g.parent, g.depth)).collect();
        assert_eq!(names, vec![("Town", 7, None, 0), ("Roofs", 8, Some(7), 1), ("Props", 9, None, 0)]);
        assert_eq!(t.groups[1].color, [4, 5, 6]);
        let (e, s) = t.members(7);
        assert!(e.is_empty());
        assert_eq!(s, BTreeSet::from([2, 3, 5]), "own, hidden, a child group's and a brush entity's brushes");
        let (e, s) = t.members(9);
        assert_eq!((e, s), (BTreeSet::from([6]), BTreeSet::from([5])));
        assert_eq!(t.members(8).1, BTreeSet::from([2]));
    }
}
