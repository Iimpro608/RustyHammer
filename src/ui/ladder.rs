//! The «Приставная лестница» tool: a press on a wall at the bottom and a drag up give the climb; a click on a
//! ladder model fits the climb to it. The release puts the ladder down (`mech` op `ladder`).

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, theme};
use crate::actions::{Action, Actions, ToolReq};
use crate::brushes::Brushes;
use crate::editor::{Editor, ViewState};
use crate::ladder::{self, Plan, V3};
use crate::mech::MechReq;
use crate::scene::to_source;

#[derive(Default)]
pub struct LadderUi {
    pub drag: Option<Drag>,
    pub last: Option<String>,
    /// The selected ladder's problems, worked out with the blocks.
    pub warns: Option<(u64, Vec<String>)>,
}

impl LadderUi {
    /// The ladder being dragged out goes.
    pub fn drop_held(&mut self) {
        self.drag = None;
        self.warns = None;
    }
}
#[derive(Clone)]
pub struct Drag {
    /// Where the wall was pressed, its normal and its top.
    a: V3,
    n: V3,
    wall_top: f64,
    pub plan: Option<Plan>,
}

fn src(v: Vec3) -> V3 {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A ladder model under the pointer nearer than any block: its climb, fitted. Its box counts, not its mesh:
/// a ray between two rungs still means that ladder.
fn model_fit(world: &World, r: Ray3d, block_t: Option<f64>) -> Option<(V3, f64, V3)> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<crate::editor::Ents>();
    let view = world.resource::<ViewState>();
    let d = *r.direction;
    let inv = Vec3::new(1.0 / d.x, 1.0 / d.y, 1.0 / d.z);
    let (id, model) = ents
        .pick
        .iter()
        .filter(|(id, _)| !view.hidden.contains(id) && !view.culled.contains(id))
        .filter_map(|(id, p)| {
            let m = p.model.as_ref()?.to_ascii_lowercase();
            m.contains("ladder").then_some(())?;
            crate::pick::slab(r.origin, inv, p.lo, p.hi).map(|t| (t, *id, m))
        })
        .filter(|(t, _, _)| block_t.is_none_or(|b| (*t as f64) < b))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id, m)| (id, m))?;
    let e = ed.doc.get(id)?;
    let lib = world.get_resource::<crate::assets::Lib>()?;
    let (lo, hi) = crate::build::leaf::model_box(&lib.vfs, &crate::vfs::normalize(&model))?;
    let o = e.vec3("origin")?;
    let yaw = e.vec3("angles").map_or(0.0, |a| a[1] as f64);
    Some(ladder::fit_model(lo, hi, [o[0] as f64, o[1] as f64, o[2] as f64], yaw, src(r.origin)))
}

fn start(world: &mut World, r: Ray3d) {
    let (o, d) = (src(r.origin), src(*r.direction));
    let found = {
        let (Some(b), Some(ed)) = (world.get_resource::<Brushes>(), world.get_resource::<Editor>()) else { return };
        b.pick_ray(o, d).map(|(id, t)| {
            let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
            let i = &b.info[&id];
            // the plane the ray went in through
            let n = i.geo.planes.iter().filter(|(n, _)| dot(*n, d) < 0.0).min_by(|x, y| (dot(x.0, p) - x.1).abs().total_cmp(&(dot(y.0, p) - y.1).abs())).map(|x| x.0);
            let _ = ed;
            (t, p, n, i.geo.hi[2])
        })
    };
    if let Some((a, top, n)) = model_fit(world, r, found.map(|f| f.0)) {
        world.resource_mut::<Actions>().push(Action::Mech(MechReq::Ladder { a, top, normal: n }));
        world.resource_mut::<UiState>().ladder.last = None;
        return;
    }
    let mut u = world.resource_mut::<UiState>();
    match found {
        Some((_, p, Some(n), top)) if ladder::level(n).is_some() => {
            u.ladder.drag = Some(Drag { a: p, n: ladder::level(n).unwrap(), wall_top: top, plan: None });
            u.ladder.last = None;
        }
        Some(_) => u.ladder.last = Some("Лестницу ставят к отвесной стене: зажмите {mouse:left} у низа стены и тяните вверх".into()),
        None => u.ladder.last = Some("Наведите на стену или на модель лестницы".into()),
    }
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if super::flyhold::cancels(world) && world.resource::<UiState>().ladder.drag.is_some() {
        world.resource_mut::<UiState>().ladder.drag = None;
        return;
    }
    let Some((_, r)) = ray else { return };
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        start(world, r);
    }
    let Some(mut drag) = world.resource::<UiState>().ladder.drag.clone() else { return };
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    let (o, d) = (src(r.origin), src(*r.direction));
    // where the pointer meets the wall's plane, even above its top
    let dn = dot(drag.n, d);
    if dn.abs() > 1e-6 {
        let t = (dot(drag.n, drag.a) - dot(drag.n, o)) / dn;
        if t > 0.0 {
            let z = o[2] + d[2] * t;
            let mut z = (z / step).round() * step;
            // the top of the wall pulls: a ladder up a wall ends on it
            if (z - drag.wall_top).abs() < step.max(12.0) * 0.75 {
                z = drag.wall_top;
            }
            let (lo, hi) = (z.min(drag.a[2]), z.max(drag.a[2]));
            let b = world.resource::<Brushes>();
            drag.plan = Some(ladder::plan(b, [drag.a[0], drag.a[1], lo], hi, drag.n));
        }
    }
    if buttons.just_released(MouseButton::Left) {
        world.resource_mut::<UiState>().ladder.drag = None;
        match &drag.plan {
            Some(p) if p.refuse.is_none() => {
                let req = MechReq::Ladder { a: [drag.a[0], drag.a[1], p.p0[2].min(drag.a[2])], top: p.p1[2], normal: drag.n };
                world.resource_mut::<Actions>().push(Action::Mech(req));
            }
            Some(p) => world.resource_mut::<UiState>().ladder.last = p.refuse.clone().map(|r| format!("Лестница не поставлена: {r}")),
            None => world.resource_mut::<UiState>().ladder.last = Some("Зажмите {mouse:left} у низа стены и тяните вверх".into()),
        }
        return;
    }
    world.resource_mut::<UiState>().ladder.drag = Some(drag);
}

/// The ladder being dragged, drawn as it will be climbed.
pub fn draw(mut g: Gizmos<crate::mech::MechGizmos>, mut u: ResMut<UiState>) {
    if u.tool != Tool::Ladder {
        if u.ladder.drag.is_some() {
            u.ladder.drag = None;
        }
        return;
    }
    let Some(p) = u.ladder.drag.as_ref().and_then(|d| d.plan.as_ref()) else { return };
    let col = if p.refuse.is_some() {
        Color::srgb(1.0, 0.35, 0.3)
    } else if p.warns.is_empty() {
        Color::srgb(0.45, 0.95, 0.55)
    } else {
        Color::srgb(1.0, 0.55, 0.2)
    };
    let downs: Vec<V3> = std::iter::once(p.down).chain(p.up).collect();
    ladder::draw_one(&mut g, p.p0, p.p1, p.n, &downs, col);
}

fn metres(u: f64) -> String {
    format!("{:.1}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The height by the pointer while dragging, and the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if u.tool != Tool::Ladder {
        return;
    }
    let plan = u.ladder.drag.as_ref().and_then(|d| d.plan.as_ref());
    if actions.ui_report.is_object() {
        actions.ui_report["ladder"] = serde_json::json!({
            "dragging": u.ladder.drag.is_some(), "last": u.ladder.last,
            "plan": plan.map(|p| serde_json::json!({"point0": p.p0, "point1": p.p1, "up": p.up, "warns": p.warns, "refuse": p.refuse})),
        });
    }
    if u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let zoom = u.zoom.max(0.1);
    let (text, warn) = match plan {
        Some(p) => {
            let h = p.p1[2] - p.p0[2];
            let mut t = format!("Лестница · {} м · {h:.0} ед.", metres(h));
            let warn = p.refuse.is_some() || !p.warns.is_empty();
            for w in p.refuse.iter().chain(p.warns.iter()) {
                t.push('\n');
                t.push_str(w);
            }
            (t, warn)
        }
        None => ("Лестница: зажмите {mouse:left} у низа стены и тяните вверх".to_string(), false),
    };
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("ladder_hint")));
    let g = painter.layout(crate::cmds::fill(&text), egui::FontId::proportional(13.0), if warn { theme::WARN } else { theme::TEXT }, 360.0_f32.min(theme::hint_wrap()));
    let at = theme::beside_cursor(egui::pos2(c.x / zoom, c.y / zoom), g.size() + egui::vec2(10.0, 10.0), egui::vec2(13.0, 15.0)) + egui::vec2(5.0, 5.0);
    let r = egui::Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(190));
    painter.galley(at, g, theme::TEXT);
    theme::mark(ctx, "ladder:hint", r);
}

/// What a ladder is, said once on the tool's card and on a ladder's own card.
pub const WHAT: &str = "В игре лестница не видна: это путь, по которому лезут. Игрок подходит и лезет вверх (W) или нажимает E, глядя на неё; наверху сам сходит на пол. Чтобы её было видно, поставьте у стены модель лестницы и нажмите {mouse:left} по ней этим инструментом — путь подгонится под неё.";

pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    use super::prop;
    prop::title(ui, "Приставная лестница");
    prop::note(ui, "Зажмите {mouse:left} у самого низа стены и тяните вверх, до верха стены или площадки. Зелёная линия — путь игрока, розовые кольца — где он сходит. Ctrl — без сетки, {mouse:right} — отменить, Esc — хватит.");
    prop::section(ui, "Как она работает");
    prop::note(ui, WHAT);
    if let Some(e) = &u.ladder.last {
        prop::warn(ui, e.as_str());
    }
    prop::buttons(ui, |ui| {
        let b = ui.button("Готово");
        theme::mark(ui.ctx(), "ladder:done", b.rect);
        if b.clicked() {
            actions.tool_req = Some(ToolReq::Select);
        }
    });
}

/// The card of a ladder on the map.
pub fn card(ui: &mut egui::Ui, u: &UiState, actions: &mut Actions, ed: &Editor, id: u64) {
    let Some(e) = ed.doc.get(id) else { return };
    let z = |k: &str| e.get(k).and_then(|v| v.split_whitespace().nth(2)).and_then(|v| v.parse::<f64>().ok());
    theme::rule(ui);
    theme::section(ui, "Приставная лестница");
    if let (Some(a), Some(b)) = (z("point0"), z("point1")) {
        ui.label(format!("Высота {} м ({:.0} ед.)", metres((b - a).abs()), (b - a).abs()));
    }
    ui.label(theme::faint(crate::cmds::fill(WHAT)));
    match u.ladder.warns.as_ref().filter(|w| w.0 == id) {
        Some((_, w)) if !w.is_empty() => {
            for w in w {
                let r = ui.label(egui::RichText::new(w).color(theme::WARN));
                theme::mark(ui.ctx(), "ladder:warn", r.rect);
            }
        }
        Some(_) => {
            let r = ui.label(theme::faint("Проверено: путь свободен, наверху есть пол."));
            theme::mark(ui.ctx(), "ladder:ok", r.rect);
        }
        None => {}
    }
    let r = ui.button("Убрать лестницу").on_hover_text(crate::cmds::fill("Вместе с местами, где с неё сходят; {key:edit.undo} вернёт"));
    theme::mark(ui.ctx(), "ladder:remove", r.rect);
    if r.clicked() {
        actions.push(Action::Delete { ids: Some(vec![id]) });
    }
}
