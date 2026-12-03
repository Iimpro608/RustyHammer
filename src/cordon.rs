//! Build areas («Собрать только часть карты»): Hammer's cordons. The VMF's `cordons` block (or the old
//! top-level `cordon`) holds named cordons, each with its own switch and one or more boxes. With the main
//! switch on, a build keeps only what lies inside the boxes of the switched-on cordons, sealed with sky.
//! In the view they are frames with handles; what lies outside them is drawn dimmed. Every change is one
//! undo step. An untouched block is written back as it was read: the text is replaced only after an edit.

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bevy_egui::egui;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::MainCam;
use crate::editor::Editor;

/// The smallest side an area is drawn or dragged to, Source units.
const MIN_SIDE: f32 = 64.0;
/// GripAt size on screen, points.
const GRIP: f32 = 7.0;
/// Source's coordinate limit, less room for the sky walls a build puts around an area.
const LIMIT: f32 = 16000.0;
/// Areas a map can have; more is never needed and each one costs the build.
pub const MAX_AREAS: usize = 32;
/// Boxes the view dims around: the shader tests every pixel against each.
pub const DIM_MAX: usize = 16;

/// The boxes the map material dims around (wf.wgsl binding 8): count, then lo and hi per box, view axes.
pub const DIM: bevy::asset::Handle<ShaderBuffer> = uuid_handle!("b3f1c7a2-4e58-4d0b-9a63-2c7e5d1f8b40");

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bx {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl Bx {
    pub fn of(a: [f32; 3], b: [f32; 3]) -> Bx {
        Bx { lo: [0, 1, 2].map(|k| a[k].min(b[k])), hi: [0, 1, 2].map(|k| a[k].max(b[k])) }
    }
    pub fn arr(&self) -> [f32; 6] {
        [self.lo[0], self.lo[1], self.lo[2], self.hi[0], self.hi[1], self.hi[2]]
    }
}

/// Where an area stands in the file: entry `k` of top block `t` (a `cordons` block), or the old top-level
/// `cordon` block `t`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Src {
    Entry(usize, usize),
    Legacy(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cordon {
    pub name: String,
    pub active: bool,
    pub boxes: Vec<Bx>,
    /// None for an area made here and not yet written.
    pub src: Option<Src>,
    /// A box of it in the file reaches past the engine's edge or is too thin to build, and was fitted.
    pub fitted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cordons {
    /// The switch of all of them: Hammer's «Cordon» toggle.
    pub active: bool,
    pub list: Vec<Cordon>,
}

impl Cordons {
    /// The boxes a build keeps: those of every switched-on area, when the main switch is on.
    pub fn build_boxes(&self) -> Vec<[f32; 6]> {
        if !self.active {
            return Vec::new();
        }
        self.list.iter().filter(|c| c.active).flat_map(|c| c.boxes.iter().map(Bx::arr)).collect()
    }

    /// The name of the area of each of [`Cordons::build_boxes`].
    pub fn build_names(&self) -> Vec<String> {
        if !self.active {
            return Vec::new();
        }
        self.list.iter().filter(|c| c.active).flat_map(|c| c.boxes.iter().map(|_| c.name.clone())).collect()
    }

    /// The box around all of [`Cordons::build_boxes`].
    pub fn build_box(&self) -> Option<([f32; 3], [f32; 3])> {
        let b = self.build_boxes();
        let first = b.first()?;
        let (mut lo, mut hi) = ([first[0], first[1], first[2]], [first[3], first[4], first[5]]);
        for x in &b[1..] {
            for k in 0..3 {
                lo[k] = lo[k].min(x[k]);
                hi[k] = hi[k].max(x[k + 3]);
            }
        }
        Some((lo, hi))
    }

    /// «Область N» with the smallest N no area has.
    fn new_name(&self) -> String {
        (1..).map(|n| format!("Область {n}")).find(|n| !self.list.iter().any(|c| c.name == *n)).unwrap_or_default()
    }
}

// ------------------------------------------------------------------------------------------ the file

/// A keyvalue as it stands in the text: `val` is the span inside its quotes.
struct Kv {
    key: String,
    val: String,
    at: std::ops::Range<usize>,
    val_at: std::ops::Range<usize>,
}

/// A block as it stands in the text: `at` from its name to its closing brace, `open` and `close` the braces.
struct Blk {
    name: String,
    at: std::ops::Range<usize>,
    open: usize,
    close: usize,
    kids: Vec<Node>,
}

enum Node {
    Kv(Kv),
    Block(Blk),
}

/// The blocks and keyvalues of a VMF piece with where each stands, so an edit can change only its own bytes.
/// Comments are skipped; whatever is not a keyvalue or a block is left to the bytes around it.
fn parse_nodes(t: &str) -> Vec<Node> {
    enum Tk {
        Str(std::ops::Range<usize>),
        Word(std::ops::Range<usize>),
        Open(usize),
        Close(usize),
    }
    let b = t.as_bytes();
    let mut tk = Vec::new();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let s = i + 1;
                let e = t[s..].find('"').map_or(t.len(), |p| s + p);
                tk.push(Tk::Str(s..e));
                i = e + 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => i = t[i..].find('\n').map_or(t.len(), |p| i + p + 1),
            b'{' => {
                tk.push(Tk::Open(i));
                i += 1;
            }
            b'}' => {
                tk.push(Tk::Close(i));
                i += 1;
            }
            0xEF if b[i..].starts_with(&[0xEF, 0xBB, 0xBF]) => i += 3,
            c if c.is_ascii_whitespace() || c == 0 => i += 1,
            _ => {
                let s = i;
                while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], 0 | b'{' | b'}' | b'"') && !(b[i] == b'/' && b.get(i + 1) == Some(&b'/')) && !b[i..].starts_with(&[0xEF, 0xBB, 0xBF]) {
                    i += 1;
                }
                tk.push(Tk::Word(s..i));
            }
        }
    }
    fn block(t: &str, tk: &[Tk], i: &mut usize) -> (Vec<Node>, Option<usize>) {
        let mut out = Vec::new();
        while *i < tk.len() {
            match &tk[*i] {
                Tk::Close(p) => {
                    *i += 1;
                    return (out, Some(*p));
                }
                Tk::Str(k) if matches!(tk.get(*i + 1), Some(Tk::Str(_))) => {
                    let Some(Tk::Str(v)) = tk.get(*i + 1) else { unreachable!() };
                    out.push(Node::Kv(Kv { key: t[k.clone()].to_string(), val: t[v.clone()].to_string(), at: k.start - 1..(v.end + 1).min(t.len()), val_at: v.clone() }));
                    *i += 2;
                }
                Tk::Str(n) | Tk::Word(n) if matches!(tk.get(*i + 1), Some(Tk::Open(_))) => {
                    let Some(Tk::Open(open)) = tk.get(*i + 1) else { unreachable!() };
                    let start = if matches!(tk[*i], Tk::Str(_)) { n.start - 1 } else { n.start };
                    let (open, name) = (*open, t[n.clone()].to_string());
                    *i += 2;
                    let (kids, close) = block(t, tk, i);
                    let close = close.unwrap_or(t.len());
                    out.push(Node::Block(Blk { name, at: start..(close + 1).min(t.len()), open, close, kids }));
                }
                _ => *i += 1,
            }
        }
        (out, None)
    }
    let mut i = 0;
    block(t, &tk, &mut i).0
}

fn kv_node<'a>(n: &'a [Node], key: &str) -> Option<&'a Kv> {
    n.iter().find_map(|x| match x {
        Node::Kv(k) if k.key.eq_ignore_ascii_case(key) => Some(k),
        _ => None,
    })
}

fn kv<'a>(n: &'a [Node], key: &str) -> Option<&'a str> {
    kv_node(n, key).map(|k| k.val.as_str())
}

fn vec3(s: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = s.trim_matches(|c| c == '(' || c == ')').split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3 && v.iter().all(|x| x.is_finite())).then(|| [v[0], v[1], v[2]])
}

fn boxed(n: &[Node]) -> Option<Bx> {
    Some(Bx::of(vec3(kv(n, "mins")?)?, vec3(kv(n, "maxs")?)?))
}

/// The box children of a cordon that hold a box, else the cordon itself when it has mins and maxs directly.
fn box_nodes(c: &Blk) -> Vec<&Blk> {
    let kids: Vec<&Blk> = c
        .kids
        .iter()
        .filter_map(|x| match x {
            Node::Block(b) if b.name.eq_ignore_ascii_case("box") && boxed(&b.kids).is_some() => Some(b),
            _ => None,
        })
        .collect();
    if kids.is_empty() && boxed(&c.kids).is_some() { vec![c] } else { kids }
}

/// A box as a build can take it (see [`crate::plainbuild::fit_part`]); true when it had to change.
fn fit(b: Bx) -> (Bx, bool) {
    let (f, moved) = crate::plainbuild::fit_part(b.arr().map(|v| v as f64));
    let f = f.map(|v| v as f32);
    (Bx { lo: [f[0], f[1], f[2]], hi: [f[3], f[4], f[5]] }, moved)
}

/// The areas of a file's text: the `cordons` blocks and the old top-level `cordon` blocks. Hammer puts
/// one or more `box` blocks in each cordon. Boxes past the engine's edge or thinner than a build takes are
/// fitted here; the text keeps them as they are until the area is edited.
pub fn parse(text: &str) -> Cordons {
    let top = parse_nodes(text);
    let modern = top.iter().any(|n| matches!(n, Node::Block(b) if b.name.eq_ignore_ascii_case("cordons")));
    let mut out = Cordons::default();
    let add = |out: &mut Cordons, name: String, active: bool, boxes: Vec<Bx>, src: Src| {
        let mut fitted = false;
        let boxes = boxes
            .into_iter()
            .map(|b| {
                let (b, f) = fit(b);
                fitted |= f;
                b
            })
            .collect();
        out.list.push(Cordon { name, active, boxes, src: Some(src), fitted });
    };
    for (ti, n) in top.iter().enumerate() {
        let Node::Block(blk) = n else { continue };
        if blk.name.eq_ignore_ascii_case("cordons") {
            // several blocks: on when any of them is
            out.active |= kv(&blk.kids, "active") == Some("1");
            for (ki, k) in blk.kids.iter().enumerate() {
                let Node::Block(c) = k else { continue };
                if !c.name.eq_ignore_ascii_case("cordon") {
                    continue;
                }
                let boxes: Vec<Bx> = box_nodes(c).iter().filter_map(|b| boxed(&b.kids)).collect();
                if !boxes.is_empty() {
                    add(&mut out, kv(&c.kids, "name").unwrap_or("cordon").to_string(), kv(&c.kids, "active") != Some("0"), boxes, Src::Entry(ti, ki));
                }
            }
        } else if blk.name.eq_ignore_ascii_case("cordon") {
            if let Some(b) = boxed(&blk.kids) {
                let on = kv(&blk.kids, "active") == Some("1");
                if modern {
                    add(&mut out, "cordon".into(), kv(&blk.kids, "active") != Some("0"), vec![b], Src::Legacy(ti));
                } else {
                    out.active |= on;
                    add(&mut out, "cordon".into(), true, vec![b], Src::Legacy(ti));
                }
            }
        }
    }
    out
}

fn num(v: f32) -> String {
    crate::doc::fmt_num(v)
}

fn v3(p: [f32; 3]) -> String {
    format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))
}

/// One `cordon` entry as Hammer writes it, at indent `ind`; `extra` goes in as it is, after the switch.
fn render_entry(k: &Cordon, ind: &str, nl: &str, extra: &str) -> String {
    render_entry_with(k, ind, nl, extra, &[])
}

/// [`render_entry`] with what else each box held, as it is, after its mins and maxs.
fn render_entry_with(k: &Cordon, ind: &str, nl: &str, extra: &str, in_box: &[String]) -> String {
    let mut s = format!("{ind}cordon{nl}{ind}{{{nl}{ind}\t\"name\" \"{}\"{nl}{ind}\t\"active\" \"{}\"{nl}{extra}", k.name, k.active as u8);
    for (j, b) in k.boxes.iter().enumerate() {
        let more = in_box.get(j).map_or("", |x| x.as_str());
        s += &format!("{ind}\tbox{nl}{ind}\t{{{nl}{ind}\t\t\"mins\" \"{}\"{nl}{ind}\t\t\"maxs\" \"{}\"{nl}{more}{ind}\t}}{nl}", v3(b.lo), v3(b.hi));
    }
    s += &format!("{ind}}}{nl}");
    s
}

/// The `cordons` block as Hammer writes it.
pub fn render(c: &Cordons, nl: &str) -> String {
    let mut s = format!("cordons{nl}{{{nl}\t\"active\" \"{}\"{nl}", c.active as u8);
    for k in &c.list {
        s += &render_entry(k, "\t", nl, "");
    }
    s += &format!("}}{nl}");
    s
}

/// Same areas, whatever text they came from.
fn same(a: &Cordons, b: &Cordons) -> bool {
    a.active == b.active && a.list.len() == b.list.len() && a.list.iter().zip(&b.list).all(|(x, y)| x.name == y.name && x.active == y.active && x.boxes == y.boxes)
}

/// `raw` (the cordon blocks as the file has them) changed from the areas `old` it reads as to `new`: only the
/// values that changed are rewritten, an area taken away loses its own lines, a new one is added at the end
/// of the `cordons` block. Comments, unknown keys and blocks, line ends and spacing stay as they were. An old
/// top-level `cordon` stays one while what it holds still fits it (one box, no name, switched on); else it
/// moves into the `cordons` block with all it held.
pub fn write(raw: &str, old: &Cordons, new: &Cordons, nl: &str) -> String {
    // the block's own line ends, whatever the rest of the file has
    let nl = if raw.contains("\r\n") { "\r\n" } else if raw.contains('\n') { "\n" } else { nl };
    let top = parse_nodes(raw);
    let line_start = |p: usize| raw[..p].rfind('\n').map_or(0, |i| i + 1);
    let indent = |p: usize| {
        let s = line_start(p);
        let w = &raw[s..p];
        if w.trim().is_empty() { w.to_string() } else { String::new() }
    };
    // a block's whole lines when it has them to itself, else its own bytes
    let whole = |r: &std::ops::Range<usize>| {
        let s = line_start(r.start);
        let start = if raw[s..r.start].trim().is_empty() { s } else { r.start };
        let rest = raw[r.end..].find('\n').map_or(raw.len(), |i| r.end + i + 1);
        let end = if raw[r.end..rest].trim().is_empty() { rest } else { r.end };
        start..end
    };
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    let set = |edits: &mut Vec<(std::ops::Range<usize>, String)>, b: &Blk, key: &str, val: String| match kv_node(&b.kids, key) {
        Some(k) if k.val == val => {}
        Some(k) => edits.push((k.val_at.clone(), val)),
        None => match raw[b.open..b.close.max(b.open)].find('\n') {
            Some(i) => {
                let p = b.open + i + 1;
                edits.push((p..p, format!("{}\t\"{key}\" \"{val}\"{nl}", indent(b.at.start))));
            }
            // a block on one line takes the key on that line
            None => edits.push((b.open + 1..b.open + 1, format!(" \"{key}\" \"{val}\""))),
        },
    };
    let blk = |i: usize| match top.get(i) {
        Some(Node::Block(b)) => Some(b),
        _ => None,
    };
    let entry = |t: usize, k: usize| match blk(t).and_then(|b| b.kids.get(k)) {
        Some(Node::Block(b)) => Some(b),
        _ => None,
    };
    let modern_at: Vec<(usize, &Blk)> = top
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match n {
            Node::Block(b) if b.name.eq_ignore_ascii_case("cordons") => Some((i, b)),
            _ => None,
        })
        .collect();
    let modern: Vec<&Blk> = modern_at.iter().map(|(_, b)| *b).collect();
    // where entries go into a block: after its last line, or before its first entry
    let end_of = |m: &Blk| {
        let p = line_start(m.close);
        if raw[p..m.close].trim().is_empty() { p } else { m.close }
    };
    let start_of = |m: &Blk| {
        m.kids
            .iter()
            .find_map(|k| match k {
                Node::Block(c) if c.name.eq_ignore_ascii_case("cordon") => Some(whole(&c.at).start),
                _ => None,
            })
            .unwrap_or_else(|| end_of(m))
    };
    let mut moved: Vec<(usize, String)> = Vec::new();
    let mut gone_legacy: Vec<usize> = Vec::new();
    for o in &old.list {
        let Some(src) = o.src else { continue };
        let n = new.list.iter().find(|n| n.src == Some(src));
        match (src, n) {
            (Src::Entry(t, k), None) => {
                if let Some(b) = entry(t, k) {
                    edits.push((whole(&b.at), String::new()));
                }
            }
            (Src::Entry(t, k), Some(n)) => {
                let Some(b) = entry(t, k) else { continue };
                if n.name != o.name {
                    set(&mut edits, b, "name", n.name.clone());
                }
                if n.active != o.active {
                    set(&mut edits, b, "active", (n.active as u8).to_string());
                }
                for (j, bn) in box_nodes(b).into_iter().enumerate() {
                    if let (Some(a), Some(z)) = (o.boxes.get(j), n.boxes.get(j)) {
                        if a != z {
                            set(&mut edits, bn, "mins", v3(z.lo));
                            set(&mut edits, bn, "maxs", v3(z.hi));
                        }
                    }
                }
            }
            (Src::Legacy(t), None) => {
                if let Some(b) = blk(t) {
                    edits.push((whole(&b.at), String::new()));
                    gone_legacy.push(t);
                }
            }
            (Src::Legacy(t), Some(n)) => {
                let Some(b) = blk(t) else { continue };
                // beside a cordons block its switch is the area's own; alone it is the main switch
                if n.name == o.name && n.boxes.len() == 1 && (n.active || !modern.is_empty()) {
                    if n.boxes != o.boxes {
                        set(&mut edits, b, "mins", v3(n.boxes[0].lo));
                        set(&mut edits, b, "maxs", v3(n.boxes[0].hi));
                    }
                    if !modern.is_empty() && n.active != o.active {
                        set(&mut edits, b, "active", (n.active as u8).to_string());
                    }
                    continue;
                }
                // what else the old block held goes along: its comments, keys and blocks, a level deeper
                let extra = rest_of(raw, b, |n| matches!(n, Node::Kv(k) if ["mins", "maxs", "active"].iter().any(|w| k.key.eq_ignore_ascii_case(w))));
                // into the block before it, else at the start of the one after: the areas keep their order
                match modern_at.iter().rev().find(|(i, _)| *i < t).map(|(_, m)| (*m, false)).or_else(|| modern_at.first().map(|(_, m)| (*m, true))) {
                    Some((m, first)) => {
                        let p = if first { start_of(m) } else { end_of(m) };
                        edits.push((p..p, render_entry(n, &format!("{}\t", indent(m.at.start)), nl, &extra)));
                        edits.push((whole(&b.at), String::new()));
                    }
                    None => moved.push((t, render_entry(n, "\t", nl, &extra))),
                }
                gone_legacy.push(t);
            }
        }
    }
    // the main switch: every block that holds one says the same
    if old.active != new.active {
        let v = (new.active as u8).to_string();
        for b in &modern {
            set(&mut edits, b, "active", v.clone());
        }
        for (t, n) in top.iter().enumerate().filter(|_| modern.is_empty()) {
            if let Node::Block(b) = n {
                if b.name.eq_ignore_ascii_case("cordon") && !gone_legacy.contains(&t) && boxed(&b.kids).is_some() {
                    set(&mut edits, b, "active", v.clone());
                }
            }
        }
    }
    // new areas come last, as the list has them: at the end of the last block
    let ind = modern.last().map_or("\t".to_string(), |m| format!("{}\t", indent(m.at.start)));
    let mut added: String = moved.iter().map(|(_, s)| s.as_str()).collect();
    for n in new.list.iter().filter(|n| n.src.is_none()) {
        added += &render_entry(n, &ind, nl, "");
    }
    if !added.is_empty() {
        if let Some(m) = modern.last() {
            let p = end_of(m);
            edits.push((p..p, added));
        } else {
            let head = format!("cordons{nl}{{{nl}\t\"active\" \"{}\"{nl}{added}}}{nl}", new.active as u8);
            // in place of the old block that moved into it, else after the rest
            match moved.first().and_then(|(t, _)| blk(*t)) {
                Some(b) => {
                    let r = whole(&b.at);
                    if let Some(e) = edits.iter_mut().find(|e| e.0 == r) {
                        e.1 = head;
                    } else {
                        edits.push((r, head));
                    }
                }
                None => {
                    let sep = if raw.is_empty() || raw.ends_with('\n') { "" } else { nl };
                    edits.push((raw.len()..raw.len(), format!("{sep}{head}")));
                }
            }
        }
    }
    for (t, _) in &moved {
        if let Some(b) = blk(*t) {
            let r = whole(&b.at);
            if !edits.iter().any(|e| e.0 == r) {
                edits.push((r, String::new()));
            }
        }
    }
    // from the end, so the spans before stay right; at one point a replacement goes first (an insert must not
    // land inside it), and inserts keep the order they were made in
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by(|a, b| edits[*b].0.start.cmp(&edits[*a].0.start).then(edits[*a].0.is_empty().cmp(&edits[*b].0.is_empty())).then(b.cmp(a)));
    let mut out = raw.to_string();
    for i in order {
        let (r, s) = &edits[i];
        out.replace_range(r.clone(), s);
    }
    out
}

/// The line end the blocks use, `nl` when they have none.
fn block_nl<'a>(raw: &str, nl: &'a str) -> &'a str {
    if raw.contains("\r\n") { "\r\n" } else if raw.contains('\n') { "\n" } else { nl }
}

/// Where the line holding `p` starts.
fn line_start(raw: &str, p: usize) -> usize {
    raw[..p].rfind('\n').map_or(0, |i| i + 1)
}

/// A span's whole lines when it has them to itself, else its own bytes.
fn whole(raw: &str, r: &std::ops::Range<usize>) -> std::ops::Range<usize> {
    let s = line_start(raw, r.start);
    let start = if raw[s..r.start].trim().is_empty() { s } else { r.start };
    let rest = raw[r.end..].find('\n').map_or(raw.len(), |i| r.end + i + 1);
    let end = if raw[r.end..rest].trim().is_empty() { rest } else { r.end };
    start..end
}

/// What block `b` holds besides its children that `drop` picks: comments, keys and blocks as written, one
/// tab deeper, for an entry written anew.
fn rest_of(raw: &str, b: &Blk, drop: impl Fn(&Node) -> bool) -> String {
    let inner = b.open + 1..b.close.max(b.open + 1);
    let one_line = !raw[inner.clone()].contains('\n');
    let from = raw[inner.clone()].find('\n').map_or(inner.start, |i| inner.start + i + 1);
    let to = if one_line { inner.end } else { line_start(raw, b.close).max(from) };
    let mut cut: Vec<std::ops::Range<usize>> = b
        .kids
        .iter()
        .filter(|n| drop(n))
        .map(|n| match n {
            Node::Kv(k) => whole(raw, &k.at),
            Node::Block(x) => whole(raw, &x.at),
        })
        .collect();
    cut.sort_by_key(|r| r.start);
    let mut extra = String::new();
    let mut p = from;
    for r in &cut {
        if r.start < p || r.end > to {
            continue;
        }
        extra += &raw[p..r.start];
        p = r.end;
    }
    extra += &raw[p..to];
    if one_line {
        extra = if extra.trim().is_empty() { String::new() } else { format!("{}\n", extra.trim()) };
    }
    extra.split_inclusive('\n').map(|l| if l.trim().is_empty() { l.to_string() } else { format!("\t{l}") }).collect()
}

/// The areas `new` written anew, with all else the file's blocks held carried over: the main block's own
/// comments, keys and blocks (entries without a box among them), and each entry's and box's. Each of the
/// file's blocks ([`crate::doc::CORDON_SEP`] between them) stays one, with the areas that came from it; new
/// ones go into the last. For when [`write`] cannot change the text in place.
fn render_keeping(raw: &str, new: &Cordons, nl: &str) -> String {
    let nl = block_nl(raw, nl);
    let top = parse_nodes(raw);
    let seps: Vec<usize> = raw.match_indices(crate::doc::CORDON_SEP).map(|(i, _)| i).collect();
    let part_of = |p: usize| seps.iter().filter(|s| **s < p).count();
    let n = seps.len() + 1;
    let at = |t: usize| match top.get(t) {
        Some(Node::Block(b)) => Some(b),
        _ => None,
    };
    let mut head: Vec<Option<String>> = vec![None; n];
    for x in &top {
        if let Node::Block(b) = x {
            if b.name.eq_ignore_ascii_case("cordons") {
                let e: String = rest_of(raw, b, |n| matches!(n, Node::Kv(k) if k.key.eq_ignore_ascii_case("active")) || matches!(n, Node::Block(c) if c.name.eq_ignore_ascii_case("cordon") && !box_nodes(c).is_empty()))
                    .split_inclusive('\n')
                    .map(|l| l.strip_prefix('\t').unwrap_or(l))
                    .collect();
                head[part_of(b.at.start)].get_or_insert_with(String::new).push_str(&e);
            }
        }
    }
    let last = head.iter().rposition(Option::is_some).unwrap_or(n - 1);
    let mut body = vec![String::new(); n];
    let known = |n: &Node| match n {
        Node::Kv(x) => ["name", "active", "mins", "maxs"].iter().any(|w| x.key.eq_ignore_ascii_case(w)),
        Node::Block(x) => x.name.eq_ignore_ascii_case("box") && boxed(&x.kids).is_some(),
    };
    let fix = |t: String| t.replace("\r\n", "\n").replace('\n', nl);
    for k in &new.list {
        let (entry, part) = match k.src {
            Some(Src::Entry(t, i)) => (
                at(t).and_then(|b| b.kids.get(i)).and_then(|c| match c {
                    Node::Block(c) => Some((c, false)),
                    _ => None,
                }),
                at(t).map(|b| part_of(b.at.start)),
            ),
            Some(Src::Legacy(t)) => (at(t).map(|b| (b, true)), at(t).map(|b| part_of(b.at.start))),
            None => (None, None),
        };
        let extra = entry.map_or(String::new(), |(c, legacy)| {
            let e = rest_of(raw, c, known);
            if legacy { e } else { e.split_inclusive('\n').map(|l| l.strip_prefix('\t').unwrap_or(l)).collect() }
        });
        // a box's own extras, kept with the box of the same place
        let in_box: Vec<String> = entry
            .filter(|(_, legacy)| !legacy)
            .map(|(c, _)| box_nodes(c).into_iter().filter(|b| !std::ptr::eq(*b, c)).map(|b| fix(rest_of(raw, b, known).split_inclusive('\n').map(|l| l.strip_prefix('\t').unwrap_or(l)).collect())).collect())
            .unwrap_or_default();
        body[part.unwrap_or(last).min(n - 1)] += &render_entry_with(k, "\t", nl, &fix(extra), &in_box);
    }
    (0..n)
        .map(|j| match (&head[j], body[j].is_empty()) {
            (None, true) => String::new(),
            (h, _) => format!("cordons{nl}{{{nl}\t\"active\" \"{}\"{nl}{}{}}}{nl}", new.active as u8, fix(h.clone().unwrap_or_default()), body[j]),
        })
        .collect::<Vec<_>>()
        .join(crate::doc::CORDON_SEP)
}

/// Whether `out` lost anything `raw` held besides the areas themselves: every other line is still in it.
fn lost_lines(raw: &str, out: &str) -> bool {
    let own = |l: &str| {
        let t = l.trim().trim_matches('\u{0}').trim();
        t.is_empty() || matches!(t.to_ascii_lowercase().as_str(), "{" | "}" | "cordons" | "cordon" | "box") || ["\"name\"", "\"active\"", "\"mins\"", "\"maxs\""].iter().any(|k| t.to_ascii_lowercase().starts_with(k))
    };
    let have: std::collections::HashSet<&str> = out.lines().map(str::trim).collect();
    raw.lines().filter(|l| !own(l)).any(|l| !have.contains(l.trim()))
}

/// A name the file can hold: VMF strings have no escapes.
fn clean_name(s: &str) -> String {
    let t: String = s.chars().filter(|c| *c != '"' && !c.is_control()).collect();
    t.trim().chars().take(40).collect()
}

// ------------------------------------------------------------------------------------------ the editor

/// A handle of a box: a face (axis, +1 or -1) or the middle of its footprint to move it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Face(usize, i8),
    Move,
}

/// A handle of box `b` of area `c`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GripAt {
    pub c: usize,
    pub b: usize,
    pub g: Grip,
}

#[derive(Clone, Debug)]
enum Drag {
    /// A new area from this ground point.
    New { a: Vec3 },
    Grip { h: GripAt, start: Vec2, was: Bx },
}

/// The box being drawn or dragged, before it is let go: of area and box `at`, or a new one.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub at: Option<(usize, usize)>,
    pub b: Bx,
}

impl CordonUi {
    /// A drag of an area or one being drawn is dropped, nothing written.
    pub fn let_go(&mut self) {
        self.drag = None;
        self.draft = None;
    }
}

#[derive(Resource, Default)]
pub struct CordonUi {
    /// Drawing and changing areas is on: the view draws and drags them instead of selecting.
    pub edit: bool,
    pub c: Cordons,
    key: Option<(u64, u64, u64)>,
    drag: Option<Drag>,
    pub hover: Option<GripAt>,
    pub draft: Option<Draft>,
    /// Handles on screen this frame, window pixels.
    pub pts: Vec<(GripAt, Vec2)>,
    /// Source height the side handles stand at, per area and box: the ground under the box.
    pub ground: Vec<Vec<f32>>,
    /// What the view dims around now, to write the buffer only when it changes.
    dimmed: Option<Vec<[f32; 6]>>,
    /// More switched-on boxes than [`DIM_MAX`]: the view dims around the first of them only.
    pub dim_over: bool,
    /// The area chosen in the view or the list.
    pub chosen: Option<usize>,
    /// The last click was on an area (a handle, its row): Delete takes the chosen area. Something selected on
    /// the map after that gives Delete back to the map.
    pub focus: bool,
    /// What was selected on the map when last looked: a change to something selected takes the focus.
    sel_seen: (usize, u64),
}

/// Area edits from the panel, the view and the control port.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct CordonReq {
    /// info, add, set, on, off, area, rename, remove, clear, show, choose, edit
    pub op: String,
    /// Which area (from 0); `set` without it changes the first and adds one when there is none.
    #[serde(default)]
    pub index: Option<usize>,
    /// Which box of the area (from 0).
    #[serde(default, rename = "box")]
    pub bx: Option<usize>,
    #[serde(default)]
    pub lo: Option<[f32; 3]>,
    #[serde(default)]
    pub hi: Option<[f32; 3]>,
    #[serde(default)]
    pub on: Option<bool>,
    #[serde(default)]
    pub name: Option<String>,
}

pub fn add(app: &mut App) {
    app.init_resource::<CordonUi>().add_systems(Startup, placeholder).add_systems(Update, (follow, gizmos).chain());
}

fn placeholder(mut bufs: ResMut<Assets<ShaderBuffer>>) {
    let _ = bufs.insert(DIM.id(), ShaderBuffer::new(&[0u8; 16], RenderAssetUsages::RENDER_WORLD));
}

/// Rereads the areas when the map or its text changed, and what the view dims.
fn follow(world: &mut World) {
    let key = world.get_resource::<Editor>().map(|ed| (ed.doc.epoch, ed.doc.opened, ed.doc.cordons_rev()));
    let Some(key) = key else {
        let u = world.resource::<CordonUi>();
        if u.key.is_some() || u.edit {
            *world.resource_mut::<CordonUi>() = CordonUi::default();
        }
        dim(world, Vec::new());
        return;
    };
    if world.resource::<CordonUi>().key != Some(key) {
        let c = world.resource::<Editor>().doc.cordons_text().map(|t| parse(&t)).unwrap_or_default();
        refresh(&mut world.resource_mut::<CordonUi>(), key, c);
        let g = grounds(world);
        world.resource_mut::<CordonUi>().ground = g;
    }
    let boxes = world.resource::<CordonUi>().c.build_boxes();
    dim(world, boxes);
    // the keys table and Delete: the key handler sees only the interface's state
    let ids = &world.resource::<crate::editor::Selection>().ids;
    let blocks = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.clone()).unwrap_or_default();
    let sel = (ids.len() + blocks.len(), ids.iter().chain(blocks.iter()).fold(0u64, |h, id| h.rotate_left(7) ^ id));
    if world.resource::<CordonUi>().sel_seen != sel {
        let mut u = world.resource_mut::<CordonUi>();
        u.sel_seen = sel;
        if sel.0 > 0 {
            u.focus = false;
        }
    }
    let tool = {
        let u = world.resource::<CordonUi>();
        u.edit.then(|| u.chosen.filter(|_| u.focus).and_then(|i| u.c.list.get(i).map(|k| (i, k.name.clone()))))
    };
    if let Some(mut ui) = world.get_resource_mut::<crate::ui::UiState>() {
        if ui.area_tool != tool {
            ui.area_tool = tool.clone();
        }
        if std::mem::take(&mut ui.area_delete) {
            if let Some(Some((i, _))) = tool {
                push(world, CordonReq { op: "remove".into(), index: Some(i), ..Default::default() });
            }
        }
    }
}

/// The areas read anew under the interface: `key` is the map, its opening and the areas' revision.
fn refresh(u: &mut CordonUi, key: (u64, u64, u64), c: Cordons) {
    // another map: nothing of the last one's editing carries over (a save keeps the opening)
    if u.key.map(|k| k.1) != Some(key.1) {
        u.drag = None;
        u.draft = None;
        u.edit = false;
    } else {
        // an undo or redo under a held handle: what it holds is gone or elsewhere now
        u.drag = None;
        u.draft = None;
    }
    u.chosen = u.chosen.filter(|i| *i < c.list.len());
    u.key = Some(key);
    u.c = c;
}

/// Writes the boxes the map material dims around, when they changed.
fn dim(world: &mut World, mut boxes: Vec<[f32; 6]>) {
    let over = boxes.len() > DIM_MAX;
    boxes.truncate(DIM_MAX);
    if world.resource::<CordonUi>().dim_over != over {
        world.resource_mut::<CordonUi>().dim_over = over;
    }
    if world.resource::<CordonUi>().dimmed.as_ref().map_or(boxes.is_empty(), |d| *d == boxes) {
        return;
    }
    let mut v = vec![boxes.len() as f32, 0.0, 0.0, 0.0];
    for b in &boxes {
        let (p, q) = (crate::scene::to_bevy32([b[0], b[1], b[2]]), crate::scene::to_bevy32([b[3], b[4], b[5]]));
        v.extend([p[0].min(q[0]), p[1].min(q[1]), p[2].min(q[2]), 0.0, p[0].max(q[0]), p[1].max(q[1]), p[2].max(q[2]), 0.0]);
    }
    let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    let _ = world.resource_mut::<Assets<ShaderBuffer>>().insert(DIM.id(), ShaderBuffer::new(&bytes, RenderAssetUsages::RENDER_WORLD));
    crate::lit::touch_materials(world);
    world.resource_mut::<CordonUi>().dimmed = Some(boxes);
}

/// The ground under the middle of a box, Source height inside it; its floor when there is none.
fn ground_of(world: &World, b: &Bx) -> f32 {
    let o = crate::scene::to_bevy32([(b.lo[0] + b.hi[0]) / 2.0, (b.lo[1] + b.hi[1]) / 2.0, b.hi[2]]);
    let skip = std::collections::HashSet::new();
    crate::ground::surface_at(world, o[0], o[2], o[1], 64.0, &skip).map_or(b.lo[2], |s| s.y).clamp(b.lo[2], b.hi[2])
}

fn grounds(world: &World) -> Vec<Vec<f32>> {
    let u = world.resource::<CordonUi>();
    u.c.list.iter().map(|c| c.boxes.iter().map(|b| ground_of(world, b)).collect()).collect()
}

/// The heights a new area spans: the whole map, from under its lowest block to over its highest.
fn map_heights(world: &World, ground: f32) -> (f32, f32) {
    match crate::overview(world) {
        Some((lo, hi)) => ((lo[2].min(ground) - 64.0).max(-LIMIT), (hi[2].max(ground) + 512.0).min(LIMIT)),
        None => ((ground - 256.0).max(-LIMIT), (ground + 1024.0).min(LIMIT)),
    }
}

fn corners(lo: [f32; 3], hi: [f32; 3]) -> [Vec3; 8] {
    let mut out = [Vec3::ZERO; 8];
    for (i, o) in out.iter_mut().enumerate() {
        let p = [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        *o = Vec3::from_array(crate::scene::to_bevy32(p));
    }
    out
}

fn gizmos(u: Res<CordonUi>, mut g: Gizmos) {
    let draw = |g: &mut Gizmos, b: &Bx, ground: Option<f32>, col: Color| {
        let p = corners(b.lo, b.hi);
        for (a, z) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
            g.line(p[a], p[z], col);
        }
        // the footprint on the ground: a box as tall as the map shows mostly as its outline there
        if let Some(z) = ground {
            let q = corners([b.lo[0], b.lo[1], z + 4.0], [b.hi[0], b.hi[1], z + 4.0]);
            for (a, c) in [(0, 1), (1, 3), (3, 2), (2, 0)] {
                g.line(q[a], q[c], col);
            }
        }
    };
    let skip = u.draft.as_ref().and_then(|d| d.at);
    for (ci, c) in u.c.list.iter().enumerate() {
        let col = if u.c.active && c.active { Color::srgb(0.95, 0.55, 0.2) } else { Color::srgba(0.75, 0.75, 0.75, 0.6) };
        for (bi, b) in c.boxes.iter().enumerate() {
            if skip == Some((ci, bi)) {
                continue;
            }
            draw(&mut g, b, u.ground.get(ci).and_then(|v| v.get(bi)).copied(), col);
        }
    }
    if let Some(d) = &u.draft {
        let gz = d.at.and_then(|(c, b)| u.ground.get(c).and_then(|v| v.get(b)).copied()).unwrap_or(d.b.lo[2]);
        draw(&mut g, &d.b, Some(gz.clamp(d.b.lo[2], d.b.hi[2])), Color::srgb(1.0, 0.8, 0.3));
    }
}

/// Where the handles of a box are, Source units: the sides and the move handle on the ground under it,
/// the top and the bottom over and under its middle.
fn grips(b: &Bx, ground: f32) -> Vec<(Grip, [f32; 3])> {
    let mid = [(b.lo[0] + b.hi[0]) / 2.0, (b.lo[1] + b.hi[1]) / 2.0, ground];
    let mut out = vec![(Grip::Move, mid)];
    for k in 0..3 {
        for s in [-1i8, 1] {
            let mut p = mid;
            p[k] = if s < 0 { b.lo[k] } else { b.hi[k] };
            out.push((Grip::Face(k, s), p));
        }
    }
    out
}

fn to_screen(world: &mut World, p: [f32; 3]) -> Option<Vec2> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    cam.world_to_viewport(gt, Vec3::from_array(crate::scene::to_bevy32(p))).ok()
}

fn push(world: &mut World, req: CordonReq) {
    world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::Cordon(req));
}

/// One frame of the view while drawing areas is on. True when it took the mouse.
pub fn input(world: &mut World, pointer: Option<Vec2>, hit: Option<Vec3>, pressed: bool, down: bool, released: bool, esc: bool) -> bool {
    if !world.resource::<CordonUi>().edit {
        world.resource_mut::<CordonUi>().pts.clear();
        return false;
    }
    let g = grounds(world);
    world.resource_mut::<CordonUi>().ground = g;
    let pts = grip_points(world);
    world.resource_mut::<CordonUi>().pts = pts.clone();
    if esc {
        let mut u = world.resource_mut::<CordonUi>();
        // Esc while drawing or dragging drops that; Esc again ends drawing
        if u.drag.take().is_none() {
            u.edit = false;
        }
        u.draft = None;
        return true;
    }
    // the handle under the pointer; the move handle wins where handles fall on one point
    let mut hover = None;
    if let Some(p) = pointer {
        // handles are drawn GRIP points wide, the pointer is in window pixels
        let zoom = world.get_resource::<crate::ui::UiState>().map_or(1.0, |u| u.zoom.max(0.1));
        let mut best = GRIP * 1.6 * zoom;
        for (h, at) in &pts {
            let d = at.distance(p);
            if d < best - 0.5 {
                best = d;
                hover = Some(*h);
            }
        }
    }
    let drag = world.resource::<CordonUi>().drag.clone();
    if drag.is_none() {
        world.resource_mut::<CordonUi>().hover = hover;
    }
    match drag {
        None if pressed => {
            let d = match (hover, hit) {
                (Some(h), _) => {
                    let mut u = world.resource_mut::<CordonUi>();
                    u.chosen = Some(h.c);
                    u.focus = true;
                    let was = world.resource::<CordonUi>().c.list.get(h.c).and_then(|c| c.boxes.get(h.b)).copied();
                    was.map(|was| Drag::Grip { h, start: pointer.unwrap_or_default(), was })
                }
                (None, Some(h)) => Some(Drag::New { a: h }),
                _ => None,
            };
            world.resource_mut::<CordonUi>().drag = d;
        }
        Some(Drag::New { a }) => {
            let b = hit.unwrap_or(a);
            let (sa, sb) = (crate::scene::to_source(a), crate::scene::to_source(b));
            let ground = sa[2].max(sb[2]);
            let (z0, z1) = map_heights(world, ground);
            let bx = Bx { lo: [sa[0].min(sb[0]).round(), sa[1].min(sb[1]).round(), z0.round()], hi: [sa[0].max(sb[0]).round(), sa[1].max(sb[1]).round(), z1.round()] };
            let big = bx.hi[0] - bx.lo[0] >= MIN_SIDE && bx.hi[1] - bx.lo[1] >= MIN_SIDE;
            world.resource_mut::<CordonUi>().draft = big.then_some(Draft { at: None, b: bx });
            if released || !down {
                let mut u = world.resource_mut::<CordonUi>();
                u.drag = None;
                u.draft = None;
                if big {
                    push(world, CordonReq { op: "add".into(), lo: Some(bx.lo), hi: Some(bx.hi), ..Default::default() });
                }
            }
        }
        Some(Drag::Grip { h, start, was }) => {
            let set = |world: &mut World, b: Bx| {
                let op = if h.g == Grip::Move { "move" } else { "set" };
                push(world, CordonReq { op: op.into(), index: Some(h.c), bx: Some(h.b), lo: Some(b.lo), hi: Some(b.hi), ..Default::default() });
            };
            let Some(p) = pointer else {
                // let go over the panels: the drag ends where the box last was
                if released || !down {
                    let mut u = world.resource_mut::<CordonUi>();
                    u.drag = None;
                    if let Some(d) = u.draft.take().filter(|d| d.b != was) {
                        set(world, d.b);
                    }
                }
                return true;
            };
            let mut c = was;
            // a click on a handle only chooses its area: the box stays until the mouse really moves
            let moved = (p - start).length() >= 3.0;
            match h.g {
                _ if !moved => {}
                Grip::Face(k, s) => {
                    // along the face's axis as it shows on screen, by how far the mouse went along it
                    let ground = world.resource::<CordonUi>().ground.get(h.c).and_then(|v| v.get(h.b)).copied().unwrap_or(was.lo[2]);
                    let mut mid = [(was.lo[0] + was.hi[0]) / 2.0, (was.lo[1] + was.hi[1]) / 2.0, ground];
                    mid[k] = if s < 0 { was.lo[k] } else { was.hi[k] };
                    let mut far = mid;
                    far[k] += 64.0;
                    if let (Some(a), Some(b)) = (to_screen(world, mid), to_screen(world, far)) {
                        let ax = b - a;
                        let units = (p - start).dot(ax) / ax.length_squared().max(1e-3) * 64.0;
                        let v = units.round();
                        if s < 0 {
                            c.lo[k] = (was.lo[k] + v).clamp(-LIMIT, was.hi[k] - MIN_SIDE);
                        } else {
                            c.hi[k] = (was.hi[k] + v).clamp(was.lo[k] + MIN_SIDE, LIMIT);
                        }
                    }
                }
                Grip::Move => {
                    if let Some(hp) = hit {
                        c = move_to(was, crate::scene::to_source(hp));
                    }
                }
            }
            world.resource_mut::<CordonUi>().draft = Some(Draft { at: Some((h.c, h.b)), b: c });
            if released || !down {
                let mut u = world.resource_mut::<CordonUi>();
                u.drag = None;
                u.draft = None;
                if c != was {
                    set(world, c);
                }
            }
        }
        None => {}
    }
    true
}

/// Box `was` moved so its footprint's middle is under `s`, its size and height as they were.
fn move_to(was: Bx, s: [f32; 3]) -> Bx {
    let mut c = was;
    for k in 0..2 {
        // against the edge it stops, the size stays
        let size = was.hi[k] - was.lo[k];
        c.lo[k] = (s[k] - size / 2.0).round().min(LIMIT - size).max(-LIMIT);
        c.hi[k] = c.lo[k] + size;
    }
    c
}

/// The handles over the 3D view while drawing areas is on.
pub fn overlay(ctx: &egui::Context, u: &CordonUi, view: egui::Rect, zoom: f32) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cordon_grips")));
    let moves: Vec<egui::Pos2> = u.pts.iter().filter(|(h, _)| h.g == Grip::Move).map(|(_, p)| egui::pos2(p.x / zoom, p.y / zoom)).collect();
    for (h, p) in &u.pts {
        let c = egui::pos2(p.x / zoom, p.y / zoom);
        if !view.contains(c) {
            continue;
        }
        // seen from straight above the top and bottom handles sit under the move handle
        if matches!(h.g, Grip::Face(2, _)) && moves.iter().any(|m| m.distance(c) < GRIP * 2.0) {
            continue;
        }
        let r = egui::Rect::from_center_size(c, egui::vec2(GRIP * 2.0, GRIP * 2.0));
        let on = u.hover == Some(*h);
        let fill = if on { crate::ui::theme::ACCENT } else { egui::Color32::from_rgb(240, 150, 60) };
        let stroke = egui::Stroke::new(1.5, egui::Color32::BLACK);
        match h.g {
            Grip::Move => {
                painter.circle(c, GRIP, fill, stroke);
            }
            Grip::Face(2, s) => {
                // top and bottom: a triangle pointing the way the side moves
                let d = if s > 0 { -1.0 } else { 1.0 } * GRIP;
                painter.add(egui::Shape::convex_polygon(vec![c + egui::vec2(0.0, d), c + egui::vec2(GRIP, -d), c + egui::vec2(-GRIP, -d)], fill, stroke));
            }
            Grip::Face(..) => {
                painter.rect(r, 2.0, fill, stroke, egui::StrokeKind::Inside);
            }
        }
        crate::ui::theme::mark(ctx, format!("cordon:grip:{}:{}:{}", h.c, h.b, grip_code(h.g)), r);
    }
    // what the handle under the pointer does, over it
    let Some((h, p)) = u.hover.and_then(|h| u.pts.iter().find(|(x, _)| *x == h)).copied() else { return };
    let c = egui::pos2(p.x / zoom, p.y / zoom);
    if !view.contains(c) {
        return;
    }
    let name = u.c.list.get(h.c).map_or("", |k| k.name.as_str());
    let txt = grip_tip(h.g, name);
    let g = painter.layout(txt, egui::FontId::proportional(13.0), egui::Color32::WHITE, 320.0);
    let rr = egui::Rect::from_min_size(c + egui::vec2(-g.size().x / 2.0 - 6.0, -GRIP - 12.0 - g.size().y), g.size() + egui::vec2(12.0, 8.0));
    let rr = rr.translate(egui::vec2((view.left() + 4.0 - rr.left()).max(0.0) + (view.right() - 4.0 - rr.right()).min(0.0), (view.top() + 4.0 - rr.top()).max(0.0)));
    crate::ui::theme::over_view_box(&painter, rr, 4.0);
    painter.galley(rr.min + egui::vec2(6.0, 4.0), g, egui::Color32::WHITE);
    crate::ui::theme::mark(ctx, "cordon:tip", rr);
}

/// «<head>: «A», «B».» for a few names; for many, how many and the first of them, so the line stays short.
pub fn say_names(head: &str, names: &[&str]) -> String {
    let q = |n: &[&str]| n.iter().map(|n| format!("«{n}»")).collect::<Vec<_>>().join(", ");
    if names.len() <= 4 { format!("{head}: {}.", q(names)) } else { format!("{head}: {} и ещё {} — всего {}.", q(&names[..3]), names.len() - 3, names.len()) }
}

/// What dragging a handle does, as one sentence.
pub fn grip_tip(g: Grip, name: &str) -> String {
    match g {
        Grip::Move => format!("Тяните, чтобы передвинуть область «{name}»."),
        Grip::Face(2, s) => format!("Тяните, чтобы поднять или опустить {} области «{name}».", if s > 0 { "верх" } else { "низ" }),
        Grip::Face(..) => format!("Тяните, чтобы раздвинуть или сузить область «{name}»."),
    }
}

pub fn grip_code(g: Grip) -> String {
    match g {
        Grip::Face(k, s) => format!("{}{}", ["x", "y", "z"].get(k).copied().unwrap_or("?"), if s < 0 { "-" } else { "+" }),
        Grip::Move => "move".into(),
    }
}

/// Screen points of the handles of every box, the one being dragged where it is now.
pub fn grip_points(world: &mut World) -> Vec<(GripAt, Vec2)> {
    if !world.resource::<CordonUi>().edit {
        return Vec::new();
    }
    let boxes: Vec<(usize, usize, Bx, f32)> = {
        let u = world.resource::<CordonUi>();
        let mut v = Vec::new();
        for (ci, c) in u.c.list.iter().enumerate() {
            for (bi, b) in c.boxes.iter().enumerate() {
                let b = u.draft.as_ref().filter(|d| d.at == Some((ci, bi))).map_or(*b, |d| d.b);
                let g = u.ground.get(ci).and_then(|v| v.get(bi)).copied().unwrap_or(b.lo[2]).clamp(b.lo[2], b.hi[2]);
                v.push((ci, bi, b, g));
            }
        }
        v
    };
    let mut out = Vec::new();
    for (c, b, bx, g) in boxes {
        for (grip, p) in grips(&bx, g) {
            if let Some(s) = to_screen(world, p) {
                out.push((GripAt { c, b, g: grip }, s));
            }
        }
    }
    out
}

pub fn json(u: &CordonUi) -> Value {
    let bj = |b: &Bx| json!({"lo": b.lo, "hi": b.hi});
    json!({
        "edit": u.edit, "active": u.c.active,
        "hover": u.hover.map(|h| format!("{}:{}:{}", h.c, h.b, grip_code(h.g))),
        "tip": u.hover.map(|h| grip_tip(h.g, u.c.list.get(h.c).map_or("", |k| k.name.as_str()))),
        "chosen": u.chosen, "dim_over": u.dim_over,
        "list": u.c.list.iter().map(|c| json!({
            "name": c.name, "active": c.active, "fitted": c.fitted,
            // the first box, as before areas had several
            "lo": c.boxes.first().map(|b| b.lo), "hi": c.boxes.first().map(|b| b.hi),
            "boxes": c.boxes.iter().map(bj).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "draft": u.draft.as_ref().map(|d| bj(&d.b)),
        "build_box": u.c.build_box().map(|(a, b)| [a, b]),
        "build_boxes": u.c.build_boxes(),
    })
}

/// Writes `c` into the doc as one undo step, changing only what changed in the file's text; the areas as
/// they now read, with where each stands.
/// The cordon blocks' text for the areas `c`, from the text `before` (None: the map has none); true when
/// lines of it the editor does not know could not be kept. A map that had no block gets none back.
fn text_for(before: Option<&str>, c: &Cordons, had_block: bool, nl: &str) -> (Option<String>, bool) {
    if c.list.is_empty() && !c.active && !had_block {
        return (None, false);
    }
    let Some(raw) = before else { return (Some(render(c, nl)), false) };
    let t = write(raw, &parse(raw), c, nl);
    if same(&parse(&t), c) {
        return (Some(t), false);
    }
    crate::wlog!("области сборки: правка по месту не сошлась, блок записан заново с тем, что в нём было");
    let k = render_keeping(raw, c, nl);
    if same(&parse(&k), c) {
        let lost = lost_lines(raw, &k);
        return (Some(k), lost);
    }
    (Some(render(c, nl)), true)
}

fn commit(world: &mut World, label: &str, c: Cordons) -> Result<Cordons, String> {
    let mut ed = world.resource_mut::<Editor>();
    let before = ed.doc.cordons_text();
    let nl = ed.doc.line_break();
    let (text, lost) = text_for(before.as_deref(), &c, ed.doc.has_cordons_block(), nl);
    ed.doc.set_cordons(text);
    let after = ed.doc.cordons_text();
    if lost {
        crate::ui::toast(world, &crate::cmds::fill("Блок областей сборки записан заново: часть его строк, которые редактор не понял, в файл не попала. {key:edit.undo} вернёт как было."));
    }
    let mut ed = world.resource_mut::<Editor>();
    let now = after.as_deref().map(parse).unwrap_or_default();
    if before == after {
        return Ok(now);
    }
    ed.revision += 1;
    let mut h = world.resource_mut::<crate::editor::History>();
    h.redo.clear();
    h.branch += 1;
    h.undo.push(crate::editor::Group { label: label.to_string(), cordons: Some((before, after)), ..Default::default() });
    Ok(now)
}

fn area_mut<'a>(c: &'a mut Cordons, req: &CordonReq) -> Result<&'a mut Cordon, String> {
    let i = req.index.ok_or("give index")?;
    let n = c.list.len();
    c.list.get_mut(i).ok_or_else(|| format!("no area {i} (there are {n})"))
}

/// Shows the box whole from above at a slant, as a map is shown when it opens.
fn show(world: &mut World, b: Bx, ground: f32) -> Result<(), String> {
    // a box as tall as the map would put the camera far up: frame the part around the ground
    let lo = [b.lo[0], b.lo[1], (ground - 64.0).max(b.lo[2])];
    let hi = [b.hi[0], b.hi[1], (ground + 384.0).min(b.hi[2])];
    let (p, a) = crate::frame_overview(world, lo, hi).ok_or("no camera")?;
    crate::actions::set_camera(world, p, a).map(|_| ())
}

/// The action: one change of the areas at a time, each an undo step.
pub fn op(world: &mut World, req: CordonReq) -> Result<Value, String> {
    let mut c = world.resource::<CordonUi>().c.clone();
    let label: String;
    match req.op.as_str() {
        "info" => return Ok(json(world.resource::<CordonUi>())),
        "edit" => {
            let on = req.on.unwrap_or(!world.resource::<CordonUi>().edit);
            let mut u = world.resource_mut::<CordonUi>();
            u.edit = on;
            u.drag = None;
            u.draft = None;
            if !on {
                u.chosen = None;
            }
            return Ok(json(&u));
        }
        "show" => {
            let i = req.index.unwrap_or(0);
            let b = c.list.get(i).and_then(|k| k.boxes.get(req.bx.unwrap_or(0))).copied().ok_or_else(|| format!("no area {i}"))?;
            let g = ground_of(world, &b);
            show(world, b, g)?;
            let mut u = world.resource_mut::<CordonUi>();
            u.chosen = Some(i);
            u.focus = true;
            return Ok(json(world.resource::<CordonUi>()));
        }
        "choose" => {
            let i = req.index.filter(|i| *i < c.list.len());
            let mut u = world.resource_mut::<CordonUi>();
            u.chosen = i;
            u.focus = i.is_some();
            return Ok(json(world.resource::<CordonUi>()));
        }
        "add" => {
            if c.list.len() >= MAX_AREAS {
                return Err(format!("Областей уже {MAX_AREAS} — больше не нужно. Уберите лишнюю или растяните одну из них."));
            }
            let b = fit(Bx::of(req.lo.ok_or("lo")?, req.hi.ok_or("hi")?)).0;
            let name = req.name.as_deref().map(clean_name).filter(|n| !n.is_empty()).unwrap_or_else(|| c.new_name());
            label = format!("Новая область сборки «{name}»");
            c.list.push(Cordon { name, active: true, boxes: vec![b], ..Default::default() });
            c.active = true;
        }
        "set" | "move" => {
            let b = fit(Bx::of(req.lo.ok_or("lo")?, req.hi.ok_or("hi")?)).0;
            if req.index.is_none() && c.list.is_empty() {
                let name = c.new_name();
                label = format!("Новая область сборки «{name}»");
                c.list.push(Cordon { name, active: true, boxes: vec![b], ..Default::default() });
                c.active = true;
            } else {
                let r = CordonReq { index: Some(req.index.unwrap_or(0)), ..req.clone() };
                let k = area_mut(&mut c, &r)?;
                let bi = req.bx.unwrap_or(0);
                let n = k.boxes.len();
                *k.boxes.get_mut(bi).ok_or_else(|| format!("no box {bi} (there are {n})"))? = b;
                label = if req.op == "move" { format!("Переставить область «{}»", k.name) } else { format!("Размер области «{}»", k.name) };
            }
            if let Some(on) = req.on {
                c.active = on;
            }
        }
        "on" | "off" => {
            let on = req.op == "on" && req.on.unwrap_or(true);
            label = if on { "Собирать только области".into() } else { "Собирать всю карту".into() };
            c.active = on;
        }
        "area" => {
            let on = req.on.ok_or("give on")?;
            let k = area_mut(&mut c, &req)?;
            k.active = on;
            label = format!("Область «{}» {}", k.name, if on { "включена" } else { "выключена" });
            // ticking an area is asking for it to be built
            if on {
                c.active = true;
            }
        }
        "rename" => {
            let name = clean_name(req.name.as_deref().ok_or("give name")?);
            if name.is_empty() {
                return Err("empty name".into());
            }
            let k = area_mut(&mut c, &req)?;
            label = format!("Переименовать область «{}» в «{name}»", k.name);
            k.name = name;
        }
        "remove" => {
            let i = req.index.ok_or("give index")?;
            if i >= c.list.len() {
                return Err(format!("no area {i}"));
            }
            let k = c.list.remove(i);
            label = format!("Убрать область «{}»", k.name);
            if c.list.is_empty() {
                c.active = false;
            }
        }
        "clear" => {
            label = "Убрать все области сборки".into();
            c = Cordons::default();
        }
        o => return Err(format!("cordon: info, add, set, move, on, off, area, rename, remove, clear, show, choose, edit (not {o})")),
    }
    let c = commit(world, &label, c)?;
    // the list, the handles and the dimming follow in this frame, not the next
    let key = world.get_resource::<Editor>().map(|ed| (ed.doc.epoch, ed.doc.opened, ed.doc.cordons_rev()));
    {
        let mut u = world.resource_mut::<CordonUi>();
        u.chosen = match req.op.as_str() {
            "add" => c.list.len().checked_sub(1),
            "set" | "move" => Some(req.index.unwrap_or(0)),
            "remove" | "clear" => None,
            _ => u.chosen,
        }
        .filter(|i| *i < c.list.len());
        if matches!(req.op.as_str(), "add" | "set" | "move") {
            u.focus = true;
        }
        u.c = c;
        u.hover = None;
        u.key = key;
    }
    let g = grounds(world);
    world.resource_mut::<CordonUi>().ground = g;
    follow(world);
    Ok(json(world.resource::<CordonUi>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(lo: [f32; 3], hi: [f32; 3]) -> Bx {
        Bx { lo, hi }
    }

    #[test]
    fn reads_both_kinds_and_writes_hammers() {
        let new = "versioninfo\n{\n}\ncordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"yard\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(-512 -256 -64)\"\n\t\t\t\"maxs\" \"(512 256 1024)\"\n\t\t}\n\t}\n}\n";
        let c = parse(new);
        assert!(c.active);
        assert_eq!(c.list, vec![Cordon { name: "yard".into(), active: true, boxes: vec![bx([-512.0, -256.0, -64.0], [512.0, 256.0, 1024.0])], src: Some(Src::Entry(1, 1)), fitted: false }]);
        // written back the way it was read
        assert_eq!(render(&c, "\n"), new["versioninfo\n{\n}\n".len()..]);
        let old = "cordon\n{\n\t\"mins\" \"(100 200 300)\"\n\t\"maxs\" \"(-100 400 500)\"\n\t\"active\" \"0\"\n}\n";
        let c = parse(old);
        assert!(!c.active);
        assert_eq!(c.list[0].boxes, vec![bx([-100.0, 200.0, 300.0], [100.0, 400.0, 500.0])]);
        assert_eq!(c.list[0].src, Some(Src::Legacy(0)));
        // too thin to build, or past the engine's edge: fitted, and said so
        let c = parse("cordon\n{\n\t\"mins\" \"(10 20 30)\"\n\t\"maxs\" \"(-10 40 50)\"\n}\n");
        assert!(c.list[0].fitted && c.list[0].boxes[0].hi[0] - c.list[0].boxes[0].lo[0] >= 64.0);
        let c = parse("cordon\n{\n\t\"mins\" \"(-16384 -16384 -16384)\"\n\t\"maxs\" \"(16384 16384 16384)\"\n}\n");
        assert!(c.list[0].fitted && c.list[0].boxes[0].hi.iter().all(|v| *v < 16384.0 - 16.0));
        // a comment is not a key
        let c = parse("cordons\n{\n\t// \"active\" \"0\"\n\t\"active\" \"1\"\n}\n");
        assert!(c.active);
        // Hammer's empty block: no area, nothing to build by
        let c = parse("cordons\n{\n\t\"active\" \"0\"\n}\n");
        assert!(c.list.is_empty() && c.build_box().is_none());
    }

    /// As Hammer++ saves two cordons, one of them with two boxes, CRLF line ends.
    #[test]
    fn hammers_several_cordons_and_boxes_round_trip() {
        let t = "cordons\r\n{\r\n\t\"active\" \"1\"\r\n\tcordon\r\n\t{\r\n\t\t\"name\" \"cordon\"\r\n\t\t\"active\" \"1\"\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(-1024 -1024 -1024)\"\r\n\t\t\t\"maxs\" \"(1024 1024 1024)\"\r\n\t\t}\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(2048 0 -1024)\"\r\n\t\t\t\"maxs\" \"(3072 512 1024)\"\r\n\t\t}\r\n\t}\r\n\tcordon\r\n\t{\r\n\t\t\"name\" \"cordon2\"\r\n\t\t\"active\" \"0\"\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(-4096 -64 0)\"\r\n\t\t\t\"maxs\" \"(-3072 64 256)\"\r\n\t\t}\r\n\t}\r\n}\r\n";
        let c = parse(t);
        assert_eq!(c.list.len(), 2);
        assert_eq!(c.list[0].boxes.len(), 2);
        assert!(!c.list[1].active);
        assert_eq!(render(&c, "\r\n"), t);
        // the switched-off one is not built; the two boxes of the other are
        assert_eq!(c.build_boxes(), vec![[-1024.0, -1024.0, -1024.0, 1024.0, 1024.0, 1024.0], [2048.0, 0.0, -1024.0, 3072.0, 512.0, 1024.0]]);
        assert_eq!(c.build_box(), Some(([-1024.0, -1024.0, -1024.0], [3072.0, 1024.0, 1024.0])));
    }

    #[test]
    fn the_build_takes_the_switched_on_ones() {
        let mk = |a: f32, on: bool| Cordon { name: "c".into(), active: on, boxes: vec![bx([a, a, a], [a + 10.0, a + 10.0, a + 10.0])], ..Default::default() };
        let c = Cordons { active: true, list: vec![mk(0.0, true), mk(100.0, true), mk(-500.0, false)] };
        assert_eq!(c.build_box(), Some(([0.0; 3], [110.0; 3])));
        assert_eq!(c.build_boxes().len(), 2);
        assert_eq!(Cordons { active: false, ..c.clone() }.build_box(), None);
        let none_on = Cordons { active: true, list: vec![mk(0.0, false)] };
        assert!(none_on.build_boxes().is_empty());
        assert_eq!(c.new_name(), "Область 1");
    }

    /// The block of a file written elsewhere: comments, keys and blocks this editor does not know, CRLF.
    const FOREIGN: &str = "cordons\r\n{\r\n\t// kept by hand\r\n\t\"active\" \"1\"\r\n\t\"note\" \"left by another editor\"\r\n\tcordon\r\n\t{\r\n\t\t\"name\" \"yard\"\r\n\t\t\"active\" \"1\"\r\n\t\t\"color\" \"255 0 0\"\r\n\t\teditor\r\n\t\t{\r\n\t\t\t\"visgroupid\" \"7\"\r\n\t\t\t// nested\r\n\t\t}\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(-512 -512 -64)\"\r\n\t\t\t\"maxs\" \"(512 512 1024)\"\r\n\t\t\t\"tint\" \"1\"\r\n\t\t}\r\n\t}\r\n\tcordon\r\n\t{\r\n\t\t\"name\" \"mill\"\r\n\t\t\"active\" \"0\"\r\n\t\tbox\r\n\t\t{\r\n\t\t\t\"mins\" \"(2048 0 -64)\"\r\n\t\t\t\"maxs\" \"(3072 512 1024)\"\r\n\t\t}\r\n\t}\r\n\tlayout\r\n\t{\r\n\t\t\"w\" \"3\"\r\n\t}\r\n}\r\n";

    fn edited(raw: &str, f: impl FnOnce(&mut Cordons)) -> (String, Cordons) {
        let old = parse(raw);
        let mut new = old.clone();
        f(&mut new);
        // the file around may have other line ends than the block
        let out = write(raw, &old, &new, "\n");
        assert!(same(&parse(&out), &new), "{out}");
        (out, new)
    }

    #[test]
    fn an_edit_changes_only_its_own_values() {
        let (out, _) = edited(FOREIGN, |c| {
            c.list[0].name = "двор".into();
            c.list[1].boxes[0].hi[0] = 4096.0;
            c.list[1].active = true;
            c.active = false;
        });
        let want = FOREIGN
            .replace("\"name\" \"yard\"", "\"name\" \"двор\"")
            .replace("(3072 512 1024)", "(4096 512 1024)")
            .replace("\"name\" \"mill\"\r\n\t\t\"active\" \"0\"", "\"name\" \"mill\"\r\n\t\t\"active\" \"1\"")
            .replacen("\t\"active\" \"1\"\r\n\t\"note\"", "\t\"active\" \"0\"\r\n\t\"note\"", 1);
        assert_eq!(out, want);
        // nothing changed, nothing written differently
        assert_eq!(write(FOREIGN, &parse(FOREIGN), &parse(FOREIGN), "\r\n"), FOREIGN);
    }

    #[test]
    fn an_area_taken_away_or_added_touches_only_its_lines() {
        let (out, _) = edited(FOREIGN, |c| {
            c.list.remove(1);
        });
        let a = FOREIGN.find("\tcordon\r\n\t{\r\n\t\t\"name\" \"mill\"").unwrap();
        let b = FOREIGN.find("\tlayout").unwrap();
        assert_eq!(out, format!("{}{}", &FOREIGN[..a], &FOREIGN[b..]));
        let (out, _) = edited(FOREIGN, |c| {
            c.list.push(Cordon { name: "new".into(), active: true, boxes: vec![bx([0.0, 0.0, 0.0], [256.0, 256.0, 256.0])], ..Default::default() });
        });
        let end = FOREIGN.len() - "}\r\n".len();
        assert!(out.starts_with(&FOREIGN[..end]) && out.ends_with("}\r\n"), "{out}");
        assert!(out[end..].starts_with("\tcordon\r\n\t{\r\n\t\t\"name\" \"new\""), "{out}");
        assert!(!out.replace("\r\n", "").contains('\n'), "a bare line end: {out:?}");
    }

    #[test]
    fn the_old_single_cordon_stays_one_until_it_cannot() {
        let old = "cordon\n{\n\t\"mins\" \"(-512 -512 -64)\"\n\t\"maxs\" \"(512 512 1024)\"\n\t\"active\" \"1\"\n\t// mine\n\t\"tag\" \"x\"\n\tinner\n\t{\n\t\t\"k\" \"v\"\n\t}\n}\n";
        // a box moved, the switch flipped: the same old block with two values changed
        let (out, _) = edited(old, |c| {
            c.list[0].boxes[0].lo[0] = -1024.0;
            c.active = false;
        });
        assert_eq!(out, old.replace("(-512 -512 -64)", "(-1024 -512 -64)").replace("\"active\" \"1\"", "\"active\" \"0\""));
        // a name the old block cannot hold: it becomes an entry of a `cordons` block, with all it held
        let (out, _) = edited(old, |c| c.list[0].name = "двор".into());
        assert!(out.starts_with("cordons\n{\n\t\"active\" \"1\"\n\tcordon\n"), "{out}");
        for kept in ["\t\t// mine\n", "\t\t\"tag\" \"x\"\n", "\t\tinner\n\t\t{\n\t\t\t\"k\" \"v\"\n\t\t}\n", "\"name\" \"двор\""] {
            assert!(out.contains(kept), "{kept:?} lost: {out}");
        }
        assert_eq!(parse_nodes(&out).len(), 1, "{out}");
        // a second area next to the old block goes into a new `cordons` block, the old one stays as it is
        let (out, _) = edited(old, |c| c.list.push(Cordon { name: "b".into(), active: true, boxes: vec![bx([0.0; 3], [128.0; 3])], ..Default::default() }));
        assert!(out.starts_with(old) && out[old.len()..].starts_with("cordons\n{\n"), "{out}");
        // taken away: its lines go
        let (out, _) = edited(old, |c| {
            c.list.clear();
            c.active = false;
        });
        assert_eq!(out, "");
    }

    #[test]
    fn written_anew_it_still_keeps_what_it_held() {
        let mut c = parse(FOREIGN);
        c.list[0].name = "двор".into();
        let out = render_keeping(FOREIGN, &c, "\n");
        assert!(same(&parse(&out), &c), "{out}");
        for kept in ["// kept by hand", "\"note\" \"left by another editor\"", "\"color\" \"255 0 0\"", "\"visgroupid\" \"7\"", "// nested", "\"tint\" \"1\"", "\"w\" \"3\""] {
            assert!(out.contains(kept), "{kept} lost: {out}");
        }
        assert!(!lost_lines(FOREIGN, &out));
        assert!(!out.replace("\r\n", "").contains('\n'), "the block's own line ends");
        assert!(lost_lines(FOREIGN, &render(&c, "\r\n")), "a plain rewrite is seen to lose them");
    }

    #[test]
    fn several_blocks_each_keep_their_own() {
        let a = "cordons\n{\n\t\"active\" \"0\"\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(256 256 256)\"\n\t\t}\n\t}\n}\n";
        let b = a.replace("\"active\" \"0\"", "\"active\" \"1\"").replace("\"name\" \"a\"", "\"name\" \"b\"").replace("(0 0 0)", "(512 0 0)").replace("(256 256 256)", "(768 256 256)");
        let raw = format!("{a}{}{b}", crate::doc::CORDON_SEP);
        let c = parse(&raw);
        assert!(c.active, "on when any block is on");
        assert_eq!(c.list.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        // an edit of the second area goes into the second block, the first stays as it was
        let (out, _) = edited(&raw, |c| c.list[1].boxes[0].hi[0] = 1024.0);
        let parts: Vec<&str> = out.split(crate::doc::CORDON_SEP).collect();
        assert_eq!(parts, vec![a.to_string(), b.replace("(768 256 256)", "(1024 256 256)")]);
        // the main switch off: every block says so
        let (out, _) = edited(&raw, |c| c.active = false);
        assert_eq!(out.matches("\t\"active\" \"0\"\n\tcordon").count(), 2, "{out}");
        assert_eq!(out.matches(crate::doc::CORDON_SEP).count(), 1);
    }

    // ------------------------------------------------------------------ the file, odd and hand-written

    const LEGACY_FIRST: &str = "cordon\n{\n\t\"mins\" \"(0 0 0)\"\n\t\"maxs\" \"(64 64 64)\"\n\t\"active\" \"1\"\n}\ncordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"mill\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(512 0 0)\"\n\t\t\t\"maxs\" \"(768 256 256)\"\n\t\t}\n\t}\n\tcordon\n\t{\n\t\t\"name\" \"todo\"\n\t\t\"active\" \"0\"\n\t}\n}\n";

    #[test]
    fn an_old_cordon_before_the_block_moves_in_at_its_place() {
        let old = parse(LEGACY_FIRST);
        assert_eq!(old.list.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["cordon", "mill"]);
        let mut c = old.clone();
        c.list[0].name = "yard".into();
        let t = write(LEGACY_FIRST, &old, &c, "\n");
        assert!(same(&parse(&t), &c), "in place, in the same order: {t}");
        assert!(t.contains("\"name\" \"todo\""), "the entry without a box stays: {t}");
        // and written anew, the entry without a box still stays
        let k = render_keeping(LEGACY_FIRST, &c, "\n");
        assert!(same(&parse(&k), &c) && k.contains("\"name\" \"todo\""), "{k}");
        assert!(!lost_lines(LEGACY_FIRST, &k));
    }

    #[test]
    fn written_anew_several_blocks_stay_several() {
        let a = "cordons\n{\n\t\"active\" \"1\"\n\t// first\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(256 256 256)\"\n\t\t}\n\t}\n}\n";
        let b = a.replace("// first", "// second").replace("\"name\" \"a\"", "\"name\" \"b\"");
        let raw = format!("{a}{}{b}", crate::doc::CORDON_SEP);
        let mut c = parse(&raw);
        c.list[1].name = "bb".into();
        let k = render_keeping(&raw, &c, "\n");
        let parts: Vec<&str> = k.split(crate::doc::CORDON_SEP).collect();
        assert_eq!(parts.len(), 2, "{k}");
        assert!(parts[0].contains("// first") && parts[0].contains("\"a\"") && parts[1].contains("// second") && parts[1].contains("\"bb\""), "{k}");
        assert!(same(&parse(&k), &c));
    }

    #[test]
    fn a_comment_right_after_the_name_is_a_comment() {
        let t = "cordons// my areas\n{\n\t\"active\" \"1\"\n\tcordon//one\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(64 64 64)\"\n\t\t}\n\t}\n}\n";
        let c = parse(t);
        assert!(c.active && c.list.len() == 1 && c.list[0].name == "a", "{c:?}");
    }

    #[test]
    fn a_block_on_one_line_is_edited_without_losing_it() {
        let t = "cordon { \"mins\" \"(-64 -64 -64)\" \"maxs\" \"(64 64 64)\" \"tag\" \"x\" }\n";
        let old = parse(t);
        assert_eq!(old.list.len(), 1);
        // the main switch on: the old block takes the key on its own line
        let mut c = old.clone();
        c.active = true;
        let (out, lost) = text_for(Some(t), &c, true, "\n");
        let out = out.unwrap();
        assert!(same(&parse(&out), &c) && out.contains("\"tag\" \"x\"") && !lost, "{out}");
        // renamed: it moves into a block of its own and its key goes along
        let mut c = old.clone();
        c.list[0].name = "yard".into();
        let (out, lost) = text_for(Some(t), &c, true, "\n");
        let out = out.unwrap();
        assert!(same(&parse(&out), &c) && out.contains("\"tag\" \"x\"") && !lost, "{out}");
        let k = render_keeping(t, &c, "\n");
        assert!(k.contains("\"tag\" \"x\""), "{k}");
    }

    #[test]
    fn an_old_cordon_switched_off_stays_off_beside_the_block() {
        let t = "cordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(64 64 64)\"\n\t\t}\n\t}\n}\ncordon\n{\n\t\"mins\" \"(512 0 0)\"\n\t\"maxs\" \"(640 64 64)\"\n\t\"active\" \"0\"\n}\n";
        let c = parse(t);
        assert!(c.active);
        assert_eq!(c.build_boxes().len(), 1, "the old one is off: {c:?}");
        // switching it on writes its own switch
        let mut n = c.clone();
        n.list[1].active = true;
        let (out, _) = text_for(Some(t), &n, true, "\n");
        assert!(same(&parse(&out.unwrap()), &n));
    }

    #[test]
    fn a_map_that_had_no_block_gets_none_back() {
        let mut c = Cordons::default();
        c.list.push(Cordon { name: "Область 1".into(), active: true, boxes: vec![bx([0.0; 3], [64.0; 3])], ..Default::default() });
        c.active = true;
        let (t, _) = text_for(None, &c, false, "\n");
        let t = t.unwrap();
        // taken away again, as "remove" leaves it: the main switch goes off with the last area
        let mut gone = parse(&t);
        gone.list.clear();
        gone.active = false;
        assert_eq!(text_for(Some(&t), &gone, false, "\n").0, None);
    }

    #[test]
    fn a_change_under_a_drag_drops_the_drag() {
        let mut u = CordonUi::default();
        let c = parse(LEGACY_FIRST);
        refresh(&mut u, (1, 1, 1), c.clone());
        u.drag = Some(Drag::Grip { h: GripAt { c: 1, b: 0, g: Grip::Move }, start: Vec2::ZERO, was: c.list[1].boxes[0] });
        u.draft = Some(Draft { at: Some((1, 0)), b: c.list[1].boxes[0] });
        u.chosen = Some(1);
        // an undo takes the second area away while the handle is held
        let mut less = c.clone();
        less.list.truncate(1);
        refresh(&mut u, (1, 1, 2), less);
        assert!(u.drag.is_none() && u.draft.is_none(), "the drag is dropped");
        assert_eq!(u.chosen, None, "the chosen area is gone");
    }

    #[test]
    fn moved_against_the_edge_an_area_stops_there() {
        let was = bx([0.0, 0.0, 0.0], [2000.0, 1000.0, 512.0]);
        let b = move_to(was, [30000.0, -30000.0, 0.0]);
        assert_eq!((b.hi[0] - b.lo[0], b.hi[1] - b.lo[1]), (2000.0, 1000.0), "same size: {b:?}");
        assert!(b.hi[0] <= LIMIT && b.lo[1] >= -LIMIT, "{b:?}");
        assert_eq!(fit(b).0, b, "the build takes it as it is");
    }

    #[test]
    fn unknown_places_do_not_panic() {
        let raw = "cordons\n{\n\t\"active\" \"1\"\n}\n";
        let mut old = Cordons::default();
        old.list.push(Cordon { name: "a".into(), active: true, boxes: vec![bx([0.0; 3], [64.0; 3])], src: Some(Src::Entry(0, 99)), fitted: false });
        let mut new = old.clone();
        new.list[0].name = "b".into();
        let _ = write(raw, &old, &new, "\n");
        old.list[0].src = Some(Src::Entry(7, 0));
        let _ = write(raw, &old, &new, "\n");
        let _ = grip_code(Grip::Face(5, 1));
    }

    #[test]
    fn too_many_boxes_in_a_file_are_read_but_the_build_takes_a_few() {
        let mut t = String::from("cordons\n{\n\t\"active\" \"1\"\n");
        for i in 0..200 {
            t += &format!("\tcordon\n\t{{\n\t\t\"name\" \"a{i}\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{{\n\t\t\t\"mins\" \"({} 0 0)\"\n\t\t\t\"maxs\" \"({} 64 64)\"\n\t\t}}\n\t}}\n", i * 100, i * 100 + 64);
        }
        t += "}\n";
        let c = parse(&t);
        assert_eq!(c.list.len(), 200, "the file is read whole and written back as it was");
        assert!(c.build_boxes().len() > crate::plainbuild::MAX_PARTS);
        let r = crate::plainbuild::cut_area(std::path::Path::new("m.vmf"), String::new(), &c.build_boxes(), [0.0; 3]);
        assert!(r.is_err_and(|e| e.contains("32")));
    }

    #[test]
    fn names_the_file_can_hold() {
        assert_eq!(clean_name("  двор \"у\" мельницы\n"), "двор у мельницы");
    }

    #[test]
    fn a_byte_order_mark_is_not_part_of_a_name() {
        let t = format!("\u{feff}{}", "cordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"a\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(0 0 0)\"\n\t\t\t\"maxs\" \"(64 64 64)\"\n\t\t}\n\t}\n}\n");
        let c = parse(&t);
        assert!(c.active && c.list.len() == 1, "{c:?}");
        let mut n = c.clone();
        n.list[0].name = "b".into();
        let out = write(&t, &c, &n, "\n");
        assert_eq!(out.matches("cordons").count(), 1, "{out}");
        assert!(same(&parse(&out), &n));
    }
}
