//! One editor window per data folder. Started again while a window keeps the tab list, the editor does not
//! open a second window holding a single map: it asks that window to come forward and open the map it was
//! given in a new tab, and quits once the map is on its way.
//!
//! Files in the tabs folder carry the talk. The keeper writes `keeper.json` (who it is, whether it takes
//! requests, what content it was started with). A start writes `open-<id>.json` and waits for
//! `reply-<id>.json`: «queued» while the keeper is busy, then «done» or «refused». A keeper that dies lets
//! go of `tabs.lock`, and a waiting start opens a window of its own at once.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde::{Deserialize, Serialize};

use crate::actions::{Action, Actions};
use crate::wlog;

const V: u32 = 1;
const ASK: &str = "open-";
const REPLY: &str = "reply-";
const KEEPER: &str = "keeper.json";
const EVERY: Duration = Duration::from_millis(500);
/// Past this with no word from the keeper, the start opens a window of its own.
const WAIT: Duration = Duration::from_secs(20);
/// A request, a reply or a leftover older than this is from a start that is gone.
const STALE_S: u64 = 60;
const MAX_BYTES: u64 = 4096;
const MAX_AT_ONCE: usize = 8;

/// What a start asks of the window already open.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "want", content = "path", rename_all = "snake_case")]
pub enum Want {
    /// Just come forward.
    Show,
    Map(PathBuf),
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Keeper {
    v: u32,
    pid: u32,
    session: String,
    accepts: bool,
    fp: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Ask {
    v: u32,
    id: String,
    /// The keeper's session the start saw: a keeper started since does not act on it.
    to: String,
    want: Want,
    pid: u32,
    at: u64,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum State {
    Queued,
    Done,
    Refused,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
struct Reply {
    v: u32,
    id: String,
    session: String,
    state: State,
    #[serde(default)]
    why: Option<String>,
}

fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn fresh(at: u64) -> bool {
    now_s().abs_diff(at) <= STALE_S
}

/// The tabs folder, the same one [`crate::tabs`] uses once the data folder is set up.
fn dir() -> PathBuf {
    crate::crashcopy::default_dir().with_file_name("tabs")
}

/// What a window was started with that changes what it shows: two starts with different ones are two
/// editors, not one.
pub fn fingerprint(mount: Option<&Path>, gmod: Option<&Path>) -> String {
    let mut parts: Vec<String> = std::env::vars_os()
        .filter_map(|(k, v)| {
            let k = k.to_string_lossy().to_string();
            (k.starts_with("WF_") && k != "WF_HANDOFF_ACCEPT").then(|| format!("{k}={}", v.to_string_lossy()))
        })
        .collect();
    parts.sort();
    parts.push(format!("mount={}", mount.map(|p| p.display().to_string()).unwrap_or_default()));
    parts.push(format!("gmod={}", gmod.map(|p| p.display().to_string()).unwrap_or_default()));
    // FNV-1a: stable across builds and runs, unlike the std hasher
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in parts.join("\n").bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn write_json<T: Serialize>(file: &Path, v: &T) -> Result<(), String> {
    let tmp = file.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string(v).unwrap_or_default()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, file).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", file.display())
    })
}

fn read_json<T: for<'a> Deserialize<'a>>(file: &Path) -> Option<T> {
    let meta = std::fs::metadata(file).ok()?;
    if meta.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

fn ask_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{ASK}{id}.json"))
}

fn reply_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{REPLY}{id}.json"))
}

/// The card of the window holding the lock. A keeper that has just started may not have written it yet, and
/// the one left by an earlier keeper names another process; the lock file is emptied before its pid is
/// written. So both are read again for a while until they agree.
#[cfg(windows)]
fn read_keeper(dir: &Path) -> Option<Keeper> {
    for _ in 0..20 {
        let pid: Option<u32> = std::fs::read_to_string(dir.join("tabs.lock")).ok().and_then(|t| t.trim().parse().ok());
        let k = read_json::<Keeper>(&dir.join(KEEPER));
        if k.as_ref().is_some_and(|k| Some(k.pid) == pid) {
            return k;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// At start, before any window: true when the window that keeps the tab list took this start's request
/// and this process is to quit. False when this start opens a window of its own: nobody keeps the list
/// (this one does from now on), the keeper takes no requests or was started otherwise, refused, did not
/// answer, or went away.
#[cfg(windows)]
pub fn pass_on(want: Want, fp: &str) -> bool {
    let dir = dir();
    if crate::tabs::claim_early(&dir) {
        return false;
    }
    let own = |why: &str| {
        wlog!("окно: открываю своё окно — {why}");
        false
    };
    let Some(k) = read_keeper(&dir) else { return own("открытое окно не сообщило о себе (другая версия редактора или оно только запускается)") };
    if k.v != V {
        return own("открыто окно другой версии редактора");
    }
    if !k.accepts {
        return own("открытое окно не принимает карты (окно проверки, скрытое или закрывается)");
    }
    if k.fp != fp {
        return own("открытое окно запущено с другими настройками");
    }
    let id = format!("{:x}-{:x}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let what = match &want {
        Want::Show => "показать окно".to_string(),
        Want::Map(p) => format!("открыть {}", p.display()),
    };
    let want = match want {
        Want::Map(p) => Want::Map(std::path::absolute(&p).unwrap_or(p)),
        w => w,
    };
    // the right to come forward is the started program's: handed over before the keeper can act
    allow_foreground(k.pid);
    let ask = ask_file(&dir, &id);
    let reply = reply_file(&dir, &id);
    if let Err(e) = write_json(&ask, &Ask { v: V, id: id.clone(), to: k.session.clone(), want, pid: std::process::id(), at: now_s() }) {
        return own(&format!("просьбу записать не удалось: {e}"));
    }
    let gone = |own_window: bool| {
        let _ = std::fs::remove_file(&ask);
        let _ = std::fs::remove_file(&reply);
        own_window
    };
    let t = Instant::now();
    let mut queued = false;
    let mut taken_at: Option<Instant> = None;
    loop {
        if let Some(r) = read_json::<Reply>(&reply).filter(|r| r.id == id && r.session == k.session) {
            match r.state {
                State::Done => {
                    wlog!("окно: редактор уже открыт (процесс {}), он выполнил просьбу «{what}»", k.pid);
                    gone(false);
                    return true;
                }
                State::Refused => {
                    gone(false);
                    return own(&format!("открытое окно отказало: {}", r.why.unwrap_or_default()));
                }
                State::Queued if !queued => {
                    queued = true;
                    wlog!("окно: открытое окно (процесс {}) приняло просьбу «{what}» и выполнит её, когда освободится", k.pid);
                }
                State::Queued => {}
            }
        }
        // the keeper went away: its lock is free, and this start keeps the list from now on
        if crate::tabs::claim_early(&dir) {
            gone(false);
            return own("открытое окно закрылось, не ответив");
        }
        if !queued && t.elapsed() > WAIT {
            match std::fs::remove_file(&ask) {
                Ok(()) => return own(&format!("открытое окно не ответило за {} с", WAIT.as_secs())),
                // taken a moment ago: its reply gets a little longer
                Err(_) if taken_at.is_none() => taken_at = Some(Instant::now()),
                Err(_) if taken_at.is_some_and(|a| a.elapsed() > Duration::from_secs(3)) => return own("открытое окно взяло просьбу, но не ответило"),
                Err(_) => {}
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Elsewhere the lock file locks nothing between processes: every start is a window of its own.
#[cfg(not(windows))]
pub fn pass_on(_want: Want, _fp: &str) -> bool {
    false
}

static ME: Mutex<Option<Keeper>> = Mutex::new(None);

/// The window keeping the list says who it is and whether it takes requests; leftovers of starts long gone
/// are cleared.
pub fn announce(accepts: bool, fp: String) {
    let dir = crate::tabs::folder();
    let session = format!("{:x}-{:x}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let k = Keeper { v: V, pid: std::process::id(), session, accepts: accepts && cfg!(windows), fp };
    if let Err(e) = write_json(&dir.join(KEEPER), &k) {
        wlog!("окно: не записано, кто ведёт вкладки: {e}");
    }
    wlog!("окно: {}", if k.accepts { "карты из нового запуска редактора открываются здесь" } else { "карты из нового запуска сюда не передаются" });
    *ME.lock().unwrap_or_else(|e| e.into_inner()) = Some(k);
    sweep(&dir);
}

fn me() -> Option<Keeper> {
    ME.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn stop_accepting() {
    set_accepts(&crate::tabs::folder(), false);
}

/// Whether the card changed: a window started not taking requests never begins to.
fn set_accepts(dir: &Path, on: bool) -> bool {
    let mut g = ME.lock().unwrap_or_else(|e| e.into_inner());
    let Some(k) = g.as_mut().filter(|k| k.accepts != on) else { return false };
    k.accepts = on;
    let _ = write_json(&dir.join(KEEPER), k);
    true
}

/// Taking requests was stopped for a quit that can still be called off: «Сохранить и выйти» whose save failed.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// While the editor is on its way out nothing is taken and what waits is refused; once the quit is called off
/// requests are taken again. True while quitting.
fn follow_quit(dir: impl Fn() -> PathBuf, quitting: bool, q: &mut Queue) -> bool {
    if quitting {
        if me().is_some_and(|k| k.accepts) && set_accepts(&dir(), false) {
            PAUSED.store(true, Ordering::Relaxed);
        }
        for w in q.asks.drain(..) {
            reply(&w.ask.id, State::Refused, Some("редактор закрывается".into()));
        }
        return true;
    }
    if PAUSED.swap(false, Ordering::Relaxed) && set_accepts(&dir(), true) {
        wlog!("окно: выход отменён, карты из нового запуска снова открываются здесь");
    }
    false
}

fn sweep(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let ours = name.starts_with(ASK) || name.starts_with(REPLY);
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).is_some_and(|a| a.as_secs() > STALE_S);
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn reply(id: &str, state: State, why: Option<String>) {
    let Some(k) = me() else { return };
    let _ = write_json(&reply_file(&crate::tabs::folder(), id), &Reply { v: V, id: id.into(), session: k.session, state, why });
}

/// Takes the requests made to this session. Each is claimed by renaming it first, so one its start has just
/// given up on and removed is never acted on.
fn take_asks(dir: &Path, session: &str) -> Vec<Ask> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with(ASK) || !name.ends_with(".json") {
            continue;
        }
        if out.len() >= MAX_AT_ONCE {
            break;
        }
        let taken = e.path().with_extension("taken");
        if std::fs::rename(e.path(), &taken).is_err() {
            continue;
        }
        let ask = read_json::<Ask>(&taken);
        let _ = std::fs::remove_file(&taken);
        let Some(a) = ask else {
            wlog!("окно: просьба {name} не читается");
            continue;
        };
        let refuse = if a.v != V {
            Some("другая версия редактора")
        } else if a.to != session {
            Some("просьба другому окну")
        } else if !fresh(a.at) {
            Some("просьба устарела")
        } else if matches!(&a.want, Want::Map(p) if !p.is_absolute() || !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmf"))) {
            Some("это не карта .vmf")
        } else {
            None
        };
        match refuse {
            Some(why) => {
                wlog!("окно: просьба процесса {} отклонена: {why}", a.pid);
                if a.v == V {
                    reply(&a.id, State::Refused, Some(why.into()));
                }
            }
            None => out.push(a),
        }
    }
    out
}

/// Any modal question of the interface was up last frame.
static MODAL: AtomicBool = AtomicBool::new(false);

fn note_modal(mut c: bevy_egui::EguiContexts) {
    if let Ok(ctx) = c.ctx_mut() {
        MODAL.store(ctx.memory(|m| m.top_modal_layer().is_some()), Ordering::Relaxed);
    }
}

struct Waiting {
    ask: Ask,
    /// The map's file, looked at off the main thread: a network path must not stall the window.
    checked: Option<Mutex<mpsc::Receiver<Result<(), String>>>>,
    told: bool,
}

#[derive(Resource, Default)]
struct Queue {
    next: Option<Instant>,
    asks: Vec<Waiting>,
    /// Restore the window, then bring it forward a frame later.
    forward: u8,
}

fn check_in_background(path: PathBuf) -> Mutex<mpsc::Receiver<Result<(), String>>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(crate::app::files::check_vmf(&path).map(|_| ()));
    });
    Mutex::new(rx)
}

/// What the person is being asked or taken through right now (a question, a dialog, a lesson), or None.
/// Unlike [`busy`] it does not count queued work or a shared map's connection.
pub fn waiting(world: &World) -> Option<&'static str> {
    if world.get_resource::<crate::lessons::Lessons>().is_some_and(|l| l.active()) {
        return Some(crate::tabs::LESSON_HELD);
    }
    let s = world.get_resource::<crate::app::Session>()?;
    let asking = s.confirm.is_some() || MODAL.load(Ordering::Relaxed) || world.contains_resource::<crate::Restore>() || crate::tabs::asking_close().is_some();
    if asking || s.dialog_open() || s.dialog_kind.is_some() {
        return Some("Сначала ответьте на вопрос в окне.");
    }
    None
}

/// Why a request has to wait now, or None when the editor is free for it.
fn busy(world: &World) -> Option<&'static str> {
    let s = world.resource::<crate::app::Session>();
    if let Some(why) = crate::tabs::held(world) {
        return Some(why);
    }
    if !crate::license::ok() {
        return Some("Сначала нужен ключ доступа.");
    }
    let asking = s.confirm.is_some() || MODAL.load(Ordering::Relaxed) || world.contains_resource::<crate::Restore>() || crate::tabs::asking_close().is_some();
    if asking {
        return Some("Сначала ответьте на вопрос в окне.");
    }
    if s.dialog_open() || s.dialog_kind.is_some() || s.opening.is_some() || world.resource::<Actions>().busy() {
        return Some("Редактор занят: дождитесь, пока закончится текущее действие.");
    }
    None
}

fn poll(world: &mut World) {
    let quitting = world.resource::<Actions>().quitting();
    if follow_quit(crate::tabs::folder, quitting, &mut world.resource_mut::<Queue>()) {
        return;
    }
    let due = world.resource::<Queue>().next.is_none_or(|t| t.elapsed() >= EVERY);
    if due {
        world.resource_mut::<Queue>().next = Some(Instant::now());
        if let Some(k) = me().filter(|k| k.accepts) {
            let asks = take_asks(&crate::tabs::folder(), &k.session);
            let mut q = world.resource_mut::<Queue>();
            if !asks.is_empty() {
                q.forward = 1;
            }
            for a in asks {
                wlog!("окно: просьба процесса {}: {:?}", a.pid, a.want);
                let checked = match &a.want {
                    Want::Map(p) => Some(check_in_background(p.clone())),
                    _ => None,
                };
                reply(&a.id, State::Queued, None);
                q.asks.push(Waiting { ask: a, checked, told: false });
            }
        }
    }
    match world.resource::<Queue>().forward {
        0 => {}
        1 => {
            restore_window(world);
            world.resource_mut::<Queue>().forward = 2;
        }
        _ => {
            come_forward(world);
            world.resource_mut::<Queue>().forward = 0;
        }
    }
    run_first(world);
}

/// The oldest request, if the editor is free for it at this very moment.
fn run_first(world: &mut World) {
    let Some(w) = world.resource_mut::<Queue>().asks.first_mut().map(|w| (w.ask.clone(), w.checked.as_ref().map(|r| r.lock().unwrap_or_else(|e| e.into_inner()).try_recv()))) else { return };
    let (ask, checked) = w;
    if let Some(Err(mpsc::TryRecvError::Empty)) = checked {
        return;
    }
    let bad = match checked {
        Some(Ok(Err(e))) => Some(e),
        Some(Err(mpsc::TryRecvError::Disconnected)) => Some("файл не проверен".into()),
        _ => None,
    };
    if let Some(e) = bad {
        world.resource_mut::<Queue>().asks.remove(0);
        wlog!("окно: карта из нового запуска не открыта: {e}");
        world.resource_mut::<Actions>().report = Some(crate::actions::Report { title: "Карта не открылась".into(), lines: vec![e.clone()], warnings: vec![], error: true });
        reply(&ask.id, State::Done, Some(e));
        return;
    }
    if let Some(m) = world.resource_mut::<Queue>().asks.first_mut() {
        m.checked = None;
    }
    if ask.want != Want::Show {
        if let Some(why) = busy(world) {
            let first = world.resource_mut::<Queue>().asks.first_mut().is_some_and(|w| !std::mem::replace(&mut w.told, true));
            if first {
                let what = match &ask.want {
                    Want::Map(p) => format!("Карта «{}» откроется", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                    Want::Show => String::new(),
                };
                // the status line and its toast: a note by the pointer would stand over the question that keeps
                // the editor busy
                world.resource_mut::<Actions>().last_ui = Some(format!("{what}, когда редактор освободится. {why}"));
            }
            return;
        }
    }
    world.resource_mut::<Queue>().asks.remove(0);
    match ask.want {
        Want::Show => {}
        Want::Map(path) => world.resource_mut::<Actions>().push(Action::App(crate::app::AppReq::Open { path, force: false })),
    }
    reply(&ask.id, State::Done, None);
}

/// On the way out nothing more is taken, and what waits goes back to its start, which opens its own window.
fn on_exit(mut ev: MessageReader<AppExit>, mut q: ResMut<Queue>) {
    if ev.read().next().is_some() {
        leaving_now(&mut q);
    }
}

fn leaving_now(q: &mut Queue) {
    stop_accepting();
    for w in q.asks.drain(..) {
        reply(&w.ask.id, State::Refused, Some("редактор закрывается".into()));
    }
}

#[cfg(windows)]
mod win {
    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn AllowSetForegroundWindow(pid: u32) -> i32;
        pub fn IsIconic(hwnd: isize) -> i32;
        pub fn ShowWindowAsync(hwnd: isize, cmd: i32) -> i32;
        pub fn SetForegroundWindow(hwnd: isize) -> i32;
        pub fn FlashWindowEx(info: *const FlashInfo) -> i32;
    }
    #[repr(C)]
    pub struct FlashInfo {
        pub size: u32,
        pub hwnd: isize,
        pub flags: u32,
        pub count: u32,
        pub timeout: u32,
    }
    pub const SW_RESTORE: i32 = 9;
    // the taskbar button, until the window comes to the front
    pub const FLASHW_TRAY: u32 = 0x2;
    pub const FLASHW_TIMERNOFG: u32 = 0xC;
}

#[cfg(windows)]
fn allow_foreground(pid: u32) {
    // SAFETY: plain Win32 call with a process id
    unsafe {
        win::AllowSetForegroundWindow(pid);
    }
}

/// This window's handle, if it is shown: a check's hidden window stays hidden.
#[cfg(windows)]
fn hwnd(world: &mut World) -> Option<isize> {
    let mut q = world.query_filtered::<(&Window, &bevy::window::RawHandleWrapper), With<PrimaryWindow>>();
    let (w, h) = q.single(world).ok()?;
    if !w.visible {
        return None;
    }
    match h.get_window_handle() {
        raw_window_handle::RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

#[cfg(windows)]
fn restore_window(world: &mut World) {
    let Some(h) = hwnd(world) else { return };
    // SAFETY: plain Win32 calls on this process's own live window
    unsafe {
        if win::IsIconic(h) != 0 {
            win::ShowWindowAsync(h, win::SW_RESTORE);
        }
    }
}

#[cfg(windows)]
fn come_forward(world: &mut World) {
    let Some(h) = hwnd(world) else { return };
    // SAFETY: plain Win32 calls on this process's own live window; the struct lives through the call
    unsafe {
        if win::SetForegroundWindow(h) == 0 {
            let info = win::FlashInfo { size: std::mem::size_of::<win::FlashInfo>() as u32, hwnd: h, flags: win::FLASHW_TRAY | win::FLASHW_TIMERNOFG, count: 0, timeout: 0 };
            win::FlashWindowEx(&info);
        }
    }
}

#[cfg(not(windows))]
fn restore_window(_world: &mut World) {}

#[cfg(not(windows))]
fn come_forward(_world: &mut World) {}

pub fn add(app: &mut App) {
    app.init_resource::<Queue>()
        .add_systems(Update, poll.before(crate::actions::run_actions))
        .add_systems(bevy_egui::EguiPrimaryContextPass, note_modal)
        .add_systems(Last, on_exit);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_handoff_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn ask(id: &str, to: &str, want: Want, at: u64) -> Ask {
        Ask { v: V, id: id.into(), to: to.into(), want, pid: 7, at }
    }

    #[test]
    fn only_fresh_requests_to_this_session_for_a_vmf_are_taken() {
        let d = temp("take");
        let map = d.join("b.vmf");
        let good = ask("a1", "s1", Want::Map(map.clone()), now_s());
        write_json(&ask_file(&d, "a1"), &good).unwrap();
        write_json(&ask_file(&d, "a2"), &ask("a2", "s0", Want::Map(map.clone()), now_s())).unwrap();
        write_json(&ask_file(&d, "a3"), &ask("a3", "s1", Want::Show, now_s() - STALE_S - 5)).unwrap();
        write_json(&ask_file(&d, "a4"), &ask("a4", "s1", Want::Show, now_s() + STALE_S + 5)).unwrap();
        write_json(&ask_file(&d, "a5"), &ask("a5", "s1", Want::Map("b.vmf".into()), now_s())).unwrap();
        write_json(&ask_file(&d, "a6"), &ask("a6", "s1", Want::Map(d.join("b.txt")), now_s())).unwrap();
        std::fs::write(ask_file(&d, "a7"), "x".repeat(MAX_BYTES as usize + 1)).unwrap();
        // the list and the lock are not requests
        std::fs::write(d.join("tabs.json"), "{}").unwrap();
        let got = take_asks(&d, "s1");
        assert_eq!(got, vec![good]);
        assert!(take_asks(&d, "s1").is_empty(), "every request is taken once, read or not");
        assert!(d.join("tabs.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_quit_called_off_takes_requests_again() {
        let d = temp("quit");
        let accepts = |d: &Path| (me().unwrap().accepts, read_json::<Keeper>(&d.join(KEEPER)).unwrap().accepts);
        let mut q = Queue::default();
        *ME.lock().unwrap() = Some(Keeper { v: V, pid: 1, session: "s".into(), accepts: true, fp: String::new() });
        assert!(follow_quit(|| d.clone(), true, &mut q));
        assert_eq!(accepts(&d), (false, false));
        assert!(follow_quit(|| d.clone(), true, &mut q));
        // «Сохранить и выйти» could not write the map: the window stays and takes maps again
        assert!(!follow_quit(|| d.clone(), false, &mut q));
        assert_eq!(accepts(&d), (true, true));

        // a window that never took requests (a check's) does not begin to
        set_accepts(&d, false);
        assert!(follow_quit(|| d.clone(), true, &mut q));
        assert!(!follow_quit(|| d.clone(), false, &mut q));
        assert_eq!(accepts(&d), (false, false));
        *ME.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_request_removed_by_its_writer_is_not_acted_on() {
        let d = temp("gone");
        let f = ask_file(&d, "b1");
        write_json(&f, &ask("b1", "s1", Want::Show, now_s())).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert!(take_asks(&d, "s1").is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn at_most_a_few_requests_are_read_at_once() {
        let d = temp("many");
        for i in 0..MAX_AT_ONCE + 3 {
            write_json(&ask_file(&d, &format!("c{i}")), &ask(&format!("c{i}"), "s1", Want::Show, now_s())).unwrap();
        }
        assert_eq!(take_asks(&d, "s1").len(), MAX_AT_ONCE);
        assert_eq!(take_asks(&d, "s1").len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_start_with_other_settings_is_another_editor() {
        let a = fingerprint(None, None);
        assert_eq!(a, fingerprint(None, None));
        assert_ne!(a, fingerprint(Some(Path::new("C:/other/mount.cfg")), None));
        assert_ne!(a, fingerprint(None, Some(Path::new("D:/GarrysMod"))));
        // the request travels as written
        let w = ask("d1", "s1", Want::Map(PathBuf::from("C:/maps/a.vmf")), 5);
        assert_eq!(serde_json::from_str::<Ask>(&serde_json::to_string(&w).unwrap()).unwrap(), w);
    }

    fn edit(w: &mut World) {
        let mut e = w.resource::<crate::editor::Editor>().doc.get(2).unwrap().clone();
        e.set("targetname", "changed");
        crate::editor::apply(w, "Имя", vec![(2, Some(e))]).unwrap();
        assert!(w.resource::<crate::editor::Editor>().doc.is_dirty());
    }

    fn world_on(map: &Path) -> World {
        use crate::tabs::tests::{open_doc, test_world};
        let mut w = test_world(open_doc(map));
        w.insert_resource(crate::AppPaths(crate::scene::default_paths()));
        w.init_resource::<Queue>();
        crate::tabs::arrived(&mut w);
        w
    }

    #[test]
    fn another_map_opens_in_a_tab_and_only_a_second_window_asks_why() {
        use crate::app::{After, AppOut, AppReq, Session};
        use crate::tabs::tests::vmf_with_marker;
        let g = crate::tabs::TabsTestGuard::new("open_paths");
        let [a, b, c] = ["a.vmf", "b.vmf", "c.vmf"].map(|n| g.dir.join(n));
        for p in [&a, &b, &c] {
            std::fs::write(p, vmf_with_marker("m")).unwrap();
        }
        let mut w = world_on(&a);
        edit(&mut w);
        let run = |w: &mut World, r: AppReq| crate::app::execute(w, r);

        // the window that keeps the tabs: no question, the open map waits in its tab
        assert!(matches!(run(&mut w, AppReq::Open { path: b.clone(), force: false }), AppOut::Reload(p) if p == b));
        assert!(w.resource::<Session>().confirm.is_none());
        w.resource_mut::<Session>().opening = None;
        assert!(matches!(run(&mut w, AppReq::Open { path: c.clone(), force: false }), AppOut::Reload(p) if p == c));
        assert!(w.resource::<Session>().confirm.is_none());
        // the map on screen picked again keeps its work
        assert!(matches!(run(&mut w, AppReq::Open { path: a.clone(), force: false }), AppOut::Done(Ok(v)) if v["already_open"] == true && v["unsaved"] == true));
        assert!(w.resource::<Session>().confirm.is_none() && w.resource::<crate::editor::Editor>().doc.is_dirty());

        // a window with one map: another one would replace it, so it asks
        g.set_keeper(false);
        assert!(matches!(run(&mut w, AppReq::Open { path: b.clone(), force: false }), AppOut::Done(_)));
        assert_eq!(w.resource::<Session>().confirm, Some(After::Open { path: b.clone() }));
    }

    #[test]
    fn a_clean_map_picked_again_is_read_again_only_when_its_file_changed() {
        use crate::app::{AppOut, AppReq};
        use crate::tabs::tests::vmf_with_marker;
        let g = crate::tabs::TabsTestGuard::new("same_map");
        let a = g.dir.join("a.vmf");
        std::fs::write(&a, vmf_with_marker("m")).unwrap();
        let mut w = world_on(&a);
        assert!(matches!(crate::app::execute(&mut w, AppReq::Open { path: a.clone(), force: false }), AppOut::Done(Ok(v)) if v["already_open"] == true));
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(&a, vmf_with_marker("changed on disk, longer")).unwrap();
        assert!(matches!(crate::app::execute(&mut w, AppReq::Open { path: a.clone(), force: false }), AppOut::Reload(_)));
    }

    #[test]
    fn a_request_waits_while_the_editor_is_busy_and_runs_once_it_is_free() {
        use crate::tabs::tests::vmf_with_marker;
        let g = crate::tabs::TabsTestGuard::new("wait");
        let [a, b] = ["a.vmf", "b.vmf"].map(|n| g.dir.join(n));
        for p in [&a, &b] {
            std::fs::write(p, vmf_with_marker("m")).unwrap();
        }
        let mut w = world_on(&a);
        let queue = |w: &mut World, want: Want| {
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(())).unwrap();
            w.resource_mut::<Queue>().asks.push(Waiting { ask: ask("e1", "s1", want, now_s()), checked: Some(Mutex::new(rx)), told: false });
        };
        let opens = |w: &World| w.resource::<Actions>().queued().iter().filter(|a| matches!(a, Action::App(crate::app::AppReq::Open { .. }))).count();
        queue(&mut w, Want::Map(b.clone()));
        // a question is up: the request waits, it is not dropped
        w.resource_mut::<crate::app::Session>().confirm = Some(crate::app::After::Close);
        run_first(&mut w);
        assert_eq!((opens(&w), w.resource::<Queue>().asks.len()), (0, 1));
        w.resource_mut::<crate::app::Session>().confirm = None;
        // a command already queued, such as a «Сохранить как…» dialog about to open, goes first
        w.resource_mut::<Actions>().push(Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::SaveAs }));
        run_first(&mut w);
        assert_eq!((opens(&w), w.resource::<Queue>().asks.len()), (0, 1));
        let mut fresh_actions = Actions::new(Duration::ZERO);
        std::mem::swap(&mut *w.resource_mut::<Actions>(), &mut fresh_actions);
        // free now
        run_first(&mut w);
        assert_eq!((opens(&w), w.resource::<Queue>().asks.len()), (1, 0));
    }

    #[test]
    fn a_switch_that_can_keep_the_work_nowhere_leaves_the_map_on_screen() {
        use crate::tabs::tests::vmf_with_marker;
        let g = crate::tabs::TabsTestGuard::new("park_nowhere");
        let [a, b] = ["a.vmf", "b.vmf"].map(|n| g.dir.join(n));
        for p in [&a, &b] {
            std::fs::write(p, vmf_with_marker("m")).unwrap();
        }
        let mut w = world_on(&a);
        edit(&mut w);
        // the parked copy cannot be written (a folder has its name), and no crash copy can be made either
        std::fs::create_dir_all(crate::tabs::parked_file(&a)).unwrap();
        crate::crashcopy::clear(crate::crashcopy::Clear::Discarded);
        crate::tabs::park_for(&b);
        let r = crate::tabs::leaving(&mut w, &b);
        crate::crashcopy::clear(crate::crashcopy::Clear::Replaced);
        assert!(r.is_err(), "the switch is refused");
        let ed = w.resource::<crate::editor::Editor>();
        assert!(crate::app::recent::same_path(&ed.doc.path, &a) && ed.doc.is_dirty(), "the map and its work stay");
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1, "with its undo list");
        assert!(w.resource::<Actions>().report.as_ref().is_some_and(|r| r.error && r.title == "Вкладка не переключена"));
    }

    #[test]
    fn a_dialog_answer_is_for_the_map_it_was_opened_over() {
        use crate::app::{AppOut, AppReq, DialogKind};
        use crate::tabs::tests::{editor_of, open_doc, vmf_with_marker};
        let g = crate::tabs::TabsTestGuard::new("dialog_on");
        let [a, b, to] = ["a.vmf", "b.vmf", "out.vmf"].map(|n| g.dir.join(n));
        for p in [&a, &b] {
            std::fs::write(p, vmf_with_marker("m")).unwrap();
        }
        let mut w = world_on(&a);
        w.resource_mut::<crate::Loaded>().at = Some(Instant::now());
        let on = crate::app::test_doc_mark(&w);
        // another map took the window while the dialog was open
        w.insert_resource(editor_of(open_doc(&b)));
        w.resource_mut::<crate::Loaded>().at = Some(Instant::now());
        let r = crate::app::execute(&mut w, AppReq::DialogResult { kind: DialogKind::SaveAs, path: Some(to.clone()), on: Some(on) });
        assert!(matches!(r, AppOut::Done(Err(_))));
        assert!(!to.exists(), "nothing written for the wrong map");
        assert!(w.resource::<Actions>().report.as_ref().is_some_and(|r| r.error));
    }
}
