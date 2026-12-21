//! Why the thing under the cursor does not get selected: the same filters the click goes through
//! (`editor::cast`, `brushes::click`, the layer culling), asked the other way round. Shown in the status
//! line on a click that found nothing and when the cursor rests on such a thing.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use super::{Tool, UiState, overlay, theme};
use crate::actions::{Action, Actions};
use crate::brushes::{BrushReq, Brushes};
use crate::editor::{Editor, Ents, ViewState};
use crate::icons::{Icon, IconSet};
use crate::layers::Layer;
use crate::pick::Hit;
use crate::scene::to_source;
use crate::{MainCam, pick};

const WALL_PAINT: &str = "Это краска поверх стены блока: красят её кистью «Красить» в «Земля», а убирают кнопкой «Убрать краску» в карточке блока или стороны.";

/// What would make the thing selectable.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    Show(u64),
    Layer(Layer),
    AllNotOnlyMine,
    FoliageNoLimit,
    BrushesShowAll,
}

impl Fix {
    fn label(&self) -> &'static str {
        match self {
            Fix::Show(_) => "Показать",
            Fix::Layer(_) => "Включить слой",
            Fix::AllNotOnlyMine => "Показать всё",
            Fix::FoliageNoLimit => "Без предела",
            Fix::BrushesShowAll => "Показать блоки",
        }
    }

    fn action(&self) -> Action {
        match self {
            Fix::Show(id) => Action::Show { ids: Some(vec![*id]) },
            Fix::Layer(l) => Action::Layers { show: Some(vec![l.code().to_string()]), hide: None, only: None, only_mine: None },
            Fix::AllNotOnlyMine => Action::Layers { show: None, hide: None, only: None, only_mine: Some(false) },
            Fix::FoliageNoLimit => Action::View { foliage: None, foliage_distance: Some(0.0), snap: None, grid: None, angle_snap: None },
            Fix::BrushesShowAll => Action::Brush(BrushReq { op: "show_all".into(), ..Default::default() }),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Why {
    /// hidden, layer_off, only_mine, far_foliage, tool_brush, displacement, brush_hidden, ground
    pub code: &'static str,
    pub text: String,
    pub id: Option<u64>,
    pub fix: Option<Fix>,
}

impl Why {
    pub fn json(&self) -> Value {
        json!({"code": self.code, "text": self.text, "id": self.id, "fix": self.fix.as_ref().map(Fix::label)})
    }
}

#[derive(Resource, Default)]
pub struct Explain {
    pub note: Option<(Why, Instant, bool)>,
}

const CLICK_FOR: Duration = Duration::from_secs(8);

/// Nearest hit of a ray on the model or marker box of one entity, the way `editor::cast` tests it.
fn ent_hit(world: &World, id: u64, o: Vec3, d: Vec3, inv: Vec3) -> Option<f32> {
    let p = world.resource::<Ents>().pick.get(&id)?;
    let t0 = pick::slab(o, inv, p.lo, p.hi)?;
    match &p.model {
        Some(m) => world.resource::<crate::assets::Lib>().models.get(m).and_then(|rt| pick::ray_model(&rt.bvh, &p.world_from_local, o, d, 1e7)).map(|h: Hit| h.t),
        None => Some(t0),
    }
}

fn convex_ray(planes: &[([f64; 3], f64)], o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let (mut t0, mut t1) = (f64::MIN, f64::MAX);
    for (n, dist) in planes {
        let den = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        let num = dist - (n[0] * o[0] + n[1] * o[1] + n[2] * o[2]);
        if den.abs() < 1e-12 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = num / den;
        if den < 0.0 { t0 = t0.max(t) } else { t1 = t1.min(t) }
        if t0 > t1 {
            return None;
        }
    }
    (t1 >= 0.0 && planes.len() >= 4).then_some(t0.max(0.0))
}

/// Why the first thing on the ray is not what a click there selects; `None` when the click takes it,
/// or nothing is there.
pub fn why(world: &World, o: Vec3, d: Vec3) -> Option<Why> {
    let ed = world.get_resource::<Editor>()?;
    let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
    let none = HashSet::new();
    // what the click itself finds: a visible entity, else a brush not behind the ground
    let shown = crate::editor::cast(world, o, d, &none, true);
    let ground = ed.world_bvh.ray(o, d, 1e7).map(|h| h.t);
    if shown.as_ref().is_some_and(|h| h.id.is_some()) {
        let t = shown.as_ref().unwrap().t;
        return filtered_ent(world, o, d, inv, t);
    }
    let (os, ds) = (to_source(o), to_source(d));
    let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
    let brushes = world.get_resource::<Brushes>();
    let picked = brushes.and_then(|b| b.pick_ray(os, ds)).filter(|(_, t)| ground.is_none_or(|g| g as f64 + 1.0 >= *t));
    let front = picked.map(|(_, t)| t as f32).or(ground).unwrap_or(f32::MAX);
    if let Some(w) = filtered_ent(world, o, d, inv, front) {
        return Some(w);
    }
    if picked.is_some() {
        return None;
    }
    // a brush the click skips: hidden, all tool textures, a displacement
    let mut skipped: Option<(u64, f64, &'static str)> = None;
    if let Some(b) = brushes {
        for (id, i) in &b.info {
            let kind = if b.hidden.contains(id) {
                "brush_hidden"
            } else if i.geo.disp {
                "displacement"
            } else if i.geo.tools {
                "tool_brush"
            } else {
                continue;
            };
            let Some(t) = convex_ray(&i.geo.planes, os, ds) else { continue };
            if skipped.is_none_or(|s| t < s.1) {
                skipped = Some((*id, t, kind));
            }
        }
    }
    let g = ground?;
    // the map's own ground is taken by a click: nothing to explain
    if crate::modes::current(world).picks(crate::modes::Thing::Ground) && crate::groundsel::hit(world, o, d).is_some_and(|(_, t)| (t as f32 - g).abs() < 4.0) {
        return None;
    }
    // the displaced surface is not the brush's own box: a displacement within reach of the hit still counts
    if let Some((id, t, kind)) = skipped.filter(|s| (s.1 as f32) <= g + 2.0 || s.2 == "displacement" && (s.1 as f32 - g).abs() < 512.0) {
        let _ = t;
        let text = match kind {
            "brush_hidden" => format!("Блок {id} скрыт — его не выбрать"),
            "tool_brush" => format!("Блок {id} служебный (все стороны — текстуры tools/: clip, nodraw, небо) — его не выбрать"),
            _ if crate::wallpaint::is_sheet_solid(world, id) => WALL_PAINT.to_string(),
            _ => "Этот рельеф не земля карты, а часть другой вещи: так его не выбрать. Лепят его в «Земля».".to_string(),
        };
        let fix = (kind == "brush_hidden").then_some(Fix::BrushesShowAll);
        return Some(Why { code: kind, text, id: Some(id), fix });
    }
    if brushes.is_some_and(|b| b.info.values().any(|i| i.geo.disp)) {
        if skipped.is_some_and(|s| s.2 == "displacement" && crate::wallpaint::is_sheet_solid(world, s.0)) {
            return Some(Why { code: "displacement", text: WALL_PAINT.into(), id: None, fix: None });
        }
        return Some(Why { code: "displacement", text: "Этот рельеф не земля карты, а часть другой вещи: так его не выбрать. Лепят его в «Земля».".into(), id: None, fix: None });
    }
    Some(Why { code: "ground", text: "Геометрия карты без блока в этом редакторе: не выбирается".into(), id: None, fix: None })
}

/// A hidden or culled entity in front of `limit`.
fn filtered_ent(world: &World, o: Vec3, d: Vec3, inv: Vec3, limit: f32) -> Option<Why> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let view = world.resource::<ViewState>();
    let mut best: Option<(u64, f32)> = None;
    for id in view.hidden.iter().chain(view.culled.iter()) {
        if let Some(t) = ent_hit(world, *id, o, d, inv) {
            if t < limit && best.is_none_or(|b| t < b.1) {
                best = Some((*id, t));
            }
        }
    }
    let (id, _) = best?;
    let name = overlay::title(ed, world.get_resource::<crate::catalog::Catalog>().map(|c| &*c), id);
    if view.hidden.contains(&id) {
        return Some(Why { code: "hidden", text: format!("«{name}» скрыта — её не выбрать"), id: Some(id), fix: Some(Fix::Show(id)) });
    }
    let layer = ents.layer.get(&id).copied().unwrap_or(Layer::Other);
    if view.layers_off.contains(&layer) {
        return Some(Why { code: "layer_off", text: format!("«{name}»: слой «{}» выключен", layer.label()), id: Some(id), fix: Some(Fix::Layer(layer)) });
    }
    if view.only_mine && !ents.mine.contains(&id) {
        return Some(Why { code: "only_mine", text: format!("«{name}»: показаны только ваши правки, а эту вещь не меняли"), id: Some(id), fix: Some(Fix::AllNotOnlyMine) });
    }
    if layer.is_foliage() && view.foliage_distance > 0.0 {
        let m = view.foliage_distance / crate::tools::UNITS_PER_M;
        return Some(Why { code: "far_foliage", text: format!("«{name}» дальше предела листвы ({m:.0} м)"), id: Some(id), fix: Some(Fix::FoliageNoLimit) });
    }
    None
}

fn cursor_ray(world: &mut World) -> Option<(Vec2, Ray3d)> {
    let pos = world.resource::<crate::input::Pointer>().pos?;
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    Some((pos, cam.viewport_to_world(gt, pos).ok()?))
}

/// A click that selected nothing: say why, if something was there.
pub fn missed(world: &mut World, r: Ray3d) {
    let w = why(world, r.origin, *r.direction);
    let mut ex = world.resource_mut::<Explain>();
    ex.note = w.map(|w| (w, Instant::now(), true));
}

/// The cursor resting on something the click would skip.
pub fn hover(world: &mut World, mut rest: Local<Option<(Vec2, Instant, bool)>>) {
    if world.get_resource::<Editor>().is_none() {
        world.resource_mut::<Explain>().note = None;
        return;
    }
    let (tool_ok, over_ui) = {
        let u = world.resource::<UiState>();
        (matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate), u.over_ui)
    };
    if world.resource::<Explain>().note.as_ref().is_some_and(|(_, at, click)| *click && at.elapsed() > CLICK_FOR) {
        world.resource_mut::<Explain>().note = None;
    }
    let Some((p, r)) = cursor_ray(world).filter(|_| tool_ok && !over_ui) else {
        *rest = None;
        // a hover note speaks for the select tools: under another tool it would hide that tool's own hint
        // (over the interface it stays, so its button can be reached)
        let mut ex = world.resource_mut::<Explain>();
        if !tool_ok && ex.note.as_ref().is_some_and(|n| !n.2) {
            ex.note = None;
        }
        return;
    };
    match rest.as_mut() {
        Some((at, since, done)) if at.distance(p) < 3.0 => {
            if *done || since.elapsed() < Duration::from_millis(350) {
                return;
            }
            *done = true;
        }
        _ => {
            *rest = Some((p, Instant::now(), false));
            let mut ex = world.resource_mut::<Explain>();
            if ex.note.as_ref().is_some_and(|n| !n.2) {
                ex.note = None;
            }
            return;
        }
    }
    let w = why(world, r.origin, *r.direction);
    let mut ex = world.resource_mut::<Explain>();
    if ex.note.as_ref().is_some_and(|n| n.2) {
        return;
    }
    ex.note = w.map(|w| (w, Instant::now(), false));
}

/// The note in the status line's right group, which is drawn even while a job runs.
pub fn status(ui: &mut egui::Ui, icons: &IconSet, ex: &Explain, actions: &mut Actions) {
    let Some((w, _, click)) = &ex.note else { return };
    // the status line's right group runs right to left: button, text, then the lock
    if let Some(f) = &w.fix {
        let b = ui.small_button(f.label());
        theme::mark(ui.ctx(), "explain:fix", b.rect);
        if b.clicked() {
            actions.push(f.action());
        }
    }
    let text = egui::RichText::new(&w.text).size(12.5).color(if *click { theme::TEXT } else { theme::TEXT_DIM });
    let l = ui.add(egui::Label::new(text).truncate());
    theme::mark(ui.ctx(), "explain", l.rect);
    let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
    crate::icons::paint(ui.painter(), r, Icon::Locked, if *click { theme::ACCENT } else { theme::TEXT_DIM }, icons);
}

/// `explain` over the control port: the note on screen, or why the thing at a window point is skipped.
pub fn cmd(world: &mut World, at: Option<[f32; 2]>) -> Result<Value, String> {
    let Some([x, y]) = at else {
        return Ok(json!({"note": world.resource::<Explain>().note.as_ref().map(|(w, _, click)| json!({"why": w.json(), "after_click": click}))}));
    };
    world.get_resource::<Editor>().ok_or("no map is open")?;
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let (cam, gt) = q.single(world).map_err(|e| e.to_string())?;
    let r = cam.viewport_to_world(gt, Vec2::new(x, y)).map_err(|e| e.to_string())?;
    Ok(json!({"at": [x, y], "why": why(world, r.origin, *r.direction).map(|w| w.json())}))
}
