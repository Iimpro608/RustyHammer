//! Unsaved work that outlives the editor: a copy of the map with the unsaved changes, kept in the data
//! folder while the map has any and offered back on the next start.
//!
//! The main thread only hands over a snapshot of what differs from the file. A background thread writes it
//! once the edits have settled, so a hang or a kill a few seconds after an edit loses nothing. A panic and
//! a lost graphics device write the same snapshot on the spot.
//!
//! Two files per running editor. `<map>.<session>.crash.delta` holds the changes alone, so writing it costs
//! what the changes weigh, not what the map does; it is the one written within seconds. `….crash.vmf` is
//! the whole map with the changes, rebuilt less often the bigger the map is: it is what is left to open
//! when the map itself was changed meanwhile. Both say which file, of which size and content, the changes
//! were made against: they are put back over the map only when the map on disk is still that file. An
//! editor never touches the copy of another one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use crate::doc;
use crate::wlog;

const BLOCK: &str = "rusty_hammer_copy";
const SUFFIX: &str = ".crash.vmf";
const DELTA_SUFFIX: &str = ".crash.delta";
/// Edits have settled when nothing changed for this long.
const SETTLE: Duration = Duration::from_millis(2000);
/// Work that never pauses (a long stroke) is still written this often.
const AT_LEAST: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(2);
/// The next write of the whole map waits this many times as long as the last one took, a minute at most.
const SPACING: u32 = 50;
const SPACING_MAX: Duration = Duration::from_secs(60);

/// What differs from the map's file, as the main thread saw it last.
pub struct Snapshot {
    seq: u64,
    taken: Instant,
    doc_path: PathBuf,
    disk: Option<doc::Stamp>,
    file: PathBuf,
    changes: Vec<(u64, Option<doc::Ent>)>,
    solids: Vec<doc::SolidState>,
    world: Vec<(String, String)>,
}

impl Snapshot {
    fn count(&self) -> usize {
        self.changes.len() + self.solids.len() + self.world.len()
    }
}

/// The whole map as text, rendered by the main thread when the copy cannot be rebuilt from the file
/// (another program changed it under the open editor).
struct Full {
    seq: u64,
    text: String,
    base_hash: u64,
}

struct Shared {
    snap: Option<Arc<Snapshot>>,
    seq: u64,
    /// The newest snapshot on disk, as changes and as a whole map. Nothing older is ever written over either.
    written: u64,
    written_full: u64,
    /// Content hash of the map's file as the document read it; reading the file again for every write
    /// would make the write cost what the map weighs.
    base: Option<(PathBuf, doc::Stamp, u64)>,
    /// Bumped when the copy stops being wanted (saved, thrown away, another map): a write begun before
    /// that is not put in place.
    epoch: u64,
    /// This editor's copy on disk or about to be.
    own: Option<PathBuf>,
    /// The owner threw the changes away; no copy until another document is installed.
    muted: bool,
    full: Option<Full>,
}

static STATE: Mutex<Shared> = Mutex::new(Shared { snap: None, seq: 0, written: 0, written_full: 0, base: None, epoch: 0, own: None, muted: false, full: None });
static WANT_FULL: AtomicU64 = AtomicU64::new(0);
static WRITTEN_AT: Mutex<Option<Instant>> = Mutex::new(None);
static DIR: OnceLock<PathBuf> = OnceLock::new();
static SESSION: OnceLock<String> = OnceLock::new();
/// Held open without sharing for the life of the process: another editor that cannot open it knows this
/// one is running and leaves its copy alone.
static ALIVE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Shared> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn session() -> &'static str {
    SESSION.get_or_init(|| {
        let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        format!("{:x}-{:x}", std::process::id(), ms)
    })
}

/// Where the copies go unless [`init`] was given another folder.
pub fn default_dir() -> PathBuf {
    std::env::var_os("WF_AUTOSAVE_DIR").map(PathBuf::from).unwrap_or_else(|| crate::catalog::cache_dir().join("autosave"))
}

fn dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(default_dir)
}

fn alive_file(session: &str) -> PathBuf {
    dir().join(format!("{session}.alive"))
}

pub fn init(dir: PathBuf) {
    let _ = std::fs::create_dir_all(&dir);
    let _ = DIR.set(dir);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    match o.open(alive_file(session())) {
        Ok(f) => *ALIVE.lock().unwrap() = Some(f),
        Err(e) => wlog!("копия несохранённой работы: отметка сеанса не создана: {e}"),
    }
    crate::bg::spawn(worker);
}

/// A clean end of the process.
pub fn end_session() {
    *ALIVE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = std::fs::remove_file(alive_file(session()));
}

fn running(session: &str) -> bool {
    match std::fs::File::open(alive_file(session)) {
        // nobody holds it: that editor is gone and so is the need for its mark
        Ok(_) => {
            let _ = std::fs::remove_file(alive_file(session));
            false
        }
        Err(e) => e.raw_os_error() == Some(32),
    }
}

fn key(doc_path: &Path) -> String {
    let stem = doc_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    crate::catalog::copy_key(&stem, doc_path)
}

/// Where this editor keeps the copy of `doc_path`.
pub fn file_for(doc_path: &Path) -> PathBuf {
    dir().join(format!("{}.{}{SUFFIX}", key(doc_path), session()))
}

/// The changes-only file that goes with a copy.
fn delta_of(copy: &Path) -> PathBuf {
    copy.with_extension("delta")
}

/// Both files of a copy.
pub fn remove(copy: &Path) {
    let _ = std::fs::remove_file(copy);
    let _ = std::fs::remove_file(delta_of(copy));
}

/// One set-aside copy per map, whichever editor made it.
fn discarded_file(copy: &Path) -> PathBuf {
    let name = copy.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let map = name.strip_suffix(SUFFIX).and_then(|n| n.rsplit_once('.')).map(|(map, _)| map).unwrap_or(name.trim_end_matches(".vmf"));
    copy.with_file_name(format!("{map}.discarded.vmf"))
}

/// The owner does not want this copy back: kept aside, never offered again.
pub fn set_aside(copy: &Path) -> PathBuf {
    let to = discarded_file(copy);
    remove(&to);
    let _ = std::fs::rename(copy, &to);
    let _ = std::fs::rename(delta_of(copy), delta_of(&to));
    if to.exists() { to } else { delta_of(&to) }
}

/// The main thread's view of the unsaved changes; the copy follows it. Returns the copy's file.
pub fn snapshot(d: &doc::Doc) -> PathBuf {
    let file = file_for(&d.path);
    let mut st = state();
    if st.muted {
        return file;
    }
    let changes = d.changed_ids().into_iter().map(|id| (id, d.get(id).cloned())).collect();
    st.seq += 1;
    // the document moved to another file: the copy made for the old one says nothing about this one
    if let Some(old) = st.own.replace(file.clone()).filter(|o| *o != file) {
        remove(&old);
    }
    st.snap = Some(Arc::new(Snapshot { seq: st.seq, taken: Instant::now(), doc_path: d.path.clone(), disk: d.disk, file: file.clone(), changes, solids: d.solid_states(), world: d.world_changes() }));
    file
}

pub enum Clear {
    /// Nothing is unsaved any more: the copy goes.
    Saved,
    /// The owner threw the changes away: the copy is set aside, and no new one is made of this document.
    Discarded,
    /// Another document takes the place of this one; a copy already written stays for the next start.
    Replaced,
}

pub fn clear(how: Clear) {
    let mut st = state();
    st.epoch += 1;
    st.snap = None;
    st.full = None;
    let own = st.own.take();
    match how {
        Clear::Saved => {
            if let Some(f) = own {
                if f.exists() || delta_of(&f).exists() {
                    remove(&f);
                    wlog!("копия несохранённой работы убрана, в ней больше нет нужды: {}", f.display());
                }
            }
        }
        Clear::Discarded => {
            st.muted = true;
            if let Some(f) = own {
                if f.exists() || delta_of(&f).exists() {
                    wlog!("копия несохранённой работы отложена: {}", set_aside(&f).display());
                }
            }
        }
        Clear::Replaced => st.muted = false,
    }
}

/// The document goes on being edited after all.
pub fn unmute() {
    state().muted = false;
}

/// When the copy was last written, for the status line.
pub fn written_at() -> Option<Instant> {
    *WRITTEN_AT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The background thread could not rebuild the map from its file and asks for the whole text.
pub fn wants_full() -> bool {
    let want = WANT_FULL.load(Ordering::Relaxed);
    want != 0 && state().snap.as_ref().is_some_and(|s| s.seq == want)
}

pub fn give_full(d: &doc::Doc) {
    let text = d.render();
    let base_hash = d.base_hash();
    let mut st = state();
    if let Some(snap) = st.snap.clone() {
        if let Some(disk) = snap.disk {
            st.base = Some((snap.doc_path.clone(), disk, base_hash));
        }
        st.full = Some(Full { seq: snap.seq, text, base_hash });
    }
    WANT_FULL.store(0, Ordering::Relaxed);
}

pub fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn nanos(t: SystemTime) -> u128 {
    t.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
}

fn ident_block(snap: &Snapshot, base_hash: u64, nl: &str) -> String {
    let (size, mtime) = snap.disk.map(|(s, t)| (s, nanos(t))).unwrap_or((0, 0));
    let mut kv = vec![
        ("session".to_string(), session().to_string()),
        ("map".to_string(), snap.doc_path.display().to_string()),
        ("base_size".to_string(), size.to_string()),
        ("base_mtime_ns".to_string(), mtime.to_string()),
        ("base_hash".to_string(), format!("{base_hash:016x}")),
        ("changes".to_string(), snap.count().to_string()),
        ("seq".to_string(), snap.seq.to_string()),
    ];
    for (k, v) in &snap.world {
        kv.push((format!("world {k}"), v.clone()));
    }
    let mut out = format!("{BLOCK}{nl}{{{nl}");
    for (k, v) in kv {
        out.push_str(&format!("\t\"{k}\" \"{v}\"{nl}"));
    }
    out.push_str(&format!("}}{nl}"));
    out
}

/// The map's file plus the snapshot, as the text of the copy. Fails when the file is no longer the one the
/// changes were made against.
fn build(snap: &Snapshot) -> Result<String, String> {
    let name = snap.doc_path.display();
    let disk = snap.disk.ok_or_else(|| format!("{name}: неизвестно, каким файл был при открытии"))?;
    if doc::stamp(&snap.doc_path) != Some(disk) {
        return Err(format!("{name} изменён на диске после открытия"));
    }
    let text = std::fs::read_to_string(&snap.doc_path).map_err(|e| format!("{name}: {e}"))?;
    if doc::stamp(&snap.doc_path) != Some(disk) {
        return Err(format!("{name} изменён на диске после открытия"));
    }
    let base_hash = fnv64(text.as_bytes());
    state().base = Some((snap.doc_path.clone(), disk, base_hash));
    let mut d = doc::Doc::from_text(snap.doc_path.clone(), text)?;
    apply(&mut d, &snap.changes, &snap.solids, &snap.world)?;
    Ok(with_ident(d.render(), snap, base_hash, d.line_break()))
}

fn apply(d: &mut doc::Doc, changes: &[(u64, Option<doc::Ent>)], solids: &[doc::SolidState], world: &[(String, String)]) -> Result<(), String> {
    for (id, e) in changes {
        d.put(*id, e.clone())?;
    }
    d.restore_solids(solids)?;
    for (k, v) in world {
        d.set_world_key(k, Some(v.clone()))?;
    }
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Owner {
    World,
    Entity(u64),
    New { id: u64, kv: Vec<(String, String)>, conn: String },
}

/// The changes alone, with the base they were made against.
#[derive(serde::Serialize, serde::Deserialize)]
struct Delta {
    session: String,
    map: String,
    base_size: u64,
    base_mtime_ns: String,
    base_hash: String,
    seq: u64,
    /// Things by id: keyvalues and child blocks, or nothing for a removed one.
    changes: Vec<(u64, Option<(Vec<(String, String)>, String)>)>,
    solids: Vec<(u64, Option<String>, Owner)>,
    world: Vec<(String, String)>,
}

impl Delta {
    fn ident(&self) -> Ident {
        Ident { base_size: self.base_size, base_hash: u64::from_str_radix(&self.base_hash, 16).unwrap_or(0), changes: self.changes.len() + self.solids.len() + self.world.len(), seq: self.seq, world: self.world.clone() }
    }

    fn apply(self, d: &mut doc::Doc) -> Result<(), String> {
        let changes: Vec<(u64, Option<doc::Ent>)> = self.changes.into_iter().map(|(id, e)| (id, e.map(|(kv, subs)| doc::Ent { kv, subs }))).collect();
        let solids: Vec<doc::SolidState> = self
            .solids
            .into_iter()
            .map(|(id, text, o)| {
                let owner = match o {
                    Owner::World => doc::SolidOwner::World,
                    Owner::Entity(e) => doc::SolidOwner::Entity(e),
                    Owner::New { id, kv, conn } => doc::SolidOwner::New { id, kv, conn },
                };
                (id, text, owner)
            })
            .collect();
        apply(d, &changes, &solids, &self.world)
    }
}

/// Content hash of the file the snapshot's changes were made against, read once per state of the file.
fn base_hash(snap: &Snapshot) -> Result<u64, String> {
    let name = snap.doc_path.display();
    let disk = snap.disk.ok_or_else(|| format!("{name}: неизвестно, каким файл был при открытии"))?;
    if let Some((_, _, h)) = state().base.as_ref().filter(|(p, s, _)| *p == snap.doc_path && *s == disk) {
        return Ok(*h);
    }
    if doc::stamp(&snap.doc_path) != Some(disk) {
        return Err(format!("{name} изменён на диске после открытия"));
    }
    let bytes = std::fs::read(&snap.doc_path).map_err(|e| format!("{name}: {e}"))?;
    if doc::stamp(&snap.doc_path) != Some(disk) {
        return Err(format!("{name} изменён на диске после открытия"));
    }
    let h = fnv64(&bytes);
    state().base = Some((snap.doc_path.clone(), disk, h));
    Ok(h)
}

/// The snapshot as the text of the changes-only file.
fn delta_text(snap: &Snapshot) -> Result<String, String> {
    let (size, mtime) = snap.disk.map(|(s, t)| (s, nanos(t))).unwrap_or((0, 0));
    let d = Delta {
        session: session().to_string(),
        map: snap.doc_path.display().to_string(),
        base_size: size,
        base_mtime_ns: mtime.to_string(),
        base_hash: format!("{:016x}", base_hash(snap)?),
        seq: snap.seq,
        changes: snap.changes.iter().map(|(id, e)| (*id, e.as_ref().map(|e| (e.kv.clone(), e.subs.clone())))).collect(),
        solids: snap
            .solids
            .iter()
            .map(|(id, text, o)| {
                let owner = match o {
                    doc::SolidOwner::World => Owner::World,
                    doc::SolidOwner::Entity(e) => Owner::Entity(*e),
                    doc::SolidOwner::New { id, kv, conn } => Owner::New { id: *id, kv: kv.clone(), conn: conn.clone() },
                };
                (*id, text.clone(), owner)
            })
            .collect(),
        world: snap.world.clone(),
    };
    serde_json::to_string(&d).map_err(|e| e.to_string())
}

fn with_ident(mut text: String, snap: &Snapshot, base_hash: u64, nl: &str) -> String {
    if !text.ends_with('\n') {
        text.push_str(nl);
    }
    text.push_str(&ident_block(snap, base_hash, nl));
    text
}

/// Writes one file of the copy (the whole map when `full`, else the changes) beside its final name and
/// puts it in place with one rename, unless the copy stopped being wanted or a newer one got there
/// meanwhile. `who` keeps two writers' temporary files apart.
fn publish(snap: &Snapshot, epoch: u64, text: &str, who: &str, full: bool) -> Result<bool, String> {
    use std::io::Write;
    let to = if full { snap.file.clone() } else { delta_of(&snap.file) };
    let tmp = to.with_extension(format!("{}.tmp-{who}", if full { "vmf" } else { "delta" }));
    let name = tmp.display().to_string();
    if let Some(d) = to.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut f = std::fs::File::create(&tmp).map_err(|e| format!("{name}: {e}"))?;
    let r = f.write_all(text.as_bytes()).and_then(|_| f.sync_data());
    drop(f);
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{name}: {e}"));
    }
    let mut st = state();
    if st.epoch != epoch || snap.seq <= if full { st.written_full } else { st.written } {
        let _ = std::fs::remove_file(&tmp);
        return Ok(false);
    }
    std::fs::rename(&tmp, &to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", to.display())
    })?;
    if full {
        st.written_full = snap.seq;
    } else {
        st.written = snap.seq;
    }
    drop(st);
    if !full {
        *WRITTEN_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }
    Ok(true)
}

/// The editor is going down (panic, lost graphics device): write what the last snapshot holds, now.
/// True when the copy on disk holds the work as it is now.
pub fn write_now(why: &str) -> bool {
    let (snap, epoch, written) = {
        let st = state();
        (st.snap.clone(), st.epoch, st.written)
    };
    let Some(snap) = snap else { return false };
    if snap.seq <= written {
        wlog!("{why}: несохранённая работа уже в копии {}", snap.file.display());
        return true;
    }
    match delta_text(&snap).and_then(|t| publish(&snap, epoch, &t, "c", false)) {
        Ok(_) => {
            wlog!("{why}: несохранённая работа записана в копию {} ({} изменений)", snap.file.display(), snap.count());
            true
        }
        Err(e) => {
            wlog!("{why}: копия несохранённой работы НЕ записана: {e}");
            false
        }
    }
}

fn worker() {
    let mut last = Instant::now();
    let mut last_full = Instant::now();
    // a big map is a big file: the whole of it is rewritten less often, in proportion to what one write costs
    let mut spacing = Duration::ZERO;
    let mut retry: Option<(u64, Instant)> = None;
    let mut said: u64 = 0;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let (snap, epoch, written, written_full, given) = {
            let mut st = state();
            let Some(snap) = st.snap.clone() else { continue };
            let given = if st.full.as_ref().is_some_and(|f| f.seq == snap.seq) { st.full.take() } else { None };
            (snap, st.epoch, st.written, st.written_full, given)
        };
        let mut failed = |e: String, retry: &mut Option<(u64, Instant)>| {
            // the file may be held for a moment by a save or another program: try again, and ask the main
            // thread for the whole text in case it does not come back
            *retry = Some((snap.seq, Instant::now() + RETRY));
            WANT_FULL.store(snap.seq, Ordering::Relaxed);
            if said != snap.seq {
                said = snap.seq;
                wlog!("копия несохранённой работы пока не записана: {e}");
            }
        };
        let held = retry.is_some_and(|(seq, at)| seq == snap.seq && Instant::now() < at);
        let mut have = written;
        if snap.seq > written && !held && (snap.taken.elapsed() >= SETTLE || last.elapsed() >= AT_LEAST) {
            let t0 = Instant::now();
            match delta_text(&snap).and_then(|t| publish(&snap, epoch, &t, "w", false)) {
                Ok(true) => {
                    last = Instant::now();
                    have = snap.seq;
                    wlog!("несохранённая работа записана в копию: {} ({} изменений, {} мс)", delta_of(&snap.file).display(), snap.count(), t0.elapsed().as_millis());
                }
                Ok(false) => {}
                Err(e) => failed(e, &mut retry),
            }
        }
        if snap.seq <= written_full {
            continue;
        }
        // the whole map follows the changes already on disk, unless the main thread rendered it itself
        if given.is_none() && (have < snap.seq || held || last_full.elapsed() < spacing) {
            continue;
        }
        let t0 = Instant::now();
        let text = match given {
            Some(f) => Ok(with_ident(f.text, &snap, f.base_hash, "\n")),
            None => build(&snap),
        };
        match text.and_then(|t| publish(&snap, epoch, &t, "f", true)) {
            Ok(true) => {
                last_full = Instant::now();
                spacing = (t0.elapsed() * SPACING).min(SPACING_MAX);
                wlog!("карта с несохранённой работой записана целиком: {} ({} мс)", snap.file.display(), t0.elapsed().as_millis());
            }
            Ok(false) => {}
            Err(e) => failed(e, &mut retry),
        }
    }
}
/// What a copy says about itself.
pub struct Ident {
    pub base_size: u64,
    pub base_hash: u64,
    pub changes: usize,
    /// Which snapshot of its session it holds; of the two files of one copy the higher is the newer.
    pub seq: u64,
    pub world: Vec<(String, String)>,
}

/// The map text of a copy without its own block, and what the block said.
pub fn split(text: &str) -> (&str, Option<Ident>) {
    let Some(at) = text.rfind(BLOCK) else { return (text, None) };
    let rest = &text[at + BLOCK.len()..];
    if !(at == 0 || text.as_bytes()[at - 1] == b'\n') || !rest.trim_start().starts_with('{') {
        return (text, None);
    }
    let mut id = Ident { base_size: 0, base_hash: 0, changes: 0, seq: 0, world: Vec::new() };
    let (mut size, mut hash) = (false, false);
    for line in rest.lines() {
        let p: Vec<&str> = line.split('"').collect();
        if p.len() < 5 {
            continue;
        }
        match p[1] {
            "base_size" => {
                id.base_size = p[3].parse().unwrap_or(0);
                size = true;
            }
            "base_hash" => {
                id.base_hash = u64::from_str_radix(p[3], 16).unwrap_or(0);
                hash = true;
            }
            "changes" => id.changes = p[3].parse().unwrap_or(0),
            "seq" => id.seq = p[3].parse().unwrap_or(0),
            k => {
                if let Some(k) = k.strip_prefix("world ") {
                    id.world.push((k.to_string(), p[3].to_string()));
                }
            }
        }
    }
    (&text[..at], (size && hash).then_some(id))
}

pub struct Found {
    /// The whole-map file of the copy; it may not exist when only the changes got written.
    pub file: PathBuf,
    pub modified: SystemTime,
    /// Written by a build that kept one unnamed copy per map and said nothing about its base.
    pub legacy: bool,
}

/// Copies of `doc_path` left by editors that are no longer running, newest first.
pub fn find(doc_path: &Path, legacy_names: &[String]) -> Vec<Found> {
    let prefix = format!("{}.", key(doc_path));
    let mut out: Vec<Found> = Vec::new();
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
        let own = name.strip_prefix(&prefix).and_then(|n| n.strip_suffix(SUFFIX).or_else(|| n.strip_suffix(DELTA_SUFFIX)));
        if let Some(s) = own {
            if s == session() || running(s) {
                continue;
            }
            let file = dir().join(format!("{prefix}{s}{SUFFIX}"));
            match out.iter_mut().find(|f| f.file == file) {
                Some(f) => f.modified = f.modified.max(modified),
                None => out.push(Found { file, modified, legacy: false }),
            }
        } else if legacy_names.iter().any(|l| *l == name) {
            out.push(Found { file: e.path(), modified, legacy: true });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

pub enum Kept {
    /// Made against the map as it is on disk: the map with the copy's changes, and what the copy said.
    Same(Box<doc::Doc>, Ident),
    /// Made against another state of the map, or saying nothing about it (`marked` false).
    Other { said: usize, marked: bool },
    Unreadable,
}

/// Reads a found copy against the map as the open document read it.
pub fn load(copy: &Path, base: &doc::Doc) -> Kept {
    let (size, hash) = (base.source().len() as u64, base.base_hash());
    let fits = |i: &Ident| i.base_size == size && i.base_hash == hash;
    let delta: Option<Delta> = std::fs::read_to_string(delta_of(copy)).ok().and_then(|t| serde_json::from_str(&t).ok());
    let full = std::fs::read_to_string(copy).ok();
    let full_id = full.as_deref().and_then(|t| split(t).1);
    let delta_id = delta.as_ref().map(Delta::ident);
    let said = delta_id.as_ref().or(full_id.as_ref()).map(|i| i.changes);
    // of the two files the changes are written first and oftener
    if let Some((d, id)) = delta.zip(delta_id).filter(|(_, i)| fits(i) && full_id.as_ref().is_none_or(|f| !fits(f) || f.seq <= i.seq)) {
        let made = doc::Doc::from_text(copy.to_path_buf(), base.source().to_string()).and_then(|mut m| d.apply(&mut m).map(|_| m));
        match made {
            Ok(m) => return Kept::Same(Box::new(m), id),
            Err(e) => wlog!("копия несохранённой работы {}: {e}", delta_of(copy).display()),
        }
    }
    if let (Some(text), Some(id)) = (full.as_deref(), full_id) {
        if fits(&id) {
            return match doc::Doc::from_text(copy.to_path_buf(), split(text).0.to_string()) {
                Ok(m) => Kept::Same(Box::new(m), id),
                Err(_) => Kept::Unreadable,
            };
        }
    }
    match said {
        Some(said) => Kept::Other { said, marked: true },
        None if full.is_some() => Kept::Other { said: 0, marked: false },
        None => Kept::Unreadable,
    }
}

/// The text of a copy as a map of its own. Without its whole-map file the changes are laid over `now`, the
/// map as it is today.
pub fn separate_text(copy: &Path, now: &str) -> Result<String, String> {
    if let Ok(text) = std::fs::read_to_string(copy) {
        return Ok(split(&text).0.to_string());
    }
    let name = delta_of(copy);
    let text = std::fs::read_to_string(&name).map_err(|e| format!("{}: {e}", name.display()))?;
    let d: Delta = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", name.display()))?;
    let mut m = doc::Doc::from_text(copy.to_path_buf(), now.to_string())?;
    d.apply(&mut m)?;
    Ok(m.render())
}

/// The restored copy becomes this editor's own: the work stays on disk until the next write replaces it.
pub fn adopt(file: &Path, doc_path: &Path) {
    let own = file_for(doc_path);
    let mut st = state();
    let full = std::fs::rename(file, &own).is_ok();
    let delta = std::fs::rename(delta_of(file), delta_of(&own)).is_ok();
    if full || delta {
        st.own = Some(own);
    }
}
/// The folder the copies live in; other kept work of this editor goes beside it.
pub fn data_dir() -> PathBuf {
    dir()
}

/// A file name for `doc_path` that two maps of the same name in different folders do not share.
pub fn key_of(doc_path: &Path) -> String {
    key(doc_path)
}

/// The whole map with its unsaved changes, in the copy's format: [`load`] reads it back against the map's
/// file, and only while that file is still the one the changes were made against.
pub fn park(d: &doc::Doc, to: &Path) -> Result<(), String> {
    let nl = d.line_break();
    let snap = Snapshot {
        seq: 1,
        taken: Instant::now(),
        doc_path: d.path.clone(),
        disk: d.disk,
        file: to.to_path_buf(),
        changes: d.changed_ids().into_iter().map(|id| (id, None)).collect(),
        solids: Vec::new(),
        world: d.world_changes(),
    };
    let text = with_ident(d.render(), &snap, d.base_hash(), nl);
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = to.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", to.display())
    })
}

/// A free name beside the map for a copy opened as a map of its own.
pub fn separate_name(doc_path: &Path) -> PathBuf {
    let stem = doc_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    let dir = doc_path.parent().map(Path::to_path_buf).unwrap_or_default();
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem}_copy.vmf") } else { format!("{stem}_copy{n}.vmf") }))
        .find(|p| !p.exists())
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"sky_a\"\n}\nentity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"0 0 0\"\n}\n";

    fn snap(path: PathBuf, d: &doc::Doc) -> Snapshot {
        let changes = d.changed_ids().into_iter().map(|id| (id, d.get(id).cloned())).collect();
        Snapshot { seq: 1, taken: Instant::now(), doc_path: path.clone(), disk: doc::stamp(&path), file: path.with_extension("crash.vmf"), changes, solids: d.solid_states(), world: d.world_changes() }
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh-crashcopy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("m.vmf")
    }

    #[test]
    fn copy_carries_changes_and_its_base() {
        let p = temp("base");
        std::fs::write(&p, MAP).unwrap();
        let mut d = doc::Doc::from_text(p.clone(), MAP.to_string()).unwrap();
        let mut e = d.get(5).unwrap().clone();
        e.set("origin", "8 0 0");
        d.put(5, Some(e)).unwrap();
        d.set_world_key("skyname", Some("sky_b".into())).unwrap();
        let s = snap(p.clone(), &d);
        assert_eq!(s.count(), 2);
        let text = build(&s).unwrap();
        let (body, id) = split(&text);
        let id = id.unwrap();
        assert_eq!(body, d.render());
        assert_eq!((id.base_size, id.base_hash, id.changes), (MAP.len() as u64, fnv64(MAP.as_bytes()), 2));
        assert_eq!(id.base_hash, doc::Doc::from_text(p.clone(), MAP.to_string()).unwrap().base_hash());
        assert_eq!(id.world, vec![("skyname".to_string(), "sky_b".to_string())]);
        // the copy still reads as a map
        assert!(doc::Doc::from_text(p.clone(), text).is_ok());
        // the changes alone give the same map back
        let delta: Delta = serde_json::from_str(&delta_text(&s).unwrap()).unwrap();
        assert_eq!((delta.ident().base_hash, delta.ident().changes), (id.base_hash, 2));
        let mut again = doc::Doc::from_text(p, MAP.to_string()).unwrap();
        delta.apply(&mut again).unwrap();
        assert_eq!(again.render(), d.render());
    }

    #[test]
    fn changes_alone_answer_for_the_copy() {
        let p = temp("delta");
        std::fs::write(&p, MAP).unwrap();
        let base = doc::Doc::from_text(p.clone(), MAP.to_string()).unwrap();
        let mut d = doc::Doc::from_text(p.clone(), MAP.to_string()).unwrap();
        d.put(5, None).unwrap();
        let s = snap(p.clone(), &d);
        let copy = p.with_extension("crash.vmf");
        std::fs::write(delta_of(&copy), delta_text(&s).unwrap()).unwrap();
        match load(&copy, &base) {
            Kept::Same(m, id) => assert_eq!((m.render(), id.changes), (d.render(), 1)),
            _ => panic!("the changes were made against this map"),
        }
        // the map moved on: nothing to lay the changes over, but they still open as a map of their own
        let other = MAP.replace("sky_a", "sky_other");
        let moved = doc::Doc::from_text(p.clone(), other.clone()).unwrap();
        assert!(matches!(load(&copy, &moved), Kept::Other { said: 1, marked: true }));
        let own = separate_text(&copy, &other).unwrap();
        assert!(own.contains("sky_other") && !own.contains("prop_static"));
    }

    #[test]
    fn no_copy_from_a_file_changed_since() {
        let p = temp("moved");
        std::fs::write(&p, MAP).unwrap();
        let mut d = doc::Doc::from_text(p.clone(), MAP.to_string()).unwrap();
        d.put(5, None).unwrap();
        let s = snap(p.clone(), &d);
        std::fs::write(&p, MAP.replace("sky_a", "sky_other")).unwrap();
        assert!(build(&s).is_err());
    }

    #[test]
    fn a_map_without_the_block_is_not_a_copy() {
        assert!(split(MAP).1.is_none());
        assert_eq!(split(MAP).0, MAP);
    }
}
