//! «Править вместе» in the editor: a room on the open map (its server runs as a child process of this
//! editor, so closing the editor closes the room), joining someone else's, the people in it and what to
//! tell friends.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;

use super::client::{Collab, CollabReq, Phase};
use super::proto;
use super::proto::{Mode, Role};
use super::srvui;
use crate::actions::{Action, Actions};
use crate::editor::Editor;
use crate::icons::Icon;
use crate::ui::theme;

const OPEN_NET: &str = "по открытой сети без Hamachi и подобных карту могут подсмотреть";
const FIREWALL: &str = "Windows может спросить, пускать ли Rusty Hammer в сеть: отметьте частные сети и нажмите «Разрешить», иначе друзья не подключатся.";
/// How long the room waits for this editor's last changes to reach the server before it is stopped.
const FLUSH_FOR: Duration = Duration::from_secs(5);
const STOP_FOR: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dlg {
    Start,
    Join,
    Server,
    Trust,
    Upload,
    NoMap,
    Password,
    Leave,
    Stop,
}

/// What the top menu needs to know, and what was picked in it: the menu is drawn by the main panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct MenuView {
    on: bool,
    hosting: bool,
    map: bool,
    server: bool,
    owner: bool,
    online: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    Start,
    Join,
    Server,
    People,
    Journal,
    Content,
    Admin,
    Upload,
    Password,
    Copy,
    Leave,
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    /// This editor's last changes are on their way to the server.
    Flush,
    /// The server was told to save and end.
    Ending,
}

struct Host {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Mutex<Receiver<String>>,
    port: Option<u16>,
    code: String,
    map: PathBuf,
    joined: bool,
    stopping: Option<(Stage, Instant)>,
    quit_after: bool,
    tail: Vec<String>,
}

impl Host {
    /// Why the server ended, if it said so: an ordinary journal line (it starts with its time) is no reason,
    /// and a server that crashed writes none.
    fn last_words(&self) -> Option<String> {
        last_words(&self.tail)
    }
}

fn last_words(tail: &[String]) -> Option<String> {
    let l = tail.iter().rev().find(|l| !l.trim().is_empty())?;
    let journal = l.len() > 16 && l.as_bytes()[..8].iter().all(u8::is_ascii_digit) && l.as_bytes()[8] == b'-';
    (!journal).then(|| l.clone())
}

/// The server's line with the room code stays out of what is kept and shown as its last words.
fn kept_line(l: &str) -> bool {
    !l.trim_start().starts_with("код комнаты:")
}

/// `<stem>-копия-<stamp>.vmf` in `dir`, or with -2, -3… when a copy of that second is already there.
fn free_copy_path(dir: &std::path::Path, stem: &str, stamp: &str) -> PathBuf {
    let first = dir.join(format!("{stem}-копия-{stamp}.vmf"));
    if !first.exists() {
        return first;
    }
    (2..).map(|n| dir.join(format!("{stem}-копия-{stamp}-{n}.vmf"))).find(|p| !p.exists()).unwrap_or(first)
}

impl Drop for Host {
    fn drop(&mut self) {
        // a room the editor no longer looks after saves and ends (the server sees its input close)
        self.stdin.take();
    }
}

#[derive(Clone, Debug)]
pub struct Addr {
    pub ip: String,
    pub what: String,
    /// Hamachi, ZeroTier, Radmin: their own network between friends.
    pub own_net: bool,
}

#[derive(Resource, Default)]
pub struct Room {
    host: Option<Host>,
    pub(super) dlg: Option<Dlg>,
    pub(super) server: srvui::ServerUi,
    addr: String,
    code: String,
    name: String,
    pub(super) error: Option<String>,
    /// The join started from the dialog: it stays open until the map comes or the server says no.
    joining: bool,
    addrs: Vec<Addr>,
    addrs_job: Option<Mutex<Receiver<Vec<Addr>>>>,
    copied: Option<(String, Instant)>,
    copy_note: Option<String>,
    pub(super) panel: bool,
    /// The room stopped by itself (the server process ended): why.
    ended: Option<String>,
}

impl Room {
    /// The window is being closed: a room this editor runs is asked about first. True when it was.
    pub fn close_requested(&mut self) -> bool {
        let Some(h) = &mut self.host else { return false };
        h.quit_after = true;
        self.dlg = Some(Dlg::Stop);
        true
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "hosting": self.host.as_ref().map(|h| serde_json::json!({
                "port": h.port, "code": h.code, "map": h.map.display().to_string(), "joined": h.joined,
                "stopping": h.stopping.map(|s| format!("{:?}", s.0).to_lowercase()), "pid": h.child.id(),
            })),
            "dialog": self.dlg.map(|d| format!("{d:?}").to_lowercase()),
            "error": self.error,
            "addrs": self.addrs.iter().map(|a| serde_json::json!({"ip": a.ip, "what": a.what, "own_net": a.own_net})).collect::<Vec<_>>(),
            "copy_note": self.copy_note,
            "ended": self.ended,
            "panel": self.panel,
        })
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Room>().add_systems(Update, drive.after(super::client::pump)).add_systems(bevy_egui::EguiPrimaryContextPass, windows);
}

fn menu_id() -> egui::Id {
    egui::Id::new("collab_menu_view")
}

fn pick_id() -> egui::Id {
    egui::Id::new("collab_menu_pick")
}

/// The «Править вместе» menu of the top bar.
pub fn menu(ui: &mut egui::Ui) {
    let v = ui.ctx().data(|d| d.get_temp::<MenuView>(menu_id())).unwrap_or_default();
    let mut pick = None;
    let m = ui.menu_button("Править вместе", |ui| {
        ui.set_min_width(240.0);
        let mut item = |ui: &mut egui::Ui, mark: &str, text: &str, enabled: bool, tip: &str, p: Pick| {
            let r = ui.add_enabled(enabled, egui::Button::new(text)).on_hover_text(tip).on_disabled_hover_text(tip);
            theme::mark(ui.ctx(), format!("together:{mark}"), r.rect);
            if r.clicked() {
                pick = Some(p);
                ui.close();
            }
        };
        if !v.on {
            item(ui, "start", "Начать общую правку…", v.map, if v.map { "Друзья подключатся к этой карте и будут править её вместе с вами" } else { "Сначала откройте карту" }, Pick::Start);
            item(ui, "join", "Подключиться к комнате…", true, "К общей правке, которую начал друг на своём компьютере: адрес и код комнаты", Pick::Join);
            item(ui, "server", "Подключиться к серверу…", true, "К постоянному серверу: адрес, имя и пароль", Pick::Server);
        } else {
            item(ui, "people", "Люди и адрес", true, "Кто подключён и по какому адресу", Pick::People);
            item(ui, "content", "Общее содержимое…", v.online, "Модели, материалы и звуки, которые люди поставили на карту и которые приходят всем: размер и кто добавил", Pick::Content);
            if v.server {
                item(ui, "journal", "Кто что сделал", v.online, "Посмотреть историю изменений карты", Pick::Journal);
                if v.owner {
                    item(ui, "admin", "Люди сервера и приглашения…", v.online, "Посмотреть роли и пригласить людей", Pick::Admin);
                    item(ui, "upload", "Отправить карту на сервер…", v.online, "Передать открытую карту всем участникам", Pick::Upload);
                }
                item(ui, "password", "Сменить пароль…", v.online, "Изменить свой пароль на этом сервере", Pick::Password);
            }
            if v.hosting {
                item(ui, "stop", "Закончить общую правку…", true, "Карта сохранится, друзья отключатся", Pick::Stop);
            } else {
                item(ui, "copy", "Сохранить копию себе", v.map, "Карта, как она у вас сейчас, — в отдельный файл", Pick::Copy);
                item(ui, "leave", "Отключиться…", true, "Выйти из общей правки", Pick::Leave);
            }
        }
    });
    theme::mark(ui.ctx(), "menu:Править вместе", m.response.rect);
    if let Some(p) = pick {
        ui.ctx().data_mut(|d| d.insert_temp(pick_id(), Some(p)));
    }
}

/// The join window, from the start screen.
pub fn open_join(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(pick_id(), Some(Pick::Join)));
}

pub fn open_server(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(pick_id(), Some(Pick::Server)));
}

fn default_name(world: &World) -> String {
    let s = world.resource::<crate::settings::Settings>().collab_name.clone();
    if !s.trim().is_empty() {
        return s;
    }
    std::env::var("USERNAME").ok().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Гость".into())
}

fn on_pick(world: &mut World, ctx: &egui::Context, p: Pick) {
    world.resource_mut::<Room>().error = None;
    match p {
        Pick::Start => {
            let name = default_name(world);
            let mut r = world.resource_mut::<Room>();
            r.name = name;
            r.dlg = Some(Dlg::Start);
            if r.addrs.is_empty() && r.addrs_job.is_none() {
                r.addrs_job = Some(Mutex::new(find_addrs()));
            }
        }
        Pick::Join => world.resource_scope(|world, mut r: Mut<Room>| {
            r.name = default_name(world);
            if r.addr.is_empty() {
                r.addr.clone_from(&world.resource::<crate::settings::Settings>().collab_addr);
            }
            r.dlg = Some(Dlg::Join);
        }),
        Pick::People => world.resource_mut::<Room>().panel = true,
        Pick::Content => crate::collab::content::open_list(world),
        Pick::Journal => { ctx.data_mut(|d| d.insert_temp(egui::Id::new("srvwin_open_journal"), true)); }
        Pick::Admin => { ctx.data_mut(|d| d.insert_temp(egui::Id::new("srvwin_open_admin"), true)); }
        Pick::Server => world.resource_scope(|world, mut r: Mut<Room>| srvui::open_server(world, &mut r)),
        Pick::Upload => world.resource_scope(|world, mut r: Mut<Room>| srvui::open_upload(world, &mut r)),
        Pick::Password => srvui::open_password(&mut world.resource_mut::<Room>()),
        Pick::Copy => { save_copy(world); }
        Pick::Leave => world.resource_mut::<Room>().dlg = Some(Dlg::Leave),
        Pick::Stop => world.resource_mut::<Room>().dlg = Some(Dlg::Stop),
    }
}

/// The map as this editor has it, into a file of its own in the maps folder.
fn save_copy(world: &mut World) -> Option<PathBuf> {
    let stem = {
        let c = world.resource::<Collab>();
        let n = c.map_name.trim();
        let n = n.rsplit(['/', '\\']).next().unwrap_or(n);
        let n = n.strip_suffix(".vmf").unwrap_or(n);
        let n: String = n.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        if n.is_empty() { "общая".to_string() } else { n }
    };
    let dir = crate::app::newmap::maps_dir().join(&stem);
    let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string());
    let path = free_copy_path(&dir, &stem, &crate::doc::chrono_stamp());
    let r = r.and_then(|_| super::client::request(world, CollabReq::SaveCopy { path: path.clone() }));
    let mut room = world.resource_mut::<Room>();
    match r {
        Ok(_) => {
            room.copy_note = Some(format!("Копия сохранена: {}", path.display()));
            crate::wlog!("общая правка: копия {}", path.display());
            Some(path)
        }
        Err(e) => {
            room.copy_note = Some(format!("Копия не сохранилась: {e}"));
            None
        }
    }
}

fn start_room(world: &mut World) {
    let map = match world.get_resource::<Editor>() {
        Some(e) if e.needs_save() => {
            world.resource_mut::<Room>().error = Some("Сначала сохраните карту".into());
            return;
        }
        Some(e) => e.doc.path.clone(),
        None => return,
    };
    let code = proto::new_code();
    let bind = std::env::var("WF_COLLAB_BIND").ok().filter(|b| !b.trim().is_empty()).unwrap_or_else(|| "0.0.0.0".into());
    let port = std::env::var("WF_COLLAB_PORT").ok().and_then(|p| p.parse::<u16>().ok()).unwrap_or(proto::DEFAULT_PORT);
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => {
            world.resource_mut::<Room>().error = Some(format!("Не найти сам редактор: {e}"));
            return;
        }
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--serve").arg(&map).args(["--bind", &bind, "--port", &port.to_string(), "--any-port", "--owned", "--code", &code]);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: the server has nothing to show
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            world.resource_mut::<Room>().error = Some(format!("Сервер общей правки не запустился: {e}"));
            return;
        }
    };
    let stdin = child.stdin.take();
    let (tx, rx) = mpsc::channel();
    if let Some(err) = child.stderr.take() {
        std::thread::Builder::new()
            .name("together-host-log".into())
            .spawn(move || {
                for line in std::io::BufReader::new(err).lines() {
                    let Ok(line) = line else { break };
                    if tx.send(line).is_err() {
                        break;
                    }
                    crate::idle::wake();
                }
            })
            .ok();
    }
    crate::wlog!("общая правка: сервер запущен (pid {}) для {}", child.id(), map.display());
    let name = world.resource::<Room>().name.trim().to_string();
    if !name.is_empty() {
        world.resource_mut::<crate::settings::Settings>().collab_name = name;
    }
    let mut r = world.resource_mut::<Room>();
    r.host = Some(Host { child, stdin, lines: Mutex::new(rx), port: None, code, map, joined: false, stopping: None, quit_after: false, tail: Vec::new() });
    r.ended = None;
    r.dlg = None;
    r.panel = true;
}

fn begin_stop(world: &mut World) {
    let mut r = world.resource_mut::<Room>();
    r.error = None;
    if let Some(h) = &mut r.host {
        if h.stopping.is_none() {
            h.stopping = Some((Stage::Flush, Instant::now()));
        }
    }
}

/// Runs the room's server process along: its first words (the port), the join of this editor, stopping.
fn drive(world: &mut World) {
    if let Some(ctx) = ctx_of(world) {
        let pick = ctx.data_mut(|d| d.remove_temp::<Option<Pick>>(pick_id()).flatten());
        if let Some(p) = pick {
            on_pick(world, &ctx, p);
        }
    }
    world.resource_scope(|world, mut r: Mut<Room>| srvui::sync(world, &mut r));
    poll_addrs(world);
    let on = super::active(world);
    let phase = world.resource::<Collab>().phase;
    {
        let mut r = world.resource_mut::<Room>();
        if r.joining && matches!(phase, Phase::Live | Phase::Refused | Phase::Off) {
            r.joining = false;
            if phase == Phase::Live {
                r.dlg = None;
                r.panel = true;
            }
        }
    }
    if world.resource::<Room>().host.is_none() {
        return;
    }
    // what the server says: its port once it listens, and the rest for the log and for errors
    let lines: Vec<String> = {
        let r = world.resource::<Room>();
        let h = r.host.as_ref().unwrap();
        let rx = h.lines.lock().unwrap();
        rx.try_iter().collect()
    };
    for l in &lines {
        // the log may be sent along with a bug report; the code stays in the window only
        if !kept_line(l) {
            crate::wlog!("сервер общей правки: код комнаты: (скрыт)");
        } else {
            crate::wlog!("сервер общей правки: {l}");
        }
    }
    let (join, code) = {
        let mut r = world.resource_mut::<Room>();
        let h = r.host.as_mut().unwrap();
        for l in lines {
            if let Some(rest) = l.split("слушаю ").nth(1) {
                h.port = rest.trim().rsplit(':').next().and_then(|p| p.parse().ok());
            }
            if kept_line(&l) {
                h.tail.push(l);
            }
            if h.tail.len() > 20 {
                h.tail.remove(0);
            }
        }
        let join = (!h.joined && h.stopping.is_none()).then_some(h.port).flatten();
        if join.is_some() {
            h.joined = true;
        }
        (join, h.code.clone())
    };
    if let Some(port) = join {
        let name = world.resource::<Room>().name.clone();
        if let Err(e) = super::client::request(world, CollabReq::Join { addr: format!("127.0.0.1:{port}"), code, name: Some(name) }) {
            world.resource_mut::<Room>().error = Some(e);
        }
    }
    let exited = {
        let mut r = world.resource_mut::<Room>();
        let h = r.host.as_mut().unwrap();
        h.child.try_wait().ok().flatten()
    };
    let stopping = world.resource::<Room>().host.as_ref().and_then(|h| h.stopping);
    match (stopping, exited) {
        (Some((Stage::Flush, at)), None) => {
            let quiet = world.resource::<Collab>().unsent() == 0 && world.get_resource::<Editor>().is_none_or(|e| e.doc.net_touched_any() == 0);
            if quiet || at.elapsed() > FLUSH_FOR || !on {
                // what did not reach the server is kept in a copy rather than dropped with the connection
                let kept = if quiet { None } else { save_copy(world) };
                let _ = super::client::request(world, CollabReq::Leave);
                if let Some(p) = kept {
                    world.resource_mut::<Room>().copy_note = Some(format!("Последние правки не дошли до сервера и сохранены в копию: {}", p.display()));
                }
                let mut r = world.resource_mut::<Room>();
                let h = r.host.as_mut().unwrap();
                if let Some(mut i) = h.stdin.take() {
                    let _ = i.write_all(b"stop\n");
                }
                h.stopping = Some((Stage::Ending, Instant::now()));
            }
        }
        (Some((Stage::Ending, at)), None) if at.elapsed() > STOP_FOR => {
            let mut r = world.resource_mut::<Room>();
            let h = r.host.as_mut().unwrap();
            let _ = h.child.kill();
            r.error = Some("Сервер общей правки не закончил сохранение за две минуты и остановлен. Правки остались в его журнале и вернутся при следующем запуске общей правки этой карты.".into());
        }
        (_, Some(status)) => ended(world, stopping.is_some(), status.code()),
        _ => {}
    }
}

/// The server process is gone: asked to (the map is saved, or says why not) or by itself.
fn ended(world: &mut World, asked: bool, code: Option<i32>) {
    let h = world.resource_mut::<Room>().host.take().unwrap();
    crate::wlog!("общая правка: сервер закончил работу (код {code:?})");
    if super::active(world) {
        let _ = super::client::request(world, CollabReq::Leave);
    }
    let saved = code == Some(0);
    let mut r = world.resource_mut::<Room>();
    r.panel = false;
    if !asked {
        r.ended = Some(match h.last_words() {
            Some(w) => format!("Сервер общей правки остановился: {w}"),
            None => "Сервер общей правки неожиданно закрылся".to_string(),
        });
        return;
    }
    if saved {
        r.dlg = None;
        if r.copy_note.as_ref().is_none_or(|n| !n.starts_with("Последние правки")) {
            r.copy_note = Some(format!("Общая правка закончена, карта сохранена: {}", h.map.display()));
        }
        drop(r);
        world.resource_mut::<Actions>().push(Action::Open { path: Some(h.map.clone()), fresh: false, force: true });
        if h.quit_after {
            world.write_message(AppExit::Success);
        }
    } else {
        r.dlg = Some(Dlg::Stop);
        r.error = Some(format!(
            "Карта не сохранена: {}. Правки остались в журнале общей правки и вернутся, когда вы снова начнёте общую правку этой карты.",
            h.tail.iter().rev().find(|l| !l.trim().is_empty()).map(|l| l.get(16..).filter(|_| h.last_words().is_none()).unwrap_or(l).to_string()).unwrap_or_else(|| "без объяснений".into())
        ));
    }
}

fn ctx_of(world: &mut World) -> Option<egui::Context> {
    let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
    let c = q.single_mut(world).ok()?;
    Some(c.into_inner().get_mut().clone())
}

// ------------------------------------------------------------------------------------------- addresses

fn find_addrs() -> Receiver<Vec<Addr>> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("together-addrs".into())
        .spawn(move || {
            let _ = tx.send(local_addrs());
            crate::idle::wake();
        })
        .ok();
    rx
}

fn poll_addrs(world: &mut World) {
    let got = {
        let r = world.resource::<Room>();
        let Some(rx) = &r.addrs_job else { return };
        let got = rx.lock().unwrap().try_recv();
        got
    };
    match got {
        Ok(v) => {
            let mut r = world.resource_mut::<Room>();
            r.addrs = v;
            r.addrs_job = None;
        }
        Err(mpsc::TryRecvError::Disconnected) => world.resource_mut::<Room>().addrs_job = None,
        Err(mpsc::TryRecvError::Empty) => {}
    }
}

/// The addresses of this computer friends can reach it at, own networks (Hamachi and the like) first.
pub fn local_addrs() -> Vec<Addr> {
    let mut out: Vec<Addr> = Vec::new();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let script = "Get-NetIPAddress -AddressFamily IPv4 -ErrorAction SilentlyContinue | ForEach-Object { $a = Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue; \"$($_.IPAddress)`t$($_.InterfaceAlias)`t$($a.InterfaceDescription)`t$($a.Status)\" }";
        let child = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(0x0800_0000).spawn();
        let mut text = String::new();
        if let Ok(mut c) = child {
            let out = c.stdout.take();
            let reader = std::thread::spawn(move || {
                let mut t = String::new();
                if let Some(mut o) = out {
                    let _ = std::io::Read::read_to_string(&mut o, &mut t);
                }
                t
            });
            // a stuck PowerShell gives way to the plain way below
            let until = Instant::now() + Duration::from_secs(10);
            while c.try_wait().ok().flatten().is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = c.kill();
            text = reader.join().unwrap_or_default();
        }
        {
            for line in text.lines() {
                let f: Vec<&str> = line.split('\t').collect();
                let (Some(ip), Some(alias)) = (f.first(), f.get(1)) else { continue };
                let desc = f.get(2).copied().unwrap_or("");
                if f.get(3).is_some_and(|s| !s.trim().is_empty() && !s.trim().eq_ignore_ascii_case("Up")) {
                    continue;
                }
                if let Some(a) = classify(ip.trim(), &format!("{alias} {desc}")) {
                    out.push(a);
                }
            }
        }
    }
    if out.is_empty() {
        // no adapter list: the address the system would use to go out
        if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if s.connect("192.0.2.1:9").is_ok() {
                if let Ok(a) = s.local_addr() {
                    if let Some(a) = classify(&a.ip().to_string(), "") {
                        out.push(a);
                    }
                }
            }
        }
    }
    out.sort_by_key(|a| (!a.own_net, a.ip.clone()));
    out.dedup_by(|a, b| a.ip == b.ip);
    out
}

fn classify(ip: &str, adapter: &str) -> Option<Addr> {
    let v4: std::net::Ipv4Addr = ip.parse().ok()?;
    if v4.is_loopback() || v4.is_link_local() || v4.is_unspecified() {
        return None;
    }
    let low = adapter.to_lowercase();
    let o = v4.octets();
    let (what, own) = if low.contains("hamachi") || (o[0] == 25 && adapter.is_empty()) {
        ("Hamachi".to_string(), true)
    } else if low.contains("zerotier") {
        ("ZeroTier".to_string(), true)
    } else if low.contains("radmin") || (o[0] == 26 && adapter.is_empty()) {
        ("Radmin VPN".to_string(), true)
    } else if low.contains("tailscale") {
        ("Tailscale".to_string(), true)
    } else if low.contains("vethernet") || low.contains("hyper-v") || low.contains("virtualbox") || low.contains("vmware") || low.contains("wsl") {
        return None;
    } else if v4.is_private() {
        ("домашняя сеть (тот же роутер или Wi-Fi)".to_string(), false)
    } else {
        ("интернет напрямую (у роутера нужен проброс порта)".to_string(), false)
    };
    Some(Addr { ip: ip.to_string(), what, own_net: own })
}

// ---------------------------------------------------------------------------------------------- windows

fn windows(world: &mut World) {
    let Some(ctx) = ctx_of(world) else { return };
    let c = world.resource::<Collab>();
    let on = !matches!(c.phase, Phase::Off | Phase::Refused);
    let server = c.mode == Mode::Accounts;
    let owner = c.role == Role::Owner;
    let online = matches!(c.phase, Phase::Live | Phase::NoMap);
    let hosting = world.resource::<Room>().host.is_some();
    let map = crate::app::has_map(world);
    ctx.data_mut(|d| d.insert_temp(menu_id(), MenuView { on: on || hosting, hosting, map, server, owner, online }));
    held_labels(world, &ctx);
    banner(world, &ctx);
    match world.resource::<Room>().dlg {
        Some(Dlg::Start) => start_window(world, &ctx),
        Some(Dlg::Join) => join_window(world, &ctx),
        Some(d @ (Dlg::Server | Dlg::Trust | Dlg::Upload | Dlg::NoMap | Dlg::Password)) => {
            world.resource_scope(|world, mut r: Mut<Room>| srvui::show(world, &ctx, &mut r, d));
        }
        Some(Dlg::Leave) => leave_window(world, &ctx),
        Some(Dlg::Stop) => stop_window(world, &ctx),
        None => {}
    }
    if world.resource::<Room>().panel {
        people_window(world, &ctx);
    }
}

/// Where the room's windows go: the 3D view's area, or the whole window on the start screen (no view there).
fn area(ctx: &egui::Context) -> egui::Rect {
    let r = theme::work_rect();
    if r.is_finite() && r.width() > 200.0 && r.height() > 200.0 { r } else { ctx.viewport_rect() }
}

fn color32(c: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

/// A round mark in a person's colour (the fonts have no dot glyph that every system shows the same).
fn dot(ui: &mut egui::Ui, c: [u8; 3]) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 5.0, color32(c));
}

fn copy_row(ui: &mut egui::Ui, room: &mut Room, mark: &str, label: &str, value: &str, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(value).monospace().size(15.0).strong());
        let fresh = room.copied.as_ref().is_some_and(|(m, t)| m == mark && t.elapsed() < Duration::from_secs(2));
        let r = ui.button(if fresh { "Скопировано" } else { "Копировать" });
        theme::mark(ui.ctx(), format!("together:copy:{mark}"), r.rect);
        if r.clicked() {
            ui.ctx().copy_text(value.to_string());
            room.copied = Some((mark.to_string(), Instant::now()));
        }
    });
    ui.label(theme::faint(label));
    if !hint.is_empty() {
        ui.label(theme::faint(hint));
    }
}

/// Address lines for friends: own networks first, then the home network, with the port when it is not
/// the usual one.
fn addr_rows(ui: &mut egui::Ui, room: &mut Room, port: Option<u16>) {
    let suffix = port.filter(|p| *p != proto::DEFAULT_PORT).map(|p| format!(":{p}")).unwrap_or_default();
    if room.addrs_job.is_some() {
        ui.label(theme::faint("ищу адреса этого компьютера…"));
    }
    if room.addrs.is_empty() && room.addrs_job.is_none() {
        ui.label(theme::dim("Адрес этого компьютера не нашёлся: посмотрите его в Hamachi или в настройках сети"));
    }
    let list = room.addrs.clone();
    for (k, a) in list.iter().enumerate() {
        copy_row(ui, room, &format!("addr{k}"), &a.what, &format!("{}{suffix}", a.ip), "");
    }
    if !list.iter().any(|a| a.own_net) {
        ui.label(egui::RichText::new(OPEN_NET).color(theme::WARN).size(12.0));
    } else {
        ui.label(theme::faint(format!("Через Hamachi и подобные — надёжнее; {OPEN_NET}")));
    }
}

fn start_window(world: &mut World, ctx: &egui::Context) {
    let needs_save = world.get_resource::<Editor>().is_some_and(|e| e.needs_save());
    let map_name = world.get_resource::<Editor>().map(|e| e.doc.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).unwrap_or_default();
    let mut go = false;
    let mut save = false;
    let mut close = false;
    {
        let mut room = world.resource_mut::<Room>();
        let room = &mut *room;
        egui::Modal::new(egui::Id::new("together_start")).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.label(egui::RichText::new("Начать общую правку").strong().size(16.0));
            ui.label(format!("Друзья подключатся к карте «{map_name}» и будут править её вместе с вами. Карту хранит и сохраняет этот редактор: пока идёт общая правка, не закрывайте его."));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Ваше имя");
                let r = ui.add(egui::TextEdit::singleline(&mut room.name).desired_width(200.0).char_limit(32));
                theme::mark(ui.ctx(), "together:start:name", r.rect);
            });
            ui.add_space(6.0);
            ui.label(theme::dim(FIREWALL));
            if let Some(e) = &room.error {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if needs_save {
                    let b = ui.add(egui::Button::new(egui::RichText::new("Сохранить карту").color(theme::ACCENT)));
                    theme::mark(ui.ctx(), "together:start:save", b.rect);
                    if b.clicked() {
                        save = true;
                    }
                    ui.label(theme::dim("сначала — общая правка начинается с сохранённой карты"));
                } else {
                    let b = ui.add(egui::Button::new(egui::RichText::new("Начать").color(theme::ACCENT)));
                    theme::mark(ui.ctx(), "together:start:go", b.rect);
                    if b.clicked() {
                        go = true;
                    }
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "together:start:cancel", b.rect);
                if b.clicked() {
                    close = true;
                }
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            room.dlg = None;
            room.error = None;
        }
    }
    if save {
        world.resource_mut::<Actions>().push(Action::Save { path: None });
        world.resource_mut::<Room>().error = None;
    }
    if go {
        start_room(world);
    }
}

fn join_window(world: &mut World, ctx: &egui::Context) {
    let (phase, refusal, note) = {
        let c = world.resource::<Collab>();
        (c.phase, c.refusal.clone(), c.notes.back().map(|n| n.1.clone()))
    };
    let mut go = false;
    let mut close = false;
    {
        let mut room = world.resource_mut::<Room>();
        let room = &mut *room;
        let busy = room.joining && matches!(phase, Phase::Connecting | Phase::Hello | Phase::Loading);
        egui::Modal::new(egui::Id::new("together_join")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            ui.label(egui::RichText::new("Подключиться к общей правке").strong().size(16.0));
            ui.label(theme::dim("Адрес и код комнаты скажет тот, кто начал общую правку."));
            ui.add_space(6.0);
            egui::Grid::new("together_join_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Адрес");
                let r = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut room.addr).hint_text("например 25.12.34.56").desired_width(240.0));
                theme::mark(ui.ctx(), "together:join:addr", r.rect);
                ui.end_row();
                ui.label("Код комнаты");
                let r = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut room.code).hint_text("8 букв и цифр").desired_width(240.0).char_limit(24));
                theme::mark(ui.ctx(), "together:join:code", r.rect);
                ui.end_row();
                ui.label("Ваше имя");
                let r = ui.add_enabled(!busy, egui::TextEdit::singleline(&mut room.name).desired_width(240.0).char_limit(32));
                theme::mark(ui.ctx(), "together:join:name", r.rect);
                ui.end_row();
            });
            ui.add_space(4.0);
            if busy {
                let what = match phase {
                    Phase::Connecting => "подключаюсь…",
                    Phase::Hello => "вхожу…",
                    _ => "получаю карту…",
                };
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(what);
                });
            } else if let Some(e) = room.error.clone().or_else(|| (room.joining || phase == Phase::Refused).then(|| refusal.clone()).flatten()) {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            } else if phase == Phase::Refused {
                if let Some(n) = &note {
                    ui.label(egui::RichText::new(n).color(theme::WARN));
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let b = ui.add_enabled(!busy, egui::Button::new(egui::RichText::new("Подключиться").color(theme::ACCENT)));
                theme::mark(ui.ctx(), "together:join:go", b.rect);
                if b.clicked() || (!busy && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    go = true;
                }
                let b = ui.button(if busy { "Прервать" } else { "Отмена" });
                theme::mark(ui.ctx(), "together:join:cancel", b.rect);
                if b.clicked() {
                    close = true;
                }
            });
        });
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    }
    if close {
        if world.resource::<Room>().joining {
            let _ = super::client::request(world, CollabReq::Leave);
        }
        let mut r = world.resource_mut::<Room>();
        r.dlg = None;
        r.joining = false;
        r.error = None;
    }
    if go {
        let (addr, code, name) = {
            let r = world.resource::<Room>();
            (r.addr.trim().to_string(), r.code.trim().to_string(), r.name.trim().to_string())
        };
        let err = if addr.is_empty() {
            Some("Впишите адрес".to_string())
        } else if proto::norm_code(&code).len() < 6 {
            Some("Впишите код комнаты: не меньше 6 букв и цифр".to_string())
        } else {
            if world.resource::<Collab>().phase == Phase::Refused {
                let _ = super::client::request(world, CollabReq::Leave);
            }
            super::client::request(world, CollabReq::Join { addr: addr.clone(), code, name: Some(name.clone()) }).err()
        };
        if err.is_none() {
            let mut s = world.resource_mut::<crate::settings::Settings>();
            s.collab_addr = addr;
            if !name.is_empty() {
                s.collab_name = name;
            }
        }
        let mut r = world.resource_mut::<Room>();
        r.joining = err.is_none();
        r.error = err;
    }
}

fn leave_window(world: &mut World, ctx: &egui::Context) {
    let mut leave = None;
    let mut close = false;
    let server = world.resource::<Collab>().mode == Mode::Accounts;
    let has_map = crate::app::has_map(world);
    {
        let room = world.resource::<Room>();
        egui::Modal::new(egui::Id::new("together_leave")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            let title = if server { "Отключиться от сервера?" } else { "Отключиться от общей правки?" };
            ui.label(egui::RichText::new(title).strong().size(16.0));
            if server {
                if has_map { ui.label("Открытая карта останется у вас. Её можно сохранить в отдельный файл."); }
            } else {
                ui.label("Общую карту хранит тот, кто её начал. Свою копию карты, как она у вас сейчас, можно сохранить и править дальше одному.");
            }
            if let Some(n) = &room.copy_note {
                ui.label(theme::dim(n));
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if has_map {
                    let b = ui.add(egui::Button::new(egui::RichText::new("Сохранить копию и отключиться").color(theme::ACCENT)));
                    theme::mark(ui.ctx(), "together:leave:copy", b.rect);
                    if b.clicked() { leave = Some(true); }
                }
                let b = ui.button(if has_map { "Отключиться без копии" } else { "Отключиться" });
                theme::mark(ui.ctx(), "together:leave:plain", b.rect);
                if b.clicked() {
                    leave = Some(false);
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "together:leave:cancel", b.rect);
                if b.clicked() {
                    close = true;
                }
            });
        });
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if close {
        world.resource_mut::<Room>().dlg = None;
    }
    if let Some(copy) = leave {
        let path = if copy { save_copy(world) } else { None };
        if copy && path.is_none() {
            return;
        }
        let _ = super::client::request(world, CollabReq::Leave);
        let mut r = world.resource_mut::<Room>();
        r.dlg = None;
        r.panel = false;
        if let Some(p) = path {
            world.resource_mut::<Actions>().push(Action::Open { path: Some(p), fresh: false, force: true });
        }
    }
}

fn stop_window(world: &mut World, ctx: &egui::Context) {
    let mut stop = false;
    let mut close = false;
    let mut quit_anyway = false;
    {
        let room = world.resource::<Room>();
        let h = room.host.as_ref();
        let stopping = h.and_then(|h| h.stopping);
        let quit = h.is_some_and(|h| h.quit_after);
        let people = world.resource::<Collab>().peers.len();
        egui::Modal::new(egui::Id::new("together_stop")).show(ctx, |ui| {
            ui.set_max_width(440.0);
            let title = if quit { "Закрыть редактор и общую правку?" } else { "Закончить общую правку?" };
            ui.label(egui::RichText::new(title).strong().size(16.0));
            if h.is_some() {
                let who = if people > 0 { format!("Друзья ({people}) отключатся; их копии останутся у них. ") } else { String::new() };
                ui.label(format!("Этот редактор хранит общую карту. {who}Карта сохранится в свой файл."));
            }
            if let Some(e) = &room.error {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            }
            ui.add_space(8.0);
            match stopping {
                Some((Stage::Flush, _)) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("отправляю последние правки…");
                    });
                }
                Some((Stage::Ending, _)) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("сохраняю карту…");
                    });
                }
                None => {
                    ui.horizontal(|ui| {
                        if h.is_some() {
                            let text = if quit { "Сохранить и закрыть" } else { "Сохранить и закончить" };
                            let b = ui.add(egui::Button::new(egui::RichText::new(text).color(theme::ACCENT)));
                            theme::mark(ui.ctx(), "together:stop:go", b.rect);
                            if b.clicked() {
                                stop = true;
                            }
                        } else if quit {
                            let b = ui.button("Закрыть без сохранения");
                            theme::mark(ui.ctx(), "together:stop:quit", b.rect);
                            if b.clicked() {
                                quit_anyway = true;
                            }
                        }
                        let b = ui.button("Отмена");
                        theme::mark(ui.ctx(), "together:stop:cancel", b.rect);
                        if b.clicked() {
                            close = true;
                        }
                    });
                }
            }
        });
        if stopping.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
    }
    if close {
        let mut r = world.resource_mut::<Room>();
        r.dlg = None;
        r.error = None;
        if let Some(h) = &mut r.host {
            h.quit_after = false;
        }
    }
    if stop {
        begin_stop(world);
    }
    if quit_anyway {
        world.resource_mut::<Actions>().discard_on_exit = true;
        world.write_message(AppExit::Success);
    }
}

fn people_window(world: &mut World, ctx: &egui::Context) {
    let c = world.resource::<Collab>();
    let (phase, role, server) = (c.phase, c.role, c.mode == Mode::Accounts);
    let addr = c.addr.clone();
    let title = if server {
        format!("Сервер: {}", if c.server_name.is_empty() { &addr } else { &c.server_name })
    } else {
        "Общая правка".into()
    };
    let me = c.me.as_ref().map(|p| (p.name.clone(), p.color)).or_else(|| (phase == Phase::NoMap).then(|| (c.name.clone(), [226, 176, 92])));
    let peers: Vec<_> = c.peers.values().map(|p| (p.peer.name.clone(), p.peer.color, p.peer.role)).collect();
    let role_note = c.last_role_note.clone();
    let notes = c.notes.iter().rev().filter(|n| !n.1.starts_with("подключаюсь") && Some(&n.1) != role_note.as_ref()).take(3).map(|n| n.1.clone()).collect::<Vec<_>>();
    let lost_for = c.lost_since.map(|t| t.elapsed().as_secs());
    let mut open = true;
    let mut stop = false;
    let mut leave = false;
    world.resource_scope(|world, mut room: Mut<Room>| {
        let icons = &world.resource::<crate::ui::UiState>().icons;
        let room = &mut *room;
        let host = room.host.as_ref().map(|h| (h.port, h.code.clone()));
        egui::Window::new(title)
            .id(egui::Id::new("together_people"))
            .open(&mut open)
            .resizable(false)
            .default_width(360.0)
            .max_width(360.0)
            .max_height((ctx.content_rect().height() - 64.0).max(120.0))
            .vscroll(true)
            .default_pos(area(ctx).right_top() + egui::vec2(-380.0, 110.0))
            .constrain_to(area(ctx))
            .show(ctx, |ui| {
                let state = match phase {
                    Phase::Trust => "жду подтверждения отпечатка сервера".to_string(),
                    Phase::NoMap => "на сервере пока нет карты".to_string(),
                    Phase::Live => "на связи".to_string(),
                    Phase::Lost => format!("нет связи {} с — пробую снова", lost_for.unwrap_or(0)),
                    Phase::Connecting | Phase::Hello => "подключаюсь…".to_string(),
                    Phase::Loading => "получаю карту…".to_string(),
                    Phase::Refused => "не подключено".to_string(),
                    Phase::Off => if room.host.is_some() { "запускаю…".to_string() } else { "не подключено".to_string() },
                };
                ui.label(theme::dim(state));
                theme::section(ui, if server { "Кто на сервере" } else { "Кто правит" });
                if let Some((name, col)) = &me {
                    ui.horizontal_wrapped(|ui| {
                        dot(ui, *col);
                        ui.label(format!("{name} (вы)"));
                        if server { ui.label(theme::dim(role.word())); }
                    });
                }
                if server && role == Role::Viewer {
                    ui.colored_label(theme::ACCENT, "Вы зритель: смотреть можно, менять карту нельзя.");
                }
                if let Some(text) = &role_note { ui.label(theme::dim(text)); }
                for (k, (n, col, role)) in peers.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        dot(ui, *col);
                        let r = ui.label(n);
                        theme::mark(ui.ctx(), format!("together:person:{k}"), r.rect);
                        if server { ui.label(theme::dim(role.word())); }
                    });
                }
                if peers.is_empty() && phase == Phase::Live {
                    ui.label(theme::faint("пока больше никого"));
                }
                if let Some((port, code)) = &host {
                    theme::section(ui, "Позвать друзей");
                    ui.label(theme::dim("Скажите им адрес и код. В Rusty Hammer выберите «Править вместе» → «Подключиться к комнате…»."));
                    addr_rows(ui, room, *port);
                    copy_row(ui, room, "code", "код комнаты", code, "");
                } else if !addr.is_empty() {
                    ui.label(theme::faint(format!("сервер: {addr}")));
                }
                if !notes.is_empty() {
                    theme::section(ui, "Последнее");
                    for n in &notes {
                        ui.label(theme::faint(n));
                    }
                }
                if let Some(n) = &room.copy_note {
                    ui.label(theme::dim(n));
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if server && role == Role::Owner && matches!(phase, Phase::Live | Phase::NoMap) {
                        let b = theme::chip(ui, icons, Some(Icon::Invite), "Пригласить…", None, false);
                        theme::mark(ui.ctx(), "together:panel:invite", b.rect);
                        if b.clicked() { ctx.data_mut(|d| d.insert_temp(pick_id(), Some(Pick::Admin))); }
                    }
                    if room.host.is_some() {
                        let b = ui.button("Закончить общую правку…");
                        theme::mark(ui.ctx(), "together:panel:stop", b.rect);
                        if b.clicked() {
                            stop = true;
                        }
                    } else {
                        let b = ui.button("Отключиться…");
                        theme::mark(ui.ctx(), "together:panel:leave", b.rect);
                        if b.clicked() {
                            leave = true;
                        }
                    }
                });
            });
    });
    let mut r = world.resource_mut::<Room>();
    if !open {
        r.panel = false;
    }
    if stop {
        r.dlg = Some(Dlg::Stop);
    }
    if leave {
        r.dlg = Some(Dlg::Leave);
    }
}

/// A line across the top of the view while the connection is down or the room has ended.
fn banner(world: &mut World, ctx: &egui::Context) {
    let c = world.resource::<Collab>();
    let (phase, server) = (c.phase, c.mode == Mode::Accounts);
    let (had_map, addr) = (c.cache.is_some(), &c.addr);
    let lost_for = c.lost_since.map(|t| t.elapsed().as_secs());
    let refusal = c.refusal.as_deref().unwrap_or_default();
    let changed = refusal == super::client::CHANGED_FINGERPRINT;
    let ended = world.resource::<Room>().ended.clone();
    if server && matches!(world.resource::<Room>().dlg, Some(Dlg::Server | Dlg::Trust)) { return; }
    let text = match (phase, &ended) {
        (Phase::Refused, _) if server => {
            let mut text = if changed { format!("{} {}", srvui::CHANGED_TITLE, srvui::CHANGED_HELP) } else { refusal.to_owned() };
            if had_map { text.push_str(" Карта осталась у вас. Нажмите «Сохранить копию себе», чтобы сохранить её в отдельный файл."); }
            Some(text)
        }
        (Phase::Lost, _) if server && (!had_map || c.role == Role::Viewer) => Some(format!(
            "Нет связи с сервером ({addr}) уже {} с. Пробую подключиться снова.", lost_for.unwrap_or(0)
        )),
        (Phase::Lost, _) => Some(format!(
            "Нет связи с общей правкой ({addr}) уже {} с. Пробую снова каждые 3 с. Работайте дальше: правки уйдут, когда связь вернётся.",
            lost_for.unwrap_or(0)
        )),
        (Phase::Refused, _) if had_map => Some(format!(
            "Общая правка закончилась: {}. Карта на экране — ваша копия; «Сохранить копию себе», чтобы она не пропала.",
            refusal
        )),
        (_, Some(e)) => Some(format!("{e}. Карта на экране — ваша копия.")),
        _ => None,
    };
    let Some(text) = text else { return };
    let mut copy = false;
    let mut dismiss = false;
    let mut reconnect = false;
    let width = (ctx.content_rect().width() - 48.0).min(460.0);
    let at = area(ctx).center_top() + egui::vec2(-width / 2.0, 8.0);
    egui::Area::new(egui::Id::new("together_banner")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
        egui::Frame::new().fill(egui::Color32::from_rgb(70, 46, 30)).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_max_width(width);
            let r = ui.label(egui::RichText::new(&text).color(egui::Color32::WHITE));
            theme::mark(ui.ctx(), "together:banner", r.rect);
            // a server that went down for good looks the same as a slow network: after a while the copy is offered
            if phase != Phase::Lost || lost_for.is_some_and(|s| s >= 10) {
                ui.horizontal_wrapped(|ui| {
                    if changed {
                        let b = ui.button("Подключиться заново…");
                        theme::mark(ui.ctx(), "together:banner:reconnect", b.rect);
                        reconnect = b.clicked();
                    }
                    if had_map || ended.is_some() {
                        let b = ui.button("Сохранить копию себе");
                        theme::mark(ui.ctx(), "together:banner:copy", b.rect);
                        copy = b.clicked();
                    }
                    // while it still tries to get back, hiding would drop the edits waiting to go out
                    if phase != Phase::Lost {
                        let b = ui.button("Скрыть");
                        theme::mark(ui.ctx(), "together:banner:hide", b.rect);
                        dismiss = b.clicked();
                    }
                });
            }
        });
    });
    if reconnect { open_server(ctx); }
    if copy {
        if let Some(p) = save_copy(world) {
            let _ = super::client::request(world, CollabReq::Leave);
            world.resource_mut::<Room>().ended = None;
            world.resource_mut::<Actions>().push(Action::Open { path: Some(p), fresh: false, force: true });
        }
    }
    if dismiss {
        let _ = super::client::request(world, CollabReq::Leave);
        world.resource_mut::<Room>().ended = None;
    }
}

/// «занято: Имя» over what each of the others holds.
fn held_labels(world: &mut World, ctx: &egui::Context) {
    let Some(view) = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_rect) else { return };
    let spots = super::client::held_spots(world);
    if spots.is_empty() {
        return;
    }
    let Some((cam, gt)) = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>().iter(world).next().map(|(c, g)| (c.clone(), *g)) else { return };
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2()).shrink(4.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("together_held"))).with_clip_rect(view);
    let font = egui::FontId::proportional(13.0);
    for (k, (at, name, col)) in spots.iter().enumerate() {
        let Ok(s) = cam.world_to_viewport(&gt, *at) else { continue };
        let p = egui::pos2(s.x / zoom, s.y / zoom);
        if !view.contains(p) {
            continue;
        }
        let gal = painter.layout_no_wrap(format!("занято: {name}"), font.clone(), egui::Color32::WHITE);
        let r = egui::Rect::from_center_size(p, gal.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(r, 4, egui::Color32::from_black_alpha(170));
        painter.rect_stroke(r, 4, egui::Stroke::new(1.5, color32(*col)), egui::StrokeKind::Outside);
        painter.galley(r.min + egui::vec2(6.0, 3.0), gal, egui::Color32::WHITE);
        theme::mark(ctx, format!("together:held:{k}"), r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_of_the_same_second_gets_a_name_of_its_own() {
        let dir = std::env::temp_dir().join(format!("rh_copy_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = free_copy_path(&dir, "karta", "20261203-061500");
        std::fs::write(&a, "x").unwrap();
        let b = free_copy_path(&dir, "karta", "20261203-061500");
        assert_ne!(a, b);
        std::fs::write(&b, "y").unwrap();
        let c = free_copy_path(&dir, "karta", "20261203-061500");
        assert!(c != a && c != b && c.to_string_lossy().ends_with("-3.vmf"), "{c:?}");
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "x");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_room_code_is_never_the_last_words() {
        let lines = ["общая правка: порт 127.0.0.1:41414", "код комнаты: KQ7M3XPA"];
        let tail: Vec<String> = lines.iter().map(|s| s.to_string()).filter(|l| kept_line(l)).collect();
        assert_eq!(tail.len(), 1);
        assert!(last_words(&tail).is_some_and(|w| !w.contains("KQ7M3XPA")));
        let journal = vec!["20261203-052353 пришёл user с 127.0.0.1".to_string()];
        assert_eq!(last_words(&journal), None);
    }
}
