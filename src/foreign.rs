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
    push("instance", "Вставки func_instance: видны контуром, то, что внутри, не правится".into(), instances);
    push("overlay", "Наложения info_overlay: видны рамкой с названием".into(), overlays);
    push("decal", "Наклейки infodecal: видны крестиком с названием".into(), decals);
    push("hidden", "Скрытое в Hammer: не показывается".into(), hidden);
    push("group", "Группы Hammer (Ctrl+G): выбираются по одному".into(), groups);
    push("no_id", "Сущности без номера или с повторным: только как текст".into(), no_id);
    push("cordon", "Рамки обрезки (кордоны): не показываются".into(), cordons);
    for (name, n) in &top {
        push(&format!("block:{name}"), format!("Раздел файла «{name}»"), *n);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Instance,
    Overlay,
    Decal,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Instance => "instance",
            Kind::Overlay => "overlay",
            Kind::Decal => "decal",
        }
    }
}

/// An outline in the 3D view (Bevy space) for something the editor does not draw, with a plain name.
#[derive(Clone, Debug)]
pub struct Shape {
    pub id: u64,
    pub kind: Kind,
    pub lines: Vec<[Vec3; 2]>,
    pub anchor: Vec3,
    pub label: String,
    /// An instance whose file was not found next to the map.
    pub missing: bool,
}

/// What an instance file holds, in its own space (Source units): a box per brush and the entity origins.
#[derive(Debug, Default)]
pub struct Inst {
    pub boxes: Vec<([f32; 3], [f32; 3])>,
    pub points: Vec<[f32; 3]>,
}

/// Brushes past this many in one instance are left out of its outline.
const INST_BOXES: usize = 1500;
/// Half size of a decal's cross, units.
const DECAL_HALF: f32 = 12.0;

#[derive(Resource, Default)]
pub struct Foreign {
    epoch: u64,
    pub path: std::path::PathBuf,
    pub items: Vec<Item>,
    /// Maps whose note was closed with «Понятно», for this run.
    pub seen: BTreeSet<std::path::PathBuf>,
    pub ms: f64,
    shape_key: Option<(u64, u64)>,
    inst: std::collections::HashMap<std::path::PathBuf, Option<std::sync::Arc<Inst>>>,
}

static SHAPES: Mutex<Option<std::sync::Arc<Vec<Shape>>>> = Mutex::new(None);

pub fn shapes() -> std::sync::Arc<Vec<Shape>> {
    SHAPES.lock().unwrap().clone().unwrap_or_default()
}

/// What the outlines drew in the last frame: lines, names.
pub static DRAWN: Mutex<(usize, usize, usize)> = Mutex::new((0, 0, 0));

fn nums(s: &str) -> Vec<f32> {
    s.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '[' || c == ']').filter_map(|t| t.parse().ok()).collect()
}

fn v3(e: &crate::doc::Ent, k: &str) -> Option<[f32; 3]> {
    let v = nums(e.get(k)?);
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

/// Brush boxes from the plane points (Hammer writes them on the brush's corners) and entity origins.
pub fn read_instance(text: &str) -> Inst {
    let mut out = Inst::default();
    let mut stack: Vec<String> = Vec::new();
    let mut pending = String::new();
    let mut cur: Option<([f32; 3], [f32; 3])> = None;
    for line in text.lines() {
        let s = line.trim();
        if s == "{" {
            let name = std::mem::take(&mut pending);
            if name == "solid" && cur.is_none() {
                cur = Some(([f32::MAX; 3], [f32::MIN; 3]));
            }
            stack.push(name);
            continue;
        }
        if s == "}" {
            if stack.pop().as_deref() == Some("solid") && !stack.iter().any(|n| n == "solid") {
                if let Some((lo, hi)) = cur.take() {
                    if lo[0] <= hi[0] && out.boxes.len() < INST_BOXES {
                        out.boxes.push((lo, hi));
                    }
                }
            }
            continue;
        }
        match kv(s) {
            Some(("plane", v)) => {
                if let Some((lo, hi)) = cur.as_mut() {
                    for p in nums(v).chunks_exact(3) {
                        for k in 0..3 {
                            lo[k] = lo[k].min(p[k]);
                            hi[k] = hi[k].max(p[k]);
                        }
                    }
                }
            }
            Some(("origin", v)) if stack.len() == 1 && stack[0] == "entity" => {
                let n = nums(v);
                if n.len() >= 3 {
                    out.points.push([n[0], n[1], n[2]]);
                }
            }
            Some(_) => {}
            None if !s.is_empty() => pending = s.to_string(),
            None => {}
        }
    }
    out
}

/// Hammer looks for an instance next to the map first, then up the folders it sits in.
fn find_instance(map: &std::path::Path, file: &str) -> Option<std::path::PathBuf> {
    let mut rel = file.replace('\\', "/");
    if !rel.to_ascii_lowercase().ends_with(".vmf") {
        rel.push_str(".vmf");
    }
    let mut dir = map.parent();
    for _ in 0..5 {
        let d = dir?;
        for cand in [d.join(&rel), d.join("instances").join(&rel)] {
            if cand.is_file() {
                return Some(cand);
            }
        }
        dir = d.parent();
    }
    None
}

fn short(s: &str) -> &str {
    s.rsplit(['/', '\\']).next().unwrap_or(s)
}

fn box_lines(lo: [f32; 3], hi: [f32; 3], to: &impl Fn([f32; 3]) -> Vec3, out: &mut Vec<[Vec3; 2]>) {
    let c: Vec<Vec3> = (0..8).map(|k| to([if k & 1 == 0 { lo[0] } else { hi[0] }, if k & 2 == 0 { lo[1] } else { hi[1] }, if k & 4 == 0 { lo[2] } else { hi[2] }])).collect();
    for (a, b) in [(0, 1), (1, 3), (3, 2), (2, 0), (4, 5), (5, 7), (7, 6), (6, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
        out.push([c[a], c[b]]);
    }
}

fn cross(at: Vec3, half: f32, out: &mut Vec<[Vec3; 2]>) {
    for d in [Vec3::X, Vec3::Y, Vec3::Z] {
        out.push([at - d * half, at + d * half]);
    }
}

fn bevy(p: [f32; 3]) -> Vec3 {
    Vec3::from_array(crate::scene::to_bevy32(p))
}

fn build_shapes(doc: &crate::doc::Doc, cache: &mut std::collections::HashMap<std::path::PathBuf, Option<std::sync::Arc<Inst>>>) -> Vec<Shape> {
    let mut out = Vec::new();
    for (id, e) in doc.points() {
        let class = e.class().to_ascii_lowercase();
        let mut lines = Vec::new();
        match class.as_str() {
            "info_overlay" => {
                let (Some(o), Some(u), Some(v)) = (v3(e, "BasisOrigin").or_else(|| e.vec3("origin")), v3(e, "BasisU"), v3(e, "BasisV")) else { continue };
                let (o, u, v) = (Vec3::from_array(o), Vec3::from_array(u), Vec3::from_array(v));
                let c: Vec<Vec3> = (0..4).filter_map(|k| v3(e, &format!("uv{k}"))).map(|t| bevy((o + u * t[0] + v * t[1]).to_array())).collect();
                if c.len() == 4 {
                    for k in 0..4 {
                        lines.push([c[k], c[(k + 1) % 4]]);
                    }
                }
                let anchor = bevy(o.to_array());
                cross(anchor, 4.0, &mut lines);
                let m = e.get("material").unwrap_or("?");
                out.push(Shape { id, kind: Kind::Overlay, lines, anchor, label: format!("Наложение: {}", short(m)), missing: false });
            }
            "infodecal" => {
                let Some(o) = e.vec3("origin") else { continue };
                let anchor = bevy(o);
                cross(anchor, DECAL_HALF, &mut lines);
                let t = e.get("texture").unwrap_or("?");
                out.push(Shape { id, kind: Kind::Decal, lines, anchor, label: format!("Наклейка: {}", short(t)), missing: false });
            }
            "func_instance" => {
                let Some(o) = e.vec3("origin") else { continue };
                let a = e.vec3("angles").unwrap_or([0.0; 3]);
                let q = crate::scene::angles_to_quat(a[0], a[1], a[2]);
                let ob = bevy(o);
                let to = |p: [f32; 3]| ob + q * bevy(p);
                let file = e.get("file").unwrap_or("");
                let inst = (!file.is_empty())
                    .then(|| find_instance(&doc.path, file))
                    .flatten()
                    .and_then(|p| cache.entry(p.clone()).or_insert_with(|| std::fs::read(&p).ok().map(|b| std::sync::Arc::new(read_instance(&String::from_utf8_lossy(&b))))).clone());
                let missing = inst.is_none();
                match &inst {
                    Some(i) if !i.boxes.is_empty() || !i.points.is_empty() => {
                        for (lo, hi) in &i.boxes {
                            box_lines(*lo, *hi, &to, &mut lines);
                        }
                        for p in &i.points {
                            cross(to(*p), 6.0, &mut lines);
                        }
                    }
                    _ => box_lines([-32.0; 3], [32.0; 3], &to, &mut lines),
                }
                let name = if file.is_empty() { "без файла".to_string() } else { short(file).to_string() };
                let label = if missing { format!("Вставка: {name} — файла нет рядом с картой") } else { format!("Вставка: {name}") };
                out.push(Shape { id, kind: Kind::Instance, lines, anchor: ob, label, missing });
            }
            _ => {}
        }
    }
    out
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
        *SHAPES.lock().unwrap() = None;
        return;
    }
    let mut f = world.resource_mut::<Foreign>();
    if close {
        let p = f.path.clone();
        f.seen.insert(p);
    }
    let ed = world.resource::<Editor>();
    let (epoch, path, revision) = (ed.doc.epoch, ed.doc.path.clone(), ed.revision);
    if world.resource::<Foreign>().shape_key != Some((epoch, revision)) {
        world.resource_scope(|world, mut f: Mut<Foreign>| {
            if f.shape_key.is_none_or(|k| k.0 != epoch) {
                f.inst.clear();
            }
            f.shape_key = Some((epoch, revision));
            let list = build_shapes(&world.resource::<Editor>().doc, &mut f.inst);
            *SHAPES.lock().unwrap() = Some(std::sync::Arc::new(list));
        });
    }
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
    let sh = shapes();
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for s in sh.iter() {
        *kinds.entry(s.kind.key()).or_default() += 1;
    }
    let first = |k: Kind| sh.iter().find(|s| s.kind == k).map(|s| json!({"id": s.id, "label": s.label, "at": crate::scene::to_source(s.anchor), "lines": s.lines.len(), "missing": s.missing}));
    let drawn = *DRAWN.lock().unwrap();
    json!({
        "outlines": kinds,
        "outline_lines": sh.iter().map(|s| s.lines.len()).sum::<usize>(),
        "missing_instances": sh.iter().filter(|s| s.missing).count(),
        "first": {"instance": first(Kind::Instance), "overlay": first(Kind::Overlay), "decal": first(Kind::Decal)},
        "drawn": {"lines": drawn.0, "names": drawn.1, "dots": drawn.2},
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

    #[test]
    fn instance_boxes_from_plane_points() {
        let t = "world\n{\n\tsolid\n\t{\n\t\tside\n\t\t{\n\t\t\t\"plane\" \"(-64 -32 0) (64 -32 0) (64 32 0)\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"plane\" \"(-64 32 128) (64 32 128) (64 -32 128)\"\n\t\t}\n\t}\n}\nentity\n{\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\tside\n\t\t{\n\t\t\t\"plane\" \"(0 0 0) (8 0 0) (8 8 8)\"\n\t\t}\n\t}\n}\nentity\n{\n\t\"classname\" \"light\"\n\t\"origin\" \"1 2 3\"\n}\n";
        let i = read_instance(t);
        assert_eq!(i.boxes, vec![([-64.0, -32.0, 0.0], [64.0, 32.0, 128.0]), ([0.0, 0.0, 0.0], [8.0, 8.0, 8.0])]);
        assert_eq!(i.points, vec![[1.0, 2.0, 3.0]]);
    }
}
