//! Each thing's own history: what was done to a block, a prop, a light or a built part, newest last, kept
//! in the editor's per-map `.rhhist` file for as long as the thing is on the map.
//!
//! Local entries are read off the undo steps once a frame. Shared edits arrive with their own before and
//! after states. An entry keeps how to get from the state after it back to the state before (a
//! move as three numbers, a material as two names, otherwise only the changed lines) and a hash of the state
//! after. Walking back from what the map holds now therefore rebuilds any older state exactly, and a hash
//! that no longer matches (the map edited elsewhere, a file older than the map) stops the walk instead of
//! putting a wrong state back.
//!
//! The file is a log of small gzip members appended by a background thread, rewritten compact on open.
//! A missing, foreign or broken file never stops a map from opening: it is dropped with one line.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Doc, Head, NetKey, NetState, SolidOwner};
use crate::editor::{Editor, Group, History};

const VERSION: u64 = 2;
/// Entries kept per thing; past this the oldest go, the first one staying as a line without a way back.
pub const PER_THING: usize = 40;
/// Entries kept over the whole map; past this the oldest of all go.
pub const TOTAL: usize = 30_000;
/// Pending lines go to the file this often: a kill loses at most this much of the history.
const FLUSH_EVERY: Duration = Duration::from_millis(1500);
/// The log is rewritten compact once it has grown past this much since the last rewrite.
const COMPACT_AFTER: usize = 192 << 10;

// ------------------------------------------------------------------------------------------ model

/// Which thing: an entity (prop, light, built part, any brush entity) or a brush of its own.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub enum Key {
    E(u64),
    S(u64),
}

impl Key {
    pub fn text(&self) -> String {
        match self {
            Key::E(i) => format!("e{i}"),
            Key::S(i) => format!("s{i}"),
        }
    }

    pub fn parse(s: &str) -> Option<Key> {
        let (k, n) = s.split_at_checked(1)?;
        let n: u64 = n.parse().ok()?;
        match k {
            "e" => Some(Key::E(n)),
            "s" => Some(Key::S(n)),
            _ => None,
        }
    }
}

impl Serialize for Key {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Key::parse(&s).ok_or_else(|| serde::de::Error::custom("key"))
    }
}

/// How to get the state before an entry from the state after it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Back {
    /// Nothing before: made here, or the history starts here.
    #[serde(rename = "z")]
    None,
    /// Moved by this much: the state before is the state after moved back.
    #[serde(rename = "m", with = "whole3")]
    Move([f64; 3]),
    /// Every side painted `.0` became `.1`.
    #[serde(rename = "x")]
    Mat(String, String),
    /// The same number of lines: these lines as they were.
    #[serde(rename = "l")]
    Lines(Vec<(u32, String)>),
    /// Lines kept at the start and at the end, and what stood between them.
    #[serde(rename = "r")]
    Span(u32, u32, Vec<String>),
}

/// Three numbers written without a fraction when they have none: `[32,-16,8]`.
mod whole3 {
    use serde::{Deserialize, Deserializer, Serializer, ser::SerializeTuple};

    pub fn serialize<S: Serializer>(v: &[f64; 3], s: S) -> Result<S::Ok, S::Error> {
        let mut t = s.serialize_tuple(3)?;
        for c in v {
            if c.fract() == 0.0 && c.abs() < 1e15 {
                t.serialize_element(&(*c as i64))?;
            } else {
                t.serialize_element(c)?;
            }
        }
        t.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; 3], D::Error> {
        <[f64; 3]>::deserialize(d)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    #[serde(rename = "c")]
    Change,
    #[serde(rename = "n")]
    Made,
    #[serde(rename = "g")]
    Gone,
    /// Cut: the other pieces.
    #[serde(rename = "s")]
    Split(Vec<Key>),
    /// Made of these, which went.
    #[serde(rename = "j")]
    Joined(Vec<Key>),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Unix seconds.
    pub t: u64,
    #[serde(rename = "u", default, skip_serializing_if = "Option::is_none")]
    pub u: Option<String>,
    /// The undo step's own name.
    pub w: String,
    #[serde(default, skip_serializing_if = "is_change")]
    pub k: Kind,
    pub b: Back,
    /// Hash of the state after.
    pub h: u64,
    /// What it was copied from, in words: set on a thing made as a copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f: Option<String>,
    /// Local undo step, or 0 for remote and reloaded entries.
    #[serde(skip)]
    pub step: u64,
}

fn is_change(k: &Kind) -> bool {
    *k == Kind::Change
}

// ------------------------------------------------------------------------------------------ state text

/// A thing's state as one text: a brush's own text; an entity's keyvalues, a line `\u{1}`, its outputs.
pub fn head_text(h: &Head) -> String {
    kv_text(&h.kv, &h.conn)
}

fn kv_text(kv: &[(String, String)], conn: &str) -> String {
    let mut s = String::with_capacity(kv.len() * 24 + conn.len() + 4);
    for (k, v) in kv {
        s.push_str(k);
        s.push('\t');
        s.push_str(v);
        s.push('\n');
    }
    s.push_str("\u{1}\n");
    s.push_str(conn);
    s
}

pub fn head_of(text: &str) -> Option<Head> {
    let (kv, conn) = text.split_once("\u{1}\n")?;
    let kv = kv.lines().filter_map(|l| l.split_once('\t').map(|(k, v)| (k.to_string(), v.to_string()))).collect();
    Some(Head { kv, conn: conn.to_string() })
}

/// Indentation and line ends do not count: a brush written into the file reads back the same thing.
pub fn hash(text: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for l in text.lines() {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        for b in t.bytes().chain(std::iter::once(b'\n')) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

pub fn state(doc: &Doc, key: Key) -> Option<String> {
    match key {
        Key::S(id) => doc.solid(id).map(str::to_string),
        Key::E(id) => doc.head(id).map(|h| head_text(&h)),
    }
}

// ------------------------------------------------------------------------------------------ copies

static COPIES: Mutex<Vec<(Key, String)>> = Mutex::new(Vec::new());
static AUTHOR: Mutex<Option<String>> = Mutex::new(None);

/// The name assigned by the shared map, or none while editing alone.
#[allow(dead_code)]
pub fn set_author(name: Option<String>) {
    *AUTHOR.lock().unwrap_or_else(|e| e.into_inner()) = name.as_deref().and_then(author_name);
}

fn author_name(name: &str) -> Option<String> {
    let mut name: String = name.trim().chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(32).collect();
    name.truncate(name.trim_end().len());
    (!name.is_empty()).then_some(name)
}

/// Things just made as copies, each with what it was copied from in words; the step that made them takes
/// it into their first entry. Called by the tools that copy, right before their step.
pub fn copied(pairs: impl IntoIterator<Item = (Key, String)>) {
    COPIES.lock().unwrap_or_else(|e| e.into_inner()).extend(pairs);
}

/// A thing as the history names its original: «дуб_01», «Ворота», блока 512.
pub fn thing_name(doc: &Doc, key: Key) -> String {
    match key {
        Key::S(id) => format!("блока {id}"),
        Key::E(id) => {
            let Some(h) = doc.head(id) else { return format!("вещи {id}") };
            let get = |k: &str| h.kv.iter().find(|(a, v)| a == k && !v.trim().is_empty()).map(|x| x.1.clone());
            let name = get("rh_name").or_else(|| get("targetname")).or_else(|| get("model").map(|m| m.rsplit(['/', '\\']).next().unwrap_or(&m).trim_end_matches(".mdl").to_string())).or_else(|| get("classname"));
            match name {
                Some(n) => format!("«{n}»"),
                None => format!("вещи {id}"),
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ deltas

fn lines(t: &str) -> Vec<&str> {
    t.split_inclusive('\n').collect()
}

fn origin(text: &str) -> Option<[f64; 3]> {
    text.lines().find_map(|l| l.strip_prefix("origin\t")).and_then(|v| {
        let n: Vec<f64> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (n.len() == 3).then(|| [n[0], n[1], n[2]])
    })
}

fn first_plane(text: &str) -> Option<[f64; 3]> {
    text.lines().find_map(|l| match crate::brushedit::kv_parts(l) {
        Some((_, "plane", v, _)) => crate::brushedit::plane_points(v).first().copied(),
        _ => None,
    })
}

/// The state before from the state after and the entry's way back.
pub fn undo_text(after: &str, b: &Back) -> Option<String> {
    match b {
        Back::None => None,
        Back::Move(d) => {
            if let Some((kv, conn)) = after.split_once("\u{1}\n") {
                let o = origin(after)?;
                let v = crate::doc::fmt_vec3([(o[0] - d[0]) as f32, (o[1] - d[1]) as f32, (o[2] - d[2]) as f32]);
                let kv: String = kv.split_inclusive('\n').map(|l| if l.starts_with("origin\t") { format!("origin\t{v}\n") } else { l.to_string() }).collect();
                Some(format!("{kv}\u{1}\n{conn}"))
            } else {
                Some(crate::brushedit::transform(after, &crate::brushedit::Rigid::translate([-d[0], -d[1], -d[2]])))
            }
        }
        Back::Mat(was, now) => {
            let mut out = String::with_capacity(after.len());
            for l in after.split_inclusive('\n') {
                match crate::brushedit::kv_parts(l) {
                    Some((ind, "material", v, tail)) if v == now => out.push_str(&format!("{ind}\"material\" \"{was}\"{tail}")),
                    _ => out.push_str(l),
                }
            }
            Some(out)
        }
        Back::Lines(ch) => {
            let mut ls: Vec<String> = lines(after).into_iter().map(str::to_string).collect();
            for (i, l) in ch {
                *ls.get_mut(*i as usize)? = l.clone();
            }
            Some(ls.concat())
        }
        Back::Span(pre, suf, mid) => {
            let ls = lines(after);
            let (pre, suf) = (*pre as usize, *suf as usize);
            if pre + suf > ls.len() {
                return None;
            }
            Some(ls[..pre].concat() + &mid.concat() + &ls[ls.len() - suf..].concat())
        }
    }
}

fn line_delta(after: &str, before: &str) -> Back {
    let (a, b) = (lines(after), lines(before));
    if a.len() == b.len() {
        let ch: Vec<(u32, String)> = a.iter().zip(&b).enumerate().filter(|(_, (x, y))| x != y).map(|(i, (_, y))| (i as u32, y.to_string())).collect();
        let size: usize = ch.iter().map(|c| c.1.len() + 6).sum();
        let span = span_delta(&a, &b);
        let span_size = match &span {
            Back::Span(_, _, m) => m.iter().map(|l| l.len() + 3).sum::<usize>(),
            _ => usize::MAX,
        };
        // the same lines told by number read better in a diff of the file: the span wins only when clearly smaller
        return if size <= span_size + 16 { Back::Lines(ch) } else { span };
    }
    span_delta(&a, &b)
}

fn span_delta(a: &[&str], b: &[&str]) -> Back {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let room = a.len().min(b.len()) - pre;
    let suf = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    Back::Span(pre as u32, suf as u32, b[pre..b.len() - suf].iter().map(|s| s.to_string()).collect())
}

/// The smallest way back from `after` to `before` that rebuilds it to the byte.
pub fn encode(after: &str, before: &str) -> Back {
    let ent = after.contains("\u{1}\n");
    let d = if ent {
        origin(after).zip(origin(before)).map(|(a, b)| [a[0] - b[0], a[1] - b[1], a[2] - b[2]])
    } else {
        first_plane(after).zip(first_plane(before)).map(|(a, b)| [a[0] - b[0], a[1] - b[1], a[2] - b[2]])
    };
    if let Some(d) = d.filter(|d| d.iter().any(|c| c.abs() > 1e-9)) {
        let m = Back::Move(d.map(|c| (c * 1e4).round() / 1e4));
        if undo_text(after, &m).as_deref() == Some(before) {
            return m;
        }
    }
    if !ent {
        let mats = |t: &str| t.lines().filter_map(|l| match crate::brushedit::kv_parts(l) {
            Some((_, "material", v, _)) => Some(v.to_string()),
            _ => None,
        }).collect::<Vec<_>>();
        let (ma, mb) = (mats(after), mats(before));
        let pairs: HashSet<(&String, &String)> = mb.iter().zip(&ma).filter(|(x, y)| x != y).collect();
        if pairs.len() == 1 {
            let (was, now) = pairs.into_iter().next().unwrap();
            let m = Back::Mat(was.clone(), now.clone());
            if undo_text(after, &m).as_deref() == Some(before) {
                return m;
            }
        }
    }
    line_delta(after, before)
}

// ------------------------------------------------------------------------------------------ the store

/// Past [`PER_THING`] the oldest entries go; the first one stays to say where the thing came from, and the way
/// back ends at the oldest kept. True when something went.
fn thin(list: &mut Vec<Entry>) -> bool {
    if list.len() <= PER_THING {
        return false;
    }
    let cut = list.len() - PER_THING;
    list.drain(1..=cut);
    list[0].b = Back::None;
    true
}

#[derive(Default)]
struct Step {
    label: String,
    /// Things this step brought in whole (made, or a piece of a cut): undoing it takes the whole list.
    made: Vec<Key>,
    /// Things this step added one entry to.
    appended: Vec<Key>,
    stash: Vec<(Key, Stashed)>,
    undone: bool,
}

struct Stashed {
    /// (step, hash) of the row the list follows. A new thing has no earlier row.
    base: Option<(u64, u64)>,
    list: Vec<Entry>,
}

type SolidEdit<'a> = (u64, Option<&'a str>, Option<&'a str>, &'a SolidOwner);

type Fp = (usize, usize, usize, usize, usize, usize, usize, u64);

fn fp(g: &Group) -> Fp {
    (
        g.changes.as_ptr() as usize,
        g.solids.as_ptr() as usize,
        g.heads.as_ptr() as usize,
        g.world.as_ptr() as usize,
        g.changes.len(),
        g.solids.len(),
        g.heads.len(),
        crate::crashcopy::fnv64(g.label.as_bytes()),
    )
}

/// How many steps at the bottom of `stack` are the ones seen last time, and how many seen ones were trimmed
/// off below them.
fn unchanged(stack: &[Group], seen: &[(Fp, u64)]) -> (usize, usize) {
    let Some(first) = stack.first() else { return (0, 0) };
    let f0 = fp(first);
    let Some(off) = seen.iter().take(256).position(|s| s.0 == f0) else { return (0, 0) };
    let mut k = stack.len().min(seen.len() - off);
    while k > 0 && fp(&stack[k - 1]) != seen[off + k - 1].0 {
        k -= 1;
    }
    (k, off)
}

/// Where the top step's "after" values live. A stroke or a joined head replaces them in place without changing
/// any length; a fresh value is a fresh allocation, so the addresses tell.
fn payload(g: &Group) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    let mut mix = |x: usize| h = (h ^ x as u64).wrapping_mul(0x100000001b3);
    for c in &g.changes {
        mix(c.after.as_ref().map_or(0, |e| e.kv.as_ptr() as usize));
    }
    for c in &g.solids {
        mix(c.after.as_ref().map_or(0, |t| t.as_ptr() as usize ^ t.len()));
    }
    for (_, _, a) in &g.heads {
        mix(a.kv.as_ptr() as usize ^ a.conn.as_ptr() as usize);
    }
    for (_, _, a) in &g.world {
        mix(a.as_ref().map_or(0, |t| t.as_ptr() as usize ^ t.len()));
    }
    h
}

#[derive(Default, Clone, Serialize)]
pub struct Stats {
    pub steps: u64,
    pub entries: u64,
    /// Main-thread time spent reading undo steps, microseconds: the longest and the sum.
    pub max_us: u64,
    pub total_us: u64,
    pub flushes: u64,
    pub written: u64,
    pub compacted: u64,
    /// Main-thread time spent matching the undo stacks, microseconds: the last, the longest, the sum.
    pub sync_last_us: u64,
    pub sync_max_us: u64,
    pub sync_total_us: u64,
    pub syncs: u64,
}

#[derive(Resource, Default)]
pub struct ObjHist {
    pub things: HashMap<Key, Vec<Entry>>,
    /// Entries the open map has not got yet (unsaved when the editor stopped), kept so a recovered copy of
    /// the work picks them up again.
    tails: HashMap<Key, Vec<Entry>>,
    steps: HashMap<u64, Step>,
    seen_u: Vec<(Fp, u64)>,
    /// [`payload`] of the top undo step when last read: a stroke can change it in place
    top_sig: u64,
    seen_r: Vec<(Fp, u64)>,
    next_step: u64,
    trig: (u64, usize, usize, u64),
    out: Vec<String>,
    last_flush: Option<Instant>,
    file: Option<PathBuf>,
    /// Map identity in the history index, stable across downloads.
    map: PathBuf,
    /// Open file and its `Doc::opened` when bound, to recognize «Сохранить как».
    path: PathBuf,
    opened: u64,
    /// The history's own id: its file name in the store.
    id: String,
    /// The index already says which map this id is.
    bound: bool,
    /// The next flush writes the whole history anew.
    rewrite: bool,
    broken_said: bool,
    /// Last recipe head. House parts can also come back under a new number after a rebuild.
    part_heads: HashMap<u64, String>,
    since_compact: usize,
    /// The file starts with its header line: the first append to a new file writes it.
    headed: bool,
    pub rev: u64,
    pub stats: Stats,
    /// What the last open said about the file, when there was something to say.
    pub note: Option<String>,
}

impl ObjHist {
    fn log(&mut self, v: Value) {
        let s = v.to_string();
        self.since_compact += s.len() + 1;
        self.out.push(s);
    }

    fn put_whole(&mut self, key: Key, list: Vec<Entry>) {
        self.log(json!({"s": key, "l": list}));
        self.things.insert(key, list);
    }

    fn push_entry(&mut self, key: Key, e: Entry) {
        self.log(json!({"a": key, "e": e}));
        let list = self.things.entry(key).or_default();
        list.push(e);
        if thin(list) {
            self.log(json!({"t": key}));
        }
    }

    fn drop_thing(&mut self, key: Key) -> Option<Vec<Entry>> {
        let l = self.things.remove(&key)?;
        self.log(json!({"d": key}));
        Some(l)
    }

    fn take_tail(&mut self, key: Key, at: usize) -> Vec<Entry> {
        if at == 0 {
            return self.drop_thing(key).unwrap_or_default();
        }
        let tail = self.things.get_mut(&key).unwrap().split_off(at);
        for _ in &tail {
            self.log(json!({"p": key}));
        }
        tail
    }

    fn undo_step(&mut self, k: u64) {
        let Some(mut st) = self.steps.remove(&k) else { return };
        if !st.undone {
            for key in st.appended.iter().rev() {
                let Some(list) = self.things.get(key) else { continue };
                let Some(at) = list.iter().position(|e| e.step == k) else { continue };
                // Undoing an earlier local step can also take away the remote rows this step started from.
                let anchor = list[..at].iter().rposition(|e| e.step != 0).or(at.checked_sub(1));
                let base = anchor.map(|i| (list[i].step, list[i].h));
                let mut restore = list[anchor.map_or(0, |i| i + 1)..at].to_vec();
                restore.extend(self.take_tail(*key, at));
                st.stash.push((*key, Stashed { base, list: restore }));
            }
            for key in st.made.iter().rev() {
                if let Some(l) = self.drop_thing(*key) {
                    st.stash.push((*key, Stashed { base: None, list: l }));
                }
            }
            st.undone = true;
        }
        self.steps.insert(k, st);
    }

    fn redo_step(&mut self, k: u64, doc: &Doc) {
        let Some(mut st) = self.steps.remove(&k) else { return };
        if st.undone {
            for (key, Stashed { base, mut list }) in std::mem::take(&mut st.stash).into_iter().rev() {
                // Redo writes the local after-state. Keep later remote rows up to the state actually restored.
                if let Some(at) = list.iter().rposition(|e| e.step == k).filter(|at| at + 1 < list.len()) {
                    let now = state(doc, key).map(|t| hash(&t));
                    let keep = list[at..].iter().rposition(|e| Some(e.h) == now).unwrap_or(0);
                    list.truncate(at + keep + 1);
                }
                let anchor = base.and_then(|b| self.things.get(&key)?.iter().rposition(|e| (e.step, e.h) == b));
                if let Some(at) = anchor {
                    self.take_tail(key, at + 1);
                    for e in list {
                        self.push_entry(key, e);
                    }
                } else {
                    self.put_whole(key, list);
                }
            }
            st.undone = false;
        }
        self.steps.insert(k, st);
    }

    /// Reads the undo stacks against what was seen last time: new steps, steps undone and redone. Only the
    /// stacks' changed tops are looked at: what lies below them is as it was (a step below the top never
    /// changes; trimming takes whole steps off the bottom).
    fn sync(&mut self, h: &History, doc: &Doc, shared: bool) {
        let top_sig = h.undo.last().map_or(0, payload);
        let (mut ku, off_u) = unchanged(&h.undo, &self.seen_u);
        let (kr, off_r) = unchanged(&h.redo, &self.seen_r);
        // the top step changed in place (a stroke, a joined head): it is in the part looked at
        if ku == h.undo.len() && ku > 0 && top_sig != self.top_sig {
            ku -= 1;
        }
        // steps trimmed off the bottom keep their entries; only their bookkeeping goes
        for (_, k) in self.seen_u.drain(..off_u) {
            self.steps.remove(&k);
        }
        for (_, k) in self.seen_r.drain(..off_r) {
            self.steps.remove(&k);
        }
        let old_u: Vec<(Fp, u64)> = self.seen_u.split_off(ku);
        let old_r: Vec<(Fp, u64)> = self.seen_r.split_off(kr);
        let cu: Vec<Fp> = h.undo[ku..].iter().map(fp).collect();
        let cr: Vec<Fp> = h.redo[kr..].iter().map(fp).collect();
        let present: HashSet<Fp> = cu.iter().chain(&cr).copied().collect();
        let mut known: HashMap<Fp, u64> = old_u.iter().chain(&old_r).copied().collect();
        let in_u: HashSet<u64> = old_u.iter().map(|s| s.1).collect();
        let in_r: HashSet<u64> = old_r.iter().map(|s| s.1).collect();
        // the top step grew (a stroke, a step joined afterwards): it is read again whole
        let grown = old_u.last().filter(|(f, _)| !present.contains(f)).map(|s| s.1).filter(|k| {
            let label = self.steps.get(k).map(|s| s.label.as_str());
            h.undo.last().is_some_and(|g| Some(g.label.as_str()) == label && !known.contains_key(&fp(g)))
        });
        // the top step changed in place: read again whole, like a grown one
        let grown = grown.or_else(|| {
            let (f, k) = *old_u.last()?;
            (cu.last() == Some(&f) && top_sig != self.top_sig).then(|| {
                known.remove(&f);
                self.undo_step(k);
                k
            })
        });
        self.top_sig = top_sig;
        // steps gone from the top of the stack without passing to redo: undone, and the redo cleared
        let last_kept = old_u.iter().rposition(|(f, _)| present.contains(f));
        let vanished: Vec<u64> = old_u.iter().enumerate().filter(|(i, (f, _))| !present.contains(f) && last_kept.is_none_or(|l| *i > l)).map(|(_, s)| s.1).collect();
        for k in vanished.iter().rev() {
            self.undo_step(*k);
            if Some(*k) != grown {
                self.steps.remove(k);
            }
        }
        for (f, k) in &old_r {
            if !present.contains(f) {
                self.steps.remove(k);
            }
        }
        for f in &cr {
            if let Some(k) = known.get(f).filter(|k| in_u.contains(k)) {
                self.undo_step(*k);
            }
        }
        for (g, f) in h.undo[ku..].iter().zip(&cu) {
            let k = match known.get(f) {
                Some(k) => {
                    if in_r.contains(k) {
                        self.redo_step(*k, doc);
                    }
                    *k
                }
                None => {
                    let k = match grown {
                        Some(k) if std::ptr::eq(g, h.undo.last().unwrap()) => {
                            self.steps.remove(&k);
                            k
                        }
                        _ => {
                            self.next_step += 1;
                            self.next_step
                        }
                    };
                    let t0 = Instant::now();
                    self.record(k, g, doc, shared);
                    let us = t0.elapsed().as_micros() as u64;
                    self.stats.max_us = self.stats.max_us.max(us);
                    self.stats.total_us += us;
                    self.stats.steps += 1;
                    k
                }
            };
            self.seen_u.push((*f, k));
        }
        for f in &cr {
            if let Some(k) = known.get(f) {
                self.seen_r.push((*f, *k));
            }
        }
        // a step looked at last time and now in neither stack
        let now: HashSet<u64> = self.seen_u[ku..].iter().chain(&self.seen_r[kr..]).map(|s| s.1).collect();
        for (_, k) in old_u.iter().chain(&old_r) {
            if !now.contains(k) && Some(*k) != grown {
                self.steps.remove(k);
            }
        }
        self.rev += 1;
    }

    /// The entries one undo step gives each thing it touched.
    fn record(&mut self, k: u64, g: &Group, doc: &Doc, shared: bool) {
        let u = if shared && crate::collab::client::shared() { AUTHOR.lock().unwrap_or_else(|e| e.into_inner()).clone() } else { None };
        let t = crate::app::time::unix(SystemTime::now());
        let entry = |kind, b, after: &str| Entry { t, u: u.clone(), w: g.label.clone(), k: kind, b, h: hash(after), f: None, step: k };
        let copies: HashMap<Key, String> = std::mem::take(&mut *COPIES.lock().unwrap_or_else(|e| e.into_inner())).into_iter().collect();
        // net change of each brush and entity over the step: first before, last after
        let mut solids: Vec<SolidEdit<'_>> = Vec::new();
        let mut at: HashMap<u64, usize> = HashMap::new();
        for c in &g.solids {
            match at.get(&c.id) {
                Some(&i) => solids[i].2 = c.after.as_deref(),
                None => {
                    at.insert(c.id, solids.len());
                    solids.push((c.id, c.before.as_deref(), c.after.as_deref(), &c.owner));
                }
            }
        }
        let mut ents: Vec<(u64, Option<String>, Option<String>)> = Vec::new();
        let mut eat: HashMap<u64, usize> = HashMap::new();
        // the entity as the map keeps it: the map writes the id in (first for a new one), a step's own copy may
        // not have it
        let text = |id: u64, e: &Option<crate::doc::Ent>, new: bool| {
            e.as_ref().map(|e| {
                let mut kv = e.kv.clone();
                if new {
                    kv.retain(|(k, _)| !k.eq_ignore_ascii_case("id"));
                    kv.insert(0, ("id".to_string(), id.to_string()));
                } else {
                    match kv.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("id")) {
                        Some(x) => x.1 = id.to_string(),
                        None => kv.push(("id".to_string(), id.to_string())),
                    }
                }
                head_text(&Head { kv, conn: e.conn() })
            })
        };
        for c in &g.changes {
            match eat.get(&c.id) {
                Some(&i) => ents[i].2 = text(c.id, &c.after, ents[i].1.is_none()),
                None => {
                    eat.insert(c.id, ents.len());
                    ents.push((c.id, text(c.id, &c.before, false), text(c.id, &c.after, c.before.is_none())));
                }
            }
        }
        for (id, before, after) in &g.heads {
            let (b, a) = (head_text(before), head_text(after));
            match eat.get(id) {
                Some(&i) => ents[i].2 = Some(a),
                None => {
                    eat.insert(*id, ents.len());
                    ents.push((*id, Some(b), Some(a)));
                }
            }
        }
        let mut st = self.record_changes(k, doc, &solids, ents, &copies, entry);
        st.label = g.label.clone();
        self.reattach(doc, &st);
        self.steps.insert(k, st);
        self.cap_total();
    }

    fn record_changes(
        &mut self, k: u64, doc: &Doc, all_solids: &[SolidEdit<'_>], ents: Vec<(u64, Option<String>, Option<String>)>,
        copies: &HashMap<Key, String>, entry: impl Fn(Kind, Back, &str) -> Entry,
    ) -> Step {
        let mut st = Step::default();
        // pieces rebuilt from a recipe (a road's or river's record changed in the same step, or a part whose entity
        // carries one) are that thing's, not things of their own
        let recipe_step = ents.iter().any(|(_, b, a)| [b, a].iter().any(|t| t.as_deref().is_some_and(|t| t.contains("\nrh_shape\t") || t.starts_with("rh_shape\t"))));
        let mut recipe_owner: HashMap<u64, bool> = HashMap::new();
        let mut owners: Vec<u64> = Vec::new();
        let mut solids = Vec::new();
        for &s in all_solids {
            let owner = s.3;
            let own = owner.entity().is_some_and(|e| *recipe_owner.entry(e).or_insert_with(|| {
                owners.push(e);
                match owner {
                    SolidOwner::New { kv, .. } => kv.iter().any(|(k, _)| k.starts_with("rh_")),
                    // a part gone in this step is no longer in the map: known by its history
                    _ => doc.get(e).is_some_and(|x| x.kv.iter().any(|(k, _)| k.starts_with("rh_"))) || self.part_heads.contains_key(&e),
                }
            }));
            if !own && !recipe_step {
                solids.push(s);
            } else if k == 0 && (own || s.2.is_none()) {
                // A child can have rows of its own from before it joined a recipe.
                let key = Key::S(s.0);
                self.drop_thing(key);
                self.tails.remove(&key);
            }
        }
        // A plain brush entity has per-brush rows, but losing its last brush also ends its head history.
        owners.retain(|e| recipe_owner[e] || (k == 0 && self.things.contains_key(&Key::E(*e)) && doc.head(*e).is_none()));
        let gone = |h: &mut Self, key, st: &mut Step| {
            if k == 0 {
                h.drop_thing(key);
                if let Key::E(id) = key {
                    h.part_heads.remove(&id);
                }
            } else if h.things.contains_key(&key) {
                h.push_entry(key, entry(Kind::Gone, Back::None, ""));
                st.appended.push(key);
            }
        };
        let made: Vec<usize> = (0..solids.len()).filter(|i| solids[*i].1.is_none() && solids[*i].2.is_some()).collect();
        let parents: Vec<usize> = (0..solids.len()).filter(|i| solids[*i].1.is_some()).collect();
        let joined = k != 0 && made.len() == 1 && parents.len() >= 2 && parents.iter().all(|i| solids[*i].2.is_none());
        let pieces: Vec<Key> = made.iter().map(|i| Key::S(solids[*i].0)).collect();
        // a piece of a cut is the parent it shares the most lines with
        let parent_of = |c: &str| -> Option<usize> {
            if k == 0 || parents.is_empty() {
                return None;
            }
            let mine: HashSet<&str> = c.lines().map(str::trim).filter(|l| !l.starts_with("\"id\"")).collect();
            parents
                .iter()
                .map(|p| {
                    let theirs: HashSet<&str> = solids[*p].1.unwrap().lines().map(str::trim).filter(|l| !l.starts_with("\"id\"")).collect();
                    (*p, mine.intersection(&theirs).count() as f64 / mine.len().max(1) as f64)
                })
                .filter(|(_, s)| *s >= 0.5)
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(p, _)| p)
        };
        let mut split_parents: HashMap<usize, Vec<Key>> = HashMap::new();
        for (id, before, after, _) in solids.iter() {
            let key = Key::S(*id);
            if k == 0 {
                self.tails.remove(&key);
            }
            match (before, after) {
                (None, Some(a)) => {
                    if joined {
                        let from = parents.iter().map(|p| Key::S(solids[*p].0)).collect();
                        let e = entry(Kind::Joined(from), Back::None, a);
                        self.put_whole(key, vec![e]);
                    } else if let Some(p) = parent_of(a) {
                        split_parents.entry(p).or_default().push(key);
                        let pk = Key::S(solids[p].0);
                        let mut list: Vec<Entry> = self.things.get(&pk).map(|l| l.iter().filter(|e| e.step != k).cloned().collect()).unwrap_or_default();
                        let sibs = std::iter::once(pk).chain(pieces.iter().copied().filter(|x| *x != key)).collect();
                        list.push(entry(Kind::Split(sibs), encode(a, solids[p].1.unwrap()), a));
                        thin(&mut list);
                        self.put_whole(key, list);
                    } else {
                        let mut e = entry(Kind::Made, Back::None, a);
                        e.f = copies.get(&key).cloned();
                        self.put_whole(key, vec![e]);
                    }
                    st.made.push(key);
                }
                (Some(_), None) => gone(self, key, &mut st),
                _ => {}
            }
        }
        for (i, (id, before, after, _)) in solids.iter().enumerate() {
            let (Some(b), Some(a)) = (before, after) else { continue };
            if b == a {
                continue;
            }
            let key = Key::S(*id);
            let kind = match split_parents.get(&i) {
                Some(p) => Kind::Split(p.clone()),
                None => Kind::Change,
            };
            let e = entry(kind, encode(a, b), a);
            self.push_entry(key, e);
            st.appended.push(key);
        }
        for (id, before, after) in ents {
            let key = Key::E(id);
            owners.retain(|o| *o != id);
            if k == 0 {
                self.tails.remove(&key);
            }
            if let Some(a) = &after {
                self.remember_head(id, a);
            }
            match (before, after) {
                (None, Some(a)) => {
                    let mut e = entry(Kind::Made, Back::None, &a);
                    e.f = copies.get(&key).cloned();
                    self.put_whole(key, vec![e]);
                    st.made.push(key);
                }
                (Some(_), None) => gone(self, key, &mut st),
                (Some(b), Some(a)) if a != b => {
                    if k == 0 && !self.things.contains_key(&key) {
                        let mut first = entry(Kind::Made, Back::None, &b);
                        first.u = None;
                        self.push_entry(key, first);
                        self.stats.entries += 1;
                    }
                    let e = entry(Kind::Change, encode(&a, &b), &a);
                    self.push_entry(key, e);
                    st.appended.push(key);
                }
                _ => {}
            }
        }
        // a built part (house, road, river) is its entity: its brushes are rebuilt with new numbers each time
        let again = self.pair_parts(all_solids, doc, &owners);
        // The old part must still be available while its replacement takes over its history.
        if k == 0 && !again.is_empty() {
            owners.sort_by_key(|id| !again.contains_key(id));
        }
        for e in owners {
            let key = Key::E(e);
            if k == 0 {
                self.tails.remove(&key);
            }
            if let (Some(old), Some(h)) = (again.get(&e), doc.head(e)) {
                // the same part written again: its history goes on under the new number
                let t = head_text(&h);
                let was = self.part_heads.get(old).cloned().unwrap_or_default();
                let mut list: Vec<Entry> = self.things.get(&Key::E(*old)).map(|l| l.iter().filter(|x| k == 0 || x.step != k).cloned().collect()).unwrap_or_default();
                list.push(entry(Kind::Change, encode(&t, &was), &t));
                thin(&mut list);
                self.put_whole(key, list);
                self.part_heads.insert(e, t);
                st.made.push(key);
                continue;
            }
            match doc.head(e) {
                Some(h) => {
                    let t = head_text(&h);
                    let same = self.things.get(&key).and_then(|l| l.last()).is_some_and(|x| x.h == hash(&t));
                    // a house part written again keeps its entity: its last head is the state before
                    let was = self.part_heads.get(&e).filter(|w| self.things.get(&key).and_then(|l| l.last()).is_some_and(|x| x.h == hash(w))).cloned();
                    self.remember_head(e, &t);
                    let b = match was {
                        _ if same => Back::Lines(Vec::new()),
                        Some(w) => encode(&t, &w),
                        None => Back::None,
                    };
                    if self.things.contains_key(&key) {
                        self.push_entry(key, entry(Kind::Change, b, &t));
                        st.appended.push(key);
                    } else {
                        let kind = if k == 0 { Kind::Made } else { Kind::Change };
                        self.put_whole(key, vec![entry(kind, b, &t)]);
                        st.made.push(key);
                    }
                }
                None => gone(self, key, &mut st),
            }
        }
        self.stats.entries += (st.made.len() + st.appended.len()) as u64;
        st
    }

    fn remember_head(&mut self, id: u64, text: &str) {
        if text.lines().map_while(|l| l.split_once('\t')).any(|(k, _)| RECIPES.contains(&k)) {
            self.part_heads.insert(id, text.to_owned());
        } else {
            self.part_heads.remove(&id);
        }
    }

    /// House parts gone in this step paired with parts made in it, new to old, as the house branch pairs them
    /// to keep their numbers: the same kind of part in the same room, the one overlapping the most. A part
    /// moved further than its own thickness overlaps nothing: then the nearest one.
    fn pair_parts(&self, solids: &[SolidEdit<'_>], doc: &Doc, owners: &[u64]) -> HashMap<u64, u64> {
        let part = |t: &str| {
            head_of(t).and_then(|h| h.kv.into_iter().find(|(k, _)| k == crate::build::parts::KEY)).and_then(|(_, v)| crate::build::parts::parse(&v)).map(|b| (std::mem::discriminant(&b.part), b.group))
        };
        let gone: Vec<u64> = owners.iter().copied().filter(|e| doc.head(*e).is_none() && self.things.contains_key(&Key::E(*e)) && self.part_heads.contains_key(e)).collect();
        if gone.is_empty() {
            return HashMap::new();
        }
        let made: Vec<u64> = owners.iter().copied().filter(|e| !self.things.contains_key(&Key::E(*e)) && doc.head(*e).is_some_and(|h| h.kv.iter().any(|(k, _)| k == crate::build::parts::KEY))).collect();
        let bbox = |e: u64, before: bool| {
            let mut b = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
            for (_, b0, a0, _) in solids.iter().filter(|s| s.3.entity() == Some(e)) {
                let Some(t) = (if before { b0 } else { a0 }) else { continue };
                for p in crate::reshape::corners(t) {
                    for i in 0..3 {
                        b[i] = b[i].min(p[i]);
                        b[i + 3] = b[i + 3].max(p[i]);
                    }
                }
            }
            b
        };
        let overlap = |a: &[f64; 6], b: &[f64; 6]| (0..3).map(|i| (a[i + 3].min(b[i + 3]) - a[i].max(b[i])).max(0.0)).product::<f64>();
        let mut pairs: Vec<(f64, u64, u64)> = Vec::new();
        for n in &made {
            let Some(kn) = doc.head(*n).map(|h| head_text(&h)).as_deref().and_then(part) else { continue };
            let bn = bbox(*n, false);
            for o in &gone {
                if self.part_heads.get(o).and_then(|t| part(t)) == Some(kn.clone()) {
                    let bo = bbox(*o, true);
                    let v = overlap(&bn, &bo);
                    let gap = (0..3).map(|i| ((bn[i] + bn[i + 3]) - (bo[i] + bo[i + 3])).powi(2) / 4.0).sum::<f64>().sqrt();
                    pairs.push((if v > 0.0 { v } else { -gap }, *n, *o));
                }
            }
        }
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut out = HashMap::new();
        let mut taken = HashSet::new();
        for (_, n, o) in pairs {
            if !out.contains_key(&n) && taken.insert(o) {
                out.insert(n, o);
            }
        }
        out
    }

    /// A thing whose state now is the end of an entry list the open map had not got (work recovered after a
    /// crash) takes that list back.
    fn reattach(&mut self, doc: &Doc, st: &Step) {
        if self.tails.is_empty() {
            return;
        }
        for key in st.appended.iter().chain(&st.made) {
            let Some(tail) = self.tails.get(key) else { continue };
            let Some(now) = state(doc, *key) else { continue };
            if tail.last().is_some_and(|e| e.h == hash(&now)) {
                let tail = self.tails.remove(key).unwrap();
                let mut list: Vec<Entry> = self.things.get(key).map(|l| l.iter().filter(|e| e.step == 0).cloned().collect()).unwrap_or_default();
                list.extend(tail);
                thin(&mut list);
                self.put_whole(*key, list);
            }
        }
    }

    fn cap_total(&mut self) {
        let mut n: usize = self.things.values().map(Vec::len).sum();
        if n <= TOTAL && self.things.len() <= TOTAL {
            return;
        }
        let target = TOTAL * 9 / 10;
        // Keep the origin and the current hash. Remote clocks can differ, so trim a contiguous prefix
        // of the intervening edits: the remaining deltas still lead back from the current state.
        fn middle(list: &[Entry]) -> &[Entry] {
            list.get(1..list.len().saturating_sub(1)).unwrap_or_default()
        }
        let mut times: Vec<u64> = self.things.values().flat_map(|l| middle(l).iter().map(|e| e.t)).collect();
        if !times.is_empty() && n > target {
            times.sort_unstable();
            let cut = times[(n - target - 1).min(times.len() - 1)];
            for l in self.things.values_mut() {
                if let Some(i) = middle(l).iter().rposition(|e| e.t <= cut) {
                    l.drain(1..=i + 1);
                    l[0].b = Back::None;
                    n -= i + 1;
                }
            }
        }
        if n > TOTAL || self.things.len() > TOTAL {
            let mut oldest: Vec<_> = self.things.iter().map(|(k, l)| (l.last().map_or(0, |e| e.t), *k)).collect();
            oldest.sort_unstable();
            for (_, k) in oldest {
                n -= self.things.remove(&k).unwrap().len();
                if n <= target && self.things.len() <= TOTAL {
                    break;
                }
            }
        }
        // Replay bounds the number of keys before it could see the batch's evictions.
        self.rewrite = true;
    }

    /// The other pieces of every cut after entry `at`. Going back past a cut puts the whole block back under
    /// this piece's number, so the other pieces go in the same step; that is done only while each is as the
    /// cut left it, else the blocks would overlap or the result would not be the block that was cut.
    pub fn cut_siblings(&self, doc: &Doc, key: Key, at: usize) -> Result<Vec<Key>, String> {
        let Some(list) = self.things.get(&key) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for e in list.iter().skip(at + 1) {
            let Kind::Split(sibs) = &e.k else { continue };
            for s in sibs {
                if out.contains(s) {
                    continue;
                }
                let Some(now) = state(doc, *s) else {
                    return Err("Другой части разреза уже нет на карте — вид до разреза не вернуть.".into());
                };
                let as_cut = self.things.get(s).and_then(|l| l.last()).is_some_and(|x| matches!(&x.k, Kind::Split(ks) if ks.contains(&key)) && x.h == hash(&now));
                if !as_cut {
                    return Err("Другую часть разреза уже меняли — вид до разреза не вернуть: блоки легли бы друг на друга.".into());
                }
                out.push(*s);
            }
        }
        Ok(out)
    }

    /// States after each entry, newest first, as far back as the hashes hold: `None` past a break.
    pub fn states(&self, doc: &Doc, key: Key) -> Vec<Option<String>> {
        let Some(list) = self.things.get(&key) else { return Vec::new() };
        let mut out = vec![None; list.len()];
        let Some(mut cur) = state(doc, key) else { return out };
        for i in (0..list.len()).rev() {
            if list[i].k == Kind::Gone || hash(&cur) != list[i].h {
                break;
            }
            out[i] = Some(cur.clone());
            match undo_text(&cur, &list[i].b) {
                Some(t) => cur = t,
                None => break,
            }
        }
        out
    }
}

// ------------------------------------------------------------------------------------------ file

/// Histories live in the editor's own data folder, one file per map, never beside the map: a map's folder may
/// be read-only or a game's, and a history next to the map would go wherever the map is sent. `index.json`
/// there says which file is which map's.
fn store_dir() -> PathBuf {
    crate::app::data::dir().join("histories")
}

/// The feature off (`WF_OBJHIST=0`): nothing read, recorded or written.
fn off() -> bool {
    std::env::var_os("WF_OBJHIST").is_some_and(|v| v == "0")
}

// What a history file may hold. A damaged or crafted file is cut off at these instead of filling the memory
// or holding up the opening; a real one stays far below (40 entries a thing, 30 000 a map).
const MAX_FILE: u64 = 32 << 20;
const MAX_TEXT: u64 = 64 << 20;
const MAX_LINE: usize = 8 << 20;
const MAX_LABEL: usize = 512;
const MAX_BACK: usize = 2 << 20;
const MAX_KEYS: usize = 4096;
const MAX_INDEX: u64 = 4 << 20;

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// One map's history file: its own random id, where the map was last seen.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
struct Bound {
    id: String,
    path: String,
    name: String,
    #[serde(default)]
    seen: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    #[serde(default)]
    maps: Vec<Bound>,
}

fn read_index(dir: &Path) -> Index {
    let p = dir.join("index.json");
    if std::fs::metadata(&p).map_or(true, |m| m.len() > MAX_INDEX) {
        return Index::default();
    }
    let mut ix: Index = std::fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    // an id names a file in this folder: anything but the ids this editor makes is dropped
    ix.maps.retain(|b| good_id(&b.id));
    ix
}

fn good_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

fn new_id() -> String {
    let seed = format!("{:?} {} {:?}", SystemTime::now(), std::process::id(), Instant::now());
    format!("{:016x}", crate::crashcopy::fnv64(seed.as_bytes()))
}

enum Job {
    Append(PathBuf, String),
    /// The whole history written anew: file, its id, the map's name, the things.
    Compact(PathBuf, String, String, Vec<(Key, Vec<Entry>)>),
    /// This id is now the history of the map at this path; any other id that had the path loses it.
    Bind(PathBuf, Bound),
    Sync(mpsc::Sender<()>),
    /// Everything before it is written; the thread says so and ends.
    Quit(mpsc::Sender<()>),
}

struct Writer {
    tx: mpsc::Sender<Job>,
    handle: Option<std::thread::JoinHandle<()>>,
}

static WRITER: OnceLock<Mutex<Writer>> = OnceLock::new();
/// Set once writing has failed for good: why, in words for the status line.
static BROKEN: OnceLock<String> = OnceLock::new();

fn reason(e: &std::io::Error) -> &'static str {
    use std::io::ErrorKind as K;
    match e.kind() {
        K::PermissionDenied | K::ReadOnlyFilesystem => "папка только для чтения",
        K::StorageFull | K::QuotaExceeded => "на диске нет места",
        _ => "файл не открывается на запись",
    }
}

fn write_whole(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, p)
}

fn bind(dir: &Path, b: Bound) -> std::io::Result<()> {
    let mut idx = read_index(dir);
    for m in idx.maps.iter_mut().filter(|m| m.path == b.path && m.id != b.id) {
        m.path.clear();
    }
    idx.maps.retain(|m| m.id != b.id && dir.join(format!("{}.rhhist", m.id)).exists());
    idx.maps.push(b);
    write_whole(&dir.join("index.json"), &serde_json::to_vec(&idx).unwrap_or_default())
}

fn run_writer(rx: mpsc::Receiver<Job>) {
    let mut fails = 0u32;
    let mut done = |r: std::io::Result<()>, p: &Path| match r {
        Ok(()) => fails = 0,
        Err(e) => {
            fails += 1;
            if fails == 1 {
                crate::wlog!("история вещей: не записана в {}: {e}", p.display());
            }
            // a read-only folder or a full disk will not mend by itself: stop trying, say it once
            let lasting = matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem | std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded);
            if (lasting || fails >= 3) && BROKEN.set(reason(&e).to_string()).is_ok() {
                crate::wlog!("история вещей больше не записывается: {}", reason(&e));
            }
        }
    };
    for job in rx {
        let skip = BROKEN.get().is_some();
        match job {
            Job::Append(p, text) if !skip => {
                let r = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::OpenOptions::new().create(true).append(true).open(&p)).and_then(|mut f| f.write_all(&gz(&text)));
                done(r, &p);
            }
            Job::Compact(p, id, name, things) if !skip => {
                let text = compact_text(&id, &name, things);
                done(write_whole(&p, &gz(&text)), &p);
            }
            Job::Bind(dir, b) if !skip => done(bind(&dir, b), &dir),
            Job::Sync(tx) => {
                let _ = tx.send(());
            }
            Job::Quit(tx) => {
                let _ = tx.send(());
                break;
            }
            _ => {}
        }
    }
}

fn send(job: Job) {
    let w = WRITER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let handle = std::thread::Builder::new().name("objhist".into()).spawn(move || run_writer(rx)).ok();
        Mutex::new(Writer { tx, handle })
    });
    if let Ok(w) = w.lock() {
        let _ = w.tx.send(job);
    }
}

fn gz(text: &str) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = e.write_all(text.as_bytes());
    e.finish().unwrap_or_default()
}

fn header(id: &str, name: &str) -> String {
    json!({"rh_hist": VERSION, "id": id, "map": name}).to_string()
}

fn compact_text(id: &str, name: &str, mut things: Vec<(Key, Vec<Entry>)>) -> String {
    things.sort_by_key(|t| t.0);
    let mut s = header(id, name);
    s.push('\n');
    for (k, l) in things {
        s.push_str(&json!({"s": k, "l": l}).to_string());
        s.push('\n');
    }
    s
}

impl ObjHist {
    /// Hands what is pending to the writer; `now` also waits until it is on disk.
    pub fn flush(&mut self, now: bool) {
        let Some(file) = self.file.clone().filter(|_| BROKEN.get().is_none()) else {
            self.out.clear();
            self.rewrite = false;
            return;
        };
        if !self.out.is_empty() || self.rewrite {
            if !self.bound {
                self.bound = true;
                let b = Bound { id: self.id.clone(), path: norm(&self.map), name: name_of(&self.map), seen: crate::app::time::unix(SystemTime::now()) };
                if let Some(dir) = file.parent() {
                    send(Job::Bind(dir.into(), b));
                }
            }
            if self.rewrite || self.since_compact > COMPACT_AFTER {
                self.out.clear();
                // written out on the writer's thread: on a big history the text takes a few milliseconds
                let things: Vec<(Key, Vec<Entry>)> = self.things.iter().map(|(k, l)| (*k, l.clone())).collect();
                self.stats.compacted += 1;
                send(Job::Compact(file, self.id.clone(), name_of(&self.map), things));
                self.headed = true;
                self.rewrite = false;
                self.since_compact = 0;
            } else {
                let mut text = if self.headed { String::new() } else { header(&self.id, &name_of(&self.map)) + "\n" };
                self.headed = true;
                text.push_str(&self.out.join("\n"));
                text.push('\n');
                self.out.clear();
                self.stats.written += text.len() as u64;
                send(Job::Append(file, text));
            }
            self.stats.flushes += 1;
        }
        self.last_flush = Some(Instant::now());
        if now {
            let (tx, rx) = mpsc::channel();
            send(Job::Sync(tx));
            let _ = rx.recv_timeout(Duration::from_secs(5));
        }
    }

    /// «Сохранить как»: the old file keeps the history as it was until now, the new map gets a copy of its own.
    fn saved_as(&mut self, path: PathBuf, opened: u64) {
        self.flush(false);
        self.id = new_id();
        let name = format!("{}.rhhist", self.id);
        self.file = Some(self.file.as_ref().map_or_else(|| store_dir().join(&name), |file| file.with_file_name(&name)));
        self.map = path.clone();
        self.path = path;
        self.opened = opened;
        self.headed = false;
        self.bound = false;
        self.rewrite = true;
        self.flush(false);
    }
}

/// Every line of a history file, handed over one at a time; stops at the first limit passed. A cut-off end
/// loses only what was cut.
fn read_lines(p: &Path, mut each: impl FnMut(&str) -> bool) -> Result<bool, String> {
    use std::io::BufRead;
    let size = match std::fs::metadata(p) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.to_string()),
    };
    if size > MAX_FILE {
        return Err("файл слишком большой".into());
    }
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut r = std::io::BufReader::new(flate2::read::MultiGzDecoder::new(std::io::BufReader::new(f)).take(MAX_TEXT + 1));
    let (mut total, mut any) = (0u64, false);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let got = (&mut r).take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf);
        let n = match got {
            Ok(n) => n,
            // a cut-off gzip member: what came before it stands
            Err(_) => break,
        };
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_TEXT || (n > MAX_LINE && buf.last() != Some(&b'\n')) {
            return Err("файл повреждён".into());
        }
        if buf.last() != Some(&b'\n') {
            // the last line without its end: cut off while it was written
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        any = true;
        if !each(line.trim_end()) {
            break;
        }
    }
    if !any {
        return Err(if size == 0 { "файл пуст".into() } else { "файл повреждён".into() });
    }
    Ok(true)
}

/// A history file read into things: what it holds, and what to say about it when something was wrong.
fn read_file(p: &Path) -> (HashMap<Key, Vec<Entry>>, Option<String>) {
    let mut things = HashMap::new();
    let mut head: Option<Result<(), String>> = None;
    let mut bad = 0usize;
    let r = read_lines(p, |l| match &head {
        None => {
            let v: Option<Value> = serde_json::from_str(l).ok();
            head = Some(match v.as_ref().and_then(|v| v.get("rh_hist")).and_then(Value::as_u64) {
                Some(VERSION) => Ok(()),
                Some(v) => Err(format!("История вещей записана другой версией редактора ({v}) — начата заново.")),
                None => Err("История вещей не прочитана (файл повреждён) — начата заново.".into()),
            });
            matches!(head, Some(Ok(())))
        }
        Some(_) => {
            if !replay(&mut things, l) {
                bad += 1;
            }
            true
        }
    });
    let said = match (r, head) {
        (Ok(false), _) => None,
        (Err(e), _) => Some(format!("История вещей не прочитана ({e}) — начата заново.")),
        (Ok(true), Some(Err(s))) => Some(s),
        (Ok(true), _) if bad > 0 => Some(format!("История вещей прочитана не вся: {bad} строк не разобрано.")),
        _ => None,
    };
    if said.as_deref().is_some_and(|s| s.contains("начата заново")) {
        things.clear();
    }
    (things, said)
}

/// What of a read history still matches the map: (kept things, tails waiting for recovered work, how many
/// things matched, how many were read).
fn matched(doc: &Doc, mut things: HashMap<Key, Vec<Entry>>) -> (HashMap<Key, Vec<Entry>>, HashMap<Key, Vec<Entry>>, usize, usize) {
    // a thing that ended gone (deleted, a house part written again under another number) is not on any map
    let total = things.values().filter(|l| l.last().is_some_and(|e| e.k != Kind::Gone)).count();
    let mut tails = HashMap::new();
    let keys: Vec<Key> = things.keys().copied().collect();
    for key in keys {
        let list = things.get_mut(&key).unwrap();
        let cur = state(doc, key).map(|t| hash(&t));
        match cur.and_then(|c| list.iter().rposition(|e| e.h == c && e.k != Kind::Gone)) {
            Some(i) => {
                if i + 1 < list.len() {
                    let tail = list.split_off(i + 1);
                    if tail.iter().all(|e| e.k != Kind::Gone) {
                        tails.insert(key, tail);
                    }
                }
            }
            None => {
                things.remove(&key);
            }
        }
    }
    let n = things.len();
    (things, tails, n, total)
}

/// The server line of the snapshot in `Collab::cache`, set when accepting a download.
#[derive(Resource)]
pub(crate) struct SharedLine(pub String);

fn history_map(world: &World, path: &Path) -> PathBuf {
    let Some(c) = world.get_resource::<crate::collab::client::Collab>() else { return path.into() };
    if !crate::collab::client::active(world) || !c.cache.as_deref().is_some_and(|p| crate::app::recent::same_path(p, path)) {
        return path.into();
    }
    let Some(line) = world.get_resource::<SharedLine>().filter(|l| !l.0.is_empty()) else { return path.into() };
    let addr = c.addr.trim();
    let port = crate::collab::proto::DEFAULT_PORT;
    let addr = if let Ok(socket) = addr.parse::<std::net::SocketAddr>() {
        socket.to_string()
    } else if let Ok(ip) = addr.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        std::net::SocketAddr::new(ip, port).to_string()
    } else {
        let (host, port) = addr.rsplit_once(':').and_then(|(h, p)| p.parse::<u16>().ok().map(|port| (h, port))).unwrap_or((addr, port));
        format!("{}:{port}", host.to_ascii_lowercase())
    };
    let room = json!([addr, line.0, c.map_name]).to_string();
    store_dir().join(format!("shared-{:016x}", crate::crashcopy::fnv64(room.as_bytes())))
}

/// Reads the history of the map just opened and keeps what still matches the map.
pub fn load(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let (path, opened) = (ed.doc.path.clone(), ed.doc.opened);
    let map = history_map(world, &path);
    let same_map = norm(&world.resource::<ObjHist>().map) == norm(&map);
    world.resource_mut::<ObjHist>().flush(same_map);
    let mut fresh = ObjHist { stats: world.resource::<ObjHist>().stats.clone(), map: map.clone(), path, opened, ..Default::default() };
    if off() {
        world.insert_resource(fresh);
        return;
    }
    let dir = store_dir();
    let index = read_index(&dir);
    let (me, name) = (norm(&map), name_of(&map));
    // the history kept for this path; else one of a map of this name that is no longer where it was (moved)
    let mut picks: Vec<&Bound> = index.maps.iter().filter(|b| !me.is_empty() && b.path == me).collect();
    let moved = picks.is_empty();
    if moved && !me.is_empty() {
        picks = index.maps.iter().filter(|b| b.name == name && !b.path.is_empty() && !Path::new(&b.path).exists()).collect();
        picks.sort_by_key(|b| std::cmp::Reverse(b.seen));
        picks.truncate(8);
    }
    let mut said = None;
    let mut chosen = None;
    {
        let ed = world.resource::<Editor>();
        for b in picks {
            let file = dir.join(format!("{}.rhhist", b.id));
            let (things, note) = read_file(&file);
            if !moved {
                said = note;
            }
            let (things, tails, m, n) = matched(&ed.doc, things);
            // a different map put where this one was: few of its things are the ones the history knows
            if m * 2 < n || (moved && m == 0) {
                if n > 0 {
                    crate::wlog!("история вещей: {} — другая карта ({m} из {n} вещей совпали), её история не взята", map.display());
                }
                continue;
            }
            if n > m {
                crate::wlog!("история вещей: {} вещей нет на карте или они изменены вне редактора — их история снята", n - m);
            }
            chosen = Some((b.id.clone(), things, tails));
            break;
        }
    }
    if let Some(s) = &said {
        crate::wlog!("{s}");
        world.resource_mut::<crate::actions::Actions>().last_ui = Some(s.clone());
    }
    fresh.note = said;
    match chosen {
        Some((id, things, tails)) => {
            let ed = world.resource::<Editor>();
            for k in things.keys() {
                if let Key::E(e) = k {
                    if let Some(h) = ed.doc.head(*e) {
                        fresh.remember_head(*e, &head_text(&h));
                    }
                }
            }
            fresh.id = id;
            fresh.things = things;
            fresh.tails = tails;
            // rewritten compact at once, and the index told where the map is now
            fresh.rewrite = true;
        }
        None => fresh.id = new_id(),
    }
    fresh.file = (!me.is_empty()).then(|| dir.join(format!("{}.rhhist", fresh.id)));
    if fresh.rewrite {
        fresh.flush(false);
    }
    let h = world.resource::<History>();
    let ed = world.resource::<Editor>();
    fresh.seen_u = h.undo.iter().map(|g| (fp(g), 0)).collect();
    fresh.seen_r = h.redo.iter().map(|g| (fp(g), 0)).collect();
    fresh.top_sig = h.undo.last().map_or(0, payload);
    fresh.trig = (ed.revision, h.undo.len(), h.redo.len(), ed.doc.opened);
    world.insert_resource(fresh);
}

/// An entry within the sizes a real one has.
fn sane(e: &Entry) -> bool {
    let back = match &e.b {
        Back::None | Back::Move(_) => 0,
        Back::Mat(a, b) => a.len() + b.len(),
        Back::Lines(l) => l.iter().map(|x| x.1.len() + 4).sum(),
        Back::Span(_, _, m) => m.iter().map(String::len).sum(),
    };
    let keys = match &e.k {
        Kind::Split(k) | Kind::Joined(k) => k.len(),
        _ => 0,
    };
    e.w.len() <= MAX_LABEL && back <= MAX_BACK && keys <= MAX_KEYS && e.f.as_ref().is_none_or(|f| f.len() <= MAX_LABEL) && e.u.as_ref().is_none_or(|u| u.len() <= MAX_LABEL)
}

fn replay(things: &mut HashMap<Key, Vec<Entry>>, line: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return false };
    let key = |f: &str| v.get(f).and_then(Value::as_str).and_then(Key::parse);
    let room = |things: &HashMap<Key, Vec<Entry>>, k: &Key| things.contains_key(k) || things.len() < TOTAL;
    if let Some(k) = key("a") {
        let Ok(e) = serde_json::from_value::<Entry>(v["e"].clone()) else { return false };
        if !sane(&e) || !room(things, &k) {
            return false;
        }
        let l = things.entry(k).or_default();
        l.push(e);
        thin(l);
    } else if let Some(k) = key("p") {
        if let Some(l) = things.get_mut(&k) {
            l.pop();
        }
    } else if let Some(k) = key("t") {
        if let Some(l) = things.get_mut(&k) {
            thin(l);
        }
    } else if let Some(k) = key("d") {
        things.remove(&k);
    } else if let Some(k) = key("s") {
        let Ok(mut l) = serde_json::from_value::<Vec<Entry>>(v["l"].clone()) else { return false };
        if l.len() > PER_THING * 4 || !l.iter().all(sane) || !room(things, &k) {
            return false;
        }
        thin(&mut l);
        things.insert(k, l);
    } else {
        return false;
    }
    true
}

// ------------------------------------------------------------------------------------------ systems

/// File-backed brush entities travel as Ent, but a received Head can still change their keyvalues.
pub(crate) fn history_state(doc: &Doc, key: &NetKey) -> NetState {
    match key {
        NetKey::Head(id) => NetState::Head(doc.head(*id)),
        _ => doc.net_state(key),
    }
}

fn net_head_text(state: &NetState) -> Option<String> {
    match state {
        NetState::Ent(e) => e.as_ref().map(|e| kv_text(&e.kv, &e.conn())),
        NetState::Head(h) => h.as_ref().map(head_text),
        _ => None,
    }
}

/// Applied keys with their history_state before and after. An empty name means unknown author.
pub fn remote(world: &mut World, changes: &[(NetKey, NetState, NetState)], user: &str, at: u64) {
    if changes.is_empty() || off() {
        return;
    }
    // A local step from this frame must precede the incoming edit on the same thing.
    observe(world);
    let mut solids: Vec<SolidEdit<'_>> = Vec::new();
    let mut ents: Vec<(u64, Option<String>, Option<String>)> = Vec::new();
    let mut solid_at = HashMap::<u64, usize>::new();
    let mut ent_at = HashMap::<u64, usize>::new();
    for (key, before, after) in changes {
        match (key, before, after) {
            (NetKey::Solid(id), NetState::Solid(b, old), NetState::Solid(a, new)) => {
                let owner = if a.is_some() { new } else { old };
                if let Some(&i) = solid_at.get(id) {
                    solids[i].2 = a.as_deref();
                    solids[i].3 = owner;
                } else {
                    solid_at.insert(*id, solids.len());
                    solids.push((*id, b.as_deref(), a.as_deref(), owner));
                }
            }
            (NetKey::Ent(id) | NetKey::Head(id), _, _) if before.fits(key) && after.fits(key) => {
                if let Some(&i) = ent_at.get(id) {
                    ents[i].2 = net_head_text(after);
                } else {
                    ent_at.insert(*id, ents.len());
                    ents.push((*id, net_head_text(before), net_head_text(after)));
                }
            }
            _ => {}
        }
    }
    solids.retain(|s| s.1 != s.2);
    ents.retain(|(_, b, a)| b != a);
    if solids.is_empty() && ents.is_empty() {
        return;
    }
    let u = author_name(user);
    let entry = |k, b, after: &str| Entry {
        t: at, u: u.clone(), w: if k == Kind::Made { "Создание" } else { "Правка" }.into(), k, b, h: hash(after), f: None, step: 0,
    };
    world.resource_scope(|world, mut h: Mut<ObjHist>| {
        h.record_changes(0, &world.resource::<Editor>().doc, &solids, ents, &HashMap::new(), entry);
        h.cap_total();
        h.rev += 1;
    });
}

/// Discard the map undo stacks' bookkeeping. Only rolled-back things lose history rows.
pub fn forget_steps(world: &mut World, before: HashMap<Key, Vec<Entry>>) {
    if !world.contains_resource::<ObjHist>() { return }
    world.resource_scope(|world, mut h: Mut<ObjHist>| {
        for (key, rows) in before {
            if rows.is_empty() {
                h.drop_thing(key);
            } else {
                h.put_whole(key, rows);
            }
            if let Key::E(id) = key {
                if let Some(head) = world.resource::<Editor>().doc.head(id) {
                    h.remember_head(id, &head_text(&head));
                } else {
                    h.part_heads.remove(&id);
                }
            }
        }
        h.cap_total();
        h.seen_u.clear();
        h.seen_r.clear();
        h.steps.clear();
        h.top_sig = 0;
        h.trig = Default::default();
        h.rev += 1;
    });
}

/// Reads new undo steps into the histories; once a frame, only when the history moved.
pub fn observe(world: &mut World) {
    if off() {
        return;
    }
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let Some(h) = world.get_resource::<History>() else { return };
    let trig = (ed.revision, h.undo.len(), h.redo.len(), ed.doc.opened);
    let (path, opened) = (ed.doc.path.clone(), ed.doc.opened);
    let shared = crate::collab::client::active(world);
    {
        let mut oh = world.resource_mut::<ObjHist>();
        // Saving under another name or keeping a download after leaving the room forks its history.
        if oh.opened == opened && (oh.path != path || oh.map != path) && !shared {
            oh.saved_as(path, opened);
        }
        if let (Some(why), false) = (BROKEN.get(), oh.broken_said) {
            oh.broken_said = true;
            let s = format!("История вещей не записывается: {why}. Карта работает и сохраняется как обычно.");
            oh.note = Some(s.clone());
            world.resource_mut::<crate::actions::Actions>().last_ui = Some(s);
        }
    }
    let due = {
        let oh = world.resource::<ObjHist>();
        (!oh.out.is_empty() || oh.rewrite) && oh.last_flush.is_none_or(|t| t.elapsed() >= FLUSH_EVERY)
    };
    if world.resource::<ObjHist>().trig != trig {
        world.resource_scope(|world, mut oh: Mut<ObjHist>| {
            oh.trig = trig;
            let h = world.resource::<History>();
            let ed = world.resource::<Editor>();
            let t0 = Instant::now();
            oh.sync(h, &ed.doc, shared);
            let us = t0.elapsed().as_micros() as u64;
            oh.stats.sync_last_us = us;
            oh.stats.sync_max_us = oh.stats.sync_max_us.max(us);
            oh.stats.syncs += 1;
            oh.stats.sync_total_us += us;
        });
    }
    if due {
        world.resource_mut::<ObjHist>().flush(false);
    }
}

/// Before the editor stops: what is pending goes to disk, and the writer is waited for, a few seconds at most.
pub fn shutdown(world: &mut World) {
    if let Some(mut h) = world.get_resource_mut::<ObjHist>() {
        h.flush(false);
    }
    let Some(w) = WRITER.get() else { return };
    let (tx, rx) = mpsc::channel();
    send(Job::Quit(tx));
    match rx.recv_timeout(Duration::from_secs(3)) {
        Ok(()) => {
            if let Some(h) = w.lock().ok().and_then(|mut w| w.handle.take()) {
                let _ = h.join();
            }
        }
        Err(_) => crate::wlog!("история вещей: запись не закончилась за 3 с — последние записи могли не попасть на диск"),
    }
}

// ------------------------------------------------------------------------------------------ words

/// The step's name as something that happened to the thing: «Сдвинуть блоки» → «сдвинут».
pub fn said(e: &Entry) -> String {
    const PAST: &[(&str, &str)] = &[
        ("Сдвинуть", "сдвинут"),
        ("Переместить", "передвинут"),
        ("Перемещение", "передвинут"),
        ("Поворот", "повёрнут"),
        ("Восстановление", "восстановлен после сбоя"),
        ("Передвинуть", "передвинут"),
        ("Повернуть", "повёрнут"),
        ("Растянуть", "растянут"),
        ("Отразить", "отражён"),
        ("Разрезать", "разрезан"),
        ("Отрезать", "обрезан"),
        ("Удалить", "удалён"),
        ("Убрать", "убран"),
        ("Покрасить", "покрашен"),
        ("Поставить", "поставлен"),
        ("Вернуть", "возвращён"),
        ("Срезать", "срезан угол"),
        ("Изменить", "изменён"),
        ("Сделать", "сделан"),
        ("Размер", "сменён размер"),
        ("Масштаб", "сменён размер"),
    ];
    let w = e.w.trim();
    let base = if w == "Правка" {
        if matches!(e.b, Back::Move(_)) { "передвинут" } else { "изменён" }.into()
    } else if let Some(at) = w.strip_prefix("Вернуть к виду от ") {
        format!("возвращён к виду от {at}")
    } else {
        let first = w.split_whitespace().next().unwrap_or("");
        match PAST.iter().find(|(v, _)| *v == first) {
            Some((v, p)) => {
                let rest = w[v.len()..].trim();
                // a bare noun after the verb («блоки») says nothing the card does not
                if rest.is_empty() || matches!(rest, "блок" | "блоки" | "вещь" | "вещи" | "выбранное") { p.to_string() } else { format!("{p}: {rest}") }
            }
            // a drawn thing rebuilt from its points: the step carries only its name
            None if matches!(w, "Дорога" | "Река" | "Озеро" | "Ровная площадка" | "Ограда" | "Растения") => "переложена по точкам".into(),
            None => w.to_string(),
        }
    };
    match (&e.k, &e.b) {
        (Kind::Made, _) => match &e.f {
            Some(f) if w.starts_with("Вставк") => format!("вставлен, скопирован с {f}"),
            Some(f) => format!("скопирован с {f}"),
            None if w == "Создание" => "создан".into(),
            None => format!("создан: {}", lower_first(w)),
        },
        (Kind::Gone, _) => "удалён".into(),
        (Kind::Joined(from), _) => format!("собран из {} частей", from.len()),
        (Kind::Split(sibs), _) => format!("{base} — частей: {}", sibs.len() + 1),
        (_, Back::Mat(was, now)) => format!("сменён материал: {} → {}", short(was), short(now)),
        (_, Back::Move(d)) if !w.starts_with("Вернуть") && !w.starts_with("Восстановление") => {
            let m = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() / crate::tools::UNITS_PER_M as f64;
            format!("{base} на {} м", format!("{m:.1}").replace('.', ","))
        }
        _ => base,
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn short(mat: &str) -> String {
    mat.rsplit(['/', '\\']).next().unwrap_or(mat).to_lowercase()
}

pub fn when(e: &Entry) -> String {
    crate::app::time::when(crate::app::time::from_unix(e.t))
}

const RECIPES: [&str; 4] = [crate::shape::KEY, crate::polyblock::KEY, crate::roundblock::KEY, crate::build::parts::KEY];

/// A thing made from a recipe kept on its entity: a road, river or lake, an outline block, a pipe or dome, a
/// part of a house. Its history is its recipe's; going back is putting the recipe back and building it again.
pub fn is_recipe(doc: &Doc, id: u64) -> bool {
    doc.head(id).is_some_and(|h| h.kv.iter().any(|(k, v)| RECIPES.contains(&k.as_str()) && v != crate::polyblock::PLAIN))
}

pub fn restorable(doc: &Doc, key: Key) -> bool {
    match key {
        Key::S(_) => true,
        Key::E(id) => is_recipe(doc, id) || (doc.is_point(id) && !doc.get(id).is_some_and(|e| e.kv.iter().any(|(k, _)| k.starts_with("rh_")))),
    }
}

/// The recipe of `text` put back on entity `id` and built again, as one undo step named `label`; nothing but
/// this thing changes (the walls a house part meets are written again to meet it, as any edit of it does).
fn restore_recipe(world: &mut World, id: u64, text: &str, label: &str) -> ActionResult {
    let old = head_of(text).ok_or("история вещи повреждена")?;
    let get = |k: &str| old.kv.iter().find(|(a, _)| a == k).map(|x| x.1.clone());
    if get(crate::shape::KEY).is_some() {
        let (spec, ..) = crate::shape::parse(&crate::doc::Ent { kv: old.kv.clone(), subs: String::new() }).ok_or("Запись дороги в истории не читается.")?;
        crate::shape::make(world, spec, Some(id))?;
        if let Some(g) = world.resource_mut::<History>().undo.last_mut() {
            g.label = label.to_string();
        }
    } else if let Some(v) = get(crate::build::parts::KEY) {
        let built = crate::build::parts::parse(&v).ok_or("Запись части дома в истории не читается.")?;
        let plan = crate::build::plan(&world.resource::<crate::build::BuiltCache>().parts, &[id], vec![built])?;
        crate::build::commit(world, label, plan)?;
    } else {
        let outline = get(crate::polyblock::KEY).and_then(|v| crate::polyblock::parse(&v));
        let round = get(crate::roundblock::KEY).and_then(|v| crate::roundblock::parse(&v));
        if outline.is_none() && round.is_none() {
            return Err("Запись блока в истории не читается.".into());
        }
        let solids = {
            let mut ed = world.resource_mut::<Editor>();
            let olds: Vec<(u64, String, SolidOwner)> = ed.doc.solids().filter(|(_, o)| o.entity() == Some(id)).map(|(s, o)| (s, o.clone())).collect::<Vec<_>>().into_iter().filter_map(|(s, o)| ed.doc.solid(s).map(|t| (s, t.to_string(), o))).collect();
            let owner = olds.first().map(|o| o.2.clone()).ok_or("У блока не осталось частей.")?;
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            let mat = crate::polyblock::main_material(&texts).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
            let made: Vec<String> = match (&outline, &round) {
                (Some(r), _) => r.solids(&mat, || ed.doc.alloc_id())?.iter().map(|t| crate::polyblock::repaint(t, &texts)).collect(),
                (_, Some(r)) => r.solids(&mat, || ed.doc.alloc_id())?.iter().map(|t| crate::roundblock::repaint(t, &texts)).collect(),
                _ => unreachable!(),
            };
            // the old pieces' numbers go to the new ones as far as they reach, as editing the block does
            let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
            for (k, t) in made.into_iter().enumerate() {
                let sid = olds.get(k).map_or_else(|| ed.doc.alloc_id(), |o| o.0);
                let t = crate::reshape::with_new_ids(&t, sid, || ed.doc.alloc_id());
                solids.push((sid, Some(t), owner.clone()));
            }
            for (oid, _, _) in olds.iter().skip(solids.len()) {
                solids.push((*oid, None, owner.clone()));
            }
            solids
        };
        crate::editor::apply_mixed(world, label, Vec::new(), solids)?;
        let before = world.resource::<Editor>().doc.head(id).ok_or("Этой вещи уже нет на карте.")?;
        crate::editor::join_heads(world, vec![(id, before, old)])?;
    }
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(crate::cmds::fill(&format!("{label}. {{key:edit.undo}} — назад.")));
    Ok(json!({"restored": Key::E(id), "label": label}))
}

// ------------------------------------------------------------------------------------------ port and actions

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct HistReq {
    /// list (default), restore, stats, flush
    #[serde(default)]
    pub op: String,
    /// `e12` / `s34`; for list, also a bare brush or entity number.
    #[serde(default)]
    pub key: Option<String>,
    /// Entry index, 0 the oldest.
    #[serde(default)]
    pub at: Option<usize>,
}

fn key_of(world: &World, r: &HistReq) -> Result<Key, String> {
    if let Some(k) = r.key.as_deref() {
        if let Some(k) = Key::parse(k) {
            return Ok(k);
        }
        if let Ok(n) = k.parse::<u64>() {
            let ed = world.resource::<Editor>();
            return Ok(if ed.doc.solid(n).is_some() { Key::S(n) } else { Key::E(n) });
        }
        return Err(format!("objhist: key {k}?"));
    }
    selected(world).ok_or_else(|| "objhist: nothing picked".into())
}

/// The one thing picked, as the card shows it: a built part by its entity, a brush by itself.
pub fn selected(world: &World) -> Option<Key> {
    let sel = world.resource::<crate::editor::Selection>();
    if sel.ids.len() == 1 {
        return sel.ids.iter().next().map(|i| Key::E(*i));
    }
    let bs = world.get_resource::<crate::brushes::BrushSel>()?;
    let ed = world.resource::<Editor>();
    brush_key(ed, &bs.ids.iter().copied().collect::<Vec<_>>())
}

/// The thing a brush selection is: a road or river by its record, all of one built part, or one brush.
pub fn brush_key(ed: &Editor, ids: &[u64]) -> Option<Key> {
    let doc = &ed.doc;
    if let Some((rid, _, own)) = ids.first().and_then(|f| crate::shape::record_of(ed, *f)) {
        if ids.iter().all(|i| own.contains(i)) {
            return Some(Key::E(rid));
        }
    }
    let owner = |id: u64| doc.solid_owner(id).and_then(SolidOwner::entity).filter(|e| doc.head(*e).is_some_and(|h| h.kv.iter().any(|(k, _)| k.starts_with("rh_"))));
    let first = *ids.first()?;
    if let Some(e) = owner(first) {
        if ids.iter().all(|i| owner(*i) == Some(e)) {
            return Some(Key::E(e));
        }
    }
    (ids.len() == 1).then_some(Key::S(first))
}

pub fn op(world: &mut World, r: HistReq) -> ActionResult {
    match r.op.as_str() {
        "" | "list" => {
            let key = key_of(world, &r)?;
            let h = world.resource::<ObjHist>();
            let ed = world.resource::<Editor>();
            let states = h.states(&ed.doc, key);
            let list = h.things.get(&key).cloned().unwrap_or_default();
            let rows: Vec<Value> = list
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let bytes = serde_json::to_string(e).map(|s| s.len()).unwrap_or(0);
                    json!({"at": i, "t": e.t, "who": e.u, "when": when(e), "said": said(e), "label": e.w, "kind": serde_json::to_value(&e.k).ok(), "back": serde_json::to_value(&e.b).ok(), "can": states.get(i).is_some_and(|s| s.is_some()), "why": h.cut_siblings(&ed.doc, key, i).err(), "from": e.f, "bytes": bytes})
                })
                .collect();
            Ok(json!({"key": key, "entries": rows, "restorable": restorable(&ed.doc, key)}))
        }
        "restore" => restore(world, key_of(world, &r)?, r.at.ok_or("objhist restore: at")?),
        "stats" | "flush" => {
            if r.op == "flush" {
                world.resource_mut::<ObjHist>().flush(true);
            }
            let h = world.resource::<ObjHist>();
            let n: usize = h.things.values().map(Vec::len).sum();
            let file = h.file.clone();
            let size = file.as_ref().and_then(|f| std::fs::metadata(f).ok()).map(|m| m.len());
            let raw: usize = h.things.values().flat_map(|l| l.iter()).map(|e| serde_json::to_string(e).map(|s| s.len()).unwrap_or(0)).sum();
            Ok(json!({"things": h.things.len(), "entries": n, "raw_bytes": raw, "file": file.map(|f| f.display().to_string()), "file_bytes": size, "stats": h.stats, "note": h.note, "tails": h.tails.len(), "id": h.id, "ghost_model": world.get_resource::<GhostModel>().is_some_and(|g| g.root.is_some())}))
        }
        o => Err(format!("objhist: op {o}?")),
    }
}

/// «Вернуть к этому виду»: this one thing as it was after entry `at`, as one ordinary undo step.
pub fn restore(world: &mut World, key: Key, at: usize) -> ActionResult {
    let (text, label, sibs) = {
        let h = world.resource::<ObjHist>();
        let ed = world.resource::<Editor>();
        if state(&ed.doc, key).is_none() {
            return Err("Этой вещи уже нет на карте.".into());
        }
        let list = h.things.get(&key).ok_or("У этой вещи нет истории.")?;
        let e = list.get(at).ok_or("Такой записи нет.")?;
        let states = h.states(&ed.doc, key);
        let Some(Some(text)) = states.get(at).cloned() else {
            return Err("Этот вид уже не восстановить: вещь меняли там, где история не записана.".into());
        };
        if at + 1 == list.len() {
            return Err("Вещь и так такая.".into());
        }
        let sibs = h.cut_siblings(&ed.doc, key, at)?;
        let label = if sibs.is_empty() { format!("Вернуть к виду от {}", when(e)) } else { format!("Вернуть к виду от {} — части снова одна", when(e)) };
        (text, label, sibs)
    };
    if let Key::E(id) = key {
        if is_recipe(&world.resource::<Editor>().doc, id) {
            return restore_recipe(world, id, &text, &label);
        }
    }
    match key {
        Key::S(id) => {
            let (text, owner, gone) = {
                let mut ed = world.resource_mut::<Editor>();
                let owner = ed.doc.solid_owner(id).cloned().ok_or("Этого блока уже нет на карте.")?;
                // a piece of a cut goes back to the shape it had before the cut under its own number
                let text = if crate::doc::solid_id(&text) == Some(id) { text } else { renumbered(&text, id, || ed.doc.alloc_id()) };
                let gone: Vec<(u64, Option<String>, SolidOwner)> = sibs.iter().filter_map(|k| match k {
                    Key::S(s) => ed.doc.solid_owner(*s).cloned().map(|o| (*s, None, o)),
                    Key::E(_) => None,
                }).collect();
                (text, owner, gone)
            };
            let mut solids = vec![(id, Some(text), owner)];
            solids.extend(gone);
            crate::editor::apply_mixed(world, &label, Vec::new(), solids)?;
        }
        Key::E(id) => {
            let head = head_of(&text).ok_or("история вещи повреждена")?;
            let mut ent = world.resource::<Editor>().doc.get(id).cloned().ok_or("Этой вещи уже нет на карте.")?;
            ent.kv = head.kv;
            ent.set_conn(&head.conn);
            crate::editor::apply(world, &label, vec![(id, Some(ent))])?;
        }
    }
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(crate::cmds::fill(&format!("{label}. {{key:edit.undo}} — назад.")));
    Ok(json!({"restored": key, "at": at, "label": label}))
}

/// The brush's own id set to `id`, every side given a fresh one.
fn renumbered(text: &str, id: u64, mut fresh: impl FnMut() -> u64) -> String {
    let mut depth = 0i32;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        } else if crate::brushedit::kv_parts(line).is_some_and(|(_, k, _, _)| k == "id") && (depth == 1 || depth == 2) {
            let (ind, _, _, tail) = crate::brushedit::kv_parts(line).unwrap();
            let v = if depth == 1 { id } else { fresh() };
            out.push_str(&format!("{ind}\"id\" \"{v}\"{tail}"));
            continue;
        }
        out.push_str(line);
    }
    out
}

// ------------------------------------------------------------------------------------------ card

pub struct Row {
    pub at: usize,
    pub who: Option<String>,
    pub when: String,
    pub said: String,
    /// The state after it can be rebuilt.
    pub can: bool,
    /// Why it cannot be put back although it can be shown.
    pub why: Option<String>,
}

/// The picked thing's history as the card shows it, read once per change.
#[derive(Default)]
pub struct CardHist {
    pub key: Option<Key>,
    /// Newest first.
    pub rows: Vec<Row>,
    pub restorable: bool,
    /// The state after each entry, by entry index, for the ghost.
    pub states: Vec<Option<String>>,
    /// The entry under the mouse this frame, or pinned with «Показать, каким был».
    pub hover: Option<usize>,
    pub pinned: Option<usize>,
    sig: (Option<Key>, u64, u64),
}

fn card_name(name: &str) -> String {
    if name.chars().nth(16).is_some() {
        let prefix: String = name.chars().take(15).collect();
        format!("{}…", prefix.trim_end())
    } else {
        name.into()
    }
}

/// Keeps the card's copy of the picked thing's history current.
pub fn to_card(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let key = selected(world);
    let sig = (key, world.resource::<ObjHist>().rev, ed.revision);
    let Some(u) = world.get_resource::<crate::ui::UiState>() else { return };
    if u.hist.sig == sig {
        return;
    }
    let (rows, states, can_back) = match key {
        Some(key) => {
            let h = world.resource::<ObjHist>();
            let ed = world.resource::<Editor>();
            let states = h.states(&ed.doc, key);
            let list = h.things.get(&key).map(Vec::as_slice).unwrap_or(&[]);
            let rows = list
                .iter()
                .enumerate()
                .rev()
                .map(|(i, e)| {
                    let can = states.get(i).is_some_and(Option::is_some);
                    let why = if can && i + 1 < list.len() { h.cut_siblings(&ed.doc, key, i).err() } else { None };
                    Row { at: i, who: e.u.clone(), when: when(e), said: said(e), can, why }
                })
                .collect();
            (rows, states, restorable(&ed.doc, key))
        }
        None => (Vec::new(), Vec::new(), false),
    };
    let mut u = world.resource_mut::<crate::ui::UiState>();
    let keep = u.hist.key == key;
    u.hist = CardHist { key, rows, restorable: can_back, states, hover: None, pinned: if keep { u.hist.pinned } else { None }, sig };
}

/// «История»: what happened to the picked thing, newest first; an entry shows what the thing was like
/// under the mouse and can put this one thing back to it.
pub fn card_section(ui: &mut bevy_egui::egui::Ui, h: &mut CardHist, set: &crate::icons::IconSet, actions: &mut crate::actions::Actions) {
    use crate::ui::theme;
    use bevy_egui::egui;
    let Some(key) = h.key else { return };
    h.hover = None;
    if h.rows.is_empty() {
        return;
    }
    theme::rule(ui);
    let newest = h.rows.first().map(|r| r.at);
    let id = ui.make_persistent_id(("objhist", key.text()));
    let state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let (toggle, head, _) = state
        .show_header(ui, |ui| {
            let (r, icon) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
            crate::icons::paint(ui.painter(), r, crate::icons::Icon::ObjHist, theme::TEXT_DIM, set);
            let text = ui.add(egui::Label::new(format!("История  {}", h.rows.len())).sense(egui::Sense::click()));
            icon.clicked() || text.clicked()
        })
        .body(|ui| {
        ui.label(theme::dim(crate::cmds::fill("Наведите мышь на запись — в виде покажется, какой вещь была после неё. «Вернуть» меняет только эту вещь; {key:edit.undo} — назад.")));
        ui.add_space(4.0);
        for r in &h.rows {
            let resp = ui
                .scope(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(who) = &r.who {
                            let short = card_name(who);
                            let label = ui.label(format!("{short} ·"));
                            if short != *who {
                                label.on_hover_text(who);
                            }
                        }
                        ui.label(theme::dim(&r.when));
                        ui.label(&r.said);
                    });
                    if Some(r.at) != newest && r.can {
                        ui.horizontal_wrapped(|ui| {
                            let on = h.pinned == Some(r.at);
                            let s = theme::chip(ui, set, Some(crate::icons::Icon::HistShow), "Показать, каким был", None, on);
                            theme::mark(ui.ctx(), format!("hist:show:{}", r.at), s.rect);
                            if s.clicked() {
                                h.pinned = if on { None } else { Some(r.at) };
                            }
                            if h.restorable && r.why.is_none() {
                                let b = theme::chip(ui, set, Some(crate::icons::Icon::HistBack), "Вернуть к этому виду", None, false).on_hover_text(crate::cmds::fill("Только эта вещь станет такой, как после этой записи; остальное на карте не тронется. {key:edit.undo} — назад."));
                                theme::mark(ui.ctx(), format!("hist:back:{}", r.at), b.rect);
                                if b.clicked() {
                                    actions.push(crate::actions::Action::Objhist(HistReq { op: "restore".into(), key: Some(key.text()), at: Some(r.at) }));
                                }
                            }
                        });
                        if let Some(w) = r.why.as_ref().filter(|_| h.restorable) {
                            ui.label(theme::faint(w));
                        }
                    } else if Some(r.at) != newest {
                        ui.label(theme::faint("этот вид уже не восстановить"));
                    }
                    ui.add_space(3.0);
                })
                .response;
            theme::mark(ui.ctx(), format!("hist:row:{}", r.at), resp.rect);
            if ui.rect_contains_pointer(resp.rect) && Some(r.at) != newest && r.can {
                h.hover = Some(r.at);
            }
        }
    });
    // the whole line opens the section, not only the arrow
    if head.inner {
        let mut st = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
        st.toggle(ui);
        st.store(ui.ctx());
    }
    theme::mark(ui.ctx(), "hist:header", toggle.rect.union(head.response.rect));
}

/// A prop as it was after the hovered or pinned entry: its own model, see-through, where it stood.
#[derive(Resource, Default)]
pub struct GhostModel {
    want: Option<(u64, u64)>,
    root: Option<Entity>,
    mat: Option<Handle<StandardMaterial>>,
}

pub fn ghost_model(world: &mut World) {
    let want = world.get_resource::<crate::ui::UiState>().and_then(|u| {
        let at = u.hist.hover.or(u.hist.pinned)?;
        let (Some(Key::E(id)), Some(Some(text))) = (u.hist.key, u.hist.states.get(at)) else { return None };
        Some((id, text.clone()))
    });
    let sig = want.as_ref().map(|(id, t)| (*id, hash(t)));
    let mut gm = world.remove_resource::<GhostModel>().unwrap_or_default();
    if gm.want != sig {
        gm.want = sig;
        if let Some(r) = gm.root.take() {
            if let Ok(e) = world.get_entity_mut(r) {
                e.despawn();
            }
        }
        if let Some((id, text)) = want {
            let meshes: Vec<Handle<Mesh>> = world
                .get_resource::<crate::editor::Ents>()
                .and_then(|e| e.roots.get(&id).copied())
                .and_then(|root| world.get::<Children>(root).map(|c| c.iter().filter_map(|c| world.get::<Mesh3d>(c).map(|m| m.0.clone())).collect()))
                .unwrap_or_default();
            if let (false, Some(h)) = (meshes.is_empty(), head_of(&text)) {
                let mat = gm.mat.get_or_insert_with(|| {
                    world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                        base_color: Color::srgba(1.0, 0.75, 0.25, 0.35),
                        alpha_mode: AlphaMode::Blend,
                        unlit: true,
                        double_sided: true,
                        cull_mode: None,
                        ..default()
                    })
                }).clone();
                let tf = crate::editor::ent_transform(&crate::doc::Ent { kv: h.kv, subs: String::new() });
                let root = world.spawn((tf, Visibility::default())).id();
                for m in meshes {
                    world.spawn((Mesh3d(m), MeshMaterial3d(mat.clone()), bevy::light::NotShadowCaster, ChildOf(root)));
                }
                gm.root = Some(root);
            }
        }
    }
    world.insert_resource(gm);
}

/// The thing as it was after the hovered or pinned entry, drawn as lines in the view; a prop whose model is
/// drawn see-through gets no box.
pub fn draw_ghost(mut g: Gizmos, u: Option<Res<crate::ui::UiState>>, ents: Option<Res<crate::editor::Ents>>, model: Option<Res<GhostModel>>) {
    let Some(u) = u else { return };
    let Some(at) = u.hist.hover.or(u.hist.pinned) else { return };
    let (Some(key), Some(Some(text))) = (u.hist.key, u.hist.states.get(at)) else { return };
    let col = Color::srgba(1.0, 0.75, 0.25, 0.95);
    match key {
        Key::S(_) => {
            let cs = crate::reshape::corners(text);
            let p = |v: [f64; 3]| Vec3::from_array(crate::scene::to_bevy(v));
            for (a, b) in crate::reshape::edges(text) {
                g.line(p(cs[a]), p(cs[b]), col);
            }
        }
        Key::E(id) => {
            if model.as_ref().is_some_and(|m| m.root.is_some()) {
                return;
            }
            let Some(h) = head_of(text) else { return };
            let tf = crate::editor::ent_transform(&crate::doc::Ent { kv: h.kv, subs: String::new() });
            let (lo, hi) = ents.as_ref().and_then(|e| e.pick.get(&id)).map(|p| (p.local_min, p.local_max)).unwrap_or((Vec3::splat(-8.0), Vec3::splat(8.0)));
            let size = (hi - lo).max(Vec3::splat(1.0));
            g.cube(tf * Transform::from_translation((lo + hi) * 0.5).with_scale(size), col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: &str = "solid\n{\n\t\"id\" \"7\"\n\tside\n\t{\n\t\t\"id\" \"8\"\n\t\t\"plane\" \"(0 0 64) (0 64 64) (64 64 64)\"\n\t\t\"material\" \"BRICK/BRICKWALL001\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t}\n\tside\n\t{\n\t\t\"id\" \"9\"\n\t\t\"plane\" \"(0 64 0) (0 0 0) (64 0 0)\"\n\t\t\"material\" \"BRICK/BRICKWALL001\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t}\n}\n";

    #[test]
    fn a_move_is_three_numbers_and_comes_back_exact() {
        let moved = crate::brushedit::transform(BOX, &crate::brushedit::Rigid::translate([32.0, -16.0, 8.0]));
        let b = encode(&moved, BOX);
        assert_eq!(b, Back::Move([32.0, -16.0, 8.0]));
        assert_eq!(undo_text(&moved, &b).as_deref(), Some(BOX));
        assert!(serde_json::to_string(&b).unwrap().len() < 20);
    }

    #[test]
    fn a_material_is_two_names() {
        let now = BOX.replace("BRICK/BRICKWALL001", "CONCRETE/CONCRETEFLOOR001");
        let b = encode(&now, BOX);
        assert_eq!(b, Back::Mat("BRICK/BRICKWALL001".into(), "CONCRETE/CONCRETEFLOOR001".into()));
        assert_eq!(undo_text(&now, &b).as_deref(), Some(BOX));
    }

    #[test]
    fn other_changes_keep_only_changed_lines() {
        let now = BOX.replace("(0 0 64) (0 64 64) (64 64 64)", "(0 0 96) (0 64 96) (64 64 96)");
        let b = encode(&now, BOX);
        assert!(matches!(&b, Back::Lines(l) if l.len() == 1));
        assert_eq!(undo_text(&now, &b).as_deref(), Some(BOX));
        let fewer = BOX.replace("\tside\n\t{\n\t\t\"id\" \"9\"\n\t\t\"plane\" \"(0 64 0) (0 0 0) (64 0 0)\"\n\t\t\"material\" \"BRICK/BRICKWALL001\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t}\n", "");
        let b = encode(&fewer, BOX);
        assert!(matches!(&b, Back::Span(..)));
        assert_eq!(undo_text(&fewer, &b).as_deref(), Some(BOX));
    }

    #[test]
    fn an_entity_move_is_three_numbers() {
        let h = |o: &str| head_text(&Head { kv: vec![("id".into(), "5".into()), ("classname".into(), "prop_static".into()), ("origin".into(), o.into())], conn: String::new() });
        let (a, b) = (h("10 20 30"), h("74 20 30.5"));
        let back = encode(&b, &a);
        assert_eq!(back, Back::Move([64.0, 0.0, 0.5]));
        assert_eq!(undo_text(&b, &back).as_deref(), Some(a.as_str()));
        assert_eq!(head_of(&a).unwrap().kv[2].1, "10 20 30");
    }

    #[test]
    fn the_hash_ignores_indentation() {
        assert_eq!(hash(BOX), hash(&BOX.replace('\t', "  ").replace('\n', "\r\n")));
        assert_ne!(hash(BOX), hash(&BOX.replace("64 64 64", "64 64 63")));
    }

    #[test]
    fn keys_read_back() {
        for k in [Key::E(5), Key::S(123456)] {
            assert_eq!(Key::parse(&k.text()), Some(k));
        }
        assert_eq!(Key::parse("x5"), None);
    }

    #[test]
    fn old_and_authored_log_lines_read_together() {
        let key = Key::E(5);
        let mut things = HashMap::new();
        assert!(replay(&mut things, r#"{"a":"e5","e":{"t":10,"w":"Создание","b":"z","h":5}}"#));
        let old = &things[&key][0];
        assert_eq!(old.u, None);
        assert!(json!(old).get("u").is_none());
        let entry = Entry { u: Some("Ирина".into()), ..old.clone() };
        let mut h = ObjHist::default();
        h.push_entry(key, entry.clone());
        assert!(replay(&mut things, &h.out[0]));
        assert_eq!(things[&key][1], entry);
        assert_eq!(card_name("Александр"), "Александр");
        assert_eq!(card_name("абвгдеёжзийклмнопр"), "абвгдеёжзийклмн…");
        assert_eq!(card_name("Имя из 14 букв и фамилия"), "Имя из 14 букв…");
    }

    #[test]
    fn shared_downloads_find_the_same_history_after_rejoining() {
        let mut world = World::new();
        let mut c = crate::collab::client::Collab::default();
        c.phase = crate::collab::client::Phase::Loading;
        c.addr = "192.168.1.5".into();
        c.map_name = "стройка.vmf".into();
        let first = Path::new("one/shared-0123.vmf");
        c.cache = Some(first.into());
        world.insert_resource(c);
        world.insert_resource(SharedLine("abc".into()));
        let map = history_map(&world, first);
        assert_ne!(map, first);
        let next = Path::new("two/shared-4567.vmf");
        world.resource_mut::<crate::collab::client::Collab>().cache = Some(next.into());
        world.resource_mut::<crate::collab::client::Collab>().addr = "192.168.1.5:41414".into();
        assert_eq!(history_map(&world, next), map);
        assert_eq!(history_map(&world, first), first);
        world.insert_resource(SharedLine("def".into()));
        assert_ne!(history_map(&world, next), map);
        world.insert_resource(SharedLine("abc".into()));
        world.resource_mut::<crate::collab::client::Collab>().map_name = "другая.vmf".into();
        assert_ne!(history_map(&world, next), map);
        world.resource_mut::<crate::collab::client::Collab>().phase = crate::collab::client::Phase::Off;
        assert_eq!(history_map(&world, next), next);
    }

    fn world_with(doc: Doc) -> World {
        let mut world = World::new();
        world.insert_resource(ObjHist { path: doc.path.clone(), map: doc.path.clone(), opened: doc.opened, ..Default::default() });
        world.init_resource::<History>();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(Editor {
            doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0,
            touched: Default::default(), found: Default::default(), unrecorded: None, forget: Vec::new(),
            recorded: Default::default(), opened_recorded: None,
        });
        world
    }

    fn history_world() -> World {
        world_with(Doc::from_text("m.vmf".into(), "world\n{\n\t\"id\" \"1\"\n}\n".into()).unwrap())
    }

    fn apply(world: &mut World, key: NetKey, state: NetState) -> (NetKey, NetState, NetState) {
        let mut ed = world.resource_mut::<Editor>();
        let before = history_state(&ed.doc, &key);
        ed.doc.apply_net(&key, &state).unwrap();
        ed.revision += 1;
        let after = history_state(&ed.doc, &key);
        (key, before, after)
    }

    #[test]
    fn remote_entities_and_heads_rebuild_the_state_before() {
        let mut world = history_world();
        let light = crate::doc::Ent { kv: vec![("classname".into(), "light".into()), ("origin".into(), "0 0 0".into())], subs: String::new() };
        let owner = SolidOwner::New { id: 6, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() };
        let made = apply(&mut world, NetKey::Ent(5), NetState::Ent(Some(light)));
        let brush = apply(&mut world, NetKey::Solid(7), NetState::Solid(Some(BOX.into()), owner));
        remote(&mut world, &[made, brush], "Ирина", 10);
        let was = state(&world.resource::<Editor>().doc, Key::E(5)).unwrap();
        let mut head = world.resource::<Editor>().doc.head(6).unwrap();
        let old_head = head_text(&head);
        head.set("targetname", "деталь");
        let mut light = world.resource::<Editor>().doc.get(5).unwrap().clone();
        light.set("origin", "16 0 0");
        let moved = apply(&mut world, NetKey::Ent(5), NetState::Ent(Some(light)));
        let named = apply(&mut world, NetKey::Head(6), NetState::Head(Some(head)));
        let sky = apply(&mut world, NetKey::World("skyname".into()), NetState::World(Some("sky".into())));
        remote(&mut world, &[moved, named, sky], "Петя", 20);

        let doc = &world.resource::<Editor>().doc;
        let h = world.resource::<ObjHist>();
        let entries = &h.things[&Key::E(5)];
        assert_eq!(entries[0].k, Kind::Made);
        assert_eq!(entries[1].b, Back::Move([16.0, 0.0, 0.0]));
        assert_eq!((entries[1].u.as_deref(), entries[1].t, entries[1].step), (Some("Петя"), 20, 0));
        assert_eq!(h.states(doc, Key::E(5)), vec![Some(was), state(doc, Key::E(5))]);
        let current = state(doc, Key::E(6)).unwrap();
        let entries = &h.things[&Key::E(6)];
        assert_eq!((entries[0].k.clone(), entries[0].u.as_deref()), (Kind::Made, None));
        assert_eq!(h.states(doc, Key::E(6)), [Some(old_head), Some(current)]);
        assert_eq!(h.things.len(), 3);
        assert!(h.steps.is_empty());
        let rows = op(&mut world, HistReq { op: "list".into(), key: Some("e5".into()), at: None }).unwrap();
        assert_eq!(rows["entries"][1]["who"], "Петя");
        let gone = apply(&mut world, NetKey::Solid(7), NetState::Solid(None, SolidOwner::World));
        remote(&mut world, &[gone], "Петя", 30);
        assert!(!world.resource::<ObjHist>().things.contains_key(&Key::S(7)));
        assert!(!world.resource::<ObjHist>().things.contains_key(&Key::E(6)));
    }

    #[test]
    fn facts_capture_file_backed_heads_without_an_author() {
        let text = format!("world\n{{\n\"id\" \"1\"\n}}\nentity\n{{\n\"id\" \"6\"\n\"classname\" \"func_detail\"\n{BOX}}}\n");
        let mut world = world_with(Doc::from_text("m.vmf".into(), text).unwrap());
        let key = NetKey::Head(6);
        let doc = &world.resource::<Editor>().doc;
        assert!(matches!(doc.net_state(&key), NetState::Head(None)));
        let mut head = doc.head(6).unwrap();
        let was = head_text(&head);
        head.set("targetname", "деталь");
        let change = apply(&mut world, key, NetState::Head(Some(head)));
        remote(&mut world, &[change], "", 20);
        let doc = &world.resource::<Editor>().doc;
        let h = world.resource::<ObjHist>();
        let key = Key::E(6);
        assert_eq!(h.states(doc, key), [Some(was), state(doc, key)]);
        assert!(h.things[&key].iter().all(|e| e.u.is_none()));
        assert_eq!(said(&h.things[&key][0]), "создан");
        assert_eq!(said(&h.things[&key][1]), "изменён");
    }

    #[test]
    fn remote_recipe_children_share_one_history_until_the_last_child_goes() {
        for recipe in RECIPES {
            let mut world = history_world();
            let owner = SolidOwner::New { id: 6, kv: vec![(recipe.into(), "один".into())], conn: String::new() };
            let a = apply(&mut world, NetKey::Solid(7), NetState::Solid(Some(BOX.into()), owner.clone()));
            let b = apply(&mut world, NetKey::Solid(17), NetState::Solid(Some(BOX.replace("\"id\" \"7\"", "\"id\" \"17\"")), owner));
            remote(&mut world, &[a, b], "Ирина", 10);
            let key = Key::E(6);
            let h = world.resource::<ObjHist>();
            assert_eq!(h.things.len(), 1);
            assert_eq!(h.things[&key].len(), 1);
            assert_eq!(h.things[&key][0].k, Kind::Made);
            let was = h.part_heads[&6].clone();
            let child = Entry { h: hash(BOX), ..h.things[&key][0].clone() };
            world.resource_mut::<ObjHist>().push_entry(Key::S(7), child);
            let mut head = world.resource::<Editor>().doc.head(6).unwrap();
            head.set(recipe, "два");
            let gone = apply(&mut world, NetKey::Solid(7), NetState::Solid(None, SolidOwner::World));
            let named = apply(&mut world, NetKey::Head(6), NetState::Head(Some(head)));
            remote(&mut world, &[gone, named], "Петя", 20);
            let h = world.resource::<ObjHist>();
            let doc = &world.resource::<Editor>().doc;
            assert!(!h.things.contains_key(&Key::S(7)));
            assert_eq!(h.states(doc, key), [Some(was), state(doc, key)]);
            assert_eq!(Some(h.part_heads[&6].clone()), state(doc, key));
            let last = apply(&mut world, NetKey::Solid(17), NetState::Solid(None, SolidOwner::World));
            remote(&mut world, &[last], "", 30);
            let h = world.resource::<ObjHist>();
            assert!(h.things.is_empty() && h.part_heads.is_empty());
        }
    }

    #[test]
    fn a_remote_edit_between_local_steps_keeps_the_whole_walk() {
        let mut world = history_world();
        let dir = scratch("shared");
        let file = dir.join("shared.rhhist");
        {
            let mut h = world.resource_mut::<ObjHist>();
            h.file = Some(file.clone());
            h.bound = true;
            h.rewrite = true;
        }
        let key = Key::S(7);
        let solid = |text: &str| NetState::Solid(Some(text.into()), SolidOwner::World);
        let local = |world: &mut World, label: &str, before: Option<&str>, after: &str| {
            apply(world, NetKey::Solid(7), solid(after));
            let c = crate::editor::SolidChange { id: 7, before: before.map(str::to_string), after: Some(after.into()), owner: SolidOwner::World };
            world.resource_mut::<History>().undo.push(Group { label: label.into(), solids: vec![c], ..Default::default() });
        };
        let name = "И\0р\nина ".repeat(200);
        set_author(Some(name));
        let stored = AUTHOR.lock().unwrap().clone().unwrap();
        assert_eq!(stored.chars().count(), 32);
        assert!(!stored.chars().any(char::is_control));
        local(&mut world, "Создать блок", None, BOX);
        let moved = crate::brushedit::transform(BOX, &crate::brushedit::Rigid::translate([32.0, 0.0, 0.0]));
        let change = apply(&mut world, NetKey::Solid(7), solid(&moved));
        remote(&mut world, &[change], "Петя", 15);
        set_author(None);
        let painted = moved.replace("BRICK/BRICKWALL001", "METAL");
        local(&mut world, "Покрасить", Some(&moved), &painted);
        observe(&mut world);
        let states = |w: &World| w.resource::<ObjHist>().states(&w.resource::<Editor>().doc, key);
        let all = vec![Some(BOX.into()), Some(moved.clone()), Some(painted.clone())];
        assert_eq!(states(&world), all);
        let entries = &world.resource::<ObjHist>().things[&key];
        assert_eq!(entries.iter().map(|e| e.u.as_deref()).collect::<Vec<_>>(), [None, Some("Петя"), None]);
        assert_eq!(entries.iter().map(|e| e.step).collect::<Vec<_>>(), [1, 0, 2]);

        let g = world.resource_mut::<History>().undo.pop().unwrap();
        world.resource_mut::<History>().redo.push(g);
        apply(&mut world, NetKey::Solid(7), solid(&moved));
        observe(&mut world);
        assert_eq!(states(&world), all[..2]);
        let g = world.resource_mut::<History>().redo.pop().unwrap();
        world.resource_mut::<History>().undo.push(g);
        apply(&mut world, NetKey::Solid(7), solid(&painted));
        observe(&mut world);
        assert_eq!(states(&world), all);
        // The second local step starts at the remote state, even after undoing and redoing the first.
        for (redo, text, expected) in [
            (false, Some(moved.as_str()), &all[..2]), (false, None, &all[..0]),
            (true, Some(BOX), &all[..1]), (true, Some(painted.as_str()), &all[..]),
        ] {
            {
                let mut history = world.resource_mut::<History>();
                if redo {
                    let g = history.redo.pop().unwrap();
                    history.undo.push(g);
                } else {
                    let g = history.undo.pop().unwrap();
                    history.redo.push(g);
                }
            }
            apply(&mut world, NetKey::Solid(7), NetState::Solid(text.map(str::to_owned), SolidOwner::World));
            observe(&mut world);
            assert_eq!(states(&world), expected);
        }
        world.resource_mut::<ObjHist>().flush(true);
        let (from_file, note) = read_file(&file);
        assert_eq!(note, None);
        let doc = &world.resource::<Editor>().doc;
        let reopened = ObjHist { things: matched(doc, from_file).0, ..Default::default() };
        assert_eq!(reopened.states(doc, key), all);
        assert_eq!(reopened.things[&key][1].u.as_deref(), Some("Петя"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leaving_with_the_download_open_forks_before_recording_a_solo_step() {
        let mut world = history_world();
        let dir = scratch("leave");
        let shared = dir.join("shared.rhhist");
        let made = apply(&mut world, NetKey::Solid(7), NetState::Solid(Some(BOX.into()), SolidOwner::World));
        remote(&mut world, &[made], "Петя", 10);
        {
            let mut h = world.resource_mut::<ObjHist>();
            h.file = Some(shared.clone());
            h.map = dir.join("shared-line");
            h.id = new_id();
            h.bound = true;
            h.rewrite = true;
        }
        let painted = BOX.replace("BRICK/BRICKWALL001", "METAL");
        apply(&mut world, NetKey::Solid(7), NetState::Solid(Some(painted.clone()), SolidOwner::World));
        let c = crate::editor::SolidChange { id: 7, before: Some(BOX.into()), after: Some(painted), owner: SolidOwner::World };
        world.resource_mut::<History>().undo.push(Group { label: "Покрасить".into(), solids: vec![c], ..Default::default() });
        observe(&mut world);
        let mut h = world.resource_mut::<ObjHist>();
        h.flush(true);
        let solo = h.file.as_ref().unwrap();
        assert_ne!(*solo, shared);
        assert_eq!(h.map, h.path);
        let key = Key::S(7);
        let (old, note) = read_file(&shared);
        assert_eq!(note, None);
        assert_eq!(old[&key].len(), 1);
        let (fork, note) = read_file(solo);
        assert_eq!(note, None);
        assert_eq!(fork[&key][0], old[&key][0]);
        assert_eq!(fork[&key].len(), 2);
        assert_eq!(fork[&key][1].u, None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn undo_and_redo_with_remote_rows_after_the_local_edit() {
        let solid = |text: &str| NetState::Solid(Some(text.into()), SolidOwner::World);
        let key = Key::S(7);
        let states = |w: &World| w.resource::<ObjHist>().states(&w.resource::<Editor>().doc, key);
        let moved = crate::brushedit::transform(BOX, &crate::brushedit::Rigid::translate([32.0, 0.0, 0.0]));
        let painted = moved.replace("BRICK/BRICKWALL001", "METAL");
        for returned in [false, true] {
            let mut world = history_world();
            let made = apply(&mut world, NetKey::Solid(7), solid(BOX));
            remote(&mut world, &[made], "Ирина", 10);
            apply(&mut world, NetKey::Solid(7), solid(&moved));
            let c = crate::editor::SolidChange { id: 7, before: Some(BOX.into()), after: Some(moved.clone()), owner: SolidOwner::World };
            world.resource_mut::<History>().undo.push(Group { label: "Переместить".into(), solids: vec![c], ..Default::default() });
            observe(&mut world);
            let paint = apply(&mut world, NetKey::Solid(7), solid(&painted));
            remote(&mut world, &[paint], "Петя", 20);
            if returned {
                let reset = apply(&mut world, NetKey::Solid(7), solid(&moved));
                remote(&mut world, &[reset], "", 21);
            }
            let before_undo = states(&world);
            assert!(before_undo.iter().all(Option::is_some));
            let g = world.resource_mut::<History>().undo.pop().unwrap();
            world.resource_mut::<History>().redo.push(g);
            apply(&mut world, NetKey::Solid(7), solid(BOX));
            observe(&mut world);
            assert_eq!(states(&world), [Some(BOX.into())]);
            let g = world.resource_mut::<History>().redo.pop().unwrap();
            world.resource_mut::<History>().undo.push(g);
            apply(&mut world, NetKey::Solid(7), solid(&moved));
            observe(&mut world);
            if returned {
                assert_eq!(states(&world), before_undo);
                assert_eq!(world.resource::<ObjHist>().things[&key][2].u.as_deref(), Some("Петя"));
            } else {
                assert_eq!(states(&world), [Some(BOX.into()), Some(moved.clone())]);
            }
        }
    }

    #[test]
    fn a_log_replays_and_a_broken_line_is_counted() {
        let mut t = HashMap::new();
        let e = Entry { t: 1, u: None, w: "Сдвинуть блоки".into(), k: Kind::Change, b: Back::Move([1.0, 0.0, 0.0]), h: 5, f: None, step: 0 };
        assert!(replay(&mut t, &json!({"a": Key::S(3), "e": e}).to_string()));
        assert!(replay(&mut t, &json!({"a": Key::S(3), "e": e}).to_string()));
        assert!(replay(&mut t, &json!({"p": Key::S(3)}).to_string()));
        assert!(!replay(&mut t, "{\"a\":\"s3\",\"e\":"));
        assert_eq!(t[&Key::S(3)].len(), 1);
    }

    fn lines_of(p: &Path) -> Result<Vec<String>, String> {
        let mut v = Vec::new();
        read_lines(p, |l| {
            v.push(l.to_string());
            true
        })?;
        Ok(v)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("objhist_test_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_cut_off_file_reads_up_to_the_cut() {
        let dir = scratch("cut");
        let p = dir.join("m.rhhist");
        let mut bytes = gz("{\"rh_hist\":2}
{\"d\":\"s1\"}
");
        bytes.extend(gz("{\"d\":\"s2\"}
"));
        let n = bytes.len();
        std::fs::write(&p, &bytes[..n - 6]).unwrap();
        let ls = lines_of(&p).unwrap();
        assert!(ls.len() >= 2 && ls[0].contains("rh_hist"));
        std::fs::write(&p, b"not gzip at all").unwrap();
        assert!(lines_of(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_index_id_names_only_a_file_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("rh_ix_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bad = r#"{"maps":[{"id":"..\\..\\x","path":"a","name":"a","seen":1},{"id":"C:/w","path":"b","name":"b","seen":1},{"id":"0123456789abcdef","path":"c","name":"c","seen":1}]}"#;
        std::fs::write(dir.join("index.json"), bad).unwrap();
        let ix = read_index(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ix.maps.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), vec!["0123456789abcdef"]);
    }

    /// 200 MB of zeros packed into a few hundred KB: read is refused at the limits, quickly, without taking
    /// the memory the text would.
    #[test]
    fn a_packed_bomb_is_refused_quickly() {
        let dir = scratch("bomb");
        let p = dir.join("b.rhhist");
        let mut e = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::best());
        e.write_all(b"{\"rh_hist\":2}
").unwrap();
        let zeros = vec![b'0'; 1 << 20];
        for _ in 0..200 {
            e.write_all(&zeros).unwrap();
        }
        e.finish().unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() < MAX_FILE);
        let t = Instant::now();
        let (things, said) = read_file(&p);
        assert!(things.is_empty());
        assert!(said.is_some_and(|s| s.contains("повреждён")), "a bomb is said to be a broken file");
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        // many short lines past the text limit: refused as well
        let mut e = flate2::write::GzEncoder::new(std::fs::File::create(&p).unwrap(), flate2::Compression::best());
        e.write_all(b"{\"rh_hist\":2}
").unwrap();
        let line = format!("{}
", json!({"d": "s1"}));
        let block = line.repeat(1 << 16);
        let mut n = 0u64;
        while n < MAX_TEXT + (1 << 20) {
            e.write_all(block.as_bytes()).unwrap();
            n += block.len() as u64;
        }
        e.finish().unwrap();
        let (_, said) = read_file(&p);
        assert!(said.is_some(), "past the text limit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replay_keeps_to_the_caps_and_sizes() {
        let mut t = HashMap::new();
        let e = |w: &str| Entry { t: 1, u: None, w: w.into(), k: Kind::Change, b: Back::Move([1.0, 0.0, 0.0]), h: 5, f: None, step: 0 };
        for _ in 0..PER_THING * 3 {
            assert!(replay(&mut t, &json!({"a": Key::S(3), "e": e("Сдвинуть")}).to_string()));
        }
        assert_eq!(t[&Key::S(3)].len(), PER_THING);
        assert!(!replay(&mut t, &json!({"a": Key::S(4), "e": e(&"я".repeat(MAX_LABEL))}).to_string()));
        let big = Entry { b: Back::Span(0, 0, vec!["x".repeat(MAX_BACK + 1)]), ..e("Изменить") };
        assert!(!replay(&mut t, &json!({"s": Key::S(5), "l": [big]}).to_string()));
        for i in 0..TOTAL as u64 + 10 {
            replay(&mut t, &json!({"a": Key::E(1000 + i), "e": e("x")}).to_string());
        }
        assert!(t.len() <= TOTAL);
    }

    #[test]
    fn a_remote_creation_caps_a_map_full_of_single_entries() {
        let mut world = history_world();
        let e = Entry { t: 1, u: None, w: "Создание".into(), k: Kind::Made, b: Back::None, h: 1, f: None, step: 0 };
        world.resource_mut::<ObjHist>().things.extend((1..=TOTAL as u64).map(|id| (Key::E(id), vec![e.clone()])));
        let new = apply(&mut world, NetKey::Solid(7), NetState::Solid(Some(BOX.into()), SolidOwner::World));
        remote(&mut world, &[new], "Петя", 2);
        let h = world.resource::<ObjHist>();
        assert!(h.things.values().map(Vec::len).sum::<usize>() <= TOTAL);
        assert_eq!(h.things[&Key::S(7)][0].u.as_deref(), Some("Петя"));
        assert!(h.rewrite);
    }

    #[test]
    fn a_split_piece_keeps_to_the_cap() {
        let mut l: Vec<Entry> = (0..PER_THING + 5).map(|i| Entry { t: i as u64, u: None, w: "x".into(), k: Kind::Change, b: Back::Move([1.0, 0.0, 0.0]), h: 1, f: None, step: 0 }).collect();
        assert!(thin(&mut l));
        assert_eq!(l.len(), PER_THING);
        assert_eq!(l[0].t, 0);
        assert_eq!(l[0].b, Back::None);
    }

    #[test]
    fn a_copy_says_where_from() {
        let e = Entry { t: 1, u: None, w: "Копия".into(), k: Kind::Made, b: Back::None, h: 1, f: Some("«дуб»".into()), step: 0 };
        assert_eq!(said(&e), "скопирован с «дуб»");
        let e = Entry { w: "Вставка".into(), ..e };
        assert_eq!(said(&e), "вставлен, скопирован с «дуб»");
    }

    #[test]
    fn remote_wording_is_the_same_with_and_without_a_name() {
        for u in [None, Some("Ирина".into())] {
            let mut e = Entry { t: 1, u, w: "Правка".into(), k: Kind::Change, b: Back::None, h: 1, f: None, step: 0 };
            assert_eq!(said(&e), "изменён");
            e.b = Back::Move([crate::tools::UNITS_PER_M as f64, 0.0, 0.0]);
            assert_eq!(said(&e), "передвинут на 1,0 м");
            e.b = Back::Mat("wood".into(), "stone".into());
            assert_eq!(said(&e), "сменён материал: wood → stone");
            e.k = Kind::Made;
            e.w = "Создание".into();
            assert_eq!(said(&e), "создан");
        }
    }
}
