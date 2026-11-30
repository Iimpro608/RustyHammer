//! The VMF as text. Every top-level block keeps its exact bytes; only point entities that were changed,
//! removed or added are written anew, and brushes are spliced in and out of their blocks, so an unedited
//! file saves byte for byte and an edited one differs only in the touched blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ent {
    /// Keyvalues in file order, `id` included.
    pub kv: Vec<(String, String)>,
    /// Child blocks (connections, editor, solids) exactly as they were written, with their indentation.
    pub subs: String,
}

impl Ent {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        match self.kv.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(k)) {
            Some(slot) => slot.1 = v,
            None => self.kv.push((k.to_string(), v)),
        }
    }

    pub fn remove(&mut self, k: &str) {
        self.kv.retain(|(a, _)| !a.eq_ignore_ascii_case(k));
    }

    pub fn class(&self) -> &str {
        self.get("classname").unwrap_or("")
    }

    pub fn has_solids(&self) -> bool {
        self.subs.lines().any(|l| l.trim() == "solid")
    }

    pub fn vec3(&self, k: &str) -> Option<[f32; 3]> {
        let v: Vec<f32> = self.get(k)?.split_whitespace().filter_map(|t| t.parse().ok()).collect();
        (v.len() >= 3).then(|| [v[0], v[1], v[2]])
    }
}

struct Slot {
    orig: Option<Ent>,
    cur: Option<Ent>,
    /// Point entities can be edited; brush entities and worldspawn are read-only.
    point: bool,
}

enum Seg {
    Raw(Range<usize>),
    Entity { range: Range<usize>, id: u64 },
}

/// Where a brush lives: the world, an entity of the file, or a brush entity made for it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum SolidOwner {
    World,
    Entity(u64),
    /// A brush entity made in the editor; `conn` is its connections block as written (empty for none).
    New { id: u64, kv: Vec<(String, String)>, conn: String },
}

impl SolidOwner {
    pub fn entity(&self) -> Option<u64> {
        match self {
            SolidOwner::World => None,
            SolidOwner::Entity(id) | SolidOwner::New { id, .. } => Some(*id),
        }
    }
}

struct SolidSlot {
    owner: SolidOwner,
    /// Range in the file text; none for brushes added since.
    range: Option<Range<usize>>,
    orig: Option<String>,
    cur: Option<String>,
    /// Bumped on every change of `cur`, for caches of per-brush figures.
    ver: u32,
}

/// A brush's state for the crash copy: id, text, owner.
pub type SolidState = (u64, Option<String>, SolidOwner);

/// Solid blocks directly inside a top-level block: ranges relative to it.
fn solid_spans(block: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut pos = 0;
    let mut name: Option<(usize, bool)> = None;
    let mut start = None;
    for line in block.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
            if depth == 2 {
                if let Some((p, true)) = name {
                    start = Some(p);
                }
            }
            name = None;
        } else if t == "}" {
            if depth == 2 {
                if let Some(a) = start.take() {
                    out.push(a..pos + line.len());
                }
            }
            depth -= 1;
            name = None;
        } else if !t.is_empty() && !t.starts_with('"') {
            name = Some((pos, t == "solid"));
        } else {
            name = None;
        }
        pos += line.len();
    }
    out
}

/// The number of an `"id"` line, however key and value are spaced.
fn line_id(line: &str) -> Option<u64> {
    match crate::brushedit::kv_parts(line) {
        Some((_, "id", v, _)) => v.trim().parse().ok(),
        _ => None,
    }
}

/// The `connections { вЂ¦ }` child block of an entity's child text, as written.
fn connections_block(subs: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    let mut inside = false;
    for line in subs.split_inclusive('\n') {
        let t = line.trim();
        if !inside && depth == 0 && t == "connections" {
            inside = true;
        }
        if inside {
            out.push_str(line);
        }
        depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
        if inside && depth == 0 && t.ends_with('}') {
            inside = false;
        }
    }
    out
}

/// The `id` of a solid block: its first id line (the sides' ids come after it).
pub fn solid_id(text: &str) -> Option<u64> {
    text.lines().find_map(line_id)
}

static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct Doc {
    pub path: PathBuf,
    text: String,
    segs: Vec<Seg>,
    slots: BTreeMap<u64, Slot>,
    /// Order of ids as they appear, new ones appended.
    order: Vec<u64>,
    next_id: u64,
    nl: &'static str,
    solids: BTreeMap<u64, SolidSlot>,
    /// Byte offset of the world block's closing brace, where added world brushes go.
    world_close: Option<usize>,
    /// The world block's own keyvalues (skyname and the like), before its first child block.
    world_head: Option<Range<usize>>,
    /// World keyvalues changed in the editor: key as the file spells it, new value.
    world_set: BTreeMap<String, String>,
    /// Entities and brushes that differ from the file, kept up to date by every change: comparing
    /// the whole map each frame cost ~10 ms on the big one.
    ch_ents: BTreeSet<u64>,
    ch_solids: BTreeSet<u64>,
    /// Different for every Doc made in this run, so a per-brush cache never mixes two documents.
    pub epoch: u64,
    /// Size and time of `path` on disk when it was read or last written here; None when not known.
    pub disk: Option<Stamp>,
}

/// Size and modification time of a file.
pub type Stamp = (u64, std::time::SystemTime);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

impl Doc {
    /// Refuses to write over `path` when another program (Hammer, a second editor) changed it since it was
    /// read or written here: its changes would be lost without a word.
    pub fn check_disk(&self) -> Result<(), String> {
        let Some(was) = self.disk else { return Ok(()) };
        match stamp(&self.path) {
            Some(now) if now != was => Err(format!(
                "{} РёР·РјРµРЅРёР»Рё СЃРЅР°СЂСѓР¶Рё (Hammer РёР»Рё РґСЂСѓРіРѕР№ СЂРµРґР°РєС‚РѕСЂ) РїРѕСЃР»Рµ С‚РѕРіРѕ, РєР°Рє РѕРЅ РѕС‚РєСЂС‹С‚ Р·РґРµСЃСЊ. РЎРѕС…СЂР°РЅРµРЅРёРµ РѕС‚РјРµРЅРµРЅРѕ, С‡С‚РѕР±С‹ РЅРµ СЃС‚РµСЂРµС‚СЊ С‚Рµ РїСЂР°РІРєРё: РѕС‚РєСЂРѕР№С‚Рµ С„Р°Р№Р» Р·Р°РЅРѕРІРѕ РёР»Рё СЃРѕС…СЂР°РЅРёС‚Рµ РєРѕРїРёСЋ РІ РЅРѕРІС‹Р№ С„Р°Р№Р»",
                self.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            )),
            _ => Ok(()),
        }
    }
}

/// Top-level blocks as byte ranges: (name, range including the trailing line break). Gaps are not returned.
fn top_blocks(text: &str) -> Result<Vec<(String, Range<usize>)>, String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let line_of = |pos: usize| text[..pos].bytes().filter(|&c| c == b'\n').count() + 1;
    while i < b.len() {
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        // a `//` line between blocks is a comment to Hammer and vbsp; it stays in the gap as written
        if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'{' {
            i += 1;
        }
        let name = text[start..i].to_string();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'{' {
            return Err(format!("line {}: '{{' expected after {name}", line_of(i.min(b.len()))));
        }
        let mut depth = 0i32;
        let mut quoted = false;
        while i < b.len() {
            match b[i] {
                b'"' => quoted = !quoted,
                b'\n' => quoted = false,
                b'/' if !quoted && b.get(i + 1) == Some(&b'/') => {
                    while i + 1 < b.len() && b[i + 1] != b'\n' {
                        i += 1;
                    }
                }
                b'{' if !quoted => depth += 1,
                b'}' if !quoted => {
                    depth -= 1;
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        if depth != 0 {
            return Err(format!("line {}: block {name} is not closed", line_of(start)));
        }
        if i < b.len() && b[i] == b'\r' {
            i += 1;
        }
        if i < b.len() && b[i] == b'\n' {
            i += 1;
        }
        out.push((name, start..i));
    }
    Ok(out)
}

/// The keyvalue lines of a block: from the line after its `{` to the first line that is not a keyvalue.
fn head_of(block: &str) -> Option<Range<usize>> {
    let open = block.find('{')?;
    let start = block[open..].find('\n')? + open + 1;
    let mut end = start;
    for line in block[start..].split_inclusive('\n') {
        if kv_line(line).is_none() {
            break;
        }
        end += line.len();
    }
    Some(start..end)
}

fn kv_line(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    let rest = t.strip_prefix('"')?;
    let k_end = rest.find('"')?;
    let k = &rest[..k_end];
    let rest = rest[k_end + 1..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let v_end = rest.rfind('"')?;
    Some((k.to_string(), rest[..v_end].to_string()))
}

/// Body of `entity { ... }`: keyvalues at depth 1, child blocks kept verbatim.
fn parse_entity(block: &str) -> Ent {
    let mut kv = Vec::new();
    let mut subs = String::new();
    let mut depth = 0i32;
    let mut pending_name: Option<&str> = None;
    for line in block.split_inclusive('\n') {
        let t = line.trim();
        if depth == 0 {
            if t == "{" {
                depth = 1;
            }
            continue;
        }
        if depth == 1 {
            if t == "}" {
                depth = 0;
                continue;
            }
            if let Some(p) = kv_line(line) {
                if pending_name.is_none() {
                    kv.push(p);
                    continue;
                }
            }
            if t == "{" {
                if let Some(n) = pending_name.take() {
                    subs.push_str(n);
                }
                subs.push_str(line);
                depth = 2;
                continue;
            }
            if !t.is_empty() {
                if let Some(n) = pending_name.replace(line) {
                    subs.push_str(n);
                }
            }
            continue;
        }
        subs.push_str(line);
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        }
    }
    Ent { kv, subs }
}

pub fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return "0".into();
    }
    let r = (v as f64 * 100.0).round() / 100.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        let s = format!("{r:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

pub fn fmt_vec3(v: [f32; 3]) -> String {
    format!("{} {} {}", fmt_num(v[0]), fmt_num(v[1]), fmt_num(v[2]))
}

impl Doc {
    pub fn from_text(path: PathBuf, text: String) -> Result<Doc, String> {
        // new blocks take the line ends most of the file has: one CRLF block in an LF map must not make them CRLF
        let crlf = text.matches("\r\n").count();
        let nl = if crlf * 2 > text.matches('\n').count() { "\r\n" } else { "\n" };
        let blocks = top_blocks(&text)?;
        let mut segs = Vec::new();
        let mut slots = BTreeMap::new();
        let mut order = Vec::new();
        let mut pos = 0;
        let max_id = text.lines().filter_map(line_id).max().unwrap_or(0);
        if max_id == u64::MAX {
            return Err("РІ РєР°СЂС‚Рµ id = 18446744073709551615, РЅРѕРІС‹Рј РІРµС‰Р°Рј РЅРµ РѕСЃС‚Р°РЅРµС‚СЃСЏ РЅРѕРјРµСЂРѕРІ".into());
        }
        let mut solids = BTreeMap::new();
        let mut world_close = None;
        let mut world_head = None;
        for (name, r) in blocks {
            if r.start > pos {
                segs.push(Seg::Raw(pos..r.start));
            }
            pos = r.end;
            let block_owner = match name.as_str() {
                "world" => Some(SolidOwner::World),
                "entity" => solid_id(&text[r.clone()]).map(SolidOwner::Entity),
                _ => None,
            };
            if let Some(owner) = &block_owner {
                for sp in solid_spans(&text[r.clone()]) {
                    let abs = r.start + sp.start..r.start + sp.end;
                    if let Some(sid) = solid_id(&text[abs.clone()]) {
                        if solids.contains_key(&sid) {
                            continue;
                        }
                        let t = text[abs.clone()].to_string();
                        solids.insert(sid, SolidSlot { owner: owner.clone(), range: Some(abs), orig: Some(t.clone()), cur: Some(t), ver: 0 });
                    }
                }
                if name == "world" {
                    world_close = text[r.clone()].trim_end().rfind('}').map(|i| r.start + i);
                    world_head = head_of(&text[r.clone()]).map(|h| r.start + h.start..r.start + h.end);
                }
            }
            if name != "entity" {
                segs.push(Seg::Raw(r));
                continue;
            }
            let e = parse_entity(&text[r.clone()]);
            let id = match e.get("id").and_then(|v| v.parse::<u64>().ok()) {
                Some(id) if !slots.contains_key(&id) => id,
                // entities without a usable id stay as text
                _ => {
                    segs.push(Seg::Raw(r));
                    continue;
                }
            };
            let point = !e.has_solids() && e.class() != "worldspawn";
            slots.insert(id, Slot { orig: Some(e.clone()), cur: Some(e), point });
            order.push(id);
            segs.push(Seg::Entity { range: r, id });
        }
        if pos < text.len() {
            segs.push(Seg::Raw(pos..text.len()));
        }
        Ok(Doc { path, text, segs, slots, order, next_id: max_id + 1, nl, solids, world_close, world_head, world_set: BTreeMap::new(), ch_ents: BTreeSet::new(), ch_solids: BTreeSet::new(), disk: None, epoch: EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed) })
    }

    /// The file as it was read or last saved.
    pub fn source(&self) -> &str {
        &self.text
    }

    pub fn get(&self, id: u64) -> Option<&Ent> {
        self.slots.get(&id).and_then(|s| s.cur.as_ref())
    }

    /// The entity as it was when the file was read or last saved.
    pub fn orig(&self, id: u64) -> Option<&Ent> {
        self.slots.get(&id).and_then(|s| s.orig.as_ref())
    }

    /// A keyvalue of the `world` block (skyname and the like): the editor's value, else the file's.
    pub fn world_key(&self, key: &str) -> Option<String> {
        if let Some(v) = self.world_set.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.clone()) {
            return Some(v);
        }
        self.world_key_file(key)
    }

    /// Value range of a world keyvalue in the file text.
    fn world_value_range(&self, key: &str) -> Option<Range<usize>> {
        let h = self.world_head.clone()?;
        let mut at = h.start;
        for line in self.text[h].split_inclusive('\n') {
            if kv_line(line).is_some_and(|(k, _)| k.eq_ignore_ascii_case(key)) {
                let q: Vec<usize> = line.match_indices('"').map(|(i, _)| i).collect();
                if q.len() >= 4 {
                    return Some(at + q[2] + 1..at + q[q.len() - 1]);
                }
            }
            at += line.len();
        }
        None
    }

    /// Sets a keyvalue of the world block. The file's own value, or `None`, takes the change back.
    pub fn set_world_key(&mut self, key: &str, value: Option<String>) -> Result<(), String> {
        if self.world_head.is_none() {
            return Err("РІ РєР°СЂС‚Рµ РЅРµС‚ Р±Р»РѕРєР° world".into());
        }
        if [key, value.as_deref().unwrap_or("")].iter().any(|s| s.contains(['"', '\n', '\r'])) {
            return Err(format!("В«{key}В»: РєР°РІС‹С‡РєРё Рё РїРµСЂРµРЅРѕСЃС‹ СЃС‚СЂРѕРє РІ РєР»СЋС‡Р°С… Рё Р·РЅР°С‡РµРЅРёСЏС… VMF РЅРµ РґРѕРїСѓСЃРєР°СЋС‚СЃСЏ"));
        }
        let file = self.world_key_file(key);
        let name = self.world_set.keys().find(|k| k.eq_ignore_ascii_case(key)).cloned().unwrap_or_else(|| key.to_string());
        match value {
            Some(v) if Some(&v) != file.as_ref() => {
                self.world_set.insert(name, v);
            }
            _ => {
                self.world_set.remove(&name);
            }
        }
        Ok(())
    }

    pub fn world_key_file(&self, key: &str) -> Option<String> {
        let start = self.text.find("\nworld")?;
        let end = self.text[start..].find("\n\tsolid").map(|e| start + e).unwrap_or(self.text.len().min(start + 8192));
        let pat = format!("\"{key}\" \"");
        let i = self.text[start..end].find(&pat)? + start + pat.len();
        let j = self.text[i..].find('"')? + i;
        Some(self.text[i..j].to_string())
    }

    pub fn is_point(&self, id: u64) -> bool {
        self.slots.get(&id).map(|s| s.point).unwrap_or(false)
    }

    /// Live point entities in file order.
    pub fn points(&self) -> impl Iterator<Item = (u64, &Ent)> {
        self.order.iter().filter_map(|id| {
            let s = &self.slots[id];
            if s.point { s.cur.as_ref().map(|e| (*id, e)) } else { None }
        })
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// The id `alloc_id` would give next, for work planned on a shared borrow; [`Self::reserve_to`] then
    /// takes the ids it used.
    pub fn peek_id(&self) -> u64 {
        self.next_id
    }

    pub fn reserve_to(&mut self, last: u64) {
        self.next_id = self.next_id.max(last + 1);
    }

    /// Sets the state of a point entity: `None` removes it, an unknown id adds it.
    pub fn put(&mut self, id: u64, ent: Option<Ent>) -> Result<(), String> {
        let r = self.put_inner(id, ent);
        if let Some(s) = self.slots.get(&id) {
            if s.orig != s.cur {
                self.ch_ents.insert(id);
            } else {
                self.ch_ents.remove(&id);
            }
        }
        r
    }

    fn put_inner(&mut self, id: u64, ent: Option<Ent>) -> Result<(), String> {
        // a VMF string has no escapes: a quote or a line break would end it early and break the file
        if let Some(e) = &ent {
            if let Some((k, _)) = e.kv.iter().find(|(k, v)| [k, v].iter().any(|s| s.contains(['"', '\n', '\r']))) {
                return Err(format!("В«{k}В»: РєР°РІС‹С‡РєРё Рё РїРµСЂРµРЅРѕСЃС‹ СЃС‚СЂРѕРє РІ РєР»СЋС‡Р°С… Рё Р·РЅР°С‡РµРЅРёСЏС… VMF РЅРµ РґРѕРїСѓСЃРєР°СЋС‚СЃСЏ"));
            }
        }
        match self.slots.get_mut(&id) {
            Some(s) if !s.point => Err(format!("entity {id} is a brush entity and cannot be edited")),
            Some(s) => {
                s.cur = ent.map(|mut e| {
                    e.set("id", id.to_string());
                    e
                });
                Ok(())
            }
            None => {
                let Some(mut e) = ent else { return Ok(()) };
                // Hammer writes the id first
                e.remove("id");
                e.kv.insert(0, ("id".to_string(), id.to_string()));
                if e.has_solids() {
                    return Err("new entities cannot carry brushes".into());
                }
                self.slots.insert(id, Slot { orig: None, cur: Some(e), point: true });
                self.order.push(id);
                self.next_id = self.next_id.max(id + 1);
                Ok(())
            }
        }
    }

    /// Live brushes with their owners.
    pub fn solids(&self) -> impl Iterator<Item = (u64, &SolidOwner)> {
        self.solids.iter().filter(|(_, s)| s.cur.is_some()).map(|(id, s)| (*id, &s.owner))
    }

    /// Version of a brush's text: changes whenever the text does (with `epoch`, a cache key).
    pub fn solid_ver(&self, id: u64) -> u32 {
        self.solids.get(&id).map(|s| s.ver).unwrap_or(0)
    }

    pub fn solid(&self, id: u64) -> Option<&str> {
        self.solids.get(&id).and_then(|s| s.cur.as_deref())
    }

    pub fn solid_orig(&self, id: u64) -> Option<&str> {
        self.solids.get(&id).and_then(|s| s.orig.as_deref())
    }

    pub fn solid_owner(&self, id: u64) -> Option<&SolidOwner> {
        self.solids.get(&id).map(|s| &s.owner)
    }

    /// Keyvalues of the brush entity a brush belongs to; none for the world.
    pub fn owner_kv(&self, owner: &SolidOwner) -> Option<Vec<(String, String)>> {
        match owner {
            SolidOwner::World => None,
            SolidOwner::Entity(id) => self.slots.get(id).and_then(|s| s.cur.as_ref()).map(|e| e.kv.clone()),
            SolidOwner::New { kv, .. } => Some(kv.clone()),
        }
    }

    /// The connections block of the brush entity a brush belongs to, so a copy keeps its outputs.
    pub fn owner_conn(&self, owner: &SolidOwner) -> String {
        match owner {
            SolidOwner::World => String::new(),
            SolidOwner::Entity(id) => self.slots.get(id).and_then(|s| s.cur.as_ref()).map(|e| connections_block(&e.subs)).unwrap_or_default(),
            SolidOwner::New { conn, .. } => conn.clone(),
        }
    }

    /// The owner of a copy made from brushes of `owner`: a new entity `id` with its keyvalues and outputs.
    pub fn copy_owner(&self, owner: &SolidOwner, id: u64) -> SolidOwner {
        let kv = self.owner_kv(owner).unwrap_or_default().into_iter().filter(|(k, _)| k != "id").collect();
        SolidOwner::New { id, kv, conn: self.owner_conn(owner) }
    }

    /// Fingerprint of the file text the document was read from (FNV-1a): changes with every save.
    pub fn base_hash(&self) -> u64 {
        self.text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
    }

    pub fn has_slot(&self, id: u64) -> bool {
        self.slots.contains_key(&id)
    }

    /// Sets the text of a brush (its `id` stays the slot's); `None` removes it.
    pub fn put_solid(&mut self, id: u64, text: Option<String>) -> Result<(), String> {
        let s = self.solids.get_mut(&id).ok_or_else(|| format!("brush {id} is not in the map"))?;
        s.cur = text;
        s.ver += 1;
        if s.orig != s.cur {
            self.ch_solids.insert(id);
        } else {
            self.ch_solids.remove(&id);
        }
        Ok(())
    }

    /// A new brush; its text must carry `id`. A new brush entity takes its id from the owner.
    pub fn add_solid(&mut self, id: u64, text: String, owner: SolidOwner) -> Result<(), String> {
        if self.solids.contains_key(&id) || self.slots.contains_key(&id) {
            return Err(format!("id {id} is taken"));
        }
        if let SolidOwner::New { id: e, .. } = &owner {
            self.next_id = self.next_id.max(e + 1);
        }
        self.next_id = self.next_id.max(id + 1);
        self.solids.insert(id, SolidSlot { owner, range: None, orig: None, cur: Some(text), ver: 0 });
        self.ch_solids.insert(id);
        Ok(())
    }

    /// Brushes that differ from the file.
    pub fn changed_solids(&self) -> Vec<u64> {
        self.ch_solids.iter().copied().collect()
    }

    pub fn solid_states(&self) -> Vec<SolidState> {
        self.ch_solids.iter().filter_map(|id| self.solids.get(id).map(|s| (*id, s.cur.clone(), s.owner.clone()))).collect()
    }

    pub fn restore_solids(&mut self, states: &[SolidState]) -> Result<(), String> {
        for (id, text, owner) in states {
            if self.solids.contains_key(id) {
                self.put_solid(*id, text.clone())?;
            } else if let Some(t) = text {
                self.add_solid(*id, t.clone(), owner.clone())?;
            }
        }
        Ok(())
    }

    pub fn line_break(&self) -> &'static str {
        self.nl
    }

    pub fn changed_ids(&self) -> Vec<u64> {
        if self.ch_ents.is_empty() {
            return Vec::new();
        }
        self.order.iter().copied().filter(|id| self.ch_ents.contains(id)).collect()
    }

    pub fn is_dirty(&self) -> bool {
        !self.ch_ents.is_empty() || !self.ch_solids.is_empty() || !self.world_set.is_empty()
    }

    pub fn changed_solid_count(&self) -> usize {
        self.ch_solids.len()
    }

    pub fn changed_ent_count(&self) -> usize {
        self.ch_ents.len()
    }

    fn ent_text(&self, e: &Ent) -> String {
        let nl = self.nl;
        let mut s = String::with_capacity(64 + e.kv.len() * 32 + e.subs.len());
        s.push_str("entity");
        s.push_str(nl);
        s.push('{');
        s.push_str(nl);
        for (k, v) in &e.kv {
            s.push_str(&format!("\t\"{k}\" \"{v}\"{nl}"));
        }
        s.push_str(&e.subs);
        s.push('}');
        s.push_str(nl);
        s
    }

    /// A changed point entity as its own block with only the changed values, removed lines and new keys
    /// touched: Hammer and other tools write keys after `connections` or in their own order, and the rest of
    /// the block (comments, spacing, unknown children) stays as it was. None when the block does not read
    /// back as `orig`.
    fn kv_spliced(&self, r: Range<usize>, orig: &Ent, cur: &Ent) -> Option<String> {
        if orig.subs != cur.subs {
            return None;
        }
        let block = &self.text[r];
        // (key, value, line range, value range) of the keyvalues at depth 1, the way parse_entity reads them
        let mut lines: Vec<(String, String, Range<usize>, Range<usize>)> = Vec::new();
        let mut head_end = None;
        let mut open_end = None;
        let (mut depth, mut pos, mut named) = (0i32, 0usize, false);
        for line in block.split_inclusive('\n') {
            let t = line.trim();
            let at = pos;
            pos += line.len();
            if depth == 0 {
                if t == "{" {
                    depth = 1;
                    open_end = Some(pos);
                }
                continue;
            }
            if depth == 1 {
                if t == "}" {
                    depth = 0;
                    continue;
                }
                if !named {
                    if let Some((k, v)) = kv_line(line) {
                        let ve = at + line.rfind('"')?;
                        lines.push((k, v.clone(), at..pos, ve - v.len()..ve));
                        if head_end.is_none() || head_end == Some(at) {
                            head_end = Some(pos);
                        }
                        continue;
                    }
                }
                if t == "{" {
                    named = false;
                    depth = 2;
                } else if !t.is_empty() {
                    named = true;
                }
                continue;
            }
            if t == "{" {
                depth += 1;
            } else if t == "}" {
                depth -= 1;
            }
        }
        if lines.len() != orig.kv.len() || lines.iter().zip(&orig.kv).any(|(l, o)| l.0 != o.0 || l.1 != o.1) {
            return None;
        }
        let mut used = vec![false; cur.kv.len()];
        let mut sp: Vec<(usize, usize, String)> = Vec::new();
        for (k, v, line, val) in &lines {
            match cur.kv.iter().enumerate().position(|(i, (ck, _))| !used[i] && ck == k) {
                Some(i) => {
                    used[i] = true;
                    if &cur.kv[i].1 != v {
                        sp.push((val.start, val.end, cur.kv[i].1.clone()));
                    }
                }
                None => sp.push((line.start, line.end, String::new())),
            }
        }
        let add: String = cur.kv.iter().zip(&used).filter(|(_, u)| !**u).map(|((k, v), _)| format!("\t\"{k}\" \"{v}\"{}", self.nl)).collect();
        if !add.is_empty() {
            let at = head_end.or(open_end)?;
            sp.push((at, at, add));
        }
        sp.sort_by_key(|x| (x.0, x.1));
        let mut out = String::with_capacity(block.len() + 64);
        let mut p = 0;
        for (a, b, t) in sp {
            out.push_str(&block[p..a]);
            out.push_str(&t);
            p = b;
        }
        out.push_str(&block[p..]);
        Some(out)
    }

    /// Brush edits as replacements of file ranges, sorted; added world brushes go in before the world's brace.
    fn splices(&self) -> Vec<(usize, usize, String)> {
        let mut v: Vec<(usize, usize, String)> = Vec::new();
        let mut world_add = String::new();
        let mut ent_add: BTreeMap<u64, String> = BTreeMap::new();
        for s in self.solids.values() {
            match (&s.range, &s.owner) {
                (Some(r), _) if s.orig != s.cur => v.push((r.start, r.end, s.cur.clone().unwrap_or_default())),
                (None, SolidOwner::World) => {
                    if let Some(t) = &s.cur {
                        world_add.push_str(t);
                    }
                }
                // a brush brought back into a brush entity of the file (undo after save)
                (None, SolidOwner::Entity(e)) => {
                    if let Some(t) = &s.cur {
                        ent_add.entry(*e).or_default().push_str(t);
                    }
                }
                _ => {}
            }
        }
        for (e, t) in ent_add {
            let range = self.segs.iter().find_map(|s| match s {
                Seg::Entity { range, id } if *id == e => Some(range.clone()),
                _ => None,
            });
            if let Some(r) = range {
                if let Some(close) = self.text[r.clone()].rfind('}') {
                    v.push((r.start + close, r.start + close, t));
                }
            }
        }
        if let (false, Some(at)) = (world_add.is_empty(), self.world_close) {
            v.push((at, at, world_add));
        }
        for (k, val) in &self.world_set {
            match (self.world_value_range(k), &self.world_head) {
                (Some(r), _) => v.push((r.start, r.end, val.clone())),
                (None, Some(h)) => v.push((h.end, h.end, format!("\t\"{k}\" \"{val}\"{}", self.nl))),
                _ => {}
            }
        }
        v.sort_by_key(|x| (x.0, x.1));
        v
    }

    fn copy_spliced(&self, out: &mut String, r: Range<usize>, sp: &[(usize, usize, String)]) {
        let mut pos = r.start;
        let first = sp.partition_point(|x| x.0 < r.start);
        for (a, b, t) in &sp[first..] {
            if *a >= r.end {
                break;
            }
            out.push_str(&self.text[pos..*a]);
            out.push_str(t);
            pos = *b;
        }
        out.push_str(&self.text[pos..r.end]);
    }

    /// Brush entities made for added brushes, as text.
    fn new_brush_entities(&self) -> String {
        let nl = self.nl;
        let mut by: BTreeMap<u64, (&Vec<(String, String)>, &str, String)> = BTreeMap::new();
        for s in self.solids.values() {
            if let (None, SolidOwner::New { id, kv, conn }, Some(t)) = (&s.range, &s.owner, &s.cur) {
                by.entry(*id).or_insert_with(|| (kv, conn.as_str(), String::new())).2.push_str(t);
            }
        }
        let mut out = String::new();
        for (id, (kv, conn, solids)) in by {
            out.push_str(&format!("entity{nl}{{{nl}\t\"id\" \"{id}\"{nl}"));
            for (k, v) in kv.iter().filter(|(k, _)| k != "id") {
                out.push_str(&format!("\t\"{k}\" \"{v}\"{nl}"));
            }
            out.push_str(&solids);
            out.push_str(conn);
            out.push('}');
            out.push_str(nl);
        }
        out
    }

    /// A brush entity of the file whose brushes were all taken out is dropped with them.
    fn emptied(&self, id: u64) -> bool {
        let mut any = false;
        for s in self.solids.values() {
            if s.owner == SolidOwner::Entity(id) {
                if s.cur.is_some() {
                    return false;
                }
                any |= s.range.is_some();
            }
        }
        any
    }

    pub fn render(&self) -> String {
        let last_entity = self.segs.iter().rposition(|s| matches!(s, Seg::Entity { .. }));
        let sp = self.splices();
        let mut out = String::with_capacity(self.text.len() + 4096);
        let added: Vec<&Ent> = self
            .order
            .iter()
            .filter_map(|id| {
                let s = &self.slots[id];
                if s.orig.is_none() { s.cur.as_ref() } else { None }
            })
            .collect();
        for (i, seg) in self.segs.iter().enumerate() {
            match seg {
                Seg::Raw(r) => self.copy_spliced(&mut out, r.clone(), &sp),
                Seg::Entity { range, id } => {
                    let s = &self.slots[id];
                    if !s.point && self.emptied(*id) {
                    } else if s.orig == s.cur {
                        self.copy_spliced(&mut out, range.clone(), &sp);
                    } else if let Some(e) = &s.cur {
                        match s.orig.as_ref().and_then(|o| self.kv_spliced(range.clone(), o, e)) {
                            Some(t) => out.push_str(&t),
                            None => out.push_str(&self.ent_text(e)),
                        }
                    }
                }
            }
            if Some(i) == last_entity {
                for e in &added {
                    out.push_str(&self.ent_text(e));
                }
                out.push_str(&self.new_brush_entities());
            }
        }
        if last_entity.is_none() {
            for e in &added {
                out.push_str(&self.ent_text(e));
            }
            out.push_str(&self.new_brush_entities());
        }
        out
    }

    /// After a successful save the written text is the new original.
    pub fn rebase(&mut self, text: String) -> Result<(), String> {
        let mut fresh = Doc::from_text(self.path.clone(), text)?;
        fresh.disk = self.disk;
        *self = fresh;
        Ok(())
    }
}

/// Writes through a temporary file and a rename; the previous file goes to `backup_dir` first.
pub fn write_atomic(path: &Path, text: &str, backup_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    write_atomic_keep(path, text, backup_dir, 30)
}

/// Like `write_atomic`, keeping `keep` backups of the file.
pub fn write_atomic_keep(path: &Path, text: &str, backup_dir: Option<&Path>, keep: usize) -> Result<Option<PathBuf>, String> {
    let mut backup = None;
    if let (Some(dir), true) = (backup_dir, path.exists()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let stamp = chrono_stamp();
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let b = dir.join(format!("{stem}.{stamp}.vmf"));
        std::fs::copy(path, &b).map_err(|e| format!("backup {}: {e}", b.display()))?;
        prune_backups(dir, &stem, keep.max(1));
        backup = Some(b);
    }
    let tmp = path.with_extension("vmf.wfedit-tmp");
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })?;
    Ok(backup)
}

fn prune_backups(dir: &Path, stem: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with(&format!("{stem}."))).unwrap_or(false))
        .collect();
    v.sort();
    while v.len() > keep {
        let _ = std::fs::remove_file(v.remove(0));
    }
}

/// Local time as YYYYMMDD-HHMMSS without pulling in a date crate.
pub fn chrono_stamp() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            y: u16,
            m: u16,
            dow: u16,
            d: u16,
            h: u16,
            mi: u16,
            s: u16,
            ms: u16,
        }
        unsafe extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        let mut t = SystemTime { y: 0, m: 0, dow: 0, d: 0, h: 0, mi: 0, s: 0, ms: 0 };
        unsafe { GetLocalTime(&mut t) };
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.y, t.m, t.d, t.h, t.mi, t.s)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t}\n}\nentity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"1 2 3\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n}\nentity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n}\ncameras\n{\n\t\"activecamera\" \"-1\"\n}\n";

    #[test]
    fn unchanged_is_identical() {
        let d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        assert_eq!(d.render(), SAMPLE);
        assert!(d.is_point(5));
        assert!(!d.is_point(9));
    }

    #[test]
    fn comment_lines_stay_as_written() {
        let t = SAMPLE.replace("entity\n{\n\t\"id\" \"5\"", "// gallery {visibility} \"edges\n  // second\nentity\n{\n\t\"id\" \"5\"").replace("\t\"origin\" \"1 2 3\"\n", "\t\"origin\" \"1 2 3\"\n\t// a note } inside\n");
        let mut d = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        assert_eq!(d.render(), t);
        assert!(d.is_point(5) && d.is_point(9) == false && d.get(5).is_some());
        let mut e = d.get(5).unwrap().clone();
        e.set("origin", "4 5 6");
        d.put(5, Some(e)).unwrap();
        let out = d.render();
        assert!(out.contains("// gallery {visibility} \"edges\n  // second\nentity\n") && out.contains("\"origin\" \"4 5 6\""));
        assert!(out.ends_with("cameras\n{\n\t\"activecamera\" \"-1\"\n}\n"));
    }

    #[test]
    fn copied_brush_entity_keeps_its_outputs() {
        let t = SAMPLE.replace("\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n", "\"classname\" \"func_door\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n\tconnections\n\t{\n\t\t\"OnOpen\" \"lamp,TurnOn,,0,-1\"\n\t}\n");
        let mut d = Doc::from_text("x.vmf".into(), t).unwrap();
        let own = d.solid_owner(10).unwrap().clone();
        let nid = d.alloc_id();
        let o = d.copy_owner(&own, nid);
        let sid = d.alloc_id();
        d.add_solid(sid, format!("\tsolid\n\t{{\n\t\t\"id\" \"{sid}\"\n\t}}\n"), o).unwrap();
        let out = d.render();
        let at = out.find(&format!("\"id\" \"{nid}\"")).unwrap();
        let ent = &out[at..];
        let ent = &ent[..ent.find("\n}").unwrap()];
        assert!(ent.contains("\"classname\" \"func_door\"") && ent.contains("\"OnOpen\" \"lamp,TurnOn,,0,-1\"") && ent.contains(&format!("\"id\" \"{sid}\"")), "{ent}");
    }

    #[test]
    fn world_keys_splice_and_come_back() {
        let t = SAMPLE.replace("\t\"classname\" \"worldspawn\"\n", "\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"sky_a\"\n");
        let mut d = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        d.set_world_key("skyname", Some("sky_b".into())).unwrap();
        d.set_world_key("detailmaterial", Some("det/x".into())).unwrap();
        assert!(d.is_dirty());
        let out = d.render();
        assert_eq!(out, t.replace("\"skyname\" \"sky_a\"\n", "\"skyname\" \"sky_b\"\n\t\"detailmaterial\" \"det/x\"\n"));
        assert_eq!(Doc::from_text("x.vmf".into(), out).unwrap().world_key("skyname").as_deref(), Some("sky_b"));
        d.set_world_key("skyname", Some("sky_a".into())).unwrap();
        d.set_world_key("detailmaterial", None).unwrap();
        assert!(!d.is_dirty());
        assert_eq!(d.render(), t);
        assert!(d.set_world_key("skyname", Some("a\"b".into())).is_err());
    }

    #[test]
    fn tabbed_ids_are_counted() {
        let t = SAMPLE.replace("\"id\" \"10\"", "\"id\"\t\t\"40\"").replace("\"id\" \"9\"", "\"id\"   \"39\"");
        let mut d = Doc::from_text("x.vmf".into(), t).unwrap();
        assert_eq!(d.solid_owner(40), Some(&SolidOwner::Entity(39)));
        assert_eq!(d.alloc_id(), 41);
    }

    #[test]
    fn quotes_and_line_breaks_are_refused() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let mut e = d.get(5).unwrap().clone();
        e.set("targetname", "a\"b".to_string());
        assert!(d.put(5, Some(e.clone())).is_err());
        e.set("targetname", "a\nb".to_string());
        assert!(d.put(5, Some(e)).is_err());
        assert_eq!(d.render(), SAMPLE);
    }

    #[test]
    fn brushes_spliced() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        assert_eq!(d.solids().count(), 2);
        assert_eq!(d.solid_owner(10), Some(&SolidOwner::Entity(9)));
        let t = d.solid(2).unwrap().replace("\"id\" \"2\"", "\"id\" \"2\"\n\t\t\"x\" \"1\"");
        d.put_solid(2, Some(t)).unwrap();
        let out = d.render();
        assert!(out.contains("\"x\" \"1\""));
        assert_eq!(out.replace("\n\t\t\"x\" \"1\"", ""), SAMPLE);
        let id = d.alloc_id();
        d.add_solid(id, format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t}}\n"), SolidOwner::World).unwrap();
        let out = d.render();
        let w = out.find("world").unwrap();
        let e = out.find("entity").unwrap();
        assert!(out[w..e].contains(&format!("\"id\" \"{id}\"")));
        d.put_solid(10, None).unwrap();
        let out = d.render();
        assert!(!out.contains("func_detail"), "an emptied brush entity goes with its last brush");
        let nid = d.alloc_id();
        let sid = d.alloc_id();
        d.add_solid(sid, format!("\tsolid\n\t{{\n\t\t\"id\" \"{sid}\"\n\t}}\n"), SolidOwner::New { id: nid, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() }).unwrap();
        let out = d.render();
        assert!(out.contains(&format!("\"id\" \"{nid}\"\n\t\"classname\" \"func_detail\"")));
        d.put_solid(2, d.solid_orig(2).map(|s| s.to_string())).unwrap();
        d.put_solid(id, None).unwrap();
        d.put_solid(sid, None).unwrap();
        d.put_solid(10, d.solid_orig(10).map(|s| s.to_string())).unwrap();
        assert_eq!(d.render(), SAMPLE);
        assert!(!d.is_dirty());
    }

    #[test]
    fn brush_back_after_save() {
        let two = SAMPLE.replace("		\"id\" \"10\"
	}
", "		\"id\" \"10\"
	}
	solid
	{
		\"id\" \"11\"
	}
");
        let mut d = Doc::from_text("x.vmf".into(), two.clone()).unwrap();
        let (t2, t11) = (d.solid(2).unwrap().to_string(), d.solid(11).unwrap().to_string());
        d.put_solid(2, None).unwrap();
        d.put_solid(11, None).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        assert!(d.solid_owner(11).is_none() && d.has_slot(9));
        // undo of the delete after the save: both come back where they were
        d.add_solid(11, t11, SolidOwner::Entity(9)).unwrap();
        d.add_solid(2, t2, SolidOwner::World).unwrap();
        let out = d.render();
        let e9 = out.find("\"id\" \"9\"").unwrap();
        let cams = out.find("cameras").unwrap();
        assert!(out[e9..cams].contains("\"id\" \"11\""), "{out}");
        let w = out.find("world").unwrap();
        assert!(out[w..out.find("entity").unwrap()].contains("\"id\" \"2\""));
    }

    #[test]
    fn edited_entity_keeps_its_block() {
        // keys after the connections, spaces, an unknown child: only the touched values change
        let ent = "entity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"logic_compare\"\n\t\"targetname\"  \"a\"\n\tconnections\n\t{\n\t\t\"OnEqualTo\" \"x,y,,0,-1\"\n\t}\n\t\"origin\" \"1 2 3\"\n\t\"spawnflags\" \"1\"\n\tfoo_block\n\t{\n\t\t\"k\" \"v\"\n\t}\n\teditor\n\t{\n\t\t\"color\" \"1 2 3\"\n\t}\n}\n";
        let t = SAMPLE.replace("entity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"1 2 3\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n}\n", ent);
        let mut d = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        let mut e = d.get(5).unwrap().clone();
        e.set("origin", "4 5 6");
        e.remove("spawnflags");
        e.set("angles", "0 90 0");
        d.put(5, Some(e)).unwrap();
        let want = t.replace("\"origin\" \"1 2 3\"\n\t\"spawnflags\" \"1\"\n", "\"origin\" \"4 5 6\"\n").replace("\t\"targetname\"  \"a\"\n", "\t\"targetname\"  \"a\"\n\t\"angles\" \"0 90 0\"\n");
        assert_eq!(d.render(), want);
        let back = Doc::from_text("x.vmf".into(), want).unwrap();
        assert_eq!(back.get(5).unwrap().get("origin"), Some("4 5 6"));
    }

    #[test]
    fn edit_add_remove() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let mut e = d.get(5).unwrap().clone();
        e.set("origin", "4 5 6");
        d.put(5, Some(e.clone())).unwrap();
        let out = d.render();
        assert!(out.contains("\"origin\" \"4 5 6\""));
        assert!(out.contains("\"OnUser1\" \"a,b,,0,-1\""));
        let id = d.alloc_id();
        assert_eq!(id, 11);
        d.put(id, Some(e)).unwrap();
        let out = d.render();
        let cams = out.find("cameras").unwrap();
        assert!(out[..cams].contains("\"id\" \"11\""));
        d.put(5, None).unwrap();
        assert!(!d.render().contains("\"id\" \"5\""));
        assert!(d.put(9, None).is_err());
    }
}
