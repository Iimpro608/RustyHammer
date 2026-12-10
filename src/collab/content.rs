//! The map's shared content in the editor. Files things of the map need that this editor has and others may
//! not (anything but the game's own VPKs) are offered to the server and sent in the background; files on the
//! server's list that this editor lacks come into a pack of its library, «С сервера «…»», and the things that
//! use them are drawn again. See `STATUS_content.md`.
//!
//! Where a received file goes: the pack `server-<key>`, on for good, so it stays for every map. When this
//! editor has another file under the same path (an addon, a folder, the game), that one is left as it is and
//! the server's goes to `server-<key>-alt`, which is on only while connected to that server.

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
use crate::vfs::Vfs;

/// Part frames from the reader thread, taken on the next frame.
static PARTS: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
const INDEX: &str = "shared.json";
const PARTS_DIR: &str = ".parts";
/// Bytes asked for ahead of what has come.
const AHEAD: u64 = 3 << 20;
/// Bytes sent ahead of what the server said it has.
const WINDOW: u64 = 2 << 20;
const STALL: Duration = Duration::from_secs(30);
/// A listed file bigger than this is not fetched, whatever the server says.
const LOCAL_FILE: u64 = 1 << 30;
/// Bytes fetched in one session at most.
const LOCAL_TOTAL: u64 = 16 << 30;
/// Quiet after a change before what the map uses is looked at again.
const SETTLE: Duration = Duration::from_millis(600);
pub const LOADING_MAT: &str = "__loading_model";

/// A part frame from the server, straight from the connection's reader thread. More than asked for is
/// dropped; the download asks again when it stalls.
pub fn part_in(body: Vec<u8>) {
    let mut q = PARTS.lock().unwrap();
    if q.len() < (2 * AHEAD as usize) / proto::PART_MAX {
        q.push(body);
    }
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
    from: u64,
}

/// An answer about a file being sent: hash, bytes the server holds, and at the end whether it was kept.
type Ack = (String, u64, Option<bool>);

struct Up {
    jobs: mpsc::Sender<Job>,
    acks: mpsc::Sender<Ack>,
    /// Files given to send, files done with.
    prog: Arc<Mutex<(usize, usize)>>,
}

struct Scan {
    offers: Vec<FileOffer>,
    missing: Vec<String>,
    by_hash: HashMap<String, String>,
}

type Stamp = (String, String, u64, u64);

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
    dl: Option<Dl>,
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
    by_hash: HashMap<String, String>,
    offered: HashMap<String, String>,
    told: HashSet<String>,
    up: Option<Up>,
    out: Option<mpsc::Sender<Vec<u8>>>,
    hashes: Arc<Mutex<HashMap<Stamp, (String, u64)>>>,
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

    /// Files to fetch, those fetched, and whether the list itself is still being looked at.
    pub fn progress(&self) -> (usize, usize, bool) {
        (self.dl_total, self.dl_done, self.deciding.is_some())
    }

    pub fn sending(&self) -> (usize, usize) {
        self.up.as_ref().map(|u| *u.prog.lock().unwrap()).unwrap_or((0, 0))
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
            x.redecide = true;
            let by = plain(&by, 40);
            let n = paths.len();
            world.resource_mut::<Collab>().note(format!("{by} убрал(а) из общего содержимого карты: {}", if n == 1 { paths[0].clone() } else { format!("{n} файлов") }));
        }
        ToClient::Wanted { want, refused } => {
            for r in refused {
                let text = plain(&r.text, 300);
                world.resource_mut::<Collab>().note(format!("Не передано: {text}"));
            }
            // only files this editor offered on this connection, and only while it may add
            if !world.resource::<Collab>().role.can_edit() {
                return;
            }
            let x = world.resource::<Xfer>();
            let Some(up) = &x.up else { return };
            for w in want {
                if !x.offered.values().any(|h| *h == w.hash) {
                    continue;
                }
                let Some(rel) = x.by_hash.get(&w.hash) else { continue };
                if up.jobs.send(Job { hash: w.hash, rel: rel.clone(), from: w.from }).is_ok() {
                    up.prog.lock().unwrap().0 += 1;
                }
            }
        }
        ToClient::Got { hash, have } => {
            if let Some(up) = &world.resource::<Xfer>().up {
                let _ = up.acks.send((hash, have, None));
            }
        }
        ToClient::Stored { hash, ok, text } => {
            if let Some(up) = &world.resource::<Xfer>().up {
                let _ = up.acks.send((hash.clone(), u64::MAX, Some(ok)));
            }
            if !ok {
                let text = plain(&text, 300);
                world.resource_mut::<Collab>().note(format!("Не передано: {text}"));
            }
        }
        ToClient::NoPart { hash, text } => {
            let mut x = world.resource_mut::<Xfer>();
            if x.dl.as_ref().is_some_and(|d| d.hex == hash) {
                let d = x.dl.take().unwrap();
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

/// Which listed files this editor lacks (or has another of), off the frame.
fn decide(vfs: Arc<Vfs>, list: Vec<ContentEntry>, main: (String, Index), alt: (String, Index), cache: Arc<Mutex<HashMap<Stamp, (String, u64)>>>, failed: HashSet<String>) -> Vec<Need> {
    let mut out = Vec::new();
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
        out.push(Need { path: e.path, hash: e.hash, bytes: e.bytes, alt: alt_needed, coming: e.coming });
    }
    let mut budget = LOCAL_TOTAL;
    out.retain(|n| {
        let ok = n.bytes <= budget;
        budget = budget.saturating_sub(n.bytes);
        ok
    });
    // the model files first: from a model's head its box is drawn in the right size
    out.sort_by_key(|n| (!n.path.ends_with(".mdl"), !n.path.starts_with("models/"), n.path.ends_with(".vtf"), n.path.clone()));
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

/// What things of the map need, offered from what this editor has, off the frame.
fn scan(vfs: Arc<Vfs>, models: Vec<String>, materials: Vec<String>, sounds: Vec<String>, sky: Option<String>, cache: Arc<Mutex<HashMap<Stamp, (String, u64)>>>) -> Scan {
    let (items, gaps) = crate::content::sendpack::closure(&vfs, &models, &materials, &sounds, sky.as_deref());
    let mut s = Scan { offers: Vec::new(), missing: Vec::new(), by_hash: HashMap::new() };
    for it in items {
        let Ok(path) = store::clean_path(&it.rel) else { continue };
        let Some((hash, bytes)) = local_hash(&vfs, &it.rel, &cache) else { continue };
        s.by_hash.insert(hash.clone(), it.rel.clone());
        s.offers.push(FileOffer { path, hash, bytes });
    }
    s.missing = gaps.into_iter().filter_map(|g| store::clean_path(&g.rel).ok()).collect();
    s
}

/// Sends the wanted files, one at a time, never more than `WINDOW` ahead of what the server said it has.
fn uploader(vfs: Arc<Vfs>, out: mpsc::Sender<Vec<u8>>, jobs: mpsc::Receiver<Job>, acks: mpsc::Receiver<Ack>, prog: Arc<Mutex<(usize, usize)>>) {
    let done = |prog: &Arc<Mutex<(usize, usize)>>| prog.lock().unwrap().1 += 1;
    while let Ok(job) = jobs.recv() {
        // answers about earlier files are no use now
        while acks.try_recv().is_ok() {}
        let Some(data) = vfs.read(&job.rel) else {
            done(&prog);
            continue;
        };
        let h = store::sha256(&data);
        // changed on disk since it was offered: the next look at the map offers it again
        if proto::hash_hex(&h) != job.hash || job.from >= data.len() as u64 {
            done(&prog);
            continue;
        }
        let mut acked = job.from;
        let mut at = job.from;
        let mut finished = false;
        'send: while at < data.len() as u64 {
            while at - acked > WINDOW {
                match acks.recv_timeout(Duration::from_secs(60)) {
                    Ok((hh, have, stored)) if hh == job.hash => {
                        if stored.is_some() {
                            finished = true;
                            break 'send;
                        }
                        acked = acked.max(have.min(at));
                    }
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => break 'send,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            let end = (at as usize + proto::PART_MAX).min(data.len());
            if out.send(proto::encode_part(&h, at, &data[at as usize..end])).is_err() {
                return;
            }
            at = end as u64;
            crate::idle::wake();
        }
        while !finished {
            match acks.recv_timeout(Duration::from_secs(120)) {
                Ok((hh, _, Some(_))) if hh == job.hash => finished = true,
                Ok(_) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        done(&prog);
        crate::idle::wake();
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
        PARTS.lock().unwrap().clear();
        return;
    }
    take_parts(world);
    pump_downloads(world);
    if role.can_edit() {
        pump_offers(world);
    }
    let due = {
        let x = world.resource::<Xfer>();
        !x.arrived.is_empty() && (x.dl.is_none() && x.queue.is_empty() || x.arrived_at.is_some_and(|t| t.elapsed() > Duration::from_millis(1500)))
    };
    if due {
        refresh(world);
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
    x.key = key;
    x.title = title;
    x.source = source;
    x.out = out.clone();
    // the list came with the welcome, before the map was live: it stands
    x.redecide = true;
    x.queue.clear();
    x.dl = None;
    x.dl_total = 0;
    x.dl_done = 0;
    x.failed.clear();
    x.offered.clear();
    x.by_hash.clear();
    x.scan_key = None;
    x.changed_at = None;
    x.up = None;
    if let (Some(out), Some(vfs)) = (out, vfs) {
        let (jt, jr) = mpsc::channel();
        let (at, ar) = mpsc::channel();
        let prog = Arc::new(Mutex::new((0, 0)));
        let p = prog.clone();
        if std::thread::Builder::new().name("content-up".into()).spawn(move || uploader(vfs, out, jr, ar, p)).is_ok() {
            x.up = Some(Up { jobs: jt, acks: at, prog });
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
    x.dl = None;
    x.queue.clear();
    x.deciding = None;
    x.scanning = None;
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

fn take_parts(world: &mut World) {
    let parts: Vec<Vec<u8>> = std::mem::take(&mut *PARTS.lock().unwrap());
    if parts.is_empty() {
        return;
    }
    let mut x = world.resource_mut::<Xfer>();
    for body in parts {
        let Some(d) = x.dl.as_mut() else { break };
        let Some((h, off, data)) = proto::parse_part(&body) else { continue };
        if h != d.hash || off != d.have || d.have + data.len() as u64 > d.bytes {
            // a piece of an earlier request after a re-ask, or one out of order: asked again from here
            if h == d.hash && off > d.have {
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
    if x.dl.as_ref().is_some_and(|d| d.have == d.bytes) {
        let d = x.dl.take().unwrap();
        finish_download(&mut x, d);
    }
}

fn finish_download(x: &mut Xfer, d: Dl) {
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
    // a file of the wrong kind for its name is not put in, whoever sent it
    let head = std::fs::File::open(&part).and_then(|mut f| {
        let mut b = vec![0u8; 64];
        let n = f.read(&mut b)?;
        b.truncate(n);
        Ok(b)
    });
    let text_ok = targets.iter().any(|t| t.0.ends_with(".vmt")) && std::fs::read(&part).map(|b| !b.contains(&0) && std::str::from_utf8(&b).is_ok()).unwrap_or(false);
    let mut placed = Vec::new();
    for (path, alt) in &targets {
        let fits = head.as_ref().is_ok_and(|h| store::looks_like(path, h)) && (!path.ends_with(".vmt") || text_ok);
        if !fits {
            crate::wlog!("общее содержимое: {path} — внутри не то, что обещает имя файла, не взят");
            continue;
        }
        let Some(id) = x.pack_id(*alt) else { continue };
        match place(&part, id, &x.title, &x.source, path, &hex, *alt) {
            Ok(()) => placed.push(path.clone()),
            Err(e) => crate::wlog!("общее содержимое: {path} не записан: {e}"),
        }
    }
    let _ = std::fs::remove_file(&part);
    if !placed.is_empty() {
        crate::wlog!("общее содержимое: получено {}", placed.join(", "));
        x.arrived.extend(placed);
        x.arrived_at.get_or_insert_with(Instant::now);
    }
}

/// Copies a received file to its game path inside the pack and notes it in the pack's index.
fn place(part: &Path, id: String, title: &str, source: &str, path: &str, hex: &str, alt: bool) -> Result<(), String> {
    let clean = store::clean_path(path).map_err(|r| r.text)?;
    let title = if alt { format!("{title}: другие файлы") } else { title.to_string() };
    let dir = ensure_pack(&id, &title, source, true)?;
    let to = dir.join(&clean);
    if !to.starts_with(&dir) {
        return Err("путь выходит за папку набора".into());
    }
    let tmp = to.with_extension("rh-part");
    std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::copy(part, &tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &to).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    let mut i = read_index(&dir);
    let bytes = std::fs::metadata(&to).map(|m| m.len()).unwrap_or(0);
    i.files.insert(clean, (hex.to_string(), bytes));
    write_index(&dir, &i)
}

fn pump_downloads(world: &mut World) {
    // the list changed: what this editor lacks is looked at again, off the frame
    let start = {
        let x = world.resource::<Xfer>();
        x.listed && x.redecide && x.deciding.is_none()
    };
    if start {
        let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
        let mut x = world.resource_mut::<Xfer>();
        x.redecide = false;
        let list: Vec<ContentEntry> = x.list.values().cloned().collect();
        let (Some(m), Some(a)) = (x.pack_id(false), x.pack_id(true)) else { return };
        let main = (m.clone(), read_index(&pack_dir(&m)));
        let alt = (a.clone(), read_index(&pack_dir(&a)));
        let (cache, failed) = (x.hashes.clone(), x.failed.clone());
        let (tx, rx) = mpsc::channel();
        x.deciding = Some(Mutex::new(rx));
        std::thread::spawn(move || {
            let _ = tx.send(decide(vfs, list, main, alt, cache, failed));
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
        x.dl_total = x.dl_done + x.dl.iter().count() + fresh.len();
        x.queue = fresh;
        let pending: Vec<String> = pending_paths(&x).into_iter().collect();
        drop(x);
        boxes(world, &pending);
    }
    let mut x = world.resource_mut::<Xfer>();
    if x.dl.is_none() {
        while let Some(group) = x.queue.pop_front() {
            match begin(&x, group) {
                Ok(d) => {
                    x.dl = Some(d);
                    break;
                }
                Err((hex, e)) => {
                    x.dl_done += 1;
                    x.failed.insert(hex);
                    crate::wlog!("общее содержимое: {e}");
                }
            }
        }
    }
    let Some(d) = x.dl.as_mut() else { return };
    if d.last.elapsed() > STALL {
        d.asked = d.have;
        d.last = Instant::now();
    }
    let mut asks = Vec::new();
    d.asked = d.asked.max(d.have);
    while d.asked < d.bytes && d.asked - d.have < AHEAD {
        let len = proto::FETCH_MAX.min(d.bytes - d.asked);
        asks.push(ToServer::Fetch { hash: d.hex.clone(), from: d.asked, len });
        d.asked += len;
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

/// Offers what the map uses once it has been still for a moment.
fn pump_offers(world: &mut World) {
    let Some(key) = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)) else { return };
    {
        let mut x = world.resource_mut::<Xfer>();
        if !x.listed {
            return;
        }
        if x.scan_key != Some(key) {
            if x.changed_at.is_none() {
                x.changed_at = Some(Instant::now());
            }
        }
    }
    let start = {
        let x = world.resource::<Xfer>();
        x.scan_key != Some(key) && x.scanning.is_none() && x.changed_at.is_some_and(|t| t.elapsed() >= SETTLE || x.scan_key.is_none())
    };
    if start {
        let Some(vfs) = world.get_resource::<Lib>().map(|l| l.vfs.clone()) else { return };
        let (models, materials, sounds, sky) = {
            let ed = world.resource::<Editor>();
            let r = crate::content::refs(&ed.doc);
            let mut materials: Vec<String> = r.materials.keys().filter(|m| !m.is_empty() && !m.starts_with("tools/")).cloned().collect();
            // the ground palette's own tiles: the others need their pictures before anything is painted with them
            for m in ed.doc.world_key(crate::paint::KEY).unwrap_or_default().split(';').map(|m| m.trim().to_ascii_lowercase()) {
                if !m.is_empty() && !materials.contains(&m) {
                    materials.push(m);
                }
            }
            (r.models.keys().cloned().collect::<Vec<_>>(), materials, r.sounds.keys().cloned().collect::<Vec<_>>(), ed.doc.world_key("skyname"))
        };
        let mut x = world.resource_mut::<Xfer>();
        x.scan_key = Some(key);
        x.changed_at = None;
        let cache = x.hashes.clone();
        let (tx, rx) = mpsc::channel();
        x.scanning = Some(Mutex::new(rx));
        std::thread::spawn(move || {
            let _ = tx.send(scan(vfs, models, materials, sounds, sky, cache));
            crate::idle::wake();
        });
    }
    let got = world.resource::<Xfer>().scanning.as_ref().and_then(|r| r.lock().unwrap().try_recv().ok());
    let Some(s) = got else { return };
    let mut notes = Vec::new();
    let mut x = world.resource_mut::<Xfer>();
    x.scanning = None;
    x.by_hash.extend(s.by_hash);
    let mut files = Vec::new();
    for f in s.offers {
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
        if x.offered.get(&f.path) == Some(&f.hash) {
            continue;
        }
        x.offered.insert(f.path.clone(), f.hash.clone());
        files.push(f);
    }
    let mut missing = Vec::new();
    for m in s.missing {
        if !x.list.contains_key(&m) && !x.offered.contains_key(&m) {
            x.offered.insert(m.clone(), String::new());
            missing.push(m);
        }
    }
    let mut files = files.into_iter().peekable();
    let mut missing = missing.into_iter().peekable();
    while files.peek().is_some() || missing.peek().is_some() {
        let f: Vec<FileOffer> = files.by_ref().take(proto::OFFER_MAX).collect();
        let m: Vec<String> = missing.by_ref().take(proto::OFFER_MAX).collect();
        x.send(&ToServer::Offer { files: f, missing: m });
    }
    drop(x);
    for n in notes {
        world.resource_mut::<Collab>().note(n);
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
        batch.materials.push((LOADING_MAT.to_string(), crate::scene::MatCpu { tex1: crate::scene::TexRef::White, tex2: None, tint: [0.45, 0.72, 1.0, 1.0], mode: crate::scene::Mode::Opaque, xf1: crate::scene::IDENT, xf2: crate::scene::IDENT, unlit: false, multiply2: false, nofog: false, bump: None, envmap_mask: None, detail: None, shine: 0.0, shine_mask: crate::material::ShineMask::None, relief_spec: None, glow: false, motion: [0.0; 3], anim: [1.0, 0.0] }));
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
    let (up_total, up_done) = x.sending();
    serde_json::json!({
        "live": x.live,
        "key": x.key,
        "list": x.list.values().collect::<Vec<_>>(),
        "fetch_total": x.dl_total,
        "fetch_done": x.dl_done,
        "fetching": x.dl.as_ref().map(|d| serde_json::json!({"hash": d.hex, "have": d.have, "bytes": d.bytes, "paths": d.targets.iter().map(|t| &t.0).collect::<Vec<_>>()})),
        "queued": x.queue.iter().flatten().map(|n| &n.path).collect::<Vec<_>>(),
        "deciding": x.deciding.is_some(),
        "boxed": x.boxed.keys().collect::<Vec<_>>(),
        "send_total": up_total,
        "send_done": up_done,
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
    let (total, done, looking) = x.progress();
    let (up_total, up_done) = x.sending();
    let mut lines = Vec::new();
    if total > done {
        lines.push(format!("Загружается содержимое: {} из {total}", done + 1));
    } else if looking && !x.list.is_empty() {
        lines.push("Проверяется общее содержимое карты…".to_string());
    }
    if up_total > up_done {
        lines.push(format!("Отправляется содержимое: {} из {up_total}", up_done + 1));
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
        let n = |p: &str, h: &str| Need { path: p.into(), hash: h.into(), bytes: 1, alt: false, coming: false };
        let mut v = vec![n("materials/a.vtf", "1"), n("models/a.vvd", "2"), n("materials/a.vmt", "3"), n("models/a.mdl", "4"), n("models/b.mdl", "4")];
        v.sort_by_key(|n| (!n.path.ends_with(".mdl"), !n.path.starts_with("models/"), n.path.ends_with(".vtf"), n.path.clone()));
        let q = group(v);
        assert_eq!(q[0].iter().map(|n| n.path.as_str()).collect::<Vec<_>>(), ["models/a.mdl", "models/b.mdl"]);
        assert_eq!(q[1][0].path, "models/a.vvd");
        assert_eq!(q.back().unwrap()[0].path, "materials/a.vtf");
    }
}
