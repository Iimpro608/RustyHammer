//! Unsaved work that outlives the editor: a copy of the map with the unsaved changes, kept in the data
//! folder while the map has any and offered back on the next start.
//!
//! The main thread only hands over a snapshot of what differs from the file. A background thread rebuilds
//! the map from the file plus that snapshot and writes it once the edits have settled, so a hang or a kill
//! a few seconds after an edit loses nothing. A panic and a lost graphics device write the same snapshot
//! on the spot.
//!
//! One file per running editor, `<map>.<session>.crash.vmf`. Its last block says which file, of which size
//! and content, the changes were made against: a copy is put back over the map only when the map on disk
//! is still that file. An editor never touches the copy of another one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use crate::doc;
use crate::wlog;

const BLOCK: &str = "rusty_hammer_copy";
const SUFFIX: &str = ".crash.vmf";
/// Edits have settled when nothing changed for this long.
const SETTLE: Duration = Duration::from_millis(2000);
/// Work that never pauses (a long stroke) is still written this often.
const AT_LEAST: Duration = Duration::from_secs(30);
const RETRY: Duration = Duration::from_secs(2);
/// The next write waits this many times as long as the last one took, a minute at most.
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
    /// The newest snapshot on disk. Nothing older is ever written over it.
    written: u64,
    /// Bumped when the copy stops being wanted (saved, thrown away, another map): a write begun before
    /// that is not put in place.
    epoch: u64,
    /// This editor's copy on disk or about to be.
    own: Option<PathBuf>,
    /// The owner threw the changes away; no copy until another document is installed.
    muted: bool,
    full: Option<Full>,
}

static STATE: Mutex<Shared> = Mutex::new(Shared { snap: None, seq: 0, written: 0, epoch: 0, own: None, muted: false, full: None });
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

fn dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(|| crate::catalog::cache_dir().join("autosave"))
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

/// One set-aside copy per map, whichever editor made it.
fn discarded_file(copy: &Path) -> PathBuf {
    let name = copy.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let map = name.strip_suffix(SUFFIX).and_then(|n| n.rsplit_once('.')).map(|(map, _)| map).unwrap_or(name.trim_end_matches(".vmf"));
    copy.with_file_name(format!("{map}.discarded.vmf"))
}

/// The owner does not want this copy back: kept aside, never offered again.
pub fn set_aside(copy: &Path) -> PathBuf {
    let to = discarded_file(copy);
    let _ = std::fs::rename(copy, &to);
    to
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
        let _ = std::fs::remove_file(old);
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
                if std::fs::remove_file(&f).is_ok() {
                    wlog!("копия несохранённой работы убрана, в ней больше нет нужды: {}", f.display());
                }
            }
        }
        Clear::Discarded => {
            st.muted = true;
            if let Some(f) = own {
                if f.exists() {
                    let to = discarded_file(&f);
                    match std::fs::rename(&f, &to) {
                        Ok(()) => wlog!("копия несохранённой работы отложена: {}", to.display()),
                        Err(e) => wlog!("копия несохранённой работы {}: {e}", f.display()),
                    }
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
    if let Some(seq) = st.snap.as_ref().map(|s| s.seq) {
        st.full = Some(Full { seq, text, base_hash });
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
    let mut d = doc::Doc::from_text(snap.doc_path.clone(), text)?;
    for (id, e) in &snap.changes {
        d.put(*id, e.clone())?;
    }
    d.restore_solids(&snap.solids)?;
    for (k, v) in &snap.world {
        d.set_world_key(k, Some(v.clone()))?;
    }
    Ok(with_ident(d.render(), snap, base_hash, d.line_break()))
}

fn with_ident(mut text: String, snap: &Snapshot, base_hash: u64, nl: &str) -> String {
    if !text.ends_with('\n') {
        text.push_str(nl);
    }
    text.push_str(&ident_block(snap, base_hash, nl));
    text
}

/// Writes the copy beside its final name and puts it in place with one rename, unless the copy stopped
/// being wanted or a newer one got there meanwhile. `who` keeps two writers' temporary files apart.
fn publish(snap: &Snapshot, epoch: u64, text: &str, who: &str) -> Result<bool, String> {
    use std::io::Write;
    let tmp = snap.file.with_extension(format!("vmf.tmp-{who}"));
    let name = tmp.display().to_string();
    if let Some(d) = snap.file.parent() {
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
    if st.epoch != epoch || snap.seq <= st.written {
        let _ = std::fs::remove_file(&tmp);
        return Ok(false);
    }
    std::fs::rename(&tmp, &snap.file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", snap.file.display())
    })?;
    st.written = snap.seq;
    drop(st);
    *WRITTEN_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    Ok(true)
}

/// The editor is going down (panic, lost graphics device): write what the last snapshot holds, now.
pub fn write_now(why: &str) {
    let (snap, epoch, written) = {
        let st = state();
        (st.snap.clone(), st.epoch, st.written)
    };
    let Some(snap) = snap else { return };
    if snap.seq <= written {
        wlog!("{why}: несохранённая работа уже в копии {}", snap.file.display());
        return;
    }
    match build(&snap).and_then(|t| publish(&snap, epoch, &t, "c")) {
        Ok(_) => wlog!("{why}: несохранённая работа записана в копию {} ({} изменений)", snap.file.display(), snap.count()),
        Err(e) => wlog!("{why}: копия несохранённой работы НЕ записана: {e}"),
    }
}

fn worker() {
    let mut last = Instant::now();
    // a big map is a big file: its copy is rewritten less often, in proportion to what one write costs
    let mut spacing = Duration::ZERO;
    let mut retry: Option<(u64, Instant)> = None;
    let mut said: u64 = 0;
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let (snap, epoch, full) = {
            let mut st = state();
            let Some(snap) = st.snap.clone() else { continue };
            if snap.seq <= st.written {
                continue;
            }
            let full = if st.full.as_ref().is_some_and(|f| f.seq == snap.seq) { st.full.take() } else { None };
            (snap, st.epoch, full)
        };
        if full.is_none() {
            let since = last.elapsed();
            if since < spacing || (snap.taken.elapsed() < SETTLE && since < AT_LEAST.max(spacing)) {
                continue;
            }
            if retry.is_some_and(|(seq, at)| seq == snap.seq && Instant::now() < at) {
                continue;
            }
        }
        let t0 = Instant::now();
        let text = match full {
            Some(f) => Ok(with_ident(f.text, &snap, f.base_hash, "\n")),
            None => build(&snap),
        };
        match text.and_then(|t| publish(&snap, epoch, &t, "w")) {
            Ok(true) => {
                last = Instant::now();
                spacing = (t0.elapsed() * SPACING).min(SPACING_MAX);
                wlog!("несохранённая работа записана в копию: {} ({} изменений, {} мс)", snap.file.display(), snap.count(), t0.elapsed().as_millis());
            }
            Ok(false) => {}
            Err(e) => {
                // the file may be held for a moment by a save or another program: try again, and ask the
                // main thread for the whole text in case it does not come back
                retry = Some((snap.seq, Instant::now() + RETRY));
                WANT_FULL.store(snap.seq, Ordering::Relaxed);
                if said != snap.seq {
                    said = snap.seq;
                    wlog!("копия несохранённой работы пока не записана: {e}");
                }
            }
        }
    }
}

/// What a copy says about itself.
pub struct Ident {
    pub base_size: u64,
    pub base_hash: u64,
    pub changes: usize,
    pub world: Vec<(String, String)>,
}

/// The map text of a copy without its own block, and what the block said.
pub fn split(text: &str) -> (&str, Option<Ident>) {
    let Some(at) = text.rfind(BLOCK) else { return (text, None) };
    let rest = &text[at + BLOCK.len()..];
    if !(at == 0 || text.as_bytes()[at - 1] == b'\n') || !rest.trim_start().starts_with('{') {
        return (text, None);
    }
    let mut id = Ident { base_size: 0, base_hash: 0, changes: 0, world: Vec::new() };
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
    pub file: PathBuf,
    pub modified: SystemTime,
    /// Written by a build that kept one unnamed copy per map and said nothing about its base.
    pub legacy: bool,
}

/// Copies of `doc_path` left by editors that are no longer running, newest first.
pub fn find(doc_path: &Path, legacy_names: &[String]) -> Vec<Found> {
    let prefix = format!("{}.", key(doc_path));
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
        if let Some(s) = name.strip_prefix(&prefix).and_then(|n| n.strip_suffix(SUFFIX)) {
            if s != session() && !running(s) {
                out.push(Found { file: e.path(), modified, legacy: false });
            }
        } else if legacy_names.iter().any(|l| *l == name) {
            out.push(Found { file: e.path(), modified, legacy: true });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

/// The restored copy becomes this editor's own: the work stays on disk until the next write replaces it.
pub fn adopt(file: &Path, doc_path: &Path) {
    let own = file_for(doc_path);
    let mut st = state();
    if std::fs::rename(file, &own).is_ok() {
        st.own = Some(own);
    }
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
        assert!(doc::Doc::from_text(p, text).is_ok());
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
