//! «Дорога»: a strip of thin brushes laid along the smooth line through clicked points ([`crate::shape`]
//! makes it, levels the ground under it and keeps its record).
//!
//! The line is cut into cross-sections where a straight piece would leave the curve or the ground by more
//! than a unit; every piece between two sections is two triangles, each one brush, so a piece is planar
//! whatever the ground does. Texture coordinates are fixed per corner (along the road and across it) and
//! each face gets the affine axes that hit them exactly, so the texture runs along the road and meets itself
//! at every joint.

use crate::brush::V3;

pub struct Surface {
    pub code: &'static str,
    pub name: &'static str,
    pub mat: &'static str,
    /// One tile of the texture spans the road's full width: a road texture with its edge lines painted on.
    pub fit: bool,
}

/// Materials every Garry's Mod install has (hl2_misc).
pub const SURFACES: [Surface; 4] = [
    Surface { code: "asphalt", name: "Асфальт", mat: "CONCRETE/CONCRETEFLOOR037A", fit: true },
    Surface { code: "dirt", name: "Грунт", mat: "NATURE/DIRTFLOOR003A", fit: false },
    Surface { code: "cobble", name: "Булыжник", mat: "STONE/STONEFLOOR011A", fit: false },
    Surface { code: "gravel", name: "Гравий", mat: "NATURE/GRAVELFLOOR004A", fit: false },
];

pub struct Edge {
    pub name: &'static str,
    pub hint: &'static str,
    /// Across, on each side.
    pub width: f64,
    /// Top over the road's top.
    pub rise: f64,
}

pub const EDGES: [Edge; 3] = [
    Edge { name: "без края", hint: "Только полотно дороги", width: 0.0, rise: 0.0 },
    Edge { name: "бордюр", hint: "Бетонный бордюр по обоим краям, чуть выше дороги", width: 16.0, rise: 6.0 },
    Edge { name: "обочина", hint: "Полоса гравия или грунта по обоим краям вровень с дорогой", width: 48.0, rise: -1.0 },
];

pub const KERB_MAT: &str = "CONCRETE/CONCRETEFLOOR011A";

/// The shoulder is gravel, or dirt beside a gravel road.
pub fn shoulder_mat(surface: usize) -> &'static str {
    if SURFACES[surface.min(SURFACES.len() - 1)].code == "gravel" { SURFACES[1].mat } else { SURFACES[3].mat }
}

/// The ready materials offered for a road's edge, kerb or shoulder alike.
pub const EDGE_MATS: [(&str, &str); 4] = [("Бетон", KERB_MAT), ("Гравий", SURFACES[3].mat), ("Грунт", SURFACES[1].mat), ("Булыжник", SURFACES[2].mat)];

/// The edge's material when the road has none of its own for it.
pub fn edge_default(surface: usize, edge: usize) -> &'static str {
    if EDGES.get(edge).is_some_and(|e| e.rise > 0.0) { KERB_MAT } else { shoulder_mat(surface) }
}

/// A material's name kept for the rest of the run: pieces hold names by reference, and a map uses few.
pub fn intern(name: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut v = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = v.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    v.push(n);
    n
}

/// Own materials put on a road's part this run, newest first: the road card offers them again.
static RECENT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
const RECENT_KEEP: usize = 4;

pub fn remember(name: &str) {
    let mut v = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|x| !x.eq_ignore_ascii_case(name));
    v.insert(0, name.to_string());
    v.truncate(RECENT_KEEP);
}

pub fn recent() -> Vec<String> {
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A road's own materials for its parts, where it has them: the surface, the edge (both sides, or the left
/// one when the sides differ) and the right edge.
#[derive(Clone, Copy, Default)]
pub struct Own<'a> {
    pub road: Option<&'a str>,
    pub edge: Option<&'a str>,
    pub edge_r: Option<&'a str>,
}

/// How a part's texture lies on it. A zero size and `None` take the part's own way: a texture with painted
/// lines spans the width and runs along the road, an own one runs along it at the floors' scale, a ready one
/// with no direction lies on the map's grid.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Lay {
    /// One tile, along the road and across it, in units.
    pub size: [f64; 2],
    /// Degrees.
    pub turn: f64,
    /// Along the road and across it, in units.
    pub shift: [f64; 2],
    /// One tile spans the part's width (only where the texture runs along the road).
    pub fit: Option<bool>,
    /// The texture runs along the road and turns with its bends; otherwise it lies on the map's grid.
    pub along: Option<bool>,
}

pub const TILE: std::ops::RangeInclusive<f64> = 4.0..=4096.0;
pub const SHIFT: std::ops::RangeInclusive<f64> = -2048.0..=2048.0;
pub const LIFT_RANGE: std::ops::RangeInclusive<f64> = 1.0..=48.0;
pub const EASE: std::ops::RangeInclusive<f64> = 32.0..=1024.0;
pub const RIM_WIDTH: std::ops::RangeInclusive<f64> = 4.0..=256.0;
pub const KERB_RISE: std::ops::RangeInclusive<f64> = 1.0..=48.0;
/// How far a shoulder's outer edge sits under its inner one.
pub const SHOULDER_DROP: std::ops::RangeInclusive<f64> = 0.0..=32.0;
pub const BAND_GAP: std::ops::RangeInclusive<f64> = 0.0..=512.0;

impl Lay {
    fn text(&self) -> String {
        let b = |x: Option<bool>| match x {
            None => "-",
            Some(true) => "1",
            Some(false) => "0",
        };
        format!("{} {} {} {} {} {} {}", num(self.size[0]), num(self.size[1]), num(self.turn), num(self.shift[0]), num(self.shift[1]), b(self.fit), b(self.along))
    }

    fn parse(s: &str) -> Option<Lay> {
        let v: Vec<&str> = s.split_whitespace().collect();
        if v.len() < 7 {
            return None;
        }
        let f = |i: usize| v[i].parse::<f64>().ok().filter(|x| x.is_finite());
        let b = |i: usize| match v[i] {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        };
        Some(Lay { size: [f(0)?, f(1)?], turn: f(2)?, shift: [f(3)?, f(4)?], fit: b(5), along: b(6) }.clamped())
    }

    /// Inside the ranges the panel offers; a size under the smallest tile is «the part's own».
    pub fn clamped(mut self) -> Lay {
        for s in &mut self.size {
            *s = if *s <= 0.0 { 0.0 } else { s.clamp(*TILE.start(), *TILE.end()) };
        }
        self.turn = self.turn.rem_euclid(360.0);
        for s in &mut self.shift {
            *s = s.clamp(*SHIFT.start(), *SHIFT.end());
        }
        self
    }
}

/// One side's kerb or shoulder size where it is not the kind's own: width, and the kerb's height over the road
/// or how far the shoulder's outer edge drops.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rim {
    pub width: Option<f64>,
    pub height: Option<f64>,
}

/// A road's settings past its surface, edge kind and own materials. The defaults lay a road as it always was,
/// so an old record reads back to the same road.
#[derive(Clone, Debug, PartialEq)]
pub struct More {
    /// The top over the ground.
    pub lift: f64,
    /// How far beside the road the levelled ground eases back into the slope; None: from the ground's grid.
    pub ease: Option<f64>,
    /// The right side's edge kind; None: the right side is the left one in everything (kind, size, material,
    /// texture).
    pub right: Option<usize>,
    /// Left and right.
    pub rim: [Rim; 2],
    /// By part: `road`, `edge`, `edge_r`.
    pub lay: std::collections::BTreeMap<String, Lay>,
    /// Which part each of the record's pieces is, in the record's order of pieces: runs of (part, how many).
    pub parts: Vec<(Part, usize)>,
    /// Entries a newer editor wrote that this one does not know: carried over unchanged.
    pub extra: Vec<(String, String)>,
    /// Parts drawn in on the inside of a bend too tight for their width at the last build.
    pub tight: Vec<Part>,
    /// The settings were written for other pieces than the record now lists: an editor that does not know them
    /// laid the road again, so they are not what is in the map and were left at their defaults.
    pub stale: bool,
}

impl Default for More {
    fn default() -> Self {
        More { lift: LIFT, ease: None, right: None, rim: [Rim::default(); 2], lay: Default::default(), parts: Vec::new(), extra: Vec::new(), tight: Vec::new(), stale: false }
    }
}

/// What part of its road a piece is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Road,
    /// Both sides, or the left one when the sides differ.
    Edge,
    EdgeR,
    /// By the band's id.
    Band(u32),
}

impl Part {
    fn code(self) -> String {
        match self {
            Part::Road => "r".into(),
            Part::Edge => "e".into(),
            Part::EdgeR => "E".into(),
            Part::Band(id) => format!("b{id}"),
        }
    }

    fn parse(s: &str) -> Option<Part> {
        match s {
            "r" => Some(Part::Road),
            "e" => Some(Part::Edge),
            "E" => Some(Part::EdgeR),
            _ => s.strip_prefix('b')?.parse().ok().map(Part::Band),
        }
    }
}

/// A short check of the record's piece list: settings written with one list and read with another were not laid by
/// this editor. FNV-1a.
pub fn ids_mark(ids_text: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in ids_text.bytes().filter(|b| !b.is_ascii_whitespace()) {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// A material's name in a record value: the characters that split the record (`; : = % ,`) are written as `%XX`.
pub fn enc(name: &str) -> String {
    let mut o = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            ';' | ':' | '=' | '%' | ',' => o.push_str(&format!("%{:02X}", c as u32)),
            _ => o.push(c),
        }
    }
    o
}

/// [`enc`] read back; an older record has no `%` codes and reads as it is.
pub fn dec(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        if c == '%' {
            if let Some(ch) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()).map(char::from).filter(|ch| matches!(ch, ';' | ':' | '=' | '%' | ',')) {
                o.push(ch);
                it.next();
                it.next();
                continue;
            }
        }
        o.push(c);
    }
    o
}

impl More {
    pub fn lay(&self, part: &str) -> Lay {
        self.lay.get(part).copied().unwrap_or_default()
    }

    pub fn set_lay(&mut self, part: &str, l: Lay) {
        let l = l.clamped();
        if l == Lay::default() {
            self.lay.remove(part);
        } else {
            self.lay.insert(part.to_string(), l);
        }
    }
}

/// The record's text of `more` and of the bands' gaps and textures: `lift=6;lay.road=…;b3=L:48:8:;b3.gap=8;…`.
/// Only what differs from the defaults is written, with `ids=` the check of `ids_text`, the record's piece list it
/// was laid with; a road laid the old way writes nothing. A band is named by its id and its entry in `rh_bands`, so
/// a band taken away by an editor that does not know the ids leaves the others their settings.
pub fn more_text(m: &More, bands: &[Band], ids_text: &str) -> String {
    let mut v: Vec<String> = Vec::new();
    if (m.lift - LIFT).abs() > 1e-6 {
        v.push(format!("lift={}", num(m.lift)));
    }
    if let Some(e) = m.ease {
        v.push(format!("ease={}", num(e)));
    }
    if let Some(r) = m.right {
        v.push(format!("right={r}"));
    }
    for (k, side) in ["l", "r"].iter().enumerate() {
        if let Some(w) = m.rim[k].width {
            v.push(format!("{side}w={}", num(w)));
        }
        if let Some(h) = m.rim[k].height {
            v.push(format!("{side}h={}", num(h)));
        }
    }
    for (part, l) in &m.lay {
        v.push(format!("lay.{part}={}", l.text()));
    }
    // the bands' ids in their order, unless they are simply 1, 2, 3…
    if bands.iter().enumerate().any(|(k, b)| b.id != 0 && b.id != k as u32 + 1) || bands.iter().any(|b| b.gap > 0.0 || b.lay != Lay::default()) {
        v.push(format!("bands={}", bands.iter().map(|b| b.id.to_string()).collect::<Vec<_>>().join(",")));
    }
    for b in bands.iter().filter(|b| b.gap > 0.0 || b.lay != Lay::default()) {
        if b.gap > 0.0 {
            v.push(format!("b{}.gap={}", b.id, num(b.gap)));
        }
        if b.lay != Lay::default() {
            v.push(format!("b{}.lay={}", b.id, b.lay.text()));
        }
    }
    if !m.tight.is_empty() {
        v.push(format!("tight={}", m.tight.iter().map(|p| p.code()).collect::<Vec<_>>().join(",")));
    }
    for (k, x) in &m.extra {
        v.push(format!("{k}={x}"));
    }
    // a road of only the surface needs no list of parts
    if v.is_empty() && m.parts.iter().all(|(p, _)| *p == Part::Road) {
        return String::new();
    }
    if !m.parts.is_empty() {
        v.push(format!("parts={}", m.parts.iter().map(|(p, n)| format!("{}:{n}", p.code())).collect::<Vec<_>>().join(",")));
    }
    v.push(format!("ids={}", ids_mark(ids_text)));
    v.iter().map(|x| format!("{x};")).collect()
}

/// [`more_text`] read back for the record whose piece list is `ids_text`; the bands get their ids and their gaps
/// and textures. Anything not understood is left at its default; an entry this editor does not know is kept.
pub fn parse_more(s: &str, bands: &mut [Band], ids_text: &str) -> More {
    let mut m = More::default();
    let kv: Vec<(&str, &str)> = s.split(';').filter_map(|x| x.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    if kv.iter().any(|(k, v)| *k == "ids" && *v != ids_mark(ids_text)) {
        m.stale = true;
        for (k, b) in bands.iter_mut().enumerate() {
            b.id = k as u32 + 1;
        }
        return m;
    }
    // the bands' ids by their order; a list that does not fit the bands (another editor added or took one) is
    // not trusted, and neither are the settings under those ids
    let listed: Option<Vec<u32>> = kv.iter().find(|(k, _)| *k == "bands").map(|(_, v)| v.split(',').filter_map(|x| x.trim().parse().ok()).collect());
    let fits = listed.as_ref().is_some_and(|l| l.len() == bands.len() && l.iter().collect::<std::collections::BTreeSet<_>>().len() == l.len() && !l.contains(&0));
    for (k, b) in bands.iter_mut().enumerate() {
        b.id = if fits { listed.as_ref().unwrap()[k] } else { k as u32 + 1 };
    }
    let mixed = listed.is_some() && !fits;
    // before the list the first version named bands by their place
    let old_style = listed.is_none();
    for (k, v) in kv {
        let f = || v.parse::<f64>().ok().filter(|x| x.is_finite());
        match k {
            "lift" => m.lift = f().map_or(LIFT, |x| x.clamp(*LIFT_RANGE.start(), *LIFT_RANGE.end())),
            "ease" => m.ease = f().map(|x| x.clamp(*EASE.start(), *EASE.end())),
            "right" => m.right = v.parse::<usize>().ok().map(|x| x.min(EDGES.len() - 1)),
            "lw" => m.rim[0].width = f(),
            "lh" => m.rim[0].height = f(),
            "rw" => m.rim[1].width = f(),
            "rh" => m.rim[1].height = f(),
            "ids" | "bands" => {}
            "tight" => m.tight = v.split(',').filter_map(Part::parse).collect(),
            "parts" => m.parts = v.split(',').filter_map(|x| x.split_once(':')).filter_map(|(p, n)| Some((Part::parse(p)?, n.parse().ok()?))).collect(),
            _ => {
                if let Some(part) = k.strip_prefix("lay.") {
                    if !matches!(part, "road" | "edge" | "edge_r") {
                        m.extra.push((k.to_string(), v.to_string()));
                    } else if let Some(l) = Lay::parse(v) {
                        m.set_lay(part, l);
                    }
                } else if let Some((b, what)) = k.strip_prefix('b').and_then(|x| x.split_once('.')) {
                    // the first version named bands by their place in the list
                    let band = match b.parse::<u32>() {
                        _ if mixed => None,
                        Ok(i) if old_style => bands.get_mut(i as usize),
                        Ok(id) => bands.iter_mut().find(|x| x.id == id),
                        Err(_) => None,
                    };
                    let Some(band) = band else { continue };
                    match what {
                        "gap" => band.gap = f().map_or(0.0, |x| x.clamp(*BAND_GAP.start(), *BAND_GAP.end())),
                        "lay" => band.lay = Lay::parse(v).unwrap_or_default(),
                        _ => {}
                    }
                } else if !k.strip_prefix('b').is_some_and(|x| x.parse::<u32>().is_ok()) {
                    m.extra.push((k.to_string(), v.to_string()));
                }
            }
        }
    }
    m
}

/// A kerb or shoulder as it is laid: its kind, width, the top's rise over the road at its inner and outer edge,
/// its material (`None`: the kind's ready one) and how its texture lies.
#[derive(Clone, Debug, PartialEq)]
pub struct SideOf<'a> {
    pub kind: usize,
    pub width: f64,
    pub rise: [f64; 2],
    pub mat: Option<&'a str>,
    pub lay: Lay,
    /// The part's name in the record: `edge` or `edge_r`.
    pub part: &'static str,
}

/// Everything a road is laid from.
#[derive(Clone, Copy)]
pub struct Cfg<'a> {
    pub surface: usize,
    pub edge: usize,
    pub own: Own<'a>,
    pub more: &'a More,
    pub bands: &'a [Band],
}

impl<'a> Cfg<'a> {
    /// Both sides alike: the right side reads the left one's settings.
    pub fn same(&self) -> bool {
        self.more.right.is_none()
    }

    /// The left or right kerb or shoulder, if that side has one.
    pub fn side(&self, right: bool) -> Option<SideOf<'a>> {
        let apart = right && !self.same();
        let kind = if right { self.more.right.unwrap_or(self.edge) } else { self.edge }.min(EDGES.len() - 1);
        let e = &EDGES[kind];
        if e.width <= 0.0 {
            return None;
        }
        let rim = self.more.rim[apart as usize];
        let width = rim.width.unwrap_or(e.width).clamp(*RIM_WIDTH.start(), *RIM_WIDTH.end());
        let rise = if e.rise > 0.0 {
            let h = rim.height.unwrap_or(e.rise).clamp(*KERB_RISE.start(), *KERB_RISE.end());
            [h, h]
        } else {
            let d = rim.height.unwrap_or(0.0).clamp(*SHOULDER_DROP.start(), *SHOULDER_DROP.end());
            [e.rise, e.rise - d]
        };
        let part = if apart { "edge_r" } else { "edge" };
        Some(SideOf { kind, width, rise, mat: if apart { self.own.edge_r } else { self.own.edge }, lay: self.more.lay(part), part })
    }

    /// How far the wider kerb or shoulder reaches past the surface: the levelled ground takes it in.
    pub fn reach(&self) -> f64 {
        [false, true].iter().filter_map(|r| self.side(*r)).map(|s| s.width).fold(0.0, f64::max)
    }

    /// The surface's material, whether one tile spans the width by default and whether it runs along the road.
    pub fn surface_look(&self) -> (&'static str, bool, bool) {
        match self.own.road {
            Some(m) => (intern(m), crate::content::library::note_of(m).is_some_and(|x| x.fit), true),
            None => {
                let s = &SURFACES[self.surface.min(SURFACES.len() - 1)];
                (s.mat, s.fit, s.fit)
            }
        }
    }

    /// A side's material: its own, or the ready one of its kind.
    pub fn side_mat(&self, s: &SideOf) -> &'static str {
        s.mat.map_or_else(|| edge_default(self.surface, s.kind), intern)
    }
}

pub const WIDTH: std::ops::RangeInclusive<f64> = 96.0..=1024.0;
pub const DEFAULT_WIDTH: f64 = 192.0;
/// The road's top over the ground: clears the ground's own triangles between the road's corners.
pub const LIFT: f64 = 3.0;
/// On terrain the brushes reach this far under the ground, so no gap opens over a crest.
pub const BURY: f64 = 16.0;
/// Units per texel for the textures that are not stretched, as the game's floors are made.
pub const SCALE: f64 = 0.25;
/// A straight piece may leave the curve by this much in plan and in height, and be this long at most.
const TOL_XY: f64 = 3.0;
const TOL_Z: f64 = 0.75;
/// On terrain the ground is levelled to the road's straight pieces, so they may leave the smoothed ground
/// further: a longer piece for a little more earth moved.
pub const TOL_GROUND: f64 = 8.0;
/// How far a piece on terrain may lean from level across the road, at either side.
const TOL_TILT: f64 = 3.0;
const MAX_PIECE: f64 = 256.0;
const MAX_TURN_DEG: f64 = 10.0;

/// The edge's width beside a road of this kind.
pub fn edge_width(edge: usize) -> f64 {
    EDGES.get(edge).map_or(0.0, |e| e.width)
}

/// A cross-section: the middle with the ground's height there, the direction in plan, the distance along
/// the road, the half width, and whether the ground is terrain (the brushes then reach into it).
#[derive(Clone, Debug)]
pub struct Station {
    pub c: V3,
    pub t: [f64; 2],
    pub s: f64,
    pub half: f64,
    pub soft: bool,
}

fn unit2(x: f64, y: f64) -> [f64; 2] {
    let l = (x * x + y * y).sqrt().max(1e-9);
    [x / l, y / l]
}

/// Which of the finely sampled middle line `fine` (z: the ground under the road there) become cross-sections:
/// the first and last, every clicked point (`knot`), where the ground changes from terrain to blocks, and
/// where a straight piece would leave the curve. On blocks a piece keeps within [`TOL_Z`] of them everywhere
/// under it; on terrain the ground is levelled to the pieces, so they only keep within [`TOL_GROUND`] of the
/// smoothed ground along the middle.
pub fn keep(fine: &[V3], half: &[f64], knot: &[bool], soft: &[bool]) -> Vec<usize> {
    let n = fine.len();
    if n < 2 {
        return Vec::new();
    }
    let tan = tangents(fine);
    let s = lengths(fine);
    let cos_turn = MAX_TURN_DEG.to_radians().cos();
    // the piece k..m stays within the tolerances of every fine sample between
    let fits = |k: usize, m: usize| -> bool {
        let (a, b) = (fine[k], fine[m]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt();
        if l > MAX_PIECE || tan[k][0] * tan[m][0] + tan[k][1] * tan[m][1] < cos_turn {
            return false;
        }
        let span = (s[m] - s[k]).max(1e-9);
        let tol_z = if soft[k] { TOL_GROUND } else { TOL_Z };
        // the piece's two triangles; on a slope in a bend they tilt across the road
        let side = |i: usize, off: f64| [fine[i][0] - tan[i][1] * off, fine[i][1] + tan[i][0] * off, fine[i][2]];
        let quad = [side(k, half[k]), side(m, half[m]), side(m, -half[m]), side(k, -half[k])];
        let halves = [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]];
        (k + 1..m).all(|q| {
            let p = fine[q];
            let off = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / l.max(1e-9);
            let f = (s[q] - s[k]) / span;
            let chord = a[2] + (b[2] - a[2]) * f;
            // on blocks the top keeps to them everywhere; on terrain it may lean, but only a little
            let (base, tol) = if soft[k] { (chord, TOL_TILT) } else { (p[2], TOL_Z) };
            off <= TOL_XY
                && (p[2] - chord).abs() <= tol_z
                && (half[q] - (half[k] + (half[m] - half[k]) * f)).abs() <= 1.0
                && [-0.9, 0.0, 0.9].iter().all(|w| {
                    let x = side(q, w * half[q]);
                    halves.iter().find_map(|t| over(t, x[0], x[1])).is_none_or(|z| (z - base).abs() <= tol)
                })
        })
    };
    let mut keep = vec![0usize];
    let mut k = 0;
    let mut j = 1;
    while j < n {
        if j + 1 < n && !knot[j] && soft[j] == soft[k] && soft[j + 1] == soft[j] && fits(k, j + 1) {
            j += 1;
            continue;
        }
        keep.push(j);
        k = j;
        j = k + 1;
    }
    keep
}

/// The height of the triangle `t` over (x, y), when (x, y) is inside it in plan.
fn over(t: &[V3; 3], x: f64, y: f64) -> Option<f64> {
    let d = cross2(t[0], t[1], t[2]);
    if d.abs() < 1e-9 {
        return None;
    }
    let p = [x, y, 0.0];
    let (u, v) = (cross2(t[0], p, t[2]) / d, cross2(t[0], t[1], p) / d);
    (u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6).then(|| t[0][2] + (t[1][2] - t[0][2]) * u + (t[2][2] - t[0][2]) * v)
}

fn tangents(fine: &[V3]) -> Vec<[f64; 2]> {
    let n = fine.len();
    (0..n)
        .map(|i| {
            let (a, b) = (fine[i.saturating_sub(1)], fine[(i + 1).min(n - 1)]);
            unit2(b[0] - a[0], b[1] - a[1])
        })
        .collect()
}

fn lengths(fine: &[V3]) -> Vec<f64> {
    let mut s = vec![0.0; fine.len()];
    for i in 1..fine.len() {
        let (a, b) = (fine[i - 1], fine[i]);
        s[i] = s[i - 1] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    }
    s
}

/// The heights of `fine` as the straight pieces between its cross-sections give them.
pub fn profile_of(fine: &[V3], keep: &[usize]) -> Vec<f64> {
    let s = lengths(fine);
    let mut z: Vec<f64> = fine.iter().map(|p| p[2]).collect();
    for w in keep.windows(2) {
        let (a, b) = (w[0], w[1]);
        let span = (s[b] - s[a]).max(1e-9);
        for i in a + 1..b {
            z[i] = fine[a][2] + (fine[b][2] - fine[a][2]) * (s[i] - s[a]) / span;
        }
    }
    z
}

/// Cross-sections along the finely sampled middle line `fine` ([`keep`] says where).
pub fn stations(fine: &[V3], half: &[f64], knot: &[bool], soft: &[bool]) -> Vec<Station> {
    stations_at(fine, half, soft, &keep(fine, half, knot, soft))
}

pub fn stations_at(fine: &[V3], half: &[f64], soft: &[bool], keep: &[usize]) -> Vec<Station> {
    let tan = tangents(fine);
    let s = lengths(fine);
    keep.iter().map(|&i| Station { c: fine[i], t: tan[i], s: s[i], half: half[i], soft: soft[i] }).collect()
}

/// One brush of the road: its top corners counter-clockwise in plan, their texture coordinates in texels,
/// which of its edges (corner i to i + 1) show (the road's sides and ends), its material and its bottom.
/// A triangle, or a longer convex piece where neighbouring triangles lie in one plane and one texture mapping.
#[derive(Clone, Debug)]
pub struct Piece {
    pub p: Vec<V3>,
    pub uv: Vec<[f64; 2]>,
    pub shows: Vec<bool>,
    pub mat: &'static str,
    pub bottom: f64,
    /// The top over the ground it is laid on, at its inner edge: the ground under a sloped shoulder slopes with it.
    pub lift: f64,
    pub part: Part,
}

/// Corners land on quarter units: two pieces meeting at a corner then name it with the same numbers.
fn q(v: f64) -> f64 {
    (v * 4.0).round() / 4.0
}

fn cross2(a: V3, b: V3, c: V3) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// A merged piece's texture may leave its corners' coordinates by this many texels.
const MERGE_UV: f64 = 2.0;

/// How loosely a band's pieces are joined: how far a corner may sit off the joined piece's plane (it is put on
/// the plane, so neighbours may then meet with a step that high), and how far the piece may reach past the
/// band's edge on the inside of a bend.
#[derive(Clone, Copy)]
struct Fit {
    flat: f64,
    sag: f64,
}

/// The road: corners on quarter units, so a quarter is no step at all.
const ROAD_FIT: Fit = Fit { flat: 0.25, sag: 1.0 };
/// A kerb or shoulder: a narrow band, its texture with no direction.
const EDGE_FIT: Fit = Fit { flat: 0.4, sag: 6.0 };

/// Three corners of a convex piece, in its own order, that span it best: its plane and mapping come from them.
fn spine(p: &[V3]) -> [usize; 3] {
    let n = p.len();
    if n == 3 {
        return [0, 1, 2];
    }
    let d2 = |a: V3, b: V3| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let b = (1..n).max_by(|x, y| d2(p[0], p[*x]).total_cmp(&d2(p[0], p[*y]))).unwrap_or(1);
    let c = (1..n).filter(|k| *k != b).max_by(|x, y| cross2(p[0], p[b], p[*x]).abs().total_cmp(&cross2(p[0], p[b], p[*y]).abs())).unwrap_or(2);
    let mut v = [0, b, c];
    v.sort();
    v
}

/// The top plane z(x, y) = a x + b y + c through three corners.
fn plane(p: [V3; 3]) -> Option<[f64; 3]> {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    if n[2].abs() < 1e-9 {
        return None;
    }
    Some([-n[0] / n[2], -n[1] / n[2], (n[0] * p[0][0] + n[1] * p[0][1] + n[2] * p[0][2]) / n[2]])
}

/// The polygon `corners` (counter-clockwise, with texture coordinates and edge flags) as one piece, when it is
/// convex, flat within `fit.flat` and mapped within [`MERGE_UV`]; corners in a straight line are dropped.
fn merged(corners: &[(V3, [f64; 2], bool)], mat: &'static str, bottom_off: f64, lift: f64, fit: Fit, part: Part) -> Option<Piece> {
    let mut c: Vec<(V3, [f64; 2], bool)> = Vec::with_capacity(corners.len());
    for x in corners {
        if c.last().is_none_or(|l: &(V3, [f64; 2], bool)| (l.0[0] - x.0[0]).abs() > 0.01 || (l.0[1] - x.0[1]).abs() > 0.01) {
            c.push(*x);
        }
    }
    while c.len() > 1 && (c[0].0[0] - c[c.len() - 1].0[0]).abs() <= 0.01 && (c[0].0[1] - c[c.len() - 1].0[1]).abs() <= 0.01 {
        c.pop();
    }
    // a corner in line with its neighbours, or set in on the inside of a bend, goes: the piece takes the
    // straight edge past it, at most `fit.sag` over the band's own edge, where the band beside covers it anyway
    let mut k = 0;
    while c.len() > 3 && k < c.len() {
        let n = c.len();
        let (a, b, d) = (c[(k + n - 1) % n].0, c[k].0, c[(k + 1) % n].0);
        let la = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let lb = ((d[0] - b[0]).powi(2) + (d[1] - b[1]).powi(2)).sqrt();
        if cross2(a, b, d) <= 0.02 * la.max(lb) {
            let flag = c[(k + n - 1) % n].2 || c[k].2;
            c[(k + n - 1) % n].2 = flag;
            c.remove(k);
            k = k.saturating_sub(1);
        } else {
            k += 1;
        }
    }
    let n = c.len();
    if n < 3 {
        return None;
    }
    let p: Vec<V3> = c.iter().map(|x| x.0).collect();
    let area: f64 = (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>() / 2.0;
    if area <= 4.0 || (0..n).any(|i| cross2(p[i], p[(i + 1) % n], p[(i + 2) % n]) <= 1e-6) {
        return None;
    }
    // every corner left out lies inside, within `fit.sag` of an edge
    let edge_gap = |v: V3| (0..n).map(|i| crate::points::seg_dist(p[i], p[(i + 1) % n], v[0], v[1]).0).fold(f64::MAX, f64::min);
    let inside = |v: V3| (0..n).all(|i| cross2(p[i], p[(i + 1) % n], v) >= -0.05);
    if corners.iter().any(|(v, _, _)| !inside(*v) || edge_gap(*v) > fit.sag) {
        return None;
    }
    let sp = spine(&p);
    let three = [p[sp[0]], p[sp[1]], p[sp[2]]];
    let pl = plane(three)?;
    let (ua, va) = (axis(three, [c[sp[0]].1[0], c[sp[1]].1[0], c[sp[2]].1[0]])?, axis(three, [c[sp[0]].1[1], c[sp[1]].1[1], c[sp[2]].1[1]])?);
    let ok = corners.iter().all(|(v, t, _)| {
        let z = pl[0] * v[0] + pl[1] * v[1] + pl[2];
        let w = [v[0], v[1], z];
        (z - v[2]).abs() <= fit.flat && (dot(ua.0, w) + ua.1 - t[0]).abs() <= MERGE_UV && (dot(va.0, w) + va.1 - t[1]).abs() <= MERGE_UV
    });
    if !ok {
        return None;
    }
    // the top is the plane through the spine; the other corners are where it passes over them
    let p: Vec<V3> = p.iter().map(|v| [v[0], v[1], pl[0] * v[0] + pl[1] * v[1] + pl[2]]).collect();
    let low = p.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
    Some(Piece { p, uv: c.iter().map(|x| x.1).collect(), shows: c.iter().map(|x| x.2).collect(), mat, bottom: low - bottom_off, lift, part })
}

/// How far a line may lie from the middle on each side of every cross-section, left then right: on the inside of
/// a bend no further than most of its radius, or the line would run backwards.
fn room(st: &[Station]) -> Vec<[f64; 2]> {
    let n = st.len();
    let mut out = vec![[f64::MAX; 2]; n];
    for i in 0..n.saturating_sub(1) {
        let (a, b) = (&st[i], &st[i + 1]);
        let turn = (a.t[0] * b.t[1] - a.t[1] * b.t[0]).atan2(a.t[0] * b.t[0] + a.t[1] * b.t[1]);
        if turn.abs() < 1e-4 {
            continue;
        }
        let chord = ((b.c[0] - a.c[0]).powi(2) + (b.c[1] - a.c[1]).powi(2)).sqrt();
        let r = chord / (2.0 * (turn.abs() / 2.0).sin()) * 0.95;
        let side = if turn > 0.0 { 0 } else { 1 };
        out[i][side] = out[i][side].min(r);
        out[i + 1][side] = out[i + 1][side].min(r);
    }
    out
}

/// The band between offsets `a` and `b` from the middle (each `f` half widths plus `k` units, left
/// positive; `a` right of `b`), its top `base` over the ground and `rise` over the road's top at `a` and at `b`:
/// triangles, joined into longer pieces where they lie in one plane. `uv` maps a corner from its offset, its
/// cross-section, its place and how far its own line has run from the start. `tight` is set where the inside of a
/// bend is too tight for the band and it was drawn in there.
#[allow(clippy::too_many_arguments)]
fn strip(st: &[Station], a: (f64, f64), b: (f64, f64), rise: [f64; 2], base: f64, mat: &'static str, uv: &dyn Fn(f64, &Station, V3, f64) -> [f64; 2], fit: Fit, part: Part, tight: &mut bool, out: &mut Vec<Piece>) {
    let n = st.len();
    if n < 2 {
        return;
    }
    // over the ground by as much at every corner: the ground under a sloped top slopes with it, and the brush
    // reaches down to it
    let lift = base + rise[0].max(rise[1]);
    let thick = lift.max(2.0);
    let room = room(st);
    // a line beside the middle; on the inside of a bend it is drawn in to the bend's radius, and should it still
    // run backwards it stops there until the bend lets it go on
    let line = |f: f64, k: f64, rise: f64, tight: &mut bool| -> Vec<(V3, f64, f64)> {
        let mut out: Vec<(V3, f64, f64)> = Vec::with_capacity(n);
        for (i, x) in st.iter().enumerate() {
            let want = f * x.half + k;
            let off = want.clamp(-room[i][1], room[i][0]);
            if (off - want).abs() > 1.0 {
                *tight = true;
            }
            let p = [q(x.c[0] - x.t[1] * off), q(x.c[1] + x.t[0] * off), q(x.c[2] + base + rise)];
            match out.last() {
                Some(&(l, _, run)) if i > 0 && (p[0] - l[0]) * x.t[0] + (p[1] - l[1]) * x.t[1] <= 0.5 => out.push((l, off, run)),
                Some(&(l, _, run)) => out.push((p, off, run + ((p[0] - l[0]).powi(2) + (p[1] - l[1]).powi(2)).sqrt())),
                None => out.push((p, off, x.s)),
            }
        }
        out
    };
    let (la, lb) = (line(a.0, a.1, rise[0], tight), line(b.0, b.1, rise[1], tight));
    let area = |t: [V3; 3]| cross2(t[0], t[1], t[2]) / 2.0;
    let bury = |i: usize| if st[i].soft || st[i + 1].soft { BURY } else { 0.0 };
    let corner = |p: (V3, f64, f64), x: &Station| (p.0, uv(p.1, x, p.0, p.2));
    // each segment's two triangles; None where the segment folds and is left out
    let mut segs: Vec<Option<Vec<Piece>>> = Vec::with_capacity(n - 1);
    // an edge or band the bend leaves almost no room for would only be a sliver bunched up there: it is left out,
    // and the pieces on either side show their ends. The surface is never left out.
    let lost = |k: usize| {
        let want = ((a.0 - b.0) * st[k].half + (a.1 - b.1)).abs();
        let have = ((la[k].0[0] - lb[k].0[0]).powi(2) + (la[k].0[1] - lb[k].0[1]).powi(2)).sqrt();
        part != Part::Road && want > 1.0 && have < (want * 0.1).max(2.0)
    };
    let ok = |w: &[([(V3, [f64; 2]); 3], [bool; 3]); 2]| {
        let ar: Vec<f64> = w.iter().map(|(t, _)| area([t[0].0, t[1].0, t[2].0])).collect();
        ar.iter().all(|x| *x > 4.0 || x.abs() <= 4.0) && ar.iter().any(|x| *x > 4.0)
    };
    let quad = |i: usize, start: bool, end: bool| {
        let (x0, x1) = (&st[i], &st[i + 1]);
        let (pa, pb, pc, pd) = (corner(la[i], x0), corner(la[i + 1], x1), corner(lb[i + 1], x1), corner(lb[i], x0));
        // two ways to split the quad: the diagonal a–c, or b–d when that one folds
        let ways: [[([(V3, [f64; 2]); 3], [bool; 3]); 2]; 2] = [
            [([pa, pb, pc], [true, end, false]), ([pa, pc, pd], [false, true, start])],
            [([pa, pb, pd], [true, false, start]), ([pb, pc, pd], [end, true, false])],
        ];
        ways.into_iter().find(|w| ok(w))
    };
    let gone: Vec<bool> = (0..n - 1).map(|i| lost(i) || lost(i + 1) || quad(i, false, false).is_none()).collect();
    let open_start = |i: usize| i == 0 || gone[i - 1];
    let open_end = |i: usize| i + 2 == n || gone[i + 1];
    for i in 0..n - 1 {
        if gone[i] {
            segs.push(None);
            continue;
        }
        let Some(way) = quad(i, open_start(i), open_end(i)) else {
            segs.push(None);
            continue;
        };
        let mut two = Vec::with_capacity(2);
        for (t, shows) in way {
            let p = [t[0].0, t[1].0, t[2].0];
            if area(p) <= 4.0 {
                continue;
            }
            let low = p.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
            two.push(Piece { p: p.to_vec(), uv: vec![t[0].1, t[1].1, t[2].1], shows: shows.to_vec(), mat, bottom: low - thick - bury(i), lift, part });
        }
        segs.push(Some(two));
    }
    // segments i..=j as one polygon: the left line forward, the right line back
    let run = |i: usize, j: usize| -> Option<Piece> {
        if (i..=j).any(|k| segs[k].as_ref().is_none_or(|t| t.len() != 2)) {
            return None;
        }
        let mut c: Vec<(V3, [f64; 2], bool)> = Vec::with_capacity(2 * (j - i + 2));
        for k in i..=j + 1 {
            // the edge from this corner on: along the side, or across the end
            let shows = if k <= j { true } else { open_end(j) };
            let x = corner(la[k], &st[k]);
            c.push((x.0, x.1, shows));
        }
        for k in (i..=j + 1).rev() {
            let shows = if k > i { true } else { open_start(i) };
            let x = corner(lb[k], &st[k]);
            c.push((x.0, x.1, shows));
        }
        let b = (i..=j).map(bury).fold(0.0, f64::max);
        merged(&c, mat, thick + b, lift, fit, part)
    };
    let mut i = 0;
    while i < n - 1 {
        let Some(two) = segs[i].as_ref() else {
            i += 1;
            continue;
        };
        let Some(mut best) = run(i, i) else {
            out.extend(two.iter().cloned());
            i += 1;
            continue;
        };
        let mut j = i;
        while j + 1 < n - 1 {
            match run(i, j + 1) {
                Some(p) => {
                    best = p;
                    j += 1;
                }
                None => break,
            }
        }
        out.push(best);
        i = j + 1;
    }
}

/// Whether the surface runs whole from end to end: the middle line lies on it all the way.
pub fn surface_whole(st: &[Station], pieces: &[Piece]) -> bool {
    let road: Vec<&Piece> = pieces.iter().filter(|t| t.part == Part::Road).collect();
    st.windows(2).all(|w| {
        let m = [(w[0].c[0] + w[1].c[0]) / 2.0, (w[0].c[1] + w[1].c[1]) / 2.0];
        road.iter().any(|t| covers(&t.p, m))
    })
}

/// Whether the convex outline `p` (from above, either way round) holds `q`.
fn covers(p: &[V3], q: [f64; 2]) -> bool {
    let n = p.len();
    let (mut pos, mut neg) = (false, false);
    for i in 0..n {
        let (a, b) = (p[i], p[(i + 1) % n]);
        let c = (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
        pos |= c > 1e-6;
        neg |= c < -1e-6;
    }
    !(pos && neg)
}

/// The road's brushes with the ready materials and nothing set: the surface `surface` across the road and,
/// when `edge` asks, a kerb or shoulder strip on each side.
#[cfg(test)]
pub fn tris(st: &[Station], surface: usize, edge: usize) -> Vec<Piece> {
    let more = More::default();
    build(st, &Cfg { surface, edge, own: Own::default(), more: &more, bands: &[] }, &|_| [512.0, 512.0]).0
}

/// Where a corner's texture coordinate (texels) comes from, for a part laid between offsets `a` and `b`, as wide
/// as `wide` on the mean, its texture `tex` texels.
///
/// Along the road the coordinate goes by how far the corner's own line has run, so in a bend the outer edge
/// runs ahead of the inner one: a segment's two edges are then parallel and its four corners lie on one
/// mapping, and painted dashes keep their spacing along their line. Stretched over the width, across is a share
/// of the width wherever the road widens. On the map's grid every piece has the same mapping, so a piece joins
/// its neighbours across a bend: the cheapest way for a texture that shows no direction.
fn mapper(lay: Lay, fit: bool, along: bool, tex: [f64; 2], wide: f64, a: (f64, f64), b: (f64, f64)) -> impl Fn(f64, &Station, V3, f64) -> [f64; 2] {
    let fit = fit && along;
    let wide = wide.max(1.0);
    let tex = tex_for(lay, fit, tex);
    let turn = turn_for(lay, fit);
    let [length, across] = tile(lay, fit, tex, wide);
    let (sin, cos) = turn.to_radians().sin_cos();
    move |off, x, p, run| {
        let (l, c) = if along {
            let c = if fit {
                let (oa, ob) = (a.0 * x.half + a.1, b.0 * x.half + b.1);
                (off - oa) / (ob - oa).max(1e-9) * wide
            } else {
                off
            };
            (run, c)
        } else {
            (-p[1], p[0])
        };
        let (l, c) = (l + lay.shift[0], c + lay.shift[1]);
        let (u, v) = (c * cos - l * sin, c * sin + l * cos);
        [u / across * tex[0], v / length * tex[1]]
    }
}

/// The texture size a part is laid by. One stretched over the width and never laid by hand keeps the size every
/// road had before textures could be laid: 512 square, so an old road looks as it did.
pub fn tex_for(lay: Lay, fit: bool, tex: [f64; 2]) -> [f64; 2] {
    if fit && lay == Lay::default() { [512.0, 512.0] } else { tex }
}

/// The turn a part is laid at: stretched over the width only a quarter turn keeps one tile across.
pub fn turn_for(lay: Lay, fit: bool) -> f64 {
    if fit { (lay.turn / 90.0).round().rem_euclid(4.0) * 90.0 } else { lay.turn }
}

/// One tile's size, as the texture's own length (its v) and width (its u), in units, of a part `wide` units wide
/// whose texture is `tex` texels: as set, or stretched over the width, or at the floors' scale. Stretched over the
/// width and turned a quarter, the texture's length lies across and fills the width.
pub fn tile(lay: Lay, fit: bool, tex: [f64; 2], wide: f64) -> [f64; 2] {
    let wide = wide.max(1.0);
    if fit {
        let aspect = tex[1] / tex[0].max(1.0);
        let set = (lay.size[0] > 0.0).then_some(lay.size[0]);
        return if (turn_for(lay, fit) / 90.0) as i64 % 2 == 1 { [wide, set.unwrap_or(wide / aspect.max(1e-6))] } else { [set.unwrap_or(wide * aspect), wide] };
    }
    let across = if lay.size[1] > 0.0 { lay.size[1] } else { tex[0] * SCALE };
    let length = if lay.size[0] > 0.0 { lay.size[0] } else { tex[1] * SCALE };
    [length, across]
}

/// One tile's size along the road and across it, as the card shows it.
pub fn tile_on_road(lay: Lay, fit: bool, tex: [f64; 2], wide: f64) -> [f64; 2] {
    let t = tile(lay, fit, tex_for(lay, fit, tex), wide);
    if fit && (turn_for(lay, fit) / 90.0) as i64 % 2 == 1 { [t[1], t[0]] } else { t }
}

/// One part: the band between `a` and `b`, laid with `lay` over the part's own way (`fit`, `along`).
#[allow(clippy::too_many_arguments)]
fn part(st: &[Station], a: (f64, f64), b: (f64, f64), rise: [f64; 2], base: f64, mat: &'static str, lay: Lay, fit: bool, along: bool, tex: [f64; 2], how: Fit, which: Part, tight: &mut bool, out: &mut Vec<Piece>) {
    if st.len() < 2 {
        return;
    }
    let wide = st.iter().map(|x| (b.0 - a.0) * x.half + (b.1 - a.1)).sum::<f64>() / st.len() as f64;
    let uv = mapper(lay, lay.fit.unwrap_or(fit), lay.along.unwrap_or(along), tex, wide, a, b);
    strip(st, a, b, rise, base, mat, &uv, how, which, tight, out);
}

/// The road's brushes: the surface, a kerb or shoulder on each side that has one, and the bands outward from
/// them. `tex` gives a material's texture size in texels. Also the parts drawn in on the inside of a bend too tight
/// for them.
pub fn build(st: &[Station], c: &Cfg, tex: &dyn Fn(&str) -> [f64; 2]) -> (Vec<Piece>, Vec<Part>) {
    let mut out = Vec::with_capacity(st.len() * 2);
    let mut tight: Vec<Part> = Vec::new();
    let base = c.more.lift.clamp(*LIFT_RANGE.start(), *LIFT_RANGE.end());
    let (mat, fit, along) = c.surface_look();
    let mut t = false;
    part(st, (-1.0, 0.0), (1.0, 0.0), [0.0, 0.0], base, mat, c.more.lay("road"), fit, along, tex(mat), ROAD_FIT, Part::Road, &mut t, &mut out);
    if t {
        tight.push(Part::Road);
    }
    let mut reach = [0.0; 2];
    for right in [true, false] {
        let Some(s) = c.side(right) else { continue };
        let mat = c.side_mat(&s);
        let w = s.width;
        // `rise` is inner then outer; the band goes from its right line to its left one
        let (a, b, rise) = if right { ((-1.0, -w), (-1.0, 0.0), [s.rise[1], s.rise[0]]) } else { ((1.0, 0.0), (1.0, w), s.rise) };
        let which = if s.part == "edge_r" { Part::EdgeR } else { Part::Edge };
        let mut t = false;
        part(st, a, b, rise, base, mat, s.lay, false, s.mat.is_some(), tex(mat), EDGE_FIT, which, &mut t, &mut out);
        if t && !tight.contains(&which) {
            tight.push(which);
        }
        reach[right as usize] = w;
    }
    let (mut l, mut r) = (reach[0], reach[1]);
    for band in c.bands {
        let w = band.width.clamp(*BAND_WIDTH.start(), *BAND_WIDTH.end());
        let rise = band.rise.clamp(*BAND_RISE.start(), *BAND_RISE.end());
        let gap = band.gap.clamp(*BAND_GAP.start(), *BAND_GAP.end());
        let mat = band.mat.as_deref().map_or_else(|| band_default(rise), intern);
        let along = band.mat.is_some();
        let mut t = false;
        if band.left {
            part(st, (1.0, l + gap), (1.0, l + gap + w), [rise, rise], base, mat, band.lay, false, along, tex(mat), EDGE_FIT, Part::Band(band.id), &mut t, &mut out);
            l += gap + w;
        } else {
            part(st, (-1.0, -(r + gap + w)), (-1.0, -(r + gap)), [rise, rise], base, mat, band.lay, false, along, tex(mat), EDGE_FIT, Part::Band(band.id), &mut t, &mut out);
            r += gap + w;
        }
        if t {
            tight.push(Part::Band(band.id));
        }
    }
    (out, tight)
}

/// The pieces' parts as runs, the way the record keeps them.
pub fn runs(pieces: &[Piece]) -> Vec<(Part, usize)> {
    let mut v: Vec<(Part, usize)> = Vec::new();
    for p in pieces {
        match v.last_mut() {
            Some((q, n)) if *q == p.part => *n += 1,
            _ => v.push((p.part, 1)),
        }
    }
    v
}

/// A strip along the road's outer edge, past its kerb or shoulder and any band before it on that side: a
/// pavement, a barrier, a second lane. `left` as seen going from the first point to the last.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    /// Stays with the band while others come and go; 0 before the band is in a road.
    pub id: u32,
    pub left: bool,
    pub width: f64,
    /// Its top over the road's top.
    pub rise: f64,
    pub mat: Option<String>,
    /// Free ground between it and what is before it on its side.
    pub gap: f64,
    pub lay: Lay,
}

impl Band {
    pub fn new(left: bool, width: f64, rise: f64) -> Band {
        Band { id: 0, left, width, rise, mat: None, gap: 0.0, lay: Lay::default() }
    }
}

pub const BAND_WIDTH: std::ops::RangeInclusive<f64> = 8.0..=512.0;
/// Lower than this and the band's top would sink to the ground the road is laid 3 units over.
pub const BAND_RISE: std::ops::RangeInclusive<f64> = -1.0..=96.0;
pub const BANDS_MAX: usize = 6;

/// A raised band is concrete like a kerb, a flat one gravel like a shoulder.
pub fn band_default(rise: f64) -> &'static str {
    if rise > 0.5 { KERB_MAT } else { SURFACES[3].mat }
}

/// One band as the record keeps it: `L:48:8:MATERIAL`.
fn band_text(b: &Band) -> String {
    format!("{}:{}:{}:{}", if b.left { "L" } else { "R" }, num(b.width), num(b.rise), b.mat.as_deref().map(enc).unwrap_or_default())
}

/// The bands as the record keeps them: `L:48:8:MATERIAL;R:32:0:;`.
pub fn bands_text(list: &[Band]) -> String {
    list.iter().map(|b| format!("{};", band_text(b))).collect()
}

/// [`bands_text`] read back. A broken entry is left out; a width or height that is no number takes the default.
pub fn parse_bands(s: &str) -> Vec<Band> {
    s.split(';')
        .filter_map(|x| {
            let mut it = x.trim().splitn(4, ':');
            let left = match it.next()? {
                "L" => true,
                "R" => false,
                _ => return None,
            };
            let n = |t: Option<&str>| t.and_then(|t| t.trim().parse::<f64>().ok()).filter(|x| x.is_finite());
            let width = n(it.next()).unwrap_or(64.0).clamp(*BAND_WIDTH.start(), *BAND_WIDTH.end());
            let rise = n(it.next()).unwrap_or(0.0).clamp(*BAND_RISE.start(), *BAND_RISE.end());
            let mat = it.next().map(str::trim).filter(|m| !m.is_empty()).map(dec);
            Some(Band { mat, ..Band::new(left, width, rise) })
        })
        .take(BANDS_MAX)
        .collect()
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The texture axis in the triangle's plane, and its shift, that give each corner its coordinate.
pub fn axis(p: [V3; 3], t: [f64; 3]) -> Option<(V3, f64)> {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let (g11, g12, g22) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let det = g11 * g22 - g12 * g12;
    if det.abs() < 1e-6 {
        return None;
    }
    let (d1, d2) = (t[1] - t[0], t[2] - t[0]);
    let (al, be) = ((d1 * g22 - d2 * g12) / det, (d2 * g11 - d1 * g12) / det);
    let v = [al * e1[0] + be * e2[0], al * e1[1] + be * e2[1], al * e1[2] + be * e2[2]];
    Some((v, t[0] - dot(v, p[0])))
}

/// The piece's texture axes: from its three spanning corners.
pub fn axes(t: &Piece) -> Option<((V3, f64), (V3, f64))> {
    let sp = spine(&t.p);
    let three = [t.p[sp[0]], t.p[sp[1]], t.p[sp[2]]];
    Some((axis(three, [t.uv[sp[0]][0], t.uv[sp[1]][0], t.uv[sp[2]][0]])?, axis(three, [t.uv[sp[0]][1], t.uv[sp[1]][1], t.uv[sp[2]][1]])?))
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

/// «[x y z shift] scale» for the axis `v`: the direction written whole, its length as the scale, so a
/// compiler that makes the direction whole gets the same mapping.
fn axis_text(v: V3, shift: f64) -> String {
    let l = dot(v, v).sqrt().max(1e-12);
    format!("[{:.6} {:.6} {:.6} {}] {:.6}", v[0] / l, v[1] / l, v[2] / l, num(shift), 1.0 / l)
}

/// The brush text of one piece: the top textured along the road, the sides that show with the road's
/// material, everything else nodraw. `side_ids` holds two more ids than the piece has corners.
pub fn tri_text(sid: u64, side_ids: &[u64], t: &Piece, nl: &str) -> String {
    let p = &t.p;
    let f = |v: V3| format!("({} {} {})", num(v[0]), num(v[1]), num(v[2]));
    let top = p.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
    let z0 = t.bottom;
    let at = |v: V3, z: f64| [v[0], v[1], z];
    let (ut, vt) = match axes(t) {
        Some(((u, us), (v, vs))) => (axis_text(u, us), axis_text(v, vs)),
        _ => ("[1 0 0 0] 0.25".to_string(), "[0 -1 0 0] 0.25".to_string()),
    };
    let sp = spine(p);
    let (a, b, c) = (p[sp[0]], p[sp[1]], p[sp[2]]);
    let mut sides: Vec<(String, &str, String, String)> = Vec::with_capacity(p.len() + 2);
    // a plane's normal is (p3 − p1) × (p2 − p1): corners counter-clockwise from above go in as a, c, b
    sides.push((format!("{} {} {}", f(a), f(c), f(b)), t.mat, ut, vt));
    sides.push((format!("{} {} {}", f(at(a, z0)), f(at(b, z0)), f(at(c, z0))), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25".into(), "[0 -1 0 0] 0.25".into()));
    for k in 0..p.len() {
        let (a, b) = (p[k], p[(k + 1) % p.len()]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
        sides.push((
            format!("{} {} {}", f(at(a, top)), f(at(b, top)), f(at(b, z0))),
            if t.shows[k] { t.mat } else { "TOOLS/TOOLSNODRAW" },
            format!("[{:.6} {:.6} 0 0] 0.25", d[0] / l, d[1] / l),
            "[0 0 -1 0] 0.25".into(),
        ));
    }
    let mut s = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for ((plane, mat, u, v), id) in sides.iter().zip(side_ids) {
        s.push_str(&format!(
            "\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{id}\"{nl}\t\t\t\"plane\" \"{plane}\"{nl}\t\t\t\"material\" \"{mat}\"{nl}\t\t\t\"uaxis\" \"{u}\"{nl}\t\t\t\"vaxis\" \"{v}\"{nl}\t\t\t\"rotation\" \"0\"{nl}\t\t\t\"lightmapscale\" \"16\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}\t\t}}{nl}"
        ));
    }
    s.push_str(&format!("\t}}{nl}"));
    s
}

/// The ground the pieces are laid on, found by place: a grid of buckets over their outlines.
pub struct Under<'a> {
    pieces: &'a [Piece],
    cell: f64,
    grid: std::collections::HashMap<(i64, i64), Vec<usize>>,
}

impl<'a> Under<'a> {
    pub fn new(pieces: &'a [Piece]) -> Self {
        let cell = 256.0;
        let mut grid: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
        for (i, t) in pieces.iter().enumerate() {
            let (lo, hi) = t.p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), v| ([l[0].min(v[0]), l[1].min(v[1])], [h[0].max(v[0]), h[1].max(v[1])]));
            for gx in (lo[0] / cell).floor() as i64..=(hi[0] / cell).floor() as i64 {
                for gy in (lo[1] / cell).floor() as i64..=(hi[1] / cell).floor() as i64 {
                    grid.entry((gx, gy)).or_default().push(i);
                }
            }
        }
        Self { pieces, cell, grid }
    }

    /// The ground's height at (x, y): under a piece, its top less its lift; beside the road, the nearest
    /// piece's plane carried out to at most `reach` units.
    pub fn z(&self, x: f64, y: f64, reach: f64) -> Option<f64> {
        let r = (reach / self.cell).ceil() as i64;
        let (cx, cy) = ((x / self.cell).floor() as i64, (y / self.cell).floor() as i64);
        let mut best: Option<(f64, usize)> = None;
        for gx in cx - r..=cx + r {
            for gy in cy - r..=cy + r {
                for &i in self.grid.get(&(gx, gy)).into_iter().flatten() {
                    let p = &self.pieces[i].p;
                    let n = p.len();
                    let d = if (0..n).all(|k| cross2(p[k], p[(k + 1) % n], [x, y, 0.0]) >= 0.0) {
                        0.0
                    } else {
                        (0..n).map(|k| crate::points::seg_dist(p[k], p[(k + 1) % n], x, y).0).fold(f64::MAX, f64::min)
                    };
                    if d <= reach && best.is_none_or(|b| d < b.0) {
                        best = Some((d, i));
                    }
                }
            }
        }
        let t = &self.pieces[best?.1];
        let sp = spine(&t.p);
        let pl = plane([t.p[sp[0]], t.p[sp[1]], t.p[sp[2]]])?;
        Some(pl[0] * x + pl[1] * y + pl[2] - t.lift)
    }
}

/// The text without its ids and textures: two pieces that read the same stand in the same place.
pub fn geo_of(text: &str) -> String {
    text.lines()
        .map(str::trim)
        // the faces' planes and the blocks' make-up; lightmap scale and the like are the owner's and stay
        .filter(|l| !l.starts_with('"') || l.starts_with("\"plane\""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `old` with the materials and texture axes of `new`, a piece in the same place: its ids and everything else in
/// its text stay. None when the two do not have the same faces.
pub fn retexture(old: &str, new: &str) -> Option<String> {
    let keys = ["\"material\"", "\"uaxis\"", "\"vaxis\""];
    let mut want: [Vec<&str>; 3] = Default::default();
    for l in new.lines().map(str::trim) {
        for (k, key) in keys.iter().enumerate() {
            if l.starts_with(key) {
                want[k].push(l);
            }
        }
    }
    let mut at = [0usize; 3];
    let mut out = String::with_capacity(old.len());
    for line in old.split_inclusive('\n') {
        let body = line.trim_end_matches(['\r', '\n']);
        let t = body.trim_start();
        match keys.iter().position(|key| t.starts_with(key)) {
            Some(k) => {
                let w = want[k].get(at[k])?;
                at[k] += 1;
                out.push_str(&body[..body.len() - t.len()]);
                out.push_str(w);
                out.push_str(&line[body.len()..]);
            }
            None => out.push_str(line),
        }
    }
    (at[0] == want[0].len() && at[1] == want[1].len() && at[2] == want[2].len()).then_some(out)
}

/// The text without its ids: two pieces that read the same are the same piece.
pub fn shape_of(text: &str) -> String {
    text.lines().filter(|l| !l.trim_start().starts_with("\"id\"")).map(str::trim).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road through `pts` over ground `ground(x, y)`, as the editor lays it: the curve, the stations, the
    /// triangles.
    fn road(pts: &[V3], width: f64, ground: &dyn Fn(f64, f64) -> f64, surface: usize, edge: usize) -> (Vec<V3>, Vec<Station>, Vec<Piece>) {
        road_on(pts, width, ground, surface, edge, true)
    }

    /// The same on blocks (`soft` false) or terrain.
    fn road_on(pts: &[V3], width: f64, ground: &dyn Fn(f64, f64) -> f64, surface: usize, edge: usize, soft: bool) -> (Vec<V3>, Vec<Station>, Vec<Piece>) {
        let c = crate::points::curve(pts, &vec![width; pts.len()], false, 16.0);
        let fine: Vec<V3> = c.iter().map(|(p, _)| [p[0], p[1], ground(p[0], p[1])]).collect();
        let half: Vec<f64> = c.iter().map(|x| x.1 / 2.0).collect();
        let knot: Vec<bool> = c.iter().map(|(p, _)| pts.iter().any(|q| (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6)).collect();
        let st = stations(&fine, &half, &knot, &vec![soft; fine.len()]);
        let t = tris(&st, surface, edge);
        (fine, st, t)
    }

    fn s_curve() -> Vec<V3> {
        vec![[0.0, 0.0, 0.0], [900.0, 500.0, 0.0], [1800.0, -300.0, 0.0], [2600.0, 400.0, 0.0], [3000.0, 1400.0, 0.0]]
    }

    fn hill(x: f64, y: f64) -> f64 {
        300.0 * (-((x - 1500.0).powi(2) + (y - 100.0).powi(2)) / 900.0f64.powi(2)).exp()
    }

    fn seg_dist(p: [f64; 2], line: &[V3]) -> f64 {
        line.windows(2).map(|w| crate::points::seg_dist(w[0], w[1], p[0], p[1]).0).fold(f64::MAX, f64::min)
    }

    fn inside(t: &Piece, x: f64, y: f64) -> bool {
        let c = |a: V3, b: V3| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        let n = t.p.len();
        (0..n).all(|k| c(t.p[k], t.p[(k + 1) % n]) > 1e-9)
    }

    #[test]
    fn width_stays_the_same_in_bends() {
        let (fine, st, _) = road(&s_curve(), 256.0, &|_, _| 0.0, 1, 0);
        assert!(st.len() > 10 && st.len() < fine.len() / 2, "{} stations of {} samples", st.len(), fine.len());
        // the edges, corners and the middles of their straight pieces, are half the width from the middle line
        let mut tr = Vec::new();
        strip(&st, (-1.0, 0.0), (1.0, 0.0), [0.0, 0.0], LIFT, "X", &|o, x, _, _| [o, x.s], ROAD_FIT, Part::Road, &mut false, &mut tr);
        let mut worst: f64 = 0.0;
        for t in &tr {
            for (k, show) in t.shows.iter().enumerate() {
                let (a, b) = (t.p[k], t.p[(k + 1) % t.p.len()]);
                // the side edges only: the ends are across the road
                if !show || (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0 || st.iter().take(1).chain(st.last()).any(|x| crate::points::seg_dist(a, b, x.c[0], x.c[1]).0 < 1.0) {
                    continue;
                }
                for f in [0.0, 0.5, 1.0] {
                    let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                    worst = worst.max((seg_dist(p, &fine) - 128.0).abs());
                }
            }
        }
        // the middle line keeps within TOL_XY of the curve, the edge a little more where the bend turns it
        assert!(worst < TOL_XY + 0.5, "the edge strays {worst} units from half the width");
    }

    #[test]
    fn pieces_neither_gap_nor_overlap() {
        let pts = s_curve();
        let (fine, st, tr) = road(&pts, 256.0, &hill, 0, 0);
        let (lo, hi) = fine.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
        let (end0, end1) = (st[0].c, st[st.len() - 1].c);
        let (mut inner, mut once, mut outer, mut stray) = (0, 0, 0, 0);
        let mut y = lo[1] - 300.0;
        while y < hi[1] + 300.0 {
            let mut x = lo[0] - 300.0;
            while x < hi[0] + 300.0 {
                let d = seg_dist([x, y], &fine);
                // clear of the square ends
                let clear = (x - end0[0]).hypot(y - end0[1]) > 200.0 && (x - end1[0]).hypot(y - end1[1]) > 200.0;
                let n = tr.iter().filter(|t| inside(t, x, y)).count();
                if clear && d < 128.0 - 3.0 {
                    inner += 1;
                    once += (n == 1) as usize;
                }
                if clear && d > 128.0 + 3.0 {
                    outer += 1;
                    stray += (n > 0) as usize;
                }
                x += 7.0;
            }
            y += 7.0;
        }
        assert!(inner > 5000, "{inner}");
        assert_eq!(once, inner, "{} of {inner} points under the road are not under exactly one piece", inner - once);
        assert_eq!(stray, 0, "{stray} of {outer} points off the road are under a piece");
    }

    #[test]
    fn texture_runs_on_across_every_joint() {
        for surface in 0..SURFACES.len() {
            let (_, st, tr) = road(&s_curve(), 300.0, &hill, surface, 1);
            let total = st.last().unwrap().s;
            // every corner shared by pieces gets the same texture coordinate from each of them
            let mut at: std::collections::HashMap<(i64, i64, i64, &str), Vec<[f64; 2]>> = std::collections::HashMap::new();
            for t in &tr {
                let (u, v) = axes(t).unwrap();
                for p in t.p.iter().copied() {
                    let key = ((p[0] * 4.0) as i64, (p[1] * 4.0) as i64, (p[2] * 4.0) as i64, t.mat);
                    at.entry(key).or_default().push([dot(u.0, p) + u.1, dot(v.0, p) + v.1]);
                }
            }
            let mut shared = 0;
            for list in at.values().filter(|l| l.len() > 1) {
                shared += 1;
                for w in list.windows(2) {
                    // a joined piece may sit a texel off where it meets a lone triangle
                    assert!((w[0][0] - w[1][0]).abs() <= 2.0 * MERGE_UV && (w[0][1] - w[1][1]).abs() <= 2.0 * MERGE_UV, "surface {surface}: {:?} vs {:?}", w[0], w[1]);
                }
            }
            assert!(shared > 50, "{shared}");
            // along the road the coordinate grows with the distance
            let along: Vec<f64> = st.iter().map(|x| x.s).collect();
            assert!(along.windows(2).all(|w| w[1] > w[0]) && total > 3000.0);
        }
    }

    #[test]
    fn the_road_lies_on_its_ground() {
        // on blocks the road keeps to them by itself; on terrain the ground is levelled to it
        let (fine, _, tr) = road_on(&s_curve(), 256.0, &hill, 1, 0, false);
        // the middle line's ground under the road's top, anywhere along it
        let (mut worst, mut lowest): (f64, f64) = (0.0, f64::MAX);
        for p in fine.iter().step_by(3) {
            let Some(t) = tr.iter().find(|t| inside(t, p[0] + 0.01, p[1] + 0.01)) else { continue };
            let (n, d) = {
                let (e1, e2) = (sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
                let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                (n, dot(n, t.p[0]))
            };
            let z = (d - n[0] * p[0] - n[1] * p[1]) / n[2];
            worst = worst.max((z - LIFT - p[2]).abs());
            lowest = lowest.min(z - p[2]);
        }
        // within two units of where it should lie, and always clear of the ground it was laid on
        assert!(worst < 2.0, "the road leaves its ground by {worst}");
        assert!(lowest > 1.0, "the road dips to {lowest} over its ground");
        let (_, _, tr) = road(&s_curve(), 256.0, &hill, 1, 0);
        assert!(tr.iter().all(|t| t.bottom < t.p.iter().map(|v| v[2]).fold(f64::MAX, f64::min) - LIFT - 1.0), "the brushes reach into the ground");
    }

    #[test]
    fn a_piece_is_a_sound_brush() {
        let (_, _, tr) = road(&s_curve(), 256.0, &hill, 0, 1);
        for t in tr.iter().step_by(7) {
            let ids: Vec<u64> = (2..4 + t.p.len() as u64).collect();
            let text = tri_text(1, &ids, t, "\n");
            let g = crate::scene::solid_geo(&crate::brushedit::parse(&text).expect("parses"));
            assert_eq!(g.planes.len(), t.p.len() + 2);
            for c in t.p.iter().copied() {
                for (n, d) in &g.planes {
                    assert!(n[0] * c[0] + n[1] * c[1] + n[2] * c[2] <= d + 0.01, "a plane faces in: {n:?} {d} at {c:?}");
                }
            }
            let top = t.p.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
            assert!((g.hi[2] - top).abs() < 0.01 && (g.lo[2] - t.bottom).abs() < 0.01, "{:?} {:?}", g.lo, g.hi);
        }
        // the kerb stands over the road, the shoulder just under it
        let kerb = tr.iter().filter(|t| t.mat == KERB_MAT).count();
        assert!(kerb > 0 && kerb * 2 >= tr.len() - kerb, "{kerb} of {}", tr.len());
    }

    /// Pieces per 100 m of a road laid as the editor lays it on terrain: the ground cut into straight pieces
    /// and levelled to them first.
    fn per_100m(pts: &[V3], ground: &dyn Fn(f64, f64) -> f64, surface: usize, edge: usize) -> (f64, Vec<Piece>) {
        let c = crate::points::curve(pts, &vec![192.0; pts.len()], false, 16.0);
        let raw: Vec<V3> = c.iter().map(|(p, _)| [p[0], p[1], ground(p[0], p[1])]).collect();
        let half: Vec<f64> = c.iter().map(|x| x.1 / 2.0).collect();
        let knot: Vec<bool> = c.iter().map(|(p, _)| pts.iter().any(|q| (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6)).collect();
        let soft = vec![true; raw.len()];
        let h: Vec<f64> = raw.iter().map(|p| p[2]).collect();
        let even = crate::trail::even(&h, 192.0);
        let fine: Vec<V3> = raw.iter().zip(&even).map(|(p, z)| [p[0], p[1], *z]).collect();
        let cuts = keep(&fine, &half, &knot, &soft);
        let goal = profile_of(&fine, &cuts);
        let fine: Vec<V3> = fine.iter().zip(&goal).map(|(p, z)| [p[0], p[1], *z]).collect();
        let st = stations_at(&fine, &half, &soft, &cuts);
        let t = tris(&st, surface, edge);
        let metres = st.last().map_or(0.0, |x| x.s) / crate::populate::METRE as f64;
        (t.len() as f64 * 100.0 / metres.max(1.0), t)
    }

    #[test]
    fn a_road_costs_few_pieces() {
        let straight = [[0.0, 0.0, 0.0], [2600.0, 0.0, 0.0], [5249.0, 0.0, 0.0]];
        let bend = [[0.0, 0.0, 0.0], [1500.0, 300.0, 0.0], [2600.0, 1400.0, 0.0], [3000.0, 3000.0, 0.0]];
        // pieces per 100 m at most: the road alone, and with kerbs or shoulders. Laid as triangles at every
        // cross-section the same roads took 44 / 132, 52 / 156, 62 / 186 and 120 / 360; with the asphalt as two
        // triangles in every bend segment, 1 / 3, 7 / 19, 52 / 98 and 92 / 252.
        let cases: [(&str, &[V3], &dyn Fn(f64, f64) -> f64, [f64; 2]); 4] = [
            ("straight, flat", &straight, &|_, _| 0.0, [2.0, 4.0]),
            ("straight, even slope", &straight, &|x, _| x * 0.15, [6.0, 10.0]),
            ("bend, flat", &bend, &|_, _| 0.0, [28.0, 60.0]),
            ("s-curve over a hill", &s_curve(), &hill, [80.0, 220.0]),
        ];
        let mut over = Vec::new();
        for (name, pts, ground, budget) in cases {
            for surface in [0, 3] {
                for edge in 0..EDGES.len() {
                    let (n, t) = per_100m(pts, ground, surface, edge);
                    println!("{name}, surface {surface}, edge {edge}: {n:.0} pieces per 100 m ({} pieces)", t.len());
                    over.extend((n > budget[(edge > 0) as usize]).then(|| format!("{name}, surface {surface}, edge {edge}: {n:.0}")));
                }
            }
        }
        assert!(over.is_empty(), "over budget: {over:?}");
    }

    #[test]
    fn the_settings_read_back() {
        let ids = "11;12;13;";
        assert_eq!(more_text(&More::default(), &[Band::new(true, 64.0, 6.0)], ids), "", "an old road writes nothing new");
        let mut m = More { lift: 8.0, ease: Some(300.0), right: Some(2), ..Default::default() };
        m.rim = [Rim { width: Some(24.0), height: Some(10.0) }, Rim { width: Some(64.0), height: Some(4.0) }];
        m.set_lay("road", Lay { size: [128.0, 96.0], turn: 30.0, shift: [12.0, -8.0], fit: Some(false), along: Some(true) });
        m.set_lay("edge_r", Lay { along: Some(false), ..Default::default() });
        m.parts = vec![(Part::Road, 2), (Part::EdgeR, 1)];
        m.tight = vec![Part::Band(7)];
        m.extra = vec![("future".into(), "1 2".into())];
        let mut bands = vec![Band { id: 3, ..Band::new(true, 64.0, 6.0) }, Band { id: 7, gap: 32.0, lay: Lay { turn: 90.0, fit: Some(true), ..Default::default() }, mat: Some("A;B=C".into()), ..Band::new(false, 48.0, 0.0) }];
        let text = more_text(&m, &bands, ids);
        let mut back = parse_bands(&bands_text(&bands));
        assert_eq!(parse_more(&text, &mut back, ids), m, "{text}");
        assert_eq!(back[1], bands[1], "the band keeps its id, gap, texture and a name with ; and =");
        // a lay set back to the defaults leaves the record
        m.set_lay("road", Lay::default());
        bands.clear();
        assert!(!more_text(&m, &bands, ids).contains("lay.road"));
        // what is not understood is left at its default; an entry of a newer editor is kept as it is
        let got = parse_more("lift=abc;lay.road=1 2;b9.gap=4;zzz=1;lay.top=5", &mut [], "");
        assert_eq!(got.extra, vec![("zzz".to_string(), "1".to_string()), ("lay.top".to_string(), "5".to_string())]);
        assert_eq!(More { extra: Vec::new(), ..got }, More::default());
    }

    #[test]
    fn an_editor_that_knows_no_settings_does_not_get_them_mixed_up() {
        let ids = "1;2;3;";
        let b = |gap: f64, w: f64| Band { gap, ..Band::new(true, w, 6.0) };
        // two bands alike but for their gaps, and one with defaults only, ids not in a row: each keeps its own
        let mut bands = vec![Band { id: 4, ..b(16.0, 64.0) }, Band { id: 2, ..b(48.0, 64.0) }, Band { id: 9, ..b(0.0, 64.0) }];
        let text = more_text(&More::default(), &bands, ids);
        let mut back = parse_bands(&bands_text(&bands));
        parse_more(&text, &mut back, ids);
        assert_eq!(back, bands, "{text}");
        // the first band taken away by an editor that keeps only rh_bands: no gap goes to the wrong band
        bands.remove(0);
        let mut back = parse_bands(&bands_text(&bands));
        parse_more(&text, &mut back, ids);
        assert!(back.iter().all(|b| b.gap == 0.0) && back[0].id != back[1].id);
        // the road laid again by such an editor: its pieces are others, so is every setting
        let mut back = parse_bands(&bands_text(&bands));
        let m = parse_more(&format!("lift=9;{text}"), &mut back, "5;6;");
        assert!(m.stale && m.lift == LIFT && back[0].gap == 0.0);
        // the first version named bands by place
        let mut old = vec![b(0.0, 64.0), b(0.0, 96.0)];
        parse_more("b1.gap=24;", &mut old, ids);
        assert_eq!((old[0].gap, old[1].gap, old[0].id != old[1].id), (0.0, 24.0, true));
        // a band whose numbers are broken reads with the defaults, and the next one stays where it is
        let read = parse_bands("L:nan:6:;R:inf:x:;L:32:0:M;");
        assert_eq!(read.len(), 3);
        assert!(read.iter().all(|b| b.width.is_finite() && b.rise.is_finite()) && read[2].mat.as_deref() == Some("M"));
        assert_eq!(dec(&enc("a;b:c=d%e,f")), "a;b:c=d%e,f");
        assert_eq!(dec("PLAIN/NAME"), "PLAIN/NAME");
    }

    #[test]
    fn a_stretched_texture_keeps_its_old_look_and_turns_whole() {
        // never laid by hand: 512 square whatever the texture, as before
        assert_eq!(tile(Lay::default(), true, tex_for(Lay::default(), true, [1024.0, 512.0]), 192.0), [192.0, 192.0]);
        // laid by hand: the texture's own proportions
        let set = Lay { shift: [1.0, 0.0], ..Default::default() };
        assert_eq!(tile(set, true, tex_for(set, true, [1024.0, 512.0]), 192.0), [96.0, 192.0]);
        // a quarter turn puts the texture's length across: one tile still fills the width
        let turned = Lay { turn: 90.0, size: [64.0, 0.0], ..Default::default() };
        assert_eq!(tile(turned, true, [512.0, 512.0], 192.0), [192.0, 64.0]);
        assert_eq!(tile_on_road(turned, true, [512.0, 512.0], 192.0), [64.0, 192.0]);
        // any other turn of a stretched texture is the nearest quarter
        assert_eq!(turn_for(Lay { turn: 30.0, ..Default::default() }, true), 0.0);
        assert_eq!(turn_for(Lay { turn: 260.0, ..Default::default() }, true), 270.0);
        let (_, st, _) = road(&[[0.0, 0.0, 0.0], [1200.0, 0.0, 0.0]], 192.0, &|_, _| 0.0, 0, 0);
        let more = More { lay: [("road".to_string(), turned)].into_iter().collect(), ..Default::default() };
        let tr = build(&st, &Cfg { surface: 0, edge: 0, own: Own::default(), more: &more, bands: &[] }, &|_| [512.0, 512.0]).0;
        // across the road the coordinate runs one texture width (512 texels) from edge to edge
        for t in &tr {
            let (u, v) = axes(t).unwrap();
            let at = |p: V3| [dot(u.0, p) + u.1, dot(v.0, p) + v.1];
            let (a, b) = (at([600.0, -96.0, t.p[0][2]]), at([600.0, 96.0, t.p[0][2]]));
            assert!(((a[1] - b[1]).abs() - 512.0).abs() < 1.0, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_ground_under_a_sloped_shoulder_slopes_with_it() {
        let (_, st, _) = road(&[[0.0, 0.0, 0.0], [1200.0, 0.0, 0.0]], 192.0, &|_, _| 0.0, 0, 2);
        let more = More { rim: [Rim { width: Some(64.0), height: Some(32.0) }, Rim::default()], lift: 3.0, ..Default::default() };
        let tr = build(&st, &Cfg { surface: 0, edge: 2, own: Own::default(), more: &more, bands: &[] }, &|_| [512.0, 512.0]).0;
        let under = Under::new(&tr);
        for y in [100.0, 130.0, 159.0] {
            let g = under.z(600.0, y, 4.0).unwrap();
            let top = tr.iter().filter(|t| inside(t, 600.0, y)).map(|t| {
                let sp = spine(&t.p);
                let pl = plane([t.p[sp[0]], t.p[sp[1]], t.p[sp[2]]]).unwrap();
                pl[0] * 600.0 + pl[1] * y + pl[2]
            }).fold(f64::MIN, f64::max);
            // the shoulder stands over its ground by as much everywhere, and never under it
            assert!((top - g - 2.0).abs() < 0.6, "y {y}: top {top} ground {g}");
        }
        // under the road the ground stays where it was
        assert!(under.z(600.0, 0.0, 4.0).unwrap().abs() < 0.3);
        // the brush reaches down to that ground at its outer edge
        for t in tr.iter().filter(|t| t.p.iter().any(|p| p[1] > 150.0)) {
            assert!(t.bottom <= -31.0 + 0.6, "{}", t.bottom);
        }
    }

    #[test]
    fn a_wide_band_on_a_tight_bend_is_drawn_in_and_said() {
        // a hairpin with a radius of about 300
        let pts: Vec<V3> = (0..=12).map(|k| {
            let a = std::f64::consts::PI * k as f64 / 12.0;
            [300.0 * a.cos(), 300.0 * a.sin(), 0.0]
        }).collect();
        let (_, st, _) = road(&pts, 128.0, &|_, _| 0.0, 0, 0);
        let bands = [Band { id: 4, gap: 120.0, ..Band::new(true, 200.0, 0.0) }];
        let (tr, tight) = build(&st, &Cfg { surface: 0, edge: 0, own: Own::default(), more: &More::default(), bands: &bands }, &|_| [512.0, 512.0]);
        assert_eq!(tight, vec![Part::Band(4)]);
        // nothing folds over: every piece is laid counter-clockwise from above and its texture runs on
        for t in &tr {
            let n = t.p.len();
            assert!((0..n).all(|i| cross2(t.p[i], t.p[(i + 1) % n], t.p[(i + 2) % n]) > -1e-6));
        }
        // drawn in to the inside of the bend, never past its middle
        assert!(tr.iter().all(|t| t.part != Part::Band(4) || t.p.iter().all(|p| (p[0] * p[0] + p[1] * p[1]).sqrt() < 300.0)));
        // the road itself fits
        assert!(!tight.contains(&Part::Road));
    }

    #[test]
    fn tight_bends_give_sound_blocks_and_a_whole_surface() {
        let mut cases = 0;
        for width in [256.0, 512.0, 768.0, 1024.0] {
            for deg in [60.0f64, 90.0, 120.0, 150.0] {
                let a = deg.to_radians();
                let pts = [[-900.0, 0.0, 0.0], [0.0, 0.0, 0.0], [900.0 * a.cos(), 900.0 * a.sin(), 0.0]];
                let (_, st, _) = road(&pts, width, &|_, _| 0.0, 0, 0);
                for edge in [1, 2] {
                    let more = More { rim: [Rim { width: Some(48.0), height: Some(8.0) }, Rim::default()], ..Default::default() };
                    let bands = [Band { id: 1, gap: 24.0, ..Band::new(true, 96.0, 6.0) }, Band { id: 2, gap: 0.0, ..Band::new(false, 64.0, 0.0) }];
                    let (tr, _) = build(&st, &Cfg { surface: 0, edge, own: Own::default(), more: &more, bands: &bands }, &|_| [512.0, 512.0]);
                    let what = format!("width {width}, {deg}°, edge {edge}");
                    assert!(surface_whole(&st, &tr), "{what}: the surface tears");
                    for t in &tr {
                        let n = t.p.len();
                        assert!((0..n).all(|i| cross2(t.p[i], t.p[(i + 1) % n], t.p[(i + 2) % n]) > -1e-6), "{what}: a piece is not convex {:?}", t.p);
                        let area: f64 = (0..n).map(|i| t.p[i][0] * t.p[(i + 1) % n][1] - t.p[(i + 1) % n][0] * t.p[i][1]).sum::<f64>() / 2.0;
                        assert!(area > 4.0, "{what}: a piece of no area {:?}", t.p);
                        let top = t.p.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
                        assert!(top - t.bottom >= 1.0, "{what}: a piece of no thickness");
                    }
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 32);
    }

    #[test]
    fn a_piece_in_the_same_place_takes_new_textures_only() {
        let (_, st, _) = road(&[[0.0, 0.0, 0.0], [600.0, 0.0, 0.0]], 192.0, &|_, _| 0.0, 0, 0);
        let lay = |turn: f64| More { lay: [("road".to_string(), Lay { turn, ..Default::default() })].into_iter().collect(), ..Default::default() };
        let (a, b) = (lay(0.0), lay(45.0));
        let cfg = |m| Cfg { surface: 1, edge: 0, own: Own::default(), more: m, bands: &[] };
        let (p, q) = (build(&st, &cfg(&a), &|_| [512.0, 512.0]).0, build(&st, &cfg(&b), &|_| [512.0, 512.0]).0);
        let old = tri_text(7, &[8, 9, 10, 11, 12, 13], &p[0], "\r\n").replace("\"lightmapscale\" \"16\"", "\"lightmapscale\" \"32\"");
        let new = tri_text(0, &[0; 6], &q[0], "\r\n");
        assert_eq!(geo_of(&old), geo_of(&new));
        let r = retexture(&old, &new).unwrap();
        assert_eq!(shape_of(&r), shape_of(&new).replace("\"lightmapscale\" \"16\"", "\"lightmapscale\" \"32\""));
        assert!(r.contains("\"id\" \"7\"") && r.contains("\"id\" \"13\"") && r.contains("\r\n") && !r.replace("\r\n", "").contains('\n'));
    }

    /// A road along a bend with everything set: own textures turned and scaled, the sides apart, bands with gaps.
    fn dressed(st: &[Station], lay: Lay) -> Vec<Piece> {
        let mut more = More { lift: 6.0, right: Some(2), rim: [Rim { width: Some(24.0), height: Some(9.0) }, Rim { width: Some(64.0), height: Some(8.0) }], ..Default::default() };
        more.set_lay("road", lay);
        more.set_lay("edge", Lay { turn: 90.0, ..lay });
        more.set_lay("edge_r", Lay { fit: Some(true), along: Some(true), ..lay });
        let bands = [Band { gap: 32.0, lay, mat: Some("MINE/BAND".into()), ..Band::new(true, 64.0, 6.0) }, Band { gap: 16.0, ..Band::new(false, 48.0, 0.0) }];
        let own = Own { road: Some("MINE/ROAD"), edge: Some("MINE/KERB"), edge_r: None };
        build(st, &Cfg { surface: 0, edge: 1, own, more: &more, bands: &bands }, &|m| if m == "MINE/ROAD" { [1024.0, 512.0] } else { [512.0, 512.0] }).0
    }

    #[test]
    fn a_turned_texture_runs_on_through_bends() {
        let (_, st, _) = road(&s_curve(), 300.0, &hill, 0, 0);
        for lay in [Lay { size: [200.0, 90.0], turn: 30.0, shift: [17.0, -5.0], ..Default::default() }, Lay { turn: 90.0, along: Some(false), ..Default::default() }, Lay { fit: Some(true), size: [300.0, 0.0], ..Default::default() }] {
            let tr = dressed(&st, lay);
            let mut at: std::collections::HashMap<(i64, i64, i64, &str), Vec<[f64; 2]>> = std::collections::HashMap::new();
            for t in &tr {
                let (u, v) = axes(t).unwrap();
                for p in t.p.iter().copied() {
                    let key = ((p[0] * 4.0) as i64, (p[1] * 4.0) as i64, (p[2] * 4.0) as i64, t.mat);
                    at.entry(key).or_default().push([dot(u.0, p) + u.1, dot(v.0, p) + v.1]);
                }
            }
            let mut shared = 0;
            for list in at.values().filter(|l| l.len() > 1) {
                shared += 1;
                for w in list.windows(2) {
                    assert!((w[0][0] - w[1][0]).abs() <= 2.0 * MERGE_UV && (w[0][1] - w[1][1]).abs() <= 2.0 * MERGE_UV, "{lay:?}: {:?} vs {:?}", w[0], w[1]);
                }
            }
            assert!(shared > 50, "{shared}");
            for t in tr.iter().step_by(5) {
                let ids: Vec<u64> = (2..4 + t.p.len() as u64).collect();
                let g = crate::scene::solid_geo(&crate::brushedit::parse(&tri_text(1, &ids, t, "\n")).expect("parses"));
                assert!((g.lo[2] - t.bottom).abs() < 0.01 && g.hi[2] > g.lo[2] + 1.0, "{:?} {:?}", g.lo, g.hi);
            }
        }
    }

    #[test]
    fn the_sides_and_bands_lie_where_set() {
        // straight along x: left is +y
        let (_, st, _) = road(&[[0.0, 0.0, 0.0], [1600.0, 0.0, 0.0]], 192.0, &|_, _| 0.0, 0, 0);
        let tr = dressed(&st, Lay::default());
        let ys = |m: &str| tr.iter().filter(|t| t.mat == m).flat_map(|t| t.p.iter().map(|p| p[1])).fold((f64::MAX, f64::MIN), |(a, b), y| (a.min(y), b.max(y)));
        // the left kerb 24 wide past the 96 half width, 9 over the road's top 6 over the ground
        let kerb = ys("MINE/KERB");
        assert!((kerb.0 - 96.0).abs() < 0.5 && (kerb.1 - 120.0).abs() < 0.5, "{kerb:?}");
        assert!(tr.iter().filter(|t| t.mat == "MINE/KERB").all(|t| t.p.iter().all(|p| (p[2] - 15.0).abs() < 0.3)));
        // the right shoulder 64 wide, its outer edge 8 under its inner one
        let sh = tr.iter().filter(|t| t.p.iter().all(|p| p[1] <= -95.5 && p[1] >= -160.5)).collect::<Vec<_>>();
        assert!(!sh.is_empty());
        for t in &sh {
            for p in &t.p {
                let want = 6.0 - 1.0 - 8.0 * (-p[1] - 96.0) / 64.0;
                assert!((p[2] - want).abs() < 0.6, "{p:?} wants {want}");
            }
        }
        // the left band starts 32 past the kerb, the right one 16 past the shoulder; nothing in the gaps
        let band = ys("MINE/BAND");
        assert!((band.0 - 152.0).abs() < 0.5 && (band.1 - 216.0).abs() < 0.5, "{band:?}");
        let covered = |y: f64| tr.iter().any(|t| inside(t, 800.0, y));
        assert!(!covered(136.0) && !covered(-168.0) && covered(-200.0) && covered(100.0) && covered(-100.0));
    }

    #[test]
    fn a_tight_bend_does_not_fold() {
        // a hairpin tighter than the road is wide
        let pts = vec![[0.0, 0.0, 0.0], [600.0, 0.0, 0.0], [700.0, 150.0, 0.0], [600.0, 300.0, 0.0], [0.0, 300.0, 0.0]];
        let (_, _, tr) = road(&pts, 256.0, &|_, _| 0.0, 1, 0);
        // no piece turned over and no two pieces cover the same spot
        assert!(tr.iter().all(|t| (0..t.p.len()).all(|k| cross2(t.p[k], t.p[(k + 1) % t.p.len()], t.p[(k + 2) % t.p.len()]) > 0.0)));
        let mut twice = 0;
        let mut y = -200.0;
        while y < 500.0 {
            let mut x = -100.0;
            while x < 900.0 {
                twice += (tr.iter().filter(|t| inside(t, x, y)).count() > 1) as usize;
                x += 9.0;
            }
            y += 9.0;
        }
        assert!(twice < 40, "{twice} spots under two pieces");
    }
}
