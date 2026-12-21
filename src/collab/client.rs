//! The editor's side of shared editing: one connection to the server, the changes of this editor going
//! out as they happen (a few times a second at most), everyone else's coming in, who holds what.
//!
//! The editor keeps working on its own document; the server's word is final. A change of this editor is
//! shown at once and sent; the server applies it or refuses it and says what it has instead. Until it
//! answers, changes of others to the same things are not drawn over it.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::proto::{self, AdminAct, Fact, Frame, Item, JournalEntry, Login, Mode, Peer, People, Role, ToClient, ToServer};
use super::tls;
use crate::doc::{ground, NetKey, NetState};
use crate::editor::{self, Editor, Selection};
use crate::objhist::{self, Key, ObjHist};
use crate::settings::{SavedServer, Settings};

/// Local changes go out at most this often; a drag shows to others at this rate.
const FLUSH_EVERY: Duration = Duration::from_millis(100);
/// While a ground brush is held, its numbers go out in batches this far apart, the rest when it is let go:
/// every batch is a line of the server's journal.
const STROKE_EVERY: Duration = Duration::from_secs(1);
/// How often things whose state here may be stale are asked of the server again.
const FACTS_AGAIN: Duration = Duration::from_secs(2);
/// Asks for one thing after which its state here is left as it is (and logged) until the next map.
const FACTS_TRIES: u8 = 5;
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// A still camera is told again this often: someone who came in later has not heard where it stands.
const LOOK_AGAIN: Duration = Duration::from_secs(3);
/// The drag of held things goes to the others this often.
const MOVE_EVERY: Duration = Duration::from_millis(125);
/// A drag not heard of for this long has ended (its last word was lost).
pub(super) const MOVE_STALE: Duration = Duration::from_millis(1500);
/// Held things of one person drawn with frames and counted for «занято».
const SHOWN: usize = 300;
const PING_EVERY: Duration = Duration::from_secs(5);
/// Nothing from the server for this long: the connection is taken as lost.
const SILENT: Duration = Duration::from_secs(20);
const READ_TIMEOUT: Duration = Duration::from_secs(40);
const RETRY_EVERY: Duration = Duration::from_secs(3);
/// Ask for the next range of ids while this many are left.
const LEASE_LOW: u64 = proto::LEASE / 2;
const NOTE_FOR: Duration = Duration::from_secs(8);
const MAX_ADMIN_CODES: usize = 8;
/// Maximum queued server messages kept while away on a local tab before dropping the link for a fresh snapshot on return.
const AWAY_WAIT_MAX: usize = 4096;
pub(super) const BAD_LOGIN: &str = "Неверное имя или пароль.";
pub(super) const CHANGED_FINGERPRINT: &str = "Отпечаток сервера изменился. Связь остановлена. Сверьте отпечаток с хозяином сервера.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Off,
    Connecting,
    Trust,
    /// Connected, waiting for the server to let us in.
    Hello,
    /// The map came and is opening.
    Loading,
    Live,
    NoMap,
    /// The connection broke; trying again while the person keeps working.
    Lost,
    /// The server or the person ended this session.
    Refused,
}

impl Phase {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::Connecting => "connecting",
            Phase::Trust => "trust",
            Phase::Hello => "hello",
            Phase::Loading => "loading",
            Phase::Live => "live",
            Phase::NoMap => "nomap",
            Phase::Lost => "lost",
            Phase::Refused => "refused",
        }
    }
}

enum In {
    Msg(ToClient),
    Map(Vec<u8>),
    Lost(String),
}

struct Link {
    tx: Sender<Vec<u8>>,
    rx: Mutex<Receiver<In>>,
    stream: TcpStream,
}

enum Connected {
    Ready(Link),
    Trust { fingerprint: String, changed_from: Option<String> },
}

pub struct TrustAsk {
    pub addr: String,
    pub fingerprint: String,
    pub changed_from: Option<String>,
}

/// Earlier than this change, by this account, involving this thing.
pub type JournalFilter = (Option<u64>, Option<String>, Option<u64>);

pub struct JournalView {
    pub entries: Vec<JournalEntry>,
    pub more: bool,
    pub asked: JournalFilter,
    pub at: Instant,
    pub(super) replies: u64,
}

impl Default for JournalView {
    fn default() -> Self {
        Self { entries: Vec::new(), more: false, asked: Default::default(), at: Instant::now(), replies: 0 }
    }
}

impl JournalView {
    fn live(&mut self, seq: u64, at: u64, user: String, items: &[Item]) {
        if self.asked != (None, None, None) || self.entries.first().is_some_and(|e| e.seq >= seq) {
            return;
        }
        let things: Vec<_> = items.iter().take(proto::JOURNAL_THINGS).map(|it| {
            let label = match &it.key {
                NetKey::Ent(id) | NetKey::Head(id) => format!("Вещь {id}"),
                NetKey::Solid(id) => format!("Блок {id}"),
                NetKey::World(key) => format!("Настройка мира {}", sanitize(key, 60)),
                NetKey::Aside(_) => "Группы".into(),
                NetKey::Cordons => "Области сборки".into(),
                NetKey::Ground(id) => format!("Рельеф {id}"),
            };
            proto::ThingRef { key: it.key.clone(), label }
        }).collect();
        let more = (items.len() - things.len()) as u32;
        self.entries.insert(0, JournalEntry { seq, at, user, what: describe(items), things, more, reverts: None });
        if self.entries.len() > proto::JOURNAL_PAGE as usize {
            self.entries.pop();
            self.more = true;
        }
        self.at = Instant::now();
    }
}

pub(super) type AdminReply = (bool, String);

enum AdminRequest {
    Act(Option<Sender<AdminReply>>),
    Password(String),
    People(Instant),
    Upload,
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

pub struct PeerView {
    pub peer: Peer,
    pub look: Option<([f32; 3], [f32; 2])>,
    pub moving: Option<(proto::Moving, Instant)>,
    /// The first of what this person holds, for drawing: the full list can be very long.
    pub shown: Vec<u64>,
    /// When a change of theirs last came in.
    pub edited: Option<Instant>,
}

type HistoryRows = HashMap<Key, Vec<objhist::Entry>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StrictHistory {
    Push(u64),
    Undo(u64),
    Redo(u64),
}

struct Sent {
    op: u64,
    items: Vec<Item>,
    base: u64,
    strict_base: bool,
    strict_history: Option<StrictHistory>,
    history: HistoryRows,
}

#[derive(Resource)]
pub struct Collab {
    pub phase: Phase,
    pub addr: String,
    pub mode: Mode,
    pub server_name: String,
    pub role: Role,
    pub(super) last_role_note: Option<String>,
    pub trust: Option<TrustAsk>,
    pub journal: JournalView,
    pub people: Option<People>,
    pub admin_done: Option<(bool, String)>,
    pub admin_done_count: u64,
    pub uploaded: Option<(bool, String)>,
    pub(super) password_done: Option<(bool, String)>,
    login: Option<Login>,
    fingerprint: Option<String>,
    journal_requests: VecDeque<JournalFilter>,
    // Replies have no request id. Even People and Upload can get AdminDone if the owner's role changed.
    admin_requests: VecDeque<AdminRequest>,
    pub(super) admin_codes: VecDeque<(String, String)>,
    // The password worker can reply after a subsequent action. Hold those frames until its reply.
    after_password: VecDeque<(AdminRequest, Vec<Vec<u8>>)>,
    role_notice: Option<Instant>,
    pub viewer_refused: u64,
    code: String,
    pub name: String,
    /// The shared map's file name on the server.
    pub map_name: String,
    session: String,
    pub me: Option<Peer>,
    pub peers: BTreeMap<u32, PeerView>,
    /// Things others hold: id → who.
    pub holds: HashMap<u64, u32>,
    my_holds: BTreeSet<u64>,
    /// What the last refusal took out of the selection, and the selection it left.
    taken_out: Option<(Vec<u64>, BTreeSet<u64>)>,
    line: String,
    /// Set on Welcome when the server's line matches this editor's and it may edit.
    keep_undo: bool,
    /// Undo and redo lists put aside while a fresh copy of the map opens.
    kept_undo: Option<editor::History>,
    pub seq: u64,
    next_op: u64,
    sent: VecDeque<Sent>,
    history: HistoryRows,
    // Joining as a viewer can leave the previous map and its undo steps open until the download finishes.
    viewer_undo: (usize, u64),
    sent_keys: HashMap<NetKey, u32>,
    // A catch-up starting at seq can omit a peer edit skipped behind an unconfirmed local edit.
    need_facts: BTreeSet<NetKey>,
    facts_asked: Option<Instant>,
    facts_tries: BTreeMap<NetKey, u8>,
    /// Who last changed each thing, for «X changed it after you».
    pub last_by: HashMap<u64, u32>,
    /// Things this editor changed in this session: only files they use are its to name missing.
    pub mine: HashSet<u64>,
    link: Option<Link>,
    connecting: Option<Mutex<Receiver<Result<Connected, String>>>>,
    pub cache: Option<PathBuf>,
    /// The server had no map, so the map in the editor is the person's own file: losing the link or the
    /// reconnect that follows must not make it count as shared. Cleared once a server's map is open.
    pub(super) local_map: bool,
    /// This editor sent the map the server is about to hand out: it may replace the open one without asking.
    upload_sent: bool,
    /// Messages that came while the map was opening.
    waiting: Vec<ToClient>,
    /// Texts beside the map that came with it (the groups file).
    map_asides: BTreeMap<String, String>,
    /// The map from the server being written to the cache file, off the frame.
    writing: Option<Mutex<Receiver<Result<(), String>>>>,
    /// The map is coming as the next frame: its change number.
    map_seq: Option<u64>,
    /// Changes of this editor the server had not confirmed when a fresh map replaced the document: they
    /// are put back on it where nobody changed the same things.
    replay: Vec<Item>,
    lease: Option<[u64; 2]>,
    lease_asked: bool,
    awaiting_edit_lease: bool,
    /// The last change from the server this editor had when it began the changes not sent yet.
    base: Option<u64>,
    /// The document this connection set up (its epoch): ranges and change keeping are on it.
    doc_epoch: Option<u64>,
    pub notes: VecDeque<(Instant, String)>,
    /// Changes the server refused: what and why, for the person to see.
    pub refused: Vec<String>,
    pub saved: Option<(u64, bool, String, String)>,
    pub refusal: Option<String>,
    pub server_build: Option<String>,
    pub caps: proto::Caps,
    heard: Instant,
    pinged: Instant,
    flushed: Instant,
    looked: (Instant, Option<([f32; 3], [f32; 2])>),
    look_sent: Instant,
    /// When the drag was last sent, and whether one is going on there.
    moved: (Instant, bool),
    retry_at: Option<Instant>,
    pub lost_since: Option<Instant>,
    pub accepted: u64,
    pub rejected: u64,
    pub applied_remote: u64,
    /// Online session state held aside while another (local) map tab is open.
    parked: Option<Parked>,
}

/// What belongs to the Online map tab while the user is editing a local tab.
struct Parked {
    path: PathBuf,
    doc_state: crate::doc::NetDocState,
    history: editor::History,
    hide_steps: crate::hidden::HideSteps,
    hidden: HashSet<u64>,
    hidden_brushes: Vec<u64>,
    shared_line: Option<String>,
    need_full_reload: bool,
}

impl Default for Collab {
    fn default() -> Self {
        let now = Instant::now();
        Collab {
            phase: Phase::Off,
            addr: String::new(),
            mode: Mode::Code,
            server_name: String::new(),
            role: Role::Editor,
            last_role_note: None,
            trust: None,
            journal: JournalView::default(),
            people: None,
            admin_done: None,
            admin_done_count: 0,
            uploaded: None,
            password_done: None,
            login: None,
            fingerprint: None,
            journal_requests: VecDeque::new(),
            admin_requests: VecDeque::new(),
            admin_codes: VecDeque::new(),
            after_password: VecDeque::new(),
            role_notice: None,
            viewer_refused: 0,
            code: String::new(),
            name: String::new(),
            map_name: String::new(),
            session: String::new(),
            me: None,
            peers: BTreeMap::new(),
            holds: HashMap::new(),
            my_holds: BTreeSet::new(),
            taken_out: None,
            line: String::new(),
            keep_undo: false,
            kept_undo: None,
            seq: 0,
            next_op: 1,
            sent: VecDeque::new(),
            history: HistoryRows::new(),
            viewer_undo: (0, 0),
            sent_keys: HashMap::new(),
            need_facts: BTreeSet::new(),
            facts_asked: None,
            facts_tries: BTreeMap::new(),
            last_by: HashMap::new(),
            mine: HashSet::new(),
            link: None,
            connecting: None,
            cache: None,
            local_map: false,
            upload_sent: false,
            waiting: Vec::new(),
            writing: None,
            map_asides: BTreeMap::new(),
            map_seq: None,
            replay: Vec::new(),
            lease: None,
            lease_asked: false,
            awaiting_edit_lease: false,
            base: None,
            doc_epoch: None,
            notes: VecDeque::new(),
            refused: Vec::new(),
            saved: None,
            refusal: None,
            server_build: None,
            caps: proto::Caps::default(),
            heard: now,
            pinged: now,
            flushed: now,
            looked: (now, None),
            look_sent: now,
            moved: (now, false),
            retry_at: None,
            lost_since: None,
            accepted: 0,
            rejected: 0,
            applied_remote: 0,
            parked: None,
        }
    }
}

impl Collab {
    pub fn away(&self) -> bool {
        self.parked.is_some()
    }

    /// The same for this server in every editor connected to it, and nothing secret: the certificate of a server
    /// with accounts, else the map's line the server hands everyone on entry (a new one when the map is replaced),
    /// else names. Not the address (each editor may reach the server by another) and not the room code.
    pub fn server_key(&self) -> String {
        match &self.fingerprint {
            Some(f) if !f.is_empty() => f.chars().filter(char::is_ascii_hexdigit).collect::<String>().to_ascii_lowercase(),
            _ if !self.line.trim().is_empty() => self.line.clone(),
            _ if !self.server_name.trim().is_empty() => self.server_name.clone(),
            _ => self.map_name.clone(),
        }
    }

    pub fn viewer(&self) -> bool {
        self.parked.is_none() && self.role == Role::Viewer && !matches!(self.phase, Phase::Off | Phase::Refused | Phase::NoMap)
    }

    pub fn online_role_viewer(&self) -> bool {
        self.role == Role::Viewer && !matches!(self.phase, Phase::Off | Phase::Refused | Phase::NoMap)
    }

    pub fn parked_unsent(&self) -> usize {
        self.parked.as_ref().and_then(|p| p.doc_state.net.as_ref()).map_or(0, |m| m.len())
    }

    pub(crate) fn refuse_viewer(&mut self) -> bool {
        self.viewer_refused += 1;
        if self.role_notice.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            return false;
        }
        self.role_notice = Some(Instant::now());
        true
    }

    fn author(&self) -> &str {
        if self.mode == Mode::Accounts {
            if let Some(account) = self.me.as_ref().map(|p| p.user.as_str()).filter(|s| !s.is_empty()) {
                return account;
            }
        }
        &self.name
    }

    fn resend(&self) {
        if self.role.can_edit() {
            for s in &self.sent {
                if s.strict_base && !self.caps.ground_size {
                    continue;
                }
                self.send(&ToServer::Op { op: s.op, items: s.items.clone(), base: s.base, strict_base: s.strict_base });
            }
        }
    }

    fn ask_facts(&self, keys: impl Iterator<Item = NetKey>) {
        let keys: Vec<_> = keys.map(|k| k.whole()).collect();
        for batch in keys.chunks(proto::MAX_ITEMS) {
            self.send(&ToServer::Facts { keys: batch.to_vec() });
        }
    }

    fn ask_people(&mut self) -> Result<(), &'static str> {
        self.send_admin(AdminRequest::People(Instant::now()), vec![proto::encode_json(&ToServer::People)])
    }

    pub(super) fn journal_pending(&self) -> bool {
        !self.journal_requests.is_empty()
    }

    fn pending_admin(&self) -> impl DoubleEndedIterator<Item = &AdminRequest> {
        self.admin_requests.iter().chain(self.after_password.iter().map(|(req, _)| req))
    }

    pub(super) fn people_pending(&self) -> Option<Instant> {
        self.pending_admin().rev().find_map(|r| match r { AdminRequest::People(t) => Some(*t), _ => None })
    }

    fn send_admin(&mut self, req: AdminRequest, frames: Vec<Vec<u8>>) -> Result<(), &'static str> {
        self.after_password.push_back((req, frames));
        self.flush_admin()
    }

    fn flush_admin(&mut self) -> Result<(), &'static str> {
        let link = self.link.as_ref().ok_or("Связь с сервером оборвалась")?;
        if matches!(self.admin_requests.back(), Some(AdminRequest::Password(_))) { return Ok(()); }
        while let Some((req, frames)) = self.after_password.pop_front() {
            let password = matches!(req, AdminRequest::Password(_));
            for frame in frames {
                link.tx.send(frame).map_err(|_| "Связь с сервером оборвалась")?;
            }
            self.admin_requests.push_back(req);
            if password { break; }
        }
        Ok(())
    }

    fn open_link(&mut self) {
        let (tx, rx) = mpsc::channel();
        let (addr, mode, fingerprint) = (self.addr.clone(), self.mode, self.fingerprint.clone());
        std::thread::Builder::new().name("together-connect".into()).spawn(move || {
            let _ = tx.send(connect(&addr, mode, fingerprint.as_deref()));
            crate::idle::wake();
        }).ok();
        self.connecting = Some(Mutex::new(rx));
    }

    fn refuse(&mut self, text: String) {
        self.link = None;
        self.connecting = None;
        self.retry_at = None;
        self.phase = Phase::Refused;
        self.caps = proto::Caps::default();
        self.login = None;
        self.admin_requests.clear();
        self.after_password.clear();
        self.note(text.clone());
        self.refusal = Some(text);
    }

    fn retry(&mut self, text: String, delay: Duration) {
        self.link = None;
        self.connecting = None;
        self.phase = Phase::Lost;
        self.caps = proto::Caps::default();
        self.lost_since.get_or_insert_with(Instant::now);
        self.retry_at = Some(Instant::now() + delay);
        self.peers.clear();
        self.holds.clear();
        self.my_holds.clear();
        self.taken_out = None;
        self.journal_requests.clear();
        self.admin_requests.clear();
        self.after_password.clear();
        self.map_seq = None;
        self.note(text);
    }

    fn saved_server(&self) -> Option<SavedServer> {
        Some(SavedServer {
            addr: self.addr.clone(), fingerprint: self.fingerprint.clone()?, user: self.name.clone(),
            server_name: self.server_name.clone(), last: crate::app::time::unix(std::time::SystemTime::now()),
        })
    }

    fn send(&self, m: &ToServer) {
        if let Some(l) = &self.link {
            let _ = l.tx.send(proto::encode_json(m));
        }
    }

    /// The way to the server for `content.rs`: frames go out after everything queued before them.
    pub(super) fn outbox(&self) -> Option<Sender<Vec<u8>>> {
        self.link.as_ref().map(|l| l.tx.clone())
    }

    /// Which server this is, the same across reconnects and restarts: a standing server's certificate, or
    /// the history line of a room's map.
    pub(super) fn content_key(&self) -> Option<String> {
        match self.mode {
            Mode::Accounts => self.fingerprint.as_ref().map(|f| f.chars().filter(char::is_ascii_hexdigit).take(16).collect::<String>().to_ascii_lowercase()).filter(|k| k.len() == 16),
            Mode::Code => Some(self.line.chars().filter(char::is_ascii_alphanumeric).take(16).collect::<String>()).filter(|l| !l.is_empty()).map(|l| format!("room-{l}")),
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        let s = sanitize(&s.into(), 300);
        crate::wlog!("Онлайн: {s}");
        self.notes.push_back((Instant::now(), s));
        while self.notes.len() > 6 {
            self.notes.pop_front();
        }
    }

    pub fn name_of(&self, peer: u32) -> String {
        if self.me.as_ref().is_some_and(|m| m.id == peer) {
            return "вы".into();
        }
        self.peers.get(&peer).map(|p| p.peer.name.clone()).unwrap_or_else(|| "другой человек".into())
    }

    fn untrack(&mut self, items: &[Item]) {
        for it in items {
            if let Some(n) = self.sent_keys.get_mut(&it.key) {
                *n -= 1;
                if *n == 0 {
                    self.sent_keys.remove(&it.key);
                }
            }
        }
    }

    pub fn unsent(&self) -> usize {
        self.sent.len()
    }
}

/// The open that puts the map from the server in the editor: the one map change allowed while shared.
pub fn is_shared_copy(world: &World, a: &crate::actions::Action) -> bool {
    match a {
        crate::actions::Action::App(crate::app::AppReq::OpenShared { path }) => world.get_resource::<Collab>()
            .is_some_and(|c| c.phase == Phase::Loading && c.writing.is_none() && c.cache.as_ref() == Some(path)),
        _ => false,
    }
}

/// Whether this editor works on a shared map now (on the Online tab, not parked away on a local tab).
pub fn active(world: &World) -> bool {
    world.get_resource::<Collab>().is_some_and(|c| c.parked.is_none() && !matches!(c.phase, Phase::Off | Phase::Refused | Phase::NoMap) && !c.local_map)
}

/// Whether an Online session exists in this window (either active now or parked on its tab while away).
pub fn has_session(world: &World) -> bool {
    world.get_resource::<Collab>().is_some_and(|c| c.parked.is_some() || (!matches!(c.phase, Phase::Off | Phase::Refused) && !c.local_map))
}

/// Whether an Online session is currently parked while a local map tab is open.
pub fn away(world: &World) -> bool {
    world.get_resource::<Collab>().is_some_and(Collab::away)
}

/// Whether the editor currently holds this session's active shared cache document (not parked, not loading over another map).
fn on_current_shared_doc(world: &World) -> bool {
    let (Some(c), Some(ed)) = (world.get_resource::<Collab>(), world.get_resource::<Editor>()) else { return false };
    active(world) && c.cache.as_ref().is_some_and(|p| crate::app::recent::same_path(&ed.doc.path, p))
}

/// Whether `next` is the freshly downloaded server map currently opening via `OpenShared` (initial join or full reload).
pub(crate) fn is_loading_shared(world: &World, next: &Path) -> bool {
    world.get_resource::<Collab>().is_some_and(|c| {
        c.parked.is_none()
            && c.phase == Phase::Loading
            && c.writing.is_none()
            && c.cache.as_ref().is_some_and(|p| crate::app::recent::same_path(p, next))
    })
}

/// Whether `path` lies inside the shared-editing cache folder (`data/together`).
pub(crate) fn is_server_cache_path(path: &Path) -> bool {
    path.starts_with(crate::app::data::dir().join("together"))
}

/// Whether the active Online tab is in a safe steady state to be parked when switching to a local tab.
pub fn can_park_away(world: &World) -> bool {
    let Some(c) = world.get_resource::<Collab>() else { return false };
    let stopping = world.get_resource::<super::room::Room>().is_some_and(|r| r.stopping());
    on_current_shared_doc(world)
        && !stopping
        && matches!(c.phase, Phase::Live | Phase::Lost)
        && c.writing.is_none()
        && c.map_seq.is_none()
}

/// Whether `path` is the tab belonging to the current Online session (active or parked).
pub fn is_online_tab(world: &World, path: &Path) -> bool {
    let Some(c) = world.get_resource::<Collab>() else { return false };
    if let Some(p) = &c.parked {
        return crate::app::recent::same_path(&p.path, path);
    }
    !matches!(c.phase, Phase::Off | Phase::Refused | Phase::NoMap)
        && !c.local_map
        && c.cache.as_ref().is_some_and(|p| crate::app::recent::same_path(p, path))
}

/// Whether `path` is the parked Online tab that should resume on arrival.
pub fn is_parked_path(world: &World, path: &Path) -> bool {
    world.get_resource::<Collab>().and_then(|c| c.parked.as_ref()).is_some_and(|p| crate::app::recent::same_path(&p.path, path))
}

/// Path of the Online session's tab, if one is open (active or parked).
pub fn online_path(world: &World) -> Option<PathBuf> {
    let c = world.get_resource::<Collab>()?;
    if let Some(p) = &c.parked {
        return Some(p.path.clone());
    }
    if active(world) {
        return c.cache.clone();
    }
    None
}

/// Link snapshot exposed to UI code (like the tab strip) that runs without `&World`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabLink {
    pub path: PathBuf,
    pub phase: Phase,
    pub away: bool,
    pub viewer: bool,
}

static TAB_LINK: Mutex<Option<TabLink>> = Mutex::new(None);

pub fn tab_link() -> Option<TabLink> {
    TAB_LINK.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn sync_tab_link(world: &World) {
    let next = world.get_resource::<Collab>().and_then(|c| {
        if let Some(p) = &c.parked {
            return Some(TabLink { path: p.path.clone(), phase: c.phase, away: true, viewer: c.online_role_viewer() });
        }
        if !matches!(c.phase, Phase::Off | Phase::Refused | Phase::NoMap) && !c.local_map {
            return c.cache.clone().map(|path| TabLink { path, phase: c.phase, away: false, viewer: c.online_role_viewer() });
        }
        None
    });
    *TAB_LINK.lock().unwrap_or_else(|e| e.into_inner()) = next;
}

/// The map open in the editor is this editor's copy of a server's map, not a file of the person's own.
fn on_server_copy(world: &World) -> bool {
    let (Some(c), Some(ed)) = (world.get_resource::<Collab>(), world.get_resource::<Editor>()) else { return false };
    c.cache.as_ref().is_some_and(|p| crate::app::recent::same_path(&ed.doc.path, p))
        || ed.doc.path.starts_with(crate::app::data::dir().join("together"))
}

static SHARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn viewer(world: &World) -> bool {
    world.get_resource::<Collab>().is_some_and(Collab::viewer)
}

pub const VIEWER_TEXT: &str = "Вы зритель: менять карту нельзя. Попросите хозяина сделать вас редактором.";

pub fn viewer_refusal(world: &mut World) {
    let show = world.resource_mut::<Collab>().refuse_viewer();
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        u.refresh_card();
        if show {
            crate::ui::modebar::say_ui(&mut u, VIEWER_TEXT.into(), None);
        }
    }
}

pub(crate) fn allow_edit(world: &mut World) -> Result<(), String> {
    // every change of the map passes here, also a background job started before access ended
    if !crate::license::ok() {
        return Err("нет доступа: ключ не проверен".into());
    }
    if viewer(world) {
        viewer_refusal(world);
        return Err(VIEWER_TEXT.into());
    }
    Ok(())
}

pub(crate) fn waiting_for_ids(world: &World) -> bool {
    active(world) && world.resource::<Collab>().awaiting_edit_lease
}

pub(crate) const WAIT_IDS: &str = "Подождите немного: сервер выдаёт номера для новых объектов.";

/// [`active`] for code that has no world at hand.
pub fn shared() -> bool {
    SHARED.load(std::sync::atomic::Ordering::Relaxed)
}

/// What the server does not carry: new ground made at once (megabytes in one change) and decals. Either, made here,
/// would leave the others with a different map, so both are refused. Own textures travel as the map's shared content,
/// like models. Sculpting and painting existing ground travel as the numbers a stroke changed (`NetKey::Ground`).
pub fn unshared_cmd(c: crate::cmds::Cmd) -> Option<&'static str> {
    use crate::cmds::Cmd;
    if !shared() {
        return None;
    }
    match c {
        Cmd::TerrainNew => Some("Новый рельеф"),
        Cmd::TerrainImage => Some("Рельеф из картинки"),
        Cmd::GroundAdd => Some("Добавить землю"),
        Cmd::ToolDecal => Some("Наклейка"),
        _ => None,
    }
}

pub fn viewer_cmd(world: &World, c: crate::cmds::Cmd) -> bool {
    use crate::cmds::Cmd::*;
    viewer(world) && match c {
        Undo | Redo => !crate::hidden::hide_step(world, c == Redo),
        ToolMove | ToolRotate | ToolPlace | ToolLight | ToolThing | ToolScatter | ToolFoliage | ToolErase | ToolFaces | FaceSync | ToolTerrain |
        ToolBuild | ToolBlock | ToolVertex | ToolClip | ToolBevel | ToolHole | ToolCutout | ToolShapeCut | ToolModelCut | ToolCut | ToolLadder | ToolDecal |
        Hollow | MergeBrushes | SubtractBrush | JoinBrushes | ReachBrush | EdgeStrip | Cover | Taper | ToWorld | TieEntity | Ground | Align | MirrorX | MirrorY | MirrorZ |
        GroundMaterial | GroundScale | GroundDelete | GroundLay | GroundAdd |
        AlignXMin | AlignXMid | AlignXMax | AlignYMin | AlignYMid | AlignYMax | AlignZMin | SpreadX | SpreadY | Duplicate |
        Paste | PastePlace | Cut | Delete | Group | Ungroup | RandomYaw | RandomScale | Natural | Replace | WaterCreate | WaterPoints | FlatPoints |
        FencePoints | RoadPoints | TerrainNew | WallPaint | TerrainImage | Cordon | FileImport | Save => true,
        ToolSelect | ToolMeasure | ToolFigure | GroundSelect | Build | Focus | Hide | ShowAll | Isolate | Copy | SameModel | InRadius |
        Where | WhereNext | WherePrev | Deselect | Props | Minimap | Night | TerrainView | Sky | SkyPick | WorldPanel | LitGame |
        GroupThings | GroupBuild | GroupGround | GroupLight | GroupGame | Legend | Settings | Help | Keys | Palette | Stats |
        Heavy | Limits | OptHidden | OptOverlap | OptDetail | OptPortal | OptFade | Problems | History | Checkpoint | Bookmark | Search |
        Tour | ViewTop | ViewFront | ViewSide | GridSmaller | GridBigger | Snap | GroundGrid | WorkGrid | BlockSizes | Markers | Daylight |
        ViewLayout | CatalogBig | FileOpen | FileSaveAs | FileClose | FileVersion | FileBackups | FileExport | Project | About | TabNext | TabPrev => false,
    }
}

pub fn viewer_action(world: &World, a: &crate::actions::Action) -> bool {
    use crate::actions::Action::*;
    use crate::app::{AppReq, DialogKind};
    use crate::mech::MechReq;
    if !viewer(world) {
        return false;
    }
    match a {
        Undo | Redo => !crate::hidden::hide_step(world, matches!(a, Redo)),
        UndoBatch { .. } => true,
        BatchBegin { .. } | BatchEnd => false,
        Run { name } => name.as_deref().and_then(crate::cmds::by_id).is_some_and(|d| viewer_cmd(world, d.cmd)),
        Move { .. } | Rotate { .. } | Scale { .. } | Set { .. } | Slot { .. } | Transform { .. } | Ground { .. } | Duplicate { .. } |
        CopyTo { .. } | Row { .. } | Delete { .. } | Place { .. } | Scatter { .. } | Erase { .. } | Foliage { .. } |
        Randomize { .. } | Arrange { .. } | Align { .. } | Group { .. } | Paste { .. } | Natural { .. } | Stamp { .. } | ImportVmf(_) | Cut => true,
        Save { path } => path.is_none(),
        Repeat { info, .. } => !info,
        Restore { apply } => *apply,
        Problems { fix, .. } => fix.is_some(),
        History { goto } => goto.is_some(),
        Variant { restore, .. } => restore.is_some(),
        Populate { op, .. } => op == "apply",
        Tool { name, .. } => !matches!(name.as_str(), "select" | "measure" | "figure"),
        Brush(r) => !matches!(r.op.as_str(), "info" | "text" | "corners" | "select" | "clear" | "grow" | "shrink" | "take_along" |
            "select_named" | "split_mode" | "split" | "cutter_swap" | "join_swap" | "strip_mat" | "ask_cancel" | "hide" | "show" | "show_all" | "model_hole"),
        // choosing ground and the windows' own switches stay here; a new material, removing, laying, sizing or adding
        // ground and the crossing between tiers change the map
        GroundSel(r) => {
            matches!(r.op.as_str(), "material" | "scale" | "delete" | "lay" | "size" | "link" | "add_own")
                || (r.op == "add" && !r.dry)
                || (matches!(r.op.as_str(), "ask_delete" | "lay_open" | "add_open" | "add_mouse") && r.on != Some(false))
        }
        Water(r) => !matches!(r.op.as_str(), "info" | "select") && !(r.op == "draw" && r.on == Some(false)),
        Shape(r) => !matches!(r.op.as_str(), "info" | "look" | "probe" | "cancel" | "draw_mat" | "pop"),
        Objhist(r) => r.op == "restore",
        World(r) => !matches!(r.op.as_str(), "info" | "overview" | "skies" | "zones" | "holes" | "listen" | "zone_pick"),
        Disp(r) => !matches!(r.op.as_str(), "" | "info" | "palette" | "power" | "auto" | "shapes" | "path" | "seams") && !(r.op == "draw" && r.on == Some(false)),
        Face(r) => !matches!(r.op.as_str(), "info" | "select" | "clear" | "count" | "eyedrop" | "replace_from"),
        Tone(r) => r.op != "info",
        House(r) => match r.op.as_str() {
            "info" | "settings" | "stale" | "select" | "rebuild_preview" | "screen" | "ray_at" | "gap" | "ground_z" | "cancel" => false,
            "wall" | "arch" | "room" | "slab" | "move_wall" | "opening" | "move_opening" | "remove_opening" | "roof" | "stair" |
            "fence" | "hole" | "remove_hole" | "move_hole" | "ladder_hatch" | "roof_hole" | "move_roof_hole" | "remove_roof_hole" |
            "drop_roof_holes" | "tower" | "ramp" | "gate" | "remove_gate" | "copy_house" | "house" | "edit" => !r.dry,
            _ => true,
        },
        Opt(r) => matches!(r.op.as_str(), "disp_apply" | "hidden_apply" | "hidden_restore" | "detail_apply" | "fade_apply" | "fade_clear" | "portal_apply"),
        Cordon(r) => !matches!(r.op.as_str(), "info" | "show" | "choose") && !(r.op == "edit" && r.on == Some(false)),
        Bounds(r) => r.lo.is_some() || r.hi.is_some() || r.top.is_some(),
        Heightmap(r) => r.op == "create",
        Io(r) => !matches!(r, crate::outputs::IoReq::Get { .. } | crate::outputs::IoReq::List),
        Mech(r) => !matches!(r, MechReq::Ropes | MechReq::SideMats { .. } | MechReq::LadderPlan { .. } | MechReq::SetView { .. } |
            MechReq::Sets | MechReq::Links { .. } | MechReq::Owner { .. } | MechReq::Broken | MechReq::Preview { .. } | MechReq::Counts { .. } | MechReq::Select { .. }),
        Game(r) => {
            use crate::gameobj::GameReq as G;
            match r {
                G::Zone { .. } | G::Mirror { .. } | G::MirrorSize { .. } | G::Screen { .. } | G::ScreenCamera { .. } | G::CameraHere { .. } |
                G::CameraFov { .. } | G::ScreenSize { .. } | G::ScreenMaterial { .. } | G::ScreenOneCamera { .. } |
                // it takes up the placing tool, as a tool change does
                G::ScreenAskCamera { .. } => true,
                G::Mirrors | G::Screens | G::CameraLook { .. } | G::ScreenSelect { .. } | G::Fgd { .. } => false,
            }
        }
        Prefab(r) => matches!(r, crate::prefab::PrefabReq::Place { .. }),
        ToModel(r) => matches!(r, crate::tomodel::ToModelReq::Make { .. } | crate::tomodel::ToModelReq::Back { .. }),
        Cover(r) => matches!(r, crate::cover::CoverReq::Make { .. }),
        Taper(r) => matches!(r, crate::taper::TaperReq::Make { .. }),
        Drop(r) => matches!(r, crate::drop::DropReq::Start { .. } | crate::drop::DropReq::Scatter { .. }),
        Decal(r) => !matches!(r.op.as_str(), "info" | "materials"),
        Collab(r) => edits_shared_map(r),
        PlaceModel(_) | PlaceModels(_) | MakeShape(_) | CutOpening(_) | Bevel(_) | SetUv(_) | MoveGroup(_) | CopyGroup(_) | Name(_) | Ungroup(_) | ApplyMany(_) => true,
        GroupInfo(_) => false,
        MakeBlock(_) | EditMesh(_) | PaintFaces(_) | GroundEdit(_) | OptimizeFix(_) | PlaceImported(_) | ReplaceWithModel(_) => true,
        GetSelection(_) | GetRegion(_) | FindSpace(_) | CheckCollisions(_) | ValidateMap(_) | OptimizeReport(_) | ExportRegion(_) | ImportModel(_) | ModelInfo(_) => false,
        FindGaps(_) | FindStretched(_) | WalkMap(_) | WalkPath(_) | FindFloating(_) | Nearby(_) | DescribeArea(_) | RegionGrid(_) | SceneUsage(_) => false,
        App(r) => matches!(r, AppReq::Dialog { kind: DialogKind::Import } | AppReq::DialogResult { kind: DialogKind::Import, path: Some(_), .. }),
        Backups(r) => matches!(r, crate::app::history::BackupsReq::Restore { .. }),
        Assets(r) => {
            use crate::content::AssetsReq as A;
            match r {
                // own textures: made, changed, painted or taken out of the map's folder
                A::Import { .. } | A::Card { .. } | A::Create { .. } | A::EditOwn { .. } | A::CopyStock { .. } | A::PastePicture { .. } |
                // «Окна» makes its pictures in «Мои текстуры» on first use; the workshop switch is a key of the map
                A::PickPicture | A::Pick | A::PickResult { .. } | A::Remove { .. } | A::ArchiveMine { .. } | A::DeleteMine { .. } | A::Windows { .. } | A::PackWorkshop { .. } => true,
                A::State | A::Shared | A::Packs | A::PacksWindow { .. } | A::PackAdd { .. } | A::PackPick { .. } | A::PackOn { .. } |
                A::PackRename { .. } | A::PackRemove { .. } | A::PackExport { .. } | A::PackReveal { .. } | A::ShareMap { .. } |
                A::ShareResult { .. } | A::Receive { .. } | A::PackRoot { .. } | A::Cancel { .. } | A::Reveal { .. } => false,
            }
        }
        Status | Perf { .. } | Camera { .. } | Shot { .. } | WindowShot { .. } | RenderView(_) | Pick(_) |
        InspectObject(_) | LookAt(_) | FlyTo(_) | RenderArea(_) | TopView(_) | Walkthrough(_) | TraceRay(_) | Open { .. } | List { .. } |
        Select { .. } | Raycast { .. } | Hide { .. } | Show { .. } | Focus { .. } | Layers { .. } |
        SelectLike { .. } | Copy { .. } | Measure { .. } | Figure { .. } | Minimap { .. } | Goto { .. } | Env { .. } |
        CrashTest { .. } | View { .. } | Catalog { .. } | Favorite { .. } | Thumbs { .. } | Settings { .. } | Tags { .. } |
        Sound { .. } | Where { .. } | Stats { .. } | Limits { .. } | Bookmark { .. } | Kit { .. } | Isolate | Ui(_) |
        Compile(_) | Input { .. } | SaveAs(_) | Recent(_) | Project(_) | SaveVersion(_) | ExportVmf(_) | Explain { .. } |
        NewMap(_) | BuildSettings { .. } | Visgroups(_) | Foreign { .. } | Leak(_) | Ready(_) | Cubemaps(_) | SendPack(_) | Tabs(_) | Quit => false,
    }
}

/// The same for actions that come from a card, a drop, the clipboard or the control port.
pub fn unshared_action(a: &crate::actions::Action) -> Option<&'static str> {
    use crate::actions::Action;
    if !shared() {
        return None;
    }
    match a {
        Action::Decal(r) if !matches!(r.op.as_str(), "info" | "materials") => Some("Наклейка"),
        // taking a window puts it in the hand of «Наклейка»
        Action::Assets(crate::content::AssetsReq::Windows { take: true }) => Some("Наклейка"),
        // a path, a ramp or a stamp laid over existing ground goes as a stroke does; new ground and ground made
        // from blocks do not travel
        Action::Disp(r) if matches!(r.op.as_str(), "new" | "replace") || (r.op == "draw" && r.on != Some(false)) => Some("Новый рельеф"),
        Action::Disp(r) if matches!(r.op.as_str(), "make" | "remove" | "sew") => Some("Рельеф из блоков"),
        Action::GroundSel(r) if r.op == "lay" => Some("Положить землю"),
        Action::GroundSel(r) if r.op == "add" && !r.dry => Some("Добавить землю"),
        // the blend is a file in this map's resources folder: the others' maps would show it missing
        Action::GroundSel(r) if r.op == "material" && r.own_blend() => Some("Песок и снег"),
        Action::Heightmap(r) if r.op == "create" => Some("Рельеф из картинки"),
        _ => None,
    }
}

pub fn not_shared_text(what: &str) -> String {
    format!("В режиме «Онлайн» действие «{what}» пока недоступно. Другие участники не увидели бы ваши изменения")
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CollabReq {
    /// Connect to a server and work on its map: `addr` is host:port, `code` the room code.
    Join {
        addr: String,
        code: String,
        #[serde(default)]
        name: Option<String>,
    },
    Server {
        addr: String,
        user: String,
        password: String,
        #[serde(default)]
        invite: Option<String>,
    },
    Trust { yes: bool },
    Journal { before: Option<u64>, user: Option<String>, thing: Option<u64>, limit: Option<u32> },
    People,
    Admin { act: AdminAct },
    Password { old: String, new: String },
    Upload { path: PathBuf },
    UploadOpen,
    Leave,
    Status,
    /// Ask the server to save now.
    Save,
    /// The fingerprint of the document as this editor has it, to compare with the server's.
    Digest,
    /// Write this editor's copy of the map to a file of its own; the shared map is not touched.
    SaveCopy { path: PathBuf },
    /// Break the connection as a lost network would (the editor then tries to get back).
    Drop,
    /// For checks of how the others are drawn: a pretend person standing at `pos` (map units), looking `ang`
    /// (pitch, yaw); `busy` makes it look as if a change of theirs just came in.
    Puppet {
        peer: u32,
        #[serde(default)]
        name: String,
        #[serde(default)]
        user: String,
        #[serde(default)]
        color: [u8; 3],
        #[serde(default)]
        pos: [f32; 3],
        #[serde(default)]
        ang: [f32; 2],
        #[serde(default)]
        busy: bool,
        #[serde(default)]
        remove: bool,
    },
}

// Actions can be printed for diagnostics. Login fields and invitation codes stay out of that output.
impl std::fmt::Debug for CollabReq {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let op = match self {
            Self::Join { .. } => "Join",
            Self::Server { .. } => "Server",
            Self::Trust { .. } => "Trust",
            Self::Journal { .. } => "Journal",
            Self::People => "People",
            Self::Admin { .. } => "Admin",
            Self::Password { .. } => "Password",
            Self::Upload { .. } => "Upload",
            Self::UploadOpen => "UploadOpen",
            Self::Leave => "Leave",
            Self::Status => "Status",
            Self::Save => "Save",
            Self::Digest => "Digest",
            Self::SaveCopy { .. } => "SaveCopy",
            Self::Drop => "Drop",
            Self::Puppet { .. } => "Puppet",
        };
        f.write_str(op)
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Collab>().add_systems(Update, pump.after(crate::actions::run_actions)).add_systems(PostUpdate, draw_others);
    super::heads::add(app);
}

/// `host:port`, or a host alone for the usual port.
pub fn parse_addr(addr: &str) -> Result<std::net::SocketAddr, String> {
    let a = addr.trim();
    if a.is_empty() {
        return Err("Не указан адрес".into());
    }
    let with_port = if a.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) && !a.starts_with('[') && a.matches(':').count() == 1 {
        a.to_string()
    } else if a.starts_with('[') && a.contains("]:") {
        a.to_string()
    } else {
        format!("{a}:{}", proto::DEFAULT_PORT)
    };
    with_port.to_socket_addrs().map_err(|_| format!("Адрес «{a}» не найден"))?.next().ok_or_else(|| format!("Адрес «{a}» не найден"))
}

fn server_net_error(addr: &str, kind: ErrorKind) -> String {
    match kind {
        ErrorKind::ConnectionRefused => format!("По адресу {addr} никто не ждёт: сервер не запущен или указан другой порт"),
        ErrorKind::TimedOut | ErrorKind::WouldBlock => format!("{addr} не отвечает: проверьте адрес и что сервер запущен"),
        _ => format!("Не удалось подключиться к {addr}: проверьте адрес и сеть"),
    }
}

fn tls_net_error(addr: &str, detail: &str) -> String {
    // TLS keeps the OS error as text. Its numeric suffix also works with a localized OS message.
    let code = detail.strip_suffix(')').and_then(|s| s.rsplit_once("(os error ")).and_then(|(_, n)| n.parse().ok());
    let kind = if let Some(code) = code {
        std::io::Error::from_raw_os_error(code).kind()
    } else if detail.contains("timed out") || detail.contains("вовремя") {
        ErrorKind::TimedOut
    } else if detail.contains("refused") {
        ErrorKind::ConnectionRefused
    } else {
        ErrorKind::Other
    };
    server_net_error(addr, kind)
}

fn connect(addr: &str, mode: Mode, known: Option<&str>) -> Result<Connected, String> {
    if mode == Mode::Accounts {
        let addrs = addr.to_socket_addrs().map_err(|_| format!("Адрес «{addr}» не найден"))?;
        let mut error = format!("Адрес «{addr}» не найден");
        for sa in addrs {
            match TcpStream::connect_timeout(&sa, Duration::from_secs(6)) {
                Ok(socket) => {
                    let _ = socket.set_nodelay(true);
                    return match tls::connect(socket, known, READ_TIMEOUT) {
                        Ok(s) if known.is_none() => Ok(Connected::Trust { fingerprint: s.fingerprint, changed_from: None }),
                        Ok(s) => link(s.reader, s.writer, s.raw),
                        Err(tls::ConnectError::Changed { was, now }) => Ok(Connected::Trust { fingerprint: now, changed_from: Some(was) }),
                        Err(tls::ConnectError::NotTls(_)) => Err(format!("{addr} ответил, но это не сервер Rusty Hammer с именами и паролями: проверьте адрес и порт. Для комнаты с кодом выберите «Онлайн» → «Войти в комнату друга…».")),
                        Err(tls::ConnectError::Net(e)) => Err(tls_net_error(addr, &e)),
                    };
                }
                Err(e) => error = server_net_error(addr, e.kind()),
            }
        }
        return Err(error);
    }
    let sa = parse_addr(addr)?;
    let stream = TcpStream::connect_timeout(&sa, Duration::from_secs(6)).map_err(|e| match e.kind() {
        std::io::ErrorKind::ConnectionRefused => format!("По адресу {sa} никто не ждёт: комната там не открыта или указан другой порт"),
        std::io::ErrorKind::TimedOut => format!("{sa} не отвечает: проверьте адрес, сеть (Hamachi, ZeroTier) и что брандмауэр у хозяина пропускает Rusty Hammer"),
        _ => format!("Не подключиться к {sa}: {e}"),
    })?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let read_half = stream.try_clone().map_err(|e| e.to_string())?;
    let write_half = stream.try_clone().map_err(|e| e.to_string())?;
    link(read_half, write_half, stream)
}

fn link(reader: impl Read + Send + 'static, mut writer: impl Write + Send + 'static, stream: TcpStream) -> Result<Connected, String> {
    let (in_tx, in_rx) = mpsc::channel();
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    let raw = stream.try_clone().map_err(|e| e.to_string())?;
    let link = Link { tx: out_tx, rx: Mutex::new(in_rx), stream };
    std::thread::Builder::new()
        .name("together-in".into())
        .spawn(move || {
            let mut r = std::io::BufReader::with_capacity(256 << 10, reader);
            loop {
                match proto::read_frame::<ToClient>(&mut r, proto::MAX_FRAME_DOWN) {
                    Ok(Frame::Msg(m)) => {
                        if in_tx.send(In::Msg(m)).is_err() {
                            return;
                        }
                    }
                    Ok(Frame::Map(b)) => {
                        if in_tx.send(In::Map(b)).is_err() {
                            return;
                        }
                    }
                    Ok(Frame::Part(b)) => super::content::part_in(b),
                    Err(e) => {
                        let _ = in_tx.send(In::Lost(e.to_string()));
                        crate::idle::wake();
                        return;
                    }
                }
                crate::idle::wake();
            }
        })
        .map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name("together-out".into())
        .spawn(move || {
            while let Ok(buf) = out_rx.recv() {
                // The TLS writer copies each write into its queue. A map can be hundreds of MB.
                for chunk in buf.chunks(256 << 10) {
                    if writer.write_all(chunk).is_err() {
                        let _ = raw.shutdown(std::net::Shutdown::Both);
                        return;
                    }
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Connected::Ready(link))
}

fn edits_shared_map(req: &CollabReq) -> bool {
    matches!(req, CollabReq::Save | CollabReq::Upload { .. } | CollabReq::UploadOpen | CollabReq::Admin { act: AdminAct::Revert { .. } })
}

/// Control-port and UI requests.
pub fn request(world: &mut World, req: CollabReq) -> Result<Value, String> {
    // the room dialogs call here directly, past the action queue
    if !crate::license::ok() && !matches!(req, CollabReq::Leave | CollabReq::Status) {
        return Err("нет доступа: ключ не проверен".into());
    }
    if viewer(world) {
        rollback_viewer(world);
        if edits_shared_map(&req) {
            viewer_refusal(world);
            return Err(VIEWER_TEXT.into());
        }
    }
    match req {
        CollabReq::Join { addr, code, name } => {
            let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(default_name);
            join(world, Collab { addr, code, name, ..Default::default() })
        }
        CollabReq::Server { addr, user, password, invite } => {
            let addr = server_addr(&addr)?;
            let user = user.trim().to_string();
            if !(proto::MIN_USER..=proto::MAX_USER).contains(&user.chars().count()) {
                return Err(name_length());
            }
            if !user.chars().all(|c| c.is_alphanumeric() || " -_.".contains(c)) {
                return Err("В имени допустимы буквы, цифры, пробел, точка, дефис и подчёркивание".into());
            }
            validate_password(&password)?;
            let invite = invite.map(|i| proto::norm_code(&i));
            if invite.as_deref() == Some("") {
                return Err("Введите код приглашения".into());
            }
            let fingerprint = world.resource::<Settings>().servers.iter().find(|s| s.addr == addr && !s.fingerprint.is_empty()).map(|s| s.fingerprint.clone());
            let reply = join(world, Collab { addr: addr.clone(), name: user.clone(), login: Some(Login { user: user.clone(), password, invite }), mode: Mode::Accounts, fingerprint, ..Default::default() })?;
            let mut settings = world.resource_mut::<Settings>();
            settings.server_addr = addr;
            settings.server_user = user;
            Ok(reply)
        }
        CollabReq::Trust { yes } => {
            let mut c = world.resource_mut::<Collab>();
            let ask = c.trust.take().ok_or("Сервер сейчас не ждёт подтверждения")?;
            if yes {
                c.fingerprint = Some(ask.fingerprint);
                c.phase = Phase::Connecting;
                let saved = c.saved_server().unwrap();
                world.resource_mut::<Settings>().remember_server(saved);
                world.resource_mut::<Collab>().open_link();
            } else {
                c.refuse("Подключение отменено: сервер не подтверждён".into());
            }
            Ok(json!({"trusted": yes}))
        }
        CollabReq::Journal { before, user, thing, limit } => {
            let mut c = server_session(world, false)?;
            c.journal_requests.push_back((before, user.clone(), thing));
            c.send(&ToServer::Journal { before, user, thing, limit: limit.map(|n| n.min(proto::JOURNAL_PAGE)) });
            Ok(json!({"requested": true}))
        }
        CollabReq::People => {
            server_session(world, true)?.ask_people()?;
            Ok(json!({"requested": true}))
        }
        CollabReq::Admin { act } => {
            admin_action(world, act, None)?;
            Ok(json!({"requested": true}))
        }
        CollabReq::Password { old, new } => {
            let mut c = server_session(world, false)?;
            validate_password(&old).map_err(|err| format!("Проверьте старый пароль. {err}."))?;
            validate_password(&new)?;
            c.password_done = None;
            let frame = proto::encode_json(&ToServer::Password { old, new: new.clone() });
            c.send_admin(AdminRequest::Password(new), vec![frame])?;
            Ok(json!({"requested": true}))
        }
        CollabReq::Upload { path } => {
            server_session(world, true)?;
            if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vmf")) {
                return Err("Выберите файл карты .vmf".into());
            }
            let file = std::fs::File::open(&path).map_err(|_| "Не удалось открыть файл карты")?;
            let size = file.metadata().map_err(|_| "Не удалось узнать размер карты")?.len();
            upload_size(size)?;
            let mut body = Vec::with_capacity(size as usize);
            file.take(proto::MAX_FRAME_UP as u64).read_to_end(&mut body).map_err(|_| "Не удалось прочитать файл карты")?;
            let r = upload(world, &path, body)?;
            super::content::note_upload(world, &path);
            Ok(r)
        }
        CollabReq::UploadOpen => {
            server_session(world, true)?;
            let name = open_map_name(world).ok_or("Сначала откройте карту")?;
            let (doc, bytes) = {
                let ed = world.resource::<Editor>();
                (ed.doc.path.clone(), ed.doc.render().into_bytes())
            };
            let r = upload(world, std::path::Path::new(&name), bytes)?;
            super::content::note_upload(world, &doc);
            Ok(r)
        }
        CollabReq::Leave => {
            let was = std::mem::take(&mut *world.resource_mut::<Collab>());
            was.send(&ToServer::Bye);
            SHARED.store(false, std::sync::atomic::Ordering::Relaxed);
            sync_tab_link(world);
            if let Some(parked) = was.parked {
                crate::tabs::drop_tab(&parked.path);
            } else {
                crate::objhist::set_author(None);
                world.remove_resource::<crate::objhist::SharedLine>();
                if let Some(mut ed) = world.get_resource_mut::<Editor>() {
                    ed.doc.track_net(false);
                }
            }
            Ok(json!({"left": was.phase != Phase::Off, "unsent": was.sent.len()}))
        }
        CollabReq::Status => Ok(status(world)),
        CollabReq::Save => request_save(world),
        CollabReq::Digest => {
            let ed = world.get_resource::<Editor>().ok_or("карта не открыта")?;
            let text = ed.doc.render();
            Ok(json!({"digest": ed.doc.digest(), "render_sha": super::sha::hex(text.as_bytes()), "bytes": text.len(), "pending": ed.doc.net_touched_any()}))
        }
        CollabReq::SaveCopy { path } => {
            if let Some(src) = world.resource::<Collab>().parked.as_ref().map(|p| p.path.clone()) {
                let bytes = std::fs::read(&src).map_err(|e| format!("не прочитать снимок онлайн-карты: {e}"))?;
                super::server::write_durable(&path, &bytes)?;
                return Ok(json!({"file": path.display().to_string(), "bytes": bytes.len()}));
            }
            let ed = world.get_resource::<Editor>().ok_or("карта не открыта")?;
            let text = ed.doc.render();
            super::server::write_durable(&path, text.as_bytes())?;
            Ok(json!({"file": path.display().to_string(), "bytes": text.len()}))
        }
        CollabReq::Drop => {
            if away(world) {
                away_lost(world, "связь разорвана");
            } else {
                lost(world, "связь разорвана");
            }
            sync_tab_link(world);
            Ok(json!({"dropped": true}))
        }
        CollabReq::Puppet { peer: id, name, user, color, pos, ang, busy, remove } => {
            let mut c = world.resource_mut::<Collab>();
            if remove {
                c.peers.remove(&id);
                return Ok(json!({"removed": id}));
            }
            let peer = Peer { id, name, color, user, role: Role::Editor };
            let edited = busy.then(Instant::now).or_else(|| c.peers.get(&id).and_then(|p| p.edited));
            c.peers.insert(id, PeerView { peer, look: Some((pos, ang)), moving: None, shown: Vec::new(), edited });
            Ok(json!({"puppet": id}))
        }
    }
}

fn join(world: &mut World, mut next: Collab) -> Result<Value, String> {
    if next.addr.trim().is_empty() {
        return Err("Не указан адрес".into());
    }
    // edits on a server's copy left after a refusal belong to that server's map, not to a file of the person's
    if crate::app::has_map(world) && world.resource::<Editor>().needs_save() && !active(world) && !on_server_copy(world) {
        return Err("На карте есть несохранённые правки: сохраните её, прежде чем подключаться к общей".into());
    }
    if !matches!(world.resource::<Collab>().phase, Phase::Off | Phase::Refused) {
        return Err("Уже подключено: сначала «Отключиться»".into());
    }
    if let Some(old_parked) = world.resource_mut::<Collab>().parked.take() {
        crate::tabs::drop_tab(&old_parked.path);
    }
    next.phase = Phase::Connecting;
    next.session = proto::random_hex(12);
    next.open_link();
    next.note(format!("подключаюсь к {}", next.addr));
    let reply = json!({"connecting": next.addr});
    *world.resource_mut::<Collab>() = next;
    sync_tab_link(world);
    Ok(reply)
}

fn server_addr(addr: &str) -> Result<String, String> {
    let addr = addr.trim();
    if addr.is_empty() {
        return Err("Не указан адрес".into());
    }
    if let Ok(sa) = addr.parse::<std::net::SocketAddr>() {
        return Ok(sa.to_string());
    }
    let ip = addr.strip_prefix('[').and_then(|s| s.strip_suffix(']')).unwrap_or(addr);
    if let Ok(ip) = ip.parse::<std::net::IpAddr>() {
        return Ok(std::net::SocketAddr::new(ip, proto::DEFAULT_PORT).to_string());
    }
    let (host, port) = match addr.rsplit_once(':') {
        Some((host, p)) => (host, p.parse::<u16>().map_err(|_| "Проверьте номер порта")?),
        None => (addr, proto::DEFAULT_PORT),
    };
    if host.is_empty() || !host.chars().all(|c| c.is_alphanumeric() || "-._".contains(c)) {
        return Err("Проверьте адрес сервера".into());
    }
    Ok(format!("{}:{port}", host.to_ascii_lowercase()))
}

fn name_length() -> String {
    format!("Имя должно содержать от {} до {} знаков", proto::MIN_USER, proto::MAX_USER)
}

fn validate_password(password: &str) -> Result<(), String> {
    if !(proto::MIN_PASSWORD..=proto::MAX_PASSWORD).contains(&password.chars().count()) {
        return Err(format!("Пароль должен содержать от {} до {} знаков", proto::MIN_PASSWORD, proto::MAX_PASSWORD));
    }
    Ok(())
}

fn server_session(world: &mut World, owner: bool) -> Result<Mut<'_, Collab>, String> {
    let c = world.resource_mut::<Collab>();
    if c.mode != Mode::Accounts || !matches!(c.phase, Phase::Live | Phase::NoMap) || c.link.is_none() {
        return Err("Сначала подключитесь к серверу".into());
    }
    if owner && c.role != Role::Owner {
        return Err("Это может сделать только хозяин сервера".into());
    }
    Ok(c)
}

pub(super) fn admin_action(world: &mut World, act: AdminAct, reply: Option<Sender<AdminReply>>) -> Result<(), String> {
    let mut c = server_session(world, true)?;
    c.send_admin(AdminRequest::Act(reply), vec![proto::encode_json(&ToServer::Admin { act })])?;
    Ok(())
}

fn upload_size(size: u64) -> Result<(), String> {
    if size >= u64::from(proto::MAX_FRAME_UP) {
        return Err(format!("Карта слишком велика: файл должен быть меньше {} МБ", proto::MAX_FRAME_UP >> 20));
    }
    Ok(())
}

pub(super) fn open_map_name(world: &World) -> Option<String> {
    if !crate::app::has_map(world) { return None; }
    let path = &world.resource::<Editor>().doc.path;
    let c = world.resource::<Collab>();
    // A downloaded map has a random cache filename. Its name on the server belongs on the upload.
    if c.cache.as_ref() == Some(path) {
        if let Some(name) = c.map_name.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()) {
            return Some(if name.to_ascii_lowercase().ends_with(".vmf") { name.into() } else { format!("{name}.vmf") });
        }
    }
    Some(path.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

fn upload(world: &mut World, path: &std::path::Path, bytes: Vec<u8>) -> Result<Value, String> {
    let len = bytes.len() as u64;
    upload_size(len)?;
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("карта");
    let name = format!("{}.vmf", sanitize(name, 76));
    let mut c = server_session(world, true)?;
    c.send_admin(AdminRequest::Upload, vec![proto::encode_json(&ToServer::Upload { name, bytes: len }), proto::encode(proto::KIND_MAP, &bytes)])?;
    c.uploaded = None;
    c.upload_sent = true;
    Ok(json!({"requested": true, "bytes": len}))
}

fn sanitize(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(limit)
        .collect()
}

/// The full fingerprint for comparison and its first four groups for a saved-server row.
pub fn fingerprint_words(fingerprint: &str) -> (String, String) {
    let words = tls::grouped(fingerprint);
    let short = words.split_whitespace().take(4).collect::<Vec<_>>().join(" ");
    (words, short)
}

pub fn request_save(world: &mut World) -> Result<Value, String> {
    allow_edit(world)?;
    let c = world.resource::<Collab>();
    if c.phase != Phase::Live {
        return Err("Нет связи с сервером: сохранить сейчас нельзя. Изменения не пропадут — они уйдут на сервер, когда связь вернётся".into());
    }
    c.send(&ToServer::Save);
    Ok(json!({"requested": true}))
}

fn default_name() -> String {
    std::env::var("USERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Гость".into())
}

pub fn status(world: &World) -> Value {
    let c = world.resource::<Collab>();
    let ed = world.get_resource::<Editor>();
    let mut held: BTreeMap<String, Vec<u64>> = BTreeMap::new();
    for (id, p) in &c.holds {
        held.entry(c.name_of(*p)).or_default().push(*id);
    }
    for v in held.values_mut() {
        v.sort_unstable();
    }
    let settings = world.get_resource::<Settings>();
    let trust = c.trust.as_ref().map(|t| {
        let (words, short) = fingerprint_words(&t.fingerprint);
        json!({"addr": t.addr, "fingerprint": t.fingerprint, "words": words, "short": short,
            "changed_from": t.changed_from.as_ref().map(|s| fingerprint_words(s).0)})
    });
    let servers = settings.into_iter().flat_map(|s| &s.servers).map(|s| {
        json!({"addr": s.addr, "user": s.user, "server_name": s.server_name, "short": fingerprint_words(&s.fingerprint).1})
    }).collect::<Vec<_>>();
    let entries: Vec<_> = c.journal.entries.iter().map(|e| {
        let things: Vec<_> = e.things.iter().map(|t| json!({"label": t.label, "id": t.key.held_id()})).collect();
        json!({"seq": e.seq, "at": e.at, "user": e.user, "what": e.what, "things": things, "more": e.more, "reverts": e.reverts})
    }).collect();
    let parked_lease = c.parked.as_ref().and_then(|p| {
        let a = p.doc_state.lease.map(|(n, e)| e.saturating_sub(n))?;
        Some(a + p.doc_state.lease_next.map(|(n, e)| e.saturating_sub(n)).unwrap_or(0))
    });
    let mut result = json!({
        "phase": c.phase.code(),
        "away": c.away(),
        "waiting_away": if c.away() { c.waiting.len() } else { 0 },
        "online_role_viewer": c.online_role_viewer(),
        "addr": c.addr,
        "me": c.me,
        "peers": c.peers.values().map(|p| json!({"id": p.peer.id, "name": p.peer.name, "color": p.peer.color, "user": p.peer.user, "role": p.peer.role, "look": p.look.map(|l| json!({"pos": l.0, "ang": l.1})),
            "edited_ago": p.edited.map(|t| t.elapsed().as_secs_f32()), "head": super::heads::status(world, &p.peer)})).collect::<Vec<_>>(),
        "heads": super::heads::summary(world),
        "held_by_others": held,
        "my_holds": c.my_holds.iter().collect::<Vec<_>>(),
        "seq": c.seq,
        "unconfirmed": c.sent.len(),
        "unsent_things": if c.away() { c.parked_unsent() } else { ed.map(|e| e.doc.net_touched_any()).unwrap_or(0) },
        "lease": if c.away() { parked_lease } else { ed.and_then(|e| e.doc.lease_left()) },
        "accepted": c.accepted,
        "rejected": c.rejected,
        "applied_remote": c.applied_remote,
        "refused": c.refused,
        "notes": c.notes.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>(),
        "saved": c.saved.as_ref().map(|s| json!({"seq": s.0, "ok": s.1, "file": s.2, "text": s.3})),
        "refusal": c.refusal,
        "server_build": c.server_build,
        "caps": c.caps,
        "map_name": c.map_name,
        "moving": c.peers.values().filter_map(|p| p.moving.as_ref().filter(|(_, t)| t.elapsed() < MOVE_STALE).map(|(m, _)| json!({"peer": p.peer.id, "t": m.t, "angle": m.angle}))).collect::<Vec<_>>(),
        "room": world.get_resource::<super::room::Room>().map(|r| r.json()),
        "cache": c.cache.as_ref().map(|p| p.display().to_string()),
        "map": ed.map(|e| e.doc.path.display().to_string()),
    });
    let server = json!({
        "mode": c.mode, "server_name": c.server_name, "role": c.role, "viewer": viewer(world), "viewer_refused": c.viewer_refused,
        "trust": trust, "servers": servers,
        "journal": {"entries": entries, "more": c.journal.more, "asked": c.journal.asked},
        "people": c.people,
        "admin_done": c.admin_done.as_ref().map(|(ok, text)| json!({"ok": ok, "text": text})),
        "admin_done_count": c.admin_done_count,
        "uploaded": c.uploaded.as_ref().map(|(ok, text)| json!({"ok": ok, "text": text})),
    });
    if let Value::Object(fields) = server {
        result.as_object_mut().unwrap().extend(fields);
    }
    super::srvwin::add_status(world, &mut result);
    result
}

/// Why an undo or redo step cannot go back now: someone else changed one of its things since, or holds
/// it. Only in shared editing; alone every step can.
pub fn undo_refusal(world: &World, g: &editor::Group, redo: bool) -> Option<String> {
    if !active(world) {
        return None;
    }
    if g.strict_ground_size {
        return strict_undo_refusal(world, g, redo);
    }
    let c = world.resource::<Collab>();
    let ed = world.resource::<Editor>();
    let what = if redo { "вернуть" } else { "отменить" };
    let blame = |id: u64| -> String {
        if let Some(p) = c.holds.get(&id) {
            return format!("Нельзя {what} «{}»: это сейчас держит {}", g.label, c.name_of(*p));
        }
        match c.last_by.get(&id) {
            Some(p) => format!("Нельзя {what} «{}»: {} уже изменил(а) это после вас", g.label, c.name_of(*p)),
            None => format!("Нельзя {what} «{}»: это уже изменили после вас", g.label),
        }
    };
    let mut want_ent: HashMap<u64, &Option<crate::doc::Ent>> = HashMap::new();
    let seq: Box<dyn Iterator<Item = &editor::Change>> = if redo { Box::new(g.changes.iter().rev()) } else { Box::new(g.changes.iter()) };
    for ch in seq {
        // undo needs the state after the step's last change of a thing; redo the state before its first
        want_ent.insert(ch.id, if redo { &ch.before } else { &ch.after });
    }
    for (id, want) in want_ent {
        if c.holds.contains_key(&id) || ed.doc.get(id) != want.as_ref() {
            return Some(blame(id));
        }
    }
    for s in &g.solids {
        let want = if redo { &s.before } else { &s.after };
        // a ground stroke goes back whoever holds the ground and whatever others did to it since, as long as the
        // brush is of the same make-up: only its own numbers are put back
        if let (Some(b), Some(a)) = (s.before.as_deref(), s.after.as_deref()) {
            if ground::diff(b, a).is_some_and(|(_, ca)| !ca.is_empty()) {
                let now = ed.doc.solid(s.id);
                if now == want.as_deref() || now.is_some_and(|n| ground_step(n, Some(b), Some(a), redo).is_some()) {
                    continue;
                }
                return Some(blame(s.id));
            }
        }
        if c.holds.contains_key(&s.id) || ed.doc.solid(s.id) != want.as_deref() {
            return Some(blame(s.id));
        }
    }
    for (id, before, after) in &g.heads {
        let want = if redo { before } else { after };
        if c.holds.contains_key(id) || ed.doc.head(*id).as_ref() != Some(want) {
            return Some(blame(*id));
        }
    }
    for (k, before, after) in &g.world {
        let want = if redo { before } else { after };
        if ed.doc.world_key(k) != *want {
            return Some(format!("Нельзя {what} «{}»: настройку мира уже изменили после вас", g.label));
        }
    }
    if let Some(id) = crate::assist_edit::name_conflict(&ed.doc, &g.group_names, redo, |id| c.holds.contains_key(&id)) {
        return Some(blame(id));
    }
    if !g.groups.is_empty() || !g.removed_groups.is_empty() {
        let fallback;
        let groups = match world.get_resource::<crate::tools::Groups>() {
            Some(gr) => gr,
            None => {
                fallback = crate::tools::Groups::from_aside(ed.doc.aside(super::server::GROUPS), &ed.doc);
                &fallback
            }
        };
        for (grp, creating) in g.groups.iter().map(|v| (v, redo)).chain(g.removed_groups.iter().map(|v| (v, !redo))) {
            for &id in grp {
                if c.holds.contains_key(&id) {
                    return Some(blame(id));
                }
            }
            let ok = if creating { !groups.has_any_member(grp) } else { groups.has_exact(grp) };
            if !ok {
                return Some(format!("Нельзя {what} «{}»: группу уже изменили после вас", g.label));
            }
        }
    }
    None
}

pub(crate) fn current_seq(world: &World) -> u64 {
    world.get_resource::<Collab>().map_or(0, |c| c.seq)
}

pub(crate) fn shared_line(world: &World) -> String {
    world.get_resource::<Collab>().map(|c| c.line.clone()).unwrap_or_default()
}

/// Preflight check for «Размер земли» and strict undo/redo in Online mode.
/// Returns `Ok(None)` for local maps, `Ok(Some(base_seq))` when Online is live, synced, capable,
/// and idle with zero pending/unsent work, or `Err(reason)` explaining why it is refused.
pub(crate) fn ground_size_preflight(world: &World) -> Result<Option<u64>, String> {
    if !active(world) {
        return Ok(None);
    }
    if viewer(world) {
        return Err(VIEWER_TEXT.into());
    }
    let c = world.resource::<Collab>();
    if c.phase != Phase::Live || c.link.is_none() {
        return Err("«Размер земли» в режиме «Онлайн» требует живой связи с сервером — дождитесь переподключения".into());
    }
    if !c.caps.ground_size {
        return Err("Этот сервер не поддерживает «Размер земли» в режиме «Онлайн» (нужен обновлённый сервер). Обычное редактирование работает как прежде.".into());
    }
    let Some(ed) = world.get_resource::<Editor>() else {
        return Err("карта ещё не открыта".into());
    };
    if !on_current_shared_doc(world) || c.doc_epoch != Some(ed.doc.epoch) {
        return Err("Дождитесь полной загрузки общей карты с сервера".into());
    }
    if world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some()) {
        return Err("Сначала завершите мазок кистью рельефа".into());
    }
    if !c.sent.is_empty() || ed.doc.net_touched_any() > 0 || !c.need_facts.is_empty() || !c.replay.is_empty() {
        return Err("Подождите секунду: завершается синхронизация предыдущих правок с сервером".into());
    }
    Ok(Some(c.seq))
}

/// Verifies lease capacity (`lease + lease_next`) for `need` new ids before planning or mutating.
/// Requests a fresh lease from the server when possible and returns a short retry message.
pub(crate) fn ensure_lease_for(world: &mut World, need: u64) -> Result<(), String> {
    if !active(world) || need == 0 {
        return Ok(());
    }
    let (cap, has_next) = {
        let ed = world.resource::<Editor>();
        (ed.doc.lease_capacity(), ed.doc.has_lease_next())
    };
    if cap >= need {
        return Ok(());
    }
    if !has_next {
        let mut c = world.resource_mut::<Collab>();
        if !c.lease_asked {
            c.lease_asked = true;
            c.send(&ToServer::Lease);
        }
        return Err(format!("Недостаточно свободных номеров для новых кусков земли (нужно {need}, доступно {cap}): запросили запас у сервера — повторите через секунду"));
    }
    Err(format!("Для этого шага «Размер земли» нужно {need} номеров, а в выданном запасе только {cap}. Увеличивайте землю меньшими шагами."))
}

/// Returns a refusal sentence if any solid/entity in `ids` is currently held by another peer.
pub(crate) fn peer_holds_any(world: &World, ids: impl IntoIterator<Item = u64>) -> Option<String> {
    if !active(world) {
        return None;
    }
    let c = world.resource::<Collab>();
    for id in ids {
        if let Some(p) = c.holds.get(&id) {
            return Some(format!("Нельзя изменить размер земли: один из затрагиваемых блоков сейчас держит {}", c.name_of(*p)));
        }
    }
    None
}

/// The name of another editor that holds any of `ids` now: a change to them would be refused.
pub(crate) fn peer_holding(world: &World, ids: impl IntoIterator<Item = u64>) -> Option<String> {
    if !active(world) {
        return None;
    }
    let c = world.resource::<Collab>();
    ids.into_iter().find_map(|id| c.holds.get(&id).map(|p| c.name_of(*p)))
}

/// Validates item count, state syntax/numbers, and serialized frame size against server limits.
pub(crate) fn validate_strict_items(items: &[Item], base: u64) -> Result<(), String> {
    if items.is_empty() {
        return Err("Нет изменений для отправки на сервер".into());
    }
    if items.len() > proto::MAX_ITEMS {
        return Err(format!("Слишком большое изменение ({} элементов, предел {}): меняйте размер земли меньшими шагами", items.len(), proto::MAX_ITEMS));
    }
    for it in items {
        if let Err(e) = super::server::valid_state(&it.key, &it.after) {
            return Err(format!("Изменение не прошло проверку: {e}"));
        }
    }
    let probe = ToServer::Op { op: u64::MAX, items: items.to_vec(), base, strict_base: true };
    let len = proto::json_frame_len(&probe).ok_or_else(|| "Не удалось подготовить изменение для отправки".to_string())?;
    if len > proto::MAX_FRAME_UP as usize {
        return Err(format!(
            "Изменение слишком велико для одного пакета ({} МБ при пределе {} МБ): меняйте размер земли меньшими шагами",
            (len >> 20).max(1),
            proto::MAX_FRAME_UP >> 20
        ));
    }
    Ok(())
}

/// Immediately flushes a strict ground-size transaction as a single atomic `Op` with `strict_base: true`
/// and full `NetKey::Solid` payloads (never downgraded to `NetKey::Ground` cell diffs).
pub(crate) fn flush_strict(world: &mut World, base: u64, strict_history: Option<StrictHistory>) {
    if !active(world) || viewer(world) {
        return;
    }
    if world.get_resource::<Editor>().is_some_and(|e| e.doc.net_touched_any() != 0) {
        observe_history(world);
    }
    let Some(mut ed) = world.get_resource_mut::<Editor>() else { return };
    let low = ed.doc.lease_left().is_some_and(|n| n < LEASE_LOW) && !ed.doc.has_lease_next();
    let changes = ed.doc.take_net();
    let mut c = world.resource_mut::<Collab>();
    let history = std::mem::take(&mut c.history);
    c.flushed = Instant::now();
    c.base = None;
    if (low || c.awaiting_edit_lease) && !c.lease_asked {
        c.lease_asked = true;
        c.send(&ToServer::Lease);
    }
    if changes.is_empty() || !c.caps.ground_size {
        return;
    }
    let items: Vec<Item> = changes.into_iter().map(|(key, before, after)| Item { key, before, after }).collect();
    let op = c.next_op;
    c.next_op += 1;
    for it in &items {
        *c.sent_keys.entry(it.key.clone()).or_default() += 1;
        if let Some(id) = it.key.held_id() {
            c.mine.insert(id);
        }
    }
    c.send(&ToServer::Op { op, items: items.clone(), base, strict_base: true });
    c.sent.push_back(Sent { op, items, base, strict_base: true, strict_history, history });
}

/// The undo steps of the change the server refused: the map is back to the server's state, so undoing them would
/// send the old state over someone else's.
fn forget_refused(h: &mut editor::History, op: u64) {
    let ids = |g: &editor::Group| -> HashSet<u64> { g.changes.iter().map(|c| c.id).chain(g.solids.iter().map(|s| s.id)).chain(g.heads.iter().map(|x| x.0)).collect() };
    let mut k = h.undo.len();
    while k > 0 {
        k -= 1;
        let g = &h.undo[k];
        if g.net_op != Some(op) || g.strict_id.is_some() || !g.world.is_empty() || g.cordons.is_some() {
            continue;
        }
        // a later step of the same things was made over this one: taking it away would break that one's undo
        let own = ids(g);
        if h.undo[k + 1..].iter().any(|later| !ids(later).is_disjoint(&own)) {
            continue;
        }
        h.undo.remove(k);
    }
}

fn unwind_strict_history_on(h: &mut editor::History, sh: StrictHistory) {
    match sh {
        StrictHistory::Push(id) => {
            h.undo.retain(|g| g.strict_id != Some(id));
            h.redo.retain(|g| g.strict_id != Some(id));
        }
        StrictHistory::Undo(id) => {
            if let Some(pos) = h.redo.iter().rposition(|g| g.strict_id == Some(id)) {
                let g = h.redo.remove(pos);
                h.undo.push(g);
            }
        }
        StrictHistory::Redo(id) => {
            if let Some(pos) = h.undo.iter().rposition(|g| g.strict_id == Some(id)) {
                let g = h.undo.remove(pos);
                h.redo.push(g);
            }
        }
    }
}

fn strict_undo_refusal(world: &World, g: &editor::Group, redo: bool) -> Option<String> {
    let what = if redo { "вернуть" } else { "отменить" };
    let base_seq = match ground_size_preflight(world) {
        Ok(Some(seq)) => seq,
        Ok(None) => return None,
        Err(why) => return Some(why),
    };
    let c = world.resource::<Collab>();
    let ed = world.resource::<Editor>();
    let blame = |id: u64| -> String {
        if let Some(p) = c.holds.get(&id) {
            return format!("Нельзя {what} «{}»: это сейчас держит {}", g.label, c.name_of(*p));
        }
        match c.last_by.get(&id) {
            Some(p) => format!("Нельзя {what} «{}»: {} уже изменил(а) это после вас", g.label, c.name_of(*p)),
            None => format!("Нельзя {what} «{}»: это уже изменили после вас", g.label),
        }
    };
    // Exact state and hold check for every touched solid/entity (never use ground_step partial merge).
    for s in &g.solids {
        let want = if redo { &s.before } else { &s.after };
        if c.holds.contains_key(&s.id) || ed.doc.solid(s.id) != want.as_deref() {
            return Some(blame(s.id));
        }
    }
    for ch in &g.changes {
        let want = if redo { &ch.before } else { &ch.after };
        if c.holds.contains_key(&ch.id) || ed.doc.get(ch.id) != want.as_ref() {
            return Some(blame(ch.id));
        }
    }
    let mut removing: HashSet<u64> = HashSet::new();
    let mut restoring: Vec<(u64, &str)> = Vec::new();
    let mut modifying: HashMap<u64, &str> = HashMap::new();
    for s in &g.solids {
        let cur = ed.doc.solid(s.id);
        let target = if redo { s.after.as_deref() } else { s.before.as_deref() };
        match (cur, target) {
            (Some(_), None) => {
                removing.insert(s.id);
            }
            (None, Some(t)) => {
                restoring.push((s.id, t));
            }
            (Some(_), Some(t)) => {
                modifying.insert(s.id, t);
            }
            (None, None) => {}
        }
    }
    if !restoring.is_empty() {
        let mut live_ids: HashSet<u64> = HashSet::new();
        for (id, _) in ed.doc.points() {
            live_ids.insert(id);
        }
        for (id, _) in ed.doc.heads() {
            live_ids.insert(id);
        }
        for (sid, _) in ed.doc.solids() {
            if removing.contains(&sid) {
                continue;
            }
            live_ids.insert(sid);
            if let Some(t) = ed.doc.solid(sid) {
                live_ids.extend(crate::doc::text_ids(t));
            }
        }
        let mut batch_ids: HashSet<u64> = HashSet::new();
        for &(sid, text) in &restoring {
            if live_ids.contains(&sid) || !batch_ids.insert(sid) {
                return Some(format!("Нельзя {what} «{}»: номер блока {sid} уже занят на карте", g.label));
            }
            for inner in crate::doc::text_ids(text) {
                if inner != sid && (live_ids.contains(&inner) || !batch_ids.insert(inner)) {
                    return Some(format!("Нельзя {what} «{}»: номер стороны {inner} уже занят на карте", g.label));
                }
            }
        }
    }
    let mut cache = crate::bounds::InfoCache::new();
    let f = crate::bounds::find(&ed.doc, &mut cache);
    const EPS: f64 = 0.5;
    let tile_step = crate::disp_make::TILE;
    for &(_, text) in &restoring {
        let Some(info) = crate::bounds::parse(text) else { continue };
        if !info.disp {
            continue;
        }
        let ci = ((info.lo[0] / tile_step).round() as i64, (info.lo[1] / tile_step).round() as i64);
        let overlap = f.tiles.iter().any(|t| {
            !removing.contains(&t.id)
                && t.lo[2] < info.hi[2] - EPS
                && t.hi[2] > info.lo[2] + EPS
                && ((t.lo[0] / tile_step).round() as i64, (t.lo[1] / tile_step).round() as i64) == ci
        });
        if overlap {
            return Some(format!("Нельзя {what} «{}»: клетка восстанавливаемой земли уже занята другим куском", g.label));
        }
    }
    let removed_tiles: Vec<&crate::bounds::Tile> = f.tiles.iter().filter(|t| removing.contains(&t.id)).collect();
    let mut target_shell: Option<(&crate::bounds::Shell, [f64; 2], [f64; 2])> = None;
    for sh in &f.shells {
        let slab_ids = sh.slab_ids();
        if slab_ids.iter().any(|id| modifying.contains_key(id)) {
            let mut x_thin: Vec<(f64, f64)> = Vec::new();
            let mut y_thin: Vec<(f64, f64)> = Vec::new();
            for sid in &slab_ids {
                let Some(t) = modifying.get(sid).copied().or_else(|| ed.doc.solid(*sid)) else { continue };
                let Some(info) = crate::bounds::parse(t) else { continue };
                let dx = info.hi[0] - info.lo[0];
                let dy = info.hi[1] - info.lo[1];
                let dz = info.hi[2] - info.lo[2];
                if dx < dy && dx < dz {
                    x_thin.push((info.lo[0], info.hi[0]));
                } else if dy < dx && dy < dz {
                    y_thin.push((info.lo[1], info.hi[1]));
                }
            }
            if x_thin.len() == 2 && y_thin.len() == 2 {
                x_thin.sort_by(|a, b| a.0.total_cmp(&b.0));
                y_thin.sort_by(|a, b| a.0.total_cmp(&b.0));
                target_shell = Some((sh, [x_thin[0].1, y_thin[0].1], [x_thin[1].0, y_thin[1].0]));
                break;
            }
        }
    }
    if !removed_tiles.is_empty() || target_shell.is_some() {
        let removing_ents: HashSet<u64> = g.changes.iter().filter(|ch| if redo { ch.after.is_none() } else { ch.before.is_none() }).map(|ch| ch.id).collect();
        let piece_shell = target_shell.map(|(sh, _, _)| sh).or_else(|| {
            let t = removed_tiles.first()?;
            let mid = [(t.lo[0] + t.hi[0]) / 2.0, (t.lo[1] + t.hi[1]) / 2.0, t.hi[2]];
            f.shells.iter().find(|s| s.holds(mid))
        });
        let top = piece_shell.map_or_else(|| removed_tiles.iter().map(|t| t.hi[2]).fold(f64::MIN, f64::max) + 4096.0, |sh| sh.hi[2]);
        let mut stranded = Vec::new();
        for it in &f.items {
            if it.ground {
                continue;
            }
            if (it.solid && removing.contains(&it.id)) || (!it.solid && removing_ents.contains(&it.id)) {
                continue;
            }
            let mid = [(it.lo[0] + it.hi[0]) / 2.0, (it.lo[1] + it.hi[1]) / 2.0, (it.lo[2] + it.hi[2]) / 2.0];
            if let Some(sh) = piece_shell {
                if !sh.holds(mid) {
                    continue;
                }
            }
            let over = removed_tiles.iter().any(|t| mid[0] >= t.lo[0] && mid[0] <= t.hi[0] && mid[1] >= t.lo[1] && mid[1] <= t.hi[1] && mid[2] >= t.lo[2] - EPS && mid[2] <= top);
            let outside = target_shell.is_some_and(|(_, nlo, nhi)| mid[0] < nlo[0] || mid[0] > nhi[0] || mid[1] < nlo[1] || mid[1] > nhi[1]);
            if over || outside {
                stranded.push(it.clone());
            }
        }
        if !stranded.is_empty() {
            let (_, words) = crate::groundsize::things_words(&ed.doc, &stranded);
            return Some(format!("Нельзя {what} «{}»: на убираемом участке стоят объекты ({words}) — сначала уберите или перенесите их", g.label));
        }
    }
    let mut preview: Vec<Item> = Vec::with_capacity(g.solids.len() + g.changes.len());
    for s in &g.solids {
        let before = ed.doc.net_state(&NetKey::Solid(s.id));
        let target = if redo { s.after.clone() } else { s.before.clone() };
        let owner = ed.doc.solid_owner(s.id).cloned().unwrap_or_else(|| s.owner.clone());
        let after = NetState::Solid(target, owner);
        if !before.same(&after) {
            preview.push(Item { key: NetKey::Solid(s.id), before, after });
        }
    }
    for ch in &g.changes {
        let before = ed.doc.net_state(&NetKey::Ent(ch.id));
        let target = if redo { ch.after.clone() } else { ch.before.clone() };
        let after = NetState::Ent(target);
        if !before.same(&after) {
            preview.push(Item { key: NetKey::Ent(ch.id), before, after });
        }
    }
    if !preview.is_empty() {
        if let Err(why) = validate_strict_items(&preview, base_seq) {
            return Some(why);
        }
    }
    None
}

pub fn pump(world: &mut World) {
    // without access nothing from a room is taken in, also in the frames before the key screen notices
    if !crate::license::ok() {
        if world.get_resource::<Collab>().is_some_and(|c| c.phase != Phase::Off) {
            let _ = request(world, CollabReq::Leave);
        }
        return;
    }
    let now = active(world);
    let was = SHARED.swap(now, std::sync::atomic::Ordering::Relaxed);
    if now && !was {
        // a tool whose work the server does not carry is put down on joining
        if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
            if let Some(what) = match u.tool {
                crate::ui::Tool::Decal => Some("Наклейка"),
                _ => None,
            } {
                u.tool = crate::ui::Tool::Select;
                crate::ui::modebar::say_ui(&mut u, not_shared_text(what), None);
            }
        }
    }
    if world.resource::<Collab>().phase == Phase::Off {
        sync_tab_link(world);
        return;
    }
    if world.resource::<Collab>().away() {
        pump_away(world);
        sync_tab_link(world);
        return;
    }
    poll_connect(world);
    // changes made this frame were made over what had come so far, not over what comes in below
    if world.get_resource::<Editor>().is_some_and(|e| e.doc.net_touched_any() > 0) {
        let mut c = world.resource_mut::<Collab>();
        if c.base.is_none() {
            c.base = Some(c.seq);
        }
    }
    let mut budget = 4000;
    while budget > 0 {
        budget -= 1;
        let next = {
            let c = world.resource::<Collab>();
            let Some(l) = &c.link else { break };
            let r = l.rx.lock().unwrap().try_recv();
            r
        };
        match next {
            Ok(In::Msg(m)) => {
                world.resource_mut::<Collab>().heard = Instant::now();
                on_msg(world, m);
            }
            Ok(In::Map(b)) => {
                world.resource_mut::<Collab>().heard = Instant::now();
                on_map(world, b);
            }
            Ok(In::Lost(why)) => {
                lost(world, &why);
                break;
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                lost(world, "связь оборвалась");
                break;
            }
        }
    }
    after_load(world);
    let phase = world.resource::<Collab>().phase;
    if phase == Phase::Live {
        flush(world, false);
        if !viewer(world) {
            watch_holds(world);
            watch_moving(world);
        }
        watch_look(world);
    } else if viewer(world) {
        rollback_viewer(world);
    }
    if matches!(phase, Phase::Live | Phase::NoMap) {
        let silent = {
            let mut c = world.resource_mut::<Collab>();
            if c.pinged.elapsed() >= PING_EVERY {
                c.pinged = Instant::now();
                c.send(&ToServer::Ping);
            }
            // A whole map can be ahead of the next ping. The reader still times out on a stalled socket.
            c.heard.elapsed() >= SILENT && !c.admin_requests.iter().any(|r| matches!(r, AdminRequest::Upload))
        };
        if silent {
            lost(world, "сервер молчит");
        }
    }
    let c = world.resource::<Collab>();
    if matches!(phase, Phase::Hello | Phase::Loading) && c.map_seq.is_none() && c.heard.elapsed() >= Duration::from_secs(120) {
        lost(world, "сервер молчит");
    }
    let mut c = world.resource_mut::<Collab>();
    if c.phase == Phase::Lost && c.connecting.is_none() && c.retry_at.is_some_and(|t| Instant::now() >= t) {
        c.retry_at = None;
        c.open_link();
    }
    while c.notes.front().is_some_and(|(t, _)| t.elapsed() > NOTE_FOR * 4) {
        c.notes.pop_front();
    }
    drop(c);
    sync_tab_link(world);
}

/// Durably writes the parked Online VMF snapshot and synchronizes its companion groups file.
/// Fails without altering any live editor state if either critical file operation fails.
fn write_parked_snapshot(path: &Path, rendered: &str, groups_aside: Option<&str>) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Не удалось создать папку для снимка онлайн-карты ({}): {e}", dir.display()))?;
    }
    super::server::write_durable(path, rendered.as_bytes())
        .map_err(|e| format!("Не удалось записать снимок онлайн-карты ({}): {e}", path.display()))?;
    let gf = crate::doc::groups_file(path);
    match groups_aside {
        Some(t) if !t.trim().is_empty() => {
            super::server::write_durable(&gf, t.as_bytes())
                .map_err(|e| format!("Не удалось записать группы онлайн-карты ({}): {e}", gf.display()))?;
        }
        _ => match std::fs::remove_file(&gf) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Не удалось обновить файл групп онлайн-карты ({}): {e}", gf.display())),
        },
    }
    Ok(())
}

/// Safely parks the active Online session when the user intentionally switches to a local map tab.
/// Validates parkability and durably writes the live rendered VMF snapshot and companion groups file
/// before touching any in-memory scene, history, lease, pending edits or selection resources.
/// Returns `Err` on failure so the caller keeps the current Online map intact and usable for retry.
pub(crate) fn park_away(world: &mut World) -> Result<(), String> {
    if !can_park_away(world) {
        return Err("Нельзя отложить онлайн-карту в текущем состоянии подключения.".into());
    }
    let (phase, can_edit, path) = {
        let c = world.resource::<Collab>();
        let Some(path) = c.cache.clone() else {
            return Err("У онлайн-карты нет файла снимка.".into());
        };
        (c.phase, c.role.can_edit(), path)
    };
    if !can_edit {
        rollback_viewer(world);
    }
    if world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some()) {
        crate::sculpt::finish(world);
    }
    let (rendered, groups_aside) = {
        let ed = world.resource::<Editor>();
        (ed.doc.render(), ed.doc.aside(super::server::GROUPS).map(str::to_owned))
    };
    if let Err(e) = write_parked_snapshot(&path, &rendered, groups_aside.as_deref()) {
        crate::wlog!("Онлайн: не удалось отложить вкладку {}: {e}", path.display());
        return Err(e);
    }
    if world.contains_resource::<crate::drop::Dropping>() {
        let _ = crate::drop::stop_preview(world);
    }
    if world.contains_resource::<crate::ui::UiState>() {
        let _ = crate::ui::modebar::put_down_edits(world);
    }
    if can_edit && phase == Phase::Live {
        flush(world, true);
    }
    {
        let mut c = world.resource_mut::<Collab>();
        if !c.my_holds.is_empty() {
            c.send(&ToServer::Hold { ids: Vec::new() });
            c.my_holds.clear();
        }
        if c.moved.1 {
            c.send(&ToServer::Moving { m: None });
            c.moved.1 = false;
        }
    }
    let doc_state = world.resource::<Editor>().doc.save_net_doc_state();
    let history = world.get_resource_mut::<editor::History>().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default();
    let hide_steps = world.get_resource_mut::<crate::hidden::HideSteps>().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default();
    let hidden = world.get_resource_mut::<editor::ViewState>().map(|mut v| std::mem::take(&mut v.hidden)).unwrap_or_default();
    let hidden_brushes = world.get_resource::<crate::brushes::Brushes>().map(|b| b.hidden.iter().copied().collect()).unwrap_or_default();
    let shared_line = world.remove_resource::<crate::objhist::SharedLine>().map(|l| l.0);
    crate::objhist::set_author(None);
    {
        let mut c = world.resource_mut::<Collab>();
        c.doc_epoch = None;
        c.parked = Some(Parked {
            path,
            doc_state,
            history,
            hide_steps,
            hidden,
            hidden_brushes,
            shared_line,
            need_full_reload: false,
        });
    }
    SHARED.store(false, std::sync::atomic::Ordering::Relaxed);
    sync_tab_link(world);
    super::content::pause_away(world);
    crate::wlog!("Онлайн: сессия отложена при переходе на локальную вкладку");
    Ok(())
}

/// Resumes a parked Online session once its cache map has finished loading back into the editor.
pub(crate) fn resume_away(world: &mut World) {
    let parked = world.resource_mut::<Collab>().parked.take();
    let Some(parked) = parked else { return };
    let epoch = {
        let mut ed = world.resource_mut::<Editor>();
        ed.doc.restore_net_doc_state(parked.doc_state);
        ed.doc.epoch
    };
    if let Some(mut h) = world.get_resource_mut::<editor::History>() {
        *h = parked.history;
    }
    if let Some(mut hs) = world.get_resource_mut::<crate::hidden::HideSteps>() {
        *hs = parked.hide_steps;
    }
    if !parked.hidden.is_empty() && world.contains_resource::<editor::ViewState>() {
        for id in &parked.hidden {
            world.resource_mut::<editor::ViewState>().hidden.insert(*id);
            if let Some(r) = world.get_resource::<editor::Ents>().and_then(|e| e.roots.get(id).copied()) {
                world.entity_mut(r).insert(Visibility::Hidden);
            }
        }
    }
    if !parked.hidden_brushes.is_empty() && world.contains_resource::<crate::brushes::Brushes>() {
        let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "hide".into(), ids: Some(parked.hidden_brushes), ..Default::default() });
    }
    if let Some(line) = parked.shared_line {
        world.insert_resource(crate::objhist::SharedLine(line));
    }
    let viewer_undo = world.get_resource::<editor::History>().map_or((0, 0), |h| (h.undo.len(), h.branch));
    let (phase, waiting) = {
        let mut c = world.resource_mut::<Collab>();
        c.doc_epoch = if parked.need_full_reload { None } else { Some(epoch) };
        c.flushed = Instant::now();
        if c.role == Role::Viewer {
            c.viewer_undo = viewer_undo;
        }
        crate::objhist::set_author(Some(c.author().to_owned()));
        let w = if c.phase == Phase::Live && !parked.need_full_reload {
            std::mem::take(&mut c.waiting)
        } else {
            c.waiting.clear();
            Vec::new()
        };
        (c.phase, w)
    };
    SHARED.store(active(world), std::sync::atomic::Ordering::Relaxed);
    sync_tab_link(world);
    if world.contains_resource::<crate::objhist::ObjHist>() {
        crate::objhist::load(world);
    }
    for m in waiting {
        on_msg(world, m);
    }
    prune_missing_selection(world);
    if world.contains_resource::<Selection>() {
        drop_held_from_selection(world);
    }
    if phase == Phase::Live && !parked.need_full_reload {
        if world.resource::<Collab>().phase == Phase::Live && !viewer(world) && world.contains_resource::<Selection>() {
            watch_holds(world);
        }
    } else if phase != Phase::Refused && (phase == Phase::Lost || parked.need_full_reload) {
        let mut c = world.resource_mut::<Collab>();
        c.phase = Phase::Lost;
        c.retry_at = None;
        if c.connecting.is_none() {
            c.open_link();
        }
    }
    sync_tab_link(world);
    crate::wlog!("Онлайн: возврат на общую вкладку (состояние {})", world.resource::<Collab>().phase.code());
}

/// Marks a parked Online session as ended after its hosted server exited unexpectedly,
/// keeping `parked` and its tab intact so pending edits remain recoverable.
pub(crate) fn keep_parked_after_host_exit(world: &mut World, reason: String) {
    world.resource_mut::<Collab>().refuse(reason);
    SHARED.store(false, std::sync::atomic::Ordering::Relaxed);
    sync_tab_link(world);
}

fn prune_missing_selection(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let keep_ents: BTreeSet<u64> = world
        .get_resource::<Selection>()
        .map(|s| s.ids.iter().copied().filter(|id| ed.doc.get(*id).is_some()).collect())
        .unwrap_or_default();
    let keep_solids: BTreeSet<u64> = world
        .get_resource::<crate::brushes::BrushSel>()
        .map(|b| b.ids.iter().copied().filter(|id| ed.doc.solid(*id).is_some()).collect())
        .unwrap_or_default();
    if let Some(mut s) = world.get_resource_mut::<Selection>() {
        s.ids = keep_ents;
    }
    if let Some(mut b) = world.get_resource_mut::<crate::brushes::BrushSel>() {
        b.ids = keep_solids;
        if b.seed.is_some_and(|id| !b.ids.contains(&id)) {
            b.seed = b.ids.iter().next().copied();
        }
    }
}

/// Pumps the parked Online TCP link while the user is editing a local map tab: keeps heartbeats
/// alive and buffers stateful server messages without ever touching the local Editor or scene.
fn pump_away(world: &mut World) {
    let mut budget = 4000;
    while budget > 0 {
        budget -= 1;
        let next = {
            let c = world.resource::<Collab>();
            let Some(l) = &c.link else { break };
            let r = l.rx.lock().unwrap().try_recv();
            r
        };
        match next {
            Ok(In::Msg(m)) => {
                let mut c = world.resource_mut::<Collab>();
                c.heard = Instant::now();
                match m {
                    ToClient::Ping | ToClient::Look { .. } | ToClient::Moving { .. } => {}
                    ToClient::Refuse { why, text } => {
                        c.link = None;
                        c.waiting.clear();
                        match why.as_str() {
                            "reload" => {
                                c.line.clear();
                                c.seq = 0;
                                c.journal = JournalView::default();
                                if let Some(p) = &mut c.parked {
                                    p.need_full_reload = true;
                                }
                                c.retry("Карту на сервере заменили — обновится при возврате на онлайн-вкладку.".into(), RETRY_EVERY);
                            }
                            "stopped" => c.retry("Сервер остановлен. Связь восстановится при возврате на онлайн-вкладку.".into(), RETRY_EVERY * 3),
                            _ => {
                                let text = refusal(&why, &text, c.server_build.as_deref());
                                c.refuse(text);
                            }
                        }
                        break;
                    }
                    other => {
                        if c.waiting.len() >= AWAY_WAIT_MAX {
                            c.send(&ToServer::Bye);
                            c.link = None;
                            c.waiting.clear();
                            if let Some(p) = &mut c.parked {
                                p.need_full_reload = true;
                            }
                            c.retry("Пока вы были на другой вкладке, пришло много правок — карта обновится при возврате.".into(), RETRY_EVERY);
                            break;
                        }
                        c.waiting.push(other);
                    }
                }
            }
            Ok(In::Map(_)) => {
                let mut c = world.resource_mut::<Collab>();
                c.heard = Instant::now();
                c.link = None;
                c.waiting.clear();
                if let Some(p) = &mut c.parked {
                    p.need_full_reload = true;
                }
                c.retry("Карта на сервере обновилась — загрузится при возврате на онлайн-вкладку.".into(), RETRY_EVERY);
                break;
            }
            Ok(In::Lost(why)) => {
                away_lost(world, &why);
                break;
            }
            Err(mpsc::TryRecvError::Empty) => break,
            Err(mpsc::TryRecvError::Disconnected) => {
                away_lost(world, "связь оборвалась");
                break;
            }
        }
    }
    let silent = {
        let mut c = world.resource_mut::<Collab>();
        if c.phase == Phase::Live && c.link.is_some() {
            if c.pinged.elapsed() >= PING_EVERY {
                c.pinged = Instant::now();
                c.send(&ToServer::Ping);
            }
            c.heard.elapsed() >= SILENT
        } else {
            false
        }
    };
    if silent {
        away_lost(world, "сервер молчит");
    }
    let mut c = world.resource_mut::<Collab>();
    while c.notes.front().is_some_and(|(t, _)| t.elapsed() > NOTE_FOR * 4) {
        c.notes.pop_front();
    }
}

fn away_lost(world: &mut World, why: &str) {
    let mut c = world.resource_mut::<Collab>();
    c.link = None;
    c.waiting.clear();
    if matches!(c.phase, Phase::Refused | Phase::Off | Phase::Trust) {
        return;
    }
    bevy::log::warn!("server link lost while away: {why}");
    c.retry("Нет связи с сервером — подключится заново при возврате на онлайн-вкладку.".into(), RETRY_EVERY);
}

fn poll_connect(world: &mut World) {
    let result = {
        let c = world.resource::<Collab>();
        let Some(rx) = &c.connecting else { return };
        match rx.lock().unwrap().try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err("Не удалось начать подключение".into()),
        }
    };
    let mut c = world.resource_mut::<Collab>();
    c.connecting = None;
    match result {
        Ok(Connected::Ready(link)) => {
            c.link = Some(link);
            c.heard = Instant::now();
            if c.lost_since.is_none() || c.mode == Mode::Accounts {
                c.phase = Phase::Hello;
            }
        }
        Ok(Connected::Trust { fingerprint, changed_from }) => {
            if c.lost_since.is_some() {
                c.refuse(CHANGED_FINGERPRINT.into());
            } else {
                c.trust = Some(TrustAsk { addr: c.addr.clone(), fingerprint, changed_from });
                c.phase = Phase::Trust;
            }
        }
        Err(text) => {
            if c.lost_since.is_some() {
                c.phase = Phase::Lost;
                c.retry_at = Some(Instant::now() + RETRY_EVERY);
            } else {
                c.refuse(text);
            }
        }
    }
}

fn lost(world: &mut World, why: &str) {
    let mut c = world.resource_mut::<Collab>();
    c.link = None;
    if matches!(c.phase, Phase::Refused | Phase::Off | Phase::Trust) {
        return;
    }
    // The OS wording («failed to fill whole buffer») means nothing to a beginner; it only goes to the log.
    bevy::log::warn!("server link lost: {why}");
    if c.doc_epoch.is_none() && c.lost_since.is_none() && !matches!(c.phase, Phase::Loading | Phase::NoMap) && c.me.is_none() {
        let t = "Связь с сервером оборвалась до того, как пришла карта. Попробуйте подключиться ещё раз".to_string();
        c.refuse(t);
        return;
    }
    let text = if c.role == Role::Viewer {
        "Связь потеряна. Пробую подключиться снова".into()
    } else {
        "Связь потеряна: работайте дальше, правки уйдут, когда связь вернётся".into()
    };
    c.retry(text, RETRY_EVERY);
}

fn logged_in(world: &mut World) {
    let mut c = world.resource_mut::<Collab>();
    if let Some(login) = &mut c.login {
        login.invite = None;
    }
    if let Some(saved) = c.saved_server() {
        world.resource_mut::<Settings>().remember_server(saved);
    }
}

fn clean_peer(mut peer: Peer) -> Peer {
    peer.name = sanitize(&peer.name, 32);
    peer.user = sanitize(&peer.user, 32);
    peer
}

fn clean_entry(mut entry: JournalEntry) -> JournalEntry {
    entry.user = sanitize(&entry.user, 32);
    entry.what = sanitize(&entry.what, 300);
    entry.reverts = entry.reverts.map(|s| sanitize(&s, 32));
    entry.more = entry.more.saturating_add(entry.things.len().saturating_sub(proto::JOURNAL_THINGS) as u32);
    entry.things.truncate(proto::JOURNAL_THINGS);
    for thing in &mut entry.things {
        thing.label = sanitize(&thing.label, 80);
    }
    entry
}

fn version_refusal(build: &str) -> String {
    format!("На сервере версия {build}, у вас {}: нужна та же версия Rusty Hammer, что на сервере ({build}).", proto::build())
}

fn enter_viewer(world: &mut World, same_map: bool, demoted: bool) {
    let falling = crate::drop::stop_preview(world);
    let dragging = crate::ui::modebar::put_down_edits(world);
    if demoted { observe_history(world); }
    let mut c = world.resource_mut::<Collab>();
    c.base = None;
    c.sent_keys.clear();
    // Several unconfirmed moves of one thing share the before-state of the earliest move.
    let mut undo = BTreeMap::new();
    let mut history = HistoryRows::new();
    for s in c.sent.drain(..) {
        for (key, rows) in s.history { history.entry(key).or_insert(rows); }
        for mut it in s.items {
            std::mem::swap(&mut it.before, &mut it.after);
            undo.entry(it.key.clone()).or_insert(it);
        }
    }
    for (key, rows) in c.history.drain() { history.entry(key).or_insert(rows); }
    if let Some(mut ed) = world.get_resource_mut::<Editor>() {
        for (key, before, after) in ed.doc.take_net() {
            undo.entry(key.clone()).or_insert(Item { key, before: after, after: before });
        }
    }
    let refused = !undo.is_empty() || dragging || falling;
    if !undo.is_empty() {
        rollback_items(world, undo.into_values().collect(), same_map);
    }
    if refused {
        viewer_refusal(world);
    }
    if demoted {
        clear_viewer_history(world, history);
    } else {
        let undo = world.get_resource::<editor::History>().map(|h| (h.undo.len(), h.branch)).unwrap_or_default();
        world.resource_mut::<Collab>().viewer_undo = undo;
    }
}

fn clear_viewer_history(world: &mut World, history: HistoryRows) {
    objhist::forget_steps(world, history);
    if let Some(mut h) = world.get_resource_mut::<editor::History>()
        && !(h.undo.is_empty() && h.redo.is_empty()) {
        h.undo.clear();
        h.redo.clear();
        h.failed = None;
        let branch = h.branch;
        world.resource_mut::<Collab>().viewer_undo = (0, branch);
        if let Some(mut hide) = world.get_resource_mut::<crate::hidden::HideSteps>() {
            hide.map_history_cleared();
        }
        crate::ui::modebar::say(world, "Вы зритель. Прошлые правки карты больше нельзя отменить или вернуть.".into(), None);
    }
}

fn role_changed(world: &mut World, role: Role) {
    let text = format!("Ваша роль теперь: {}.", role.word());
    let mut c = world.resource_mut::<Collab>();
    c.last_role_note = Some(text.clone());
    c.note(text.clone());
    crate::ui::modebar::say(world, text, None);
}

fn refusal(why: &str, text: &str, build: Option<&str>) -> String {
    match why {
        "version" => build.map(version_refusal).unwrap_or_else(|| "Нужна та же версия Rusty Hammer, что на сервере.".into()),
        "login" => BAD_LOGIN.into(),
        "blocked" => "Вход для вашего имени заблокирован. Обратитесь к хозяину сервера.".into(),
        "kicked" => "Хозяин отключил вас от сервера.".into(),
        "invite" => "Код приглашения неверный, просрочен или уже использован".into(),
        "name_taken" => "Это имя уже занято. Выберите другое имя.".into(),
        "bad_name" => format!("{}. Можно использовать буквы, цифры, пробел, точку, дефис и подчёркивание.", name_length()),
        "weak_password" => format!("Пароль должен содержать от {} до {} знаков", proto::MIN_PASSWORD, proto::MAX_PASSWORD),
        "nomap" => "На сервере пока нет карты: её отправит хозяин".into(),
        _ => {
            let text = sanitize(text, 300);
            if !text.trim().is_empty() { return text; }
            match why {
                "code" => "Неверный код комнаты",
                "full" => "На сервере сейчас нет свободных мест",
                "wait" => "Слишком много попыток входа. Попробуйте позже.",
                "ids" => "Сервер не смог выдать номера для новых вещей",
                "hello" => "Сервер не смог принять данные для входа",
                _ => "Сервер отказал в подключении",
            }.into()
        }
    }
}

pub(super) fn on_msg(world: &mut World, m: ToClient) {
    let phase = world.resource::<Collab>().phase;
    if phase == Phase::Loading && !matches!(m, ToClient::Ping | ToClient::Refuse { .. }) {
        world.resource_mut::<Collab>().waiting.push(m);
        return;
    }
    // A local viewer edit must be gone before an incoming change of the same thing or a promotion.
    if viewer(world) {
        rollback_viewer(world);
    }
    match m {
        ToClient::Challenge { proto: p, build, nonce, map, mode, server_name } => {
            let mut c = world.resource_mut::<Collab>();
            let build = sanitize(&build, 80);
            c.server_build = Some(build.clone());
            c.server_name = sanitize(&server_name, 32);
            c.map_name = sanitize(&map, 80);
            if p < proto::PROTO {
                let text = if mode == Mode::Code {
                    format!("У хозяина комнаты Rusty Hammer старее вашего ({build}): он не принимает новые виды правок, например рельеф. Чтобы не испортить общую карту, подключение остановлено. Нужна версия {} или новее.", proto::build())
                } else {
                    format!("Сервер карт старее вашего редактора ({build}): он не принимает новые виды правок, например рельеф. Чтобы не испортить общую карту, подключение остановлено. Попросите хозяина сервера обновить его до версии {}.", proto::build())
                };
                c.refuse(text);
                return;
            }
            if p != proto::PROTO {
                c.refuse(version_refusal(&build));
                return;
            }
            if mode != c.mode {
                let text = match mode {
                    Mode::Code => "Это комната с кодом. Выберите «Онлайн» → «Войти в комнату друга…»",
                    Mode::Accounts => "Это сервер с именами и паролями. Выберите «Онлайн» → «Подключиться к серверу…»",
                };
                c.refuse(text.into());
                return;
            }
            // builds of one version differ only in their stamp (a server built on its own machine has none):
            // a newcomer is told only when the version itself differs
            let theirs = build.split_whitespace().next().unwrap_or("");
            let mine = env!("CARGO_PKG_VERSION");
            if theirs != mine {
                let text = if mode == Mode::Accounts {
                    format!("На сервере версия {theirs}, у вас {mine}. Работать вместе можно, но лучше, когда версии одинаковые.")
                } else {
                    format!("У хозяина комнаты версия {theirs}, у вас {mine}. Работать вместе можно, но лучше, когда версии одинаковые.")
                };
                c.note(text);
            }
            let resume = (c.doc_epoch.is_some() && !c.line.is_empty()).then(|| proto::Resume { line: c.line.clone(), seq: c.seq });
            let proof = if mode == Mode::Code { proto::proof(&nonce, &c.code) } else { String::new() };
            let hello = ToServer::Hello { proto: proto::PROTO, build: proto::build(), name: c.name.clone(), proof, session: c.session.clone(), resume, login: c.login.clone() };
            c.send(&hello);
            crate::wlog!("Онлайн: карта {}", c.map_name);
        }
        ToClient::Refuse { why, text } => {
            let mut c = world.resource_mut::<Collab>();
            match why.as_str() {
                "reload" => {
                    c.line.clear();
                    c.journal = JournalView::default();
                    c.retry("Карту на сервере заменили. Получаю новую карту.".into(), RETRY_EVERY);
                }
                "stopped" => c.retry("Сервер остановлен. Пробую подключиться снова.".into(), RETRY_EVERY * 3),
                _ => {
                    let text = refusal(&why, &text, c.server_build.as_deref());
                    c.refuse(text);
                }
            }
        }
        ToClient::Welcome { you, line, seq, lease, peers, holds, packs, caught_up, caps } => {
            logged_in(world);
            let you = clean_peer(you);
            let c = world.resource::<Collab>();
            let demoted = c.me.is_some() && c.role.can_edit() && you.role == Role::Viewer;
            if c.mode == Mode::Accounts && c.me.is_some() && c.role != you.role {
                role_changed(world, you.role);
            }
            {
                let mut c = world.resource_mut::<Collab>();
                c.caps = caps;
                c.me = Some(you.clone());
                c.role = you.role;
                c.peers = peers.into_iter().filter(|p| p.id != you.id).map(clean_peer).map(|p| (p.id, PeerView { peer: p, look: None, moving: None, shown: Vec::new(), edited: None })).collect();
                for (p, ids) in &holds {
                    if let Some(pv) = c.peers.get_mut(p) {
                        pv.shown = ids.iter().take(SHOWN).copied().collect();
                    }
                }
                c.holds = holds.into_iter().filter(|(p, _)| *p != you.id).flat_map(|(p, ids)| ids.into_iter().map(move |i| (i, p))).collect();
                c.my_holds.clear();
                c.keep_undo = !c.line.is_empty() && c.line == line && you.role.can_edit();
                c.line = line;
                c.lease = (lease != [0, 0]).then_some(lease);
                c.awaiting_edit_lease = false;
                c.lease_asked = false;
                if !packs.is_empty() {
                    let names: Vec<String> = packs.iter().take(8).map(|p| sanitize(&p.name, 32)).collect();
                    c.note(format!("карта использует наборы: {}", names.join(", ")));
                }
                if c.lost_since.take().is_some() {
                    c.note("связь вернулась");
                }
            }
            match caught_up {
                Some(cu) => {
                    let session = world.resource::<Collab>().session.clone();
                    for (s, by, sess, op, items) in cu.missed {
                        if sess == session {
                            ack(world, op, s);
                        } else {
                            apply_remote(world, &items, by, "", 0);
                        }
                        world.resource_mut::<Collab>().seq = s;
                    }
                    // A missed acknowledgement can confirm part of the stroke being rolled back.
                    if you.role == Role::Viewer { enter_viewer(world, true, demoted); }
                    // If the server after catch-up does not advertise ground_size, drop any unconfirmed strict ops cleanly.
                    let dropped_strict: Vec<Sent> = if !caps.ground_size {
                        let mut c = world.resource_mut::<Collab>();
                        let mut dropped = Vec::new();
                        let mut kept = VecDeque::new();
                        for s in std::mem::take(&mut c.sent) {
                            if s.strict_base {
                                c.untrack(&s.items);
                                c.need_facts.extend(s.items.iter().map(|it| it.key.whole()));
                                dropped.push(s);
                            } else {
                                kept.push_back(s);
                            }
                        }
                        c.sent = kept;
                        dropped
                    } else {
                        Vec::new()
                    };
                    for s in dropped_strict {
                        let undo_items: Vec<Item> = s.items.into_iter().map(|mut it| { std::mem::swap(&mut it.before, &mut it.after); it }).collect();
                        rollback_items(world, undo_items, true);
                        if !s.history.is_empty() {
                            objhist::forget_steps(world, s.history);
                        }
                        if let Some(sh) = s.strict_history {
                            if let Some(mut h) = world.get_resource_mut::<editor::History>() {
                                unwind_strict_history_on(&mut h, sh);
                            }
                        }
                    }
                    let lease = {
                        let mut c = world.resource_mut::<Collab>();
                        c.seq = c.seq.max(seq);
                        // what the server never got goes again, in the same order
                        c.resend();
                        c.ask_facts(c.need_facts.iter().cloned());
                        c.phase = Phase::Live;
                        crate::objhist::set_author(Some(c.author().to_owned()));
                        c.lease.take()
                    };
                    if let Some(mut ed) = world.get_resource_mut::<Editor>() {
                        if let Some(l) = lease {
                            ed.doc.give_lease(l[0], l[1]);
                        }
                        let no_ids = ed.doc.lease_left().unwrap_or(0) == 0;
                        let mut c = world.resource_mut::<Collab>();
                        c.awaiting_edit_lease = c.role.can_edit() && no_ids;
                    }
                }
                None => {
                    if you.role == Role::Viewer { enter_viewer(world, false, demoted); }
                    let mut c = world.resource_mut::<Collab>();
                    c.map_seq = Some(seq);
                    c.need_facts.clear();
                    c.facts_tries.clear();
                    // Until the replacement arrives the document still belongs to the previous line.
                    c.doc_epoch = None;
                }
            }
        }
        ToClient::Map { seq, asides, .. } => {
            let mut c = world.resource_mut::<Collab>();
            c.map_seq = Some(seq);
            c.map_asides = asides;
        }
        ToClient::Applied { seq, by, items, user, at } => {
            apply_remote(world, &items, by, &user, at);
            let mut c = world.resource_mut::<Collab>();
            c.seq = seq;
            if c.mode == Mode::Accounts {
                c.journal.live(seq, at, sanitize(&user, 32), &items);
            }
        }
        ToClient::Ack { op, seq } => ack(world, op, seq),
        ToClient::Reject { op, why, text, facts } => {
            let (strict_base, strict_hist, obj_hist, keys) = {
                let mut c = world.resource_mut::<Collab>();
                let Some(pos) = c.sent.iter().position(|s| s.op == op) else { return };
                let s = c.sent.remove(pos).unwrap();
                c.untrack(&s.items);
                // a later change of the same things still on the way, or not sent yet, keeps the steps as they are
                let mut keys: Vec<NetKey> = s.items.iter().map(|it| it.key.clone()).collect();
                if keys.iter().any(|k| c.sent_keys.contains_key(k)) {
                    keys.clear();
                }
                c.rejected += 1;
                // the facts that come with a refusal skip what this editor still has on the way: once nothing is,
                // the server's state is asked again
                c.need_facts.extend(s.items.iter().map(|it| it.key.whole()));
                if why != "role" {
                    let line = format!("не прошло: {} — {}", describe(&s.items), sanitize(&text, 300));
                    if why != "old" { c.note(line.clone()); }
                    c.refused.push(line);
                }
                if c.refused.len() > 50 {
                    c.refused.remove(0);
                }
                (s.strict_base, s.strict_history, s.history, keys)
            };
            if why == "role" {
                viewer_refusal(world);
            }
            // a change of the same things not sent yet keeps the steps as they are
            let unsent = world.get_resource::<Editor>().is_some_and(|e| keys.iter().any(|k| e.doc.net_touched(k)));
            apply_facts(world, &facts);
            if !strict_base && strict_hist.is_none() && !unsent && !keys.is_empty() {
                if let Some(mut h) = world.get_resource_mut::<editor::History>() {
                    forget_refused(&mut h, op);
                }
            }
            if strict_base || strict_hist.is_some() {
                if !obj_hist.is_empty() {
                    objhist::forget_steps(world, obj_hist);
                }
                if let Some(sh) = strict_hist {
                    if let Some(mut h) = world.get_resource_mut::<editor::History>() {
                        unwind_strict_history_on(&mut h, sh);
                    }
                }
                if world.contains_resource::<crate::groundsel::GroundSel>() && world.contains_resource::<crate::terrain::Terrain>() {
                    let cur = world.resource::<crate::groundsel::GroundSel>().ids.clone();
                    if !cur.is_empty() {
                        crate::groundsel::reselect(world, cur);
                    }
                    if why != "role" && why != "old" {
                        crate::groundsel::say_note(world, format!("Размер земли не применён: {}", sanitize(&text, 240)));
                    }
                }
                crate::groundsize::invalidate_cache(world);
            }
        }
        ToClient::Holds { peer, ids } => {
            {
                let mut c = world.resource_mut::<Collab>();
                if c.me.as_ref().is_some_and(|m| m.id == peer) {
                    return;
                }
                c.holds.retain(|_, p| *p != peer);
                if let Some(pv) = c.peers.get_mut(&peer) {
                    pv.shown = ids.iter().take(SHOWN).copied().collect();
                }
                for i in ids {
                    c.holds.insert(i, peer);
                }
            }
            drop_held_from_selection(world);
        }
        ToClient::Denied { ids } => {
            let who: Vec<String> = {
                let c = world.resource::<Collab>();
                let mut v: Vec<String> = ids.iter().map(|(_, p)| c.name_of(*p)).collect();
                v.dedup();
                v
            };
            {
                let mut c = world.resource_mut::<Collab>();
                for (i, p) in &ids {
                    c.holds.insert(*i, *p);
                }
            }
            if !viewer(world) {
                drop_held_from_selection(world);
                world.resource_mut::<Collab>().note(format!("занято: {}", who.join(", ")));
            }
        }
        ToClient::Joined { peer } => {
            let peer = clean_peer(peer);
            let mut c = world.resource_mut::<Collab>();
            c.note(format!("пришёл {}", peer.name));
            c.peers.insert(peer.id, PeerView { peer, look: None, moving: None, shown: Vec::new(), edited: None });
        }
        ToClient::Left { peer } => {
            let mut c = world.resource_mut::<Collab>();
            if let Some(p) = c.peers.remove(&peer) {
                c.note(format!("ушёл {}", p.peer.name));
            }
            c.holds.retain(|_, p| *p != peer);
        }
        ToClient::Look { peer, pos, ang } => {
            if let Some(p) = world.resource_mut::<Collab>().peers.get_mut(&peer) {
                p.look = Some((pos, ang));
            }
        }
        ToClient::Moving { peer, m } => {
            if let Some(p) = world.resource_mut::<Collab>().peers.get_mut(&peer) {
                p.moving = m.map(|m| (m, Instant::now()));
            }
        }
        ToClient::Lease { range } => {
            if let Some(mut ed) = world.get_resource_mut::<Editor>() {
                ed.doc.give_lease(range[0], range[1]);
            }
            let mut c = world.resource_mut::<Collab>();
            c.awaiting_edit_lease = false;
            c.lease_asked = false;
        }
        ToClient::Saved { seq, file, digest: _, ok, text } => {
            let text = sanitize(&text, 300);
            let file = sanitize(&file, 300);
            {
                let mut c = world.resource_mut::<Collab>();
                c.saved = Some((seq, ok, file, text.clone()));
                if !ok {
                    c.note(format!("сервер НЕ сохранил карту: {text}"));
                } else if !text.is_empty() {
                    c.note(text);
                }
            }
            if ok && on_current_shared_doc(world) {
                if let Some(mut s) = world.get_resource_mut::<crate::app::Session>() {
                    s.saved_at = Some(std::time::SystemTime::now());
                }
            }
        }
        ToClient::Facts { facts } => apply_facts(world, &facts),
        ToClient::Ping => {}
        ToClient::NoMap => {
            logged_in(world);
            let mut c = world.resource_mut::<Collab>();
            c.phase = Phase::NoMap;
            c.role = Role::Owner;
            c.local_map = true;
            c.lost_since = None;
            c.line.clear();
        }
        ToClient::Uploaded { ok, text } => {
            let mut c = world.resource_mut::<Collab>();
            if matches!(c.admin_requests.front(), Some(AdminRequest::Upload)) {
                c.admin_requests.pop_front();
            }
            c.upload_sent &= ok;
            c.uploaded = Some((ok, sanitize(&text, 300)));
        }
        ToClient::Journal { entries, more } => {
            let mut c = world.resource_mut::<Collab>();
            let asked = c.journal_requests.pop_front().unwrap_or_default();
            let overflow = entries.len() > proto::JOURNAL_PAGE as usize;
            let entries = entries.into_iter().take(proto::JOURNAL_PAGE as usize).map(clean_entry).collect();
            c.journal = JournalView { entries, more: more || overflow, asked, at: Instant::now(), replies: c.journal.replies + 1 };
        }
        ToClient::People { mut people } => {
            people.users.truncate(1_000);
            people.invites.truncate(1_000);
            for u in &mut people.users {
                u.name = sanitize(&u.name, 32);
            }
            for i in &mut people.invites {
                i.hint = sanitize(&i.hint, 4);
                i.for_user = i.for_user.as_ref().map(|name| sanitize(name, 32));
            }
            let mut c = world.resource_mut::<Collab>();
            if matches!(c.admin_requests.front(), Some(AdminRequest::People(_))) {
                c.admin_requests.pop_front();
            }
            c.people = Some(people);
        }
        ToClient::AdminDone { ok, text, invite } => {
            let mut c = world.resource_mut::<Collab>();
            let invite = invite.map(|s| sanitize(&s, 32)).filter(|s| !s.is_empty());
            let mut text = sanitize(&text, 300);
            if let Some(code) = &invite { text = text.replace(code, "…"); }
            match c.admin_requests.pop_front() {
                Some(req @ (AdminRequest::Act(_) | AdminRequest::People(_))) => {
                    c.admin_done = Some((ok, text.clone()));
                    c.admin_done_count += 1;
                    if let AdminRequest::Act(reply) = req {
                        // A window can close even after a successful channel send, before it reads the code.
                        if let Some(code) = invite.filter(|_| ok) {
                            if c.admin_codes.len() == MAX_ADMIN_CODES { c.admin_codes.pop_front(); }
                            c.admin_codes.push_back((text.clone(), code));
                        }
                        if let Some(tx) = reply {
                            let _ = tx.send((ok, text));
                        }
                        if ok { let _ = c.ask_people(); }
                    }
                }
                Some(AdminRequest::Password(new)) => {
                    if let Some(login) = c.login.as_mut().filter(|_| ok) { login.password = new; }
                    c.password_done = Some((ok, text));
                    let _ = c.flush_admin();
                }
                Some(AdminRequest::Upload) => c.uploaded = Some((ok, text)),
                None => {}
            }
        }
        ToClient::Role { peer, role } => {
            let has_ids = world.get_resource::<Editor>().is_some_and(|e| e.doc.lease_left().unwrap_or(0) > 0);
            let mut c = world.resource_mut::<Collab>();
            if let Some(me) = c.me.as_mut().filter(|p| p.id == peer) {
                me.role = role;
                if c.role != role {
                    let could_edit = c.role.can_edit();
                    c.role = role;
                    if !could_edit && role.can_edit() && !has_ids {
                        c.awaiting_edit_lease = true;
                        c.lease_asked = false;
                        c.flushed = Instant::now();
                    }
                    if role == Role::Viewer {
                        c.awaiting_edit_lease = false;
                        c.my_holds.clear();
                        c.moved.1 = false;
                    }
                    if role != Role::Owner { c.people = None; }
                    role_changed(world, role);
                    if role == Role::Viewer {
                        enter_viewer(world, true, true);
                    }
                }
            } else if let Some(p) = c.peers.get_mut(&peer) {
                p.peer.role = role;
                if role == Role::Viewer {
                    p.moving = None;
                }
            }
        }
        m @ (ToClient::Contents { .. } | ToClient::Unshared { .. } | ToClient::Wanted { .. } | ToClient::Got { .. } | ToClient::Stored { .. } | ToClient::NoPart { .. }) => super::content::on_msg(world, m),
    }
}

fn ack(world: &mut World, op: u64, seq: u64) {
    let mut c = world.resource_mut::<Collab>();
    if let Some(pos) = c.sent.iter().position(|s| s.op == op) {
        let s = c.sent.remove(pos).unwrap();
        c.untrack(&s.items);
        // an answer to ground numbers says nothing of the rest of the brush, which an earlier refusal may have left stale
        for it in s.items.iter().filter(|it| !matches!(it.key, NetKey::Ground(_))) { c.need_facts.remove(&it.key); }
        c.accepted += 1;
        if c.mode == Mode::Accounts {
            let user = sanitize(c.author(), 32);
            c.journal.live(seq, crate::app::time::unix(std::time::SystemTime::now()), user, &s.items);
        }
    }
    c.seq = c.seq.max(seq);
}

fn describe(items: &[Item]) -> String {
    let mut ents = 0;
    let mut solids = 0;
    let mut ground = 0;
    let mut other = 0;
    for it in items {
        match it.key {
            NetKey::Ent(_) => ents += 1,
            NetKey::Solid(_) => solids += 1,
            NetKey::Ground(_) => ground += 1,
            _ => other += 1,
        }
    }
    let mut v = Vec::new();
    if ents > 0 {
        v.push(format!("вещей {ents}"));
    }
    if ground > 0 {
        v.push(format!("рельеф: кусков земли {ground}"));
    }
    if solids > 0 {
        v.push(format!("блоков {solids}"));
    }
    if other > 0 {
        v.push(format!("настроек {other}"));
    }
    format!("правка ({})", v.join(", "))
}

/// Takes the server's states of things this editor has no change of its own in flight for.
fn apply_facts(world: &mut World, facts: &[Fact]) {
    let items: Vec<Item> = facts.iter().map(|f| Item { key: f.key.clone(), before: f.state.clone(), after: f.state.clone() }).collect();
    let done = apply_states(world, &items, Source::Facts);
    crate::objhist::remote(world, &done, "", crate::app::time::unix(std::time::SystemTime::now()));
}

fn apply_remote(world: &mut World, items: &[Item], by: u32, user: &str, at: u64) {
    world.resource_mut::<Collab>().applied_remote += 1;
    let done = apply_states(world, items, Source::Peer(by));
    if done.is_empty() {
        return;
    }
    if let Some(p) = world.resource_mut::<Collab>().peers.get_mut(&by) {
        p.edited = Some(Instant::now());
    }
    // changes caught up after a break carry no name or time: the person's shown name and now will do
    let who = if user.trim().is_empty() { world.resource::<Collab>().name_of(by) } else { sanitize(user, 32) };
    let at = if at == 0 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) } else { at };
    crate::objhist::remote(world, &done, &who, at);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Facts,
    Peer(u32),
    Rollback,
}

/// Puts others' states into the document and the scene. A thing with a change of this editor on its way
/// keeps this editor's state: the server's answer to that change settles it.
fn apply_states(world: &mut World, items: &[Item], source: Source) -> Vec<(NetKey, crate::doc::NetState, crate::doc::NetState)> {
    let mut done = Vec::new();
    if world.get_resource::<Editor>().is_none() {
        return done;
    }
    // a step of this editor still waiting to be recorded reads the document as it is before this batch
    if source != Source::Rollback {
        observe_history(world);
    }
    let mut ents = Vec::new();
    let mut brushes = Vec::new();
    let mut errors = Vec::new();
    let mut resolved = Vec::new();
    let mut ground_in: Vec<(u64, ground::Cells)> = Vec::new();
    let mut deferred: Vec<NetKey> = Vec::new();
    let mut groups_applied = false;
    {
        // a ground change goes in less the numbers this editor has changes of its own on the way for: those come
        // to the server after it and win there too
        let mut ground_left: Vec<Option<Item>> = vec![None; items.len()];
        let skip: Vec<bool> = {
            let c = world.resource::<Collab>();
            let ed = world.resource::<Editor>();
            items
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    if source == Source::Rollback {
                        return false;
                    }
                    match (&it.key, &it.after) {
                        (NetKey::Ground(id), NetState::Ground(Some(cells))) => match my_ground(c, &ed.doc, *id) {
                            None => true,
                            Some(mine) if mine.is_empty() => false,
                            Some(mine) => {
                                let rest = cells.without(&mine);
                                let empty = rest.is_empty();
                                ground_left[i] = Some(Item { key: it.key.clone(), before: it.before.clone(), after: NetState::Ground(Some(rest)) });
                                empty
                            }
                        },
                        (NetKey::Solid(id), _) => c.sent_keys.contains_key(&it.key) || c.sent_keys.contains_key(&NetKey::Ground(*id)) || ed.doc.net_touched(&it.key),
                        _ => c.sent_keys.contains_key(&it.key) || ed.doc.net_touched(&it.key),
                    }
                })
                .collect()
        };
        let mut ed = world.resource_mut::<Editor>();
        // brushes before keys: a brush entity made in the editor lives in its brushes
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|i| match items[*i].key {
            NetKey::Solid(_) | NetKey::Ground(_) => 0,
            NetKey::Ent(_) => 1,
            NetKey::Head(_) => 2,
            NetKey::World(_) | NetKey::Aside(_) | NetKey::Cordons => 3,
        });
        for i in order {
            let it = ground_left[i].as_ref().unwrap_or(&items[i]);
            if skip[i] {
                // another's change of a brush this editor has ground of its own on the way for: what the server has
                // is asked once that settles, else a change that leaves the brush make-up as it was is lost here
                if matches!(it.key, NetKey::Solid(_)) { deferred.push(it.key.clone()); }
                continue;
            }
            // a ground change is history of its brush
            let hkey = it.key.whole();
            let before = crate::objhist::history_state(&ed.doc, &hkey);
            // A missing independent head carries no edit: a file entity can still have its own keys.
            if before.same(&it.after) || matches!((&it.key, &it.after), (NetKey::Head(_), crate::doc::NetState::Head(None))) {
                if source == Source::Facts { resolved.push(&items[i].key); }
                continue;
            }
            // the server checks the same; a server of another build might not
            if source != Source::Rollback {
                if let Err(e) = super::server::valid_state(&it.key, &it.after) {
                    errors.push(e);
                    continue;
                }
            }
            match ed.doc.apply_net(&it.key, &it.after) {
                Ok(t) => {
                    if source == Source::Facts { resolved.push(&items[i].key); }
                    if let (NetKey::Ground(id), NetState::Ground(Some(cells))) = (&it.key, &it.after) {
                        ground_in.push((*id, cells.clone()));
                    }
                    brushes.extend(t);
                    if (source == Source::Rollback || source == Source::Facts) && !it.after.exists() {
                        ed.doc.discard_refused_slot(&it.key);
                    }
                    if let NetKey::Ent(id) = it.key {
                        if source == Source::Rollback {
                            ed.refresh_touch(id);
                        }
                        ents.push(id);
                    }
                    if matches!(&it.key, NetKey::Aside(k) if k == super::server::GROUPS) {
                        groups_applied = true;
                    }
                    done.push((hkey.clone(), before, crate::objhist::history_state(&ed.doc, &hkey)));
                }
                Err(e) => errors.push(e),
            }
        }
        if !done.is_empty() {
            ed.revision += 1;
        }
    }
    if !deferred.is_empty() {
        world.resource_mut::<Collab>().need_facts.extend(deferred);
    }
    if !resolved.is_empty() {
        let mut c = world.resource_mut::<Collab>();
        for key in resolved {
            c.need_facts.remove(key);
            c.facts_tries.remove(key);
        }
    }
    take_into_stroke(world, &ground_in);
    if let Source::Peer(by) = source {
        let mut c = world.resource_mut::<Collab>();
        for it in items {
            if let Some(i) = it.key.held_id() {
                c.last_by.insert(i, by);
            }
        }
    }
    if !errors.is_empty() {
        let t = format!("изменение с сервера не легло на карту ({}): переподключитесь, чтобы взять карту заново", sanitize(&errors[0], 160));
        world.resource_mut::<Collab>().note(t);
    }
    for id in &ents {
        editor::sync(world, *id);
    }
    if !brushes.is_empty() {
        ensure_materials(world, items);
        crate::brushes::changed(world, &brushes);
    }
    if groups_applied {
        if let Err(e) = crate::tools::sync_groups_from_doc(world) {
            world.resource_mut::<Collab>().note(e);
        }
    }
    let gone: Vec<u64> = {
        let ed = world.resource::<Editor>();
        ents.iter().copied().filter(|id| ed.doc.get(*id).is_none()).collect()
    };
    if !gone.is_empty() {
        let mut sel = world.resource_mut::<Selection>();
        for id in gone {
            sel.ids.remove(&id);
        }
    }
    let gone_brushes: Vec<u64> = {
        let ed = world.resource::<Editor>();
        brushes.iter().copied().filter(|id| ed.doc.solid(*id).is_none()).collect()
    };
    if !gone_brushes.is_empty() {
        if let Some(mut b) = world.get_resource_mut::<crate::brushes::BrushSel>() {
            for id in gone_brushes {
                b.ids.remove(&id);
            }
        }
    }
    done
}

/// Materials on brushes that came from elsewhere are loaded before the brushes are drawn: a tool here
/// loads its own when it is picked, these were picked in another editor.
fn ensure_materials(world: &mut World, items: &[Item]) {
    let mut mats: BTreeSet<String> = BTreeSet::new();
    for it in items {
        if let NetState::Ground(Some(c)) = &it.after {
            mats.extend(c.materials().map(str::to_string));
        }
        if let crate::doc::NetState::Solid(Some(t), _) = &it.after {
            for line in t.lines() {
                if let Some((_, k, v, _)) = crate::brushedit::kv_parts(line) {
                    if k.eq_ignore_ascii_case("material") {
                        mats.insert(v.to_string());
                    }
                }
            }
        }
    }
    for m in mats {
        crate::brushes::ensure_material(world, &m);
    }
}

fn on_map(world: &mut World, bytes: Vec<u8>) {
    // someone else put a map on the server while this owner worked on a file of his own: that work is not
    // replaced without a word
    let own_work = {
        let c = world.resource::<Collab>();
        c.local_map && !c.upload_sent
    } && crate::app::has_map(world) && world.get_resource::<Editor>().is_some_and(|e| e.needs_save());
    if own_work {
        world.resource_mut::<Collab>().refuse(
            "На сервер отправили карту, а у вас открыта своя с несохранёнными правками. Сохраните её и подключитесь снова — тогда откроется карта сервера".into(),
        );
        return;
    }
    let (seq, dir) = {
        let c = world.resource::<Collab>();
        let Some(seq) = c.map_seq else { return };
        (seq, crate::app::data::dir().join("together").join(&c.session))
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        lost(world, &format!("папка {}: {e}", dir.display()));
        return;
    }
    // a new name for every copy: the one open now is never mistaken for the one coming
    let path = dir.join(format!("shared-{}.vmf", proto::random_hex(4)));
    let (tx, rx) = mpsc::channel();
    {
        let path = path.clone();
        let size = bytes.len();
        let groups = world.resource::<Collab>().map_asides.get(super::server::GROUPS).cloned();
        std::thread::Builder::new()
            .name("together-map".into())
            .spawn(move || {
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    for f in rd.flatten() {
                        let p = f.path();
                        if p != path && (p.extension().is_some_and(|x| x == "vmf") || p.to_string_lossy().ends_with(".wfgroups.json")) {
                            let _ = std::fs::remove_file(p);
                        }
                    }
                }
                let g = match &groups {
                    Some(g) => super::server::write_durable(&crate::tools::groups_file(&path), g.as_bytes()),
                    None => Ok(()),
                };
                let _ = tx.send(g.and_then(|_| super::server::write_durable(&path, &bytes)));
                drop(bytes);
                crate::wlog!("Онлайн: карта получена ({size} байт)");
                crate::idle::wake();
            })
            .ok();
    }
    // changes of this editor the server has not confirmed go back onto the fresh map after it opens;
    // strict ground-size transactions are never replayed as non-strict ops after a full snapshot reload
    let mut replay = std::mem::take(&mut world.resource_mut::<Collab>().replay);
    let mut dropped_strict: Vec<StrictHistory> = Vec::new();
    let mut dropped_strict_any = false;
    {
        let mut c = world.resource_mut::<Collab>();
        for s in std::mem::take(&mut c.sent) {
            if s.strict_base {
                dropped_strict_any = true;
                if let Some(sh) = s.strict_history {
                    dropped_strict.push(sh);
                }
                continue;
            }
            replay.extend(s.items);
        }
        c.sent_keys.clear();
        c.history.clear();
    }
    put_aside_undo(world);
    if dropped_strict_any {
        let mut c = world.resource_mut::<Collab>();
        if let Some(h) = c.kept_undo.as_mut() {
            for sh in dropped_strict {
                unwind_strict_history_on(h, sh);
            }
        }
        let msg = "Неподтверждённое изменение размера земли отменено при полной загрузке карты — повторите при необходимости".to_string();
        c.refused.push(msg.clone());
        c.note(msg);
    }
    if let Some(mut ed) = world.get_resource_mut::<Editor>() {
        for (key, before, after) in ed.doc.take_net() {
            replay.push(net_item(key, before, after));
        }
    }
    let line = world.resource::<Collab>().line.clone();
    world.insert_resource(crate::objhist::SharedLine(line));
    {
        let mut c = world.resource_mut::<Collab>();
        c.replay = replay;
        c.cache = Some(path.clone());
        c.map_seq = None;
        c.seq = seq;
        c.phase = Phase::Loading;
        c.doc_epoch = None;
        c.waiting.clear();
        c.writing = Some(Mutex::new(rx));
    }
}

fn put_aside_undo(world: &mut World) {
    let keep = std::mem::take(&mut world.resource_mut::<Collab>().keep_undo);
    let kept = if keep {
        world.get_resource_mut::<editor::History>().map(|mut h| std::mem::take(&mut *h))
    } else {
        None
    };
    world.resource_mut::<Collab>().kept_undo = kept;
}

fn bring_back_undo(world: &mut World) {
    let Some(kept) = world.resource_mut::<Collab>().kept_undo.take() else { return };
    let Some(mut h) = world.get_resource_mut::<editor::History>() else { return };
    h.undo = kept.undo;
    h.redo = kept.redo;
    h.branch = kept.branch;
    h.failed = None;
}

/// Once the map from the server is open: ranges and change keeping on, what came meanwhile applied.
fn after_load(world: &mut World) {
    if world.resource::<Collab>().phase != Phase::Loading {
        return;
    }
    let Some(cache) = world.resource::<Collab>().cache.clone() else { return };
    let written = {
        let c = world.resource::<Collab>();
        match &c.writing {
            Some(rx) => Some(rx.lock().unwrap().try_recv()),
            None => None,
        }
    };
    match written {
        None => {}
        Some(Err(mpsc::TryRecvError::Empty)) => return,
        Some(Ok(Ok(()))) => {
            world.resource_mut::<Collab>().writing = None;
            world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::App(crate::app::AppReq::OpenShared { path: cache }));
            return;
        }
        Some(r) => {
            let e = match r {
                Ok(Err(e)) => e,
                _ => "запись прервалась".into(),
            };
            let mut c = world.resource_mut::<Collab>();
            c.writing = None;
            let t = format!("карта с сервера не записалась на диск: {e}");
            c.refuse(t);
            return;
        }
    }
    let loaded = world.resource::<crate::Loaded>();
    if !loaded.done {
        return;
    }
    if let Some(e) = loaded.error.clone() {
        let mut c = world.resource_mut::<Collab>();
        c.refuse(format!("Карта с сервера не открылась: {}", sanitize(&e, 240)));
        return;
    }
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if !crate::app::recent::same_path(&ed.doc.path, &cache) {
        return;
    }
    let epoch = ed.doc.epoch;
    let lease = world.resource_mut::<Collab>().lease.take();
    let groups = world.resource_mut::<Collab>().map_asides.remove(super::server::GROUPS);
    {
        let mut ed = world.resource_mut::<Editor>();
        // what the server has beside the map, as it has it: the next change of groups goes over that
        let _ = ed.doc.apply_net(&NetKey::Aside(super::server::GROUPS.into()), &crate::doc::NetState::Aside(groups));
        ed.doc.track_net(true);
        if let Some(l) = lease {
            ed.doc.give_lease(l[0], l[1]);
        }
    }
    let (waiting, replay) = {
        let mut c = world.resource_mut::<Collab>();
        c.doc_epoch = Some(epoch);
        c.viewer_undo = (0, 0);
        c.phase = Phase::Live;
        c.local_map = false;
        c.upload_sent = false;
        crate::objhist::set_author(Some(c.author().to_owned()));
        c.flushed = Instant::now();
        (std::mem::take(&mut c.waiting), std::mem::take(&mut c.replay))
    };
    bring_back_undo(world);
    for m in waiting {
        on_msg(world, m);
    }
    if !replay.is_empty() && viewer(world) {
        viewer_refusal(world);
    } else if !replay.is_empty() {
        let mut lost_n = 0;
        let mut ents = Vec::new();
        let mut brushes = Vec::new();
        let mut replayed_groups = false;
        {
            let mut ed = world.resource_mut::<Editor>();
            for it in &replay {
                // ground numbers go back only where the fresh map still has what they were made over: where it has
                // them already the server took them, where it has a third value someone worked there since
                let mut after = it.after.clone();
                let fits = match (&it.key, &it.before, &it.after) {
                    (NetKey::Ground(id), NetState::Ground(Some(b)), NetState::Ground(Some(a))) => match ed.doc.solid(*id) {
                        Some(t) => {
                            let (rest, lost) = ground::rebase(t, b, a);
                            lost_n += lost.min(1);
                            let any = !rest.is_empty();
                            after = NetState::Ground(Some(rest));
                            any
                        }
                        None => {
                            lost_n += 1;
                            false
                        }
                    },
                    _ => {
                        let cur = ed.doc.net_state(&it.key);
                        if cur.same(&it.after) {
                            false
                        } else {
                            let same = cur.same(&it.before);
                            lost_n += (!same) as usize;
                            same
                        }
                    }
                };
                if !fits {
                    continue;
                }
                // through the noted path, so they go out again as a change of this editor
                match ed.doc.apply_noted(&it.key, &after) {
                    Ok(t) => {
                        brushes.extend(t);
                        if let NetKey::Ent(id) = it.key {
                            ents.push(id);
                        }
                        if matches!(&it.key, NetKey::Aside(k) if k == super::server::GROUPS) {
                            replayed_groups = true;
                        }
                    }
                    Err(_) => lost_n += 1,
                }
            }
            ed.revision += 1;
        }
        for id in ents {
            editor::sync(world, id);
        }
        if !brushes.is_empty() {
            ensure_materials(world, &replay);
            crate::brushes::changed(world, &brushes);
        }
        if replayed_groups {
            if let Err(e) = crate::tools::sync_groups_from_doc(world) {
                world.resource_mut::<Collab>().note(e);
            }
        }
        let mut c = world.resource_mut::<Collab>();
        if lost_n > 0 {
            let t = format!("{lost_n} ваших изменений не применено: эти вещи за время без связи изменили другие");
            c.refused.push(t.clone());
            c.note(t);
        } else {
            c.note("ваши изменения за время без связи отправлены");
        }
    }
    crate::wlog!("Онлайн: карта открыта, изменение {}", world.resource::<Collab>().seq);
}

fn rollback_items(world: &mut World, items: Vec<Item>, same_map: bool) {
    apply_states(world, &items, Source::Rollback);
    if same_map {
        let mut c = world.resource_mut::<Collab>();
        if c.phase == Phase::Live {
            c.ask_facts(items.iter().map(|it| it.key.clone()));
        }
        c.need_facts.extend(items.into_iter().map(|it| it.key.whole()));
    }
}

pub(crate) fn rollback_viewer(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if ed.doc.net_touched_any() == 0 {
        return;
    }
    let epoch = ed.doc.epoch;
    let (steps, branch) = world.resource::<Collab>().viewer_undo;
    let pushed = world.get_resource::<editor::History>().is_some_and(|h|
        h.undo.len() > steps || (h.branch != branch && !(h.undo.is_empty() && h.redo.is_empty())));
    if pushed { observe_history(world); }
    let changes = world.resource_mut::<Editor>().doc.take_net();
    let mut c = world.resource_mut::<Collab>();
    c.base = None;
    let history = std::mem::take(&mut c.history);
    if !changes.is_empty() {
        let same_map = c.phase == Phase::Live || c.doc_epoch == Some(epoch);
        let items = changes.into_iter().map(|(key, before, after)| Item { key, before: after, after: before }).collect();
        rollback_items(world, items, same_map);
        viewer_refusal(world);
    }
    if pushed {
        clear_viewer_history(world, history);
    }
}

/// Keep each touched thing's rows as they were before this network batch. An undo step can span batches.
pub(crate) fn observe_history(world: &mut World) {
    let Some(h) = world.get_resource::<ObjHist>() else { return };
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if ed.doc.net_touched_any() == 0 || !active(world) {
        objhist::observe(world);
        return;
    }
    let mut before = HistoryRows::new();
    let pending = &world.resource::<Collab>().history;
    let mut keep = |key| {
        if !pending.contains_key(&key) {
            before.entry(key).or_insert_with(|| h.things.get(&key).cloned().unwrap_or_default());
        }
    };
    for (key, old) in ed.doc.net_before() {
        match key {
            NetKey::Head(id) | NetKey::Ent(id) => keep(Key::E(*id)),
            NetKey::Solid(id) => {
                keep(Key::S(*id));
                if let crate::doc::NetState::Solid(_, owner) = old
                    && let Some(id) = owner.entity() {
                    keep(Key::E(id));
                }
                if let Some(id) = ed.doc.solid_owner(*id).and_then(|o| o.entity()) { keep(Key::E(id)); }
            }
            _ => {}
        }
    }
    objhist::observe(world);
    let h = world.resource::<ObjHist>();
    before.retain(|key, rows| h.things.get(key).map(Vec::as_slice).unwrap_or_default() != rows.as_slice());
    world.resource_mut::<Collab>().history.extend(before);
}

/// One change of this editor as it goes out: a brush whose text differs only in displacement numbers and side
/// materials goes as those numbers, so another person's stroke on the same ground does not make it stale.
fn net_item(key: NetKey, before: NetState, after: NetState) -> Item {
    if let (NetKey::Solid(id), NetState::Solid(Some(b), ob), NetState::Solid(Some(a), oa)) = (&key, &before, &after) {
        if ob == oa {
            if let Some((cb, ca)) = ground::diff(b, a).filter(|(_, ca)| !ca.is_empty()) {
                return Item { key: NetKey::Ground(*id), before: NetState::Ground(Some(cb)), after: NetState::Ground(Some(ca)) };
            }
        }
    }
    Item { key, before, after }
}

/// The numbers of brush `id` this editor changed that the server has not answered yet, sent or not sent so far.
/// None: a change of the whole brush is on its way, and the server's answer to it settles the brush.
fn my_ground(c: &Collab, doc: &crate::doc::Doc, id: u64) -> Option<BTreeSet<ground::Spot>> {
    if c.sent_keys.contains_key(&NetKey::Solid(id)) {
        return None;
    }
    let mut mine = BTreeSet::new();
    if c.sent_keys.contains_key(&NetKey::Ground(id)) {
        for s in &c.sent {
            for it in s.items.iter().filter(|it| it.key == NetKey::Ground(id)) {
                if let NetState::Ground(Some(cells)) = &it.after {
                    mine.extend(cells.spots());
                }
            }
        }
    }
    if let Some((_, before)) = doc.net_before().find(|(k, _)| **k == NetKey::Solid(id)) {
        let NetState::Solid(Some(b), _) = before else { return None };
        let (_, a) = ground::diff(b, doc.solid(id)?)?;
        mine.extend(a.spots());
    }
    Some(mine)
}

/// Others' ground numbers that came in while this editor's stroke is held go into both ends of the stroke's
/// undo step, away from the places the stroke itself changed: its undo then puts back only its own numbers.
fn take_into_stroke(world: &mut World, came: &[(u64, ground::Cells)]) {
    if came.is_empty() {
        return;
    }
    let Some(sid) = world.get_resource::<crate::sculpt::Stroke>().and_then(|s| s.id) else { return };
    let Some(mut h) = world.get_resource_mut::<editor::History>() else { return };
    let Some(g) = h.undo.last_mut().filter(|g| g.stroke == Some(sid)) else { return };
    for (id, cells) in came {
        for s in g.solids.iter_mut().filter(|s| s.id == *id) {
            let (Some(b), Some(a)) = (s.before.as_deref(), s.after.as_deref()) else { continue };
            let Some((_, own)) = ground::diff(b, a) else { continue };
            let rest = cells.without(&own.spots());
            if let (Ok(nb), Ok(na)) = (ground::apply(b, &rest), ground::apply(a, &rest)) {
                s.before = Some(nb);
                s.after = Some(na);
            }
        }
    }
}

/// What an undo or redo of a ground stroke puts in a brush that others have worked on since: only the numbers
/// the stroke changed go back, theirs stay. None when the step is not a ground stroke or the brush was moved
/// or rebuilt since.
pub fn ground_step(now: &str, before: Option<&str>, after: Option<&str>, redo: bool) -> Option<String> {
    let (cb, ca) = ground::diff(before?, after?)?;
    if ca.is_empty() {
        return None;
    }
    ground::apply(now, if redo { &ca } else { &cb }).ok()
}

/// Asks the server again for things whose state here may be stale (a refused change) once this editor has no
/// change of them on the way; the answer goes in as facts.
fn ask_settled(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let c = world.resource::<Collab>();
    if c.need_facts.is_empty() || c.phase != Phase::Live || c.facts_asked.is_some_and(|t| t.elapsed() < FACTS_AGAIN) {
        return;
    }
    let idle: Vec<NetKey> = c
        .need_facts
        .iter()
        .filter(|k| {
            let ground = match k {
                NetKey::Solid(id) => c.sent_keys.contains_key(&NetKey::Ground(*id)),
                _ => false,
            };
            !ground && !c.sent_keys.contains_key(*k) && !ed.doc.net_touched(k)
        })
        .cloned()
        .collect();
    if idle.is_empty() {
        return;
    }
    let mut c = world.resource_mut::<Collab>();
    c.facts_asked = Some(Instant::now());
    for k in &idle {
        let n = c.facts_tries.entry(k.clone()).or_insert(0);
        *n += 1;
        if *n > FACTS_TRIES {
            crate::wlog!("Онлайн: {k:?} не сходится с сервером после {FACTS_TRIES} запросов, оставлено до новой карты");
            c.need_facts.remove(k);
            c.facts_tries.remove(k);
        }
    }
    let idle: Vec<NetKey> = idle.into_iter().filter(|k| c.need_facts.contains(k)).collect();
    if idle.is_empty() {
        return;
    }
    c.ask_facts(idle.into_iter());
}

/// Sends what changed here since the last time, as one change.
fn flush(world: &mut World, now: bool) {
    if viewer(world) {
        rollback_viewer(world);
        return;
    }
    let stroking = world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some());
    let every = if stroking { STROKE_EVERY } else { FLUSH_EVERY };
    let due = now || world.resource::<Collab>().flushed.elapsed() >= every;
    if !due {
        return;
    }
    world.resource_mut::<Collab>().flushed = Instant::now();
    ask_settled(world);
    if world.get_resource::<Editor>().is_some_and(|e| e.doc.net_touched_any() != 0) { observe_history(world); }
    let Some(mut ed) = world.get_resource_mut::<Editor>() else { return };
    let low = ed.doc.lease_left().is_some_and(|n| n < LEASE_LOW) && !ed.doc.has_lease_next();
    let changes = ed.doc.take_net();
    let mut c = world.resource_mut::<Collab>();
    let history = std::mem::take(&mut c.history);
    if (low || c.awaiting_edit_lease) && !c.lease_asked {
        c.lease_asked = true;
        c.send(&ToServer::Lease);
    }
    if changes.is_empty() {
        c.base = None;
        return;
    }
    let items: Vec<Item> = changes.into_iter().map(|(key, before, after)| net_item(key, before, after)).collect();
    let op = c.next_op;
    c.next_op += 1;
    for it in &items {
        *c.sent_keys.entry(it.key.clone()).or_default() += 1;
        if let Some(id) = it.key.held_id() {
            c.mine.insert(id);
        }
    }
    let base = c.base.take().unwrap_or(c.seq);
    c.send(&ToServer::Op { op, items: items.clone(), base, strict_base: false });
    c.sent.push_back(Sent { op, items, base, strict_base: false, strict_history: None, history });
    // the steps made since the last change went out are this one's
    if let Some(mut h) = world.get_resource_mut::<editor::History>() {
        for g in h.undo.iter_mut().rev() {
            if g.net_op.is_some() {
                break;
            }
            g.net_op = Some(op);
        }
    }
}

/// Selected things are held: others see them as taken and cannot change them.
fn watch_holds(world: &mut World) {
    if viewer(world) {
        return;
    }
    let mut now: BTreeSet<u64> = world.resource::<Selection>().ids.clone();
    if let Some(b) = world.get_resource::<crate::brushes::BrushSel>() {
        now.extend(b.ids.iter().copied());
        // a house taken with what is in it moves those too
        if b.take_along {
            now.extend(b.carried.iter().copied());
        }
    }
    let mut c = world.resource_mut::<Collab>();
    if now != c.my_holds {
        c.send(&ToServer::Hold { ids: now.iter().copied().collect() });
        c.my_holds = now;
    }
}

/// Things someone else holds leave this editor's selection, with a word why.
fn drop_held_from_selection(world: &mut World) {
    if viewer(world) {
        return;
    }
    let held: Vec<(u64, u32)> = {
        let c = world.resource::<Collab>();
        let sel = world.resource::<Selection>();
        let mut v: Vec<(u64, u32)> = sel.ids.iter().filter_map(|i| c.holds.get(i).map(|p| (*i, *p))).collect();
        if let Some(b) = world.get_resource::<crate::brushes::BrushSel>() {
            v.extend(b.ids.iter().filter_map(|i| c.holds.get(i).map(|p| (*i, *p))));
        }
        v
    };
    if held.is_empty() {
        return;
    }
    {
        let mut sel = world.resource_mut::<Selection>();
        for (i, _) in &held {
            sel.ids.remove(i);
        }
    }
    if let Some(mut b) = world.get_resource_mut::<crate::brushes::BrushSel>() {
        for (i, _) in &held {
            b.ids.remove(i);
        }
    }
    let names: BTreeSet<String> = {
        let c = world.resource::<Collab>();
        held.iter().map(|(_, p)| c.name_of(*p)).collect()
    };
    let left = selection_set(world);
    let mut c = world.resource_mut::<Collab>();
    c.taken_out = Some((held.iter().map(|(i, _)| *i).collect(), left));
    c.note(format!("занято: {}", names.into_iter().collect::<Vec<_>>().join(", ")));
}

fn selection_set(world: &World) -> BTreeSet<u64> {
    let mut s: BTreeSet<u64> = world.get_resource::<Selection>().map(|s| s.ids.clone()).unwrap_or_default();
    if let Some(b) = world.get_resource::<crate::brushes::BrushSel>() {
        s.extend(b.ids.iter().copied());
    }
    s
}

/// Things and blocks someone else holds that the last refusal took out of the selection, while the selection
/// is still what that refusal left. Copying them changes nothing of theirs, so Copy takes them too.
pub fn held_copy(world: &World) -> Option<(Vec<u64>, Vec<u64>)> {
    let c = world.get_resource::<Collab>()?;
    let (ids, left) = c.taken_out.as_ref()?;
    if !on_current_shared_doc(world) || c.phase != Phase::Live || selection_set(world) != *left {
        return None;
    }
    let doc = &world.get_resource::<Editor>()?.doc;
    let held = ids.iter().copied().filter(|i| c.holds.contains_key(i));
    let (points, blocks): (Vec<u64>, Vec<u64>) = held.filter(|i| doc.is_point(*i) || doc.solid(*i).is_some()).partition(|i| doc.is_point(*i));
    (!points.is_empty() || !blocks.is_empty()).then_some((points, blocks))
}

/// Who holds the things the last refusal took out, for a word when Copy finds nothing to take.
pub fn refused_names(world: &World) -> Vec<String> {
    let Some(c) = world.get_resource::<Collab>() else { return Vec::new() };
    let Some((ids, _)) = c.taken_out.as_ref().filter(|_| on_current_shared_doc(world)) else { return Vec::new() };
    let names: BTreeSet<String> = ids.iter().filter_map(|i| c.holds.get(i)).map(|p| c.name_of(*p)).collect();
    names.into_iter().collect()
}

fn watch_look(world: &mut World) {
    if world.resource::<Collab>().looked.0.elapsed() < LOOK_EVERY {
        return;
    }
    let Some((_, tf)) = crate::actions::main_cam_pub(world) else { return };
    let cj = crate::actions::camera_json(&tf, world.resource::<crate::CamCtl>());
    let pos: [f32; 3] = serde_json::from_value(cj["pos"].clone()).unwrap_or_default();
    let ang: [f32; 2] = serde_json::from_value(cj["ang"].clone()).unwrap_or_default();
    let mut c = world.resource_mut::<Collab>();
    c.looked.0 = Instant::now();
    let moved = c.looked.1.is_none_or(|(p, a)| (0..3).any(|k| (p[k] - pos[k]).abs() > 2.0) || (0..2).any(|k| (a[k] - ang[k]).abs() > 1.0));
    if moved || c.look_sent.elapsed() >= LOOK_AGAIN {
        c.looked.1 = Some((pos, ang));
        c.look_sent = Instant::now();
        c.send(&ToServer::Look { pos, ang });
    }
}

fn watch_moving(world: &mut World) {
    let m = crate::ui::handles::moving(world).filter(|m| m.finite());
    let mut c = world.resource_mut::<Collab>();
    if c.my_holds.is_empty() && !c.moved.1 {
        return;
    }
    match m {
        Some(m) if c.moved.0.elapsed() >= MOVE_EVERY => {
            c.moved = (Instant::now(), true);
            c.send(&ToServer::Moving { m: Some(m) });
        }
        None if c.moved.1 => {
            c.moved = (Instant::now(), false);
            c.send(&ToServer::Moving { m: None });
        }
        _ => {}
    }
}

/// The box of a thing as drawn: point things by their picking box, blocks by their bounds.
fn thing_box(ents: Option<&editor::Ents>, brushes: Option<&crate::brushes::Brushes>, id: u64) -> Option<Transform> {
    if let Some(pi) = ents.and_then(|e| e.pick.get(&id)) {
        let ctr = (pi.local_min + pi.local_max) * 0.5;
        let size = (pi.local_max - pi.local_min).max(Vec3::splat(1.0)) * 1.08;
        let m = pi.world_from_local * Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, ctr);
        return Some(Transform::from_matrix(m));
    }
    let i = brushes.and_then(|b| b.info.get(&id))?;
    let lo = Vec3::from_array(crate::scene::to_bevy32([i.geo.lo[0] as f32, i.geo.lo[1] as f32, i.geo.lo[2] as f32]));
    let hi = Vec3::from_array(crate::scene::to_bevy32([i.geo.hi[0] as f32, i.geo.hi[1] as f32, i.geo.hi[2] as f32]));
    let (a, b) = (lo.min(hi), lo.max(hi));
    Some(Transform::from_translation((a + b) * 0.5).with_scale((b - a).max(Vec3::splat(1.0)) + Vec3::splat(2.0)))
}

/// Where to say «занято: Имя»: the middle of what each of the others holds, shown where their drag has it.
pub fn held_spots(world: &World) -> Vec<(Vec3, String, [u8; 3])> {
    let c = world.resource::<Collab>();
    if c.away() || c.phase != Phase::Live || c.holds.is_empty() {
        return Vec::new();
    }
    let ents = world.get_resource::<editor::Ents>();
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let mut sum: BTreeMap<u32, (Vec3, Vec3)> = BTreeMap::new();
    for (p, pv) in &c.peers {
        for id in &pv.shown {
            let Some(tf) = thing_box(ents, brushes, *id) else { continue };
            let e = sum.entry(*p).or_insert((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)));
            let h = tf.scale * 0.5;
            e.0 = e.0.min(tf.translation - h);
            e.1 = e.1.max(tf.translation + h);
        }
    }
    sum.into_iter()
        .filter_map(|(p, (lo, hi))| {
            let pv = c.peers.get(&p)?;
            let mut at = Vec3::new((lo.x + hi.x) * 0.5, hi.y, (lo.z + hi.z) * 0.5);
            if let Some(g) = pv.moving.as_ref().filter(|(_, t)| t.elapsed() < MOVE_STALE).map(|(m, _)| ghost(m)) {
                at = g.transform_point(at);
            }
            Some((at, pv.peer.name.clone(), pv.peer.color))
        })
        .collect()
}

/// How a drag moves what it holds: turned about the pivot, then shifted.
fn ghost(m: &proto::Moving) -> Transform {
    let pivot = Vec3::from_array(m.pivot);
    let axis = Vec3::from_array(m.axis);
    let turn = if axis.length_squared() > 0.25 && m.angle != 0.0 { Quat::from_axis_angle(axis.normalize(), m.angle) } else { Quat::IDENTITY };
    Transform::from_translation(pivot + Vec3::from_array(m.t)) * Transform::from_rotation(turn) * Transform::from_translation(-pivot)
}

fn color(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

/// Where the others are (a ball with a line where it looks, unless their head stands there) and what they
/// hold, in their colours.
fn draw_others(mut gizmos: Gizmos, c: Res<Collab>, ents: Option<Res<editor::Ents>>, brushes: Option<Res<crate::brushes::Brushes>>, heads: Option<Res<super::heads::Heads>>) {
    if c.away() || (c.phase != Phase::Live && c.phase != Phase::Lost) {
        return;
    }
    for p in c.peers.values() {
        let col = color(p.peer.color);
        if heads.as_ref().is_some_and(|h| h.shows(p.peer.id)) {
            continue;
        }
        if let Some((pos, ang)) = p.look {
            let at = Vec3::from_array(crate::scene::to_bevy32(pos));
            let d = crate::scene::view_dir(ang[0], ang[1]);
            gizmos.sphere(Isometry3d::from_translation(at), 12.0, col);
            gizmos.line(at, at + d * 80.0, col);
        }
    }
    for pv in c.peers.values() {
        let col = color(pv.peer.color);
        // where their drag has it now: a light copy of the frame
        let g = pv.moving.as_ref().filter(|(_, t)| t.elapsed() < MOVE_STALE).map(|(m, _)| ghost(m));
        for id in &pv.shown {
            let Some(tf) = thing_box(ents.as_deref(), brushes.as_deref(), *id) else { continue };
            gizmos.cube(tf, col);
            if let Some(g) = g {
                gizmos.cube(g * tf, col.with_alpha(0.45));
            }
        }
    }
}

#[cfg(test)]
pub(super) fn test_link(w: &mut World) -> Receiver<Vec<u8>> {
    test_link_duplex(w).0
}

#[cfg(test)]
pub(crate) fn test_on_msg(w: &mut World, m: ToClient) {
    on_msg(w, m);
}

#[cfg(test)]
pub(crate) fn test_waiting_len(w: &World) -> usize {
    w.resource::<Collab>().waiting.len()
}

#[cfg(test)]
fn test_link_duplex(w: &mut World) -> (Receiver<Vec<u8>>, Sender<In>) {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (tx, out) = mpsc::channel();
    let (in_tx, rx) = mpsc::channel();
    w.resource_mut::<Collab>().link = Some(Link { stream, tx, rx: Mutex::new(rx) });
    (out, in_tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_in_a_room_names_it_alike_whatever_address_or_spelling_of_the_code() {
        let room = |addr: &str, code: &str| Collab { addr: addr.into(), code: code.into(), line: "1a2b3c4d".into(), map_name: "together".into(), ..Default::default() };
        let a = room("127.0.0.1:42120", "KQ7M3XPA").server_key();
        assert_eq!(a, room("192.168.1.5:42120", "kq7m-3xpa").server_key());
        assert_eq!(a, "1a2b3c4d");
        // the room code is a secret: it never goes into what faces are dealt by
        assert!(!a.to_lowercase().contains("kq7m"));
        let tls = Collab { fingerprint: Some("AB:12:cd".into()), ..room("x", "") };
        assert_eq!(tls.server_key(), "ab12cd");
        assert_eq!(Collab { server_name: "Дача".into(), ..Default::default() }.server_key(), "Дача");
        assert_eq!(Collab { map_name: "together".into(), ..Default::default() }.server_key(), "together");
        let face = |c: &Collab, name: &str| crate::collab::heads::pick(name, &c.server_key(), 20);
        assert_eq!(face(&room("127.0.0.1:1", "KQ7M3XPA"), "Аня"), face(&room("10.0.0.2:1", "KQ7M-3XPA"), "  аня "));
    }

    #[test]
    fn fingerprints_for_comparison() {
        let fp = "0123456789abcdef0123456789abcdef".repeat(2);
        let group = "0123 4567 89AB CDEF";
        assert_eq!(fingerprint_words(&fp), ([group; 4].join(" "), group.into()));
        assert_eq!(server_addr(" Example.Org ").unwrap(), "example.org:41414");
        assert_eq!(server_addr("[::1]:1234").unwrap(), "[::1]:1234");
        assert_eq!(server_addr("::1").unwrap(), "[::1]:41414");
    }

    #[test]
    fn server_requests_use_the_control_port_envelope() {
        for mut fields in [
            json!({"op":"server","addr":"localhost","user":"Ян","password":"пример"}),
            json!({"op":"trust","yes":true}), json!({"op":"journal"}), json!({"op":"people"}),
            json!({"op":"admin","act":{"a":"invite","role":"viewer"}}),
            json!({"op":"password","old":"пример","new":"пароль"}),
            json!({"op":"upload","path":"дом.vmf"}), json!({"op":"upload_open"}),
        ] {
            fields["cmd"] = json!("collab");
            assert!(matches!(serde_json::from_value(fields), Ok(crate::actions::Action::Collab(_))));
        }
    }

    #[test]
    fn saved_servers_keep_twelve_recent_addresses() {
        let mut set: Settings = serde_json::from_str("{}").unwrap();
        assert!(set.servers.is_empty());
        let old: Settings = serde_json::from_value(json!({"fps_limit": 45, "servers": [{"addr": "old:41414"}]})).unwrap();
        assert_eq!(old.fps_limit, 45);
        assert_eq!(old.servers[0], SavedServer { addr: "old:41414".into(), ..Default::default() });
        for last in (0..15).rev() {
            set.remember_server(SavedServer { addr: format!("server{last}:41414"), last, user: "Анна".into(), server_name: String::new(), fingerprint: String::new() });
        }
        assert_eq!(set.servers.len(), 12);
        assert_eq!(set.servers.last().unwrap().last, 3);
        let mut again = set.servers[8].clone();
        again.last = 16;
        again.fingerprint = "ab".repeat(32);
        set.remember_server(again.clone());
        assert_eq!(set.servers[0], again);
        assert_eq!(set.servers.iter().filter(|s| s.addr == again.addr).count(), 1);
        assert_eq!(set.servers.len(), 12);
    }

    #[test]
    fn sanitizes_unicode_by_character() {
        assert_eq!(sanitize("Ж\r\nя\u{7f}\0\u{202e}🚪z", 3), "Жя🚪");
        assert_eq!(sanitize("имя", 0), "");
    }

    #[test]
    fn live_journal_respects_the_page_filter_and_confirmed_sequence() {
        let mut world = World::new();
        let mut c = Collab { mode: Mode::Accounts, name: "Ирина".into(), ..Default::default() };
        let item = Item { key: NetKey::Ent(84), before: crate::doc::NetState::Ent(None), after: crate::doc::NetState::Ent(None) };
        c.sent.push_back(Sent { op: 3, base: 0, strict_base: false, strict_history: None, items: vec![item.clone()], history: Default::default() });
        world.insert_resource(c);
        ack(&mut world, 3, 1);
        ack(&mut world, 3, 1);
        let change = ToClient::Applied { seq: 2, by: 5, user: "Ян\n".into(), at: 100, items: vec![item.clone()] };
        on_msg(&mut world, change);
        let journal = &status(&world)["journal"]["entries"];
        assert_eq!(journal.as_array().unwrap().len(), 2);
        assert_eq!(journal[0]["user"], "Ян");
        assert_eq!(journal[0]["at"], 100);
        assert_eq!(journal[0]["things"][0]["id"], 84);
        assert_eq!(journal[1]["user"], "Ирина");
        assert_eq!(world.resource::<Collab>().journal.replies, 0);

        world.resource_mut::<Collab>().journal_requests.push_back((None, Some("Ян".into()), None));
        on_msg(&mut world, ToClient::Journal { entries: vec![], more: false });
        on_msg(&mut world, ToClient::Applied { seq: 3, by: 5, user: "Ян".into(), at: 101, items: vec![item] });
        let j = &world.resource::<Collab>().journal;
        assert_eq!(j.asked.1.as_deref(), Some("Ян"));
        assert!(j.entries.is_empty());
        assert_eq!(j.replies, 1);
    }

    fn editor_of(doc: crate::doc::Doc) -> Editor {
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        Editor {
            doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0, touched: Default::default(),
            found: Default::default(),
        }
    }

    fn world_with_map(map: &str) -> World {
        let doc = crate::doc::Doc::from_text("map.vmf".into(), map.into()).unwrap();
        let mut world = World::new();
        world.insert_resource(editor_of(doc));
        world.init_resource::<Collab>();
        world
    }

    fn live_editor(map: &str) -> World {
        let mut w = world_with_map(map);
        w.init_resource::<Selection>();
        w.init_resource::<editor::Ents>();
        w.init_resource::<editor::ViewState>();
        w.init_resource::<editor::History>();
        w.init_resource::<crate::objhist::ObjHist>();
        w.resource_mut::<Editor>().doc.track_net(true);
        let mut c = w.resource_mut::<Collab>();
        c.phase = Phase::Live;
        c.me = Some(Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Editor });
        w
    }

    fn test_paths(w: &mut World) {
        w.insert_resource(crate::AppPaths(crate::scene::Paths {
            map_name: "rh_test_working".into(), vmf: PathBuf::new(), mount_cfg: PathBuf::new(),
            gmod: PathBuf::new(), python: PathBuf::new(), palette_tools: PathBuf::new(),
        }));
    }

    #[test]
    fn cancelled_brush_drag_keeps_peer_move_and_deletion() {
        use crate::{brushes, scene};
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"info_target\"\n}\n");
        test_paths(&mut w);
        w.init_resource::<Settings>();
        w.init_resource::<brushes::BrushSel>();
        brushes::install(&mut w, scene::BrushSet { ctx: Default::default(), pieces: vec![], static_tris: vec![], geo: vec![] });
        w.resource_mut::<brushes::BrushSel>().carried = vec![2, 3];
        for id in [2, 3] {
            let kind = editor::kind_of(w.resource::<Editor>().doc.get(id).unwrap());
            let root = w.spawn((kind, Transform::IDENTITY)).id();
            w.resource_mut::<editor::Ents>().roots.insert(id, root);
        }
        brushes::drag_begin(&mut w);
        let doc = &w.resource::<Editor>().doc;
        let key = NetKey::Ent(2);
        let mut moved = doc.get(2).unwrap().clone();
        moved.set("origin", "12 34 56");
        let pose = editor::ent_transform(&moved);
        let remote = [
            Item { before: doc.net_state(&key), key, after: crate::doc::NetState::Ent(Some(moved)) },
            Item { before: doc.net_state(&NetKey::Ent(3)), key: NetKey::Ent(3), after: crate::doc::NetState::Ent(None) },
        ];
        apply_remote(&mut w, &remote, 2, "Б", 1);
        brushes::drag_apply(&mut w, Vec3::ZERO, Quat::IDENTITY, Vec3::Y);
        brushes::drag_end(&mut w, Vec3::ZERO, Quat::IDENTITY, Vec3::Y, false);
        let roots = &w.resource::<editor::Ents>().roots;
        assert_eq!(w.get::<Transform>(roots[&2]), Some(&pose));
        assert!(!roots.contains_key(&3));
    }

    #[test]
    fn demotion_keeps_only_the_accepted_object_edit() {
        for (sent, stroke) in [(false, None), (true, None), (true, Some(7))] {
            let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\n");
            let edit = |w: &mut World, name: &str| {
                let mut ent = w.resource::<Editor>().doc.get(2).unwrap().clone();
                ent.set("targetname", name);
                editor::apply_stroke(w, "Имя", vec![(2, Some(ent))], stroke).unwrap();
            };
            edit(&mut w, "accepted");
            flush(&mut w, true);
            let key = Key::E(2);
            let accepted = w.resource::<ObjHist>().things[&key].clone();
            assert_eq!(accepted.len(), 1);
            edit(&mut w, "pending");
            observe_history(&mut w);
            let pending = w.resource::<ObjHist>().things[&key].last().unwrap();
            assert_ne!(pending.h, accepted[0].h);
            if sent { flush(&mut w, true); }
            on_msg(&mut w, ToClient::Ack { op: 1, seq: 1 });
            on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
            observe_history(&mut w);
            let doc = &w.resource::<Editor>().doc;
            let h = w.resource::<ObjHist>();
            assert_eq!(doc.get(2).unwrap().get("targetname"), Some("accepted"));
            assert_eq!(h.things[&key], accepted);
            assert_eq!(h.states(doc, key), [objhist::state(doc, key)]);
        }
    }

    #[test]
    fn only_my_demotion_clears_map_undo_and_redo() {
        use crate::actions::{Action, Actions, run_now};
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\n");
        w.init_resource::<crate::drop::Dropping>();
        w.init_resource::<crate::hidden::HideSteps>();
        w.insert_resource(Actions::new(Duration::ZERO));
        editor::apply_world_key(&mut w, "Небо", "skyname", "one".into()).unwrap();
        editor::apply_world_key(&mut w, "Небо", "skyname", "two".into()).unwrap();
        on_msg(&mut w, ToClient::Role { peer: 2, role: Role::Viewer });
        assert!(editor::undo(&mut w, false).is_some());
        assert!(editor::undo(&mut w, true).is_some());
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("two"));
        assert!(editor::undo(&mut w, false).is_some());
        flush(&mut w, true);
        ack(&mut w, 1, 1);
        let h = w.resource::<editor::History>();
        assert_eq!((h.undo.len(), h.redo.len()), (1, 1));
        run_now(&mut w, Action::Hide { ids: Some(vec![2]) });
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
        let h = w.resource::<editor::History>();
        assert!(h.undo.is_empty() && h.redo.is_empty());
        assert!(editor::undo(&mut w, false).is_none());
        assert!(w.resource::<editor::ViewState>().hidden.contains(&2));
        run_now(&mut w, Action::Undo);
        assert!(!w.resource::<editor::ViewState>().hidden.contains(&2));
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Editor });
        assert!(editor::undo(&mut w, false).is_none() && editor::undo(&mut w, true).is_none());
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("one"));
    }

    #[test]
    fn joining_as_a_viewer_preserves_undo_until_the_server_map_opens() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        let you = Peer { role: Role::Viewer, ..w.resource_mut::<Collab>().me.take().unwrap() };
        w.resource_mut::<Collab>().phase = Phase::Off;
        w.resource_mut::<Editor>().doc.track_net(false);
        editor::apply_world_key(&mut w, "Небо", "skyname", "local".into()).unwrap();
        w.resource_mut::<Collab>().phase = Phase::Hello;
        on_msg(&mut w, ToClient::Welcome {
            you, line: "map".into(), seq: 0, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![], caught_up: None, caps: proto::Caps::default(),
        });
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("local"));
    }

    #[test]
    fn viewer_rollback_clears_history_only_after_a_refused_step() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\n");
        let mut accepted = w.resource::<Editor>().doc.get(2).unwrap().clone();
        accepted.set("targetname", "accepted");
        editor::apply(&mut w, "Имя", vec![(2, Some(accepted))]).unwrap();
        flush(&mut w, true);
        ack(&mut w, 1, 1);
        let key = Key::E(2);
        let rows = w.resource::<ObjHist>().things[&key].clone();
        w.resource_mut::<Collab>().role = Role::Viewer;
        enter_viewer(&mut w, true, false);

        let before = w.resource::<Editor>().doc.get(2).cloned();
        for pushed in [false, true] {
            let mut ent = before.clone().unwrap();
            ent.set("targetname", "refused");
            w.resource_mut::<Editor>().doc.put(2, Some(ent.clone())).unwrap();
            if pushed {
                let change = editor::Change { id: 2, before: before.clone(), after: Some(ent) };
                w.resource_mut::<editor::History>().undo.push(editor::Group {
                    label: "Имя".into(), changes: vec![change], ..Default::default()
                });
                observe_history(&mut w);
                assert_ne!(w.resource::<ObjHist>().things[&key], rows);
            }
            rollback_viewer(&mut w);
            observe_history(&mut w);
            assert_eq!(w.resource::<Editor>().doc.get(2), before.as_ref());
            assert_eq!(w.resource::<ObjHist>().things[&key], rows);
            let h = w.resource::<editor::History>();
            assert_eq!(h.undo.len(), usize::from(!pushed));
            assert!(h.redo.is_empty());
        }
    }

    #[test]
    fn promoted_editor_can_move_an_existing_thing_before_getting_ids() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\n");
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Editor });
        let mut ent = w.resource::<Editor>().doc.get(2).unwrap().clone();
        ent.set("origin", "30 0 0");
        editor::apply(&mut w, "Переместить", vec![(2, Some(ent.clone()))]).unwrap();
        assert_eq!(editor::apply(&mut w, "Добавить", vec![(3, Some(ent.clone()))]).unwrap_err(), WAIT_IDS);
        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent[0].items[0].key, NetKey::Ent(2));
        assert_eq!(w.resource::<Collab>().viewer_refused, 0);
        on_msg(&mut w, ToClient::Lease { range: [100, 140] });
        let id = w.resource_mut::<Editor>().doc.alloc_id();
        assert_eq!(id, 100);
        editor::apply(&mut w, "Добавить", vec![(id, Some(ent))]).unwrap();
    }

    #[test]
    fn only_a_pending_server_open_can_use_the_cache() {
        use crate::{actions::Action, app::AppReq};
        let path = PathBuf::from("shared.vmf");
        let recent = Action::App(AppReq::Open { path: path.clone(), force: true });
        let server = Action::App(AppReq::OpenShared { path: path.clone() });
        let mut w = World::new();
        w.insert_resource(Collab { role: Role::Viewer, phase: Phase::Loading, cache: Some(path), ..Default::default() });
        assert!(!is_shared_copy(&w, &recent));
        assert!(is_shared_copy(&w, &server));
        w.resource_mut::<Collab>().phase = Phase::Live;
        assert!(!is_shared_copy(&w, &recent));
        assert!(!is_shared_copy(&w, &server));
    }

    #[test]
    fn a_viewer_may_not_hang_mirrors_and_screens_or_make_own_textures() {
        use crate::actions::Action;
        use crate::content::AssetsReq as A;
        use crate::gameobj::GameReq as G;
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n}\n");
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Live;
            c.role = Role::Viewer;
        }
        let at = [0.0; 3];
        for g in [
            G::Mirror { at, normal: [1.0, 0.0, 0.0], w: None, h: None },
            G::MirrorSize { brush: 2, w: 64.0, h: 64.0 },
            G::Screen { at, normal: [1.0, 0.0, 0.0], w: None },
            G::ScreenCamera { brush: 2, at, normal: [0.0, 0.0, 1.0] },
            G::CameraHere { camera: 3 },
            G::CameraFov { camera: 3, fov: 60.0 },
            G::ScreenSize { brush: 2, w: 80.0 },
            G::ScreenMaterial { brush: 2, material: "x".into() },
            G::ScreenOneCamera { brush: 2 },
            G::ScreenAskCamera { brush: 2 },
        ] {
            assert!(viewer_action(&w, &Action::Game(g.clone())), "{g:?}");
        }
        for g in [G::Mirrors, G::Screens, G::CameraLook { camera: 3 }, G::ScreenSelect { brush: 2 }] {
            assert!(!viewer_action(&w, &Action::Game(g.clone())), "{g:?}");
        }
        for a in [A::Import { paths: vec![] }, A::Create { id: None }, A::EditOwn { material: "m".into() }, A::CopyStock { material: "m".into() }, A::Remove { rel: "r".into(), root: None }, A::ArchiveMine { material: "m".into(), archived: true }, A::DeleteMine { material: "m".into() }, A::Windows { take: false }, A::PackWorkshop { on: true }] {
            assert!(viewer_action(&w, &Action::Assets(a.clone())), "{a:?}");
        }
        for a in [A::State, A::Packs, A::Reveal { rel: None }] {
            assert!(!viewer_action(&w, &Action::Assets(a.clone())), "{a:?}");
        }
    }

    #[test]
    fn refused_optimisation_keeps_the_next_id() {
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n}\n");
        let mut c = w.resource_mut::<Collab>();
        c.phase = Phase::Live;
        c.role = Role::Viewer;
        let next = w.resource::<Editor>().doc.peek_id();
        assert_eq!(crate::opt::fix::apply(&mut w, &[10]).unwrap_err(), VIEWER_TEXT);
        assert_eq!(w.resource::<Editor>().doc.peek_id(), next);
    }

    #[test]
    fn viewer_rollback_requests_the_peer_state_skipped_during_a_local_edit() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
        let out = test_link(&mut w);
        let key = NetKey::World("skyname".into());
        let state = crate::doc::NetState::World(Some("peer".into()));
        let before = w.resource::<Editor>().doc.net_state(&key);
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("local".into())).unwrap();
        apply_remote(&mut w, &[Item { key: key.clone(), before: before.clone(), after: state.clone() }], 2, "Б", 1);
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("local"));
        flush(&mut w, false);
        assert_eq!(w.resource::<Editor>().doc.net_state(&key), before);
        let frame = proto::read_frame::<ToServer>(&mut out.try_recv().unwrap().as_slice(), proto::MAX_FRAME_UP).unwrap();
        assert!(matches!(frame, Frame::Msg(ToServer::Facts { keys }) if keys == [key.clone()]));
        assert!(w.resource::<Collab>().need_facts.contains(&key));
        on_msg(&mut w, ToClient::Facts { facts: vec![Fact { key: key.clone(), state: state.clone() }] });
        assert_eq!(w.resource::<Editor>().doc.net_state(&key), state);
        assert!(w.resource::<Collab>().need_facts.is_empty());
    }

    #[test]
    fn late_admin_replies_cannot_answer_the_next_action() {
        let mut w = World::new();
        w.insert_resource(Collab { mode: Mode::Accounts, phase: Phase::NoMap, role: Role::Owner, ..Default::default() });
        let _out = test_link(&mut w);
        let invite = || AdminAct::Invite { role: Role::Editor };
        let (old, closed) = mpsc::channel();
        admin_action(&mut w, invite(), Some(old)).unwrap();
        drop(closed);
        let (current, reply) = mpsc::channel();
        admin_action(&mut w, invite(), Some(current)).unwrap();
        on_msg(&mut w, ToClient::AdminDone { ok: true, text: "Первый".into(), invite: Some("OLD".into()) });
        assert!(matches!(reply.try_recv(), Err(mpsc::TryRecvError::Empty)));
        on_msg(&mut w, ToClient::AdminDone { ok: true, text: "Второй".into(), invite: Some("NEW".into()) });
        assert_eq!(reply.try_recv().unwrap(), (true, "Второй".into()));
        let codes = &w.resource::<Collab>().admin_codes;
        assert_eq!(codes[0], ("Первый".into(), "OLD".into()));
        assert_eq!(codes[1], ("Второй".into(), "NEW".into()));
        assert!(status(&w)["admin_done"].get("invite").is_none());
    }

    const GROUND_MAP: &str = "world\n{\n\t\"id\" \"1\"\n\tsolid\n\t{\n\t\t\"id\" \"7\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t\t\"plane\" \"(0 0 0) (0 64 0) (64 64 0)\"\n\t\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\tdistances\n\t\t\t\t{\n\t\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\t\"row1\" \"0 0 0 0 0\"\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    /// The brush text with one row line changed.
    fn rows(t: &str, from: &str, to: &str) -> String {
        let r = t.replacen(&format!("\"{from}\""), &format!("\"{to}\""), 1);
        assert_ne!(r, t);
        r
    }

    fn ground_item(t: &str, after: &str) -> Item {
        let (b, a) = ground::diff(t, after).unwrap();
        Item { key: NetKey::Ground(7), before: NetState::Ground(Some(b)), after: NetState::Ground(Some(a)) }
    }

    fn ops(out: &Receiver<Vec<u8>>) -> Vec<ToServer> {
        out.try_iter().filter_map(|b| match proto::read_frame::<ToServer>(&mut b.as_slice(), proto::MAX_FRAME_UP).ok()? {
            Frame::Msg(m) => Some(m),
            _ => None,
        }).collect()
    }

    fn sent_ground(m: &ToServer) -> Option<ground::Cells> {
        let ToServer::Op { items, .. } = m else { return None };
        items.iter().find_map(|it| match &it.after {
            NetState::Ground(Some(c)) => Some(c.clone()),
            _ => None,
        })
    }

    #[test]
    fn others_ground_numbers_do_not_go_out_as_mine() {
        // A sends row0 = 1, then row0 = 2; B, between them, changes another place of the same piece
        let mut w = live_editor(GROUND_MAP);
        let out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let mine = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(mine.clone())).unwrap();
        let a1 = ground_item(&t0, &rows(&t0, "row0\" \"0 0 0 0 0", "row0\" \"1 0 0 0 0"));
        on_msg(&mut w, ToClient::Applied { seq: 2, by: 2, items: vec![a1], user: "А".into(), at: 1 });
        flush(&mut w, true);
        let sent: Vec<_> = ops(&out).iter().filter_map(sent_ground).collect();
        assert_eq!(sent.len(), 1);
        let spots = sent[0].spots();
        assert!(spots.iter().all(|s| s.2 == 1), "B sends only its own row: {spots:?}");
        let t1 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        assert!(t1.contains("\"row0\" \"1 0 0 0 0\"") && t1.contains("\"row1\" \"0 0 0 0 5\""), "{t1}");
        // A's second number lands after B's batch on the server and in B
        let a2 = ground_item(&t0, &rows(&t0, "row0\" \"0 0 0 0 0", "row0\" \"2 0 0 0 0"));
        on_msg(&mut w, ToClient::Applied { seq: 4, by: 2, items: vec![a2], user: "А".into(), at: 1 });
        assert!(w.resource::<Editor>().doc.solid(7).unwrap().contains("\"row0\" \"2 0 0 0 0\""));
    }

    #[test]
    fn undo_of_a_held_stroke_keeps_others_numbers() {
        let mut w = live_editor(GROUND_MAP);
        let _out = test_link(&mut w);
        w.init_resource::<crate::sculpt::Stroke>();
        w.resource_mut::<crate::sculpt::Stroke>().id = Some(3);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let dab1 = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(dab1.clone())).unwrap();
        w.resource_mut::<editor::History>().undo.push(editor::Group {
            label: "Лепить".into(),
            solids: vec![editor::SolidChange { id: 7, before: Some(t0.clone()), after: Some(dab1), owner: crate::doc::SolidOwner::World }],
            stroke: Some(3),
            ..Default::default()
        });
        // A's number comes in while the stroke is held, then the next dab writes the whole text as the step's end
        let a = ground_item(&t0, &rows(&t0, "row0\" \"0 0 0 0 0", "row0\" \"1 0 0 0 0"));
        on_msg(&mut w, ToClient::Applied { seq: 2, by: 2, items: vec![a], user: "А".into(), at: 1 });
        let now = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let dab2 = rows(&now, "row1\" \"0 0 0 0 5", "row1\" \"0 0 0 6 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(dab2.clone())).unwrap();
        let g = w.resource_mut::<editor::History>().undo[0].solids[0].clone();
        let after = editor::SolidChange { after: Some(dab2.clone()), ..g };
        let undone = ground_step(&dab2, after.before.as_deref(), after.after.as_deref(), false).unwrap();
        assert!(undone.contains("\"row0\" \"1 0 0 0 0\""), "A's number stays: {undone}");
        assert!(undone.contains("\"row1\" \"0 0 0 0 0\""), "B's stroke goes: {undone}");
    }

    #[test]
    fn a_refused_ground_batch_is_asked_again_once_nothing_is_on_the_way() {
        let mut w = live_editor(GROUND_MAP);
        let out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let first = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(first.clone())).unwrap();
        flush(&mut w, true);
        let op1 = w.resource::<Collab>().sent.back().unwrap().op;
        // the stroke goes on while the first batch is refused: the facts that come with it are skipped
        let second = rows(&first, "row1\" \"0 0 0 0 5", "row1\" \"0 0 0 7 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(second)).unwrap();
        let fact = Fact { key: NetKey::Solid(7), state: NetState::Solid(Some(t0.clone()), crate::doc::SolidOwner::World) };
        on_msg(&mut w, ToClient::Reject { op: op1, why: "bad".into(), text: "нет".into(), facts: vec![fact.clone()] });
        assert!(w.resource::<Editor>().doc.solid(7).unwrap().contains("0 0 0 7 5"));
        flush(&mut w, true);
        let op2 = w.resource::<Collab>().sent.back().unwrap().op;
        on_msg(&mut w, ToClient::Ack { op: op2, seq: 3 });
        let _ = ops(&out);
        w.resource_mut::<Collab>().flushed = Instant::now() - FLUSH_EVERY;
        flush(&mut w, false);
        let asked = ops(&out);
        assert!(asked.iter().any(|m| matches!(m, ToServer::Facts { keys } if keys.contains(&NetKey::Solid(7)))), "the brush is asked again");
        on_msg(&mut w, ToClient::Facts { facts: vec![fact] });
        assert_eq!(w.resource::<Editor>().doc.solid(7).unwrap(), t0);
        assert!(w.resource::<Collab>().need_facts.is_empty());
    }

    #[test]
    fn a_refused_change_leaves_no_step_to_undo() {
        let mut w = live_editor(GROUND_MAP);
        let _out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let mine = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        let step = |a: &str, b: &str| editor::Group {
            label: "Дорога".into(),
            solids: vec![editor::SolidChange { id: 7, before: Some(a.to_string()), after: Some(b.to_string()), owner: crate::doc::SolidOwner::World }],
            ..Default::default()
        };
        // an older step of another thing stays
        w.resource_mut::<editor::History>().undo.push(editor::Group { label: "Другое".into(), solids: vec![editor::SolidChange { id: 99, before: None, after: Some("x".into()), owner: crate::doc::SolidOwner::World }], net_op: Some(900), ..Default::default() });
        w.resource_mut::<Editor>().doc.put_solid(7, Some(mine.clone())).unwrap();
        w.resource_mut::<editor::History>().undo.push(step(&t0, &mine));
        flush(&mut w, true);
        let op = w.resource::<Collab>().sent.back().unwrap().op;
        let fact = Fact { key: NetKey::Solid(7), state: NetState::Solid(Some(t0.clone()), crate::doc::SolidOwner::World) };
        on_msg(&mut w, ToClient::Reject { op, why: "held".into(), text: "занято".into(), facts: vec![fact] });
        assert_eq!(w.resource::<Editor>().doc.solid(7).unwrap(), t0);
        let h = w.resource::<editor::History>();
        assert_eq!(h.undo.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(), ["Другое"]);
    }

    fn labels(w: &World) -> Vec<String> {
        w.resource::<editor::History>().undo.iter().map(|g| g.label.clone()).collect()
    }

    fn own_step(w: &mut World, label: &str, from: &str, to: &str) -> u64 {
        w.resource_mut::<Editor>().doc.put_solid(7, Some(to.to_string())).unwrap();
        w.resource_mut::<editor::History>().undo.push(editor::Group {
            label: label.into(),
            solids: vec![editor::SolidChange { id: 7, before: Some(from.to_string()), after: Some(to.to_string()), owner: crate::doc::SolidOwner::World }],
            ..Default::default()
        });
        flush(w, true);
        w.resource::<Collab>().sent.back().unwrap().op
    }

    #[test]
    fn a_refused_second_change_of_the_same_blocks_takes_only_its_own_step() {
        let mut w = live_editor(GROUND_MAP);
        let _out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let t1 = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        let t2 = rows(&t1, "row1\" \"0 0 0 0 5", "row1\" \"0 0 0 6 5");
        let op1 = own_step(&mut w, "Первая", &t0, &t1);
        on_msg(&mut w, ToClient::Ack { op: op1, seq: 2 });
        let op2 = own_step(&mut w, "Вторая", &t1, &t2);
        let fact = Fact { key: NetKey::Solid(7), state: NetState::Solid(Some(t1.clone()), crate::doc::SolidOwner::World) };
        on_msg(&mut w, ToClient::Reject { op: op2, why: "held".into(), text: "занято".into(), facts: vec![fact] });
        assert_eq!(labels(&w), ["Первая"]);
    }

    #[test]
    fn a_refused_step_under_a_step_of_another_thing_goes_too() {
        let mut w = live_editor(GROUND_MAP);
        let _out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let t1 = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        let op1 = own_step(&mut w, "Дорога", &t0, &t1);
        // a step of another thing, in a later change still on the way
        w.resource_mut::<editor::History>().undo.push(editor::Group { label: "Другое".into(), solids: vec![editor::SolidChange { id: 99, before: None, after: Some("x".into()), owner: crate::doc::SolidOwner::World }], net_op: Some(op1 + 1), ..Default::default() });
        let fact = Fact { key: NetKey::Solid(7), state: NetState::Solid(Some(t0.clone()), crate::doc::SolidOwner::World) };
        on_msg(&mut w, ToClient::Reject { op: op1, why: "held".into(), text: "занято".into(), facts: vec![fact] });
        assert_eq!(labels(&w), ["Другое"]);
    }

    #[test]
    fn a_whole_brush_from_another_skipped_for_own_ground_is_asked_later() {
        let mut w = live_editor(GROUND_MAP);
        let out = test_link(&mut w);
        let t0 = w.resource::<Editor>().doc.solid(7).unwrap().to_string();
        let mine = rows(&t0, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        w.resource_mut::<Editor>().doc.put_solid(7, Some(mine)).unwrap();
        // the whole brush from someone else, its make-up unchanged, while own numbers wait to go
        let theirs = rows(&t0, "row0\" \"0 0 0 0 0", "row0\" \"8 0 0 0 0");
        let whole = Item {
            key: NetKey::Solid(7),
            before: NetState::Solid(Some(t0.clone()), crate::doc::SolidOwner::World),
            after: NetState::Solid(Some(theirs.clone()), crate::doc::SolidOwner::World),
        };
        on_msg(&mut w, ToClient::Applied { seq: 2, by: 2, items: vec![whole], user: "А".into(), at: 1 });
        assert!(!w.resource::<Editor>().doc.solid(7).unwrap().contains("\"row0\" \"8 0 0 0 0\""));
        assert!(w.resource::<Collab>().need_facts.contains(&NetKey::Solid(7)));
        flush(&mut w, true);
        let op = w.resource::<Collab>().sent.back().unwrap().op;
        on_msg(&mut w, ToClient::Ack { op, seq: 3 });
        let _ = ops(&out);
        w.resource_mut::<Collab>().flushed = Instant::now() - FLUSH_EVERY;
        flush(&mut w, false);
        assert!(ops(&out).iter().any(|m| matches!(m, ToServer::Facts { keys } if keys.contains(&NetKey::Solid(7)))));
        let server = rows(&theirs, "row1\" \"0 0 0 0 0", "row1\" \"0 0 0 0 5");
        on_msg(&mut w, ToClient::Facts { facts: vec![Fact { key: NetKey::Solid(7), state: NetState::Solid(Some(server.clone()), crate::doc::SolidOwner::World) }] });
        assert_eq!(w.resource::<Editor>().doc.solid(7).unwrap(), server);
        assert!(w.resource::<Collab>().need_facts.is_empty());
    }

    #[test]
    fn facts_that_never_settle_are_not_asked_forever() {
        let mut w = live_editor(GROUND_MAP);
        let out = test_link(&mut w);
        w.resource_mut::<Collab>().need_facts.insert(NetKey::Solid(7));
        let mut asked = 0;
        for _ in 0..10 {
            w.resource_mut::<Collab>().facts_asked = None;
            ask_settled(&mut w);
            asked += ops(&out).iter().filter(|m| matches!(m, ToServer::Facts { .. })).count();
        }
        assert_eq!(asked, FACTS_TRIES as usize);
        assert!(w.resource::<Collab>().need_facts.is_empty());
    }

    #[test]
    fn viewer_retries_unanswered_facts_after_catch_up() {
        use crate::doc::NetState;
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        let key = NetKey::World("skyname".into());
        editor::apply_world_key(&mut w, "Небо", "skyname", "local".into()).unwrap();
        flush(&mut w, true);
        let state = NetState::World(Some("remote".into()));
        let it = Item { key: key.clone(), before: NetState::World(None), after: state.clone() };
        on_msg(&mut w, ToClient::Applied { seq: 3, by: 2, items: vec![it], user: "Б".into(), at: 1 });
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
        lost(&mut w, "обрыв");
        assert_eq!(w.resource::<Collab>().notes.back().unwrap().1, "Связь потеряна. Пробую подключиться снова");
        let out = test_link(&mut w);
        let you = w.resource::<Collab>().me.clone().unwrap();
        on_msg(&mut w, ToClient::Welcome {
            you, line: "map".into(), seq: 3, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![],
            caught_up: Some(proto::CatchUp { missed: vec![] }), caps: proto::Caps::default(),
        });
        let frame = proto::read_frame::<ToServer>(&mut out.try_recv().unwrap().as_slice(), proto::MAX_FRAME_UP).unwrap();
        assert!(matches!(frame, Frame::Msg(ToServer::Facts { keys }) if keys == [key.clone()]));
        on_msg(&mut w, ToClient::Facts { facts: vec![Fact { key: key.clone(), state: state.clone() }] });
        assert!(w.resource::<Collab>().need_facts.is_empty());
        assert_eq!(w.resource::<Editor>().doc.net_state(&key), state);
    }

    #[test]
    fn rejected_brush_entity_head_is_recorded_with_unknown_author() {
        use crate::doc::NetState;
        use crate::objhist::{self, Key, ObjHist};

        let mut world = world_with_map("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t}\n}\n");
        let doc = &world.resource::<Editor>().doc;
        let key = NetKey::Head(9);
        assert_eq!(doc.net_state(&key), NetState::Head(None));
        let before = objhist::state(doc, Key::E(9));
        let mut head = doc.head(9).unwrap();
        head.set("targetname", "door");
        world.init_resource::<ObjHist>();
        world.resource_mut::<Collab>().sent.push_back(Sent { op: 1, base: 0, strict_base: false, strict_history: None, items: Vec::new(), history: Default::default() });
        let facts = vec![Fact { key, state: NetState::Head(Some(head)) }];
        let now = || crate::app::time::unix(std::time::SystemTime::now());
        let start = now();
        on_msg(&mut world, ToClient::Reject { op: 1, why: "old".into(), text: String::new(), facts: facts.clone() });
        let doc = &world.resource::<Editor>().doc;
        let after = objhist::state(doc, Key::E(9));
        assert_ne!(before, after);
        let history = world.resource::<ObjHist>();
        assert_eq!(history.states(doc, Key::E(9)), [before, after]);
        let entry = history.things[&Key::E(9)].last().unwrap();
        assert!(entry.u.is_none() && (start..=now()).contains(&entry.t));
        apply_facts(&mut world, &facts);
        assert_eq!(world.resource::<Editor>().revision, 1);
    }

    #[test]
    fn viewer_classifies_edits_and_local_commands() {
        use crate::{actions::Action, cmds::Cmd};
        let mut w = World::new();
        w.insert_resource(Collab { phase: Phase::Live, role: Role::Viewer, ..Default::default() });
        for cmd in [Cmd::Paste, Cmd::Duplicate, Cmd::Delete, Cmd::Undo, Cmd::ToolRotate, Cmd::RoadPoints, Cmd::Group, Cmd::JoinBrushes, Cmd::ReachBrush,
            Cmd::EdgeStrip, Cmd::GroundMaterial, Cmd::GroundDelete, Cmd::GroundLay] {
            assert!(viewer_cmd(&w, cmd), "{cmd:?}");
        }
        for cmd in [Cmd::ToolSelect, Cmd::ToolMeasure, Cmd::Focus, Cmd::Build, Cmd::FileSaveAs, Cmd::Copy, Cmd::History, Cmd::GroundSelect] {
            assert!(!viewer_cmd(&w, cmd), "{cmd:?}");
        }
        for (fields, blocked) in [
            (json!({"cmd":"run","name":crate::cmds::def(Cmd::Paste).id}), true),
            (json!({"cmd":"brush","op":"resize"}), true), (json!({"cmd":"face","op":"paint"}), true),
            (json!({"cmd":"world","op":"set"}), true), (json!({"cmd":"house","op":"wall"}), true),
            (json!({"cmd":"io","op":"remove","ent":9,"index":0}), true),
            (json!({"cmd":"brush","op":"select"}), false), (json!({"cmd":"world","op":"info"}), false),
            (json!({"cmd":"house","op":"wall","dry":true}), false), (json!({"cmd":"compile","op":"plan"}), false),
            (json!({"cmd":"collab","op":"journal"}), false), (json!({"cmd":"collab","op":"save_copy","path":"copy.vmf"}), false),
            (json!({"cmd":"brush","op":"join"}), true), (json!({"cmd":"brush","op":"reach"}), true), (json!({"cmd":"brush","op":"edge_strip"}), true),
            (json!({"cmd":"brush","op":"join_swap"}), false), (json!({"cmd":"brush","op":"strip_mat","material":"BRICK/BRICKWALL001A"}), false),
            (json!({"cmd":"ground_sel","op":"select","all":true}), false), (json!({"cmd":"ground_sel","op":"clear"}), false),
            (json!({"cmd":"ground_sel","op":"lay_open","on":false}), false), (json!({"cmd":"ground_sel","op":"material","material":"GRASS"}), true),
            (json!({"cmd":"ground_sel","op":"delete"}), true), (json!({"cmd":"ground_sel","op":"lay"}), true), (json!({"cmd":"ground_sel","op":"ask_delete"}), true),
        ] {
            let action: Action = serde_json::from_value(fields).unwrap();
            assert_eq!(viewer_action(&w, &action), blocked, "{action:?}");
        }
        // The normal entrance refuses even without a selection, before routing or touching the scene.
        crate::actions::run_now(&mut w, Action::Delete { ids: None });
        let shown = w.resource::<Collab>().role_notice.unwrap();
        crate::actions::run_now(&mut w, Action::Undo);
        assert_eq!(w.resource::<Collab>().role_notice, Some(shown));
        assert_eq!(status(&w)["viewer_refused"], 2);
        w.resource_mut::<Collab>().role = Role::Editor;
        assert!(!viewer_cmd(&w, Cmd::Paste) && !viewer_action(&w, &Action::Undo));
    }

    #[test]
    fn viewer_saves_a_copy_without_leaving_the_shared_document() {
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n}\n");
        let mut c = w.resource_mut::<Collab>();
        c.phase = Phase::Live;
        c.role = Role::Viewer;
        let tmp = std::env::temp_dir();
        test_paths(&mut w);
        let doc = &w.resource::<Editor>().doc;
        let (path, epoch, text) = (doc.path.clone(), doc.epoch, doc.render());
        let copy = tmp.join(format!("rh_viewer_copy_{}.vmf", std::process::id()));
        crate::app::save_as(&mut w, &copy).unwrap();
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), text);
        std::fs::remove_file(copy).unwrap();
        let doc = &w.resource::<Editor>().doc;
        assert_eq!((&doc.path, doc.epoch), (&path, epoch));
    }

    #[test]
    fn viewer_rolls_back_direct_changes_and_keeps_selection_local() {
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n\t\"skyname\" \"old\"\n}\n");
        let original = w.resource::<Editor>().doc.render();
        w.init_resource::<Selection>();
        w.resource_mut::<Selection>().ids.insert(42);
        w.init_resource::<editor::History>();
        w.init_resource::<crate::objhist::ObjHist>();
        let mut c = w.resource_mut::<Collab>();
        c.phase = Phase::Live;
        c.role = Role::Editor;
        c.me = Some(Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Editor });
        let mut e = w.resource_mut::<Editor>();
        e.doc.track_net(true);
        e.doc.set_world_key("skyname", Some("sent".into())).unwrap();
        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("drag".into())).unwrap();
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Viewer });
        assert_eq!(w.resource::<Editor>().doc.render(), original);
        assert!(w.resource::<Collab>().sent.is_empty());
        assert_eq!(w.resource::<Collab>().viewer_refused, 1);

        let mut e = w.resource_mut::<Editor>();
        e.doc.set_world_key("skyname", Some("local".into())).unwrap();
        e.doc.add_solid(20, "solid\n{\n\t\"id\" \"20\"\n}\n".into(), crate::doc::SolidOwner::World).unwrap();
        e.doc.set_cordons(Some("cordons\n{\n}\n".into()));
        flush(&mut w, false);
        let e = w.resource::<Editor>();
        assert_eq!(e.doc.render(), original);
        assert_eq!(e.doc.net_touched_any(), 0);
        assert!(e.doc.solid_owner(20).is_none());
        assert_eq!(w.resource::<Collab>().viewer_refused, 2);
        flush(&mut w, false);
        assert_eq!(w.resource::<Collab>().viewer_refused, 2);
        assert_eq!(editor::apply_world_key(&mut w, "Небо", "skyname", "local".into()).unwrap_err(), VIEWER_TEXT);
        assert!(w.resource::<editor::History>().undo.is_empty());

        on_msg(&mut w, ToClient::Holds { peer: 2, ids: vec![42] });
        watch_holds(&mut w);
        assert!(w.resource::<Selection>().ids.contains(&42));
        assert!(w.resource::<Collab>().my_holds.is_empty());
        assert_eq!(w.resource::<Collab>().next_op, 2);
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("local".into())).unwrap();
        let key = NetKey::World("skyname".into());
        let state = crate::doc::NetState::World(Some("server".into()));
        on_msg(&mut w, ToClient::Facts { facts: vec![Fact { key, state }] });
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("server"));
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("local".into())).unwrap();
        on_msg(&mut w, ToClient::Role { peer: 1, role: Role::Editor });
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("server"));
        assert!(!viewer(&w));
        assert!(waiting_for_ids(&w));
        editor::apply_world_key(&mut w, "Небо", "skyname", "new".into()).unwrap();
        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        on_msg(&mut w, ToClient::Lease { range: [100, 140] });
        assert!(!viewer(&w));
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(40));
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
    }

    #[test]
    fn viewer_gets_ids_on_promotion_and_login_refusal_ends_the_session() {
        let mut world = world_with_map("world\n{\n\t\"id\" \"1\"\n}\n");
        let mut c = world.resource_mut::<Collab>();
        c.mode = Mode::Accounts;
        c.phase = Phase::Hello;
        c.lease = Some([10, 20]);
        let you = Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Viewer };
        on_msg(&mut world, ToClient::Welcome {
            you, line: "map".into(), seq: 1, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![],
            caught_up: None, caps: proto::Caps::default(),
        });
        let mut c = world.resource_mut::<Collab>();
        assert_eq!(c.phase, Phase::Hello);
        assert_eq!(c.map_seq.take(), Some(1));
        assert!(c.lease.is_none());
        c.phase = Phase::Live;
        on_msg(&mut world, ToClient::Role { peer: 1, role: Role::Editor });
        on_msg(&mut world, ToClient::Lease { range: [100, 140] });
        assert_eq!(world.resource::<Editor>().doc.lease_left(), Some(40));
        on_msg(&mut world, ToClient::Refuse { why: "login".into(), text: String::new() });
        let c = world.resource::<Collab>();
        assert_eq!(c.phase, Phase::Refused);
        assert_eq!(c.refusal.as_deref(), Some("Неверное имя или пароль."));
        assert!(c.retry_at.is_none());
    }

    #[test]
    fn wrong_mode_and_protocol_stop_before_login() {
        let mut world = World::new();
        for (wanted, received, version, reason) in [
            (Mode::Accounts, Mode::Code, proto::PROTO, "Войти в комнату друга"),
            (Mode::Code, Mode::Accounts, proto::PROTO, "Подключиться к серверу"),
            (Mode::Accounts, Mode::Accounts, proto::PROTO + 1, "На сервере версия другая"),
        ] {
            world.insert_resource(Collab { mode: wanted, ..Default::default() });
            on_msg(&mut world, ToClient::Challenge { proto: version, mode: received, build: "другая".into(), nonce: String::new(), map: String::new(), server_name: String::new() });
            let c = world.resource::<Collab>();
            assert_eq!(c.phase, Phase::Refused);
            assert!(c.refusal.as_deref().unwrap().contains(reason));
        }
    }

    #[test]
    fn plain_room_on_an_account_address_explains_how_to_join() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let room = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            proto::write_json(&mut s, &ToClient::Ping).unwrap();
        });
        let err = connect(&addr, Mode::Accounts, None).err().unwrap();
        assert_eq!(err, format!("{addr} ответил, но это не сервер Rusty Hammer с именами и паролями: проверьте адрес и порт. Для комнаты с кодом выберите «Онлайн» → «Войти в комнату друга…»."));
        room.join().unwrap();
        assert_eq!(tls_net_error(&addr, "connection refused"), server_net_error(&addr, ErrorKind::ConnectionRefused));
        assert_eq!(tls_net_error(&addr, "рукопожатие TLS не закончилось вовремя"), server_net_error(&addr, ErrorKind::TimedOut));
    }

    #[test]
    fn tls_trust_then_duplex_frames() {
        let cert = rcgen::generate_simple_self_signed(vec!["rusty-hammer.server".into()]).unwrap();
        let expected = tls::fingerprint(cert.cert.der().as_ref());
        let config = tls::server_config(cert.cert.der().to_vec(), cert.signing_key.serialize_der()).unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let wait = Duration::from_secs(10);
        let peer = std::thread::spawn(move || {
            let accept = || tls::accept(listener.accept().unwrap().0, config.clone(), wait);
            let mut first = accept().unwrap();
            assert_eq!(first.reader.read(&mut [0]).unwrap(), 0, "sent data before trust");
            assert!(accept().is_err());
            let mut s = accept().unwrap();
            let map = proto::encode(proto::KIND_MAP, &vec![42; 250_000]);
            s.writer.write_all(&map[..3]).unwrap();
            assert!(matches!(proto::read_frame(&mut s.reader, 1024).unwrap(), Frame::Msg(ToServer::Ping)));
            s.writer.write_all(&map[3..]).unwrap();
            proto::write_json(&mut s.writer, &ToClient::Ping).unwrap();
            let Frame::Map(upload) = proto::read_frame::<ToServer>(&mut s.reader, proto::MAX_FRAME_UP).unwrap() else { panic!() };
            assert_eq!(upload, vec![57; 550_000]);
        });
        let dial = |known| connect(&addr, Mode::Accounts, known).unwrap();
        assert!(matches!(dial(None), Connected::Trust { fingerprint, changed_from: None } if fingerprint == expected));
        let old = "0".repeat(64);
        assert!(matches!(dial(Some(&old)), Connected::Trust { fingerprint, changed_from: Some(was) } if fingerprint == expected && was == old));
        let Connected::Ready(link) = dial(Some(&expected)) else { panic!() };
        let rx = link.rx.lock().unwrap();
        link.tx.send(proto::encode_json(&ToServer::Ping)).unwrap();
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Map(b)) if b == vec![42; 250_000]));
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Msg(ToClient::Ping))));
        link.tx.send(proto::encode(proto::KIND_MAP, &vec![57; 550_000])).unwrap();
        assert!(matches!(rx.recv_timeout(wait), Ok(In::Lost(_))));
        peer.join().unwrap();
    }

    #[test]
    fn changed_certificate_stops_retry_with_unsent_work() {
        let mut world = World::new();
        let mut c = Collab { mode: Mode::Accounts, phase: Phase::Lost, fingerprint: Some("ab".repeat(32)), lost_since: Some(Instant::now()), ..Default::default() };
        c.sent.push_back(Sent { op: 9, base: 1, strict_base: false, strict_history: None, items: Vec::new(), history: Default::default() });
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Connected::Trust { fingerprint: "cd".repeat(32), changed_from: c.fingerprint.clone() })).ok().unwrap();
        c.connecting = Some(Mutex::new(rx));
        world.insert_resource(c);
        poll_connect(&mut world);
        let c = world.resource::<Collab>();
        assert_eq!(c.phase, Phase::Refused);
        assert!(c.refusal.as_ref().unwrap().contains("Отпечаток сервера изменился"));
        assert!(c.trust.is_none() && c.retry_at.is_none());
        assert_eq!(c.sent.front().unwrap().op, 9);
    }

    #[test]
    fn invite_owner_upload_and_reconnect() {
        let mut world = World::new();
        world.insert_resource(Settings::default());
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (tx, out) = mpsc::channel();
        let (_, rx) = mpsc::channel();
        let login = Login { user: "Анна".into(), password: "первый пароль".into(), invite: Some("ABCDEFGH2345".into()) };
        let name = login.user.clone();
        let link = Link { stream, tx, rx: Mutex::new(rx) };
        world.insert_resource(Collab { mode: Mode::Accounts, phase: Phase::Hello, link: Some(link), name, login: Some(login.clone()), fingerprint: Some("ab".repeat(32)), ..Default::default() });
        let challenge = ToClient::Challenge { proto: proto::PROTO, build: proto::build(), nonce: "abc".into(), map: String::new(), mode: Mode::Accounts, server_name: "Дом\n".into() };
        let next = || proto::read_frame::<ToServer>(&mut out.try_recv().unwrap().as_slice(), proto::MAX_FRAME_UP).unwrap();
        on_msg(&mut world, challenge.clone());
        assert!(matches!(next(), Frame::Msg(ToServer::Hello { proof, name, login: Some(sent), .. }) if proof.is_empty() && name == login.user && sent == login));
        on_msg(&mut world, ToClient::NoMap);
        assert_eq!(world.resource::<Collab>().phase, Phase::NoMap);
        assert_eq!(world.resource::<Settings>().servers[0].server_name, "Дом");
        let public = format!("{} {}", status(&world), world.resource::<Settings>().json());
        assert!(!public.contains(&login.password) && !public.contains(login.invite.as_ref().unwrap()));
        request(&mut world, CollabReq::Admin { act: AdminAct::Invite { role: Role::Viewer } }).unwrap();
        assert!(matches!(next(), Frame::Msg(ToServer::Admin { .. })));
        on_msg(&mut world, ToClient::AdminDone { ok: true, text: "Готово".into(), invite: Some("CODE".into()) });
        assert!(matches!(next(), Frame::Msg(ToServer::People)));
        on_msg(&mut world, ToClient::People { people: People::default() });
        request(&mut world, CollabReq::Password { old: login.password, new: "второй пароль".into() }).unwrap();
        assert!(matches!(next(), Frame::Msg(ToServer::Password { .. })));
        request(&mut world, CollabReq::Admin { act: AdminAct::Kick { user: "Пётр".into() } }).unwrap();
        assert!(out.try_recv().is_err());
        on_msg(&mut world, ToClient::AdminDone { ok: true, text: "Пароль изменён".into(), invite: None });
        assert_eq!(world.resource::<Collab>().admin_done_count, 1);
        assert_eq!(world.resource::<Collab>().password_done, Some((true, "Пароль изменён".into())));
        assert!(matches!(next(), Frame::Msg(ToServer::Admin { act: AdminAct::Kick { .. } })));
        on_msg(&mut world, ToClient::AdminDone { ok: true, text: "Готово".into(), invite: None });
        assert!(matches!(next(), Frame::Msg(ToServer::People)));
        assert!(world.resource::<Collab>().people_pending().is_some());
        on_msg(&mut world, ToClient::AdminDone { ok: false, text: "Нужны права хозяина".into(), invite: None });
        assert!(world.resource::<Collab>().people_pending().is_none());
        assert_eq!(world.resource::<Collab>().admin_done_count, 3);
        upload(&mut world, std::path::Path::new("дом.vmf"), b"map".to_vec()).unwrap();
        assert!(matches!(next(), Frame::Msg(ToServer::Upload { name, bytes: 3 }) if name == "дом.vmf"));
        assert!(matches!(next(), Frame::Map(b) if b.as_slice() == b"map"));
        on_msg(&mut world, ToClient::Uploaded { ok: true, text: "Карта\nпринята".into() });
        on_msg(&mut world, ToClient::Refuse { why: "reload".into(), text: String::new() });
        let c = world.resource::<Collab>();
        assert_eq!(c.phase, Phase::Lost);
        assert!(c.retry_at.is_some() && c.line.is_empty());
        let login = c.login.as_ref().unwrap();
        assert!(login.invite.is_none());
        assert_eq!(login.password, "второй пароль");
        assert_eq!(status(&world)["uploaded"]["text"], "Картапринята");
    }

    #[test]
    fn own_map_on_an_empty_server_stays_own_through_a_lost_link_and_another_upload() {
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n}\n");
        w.insert_resource(Settings::default());
        w.resource_mut::<Collab>().mode = Mode::Accounts;
        w.resource_mut::<Collab>().phase = Phase::Hello;
        on_msg(&mut w, ToClient::NoMap);
        assert!(!active(&w));
        lost(&mut w, "test");
        assert_eq!(w.resource::<Collab>().phase, Phase::Lost);
        assert!(!active(&w), "the person's own map does not turn shared while the editor tries to get back");
        // unsaved work of his own; then a map someone else sent comes
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("sky_day02_01".into())).unwrap();
        assert!(w.resource::<Editor>().needs_save());
        w.resource_mut::<Collab>().map_seq = Some(3);
        on_map(&mut w, b"map".to_vec());
        let c = w.resource::<Collab>();
        assert_eq!(c.phase, Phase::Refused);
        assert!(c.refusal.as_ref().unwrap().contains("несохранёнными") && c.cache.is_none());
    }

    #[test]
    fn a_refused_person_can_connect_again_from_the_servers_copy() {
        let mut w = world_with_map("world\n{\n\t\"id\" \"1\"\n}\n");
        w.insert_resource(Settings::default());
        let path = w.resource::<Editor>().doc.path.clone();
        w.resource_mut::<Editor>().doc.set_world_key("skyname", Some("sky_day02_01".into())).unwrap();
        let next = || Collab { mode: Mode::Accounts, addr: "127.0.0.1:1".into(), ..Default::default() };
        let err = join(&mut w, next()).unwrap_err();
        assert!(err.contains("несохранённые"), "a file of the person's own still asks to be saved first: {err}");
        let mut c = w.resource_mut::<Collab>();
        c.phase = Phase::Refused;
        c.cache = Some(path);
        join(&mut w, next()).unwrap();
        assert_eq!(w.resource::<Collab>().phase, Phase::Connecting);
    }

    #[test]
    fn undo_survives_a_fresh_copy_of_the_same_map() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        editor::apply_world_key(&mut w, "Небо", "skyname", "sky_day".into()).unwrap();
        let you = w.resource_mut::<Collab>().me.take().unwrap();
        w.resource_mut::<Collab>().line = "same-line".into();
        on_msg(&mut w, ToClient::Welcome {
            you, line: "same-line".into(), seq: 0, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![], caught_up: None, caps: proto::Caps::default(),
        });
        put_aside_undo(&mut w);
        w.insert_resource(editor::History::default());
        bring_back_undo(&mut w);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
    }

    #[test]
    fn a_replaced_map_drops_undo() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        editor::apply_world_key(&mut w, "Небо", "skyname", "sky_day".into()).unwrap();
        let you = w.resource_mut::<Collab>().me.take().unwrap();
        w.resource_mut::<Collab>().line = "old-line".into();
        on_msg(&mut w, ToClient::Welcome {
            you, line: "new-line".into(), seq: 0, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![], caught_up: None, caps: proto::Caps::default(),
        });
        put_aside_undo(&mut w);
        w.insert_resource(editor::History::default());
        bring_back_undo(&mut w);
        assert!(w.resource::<editor::History>().undo.is_empty());
    }

    #[test]
    fn a_viewer_keeps_no_undo() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        editor::apply_world_key(&mut w, "Небо", "skyname", "sky_day".into()).unwrap();
        let you = Peer { role: Role::Viewer, ..w.resource_mut::<Collab>().me.take().unwrap() };
        w.resource_mut::<Collab>().line = "same-line".into();
        on_msg(&mut w, ToClient::Welcome {
            you, line: "same-line".into(), seq: 0, lease: [0, 0], peers: vec![], holds: vec![], packs: vec![], caught_up: None, caps: proto::Caps::default(),
        });
        put_aside_undo(&mut w);
        w.insert_resource(editor::History::default());
        bring_back_undo(&mut w);
        assert!(w.resource::<editor::History>().undo.is_empty());
    }

    #[test]
    fn park_away_isolates_local_edits_buffers_remote_updates_and_resumes_cleanly() {
        let dir = std::env::temp_dir().join(format!("rh_online_park_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("shared-test.vmf");
        let online_vmf = "world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"orig_a\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"info_target\"\n\t\"origin\" \"64 0 0\"\n}\n";
        let mut w = live_editor(online_vmf);
        let (out_rx, in_tx) = test_link_duplex(&mut w);
        {
            let mut ed = w.resource_mut::<Editor>();
            ed.doc.path = cache.clone();
            ed.doc.give_lease(500, 600);
        }
        {
            let mut c = w.resource_mut::<Collab>();
            c.cache = Some(cache.clone());
            c.line = "room-line".into();
            c.seq = 1;
            c.my_holds.insert(2);
        }
        // Make an Online edit before switching away to a local tab.
        let mut e2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        e2.set("targetname", "online_edit");
        editor::apply(&mut w, "Имя", vec![(2, Some(e2))]).unwrap();
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);

        // Switch away to a local tab: Online flushes edits, releases holds, writes cache snapshot, and parks.
        park_away(&mut w).unwrap();
        assert!(!active(&w));
        assert!(away(&w));
        assert!(has_session(&w));
        let sent_frames: Vec<ToServer> = out_rx
            .try_iter()
            .filter_map(|f| proto::read_frame::<ToServer>(&mut f.as_slice(), proto::MAX_FRAME_UP).ok())
            .filter_map(|fr| match fr { Frame::Msg(m) => Some(m), _ => None })
            .collect();
        assert!(sent_frames.iter().any(|m| matches!(m, ToServer::Op { .. })), "pending Online edit flushed before park: {sent_frames:?}");
        assert!(sent_frames.iter().any(|m| matches!(m, ToServer::Hold { ids } if ids.is_empty())), "holds released on park: {sent_frames:?}");
        assert!(std::fs::read_to_string(&cache).unwrap().contains("online_edit"));

        // Replace Editor with a local map and edit it while away.
        let local_vmf = "world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"local_orig\"\n}\n";
        let local_doc = crate::doc::Doc::from_text(dir.join("local.vmf"), local_vmf.into()).unwrap();
        let mut local_ed = editor_of(local_doc);
        let mut le2 = local_ed.doc.get(2).unwrap().clone();
        le2.set("targetname", "local_edit");
        local_ed.doc.put(2, Some(le2)).unwrap();
        assert_eq!(local_ed.doc.net_touched_any(), 0, "local edits are never net-tracked");
        w.insert_resource(local_ed);
        w.insert_resource(editor::History::default());

        // Remote partner edit arrives over the live Online link while we are on the local tab.
        let cached_doc = crate::doc::Doc::from_text(cache.clone(), std::fs::read_to_string(&cache).unwrap()).unwrap();
        let mut moved3 = cached_doc.get(3).unwrap().clone();
        moved3.set("origin", "300 400 0");
        let item = Item { key: NetKey::Ent(3), before: cached_doc.net_state(&NetKey::Ent(3)), after: NetState::Ent(Some(moved3)) };
        in_tx.send(In::Msg(ToClient::Applied { seq: 2, by: 2, items: vec![item], user: "Партнёр".into(), at: 100 })).unwrap();
        pump(&mut w);

        // Local map must be completely untouched, no Op sent for local edit, remote edit buffered.
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("local_edit"));
        assert!(w.resource::<Editor>().doc.get(3).is_none());
        assert_eq!(w.resource::<Collab>().waiting.len(), 1);
        let away_ops: Vec<ToServer> = out_rx
            .try_iter()
            .filter_map(|f| proto::read_frame::<ToServer>(&mut f.as_slice(), proto::MAX_FRAME_UP).ok())
            .filter_map(|fr| match fr { Frame::Msg(m) => Some(m), _ => None })
            .filter(|m| matches!(m, ToServer::Op { .. }))
            .collect();
        assert!(away_ops.is_empty(), "local edits never go out as network ops: {away_ops:?}");

        // Return to Online tab: reload cache, reset empty History, resume_away.
        let reloaded = crate::doc::Doc::from_text(cache.clone(), std::fs::read_to_string(&cache).unwrap()).unwrap();
        w.insert_resource(editor_of(reloaded));
        w.insert_resource(editor::History::default());
        resume_away(&mut w);

        assert!(active(&w));
        assert!(!away(&w));
        assert_eq!(w.resource::<editor::History>().undo.len(), 1, "independent Online undo restored");
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100), "ID lease restored");
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("online_edit"));
        assert_eq!(w.resource::<Editor>().doc.get(3).unwrap().get("origin"), Some("300 400 0"), "remote edit arrived while away applied on return");
        assert_eq!(w.resource::<Collab>().seq, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn viewer_is_local_editable_while_away_and_read_only_again_on_return() {
        let dir = std::env::temp_dir().join(format!("rh_online_viewer_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("shared-viewer.vmf");
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        w.resource_mut::<Editor>().doc.path = cache.clone();
        {
            let mut c = w.resource_mut::<Collab>();
            c.cache = Some(cache.clone());
            c.role = Role::Viewer;
        }
        assert!(viewer(&w));
        assert!(allow_edit(&mut w).is_err());

        park_away(&mut w).unwrap();
        assert!(!viewer(&w), "viewer flag does not block editing a local tab");
        assert!(w.resource::<Collab>().online_role_viewer());
        assert!(allow_edit(&mut w).is_ok());

        let reloaded = crate::doc::Doc::from_text(cache.clone(), std::fs::read_to_string(&cache).unwrap()).unwrap();
        w.insert_resource(editor_of(reloaded));
        resume_away(&mut w);
        assert!(viewer(&w), "viewer flag restored on returning to Online");
        assert!(allow_edit(&mut w).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leave_and_save_copy_while_away_never_touch_local_map() {
        let dir = std::env::temp_dir().join(format!("rh_online_leave_away_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("shared-away.vmf");
        let copy = dir.join("copy.vmf");
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"online_marker\"\n}\n");
        w.resource_mut::<Editor>().doc.path = cache.clone();
        w.resource_mut::<Collab>().cache = Some(cache.clone());
        park_away(&mut w).unwrap();

        let local_doc = crate::doc::Doc::from_text(dir.join("local.vmf"), "world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"local_marker\"\n}\n".into()).unwrap();
        w.insert_resource(editor_of(local_doc));

        request(&mut w, CollabReq::SaveCopy { path: copy.clone() }).unwrap();
        let saved = std::fs::read_to_string(&copy).unwrap();
        assert!(saved.contains("online_marker") && !saved.contains("local_marker"));

        request(&mut w, CollabReq::Leave).unwrap();
        assert_eq!(w.resource::<Collab>().phase, Phase::Off);
        assert!(!away(&w));
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("local_marker"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn park_away_write_failure_preserves_lost_edits_history_lease_and_allows_retry() {
        let dir = std::env::temp_dir().join(format!("rh_online_park_fail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cache = dir.join("shared-fail.vmf");
        // Block writing the VMF snapshot by placing a directory at the target cache path.
        std::fs::create_dir_all(&cache).unwrap();

        let online_vmf = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"orig_name\"\n}\n";
        let mut w = live_editor(online_vmf);
        let epoch = {
            let mut ed = w.resource_mut::<Editor>();
            ed.doc.path = cache.clone();
            ed.doc.give_lease(500, 600);
            ed.doc.epoch
        };
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Lost;
            c.cache = Some(cache.clone());
            c.doc_epoch = Some(epoch);
            c.line = "room-line".into();
            c.waiting.push(ToClient::Ping);
        }
        w.resource_mut::<Selection>().ids.insert(2);

        // Make a valid unsent local room edit while disconnected (Phase::Lost).
        let mut e2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        e2.set("targetname", "unsent_lost_edit");
        editor::apply(&mut w, "Имя", vec![(2, Some(e2))]).unwrap();
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 1);

        // 1) Cache VMF write fails: park_away must return Err and leave all live state intact.
        let err = park_away(&mut w).unwrap_err();
        assert!(err.contains("Не удалось записать снимок"), "{err}");
        assert!(active(&w) && !away(&w));
        assert_eq!(w.resource::<Collab>().doc_epoch, Some(epoch));
        assert_eq!(w.resource::<Collab>().waiting.len(), 1, "remote queue is not discarded on failed park");
        assert_eq!(w.resource::<Editor>().doc.path, cache);
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("unsent_lost_edit"));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 1, "unsent edit remains tracked");
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100), "lease remains intact");
        assert_eq!(w.resource::<editor::History>().undo.len(), 1, "History remains intact");
        assert!(w.resource::<Selection>().ids.contains(&2), "Selection remains intact");

        // 2) Unblock the VMF path, then inject a groups file write failure.
        std::fs::remove_dir(&cache).unwrap();
        w.resource_mut::<Editor>().doc.set_aside(crate::collab::server::GROUPS, Some("{\"groups\":[[2]]}".into()));
        let gf = crate::doc::groups_file(&cache);
        std::fs::create_dir_all(&gf).unwrap();

        let err = park_away(&mut w).unwrap_err();
        assert!(err.contains("Не удалось записать группы"), "{err}");
        assert!(active(&w) && !away(&w));
        assert_eq!(w.resource::<Collab>().doc_epoch, Some(epoch));
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("unsent_lost_edit"));
        assert!(w.resource::<Editor>().doc.net_touched_any() >= 1);
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100));

        // 3) Clear the blocking groups directory and retry: parking succeeds and round-trips cleanly.
        std::fs::remove_dir(&gf).unwrap();
        park_away(&mut w).unwrap();
        assert!(!active(&w) && away(&w));
        assert!(std::fs::read_to_string(&cache).unwrap().contains("unsent_lost_edit"));
        assert!(std::fs::read_to_string(&gf).unwrap().contains("[[2]]"));

        let reloaded = crate::doc::Doc::from_text(cache.clone(), std::fs::read_to_string(&cache).unwrap()).unwrap();
        w.insert_resource(editor_of(reloaded));
        w.insert_resource(editor::History::default());
        resume_away(&mut w);
        assert!(active(&w) && !away(&w));
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("unsent_lost_edit"));
        assert!(w.resource::<Editor>().doc.net_touched_any() >= 1);
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_message_does_not_mark_another_map_as_saved() {
        let mut w = live_editor("world\n{\n\t\"id\" \"1\"\n}\n");
        w.init_resource::<crate::app::Session>();
        w.resource_mut::<Editor>().doc.path = PathBuf::from("local_other.vmf");
        w.resource_mut::<Collab>().cache = Some(PathBuf::from("shared_room.vmf"));

        on_msg(&mut w, ToClient::Saved { seq: 5, file: "room.vmf".into(), digest: String::new(), ok: true, text: String::new() });
        assert!(w.resource::<crate::app::Session>().saved_at.is_none(), "save confirmation for shared map must not mark another open map as saved");

        w.resource_mut::<Editor>().doc.path = PathBuf::from("shared_room.vmf");
        on_msg(&mut w, ToClient::Saved { seq: 6, file: "room.vmf".into(), digest: String::new(), ok: true, text: String::new() });
        assert!(w.resource::<crate::app::Session>().saved_at.is_some(), "save confirmation updates saved_at when the shared map is open");
    }

    fn box_solid(id: u64, lo: [i32; 3], hi: [i32; 3]) -> String {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let side = |sid: u64, a: [i32; 3], b: [i32; 3], c: [i32; 3]| {
            format!(
                "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{sid}\"\n\t\t\t\"plane\" \"({} {} {}) ({} {} {}) ({} {} {})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n",
                a[0], a[1], a[2], b[0], b[1], b[2], c[0], c[1], c[2]
            )
        };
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

    fn sorted_group_vals(map: &BTreeMap<u32, Vec<u64>>) -> Vec<Vec<u64>> {
        let mut out: Vec<Vec<u64>> = map.values().cloned().collect();
        out.sort();
        out
    }

    #[test]
    fn shared_grouped_paste_undo_redo_moves_atomically_and_keeps_peer_groups() {
        let dir = std::env::temp_dir().join(format!("rh_collab_group_paste_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Source piece with two groups: world brush + prop, and func_detail brush + prop.
        let src_vmf = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\nentity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n{}}}\nentity\n{{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"32 32 96\"\n}}\nentity\n{{\n\t\"id\" \"41\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"160 32 96\"\n}}\n",
            box_solid(2, [0, 0, 0], [64, 64, 64]),
            box_solid(21, [128, 0, 0], [192, 64, 64]),
        );
        let src_doc = crate::doc::Doc::from_text(dir.join("local.vmf"), src_vmf).unwrap();
        let (piece, _, _) = crate::mapclip::piece_of(&src_doc, &[40, 41], &[2, 21], &[vec![2, 40], vec![21, 41]]).unwrap();

        let room_vmf = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\nentity\n{{\n\t\"id\" \"10\"\n\t\"classname\" \"info_target\"\n\t\"origin\" \"0 0 16\"\n}}\nentity\n{{\n\t\"id\" \"11\"\n\t\"classname\" \"info_target\"\n\t\"origin\" \"64 0 16\"\n}}\n",
            box_solid(2, [-512, -512, -16], [512, 512, 0]),
        );
        let room_path = dir.join("room.together.vmf");
        let gf = crate::tools::groups_file(&room_path);
        let mut w = live_editor(&room_vmf);
        {
            let mut ed = w.resource_mut::<Editor>();
            ed.doc.path = room_path.clone();
            ed.doc.give_lease(500, 600);
        }
        w.init_resource::<crate::brushes::BrushSel>();
        w.insert_resource(crate::tools::Groups { file: Some(gf.clone()), ..Default::default() });
        let mut clip = crate::mapclip::Clip::default();
        clip.hold_for_test(&piece);
        w.insert_resource(clip);

        // 1) Paste emits ONE wire op with both ents, both solids, and groups aside.
        let pasted = crate::mapclip::paste(&mut w, [256.0, 128.0, 0.0]).unwrap();
        assert_eq!(pasted["groups"], 2);
        let new_things: Vec<u64> = pasted["things"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        let new_brushes: Vec<u64> = pasted["brushes"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        let step_groups = w.resource::<editor::History>().undo[0].groups.clone();
        assert_eq!(step_groups.len(), 2);

        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        let op1 = w.resource::<Collab>().sent[0].op;
        let items1 = w.resource::<Collab>().sent[0].items.clone();
        for &id in &new_things {
            assert!(items1.iter().any(|it| it.key == NetKey::Ent(id) && matches!(it.after, NetState::Ent(Some(_)))));
        }
        for &id in &new_brushes {
            assert!(items1.iter().any(|it| it.key == NetKey::Solid(id) && matches!(it.after, NetState::Solid(Some(_), _))));
        }
        let aside1 = items1.iter().find(|it| it.key == NetKey::Aside(crate::collab::server::GROUPS.into())).expect("groups aside in paste op");
        assert_eq!(aside1.before, NetState::Aside(None));
        assert!(matches!(aside1.after, NetState::Aside(Some(_))));
        ack(&mut w, op1, 1);

        // 2) Peer creates an unrelated group [10, 11] after our paste.
        let peer_groups_text = {
            let ed = w.resource::<Editor>();
            let mut gr = crate::tools::Groups::from_aside(ed.doc.aside(crate::collab::server::GROUPS), &ed.doc);
            gr.add_groups(&ed.doc, &[vec![10, 11]]);
            gr.text(&ed.doc)
        };
        let before_aside = w.resource::<Editor>().doc.net_state(&NetKey::Aside(crate::collab::server::GROUPS.into()));
        apply_remote(
            &mut w,
            &[Item {
                key: NetKey::Aside(crate::collab::server::GROUPS.into()),
                before: before_aside,
                after: NetState::Aside(Some(peer_groups_text)),
            }],
            2,
            "Б",
            2,
        );
        let mut with_peer = vec![vec![10, 11]];
        with_peer.extend(step_groups.clone());
        with_peer.sort();
        assert_eq!(sorted_group_vals(&w.resource::<crate::tools::Groups>().list), with_peer);

        // 3) One Ctrl+Z removes pasted geometry and pasted groups in ONE op while preserving peer group [10, 11].
        assert_eq!(editor::undo(&mut w, false).as_deref(), Some("Вставка"));
        assert_eq!(w.resource::<editor::History>().failed, None);
        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        let op2 = w.resource::<Collab>().sent[0].op;
        let items2 = w.resource::<Collab>().sent[0].items.clone();
        for &id in &new_things {
            assert!(items2.iter().any(|it| it.key == NetKey::Ent(id) && matches!(it.after, NetState::Ent(None))));
        }
        for &id in &new_brushes {
            assert!(items2.iter().any(|it| it.key == NetKey::Solid(id) && matches!(it.after, NetState::Solid(None, _))));
        }
        let aside2 = items2.iter().find(|it| it.key == NetKey::Aside(crate::collab::server::GROUPS.into())).expect("groups aside in undo op");
        let NetState::Aside(Some(after_undo_text)) = &aside2.after else { panic!("expected updated groups aside") };
        assert_eq!(sorted_group_vals(&crate::tools::parse_groups(after_undo_text, &w.resource::<Editor>().doc)), vec![vec![10, 11]]);
        assert_eq!(sorted_group_vals(&w.resource::<crate::tools::Groups>().list), vec![vec![10, 11]]);
        let disk_undo = std::fs::read_to_string(&gf).unwrap();
        assert_eq!(sorted_group_vals(&crate::tools::parse_groups(&disk_undo, &w.resource::<Editor>().doc)), vec![vec![10, 11]]);
        ack(&mut w, op2, 3);

        // 4) One Ctrl+Y restores pasted items and both pasted groups in ONE op while keeping peer group [10, 11].
        assert_eq!(editor::undo(&mut w, true).as_deref(), Some("Вставка"));
        assert_eq!(w.resource::<editor::History>().failed, None);
        flush(&mut w, true);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        let op3 = w.resource::<Collab>().sent[0].op;
        let items3 = w.resource::<Collab>().sent[0].items.clone();
        let aside3 = items3.iter().find(|it| it.key == NetKey::Aside(crate::collab::server::GROUPS.into())).expect("groups aside in redo op");
        let NetState::Aside(Some(after_redo_text)) = &aside3.after else { panic!("expected restored groups aside") };
        assert_eq!(sorted_group_vals(&crate::tools::parse_groups(after_redo_text, &w.resource::<Editor>().doc)), with_peer);
        assert_eq!(sorted_group_vals(&w.resource::<crate::tools::Groups>().list), with_peer);
        let disk_redo = std::fs::read_to_string(&gf).unwrap();
        assert_eq!(sorted_group_vals(&crate::tools::parse_groups(&disk_redo, &w.resource::<Editor>().doc)), with_peer);
        ack(&mut w, op3, 4);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shared_grouped_paste_undo_clears_last_group_and_refuses_peer_group_edit() {
        let dir = std::env::temp_dir().join(format!("rh_collab_group_refuse_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Single grouped world brush + prop (exact reproduction case).
        let src_vmf = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\nentity\n{{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"origin\" \"32 32 96\"\n}}\n",
            box_solid(2, [0, 0, 0], [64, 64, 64]),
        );
        let src_doc = crate::doc::Doc::from_text(dir.join("local.vmf"), src_vmf).unwrap();
        let (piece, _, _) = crate::mapclip::piece_of(&src_doc, &[40], &[2], &[vec![2, 40]]).unwrap();

        let room_vmf = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\nentity\n{{\n\t\"id\" \"10\"\n\t\"classname\" \"info_target\"\n\t\"origin\" \"0 0 16\"\n}}\n",
            box_solid(2, [-512, -512, -16], [512, 512, 0]),
        );
        let room_path = dir.join("room.together.vmf");
        let gf = crate::tools::groups_file(&room_path);
        let mut w = live_editor(&room_vmf);
        {
            let mut ed = w.resource_mut::<Editor>();
            ed.doc.path = room_path.clone();
            ed.doc.give_lease(500, 600);
        }
        w.init_resource::<crate::brushes::BrushSel>();
        w.insert_resource(crate::tools::Groups { file: Some(gf.clone()), ..Default::default() });
        let mut clip = crate::mapclip::Clip::default();
        clip.hold_for_test(&piece);
        w.insert_resource(clip);

        // Paste -> flush -> ack -> undo clears the last group via explicit empty JSON so server overwrites .wfgroups.json.
        let pasted = crate::mapclip::paste(&mut w, [128.0, 64.0, 0.0]).unwrap();
        let new_prop = pasted["things"][0].as_u64().unwrap();
        let new_solid = pasted["brushes"][0].as_u64().unwrap();
        flush(&mut w, true);
        let op1 = w.resource::<Collab>().sent[0].op;
        ack(&mut w, op1, 1);

        assert_eq!(editor::undo(&mut w, false).as_deref(), Some("Вставка"));
        flush(&mut w, true);
        let op2 = w.resource::<Collab>().sent[0].op;
        let aside_undo = w.resource::<Collab>().sent[0].items.iter().find(|it| it.key == NetKey::Aside(crate::collab::server::GROUPS.into())).unwrap().clone();
        let NetState::Aside(Some(empty_json)) = &aside_undo.after else { panic!("expected explicit empty groups JSON") };
        assert!(crate::tools::parse_groups(empty_json, &w.resource::<Editor>().doc).is_empty());
        assert!(w.resource::<crate::tools::Groups>().list.is_empty());
        assert!(crate::tools::parse_groups(&std::fs::read_to_string(&gf).unwrap(), &w.resource::<Editor>().doc).is_empty());
        ack(&mut w, op2, 2);

        // Redo restores exact item and group membership.
        assert_eq!(editor::undo(&mut w, true).as_deref(), Some("Вставка"));
        flush(&mut w, true);
        let op3 = w.resource::<Collab>().sent[0].op;
        ack(&mut w, op3, 3);

        // Peer ungroups our pasted group -> undo must be refused with zero partial/stale writes.
        let cur_aside = w.resource::<Editor>().doc.net_state(&NetKey::Aside(crate::collab::server::GROUPS.into()));
        apply_remote(
            &mut w,
            &[Item {
                key: NetKey::Aside(crate::collab::server::GROUPS.into()),
                before: cur_aside,
                after: NetState::Aside(Some("{\n  \"groups\": []\n}".into())),
            }],
            2,
            "Б",
            4,
        );
        assert!(w.resource::<crate::tools::Groups>().list.is_empty());
        assert!(editor::undo(&mut w, false).is_none());
        assert!(w.resource::<editor::History>().failed.as_deref().is_some_and(|e| e.contains("группу уже изменили")));
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert!(w.resource::<Editor>().doc.get(new_prop).is_some());
        assert!(w.resource::<Editor>().doc.solid(new_solid).is_some());
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0, "refused undo must queue zero writes");

        // Peer regroups our pasted items together with entity 10 -> undo still refused with zero writes.
        let regrouped = {
            let ed = w.resource::<Editor>();
            let mut gr = crate::tools::Groups::default();
            gr.add_groups(&ed.doc, &[vec![new_solid, new_prop, 10]]);
            gr.text(&ed.doc)
        };
        let cur_aside2 = w.resource::<Editor>().doc.net_state(&NetKey::Aside(crate::collab::server::GROUPS.into()));
        apply_remote(
            &mut w,
            &[Item {
                key: NetKey::Aside(crate::collab::server::GROUPS.into()),
                before: cur_aside2,
                after: NetState::Aside(Some(regrouped)),
            }],
            2,
            "Б",
            5,
        );
        assert!(editor::undo(&mut w, false).is_none());
        assert!(w.resource::<editor::History>().failed.as_deref().is_some_and(|e| e.contains("группу уже изменили")));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn online_groundsize_world(caps_ground_size: bool) -> (World, Receiver<Vec<u8>>, [f64; 2], [f64; 2]) {
        use crate::app::newmap::{NewMapReq, Spec, vmf_text};
        let text = vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap();
        let mut w = live_editor(&text);
        let out = test_link(&mut w);
        w.init_resource::<crate::brushes::BrushSel>();
        w.init_resource::<crate::groundsel::GroundSel>();
        w.init_resource::<crate::groundsize::SizeUi>();
        let (path, epoch, piece) = {
            let mut ed = w.resource_mut::<Editor>();
            ed.doc.path = PathBuf::from("shared_groundsize.vmf");
            ed.doc.give_lease(50_000, 50_200);
            let f = crate::bounds::find(&ed.doc, &mut crate::bounds::InfoCache::new());
            let p = crate::groundsize::pieces(&f).remove(0);
            (ed.doc.path.clone(), ed.doc.epoch, p)
        };
        w.resource_mut::<crate::groundsel::GroundSel>().ids = piece.ids.iter().copied().collect();
        {
            let mut c = w.resource_mut::<Collab>();
            c.cache = Some(path);
            c.doc_epoch = Some(epoch);
            c.line = "gs-line".into();
            c.seq = 5;
            c.caps = proto::Caps { ground_size: caps_ground_size };
        }
        (w, out, piece.lo, piece.hi)
    }

    fn drain_sent_msgs(out: &Receiver<Vec<u8>>) -> Vec<ToServer> {
        out.try_iter()
            .filter_map(|b| proto::read_frame::<ToServer>(&mut b.as_slice(), proto::MAX_FRAME_UP).ok())
            .filter_map(|f| match f {
                Frame::Msg(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    fn drain_sent_ops(out: &Receiver<Vec<u8>>) -> Vec<ToServer> {
        drain_sent_msgs(out)
            .into_iter()
            .filter(|m| matches!(m, ToServer::Op { .. }))
            .collect()
    }

    #[test]
    fn online_groundsize_capability_viewer_and_preflight_guards() {
        let step = crate::disp_make::TILE;
        // 1) Older v5 server (caps.ground_size == false) refuses only groundsize even with matching build string.
        let (mut w, out, lo, hi) = online_groundsize_world(false);
        w.resource_mut::<Collab>().server_build = Some(proto::build());
        let snap = w.resource::<Editor>().doc.render();
        let cap_before = w.resource::<Editor>().doc.lease_capacity();
        let err = crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap_err();
        assert!(err.contains("не поддерживает «Размер земли»"), "{err}");
        assert_eq!(w.resource::<Editor>().doc.render(), snap);
        assert_eq!(w.resource::<Editor>().doc.lease_capacity(), cap_before);
        assert!(drain_sent_msgs(&out).is_empty());
        // Ordinary editing keeps working on an older v5 server and sends normal Op (strict_base == false).
        editor::apply_world_key(&mut w, "Небо", "skyname", "sky_day02_01".into()).unwrap();
        flush(&mut w, true);
        let ops = drain_sent_ops(&out);
        assert!(matches!(ops.as_slice(), [ToServer::Op { strict_base: false, .. }]), "{ops:?}");
        ack(&mut w, 1, 6);

        // 2) Viewer is refused cleanly with zero mutations and zero wire messages.
        let (mut w, out, lo, hi) = online_groundsize_world(true);
        w.resource_mut::<Collab>().role = Role::Viewer;
        let act = crate::actions::Action::GroundSel(crate::groundsel::GroundReq { op: "size".into(), lo: Some(lo), hi: Some([hi[0] + step, hi[1]]), ..Default::default() });
        assert!(viewer_action(&w, &act));
        let err = crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap_err();
        assert_eq!(err, VIEWER_TEXT);
        assert!(drain_sent_msgs(&out).is_empty());

        // 3) Offline / pending / unsent / active sculpt stroke all refuse before mutating or merging.
        let (mut w, out, lo, hi) = online_groundsize_world(true);
        w.resource_mut::<Collab>().phase = Phase::Lost;
        assert!(crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).is_err());
        w.resource_mut::<Collab>().phase = Phase::Live;
        w.init_resource::<crate::sculpt::Stroke>();
        w.resource_mut::<crate::sculpt::Stroke>().id = Some(9);
        assert!(crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).is_err());
        w.resource_mut::<crate::sculpt::Stroke>().id = None;
        editor::apply_world_key(&mut w, "Небо", "skyname", "sky_unsent".into()).unwrap();
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 1);
        assert!(crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).is_err());
        assert!(drain_sent_msgs(&out).is_empty(), "must not flush or merge unrelated unsent work");
    }

    #[test]
    fn online_groundsize_lease_occupied_cut_reconnect_retry_and_reject_convergence() {
        let step = crate::disp_make::TILE;
        let (mut w, out, lo, hi) = online_groundsize_world(true);
        // Shrink lease to 10 ids (< 56 needed for +1 east column of 8 tiles): refuses and asks server for Lease.
        {
            let mut ed = w.resource_mut::<Editor>();
            let mut p = ed.doc.id_preview(true);
            for _ in 0..190 {
                p.next_id().unwrap();
            }
            ed.doc.commit_id_preview(p);
            assert_eq!(ed.doc.lease_capacity(), 10);
        }
        let err = crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap_err();
        assert!(err.contains("Недостаточно свободных номеров"), "{err}");
        assert_eq!(w.resource::<Editor>().doc.lease_capacity(), 10, "no live ids consumed on refusal");
        let lease_msgs = drain_sent_msgs(&out);
        assert!(lease_msgs.iter().any(|m| matches!(m, ToServer::Lease)), "{lease_msgs:?}");
        assert!(!lease_msgs.iter().any(|m| matches!(m, ToServer::Op { .. })), "low lease refusal must emit no Op: {lease_msgs:?}");

        // Occupied cut (over spawn at 0 0 8) is refused in Online even when drop == true, never opens local ask modal.
        let err = crate::groundsize::resize(&mut w, Some([512.0, lo[1]]), Some(hi), None, true).unwrap_err();
        assert!(err.contains("нельзя обрезать землю"), "{err}");
        assert!(w.resource::<crate::groundsize::SizeUi>().ask.is_none());
        assert!(drain_sent_msgs(&out).is_empty(), "occupied cut refusal must emit no wire messages");

        // Deliver next lease so lease (10) + lease_next (100) covers 56 ids across the boundary.
        on_msg(&mut w, ToClient::Lease { range: [60_000, 60_100] });
        assert_eq!(w.resource::<Editor>().doc.lease_capacity(), 110);
        let orig_render = w.resource::<Editor>().doc.render();
        let orig_sky = w.resource::<Editor>().doc.net_state(&NetKey::World("skyname".into()));
        let orig_states: HashMap<NetKey, NetState> = {
            let doc = &w.resource::<Editor>().doc;
            doc.solids().map(|(id, _)| (NetKey::Solid(id), doc.net_state(&NetKey::Solid(id)))).collect()
        };

        // Grow east by +1 column: emits ONE immediate strict_base Op with full NetKey::Solid items only.
        let res = crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap();
        assert_eq!(res["added"], 8);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert!(w.resource::<editor::History>().undo[0].strict_ground_size);
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0, "flushed immediately");
        let sent_ops = drain_sent_ops(&out);
        assert_eq!(sent_ops.len(), 1, "{sent_ops:?}");
        let (sent_op, sent_items, sent_base, sent_strict) = match &sent_ops[0] {
            ToServer::Op { op, items, base, strict_base } => (*op, items.clone(), *base, *strict_base),
            other => panic!("expected strict Op, got {other:?}"),
        };
        assert_eq!((sent_op, sent_base, sent_strict), (1, 5, true));
        assert!(sent_items.iter().all(|it| matches!(it.key, NetKey::Solid(_))), "must only send full NetKey::Solid");
        assert_eq!(sent_items.len(), 8 + 5, "8 new tiles + 5 changed sky slabs (west wall unchanged on east grow) in one atomic transaction");

        // Reconnect catch-up advances server seq (5 -> 6) with a real missed peer update;
        // retransmitted strict op must retain original base (5, NOT rebased to 6), strict_base == true, and full payload.
        let peer_prop = crate::doc::Ent {
            kv: vec![
                ("id".into(), "920000".into()),
                ("classname".into(), "info_target".into()),
                ("origin".into(), "128 64 32".into()),
            ],
            subs: String::new(),
        };
        let peer_missed_items = vec![
            Item {
                key: NetKey::World("skyname".into()),
                before: orig_sky,
                after: NetState::World(Some("sky_peer_missed".into())),
            },
            Item {
                key: NetKey::Ent(920_000),
                before: NetState::Ent(None),
                after: NetState::Ent(Some(peer_prop)),
            },
        ];
        let expected_accepted_render = {
            let mut expected_doc = crate::doc::Doc::from_text(PathBuf::from("expected_groundsize.vmf"), orig_render.clone()).unwrap();
            for it in &peer_missed_items {
                expected_doc.apply_net(&it.key, &it.after).unwrap();
            }
            expected_doc.render()
        };

        lost(&mut w, "drop");
        let out2 = test_link(&mut w);
        let you = w.resource::<Collab>().me.clone().unwrap();
        on_msg(&mut w, ToClient::Welcome {
            you,
            line: "gs-line".into(),
            seq: 6,
            lease: [0, 0],
            peers: vec![],
            holds: vec![],
            packs: vec![],
            caught_up: Some(proto::CatchUp {
                missed: vec![(6, 2, "peer-session".into(), 1, peer_missed_items)],
            }),
            caps: proto::Caps { ground_size: true },
        });
        assert_eq!(w.resource::<Collab>().seq, 6);
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        assert_eq!(w.resource::<Collab>().sent[0].base, 5, "strict op must retain original base 5 across catch-up to seq 6");
        let resent_ops = drain_sent_ops(&out2);
        assert_eq!(resent_ops.len(), 1, "{resent_ops:?}");
        match &resent_ops[0] {
            ToServer::Op { op, items, base, strict_base } => {
                assert_eq!((*op, *base, *strict_base), (1, 5, true));
                assert_eq!(items, &sent_items, "retransmitted strict op must retain full payload");
            }
            other => panic!("expected retransmitted strict Op, got {other:?}"),
        }

        // Server rejects stale op (base 5 != server seq 6) with facts -> client converges to the updated accepted map
        // preserving peer changes, discards refused slots, and leaves ZERO phantom undo.
        let facts: Vec<Fact> = sent_items
            .iter()
            .map(|it| Fact {
                key: it.key.clone(),
                state: orig_states.get(&it.key).cloned().unwrap_or(NetState::Solid(None, crate::doc::SolidOwner::World)),
            })
            .collect();
        on_msg(&mut w, ToClient::Reject { op: 1, why: "stale".into(), text: "Карта на сервере уже изменилась".into(), facts });
        assert_eq!(w.resource::<Editor>().doc.render(), expected_accepted_render);
        assert_ne!(expected_accepted_render, orig_render);
        assert_eq!(w.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("sky_peer_missed"), "peer world edit preserved");
        assert!(w.resource::<Editor>().doc.get(920_000).is_some(), "peer entity preserved");
        assert!(w.resource::<editor::History>().undo.is_empty(), "no phantom undo step after server reject");
        assert!(w.resource::<editor::History>().redo.is_empty());
        assert!(w.resource::<Collab>().sent.is_empty());
        for it in &sent_items {
            if let NetKey::Solid(id) = it.key {
                if !orig_states.contains_key(&it.key) {
                    assert!(w.resource::<Editor>().doc.solid_owner(id).is_none(), "refused new tile slot {id} discarded");
                }
            }
        }
    }

    #[test]
    fn online_groundsize_undo_redo_and_peer_conflict_refusals() {
        let step = crate::disp_make::TILE;
        let (mut w, out, lo, hi) = online_groundsize_world(true);
        let orig_render = w.resource::<Editor>().doc.render();

        // Grow east by 1 column (8 tiles + 6 sky slabs) and confirm at seq 6.
        crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap();
        let grown_render = w.resource::<Editor>().doc.render();
        let grown_ops = drain_sent_ops(&out);
        assert_eq!(grown_ops.len(), 1, "{grown_ops:?}");
        let grown_items = match grown_ops.into_iter().next().unwrap() {
            ToServer::Op { op: 1, items, base: 5, strict_base: true } => items,
            other => panic!("unexpected {other:?}"),
        };
        let added_ids: Vec<u64> = grown_items
            .iter()
            .filter_map(|it| match (&it.key, &it.before, &it.after) {
                (NetKey::Solid(id), NetState::Solid(None, _), NetState::Solid(Some(_), _)) => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(added_ids.len(), 8);
        ack(&mut w, 1, 6);

        // Undo sends one immediate strict Op; if server rejects it, state converges back to grown AND step returns to undo stack.
        let grown_facts: Vec<Fact> = grown_items
            .iter()
            .map(|it| Fact { key: it.key.clone(), state: w.resource::<Editor>().doc.net_state(&it.key) })
            .collect();
        assert_eq!(editor::undo(&mut w, false).as_deref(), Some("Размер земли"));
        let undo_msgs = drain_sent_ops(&out);
        assert!(matches!(undo_msgs.as_slice(), [ToServer::Op { op: 2, base: 6, strict_base: true, .. }]), "{undo_msgs:?}");
        on_msg(&mut w, ToClient::Reject { op: 2, why: "stale".into(), text: "stale".into(), facts: grown_facts });
        assert_eq!(w.resource::<Editor>().doc.render(), grown_render);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1, "rejected undo restored to undo stack");
        assert!(w.resource::<editor::History>().redo.is_empty());

        // Undo succeeds and confirms at seq 7 -> doc matches original.
        assert_eq!(editor::undo(&mut w, false).as_deref(), Some("Размер земли"));
        assert!(matches!(drain_sent_ops(&out).as_slice(), [ToServer::Op { op: 3, base: 6, strict_base: true, .. }]));
        ack(&mut w, 3, 7);
        assert_eq!(w.resource::<Editor>().doc.render(), orig_render);

        // Peer adds an overlapping tile with distinct brush and side ids at one of the removed east cells -> Redo refused.
        let sample_added_text = match &grown_items.iter().find(|it| it.key == NetKey::Solid(added_ids[0])).unwrap().after {
            NetState::Solid(Some(t), _) => t.clone(),
            _ => unreachable!(),
        };
        let peer_tile_id = 900_000u64;
        let mut peer_tile_text = sample_added_text.replacen(&format!("\"id\" \"{}\"", added_ids[0]), &format!("\"id\" \"{peer_tile_id}\""), 1);
        for (k, old_side) in crate::groundsize::side_ids(&sample_added_text).into_iter().enumerate() {
            peer_tile_text = peer_tile_text.replacen(&format!("\"id\" \"{old_side}\""), &format!("\"id\" \"{}\"", peer_tile_id + 1 + k as u64), 1);
        }
        let peer_add = Item {
            key: NetKey::Solid(peer_tile_id),
            before: NetState::Solid(None, crate::doc::SolidOwner::World),
            after: NetState::Solid(Some(peer_tile_text.clone()), crate::doc::SolidOwner::World),
        };
        on_msg(&mut w, ToClient::Applied { seq: 8, by: 2, items: vec![peer_add.clone()], user: "Б".into(), at: 10 });
        assert!(editor::undo(&mut w, true).is_none());
        assert!(w.resource::<editor::History>().failed.as_deref().is_some_and(|e| e.contains("уже занята другим куском")));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);
        assert!(drain_sent_msgs(&out).is_empty());

        // Peer removes the overlapping tile -> Redo now succeeds and confirms at seq 10.
        let peer_rm = Item { key: NetKey::Solid(peer_tile_id), before: peer_add.after, after: NetState::Solid(None, crate::doc::SolidOwner::World) };
        on_msg(&mut w, ToClient::Applied { seq: 9, by: 2, items: vec![peer_rm], user: "Б".into(), at: 11 });
        assert_eq!(editor::undo(&mut w, true).as_deref(), Some("Размер земли"));
        assert!(matches!(drain_sent_ops(&out).as_slice(), [ToServer::Op { op: 4, base: 9, strict_base: true, .. }]));
        ack(&mut w, 4, 10);
        assert_eq!(w.resource::<Editor>().doc.render(), grown_render);

        // Peer sculpts one of the newly added tiles -> Undo must be refused (never clobbers peer sculpture).
        let added0 = added_ids[0];
        let before_sculpt = w.resource::<Editor>().doc.solid(added0).unwrap().to_string();
        let after_sculpt = before_sculpt.replacen("\"row0\" \"0 0 0 0 0 0 0 0 0\"", "\"row0\" \"32 0 0 0 0 0 0 0 0\"", 1);
        let (gb, ga) = ground::diff(&before_sculpt, &after_sculpt).unwrap();
        on_msg(&mut w, ToClient::Applied {
            seq: 11,
            by: 2,
            items: vec![Item { key: NetKey::Ground(added0), before: NetState::Ground(Some(gb)), after: NetState::Ground(Some(ga)) }],
            user: "Б".into(),
            at: 12,
        });
        assert!(editor::undo(&mut w, false).is_none(), "peer sculpt must block strict undo");
        assert_eq!(w.resource::<Editor>().doc.solid(added0), Some(after_sculpt.as_str()));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);
        assert!(drain_sent_msgs(&out).is_empty());

        // Restore un-sculpted tile, then peer places a prop over the added east strip -> Undo refused due to occupied cut.
        on_msg(&mut w, ToClient::Applied {
            seq: 12,
            by: 2,
            items: vec![Item {
                key: NetKey::Solid(added0),
                before: NetState::Solid(Some(after_sculpt), crate::doc::SolidOwner::World),
                after: NetState::Solid(Some(before_sculpt), crate::doc::SolidOwner::World),
            }],
            user: "Б".into(),
            at: 13,
        });
        let prop = crate::doc::Ent {
            kv: vec![
                ("id".into(), "910000".into()),
                ("classname".into(), "prop_static".into()),
                ("origin".into(), format!("{} {} 32", hi[0] + step * 0.5, (lo[1] + hi[1]) * 0.5)),
            ],
            subs: String::new(),
        };
        on_msg(&mut w, ToClient::Applied {
            seq: 13,
            by: 2,
            items: vec![Item { key: NetKey::Ent(910_000), before: NetState::Ent(None), after: NetState::Ent(Some(prop)) }],
            user: "Б".into(),
            at: 14,
        });
        assert!(editor::undo(&mut w, false).is_none(), "peer prop on removed strip must block strict undo");
        assert!(w.resource::<editor::History>().failed.as_deref().is_some_and(|e| e.contains("стоят объекты")));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);
        assert!(drain_sent_msgs(&out).is_empty());
    }

    #[test]
    fn online_groundsize_full_map_reload_drops_unconfirmed_strict_op() {
        let step = crate::disp_make::TILE;
        let (mut w, _out, lo, hi) = online_groundsize_world(true);
        crate::groundsize::resize(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false).unwrap();
        assert_eq!(w.resource::<Collab>().sent.len(), 1);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        {
            let mut c = w.resource_mut::<Collab>();
            c.session = format!("gs_reload_{}", std::process::id());
            c.keep_undo = true;
            c.map_seq = Some(9);
        }
        on_map(&mut w, b"world\n{\n\t\"id\" \"1\"\n}\n".to_vec());
        let c = w.resource::<Collab>();
        assert!(c.replay.is_empty(), "strict ground-size op must never replay as non-strict after full map reload");
        assert!(c.kept_undo.as_ref().is_none_or(|h| h.undo.is_empty()), "unconfirmed strict step stripped from kept_undo");
        let _ = std::fs::remove_dir_all(crate::app::data::dir().join("together").join(&c.session));
    }

    #[test]
    fn online_groundsize_stale_drag_refuses_without_rebase_or_mutation() {
        let step = crate::disp_make::TILE;
        let (mut w, out, lo, hi) = online_groundsize_world(true);

        // 1) Handle press captures synced (doc_epoch, line, seq = 5).
        let drag_base = crate::groundsize::capture_drag_base(&w).unwrap();
        assert_eq!(drag_base.doc_epoch, w.resource::<Editor>().doc.epoch);
        assert_eq!(drag_base.online, Some(("gs-line".into(), 5)));
        w.resource_mut::<crate::groundsize::SizeUi>().draft = Some((lo, [hi[0] + step, hi[1]]));

        // Shrink lease below the 56 ids needed for +1 east column to prove the stale-drag check runs
        // BEFORE lease calculation / ToServer::Lease request as well as before plan/mutation/undo.
        {
            let mut ed = w.resource_mut::<Editor>();
            let mut p = ed.doc.id_preview(true);
            for _ in 0..190 {
                p.next_id().unwrap();
            }
            ed.doc.commit_id_preview(p);
            assert_eq!(ed.doc.lease_capacity(), 10);
        }

        // 2) Peer commits an edit (seq 5 -> 6) while drag is held or queued before dequeue.
        let old_sky = w.resource::<Editor>().doc.net_state(&NetKey::World("skyname".into()));
        on_msg(&mut w, ToClient::Applied {
            seq: 6,
            by: 2,
            items: vec![Item {
                key: NetKey::World("skyname".into()),
                before: old_sky,
                after: NetState::World(Some("sky_peer_change".into())),
            }],
            user: "Б".into(),
            at: 20,
        });
        assert_eq!(w.resource::<Collab>().seq, 6);
        let snap_after_peer = w.resource::<Editor>().doc.render();

        // 3) Dequeueing the queued drag resize with the captured base=5 must refuse cleanly:
        // zero lease request, zero mutation, zero undo step, zero wire op, and stale draft cleared.
        let err = crate::groundsize::resize_with_base(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false, Some(drag_base.clone())).unwrap_err();
        assert!(err.contains("Карта изменилась") && err.contains("перетаскивания"), "{err}");
        assert!(w.resource::<crate::groundsize::SizeUi>().draft.is_none(), "stale draft cleared");
        assert_eq!(w.resource::<Editor>().doc.render(), snap_after_peer);
        assert_eq!(w.resource::<Editor>().doc.lease_capacity(), 10);
        assert!(w.resource::<editor::History>().undo.is_empty());
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 0);
        assert!(drain_sent_msgs(&out).is_empty(), "stale drag must not submit, rebase, or request lease");

        // 4) Same seq (6) but mismatched shared line or doc_epoch also refuses without mutating.
        let wrong_line = crate::groundsize::DragBase { doc_epoch: drag_base.doc_epoch, online: Some(("other-line".into(), 6)) };
        assert!(crate::groundsize::resize_with_base(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false, Some(wrong_line)).is_err());
        let wrong_epoch = crate::groundsize::DragBase { doc_epoch: drag_base.doc_epoch + 1, online: Some(("gs-line".into(), 6)) };
        assert!(crate::groundsize::resize_with_base(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false, Some(wrong_epoch)).is_err());
        assert_eq!(w.resource::<Editor>().doc.render(), snap_after_peer);
        assert!(drain_sent_msgs(&out).is_empty());

        // 5) Control-port JSON never sets internal drag_base (#[serde(skip)]).
        let parsed: crate::groundsel::GroundReq = serde_json::from_value(json!({"op": "size", "lo": lo, "hi": [hi[0] + step, hi[1]]})).unwrap();
        assert!(parsed.drag_base.is_none());

        // 6) Starting a fresh gesture on the updated map (seq = 6) with sufficient lease succeeds with base = 6,
        // and reconnect retry preserves Sent.base = 6 unchanged.
        on_msg(&mut w, ToClient::Lease { range: [60_000, 60_200] });
        let fresh_base = crate::groundsize::capture_drag_base(&w).unwrap();
        assert_eq!(fresh_base.online, Some(("gs-line".into(), 6)));
        let res = crate::groundsize::resize_with_base(&mut w, Some(lo), Some([hi[0] + step, hi[1]]), None, false, Some(fresh_base)).unwrap();
        assert_eq!(res["added"], 8);
        let sent = drain_sent_ops(&out);
        assert!(matches!(sent.as_slice(), [ToServer::Op { op: 1, base: 6, strict_base: true, .. }]), "{sent:?}");
        assert_eq!(w.resource::<Collab>().sent[0].base, 6);

        // 7) Unchanged local drag (Collab off) stays natural; changed doc_epoch refuses.
        let (mut lw, _, llo, lhi) = online_groundsize_world(true);
        lw.resource_mut::<Collab>().phase = Phase::Off;
        let local_base = crate::groundsize::capture_drag_base(&lw).unwrap();
        assert_eq!(local_base.online, None);
        let stale_local = crate::groundsize::DragBase { doc_epoch: local_base.doc_epoch + 1, online: None };
        assert!(crate::groundsize::resize_with_base(&mut lw, Some(llo), Some([lhi[0] + step, lhi[1]]), None, false, Some(stale_local)).is_err());
        let lres = crate::groundsize::resize_with_base(&mut lw, Some(llo), Some([lhi[0] + step, lhi[1]]), None, false, Some(local_base)).unwrap();
        assert_eq!(lres["added"], 8);
    }

    #[test]
    fn copy_takes_what_a_partner_holds() {
        let map = "world\n{\n\t\"id\" \"1\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"info_target\"\n}\n";
        let mut w = live_editor(map);
        w.resource_mut::<Collab>().cache = Some(PathBuf::from("map.vmf"));
        w.resource_mut::<Collab>().peers.insert(2, PeerView { peer: Peer { id: 2, name: "Б".into(), color: [0; 3], user: "Б".into(), role: Role::Editor }, look: None, moving: None, shown: Vec::new(), edited: None });
        w.resource_mut::<Selection>().ids = [2, 3].into();
        on_msg(&mut w, ToClient::Holds { peer: 2, ids: vec![2] });
        assert_eq!(w.resource::<Selection>().ids, [3].into());
        assert_eq!(held_copy(&w), Some((vec![2], vec![])));

        // the partner lets go: it can be selected now, so Copy no longer reaches past the selection
        on_msg(&mut w, ToClient::Holds { peer: 2, ids: vec![] });
        assert_eq!(held_copy(&w), None);
        on_msg(&mut w, ToClient::Holds { peer: 2, ids: vec![2] });
        assert_eq!(held_copy(&w), Some((vec![2], vec![])));

        // another selection is another copy
        w.resource_mut::<Selection>().ids.clear();
        assert_eq!(held_copy(&w), None);
        assert_eq!(refused_names(&w), vec!["Б".to_string()]);

        w.resource_mut::<Selection>().ids = [2].into();
        on_msg(&mut w, ToClient::Denied { ids: vec![(2, 2)] });
        assert!(w.resource::<Selection>().ids.is_empty());
        assert_eq!(held_copy(&w), Some((vec![2], vec![])));
        // on another tab the ids are another map's
        w.resource_mut::<Collab>().cache = Some(PathBuf::from("other.vmf"));
        assert_eq!(held_copy(&w), None);
        assert!(refused_names(&w).is_empty());
    }
}
