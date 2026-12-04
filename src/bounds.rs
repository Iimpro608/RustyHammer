//! «Границы мира»: the playable box of a map made by «Новая карта» (the inside of its sky shell) against the
//! engine's ±16384. Moving an edge rewrites the six shell slabs and adds or removes ground squares along it, all
//! as one undo step per drag. Maps without such a shell only get the box of what is in them, shown, not moved.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::disp_make::TILE;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};
use crate::scene::to_bevy32;

pub const LIMIT: f64 = 16384.0;
const SKY: &str = "TOOLS/TOOLSSKYBOX";
const NODRAW: &str = "TOOLS/TOOLSNODRAW";
/// The sky top moves in these steps.
pub const SKY_STEP: f64 = 256.0;
/// The sky never comes closer than this above the ground or anything in the map.
const HEADROOM: f64 = 256.0;
const POWER: u32 = 3;
const EPS: f64 = 0.5;

static OPEN: AtomicBool = AtomicBool::new(false);

pub fn set_open(on: bool) {
    OPEN.store(on, Ordering::Relaxed);
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// What the flat views draw while the window is open: the playable box (if any) in Source units.
static OVERLAY: Mutex<Option<([f64; 3], [f64; 3])>> = Mutex::new(None);

pub fn overlay() -> Option<([f64; 3], [f64; 3])> {
    if is_open() { *OVERLAY.lock().unwrap() } else { None }
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    sides: Vec<u64>,
    pub mats: Vec<String>,
    pub disp: bool,
}

pub fn parse(text: &str) -> Option<Info> {
    let mut i = Info { lo: [f64::MAX; 3], hi: [f64::MIN; 3], ..Default::default() };
    let mut stack: Vec<String> = Vec::new();
    let mut name = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t == "{" {
            if name == "dispinfo" {
                i.disp = true;
            }
            stack.push(std::mem::take(&mut name));
        } else if t == "}" {
            stack.pop();
        } else if let Some((_, k, v, _)) = crate::brushedit::kv_parts(line) {
            if stack.last().map(String::as_str) != Some("side") {
                continue;
            }
            match k {
                "id" => i.sides.extend(v.trim().parse::<u64>().ok()),
                "material" => i.mats.push(v.to_ascii_uppercase()),
                "plane" => {
                    for p in v.split(')') {
                        let c: Vec<f64> = p.trim_start_matches([' ', '(']).split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        if c.len() == 3 {
                            for a in 0..3 {
                                i.lo[a] = i.lo[a].min(c[a]);
                                i.hi[a] = i.hi[a].max(c[a]);
                            }
                        }
                    }
                }
                _ => {}
            }
        } else if !t.is_empty() {
            name = t.to_string();
        }
    }
    (i.lo[0] <= i.hi[0]).then_some(i)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Shell {
    /// Inside of the shell: the playable box.
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub wall: f64,
    /// (role as in `newmap::shell_boxes`, brush, its side ids)
    #[serde(skip)]
    slabs: Vec<(usize, u64, Vec<u64>)>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Tile {
    pub id: u64,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

impl Shell {
    /// The slab brushes of the shell.
    pub fn slab_ids(&self) -> Vec<u64> {
        self.slabs.iter().map(|s| s.1).collect()
    }

    /// Point `p` lies inside the playable box.
    pub fn holds(&self, p: [f64; 3]) -> bool {
        (0..3).all(|a| p[a] >= self.lo[a] - EPS && p[a] <= self.hi[a] + EPS)
    }
}

/// A thing in the map that is neither a sky box nor a ground square: a brush (by brush id) or a point entity.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub solid: bool,
    /// Terrain that is not a square of the grid (drawn with «Новый рельеф», cliffs).
    pub ground: bool,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Found {
    /// The biggest sky box: the map's main one, the one «Границы мира» moves.
    pub shell: Option<Shell>,
    /// Every sky box of the map, the main one among them: a map with tiers has one per tier.
    pub shells: Vec<Shell>,
    pub tiles: Vec<Tile>,
    pub material: String,
    /// Everything that is neither shell nor ground square.
    pub content: Option<([f64; 3], [f64; 3])>,
    /// The same, one by one.
    #[serde(skip)]
    pub items: Vec<Item>,
    /// Farthest point of the map from the centre along any axis.
    pub reach: f64,
}

fn grow(b: &mut Option<([f64; 3], [f64; 3])>, lo: [f64; 3], hi: [f64; 3]) {
    match b {
        Some((l, h)) => {
            for a in 0..3 {
                l[a] = l[a].min(lo[a]);
                h[a] = h[a].max(hi[a]);
            }
        }
        None => *b = Some((lo, hi)),
    }
}

fn on_grid(v: f64) -> bool {
    (v / TILE - (v / TILE).round()).abs() * TILE < EPS
}

/// Per-brush parse results, by (doc epoch, brush) with the brush's text version.
pub type InfoCache = HashMap<(u64, u64), (u32, Option<Info>)>;

pub fn find(doc: &Doc, cache: &mut InfoCache) -> Found {
    cache.retain(|k, _| k.0 == doc.epoch);
    let mut sky: Vec<(u64, Info)> = Vec::new();
    let mut floors: Vec<(u64, Info)> = Vec::new();
    let mut tiles: Vec<(Tile, String)> = Vec::new();
    let mut content = None;
    let mut items = Vec::new();
    for (sid, owner) in doc.solids() {
        let Some(text) = doc.solid(sid) else { continue };
        let ver = doc.solid_ver(sid);
        let info = match cache.get(&(doc.epoch, sid)) {
            Some((v, i)) if *v == ver => i.clone(),
            _ => {
                let i = parse(text);
                cache.insert((doc.epoch, sid), (ver, i.clone()));
                i
            }
        };
        let Some(i) = info else { continue };
        let world = matches!(owner, SolidOwner::World);
        let tools = !i.mats.is_empty() && i.mats.iter().all(|m| m == SKY || m == NODRAW);
        if world && !i.disp && tools {
            if i.mats.iter().any(|m| m == SKY) {
                sky.push((sid, i));
            } else {
                floors.push((sid, i));
            }
            continue;
        }
        let square = (i.hi[0] - i.lo[0] - TILE).abs() < EPS && (i.hi[1] - i.lo[1] - TILE).abs() < EPS && on_grid(i.lo[0]) && on_grid(i.lo[1]);
        if world && i.disp && square {
            tiles.push((Tile { id: sid, lo: i.lo, hi: i.hi }, i.mats.first().cloned().unwrap_or_default()));
            continue;
        }
        grow(&mut content, i.lo, i.hi);
        items.push(Item { id: sid, solid: true, ground: i.disp, lo: i.lo, hi: i.hi });
    }
    for (id, e) in doc.points() {
        if let Some(o) = e.vec3("origin") {
            let p = o.map(f64::from);
            grow(&mut content, p, p);
            items.push(Item { id, solid: false, ground: false, lo: p, hi: p });
        }
    }
    let mut shells = shells_of(&sky, &floors);
    // the box players start in is the main one, however the others grow or shrink
    let starts: Vec<[f64; 3]> = doc.points().filter(|(_, e)| e.class().starts_with("info_player_")).filter_map(|(_, e)| e.vec3("origin")).map(|o| o.map(f64::from)).collect();
    if let Some(k) = shells.iter().position(|s| starts.iter().any(|p| s.holds(*p))) {
        let m = shells.remove(k);
        shells.insert(0, m);
    }
    let shell = shells.first().cloned();
    // tool-only brushes that are not a shell are ordinary content
    let in_shell = |id: u64| shells.iter().any(|s| s.slabs.iter().any(|x| x.1 == id));
    for (id, i) in sky.iter().chain(&floors) {
        if !in_shell(*id) {
            grow(&mut content, i.lo, i.hi);
            items.push(Item { id: *id, solid: true, ground: false, lo: i.lo, hi: i.hi });
        }
    }
    let mut count: HashMap<&str, usize> = HashMap::new();
    for (_, m) in &tiles {
        *count.entry(m.as_str()).or_default() += 1;
    }
    let material = count.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|x| x.0.to_string()).unwrap_or_else(|| "NATURE/BLENDDIRTGRASS001A".into());
    let mut all = content;
    for s in &shells {
        let w = s.wall;
        grow(&mut all, s.lo.map(|v| v - w), s.hi.map(|v| v + w));
    }
    for (t, _) in &tiles {
        grow(&mut all, t.lo, t.hi);
    }
    let reach = all.map(|(l, h)| l.iter().chain(h.iter()).fold(0f64, |a, v| a.max(v.abs()))).unwrap_or(0.0);
    Found { shell, shells, tiles: tiles.into_iter().map(|t| t.0).collect(), material, content, items, reach }
}

fn area(s: &Shell) -> f64 {
    (s.hi[0] - s.lo[0]) * (s.hi[1] - s.lo[1])
}

fn touch(a: &Info, b: &Info) -> bool {
    (0..3).all(|k| a.lo[k] <= b.hi[k] + EPS && b.lo[k] <= a.hi[k] + EPS)
}

/// The sky boxes among the tool brushes: sky slabs that touch make one group, each group with the nodraw floor
/// touching it is tried as a box of its own.
fn shells_of(sky: &[(u64, Info)], floors: &[(u64, Info)]) -> Vec<Shell> {
    let mut group: Vec<usize> = (0..sky.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    for a in 0..sky.len() {
        for b in a + 1..sky.len() {
            if touch(&sky[a].1, &sky[b].1) {
                let (ra, rb) = (root(&mut group, a), root(&mut group, b));
                group[ra] = rb;
            }
        }
    }
    let mut by: HashMap<usize, Vec<(u64, Info)>> = HashMap::new();
    for i in 0..sky.len() {
        let r = root(&mut group, i);
        by.entry(r).or_default().push(sky[i].clone());
    }
    let mut out: Vec<Shell> = by
        .into_values()
        .filter_map(|g| {
            let near: Vec<(u64, Info)> = floors.iter().filter(|(_, f)| g.iter().any(|(_, s)| touch(s, f))).cloned().collect();
            shell_of(&g, &near)
        })
        .collect();
    // the main box first, then from the top down
    out.sort_by(|a, b| area(b).total_cmp(&area(a)).then(b.hi[2].total_cmp(&a.hi[2])));
    out
}

/// Five sky slabs and a nodraw floor closing one box, as «Новая карта» makes them.
fn shell_of(sky: &[(u64, Info)], floors: &[(u64, Info)]) -> Option<Shell> {
    if sky.len() < 5 {
        return None;
    }
    // the shell is the five sky slabs whose union is the biggest box
    let mut outer: Option<([f64; 3], [f64; 3])> = None;
    for (_, i) in sky {
        grow(&mut outer, i.lo, i.hi);
    }
    let (olo, ohi) = outer?;
    let wall = sky.iter().map(|(_, i)| (0..3).map(|a| i.hi[a] - i.lo[a]).fold(f64::MAX, f64::min)).fold(f64::MAX, f64::min);
    if !(wall > 0.0 && wall < 1024.0) {
        return None;
    }
    let mut slabs: Vec<(usize, u64, Vec<u64>)> = Vec::new();
    // the sky slabs' union stops at the ground's bottom; the nodraw floor lies right under it
    let role = |i: &Info| -> Option<usize> {
        let thin = (0..3).find(|a| (i.hi[*a] - i.lo[*a] - wall).abs() < EPS)?;
        let low = (i.lo[thin] - olo[thin]).abs() < EPS;
        let high = (i.hi[thin] - ohi[thin]).abs() < EPS;
        let floor = thin == 2 && (i.hi[2] - olo[2]).abs() < EPS && (0..2).all(|a| (i.lo[a] - olo[a]).abs() < EPS && (i.hi[a] - ohi[a]).abs() < EPS);
        if floor {
            return Some(1);
        }
        match (thin, low, high) {
            (2, false, true) => Some(0),
            (0, true, false) => Some(2),
            (0, false, true) => Some(3),
            (1, true, false) => Some(4),
            (1, false, true) => Some(5),
            _ => None,
        }
    };
    for (id, i) in sky.iter().chain(floors) {
        if i.sides.len() != 6 {
            continue;
        }
        if let Some(r) = role(i) {
            if !slabs.iter().any(|s| s.0 == r) {
                slabs.push((r, *id, i.sides.clone()));
            }
        }
    }
    if slabs.len() != 6 {
        return None;
    }
    slabs.sort_by_key(|s| s.0);
    Some(Shell { lo: [olo[0] + wall, olo[1] + wall, olo[2]], hi: ohi.map(|v| v - wall), wall, slabs })
}

/// The ground squares inside sky box `s`.
pub fn tiles_of<'a>(f: &'a Found, s: &Shell) -> Vec<&'a Tile> {
    f.tiles.iter().filter(|t| s.holds([(t.lo[0] + t.hi[0]) / 2.0, (t.lo[1] + t.hi[1]) / 2.0, t.hi[2]])).collect()
}

/// The box of everything in sky box `s` but the ground squares.
pub fn content_of(f: &Found, s: &Shell) -> Option<([f64; 3], [f64; 3])> {
    let mut b = None;
    for i in &f.items {
        let mid = [(i.lo[0] + i.hi[0]) / 2.0, (i.lo[1] + i.hi[1]) / 2.0, (i.lo[2] + i.hi[2]) / 2.0];
        if s.holds(mid) {
            grow(&mut b, i.lo, i.hi);
        }
    }
    b
}

fn snap(v: f64, step: f64) -> f64 {
    (v / step).round() * step
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    pub top: f64,
    /// Why an edge stopped short of where it was asked to go.
    pub note: Option<String>,
}

/// The box asked for, snapped to ground squares and the sky step, kept inside the engine's limit and around
/// everything in the map.
pub fn fit(f: &Found, lo: [f64; 2], hi: [f64; 2], top: f64) -> Option<Fit> {
    let s = f.shell.as_ref()?;
    let far = ((LIMIT - s.wall) / TILE).floor() * TILE;
    let mut note = None;
    let content = content_of(f, s);
    let tiles = tiles_of(f, s);
    let mut out = Fit { lo: lo.map(|v| snap(v, TILE)), hi: hi.map(|v| snap(v, TILE)), top: snap(top, SKY_STEP), note: None };
    for a in 0..2 {
        if out.lo[a] < -far || out.hi[a] > far {
            note = Some("Дальше нельзя: за ±16 384 движок ломает физику и видимость.".to_string());
        }
        out.lo[a] = out.lo[a].max(-far);
        out.hi[a] = out.hi[a].min(far);
        if let Some((cl, ch)) = content {
            let need_lo = (cl[a] / TILE).floor() * TILE;
            let need_hi = (ch[a] / TILE).ceil() * TILE;
            if out.lo[a] > need_lo || out.hi[a] < need_hi {
                note = Some("Сжать дальше нельзя: там стоят вещи. Уберите их или сдвиньте внутрь.".to_string());
            }
            out.lo[a] = out.lo[a].min(need_lo);
            out.hi[a] = out.hi[a].max(need_hi);
        }
        if out.hi[a] - out.lo[a] < TILE {
            out.hi[a] = out.lo[a] + TILE;
        }
    }
    let ground_top = tiles.iter().map(|t| t.hi[2]).fold(s.lo[2], f64::max);
    let things_top = content.map(|c| c.1[2]).unwrap_or(s.lo[2]);
    let low = ((ground_top.max(things_top) + HEADROOM) / SKY_STEP).ceil() * SKY_STEP;
    let high = ((LIMIT - s.wall) / SKY_STEP).floor() * SKY_STEP;
    if out.top < low {
        note = Some("Ниже небо не опустить: оно упрётся в землю или вещи.".to_string());
    }
    if out.top > high {
        note = Some("Выше нельзя: за 16 384 движок ломает физику и видимость.".to_string());
    }
    out.top = out.top.clamp(low, high);
    if keep_off_tiers(f, s, &mut out) {
        note = Some("Дальше нельзя: там другой ярус со своим небом. Между небами нужен зазор, иначе игра рисует один ярус из другого.".to_string());
    }
    out.note = note;
    Some(out)
}

/// Pulls the grown edges of `out` back so the main sky box stays `GAP` away from every other one; true when it had
/// to. Toward a box that already stands too near, the edges do not grow at all.
fn keep_off_tiers(f: &Found, s: &Shell, out: &mut Fit) -> bool {
    use crate::groundsize::GAP;
    // the slabs are written anew at the standard thickness, whatever they had
    let w = crate::app::newmap::WALL;
    let outer = |lo: [f64; 3], hi: [f64; 3], w: f64| (lo.map(|v| v - w), hi.map(|v| v + w));
    let touch = |a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3])| (0..3).all(|k| a.0[k] < b.1[k] + GAP && b.0[k] < a.1[k] + GAP);
    let now = outer(s.lo, s.hi, s.wall);
    let boxed = |b: &Fit| outer([b.lo[0], b.lo[1], s.lo[2]], [b.hi[0], b.hi[1], b.top], w);
    let asked = out.clone();
    for o in f.shells.iter().filter(|o| o.lo != s.lo || o.hi != s.hi) {
        let o = outer(o.lo, o.hi, o.wall);
        if !touch(boxed(out), o) {
            continue;
        }
        let near = touch(now, o);
        // the edge that crossed into the gap goes back to the last step that keeps it
        for a in 0..2 {
            if out.hi[a] > s.hi[a] + EPS && o.0[a] >= s.hi[a] - EPS {
                out.hi[a] = (((o.0[a] - GAP - w) / TILE).floor() * TILE).clamp(s.hi[a], out.hi[a]);
            }
            if out.lo[a] < s.lo[a] - EPS && o.1[a] <= s.lo[a] + EPS {
                out.lo[a] = (((o.1[a] + GAP + w) / TILE).ceil() * TILE).clamp(out.lo[a], s.lo[a]);
            }
        }
        if out.top > s.hi[2] + EPS && o.0[2] >= s.hi[2] - EPS {
            out.top = (((o.0[2] - GAP - w) / SKY_STEP).floor() * SKY_STEP).clamp(s.hi[2], out.top);
        }
        // grown on a slant past a corner: no single edge is to blame, the grown ones go back
        if !near && touch(boxed(out), o) {
            for a in 0..2 {
                out.hi[a] = out.hi[a].min(s.hi[a]);
                out.lo[a] = out.lo[a].max(s.lo[a]);
            }
            out.top = out.top.min(s.hi[2]);
        }
    }
    *out != asked
}

/// The brushes that make the map fill `b`: the shell's six slabs and the ground squares along the moved edges.
fn changes(doc: &mut Doc, f: &Found, b: &Fit) -> Vec<(u64, Option<String>, SolidOwner)> {
    let Some(s) = &f.shell else { return Vec::new() };
    let nl = doc.line_break();
    let lo = [b.lo[0], b.lo[1], s.lo[2]];
    let hi = [b.hi[0], b.hi[1], b.top];
    let mut out = Vec::new();
    for ((role, sid, sides), (a, z, mat)) in s.slabs.iter().zip(crate::app::newmap::shell_boxes(lo, hi)) {
        debug_assert_eq!(*role, out.len());
        let t = crate::water::box_text(*sid, sides, a, z, mat, nl).replace(NODRAW, mat);
        out.push((*sid, Some(t), SolidOwner::World));
    }
    let tiles: Vec<Tile> = tiles_of(f, s).into_iter().cloned().collect();
    if tiles.is_empty() {
        return out;
    }
    let inside = |t: &Tile| t.lo[0] >= lo[0] - EPS && t.hi[0] <= hi[0] + EPS && t.lo[1] >= lo[1] - EPS && t.hi[1] <= hi[1] + EPS;
    for t in &tiles {
        if !inside(t) {
            out.push((t.id, None, SolidOwner::World));
        }
    }
    let (z0, z1) = (tiles[0].lo[2], tiles[0].hi[2]);
    let taken: std::collections::HashSet<(i64, i64)> = tiles.iter().map(|t| ((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64)).collect();
    let edge = Edge::of(doc, &tiles, &f.material);
    let (i0, i1) = ((lo[0] / TILE).round() as i64, (hi[0] / TILE).round() as i64);
    let (j0, j1) = ((lo[1] / TILE).round() as i64, (hi[1] / TILE).round() as i64);
    for i in i0..i1 {
        for j in j0..j1 {
            if taken.contains(&(i, j)) {
                continue;
            }
            let sid = doc.alloc_id();
            let sides: Vec<u64> = (0..6).map(|_| doc.alloc_id()).collect();
            let a = [i as f64 * TILE, j as f64 * TILE, z0];
            let z = [(i + 1) as f64 * TILE, (j + 1) as f64 * TILE, z1];
            let mid = [(a[0] + z[0]) / 2.0, (a[1] + z[1]) / 2.0];
            let t = crate::water::box_text(sid, &sides, a, z, edge.material(mid).unwrap_or(&f.material), nl);
            if let Some(t) = edge.square(&t, sid, z1) {
                out.push((sid, Some(t), SolidOwner::World));
            }
        }
    }
    out
}

/// The ground as it was before the move: a new square at the edge carries the nearest edge's heights outward,
/// so there is no step, and takes the material of the square it grows from.
pub struct Edge {
    lo: [f64; 2],
    hi: [f64; 2],
    cells: HashMap<(i64, i64), (crate::terrain::Patch, String)>,
    power: u32,
    /// Lightmap density of the old squares, kept by the new ones.
    scale: u32,
}

impl Edge {
    /// The ground of squares `tiles`; `material` for a square whose own cannot be read.
    pub fn of(doc: &Doc, tiles: &[Tile], material: &str) -> Edge {
        let mut e = Edge { lo: [f64::MAX; 2], hi: [f64::MIN; 2], cells: HashMap::new(), power: 0, scale: 16 };
        for t in tiles {
            for k in 0..2 {
                e.lo[k] = e.lo[k].min(t.lo[k]);
                e.hi[k] = e.hi[k].max(t.hi[k]);
            }
            let Some(text) = doc.solid(t.id) else { continue };
            e.scale = crate::app::newmap::light_scale_of(text);
            let mat = parse(text).and_then(|i| i.mats.into_iter().find(|m| !m.starts_with("TOOLS/"))).unwrap_or_else(|| material.to_string());
            if let Some(p) = crate::terrain::patches_of(t.id, text).into_iter().next() {
                e.power = e.power.max(p.power);
                e.cells.insert(((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64), (p, mat));
            }
        }
        if e.power == 0 {
            e.power = POWER;
        }
        e
    }

    /// The old square nearest to (x, y) and the point on it.
    fn near(&self, x: f64, y: f64) -> Option<(&(crate::terrain::Patch, String), f64, f64)> {
        if self.cells.is_empty() {
            return None;
        }
        let cx = x.clamp(self.lo[0] + 0.01, self.hi[0] - 0.01);
        let cy = y.clamp(self.lo[1] + 0.01, self.hi[1] - 0.01);
        self.cells.get(&((cx / TILE).floor() as i64, (cy / TILE).floor() as i64)).map(|c| (c, cx, cy))
    }

    pub fn material(&self, at: [f64; 2]) -> Option<&str> {
        self.near(at[0], at[1]).map(|(c, _, _)| c.1.as_str())
    }

    /// The square `text` (flat box, top side 0) as a displacement at the old ground's power, its heights taken
    /// straight across from the old edge.
    pub fn square(&self, text: &str, id: u64, top: f64) -> Option<String> {
        let text = &crate::app::newmap::with_light_scale(text, self.scale);
        let flat = crate::disp_make::with_disp_rows(text, 0, self.power, None).ok()?;
        let p = crate::terrain::patches_of(id, &flat).into_iter().next()?;
        let d: Vec<f64> = p
            .pos
            .iter()
            .map(|q| self.near(q[0], q[1]).and_then(|(c, x, y)| c.0.height_at(x, y, 1.0e6)).map(|h| ((h - top) * 10.0).round() / 10.0).unwrap_or(0.0))
            .collect();
        // the blend carries on too: grass stays grass past the old edge
        let a: Vec<f64> = p.pos.iter().map(|q| self.near(q[0], q[1]).map(|(c, x, y)| nearest_alpha(&c.0, x, y)).unwrap_or(0.0)).collect();
        let out = if d.iter().all(|v| *v == 0.0) {
            flat
        } else {
            let rows: Vec<Vec<f64>> = d.chunks(p.n).map(|r| r.to_vec()).collect();
            crate::disp_make::with_disp_rows(text, 0, self.power, Some(&rows)).ok()?
        };
        if a.iter().all(|v| *v == 0.0) {
            return Some(out);
        }
        let rows: Vec<Vec<f64>> = a.chunks(p.n).map(|r| r.to_vec()).collect();
        Some(crate::disp_make::set_alpha_rows(&out, &rows))
    }
}

/// Alpha of the patch vertex nearest to (x, y) in plan.
fn nearest_alpha(p: &crate::terrain::Patch, x: f64, y: f64) -> f64 {
    p.pos
        .iter()
        .zip(&p.alpha)
        .min_by(|(a, _), (b, _)| ((a[0] - x).powi(2) + (a[1] - y).powi(2)).total_cmp(&((b[0] - x).powi(2) + (b[1] - y).powi(2))))
        .map_or(0.0, |(_, a)| *a)
}

#[derive(Resource, Default)]
pub struct BoundsState {
    key: Option<(u64, u64)>,
    cache: InfoCache,
    pub found: Option<Found>,
    /// Message of the last move that stopped short.
    pub note: Option<String>,
    /// (stroke, a slab of the box it moves): one drag keeps moving the box it started on.
    pin: Option<(u64, u64)>,
}

#[derive(Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BoundsReq {
    /// Opens or closes the window.
    #[serde(default)]
    pub show: Option<bool>,
    /// New playable box across: [x, y] of the low and high corners; missing ones stay.
    #[serde(default)]
    pub lo: Option<[f64; 2]>,
    #[serde(default)]
    pub hi: Option<[f64; 2]>,
    /// New height of the sky's inside top.
    #[serde(default)]
    pub top: Option<f64>,
    /// Changes with the same stroke join one undo step (one drag).
    #[serde(default)]
    pub stroke: Option<u64>,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct BoundsGizmo;

pub fn add(app: &mut App) {
    app.init_resource::<BoundsState>();
    app.insert_gizmo_config(BoundsGizmo, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.add_systems(Update, (refresh, draw).chain());
}

fn refresh(mut st: ResMut<BoundsState>, ed: Option<Res<Editor>>) {
    let Some(ed) = ed else {
        st.found = None;
        st.key = None;
        *OVERLAY.lock().unwrap() = None;
        return;
    };
    // only while someone looks: the window, or a command asking
    if !is_open() && st.found.is_some() {
        return;
    }
    let key = (ed.doc.epoch, ed.revision);
    if st.key == Some(key) {
        return;
    }
    let st = &mut *st;
    let f = find(&ed.doc, &mut st.cache);
    *OVERLAY.lock().unwrap() = f.shell.as_ref().map(|s| (s.lo, s.hi));
    st.found = Some(f);
    st.key = Some(key);
}

fn draw(st: Res<BoundsState>, mut g: Gizmos<BoundsGizmo>) {
    if !is_open() {
        return;
    }
    let Some(f) = &st.found else { return };
    let p = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy32([x as f32, y as f32, z as f32]));
    let cube = |g: &mut Gizmos<BoundsGizmo>, lo: [f64; 3], hi: [f64; 3], col: Color| {
        for z in [lo[2], hi[2]] {
            g.linestrip([p(lo[0], lo[1], z), p(hi[0], lo[1], z), p(hi[0], hi[1], z), p(lo[0], hi[1], z), p(lo[0], lo[1], z)], col);
        }
        for (x, y) in [(lo[0], lo[1]), (hi[0], lo[1]), (hi[0], hi[1]), (lo[0], hi[1])] {
            g.line(p(x, y, lo[2]), p(x, y, hi[2]), col);
        }
    };
    let ground = f.shell.as_ref().map(|s| s.lo[2]).unwrap_or(0.0);
    cube(&mut g, [-LIMIT, -LIMIT, ground.max(-LIMIT)], [LIMIT, LIMIT, LIMIT], Color::srgba(0.86, 0.30, 0.26, 0.75));
    match &f.shell {
        Some(s) => cube(&mut g, s.lo, s.hi, Color::srgba(0.89, 0.69, 0.36, 0.95)),
        None => {
            if let Some((lo, hi)) = f.content {
                cube(&mut g, lo, hi, Color::srgba(0.70, 0.70, 0.74, 0.8));
            }
        }
    }
}

pub fn state_json(st: &BoundsState) -> Value {
    let Some(f) = &st.found else { return json!({ "open": is_open(), "map": false }) };
    json!({
        "open": is_open(),
        "map": true,
        "movable": f.shell.is_some(),
        "box": f.shell.as_ref().map(|s| json!({ "lo": s.lo, "hi": s.hi, "wall": s.wall })),
        "tiles": f.tiles.len(),
        "material": f.material,
        "content": f.content.map(|(l, h)| json!({ "lo": l, "hi": h })),
        "reach": f.reach,
        "limit": LIMIT,
        "note": st.note,
    })
}

/// The `bounds` command: state, show/hide, move edges.
pub fn op(world: &mut World, r: BoundsReq) -> ActionResult {
    if let Some(s) = r.show {
        set_open(s);
    }
    if world.get_resource::<Editor>().is_none() {
        return Ok(state_json(world.resource::<BoundsState>()));
    }
    // fresh figures for this answer, whatever the window shows
    {
        let ed = world.resource::<Editor>();
        let key = (ed.doc.epoch, ed.revision);
        let st = world.resource::<BoundsState>();
        if st.key != Some(key) || st.found.is_none() {
            let mut cache = std::mem::take(&mut world.resource_mut::<BoundsState>().cache);
            let f = find(&world.resource::<Editor>().doc, &mut cache);
            let mut st = world.resource_mut::<BoundsState>();
            st.cache = cache;
            *OVERLAY.lock().unwrap() = f.shell.as_ref().map(|s| (s.lo, s.hi));
            st.found = Some(f);
            st.key = Some(key);
        }
    }
    if r.lo.is_some() || r.hi.is_some() || r.top.is_some() {
        let mut f = world.resource::<BoundsState>().found.clone().unwrap_or_default();
        let pin = world.resource::<BoundsState>().pin.filter(|p| r.stroke == Some(p.0));
        if let Some(held) = pin.and_then(|p| f.shells.iter().find(|s| s.slab_ids().contains(&p.1))) {
            f.shell = Some(held.clone());
        }
        world.resource_mut::<BoundsState>().pin = r.stroke.zip(f.shell.as_ref().and_then(|s| s.slab_ids().first().copied()));
        let Some(s) = &f.shell else {
            return Err("У этой карты нет неба-коробки «Новой карты»: её границы здесь только показываются.".into());
        };
        let want_lo = r.lo.unwrap_or([s.lo[0], s.lo[1]]);
        let want_hi = r.hi.unwrap_or([s.hi[0], s.hi[1]]);
        let b = fit(&f, want_lo, want_hi, r.top.unwrap_or(s.hi[2])).ok_or("нет неба-коробки")?;
        let same = b.lo == [s.lo[0], s.lo[1]] && b.hi == [s.hi[0], s.hi[1]] && (b.top - s.hi[2]).abs() < EPS;
        if !same {
            let solids = changes(&mut world.resource_mut::<Editor>().doc, &f, &b);
            editor::apply_mixed_stroke(world, "Границы мира", vec![], solids, r.stroke)?;
        }
        world.resource_mut::<BoundsState>().note = b.note.clone();
        // the answer shows the box just made
        let mut cache = std::mem::take(&mut world.resource_mut::<BoundsState>().cache);
        let ed = world.resource::<Editor>();
        let key = (ed.doc.epoch, ed.revision);
        let f = find(&ed.doc, &mut cache);
        let mut st = world.resource_mut::<BoundsState>();
        st.cache = cache;
        *OVERLAY.lock().unwrap() = f.shell.as_ref().map(|s| (s.lo, s.hi));
        st.found = Some(f);
        st.key = Some(key);
    }
    Ok(state_json(world.resource::<BoundsState>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::newmap::{NewMapReq, Spec, vmf_text};

    fn small() -> Doc {
        let t = vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap();
        Doc::from_text("x.vmf".into(), t).unwrap()
    }

    #[test]
    fn finds_new_map_shell_and_ground() {
        let d = small();
        let f = find(&d, &mut InfoCache::new());
        let s = f.shell.as_ref().expect("shell");
        assert_eq!(s.lo, [-2048.0, -2048.0, -64.0]);
        assert_eq!(s.hi, [2048.0, 2048.0, 3072.0]);
        assert_eq!(s.wall, 16.0);
        assert_eq!(f.tiles.len(), 64);
        assert_eq!(f.material, "NATURE/BLENDDIRTGRASS001A");
        assert!((f.reach - 3088.0).abs() < 0.1, "{}", f.reach);
    }

    #[test]
    fn fit_snaps_and_holds() {
        let d = small();
        let f = find(&d, &mut InfoCache::new());
        let b = fit(&f, [-2048.0, -2048.0], [3000.0, 2048.0], 5000.0).unwrap();
        assert_eq!(b.hi, [3072.0, 2048.0]);
        assert_eq!(b.top, 5120.0);
        // moving a side leaves the sky where it was
        assert_eq!(fit(&f, [-2048.0, -2048.0], [2560.0, 2048.0], 3072.0).unwrap().top, 3072.0);
        let far = fit(&f, [-40000.0, -2048.0], [2048.0, 2048.0], 3072.0).unwrap();
        assert_eq!(far.lo[0], -15872.0);
        assert!(far.note.is_some());
        // the spawn at the centre keeps the box from closing over it
        let tight = fit(&f, [512.0, 512.0], [1024.0, 1024.0], 3072.0).unwrap();
        assert!(tight.lo[0] <= 0.0 && tight.lo[1] <= 0.0, "{tight:?}");
    }

    #[test]
    fn new_edge_squares_carry_the_edge() {
        // a ramp from the heightmap code, then the east edge out by two squares
        let mut d = small();
        let f = find(&d, &mut InfoCache::new());
        let a = crate::heightmap::area(&d, &f).unwrap();
        let h = crate::heightmap::Heights { w: 2, h: 2, bits: 16, v: vec![0.0, 1.0, 0.0, 1.0], range: None };
        let p = crate::heightmap::plan(&a, &h);
        let g = crate::heightmap::grid(&a, &p, &h, 800.0, 0);
        for (id, text, _) in crate::heightmap::solids(&mut d, &a, &p, &g).unwrap() {
            match text {
                Some(t) => d.add_solid(id, t.replace("NATURE/BLENDDIRTGRASS001A", "NATURE/ROCKFLOOR001A"), SolidOwner::World).unwrap(),
                None => d.put_solid(id, None).unwrap(),
            }
        }
        let f = find(&d, &mut InfoCache::new());
        let b = fit(&f, [-2048.0, -2048.0], [3072.0, 2048.0], 3072.0).unwrap();
        let out = changes(&mut d, &f, &b);
        let made: Vec<_> = out.iter().filter(|c| c.1.is_some() && !f.tiles.iter().any(|t| t.id == c.0)).filter_map(|c| c.1.clone().map(|t| (c.0, t))).filter(|(_, t)| crate::brushedit::has_disp(t)).collect();
        assert_eq!(made.len(), 16, "two columns of eight");
        for (id, t) in made {
            assert!(t.contains("NATURE/ROCKFLOOR001A"), "material of the square it grows from");
            for patch in crate::terrain::patches_of(id, &t) {
                assert_eq!(patch.power, p.power);
                for q in &patch.pos {
                    assert!((q[2] - 800.0).abs() < 0.2, "flat at the east edge's height: {q:?}");
                }
            }
        }
    }
}
