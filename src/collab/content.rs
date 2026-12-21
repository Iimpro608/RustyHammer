//! The map's shared content in the editor. Files things of the map need that this editor has and others may
//! not (anything but the game's own VPKs) are offered to the server and sent in the background; files on the
//! server's list that this editor lacks come into a pack of its library, «С сервера «…»», and the things that
//! use them are drawn again. See `STATUS_content.md`.
//!
//! Where a received file goes: the pack `server-<key>`, on for good, so it stays for every map. When this
//! editor has another file under the same path (an addon, a folder, the game), that one is left as it is and
//! the server's goes to `server-<key>-alt`, which is on only while connected to that server.
//!
//! Both ways many files are under way at once: the time a file costs is not one round trip to the server and
//! one frame of the editor, only its bytes. Files a map of this editor's own made (ground blends, imported
//! textures) are found in the content folders of its local maps too, not only in the open map's.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;
use serde::{Deserialize, Serialize};

use super::client::{Collab, Phase};
use super::proto::{self, ContentEntry, FileOffer, Mode, ToClient, ToServer};
use super::store;
use crate::assets::Lib;
use crate::content::library;
use crate::editor::{Editor, Ents};
use crate::ui::theme;
use crate::vfs::{Origin, Vfs};

/// Part frames from the reader thread, taken on the next frame, and their bytes.
static PARTS: Mutex<(Vec<Vec<u8>>, usize)> = Mutex::new((Vec::new(), 0));
const INDEX: &str = "shared.json";
const PARTS_DIR: &str = ".parts";
/// Bytes asked for ahead of what has come, over all files being fetched.
const AHEAD: u64 = 16 << 20;
/// Files fetched at once.
const FETCHING: usize = 32;
/// Bytes sent ahead of what the server said it has, over all files being sent.
const WINDOW: u64 = 8 << 20;
/// Files offered and not yet kept by the server. A server takes 64 coming from one connection and refuses the
/// rest («сначала дойдут…»).
const OFFERING: usize = 48;
const STALL: Duration = Duration::from_secs(30);
/// A file sent whole, or waiting for room in the window, that the server says nothing about this long is let go.
const SILENT: Duration = Duration::from_secs(120);
/// A listed file bigger than this is not fetched, whatever the server says.
const LOCAL_FILE: u64 = 1 << 30;
/// Bytes fetched in one session at most.
const LOCAL_TOTAL: u64 = 16 << 30;
/// Quiet after a change before what the map uses is looked at again.
const SETTLE: Duration = Duration::from_millis(600);
/// How long the list of other maps' content folders, and what is in them, is taken as it was.
const ROOTS_FOR: Duration = Duration::from_secs(30);
/// A file the server dropped while it came is offered again this many times on one connection.
const RETRIES: u8 = 2;
pub const LOADING_MAT: &str = "__loading_model";

/// A part frame from the server, straight from the connection's reader thread. More than asked for is
/// dropped; the download asks again when it stalls.
pub fn part_in(body: Vec<u8>) {
    let mut q = PARTS.lock().unwrap();
    if q.1 + body.len() <= 2 * AHEAD as usize {
        q.1 += body.len();
        q.0.push(body);
    }
}

fn clear_parts() {
    *PARTS.lock().unwrap() = (Vec::new(), 0);
}

/// The owner's list «Общее содержимое».
pub fn open_list(world: &mut World) {
    world.resource_mut::<Xfer>().open = true;
}

/// True when the active room already lists or has offered `rel` with bytes different from `bytes`.
pub fn path_taken_with_other_bytes(world: &World, rel: &str, bytes: &[u8]) -> bool {
    let Some(x) = world.get_resource::<Xfer>() else { return false };
    if !x.live {
        return false;
    }
    let key = crate::vfs::normalize(rel);
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let hash: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(e) = x.list.get(&key) {
        if e.refused.is_none() && e.hash != hash {
            return true;
        }
    }
    if let Some(h) = x.offered.get(&key) {
        if !h.is_empty() && *h != hash {
            return true;
        }
    }
    false
}

#[cfg(test)]
pub fn insert_test_entry(world: &mut World, path: &str, hash: &str) {
    let key = crate::vfs::normalize(path);
    let mut x = world.remove_resource::<Xfer>().unwrap_or_default();
    x.live = true;
    x.list.insert(
        key.clone(),
        ContentEntry { path: key, hash: hash.into(), bytes: 1, user: "test".into(), at: 0, refused: None, coming: false },
    );
    world.insert_resource(x);
}

pub fn add(app: &mut App) {
    app.init_resource::<Xfer>().add_systems(Update, drive.after(super::client::pump)).add_systems(bevy_egui::EguiPrimaryContextPass, ui);
}

/// What the pack beside the received files says of them: game path → hash and size.
#[derive(Default, Serialize, Deserialize)]
struct Index {
    files: BTreeMap<String, (String, u64)>,
}

/// A file the server has and this editor needs.
#[derive(Clone, Debug)]
struct Need {
    path: String,
    hash: String,
    bytes: u64,
    /// This editor has another file under the same path: the server's goes to the `-alt` pack.
    alt: bool,
    /// Still being sent to the server: waited for, not fetched yet.
    coming: bool,
    /// The same bytes in a content folder of another map of this editor: copied, not fetched.
    local: Option<PathBuf>,
}

struct Dl {
    hash: [u8; 32],
    hex: String,
    bytes: u64,
    have: u64,
    asked: u64,
    file: std::fs::File,
    part: PathBuf,
    sha: ring::digest::Context,
    targets: Vec<(String, bool)>,
    last: Instant,
}

struct Job {
    hash: String,
    rel: String,
    /// The file on disk when it is not read through the map's content (another map's folder).
    src: Option<PathBuf>,
    from: u64,
    /// Its size as offered.
    bytes: u64,
}

enum UpMsg {
    Job(Job),
    /// An answer about a file being sent: hash, bytes the server holds, and at the end whether it was kept.
    Ack(String, u64, Option<bool>),
}

#[derive(Default, Clone, Copy)]
struct UpProg {
    files: usize,
    done: usize,
    bytes: u64,
    sent: u64,
}

struct Up {
    tx: mpsc::Sender<UpMsg>,
    prog: Arc<Mutex<UpProg>>,
    /// Files the sender let go (unreadable, changed, the server went quiet): offered again later.
    fails: Mutex<mpsc::Receiver<String>>,
}

/// What things of the map use, by name.
#[derive(Clone, Default)]
struct Uses {
    models: Vec<String>,
    materials: Vec<String>,
    sounds: Vec<String>,
    sky: Option<String>,
}

#[derive(Default)]
struct Scan {
    offers: Vec<(FileOffer, Option<PathBuf>)>,
    missing: Vec<String>,
}

type Stamp = (String, String, u64, u64);

/// Content folders of this editor's other maps, read as one, for the files of the open map they hold.
struct Fallback {
    at: Instant,
    roots: Vec<PathBuf>,
    vfs: Option<Arc<Vfs>>,
}

type FallbackCell = Arc<Mutex<Option<Fallback>>>;

#[derive(Resource, Default)]
pub struct Xfer {
    live: bool,
    key: Option<String>,
    title: String,
    source: String,
    pub list: BTreeMap<String, ContentEntry>,
    listed: bool,
    redecide: bool,
    deciding: Option<Mutex<mpsc::Receiver<Vec<Need>>>>,
    queue: VecDeque<Vec<Need>>,
    /// Files on their way to the server that this editor will need.
    waits: HashSet<String>,
    dl: Vec<Dl>,
    pub dl_total: usize,
    pub dl_done: usize,
    failed: HashSet<String>,
    arrived: BTreeSet<String>,
    arrived_at: Option<Instant>,
    /// Models drawn as a «загружается…» box, and the things that use them.
    boxed: HashMap<String, Vec<u64>>,
    scan_key: Option<(u64, u64)>,
    changed_at: Option<Instant>,
    scanning: Option<Mutex<mpsc::Receiver<Scan>>>,
    /// Hash of a file this editor offered → its game path, where it is read from, its size.
    by_hash: HashMap<String, (String, Option<PathBuf>, u64)>,
    offered: HashMap<String, String>,
    /// Offers not sent yet: at most `OFFERING` files are under way at once.
    to_offer: VecDeque<FileOffer>,
    /// Offers sent and not answered yet, in order: the server answers each with one `Wanted`.
    asked: VecDeque<Vec<FileOffer>>,
    asked_at: Option<Instant>,
    /// Hashes the server wants from this editor and has not kept yet.
    sending: HashSet<String>,
    /// Paths the server refused for good on this connection (too big, taken, no room): not offered again.
    gave_up: HashSet<String>,
    retries: HashMap<String, u8>,
    told: HashSet<String>,
    up: Option<Up>,
    out: Option<mpsc::Sender<Vec<u8>>>,
    hashes: Arc<Mutex<HashMap<Stamp, (String, u64)>>>,
    /// Content folders of maps this editor sent to the server under `key`.
    sources: Vec<PathBuf>,
    /// This editor sent the server's map: everything the map uses is its to name as missing.
    sent_map_for: Option<String>,
    roots: Option<(Instant, Vec<PathBuf>)>,
    fallback: FallbackCell,
    pub open: bool,
    started: bool,
}

impl Xfer {
    fn send(&self, m: &ToServer) {
        if let Some(o) = &self.out {
            let _ = o.send(proto::encode_json(m));
        }
    }

    fn pack_id(&self, alt: bool) -> Option<String> {
        self.key.as_ref().map(|k| format!("server-{k}{}", if alt { "-alt" } else { "" }))
    }

    /// Files to fetch, those fetched, whether the list itself is still being looked at, and the bytes still to come.
    pub fn progress(&self) -> (usize, usize, bool, u64) {
        let left: u64 = self.queue.iter().filter_map(|g| g.first()).map(|n| n.bytes).sum::<u64>() + self.dl.iter().map(|d| d.bytes - d.have).sum::<u64>();
        (self.dl_total, self.dl_done, self.deciding.is_some(), left)
    }

    /// Files to send in all, those done, and the bytes still to go.
    pub fn sending(&self) -> (usize, usize, u64) {
        let p = self.up.as_ref().map(|u| *u.prog.lock().unwrap()).unwrap_or_default();
        let waiting = self.to_offer.iter().chain(self.asked.iter().flatten());
        let (n, b) = waiting.fold((0usize, 0u64), |(n, b), f| (n + 1, b + f.bytes));
        (p.files + n, p.done, p.bytes.saturating_sub(p.sent) + b)
    }

    fn ahead(&self) -> u64 {
        self.dl.iter().map(|d| d.asked.saturating_sub(d.have)).sum()
    }
}

/// Order of sending and fetching: what makes a thing look right comes first — a model's head (its box), its
/// other parts, materials, sounds, plain textures; normal, gloss and PBR maps and lower levels of detail last.
fn rank(path: &str) -> u8 {
    const SECOND: [&str; 14] = ["_normal", "_normalh", "_n", "_nrm", "_bump", "_mrao", "_pbr", "_spec", "_exponent", "_mask", "_rough", "_ao", "_height", "_detail"];
    if path.contains("/lod/") {
        return 6;
    }
    if path.ends_with(".mdl") {
        0
    } else if path.starts_with("models/") {
        1
    } else if path.ends_with(".vmt") {
        2
    } else if !path.ends_with(".vtf") {
        3
    } else if SECOND.iter().any(|s| path.trim_end_matches(".vtf").ends_with(s)) || path.contains("_normal") {
        5
    } else {
        4
    }
}

/// A content message from the server.
pub fn on_msg(world: &mut World, m: ToClient) {
    match m {
        ToClient::Contents { entries, full } => {
            let mut x = world.resource_mut::<Xfer>();
            if full {
                x.list.clear();
                x.listed = true;
            }
            for mut e in entries {
                if store::clean_path(&e.path).is_ok_and(|p| p == e.path) && (x.list.len() < store::MAX_ENTRIES || x.list.contains_key(&e.path)) {
                    // a time far out would not turn into a date
                    e.at = e.at.min(4_102_444_800);
                    if e.refused.is_some() {
                        // nobody sends it now (someone lacks it, its sender left): this editor offers its own copy again
                        let ours = x.offered.get(&e.path).filter(|h| !h.is_empty()).cloned();
                        if ours.is_some_and(|h| !x.sending.contains(&h)) && !x.gave_up.contains(&e.path) {
                            x.offered.remove(&e.path);
                        }
                    } else if !e.coming {
                        // listed anew: a fetch that failed before may go now
                        x.failed.remove(&e.hash);
                    }
                    x.list.insert(e.path.clone(), e);
                }
            }
            x.redecide = true;
            // a fresh list may make files this editor offered unnecessary, or show ones it can fill
            x.scan_key = None;
        }
        ToClient::Unshared { paths, by } => {
            let mut x = world.resource_mut::<Xfer>();
            for p in &paths {
                x.list.remove(p);
                x.offered.remove(p);
                x.waits.remove(p);
            }
            for g in x.queue.iter_mut() {
                g.retain(|n| !paths.contains(&n.path));
            }
            x.queue.retain(|g| !g.is_empty());
            x.to_offer.retain(|f| !paths.contains(&f.path));
            x.redecide = true;
            let by = plain(&by, 40);
            let n = paths.len();
            world.resource_mut::<Collab>().note(format!("{by} убрал(а) из общего содержимого карты: {}", if n == 1 { paths[0].clone() } else { format!("{n} файлов") }));
        }
        ToClient::Wanted { want, refused } => {
            let can = world.resource::<Collab>().role.can_edit();
            let mut notes = Vec::new();
            let mut x = world.resource_mut::<Xfer>();
            let batch = x.asked.pop_front().unwrap_or_default();
            x.asked_at = (!x.asked.is_empty()).then(Instant::now);
            for r in refused {
                // the server's room for files coming from one editor is full: offered again when some are in
                if r.why == "busy" {
                    if let Some(f) = batch.iter().find(|f| f.path == r.path) {
                        x.to_offer.push_front(f.clone());
                        continue;
                    }
                }
                x.gave_up.insert(r.path.clone());
                notes.push(format!("Не передано: {}", plain(&r.text, 300)));
            }
            // only files this editor offered on this connection, and only while it may add
            if can && x.up.is_some() {
                let mut jobs = Vec::new();
                for w in want {
                    if x.sending.contains(&w.hash) || !x.offered.values().any(|h| *h == w.hash) {
                        continue;
                    }
                    let Some((rel, src, bytes)) = x.by_hash.get(&w.hash).cloned() else { continue };
                    if w.from < bytes {
                        jobs.push(Job { hash: w.hash, rel, src, from: w.from, bytes });
                    }
                }
                let x = &mut *x;
                let up = x.up.as_ref().unwrap();
                for j in jobs {
                    let hash = j.hash.clone();
                    {
                        let mut p = up.prog.lock().unwrap();
                        p.files += 1;
                        p.bytes += j.bytes - j.from;
                    }
                    if up.tx.send(UpMsg::Job(j)).is_ok() {
                        x.sending.insert(hash);
                    }
                }
            }
            drop(x);
            let mut c = world.resource_mut::<Collab>();
            for n in notes {
                c.note(n);
            }
        }
        ToClient::Got { hash, have } => {
            if let Some(up) = &world.resource::<Xfer>().up {
                let _ = up.tx.send(UpMsg::Ack(hash, have, None));
            }
        }
        ToClient::Stored { hash, ok, text } => {
            let mut x = world.resource_mut::<Xfer>();
            if let Some(up) = &x.up {
                let _ = up.tx.send(UpMsg::Ack(hash.clone(), u64::MAX, Some(ok)));
            }
            x.sending.remove(&hash);
            if !ok {
                again(&mut x, &hash);
                let text = plain(&text, 300);
                world.resource_mut::<Collab>().note(format!("Не передано: {text}"));
            }
        }
        ToClient::NoPart { hash, text } => {
            let mut x = world.resource_mut::<Xfer>();
            if let Some(k) = x.dl.iter().position(|d| d.hex == hash) {
                let d = x.dl.remove(k);
                let _ = std::fs::remove_file(&d.part);
                x.failed.insert(hash);
                x.dl_done += 1;
                let what = d.targets.first().map(|t| t.0.clone()).unwrap_or_default();
                let text = plain(&text, 200);
                world.resource_mut::<Collab>().note(format!("Не скачан {what}: {text}"));
            }
        }
        _ => {}
    }
}

/// A file that did not get to the server: its paths are offered again on the next look at the map, a few times.
fn again(x: &mut Xfer, hash: &str) {
    let n = x.retries.entry(hash.to_string()).or_default();
    *n += 1;
    let give_up = *n > RETRIES;
    let paths: Vec<String> = x.offered.iter().filter(|(_, h)| *h == hash).map(|(p, _)| p.clone()).collect();
    for p in paths {
        if give_up {
            x.gave_up.insert(p);
        } else {
            x.offered.remove(&p);
        }
    }
    x.scan_key = None;
}

/// Text from the server as a line for the person: no control characters, not longer than limit.
fn plain(text: &str, limit: usize) -> String {
    text.chars().filter(|c| !c.is_control()).take(limit).collect()
}

fn now() -> u64 {
    crate::app::time::unix(std::time::SystemTime::now())
}

fn pack_dir(id: &str) -> PathBuf {
    library::root().join(id)
}

/// Makes the pack folder and its `pack.json` when they are not there; switches it on or off.
fn ensure_pack(id: &str, title: &str, source: &str, on: bool) -> Result<PathBuf, String> {
    let dir = pack_dir(id);
    if !dir.join(library::MANIFEST).is_file() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let m = library::Manifest { name: title.into(), uid: id.into(), source: source.into(), added: now(), changed: now(), on, ..Default::default() };
        let t = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())? + "\n";
        std::fs::write(dir.join(library::MANIFEST), t).map_err(|e| format!("{}: {e}", dir.display()))?;
        library::reload();
    } else if library::get(id).is_some_and(|p| p.m.on != on) {
        library::set_on(id, on)?;
    }
    Ok(dir)
}

fn read_index(dir: &Path) -> Index {
    std::fs::read_to_string(dir.join(INDEX)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_index(dir: &Path, i: &Index) -> Result<(), String> {
    let t = serde_json::to_vec_pretty(i).map_err(|e| e.to_string())?;
    super::server::write_durable(&dir.join(INDEX), &t)
}

/// Where a game path is read from here, its size and time: what a hash is remembered by.
fn stamp(vfs: &Vfs, rel: &str) -> Option<Stamp> {
    let origin = vfs.origin(rel)?;
    let m = std::fs::metadata(&origin).ok()?;
    let t = m.modified().ok().map(crate::app::time::unix).unwrap_or(0);
    Some((rel.to_string(), origin, m.len(), t))
}

/// The hash and size of a file as this editor reads it.
fn local_hash(vfs: &Vfs, rel: &str, cache: &Mutex<HashMap<Stamp, (String, u64)>>) -> Option<(String, u64)> {
    let st = stamp(vfs, rel);
    if let Some(h) = st.as_ref().and_then(|s| cache.lock().unwrap().get(s).cloned()) {
        return Some(h);
    }
    let data = vfs.read(rel)?;
    let h = (proto::hash_hex(&store::sha256(&data)), data.len() as u64);
    if let Some(s) = st {
        cache.lock().unwrap().insert(s, h.clone());
    }
    Some(h)
}

/// Content folders this editor wrote files of its maps into, other than the open map's: maps it sent to this
/// server, open and recent local maps, copies of earlier online sessions.
fn local_roots(world: &World) -> Vec<PathBuf> {
    let own = world.get_resource::<Lib>().and_then(|l| l.vfs.project_root());
    let x = world.resource::<Xfer>();
    let mut maps: Vec<PathBuf> = crate::tabs::list().into_iter().filter(|t| !super::client::is_server_cache_path(&t.path)).map(|t| t.path).collect();
    maps.extend(crate::app::recent::load().into_iter().map(|e| e.path).filter(|p| !super::client::is_server_cache_path(p)));
    let mut roots = x.sources.clone();
    if let Some(paths) = world.get_resource::<crate::AppPaths>() {
        for m in maps.iter().filter(|m| m.is_file()) {
            roots.push(crate::app::project::locate(&paths.0, m).content_dir());
        }
    }
    // the online copy of each session keeps what was made on it (a ground painted there, a texture imported)
    let together = crate::app::data::dir().join("together");
    let mut sessions: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&together)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("content"))
        .filter(|p| p.is_dir())
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
        .collect();
    sessions.sort_by(|a, b| b.0.cmp(&a.0));
    roots.extend(sessions.into_iter().map(|(_, p)| p));
    let mut seen = HashSet::new();
    roots.retain(|r| r.is_dir() && own.as_ref().is_none_or(|o| !crate::app::recent::same_path(o, r)) && seen.insert(r.to_string_lossy().to_ascii_lowercase()));
    roots
}

/// The other maps' folders read as one, made again when they change or have stood a while.
fn fallback(cell: &FallbackCell, roots: &[PathBuf]) -> Option<Arc<Vfs>> {
    let mut c = cell.lock().unwrap();
    let fresh = c.as_ref().is_some_and(|f| f.roots == roots && f.at.elapsed() < ROOTS_FOR);
    if !fresh {
        let vfs = (!roots.is_empty()).then(|| {
            let sources: Vec<crate::vfs::Source> = roots.iter().cloned().map(crate::vfs::Source::Folder).collect();
            Arc::new(Vfs::build(&sources))
        });
        *c = Some(Fallback { at: Instant::now(), roots: roots.to_vec(), vfs });
    }
    c.as_ref().and_then(|f| f.vfs.clone())
}

/// Which listed files this editor lacks (or has another of), off the frame.
#[allow(clippy::too_many_arguments)]
fn decide(vfs: Arc<Vfs>, list: Vec<ContentEntry>, main: (String, Index), alt: (String, Index), cache: Arc<Mutex<HashMap<Stamp, (String, u64)>>>, failed: HashSet<String>, roots: Vec<PathBuf>, fb: FallbackCell) -> Vec<Need> {
    let mut out = Vec::new();
    let mut other: Option<Option<Arc<Vfs>>> = None;
    for e in list.into_iter().filter(|e| e.refused.is_none() && !e.hash.is_empty() && !failed.contains(&e.hash)) {
        if e.bytes == 0 || e.bytes > LOCAL_FILE {
            continue;
        }
        // received before, and still there as it came
        let mine = |(id, i): &(String, Index)| i.files.get(&e.path).is_some_and(|(h, n)| *h == e.hash && std::fs::metadata(pack_dir(id).join(&e.path)).is_ok_and(|m| m.len() == *n));
        if mine(&main) || mine(&alt) {
            continue;
        }
        let from_pack = vfs.library_pack(&e.path).map(|(id, _)| id);
        let alt_needed = match &from_pack {
            // a file received before is not replaced by another under its path: the other goes beside it
            Some(id) if *id == main.0 => true,
            Some(id) if *id == alt.0 => true,
            _ if vfs.exists(&e.path) => match local_hash(&vfs, &e.path, &cache) {
                Some((h, _)) if h == e.hash => continue,
                _ => true,
            },
            _ => false,
        };
        // the same bytes in another map's folder here: no need to wait for them
        let local = if alt_needed || e.coming {
            None
        } else {
            let f = other.get_or_insert_with(|| fallback(&fb, &roots));
            f.as_ref().filter(|f| f.exists(&e.path) && local_hash(f, &e.path, &cache).is_some_and(|(h, _)| h == e.hash)).and_then(|f| f.origin(&e.path)).map(PathBuf::from)
        };
        out.push(Need { path: e.path, hash: e.hash, bytes: e.bytes, alt: alt_needed, coming: e.coming, local });
    }
    let mut budget = LOCAL_TOTAL;
    out.retain(|n| {
        let ok = n.bytes <= budget;
        budget = budget.saturating_sub(n.bytes);
        ok
    });
    out.sort_by(|a, b| (rank(&a.path), &a.path).cmp(&(rank(&b.path), &b.path)));
    out
}

fn group(needs: Vec<Need>) -> VecDeque<Vec<Need>> {
    let mut order: Vec<String> = Vec::new();
    let mut by: HashMap<String, Vec<Need>> = HashMap::new();
    for n in needs {
        if !by.contains_key(&n.hash) {
            order.push(n.hash.clone());
        }
        by.entry(n.hash.clone()).or_default().push(n);
    }
    order.into_iter().filter_map(|h| by.remove(&h)).collect()
}

/// What things of the map need, offered from what this editor has, off the frame. A file the open map's content
/// does not have is looked for in the other maps' folders (`roots`), with what it names. Only files that things
/// this editor changed need (`mine`; all when None) are named missing: the server tells everyone who lacks them.
fn scan(vfs: Arc<Vfs>, all: Uses, mine: Option<Uses>, roots: Vec<PathBuf>, fb: FallbackCell, cache: Arc<Mutex<HashMap<Stamp, (String, u64)>>>) -> Scan {
    let closure = |v: &Vfs, u: &Uses| crate::content::sendpack::closure(v, &u.models, &u.materials, &u.sounds, u.sky.as_deref());
    let (items, gaps) = closure(&vfs, &all);
    let mut s = Scan::default();
    let mut seen = HashSet::new();
    let mut add = |s: &mut Scan, v: &Vfs, rel: &str, outside: bool| {
        let Ok(path) = store::clean_path(rel) else { return };
        if !seen.insert(path.clone()) {
            return;
        }
        let Some((hash, bytes)) = local_hash(v, rel, &cache) else { return };
        let src = if outside { v.origin(rel).map(PathBuf::from) } else { None };
        s.offers.push((FileOffer { path, hash, bytes }, src));
    };
    for it in &items {
        add(&mut s, &vfs, &it.rel, false);
    }
    let mut left: Vec<String> = Vec::new();
    let other = if gaps.is_empty() { None } else { fallback(&fb, &roots) };
    match other {
        None => left = gaps.into_iter().map(|g| g.rel).collect(),
        Some(f) => {
            let mut more = Uses::default();
            let mut files = Vec::new();
            for g in gaps {
                if !f.exists(&g.rel) {
                    left.push(g.rel);
                } else if let Some(m) = g.rel.strip_prefix("materials/").and_then(|m| m.strip_suffix(".vmt")) {
                    more.materials.push(m.to_string());
                } else if g.rel.ends_with(".mdl") {
                    more.models.push(g.rel);
                } else {
                    files.push(g.rel);
                }
            }
            let (fi, fg) = closure(&f, &more);
            for rel in fi.into_iter().map(|i| i.rel).chain(files) {
                match vfs.source_of(&rel) {
                    Some(Origin::Base) => {}
                    Some(Origin::Own { .. }) => add(&mut s, &vfs, &rel, false),
                    None => add(&mut s, &f, &rel, true),
                }
            }
            // what those name from the game is everyone's; from this editor's packs, it is sent too
            for g in fg {
                match vfs.source_of(&g.rel) {
                    Some(Origin::Base) => {}
                    Some(Origin::Own { .. }) => add(&mut s, &vfs, &g.rel, false),
                    None => left.push(g.rel),
                }
            }
        }
    }
    let named: Option<HashSet<String>> = match mine {
        None => None,
        Some(_) if left.is_empty() => Some(HashSet::new()),
        Some(m) => Some(closure(&vfs, &m).1.into_iter().map(|g| g.rel).collect()),
    };
    s.missing = left.into_iter().filter(|r| named.as_ref().is_none_or(|n| n.contains(r))).filter_map(|g| store::clean_path(&g).ok()).collect();
    s.missing.sort();
    s.missing.dedup();
    s.offers.sort_by(|a, b| (rank(&a.0.path), &a.0.path).cmp(&(rank(&b.0.path), &b.0.path)));
    s
}

/// A file being sent: bytes gone out and bytes the server said it holds.
struct Sending {
    hash: String,
    len: u64,
    at: u64,
    acked: u64,
    last: Instant,
}

/// Sends the wanted files one after another without waiting for each to be kept, never more than `WINDOW`
/// bytes ahead of what the server said it holds.
fn uploader(vfs: Arc<Vfs>, out: mpsc::Sender<Vec<u8>>, rx: mpsc::Receiver<UpMsg>, prog: Arc<Mutex<UpProg>>, fails: mpsc::Sender<String>) {
    let mut jobs: VecDeque<Job> = VecDeque::new();
    let mut open: Vec<Sending> = Vec::new();
    // the file whose bytes go out now
    let mut cur: Option<([u8; 32], Vec<u8>)> = None;
    let finish = |s: &Sending, failed: bool| {
        let mut p = prog.lock().unwrap();
        p.done += 1;
        p.sent += s.len - s.acked;
        if failed {
            let _ = fails.send(s.hash.clone());
        }
        crate::idle::wake();
    };
    loop {
        let ahead: u64 = open.iter().map(|s| s.at - s.acked).sum();
        let can_send = ahead < WINDOW && (cur.is_some() || !jobs.is_empty());
        let msg = if can_send {
            match rx.try_recv() {
                Ok(m) => Some(m),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        } else if open.is_empty() && jobs.is_empty() {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(m) => Some(m),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        };
        match msg {
            Some(UpMsg::Job(j)) => jobs.push_back(j),
            Some(UpMsg::Ack(hash, have, stored)) => {
                if let Some(k) = open.iter().position(|s| s.hash == hash) {
                    match stored {
                        // kept or refused: a refusal is the core's to tell, this side only stops sending
                        Some(_) => {
                            let s = open.remove(k);
                            if cur.as_ref().is_some_and(|(h, _)| proto::hash_hex(h) == hash) {
                                cur = None;
                            }
                            finish(&s, false);
                        }
                        None => {
                            let s = &mut open[k];
                            let have = have.min(s.at);
                            if have > s.acked {
                                prog.lock().unwrap().sent += have - s.acked;
                                s.acked = have;
                            }
                            s.last = Instant::now();
                        }
                    }
                }
            }
            None => {}
        }
        // the server said nothing of a file for long: it is let go and offered again later
        let mut k = 0;
        while k < open.len() {
            if open[k].last.elapsed() > SILENT {
                let s = open.remove(k);
                if cur.as_ref().is_some_and(|(h, _)| proto::hash_hex(h) == s.hash) {
                    cur = None;
                }
                finish(&s, true);
            } else {
                k += 1;
            }
        }
        if open.iter().map(|s| s.at - s.acked).sum::<u64>() >= WINDOW {
            continue;
        }
        while cur.is_none() {
            let Some(job) = jobs.pop_front() else { break };
            let data = match &job.src {
                Some(p) => std::fs::read(p).ok(),
                None => vfs.read(&job.rel),
            };
            let promised = Sending { hash: job.hash.clone(), len: job.bytes, at: job.from, acked: job.from, last: Instant::now() };
            let Some(data) = data else {
                finish(&promised, true);
                continue;
            };
            let h = store::sha256(&data);
            // changed on disk since it was offered: the next look at the map offers it again
            if proto::hash_hex(&h) != job.hash || data.len() as u64 != job.bytes {
                finish(&promised, true);
                continue;
            }
            open.push(promised);
            cur = Some((h, data));
        }
        let Some((h, data)) = &cur else { continue };
        let hex = proto::hash_hex(h);
        let Some(s) = open.iter_mut().find(|s| s.hash == hex) else {
            cur = None;
            continue;
        };
        let end = (s.at as usize + proto::PART_MAX).min(data.len());
        if out.send(proto::encode_part(h, s.at, &data[s.at as usize..end])).is_err() {
            return;
        }
        s.at = end as u64;
        if s.at >= s.len {
            s.last = Instant::now();
            cur = None;
        }
    }
}

fn drive(world: &mut World) {
    if !world.resource::<Xfer>().started {
        world.resource_mut::<Xfer>().started = true;
        // a crash while connected left a server's other files on: they belong to that connection only
        for p in library::packs().into_iter().filter(|p| p.id.starts_with("server-") && p.id.ends_with("-alt") && p.m.on) {
            let _ = library::set_on(&p.id, false);
        }
    }
    let (phase, role, away) = {
        let c = world.resource::<Collab>();
        (c.phase, c.role, c.away())
    };
    let live = phase == Phase::Live && !away;
    if live != world.resource::<Xfer>().live {
        if live {
            connected(world);
        } else {
            disconnected(world, phase, away);
        }
    }
    if !live || world.resource::<Xfer>().key.is_none() {
        clear_parts();
        return;
    }
    take_parts(world);
    pump_downloads(world);
    if role.can_edit() {
        pump_offers(world);
    }
    let due = {
        let x = world.resource::<Xfer>();
        !x.arrived.is_empty() && (x.dl.is_empty() && x.queue.is_empty() || x.arrived_at.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)))
    };
    if due {
        refresh(world);
    }
}

fn sources_file() -> PathBuf {
    crate::app::data::dir().join("together").join("sources.json")
}

/// Content folders of the maps sent to each server, by its content key.
fn read_sources() -> BTreeMap<String, Vec<PathBuf>> {
    std::fs::read_to_string(sources_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// This editor sent `map` to the server: the files of its content folder go along when the map uses them,
/// now and on later connections.
pub fn note_upload(world: &mut World, map: &Path) {
    let Some(dir) = world.get_resource::<crate::AppPaths>().map(|p| crate::app::project::locate(&p.0, map).content_dir()) else { return };
    let key = world.resource::<Collab>().content_key();
    let mut x = world.resource_mut::<Xfer>();
    x.sent_map_for = key.clone();
    if !x.sources.contains(&dir) {
        x.sources.insert(0, dir.clone());
    }
    x.roots = None;
    let Some(key) = key else { return };
    let mut all = read_sources();
    let v = all.entry(key).or_default();
    v.retain(|d| *d != dir);
    v.insert(0, dir);
    v.truncate(8);
    if let Ok(t) = serde_json::to_vec_pretty(&all) {
        let _ = std::fs::create_dir_all(sources_file().parent().unwrap());
        let _ = super::server::write_durable(&sources_file(), &t);
    }
}

fn connected(world: &mut World) {
    let (key, out, title, source) = {
        let c = world.resource::<Collab>();
        let title = match c.mode {
            Mode::Accounts => format!("С сервера «{}»", if c.server_name.is_empty() { c.addr.clone() } else { c.server_name.clone() }),
            Mode::Code => format!("Из комнаты «{}»", c.map_name.trim_end_matches(".vmf")),
        };
        (c.content_key(), c.outbox(), title, format!("Онлайн, {}", c.addr))
    };
    let vfs = world.get_resource::<Lib>().map(|l| l.vfs.clone());
    let mut x = world.resource_mut::<Xfer>();
    x.live = true;
    if let Some(k) = &key {
        for d in read_sources().remove(k).unwrap_or_default() {
            if !x.sources.contains(&d) {
                x.sources.push(d);
            }
        }
    }
    x.key = key;
    x.title = title;
    x.source = source;
    x.out = out.clone();
    // the list came with the welcome, before the map was live: it stands
    x.redecide = true;
    x.queue.clear();
    x.dl.clear();
    x.dl_total = 0;
    x.dl_done = 0;
    x.failed.clear();
    x.offered.clear();
    x.by_hash.clear();
    x.to_offer.clear();
    x.asked.clear();
    x.asked_at = None;
    x.sending.clear();
    x.gave_up.clear();
    x.retries.clear();
    x.roots = None;
    x.scan_key = None;
    x.changed_at = None;
    x.up = None;
    if let (Some(out), Some(vfs)) = (out, vfs) {
        let (tx, rx) = mpsc::channel();
        let (ft, fr) = mpsc::channel();
        let prog = Arc::new(Mutex::new(UpProg::default()));
        let p = prog.clone();
        if std::thread::Builder::new().name("content-up".into()).spawn(move || uploader(vfs, out, rx, p, ft)).is_ok() {
            x.up = Some(Up { tx, prog, fails: Mutex::new(fr) });
        }
    }
    // the other files of this server are on while connected to it
    let alt = x.pack_id(true);
    if let Some(alt) = alt.filter(|a| library::get(a).is_some_and(|p| !p.m.on)) {
        let _ = library::set_on(&alt, true);
    }
}

/// Pauses content transfer immediately when parking the Online tab so server `-alt` packs
/// do not shadow a local map's own assets.
pub(crate) fn pause_away(world: &mut World) {
    if !world.contains_resource::<Xfer>() {
        return;
    }
    let phase = world.resource::<Collab>().phase;
    disconnected(world, phase, true);
}

/// Whether the current room/server already registers a shared file at `rel` (case-insensitive game path).
pub(crate) fn has_shared_path(world: &World, rel: &str) -> bool {
    let norm = crate::vfs::normalize(rel);
    world.get_resource::<Xfer>().is_some_and(|x| x.list.contains_key(&norm))
}

fn disconnected(world: &mut World, phase: Phase, away: bool) {
    let mut x = world.resource_mut::<Xfer>();
    x.live = false;
    if !(away && phase == Phase::Live) {
        x.listed = false;
    }
    x.up = None;
    x.out = None;
    x.dl.clear();
    x.queue.clear();
    x.deciding = None;
    x.scanning = None;
    x.to_offer.clear();
    x.asked.clear();
    x.sending.clear();
    // a broken connection comes back on its own: the other files stay on until the session ends;
    // while away on a local tab the server's `-alt` pack is switched off so it never shadows the local map
    if away || matches!(phase, Phase::Off | Phase::Refused) {
        if let Some(alt) = x.pack_id(true).filter(|a| library::get(a).is_some_and(|p| p.m.on)) {
            let _ = library::set_on(&alt, false);
        }
        x.boxed.clear();
    }
    if matches!(phase, Phase::Off | Phase::Refused) {
        x.key = None;
        x.list.clear();
    }
}

/// Index lines of files put into packs this frame, written once per pack.
type Placed = BTreeMap<PathBuf, Vec<(String, String, u64)>>;

fn take_parts(world: &mut World) {
    let parts: Vec<Vec<u8>> = {
        let mut q = PARTS.lock().unwrap();
        q.1 = 0;
        std::mem::take(&mut q.0)
    };
    if parts.is_empty() {
        return;
    }
    let mut x = world.resource_mut::<Xfer>();
    for body in parts {
        let Some((h, off, data)) = proto::parse_part(&body) else { continue };
        let Some(d) = x.dl.iter_mut().find(|d| d.hash == h) else { continue };
        if off != d.have || d.have + data.len() as u64 > d.bytes {
            // a piece of an earlier request after a re-ask, or one out of order: asked again from here
            if off > d.have {
                d.asked = d.have;
            }
            continue;
        }
        if d.file.write_all(data).is_err() {
            // a write cut short: the file goes back to what is counted, and the rest is asked again
            let have = d.have;
            let _ = d.file.set_len(have).and_then(|_| d.file.seek(SeekFrom::Start(have)).map(|_| ()));
            d.asked = have;
            continue;
        }
        d.sha.update(data);
        d.have += data.len() as u64;
        d.last = Instant::now();
    }
    let mut placed = Placed::new();
    while let Some(k) = x.dl.iter().position(|d| d.have == d.bytes) {
        let d = x.dl.remove(k);
        finish_download(&mut x, d, &mut placed);
    }
    write_placed(placed);
}

fn finish_download(x: &mut Xfer, d: Dl, placed: &mut Placed) {
    x.dl_done += 1;
    let Dl { hash, hex, part, sha, targets, file, .. } = d;
    drop(file);
    let got: [u8; 32] = sha.finish().as_ref().try_into().unwrap();
    if got != hash {
        let _ = std::fs::remove_file(&part);
        x.failed.insert(hex);
        crate::wlog!("общее содержимое: {} пришёл не тем, что в списке сервера — не взят", targets.first().map(|t| t.0.as_str()).unwrap_or(""));
        return;
    }
    put_in(x, &part, &hex, &targets, placed);
    let _ = std::fs::remove_file(&part);
}

/// Puts a file in whole into the packs under each of its paths, when what is inside is what its name promises.
fn put_in(x: &mut Xfer, file: &Path, hex: &str, targets: &[(String, bool)], placed: &mut Placed) {
    // a file of the wrong kind for its name is not put in, whoever sent it
    let head = std::fs::File::open(file).and_then(|mut f| {
        let mut b = vec![0u8; 64];
        let n = f.read(&mut b)?;
        b.truncate(n);
        Ok(b)
    });
    let text_ok = targets.iter().any(|t| t.0.ends_with(".vmt")) && std::fs::read(file).map(|b| !b.contains(&0) && std::str::from_utf8(&b).is_ok()).unwrap_or(false);
    let mut names = Vec::new();
    for (path, alt) in targets {
        let fits = head.as_ref().is_ok_and(|h| store::looks_like(path, h)) && (!path.ends_with(".vmt") || text_ok);
        if !fits {
            crate::wlog!("общее содержимое: {path} — внутри не то, что обещает имя файла, не взят");
            continue;
        }
        let Some(id) = x.pack_id(*alt) else { continue };
        match place(file, id, &x.title, &x.source, path, *alt) {
            Ok((dir, clean, bytes)) => {
                placed.entry(dir).or_default().push((clean, hex.to_string(), bytes));
                names.push(path.clone());
            }
            Err(e) => crate::wlog!("общее содержимое: {path} не записан: {e}"),
        }
    }
    if !names.is_empty() {
        crate::wlog!("общее содержимое: получено {}", names.join(", "));
        x.arrived.extend(names);
        x.arrived_at.get_or_insert_with(Instant::now);
    }
}

/// Copies a file to its game path inside the pack; its index line is written with the others of the frame.
fn place(from: &Path, id: String, title: &str, source: &str, path: &str, alt: bool) -> Result<(PathBuf, String, u64), String> {
    let clean = store::clean_path(path).map_err(|r| r.text)?;
    let title = if alt { format!("{title}: другие файлы") } else { title.to_string() };
    let dir = ensure_pack(&id, &title, source, true)?;
    let to = dir.join(&clean);
    if !to.starts_with(&dir) {
        return Err("путь выходит за папку набора".into());
    }
    let tmp = to.with_extension("rh-part");
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::copy(from, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    let bytes = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
    Ok((dir, clean, bytes))
}

fn write_placed(placed: Placed) {
    for (dir, lines) in placed {
        let mut i = read_index(&dir);
        for (clean, hex, bytes) in lines {
            i.files.insert(clean, (hex, bytes));
        }
        if let Err(e) = write_index(&dir, &i) {
            crate::wlog!("общее содержимое: {}: {e}", dir.display());
        }
    }
}

fn pump_downloads(world: &mut World) {
    // the list changed: what this editor lacks is looked at again, off the frame
    let start = {
        let x = world.resource::<Xfer>();
        x.listed && x.redecide && x.deciding.is_none()
    };
    if start {
        let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
        let roots = roots(world);
        let mut x = world.resource_mut::<Xfer>();
        x.redecide = false;
        let list: Vec<ContentEntry> = x.list.values().cloned().collect();
        let (Some(m), Some(a)) = (x.pack_id(false), x.pack_id(true)) else { return };
        let main = (m.clone(), read_index(&pack_dir(&m)));
        let alt = (a.clone(), read_index(&pack_dir(&a)));
        let (cache, failed, fb) = (x.hashes.clone(), x.failed.clone(), x.fallback.clone());
        let (tx, rx) = mpsc::channel();
        x.deciding = Some(Mutex::new(rx));
        std::thread::spawn(move || {
            let _ = tx.send(decide(vfs, list, main, alt, cache, failed, roots, fb));
            crate::idle::wake();
        });
    }
    let decided = world.resource::<Xfer>().deciding.as_ref().and_then(|r| r.lock().unwrap().try_recv().ok());
    if let Some(needs) = decided {
        let mut x = world.resource_mut::<Xfer>();
        x.deciding = None;
        let busy: HashSet<String> = x.dl.iter().map(|d| d.hex.clone()).collect();
        x.waits = needs.iter().filter(|n| n.coming).map(|n| n.path.clone()).collect();
        let fresh = group(needs.into_iter().filter(|n| !n.coming && !busy.contains(&n.hash)).collect());
        x.dl_total = x.dl_done + x.dl.len() + fresh.len();
        x.queue = fresh;
        let pending: Vec<String> = pending_paths(&x).into_iter().collect();
        drop(x);
        boxes(world, &pending);
    }
    let mut x = world.resource_mut::<Xfer>();
    let mut placed = Placed::new();
    while x.dl.len() < FETCHING && x.ahead() < AHEAD {
        let Some(group) = x.queue.pop_front() else { break };
        if let Some(src) = group[0].local.clone() {
            x.dl_done += 1;
            let targets: Vec<(String, bool)> = group.iter().map(|g| (g.path.clone(), g.alt)).collect();
            put_in(&mut x, &src, &group[0].hash, &targets, &mut placed);
            continue;
        }
        match begin(&x, group) {
            Ok(d) => x.dl.push(d),
            Err((hex, e)) => {
                x.dl_done += 1;
                x.failed.insert(hex);
                crate::wlog!("общее содержимое: {e}");
            }
        }
    }
    write_placed(placed);
    let mut room = AHEAD.saturating_sub(x.ahead());
    let mut asks = Vec::new();
    for d in x.dl.iter_mut() {
        if d.last.elapsed() > STALL {
            room += d.asked.saturating_sub(d.have);
            d.asked = d.have;
            d.last = Instant::now();
        }
        d.asked = d.asked.max(d.have);
        while d.asked < d.bytes && room > 0 {
            let len = proto::FETCH_MAX.min(d.bytes - d.asked);
            asks.push(ToServer::Fetch { hash: d.hex.clone(), from: d.asked, len });
            d.asked += len;
            room = room.saturating_sub(len);
        }
    }
    for a in asks {
        x.send(&a);
    }
}

/// Opens the part file of a file to fetch, going on from what an earlier connection left.
fn begin(x: &Xfer, group: Vec<Need>) -> Result<Dl, (String, String)> {
    let n = &group[0];
    let err = |e: String| (n.hash.clone(), format!("{}: {e}", n.path));
    let hash = proto::hash_bytes(&n.hash).ok_or_else(|| err("неверная подпись".into()))?;
    let id = x.pack_id(false).ok_or_else(|| err("нет сервера".into()))?;
    let dir = pack_dir(&id).join(PARTS_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| err(e.to_string()))?;
    let part = dir.join(format!("{}.part", n.hash));
    let mut file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&part).map_err(|e| err(e.to_string()))?;
    let mut have = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut sha = ring::digest::Context::new(&ring::digest::SHA256);
    if have >= n.bytes {
        have = 0;
    }
    let mut left = have;
    let mut buf = vec![0u8; 1 << 20];
    while left > 0 {
        let k = file.read(&mut buf[..left.min(1 << 20) as usize]).map_err(|e| err(e.to_string()))?;
        if k == 0 {
            break;
        }
        sha.update(&buf[..k]);
        left -= k as u64;
    }
    if left > 0 || have == 0 {
        file.set_len(0).map_err(|e| err(e.to_string()))?;
        have = 0;
        sha = ring::digest::Context::new(&ring::digest::SHA256);
    }
    file.seek(SeekFrom::Start(have)).map_err(|e| err(e.to_string()))?;
    let targets = group.iter().map(|g| (g.path.clone(), g.alt)).collect();
    Ok(Dl { hash, hex: n.hash.clone(), bytes: n.bytes, have, asked: have, file, part, sha, targets, last: Instant::now() })
}

/// The other maps' content folders, looked up again now and then.
fn roots(world: &mut World) -> Vec<PathBuf> {
    if let Some((at, r)) = &world.resource::<Xfer>().roots {
        if at.elapsed() < ROOTS_FOR {
            return r.clone();
        }
    }
    let r = local_roots(world);
    world.resource_mut::<Xfer>().roots = Some((Instant::now(), r.clone()));
    r
}

/// Files the map uses were made beside it in the background: what it uses is looked at again now.
pub fn look_again(world: &mut World) {
    if let Some(mut x) = world.get_resource_mut::<Xfer>() {
        x.scan_key = None;
        x.changed_at = Some(Instant::now());
    }
}

/// Offers what the map uses once it has been still for a moment, a few files at a time.
fn pump_offers(world: &mut World) {
    let Some(key) = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)) else { return };
    {
        let mut x = world.resource_mut::<Xfer>();
        if !x.listed {
            return;
        }
        if x.scan_key != Some(key) && x.changed_at.is_none() {
            x.changed_at = Some(Instant::now());
        }
        // files the sender let go: offered again on the next look
        let failed: Vec<String> = x.up.as_ref().map(|u| u.fails.lock().unwrap().try_iter().collect()).unwrap_or_default();
        for h in failed {
            x.sending.remove(&h);
            again(&mut x, &h);
        }
        // a server that never answered an offer: what it held back is offered again
        if x.asked_at.is_some_and(|t| t.elapsed() > SILENT) {
            let lost: Vec<FileOffer> = x.asked.drain(..).flatten().collect();
            for f in lost {
                x.offered.remove(&f.path);
            }
            x.asked_at = None;
            x.scan_key = None;
        }
    }
    let start = {
        let x = world.resource::<Xfer>();
        x.scan_key != Some(key) && x.scanning.is_none() && x.changed_at.is_some_and(|t| t.elapsed() >= SETTLE || x.scan_key.is_none())
    };
    if start {
        let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
        let roots = roots(world);
        let (all, mine) = {
            let ed = world.resource::<Editor>();
            let c = world.resource::<Collab>();
            let r = crate::content::refs(&ed.doc);
            let mut materials: Vec<String> = r.materials.keys().filter(|m| !m.is_empty() && !m.starts_with("tools/")).cloned().collect();
            // the ground palette's own tiles: the others need their pictures before anything is painted with them
            for m in ed.doc.world_key(crate::paint::KEY).unwrap_or_default().split(';').map(|m| m.trim().to_ascii_lowercase()) {
                if !m.is_empty() && !materials.contains(&m) {
                    materials.push(m);
                }
            }
            let all = Uses { models: r.models.keys().cloned().collect(), materials, sounds: r.sounds.keys().cloned().collect(), sky: ed.doc.world_key("skyname") };
            let x = world.resource::<Xfer>();
            let sent_map = x.sent_map_for.is_some() && x.sent_map_for == x.key;
            let mine = (!sent_map && !c.local_map).then(|| {
                let of = |m: &BTreeMap<String, Vec<u64>>| m.iter().filter(|(_, ids)| ids.iter().any(|i| c.mine.contains(i))).map(|(k, _)| k.clone()).collect::<Vec<_>>();
                Uses { models: of(&r.models), materials: of(&r.materials).into_iter().filter(|m| !m.is_empty() && !m.starts_with("tools/")).collect(), sounds: of(&r.sounds), sky: None }
            });
            (all, mine)
        };
        let mut x = world.resource_mut::<Xfer>();
        x.scan_key = Some(key);
        x.changed_at = None;
        let (cache, fb) = (x.hashes.clone(), x.fallback.clone());
        let (tx, rx) = mpsc::channel();
        x.scanning = Some(Mutex::new(rx));
        std::thread::spawn(move || {
            let _ = tx.send(scan(vfs, all, mine, roots, fb, cache));
            crate::idle::wake();
        });
    }
    let got = world.resource::<Xfer>().scanning.as_ref().and_then(|r| r.lock().unwrap().try_recv().ok());
    let mut notes = Vec::new();
    if let Some(s) = got {
        let mut x = world.resource_mut::<Xfer>();
        x.scanning = None;
        for f in s.offers {
            let (f, src) = f;
            let listed = x.list.get(&f.path).filter(|e| e.refused.is_none()).map(|e| (e.hash == f.hash, e.user.clone()));
            match listed {
                Some((true, _)) => continue,
                Some((false, user)) => {
                    if x.told.insert(f.path.clone()) {
                        notes.push(format!("{}: у вас свой файл с этим путём, у остальных — тот, что добавил(а) {user}", f.path));
                    }
                    continue;
                }
                None => {}
            }
            if x.offered.get(&f.path) == Some(&f.hash) || x.gave_up.contains(&f.path) {
                continue;
            }
            x.by_hash.insert(f.hash.clone(), (f.path.clone(), src, f.bytes));
            x.offered.insert(f.path.clone(), f.hash.clone());
            x.to_offer.retain(|o| o.path != f.path);
            x.to_offer.push_back(f);
        }
        let mut missing = Vec::new();
        for m in s.missing {
            if !x.list.contains_key(&m) && !x.offered.contains_key(&m) {
                x.offered.insert(m.clone(), String::new());
                missing.push(m);
            }
        }
        for m in missing.chunks(proto::OFFER_MAX) {
            x.send(&ToServer::Offer { files: Vec::new(), missing: m.to_vec() });
            x.asked.push_back(Vec::new());
            x.asked_at.get_or_insert_with(Instant::now);
        }
        let mut q: Vec<FileOffer> = x.to_offer.drain(..).collect();
        q.sort_by(|a, b| (rank(&a.path), &a.path).cmp(&(rank(&b.path), &b.path)));
        x.to_offer = q.into();
    }
    offer_more(&mut world.resource_mut::<Xfer>());
    for n in notes {
        world.resource_mut::<Collab>().note(n);
    }
}

/// A few files at a time: as the server keeps them, more are offered.
fn offer_more(x: &mut Xfer) {
    let waiting: usize = x.asked.iter().map(Vec::len).sum();
    let room = OFFERING.saturating_sub(x.sending.len() + waiting).min(proto::OFFER_MAX);
    if room > 0 && !x.to_offer.is_empty() {
        let n = room.min(x.to_offer.len());
        let files: Vec<FileOffer> = x.to_offer.drain(..n).collect();
        x.send(&ToServer::Offer { files: files.clone(), missing: Vec::new() });
        x.asked.push_back(files);
        x.asked_at.get_or_insert_with(Instant::now);
    }
}

/// The library and the content index read the received files; models and materials that use them are loaded
/// again and the things are drawn anew.
fn refresh(world: &mut World) {
    let (arrived, ids) = {
        let mut x = world.resource_mut::<Xfer>();
        x.arrived_at = None;
        (std::mem::take(&mut x.arrived), [x.pack_id(false), x.pack_id(true)])
    };
    for id in ids.iter().flatten() {
        if library::get(id).is_some() {
            let _ = library::recount(id);
        }
    }
    library::reload();
    let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
    vfs.set_library(library::mounted());
    // a sky drawn before its faces came stays blank until built again
    if arrived.iter().any(|f| f.starts_with("materials/skybox/")) {
        crate::env::reload_sky(world);
    }
    // blends and palette tiles read the files: a material that came may pair a texture now
    if arrived.iter().any(|f| f.starts_with("materials/")) && world.contains_resource::<crate::paint::Palette>() {
        crate::paint::invalidate(world);
    }
    if arrived.iter().any(|f| f.ends_with(".vtf")) {
        if let Some(mut lib) = world.get_resource_mut::<Lib>() {
            lib.invalidate_tex_files(arrived.iter().filter(|f| f.ends_with(".vtf")));
        }
    }
    let Some(r) = world.get_resource::<Editor>().map(|e| crate::content::refs(&e.doc)) else { return };
    let pending = pending_paths(world.resource::<Xfer>());
    let touches = |files: &[String]| files.iter().any(|f| arrived.contains(f));
    // materials first: a model loaded next takes them
    let mut mats_done = Vec::new();
    for (m, ids) in &r.materials {
        if m.is_empty() || m.starts_with("tools/") {
            continue;
        }
        let (items, _) = crate::content::sendpack::closure(&vfs, &[], std::slice::from_ref(m), &[], None);
        let files: Vec<String> = items.into_iter().map(|i| i.rel).collect();
        if !touches(&files) {
            continue;
        }
        mats_done.push(m.clone());
        if crate::brushes::reload_material(world, m) {
            let solids: Vec<u64> = {
                let ed = world.resource::<Editor>();
                ids.iter().copied().filter(|id| ed.doc.solid(*id).is_some()).collect()
            };
            if !solids.is_empty() {
                crate::brushes::changed(world, &solids);
            }
        }
        // a model part painted with it, a decal or an overlay: drawn again with the file that came
        let points: Vec<u64> = {
            let ed = world.resource::<Editor>();
            ids.iter().copied().filter(|id| ed.doc.is_point(*id)).collect()
        };
        if !points.is_empty() {
            respawn(world, &points);
        }
    }
    for (m, ids) in &r.models {
        let (items, _) = crate::content::sendpack::closure(&vfs, std::slice::from_ref(m), &[], &[], None);
        let files: Vec<String> = items.into_iter().map(|i| i.rel).collect();
        let waiting = files.iter().any(|f| pending.contains(f)) || model_waits(m, &pending.iter().collect());
        let boxed = world.resource::<Xfer>().boxed.contains_key(m);
        if waiting {
            // still coming: the box takes the size the model's head gives, once it is here
            if arrived.contains(m) || !boxed {
                put_box(world, &vfs, m, ids);
            }
            continue;
        }
        if !touches(&files) && !arrived.contains(m) && !boxed {
            continue;
        }
        for f in files.iter().filter(|f| f.ends_with(".vmt")) {
            let name = f.trim_start_matches("materials/").trim_end_matches(".vmt");
            if !mats_done.iter().any(|d| d == name) {
                reload_model_material(world, name);
            }
        }
        world.resource_mut::<Lib>().models.remove(m);
        world.resource_mut::<Xfer>().boxed.remove(m);
        respawn(world, ids);
    }
}

/// Reloads a cached material in place so existing handles on live models and brushes stay valid.
fn reload_model_material(world: &mut World, m: &str) {
    crate::brushes::forget_material(world, m);
    if !world.resource::<Lib>().has_material(m) {
        return;
    }
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<crate::render::WfMaterial>>();
                lib.reload_one(m, &mut images, &mut meshes, &mut mats);
            });
        });
    });
}

fn respawn(world: &mut World, ids: &[u64]) {
    for id in ids {
        let root = world.resource_mut::<Ents>().roots.remove(id);
        if let Some(e) = root.and_then(|r| world.get_entity_mut(r).ok()) {
            e.despawn();
        }
        if world.resource::<Editor>().doc.is_point(*id) {
            crate::editor::sync(world, *id);
        }
    }
}

/// Files still to come: being fetched, queued, or still on their way to the server.
fn pending_paths(x: &Xfer) -> HashSet<String> {
    x.queue.iter().flatten().map(|n| n.path.clone()).chain(x.dl.iter().flat_map(|d| d.targets.iter().map(|t| t.0.clone()))).chain(x.waits.iter().cloned()).collect()
}

/// Whether a model waits for one of these files: itself or one of its parts.
fn model_waits(m: &str, pending: &HashSet<&String>) -> bool {
    let stem = m.trim_end_matches(".mdl");
    pending.iter().any(|p| p.as_str() == m || (p.starts_with(stem) && p[stem.len()..].starts_with('.')))
}

/// Models that wait for their files become boxes «загружается…»; a box whose files stopped coming (refused,
/// the sender left) goes, and the thing is drawn as it is here.
fn boxes(world: &mut World, pending: &[String]) {
    let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
    let Some(r) = world.get_resource::<Editor>().map(|e| crate::content::refs(&e.doc)) else { return };
    let pending: HashSet<&String> = pending.iter().collect();
    for (m, ids) in &r.models {
        let waits = model_waits(m, &pending);
        let boxed = world.resource::<Xfer>().boxed.contains_key(m);
        if waits && !boxed {
            put_box(world, &vfs, m, ids);
        } else if !waits && boxed && world.resource::<Xfer>().arrived.is_empty() {
            world.resource_mut::<Lib>().models.remove(m);
            world.resource_mut::<Xfer>().boxed.remove(m);
            respawn(world, ids);
        }
    }
}

/// The box of a model still coming: the size its head gives (when the .mdl is here), else a plain one.
fn put_box(world: &mut World, vfs: &Vfs, m: &str, ids: &[u64]) {
    let (lo, hi) = vfs.read(m).and_then(|b| hull(&b)).unwrap_or(([-24.0, -24.0, 0.0], [24.0, 24.0, 48.0]));
    let a = Vec3::from_array(crate::scene::to_bevy32(lo));
    let b = Vec3::from_array(crate::scene::to_bevy32(hi));
    let (min, max) = (a.min(b), a.max(b));
    let mesh = box_mesh(min, max);
    let bvh = Arc::new(crate::pick::Bvh::from_indexed(&mesh.pos, &mesh.idx));
    let info = crate::scene::ModelInfo {
        ok: false,
        static_prop: true,
        physics_only: false,
        pose_preview: crate::model::PosePreview::Pending,
        skins: 1,
        min,
        max,
        rest_lift: 0.0,
        tris: 12,
        lods: 1,
        card_share: 0.0,
        error: Some("загружается…".into()),
        textures: vec![],
        part_tex: vec![],
    };
    let mut batch = crate::scene::AssetBatch { models: vec![(m.to_string(), crate::scene::ModelEntry { parts: vec![(mesh, vec![LOADING_MAT.to_string()])], info, bvh })], ..Default::default() };
    if !world.resource::<Lib>().mats.contains_key(LOADING_MAT) {
        batch.materials.push((LOADING_MAT.to_string(), crate::scene::MatCpu { tex1: crate::scene::TexRef::White, tex2: None, tint: [0.45, 0.72, 1.0, 1.0], mode: crate::scene::Mode::Opaque, xf1: crate::scene::IDENT, xf2: crate::scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, envmap_mask: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, relief_spec: None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0], blendmod: None, glass: false }));
    }
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<crate::render::WfMaterial>>();
                lib.models.remove(m);
                lib.upload(batch, &mut images, &mut meshes, &mut mats);
            });
        });
    });
    world.resource_mut::<Xfer>().boxed.insert(m.to_string(), ids.to_vec());
    respawn(world, ids);
}

/// The hull a model's head gives (Source units): `hull_min`, `hull_max` of `studiohdr_t`.
fn hull(b: &[u8]) -> Option<([f32; 3], [f32; 3])> {
    if b.len() < 128 || !b.starts_with(b"IDST") {
        return None;
    }
    let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let lo = [f(104), f(108), f(112)];
    let hi = [f(116), f(120), f(124)];
    let sane = lo.iter().chain(hi.iter()).all(|v| v.is_finite() && v.abs() < 16384.0) && (0..3).all(|k| hi[k] > lo[k]);
    sane.then_some((lo, hi))
}

fn box_mesh(min: Vec3, max: Vec3) -> crate::scene::MeshCpu {
    let mut m = crate::scene::MeshCpu { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), color: None, idx: Vec::new() };
    let c = (min + max) * 0.5;
    let h = (max - min) * 0.5;
    for (n, a, b) in [(Vec3::X, Vec3::Y, Vec3::Z), (Vec3::NEG_X, Vec3::Z, Vec3::Y), (Vec3::Y, Vec3::Z, Vec3::X), (Vec3::NEG_Y, Vec3::X, Vec3::Z), (Vec3::Z, Vec3::X, Vec3::Y), (Vec3::NEG_Z, Vec3::Y, Vec3::X)] {
        let base = m.pos.len() as u32;
        for (s, t) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let p = c + (n + a * s + b * t) * h;
            m.pos.push(p.to_array());
            m.nrm.push(n.to_array());
            m.uv.push([(s + 1.0) * 0.5, (t + 1.0) * 0.5]);
        }
        m.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    m
}

/// For the control port: the list, what is coming and going, the received packs, how each model of the map is drawn.
pub fn state_json(world: &mut World) -> serde_json::Value {
    let models: Vec<String> = world.get_resource::<Editor>().map(|e| crate::content::refs(&e.doc).models.keys().cloned().collect()).unwrap_or_default();
    let lib = world.resource::<Lib>();
    let drawn: serde_json::Map<String, serde_json::Value> = models
        .iter()
        .map(|m| {
            let v = lib.models.get(m).map(|e| serde_json::json!({"ok": e.info.ok, "error": e.info.error, "tris": e.info.tris, "min": e.info.min.to_array(), "max": e.info.max.to_array()}));
            (m.clone(), v.unwrap_or(serde_json::Value::Null))
        })
        .collect();
    let x = world.resource::<Xfer>();
    let pack = |alt| x.pack_id(alt).map(|id| pack_dir(&id).to_string_lossy().replace('\\', "/"));
    let (up_total, up_done, up_left) = x.sending();
    serde_json::json!({
        "live": x.live,
        "key": x.key,
        "list": x.list.values().collect::<Vec<_>>(),
        "fetch_total": x.dl_total,
        "fetch_done": x.dl_done,
        "fetching": x.dl.iter().map(|d| serde_json::json!({"hash": d.hex, "have": d.have, "bytes": d.bytes, "paths": d.targets.iter().map(|t| &t.0).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "queued": x.queue.iter().flatten().map(|n| &n.path).collect::<Vec<_>>(),
        "deciding": x.deciding.is_some(),
        "boxed": x.boxed.keys().collect::<Vec<_>>(),
        "send_total": up_total,
        "send_done": up_done,
        "send_left_bytes": up_left,
        "fetch_left_bytes": x.progress().3,
        "to_offer": x.to_offer.len(),
        "offered": x.offered.len(),
        "pack": pack(false),
        "alt_pack": pack(true),
        "models": drawn,
    })
}

fn ui(world: &mut World) {
    let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
    let Some(ctx) = q.single_mut(world).ok().map(|c| c.into_inner().get_mut().clone()) else { return };
    loading_labels(world, &ctx);
    progress_line(world, &ctx);
    list_window(world, &ctx);
}

/// «загружается…» over each thing whose model is still coming.
fn loading_labels(world: &mut World, ctx: &egui::Context) {
    let ids: Vec<u64> = world.resource::<Xfer>().boxed.values().flatten().copied().collect();
    if ids.is_empty() {
        return;
    }
    let Some(view) = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_rect) else { return };
    let Some((cam, gt)) = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>().iter(world).next().map(|(c, g)| (c.clone(), *g)) else { return };
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2()).shrink(4.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("content_loading"))).with_clip_rect(view);
    let font = egui::FontId::proportional(13.0);
    let ents = world.resource::<Ents>();
    for (k, id) in ids.iter().enumerate() {
        let Some(p) = ents.pick.get(id) else { continue };
        let top = Vec3::new((p.lo.x + p.hi.x) * 0.5, p.hi.y, (p.lo.z + p.hi.z) * 0.5);
        let Ok(s) = cam.world_to_viewport(&gt, top) else { continue };
        let at = egui::pos2(s.x / zoom, s.y / zoom - 12.0);
        if !view.contains(at) {
            continue;
        }
        let gal = painter.layout_no_wrap("загружается…".into(), font.clone(), egui::Color32::WHITE);
        let r = egui::Rect::from_center_size(at, gal.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(r, 4, egui::Color32::from_rgba_unmultiplied(30, 60, 100, 220));
        painter.galley(r.min + egui::vec2(6.0, 3.0), gal, egui::Color32::WHITE);
        theme::mark(ctx, format!("content:loading:{k}"), r);
    }
}

/// «Загружается содержимое: 3 из 12» at the bottom of the view while files come or go.
fn progress_line(world: &mut World, ctx: &egui::Context) {
    let x = world.resource::<Xfer>();
    if !x.live {
        return;
    }
    let (total, done, looking, left) = x.progress();
    let (up_total, up_done, up_left) = x.sending();
    let mut lines = Vec::new();
    if total > done {
        lines.push(format!("Загружается содержимое: {} из {total}, осталось {}", done + 1, store::mb(left)));
    } else if looking && !x.list.is_empty() {
        lines.push("Проверяется общее содержимое карты…".to_string());
    }
    if up_total > up_done {
        lines.push(format!("Отправляется содержимое: {} из {up_total}, осталось {}", up_done + 1, store::mb(up_left)));
    }
    if lines.is_empty() {
        return;
    }
    let Some(view) = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_rect) else { return };
    let zoom = ctx.zoom_factor();
    let at = egui::pos2(view.max.x / zoom - 12.0, view.max.y / zoom - 40.0);
    egui::Area::new(egui::Id::new("content_progress")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_BOTTOM).fixed_pos(at).interactable(false).show(ctx, |ui| {
        egui::Frame::new().fill(egui::Color32::from_black_alpha(190)).corner_radius(4).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            for (k, l) in lines.iter().enumerate() {
                let r = ui.add(egui::Label::new(egui::RichText::new(l).color(egui::Color32::WHITE)).wrap_mode(egui::TextWrapMode::Extend));
                theme::mark(ui.ctx(), format!("content:progress:{k}"), r.rect);
            }
        });
    });
}

fn kind_word(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, e)| e).unwrap_or("") {
        "mdl" => "модель",
        "vvd" | "vtx" | "phy" | "ani" => "часть модели",
        "vmt" => "материал",
        "vtf" => "текстура",
        "wav" | "mp3" | "ogg" => "звук",
        "pcf" => "частицы",
        _ => "файл",
    }
}

/// «Общее содержимое»: what the map shares, how big, who added it; the owner can take a line off.
fn list_window(world: &mut World, ctx: &egui::Context) {
    if !world.resource::<Xfer>().open {
        return;
    }
    let owner = {
        let c = world.resource::<Collab>();
        c.mode == Mode::Accounts && c.role == proto::Role::Owner
    };
    let away = world.resource::<Collab>().away();
    let (rows, live): (Vec<ContentEntry>, bool) = {
        let x = world.resource::<Xfer>();
        (x.list.values().cloned().collect(), x.live)
    };
    let mut open = true;
    let mut remove = None;
    let total: u64 = {
        let mut seen = HashSet::new();
        rows.iter().filter(|e| e.refused.is_none() && seen.insert(e.hash.clone())).map(|e| e.bytes).sum()
    };
    let height = (ctx.content_rect().height() - 220.0).clamp(120.0, 520.0);
    // a large interface in a small window leaves less than 560 points: the list keeps inside the screen with its frame
    let width = (ctx.content_rect().width() - 60.0).clamp(240.0, 560.0);
    let r = egui::Window::new("Общее содержимое карты").id(egui::Id::new("content_list")).open(&mut open).collapsible(false).resizable(false).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center()).default_width(width).max_width(width).show(ctx, |ui| {
        ui.set_max_width(width);
        let head = if away {
            "Перейдите на онлайн-вкладку, чтобы увидеть общее содержимое карты.".to_string()
        } else if !live {
            "Подключитесь к серверу или к комнате в меню «Онлайн», чтобы увидеть содержимое карты.".to_string()
        } else if rows.is_empty() {
            "Пока никто не ставил на карту вещей, которых нет в самой игре.".to_string()
        } else {
            {
                let n = rows.iter().filter(|e| e.refused.is_none()).count();
                format!("Модели, материалы и звуки, которые люди поставили на карту: {} {}, всего {}. Это только данные: программы и скрипты сервер не принимает.", n, crate::app::time::plural(n, "файл", "файла", "файлов"), store::mb(total))
            }
        };
        let r = ui.add(egui::Label::new(head).wrap());
        theme::mark(ui.ctx(), "content:list:head", r.rect);
        ui.add_space(6.0);
        egui::ScrollArea::vertical().id_salt("content_rows").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (k, e) in rows.iter().enumerate() {
                ui.horizontal(|ui| {
                    let when = crate::app::time::when(crate::app::time::from_unix(e.at));
                    let text = match &e.refused {
                        None => format!("{} — {}, {}\nдобавил(а) {}, {when}", e.path, kind_word(&e.path), store::mb(e.bytes), e.user),
                        Some(why) => format!("{} — не передан: {why}\nпоставил(а) {}, {when}", e.path, e.user),
                    };
                    let color = if e.refused.is_some() { theme::TEXT_DIM } else { theme::TEXT };
                    let w = ui.available_width() - if owner { 80.0 } else { 0.0 };
                    let r = ui.allocate_ui_with_layout(egui::vec2(w.max(120.0), 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.set_width(w.max(120.0));
                        ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap())
                    })
                    .inner;
                    theme::mark(ui.ctx(), format!("content:row:{k}"), r.rect);
                    if owner {
                        let b = ui.button("Убрать").on_hover_text("Убрать файл из общего содержимого: новым людям он больше не придёт. У тех, кто его уже получил, он останется.");
                        theme::mark(ui.ctx(), format!("content:remove:{k}"), b.rect);
                        if b.clicked() {
                            remove = Some(e.path.clone());
                        }
                    }
                });
                ui.separator();
            }
        });
    });
    if let Some(r) = r {
        theme::mark(ctx, "content:list", r.response.rect);
    }
    let mut x = world.resource_mut::<Xfer>();
    x.open = open;
    if let Some(p) = remove {
        x.send(&ToServer::Unshare { path: p });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_head_gives_its_box() {
        let mut b = vec![0u8; 200];
        b[..4].copy_from_slice(b"IDST");
        for (k, v) in [-10.0f32, -20.0, 0.0, 10.0, 20.0, 64.0].iter().enumerate() {
            b[104 + k * 4..108 + k * 4].copy_from_slice(&v.to_le_bytes());
        }
        assert_eq!(hull(&b), Some(([-10.0, -20.0, 0.0], [10.0, 20.0, 64.0])));
        b[116..120].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(hull(&b), None);
        assert_eq!(hull(b"IDST"), None);
    }

    #[test]
    fn model_files_come_first_and_one_file_under_two_paths_comes_once() {
        let n = |p: &str, h: &str| Need { path: p.into(), hash: h.into(), bytes: 1, alt: false, coming: false, local: None };
        let mut v = vec![n("materials/a.vtf", "1"), n("models/a.vvd", "2"), n("materials/a.vmt", "3"), n("models/a.mdl", "4"), n("models/b.mdl", "4")];
        v.sort_by(|a, b| (rank(&a.path), &a.path).cmp(&(rank(&b.path), &b.path)));
        let q = group(v);
        assert_eq!(q[0].iter().map(|n| n.path.as_str()).collect::<Vec<_>>(), ["models/a.mdl", "models/b.mdl"]);
        assert_eq!(q[1][0].path, "models/a.vvd");
        assert_eq!(q.back().unwrap()[0].path, "materials/a.vtf");
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh-content-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn put(root: &Path, rel: &str, data: &[u8]) -> PathBuf {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p
    }

    fn hex(data: &[u8]) -> String {
        proto::hash_hex(&store::sha256(data))
    }

    #[test]
    fn plain_textures_come_before_normal_maps_and_levels_of_detail() {
        let mut v = vec!["models/rh_m/lod/x.mdl", "materials/t/a_normal.vtf", "materials/t/a.vtf", "materials/t/a.vmt", "materials/t/a_mrao.vtf", "models/x.vvd", "models/x.mdl", "sound/a.wav"];
        v.sort_by_key(|p| (rank(p), p.to_string()));
        assert_eq!(v, ["models/x.mdl", "models/x.vvd", "materials/t/a.vmt", "sound/a.wav", "materials/t/a.vtf", "materials/t/a_mrao.vtf", "materials/t/a_normal.vtf", "models/rh_m/lod/x.mdl"]);
    }

    /// Frames sent until nothing more comes for a moment: (hash, offset, length).
    fn frames(out: &mpsc::Receiver<Vec<u8>>) -> Vec<([u8; 32], u64, usize)> {
        let mut v = Vec::new();
        while let Ok(f) = out.recv_timeout(Duration::from_millis(700)) {
            let (h, off, data) = proto::parse_part(&f[5..]).unwrap();
            v.push((h, off, data.len()));
        }
        v
    }

    #[test]
    fn files_go_one_after_another_without_waiting_and_inside_the_window() {
        let d = tmp("up");
        let files: Vec<Vec<u8>> = (0..4u8).map(|k| [b"VTF\0".to_vec(), vec![k; (3 << 20) - 4]].concat()).collect();
        let (out_tx, out) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let (ft, fr) = mpsc::channel();
        let prog = Arc::new(Mutex::new(UpProg::default()));
        let p = prog.clone();
        let t = std::thread::spawn(move || uploader(Arc::new(Vfs::build(&[])), out_tx, rx, p, ft));
        for (k, f) in files.iter().enumerate() {
            let src = put(&d, &format!("f{k}.vtf"), f);
            tx.send(UpMsg::Job(Job { hash: hex(f), rel: format!("materials/f{k}.vtf"), src: Some(src), from: 0, bytes: f.len() as u64 })).unwrap();
        }
        // not a word from the server yet: the next files start before the first is kept, up to the window
        let first = frames(&out);
        let sent: u64 = first.iter().map(|f| f.2 as u64).sum();
        assert!((WINDOW..WINDOW + proto::PART_MAX as u64).contains(&sent), "{sent}");
        let begun: HashSet<[u8; 32]> = first.iter().map(|f| f.0).collect();
        assert_eq!(begun.len(), 3);
        // two kept: the rest goes
        for f in &files[..2] {
            tx.send(UpMsg::Ack(hex(f), u64::MAX, Some(true))).unwrap();
        }
        let rest = frames(&out);
        let all: Vec<_> = first.into_iter().chain(rest).collect();
        for f in &files {
            let h = store::sha256(f);
            let mut at = 0;
            for (_, off, n) in all.iter().filter(|x| x.0 == h) {
                assert_eq!(*off, at, "pieces of one file in order");
                at += *n as u64;
            }
            assert_eq!(at, f.len() as u64);
        }
        for f in &files[2..] {
            tx.send(UpMsg::Ack(hex(f), u64::MAX, Some(true))).unwrap();
        }
        drop(tx);
        t.join().unwrap();
        let p = *prog.lock().unwrap();
        assert_eq!((p.done, p.sent), (4, 12 << 20));
        assert!(fr.try_recv().is_err(), "nothing let go");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn offers(sent: &mpsc::Receiver<Vec<u8>>) -> Vec<(Vec<FileOffer>, Vec<String>)> {
        sent.try_iter()
            .filter_map(|b| match proto::read_frame::<ToServer>(&mut b.as_slice(), proto::MAX_FRAME_UP).ok()? {
                proto::Frame::Msg(ToServer::Offer { files, missing }) => Some((files, missing)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn offers_go_a_few_at_a_time_and_a_busy_refusal_is_offered_again() {
        let mut world = World::new();
        world.init_resource::<Collab>();
        world.resource_mut::<Collab>().role = proto::Role::Editor;
        let (out, sent) = mpsc::channel();
        let (tx, jobs) = mpsc::channel();
        let (_ft, fr) = mpsc::channel();
        let mut x = Xfer { live: true, out: Some(out), ..Default::default() };
        x.up = Some(Up { tx, prog: Default::default(), fails: Mutex::new(fr) });
        for k in 0..100u32 {
            let f = FileOffer { path: format!("materials/t/{k:03}.vtf"), hash: format!("{k:064x}"), bytes: 10 };
            x.by_hash.insert(f.hash.clone(), (f.path.clone(), None, 10));
            x.offered.insert(f.path.clone(), f.hash.clone());
            x.to_offer.push_back(f);
        }
        world.insert_resource(x);
        let more = |w: &mut World| offer_more(&mut w.resource_mut::<Xfer>());
        more(&mut world);
        let o = offers(&sent);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].0.len(), OFFERING);
        more(&mut world);
        assert!(offers(&sent).is_empty(), "nothing more before the answer");
        // the server takes 40 and has no room for 8 more yet
        let want = o[0].0[..40].iter().map(|f| proto::Want { hash: f.hash.clone(), from: 0 }).collect();
        let refused = o[0].0[40..].iter().map(|f| proto::Refused { path: f.path.clone(), why: "busy".into(), text: "сначала дойдут файлы, что уже отправляются".into() }).collect();
        on_msg(&mut world, ToClient::Wanted { want, refused });
        assert_eq!(jobs.try_iter().count(), 40);
        assert_eq!(world.resource::<Xfer>().sending.len(), 40);
        assert!(world.resource::<Collab>().notes.is_empty(), "a busy server is no refusal to tell");
        more(&mut world);
        let o2 = offers(&sent);
        assert_eq!(o2.len(), 1);
        let again: HashSet<&str> = o2[0].0.iter().map(|f| f.path.as_str()).collect();
        let busy: HashSet<&str> = o[0].0[40..].iter().map(|f| f.path.as_str()).collect();
        assert_eq!(again, busy, "the refused ones go first, and only as many as there is room for");
        on_msg(&mut world, ToClient::Wanted { want: o2[0].0.iter().map(|f| proto::Want { hash: f.hash.clone(), from: 0 }).collect(), refused: vec![] });
        more(&mut world);
        assert!(offers(&sent).is_empty());
        // ten kept: ten more go, none offered before
        for f in &o[0].0[..10] {
            on_msg(&mut world, ToClient::Stored { hash: f.hash.clone(), ok: true, text: String::new() });
        }
        more(&mut world);
        let o3 = offers(&sent);
        assert_eq!(o3[0].0.len(), 10);
        let before: HashSet<&str> = o[0].0.iter().map(|f| f.path.as_str()).collect();
        assert!(o3[0].0.iter().all(|f| !before.contains(f.path.as_str())));
    }

    #[test]
    fn a_refused_line_makes_the_one_who_has_the_file_offer_it_again() {
        let mut world = World::new();
        world.init_resource::<Collab>();
        let mut x = Xfer { live: true, ..Default::default() };
        for p in ["materials/a.vtf", "materials/b.vtf", "materials/c.vtf"] {
            x.offered.insert(p.into(), format!("{:064x}", p.len() + p.as_bytes()[10] as usize));
        }
        // b is under way, c was refused for good
        let b = x.offered["materials/b.vtf"].clone();
        x.sending.insert(b);
        x.gave_up.insert("materials/c.vtf".into());
        world.insert_resource(x);
        let no = |p: &str| ContentEntry { path: p.into(), hash: String::new(), bytes: 0, user: "Гость".into(), at: 1, refused: Some("файла нет у того, кто поставил вещь".into()), coming: false };
        on_msg(&mut world, ToClient::Contents { entries: vec![no("materials/a.vtf"), no("materials/b.vtf"), no("materials/c.vtf")], full: false });
        let x = world.resource::<Xfer>();
        assert!(!x.offered.contains_key("materials/a.vtf"));
        assert!(x.offered.contains_key("materials/b.vtf") && x.offered.contains_key("materials/c.vtf"));
        assert!(x.scan_key.is_none() && x.redecide);
    }

    /// A map's content folder with a ground blend of its own, as the painter writes it.
    fn blend_folder(root: &Path) -> Vec<&'static str> {
        let vtf = crate::paint::flat_normal_vtf();
        for t in ["materials/mine/a.vtf", "materials/mine/b.vtf", "materials/mine/b_normal.vtf", "materials/mine/a_mrao.vtf", "materials/mine/b_mrao.vtf", "materials/rh_demo_te/flat_normal.vtf"] {
            put(root, t, &vtf);
        }
        let mut la = crate::paint::BlendLayer::plain("mine/a", "rock");
        la.mrao = Some("mine/a_mrao".into());
        let mut lb = crate::paint::BlendLayer::plain("mine/b", "dirt");
        lb.bump = Some("mine/b_normal".into());
        lb.pbr_bump = Some("mine/b_normal".into());
        lb.mrao = Some("mine/b_mrao".into());
        let out = crate::paint::blend_vmt_of(&la, &lb, Some("rh_demo_te/flat_normal"), Some("rh_demo_te/blend_a_b_pbr"));
        put(root, "materials/rh_demo_te/blend_a_b.vmt", out.text.as_bytes());
        put(root, "materials/rh_demo_te/blend_a_b_pbr.vmt", out.pbr.as_deref().unwrap().as_bytes());
        vec![
            "materials/rh_demo_te/blend_a_b.vmt",
            "materials/rh_demo_te/blend_a_b_pbr.vmt",
            "materials/mine/a.vtf",
            "materials/mine/b.vtf",
            "materials/mine/b_normal.vtf",
            "materials/mine/a_mrao.vtf",
            "materials/mine/b_mrao.vtf",
            "materials/rh_demo_te/flat_normal.vtf",
        ]
    }

    #[test]
    fn files_of_a_local_map_are_found_for_the_online_copy_with_what_they_name() {
        let d = tmp("roots");
        let own = d.join("together/s1/content");
        std::fs::create_dir_all(&own).unwrap();
        let other = d.join("maps/content");
        let want = blend_folder(&other);
        let vfs = Arc::new(Vfs::build(&[]));
        vfs.set_project(Some(own.clone()));
        let cache: Arc<Mutex<HashMap<Stamp, (String, u64)>>> = Default::default();
        let uses = Uses { materials: vec!["rh_demo_te/blend_a_b".into(), "rh_demo_te/nowhere".into()], ..Default::default() };
        let s = scan(vfs.clone(), uses.clone(), Some(Uses::default()), vec![other.clone()], Default::default(), cache.clone());
        let got: HashMap<&str, &Option<PathBuf>> = s.offers.iter().map(|(f, src)| (f.path.as_str(), src)).collect();
        for rel in &want {
            let src = got.get(rel).unwrap_or_else(|| panic!("{rel} not offered: {got:?}"));
            assert!(src.as_ref().is_some_and(|p| p.starts_with(&other)), "{rel} is read from the local map's folder");
        }
        assert_eq!(s.offers[0].0.path, "materials/rh_demo_te/blend_a_b.vmt", "materials before their textures");
        assert!(s.missing.is_empty(), "a file things of others need is not this editor's to call missing");
        let s = scan(vfs.clone(), uses.clone(), Some(Uses { materials: vec!["rh_demo_te/nowhere".into()], ..Default::default() }), vec![other.clone()], Default::default(), cache.clone());
        assert_eq!(s.missing, ["materials/rh_demo_te/nowhere.vmt"]);
        let s = scan(vfs.clone(), uses, None, vec![], Default::default(), cache.clone());
        assert!(s.offers.is_empty() && s.missing.len() == 2, "without the other folders: {:?}", s.missing);
        // a listed file the local map has with the same bytes is copied, not fetched
        let bytes = std::fs::read(other.join(want[0])).unwrap();
        let e = ContentEntry { path: want[0].into(), hash: hex(&bytes), bytes: bytes.len() as u64, user: "Хозяин".into(), at: 1, refused: None, coming: false };
        let other_bytes = ContentEntry { path: want[1].into(), hash: format!("{:064x}", 7), bytes: 5, user: "Хозяин".into(), at: 1, refused: None, coming: false };
        let n = decide(vfs, vec![e, other_bytes], ("m".into(), Index::default()), ("a".into(), Index::default()), cache, HashSet::new(), vec![other.clone()], Default::default());
        assert_eq!(n.len(), 2);
        assert_eq!(n.iter().find(|n| n.path == want[0]).unwrap().local.as_deref(), Some(other.join(want[0]).as_path()));
        assert!(n.iter().find(|n| n.path == want[1]).unwrap().local.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
