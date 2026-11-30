//! What a map made elsewhere holds that the editor does not show or edit; entities without an icon of their
//! own are still shown and edited, so they are not listed. All of it is written back byte for byte (doc.rs
//! keeps every block it does not change); this only tells the user it is there.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::editor::Editor;

/// Top-level blocks the editor reads or that only hold Hammer's window state.
/// `cordons` is counted by the frames inside it: Hammer writes it empty on every map.
const KNOWN_TOP: [&str; 9] = ["versioninfo", "visgroups", "viewsettings", "world", "entity", "cameras", "cordons", "cordon", "hidden"];

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub label: String,
    pub count: usize,
}

fn kv(t: &str) -> Option<(&str, &str)> {
    let r = t.strip_prefix('"')?;
    let ke = r.find('"')?;
    let rest = r[ke + 1..].trim_start().strip_prefix('"')?;
    Some((&r[..ke], &rest[..rest.rfind('"')?]))
}

pub fn scan(text: &str) -> Vec<Item> {
    let mut top: BTreeMap<String, usize> = BTreeMap::new();
    let (mut hidden, mut groups, mut instances, mut overlays, mut decals, mut no_id, mut cordons) = (0, 0, 0, 0, 0, 0, 0);
    let mut ids = BTreeSet::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending = String::new();
    // classname, id, has a model, has brushes, for the entity being read
    let mut ent: Option<(String, Option<u64>, bool, bool)> = None;
    for line in text.lines() {
        let s = line.trim();
        if s == "{" {
            let name = std::mem::take(&mut pending);
            if stack.is_empty() {
                if !KNOWN_TOP.contains(&name.as_str()) {
                    *top.entry(name.clone()).or_default() += 1;
                }
                if name == "entity" {
                    ent = Some((String::new(), None, false, false));
                }
            }
            match name.as_str() {
                "hidden" => hidden += 1,
                "cordon" if stack.len() <= 1 => cordons += 1,
                "group" if stack.len() == 1 && stack[0] == "world" => groups += 1,
                "solid" => {
                    if let Some(e) = ent.as_mut() {
                        e.3 = true;
                    }
                }
                _ => {}
            }
            stack.push(name);
            continue;
        }
        if s == "}" {
            stack.pop();
            if stack.is_empty() {
                if let Some((class, id, _, _)) = ent.take() {
                    let c = class.to_ascii_lowercase();
                    match c.as_str() {
                        "func_instance" => instances += 1,
                        "info_overlay" => overlays += 1,
                        "infodecal" => decals += 1,
                        _ => {}
                    }
                    match id {
                        Some(id) if ids.insert(id) => {}
                        _ => no_id += 1,
                    }
                }
            }
            continue;
        }
        match kv(s) {
            Some((k, v)) if stack.len() == 1 => {
                if let Some(e) = ent.as_mut() {
                    match k {
                        "classname" => e.0 = v.to_string(),
                        "id" if e.1.is_none() => e.1 = v.parse().ok(),
                        "model" => e.2 = true,
                        _ => {}
                    }
                }
            }
            Some(_) => {}
            None if !s.is_empty() => pending = s.to_string(),
            None => {}
        }
    }
    let mut out = Vec::new();
    let mut push = |key: &str, label: String, count: usize| {
        if count > 0 {
            out.push(Item { key: key.into(), label, count });
        }
    };
    push("instance", "Вставки func_instance: видны значком, без того, что внутри".into(), instances);
    push("overlay", "Наложения info_overlay: не рисуются".into(), overlays);
    push("decal", "Наклейки infodecal: видны значком".into(), decals);
    push("hidden", "Скрытое в Hammer: не показывается".into(), hidden);
    push("group", "Группы Hammer (Ctrl+G): выбираются по одному".into(), groups);
    push("no_id", "Сущности без номера или с повторным: только как текст".into(), no_id);
    push("cordon", "Рамки обрезки (кордоны): не показываются".into(), cordons);
    for (name, n) in &top {
        push(&format!("block:{name}"), format!("Блок «{name}»"), *n);
    }
    out
}

#[derive(Resource, Default)]
pub struct Foreign {
    epoch: u64,
    pub path: std::path::PathBuf,
    pub items: Vec<Item>,
    /// Maps whose note was closed with «Понятно», for this run.
    pub seen: BTreeSet<std::path::PathBuf>,
    pub ms: f64,
}

static NOTE: Mutex<Option<(std::path::PathBuf, Vec<Item>)>> = Mutex::new(None);

/// The note to show: the map and what it holds, unless closed.
pub fn note() -> Option<(std::path::PathBuf, Vec<Item>)> {
    NOTE.lock().unwrap().clone()
}

static CLOSE: Mutex<bool> = Mutex::new(false);

pub fn close_note() {
    *CLOSE.lock().unwrap() = true;
}

pub fn add(app: &mut App) {
    app.init_resource::<Foreign>().add_systems(Update, refresh);
}

fn refresh(world: &mut World) {
    let close = std::mem::take(&mut *CLOSE.lock().unwrap());
    if world.get_resource::<Editor>().is_none() {
        *NOTE.lock().unwrap() = None;
        return;
    }
    let mut f = world.resource_mut::<Foreign>();
    if close {
        let p = f.path.clone();
        f.seen.insert(p);
    }
    let ed = world.resource::<Editor>();
    let (epoch, path) = (ed.doc.epoch, ed.doc.path.clone());
    if world.resource::<Foreign>().epoch != epoch {
        let t0 = std::time::Instant::now();
        let items = scan(world.resource::<Editor>().doc.source());
        let mut f = world.resource_mut::<Foreign>();
        f.ms = t0.elapsed().as_secs_f64() * 1000.0;
        f.epoch = epoch;
        f.path = path;
        f.items = items;
    }
    let f = world.resource::<Foreign>();
    let want = (!f.items.is_empty() && !f.seen.contains(&f.path)).then(|| (f.path.clone(), f.items.clone()));
    let mut n = NOTE.lock().unwrap();
    if *n != want {
        *n = want;
    }
}

pub fn info(world: &mut World, close: bool) -> Value {
    if close {
        close_note();
        refresh(world);
    }
    let Some(f) = world.get_resource::<Foreign>() else { return json!({"items": []}) };
    json!({
        "map": f.path.display().to_string(),
        "items": f.items.iter().map(|i| json!({"key": i.key, "label": i.label, "count": i.count})).collect::<Vec<_>>(),
        "note": note().is_some(),
        "scan_ms": (f.ms * 10.0).round() / 10.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_not_shown() {
        let t = "versioninfo\n{\n}\nworld\n{\n\t\"id\" \"1\"\n\tgroup\n\t{\n\t\t\"id\" \"9\"\n\t}\n\thidden\n\t{\n\t\tsolid\n\t\t{\n\t\t}\n\t}\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"func_instance\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"ttt_random_weapon\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"light\"\n}\nentity\n{\n\t\"id\" \"4\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"m.mdl\"\n}\ncordons\n{\n\t\"active\" \"0\"\n\tcordon\n\t{\n\t\t\"name\" \"c\"\n\t}\n}\ncameras\n{\n}\nfoo_plus\n{\n}\n";
        let keys: Vec<(String, usize)> = scan(t).into_iter().map(|i| (i.key, i.count)).collect();
        assert_eq!(keys, vec![("instance".into(), 1), ("hidden".into(), 1), ("group".into(), 1), ("no_id".into(), 1), ("cordon".into(), 1), ("block:foo_plus".into(), 1)]);
    }
}
