//! «Мои заготовки»: a piece of a map kept as a VMF of its own in the user's folder, standing on its bottom
//! middle at the origin, and put down anywhere as an independent copy with names of its own.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::brushedit::{self, Rigid, V3};
use crate::doc::{Doc, Ent, Head, SolidOwner};
use crate::editor::{self, Editor, Selection};

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrefabReq {
    List,
    /// The selection under a name; `replace` writes it over that prefab instead.
    Save {
        name: String,
        #[serde(default)]
        replace: Option<String>,
        /// Save even with wires to things left out of it.
        #[serde(default)]
        keep_outside: bool,
    },
    /// Adds the named things to the selection: what the piece's wires reach and the piece lacks.
    Include {
        names: Vec<String>,
    },
    /// A copy standing with its bottom middle at `at` (Source), turned by `yaw` degrees.
    Place {
        slug: String,
        at: [f64; 3],
        #[serde(default)]
        yaw: f64,
    },
    Rename {
        slug: String,
        name: String,
    },
    Delete {
        slug: String,
    },
    /// The prefab's VMF to a file for someone else.
    Export {
        slug: String,
        path: PathBuf,
    },
    /// A VMF from someone else (or any map) as a prefab.
    Import {
        path: PathBuf,
        #[serde(default)]
        name: Option<String>,
    },
}

/// One prefab as the catalogue shows it; boxes and points stand about its bottom middle, Source units.
#[derive(Clone, Debug)]
pub struct Item {
    pub slug: String,
    pub name: String,
    pub things: usize,
    pub blocks: usize,
    pub size: [f32; 3],
    pub boxes: Vec<([f32; 3], [f32; 3])>,
    pub points: Vec<[f32; 3]>,
    /// Changes when the file does: the picture is loaded again.
    pub stamp: u64,
}

impl Item {
    pub fn picture(&self) -> PathBuf {
        dir().join(format!("{}.png", self.slug))
    }
}

struct Store {
    items: Option<Arc<Vec<Item>>>,
}

static STORE: Mutex<Store> = Mutex::new(Store { items: None });

/// The brush card asks for «Запомнить как заготовку» here: it has no hold of the panel's state.
pub static ASK: AtomicBool = AtomicBool::new(false);

pub fn dir() -> PathBuf {
    crate::app::data::dir().join("prefabs")
}

/// The prefabs in the folder, read once and again after every change made here.
pub fn items() -> Arc<Vec<Item>> {
    STORE.lock().unwrap().items.get_or_insert_with(|| Arc::new(read_all())).clone()
}

fn reread() {
    STORE.lock().unwrap().items = Some(Arc::new(read_all()));
}

fn read_all() -> Vec<Item> {
    let Ok(rd) = std::fs::read_dir(dir()) else { return Vec::new() };
    let mut v: Vec<Item> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf"))).filter_map(|p| read_item(&p)).collect();
    v.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.slug.cmp(&b.slug)));
    v
}

fn read_item(p: &Path) -> Option<Item> {
    let slug = p.file_stem()?.to_string_lossy().to_string();
    let text = std::fs::read_to_string(p).ok()?;
    let doc = Doc::from_text(p.to_path_buf(), text).ok()?;
    let parts = Parts::whole(&doc);
    let meta: Value = std::fs::read_to_string(p.with_extension("json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let name = meta["name"].as_str().map(str::to_string).unwrap_or_else(|| slug.clone());
    let boxes: Vec<([f32; 3], [f32; 3])> = parts.solids.iter().filter_map(|(t, _)| solid_box(t)).map(|(lo, hi)| (f3(lo), f3(hi))).collect();
    let points: Vec<[f32; 3]> = parts.points.iter().filter_map(|(_, e)| e.vec3("origin")).collect();
    let (lo, hi) = parts.bounds();
    let stamp = std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64);
    Some(Item { slug, name, things: parts.things(), blocks: parts.solids.len(), size: f3([hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]), boxes, points, stamp })
}

fn f3(v: V3) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

pub(crate) fn solid_box(text: &str) -> Option<(V3, V3)> {
    let flat = brushedit::plane_points(text);
    let planes: Vec<Vec<V3>> = flat.chunks(3).map(|c| c.to_vec()).collect();
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in brushedit::corner_points(&planes).into_iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

// ------------------------------------------------------------------------------------------ parts

/// Point entities, brushes (with the brush entity they belong to, by its id in the source) and those
/// brush entities' own keys and outputs.
#[derive(Clone, Default)]
pub(crate) struct Parts {
    pub points: Vec<(u64, Ent)>,
    pub solids: Vec<(String, Option<u64>)>,
    /// Source solid id for each entry in `solids`, in the same order.
    pub solid_ids: Vec<u64>,
    pub owners: BTreeMap<u64, Head>,
}

impl Parts {
    pub(crate) fn of(doc: &Doc, ids: &[u64], brushes: &[u64]) -> Parts {
        let mut p = Parts::default();
        for id in ids {
            // a decal lies on faces by their ids: it cannot be carried to another place on its own
            if let Some(e) = doc.get(*id).filter(|e| !crate::carry::is_overlay(e)) {
                p.points.push((*id, e.clone()));
            }
        }
        for id in brushes {
            let (Some(t), Some(o)) = (doc.solid(*id), doc.solid_owner(*id)) else { continue };
            let owner = o.entity();
            if let Some(e) = owner {
                p.owners.entry(e).or_insert_with(|| Head { kv: doc.owner_kv(o).unwrap_or_default().into_iter().filter(|(k, _)| k != "id").collect(), conn: doc.owner_conn(o) });
            }
            p.solids.push((t.to_string(), owner));
            p.solid_ids.push(*id);
        }
        // a road or water goes with its record only when all its pieces go
        let taken: std::collections::HashSet<u64> = p.solid_ids.iter().copied().collect();
        let whole = crate::shape::records_within(doc, &taken);
        p.points.retain(|(id, e)| !crate::shape::is_record(e) || whole.contains(id));
        for rid in whole {
            if !p.points.iter().any(|(id, _)| *id == rid) {
                if let Some(e) = doc.get(rid) {
                    p.points.push((rid, e.clone()));
                }
            }
        }
        // a built part taken in part is a plain brush in the piece: its recipe would rebuild the whole of it
        for (e, h) in p.owners.iter_mut() {
            if h.get(crate::build::parts::KEY).is_some() {
                let taken = p.solids.iter().filter(|(_, o)| *o == Some(*e)).count();
                let all = doc.solids().filter(|(_, o)| o.entity() == Some(*e)).count();
                if taken < all {
                    h.remove(crate::build::parts::KEY);
                }
            }
        }
        p
    }

    pub(crate) fn whole(doc: &Doc) -> Parts {
        let ids: Vec<u64> = doc.points().map(|(id, _)| id).collect();
        let brushes: Vec<u64> = doc.solids().map(|(id, _)| id).collect();
        Parts::of(doc, &ids, &brushes)
    }

    pub(crate) fn things(&self) -> usize {
        self.points.len() + self.owners.len()
    }

    pub(crate) fn bounds(&self) -> (V3, V3) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        let mut add = |p: V3| {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        };
        for (t, _) in &self.solids {
            if let Some((a, b)) = solid_box(t) {
                add(a);
                add(b);
            }
        }
        for (_, e) in &self.points {
            if let Some(o) = e.vec3("origin") {
                add([o[0] as f64, o[1] as f64, o[2] as f64]);
            }
        }
        if lo[0] > hi[0] {
            return ([0.0; 3], [0.0; 3]);
        }
        (lo, hi)
    }

    /// Everything moved and turned rigidly, as a move of the selection does it; the recipes of built parts
    /// with it. groups: the rooms get groups of their own (a copy), else they keep theirs.
    pub(crate) fn moved(&self, m: &Rigid, mut groups: Option<(&mut HashMap<String, String>, &mut u64)>) -> Parts {
        let q = crate::brushes::src_m3_to_bevy_quat(&m.r);
        let mut tags: HashMap<String, String> = HashMap::new();
        let owners: BTreeMap<u64, Head> = self
            .owners
            .iter()
            .map(|(id, h)| {
                let mut h = h.clone();
                crate::mech::carry_keys(&mut h, m);
                if let Some(r) = h.get(crate::build::parts::KEY).map(str::to_string) {
                    match crate::build::follow::carry_recipe(&r, m, groups.as_mut().map(|(a, b)| (&mut **a, &mut **b))) {
                        Some((now, t)) => {
                            h.set(crate::build::parts::KEY, now);
                            tags.extend(t);
                        }
                        None => h.remove(crate::build::parts::KEY),
                    }
                }
                (*id, h)
            })
            .collect();
        let points = self
            .points
            .iter()
            .map(|(id, e)| {
                let mut e = e.clone();
                if let Some(n) = e.get(crate::build::leaf::KEY).and_then(|t| tags.get(t)).cloned() {
                    e.set(crate::build::leaf::KEY, n);
                }
                if e.class().eq_ignore_ascii_case("func_useableladder") {
                    for k in ["point0", "point1"] {
                        if let Some(v) = e.vec3(k) {
                            let p = m.point([v[0] as f64, v[1] as f64, v[2] as f64]);
                            e.set(k, p.iter().map(|x| brushedit::fmt(*x, 2)).collect::<Vec<_>>().join(" "));
                        }
                    }
                }
                crate::shape::carry_record(&mut e, m);
                let mut tf = editor::ent_transform(&e);
                let p = crate::scene::to_source(tf.translation);
                let np = m.point([p[0] as f64, p[1] as f64, p[2] as f64]);
                tf.translation = Vec3::from_array(crate::scene::to_bevy32([np[0] as f32, np[1] as f32, np[2] as f32]));
                tf.rotation = q * tf.rotation;
                editor::set_transform(&mut e, &tf);
                (*id, e)
            })
            .collect();
        let solids = self.solids.iter().map(|(t, o)| (move_start(&brushedit::transform(t, m), m), *o)).collect();
        Parts { points, solids, solid_ids: self.solid_ids.clone(), owners }
    }

    pub(crate) fn text(&self, nl: &str) -> String {
        let mut s = String::new();
        let kv = |s: &mut String, ind: &str, k: &str, v: &str| s.push_str(&format!("{ind}\"{k}\" \"{v}\"{nl}"));
        s.push_str(&format!("versioninfo{nl}{{{nl}"));
        for (k, v) in [("editorversion", "400"), ("editorbuild", "8000"), ("mapversion", "1"), ("formatversion", "100"), ("prefab", "1")] {
            kv(&mut s, "\t", k, v);
        }
        s.push_str(&format!("}}{nl}world{nl}{{{nl}"));
        kv(&mut s, "\t", "id", "1");
        kv(&mut s, "\t", "mapversion", "1");
        kv(&mut s, "\t", "classname", "worldspawn");
        for (t, o) in &self.solids {
            if o.is_none() {
                s.push_str(t);
            }
        }
        s.push_str(&format!("}}{nl}"));
        for (_, e) in &self.points {
            s.push_str(&format!("entity{nl}{{{nl}"));
            for (k, v) in &e.kv {
                kv(&mut s, "\t", k, v);
            }
            s.push_str(&e.subs);
            s.push_str(&format!("}}{nl}"));
        }
        for (id, h) in &self.owners {
            s.push_str(&format!("entity{nl}{{{nl}"));
            kv(&mut s, "\t", "id", &id.to_string());
            for (k, v) in &h.kv {
                kv(&mut s, "\t", k, v);
            }
            s.push_str(&h.conn);
            for (t, o) in &self.solids {
                if *o == Some(*id) {
                    s.push_str(t);
                }
            }
            s.push_str(&format!("}}{nl}"));
        }
        s
    }
}

// ------------------------------------------------------------------------------------------ actions

pub fn action(world: &mut World, r: PrefabReq) -> ActionResult {
    match r {
        PrefabReq::List => Ok(json!(items().iter().map(item_json).collect::<Vec<_>>())),
        PrefabReq::Save { name, replace, keep_outside } => save(world, &name, replace.as_deref(), keep_outside),
        PrefabReq::Include { names } => include(world, &names),
        PrefabReq::Place { slug, at, yaw } => place(world, &slug, at, yaw),
        PrefabReq::Rename { slug, name } => {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err("У заготовки должно быть имя".into());
            }
            let p = file_of(&slug)?;
            let mut meta: Value = std::fs::read_to_string(p.with_extension("json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(json!({}));
            meta["name"] = json!(name);
            crate::doc::write_atomic(&p.with_extension("json"), &serde_json::to_string_pretty(&meta).unwrap_or_default(), None)?;
            reread();
            Ok(json!({"slug": slug, "name": name}))
        }
        PrefabReq::Delete { slug } => {
            let p = file_of(&slug)?;
            for ext in ["vmf", "json", "png"] {
                let f = p.with_extension(ext);
                if f.exists() {
                    std::fs::remove_file(&f).map_err(|e| format!("{}: {e}", f.display()))?;
                }
            }
            reread();
            world.resource_mut::<crate::actions::Actions>().last_ui = Some("Заготовка удалена".into());
            Ok(json!({"deleted": slug}))
        }
        PrefabReq::Export { slug, path } => {
            let p = file_of(&slug)?;
            let path = if path.extension().is_none() { path.with_extension("vmf") } else { path };
            std::fs::copy(&p, &path).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(json!({"file": path.display().to_string()}))
        }
        PrefabReq::Import { path, name } => {
            crate::app::files::check_vmf(&path)?;
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let doc = Doc::from_text(path.clone(), text).map_err(|e| format!("Файл повреждён: {e}"))?;
            let parts = Parts::whole(&doc);
            if parts.points.is_empty() && parts.solids.is_empty() {
                return Err("В этом файле нет ни вещей, ни блоков".into());
            }
            let name = name.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
            let slug = write(&parts, &name, None, doc.line_break())?;
            Ok(json!({"slug": slug, "name": name}))
        }
    }
}

fn item_json(i: &Item) -> Value {
    json!({"slug": i.slug, "name": i.name, "things": i.things, "blocks": i.blocks, "size": i.size, "picture": i.picture().exists()})
}

fn file_of(slug: &str) -> Result<PathBuf, String> {
    let p = dir().join(format!("{slug}.vmf"));
    if slug.is_empty() || slug.contains(['/', '\\', '.']) || !p.is_file() {
        return Err(format!("Нет заготовки «{slug}»"));
    }
    Ok(p)
}

fn slug_for(name: &str) -> String {
    let base: String = crate::mech::translit(name).to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let base = base.trim_matches('_').to_string();
    let base = if base.is_empty() { "zagotovka".to_string() } else { base };
    let d = dir();
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}_{n}") }).find(|s| !d.join(format!("{s}.vmf")).exists()).unwrap()
}

/// What is chosen: the selected things, the selected blocks and what stands on them when they carry it.
pub(crate) fn chosen(world: &World) -> (Vec<u64>, Vec<u64>) {
    let ed = world.resource::<Editor>();
    let mut ids: Vec<u64> = world.resource::<Selection>().ids.iter().copied().filter(|id| ed.doc.is_point(*id)).collect();
    let bs = world.resource::<crate::brushes::BrushSel>();
    let mut brushes: Vec<u64> = bs.ids.iter().copied().collect();
    if !bs.ids.is_empty() && bs.take_along {
        let more: Vec<u64> = bs.carried.iter().copied().filter(|id| !ids.contains(id) && ed.doc.is_point(*id)).collect();
        ids.extend(more);
        brushes.extend(bs.carried_solids.iter().copied().filter(|id| !bs.ids.contains(id)));
    }
    let mut also = ALSO.lock().unwrap();
    match also.as_ref() {
        Some((things, with)) if *with == sorted(&bs.ids) => ids.extend(things.iter().copied().filter(|id| ed.doc.is_point(*id))),
        _ => *also = None,
    }
    // a rope goes along whole when a node of it is picked or both its ends are on the piece
    let owners = brushes.iter().filter_map(|b| ed.doc.solid_owner(*b).and_then(|o| o.entity()));
    let with: Vec<u64> = ids.iter().copied().chain(owners).collect();
    ids.extend(crate::rope::copy_set(&ed.doc, &with).into_iter().filter(|i| ed.doc.is_point(*i)));
    ids.sort_unstable();
    ids.dedup();
    let hidden = &world.resource::<crate::editor::ViewState>().hidden;
    ids.retain(|id| !hidden.contains(id));
    (ids, brushes)
}

/// Things «Добавить в выделение» took in beside blocks, which the selection cannot hold together, and the
/// blocks they were taken with: they go into the piece while those blocks stay selected.
static ALSO: Mutex<Option<(Vec<u64>, Vec<u64>)>> = Mutex::new(None);

fn sorted<'a>(ids: impl IntoIterator<Item = &'a u64>) -> Vec<u64> {
    let mut v: Vec<u64> = ids.into_iter().copied().collect();
    v.sort_unstable();
    v
}

fn save(world: &mut World, name: &str, replace: Option<&str>, keep_outside: bool) -> ActionResult {
    let name = name.trim();
    if name.is_empty() {
        return Err("Назовите заготовку".into());
    }
    let (ids, brushes) = chosen(world);
    if ids.is_empty() && brushes.is_empty() {
        return Err("Ничего не выбрано: выберите вещи или блоки".into());
    }
    let (parts, nl) = {
        let ed = world.resource::<Editor>();
        (Parts::of(&ed.doc, &ids, &brushes), ed.doc.line_break().to_string())
    };
    if parts.points.is_empty() && parts.solids.is_empty() {
        return Err("Наклейки запоминаются только вместе с блоками, на которых лежат".into());
    }
    if let Some(s) = replace {
        file_of(s)?;
    }
    let links = outside(&parts, &world.resource::<Editor>().doc);
    if !links.is_empty() && !keep_outside {
        let names: Vec<String> = links.iter().map(|l| l.target.clone()).collect();
        let (p, o) = reach(&world.resource::<Editor>().doc, &names, &own_names(&parts));
        let more = p.len() + o.len();
        let v = json!({"saved": false, "more": more, "outside": links.iter().map(|l| json!({"from": l.from, "target": l.target, "shown": l.shown})).collect::<Vec<_>>()});
        *OUTSIDE.lock().unwrap() = Some(Outside { name: name.to_string(), replace: replace.map(str::to_string), links, more });
        return Ok(v);
    }
    let slug = write(&parts, name, replace, &nl)?;
    *ALSO.lock().unwrap() = None;
    let n = parts.things();
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Заготовка «{name}» запомнена: она в каталоге, в «Моих заготовках»"));
    Ok(json!({"slug": slug, "name": name, "things": n, "blocks": parts.solids.len(), "file": dir().join(format!("{slug}.vmf")).display().to_string()}))
}

/// Writes the parts standing on their bottom middle at the origin, with the name beside and a picture.
fn write(parts: &Parts, name: &str, replace: Option<&str>, nl: &str) -> Result<String, String> {
    let (lo, hi) = parts.bounds();
    let anchor = [((lo[0] + hi[0]) / 2.0).round(), ((lo[1] + hi[1]) / 2.0).round(), lo[2].round()];
    let at_zero = parts.moved(&Rigid::translate([-anchor[0], -anchor[1], -anchor[2]]), None);
    let d = dir();
    std::fs::create_dir_all(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    let slug = replace.map(str::to_string).unwrap_or_else(|| slug_for(name));
    let p = d.join(format!("{slug}.vmf"));
    let text = at_zero.text(nl);
    Doc::from_text(p.clone(), text.clone()).map_err(|e| format!("не вышло собрать VMF: {e}"))?;
    crate::doc::write_atomic(&p, &text, None)?;
    let (lo, hi) = at_zero.bounds();
    let meta = json!({"name": name, "things": at_zero.things(), "blocks": at_zero.solids.len(), "size_m": [(hi[0] - lo[0]) / crate::build::UNITS_PER_M, (hi[1] - lo[1]) / crate::build::UNITS_PER_M, (hi[2] - lo[2]) / crate::build::UNITS_PER_M]});
    crate::doc::write_atomic(&p.with_extension("json"), &serde_json::to_string_pretty(&meta).unwrap_or_default(), None)?;
    if let Err(e) = picture(&at_zero).save(p.with_extension("png")) {
        crate::wlog!("заготовка {slug}: картинка не записана: {e}");
    }
    reread();
    Ok(slug)
}

fn place(world: &mut World, slug: &str, at: [f64; 3], yaw: f64) -> ActionResult {
    if world.get_resource::<Editor>().is_none() {
        return Err("Карта не открыта".into());
    }
    let p = file_of(slug)?;
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let src = Doc::from_text(p.clone(), text).map_err(|e| format!("Заготовка повреждена: {e}"))?;
    let name = items().iter().find(|i| i.slug == slug).map_or_else(|| slug.to_string(), |i| i.name.clone());
    let at = [at[0].round(), at[1].round(), at[2].round()];
    let m = Rigid { r: Rigid::rot_z(yaw, [0.0; 3]).r, t: at, lock: true };
    let next = crate::build::follow::free_group(world);
    let placed = plan(&mut world.resource_mut::<Editor>().doc, &src, &m, next, false);
    if placed.ents.is_empty() && placed.solids.is_empty() {
        return Err("Заготовка пустая".into());
    }
    let notice = placed.notice();
    let Placed { ents, solids, new_points, new_solids, missing, .. } = placed;
    editor::apply_mixed(world, &format!("Заготовка «{name}»"), ents, solids)?;
    select_placed(world, &new_points, &new_solids);
    let mut v = json!({"slug": slug, "things": new_points, "brushes": new_solids, "at": at, "yaw": yaw});
    if let Some(n) = notice {
        v["notice"] = json!(n);
    }
    v["missing"] = json!(missing);
    Ok(v)
}

/// What putting a piece down makes: the states of one undo step and what to tell about it.
#[derive(Clone, Default)]
pub(crate) struct Placed {
    pub ents: Vec<(u64, Option<Ent>)>,
    pub solids: Vec<(u64, Option<String>, SolidOwner)>,
    pub new_points: Vec<u64>,
    pub new_solids: Vec<u64>,
    /// Id in the piece → id of its copy, for point things and brush entities.
    pub ids: HashMap<u64, u64>,
    /// A wire inside the copy now aimed at the copy: the words of its two ends.
    pub inner: Option<(&'static str, &'static str)>,
    /// Names the copy's wires point at that neither the copy nor this map has.
    pub missing: Vec<String>,
}

impl Placed {
    pub fn notice(&self) -> Option<String> {
        let mut said: Vec<String> = Vec::new();
        if let Some((from, to)) = self.inner {
            said.push(match (from, to) {
                ("Кнопка", "Дверь") => "Кнопка в копии открывает дверь в копии, а не в оригинале".to_string(),
                (f, _) => format!("{f} в копии управляет частями копии, а не оригиналом"),
            });
        }
        if !self.missing.is_empty() {
            let list = self.missing.iter().map(|n| format!("«{n}»")).collect::<Vec<_>>().join(", ");
            said.push(format!("Связь копии с {list} пустая: на этой карте такого нет"));
        }
        (!said.is_empty()).then(|| said.join(". "))
    }
}

/// A ground tile keeps the corner its rows start from in `startposition`; left behind, the engine picks
/// another corner and the relief comes out turned.
fn move_start(t: &str, m: &Rigid) -> String {
    if !t.contains("\"startposition\"") {
        return t.to_string();
    }
    t.split_inclusive('\n')
        .map(|l| {
            let Some(i) = l.find("\"startposition\" \"[") else { return l.to_string() };
            let a = i + "\"startposition\" \"[".len();
            let Some(b) = l[a..].find(']').map(|b| a + b) else { return l.to_string() };
            let v: Vec<f64> = l[a..b].split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() != 3 {
                return l.to_string();
            }
            let p = m.point([v[0], v[1], v[2]]);
            format!("{}{}{}", &l[..a], p.iter().map(|x| brushedit::fmt(*x, 2)).collect::<Vec<_>>().join(" "), &l[b..])
        })
        .collect()
}
/// Selects what was put down: its blocks (with the building they make) and its things.
pub(crate) fn select_placed(world: &mut World, points: &[u64], solids: &[u64]) {
    if !solids.is_empty() {
        crate::brushes::select(world, solids.to_vec(), false, solids.first().copied(), None);
    }
    world.resource_mut::<Selection>().ids = points.iter().copied().collect();
}

/// The whole of `src` moved by `m` as new things of `doc`: ids from `doc`, names of their own (or, with
/// `keep_names`, the piece's own where `doc` has no such name), wires between the copies aimed at the copies,
/// room groups numbered from `next_group`. `doc` only hands out ids here.
pub(crate) fn plan(doc: &mut Doc, src: &Doc, m: &Rigid, next_group: u64, keep_names: bool) -> Placed {
    plan_into(doc, src, m, next_group, keep_names, &HashMap::new())
}

/// Like `plan`; the brush entities of `src` named in `into` are not copied: their blocks go into the
/// entity of `doc` given for each, and wires aimed at them keep aiming at it.
pub(crate) fn plan_into(doc: &mut Doc, src: &Doc, m: &Rigid, next_group: u64, keep_names: bool, into: &HashMap<u64, SolidOwner>) -> Placed {
    let mut groups = HashMap::new();
    let mut next = next_group;
    let mut parts = Parts::whole(src).moved(m, Some((&mut groups, &mut next)));

    let mut ents: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    let mut new_points = Vec::new();
    let mut new_solids = Vec::new();
    let mut inner: Option<(&'static str, &'static str)> = None;
    let mut missing: Vec<String> = Vec::new();
    let mut ids: HashMap<u64, u64> = HashMap::new();
    // names of their own, shared where the originals shared one, and the wiring between the copies
    let mut names = crate::mech::Names::of(doc);
    let mut shared: HashMap<String, (String, Option<String>)> = HashMap::new();
    // the names that stay are taken first: a copy renamed early must not take a name another one keeps
    let mut kept: std::collections::HashSet<String> = std::collections::HashSet::new();
    // an entity joined keeps the name it has on the map: things of the piece sharing it share it too
    for h in parts.owners.iter().filter(|(id, _)| into.contains_key(*id)).map(|(_, h)| h) {
        if let Some(old) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) {
            shared.insert(old, (h.get("targetname").unwrap_or("").to_string(), h.get(crate::mech::NAME_KEY).map(str::to_string)));
        }
    }
    if keep_names {
        let mut tried: std::collections::HashSet<String> = std::collections::HashSet::new();
        let heads = parts.points.iter().map(|(_, e)| e).filter(|e| !crate::rope::is_node(e)).map(|e| Head { kv: e.kv.clone(), conn: String::new() }).chain(parts.owners.values().cloned());
        for h in heads {
            let Some(old) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { continue };
            if tried.insert(old.clone()) && names.keep(&h) {
                kept.insert(old);
            }
        }
    }
    let mut rename = |h: &mut Head| {
        let Some(old) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { return };
        if let Some((t, plain)) = shared.get(&old) {
            h.set("targetname", t.clone());
            if let Some(p) = plain {
                h.set(crate::mech::NAME_KEY, p.clone());
            }
            return;
        }
        if !kept.contains(&old) {
            names.fresh_copy(h);
        }
        shared.insert(old, (h.get("targetname").unwrap_or("").to_string(), h.get(crate::mech::NAME_KEY).map(str::to_string)));
    };
    let mut heads: Vec<(u64, Head)> = Vec::new();
    for (src_id, e) in parts.points.iter_mut() {
        let node = crate::rope::is_node(e);
        let mut h = Head { kv: std::mem::take(&mut e.kv), conn: e.conn() };
        // rope nodes are named below, with the links between them
        if !node {
            rename(&mut h);
        }
        e.kv = h.kv.clone();
        heads.push((*src_id, h));
    }
    for (src_id, h) in parts.owners.iter_mut() {
        if !into.contains_key(src_id) {
            rename(h);
        }
        heads.push((*src_id, h.clone()));
    }
    let map = crate::mech::copied_names(src, &heads.iter().map(|(s, h)| (*s, h)).collect::<Vec<_>>());
    let (nl, sep) = (doc.line_break().to_string(), doc.output_sep());
    let word_of_name = |n: &str| heads.iter().find(|(_, h)| h.get("targetname").is_some_and(|t| t.eq_ignore_ascii_case(n))).map(|(_, h)| crate::mech::word_of(h));
    let mut note = |from: &'static str, conn: &str| {
        if inner.is_none() {
            inner = crate::outputs::rows(conn).iter().find_map(|r| map.values().any(|v| v.eq_ignore_ascii_case(&r.target)).then(|| word_of_name(&r.target)).flatten()).map(|to| (from, to));
        }
    };
    for (_, e) in parts.points.iter_mut() {
        let conn = e.conn();
        if !conn.is_empty() && !map.is_empty() {
            let now = crate::mech::retarget(&conn, &map, &nl, sep);
            note(crate::mech::word_of(&Head { kv: e.kv.clone(), conn: String::new() }), &now);
            e.set_conn(&now);
        }
        crate::mech::retarget_keys(&mut e.kv, &map);
    }
    for h in parts.owners.values_mut() {
        if !h.conn.is_empty() && !map.is_empty() {
            h.conn = crate::mech::retarget(&h.conn, &map, &nl, sep);
            note(crate::mech::word_of(h), &h.conn);
        }
        crate::mech::retarget_keys(&mut h.kv, &map);
    }
    let inside = own_names(&parts);
    let present: std::collections::HashSet<String> = doc.heads().iter().filter_map(|(_, h)| h.get("targetname").map(str::to_ascii_lowercase)).collect();
    for h in heads_of(&parts) {
        for n in aims(&h).into_iter().filter(|n| !n.contains('*')) {
            let l = n.to_ascii_lowercase();
            if !inside.contains(&l) && !present.contains(&l) && !missing.iter().any(|m: &String| m.eq_ignore_ascii_case(&n)) {
                missing.push(n);
            }
        }
    }
    let mut things: HashMap<u64, crate::rope::Copied> = HashMap::new();
    let was = |src_id: u64| src.head(src_id).and_then(|h| h.get("targetname").map(str::to_string));
    for (src_id, e) in &parts.points {
        let id = doc.alloc_id();
        let mut e = editor::clone_for_copy(e);
        e.set("id", id.to_string());
        if !crate::rope::is_node(&e) {
            things.insert(*src_id, crate::rope::Copied { id, was: was(*src_id), name: e.get("targetname").map(str::to_string) });
        }
        ids.insert(*src_id, id);
        ents.push((id, Some(e)));
        new_points.push(id);
    }
    for (src_id, o) in into {
        if let Some(id) = o.entity() {
            ids.insert(*src_id, id);
        }
    }
    for (src_id, h) in &parts.owners {
        let id = *ids.entry(*src_id).or_insert_with(|| doc.alloc_id());
        things.insert(*src_id, crate::rope::Copied { id, was: was(*src_id), name: h.get("targetname").map(str::to_string) });
    }
    // ends on things of the piece go on their copies, the rest hang free
    crate::rope::copied_with(&mut names, &mut ents, &things);
    for ((t, o), src_sid) in parts.solids.iter().zip(&parts.solid_ids) {
        let (fresh, first) = brushedit::renumber(t, || doc.alloc_id());
        let owner = match o {
            None => SolidOwner::World,
            Some(src_id) if into.contains_key(src_id) => into[src_id].clone(),
            Some(src_id) => {
                let id = *ids.entry(*src_id).or_insert_with(|| doc.alloc_id());
                let h = &parts.owners[src_id];
                SolidOwner::New { id, kv: h.kv.clone(), conn: h.conn.clone() }
            }
        };
        ids.insert(*src_sid, first);
        solids.push((first, Some(fresh), owner));
        new_solids.push(first);
    }
    // a road or water copied whole stays one, its record on the copies; otherwise the record does not go
    let mut dropped = Vec::new();
    for (id, e) in ents.iter_mut() {
        if let Some(e) = e.as_mut() {
            if !crate::shape::renumber_record(e, &ids) {
                dropped.push(*id);
            }
        }
    }
    ents.retain(|(id, _)| !dropped.contains(id));
    new_points.retain(|id| !dropped.contains(id));
    Placed { ents, solids, new_points, new_solids, ids, inner, missing }
}

/// A wire from the piece to a thing on the map the piece does not take along.
#[derive(Clone, Debug)]
pub struct Link {
    pub from: &'static str,
    pub target: String,
    pub shown: String,
}

/// The piece about to be saved and the wires it would lose, for the window to ask about.
pub struct Outside {
    pub name: String,
    pub replace: Option<String>,
    pub links: Vec<Link>,
    /// How many things «Добавить в выделение» takes in: all the wires lead to, wire after wire.
    pub more: usize,
}

pub static OUTSIDE: Mutex<Option<Outside>> = Mutex::new(None);

fn heads_of(parts: &Parts) -> Vec<Head> {
    parts.points.iter().map(|(_, e)| Head { kv: e.kv.clone(), conn: e.conn() }).chain(parts.owners.values().cloned()).collect()
}

/// Names the piece's wires and name keys point at; a name with `*` stands for every name it matches.
fn aims(h: &Head) -> Vec<String> {
    let mut v: Vec<String> = crate::outputs::rows(&h.conn).into_iter().map(|r| r.target).collect();
    v.extend(crate::mech::NAME_REFS.iter().filter_map(|k| h.get(k).map(str::to_string)));
    v.retain(|n| !n.is_empty() && !n.starts_with('!'));
    v
}

/// Whether a wire's target `aim` reaches `name`, both lower case. As in the game, everything from a `*` on
/// matches anything: `lampa*` reaches `lampa`, `lampa_2` and `lampa-ulica`.
fn matches(aim: &str, name: &str) -> bool {
    match aim.split_once('*') {
        Some((head, _)) => name.starts_with(head),
        None => aim == name,
    }
}

fn own_names(parts: &Parts) -> std::collections::HashSet<String> {
    heads_of(parts).iter().filter_map(|h| h.get("targetname").map(str::to_ascii_lowercase)).filter(|n| !n.is_empty()).collect()
}

/// What the piece's wires reach on this map that the piece does not hold.
fn outside(parts: &Parts, doc: &Doc) -> Vec<Link> {
    let inside = own_names(parts);
    let mut out: Vec<Link> = Vec::new();
    for h in heads_of(parts) {
        for n in aims(&h) {
            let low = n.to_ascii_lowercase();
            if inside.contains(&low) || out.iter().any(|l| l.target.eq_ignore_ascii_case(&n)) {
                continue;
            }
            // a wire that is already empty on this map is not lost by leaving the piece
            let hit = |t: &Head| t.get("targetname").map(str::to_ascii_lowercase).is_some_and(|x| !inside.contains(&x) && matches(&low, &x));
            let Some((_, t)) = doc.heads().into_iter().find(|(_, t)| hit(t)) else { continue };
            let shown = if low.contains('*') { n.clone() } else { crate::mech::shown_name(&t) };
            out.push(Link { from: crate::mech::word_of(&h), target: n.clone(), shown });
        }
    }
    out
}

/// The plain sentence for a lost wire.
pub fn link_text(l: &Link) -> String {
    format!("{} в заготовке связана с «{}» — этого нет в заготовке. Добавьте в выделение, иначе на другой карте связь останется пустой.", l.from, l.shown)
}

/// Everything the wires lead to from `names` on, wire after wire, that `inside` (names, lower case) does not
/// already hold: (point things, brush entities).
fn reach(doc: &Doc, names: &[String], inside: &std::collections::HashSet<String>) -> (Vec<u64>, Vec<u64>) {
    let mut by: HashMap<String, Vec<(u64, Head)>> = HashMap::new();
    for (id, h) in doc.heads() {
        if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) {
            by.entry(n).or_default().push((id, h));
        }
    }
    let mut seen = inside.clone();
    let mut todo: Vec<String> = names.iter().map(|n| n.to_ascii_lowercase()).filter(|n| seen.insert(n.clone())).collect();
    let (mut points, mut owners) = (Vec::new(), Vec::new());
    while let Some(n) = todo.pop() {
        if n.contains('*') {
            // each pattern looks over the map's names once; what it matches is followed like a plain name
            for name in by.keys().filter(|k| matches(&n, k)) {
                if seen.insert(name.clone()) {
                    todo.push(name.clone());
                }
            }
            continue;
        }
        for (id, h) in by.get(&n).into_iter().flatten() {
            if doc.is_point(*id) { points.push(*id) } else { owners.push(*id) }
            for a in aims(h) {
                let a = a.to_ascii_lowercase();
                if seen.insert(a.clone()) {
                    todo.push(a);
                }
            }
        }
    }
    points.sort_unstable();
    points.dedup();
    owners.sort_unstable();
    owners.dedup();
    (points, owners)
}

fn include(world: &mut World, names: &[String]) -> ActionResult {
    let (ids, brushes) = chosen(world);
    let (points, solids) = {
        let ed = world.resource::<Editor>();
        let inside = own_names(&Parts::of(&ed.doc, &ids, &brushes));
        let (points, owners) = reach(&ed.doc, names, &inside);
        let solids: Vec<u64> = ed.doc.solids().filter(|(_, o)| o.entity().is_some_and(|e| owners.contains(&e))).map(|(id, _)| id).collect();
        (points, solids)
    };
    let before = world.resource::<Selection>().ids.clone();
    if !solids.is_empty() {
        let first = solids.first().copied();
        crate::brushes::select(world, solids.clone(), true, first, None);
    }
    let blocks = sorted(&world.resource::<crate::brushes::BrushSel>().ids);
    if blocks.is_empty() {
        world.resource_mut::<Selection>().ids.extend(points.iter().copied());
        *ALSO.lock().unwrap() = None;
    } else {
        // things and blocks are not selected together: the things are kept beside the blocks for the save
        let things: Vec<u64> = before.iter().copied().chain(points.iter().copied()).collect();
        *ALSO.lock().unwrap() = Some((things, blocks.clone()));
    }
    let mut notice = None;
    if !points.is_empty() || !solids.is_empty() {
        let n = points.len() + solids.iter().filter_map(|s| world.resource::<Editor>().doc.solid_owner(*s).and_then(|o| o.entity())).collect::<std::collections::HashSet<u64>>().len();
        notice = Some(format!("Добавлено в заготовку: {n} {}", crate::names::plural(n, "вещь", "вещи", "вещей")));
    }
    Ok(json!({"things": points, "brushes": solids, "notice": notice}))
}
// ------------------------------------------------------------------------------------------ picture

/// A small drawing of the prefab seen from above and aside: every block as a box, the things as dots.
fn picture(p: &Parts) -> image::RgbaImage {
    const W: u32 = 160;
    const H: u32 = 120;
    let mut img = image::RgbaImage::from_pixel(W, H, image::Rgba([40, 43, 48, 255]));
    let (lo, hi) = p.bounds();
    let boxes: Vec<(V3, V3)> = p.solids.iter().filter_map(|(t, _)| solid_box(t)).collect();
    // view from the south-west, 30° from above
    let (cy, sy) = (std::f64::consts::FRAC_PI_4.cos(), std::f64::consts::FRAC_PI_4.sin());
    let (ce, se) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let proj = |q: V3| -> (f64, f64, f64) {
        let x = q[0] * cy - q[1] * sy;
        let d = q[0] * sy + q[1] * cy;
        (x, -(q[2] * ce + d * se), d * ce - q[2] * se)
    };
    let mut corners: Vec<(f64, f64)> = Vec::new();
    for a in [lo[0], hi[0]] {
        for b in [lo[1], hi[1]] {
            for c in [lo[2], hi[2]] {
                let (x, y, _) = proj([a, b, c]);
                corners.push((x, y));
            }
        }
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for (x, y) in &corners {
        x0 = x0.min(*x);
        x1 = x1.max(*x);
        y0 = y0.min(*y);
        y1 = y1.max(*y);
    }
    let k = ((W as f64 - 16.0) / (x1 - x0).max(1.0)).min((H as f64 - 16.0) / (y1 - y0).max(1.0));
    let to_px = |q: V3| -> (f64, f64) {
        let (x, y, _) = proj(q);
        ((x - (x0 + x1) / 2.0) * k + W as f64 / 2.0, (y - (y0 + y1) / 2.0) * k + H as f64 / 2.0)
    };
    // far boxes first
    let mut order: Vec<&(V3, V3)> = boxes.iter().collect();
    order.sort_by(|a, b| {
        let da = proj([(a.0[0] + a.1[0]) / 2.0, (a.0[1] + a.1[1]) / 2.0, (a.0[2] + a.1[2]) / 2.0]).2;
        let db = proj([(b.0[0] + b.1[0]) / 2.0, (b.0[1] + b.1[1]) / 2.0, (b.0[2] + b.1[2]) / 2.0]).2;
        db.total_cmp(&da)
    });
    for (l, h) in order {
        let top = [[l[0], l[1], h[2]], [h[0], l[1], h[2]], [h[0], h[1], h[2]], [l[0], h[1], h[2]]];
        let south = [[l[0], l[1], l[2]], [h[0], l[1], l[2]], [h[0], l[1], h[2]], [l[0], l[1], h[2]]];
        let west = [[l[0], l[1], l[2]], [l[0], h[1], l[2]], [l[0], h[1], h[2]], [l[0], l[1], h[2]]];
        for (face, shade) in [(west, 120u8), (south, 150), (top, 200)] {
            let q: Vec<(f64, f64)> = face.iter().map(|c| to_px(*c)).collect();
            fill(&mut img, &q, [shade, shade.saturating_sub(18), shade.saturating_sub(48)]);
        }
    }
    for (_, e) in &p.points {
        if let Some(o) = e.vec3("origin") {
            let (x, y) = to_px([o[0] as f64, o[1] as f64, o[2] as f64]);
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let (px, py) = (x as i32 + dx, y as i32 + dy);
                    if dx * dx + dy * dy <= 5 && px >= 0 && py >= 0 && (px as u32) < W && (py as u32) < H {
                        img.put_pixel(px as u32, py as u32, image::Rgba([250, 205, 70, 255]));
                    }
                }
            }
        }
    }
    img
}

/// A convex polygon, its edge a shade darker.
fn fill(img: &mut image::RgbaImage, q: &[(f64, f64)], c: [u8; 3]) {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let y0 = q.iter().map(|p| p.1).fold(f64::MAX, f64::min).floor().max(0.0) as i32;
    let y1 = q.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil().min(h as f64 - 1.0) as i32;
    for y in y0..=y1 {
        let fy = y as f64 + 0.5;
        let mut xs: Vec<f64> = Vec::new();
        for i in 0..q.len() {
            let (a, b) = (q[i], q[(i + 1) % q.len()]);
            if (a.1 <= fy && b.1 > fy) || (b.1 <= fy && a.1 > fy) {
                xs.push(a.0 + (fy - a.1) / (b.1 - a.1) * (b.0 - a.0));
            }
        }
        if xs.len() < 2 {
            continue;
        }
        let (l, r) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
        for x in (l.round() as i32).max(0)..=(r.round() as i32).min(w - 1) {
            let edge = x == l.round() as i32 || x == r.round() as i32;
            let k = if edge { 0.7 } else { 1.0 };
            img.put_pixel(x as u32, y as u32, image::Rgba([(c[0] as f64 * k) as u8, (c[1] as f64 * k) as u8, (c[2] as f64 * k) as u8, 255]));
        }
    }
}

pub fn asked() -> bool {
    ASK.swap(false, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"3\"\n\t\t\t\"plane\" \"(100 200 16) (164 200 16) (164 136 16)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"4\"\n\t\t\t\"plane\" \"(100 136 0) (164 136 0) (164 200 0)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"5\"\n\t\t\t\"plane\" \"(100 200 16) (100 136 16) (100 136 0)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"6\"\n\t\t\t\"plane\" \"(164 200 0) (164 136 0) (164 136 16)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"7\"\n\t\t\t\"plane\" \"(164 200 16) (100 200 16) (100 200 0)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t\t\"plane\" \"(164 136 0) (100 136 0) (100 136 16)\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}\n\t}\n}\nentity\n{\n\t\"id\" \"10\"\n\t\"classname\" \"info_player_start\"\n\t\"angles\" \"0 90 0\"\n\t\"origin\" \"132 168 16\"\n}\n";

    #[test]
    fn wires_out_of_the_piece_are_found() {
        let map = format!("{ROOM}entity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_door\"\n\t\"targetname\" \"vorota_1\"\n}}\nentity\n{{\n\t\"id\" \"21\"\n\t\"classname\" \"logic_relay\"\n\t\"targetname\" \"r1\"\n\tconnections\n\t{{\n\t\t\"OnTrigger\" \"vorota_1,Open,,0,-1\"\n\t\t\"OnTrigger\" \"r1,Kill,,0,-1\"\n\t\t\"OnTrigger\" \"nowhere,Open,,0,-1\"\n\t\t\"OnTrigger\" \"!activator,Use,,0,-1\"\n\t}}\n\t\"origin\" \"0 0 0\"\n}}\n");
        let doc = Doc::from_text(PathBuf::from("m.vmf"), map).unwrap();
        let p = Parts::of(&doc, &[21], &[]);
        let out = outside(&p, &doc);
        assert_eq!(out.iter().map(|l| l.target.as_str()).collect::<Vec<_>>(), vec!["vorota_1"]);
        assert!(link_text(&out[0]).contains("«vorota_1»"));
        assert!(outside(&Parts::of(&doc, &[20, 21], &[]), &doc).is_empty());
    }
    #[test]
    fn adding_takes_in_all_the_wires_lead_to() {
        let ent = |id: u32, class: &str, name: &str, conn: &str| format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\tconnections\n\t{{\n{conn}\t}}\n\t\"origin\" \"0 0 0\"\n}}\n");
        let map = format!(
            "{ROOM}{}{}{}{}{}",
            ent(21, "logic_relay", "r1", "\t\t\"OnTrigger\" \"vorota_1,Open,,0,-1\"\n"),
            ent(20, "logic_relay", "vorota_1", "\t\t\"OnTrigger\" \"lampa,TurnOn,,0,-1\"\n\t\t\"OnTrigger\" \"r1,Kill,,0,-1\"\n"),
            ent(22, "light", "lampa", "\t\t\"OnTrigger\" \"zvuk,PlaySound,,0,-1\"\n"),
            ent(23, "ambient_generic", "zvuk", ""),
            ent(24, "light", "drugaya", ""),
        );
        let doc = Doc::from_text(PathBuf::from("m.vmf"), map).unwrap();
        let inside = own_names(&Parts::of(&doc, &[21], &[]));
        let (points, owners) = reach(&doc, &["vorota_1".into()], &inside);
        // the door, the lamp it lights and the sound the lamp plays; not the piece itself, not the unwired lamp
        assert_eq!(points, vec![20, 22, 23]);
        assert!(owners.is_empty());
    }
    #[test]
    fn a_wire_with_a_star_reaches_every_name_it_matches() {
        let ent = |id: u32, class: &str, name: &str, conn: &str| format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\tconnections\n\t{{\n{conn}\t}}\n\t\"origin\" \"0 0 0\"\n}}\n");
        let map = format!(
            "{ROOM}{}{}{}{}{}{}",
            ent(21, "logic_relay", "r1", "\t\t\"OnTrigger\" \"Ulica*,TurnOn,,0,-1\"\n"),
            ent(22, "light", "ulica_1", ""),
            ent(23, "light", "ULICA_2", "\t\t\"OnTrigger\" \"zvuk,PlaySound,,0,-1\"\n"),
            ent(24, "ambient_generic", "zvuk", ""),
            ent(25, "light", "dom_ulica", ""),
            ent(26, "logic_relay", "ulica_svoya", "\t\t\"OnTrigger\" \"r1,Trigger,,0,-1\"\n"),
        );
        let doc = Doc::from_text(PathBuf::from("m.vmf"), map).unwrap();
        let piece = Parts::of(&doc, &[21], &[]);
        let out = outside(&piece, &doc);
        assert_eq!(out.iter().map(|l| (l.target.as_str(), l.shown.as_str())).collect::<Vec<_>>(), vec![("Ulica*", "Ulica*")]);
        let names: Vec<String> = out.iter().map(|l| l.target.clone()).collect();
        let (points, _) = reach(&doc, &names, &own_names(&piece));
        // both lamps the pattern matches, the sound one of them plays and the relay; not the name that only
        // contains it
        assert_eq!(points, vec![22, 23, 24, 26]);
        // a pattern that matches only what the piece holds loses nothing
        assert!(outside(&Parts::of(&doc, &[21, 22, 23, 24, 26], &[]), &doc).is_empty());
        assert!(matches("lampa*", "lampa") && matches("la*pa", "lazzz") && matches("*", "x") && !matches("lampa*", "lamp"));
    }
    #[test]
    fn a_road_copied_whole_stays_a_road() {
        let rec = |id: u64, ids: &str| {
            format!(
                "entity
{{
	\"id\" \"{id}\"
	\"classname\" \"info_null\"
	\"origin\" \"132 168 0\"
	\"rh_shape\" \"road closed=0 depth=96 bank=1 level=0 auto=1 margin=0 mat=0 edge=0\"
	\"rh_pts\" \"100 168 0 64;164 168 0 64;\"
	\"rh_ids\" \"{ids}\"
	\"rh_road\" \"lift=9;ids={};\"
}}
",
                crate::road::ids_mark(ids)
            )
        };
        // 30 is the road of block 2; 31 also lists a block the copy does not take
        let doc = Doc::from_text(PathBuf::from("r.vmf"), format!("{ROOM}{}{}", rec(30, "2;"), rec(31, "2;99;"))).unwrap();
        let ids = |p: &Parts| p.points.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        assert!(ids(&Parts::of(&doc, &[], &[2])).contains(&30));
        assert!(!ids(&Parts::of(&doc, &[], &[2])).contains(&31));
        // a record taken without its blocks stays behind
        assert!(ids(&Parts::of(&doc, &[30, 31], &[])).is_empty());
        let piece = Doc::from_text(PathBuf::from("p.vmf"), Parts::of(&doc, &[], &[2]).text("
")).unwrap();
        let mut to = Doc::from_text(PathBuf::from("t.vmf"), ROOM.to_string()).unwrap();
        let placed = plan(&mut to, &piece, &Rigid::translate([1000.0, 0.0, 0.0]), 1, false);
        let (_, e) = placed.ents.iter().find(|(_, e)| e.as_ref().is_some_and(crate::shape::is_record)).unwrap();
        let (s, got, _, _) = crate::shape::parse(e.as_ref().unwrap()).unwrap();
        assert_eq!(got, placed.new_solids);
        assert_ne!(got, vec![2]);
        assert_eq!(s.pts[0], [1100.0, 168.0, 0.0]);
        assert!(!s.more.stale && s.more.lift == 9.0, "the copy keeps its settings");
    }

    #[test]
    fn parts_stand_on_their_bottom_middle() {
        let doc = Doc::from_text(PathBuf::from("t.vmf"), ROOM.to_string()).unwrap();
        let p = Parts::whole(&doc);
        assert_eq!(p.bounds(), ([100.0, 136.0, 0.0], [164.0, 200.0, 16.0]));
        let z = p.moved(&Rigid::translate([-132.0, -168.0, 0.0]), None);
        assert_eq!(z.bounds(), ([-32.0, -32.0, 0.0], [32.0, 32.0, 16.0]));
        let back = Doc::from_text(PathBuf::from("z.vmf"), z.text("\n")).unwrap();
        let again = Parts::whole(&back);
        assert_eq!(again.solids.len(), 1);
        assert_eq!(again.points[0].1.vec3("origin"), Some([0.0, 0.0, 16.0]));
        // a quarter turn about the vertical turns what the spawn faces too
        let turned = again.moved(&Rigid { r: Rigid::rot_z(90.0, [0.0; 3]).r, t: [500.0, 0.0, 0.0], lock: true }, None);
        assert_eq!(turned.points[0].1.vec3("origin"), Some([500.0, 0.0, 16.0]));
        let a: Vec<f32> = turned.points[0].1.get("angles").unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        assert!((a[1].rem_euclid(360.0) - 180.0).abs() < 0.01, "{a:?}");
        let img = picture(&again);
        assert!(img.pixels().any(|p| p.0[0] > 150), "the box is drawn");
    }
}
