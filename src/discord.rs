//! «Rusty Hammer» and what is being done, in the Discord profile ("Rich Presence").
//!
//! Discord listens on the local pipes `\\.\pipe\discord-ipc-0` … `-9`. A frame is `u32 LE opcode`,
//! `u32 LE length` and that many bytes of JSON: 0 handshake, 1 command or event, 2 close, 3 ping, 4 pong.
//! All pipe work is on one thread of its own; the frame system only hands it a new [`Status`] when the
//! words change.

use std::io::{self, Read, Write};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::lang::tr;

/// The application number from the Discord Developer Portal. Empty: no status at all.
const APP_ID: &str = "1580321627378417756";

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;

/// Discord drops activity updates sent more often than this; clearing goes out at once.
const GAP: Duration = Duration::from_secs(15);
/// Between attempts while Discord is not running.
const RETRY: Duration = Duration::from_secs(20);
/// How often the thread looks at the pipe for pings and replies.
const TICK: Duration = Duration::from_millis(250);
const HANDSHAKE_WAIT: Duration = Duration::from_secs(5);
/// On exit: for the reply to the clearing command, and for the thread itself.
const QUIT_WAIT: Duration = Duration::from_millis(300);
const SHUTDOWN_WAIT: Duration = Duration::from_millis(1500);
/// Discord's own limits for `details` and `state`.
const MAX_CHARS: usize = 128;
const MIN_CHARS: usize = 2;
/// No reply of Discord is anywhere near this; a bigger length means the stream is out of step.
const MAX_FRAME: usize = 1 << 20;

/// The two lines under the program's name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Status {
    pub details: String,
    pub state: String,
}

enum Msg {
    Show(Option<Status>),
    Quit(Sender<()>),
}

static LINK: Mutex<Option<Sender<Msg>>> = Mutex::new(None);

/// `RH_DISCORD_APP_ID` first, so a number can be tried without a rebuild.
fn app_id() -> Option<String> {
    let env = std::env::var("RH_DISCORD_APP_ID").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let id = env.unwrap_or_else(|| APP_ID.to_string());
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// Starts the thread and the system that feeds it. Without an application number nothing runs.
pub fn add(app: &mut App) {
    let Some(id) = app_id() else { return };
    let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let large_text = format!("{} {}", crate::app::NAME, crate::app::VERSION);
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("discord".into()).spawn(move || worker(&id, started, &large_text, rx, &mut IpcPipe::connect));
    if let Err(e) = spawned {
        crate::wlog!("Discord: поток не запущен: {e}");
        return;
    }
    *LINK.lock().unwrap() = Some(tx);
    app.add_systems(Update, feed);
}

/// Clears the status and lets the pipe go; returns within [`SHUTDOWN_WAIT`] even if Discord hangs.
pub fn shutdown() {
    let Some(tx) = LINK.lock().unwrap().take() else { return };
    let (ack, done) = mpsc::channel();
    if tx.send(Msg::Quit(ack)).is_ok() {
        let _ = done.recv_timeout(SHUTDOWN_WAIT);
    }
}

/// What the editor is busy with, as the frame system sees it.
#[derive(Default)]
pub struct Seen<'a> {
    pub start_screen: bool,
    pub building: bool,
    pub together: bool,
    pub map: Option<&'a str>,
    pub mode: Option<&'a str>,
}

/// The status for `seen`, in the interface language.
pub fn status(seen: &Seen) -> Status {
    let details = if seen.start_screen {
        tr("На стартовом экране").into_owned()
    } else if seen.building {
        tr("Собирает карту").into_owned()
    } else if seen.together {
        tr("Строит вместе с друзьями").into_owned()
    } else {
        match seen.map.map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => format!("{}: {m}", tr("Строит карту")),
            None => tr("Строит карту").into_owned(),
        }
    };
    let state = if seen.start_screen { String::new() } else { seen.mode.map(|m| tr(m).into_owned()).unwrap_or_default() };
    Status { details, state }
}

/// Trimmed and cut to Discord's length in characters; a line too short to be accepted is left out.
fn fit(s: &str) -> Option<String> {
    let s: String = s.trim().chars().take(MAX_CHARS).collect();
    let s = s.trim_end().to_string();
    (s.chars().count() >= MIN_CHARS).then_some(s)
}

fn activity(st: &Status, started: u64, large_text: &str) -> Value {
    let mut a = json!({
        "timestamps": {"start": started},
        "assets": {"large_image": "logo", "large_text": fit(large_text).unwrap_or_default()},
    });
    if let Some(d) = fit(&st.details) {
        a["details"] = json!(d);
    }
    if let Some(s) = fit(&st.state) {
        a["state"] = json!(s);
    }
    a
}

fn set_activity(st: Option<&Status>, started: u64, large_text: &str, nonce: &str) -> Value {
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {"pid": std::process::id(), "activity": st.map(|s| activity(s, started, large_text))},
        "nonce": nonce,
    })
}

fn encode(op: u32, body: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(8 + body.len());
    f.extend_from_slice(&op.to_le_bytes());
    f.extend_from_slice(&(body.len() as u32).to_le_bytes());
    f.extend_from_slice(body);
    f
}

/// Opcode and body length from a frame header.
fn header(h: &[u8; 8]) -> io::Result<(u32, usize)> {
    let op = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    let len = u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize;
    if len > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("кадр длиной {len}")));
    }
    Ok((op, len))
}

/// One frame from the front of `buf` and the bytes it took; None while it is not all there.
fn decode(buf: &[u8]) -> io::Result<Option<(u32, Vec<u8>, usize)>> {
    let Some(h) = buf.get(..8) else { return Ok(None) };
    let (op, len) = header(h.try_into().unwrap())?;
    Ok(buf.get(8..8 + len).map(|b| (op, b.to_vec(), 8 + len)))
}

/// A connection to Discord: whole frames out, whole frames in without ever waiting for them.
trait Pipe {
    fn send(&mut self, op: u32, body: &[u8]) -> io::Result<()>;
    fn poll(&mut self) -> io::Result<Option<(u32, Vec<u8>)>>;
}

/// The Windows pipe. It is opened for synchronous I/O, where a read waiting for data would also hold every
/// write behind it and could hang the thread for good; so it is read only once `PeekNamedPipe` says the
/// whole frame is already there.
struct IpcPipe {
    file: std::fs::File,
}

impl IpcPipe {
    fn connect(id: &str) -> Result<Box<dyn Pipe>, String> {
        let mut file = None;
        for i in 0..10 {
            if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")) {
                file = Some(f);
                break;
            }
        }
        let Some(file) = file else { return Err("Discord не запущен".into()) };
        let mut p = IpcPipe { file };
        handshake(&mut p, id)?;
        Ok(Box::new(p))
    }

    #[cfg(windows)]
    fn peek(&self, buf: &mut [u8]) -> io::Result<usize> {
        use std::os::windows::io::AsRawHandle;
        unsafe extern "system" {
            fn PeekNamedPipe(pipe: *mut std::ffi::c_void, buf: *mut std::ffi::c_void, size: u32, read: *mut u32, avail: *mut u32, left: *mut u32) -> i32;
        }
        let mut avail = 0u32;
        // SAFETY: the handle is the open pipe of `self.file`; the buffer and its size come from one slice
        let ok = unsafe { PeekNamedPipe(self.file.as_raw_handle(), buf.as_mut_ptr().cast(), buf.len() as u32, std::ptr::null_mut(), &mut avail, std::ptr::null_mut()) };
        if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(avail as usize) }
    }

    #[cfg(not(windows))]
    fn peek(&self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "нет Discord IPC"))
    }
}

impl Pipe for IpcPipe {
    fn send(&mut self, op: u32, body: &[u8]) -> io::Result<()> {
        self.file.write_all(&encode(op, body))?;
        self.file.flush()
    }

    fn poll(&mut self) -> io::Result<Option<(u32, Vec<u8>)>> {
        let mut h = [0u8; 8];
        if self.peek(&mut h)? < 8 {
            return Ok(None);
        }
        let (op, len) = header(&h)?;
        if self.peek(&mut [])? < 8 + len {
            return Ok(None);
        }
        let mut f = vec![0u8; 8 + len];
        self.file.read_exact(&mut f)?;
        Ok(Some((op, f.split_off(8))))
    }
}

/// Sends the handshake and waits for `READY`.
fn handshake(p: &mut dyn Pipe, id: &str) -> Result<(), String> {
    let hello = json!({"v": 1, "client_id": id}).to_string();
    p.send(OP_HANDSHAKE, hello.as_bytes()).map_err(|e| e.to_string())?;
    let until = Instant::now() + HANDSHAKE_WAIT;
    while Instant::now() < until {
        match p.poll().map_err(|e| e.to_string())? {
            Some((OP_FRAME, b)) if serde_json::from_slice::<Value>(&b).is_ok_and(|v| v["evt"] == "READY") => return Ok(()),
            Some((OP_CLOSE, b)) => return Err(close_reason(&b)),
            Some((OP_PING, b)) => p.send(OP_PONG, &b).map_err(|e| e.to_string())?,
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Err("Discord не ответил".into())
}

/// Discord's words when it closes the pipe, such as a wrong application number.
fn close_reason(body: &[u8]) -> String {
    let v: Value = serde_json::from_slice(body).unwrap_or_default();
    match (v["code"].as_i64(), v["message"].as_str()) {
        (Some(c), Some(m)) => format!("Discord закрыл связь: {c} {m}"),
        (_, Some(m)) => format!("Discord закрыл связь: {m}"),
        _ => "Discord закрыл связь".into(),
    }
}

/// What has gone out and when, so an unchanged status is never sent and a changed one waits out [`GAP`].
#[derive(Default)]
struct Pacer {
    shown: Option<Status>,
    last: Option<Instant>,
}

impl Pacer {
    fn due(&self, want: &Option<Status>, now: Instant) -> bool {
        *want != self.shown && (want.is_none() || self.last.is_none_or(|t| now.duration_since(t) >= GAP))
    }

    fn sent(&mut self, want: &Option<Status>, now: Instant) {
        self.shown = want.clone();
        self.last = Some(now);
    }
}

enum Ended {
    Quit,
    Lost(String),
}

type Connect<'a> = dyn FnMut(&str) -> Result<Box<dyn Pipe>, String> + 'a;

/// The thread: connects while there is something to show, keeps the status up to date, comes back after
/// Discord is restarted. One log line when it connects and one when it cannot, not one per attempt.
fn worker(id: &str, started: u64, large_text: &str, rx: Receiver<Msg>, connect: &mut Connect) {
    let mut want: Option<Status> = None;
    let mut told_fail = false;
    let mut retry_at: Option<Instant> = None;
    loop {
        // nothing to show, or a failed attempt not long ago: only listen
        let wait = if want.is_none() { None } else { retry_at.map(|t| t.saturating_duration_since(Instant::now())).filter(|d| !d.is_zero()) };
        if want.is_none() || wait.is_some() {
            let got = match wait {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(d) => rx.recv_timeout(d),
            };
            match got {
                Ok(Msg::Show(s)) => want = s,
                Ok(Msg::Quit(ack)) => {
                    let _ = ack.send(());
                    return;
                }
                Err(RecvTimeoutError::Timeout) => retry_at = None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        }
        match connect(id) {
            Ok(mut pipe) => {
                told_fail = false;
                crate::wlog!("Discord: статус показан");
                match serve(pipe.as_mut(), &rx, &mut want, started, large_text) {
                    Ended::Quit => return,
                    Ended::Lost(why) => crate::wlog!("Discord: связь прервалась: {why}"),
                }
            }
            Err(e) => {
                if !told_fail {
                    crate::wlog!("Discord: статус не показан ({e}), пробую снова в фоне");
                    told_fail = true;
                }
            }
        }
        retry_at = Some(Instant::now() + RETRY);
    }
}

fn serve(pipe: &mut dyn Pipe, rx: &Receiver<Msg>, want: &mut Option<Status>, started: u64, large_text: &str) -> Ended {
    let mut pacer = Pacer::default();
    let mut n = 0u64;
    let mut told_error = false;
    let mut nonce = || {
        n += 1;
        format!("{}-{n}", std::process::id())
    };
    loop {
        match rx.recv_timeout(TICK) {
            Ok(Msg::Show(s)) => *want = s,
            Ok(Msg::Quit(ack)) => {
                if pacer.shown.is_some() {
                    let clear = set_activity(None, started, large_text, &nonce()).to_string();
                    if pipe.send(OP_FRAME, clear.as_bytes()).is_ok() {
                        let until = Instant::now() + QUIT_WAIT;
                        while Instant::now() < until && matches!(pipe.poll(), Ok(None)) {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }
                }
                let _ = ack.send(());
                return Ended::Quit;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ended::Quit,
        }
        loop {
            match pipe.poll() {
                Ok(None) => break,
                Ok(Some((OP_PING, b))) => {
                    if let Err(e) = pipe.send(OP_PONG, &b) {
                        return Ended::Lost(e.to_string());
                    }
                }
                Ok(Some((OP_CLOSE, b))) => return Ended::Lost(close_reason(&b)),
                Ok(Some((OP_FRAME, b))) => {
                    let v: Value = serde_json::from_slice(&b).unwrap_or_default();
                    if v["evt"] == "ERROR" && !told_error {
                        crate::wlog!("Discord: статус не принят: {}", v["data"]["message"].as_str().unwrap_or("?"));
                        told_error = true;
                    }
                }
                Ok(Some(_)) => {}
                Err(e) => return Ended::Lost(e.to_string()),
            }
        }
        let now = Instant::now();
        if pacer.due(want, now) {
            let cmd = set_activity(want.as_ref(), started, large_text, &nonce()).to_string();
            if let Err(e) = pipe.send(OP_FRAME, cmd.as_bytes()) {
                return Ended::Lost(e.to_string());
            }
            pacer.sent(want, now);
        }
    }
}

/// Twice a second: works out the status and hands it over when it differs from the last one.
#[allow(clippy::too_many_arguments)]
fn feed(
    mut next: Local<Option<Instant>>,
    mut last: Local<Option<Option<Status>>>,
    set: Res<crate::settings::Settings>,
    session: Res<crate::app::Session>,
    ed: Option<Res<crate::editor::Editor>>,
    view: Option<Res<crate::editor::ViewState>>,
    build: Option<Res<crate::buildjob::BuildUi>>,
    actions: Option<Res<crate::actions::Actions>>,
) {
    let now = Instant::now();
    if next.is_some_and(|t| now < t) && !set.is_changed() {
        return;
    }
    *next = Some(now + Duration::from_millis(500));
    let want = set.discord.then(|| {
        let on_map = crate::license::ok() && !session.start && ed.is_some();
        let name = ed.as_ref().filter(|_| set.discord_map).and_then(|e| e.doc.path.file_stem().map(|s| s.to_string_lossy().into_owned()));
        let mode = view.as_ref().map(|v| v.mode).filter(|m| *m != crate::modes::Mode::All).map(|m| m.def().label);
        let building = build.as_ref().is_some_and(|b| b.job.as_ref().is_some_and(|j| j.running())) || actions.as_ref().is_some_and(|a| a.build.as_ref().is_some_and(|b| !b.proc.done()));
        status(&Seen { start_screen: !on_map, building, together: crate::collab::client::shared(), map: name.as_deref(), mode })
    });
    if last.as_ref() == Some(&want) {
        return;
    }
    if let Some(tx) = LINK.lock().unwrap().as_ref() {
        let _ = tx.send(Msg::Show(want.clone()));
    }
    *last = Some(want);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[test]
    fn frames_round_trip() {
        let f = encode(OP_FRAME, br#"{"evt":"READY"}"#);
        assert_eq!(&f[..4], &1u32.to_le_bytes());
        assert_eq!(&f[4..8], &15u32.to_le_bytes());
        let (op, body, used) = decode(&f).unwrap().unwrap();
        assert_eq!((op, body.as_slice(), used), (OP_FRAME, &br#"{"evt":"READY"}"#[..], f.len()));
        // a frame cut short is waited for, not misread
        assert!(decode(&f[..f.len() - 1]).unwrap().is_none());
        assert!(decode(&f[..5]).unwrap().is_none());
        let mut huge = encode(OP_FRAME, b"");
        huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&huge).is_err());
    }

    #[test]
    fn lines_cut_by_characters() {
        let long = "Ж".repeat(200);
        let cut = fit(&long).unwrap();
        assert_eq!(cut.chars().count(), MAX_CHARS);
        assert!(cut.len() > MAX_CHARS, "cyrillic is two bytes a character");
        assert_eq!(fit("  а  "), None);
        assert_eq!(fit("ок").as_deref(), Some("ок"));
        assert_eq!(fit(""), None);
    }

    #[test]
    fn activity_carries_only_the_status() {
        let st = Status { details: "Строит карту: village".into(), state: String::new() };
        let v = set_activity(Some(&st), 1_700_000_000, "Rusty Hammer 1.0", "n-1");
        assert_eq!(v["cmd"], "SET_ACTIVITY");
        assert_eq!(v["nonce"], "n-1");
        assert_eq!(v["args"]["pid"], std::process::id());
        let a = &v["args"]["activity"];
        assert_eq!(a["details"], "Строит карту: village");
        assert!(a.get("state").is_none(), "an empty line is left out: {a}");
        assert_eq!(a["timestamps"]["start"], 1_700_000_000u64);
        assert_eq!(a["assets"]["large_image"], "logo");
        assert_eq!(a["assets"]["large_text"], "Rusty Hammer 1.0");
        let keys: Vec<&str> = a.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 3, "{keys:?}");
        assert!(set_activity(None, 0, "x", "n")["args"]["activity"].is_null());
    }

    #[test]
    fn status_words_for_each_state() {
        let s = |seen: Seen| status(&seen);
        assert_eq!(s(Seen { start_screen: true, mode: Some("Блоки"), ..Default::default() }), Status { details: "На стартовом экране".into(), state: String::new() });
        assert_eq!(s(Seen { map: Some("village"), mode: Some("Земля"), ..Default::default() }), Status { details: "Строит карту: village".into(), state: "Земля".into() });
        assert_eq!(s(Seen { map: None, ..Default::default() }).details, "Строит карту");
        assert_eq!(s(Seen { building: true, together: true, map: Some("v"), ..Default::default() }).details, "Собирает карту");
        assert_eq!(s(Seen { together: true, map: Some("v"), ..Default::default() }).details, "Строит вместе с друзьями");
    }

    #[test]
    fn pacer_sends_only_changes_and_not_too_often() {
        let t0 = Instant::now();
        let a = Some(Status { details: "один".into(), state: String::new() });
        let b = Some(Status { details: "два".into(), state: String::new() });
        let mut p = Pacer::default();
        assert!(!p.due(&None, t0), "nothing shown, nothing to clear");
        assert!(p.due(&a, t0));
        p.sent(&a, t0);
        assert!(!p.due(&a, t0 + GAP * 2), "unchanged");
        assert!(!p.due(&b, t0 + GAP - Duration::from_secs(1)), "changed, but too soon");
        assert!(p.due(&b, t0 + GAP));
        assert!(p.due(&None, t0 + Duration::from_secs(1)), "clearing waits for nothing");
    }

    /// Takes the frames queued in `incoming`; what is sent goes to `sent`.
    struct Fake {
        incoming: VecDeque<(u32, Vec<u8>)>,
        sent: Arc<Mutex<Vec<(u32, Value)>>>,
    }

    impl Pipe for Fake {
        fn send(&mut self, op: u32, body: &[u8]) -> io::Result<()> {
            // through the real encoding, as Discord would read it
            let (op, body, _) = decode(&encode(op, body))?.unwrap();
            self.sent.lock().unwrap().push((op, serde_json::from_slice(&body).unwrap_or(Value::Null)));
            Ok(())
        }
        fn poll(&mut self) -> io::Result<Option<(u32, Vec<u8>)>> {
            Ok(self.incoming.pop_front())
        }
    }

    #[test]
    fn handshake_reads_ready_and_reports_a_refusal() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let mut ok = Fake { incoming: VecDeque::from([(OP_FRAME, br#"{"cmd":"DISPATCH","evt":"READY"}"#.to_vec())]), sent: sent.clone() };
        handshake(&mut ok, "123").unwrap();
        assert_eq!(sent.lock().unwrap()[0], (OP_HANDSHAKE, json!({"v": 1, "client_id": "123"})));
        let mut no = Fake { incoming: VecDeque::from([(OP_CLOSE, br#"{"code":4000,"message":"Invalid Client ID"}"#.to_vec())]), sent };
        assert_eq!(handshake(&mut no, "1").unwrap_err(), "Discord закрыл связь: 4000 Invalid Client ID");
    }

    #[test]
    fn worker_answers_pings_shows_and_clears_on_exit() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let pipe_sent = sent.clone();
        let (tx, rx) = mpsc::channel();
        let st = Status { details: "Строит карту".into(), state: "Блоки".into() };
        tx.send(Msg::Show(Some(st.clone()))).unwrap();
        // the same status again is not sent twice
        tx.send(Msg::Show(Some(st))).unwrap();
        let (ack, done) = mpsc::channel();
        let quit = std::thread::spawn(move || {
            std::thread::sleep(TICK * 3);
            tx.send(Msg::Quit(ack)).unwrap();
            done.recv_timeout(Duration::from_secs(5)).is_ok()
        });
        let mut connects = 0;
        let mut connect = |id: &str| -> Result<Box<dyn Pipe>, String> {
            assert_eq!(id, "42");
            connects += 1;
            Ok(Box::new(Fake { incoming: VecDeque::from([(OP_PING, br#"{"n":7}"#.to_vec())]), sent: pipe_sent.clone() }))
        };
        worker("42", 5, "Rusty Hammer 1.0", rx, &mut connect);
        assert!(quit.join().unwrap(), "exit was acknowledged");
        assert_eq!(connects, 1);
        let sent = sent.lock().unwrap();
        assert_eq!(sent.len(), 3, "{sent:?}");
        assert_eq!(sent[0], (OP_PONG, json!({"n": 7})));
        assert_eq!(sent[1].0, OP_FRAME);
        assert_eq!(sent[1].1["args"]["activity"]["state"], "Блоки");
        assert!(sent[2].1["args"]["activity"].is_null(), "cleared on exit: {:?}", sent[2]);
    }

    #[test]
    fn worker_stays_quiet_without_discord_and_with_nothing_to_show() {
        let (tx, rx) = mpsc::channel();
        let mut connects = 0;
        let mut connect = |_: &str| -> Result<Box<dyn Pipe>, String> {
            connects += 1;
            Err("Discord не запущен".into())
        };
        tx.send(Msg::Show(None)).unwrap();
        tx.send(Msg::Show(Some(Status { details: "аа".into(), state: String::new() }))).unwrap();
        let (ack, done) = mpsc::channel();
        tx.send(Msg::Quit(ack)).unwrap();
        worker("1", 0, "x", rx, &mut connect);
        assert!(done.try_recv().is_ok());
        assert_eq!(connects, 1, "one attempt, then a wait of {RETRY:?}");
    }
}
