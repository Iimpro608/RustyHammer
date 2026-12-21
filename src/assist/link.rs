//! The link: port, key, connections, the pointer file and the bridge kept in the data folder.

use super::*;


pub(super) struct Server {
    pub(super) port: u16,
    pub(super) key: String,
    pub(super) stop: Arc<AtomicBool>,
}

/// Every accepted connection, with whether it gave the key: «Отключить» cuts them all.
pub(super) static CONNS: Mutex<Vec<(u64, TcpStream, bool)>> = Mutex::new(Vec::new());
pub(super) static NEXT_CONN: AtomicU64 = AtomicU64::new(1);
/// Bumped whenever the link opens or closes: requests queued before that are stale.
pub(super) static GEN: AtomicU64 = AtomicU64::new(1);
/// Assistants on the link at once, and connections still owing the key.
const MAX_ASSISTANTS: usize = 4;
const MAX_WAITING: usize = 8;
/// How long a new connection has to send its key.
const KEY_WAIT: Duration = Duration::from_secs(5);
/// How long a request may wait in the editor's queue before it is dropped.
const QUEUE_WAIT: Duration = Duration::from_secs(60);
/// The assistant's last command, for the plate in the window.
pub(super) static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);

pub fn connected() -> usize {
    CONNS.lock().map(|c| c.iter().filter(|x| x.2).count()).unwrap_or(0)
}

/// Whether connection `id` is still on the link and gave the key.
pub(super) fn alive(id: u64) -> bool {
    CONNS.lock().is_ok_and(|c| c.iter().any(|x| x.0 == id && x.2))
}

/// A key nobody can guess, or nothing: without the system's random numbers the link stays shut.
pub(super) fn new_key() -> Option<String> {
    use ring::rand::SecureRandom;
    let mut b = [0u8; 24];
    ring::rand::SystemRandom::new().fill(&mut b).ok()?;
    Some(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Writes `text` to `path` through a file only the current user can open, so the key never sits in a file
/// others may read, not even for a moment.
pub(super) fn write_private(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}-{}.tmp", std::process::id(), stamp()));
    let res = (|| {
        let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
        only_owner(&tmp)?;
        f.write_all(text.as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
        drop(f);
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Access to the file for its owner and the system only, nothing inherited from the folder.
#[cfg(windows)]
fn only_owner(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SetFileSecurityW};
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let sddl = wide(std::ffi::OsStr::new("D:P(A;;FA;;;OW)(A;;FA;;;SY)"));
    let file = wide(path.as_os_str());
    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: both strings are NUL-terminated and outlive the calls; the descriptor is freed once.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return Err(format!("access rights: {}", std::io::Error::last_os_error()));
        }
        let ok = SetFileSecurityW(file.as_ptr(), DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, sd);
        LocalFree(sd as _);
        if ok == 0 {
            return Err(format!("access rights: {}", std::io::Error::last_os_error()));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn only_owner(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())
}

/// What the pointer file says.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Pointer {
    pub v: u32,
    pub port: u16,
    pub pid: u32,
    pub key: String,
    pub version: String,
    pub build: String,
    pub dir: String,
}

pub fn pointer_file() -> PathBuf {
    crate::app::data::dir().join(POINTER)
}

pub(super) fn read_pointer() -> Option<Pointer> {
    serde_json::from_str(&std::fs::read_to_string(pointer_file()).ok()?).ok()
}

pub(super) enum OpenErr {
    /// Another window of the editor holds the link.
    Held(u32),
    Failed(String),
}

pub(super) fn open(tx: mpsc::Sender<Pending>) -> Result<Server, OpenErr> {
    if let Some(p) = read_pointer().filter(|p| p.pid != std::process::id() && crate::input::alive(p.pid)) {
        return Err(OpenErr::Held(p.pid));
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| OpenErr::Failed(e.to_string()))?;
    listener.set_nonblocking(true).map_err(|e| OpenErr::Failed(e.to_string()))?;
    let port = listener.local_addr().map_err(|e| OpenErr::Failed(e.to_string()))?.port();
    let key = new_key().ok_or_else(|| OpenErr::Failed("the system gave no random numbers for the key".into()))?;
    let stop = Arc::new(AtomicBool::new(false));
    let dir = own_dirs()[0].clone();
    let _ = std::fs::create_dir_all(&dir);
    tidy(&dir);
    if let Some(b) = bridge_beside().filter(|b| b.is_file()) {
        match place_bridge(&b, &bridge_home()) {
            Ok(true) => crate::wlog!("мост помощника обновлён: {}", bridge_home().display()),
            Ok(false) => {}
            Err(e) => crate::wlog!("мост помощника не скопирован: {e}"),
        }
    }
    let p = Pointer { v: POINTER_V, port, pid: std::process::id(), key: key.clone(), version: crate::app::VERSION.to_string(), build: crate::app::version::ID.to_string(), dir: dir.display().to_string() };
    // the bridge reads the list from here while the editor is closed, so a client starting first still knows the tools
    let _ = crate::settings::write_atomic(&dir.join("tools.json"), &tools_json().to_string());
    write_private(&pointer_file(), &serde_json::to_string_pretty(&p).unwrap_or_default()).map_err(OpenErr::Failed)?;
    GEN.fetch_add(1, Ordering::Relaxed);
    let (k, s) = (key.clone(), stop.clone());
    std::thread::Builder::new()
        .name("wfedit-assist".into())
        .spawn(move || {
            while !s.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let id = NEXT_CONN.fetch_add(1, Ordering::Relaxed);
                        {
                            let mut c = CONNS.lock().unwrap();
                            if c.iter().filter(|x| !x.2).count() >= MAX_WAITING {
                                // too many have not said the key yet: this one is not even read
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            }
                            match stream.try_clone() {
                                Ok(copy) => c.push((id, copy, false)),
                                Err(_) => continue,
                            }
                        }
                        let _ = stream.set_nonblocking(false);
                        let (tx, k, s) = (tx.clone(), k.clone(), s.clone());
                        if std::thread::Builder::new().name("wfedit-assist-client".into()).spawn(move || serve(id, stream, tx, k, s)).is_err() {
                            forget(id);
                        }
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        })
        .map_err(|e| OpenErr::Failed(e.to_string()))?;
    Ok(Server { port, key, stop })
}

/// Pictures and exports of earlier days go; the folder would only grow.
pub(super) fn tidy(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let day = Duration::from_secs(24 * 3600);
    for e in rd.flatten() {
        let p = e.path();
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > day);
        let ours = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png") || x.eq_ignore_ascii_case("vmf"));
        if old && ours {
            let _ = std::fs::remove_file(p);
        }
    }
}

impl Server {
    pub(super) fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        GEN.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut c) = CONNS.lock() {
            for (_, s, _) in c.drain(..) {
                let _ = s.shutdown(Shutdown::Both);
            }
        }
        if read_pointer().is_some_and(|p| p.pid == std::process::id() && p.port == self.port && p.key == self.key) {
            let _ = std::fs::remove_file(pointer_file());
        }
    }
}

fn forget(id: u64) {
    if let Ok(mut c) = CONNS.lock() {
        c.retain(|x| x.0 != id);
    }
}

/// Takes the connection off the list however its thread ends.
pub(super) struct Conn(u64);

impl Drop for Conn {
    fn drop(&mut self) {
        forget(self.0);
    }
}

pub(super) fn reply(out: &mut TcpStream, v: Value) -> bool {
    writeln!(out, "{v}").and_then(|_| out.flush()).is_ok()
}

pub(super) fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub(super) fn serve(id: u64, stream: TcpStream, tx: mpsc::Sender<Pending>, key: String, stop: Arc<AtomicBool>) {
    let _gone = Conn(id);
    if !stream.peer_addr().map(|a| a.ip().is_loopback()).unwrap_or(false) {
        return;
    }
    let Ok(read_half) = stream.try_clone() else { return };
    // a connection that never says the key does not hold a thread for long
    let _ = read_half.set_read_timeout(Some(KEY_WAIT));
    let mut reader = BufReader::new(read_half);
    let mut out = stream;
    let mut keyed = false;
    loop {
        let mut buf = Vec::new();
        match (&mut reader).take(MAX_LINE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if buf.last() != Some(&b'\n') && buf.len() as u64 >= MAX_LINE {
            reply(&mut out, json!({"id": null, "ok": false, "error": "line too long"}));
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        if line.trim().is_empty() {
            continue;
        }
        let mut v: Value = match serde_json::from_str(&line) {
            Ok(v @ Value::Object(_)) => v,
            Ok(_) => json!({}),
            Err(e) => {
                if !reply(&mut out, json!({"id": null, "ok": false, "error": format!("bad json: {e}")})) {
                    break;
                }
                continue;
            }
        };
        let o = v.as_object_mut().unwrap();
        let rid = o.remove("id").unwrap_or(Value::Null);
        let given = o.remove("key");
        if !keyed {
            if !given.as_ref().and_then(Value::as_str).is_some_and(|g| same_key(g, &key)) {
                crate::wlog!("помощник: подключение без верного ключа отклонено");
                reply(&mut out, json!({"id": rid, "ok": false, "error": "wrong or missing key: the first line must carry \"key\" from assist.json in the editor's data folder"}));
                return;
            }
            let full = {
                let mut c = CONNS.lock().unwrap();
                let full = c.iter().filter(|x| x.2).count() >= MAX_ASSISTANTS;
                if !full {
                    c.iter_mut().filter(|x| x.0 == id).for_each(|x| x.2 = true);
                }
                full
            };
            if full {
                reply(&mut out, json!({"id": rid, "ok": false, "error": format!("{MAX_ASSISTANTS} assistants are on the link already")}));
                return;
            }
            keyed = true;
            let _ = reader.get_ref().set_read_timeout(None);
            crate::wlog!("помощник подключился");
            crate::idle::wake();
            if !o.contains_key("cmd") {
                let hello = json!({"id": rid, "ok": true, "result": {"editor": crate::app::NAME, "version": crate::app::VERSION, "dir": own_dirs()[0].display().to_string()}});
                if !reply(&mut out, hello) {
                    break;
                }
                continue;
            }
        }
        let cmd = o.get("cmd").and_then(Value::as_str).unwrap_or("").to_string();
        let r = if cmd == "tools" {
            json!({"id": rid, "ok": true, "result": {"tools": tools_json()}})
        } else {
            match check(&mut v, &roots_now()) {
                Err(e) => {
                    crate::wlog!("помощнику отказано ({cmd}): {e}");
                    json!({"id": rid, "ok": false, "error": e})
                }
                Ok(()) => {
                    if let Ok(mut l) = LAST.lock() {
                        *l = Some((cmd.clone(), Instant::now()));
                    }
                    let origin = Origin { cmd: cmd.clone(), conn: id, epoch: GEN.load(Ordering::Relaxed), opened: OPENED.lock().ok().and_then(|o| *o), until: Instant::now() + QUEUE_WAIT };
                    crate::control::dispatch(v, rid, &tx, Some(origin))
                }
            }
        };
        if !reply(&mut out, r) {
            break;
        }
    }
    if keyed {
        // the frame after this closes its batch, if it left one open
        crate::wlog!("помощник отключился");
        crate::idle::wake();
    }
}

pub(super) const BRIDGE: &str = "wfedit-mcp.exe";

pub(super) fn bridge_beside() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(BRIDGE)))
}

/// Where the bridge stays from one editor build to the next, so the assistant's settings keep working. A folder
/// of its own, apart from the one the assistant's pictures and exports go to.
pub fn bridge_home() -> PathBuf {
    crate::app::data::dir().join("assist-bridge").join(BRIDGE)
}

/// Puts this build's bridge into `bridge_home`. A running bridge locks its file against writing but not against
/// renaming, so the old one is moved aside and goes on the next call once its client has let it go.
pub(super) fn place_bridge(from: &Path, home: &Path) -> Result<bool, String> {
    let dir = home.parent().ok_or("no folder")?;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with("wfedit-mcp.old-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let new = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    if std::fs::read(home).is_ok_and(|old| old == new) {
        return Ok(false);
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("wfedit-mcp.{}-{}.part", std::process::id(), stamp()));
    let written = std::fs::OpenOptions::new().write(true).create_new(true).open(&part).and_then(|mut f| std::io::Write::write_all(&mut f, &new));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e.to_string());
    }
    // a bridge not running is simply replaced; a running one is moved aside first and put back if the new one
    // cannot take its place, so the path in the assistant's settings always has a bridge
    let aside = match std::fs::rename(&part, home) {
        Ok(()) => return Ok(true),
        Err(_) if home.exists() => dir.join(format!("wfedit-mcp.old-{}.exe", stamp())),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e.to_string());
        }
    };
    if let Err(e) = std::fs::rename(home, &aside) {
        let _ = std::fs::remove_file(&part);
        return Err(format!("the old bridge cannot be moved aside: {e}"));
    }
    if let Err(e) = std::fs::rename(&part, home) {
        let _ = std::fs::rename(&aside, home);
        let _ = std::fs::remove_file(&part);
        return Err(e.to_string());
    }
    Ok(true)
}

/// What goes into an assistant program's settings to reach this editor: the bridge in the data folder, or the one
/// beside the editor while it has not been put there.
pub fn client_config() -> (PathBuf, String) {
    let home = bridge_home();
    let exe = if home.is_file() { home } else { bridge_beside().unwrap_or_else(|| PathBuf::from(BRIDGE)) };
    let cfg = json!({"mcpServers": {"rusty-hammer": {"command": exe.display().to_string(), "args": []}}});
    (exe, serde_json::to_string_pretty(&cfg).unwrap_or_default())
}

/// The link as the last frame left it: open, held by another window, why it did not open.
pub(super) static STATE: Mutex<(bool, Option<u32>, Option<String>)> = Mutex::new((false, None, None));

/// A line for the settings page: whether the link is open and who is on it.
pub fn state_line() -> String {
    let (on, held, error) = STATE.lock().map(|s| s.clone()).unwrap_or_default();
    if let Some(pid) = held {
        return format!("Доступ уже открыт в другом окне редактора (процесс {pid}). Помощник работает с картой того окна.");
    }
    if let Some(e) = error {
        return format!("Доступ не открылся: {e}");
    }
    match (on, connected()) {
        (false, _) => "Открываю доступ…".into(),
        (true, 0) => "Доступ открыт. Помощник ещё не подключился.".into(),
        (true, _) => "Помощник подключён.".into(),
    }
}
