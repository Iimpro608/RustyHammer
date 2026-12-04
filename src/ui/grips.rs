//! Grips on the one selected brush. With «Выбор»/«Двигать» a square sits at the middle of every face turned
//! to the camera; dragging it pushes or pulls that face along its normal. With «Вершины» there is a square
//! on every corner and a dot in the middle of every edge; dragging moves them over the ground plane, with Alt
//! up and down. With several brushes selected a square sits on each side of the box round them; dragging
//! it moves that end of them all (see `brushes::stretch_plan`). Everything goes by the grid and becomes one
//! undo step on release.

use bevy::prelude::*;
use bevy_egui::egui;

use super::{UiState, theme};
use crate::MainCam;
use crate::actions::{Action, Actions};
use crate::brushes::{BrushReq, BrushSel};
use crate::editor::{Editor, ViewState};
use crate::scene::{to_bevy32, to_source};

/// Half the side of a grip square and how near a press must land, in UI points: they grow with the UI scale.
const GRIP_HALF: f32 = 6.0;
const GRIP_REACH: f32 = 12.0;
/// A face seen this nearly head-on is dragged by the pointer's height instead of along its normal, which
/// the pointer can hardly follow from there.
const HEAD_ON: f32 = 0.9;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Face(usize),
    /// A side of the box round several selected brushes: −x, +x, −y, +y, −z, +z.
    Stretch(usize),
    Corner(usize),
    Edge(usize, usize),
}

#[derive(Clone, Debug)]
pub struct Grip {
    pub kind: Kind,
    pub center: Vec3,
    /// Face: its outward normal; unused otherwise.
    pub normal: Vec3,
    /// Face: its outline.
    pub verts: Vec<Vec3>,
    /// Corner and edge: the corners they move, in Source units.
    pub src: Vec<[f64; 3]>,
    pub screen: Option<Vec2>,
}

#[derive(Clone, Debug)]
pub struct GripDrag {
    pub brush: u64,
    pub grip: Grip,
    pub dist: f32,
    pub off: Vec3,
    /// Corner drags: the offset when the drag plane last changed, where the pointer met the new plane, and
    /// whether that plane is the vertical one (Alt).
    base: Vec3,
    anchor: Option<Vec3>,
    /// Face drags: where the press met the face's line.
    t0: Option<f32>,
    up: bool,
    /// Head-on face drags: the press point and the units one pointer pixel stands for at the face.
    head_on: Option<(Vec2, f32)>,
    /// Why the brush would refuse the change as it stands now; drawn red while dragging.
    pub refused: Option<String>,
    checked: Option<(f32, Vec3)>,
    /// Laid on a neighbour's face: the exact distance of a side, the exact move of corners, Source.
    fine: Option<f64>,
    fine_off: Option<[f64; 3]>,
    /// The pull and the corner move as the pointer has them, before the step.
    free_dist: f32,
    free_off: Vec3,
}

#[derive(Default)]
pub struct Grips {
    pub brush: Option<u64>,
    /// The selection the grips were made for.
    sel: Vec<u64>,
    rev: u64,
    corners_mode: bool,
    /// «Скат»: only the top corners and edges, and a drag takes them up and down (Alt along the ground).
    pub slope: bool,
    built_slope: bool,
    pub list: Vec<Grip>,
    /// Corners and edges of the brush, for the outline drawn while dragging a corner.
    corners: Vec<Vec3>,
    edges: Vec<(usize, usize)>,
    pub drag: Option<GripDrag>,
    /// The UI scale, as the screen positions are in pixels.
    zoom: f32,
}

impl Grips {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// A grip under the pointer: the move handles give way to it.
    pub fn near(&self, p: Vec2) -> bool {
        let reach = GRIP_REACH * self.zoom.max(0.5);
        self.brush.is_some() && self.list.iter().any(|g| g.screen.is_some_and(|s| s.distance(p) <= reach))
    }
}

fn bevy(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))
}

/// Grips of the one selected editable brush, rebuilt when the selection, the document or the mode changes.
fn refresh(world: &mut World, corners_mode: bool) {
    let sel: Vec<u64> = world.resource::<BrushSel>().ids.iter().copied().collect();
    let one = (sel.len() == 1).then(|| sel[0]);
    let rev = world.resource::<Editor>().revision;
    {
        let mut u = world.resource_mut::<UiState>();
        if !corners_mode || (u.grips.brush.is_some() && u.grips.brush != one) {
            u.grips.slope = false;
        }
        let g = &u.grips;
        if g.sel == sel && g.rev == rev && g.corners_mode == corners_mode && g.built_slope == g.slope {
            return;
        }
    }
    // several brushes: a square on each side of the box round them pulls that end of them all
    let many = (sel.len() >= 2 && sel.len() <= 400 && !corners_mode)
        .then(|| world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.bounds(&sel.iter().copied().collect::<std::collections::BTreeSet<u64>>())))
        .flatten();
    if let Some((lo, hi)) = many {
        let list: Vec<Grip> = (0..6)
            .map(|s| {
                let (k, up) = (s / 2, s % 2 == 1);
                let mut c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
                c[k] = if up { hi[k] } else { lo[k] };
                let mut n = [0.0; 3];
                n[k] = if up { 1.0 } else { -1.0 };
                // the side's outline, for the preview while dragging
                let (a, b) = ((k + 1) % 3, (k + 2) % 3);
                let verts = [(lo[a], lo[b]), (hi[a], lo[b]), (hi[a], hi[b]), (lo[a], hi[b])]
                    .iter()
                    .map(|(u, v)| {
                        let mut p = c;
                        p[a] = *u;
                        p[b] = *v;
                        bevy(p)
                    })
                    .collect();
                Grip { kind: Kind::Stretch(s), center: bevy(c), normal: (bevy(n) - bevy([0.0; 3])).normalize_or_zero(), verts, src: vec![], screen: None }
            })
            .collect();
        let mut u = world.resource_mut::<UiState>();
        u.grips.brush = sel.first().copied();
        u.grips.sel = sel;
        u.grips.rev = rev;
        u.grips.corners_mode = corners_mode;
        u.grips.built_slope = false;
        u.grips.list = list;
        u.grips.corners.clear();
        u.grips.edges.clear();
        return;
    }
    let slope = world.resource::<UiState>().grips.slope;
    let mut corners: Vec<Vec3> = Vec::new();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let list: Vec<Grip> = one
        .and_then(|id| {
            let ed = world.resource::<Editor>();
            let text = ed.doc.solid(id)?;
            if crate::brushedit::has_disp(text) {
                return None;
            }
            if corners_mode {
                let cs = crate::reshape::corners(text);
                edges = crate::reshape::edges(text);
                corners = cs.iter().map(|c| bevy(*c)).collect();
                // a top corner has another straight under it
                let top: Vec<bool> = cs.iter().map(|c| cs.iter().any(|o| (o[0] - c[0]).abs() < 0.5 && (o[1] - c[1]).abs() < 0.5 && o[2] < c[2] - 0.5)).collect();
                let keep = |i: usize| !slope || top[i];
                let mut out: Vec<Grip> = cs.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(i, c)| Grip { kind: Kind::Corner(i), center: bevy(*c), normal: Vec3::ZERO, verts: vec![], src: vec![*c], screen: None }).collect();
                for (a, b) in edges.iter().filter(|(a, b)| keep(*a) && keep(*b)) {
                    out.push(Grip { kind: Kind::Edge(*a, *b), center: (bevy(cs[*a]) + bevy(cs[*b])) * 0.5, normal: Vec3::ZERO, verts: vec![], src: vec![cs[*a], cs[*b]], screen: None });
                }
                return Some(out);
            }
            let solid = crate::brushedit::parse(text)?;
            let (faces, _) = crate::brush::solid_faces(&solid);
            Some(
                faces
                    .iter()
                    .filter(|f| f.verts.len() >= 3)
                    .map(|f| {
                        let verts: Vec<Vec3> = f.verts.iter().map(|v| bevy(*v)).collect();
                        let center = verts.iter().copied().sum::<Vec3>() / verts.len() as f32;
                        let normal = (bevy([f.normal[0], f.normal[1], f.normal[2]]) - bevy([0.0; 3])).normalize_or_zero();
                        Grip { kind: Kind::Face(f.side_index), center, normal, verts, src: vec![], screen: None }
                    })
                    .collect(),
            )
        })
        .unwrap_or_default();
    let mut u = world.resource_mut::<UiState>();
    u.grips.brush = one;
    u.grips.sel = sel;
    u.grips.rev = rev;
    u.grips.corners_mode = corners_mode;
    u.grips.built_slope = slope;
    u.grips.list = list;
    u.grips.corners = corners;
    u.grips.edges = edges;
}

/// Parameter along the line `o + a t` of the point nearest to the ray.
fn line_param(ray: Ray3d, o: Vec3, a: Vec3) -> Option<f32> {
    let d = *ray.direction;
    let w = ray.origin - o;
    let (aa, ad, dd) = (a.dot(a), a.dot(d), d.dot(d));
    let den = aa * dd - ad * ad;
    if den.abs() < 1e-6 {
        return None;
    }
    Some((dd * a.dot(w) - ad * d.dot(w)) / den)
}

fn ray_plane(ray: Ray3d, o: Vec3, n: Vec3) -> Option<Vec3> {
    let den = ray.direction.dot(n);
    if den.abs() < 1e-5 {
        return None;
    }
    let t = (o - ray.origin).dot(n) / den;
    (t > 0.0).then(|| ray.origin + *ray.direction * t)
}

/// Where a corner drag stands: on the ground plane through `o`, or on the vertical line through it when `up`.
fn corner_point(ray: Ray3d, o: Vec3, up: bool) -> Option<Vec3> {
    if up { line_param(ray, o, Vec3::Y).map(|t| o + Vec3::Y * t) } else { ray_plane(ray, o, Vec3::Y) }
}

/// Runs before the tool's own handling. True when a grip took the pointer this frame.
pub fn viewport(world: &mut World, corners_mode: bool, ray: Option<(Vec2, Ray3d)>, over_ui: bool, pressed: bool, just_pressed: bool, just_released: bool) -> bool {
    refresh(world, corners_mode);
    let cam = {
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
        q.single(world).ok().map(|(c, g)| (c.clone(), *g))
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.grips.zoom = u.zoom.max(0.5);
        for g in u.grips.list.iter_mut() {
            // a face grip only on faces turned to the camera; the hidden ones would sit on top of the visible ones
            let shown = match g.kind {
                Kind::Face(_) | Kind::Stretch(_) => cam.as_ref().is_some_and(|(_, gt)| g.normal.dot(g.center - gt.translation()) < 0.0),
                _ => true,
            };
            g.screen = if shown { cam.as_ref().and_then(|(c, gt)| c.world_to_viewport(gt, g.center).ok()) } else { None };
        }
    }
    let (alt, esc, ctrl) = {
        let k = world.resource::<ButtonInput<KeyCode>>();
        (k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight), k.just_pressed(KeyCode::Escape), k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight))
    };
    // corners go up and down with Alt, or without it for «Скат»
    let alt = alt != world.resource::<UiState>().grips.slope;
    if (esc || super::flyhold::cancels(world)) && world.resource::<UiState>().grips.drag.is_some() {
        world.resource_mut::<UiState>().grips.drag = None;
        return true;
    }
    if let Some(mut d) = world.resource::<UiState>().grips.drag.clone() {
        let grid = world.resource::<ViewState>().move_step(ctrl);
        if let Some((_, r)) = ray {
            match d.grip.kind {
                Kind::Face(_) | Kind::Stretch(_) => match d.head_on {
                    Some((p0, upp)) => {
                        let p = ray.map(|r| r.0).unwrap_or(p0);
                        d.free_dist = (p0.y - p.y) * upp;
                        d.dist = (d.free_dist / grid).round() * grid;
                    }
                    None => {
                        // measured from where the press met the line: the press is up to a reach away from
                        // the grip's centre, and a plain click must not move the face a grid step
                        if let Some(t) = line_param(r, d.grip.center, d.grip.normal) {
                            let t0 = *d.t0.get_or_insert(t);
                            d.free_dist = t - t0;
                            d.dist = (d.free_dist / grid).round() * grid;
                        }
                    }
                },
                _ => {
                    // Alt pressed or let go mid-drag: carry on from where the corner stands, on the other plane
                    if alt != d.up {
                        d.up = alt;
                        d.base = d.off;
                        d.anchor = None;
                    }
                    if let Some(p) = corner_point(r, d.grip.center + d.base, d.up) {
                        let a = *d.anchor.get_or_insert(p);
                        let mut step = p - a;
                        if d.up {
                            step = Vec3::new(0.0, step.y, 0.0);
                        } else {
                            step.y = 0.0;
                        }
                        d.free_off = d.base + step;
                        d.off = d.base + (step / grid).round() * grid;
                    }
                }
            }
        }
        stick_grip(world, &mut d, ctrl);
        if d.checked != Some((d.dist, d.off)) {
            d.checked = Some((d.dist, d.off));
            d.refused = refusal(world, &d);
        }
        if just_released || !pressed {
            world.resource_mut::<UiState>().grips.drag = None;
            crate::stick::clear();
            // the block refuses this as it stands: nothing to send, the reason stays in the status line
            if let Some(why) = d.refused.clone() {
                world.resource_mut::<Actions>().last_ui = Some(why);
                return true;
            }
            let brush = Some(d.brush);
            let dist = d.fine.unwrap_or(d.dist as f64);
            let moved = if d.fine.is_some() { dist.abs() > 1e-3 } else { dist.abs() >= 0.5 };
            let s = d.fine_off.unwrap_or_else(|| to_source(d.off).map(|v| v.round() as f64));
            let shifted = s.iter().any(|v| v.abs() > 1e-3);
            let req = match d.grip.kind {
                Kind::Face(side) if moved => Some(BrushReq { op: "face_move".into(), brush, side: Some(side), dist: Some(dist), ..Default::default() }),
                Kind::Stretch(side) if moved => Some(BrushReq { op: "stretch".into(), side: Some(side), dist: Some(dist), ..Default::default() }),
                Kind::Corner(_) | Kind::Edge(..) if shifted => {
                    let to = d.grip.src.iter().map(|p| [p[0] + s[0], p[1] + s[1], p[2] + s[2]]).collect();
                    Some(BrushReq { op: "corners_move".into(), brush, from: Some(d.grip.src.clone()), to: Some(to), ..Default::default() })
                }
                _ => None,
            };
            if let Some(req) = req {
                world.resource_mut::<Actions>().push(Action::Brush(req));
            }
        } else {
            world.resource_mut::<UiState>().grips.drag = Some(d);
        }
        return true;
    }
    if !just_pressed || over_ui {
        return false;
    }
    let Some((p, r)) = ray else { return false };
    let hit = {
        let u = world.resource::<UiState>();
        let reach = GRIP_REACH * u.grips.zoom.max(0.5);
        let brush = u.grips.brush;
        // a corner wins over an edge dot at about the same spot
        u.grips
            .list
            .iter()
            .filter_map(|g| g.screen.map(|s| (g, s.distance(p) + if matches!(g.kind, Kind::Edge(..)) { 2.0 } else { 0.0 })))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(g, _)| (brush, g.clone()))
    };
    let Some((Some(brush), grip)) = hit else { return false };
    if crate::collab::client::viewer(world) {
        crate::collab::client::viewer_refusal(world);
        return true;
    }
    let head_on = match (grip.kind, &cam) {
        (Kind::Face(_) | Kind::Stretch(_), Some((c, gt))) if grip.normal.dot(*r.direction).abs() > HEAD_ON => {
            // units per pixel at the face: a known span beside it, measured on screen
            let side = gt.right() * 64.0;
            match (c.world_to_viewport(gt, grip.center), c.world_to_viewport(gt, grip.center + side)) {
                (Ok(a), Ok(b)) if a.distance(b) > 1.0 => Some((p, 64.0 / a.distance(b))),
                _ => None,
            }
        }
        _ => None,
    };
    // taken at the press: a quick hand is already a step further by the next frame
    let t0 = matches!(grip.kind, Kind::Face(_) | Kind::Stretch(_)).then(|| line_param(r, grip.center, grip.normal)).flatten();
    world.resource_mut::<UiState>().grips.drag = Some(GripDrag { brush, grip, dist: 0.0, off: Vec3::ZERO, base: Vec3::ZERO, anchor: None, t0, up: alt, head_on, refused: None, checked: None, fine: None, fine_off: None, free_dist: 0.0, free_off: Vec3::ZERO });
    true
}

/// Lays the pulled side or the dragged corner on a neighbour's face, its level or the ground when it comes
/// within a few pixels; only a side square to an axis catches.
fn stick_grip(world: &mut World, d: &mut GripDrag, ctrl: bool) {
    d.fine = None;
    d.fine_off = None;
    if !crate::stick::on(world, ctrl) {
        crate::stick::clear();
        return;
    }
    let stretch = matches!(d.grip.kind, Kind::Stretch(_));
    let skip: std::collections::HashSet<u64> = if stretch { world.resource::<BrushSel>().ids.iter().copied().collect() } else { [d.brush].into() };
    let Some(reach) = crate::stick::reach_in(world, d.grip.center) else { return };
    let b = world.resource::<crate::brushes::Brushes>();
    match d.grip.kind {
        Kind::Face(_) | Kind::Stretch(_) => {
            let n = to_source(d.grip.normal);
            let Some(k) = (0..3).find(|k| n[*k].abs() > 1.0 - 1e-6) else {
                crate::stick::clear();
                return;
            };
            // a press that has not moved yet must not pull the side onto a wall
            if d.dist.abs() < 0.5 && d.free_dist.abs() < 0.5 {
                crate::stick::clear();
                return;
            }
            let up = n[k] > 0.0;
            let sign = if up { 1.0 } else { -1.0 };
            let bx = if stretch { b.bounds(&skip.iter().copied().collect()) } else { b.info.get(&d.brush).map(|i| (i.geo.lo, i.geo.hi)) };
            let Some((mut lo, mut hi)) = bx else { return };
            // a convex block's side facing straight along an axis is its extent that way
            let plane = if up { hi[k] } else { lo[k] };
            // looked for from where the pointer is, so a neighbour is caught whatever the step
            let face = plane + sign * (d.free_dist as f64).round();
            if up {
                hi[k] = face;
            } else {
                lo[k] = face;
            }
            let mut sides = [[false; 2]; 3];
            sides[k][up as usize] = true;
            let planes = crate::stick::around(b, lo, hi, &skip);
            let ground = (k == 2 && !up).then(|| b.ground_z((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2] + reach.max(8.0), reach.max(64.0), &skip)).flatten();
            let (by, caught) = crate::stick::snap(&planes, lo, hi, sides, reach, ground);
            if up {
                hi[k] += by[k];
            } else {
                lo[k] += by[k];
            }
            if !caught.is_empty() {
                let fine = (face + by[k] - plane) * sign;
                d.fine = Some(fine);
                d.dist = fine as f32;
            }
            crate::stick::show(caught, lo, hi);
        }
        _ => {
            let Some(p0) = d.grip.src.first().copied() else { return };
            let stepped = to_source(d.off).map(|v| v.round() as f64);
            if stepped == [0.0; 3] && d.free_off.length() < 0.5 {
                crate::stick::clear();
                return;
            }
            let s = to_source(d.free_off).map(|v| v.round() as f64);
            let p = [p0[0] + s[0], p0[1] + s[1], p0[2] + s[2]];
            let mut sides = [[false; 2]; 3];
            for k in if d.up { &[2][..] } else { &[0, 1][..] } {
                sides[*k] = [true, true];
            }
            let planes = crate::stick::around(b, p, p, &skip);
            let (by, caught) = crate::stick::snap(&planes, p, p, sides, reach, None);
            let q = [0, 1, 2].map(|k| if caught.iter().any(|c| c.axis == k) { p[k] + by[k] } else { p0[k] + stepped[k] });
            if !caught.is_empty() {
                // an axis that caught nothing keeps its step
                let fine = [0, 1, 2].map(|k| if caught.iter().any(|c| c.axis == k) { s[k] + by[k] } else { stepped[k] });
                d.fine_off = Some(fine);
                d.off = bevy(fine) - bevy([0.0; 3]);
            }
            crate::stick::show(caught, q, q);
        }
    }
}

/// What the brush would answer to the drag as it stands: the same test the change itself runs.
fn refusal(world: &World, d: &GripDrag) -> Option<String> {
    if let Kind::Stretch(side) = d.grip.kind {
        let ids: Vec<u64> = world.resource::<BrushSel>().ids.iter().copied().collect();
        if d.dist.abs() < 0.5 {
            return None;
        }
        return crate::brushes::stretch_plan(world, &ids, side, d.fine.unwrap_or(d.dist as f64)).err();
    }
    let text = world.resource::<Editor>().doc.solid(d.brush)?.to_string();
    match d.grip.kind {
        Kind::Face(side) => {
            if d.dist.abs() < 0.5 {
                return None;
            }
            crate::refusal::face(&text, side, d.fine.unwrap_or(d.dist as f64)).map(str::to_string)
        }
        _ => {
            if d.off.length() < 0.5 {
                return None;
            }
            let s = d.fine_off.unwrap_or_else(|| to_source(d.off).map(|v| v.round() as f64));
            let to: Vec<[f64; 3]> = d.grip.src.iter().map(|p| [p[0] + s[0], p[1] + s[1], p[2] + s[2]]).collect();
            let mut n = 0u64;
            crate::reshape::move_corners(&text, &d.grip.src, &to, || {
                n += 1;
                n
            })
            .err()
            .map(|e| crate::refusal::corner(&e))
        }
    }
}

fn mark_name(k: Kind) -> String {
    match k {
        Kind::Face(s) => format!("grip:{s}"),
        Kind::Stretch(s) => format!("stretch:{s}"),
        Kind::Corner(i) => format!("vert:{i}"),
        Kind::Edge(a, b) => format!("edge:{a}-{b}"),
    }
}

/// The grips, each marked for the `ui` report: `grip:<side>`, `stretch:<side>`, `vert:<corner>`, `edge:<a>-<b>`.
pub fn paint(ctx: &egui::Context, g: &Grips, zoom: f32, view: egui::Rect) {
    if g.brush.is_none() {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("brush_grips")));
    let painter = painter.with_clip_rect(view);
    let hover = ctx.input(|i| i.pointer.hover_pos());
    let dark = egui::Stroke::new(1.0, egui::Color32::from_rgb(30, 30, 30));
    for gr in &g.list {
        let Some(s) = gr.screen else { continue };
        let c = egui::pos2(s.x / zoom, s.y / zoom);
        if !view.contains(c) {
            continue;
        }
        let active = g.drag.as_ref().is_some_and(|d| d.grip.kind == gr.kind);
        let near = hover.is_some_and(|h| h.distance(c) <= GRIP_REACH);
        let grow = if active || near { 1.3 } else { 1.0 };
        let fill = if active { theme::ACCENT } else if near { egui::Color32::from_rgb(255, 236, 190) } else { egui::Color32::from_rgb(240, 240, 240) };
        let half = GRIP_HALF * grow;
        if let Kind::Edge(..) = gr.kind {
            let rad = half * 0.75;
            painter.circle(c, rad, fill, dark);
            theme::mark(ctx, mark_name(gr.kind), egui::Rect::from_center_size(c, egui::vec2(rad * 2.0, rad * 2.0)));
        } else {
            let r = egui::Rect::from_center_size(c, egui::vec2(half * 2.0, half * 2.0));
            painter.rect_filled(r, 1.0, fill);
            painter.rect_stroke(r, 1.0, dark, egui::StrokeKind::Outside);
            theme::mark(ctx, mark_name(gr.kind), r);
        }
    }
    if let Some(d) = &g.drag {
        if let Some(s) = d.grip.screen {
            // left of the grip: the hover card of the thing sits to the right
            let at = egui::pos2(s.x / zoom - 12.0, s.y / zoom - 8.0);
            let text = match d.grip.kind {
                Kind::Face(_) | Kind::Stretch(_) => format!("{}{:.0} ед.", if d.dist > 0.0 { "+" } else { "" }, d.dist),
                _ => {
                    // + 0.0 turns a -0 into 0
                    let v = to_source(d.off).map(|x| x.round() + 0.0);
                    format!("{:+} {:+} {:+}", v[0], v[1], v[2])
                }
            };
            match &d.refused {
                Some(why) => {
                    // a whole sentence: wrapped, on a dark plate so it reads over any wall
                    // over the bar beside the selection too, or the bar hides words of the reason
                    let top = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("brush_grips_why"))).with_clip_rect(view);
                    let g = top.layout(format!("{text}\n{why}"), egui::FontId::proportional(13.0), theme::WARN, 300.0);
                    let r = egui::Rect::from_min_size(at - g.size(), g.size());
                    let r = r.translate(egui::vec2((view.left() + 4.0 - r.left()).max(0.0), (view.top() + 4.0 - r.top()).max(0.0)));
                    top.rect_filled(r.expand(4.0), 3.0, egui::Color32::from_black_alpha(220));
                    top.galley(r.min, g, theme::WARN);
                }
                None => {
                    painter.text(at, egui::Align2::RIGHT_BOTTOM, text, egui::FontId::proportional(13.0), theme::ACCENT);
                }
            }
        }
    }
}

/// Where the dragged face or corners would land.
pub fn draw(gizmos: &mut Gizmos, g: &Grips) {
    let Some(d) = &g.drag else { return };
    let c = if d.refused.is_some() { Color::srgb(1.0, 0.3, 0.25) } else { Color::srgb(1.0, 0.75, 0.3) };
    match d.grip.kind {
        Kind::Face(_) | Kind::Stretch(_) => {
            let off = d.grip.normal * d.dist;
            let vs: Vec<Vec3> = d.grip.verts.iter().map(|v| *v + off).collect();
            for i in 0..vs.len() {
                gizmos.line(vs[i], vs[(i + 1) % vs.len()], c);
                if d.dist.abs() > 0.0 {
                    gizmos.line(d.grip.verts[i], vs[i], c.with_alpha(0.4));
                }
            }
        }
        Kind::Corner(i) => outline(gizmos, g, &[i], d.off, c),
        Kind::Edge(a, b) => outline(gizmos, g, &[a, b], d.off, c),
    }
}

fn outline(gizmos: &mut Gizmos, g: &Grips, moved: &[usize], off: Vec3, c: Color) {
    let at = |i: usize| g.corners.get(i).copied().unwrap_or_default() + if moved.contains(&i) { off } else { Vec3::ZERO };
    for (a, b) in &g.edges {
        if moved.contains(a) || moved.contains(b) {
            gizmos.line(at(*a), at(*b), c);
        }
    }
    for i in moved {
        gizmos.sphere(Isometry3d::from_translation(at(*i)), 3.0, c);
    }
}
