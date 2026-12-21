//! Flat views like Hammer's: from above, from the front, from the side. Each is a floating window or a cell of
//! the work area (see `layout`), with a grid, pan and zoom, picking and box selection. Blocks are drawn by their
//! own edges. The selection gets a frame: its handles resize the blocks by the step, the round one above turns
//! them, a drag inside moves them (Shift or Alt at the press — a copy). With «Блок» a drag draws a new block.

mod draw;
mod edges;
pub mod geom;
mod layout;

pub use geom::{Axis, Layout};
pub use layout::{add, docked, lens_on};

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Pos2, Rect, Sense, TextureId, vec2};

use super::extra::Cx;
use super::theme::{self, ACCENT};
use super::{Tool, UiState};
use crate::actions::Action;
use crate::brushes::BrushReq;
use crate::layers::Layer;
use crate::minimap::{self, Minimap};
use draw::{Vw, src_box};
use geom::{Grip, P2};

enum Drag {
    Pan,
    /// Things picked by this press: `copy` leaves them and moves copies.
    Move { start: Pos2, ids: Vec<u64>, copy: bool },
    Boxed { start: Pos2 },
    /// The whole selection, its blocks and its things.
    Body { start: Pos2, copy: bool },
    /// A handle of the frame round the selected blocks, and that frame at the press.
    Grip { start: Pos2, grip: Grip, lo: P2, hi: P2 },
    /// The turn handle: about `centre`, from the pointer's direction at the press.
    Turn { centre: P2, from: f32 },
    /// A new block from this point of the plane.
    Draw { from: P2 },
}

/// Grab distance of a frame handle and half its drawn size, points.
const GRIP_REACH: f32 = 8.0;
const GRIP_HALF: f32 = 4.5;
/// How far above the frame the turn handle sits, points.
const TURN_LIFT: f32 = 22.0;

pub struct View {
    pub on: bool,
    pub center: (f32, f32),
    /// Pixels per unit.
    pub scale: f32,
    pub follow: bool,
    /// Front and side views show only a slab this deep (each way) around `at`: the whole forest would
    /// be one green wall.
    pub depth: f32,
    pub at: f32,
    drag: Option<Drag>,
    /// Esc let go of the drag; the button is still down.
    cancelled: bool,
    /// Shown on this map already: the first showing puts the whole map in sight.
    fitted: bool,
    arrange: bool,
    /// Drawn this frame, floating or docked.
    pub shown: bool,
    /// Things drawn last frame, for the `ui` report.
    pub drawn: usize,
    pub dots: usize,
    /// Blocks drawn, and of them by their edges.
    pub blocks: usize,
    pub edged: usize,
    pub ms: f32,
    /// What the pointer was over last frame: a thing, or a block; for the `ui` report.
    pub hover: Option<u64>,
    pub hover_block: Option<u64>,
}

impl Default for View {
    fn default() -> Self {
        Self { on: false, center: (0.0, 0.0), scale: 0.06, follow: true, depth: 1500.0, at: 0.0, drag: None, cancelled: false, fitted: false, arrange: false, shown: false, drawn: 0, dots: 0, blocks: 0, edged: 0, ms: 0.0, hover: None, hover_block: None }
    }
}

impl View {
    fn drag_word(&self) -> Option<&'static str> {
        self.drag.as_ref().map(|d| match d {
            Drag::Pan => "pan",
            Drag::Move { .. } => "move",
            Drag::Boxed { .. } => "frame",
            Drag::Body { .. } => "body",
            Drag::Grip { .. } => "grip",
            Drag::Turn { .. } => "turn",
            Drag::Draw { .. } => "draw",
        })
    }
}

#[derive(Default)]
pub struct Views {
    pub v: [View; 3],
    edges: edges::Edges,
    /// The view under the pointer this frame, and the map point there.
    pub hovered: Option<Axis>,
    point: Option<[f32; 3]>,
    /// The box of the blocks selected last, for the measure a new block drawn in a flat view does not give.
    last_box: Option<([f64; 3], [f64; 3])>,
    /// The selection may be tipped over (the front and side views' turn handle), as the 3D rings judge it.
    pub tilt: bool,
    /// The whole map's box as the first 3D view frames it (no sky room, no tool blocks), set at load.
    pub map_box: Option<([f32; 3], [f32; 3])>,
    /// The map the cached outlines and `last_box` belong to.
    epoch: u64,
    /// A split being dragged: the docked column's width and the lower row's height, before they go to the settings.
    dock_live: Option<(f32, f32)>,
}

impl Views {
    pub fn toggle(&mut self, a: Axis) {
        let v = &mut self.v[a.index()];
        v.on = !v.on;
    }

    pub fn set(&mut self, a: Axis, on: bool) {
        self.v[a.index()].on = on;
    }

    pub fn get(&self, a: Axis) -> &View {
        &self.v[a.index()]
    }

    pub fn editing(&self) -> bool {
        self.v.iter().any(|v| matches!(v.drag, Some(Drag::Move { .. } | Drag::Body { .. } | Drag::Grip { .. } | Drag::Turn { .. } | Drag::Draw { .. })))
    }

    /// Forgets a drag in progress in every view: its release then does nothing.
    pub fn drop_drags(&mut self) {
        for v in self.v.iter_mut() {
            v.drag = None;
        }
    }

    /// Puts the open views side by side along the bottom of the 3D view.
    pub fn arrange(&mut self) {
        for v in self.v.iter_mut() {
            v.arrange = true;
        }
    }

    /// Once per frame, before any view draws.
    fn begin(&mut self, bk: Option<&crate::brushes::Brushes>, epoch: u64) {
        // another map, or another tab: nothing kept from the one before
        if epoch != self.epoch {
            self.epoch = epoch;
            self.edges = Default::default();
            self.last_box = None;
            for v in self.v.iter_mut() {
                v.fitted = false;
            }
        }
        self.edges.frame(bk, epoch);
        self.hovered = None;
        self.point = None;
        for v in self.v.iter_mut() {
            v.shown = false;
        }
    }

    /// The views drawn this frame, for the `ui` report.
    pub fn report(&self, layout: Layout) -> serde_json::Value {
        let views: Vec<serde_json::Value> = Axis::ALL
            .iter()
            .filter(|a| self.get(**a).shown)
            .map(|a| {
                let v = self.get(*a);
                serde_json::json!({"view": a.code(), "docked": layout.docked().contains(a), "cached": self.edges.len(), "drawn": v.drawn, "dots": v.dots, "blocks": v.blocks, "edged": v.edged, "ms": (v.ms * 100.0).round() / 100.0,
                    "hover": v.hover, "hover_block": v.hover_block, "scale": v.scale, "center": [v.center.0, v.center.1], "at": v.at, "drag": v.drag_word()})
            })
            .collect();
        serde_json::json!(views)
    }
}

impl UiState {
    /// The map point under the pointer in a flat view, for a paste there.
    pub fn flat_point(&self) -> Option<[f32; 3]> {
        self.extra.ortho.hovered.and(self.extra.ortho.point)
    }

    /// The flat view under the pointer, for the arrow keys.
    pub fn flat_axes(&self) -> Option<(usize, usize, usize)> {
        self.extra.ortho.hovered.map(Axis::axes)
    }
}

pub struct CamInfo {
    pub pos: [f32; 3],
    /// Bevy forward.
    pub dir: Vec3,
}

/// What every flat view draws from.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub cam: Option<&'a CamInfo>,
    pub mm: &'a Minimap,
    pub mm_tex: Option<TextureId>,
    /// Boxes of the map's blocks and the brush of each (empty until the brushes are loaded).
    pub boxes: &'a [([f32; 3], [f32; 3])],
    pub ids: &'a [u64],
    pub bk: Option<&'a crate::brushes::Brushes>,
}

pub fn windows(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, sc: Scene, view_rect: Rect, mut zones: Option<&mut crate::zones::Top>) {
    let docked = Layout::parse(&cx.settings.view_layout).docked();
    let floating = |u: &UiState, a: Axis| u.extra.ortho.v[a.index()].on && !docked.contains(&a);
    let open_n = Axis::ALL.iter().filter(|a| floating(u, **a)).count();
    let mut slot = 0;
    for a in Axis::ALL {
        if !floating(u, a) {
            continue;
        }
        let k = slot;
        slot += 1;
        let w = ((view_rect.width() - 24.0) / open_n.max(1) as f32 - 8.0).clamp(240.0, 520.0);
        let h = (view_rect.height() * 0.42).clamp(200.0, 420.0);
        let pos = egui::pos2(view_rect.left() + 12.0 + k as f32 * (w + 8.0), view_rect.bottom() - h - 44.0);
        let mut open = true;
        let mut win = egui::Window::new(a.title()).constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new(("ortho", a.code()))).open(&mut open).resizable(true).default_size(crate::ui::theme::fit_size([w, h])).default_pos(pos).collapsible(true);
        if std::mem::take(&mut u.extra.ortho.v[a.index()].arrange) {
            win = win.current_pos(pos);
        }
        let z = if a == Axis::Top { zones.as_deref_mut() } else { None };
        win.show(ctx, |ui| view_ui(ui, u, cx, a, sc, z));
        if !open {
            u.extra.ortho.v[a.index()].on = false;
        }
    }
}

/// The selection's frame, the blocks inside and the things, as a drag in progress has them now.
#[derive(Clone, Copy)]
enum Live {
    Still,
    Shift(P2),
    Fit { lo: P2, hi: P2, nlo: P2, nhi: P2 },
    Turn { c: P2, deg: f32 },
}

impl Live {
    fn map(self, p: P2) -> P2 {
        match self {
            Live::Still => p,
            Live::Shift(d) => [p[0] + d[0], p[1] + d[1]],
            Live::Fit { lo, hi, nlo, nhi } => geom::refit(p, lo, hi, nlo, nhi),
            Live::Turn { c, deg } => geom::turn(p, c, deg),
        }
    }
}

/// What a press would take hold of.
#[derive(Clone, Copy, PartialEq)]
enum Hot {
    Grip(Grip),
    Turn,
}

fn ctrl_of(ui: &egui::Ui) -> bool {
    ui.input(|i| i.modifiers.ctrl || i.modifiers.command)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn view_ui(ui: &mut egui::Ui, u: &mut UiState, cx: &mut Cx, a: Axis, sc: Scene, mut zones: Option<&mut crate::zones::Top>) {
    let t0 = std::time::Instant::now();
    let ai = a.index();
    u.extra.ortho.v[ai].shown = true;
    let mut fit_sel = false;
    let picked: Vec<(u64, [f32; 3], [f32; 3])> = cx
        .brush
        .map(|b| b.ids.iter().zip(&b.boxes).map(|(id, (l, h))| (*id, l.map(|x| x as f32), h.map(|x| x as f32))).collect())
        .unwrap_or_default();
    if let Some(b) = cx.brush.filter(|b| b.count > 0) {
        u.extra.ortho.last_box = Some((b.lo, b.hi));
    }
    let mut fit_map = false;
    ui.horizontal_wrapped(|ui| {
        let v = &mut u.extra.ortho.v[ai];
        ui.checkbox(&mut v.follow, "за камерой").on_hover_text("Середина вида идёт за 3D-камерой");
        let b = ui.small_button("К выбранному").on_hover_text(crate::cmds::fill("Показать выбранное посередине. {mouse:double} по вещи или блоку — тоже"));
        super::theme::mark(ui.ctx(), format!("ortho:fit:{}", a.code()), b.rect);
        if b.clicked() {
            fit_sel = true;
        }
        let b = ui.small_button("Вся карта").on_hover_text("Показать всю карту целиком");
        super::theme::mark(ui.ctx(), format!("ortho:all:{}", a.code()), b.rect);
        if b.clicked() {
            fit_map = true;
        }
        if a != Axis::Top {
            ui.add(egui::DragValue::new(&mut v.depth).range(64.0..=40000.0).speed(20.0).prefix("± ").suffix(" ед.")).on_hover_text("Какую толщу показывать: столько в обе стороны от камеры или выбранного");
        }
    });
    let size = (ui.available_size() - vec2(2.0, 2.0)).max(vec2(40.0, 40.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    super::theme::mark(ui.ctx(), format!("ortho:{}", a.code()), rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(17, 18, 20));

    // where the view looks
    if u.extra.ortho.v[ai].follow {
        if let Some(c) = sc.cam {
            u.extra.ortho.v[ai].center = a.flat(c.pos);
            u.extra.ortho.v[ai].at = a.depth(c.pos);
        }
    }
    if !u.extra.ortho.v[ai].fitted && sc.cam.is_some() {
        u.extra.ortho.v[ai].fitted = true;
        fit_map = true;
    }
    if fit_map {
        if let Some((lo, hi)) = u.extra.ortho.map_box.or_else(|| map_box(sc)) {
            frame_on(&mut u.extra.ortho.v[ai], a, lo, hi, rect);
            // from the front and the side the slab is the camera's, so what is near it shows
            if a != Axis::Top {
                if let Some(c) = sc.cam {
                    u.extra.ortho.v[ai].at = a.depth(c.pos);
                }
            }
        }
    }
    if fit_sel {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        let things = cx.sel.ids.iter().filter_map(|id| cx.ents.pick.get(id)).map(|p| src_box(p.lo, p.hi));
        for (l, h) in things.chain(picked.iter().map(|(_, l, h)| (*l, *h))) {
            for k in 0..3 {
                lo[k] = lo[k].min(l[k]);
                hi[k] = hi[k].max(h[k]);
            }
        }
        if lo[0] <= hi[0] {
            frame_on(&mut u.extra.ortho.v[ai], a, lo, hi, rect);
        }
    }
    // zoom about the cursor, pan with the middle or right button, or Space and the left
    let hover = resp.hover_pos();
    if hover.is_some() {
        u.extra.ortho.hovered = Some(a);
    }
    if let Some(hp) = hover {
        let sd = ui.input(|i| i.smooth_scroll_delta.y);
        if sd != 0.0 {
            let v = &mut u.extra.ortho.v[ai];
            let before = to_world(v, rect, hp);
            // about a fifth per wheel notch
            v.scale = (v.scale * 1.004f32.powf(sd)).clamp(0.002, 8.0);
            let after = to_world(v, rect, hp);
            v.center.0 += before.0 - after.0;
            v.center.1 += before.1 - after.1;
            v.follow = false;
        }
    }
    let typing = u.typing || u.text_typing || ui.ctx().egui_wants_keyboard_input();
    let space = !typing && ui.input(|i| i.key_down(egui::Key::Space));
    // Esc lets go of a drag: nothing it would do on release happens
    if !typing && u.extra.ortho.v[ai].drag.is_some() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        if matches!(u.extra.ortho.v[ai].drag, Some(Drag::Boxed { .. })) {
            u.frame.top_req = None;
        }
        u.extra.ortho.v[ai].drag = None;
        u.extra.ortho.v[ai].cancelled = true;
    }
    if !ui.input(|i| i.pointer.any_down()) {
        u.extra.ortho.v[ai].cancelled = false;
    }
    let panning = resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) || (resp.dragged_by(egui::PointerButton::Primary) && matches!(u.extra.ortho.v[ai].drag, Some(Drag::Pan)));
    if panning {
        let d = resp.drag_delta();
        let v = &mut u.extra.ortho.v[ai];
        v.center.0 -= d.x / v.scale;
        v.center.1 += d.y / v.scale;
        v.follow = false;
        v.drag = Some(Drag::Pan);
    }
    let vw = {
        let v = &u.extra.ortho.v[ai];
        Vw { a, rect, center: v.center, scale: v.scale, at: v.at, depth: v.depth }
    };
    let s = vw.scale;
    if let Some(hp) = hover {
        let w = vw.world(hp);
        let d = match (a, sc.bk) {
            (Axis::Top, Some(b)) => b.ground_z(w[0] as f64, w[1] as f64, vw.at as f64, 64.0, &Default::default()).map_or(vw.at, |z| z as f32),
            _ => vw.at,
        };
        let p = a.lift3(w[0] as f64, w[1] as f64, d as f64);
        u.extra.ortho.point = Some(p.map(|x| x as f32));
    }

    let step = cx.view.block_grid();
    let drawn_step = draw::grid(&painter, &vw, step);

    // the picture from above under the top view
    if a == Axis::Top {
        if let (Some(t), true) = (sc.mm_tex, sc.mm.size.0 > 0) {
            let c0 = minimap::to_source(sc.mm, 0.0, 0.0);
            let c1 = minimap::to_source(sc.mm, 1.0, 1.0);
            let r = Rect::from_two_pos(vw.scr([c0[0], c0[1]]), vw.scr([c1[0], c1[1]]));
            painter.image(t, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(110));
        } else if let Some(b) = sc.bk {
            // the picture is not made yet: the squares of the ground, thin, so there is something to go by
            let line = egui::Stroke::new(1.0, Color32::from_rgb(52, 70, 50));
            for i in b.info.values().filter(|i| i.geo.disp) {
                let (l, h) = (a.flat64(i.geo.lo), a.flat64(i.geo.hi));
                if vw.sees(l, h) {
                    painter.rect_stroke(vw.rect_of(l, h), 0.0, line, egui::StrokeKind::Middle);
                }
            }
        }
    }

    // «Границы мира» open: the engine's limit and the playable box
    if let Some((lo, hi)) = crate::bounds::overlay() {
        let lim = crate::bounds::LIMIT as f32;
        let (l, h) = (a.flat([-lim, -lim, -lim]), a.flat([lim, lim, lim]));
        painter.rect_stroke(vw.rect_of([l.0, l.1], [h.0, h.1]), 0.0, egui::Stroke::new(1.5, Color32::from_rgb(220, 86, 72)), egui::StrokeKind::Middle);
        let (l, h) = (a.flat(lo.map(|x| x as f32)), a.flat(hi.map(|x| x as f32)));
        painter.rect_stroke(vw.rect_of([l.0, l.1], [h.0, h.1]), 0.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Middle);
    }

    // blocks by their edges
    let pass = draw::brushes(&painter, &vw, sc.boxes, sc.ids, sc.bk, &mut u.extra.ortho.edges, hover);
    let nb = pass.drawn;

    // how a drag in progress has the selection now
    let ctrl_now = ctrl_of(ui);
    let now = resp.interact_pointer_pos();
    let frame = cx.brush.filter(|b| b.count > 0).map(|b| (a.flat64(b.lo), a.flat64(b.hi)));
    let mut held = false;
    let live = match (&u.extra.ortho.v[ai].drag, now) {
        (Some(Drag::Body { start, .. } | Drag::Move { start, .. }), Some(p)) => {
            let o = snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl_now);
            Live::Shift([o.0, o.1])
        }
        (Some(Drag::Grip { start, grip, lo, hi }), Some(p)) => {
            let g = grip.point(*lo, *hi);
            let to = [g[0] + (p.x - start.x) / s, g[1] - (p.y - start.y) / s];
            let (nlo, nhi, h) = geom::pull(*lo, *hi, *grip, to, cx.view.move_step(ctrl_now));
            held = h;
            Live::Fit { lo: *lo, hi: *hi, nlo, nhi }
        }
        (Some(Drag::Turn { centre, from }), Some(p)) => {
            let deg = geom::snap_angle(geom::angle(*centre, vw.world(p)) - from, turn_step(cx, ctrl_now));
            Live::Turn { c: *centre, deg }
        }
        _ => Live::Still,
    };
    let moving: std::collections::HashSet<u64> = match &u.extra.ortho.v[ai].drag {
        Some(Drag::Move { ids, .. }) => ids.iter().copied().collect(),
        Some(Drag::Body { .. }) => cx.sel.ids.iter().copied().collect(),
        Some(Drag::Turn { .. }) if a == Axis::Top => cx.sel.ids.iter().copied().collect(),
        _ => Default::default(),
    };

    // things
    let mut drawn = 0;
    let mut dots = 0;
    let mut best: Option<(f32, f32, u64)> = None;
    let mut best_other: Option<(f32, f32, u64)> = None;
    let mut thing_frame: Option<(P2, P2)> = None;
    let mode = cx.view.mode;
    let named = s >= 0.25;
    let mut labels: Vec<(bool, u64, Pos2, Color32)> = Vec::new();
    for (id, pi) in &cx.ents.pick {
        if !shown(cx, *id) {
            continue;
        }
        let layer = cx.ents.layer.get(id);
        let (lo, hi) = src_box(pi.lo, pi.hi);
        let (l0, l1) = a.flat(lo);
        let (h0, h1) = a.flat(hi);
        if !vw.sees([l0, l1], [h0, h1]) || !vw.in_slab(lo, hi) {
            continue;
        }
        let sel = cx.sel.ids.contains(id);
        if sel {
            let (fl, fh) = thing_frame.unwrap_or(([f32::MAX; 2], [f32::MIN; 2]));
            thing_frame = Some(([fl[0].min(l0), fl[1].min(l1)], [fh[0].max(h0), fh[1].max(h1)]));
        }
        let lv = if moving.contains(id) { live } else { Live::Still };
        let r = match lv {
            // a turn carries the thing's middle round the frame's; its box is only a mark of where it stands
            Live::Turn { .. } => Rect::from_center_size(vw.scr(lv.map([(l0 + h0) / 2.0, (l1 + h1) / 2.0])), vw.rect_of([l0, l1], [h0, h1]).size()),
            _ => Rect::from_two_pos(vw.scr(lv.map([l0, l1])), vw.scr(lv.map([h0, h1]))),
        };
        let col = if sel { ACCENT } else { draw::layer_color(layer) };
        let plant = matches!(layer, Some(Layer::Trees | Layer::Plants)) && !sel;
        if r.width() < 3.0 && r.height() < 3.0 {
            painter.rect_filled(Rect::from_center_size(r.center(), vec2(2.0, 2.0)), 0.0, col);
            dots += 1;
        } else if plant {
            // crowns overlap into a wall; a trunk mark keeps the forest readable
            let c = col.gamma_multiply(0.7);
            if a == Axis::Top {
                painter.circle_stroke(r.center(), (r.width().min(r.height()) * 0.18).clamp(1.5, 8.0), egui::Stroke::new(1.0, c));
            } else {
                painter.line_segment([r.center_bottom(), r.center_top()], egui::Stroke::new(1.0, c));
                painter.circle_filled(r.center_bottom(), 1.5, c);
            }
        } else if cx.ents.markers.contains(id) {
            // a point thing: a mark and, near enough, its name
            let q = r.center();
            let k = 4.5;
            painter.add(egui::Shape::convex_polygon(vec![q + vec2(0.0, -k), q + vec2(k, 0.0), q + vec2(0.0, k), q + vec2(-k, 0.0)], col.gamma_multiply(0.35), egui::Stroke::new(1.2, col)));
            labels.push((sel, *id, q + vec2(7.0, 0.0), col));
        } else {
            let stroke = egui::Stroke::new(if sel { 1.6 } else { 1.0 }, col.gamma_multiply(if sel { 1.0 } else { 0.8 }));
            if pi.model.is_some() && r.width().max(r.height()) > 10.0 {
                // the model's own box turned as it stands, and a tick the way it faces
                let (hull, c, tip) = draw::turned_box(a, pi);
                let pts: Vec<Pos2> = hull.iter().map(|p| vw.scr(lv.map(*p))).collect();
                painter.add(egui::Shape::closed_line(pts, stroke));
                painter.line_segment([vw.scr(lv.map(c)), vw.scr(lv.map(tip))], stroke);
            } else {
                painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Middle);
            }
        }
        drawn += 1;
        if let Some(hp) = hover {
            let rr = r.expand(4.0);
            if rr.contains(hp) {
                let area = r.width() * r.height();
                let d = r.center().distance(hp);
                // a thing of another mode is not there for the pointer; it is only named when clicked
                let slot = if crate::modes::ent_ok_in(mode, cx.ents, *id) { &mut best } else { &mut best_other };
                if slot.is_none_or(|b| area < b.0 || (area == b.0 && d < b.1)) {
                    *slot = Some((area, d, *id));
                }
            }
        }
    }
    // names of point things: the selected and the one under the pointer first, then any that find room
    {
        let hov = best.map(|b| b.2);
        labels.sort_by_key(|l| !(l.0 || Some(l.1) == hov));
        let mut taken: Vec<Rect> = Vec::new();
        for (sel, id, at, col) in labels {
            let first = sel || Some(id) == hov;
            if !(named || first) || taken.len() >= 160 {
                continue;
            }
            let g = painter.layout_no_wrap(super::overlay::title(cx.ed, cx.cat, id), egui::FontId::proportional(10.5), col.gamma_multiply(0.9));
            let r = egui::Align2::LEFT_CENTER.anchor_size(at, g.size()).expand(1.5);
            if !first && taken.iter().any(|t| t.intersects(r)) {
                continue;
            }
            taken.push(r);
            if first {
                painter.rect_filled(r, 2.0, Color32::from_black_alpha(170));
            }
            painter.galley(r.min + vec2(1.5, 1.5), g, col);
        }
    }
    for id in cx.finder.ids.iter().take(4000) {
        if let Some(pi) = cx.ents.pick.get(id) {
            let (lo, hi) = src_box(pi.lo, pi.hi);
            let c = a.flat([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]);
            let q = vw.scr([c.0, c.1]);
            if rect.contains(q) {
                painter.circle_stroke(q, 4.0, egui::Stroke::new(1.5, Color32::from_rgb(255, 150, 60)));
            }
        }
    }
    // the soundscapes of the «Мир» tab
    if let Some(z) = zones.as_deref() {
        z.paint(&painter, s, |x, y| vw.scr([x, y]));
    }
    // the camera
    if let Some(c) = sc.cam {
        let hfov = (a == Axis::Top).then(|| {
            let aspect = u.view_rect.map_or(16.0 / 9.0, |r| r.width() / r.height().max(1.0));
            2.0 * ((cx.settings.fov.to_radians() * 0.5).tan() * aspect).atan()
        });
        draw::camera(&painter, &vw, c.pos, c.dir, hfov);
    }

    let hovered_id = best.map(|b| b.2);
    // a block of another mode is not there for the pointer, as in the 3D view
    let brush_kind = pass.hover.map(|b| crate::modes::thing_of_brush_in(sc.bk, cx.ed, b.1)).filter(|t| mode != crate::modes::Mode::All && !mode.picks(*t));
    let brush_hover = pass.hover.filter(|_| brush_kind.is_none());

    // the selected blocks, as the drag has them
    let mut over_brush = false;
    let many = picked.len() > 400;
    for (id, lo, hi) in &picked {
        let (l0, l1) = a.flat(*lo);
        let (h0, h1) = a.flat(*hi);
        let flat = match (many, sc.bk) {
            (false, Some(b)) => u.extra.ortho.edges.get(b, *id, a),
            _ => None,
        };
        match flat.as_deref().filter(|f| f.hull.len() >= 3) {
            Some(f) => {
                let hull: Vec<Pos2> = f.hull.iter().map(|p| vw.scr(live.map(*p))).collect();
                if let Some(hp) = hover {
                    over_brush |= geom::inside(&f.hull, vw.world(hp)) && matches!(live, Live::Still);
                }
                painter.add(egui::Shape::convex_polygon(hull, ACCENT.gamma_multiply(0.10), egui::Stroke::NONE));
                for sg in &f.segs {
                    painter.line_segment([vw.scr(live.map(sg[0])), vw.scr(live.map(sg[1]))], draw::SEL_EDGE);
                }
                if picked.len() <= 40 && f.dots.len() <= 64 {
                    for d in &f.dots {
                        painter.circle_filled(vw.scr(live.map(*d)), 2.2, ACCENT);
                    }
                }
            }
            None => {
                let pts: Vec<Pos2> = [[l0, l1], [h0, l1], [h0, h1], [l0, h1]].iter().map(|p| vw.scr(live.map(*p))).collect();
                let r = vw.rect_of([l0, l1], [h0, h1]);
                if let Some(hp) = hover {
                    over_brush |= r.contains(hp) && matches!(live, Live::Still);
                }
                painter.add(egui::Shape::convex_polygon(pts, ACCENT.gamma_multiply(0.10), draw::SEL_EDGE));
            }
        }
    }

    // the frame round the selection: handles to resize the blocks and one to turn them
    let drag_now = u.extra.ortho.v[ai].drag.is_some();
    // front and side views tip the blocks over: only what the 3D rings would let tip
    let turnable = frame.filter(|_| a == Axis::Top || u.extra.ortho.tilt).or(thing_frame.filter(|_| a == Axis::Top));
    let mut hot: Option<Hot> = None;
    // where the handles are, to judge a press by where it began: a drag starts only once the pointer has left it
    let mut grip_frame: Option<(Rect, bool)> = None;
    let mut knob_at: Option<Pos2> = None;
    if let Some((lo, hi)) = frame {
        let (nlo, nhi) = match live {
            Live::Fit { nlo, nhi, .. } => (nlo, nhi),
            Live::Shift(_) => (live.map(lo), live.map(hi)),
            _ => (lo, hi),
        };
        let r = vw.rect_of(nlo, nhi);
        if let Live::Turn { .. } = live {
            let pts: Vec<Pos2> = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]].iter().map(|p| vw.scr(live.map(*p))).collect();
            painter.add(egui::Shape::closed_line(pts, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.6))));
        } else {
            painter.rect_stroke(r.expand(1.0), 0.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.55)), egui::StrokeKind::Middle);
            let grips = r.width().max(r.height()) >= 6.0 && matches!(live, Live::Still | Live::Fit { .. });
            if grips {
                let under = if drag_now { None } else { hover.and_then(|hp| geom::grip_under(r, hp, GRIP_REACH)) };
                let pulled = match &u.extra.ortho.v[ai].drag {
                    Some(Drag::Grip { grip, .. }) => Some(*grip),
                    _ => None,
                };
                let sides = r.width() >= GRIP_REACH * 3.0 && r.height() >= GRIP_REACH * 3.0;
                grip_frame = Some((r, sides));
                let under = under.filter(|g| sides || g.corner());
                for g in Grip::ALL {
                    if !g.corner() && !sides {
                        continue;
                    }
                    let c = g.at(r);
                    let hr = Rect::from_center_size(c, vec2(2.0 * GRIP_HALF, 2.0 * GRIP_HALF));
                    let lit = under == Some(g) || pulled == Some(g);
                    painter.rect(hr, 1.0, if lit { Color32::WHITE } else { ACCENT }, egui::Stroke::new(1.0, Color32::from_rgb(20, 20, 22)), egui::StrokeKind::Middle);
                    super::theme::mark(ui.ctx(), format!("ortho:grip:{}:{}", a.code(), g.code()), hr);
                }
                hot = under.map(Hot::Grip);
            }
            let (w, h) = (nhi[0] - nlo[0], nhi[1] - nlo[1]);
            draw::size_labels(&painter, r, w, h, rect);
        }
        if held {
            if let Some(p) = now {
                draw::tag(&painter, p + vec2(14.0, 14.0), egui::Align2::LEFT_TOP, crate::refusal::THIN.to_string(), theme::WARN, rect);
            }
        }
    } else if let Some((lo, hi)) = thing_frame {
        let r = vw.rect_of(live.map(lo), live.map(hi));
        if r.width().max(r.height()) > 4.0 {
            painter.rect_stroke(r.expand(3.0), 0.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.45)), egui::StrokeKind::Middle);
        }
    }
    let mut turn_centre: Option<P2> = None;
    if let Some((lo, hi)) = turnable.filter(|_| matches!(live, Live::Still | Live::Turn { .. })) {
        let r = vw.rect_of(lo, hi);
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
        turn_centre = Some(c);
        let knob = r.center_top() - vec2(0.0, TURN_LIFT);
        let knob = match live {
            Live::Turn { c: cc, deg } => {
                let k = vw.world(knob);
                vw.scr(geom::turn(k, cc, deg))
            }
            _ => knob,
        };
        if matches!(live, Live::Still) {
            knob_at = Some(knob);
        }
        let lit = matches!(live, Live::Turn { .. }) || (!drag_now && hot.is_none() && hover.is_some_and(|hp| hp.distance(knob) <= GRIP_REACH));
        painter.line_segment([vw.scr(c), knob], egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.5)));
        painter.circle(knob, 5.5, if lit { Color32::WHITE } else { ACCENT }, egui::Stroke::new(1.0, Color32::from_rgb(20, 20, 22)));
        super::theme::mark(ui.ctx(), format!("ortho:turn:{}", a.code()), Rect::from_center_size(knob, vec2(11.0, 11.0)));
        if lit && !drag_now {
            hot = Some(Hot::Turn);
        }
        if let (Live::Turn { deg, .. }, Some(p)) = (live, now) {
            draw::tag(&painter, p + vec2(14.0, 14.0), egui::Align2::LEFT_TOP, format!("поворот {}°", crate::names::num(deg as f64, if deg.fract().abs() > 0.01 { 1 } else { 0 })), theme::TEXT, rect);
        }
    }
    if let (Live::Shift(o), Some(p), Some(Drag::Body { copy, .. } | Drag::Move { copy, .. })) = (live, now, &u.extra.ortho.v[ai].drag) {
        let words = format!("{}сдвиг {} · {}", if *copy { "копия · " } else { "" }, crate::names::num(o[0] as f64, 0), crate::names::num(o[1] as f64, 0));
        draw::tag(&painter, p + vec2(14.0, 14.0), egui::Align2::LEFT_TOP, words, theme::TEXT, rect);
    }

    // a new block being drawn
    let drawing = u.tool == Tool::Block && !matches!(u.block_shape, "outline" | "figure" | "text");
    let draw_drag = matches!(u.extra.ortho.v[ai].drag, Some(Drag::Draw { .. }));
    let depth = if draw_drag || resp.drag_started() { new_depth(u, cx, a, &vw, sc.bk) } else { (0.0, 0.0) };
    if let (Some(Drag::Draw { from }), Some(p)) = (&u.extra.ortho.v[ai].drag, now) {
        let to = vw.world(p);
        match geom::drawn_box(a, *from, to, cx.view.move_step(ctrl_now), depth) {
            Some((lo, hi)) => {
                let (l, h) = (a.flat64(lo), a.flat64(hi));
                let r = vw.rect_of(l, h);
                painter.rect(r, 0.0, ACCENT.gamma_multiply(0.18), egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Middle);
                draw::size_labels(&painter, r, h[0] - l[0], h[1] - l[1], rect);
                let (_, _, d) = a.axes();
                let what = if a == Axis::Top { "высота" } else { "толщина" };
                draw::tag(&painter, p + vec2(14.0, -14.0), egui::Align2::LEFT_BOTTOM, format!("{what} {}", geom::size_words(hi[d] - lo[d])), theme::TEXT_DIM, rect);
            }
            None => {
                painter.rect_stroke(Rect::from_two_pos(vw.scr(*from), p), 0.0, egui::Stroke::new(1.0, ACCENT.gamma_multiply(0.6)), egui::StrokeKind::Middle);
            }
        }
    }

    // axis names, the cursor's coordinates, the step
    let (hn, vn) = a.names();
    let mut tip = format!("{hn} → · {vn} ↑");
    if let Some(hp) = hover {
        let w = vw.world(hp);
        tip = format!("{hn} {:.0}  {vn} {:.0}", w[0], w[1]);
    }
    painter.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, tip, egui::FontId::proportional(11.5), theme::TEXT_DIM);
    {
        let font = egui::FontId::proportional(11.0);
        let step_text = if cx.view.snap { format!("шаг {}", crate::editor::step_words(step)) } else { "без шага".to_string() };
        let long = format!("{step_text} · линии через {} ед.", crate::names::num(drawn_step as f64, 0));
        let fits = painter.layout_no_wrap(long.clone(), font.clone(), theme::TEXT_FAINT).size().x + 160.0 <= rect.width();
        painter.text(rect.right_top() + vec2(-6.0, 4.0), egui::Align2::RIGHT_TOP, if fits { long } else { step_text }, font, theme::TEXT_FAINT);
    }
    if a != Axis::Top {
        let font = egui::FontId::proportional(10.5);
        let long = format!("{nb} блоков в виде; земля с рельефом не рисуется");
        let fits = painter.layout_no_wrap(long.clone(), font.clone(), theme::TEXT_FAINT).size().x + 12.0 <= rect.width();
        painter.text(rect.left_bottom() + vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, if fits { long } else { format!("{nb} блоков в виде") }, font, theme::TEXT_FAINT);
    }

    // cursor shapes
    if let Some(Drag::Grip { .. } | Drag::Turn { .. }) = &u.extra.ortho.v[ai].drag {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    } else if let Some(Hot::Grip(g)) = hot {
        ui.ctx().set_cursor_icon(match (g.x, g.y) {
            (0, _) => egui::CursorIcon::ResizeVertical,
            (_, 0) => egui::CursorIcon::ResizeHorizontal,
            (1, 1) | (-1, -1) => egui::CursorIcon::ResizeNeSw,
            _ => egui::CursorIcon::ResizeNwSe,
        });
    } else if hot == Some(Hot::Turn) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Alias);
    } else if space && hover.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    } else if drawing && hover.is_some() && !drag_now {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    // a press: what it takes hold of
    let (shift, alt) = ui.input(|i| (i.modifiers.shift, i.modifiers.alt));
    if resp.drag_started_by(egui::PointerButton::Primary) && !u.extra.ortho.v[ai].cancelled {
        let start = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()).unwrap_or(rect.center());
        let selected_here = |id: u64| cx.sel.ids.contains(&id);
        let d = if space {
            Drag::Pan
        } else {
            let press = start;
            let grip = grip_frame.and_then(|(r, sides)| geom::grip_under(r, press, GRIP_REACH).filter(|g| sides || g.corner()));
            let held = grip.map(Hot::Grip).or_else(|| knob_at.filter(|k| k.distance(press) <= GRIP_REACH).map(|_| Hot::Turn));
            match (held, frame, turn_centre) {
                (Some(Hot::Grip(g)), Some((lo, hi)), _) => Drag::Grip { start, grip: g, lo, hi },
                (Some(Hot::Turn), _, Some(c)) => Drag::Turn { centre: c, from: geom::angle(c, vw.world(start)) },
                _ if drawing => Drag::Draw { from: vw.world(start) },
                _ => match hovered_id {
                    Some(id) if selected_here(id) => Drag::Body { start, copy: shift || alt },
                    Some(_) if shift => Drag::Boxed { start },
                    Some(id) => {
                        let (pts, sols) = crate::tools::split_members(&cx.ed.doc, &cx.groups.expand(&[id]));
                        if sols.is_empty() {
                            // the thing itself, widened to its group by the selection, as a click does
                            cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: false });
                            Drag::Move { start, ids: if pts.is_empty() { vec![id] } else { pts }, copy: alt }
                        } else {
                            // a group with blocks in it goes as blocks do: the blocks carry the things
                            cx.actions.push(Action::Brush(BrushReq { op: "select".into(), ids: Some(vec![id]), ..Default::default() }));
                            Drag::Body { start, copy: alt }
                        }
                    }
                    None if over_brush => Drag::Body { start, copy: shift || alt },
                    None => Drag::Boxed { start },
                },
            }
        };
        u.extra.ortho.v[ai].drag = Some(d);
    }
    let ctrl = ctrl_now;
    if let (Some(Drag::Boxed { start }), Some(p)) = (&u.extra.ortho.v[ai].drag, now) {
        let r = Rect::from_two_pos(*start, p);
        if a == Axis::Top {
            // the top view's frame is counted and applied by the world, as the 3D view's is
            let (w0, w1) = (vw.world(*start), vw.world(p));
            u.frame.top_req = Some((bevy::math::Vec2::new(w0[0], w0[1]), bevy::math::Vec2::new(w1[0], w1[1]), super::frame::Op::of(shift, ctrl)));
            if u.frame.over == Some(super::frame::Over::Top) {
                super::frame::paint(&painter, r, &u.frame);
            } else {
                painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, ACCENT), egui::StrokeKind::Middle);
            }
        } else {
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(226, 176, 92, 26));
            painter.rect_stroke(r, 0.0, egui::Stroke::new(1.0, ACCENT), egui::StrokeKind::Middle);
        }
    }
    if resp.drag_stopped() {
        let end = resp.interact_pointer_pos().or(hover);
        let mut note = None;
        let drag = u.extra.ortho.v[ai].drag.take();
        match (drag, end) {
            (Some(Drag::Move { start, ids, copy }), Some(p)) => {
                let off = snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl);
                if off.0.abs() > 0.01 || off.1.abs() > 0.01 {
                    let d = a.lift(off.0, off.1);
                    cx.actions.push(if copy { Action::Duplicate { ids: Some(ids), offset: Some(d) } } else { Action::Move { ids: Some(ids), delta: Some(d), to: None } });
                }
            }
            (Some(Drag::Body { start, copy }), Some(p)) => {
                let off = snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl);
                if off.0.abs() > 0.01 || off.1.abs() > 0.01 {
                    let d = a.lift(off.0, off.1);
                    // blocks carry the selected things themselves: sending both would move them twice
                    if !picked.is_empty() {
                        let op = if copy { "duplicate" } else { "move" };
                        cx.actions.push(Action::Brush(BrushReq { op: op.into(), delta: Some(d.map(|x| x as f64)), ..Default::default() }));
                    } else if !cx.sel.ids.is_empty() {
                        let ids: Vec<u64> = cx.sel.ids.iter().copied().collect();
                        cx.actions.push(if copy { Action::Duplicate { ids: Some(ids), offset: Some(d) } } else { Action::Move { ids: Some(ids), delta: Some(d), to: None } });
                    }
                }
            }
            (Some(Drag::Grip { start, grip, lo, hi }), Some(p)) => {
                let g = grip.point(lo, hi);
                let to = [g[0] + (p.x - start.x) / s, g[1] - (p.y - start.y) / s];
                let (nlo, nhi, held) = geom::pull(lo, hi, grip, to, cx.view.move_step(ctrl));
                if held {
                    // the preview held the side a unit off the other one: the block would not survive the drop
                    cx.actions.last_ui = Some(crate::refusal::THIN.to_string());
                } else if let Some(b) = cx.brush.filter(|_| (0..2).any(|k| (nlo[k] - lo[k]).abs() > 1e-3 || (nhi[k] - hi[k]).abs() > 1e-3)) {
                    let (l3, h3) = pulled_box(a, grip, b.lo, b.hi, nlo, nhi);
                    cx.actions.push(Action::Brush(BrushReq { op: "stretch_box".into(), lo: Some(l3), hi: Some(h3), ..Default::default() }));
                }
            }
            (Some(Drag::Turn { centre, from }), Some(p)) => {
                let deg = geom::snap_angle(geom::angle(centre, vw.world(p)) - from, turn_step(cx, ctrl));
                if deg.abs() >= 0.05 {
                    if !picked.is_empty() {
                        let d = (cx.brush.map_or(0.0, |b| b.lo[a.axes().2] + b.hi[a.axes().2])) / 2.0;
                        let pivot = a.lift3(centre[0] as f64, centre[1] as f64, d);
                        let req = if a == Axis::Top {
                            BrushReq { op: "rotate".into(), deg: Some(deg as f64), pivot: Some(pivot), ..Default::default() }
                        } else {
                            let (r, t) = geom::turn_about(a.toward_viewer(), deg as f64, pivot);
                            BrushReq { op: "transform".into(), r: Some(r), t: Some(t), pivot: Some(pivot), ..Default::default() }
                        };
                        cx.actions.push(Action::Brush(req));
                    } else if a == Axis::Top && !cx.sel.ids.is_empty() {
                        cx.actions.push(turn_things(cx, centre, deg));
                    }
                }
            }
            (Some(Drag::Draw { from }), Some(p)) => {
                let to = vw.world(p);
                let grid = cx.view.move_step(ctrl);
                match geom::drawn_box(a, from, to, grid, depth) {
                    Some((lo, hi)) => {
                        if let Some(act) = block_action(u, a, from, to, lo, hi) {
                            u.extra.ortho.last_box = Some((lo, hi));
                            cx.actions.push(act);
                        }
                    }
                    None => {
                        cx.actions.last_ui = Some(crate::cmds::fill(&format!("Блок не поставлен: сторона вышла меньше шага ({} ед.) — протяните {{mouse:drag}} дальше", crate::names::num(grid as f64, 0))));
                    }
                }
            }
            (Some(Drag::Boxed { start }), Some(p)) if a == Axis::Top => {
                let (w0, w1) = (vw.world(start), vw.world(p));
                u.frame.top_req = None;
                u.frame.top_done = Some((bevy::math::Vec2::new(w0[0], w0[1]), bevy::math::Vec2::new(w1[0], w1[1]), super::frame::Op::of(shift, ctrl)));
            }
            (Some(Drag::Boxed { start }), Some(p)) => {
                let r = Rect::from_two_pos(start, p);
                let mut ids = Vec::new();
                let mut other: Vec<crate::modes::Thing> = Vec::new();
                for (id, pi) in &cx.ents.pick {
                    if !shown(cx, *id) {
                        continue;
                    }
                    let (lo, hi) = src_box(pi.lo, pi.hi);
                    if !vw.in_slab(lo, hi) {
                        continue;
                    }
                    let c = a.flat([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]);
                    if r.contains(vw.scr([c.0, c.1])) {
                        if crate::modes::ent_ok_in(mode, cx.ents, *id) {
                            ids.push(*id);
                        } else if let Some(t) = cx.ents.thing.get(id).filter(|t| !other.contains(t)) {
                            other.push(*t);
                        }
                    }
                }
                if ids.is_empty() && !other.is_empty() {
                    let m = crate::modes::home_of(&other);
                    note = Some((format!("В рамке только {} — они выбираются в режиме «{}»", crate::modes::words_of(&other), m.def().label), m));
                }
                cx.actions.push(Action::Select { ids: Some(ids), add: shift, remove: false, toggle: false, clear: !shift, min: None, max: None, exact: false });
            }
            _ => {}
        }
        if let Some((text, m)) = note {
            super::modebar::say_ui(u, text, Some(m));
        }
    }
    let zone_click = resp.clicked() && hover.is_some_and(|hp| {
        let w = vw.world(hp);
        zones.as_deref_mut().is_some_and(|z| z.click(w[0], w[1], cx.actions))
    });
    // a brush is picked by a click only: a drag that starts on one still draws a selection box, or the
    // top view, mostly covered by brushes, could no longer box-select things
    let brush_under = brush_hover.map(|b| b.1);
    if resp.clicked() && !zone_click && !(over_brush && hovered_id.is_none()) && hot.is_none() {
        match (hovered_id, brush_under) {
            (Some(id), _) => cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: shift, clear: false, min: None, max: None, exact: false }),
            (None, Some(b)) => cx.actions.push(Action::Brush(BrushReq { op: "select".into(), brush: Some(b), add: shift, ..Default::default() })),
            (None, None) if !shift => {
                cx.actions.push(Action::Select { ids: None, add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: true });
                cx.actions.push(Action::Brush(BrushReq { op: "clear".into(), ..Default::default() }));
                let other = best_other.and_then(|b| cx.ents.thing.get(&b.2).copied()).or(brush_kind);
                if let Some(t) = other {
                    super::modebar::say_ui(u, format!("Здесь {} — они выбираются в режиме «{}»", t.words(), t.home().def().label), Some(t.home()));
                }
            }
            (None, None) => {}
        }
    }
    if resp.double_clicked() {
        if let Some(hp) = hover {
            // on a thing or a block: the view centres on it; elsewhere the 3D camera flies there
            let target = hovered_id.and_then(|id| cx.ents.pick.get(&id)).map(|p| src_box(p.lo, p.hi)).or_else(|| {
                let id = brush_under.or(over_brush.then(|| picked.first().map(|p| p.0)).flatten())?;
                let i = sc.bk?.info.get(&id)?;
                Some((i.geo.lo.map(|x| x as f32), i.geo.hi.map(|x| x as f32)))
            });
            match target {
                Some((lo, hi)) => {
                    let v = &mut u.extra.ortho.v[ai];
                    v.follow = false;
                    v.center = ((a.flat(lo).0 + a.flat(hi).0) * 0.5, (a.flat(lo).1 + a.flat(hi).1) * 0.5);
                    v.at = (a.depth(lo) + a.depth(hi)) * 0.5;
                }
                None => {
                    let w = vw.world(hp);
                    match a {
                        Axis::Top => cx.actions.push(Action::Goto { x: w[0], y: w[1], height: None }),
                        _ => {
                            if let Some(c) = sc.cam {
                                let mut p = c.pos;
                                let (h, v, _) = a.axes();
                                p[h] = w[0];
                                p[v] = w[1];
                                cx.actions.push(Action::Camera { pos: Some(p), ang: None });
                            }
                        }
                    }
                }
            }
        }
    }
    let idle = u.extra.ortho.v[ai].drag.is_none();
    if idle {
        let tip = match hot {
            Some(Hot::Grip(_)) => Some(crate::cmds::fill("{mouse:drag} — изменить размер по сетке; Ctrl — по 1 ед.")),
            Some(Hot::Turn) => Some(crate::cmds::fill(&format!("{{mouse:drag}} — повернуть вокруг середины по {}°; Ctrl — по 1°", crate::names::num(turn_step(cx, false) as f64, 0)))),
            None if drawing && hovered_id.is_none() => Some(crate::cmds::fill("Блок: протяните {mouse:drag}, чтобы нарисовать новый блок по сетке; высота — как у последнего")),
            None if over_brush && hovered_id.is_none() => Some(crate::cmds::fill("Выбранное: {mouse:drag} — сдвинуть, Shift + {mouse:drag} — копия; квадратики по краям — размер, кружок сверху — поворот")),
            None => None,
        };
        if let Some(t) = tip {
            resp.on_hover_text(t);
        } else if let (None, Some(_)) = (hovered_id, brush_hover) {
            resp.on_hover_text(crate::cmds::fill("Блок: {mouse:left} — выбрать, Shift + {mouse:left} — добавить; {mouse:double} — показать посередине"));
        } else if let Some(id) = hovered_id {
            resp.on_hover_text(format!("{}\n{}", super::overlay::title(cx.ed, cx.cat, id), crate::cmds::fill("{mouse:left} — выбрать, {mouse:drag} — сдвинуть, Shift + {mouse:drag} — копия выбранного; {mouse:wheel} — масштаб; {mouse:middle}, {mouse:rdrag} или Пробел + {mouse:drag} — двигать вид")));
        }
    }
    if u.extra.ortho.v[ai].drag.is_some() || u.extra.ortho.edges.behind {
        ui.ctx().request_repaint();
    }
    let v = &mut u.extra.ortho.v[ai];
    v.drawn = drawn;
    v.dots = dots;
    v.blocks = pass.drawn;
    v.edged = pass.edged;
    v.hover = hovered_id;
    v.hover_block = brush_under;
    v.ms = t0.elapsed().as_secs_f32() * 1000.0;
}

/// The map's extent: the picture from above if it is made, else every block's and thing's box.
fn map_box(sc: Scene) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    let mut add = |l: [f32; 3], h: [f32; 3]| {
        for k in 0..3 {
            lo[k] = lo[k].min(l[k]);
            hi[k] = hi[k].max(h[k]);
        }
    };
    if sc.mm.size.0 > 0 {
        let c0 = minimap::to_source(sc.mm, 0.0, 0.0);
        let c1 = minimap::to_source(sc.mm, 1.0, 1.0);
        add([c0[0].min(c1[0]), c0[1].min(c1[1]), 0.0], [c0[0].max(c1[0]), c0[1].max(c1[1]), 0.0]);
    }
    if let Some(b) = sc.bk {
        for i in b.info.values().filter(|i| !i.geo.tools && i.geo.lo != i.geo.hi) {
            add(i.geo.lo.map(|x| x as f32), i.geo.hi.map(|x| x as f32));
        }
    } else {
        for (l, h) in sc.boxes {
            add(*l, *h);
        }
    }
    (lo[0] <= hi[0] && lo[0] > -1e6 && hi[0] < 1e6).then_some((lo, hi))
}

/// Centres the view on a box and zooms so it fills most of it.
fn frame_on(v: &mut View, a: Axis, lo: [f32; 3], hi: [f32; 3], rect: Rect) {
    let (l0, l1) = a.flat(lo);
    let (h0, h1) = a.flat(hi);
    v.follow = false;
    v.center = ((l0 + h0) * 0.5, (l1 + h1) * 0.5);
    v.at = (a.depth(lo) + a.depth(hi)) * 0.5;
    let span = (h0 - l0).max(h1 - l1).max(64.0);
    v.scale = (rect.width().min(rect.height()) * 0.7 / span).clamp(0.002, 8.0);
}

/// The selected blocks' box with only the sides handle `g` moved set from the frame: the others stay as they were,
/// not rounded through `f32`.
fn pulled_box(a: Axis, g: Grip, lo: [f64; 3], hi: [f64; 3], nlo: P2, nhi: P2) -> ([f64; 3], [f64; 3]) {
    let (h, v, _) = a.axes();
    let (mut l3, mut h3) = (lo, hi);
    for (axis, side, k) in [(h, g.x, 0), (v, g.y, 1)] {
        if side < 0 {
            l3[axis] = nlo[k] as f64;
        } else if side > 0 {
            h3[axis] = nhi[k] as f64;
        }
    }
    (l3, h3)
}

/// Selected point things turned from above by `deg` about `centre`: each goes round the middle and turns as much.
fn turn_things(cx: &Cx, centre: P2, deg: f32) -> Action {
    let q = Quat::from_rotation_y(deg.to_radians());
    let items = cx
        .sel
        .ids
        .iter()
        .filter_map(|id| {
            let e = cx.ed.doc.get(*id)?;
            let tf = crate::editor::ent_transform(e);
            let o = crate::scene::to_source(tf.translation);
            let p = geom::turn([o[0], o[1]], centre, deg);
            Some(crate::actions::TfItem { id: *id, origin: Some([p[0], p[1], o[2]]), angles: Some(crate::scene::quat_to_angles(q * tf.rotation)), scale: None })
        })
        .collect();
    Action::Transform { items, notice: None }
}

/// Degrees per step of the turn handle: the view's angle step, or one with Ctrl.
fn turn_step(cx: &Cx, ctrl: bool) -> f32 {
    if ctrl || !cx.view.snap { 1.0 } else { cx.view.angle_snap.max(1.0) }
}

/// Where a block drawn in view `a` lies along the view: the selected blocks' span, else the last one's; from
/// above the bottom goes on the ground under the pointer and the height is the last block's or the default.
fn new_depth(u: &UiState, cx: &Cx, a: Axis, vw: &Vw, bk: Option<&crate::brushes::Brushes>) -> (f64, f64) {
    let (_, _, d) = a.axes();
    let last = cx.brush.filter(|b| b.count > 0).map(|b| (b.lo, b.hi)).or(u.extra.ortho.last_box);
    let height = last.map_or(u.block_height as f64, |(l, h)| (h[d] - l[d]).max(1.0));
    if a == Axis::Top {
        if let Some((l, _)) = cx.brush.filter(|b| b.count > 0).map(|b| (b.lo, b.hi)) {
            return (l[2], l[2] + height);
        }
        let at = u.extra.ortho.point.filter(|_| u.extra.ortho.hovered == Some(a)).map(|p| [p[0] as f64, p[1] as f64]).unwrap_or([vw.center.0 as f64, vw.center.1 as f64]);
        let ground = bk.and_then(|b| b.ground_z(at[0], at[1], vw.at as f64, 64.0, &Default::default()));
        let base = ground.map(|z| (z + 1e-3).floor()).or(last.map(|(l, _)| l[2])).unwrap_or(0.0);
        return (base, base + height);
    }
    match last {
        Some((l, h)) => (l[d], h[d]),
        None => {
            let g = cx.view.block_grid() as f64;
            let mid = (vw.at as f64 / g).round() * g;
            (mid - (height / 2.0 / g).round() * g, mid + (height / 2.0 / g).round().max(1.0) * g)
        }
    }
}

/// The request for a block drawn from `from` to `to`, as the 3D view's «Блок» makes it: its shape and sides, its
/// material or a clip, a pipe or a dome by their recipe, a zone with «Зона».
fn block_action(u: &mut UiState, a: Axis, from: P2, to: P2, lo: [f64; 3], hi: [f64; 3]) -> Option<Action> {
    let mut shape = u.block_shape;
    if shape == "wedge" && a == Axis::Top {
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        shape = match (dx.abs() > dy.abs(), dx > 0.0, dy >= 0.0) {
            (true, true, _) => "wedge+x",
            (true, false, _) => "wedge-x",
            (false, _, true) => "wedge",
            (false, _, false) => "wedge-y",
        };
    }
    if u.mech.zone {
        return Some(Action::Mech(crate::mech::MechReq::Zone { lo, hi, once: false }));
    }
    let material = match (u.mech.clip, u.mech.clip_all) {
        (true, true) => crate::layers::CLIP_ALL.to_string(),
        (true, false) => crate::layers::CLIP_PLAYERS.to_string(),
        _ => u.block_material.clone(),
    };
    let height = (hi[2] - lo[2]) as f32;
    if let Some(r) = u.round.recipe(u.block_shape, lo, hi, height) {
        if let Some(why) = u.round.check(&r) {
            u.round.refused = Some((format!("{}: {why}", r.kind.name()), std::time::Instant::now()));
            return None;
        }
        return Some(Action::Brush(BrushReq { op: "round".into(), lo: Some(lo), hi: Some(hi), shape: Some(r.kind.code().into()), sides: Some(r.sides), rings: Some(r.rings), wall: Some(r.wall), arc: Some(r.arc), dist: Some(r.h), material: Some(material), ..Default::default() }));
    }
    Some(Action::Brush(BrushReq { op: "box".into(), lo: Some(lo), hi: Some(hi), shape: Some(shape.to_string()), sides: Some(u.block_sides), material: Some(material), ..Default::default() }))
}

/// Drawn and pickable in 2D exactly as in 3D: not hidden, its layer on, the only-mine filter; selected things always.
fn shown(cx: &Cx, id: u64) -> bool {
    if cx.view.hidden.contains(&id) {
        return false;
    }
    cx.sel.ids.contains(&id)
        || (!cx.ents.layer.get(&id).is_some_and(|l| cx.view.layers_off.contains(l)) && (!cx.view.only_mine || cx.ents.mine.contains(&id)))
}

/// An offset by whole steps, or by whole units with snapping off or Ctrl down.
fn snap_off(cx: &Cx, h: f32, v: f32, ctrl: bool) -> (f32, f32) {
    let g = cx.view.move_step(ctrl);
    ((h / g).round() * g, (v / g).round() * g)
}

fn to_world(v: &View, rect: Rect, p: egui::Pos2) -> (f32, f32) {
    (v.center.0 + (p.x - rect.center().x) / v.scale, v.center.1 - (p.y - rect.center().y) / v.scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_sets_only_the_sides_it_moves() {
        // an odd box: the sides the handle leaves must come back bit for bit, not through f32
        let (lo, hi) = ([0.1f64, -3.3, 7.7], [16.3, 33.9, 100.05]);
        let (l, h) = pulled_box(Axis::Top, Grip { x: 1, y: 0 }, lo, hi, [0.1, -3.3], [32.0, 33.9]);
        assert_eq!((l, h), ([0.1, -3.3, 7.7], [32.0, 33.9, 100.05]));
        let (l, h) = pulled_box(Axis::Front, Grip { x: -1, y: 1 }, lo, hi, [-16.0, 0.0], [0.0, 128.0]);
        assert_eq!((l, h), ([-16.0, -3.3, 7.7], [16.3, 33.9, 128.0]));
    }
}
