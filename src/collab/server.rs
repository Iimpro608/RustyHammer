//! The shared-editing server: holds the map, applies every change in one order, tells everyone, saves.
//!
//! One thread owns the document and decides; each connection has a reader and a writer thread that only
//! move frames. Accepted changes go to a journal beside the map before anyone hears of them, so a killed
//! server comes back with every change it confirmed; the map file itself is only ever replaced whole.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::proto::{self, CatchUp, Fact, Frame, Item, Peer, Role, ToClient, ToServer};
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
/// The longest an autosave that is due waits for a moment without changes.
const QUIET_WAIT_MAX: Duration = Duration::from_secs(30);
const QUIET: Duration = Duration::from_secs(30);
/// Wrong codes from one address before it waits a minute.
const MAX_WRONG: u32 = 5;
/// An editor that does not take what is sent to it is dropped past this, so a stalled one cannot make
/// the server hold the whole map again and again for it.
const MAX_QUEUED: usize = 512 << 20;
/// Changes kept in memory for editors that come back after a lost connection.
const LOG_BYTES: usize = 256 << 20;
const LOG_ITEMS: usize = 100_000;
/// Connections from one address that have not logged in yet, on a server with accounts.
const MAX_WAITING_PER_IP: usize = 4;
/// Ranges of ids one editor session can ask for.
const MAX_LEASES: usize = 64;

/// Set by a room run under an access permit: once it answers false, nothing more is taken in and the
/// room saves and stops.
pub static STILL_OPEN: std::sync::OnceLock<fn() -> bool> = std::sync::OnceLock::new();

#[derive(Clone)]
pub struct Options {
    pub map: PathBuf,
    pub bind: IpAddr,
    pub port: u16,
    pub code: String,
    pub autosave: Duration,
    /// Where the previous versions of the map go.
    pub backups: PathBuf,
    pub keep_backups: usize,
    /// When `port` is taken, take one of the next few instead.
    pub any_port: bool,
    /// Save after this many accepted changes even while people keep working; 0: by time only.
    pub save_every: u64,
    pub access: Access,
    pub server_name: String,
    /// Limits of the map's shared content (`store.rs`).
    pub content: super::store::Limits,
}

/// How people get in.
#[derive(Clone)]
pub enum Access {
    /// A room: one code, plain TCP.
    Code,
    /// A standing server: TLS, accounts.
    #[allow(dead_code, reason = "Only rh-server constructs this variant")]
    Accounts { gate: Arc<dyn Gate>, tls: Arc<rustls::ServerConfig> },
}

/// Who a login turned out to be.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub user: String,
    pub role: Role,
}

/// The accounts of a standing server, as the core sees them. Calls come from connection threads and the
/// core alike; an implementation locks inside.
pub trait Gate: Send + Sync {
    /// Checks a login (and redeems an invitation in it). Slow on purpose (argon2): called off the core
    /// thread. Err is (`refuse.why`, sentence).
    fn login(&self, ip: IpAddr, login: &proto::Login) -> Result<Who, (String, String)>;
    /// Role and whether blocked, of an existing account.
    fn role(&self, user: &str) -> Option<(Role, bool)>;
    fn people(&self, online: &[String]) -> proto::People;
    /// The account side of an owner's action: Ok(sentence, new invitation code). Kick and Revert are the
    /// core's alone and are not passed here.
    fn admin(&self, by: &str, act: &proto::AdminAct) -> Result<(String, Option<String>), String>;
    fn password(&self, user: &str, old: &str, new: &str) -> Result<(), String>;
    /// `n` more changes accepted from `user`.
    fn counted(&self, user: &str, n: u64);
}

/// A connection's frame limit, small until it has logged in; and whether it may send a whole map (an owner).
#[derive(Default)]
pub struct Gauge {
    max: std::sync::atomic::AtomicU32,
    owner: AtomicBool,
    /// May send content files (an editor or an owner); a viewer's part frames end its connection.
    parts: AtomicBool,
}
type Limit = Arc<Gauge>;

impl Gauge {
    fn set(&self, max: u32, owner: bool) {
        self.max.store(max, Ordering::SeqCst);
        self.owner.store(owner, Ordering::SeqCst);
    }
}

/// Unix seconds now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

static LOG_FILE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Sends every log line of this process to one file instead of `server.log` beside each map.
#[allow(dead_code, reason = "Only rh-server redirects the shared log")]
pub fn log_to(path: PathBuf) {
    let _ = LOG_FILE.set(path);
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

/// What a connection's reader found of its hello.
enum Verdict {
    /// The room code was right or not.
    Code(bool),
    Account(Result<Who, (String, String)>),
}

enum Ev {
    New(u32, TcpStream, Box<dyn Write + Send>, IpAddr, Arc<AtomicBool>, String, Limit),
    Msg(u32, ToServer),
    /// A hello its reader already checked.
    Hello(u32, ToServer, Verdict),
    /// A map's text from an editor (an announced upload).
    Map(u32, Vec<u8>),
    /// A piece of a content file.
    Part(u32, Vec<u8>),
    Gone(u32, String),
    Stop,
}

struct Conn {
    tx: Sender<Arc<Vec<u8>>>,
    queued: Arc<AtomicUsize>,
    stream: TcpStream,
    ip: IpAddr,
    authed: Arc<AtomicBool>,
    limit: Limit,
    since: Instant,
    seen: Instant,
    peer: Option<Peer>,
    session: Option<String>,
    looks: (Instant, u32),
    /// Refused or sent away: nothing it still sends counts.
    closing: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct SessionRec {
    leases: Vec<[u64; 2]>,
    max_op: u64,
    /// On a server with accounts: whose session this is; another account cannot take it over.
    #[serde(default)]
    user: String,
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
    /// The account (in a room: the name given) and the time, for «кто что сделал».
    #[serde(default)]
    user: String,
    #[serde(default)]
    at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reverts: Option<String>,
}

/// The session the server's own changes go under.
const SERVER_SESSION: &str = "server";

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
    gate: Option<Arc<dyn Gate>>,
    /// «Кто что сделал», kept for good on a server with accounts.
    history: Option<super::history::History>,
    /// A server with accounts and no map yet: only an owner's upload is taken.
    nomap: bool,
    /// An owner announced a map: connection, file name, bytes.
    upload: Option<(u32, String, u64)>,
    /// The map's shared content; none when its folder cannot be made.
    store: Option<super::store::Store>,
    /// People who changed the map or sent it while this server runs: only their «this file is missing here»
    /// becomes a line of the content list. Someone who only opened the map lacks files nobody asked them for.
    placers: HashSet<String>,
}

/// What a server with accounts holds until an owner sends a map.
const EMPTY_MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n";

fn history_line(e: &Entry) -> super::history::Line {
    let (what, things, more) = super::history::summarize(&e.items);
    super::history::Line { seq: e.seq, at: e.at, user: e.user.clone(), session: e.session.clone(), what, things, more, reverts: e.reverts.clone(), items: e.items.clone() }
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
    let file = LOG_FILE.get().cloned().unwrap_or_else(|| dir.join("server.log"));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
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
/// On a server with accounts a missing map is not an error: the server waits for an owner to send one.
pub fn start(opts: Options) -> Result<Handle, String> {
    let map = std::path::absolute(&opts.map).unwrap_or(opts.map.clone());
    let dir = side_dir(&map);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не создать папку {}: {e}", dir.display()))?;
    let lock = lock_file(&dir.join("server.lock")).map_err(|_| "Эта карта уже открыта в режиме «Онлайн» в другом окне или на сервере этого компьютера. Закройте его или подключитесь к нему.".to_string())?;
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
                    std::io::ErrorKind::PermissionDenied => format!("Система не дала открыть порт {p}. Выберите другой номер порта."),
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
    log_line(&dir, &format!("Онлайн: порт {}:{port}, карта {}, изменение {}", opts.bind, if core.nomap { "ещё не прислана".to_string() } else { map.display().to_string() }, core.seq));
    let (tx, rx) = mpsc::channel::<Ev>();
    let live = Arc::new(AtomicUsize::new(0));
    {
        let tx = tx.clone();
        let live = live.clone();
        let (code, access) = (opts.code.clone(), opts.access.clone());
        std::thread::Builder::new()
            .name("together-accept".into())
            .spawn(move || accept_loop(listener, tx, live, code, access))
            .map_err(|e| e.to_string())?;
    }
    let status = core.status.clone();
    let thread = std::thread::Builder::new()
        .name("together-core".into())
        .spawn(move || core.run(rx, live))
        .map_err(|e| e.to_string())?;
    Ok(Handle { port, status, stop: tx, thread: Some(thread) })
}

fn accept_loop(listener: TcpListener, tx: Sender<Ev>, live: Arc<AtomicUsize>, code: String, access: Access) {
    let mut next = 1u32;
    let shaking: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        let Ok(addr) = stream.peer_addr() else { continue };
        if live.load(Ordering::SeqCst) >= proto::MAX_CONNECTIONS {
            // a TLS client cannot read plain words; it sees the connection close
            if matches!(access, Access::Code) {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = proto::write_json(&mut stream, &ToClient::Refuse { why: "full".into(), text: "К этой карте уже подключено слишком много людей.".into() });
            }
            continue;
        }
        let ip = addr.ip();
        // one address must not take every place while its handshakes crawl
        if matches!(access, Access::Accounts { .. }) {
            let mut h = shaking.lock().unwrap();
            let n = h.entry(ip).or_insert(0);
            if *n >= MAX_WAITING_PER_IP {
                continue;
            }
            *n += 1;
        }
        live.fetch_add(1, Ordering::SeqCst);
        let _ = stream.set_nodelay(true);
        let id = next;
        next = next.wrapping_add(1).max(1);
        let tx = tx.clone();
        let lv = live.clone();
        let (code, access) = (code.clone(), access.clone());
        let sh = shaking.clone();
        let shaken = move || {
            let mut h = sh.lock().unwrap();
            if let Some(n) = h.get_mut(&ip) {
                *n -= 1;
                if *n == 0 {
                    h.remove(&ip);
                }
            }
        };
        let spawned = std::thread::Builder::new().name("together-read".into()).spawn(move || {
            let authed = Arc::new(AtomicBool::new(false));
            let limit: Limit = Arc::new(Gauge::default());
            limit.set(proto::MAX_FRAME_HELLO, false);
            let nonce = proto::random_hex(16);
            let gate = match &access {
                Access::Code => None,
                Access::Accounts { gate, .. } => Some(gate.clone()),
            };
            let (reader, writer, raw): (Box<dyn std::io::Read + Send>, Box<dyn Write + Send>, TcpStream) = match &access {
                Access::Code => {
                    let (Ok(r), Ok(w)) = (stream.try_clone(), stream.try_clone()) else {
                        lv.fetch_sub(1, Ordering::SeqCst);
                        return;
                    };
                    let _ = r.set_read_timeout(Some(QUIET));
                    (Box::new(r), Box::new(w), stream)
                }
                Access::Accounts { tls, .. } => {
                    let r = super::tls::accept(stream, tls.clone(), QUIET);
                    shaken();
                    match r {
                        Ok(s) => (Box::new(s.reader), Box::new(s.writer), s.raw),
                        Err(_) => {
                            lv.fetch_sub(1, Ordering::SeqCst);
                            return;
                        }
                    }
                }
            };
            if tx.send(Ev::New(id, raw, writer, ip, authed.clone(), nonce.clone(), limit.clone())).is_err() {
                return;
            }
            read_loop(id, reader, tx, authed, limit, nonce, code, gate, ip);
        });
        if spawned.is_err() {
            live.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Reads one connection. The room-code proof and the password cost on purpose; they are checked here, so
/// a stream of wrong ones slows only its own connection, not the changes of everyone else.
#[allow(clippy::too_many_arguments)]
fn read_loop(id: u32, stream: Box<dyn std::io::Read + Send>, tx: Sender<Ev>, authed: Arc<AtomicBool>, limit: Limit, nonce: String, code: String, gate: Option<Arc<dyn Gate>>, ip: IpAddr) {
    let mut r = std::io::BufReader::with_capacity(64 << 10, stream);
    // the map frame comes right after its announcement, before the core has seen either
    let mut armed: Option<u32> = None;
    loop {
        let max = armed.map_or_else(|| limit.max.load(Ordering::SeqCst), |n| n.max(limit.max.load(Ordering::SeqCst)));
        match proto::read_frame::<ToServer>(&mut r, max) {
            Ok(Frame::Msg(m)) => {
                // the map must be the very next frame after its announcement
                armed = None;
                let ev = match &m {
                    ToServer::Hello { proof, login, .. } if !authed.load(Ordering::SeqCst) => match (&gate, login) {
                        (None, _) => {
                            let want = proto::proof(&nonce, &code);
                            let same = want.len() == proof.len() && want.bytes().zip(proof.bytes()).fold(0u8, |a, (x, y)| a | (x ^ y)) == 0;
                            Ev::Hello(id, m, Verdict::Code(same))
                        }
                        (Some(g), Some(l)) => {
                            let v = g.login(ip, l);
                            Ev::Hello(id, m, Verdict::Account(v))
                        }
                        (Some(_), None) => Ev::Hello(id, m, Verdict::Account(Err(("login".into(), "Этот сервер пускает по имени и паролю: обновите Rusty Hammer".into())))),
                    },
                    ToServer::Upload { bytes, .. } if authed.load(Ordering::SeqCst) && limit.owner.load(Ordering::SeqCst) && *bytes > 0 && *bytes < proto::MAX_FRAME_DOWN as u64 => {
                        armed = Some(*bytes as u32 + 1);
                        Ev::Msg(id, m)
                    }
                    _ => Ev::Msg(id, m),
                };
                if tx.send(ev).is_err() {
                    return;
                }
            }
            Ok(Frame::Map(b)) if armed.take().is_some() => {
                if tx.send(Ev::Map(id, b)).is_err() {
                    return;
                }
            }
            Ok(Frame::Map(_)) => {
                let _ = tx.send(Ev::Gone(id, "map frame from an editor".into()));
                return;
            }
            Ok(Frame::Part(b)) if authed.load(Ordering::SeqCst) && limit.parts.load(Ordering::SeqCst) => {
                armed = None;
                if tx.send(Ev::Part(id, b)).is_err() {
                    return;
                }
            }
            Ok(Frame::Part(_)) => {
                let _ = tx.send(Ev::Gone(id, "part frame from a viewer".into()));
                return;
            }
            Err(e) => {
                let _ = tx.send(Ev::Gone(id, e.to_string()));
                return;
            }
        }
    }
}

fn write_loop(mut stream: Box<dyn Write + Send>, raw: TcpStream, rx: Receiver<Arc<Vec<u8>>>, queued: Arc<AtomicUsize>) {
    let _ = raw.set_write_timeout(Some(QUIET));
    while let Ok(buf) = rx.recv() {
        let n = buf.len();
        if stream.write_all(&buf).and_then(|_| stream.flush()).is_err() {
            let _ = raw.shutdown(std::net::Shutdown::Both);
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
        let gate = match &opts.access {
            Access::Code => None,
            Access::Accounts { gate, .. } => Some(gate.clone()),
        };
        let nomap = gate.is_some() && !map.exists();
        let bytes = if nomap { EMPTY_MAP.as_bytes().to_vec() } else { std::fs::read(&map).map_err(|e| format!("Карта не читается: {} ({e})", map.display()))? };
        let text = String::from_utf8(bytes).map_err(|_| "В карте есть текст не в кодировке UTF-8: её нельзя открыть в режиме «Онлайн» без потерь".to_string())?;
        let sha = super::sha::hex(text.as_bytes());
        let mut doc = Doc::from_text(map.clone(), text).map_err(|e| format!("Карта повреждена: {e}"))?;
        if let Ok(g) = std::fs::read_to_string(crate::doc::groups_file(&map)) {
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
                notes.push(format!("Карту изменили вне режима «Онлайн». Прежний журнал отложен в {}", kept.display()));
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
            if e.seq != seq + 1 || check(&doc, &e.items, false).is_err() || apply(&mut doc, &e.items).is_err() {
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
        let store = match super::store::Store::open(&dir, opts.content) {
            Ok(s) => Some(s),
            Err(e) => {
                notes.push(format!("Общее содержимое карты недоступно: {e}"));
                None
            }
        };
        let mut core = Core {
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
            gate,
            history: None,
            nomap,
            upload: None,
            store,
            placers: HashSet::new(),
        };
        if core.gate.is_some() {
            let mut h = super::history::History::open(&core.dir.join("history"))?;
            // the journal is written first: a stop between the two leaves the history behind it
            let behind: Vec<&Entry> = core.log.iter().map(|(e, _)| e).filter(|e| e.seq > h.last_seq()).collect();
            for e in behind {
                h.push(&history_line(e))?;
            }
            core.history = Some(h);
        }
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
            let ev = rx.recv_timeout(Duration::from_millis(250));
            if STILL_OPEN.get().is_some_and(|open| !open()) {
                break;
            }
            match ev {
                Ok(Ev::Stop) => break,
                Ok(Ev::New(id, stream, writer, ip, authed, nonce, limit)) => self.on_new(id, stream, writer, ip, authed, nonce, limit, &live),
                Ok(Ev::Msg(id, m)) => self.on_msg(id, m, None),
                Ok(Ev::Hello(id, m, v)) => self.on_msg(id, m, Some(v)),
                Ok(Ev::Map(id, b)) => self.on_upload(id, b),
                Ok(Ev::Part(id, b)) => self.on_part(id, &b),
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
        let text = if self.gate.is_some() { "Сервер остановлен. Карта сохранена на сервере; редактор подключится снова, когда сервер вернётся." } else { "Хозяин закрыл комнату. Карта сохранена у него." };
        for id in ids {
            self.send(id, &ToClient::Refuse { why: "stopped".into(), text: text.into() });
            if let Some(c) = self.conns.get(&id) {
                let _ = c.stream.shutdown(std::net::Shutdown::Read);
            }
        }
        let _ = self.journal.sync_data();
        if let Some(h) = &mut self.history {
            h.sync();
        }
        self.flush_content();
        log_line(&self.dir, "Онлайн: сервер остановлен");
    }

    fn tick(&mut self, live: &Arc<AtomicUsize>, last_ping: &mut Instant) {
        if self.journal_dirty {
            let _ = self.journal.sync_data();
            self.journal_dirty = false;
        }
        if let Some(h) = &mut self.history {
            h.sync();
        }
        self.flush_content();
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
        // a moment of quiet first, so a save does not land in the middle of someone's drag; but not forever: ground
        // strokes held on and on would never leave one
        if self.seq != saved && save_due(self.opts.autosave, self.last_save.elapsed(), self.last_change.map(|t| t.elapsed())) {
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

    #[allow(clippy::too_many_arguments)]
    fn on_new(&mut self, id: u32, stream: TcpStream, writer: Box<dyn Write + Send>, ip: IpAddr, authed: Arc<AtomicBool>, nonce: String, limit: Limit, live: &Arc<AtomicUsize>) {
        let (tx, rx) = mpsc::channel();
        let queued = Arc::new(AtomicUsize::new(0));
        if let Ok(raw) = stream.try_clone() {
            let q = queued.clone();
            let _ = std::thread::Builder::new().name("together-write".into()).spawn(move || write_loop(writer, raw, rx, q));
        }
        let now = Instant::now();
        let waiting = self.conns.values().filter(|c| c.ip == ip && c.peer.is_none()).count();
        self.conns.insert(id, Conn { tx, queued, stream, ip, authed, limit, since: now, seen: now, peer: None, session: None, looks: (now, 0), closing: false });
        // a few at once is a reconnect racing its old connection; more is someone trying passwords in parallel
        if self.gate.is_some() && waiting >= MAX_WAITING_PER_IP {
            self.drop_conn(id, "too many unnamed connections from one address", live);
            return;
        }
        let name = if self.nomap { String::new() } else { self.map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
        let mode = if self.gate.is_some() { proto::Mode::Accounts } else { proto::Mode::Code };
        self.send(id, &ToClient::Challenge { proto: proto::PROTO, build: proto::build(), nonce, map: name, mode, server_name: self.opts.server_name.clone() });
    }

    /// Says why and closes; the reader then reports the connection gone.
    fn refuse(&mut self, id: u32, why: &str, text: &str) {
        if self.conns.get(&id).is_none_or(|c| c.closing) {
            return;
        }
        self.send(id, &ToClient::Refuse { why: why.into(), text: text.into() });
        if let Some(c) = self.conns.get_mut(&id) {
            c.closing = true;
            c.limit.set(proto::MAX_FRAME_HELLO, false);
            c.limit.parts.store(false, Ordering::SeqCst);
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
        if self.upload.as_ref().is_some_and(|u| u.0 == id) {
            self.upload = None;
        }
        if let Some(s) = &mut self.store {
            s.gone(id);
        }
        self.tell_dropped();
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

    /// `verdict`: for a hello, what its reader found of the room code or the login.
    fn on_msg(&mut self, id: u32, m: ToServer, verdict: Option<Verdict>) {
        let Some(c) = self.conns.get_mut(&id) else { return };
        if c.closing {
            return;
        }
        c.seen = Instant::now();
        let peer = c.peer.clone();
        let role = peer.as_ref().map_or(Role::Viewer, |p| p.role);
        let owner = self.gate.is_some() && role == Role::Owner;
        // a server without a map yet takes only what an owner needs to send one
        if self.nomap && peer.is_some() && !matches!(m, ToServer::Ping | ToServer::Bye | ToServer::Upload { .. } | ToServer::People | ToServer::Admin { .. } | ToServer::Password { .. }) {
            return;
        }
        match (m, peer) {
            (ToServer::Hello { proto: p, build, name, session, resume, .. }, None) => match verdict {
                Some(v) => self.on_hello(id, p, build, name, v, session, resume),
                None => self.refuse(id, "hello", "Ошибка подключения: представьтесь заново"),
            },
            (ToServer::Ping, _) => {}
            (ToServer::Bye, _) => {
                if let Some(c) = self.conns.get(&id) {
                    let _ = c.stream.shutdown(std::net::Shutdown::Both);
                }
            }
            (_, None) => self.refuse(id, "hello", "Сначала нужно представиться"),
            (ToServer::Hello { .. }, Some(_)) => {}
            (ToServer::Op { op, items, .. }, Some(_)) if !role.can_edit() => {
                self.send(id, &ToClient::Reject { op, why: "role".into(), text: "Вы — зритель: смотреть можно, менять нельзя".into(), facts: self.facts_of(&items) });
            }
            // a viewer holds nothing and drags nothing; asking is not an error worth a word
            (ToServer::Hold { .. } | ToServer::Moving { .. } | ToServer::Lease | ToServer::Save, Some(_)) if !role.can_edit() => {}
            (ToServer::Op { op, items, base, strict_base }, Some(p)) => self.on_op(id, p, op, items, base, strict_base),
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
            (ToServer::Upload { .. } | ToServer::Journal { .. } | ToServer::People | ToServer::Admin { .. } | ToServer::Password { .. }, Some(_)) if self.gate.is_none() => {
                self.send(id, &ToClient::AdminDone { ok: false, text: "В комнате на компьютере хозяина этого нет: только на сервере с именами и паролями".into(), invite: None });
            }
            (ToServer::Journal { before, user, thing, limit }, Some(_)) => {
                let limit = limit.unwrap_or(proto::JOURNAL_PAGE).clamp(1, proto::JOURNAL_PAGE) as usize;
                let (entries, more) = self.history.as_ref().map(|h| h.query(before, user.as_deref(), thing, limit)).unwrap_or_default();
                self.send(id, &ToClient::Journal { entries, more });
            }
            // two password hashes take a while: off this thread, so the editing of everyone else goes on
            (ToServer::Password { old, new }, Some(p)) => {
                static BUSY: AtomicUsize = AtomicUsize::new(0);
                let (Some(g), Some(c)) = (self.gate.clone(), self.conns.get(&id)) else { return };
                if BUSY.fetch_add(1, Ordering::SeqCst) >= 4 {
                    BUSY.fetch_sub(1, Ordering::SeqCst);
                    return self.done(id, false, "Сервер занят: попробуйте сменить пароль через минуту", None);
                }
                let (tx, queued, dir) = (c.tx.clone(), c.queued.clone(), self.dir.clone());
                let _ = std::thread::Builder::new().name("password".into()).spawn(move || {
                    let _busy = Busy(&BUSY);
                    let (ok, text) = match g.password(&p.user, &old, &new) {
                        Ok(()) => {
                            log_line(&dir, &format!("{} сменил(а) пароль", p.user));
                            (true, "Пароль изменён".to_string())
                        }
                        Err(e) => (false, e),
                    };
                    let buf = Arc::new(proto::encode_json(&ToClient::AdminDone { ok, text, invite: None }));
                    queued.fetch_add(buf.len(), Ordering::SeqCst);
                    if tx.send(buf.clone()).is_err() {
                        queued.fetch_sub(buf.len(), Ordering::SeqCst);
                    }
                });
            }
            (ToServer::Upload { .. } | ToServer::People | ToServer::Admin { .. }, Some(_)) if !owner => {
                self.send(id, &ToClient::AdminDone { ok: false, text: "Это может только хозяин сервера".into(), invite: None });
            }
            (ToServer::Upload { name, bytes }, Some(p)) => self.on_announce(id, &p, name, bytes),
            (ToServer::People, Some(_)) => {
                let online: Vec<String> = self.conns.values().filter_map(|c| c.peer.as_ref().map(|p| p.user.clone())).collect();
                let people = self.gate.as_ref().map(|g| g.people(&online)).unwrap_or_default();
                self.send(id, &ToClient::People { people });
            }
            (ToServer::Admin { act }, Some(p)) => self.on_admin(id, &p, act),
            (ToServer::Facts { keys }, Some(_)) => {
                let facts = keys.into_iter().take(proto::MAX_ITEMS).map(|key| key.whole()).map(|key| Fact { state: self.doc.net_state(&key), key }).collect();
                self.send(id, &ToClient::Facts { facts });
            }
            (ToServer::Offer { files, .. }, Some(_)) if !role.can_edit() => {
                let refused = files.into_iter().take(proto::OFFER_MAX).map(|f| proto::Refused { path: f.path.chars().take(180).collect(), why: "role".into(), text: "Вы — зритель: добавлять содержимое нельзя".into() }).collect();
                self.send(id, &ToClient::Wanted { want: Vec::new(), refused });
            }
            (ToServer::Offer { files, missing }, Some(p)) => self.on_offer(id, &p, files, missing),
            (ToServer::Fetch { hash, from, len }, Some(_)) => {
                let Some(s) = &self.store else { return self.send(id, &ToClient::NoPart { hash, text: "Общее содержимое на этом сервере недоступно".into() }) };
                match s.fetch(&hash, from, len) {
                    Ok(frames) => {
                        if let Some(c) = self.conns.get(&id) {
                            for f in frames {
                                c.push(Arc::new(f));
                            }
                        }
                    }
                    Err(text) => {
                        let hash: String = hash.chars().take(64).collect();
                        self.send(id, &ToClient::NoPart { hash, text })
                    }
                }
            }
            (ToServer::Unshare { .. }, Some(_)) if !owner => {
                self.send(id, &ToClient::AdminDone { ok: false, text: "Убрать общее содержимое может только хозяин сервера".into(), invite: None });
            }
            (ToServer::Unshare { path }, Some(p)) => {
                let gone = self.store.as_mut().and_then(|s| s.unshare(&path));
                match gone {
                    Some(e) => {
                        log_line(&self.dir, &format!("{} убрал(а) из содержимого карты {}", p.name, e.path));
                        self.done(id, true, format!("Убрано: {}", e.path), None);
                        self.broadcast(&ToClient::Unshared { paths: vec![e.path], by: p.name.clone() }, None);
                    }
                    None => self.done(id, false, "Такого файла нет в содержимом карты", None),
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_hello(&mut self, id: u32, p: u32, build: String, name: String, verdict: Verdict, session: String, resume: Option<proto::Resume>) {
        let ip = self.conns[&id].ip;
        if p != proto::PROTO {
            let theirs = build.chars().take(40).collect::<String>();
            let text = if self.gate.is_some() {
                format!("На сервере Rusty Hammer {} (протокол {}), у вас {theirs}. Поставьте ту же версию, что на сервере.", proto::build(), proto::PROTO)
            } else {
                format!("У вас и у хозяина разные версии Rusty Hammer (у хозяина {}, у вас {theirs}). Поставьте всем одну и ту же версию.", proto::build())
            };
            return self.refuse(id, "version", &text);
        }
        let who = match verdict {
            Verdict::Code(code_ok) => {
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
                    return self.refuse(id, "code", "Неверный код комнаты. Спросите код у того, кто открыл комнату.");
                }
                self.wrong.remove(&ip);
                None
            }
            Verdict::Account(Err((why, text))) => {
                log_line(&self.dir, &format!("не пущен вход с {ip}: {text}"));
                return self.refuse(id, &why, &text);
            }
            // the password was checked on the reader; a block, a reset or a new role may have come since
            Verdict::Account(Ok(w)) => match self.gate.as_ref().and_then(|g| g.role(&w.user)) {
                Some((role, false)) => Some(Who { user: w.user, role }),
                Some((_, true)) => return self.refuse(id, "blocked", "Хозяин сервера закрыл вам вход."),
                None => return self.refuse(id, "login", "Неверное имя или пароль"),
            },
        };
        if self.conns.values().filter(|c| c.peer.is_some()).count() >= proto::MAX_PEOPLE {
            return self.refuse(id, "full", &format!("Над картой уже работают {} человек — больше нельзя.", proto::MAX_PEOPLE));
        }
        let session: String = session.chars().filter(|c| c.is_ascii_alphanumeric()).take(64).collect();
        if session.len() < 8 {
            return self.refuse(id, "hello", "Ошибка подключения: нет номера сеанса");
        }
        if let Some(w) = &who {
            // a record without a name is one this server never bound: its ids are not this person's
            if self.state.sessions.get(&session).is_some_and(|s| s.user != w.user && (!s.user.is_empty() || !s.leases.is_empty())) || session == SERVER_SESSION {
                return self.refuse(id, "hello", "Ошибка подключения: этот сеанс начат под другим именем. Перезапустите редактор.");
            }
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
        let given = who.as_ref().map(|w| w.user.clone()).unwrap_or(name);
        let mut name: String = given.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(proto::MAX_NAME).collect();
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
        let (user, role) = who.map(|w| (w.user, w.role)).unwrap_or((String::new(), Role::Editor));
        let peer = Peer { id: self.next_peer, name, color, user, role };
        self.next_peer += 1;
        if self.nomap {
            if role != Role::Owner {
                return self.refuse(id, "nomap", "На сервере ещё нет карты. Её должен прислать хозяин сервера.");
            }
            let c = self.conns.get_mut(&id).unwrap();
            c.peer = Some(peer.clone());
            c.session = Some(session);
            c.authed.store(true, Ordering::SeqCst);
            c.limit.set(proto::MAX_FRAME_UP, true);
            log_line(&self.dir, &format!("пришёл {} с {ip}: карты ещё нет, ждём её от хозяина", peer.name));
            self.send(id, &ToClient::NoMap);
            self.update_status();
            return;
        }
        let log_start = self.log.front().map_or(self.seq, |(e, _)| e.seq - 1);
        // a session catches up only up to where this server's own stream to it reached; a claim beyond that,
        // or from a session it never served, gets the whole map
        let reached = self.reached.get(&session).copied();
        let caught_up = resume.filter(|r| r.line == self.state.line && r.seq >= log_start && reached.is_some_and(|m| r.seq <= m)).map(|r| CatchUp {
            missed: self.log.iter().filter(|(e, _)| e.seq > r.seq).map(|(e, _)| (e.seq, e.peer, e.session.clone(), e.op, e.items.clone())).collect(),
        });
        // a fresh copy of the map takes a fresh range: ids this session used before may be in it already
        // bound before the lease reaches the disk, so after a crash the ids still belong to this person
        self.state.sessions.entry(session.clone()).or_default().user = peer.user.clone();
        // a viewer makes nothing: ids for it would only use the range up; it gets them when it may edit
        let lease = if !peer.role.can_edit() || caught_up.is_some() && self.state.sessions.get(&session).is_some_and(|s| !s.leases.is_empty()) {
            [0, 0]
        } else {
            match self.new_lease(&session) {
                Ok(r) => r,
                Err(e) => return self.refuse(id, "ids", &e),
            }
        };
        {
            let c = self.conns.get_mut(&id).unwrap();
            c.peer = Some(peer.clone());
            c.session = Some(session);
            c.authed.store(true, Ordering::SeqCst);
            c.limit.set(proto::MAX_FRAME_UP, self.gate.is_some() && peer.role == Role::Owner);
            c.limit.parts.store(peer.role.can_edit(), Ordering::SeqCst);
        }
        let holds: Vec<(u32, Vec<u64>)> = self.held.iter().map(|(p, ids)| (*p, ids.iter().copied().collect())).collect();
        let snapshot = caught_up.is_none();
        let caught_n = caught_up.as_ref().map_or(0, |c| c.missed.len());
        self.send(id, &ToClient::Welcome { you: peer.clone(), line: self.state.line.clone(), seq: self.seq, lease, peers: self.peers(), holds, packs: Vec::new(), caught_up, caps: proto::Caps { ground_size: true } });
        if snapshot {
            let text = self.doc.render();
            let name = self.map.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let asides = self.doc.aside(GROUPS).map(|g| (GROUPS.to_string(), g.to_string())).into_iter().collect();
            self.send(id, &ToClient::Map { seq: self.seq, name, bytes: text.len() as u64, asides });
            if let Some(c) = self.conns.get(&id) {
                c.push(Arc::new(proto::encode(proto::KIND_MAP, text.as_bytes())));
            }
        }
        if let Some(s) = &self.store {
            self.send(id, &ToClient::Contents { entries: s.list(), full: true });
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

    fn on_op(&mut self, id: u32, p: Peer, op: u64, items: Vec<Item>, base: u64, strict_base: bool) {
        let session = self.conns[&id].session.clone().unwrap_or_default();
        let max_op = self.state.sessions.get(&session).map_or(0, |s| s.max_op);
        let facts = |doc: &Doc, items: &[Item]| items.iter().map(|i| Fact { key: i.key.whole(), state: doc.net_state(&i.key.whole()) }).collect::<Vec<_>>();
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
        let verdict = self.judge(p.id, &session, base, strict_base, &leases, &items);
        if let Err((why, text)) = verdict {
            let f = facts(&self.doc, &items);
            if let Some(rec) = self.state.sessions.get_mut(&session) {
                rec.max_op = rec.max_op.max(op);
            }
            return self.send(id, &ToClient::Reject { op, why, text, facts: f });
        }
        let user = if p.user.is_empty() { p.name.clone() } else { p.user.clone() };
        let mine = match self.own_numbers(&items) {
            Ok(m) => m,
            Err((why, text)) => {
                let f = facts(&self.doc, &items);
                if let Some(rec) = self.state.sessions.get_mut(&session) {
                    rec.max_op = rec.max_op.max(op);
                }
                return self.send(id, &ToClient::Reject { op, why, text, facts: f });
            }
        };
        if mine.is_empty() {
            // every number it sends is there already: nothing to keep, the sender is answered as taken
            if let Some(rec) = self.state.sessions.get_mut(&session) {
                rec.max_op = rec.max_op.max(op);
            }
            return self.send(id, &ToClient::Ack { op, seq: self.seq });
        }
        match self.commit(Some((id, &p)), &session, op, mine, user, None) {
            Ok(_) => {
                self.placers.insert(Self::content_user(&p));
            }
            Err((why, text)) => {
                let f = facts(&self.doc, &items);
                self.send(id, &ToClient::Reject { op, why, text, facts: f });
            }
        }
    }

    fn done(&self, id: u32, ok: bool, text: impl Into<String>, invite: Option<String>) {
        self.send(id, &ToClient::AdminDone { ok, text: text.into(), invite });
    }

    /// Connections of one account.
    fn conns_of(&self, user: &str) -> Vec<u32> {
        self.conns.iter().filter(|(_, c)| c.peer.as_ref().is_some_and(|p| proto::same_user(&p.user, user))).map(|(id, _)| *id).collect()
    }

    fn send_away(&mut self, user: &str, why: &str, text: &str) -> usize {
        let ids = self.conns_of(user);
        for id in &ids {
            if let Some(pid) = self.conns.get(id).and_then(|c| c.peer.as_ref().map(|p| p.id)) {
                self.release_all(pid);
            }
            self.refuse(*id, why, text);
        }
        ids.len()
    }

    fn on_admin(&mut self, id: u32, by: &Peer, act: proto::AdminAct) {
        use proto::AdminAct as A;
        let Some(gate) = self.gate.clone() else { return };
        let exists = |u: &str| gate.role(u).is_some();
        match act {
            A::Kick { user } => {
                if !exists(&user) {
                    return self.done(id, false, format!("На сервере нет человека «{user}»"), None);
                }
                if proto::same_user(&user, &by.user) {
                    return self.done(id, false, "Себя отключить нельзя", None);
                }
                let n = self.send_away(&user, "kicked", "Хозяин сервера отключил вас. Подключиться можно снова.");
                log_line(&self.dir, &format!("{} отключил(а) {user}", by.user));
                let text = if n > 0 { format!("{user} отключён(а)") } else { format!("{user} сейчас не на сервере") };
                self.done(id, true, text, None)
            }
            A::Revert { user, since, count } => {
                if !exists(&user) {
                    return self.done(id, false, format!("На сервере нет человека «{user}»"), None);
                }
                let (ok, text) = self.revert(&by.user, &user, since, count);
                self.done(id, ok, text, None)
            }
            act => match gate.admin(&by.user, &act) {
                Ok((text, invite)) => {
                    log_line(&self.dir, &format!("{}: {text}", by.user));
                    // the answer first: the owner may be among those sent away
                    self.done(id, true, text, invite);
                    match &act {
                        A::SetRole { user, role } => self.set_role_live(user, *role),
                        A::Block { user } => {
                            self.send_away(user, "blocked", "Хозяин сервера закрыл вам вход.");
                        }
                        A::ResetPassword { user } => {
                            self.send_away(user, "login", "Хозяин сервера сбросил ваш пароль. Войдите с кодом, который он вам передаст.");
                        }
                        _ => {}
                    }
                }
                Err(e) => self.done(id, false, e, None),
            },
        }
    }

    fn set_role_live(&mut self, user: &str, role: Role) {
        for cid in self.conns_of(user) {
            let Some(c) = self.conns.get_mut(&cid) else { continue };
            c.limit.owner.store(role == Role::Owner, Ordering::SeqCst);
            c.limit.parts.store(role.can_edit(), Ordering::SeqCst);
            let Some(pid) = c.peer.as_mut().map(|p| {
                p.role = role;
                p.id
            }) else {
                continue;
            };
            if !role.can_edit() {
                self.release_all(pid);
                if let Some(s) = &mut self.store {
                    s.stop_sending(cid);
                }
                self.tell_dropped();
            }
            self.broadcast(&ToClient::Role { peer: pid, role }, None);
            let session = self.conns.get(&cid).and_then(|c| c.session.clone()).unwrap_or_default();
            if role.can_edit() && self.state.sessions.get(&session).is_none_or(|s| s.leases.is_empty()) {
                match self.new_lease(&session) {
                    Ok(r) => self.send(cid, &ToClient::Lease { range: r }),
                    Err(e) => self.refuse(cid, "ids", &e),
                }
            }
        }
        self.update_status();
    }

    /// Takes back `target`'s changes, newest first, each as a change of the server's own. A change is left
    /// alone when someone else changed one of its things after it, or holds one now: taking it back would
    /// wipe their work. Returns whether anything was taken back and the sentence for the owner.
    fn revert(&mut self, by: &str, target: &str, since: Option<u64>, count: Option<u32>) -> (bool, String) {
        let Some(h) = &self.history else { return (false, "Истории правок нет".into()) };
        let want = count.unwrap_or(if since.is_some() { proto::REVERT_MAX } else { 1 }).clamp(1, proto::REVERT_MAX);
        let mut later: HashSet<NetKey> = HashSet::new();
        let mut plan = Vec::new();
        let mut skipped = 0u32;
        h.scan_back(|l| {
            if since.is_some_and(|s| l.seq <= s) || plan.len() as u32 + skipped >= want {
                return false;
            }
            let theirs = proto::same_user(&l.user, target) && l.reverts.is_none();
            if theirs && !l.items.iter().any(|i| later.contains(&i.key)) {
                plan.push(l);
            } else {
                if theirs {
                    skipped += 1;
                }
                later.extend(l.items.iter().map(|i| i.key.clone()));
            }
            true
        });
        let all = [[0, proto::ID_LIMIT]];
        let mut done = 0u32;
        for l in plan {
            let back: Vec<Item> = l.items.iter().map(|i| Item { key: i.key.clone(), before: i.after.clone(), after: i.before.clone() }).collect();
            let held = back.iter().any(|i| i.key.held_id().is_some_and(|k| self.holds.contains_key(&k)));
            let fits = check(&self.doc, &back, true).is_ok() && back.iter().all(|i| valid_state(&i.key, &i.after).is_ok()) && self.judge_inner_ids(&all, &back).is_ok() && !self.ids_taken_since(&back);
            if held || !fits {
                skipped += 1;
                continue;
            }
            match self.commit(None, SERVER_SESSION, 0, back, by.to_string(), Some(target.to_string())) {
                Ok(_) => done += 1,
                Err(_) => skipped += 1,
            }
        }
        log_line(&self.dir, &format!("{by} отменил(а) правки {target}: {done}, не отменено {skipped}"));
        let mut text = if done > 0 { format!("Отменено правок {target}: {done}") } else { format!("Правки {target} не отменены") };
        if skipped > 0 {
            text.push_str(&format!(". Не тронуто {skipped}: эти вещи после него(неё) меняли другие или их сейчас кто-то держит"));
        }
        (done > 0, text)
    }

    fn on_announce(&mut self, id: u32, by: &Peer, name: String, bytes: u64) {
        if self.upload.is_some() {
            return self.send(id, &ToClient::Uploaded { ok: false, text: "Карта уже отправляется".into() });
        }
        if bytes == 0 || bytes > proto::MAX_FRAME_DOWN as u64 - 1 {
            return self.send(id, &ToClient::Uploaded { ok: false, text: "Карта слишком большая для отправки".into() });
        }
        let stem = name.rsplit(['/', '\\']).next().unwrap_or("");
        let stem = stem.strip_suffix(".vmf").or_else(|| stem.strip_suffix(".VMF")).unwrap_or(stem);
        // the name becomes a file on the server: letters, digits, - and _ only, so no path can come of it
        let stem: String = stem.chars().filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_').take(64).collect();
        let stem = if stem.is_empty() { "map".to_string() } else { stem };
        log_line(&self.dir, &format!("{} отправляет карту {stem}.vmf ({bytes} байт)", by.user));
        self.upload = Some((id, stem, bytes));
    }

    fn on_upload(&mut self, id: u32, bytes: Vec<u8>) {
        let Some((up, stem, want)) = self.upload.take() else { return };
        if up != id {
            self.upload = Some((up, stem, want));
            return;
        }
        // announced as an owner; it may have stopped being one while the map was on its way
        if !self.conns.get(&id).is_some_and(|c| !c.closing && c.peer.as_ref().is_some_and(|p| p.role == Role::Owner)) {
            return;
        }
        let r = self.replace_map(&stem, want, bytes);
        let (ok, text) = match &r {
            Ok(t) => (true, t.clone()),
            Err(e) => (false, e.clone()),
        };
        log_line(&self.dir, &format!("карта {}: {text}", if ok { "заменена" } else { "не принята" }));
        if let Some(p) = self.conns.get(&id).and_then(|c| c.peer.as_ref()).filter(|_| ok) {
            self.placers.insert(Self::content_user(p));
        }
        self.send(id, &ToClient::Uploaded { ok, text });
        if ok {
            let ids: Vec<u32> = self.conns.keys().copied().collect();
            for c in ids {
                self.refuse(c, "reload", "Хозяин прислал на сервер новую карту: подключаюсь заново");
            }
        }
    }

    /// The uploaded text becomes the map: the old one saved and copied to the backups, the new one written
    /// and opened in place of the old.
    fn replace_map(&mut self, stem: &str, want: u64, bytes: Vec<u8>) -> Result<String, String> {
        if bytes.len() as u64 != want {
            return Err("карта пришла не целиком".into());
        }
        let text = String::from_utf8(bytes).map_err(|_| "в карте есть текст не в кодировке UTF-8".to_string())?;
        let dir = self.map.parent().map(Path::to_path_buf).unwrap_or_default();
        let new = dir.join(format!("{stem}.vmf"));
        Doc::from_text(new.clone(), text.clone()).map_err(|e| format!("карта не читается: {e}"))?;
        if !self.nomap {
            let saved = self.state.saved.as_ref().map_or(0, |s| s.seq);
            if self.seq != saved {
                self.save_now("перед заменой карты");
                if self.state.saved.as_ref().map_or(0, |s| s.seq) != self.seq {
                    return Err("прежняя карта не сохранилась, замена отменена".into());
                }
            }
            crate::doc::backup_file(&self.map, &self.opts.backups, self.opts.keep_backups)?;
            if new.exists() && new != self.map {
                crate::doc::backup_file(&new, &self.opts.backups, self.opts.keep_backups)?;
            }
        }
        write_durable(&new, text.as_bytes())?;
        let _ = std::fs::remove_file(crate::doc::groups_file(&new));
        let old_map = self.map.clone();
        let old_dir = self.dir.clone();
        let same = new == old_map;
        let new_dir = side_dir(&new);
        let lock = if same { self.lock.take() } else {
            std::fs::create_dir_all(&new_dir).map_err(|e| e.to_string())?;
            Some(lock_file(&new_dir.join("server.lock")).map_err(|e| e.to_string())?)
        };
        let mut opts = self.opts.clone();
        opts.map = new.clone();
        let mut core = match Core::open(new.clone(), new_dir, opts) {
            Ok(c) => c,
            Err(e) => {
                if same {
                    self.lock = lock;
                }
                return Err(e);
            }
        };
        core.lock = lock;
        core.conns = std::mem::take(&mut self.conns);
        core.wrong = std::mem::take(&mut self.wrong);
        core.next_peer = self.next_peer;
        core.status = self.status.clone();
        {
            let mut st = core.status.lock().unwrap();
            st.map = new.display().to_string();
            st.note.clear();
        }
        let was_nomap = self.nomap;
        *self = core;
        if !same {
            if !was_nomap {
                let _ = std::fs::remove_file(&old_map);
                let _ = std::fs::remove_file(crate::doc::groups_file(&old_map));
            }
            // its journal is in the saved map; its history goes along with the backups
            let keep = self.opts.backups.join(format!("{}.together-{}", old_map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), crate::doc::chrono_stamp()));
            let _ = std::fs::create_dir_all(&self.opts.backups);
            let _ = std::fs::rename(&old_dir, &keep);
        }
        self.update_status();
        Ok(format!("карта {stem}.vmf на сервере, изменение {}", self.seq))
    }

    /// Who a person is in the content list: the account, or in a room the name given.
    fn content_user(p: &Peer) -> String {
        if p.user.is_empty() { p.name.clone() } else { p.user.clone() }
    }

    fn on_offer(&mut self, id: u32, p: &Peer, files: Vec<proto::FileOffer>, missing: Vec<String>) {
        let Some(s) = &mut self.store else {
            let refused = files.into_iter().take(proto::OFFER_MAX).map(|f| proto::Refused { path: f.path.chars().take(180).collect(), why: "off".into(), text: "Общее содержимое на этом сервере недоступно".into() }).collect();
            return self.send(id, &ToClient::Wanted { want: Vec::new(), refused });
        };
        let user = Self::content_user(p);
        let missing = if self.placers.contains(&user) { missing } else { Vec::new() };
        let (want, refused, added) = s.offer(id, &user, files, missing, unix_now());
        for r in &refused {
            log_line(&self.dir, &format!("содержимое от {user} не принято: {}", r.text));
        }
        self.send(id, &ToClient::Wanted { want, refused });
        if !added.is_empty() {
            self.broadcast(&ToClient::Contents { entries: added, full: false }, None);
        }
    }

    fn on_part(&mut self, id: u32, body: &[u8]) {
        // the role may have changed between the reader's look and now
        let Some(p) = self.conns.get_mut(&id).filter(|c| !c.closing).and_then(|c| {
            c.seen = Instant::now();
            c.peer.clone()
        }) else {
            return;
        };
        if !p.role.can_edit() {
            return;
        }
        let Some(s) = &mut self.store else { return };
        match s.part(id, body) {
            Ok((_, super::store::PartDone::More(None))) => {}
            Ok((h, super::store::PartDone::More(Some(have)))) => self.send(id, &ToClient::Got { hash: proto::hash_hex(&h), have }),
            Ok((h, super::store::PartDone::Stored(lines))) => {
                let names: Vec<&str> = lines.iter().map(|e| e.path.as_str()).collect();
                log_line(&self.dir, &format!("{} добавил(а) в содержимое карты: {}", Self::content_user(&p), names.join(", ")));
                self.send(id, &ToClient::Stored { hash: proto::hash_hex(&h), ok: true, text: String::new() });
                if !lines.is_empty() {
                    self.broadcast(&ToClient::Contents { entries: lines, full: false }, None);
                }
            }
            Err((h, text)) => {
                log_line(&self.dir, &format!("содержимое от {} не принято: {text}", Self::content_user(&p)));
                self.send(id, &ToClient::Stored { hash: proto::hash_hex(&h), ok: false, text });
            }
        }
        self.tell_dropped();
    }

    /// Lines of files that stopped coming: everyone hears why, so a thing waiting for one stops waiting.
    fn tell_dropped(&mut self) {
        let lines = self.store.as_mut().map(|s| s.take_dropped()).unwrap_or_default();
        if !lines.is_empty() {
            self.broadcast(&ToClient::Contents { entries: lines, full: false }, None);
        }
    }

    fn flush_content(&mut self) {
        if let Some(Err(e)) = self.store.as_mut().map(|s| s.flush()) {
            log_line(&self.dir, &format!("список содержимого карты не записан: {e}"));
        }
    }

    fn facts_of(&self, items: &[Item]) -> Vec<Fact> {
        items.iter().map(|i| Fact { key: i.key.whole(), state: self.doc.net_state(&i.key.whole()) }).collect()
    }

    /// Puts a judged change in: the document, the journal (before anyone hears of it), the history, then
    /// everyone. `from`: the connection that sent it; none for the server's own change.
    fn commit(&mut self, from: Option<(u32, &Peer)>, session: &str, op: u64, items: Vec<Item>, user: String, reverts: Option<String>) -> Result<u64, (String, String)> {
        let replaced: Vec<(u64, Vec<u64>)> = items
            .iter()
            .filter_map(|i| match i.key {
                NetKey::Solid(s) => Some((s, self.doc.solid(s).map(crate::doc::text_ids).unwrap_or_default())),
                _ => None,
            })
            .collect();
        let was = states_of(&self.doc, &items);
        if let Err(e) = apply(&mut self.doc, &items) {
            return Err(("bad".into(), format!("Изменение не применилось: {e}")));
        }
        self.seq += 1;
        let seq = self.seq;
        let entry = Entry { seq, session: session.to_string(), peer: from.map_or(0, |(_, p)| p.id), op, items, user, at: unix_now(), reverts };
        let mut line = serde_json::to_vec(&entry).unwrap_or_default();
        line.push(b'\n');
        // on a standing server an answered change is on the disk itself, not only in the system's cache
        let durable = self.gate.is_some();
        if let Err(e) = self.journal.write_all(&line).and_then(|_| self.journal.flush()).and_then(|_| if durable { self.journal.sync_data() } else { Ok(()) }) {
            // not in the journal, not accepted: a restart would not know it
            log_line(&self.dir, &format!("журнал не записан: {e}"));
            self.seq -= 1;
            take_back(&mut self.doc, was);
            return Err(("disk".into(), format!("Сервер не смог записать изменение на диск: {e}")));
        }
        self.journal_dirty = !durable;
        if let Some(h) = &mut self.history {
            if let Err(e) = h.push(&history_line(&entry)) {
                log_line(&self.dir, &e);
            }
        }
        if let (Some(g), Some(_)) = (&self.gate, from) {
            g.counted(&entry.user, 1);
        }
        if session != SERVER_SESSION {
            if let Some(rec) = self.state.sessions.get_mut(session) {
                rec.max_op = op;
            }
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
                self.name_at.insert(n, (seq, session.to_string()));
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
        if let Some((id, _)) = from {
            self.send(id, &ToClient::Ack { op, seq });
        }
        self.broadcast(&ToClient::Applied { seq, by: entry.peer, items: entry.items.clone(), user: entry.user.clone(), at: entry.at }, from.map(|(id, _)| id));
        let n = line.len();
        self.log_bytes += n;
        self.log.push_back((entry, n));
        while self.log.len() > LOG_ITEMS || self.log_bytes > LOG_BYTES {
            if let Some((_, n)) = self.log.pop_front() {
                self.log_bytes -= n;
            }
        }
        let saved = self.state.saved.as_ref().map_or(0, |s| s.seq);
        if self.opts.save_every > 0 && seq - saved >= self.opts.save_every {
            self.save_now(&format!("каждые {} изменений", self.opts.save_every));
        }
        self.update_status();
        Ok(seq)
    }
    /// Ground numbers as a change of the server's own text: what it has at those places before, what goes there
    /// after. The sender's `before` was read from its own copy and says nothing the journal or a take-back may
    /// trust.
    fn own_numbers(&self, items: &[Item]) -> Result<Vec<Item>, (String, String)> {
        let mut out = Vec::new();
        for it in items {
            match (&it.key, &it.after) {
                (NetKey::Ground(s), NetState::Ground(Some(c))) => {
                    let text = self.doc.solid(*s).ok_or_else(|| ("stale".to_string(), "Этого куска земли уже нет".to_string()))?;
                    let (b, a) = crate::doc::ground::against(text, c).map_err(|e| ("bad".to_string(), e))?;
                    // numbers already there change nothing and go nowhere
                    if !a.is_empty() {
                        out.push(Item { key: it.key.clone(), before: NetState::Ground(Some(b)), after: NetState::Ground(Some(a)) });
                    }
                }
                _ => out.push(it.clone()),
            }
        }
        Ok(out)
    }

    /// Whether a change may go in: nobody else holds what it touches, the sender saw the current state of
    /// every thing, and new things take ids of the sender's ranges (or ids that existed before).
    /// When `strict_base` is true, the server also requires `self.seq == base` and full solid states
    /// (no `NetKey::Ground` cell diffs) so structural topology edits stay atomic across concurrent peers.
    fn judge(&self, peer: u32, session: &str, base: u64, strict_base: bool, leases: &[[u64; 2]], items: &[Item]) -> Result<(), (String, String)> {
        if items.is_empty() || items.len() > proto::MAX_ITEMS {
            return Err(("bad".into(), "Пустое или слишком большое изменение".into()));
        }
        if strict_base && self.seq != base {
            return Err(("stale".into(), "Карта на сервере уже изменилась — повторите изменение размера земли".into()));
        }
        let mut seen = HashSet::new();
        for it in items {
            if !seen.insert(&it.key) || !it.before.fits(&it.key) || !it.after.fits(&it.key) {
                return Err(("bad".into(), "Изменение составлено с ошибкой".into()));
            }
            if strict_base && matches!(it.key, NetKey::Ground(_)) {
                return Err(("bad".into(), "Изменение размера земли должно передавать блоки целиком".into()));
            }
            // ground: the numbers of the last stroke taken win, whoever holds the piece or changed other numbers
            // of it meanwhile; only a brush moved or rebuilt since refuses them
            let twin = match it.key {
                NetKey::Ground(s) => Some(NetKey::Solid(s)),
                NetKey::Solid(s) => Some(NetKey::Ground(s)),
                _ => None,
            };
            if twin.is_some_and(|k| seen.contains(&k)) {
                return Err(("bad".into(), "Изменение составлено с ошибкой".into()));
            }
            if let (NetKey::Ground(s), NetState::Ground(Some(c))) = (&it.key, &it.after) {
                match self.doc.solid(*s) {
                    Some(t) if crate::doc::ground::frame(t) == c.frame => {}
                    Some(_) => return Err(("stale".into(), "Этот кусок земли уже передвинули или перестроили".into())),
                    None => return Err(("stale".into(), "Этого куска земли уже нет".into())),
                }
                valid_state(&it.key, &it.after).map_err(|e| ("bad".to_string(), e))?;
                continue;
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
    /// Whether bringing these back would give a number to two things: an id that came back may since
    /// have gone to a side of a block, or a side's id to a new thing.
    fn ids_taken_since(&self, items: &[Item]) -> bool {
        items.iter().any(|it| {
            let own = it.key.held_id().is_some_and(|k| self.inner.get(&k).is_some_and(|o| !matches!(it.key, NetKey::Solid(s) | NetKey::Ground(s) if s == *o)));
            let sides = match (&it.key, &it.after) {
                (NetKey::Solid(s), NetState::Solid(Some(t), _)) => {
                    let had: HashSet<u64> = self.doc.solid(*s).map(crate::doc::text_ids).unwrap_or_default().into_iter().collect();
                    crate::doc::text_ids(t).into_iter().any(|i| !had.contains(&i) && i != *s && (self.doc.get(i).is_some() || self.doc.solid(i).is_some()))
                }
                _ => false,
            };
            own || sides
        })
    }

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
            write_durable(&crate::doc::groups_file(&self.map), g.as_bytes()).map_err(|e| format!("группы не записаны: {e}"))?;
        }
        self.state.saving = Some(rec.clone());
        self.write_state()?;
        if let Err(e) = crate::doc::backup_file(&self.map, &self.opts.backups, self.opts.keep_backups) {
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

/// One running piece of work counted in `.0`, given back when it ends however it ends.
struct Busy(&'static AtomicUsize);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Positions further out than this are no map's: the compilers and the game work well inside it.
pub const COORD_LIMIT: f64 = 32768.0;

/// One keyvalue's numbers: none may be NaN or infinite (a transform built from it breaks the view), and a
/// position, a plane point or a box corner stays within [`COORD_LIMIT`].
pub(crate) fn numbers_ok(k: &str, v: &str) -> Result<(), String> {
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
pub(crate) fn text_numbers_ok(t: &str) -> Result<(), String> {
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
        NetState::Ground(Some(c)) => {
            crate::doc::ground::check(c)?;
            c.sides.iter().flat_map(|s| s.axes.iter()).try_for_each(|(k, v)| numbers_ok(k, v))
        }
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

/// Whether an autosave is due `since_save` after the last one, `since_change` after the last change.
fn save_due(every: Duration, since_save: Duration, since_change: Option<Duration>) -> bool {
    since_save >= every && (since_change.is_none_or(|t| t >= Duration::from_secs(2)) || since_save >= every + QUIET_WAIT_MAX)
}

/// Whether every item's `before` is the document's current state. Ground numbers: with `exact` those numbers are
/// still there; without, only the brush is of the same make-up (a stroke was taken over others' numbers on the spot).
pub fn check(doc: &Doc, items: &[Item], exact: bool) -> Result<(), String> {
    for it in items {
        if let (NetKey::Ground(id), NetState::Ground(Some(c))) = (&it.key, &it.before) {
            if !doc.solid(*id).is_some_and(|t| if exact { crate::doc::ground::holds(t, c) } else { crate::doc::ground::frame(t) == c.frame }) {
                return Err(format!("{:?}", it.key));
            }
            continue;
        }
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
        NetKey::Solid(_) | NetKey::Ground(_) => 0,
        NetKey::Ent(_) => 1,
        NetKey::Head(_) => 2,
        NetKey::World(_) | NetKey::Aside(_) | NetKey::Cordons => 3,
    });
    // what each thing was: ground numbers are taken back by the brush's whole text, not by a `before` of numbers
    let mut done: Vec<(NetKey, NetState)> = Vec::new();
    let mut touched = Vec::new();
    for it in order {
        let was = (it.key.whole(), doc.net_state(&it.key.whole()));
        match doc.apply_net(&it.key, &it.after) {
            Ok(t) => {
                touched.extend(t);
                done.push(was);
            }
            Err(e) => {
                take_back(doc, done);
                return Err(e);
            }
        }
    }
    Ok(touched)
}

/// Puts things back as [`apply`] found them, newest first.
pub fn take_back(doc: &mut Doc, was: Vec<(NetKey, NetState)>) {
    for (k, st) in was.into_iter().rev() {
        let _ = doc.apply_net(&k, &st);
    }
}

/// The states of the things `items` touch, as [`take_back`] wants them.
pub fn states_of(doc: &Doc, items: &[Item]) -> Vec<(NetKey, NetState)> {
    items.iter().map(|it| (it.key.whole(), doc.net_state(&it.key.whole()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Ent;

    const MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"sky_day01_01\"\n}\nentity\n{\n\t\"id\" \"5\"\n\t\"classname\" \"light\"\n\t\"origin\" \"1 2 3\"\n}\n";

    fn room_opts(map: &Path, dir: &Path) -> Options {
        Options { map: map.to_path_buf(), bind: IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), port: 0, code: "ABCDEF".into(), autosave: Duration::from_secs(60), backups: dir.join("b"), keep_backups: 5, any_port: false, save_every: 0, access: Access::Code, server_name: String::new(), content: Default::default() }
    }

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
        let opts = room_opts(&map, &dir);
        let core = Core::open(map, dir.clone(), opts).unwrap();
        let cur = doc.net_state(&NetKey::Ent(5));
        let mut moved = doc.get(5).unwrap().clone();
        moved.set("origin", "9 9 9");
        let ok = vec![Item { key: NetKey::Ent(5), before: cur.clone(), after: NetState::Ent(Some(moved.clone())) }];
        assert!(core.judge(1, "s", 0, false, &[], &ok).is_ok());
        let stale = vec![Item { key: NetKey::Ent(5), before: NetState::Ent(Some(lamp("0 0 0"))), after: NetState::Ent(Some(moved)) }];
        assert_eq!(core.judge(1, "s", 0, false, &[], &stale).unwrap_err().0, "stale");
        let new_far = vec![Item { key: NetKey::Ent(900), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("0 0 0"))) }];
        assert_eq!(core.judge(1, "s", 0, false, &[[10, 20]], &new_far).unwrap_err().0, "ids");
        let new_mine = vec![Item { key: NetKey::Ent(12), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("0 0 0"))) }];
        assert!(core.judge(1, "s", 0, false, &[[10, 20]], &new_mine).is_ok());
        let bad_solid = vec![Item { key: NetKey::Solid(13), before: NetState::Solid(None, crate::doc::SolidOwner::World), after: NetState::Solid(Some("solid\n{\n\"id\" \"13\"\n".into()), crate::doc::SolidOwner::World) }];
        assert_eq!(core.judge(1, "s", 0, false, &[[10, 20]], &bad_solid).unwrap_err().0, "bad");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ground_numbers_of_two_people_both_go_in_and_survive_a_restart() {
        let solid = "\tsolid\n\t{\n\t\t\"id\" \"7\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t\t\"plane\" \"(0 0 0) (0 64 0) (64 64 0)\"\n\t\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\tdistances\n\t\t\t\t{\n\t\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\t\"row1\" \"0 0 0 0 0\"\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n";
        let map_text = MAP.replace("\t\"skyname\" \"sky_day01_01\"\n}", &format!("\t\"skyname\" \"sky_day01_01\"\n{solid}}}"));
        let dir = std::env::temp_dir().join(format!("rh_ground_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, &map_text).unwrap();
        let mut core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        let text = core.doc.solid(7).unwrap().to_string();
        let stroke = |from: &str, to: &str| {
            let (b, a) = crate::doc::ground::diff(&text, &text.replacen(from, to, 1)).unwrap();
            vec![Item { key: NetKey::Ground(7), before: NetState::Ground(Some(b)), after: NetState::Ground(Some(a)) }]
        };
        // both made over the same text; the second is not stale for the first
        let a = stroke("\"row0\" \"0 0 0 0 0\"", "\"row0\" \"9 0 0 0 0\"");
        let b = stroke("\"row1\" \"0 0 0 0 0\"", "\"row1\" \"0 0 0 0 5\"");
        for (s, items) in [("sa", a.clone()), ("sb", b)] {
            core.judge(1, s, 0, false, &[], &items).unwrap();
            core.commit(None, s, 1, items, s.into(), None).unwrap();
        }
        let now = core.doc.solid(7).unwrap().to_string();
        assert!(now.contains("\"row0\" \"9 0 0 0 0\"") && now.contains("\"row1\" \"0 0 0 0 5\""), "{now}");
        // the same spot again: the last one taken wins
        let a2 = stroke("\"row0\" \"0 0 0 0 0\"", "\"row0\" \"4 0 0 0 0\"");
        core.judge(1, "sb", 0, false, &[], &a2).unwrap();
        core.commit(None, "sb", 2, a2, "sb".into(), None).unwrap();
        assert!(core.doc.solid(7).unwrap().contains("\"row0\" \"4 0 0 0 0\""));
        // the brush moved since: its numbers no longer fit
        let moved = vec![Item {
            key: NetKey::Solid(7),
            before: core.doc.net_state(&NetKey::Solid(7)),
            after: NetState::Solid(Some(core.doc.solid(7).unwrap().replace("(0 0 0) (0 64 0) (64 64 0)", "(8 0 0) (8 64 0) (72 64 0)")), crate::doc::SolidOwner::World),
        }];
        core.judge(1, "sa", 0, false, &[], &moved).unwrap();
        core.commit(None, "sa", 2, moved, "sa".into(), None).unwrap();
        assert_eq!(core.judge(1, "sa", 0, false, &[], &a).unwrap_err().0, "stale");
        // a brush and its ground numbers in one change is no change an editor makes
        let cur = core.doc.solid(7).unwrap().to_string();
        let (cb, ca) = crate::doc::ground::diff(&cur, &cur.replacen("\"row1\" \"0 0 0 0 5\"", "\"row1\" \"1 0 0 0 5\"", 1)).unwrap();
        let fresh = Item { key: NetKey::Ground(7), before: NetState::Ground(Some(cb)), after: NetState::Ground(Some(ca)) };
        assert!(core.judge(1, "sa", 0, false, &[], std::slice::from_ref(&fresh)).is_ok());
        let both = vec![fresh, Item { key: NetKey::Solid(7), before: core.doc.net_state(&NetKey::Solid(7)), after: core.doc.net_state(&NetKey::Solid(7)) }];
        assert_eq!(core.judge(1, "sa", 0, false, &[], &both).unwrap_err().0, "bad");
        // the journal brings all of it back after a restart
        let want = core.doc.solid(7).unwrap().to_string();
        drop(core);
        let core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        assert_eq!(core.doc.solid(7).unwrap(), want);
        // facts for a ground change are its whole brush
        assert_eq!(core.facts_of(&a)[0].key, NetKey::Solid(7));
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ground_map() -> String {
        let solid = "\tsolid\n\t{\n\t\t\"id\" \"7\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t\t\"plane\" \"(0 0 0) (0 64 0) (64 64 0)\"\n\t\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\tdistances\n\t\t\t\t{\n\t\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\t\"row1\" \"0 0 0 0 0\"\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n";
        MAP.replace("\t\"skyname\" \"sky_day01_01\"\n}", &format!("\t\"skyname\" \"sky_day01_01\"\n{solid}}}"))
    }

    fn cells(text: &str, from: &str, to: &str) -> (crate::doc::ground::Cells, crate::doc::ground::Cells) {
        crate::doc::ground::diff(text, &text.replacen(from, to, 1)).unwrap()
    }

    #[test]
    fn the_server_keeps_its_own_before_of_ground_numbers() {
        let dir = std::env::temp_dir().join(format!("rh_gbefore_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, ground_map()).unwrap();
        let mut core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        let text = core.doc.solid(7).unwrap().to_string();
        // a before that names another brush make-up and carries text that would break the map if written back
        let (_, a) = cells(&text, "\"row0\" \"0 0 0 0 0\"", "\"row0\" \"3 0 0 0 0\"");
        let mut lie = a.clone();
        lie.frame = "ffffffffffffffff".into();
        lie.sides[0].rows.get_mut("distances").unwrap()[0].2 = "1\" }".into();
        let items = vec![Item { key: NetKey::Ground(7), before: NetState::Ground(Some(lie)), after: NetState::Ground(Some(a)) }];
        core.judge(1, "sa", 0, false, &[], &items).unwrap();
        let mine = core.own_numbers(&items).unwrap();
        let NetState::Ground(Some(b)) = &mine[0].before else { panic!() };
        assert_eq!(b.frame, crate::doc::ground::frame(&text));
        assert_eq!(b.sides[0].rows["distances"], vec![(0, 0, "0".to_string())]);
        core.commit(None, "sa", 1, mine, "sa".into(), None).unwrap();
        let want = core.doc.solid(7).unwrap().to_string();
        drop(core);
        // the journal reads back whole: nothing set aside as broken, the number is there
        let core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        assert_eq!(core.doc.solid(7).unwrap(), want);
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".broken")));
        // numbers already there are no change
        let (_, same) = cells(&want, "\"row1\" \"0 0 0 0 0\"", "\"row1\" \"0 0 0 0 0\"");
        let again = vec![Item { key: NetKey::Ground(7), before: NetState::Ground(Some(same.clone())), after: NetState::Ground(Some(same)) }];
        assert!(core.own_numbers(&again).unwrap().is_empty());
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_change_takes_ground_back_by_the_brush_text() {
        let mut doc = Doc::from_text("x.vmf".into(), ground_map()).unwrap();
        let before = doc.render();
        let text = doc.solid(7).unwrap().to_string();
        let (mut b, a) = cells(&text, "\"row0\" \"0 0 0 0 0\"", "\"row0\" \"3 0 0 0 0\"");
        b.sides[0].rows.get_mut("distances").unwrap()[0].2 = "1\" }".into();
        let (_, mut nowhere) = cells(&text, "\"row1\" \"0 0 0 0 0\"", "\"row1\" \"0 0 0 0 4\"");
        nowhere.sides[0].rows.get_mut("distances").unwrap()[0].0 = 9;
        let items = vec![
            Item { key: NetKey::Ground(7), before: NetState::Ground(Some(b)), after: NetState::Ground(Some(a)) },
            Item { key: NetKey::Ent(12), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("5 5 5"))) },
            Item { key: NetKey::Solid(7), before: NetState::Solid(None, crate::doc::SolidOwner::World), after: NetState::Solid(Some("\tsolid\n\t{\n\t\t\"id\" \"99\"\n\t}\n".into()), crate::doc::SolidOwner::World) },
        ];
        // the twin item makes apply fail after the ground went in
        assert!(apply(&mut doc, &items).is_err());
        assert_eq!(doc.render(), before);
        let bad = vec![Item { key: NetKey::Ground(7), before: NetState::Ground(None), after: NetState::Ground(Some(nowhere)) }];
        assert!(apply(&mut doc, &bad).is_err());
        assert_eq!(doc.render(), before);
    }

    #[test]
    fn ground_with_broken_numbers_or_twice_the_same_place_is_refused() {
        let doc = Doc::from_text("x.vmf".into(), ground_map()).unwrap();
        let text = doc.solid(7).unwrap().to_string();
        let (_, mut a) = cells(&text, "\"uaxis\" \"[1 0 0 0] 0.25\"", "\"uaxis\" \"[1 0 0 0] 0.5\"");
        let ok = NetState::Ground(Some(a.clone()));
        assert!(valid_state(&NetKey::Ground(7), &ok).is_ok());
        a.sides[0].axes.insert("uaxis".into(), "[nan 0 0 0] 1e400".into());
        assert!(valid_state(&NetKey::Ground(7), &NetState::Ground(Some(a.clone()))).is_err());
        let (_, mut twice) = cells(&text, "\"row0\" \"0 0 0 0 0\"", "\"row0\" \"3 0 0 0 0\"");
        let d = twice.sides[0].rows.get_mut("distances").unwrap();
        d.push(d[0].clone());
        assert!(valid_state(&NetKey::Ground(7), &NetState::Ground(Some(twice.clone()))).is_err());
        twice.sides[0].rows.get_mut("distances").unwrap().clear();
        assert!(valid_state(&NetKey::Ground(7), &NetState::Ground(Some(twice))).is_err());
    }

    #[test]
    fn an_owner_can_take_back_ground() {
        let dir = std::env::temp_dir().join(format!("rh_grevert_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, ground_map()).unwrap();
        let core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        let text = core.doc.solid(7).unwrap().to_string();
        let (b, a) = cells(&text, "\"row0\" \"0 0 0 0 0\"", "\"row0\" \"3 0 0 0 0\"");
        let back = vec![Item { key: NetKey::Ground(7), before: NetState::Ground(Some(a)), after: NetState::Ground(Some(b)) }];
        // the brush's own id is no id taken by something else
        assert!(!core.ids_taken_since(&back));
        drop(core);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_waits_for_quiet_but_not_forever() {
        let s = Duration::from_secs;
        assert!(!save_due(s(60), s(30), None));
        assert!(save_due(s(60), s(61), Some(s(3))));
        assert!(!save_due(s(60), s(61), Some(s(1))));
        // strokes sent every second never leave two quiet seconds
        assert!(save_due(s(60), s(60) + QUIET_WAIT_MAX, Some(s(1))));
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
        let e = Entry { seq: 1, session: "s1".into(), peer: 1, op: 1, user: String::new(), at: 0, reverts: None, items: vec![Item { key: NetKey::Ent(5), before: doc.net_state(&NetKey::Ent(5)), after: NetState::Ent(Some(named)) }] };
        std::fs::write(dir.join("journal.log"), serde_json::to_string(&e).unwrap() + "\n").unwrap();
        let opts = room_opts(&map, &dir);
        let core = Core::open(map, dir.clone(), opts).unwrap();
        assert_eq!(core.seq, 1);
        let mut copy = lamp("0 0 0");
        copy.set("targetname", "vorota");
        let new = vec![Item { key: NetKey::Ent(12), before: NetState::Ent(None), after: NetState::Ent(Some(copy)) }];
        // made before the journal's change reached that editor
        assert_eq!(core.judge(2, "s2", 0, false, &[[10, 20]], &new).unwrap_err().0, "name");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn journal_tail_cut_is_ignored() {
        let dir = std::env::temp_dir().join(format!("rh_journal_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let e = Entry { seq: 1, session: "s".into(), peer: 1, op: 1, user: String::new(), at: 0, reverts: None, items: vec![] };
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

    fn test_conn(core: &mut Core, id: u32, peer: Option<Peer>, session: Option<String>) -> Receiver<Arc<Vec<u8>>> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (tx, rx) = mpsc::channel();
        core.conns.insert(
            id,
            Conn {
                tx,
                queued: Arc::new(AtomicUsize::new(0)),
                stream,
                ip: IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                authed: Arc::new(AtomicBool::new(peer.is_some())),
                limit: Arc::new(Gauge::default()),
                since: Instant::now(),
                seen: Instant::now(),
                peer,
                session,
                looks: (Instant::now(), 0),
                closing: false,
            },
        );
        rx
    }

    fn drain_msgs(rx: &Receiver<Arc<Vec<u8>>>) -> Vec<ToClient> {
        rx.try_iter()
            .filter_map(|b| proto::read_frame::<ToClient>(&mut b.as_slice(), proto::MAX_FRAME_DOWN).ok())
            .filter_map(|f| match f {
                Frame::Msg(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn tile_solid(id: u64, side_id: u64) -> String {
        format!(
            "\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{side_id}\"\n\t\t\t\"plane\" \"(512 0 0) (512 512 0) (1024 512 0)\"\n\t\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t}}\n\t}}\n"
        )
    }

    #[test]
    fn strict_base_blocks_concurrent_overlap_race_enforces_viewer_and_preserves_retry() {
        let dir = std::env::temp_dir().join(format!("rh_strict_base_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, ground_map()).unwrap();
        let mut core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();

        // Two editors join via on_hello and receive Welcome with caps.ground_size == true and distinct leases.
        let rx_a = test_conn(&mut core, 1, None, None);
        let rx_b = test_conn(&mut core, 2, None, None);
        let hello = |name: &str, session: &str| ToServer::Hello {
            proto: proto::PROTO,
            build: proto::build(),
            name: name.into(),
            proof: String::new(),
            session: session.into(),
            resume: None,
            login: None,
        };
        core.on_msg(1, hello("Алиса", "session_aaaa"), Some(Verdict::Code(true)));
        core.on_msg(2, hello("Борис", "session_bbbb"), Some(Verdict::Code(true)));
        let welcome_a = drain_msgs(&rx_a).into_iter().find(|m| matches!(m, ToClient::Welcome { .. })).unwrap();
        let welcome_b = drain_msgs(&rx_b).into_iter().find(|m| matches!(m, ToClient::Welcome { .. })).unwrap();
        let (lease_a, caps_a) = match welcome_a {
            ToClient::Welcome { lease, caps, .. } => (lease, caps),
            _ => unreachable!(),
        };
        let (lease_b, caps_b) = match welcome_b {
            ToClient::Welcome { lease, caps, .. } => (lease, caps),
            _ => unreachable!(),
        };
        assert!(caps_a.ground_size && caps_b.ground_size, "server advertises ground_size capability");

        // Both clients independently plan adding a tile into the same empty cell at seq 0 with distinct leased IDs.
        let id_a = lease_a[0];
        let id_b = lease_b[0];
        assert_ne!(id_a, id_b);
        let item_a = Item {
            key: NetKey::Solid(id_a),
            before: NetState::Solid(None, crate::doc::SolidOwner::World),
            after: NetState::Solid(Some(tile_solid(id_a, id_a + 1)), crate::doc::SolidOwner::World),
        };
        let item_b = Item {
            key: NetKey::Solid(id_b),
            before: NetState::Solid(None, crate::doc::SolidOwner::World),
            after: NetState::Solid(Some(tile_solid(id_b, id_b + 1)), crate::doc::SolidOwner::World),
        };

        // Editor A commits first at base == 0 -> accepted atomically as seq 1.
        core.on_msg(1, ToServer::Op { op: 1, items: vec![item_a.clone()], base: 0, strict_base: true }, None);
        assert_eq!(core.seq, 1);
        assert!(core.doc.solid(id_a).is_some());
        assert!(drain_msgs(&rx_a).iter().any(|m| matches!(m, ToClient::Ack { op: 1, seq: 1 })));
        assert!(drain_msgs(&rx_b).iter().any(|m| matches!(m, ToClient::Applied { seq: 1, .. })));

        // Editor B arrives with base == 0 and distinct leased IDs -> strict_base rejects atomically with zero mutation.
        let snap = core.doc.render();
        core.on_msg(2, ToServer::Op { op: 1, items: vec![item_b.clone()], base: 0, strict_base: true }, None);
        assert_eq!(core.seq, 1);
        assert!(core.doc.solid(id_b).is_none());
        assert_eq!(core.doc.render(), snap);
        let msgs_b = drain_msgs(&rx_b);
        assert!(msgs_b.iter().any(|m| matches!(m, ToClient::Reject { op: 1, why, .. } if why == "stale")), "{msgs_b:?}");

        // Strict op rejects NetKey::Ground cell diffs (must send full NetKey::Solid).
        let cur7 = core.doc.solid(7).unwrap().to_string();
        let (gb, ga) = cells(&cur7, "\"row0\" \"0 0 0 0 0\"", "\"row0\" \"5 0 0 0 0\"");
        let ground_item = Item { key: NetKey::Ground(7), before: NetState::Ground(Some(gb)), after: NetState::Ground(Some(ga)) };
        core.on_msg(2, ToServer::Op { op: 2, items: vec![ground_item], base: 1, strict_base: true }, None);
        let msgs_b2 = drain_msgs(&rx_b);
        assert!(msgs_b2.iter().any(|m| matches!(m, ToClient::Reject { op: 2, why, .. } if why == "bad")), "{msgs_b2:?}");
        assert_eq!(core.seq, 1);

        // Normal op advances seq to 2; duplicate retry of Editor A's strict op 1 still receives idempotent Ack { op: 1, seq: 1 }.
        let mut moved = core.doc.get(5).unwrap().clone();
        moved.set("origin", "9 9 9");
        let normal_item = Item { key: NetKey::Ent(5), before: core.doc.net_state(&NetKey::Ent(5)), after: NetState::Ent(Some(moved)) };
        core.on_msg(2, ToServer::Op { op: 3, items: vec![normal_item], base: 1, strict_base: false }, None);
        assert_eq!(core.seq, 2);
        let _ = drain_msgs(&rx_a);
        core.on_msg(1, ToServer::Op { op: 1, items: vec![item_a], base: 0, strict_base: true }, None);
        let retry_a = drain_msgs(&rx_a);
        assert!(retry_a.iter().any(|m| matches!(m, ToClient::Ack { op: 1, seq: 1 })), "{retry_a:?}");
        assert_eq!(core.seq, 2);

        // Viewer sending a strict_base op at exact current seq is rejected by server role guard with zero mutation.
        let viewer_peer = Peer { id: 99, name: "Зритель".into(), color: [0; 3], user: "v".into(), role: Role::Viewer };
        let rx_v = test_conn(&mut core, 3, Some(viewer_peer), Some("session_view".into()));
        let before_v = core.doc.render();
        core.on_msg(3, ToServer::Op { op: 1, items: vec![item_b], base: 2, strict_base: true }, None);
        let msgs_v = drain_msgs(&rx_v);
        assert!(msgs_v.iter().any(|m| matches!(m, ToClient::Reject { op: 1, why, .. } if why == "role")), "{msgs_v:?}");
        assert_eq!(core.seq, 2);
        assert_eq!(core.doc.render(), before_v);

        // Restart replays journal with only accepted tile A and never rejected tile B.
        drop(core);
        let reopened = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        assert_eq!(reopened.seq, 2);
        assert!(reopened.doc.solid(id_a).is_some());
        assert!(reopened.doc.solid(id_b).is_none());
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_one_editor_lacks_stays_open_for_the_one_who_has_it() {
        let dir = std::env::temp_dir().join(format!("rh_content_two_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let map = dir.join("m.vmf");
        std::fs::write(&map, ground_map()).unwrap();
        let mut core = Core::open(map.clone(), dir.clone(), room_opts(&map, &dir)).unwrap();
        let rx_a = test_conn(&mut core, 1, None, None);
        let rx_b = test_conn(&mut core, 2, None, None);
        let hello = |name: &str, session: &str| ToServer::Hello { proto: proto::PROTO, build: proto::build(), name: name.into(), proof: String::new(), session: session.into(), resume: None, login: None };
        core.on_msg(1, hello("Хозяин", "session_host"), Some(Verdict::Code(true)));
        core.on_msg(2, hello("Гость", "session_gues"), Some(Verdict::Code(true)));
        let lease_b = drain_msgs(&rx_b).into_iter().find_map(|m| match m {
            ToClient::Welcome { lease, .. } => Some(lease),
            _ => None,
        });
        drain_msgs(&rx_a);
        let files: Vec<(String, Vec<u8>)> = (0..70u32).map(|k| (format!("materials/mytex_0bf97d/t{k:02}.vtf"), [b"VTF\0".to_vec(), k.to_le_bytes().to_vec(), vec![1u8; 100]].concat())).collect();
        let offer = |f: &[(String, Vec<u8>)]| f.iter().map(|(p, d)| proto::FileOffer { path: p.clone(), hash: proto::hash_hex(&super::super::store::sha256(d)), bytes: d.len() as u64 }).collect::<Vec<_>>();
        let wanted = |rx: &Receiver<Arc<Vec<u8>>>| {
            drain_msgs(rx)
                .into_iter()
                .find_map(|m| match m {
                    ToClient::Wanted { want, refused } => Some((want, refused)),
                    _ => None,
                })
                .unwrap()
        };
        let refused_lines = |core: &Core| core.store.as_ref().unwrap().list().into_iter().filter(|e| e.refused.is_some()).map(|e| e.path).collect::<Vec<_>>();

        // The host offers all at once (an older editor does): 64 come, the rest wait their turn
        core.on_msg(1, ToServer::Offer { files: offer(&files), missing: vec![] }, None);
        let (want, refused) = wanted(&rx_a);
        assert_eq!(want.len(), 64);
        assert!(refused.len() == 6 && refused.iter().all(|r| r.why == "busy"));
        let late: Vec<String> = files[64..].iter().map(|f| f.0.clone()).collect();

        // The guest only opened the map: lacking the files is no line of the list
        core.on_msg(2, ToServer::Offer { files: vec![], missing: late.clone() }, None);
        wanted(&rx_b);
        assert!(refused_lines(&core).is_empty());

        // once he changed something himself, what he lacks is told
        let id = lease_b.unwrap()[0];
        let item = Item { key: NetKey::Solid(id), before: NetState::Solid(None, crate::doc::SolidOwner::World), after: NetState::Solid(Some(tile_solid(id, id + 1)), crate::doc::SolidOwner::World) };
        core.on_msg(2, ToServer::Op { op: 1, items: vec![item], base: 0, strict_base: false }, None);
        core.on_msg(2, ToServer::Offer { files: vec![], missing: vec![late[0].clone()] }, None);
        wanted(&rx_b);
        assert_eq!(refused_lines(&core), [late[0].clone()]);

        // the host's files come; then the ones that waited, the refused line among them
        for (_, d) in &files[..64] {
            let part = proto::encode_part(&super::super::store::sha256(d), 0, d);
            core.on_part(1, &part[5..]);
        }
        core.on_msg(1, ToServer::Offer { files: offer(&files[64..]), missing: vec![] }, None);
        let (want, refused) = wanted(&rx_a);
        assert!(want.len() == 6 && refused.is_empty(), "{refused:?}");
        for (_, d) in &files[64..] {
            let part = proto::encode_part(&super::super::store::sha256(d), 0, d);
            core.on_part(1, &part[5..]);
        }
        assert!(refused_lines(&core).is_empty());
        let list = core.store.as_ref().unwrap().list();
        assert_eq!(list.iter().filter(|e| !e.coming && e.refused.is_none()).count(), 70);
        // The guest hears each file as it is kept, so his editor fetches it without connecting again
        let heard: HashSet<String> = drain_msgs(&rx_b)
            .into_iter()
            .filter_map(|m| match m {
                ToClient::Contents { entries, .. } => Some(entries),
                _ => None,
            })
            .flatten()
            .filter(|e| !e.coming && e.refused.is_none())
            .map(|e| e.path)
            .collect();
        assert!(files.iter().all(|f| heard.contains(&f.0)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
