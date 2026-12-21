//! Copies of the map over time: numbered versions beside it, backups made on save, the autosave and the
//! saved variants; what each would change if restored; and pieces of maps carried between files.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{files, recent, time};
use crate::actions::ActionResult;
use crate::doc::{Doc, Ent, SolidOwner};
use crate::editor::{Editor, Selection};

// ------------------------------------------------------------------------------------------ versions

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct VersionReq {}

/// `name_v012.vmf` for `name.vmf` or `name_v011.vmf`: the number after the highest one in the folder.
pub fn next_version(map: &Path) -> PathBuf {
    let dir = map.parent().map(Path::to_path_buf).unwrap_or_default();
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    let base = version_of(&stem).map(|(b, _)| b).unwrap_or(stem);
    let top = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf")) {
                return None;
            }
            let s = p.file_stem()?.to_string_lossy().to_string();
            version_of(&s).filter(|(b, _)| b.eq_ignore_ascii_case(&base)).map(|(_, n)| n)
        })
        .max()
        .unwrap_or(0);
    dir.join(format!("{base}_v{:03}.vmf", top + 1))
}

/// "name_v012" → ("name", 12).
fn version_of(stem: &str) -> Option<(String, u32)> {
    let (b, n) = stem.rsplit_once("_v")?;
    (!b.is_empty() && !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())).then(|| (b.to_string(), n.parse().ok())).and_then(|(b, n)| n.map(|n| (b, n)))
}

pub fn save_version(world: &mut World, _: VersionReq) -> ActionResult {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    if is_view_copy(&ed.doc.path) {
        return Err(VIEW_COPY_SAVE.into());
    }
    let target = next_version(&ed.doc.path);
    let text = ed.doc.render();
    crate::doc::write_atomic(&target, &text, None)?;
    let name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    crate::wlog!("версия {}", target.display());
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Версия записана: {name}"));
    Ok(json!({"version": target.display().to_string(), "bytes": text.len()}))
}

// ------------------------------------------------------------------------------------------ backups

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackupsReq {
    /// Everything there is to go back to, newest first, with what each would change.
    List,
    /// What restoring `file` (or the variant named `file`) would do.
    Diff { file: String },
    /// Put the map back as `file` has it, as one undo step; nothing is written to disk.
    Restore { file: String },
    /// Open `file` in a tab of its own, to pick things from it and copy them over.
    Open { file: String },
    Show {
        #[serde(default)]
        show: Option<bool>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum CopyKind {
    Backup,
    Autosave,
    Version,
    Variant,
}

impl CopyKind {
    pub fn code(&self) -> &'static str {
        match self {
            CopyKind::Backup => "backup",
            CopyKind::Autosave => "autosave",
            CopyKind::Version => "version",
            CopyKind::Variant => "variant",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            CopyKind::Backup => "копия при сохранении",
            CopyKind::Autosave => "автокопия",
            CopyKind::Version => "версия",
            CopyKind::Variant => "вариант",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Copy {
    pub kind: CopyKind,
    /// The file; for a variant, its snapshot.
    pub file: PathBuf,
    pub name: String,
    pub time: SystemTime,
    pub bytes: u64,
}

pub fn list(world: &World) -> Vec<Copy> {
    let Some(map) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return Vec::new() };
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let meta = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
    let mut out = Vec::new();
    for e in std::fs::read_dir(files::backups_dir(&map)).into_iter().flatten().flatten() {
        let p = e.path();
        let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if n.starts_with(&format!("{stem}.")) && n.to_ascii_lowercase().ends_with(".vmf") {
            if let Some((t, b)) = meta(&p) {
                out.push(Copy { kind: CopyKind::Backup, file: p, name: n, time: t, bytes: b });
            }
        }
    }
    let auto = world.resource::<crate::Autosave>().file.clone();
    if let Some((t, b)) = meta(&auto) {
        out.push(Copy { kind: CopyKind::Autosave, name: auto.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), file: auto, time: t, bytes: b });
    }
    let base = version_of(&stem).map(|(b, _)| b).unwrap_or(stem.clone());
    if let Some(dir) = map.parent() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let s = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let is_version = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf")) && version_of(&s).is_some_and(|(b, _)| b.eq_ignore_ascii_case(&base));
            if is_version && !recent::same_path(&p, &map) {
                if let Some((t, b)) = meta(&p) {
                    out.push(Copy { kind: CopyKind::Version, name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), file: p, time: t, bytes: b });
                }
            }
        }
    }
    for v in crate::work::variants(world) {
        let t = time::from_unix(v.time);
        let b = std::fs::metadata(&v.file).map(|m| m.len()).unwrap_or(0);
        out.push(Copy { kind: CopyKind::Variant, file: v.file, name: v.name, time: t, bytes: b });
    }
    out.sort_by(|a, b| b.time.cmp(&a.time));
    out
}

/// What restoring a copy would do to the map as it is now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub add: usize,
    pub remove: usize,
    pub change: usize,
    pub brushes_add: usize,
    pub brushes_remove: usize,
    pub brushes_change: usize,
    /// Changes to brush entities' own keys, which the editor does not touch.
    pub skipped: usize,
}

impl Diff {
    pub fn json(&self) -> Value {
        json!({"add": self.add, "remove": self.remove, "change": self.change,
               "brushes_add": self.brushes_add, "brushes_remove": self.brushes_remove, "brushes_change": self.brushes_change, "skipped": self.skipped})
    }

    pub fn is_empty(&self) -> bool {
        self.add + self.remove + self.change + self.brushes_add + self.brushes_remove + self.brushes_change == 0
    }
}

/// The open map's things, for comparing away from the main thread.
pub struct Snap {
    pub rev: u64,
    pub points: HashMap<u64, Ent>,
    pub brush_ents: std::collections::HashSet<u64>,
    pub solids: HashMap<u64, (String, SolidOwner)>,
}

pub fn snap(ed: &Editor) -> Snap {
    let points = ed.doc.points().map(|(id, e)| (id, e.clone())).collect::<HashMap<_, _>>();
    let solids: HashMap<u64, (String, SolidOwner)> = ed.doc.solids().filter_map(|(id, o)| Some((id, (ed.doc.solid(id)?.to_string(), o.clone())))).collect();
    let brush_ents = solids.values().filter_map(|(_, o)| o.entity()).collect();
    Snap { rev: ed.revision, points, brush_ents, solids }
}

/// The states that would bring `now` to `other`: point entities, then brushes with the owner each goes to.
type Plan = (Vec<(u64, Option<Ent>)>, Vec<(u64, Option<String>, SolidOwner)>, Diff);

fn plan(now: &Snap, other: &Doc) -> Plan {
    let mut d = Diff::default();
    let mut ents = Vec::new();
    for (id, e) in other.points() {
        if now.brush_ents.contains(&id) {
            d.skipped += 1;
            continue;
        }
        match now.points.get(&id) {
            Some(have) if have == e => {}
            Some(_) => {
                d.change += 1;
                ents.push((id, Some(e.clone())));
            }
            None => {
                d.add += 1;
                ents.push((id, Some(e.clone())));
            }
        }
    }
    let theirs: std::collections::HashSet<u64> = other.points().map(|(id, _)| id).collect();
    for id in now.points.keys() {
        if !theirs.contains(id) {
            d.remove += 1;
            ents.push((*id, None));
        }
    }
    let mut solids = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (id, owner) in other.solids() {
        seen.insert(id);
        let Some(text) = other.solid(id) else { continue };
        let owner = match owner {
            SolidOwner::World => SolidOwner::World,
            o => {
                let eid = o.entity().unwrap();
                if now.brush_ents.contains(&eid) {
                    SolidOwner::Entity(eid)
                } else {
                    SolidOwner::New { id: eid, kv: other.owner_kv(o).unwrap_or_default(), conn: other.owner_conn(o) }
                }
            }
        };
        match now.solids.get(&id) {
            Some((t, _)) if t == text => {}
            Some(_) => {
                d.brushes_change += 1;
                solids.push((id, Some(text.to_string()), owner));
            }
            None => {
                d.brushes_add += 1;
                solids.push((id, Some(text.to_string()), owner));
            }
        }
    }
    for (id, (_, o)) in &now.solids {
        if !seen.contains(id) {
            d.brushes_remove += 1;
            solids.push((*id, None, o.clone()));
        }
    }
    (ents, solids, d)
}

/// A variant keeps only point entities: brushes stay as they are.
fn variant_doc(file: &Path) -> Result<Doc, String> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut text = String::from("world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n");
    for (id, e) in v["ents"].as_object().into_iter().flatten() {
        text.push_str("entity\n{\n");
        let mut has_id = false;
        for kv in e["kv"].as_array().into_iter().flatten() {
            let (k, val) = (kv[0].as_str().unwrap_or(""), kv[1].as_str().unwrap_or(""));
            has_id |= k == "id";
            text.push_str(&format!("\t\"{k}\" \"{val}\"\n"));
        }
        if !has_id {
            text.push_str(&format!("\t\"id\" \"{id}\"\n"));
        }
        text.push_str(e["subs"].as_str().unwrap_or(""));
        text.push_str("}\n");
    }
    Doc::from_text(file.to_path_buf(), text)
}

fn find(world: &World, file: &str) -> Result<Copy, String> {
    let all = list(world);
    all.iter()
        .find(|c| c.file.display().to_string() == file || recent::same_path(&c.file, Path::new(file)) || (c.kind == CopyKind::Variant && c.name == file))
        .cloned()
        .ok_or_else(|| format!("Нет такой копии этой карты: {file}"))
}

fn read_copy(c: &Copy) -> Result<Doc, String> {
    if c.kind == CopyKind::Variant {
        return variant_doc(&c.file);
    }
    let text = std::fs::read_to_string(&c.file).map_err(|e| format!("{}: {e}", c.file.display()))?;
    Doc::from_text(c.file.clone(), text).map_err(|e| format!("{}: {e}", c.file.display()))
}

fn diff_of(now: &Snap, c: &Copy) -> Result<Diff, String> {
    let doc = read_copy(c)?;
    let (_, mut solids, mut d) = plan(now, &doc);
    if c.kind == CopyKind::Variant {
        solids.clear();
        d.brushes_add = 0;
        d.brushes_change = 0;
        d.brushes_remove = 0;
    }
    let _ = solids;
    Ok(d)
}

/// Comparisons made in the background for the window; keyed by file, its time and the map's revision.
#[derive(Resource, Default)]
pub struct Diffs {
    pub snap: Option<Arc<Snap>>,
    pub done: Arc<Mutex<HashMap<(PathBuf, SystemTime, u64), Result<Diff, String>>>>,
    pub running: std::collections::HashSet<(PathBuf, SystemTime, u64)>,
    pub show: bool,
    /// What the window lists; read from disk by `ui::files_win::refresh`.
    pub list: Vec<Copy>,
}

impl Diffs {
    /// The comparison of a copy, started in the background the first time it is asked for.
    pub fn get(&mut self, world_snap: impl FnOnce() -> Snap, rev: u64, c: &Copy) -> Option<Result<Diff, String>> {
        let key = (c.file.clone(), c.time, rev);
        if let Some(r) = self.done.lock().unwrap().get(&key) {
            return Some(r.clone());
        }
        if self.running.contains(&key) {
            return None;
        }
        if self.snap.as_ref().is_none_or(|s| s.rev != rev) {
            self.snap = Some(Arc::new(world_snap()));
        }
        let snap = self.snap.clone().unwrap();
        let done = self.done.clone();
        let c = c.clone();
        self.running.insert(key.clone());
        crate::bg::spawn(move || {
            let r = diff_of(&snap, &c);
            done.lock().unwrap().insert(key, r);
        });
        None
    }
}

pub fn backups(world: &mut World, r: BackupsReq) -> ActionResult {
    match r {
        BackupsReq::Show { show } => {
            let mut d = world.resource_mut::<Diffs>();
            d.show = show.unwrap_or(!d.show);
            Ok(json!({"show": d.show}))
        }
        BackupsReq::List => {
            let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
            let now = snap(ed);
            let all = list(world);
            Ok(json!(all.iter().map(|c| {
                let d = diff_of(&now, c);
                json!({"kind": c.kind.code(), "name": c.name, "file": c.file.display().to_string(), "time": time::unix(c.time),
                       "when": time::when(c.time), "bytes": c.bytes, "diff": d.as_ref().map(Diff::json).unwrap_or_else(|e| json!({"error": e}))})
            }).collect::<Vec<_>>()))
        }
        BackupsReq::Diff { file } => {
            let c = find(world, &file)?;
            let now = snap(world.get_resource::<Editor>().ok_or("Карта не открыта")?);
            Ok(json!({"file": c.file.display().to_string(), "kind": c.kind.code(), "diff": diff_of(&now, &c)?.json()}))
        }
        BackupsReq::Restore { file } => {
            let c = find(world, &file)?;
            if c.kind == CopyKind::Variant {
                return crate::work::variant_restore(world, &c.name, false);
            }
            let doc = read_copy(&c)?;
            let now = snap(world.get_resource::<Editor>().ok_or("Карта не открыта")?);
            let (ents, solids, d) = plan(&now, &doc);
            if d.is_empty() {
                return Ok(json!({"restored": c.name, "diff": d.json(), "note": "nothing differs"}));
            }
            let label = format!("Восстановление: {} ({})", time::when(c.time), c.kind.label());
            crate::editor::apply_mixed(world, &label, ents, solids)?;
            crate::wlog!("восстановлено из {}: {:?}", c.file.display(), d);
            world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Восстановлено из копии от {} — можно отменить", time::when(c.time)));
            Ok(json!({"restored": c.name, "diff": d.json()}))
        }
        BackupsReq::Open { file } => {
            let c = find(world, &file)?;
            let map = world.get_resource::<Editor>().ok_or("Карта не открыта")?.doc.path.clone();
            if is_view_copy(&map) {
                return Err("Это уже старая копия. Вернитесь во вкладку своей карты и откройте копии оттуда".into());
            }
            let to = put_view(&view_dir(), &map, &c)?;
            tidy_views(&to);
            world.resource_mut::<Diffs>().show = false;
            let mut a = world.resource_mut::<crate::actions::Actions>();
            a.push(crate::actions::Action::App(super::AppReq::Open { path: to.clone(), force: false }));
            a.last_ui = Some(format!(
                "Копия от {} открыта в новой вкладке, только для просмотра. Выделите нужное, {} — скопировать, вернитесь в свою карту и нажмите {} — на прежнее место",
                time::when(c.time),
                crate::cmds::kt(crate::cmds::Cmd::Copy),
                crate::cmds::kt(crate::cmds::Cmd::PastePlace)
            ));
            Ok(json!({"opened": to.display().to_string(), "kind": c.kind.code()}))
        }
    }
}

// ------------------------------------------------------------------------------------------ copies to look at

/// Copies opened beside the map live here, apart from the copies themselves: the backup, version or
/// autosave stays as it was whatever is done in the tab, and the tab cannot be saved (`is_view_copy`).
fn view_dir() -> PathBuf {
    super::data::dir().join("copies_view")
}

/// What a copy opened beside its map is: the map it belongs to and which copy of it. Same names of two
/// maps or two copies of one second must not lead to another's file.
fn view_key(map: &Path, c: &Copy) -> String {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string().replace('\\', "/").to_lowercase();
    let nanos = c.time.duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{}|{}|{}|{}|{}|{}", canon(map), c.kind.code(), canon(&c.file), c.name, nanos, c.bytes)
}

/// «дом — копия 12.12.2026 14-05-33 3fa9c1d2.vmf»: the tab shows the name; one file per copy, so opening it
/// again comes back to the same tab. The tail tells copies of same-named maps apart.
fn view_file(dir: &Path, map: &Path, c: &Copy) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "карта".into());
    let t = time::local(c.time);
    let kind = if c.kind == CopyKind::Variant { format!(" {}", c.name.chars().filter(|ch| ch.is_alphanumeric() || *ch == ' ').collect::<String>()) } else { String::new() };
    let tag = crate::crashcopy::fnv64(view_key(map, c).as_bytes()) >> 32;
    dir.join(format!("{stem} — копия{kind} {:02}.{:02}.{} {:02}-{:02}-{:02} {tag:08x}.vmf", t.d, t.mo, t.y, t.h, t.mi, t.s))
}

/// Beside each copy opened: which map and copy it is.
fn view_note(view: &Path) -> PathBuf {
    view.with_extension("from.json")
}

#[derive(serde::Serialize, Deserialize, PartialEq, Debug)]
struct ViewOf {
    map: PathBuf,
    key: String,
}

/// The copy `c` of `map` as a file of its own in `dir`. Written once: opened again it comes back to its
/// tab. The map's groups go along, so a group is still taken whole there.
fn put_view(dir: &Path, map: &Path, c: &Copy) -> Result<PathBuf, String> {
    let to = view_file(dir, map, c);
    let note = ViewOf { map: map.to_path_buf(), key: view_key(map, c) };
    let same = std::fs::read_to_string(view_note(&to)).ok().and_then(|t| serde_json::from_str::<ViewOf>(&t).ok()).is_some_and(|n| n == note);
    if to.exists() && same {
        return Ok(to);
    }
    let text = if c.kind == CopyKind::Variant { read_copy(c)?.render() } else { std::fs::read_to_string(&c.file).map_err(|e| format!("{}: {e}", c.file.display()))? };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    crate::doc::write_atomic(&to, &text, None)?;
    crate::doc::write_atomic(&view_note(&to), &serde_json::to_string_pretty(&note).unwrap_or_default(), None)?;
    let groups = crate::doc::groups_file(map);
    let theirs = crate::doc::groups_file(&to);
    match std::fs::read_to_string(&groups) {
        Ok(g) => {
            crate::doc::write_atomic(&theirs, &g, None)?;
        }
        Err(_) => {
            let _ = std::fs::remove_file(&theirs);
        }
    }
    Ok(to)
}

pub fn is_view_copy(path: &Path) -> bool {
    path.parent().is_some_and(|d| recent::same_path(d, &view_dir()))
}

/// The map a copy opened beside it belongs to; its project, content and groups serve the copy too.
pub fn view_source(path: &Path) -> Option<PathBuf> {
    if !is_view_copy(path) {
        return None;
    }
    let t = std::fs::read_to_string(view_note(path)).ok()?;
    serde_json::from_str::<ViewOf>(&t).ok().map(|n| n.map)
}

pub const VIEW_COPY_SAVE: &str = "Это старая копия, открытая только для просмотра: она не сохраняется. Выделите нужное, скопируйте и вставьте в свою карту на прежнее место — или «Сохранить как…» в новый файл";

pub const VIEW_COPY_NEW: &str = "Старая копия сохраняется только в новый файл: такой файл уже есть. Выберите другое имя";

/// Where a map may not be written from the tab of `current`. `open`: the files of the open tabs; `whole`:
/// the whole map is written («Сохранить как…»), else a part of it.
pub fn check_target(current: &Path, target: &Path, open: &[PathBuf], whole: bool) -> Result<(), String> {
    if is_view_copy(target) {
        return Err("В эту папку карты не сохраняются: выберите другую папку".into());
    }
    let from_view = is_view_copy(current);
    if from_view && target.exists() {
        return Err(VIEW_COPY_NEW.into());
    }
    // «Сохранить как…» over another open map is that map's tab taking the new file; from an old copy or with
    // a part of a map it would only spoil it
    if from_view || !whole {
        if open.iter().any(|o| recent::same_path(o, target)) {
            return Err("Эта карта открыта во вкладке: выберите другое имя".into());
        }
        if open.iter().filter_map(|o| view_source(o)).any(|m| recent::same_path(&m, target)) {
            return Err("Это карта, старая копия которой открыта во вкладке: выберите другое имя".into());
        }
    }
    Ok(())
}

/// Copies opened a month ago or more are not kept, unless one is open in a tab.
fn tidy_views(keep: &Path) {
    let month = std::time::Duration::from_secs(30 * 86400);
    let open: Vec<PathBuf> = crate::tabs::list().into_iter().map(|t| t.path).collect();
    for e in std::fs::read_dir(view_dir()).into_iter().flatten().flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf")) {
            continue;
        }
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > month);
        if old && !recent::same_path(&p, keep) && !open.iter().any(|o| recent::same_path(o, &p)) {
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(view_note(&p));
            let _ = std::fs::remove_file(crate::doc::groups_file(&p));
        }
    }
}

// ------------------------------------------------------------------------------------------ export / import

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ExportReq {
    pub path: PathBuf,
    /// Point entities; default the selection.
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    /// Brushes; default the selected brushes.
    #[serde(default)]
    pub brushes: Option<Vec<u64>>,
}

pub fn export(world: &mut World, r: ExportReq) -> ActionResult {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    let ids: Vec<u64> = r.ids.unwrap_or_else(|| world.resource::<Selection>().ids.iter().copied().collect());
    let brushes: Vec<u64> = r.brushes.unwrap_or_else(|| world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect());
    let ids: Vec<u64> = ids.into_iter().filter(|id| ed.doc.is_point(*id)).collect();
    let brushes: Vec<u64> = brushes.into_iter().filter(|id| ed.doc.solid(*id).is_some()).collect();
    if ids.is_empty() && brushes.is_empty() {
        return Err("Ничего не выбрано: выберите вещи или блоки".into());
    }
    let path = if r.path.extension().is_none() { r.path.with_extension("vmf") } else { r.path.clone() };
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmf")) {
        return Err("Выбранное сохраняется в файл .vmf".into());
    }
    if recent::same_path(&path, &ed.doc.path) {
        return Err("Это файл открытой карты: выберите другое имя".into());
    }
    let open: Vec<PathBuf> = crate::tabs::list().into_iter().map(|t| t.path).collect();
    check_target(&ed.doc.path, &path, &open, false)?;
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty() && !d.is_dir()) {
        return Err(format!("Папки {} нет", d.display()));
    }
    let text = vmf_of(&ed.doc, &ids, &brushes);
    Doc::from_text(path.clone(), text.clone()).map_err(|e| format!("не вышло собрать VMF: {e}"))?;
    if path.exists() {
        files::backup(&path, &files::backups_dir(&path), files::DEFAULT_BACKUPS)?;
    }
    crate::doc::write_atomic(&path, &text, None)?;
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Выбранное записано: {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    Ok(json!({"file": path.display().to_string(), "things": ids.len(), "brushes": brushes.len(), "bytes": text.len()}))
}

/// A VMF of its own with these point entities and brushes; brushes of a brush entity go with its keys.
pub fn vmf_of(doc: &Doc, ids: &[u64], brushes: &[u64]) -> String {
    let nl = doc.line_break();
    let mut s = String::new();
    let kv = |s: &mut String, k: &str, v: &str| s.push_str(&format!("\t\"{k}\" \"{v}\"{nl}"));
    s.push_str(&format!("versioninfo{nl}{{{nl}"));
    for (k, v) in [("editorversion", "400"), ("editorbuild", "8000"), ("mapversion", "1"), ("formatversion", "100"), ("prefab", "0")] {
        kv(&mut s, k, v);
    }
    s.push_str(&format!("}}{nl}world{nl}{{{nl}"));
    kv(&mut s, "id", "1");
    kv(&mut s, "mapversion", "1");
    kv(&mut s, "classname", "worldspawn");
    for k in ["skyname", "maxpropscreenwidth", "detailvbsp", "detailmaterial"] {
        if let Some(v) = doc.world_key(k) {
            kv(&mut s, k, &v);
        }
    }
    let mut by_owner: BTreeMap<u64, Vec<&str>> = BTreeMap::new();
    let mut owners: BTreeMap<u64, Vec<(String, String)>> = BTreeMap::new();
    for id in brushes {
        let (Some(t), Some(o)) = (doc.solid(*id), doc.solid_owner(*id)) else { continue };
        match o.entity() {
            None => s.push_str(t),
            Some(e) => {
                by_owner.entry(e).or_default().push(t);
                owners.entry(e).or_insert_with(|| doc.owner_kv(o).unwrap_or_default());
            }
        }
    }
    s.push_str(&format!("}}{nl}"));
    for id in ids {
        let Some(e) = doc.get(*id) else { continue };
        s.push_str(&format!("entity{nl}{{{nl}"));
        for (k, v) in &e.kv {
            kv(&mut s, k, v);
        }
        s.push_str(&e.subs);
        s.push_str(&format!("}}{nl}"));
    }
    for (e, solids) in by_owner {
        s.push_str(&format!("entity{nl}{{{nl}"));
        let keys = owners.remove(&e).unwrap_or_default();
        if !keys.iter().any(|(k, _)| k == "id") {
            kv(&mut s, "id", &e.to_string());
        }
        for (k, v) in &keys {
            kv(&mut s, k, v);
        }
        for t in solids {
            s.push_str(t);
        }
        s.push_str(&format!("}}{nl}"));
    }
    s
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct ImportReq {
    pub path: PathBuf,
}

pub fn import(world: &mut World, r: ImportReq) -> ActionResult {
    if world.get_resource::<Editor>().is_none() {
        return Err("Карта не открыта".into());
    }
    files::check_vmf(&r.path)?;
    let text = std::fs::read_to_string(&r.path).map_err(|e| format!("{}: {e}", r.path.display()))?;
    let other = Doc::from_text(r.path.clone(), text).map_err(|e| format!("Файл повреждён: {e}"))?;
    let mut ents = Vec::new();
    let mut solids = Vec::new();
    let mut new_points = Vec::new();
    let mut new_solids = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        for (_, e) in other.points() {
            let id = ed.doc.alloc_id();
            let mut e = crate::editor::clone_for_copy(e);
            e.set("id", id.to_string());
            ents.push((id, Some(e)));
            new_points.push(id);
        }
        let mut owner_ids: HashMap<u64, u64> = HashMap::new();
        for (sid, owner) in other.solids() {
            let Some(t) = other.solid(sid) else { continue };
            let (fresh, first) = crate::brushedit::renumber(t, || ed.doc.alloc_id());
            let o = match owner.entity() {
                None => SolidOwner::World,
                Some(src) => {
                    let id = *owner_ids.entry(src).or_insert_with(|| ed.doc.alloc_id());
                    other.copy_owner(owner, id)
                }
            };
            solids.push((first, Some(fresh), o));
            new_solids.push(first);
        }
    }
    if ents.is_empty() && solids.is_empty() {
        return Err("В этой карте нет ни вещей, ни блоков".into());
    }
    let name = r.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    crate::editor::apply_mixed(world, &format!("Вставка карты {name}"), ents, solids)?;
    if new_points.len() > 1 {
        crate::tools::group(world, &new_points, false)?;
    }
    world.resource_mut::<Selection>().ids = new_points.iter().copied().collect();
    world.resource_mut::<crate::brushes::BrushSel>().ids = new_solids.iter().copied().collect();
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Вставлено из {name}: вещей {}, блоков {}", new_points.len(), new_solids.len()));
    Ok(json!({"things": new_points.len(), "brushes": new_solids.len(), "ids": new_points, "brush_ids": new_solids}))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_numbers() {
        assert_eq!(version_of("hall_v012"), Some(("hall".into(), 12)));
        assert_eq!(version_of("hall_vx"), None);
        assert_eq!(version_of("hall"), None);
        let dir = std::env::temp_dir().join(format!("rh_ver_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("hall.vmf");
        assert_eq!(next_version(&map).file_name().unwrap(), "hall_v001.vmf");
        std::fs::write(dir.join("hall_v007.vmf"), "x").unwrap();
        std::fs::write(dir.join("other_v020.vmf"), "x").unwrap();
        assert_eq!(next_version(&map).file_name().unwrap(), "hall_v008.vmf");
        assert_eq!(next_version(&dir.join("hall_v007.vmf")).file_name().unwrap(), "hall_v008.vmf");
        let _ = std::fs::remove_dir_all(dir);
    }

    const MAP: &str = "versioninfo\n{\n\t\"formatversion\" \"100\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"sky_x\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"3\"\n\t\t\t\"plane\" \"(0 0 0) (0 1 0) (1 0 0)\"\n\t\t}\n\t}\n}\nentity\n{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"1 2 3\"\n}\nentity\n{\n\t\"id\" \"11\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"12\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"13\"\n\t\t\t\"plane\" \"(0 0 0) (0 1 0) (1 0 0)\"\n\t\t}\n\t}\n}\n";

    #[test]
    fn export_reads_back() {
        let doc = Doc::from_text(PathBuf::from("m.vmf"), MAP.into()).unwrap();
        let t = vmf_of(&doc, &[10], &[2, 12]);
        let back = Doc::from_text(PathBuf::from("o.vmf"), t.clone()).unwrap();
        assert_eq!(back.points().count(), 1);
        assert_eq!(back.solids().count(), 2);
        assert_eq!(back.world_key("skyname").as_deref(), Some("sky_x"));
        assert!(t.contains("\"classname\" \"func_detail\""));
    }

    #[test]
    fn diff_counts() {
        let doc = Doc::from_text(PathBuf::from("m.vmf"), MAP.into()).unwrap();
        let now = Snap {
            rev: 0,
            points: HashMap::new(),
            brush_ents: [11].into_iter().collect(),
            solids: [(2, ("changed".to_string(), SolidOwner::World)), (99, ("gone".to_string(), SolidOwner::World))].into_iter().collect(),
        };
        let (_, _, d) = plan(&now, &doc);
        assert_eq!((d.add, d.remove, d.change), (1, 0, 0));
        assert_eq!((d.brushes_add, d.brushes_remove, d.brushes_change), (1, 1, 1));
    }

    fn backup_of(file: &Path, time: SystemTime) -> Copy {
        Copy { kind: CopyKind::Backup, file: file.to_path_buf(), name: file.file_name().unwrap().to_string_lossy().to_string(), time, bytes: 100 }
    }

    #[test]
    fn copies_of_same_named_maps_open_each_their_own() {
        let dir = std::env::temp_dir().join(format!("rh_views_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let views = dir.join("copies_view");
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let (map_a, map_b) = (a.join("house.vmf"), b.join("house.vmf"));
        let (copy_a, copy_b) = (a.join("house.1.vmf"), b.join("house.1.vmf"));
        std::fs::write(&map_a, "a").unwrap();
        std::fs::write(&map_b, "b").unwrap();
        std::fs::write(&copy_a, MAP.replace("sky_x", "sky_a")).unwrap();
        std::fs::write(&copy_b, MAP.replace("sky_x", "sky_b")).unwrap();
        std::fs::write(crate::doc::groups_file(&map_a), "{\"groups\":[]}").unwrap();
        // two copies of the same second
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_765_540_000);
        let va = put_view(&views, &map_a, &backup_of(&copy_a, t)).unwrap();
        let vb = put_view(&views, &map_b, &backup_of(&copy_b, t)).unwrap();
        assert_ne!(va, vb);
        assert!(std::fs::read_to_string(&va).unwrap().contains("sky_a"));
        assert!(std::fs::read_to_string(&vb).unwrap().contains("sky_b"));
        // the map's groups go along; a map without any has none
        assert!(crate::doc::groups_file(&va).exists());
        assert!(!crate::doc::groups_file(&vb).exists());
        // opened again: the same file, with what was done in it
        std::fs::write(&va, MAP.replace("sky_x", "sky_a_edited")).unwrap();
        assert_eq!(put_view(&views, &map_a, &backup_of(&copy_a, t)).unwrap(), va);
        assert!(std::fs::read_to_string(&va).unwrap().contains("sky_a_edited"));
        // a file of that name that is not this copy is not taken for it
        let note = view_note(&va);
        std::fs::write(&note, std::fs::read_to_string(&note).unwrap().replace("house.1.vmf", "house.2.vmf")).unwrap();
        put_view(&views, &map_a, &backup_of(&copy_a, t)).unwrap();
        assert!(!std::fs::read_to_string(&va).unwrap().contains("edited"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_old_copy_is_saved_only_into_a_new_file_and_a_part_never_over_an_open_map() {
        let dir = std::env::temp_dir().join(format!("rh_target_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mine, other, fresh) = (dir.join("house.vmf"), dir.join("yard.vmf"), dir.join("house_new.vmf"));
        std::fs::write(&mine, "x").unwrap();
        std::fs::write(&other, "x").unwrap();
        let view = view_dir().join("house — копия 12.12.2026 14-05-33 3fa9c1d2.vmf");
        let open = vec![mine.clone(), view.clone()];
        // from the old copy: over the map itself, over any file, into the copies folder — no
        assert_eq!(check_target(&view, &mine, &open, true).unwrap_err(), VIEW_COPY_NEW);
        assert_eq!(check_target(&view, &other, &open, true).unwrap_err(), VIEW_COPY_NEW);
        assert!(check_target(&view, &view_dir().join("x.vmf"), &open, true).is_err());
        assert!(check_target(&view, &fresh, &open, true).is_ok());
        // a part of it, too
        assert!(check_target(&view, &mine, &open, false).is_err());
        assert!(check_target(&view, &fresh, &open, false).is_ok());
        // from a map of one's own: a part never over a map open in a tab; the whole map as before
        assert!(check_target(&other, &mine, &open, false).is_err());
        assert!(check_target(&other, &mine, &open, true).is_ok());
        assert!(check_target(&mine, &other, &open, false).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
