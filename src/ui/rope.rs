//! «Верёвка» in the view: clicks put its points (they stick to surfaces, corners and the tops of things), the
//! selected rope's points are dragged, and a click on a rope takes the whole rope. The card sets its kind,
//! sag, thickness and wind.
//!
//! The clicking follows the same steps as the shape branch's point input (press adds, Backspace takes the last
//! back, Enter or a double click finishes, a press on a point drags it), so it can move onto that input.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, theme};
use crate::actions::{Action, Actions};
use crate::editor::{Editor, Selection};
use crate::mech::MechReq;
use crate::rope::{self, Drawn};
use crate::scene::{to_bevy, to_source};

/// A press this near a point (interface points) takes the point; a click this near a rope takes the rope.
const GRAB_PX: f32 = 10.0;
const PICK_PX: f32 = 7.0;
/// A thing's top or a block's corner this near the pointer is where the point goes.
const SNAP_PX: f32 = 14.0;
const CORNER_PX: f32 = 6.0;
const DOUBLE_S: f32 = 0.4;

/// Window pixels per interface point: the pointer and the points on screen are in window pixels.
fn zoom(world: &World) -> f32 {
    world.resource::<UiState>().zoom.max(0.1)
}

#[derive(Default)]
pub struct RopeUi {
    pub kind: Option<&'static str>,
    /// More than two points: clicks go on until Enter or a double click.
    pub many: bool,
    pub pts: Vec<[f64; 3]>,
    pub on: Vec<Option<u64>>,
    pub hover: Option<([f64; 3], Option<u64>)>,
    pub enter: bool,
    pub pop: bool,
    last_click: Option<(std::time::Instant, Vec2)>,
    pub drag: Option<Drag>,
    /// The sag being dragged on the card: (first node, slack), drawn before it is written.
    pub slack_drag: Option<(u64, f32)>,
    /// Cached provisional drop for `slack_drag` on the card: (first node, slack bits, metres-unit drop).
    sag_preview: Option<(u64, u32, f64)>,
    pub width_edit: Option<(u64, f32)>,
    pub last: Option<String>,
    /// An own material for the next rope, over its kind's; empty for the kind's.
    pub own: String,
}

impl RopeUi {
    /// The rope being drawn and any point or sag being dragged go; the kind and own material stay.
    pub fn drop_held(&mut self) {
        self.pts.clear();
        self.on.clear();
        self.hover = None;
        self.enter = false;
        self.pop = false;
        self.last_click = None;
        self.drag = None;
        self.slack_drag = None;
        self.sag_preview = None;
        self.width_edit = None;
    }

    pub fn kind(&self) -> &'static rope::Kind {
        self.kind.and_then(rope::kind).unwrap_or(&rope::KINDS[0])
    }
}

#[derive(Clone)]
pub struct Drag {
    pub start: u64,
    pub idx: usize,
    pub pts: Vec<[f64; 3]>,
    pub on: Vec<Option<u64>>,
    pub moved: bool,
}

pub fn placing(u: &UiState) -> bool {
    u.tool == Tool::Thing && u.thing.kind == "rope"
}

fn screen(world: &mut World, p: [f64; 3]) -> Option<Vec2> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    cam.world_to_viewport(gt, Vec3::from_array(to_bevy(p))).ok()
}

fn cam_pos(world: &mut World) -> Option<Vec3> {
    let mut q = world.query_filtered::<&GlobalTransform, With<crate::MainCam>>();
    q.single(world).ok().map(|t| t.translation())
}

fn src(v: Vec3) -> [f64; 3] {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}

/// Where a point put under the pointer goes, and the thing it is on: the top of a thing or a corner of a block
/// near the pointer, else the surface under it.
pub fn snap(world: &mut World, cur: Vec2, r: Ray3d) -> Option<([f64; 3], Option<u64>)> {
    let nodes: HashSet<u64> = world.resource::<Drawn>().ropes.iter().flat_map(|r| r.ids.iter().copied()).collect();
    let h = crate::editor::cast(world, r.origin, *r.direction, &nodes, true)?;
    let p = r.origin + *r.direction * h.t;
    let sp = src(p);
    let (o, d) = (src(r.origin), src(*r.direction));
    // the block the ray met, when nothing nearer was met first
    let block = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_ray(o, d)).filter(|(_, t)| (*t - h.t as f64).abs() < 2.0).map(|(id, _)| id);
    // (point, thing, corner): a corner gives way to a top near it, a thin pole's top corners crowd its middle
    let mut cands: Vec<([f64; 3], Option<u64>, bool)> = Vec::new();
    {
        let ents = world.resource::<crate::editor::Ents>();
        let view = world.resource::<crate::editor::ViewState>();
        for (id, pk) in &ents.pick {
            if nodes.contains(id) || view.hidden.contains(id) || view.culled.contains(id) || ents.backstage.contains(id) {
                continue;
            }
            let top = Vec3::new((pk.lo.x + pk.hi.x) / 2.0, pk.hi.y, (pk.lo.z + pk.hi.z) / 2.0);
            if top.distance(p) < 600.0 {
                cands.push((src(top), Some(*id), false));
            }
        }
    }
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        for (_, i) in b.info.iter() {
            let (lo, hi) = (i.geo.lo, i.geo.hi);
            if i.geo.tools || (0..3).any(|k| sp[k] < lo[k] - 96.0 || sp[k] > hi[k] + 96.0) {
                continue;
            }
            let owner = i.owner.entity();
            for c in 0..8 {
                cands.push(([if c & 1 == 0 { lo[0] } else { hi[0] }, if c & 2 == 0 { lo[1] } else { hi[1] }, if c & 4 == 0 { lo[2] } else { hi[2] }], owner, true));
            }
            cands.push(([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]], owner, false));
        }
    }
    let mut best: Option<(f32, [f64; 3], Option<u64>)> = None;
    let z = zoom(world);
    for (c, on, corner) in cands {
        let Some(s) = screen(world, c) else { continue };
        let dd = s.distance(cur) / z + if corner { CORNER_PX } else { 0.0 };
        if dd < SNAP_PX && best.is_none_or(|b| dd < b.0) {
            best = Some((dd, c, on));
        }
    }
    if let Some((_, c, on)) = best {
        return Some((c, on));
    }
    let on = h.id.or_else(|| block.and_then(|b| world.resource::<crate::brushes::Brushes>().info.get(&b).and_then(|i| i.owner.entity())));
    Some((sp, on))
}

/// The rope under the pointer, nearest to the eye, not behind what the ray meets first.
fn pick(world: &mut World, cur: Vec2, r: Ray3d) -> Option<Vec<u64>> {
    let eye = cam_pos(world)?;
    let wall = crate::editor::cast(world, r.origin, *r.direction, &HashSet::new(), false).map(|h| h.t);
    let curves: Vec<(u64, Vec<[f64; 3]>)> = {
        let d = world.resource::<Drawn>();
        d.ropes.iter().zip(&d.curves).flat_map(|(r, c)| c.iter().map(|piece| (r.ids[0], piece.clone()))).collect()
    };
    let mut best: Option<(f32, u64)> = None;
    let z = zoom(world);
    for (id, c) in curves {
        let pts: Vec<Option<Vec2>> = c.iter().map(|p| screen(world, *p)).collect();
        for (i, w) in pts.windows(2).enumerate() {
            let (Some(a), Some(b)) = (w[0], w[1]) else { continue };
            let ab = b - a;
            let t = ((cur - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            if (a + ab * t).distance(cur) > PICK_PX * z {
                continue;
            }
            let p = Vec3::from_array(to_bevy(c[i])).lerp(Vec3::from_array(to_bevy(c[i + 1])), t);
            let depth = p.distance(eye);
            if wall.is_some_and(|w| w + 4.0 < depth) {
                continue;
            }
            if best.is_none_or(|b| depth < b.0) {
                best = Some((depth, id));
            }
        }
    }
    let d = world.resource::<Drawn>();
    best.and_then(|b| d.ropes.iter().find(|r| r.ids[0] == b.1)).map(|r| r.ids.clone())
}

fn finish(world: &mut World) {
    let mut u = world.resource_mut::<UiState>();
    let pts = std::mem::take(&mut u.rope.pts);
    let on = std::mem::take(&mut u.rope.on);
    let kind = u.rope.kind().key.to_string();
    let material = (!u.rope.own.is_empty()).then(|| u.rope.own.clone());
    u.rope.last_click = None;
    if pts.len() >= 2 {
        world.resource_mut::<Actions>().push(Action::Mech(MechReq::Rope { pts, kind, on, material }));
    }
}

/// One frame of the view. True when the rope took the mouse.
pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, esc: bool) -> bool {
    let (tool, is_placing) = {
        let u = world.resource::<UiState>();
        (u.tool.clone(), placing(&u))
    };
    if is_placing {
        return place(world, ray, over_ui, buttons, esc);
    }
    {
        let mut u = world.resource_mut::<UiState>();
        if !u.rope.pts.is_empty() {
            u.rope.pts.clear();
            u.rope.on.clear();
        }
        u.rope.hover = None;
    }
    if !matches!(tool, Tool::Select | Tool::Move | Tool::Rotate) {
        world.resource_mut::<UiState>().rope.drag = None;
        return false;
    }
    let Some((cur, r)) = ray else { return false };
    // a point of the selected rope being dragged
    if let Some(mut d) = world.resource::<UiState>().rope.drag.clone() {
        if buttons.pressed(MouseButton::Left) {
            if let Some((p, on)) = snap(world, cur, r) {
                if rope::dist(p, d.pts[d.idx]) > 0.5 {
                    d.pts[d.idx] = p;
                    d.on[d.idx] = on;
                    d.moved = true;
                }
            }
            world.resource_mut::<UiState>().rope.drag = Some(d);
            return true;
        }
        world.resource_mut::<UiState>().rope.drag = None;
        if d.moved {
            world.resource_mut::<Actions>().push(Action::Mech(MechReq::RopePoints { id: d.start, pts: d.pts, on: Some(d.on) }));
        }
        return true;
    }
    if !buttons.just_pressed(MouseButton::Left) || over_ui || world.resource::<UiState>().hd.hover.is_some() {
        return false;
    }
    let sel = {
        let ed = world.resource::<Editor>();
        rope::selected(&ed.doc, &world.resource::<Selection>().ids)
    };
    if let Some(s) = sel.filter(|s| !s.odd) {
        let grab = GRAB_PX * zoom(world);
        let near = s.pts.iter().enumerate().filter_map(|(i, p)| screen(world, *p).map(|q| (i, q.distance(cur)))).filter(|(_, d)| *d < grab).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((idx, _)) = near {
            world.resource_mut::<UiState>().rope.drag = Some(Drag { start: s.ids[0], idx, pts: s.pts.clone(), on: s.on.clone(), moved: false });
            return true;
        }
    }
    let shift = {
        let k = world.resource::<ButtonInput<KeyCode>>();
        k.pressed(KeyCode::ShiftLeft) || k.pressed(KeyCode::ShiftRight)
    };
    if let Some(ids) = pick(world, cur, r) {
        world.resource_mut::<Actions>().push(Action::Select { ids: Some(ids), add: shift, remove: false, toggle: false, clear: false, min: None, max: None, exact: true });
        return true;
    }
    false
}

fn place(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, esc: bool) -> bool {
    let (enter, pop) = {
        let mut u = world.resource_mut::<UiState>();
        (std::mem::take(&mut u.rope.enter), std::mem::take(&mut u.rope.pop))
    };
    if pop {
        let mut u = world.resource_mut::<UiState>();
        u.rope.pts.pop();
        u.rope.on.pop();
    }
    if enter {
        finish(world);
        return true;
    }
    if esc && !world.resource::<UiState>().rope.pts.is_empty() {
        let mut u = world.resource_mut::<UiState>();
        u.rope.pts.clear();
        u.rope.on.clear();
        return true;
    }
    let Some((cur, r)) = ray.filter(|_| !over_ui) else {
        world.resource_mut::<UiState>().rope.hover = None;
        return false;
    };
    let at = snap(world, cur, r);
    {
        let mut u = world.resource_mut::<UiState>();
        u.rope.hover = at;
        u.thing.ghost = None;
    }
    if !buttons.just_pressed(MouseButton::Left) {
        return true;
    }
    let Some((p, on)) = at else {
        world.resource_mut::<UiState>().rope.last = Some("Наведите на стену, столб или землю — туда встанет точка верёвки".into());
        return true;
    };
    let mut u = world.resource_mut::<UiState>();
    let now = std::time::Instant::now();
    let double = u.rope.last_click.is_some_and(|(t, q)| t.elapsed().as_secs_f32() < DOUBLE_S && q.distance(cur) < 8.0 * u.zoom.max(0.1));
    u.rope.last_click = Some((now, cur));
    // the second press of a double click lands on the point the first one put: it ends the rope there
    if double && u.rope.pts.len() >= 2 {
        drop(u);
        finish(world);
        return true;
    }
    if u.rope.pts.last().is_some_and(|l| rope::dist(*l, p) < 4.0) {
        return true;
    }
    u.rope.pts.push(p);
    u.rope.on.push(on);
    u.rope.last = None;
    let done = !u.rope.many && u.rope.pts.len() >= 2;
    drop(u);
    if done {
        finish(world);
    }
    true
}

#[derive(Default)]
pub struct LivePreview {
    key: Option<LiveKey>,
    pieces: Vec<Vec<[f64; 3]>>,
}

#[derive(PartialEq, Eq)]
enum LiveKey {
    Place {
        pts: Vec<[u64; 3]>,
        slack_bits: u64,
    },
    KnotDrag {
        start: u64,
        idx: usize,
        spans: Vec<(usize, [u64; 3], [u64; 3])>,
    },
    SlackDrag {
        start: u64,
        slack_bits: u32,
        pts: Vec<[u64; 3]>,
    },
}

fn pt_bits(p: [f64; 3]) -> [u64; 3] {
    [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()]
}

/// The rope being put down, the selected one's points, a dragged point or sag, drawn over the view.
pub fn draw(mut g: Gizmos<crate::mech::MechGizmos>, u: Res<UiState>, d: Res<Drawn>, sel: Res<Selection>, mut live: Local<LivePreview>) {
    let pale = Color::srgba(1.0, 0.82, 0.2, 0.9);
    let line = |g: &mut Gizmos<crate::mech::MechGizmos>, c: &[[f64; 3]], col: Color| {
        g.linestrip(c.iter().map(|p| Vec3::from_array(to_bevy(*p))), col);
    };
    if placing(&u) {
        let k = u.rope.kind();
        let mut pts = u.rope.pts.clone();
        let has_hover = u.rope.hover.is_some();
        if let Some((h, _)) = u.rope.hover {
            pts.push(h);
            g.sphere(Isometry3d::from_translation(Vec3::from_array(to_bevy(h))), 4.0, pale);
        }
        for p in &u.rope.pts {
            g.sphere(Isometry3d::from_translation(Vec3::from_array(to_bevy(*p))), 3.0, pale);
        }
        if pts.len() >= 2 {
            let key = LiveKey::Place { pts: pts.iter().copied().map(pt_bits).collect(), slack_bits: k.slack.to_bits() };
            if live.key.as_ref() != Some(&key) {
                let spec = rope::SpanSpec::editor_default(k.slack);
                let last_span = pts.len() - 2;
                live.pieces = pts
                    .windows(2)
                    .enumerate()
                    .map(|(si, w)| {
                        if has_hover && si == last_span {
                            rope::span_provisional(w[0], w[1], spec, false)
                        } else {
                            rope::span_with(w[0], w[1], spec)
                        }
                    })
                    .collect();
                live.key = Some(key);
            }
            for piece in &live.pieces {
                line(&mut g, piece, pale);
            }
        } else {
            live.key = None;
            live.pieces.clear();
        }
        return;
    }
    let Some(i) = d.ropes.iter().position(|r| r.ids.iter().any(|id| sel.ids.contains(id))) else {
        live.key = None;
        live.pieces.clear();
        return;
    };
    let r = &d.ropes[i];
    let accent = Color::srgb(0.45, 0.8, 1.0);
    if !r.odd {
        if let Some(dr) = u.rope.drag.as_ref().filter(|dr| dr.start == r.ids[0]) {
            let moved: Vec<(usize, usize, usize)> = r
                .spans
                .iter()
                .enumerate()
                .filter(|&(_, &(a, b))| (a == dr.idx || b == dr.idx) && a < dr.pts.len() && b < dr.pts.len())
                .map(|(si, &(a, b))| (si, a, b))
                .collect();
            let key = LiveKey::KnotDrag {
                start: r.ids[0],
                idx: dr.idx,
                spans: moved.iter().map(|&(si, a, b)| (si, pt_bits(dr.pts[a]), pt_bits(dr.pts[b]))).collect(),
            };
            if live.key.as_ref() != Some(&key) {
                live.pieces = moved.iter().map(|&(_, a, b)| rope::span_provisional(dr.pts[a], dr.pts[b], r.span_spec(a), false)).collect();
                live.key = Some(key);
            }
            // Unchanged spans come straight from Drawn's settled strips; only the 1-2 spans touching the dragged knot simulate.
            for (si, &(a, b)) in r.spans.iter().enumerate() {
                if a == dr.idx || b == dr.idx {
                    continue;
                }
                if let Some(piece) = d.curves.get(i).and_then(|c| c.get(si)) {
                    line(&mut g, piece, accent);
                }
            }
            for piece in &live.pieces {
                line(&mut g, piece, accent);
            }
            for p in &dr.pts {
                g.sphere(Isometry3d::from_translation(Vec3::from_array(to_bevy(*p))), 3.5, accent);
            }
            return;
        }
        if let Some((_, s)) = u.rope.slack_drag.filter(|(id, _)| *id == r.ids[0]) {
            let key = LiveKey::SlackDrag { start: r.ids[0], slack_bits: s.to_bits(), pts: r.pts.iter().copied().map(pt_bits).collect() };
            if live.key.as_ref() != Some(&key) {
                let fast = r.spans.len() > rope::PROVISIONAL_FULL_LIMIT;
                live.pieces = r
                    .spans
                    .iter()
                    .map(|&(a, b)| rope::span_provisional(r.pts[a], r.pts[b], rope::SpanSpec { slack: s as f64, ..r.span_spec(a) }, fast))
                    .collect();
                live.key = Some(key);
            }
            for piece in &live.pieces {
                line(&mut g, piece, accent);
            }
            for p in &r.pts {
                g.sphere(Isometry3d::from_translation(Vec3::from_array(to_bevy(*p))), 3.5, accent);
            }
            return;
        }
    }
    live.key = None;
    live.pieces.clear();
    if let Some(pieces) = d.curves.get(i) {
        for piece in pieces {
            line(&mut g, piece, accent);
        }
    }
    for p in &r.pts {
        g.sphere(Isometry3d::from_translation(Vec3::from_array(to_bevy(*p))), 3.5, accent);
    }
}

fn metres(u: f64) -> String {
    super::prop::metres(u)
}

/// The tool's panel under the tiles of «Игровые»: the kind and how many points.
pub fn options(ui: &mut egui::Ui, u: &mut UiState) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for k in rope::KINDS {
            let on = u.rope.kind().key == k.key && u.rope.own.is_empty();
            let r = theme::chip(ui, &u.icons, None, k.label, None, on).on_hover_text(k.what);
            theme::mark(ui.ctx(), format!("rope:kind:{}", k.key), r.rect);
            if r.clicked() {
                u.rope.kind = Some(k.key);
                u.rope.own.clear();
            }
        }
        if own_chip(ui, &u.icons, &u.rope.own) {
            super::matrow::ask("rope:kind:own", |n| Action::Mech(MechReq::RopeDraft { material: n }));
        }
    });
    let r = ui.checkbox(&mut u.rope.many, "Через несколько точек");
    theme::mark(ui.ctx(), "rope:many", r.rect);
    let hint = if u.rope.many {
        "{mouse:left} по точкам, через которые пройдёт верёвка. Enter или {mouse:double} — закончить; Backspace убирает последнюю точку."
    } else {
        "{mouse:left} там, где верёвка начинается, потом там, где кончается. Точка прилипает к верху столба, к углу блока или к поверхности."
    };
    super::prop::note(ui, hint);
    if !u.rope.pts.is_empty() {
        let len: f64 = u.rope.pts.windows(2).map(|w| rope::dist(w[0], w[1])).fold(0.0, |a, b| a + b);
        ui.label(theme::dim(format!("Поставлено точек: {}, длина {}", u.rope.pts.len(), metres(len))));
    }
    if let Some(l) = &u.rope.last {
        ui.label(egui::RichText::new(l).color(theme::WARN));
    }
}

/// «Свой…» after the kinds: lit with the own material's name when there is one. True when clicked.
fn own_chip(ui: &mut egui::Ui, icons: &crate::icons::IconSet, own: &str) -> bool {
    let (text, tip) = if own.is_empty() {
        ("Свой…".to_string(), "Свой материал: любой из окна материалов".to_string())
    } else {
        (format!("Свой: {}", super::matrow::short(own)), format!("{own}\nНажмите — выбрать другой в окне материалов"))
    };
    let r = theme::chip(ui, icons, None, &text, None, !own.is_empty()).on_hover_text(tip);
    theme::mark(ui.ctx(), "rope:kind:own", r.rect);
    r.clicked()
}

/// The card of a selected rope.
pub fn card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, r: &rope::Rope) {
    let id = r.ids[0];
    let k = r.kind();
    super::prop::title(ui, k.map_or("Верёвка", |k| k.label));
    let len = r.length();
    let deep = r.max_sag();
    let r1 = ui
        .label(theme::dim(format!("{} точки · {} · провис ≈ {}", r.pts.len(), metres(len), metres(deep))))
        .on_hover_text("Примерный провис в покое под силой тяжести (без ветра и столкновений)");
    theme::mark(ui.ctx(), "rope:summary", r1.rect);
    if r.odd {
        let n = ui.label(egui::RichText::new(rope::ODD_NOTE).color(theme::WARN));
        theme::mark(ui.ctx(), "rope:odd", n.rect);
        ui.label(theme::faint(format!("Материал: {} · толщина {}", r.material, metres(r.width))));
        return;
    }
    super::prop::section(ui, "Вид");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for kk in rope::KINDS {
            let on = k.is_some_and(|k| k.key == kk.key);
            let b = theme::chip(ui, &u.icons, None, kk.label, None, on).on_hover_text(kk.what);
            theme::mark(ui.ctx(), format!("rope:kind:{}", kk.key), b.rect);
            if b.clicked() && !on {
                actions.push(Action::Mech(MechReq::RopeSet { id, slack: None, width: None, kind: Some(kk.key.into()), wind: None, material: None }));
            }
        }
        let own = if k.is_none() { r.material.trim_end_matches(".vmt").to_string() } else { String::new() };
        if own_chip(ui, &u.icons, &own) {
            super::matrow::ask("rope:kind:own", move |n| Action::Mech(MechReq::RopeSet { id, slack: None, width: None, kind: None, wind: None, material: Some(n) }));
        }
    });
    super::prop::section(ui, "Размеры");
    egui::Grid::new("rope_nums").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
        ui.label(super::kb("Провис"));
        let mut s = match u.rope.slack_drag {
            Some((i, s)) if i == id => s,
            _ => r.slack() as f32,
        };
        let rigid = r.is_rigid();
        let est_drop = if rigid {
            0.0
        } else if let Some((_, v)) = u.rope.slack_drag.filter(|(i, _)| *i == id) {
            let bits = v.to_bits();
            match u.rope.sag_preview {
                Some((pi, pb, val)) if pi == id && pb == bits => val,
                _ => {
                    let val = r.max_sag_with_slack(v as f64);
                    u.rope.sag_preview = Some((id, bits, val));
                    val
                }
            }
        } else {
            u.rope.sag_preview = None;
            deep
        };
        let tip = if rigid {
            "Эта верёвка жёсткая, поэтому она остаётся прямой и не провисает. Ползунок на её форму не влияет."
        } else {
            "Насколько сильно верёвка провисает: потяните вправо — провис станет больше. Рядом показан примерный провис в покое (без ветра и столкновений)."
        };
        let resp = ui
            .vertical(|ui| {
                let resp = ui
                    .horizontal(|ui| {
                        let resp = ui.add(egui::Slider::new(&mut s, 0.0..=400.0).show_value(false)).on_hover_text(tip);
                        ui.label(theme::dim(format!("≈ {}", metres(est_drop)))).on_hover_text(tip);
                        resp
                    })
                    .inner;
                if rigid {
                    ui.add(egui::Label::new(theme::faint("жёсткая — остаётся прямой")).wrap()).on_hover_text(tip);
                }
                resp
            })
            .inner;
        theme::mark(ui.ctx(), "rope:slack", resp.rect);
        if resp.dragged() || resp.changed() {
            u.rope.slack_drag = Some((id, s));
        }
        if resp.drag_stopped() || (resp.changed() && !resp.dragged()) {
            u.rope.slack_drag = None;
            u.rope.sag_preview = None;
            if (s as f64 - r.slack()).abs() > 0.01 {
                actions.push(Action::Mech(MechReq::RopeSet { id, slack: Some(s.round() as f64), width: None, kind: None, wind: None, material: None }));
            }
        }
        ui.end_row();
        ui.label(super::kb("Толщина"));
        // the field's value lives here while it is dragged or typed into, and is written once at the end
        let mut w = match u.rope.width_edit {
            Some((i, v)) if i == id => v,
            _ => r.width as f32,
        };
        let cur = r.width;
        let dv = egui::DragValue::new(&mut w).range(0.5..=64.0).speed(0.1).custom_formatter(|n, _| super::prop::metres(n)).custom_parser(super::prop::parse_len);
        let t = super::typing::num(ui, super::typing::Owner::Ent(id), egui::Id::new(("rope:typed", id)), dv, || super::prop::metres(cur), super::prop::parse_len, move |x| {
            Some(Action::Mech(MechReq::RopeSet { id, slack: None, width: Some(x.clamp(0.5, 64.0)), kind: None, wind: None, material: None }))
        });
        let resp = t.resp.on_hover_text("Толщина верёвки; потяните мышью или введите число в метрах");
        theme::mark(ui.ctx(), "rope:width", resp.rect);
        // typing is taken by the field itself; here only a drag
        if !t.typing && resp.dragged() {
            u.rope.width_edit = Some((id, w));
        } else if !t.typing && (resp.drag_stopped() || (resp.changed() && !resp.dragged() && !resp.has_focus())) {
            u.rope.width_edit = None;
            if (w as f64 - r.width).abs() > 0.01 {
                actions.push(Action::Mech(MechReq::RopeSet { id, slack: None, width: Some(w as f64), kind: None, wind: None, material: None }));
            }
        }
        ui.end_row();
    });
    let mut wind = r.wind;
    let resp = ui
        .checkbox(&mut wind, "Качается на ветру")
        .on_hover_text("В игре верёвка слегка колышется; снимите галочку для натянутого троса. В редакторе показан примерный вид в покое (без ветра и столкновений).");
    theme::mark(ui.ctx(), "rope:wind", resp.rect);
    if wind != r.wind {
        actions.push(Action::Mech(MechReq::RopeSet { id, slack: None, width: None, kind: None, wind: Some(wind), material: None }));
    }
    super::prop::note(ui, "В редакторе показан примерный вид в покое — без ветра и столкновений в игре.");
    let on = r.on.iter().filter(|o| o.is_some()).count();
    if on > 0 {
        ui.label(theme::faint(format!("Концов на вещах: {on}. Подвиньте вещь — конец пойдёт за ней.")));
    }
    super::prop::note(ui, "{mouse:drag} за точку на верёвке — передвинуть её. {key:sel.delete} убирает всю верёвку, {key:sel.duplicate} делает рядом такую же отдельную.");
}

/// The rope being put down: its length by the pointer; the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if actions.ui_report.is_object() {
        actions.ui_report["rope"] = serde_json::json!({
            "placing": placing(&u), "points": u.rope.pts, "hover": u.rope.hover.map(|h| serde_json::json!({"at": h.0, "on": h.1})),
            "dragging": u.rope.drag.as_ref().map(|d| d.idx), "kind": u.rope.kind().key, "many": u.rope.many,
        });
    }
    if !placing(&u) || u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let mut pts = u.rope.pts.clone();
    if let Some((h, _)) = u.rope.hover {
        pts.push(h);
    }
    let len: f64 = pts.windows(2).map(|w| rope::dist(w[0], w[1])).fold(0.0, |a, b| a + b);
    let text = if u.rope.pts.is_empty() {
        crate::cmds::fill(&format!("{}: {{mouse:left}} там, где она начинается", u.rope.kind().label))
    } else {
        format!("{} · {}", u.rope.kind().label, metres(len))
    };
    let zoom = u.zoom.max(0.1);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("rope_hint")));
    let g = painter.layout(text, egui::FontId::proportional(13.0), theme::TEXT, theme::hint_wrap());
    let at = theme::beside_cursor(egui::pos2(c.x / zoom, c.y / zoom), g.size() + egui::vec2(10.0, 10.0), egui::vec2(13.0, 15.0)) + egui::vec2(5.0, 5.0);
    let rect = egui::Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(rect, 4.0, theme::SURFACE);
    painter.galley(at, g, theme::TEXT);
    theme::mark(ctx, "rope:hint", rect);
}
