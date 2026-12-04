//! The editor's side of shared editing: one connection to the server, the changes of this editor going
//! out as they happen (a few times a second at most), everyone else's coming in, who holds what.
//!
//! The editor keeps working on its own document; the server's word is final. A change of this editor is
//! shown at once and sent; the server applies it or refuses it and says what it has instead. Until it
//! answers, changes of others to the same things are not drawn over it.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::Write;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use super::proto::{self, Fact, Frame, Item, Peer, ToClient, ToServer};
use crate::doc::NetKey;
use crate::editor::{self, Editor, Selection};

/// Local changes go out at most this often; a drag shows to others at this rate.
const FLUSH_EVERY: Duration = Duration::from_millis(100);
const LOOK_EVERY: Duration = Duration::from_millis(200);
/// The drag of held things goes to the others this often.
const MOVE_EVERY: Duration = Duration::from_millis(125);
/// A drag not heard of for this long has ended (its last word was lost).
const MOVE_STALE: Duration = Duration::from_millis(1500);
/// Held things of one person drawn with frames and counted for «занято».
const SHOWN: usize = 300;
const PING_EVERY: Duration = Duration::from_secs(5);
/// Nothing from the server for this long: the connection is taken as lost.
const SILENT: Duration = Duration::from_secs(20);
const RETRY_EVERY: Duration = Duration::from_secs(3);
/// Ask for the next range of ids while this many are left.
const LEASE_LOW: u64 = proto::LEASE / 2;
const NOTE_FOR: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Off,
    Connecting,
    /// Connected, waiting for the server to let us in.
    Hello,
    /// The map came and is opening.
    Loading,
    Live,
    /// The connection broke; trying again while the person keeps working.
    Lost,
    /// Not let in (wrong code, other version, server stopped): no more tries.
    Refused,
}

impl Phase {
    fn code(self) -> &'static str {
        match self {
            Phase::Off => "off",
            Phase::Connecting => "connecting",
            Phase::Hello => "hello",
            Phase::Loading => "loading",
            Phase::Live => "live",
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
}

struct Sent {
    op: u64,
    items: Vec<Item>,
    base: u64,
}

#[derive(Resource)]
pub struct Collab {
    pub phase: Phase,
    pub addr: String,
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
    line: String,
    pub seq: u64,
    next_op: u64,
    sent: VecDeque<Sent>,
    sent_keys: HashMap<NetKey, u32>,
    /// Who last changed each thing, for «X changed it after you».
    pub last_by: HashMap<u64, u32>,
    link: Option<Link>,
    connecting: Option<Mutex<Receiver<Result<Link, String>>>>,
    pub cache: Option<PathBuf>,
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
    heard: Instant,
    pinged: Instant,
    flushed: Instant,
    looked: (Instant, Option<([f32; 3], [f32; 2])>),
    /// When the drag was last sent, and whether one is going on there.
    moved: (Instant, bool),
    retry_at: Option<Instant>,
    pub lost_since: Option<Instant>,
    pub accepted: u64,
    pub rejected: u64,
    pub applied_remote: u64,
}

impl Default for Collab {
    fn default() -> Self {
        let now = Instant::now();
        Collab {
            phase: Phase::Off,
            addr: String::new(),
            code: String::new(),
            name: String::new(),
            map_name: String::new(),
            session: String::new(),
            me: None,
            peers: BTreeMap::new(),
            holds: HashMap::new(),
            my_holds: BTreeSet::new(),
            line: String::new(),
            seq: 0,
            next_op: 1,
            sent: VecDeque::new(),
            sent_keys: HashMap::new(),
            last_by: HashMap::new(),
            link: None,
            connecting: None,
            cache: None,
            waiting: Vec::new(),
            writing: None,
            map_asides: BTreeMap::new(),
            map_seq: None,
            replay: Vec::new(),
            lease: None,
            lease_asked: false,
            base: None,
            doc_epoch: None,
            notes: VecDeque::new(),
            refused: Vec::new(),
            saved: None,
            refusal: None,
            server_build: None,
            heard: now,
            pinged: now,
            flushed: now,
            looked: (now, None),
            moved: (now, false),
            retry_at: None,
            lost_since: None,
            accepted: 0,
            rejected: 0,
            applied_remote: 0,
        }
    }
}

impl Collab {
    fn send(&self, m: &ToServer) {
        if let Some(l) = &self.link {
            let _ = l.tx.send(proto::encode_json(m));
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        crate::wlog!("общая правка: {s}");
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
        crate::actions::Action::App(crate::app::AppReq::Open { path, .. }) => world.get_resource::<Collab>().and_then(|c| c.cache.as_ref()).is_some_and(|c| c == path),
        _ => false,
    }
}

/// Whether this editor works on a shared map now (connected or trying to get back).
pub fn active(world: &World) -> bool {
    world.get_resource::<Collab>().is_some_and(|c| !matches!(c.phase, Phase::Off | Phase::Refused))
}

static SHARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [`active`] for code that has no world at hand.
pub fn shared() -> bool {
    SHARED.load(std::sync::atomic::Ordering::Relaxed)
}

/// What the server does not carry yet: new ground made at once (megabytes in one change), decals and own textures
/// (files in this editor's library). Made here, they would leave the others with a different map, so they are
/// refused. Sculpting and painting existing ground travel: a stroke changes only the displacements it touched.
pub fn unshared_cmd(c: crate::cmds::Cmd) -> Option<&'static str> {
    use crate::cmds::Cmd;
    if !shared() {
        return None;
    }
    match c {
        Cmd::TerrainNew | Cmd::TerrainImage => Some("Рельеф"),
        Cmd::ToolDecal => Some("Наклейка"),
        _ => None,
    }
}

/// The same for actions that come from a card, a drop, the clipboard or the control port.
pub fn unshared_action(a: &crate::actions::Action) -> Option<&'static str> {
    use crate::actions::Action;
    use crate::content::AssetsReq as A;
    if !shared() {
        return None;
    }
    match a {
        Action::Decal(r) if !matches!(r.op.as_str(), "info" | "materials") => Some("Наклейка"),
        Action::Disp(r) if !matches!(r.op.as_str(), "" | "info" | "auto" | "shapes" | "path" | "seams") => Some("Рельеф"),
        Action::GroundSel(r) if r.op == "lay" => Some("Положить землю"),
        // the blend is a file in this map's resources folder: the others' maps would show it missing
        Action::GroundSel(r) if r.op == "material" && r.own_blend() => Some("Песок и снег"),
        Action::Heightmap(r) if r.op == "create" => Some("Рельеф"),
        Action::Assets(A::Import { .. } | A::Card { .. } | A::Create { .. } | A::EditOwn { .. } | A::CopyStock { .. } | A::PastePicture { .. } | A::PickPicture | A::Pick | A::PickResult { .. } | A::Windows { .. }) => Some("Своя текстура"),
        _ => None,
    }
}

pub fn not_shared_text(what: &str) -> String {
    format!("«{what}» в общей правке пока не работает: у остальных карта разошлась бы с вашей")
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum CollabReq {
    /// Connect to a server and work on its map: `addr` is host:port, `code` the room code.
    Join {
        addr: String,
        code: String,
        #[serde(default)]
        name: Option<String>,
    },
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
}

pub fn add(app: &mut App) {
    app.init_resource::<Collab>().add_systems(Update, pump.after(crate::actions::run_actions)).add_systems(PostUpdate, draw_others);
}

fn open_link(addr: String) -> Receiver<Result<Link, String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("together-connect".into())
        .spawn(move || {
            let _ = tx.send(connect(&addr));
        })
        .ok();
    rx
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

fn connect(addr: &str) -> Result<Link, String> {
    let sa = parse_addr(addr)?;
    let stream = TcpStream::connect_timeout(&sa, Duration::from_secs(6)).map_err(|e| match e.kind() {
        std::io::ErrorKind::ConnectionRefused => format!("По адресу {sa} никто не ждёт: общая правка там не начата или указан другой порт"),
        std::io::ErrorKind::TimedOut => format!("{sa} не отвечает: проверьте адрес, сеть (Hamachi, ZeroTier) и что брандмауэр у хозяина пропускает Rusty Hammer"),
        _ => format!("Не подключиться к {sa}: {e}"),
    })?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(40)));
    let read_half = stream.try_clone().map_err(|e| e.to_string())?;
    let mut write_half = stream.try_clone().map_err(|e| e.to_string())?;
    let (in_tx, in_rx) = mpsc::channel();
    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>();
    std::thread::Builder::new()
        .name("together-in".into())
        .spawn(move || {
            let mut r = std::io::BufReader::with_capacity(256 << 10, read_half);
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
                    Err(e) => {
                        let _ = in_tx.send(In::Lost(e.to_string()));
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
                if write_half.write_all(&buf).is_err() {
                    let _ = write_half.shutdown(std::net::Shutdown::Both);
                    return;
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Link { tx: out_tx, rx: Mutex::new(in_rx), stream })
}

/// Control-port and UI requests.
pub fn request(world: &mut World, req: CollabReq) -> Result<Value, String> {
    match req {
        CollabReq::Join { addr, code, name } => {
            let name = name.filter(|n| !n.trim().is_empty()).unwrap_or_else(default_name);
            if addr.trim().is_empty() {
                return Err("Не указан адрес".into());
            }
            if crate::app::has_map(world) && world.resource::<Editor>().needs_save() && !active(world) {
                return Err("На карте есть несохранённые правки: сохраните её, прежде чем подключаться к общей".into());
            }
            let mut c = world.resource_mut::<Collab>();
            if !matches!(c.phase, Phase::Off | Phase::Refused) {
                return Err("Уже подключено: сначала «Отключиться»".into());
            }
            *c = Collab { addr: addr.clone(), code, name, session: proto::random_hex(12), phase: Phase::Connecting, ..Default::default() };
            c.connecting = Some(Mutex::new(open_link(addr.clone())));
            c.note(format!("подключаюсь к {addr}"));
            Ok(json!({"connecting": addr}))
        }
        CollabReq::Leave => {
            let was = std::mem::take(&mut *world.resource_mut::<Collab>());
            was.send(&ToServer::Bye);
            if let Some(ed) = world.get_resource_mut::<Editor>() {
                let mut ed = ed;
                ed.doc.track_net(false);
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
            let ed = world.get_resource::<Editor>().ok_or("карта не открыта")?;
            let text = ed.doc.render();
            super::server::write_durable(&path, text.as_bytes())?;
            Ok(json!({"file": path.display().to_string(), "bytes": text.len()}))
        }
        CollabReq::Drop => {
            lost(world, "связь разорвана");
            Ok(json!({"dropped": true}))
        }
    }
}

pub fn request_save(world: &mut World) -> Result<Value, String> {
    let c = world.resource::<Collab>();
    if c.phase != Phase::Live {
        return Err("Нет связи с сервером общей правки: сохранить сейчас нельзя. Изменения не пропадут — они уйдут на сервер, когда связь вернётся".into());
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
    json!({
        "phase": c.phase.code(),
        "addr": c.addr,
        "me": c.me.as_ref().map(|p| json!({"id": p.id, "name": p.name, "color": p.color})),
        "peers": c.peers.values().map(|p| json!({"id": p.peer.id, "name": p.peer.name, "color": p.peer.color, "look": p.look.map(|l| json!({"pos": l.0, "ang": l.1}))})).collect::<Vec<_>>(),
        "held_by_others": held,
        "my_holds": c.my_holds.iter().collect::<Vec<_>>(),
        "seq": c.seq,
        "unconfirmed": c.sent.len(),
        "unsent_things": ed.map(|e| e.doc.net_touched_any()).unwrap_or(0),
        "lease": ed.and_then(|e| e.doc.lease_left()),
        "accepted": c.accepted,
        "rejected": c.rejected,
        "applied_remote": c.applied_remote,
        "refused": c.refused,
        "notes": c.notes.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>(),
        "saved": c.saved.as_ref().map(|s| json!({"seq": s.0, "ok": s.1, "file": s.2, "text": s.3})),
        "refusal": c.refusal,
        "server_build": c.server_build,
        "map_name": c.map_name,
        "moving": c.peers.values().filter_map(|p| p.moving.as_ref().filter(|(_, t)| t.elapsed() < MOVE_STALE).map(|(m, _)| json!({"peer": p.peer.id, "t": m.t, "angle": m.angle}))).collect::<Vec<_>>(),
        "room": world.get_resource::<super::room::Room>().map(|r| r.json()),
        "cache": c.cache.as_ref().map(|p| p.display().to_string()),
        "map": ed.map(|e| e.doc.path.display().to_string()),
    })
}

/// Why an undo or redo step cannot go back now: someone else changed one of its things since, or holds
/// it. Only in shared editing; alone every step can.
pub fn undo_refusal(world: &World, g: &editor::Group, redo: bool) -> Option<String> {
    if !active(world) {
        return None;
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
    None
}

pub fn pump(world: &mut World) {
    let now = active(world);
    let was = SHARED.swap(now, std::sync::atomic::Ordering::Relaxed);
    if now && !was {
        // a tool whose work the server does not carry is put down on joining
        if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
            if let Some(what) = match u.tool {
                crate::ui::Tool::Terrain => Some("Рельеф"),
                crate::ui::Tool::Decal => Some("Наклейка"),
                _ => None,
            } {
                u.tool = crate::ui::Tool::Select;
                crate::ui::modebar::say_ui(&mut u, not_shared_text(what), None);
            }
        }
    }
    if world.resource::<Collab>().phase == Phase::Off {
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
            Ok(In::Map(b)) => on_map(world, b),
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
        watch_holds(world);
        watch_look(world);
        watch_moving(world);
        let silent = {
            let mut c = world.resource_mut::<Collab>();
            if c.pinged.elapsed() >= PING_EVERY {
                c.pinged = Instant::now();
                c.send(&ToServer::Ping);
            }
            c.heard.elapsed() >= SILENT
        };
        if silent {
            lost(world, "сервер молчит");
        }
    }
    if matches!(phase, Phase::Hello | Phase::Loading) && world.resource::<Collab>().heard.elapsed() >= Duration::from_secs(120) {
        lost(world, "сервер молчит");
    }
    let mut c = world.resource_mut::<Collab>();
    if c.phase == Phase::Lost && c.connecting.is_none() && c.retry_at.is_some_and(|t| Instant::now() >= t) {
        c.retry_at = None;
        c.phase = Phase::Lost;
        let addr = c.addr.clone();
        c.connecting = Some(Mutex::new(open_link(addr)));
    }
    while c.notes.front().is_some_and(|(t, _)| t.elapsed() > NOTE_FOR * 4) {
        c.notes.pop_front();
    }
}

fn poll_connect(world: &mut World) {
    let r = {
        let c = world.resource::<Collab>();
        let Some(rx) = &c.connecting else { return };
        let r = rx.lock().unwrap().try_recv();
        r
    };
    let mut c = world.resource_mut::<Collab>();
    match r {
        Ok(Ok(link)) => {
            c.connecting = None;
            c.link = Some(link);
            c.heard = Instant::now();
            if c.phase == Phase::Connecting {
                c.phase = Phase::Hello;
            }
        }
        Ok(Err(e)) => {
            c.connecting = None;
            if c.doc_epoch.is_some() {
                c.phase = Phase::Lost;
                c.retry_at = Some(Instant::now() + RETRY_EVERY);
            } else {
                c.note(e.clone());
                c.refusal = Some(e);
                c.phase = Phase::Refused;
            }
        }
        Err(mpsc::TryRecvError::Empty) => {}
        Err(mpsc::TryRecvError::Disconnected) => c.connecting = None,
    }
}

fn lost(world: &mut World, why: &str) {
    let mut c = world.resource_mut::<Collab>();
    c.link = None;
    if matches!(c.phase, Phase::Refused | Phase::Off) {
        return;
    }
    if c.doc_epoch.is_none() && c.phase != Phase::Loading {
        let t = format!("Связь с сервером оборвалась до того, как карта пришла: {why}");
        c.note(t.clone());
        c.refusal = Some(t);
        c.phase = Phase::Refused;
        return;
    }
    if c.phase != Phase::Lost {
        c.note(format!("связь потеряна ({why}): работайте дальше, правки уйдут, когда связь вернётся"));
        c.lost_since = Some(Instant::now());
    }
    c.phase = Phase::Lost;
    c.retry_at = Some(Instant::now() + RETRY_EVERY);
    c.peers.clear();
    c.holds.clear();
    c.my_holds.clear();
}

fn on_msg(world: &mut World, m: ToClient) {
    let phase = world.resource::<Collab>().phase;
    if phase == Phase::Loading && !matches!(m, ToClient::Ping | ToClient::Refuse { .. }) {
        world.resource_mut::<Collab>().waiting.push(m);
        return;
    }
    match m {
        ToClient::Challenge { proto: p, build, nonce, map } => {
            let mut c = world.resource_mut::<Collab>();
            c.server_build = Some(build.clone());
            c.map_name = map.clone();
            if p != proto::PROTO {
                let t = format!("У вас и у хозяина разные версии Rusty Hammer (у хозяина {build}, у вас {}). Поставьте всем одну и ту же версию.", proto::build());
                c.note(t.clone());
                c.refusal = Some(t);
                c.phase = Phase::Refused;
                c.link = None;
                return;
            }
            if build != proto::build() {
                c.note(format!("у хозяина другая сборка ({build}, у вас {}): править можно, но лучше одинаковые", proto::build()));
            }
            let resume = (c.doc_epoch.is_some() && !c.line.is_empty()).then(|| proto::Resume { line: c.line.clone(), seq: c.seq });
            let hello = ToServer::Hello { proto: proto::PROTO, build: proto::build(), name: c.name.clone(), proof: proto::proof(&nonce, &c.code), session: c.session.clone(), resume };
            c.send(&hello);
            crate::wlog!("общая правка: карта {map}");
        }
        ToClient::Refuse { why, text } => {
            let mut c = world.resource_mut::<Collab>();
            c.note(text.clone());
            c.link = None;
            // the server going away is a lost connection; everything else is final
            if why == "stopped" && c.doc_epoch.is_some() {
                c.phase = Phase::Lost;
                c.lost_since.get_or_insert_with(Instant::now);
                c.retry_at = Some(Instant::now() + RETRY_EVERY * 3);
            } else {
                c.refusal = Some(text);
                c.phase = Phase::Refused;
            }
        }
        ToClient::Welcome { you, line, seq, lease, peers, holds, packs, caught_up } => {
            {
                let mut c = world.resource_mut::<Collab>();
                c.me = Some(you.clone());
                c.peers = peers.into_iter().filter(|p| p.id != you.id).map(|p| (p.id, PeerView { peer: p, look: None, moving: None, shown: Vec::new() })).collect();
                for (p, ids) in &holds {
                    if let Some(pv) = c.peers.get_mut(p) {
                        pv.shown = ids.iter().take(SHOWN).copied().collect();
                    }
                }
                c.holds = holds.into_iter().filter(|(p, _)| *p != you.id).flat_map(|(p, ids)| ids.into_iter().map(move |i| (i, p))).collect();
                c.my_holds.clear();
                c.line = line;
                if lease != [0, 0] {
                    c.lease = Some(lease);
                }
                c.lease_asked = false;
                if !packs.is_empty() {
                    let names: Vec<String> = packs.iter().map(|p| p.name.clone()).collect();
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
                            apply_remote(world, &items, by);
                        }
                        world.resource_mut::<Collab>().seq = s;
                    }
                    let lease = {
                        let mut c = world.resource_mut::<Collab>();
                        c.seq = c.seq.max(seq);
                        // what the server never got goes again, in the same order
                        for s in &c.sent {
                            c.send(&ToServer::Op { op: s.op, items: s.items.clone(), base: s.base });
                        }
                        c.phase = Phase::Live;
                        c.lease.take()
                    };
                    if let (Some(l), Some(mut ed)) = (lease, world.get_resource_mut::<Editor>()) {
                        ed.doc.give_lease(l[0], l[1]);
                    }
                }
                None => {
                    let mut c = world.resource_mut::<Collab>();
                    c.map_seq = Some(seq);
                }
            }
        }
        ToClient::Map { seq, asides, .. } => {
            let mut c = world.resource_mut::<Collab>();
            c.map_seq = Some(seq);
            c.map_asides = asides;
        }
        ToClient::Applied { seq, by, items } => {
            apply_remote(world, &items, by);
            world.resource_mut::<Collab>().seq = seq;
        }
        ToClient::Ack { op, seq } => ack(world, op, seq),
        ToClient::Reject { op, why, text, facts } => {
            {
                let mut c = world.resource_mut::<Collab>();
                let Some(pos) = c.sent.iter().position(|s| s.op == op) else { return };
                let s = c.sent.remove(pos).unwrap();
                c.untrack(&s.items);
                c.rejected += 1;
                let what = describe(&s.items);
                let line = format!("не прошло: {what} — {text}");
                c.refused.push(line.clone());
                if c.refused.len() > 50 {
                    c.refused.remove(0);
                }
                if why != "old" {
                    c.note(line);
                }
            }
            apply_facts(world, &facts);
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
            drop_held_from_selection(world);
            world.resource_mut::<Collab>().note(format!("занято: {}", who.join(", ")));
        }
        ToClient::Joined { peer } => {
            let mut c = world.resource_mut::<Collab>();
            c.note(format!("пришёл {}", peer.name));
            c.peers.insert(peer.id, PeerView { peer, look: None, moving: None, shown: Vec::new() });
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
            world.resource_mut::<Collab>().lease_asked = false;
            if let Some(mut ed) = world.get_resource_mut::<Editor>() {
                ed.doc.give_lease(range[0], range[1]);
            }
        }
        ToClient::Saved { seq, file, digest: _, ok, text } => {
            {
                let mut c = world.resource_mut::<Collab>();
                c.saved = Some((seq, ok, file, text.clone()));
                if !ok {
                    c.note(format!("сервер НЕ сохранил карту: {text}"));
                } else if !text.is_empty() {
                    c.note(text);
                }
            }
            if ok {
                world.resource_mut::<crate::app::Session>().saved_at = Some(std::time::SystemTime::now());
            }
        }
        ToClient::Facts { facts } => apply_facts(world, &facts),
        ToClient::Ping => {}
    }
}

fn ack(world: &mut World, op: u64, seq: u64) {
    let mut c = world.resource_mut::<Collab>();
    if let Some(pos) = c.sent.iter().position(|s| s.op == op) {
        let s = c.sent.remove(pos).unwrap();
        c.untrack(&s.items);
        c.accepted += 1;
    }
    c.seq = c.seq.max(seq);
}

fn describe(items: &[Item]) -> String {
    let mut ents = 0;
    let mut solids = 0;
    let mut other = 0;
    for it in items {
        match it.key {
            NetKey::Ent(_) => ents += 1,
            NetKey::Solid(_) => solids += 1,
            _ => other += 1,
        }
    }
    let mut v = Vec::new();
    if ents > 0 {
        v.push(format!("вещей {ents}"));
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
    apply_states(world, &items, None);
}

fn apply_remote(world: &mut World, items: &[Item], by: u32) {
    world.resource_mut::<Collab>().applied_remote += 1;
    apply_states(world, items, Some(by));
}

/// Puts others' states into the document and the scene. A thing with a change of this editor on its way
/// keeps this editor's state: the server's answer to that change settles it.
fn apply_states(world: &mut World, items: &[Item], by: Option<u32>) {
    if world.get_resource::<Editor>().is_none() {
        return;
    }
    let mut ents = Vec::new();
    let mut brushes = Vec::new();
    let mut errors = Vec::new();
    {
        let skip: Vec<bool> = {
            let c = world.resource::<Collab>();
            let ed = world.resource::<Editor>();
            items.iter().map(|it| c.sent_keys.contains_key(&it.key) || ed.doc.net_touched(&it.key)).collect()
        };
        let mut ed = world.resource_mut::<Editor>();
        let mut any = false;
        // brushes before keys: a brush entity made in the editor lives in its brushes
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|i| match items[*i].key {
            NetKey::Solid(_) => 0,
            NetKey::Ent(_) => 1,
            NetKey::Head(_) => 2,
            NetKey::World(_) | NetKey::Aside(_) | NetKey::Cordons => 3,
        });
        for i in order {
            let it = &items[i];
            if skip[i] || ed.doc.net_state(&it.key).same(&it.after) {
                continue;
            }
            // the server checks the same; a server of another build might not
            if let Err(e) = super::server::valid_state(&it.key, &it.after) {
                errors.push(e);
                continue;
            }
            match ed.doc.apply_net(&it.key, &it.after) {
                Ok(t) => {
                    brushes.extend(t);
                    any = true;
                    if let NetKey::Ent(id) = it.key {
                        ents.push(id);
                    }
                }
                Err(e) => errors.push(e),
            }
        }
        if any {
            ed.revision += 1;
        }
    }
    if let Some(by) = by {
        let mut c = world.resource_mut::<Collab>();
        for it in items {
            if let Some(i) = it.key.held_id() {
                c.last_by.insert(i, by);
            }
        }
    }
    if !errors.is_empty() {
        let t = format!("изменение с сервера не легло на карту ({}): переподключитесь, чтобы взять карту заново", errors[0]);
        world.resource_mut::<Collab>().note(t);
    }
    for id in &ents {
        editor::sync(world, *id);
    }
    if !brushes.is_empty() {
        ensure_materials(world, items);
        crate::brushes::changed(world, &brushes);
    }
    if items.iter().any(|i| matches!(&i.key, NetKey::Aside(k) if k == super::server::GROUPS)) {
        let (path, text) = {
            let ed = world.resource::<Editor>();
            (crate::tools::groups_file(&ed.doc.path), ed.doc.aside(super::server::GROUPS).map(str::to_string))
        };
        let r = match text {
            Some(t) => crate::settings::write_atomic(&path, &t),
            None => std::fs::remove_file(&path).or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }).map_err(|e| e.to_string()),
        };
        if let Err(e) = r {
            world.resource_mut::<Collab>().note(format!("группы не записаны: {e}"));
        }
        crate::tools::load_groups(world);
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
}

/// Materials on brushes that came from elsewhere are loaded before the brushes are drawn: a tool here
/// loads its own when it is picked, these were picked in another editor.
fn ensure_materials(world: &mut World, items: &[Item]) {
    let mut mats: BTreeSet<String> = BTreeSet::new();
    for it in items {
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
                crate::wlog!("общая правка: карта получена ({size} байт)");
                crate::idle::wake();
            })
            .ok();
    }
    // changes of this editor the server has not confirmed go back onto the fresh map after it opens
    let mut replay: Vec<Item> = Vec::new();
    {
        let mut c = world.resource_mut::<Collab>();
        for s in std::mem::take(&mut c.sent) {
            replay.extend(s.items);
        }
        c.sent_keys.clear();
    }
    if let Some(mut ed) = world.get_resource_mut::<Editor>() {
        for (key, before, after) in ed.doc.take_net() {
            replay.push(Item { key, before, after });
        }
    }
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
            world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::App(crate::app::AppReq::Open { path: cache, force: true }));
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
            c.note(t.clone());
            c.refusal = Some(t);
            c.phase = Phase::Refused;
            c.link = None;
            return;
        }
    }
    let loaded = world.resource::<crate::Loaded>();
    if !loaded.done {
        return;
    }
    if let Some(e) = loaded.error.clone() {
        let mut c = world.resource_mut::<Collab>();
        c.note(format!("карта с сервера не открылась: {e}"));
        c.refusal = Some(e);
        c.phase = Phase::Refused;
        c.link = None;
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
        c.phase = Phase::Live;
        c.flushed = Instant::now();
        (std::mem::take(&mut c.waiting), std::mem::take(&mut c.replay))
    };
    for m in waiting {
        on_msg(world, m);
    }
    if !replay.is_empty() {
        let mut lost_n = 0;
        let mut ents = Vec::new();
        let mut brushes = Vec::new();
        {
            let mut ed = world.resource_mut::<Editor>();
            for it in &replay {
                if !ed.doc.net_state(&it.key).same(&it.before) {
                    lost_n += 1;
                    continue;
                }
                // through the noted path, so they go out again as a change of this editor
                match ed.doc.apply_noted(&it.key, &it.after) {
                    Ok(t) => {
                        brushes.extend(t);
                        if let NetKey::Ent(id) = it.key {
                            ents.push(id);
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
        let mut c = world.resource_mut::<Collab>();
        if lost_n > 0 {
            let t = format!("{lost_n} ваших изменений не применено: эти вещи за время без связи изменили другие");
            c.refused.push(t.clone());
            c.note(t);
        } else {
            c.note("ваши изменения за время без связи отправлены");
        }
    }
    crate::wlog!("общая правка: карта открыта, изменение {}", world.resource::<Collab>().seq);
}

/// Sends what changed here since the last time, as one change.
fn flush(world: &mut World, now: bool) {
    let due = now || world.resource::<Collab>().flushed.elapsed() >= FLUSH_EVERY;
    if !due {
        return;
    }
    world.resource_mut::<Collab>().flushed = Instant::now();
    let Some(mut ed) = world.get_resource_mut::<Editor>() else { return };
    let low = ed.doc.lease_left().is_some_and(|n| n < LEASE_LOW) && !ed.doc.has_lease_next();
    let changes = ed.doc.take_net();
    let mut c = world.resource_mut::<Collab>();
    if low && !c.lease_asked {
        c.lease_asked = true;
        c.send(&ToServer::Lease);
    }
    if changes.is_empty() {
        c.base = None;
        return;
    }
    let items: Vec<Item> = changes.into_iter().map(|(key, before, after)| Item { key, before, after }).collect();
    let op = c.next_op;
    c.next_op += 1;
    for it in &items {
        *c.sent_keys.entry(it.key.clone()).or_default() += 1;
    }
    let base = c.base.take().unwrap_or(c.seq);
    c.send(&ToServer::Op { op, items: items.clone(), base });
    c.sent.push_back(Sent { op, items, base });
}

/// Selected things are held: others see them as taken and cannot change them.
fn watch_holds(world: &mut World) {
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
    world.resource_mut::<Collab>().note(format!("занято: {}", names.into_iter().collect::<Vec<_>>().join(", ")));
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
    if moved {
        c.looked.1 = Some((pos, ang));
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
    if c.phase != Phase::Live || c.holds.is_empty() {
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

/// Where the others are (a small eye with a line where it looks) and what they hold, in their colours.
fn draw_others(mut gizmos: Gizmos, c: Res<Collab>, ents: Option<Res<editor::Ents>>, brushes: Option<Res<crate::brushes::Brushes>>) {
    if c.phase != Phase::Live && c.phase != Phase::Lost {
        return;
    }
    for p in c.peers.values() {
        let col = color(p.peer.color);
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
