//! The VMF as text. Every top-level block keeps its exact bytes; only point entities that were changed,
//! removed or added are written anew, and brushes are spliced in and out of their blocks, so an unedited
//! file saves byte for byte and an edited one differs only in the touched blocks.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

#[path = "ground_net.rs"]
pub mod ground;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Ent {
    /// Keyvalues in file order, `id` included.
    pub kv: Vec<(String, String)>,
    /// Child blocks (connections, editor, solids) exactly as they were written, with their indentation.
    pub subs: String,
}

impl Ent {
    pub fn get(&self, k: &str) -> Option<&str> {
        // the engine keeps the last of keys written twice
        self.kv.iter().rev().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        // every copy of a key written twice, so none is left saying otherwise
        let mut hit = false;
        for slot in self.kv.iter_mut().filter(|(a, _)| a.eq_ignore_ascii_case(k)) {
            slot.1 = v.clone();
            hit = true;
        }
        if !hit {
            self.kv.push((k.to_string(), v));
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

    /// The `connections` block as written, empty when there is none.
    pub fn conn(&self) -> String {
        connections_block(&self.subs)
    }

    /// Replaces the `connections` block; an empty one removes it. A new block goes before the other children.
    pub fn set_conn(&mut self, conn: &str) {
        let old = connections_block(&self.subs);
        self.subs = if old.is_empty() { format!("{conn}{}", self.subs) } else { self.subs.replacen(&old, conn, 1) };
    }
}

/// An entity's own part: keyvalues (with `id` for one of the file) and its connections block as written.
#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Head {
    pub kv: Vec<(String, String)>,
    pub conn: String,
}

impl Head {
    pub fn get(&self, k: &str) -> Option<&str> {
        // the engine keeps the last of keys written twice
        self.kv.iter().rev().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, k: &str, v: impl Into<String>) {
        let v = v.into();
        // every copy of a key written twice, so none is left saying otherwise
        let mut hit = false;
        for slot in self.kv.iter_mut().filter(|(a, _)| a.eq_ignore_ascii_case(k)) {
            slot.1 = v.clone();
            hit = true;
        }
        if !hit {
            self.kv.push((k.to_string(), v));
        }
    }

    pub fn remove(&mut self, k: &str) {
        self.kv.retain(|(a, _)| !a.eq_ignore_ascii_case(k));
    }

    pub fn class(&self) -> &str {
        self.get("classname").unwrap_or("")
    }
}

/// Child text without its connections block.
/// An entity's child text without its brushes: connections, `editor` and any other child, in file order.
fn without_solids(subs: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    let mut skip = false;
    let mut lines = subs.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let t = line.trim();
        if depth == 0 && t == "solid" && lines.peek().is_some_and(|n| n.trim() == "{") {
            skip = true;
        }
        if !skip {
            out.push_str(line);
        }
        depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
        if skip && depth == 0 && t.ends_with('}') {
            skip = false;
        }
    }
    out
}

fn without_conn(subs: &str) -> String {
    let c = connections_block(subs);
    if c.is_empty() { subs.to_string() } else { subs.replacen(&c, "", 1) }
}

/// How many `connections` children an entity's child text has; the editor changes outputs only of one.
fn conn_blocks(subs: &str) -> usize {
    let mut depth = 0i32;
    let mut n = 0;
    for line in subs.lines() {
        let t = line.trim();
        if depth == 0 && t == "connections" {
            n += 1;
        }
        depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
    }
    n
}

fn bad_text(kv: &[(String, String)]) -> Option<String> {
    kv.iter().find(|(k, v)| [k, v].iter().any(|s| s.contains(['"', '\n', '\r']))).map(|(k, _)| format!("«{k}»: кавычки и переносы строк в ключах и значениях VMF не допускаются"))
}

struct Slot {
    orig: Option<Ent>,
    cur: Option<Ent>,
    /// A brush entity of the file keeps its brushes in `solids`: only its keyvalues and outputs change here,
    /// and it goes away only with its last brush.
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
/// Every `"id"` in a block's text: a brush's own and its sides'.
pub fn text_ids(text: &str) -> Vec<u64> {
    text.lines().filter_map(line_id).collect()
}

/// A `"key" "value"` line: indent, key, value, the rest. Any spaces or tabs may stand between key and value.
pub fn kv_parts(line: &str) -> Option<(&str, &str, &str, &str)> {
    let ind_end = line.len() - line.trim_start().len();
    let rest = line[ind_end..].strip_prefix('"')?;
    let k_end = rest.find('"')?;
    let gap = &rest[k_end + 1..];
    let after = gap.trim_start_matches([' ', '\t']);
    if after.len() == gap.len() {
        return None;
    }
    let after = after.strip_prefix('"')?;
    let v_end = after.find('"')?;
    Some((&line[..ind_end], &rest[..k_end], &after[..v_end], &after[v_end + 1..]))
}

/// The groups file kept beside a map: `.<stem>.wfgroups.json`.
pub fn groups_file(doc_path: &Path) -> PathBuf {
    let stem = doc_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    doc_path.with_file_name(format!(".{stem}.wfgroups.json"))
}

/// Copies the file as it is now into `dir` as <stem>.<stamp>.vmf and keeps the newest `keep` copies.
pub fn backup_file(path: &Path, dir: &Path, keep: usize) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut b = dir.join(format!("{stem}.{}.vmf", chrono_stamp()));
    let mut k = 1;
    while b.exists() {
        k += 1;
        b = dir.join(format!("{stem}.{}-{k}.vmf", chrono_stamp()));
    }
    std::fs::copy(path, &b).map_err(|e| format!("backup {}: {e}", b.display()))?;
    prune_by_time(dir, &stem, keep.max(1));
    Ok(Some(b))
}

fn prune_by_time(dir: &Path, stem: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let prefix = format!("{stem}.");
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with(&prefix)).unwrap_or(false) && p.extension().is_some_and(|e| e == "vmf"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH), p))
        .collect();
    v.sort();
    while v.len() > keep {
        let _ = std::fs::remove_file(v.remove(0).1);
    }
}

fn line_id(line: &str) -> Option<u64> {
    match kv_parts(line) {
        Some((_, "id", v, _)) => v.trim().parse().ok(),
        _ => None,
    }
}

/// The `connections { … }` child block of an entity's child text, as written.
/// Where the first top-level block of one of `names` starts.
fn top_block_at(text: &str, names: &[&str]) -> Option<usize> {
    let mut at = 0;
    let mut depth = 0i32;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if depth == 0 && names.iter().any(|n| t.eq_ignore_ascii_case(n)) {
            return Some(at);
        }
        depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
        at += line.len();
    }
    None
}

fn connections_block(subs: &str) -> String {
    if !subs.contains("connections") {
        return String::new();
    }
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
static HEADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_heads() -> u64 {
    HEADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Between the file's cordon blocks in [`Doc::cordons_text`]: a character no VMF holds, read as a space.
pub const CORDON_SEP: &str = "\u{0}";

/// Dry-run id allocator copied from a [`Doc`]. Lets planners allocate ids without mutating the live
/// document when a plan may be refused or cancelled; with `strict_lease`, refuses to allocate outside
/// leased ranges or at/above [`crate::collab::proto::ID_LIMIT`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdPreview {
    next_id: u64,
    lease: Option<(u64, u64)>,
    lease_next: Option<(u64, u64)>,
    strict_lease: bool,
}

impl IdPreview {
    pub fn next_id(&mut self) -> Option<u64> {
        let limit = crate::collab::proto::ID_LIMIT;
        if self.strict_lease {
            if let Some((n, end)) = self.lease {
                let end_lim = end.min(limit);
                if n < end_lim {
                    let id = n;
                    let next_n = n + 1;
                    self.lease = if next_n < end {
                        Some((next_n, end))
                    } else {
                        self.lease_next.take().or(Some((next_n, end)))
                    };
                    self.next_id = self.next_id.max(id + 1);
                    return Some(id);
                }
            }
            if let Some((n, end)) = self.lease_next.take() {
                let end_lim = end.min(limit);
                if n < end_lim {
                    let id = n;
                    self.lease = Some((n + 1, end));
                    self.next_id = self.next_id.max(id + 1);
                    return Some(id);
                }
                self.lease = Some((n, end));
            }
            return None;
        }
        let id = match (self.lease, self.lease_next) {
            (Some((n, end)), _) if n < end => n,
            (_, Some((n, _))) => n,
            (Some((n, _)), None) => self.next_id.max(n),
            (None, _) => self.next_id,
        };
        if id >= limit {
            return None;
        }
        self.next_id = self.next_id.max(id + 1);
        if let Some((n, end)) = self.lease.as_mut() {
            if id >= *n && id < *end {
                *n = id + 1;
            }
        }
        if let Some((a, end)) = self.lease_next {
            if id >= a && id < end {
                self.lease = Some((id + 1, end));
                self.lease_next = None;
            }
        }
        if self.lease.is_some_and(|(n, end)| n >= end) {
            if let Some(next) = self.lease_next.take() {
                self.lease = Some(next);
            }
        }
        Some(id)
    }
}

/// Shared by selection, handles and the property card. Duplicate names must remain distinguishable.
#[derive(Default)]
pub struct LinkLookup {
    pub named: BTreeMap<String, Vec<u64>>,
    pub children: BTreeMap<String, Vec<u64>>,
    pub brushes: BTreeMap<u64, Vec<u64>>,
    pub repairs: BTreeMap<String, u64>,
    pub door_refs: BTreeMap<String, Vec<u64>>,
    pub senders: Vec<u64>,
}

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
    /// Changes whenever an entity's keyvalues, outputs or brushes change, never for world brushes alone, and
    /// differs between documents: sculpting the ground and painting must not rebuild what reads entities.
    heads_rev: u64,
    /// Children other than brushes and connections of brush entities written anew, by entity id.
    extras: BTreeMap<u64, String>,
    /// The same for brushes, of the world and of entities.
    solids_rev: u64,
    /// The same for what names and links read: an entity coming or going, its keyvalues other than its place
    /// and turn, its outputs. Dragging a thing about leaves it alone.
    links_rev: u64,
    links: std::sync::OnceLock<LinkLookup>,
    /// Which opening of a map this is: a save rebases the Doc (new epoch) but keeps it.
    pub opened: u64,
    /// Size and time of `path` on disk when it was read or last written here; None when not known.
    pub disk: Option<Stamp>,
    /// In shared editing new ids come from a range the server gave this editor, so two editors never
    /// make the same id: next free one and the end of the range.
    lease: Option<(u64, u64)>,
    /// A range already given for when this one runs out.
    lease_next: Option<(u64, u64)>,
    /// In shared editing: the state each touched thing had before its first change since the last take,
    /// so the changes go out as (before, after) whatever path made them.
    net: Option<BTreeMap<NetKey, NetState>>,
    /// Texts kept beside the map rather than in it (the groups file), by name; shared like the map.
    asides: BTreeMap<String, String>,
    /// The `cordons` block and old top-level `cordon` blocks as read.
    cordon_ranges: Vec<Range<usize>>,
    /// The cordons as edited here, the whole block; None while untouched, so the file's own text is kept.
    cordon_set: Option<Option<String>>,
    cordon_rev: u64,
}

/// One thing of the document as shared editing names it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
#[serde(tag = "k", content = "v", rename_all = "snake_case")]
pub enum NetKey {
    /// A point entity, or a brush entity of the file (its keyvalues and outputs).
    Ent(u64),
    Solid(u64),
    /// A keyvalue of the world block, by its lower-case name.
    World(String),
    /// Keyvalues and outputs of a brush entity made in the editor.
    Head(u64),
    /// A text kept beside the map (see `Doc::aside`).
    Aside(String),
    /// The build areas: the whole `cordons` block, edited in place in the file's text.
    Cordons,
    /// Displacement numbers and side materials of a brush, only those a change touched (see `ground`).
    Ground(u64),
}

impl NetKey {
    /// The thing a person can hold: entities and brushes by id; world keys are nobody's.
    pub fn held_id(&self) -> Option<u64> {
        match self {
            NetKey::Ent(id) | NetKey::Solid(id) | NetKey::Head(id) | NetKey::Ground(id) => Some(*id),
            NetKey::World(_) | NetKey::Aside(_) | NetKey::Cordons => None,
        }
    }

    /// The key whose state stands for this one as a whole: a ground change is part of its brush.
    pub fn whole(&self) -> NetKey {
        match self {
            NetKey::Ground(id) => NetKey::Solid(*id),
            k => k.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "k", content = "v", rename_all = "snake_case")]
pub enum NetState {
    Ent(Option<Ent>),
    /// Text (none: no such brush) and the owner a new one is made with.
    Solid(Option<String>, SolidOwner),
    World(Option<String>),
    Head(Option<Head>),
    Aside(Option<String>),
    Cordons(Option<String>),
    /// Some numbers of a brush (none: the key has no state of its own, its brush has).
    Ground(Option<ground::Cells>),
}

impl NetState {
    /// Same state for the purpose of checking a change: a brush's owner counts only for one being made.
    pub fn same(&self, o: &NetState) -> bool {
        match (self, o) {
            (NetState::Solid(a, _), NetState::Solid(b, _)) => a == b,
            _ => self == o,
        }
    }

    pub fn exists(&self) -> bool {
        match self {
            NetState::Ent(e) => e.is_some(),
            NetState::Solid(t, _) => t.is_some(),
            NetState::World(v) => v.is_some(),
            NetState::Head(h) => h.is_some(),
            NetState::Aside(t) => t.is_some(),
            NetState::Cordons(t) => t.is_some(),
            NetState::Ground(c) => c.is_some(),
        }
    }

    /// Whether the state fits the key it is sent for.
    pub fn fits(&self, key: &NetKey) -> bool {
        matches!(
            (key, self),
            (NetKey::Ent(_), NetState::Ent(_)) | (NetKey::Solid(_), NetState::Solid(..)) | (NetKey::World(_), NetState::World(_)) | (NetKey::Head(_), NetState::Head(_)) | (NetKey::Aside(_), NetState::Aside(_))
                | (NetKey::Cordons, NetState::Cordons(_)) | (NetKey::Ground(_), NetState::Ground(Some(_)))
        )
    }
}

/// Shared-editing state preserved across parking and reloading an Online map tab.
#[derive(Clone, Debug, Default)]
pub struct NetDocState {
    pub lease: Option<(u64, u64)>,
    pub lease_next: Option<(u64, u64)>,
    pub next_id: u64,
    pub asides: BTreeMap<String, String>,
    pub extras: BTreeMap<u64, String>,
    pub net: Option<BTreeMap<NetKey, NetState>>,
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
                "{} изменили снаружи (Hammer или другой редактор) после того, как он открыт здесь. Сохранение отменено, чтобы не стереть те правки: откройте файл заново или сохраните копию в новый файл",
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
    const BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i..].starts_with(BOM)) {
            i += if b[i..].starts_with(BOM) { 3 } else { 1 };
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
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'{' && !b[i..].starts_with(b"//") {
            i += 1;
        }
        let name = text[start..i].to_string();
        // between the name and its brace: spaces, line ends and `//` comments
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if !b[i..].starts_with(b"//") {
                break;
            }
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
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
            return Err("в карте id = 18446744073709551615, новым вещам не останется номеров".into());
        }
        let mut solids = BTreeMap::new();
        let mut world_close = None;
        let mut world_head = None;
        let mut cordon_ranges = Vec::new();
        for (name, r) in blocks {
            if name.eq_ignore_ascii_case("cordons") || name.eq_ignore_ascii_case("cordon") {
                cordon_ranges.push(r.clone());
            }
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
        let epoch = EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(Doc {
            path,
            text,
            segs,
            slots,
            order,
            next_id: max_id + 1,
            nl,
            solids,
            world_close,
            world_head,
            world_set: BTreeMap::new(),
            ch_ents: BTreeSet::new(),
            ch_solids: BTreeSet::new(),
            disk: None,
            epoch,
            opened: epoch,
            heads_rev: next_heads(),
            extras: BTreeMap::new(),
            solids_rev: next_heads(),
            links_rev: next_heads(),
            links: Default::default(),
            lease: None,
            lease_next: None,
            asides: BTreeMap::new(),
            net: None,
            cordon_ranges,
            cordon_set: None,
            cordon_rev: 0,
        })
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
            return Err("в карте нет блока world".into());
        }
        if [key, value.as_deref().unwrap_or("")].iter().any(|s| s.contains(['"', '\n', '\r'])) {
            return Err(format!("«{key}»: кавычки и переносы строк в ключах и значениях VMF не допускаются"));
        }
        self.net_note(NetKey::World(key.to_ascii_lowercase()));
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

    /// World keyvalues that differ from the file: key and the editor's value.
    pub fn world_changes(&self) -> Vec<(String, String)> {
        self.world_set.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    pub fn world_key_file(&self, key: &str) -> Option<String> {
        if let Some(r) = self.world_value_range(key) {
            return Some(self.text[r].to_string());
        }
        let start = if self.text.starts_with("world") { 0 } else { self.text.find("\nworld")? };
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
        let id = self.peek_id();
        self.reserve_to(id);
        id
    }

    /// The id `alloc_id` would give next, for work planned on a shared borrow; [`Self::reserve_to`] then
    /// takes the ids it used.
    pub fn peek_id(&self) -> u64 {
        match (self.lease, self.lease_next) {
            (Some((n, end)), _) if n < end => n,
            (_, Some((n, _))) => n,
            // out of range with none to follow: ids past the range may be another editor's, so shared
            // editing asks for the next range long before this
            (Some((n, _)), None) => self.next_id.max(n),
            (None, _) => self.next_id,
        }
    }

    pub fn reserve_to(&mut self, last: u64) {
        self.next_id = self.next_id.max(last + 1);
        self.lease_take(last);
    }

    /// Notes that `id` is used: within this editor's range the next free id moves past it.
    fn lease_take(&mut self, id: u64) {
        if let Some((n, end)) = self.lease.as_mut() {
            if id >= *n && id < *end {
                *n = id + 1;
            }
        }
        if let Some((a, end)) = self.lease_next {
            if id >= a && id < end {
                self.lease = Some((id + 1, end));
                self.lease_next = None;
            }
        }
        if self.lease.is_some_and(|(n, end)| n >= end) {
            if let Some(next) = self.lease_next.take() {
                self.lease = Some(next);
            }
        }
    }

    /// Shared editing: new ids come from `[start, end)` from now on; a range given while one is in use
    /// waits until that one runs out.
    pub fn give_lease(&mut self, start: u64, end: u64) {
        match self.lease {
            Some((n, e)) if n < e => self.lease_next = Some((start, end)),
            _ => self.lease = Some((start, end)),
        }
    }

    /// Ids left in the ranges given; none outside shared editing.
    pub fn lease_left(&self) -> Option<u64> {
        let a = self.lease.map(|(n, e)| e.saturating_sub(n))?;
        Some(a + self.lease_next.map(|(n, e)| e.saturating_sub(n)).unwrap_or(0))
    }

    /// Remaining leased ids below [`crate::collab::proto::ID_LIMIT`] across `lease` and `lease_next`.
    /// Returns 0 when no lease is active or both ranges are exhausted.
    pub fn lease_capacity(&self) -> u64 {
        let limit = crate::collab::proto::ID_LIMIT;
        let cap = |r: (u64, u64)| r.1.min(limit).saturating_sub(r.0);
        self.lease.map(cap).unwrap_or(0) + self.lease_next.map(cap).unwrap_or(0)
    }

    /// Dry-run id allocator over this document's current leases and id floor.
    /// Does not mutate `self` until [`Self::commit_id_preview`] is called.
    pub fn id_preview(&self, strict_lease: bool) -> IdPreview {
        IdPreview { next_id: self.next_id, lease: self.lease, lease_next: self.lease_next, strict_lease }
    }

    /// Commits ids consumed by an [`IdPreview`] into this document.
    pub fn commit_id_preview(&mut self, p: IdPreview) {
        self.next_id = self.next_id.max(p.next_id);
        self.lease = p.lease;
        self.lease_next = p.lease_next;
    }

    pub fn has_lease_next(&self) -> bool {
        self.lease_next.is_some()
    }

    /// Above every id in the map or made since: where the server starts giving ranges.
    pub fn id_floor(&self) -> u64 {
        self.next_id
    }

    /// Shared-editing state kept alongside the document when its tab is parked and reloaded later.
    pub fn save_net_doc_state(&self) -> NetDocState {
        NetDocState {
            lease: self.lease,
            lease_next: self.lease_next,
            next_id: self.next_id,
            asides: self.asides.clone(),
            extras: self.extras.clone(),
            net: self.net.clone(),
        }
    }

    /// Restores shared-editing state onto a freshly reloaded document of the same parked session.
    pub fn restore_net_doc_state(&mut self, s: NetDocState) {
        self.lease = s.lease;
        self.lease_next = s.lease_next;
        self.next_id = self.next_id.max(s.next_id);
        self.asides = s.asides;
        self.extras = s.extras;
        self.net = Some(s.net.unwrap_or_default());
    }

    /// Starts or stops keeping before-states for shared editing.
    pub fn track_net(&mut self, on: bool) {
        self.net = if on { Some(self.net.take().unwrap_or_default()) } else { None };
    }

    /// Whether this document is currently tracking before-states for shared editing.
    pub fn is_net_tracked(&self) -> bool {
        self.net.is_some()
    }

    /// Whether `key` changed here since the last take.
    pub fn net_touched(&self, key: &NetKey) -> bool {
        self.net.as_ref().is_some_and(|m| m.contains_key(key))
    }

    /// The noted before-state of `key` since the last take, if it was touched locally.
    pub fn net_before_of(&self, key: &NetKey) -> Option<&NetState> {
        self.net.as_ref().and_then(|m| m.get(key))
    }

    /// Drops tracked before-states whose current value matches what was noted.
    pub fn prune_unchanged_net(&mut self) {
        let Some(mut m) = self.net.take() else { return };
        m.retain(|k, before| !before.same(&self.net_state(k)));
        self.net = Some(m);
    }

    pub(crate) fn net_before(&self) -> impl Iterator<Item = (&NetKey, &NetState)> {
        self.net.iter().flatten()
    }

    /// What changed since the last take: key, before, after; things changed and changed back are left out.
    pub fn take_net(&mut self) -> Vec<(NetKey, NetState, NetState)> {
        let Some(m) = self.net.as_mut() else { return Vec::new() };
        let m = std::mem::take(m);
        m.into_iter()
            .filter_map(|(k, before)| {
                let after = self.net_state(&k);
                (!before.same(&after)).then_some((k, before, after))
            })
            .collect()
    }

    fn net_note(&mut self, key: NetKey) {
        if self.net.as_ref().is_some_and(|m| !m.contains_key(&key)) {
            let st = self.net_state(&key);
            if let Some(m) = self.net.as_mut() {
                m.insert(key, st);
            }
        }
    }

    /// The state of one thing as shared editing sends it.
    pub fn net_state(&self, key: &NetKey) -> NetState {
        match key {
            NetKey::Ent(id) => NetState::Ent(self.get(*id).cloned()),
            NetKey::Solid(id) => NetState::Solid(self.solid(*id).map(str::to_string), self.solid_owner(*id).cloned().unwrap_or(SolidOwner::World)),
            NetKey::World(k) => NetState::World(self.world_key(k)),
            NetKey::Head(id) => NetState::Head(if self.get(*id).is_some() { None } else { self.head(*id) }),
            NetKey::Aside(k) => NetState::Aside(self.asides.get(k).cloned()),
            NetKey::Cordons => NetState::Cordons(self.cordons_text()),
            NetKey::Ground(_) => NetState::Ground(None),
        }
    }

    /// Puts one thing into `state` without noting it as a change of this editor. Returns the brushes whose
    /// drawing it touched (a brush itself, or the brushes of a brush entity whose keys changed).
    pub fn apply_net(&mut self, key: &NetKey, state: &NetState) -> Result<Vec<u64>, String> {
        let mut saved = self.net.take();
        let r = self.apply_net_inner(key, state);
        // others' ground numbers go into the noted state of the brush too, or this editor's next change of it
        // would carry them as its own
        if let (Ok(_), NetKey::Ground(id), NetState::Ground(Some(c)), Some(m)) = (&r, key, state, saved.as_mut()) {
            if let Some(NetState::Solid(Some(t), _)) = m.get_mut(&NetKey::Solid(*id)) {
                if let Ok(n) = ground::apply(t, c) {
                    *t = n;
                }
            }
        }
        self.net = saved;
        r
    }

    /// A refused creation has no claim on its id. The server may use it for another kind of object.
    pub fn discard_refused_slot(&mut self, key: &NetKey) {
        match key {
            NetKey::Ent(id) if self.slots.get(id).is_some_and(|s| s.orig.is_none() && s.cur.is_none()) => {
                self.slots.remove(id);
                self.order.retain(|i| i != id);
            }
            NetKey::Solid(id) if self.solids.get(id).is_some_and(|s| s.orig.is_none() && s.cur.is_none()) => {
                self.solids.remove(id);
            }
            _ => {}
        }
    }

    /// [`Self::apply_net`] noted as a change of this editor, as if it were made here.
    pub fn apply_noted(&mut self, key: &NetKey, state: &NetState) -> Result<Vec<u64>, String> {
        self.apply_net_inner(key, state)
    }

    /// How many things changed here since the last take.
    pub fn net_touched_any(&self) -> usize {
        self.net.as_ref().map_or(0, |m| m.len())
    }

    /// Whether `id` is a brush entity backed by an `entity` block in `self.text`.
    fn has_file_brush_entity(&self, id: u64) -> bool {
        self.slots
            .get(&id)
            .is_some_and(|s| !s.point && s.cur.is_some() && s.orig.as_ref().is_some_and(Ent::has_solids))
            && self.segs.iter().any(|s| matches!(s, Seg::Entity { id: e, .. } if *e == id))
    }

    /// Authoritative `SolidOwner::New` metadata for brush entity `id` already known in this `Doc`,
    /// preferring a live brush over a retained deleted sibling (needed when an atomic packet deletes
    /// the last old brush before adding its replacement).
    fn known_new_owner(&self, id: u64) -> Option<SolidOwner> {
        let mut retained = None;
        for s in self.solids.values() {
            if let SolidOwner::New { id: e, .. } = &s.owner {
                if *e == id {
                    if s.cur.is_some() {
                        return Some(s.owner.clone());
                    }
                    if retained.is_none() {
                        retained = Some(s.owner.clone());
                    }
                }
            }
        }
        retained
    }

    /// Maps an incoming new brush's owner to this document's local representation of the same
    /// existing brush entity, so a peer synced from a snapshot (`Entity(E)`) and one that created `E`
    /// (`New { id: E, .. }`) both render the brush under a single entity block.
    fn normalize_net_solid_owner(&self, owner: &SolidOwner) -> SolidOwner {
        match owner {
            SolidOwner::World => SolidOwner::World,
            SolidOwner::Entity(e) if !self.has_file_brush_entity(*e) => {
                self.known_new_owner(*e).unwrap_or_else(|| owner.clone())
            }
            SolidOwner::New { id, .. } if self.has_file_brush_entity(*id) => SolidOwner::Entity(*id),
            _ => owner.clone(),
        }
    }

    fn apply_net_inner(&mut self, key: &NetKey, state: &NetState) -> Result<Vec<u64>, String> {
        match (key, state) {
            (NetKey::Ent(id), NetState::Ent(e)) => {
                if self.get(*id).is_some() && e.is_none() && !self.is_point(*id) {
                    return Err(format!("{id}: a brush entity goes away with its brushes"));
                }
                if e.is_some() && self.solids.contains_key(id) {
                    return Err(format!("id {id} is a brush"));
                }
                self.put(*id, e.clone())?;
                Ok(self.solids.iter().filter(|(_, s)| s.owner == SolidOwner::Entity(*id)).map(|(k, _)| *k).collect())
            }
            (NetKey::Solid(id), NetState::Solid(t, owner)) => {
                if let Some(t) = t {
                    if solid_id(t) != Some(*id) {
                        return Err(format!("brush {id}: its text carries another id"));
                    }
                }
                if self.solids.contains_key(id) {
                    self.put_solid(*id, t.clone())?;
                } else if let Some(t) = t {
                    let owner = self.normalize_net_solid_owner(owner);
                    self.add_solid(*id, t.clone(), owner)?;
                }
                Ok(vec![*id])
            }
            (NetKey::World(k), NetState::World(v)) => self.set_world_key(k, v.clone()).map(|_| Vec::new()),
            (NetKey::Head(id), NetState::Head(Some(h))) => self.set_head(*id, h),
            (NetKey::Head(_), NetState::Head(None)) => Ok(Vec::new()),
            (NetKey::Aside(k), NetState::Aside(t)) => {
                self.set_aside(k, t.clone());
                Ok(Vec::new())
            }
            (NetKey::Cordons, NetState::Cordons(t)) => {
                if self.cordons_text() != *t {
                    self.set_cordons(t.clone());
                }
                Ok(Vec::new())
            }
            (NetKey::Ground(id), NetState::Ground(Some(c))) => {
                let text = self.solid(*id).ok_or_else(|| format!("brush {id}: not in the map"))?;
                let t = ground::apply(text, c)?;
                if t != text {
                    self.put_solid(*id, Some(t))?;
                }
                Ok(vec![*id])
            }
            (NetKey::Ground(_), NetState::Ground(None)) => Ok(Vec::new()),
            _ => Err(format!("{key:?}: a state of another kind")),
        }
    }

    /// A fingerprint of what the map holds, the same for two documents with the same things in them however
    /// each came to be (read from a file, or made by changes): entities by id with their keyvalues and child
    /// blocks, brushes by id with their text and entity, world keyvalues. It walks the whole map: for checks
    /// and saves, not for every frame.
    pub fn digest(&self) -> String {
        let mut h = crate::collab::sha::Sha256::new();
        let field = |h: &mut crate::collab::sha::Sha256, s: &str| {
            h.update(s.replace("\r\n", "\n").as_bytes());
            h.update(b"\0");
        };
        // a brush entity made here and the same one read back from the file are kept differently: both are
        // counted by their keyvalues and outputs, their brushes with the brushes
        let mut brush_ents: BTreeSet<u64> = BTreeSet::new();
        for (id, s) in &self.slots {
            let Some(e) = &s.cur else { continue };
            if !s.point {
                if !self.emptied(*id) {
                    brush_ents.insert(*id);
                }
                continue;
            }
            field(&mut h, &format!("E{id}"));
            for (k, v) in &e.kv {
                field(&mut h, k);
                field(&mut h, v);
            }
            field(&mut h, &e.subs);
        }
        let mut news: BTreeSet<u64> = BTreeSet::new();
        for (id, s) in &self.solids {
            let Some(t) = &s.cur else { continue };
            field(&mut h, &format!("S{id}:{}", s.owner.entity().unwrap_or(0)));
            field(&mut h, t);
            if let SolidOwner::New { id: e, .. } = &s.owner {
                news.insert(*e);
            }
        }
        brush_ents.extend(news);
        for id in brush_ents {
            let Some(hd) = self.head(id) else { continue };
            field(&mut h, &format!("B{id}"));
            for (k, v) in hd.kv.iter().filter(|(k, _)| k != "id") {
                field(&mut h, k);
                field(&mut h, v);
            }
            let conn: Vec<&str> = hd.conn.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
            field(&mut h, &conn.join("
"));
        }
        let mut keys: BTreeMap<String, String> = BTreeMap::new();
        if let Some(r) = self.world_head.clone() {
            for (k, _) in self.text[r].lines().filter_map(kv_line) {
                if let Some(v) = self.world_key(&k) {
                    keys.insert(k.to_ascii_lowercase(), v);
                }
            }
        }
        for (k, v) in &self.world_set {
            keys.insert(k.to_ascii_lowercase(), v.clone());
        }
        for (k, v) in keys {
            field(&mut h, &format!("W{k}"));
            field(&mut h, &v);
        }
        h.hex()
    }

    /// A text kept beside the map, such as the groups file.
    pub fn aside(&self, name: &str) -> Option<&str> {
        self.asides.get(name).map(String::as_str)
    }

    /// Sets a text kept beside the map. It is not part of the map's file and does not make it unsaved.
    pub fn set_aside(&mut self, name: &str, text: Option<String>) {
        if self.asides.get(name) == text.as_ref() {
            return;
        }
        self.net_note(NetKey::Aside(name.to_string()));
        match text {
            Some(t) => self.asides.insert(name.to_string(), t),
            None => self.asides.remove(name),
        };
    }

    /// Sets the state of a point entity: `None` removes it, an unknown id adds it.
    pub fn put(&mut self, id: u64, ent: Option<Ent>) -> Result<(), String> {
        self.net_note(NetKey::Ent(id));
        let before = self.link_sig(id);
        let r = self.put_inner(id, ent);
        self.heads_rev = next_heads();
        if self.link_sig(id) != before {
            self.links_rev = next_heads();
            self.links.take();
        }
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
        if let Some(why) = ent.as_ref().and_then(|e| bad_text(&e.kv)) {
            return Err(why);
        }
        match self.slots.get_mut(&id) {
            Some(s) if !s.point => {
                let (Some(mut e), Some(have)) = (ent, s.cur.as_ref()) else {
                    return Err(format!("entity {id} is a brush entity: it goes away with its last brush"));
                };
                if without_conn(&e.subs) != without_conn(&have.subs) {
                    return Err(format!("entity {id} is a brush entity: only its keyvalues and outputs change"));
                }
                e.set("id", id.to_string());
                s.cur = Some(e);
                Ok(())
            }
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
                self.lease_take(id);
                Ok(())
            }
        }
    }

    /// Keyvalues and outputs of any entity: a point entity, a brush entity of the file, or one made in the
    /// editor for new brushes.
    pub fn head(&self, id: u64) -> Option<Head> {
        if let Some(e) = self.get(id) {
            return Some(Head { kv: e.kv.clone(), conn: e.conn() });
        }
        self.solids.values().find_map(|s| match (&s.owner, &s.cur) {
            (SolidOwner::New { id: e, kv, conn }, Some(_)) if *e == id => {
                let mut all = vec![("id".to_string(), id.to_string())];
                all.extend(kv.iter().filter(|(k, _)| k != "id").cloned());
                Some(Head { kv: all, conn: conn.clone() })
            }
            _ => None,
        })
    }

    /// What undo needs to write a brush entity again once a save dropped it: its head, and its children
    /// other than brushes and connections (`editor`, comments, anything else) as written.
    pub fn shell(&self, id: u64) -> Option<(Head, String)> {
        let h = self.head(id)?;
        let rest = match self.get(id) {
            Some(e) => without_conn(&without_solids(&e.subs)),
            None => self.extras.get(&id).cloned().unwrap_or_default(),
        };
        Some((h, rest))
    }

    /// Children a new brush entity is written with after its brushes and connections; see [`Doc::shell`].
    /// What `set_extra` holds for `id`.
    pub fn extra(&self, id: u64) -> Option<&str> {
        self.extras.get(&id).map(String::as_str)
    }

    pub fn set_extra(&mut self, id: u64, rest: String) {
        if rest.trim().is_empty() {
            self.extras.remove(&id);
        } else {
            self.extras.insert(id, rest);
        }
    }

    /// Sets an entity's keyvalues and outputs; its brushes stay as they are. Returns the brushes of a brush
    /// entity, whose drawing may depend on its class.
    pub fn set_head(&mut self, id: u64, h: &Head) -> Result<Vec<u64>, String> {
        if let Some(why) = bad_text(&h.kv) {
            return Err(why);
        }
        if !h.conn.is_empty() && (!h.conn.trim_start().starts_with("connections") || conn_blocks(&h.conn) != 1) {
            return Err("outputs: one connections block expected".into());
        }
        if let Some(cur) = self.get(id).cloned() {
            if conn_blocks(&cur.subs) > 1 {
                return Err(format!("entity {id} has more than one connections block; its outputs are kept as written"));
            }
            let mut e = cur;
            e.kv = h.kv.clone();
            e.set_conn(&h.conn);
            // outputs taken away and put back come back where the file had them, so the entity is clean again
            if let Some(o) = self.slots.get(&id).and_then(|s| s.orig.as_ref()) {
                if o.conn() == h.conn && without_conn(&o.subs) == without_conn(&e.subs) {
                    e.subs = o.subs.clone();
                }
            }
            self.put(id, Some(e))?;
            return Ok(self.solids.iter().filter(|(_, s)| s.owner == SolidOwner::Entity(id)).map(|(k, _)| *k).collect());
        }
        let kv: Vec<(String, String)> = h.kv.iter().filter(|(k, _)| k != "id").cloned().collect();
        self.net_note(NetKey::Head(id));
        self.heads_rev = next_heads();
        self.links_rev = next_heads();
        self.links.take();
        let mut touched = Vec::new();
        for (sid, s) in self.solids.iter_mut() {
            if let SolidOwner::New { id: e, .. } = &s.owner {
                if *e == id {
                    s.owner = SolidOwner::New { id, kv: kv.clone(), conn: h.conn.clone() };
                    touched.push(*sid);
                }
            }
        }
        if touched.is_empty() {
            return Err(format!("no entity {id}"));
        }
        Ok(touched)
    }

    pub fn links(&self) -> &LinkLookup {
        self.links.get_or_init(|| {
            let mut ix = LinkLookup::default();
            for (sid, owner) in self.solids() {
                if let Some(id) = owner.entity() {
                    ix.brushes.entry(id).or_default().push(sid);
                }
            }
            self.visit_heads(|id, kv, subs| {
                let value = |key: &str| kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty());
                if let Some(n) = value("targetname") {
                    ix.named.entry(n.to_ascii_lowercase()).or_default().push(id);
                }
                if let Some(n) = value("parentname") {
                    ix.children.entry(n.to_ascii_lowercase()).or_default().push(id);
                }
                for k in ["slavename", "chainstodoor"] {
                    if let Some(n) = value(k) {
                        ix.door_refs.entry(n.to_ascii_lowercase()).or_default().push(id);
                    }
                }
                if value("rh_fix_part") == Some("fix") && let Some(n) = value("rh_fix_of") {
                    ix.repairs.entry(n.to_ascii_lowercase()).or_insert(id);
                }
                if subs.contains("connections") {
                    ix.senders.push(id);
                }
            });
            ix
        })
    }

    /// File order, followed by new brush owners in first live brush order. Find emptied owners
    /// in one pass instead of searching all brushes for every entity.
    pub fn visit_heads(&self, mut visit: impl FnMut(u64, &[(String, String)], &str)) {
        let mut removed = BTreeSet::new();
        let mut live = BTreeSet::new();
        let mut new = Vec::new();
        for s in self.solids.values() {
            match &s.owner {
                SolidOwner::Entity(id) if s.cur.is_some() => { live.insert(*id); }
                SolidOwner::Entity(id) if s.range.is_some() => { removed.insert(*id); }
                SolidOwner::New { id, kv, conn } if s.cur.is_some() && live.insert(*id) => new.push((*id, kv, conn)),
                _ => {}
            }
        }
        for id in &self.order {
            let s = &self.slots[id];
            if let Some(e) = &s.cur && (s.point || !removed.contains(id) || live.contains(id)) {
                visit(*id, &e.kv, &e.subs);
            }
        }
        for (id, kv, conn) in new {
            let mut all = vec![("id".to_string(), id.to_string())];
            all.extend(kv.iter().filter(|(k, _)| k != "id").cloned());
            visit(id, &all, conn);
        }
    }

    /// Every live entity's id with its head: point entities, brush entities of the file and new ones.
    pub fn heads(&self) -> Vec<(u64, Head)> {
        let mut out = Vec::with_capacity(self.order.len());
        self.visit_heads(|id, kv, subs| out.push((id, Head { kv: kv.to_vec(), conn: connections_block(subs) })));
        out
    }

    /// Whether `id` is a brush entity (of the file or made in the editor) with brushes left.
    pub fn is_brush_ent(&self, id: u64) -> bool {
        self.solids.values().any(|s| s.cur.is_some() && s.owner.entity() == Some(id))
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

    /// See the field: compare it, never order by it.
    pub fn heads_rev(&self) -> u64 {
        self.heads_rev
    }

    pub fn solids_rev(&self) -> u64 {
        self.solids_rev
    }

    pub fn links_rev(&self) -> u64 {
        self.links_rev
    }

    fn link_sig(&self, id: u64) -> Option<(Vec<(String, String)>, String)> {
        let e = self.get(id)?;
        let kv = e.kv.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("origin") && !k.eq_ignore_ascii_case("angles")).cloned().collect();
        Some((kv, e.conn()))
    }

    pub fn has_slot(&self, id: u64) -> bool {
        self.slots.contains_key(&id)
    }

    /// Sets the text of a brush (its `id` stays the slot's); `None` removes it.
    pub fn put_solid(&mut self, id: u64, text: Option<String>) -> Result<(), String> {
        if !self.solids.contains_key(&id) {
            return Err(format!("brush {id} is not in the map"));
        }
        self.net_note(NetKey::Solid(id));
        let s = self.solids.get_mut(&id).unwrap();
        if s.owner != SolidOwner::World {
            self.heads_rev = next_heads();
            // removing or restoring a brush can take its entity away or bring it back
            if s.cur.is_some() != text.is_some() {
                self.links_rev = next_heads();
                self.links.take();
            }
        }
        self.solids_rev = next_heads();
        if let Some(t) = &text {
            self.next_id = self.next_id.max(max_id_in(t) + 1);
        }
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
        self.net_note(NetKey::Solid(id));
        if let SolidOwner::New { id: e, .. } = &owner {
            self.next_id = self.next_id.max(e + 1);
            self.lease_take(*e);
        }
        if owner != SolidOwner::World {
            self.heads_rev = next_heads();
            self.links_rev = next_heads();
            self.links.take();
        }
        self.solids_rev = next_heads();
        // its sides carry ids of their own: a brush laid back from elsewhere (a parked tab, a crash copy) may hold
        // higher ones than the map had, and the next new brush must not take them again
        self.next_id = self.next_id.max(id + 1).max(max_id_in(&text) + 1);
        self.lease_take(id);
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

    /// The separator of output fields this map's Hammer writes: the escape character in newer ones.
    pub fn output_sep(&self) -> char {
        if self.text.contains('\u{1b}') { '\u{1b}' } else { ',' }
    }

    pub fn changed_ids(&self) -> Vec<u64> {
        if self.ch_ents.is_empty() {
            return Vec::new();
        }
        self.order.iter().copied().filter(|id| self.ch_ents.contains(id)).collect()
    }

    pub fn is_dirty(&self) -> bool {
        !self.ch_ents.is_empty() || !self.ch_solids.is_empty() || !self.world_set.is_empty() || self.cordon_set.is_some()
    }

    /// The cordon blocks' text: as edited here, else as the file has them.
    pub fn cordons_text(&self) -> Option<String> {
        match &self.cordon_set {
            Some(t) => t.clone(),
            None if self.cordon_ranges.is_empty() => None,
            None => Some(self.own_cordons()),
        }
    }

    /// The file's cordon blocks, each as it stands, joined by [`CORDON_SEP`] so an edit can go back to the
    /// block it came from.
    fn own_cordons(&self) -> String {
        self.cordon_ranges.iter().map(|r| &self.text[r.clone()]).collect::<Vec<_>>().join(CORDON_SEP)
    }

    /// Replaces the cordon blocks with `text` (the whole `cordons` block), or takes them out with None.
    /// The file's own text given back counts as untouched: an undo to it writes the file as it was.
    pub fn set_cordons(&mut self, text: Option<String>) {
        self.net_note(NetKey::Cordons);
        let own = (!self.cordon_ranges.is_empty()).then(|| self.own_cordons());
        self.cordon_set = if text == own { None } else { Some(text) };
        self.cordon_rev += 1;
    }

    /// The file as read has a cordon block, empty or not.
    pub fn has_cordons_block(&self) -> bool {
        !self.cordon_ranges.is_empty()
    }

    /// Changes with every cordon edit.
    pub fn cordons_rev(&self) -> u64 {
        self.cordon_rev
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

    /// A changed entity of the file as replacements inside its block (offsets in the file text): only the
    /// changed values, removed lines, new keys and the connections block are touched. Hammer and other tools
    /// write keys after `connections` or in their own order, and the rest of the block (comments, spacing,
    /// unknown children, brushes) stays as it was. None when the block does not read back as `orig`.
    fn head_splices(&self, r: Range<usize>, orig: &Ent, cur: &Ent) -> Option<Vec<(usize, usize, String)>> {
        if without_conn(&orig.subs) != without_conn(&cur.subs) {
            return None;
        }
        let base = r.start;
        let block = &self.text[r];
        // (key, value, line range, value range) of the keyvalues at depth 1, the way parse_entity reads them
        let mut lines: Vec<(String, String, Range<usize>, Range<usize>)> = Vec::new();
        let mut head_end = None;
        let mut open_end = None;
        let mut conn: Option<Range<usize>> = None;
        let mut conn_open: Option<usize> = None;
        let (mut depth, mut pos, mut named) = (0i32, 0usize, None::<(usize, bool)>);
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
                if named.is_none() {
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
                    if let Some((start, true)) = named {
                        conn_open = Some(start);
                    }
                    named = None;
                    depth = 2;
                } else if !t.is_empty() {
                    named = Some((at, t == "connections"));
                }
                continue;
            }
            if t == "{" {
                depth += 1;
            } else if t == "}" {
                depth -= 1;
                if depth == 1 {
                    if let Some(s) = conn_open.take() {
                        if conn.is_some() {
                            return None;
                        }
                        conn = Some(s..pos);
                    }
                }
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
        let (oc, cc) = (orig.conn(), cur.conn());
        if oc != cc {
            match conn {
                Some(range) if self.text[base + range.start..base + range.end] == oc => sp.push((range.start, range.end, cc)),
                None if oc.is_empty() => {
                    let at = head_end.or(open_end)?;
                    sp.push((at, at, cc));
                }
                _ => return None,
            }
        }
        // stable: new keys stay ahead of a new connections block at the same place
        sp.sort_by_key(|x| (x.0, x.1));
        Some(sp.into_iter().map(|(a, b, t)| (base + a, base + b, t)).collect())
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
            if let Some(r) = self.extras.get(&id) {
                out.push_str(r);
            }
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
        // by id: in shared editing new things reach each editor in its own order, and all of them must write
        // the same file; alone, ids grow with every new thing, so this is the order they were made in
        let mut added: Vec<(u64, &Ent)> = self
            .order
            .iter()
            .filter_map(|id| {
                let s = &self.slots[id];
                if s.orig.is_none() { s.cur.as_ref().map(|e| (*id, e)) } else { None }
            })
            .collect();
        added.sort_by_key(|(id, _)| *id);
        let added: Vec<&Ent> = added.into_iter().map(|(_, e)| e).collect();
        for (i, seg) in self.segs.iter().enumerate() {
            match seg {
                Seg::Raw(r) if self.cordon_set.is_some() && self.cordon_ranges.contains(r) => {
                    // each block back where it stood; text that does not split into as many goes where the first was
                    if let Some(Some(t)) = &self.cordon_set {
                        let parts: Vec<&str> = t.split(CORDON_SEP).collect();
                        let i = self.cordon_ranges.iter().position(|x| x == r).unwrap_or(0);
                        if parts.len() == self.cordon_ranges.len() {
                            out.push_str(parts[i]);
                        } else if i == 0 {
                            out.push_str(&parts.concat());
                        }
                    }
                }
                Seg::Raw(r) => self.copy_spliced(&mut out, r.clone(), &sp),
                Seg::Entity { range, id } => {
                    let s = &self.slots[id];
                    if !s.point && self.emptied(*id) {
                    } else if s.orig == s.cur {
                        self.copy_spliced(&mut out, range.clone(), &sp);
                    } else if let Some(e) = &s.cur {
                        match s.orig.as_ref().and_then(|o| self.head_splices(range.clone(), o, e)) {
                            Some(mut hs) => {
                                // the brush entity's own brushes are spliced inside the same block
                                let first = sp.partition_point(|x| x.0 < range.start);
                                hs.extend(sp[first..].iter().take_while(|x| x.0 < range.end).cloned());
                                hs.sort_by_key(|x| (x.0, x.1));
                                self.copy_spliced(&mut out, range.clone(), &hs);
                            }
                            None if s.point => out.push_str(&self.ent_text(e)),
                            // set_head refuses what cannot be spliced; the file's block is the safe fallback
                            None => self.copy_spliced(&mut out, range.clone(), &sp),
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
            let mut t = String::new();
            for e in &added {
                t.push_str(&self.ent_text(e));
            }
            t.push_str(&self.new_brush_entities());
            // entities go before the blocks that close a file
            let at = top_block_at(&out, &["cameras", "cordon", "cordons"]).unwrap_or(out.len());
            out.insert_str(at, &t);
        }
        if self.cordon_ranges.is_empty() {
            if let Some(Some(t)) = &self.cordon_set {
                out.push_str(t);
            }
        }
        out
    }

    /// After a successful save the written text is the new original.
    pub fn rebase(&mut self, text: String) -> Result<(), String> {
        let mut fresh = Doc::from_text(self.path.clone(), text)?;
        fresh.disk = self.disk;
        fresh.opened = self.opened;
        fresh.lease = self.lease;
        fresh.lease_next = self.lease_next;
        // ids of things the save dropped stay taken: an undo step may bring them back
        fresh.next_id = fresh.next_id.max(self.next_id);
        fresh.asides = std::mem::take(&mut self.asides);
        fresh.net = self.net.take();
        *self = fresh;
        Ok(())
    }
}

/// Writes through a temporary file and a rename; the previous file goes to `backup_dir` first.
pub fn write_atomic(path: &Path, text: &str, backup_dir: Option<&Path>) -> Result<Option<PathBuf>, String> {
    write_atomic_keep(path, text, backup_dir, 30)
}

/// The highest `"id" "N"` in a piece of VMF text (a brush and its sides), 0 when there is none.
fn max_id_in(text: &str) -> u64 {
    text.match_indices("\"id\" \"").filter_map(|(i, m)| text[i + m.len()..].split('"').next()?.parse::<u64>().ok()).max().unwrap_or(0)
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
    // per process: two windows saving the same map must not write into one temporary file
    let tmp = path.with_extension(format!("vmf.{}.wfedit-tmp", std::process::id()));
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
    fn link_lookup_tracks_renames_and_last_brush_removal() {
        let mut d = Doc::from_text("test.vmf".into(), "world\n{\n\t\"id\" \"1\"\n}\n".into()).unwrap();
        let owner = SolidOwner::New { id: 3, kv: vec![("classname".into(), "func_door".into()),
            ("targetname".into(), "Gate".into())], conn: String::new() };
        d.add_solid(4, "solid\n{\n\"id\" \"4\"\n}\n".into(), owner).unwrap();
        assert_eq!(d.links().named["gate"], [3]);
        let mut h = d.head(3).unwrap();
        h.set("targetname", "West");
        d.set_head(3, &h).unwrap();
        assert!(!d.links().named.contains_key("gate"));
        assert_eq!(d.links().named["west"], [3]);
        let text = d.solid(4).unwrap().to_string();
        d.put_solid(4, None).unwrap();
        assert!(d.links().named.is_empty());
        d.put_solid(4, Some(text)).unwrap();
        assert_eq!(d.links().brushes[&3], [4]);
        assert_eq!(d.links().named["west"], [3]);
    }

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
    fn a_brush_laid_back_with_higher_side_ids_keeps_them_its_own() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let id = d.alloc_id();
        let side = id + 500;
        d.add_solid(id, format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{side}\"\n\t\t}}\n\t}}\n"), SolidOwner::World).unwrap();
        assert!(d.alloc_id() > side);
        let t = d.solid(2).unwrap().replace("\"id\" \"2\"", &format!("\"id\" \"2\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t}}", side + 100));
        d.put_solid(2, Some(t)).unwrap();
        assert!(d.alloc_id() > side + 100);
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
    fn emptied_entity_back_after_save_with_its_id() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let hi = d.alloc_id();
        let head = d.head(9).unwrap();
        let t10 = d.solid(10).unwrap().to_string();
        d.put_solid(10, None).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        assert!(!d.has_slot(9) && d.solid_owner(10).is_none());
        // the save dropped the entity, its id and the ones handed out before stay taken
        assert!(d.alloc_id() > hi);
        let kv = head.kv.iter().filter(|(k, _)| k != "id").cloned().collect();
        d.add_solid(10, t10, SolidOwner::New { id: 9, kv, conn: head.conn.clone() }).unwrap();
        let out = d.render();
        assert_eq!(out.matches("\"id\" \"9\"").count(), 1, "{out}");
        let at = out.find("\"id\" \"9\"").unwrap();
        let ent = &out[at..out.find("cameras").unwrap()];
        assert!(ent.contains("\"classname\" \"func_detail\"") && ent.contains("\"id\" \"10\""), "{out}");
        let mut again = Doc::from_text("x.vmf".into(), out).unwrap();
        assert!(again.has_slot(9) && matches!(again.solid_owner(10), Some(SolidOwner::Entity(9))));
        assert!(again.alloc_id() > 10);
    }

    #[test]
    fn emptied_entity_back_with_all_its_children() {
        let mut d = Doc::from_text("x.vmf".into(), with_door()).unwrap();
        let (head, rest) = d.shell(9).unwrap();
        assert_eq!(rest, "\teditor\n\t{\n\t\t\"color\" \"0 255 0\"\n\t}\n");
        let t10 = d.solid(10).unwrap().to_string();
        d.put_solid(10, None).unwrap();
        let saved = d.render();
        d.rebase(saved).unwrap();
        assert!(!d.has_slot(9));
        let kv = head.kv.iter().filter(|(k, _)| k != "id").cloned().collect();
        d.set_extra(9, rest);
        d.add_solid(10, t10, SolidOwner::New { id: 9, kv, conn: head.conn.clone() }).unwrap();
        let again = Doc::from_text("x.vmf".into(), d.render()).unwrap();
        let e = again.get(9).unwrap();
        assert_eq!((e.get("classname"), e.get("speed"), e.get("wait")), (Some("func_door"), Some("100"), Some("4")));
        assert!(e.conn().contains("lamp,TurnOn") && e.subs.contains("\"color\" \"0 255 0\""), "{}", e.subs);
        // what undo keeps of it once more is the same
        assert_eq!(again.shell(9).unwrap().1, "\teditor\n\t{\n\t\t\"color\" \"0 255 0\"\n\t}\n");
    }

    #[test]
    fn new_entity_in_a_map_without_entities_goes_before_cameras() {
        let t = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\ncameras\n{\n\t\"activecamera\" \"-1\"\n}\ncordons\n{\n\t\"active\" \"0\"\n}\n";
        let mut d = Doc::from_text("x.vmf".into(), t.into()).unwrap();
        let id = d.alloc_id();
        let sid = d.alloc_id();
        d.add_solid(sid, format!("\tsolid\n\t{{\n\t\t\"id\" \"{sid}\"\n\t}}\n"), SolidOwner::New { id, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() }).unwrap();
        let out = d.render();
        let (e, c) = (out.find("entity\n{").unwrap(), out.find("cameras").unwrap());
        assert!(e < c && out.ends_with("cordons\n{\n\t\"active\" \"0\"\n}\n"), "{out}");
        assert!(Doc::from_text("x.vmf".into(), out).unwrap().has_slot(id));
    }

    #[test]
    fn entity_written_again_after_a_save_and_edited_cordons_keep_their_places() {
        let t = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"func_detail\"\n\t\"rh_part\" \"wall\"\n\tsolid\n\t{\n\t\t\"id\" \"6\"\n\t}\n}\ncameras\n{\n\t\"activecamera\" \"-1\"\n}\ncordons\n{\n\t\"active\" \"0\"\n}\n";
        let mut d = Doc::from_text("x.vmf".into(), t.into()).unwrap();
        // the last brush goes, a save drops the entity and the file is read again
        d.put_solid(6, None).unwrap();
        let saved = d.render();
        assert!(!saved.contains("\"id\" \"5\""), "{saved}");
        d.rebase(saved).unwrap();
        // undo brings it back with its id and keys, then an area is edited
        d.add_solid(6, "\tsolid\n\t{\n\t\t\"id\" \"6\"\n\t}\n".into(), SolidOwner::New { id: 5, kv: vec![("classname".into(), "func_detail".into()), ("rh_part".into(), "wall".into())], conn: String::new() }).unwrap();
        d.set_cordons(Some("cordons\n{\n\t\"active\" \"1\"\n}\n".into()));
        let out = d.render();
        let (e, c, k) = (out.find("\"id\" \"5\"").unwrap(), out.find("cameras").unwrap(), out.find("cordons").unwrap());
        assert!(e < c && c < k, "{out}");
        assert_eq!(out.matches("cordons").count(), 1, "{out}");
        assert!(out.ends_with("cordons\n{\n\t\"active\" \"1\"\n}\n"), "{out}");
        let back = Doc::from_text("x.vmf".into(), out).unwrap();
        assert!(back.has_slot(5) && back.solid(6).is_some());
        assert_eq!(back.head(5).and_then(|h| h.get("rh_part").map(str::to_string)).as_deref(), Some("wall"));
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

    const DOOR: &str = "entity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_door\"\n\t\"speed\"  \"100\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n\tconnections\n\t{\n\t\t\"OnOpen\" \"lamp,TurnOn,,0,-1\"\n\t}\n\t\"wait\" \"4\"\n\teditor\n\t{\n\t\t\"color\" \"0 255 0\"\n\t}\n}\n";

    fn with_door() -> String {
        SAMPLE.replace("entity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n}\n", DOOR)
    }

    #[test]
    fn brush_entity_keys_and_outputs_splice() {
        let t = with_door();
        let mut d = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        assert!(!d.is_point(9) && d.is_brush_ent(9));
        let mut h = d.head(9).unwrap();
        assert_eq!((h.class(), h.get("wait")), ("func_door", Some("4")));
        h.set("speed", "50");
        h.set("targetname", "gate");
        h.conn = h.conn.replace("lamp,TurnOn", "lamp,TurnOff");
        // a brush of the entity changes in the same render
        let st = d.solid(10).unwrap().replace("\"id\" \"10\"", "\"id\" \"10\"\n\t\t\"x\" \"1\"");
        d.put_solid(10, Some(st)).unwrap();
        assert_eq!(d.set_head(9, &h).unwrap(), vec![10]);
        let want = t
            .replace("\"speed\"  \"100\"\n", "\"speed\"  \"50\"\n\t\"targetname\" \"gate\"\n")
            .replace("lamp,TurnOn", "lamp,TurnOff")
            .replace("\t\t\"id\" \"10\"\n", "\t\t\"id\" \"10\"\n\t\t\"x\" \"1\"\n");
        assert_eq!(d.render(), want);
        let back = Doc::from_text("x.vmf".into(), want).unwrap();
        assert_eq!(back.head(9).unwrap().get("targetname"), Some("gate"));
        assert_eq!(back.head(9).unwrap().conn, h.conn);
        // removing the outputs drops the block; putting the file's head back gives the file back
        let mut none = h.clone();
        none.conn.clear();
        d.set_head(9, &none).unwrap();
        let r = d.render();
        let door = &r[r.find("\"func_door\"").unwrap()..];
        let door = &door[..door.find("editor").unwrap()];
        assert!(!door.contains("connections") && door.contains("\"wait\" \"4\""), "{door}");
        d.put_solid(10, d.solid_orig(10).map(str::to_string)).unwrap();
        let orig = Doc::from_text("x.vmf".into(), t.clone()).unwrap().head(9).unwrap();
        d.set_head(9, &orig).unwrap();
        assert_eq!(d.render(), t);
        assert!(!d.is_dirty());
        // a brush entity cannot be removed or given other children through put
        assert!(d.put(9, None).is_err());
        let mut e = d.get(9).unwrap().clone();
        e.subs = e.subs.replace("\"id\" \"10\"", "\"id\" \"11\"");
        assert!(d.put(9, Some(e)).is_err());
    }

    #[test]
    fn outputs_of_a_point_entity_splice() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let mut h = d.head(5).unwrap();
        h.conn = h.conn.replace("\t}\n", "\t\t\"OnUser2\" \"c,d,,1,-1\"\n\t}\n");
        d.set_head(5, &h).unwrap();
        assert_eq!(d.render(), SAMPLE.replace("\"OnUser1\" \"a,b,,0,-1\"\n", "\"OnUser1\" \"a,b,,0,-1\"\n\t\t\"OnUser2\" \"c,d,,1,-1\"\n"));
        // an entity without outputs gets its block after its keyvalues
        let t = SAMPLE.replace("\t\"origin\" \"1 2 3\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n", "\t\"origin\" \"1 2 3\"\n\teditor\n\t{\n\t\t\"color\" \"1 1 1\"\n\t}\n");
        let mut d = Doc::from_text("x.vmf".into(), t.clone()).unwrap();
        let mut h = d.head(5).unwrap();
        h.conn = "\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n".into();
        h.set("targetname", "n");
        d.set_head(5, &h).unwrap();
        let out = d.render();
        assert_eq!(out, t.replace("\t\"origin\" \"1 2 3\"\n", "\t\"origin\" \"1 2 3\"\n\t\"targetname\" \"n\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n"));
        assert_eq!(Doc::from_text("x.vmf".into(), out).unwrap().head(5).unwrap(), h);
    }

    #[test]
    fn new_brush_entity_head() {
        let mut d = Doc::from_text("x.vmf".into(), SAMPLE.into()).unwrap();
        let nid = d.alloc_id();
        let (a, b) = (d.alloc_id(), d.alloc_id());
        let owner = SolidOwner::New { id: nid, kv: vec![("classname".into(), "func_door".into())], conn: String::new() };
        for s in [a, b] {
            d.add_solid(s, format!("\tsolid\n\t{{\n\t\t\"id\" \"{s}\"\n\t}}\n"), owner.clone()).unwrap();
        }
        assert!(d.is_brush_ent(nid) && !d.is_point(nid));
        let mut h = d.head(nid).unwrap();
        assert_eq!(h.kv[0], ("id".to_string(), nid.to_string()));
        h.set("targetname", "gate");
        h.conn = "\tconnections\n\t{\n\t\t\"OnFullyOpen\" \"lamp,TurnOn,,0,-1\"\n\t}\n".into();
        let mut got = d.set_head(nid, &h).unwrap();
        got.sort();
        assert_eq!(got, vec![a, b]);
        let out = d.render();
        let back = Doc::from_text("x.vmf".into(), out).unwrap();
        assert_eq!(back.head(nid).unwrap(), h);
        assert_eq!(back.solid_owner(a), Some(&SolidOwner::Entity(nid)));
        // made here or read back from the file, it is the same map
        assert_eq!(back.digest(), d.digest());
        assert!(d.heads().iter().any(|(id, x)| *id == nid && x.get("targetname") == Some("gate")));
        assert!(d.set_head(999, &h).is_err());
        let mut bad = h.clone();
        bad.conn = "\"OnX\" \"a,b,,0,-1\"\n".into();
        assert!(d.set_head(nid, &bad).is_err());
    }

    /// A map of another author with outputs: decompiled `ttt_traps` from the sandbox (not in the repository).
    /// Set WF_FOREIGN_VMF to another one; without the file the test says so and passes.
    #[test]
    fn foreign_outputs_round_trip() {
        let path = std::env::var("WF_FOREIGN_VMF").unwrap_or_else(|_| "scripts/checks/fixtures/ttt_traps.vmf".into());
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("foreign_outputs_round_trip: no {path}, skipped");
            return;
        };
        let mut d = Doc::from_text(path.clone().into(), text.clone()).unwrap();
        assert_eq!(d.render(), text);
        let with: Vec<(u64, Head)> = d.heads().into_iter().filter(|(_, h)| !h.conn.is_empty()).collect();
        assert!(with.len() >= 10, "outputs in {} entities", with.len());
        let brush: Vec<u64> = with.iter().map(|(id, _)| *id).filter(|id| d.is_brush_ent(*id)).collect();
        assert!(!brush.is_empty(), "a brush entity with outputs");
        let diff = |a: &str, b: &str| -> (Vec<String>, Vec<String>) {
            let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
            let mut i = 0;
            while i < la.len().min(lb.len()) && la[i] == lb[i] {
                i += 1;
            }
            let mut j = 0;
            while j < la.len().min(lb.len()) - i && la[la.len() - 1 - j] == lb[lb.len() - 1 - j] {
                j += 1;
            }
            (la[i..la.len() - j].iter().map(|s| s.to_string()).collect(), lb[i..lb.len() - j].iter().map(|s| s.to_string()).collect())
        };
        let (nl, sep) = (d.line_break(), d.output_sep());
        for (id, h0) in &with {
            let old = crate::outputs::rows(&h0.conn);
            // each edit touches one row; every other line of the file stays byte for byte
            let mut edits: Vec<(Vec<crate::outputs::Output>, Option<usize>)> = Vec::new();
            let mut add = old.clone();
            add.push(crate::outputs::Output::new("OnUser4", "rh_test", "Kill"));
            edits.push((add, None));
            if old.len() >= 2 {
                let mut edit = old.clone();
                edit[0].delay = "7".into();
                edits.push((edit, Some(0)));
                let mut cut = old.clone();
                cut.remove(1);
                edits.push((cut, Some(1)));
            }
            for (rows, touched) in edits {
                let mut h = h0.clone();
                h.conn = crate::outputs::splice(&h0.conn, &rows, nl, sep);
                d.set_head(*id, &h).unwrap();
                let out = d.render();
                let (gone, added) = diff(&text, &out);
                let touched_line: Vec<&str> = touched.map(|k| h0.conn.lines().filter(|l| l.trim().starts_with('"')).nth(k).unwrap()).into_iter().collect();
                assert!(gone.iter().all(|l| touched_line.contains(&l.as_str())), "{id}: lines lost {gone:?} (touched {touched_line:?})");
                assert!(added.len() <= 1, "{id}: {added:?}");
                assert_eq!(crate::outputs::rows(&Doc::from_text(path.clone().into(), out).unwrap().head(*id).unwrap().conn), rows, "{id} reads back");
                d.set_head(*id, h0).unwrap();
                assert_eq!(d.render(), text, "{id}: back to the file");
            }
        }
        // a key of a brush entity: one line
        let id = brush[0];
        let mut h = d.head(id).unwrap();
        h.set("targetname", "rh_renamed");
        d.set_head(id, &h).unwrap();
        let out = d.render();
        let (gone, added) = diff(&text, &out);
        assert!(gone.len() <= 1 && added.len() == 1 && added[0].contains("rh_renamed"), "{gone:?} {added:?}");
        // and the crash copy's way back: the whole entity through put
        let e = d.get(id).unwrap().clone();
        let mut d2 = Doc::from_text(path.clone().into(), text.clone()).unwrap();
        d2.put(id, Some(e)).unwrap();
        assert_eq!(d2.render(), out);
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

    #[test]
    fn cordons_after_a_byte_order_mark_or_with_a_comment_are_found() {
        let block = "cordons// areas\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(64 64 64)\"\n\t\t}\n\t}\n}\n";
        let world = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n";
        for text in [format!("\u{feff}{block}{world}"), format!("{world}{block}")] {
            let d = Doc::from_text(PathBuf::from("m.vmf"), text.clone()).unwrap();
            assert!(d.has_cordons_block(), "{text}");
            assert_eq!(crate::cordon::parse(&d.cordons_text().unwrap()).list.len(), 1);
            assert_eq!(d.render(), text, "written back as it was");
        }
    }

    #[test]
    fn cordons_drawn_in_one_shared_document_reach_another() {
        let block = "cordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(64 64 64)\"\n\t\t}\n\t}\n}\n";
        let world = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n";
        let mut a = Doc::from_text(PathBuf::from("m.vmf"), world.to_string()).unwrap();
        let mut b = Doc::from_text(PathBuf::from("m.vmf"), world.to_string()).unwrap();
        a.track_net(true);
        a.set_cordons(Some(block.to_string()));
        let ch = a.take_net();
        assert_eq!(ch.len(), 1);
        let (key, before, after) = &ch[0];
        assert_eq!(*key, NetKey::Cordons);
        assert!(b.net_state(key).same(before));
        b.apply_net(key, after).unwrap();
        assert_eq!(b.cordons_text(), a.cordons_text());
        assert!(b.render().contains("\"maxs\" \"(64 64 64)\""));
        // and taken out again
        a.set_cordons(None);
        let ch = a.take_net();
        b.apply_net(&ch[0].0, &ch[0].2).unwrap();
        assert_eq!(b.cordons_text(), None);
    }

    fn sample_solid(id: u64, side_id: u64, plane: &str, material: &str) -> String {
        format!(
            "\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{side_id}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{material}\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n\t}}\n"
        )
    }

    #[test]
    fn online_split_of_new_brush_entity_normalizes_owner_and_round_trips() {
        let mut server = Doc::from_text("m.vmf".into(), SAMPLE.into()).unwrap();
        let eid = server.alloc_id();
        let s1 = server.alloc_id();
        let s1_side = server.alloc_id();
        let s1_text = sample_solid(s1, s1_side, "(0 0 0) (0 64 0) (64 64 0)", "BRICK/BRICKWALL001A");
        let extra = "\teditor\n\t{\n\t\t\"color\" \"0 255 0\"\n\t}\n".to_string();
        server.set_extra(eid, extra.clone());
        server
            .add_solid(
                s1,
                s1_text,
                SolidOwner::New {
                    id: eid,
                    kv: vec![("classname".into(), "func_detail".into())],
                    conn: String::new(),
                },
            )
            .unwrap();
        let mut h = server.head(eid).unwrap();
        h.set("classname", "func_door");
        h.set("targetname", "gate_a");
        h.conn = "\tconnections\n\t{\n\t\t\"OnOpen\" \"lamp,TurnOn,,0,-1\"\n\t}\n".into();
        server.apply_net(&NetKey::Head(eid), &NetState::Head(Some(h.clone()))).unwrap();

        // Participant B opens a full snapshot where `eid` is a file-backed brush entity.
        let mut client_b = Doc::from_text("m.vmf".into(), server.render()).unwrap();
        assert!(client_b.has_slot(eid));
        assert_eq!(client_b.solid_owner(s1), Some(&SolidOwner::Entity(eid)));

        // B splits `s1` into `s1_split` + `s2` with `Entity(eid)`, plus ordinary World and Entity(9) brushes.
        client_b.track_net(true);
        let s1_split = sample_solid(s1, s1_side, "(0 0 0) (0 32 0) (64 32 0)", "BRICK/BRICKWALL001A");
        client_b.put_solid(s1, Some(s1_split.clone())).unwrap();
        let s2 = client_b.alloc_id();
        let s2_side = client_b.alloc_id();
        let s2_text = sample_solid(s2, s2_side, "(0 32 0) (0 64 0) (64 64 0)", "CONCRETE/CONCRETEFLOOR001A");
        client_b.add_solid(s2, s2_text.clone(), SolidOwner::Entity(eid)).unwrap();
        let w_id = client_b.alloc_id();
        let w_side = client_b.alloc_id();
        let w_text = sample_solid(w_id, w_side, "(0 0 64) (64 0 64) (64 64 64)", "DEV/DEV_MEASUREGENERIC01");
        client_b.add_solid(w_id, w_text.clone(), SolidOwner::World).unwrap();
        let e9_id = client_b.alloc_id();
        let e9_side = client_b.alloc_id();
        let e9_text = sample_solid(e9_id, e9_side, "(0 0 128) (64 0 128) (64 64 128)", "TOOLS/TOOLSNODRAW");
        client_b.add_solid(e9_id, e9_text.clone(), SolidOwner::Entity(9)).unwrap();

        let changes = client_b.take_net();
        for (key, _before, after) in &changes {
            server.apply_net(key, after).unwrap();
        }

        assert_eq!(server.solid_owner(s2), server.solid_owner(s1));
        assert!(matches!(server.solid_owner(s2), Some(SolidOwner::New { id, .. }) if *id == eid));
        assert_eq!(server.solid_owner(w_id), Some(&SolidOwner::World));
        assert_eq!(server.solid_owner(e9_id), Some(&SolidOwner::Entity(9)));
        assert_eq!(server.solid(s1), Some(s1_split.as_str()));
        assert_eq!(server.solid(s2), Some(s2_text.as_str()));

        let rendered = server.render();
        assert_eq!(rendered.matches(&format!("\"id\" \"{eid}\"")).count(), 1, "{rendered}");
        let back = Doc::from_text("m.vmf".into(), rendered).unwrap();
        assert_eq!(back.digest(), server.digest());
        assert_eq!(back.digest(), client_b.digest());
        assert_eq!(back.head(eid).unwrap(), h);
        assert_eq!(back.shell(eid).unwrap().1, extra);
        assert_eq!(back.solid(s1), Some(s1_split.as_str()));
        assert_eq!(back.solid(s2), Some(s2_text.as_str()));
        assert_eq!(back.solid_owner(s1), Some(&SolidOwner::Entity(eid)));
        assert_eq!(back.solid_owner(s2), Some(&SolidOwner::Entity(eid)));
        assert_eq!(back.solid(w_id), Some(w_text.as_str()));
        assert_eq!(back.solid_owner(w_id), Some(&SolidOwner::World));
        assert_eq!(back.solid(e9_id), Some(e9_text.as_str()));
        assert_eq!(back.solid_owner(e9_id), Some(&SolidOwner::Entity(9)));
    }

    #[test]
    fn online_brush_owner_atomic_replace_symmetric_and_undo_restore() {
        // 1. Atomic packet deletes the last old brush before adding its replacement (`s1 < s2`).
        let mut server = Doc::from_text("m.vmf".into(), SAMPLE.into()).unwrap();
        let eid = server.alloc_id();
        let s1 = server.alloc_id();
        let s1_side = server.alloc_id();
        let s1_text = sample_solid(s1, s1_side, "(0 0 0) (0 64 0) (64 64 0)", "BRICK/BRICKWALL001A");
        let extra = "\teditor\n\t{\n\t\t\"color\" \"220 30 220\"\n\t}\n".to_string();
        server.set_extra(eid, extra.clone());
        server
            .add_solid(
                s1,
                s1_text,
                SolidOwner::New {
                    id: eid,
                    kv: vec![("classname".into(), "func_detail".into()), ("rh_tag".into(), "arch".into())],
                    conn: "\tconnections\n\t{\n\t\t\"OnUser1\" \"a,b,,0,-1\"\n\t}\n".into(),
                },
            )
            .unwrap();
        let expected_head = server.head(eid).unwrap();

        let mut client_b = Doc::from_text("m.vmf".into(), server.render()).unwrap();
        client_b.track_net(true);
        let s2 = client_b.alloc_id();
        let s2_side = client_b.alloc_id();
        assert!(s1 < s2);
        let s2_text = sample_solid(s2, s2_side, "(0 0 16) (0 64 16) (64 64 16)", "METAL/METALWALL001A");
        client_b.put_solid(s1, None).unwrap();
        client_b.add_solid(s2, s2_text.clone(), SolidOwner::Entity(eid)).unwrap();
        let changes = client_b.take_net();
        assert_eq!(changes[0].0, NetKey::Solid(s1));
        assert_eq!(changes[1].0, NetKey::Solid(s2));
        for (key, _before, after) in &changes {
            server.apply_net(key, after).unwrap();
        }
        assert!(server.solid(s1).is_none());
        assert_eq!(server.solid(s2), Some(s2_text.as_str()));
        assert!(matches!(server.solid_owner(s2), Some(SolidOwner::New { id, .. }) if *id == eid));
        let rendered = server.render();
        assert_eq!(rendered.matches(&format!("\"id\" \"{eid}\"")).count(), 1, "{rendered}");
        let back = Doc::from_text("m.vmf".into(), rendered).unwrap();
        assert_eq!(back.digest(), server.digest());
        assert_eq!(back.digest(), client_b.digest());
        assert_eq!(back.head(eid).unwrap(), expected_head);
        assert_eq!(back.shell(eid).unwrap().1, extra);
        assert_eq!(back.solid(s2), Some(s2_text.as_str()));

        // 2. Symmetric direction: `server` adds a brush with `SolidOwner::New { id: eid, .. }` and
        // `client_b` (where `eid` is file-backed) normalizes it to `SolidOwner::Entity(eid)` with one head.
        server.track_net(true);
        let s3 = server.alloc_id().max(client_b.peek_id());
        server.reserve_to(s3);
        let s3_side = server.alloc_id();
        let s3_text = sample_solid(s3, s3_side, "(0 0 32) (0 64 32) (64 64 32)", "WOOD/WOODWALL001A");
        let new_owner = server.solid_owner(s2).unwrap().clone();
        server.add_solid(s3, s3_text.clone(), new_owner).unwrap();
        let srv_changes = server.take_net();
        for (key, _before, after) in &srv_changes {
            client_b.apply_net(key, after).unwrap();
        }
        assert_eq!(client_b.solid_owner(s3), Some(&SolidOwner::Entity(eid)));
        let b_rendered = client_b.render();
        assert_eq!(b_rendered.matches(&format!("\"id\" \"{eid}\"")).count(), 1, "{b_rendered}");
        let b_back = Doc::from_text("m.vmf".into(), b_rendered).unwrap();
        assert_eq!(b_back.digest(), client_b.digest());
        assert_eq!(b_back.digest(), server.digest());
        assert_eq!(b_back.solid(s2), Some(s2_text.as_str()));
        assert_eq!(b_back.solid(s3), Some(s3_text.as_str()));
        assert_eq!(b_back.solid_owner(s3), Some(&SolidOwner::Entity(eid)));

        // 3. Live `New` sibling metadata is preferred over a retained deleted sibling.
        let mut pref = Doc::from_text("m.vmf".into(), SAMPLE.into()).unwrap();
        let p_eid = pref.alloc_id();
        let p1 = pref.alloc_id();
        let p1_side = pref.alloc_id();
        pref.add_solid(
            p1,
            sample_solid(p1, p1_side, "(0 0 0) (0 16 0) (16 16 0)", "TOOLS/TOOLSNODRAW"),
            SolidOwner::New { id: p_eid, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() },
        )
        .unwrap();
        pref.put_solid(p1, None).unwrap();
        let p2 = pref.alloc_id();
        let p2_side = pref.alloc_id();
        let live_owner = SolidOwner::New {
            id: p_eid,
            kv: vec![("classname".into(), "func_illusionary".into())],
            conn: String::new(),
        };
        pref.add_solid(
            p2,
            sample_solid(p2, p2_side, "(0 0 8) (0 16 8) (16 16 8)", "TOOLS/TOOLSNODRAW"),
            live_owner.clone(),
        )
        .unwrap();
        let p3 = pref.alloc_id();
        let p3_side = pref.alloc_id();
        let p3_text = sample_solid(p3, p3_side, "(0 0 16) (0 16 16) (16 16 16)", "TOOLS/TOOLSNODRAW");
        pref.apply_net(&NetKey::Solid(p3), &NetState::Solid(Some(p3_text), SolidOwner::Entity(p_eid))).unwrap();
        assert_eq!(pref.solid_owner(p3), Some(&live_owner));

        // 4. Previously emptied and rebased file brush entity still restores via `SolidOwner::New`.
        let mut undo_doc = Doc::from_text("m.vmf".into(), SAMPLE.into()).unwrap();
        let head9 = undo_doc.head(9).unwrap();
        let t10 = undo_doc.solid(10).unwrap().to_string();
        undo_doc.put_solid(10, None).unwrap();
        let saved = undo_doc.render();
        undo_doc.rebase(saved).unwrap();
        assert!(!undo_doc.has_slot(9));
        let kv9 = head9.kv.iter().filter(|(k, _)| k != "id").cloned().collect();
        let restore_owner = SolidOwner::New { id: 9, kv: kv9, conn: head9.conn.clone() };
        undo_doc
            .apply_net(&NetKey::Solid(10), &NetState::Solid(Some(t10.clone()), restore_owner.clone()))
            .unwrap();
        assert_eq!(undo_doc.solid_owner(10), Some(&restore_owner));
        let restored = Doc::from_text("m.vmf".into(), undo_doc.render()).unwrap();
        assert_eq!(restored.digest(), undo_doc.digest());
        assert_eq!(restored.solid(10), Some(t10.as_str()));
        assert_eq!(restored.solid_owner(10), Some(&SolidOwner::Entity(9)));
        assert_eq!(restored.head(9).unwrap().class(), "func_detail");
    }
}

#[cfg(test)]
mod twice_tests {
    use super::*;

    #[test]
    fn a_key_written_twice_is_read_and_set_as_the_engine_does() {
        let mut e = Ent { kv: vec![("classname".into(), "light".into()), ("_light".into(), "1 1 1 1".into()), ("_Light".into(), "9 9 9 9".into())], subs: String::new() };
        assert_eq!(e.get("_light"), Some("9 9 9 9"));
        e.set("_light", "5 5 5 5");
        assert!(e.kv.iter().filter(|(k, _)| k.eq_ignore_ascii_case("_light")).all(|(_, v)| v == "5 5 5 5"));
        assert_eq!(e.kv.len(), 3);
        let mut h = Head { kv: e.kv.clone(), conn: String::new() };
        h.set("_LIGHT", "7 7 7 7");
        assert_eq!(h.kv.iter().filter(|(_, v)| v == "7 7 7 7").count(), 2);
    }

    #[test]
    fn lease_preview_switches_to_next_and_never_falls_through() {
        let world = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n";
        let mut d = Doc::from_text(PathBuf::from("m.vmf"), world.into()).unwrap();
        assert_eq!(d.lease_capacity(), 0);
        assert_eq!(d.id_preview(true).next_id(), None, "strict preview refuses without a lease");
        assert_eq!(d.id_preview(false).next_id(), Some(2), "local preview still uses next_id");

        d.give_lease(100, 103);
        d.give_lease(200, 204);
        assert_eq!(d.lease_capacity(), 7);
        let mut p = d.id_preview(true);
        let got: Vec<u64> = (0..7).map(|_| p.next_id().unwrap()).collect();
        assert_eq!(got, vec![100, 101, 102, 200, 201, 202, 203]);
        assert_eq!(p.next_id(), None, "strict preview stops at end of lease_next without fallthrough");
        // Uncommitted preview did not consume live document ids.
        assert_eq!(d.lease_capacity(), 7);
        assert_eq!(d.peek_id(), 100);

        d.commit_id_preview(p);
        assert_eq!(d.lease_capacity(), 0);
        assert_eq!(d.lease_left(), Some(0));
        assert!(!d.has_lease_next());

        // ID_LIMIT boundary is strictly enforced.
        let lim = crate::collab::proto::ID_LIMIT;
        let mut d2 = Doc::from_text(PathBuf::from("m.vmf"), world.into()).unwrap();
        d2.give_lease(lim - 2, lim + 5);
        assert_eq!(d2.lease_capacity(), 2);
        let mut p2 = d2.id_preview(true);
        assert_eq!(p2.next_id(), Some(lim - 2));
        assert_eq!(p2.next_id(), Some(lim - 1));
        assert_eq!(p2.next_id(), None);
    }
}
