//! Modular pieces: the kit step read from a piece's size, and a moved piece pulled flush against its neighbours.
//! Boxes are world AABBs in the view's axes (Y up).

use std::collections::HashSet;
use std::sync::Mutex;

use bevy::prelude::*;

use crate::editor::Ents;

/// Steps modular kits are made on, largest first.
const STEPS: [f32; 3] = [256.0, 128.0, 64.0];

/// The kit step of a piece: the largest of 256/128/64 its longest ground side is a whole multiple of.
/// Small things and odd sizes are not kit pieces.
pub fn step_of(lo: Vec3, hi: Vec3) -> Option<f32> {
    let s = hi - lo;
    let long = s.x.max(s.z);
    if long < 56.0 {
        return None;
    }
    STEPS.into_iter().find(|&g| {
        let k = (long / g).round();
        k >= 1.0 && (long - k * g).abs() <= (g * 0.04).max(2.0)
    })
}

#[derive(Clone, Debug, Default)]
pub struct Hit {
    /// Added to the move.
    pub by: Vec3,
    pub step: f32,
    /// Stands against a neighbour, on its floor; it is not dropped onto the surface below afterwards.
    pub against: bool,
    /// Where the faces meet, to draw.
    pub lines: Vec<(Vec3, Vec3)>,
    /// The box where it lands.
    pub lo: Vec3,
    pub hi: Vec3,
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

/// Pulls box `lo..hi` of step `g` flush against the nearest of `around` on each ground axis: face to face, or edges
/// in line with a piece beside it. An axis with no neighbour in reach goes onto the kit grid. With a neighbour it also
/// takes that neighbour's floor height.
pub fn snap(lo: Vec3, hi: Vec3, g: f32, around: &[(Vec3, Vec3)]) -> Hit {
    let reach = (g * 0.3).max(16.0);
    let floor_tol = g * 0.5;
    let mut by = Vec3::ZERO;
    let mut floor: Option<f32> = None;
    let mut lines = Vec::new();
    for (a, o) in [(0usize, 2usize), (2, 0)] {
        let mut best: Option<(f32, f32, (Vec3, Vec3))> = None;
        for (nlo, nhi) in around {
            if (nlo.y - lo.y).abs() > floor_tol {
                continue;
            }
            let side = overlap(lo[o], hi[o], nlo[o], nhi[o]);
            let mut cands: Vec<(f32, f32)> = Vec::new();
            if side > 1.0 {
                // face to face along `a`
                cands.push((nhi[a] - lo[a], nhi[a]));
                cands.push((nlo[a] - hi[a], nlo[a]));
            } else if side > -reach {
                // beside it along `o`: edges in line on `a`
                cands.push((nlo[a] - lo[a], nlo[a]));
                cands.push((nhi[a] - hi[a], nhi[a]));
            }
            for (d, at) in cands {
                if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.0.abs()) {
                    let y = nlo.y;
                    let (s0, s1) = (lo[o].min(nlo[o]), hi[o].max(nhi[o]));
                    let (s0, s1) = if side > 1.0 { (lo[o].max(nlo[o]), hi[o].min(nhi[o])) } else { (s0, s1) };
                    let mut p = Vec3::new(0.0, y, 0.0);
                    let mut q = p;
                    p[a] = at;
                    q[a] = at;
                    p[o] = s0;
                    q[o] = s1;
                    best = Some((d, nlo.y, (p, q)));
                }
            }
        }
        match best {
            Some((d, y, line)) => {
                by[a] = d;
                floor = Some(floor.map_or(y, |f: f32| f.max(y)));
                lines.push(line);
            }
            None => by[a] = (lo[a] / g).round() * g - lo[a],
        }
    }
    if let Some(f) = floor {
        by.y = f - lo.y;
        for l in lines.iter_mut() {
            l.0.y = f + 1.0;
            l.1.y = f + 1.0;
        }
    }
    Hit { by, step: g, against: floor.is_some(), lines, lo: lo + by, hi: hi + by }
}

/// World boxes of models standing near `lo..hi`, without the ids in `skip`.
pub fn around(world: &World, lo: Vec3, hi: Vec3, skip: &HashSet<u64>) -> Vec<(Vec3, Vec3)> {
    let ents = world.resource::<Ents>();
    let hidden = &world.resource::<crate::editor::ViewState>().hidden;
    let pad = Vec3::splat(300.0);
    let (a, b) = (lo - pad, hi + pad);
    ents.pick
        .iter()
        .filter(|(id, p)| p.model.is_some() && !skip.contains(id) && !hidden.contains(id))
        .filter(|(_, p)| p.hi.x >= a.x && p.lo.x <= b.x && p.hi.z >= a.z && p.lo.z <= b.z && p.hi.y >= a.y && p.lo.y <= b.y)
        .map(|(_, p)| (p.lo, p.hi))
        .collect()
}

/// The last snap while something is carried, for drawing and for the control port.
static LAST: Mutex<Option<(Hit, std::time::Instant)>> = Mutex::new(None);

pub fn set_last(h: Option<Hit>) {
    *LAST.lock().unwrap() = h.map(|h| (h, std::time::Instant::now()));
}

/// Kept only while it is renewed every frame: a drag or a placing that stopped leaves nothing behind.
fn current() -> Option<Hit> {
    LAST.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed().as_secs_f32() < 0.25).map(|(h, _)| h.clone())
}

/// Boxes where the things of an Alt-copy drag stand: they stay there, the copies go where the drag ends.
static STAY: Mutex<Option<(Vec<(Vec3, Vec3)>, std::time::Instant)>> = Mutex::new(None);

pub fn set_stay(boxes: Vec<(Vec3, Vec3)>) {
    *STAY.lock().unwrap() = Some((boxes, std::time::Instant::now()));
}

fn stay() -> Vec<(Vec3, Vec3)> {
    STAY.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed().as_secs_f32() < 0.25).map(|(b, _)| b.clone()).unwrap_or_default()
}

pub fn stay_json() -> serde_json::Value {
    serde_json::json!(stay().len())
}

pub fn last_json() -> serde_json::Value {
    match current().as_ref() {
        Some(h) => {
            let (a, b) = (crate::scene::to_source(h.lo), crate::scene::to_source(h.hi));
            let lo: Vec<f32> = (0..3).map(|i| a[i].min(b[i])).collect();
            let hi: Vec<f32> = (0..3).map(|i| a[i].max(b[i])).collect();
            serde_json::json!({"step": h.step, "against": h.against, "lines": h.lines.len(), "lo": lo, "hi": hi})
        }
        None => serde_json::Value::Null,
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct KitLines;

pub fn add(app: &mut App) {
    // seen through the pieces: the seam is where two of them touch
    app.insert_gizmo_config(KitLines, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.add_systems(Update, draw);
    app.add_systems(bevy_egui::EguiPrimaryContextPass, (row_handles, crate::ui::kitbar::strip));
}

// ------------------------------------------------------------------------------------------ rows

/// More than this in one pull is a slip of the hand.
const MAX_ROW: u32 = 64;

/// `count` copies of the things, each `step` (Source units) further on, as one undo step; the last copies stay
/// selected so the row can go on from its end.
pub fn row(world: &mut World, ids: &Option<Vec<u64>>, step: [f32; 3], count: u32) -> crate::actions::ActionResult {
    if count == 0 || count > MAX_ROW {
        return Err(format!("в ряду от 1 до {MAX_ROW} копий"));
    }
    let ids = crate::actions::target_ids(world, ids)?;
    let ids = crate::rope::copy_set(&world.resource::<crate::editor::Editor>().doc, &ids);
    let src: Vec<(u64, crate::doc::Ent)> = ids.iter().map(|id| (*id, crate::actions::get_ent(world, *id))).collect();
    let mut names = crate::mech::Names::of(&world.resource::<crate::editor::Editor>().doc);
    let mut states = Vec::new();
    let mut last = Vec::new();
    for k in 1..=count {
        let kf = k as f32;
        let made = crate::rope::copy_batch(world, &mut names, &src, |_, e| {
            let o = e.vec3("origin").unwrap_or([0.0; 3]);
            e.set("origin", crate::doc::fmt_vec3([o[0] + step[0] * kf, o[1] + step[1] * kf, o[2] + step[2] * kf]));
        });
        last = made.iter().map(|s| s.0).collect();
        states.extend(made);
    }
    let r = crate::actions::edited(world, "Ряд", states)?;
    world.resource_mut::<crate::editor::Selection>().ids = last.into_iter().collect();
    Ok(r)
}

/// Copies of things set where the items say, as one undo step; the originals stay. The copies end up selected.
pub fn copy_to(world: &mut World, items: &[crate::actions::TfItem]) -> crate::actions::ActionResult {
    if items.is_empty() {
        return Err("нечего копировать".into());
    }
    let ids: Vec<u64> = items.iter().map(|i| i.id).collect();
    crate::actions::target_ids(world, &Some(ids))?;
    // each copy has a place of its own, so a rope hanging on them is not carried along: its ends stay
    let src: Vec<(u64, crate::doc::Ent)> = items.iter().map(|it| (it.id, crate::actions::get_ent(world, it.id))).collect();
    let mut names = crate::mech::Names::of(&world.resource::<crate::editor::Editor>().doc);
    let states = crate::rope::copy_batch(world, &mut names, &src, |k, e| {
        let it = &items[k];
        let mut tf = crate::editor::ent_transform(e);
        if let Some(o) = it.origin {
            tf.translation = Vec3::from_array(crate::scene::to_bevy32(o));
        }
        if let Some(a) = it.angles {
            tf.rotation = crate::scene::angles_to_quat(a[0], a[1], a[2]);
        }
        crate::editor::set_transform(e, &tf);
        if let Some(a) = it.angles {
            e.set("angles", crate::doc::fmt_vec3(a));
        }
    });
    let made: Vec<u64> = states.iter().map(|s| s.0).collect();
    let r = crate::actions::edited(world, "Копия", states)?;
    world.resource_mut::<crate::editor::Selection>().ids = made.into_iter().collect();
    Ok(r)
}

/// A pull in progress: which piece, along which way, how many copies so far.
struct Pull {
    id: u64,
    centre: Vec3,
    dir: Vec3,
    len: f32,
    count: u32,
}

/// Ghost boxes of a row being pulled, drawn like the landing box.
static ROW: Mutex<Option<(Vec<(Vec3, Vec3)>, std::time::Instant)>> = Mutex::new(None);

fn ray_param(ray: Ray3d, o: Vec3, a: Vec3) -> Option<f32> {
    // closest point of the line o + s·a to the ray
    let d = ray.direction.as_vec3();
    let w = ray.origin - o;
    let (b, c) = (a.dot(d), d.dot(d));
    let den = c - b * b;
    (den.abs() > 1e-6).then(|| (a.dot(w) * c - b * d.dot(w)) / den)
}

/// The one selected kit piece: centre, its long ground axis and length along it, its box.
fn piece(ents: &Ents, sel: &crate::editor::Selection) -> Option<(u64, Vec3, Vec3, f32, Vec3, Vec3)> {
    if sel.ids.len() != 1 {
        return None;
    }
    let id = *sel.ids.iter().next()?;
    let p = ents.pick.get(&id).filter(|p| p.model.is_some())?;
    step_of(p.lo, p.hi)?;
    let m = p.world_from_local;
    let e = p.local_max - p.local_min;
    let along = if e.x >= e.z { Vec3::X * e.x } else { Vec3::Z * e.z };
    let v = m.transform_vector3(along);
    let flat = Vec3::new(v.x, 0.0, v.z);
    let len = flat.length();
    if len < 1.0 {
        return None;
    }
    let centre = m.transform_point3((p.local_min + p.local_max) * 0.5);
    Some((id, centre, flat / len, len, p.lo, p.hi))
}

/// «Продолжить ряд»: a round handle past each end of the one selected kit piece. Pulled, it lays copies end to end
/// along the piece; let go, they go in as one step.
#[allow(clippy::too_many_arguments)]
fn row_handles(
    mut ctxs: bevy_egui::EguiContexts,
    ents: Res<Ents>,
    sel: Res<crate::editor::Selection>,
    ui: Option<Res<crate::ui::UiState>>,
    cams: Query<(&Camera, &GlobalTransform), With<crate::MainCam>>,
    mut actions: ResMut<crate::actions::Actions>,
    mut pull: Local<Option<Pull>>,
) {
    use bevy_egui::egui;
    let Ok(ctx) = ctxs.ctx_mut() else { return };
    let Some(ui) = ui else { return };
    let Ok((cam, gt)) = cams.single() else { return };
    let tool_ok = matches!(ui.tool, crate::ui::Tool::Select | crate::ui::Tool::Move) && crate::ui::kitbar::building();
    let Some((id, centre, dir, len, lo, hi)) = piece(&ents, &sel).filter(|_| tool_ok && !ui.carrying()) else {
        *pull = None;
        return;
    };
    if pull.as_ref().is_some_and(|p| p.id != id) {
        *pull = None;
    }
    let zoom = ctx.zoom_factor();
    let mid_y = (lo.y + hi.y) * 0.5;
    let accent = egui::Color32::from_rgb(232, 178, 82);
    for (sign, name) in [(1.0f32, "kit:row:+"), (-1.0, "kit:row:-")] {
        let d = dir * sign;
        let end = Vec3::new(centre.x, mid_y, centre.z) + d * (len * 0.5 + 14.0);
        let Ok(px) = cam.world_to_viewport(gt, end) else { continue };
        let at = egui::pos2(px.x / zoom, px.y / zoom);
        // a handle projected past the view would lie over a panel and take its clicks
        if !crate::ui::theme::view_rect().contains(at) {
            continue;
        }
        let size = 26.0;
        egui::Area::new(egui::Id::new(name)).order(egui::Order::Foreground).fixed_pos(at - egui::vec2(size, size) * 0.5).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::drag());
            crate::ui::theme::mark(ui.ctx(), name, r);
            let hot = resp.hovered() || resp.dragged();
            let p = ui.painter();
            p.circle_filled(r.center(), size * 0.5, if hot { accent } else { egui::Color32::from_rgba_unmultiplied(30, 26, 22, 230) });
            p.circle_stroke(r.center(), size * 0.5, egui::Stroke::new(2.0, accent));
            p.text(r.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(18.0), if hot { egui::Color32::BLACK } else { accent });
            let resp = resp.on_hover_text(crate::cmds::fill("{mouse:drag} — продолжить ряд такими же"));
            if resp.drag_started() {
                *pull = Some(Pull { id, centre, dir: d, len, count: 0 });
            }
            let mine = pull.as_ref().is_some_and(|p| p.dir.dot(d) > 0.9);
            if resp.dragged() && mine {
                if let (Some(pos), Some(pl)) = (ui.ctx().pointer_interact_pos(), pull.as_mut()) {
                    if let Ok(ray) = cam.viewport_to_world(gt, Vec2::new(pos.x * zoom, pos.y * zoom)) {
                        if let Some(s) = ray_param(ray, pl.centre, pl.dir) {
                            pl.count = (((s - pl.len * 0.5) / pl.len) + 0.5).floor().clamp(0.0, MAX_ROW as f32) as u32;
                        }
                    }
                    let boxes = (1..=pl.count).map(|k| (lo + pl.dir * pl.len * k as f32, hi + pl.dir * pl.len * k as f32)).collect();
                    *ROW.lock().unwrap() = Some((boxes, std::time::Instant::now()));
                    egui::Area::new(egui::Id::new("kit:row:count")).order(egui::Order::Tooltip).fixed_pos(pos + egui::vec2(16.0, -10.0)).constrain_to(crate::ui::theme::view_rect()).show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(format!("+{}", pl.count)).size(16.0).strong()).wrap_mode(egui::TextWrapMode::Extend));
                        });
                    });
                }
            }
            if resp.drag_stopped() && mine {
                if let Some(pl) = pull.take() {
                    if pl.count > 0 {
                        let s = crate::scene::to_source(pl.dir * pl.len);
                        actions.push(crate::actions::Action::Row { ids: Some(vec![pl.id]), step: s, count: pl.count });
                    }
                }
                *ROW.lock().unwrap() = None;
            }
        });
    }
}

/// The landing box, and each seam as an upright frame over the face where the pieces meet.
fn draw(mut g: Gizmos<KitLines>) {
    for (lo, hi) in stay() {
        g.cube(Transform::from_translation((lo + hi) * 0.5).with_scale(hi - lo), Color::srgba(0.85, 0.88, 0.95, 0.7));
    }
    if let Some((boxes, at)) = ROW.lock().unwrap().clone() {
        if at.elapsed().as_secs_f32() < 0.25 {
            for (lo, hi) in boxes {
                g.cube(Transform::from_translation((lo + hi) * 0.5).with_scale(hi - lo), Color::srgba(0.98, 0.78, 0.30, 0.8));
            }
        }
    }
    let Some(h) = current() else { return };
    let gold = Color::srgb(0.98, 0.78, 0.30);
    let up = Vec3::Y * (h.hi.y - h.lo.y);
    for (p, q) in &h.lines {
        g.line(*p, *q, gold);
        g.line(*p + up, *q + up, gold);
        g.line(*p, *p + up, gold);
        g.line(*q, *q + up, gold);
    }
    let c = (h.lo + h.hi) * 0.5;
    g.cube(Transform::from_translation(c).with_scale(h.hi - h.lo), Color::srgba(0.98, 0.78, 0.30, 0.45));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(128.0, 128.0, 8.0)), Some(128.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(256.0, 128.0, 16.0)), Some(256.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(192.0, 128.0, 16.0)), Some(64.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(127.0, 100.0, 9.0)), Some(128.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(40.0, 40.0, 40.0)), None);
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(100.0, 10.0, 30.0)), None);
    }

    #[test]
    fn face_to_face_and_floor() {
        // a wall piece 128 long on x, 8 thick on z, standing at x 0..128
        let n = (Vec3::new(0.0, 32.0, 0.0), Vec3::new(128.0, 160.0, 8.0));
        // the moved one ends 20 units short of it along x, 3 off on z, a little high
        let lo = Vec3::new(148.0, 40.0, 3.0);
        let h = snap(lo, lo + Vec3::new(128.0, 128.0, 8.0), 128.0, &[n]);
        assert!(h.against);
        assert_eq!(h.lo, Vec3::new(128.0, 32.0, 0.0));
        assert_eq!(h.lines.len(), 2);
    }

    #[test]
    fn grid_when_alone() {
        let lo = Vec3::new(70.0, 0.0, -100.0);
        let h = snap(lo, lo + Vec3::new(128.0, 64.0, 8.0), 128.0, &[]);
        assert!(!h.against);
        assert_eq!((h.lo.x, h.lo.z), (128.0, -128.0));
        assert_eq!(h.by.y, 0.0);
    }

    #[test]
    fn other_floor_ignored() {
        let n = (Vec3::new(0.0, 300.0, 0.0), Vec3::new(128.0, 428.0, 8.0));
        let lo = Vec3::new(140.0, 0.0, 0.0);
        let h = snap(lo, lo + Vec3::new(128.0, 128.0, 8.0), 128.0, &[n]);
        assert!(!h.against);
    }
}
