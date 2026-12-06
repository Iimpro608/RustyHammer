//! The editor's side of access keys: the stored permit, the offline check, the talk with the key server,
//! the «Ключ доступа» screen and what happens when access runs out with a map open.
//!
//! The rule lives in one flag, [`ok`]. Everything that opens or changes a map goes through the action queue,
//! and the queue lets nothing but looking, window shots and quitting through while it is down
//! (`actions::execute`); loading a map and writing one check it again on their own.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::core::{self, Answer, Ask, KeyProblem, Lapse};
use crate::actions::{Action, Actions};
use crate::icons::Icon;
use crate::ui::theme::{self, ACCENT, ERROR, TEXT, TEXT_DIM};

const PUBKEY: &str = env!("RH_LICENSE_PUBKEY");
const BUILT_SERVER: &str = env!("RH_LICENSE_SERVER");
const BUILT_FP: &str = env!("RH_LICENSE_FP");

/// A permit is renewed this often while the editor runs (and once at every start).
const RENEW_EVERY: Duration = Duration::from_secs(3 * 3600);
/// After a renewal that found no server.
const RETRY: Duration = Duration::from_secs(15 * 60);
/// The quiet note about the internet shows when this little is left.
const WARN_LEFT: u64 = 6 * 3600;
/// The stored permit is checked against the clock this often while the editor runs.
const RECHECK: Duration = Duration::from_secs(20);
/// The newest time seen is written down at most this often.
const SEEN_WRITE: u64 = 600;
const CONNECT_TIME: Duration = Duration::from_secs(8);
const ANSWER_TIME: Duration = Duration::from_secs(15);

static OPEN: AtomicBool = AtomicBool::new(false);
/// Access ran out while a map was open: that map may still be saved.
static LAPSED: AtomicBool = AtomicBool::new(false);
/// «Сменить ключ» was pressed in «О программе».
static CHANGE: AtomicBool = AtomicBool::new(false);
static ABOUT: Mutex<Option<(String, u64)>> = Mutex::new(None);
static PENDING: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The end of the permit in force: past it nothing more is done, before the frame that notices it.
static UNTIL: AtomicU64 = AtomicU64::new(0);
/// The same end on the process's own steady clock (ms from [`START`]): turning the computer's clock back
/// while the editor runs does not stretch it.
static STEADY_UNTIL: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();

fn steady_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub fn ok() -> bool {
    // the unit tests drive the editor's systems without a key server; a test binary is never shipped
    cfg!(test)
        || (OPEN.load(Ordering::Relaxed) && now() < UNTIL.load(Ordering::Relaxed) && steady_ms() < STEADY_UNTIL.load(Ordering::Relaxed))
}

/// Access has not been taken away yet, though its time may just have run out.
fn held() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub fn may_save() -> bool {
    ok() || LAPSED.load(Ordering::Relaxed)
}

/// The map open when access ended, the one file that may still be written.
static LAPSED_MAP: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn may_write(target: &std::path::Path) -> bool {
    ok() || (LAPSED.load(Ordering::Relaxed) && LAPSED_MAP.lock().unwrap().as_deref() == Some(target))
}

fn now() -> u64 {
    crate::app::time::unix(std::time::SystemTime::now())
}

fn public() -> Vec<u8> {
    core::unhex(PUBKEY).unwrap_or_default()
}

/// What the program folder and the data folder cannot carry to another computer: the machine's own number
/// from the registry and the serial of the volume Windows lives on. Only their hash is used.
#[cfg(windows)]
fn machine_parts() -> Option<Vec<String>> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(hkey: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut u16, len: *mut u32) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetWindowsDirectoryW(buf: *mut u16, n: u32) -> u32;
        fn GetVolumeInformationW(root: *const u16, name: *mut u16, name_len: u32, serial: *mut u32, max_len: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
    }
    // HKEY_LOCAL_MACHINE is a sign-extended 0x80000002
    const HKLM: isize = 0x8000_0002u32 as i32 as isize;
    const RRF_RT_REG_SZ: u32 = 0x2;
    // the 64-bit view: a 32-bit process would read another hive's copy
    const RRF_SUBKEY_WOW6464KEY: u32 = 0x10000;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (sub, name) = (wide("SOFTWARE\\Microsoft\\Cryptography"), wide("MachineGuid"));
    let mut buf = [0u16; 128];
    let mut len = (buf.len() * 2) as u32;
    // SAFETY: documented Win32 call; the buffer and its byte length are ours
    let r = unsafe { RegGetValueW(HKLM, sub.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY, std::ptr::null_mut(), buf.as_mut_ptr(), &mut len) };
    if r != 0 {
        return None;
    }
    let guid: String = String::from_utf16_lossy(&buf[..(len as usize / 2).min(buf.len())]).trim_end_matches('\0').trim().to_string();
    let mut win = [0u16; 260];
    // SAFETY: as above
    let n = unsafe { GetWindowsDirectoryW(win.as_mut_ptr(), win.len() as u32) } as usize;
    if n < 3 || n >= win.len() || guid.is_empty() {
        return None;
    }
    let root: Vec<u16> = win[..3].iter().copied().chain([0]).collect();
    let mut serial = 0u32;
    // SAFETY: as above; the parts not asked for are null
    let ok = unsafe { GetVolumeInformationW(root.as_ptr(), std::ptr::null_mut(), 0, &mut serial, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) };
    if ok == 0 {
        return None;
    }
    Some(vec![guid, format!("{serial:08x}")])
}

#[cfg(not(windows))]
fn machine_parts() -> Option<Vec<String>> {
    let id = std::fs::read_to_string("/etc/machine-id").ok()?;
    Some(vec![id.trim().to_string()])
}

/// This computer's id as the server knows it, or None when Windows does not say.
pub fn device() -> Option<&'static str> {
    static D: OnceLock<Option<String>> = OnceLock::new();
    D.get_or_init(|| machine_parts().map(|p| core::device_id(&p.iter().map(String::as_str).collect::<Vec<_>>()))).as_deref()
}

/// `license.json` in the data folder.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
struct Stored {
    key: String,
    permit: String,
    sig: String,
    /// The newest time this editor has seen, against a clock turned back.
    seen: u64,
    /// The last answer of the server.
    checked: u64,
    /// The key server named in the window, over the one built in.
    server: String,
    fp: String,
}

fn file() -> PathBuf {
    crate::app::data::dir().join("license.json")
}

impl Stored {
    fn load() -> Stored {
        std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self) {
        if let Err(e) = crate::settings::write_atomic(&file(), &serde_json::to_string_pretty(self).unwrap_or_default()) {
            crate::wlog!("разрешение не записано: {e}");
        }
    }

    fn server(&self) -> String {
        if self.server.trim().is_empty() { BUILT_SERVER.to_string() } else { self.server.trim().to_string() }
    }

    fn fp(&self) -> String {
        let f = if self.fp.trim().is_empty() { BUILT_FP } else { self.fp.trim() };
        f.to_ascii_lowercase().replace(' ', "")
    }
}

/// Why the editor does not work now.
#[derive(Clone, Debug, PartialEq)]
enum Why {
    /// No key typed yet.
    Fresh,
    NoDevice,
    Lapse(Lapse),
    Refused { code: String, devices: Option<u32>, wait_s: Option<u64> },
    Net(Net),
    /// The server's time is well ahead of this computer's.
    ClockBehind,
    Typed(KeyProblem),
}

#[derive(Clone, Debug, PartialEq)]
enum Net {
    NoServer,
    Unreachable,
    Changed,
    NotOurs,
}

fn why_text(w: &Why) -> String {
    match w {
        Why::Fresh => String::new(),
        Why::NoDevice => "Не удалось узнать, что это за компьютер: Windows не отдаёт его номер. Сообщите автору.".into(),
        Why::Lapse(Lapse::Forged) => "Файл разрешения испорчен или сделан не сервером ключей. Нажмите «Проверить», чтобы получить новое.".into(),
        Why::Lapse(Lapse::OtherDevice) => "Разрешение выдано для другого компьютера. Ключ работает только там, где его ввели впервые; перенести его может только автор.".into(),
        Why::Lapse(Lapse::ClockBack) => "Часы компьютера переведены назад. Поставьте верное время и нажмите «Проверить».".into(),
        Why::Lapse(Lapse::KeyExpired) => "Срок этого ключа закончился. Попросите у автора новый ключ.".into(),
        Why::Lapse(Lapse::Expired) => "Доступ не продлён: редактор давно не связывался с сервером ключей. Подключитесь к интернету и нажмите «Проверить».".into(),
        Why::Refused { code, devices, wait_s } => match code.as_str() {
            core::code::UNKNOWN => "Такого ключа нет. Проверьте, что он набран без ошибок.".into(),
            core::code::REVOKED => "Этот ключ отозван автором. Чтобы работать дальше, попросите у автора новый ключ.".into(),
            core::code::EXPIRED => "Срок этого ключа закончился. Попросите у автора новый ключ.".into(),
            core::code::DEVICES => match devices.unwrap_or(1) {
                0 | 1 => "Этот ключ уже используется на другом компьютере. Перенести его на этот компьютер может только автор.".into(),
                n => format!("Этот ключ уже используется на всех компьютерах, для которых он выдан ({n}). Перенести его может только автор."),
            },
            core::code::BUSY => format!("Слишком много попыток. Попробуйте снова через {} мин.", wait_s.unwrap_or(60).div_ceil(60).max(1)),
            _ => "Сервер ключей не понял запрос. Возможно, нужна новая версия редактора.".into(),
        },
        Why::Net(Net::NoServer) => "Не указан сервер ключей. Впишите адрес и отпечаток от автора в разделе «Сервер ключей».".into(),
        Why::Net(Net::Unreachable) => "Сервер ключей не отвечает. Проверьте интернет и нажмите «Проверить» ещё раз.".into(),
        Why::Net(Net::Changed) => "Сервер ключей показал чужой сертификат. Ключ не отправлен. Сообщите автору.".into(),
        Why::Net(Net::NotOurs) => "По этому адресу отвечает не сервер ключей. Проверьте адрес в разделе «Сервер ключей».".into(),
        Why::ClockBehind => "Часы компьютера отстают. Поставьте верное время и нажмите «Проверить».".into(),
        Why::Typed(KeyProblem::Empty) => "Введите ключ.".into(),
        Why::Typed(KeyProblem::Length) => "Ключ выглядит так: RH-XXXXX-XXXXX-XXXXX — пятнадцать знаков после RH.".into(),
        Why::Typed(KeyProblem::Sign(_)) => "В ключах нет букв O, I и цифр 0, 1 — проверьте эти знаки.".into(),
        Why::Typed(KeyProblem::Typo) => "В ключе опечатка: проверьте буквы и цифры.".into(),
    }
}

fn why_code(w: &Why) -> String {
    match w {
        Why::Fresh => "fresh".into(),
        Why::NoDevice => "no_device".into(),
        Why::Lapse(l) => format!("{l:?}").to_lowercase(),
        Why::Refused { code, .. } => code.clone(),
        Why::Net(n) => format!("net_{n:?}").to_lowercase(),
        Why::ClockBehind => "clock_behind".into(),
        Why::Typed(_) => "typed".into(),
    }
}

/// The stored permit, checked offline.
fn evaluate(st: &Stored, now: u64) -> Result<core::Permit, Why> {
    let dev = device().ok_or(Why::NoDevice)?;
    if st.permit.is_empty() {
        return Err(Why::Fresh);
    }
    core::check(&public(), &st.permit, &st.sig, dev, now, st.seen).map_err(Why::Lapse)
}

fn set_open(p: Option<&core::Permit>, key: &str) {
    let until = p.map_or(0, |p| p.until.min(p.key_until.unwrap_or(u64::MAX)));
    UNTIL.store(until, Ordering::Relaxed);
    STEADY_UNTIL.store(steady_ms().saturating_add(until.saturating_sub(now()).saturating_mul(1000)), Ordering::Relaxed);
    OPEN.store(p.is_some(), Ordering::Relaxed);
    if p.is_some() {
        LAPSED.store(false, Ordering::Relaxed);
    }
    *ABOUT.lock().unwrap() = p.map(|p| (core::tail(key), p.until));
}

/// Reads the stored permit before anything else starts: the flag is right from the first frame.
pub fn boot() -> bool {
    let st = Stored::load();
    let p = evaluate(&st, now()).ok();
    set_open(p.as_ref(), &st.key);
    ok()
}

/// A run without a window (shots, a shared-editing server, `--stats`) works only with a valid permit.
pub fn require_cli(what: &str) {
    if !boot() {
        let st = Stored::load();
        let why = evaluate(&st, now()).err().unwrap_or(Why::Fresh);
        let text = if why == Why::Fresh { "Ключ доступа не введён: запустите редактор с окном и введите ключ.".to_string() } else { why_text(&why) };
        eprintln!("{what}: нет доступа. {text}");
        std::process::exit(3);
    }
}

/// For a shared-editing server run without a window (`--serve`): [`ok`] follows the permit from here on.
/// A thread renews it on the editor's schedule (at once, then every 3 h), so a room left running keeps the
/// same 32 hours as an editor would, and a revoked key closes it at the next renewal.
pub fn serve_watch() {
    std::thread::spawn(|| {
        loop {
            let wait = match serve_renew() {
                Some(true) => RENEW_EVERY,
                Some(false) => return,
                None => RETRY,
            };
            std::thread::sleep(wait);
        }
    });
}

/// One renewal for `--serve`: Some(true) renewed, Some(false) refused for good, None no answer.
fn serve_renew() -> Option<bool> {
    let st = Stored::load();
    let dev = device()?;
    if st.key.is_empty() {
        return Some(false);
    }
    let a = talk(&st.server(), &st.fp(), &Ask { key: st.key.clone(), device: dev.to_string(), version: version() }).ok()?;
    let t = now();
    // read again: the editor may have changed the file while the server was asked
    let mut st = Stored::load();
    if a.ok {
        let (text, sig) = (a.permit?, a.sig?);
        let p = core::check(&public(), &text, &sig, dev, t, st.seen).ok()?;
        st.permit = text;
        st.sig = sig;
        st.checked = t;
        st.seen = st.seen.max(t);
        st.save();
        set_open(Some(&p), &st.key);
        Some(true)
    } else if matches!(a.code.as_deref(), Some(core::code::UNKNOWN | core::code::REVOKED | core::code::EXPIRED | core::code::DEVICES)) {
        st.permit.clear();
        st.sig.clear();
        st.checked = t;
        st.save();
        set_open(None, &st.key);
        Some(false)
    } else {
        None
    }
}

/// A map named on the command line while access is down: opened once the key is checked.
pub fn open_later(path: PathBuf) {
    *PENDING.lock().unwrap() = Some(path);
}

/// What «Сменить ключ» in «О программе» shows and whether it was pressed.
pub fn about_rows(ui: &mut egui::Ui, icons: &crate::icons::IconSet) -> bool {
    let Some((tail, until)) = ABOUT.lock().unwrap().clone() else { return false };
    let when = crate::app::time::when(crate::app::time::from_unix(until));
    let r = ui.label(egui::RichText::new(format!("Доступ: ключ …{tail}, действует до {when} (продлевается сам)")).color(TEXT));
    theme::mark(ui.ctx(), "about:license", r.rect);
    let b = icon_text(ui, icons, Icon::LicenseChange, "Сменить ключ", true).on_hover_text("Ввести другой ключ доступа вместо этого");
    theme::mark(ui.ctx(), "about:change_key", b.rect);
    if b.clicked() {
        CHANGE.store(true, Ordering::Relaxed);
        return true;
    }
    false
}

fn icon_text(ui: &mut egui::Ui, icons: &crate::icons::IconSet, icon: Icon, text: &str, enabled: bool) -> egui::Response {
    match icons.tex.get(icon.id()) {
        Some(t) => ui.add_enabled(enabled, egui::Button::image_and_text(egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(TEXT), text)),
        None => ui.add_enabled(enabled, egui::Button::new(text)),
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Purpose {
    /// A key typed in the window; `change` from «Сменить ключ», where the current permit stays meanwhile.
    Activate { key: String, change: bool },
    /// The stored key, quietly.
    Renew,
}

#[derive(Resource)]
pub struct LicenseUi {
    st: Stored,
    input: String,
    addr: String,
    fp: String,
    why: Option<Why>,
    busy: Option<(Mutex<Receiver<Result<Answer, Net>>>, Purpose)>,
    next_renew: Instant,
    last_check: Instant,
    /// The last renewal found no server.
    renew_failed: bool,
    warn_closed: bool,
    exit_armed: bool,
    change_open: bool,
    change_input: String,
    change_why: Option<Why>,
    focus: bool,
    card_h: f32,
}

impl Default for LicenseUi {
    fn default() -> Self {
        let st = Stored::load();
        let why = evaluate(&st, now()).err();
        let (addr, fp) = (st.server(), st.fp());
        LicenseUi {
            input: st.key.clone(),
            addr,
            fp,
            // a stored key renews quietly at once; a permit for another computer or a broken one waits for a press
            next_renew: Instant::now(),
            why,
            st,
            busy: None,
            last_check: Instant::now(),
            renew_failed: false,
            warn_closed: false,
            exit_armed: false,
            change_open: false,
            change_input: String::new(),
            change_why: None,
            focus: true,
            card_h: 420.0,
        }
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<LicenseUi>()
        .add_systems(Update, tick.after(crate::actions::run_actions))
        .add_systems(bevy_egui::EguiPrimaryContextPass, draw.after(crate::ui::start::system));
}

/// One request to the key server, in a thread of its own.
fn request(addr: String, fp: String, ask: Ask) -> Receiver<Result<Answer, Net>> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("license".into()).spawn(move || {
        let _ = tx.send(talk(&addr, &fp, &ask));
    });
    rx
}

fn talk(addr: &str, fp: &str, ask: &Ask) -> Result<Answer, Net> {
    if addr.trim().is_empty() || fp.len() != 64 {
        return Err(Net::NoServer);
    }
    let with_port = if addr.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) { addr.to_string() } else { format!("{addr}:{}", core::DEFAULT_PORT) };
    let addrs: Vec<_> = with_port.to_socket_addrs().map_err(|_| Net::Unreachable)?.collect();
    let sock = addrs.iter().find_map(|a| TcpStream::connect_timeout(a, CONNECT_TIME).ok()).ok_or(Net::Unreachable)?;
    let mut st = crate::collab::tls::connect_as(sock, Some(fp), ANSWER_TIME, core::ALPN).map_err(|e| match e {
        crate::collab::tls::ConnectError::Changed { .. } => Net::Changed,
        crate::collab::tls::ConnectError::NotTls(_) => Net::NotOurs,
        crate::collab::tls::ConnectError::Net(_) => Net::Unreachable,
    })?;
    let mut line = serde_json::to_string(ask).map_err(|_| Net::Unreachable)?;
    line.push('\n');
    st.writer.write_all(line.as_bytes()).map_err(|_| Net::Unreachable)?;
    let mut back = String::new();
    BufReader::new((&mut st.reader).take(64 << 10)).read_line(&mut back).map_err(|_| Net::Unreachable)?;
    let _ = st.raw.shutdown(std::net::Shutdown::Both);
    serde_json::from_str(back.trim()).map_err(|_| Net::NotOurs)
}

fn version() -> String {
    format!("{} {}", crate::app::VERSION, crate::app::version::ID)
}

impl LicenseUi {
    fn start(&mut self, key: String, purpose: Purpose) {
        let Some(dev) = device() else {
            self.why = Some(Why::NoDevice);
            return;
        };
        let rx = request(self.st.server(), self.st.fp(), Ask { key, device: dev.to_string(), version: version() });
        self.busy = Some((Mutex::new(rx), purpose));
    }

    /// The key typed in the window (or in «Сменить ключ»).
    fn submit(&mut self, change: bool) {
        if self.busy.is_some() {
            return;
        }
        let typed = if change { self.change_input.clone() } else { self.input.clone() };
        let key = match core::normalize(&typed) {
            Ok(k) => k,
            Err(p) => {
                if change {
                    self.change_why = Some(Why::Typed(p));
                } else {
                    self.why = Some(Why::Typed(p));
                }
                return;
            }
        };
        if !change {
            // the server fields as typed; empty means the built-in ones
            let fp = self.fp.trim().to_ascii_lowercase().replace(' ', "");
            self.st.server = if self.addr.trim() == BUILT_SERVER { String::new() } else { self.addr.trim().to_string() };
            self.st.fp = if fp == BUILT_FP { String::new() } else { fp };
        }
        self.start(key.clone(), Purpose::Activate { key, change });
    }
}

/// Access ends: with a map open it may still be saved, nothing else; without one only this screen is left.
fn lose(world: &mut World, why: Why) {
    let had = held();
    let map = crate::app::has_map(world);
    OPEN.store(false, Ordering::Relaxed);
    if had {
        *LAPSED_MAP.lock().unwrap() = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
    }
    LAPSED.store(map && LAPSED_MAP.lock().unwrap().is_some(), Ordering::Relaxed);
    // a shared room goes on without this editor: its edits and saves are not this map's any more
    if had && world.contains_resource::<crate::collab::client::Collab>() {
        let _ = crate::collab::client::request(world, crate::collab::client::CollabReq::Leave);
    }
    if had && world.get_resource_mut::<crate::collab::room::Room>().is_some_and(|mut r| r.end_hosting()) {
        crate::wlog!("комната закрыта: доступ закончился");
    }
    *ABOUT.lock().unwrap() = None;
    CHANGE.store(false, Ordering::Relaxed);
    if map && had {
        crate::crashcopy::write_now("доступ к редактору закончился");
    }
    crate::wlog!("доступ закончился: {}{}", why_code(&why), if map { "; открытую карту можно сохранить" } else { "" });
    let mut g = world.resource_mut::<LicenseUi>();
    g.input = g.st.key.clone();
    g.why = Some(why);
    g.focus = true;
    g.change_open = false;
}

/// A permit from the server: kept, and the editor works.
fn take(world: &mut World, a: &Answer, key: &str) -> Result<(), Why> {
    let (Some(text), Some(sig)) = (&a.permit, &a.sig) else { return Err(Why::Net(Net::NotOurs)) };
    let t = now();
    let dev = device().ok_or(Why::NoDevice)?;
    let seen = world.resource::<LicenseUi>().st.seen;
    match core::check(&public(), text, sig, dev, t, seen) {
        Ok(p) => {
            let was_down = !held();
            let mut g = world.resource_mut::<LicenseUi>();
            g.st.key = key.to_string();
            g.st.permit = text.clone();
            g.st.sig = sig.clone();
            g.st.checked = t;
            g.st.seen = g.st.seen.max(t);
            g.st.save();
            g.why = None;
            g.renew_failed = false;
            g.warn_closed = false;
            g.exit_armed = false;
            g.next_renew = Instant::now() + RENEW_EVERY;
            set_open(Some(&p), key);
            crate::wlog!("доступ подтверждён: ключ …{}, до {}", core::tail(key), p.until);
            if was_down {
                if let Some(path) = PENDING.lock().unwrap().take() {
                    world.resource_mut::<Actions>().push(Action::App(crate::app::AppReq::Open { path, force: false }));
                }
            }
            Ok(())
        }
        // the permit is from the server's clock: one far ahead of this computer's means this clock is behind
        Err(Lapse::ClockBack | Lapse::Expired) if a.now.is_some_and(|s| s > t + core::CLOCK_SLACK) => Err(Why::ClockBehind),
        Err(l) => Err(Why::Lapse(l)),
    }
}

fn tick(world: &mut World) {
    let got = {
        let g = world.resource::<LicenseUi>();
        g.busy.as_ref().and_then(|(rx, p)| match rx.lock().unwrap().try_recv() {
            Ok(r) => Some((Some(r), p.clone())),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some((None, p.clone())),
        })
    };
    if let Some((r, purpose)) = got {
        world.resource_mut::<LicenseUi>().busy = None;
        let r = r.unwrap_or(Err(Net::Unreachable));
        match purpose {
            Purpose::Activate { key, change } => {
                let res = match r {
                    Ok(a) if a.ok => take(world, &a, &key),
                    Ok(a) => Err(Why::Refused { code: a.code.unwrap_or_default(), devices: a.devices, wait_s: a.wait_s }),
                    Err(n) => Err(Why::Net(n)),
                };
                let mut g = world.resource_mut::<LicenseUi>();
                match res {
                    Ok(()) => {
                        if change {
                            g.change_open = false;
                            g.change_why = None;
                            g.change_input.clear();
                        }
                    }
                    Err(w) => {
                        crate::wlog!("ключ не принят: {}", why_code(&w));
                        if change {
                            g.change_why = Some(w);
                        } else {
                            g.why = Some(w);
                        }
                    }
                }
            }
            Purpose::Renew => {
                let key = world.resource::<LicenseUi>().st.key.clone();
                match r {
                    Ok(a) if a.ok => {
                        if let Err(w) = take(world, &a, &key) {
                            if held() {
                                lose(world, w);
                            } else {
                                world.resource_mut::<LicenseUi>().why = Some(w);
                            }
                        }
                    }
                    // a server that says no to this key: the permit is gone
                    Ok(a) if matches!(a.code.as_deref(), Some(core::code::UNKNOWN | core::code::REVOKED | core::code::EXPIRED | core::code::DEVICES)) => {
                        let why = Why::Refused { code: a.code.unwrap_or_default(), devices: a.devices, wait_s: a.wait_s };
                        {
                            let mut g = world.resource_mut::<LicenseUi>();
                            g.st.permit.clear();
                            g.st.sig.clear();
                            g.st.checked = now();
                            g.st.save();
                        }
                        if held() || !LAPSED.load(Ordering::Relaxed) {
                            lose(world, why);
                        } else {
                            world.resource_mut::<LicenseUi>().why = Some(why);
                        }
                    }
                    _ => {
                        let mut g = world.resource_mut::<LicenseUi>();
                        g.renew_failed = true;
                        g.next_renew = Instant::now() + RETRY;
                    }
                }
            }
        }
    }
    let (due_check, due_renew, has_key, busy) = {
        let g = world.resource::<LicenseUi>();
        // the permit's end is watched every frame: nothing gets done in the seconds after it
        let ended = held() && ABOUT.lock().unwrap().as_ref().is_some_and(|a| now() >= a.1);
        (ended || g.last_check.elapsed() >= RECHECK, Instant::now() >= g.next_renew, !g.st.key.is_empty(), g.busy.is_some())
    };
    if due_check {
        world.resource_mut::<LicenseUi>().last_check = Instant::now();
        if held() {
            let t = now();
            let st = world.resource::<LicenseUi>().st.clone();
            match evaluate(&st, t) {
                Ok(_) if t >= st.seen + SEEN_WRITE => {
                    let mut g = world.resource_mut::<LicenseUi>();
                    g.st.seen = t;
                    g.st.save();
                }
                Ok(_) => {}
                Err(w) => lose(world, w),
            }
        }
    }
    // renewal: while working, and on a closed screen for a stored key whose permit only ran out in time
    let quiet = {
        let g = world.resource::<LicenseUi>();
        held() || matches!(g.why, Some(Why::Lapse(Lapse::Expired | Lapse::ClockBack)))
    };
    if due_renew && has_key && !busy && quiet && device().is_some() {
        let mut g = world.resource_mut::<LicenseUi>();
        g.next_renew = Instant::now() + RENEW_EVERY;
        let key = g.st.key.clone();
        g.start(key, Purpose::Renew);
    }
}

/// For `status` on the control port.
pub fn status(world: &World) -> Value {
    let g = world.resource::<LicenseUi>();
    let until = ABOUT.lock().unwrap().as_ref().map(|a| a.1);
    json!({
        "open": ok(),
        "lapsed": LAPSED.load(Ordering::Relaxed),
        "why": g.why.as_ref().map(why_code),
        "text": g.why.as_ref().map(why_text).filter(|t| !t.is_empty()),
        "change": g.change_open,
        "change_why": g.change_why.as_ref().map(why_code),
        "busy": g.busy.is_some(),
        "typed": [g.input.chars().count(), g.change_input.chars().count()],
        "renew_failed": g.renew_failed,
        "until": until,
        "key_tail": (!g.st.key.is_empty()).then(|| core::tail(&g.st.key)),
        "device": device(),
        "checked": g.st.checked,
    })
}

#[allow(clippy::too_many_arguments)]
fn draw(mut contexts: EguiContexts, mut g: ResMut<LicenseUi>, mut actions: ResMut<Actions>, u: Res<crate::ui::UiState>, ed: Option<Res<crate::editor::Editor>>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if CHANGE.swap(false, Ordering::Relaxed) && ok() {
        g.change_open = true;
        g.change_why = None;
        g.change_input.clear();
        g.focus = true;
    }
    if !ok() {
        gate(&ctx, &mut g, &mut actions, &u.icons, ed.as_deref());
        return Ok(());
    }
    if g.change_open {
        change(&ctx, &mut g, &u.icons);
    }
    warn(&ctx, &mut g);
    Ok(())
}

/// The whole window: over the start screen, or over a map whose access ran out.
fn gate(ctx: &egui::Context, g: &mut LicenseUi, actions: &mut Actions, icons: &crate::icons::IconSet, ed: Option<&crate::editor::Editor>) {
    let screen = ctx.content_rect();
    let lapsed = LAPSED.load(Ordering::Relaxed) && ed.is_some();
    let id = egui::Id::new("license_gate");
    let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(screen.min).movable(false).show(ctx, |ui| {
        // the whole window takes the pointer: nothing under the screen gets a click
        let (_, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
        ui.painter().rect_filled(screen, 0.0, theme::BG);
        theme::mark(ui.ctx(), "license:screen", screen);
        let w = 480.0f32.min(screen.width() - 32.0).max(260.0);
        let top = ((screen.height() - g.card_h) / 2.0).max(12.0);
        let card = egui::Rect::from_min_size(egui::pos2(screen.center().x - w / 2.0, screen.top() + top), egui::vec2(w, (screen.height() - top - 12.0).max(100.0)));
        ui.scope_builder(egui::UiBuilder::new().max_rect(card), |ui| {
            egui::ScrollArea::vertical().id_salt("license_scroll").max_height(card.height()).show(ui, |ui| {
                let inner = egui::Frame::new().fill(theme::SURFACE).corner_radius(10).inner_margin(20).show(ui, |ui| {
                    ui.set_width(w - 40.0);
                    card_body(ui, g, actions, icons, ed, lapsed);
                });
                g.card_h = inner.response.rect.height();
            });
        });
    });
    ctx.move_to_top(area.response.layer_id);
}

fn card_body(ui: &mut egui::Ui, g: &mut LicenseUi, actions: &mut Actions, icons: &crate::icons::IconSet, ed: Option<&crate::editor::Editor>, lapsed: bool) {
    ui.horizontal(|ui| {
        let em = crate::ui::start::emblem(ui.ctx(), false, 56.0);
        ui.add(egui::Image::new((em, egui::vec2(56.0, 56.0))));
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.add_space(6.0);
            ui.label(egui::RichText::new("Ключ доступа").size(22.0).strong().color(TEXT));
            ui.label(theme::dim(crate::app::NAME));
        });
    });
    ui.add_space(10.0);
    let intro = if lapsed {
        "Доступ к редактору закончился. Открытую карту можно сохранить; работать с ней дальше можно, когда ключ будет проверен."
    } else {
        "Rusty Hammer сейчас проходит закрытую проверку. Введите ключ, который вам прислал автор."
    };
    let r = ui.label(egui::RichText::new(intro).color(TEXT));
    theme::mark(ui.ctx(), "license:intro", r.rect);
    ui.add_space(10.0);
    ui.label(theme::dim("Ключ"));
    let field = egui::TextEdit::singleline(&mut g.input).hint_text("RH-XXXXX-XXXXX-XXXXX").font(egui::FontId::monospace(16.0)).desired_width(f32::INFINITY).char_limit(40);
    let resp = ui.add_enabled(g.busy.is_none(), field);
    theme::mark(ui.ctx(), "license:key", resp.rect);
    if g.focus {
        resp.request_focus();
        g.focus = false;
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(8.0);
    let mut check = false;
    let mut save = false;
    let mut exit = false;
    ui.horizontal_wrapped(|ui| {
        let b = icon_text(ui, icons, Icon::LicenseCheck, "Проверить", g.busy.is_none()).on_hover_text("Отправить ключ на сервер ключей и открыть редактор");
        theme::mark(ui.ctx(), "license:check", b.rect);
        check = b.clicked();
        if lapsed {
            let b = icon_text(ui, icons, Icon::Save, "Сохранить карту", true).on_hover_text("Записать открытую карту в её файл");
            theme::mark(ui.ctx(), "license:save", b.rect);
            save = b.clicked();
        }
        let b = icon_text(ui, icons, Icon::AppExit, "Выход", true).on_hover_text("Закрыть программу");
        theme::mark(ui.ctx(), "license:exit", b.rect);
        exit = b.clicked();
    });
    if g.busy.is_some() {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            let r = ui.label(theme::dim("Проверяю ключ…"));
            theme::mark(ui.ctx(), "license:busy", r.rect);
        });
        ui.ctx().request_repaint_after(Duration::from_millis(100));
    }
    if let Some(t) = g.why.as_ref().map(why_text).filter(|t| !t.is_empty()) {
        ui.add_space(6.0);
        let r = ui.label(egui::RichText::new(t).color(ERROR));
        theme::mark(ui.ctx(), "license:reason", r.rect);
    }
    if lapsed {
        let dirty = ed.is_some_and(|e| e.doc.is_dirty());
        ui.add_space(6.0);
        let (text, col) = if dirty { ("В карте есть несохранённые изменения.", ACCENT) } else { ("Карта сохранена.", TEXT_DIM) };
        let r = ui.label(egui::RichText::new(text).color(col));
        theme::mark(ui.ctx(), "license:map_state", r.rect);
        if g.exit_armed && dirty {
            let r = ui.label(egui::RichText::new("Сохраните карту или нажмите «Выход» ещё раз: копия несохранённой работы останется и вернётся после проверки ключа.").color(ACCENT));
            theme::mark(ui.ctx(), "license:exit_note", r.rect);
        }
    }
    ui.add_space(10.0);
    let c = egui::CollapsingHeader::new("Сервер ключей").id_salt("license_server").default_open(BUILT_SERVER.is_empty()).show(ui, |ui| {
        ui.label(theme::dim("Адрес"));
        let r = ui.add(egui::TextEdit::singleline(&mut g.addr).desired_width(f32::INFINITY));
        theme::mark(ui.ctx(), "license:addr", r.rect);
        ui.label(theme::dim("Отпечаток"));
        let r = ui.add(egui::TextEdit::singleline(&mut g.fp).font(egui::FontId::monospace(11.0)).desired_width(f32::INFINITY));
        theme::mark(ui.ctx(), "license:fp", r.rect);
        ui.label(theme::faint("Менять, только если автор прислал новый адрес или отпечаток."));
    });
    theme::mark(ui.ctx(), "license:server", c.header_response.rect);
    ui.add_space(8.0);
    ui.label(theme::faint("Ключ привязывается к этому компьютеру. Ваши файлы и карты остаются как есть."));
    if check || enter {
        g.submit(false);
    }
    if save {
        actions.push(Action::Save { path: None });
    }
    if exit {
        let dirty = lapsed && ed.is_some_and(|e| e.doc.is_dirty());
        if dirty && !g.exit_armed {
            g.exit_armed = true;
        } else {
            actions.push(Action::Quit);
        }
    }
}

fn change(ctx: &egui::Context, g: &mut LicenseUi, icons: &crate::icons::IconSet) {
    let work = theme::work_rect();
    let work = if work.is_finite() { work } else { ctx.content_rect() };
    let width = 420.0f32.min(work.width() - 40.0).max(260.0);
    let mut open = true;
    let mut close = false;
    let win = egui::Window::new("Сменить ключ").id(egui::Id::new("license_change")).constrain_to(work).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).default_width(width);
    let shown = theme::fit_window(ctx, win, egui::Id::new("license_change")).show(ctx, |ui| {
        ui.set_width(width);
        if let Some((tail, _)) = ABOUT.lock().unwrap().clone() {
            ui.label(theme::dim(format!("Сейчас: ключ …{tail}")));
        }
        ui.add_space(4.0);
        ui.label(theme::dim("Новый ключ"));
        let resp = ui.add_enabled(g.busy.is_none(), egui::TextEdit::singleline(&mut g.change_input).hint_text("RH-XXXXX-XXXXX-XXXXX").font(egui::FontId::monospace(16.0)).desired_width(f32::INFINITY).char_limit(40));
        theme::mark(ui.ctx(), "license:change:key", resp.rect);
        if g.focus {
            resp.request_focus();
            g.focus = false;
        }
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = icon_text(ui, icons, Icon::LicenseCheck, "Проверить", g.busy.is_none()).on_hover_text("Проверить новый ключ на сервере ключей");
            theme::mark(ui.ctx(), "license:change:check", b.rect);
            if b.clicked() || enter {
                g.submit(true);
            }
            let b = ui.button("Отмена");
            theme::mark(ui.ctx(), "license:change:cancel", b.rect);
            close = b.clicked();
        });
        if g.busy.is_some() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(theme::dim("Проверяю ключ…"));
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        if let Some(t) = g.change_why.as_ref().map(why_text).filter(|t| !t.is_empty()) {
            let r = ui.label(egui::RichText::new(t).color(ERROR));
            theme::mark(ui.ctx(), "license:change:reason", r.rect);
        }
        ui.label(theme::faint("Пока новый ключ не проверен, работает прежний."));
    });
    if let Some(w) = &shown {
        theme::mark(ctx, "license:change:win", w.response.rect);
    }
    if !open || close || (g.busy.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape))) {
        g.change_open = false;
    }
}

/// A quiet note when the permit nears its end without a renewal.
fn warn(ctx: &egui::Context, g: &mut LicenseUi) {
    let Some(until) = ABOUT.lock().unwrap().as_ref().map(|a| a.1) else { return };
    let t = now();
    if g.warn_closed || until <= t || until - t > WARN_LEFT {
        return;
    }
    let left = (until - t) / 3600;
    let text = if left == 0 { "Подключитесь к интернету, чтобы продлить доступ: осталось меньше часа.".to_string() } else { format!("Подключитесь к интернету, чтобы продлить доступ: осталось {left} ч.") };
    // over the top of the 3D view, clear of the panels and their tabs
    let view = theme::view_rect();
    let view = if view.is_finite() { view } else { ctx.content_rect() };
    let r = egui::Area::new(egui::Id::new("license_warn")).order(egui::Order::Foreground).pivot(egui::Align2::CENTER_TOP).fixed_pos(egui::pos2(view.center().x, view.top() + 8.0)).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_max_width((view.width() - 32.0).clamp(200.0, 460.0));
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(egui::RichText::new(text).color(ACCENT)).wrap());
                let b = ui.small_button("×").on_hover_text("Скрыть");
                theme::mark(ui.ctx(), "license:warn:close", b.rect);
                if b.clicked() {
                    g.warn_closed = true;
                }
            });
        });
    });
    theme::mark(ctx, "license:warn", r.response.rect);
    ctx.request_repaint_after(Duration::from_secs(60));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_has_an_id_and_keeps_it() {
        let a = device().expect("machine id");
        assert_eq!(a.len(), 64);
        assert_eq!(Some(a), device());
    }

    #[test]
    fn a_permit_for_another_computer_or_a_changed_one_does_not_open() {
        let st = Stored { key: "RH-x".into(), permit: "{\"v\":1}".into(), sig: "00".into(), ..Default::default() };
        assert_eq!(evaluate(&st, now()), Err(Why::Lapse(Lapse::Forged)));
        assert_eq!(evaluate(&Stored::default(), now()), Err(Why::Fresh));
    }

    #[test]
    fn every_refusal_has_words() {
        for c in ["unknown", "revoked", "expired", "devices", "busy", "bad"] {
            assert!(!why_text(&Why::Refused { code: c.into(), devices: Some(1), wait_s: Some(90) }).is_empty());
        }
        assert!(why_text(&Why::Refused { code: "devices".into(), devices: Some(1), wait_s: None }).contains("другом компьютере"));
        assert!(why_text(&Why::Refused { code: "busy".into(), devices: None, wait_s: Some(90) }).contains("2 мин"));
    }
}
