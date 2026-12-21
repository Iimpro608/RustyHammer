//! Painting of a flat view: the grid, the map's blocks by their edges, things by their turned boxes, the
//! camera, and the size labels.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Painter, Pos2, Rect, Stroke, vec2};

use super::edges::Edges;
use super::geom::{self, Axis, P2};
use super::super::theme::{self, ACCENT};
use crate::layers::Layer;

/// Where a view looks and how near.
#[derive(Clone, Copy)]
pub struct Vw {
    pub a: Axis,
    pub rect: Rect,
    pub center: (f32, f32),
    /// Points per unit.
    pub scale: f32,
    /// Front and side views: the slab shown, `depth` each way round `at`.
    pub at: f32,
    pub depth: f32,
}

impl Vw {
    pub fn scr(&self, p: P2) -> Pos2 {
        self.rect.center() + vec2((p[0] - self.center.0) * self.scale, -(p[1] - self.center.1) * self.scale)
    }

    pub fn world(&self, p: Pos2) -> P2 {
        [self.center.0 + (p.x - self.rect.center().x) / self.scale, self.center.1 - (p.y - self.rect.center().y) / self.scale]
    }

    pub fn rect_of(&self, lo: P2, hi: P2) -> Rect {
        Rect::from_two_pos(self.scr(lo), self.scr(hi))
    }

    /// The part of the plane in sight: left, right, bottom, top.
    pub fn bounds(&self) -> [f32; 4] {
        let a = self.world(self.rect.left_top());
        let b = self.world(self.rect.right_bottom());
        [a[0], b[0], b[1], a[1]]
    }

    pub fn sees(&self, lo: P2, hi: P2) -> bool {
        let [l, r, b, t] = self.bounds();
        !(hi[0] < l || lo[0] > r || hi[1] < b || lo[1] > t)
    }

    /// Within the slab front and side views show; the top view shows all.
    pub fn in_slab(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.a == Axis::Top || !(self.a.depth(hi) < self.at - self.depth || self.a.depth(lo) > self.at + self.depth)
    }
}

pub const EDGE: Color32 = Color32::from_rgb(112, 116, 126);
const FILL: Color32 = Color32::from_rgba_premultiplied(9, 9, 10, 14);

pub fn grid(p: &Painter, vw: &Vw, step: f32) -> f32 {
    let (drawn, major) = geom::grid_lines(step, vw.scale, 8.0);
    let [wl, wr, wb, wt] = vw.bounds();
    let line = |m: bool| if m { Stroke::new(1.0, Color32::from_rgb(46, 49, 55)) } else { Stroke::new(1.0, Color32::from_rgb(29, 31, 34)) };
    let r = vw.rect;
    let mut x = (wl / drawn).floor() * drawn;
    while x <= wr {
        let px = vw.scr([x, 0.0]).x;
        p.line_segment([egui::pos2(px, r.top()), egui::pos2(px, r.bottom())], line((x / major).fract().abs() < 1e-4));
        x += drawn;
    }
    let mut y = (wb / drawn).floor() * drawn;
    while y <= wt {
        let py = vw.scr([0.0, y]).y;
        p.line_segment([egui::pos2(r.left(), py), egui::pos2(r.right(), py)], line((y / major).fract().abs() < 1e-4));
        y += drawn;
    }
    // the map's middle lines, so a beginner finds 0
    let o = vw.scr([0.0, 0.0]);
    let axis = Stroke::new(1.0, Color32::from_rgb(58, 62, 70));
    if r.x_range().contains(o.x) {
        p.line_segment([egui::pos2(o.x, r.top()), egui::pos2(o.x, r.bottom())], axis);
    }
    if r.y_range().contains(o.y) {
        p.line_segment([egui::pos2(r.left(), o.y), egui::pos2(r.right(), o.y)], axis);
    }
    drawn
}

/// What the brush pass found.
#[derive(Default)]
pub struct Pass {
    /// The smallest block under the pointer: its outline's area and id.
    pub hover: Option<(f32, u64)>,
    pub drawn: usize,
    /// Drawn by their edges, not as boxes.
    pub edged: usize,
}

/// Over this many blocks in sight they are drawn as boxes: their edges would cost more than they tell.
const MANY: usize = 9000;
/// Under this size on screen, points, a block is a box.
const SMALL: f32 = 9.0;

pub fn brushes(p: &Painter, vw: &Vw, boxes: &[([f32; 3], [f32; 3])], ids: &[u64], bk: Option<&crate::brushes::Brushes>, edges: &mut Edges, hover: Option<Pos2>) -> Pass {
    let a = vw.a;
    let mut seen: Vec<usize> = Vec::new();
    for (n, (lo, hi)) in boxes.iter().enumerate() {
        let (l0, l1) = a.flat(*lo);
        let (h0, h1) = a.flat(*hi);
        if !vw.sees([l0, l1], [h0, h1]) || !vw.in_slab(*lo, *hi) {
            continue;
        }
        if let (Some(b), Some(id)) = (bk, ids.get(n)) {
            if !b.layer_on(*id) {
                continue;
            }
        }
        seen.push(n);
    }
    let simple = seen.len() > MANY;
    let hw = hover.map(|h| vw.world(h));
    let mut out = Pass::default();
    let stroke = Stroke::new(1.0, EDGE);
    for n in seen {
        let (lo, hi) = boxes[n];
        let (l0, l1) = a.flat(lo);
        let (h0, h1) = a.flat(hi);
        let r = vw.rect_of([l0, l1], [h0, h1]);
        if r.width() < 1.5 && r.height() < 1.5 {
            continue;
        }
        out.drawn += 1;
        let id = ids.get(n).copied();
        let flat = match (simple || (r.width() < SMALL && r.height() < SMALL), bk, id) {
            (false, Some(b), Some(id)) => edges.get(b, id, a),
            _ => None,
        };
        match &flat {
            Some(f) if f.hull.len() >= 3 => {
                let hull: Vec<Pos2> = f.hull.iter().map(|q| vw.scr(*q)).collect();
                p.add(egui::Shape::convex_polygon(hull, FILL, Stroke::NONE));
                for s in &f.segs {
                    p.line_segment([vw.scr(s[0]), vw.scr(s[1])], stroke);
                }
                out.edged += 1;
            }
            _ => {
                p.rect(r, 0.0, FILL, stroke, egui::StrokeKind::Middle);
            }
        }
        if let (Some(hp), Some(w), Some(id)) = (hover, hw, id) {
            let under = match &flat {
                Some(f) if f.hull.len() >= 3 => geom::inside(&f.hull, w),
                _ => r.contains(hp),
            };
            let area = r.width() * r.height();
            if under && out.hover.is_none_or(|b| area < b.0) {
                out.hover = Some((area, id));
            }
        }
    }
    out
}

pub fn layer_color(l: Option<&Layer>) -> Color32 {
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
pub fn src_box(lo: Vec3, hi: Vec3) -> ([f32; 3], [f32; 3]) {
    ([lo.x, -hi.z, lo.y], [hi.x, -lo.z, hi.y])
}

fn src(v: Vec3) -> [f32; 3] {
    [v.x, -v.z, v.y]
}

/// A model's own box turned as it stands, as the view sees it, and the way it faces (its +x).
pub fn turned_box(a: Axis, pi: &crate::editor::PickInfo) -> (Vec<P2>, P2, P2) {
    let (l, h) = (pi.local_min, pi.local_max);
    let m = pi.world_from_local;
    let mut pts = Vec::with_capacity(8);
    for k in 0..8 {
        let c = Vec3::new(if k & 1 == 0 { l.x } else { h.x }, if k & 2 == 0 { l.y } else { h.y }, if k & 4 == 0 { l.z } else { h.z });
        let (x, y) = a.flat(src(m.transform_point3(c)));
        pts.push([x, y]);
    }
    let mid = m.transform_point3((l + h) * 0.5);
    let tip = m.transform_point3(Vec3::new(h.x, (l.y + h.y) * 0.5, (l.z + h.z) * 0.5));
    let (c0, c1) = a.flat(src(mid));
    let (t0, t1) = a.flat(src(tip));
    (geom::convex_hull(&pts), [c0, c1], [t0, t1])
}

/// A label with a dark backing, kept inside `clip`.
pub fn tag(p: &Painter, at: Pos2, align: egui::Align2, text: String, color: Color32, clip: Rect) {
    let g = p.layout_no_wrap(text, egui::FontId::proportional(11.5), color);
    let r = align.anchor_size(at, g.size());
    let r = r.translate(vec2((clip.right() - 3.0 - r.right()).min(0.0).max(clip.left() + 3.0 - r.left()), (clip.bottom() - 3.0 - r.bottom()).min(0.0).max(clip.top() + 3.0 - r.top())));
    p.rect_filled(r.expand2(vec2(4.0, 2.0)), 3.0, Color32::from_black_alpha(190));
    p.galley(r.min, g, color);
}

/// Width under the frame and height beside it, as the view sees them.
pub fn size_labels(p: &Painter, r: Rect, w: f32, h: f32, clip: Rect) {
    tag(p, r.center_bottom() + vec2(0.0, 12.0), egui::Align2::CENTER_TOP, geom::size_words(w as f64), theme::TEXT, clip);
    tag(p, r.right_center() + vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, geom::size_words(h as f64), theme::TEXT, clip);
}

/// The camera as a dot looking its way; from above with the spread of what it sees.
pub fn camera(p: &Painter, vw: &Vw, pos: [f32; 3], dir: Vec3, hfov: Option<f32>) {
    let c = Color32::from_rgb(255, 90, 60);
    let (x, y) = vw.a.flat(pos);
    let q = vw.scr([x, y]);
    let fd = vw.a.flat(src(dir));
    let d = vec2(fd.0, -fd.1);
    if d.length() > 0.05 {
        let d = d.normalized();
        if let Some(f) = hfov {
            let n = vec2(-d.y, d.x);
            let (s, co) = (f * 0.5).sin_cos();
            let l = 70.0;
            let a = q + (d * co + n * s) * l;
            let b = q + (d * co - n * s) * l;
            p.add(egui::Shape::convex_polygon(vec![q, a, b], Color32::from_rgba_unmultiplied(255, 90, 60, 22), Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 90, 60, 110))));
        }
        p.line_segment([q, q + d * 18.0], Stroke::new(2.0, c));
    }
    p.circle_filled(q, 4.0, c);
}

pub const SEL_EDGE: Stroke = Stroke { width: 1.6, color: ACCENT };
