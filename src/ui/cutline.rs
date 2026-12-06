//! «Отрезать по линии» (the «Резать» tool) and «Срезать угол».
//!
//! A cut: a click on a face of the block starts the line, a second click (or the end of a drag) ends it. The
//! plane through the line stands square to that face; dragging up or down then tilts it about the line. Both
//! halves are drawn apart in two colours over the block: Enter or the card keeps both, a click on a half
//! throws that half away. All selected blocks the plane crosses are cut, as one undo step.
//!
//! A corner: the edge of the selected block nearest the pointer lights up; a press on it and a drag across
//! the face sets how far back it is cut, letting go does it. The card chooses flat or rounded.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::shapecut::{Face, face_hit, on_plane, ray_into, screen_of, snap, src};
use super::{Tool, UiState, prop, theme};
use crate::actions::{Action, Actions, ToolReq};
use crate::brush::V3;
use crate::brushes::{BrushReq, BrushSel, Brushes};
use crate::build::geom::V2;
use crate::editor::{Editor, ViewState};
use crate::freecut::{self, CutPlane};
use crate::icons::Icon;
use crate::scene::to_bevy;

/// A press that moves further than this (screen points) is a drag.
const DRAG_PX: f32 = 6.0;
/// Tilt per screen point dragged, degrees.
const TILT_PER_PX: f64 = 0.4;
/// Tilt step on the grid, degrees.
const TILT_STEP: f64 = 15.0;
/// How close to an edge (screen points) the pointer takes it.
const EDGE_PX: f32 = 28.0;
/// Halves drawn this far apart, Source units, so the cut shows between them.
const APART: f64 = 2.0;

pub const LEFT_COL: Color = Color::srgb(0.35, 0.85, 1.0);
pub const RIGHT_COL: Color = Color::srgb(1.0, 0.65, 0.25);
const GONE_COL: Color = Color::srgb(1.0, 0.25, 0.25);
pub const LEFT_EGUI: egui::Color32 = egui::Color32::from_rgb(90, 215, 255);
pub const RIGHT_EGUI: egui::Color32 = egui::Color32::from_rgb(255, 165, 64);

/// Lines drawn over the blocks they belong to.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct OverBlocks;

#[derive(Clone, Copy)]
struct Press {
    at: Vec2,
    tilt: f64,
    stage: u8,
    /// The view at the press: flown or turned meanwhile, the pointer has moved over the face though it
    /// stands still in the window.
    view: Option<Transform>,
}

/// One block the plane crosses: its two halves and their edges.
pub struct Halves {
    pub id: u64,
    /// Length of the block's text it was made from: a change to the block makes it stale.
    len: usize,
    pub left: String,
    pub right: String,
    left_lines: Vec<(V3, V3)>,
    right_lines: Vec<(V3, V3)>,
}

#[derive(Default)]
pub struct CutUi {
    pub face: Option<Face>,
    pub a: Option<V2>,
    pub b: Option<V2>,
    pub pointer: Option<V2>,
    pub tilt: f64,
    press: Option<Press>,
    pub tilting: bool,
    pub preview: Vec<Halves>,
    /// Blocks selected that the plane does not cross.
    pub missed: usize,
    /// The half under the pointer: Some(true) the left (blue) one.
    pub over: Option<bool>,
    pub why: Option<String>,
    pub last: Option<String>,
    pub enter: bool,
    pub dirty: bool,
    /// The blocks the preview was made for.
    pub ids: Vec<u64>,
}

impl CutUi {
    /// The line drawn so far, its press and preview go; the last message stays.
    pub fn drop_held(&mut self) {
        let last = self.last.take();
        *self = CutUi { last, ..Default::default() };
    }

    /// The left button is down on the line.
    pub fn held(&self) -> bool {
        self.press.is_some() && self.a.is_some()
    }

    pub fn busy(&self) -> bool {
        self.a.is_some()
    }

    pub fn reset(&mut self) {
        let last = self.last.take();
        *self = CutUi { last, ..Default::default() };
    }

    pub fn stage(&self) -> u8 {
        match (self.a, self.b) {
            (None, _) => 0,
            (Some(_), None) => 1,
            _ => 2,
        }
    }

    fn ends(&self) -> Option<(V3, V3, V3)> {
        let (f, a, b) = (self.face.as_ref()?, self.a?, self.b?);
        Some((f.plane.at(a, f.plane.w), f.plane.at(b, f.plane.w), f.plane.n))
    }

    pub fn plane(&self) -> Option<CutPlane> {
        let (a, b, n) = self.ends()?;
        freecut::line_plane(a, b, n, self.tilt)
    }
}

fn edges_of(text: &str) -> Vec<(V3, V3)> {
    freecut::edge_list(text)
}

fn selected(world: &World) -> Vec<u64> {
    world.get_resource::<BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default()
}

/// The blocks a cut would go through: the selected ones, or the one whose face the line is on.
fn targets(world: &World) -> Vec<u64> {
    let mut ids = selected(world);
    if ids.is_empty() {
        ids.extend(world.resource::<UiState>().cutl.face.as_ref().map(|f| f.brush));
    }
    ids
}

/// The halves of every selected block for the line as it stands.
fn refresh(world: &mut World) {
    let pl = world.resource::<UiState>().cutl.plane();
    let ids = targets(world);
    world.resource_mut::<UiState>().cutl.ids = ids.clone();
    let mut out = Vec::new();
    let mut missed = 0;
    let mut why = None;
    if let Some(w) = crate::shape::by_points(world.resource::<Editor>(), ids.iter().copied()) {
        why = Some(w.to_string());
    } else if let Some(pl) = pl {
        let ed = world.resource::<Editor>();
        let mut n = 1_000_000_000u64;
        for id in ids {
            let Some(text) = ed.doc.solid(id) else { continue };
            match freecut::split(text, &pl, &mut || {
                n += 1;
                n
            }) {
                Ok((Some(l), Some(r))) => {
                    if why.is_none() {
                        why = freecut::fault(&l).or(freecut::fault(&r)).map(|w| format!("Так не выйдет: {w}"));
                    }
                    out.push(Halves { id, len: text.len(), left_lines: edges_of(&l), right_lines: edges_of(&r), left: l, right: r });
                }
                Ok(_) => missed += 1,
                Err(e) => why = Some(format!("Так не выйдет: {e}")),
            }
        }
        if out.is_empty() && why.is_none() {
            why = Some("Линия не проходит через выбранный блок — проведите её поперёк".into());
        }
    } else {
        why = Some("Линия короче клетки — проведите длиннее".into());
    }
    let mut u = world.resource_mut::<UiState>();
    u.cutl.preview = out;
    u.cutl.missed = missed;
    u.cutl.why = why;
    u.cutl.dirty = false;
}

/// The cut done with `keep` ("both", "left", "right").
pub fn apply(world: &mut World, keep: &str) {
    let (ends, tilt, ids) = {
        let u = world.resource::<UiState>();
        (u.cutl.ends(), u.cutl.tilt, u.cutl.preview.iter().map(|h| h.id).collect::<Vec<_>>())
    };
    let Some((a, b, n)) = ends else { return };
    if ids.is_empty() {
        return;
    }
    world.resource_mut::<Actions>().push(Action::Brush(BrushReq { op: "clip".into(), lo: Some(a), hi: Some(b), normal: Some(n), deg: Some(tilt), keep: Some(keep.into()), ids: Some(ids), ..Default::default() }));
    world.resource_mut::<UiState>().cutl.reset();
}

/// The face under the pointer, of a selected block; a block that is not selected is selected first.
fn pick_face(world: &mut World, o: V3, d: V3) -> Option<Result<(Face, V3), &'static str>> {
    if let Some(h) = face_hit(world, o, d) {
        return Some(h);
    }
    let (id, _) = world.resource::<Brushes>().pick_ray(o, d)?;
    crate::brushes::select(world, vec![id], false, Some(id), None);
    face_hit(world, o, d)
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if super::flyhold::cancels(world) && world.resource::<UiState>().cutl.busy() {
        world.resource_mut::<UiState>().cutl.reset();
        return;
    }
    // the block went away under the line (deleted, undone): nothing left to cut
    let gone = world.resource::<UiState>().cutl.face.as_ref().map(|f| f.brush).is_some_and(|b| world.resource::<Editor>().doc.solid(b).is_none());
    if gone {
        world.resource_mut::<UiState>().cutl.reset();
    }
    if std::mem::take(&mut world.resource_mut::<UiState>().cutl.enter) && world.resource::<UiState>().cutl.stage() == 2 {
        apply(world, "both");
        return;
    }
    let Some((screen, r)) = ray else { return };
    let (o, d) = (src(r.origin), src(*r.direction));
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    let stage = world.resource::<UiState>().cutl.stage();
    let face = world.resource::<UiState>().cutl.face.clone();
    let here = match &face {
        Some(f) => on_plane(f, o, d).map(|q| snap(q, step)),
        None => match face_hit(world, o, d) {
            Some(Ok((f, p))) => Some(snap(f.plane.uv(p), step)),
            _ => None,
        },
    };
    // looked away from the face with the button held: the line keeps the last point on it
    let here = here.or_else(|| world.resource::<UiState>().cutl.held().then(|| world.resource::<UiState>().cutl.pointer).flatten());
    world.resource_mut::<UiState>().cutl.pointer = here;
    // which half the pointer is over
    if stage == 2 {
        let over = {
            let u = world.resource::<UiState>();
            let mut best: Option<(f64, bool)> = None;
            for h in &u.cutl.preview {
                for (t, left) in [(&h.left, true), (&h.right, false)] {
                    if let Some(at) = ray_into(t, o, d) {
                        if best.is_none_or(|b| at < b.0) {
                            best = Some((at, left));
                        }
                    }
                }
            }
            best.map(|b| b.1)
        };
        world.resource_mut::<UiState>().cutl.over = over;
    }
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        let tilt = world.resource::<UiState>().cutl.tilt;
        let view = super::flyhold::view(world);
        world.resource_mut::<UiState>().cutl.press = Some(Press { at: screen, tilt, stage, view });
        match stage {
            0 => match pick_face(world, o, d) {
                Some(Ok((f, p))) => {
                    let q = snap(f.plane.uv(p), step);
                    let mut u = world.resource_mut::<UiState>();
                    u.cutl.reset();
                    u.cutl.press = Some(Press { at: screen, tilt: 0.0, stage: 0, view });
                    u.cutl.face = Some(f);
                    u.cutl.a = Some(q);
                    u.cutl.pointer = Some(q);
                    u.cutl.last = None;
                }
                Some(Err(e)) => world.resource_mut::<UiState>().cutl.last = Some(e.into()),
                None => world.resource_mut::<UiState>().cutl.last = Some("Начните линию: {mouse:left} по грани блока".into()),
            },
            1 => {
                let mut u = world.resource_mut::<UiState>();
                if let (Some(a), Some(q)) = (u.cutl.a, here) {
                    if (a[0] - q[0]).hypot(a[1] - q[1]) >= 1.0 {
                        u.cutl.b = Some(q);
                        u.cutl.dirty = true;
                    }
                }
            }
            _ => {}
        }
    }
    let press = world.resource::<UiState>().cutl.press;
    // the pointer runs in window pixels, the distances above are interface points
    let zoom = world.resource::<UiState>().zoom.max(0.1);
    let flown = press.is_some_and(|p| p.stage == 0 && super::flyhold::moved(world, p.view));
    let moved = press.is_some_and(|p| p.at.distance(screen) / zoom > DRAG_PX) || flown;
    if buttons.pressed(MouseButton::Left) && moved {
        if let Some(p) = press.filter(|p| p.stage == 2) {
            let raw = p.tilt + ((p.at.y - screen.y) / zoom) as f64 * TILT_PER_PX;
            let t = if ctrl { raw.round() } else { (raw / TILT_STEP).round() * TILT_STEP }.clamp(-freecut::MAX_TILT, freecut::MAX_TILT);
            let mut u = world.resource_mut::<UiState>();
            u.cutl.tilting = true;
            if t != u.cutl.tilt {
                u.cutl.tilt = t;
                u.cutl.dirty = true;
            }
        }
    }
    if buttons.just_released(MouseButton::Left) {
        let p = world.resource_mut::<UiState>().cutl.press.take();
        let tilting = std::mem::replace(&mut world.resource_mut::<UiState>().cutl.tilting, false);
        match p.map(|p| p.stage) {
            // a drag across the face draws the whole line
            Some(0) if moved => {
                let mut u = world.resource_mut::<UiState>();
                if let (Some(a), Some(q)) = (u.cutl.a, here) {
                    if (a[0] - q[0]).hypot(a[1] - q[1]) >= 1.0 {
                        u.cutl.b = Some(q);
                        u.cutl.dirty = true;
                    }
                }
            }
            // a press that only looked round (the view turned, flew or came nearer) throws nothing away
            Some(2) if !tilting && !over_ui && !p.is_some_and(|p| super::flyhold::moved(world, p.view)) => {
                let over = world.resource::<UiState>().cutl.over;
                match over {
                    Some(left) => apply(world, if left { "right" } else { "left" }),
                    None => world.resource_mut::<UiState>().cutl.last = Some("{mouse:left} по одной из частей — она уйдёт. Enter — оставить обе".into()),
                }
                return;
            }
            _ => {}
        }
    }
    if world.resource::<UiState>().cutl.dirty {
        refresh(world);
    }
}

fn v3(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

/// The line, the two halves apart in their colours, the half a click would throw away in red.
pub fn draw(mut g: Gizmos<OverBlocks>, mut u: ResMut<UiState>) {
    if u.tool != Tool::Clip && u.cutl.busy() {
        u.cutl.reset();
    }
    if u.tool != Tool::Bevel && (u.bevel.busy() || u.bevel.edge.is_some() || u.bevel.hover.is_some()) {
        u.bevel.cancel();
    }
    if u.tool == Tool::Bevel {
        draw_bevel(&mut g, &u.bevel);
        return;
    }
    if u.tool != Tool::Clip {
        return;
    }
    let s = &u.cutl;
    let Some(f) = &s.face else { return };
    let at = |q: V2| v3(f.plane.at(q, f.plane.w + 0.5));
    let yellow = Color::srgb(1.0, 0.9, 0.3);
    if let Some(a) = s.a {
        g.sphere(Isometry3d::from_translation(at(a)), 2.0, yellow);
        if let Some(e) = s.b.or(s.pointer) {
            g.line(at(a), at(e), yellow);
            g.sphere(Isometry3d::from_translation(at(e)), 2.0, yellow);
        }
    }
    let Some(pl) = s.plane().filter(|_| s.b.is_some()) else { return };
    for h in &s.preview {
        for (lines, left) in [(&h.left_lines, true), (&h.right_lines, false)] {
            let gone = s.over.is_some_and(|o| o == left);
            let col = if gone { GONE_COL } else if left { LEFT_COL } else { RIGHT_COL };
            let off = if left { APART } else { -APART };
            let shift = |p: V3| [p[0] + pl.n[0] * off, p[1] + pl.n[1] * off, p[2] + pl.n[2] * off];
            for (a, b) in lines {
                g.line(v3(shift(*a)), v3(shift(*b)), col);
            }
        }
    }
}

fn metres(u: f64) -> String {
    format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The words by the pointer, and the tools' state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if !matches!(u.tool, Tool::Clip | Tool::Bevel) {
        return;
    }
    // the cut line's length, slope and direction: to the pointer while its end is chosen, then the line put down
    let words = {
        let s = &u.cutl;
        s.face.as_ref().and_then(|f| {
            let at = |q: V2| f.plane.at(q, f.plane.w);
            Some(super::linelabel::words(at(s.a?), at(s.b.or(s.pointer)?), None))
        })
    };
    if actions.ui_report.is_object() {
        let s = &u.cutl;
        actions.ui_report["cutline"] = serde_json::json!({
            "words": words,
            "stage": s.stage(), "brush": s.face.as_ref().map(|f| f.brush), "normal": s.face.as_ref().map(|f| f.plane.n),
            "a": s.ends().map(|e| e.0).or_else(|| s.face.as_ref().zip(s.a).map(|(f, a)| f.plane.at(a, f.plane.w))),
            "b": s.ends().map(|e| e.1), "tilt": s.tilt, "pieces": s.preview.len(), "ids": s.preview.iter().map(|h| h.id).collect::<Vec<_>>(), "missed": s.missed,
            "over": s.over.map(|l| if l { "left" } else { "right" }), "why": s.why, "last": s.last,
        });
        let b = &u.bevel;
        actions.ui_report["bevel"] = serde_json::json!({
            "round": b.round, "segs": b.segs, "edge": b.edge.map(|e| [e.1, e.2]), "brush": b.edge.map(|e| e.0), "hover": b.hover.map(|e| [e.1, e.2]),
            "size": b.size, "dragging": b.drag.is_some(), "preview": b.preview.is_some(), "why": b.why, "last": b.last,
        });
    }
    if u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let (text, warn) = if u.tool == Tool::Clip {
        let s = &u.cutl;
        let base = match s.stage() {
            0 => "{mouse:left} на грани блока — начало линии".to_string(),
            1 => format!("{{mouse:left}} — конец линии\n{}\nCtrl — без сетки, {{mouse:right}} — заново", words.clone().unwrap_or_default()),
            _ => {
                let what = match s.over {
                    Some(true) => "\n{mouse:left} — убрать голубую часть",
                    Some(false) => "\n{mouse:left} — убрать оранжевую часть",
                    None => "\n{mouse:left} по части — убрать её",
                };
                format!("Линия: {}\nНаклон {:.0}° — тяните вверх или вниз, чтобы наклонить{what}\nEnter — разрезать и оставить обе", words.clone().unwrap_or_default().replace('\n', " · "), s.tilt)
            }
        };
        match s.why.as_ref().or(s.last.as_ref()) {
            Some(w) => (format!("{base}\n{w}"), s.why.is_some()),
            None => (base, false),
        }
    } else {
        let b = &u.bevel;
        let base = match (&b.edge, &b.drag) {
            (_, Some(_)) => format!("{} {} м ({:.0} ед.) — отпустите, чтобы срезать\nCtrl — без сетки", if b.round { "Скругление" } else { "Срез" }, metres(b.size), b.size),
            (Some(_), None) => "{mouse:drag} от ребра поперёк грани — на сколько срезать".to_string(),
            (None, None) => "Наведите на ребро выбранного блока".to_string(),
        };
        match b.why.as_ref().or(b.last.as_ref()) {
            Some(w) => (format!("{base}\n{w}"), b.why.is_some()),
            None => (base, false),
        }
    };
    let zoom = u.zoom.max(0.1);
    theme::cursor_hint(ctx, "cutline_hint", egui::pos2(c.x / zoom, c.y / zoom), crate::cmds::fill(&text), if warn { theme::WARN } else { theme::TEXT }, "cutline:hint");
}

/// The «Резать» card.
pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    use super::cutout::taken;
    prop::title(ui, "Отрезать по линии");
    let stage = u.cutl.stage();
    let steps = [
        "1. Поставьте начало линии: {mouse:left} на любой грани блока.",
        "2. Поставьте конец линии так же. Разрез пойдёт по ней прямо вглубь блока.",
        "3. Ведите мышь вверх или вниз — наклонить. Потом оставьте обе части или нажмите {mouse:left} по той, что не нужна.",
    ];
    for (k, s) in steps.iter().enumerate() {
        let s = crate::cmds::fill(s);
        let t = if k as u8 == stage { egui::RichText::new(s).color(theme::ACCENT) } else { theme::faint(s) };
        ui.add(egui::Label::new(t).wrap());
    }
    prop::row(ui, "Наклон", "Насколько разрез отклонён от прямого. Тяните мышью вверх-вниз по карте, шаг 15°, с Ctrl — по градусу", |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut t = u.cutl.tilt;
            let r = ui.add_sized([64.0, 24.0], egui::DragValue::new(&mut t).range(-freecut::MAX_TILT..=freecut::MAX_TILT).speed(1.0).max_decimals(0).suffix("°"));
            theme::mark(ui.ctx(), "cutl:tilt", r.rect);
            for (txt, key, d) in [("−15°", "minus", -TILT_STEP), ("+15°", "plus", TILT_STEP), ("прямо", "zero", f64::NAN)] {
                let b = ui.small_button(txt);
                theme::mark(ui.ctx(), format!("cutl:tilt:{key}"), b.rect);
                if taken(&b) {
                    t = if d.is_nan() { 0.0 } else { (t + d).clamp(-freecut::MAX_TILT, freecut::MAX_TILT) };
                }
            }
            if t != u.cutl.tilt {
                u.cutl.tilt = t;
                u.cutl.dirty = true;
            }
        });
    });
    if stage == 2 {
        prop::section(ui, "Что оставить");
        let n = u.cutl.preview.len();
        ui.add_enabled_ui(n > 0, |ui| {
            let b = theme::chip(ui, &u.icons, Some(Icon::ToolClip), "Разрезать — оставить обе части", None, false).on_hover_text("Блок станет двумя блоками. То же — Enter");
            theme::mark(ui.ctx(), "cutl:both", b.rect);
            if taken(&b) {
                u.cutl.enter = true;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                for (keep, txt, col) in [("left", "Оставить голубую", LEFT_EGUI), ("right", "Оставить оранжевую", RIGHT_EGUI)] {
                    let b = ui.button(egui::RichText::new(txt).color(col)).on_hover_text(crate::cmds::fill("Другая часть уйдёт. То же — {mouse:left} по ней на карте"));
                    theme::mark(ui.ctx(), format!("cutl:keep:{keep}"), b.rect);
                    if taken(&b) {
                        u.cutl_keep = Some(keep);
                    }
                }
            });
        });
        if n > 0 {
            let more = if u.cutl.missed > 0 { format!(" Через {} выбранных блоков линия не прошла — они не изменятся.", u.cutl.missed) } else { String::new() };
            prop::note(ui, format!("Разрезается блоков: {n}.{more} {{key:edit.undo}} вернёт как было."));
        }
    }
    if let Some(e) = u.cutl.why.as_ref().or(u.cutl.last.as_ref()) {
        ui.add(egui::Label::new(egui::RichText::new(crate::cmds::fill(e)).color(theme::WARN)).wrap());
    }
    ui.horizontal(|ui| {
        if u.cutl.busy() {
            let r = ui.button("Заново");
            theme::mark(ui.ctx(), "cutl:again", r.rect);
            if taken(&r) {
                u.cutl.reset();
            }
        }
        let b = ui.button("Готово");
        theme::mark(ui.ctx(), "cutl:done", b.rect);
        if b.clicked() {
            actions.tool_req = Some(ToolReq::Select);
        }
    });
}

// ---------------------------------------------------------------------------------------------- corner

#[derive(Clone)]
pub struct BevelUi {
    pub round: bool,
    /// Faces of a rounded edge: 0 picks them from the size.
    pub segs: u32,
    /// The edge under the pointer, and the one picked (pressed on), by brush and both ends.
    pub hover: Option<(u64, V3, V3)>,
    pub edge: Option<(u64, V3, V3)>,
    /// The drag: the plane of the face it runs across and where it started.
    drag: Option<(Face, V3)>,
    pub size: f64,
    /// The size typed on the card for the edge last picked.
    pub typed: f64,
    pub preview: Option<Vec<(V3, V3)>>,
    pub why: Option<String>,
    pub last: Option<String>,
    pub go: bool,
}

impl Default for BevelUi {
    fn default() -> Self {
        BevelUi { round: false, segs: 0, hover: None, edge: None, drag: None, size: 0.0, typed: 16.0, preview: None, why: None, last: None, go: false }
    }
}

impl BevelUi {
    /// The edge picked and its drag and preview go; round, segments and size stay.
    pub fn drop_held(&mut self) {
        self.hover = None;
        self.edge = None;
        self.drag = None;
        self.preview = None;
        self.why = None;
        self.go = false;
    }
    pub fn busy(&self) -> bool {
        self.drag.is_some()
    }

    pub fn drag_off(&mut self) {
        self.drag = None;
        self.preview = None;
    }

    /// The picked edge and its drag let go; the choices on the card stay.
    pub fn cancel(&mut self) {
        *self = BevelUi { round: self.round, segs: self.segs, typed: self.typed, ..Default::default() };
    }

    /// Faces of the cut: one when flat; when rounded, as many as keep every face within a unit of the true
    /// curve (two to eight), or the number chosen.
    pub fn faces_for(&self, size: f64) -> u32 {
        if !self.round {
            return 1;
        }
        if self.segs > 0 {
            return self.segs;
        }
        let r = size.max(1.0);
        let per = 2.0 * (1.0 - 1.0 / r).clamp(-1.0, 1.0).acos();
        ((std::f64::consts::FRAC_PI_2 / per.max(1e-3)).ceil() as u32).clamp(2, 8)
    }
}

fn dist_to_seg(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The edge of the face under the pointer nearest to it on screen, within reach.
fn edge_under(world: &mut World, screen: Vec2, o: V3, d: V3) -> Option<(u64, V3, V3, Face, V3)> {
    let Some(Ok((f, p))) = face_hit(world, o, d) else { return None };
    let text = world.resource::<Editor>().doc.solid(f.brush)?.to_string();
    let on = |q: V3| (q[0] * f.plane.n[0] + q[1] * f.plane.n[1] + q[2] * f.plane.n[2] - f.plane.w).abs() < 0.05;
    let mut best: Option<(f32, V3, V3)> = None;
    for (a, b) in freecut::edge_list(&text) {
        if !(on(a) && on(b)) {
            continue;
        }
        let (Some(sa), Some(sb)) = (screen_of(world, a), screen_of(world, b)) else { continue };
        let zoom = world.resource::<UiState>().zoom.max(0.1);
        let dist = dist_to_seg(screen, sa, sb) / zoom;
        if dist <= EDGE_PX && best.is_none_or(|x| dist < x.0) {
            best = Some((dist, a, b));
        }
    }
    best.map(|(_, a, b)| (f.brush, a, b, f, p))
}

fn bevel_preview(world: &mut World) {
    let (edge, size, faces) = {
        let b = &world.resource::<UiState>().bevel;
        (b.edge, b.size, b.faces_for(b.size))
    };
    let Some((id, a, b)) = edge else { return };
    let res = {
        let ed = world.resource::<Editor>();
        let Some(text) = ed.doc.solid(id) else { return };
        let mut n = 1_000_000_000u64;
        match crate::shape::by_points(ed, [id]) {
            Some(w) => Err(w.to_string()),
            None => freecut::bevel(text, a, b, size, faces, &mut || {
                n += 1;
                n
            }),
        }
    };
    let mut u = world.resource_mut::<UiState>();
    match res {
        Ok(t) => {
            u.bevel.preview = Some(edges_of(&t));
            u.bevel.why = None;
        }
        Err(e) => {
            u.bevel.preview = None;
            u.bevel.why = Some(if e.contains("«Править точки»") { e } else { format!("Так не выйдет: {e}") });
        }
    }
}

fn bevel_apply(world: &mut World) {
    let (edge, size, faces) = {
        let b = &world.resource::<UiState>().bevel;
        (b.edge, b.size, b.faces_for(b.size))
    };
    let Some((id, a, b)) = edge else { return };
    world.resource_mut::<Actions>().push(Action::Brush(BrushReq { op: "bevel".into(), brush: Some(id), from: Some(vec![a, b]), dist: Some(size), sides: Some(faces), ..Default::default() }));
    let mut u = world.resource_mut::<UiState>();
    u.bevel.preview = None;
    u.bevel.drag = None;
}

pub fn bevel_viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    if super::flyhold::cancels(world) && world.resource::<UiState>().bevel.busy() {
        let mut u = world.resource_mut::<UiState>();
        u.bevel.drag = None;
        u.bevel.preview = None;
        u.bevel.why = None;
        return;
    }
    // the card's «Срезать» with a typed size
    if std::mem::take(&mut world.resource_mut::<UiState>().bevel.go) {
        let t = world.resource::<UiState>().bevel.typed;
        world.resource_mut::<UiState>().bevel.size = t;
        if world.resource::<UiState>().bevel.edge.is_some() {
            bevel_preview(world);
            if world.resource::<UiState>().bevel.why.is_none() {
                bevel_apply(world);
            }
        }
        return;
    }
    let gone = world.resource::<UiState>().bevel.edge.is_some_and(|e| world.resource::<Editor>().doc.solid(e.0).is_none());
    if gone {
        let mut u = world.resource_mut::<UiState>();
        u.bevel.edge = None;
        u.bevel.drag = None;
        u.bevel.preview = None;
    }
    let Some((screen, r)) = ray else { return };
    let (o, d) = (src(r.origin), src(*r.direction));
    let step = {
        let v = world.resource::<ViewState>();
        if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
    };
    let drag = world.resource::<UiState>().bevel.drag.clone();
    match drag {
        None => {
            if over_ui {
                return;
            }
            let found = edge_under(world, screen, o, d);
            if found.is_none() && buttons.just_pressed(MouseButton::Left) {
                // a press away from any edge picks the block under the pointer
                if let Some((id, _)) = world.resource::<Brushes>().pick_ray(o, d) {
                    crate::brushes::select(world, vec![id], false, Some(id), None);
                } else {
                    world.resource_mut::<UiState>().bevel.last = Some("Наведите на ребро блока".into());
                }
                return;
            }
            let mut u = world.resource_mut::<UiState>();
            u.bevel.hover = found.as_ref().map(|(id, a, b, _, _)| (*id, *a, *b));
            if let Some((id, a, b, f, p)) = found {
                if buttons.just_pressed(MouseButton::Left) {
                    u.bevel.edge = Some((id, a, b));
                    u.bevel.drag = Some((f, p));
                    u.bevel.size = 0.0;
                    u.bevel.last = None;
                    u.bevel.why = None;
                }
            }
        }
        Some((f, _start)) => {
            let Some((_, a, b)) = world.resource::<UiState>().bevel.edge else { return };
            if let Some(q) = on_plane(&f, o, d) {
                // distance from the edge across the face
                let p = f.plane.at(q, f.plane.w);
                let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let l2 = e[0] * e[0] + e[1] * e[1] + e[2] * e[2];
                let t = ((p[0] - a[0]) * e[0] + (p[1] - a[1]) * e[1] + (p[2] - a[2]) * e[2]) / l2.max(1e-9);
                let foot = [a[0] + e[0] * t, a[1] + e[1] * t, a[2] + e[2] * t];
                let dist = ((p[0] - foot[0]).powi(2) + (p[1] - foot[1]).powi(2) + (p[2] - foot[2]).powi(2)).sqrt();
                let size = ((dist / step).round() * step).max(0.0);
                if size != world.resource::<UiState>().bevel.size {
                    world.resource_mut::<UiState>().bevel.size = size;
                    if size >= 1.0 {
                        bevel_preview(world);
                    } else {
                        let mut u = world.resource_mut::<UiState>();
                        u.bevel.preview = None;
                        u.bevel.why = None;
                    }
                }
            }
            if buttons.just_released(MouseButton::Left) {
                let (size, ok) = {
                    let b = &world.resource::<UiState>().bevel;
                    (b.size, b.preview.is_some() && b.why.is_none())
                };
                if size >= 1.0 && ok {
                    world.resource_mut::<UiState>().bevel.typed = size;
                    bevel_apply(world);
                } else {
                    let mut u = world.resource_mut::<UiState>();
                    u.bevel.drag = None;
                    u.bevel.preview = None;
                    if size < 1.0 {
                        u.bevel.last = Some("Ребро выбрано: тяните от него поперёк грани или впишите размер на карточке и нажмите «Срезать»".into());
                    }
                }
            }
        }
    }
}

fn draw_bevel(g: &mut Gizmos<OverBlocks>, b: &BevelUi) {
    let yellow = Color::srgb(1.0, 0.9, 0.3);
    if let Some((_, a, e)) = b.hover.filter(|h| b.drag.is_none() && Some(*h) != b.edge) {
        g.line(v3(a), v3(e), yellow.with_alpha(0.6));
    }
    if let Some((_, a, e)) = b.edge {
        g.line(v3(a), v3(e), yellow);
        g.sphere(Isometry3d::from_translation(v3(a)), 1.5, yellow);
        g.sphere(Isometry3d::from_translation(v3(e)), 1.5, yellow);
    }
    if let Some(lines) = &b.preview {
        for (a, e) in lines {
            g.line(v3(*a), v3(*e), LEFT_COL);
        }
    }
}

/// The «Срезать угол» card.
pub fn bevel_options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    use super::cutout::taken;
    prop::title(ui, "Срезать угол");
    prop::note(ui, "Наведите на ребро выбранного блока — оно подсветится. Нажмите на него и тяните поперёк грани: на сколько срезать. Отпустите — готово. {key:edit.undo} вернёт как было.");
    let cells = [prop::Cell::new("Ровно", "bevel:flat").tip("Угол срезается одной гранью"), prop::Cell::new("Скруглить", "bevel:round").tip("Угол скругляется несколькими гранями, в игре он выглядит гладким")];
    if let Some(k) = prop::choice(ui, "bevel_kind", &cells, Some(usize::from(u.bevel.round))) {
        u.bevel.round = k == 1;
        u.bevel.preview = None;
    }
    if u.bevel.round {
        prop::row(ui, "Граней", "Из скольких граней сложено скругление: «авто» берёт столько, чтобы выглядело круглым", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for n in [0u32, 2, 3, 4, 6, 8] {
                    let r = ui.selectable_label(u.bevel.segs == n, if n == 0 { "авто".to_string() } else { n.to_string() });
                    theme::mark(ui.ctx(), format!("bevel:segs:{n}"), r.rect);
                    if taken(&r) {
                        u.bevel.segs = n;
                    }
                }
            });
        });
    }
    prop::row(ui, "Размер", "На сколько срезать от ребра вдоль каждой грани", |ui| {
        prop::field(ui, "bevel:size", &mut u.bevel.typed, 1.0..=1024.0, 1.0, prop::Unit::Units, true);
    });
    ui.add_enabled_ui(u.bevel.edge.is_some(), |ui| {
        let b = theme::chip(ui, &u.icons, Some(Icon::ToolBevel), "Срезать", None, false).on_hover_text("Срезать подсвеченное ребро на размер, вписанный выше");
        theme::mark(ui.ctx(), "bevel:go", b.rect);
        if taken(&b) {
            u.bevel.go = true;
        }
    });
    if let Some(e) = u.bevel.why.as_ref().or(u.bevel.last.as_ref()) {
        ui.add(egui::Label::new(egui::RichText::new(crate::cmds::fill(e)).color(theme::WARN)).wrap());
    }
    let b = ui.button("Готово");
    theme::mark(ui.ctx(), "bevel:done", b.rect);
    if b.clicked() {
        actions.tool_req = Some(ToolReq::Select);
    }
}

/// A side chosen on the card is cut in the next frame, where the world is at hand.
pub fn card_keep(world: &mut World) {
    if let Some(k) = world.resource_mut::<UiState>().cutl_keep.take() {
        if world.resource::<UiState>().cutl.stage() == 2 {
            apply(world, k);
        }
    }
    if world.resource::<UiState>().cutl.stage() != 2 {
        return;
    }
    // the preview follows a selection changed or a block changed or gone since it was made
    let stale = {
        let u = world.resource::<UiState>();
        let ed = world.resource::<Editor>();
        let now = targets(world);
        now != u.cutl.ids || u.cutl.preview.iter().any(|h| ed.doc.solid(h.id).is_none_or(|t| t.len() != h.len))
    };
    if world.resource::<UiState>().cutl.dirty || stale {
        refresh(world);
    }
}
