//! Face grips of a single selected brush: a square at the middle of every face; dragging one pushes or pulls
//! that face along its normal, by the grid, as one undo step on release.

use bevy::prelude::*;
use bevy_egui::egui;

use super::{UiState, theme};
use crate::MainCam;
use crate::actions::{Action, Actions};
use crate::brushes::{BrushReq, BrushSel};
use crate::editor::{Editor, ViewState};
use crate::scene::to_bevy32;

/// Half the side of a grip square and how near a press must land, screen pixels.
const GRIP_HALF: f32 = 5.0;
const GRIP_REACH: f32 = 9.0;

#[derive(Clone, Debug)]
pub struct Grip {
    pub side: usize,
    pub center: Vec3,
    pub normal: Vec3,
    pub verts: Vec<Vec3>,
    pub screen: Option<Vec2>,
}

#[derive(Clone, Debug)]
pub struct GripDrag {
    pub brush: u64,
    pub grip: Grip,
    pub dist: f32,
}

#[derive(Default)]
pub struct Grips {
    pub brush: Option<u64>,
    rev: u64,
    pub list: Vec<Grip>,
    pub drag: Option<GripDrag>,
}

impl Grips {
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    /// A grip under the pointer: the move handles give way to it.
    pub fn near(&self, p: Vec2) -> bool {
        self.brush.is_some() && self.list.iter().any(|g| g.screen.is_some_and(|s| s.distance(p) <= GRIP_REACH))
    }
}

fn bevy(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))
}

/// Faces of the one selected editable brush, rebuilt when the selection or the document changes.
fn refresh(world: &mut World) {
    let one = {
        let s = world.resource::<BrushSel>();
        (s.ids.len() == 1).then(|| *s.ids.iter().next().unwrap())
    };
    let rev = world.resource::<Editor>().revision;
    {
        let g = &world.resource::<UiState>().grips;
        if g.brush == one && g.rev == rev {
            return;
        }
    }
    let list: Vec<Grip> = one
        .and_then(|id| {
            let ed = world.resource::<Editor>();
            let text = ed.doc.solid(id)?;
            if crate::brushedit::has_disp(text) {
                return None;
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
                        Grip { side: f.side_index, center, normal, verts, screen: None }
                    })
                    .collect(),
            )
        })
        .unwrap_or_default();
    let mut u = world.resource_mut::<UiState>();
    u.grips.brush = one;
    u.grips.rev = rev;
    u.grips.list = list;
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

/// Runs before the tool's own handling. True when a grip took the pointer this frame.
pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, pressed: bool, just_pressed: bool, just_released: bool) -> bool {
    refresh(world);
    let cam = {
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
        q.single(world).ok().map(|(c, g)| (c.clone(), *g))
    };
    {
        let mut u = world.resource_mut::<UiState>();
        // only faces turned to the camera get a grip; the hidden ones would sit on top of the visible ones
        for g in u.grips.list.iter_mut() {
            g.screen = cam.as_ref().filter(|(_, gt)| g.normal.dot(g.center - gt.translation()) < 0.0).and_then(|(c, gt)| c.world_to_viewport(gt, g.center).ok());
        }
    }
    if let Some(mut d) = world.resource::<UiState>().grips.drag.clone() {
        if let Some((_, r)) = ray {
            if let Some(t) = line_param(r, d.grip.center, d.grip.normal) {
                let grid = world.resource::<ViewState>().grid.max(1.0);
                d.dist = (t / grid).round() * grid;
            }
        }
        if just_released || !pressed {
            world.resource_mut::<UiState>().grips.drag = None;
            if d.dist.abs() >= 0.5 {
                world.resource_mut::<Actions>().push(Action::Brush(BrushReq {
                    op: "face_move".into(),
                    brush: Some(d.brush),
                    side: Some(d.grip.side),
                    dist: Some(d.dist as f64),
                    ..Default::default()
                }));
            }
        } else {
            world.resource_mut::<UiState>().grips.drag = Some(d);
        }
        return true;
    }
    if !just_pressed || over_ui {
        return false;
    }
    let Some((p, _)) = ray else { return false };
    let hit = {
        let u = world.resource::<UiState>();
        let brush = u.grips.brush;
        u.grips.list.iter().filter_map(|g| g.screen.map(|s| (g, s.distance(p)))).filter(|(_, d)| *d <= GRIP_REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(g, _)| (brush, g.clone()))
    };
    let Some((Some(brush), grip)) = hit else { return false };
    world.resource_mut::<UiState>().grips.drag = Some(GripDrag { brush, grip, dist: 0.0 });
    true
}

/// The grip squares, each marked `grip:<side>` for the `ui` report.
pub fn paint(ctx: &egui::Context, g: &Grips, zoom: f32, view: egui::Rect) {
    if g.brush.is_none() {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("face_grips")));
    let painter = painter.with_clip_rect(view);
    let hover = ctx.input(|i| i.pointer.hover_pos());
    for gr in &g.list {
        let Some(s) = gr.screen else { continue };
        let c = egui::pos2(s.x / zoom, s.y / zoom);
        if !view.contains(c) {
            continue;
        }
        let active = g.drag.as_ref().is_some_and(|d| d.grip.side == gr.side);
        let near = hover.is_some_and(|h| h.distance(c) * zoom <= GRIP_REACH);
        let half = GRIP_HALF / zoom.max(0.5) * if active || near { 1.3 } else { 1.0 };
        let r = egui::Rect::from_center_size(c, egui::vec2(half * 2.0, half * 2.0));
        let fill = if active { theme::ACCENT } else if near { egui::Color32::from_rgb(255, 236, 190) } else { egui::Color32::from_rgb(240, 240, 240) };
        painter.rect_filled(r, 1.0, fill);
        painter.rect_stroke(r, 1.0, egui::Stroke::new(1.0, egui::Color32::from_rgb(30, 30, 30)), egui::StrokeKind::Outside);
        theme::mark(ctx, format!("grip:{}", gr.side), r);
    }
    if let Some(d) = &g.drag {
        if let Some(s) = d.grip.screen {
            // left of the grip: the hover card of the thing sits to the right
            let at = egui::pos2(s.x / zoom - 12.0, s.y / zoom - 8.0);
            let sign = if d.dist > 0.0 { "+" } else { "" };
            painter.text(at, egui::Align2::RIGHT_BOTTOM, format!("{sign}{:.0} ед.", d.dist), egui::FontId::proportional(12.0), theme::ACCENT);
        }
    }
}

/// The face where it would land, drawn while dragging.
pub fn draw(gizmos: &mut Gizmos, g: &Grips) {
    let Some(d) = &g.drag else { return };
    let off = d.grip.normal * d.dist;
    let c = Color::srgb(1.0, 0.75, 0.3);
    let vs: Vec<Vec3> = d.grip.verts.iter().map(|v| *v + off).collect();
    for i in 0..vs.len() {
        gizmos.line(vs[i], vs[(i + 1) % vs.len()], c);
        if d.dist.abs() > 0.0 {
            gizmos.line(d.grip.verts[i], vs[i], c.with_alpha(0.4));
        }
    }
}
