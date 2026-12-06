//! The key server's own part: the list of keys in `data/keys.json`, the decision on one request, the
//! signing key, limits on tries from one address, and the connection loop. The key form and the permit are
//! the editor's (`core`).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use crate::license_core as core;
use crate::collab::server::write_durable;
use crate::collab::tls;
use core::{Answer, Ask, Permit, code};

/// Connections served at once; one more is closed at once.
const AT_ONCE: usize = 64;
/// A request is one short line.
const MAX_LINE: u64 = 4096;
const READ_TIME: Duration = Duration::from_secs(10);
/// Wrong keys from one address within the window before it waits out the rest of the window.
pub const WRONG_TRIES: u32 = 8;
pub const WRONG_WINDOW: u64 = 15 * 60;
/// Requests of any kind from one address within a minute.
pub const PER_MINUTE: u32 = 30;

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Device {
    /// The editor's computer hash; the computer itself is not known here.
    pub id: String,
    pub first: u64,
    pub last: u64,
    #[serde(default)]
    pub version: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct KeyRec {
    pub id: u64,
    pub key: String,
    pub label: String,
    pub devices_max: u32,
    /// The key's last day as given (`YYYY-MM-DD`) and as the moment it ends.
    #[serde(default)]
    pub until: Option<String>,
    #[serde(default)]
    pub until_ts: Option<u64>,
    #[serde(default)]
    pub revoked: Option<u64>,
    pub created: u64,
    #[serde(default)]
    pub devices: Vec<Device>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Keys {
    pub next: u64,
    pub keys: Vec<KeyRec>,
}

impl Keys {
    /// By the key in any typed form, by `#id`, or by its last five signs when only one key ends so.
    pub fn find(&self, what: &str) -> Result<usize, String> {
        let w = what.trim();
        if let Some(n) = w.strip_prefix('#').and_then(|n| n.parse::<u64>().ok()) {
            return self.keys.iter().position(|k| k.id == n).ok_or_else(|| format!("Ключа #{n} нет."));
        }
        if let Ok(k) = core::normalize(w) {
            return self.keys.iter().position(|r| r.key == k).ok_or_else(|| "Такого ключа нет.".to_string());
        }
        let t = w.to_uppercase();
        let hits: Vec<usize> = self.keys.iter().enumerate().filter(|(_, k)| t.len() == 5 && k.key.ends_with(&t)).map(|(i, _)| i).collect();
        match hits.as_slice() {
            [i] => Ok(*i),
            [] => Err(format!("Ключа «{w}» нет: нужен весь ключ, его последние пять знаков или #номер.")),
            _ => Err(format!("На «{w}» кончаются несколько ключей: дайте весь ключ или #номер.")),
        }
    }
}

/// What one request comes to.
#[derive(Debug, PartialEq)]
pub enum Decision {
    Permit(Permit),
    Refuse { code: &'static str, devices: Option<u32> },
}

/// The rule itself: a known, live key gets a permit for this computer while it has room for it. Changes the
/// list (a new computer, the last check); the caller writes it.
pub fn decide(keys: &mut Keys, ask: &Ask, now: u64, hours: u64) -> Decision {
    let Ok(k) = core::normalize(&ask.key) else { return Decision::Refuse { code: code::UNKNOWN, devices: None } };
    if ask.device.len() != 64 || !ask.device.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Decision::Refuse { code: code::BAD, devices: None };
    }
    let Some(rec) = keys.keys.iter_mut().find(|r| r.key == k) else { return Decision::Refuse { code: code::UNKNOWN, devices: None } };
    if rec.revoked.is_some() {
        return Decision::Refuse { code: code::REVOKED, devices: None };
    }
    if rec.until_ts.is_some_and(|u| now >= u) {
        return Decision::Refuse { code: code::EXPIRED, devices: None };
    }
    let version: String = ask.version.chars().take(80).collect();
    match rec.devices.iter_mut().find(|d| d.id == ask.device) {
        Some(d) => {
            d.last = now;
            d.version = version;
        }
        None => {
            if rec.devices.len() >= rec.devices_max.max(1) as usize {
                return Decision::Refuse { code: code::DEVICES, devices: Some(rec.devices_max) };
            }
            rec.devices.push(Device { id: ask.device.clone(), first: now, last: now, version });
        }
    }
    let until = (now + hours.max(1) * 3600).min(rec.until_ts.unwrap_or(u64::MAX));
    Decision::Permit(Permit { v: 1, key: rec.id, device: ask.device.clone(), issued: now, until, key_until: rec.until_ts })
}

/// `data/keys.json` behind a lock file: the running server and a command typed beside it change it in turn.
pub struct Store {
    path: PathBuf,
    lock: PathBuf,
}

impl Store {
    pub fn new(data: &Path) -> Store {
        Store { path: data.join("keys.json"), lock: data.join("keys.lock") }
    }

    pub fn read(&self) -> Result<Keys, String> {
        match std::fs::read_to_string(&self.path) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{}: {e}", self.path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Keys { next: 1, keys: Vec::new() }),
            Err(e) => Err(format!("{}: {e}", self.path.display())),
        }
    }

    /// Reads, lets `f` change the list, writes it back when it changed.
    pub fn with<R>(&self, f: impl FnOnce(&mut Keys) -> R) -> Result<R, String> {
        let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&self.lock).map_err(|e| format!("{}: {e}", self.lock.display()))?;
        lock.lock().map_err(|e| format!("{}: {e}", self.lock.display()))?;
        let before = self.read()?;
        let mut keys = before.clone();
        let r = f(&mut keys);
        if keys != before {
            let text = serde_json::to_string_pretty(&keys).map_err(|e| e.to_string())?;
            write_durable(&self.path, text.as_bytes())?;
            crate::accounts::restrict(&self.path);
        }
        Ok(r)
    }
}

/// The Ed25519 key permits are signed with: made on the first start, kept in `data/signing.pk8`. Its public
/// half is built into the editor; losing the file means a new editor build for everyone.
pub struct Signer {
    pair: ring::signature::Ed25519KeyPair,
}

impl Signer {
    pub fn load_or_make(data: &Path) -> Result<(Signer, bool), String> {
        let p = data.join("signing.pk8");
        let mut fresh = false;
        if !p.exists() {
            let doc = ring::signature::Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).map_err(|_| "ключ подписи не создан".to_string())?;
            write_durable(&p, doc.as_ref())?;
            crate::accounts::restrict(&p);
            fresh = true;
        }
        let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| format!("{}: не ключ подписи", p.display()))?;
        Ok((Signer { pair }, fresh))
    }

    pub fn from_pkcs8(bytes: &[u8]) -> Option<Signer> {
        ring::signature::Ed25519KeyPair::from_pkcs8(bytes).ok().map(|pair| Signer { pair })
    }

    pub fn public_hex(&self) -> String {
        use ring::signature::KeyPair;
        core::hex(self.pair.public_key().as_ref())
    }

    /// The permit's text and the hex signature over it.
    pub fn sign(&self, p: &Permit) -> (String, String) {
        let text = core::permit_text(p);
        let sig = self.pair.sign(&core::signed_bytes(&text));
        (text, core::hex(sig.as_ref()))
    }
}

#[derive(Default)]
struct Seen {
    minute: (u64, u32),
    wrong: (u64, u32),
}

/// Tries from one address. A wrong key counts; after `WRONG_TRIES` in a window the address waits out the
/// window, whatever it sends. Any request counts towards `PER_MINUTE`.
#[derive(Default)]
pub struct Limiter {
    by: HashMap<IpAddr, Seen>,
}

impl Limiter {
    /// None to go on, or the seconds to wait.
    pub fn allow(&mut self, ip: IpAddr, now: u64) -> Option<u64> {
        if self.by.len() > 100_000 {
            self.by.retain(|_, s| now < s.wrong.0 + WRONG_WINDOW || now < s.minute.0 + 60);
        }
        let s = self.by.entry(ip).or_default();
        if s.wrong.1 >= WRONG_TRIES && now < s.wrong.0 + WRONG_WINDOW {
            return Some(s.wrong.0 + WRONG_WINDOW - now);
        }
        if now >= s.minute.0 + 60 {
            s.minute = (now, 0);
        }
        s.minute.1 += 1;
        if s.minute.1 > PER_MINUTE {
            return Some(s.minute.0 + 60 - now);
        }
        None
    }

    pub fn wrong(&mut self, ip: IpAddr, now: u64) {
        let s = self.by.entry(ip).or_default();
        if now >= s.wrong.0 + WRONG_WINDOW {
            s.wrong = (now, 0);
        }
        s.wrong.1 += 1;
    }

    /// Takes back a try counted as wrong at `taken` before its answer was known; only in the window it was
    /// counted in, a newer window keeps its own count.
    pub fn right(&mut self, ip: IpAddr, taken: u64) {
        if let Some(s) = self.by.get_mut(&ip).filter(|s| s.wrong.0 <= taken && taken < s.wrong.0 + WRONG_WINDOW) {
            s.wrong.1 = s.wrong.1.saturating_sub(1);
        }
    }

    /// `allow`, and the try counted as wrong at once: requests sent side by side cannot all pass before the
    /// first wrong answer is counted.
    pub fn take(&mut self, ip: IpAddr, now: u64) -> Option<u64> {
        let w = self.allow(ip, now);
        if w.is_none() {
            self.wrong(ip, now);
        }
        w
    }
}

pub struct Server {
    pub store: Store,
    pub signer: Signer,
    pub hours: u64,
    pub log: PathBuf,
    limiter: Mutex<Limiter>,
}

impl Server {
    pub fn new(data: &Path, signer: Signer, hours: u64) -> Server {
        Server { store: Store::new(data), signer, hours, log: data.join("license.log"), limiter: Mutex::new(Limiter::default()) }
    }

    pub fn say(&self, line: &str) {
        eprintln!("{line}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log) {
            let _ = writeln!(f, "{} {line}", crate::doc::chrono_stamp());
        }
    }

    /// One request, already read; the answer to send.
    pub fn answer(&self, ip: IpAddr, line: &str, now: u64) -> Answer {
        if let Some(wait) = self.limiter.lock().unwrap().take(ip, now) {
            return Answer { code: Some(code::BUSY.into()), wait_s: Some(wait), now: Some(now), ..Default::default() };
        }
        let Ok(ask) = serde_json::from_str::<Ask>(line) else {
            self.say(&format!("{ip}: непонятный запрос"));
            return Answer { code: Some(code::BAD.into()), now: Some(now), ..Default::default() };
        };
        let d = match self.store.with(|k| decide(k, &ask, now, self.hours)) {
            Ok(d) => d,
            Err(e) => {
                self.limiter.lock().unwrap().right(ip, now);
                self.say(&format!("список ключей не прочитан: {e}"));
                return Answer { code: Some(code::BAD.into()), now: Some(now), ..Default::default() };
            }
        };
        let tail = core::normalize(&ask.key).map(|k| core::tail(&k)).unwrap_or_else(|_| "?".into());
        let dev = ask.device.get(..8).unwrap_or("?");
        if !matches!(d, Decision::Refuse { code: code::UNKNOWN | code::BAD, .. }) {
            self.limiter.lock().unwrap().right(ip, now);
        }
        match d {
            Decision::Permit(p) => {
                self.say(&format!("{ip}: ключ …{tail} (#{}) компьютер {dev} — разрешено до {} ({})", p.key, stamp(p.until), ask.version.chars().take(40).collect::<String>()));
                let (text, sig) = self.signer.sign(&p);
                Answer { ok: true, permit: Some(text), sig: Some(sig), now: Some(now), ..Default::default() }
            }
            Decision::Refuse { code: c, devices } => {
                self.say(&format!("{ip}: ключ …{tail} компьютер {dev} — отказ: {c}"));
                Answer { code: Some(c.into()), devices, now: Some(now), ..Default::default() }
            }
        }
    }
}

/// `YYYY-MM-DD HH:MM` UTC.
pub fn stamp(t: u64) -> String {
    let (y, m, d) = core::civil(t);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02} UTC", t % 86400 / 3600, t % 3600 / 60)
}

/// Serves until the process ends.
pub fn serve(listener: TcpListener, srv: Arc<Server>, tls: Arc<rustls::ServerConfig>) {
    let busy = Arc::new(AtomicUsize::new(0));
    for sock in listener.incoming() {
        let Ok(sock) = sock else { continue };
        if busy.load(Ordering::Relaxed) >= AT_ONCE {
            drop(sock);
            continue;
        }
        busy.fetch_add(1, Ordering::Relaxed);
        let (srv, tls, busy) = (srv.clone(), tls.clone(), busy.clone());
        let _ = std::thread::Builder::new().name("license-conn".into()).spawn(move || {
            one(sock, &srv, tls);
            busy.fetch_sub(1, Ordering::Relaxed);
        });
    }
}

fn one(sock: TcpStream, srv: &Server, tls: Arc<rustls::ServerConfig>) {
    let Ok(peer) = sock.peer_addr() else { return };
    let _ = sock.set_write_timeout(Some(READ_TIME));
    let Ok(mut st) = tls::accept(sock, tls, READ_TIME) else { return };
    let mut line = String::new();
    if BufReader::new((&mut st.reader).take(MAX_LINE)).read_line(&mut line).is_err() || !line.ends_with('\n') {
        let _ = st.raw.shutdown(std::net::Shutdown::Both);
        return;
    }
    let a = srv.answer(peer.ip(), line.trim(), unix_now());
    let mut out = serde_json::to_string(&a).unwrap_or_default();
    out.push('\n');
    let _ = st.writer.write_all(out.as_bytes());
    // dropping the writer sends what was written and closes the connection
    drop(st.writer);
    std::thread::sleep(Duration::from_millis(200));
}
