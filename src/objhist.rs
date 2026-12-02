//! Each thing's own history: what was done to a block, a prop, a light or a built part, newest last, kept
//! beside the map in `.<map>.rhhist` for as long as the thing is on the map.
//!
//! Entries are read off the undo steps once a frame, so every tool that makes an undo step is covered and
//! nothing has to call in. An entry keeps how to get from the state after it back to the state before (a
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
use crate::doc::{Doc, Head, SolidOwner};
use crate::editor::{Editor, Group, History};

const VERSION: u64 = 1;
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
    /// The undo step's own name.
    pub w: String,
    #[serde(default, skip_serializing_if = "is_change")]
    pub k: Kind,
    pub b: Back,
    /// Hash of the state after.
    pub h: u64,
    /// The undo step it came from in this session; 0 when read from the file.
    #[serde(skip)]
    pub step: u64,
}

fn is_change(k: &Kind) -> bool {
    *k == Kind::Change
}

// ------------------------------------------------------------------------------------------ state text

/// A thing's state as one text: a brush's own text; an entity's keyvalues, a line `\u{1}`, its outputs.
pub fn head_text(h: &Head) -> String {
    let mut s = String::with_capacity(h.kv.len() * 24 + h.conn.len() + 4);
    for (k, v) in &h.kv {
        s.push_str(k);
        s.push('\t');
        s.push_str(v);
        s.push('\n');
    }
    s.push_str("\u{1}\n");
    s.push_str(&h.conn);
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

enum Stashed {
    Entry(Entry),
    Whole(Vec<Entry>),
}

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

    fn pop_entry(&mut self, key: Key) -> Option<Entry> {
        let e = self.things.get_mut(&key)?.pop()?;
        self.log(json!({"p": key}));
        Some(e)
    }

    fn drop_thing(&mut self, key: Key) -> Option<Vec<Entry>> {
        let l = self.things.remove(&key)?;
        self.log(json!({"d": key}));
        Some(l)
    }

    fn undo_step(&mut self, k: u64) {
        let Some(mut st) = self.steps.remove(&k) else { return };
        if !st.undone {
            for key in st.appended.iter().rev() {
                if self.things.get(key).and_then(|l| l.last()).is_some_and(|e| e.step == k) {
                    if let Some(e) = self.pop_entry(*key) {
                        st.stash.push((*key, Stashed::Entry(e)));
                    }
                }
            }
            for key in st.made.iter().rev() {
                if let Some(l) = self.drop_thing(*key) {
                    st.stash.push((*key, Stashed::Whole(l)));
                }
            }
            st.undone = true;
        }
        self.steps.insert(k, st);
    }

    fn redo_step(&mut self, k: u64) {
        let Some(mut st) = self.steps.remove(&k) else { return };
        if st.undone {
            for (key, s) in std::mem::take(&mut st.stash).into_iter().rev() {
                match s {
                    Stashed::Entry(e) => self.push_entry(key, e),
                    Stashed::Whole(l) => self.put_whole(key, l),
                }
            }
            st.undone = false;
        }
        self.steps.insert(k, st);
    }

    /// Reads the undo stacks against what was seen last time: new steps, steps undone and redone.
    fn sync(&mut self, h: &History, doc: &Doc) {
        let cu: Vec<Fp> = h.undo.iter().map(fp).collect();
        let cr: Vec<Fp> = h.redo.iter().map(fp).collect();
        let present: HashSet<Fp> = cu.iter().chain(&cr).copied().collect();
        let mut known: HashMap<Fp, u64> = self.seen_u.iter().chain(&self.seen_r).copied().collect();
        let in_u: HashSet<u64> = self.seen_u.iter().map(|s| s.1).collect();
        let in_r: HashSet<u64> = self.seen_r.iter().map(|s| s.1).collect();
        // the top step grew (a stroke, a step joined afterwards): it is read again whole
        let grown = self.seen_u.last().filter(|(f, _)| !present.contains(f)).map(|s| s.1).filter(|k| {
            let label = self.steps.get(k).map(|s| s.label.as_str());
            h.undo.last().is_some_and(|g| Some(g.label.as_str()) == label && !known.contains_key(&fp(g)))
        });
        // the top step changed in place: read again whole, like a grown one
        let top_sig = h.undo.last().map_or(0, payload);
        let grown = grown.or_else(|| {
            let (f, k) = *self.seen_u.last()?;
            (cu.last() == Some(&f) && top_sig != self.top_sig).then(|| {
                known.remove(&f);
                self.undo_step(k);
                k
            })
        });
        self.top_sig = top_sig;
        // steps gone from the top of the stack without passing to redo: undone, and the redo cleared
        let last_kept = self.seen_u.iter().rposition(|(f, _)| present.contains(f));
        let vanished: Vec<u64> = self.seen_u.iter().enumerate().filter(|(i, (f, _))| !present.contains(f) && last_kept.is_none_or(|l| *i > l)).map(|(_, s)| s.1).collect();
        for k in vanished.iter().rev() {
            self.undo_step(*k);
            if Some(*k) != grown {
                self.steps.remove(k);
            }
        }
        for (f, k) in &self.seen_r.clone() {
            if !present.contains(f) {
                self.steps.remove(k);
            }
        }
        for f in &cr {
            if let Some(k) = known.get(f).filter(|k| in_u.contains(k)) {
                self.undo_step(*k);
            }
        }
        let mut new_u = Vec::with_capacity(cu.len());
        for (g, f) in h.undo.iter().zip(&cu) {
            let k = match known.get(f) {
                Some(k) => {
                    if in_r.contains(k) {
                        self.redo_step(*k);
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
                    self.record(k, g, doc);
                    let us = t0.elapsed().as_micros() as u64;
                    self.stats.max_us = self.stats.max_us.max(us);
                    self.stats.total_us += us;
                    self.stats.steps += 1;
                    k
                }
            };
            new_u.push((*f, k));
        }
        // a step trimmed off the bottom keeps its entries; only its bookkeeping goes
        let keep: HashSet<u64> = new_u.iter().map(|s| s.1).chain(cr.iter().filter_map(|f| known.get(f).copied())).collect();
        self.steps.retain(|k, _| keep.contains(k));
        self.seen_r = cr.iter().filter_map(|f| known.get(f).map(|k| (*f, *k))).collect();
        self.seen_u = new_u;
        self.rev += 1;
    }

    fn entry(&self, step: u64, label: &str, k: Kind, b: Back, after: &str) -> Entry {
        Entry { t: crate::app::time::unix(SystemTime::now()), w: label.to_string(), k, b, h: hash(after), step }
    }

    /// The entries one undo step gives each thing it touched.
    fn record(&mut self, k: u64, g: &Group, doc: &Doc) {
        let mut st = Step { label: g.label.clone(), ..Default::default() };
        // net change of each brush and entity over the step: first before, last after
        let mut solids: Vec<(u64, Option<&str>, Option<&str>, &SolidOwner)> = Vec::new();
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
        let text = |e: &Option<crate::doc::Ent>| e.as_ref().map(|e| head_text(&Head { kv: e.kv.clone(), conn: e.conn() }));
        for c in &g.changes {
            match eat.get(&c.id) {
                Some(&i) => ents[i].2 = text(&c.after),
                None => {
                    eat.insert(c.id, ents.len());
                    ents.push((c.id, text(&c.before), text(&c.after)));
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
        // pieces rebuilt from a recipe (a road's or river's record changed in the same step, or a part whose entity
        // carries one) are that thing's, not things of their own
        let recipe_step = ents.iter().any(|(_, b, a)| [b, a].iter().any(|t| t.as_deref().is_some_and(|t| t.contains("\nrh_shape\t") || t.starts_with("rh_shape\t"))));
        let mut recipe_owner: HashMap<u64, bool> = HashMap::new();
        let mut owners: Vec<u64> = Vec::new();
        for e in solids.iter().filter_map(|s| s.3.entity()) {
            if !owners.contains(&e) {
                owners.push(e);
            }
        }
        solids.retain(|(_, _, _, owner)| {
            let Some(e) = owner.entity() else { return !recipe_step };
            let own = *recipe_owner.entry(e).or_insert_with(|| match owner {
                SolidOwner::New { kv, .. } => kv.iter().any(|(k, _)| k.starts_with("rh_")),
                _ => doc.get(e).is_some_and(|x| x.kv.iter().any(|(k, _)| k.starts_with("rh_"))),
            });
            !(own || recipe_step)
        });
        // a plain brush entity (a road's container, hand-made detail) is told by its brushes' own entries
        owners.retain(|e| recipe_owner.get(e) == Some(&true));
        let made: Vec<usize> = (0..solids.len()).filter(|i| solids[*i].1.is_none() && solids[*i].2.is_some()).collect();
        let parents: Vec<usize> = (0..solids.len()).filter(|i| solids[*i].1.is_some()).collect();
        let joined = made.len() == 1 && parents.len() >= 2 && parents.iter().all(|i| solids[*i].2.is_none());
        let pieces: Vec<Key> = made.iter().map(|i| Key::S(solids[*i].0)).collect();
        // a piece of a cut is the parent it shares the most lines with
        let parent_of = |c: &str| -> Option<usize> {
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
            match (before, after) {
                (None, Some(a)) => {
                    if joined {
                        let from = parents.iter().map(|p| Key::S(solids[*p].0)).collect();
                        let e = self.entry(k, &g.label, Kind::Joined(from), Back::None, a);
                        self.put_whole(key, vec![e]);
                    } else if let Some(p) = parent_of(a) {
                        split_parents.entry(p).or_default().push(key);
                        let pk = Key::S(solids[p].0);
                        let mut list: Vec<Entry> = self.things.get(&pk).map(|l| l.iter().filter(|e| e.step != k).cloned().collect()).unwrap_or_default();
                        let sibs = std::iter::once(pk).chain(pieces.iter().copied().filter(|x| *x != key)).collect();
                        list.push(self.entry(k, &g.label, Kind::Split(sibs), encode(a, solids[p].1.unwrap()), a));
                        self.put_whole(key, list);
                    } else {
                        let e = self.entry(k, &g.label, Kind::Made, Back::None, a);
                        self.put_whole(key, vec![e]);
                    }
                    st.made.push(key);
                }
                (Some(_), None) => {
                    if self.things.contains_key(&key) {
                        let e = self.entry(k, &g.label, Kind::Gone, Back::None, "");
                        self.push_entry(key, e);
                        st.appended.push(key);
                    }
                }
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
            let e = self.entry(k, &g.label, kind, encode(a, b), a);
            self.push_entry(key, e);
            st.appended.push(key);
        }
        for (id, before, after) in ents {
            let key = Key::E(id);
            owners.retain(|o| *o != id);
            match (before, after) {
                (None, Some(a)) => {
                    let e = self.entry(k, &g.label, Kind::Made, Back::None, &a);
                    self.put_whole(key, vec![e]);
                    st.made.push(key);
                }
                (Some(_), None) => {
                    if self.things.contains_key(&key) {
                        let e = self.entry(k, &g.label, Kind::Gone, Back::None, "");
                        self.push_entry(key, e);
                        st.appended.push(key);
                    }
                }
                (Some(b), Some(a)) if a != b => {
                    let e = self.entry(k, &g.label, Kind::Change, encode(&a, &b), &a);
                    self.push_entry(key, e);
                    st.appended.push(key);
                }
                _ => {}
            }
        }
        // a built part (house, road, river) is its entity: its brushes are rebuilt with new numbers each time
        for e in owners {
            let key = Key::E(e);
            match doc.head(e) {
                Some(h) => {
                    let t = head_text(&h);
                    let same = self.things.get(&key).and_then(|l| l.last()).is_some_and(|x| x.h == hash(&t));
                    let b = if same { Back::Lines(Vec::new()) } else { Back::None };
                    let e = self.entry(k, &g.label, Kind::Change, b, &t);
                    if self.things.contains_key(&key) {
                        self.push_entry(key, e);
                        st.appended.push(key);
                    } else {
                        self.put_whole(key, vec![e]);
                        st.made.push(key);
                    }
                }
                None => {
                    if self.things.contains_key(&key) {
                        let e = self.entry(k, &g.label, Kind::Gone, Back::None, "");
                        self.push_entry(key, e);
                        st.appended.push(key);
                    }
                }
            }
        }
        self.stats.entries += (st.made.len() + st.appended.len()) as u64;
        self.reattach(doc, &st);
        self.steps.insert(k, st);
        self.cap_total();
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
                self.put_whole(*key, list);
            }
        }
    }

    fn cap_total(&mut self) {
        let n: usize = self.things.values().map(Vec::len).sum();
        if n <= TOTAL {
            return;
        }
        let mut times: Vec<u64> = self.things.values().flat_map(|l| l.iter().skip(1).map(|e| e.t)).collect();
        if times.is_empty() {
            return;
        }
        times.sort_unstable();
        let cut = times[(n - TOTAL * 9 / 10).min(times.len() - 1)];
        let keys: Vec<Key> = self.things.keys().copied().collect();
        for key in keys {
            let l = self.things.get_mut(&key).unwrap();
            if l.len() > 1 && l[1].t <= cut {
                let first = l[0].clone();
                l.retain(|e| e.t > cut);
                let mut first = first;
                first.b = Back::None;
                l.insert(0, first);
                let whole = l.clone();
                self.log(json!({"s": key, "l": whole}));
            }
        }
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

pub fn file_for(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    map.with_file_name(format!(".{stem}.rhhist"))
}

enum Job {
    Append(PathBuf, String),
    Compact(PathBuf, Vec<(Key, Vec<Entry>)>),
    Replace(PathBuf, String),
    Sync(mpsc::Sender<()>),
}

fn writer() -> &'static Mutex<mpsc::Sender<Job>> {
    static TX: OnceLock<Mutex<mpsc::Sender<Job>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("objhist".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Append(p, text) => {
                            let r = std::fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| f.write_all(&gz(&text)));
                            if let Err(e) = r {
                                crate::wlog!("история вещей: не записана в {}: {e}", p.display());
                            }
                        }
                        Job::Compact(p, things) => {
                            let text = compact_text(&p, things);
                            let tmp = p.with_extension("rhhist.tmp");
                            let r = std::fs::write(&tmp, gz(&text)).and_then(|_| std::fs::rename(&tmp, &p));
                            if let Err(e) = r {
                                crate::wlog!("история вещей: не записана в {}: {e}", p.display());
                            }
                        }
                        Job::Replace(p, text) => {
                            let tmp = p.with_extension("rhhist.tmp");
                            let r = std::fs::write(&tmp, gz(&text)).and_then(|_| std::fs::rename(&tmp, &p));
                            if let Err(e) = r {
                                crate::wlog!("история вещей: не записана в {}: {e}", p.display());
                            }
                        }
                        Job::Sync(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            })
            .expect("objhist thread");
        Mutex::new(tx)
    })
}

fn gz(text: &str) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = e.write_all(text.as_bytes());
    e.finish().unwrap_or_default()
}

fn send(job: Job) {
    if let Ok(tx) = writer().lock() {
        let _ = tx.send(job);
    }
}

fn header(map: &Path) -> String {
    json!({"rh_hist": VERSION, "map": map.file_name().map(|n| n.to_string_lossy().to_string())}).to_string()
}

fn compact_text(map: &Path, mut things: Vec<(Key, Vec<Entry>)>) -> String {
    things.sort_by_key(|t| t.0);
    let mut s = header(map);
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
        let Some(file) = self.file.clone() else {
            self.out.clear();
            return;
        };
        if !self.out.is_empty() {
            if self.since_compact > COMPACT_AFTER {
                self.out.clear();
                // written out on the writer's thread: on a big history the text takes a few milliseconds
                let things: Vec<(Key, Vec<Entry>)> = self.things.iter().map(|(k, l)| (*k, l.clone())).collect();
                self.stats.compacted += 1;
                send(Job::Compact(file, things));
                self.headed = true;
                self.since_compact = 0;
            } else {
                let mut text = if self.headed { String::new() } else { header(&file) + "\n" };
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
}

/// The lines of a file as far as it reads; a cut-off end loses only what was cut.
fn read_lines(p: &Path) -> Result<Option<Vec<String>>, String> {
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let mut text = Vec::new();
    let r = flate2::read::MultiGzDecoder::new(&bytes[..]).read_to_end(&mut text);
    let text = String::from_utf8_lossy(&text).to_string();
    let mut ls: Vec<String> = text.lines().map(str::to_string).collect();
    if r.is_err() && !text.ends_with('\n') {
        ls.pop();
    }
    if ls.is_empty() {
        return Err(if r.is_err() { "файл повреждён".into() } else { "файл пуст".into() });
    }
    Ok(Some(ls))
}

/// Reads the history of the map just opened and keeps what still matches the map.
pub fn load(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let path = ed.doc.path.clone();
    let shared = crate::collab::client::shared();
    {
        let mut h = world.resource_mut::<ObjHist>();
        h.flush(false);
    }
    let mut fresh = ObjHist { stats: world.resource::<ObjHist>().stats.clone(), ..Default::default() };
    if shared {
        world.insert_resource(fresh);
        return;
    }
    fresh.file = Some(file_for(&path));
    let file = file_for(&path);
    let mut said = None;
    match read_lines(&file) {
        Ok(None) => {}
        Err(e) => said = Some(format!("История вещей не прочитана ({e}) — начата заново.")),
        Ok(Some(ls)) => {
            let head: Option<Value> = serde_json::from_str(&ls[0]).ok();
            match head.as_ref().and_then(|v| v.get("rh_hist")).and_then(Value::as_u64) {
                Some(VERSION) => {
                    let mut bad = 0usize;
                    for l in &ls[1..] {
                        if !replay(&mut fresh.things, l) {
                            bad += 1;
                        }
                    }
                    if bad > 0 {
                        said = Some(format!("История вещей прочитана не вся: {bad} строк не разобрано."));
                    }
                }
                Some(v) => said = Some(format!("История вещей записана другой версией редактора ({v}) — начата заново.")),
                None => said = Some("История вещей не прочитана (файл повреждён) — начата заново.".into()),
            }
        }
    }
    // only what still matches the map stays; entries past what the map holds wait for a recovered copy
    let ed = world.resource::<Editor>();
    let keys: Vec<Key> = fresh.things.keys().copied().collect();
    let mut dropped = 0usize;
    for key in keys {
        let list = fresh.things.get_mut(&key).unwrap();
        let cur = state(&ed.doc, key).map(|t| hash(&t));
        let at = cur.and_then(|c| list.iter().rposition(|e| e.h == c && e.k != Kind::Gone));
        match at {
            Some(i) => {
                if i + 1 < list.len() {
                    let tail = list.split_off(i + 1);
                    if tail.iter().all(|e| e.k != Kind::Gone) {
                        fresh.tails.insert(key, tail);
                    }
                }
            }
            None => {
                fresh.things.remove(&key);
                dropped += 1;
            }
        }
    }
    if dropped > 0 {
        crate::wlog!("история вещей: {dropped} вещей нет на карте или они изменены вне редактора — их история снята");
    }
    if let Some(s) = &said {
        crate::wlog!("{s}");
        world.resource_mut::<crate::actions::Actions>().last_ui = Some(s.clone());
    }
    fresh.note = said;
    let text = compact_text(&path, fresh.things.iter().map(|(k, l)| (*k, l.clone())).collect());
    fresh.stats.written += text.len() as u64;
    if !fresh.things.is_empty() || file.exists() {
        send(Job::Replace(file, text));
        fresh.headed = true;
    }
    let h = world.resource::<History>();
    let ed = world.resource::<Editor>();
    fresh.seen_u = h.undo.iter().map(|g| (fp(g), 0)).collect();
    fresh.seen_r = h.redo.iter().map(|g| (fp(g), 0)).collect();
    fresh.trig = (ed.revision, h.undo.len(), h.redo.len(), ed.doc.opened);
    world.insert_resource(fresh);
}

fn replay(things: &mut HashMap<Key, Vec<Entry>>, line: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(line) else { return false };
    let key = |f: &str| v.get(f).and_then(Value::as_str).and_then(Key::parse);
    if let Some(k) = key("a") {
        let Ok(e) = serde_json::from_value::<Entry>(v["e"].clone()) else { return false };
        things.entry(k).or_default().push(e);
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
        let Ok(l) = serde_json::from_value::<Vec<Entry>>(v["l"].clone()) else { return false };
        things.insert(k, l);
    } else {
        return false;
    }
    true
}

// ------------------------------------------------------------------------------------------ systems

/// Reads new undo steps into the histories; once a frame, only when the history moved.
pub fn observe(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let Some(h) = world.get_resource::<History>() else { return };
    let trig = (ed.revision, h.undo.len(), h.redo.len(), ed.doc.opened);
    let due = {
        let oh = world.resource::<ObjHist>();
        !oh.out.is_empty() && oh.last_flush.is_none_or(|t| t.elapsed() >= FLUSH_EVERY)
    };
    if world.resource::<ObjHist>().trig != trig && !crate::collab::client::shared() {
        world.resource_scope(|world, mut oh: Mut<ObjHist>| {
            oh.trig = trig;
            let h = world.resource::<History>();
            let ed = world.resource::<Editor>();
            oh.sync(h, &ed.doc);
        });
    }
    if due {
        world.resource_mut::<ObjHist>().flush(false);
    }
}

/// Before the editor stops: what is pending goes to disk.
pub fn flush_now(world: &mut World) {
    if let Some(mut h) = world.get_resource_mut::<ObjHist>() {
        h.flush(true);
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
    let base = if let Some(at) = w.strip_prefix("Вернуть к виду от ") {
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
        (Kind::Made, _) => format!("создан: {}", lower_first(w)),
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

/// Built parts rebuild their brushes from a recipe: putting back only the recipe would leave the brushes
/// of the newer one, so they go back by undo for now.
pub fn restorable(doc: &Doc, key: Key) -> bool {
    match key {
        Key::S(_) => true,
        Key::E(id) => doc.is_point(id) && !doc.get(id).is_some_and(|e| e.kv.iter().any(|(k, _)| k.starts_with("rh_"))),
    }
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
                    json!({"at": i, "t": e.t, "when": when(e), "said": said(e), "label": e.w, "kind": serde_json::to_value(&e.k).ok(), "back": serde_json::to_value(&e.b).ok(), "can": states.get(i).is_some_and(|s| s.is_some()), "bytes": bytes})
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
            Ok(json!({"things": h.things.len(), "entries": n, "raw_bytes": raw, "file": file.map(|f| f.display().to_string()), "file_bytes": size, "stats": h.stats, "note": h.note, "tails": h.tails.len()}))
        }
        o => Err(format!("objhist: op {o}?")),
    }
}

/// «Вернуть к этому виду»: this one thing as it was after entry `at`, as one ordinary undo step.
pub fn restore(world: &mut World, key: Key, at: usize) -> ActionResult {
    let (text, label) = {
        let h = world.resource::<ObjHist>();
        let ed = world.resource::<Editor>();
        if state(&ed.doc, key).is_none() {
            return Err("Этой вещи уже нет на карте.".into());
        }
        if !restorable(&ed.doc, key) {
            return Err(crate::cmds::fill("Части дома и дороги пока возвращаются только отменой ({key:edit.undo})."));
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
        (text, format!("Вернуть к виду от {}", when(e)))
    };
    match key {
        Key::S(id) => {
            let (text, owner) = {
                let mut ed = world.resource_mut::<Editor>();
                let owner = ed.doc.solid_owner(id).cloned().ok_or("Этого блока уже нет на карте.")?;
                // a piece of a cut goes back to the shape it had before the cut under its own number
                let text = if crate::doc::solid_id(&text) == Some(id) { text } else { renumbered(&text, id, || ed.doc.alloc_id()) };
                (text, owner)
            };
            crate::editor::apply_mixed(world, &label, Vec::new(), vec![(id, Some(text), owner)])?;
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
    pub when: String,
    pub said: String,
    /// The state after it can be rebuilt.
    pub can: bool,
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
            let rows = list.iter().enumerate().rev().map(|(i, e)| Row { at: i, when: when(e), said: said(e), can: states.get(i).is_some_and(Option::is_some) }).collect();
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
                        ui.label(theme::dim(&r.when));
                        ui.label(&r.said);
                    });
                    if Some(r.at) != newest && r.can {
                        ui.horizontal(|ui| {
                            let on = h.pinned == Some(r.at);
                            let s = theme::chip(ui, set, Some(crate::icons::Icon::HistShow), "Показать, каким был", None, on);
                            theme::mark(ui.ctx(), format!("hist:show:{}", r.at), s.rect);
                            if s.clicked() {
                                h.pinned = if on { None } else { Some(r.at) };
                            }
                            if h.restorable {
                                let b = theme::chip(ui, set, Some(crate::icons::Icon::HistBack), "Вернуть к этому виду", None, false).on_hover_text(crate::cmds::fill("Только эта вещь станет такой, как после этой записи; остальное на карте не тронется. {key:edit.undo} — назад."));
                                theme::mark(ui.ctx(), format!("hist:back:{}", r.at), b.rect);
                                if b.clicked() {
                                    actions.push(crate::actions::Action::Objhist(HistReq { op: "restore".into(), key: Some(key.text()), at: Some(r.at) }));
                                }
                            }
                        });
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
        if !h.restorable {
            ui.label(theme::faint("Части дома и дороги пока возвращаются только отменой."));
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

/// The thing as it was after the hovered or pinned entry, drawn as lines in the view.
pub fn draw_ghost(mut g: Gizmos, u: Option<Res<crate::ui::UiState>>, ents: Option<Res<crate::editor::Ents>>) {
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
    fn a_log_replays_and_a_broken_line_is_counted() {
        let mut t = HashMap::new();
        let e = Entry { t: 1, w: "Сдвинуть блоки".into(), k: Kind::Change, b: Back::Move([1.0, 0.0, 0.0]), h: 5, step: 0 };
        assert!(replay(&mut t, &json!({"a": Key::S(3), "e": e}).to_string()));
        assert!(replay(&mut t, &json!({"a": Key::S(3), "e": e}).to_string()));
        assert!(replay(&mut t, &json!({"p": Key::S(3)}).to_string()));
        assert!(!replay(&mut t, "{\"a\":\"s3\",\"e\":"));
        assert_eq!(t[&Key::S(3)].len(), 1);
    }

    #[test]
    fn a_cut_off_file_reads_up_to_the_cut() {
        let dir = std::env::temp_dir().join(format!("objhist_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(".m.rhhist");
        let mut bytes = gz("{\"rh_hist\":1}\n{\"d\":\"s1\"}\n");
        bytes.extend(gz("{\"d\":\"s2\"}\n"));
        let n = bytes.len();
        std::fs::write(&p, &bytes[..n - 6]).unwrap();
        let ls = read_lines(&p).unwrap().unwrap();
        assert!(ls.len() >= 2 && ls[0].contains("rh_hist"));
        std::fs::write(&p, b"not gzip at all").unwrap();
        assert!(read_lines(&p).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
