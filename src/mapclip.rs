//! Ctrl+C, Ctrl+X and Ctrl+V of a piece of the map — things, blocks, whole buildings — within a map, into
//! another map opened later and into another running editor.
//!
//! The clipboard holds text of our own: a head line, one JSON line about the piece and the piece itself as a
//! VMF standing on its bottom middle, as «Мои заготовки» keep it. It is kept in the window and put in the
//! system clipboard; text there that does not start with the head line is not ours and is passed over.
//! Pasting puts the piece down the way a prefab is put down (`prefab::plan`): at the cursor, or back where
//! it stood in its own map (the JSON line keeps that place).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::brushedit::{Rigid, V3};
use crate::doc::Doc;
use crate::editor::Editor;
use crate::prefab::Parts;

pub const HEAD: &str = "RUSTYHAMMER-CLIP 1";

/// What the JSON line says about the piece.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Meta {
    /// The map it was copied from, as a path on this computer.
    pub from: String,
    pub things: usize,
    pub blocks: usize,
    /// The map's own resources the piece uses: game path, the file on this computer.
    pub files: Vec<(String, String)>,
    /// Groups («Сгруппировать») among the copied things, by their ids in the piece.
    pub groups: Vec<Vec<u64>>,
    /// Explicitly selected point entities in a mixed selection, by their ids in the piece.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sel_points: Vec<u64>,
    /// Where the piece's bottom middle stood in the map it came from. Older editors neither write nor
    /// miss it: a piece without it pastes at the cursor only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 3]>,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub meta: Meta,
    pub vmf: String,
}

impl Piece {
    pub fn text(&self) -> String {
        format!("{HEAD}\n{}\n{}", serde_json::to_string(&self.meta).unwrap_or_default(), self.vmf)
    }

    /// Ours, or nothing: any other text, a broken head or a VMF that does not read.
    pub fn read(text: &str) -> Option<Piece> {
        if text.len() > MAX_TEXT || !text.starts_with(HEAD) {
            return None;
        }
        let mut lines = text.splitn(3, '\n');
        if lines.next()?.trim_end() != HEAD {
            return None;
        }
        let mut meta: Meta = serde_json::from_str(lines.next()?.trim()).ok()?;
        let vmf = lines.next()?.to_string();
        let doc = Doc::from_text(PathBuf::from("clip.vmf"), vmf.clone()).ok()?;
        // the counts shown come from the piece itself, not from what the text says about it
        let parts = Parts::whole(&doc);
        (meta.things, meta.blocks) = (parts.things(), parts.solids.len());
        Some(Piece { meta, vmf })
    }

    /// The piece as a document. From another map its things leave that map's layers and Hammer groups
    /// behind: the numbers name groups this map does not have.
    pub fn doc(&self, same_map: bool) -> Result<Doc, String> {
        let text = if same_map { self.vmf.clone() } else { without_layers(&self.vmf) };
        Doc::from_text(PathBuf::from("clip.vmf"), text).map_err(|e| format!("в буфере испорченный кусок карты: {e}"))
    }
}

fn without_layers(vmf: &str) -> String {
    vmf.split_inclusive('\n')
        .filter(|l| {
            let t = l.trim_start();
            !(t.starts_with("\"visgroupid\"") || t.starts_with("\"groupid\""))
        })
        .collect()
}

/// A piece bigger than this is not a copy of part of a map: such clipboard text is not read at all.
const MAX_TEXT: usize = 256 << 20;

/// The last copy made in this window, or found in the system clipboard from another editor.
#[derive(Resource, Default)]
pub struct Clip {
    pub text: Option<Arc<String>>,
    pub things: usize,
    pub blocks: usize,
    /// File name of the map it came from.
    pub from: String,
    /// The system clipboard's change counter when it was last looked at.
    seen: u32,
    looked: Option<Instant>,
}

impl Clip {
    pub fn count(&self) -> usize {
        self.things.saturating_add(self.blocks)
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_none()
    }

    fn hold(&mut self, text: String, meta: &Meta) {
        self.things = meta.things;
        self.blocks = meta.blocks;
        self.from = Path::new(&meta.from).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.text = Some(Arc::new(text));
    }

    #[cfg(test)]
    pub(crate) fn hold_for_test(&mut self, piece: &Piece) {
        self.hold(piece.text(), &piece.meta);
        self.seen = system_seq();
    }
}

// ------------------------------------------------------------------------------------------ system clipboard

/// A test run reads and writes this file in place of the machine's clipboard, so a check never touches what
/// the person at the computer copied.
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("WF_CLIPBOARD_TEXT_FILE").map(PathBuf::from)
}

pub(crate) fn put_system(text: &str) -> Result<(), String> {
    if let Some(f) = stand_in() {
        return std::fs::write(&f, text).map_err(|e| format!("{}: {e}", f.display()));
    }
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| format!("буфер обмена недоступен: {e}"))
}

fn system_text() -> Option<String> {
    if let Some(f) = stand_in() {
        return std::fs::read_to_string(f).ok();
    }
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// The system clipboard holds a piece of map: whatever picture was there before, this copy came after it.
pub fn system_holds_piece() -> bool {
    system_text().is_some_and(|t| t.starts_with(HEAD))
}

/// Changes whenever anything is put in the system clipboard; 0 when it cannot be read.
fn system_seq() -> u32 {
    if let Some(f) = stand_in() {
        return std::fs::metadata(f).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u32 | 1);
    }
    #[cfg(windows)]
    {
        clipboard_win::raw::seq_num().map_or(0, |n| n.get())
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// A piece another editor copied shows in this window's menus and card once the clipboard changes;
/// the text itself is read only then.
pub fn watch(mut clip: ResMut<Clip>) {
    if clip.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
        return;
    }
    clip.looked = Some(Instant::now());
    let seq = system_seq();
    if seq == 0 || seq == clip.seen {
        return;
    }
    clip.seen = seq;
    if let Some(p) = system_text().and_then(|t| Piece::read(&t)) {
        let text = p.text();
        clip.hold(text, &p.meta);
    }
}

// ------------------------------------------------------------------------------------------ copy

/// What a copy takes when nothing is named: what «Копия рядом» would copy; ground pieces when only
/// ground is selected.
fn chosen(world: &World) -> (Vec<u64>, Vec<u64>) {
    let (mut ids, mut brushes) = crate::prefab::chosen(world);
    let doc = &world.resource::<Editor>().doc;
    if let Some(s) = world.get_resource::<crate::brushes::BrushSel>() {
        ids.extend(s.carried.iter().copied().filter(|id| doc.is_point(*id) && !ids.contains(id)).collect::<Vec<_>>());
    }
    for b in crate::brushes::copy_set(world) {
        if !brushes.contains(&b) {
            brushes.push(b);
        }
    }
    if ids.is_empty() && brushes.is_empty() {
        if let Some(g) = world.get_resource::<crate::groundsel::GroundSel>() {
            brushes.extend(g.ids.iter().copied().filter(|id| doc.solid(*id).is_some()));
        }
    }
    (ids, brushes)
}

/// The piece of `doc` made of these things and brushes, standing on its bottom middle; the things left out
/// (decals) counted.
pub fn piece_of(doc: &Doc, ids: &[u64], brushes: &[u64], groups: &[Vec<u64>]) -> Result<(Piece, usize, Vec<u64>), String> {
    let parts = Parts::of(doc, ids, brushes);
    let left = ids.iter().filter(|id| doc.get(**id).is_some_and(crate::carry::is_overlay)).count();
    if parts.points.is_empty() && parts.solids.is_empty() {
        return Err(if left > 0 { "Наклейки копируются только вместе с блоками, на которых лежат".into() } else { "Ничего не выбрано: выберите вещи или блоки".into() });
    }
    let (lo, hi) = parts.bounds();
    let anchor = [((lo[0] + hi[0]) / 2.0).round(), ((lo[1] + hi[1]) / 2.0).round(), lo[2].round()];
    let at_zero = parts.moved(&Rigid::translate([-anchor[0], -anchor[1], -anchor[2]]), None);
    let vmf = at_zero.text(doc.line_break());
    let mut inside: HashSet<u64> = parts.points.iter().map(|(id, _)| *id).collect();
    inside.extend(parts.solid_ids.iter().copied());
    let groups = groups.iter().map(|g| g.iter().copied().filter(|id| inside.contains(id)).collect::<Vec<u64>>()).filter(|g| g.len() > 1).collect();
    let meta = Meta { from: doc.path.display().to_string(), things: parts.things(), blocks: parts.solids.len(), files: Vec::new(), groups, sel_points: Vec::new(), at: Some(anchor) };
    let taken = parts.points.iter().map(|(id, _)| *id).collect();
    Ok((Piece { meta, vmf }, left, taken))
}

/// Copies the named things and brushes, or what is selected. Returns the piece and what it was made of.
pub fn copy(world: &mut World, ids: Option<Vec<u64>>, brushes: Option<Vec<u64>>) -> Result<(Value, Vec<u64>, Vec<u64>), String> {
    // what a partner holds was taken out of the selection, but a copy leaves it as it is
    let held = if ids.is_none() && brushes.is_none() { crate::collab::client::held_copy(world) } else { None };
    take(world, ids, brushes, held)
}

fn take(world: &mut World, ids: Option<Vec<u64>>, brushes: Option<Vec<u64>>, held: Option<(Vec<u64>, Vec<u64>)>) -> Result<(Value, Vec<u64>, Vec<u64>), String> {
    if world.get_resource::<Editor>().is_none() {
        return Err("Карта не открыта".into());
    }
    let (held_points, held_blocks) = held.unwrap_or_default();
    let explicit_points: Vec<u64> = match &ids {
        Some(v) => v.clone(),
        None => world.resource::<crate::editor::Selection>().ids.iter().copied().chain(held_points.iter().copied()).collect(),
    };
    let (mut ids, mut brushes) = match (ids, brushes) {
        (None, None) => {
            let (mut ids, mut brushes) = chosen(world);
            for p in held_points {
                if !ids.contains(&p) {
                    ids.push(p);
                }
            }
            for b in held_blocks {
                if !brushes.contains(&b) {
                    brushes.push(b);
                }
            }
            (ids, brushes)
        }
        (i, b) => {
            let doc = &world.resource::<Editor>().doc;
            (i.unwrap_or_default().into_iter().filter(|id| doc.is_point(*id)).collect(), b.unwrap_or_default().into_iter().filter(|id| doc.solid(*id).is_some()).collect())
        }
    };
    crate::modeldoor::expand_pair_members(&world.resource::<Editor>().doc, &mut ids, &mut brushes);
    let groups: Vec<Vec<u64>> = world.resource::<crate::tools::Groups>().list.values().cloned().collect();
    // what is cut is what went into the piece: a decal that could not be copied stays on the map
    let (mut piece, left, ids) = piece_of(&world.resource::<Editor>().doc, &ids, &brushes, &groups)?;
    if !brushes.is_empty() && !explicit_points.is_empty() {
        let taken_set: HashSet<u64> = ids.iter().copied().collect();
        piece.meta.sel_points = explicit_points.into_iter().filter(|id| taken_set.contains(id)).collect();
    }
    piece.meta.files = own_files(world, &piece);
    let text = piece.text();
    let system = put_system(&text);
    if let Err(e) = &system {
        crate::wlog!("кусок карты не положен в буфер обмена: {e}");
    }
    let mut clip = world.resource_mut::<Clip>();
    clip.hold(text, &piece.meta);
    clip.seen = system_seq();
    // a picture copied after this is what the next Ctrl+V means
    crate::content::clip::mark_copy();
    let n = piece.meta.things + piece.meta.blocks;
    let mut v = json!({"copied": n, "things": piece.meta.things, "blocks": piece.meta.blocks, "files": piece.meta.files.len(), "groups": piece.meta.groups.len(), "system": system.is_ok()});
    let mut said = vec![format!("Скопировано: {}. {} — вставить у курсора, и на другой карте тоже", count_words(piece.meta.things, piece.meta.blocks), crate::cmds::kt(crate::cmds::Cmd::Paste))];
    if left > 0 {
        said.push("наклейки не копируются: они лежат на гранях блоков".into());
    }
    v["notice"] = json!(said.join("; "));
    Ok((v, ids, brushes))
}

/// «3 вещи и 12 блоков».
fn count_words(things: usize, blocks: usize) -> String {
    let t = format!("{things} {}", crate::names::plural(things, "вещь", "вещи", "вещей"));
    let b = format!("{blocks} {}", crate::names::plural(blocks, "блок", "блока", "блоков"));
    match (things, blocks) {
        (_, 0) => t,
        (0, _) => b,
        _ => format!("{t} и {b}"),
    }
}

/// The map's own files (its project folder, a library pack) the piece needs, with where they are.
fn own_files(world: &World, piece: &Piece) -> Vec<(String, String)> {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return Vec::new() };
    let Ok(doc) = piece.doc(true) else { return Vec::new() };
    let u = crate::content::usage(&lib.vfs, &crate::content::refs(&doc), &[]);
    u.pack.into_iter().map(|(rel, p)| (rel, p.display().to_string())).collect()
}

// ------------------------------------------------------------------------------------------ paste

/// The piece to paste: another editor's newer copy in the system clipboard, else this window's.
fn current(world: &mut World) -> Option<Piece> {
    // what this window last copied or took stays the piece until something else is put in the clipboard: a
    // copy that could not be written there must not lose to an older piece still in it
    let seq = system_seq();
    let newer = seq != 0 && seq != world.resource::<Clip>().seen;
    if let Some(p) = newer.then(system_text).flatten().and_then(|t| Piece::read(&t)) {
        let text = p.text();
        let mut clip = world.resource_mut::<Clip>();
        clip.hold(text, &p.meta);
        clip.seen = seq;
        return Some(p);
    }
    world.resource::<Clip>().text.as_ref().and_then(|t| Piece::read(t))
}

/// Ctrl+V: the piece with its bottom middle at `at`.
pub fn paste(world: &mut World, at: [f32; 3]) -> ActionResult {
    put(world, Some(at))
}

/// Ctrl+Shift+V: the piece where it stood in the map it was copied from, leaving out what already stands
/// there in the same shape.
pub fn paste_in_place(world: &mut World) -> ActionResult {
    put(world, None)
}

fn put(world: &mut World, cursor: Option<[f32; 3]>) -> ActionResult {
    if world.get_resource::<Editor>().is_none() {
        return Err("Карта не открыта".into());
    }
    crate::collab::client::allow_edit(world)?;
    if crate::collab::client::waiting_for_ids(world) {
        return Err(crate::collab::client::WAIT_IDS.into());
    }
    let piece = current(world).ok_or_else(|| format!("Буфер пуст: сначала выберите и скопируйте ({})", crate::cmds::kt(crate::cmds::Cmd::Copy)))?;
    let place = match cursor {
        Some(_) => None,
        None => Some(piece.meta.at.ok_or_else(|| {
            format!("Этот кусок скопирован старой версией редактора и не помнит, где стоял. Скопируйте его ещё раз ({}) — или вставьте у курсора ({})", crate::cmds::kt(crate::cmds::Cmd::Copy), crate::cmds::kt(crate::cmds::Cmd::Paste))
        })?),
    };
    let here = world.resource::<Editor>().doc.path.clone();
    let same_map = crate::app::recent::same_path(Path::new(&piece.meta.from), &here);
    let mut src = piece.doc(same_map)?;
    let mut already = 0;
    let mut other_relief = 0;
    let mut attach: HashMap<u64, crate::doc::SolidOwner> = HashMap::new();
    let mut found: HashMap<u64, u64> = HashMap::new();
    let mut counts = (piece.meta.things, piece.meta.blocks);
    if let Some(at) = place {
        let left = absent(&world.resource::<Editor>().doc, &src, at);
        already = left.already;
        other_relief = left.other_relief;
        if left.parts.points.is_empty() && left.parts.solids.is_empty() {
            let mut said = if already > 0 { format!("Ничего не добавлено: всё это уже стоит на прежнем месте ({already})") } else { "Ничего не добавлено".to_string() };
            if other_relief > 0 {
                said.push_str(&format!(". {}", relief_words(other_relief)));
            }
            let v = json!({"pasted": 0, "already": already, "other_relief": other_relief, "at": at, "from": piece.meta.from, "same_map": same_map, "notice": said});
            return Ok(v);
        }
        attach = left.attach;
        found = left.found;
        counts = (left.parts.things() - attach.len(), left.parts.solids.len());
        src = Doc::from_text(PathBuf::from("clip.vmf"), left.parts.text(src.line_break())).map_err(|e| format!("в буфере испорченный кусок карты: {e}"))?;
    }
    let shared = crate::collab::active(world);
    let brought = if same_map { Brought::default() } else { bring_files(world, &piece.meta.files, shared) };
    let mats: BTreeSet<String> = crate::content::refs(&src).materials.into_keys().collect();
    if world.contains_resource::<crate::brushes::Brushes>() {
        for m in &mats {
            crate::brushes::ensure_material(world, m);
        }
    }
    let at = place.unwrap_or_else(|| {
        let c = cursor.unwrap_or_default();
        [c[0].round() as f64, c[1].round() as f64, c[2].round() as f64]
    });
    let next = crate::build::follow::free_group(world);
    // in place the names stay where this map does not use them: the piece is what was there before
    let keep_names = place.is_some() || !same_map;
    let placed = crate::prefab::plan_into(&mut world.resource_mut::<Editor>().doc, &src, &Rigid::translate(at), next, keep_names, &attach);
    if placed.ents.is_empty() && placed.solids.is_empty() {
        return Err("В буфере пустой кусок карты".into());
    }
    let notice = placed.notice();
    let crate::prefab::Placed { ents, solids, new_points, new_solids, mut ids, missing, .. } = placed;
    // a group partly in place is made again with what stands there, unless that is in a group of its own
    let grouped = |id: &u64| world.get_resource::<crate::tools::Groups>().is_some_and(|g| g.of.contains_key(id));
    for (src_id, have) in &found {
        if !grouped(have) {
            ids.entry(*src_id).or_insert(*have);
        }
    }
    let paste_groups: Vec<Vec<u64>> = piece
        .meta
        .groups
        .iter()
        .filter_map(|g| {
            let now: Vec<u64> = g.iter().filter_map(|id| ids.get(id).copied()).collect();
            (now.len() > 1).then_some(now)
        })
        .collect();
    let label = if place.is_some() { "Вставка на прежнее место" } else { "Вставка" };
    let groups = crate::editor::apply_mixed_groups(world, label, ents, solids, paste_groups)?;
    if new_solids.is_empty() {
        if world.contains_resource::<crate::brushes::Brushes>() {
            crate::brushes::select(world, Vec::new(), false, None, None);
        }
        world.resource_mut::<crate::editor::Selection>().ids = new_points.iter().copied().collect();
    } else {
        if world.contains_resource::<crate::brushes::Brushes>() {
            crate::brushes::select(world, new_solids.clone(), false, new_solids.first().copied(), None);
        } else if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
            bs.ids = new_solids.iter().copied().collect();
            bs.seed = new_solids.first().copied();
            bs.reach = None;
        }
        let mut keep_points: BTreeSet<u64> = piece.meta.sel_points.iter().filter_map(|id| ids.get(id).copied()).filter(|id| new_points.contains(id)).collect();
        for g in &piece.meta.groups {
            for id in g {
                if let Some(nid) = ids.get(id).copied() {
                    if new_points.contains(&nid) {
                        keep_points.insert(nid);
                    }
                }
            }
        }
        world.resource_mut::<crate::editor::Selection>().ids = keep_points;
    }
    let lacking = lacking(world, &src);
    let mut said: Vec<String> = Vec::new();
    if place.is_some() {
        said.push(format!("Вставлено на прежнее место: вещей {}, блоков {}", counts.0, counts.1));
        if already > 0 {
            said.push(format!("уже на месте: {already}"));
        }
        if other_relief > 0 {
            said.push(relief_words(other_relief));
        }
    } else {
        said.push(format!("Вставлено: {}", count_words(counts.0, counts.1)));
        if !same_map && piece.meta.at.is_some() {
            said.push(format!("{} — на прежнее место", crate::cmds::kt(crate::cmds::Cmd::PastePlace)));
        }
    }
    if let Some(n) = notice {
        said.push(n);
    }
    if brought.copied > 0 {
        if shared {
            said.push(format!("свои файлы добавлены и отправляются участникам: {}", brought.copied));
        } else {
            said.push(format!("свои файлы перенесены в ресурсы этой карты: {}", brought.copied));
        }
    }
    if brought.skipped_conflict > 0 {
        said.push(format!("часть своих файлов пропущена — в комнате уже есть файлы с тем же именем: {}", brought.skipped_conflict));
    }
    if !lacking.is_empty() {
        said.push(lacking_text(&lacking));
    }
    let v = json!({
        "pasted": new_points.len() + new_solids.len(), "things": new_points, "brushes": new_solids, "at": at,
        "from": piece.meta.from, "same_map": same_map, "groups": groups, "copied_files": brought.copied,
        "skipped_conflict": brought.skipped_conflict, "in_place": place.is_some(), "already": already, "other_relief": other_relief,
        "missing_links": missing, "lacking": lacking.iter().map(|(k, n)| json!([k, n])).collect::<Vec<_>>(),
        "notice": said.join(". "),
    });
    Ok(v)
}

fn relief_words(n: usize) -> String {
    format!("на этом месте уже стоит другой рельеф, он не тронут: {n}")
}

// ------------------------------------------------------------------------------------------ in place

/// What of a piece put back where it stood is not on the map yet.
struct Absent {
    parts: Parts,
    /// Things and blocks already standing there in the same shape.
    already: usize,
    /// Blocks of the piece whose place holds a block of the same shape with other relief: left out.
    other_relief: usize,
    /// Brush entity of the piece → the one of the map that still has some of its blocks, as the map's own
    /// blocks name it (one made since the file was read is `New` there).
    attach: HashMap<u64, crate::doc::SolidOwner>,
    /// Thing or block of the piece → the one of the map standing in its place.
    found: HashMap<u64, u64>,
}

/// Class of the brush entity a block belongs to, without copying its keys: `Doc::head` would look through
/// every block of the map for an entity made since the file was read.
fn owner_class<'a>(doc: &'a Doc, o: &'a crate::doc::SolidOwner) -> Option<&'a str> {
    match o {
        crate::doc::SolidOwner::World => None,
        crate::doc::SolidOwner::Entity(id) => doc.get(*id).map(|e| e.class()),
        crate::doc::SolidOwner::New { kv, .. } => kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.as_str()),
    }
}

/// A side's plane: unit normal, distance from the map's origin, and one of its points.
#[derive(Clone, Copy)]
struct Plane {
    n: V3,
    d: f64,
    at: V3,
}

/// Shape and place of a block: its box, its planes and the relief on its sides, in map coordinates.
struct Shape {
    lo: V3,
    hi: V3,
    planes: Vec<Plane>,
}

fn shape(text: &str, shift: V3) -> Option<Shape> {
    let (lo, hi) = crate::prefab::solid_box(text)?;
    let pts = crate::brushedit::plane_points(text);
    let mut planes = Vec::with_capacity(pts.len() / 3);
    for p in pts.chunks_exact(3) {
        planes.push(plane_of(p, shift)?);
    }
    Some(Shape { lo: add(lo, shift), hi: add(hi, shift), planes })
}

fn plane_of(p: &[V3], shift: V3) -> Option<Plane> {
    let (a, b) = (sub(p[0], p[1]), sub(p[2], p[1]));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let len = dot(n, n).sqrt();
    if len < 1e-9 {
        return None;
    }
    let n = [n[0] / len, n[1] / len, n[2] / len];
    let at = add(p[1], shift);
    Some(Plane { n, d: dot(n, at), at })
}

/// The plane of a block's first side, read without the rest of the block.
fn first_plane(text: &str) -> Option<Plane> {
    let mut pts = [[0.0; 3]; 3];
    let mut rest = text;
    for p in pts.iter_mut() {
        let a = rest.find('(')?;
        let b = a + rest[a..].find(')')?;
        let mut v = rest[a + 1..b].split_whitespace().map(|t| t.parse::<f64>().ok());
        *p = [v.next()??, v.next()??, v.next()??];
        rest = &rest[b + 1..];
    }
    plane_of(&pts, [0.0; 3])
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Plane points go through the clipboard with three decimals: a block back in place may differ from its
/// original by rounding, never by more.
const SAME_POS: f64 = 0.05;

/// Each plane passes through a point of the other. Measured at the block, not at the map's origin: far
/// from it the rounding of a turned block's normal would move the distance more than the rounding itself.
fn same_plane(p: &Plane, q: &Plane) -> bool {
    // normals of turned blocks come from rounded points: 1e-5 lets about a quarter of a degree through
    dot(p.n, q.n) > 1.0 - 1e-5 && (dot(q.n, p.at) - q.d).abs() <= SAME_POS && (dot(p.n, q.at) - p.d).abs() <= SAME_POS
}

fn same_shape(a: &Shape, b: &Shape) -> bool {
    let near = |x: V3, y: V3| (0..3).all(|k| (x[k] - y[k]).abs() <= SAME_POS * 4.0);
    a.planes.len() == b.planes.len()
        && near(a.lo, b.lo)
        && near(a.hi, b.hi)
        && a.planes.iter().all(|p| b.planes.iter().any(|q| same_plane(p, q)))
        && b.planes.iter().all(|p| a.planes.iter().any(|q| same_plane(p, q)))
}

/// The relief of each side that has one: its plane and its numbers by block and key (`normals/row3`), the
/// corner its rows start from moved by `shift`.
fn relief(text: &str, shift: V3) -> Vec<(Plane, BTreeMap<String, Vec<f64>>)> {
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut plane: Option<Plane> = None;
    let mut nums: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for line in text.lines() {
        let t = line.trim();
        if t == "{" {
            stack.push(std::mem::take(&mut word).to_ascii_lowercase());
            continue;
        }
        if t == "}" {
            if stack.len() == 2 && stack[1] == "side" {
                if let Some(p) = plane.take().filter(|_| !nums.is_empty()) {
                    out.push((p, std::mem::take(&mut nums)));
                }
                nums.clear();
            }
            stack.pop();
            continue;
        }
        let Some((_, k, v, _)) = crate::doc::kv_parts(line) else {
            word = t.to_string();
            continue;
        };
        if stack.len() == 2 && stack[1] == "side" && k.eq_ignore_ascii_case("plane") {
            let pts = crate::brushedit::plane_points(v);
            plane = (pts.len() == 3).then(|| plane_of(&pts, shift)).flatten();
        } else if stack.len() >= 3 && stack[1] == "side" && stack[2] == "dispinfo" {
            let k = k.to_ascii_lowercase();
            let mut v: Vec<f64> = v.split(|c: char| c.is_whitespace() || c == '[' || c == ']').filter_map(|x| x.parse().ok()).collect();
            if k == "startposition" && stack.len() == 3 && v.len() == 3 {
                v = add([v[0], v[1], v[2]], shift).to_vec();
            }
            nums.insert(stack[3..].iter().map(|s| format!("{s}/")).collect::<String>() + &k, v);
        }
    }
    out
}

/// The same relief on the same sides, to rounding.
fn same_relief(a: &str, a_shift: V3, b: &str) -> bool {
    let (a, b) = (relief(a, a_shift), relief(b, [0.0; 3]));
    let same_nums = |x: &BTreeMap<String, Vec<f64>>, y: &BTreeMap<String, Vec<f64>>| {
        x.len() == y.len()
            && x.iter().all(|(k, v)| {
                let tol = if k == "startposition" { SAME_POS * 4.0 } else { 0.01 };
                y.get(k).is_some_and(|w| w.len() == v.len() && v.iter().zip(w).all(|(p, q)| (p - q).abs() <= tol))
            })
    };
    a.len() == b.len() && a.iter().all(|(p, x)| b.iter().any(|(q, y)| same_plane(p, q) && same_nums(x, y)))
}

fn cell(p: V3) -> [i64; 3] {
    [p[0].round() as i64, p[1].round() as i64, p[2].round() as i64]
}

fn nums3(s: Option<&str>) -> V3 {
    let v: Vec<f64> = s.unwrap_or("").split_whitespace().filter_map(|t| t.parse().ok()).collect();
    if v.len() >= 3 { [v[0], v[1], v[2]] } else { [0.0; 3] }
}

/// Keys that say where a thing stands, not what it is; compared on their own or not at all.
const PLACE_KEYS: &[&str] = &["id", "origin", "angles", "point0", "point1", crate::build::leaf::KEY, crate::build::parts::KEY];

/// Keys as a thing is: names in any case, numbers however written («0» and «0.000»).
fn keys_of(kv: &[(String, String)]) -> BTreeMap<String, String> {
    kv.iter()
        .filter(|(k, _)| !PLACE_KEYS.iter().any(|p| p.eq_ignore_ascii_case(k)))
        .map(|(k, v)| {
            let toks: Vec<&str> = v.split_whitespace().collect();
            let nums: Vec<f64> = toks.iter().filter_map(|t| t.parse().ok()).collect();
            let v = if !toks.is_empty() && nums.len() == toks.len() { nums.iter().map(|x| format!("{:.3}", x + 0.0)).collect::<Vec<_>>().join(" ") } else { v.trim().to_ascii_lowercase() };
            (k.to_ascii_lowercase(), v)
        })
        .filter(|(_, v)| !v.is_empty())
        .collect()
}

/// Outputs as they act, however the file separates and writes them.
fn outputs_of(conn: &str) -> Vec<[String; 6]> {
    let num = |s: &str| s.trim().parse::<f64>().map(|x| format!("{:.3}", x + 0.0)).unwrap_or_else(|_| s.trim().to_string());
    let mut v: Vec<[String; 6]> = crate::outputs::rows(conn)
        .into_iter()
        .map(|r| [r.event.to_ascii_lowercase(), r.target.to_ascii_lowercase(), r.input.to_ascii_lowercase(), r.param.trim().to_string(), num(&r.delay), num(&r.times)])
        .collect();
    v.sort();
    v
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Same {
    No,
    /// All but names: the name, and the names its outputs aim at, may be another.
    Renamed,
    Yes,
}

/// The same thing in the same place: class, model, position, turn and size. Turns are compared as
/// rotations: a copy writes its angles anew, and "0 270 0" or "180 0 180" may come back as another triple.
/// A thing without a model (a relay, a timer, a sound) is told from another in the same spot by its name,
/// keys and outputs.
fn same_thing(piece: &crate::doc::Ent, shift: V3, have: &crate::doc::Ent) -> Same {
    if !same_spot(piece, shift, have) {
        return Same::No;
    }
    if !piece.get("model").unwrap_or("").trim().is_empty() {
        return Same::Yes;
    }
    let (mine, theirs) = (outputs_of(&piece.conn()), outputs_of(&have.conn()));
    if keys_of(&piece.kv) == keys_of(&have.kv) && mine == theirs {
        return Same::Yes;
    }
    let unnamed = |kv: &[(String, String)]| {
        let mut k = keys_of(kv);
        k.remove("targetname");
        k.remove(&crate::mech::NAME_KEY.to_ascii_lowercase());
        k
    };
    let aimless = |v: Vec<[String; 6]>| v.into_iter().map(|mut r| {
        r[1].clear();
        r
    }).collect::<Vec<_>>();
    if unnamed(&piece.kv) == unnamed(&have.kv) && aimless(mine) == aimless(theirs) { Same::Renamed } else { Same::No }
}

fn same_spot(piece: &crate::doc::Ent, shift: V3, have: &crate::doc::Ent) -> bool {
    let model = piece.get("model").unwrap_or("");
    if !piece.class().eq_ignore_ascii_case(have.class()) || !model.eq_ignore_ascii_case(have.get("model").unwrap_or("")) {
        return false;
    }
    let o = add(nums3(piece.get("origin")), shift);
    let h = nums3(have.get("origin"));
    if (0..3).any(|k| (o[k] - h[k]).abs() > 0.5) {
        return false;
    }
    let (a, b) = (crate::editor::ent_transform(piece), crate::editor::ent_transform(have));
    // 0.9999 is about 1.6 degrees of turn
    a.rotation.dot(b.rotation).abs() > 0.9999 && (a.scale.x - b.scale.x).abs() < 0.01
}

/// A brush entity of the map is the piece's own one when it is of the same class and is it by name, or,
/// both unnamed, by every key. Its blocks found in place say where it is; this says it is the same one.
fn same_owner(piece: &crate::doc::Head, shift: V3, have: &[(String, String)]) -> bool {
    let mut moved = piece.clone();
    crate::mech::carry_keys(&mut moved, &Rigid::translate(shift));
    let theirs = crate::doc::Head { kv: have.to_vec(), conn: String::new() };
    if !moved.class().eq_ignore_ascii_case(theirs.class()) {
        return false;
    }
    let name = |h: &crate::doc::Head| h.get("targetname").unwrap_or("").trim().to_ascii_lowercase();
    match (name(&moved), name(&theirs)) {
        (a, b) if !a.is_empty() || !b.is_empty() => a == b,
        _ => keys_of(&moved.kv) == keys_of(&theirs.kv),
    }
}

/// The piece `src` (standing on its bottom middle) as it would stand at `at` in `doc`, without what `doc`
/// already has there.
fn absent(doc: &Doc, src: &Doc, at: V3) -> Absent {
    let mut parts = Parts::whole(src);
    let mut already = 0;
    let mut other_relief = 0;
    let mut found: HashMap<u64, u64> = HashMap::new();

    let mut by_class: HashMap<String, Vec<(u64, &crate::doc::Ent)>> = HashMap::new();
    for (id, e) in doc.points() {
        by_class.entry(e.class().to_ascii_lowercase()).or_default().push((id, e));
    }
    let name = |e: &crate::doc::Ent| e.get("targetname").unwrap_or("").trim().to_ascii_lowercase();
    let ours: HashSet<String> = parts.points.iter().map(|(_, e)| name(e)).chain(parts.owners.values().map(|h| h.get("targetname").unwrap_or("").trim().to_ascii_lowercase())).filter(|n| !n.is_empty()).collect();
    let mut named: HashMap<String, usize> = HashMap::new();
    for (_, e) in doc.points() {
        let n = name(e);
        if !n.is_empty() {
            *named.entry(n).or_default() += 1;
        }
    }
    let mut taken: HashSet<u64> = HashSet::new();
    // the very same thing first; then one that is it under another name, as a paste names a thing whose
    // name the map already gives to something else, and aims the outputs at the renamed things
    for pass in [Same::Yes, Same::Renamed] {
        parts.points.retain(|(src_id, e)| {
            let renamed_ok = |h: &crate::doc::Ent| {
                let (mine, theirs) = (name(e), name(h));
                mine == theirs || (!ours.contains(&theirs) && named.get(&mine).is_some_and(|n| *n > 0))
            };
            let hit = by_class.get(&e.class().to_ascii_lowercase()).and_then(|l| {
                l.iter()
                    .find(|(id, h)| {
                        !taken.contains(id)
                            && match same_thing(e, at, h) {
                                Same::Yes => true,
                                Same::Renamed => pass == Same::Renamed && renamed_ok(h),
                                Same::No => false,
                            }
                    })
                    .map(|(id, _)| *id)
            });
            match hit {
                Some(id) => {
                    taken.insert(id);
                    found.insert(*src_id, id);
                    already += 1;
                    false
                }
                None => true,
            }
        });
    }

    let wanted: Vec<Option<Shape>> = parts.solids.iter().map(|(t, _)| shape(t, at)).collect();
    let mut cells: HashMap<[i64; 3], Vec<u64>> = HashMap::new();
    for s in wanted.iter().flatten() {
        cells.entry(cell(s.lo)).or_default();
    }
    // a block of the map is read whole only when its first side lies on a side of the piece: on a map of
    // tens of thousands of blocks reading them all would hold the paste for half a second
    let mut sides: HashMap<i64, Vec<Plane>> = HashMap::new();
    for s in wanted.iter().flatten() {
        for p in &s.planes {
            sides.entry(p.d.round() as i64).or_default().push(*p);
        }
    }
    let on_a_side = |p: Plane| {
        let k = p.d.round() as i64;
        (k - 1..=k + 1).any(|k| sides.get(&k).is_some_and(|l| l.iter().any(|q| same_plane(&p, q))))
    };
    let mut have: HashMap<u64, Shape> = HashMap::new();
    if !cells.is_empty() {
        for (id, _) in doc.solids() {
            let Some(t) = doc.solid(id) else { continue };
            if !first_plane(t).is_some_and(on_a_side) {
                continue;
            }
            let Some(s) = shape(t, [0.0; 3]) else { continue };
            let c = cell(s.lo);
            let mut hit = false;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(l) = cells.get_mut(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                            l.push(id);
                            hit = true;
                        }
                    }
                }
            }
            if hit {
                have.insert(id, s);
            }
        }
    }
    // brush entity of the piece → the brush entities of the map its blocks were found in (None: the world,
    // another kind or another one)
    let mut owners_seen: HashMap<u64, Vec<Option<crate::doc::SolidOwner>>> = HashMap::new();
    let mut gone = vec![false; parts.solids.len()];
    let mut used: HashSet<u64> = HashSet::new();
    for (i, w) in wanted.iter().enumerate() {
        let Some(w) = w else { continue };
        let Some(list) = cells.get(&cell(w.lo)) else { continue };
        let Some(id) = list.iter().copied().find(|id| !used.contains(id) && have.get(id).is_some_and(|h| same_shape(w, h))) else { continue };
        used.insert(id);
        gone[i] = true;
        let text = &parts.solids[i].0;
        // the same block with other relief: put over it, one of the two would be lost
        if (crate::brushedit::has_disp(text) || doc.solid(id).is_some_and(crate::brushedit::has_disp)) && !doc.solid(id).is_some_and(|t| same_relief(text, at, t)) {
            other_relief += 1;
            continue;
        }
        already += 1;
        found.insert(parts.solid_ids[i], id);
        if let Some(o) = parts.solids[i].1 {
            let class = parts.owners.get(&o).map(|h| h.class()).unwrap_or_default();
            let there = doc
                .solid_owner(id)
                .filter(|so| owner_class(doc, so).is_some_and(|c| c.eq_ignore_ascii_case(class)))
                .filter(|so| parts.owners.get(&o).zip(doc.owner_kv(so)).is_some_and(|(h, kv)| same_owner(h, at, &kv)))
                .cloned();
            let seen = owners_seen.entry(o).or_default();
            if !seen.iter().any(|s| s.as_ref().and_then(|s| s.entity()) == there.as_ref().and_then(|t| t.entity())) {
                seen.push(there);
            }
        }
    }
    let mut k = 0;
    parts.solids.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    let mut k = 0;
    parts.solid_ids.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    let left: HashSet<u64> = parts.solids.iter().filter_map(|(_, o)| *o).collect();
    parts.owners.retain(|id, _| left.contains(id));
    let mut attach = HashMap::new();
    for (o, seen) in owners_seen {
        if !left.contains(&o) {
            continue;
        }
        match seen.as_slice() {
            [Some(e)] => {
                attach.insert(o, e.clone());
            }
            // taken in part and not joining a building of the map: a plain brush entity, its recipe would
            // rebuild the whole of it over what is there
            _ => {
                if let Some(h) = parts.owners.get_mut(&o) {
                    h.remove(crate::build::parts::KEY);
                }
            }
        }
    }
    Absent { parts, already, other_relief, attach, found }
}

/// What a map's own resources are made of; nothing else is copied along.
const CONTENT: &[&str] = &["vmt", "vtf", "mdl", "vvd", "vtx", "phy", "ani", "wav", "mp3", "ogg", "pcf"];

#[derive(Default)]
struct Brought {
    copied: usize,
    skipped_conflict: usize,
}

/// Own files of the other map this one cannot see go into its project's folder, under the same game path.
/// Never overwrites an existing local file or a same-named resource already registered in the Online room.
fn bring_files(world: &mut World, files: &[(String, String)], shared: bool) -> Brought {
    let mut b = Brought::default();
    if files.is_empty() {
        return b;
    }
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return b };
    let Some(root) = vfs.project_root() else { return b };
    if !root.exists() && std::fs::create_dir_all(&root).is_err() {
        return b;
    }
    let Ok(root_real) = std::fs::canonicalize(&root) else { return b };
    for (rel, from) in files {
        let from = Path::new(from);
        let rel_norm = crate::vfs::normalize(rel);
        // the clipboard text may come from anywhere: only a file that is the game path it claims to be, into
        // a folder that really is inside the project, and never over a file already there
        let fits = from.to_string_lossy().replace('\\', "/").to_ascii_lowercase().ends_with(&format!("/{}", rel_norm));
        let content = Path::new(&rel_norm).extension().is_some_and(|e| CONTENT.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()));
        if !crate::vfs::safe_rel(&rel_norm) || !fits || !content || !from.is_file() {
            continue;
        }
        if shared && crate::collab::content::has_shared_path(world, &rel_norm) {
            b.skipped_conflict += 1;
            continue;
        }
        if vfs.exists(&rel_norm) {
            continue;
        }
        let to = root.join(&rel_norm);
        let inside = to.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok() && std::fs::canonicalize(d).is_ok_and(|d| d.starts_with(&root_real)));
        let ok = inside
            && std::fs::OpenOptions::new().write(true).create_new(true).open(&to).and_then(|mut out| std::fs::File::open(from).and_then(|mut inp| std::io::copy(&mut inp, &mut out))).is_ok();
        if ok {
            b.copied += 1;
        } else {
            crate::wlog!("вставка: файл {} не скопирован в {}", from.display(), to.display());
        }
    }
    if b.copied > 0 {
        crate::content::rescan(world);
    }
    b
}

/// Textures, models and sounds the pasted piece uses that this map cannot find: kind word, name.
fn lacking(world: &World, src: &Doc) -> Vec<(&'static str, String)> {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return Vec::new() };
    let r = crate::content::refs(src);
    let mut out = Vec::new();
    for m in r.materials.keys().filter(|m| !m.is_empty() && !m.starts_with("tools/")) {
        if !lib.vfs.exists(&format!("materials/{m}.vmt")) {
            out.push(("текстура", m.clone()));
        }
    }
    for m in r.models.keys() {
        if !lib.vfs.exists(m) {
            out.push(("модель", m.clone()));
        }
    }
    for s in r.sounds.keys() {
        if !lib.vfs.exists(&format!("sound/{s}")) {
            out.push(("звук", s.clone()));
        }
    }
    out
}

fn lacking_text(l: &[(&'static str, String)]) -> String {
    let shown: Vec<String> = l.iter().take(3).map(|(k, n)| format!("{k} «{n}»")).collect();
    let more = if l.len() > 3 { format!(" и ещё {}", l.len() - 3) } else { String::new() };
    format!("На этой карте нет: {} — вместо них видна заглушка. Подключите набор или игру, где они есть", shown.join(", ") + &more)
}

// ------------------------------------------------------------------------------------------ cut

/// The things and brushes a cut takes away after copying them; brushes go through the block delete, which
/// knows roads, built walls and cut text.
pub fn cut(world: &mut World) -> Result<(Value, crate::actions::Action), String> {
    let (v, ids, _) = take(world, None, None, None)?;
    let blocks = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty());
    let next = crate::actions::Action::Delete { ids: if blocks || ids.is_empty() { None } else { Some(ids) } };
    Ok((v, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::SolidOwner;

    fn owners(solids: &[(u64, Option<String>, SolidOwner)]) -> BTreeSet<u64> {
        solids.iter().filter_map(|s| s.2.entity()).collect()
    }

    fn side(id: u64, a: [i32; 3], b: [i32; 3], c: [i32; 3]) -> String {
        format!(
            "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{id}\"\n\t\t\t\"plane\" \"({} {} {}) ({} {} {}) ({} {} {})\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n",
            a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]
        )
    }

    /// An axis box as Hammer writes it, ids from `id` on.
    fn solid(id: u64, lo: [i32; 3], hi: [i32; 3]) -> String {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        s += &side(id + 1, [x0, y1, z1], [x1, y1, z1], [x1, y0, z1]);
        s += &side(id + 2, [x0, y0, z0], [x1, y0, z0], [x1, y1, z0]);
        s += &side(id + 3, [x0, y1, z1], [x0, y0, z1], [x0, y0, z0]);
        s += &side(id + 4, [x1, y1, z0], [x1, y0, z0], [x1, y0, z1]);
        s += &side(id + 5, [x1, y1, z1], [x0, y1, z1], [x0, y1, z0]);
        s += &side(id + 6, [x1, y0, z0], [x0, y0, z0], [x0, y0, z1]);
        s += "\t}\n";
        s
    }

    fn point(id: u64, class: &str, name: &str, origin: &str, conn: &str) -> String {
        let conn = if conn.is_empty() { String::new() } else { format!("\tconnections\n\t{{\n{conn}\t}}\n") };
        format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\t\"origin\" \"{origin}\"\n{conn}\teditor\n\t{{\n\t\t\"visgroupid\" \"7\"\n\t}}\n}}\n")
    }

    const WALL: &str = "wall1 a=0,0 b=256,0 z=0,0,128 t=8 mo=BRICK/BRICKWALL001A mi=BRICK/BRICKWALL001A me=BRICK/BRICKWALL001A g=r1";

    /// Map A: a built wall, a door, a button that opens the door and lights a lamp, the lamp.
    fn map_a() -> String {
        let mut s = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        s += &solid(2, [-512, -512, -16], [512, 512, 0]);
        s += "}\n";
        s += &format!("entity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n\t\"rh_part\" \"{WALL}\"\n{}}}\n", solid(21, [0, -4, 0], [256, 4, 128]));
        s += &format!("entity\n{{\n\t\"id\" \"30\"\n\t\"classname\" \"func_door\"\n\t\"targetname\" \"dver\"\n{}}}\n", solid(31, [64, -2, 0], [112, 2, 96]));
        s += &point(40, "func_button_point", "knopka", "40 -24 48", "\t\t\"OnPressed\" \"dver,Open,,0,-1\"\n\t\t\"OnPressed\" \"lampa,TurnOn,,0,-1\"\n");
        s += &point(41, "light", "lampa", "128 -40 120", "");
        s
    }

    fn map_b() -> String {
        let mut s = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        s += &solid(500, [-2048, -2048, 64], [2048, 2048, 80]);
        s += "}\n";
        // the target already has a lamp named like the one in the piece
        s += &point(600, "light", "lampa", "0 0 100", "");
        s
    }

    fn all_ids(doc: &Doc) -> Vec<u64> {
        let text = doc.render();
        crate::doc::text_ids(&text)
    }

    fn lay(doc: &mut Doc, p: &crate::prefab::Placed) {
        for (id, e) in &p.ents {
            doc.put(*id, e.clone()).unwrap();
        }
        for (id, t, o) in &p.solids {
            doc.add_solid(*id, t.clone().unwrap(), o.clone()).unwrap();
        }
    }

    fn copy_all_but_world(a: &Doc) -> Piece {
        let ids: Vec<u64> = a.points().map(|(id, _)| id).collect();
        let brushes: Vec<u64> = a.solids().filter(|(_, o)| o.entity().is_some()).map(|(id, _)| id).collect();
        piece_of(a, &ids, &brushes, &[vec![40, 41]]).unwrap().0
    }

    #[test]
    fn foreign_text_is_not_ours() {
        assert!(Piece::read("hello").is_none());
        assert!(Piece::read(&format!("{HEAD}\nnot json\nworld")).is_none());
        assert!(Piece::read("versioninfo\n{\n}\n").is_none());
        let a = Doc::from_text("a.vmf".into(), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        let back = Piece::read(&p.text()).expect("our own text reads back");
        assert_eq!(back.meta, p.meta);
        // Windows line ends on the way through the clipboard
        assert!(Piece::read(&p.text().replace('\n', "\r\n")).is_some());
    }

    #[test]
    fn a_piece_stands_on_its_bottom_middle() {
        let a = Doc::from_text("a.vmf".into(), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        assert_eq!((p.meta.things, p.meta.blocks), (4, 2));
        assert_eq!(p.meta.groups, vec![vec![40, 41]]);
        let d = p.doc(true).unwrap();
        let parts = Parts::whole(&d);
        let (lo, hi) = parts.bounds();
        assert_eq!([lo[2], ((lo[0] + hi[0]) / 2.0).round(), ((lo[1] + hi[1]) / 2.0).round()], [0.0, 0.0, 0.0]);
        // from another map the layer marks are gone, from the same one they stay
        assert!(p.doc(true).unwrap().render().contains("visgroupid"));
        assert!(!p.doc(false).unwrap().render().contains("visgroupid"));
    }

    #[test]
    fn a_name_kept_is_not_taken_by_a_copy_renamed_before_it() {
        // the target has «lampa»; the piece has «lampa» and «lampa_2»: the first is renamed, the second keeps its own
        let ent = |id: u64, name: &str, x: i32| format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"light\"\n\t\"targetname\" \"{name}\"\n\t\"origin\" \"{x} 0 0\"\n}}\n");
        let text = format!("versioninfo\n{{\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{}{}", ent(2, "lampa", 0), ent(3, "lampa_2", 64));
        let src = Doc::from_text("a.vmf".into(), text).unwrap();
        let mut b = Doc::from_text("b.vmf".into(), map_b()).unwrap();
        let placed = crate::prefab::plan(&mut b, &src, &Rigid::translate([0.0, 0.0, 0.0]), 1, true);
        let name = |src_id: u64| {
            let id = placed.ids[&src_id];
            placed.ents.iter().find(|(i, _)| *i == id).and_then(|(_, e)| e.as_ref()).and_then(|e| e.get("targetname")).unwrap().to_string()
        };
        assert_eq!(name(3), "lampa_2");
        assert!(!name(2).eq_ignore_ascii_case("lampa") && !name(2).eq_ignore_ascii_case("lampa_2"), "{}", name(2));
    }
    #[test]
    fn pasting_renumbers_renames_and_keeps_links_and_the_building() {
        let a = Doc::from_text("a.vmf".into(), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        let src = p.doc(false).unwrap();
        let mut b = Doc::from_text("b.vmf".into(), map_b()).unwrap();
        let before = all_ids(&b);
        let mut names_seen: Vec<HashSet<String>> = Vec::new();
        for (round, at) in [[1000.0, 200.0, 80.0], [-800.0, 0.0, 80.0]].into_iter().enumerate() {
            let placed = crate::prefab::plan(&mut b, &src, &Rigid::translate(at), 1 + round as u64, true);
            lay(&mut b, &placed);
            // every id of the file once, the target's own untouched
            let ids = all_ids(&b);
            let uniq: HashSet<u64> = ids.iter().copied().collect();
            assert_eq!(uniq.len(), ids.len(), "ids repeat after paste {round}");
            assert!(before.iter().all(|id| uniq.contains(id)));
            // names unique over the whole map
            let names: Vec<String> = b.heads().iter().filter_map(|(_, h)| h.get("targetname").map(str::to_ascii_lowercase)).collect();
            let set: HashSet<String> = names.iter().cloned().collect();
            assert_eq!(set.len(), names.len(), "names repeat after paste {round}: {names:?}");
            // the pasted button opens the pasted door and lights the pasted lamp
            let new: HashSet<u64> = placed.new_points.iter().copied().chain(owners(&placed.solids)).collect();
            let head = |class: &str| b.heads().into_iter().find(|(id, h)| new.contains(id) && h.class() == class).map(|(_, h)| h).unwrap();
            let button = head("func_button_point");
            let door = head("func_door").get("targetname").unwrap().to_string();
            let lamp = head("light").get("targetname").unwrap().to_string();
            let rows = crate::outputs::rows(&button.conn);
            assert!(rows.iter().any(|r| r.target.eq_ignore_ascii_case(&door) && r.input == "Open"), "{rows:?} → {door}");
            assert!(rows.iter().any(|r| r.target.eq_ignore_ascii_case(&lamp) && r.input == "TurnOn"), "{rows:?} → {lamp}");
            assert!(!lamp.eq_ignore_ascii_case("lampa"), "the target's own lamp keeps its name");
            if round == 0 {
                // a name the target does not have is kept
                assert_eq!(door, "dver");
            }
            names_seen.push(set);
            // the wall is still a built wall, moved with the piece, in a room group of its own
            let wall = head("func_detail");
            let built = crate::build::parts::parse(wall.get(crate::build::parts::KEY).expect("the recipe came along")).unwrap();
            let crate::build::parts::Part::Wall(w) = &built.part else { panic!("not a wall") };
            assert_eq!(built.group.as_deref(), Some(format!("r{}", 1 + round).as_str()));
            assert!((w.a[0] - (at[0] - 128.0)).abs() < 0.01 && (w.bottom - at[2]).abs() < 0.01, "{:?} {}", w.a, w.bottom);
        }
        assert_ne!(names_seen[0], names_seen[1]);
        // the result is a map that saves and reads back the same
        let text = b.render();
        let again = Doc::from_text("b.vmf".into(), text.clone()).unwrap();
        assert_eq!(again.render(), text);
    }

    #[test]
    fn mixed_block_and_elevated_prop_copy_paste_preserves_group_and_height_offset() {
        let mut vmf = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        vmf += &solid(2, [-512, -512, -16], [512, 512, 0]);
        vmf += "}\n";
        // func_detail block (entity 20, solid 21) from z=0..64 + elevated prop (entity 40) at z=160 (96 above block top)
        vmf += &format!("entity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n{}}}\n", solid(21, [0, 0, 0], [64, 64, 64]));
        vmf += &point(40, "prop_static", "", "32 32 160", "");
        let a = Doc::from_text("a.vmf".into(), vmf).unwrap();

        let (piece, left, taken) = piece_of(&a, &[40], &[21], &[vec![21, 40]]).unwrap();
        assert_eq!(left, 0);
        assert_eq!(taken, vec![40]);
        assert_eq!(piece.meta.blocks, 1);
        assert_eq!(piece.meta.groups, vec![vec![21, 40]]);

        let src = piece.doc(true).unwrap();
        let mut dst = Doc::from_text("b.vmf".into(), map_b()).unwrap();
        let placed = crate::prefab::plan(&mut dst, &src, &Rigid::translate([256.0, 128.0, 80.0]), 1, false);
        assert_eq!(placed.new_points.len(), 1);
        assert_eq!(placed.new_solids.len(), 1);
        let new_prop = placed.ids[&40];
        let new_solid = placed.ids[&21];
        assert_ne!(new_prop, new_solid);
        assert_eq!(new_prop, placed.new_points[0]);
        assert_eq!(new_solid, placed.new_solids[0]);
        let remapped_group: Vec<u64> = piece.meta.groups[0].iter().filter_map(|id| placed.ids.get(id).copied()).collect();
        assert_eq!(remapped_group, vec![new_solid, new_prop]);

        lay(&mut dst, &placed);
        let prop_origin = dst.get(new_prop).unwrap().vec3("origin").unwrap();
        let solid_text = dst.solid(new_solid).unwrap();
        let s = crate::brushedit::parse(solid_text).unwrap();
        let geo = crate::scene::solid_geo(&s);
        // pasted at z=80: block spans 80..144, elevated prop stands at 240 (exact 96 above block top)
        assert!((geo.lo[2] - 80.0).abs() < 0.01 && (geo.hi[2] - 144.0).abs() < 0.01, "{:?}..{:?}", geo.lo, geo.hi);
        assert!((prop_origin[2] - 240.0).abs() < 0.01, "{prop_origin:?}");
        assert!((prop_origin[2] as f64 - geo.hi[2] - 96.0).abs() < 0.01);
    }

    #[test]
    fn shared_paste_allocates_leased_ids_and_blocks_viewer_before_alloc() {
        let a = Doc::from_text("a.vmf".into(), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        let src = p.doc(false).unwrap();
        let mut b = Doc::from_text("b.vmf".into(), map_b()).unwrap();
        b.track_net(true);
        b.give_lease(5000, 5200);
        let placed = crate::prefab::plan(&mut b, &src, &Rigid::translate([200.0, 300.0, 0.0]), 1, true);
        assert!(!placed.new_points.is_empty() && !placed.new_solids.is_empty());
        assert!(placed.new_points.iter().all(|id| (5000..5200).contains(id)), "point ids from lease: {:?}", placed.new_points);
        assert!(placed.new_solids.iter().all(|id| (5000..5200).contains(id)), "solid ids from lease: {:?}", placed.new_solids);
        lay(&mut b, &placed);
        let net = b.take_net();
        assert!(net.len() >= placed.new_points.len() + placed.new_solids.len());

        // Viewer is refused before allocating any ids or mutating the document.
        let mut w = World::new();
        let mut doc = Doc::from_text("shared.vmf".into(), map_b()).unwrap();
        doc.track_net(true);
        doc.give_lease(6000, 6100);
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0, touched: Default::default(),
            found: Default::default(),
        });
        let mut clip = Clip::default();
        clip.hold(p.text(), &p.meta);
        w.insert_resource(clip);
        let mut c = crate::collab::client::Collab::default();
        c.phase = crate::collab::client::Phase::Live;
        c.role = crate::collab::proto::Role::Viewer;
        w.insert_resource(c);
        let err = paste(&mut w, [0.0, 0.0, 0.0]).unwrap_err();
        assert!(err.contains("зритель"), "{err}");
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100), "refused viewer paste must not burn leased ids");
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);
    }

    fn local_world(doc: Doc) -> World {
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0, touched: Default::default(),
            found: Default::default(),
        });
        w.init_resource::<crate::editor::Ents>();
        w.init_resource::<crate::editor::ViewState>();
        w.init_resource::<crate::editor::Selection>();
        w.init_resource::<crate::editor::History>();
        w.init_resource::<crate::brushes::BrushSel>();
        w.init_resource::<Clip>();
        crate::tools::load_groups(&mut w);
        w
    }

    fn sorted_groups(map: &std::collections::BTreeMap<u32, Vec<u64>>) -> Vec<Vec<u64>> {
        let mut out: Vec<Vec<u64>> = map.values().cloned().collect();
        out.sort();
        out
    }

    #[test]
    fn local_grouped_paste_undo_redo_and_save_reopen_preserves_unrelated_groups() {
        let dir = std::env::temp_dir().join(format!("rh_mapclip_group_undo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Source map with two groups: (world brush 2 + prop 40) and (func_detail brush 21 + prop 41).
        let mut src_vmf = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        src_vmf += &solid(2, [0, 0, 0], [64, 64, 64]);
        src_vmf += "}\n";
        src_vmf += &format!("entity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n{}}}\n", solid(21, [128, 0, 0], [192, 64, 64]));
        src_vmf += &point(40, "prop_static", "", "32 32 96", "");
        src_vmf += &point(41, "prop_static", "", "160 32 96", "");
        let src_doc = Doc::from_text(dir.join("src.vmf"), src_vmf).unwrap();
        let (piece, left, _) = piece_of(&src_doc, &[40, 41], &[2, 21], &[vec![2, 40], vec![21, 41]]).unwrap();
        assert_eq!(left, 0);
        assert_eq!(piece.meta.groups.len(), 2);

        // Target local map with unrelated entities for groups created before and after paste.
        let mut dst_vmf = map_b();
        dst_vmf += &point(601, "light", "lampa_b", "64 0 100", "");
        dst_vmf += &point(602, "light", "lampa_c", "128 0 100", "");
        dst_vmf += &point(603, "light", "lampa_d", "192 0 100", "");
        let dst_path = dir.join("local.vmf");
        std::fs::write(&dst_path, &dst_vmf).unwrap();
        let mut w = local_world(Doc::from_text(dst_path.clone(), dst_vmf).unwrap());

        // Pre-existing unrelated group [600, 601].
        crate::tools::group(&mut w, &[600, 601], false).unwrap();
        w.resource_mut::<Clip>().hold_for_test(&piece);

        let rev0 = w.resource::<Editor>().revision;
        let pasted = paste(&mut w, [256.0, 128.0, 80.0]).unwrap();
        assert_eq!(pasted["groups"], 2);
        assert_eq!(w.resource::<Editor>().revision, rev0 + 1, "paste geometry + groups move in one revision");
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1);
        let step_groups = w.resource::<crate::editor::History>().undo[0].groups.clone();
        assert_eq!(step_groups.len(), 2);
        let new_things: Vec<u64> = pasted["things"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        let new_brushes: Vec<u64> = pasted["brushes"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!((new_things.len(), new_brushes.len()), (2, 2));

        // Create another unrelated group AFTER paste.
        crate::tools::group(&mut w, &[602, 603], false).unwrap();

        let assert_groups_agree = |w: &World, want: &[Vec<u64>]| {
            let mut want = want.to_vec();
            want.sort();
            let ed = w.resource::<Editor>();
            let mem = sorted_groups(&w.resource::<crate::tools::Groups>().list);
            assert_eq!(mem, want, "in-memory Groups mismatch");
            let aside = ed.doc.aside(crate::collab::server::GROUPS).expect("groups aside present");
            assert_eq!(sorted_groups(&crate::tools::parse_groups(aside, &ed.doc)), want, "doc aside mismatch");
            let disk = std::fs::read_to_string(crate::tools::groups_file(&ed.doc.path)).expect("sidecar readable");
            assert_eq!(sorted_groups(&crate::tools::parse_groups(&disk, &ed.doc)), want, "sidecar mismatch");
        };

        let mut all_four = vec![vec![600, 601], vec![602, 603]];
        all_four.extend(step_groups.clone());
        assert_groups_agree(&w, &all_four);

        // One Ctrl+Z removes pasted geometry AND pasted groups while keeping both unrelated groups.
        assert_eq!(crate::editor::undo(&mut w, false).as_deref(), Some("Вставка"));
        assert_eq!(w.resource::<crate::editor::History>().failed, None);
        for id in &new_things {
            assert!(w.resource::<Editor>().doc.get(*id).is_none());
        }
        for id in &new_brushes {
            assert!(w.resource::<Editor>().doc.solid(*id).is_none());
        }
        assert_groups_agree(&w, &[vec![600, 601], vec![602, 603]]);

        // Save undone state and verify reopen has no ghost groups.
        let saved_undone = w.resource::<Editor>().doc.render();
        std::fs::write(&dst_path, &saved_undone).unwrap();
        w.resource_mut::<Editor>().doc.rebase(saved_undone.clone()).unwrap();
        let reopened = local_world(Doc::from_text(dst_path.clone(), saved_undone).unwrap());
        assert_groups_agree(&reopened, &[vec![600, 601], vec![602, 603]]);

        // One Ctrl+Y restores exact items and both original pasted groups while keeping unrelated groups.
        assert_eq!(crate::editor::undo(&mut w, true).as_deref(), Some("Вставка"));
        assert_eq!(w.resource::<crate::editor::History>().failed, None);
        for id in &new_things {
            assert!(w.resource::<Editor>().doc.get(*id).is_some());
        }
        for id in &new_brushes {
            assert!(w.resource::<Editor>().doc.solid(*id).is_some());
        }
        assert_groups_agree(&w, &all_four);

        // Save redone state and verify reopen keeps all four groups.
        let saved_redone = w.resource::<Editor>().doc.render();
        std::fs::write(&dst_path, &saved_redone).unwrap();
        let reopened2 = local_world(Doc::from_text(dst_path.clone(), saved_redone).unwrap());
        assert_groups_agree(&reopened2, &all_four);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn boxes(doc: &Doc, ids: &[u64]) -> Vec<(V3, V3)> {
        let mut v: Vec<(V3, V3)> = ids.iter().map(|id| crate::prefab::solid_box(doc.solid(*id).unwrap()).unwrap()).collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v
    }

    fn ids_of(v: &Value, k: &str) -> Vec<u64> {
        v[k].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rh_mapclip_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn in_place_lands_where_the_piece_stood_in_another_map_and_only_once() {
        let dir = scratch("inplace");
        let a = Doc::from_text(dir.join("a.vmf"), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        assert_eq!(p.meta.at, Some([128.0, -18.0, 0.0]));
        let mut w = local_world(Doc::from_text(dir.join("b.vmf"), map_b()).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);

        let v = paste_in_place(&mut w).unwrap();
        assert_eq!(v["in_place"], true);
        assert_eq!(v["already"], 0);
        assert_eq!(v["notice"].as_str().unwrap().split(". ").next().unwrap(), "Вставлено на прежнее место: вещей 4, блоков 2");
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1, "one step to undo");
        let brushes = ids_of(&v, "brushes");
        let things = ids_of(&v, "things");
        let b = &w.resource::<Editor>().doc;
        assert_eq!(boxes(b, &brushes), boxes(&a, &[21, 31]), "the blocks stand where they stood in the first map");
        let origins = |d: &Doc, ids: &[u64]| {
            let mut o: Vec<String> = ids.iter().map(|id| d.get(*id).unwrap().get("origin").unwrap().to_string()).collect();
            o.sort();
            o
        };
        assert_eq!(origins(b, &things), origins(&a, &[40, 41]));
        // the wall keeps its texture laying
        let wall = brushes.iter().find(|id| b.solid(**id).unwrap().contains("\"uaxis\" \"[1 0 0 0] 0.25\"")).copied();
        assert!(wall.is_some());
        // what is pasted is selected
        assert_eq!(w.resource::<crate::brushes::BrushSel>().ids.len(), 2);

        // a second time nothing is added
        let before = w.resource::<Editor>().doc.render();
        let again = paste_in_place(&mut w).unwrap();
        assert_eq!((again["pasted"].as_u64(), again["already"].as_u64()), (Some(0), Some(4)));
        assert!(again["notice"].as_str().unwrap().contains("уже стоит на прежнем месте"));
        assert_eq!(w.resource::<Editor>().doc.render(), before);
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A house: floor, three walls, a roof of two blocks in one func_detail, a chair.
    fn house(walls: &[u64], roof: &[u64], chair: bool) -> String {
        let mut s = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        s += &solid(2, [-1024, -1024, -16], [1024, 1024, 0]);
        let all: [(u64, [i32; 3], [i32; 3]); 3] = [(10, [0, 0, 0], [256, 8, 128]), (20, [0, 248, 0], [256, 256, 128]), (30, [0, 8, 0], [8, 248, 128])];
        for (id, lo, hi) in all {
            if walls.contains(&id) {
                s += &solid(id, lo, hi);
            }
        }
        s += "}\n";
        if !roof.is_empty() {
            s += "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"func_detail\"\n";
            for (id, lo, hi) in [(41u64, [0, 0, 128], [256, 128, 136]), (51, [0, 128, 128], [256, 256, 136])] {
                if roof.contains(&id) {
                    s += &solid(id, lo, hi);
                }
            }
            s += "}\n";
        }
        if chair {
            s += "entity\n{\n\t\"id\" \"60\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/props_c17/chair02a.mdl\"\n\t\"angles\" \"0 90 0\"\n\t\"origin\" \"128 128 0\"\n}\n";
        }
        s
    }

    /// A 64×16×96 block standing at (300, 300, 0), turned 30° round the vertical, its points not whole.
    fn turned_block(id: u64) -> String {
        turned_block_at(id, 300.0)
    }

    fn turned_block_at(id: u64, at: f64) -> String {
        let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
        let p = |x: f64, y: f64, z: f64| [at + x * c - y * s, at + x * s + y * c, z];
        let f = |v: [f64; 3]| format!("({:.6} {:.6} {:.6})", v[0], v[1], v[2]);
        let (x0, y0, x1, y1, z1) = (-32.0, -8.0, 32.0, 8.0, 96.0);
        let faces = [
            [p(x0, y1, z1), p(x1, y1, z1), p(x1, y0, z1)],
            [p(x0, y0, 0.0), p(x1, y0, 0.0), p(x1, y1, 0.0)],
            [p(x0, y1, z1), p(x0, y0, z1), p(x0, y0, 0.0)],
            [p(x1, y1, 0.0), p(x1, y0, 0.0), p(x1, y0, z1)],
            [p(x1, y1, z1), p(x0, y1, z1), p(x0, y1, 0.0)],
            [p(x1, y0, 0.0), p(x0, y0, 0.0), p(x0, y0, z1)],
        ];
        let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (i, [a, b, d]) in faces.iter().enumerate() {
            t += &format!(
                "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{} {} {}\"\n\t\t\t\"material\" \"BRICK/BRICKWALL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n",
                id + 1 + i as u64,
                f(*a),
                f(*b),
                f(*d)
            );
        }
        t + "\t}\n"
    }

    /// A turned block, a func_detail porch and a turned barrel; `porch` and `barrel_angles` say what the map has.
    fn yard(porch: bool, barrel_angles: &str) -> String {
        let mut s = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        s += &solid(2, [-1024, -1024, -16], [1024, 1024, 0]);
        s += &turned_block(10);
        s += "}\n";
        if porch {
            s += &format!("entity\n{{\n\t\"id\" \"40\"\n\t\"classname\" \"func_detail\"\n{}{}}}\n", solid(41, [0, 0, 0], [64, 64, 8]), solid(51, [0, 64, 0], [64, 128, 8]));
        }
        s += &format!("entity\n{{\n\t\"id\" \"60\"\n\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/props_c17/oildrum001.mdl\"\n\t\"angles\" \"{barrel_angles}\"\n\t\"origin\" \"200 40 0\"\n}}\n");
        s
    }

    #[test]
    fn turned_blocks_and_things_are_found_in_place_and_a_building_gone_whole_comes_back_whole() {
        let dir = scratch("yard");
        let old = Doc::from_text(dir.join("old.vmf"), yard(true, "0 270 0")).unwrap();
        let (p, _, _) = piece_of(&old, &[60], &[10, 41, 51], &[]).unwrap();
        // the map has lost the porch; the barrel is turned the same way written another way
        let mut w = local_world(Doc::from_text(dir.join("now.vmf"), yard(false, "0 -90 0")).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!(v["already"], 2, "{v}");
        assert_eq!((ids_of(&v, "things").len(), ids_of(&v, "brushes").len()), (0, 2), "{v}");
        let d = &w.resource::<Editor>().doc;
        let porch: HashSet<u64> = ids_of(&v, "brushes").iter().filter_map(|id| d.solid_owner(*id).and_then(|o| o.entity())).collect();
        assert_eq!(porch.len(), 1, "both blocks in one new porch");
        let id = *porch.iter().next().unwrap();
        assert!(d.head(id).is_some_and(|h| h.class() == "func_detail"));
        assert_eq!(paste_in_place(&mut w).unwrap()["pasted"], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_block_goes_back_into_a_building_made_since_the_map_was_read() {
        let dir = scratch("newroof");
        let old = Doc::from_text(dir.join("old.vmf"), house(&[10, 20, 30], &[41, 51], false)).unwrap();
        let (p, _, _) = piece_of(&old, &[], &[41, 51], &[]).unwrap();
        // the roof half that is left was made in this editor and not saved yet
        let mut now = Doc::from_text(dir.join("now.vmf"), house(&[10, 20, 30], &[], false)).unwrap();
        let kv = vec![("classname".to_string(), "func_detail".to_string())];
        now.add_solid(400, old.solid(41).unwrap().replace("\"id\" \"41\"", "\"id\" \"400\""), crate::doc::SolidOwner::New { id: 399, kv, conn: String::new() }).unwrap();
        let mut w = local_world(now);
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["already"].as_u64(), ids_of(&v, "brushes").len()), (Some(1), 1), "{v}");
        let back = Doc::from_text(dir.join("back.vmf"), w.resource::<Editor>().doc.render()).unwrap();
        let roofs: Vec<u64> = back.solids().filter_map(|(_, o)| o.entity()).collect();
        assert_eq!(roofs.len(), 2, "{roofs:?}");
        assert_eq!(roofs[0], roofs[1], "both halves in one func_detail");
        assert_eq!(back.render().matches("func_detail").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How long finding what is already there takes on a big map: WF_BIG_VMF names a copy of one.
    #[test]
    #[ignore]
    fn in_place_on_a_big_map_is_quick() {
        let Ok(path) = std::env::var("WF_BIG_VMF") else { return };
        let t = Instant::now();
        let doc = Doc::from_text(PathBuf::from(&path), std::fs::read_to_string(&path).unwrap()).unwrap();
        eprintln!("read {:?}, {} blocks, {} things", t.elapsed(), doc.solids().count(), doc.points().count());
        // a house worth: the blocks and things nearest a block in the middle of the list
        let all: Vec<u64> = doc.solids().map(|(id, _)| id).collect();
        let mid = crate::prefab::solid_box(doc.solid(all[all.len() / 2]).unwrap()).unwrap().0;
        let near = |p: V3| (0..3).all(|k| (p[k] - mid[k]).abs() < 600.0);
        let brushes: Vec<u64> = all.iter().copied().filter(|id| crate::prefab::solid_box(doc.solid(*id).unwrap()).is_some_and(|b| near(b.0))).take(150).collect();
        let ids: Vec<u64> = doc.points().filter(|(_, e)| near(nums3(e.get("origin")))).map(|(id, _)| id).take(30).collect();
        let (p, _, _) = piece_of(&doc, &ids, &brushes, &[]).unwrap();
        let src = p.doc(true).unwrap();
        let t = Instant::now();
        let a = absent(&doc, &src, p.meta.at.unwrap());
        eprintln!("{} blocks and {} things: {} already there, {} left, in {:?}", brushes.len(), ids.len(), a.already, a.parts.solids.len() + a.parts.points.len(), t.elapsed());
        let mut w = local_world(doc);
        w.resource_mut::<Clip>().hold_for_test(&p);
        let t = Instant::now();
        let v = paste_in_place(&mut w).unwrap();
        eprintln!("paste, all there: {:?} {}", t.elapsed(), v["notice"]);
        let mut far = p.clone();
        far.meta.at = far.meta.at.map(|a| [a[0], a[1], a[2] + 20000.0]);
        w.resource_mut::<Clip>().hold_for_test(&far);
        let t = Instant::now();
        let v = paste_in_place(&mut w).unwrap();
        eprintln!("paste, none there: {:?} {}", t.elapsed(), v["notice"]);
    }

    #[test]
    fn a_house_partly_deleted_gets_back_only_what_is_missing() {
        let dir = scratch("house");
        let old = Doc::from_text(dir.join("old.vmf"), house(&[10, 20, 30], &[41, 51], true)).unwrap();
        let (p, _, _) = piece_of(&old, &[60], &[10, 20, 30, 41, 51], &[]).unwrap();
        // the map now: one wall, half the roof and the chair gone
        let mut w = local_world(Doc::from_text(dir.join("now.vmf"), house(&[10, 30], &[41], false)).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!(v["already"], 3, "{v}");
        let brushes = ids_of(&v, "brushes");
        let things = ids_of(&v, "things");
        assert_eq!((things.len(), brushes.len()), (1, 2));
        assert!(v["notice"].as_str().unwrap().starts_with("Вставлено на прежнее место: вещей 1, блоков 2. уже на месте: 3"), "{v}");
        let d = &w.resource::<Editor>().doc;
        assert_eq!(boxes(d, &brushes), boxes(&old, &[20, 51]));
        // the half of the roof goes back into the roof that is still there
        let roof_half = brushes.iter().copied().find(|id| crate::prefab::solid_box(d.solid(*id).unwrap()).unwrap().0[2] == 128.0).unwrap();
        assert_eq!(d.solid_owner(roof_half).and_then(|o| o.entity()), Some(40));
        assert_eq!(d.solids().filter(|(_, o)| o.entity().is_some()).count(), 2);
        let chair = d.get(things[0]).unwrap();
        assert_eq!((chair.get("origin"), chair.get("angles")), (Some("128 128 0"), Some("0 90 0")));
        // and now the house is whole: nothing more to add
        assert_eq!(paste_in_place(&mut w).unwrap()["pasted"], 0);
        // one Ctrl+Z takes back all of it
        assert!(crate::editor::undo(&mut w, false).is_some());
        let d = &w.resource::<Editor>().doc;
        assert!(brushes.iter().all(|id| d.solid(*id).is_none()) && d.get(things[0]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_from_an_older_editor_pastes_at_the_cursor_only() {
        let dir = scratch("oldclip");
        let a = Doc::from_text(dir.join("a.vmf"), map_a()).unwrap();
        let p = copy_all_but_world(&a);
        // the text an editor without the place wrote
        let mut meta: Value = serde_json::to_value(&p.meta).unwrap();
        meta.as_object_mut().unwrap().remove("at");
        let text = format!("{HEAD}\n{}\n{}", meta, p.vmf);
        assert!(!text.contains("\"at\""));
        let old = Piece::read(&text).expect("the old text reads");
        assert_eq!(old.meta.at, None);
        // and an older editor reads the new text: the place is a field it does not know
        let new_meta: serde_json::Map<String, Value> = serde_json::from_str(p.text().lines().nth(1).unwrap()).unwrap();
        assert!(new_meta.contains_key("at"));

        let mut w = local_world(Doc::from_text(dir.join("b.vmf"), map_b()).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&old);
        let err = paste_in_place(&mut w).unwrap_err();
        assert!(err.contains("не помнит"), "{err}");
        assert!(w.resource::<crate::editor::History>().undo.is_empty());
        let v = paste(&mut w, [300.0, 0.0, 80.0]).unwrap();
        assert_eq!(v["pasted"], 4);
        // a piece that knows its place says so after an ordinary paste into another map
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste(&mut w, [-300.0, 0.0, 80.0]).unwrap();
        assert!(v["notice"].as_str().unwrap().contains("на прежнее место"), "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn grouped_paste_and_undo_rollback_atomically_on_sidecar_write_error() {
        let dir = std::env::temp_dir().join(format!("rh_mapclip_group_fail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut src_vmf = String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n");
        src_vmf += &solid(2, [0, 0, 0], [64, 64, 64]);
        src_vmf += "}\n";
        src_vmf += &point(40, "prop_static", "", "32 32 96", "");
        let src_doc = Doc::from_text(dir.join("src.vmf"), src_vmf).unwrap();
        let (piece, _, _) = piece_of(&src_doc, &[40], &[2], &[vec![2, 40]]).unwrap();

        let dst_path = dir.join("fail.vmf");
        let dst_vmf = map_b();
        std::fs::write(&dst_path, &dst_vmf).unwrap();
        let mut w = local_world(Doc::from_text(dst_path.clone(), dst_vmf).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&piece);

        // Block sidecar write with a directory at the sidecar path.
        let gf = crate::tools::groups_file(&dst_path);
        std::fs::create_dir_all(&gf).unwrap();
        let before = w.resource::<Editor>().doc.render();
        let err = paste(&mut w, [64.0, 64.0, 0.0]).unwrap_err();
        assert!(err.contains("группы не записаны"), "{err}");
        assert_eq!(w.resource::<Editor>().doc.render(), before);
        assert_eq!(w.resource::<Editor>().revision, 0);
        assert!(w.resource::<crate::editor::History>().undo.is_empty());
        assert!(w.resource::<crate::tools::Groups>().list.is_empty());
        assert_eq!(w.resource::<Editor>().doc.aside(crate::collab::server::GROUPS), None);

        // Unblock and paste cleanly.
        std::fs::remove_dir(&gf).unwrap();
        let pasted = paste(&mut w, [64.0, 64.0, 0.0]).unwrap();
        let new_prop = pasted["things"][0].as_u64().unwrap();
        let new_solid = pasted["brushes"][0].as_u64().unwrap();
        let mut grp = vec![new_prop, new_solid];
        grp.sort_unstable();
        assert!(w.resource::<crate::tools::Groups>().has_exact(&grp));

        // Block sidecar write again and attempt undo: everything must roll back cleanly.
        std::fs::remove_file(&gf).unwrap();
        std::fs::create_dir_all(&gf).unwrap();
        assert!(crate::editor::undo(&mut w, false).is_none());
        assert!(w.resource::<crate::editor::History>().failed.as_deref().is_some_and(|e| e.contains("группы не записаны")));
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1);
        assert!(w.resource::<crate::editor::History>().redo.is_empty());
        assert!(w.resource::<Editor>().doc.get(new_prop).is_some());
        assert!(w.resource::<Editor>().doc.solid(new_solid).is_some());
        assert!(w.resource::<crate::tools::Groups>().has_exact(&grp));

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn head_of_map() -> String {
        String::from("versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n")
    }

    /// A door of two blocks and, with `relay`, the relay that opens it.
    fn door_yard(both: bool, relay: bool, door_keys: &str) -> String {
        let mut s = head_of_map();
        s += &solid(2, [-1024, -1024, -16], [1024, 1024, 0]);
        s += "}\n";
        let second = if both { solid(41, [64, -2, 48], [112, 2, 96]) } else { String::new() };
        s += &format!("entity\n{{\n\t\"id\" \"30\"\n\t\"classname\" \"func_door\"\n\t\"targetname\" \"door_a\"\n{door_keys}{}{second}}}\n", solid(31, [64, -2, 0], [112, 2, 48]));
        if relay {
            s += &point(50, "logic_relay", "rele", "0 -64 16", "\t\t\"OnTrigger\" \"door_a,Open,,0,-1\"\n");
        }
        s
    }

    #[test]
    fn a_block_goes_back_into_its_named_door_and_the_relay_still_opens_it() {
        let dir = scratch("door");
        let old = Doc::from_text(dir.join("old.vmf"), door_yard(true, true, "")).unwrap();
        let (p, _, _) = piece_of(&old, &[50], &[31, 41], &[]).unwrap();
        let mut w = local_world(Doc::from_text(dir.join("now.vmf"), door_yard(false, false, "")).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["already"].as_u64(), ids_of(&v, "things").len(), ids_of(&v, "brushes").len()), (Some(1), 1, 1), "{v}");
        assert!(v["missing_links"].as_array().unwrap().is_empty(), "{v}");
        let d = &w.resource::<Editor>().doc;
        assert_eq!(d.solid_owner(ids_of(&v, "brushes")[0]).and_then(|o| o.entity()), Some(30), "the block is back in door_a");
        let relay = d.head(ids_of(&v, "things")[0]).unwrap();
        let rows = crate::outputs::rows(&relay.conn);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].target, "door_a", "{rows:?}");
        let names: Vec<String> = d.heads().iter().filter_map(|(_, h)| h.get("targetname").map(str::to_string)).collect();
        assert_eq!(names.iter().filter(|n| n.starts_with("door_a")).count(), 1, "{names:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_block_does_not_join_a_building_that_only_looks_the_same() {
        let dir = scratch("otherowner");
        // another door stands where the first half was, with another name: the piece's door comes back whole
        let old = Doc::from_text(dir.join("old.vmf"), door_yard(true, true, "")).unwrap();
        let (p, _, _) = piece_of(&old, &[50], &[31, 41], &[]).unwrap();
        let now = door_yard(false, false, "").replace("\"door_a\"", "\"door_b\"");
        let mut w = local_world(Doc::from_text(dir.join("now.vmf"), now).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        let d = &w.resource::<Editor>().doc;
        let owner = d.solid_owner(ids_of(&v, "brushes")[0]).and_then(|o| o.entity()).unwrap();
        assert_ne!(owner, 30, "{v}");
        let door = d.head(owner).unwrap();
        let relay = d.head(ids_of(&v, "things")[0]).unwrap();
        assert_eq!(crate::outputs::rows(&relay.conn)[0].target, door.get("targetname").unwrap());

        // unnamed: a func_detail with keys of its own is another one
        let old = Doc::from_text(dir.join("old2.vmf"), house(&[10, 20, 30], &[41, 51], false)).unwrap();
        let (p, _, _) = piece_of(&old, &[], &[41, 51], &[]).unwrap();
        let now = house(&[10, 20, 30], &[41], false).replace("\"classname\" \"func_detail\"\n", "\"classname\" \"func_detail\"\n\t\"disableshadows\" \"1\"\n");
        let mut w = local_world(Doc::from_text(dir.join("now2.vmf"), now).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        let d = &w.resource::<Editor>().doc;
        assert_ne!(d.solid_owner(ids_of(&v, "brushes")[0]).and_then(|o| o.entity()), Some(40), "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A ground block whose top carries relief: `row` is each of its five rows of heights, `alpha` of paint.
    fn ground(row: &str, alpha: &str) -> String {
        let rows = |name: &str, v: &str| {
            let mut s = format!("\t\t\t\t{name}\n\t\t\t\t{{\n");
            for i in 0..5 {
                s += &format!("\t\t\t\t\t\"row{i}\" \"{v}\"\n");
            }
            s + "\t\t\t\t}\n"
        };
        let disp = format!(
            "\t\t\tdispinfo\n\t\t\t{{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\t\"startposition\" \"[0 0 0]\"\n\t\t\t\t\"elevation\" \"0\"\n\t\t\t\t\"subdiv\" \"0\"\n{}{}{}\t\t\t}}\n",
            rows("normals", &"0 0 1 ".repeat(5).trim().to_string()),
            rows("distances", row),
            rows("alphas", alpha)
        );
        let b = solid(10, [0, 0, -16], [256, 256, 0]);
        // the relief goes into the first side, the top
        let at = b.find("\t\t}\n").unwrap();
        let mut s = head_of_map();
        s += &b[..at];
        s += &disp;
        s += &b[at..];
        s += "}\n";
        s
    }

    #[test]
    fn other_relief_in_the_same_place_is_told_and_left_alone() {
        let dir = scratch("relief");
        let hill = "0 8 16 8 0";
        let old = Doc::from_text(dir.join("old.vmf"), ground(hill, "0 0 0 0 0")).unwrap();
        let (p, _, _) = piece_of(&old, &[], &[10], &[]).unwrap();
        // the same relief: in place
        let mut w = local_world(Doc::from_text(dir.join("same.vmf"), ground(hill, "0 0 0 0 0")).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["pasted"].as_u64(), v["already"].as_u64(), v["other_relief"].as_u64()), (Some(0), Some(1), Some(0)), "{v}");
        // smoothed since, or painted otherwise: neither doubled nor overwritten
        for (name, now) in [("flat", ground("0 0 0 0 0", "0 0 0 0 0")), ("paint", ground(hill, "0 255 255 0 0"))] {
            let mut w = local_world(Doc::from_text(dir.join(format!("{name}.vmf")), now).unwrap());
            let before = w.resource::<Editor>().doc.render();
            w.resource_mut::<Clip>().hold_for_test(&p);
            let v = paste_in_place(&mut w).unwrap();
            assert_eq!((v["pasted"].as_u64(), v["already"].as_u64(), v["other_relief"].as_u64()), (Some(0), Some(0), Some(1)), "{name}: {v}");
            assert!(v["notice"].as_str().unwrap().contains("другой рельеф"), "{v}");
            assert_eq!(w.resource::<Editor>().doc.render(), before);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn things_without_a_model_in_one_spot_are_told_apart_by_name_and_outputs() {
        let dir = scratch("relays");
        let mut s = head_of_map();
        s += "}\n";
        let one = point(50, "logic_relay", "rele_a", "0 0 16", "\t\t\"OnTrigger\" \"lamp,TurnOn,,0,-1\"\n");
        let two = point(51, "logic_relay", "rele_b", "0 0 16", "\t\t\"OnTrigger\" \"lamp,TurnOff,,0,-1\"\n");
        let old = Doc::from_text(dir.join("old.vmf"), format!("{s}{one}{two}")).unwrap();
        let (p, _, _) = piece_of(&old, &[50, 51], &[], &[]).unwrap();
        // the one left is written another way: numbers and separators of the outputs differ
        let left = one.replace("lamp,TurnOn,,0,-1", "lamp\u{1b}TurnOn\u{1b}\u{1b}0.0\u{1b}-1");
        let mut w = local_world(Doc::from_text(dir.join("now.vmf"), format!("{s}{left}")).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["already"].as_u64(), ids_of(&v, "things").len()), (Some(1), 1), "{v}");
        let back = w.resource::<Editor>().doc.head(ids_of(&v, "things")[0]).unwrap();
        assert_eq!(back.get("targetname"), Some("rele_b"));
        assert_eq!(paste_in_place(&mut w).unwrap()["pasted"], 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_turned_block_far_from_the_middle_of_the_map_is_found_in_place() {
        let dir = scratch("far");
        let mut s = head_of_map();
        s += &turned_block_at(10, 12000.0);
        s += "}\n";
        let doc = Doc::from_text(dir.join("far.vmf"), s).unwrap();
        let (p, _, _) = piece_of(&doc, &[], &[10], &[]).unwrap();
        let mut w = local_world(doc);
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["pasted"].as_u64(), v["already"].as_u64()), (Some(0), Some(1)), "{v}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_group_partly_in_place_is_whole_again_and_goes_with_one_undo() {
        let dir = scratch("halfgroup");
        let two = |both: bool| {
            let mut s = head_of_map();
            s += &solid(10, [0, 0, 0], [64, 64, 64]);
            if both {
                s += &solid(20, [128, 0, 0], [192, 64, 64]);
            }
            s + "}\n"
        };
        let old = Doc::from_text(dir.join("old.vmf"), two(true)).unwrap();
        let (p, _, _) = piece_of(&old, &[], &[10, 20], &[vec![10, 20]]).unwrap();
        let now = dir.join("now.vmf");
        std::fs::write(&now, two(false)).unwrap();
        let mut w = local_world(Doc::from_text(now, two(false)).unwrap());
        w.resource_mut::<Clip>().hold_for_test(&p);
        let v = paste_in_place(&mut w).unwrap();
        assert_eq!((v["already"].as_u64(), v["groups"].as_u64()), (Some(1), Some(1)), "{v}");
        let new = ids_of(&v, "brushes")[0];
        let mut want = vec![10, new];
        want.sort_unstable();
        assert!(w.resource::<crate::tools::Groups>().has_exact(&want));
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1);
        assert!(crate::editor::undo(&mut w, false).is_some());
        assert!(w.resource::<crate::tools::Groups>().list.is_empty());
        assert!(w.resource::<Editor>().doc.solid(10).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
