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

#[derive(Clone, Debug, PartialEq)]
pub struct Cordon {
    pub name: String,
    pub active: bool,
    pub boxes: Vec<Bx>,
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

enum Node {
    Kv(String, String),
    Block(String, Vec<Node>),
}

fn parse_nodes(t: &str) -> Vec<Node> {
    fn tokens(t: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut it = t.chars().peekable();
        while let Some(c) = it.next() {
            match c {
                '"' => {
                    let mut s = String::new();
                    for d in it.by_ref() {
                        if d == '"' {
                            break;
                        }
                        s.push(d);
                    }
                    out.push(format!("\"{s}"));
                }
                '/' if it.peek() == Some(&'/') => {
                    for d in it.by_ref() {
                        if d == '\n' {
                            break;
                        }
                    }
                }
                '{' | '}' => out.push(c.to_string()),
                c if c.is_whitespace() => {}
                c => {
                    let mut s = c.to_string();
                    while let Some(&d) = it.peek() {
                        if d.is_whitespace() || d == '{' || d == '}' || d == '"' {
                            break;
                        }
                        s.push(d);
                        it.next();
                    }
                    out.push(s);
                }
            }
        }
        out
    }
    fn block(tk: &[String], i: &mut usize) -> Vec<Node> {
        let mut out = Vec::new();
        while *i < tk.len() {
            let t = &tk[*i];
            if t == "}" {
                *i += 1;
                break;
            }
            if let Some(k) = t.strip_prefix('"') {
                if let Some(v) = tk.get(*i + 1).and_then(|v| v.strip_prefix('"')) {
                    out.push(Node::Kv(k.to_string(), v.to_string()));
                    *i += 2;
                    continue;
                }
            }
            if tk.get(*i + 1).is_some_and(|b| b == "{") {
                let name = t.trim_matches('"').to_string();
                *i += 2;
                let kids = block(tk, i);
                out.push(Node::Block(name, kids));
                continue;
            }
            *i += 1;
        }
        out
    }
    let tk = tokens(t);
    let mut i = 0;
    block(&tk, &mut i)
}

fn kv<'a>(n: &'a [Node], key: &str) -> Option<&'a str> {
    n.iter().find_map(|x| match x {
        Node::Kv(k, v) if k.eq_ignore_ascii_case(key) => Some(v.as_str()),
        _ => None,
    })
}

fn vec3(s: &str) -> Option<[f32; 3]> {
    let v: Vec<f32> = s.trim_matches(|c| c == '(' || c == ')').split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3).then(|| [v[0], v[1], v[2]])
}

fn boxed(n: &[Node]) -> Option<Bx> {
    Some(Bx::of(vec3(kv(n, "mins")?)?, vec3(kv(n, "maxs")?)?))
}

/// The areas of a file's text: the `cordons` block, else the old top-level `cordon` blocks. Hammer puts
/// one or more `box` blocks in each cordon.
pub fn parse(text: &str) -> Cordons {
    let top = parse_nodes(text);
    let mut out = Cordons::default();
    for n in &top {
        match n {
            Node::Block(name, kids) if name.eq_ignore_ascii_case("cordons") => {
                out.active = kv(kids, "active") == Some("1");
                for k in kids {
                    if let Node::Block(cn, c) = k {
                        if !cn.eq_ignore_ascii_case("cordon") {
                            continue;
                        }
                        let mut boxes: Vec<Bx> = c
                            .iter()
                            .filter_map(|x| match x {
                                Node::Block(bn, bk) if bn.eq_ignore_ascii_case("box") => boxed(bk),
                                _ => None,
                            })
                            .collect();
                        if boxes.is_empty() {
                            boxes.extend(boxed(c));
                        }
                        if !boxes.is_empty() {
                            out.list.push(Cordon { name: kv(c, "name").unwrap_or("cordon").to_string(), active: kv(c, "active") != Some("0"), boxes });
                        }
                    }
                }
            }
            Node::Block(name, kids) if name.eq_ignore_ascii_case("cordon") => {
                if let Some(b) = boxed(kids) {
                    out.active |= kv(kids, "active") == Some("1");
                    out.list.push(Cordon { name: "cordon".into(), active: true, boxes: vec![b] });
                }
            }
            _ => {}
        }
    }
    out
}

fn num(v: f32) -> String {
    crate::doc::fmt_num(v)
}

/// The `cordons` block as Hammer writes it.
pub fn render(c: &Cordons, nl: &str) -> String {
    let mut s = format!("cordons{nl}{{{nl}\t\"active\" \"{}\"{nl}", c.active as u8);
    for k in &c.list {
        s += &format!("\tcordon{nl}\t{{{nl}\t\t\"name\" \"{}\"{nl}\t\t\"active\" \"{}\"{nl}", k.name, k.active as u8);
        for b in &k.boxes {
            s += &format!("\t\tbox{nl}\t\t{{{nl}");
            s += &format!("\t\t\t\"mins\" \"({} {} {})\"{nl}\t\t\t\"maxs\" \"({} {} {})\"{nl}", num(b.lo[0]), num(b.lo[1]), num(b.lo[2]), num(b.hi[0]), num(b.hi[1]), num(b.hi[2]));
            s += &format!("\t\t}}{nl}");
        }
        s += &format!("\t}}{nl}");
    }
    s += &format!("}}{nl}");
    s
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
}

/// Area edits from the panel, the view and the control port.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct CordonReq {
    /// info, add, set, on, off, area, rename, remove, clear, show, edit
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
        let mut u = world.resource_mut::<CordonUi>();
        // another map: nothing of the last one's editing carries over (a save keeps the opening)
        if u.key.map(|k| k.1) != Some(key.1) {
            u.drag = None;
            u.draft = None;
            u.edit = false;
        }
        u.key = Some(key);
        u.c = c;
        let g = grounds(world);
        world.resource_mut::<CordonUi>().ground = g;
    }
    let boxes = world.resource::<CordonUi>().c.build_boxes();
    dim(world, boxes);
}

/// Writes the boxes the map material dims around, when they changed.
fn dim(world: &mut World, boxes: Vec<[f32; 6]>) {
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
        let mut best = GRIP * 1.6;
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
            match h.g {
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
                        let s = crate::scene::to_source(hp);
                        for k in 0..2 {
                            let size = was.hi[k] - was.lo[k];
                            c.lo[k] = (s[k] - size / 2.0).round();
                            c.hi[k] = c.lo[k] + size;
                        }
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
}

pub fn grip_code(g: Grip) -> String {
    match g {
        Grip::Face(k, s) => format!("{}{}", ["x", "y", "z"][k], if s < 0 { "-" } else { "+" }),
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
        "list": u.c.list.iter().map(|c| json!({
            "name": c.name, "active": c.active,
            // the first box, as before areas had several
            "lo": c.boxes.first().map(|b| b.lo), "hi": c.boxes.first().map(|b| b.hi),
            "boxes": c.boxes.iter().map(bj).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "draft": u.draft.as_ref().map(|d| bj(&d.b)),
        "build_box": u.c.build_box().map(|(a, b)| [a, b]),
        "build_boxes": u.c.build_boxes(),
    })
}

/// Writes `c` into the doc as one undo step.
fn commit(world: &mut World, label: &str, c: Cordons) -> Result<(), String> {
    let mut ed = world.resource_mut::<Editor>();
    let before = ed.doc.cordons_text();
    let nl = ed.doc.line_break();
    // Hammer writes an empty block on every map; a map that had none gets none back
    let text = if c.list.is_empty() && !c.active && !ed.doc.has_cordons_block() { None } else { Some(render(&c, nl)) };
    ed.doc.set_cordons(text);
    let after = ed.doc.cordons_text();
    if before == after {
        return Ok(());
    }
    ed.revision += 1;
    let mut h = world.resource_mut::<crate::editor::History>();
    h.redo.clear();
    h.branch += 1;
    h.undo.push(crate::editor::Group { label: label.to_string(), cordons: Some((before, after)), ..Default::default() });
    Ok(())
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
            return Ok(json(&u));
        }
        "show" => {
            let i = req.index.unwrap_or(0);
            let b = c.list.get(i).and_then(|k| k.boxes.get(req.bx.unwrap_or(0))).copied().ok_or_else(|| format!("no area {i}"))?;
            let g = ground_of(world, &b);
            show(world, b, g)?;
            return Ok(json(world.resource::<CordonUi>()));
        }
        "add" => {
            let b = Bx::of(req.lo.ok_or("lo")?, req.hi.ok_or("hi")?);
            let name = req.name.as_deref().map(clean_name).filter(|n| !n.is_empty()).unwrap_or_else(|| c.new_name());
            label = format!("Новая область сборки «{name}»");
            c.list.push(Cordon { name, active: true, boxes: vec![b] });
            c.active = true;
        }
        "set" | "move" => {
            let b = Bx::of(req.lo.ok_or("lo")?, req.hi.ok_or("hi")?);
            if req.index.is_none() && c.list.is_empty() {
                let name = c.new_name();
                label = format!("Новая область сборки «{name}»");
                c.list.push(Cordon { name, active: true, boxes: vec![b] });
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
        o => return Err(format!("cordon: info, add, set, move, on, off, area, rename, remove, clear, show, edit (not {o})")),
    }
    commit(world, &label, c.clone())?;
    // the list, the handles and the dimming follow in this frame, not the next
    let key = world.get_resource::<Editor>().map(|ed| (ed.doc.epoch, ed.doc.opened, ed.doc.cordons_rev()));
    {
        let mut u = world.resource_mut::<CordonUi>();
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
        assert_eq!(c.list, vec![Cordon { name: "yard".into(), active: true, boxes: vec![bx([-512.0, -256.0, -64.0], [512.0, 256.0, 1024.0])] }]);
        // written back the way it was read
        assert_eq!(render(&c, "\n"), new["versioninfo\n{\n}\n".len()..]);
        let old = "cordon\n{\n\t\"mins\" \"(10 20 30)\"\n\t\"maxs\" \"(-10 40 50)\"\n\t\"active\" \"0\"\n}\n";
        let c = parse(old);
        assert!(!c.active);
        assert_eq!(c.list[0].boxes, vec![bx([-10.0, 20.0, 30.0], [10.0, 40.0, 50.0])]);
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
        let mk = |a: f32, on: bool| Cordon { name: "c".into(), active: on, boxes: vec![bx([a, a, a], [a + 10.0, a + 10.0, a + 10.0])] };
        let c = Cordons { active: true, list: vec![mk(0.0, true), mk(100.0, true), mk(-500.0, false)] };
        assert_eq!(c.build_box(), Some(([0.0; 3], [110.0; 3])));
        assert_eq!(c.build_boxes().len(), 2);
        assert_eq!(Cordons { active: false, ..c.clone() }.build_box(), None);
        let none_on = Cordons { active: true, list: vec![mk(0.0, false)] };
        assert!(none_on.build_boxes().is_empty());
        assert_eq!(c.new_name(), "Область 1");
    }

    #[test]
    fn names_the_file_can_hold() {
        assert_eq!(clean_name("  двор \"у\" мельницы\n"), "двор у мельницы");
    }
}
