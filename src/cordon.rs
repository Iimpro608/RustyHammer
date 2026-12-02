//! Cordons: boxes in the VMF (`cordons` block, or the old top-level `cordon`) that limit a build to what is
//! inside them, as Hammer does. Shown as frames in the view, drawn and resized by their handles, switched on
//! and off; a build with them on is an area build of their box, sealed with sky walls like Hammer's.
//! An untouched block is written back as it was read: the text is replaced only after an edit here.

use bevy::prelude::*;
use bevy_egui::egui;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::MainCam;
use crate::editor::Editor;

/// The smallest side a cordon is drawn or dragged to, Source units.
const MIN_SIDE: f32 = 64.0;
/// A new cordon reaches this far under the ground it is drawn on and this far over it.
const DOWN: f32 = 256.0;
const UP: f32 = 1024.0;
/// Handle size on screen, points.
const GRIP: f32 = 7.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Cordon {
    pub name: String,
    pub active: bool,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cordons {
    /// The switch of all of them: Hammer's «Cordon» toggle.
    pub active: bool,
    pub list: Vec<Cordon>,
}

impl Cordons {
    /// The box a build keeps: every switched-on cordon together, when the switch is on.
    pub fn build_box(&self) -> Option<([f32; 3], [f32; 3])> {
        if !self.active {
            return None;
        }
        let on: Vec<&Cordon> = self.list.iter().filter(|c| c.active).collect();
        let first = on.first()?;
        let (mut lo, mut hi) = (first.lo, first.hi);
        for c in &on[1..] {
            for k in 0..3 {
                lo[k] = lo[k].min(c.lo[k]);
                hi[k] = hi[k].max(c.hi[k]);
            }
        }
        Some((lo, hi))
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

fn boxed(n: &[Node]) -> Option<([f32; 3], [f32; 3])> {
    let (a, b) = (vec3(kv(n, "mins")?)?, vec3(kv(n, "maxs")?)?);
    Some(([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]))
}

/// The cordons of a file's text: the `cordons` block, else the old top-level `cordon` blocks.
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
                        let b = c.iter().find_map(|x| match x {
                            Node::Block(bn, bk) if bn.eq_ignore_ascii_case("box") => boxed(bk),
                            _ => None,
                        });
                        if let Some((lo, hi)) = b.or_else(|| boxed(c)) {
                            out.list.push(Cordon { name: kv(c, "name").unwrap_or("cordon").to_string(), active: kv(c, "active") != Some("0"), lo, hi });
                        }
                    }
                }
            }
            Node::Block(name, kids) if name.eq_ignore_ascii_case("cordon") => {
                if let Some((lo, hi)) = boxed(kids) {
                    let on = kv(kids, "active") == Some("1");
                    out.active |= on;
                    out.list.push(Cordon { name: "cordon".into(), active: true, lo, hi });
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
        s += &format!("\tcordon{nl}\t{{{nl}\t\t\"name\" \"{}\"{nl}\t\t\"active\" \"{}\"{nl}\t\tbox{nl}\t\t{{{nl}", k.name, k.active as u8);
        s += &format!("\t\t\t\"mins\" \"({} {} {})\"{nl}\t\t\t\"maxs\" \"({} {} {})\"{nl}", num(k.lo[0]), num(k.lo[1]), num(k.lo[2]), num(k.hi[0]), num(k.hi[1]), num(k.hi[2]));
        s += &format!("\t\t}}{nl}\t}}{nl}");
    }
    s += &format!("}}{nl}");
    s
}

// ------------------------------------------------------------------------------------------ the editor

/// A handle of the cordon being edited: a face (axis, +1 or -1) or the middle of its floor to move it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Face(usize, i8),
    Move,
}

#[derive(Clone, Debug)]
enum Drag {
    /// A new cordon from this ground point.
    New { a: Vec3 },
    Grip { g: Grip, start: Vec2, was: Cordon },
}

#[derive(Resource, Default)]
pub struct CordonUi {
    /// «Править кордон» is on: the view draws and drags the cordon instead of selecting.
    pub edit: bool,
    pub c: Cordons,
    key: Option<(u64, u64, u64)>,
    drag: Option<Drag>,
    pub hover: Option<Grip>,
    /// The cordon being drawn, before it is let go.
    pub draft: Option<Cordon>,
    /// Its handles on screen this frame, window pixels.
    pub pts: Vec<(Grip, Vec2)>,
}

/// Cordon edits from the panel, the view and the control port.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct CordonReq {
    /// info, set, on, off, edit, clear
    pub op: String,
    #[serde(default)]
    pub lo: Option<[f32; 3]>,
    #[serde(default)]
    pub hi: Option<[f32; 3]>,
    #[serde(default)]
    pub on: Option<bool>,
}

pub fn add(app: &mut App) {
    app.init_resource::<CordonUi>().add_systems(Update, (follow, gizmos).chain());
}

/// Rereads the cordons when the map or its text changed.
fn follow(ed: Option<Res<Editor>>, mut u: ResMut<CordonUi>) {
    let Some(ed) = ed else {
        if u.key.is_some() || u.edit {
            *u = CordonUi::default();
        }
        return;
    };
    let key = (ed.doc.epoch, ed.doc.opened, ed.doc.cordons_rev());
    if u.key != Some(key) {
        // another map: nothing of the last one's editing carries over (a save keeps the opening)
        if u.key.map(|k| k.1) != Some(key.1) {
            u.drag = None;
            u.draft = None;
            u.edit = false;
        }
        u.key = Some(key);
        u.c = ed.doc.cordons_text().map(|t| parse(&t)).unwrap_or_default();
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
    let draw = |g: &mut Gizmos, c: &Cordon, col: Color| {
        let p = corners(c.lo, c.hi);
        for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
            g.line(p[a], p[b], col);
        }
    };
    for c in &u.c.list {
        let col = if u.c.active && c.active { Color::srgb(0.95, 0.55, 0.2) } else { Color::srgba(0.75, 0.75, 0.75, 0.6) };
        draw(&mut g, c, col);
    }
    if let Some(c) = &u.draft {
        draw(&mut g, c, Color::srgb(1.0, 0.8, 0.3));
    }
}

/// Where the handles of `c` are, Source units.
fn grips(c: &Cordon) -> Vec<(Grip, [f32; 3])> {
    let mid = [0, 1, 2].map(|k| (c.lo[k] + c.hi[k]) / 2.0);
    let mut out = Vec::new();
    for k in 0..3 {
        for s in [-1i8, 1] {
            let mut p = mid;
            p[k] = if s < 0 { c.lo[k] } else { c.hi[k] };
            out.push((Grip::Face(k, s), p));
        }
    }
    out.push((Grip::Move, [mid[0], mid[1], c.hi[2]]));
    out
}

fn to_screen(world: &mut World, p: [f32; 3]) -> Option<Vec2> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    cam.world_to_viewport(gt, Vec3::from_array(crate::scene::to_bevy32(p))).ok()
}

/// One frame of the view while «Править кордон» is on. True when it took the mouse.
pub fn input(world: &mut World, pointer: Option<Vec2>, hit: Option<Vec3>, pressed: bool, down: bool, released: bool, esc: bool) -> bool {
    if !world.resource::<CordonUi>().edit {
        world.resource_mut::<CordonUi>().pts.clear();
        return false;
    }
    let pts = grip_points(world);
    world.resource_mut::<CordonUi>().pts = pts;
    if esc {
        let mut u = world.resource_mut::<CordonUi>();
        if u.drag.take().is_none() {
            u.edit = false;
        }
        u.draft = None;
        return true;
    }
    let first = world.resource::<CordonUi>().c.list.first().cloned();
    // the handle under the pointer
    let mut hover = None;
    if let (Some(c), Some(p)) = (&first, pointer) {
        let mut best = GRIP * 1.6;
        for (g, at) in grips(c) {
            if let Some(s) = to_screen(world, at) {
                let d = s.distance(p);
                if d < best {
                    best = d;
                    hover = Some(g);
                }
            }
        }
    }
    world.resource_mut::<CordonUi>().hover = hover;
    let drag = world.resource::<CordonUi>().drag.clone();
    match drag {
        None if pressed => {
            let d = match (hover, &first, hit) {
                (Some(g), Some(c), _) => Some(Drag::Grip { g, start: pointer.unwrap_or_default(), was: c.clone() }),
                (None, _, Some(h)) => Some(Drag::New { a: h }),
                _ => None,
            };
            world.resource_mut::<CordonUi>().drag = d;
        }
        Some(Drag::New { a }) => {
            let b = hit.unwrap_or(a);
            let (sa, sb) = (crate::scene::to_source(a), crate::scene::to_source(b));
            let lo = [sa[0].min(sb[0]), sa[1].min(sb[1]), sa[2].min(sb[2]) - DOWN];
            let hi = [sa[0].max(sb[0]), sa[1].max(sb[1]), sa[2].max(sb[2]) + UP];
            let c = Cordon { name: first.as_ref().map_or("cordon".into(), |c| c.name.clone()), active: true, lo: lo.map(|v| v.round()), hi: hi.map(|v| v.round()) };
            let big = c.hi[0] - c.lo[0] >= MIN_SIDE && c.hi[1] - c.lo[1] >= MIN_SIDE;
            world.resource_mut::<CordonUi>().draft = big.then_some(c.clone());
            if released || !down {
                let mut u = world.resource_mut::<CordonUi>();
                u.drag = None;
                u.draft = None;
                if big {
                    world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::Cordon(CordonReq { op: "set".into(), lo: Some(c.lo), hi: Some(c.hi), on: Some(true) }));
                }
            }
        }
        Some(Drag::Grip { g, start, was }) => {
            let Some(p) = pointer else {
                // let go over the panels: the drag ends where the box last was
                if released || !down {
                    let mut u = world.resource_mut::<CordonUi>();
                    u.drag = None;
                    if let Some(c) = u.draft.take().filter(|c| *c != was) {
                        world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::Cordon(CordonReq { op: "set".into(), lo: Some(c.lo), hi: Some(c.hi), on: None }));
                    }
                }
                return true;
            };
            let mut c = was.clone();
            match g {
                Grip::Face(k, s) => {
                    // along the face's axis as it shows on screen, by how far the mouse went along it
                    let mid = [0, 1, 2].map(|i| (was.lo[i] + was.hi[i]) / 2.0);
                    let mut far = mid;
                    far[k] += 64.0;
                    if let (Some(a), Some(b)) = (to_screen(world, mid), to_screen(world, far)) {
                        let ax = b - a;
                        let units = (p - start).dot(ax) / ax.length_squared().max(1e-3) * 64.0;
                        let v = units.round();
                        if s < 0 {
                            c.lo[k] = (was.lo[k] + v).min(was.hi[k] - MIN_SIDE);
                        } else {
                            c.hi[k] = (was.hi[k] + v).max(was.lo[k] + MIN_SIDE);
                        }
                    }
                }
                Grip::Move => {
                    if let Some(h) = hit {
                        let s = crate::scene::to_source(h);
                        let half = [(was.hi[0] - was.lo[0]) / 2.0, (was.hi[1] - was.lo[1]) / 2.0];
                        c.lo[0] = (s[0] - half[0]).round();
                        c.hi[0] = c.lo[0] + was.hi[0] - was.lo[0];
                        c.lo[1] = (s[1] - half[1]).round();
                        c.hi[1] = c.lo[1] + was.hi[1] - was.lo[1];
                    }
                }
            }
            world.resource_mut::<CordonUi>().draft = Some(c.clone());
            if released || !down {
                let mut u = world.resource_mut::<CordonUi>();
                u.drag = None;
                u.draft = None;
                if c != was {
                    world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::Cordon(CordonReq { op: "set".into(), lo: Some(c.lo), hi: Some(c.hi), on: None }));
                }
            }
        }
        None => {}
    }
    true
}

/// The handles over the 3D view while editing, and the line on what to do.
pub fn overlay(ctx: &egui::Context, u: &CordonUi, view: egui::Rect, zoom: f32) {
    let (world_pts, hover) = (&u.pts, u.hover);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("cordon_grips")));
    for (g, p) in world_pts {
        let c = egui::pos2(p.x / zoom, p.y / zoom);
        if !view.contains(c) {
            continue;
        }
        let r = egui::Rect::from_center_size(c, egui::vec2(GRIP * 2.0, GRIP * 2.0));
        let on = hover == Some(*g);
        let fill = if on { crate::ui::theme::ACCENT } else { egui::Color32::from_rgb(240, 150, 60) };
        if *g == Grip::Move {
            painter.circle(c, GRIP, fill, egui::Stroke::new(1.5, egui::Color32::BLACK));
        } else {
            painter.rect(r, 2.0, fill, egui::Stroke::new(1.5, egui::Color32::BLACK), egui::StrokeKind::Inside);
        }
        crate::ui::theme::mark(ctx, format!("cordon:grip:{}", grip_code(*g)), r);
    }
}

pub fn grip_code(g: Grip) -> String {
    match g {
        Grip::Face(k, s) => format!("{}{}", ["x", "y", "z"][k], if s < 0 { "-" } else { "+" }),
        Grip::Move => "move".into(),
    }
}

/// Screen points of the handles of the first cordon, for the overlay.
pub fn grip_points(world: &mut World) -> Vec<(Grip, Vec2)> {
    if !world.resource::<CordonUi>().edit {
        return Vec::new();
    }
    let c = {
        let u = world.resource::<CordonUi>();
        u.draft.clone().or_else(|| u.c.list.first().cloned())
    };
    let Some(c) = c else { return Vec::new() };
    grips(&c).into_iter().filter_map(|(g, p)| to_screen(world, p).map(|s| (g, s))).collect()
}

pub fn json(u: &CordonUi) -> Value {
    json!({
        "edit": u.edit, "active": u.c.active, "hover": u.hover.map(grip_code),
        "list": u.c.list.iter().map(|c| json!({"name": c.name, "active": c.active, "lo": c.lo, "hi": c.hi})).collect::<Vec<_>>(),
        "draft": u.draft.as_ref().map(|c| json!({"lo": c.lo, "hi": c.hi})),
        "build_box": u.c.build_box().map(|(a, b)| [a, b]),
    })
}

/// The action: edits the doc's cordons block, one change at a time.
pub fn op(world: &mut World, req: CordonReq) -> Result<Value, String> {
    let mut c = world.resource::<CordonUi>().c.clone();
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
        "set" => {
            let (lo, hi) = (req.lo.ok_or("lo")?, req.hi.ok_or("hi")?);
            let lo2 = [lo[0].min(hi[0]), lo[1].min(hi[1]), lo[2].min(hi[2])];
            let hi2 = [lo[0].max(hi[0]), lo[1].max(hi[1]), lo[2].max(hi[2])];
            match c.list.first_mut() {
                Some(k) => {
                    k.lo = lo2;
                    k.hi = hi2;
                    k.active = true;
                }
                None => c.list.push(Cordon { name: "cordon".into(), active: true, lo: lo2, hi: hi2 }),
            }
            if let Some(on) = req.on {
                c.active = on;
            }
        }
        "on" => c.active = req.on.unwrap_or(true),
        "off" => c.active = false,
        "clear" => c = Cordons::default(),
        o => return Err(format!("cordon: info, set, on, off, edit, clear (not {o})")),
    }
    let mut ed = world.resource_mut::<Editor>();
    let nl = ed.doc.line_break();
    let text = if c.list.is_empty() && !c.active { None } else { Some(render(&c, nl)) };
    ed.doc.set_cordons(text);
    ed.revision += 1;
    world.resource_mut::<CordonUi>().c = c;
    Ok(json(world.resource::<CordonUi>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_kinds_and_writes_hammers() {
        let new = "versioninfo\n{\n}\ncordons\n{\n\t\"active\" \"1\"\n\tcordon\n\t{\n\t\t\"name\" \"yard\"\n\t\t\"active\" \"1\"\n\t\tbox\n\t\t{\n\t\t\t\"mins\" \"(-512 -256 -64)\"\n\t\t\t\"maxs\" \"(512 256 1024)\"\n\t\t}\n\t}\n}\n";
        let c = parse(new);
        assert!(c.active);
        assert_eq!(c.list, vec![Cordon { name: "yard".into(), active: true, lo: [-512.0, -256.0, -64.0], hi: [512.0, 256.0, 1024.0] }]);
        // written back the way it was read
        assert_eq!(render(&c, "\n"), new["versioninfo\n{\n}\n".len()..]);
        let old = "cordon\n{\n\t\"mins\" \"(10 20 30)\"\n\t\"maxs\" \"(-10 40 50)\"\n\t\"active\" \"0\"\n}\n";
        let c = parse(old);
        assert!(!c.active);
        assert_eq!((c.list[0].lo, c.list[0].hi), ([-10.0, 20.0, 30.0], [10.0, 40.0, 50.0]));
        // a comment is not a key
        let c = parse("cordons\n{\n\t// \"active\" \"0\"\n\t\"active\" \"1\"\n}\n");
        assert!(c.active);
        // Hammer's empty block: no cordon, nothing to build by
        let c = parse("cordons\n{\n\t\"active\" \"0\"\n}\n");
        assert!(c.list.is_empty() && c.build_box().is_none());
    }

    #[test]
    fn the_build_box_takes_the_switched_on_ones() {
        let mk = |a: f32, on: bool| Cordon { name: "c".into(), active: on, lo: [a, a, a], hi: [a + 10.0, a + 10.0, a + 10.0] };
        let c = Cordons { active: true, list: vec![mk(0.0, true), mk(100.0, true), mk(-500.0, false)] };
        assert_eq!(c.build_box(), Some(([0.0; 3], [110.0; 3])));
        assert_eq!(Cordons { active: false, ..c }.build_box(), None);
    }
}
