//! The map's shared content on the server: the files things of the map need (models, materials, textures,
//! sounds) kept by their SHA-256, and a list of which game path is which file and who added it.
//!
//! On disk, in the core's folder: `content/blobs/<2 hex>/<hash>`, `content/parts/<hash>.part` for a file still
//! coming (it goes on from there after a reconnect or a restart), `content/manifest.json`. A game path is only
//! a key of the list; nothing on disk is named after it.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::proto::{self, ContentEntry, FileOffer, Refused, Want};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Bytes of one file.
    pub file: u64,
    /// Bytes of all the map's content together.
    pub total: u64,
    /// Bytes one person may send in an hour.
    pub hour: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { file: 64 << 20, total: 2 << 30, hour: 1 << 30 }
    }
}

/// Top folder → file kinds that may be shared there. Data the game and the editor read, never a program or
/// a script.
const KINDS: [(&str, &[&str]); 4] = [("models", &["mdl", "vvd", "vtx", "phy", "ani"]), ("materials", &["vmt", "vtf"]), ("sound", &["wav", "mp3", "ogg"]), ("particles", &["pcf"])];
const MAX_PATH: usize = 180;
const MAX_DEPTH: usize = 16;
/// `Got` is sent each time this many more bytes of a file are in.
const REPORT_EVERY: u64 = 1 << 20;
/// Lines of one map's list.
pub const MAX_ENTRIES: usize = 20_000;
/// Files one connection may have coming at once.
const MAX_INCOMING: usize = 64;
/// A file left half-sent this long is dropped.
const PART_KEEP: Duration = Duration::from_secs(7 * 86400);
/// Sent bytes are counted per minute for the hourly limit.
const BUCKET: Duration = Duration::from_secs(60);

fn refused(path: &str, why: &str, text: impl Into<String>) -> Refused {
    Refused { path: path.chars().take(MAX_PATH).collect(), why: why.into(), text: text.into() }
}

/// A game path as both sides keep it, or why it cannot be one: lower case, `/` between parts, under one of the
/// shared top folders, with a shared file kind, and nothing a file system would read as anything but a plain
/// name inside that folder.
pub fn clean_path(raw: &str) -> Result<String, Refused> {
    let bad = |text: &str| Err(refused(raw, "path", format!("{}: {text}", raw.chars().take(80).collect::<String>())));
    let p = raw.to_lowercase();
    if p.is_empty() || p.len() > MAX_PATH {
        return bad("слишком длинный или пустой путь");
    }
    // ASCII only: no two spellings of one name on disk (Unicode forms, look-alike digits in device names), and
    // the game reads such paths anyway; `~` would make an 8.3 short name of another file
    if !p.bytes().all(|c| c.is_ascii_graphic() || c == b' ') || p.chars().any(|c| matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' | '~')) {
        return bad("в пути есть недопустимые знаки: можно латинские буквы, цифры, «_», «-», «.» и «/»");
    }
    let parts: Vec<&str> = p.split('/').collect();
    if parts.len() < 2 || parts.len() > MAX_DEPTH {
        return bad("путь должен начинаться с папки models, materials, sound или particles");
    }
    for s in &parts {
        if s.is_empty() || *s == "." || *s == ".." || s.ends_with('.') || s.ends_with(' ') || s.starts_with(' ') {
            return bad("путь выходит за папку или в нём пустая часть");
        }
        let stem = s.split('.').next().unwrap_or("");
        let device = matches!(stem, "con" | "prn" | "aux" | "nul") || ((stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
        if device {
            return bad("в пути имя, занятое системой");
        }
    }
    let Some((_, kinds)) = KINDS.iter().find(|(top, _)| *top == parts[0]) else {
        return bad("делиться можно только моделями, материалами, звуками и частицами");
    };
    let ext = parts[parts.len() - 1].rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    if !kinds.contains(&ext) {
        return Err(refused(raw, "kind", format!("{}: файлы «.{ext}» здесь не передаются — только {}", raw.chars().take(80).collect::<String>(), kinds.join(", "))));
    }
    Ok(p)
}

/// The file's first bytes look like its kind. Content of other people is data: an executable or a script
/// renamed to `.vtf` stops here.
pub fn looks_like(path: &str, head: &[u8]) -> bool {
    let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let int0 = || head.get(..4).map(|b| i32::from_le_bytes(b.try_into().unwrap()));
    match ext {
        "mdl" => head.starts_with(b"IDST"),
        "vvd" => head.starts_with(b"IDSV"),
        "ani" => head.starts_with(b"IDAG"),
        "vtx" => int0() == Some(7),
        "phy" => int0() == Some(16),
        "vtf" => head.starts_with(b"VTF\0"),
        "wav" => head.starts_with(b"RIFF"),
        "ogg" => head.starts_with(b"OggS"),
        "mp3" => head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xff && head[1] & 0xe0 == 0xe0),
        "pcf" => head.starts_with(b"<!-- dmx"),
        "vmt" => !head.is_empty() && !head.contains(&0) && valid_utf8_prefix(head),
        _ => false,
    }
}

/// UTF-8 up to a character cut at the end of a piece.
fn valid_utf8_prefix(b: &[u8]) -> bool {
    match std::str::from_utf8(b) {
        Ok(_) => true,
        Err(e) => e.error_len().is_none() && e.valid_up_to() + 4 > b.len(),
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, data).as_ref().try_into().unwrap()
}

#[derive(Default, Serialize, Deserialize)]
struct Manifest {
    entries: BTreeMap<String, ContentEntry>,
}

/// A file coming in from one connection.
struct Incoming {
    conn: u32,
    user: String,
    /// The path it was first offered under, for its kind.
    path: String,
    bytes: u64,
    have: u64,
    reported: u64,
    file: std::fs::File,
    sha: ring::digest::Context,
}

/// What a piece of a file did.
pub enum PartDone {
    /// Still coming; `Some` when a `Got` is due.
    More(Option<u64>),
    /// In whole and kept: the lines of the list it fills.
    Stored(Vec<ContentEntry>),
}

pub struct Store {
    dir: PathBuf,
    pub limits: Limits,
    manifest: Manifest,
    dirty: bool,
    incoming: HashMap<[u8; 32], Incoming>,
    /// Paths that wait for a file still coming: hash → (path, who, when).
    waiting: HashMap<[u8; 32], Vec<(String, String, u64)>>,
    /// Bytes each person sent lately, for the hourly limit.
    sent: HashMap<String, VecDeque<(Instant, u64)>>,
    dropped: Vec<ContentEntry>,
    /// Half-sent files on disk that nobody is sending now: hash → bytes they take.
    kept: HashMap<[u8; 32], u64>,
}

fn blob_rel(h: &[u8; 32]) -> PathBuf {
    let hex = proto::hash_hex(h);
    PathBuf::from("blobs").join(&hex[..2]).join(hex)
}

impl Store {
    pub fn open(dir: &Path, limits: Limits) -> Result<Store, String> {
        let dir = dir.join("content");
        for d in ["blobs", "parts"] {
            std::fs::create_dir_all(dir.join(d)).map_err(|e| format!("{}: {e}", dir.join(d).display()))?;
        }
        let manifest = match std::fs::read_to_string(dir.join("manifest.json")) {
            Ok(t) => serde_json::from_str(&t).map_err(|e| format!("{}: {e}", dir.join("manifest.json").display()))?,
            Err(_) => Manifest::default(),
        };
        let mut s = Store { dir, limits, manifest, dirty: false, incoming: HashMap::new(), waiting: HashMap::new(), sent: HashMap::new(), dropped: Vec::new(), kept: HashMap::new() };
        // a line whose file is gone (removed by hand) cannot be served: it goes
        let lost: Vec<String> = s.manifest.entries.iter().filter(|(_, e)| e.refused.is_none() && !proto::hash_bytes(&e.hash).is_some_and(|h| s.has_blob(&h, e.bytes))).map(|(p, _)| p.clone()).collect();
        for p in lost {
            s.manifest.entries.remove(&p);
            s.dirty = true;
        }
        s.sweep();
        Ok(s)
    }

    /// Files no line names, half-sent files left too long, anything else in the store's folders: deleted.
    /// What stays half-sent counts against the map's limit.
    fn sweep(&mut self) {
        let named: std::collections::HashSet<String> = self.manifest.entries.values().filter(|e| e.refused.is_none()).map(|e| e.hash.clone()).collect();
        for sub in std::fs::read_dir(self.dir.join("blobs")).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(sub.path()).into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if !named.contains(&name) {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
        for f in std::fs::read_dir(self.dir.join("parts")).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            let h = name.strip_suffix(".part").and_then(proto::hash_bytes);
            let meta = f.metadata().ok();
            let old = meta.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_none_or(|a| a > PART_KEEP);
            match (h, meta) {
                (Some(h), Some(m)) if m.is_file() && !old && !named.contains(&proto::hash_hex(&h)) => {
                    self.kept.insert(h, m.len());
                }
                _ => {
                    let _ = std::fs::remove_file(f.path());
                }
            }
        }
    }

    fn blob(&self, h: &[u8; 32]) -> PathBuf {
        self.dir.join(blob_rel(h))
    }

    fn part_file(&self, h: &[u8; 32]) -> PathBuf {
        self.dir.join("parts").join(format!("{}.part", proto::hash_hex(h)))
    }

    fn has_blob(&self, h: &[u8; 32], bytes: u64) -> bool {
        std::fs::metadata(self.blob(h)).is_ok_and(|m| m.is_file() && m.len() == bytes)
    }

    /// The list, with the lines of files still coming.
    pub fn list(&self) -> Vec<ContentEntry> {
        let mut out: Vec<ContentEntry> = self.manifest.entries.values().cloned().collect();
        for (h, lines) in &self.waiting {
            let bytes = self.incoming.get(h).map(|i| i.bytes).unwrap_or(0);
            let hex = proto::hash_hex(h);
            for (p, user, at) in lines {
                if self.manifest.entries.get(p).is_none_or(|e| e.refused.is_some()) {
                    out.push(coming(p, &hex, bytes, user, *at));
                }
            }
        }
        out
    }

    /// Lines of files that stopped coming (the sender left, the file was refused), to tell everyone.
    pub fn take_dropped(&mut self) -> Vec<ContentEntry> {
        std::mem::take(&mut self.dropped)
    }

    fn lose(&mut self, h: &[u8; 32], why: &str) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if let Some(lines) = self.waiting.remove(h) {
            for (path, user, _) in lines {
                if self.manifest.entries.get(&path).is_none_or(|e| e.refused.is_some()) {
                    self.dropped.push(ContentEntry { path, hash: String::new(), bytes: 0, user, at: now, refused: Some(why.into()), coming: false });
                }
            }
        }
    }

    /// Bytes of all different files on the list and of those coming.
    fn total(&self) -> u64 {
        let mut seen = std::collections::HashSet::new();
        let listed: u64 = self.manifest.entries.values().filter(|e| e.refused.is_none() && seen.insert(e.hash.clone())).map(|e| e.bytes).sum();
        let coming: u64 = self.incoming.values().map(|i| i.bytes).sum();
        let kept: u64 = self.kept.iter().filter(|(h, _)| !self.incoming.contains_key(*h)).map(|(_, n)| *n).sum();
        listed.saturating_add(coming).saturating_add(kept)
    }

    /// Bytes a person sent in the last hour and still has to send of files under way.
    fn sent_lately(&mut self, user: &str) -> u64 {
        let q = self.sent.entry(user.to_string()).or_default();
        while q.front().is_some_and(|(t, _)| t.elapsed() > Duration::from_secs(3600)) {
            q.pop_front();
        }
        let sent: u64 = q.iter().map(|(_, n)| n).sum();
        let owed: u64 = self.incoming.values().filter(|i| i.user == user).map(|i| i.bytes - i.have).sum();
        sent.saturating_add(owed)
    }

    fn count_sent(&mut self, user: &str, n: u64) {
        let q = self.sent.entry(user.to_string()).or_default();
        match q.back_mut() {
            Some((t, sum)) if t.elapsed() < BUCKET => *sum += n,
            _ => q.push_back((Instant::now(), n)),
        }
        while q.front().is_some_and(|(t, _)| t.elapsed() > Duration::from_secs(3600)) {
            q.pop_front();
        }
    }

    fn rows(&self) -> usize {
        self.manifest.entries.len() + self.waiting.values().map(|w| w.len()).sum::<usize>()
    }

    /// Puts a path among those waiting for a file coming; false when it is there already.
    fn wait_for(&mut self, h: [u8; 32], path: &str, user: &str, now: u64) -> bool {
        let w = self.waiting.entry(h).or_default();
        if w.iter().any(|(p, ..)| p == path) {
            return false;
        }
        w.push((path.into(), user.into(), now));
        true
    }

    /// Drops a person's files coming (their role went down): what was sent stays for the next time.
    pub fn stop_sending(&mut self, conn: u32) {
        self.gone(conn);
    }

    fn put(&mut self, e: ContentEntry) -> ContentEntry {
        self.manifest.entries.insert(e.path.clone(), e.clone());
        self.dirty = true;
        e
    }

    /// An editor's offer: what to send and from where, what is refused and why, and the lines added at once
    /// (a file the server already has under another path, a file the sender itself lacks).
    pub fn offer(&mut self, conn: u32, user: &str, files: Vec<FileOffer>, missing: Vec<String>, now: u64) -> (Vec<Want>, Vec<Refused>, Vec<ContentEntry>) {
        let (mut want, mut no, mut added) = (Vec::new(), Vec::new(), Vec::new());
        let mut lately = self.sent_lately(user);
        let ext = |p: &str| p.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        for f in files.into_iter().take(proto::OFFER_MAX) {
            let path = match clean_path(&f.path) {
                Ok(p) => p,
                Err(r) => {
                    no.push(r);
                    continue;
                }
            };
            let Some(h) = proto::hash_bytes(&f.hash) else {
                no.push(refused(&path, "hash", format!("{path}: неверная подпись файла")));
                continue;
            };
            if let Some(e) = self.manifest.entries.get(&path).filter(|e| e.refused.is_none()) {
                if e.hash != f.hash {
                    no.push(refused(&path, "taken", format!("{path}: на сервере уже другой файл с этим путём (добавил(а) {}); у всех будет он", e.user)));
                }
                continue;
            }
            if f.bytes == 0 {
                no.push(refused(&path, "empty", format!("{path}: пустой файл")));
                continue;
            }
            if self.manifest.entries.get(&path).is_none() && self.rows() >= MAX_ENTRIES {
                no.push(refused(&path, "full", format!("{path}: в списке содержимого карты уже {MAX_ENTRIES} файлов")));
                continue;
            }
            if f.bytes > self.limits.file {
                no.push(refused(&path, "big", format!("{path}: файл {} — больше предела сервера {} на один файл", mb(f.bytes), mb(self.limits.file))));
                self.note_refused(&path, user, now, format!("файл {} больше предела сервера {}", mb(f.bytes), mb(self.limits.file)), &mut added);
                continue;
            }
            // a file the server has, or one coming, under another name: only of the same kind, whose first bytes
            // were checked for that kind
            let same_kind = self.manifest.entries.values().find(|e| e.hash == f.hash && e.refused.is_none()).map(|e| ext(&e.path)).or_else(|| self.incoming.get(&h).map(|i| ext(&i.path)));
            if same_kind.as_ref().is_some_and(|k| *k != ext(&path)) {
                no.push(refused(&path, "kind", format!("{path}: тот же файл уже есть на сервере под другим видом")));
                continue;
            }
            if self.has_blob(&h, f.bytes) {
                added.push(self.put(ContentEntry { path, hash: f.hash, bytes: f.bytes, user: user.into(), at: now, refused: None, coming: false }));
                continue;
            }
            if let Some(i) = self.incoming.get(&h) {
                // already coming, from this editor or another: the path waits for it. Asked once per offer: the
                // same bytes under several paths (a sky's matching sides) are sent once
                if i.conn == conn && i.bytes == f.bytes && !want.iter().any(|w: &Want| w.hash == f.hash) {
                    want.push(Want { hash: f.hash.clone(), from: i.have });
                }
                if i.bytes == f.bytes && self.wait_for(h, &path, user, now) {
                    added.push(coming(&path, &f.hash, f.bytes, user, now));
                }
                continue;
            }
            if self.incoming.values().filter(|i| i.conn == conn).count() >= MAX_INCOMING {
                no.push(refused(&path, "busy", format!("{path}: сначала дойдут файлы, что уже отправляются")));
                continue;
            }
            // its own half on disk is part of the file, not more of it
            let used = self.total() - self.kept.get(&h).copied().unwrap_or(0);
            if used.saturating_add(f.bytes) > self.limits.total {
                no.push(refused(&path, "full", format!("{path}: на сервере кончилось место для содержимого карты (предел {})", mb(self.limits.total))));
                self.note_refused(&path, user, now, "на сервере кончилось место для содержимого карты".into(), &mut added);
                continue;
            }
            if lately.saturating_add(f.bytes) > self.limits.hour {
                no.push(refused(&path, "hour", format!("{path}: за последний час вы уже прислали {} — предел {} в час, остальное позже", mb(lately), mb(self.limits.hour))));
                continue;
            }
            match self.begin(conn, user, &path, h, f.bytes) {
                Ok(have) => {
                    lately = lately.saturating_add(f.bytes - have);
                    if self.wait_for(h, &path, user, now) {
                        added.push(coming(&path, &f.hash, f.bytes, user, now));
                    }
                    want.push(Want { hash: f.hash, from: have });
                }
                Err(e) => no.push(refused(&path, "disk", format!("{path}: сервер не может записать файл ({e})"))),
            }
        }
        for m in missing.into_iter().take(proto::OFFER_MAX) {
            let Ok(path) = clean_path(&m) else { continue };
            if self.rows() < MAX_ENTRIES && !self.manifest.entries.contains_key(&path) && !self.waiting.values().flatten().any(|(p, ..)| *p == path) {
                added.push(self.put(ContentEntry { path, hash: String::new(), bytes: 0, user: user.into(), at: now, refused: Some("файла нет у того, кто поставил вещь".into()), coming: false }));
            }
        }
        (want, no, added)
    }

    /// A file that will not come, as a line of the list: everyone sees why and who placed the thing.
    fn note_refused(&mut self, path: &str, user: &str, now: u64, why: String, added: &mut Vec<ContentEntry>) {
        if self.rows() < MAX_ENTRIES && !self.manifest.entries.contains_key(path) && !self.waiting.values().flatten().any(|(p, ..)| p == path) {
            added.push(self.put(ContentEntry { path: path.into(), hash: String::new(), bytes: 0, user: user.into(), at: now, refused: Some(why), coming: false }));
        }
    }

    /// Opens (or goes on with) the part file of a file coming; returns how much of it is there.
    fn begin(&mut self, conn: u32, user: &str, path: &str, h: [u8; 32], bytes: u64) -> Result<u64, String> {
        let pf = self.part_file(&h);
        let mut file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&pf).map_err(|e| e.to_string())?;
        self.kept.remove(&h);
        let mut have = file.metadata().map(|m| m.len()).unwrap_or(0);
        // a part as long as the whole, or one whose start is not of this kind (it came under another name):
        // sent again from the start, so it is checked as it comes
        let mut head = [0u8; 64];
        let n = if have > 0 { file.read(&mut head).map_err(|e| e.to_string())? } else { 0 };
        if have >= bytes || (have > 0 && !looks_like(path, &head[..n])) {
            file.set_len(0).map_err(|e| e.to_string())?;
            have = 0;
        }
        // the hash goes on from what is on disk
        let mut sha = ring::digest::Context::new(&ring::digest::SHA256);
        let mut buf = vec![0u8; 1 << 20];
        let mut left = have;
        file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        while left > 0 {
            let n = file.read(&mut buf[..left.min(1 << 20) as usize]).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
            left -= n as u64;
        }
        if left > 0 {
            file.set_len(0).map_err(|e| e.to_string())?;
            have = 0;
            sha = ring::digest::Context::new(&ring::digest::SHA256);
        }
        file.seek(SeekFrom::Start(have)).map_err(|e| e.to_string())?;
        self.incoming.insert(h, Incoming { conn, user: user.into(), path: path.into(), bytes, have, reported: have, file, sha });
        Ok(have)
    }

    /// A piece of a file from `conn`. Err: the file is dropped (its part file stays when the pieces were
    /// only out of order) and the sentence says why.
    pub fn part(&mut self, conn: u32, body: &[u8]) -> Result<([u8; 32], PartDone), ([u8; 32], String)> {
        let Some((h, offset, data)) = proto::parse_part(body) else { return Err(([0; 32], "кусок файла повреждён".into())) };
        let Some(i) = self.incoming.get_mut(&h).filter(|i| i.conn == conn) else {
            return Err((h, "этот файл сервер сейчас не ждёт".into()));
        };
        if offset != i.have || i.have + data.len() as u64 > i.bytes || data.is_empty() {
            let have = i.have;
            self.incoming.remove(&h);
            self.kept.insert(h, have);
            self.lose(&h, "файл пришёл с ошибкой — придёт, когда его отправят снова");
            return Err((h, "куски файла пришли не по порядку".into()));
        }
        if i.have == 0 && !looks_like(&i.path, &data[..data.len().min(64)]) {
            let path = i.path.clone();
            self.drop_incoming(&h, true);
            return Err((h, format!("{path}: внутри не то, что обещает имя файла — не принят")));
        }
        if let Err(e) = i.file.write_all(data) {
            // a write cut short leaves bytes past what is counted: they go, so a resume appends at the right place
            let have = i.have;
            let _ = i.file.set_len(have);
            self.incoming.remove(&h);
            self.kept.insert(h, have);
            self.lose(&h, "сервер не смог записать файл");
            return Err((h, format!("сервер не может записать файл ({e})")));
        }
        i.sha.update(data);
        i.have += data.len() as u64;
        let user = i.user.clone();
        self.count_sent(&user, data.len() as u64);
        let i = self.incoming.get_mut(&h).unwrap();
        if i.have < i.bytes {
            let due = i.have - i.reported >= REPORT_EVERY;
            if due {
                i.reported = i.have;
            }
            return Ok((h, PartDone::More(due.then_some(i.have))));
        }
        let i = self.incoming.remove(&h).unwrap();
        let got: [u8; 32] = i.sha.finish().as_ref().try_into().unwrap();
        let path = i.path.clone();
        if got != h {
            self.drop_incoming(&h, true);
            return Err((h, format!("{path}: файл пришёл не таким, каким был отправлен — не принят")));
        }
        if path.ends_with(".vmt") && std::fs::read(self.part_file(&h)).map(|b| b.contains(&0) || std::str::from_utf8(&b).is_err()).unwrap_or(true) {
            self.drop_incoming(&h, true);
            return Err((h, format!("{path}: материал — не текст, не принят")));
        }
        let done = i.file.sync_all().map_err(|e| e.to_string()).and_then(|_| {
            drop(i.file);
            let to = self.blob(&h);
            std::fs::create_dir_all(to.parent().unwrap()).map_err(|e| e.to_string())?;
            std::fs::rename(self.part_file(&h), &to).map_err(|e| e.to_string())
        });
        if let Err(e) = done {
            self.lose(&h, "сервер не смог сохранить файл");
            return Err((h, format!("сервер не может сохранить файл ({e})")));
        }
        let hex = proto::hash_hex(&h);
        let lines: Vec<ContentEntry> = self
            .waiting
            .remove(&h)
            .unwrap_or_default()
            .into_iter()
            .filter(|(p, ..)| self.manifest.entries.get(p).is_none_or(|e| e.refused.is_some()))
            .map(|(path, user, at)| ContentEntry { path, hash: hex.clone(), bytes: i.bytes, user, at, refused: None, coming: false })
            .collect();
        let lines: Vec<ContentEntry> = lines.into_iter().map(|e| self.put(e)).collect();
        // every path that waited was taken off the list meanwhile: the file is not kept
        if !self.manifest.entries.values().any(|e| e.hash == hex) {
            let _ = std::fs::remove_file(self.blob(&h));
        }
        Ok((h, PartDone::Stored(lines)))
    }

    fn drop_incoming(&mut self, h: &[u8; 32], remove_file: bool) {
        self.incoming.remove(h);
        self.lose(h, "файл не принят сервером");
        if remove_file {
            self.kept.remove(h);
            let _ = std::fs::remove_file(self.part_file(h));
        }
    }

    /// A connection went: what it was sending stays on disk for the next time it offers the file.
    pub fn gone(&mut self, conn: u32) {
        let mine: Vec<[u8; 32]> = self.incoming.iter().filter(|(_, i)| i.conn == conn).map(|(h, _)| *h).collect();
        for h in mine {
            if let Some(i) = self.incoming.remove(&h) {
                let _ = i.file.sync_data();
                self.kept.insert(h, i.have);
            }
            self.lose(&h, "тот, кто отправлял файл, отключился — файл придёт, когда он вернётся");
        }
    }

    /// Part frames of a listed file from `from`, at most `FETCH_MAX` bytes.
    pub fn fetch(&self, hash: &str, from: u64, len: u64) -> Result<Vec<Vec<u8>>, String> {
        let h = proto::hash_bytes(hash).ok_or("неверная подпись файла")?;
        let e = self.manifest.entries.values().find(|e| e.hash == hash && e.refused.is_none()).ok_or("такого файла нет в содержимом карты")?;
        if from >= e.bytes {
            return Err("за концом файла".into());
        }
        let len = len.clamp(1, proto::FETCH_MAX).min(e.bytes - from);
        let mut f = std::fs::File::open(self.blob(&h)).map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(from)).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; len as usize];
        f.read_exact(&mut buf).map_err(|e| e.to_string())?;
        Ok(buf.chunks(proto::PART_MAX).enumerate().map(|(k, c)| proto::encode_part(&h, from + (k * proto::PART_MAX) as u64, c)).collect())
    }

    /// Takes a line off the list; a file no line names any more is deleted.
    pub fn unshare(&mut self, path: &str) -> Option<ContentEntry> {
        let p = clean_path(path).ok()?;
        // a path still waiting for its file stops waiting: the file, when it comes, does not fill it
        let mut pending = None;
        for (h, lines) in self.waiting.iter_mut() {
            if let Some(k) = lines.iter().position(|(q, ..)| *q == p) {
                let (path, user, at) = lines.remove(k);
                pending = Some(coming(&path, &proto::hash_hex(h), 0, &user, at));
            }
        }
        let Some(e) = self.manifest.entries.remove(&p) else { return pending };
        self.dirty = true;
        if e.refused.is_none() && !self.manifest.entries.values().any(|o| o.hash == e.hash) {
            if let Some(h) = proto::hash_bytes(&e.hash) {
                let _ = std::fs::remove_file(self.blob(&h));
            }
        }
        Some(e)
    }

    /// Writes the list when it changed. Called on the core's tick and when it stops.
    pub fn flush(&mut self) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let t = serde_json::to_vec_pretty(&self.manifest).map_err(|e| e.to_string())?;
        super::server::write_durable(&self.dir.join("manifest.json"), &t)?;
        self.dirty = false;
        Ok(())
    }
}

fn coming(path: &str, hash: &str, bytes: u64, user: &str, at: u64) -> ContentEntry {
    ContentEntry { path: path.into(), hash: hash.into(), bytes, user: user.into(), at, refused: None, coming: true }
}

pub fn mb(b: u64) -> String {
    // a size is not split over two lines
    if b >= 1 << 20 { format!("{:.1}\u{a0}МБ", b as f64 / (1u64 << 20) as f64) } else { format!("{}\u{a0}КБ", b.div_ceil(1024)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_halves_count_against_the_map_and_names_do_not_change_kind() {
        let d = temp("left");
        let mut s = Store::open(&d, Limits { file: 1 << 20, total: 3 * proto::PART_MAX as u64, hour: 1 << 30 }).unwrap();
        let a = [b"IDST".to_vec(), vec![1u8; 2 * proto::PART_MAX]].concat();
        let (want, ..) = s.offer(1, "a", vec![offer("models/a.mdl", &a)], vec![], 0);
        assert_eq!(want.len(), 1);
        // the same path offered twice waits once
        let (_, _, added) = s.offer(1, "a", vec![offer("models/a.mdl", &a)], vec![], 0);
        assert!(added.is_empty());
        let first = proto::encode_part(&sha256(&a), 0, &a[..proto::PART_MAX]);
        assert!(s.part(1, &first[5..]).is_ok());
        s.gone(1);
        drop(s);
        // a restart: the half left still takes its room
        let mut s = Store::open(&d, Limits { file: 1 << 20, total: 3 * proto::PART_MAX as u64, hour: 1 << 30 }).unwrap();
        let b = [b"IDST".to_vec(), vec![2u8; 2 * proto::PART_MAX + 100]].concat();
        let (_, no, _) = s.offer(2, "b", vec![offer("models/b.mdl", &b)], vec![], 0);
        assert_eq!(no[0].why, "full");
        // the half goes on under its own kind
        let (want, ..) = s.offer(3, "a", vec![offer("models/a.mdl", &a)], vec![], 0);
        assert_eq!(want[0].from, proto::PART_MAX as u64);
        // the coming file under a name of another kind is refused
        let (_, no, _) = s.offer(2, "b", vec![offer("materials/a.vtf", &a)], vec![], 0);
        assert_eq!(no[0].why, "kind");
        // a half resumed under another kind starts over, so its first bytes are checked
        s.gone(3);
        let (want, ..) = s.offer(2, "b", vec![offer("materials/a.vtf", &a)], vec![], 0);
        assert_eq!(want[0].from, 0);
        // a file nobody names any more is gone after a restart
        std::fs::create_dir_all(d.join("content/blobs/ab")).unwrap();
        std::fs::write(d.join("content/blobs/ab").join("ab".repeat(32)), b"x").unwrap();
        drop(s);
        let _s = Store::open(&d, Limits::default()).unwrap();
        assert!(!d.join("content/blobs/ab").join("ab".repeat(32)).exists());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn the_same_bytes_under_several_paths_are_asked_for_once() {
        let d = temp("same");
        let mut s = Store::open(&d, Limits { file: 1 << 20, total: 1 << 24, hour: 1 << 30 }).unwrap();
        let side = [b"VTF\0".to_vec(), vec![7u8; 300]].concat();
        let sides: Vec<FileOffer> = ["ft", "bk", "lf", "rt"].iter().map(|s| offer(&format!("materials/skybox/x{s}.vtf"), &side)).collect();
        let (want, no, added) = s.offer(1, "a", sides, vec![], 0);
        assert_eq!(want.len(), 1);
        assert!(no.is_empty());
        assert_eq!(added.len(), 4);
        let part = proto::encode_part(&sha256(&side), 0, &side);
        assert!(s.part(1, &part[5..]).is_ok());
        assert_eq!(s.manifest.entries.values().filter(|e| !e.coming && e.refused.is_none()).count(), 4);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn paths_are_plain_names_inside_the_shared_folders() {
        assert_eq!(clean_path("Models/Props/Crate.MDL").unwrap(), "models/props/crate.mdl");
        assert_eq!(clean_path("models/props/crate.dx90.vtx").unwrap(), "models/props/crate.dx90.vtx");
        assert_eq!(clean_path("sound/ambient/rain-01.wav").unwrap(), "sound/ambient/rain-01.wav");
        for bad in [
            "../models/x.mdl", "models/../../x.mdl", "models/./x.mdl", "/models/x.mdl", "models//x.mdl", "c:/models/x.mdl",
            "models\\x.mdl", "models/x.mdl ", "models/x.", "models/con.mdl", "models/lpt1.vvd", "models/x\u{0}.mdl",
            "materials/x.lua", "materials/x.exe", "lua/autorun/x.lua", "scripts/x.txt", "models/x.vtf", "maps/x.bsp",
            "models", "models/", "materials/x", "",
            // one name, two spellings: composed and decomposed letters, a superscript digit, an 8.3 short name
            "sound/ambient/дождь.wav", "models/caf\u{e9}.mdl", "models/cafe\u{301}.mdl", "models/com\u{b9}.mdl", "models/longna~1.mdl",
        ] {
            assert!(clean_path(bad).is_err(), "{bad:?}");
        }
        assert!(clean_path(&format!("models/{}.mdl", "a".repeat(200))).is_err());
        assert_eq!(clean_path("materials/x.lua").unwrap_err().why, "kind");
    }

    #[test]
    fn file_heads_must_match_their_kind() {
        assert!(looks_like("models/a.mdl", b"IDST\x31\x00"));
        assert!(!looks_like("models/a.mdl", b"MZ\x90\x00"));
        assert!(looks_like("materials/a.vtf", b"VTF\0\x07"));
        assert!(!looks_like("materials/a.vtf", b"#!/bin/sh"));
        assert!(looks_like("materials/a.vmt", "\"LightmappedGeneric\" { \"$basetexture\" \"брус\" }".as_bytes()));
        assert!(!looks_like("materials/a.vmt", b"MZ\x00\x00"));
        assert!(looks_like("models/a.dx90.vtx", &7i32.to_le_bytes()));
        assert!(looks_like("sound/a.wav", b"RIFF...."));
        assert!(!looks_like("sound/a.wav", b"PK\x03\x04"));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn offer(path: &str, data: &[u8]) -> FileOffer {
        FileOffer { path: path.into(), hash: proto::hash_hex(&sha256(data)), bytes: data.len() as u64 }
    }

    fn send(s: &mut Store, conn: u32, data: &[u8], from: u64) -> Result<([u8; 32], PartDone), ([u8; 32], String)> {
        let h = sha256(data);
        let mut last = None;
        for (k, c) in data[from as usize..].chunks(proto::PART_MAX).enumerate() {
            let buf = proto::encode_part(&h, from + (k * proto::PART_MAX) as u64, c);
            last = Some(s.part(conn, &buf[5..]));
        }
        last.unwrap()
    }

    #[test]
    fn a_file_comes_checked_goes_on_after_a_break_and_is_served() {
        let d = temp("flow");
        let mut s = Store::open(&d, Limits::default()).unwrap();
        let mut mdl = b"IDST".to_vec();
        mdl.extend((0..600_000u32).map(|i| (i * 7) as u8));
        let (want, no, added) = s.offer(1, "Петя", vec![offer("models/box.mdl", &mdl)], vec!["materials/box.vmt".into()], 5);
        assert!(no.is_empty() && want.len() == 1 && want[0].from == 0);
        assert_eq!(added.len(), 2, "a line for the file coming, one for the file the sender lacks");
        assert!(added[0].coming && added[0].refused.is_none() && added[0].hash == proto::hash_hex(&sha256(&mdl)));
        assert!(added[1].refused.is_some() && added[1].user == "Петя");
        assert!(s.list().iter().any(|e| e.coming && e.path == "models/box.mdl"), "a late joiner hears it is coming");
        // half, then the connection breaks: the others hear it stopped coming
        let h = sha256(&mdl);
        let first = proto::encode_part(&h, 0, &mdl[..proto::PART_MAX]);
        assert!(matches!(s.part(1, &first[5..]), Ok((_, PartDone::More(_)))));
        s.gone(1);
        let dropped = s.take_dropped();
        assert!(dropped.len() == 1 && dropped[0].path == "models/box.mdl" && dropped[0].refused.is_some());
        assert!(!s.list().iter().any(|e| e.coming));
        drop(s);
        // a restart: the offer goes on from what is on disk
        let mut s = Store::open(&d, Limits::default()).unwrap();
        let (want, ..) = s.offer(2, "Петя", vec![offer("models/box.mdl", &mdl)], vec![], 6);
        assert_eq!(want[0].from, proto::PART_MAX as u64);
        let Ok((_, PartDone::Stored(lines))) = send(&mut s, 2, &mdl, want[0].from) else { panic!() };
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].hash, proto::hash_hex(&h));
        s.flush().unwrap();
        // served back whole, and the list survives a restart
        let s = Store::open(&d, Limits::default()).unwrap();
        assert_eq!(s.list().iter().filter(|e| e.refused.is_none()).count(), 1);
        let mut back = Vec::new();
        let mut at = 0;
        while at < mdl.len() as u64 {
            for f in s.fetch(&proto::hash_hex(&h), at, proto::FETCH_MAX).unwrap() {
                let Some((_, off, data)) = proto::parse_part(&f[5..]) else { panic!() };
                assert_eq!(off, at);
                back.extend_from_slice(data);
                at += data.len() as u64;
            }
        }
        assert_eq!(back, mdl);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn limits_kinds_and_wrong_bytes_are_refused_in_words() {
        let d = temp("limits");
        let mut s = Store::open(&d, Limits { file: 1000, total: 1500, hour: 1 << 20 }).unwrap();
        let big = vec![b'I'; 1001];
        let (_, no, _) = s.offer(1, "a", vec![offer("models/big.mdl", &big)], vec![], 0);
        assert_eq!(no[0].why, "big");
        assert!(no[0].text.contains("больше предела"));
        let (_, no, _) = s.offer(1, "a", vec![offer("lua/autorun/x.lua", b"print()")], vec![], 0);
        assert_eq!(no[0].why, "path");
        let (_, no, _) = s.offer(1, "a", vec![offer("materials/run.exe", b"MZ")], vec![], 0);
        assert_eq!(no[0].why, "kind");
        // a renamed program is stopped by its first bytes
        let exe = b"MZ\x90\x00not a texture".to_vec();
        let (want, ..) = s.offer(1, "a", vec![offer("materials/x.vtf", &exe)], vec![], 0);
        assert_eq!(want.len(), 1);
        assert!(send(&mut s, 1, &exe, 0).is_err());
        // bytes that are not the ones promised
        let promised = offer("models/a.mdl", b"IDST1234");
        let (want, ..) = s.offer(1, "a", vec![promised.clone()], vec![], 0);
        assert_eq!(want.len(), 1);
        let h = proto::hash_bytes(&promised.hash).unwrap();
        let buf = proto::encode_part(&h, 0, b"IDST9999");
        assert!(s.part(1, &buf[5..]).is_err());
        // the map's total
        let a = [b"IDST".to_vec(), vec![1u8; 796]].concat();
        let b = [b"IDST".to_vec(), vec![2u8; 796]].concat();
        let (want, ..) = s.offer(1, "a", vec![offer("models/a.mdl", &a)], vec![], 0);
        assert_eq!(want.len(), 1);
        assert!(matches!(send(&mut s, 1, &a, 0), Ok((_, PartDone::Stored(_)))));
        let (_, no, _) = s.offer(1, "a", vec![offer("models/b.mdl", &b)], vec![], 0);
        assert_eq!(no[0].why, "full");
        // the same path with other bytes keeps the first
        let (_, no, _) = s.offer(2, "b", vec![offer("models/a.mdl", &b)], vec![], 0);
        assert_eq!(no[0].why, "taken");
        // a viewer-sized request for a file nobody listed
        assert!(s.fetch(&proto::hash_hex(&sha256(&b)), 0, 10).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_hourly_limit_counts_what_a_person_sent() {
        let d = temp("hour");
        let mut s = Store::open(&d, Limits { file: 1 << 20, total: 1 << 30, hour: 1000 }).unwrap();
        let a = [b"IDST".to_vec(), vec![1u8; 896]].concat();
        let (want, ..) = s.offer(1, "a", vec![offer("models/a.mdl", &a)], vec![], 0);
        assert_eq!(want.len(), 1);
        assert!(send(&mut s, 1, &a, 0).is_ok());
        let b = [b"IDST".to_vec(), vec![2u8; 196]].concat();
        let (_, no, _) = s.offer(1, "a", vec![offer("models/b.mdl", &b)], vec![], 0);
        assert_eq!(no[0].why, "hour");
        // someone else is not held back by it
        let (want, no, _) = s.offer(2, "b", vec![offer("models/b.mdl", &b)], vec![], 0);
        assert!(no.is_empty() && want.len() == 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn unshare_removes_the_line_and_a_file_nobody_names() {
        let d = temp("unshare");
        let mut s = Store::open(&d, Limits::default()).unwrap();
        let a = [b"IDST".to_vec(), vec![1u8; 100]].concat();
        s.offer(1, "a", vec![offer("models/a.mdl", &a), offer("models/a2.mdl", &a)], vec![], 0);
        assert!(matches!(send(&mut s, 1, &a, 0), Ok((_, PartDone::Stored(l))) if l.len() == 2));
        let h = sha256(&a);
        assert!(s.unshare("models/a.mdl").is_some());
        assert!(s.blob(&h).is_file(), "still named by the other line");
        assert!(s.unshare("models/a2.mdl").is_some());
        assert!(!s.blob(&h).is_file());
        assert!(s.unshare("../x.mdl").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
