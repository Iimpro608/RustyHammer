//! Local control port: one JSON object per line in, one JSON object per line out.
//! Each request is turned into an [`Action`] and goes through the same queue as the UI.
//!
//! request:  {"cmd": "status", "id": 1}
//! reply:    {"id": 1, "ok": true, "result": {...}}  or  {"id": 1, "ok": false, "error": "..."}

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::actions::{Action, Pending};

const MAX_LINE: u64 = 1 << 20;
const REPLY_TIMEOUT: Duration = Duration::from_secs(300);

pub fn start(port: u16, tx: mpsc::Sender<Pending>) -> std::io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let bound = listener.local_addr()?.port();
    std::thread::Builder::new().name("wfedit-control".into()).spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let tx = tx.clone();
            let _ = std::thread::Builder::new().name("wfedit-client".into()).spawn(move || serve(stream, tx));
        }
    })?;
    Ok(bound)
}

/// Clients connected now, and when one was last seen.
static CLIENTS: AtomicU32 = AtomicU32::new(0);
static SEEN: Mutex<Option<Instant>> = Mutex::new(None);

fn seen() {
    if let Ok(mut s) = SEEN.lock() {
        *s = Some(Instant::now());
    }
}

/// How long the port has had no client, once it had one; none while one is connected or before the first.
pub fn idle_for() -> Option<Duration> {
    if CLIENTS.load(Ordering::Relaxed) > 0 {
        return None;
    }
    SEEN.lock().ok().and_then(|s| *s).map(|t| t.elapsed())
}

struct Client;

impl Client {
    fn new() -> Client {
        CLIENTS.fetch_add(1, Ordering::Relaxed);
        seen();
        Client
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        seen();
        CLIENTS.fetch_sub(1, Ordering::Relaxed);
    }
}

fn serve(stream: TcpStream, tx: mpsc::Sender<Pending>) {
    if !stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false) {
        return;
    }
    let _client = Client::new();
    let Ok(read_half) = stream.try_clone() else { return };
    let mut reader = BufReader::new(read_half);
    let mut out = stream;
    loop {
        let mut buf = Vec::new();
        match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if buf.last() != Some(&b'\n') && buf.len() as u64 >= MAX_LINE {
            let _ = writeln!(out, "{}", json!({"id": null, "ok": false, "error": "line too long"}));
            return;
        }
        let line = String::from_utf8_lossy(&buf);
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle(&line, &tx);
        // one write: Display hands a big reply over in thousands of small pieces, each a send on the socket
        if out.write_all(format!("{reply}
").as_bytes()).and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

fn handle(line: &str, tx: &mpsc::Sender<Pending>) -> Value {
    let mut v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return json!({"id": null, "ok": false, "error": format!("bad json: {e}")}),
    };
    let id = v.as_object_mut().and_then(|o| o.remove("id")).unwrap_or(Value::Null);
    if v["cmd"] == "tools" {
        return json!({"id": id, "ok": true, "result": {"tools": crate::assist::tools_json()}});
    }
    dispatch(v, id, tx, None)
}

/// One request (without its `id`) through the editor's queue; `assist` marks it as the assistant's.
pub(crate) fn dispatch(v: Value, id: Value, tx: &mpsc::Sender<Pending>, assist: Option<crate::assist::Origin>) -> Value {
    let action: Action = match serde_json::from_value(v) {
        Ok(a) => a,
        Err(e) if assist.is_some() => return json!({"id": id, "ok": false, "error": format!("{e}; the tools list says what each command takes")}),
        Err(e) => {
            return json!({"id": id, "ok": false, "error": format!("{e}; commands: {}", Action::NAMES.join(", "))});
        }
    };
    if assist.is_some() {
        if let Err(e) = crate::assist::guard(&action) {
            return json!({"id": id, "ok": false, "error": e});
        }
    }
    let (rtx, rrx) = mpsc::channel();
    if tx.send(Pending { action, reply: Some(rtx), from_view: false, assist }).is_err() {
        return json!({"id": id, "ok": false, "error": "editor is shutting down"});
    }
    crate::idle::wake();
    match rrx.recv_timeout(REPLY_TIMEOUT) {
        Ok(Ok(result)) => json!({"id": id, "ok": true, "result": result}),
        Ok(Err(e)) => json!({"id": id, "ok": false, "error": e}),
        Err(_) => json!({"id": id, "ok": false, "error": "no reply from the editor"}),
    }
}
