//! The shared-editing server: holds the map, applies every change in one order, tells everyone, saves.
//!
//! One thread owns the document and decides; each connection has a reader and a writer thread that only
//! move frames. Accepted changes go to a journal beside the map before anyone hears of them, so a killed
//! server comes back with every change it confirmed; the map file itself is only ever replaced whole.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::proto::{self, CatchUp, Fact, Frame, Item, Peer, ToClient, ToServer};
use crate::doc::{Doc, NetKey, NetState};

pub const COLORS: [[u8; 3]; 10] = [
    [235, 87, 70],
    [64, 156, 245],
    [80, 200, 90],
    [240, 190, 40],
    [185, 100, 230],
    [40, 205, 205],
    [245, 125, 185],
    [255, 140, 40],
    [160, 215, 60],
    [150, 115, 80],
];

/// A connection that has not given the room code in this time is dropped.
const HELLO_TIME: Duration = Duration::from_secs(10);
/// Every side pings this often; one silent for `QUIET` is gone.
const PING_EVERY: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_secs(30);
/// Wrong codes from one address before it waits a minute.
const MAX_WRONG: u32 = 5;
/// An editor that does not take what is sent to it is dropped past this, so a stalled one cannot make
/// the server hold the whole map again and again for it.
const MAX_QUEUED: usize = 512 << 20;
/// Changes kept in memory for editors that come back after a lost connection.
const LOG_BYTES: usize = 256 << 20;
const LOG_ITEMS: usize = 100_000;
/// Ranges of ids one editor session can ask for.
const MAX_LEASES: usize = 64;

#[derive(Clone, Debug)]
pub struct Options {
    pub map: PathBuf,
    pub bind: IpAddr,
    pub port: u16,
    pub code: String,
    pub autosave: Duration,
    /// Where the previous versions of the map go; the editor's usual backup folder when none.
    pub backups: Option<PathBuf>,
    /// When `port` is taken, take one of the next few instead.
    pub any_port: bool,
}

/// What the person who started the server sees of it.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    pub map: String,
    pub port: u16,
    pub bind: String,
    pub code: String,
    pub seq: u64,
    pub saved_seq: u64,
    pub people: Vec<Peer>,
    pub last_save: Option<String>,
    pub save_error: Option<String>,
    pub note: Vec<String>,
}

pub struct Handle {
    pub port: u16,
    pub status: Arc<Mutex<Status>>,
    stop: Sender<Ev>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Handle {
    /// Saves and stops; returns once the map is written.
    pub fn stop(mut self) {
        let _ = self.stop.send(Ev::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

enum Ev {
    New(u32, TcpStream, IpAddr, Arc<AtomicBool>, String),
    Msg(u32, ToServer),
    /// A hello whose room-code proof its reader already checked.
    Hello(u32, ToServer, bool),
    Gone(u32, String),
    Stop,
}

struct Conn {
    tx: Sender<Arc<Vec<u8>>>,
    queued: Arc<AtomicUsize>,
    stream: TcpStream,
    ip: IpAddr,
    authed: Arc<AtomicBool>,
    since: Instant,
    seen: Instant,
    peer: Option<Peer>,
    session: Option<String>,
    looks: (Instant, u32),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SessionRec {
    leases: Vec<[u64; 2]>,
    max_op: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Saved {
    sha: String,
    size: u64,
    seq: u64,
}

/// `state.json` beside the journal: what the map file on disk is, and what must survive a restart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct State {
    format: u32,
    line: String,
    saved: Option<Saved>,
    /// Written before the map is replaced, so a stop between the two names the new file too.
    saving: Option<Saved>,
    id_floor: u64,
    sessions: HashMap<String, SessionRec>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    seq: u64,
    session: String,
    peer: u32,
    op: u64,
    items: Vec<Item>,
}

struct Core {
    doc: Doc,
    map: PathBuf,
    dir: PathBuf,
    opts: Options,
    state: State,
    seq: u64,
    log: VecDeque<(Entry, usize)>,
    log_bytes: usize,
    journal: std::fs::File,
    journal_dirty: bool,
    conns: HashMap<u32, Conn>,
    holds: HashMap<u64, u32>,
    held: HashMap<u32, BTreeSet<u64>>,
    /// Every entity and brush id that existed while this server ran: one can be made again (an undone
    /// removal) by anyone, a new one only inside its maker's range.
    known: HashSet<u64>,
    /// Per session, how far the stream of changes to its last connection went.
    reached: HashMap<String, u64>,
    /// Every id written inside a brush (its own and its sides') → that brush.
    inner: HashMap<u64, u64>,
    /// Brush entity → its brushes, for holding a built part as one; made again when the brushes change.
    owners: std::cell::RefCell<(u64, HashMap<u64, Vec<u64>>)>,
    /// Map name (lower case) → the change that last gave it to something, and whose session that was.
    name_at: HashMap<String, (u64, String)>,
    wrong: HashMap<IpAddr, (u32, Instant)>,
    next_peer: u32,
    last_change: Option<Instant>,
    last_save: Instant,
    disk: Option<crate::doc::Stamp>,
    status: Arc<Mutex<Status>>,
    lock: Option<std::fs::File>,
}

/// The aside that carries the groups file.
pub const GROUPS: &str = "groups";

/// The map name (`targetname`, lower case) a state gives its thing, if any.
fn map_name(st: &NetState) -> Option<String> {
    let kv = match st {
        NetState::Ent(Some(e)) => &e.kv,
        NetState::Head(Some(h)) => &h.kv,
        NetState::Solid(Some(_), crate::doc::SolidOwner::New { kv, .. }) => kv,
        _ => return None,
    };
    kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("targetname")).map(|(_, v)| v.to_ascii_lowercase()).filter(|v| !v.is_empty())
}

fn log_line(dir: &Path, s: &str) {
    let line = format!("{} {s}", crate::doc::chrono_stamp());
    eprintln!("{line}");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("server.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// The folder beside the map that holds the journal and the server's state: `<map>.together`.
pub fn side_dir(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    map.with_file_name(format!("{stem}.together"))
}

/// Writes through a file beside the target, flushed to disk before the rename, so the target is the old
/// file or the new one and never part of either.
pub fn write_durable(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.rh-tmp", path.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()));
    {
        let mut f = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.write_all(bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
        f.sync_all().map_err(|e| format!("{}: {e}", tmp.display()))?;
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", path.display())
    })
}

#[cfg(windows)]
fn lock_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).share_mode(0).open(path)
}

#[cfg(not(windows))]
fn lock_file(path: &Path) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)
}

/// Starts a server for `opts.map`: reads it, replays the journal, binds the port. Errors are sentences.
pub fn start(opts: Options) -> Result<Handle, String> {
    let map = std::path::absolute(&opts.map).unwrap_or(opts.map.clone());
    let dir = side_dir(&map);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не создать папку {}: {e}", dir.display()))?;
    let lock = lock_file(&dir.join("server.lock")).map_err(|_| "Эта карта уже открыта для общей правки (другое окно или сервер на этом компьютере). Закройте его или подключитесь к нему.".to_string())?;
    let tries = if opts.any_port && opts.port != 0 { 20 } else { 1 };
    let mut bound = Err("порт не выбран".to_string());
    for k in 0..tries {
        let p = opts.port.saturating_add(k);
        match TcpListener::bind(SocketAddr::new(opts.bind, p)) {
            Ok(l) => {
                bound = Ok(l);
                break;
            }
            Err(e) => {
                let busy = matches!(e.kind(), std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied);
                bound = Err(match e.kind() {
                    std::io::ErrorKind::AddrInUse if tries > 1 => format!("Порты {}–{p} заняты другими программами", opts.port),
                    std::io::ErrorKind::AddrInUse => format!("Порт {p} уже занят другой программой. Выберите другой номер порта."),
                    std::io::ErrorKind::PermissionDenied => format!("Windows не дала открыть порт {p}. Выберите другой номер порта."),
                    _ => format!("Порт {p} не открылся: {e}"),
                });
                if !busy {
                    break;
                }
            }
        }
    }
    let listener = bound?;
    let mut core = Core::open(map.clone(), dir.clone(), opts.clone())?;
    core.lock = Some(lock);
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    {
        let mut st = core.status.lock().unwrap();
        st.port = port;
        st.bind = opts.bind.to_string();
    }
    log_line(&dir, &format!("общая правка: порт {}:{port}, карта {}, изменение {}", opts.bind, map.display(), core.seq));
    let (tx, rx) = mpsc::channel::<Ev>();
    let live = Arc::new(AtomicUsize::new(0));
    {
        let tx = tx.clone();
        let live = live.clone();
        let code = opts.code.clone();
        std::thread::Builder::new()
            .name("together-accept".into())
            .spawn(move || accept_loop(listener, tx, live, code))
            .map_err(|e| e.to_string())?;
    }
    let status = core.status.clone();
    let thread = std::thread::Builder::new()
        .name("together-core".into())
        .spawn(move || core.run(rx, live))
        .map_err(|e| e.to_string())?;
    Ok(Handle { port, status, stop: tx, thread: Some(thread) })
}

fn accept_loop(listener: TcpListener, tx: Sender<Ev>, live: Arc<AtomicUsize>, code: String) {
    let mut next = 1u32;
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let Ok(addr) = stream.peer_addr() else { continue };
        if live.load(Ordering::SeqCst) >= proto::MAX_CONNECTIONS {
            let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
            let _ = proto::write_json(&mut stream, &ToClient::Refuse { why: "full".into(), text: "К этой карте уже подключено слишком много людей.".into() });
            continue;
        }
        live.fetch_add(1, Ordering::SeqCst);
        let _ = stream.set_nodelay(true);
        let id = next;
        next = next.wrapping_add(1).max(1);
        let authed = Arc::new(AtomicBool::new(false));
        let Ok(read_half) = stream.try_clone() else {
            live.fetch_sub(1, Ordering::SeqCst);
            continue;
        };
        let nonce = proto::random_hex(16);
        {
            let tx = tx.clone();
            let authed = authed.clone();
            let (nonce, code) = (nonce.clone(), code.clone());
            let _ = std::thread::Builder::new().name("together-read".into()).spawn(move || read_loop(id, read_half, tx, authed, nonce, code));
        }
        if tx.send(Ev::New(id, stream, addr.ip(), authed, nonce)).is_err() {
            return;
        }
    }
}

/// Reads one connection. The room-code proof costs on purpose; it is checked here, so a stream of wrong
/// codes slows only its own connection, not the changes of everyone else.
fn read_loop(id: u32, stream: TcpStream, tx: Sender<Ev>, authed: Arc<AtomicBool>, nonce: String, code: String) {
    let _ = stream.set_read_timeout(Some(QUIET));
    let mut r = std::io::BufReader::with_capacity(64 << 10, stream);
    loop {
        let max = if authed.load(Ordering::SeqCst) { proto::MAX_FRAME_UP } else { proto::MAX_FRAME_HELLO };
        match proto::read_frame::<ToServer>(&mut r, max) {
            Ok(Frame::Msg(m)) => {
                let ev = match &m {
                    ToServer::Hello { proof, .. } if !authed.load(Ordering::SeqCst) => {
                        let want = proto::proof(&nonce, &code);
                        let same = want.len() == proof.len() && want.bytes().zip(proof.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0;
                        Ev::Hello(id, m, same)
                    }
                    _ => Ev::Msg(id, m),
                };
                if tx.send(ev).is_err() {
                    return;
                }
            }
            Ok(Frame::Map(_)) => {
                let _ = tx.send(Ev::Gone(id, "map frame from an editor".into()));
                return;
            }
            Err(e) => {
                let _ = tx.send(Ev::Gone(id, e.to_string()));
                return;
            }
        }
    }
}

fn write_loop(mut stream: TcpStream, rx: Receiver<Arc<Vec<u8>>>, queued: Arc<AtomicUsize>) {
    let _ = stream.set_write_timeout(Some(QUIET));
    while let Ok(buf) = rx.recv() {
        let n = buf.len();
        if stream.write_all(&buf).is_err() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return;
        }
        queued.fetch_sub(n, Ordering::SeqCst);
    }
}

fn read_state(dir: &Path) -> Option<State> {
    let t = std::fs::read_to_string(dir.join("state.json")).ok()?;
    serde_json::from_str(&t).ok()
}

/// Journal entries that read whole, and the byte length they take; a torn last line is left out.
fn read_journal(path: &Path) -> (Vec<Entry>, u64, bool) {
    let Ok(bytes) = std::fs::read(path) else { return (Vec::new(), 0, false) };
    let mut out = Vec::new();
    let mut good = 0u64;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let Some(nl) = bytes[pos..].iter().position(|&b| b == b'\n') else { break };
        match serde_json::from_slice::<Entry>(&bytes[pos..pos + nl]) {
            Ok(e) => out.push(e),
            Err(_) => break,
        }
        pos += nl + 1;
        good = pos as u64;
    }
    let torn = good < bytes.len() as u64;
    (out, good, torn)
}

impl Core {
    fn open(map: PathBuf, dir: PathBuf, opts: Options) -> Result<Core, String> {
        let bytes = std::fs::read(&map).map_err(|e| format!("Карта не читается: {} ({e})", map.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| "В карте есть текст не в кодировке UTF-8: её нельзя открыть для общей правки без потерь".to_string())?;
        let sha = super::sha::hex(text.as_bytes());
        let mut doc = Doc::from_text(map.clone(), text).map_err(|e| format!("Карта повреждена: {e}"))?;
        if let Ok(g) = std::fs::read_to_string(crate::tools::groups_file(&map)) {
            doc.set_aside(GROUPS, Some(g));
        }
        let mut notes = Vec::new();
        let journal_path = dir.join("journal.log");
        let mut state = read_state(&dir).unwrap_or_default();
        let base = match (&state.saved, &state.saving) {
            (Some(s), _) if s.sha == sha => Some(s.seq),
            (_, Some(s)) if s.sha == sha => Some(s.seq),
            _ => None,
        };
        let fresh = state.line.is_empty();
        let base_seq = match base {
            Some(s) => s,
            None if fresh => 0,
            None => {
                // the map was written by something else since: it is the truth now, the journal belongs to the old file
                let kept = dir.join(format!("journal.{}.old", crate::doc::chrono_stamp()));
                let _ = std::fs::rename(&journal_path, &kept);
                notes.push(format!("Карту изменили не через общую правку; прежний журнал отложен в {}", kept.display()));
                state.line.clear();
                state.saved.as_ref().map_or(0, |s| s.seq) + 1
            }
        };
        if state.line.is_empty() {
            state.line = proto::random_hex(8);
        }
        state.format = 1;
        state.saving = None;
        state.saved = Some(Saved { sha, size: std::fs::metadata(&map).map(|m| m.len()).unwrap_or(0), seq: base_seq });
        let (entries, good, torn) = read_journal(&journal_path);
        if torn {
            notes.push("Последняя запись журнала оборвана (сервер был остановлен посреди записи) — она не применена".into());
        }
        let mut seq = base_seq;
        let mut log = VecDeque::new();
        let mut log_bytes = 0;
        let mut applied = 0;
        let mut name_at = HashMap::new();
        for e in entries {
            if e.seq <= base_seq {
                continue;
            }
            // the groups file is written before the map: when the map write failed after it, the file is
            // ahead of the journal; the journal decides
            for it in &e.items {
                if let (NetKey::Aside(k), NetState::Aside(t)) = (&it.key, &it.before) {
                    doc.set_aside(k, t.clone());
                }
            }
            if e.seq != seq + 1 || check(&doc, &e.items).is_err() || apply(&mut doc, &e.items).is_err() {
                let kept = dir.join(format!("journal.{}.broken", crate::doc::chrono_stamp()));
                let _ = std::fs::copy(&journal_path, &kept);
                notes.push(format!("Журнал не сходится с картой с изменения {}; он отложен в {}", e.seq, kept.display()));
                break;
            }
            seq = e.seq;
            for it in &e.items {
                if let Some(n) = map_name(&it.after).filter(|n| map_name(&it.before).as_ref() != Some(n)) {
                    name_at.insert(n, (e.seq, e.session.clone()));
                }
            }
            let rec = state.sessions.entry(e.session.clone()).or_default();
            rec.max_op = rec.max_op.max(e.op);
            let n = serde_json::to_vec(&e.items).map(|v| v.len()).unwrap_or(0);
            log_bytes += n;
            log.push_back((e, n));
            applied += 1;
        }
        let journal = std::fs::OpenOptions::new().create(true).append(true).read(true).open(&journal_path).map_err(|e| format!("Журнал {}: {e}", journal_path.display()))?;
        if journal.metadata().map(|m| m.len()).unwrap_or(0) != good {
            let _ = journal.set_len(good);
        }
        let mut known = HashSet::new();
        known.extend(doc.points().map(|(id, _)| id));
        known.extend(doc.solids().map(|(id, _)| id));
        known.extend(doc.heads().into_iter().map(|(id, _)| id));
        let mut inner = HashMap::new();
        for (sid, _) in doc.solids() {
            for i in doc.solid(sid).map(crate::doc::text_ids).unwrap_or_default() {
                inner.insert(i, sid);
            }
        }
        known.extend(inner.keys().copied());
        state.id_floor = state.id_floor.max(doc.id_floor());
        doc.track_net(false);
        let status = Arc::new(Mutex::new(Status { map: map.display().to_string(), code: opts.code.clone(), seq, saved_seq: base_seq, note: notes.clone(), ..Default::default() }));
        let disk = crate::doc::stamp(&map);
        let core = Core {
            doc,
            map,
            dir,
            opts,
            state,
            seq,
            log,
            log_bytes,
            journal,
            journal_dirty: false,
            conns: HashMap::new(),
            holds: HashMap::new(),
            held: HashMap::new(),
            known,
            reached: HashMap::new(),
            inner,
            owners: Default::default(),
            name_at,
            wrong: HashMap::new(),
            next_peer: 1,
            last_change: (applied > 0).then(Instant::now),
            last_save: Instant::now(),
            disk,
            status,
            lock: None,
        };
        for n in &notes {
            log_line(&core.dir, n);
        }
        if applied > 0 {
            log_line(&core.dir, &format!("из журнала восстановлено изменений: {applied} (до {seq})"));
        }
        core.write_state()?;
        Ok(core)
    }

    fn write_state(&self) -> Result<(), String> {
        let t = serde_json::to_vec_pretty(&self.state).map_err(|e| e.to_string())?;
        write_durable(&self.dir.join("state.json"), &t)
    }

    fn run(mut self, rx: Receiver<Ev>, live: Arc<AtomicUsize>) {
        let mut last_tick = Instant::now();
        let mut last_ping = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(Ev::Stop) => break,
                Ok(Ev::New(id, stream, ip, authed, nonce)) => self.on_new(id, stream, ip, authed, nonce),
                Ok(Ev::Msg(id, m)) => self.on_msg(id, m, false),
                Ok(Ev::Hello(id, m, ok)) => self.on_msg(id, m, ok),
                Ok(Ev::Gone(id, why)) => self.drop_conn(id, &why, &live),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            if last_tick.elapsed() >= Duration::from_millis(500) {
                last_tick = Instant::now();
                self.tick(&live, &mut last_ping);
            }
        }
        if self.seq != self.state.saved.as_ref().map_or(0, |s| s.seq) {
            self.save_now("при остановке");
        }
        let ids: Vec<u32> = self.conns.keys().copied().collect();
        for id in ids {
            self.send(id, &ToClient::Refuse { why: "stopped".into(), text: "Хозяин остановил общую правку. Карта сохранена у него.".into() });
            if let Some(c) = self.conns.get(&id) {
                let _ = c.stream.shutdown(std::net::Shutdown::Read);
            }
        }
        let _ = self.journal.sync_data();
        log_line(&self.dir, "общая правка остановлена");
    }

    fn tick(&mut self, live: &Arc<AtomicUsize>, last_ping: &mut Instant) {
        if self.journal_dirty {
            let _ = self.journal.sync_data();
            self.journal_dirty = false;
        }
        let now = Instant::now();
        let stale: Vec<(u32, &'static str)> = self
            .conns
            .iter()
            .filter_map(|(id, c)| {
                if c.peer.is_none() && now - c.since > HELLO_TIME {
                    Some((*id, "no hello"))
                } else if now - c.seen > QUIET {
                    Some((*id, "silent"))
                } else if c.queued.load(Ordering::SeqCst) > MAX_QUEUED {
                    Some((*id, "too slow"))
                } else {
                    None
                }
            })
            .collect();
        for (id, why) in stale {
            self.drop_conn(id, why, live);
        }
        if last_ping.elapsed() >= PING_EVERY {
            *last_ping = now;
            let ids: Vec<u32> = self.conns.iter().filter(|(_, c)| c.peer.is_some()).map(|(id, _)| *id).collect();
            for id in ids {
                self.send(id, &ToClient::Ping);
            }
        }
        let saved = self.state.saved.as_ref().map_or(0, |s| s.seq);
        // a moment of quiet first, so a save does not land in the middle of someone's drag
        if self.seq != saved && self.last_save.elapsed() >= self.opts.autosave && self.last_change.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            self.save_now("автосохранение");
        }
    }

    fn send(&self, id: u32, msg: &ToClient) {
        if let Some(c) = self.conns.get(&id) {
            c.push(Arc::new(proto::encode_json(msg)));
        }
    }

    fn broadcast(&self, msg: &ToClient, except: Option<u32>) {
        let buf = Arc::new(proto::encode_json(msg));
        for (id, c) in &self.conns {
            if c.peer.is_some() && Some(*id) != except {
                c.push(buf.clone());
            }
        }
    }

    fn peers(&self) -> Vec<Peer> {
        let mut v: Vec<Peer> = self.conns.values().filter_map(|c| c.peer.clone()).collect();
        v.sort_by_key(|p| p.id);
        v
    }

    fn update_status(&self) {
        let mut st = self.status.lock().unwrap();
        st.people = self.peers();
        st.seq = self.seq;
        st.saved_seq = self.state.saved.as_ref().map_or(0, |s| s.seq);
    }

    fn on_new(&mut self, id: u32, stream: TcpStream, ip: IpAddr, authed: Arc<AtomicBool>, nonce: String) {
        let (tx, rx) = mpsc::channel();
        let queued = Arc::new(AtomicUsize::new(0));
        if let Ok(w) = stream.try_clone() {
            let q = queued.clone();
            let _ = std::thread::Builder::new().name("together-write".into()).spawn(move || write_loop(w, rx, q));
        }
        let now = Instant::now();
        self.conns.insert(id, Conn { tx, queued, stream, ip, authed, since: now, seen: now, peer: None, session: None, looks: (now, 0) });
        let name = self.map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        self.send(id, &ToClient::Challenge { proto: proto::PROTO, build: proto::build(), nonce, map: name, mode: proto::Mode::Code, server_name: String::new() });
    }

    /// Says why and closes; the reader then reports the connection gone.
    fn refuse(&mut self, id: u32, why: &str, text: &str) {
        self.send(id, &ToClient::Refuse { why: why.into(), text: text.into() });
        if let Some(c) = self.conns.get_mut(&id) {
            // the writer drains what is queued, then the closed channel ends it
            let (dead, _) = mpsc::channel();
            let tx = std::mem::replace(&mut c.tx, dead);
            let stream = c.stream.try_clone().ok();
            std::thread::spawn(move || {
                drop(tx);
                std::thread::sleep(Duration::from_millis(500));
                if let Some(s) = stream {
                    let _ = s.shutdown(std::net::Shutdown::Both);
                }
            });
        }
    }

    fn drop_conn(&mut self, id: u32, why: &str, live: &Arc<AtomicUsize>) {
        let Some(c) = self.conns.remove(&id) else { return };
        live.fetch_sub(1, Ordering::SeqCst);
        let _ = c.stream.shutdown(std::net::Shutdown::Both);
        if let Some(s) = &c.session {
            self.reached.insert(s.clone(), self.seq);
        }
        if let Some(p) = c.peer {
            log_line(&self.dir, &format!("ушёл {} ({why})", p.name));
            self.release_all(p.id);
            self.broadcast(&ToClient::Left { peer: p.id }, None);
            self.update_status();
        }
    }

    fn release_all(&mut self, peer: u32) {
        if let Some(ids) = self.held.remove(&peer) {
            for i in ids {
                if self.holds.get(&i) == Some(&peer) {
                    self.holds.remove(&i);
                }
            }
            self.broadcast(&ToClient::Holds { peer, ids: Vec::new() }, None);
        }
    }

    /// `code_ok`: for a hello, whether its reader found the room code right.
    fn on_msg(&mut self, id: u32, m: ToServer, code_ok: bool) {
        let Some(c) = self.conns.get_mut(&id) else { return };
        c.seen = Instant::now();
        let peer = c.peer.clone();
        match (m, peer) {
            (ToServer::Hello { proto: p, build, name, session, resume, .. }, None) => self.on_hello(id, p, build, name, code_ok, session, resume),
            (ToServer::Ping, _) => {}
            (ToServer::Bye, _) => {
                if let Some(c) = self.conns.get(&id) {
                    let _ = c.stream.shutdown(std::net::Shutdown::Both);
                }
            }
            (_, None) => self.refuse(id, "hello", "Сначала нужно представиться"),
            (ToServer::Hello { .. }, Some(_)) => {}
            (ToServer::Op { op, items, base }, Some(p)) => self.on_op(id, p, op, items, base),
            (ToServer::Hold { ids }, Some(p)) => self.on_hold(id, p, ids),
            (ToServer::Look { pos, ang }, Some(p)) => {
                let c = self.conns.get_mut(&id).unwrap();
                if c.looks.0.elapsed() >= Duration::from_secs(1) {
                    c.looks = (Instant::now(), 0);
                }
                c.looks.1 += 1;
                if c.looks.1 <= 30 && pos.iter().chain(ang.iter()).all(|v| v.is_finite()) {
                    self.broadcast(&ToClient::Look { peer: p.id, pos, ang }, Some(id));
                }
            }
            (ToServer::Moving { m }, Some(p)) => {
                let c = self.conns.get_mut(&id).unwrap();
                if c.looks.0.elapsed() >= Duration::from_secs(1) {
                    c.looks = (Instant::now(), 0);
                }
                c.looks.1 += 1;
                if c.looks.1 <= 30 && m.is_none_or(|m| m.finite()) {
                    self.broadcast(&ToClient::Moving { peer: p.id, m }, Some(id));
                }
            }
            (ToServer::Lease, Some(_)) => {
                let session = self.conns[&id].session.clone().unwrap_or_default();
                match self.new_lease(&session) {
                    Ok(r) => self.send(id, &ToClient::Lease { range: r }),
                    Err(e) => self.send(id, &ToClient::Refuse { why: "ids".into(), text: e }),
                }
            }
            (ToServer::Save, Some(p)) => {
                log_line(&self.dir, &format!("{} просит сохранить", p.name));
                self.save_now(&format!("по просьбе {}", p.name));
            }
            (ToServer::Upload { .. } | ToServer::Journal { .. } | ToServer::People | ToServer::Admin { .. } | ToServer::Password { .. }, Some(_)) => {
                self.send(id, &ToClient::AdminDone { ok: false, text: "В комнате на компьютере хозяина этого нет: только на сервере с именами и паролями".into(), invite: None });
            }
            (ToServer::Facts { keys }, Some(_)) => {
                let facts = keys.into_iter().take(proto::MAX_ITEMS).map(|key| Fact { state: self.doc.net_state(&key), key }).collect();
                self.send(id, &ToClient::Facts { facts });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_hello(&mut self, id: u32, p: u32, build: String, name: String, code_ok: bool, session: String, resume: Option<proto::Resume>) {
        let ip = self.conns[&id].ip;
        if p != proto::PROTO {
            let text = format!(
                "У вас и у хозяина разные версии Rusty Hammer (у хозяина {}, у вас {}). Поставьте всем одну и ту же версию.",
                proto::build(),
                build.chars().take(40).collect::<String>()
            );
            return self.refuse(id, "version", &text);
        }
        let now = Instant::now();
        if let Some((n, t)) = self.wrong.get(&ip) {
            if *n >= MAX_WRONG && now - *t < Duration::from_secs(60) {
                return self.refuse(id, "wait", "Слишком много попыток с неверным кодом. Подождите минуту и проверьте код у хозяина.");
            }
        }
        if !code_ok {
            let e = self.wrong.entry(ip).or_insert((0, now));
            if now - e.1 >= Duration::from_secs(60) {
                *e = (0, now);
            }
            e.0 += 1;
            log_line(&self.dir, &format!("неверный код от {ip}"));
            return self.refuse(id, "code", "Неверный код комнаты. Спросите код у того, кто начал общую правку.");
        }
        self.wrong.remove(&ip);
        if self.conns.values().filter(|c| c.peer.is_some()).count() >= proto::MAX_PEOPLE {
            return self.refuse(id, "full", &format!("Над картой уже работают {} человек — больше нельзя.", proto::MAX_PEOPLE));
        }
        let session: String = session.chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect();
        if session.len() < 8 {
            return self.refuse(id, "hello", "Ошибка подключения: нет номера сеанса");
        }
        // the same editor reconnecting while its old connection has not timed out yet
        let old: Vec<u32> = self.conns.iter().filter(|(k, c)| **k != id && c.session.as_deref() == Some(session.as_str())).map(|(k, _)| *k).collect();
        for o in old {
            if let Some(c) = self.conns.get(&o) {
                let _ = c.stream.shutdown(std::net::Shutdown::Both);
            }
            if let Some(pid) = self.conns.get(&o).and_then(|c| c.peer.as_ref().map(|p| p.id)) {
                self.release_all(pid);
                self.broadcast(&ToClient::Left { peer: pid }, None);
            }
            if let Some(c) = self.conns.get_mut(&o) {
                c.peer = None;
            }
            self.reached.insert(session.clone(), self.seq);
        }
        let mut name: String = name.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(proto::MAX_NAME).collect();
        if name.is_empty() {
            name = "Гость".into();
        }
        let taken: HashSet<String> = self.conns.values().filter_map(|c| c.peer.as_ref().map(|p| p.name.to_lowercase())).collect();
        if taken.contains(&name.to_lowercase()) {
            let base = name.clone();
            let mut k = 2;
            while taken.contains(&name.to_lowercase()) {
                name = format!("{base} {k}");
                k += 1;
            }
        }
        let used: HashSet<[u8; 3]> = self.conns.values().filter_map(|c| c.peer.as_ref().map(|p| p.color)).collect();
        let color = COLORS.iter().copied().find(|c| !used.contains(c)).unwrap_or(COLORS[self.next_peer as usize % COLORS.len()]);
        let peer = Peer { id: self.next_peer, name, color, user: String::new(), role: proto::Role::Editor };
        self.next_peer += 1;
        let log_start = self.log.front().map_or(self.seq, |(e, _)| e.seq - 1);
        // a session catches up only up to where this server's own stream to it reached; a claim beyond that,
        // or from a session it never served, gets the whole map
        let reached = self.reached.get(&session).copied();
        let caught_up = resume.filter(|r| r.line == self.state.line && r.seq >= log_start && reached.is_some_and(|m| r.seq <= m)).map(|r| CatchUp {
            missed: self.log.iter().filter(|(e, _)| e.seq > r.seq).map(|(e, _)| (e.seq, e.peer, e.session.clone(), e.op, e.items.clone())).collect(),
        });
        // a fresh copy of the map takes a fresh range: ids this session used before may be in it already
        let lease = if caught_up.is_some() && self.state.sessions.get(&session).is_some_and(|s| !s.leases.is_empty()) {
            [0, 0]
        } else {
            match self.new_lease(&session) {
                Ok(r) => r,
                Err(e) => return self.refuse(id, "ids", &e),
            }
        };
        self.state.sessions.entry(session.clone()).or_default();
        {
            let c = self.conns.get_mut(&id).unwrap();
            c.peer = Some(peer.clone());
            c.session = Some(session);
            c.authed.store(true, Ordering::SeqCst);
        }
        let holds: Vec<(u32, Vec<u64>)> = self.held.iter().map(|(p, ids)| (*p, ids.iter().copied().collect())).collect();
        let snapshot = caught_up.is_none();
        let caught_n = caught_up.as_ref().map_or(0, |c| c.missed.len());
        self.send(id, &ToClient::Welcome { you: peer.clone(), line: self.state.line.clone(), seq: self.seq, lease, peers: self.peers(), holds, packs: Vec::new(), caught_up });
        if snapshot {
            let text = self.doc.render();
            let name = self.map.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let asides = self.doc.aside(GROUPS).map(|g| (GROUPS.to_string(), g.to_string())).into_iter().collect();
            self.send(id, &ToClient::Map { seq: self.seq, name, bytes: text.len() as u64, asides });
            if let Some(c) = self.conns.get(&id) {
                c.push(Arc::new(proto::encode(proto::KIND_MAP, text.as_bytes())));
            }
        }
        log_line(&self.dir, &format!("пришёл {} с {ip}{}", peer.name, if snapshot { ", карта отправлена целиком".to_string() } else { format!(", догнал {caught_n} изменений") }));
        self.broadcast(&ToClient::Joined { peer }, Some(id));
        self.update_status();
    }

    fn new_lease(&mut self, session: &str) -> Result<[u64; 2], String> {
        let rec = self.state.sessions.entry(session.to_string()).or_default();
        if rec.leases.len() >= MAX_LEASES {
            return Err("Этот сеанс сделал слишком много новых вещей: переподключитесь".into());
        }
        let a = self.state.id_floor.max(self.doc.id_floor());
        let b = a + proto::LEASE;
        if b > proto::ID_LIMIT {
            return Err("В карте закончились номера для новых вещей".into());
        }
        rec.leases.push([a, b]);
        self.state.id_floor = b;
        // the range must be on disk before anyone uses it: after a restart it is not given out twice
        if let Err(e) = self.write_state() {
            log_line(&self.dir, &format!("state.json не записан: {e}"));
            if let Some(rec) = self.state.sessions.get_mut(session) {
                rec.leases.pop();
            }
            return Err(format!("Сервер не может записать на диск ({e}): новые вещи сейчас ставить нельзя"));
        }
        Ok([a, b])
    }

    /// A brush of an entity brings the entity and all its brushes; the entity brings its brushes.
    fn whole(&self, ids: Vec<u64>) -> BTreeSet<u64> {
        let mut o = self.owners.borrow_mut();
        if o.0 != self.doc.solids_rev() {
            let mut m: HashMap<u64, Vec<u64>> = HashMap::new();
            for (sid, owner) in self.doc.solids() {
                if let Some(e) = owner.entity() {
                    if self.doc.solid(sid).is_some() {
                        m.entry(e).or_default().push(sid);
                    }
                }
            }
            *o = (self.doc.solids_rev(), m);
        }
        let mut out = BTreeSet::new();
        for i in ids {
            let e = self.doc.solid_owner(i).and_then(|w| w.entity()).unwrap_or(i);
            out.insert(i);
            if let Some(list) = o.1.get(&e) {
                out.insert(e);
                out.extend(list.iter().copied());
            }
            if out.len() >= proto::MAX_HOLD {
                break;
            }
        }
        out
    }

    fn on_hold(&mut self, id: u32, p: Peer, ids: Vec<u64>) {
        let session = self.conns.get(&id).and_then(|c| c.session.clone()).unwrap_or_default();
        let leases = self.state.sessions.get(&session).map(|s| s.leases.clone()).unwrap_or_default();
        let ids: Vec<u64> = ids
            .into_iter()
            .take(proto::MAX_HOLD)
            .filter(|i| self.doc.get(*i).is_some() || self.doc.solid(*i).is_some() || self.doc.head(*i).is_some() || leases.iter().any(|[a, b]| (*a..*b).contains(i)))
            .collect();
        let want: BTreeSet<u64> = self.whole(ids);
        let mut denied = Vec::new();
        let mut got = BTreeSet::new();
        for i in want {
            match self.holds.get(&i) {
                Some(o) if *o != p.id => denied.push((i, *o)),
                _ => {
                    got.insert(i);
                }
            }
        }
        let old = self.held.remove(&p.id).unwrap_or_default();
        for i in old.difference(&got) {
            self.holds.remove(i);
        }
        for i in &got {
            self.holds.insert(*i, p.id);
        }
        let changed = old != got;
        let list: Vec<u64> = got.iter().copied().collect();
        if !got.is_empty() {
            self.held.insert(p.id, got);
        }
        if !denied.is_empty() {
            self.send(id, &ToClient::Denied { ids: denied });
        }
        if changed {
            self.broadcast(&ToClient::Holds { peer: p.id, ids: list }, None);
        }
    }

    fn on_op(&mut self, id: u32, p: Peer, op: u64, items: Vec<Item>, base: u64) {
        let session = self.conns[&id].session.clone().unwrap_or_default();
        let max_op = self.state.sessions.get(&session).map_or(0, |s| s.max_op);
        let facts = |doc: &Doc, items: &[Item]| items.iter().map(|i| Fact { key: i.key.clone(), state: doc.net_state(&i.key) }).collect::<Vec<_>>();
        if op <= max_op {
            // sent again after a reconnect: it is either in the history or it was refused before
            if let Some((e, _)) = self.log.iter().find(|(e, _)| e.session == session && e.op == op) {
                let seq = e.seq;
                return self.send(id, &ToClient::Ack { op, seq });
            }
            let f = facts(&self.doc, &items);
            return self.send(id, &ToClient::Reject { op, why: "old".into(), text: "Это изменение уже было обработано".into(), facts: f });
        }
        let leases = self.state.sessions.get(&session).map(|s| s.leases.clone()).unwrap_or_default();
        let verdict = self.judge(p.id, &session, base, &leases, &items);
        if let Err((why, text)) = verdict {
            let f = facts(&self.doc, &items);
            if let Some(rec) = self.state.sessions.get_mut(&session) {
                rec.max_op = rec.max_op.max(op);
            }
            return self.send(id, &ToClient::Reject { op, why, text, facts: f });
        }
        let replaced: Vec<(u64, Vec<u64>)> = items.iter().filter_map(|i| match i.key {
            NetKey::Solid(s) => Some((s, self.doc.solid(s).map(crate::doc::text_ids).unwrap_or_default())),
            _ => None,
        }).collect();
        if let Err(e) = apply(&mut self.doc, &items) {
            let f = facts(&self.doc, &items);
            return self.send(id, &ToClient::Reject { op, why: "bad".into(), text: format!("Изменение не применилось: {e}"), facts: f });
        }
        self.seq += 1;
        let seq = self.seq;
        let entry = Entry { seq, session: session.clone(), peer: p.id, op, items };
        let mut line = serde_json::to_vec(&entry).unwrap_or_default();
        line.push(b'\n');
        if let Err(e) = self.journal.write_all(&line).and_then(|_| self.journal.flush()) {
            // not in the journal, not accepted: a restart would not know it
            log_line(&self.dir, &format!("журнал не записан: {e}"));
            self.seq -= 1;
            let back: Vec<Item> = entry.items.iter().map(|i| Item { key: i.key.clone(), before: i.after.clone(), after: i.before.clone() }).collect();
            if let Err(e2) = apply(&mut self.doc, &back) {
                log_line(&self.dir, &format!("изменение не снято после ошибки журнала: {e2}"));
            }
            let f = facts(&self.doc, &entry.items);
            return self.send(id, &ToClient::Reject { op: entry.op, why: "disk".into(), text: format!("Сервер не смог записать изменение на диск: {e}"), facts: f });
        }
        self.journal_dirty = true;
        if let Some(rec) = self.state.sessions.get_mut(&session) {
            rec.max_op = op;
        }
        for (s, old) in replaced {
            for i in old {
                if self.inner.get(&i) == Some(&s) {
                    self.inner.remove(&i);
                }
            }
            for i in self.doc.solid(s).map(crate::doc::text_ids).unwrap_or_default() {
                self.inner.insert(i, s);
                self.known.insert(i);
            }
        }
        for it in &entry.items {
            if let Some(n) = map_name(&it.after).filter(|n| map_name(&it.before).as_ref() != Some(n)) {
                self.name_at.insert(n, (seq, session.clone()));
            }
        }
        for it in &entry.items {
            if let Some(i) = it.key.held_id() {
                if it.after.exists() {
                    self.known.insert(i);
                } else if matches!(it.key, NetKey::Ent(_) | NetKey::Solid(_)) {
                    // a thing that is gone is held by nobody
                    if let Some(h) = self.holds.remove(&i) {
                        if let Some(s) = self.held.get_mut(&h) {
                            s.remove(&i);
                        }
                    }
                }
            }
        }
        self.last_change = Some(Instant::now());
        self.send(id, &ToClient::Ack { op, seq });
        self.broadcast(&ToClient::Applied { seq, by: p.id, items: entry.items.clone(), user: p.name.clone(), at: 0 }, Some(id));
        let n = line.len();
        self.log_bytes += n;
        self.log.push_back((entry, n));
        while self.log.len() > LOG_ITEMS || self.log_bytes > LOG_BYTES {
            if let Some((_, n)) = self.log.pop_front() {
                self.log_bytes -= n;
            }
        }
        self.update_status();
    }

    /// Whether a change may go in: nobody else holds what it touches, the sender saw the current state of
    /// every thing, and new things take ids of the sender's ranges (or ids that existed before).
    fn judge(&self, peer: u32, session: &str, base: u64, leases: &[[u64; 2]], items: &[Item]) -> Result<(), (String, String)> {
        if items.is_empty() || items.len() > proto::MAX_ITEMS {
            return Err(("bad".into(), "Пустое или слишком большое изменение".into()));
        }
        let mut seen = HashSet::new();
        for it in items {
            if !seen.insert(&it.key) || !it.before.fits(&it.key) || !it.after.fits(&it.key) {
                return Err(("bad".into(), "Изменение составлено с ошибкой".into()));
            }
            if let Some(i) = it.key.held_id() {
                if let Some(h) = self.holds.get(&i).filter(|h| **h != peer) {
                    let who = self.conns.values().find_map(|c| c.peer.as_ref().filter(|p| p.id == *h).map(|p| p.name.clone())).unwrap_or_default();
                    return Err(("held".into(), format!("Это сейчас держит {who}")));
                }
                if i >= proto::ID_LIMIT {
                    return Err(("bad".into(), "Слишком большой номер вещи".into()));
                }
                let new = !it.before.exists() && it.after.exists() && matches!(it.key, NetKey::Ent(_) | NetKey::Solid(_));
                if new && !self.known.contains(&i) && !leases.iter().any(|[a, b]| i >= *a && i < *b) {
                    return Err(("ids".into(), "Новая вещь с чужим номером".into()));
                }
            }
            if !self.doc.net_state(&it.key).same(&it.before) {
                return Err(("stale".into(), "Кто-то уже изменил это раньше вас".into()));
            }
            valid_state(&it.key, &it.after).map_err(|e| ("bad".to_string(), e))?;
        }
        self.judge_inner_ids(leases, items)?;
        // two people naming new things at the same moment both pick the first free name
        for it in items {
            let Some(n) = map_name(&it.after).filter(|n| map_name(&it.before).as_ref() != Some(n)) else { continue };
            let Some((s, by)) = self.name_at.get(&n) else { continue };
            if *s > base && by != session && self.name_used(&n, items) {
                let who = self.conns.values().find(|c| c.session.as_deref() == Some(by.as_str())).and_then(|c| c.peer.as_ref().map(|p| p.name.clone())).unwrap_or_else(|| "другой человек".into());
                return Err(("name".into(), format!("Имя «{n}» только что занял(а) {who} — повторите, имя будет другим")));
            }
        }
        Ok(())
    }

    /// Whether a thing outside this change carries the map name `n` now.
    fn name_used(&self, n: &str, items: &[Item]) -> bool {
        let mine: HashSet<u64> = items.iter().filter_map(|i| i.key.held_id()).collect();
        let has = |kv: &[(String, String)]| kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("targetname") && v.eq_ignore_ascii_case(n));
        self.doc.points().any(|(id, e)| !mine.contains(&id) && has(&e.kv)) || self.doc.heads().iter().any(|(id, h)| !mine.contains(id) && has(&h.kv))
    }

    /// Ids written inside brushes (the brush's own and its sides') stay unique: a new one comes from the
    /// sender's range, or is one that existed before and is free now (a brush put back by an undo).
    fn judge_inner_ids(&self, leases: &[[u64; 2]], items: &[Item]) -> Result<(), (String, String)> {
        let mut freed: HashSet<u64> = HashSet::new();
        for it in items {
            if let NetKey::Solid(s) = it.key {
                freed.extend(self.doc.solid(s).map(crate::doc::text_ids).unwrap_or_default());
            }
        }
        let mut used: HashSet<u64> = HashSet::new();
        for it in items {
            let (NetKey::Solid(s), NetState::Solid(Some(t), _)) = (&it.key, &it.after) else { continue };
            let had: HashSet<u64> = self.doc.solid(*s).map(crate::doc::text_ids).unwrap_or_default().into_iter().collect();
            for i in crate::doc::text_ids(t) {
                if !used.insert(i) {
                    return Err(("ids".into(), format!("Номер {i} в изменении дважды")));
                }
                if had.contains(&i) {
                    continue;
                }
                if i == 0 || i >= proto::ID_LIMIT {
                    return Err(("ids".into(), "Слишком большой номер стороны".into()));
                }
                if self.inner.get(&i).is_some_and(|o| o != s) && !freed.contains(&i) {
                    return Err(("ids".into(), format!("Номер {i} уже есть у другого блока")));
                }
                if !self.known.contains(&i) && !leases.iter().any(|[a, b]| i >= *a && i < *b) {
                    return Err(("ids".into(), "Сторона блока с чужим номером".into()));
                }
            }
        }
        Ok(())
    }

    fn save_now(&mut self, why: &str) {
        let t0 = Instant::now();
        let r = self.save();
        // everyone's changes wait while this runs: the time goes into the log
        let took = t0.elapsed().as_millis();
        let saved_seq = self.state.saved.as_ref().map_or(0, |s| s.seq);
        let file = self.map.display().to_string();
        let msg = match &r {
            Ok((digest, aside)) => {
                let text = match aside {
                    Some(p) => format!("Карту изменили снаружи, поэтому общая версия сохранена рядом: {}", p.display()),
                    None => String::new(),
                };
                log_line(&self.dir, &format!("сохранено ({why}) за {took} мс: изменение {saved_seq}{}", if text.is_empty() { String::new() } else { format!("; {text}") }));
                ToClient::Saved { seq: saved_seq, file, digest: digest.clone(), ok: true, text }
            }
            Err(e) => {
                log_line(&self.dir, &format!("НЕ сохранено ({why}, {took} мс): {e}"));
                ToClient::Saved { seq: saved_seq, file, digest: String::new(), ok: false, text: e.clone() }
            }
        };
        {
            let mut st = self.status.lock().unwrap();
            match &r {
                Ok(_) => {
                    st.last_save = Some(crate::doc::chrono_stamp());
                    st.save_error = None;
                }
                Err(e) => st.save_error = Some(e.clone()),
            }
        }
        self.last_save = Instant::now();
        self.broadcast(&msg, None);
        self.update_status();
    }

    /// Writes the map: render, read it back, the same things or nothing is written; the previous file to
    /// the backups; the new one in by one rename; then the journal starts over. Returns the digest and,
    /// when the map was changed by another program meanwhile, the file written beside it instead.
    fn save(&mut self) -> Result<(String, Option<PathBuf>), String> {
        let text = self.doc.render();
        let digest = self.doc.digest();
        let back = Doc::from_text(self.map.clone(), text.clone()).map_err(|e| format!("сохранённый текст не читается: {e}"))?;
        if back.digest() != digest {
            return Err("сохранённый текст не совпадает с картой — файл не тронут".into());
        }
        let sha = super::sha::hex(text.as_bytes());
        let rec = Saved { sha, size: text.len() as u64, seq: self.seq };
        let outside = crate::doc::stamp(&self.map).is_some_and(|now| Some(now) != self.disk);
        if outside {
            let aside = self.map.with_file_name(format!("{}.общая-{}.vmf", self.map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), crate::doc::chrono_stamp()));
            write_durable(&aside, text.as_bytes())?;
            self.state.saved = Some(rec);
            self.write_state()?;
            self.truncate_journal();
            return Ok((digest, Some(aside)));
        }
        if let Some(g) = self.doc.aside(GROUPS) {
            write_durable(&crate::tools::groups_file(&self.map), g.as_bytes()).map_err(|e| format!("группы не записаны: {e}"))?;
        }
        self.state.saving = Some(rec.clone());
        self.write_state()?;
        let backups = self.opts.backups.clone().unwrap_or_else(|| crate::app::files::backups_dir(&self.map));
        if let Err(e) = crate::app::files::backup(&self.map, &backups, crate::app::files::DEFAULT_BACKUPS) {
            log_line(&self.dir, &format!("резервная копия не сделана: {e}"));
        }
        write_durable(&self.map, text.as_bytes())?;
        self.disk = crate::doc::stamp(&self.map);
        self.state.saved = Some(rec);
        self.state.saving = None;
        self.write_state()?;
        self.truncate_journal();
        Ok((digest, None))
    }

    /// Every change in the journal is in the map now.
    fn truncate_journal(&mut self) {
        let _ = self.journal.set_len(0);
        let _ = self.journal.sync_all();
        self.journal_dirty = false;
    }
}

impl Conn {
    fn push(&self, buf: Arc<Vec<u8>>) {
        self.queued.fetch_add(buf.len(), Ordering::SeqCst);
        if self.tx.send(buf.clone()).is_err() {
            self.queued.fetch_sub(buf.len(), Ordering::SeqCst);
        }
    }
}

/// Positions further out than this are no map's: the compilers and the game work well inside it.
pub const COORD_LIMIT: f64 = 32768.0;

/// One keyvalue's numbers: none may be NaN or infinite (a transform built from it breaks the view), and a
/// position, a plane point or a box corner stays within [`COORD_LIMIT`].
fn numbers_ok(k: &str, v: &str) -> Result<(), String> {
    let spaced: String = v.chars().map(|c| if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') { ' ' } else { c }).collect();
    let far = matches!(k.to_ascii_lowercase().as_str(), "origin" | "plane" | "mins" | "maxs" | "startposition");
    for n in spaced.split_whitespace().filter_map(|s| s.parse::<f64>().ok()) {
        if !n.is_finite() {
            return Err(format!("«{k}»: число без значения ({v})"));
        }
        if far && n.abs() > COORD_LIMIT {
            return Err(format!("«{k}»: место далеко за краем карты ({v})"));
        }
    }
    Ok(())
}

/// [`numbers_ok`] for every `"key" "value"` line of a block's text.
fn text_numbers_ok(t: &str) -> Result<(), String> {
    for line in t.lines() {
        let parts: Vec<&str> = line.trim().split('"').collect();
        if parts.len() >= 5 && parts[0].is_empty() {
            numbers_ok(parts[1], parts[3])?;
        }
    }
    Ok(())
}

/// What an editor sends, checked before it goes into a map: the shape of the text ([`valid_shape`]) and the
/// numbers in it. The server refuses a change that fails; an editor receiving one leaves it out.
pub fn valid_state(key: &NetKey, st: &NetState) -> Result<(), String> {
    valid_shape(key, st)?;
    let kv_ok = |kv: &[(String, String)]| kv.iter().try_for_each(|(k, v)| numbers_ok(k, v));
    match st {
        NetState::Ent(Some(e)) => kv_ok(&e.kv).and_then(|_| text_numbers_ok(&e.subs)),
        NetState::Head(Some(h)) => kv_ok(&h.kv),
        NetState::Solid(Some(t), owner) => {
            text_numbers_ok(t)?;
            match owner {
                crate::doc::SolidOwner::New { kv, .. } => kv_ok(kv),
                _ => Ok(()),
            }
        }
        NetState::World(Some(v)) => match key {
            NetKey::World(k) => numbers_ok(k, v),
            _ => Ok(()),
        },
        NetState::Cordons(Some(t)) => text_numbers_ok(t),
        _ => Ok(()),
    }
}

/// Text an editor sends must leave a map every program can read: a brush is one closed `solid` block with
/// its own id, an entity's child text closes every block it opens.
fn valid_shape(key: &NetKey, st: &NetState) -> Result<(), String> {
    let closed = |t: &str| {
        let mut d = 0i32;
        for line in t.lines() {
            let l = line.trim();
            if l.starts_with('"') {
                if l.matches('"').count() % 2 != 0 {
                    return false;
                }
                continue;
            }
            d += l.matches('{').count() as i32 - l.matches('}').count() as i32;
            if d < 0 {
                return false;
            }
        }
        d == 0
    };
    // a key or a value is written between quotes on one line
    let plain = |s: &str| !s.contains(['"', '\n', '\r', '\0']);
    let plain_kv = |kv: &[(String, String)]| kv.len() <= 4096 && kv.iter().all(|(k, v)| !k.is_empty() && plain(k) && plain(v));
    match (key, st) {
        (NetKey::Solid(id), NetState::Solid(Some(t), owner)) => {
            if t.trim_start().split_whitespace().next() != Some("solid") || !closed(t) || crate::doc::solid_id(t) != Some(*id) || !t.ends_with('\n') {
                return Err(format!("блок {id}: текст не похож на блок"));
            }
            if let crate::doc::SolidOwner::New { id: owner, kv, conn } = owner {
                if *owner == 0 || *owner >= proto::ID_LIMIT || !plain_kv(kv) || !closed(conn) || (!conn.is_empty() && !conn.ends_with('\n')) {
                    return Err(format!("блок {id}: вещь, к которой он относится, составлена с ошибкой"));
                }
            }
            Ok(())
        }
        (NetKey::Ent(id), NetState::Ent(Some(e))) => {
            if !plain_kv(&e.kv) || !closed(&e.subs) || (!e.subs.is_empty() && !e.subs.ends_with('\n')) {
                return Err(format!("вещь {id}: составлена с ошибкой"));
            }
            Ok(())
        }
        (NetKey::Head(id), NetState::Head(Some(h))) => {
            if !plain_kv(&h.kv) || !closed(&h.conn) || (!h.conn.is_empty() && !h.conn.ends_with('\n')) {
                return Err(format!("вещь {id}: составлена с ошибкой"));
            }
            Ok(())
        }
        (NetKey::Aside(k), NetState::Aside(t)) => {
            if k != GROUPS || t.as_ref().is_some_and(|t| t.len() > 4 << 20 || serde_json::from_str::<serde_json::Value>(t).is_err()) {
                return Err("список групп составлен с ошибкой".into());
            }
            Ok(())
        }
        (NetKey::Cordons, NetState::Cordons(Some(t))) => {
            if t.len() > 1 << 20 || !closed(t) || !t.trim_start().to_ascii_lowercase().starts_with("cordon") {
                return Err("области сборки составлены с ошибкой".into());
            }
            Ok(())
        }
        (NetKey::World(k), NetState::World(v)) => {
            if k.is_empty() || !plain(k) || v.as_deref().is_some_and(|v| !plain(v)) {
                return Err("настройка мира составлена с ошибкой".into());
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Whether every item's `before` is the document's current state.
pub fn check(doc: &Doc, items: &[Item]) -> Result<(), String> {
    for it in items {
        if !doc.net_state(&it.key).same(&it.before) {
            return Err(format!("{:?}", it.key));
        }
    }
    Ok(())
}

/// Puts every item's `after` in; on a failure the ones already in are taken back. Brushes before heads: a
/// brush entity made in the editor lives in its brushes. Returns the brushes whose drawing changed.
pub fn apply(doc: &mut Doc, items: &[Item]) -> Result<Vec<u64>, String> {
    let mut order: Vec<&Item> = items.iter().collect();
    order.sort_by_key(|i| match i.key {
        NetKey::Solid(_) => 0,
        NetKey::Ent(_) => 1,
        NetKey::Head(_) => 2,
        NetKey::World(_) | NetKey::Aside(_) | NetKey::Cordons => 3,
    });
    let mut done: Vec<&Item> = Vec::new();
    let mut touched = Vec::new();
    for it in order {
        match doc.apply_net(&it.key, &it.after) {
            Ok(t) => {
                touched.extend(t);
                done.push(it);
            }
            Err(e) => {
                for d in done.iter().rev() {
                    let _ = doc.apply_net(&d.key, &d.before);
                }
                return Err(e);
            }
        }
    }
    Ok(touched)
}

/// `rusty-hammer --serve <map.vmf> ...` (see [`USAGE`]): the server alone, no window and no graphics. Runs
/// until killed or until a line `stop` comes on its input. `--owned` is for a server an editor started: the
/// editor gone (its end of the input closed) saves and ends it too.
pub const USAGE: &str = "rusty-hammer --serve <map.vmf> [--port N] [--bind ADDR] [--code CODE] [--autosave SECONDS] [--any-port] [--owned]";

pub fn run_headless(args: &[String]) -> i32 {
    let mut map = None;
    let mut port = proto::DEFAULT_PORT;
    let mut bind: IpAddr = IpAddr::V4(Ipv4Addr::UNSPECIFIED);
    let mut code = None;
    let mut autosave = 60u64;
    let mut any_port = false;
    let mut owned = false;
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1);
        match (args[i].as_str(), v) {
            ("--any-port", _) => {
                any_port = true;
                i += 1;
                continue;
            }
            ("--owned", _) => {
                owned = true;
                i += 1;
                continue;
            }
            ("--port", Some(v)) => port = v.parse().unwrap_or(port),
            ("--bind", Some(v)) => bind = v.parse().unwrap_or(bind),
            ("--code", Some(v)) => code = Some(v.clone()),
            ("--autosave", Some(v)) => autosave = v.parse().unwrap_or(autosave).max(5),
            (a, _) if !a.starts_with("--") && map.is_none() => {
                map = Some(PathBuf::from(a));
                i += 1;
                continue;
            }
            _ => {
                eprintln!("{USAGE}");
                return 2;
            }
        }
        i += 2;
    }
    let Some(map) = map else {
        eprintln!("{USAGE}");
        return 2;
    };
    let code = code.map(|c| proto::norm_code(&c)).filter(|c| c.len() >= 6).unwrap_or_else(proto::new_code);
    let backups = std::env::var_os("WF_BACKUP_DIR").map(|d| PathBuf::from(d).join(crate::catalog::copy_key(&map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), &map)));
    let h = match start(Options { map: map.clone(), bind, port, code: code.clone(), autosave: Duration::from_secs(autosave), backups, any_port }) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("общая правка не началась: {e}");
            return 1;
        }
    };
    eprintln!("код комнаты: {code}");
    eprintln!("общая правка: слушаю {bind}:{}", h.port);
    // a line `stop` on the input saves and ends; without an input this waits for the process to be killed
    let mut line = String::new();
    loop {
        line.clear();
        match std::io::stdin().read_line(&mut line) {
            Ok(0) | Err(_) if owned => break,
            Ok(0) | Err(_) => loop {
                std::thread::sleep(Duration::from_secs(3600));
            },
            Ok(_) if line.trim() == "stop" => break,
            Ok(_) => {}
        }
    }
    let status = h.status.clone();
    h.stop();
    // the last save is the one that counts: a script waiting on this process learns whether the map is written
    match status.lock().unwrap().save_error.clone() {
        Some(e) => {
            eprintln!("карта при остановке не сохранена: {e}");
            1
        }
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Ent;

    const MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"sky_day01_01\"\n}\nentity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"light\"\n\t\"origin\" \"1 2 3\"\n}\n";

    fn lamp(o: &str) -> Ent {
        Ent { kv: vec![("classname".into(), "light".into()), ("origin".into(), o.into())], subs: String::new() }
    }

    #[test]
    fn stale_and_foreign_ids_are_refused() {
        let doc = Doc::from_text("x.vmf".into(), MAP.into()).unwrap();
        let dir = std::env::temp_dir().join(format!("rh_judge_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, MAP).unwrap();
        let opts = Options { map: map.clone(), bind: IpAddr::V4(Ipv4Addr::LOCALHOST), port: 0, code: "ABCDEF".into(), autosave: Duration::from_secs(60), backups: Some(dir.join("b")), any_port: false };
        let core = Core::open(map, dir.clone(), opts).unwrap();
        let cur = doc.net_state(&NetKey::Ent(5));
        let mut moved = doc.get(5).unwrap().clone();
        moved.set("origin", "9 9 9");
        let ok = vec![Item { key: NetKey::Ent(5), before: cur.clone(), after: NetState::Ent(Some(moved.clone())) }];
        assert!(core.judge(1, "s", 0, &[], &ok).is_ok());
        let stale = vec![Item { key: NetKey::Ent(5), before: NetState::Ent(Some(lamp("0 0 0"))), after: NetState::Ent(Some(moved)) }];
        assert_eq!(core.judge(1, "s", 0, &[], &stale).unwrap_err().0, "stale");
        let new_far = vec![Item { key: NetKey::Ent(900), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("0 0 0"))) }];
        assert_eq!(core.judge(1, "s", 0, &[[10, 20]], &new_far).unwrap_err().0, "ids");
        let new_mine = vec![Item { key: NetKey::Ent(12), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("0 0 0"))) }];
        assert!(core.judge(1, "s", 0, &[[10, 20]], &new_mine).is_ok());
        let bad_solid = vec![Item { key: NetKey::Solid(13), before: NetState::Solid(None, crate::doc::SolidOwner::World), after: NetState::Solid(Some("solid\n{\n\"id\" \"13\"\n".into()), crate::doc::SolidOwner::World) }];
        assert_eq!(core.judge(1, "s", 0, &[[10, 20]], &bad_solid).unwrap_err().0, "bad");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_takes_back_on_failure() {
        let mut doc = Doc::from_text("x.vmf".into(), MAP.into()).unwrap();
        let before = doc.render();
        let items = vec![
            Item { key: NetKey::Ent(7), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("5 5 5"))) },
            Item { key: NetKey::Solid(8), before: NetState::Solid(None, crate::doc::SolidOwner::World), after: NetState::Solid(Some("\tsolid\n\t{\n\t\t\"id\" \"99\"\n\t}\n".into()), crate::doc::SolidOwner::World) },
        ];
        assert!(apply(&mut doc, &items).is_err());
        assert_eq!(doc.render(), before);
    }

    #[test]
    fn names_from_the_journal_count_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("rh_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, MAP).unwrap();
        let doc = Doc::from_text("x.vmf".into(), MAP.into()).unwrap();
        let mut named = doc.get(5).unwrap().clone();
        named.set("targetname", "vorota");
        let e = Entry { seq: 1, session: "s1".into(), peer: 1, op: 1, items: vec![Item { key: NetKey::Ent(5), before: doc.net_state(&NetKey::Ent(5)), after: NetState::Ent(Some(named)) }] };
        std::fs::write(dir.join("journal.log"), serde_json::to_string(&e).unwrap() + "\n").unwrap();
        let opts = Options { map: map.clone(), bind: IpAddr::V4(Ipv4Addr::LOCALHOST), port: 0, code: "ABCDEF".into(), autosave: Duration::from_secs(60), backups: Some(dir.join("b")), any_port: false };
        let core = Core::open(map, dir.clone(), opts).unwrap();
        assert_eq!(core.seq, 1);
        let mut copy = lamp("0 0 0");
        copy.set("targetname", "vorota");
        let new = vec![Item { key: NetKey::Ent(12), before: NetState::Ent(None), after: NetState::Ent(Some(copy)) }];
        // made before the journal's change reached that editor
        assert_eq!(core.judge(2, "s2", 0, &[[10, 20]], &new).unwrap_err().0, "name");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn journal_tail_cut_is_ignored() {
        let dir = std::env::temp_dir().join(format!("rh_journal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let e = Entry { seq: 1, session: "s".into(), peer: 1, op: 1, items: vec![] };
        let mut t = serde_json::to_string(&e).unwrap();
        t.push('\n');
        t.push_str("{\"seq\":2,\"sess");
        std::fs::write(dir.join("j"), &t).unwrap();
        let (v, good, torn) = read_journal(&dir.join("j"));
        assert_eq!(v.len(), 1);
        assert!(torn);
        assert_eq!(good as usize, t.find('\n').unwrap() + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_that_would_break_the_file_is_refused() {
        let mut bad = lamp("1 2 3");
        bad.kv.push(("targetname".into(), "a\" \"b".into()));
        assert!(valid_state(&NetKey::Ent(7), &NetState::Ent(Some(bad))).is_err());
        assert!(valid_state(&NetKey::Ent(7), &NetState::Ent(Some(lamp("1 2 3")))).is_ok());
        assert!(valid_state(&NetKey::World("skyname".into()), &NetState::World(Some("x
y".into()))).is_err());
        let solid = "solid
{
	\"id\" \"9\"
}
".to_string();
        let owner = crate::doc::SolidOwner::New { id: 10, kv: vec![("classname".into(), "func\"x".into())], conn: String::new() };
        assert!(valid_state(&NetKey::Solid(9), &NetState::Solid(Some(solid.clone()), owner)).is_err());
        let owner = crate::doc::SolidOwner::New { id: 10, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() };
        assert!(valid_state(&NetKey::Solid(9), &NetState::Solid(Some(solid), owner)).is_ok());
    }

    #[test]
    fn numbers_without_a_value_or_far_off_the_map_are_refused() {
        let lamp = |o: &str| {
            let mut e = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
            e.set("classname", "light");
            e.set("origin", o);
            e
        };
        for bad in ["NaN 0 0", "0 inf 0", "0 0 1e400", "40000 0 0", "0 -99999 0"] {
            assert!(valid_state(&NetKey::Ent(7), &NetState::Ent(Some(lamp(bad)))).is_err(), "{bad}");
        }
        assert!(valid_state(&NetKey::Ent(7), &NetState::Ent(Some(lamp("-16000 12000.5 64")))).is_ok());
        let mut turned = lamp("0 0 0");
        turned.set("angles", "0 nan 0");
        assert!(valid_state(&NetKey::Ent(7), &NetState::Ent(Some(turned))).is_err());
        let solid = |plane: &str, dist: &str| {
            format!("solid
{{
	\"id\" \"9\"
	side
	{{
		\"id\" \"10\"
		\"plane\" \"{plane}\"
		dispinfo
		{{
			distances
			{{
				\"row0\" \"{dist}\"
			}}
		}}
	}}
}}
")
        };
        let owner = crate::doc::SolidOwner::World;
        let ok = "(0 0 0) (64 0 0) (64 64 0)";
        assert!(valid_state(&NetKey::Solid(9), &NetState::Solid(Some(solid(ok, "0 4.5 8")), owner.clone())).is_ok());
        assert!(valid_state(&NetKey::Solid(9), &NetState::Solid(Some(solid(ok, "0 NaN 8")), owner.clone())).is_err());
        assert!(valid_state(&NetKey::Solid(9), &NetState::Solid(Some(solid("(0 0 0) (99999 0 0) (64 64 0)", "0")), owner)).is_err());
        let area = |maxs: &str| format!("cordons
{{
	cordon
	{{
		box
		{{
			\"mins\" \"(0 0 0)\"
			\"maxs\" \"{maxs}\"
		}}
	}}
}}
");
        assert!(valid_state(&NetKey::Cordons, &NetState::Cordons(Some(area("(64 64 64)")))).is_ok());
        assert!(valid_state(&NetKey::Cordons, &NetState::Cordons(Some(area("(inf 64 64)")))).is_err());
        assert!(valid_state(&NetKey::Cordons, &NetState::Cordons(Some(area("(64 64 50000)")))).is_err());
    }
}
