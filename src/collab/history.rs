//! «Кто что сделал» on a standing server: every accepted change with its author and time, kept for good
//! (the journal beside the map is emptied at every save). Lines of JSON in `history-<n>.jsonl`; a file
//! grows to [`FILE_MAX`], then the next one starts, and only the newest [`FILES`] are kept. The newest
//! lines are held in memory as journal entries for the editors' «Журнал».

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::proto::{Item, JournalEntry, ThingRef, JOURNAL_THINGS};
use crate::doc::{NetKey, NetState};

const FILE_MAX: u64 = 64 << 20;
const FILES: u32 = 8;
/// Entries answered from memory; older ones are on disk only.
const RECENT: usize = 20_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub seq: u64,
    pub at: u64,
    pub user: String,
    pub session: String,
    pub what: String,
    pub things: Vec<ThingRef>,
    #[serde(default)]
    pub more: u32,
    #[serde(default)]
    pub reverts: Option<String>,
    pub items: Vec<Item>,
}

/// A line without its items: what loading the newest lines needs.
#[derive(Deserialize)]
struct Head {
    seq: u64,
    at: u64,
    user: String,
    what: String,
    things: Vec<ThingRef>,
    #[serde(default)]
    more: u32,
    #[serde(default)]
    reverts: Option<String>,
}

impl Line {
    pub fn entry(&self) -> JournalEntry {
        JournalEntry { seq: self.seq, at: self.at, user: self.user.clone(), what: self.what.clone(), things: self.things.clone(), more: self.more, reverts: self.reverts.clone() }
    }
}

pub struct History {
    dir: PathBuf,
    file: std::fs::File,
    n: u32,
    size: u64,
    recent: VecDeque<JournalEntry>,
    last: u64,
    dirty: bool,
}

fn file_of(dir: &Path, n: u32) -> PathBuf {
    dir.join(format!("history-{n}.jsonl"))
}

fn numbers(dir: &Path) -> Vec<u32> {
    let mut v: Vec<u32> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_str()?.strip_prefix("history-")?.strip_suffix(".jsonl")?.parse().ok()).collect())
        .unwrap_or_default();
    v.sort_unstable();
    v
}

/// Whole lines of a file and the byte length they take (a torn last line is not counted).
fn whole_lines(bytes: &[u8]) -> (Vec<&[u8]>, usize) {
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(nl) = bytes[pos..].iter().position(|&b| b == b'\n') {
        out.push(&bytes[pos..pos + nl]);
        pos += nl + 1;
    }
    (out, pos)
}

impl History {
    pub fn open(dir: &Path) -> Result<History, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let nums = numbers(dir);
        let n = nums.last().copied().unwrap_or(1);
        let mut recent: VecDeque<JournalEntry> = VecDeque::new();
        let mut last = 0;
        let mut size = 0;
        for (k, num) in nums.iter().rev().enumerate() {
            let path = file_of(dir, *num);
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let (lines, good) = whole_lines(&bytes);
            if k == 0 {
                if good < bytes.len() {
                    // a stop in the middle of a line: the line was never confirmed to anyone
                    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                        let _ = f.set_len(good as u64);
                    }
                }
                size = good as u64;
            }
            for l in lines.iter().rev() {
                let Ok(h) = serde_json::from_slice::<Head>(l) else { continue };
                last = last.max(h.seq);
                if recent.len() < RECENT {
                    recent.push_front(JournalEntry { seq: h.seq, at: h.at, user: h.user, what: h.what, things: h.things, more: h.more, reverts: h.reverts });
                }
            }
            if recent.len() >= RECENT {
                break;
            }
        }
        let file = std::fs::OpenOptions::new().create(true).append(true).open(file_of(dir, n)).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(History { dir: dir.to_path_buf(), file, n, size, recent, last, dirty: false })
    }

    pub fn last_seq(&self) -> u64 {
        self.last
    }

    pub fn push(&mut self, line: &Line) -> Result<(), String> {
        let mut b = serde_json::to_vec(line).map_err(|e| e.to_string())?;
        b.push(b'\n');
        self.file.write_all(&b).and_then(|_| self.file.flush()).map_err(|e| format!("история не записана: {e}"))?;
        self.size += b.len() as u64;
        self.dirty = true;
        self.last = self.last.max(line.seq);
        self.recent.push_back(line.entry());
        while self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        if self.size > FILE_MAX {
            let _ = self.file.sync_data();
            self.n += 1;
            self.file = std::fs::OpenOptions::new().create(true).append(true).open(file_of(&self.dir, self.n)).map_err(|e| e.to_string())?;
            self.size = 0;
            for old in numbers(&self.dir) {
                if old + FILES <= self.n {
                    let _ = std::fs::remove_file(file_of(&self.dir, old));
                }
            }
        }
        Ok(())
    }

    pub fn sync(&mut self) {
        if self.dirty {
            let _ = self.file.sync_data();
            self.dirty = false;
        }
    }

    /// Newest first: older than `before`, of `user`, touching `thing`; at most `limit`, and whether more match.
    pub fn query(&self, before: Option<u64>, user: Option<&str>, thing: Option<u64>, limit: usize) -> (Vec<JournalEntry>, bool) {
        let mut out = Vec::new();
        let user = user.map(|u| u.trim().to_lowercase());
        if user.as_ref().is_some_and(|u| u.chars().count() > super::proto::MAX_USER) {
            return (out, false);
        }
        for e in self.recent.iter().rev() {
            if before.is_some_and(|b| e.seq >= b) || user.as_ref().is_some_and(|u| e.user.to_lowercase() != *u) || thing.is_some_and(|t| !e.things.iter().any(|r| r.key.held_id() == Some(t))) {
                continue;
            }
            if out.len() == limit {
                return (out, true);
            }
            out.push(e.clone());
        }
        (out, false)
    }

    /// Every kept line with its items, newest first, until `f` says stop.
    pub fn scan_back(&self, mut f: impl FnMut(Line) -> bool) {
        for num in numbers(&self.dir).into_iter().rev() {
            let Ok(bytes) = std::fs::read(file_of(&self.dir, num)) else { continue };
            let (lines, _) = whole_lines(&bytes);
            for l in lines.into_iter().rev() {
                let Ok(line) = serde_json::from_slice::<Line>(l) else { continue };
                if !f(line) {
                    return;
                }
            }
        }
    }
}

/// How a person would call one thing of a change.
pub fn label(key: &NetKey, st: &NetState) -> String {
    let named = |kv: &[(String, String)], dflt: &str| {
        let get = |k: &str| kv.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
        let class = get("classname").unwrap_or_else(|| dflt.to_string());
        match get("targetname") {
            Some(n) => format!("{class} «{n}»"),
            None => class,
        }
    };
    match (key, st) {
        (_, NetState::Ent(Some(e))) => named(&e.kv, "вещь"),
        (_, NetState::Head(Some(h))) => named(&h.kv, "вещь из блоков"),
        (_, NetState::Solid(_, crate::doc::SolidOwner::New { kv, .. })) => format!("блок ({})", named(kv, "вещь")),
        (NetKey::Solid(_), _) => "блок".into(),
        (NetKey::Ent(_), _) => "вещь".into(),
        (NetKey::Head(_), _) => "вещь из блоков".into(),
        (NetKey::World(k), _) => format!("настройка мира «{k}»"),
        (NetKey::Aside(_), _) => "группы".into(),
        (NetKey::Cordons, _) => "области сборки".into(),
        (NetKey::Ground(_), _) => "рельеф".into(),
    }
}

/// The sentence and the things of one change, for the journal.
pub fn summarize(items: &[Item]) -> (String, Vec<ThingRef>, u32) {
    let (mut added, mut removed) = (0, 0);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut things = Vec::new();
    for it in items {
        let st = if it.after.exists() { &it.after } else { &it.before };
        let l = label(&it.key, st);
        match (it.before.exists(), it.after.exists()) {
            (false, true) => added += 1,
            (true, false) => removed += 1,
            _ => {}
        }
        // a brush entity's brushes would crowd out what the person sees as one thing
        let short = if l.starts_with("блок (") { "блок".to_string() } else { l.clone() };
        *counts.entry(short).or_default() += 1;
        if things.len() < JOURNAL_THINGS {
            things.push(ThingRef { key: it.key.clone(), label: l });
        }
    }
    let verb = if added == items.len() {
        "добавлено"
    } else if removed == items.len() {
        "удалено"
    } else {
        "изменено"
    };
    let mut parts: Vec<String> = counts.into_iter().map(|(l, n)| if n > 1 { format!("{l} ×{n}") } else { l }).collect();
    if parts.len() > 4 {
        let rest = parts.len() - 4;
        parts.truncate(4);
        parts.push(format!("и ещё {rest}"));
    }
    let more = items.len().saturating_sub(JOURNAL_THINGS) as u32;
    (format!("{}: {}", verb, parts.join(", ")), things, more)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(name: &str) -> crate::doc::Ent {
        crate::doc::Ent { kv: vec![("classname".into(), "light".into()), ("targetname".into(), name.into())], subs: String::new() }
    }

    #[test]
    fn lines_survive_a_restart_and_a_torn_tail() {
        let dir = std::env::temp_dir().join(format!("rh_hist_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut h = History::open(&dir).unwrap();
        for s in 1..=3u64 {
            let items = vec![Item { key: NetKey::Ent(s), before: NetState::Ent(None), after: NetState::Ent(Some(lamp("a"))) }];
            let (what, things, more) = summarize(&items);
            h.push(&Line { seq: s, at: 100 + s, user: if s == 2 { "Петя".into() } else { "Вася".into() }, session: "x".into(), what, things, more, reverts: None, items }).unwrap();
        }
        drop(h);
        let mut f = std::fs::OpenOptions::new().append(true).open(file_of(&dir, 1)).unwrap();
        f.write_all(b"{\"seq\":4,\"at\"").unwrap();
        drop(f);
        let h = History::open(&dir).unwrap();
        assert_eq!(h.last_seq(), 3);
        let (all, more) = h.query(None, None, None, 10);
        assert_eq!(all.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 2, 1]);
        assert!(!more);
        assert!(all[0].what.starts_with("добавлено: light «a»"), "{}", all[0].what);
        assert_eq!(h.query(None, Some("петя"), None, 10).0.len(), 1);
        assert_eq!(h.query(None, None, Some(1), 10).0[0].seq, 1);
        assert_eq!(h.query(Some(3), None, None, 1), (vec![all[1].clone()], true));
        let mut seen = Vec::new();
        h.scan_back(|l| {
            seen.push(l.seq);
            true
        });
        assert_eq!(seen, vec![3, 2, 1]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
