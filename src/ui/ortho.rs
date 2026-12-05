//! Flat views like Hammer's: from above, from the front, from the side. Each is an optional window with
//! a grid, pan and zoom, picking, box selection and dragging things along the view's plane. Things are
//! drawn as their boxes, or as dots once they are smaller than a few pixels.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Rect, Sense, TextureId, vec2};

use super::extra::Cx;
use super::theme::{self, ACCENT};
use super::UiState;
use crate::actions::Action;
use crate::layers::Layer;
use crate::minimap::{self, Minimap};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Axis {
    Top,
    Front,
    Side,
}

impl Axis {
    pub const ALL: [Axis; 3] = [Axis::Top, Axis::Front, Axis::Side];

    pub fn title(self) -> &'static str {
        match self {
            Axis::Top => "2D: сверху",
            Axis::Front => "2D: спереди",
            Axis::Side => "2D: сбоку",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Axis::Top => "top",
            Axis::Front => "front",
            Axis::Side => "side",
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Source point to the view's (across, up).
    fn flat(self, s: [f32; 3]) -> (f32, f32) {
        match self {
            Axis::Top => (s[0], s[1]),
            Axis::Front => (s[0], s[2]),
            Axis::Side => (s[1], s[2]),
        }
    }

    /// The coordinate the view looks along.
    fn depth(self, s: [f32; 3]) -> f32 {
        match self {
            Axis::Top => s[2],
            Axis::Front => s[1],
            Axis::Side => s[0],
        }
    }

    fn lift(self, h: f32, v: f32) -> [f32; 3] {
        match self {
            Axis::Top => [h, v, 0.0],
            Axis::Front => [h, 0.0, v],
            Axis::Side => [0.0, h, v],
        }
    }

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Axis::Top => ("x", "y"),
            Axis::Front => ("x", "z"),
            Axis::Side => ("y", "z"),
        }
    }
}

enum Drag {
    Pan,
    Move { start: egui::Pos2, ids: Vec<u64> },
    Boxed { start: egui::Pos2 },
    /// The selected brushes as a whole.
    Brushes { start: egui::Pos2 },
    /// One side of the selected brush: `k` 0 across, 1 up; `out` +1 or -1 along it; `at` where it is now.
    Side { start: egui::Pos2, id: u64, k: usize, out: f32, at: f32 },
}

/// Half the size of a side handle of the selected brush, UI points.
const SIDE_HALF: f32 = 5.0;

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
    arrange: bool,
    /// Things drawn last frame, for the `ui` report.
    pub drawn: usize,
    pub dots: usize,
    /// What the pointer was over last frame: a thing, or a block; for the `ui` report.
    pub hover: Option<u64>,
    pub hover_block: Option<u64>,
}

impl Default for View {
    fn default() -> Self {
        Self { on: false, center: (0.0, 0.0), scale: 0.06, follow: true, depth: 1500.0, at: 0.0, drag: None, arrange: false, drawn: 0, dots: 0, hover: None, hover_block: None }
    }
}

#[derive(Default)]
pub struct Views {
    pub v: [View; 3],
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
        self.v.iter().any(|v| matches!(v.drag, Some(Drag::Move { .. } | Drag::Brushes { .. } | Drag::Side { .. })))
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
}

fn layer_color(l: Option<&Layer>) -> Color32 {
    match l {
        Some(Layer::Trees) => Color32::from_rgb(96, 170, 96),
        Some(Layer::Plants) => Color32::from_rgb(140, 200, 110),
        Some(Layer::Rocks) => Color32::from_rgb(150, 150, 150),
        Some(Layer::Buildings) => Color32::from_rgb(200, 170, 120),
        Some(Layer::Furniture) => Color32::from_rgb(180, 130, 90),
        Some(Layer::Lights) => Color32::from_rgb(250, 220, 110),
        _ => Color32::from_rgb(120, 160, 230),
    }
}

/// Source box of an entity from its Bevy box.
fn src_box(lo: Vec3, hi: Vec3) -> ([f32; 3], [f32; 3]) {
    ([lo.x, -hi.z, lo.y], [hi.x, -lo.z, hi.y])
}

pub struct CamInfo {
    pub pos: [f32; 3],
    /// Bevy forward.
    pub dir: Vec3,
}

#[allow(clippy::too_many_arguments)]
pub fn windows(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, cam: Option<CamInfo>, mm: &Minimap, mm_tex: Option<TextureId>, brushes: (&[([f32; 3], [f32; 3])], &[u64]), bk: Option<&crate::brushes::Brushes>, view_rect: Rect, mut zones: Option<&mut crate::zones::Top>) {
    let open_n = u.extra.ortho.v.iter().filter(|v| v.on).count();
    let mut slot = 0;
    for a in Axis::ALL {
        if !u.extra.ortho.v[a.index()].on {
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
        win.show(ctx, |ui| view_ui(ui, u, cx, a, cam.as_ref(), mm, mm_tex, brushes, bk, z));
        if !open {
            u.extra.ortho.v[a.index()].on = false;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn view_ui(ui: &mut egui::Ui, u: &mut UiState, cx: &mut Cx, a: Axis, cam: Option<&CamInfo>, mm: &Minimap, mm_tex: Option<TextureId>, brushes: (&[([f32; 3], [f32; 3])], &[u64]), bk: Option<&crate::brushes::Brushes>, mut zones: Option<&mut crate::zones::Top>) {
    let ai = a.index();
    let mut fit_sel = false;
    let picked: Vec<(u64, [f32; 3], [f32; 3])> = cx
        .brush
        .map(|b| b.ids.iter().zip(&b.boxes).map(|(id, (l, h))| (*id, l.map(|x| x as f32), h.map(|x| x as f32))).collect())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let v = &mut u.extra.ortho.v[ai];
        ui.checkbox(&mut v.follow, "за камерой").on_hover_text("Середина вида идёт за 3D-камерой");
        let b = ui.small_button("К выбранному");
        super::theme::mark(ui.ctx(), format!("ortho:fit:{}", a.code()), b.rect);
        if b.clicked() {
            fit_sel = true;
        }
        if a != Axis::Top {
            ui.add(egui::DragValue::new(&mut v.depth).range(64.0..=40000.0).speed(20.0).prefix("± ").suffix(" ед.")).on_hover_text("Какую толщу показывать: столько в обе стороны от камеры или выбранного");
        }
    });
    let size = (ui.available_size() - vec2(2.0, 2.0)).max(vec2(160.0, 120.0));
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
    super::theme::mark(ui.ctx(), format!("ortho:{}", a.code()), rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(17, 18, 20));

    // where the view looks
    if u.extra.ortho.v[ai].follow {
        if let Some(c) = cam {
            u.extra.ortho.v[ai].center = a.flat(c.pos);
            u.extra.ortho.v[ai].at = a.depth(c.pos);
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
            let (l0, l1) = a.flat(lo);
            let (h0, h1) = a.flat(hi);
            let v = &mut u.extra.ortho.v[ai];
            v.follow = false;
            v.center = ((l0 + h0) * 0.5, (l1 + h1) * 0.5);
            v.at = (a.depth(lo) + a.depth(hi)) * 0.5;
            let span = (h0 - l0).max(h1 - l1).max(64.0);
            v.scale = (rect.width().min(rect.height()) * 0.7 / span).clamp(0.002, 8.0);
        }
    }
    // zoom about the cursor, pan with the middle or right button
    let hover = resp.hover_pos();
    crate::ui::theme::mark(ui.ctx(), format!("ortho:{}", a.code()), rect);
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
    if resp.dragged_by(egui::PointerButton::Middle) || resp.dragged_by(egui::PointerButton::Secondary) {
        let d = resp.drag_delta();
        let v = &mut u.extra.ortho.v[ai];
        v.center.0 -= d.x / v.scale;
        v.center.1 += d.y / v.scale;
        v.follow = false;
        v.drag = Some(Drag::Pan);
    }
    let v = &u.extra.ortho.v[ai];
    let (wl, wt) = to_world(v, rect, rect.left_top());
    let (wr, wb) = to_world(v, rect, rect.right_bottom());
    let s = v.scale;

    // grid
    let mut step = cx.view.grid.max(1.0);
    while step * s < 8.0 {
        step *= 4.0;
    }
    let major = step * 8.0;
    let line = |major_line: bool| if major_line { egui::Stroke::new(1.0, Color32::from_rgb(44, 47, 52)) } else { egui::Stroke::new(1.0, Color32::from_rgb(28, 30, 33)) };
    let mut x = (wl / step).floor() * step;
    while x <= wr {
        let px = to_screen(v, rect, (x, 0.0)).x;
        painter.line_segment([egui::pos2(px, rect.top()), egui::pos2(px, rect.bottom())], line((x / major).fract().abs() < 1e-4));
        x += step;
    }
    let mut y = (wb / step).floor() * step;
    while y <= wt {
        let py = to_screen(v, rect, (0.0, y)).y;
        painter.line_segment([egui::pos2(rect.left(), py), egui::pos2(rect.right(), py)], line((y / major).fract().abs() < 1e-4));
        y += step;
    }

    // the picture from above under the top view
    if a == Axis::Top {
        if let (Some(t), true) = (mm_tex, mm.size.0 > 0) {
            let c0 = minimap::to_source(mm, 0.0, 0.0);
            let c1 = minimap::to_source(mm, 1.0, 1.0);
            let r = Rect::from_two_pos(to_screen(v, rect, (c0[0], c0[1])), to_screen(v, rect, (c1[0], c1[1])));
            painter.image(t, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::from_white_alpha(110));
        }
    }

    // «Границы мира» open: the engine's limit and the playable box
    if let Some((lo, hi)) = crate::bounds::overlay() {
        let lim = crate::bounds::LIMIT as f32;
        let (l, h) = (a.flat([-lim, -lim, -lim]), a.flat([lim, lim, lim]));
        painter.rect_stroke(Rect::from_two_pos(to_screen(v, rect, l), to_screen(v, rect, h)), 0.0, egui::Stroke::new(1.5, Color32::from_rgb(220, 86, 72)), egui::StrokeKind::Middle);
        let (l, h) = (a.flat(lo.map(|x| x as f32)), a.flat(hi.map(|x| x as f32)));
        painter.rect_stroke(Rect::from_two_pos(to_screen(v, rect, l), to_screen(v, rect, h)), 0.0, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Middle);
    }

    // brushes: grey boxes, filled faintly so walls read as walls
    let mut nb = 0;
    // the smallest brush under the pointer, when the boxes carry their brushes
    let mut brush_hover: Option<(f32, u64)> = None;
    for (n, (lo, hi)) in brushes.0.iter().enumerate() {
        let (l0, l1) = a.flat(*lo);
        let (h0, h1) = a.flat(*hi);
        if h0 < wl || l0 > wr || h1 < wb || l1 > wt {
            continue;
        }
        if a != Axis::Top && (a.depth(*hi) < v.at - v.depth || a.depth(*lo) > v.at + v.depth) {
            continue;
        }
        let r = Rect::from_two_pos(to_screen(v, rect, (l0, l1)), to_screen(v, rect, (h0, h1)));
        if r.width() < 1.5 && r.height() < 1.5 {
            continue;
        }
        painter.rect(r, 0.0, Color32::from_rgba_unmultiplied(150, 150, 160, 14), egui::Stroke::new(1.0, Color32::from_rgb(92, 94, 102)), egui::StrokeKind::Middle);
        nb += 1;
        if let (Some(hp), Some(id)) = (hover, brushes.1.get(n)) {
            let area = r.width() * r.height();
            if r.contains(hp) && brush_hover.is_none_or(|b| area < b.0) {
                brush_hover = Some((area, *id));
            }
        }
    }

    // things
    let mut drawn = 0;
    let mut dots = 0;
    let drag_off = match (&v.drag, resp.interact_pointer_pos()) {
        (Some(Drag::Move { start, .. }), Some(p)) => Some(snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ui.input(|i| i.modifiers.ctrl || i.modifiers.command))),
        _ => None,
    };
    let moving: std::collections::HashSet<u64> = match &v.drag {
        Some(Drag::Move { ids, .. }) => ids.iter().copied().collect(),
        _ => Default::default(),
    };
    let mut best: Option<(f32, f32, u64)> = None;
    let mut best_other: Option<(f32, f32, u64)> = None;
    let mode = cx.view.mode;
    for (id, pi) in &cx.ents.pick {
        if !shown(cx, *id) {
            continue;
        }
        let layer = cx.ents.layer.get(id);
        let (lo, hi) = src_box(pi.lo, pi.hi);
        let (l0, l1) = a.flat(lo);
        let (h0, h1) = a.flat(hi);
        if h0 < wl || l0 > wr || h1 < wb || l1 > wt {
            continue;
        }
        if a != Axis::Top && (a.depth(hi) < v.at - v.depth || a.depth(lo) > v.at + v.depth) {
            continue;
        }
        let mut r = Rect::from_two_pos(to_screen(v, rect, (l0, l1)), to_screen(v, rect, (h0, h1)));
        let sel = cx.sel.ids.contains(id);
        let col = if sel { ACCENT } else { layer_color(layer) };
        if let (Some(off), true) = (drag_off, moving.contains(id)) {
            r = r.translate(vec2(off.0 * s, -off.1 * s));
        }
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
        } else {
            painter.rect_stroke(r, 0.0, egui::Stroke::new(if sel { 1.6 } else { 1.0 }, col.gamma_multiply(if sel { 1.0 } else { 0.8 })), egui::StrokeKind::Middle);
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
    for id in cx.finder.ids.iter().take(4000) {
        if let Some(pi) = cx.ents.pick.get(id) {
            let (lo, hi) = src_box(pi.lo, pi.hi);
            let c = a.flat([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]);
            let q = to_screen(v, rect, c);
            if rect.contains(q) {
                painter.circle_stroke(q, 4.0, egui::Stroke::new(1.5, Color32::from_rgb(255, 150, 60)));
            }
        }
    }
    // the soundscapes of the «Мир» tab
    if let Some(z) = zones.as_deref() {
        z.paint(&painter, s, |x, y| to_screen(v, rect, (x, y)));
    }
    // the camera
    if let Some(c) = cam {
        let q = to_screen(v, rect, a.flat(c.pos));
        let d = c.dir;
        let fd = a.flat([d.x, -d.z, d.y]);
        let dir = vec2(fd.0, -fd.1);
        painter.circle_filled(q, 4.0, Color32::from_rgb(255, 90, 60));
        if dir.length() > 0.05 {
            painter.line_segment([q, q + dir.normalized() * 18.0], egui::Stroke::new(2.0, Color32::from_rgb(255, 90, 60)));
        }
    }
    // axis names and the cursor's coordinates
    let (hn, vn) = a.names();
    let mut tip = format!("{hn} → · {vn} ↑");
    if let Some(hp) = hover {
        let w = to_world(v, rect, hp);
        tip = format!("{hn} {:.0}  {vn} {:.0}", w.0, w.1);
    }
    painter.text(rect.left_top() + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, tip, egui::FontId::proportional(11.5), theme::TEXT_DIM);
    painter.text(rect.right_top() + vec2(-6.0, 4.0), egui::Align2::RIGHT_TOP, format!("сетка {step:.0} · 1 px = {:.0} ед.", 1.0 / s), egui::FontId::proportional(11.0), theme::TEXT_FAINT);
    if a != Axis::Top {
        let font = egui::FontId::proportional(10.5);
        let long = format!("блоки — рамками, {nb} в виде; земля-дисплейсмент не рисуется");
        // at 100 % the long one stays, cut by the view as it was
        let fits = painter.ctx().zoom_factor() <= 1.0 || painter.layout_no_wrap(long.clone(), font.clone(), theme::TEXT_FAINT).size().x + 12.0 <= rect.width();
        painter.text(rect.left_bottom() + vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, if fits { long } else { format!("блоки — рамками, {nb} в виде") }, font, theme::TEXT_FAINT);
    }
    let hovered_id = best.map(|b| b.2);
    // a block of another mode is not there for the pointer, as in the 3D view
    let brush_kind = brush_hover.map(|b| crate::modes::thing_of_brush_in(bk, cx.ed, b.1)).filter(|t| mode != crate::modes::Mode::All && !mode.picks(*t));
    let brush_hover = brush_hover.filter(|_| brush_kind.is_none());

    // the selected brushes: drag inside to move them, a side handle of a single one to move that side
    let mut grab: Option<Drag> = None;
    let mut over_brush = false;
    let ctrl_now = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
    let mut held_side: Option<egui::Pos2> = None;
    {
        let v = &u.extra.ortho.v[ai];
        let live = match (&v.drag, resp.interact_pointer_pos()) {
            (Some(Drag::Brushes { start }), Some(p)) => Some(Live::Move(snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl_now))),
            (Some(Drag::Side { start, id, k, out, .. }), Some(p)) => {
                let d = if *k == 0 { (p.x - start.x) / s } else { -(p.y - start.y) / s };
                Some(Live::Side(*id, *k, *out, snap_to(cx, d, ctrl_now)))
            }
            _ => None,
        };
        for (id, lo, hi) in &picked {
            let (mut l0, mut l1) = a.flat(*lo);
            let (mut h0, mut h1) = a.flat(*hi);
            match live {
                Some(Live::Move(off)) => {
                    l0 += off.0;
                    h0 += off.0;
                    l1 += off.1;
                    h1 += off.1;
                }
                Some(Live::Side(sid, k, out, d)) if sid == *id => {
                    let (l, h) = if k == 0 { (&mut l0, &mut h0) } else { (&mut l1, &mut h1) };
                    let (nl, nh, held) = side_to(*l, *h, out, d);
                    (*l, *h) = (nl, nh);
                    if held {
                        held_side = resp.interact_pointer_pos();
                    }
                }
                _ => {}
            }
            let r = Rect::from_two_pos(to_screen(v, rect, (l0, l1)), to_screen(v, rect, (h0, h1)));
            painter.rect(r, 0.0, ACCENT.gamma_multiply(0.12), egui::Stroke::new(1.8, ACCENT), egui::StrokeKind::Middle);
            if let Some(hp) = hover {
                over_brush |= r.contains(hp);
            }
            if picked.len() != 1 || r.width() < 4.0 * SIDE_HALF || r.height() < 4.0 * SIDE_HALF {
                continue;
            }
            let sides = [(0usize, -1.0f32, r.left_center(), l0, "l"), (0, 1.0, r.right_center(), h0, "r"), (1, -1.0, r.center_bottom(), l1, "b"), (1, 1.0, r.center_top(), h1, "t")];
            for (k, out, c, at, code) in sides {
                let hr = Rect::from_center_size(c, vec2(2.0 * SIDE_HALF, 2.0 * SIDE_HALF));
                let hot = hover.is_some_and(|hp| hr.expand(3.0).contains(hp));
                painter.rect(hr, 1.0, if hot { Color32::WHITE } else { ACCENT }, egui::Stroke::new(1.0, Color32::from_rgb(20, 20, 22)), egui::StrokeKind::Middle);
                super::theme::mark(ui.ctx(), format!("ortho:side:{}:{code}", a.code()), hr);
                if hot {
                    grab = Some(Drag::Side { start: egui::Pos2::ZERO, id: *id, k, out, at });
                }
            }
        }
        if let Some(p) = held_side {
            let g = painter.layout(crate::refusal::THIN.to_string(), egui::FontId::proportional(12.0), theme::WARN, (rect.width() - 24.0).clamp(120.0, 300.0));
            let r = Rect::from_min_size(p + vec2(12.0, 12.0), g.size());
            let r = r.translate(vec2((rect.right() - 6.0 - r.right()).min(0.0), (rect.bottom() - 6.0 - r.bottom()).min(0.0)));
            painter.rect_filled(r.expand(4.0), 3.0, Color32::from_black_alpha(210));
            painter.galley(r.min, g, theme::WARN);
        }
        if matches!(v.drag, Some(Drag::Side { .. })) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if let Some(Drag::Side { k, .. }) = &grab {
            ui.ctx().set_cursor_icon(if *k == 0 { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
        }
    }

    let over_grip = grab.is_some();
    // picking and dragging with the left button
    let shift = ui.input(|i| i.modifiers.shift);
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let start = resp.interact_pointer_pos().unwrap_or(rect.center());
        let d = match (grab, hovered_id) {
            (Some(Drag::Side { id, k, out, at, .. }), _) => Drag::Side { start, id, k, out, at },
            (_, None) if over_brush => Drag::Brushes { start },
            (_, Some(id)) => {
                let ids = if cx.sel.ids.contains(&id) { cx.sel.ids.iter().copied().collect() } else { cx.groups.expand(&[id]) };
                if !cx.sel.ids.contains(&id) {
                    // the thing itself, widened to its group by the selection, as a click does
                    cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: false });
                }
                Drag::Move { start, ids }
            }
            (_, None) => Drag::Boxed { start },
        };
        u.extra.ortho.v[ai].drag = Some(d);
    }
    let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
    if let (Some(Drag::Boxed { start }), Some(p)) = (&u.extra.ortho.v[ai].drag, resp.interact_pointer_pos()) {
        let r = Rect::from_two_pos(*start, p);
        if a == Axis::Top {
            // the top view's frame is counted and applied by the world, as the 3D view's is
            let v = &u.extra.ortho.v[ai];
            let (w0, w1) = (to_world(v, rect, *start), to_world(v, rect, p));
            u.frame.top_req = Some((bevy::math::Vec2::new(w0.0, w0.1), bevy::math::Vec2::new(w1.0, w1.1), super::frame::Op::of(shift, ctrl)));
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
        let v = &u.extra.ortho.v[ai];
        match (v.drag.as_ref(), end) {
            (Some(Drag::Move { start, ids }), Some(p)) => {
                let off = snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl);
                if off.0.abs() > 0.01 || off.1.abs() > 0.01 {
                    cx.actions.push(Action::Move { ids: Some(ids.clone()), delta: Some(a.lift(off.0, off.1)), to: None });
                }
            }
            (Some(Drag::Brushes { start }), Some(p)) => {
                let off = snap_off(cx, (p.x - start.x) / s, -(p.y - start.y) / s, ctrl);
                if off.0.abs() > 0.01 || off.1.abs() > 0.01 {
                    let d = a.lift(off.0, off.1);
                    cx.actions.push(Action::Brush(crate::brushes::BrushReq { op: "move".into(), delta: Some(d.map(|x| x as f64)), ..Default::default() }));
                }
            }
            (Some(Drag::Side { start, id, k, out, .. }), Some(p)) => {
                let d = if *k == 0 { (p.x - start.x) / s } else { -(p.y - start.y) / s };
                let d = snap_to(cx, d, ctrl);
                if held_side.is_some() {
                    // the preview held the side a unit off the other one: the block would not survive the drop
                    cx.actions.last_ui = Some(crate::refusal::THIN.to_string());
                } else if d.abs() > 0.01 {
                    let n = if *k == 0 { a.lift(*out, 0.0) } else { a.lift(0.0, *out) };
                    let req = crate::brushes::BrushReq { op: "face_toward".into(), brush: Some(*id), normal: Some(n.map(|x| x as f64)), dist: Some((d * out) as f64), ..Default::default() };
                    cx.actions.push(Action::Brush(req));
                }
            }
            (Some(Drag::Boxed { start }), Some(p)) if a == Axis::Top => {
                let (w0, w1) = (to_world(v, rect, *start), to_world(v, rect, p));
                u.frame.top_req = None;
                u.frame.top_done = Some((bevy::math::Vec2::new(w0.0, w0.1), bevy::math::Vec2::new(w1.0, w1.1), super::frame::Op::of(shift, ctrl)));
            }
            (Some(Drag::Boxed { start }), Some(p)) => {
                let r = Rect::from_two_pos(*start, p);
                let mut ids = Vec::new();
                let mut other: Vec<crate::modes::Thing> = Vec::new();
                for (id, pi) in &cx.ents.pick {
                    if !shown(cx, *id) {
                        continue;
                    }
                    let (lo, hi) = src_box(pi.lo, pi.hi);
                    if a != Axis::Top && (a.depth(hi) < v.at - v.depth || a.depth(lo) > v.at + v.depth) {
                        continue;
                    }
                    let c = a.flat([(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5]);
                    if r.contains(to_screen(v, rect, c)) {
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
        u.extra.ortho.v[ai].drag = None;
        if let Some((text, m)) = note {
            super::modebar::say_ui(u, text, Some(m));
        }
    }
    let zone_click = resp.clicked() && hover.is_some_and(|hp| {
        let w = to_world(&u.extra.ortho.v[ai], rect, hp);
        zones.as_deref_mut().is_some_and(|z| z.click(w.0, w.1, cx.actions))
    });
    // a brush is picked by a click only: a drag that starts on one still draws a selection box, or the
    // top view, mostly covered by brushes, could no longer box-select things
    let brush_under = brush_hover.map(|b| b.1);
    if resp.clicked() && !zone_click && !(over_brush && hovered_id.is_none()) {
        match (hovered_id, brush_under) {
            (Some(id), _) => cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: shift, clear: false, min: None, max: None, exact: false }),
            (None, Some(b)) => cx.actions.push(Action::Brush(crate::brushes::BrushReq { op: "select".into(), brush: Some(b), add: shift, ..Default::default() })),
            (None, None) if !shift => {
                cx.actions.push(Action::Select { ids: None, add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: true });
                cx.actions.push(Action::Brush(crate::brushes::BrushReq { op: "clear".into(), ..Default::default() }));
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
            let w = to_world(&u.extra.ortho.v[ai], rect, hp);
            match a {
                Axis::Top => cx.actions.push(Action::Goto { x: w.0, y: w.1, height: None }),
                _ => {
                    if let Some(c) = cam {
                        let mut p = c.pos;
                        if a == Axis::Front {
                            p[0] = w.0;
                        } else {
                            p[1] = w.0;
                        }
                        p[2] = w.1;
                        cx.actions.push(Action::Camera { pos: Some(p), ang: None });
                    }
                }
            }
        }
    }
    if over_grip && u.extra.ortho.v[ai].drag.is_none() {
        resp.on_hover_text(crate::cmds::fill("{mouse:drag} — сдвинуть эту грань блока по сетке"));
    } else if over_brush && hovered_id.is_none() && u.extra.ortho.v[ai].drag.is_none() {
        resp.on_hover_text(crate::cmds::fill("Выбранный блок: {mouse:drag} — сдвинуть его; квадратики по краям — двигать грани"));
    } else if let (None, Some(_), true) = (hovered_id, brush_hover, u.extra.ortho.v[ai].drag.is_none()) {
        resp.on_hover_text(crate::cmds::fill("Блок: {mouse:left} — выбрать, Shift + {mouse:left} — добавить; выбранный двигают мышью, грани — за квадратики"));
    } else if let Some(id) = hovered_id {
        if u.extra.ortho.v[ai].drag.is_none() {
            resp.on_hover_text(format!("{}\n{}", super::overlay::title(cx.ed, cx.cat, id), crate::cmds::fill("{mouse:left} — выбрать, {mouse:drag} — сдвинуть; {mouse:wheel} — масштаб; {mouse:middle} или {mouse:rdrag} — двигать вид; {mouse:double} — камеру сюда")));
        }
    }
    let v = &mut u.extra.ortho.v[ai];
    v.drawn = drawn;
    v.dots = dots;
    v.hover = hovered_id;
    v.hover_block = brush_under;
}

/// Drawn and pickable in 2D exactly as in 3D: not hidden, its layer on, the only-mine filter; selected things always.
fn shown(cx: &Cx, id: u64) -> bool {
    if cx.view.hidden.contains(&id) {
        return false;
    }
    cx.sel.ids.contains(&id)
        || (!cx.ents.layer.get(&id).is_some_and(|l| cx.view.layers_off.contains(l)) && (!cx.view.only_mine || cx.ents.mine.contains(&id)))
}

#[derive(Clone, Copy)]
enum Live {
    Move((f32, f32)),
    Side(u64, usize, f32, f32),
}

/// A side's travel by whole steps (whole units with snapping off or Ctrl down): a side off whole units keeps its
/// offset.
fn snap_to(cx: &Cx, x: f32, ctrl: bool) -> f32 {
    let g = cx.view.move_step(ctrl);
    (x / g).round() * g
}

/// An offset by whole steps, or by whole units with snapping off or Ctrl down.
fn snap_off(cx: &Cx, h: f32, v: f32, ctrl: bool) -> (f32, f32) {
    let g = cx.view.move_step(ctrl);
    ((h / g).round() * g, (v / g).round() * g)
}

/// A side of a block dragged in a 2D view: where it lands, kept at least a unit from the opposite side, and
/// whether it had to be held there.
fn side_to(lo: f32, hi: f32, out: f32, d: f32) -> (f32, f32, bool) {
    if out > 0.0 {
        let h = hi + d;
        if h < lo + 1.0 { (lo, lo + 1.0, true) } else { (lo, h, false) }
    } else {
        let l = lo + d;
        if l > hi - 1.0 { (hi - 1.0, hi, true) } else { (l, hi, false) }
    }
}

fn to_screen(v: &View, rect: Rect, p: (f32, f32)) -> egui::Pos2 {
    rect.center() + vec2((p.0 - v.center.0) * v.scale, -(p.1 - v.center.1) * v.scale)
}

fn to_world(v: &View, rect: Rect, p: egui::Pos2) -> (f32, f32) {
    (v.center.0 + (p.x - rect.center().x) / v.scale, v.center.1 - (p.y - rect.center().y) / v.scale)
}
