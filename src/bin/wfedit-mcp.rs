//! MCP server (stdio, JSON-RPC 2.0, one message per line) between an assistant program and the Rusty Hammer
//! window open on this computer. Each tool is one editor command; arguments pass through as they are.
//!
//! Without `--port` it finds the editor by `assist.json` in the editor's data folder (WF_DATA_DIR, else
//! %LOCALAPPDATA%/RustyHammer), written while «Разрешить помощнику работать с картой» is on, and connects
//! with the key from it. The pointer is trusted only while its pid is a running editor. The tool list comes
//! from the editor, so it never falls behind the editor's commands. The connection is kept: the editor shows
//! the person that an assistant is on, and a batch left open closes when this program ends. An editor
//! started again is found again for the next command; a command whose line broke is never sent twice.
//!
//! With `--port N` it talks to a check's `--control N` port instead, without a key.
//!
//! usage: wfedit-mcp [--port N]

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

const PROTOCOL: &str = "2025-06-18";
/// Longer text replies are shortened to fit here: a client's context is not the place for a whole map listing.
const MAX_TEXT: usize = 60_000;
/// Commands whose replies carry pictures under `images`, sent on as image content.
const PICTURE_TOOLS: &[&str] = &["render_view", "inspect_object", "look_at", "fly_to", "render_area", "top_view", "walkthrough"];
/// Base64 of the pictures of one `render_view` reply; they do not count against `MAX_TEXT`.
const MAX_IMAGES: usize = 16_000_000;
const HINT: &str = "ask for less: limit/offset, ids, a box, one op";
/// How long one command may take in the editor; renders and builds are the slow ones.
const CALL_WAIT: Duration = Duration::from_secs(120);
const KEY_WAIT: Duration = Duration::from_secs(10);
/// Socket reads wake this often to notice the deadline and a closed stdin.
const POLL: Duration = Duration::from_millis(250);
const OFF: &str = "Rusty Hammer is not running or assistant access is off: in the editor open Settings → General («Настройки» → «Общее») and turn on «Разрешить помощнику работать с картой».";

/// Set when the client closed our stdin; nobody is left to read an answer.
static STDIN_CLOSED: AtomicBool = AtomicBool::new(false);

const INSTRUCTIONS: &str = "Works with the map open in Rusty Hammer, a Source / Garry's Mod map editor, while a person watches it in the window. \
Coordinates are Source units (x y z, z up; 1 unit = 1 inch, a player stands 72 units tall); angles are [pitch, yaw, roll] in degrees. \
Start with `status`, then look around with `get_selection` / `get_region`, `render_view` (passes labels, depth) and `pick` at an object's `label_at`. \
A good order of work: look, `batch_begin`, the edits, `render_view` again to see the result, `check_collisions` and `validate_map` on the place, `batch_end`. \
Wrap any work of more than one command in `batch_begin {label}` … `batch_end`: the person then sees it as ONE undo step «Помощник: label» and can take it back with one click; \
`undo_batch` takes back your newest step yourself. Outside a batch each command is a step of its own. \
Pictures and exports go into the editor's assistant folder when `path` is left out; other places are refused. \
Saving, opening other maps and anything that would drop the person's unsaved work are left to the person: such a request asks them in the window.";

struct Conn {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
    /// pid and port of the editor at connection time, to tell a restarted editor from a lost line.
    at: (Option<u32>, u16),
}

enum Mode {
    Port(u16),
    Pointer(PathBuf),
}

struct Link {
    mode: Mode,
    conn: Option<Conn>,
    wait: Duration,
}

enum Fail {
    /// The line broke or the reply was garbage; the command may have been done.
    Lost(String),
    /// No reply by the deadline; the editor may still be working on it.
    Late,
}

#[derive(serde::Deserialize)]
struct Pointer {
    port: u16,
    pid: u32,
    key: String,
    #[serde(default)]
    dir: String,
}

fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WF_DATA_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("RustyHammer")
}

/// Whether an executable path names the editor: `rusty-hammer*`, or the image a check runs it as.
fn image_matches(path: &str, extra: Option<&str>) -> bool {
    fn stem(p: &str) -> String {
        let name = p.rsplit(['\\', '/']).next().unwrap_or(p).to_lowercase();
        name.strip_suffix(".exe").map(str::to_string).unwrap_or(name)
    }
    let s = stem(path.trim());
    if s.is_empty() {
        return false;
    }
    s.starts_with("rusty-hammer") || extra.map(|e| stem(e.trim())).is_some_and(|e| !e.is_empty() && e == s)
}

fn editor_image(path: &str) -> bool {
    image_matches(path, std::env::var("WF_ASSIST_EDITOR_IMAGE").ok().as_deref())
}

/// A pid left in a stale pointer may belong to any program by now; only a running editor is trusted.
#[cfg(windows)]
fn editor_running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject};
    const WAIT_TIMEOUT: u32 = 0x102;
    // SAFETY: a handle opened here and closed here; the buffer and its length go together
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let named = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        running && named && editor_image(&String::from_utf16_lossy(&buf[..len as usize]))
    }
}

#[cfg(not(windows))]
fn editor_running(pid: u32) -> bool {
    std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|p| editor_image(&p.to_string_lossy()))
}

fn read_pointer(dir: &std::path::Path) -> Option<Pointer> {
    serde_json::from_str(&std::fs::read_to_string(dir.join("assist.json")).ok()?).ok()
}

fn open_line(port: u16) -> std::io::Result<(BufReader<TcpStream>, TcpStream)> {
    let s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_secs(3))?;
    s.set_read_timeout(Some(POLL))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    let w = s.try_clone()?;
    Ok((BufReader::new(s), w))
}

/// One request line out, one reply line back within `wait`. Leaves the process when stdin closes meanwhile:
/// the client is gone, and dropping the line lets the editor close a batch left open.
fn exchange(c: &mut Conn, req: &Value, wait: Duration) -> Result<Value, Fail> {
    let lost = |e: &dyn std::fmt::Display| Fail::Lost(e.to_string());
    c.writer.write_all(format!("{req}\n").as_bytes()).map_err(|e| lost(&e))?;
    c.writer.flush().map_err(|e| lost(&e))?;
    let deadline = Instant::now() + wait;
    // bytes, not a String: a read that times out in the middle of a character must keep what it got
    let mut line = Vec::new();
    loop {
        match c.reader.read_until(b'\n', &mut line) {
            Ok(0) => return Err(lost(&"the editor closed the connection")),
            Ok(_) if line.ends_with(b"\n") => break,
            Ok(_) => continue,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if STDIN_CLOSED.load(Ordering::SeqCst) {
                    std::process::exit(0);
                }
                if Instant::now() >= deadline {
                    return Err(Fail::Late);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(lost(&e)),
        }
    }
    serde_json::from_slice(&line).map_err(|e| lost(&format!("bad reply: {e}")))
}

impl Link {
    fn new(mode: Mode) -> Link {
        Link { mode, conn: None, wait: CALL_WAIT }
    }

    fn where_now(&self) -> Option<(Option<u32>, u16)> {
        match &self.mode {
            Mode::Port(p) => Some((None, *p)),
            Mode::Pointer(dir) => read_pointer(dir).filter(|p| editor_running(p.pid)).map(|p| (Some(p.pid), p.port)),
        }
    }

    fn connect(&mut self) -> Result<(), String> {
        match &self.mode {
            Mode::Port(port) => {
                let (reader, writer) = open_line(*port).map_err(|e| format!("the editor is not listening on 127.0.0.1:{port} ({e}); start it with --control {port}"))?;
                self.conn = Some(Conn { reader, writer, at: (None, *port) });
            }
            Mode::Pointer(dir) => {
                let p = read_pointer(dir).filter(|p| editor_running(p.pid)).ok_or(OFF)?;
                let (reader, writer) = open_line(p.port).map_err(|_| OFF.to_string())?;
                let mut c = Conn { reader, writer, at: (Some(p.pid), p.port) };
                let r = match exchange(&mut c, &json!({"key": p.key}), KEY_WAIT) {
                    Ok(r) => r,
                    Err(Fail::Lost(e)) => return Err(format!("{OFF} ({e})")),
                    Err(Fail::Late) => return Err(format!("{OFF} (the editor did not answer)")),
                };
                if r["ok"].as_bool() != Some(true) {
                    return Err(r["error"].as_str().unwrap_or("the editor refused the connection").to_string());
                }
                self.conn = Some(c);
            }
        }
        Ok(())
    }

    /// One command, sent once. An editor started again since the last command is connected to before the
    /// command goes out; once it has gone out, a broken line or a late reply is reported, never retried, as
    /// the command may already be done.
    fn send(&mut self, req: &Value) -> Result<Value, String> {
        if let Some(c) = &self.conn {
            if self.where_now() != Some(c.at) {
                self.conn = None;
            }
        }
        if self.conn.is_none() {
            self.connect()?;
        }
        let c = self.conn.as_mut().expect("connected above");
        match exchange(c, req, self.wait) {
            Ok(r) => {
                if r["ok"].as_bool() == Some(true) {
                    Ok(r["result"].clone())
                } else {
                    Err(r["error"].as_str().unwrap_or("error").to_string())
                }
            }
            Err(f) => {
                // a reply still on its way would answer the next command
                self.conn = None;
                Err(match f {
                    Fail::Late => format!("the editor did not answer in time ({} s); it may still finish — check with status before repeating it", self.wait.as_secs()),
                    Fail::Lost(e) => format!("connection lost, may or may not have been done ({e}) — check with status or a listing before repeating it"),
                })
            }
        }
    }

    /// The editor's list of tools; else the one it left on disk; else only `status`, until it is reachable.
    fn tools(&mut self) -> (Vec<Value>, bool) {
        if let Ok(v) = self.send(&json!({"cmd": "tools"})) {
            if let Some(t) = v["tools"].as_array() {
                return (t.clone(), true);
            }
        }
        if let Mode::Pointer(dir) = &self.mode {
            let cached = read_pointer(dir).map(|p| PathBuf::from(p.dir)).filter(|d| !d.as_os_str().is_empty()).unwrap_or_else(|| dir.join("assist")).join("tools.json");
            if let Some(t) = std::fs::read_to_string(cached).ok().and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok()) {
                return (t, false);
            }
        }
        let status = json!({"name": "status", "description": format!("Editor state: map, selection, camera, unsaved changes, undo depth. {OFF}"), "inputSchema": {"type": "object", "properties": {}, "required": []}});
        (vec![status], false)
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// One cut array: where it sits (a top-level field, or a field of a top-level object), its length before
/// cutting and how many elements went.
struct Cut {
    path: Vec<String>,
    len: usize,
    gone: usize,
}

fn array_at<'a>(v: &'a mut Value, path: &[String]) -> Option<&'a mut Vec<Value>> {
    path.iter().try_fold(v, |v, k| v.get_mut(k))?.as_array_mut()
}

/// The largest non-empty array among the top-level fields and the fields of top-level objects.
fn largest_array(v: &Value) -> Option<Vec<String>> {
    let mut best: Option<(usize, Vec<String>)> = None;
    let mut see = |path: Vec<String>, x: &Value| {
        if x.as_array().is_some_and(|a| !a.is_empty()) {
            let size = serde_json::to_string(x).map_or(0, |s| s.len());
            if best.as_ref().is_none_or(|b| size > b.0) {
                best = Some((size, path));
            }
        }
    };
    for (k, x) in v.as_object()?.iter() {
        see(vec![k.clone()], x);
        if let Some(o) = x.as_object() {
            for (k2, y) in o {
                see(vec![k.clone(), k2.clone()], y);
            }
        }
    }
    best.map(|b| b.1)
}

/// The paged array of an object that pages: the one `returned` counts (`items` first), else its only array.
fn paged_field(o: &Map<String, Value>, cuts: &[Cut], prefix: &[String]) -> Option<String> {
    let len_now = |k: &str| {
        let full_len = cuts.iter().find(|c| c.path.len() == prefix.len() + 1 && c.path.starts_with(prefix) && c.path.last().map(String::as_str) == Some(k)).map(|c| c.len);
        full_len.or_else(|| o.get(k).and_then(Value::as_array).map(Vec::len))
    };
    let arrays: Vec<&String> = o.iter().filter(|(_, x)| x.is_array()).map(|(k, _)| k).collect();
    if let Some(n) = o.get("returned").and_then(Value::as_u64) {
        let hits: Vec<&String> = arrays.iter().copied().filter(|k| len_now(k) == Some(n as usize)).collect();
        return hits.iter().find(|k| k.as_str() == "items").or(hits.first()).map(|k| k.to_string());
    }
    (arrays.len() == 1).then(|| arrays[0].clone())
}

/// `v` with the notes on what was cut; a container that pages gets a `next_offset` past what it kept.
fn noted(v: &Value, cuts: &[Cut], req_offset: u64) -> Value {
    let mut out = v.clone();
    if cuts.is_empty() {
        return out;
    }
    let omitted: Map<String, Value> = cuts.iter().map(|c| (c.path.join("."), json!(c.gone))).collect();
    let mut prefixes: Vec<Vec<String>> = cuts.iter().map(|c| c.path[..c.path.len() - 1].to_vec()).collect();
    prefixes.dedup();
    for prefix in prefixes {
        let Some(o) = prefix.iter().try_fold(&mut out, |v, k| v.get_mut(k)).and_then(Value::as_object_mut) else { continue };
        if !o.contains_key("offset") && !o.contains_key("next_offset") {
            continue;
        }
        let Some(field) = paged_field(o, cuts, &prefix) else { continue };
        if !cuts.iter().any(|c| c.path[..c.path.len() - 1] == prefix[..] && c.path.last() == Some(&field)) {
            continue;
        }
        let kept = o.get(&field).and_then(Value::as_array).map_or(0, Vec::len) as u64;
        let base = o.get("offset").and_then(Value::as_u64).unwrap_or(req_offset);
        o.insert("next_offset".into(), json!(base + kept));
        if o.get("returned").is_some_and(Value::is_u64) {
            o.insert("returned".into(), json!(kept));
        }
        if o.contains_key("cut_by_size") {
            o.insert("cut_by_size".into(), json!(true));
        }
    }
    let top = out.as_object_mut().expect("wrapped into an object");
    top.insert("truncated".into(), json!(true));
    top.insert("omitted".into(), Value::Object(omitted));
    top.insert("hint".into(), json!(HINT));
    out
}

/// The reply as pretty JSON of at most `max` bytes, always whole JSON: the largest arrays lose elements from
/// the end until it fits, with a note of what went. `req_offset` is the `offset` the command was given.
fn fit(v: Value, max: usize, req_offset: u64) -> String {
    let s = pretty(&v);
    if s.len() <= max {
        return s;
    }
    let full = s.len();
    let mut v = if v.is_object() { v } else { json!({"result": v}) };
    let mut cuts: Vec<Cut> = Vec::new();
    loop {
        let s = pretty(&noted(&v, &cuts, req_offset));
        if s.len() <= max {
            return s;
        }
        let Some(path) = largest_array(&v) else { break };
        let now = array_at(&mut v, &path).expect("found above").len();
        let (len, before) = cuts.iter().find(|c| c.path == path).map_or((now, 0), |c| (c.len, c.gone));
        // the most elements that still fit, measured on the whole reply: indentation makes per-element guesses wrong
        let size_with = |keep: usize| {
            let mut w = v.clone();
            array_at(&mut w, &path).expect("found above").truncate(keep);
            let mut cs: Vec<Cut> = cuts.iter().filter(|c| c.path != path).map(|c| Cut { path: c.path.clone(), len: c.len, gone: c.gone }).collect();
            cs.push(Cut { path: path.clone(), len, gone: before + now - keep });
            pretty(&noted(&w, &cs, req_offset)).len()
        };
        let (mut lo, mut hi) = (0, now - 1);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if size_with(mid) <= max { lo = mid } else { hi = mid - 1 }
        }
        array_at(&mut v, &path).expect("found above").truncate(lo);
        match cuts.iter_mut().find(|c| c.path == path) {
            Some(c) => c.gone = before + now - lo,
            None => cuts.push(Cut { path, len, gone: now - lo }),
        }
    }
    let fields: Vec<&String> = v.as_object().map(|o| o.keys().take(40).collect()).unwrap_or_default();
    pretty(&json!({"truncated": true, "bytes": full, "fields": fields, "hint": HINT}))
}

/// The pictures of a `render_view` reply taken out of its JSON, as image content each with a caption naming the
/// pass. Base64 past `budget` bytes in all is left out with a word on asking for smaller pictures.
fn view_images(tool: &str, v: &mut Value, budget: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut used = 0;
    let mut dropped = Vec::new();
    let Some(images) = v.get_mut("images").and_then(Value::as_object_mut) else { return out };
    for (pass, img) in images.iter_mut() {
        let Some(data) = img.as_object_mut().and_then(|o| o.remove("png_base64")) else { continue };
        let Some(data) = data.as_str().map(str::to_string) else { continue };
        if used + data.len() > budget {
            dropped.push(pass.clone());
            continue;
        }
        used += data.len();
        img["sent_as_image"] = json!(true);
        let caption = if tool == "render_view" { format!("render_view pass `{pass}`:") } else { format!("{tool} picture `{pass}`:") };
        out.push(json!({"type": "text", "text": caption}));
        out.push(json!({"type": "image", "data": data, "mimeType": "image/png"}));
    }
    if !dropped.is_empty() {
        v["images_left_out"] = json!(dropped);
        v["images_note"] = json!(format!("the pictures together pass {} MB: ask for fewer passes or a smaller width/height (or units_per_px)", budget / 1_000_000));
    }
    out
}

/// `name` and `arguments` of a `tools/call`; anything malformed is the client's error, not an empty call.
fn call_params(params: &Value) -> Result<(String, Map<String, Value>), String> {
    let Some(p) = params.as_object() else { return Err("tools/call needs params as a JSON object".into()) };
    let name = match p.get("name") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => return Err("tools/call needs `name`, a non-empty string".into()),
    };
    let args = match p.get("arguments") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => return Err("`arguments` of tools/call must be a JSON object".into()),
    };
    Ok((name, args))
}

fn call_tool(link: &mut Link, name: &str, mut args: Map<String, Value>) -> Value {
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0);
    if PICTURE_TOOLS.contains(&name) {
        args.insert("cmd".into(), json!(name));
        return match link.send(&Value::Object(args)) {
            Ok(mut v) => {
                let images = view_images(name, &mut v, MAX_IMAGES);
                let mut content = vec![json!({"type": "text", "text": fit(v, MAX_TEXT, offset)})];
                content.extend(images);
                json!({"content": content, "isError": false})
            }
            Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
        };
    }
    // a picture comes back as an image unless asked not to
    let inline = args.remove("inline").and_then(|v| v.as_bool()).unwrap_or(matches!(name, "shot" | "window_shot"));
    args.insert("cmd".into(), json!(name));
    match link.send(&Value::Object(args)) {
        Ok(v) => {
            let png = v["path"].as_str().filter(|p| inline && p.to_ascii_lowercase().ends_with(".png")).map(str::to_string);
            let mut content = vec![json!({"type": "text", "text": fit(v, MAX_TEXT, offset)})];
            if let Some(p) = png {
                match std::fs::read(&p) {
                    Ok(bytes) => content.push(json!({"type": "image", "data": base64(&bytes), "mimeType": "image/png"})),
                    Err(e) => content.push(json!({"type": "text", "text": format!("could not read {p}: {e}")})),
                }
            }
            json!({"content": content, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

fn say(out: &mut std::io::Stdout, v: Value) {
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = match args.iter().position(|a| a == "--port") {
        Some(i) => Mode::Port(args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or_else(|| {
            eprintln!("usage: wfedit-mcp [--port N]");
            std::process::exit(2)
        })),
        None => Mode::Pointer(data_dir()),
    };
    // stdin is read on its own thread, so a closed stdin is noticed while a command waits on the editor
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
        STDIN_CLOSED.store(true, Ordering::SeqCst);
    });
    let mut link = Link::new(mode);
    // connected early, so the person sees the assistant come in; nothing is lost when the editor is not up yet
    let _ = link.connect();
    let mut listed_full = true;
    let mut out = std::io::stdout();
    for line in rx {
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                say(&mut out, json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}}));
                continue;
            }
        };
        // notifications carry no id and get no answer
        let Some(id) = msg.get("id").cloned() else { continue };
        let method = msg["method"].as_str().unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let v = params["protocolVersion"].as_str().unwrap_or(PROTOCOL).to_string();
                Ok(json!({
                    "protocolVersion": v,
                    "capabilities": {"tools": {"listChanged": true}},
                    "serverInfo": {"name": "rusty-hammer", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS,
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => {
                let (tools, full) = link.tools();
                listed_full = full;
                Ok(json!({"tools": tools}))
            }
            "tools/call" => match call_params(&params) {
                Err(m) => Err((-32602, m)),
                Ok((name, args)) => {
                    let r = call_tool(&mut link, &name, args);
                    // the list given while the editor was away was a stand-in: the client asks again
                    if !listed_full && link.conn.is_some() {
                        listed_full = true;
                        say(&mut out, json!({"jsonrpc": "2.0", "id": id.clone(), "result": r}));
                        say(&mut out, json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
                        continue;
                    }
                    Ok(r)
                }
            },
            m => Err((-32601, format!("method not found: {m}"))),
        };
        let r = match result {
            Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
            Err((code, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}}),
        };
        say(&mut out, r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn view_pictures_go_out_as_images_within_the_budget() {
        let mut v = json!({"objects": [], "images": {"color": {"png_base64": "AAAA", "decode": "x"}, "depth": {"png_base64": "BBBBBBBB"}, "labels": {"png_base64": "CCCC"}}});
        let c = view_images("render_view", &mut v, 10);
        let imgs: Vec<&str> = c.iter().filter(|x| x["type"] == "image").map(|x| x["data"].as_str().unwrap()).collect();
        assert_eq!(imgs, vec!["AAAA", "CCCC"], "depth would pass the budget");
        assert!(!v.to_string().contains("png_base64"), "no base64 left in the text");
        assert_eq!(v["images_left_out"], json!(["depth"]));
        assert_eq!(v["images"]["color"]["decode"], "x");
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn no_editor_gives_the_plain_answer() {
        let dir = std::env::temp_dir().join(format!("wfedit-mcp-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut link = Link::new(Mode::Pointer(dir.clone()));
        let r = call_tool(&mut link, "status", Map::new());
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains("not running or assistant access is off"));
        let (tools, full) = link.tools();
        assert!(!full && tools.len() == 1 && tools[0]["name"] == "status");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_pointer_to_another_program_is_not_trusted() {
        let dir = std::env::temp_dir().join(format!("wfedit-mcp-test-ptr-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // this test binary is running, but it is not the editor
        std::fs::write(dir.join("assist.json"), json!({"v": 1, "port": 1, "pid": std::process::id(), "key": "k"}).to_string()).unwrap();
        let link = Link::new(Mode::Pointer(dir.clone()));
        assert_eq!(link.where_now(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn editor_images_are_told_by_name() {
        assert!(image_matches(r"C:\Program Files\Rusty Hammer\rusty-hammer.exe", None));
        assert!(image_matches(r"C:\x\RUSTY-HAMMER-dev.EXE", None));
        assert!(image_matches("/opt/rh/rusty-hammer", None));
        assert!(!image_matches(r"C:\Windows\notepad.exe", None));
        assert!(!image_matches(r"C:\x\hammer.exe", None));
        assert!(!image_matches("", Some("")));
        assert!(image_matches(r"C:\sb\rhfix.exe", Some("rhfix.exe")));
        assert!(image_matches(r"C:\sb\WfCollab.exe", Some("wfcollab")));
        assert!(!image_matches(r"C:\sb\rhfix2.exe", Some("rhfix.exe")));
    }

    #[test]
    fn malformed_calls_are_refused() {
        assert!(call_params(&json!({"name": "status"})).is_ok_and(|(n, a)| n == "status" && a.is_empty()));
        assert!(call_params(&json!({"name": "status", "arguments": null})).is_ok());
        assert!(call_params(&json!({"name": "move", "arguments": {"ids": [1]}})).is_ok_and(|(_, a)| a["ids"] == json!([1])));
        assert!(call_params(&json!({"name": "move", "arguments": [1, 2]})).is_err());
        assert!(call_params(&json!({"name": "move", "arguments": "ids=1"})).is_err());
        assert!(call_params(&json!({"arguments": {}})).is_err());
        assert!(call_params(&json!({"name": 5})).is_err());
        assert!(call_params(&json!({"name": ""})).is_err());
        assert!(call_params(&json!("status")).is_err());
    }

    #[test]
    fn short_replies_stay_as_they_are() {
        let v = json!({"a": [1, 2, 3]});
        assert_eq!(fit(v.clone(), 1000, 0), pretty(&v));
    }

    #[test]
    fn long_replies_lose_whole_elements_and_stay_json() {
        let items: Vec<Value> = (0..2000).map(|i| json!({"id": i, "name": format!("объект №{i}")})).collect();
        let small: Vec<Value> = (0..5).map(|i| json!(i)).collect();
        let v = json!({"total": 2000, "offset": 100, "returned": 2000, "next_offset": null, "cut_by_size": false, "materials": small, "items": items});
        let s = fit(v, 20_000, 100);
        assert!(s.len() <= 20_000);
        let r: Value = serde_json::from_str(&s).expect("whole JSON");
        let kept = r["items"].as_array().unwrap().len();
        assert!(kept > 0 && kept < 2000);
        assert_eq!(r["truncated"], true);
        assert_eq!(r["omitted"]["items"], json!(2000 - kept));
        assert!(r["omitted"].get("materials").is_none(), "the smaller array is left whole");
        assert_eq!(r["materials"].as_array().unwrap().len(), 5);
        assert_eq!(r["next_offset"], json!(100 + kept as u64));
        assert_eq!(r["returned"], json!(kept));
        assert_eq!(r["cut_by_size"], true);
        assert_eq!(r["items"][kept - 1]["id"], json!(kept - 1), "elements go from the end");
        assert!(r["hint"].as_str().unwrap().contains("limit/offset"));
    }

    #[test]
    fn nested_pages_get_their_own_next_offset() {
        let top: Vec<Value> = (0..3000).map(|i| json!({"cell": [i, i], "load": i * 7})).collect();
        let v = json!({"findings": [], "density": {"cell": 1024, "cells": 9000, "next_offset": 3040, "top": top}});
        let r: Value = serde_json::from_str(&fit(v, 15_000, 40)).unwrap();
        let kept = r["density"]["top"].as_array().unwrap().len();
        assert!(kept > 0 && kept < 3000);
        assert_eq!(r["omitted"]["density.top"], json!(3000 - kept));
        assert_eq!(r["density"]["next_offset"], json!(40 + kept as u64));
    }

    #[test]
    fn replies_without_arrays_fall_back_to_a_small_note() {
        let v = json!({"text": "x".repeat(100_000)});
        let r: Value = serde_json::from_str(&fit(v, 2_000, 0)).unwrap();
        assert_eq!(r["truncated"], true);
        assert_eq!(r["fields"], json!(["text"]));
        let arr = json!((0..5000).collect::<Vec<u32>>());
        let r: Value = serde_json::from_str(&fit(arr, 2_000, 0)).unwrap();
        assert_eq!(r["truncated"], true);
        assert!(r["result"].as_array().unwrap().len() < 5000);
    }

    /// An editor stand-in on a free port: answers each line with `reply` (or drops the line), counting lines.
    fn stand_in(reply: Option<&'static str>, keep_quiet: bool) -> (u16, std::sync::mpsc::Receiver<String>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let Ok(s) = s else { break };
                let mut w = s.try_clone().unwrap();
                let mut line = String::new();
                if BufReader::new(s).read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                let _ = tx.send(line);
                if keep_quiet {
                    std::thread::sleep(Duration::from_secs(3));
                } else if let Some(r) = reply {
                    let _ = w.write_all(format!("{r}\n").as_bytes());
                }
            }
        });
        (port, rx)
    }

    #[test]
    fn a_broken_line_is_reported_not_resent() {
        let (port, rx) = stand_in(None, false);
        let mut link = Link::new(Mode::Port(port));
        let e = link.send(&json!({"cmd": "delete", "ids": [1]})).unwrap_err();
        assert!(e.contains("may or may not have been done"), "{e}");
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_ok());
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err(), "sent once only");
        assert!(link.conn.is_none());
    }

    #[test]
    fn a_late_editor_is_reported_in_time() {
        let (port, _rx) = stand_in(None, true);
        let mut link = Link::new(Mode::Port(port));
        link.wait = Duration::from_millis(600);
        let t = Instant::now();
        let e = link.send(&json!({"cmd": "build"})).unwrap_err();
        assert!(e.contains("did not answer in time"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn an_answer_comes_back() {
        let (port, _rx) = stand_in(Some(r#"{"id":1,"ok":true,"result":{"map":"x"}}"#), false);
        let mut link = Link::new(Mode::Port(port));
        assert_eq!(link.send(&json!({"cmd": "status"})).unwrap(), json!({"map": "x"}));
    }
}
