//! «Обучение»: lessons that lead through a real build on a fresh map made by «Новая карта». A step is one
//! short sentence, a highlight on the button or place it is about, and a condition on the editor's state;
//! the step is done when the condition holds, so there is no «Далее» to press. «Показать» does the step
//! with the same requests the control port takes; «Пропустить» and «Назад» move by hand.
//!
//! Lessons are JSON files: built-in ones from `assets/lessons`, more from a `lessons` folder next to the
//! program, same format (see `assets/lessons/README.md`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::{Action, Actions};
use crate::app::Session;
use crate::ui::{UiState, theme};

const BUILT_IN: &[&str] = &[
    include_str!("../assets/lessons/house.json"),
    include_str!("../assets/lessons/castle.json"),
    include_str!("../assets/lessons/nature.json"),
    include_str!("../assets/lessons/blocks.json"),
];

#[derive(Deserialize, Clone, Debug)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub about: String,
    #[serde(default)]
    pub minutes: u32,
    /// Picture on the tile: an icon name from the editor's set.
    #[serde(default)]
    pub picture: String,
    #[serde(default)]
    pub map: MapSpec,
    #[serde(default)]
    pub steps: Vec<Step>,
}

#[derive(Deserialize, Clone, Debug, Default)]
pub struct MapSpec {
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub ground: Option<String>,
    #[serde(default)]
    pub time: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Step {
    /// One short sentence.
    pub say: String,
    /// Marks to outline; the first one on screen wins.
    #[serde(default)]
    pub point: Vec<String>,
    pub done: Done,
    /// Control-port requests that do the step for the user.
    #[serde(default)]
    pub show: Vec<Value>,
}

/// All given parts must hold.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Done {
    /// The group whose row is open: things, build, ground, light.
    #[serde(default)]
    pub group: Option<String>,
    /// The tool row in hand, as `tool_row` in the ui report (build.room, terrain.paint…).
    #[serde(default)]
    pub row: Option<String>,
    /// The «Рельеф» brush in hand, by its code (path, ramp, stamp, plateau…).
    #[serde(default)]
    pub brush: Option<String>,
    /// At least `n` undo steps with this label.
    #[serde(default)]
    pub label: Option<String>,
    /// At least `n` built parts of this kind (wall, roof, stairs, fence, found…).
    #[serde(default)]
    pub house: Option<String>,
    /// At least `n` point entities whose model path contains this; `a|b` takes either.
    #[serde(default)]
    pub model: Option<String>,
    /// At least `n` point entities of this class.
    #[serde(default)]
    pub class: Option<String>,
    /// A mark is on screen (a window or card is open).
    #[serde(default)]
    pub mark: Option<String>,
    /// The map is saved.
    #[serde(default)]
    pub saved: Option<bool>,
    /// The last build finished without error.
    #[serde(default)]
    pub built: Option<bool>,
    #[serde(default = "one")]
    pub n: usize,
}

fn one() -> usize {
    1
}

/// Where each lesson stopped, kept in the settings: the step and the map it runs on.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub step: usize,
    pub map: Option<PathBuf>,
    pub finished: bool,
}

#[derive(Resource, Default)]
pub struct Lessons {
    pub list: Vec<Lesson>,
    /// Problems reading lesson files, shown in the picker.
    pub errors: Vec<String>,
    pub picker: bool,
    pub run: Option<Run>,
    /// A lesson waiting for its map to open.
    pub pending: Option<String>,
    /// The picker was opened from «С чего начать» on an empty map: the lesson runs on that map.
    pub here: bool,
    /// «Показать» was pressed: the step's requests, resolved against the map before they run.
    show_req: Option<Vec<Value>>,
}

impl Lessons {
    /// A lesson is on screen or about to start.
    pub fn active(&self) -> bool {
        self.run.is_some() || self.pending.is_some() || self.picker
    }
}

pub struct Run {
    pub lesson: usize,
    pub step: usize,
    /// The step's condition held last frame; it moves on when it holds again after a short pause.
    pub held: Option<std::time::Instant>,
}

pub fn load() -> Lessons {
    let mut l = Lessons::default();
    let mut texts: Vec<(String, String)> = BUILT_IN.iter().map(|t| ("встроенный".to_string(), t.to_string())).collect();
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("lessons"))) {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().is_some_and(|x| x == "json") {
                    if let Ok(t) = std::fs::read_to_string(&p) {
                        texts.push((p.display().to_string(), t));
                    }
                }
            }
        }
    }
    for (from, t) in texts {
        match serde_json::from_str::<Lesson>(&t) {
            Ok(x) => {
                // a file next to the program replaces the built-in lesson of the same id
                l.list.retain(|y| y.id != x.id);
                l.list.push(x);
            }
            Err(e) => l.errors.push(format!("{from}: {e}")),
        }
    }
    l
}

/// Whether the step's condition holds now.
fn holds(world: &mut World, d: &Done) -> bool {
    let n = d.n.max(1);
    if let Some(g) = &d.group {
        let u = world.resource::<UiState>();
        if u.tg.shown().map(|x| x.code()) != Some(g.as_str()) {
            return false;
        }
    }
    if let Some(r) = &d.row {
        if world.resource::<UiState>().tg.held_row() != Some(r.as_str()) {
            return false;
        }
    }
    if let Some(b) = &d.brush {
        let u = world.resource::<UiState>();
        if !matches!(u.tool, crate::ui::Tool::Terrain) || u.terrain.brush.code() != b.as_str() {
            return false;
        }
    }
    if let Some(m) = &d.mark {
        if !world.resource::<UiState>().extra.rects.iter().any(|(k, _)| k == m) {
            return false;
        }
    }
    if let Some(lab) = &d.label {
        let c = world.get_resource::<crate::editor::History>().map_or(0, |h| h.undo.iter().filter(|g| g.label == *lab).count());
        if c < n {
            return false;
        }
    }
    if let Some(k) = &d.house {
        let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
        let c = info.ok().and_then(|v| v.get("parts").and_then(|p| p.as_array()).map(|a| a.iter().filter(|p| p.get("kind").and_then(|x| x.as_str()) == Some(k.as_str())).count())).unwrap_or(0);
        if c < n {
            return false;
        }
    }
    if d.model.is_some() || d.class.is_some() {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        let c = ed
            .doc
            .points()
            .filter(|(_, e)| d.class.as_ref().is_none_or(|c| e.class().eq_ignore_ascii_case(c)))
            .filter(|(_, e)| d.model.as_ref().is_none_or(|m| e.get("model").is_some_and(|x| { let x = x.to_lowercase(); m.split('|').any(|w| x.contains(&w.to_lowercase())) })))
            .count();
        if c < n {
            return false;
        }
    }
    if let Some(s) = d.saved {
        let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return false };
        if ed.needs_save() == s {
            return false;
        }
    }
    if d.built == Some(true) {
        let ok = world.get_resource::<crate::buildjob::BuildUi>().and_then(|b| b.job.as_ref().map(|j| j.state.lock().is_ok_and(|s| s.exit == Some(0) && s.error.is_none()))).unwrap_or(false);
        if !ok {
            return false;
        }
    }
    true
}

/// A lesson file cannot know the ids the map will give its walls, so an opening is asked for by a point
/// `near` the wall: the nearest built wall takes it, at the foot of that point along the wall.
fn resolve(world: &mut World, mut v: Value) -> Value {
    let is_opening = v.get("cmd").and_then(|c| c.as_str()) == Some("house") && v.get("op").and_then(|c| c.as_str()) == Some("opening");
    let Some(near) = v.get("near").and_then(|n| serde_json::from_value::<[f64; 2]>(n.clone()).ok()).filter(|_| is_opening) else { return v };
    if let Some(o) = v.as_object_mut() {
        o.remove("near");
    }
    let info = crate::build::op(world, crate::build::HouseReq { op: "info".into(), ..Default::default() });
    let parts = info.ok().and_then(|i| i.get("parts").and_then(|p| p.as_array()).cloned()).unwrap_or_default();
    let mut best: Option<(f64, u64, f64)> = None;
    for p in parts.iter().filter(|p| p.get("kind").and_then(|k| k.as_str()) == Some("wall")) {
        let (Some(e), Some(a), Some(b)) = (
            p.get("ent").and_then(|x| x.as_u64()),
            p.get("a").and_then(|x| serde_json::from_value::<[f64; 2]>(x.clone()).ok()),
            p.get("b").and_then(|x| serde_json::from_value::<[f64; 2]>(x.clone()).ok()),
        ) else {
            continue;
        };
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = d[0].hypot(d[1]);
        if len < 1.0 {
            continue;
        }
        let u = (((near[0] - a[0]) * d[0] + (near[1] - a[1]) * d[1]) / len).clamp(0.0, len);
        let foot = [a[0] + d[0] * u / len, a[1] + d[1] * u / len];
        let dist = (near[0] - foot[0]).hypot(near[1] - foot[1]);
        // a point off the wall's end would put the opening into the corner: the middle of the wall then
        let u = if u <= 0.0 || u >= len { len / 2.0 } else { u };
        if best.is_none_or(|x| dist < x.0) {
            best = Some((dist, e, u));
        }
    }
    if let (Some((_, e, u)), Some(o)) = (best, v.as_object_mut()) {
        o.insert("ent".into(), serde_json::json!(e));
        o.insert("u".into(), serde_json::json!(u.round()));
    }
    v
}

/// Starts a pending lesson once its map is open, and moves a running one on when its step is done.
pub fn check(world: &mut World) {
    if let Some(reqs) = world.resource_mut::<Lessons>().show_req.take() {
        for v in reqs {
            let v = resolve(world, v);
            match serde_json::from_value::<Action>(v) {
                Ok(a) => world.resource_mut::<Actions>().push(a),
                Err(e) => crate::wlog!("урок: шаг не показать: {e}"),
            }
        }
    }
    let open = crate::app::has_map(world) && !world.resource::<Session>().start;
    let pending = world.resource::<Lessons>().pending.clone();
    if let Some(id) = pending {
        if open && world.get_resource::<crate::editor::Editor>().is_some() {
            let mut l = world.resource_mut::<Lessons>();
            l.pending = None;
            if let Some(i) = l.list.iter().position(|x| x.id == id) {
                let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
                let step = world.resource::<crate::settings::Settings>().lessons.get(&id).filter(|p| p.map == map && !p.finished).map_or(0, |p| p.step);
                world.resource_mut::<Lessons>().run = Some(Run { lesson: i, step, held: None });
                save_progress(world);
            }
        }
        return;
    }
    let Some((li, si)) = world.resource::<Lessons>().run.as_ref().map(|r| (r.lesson, r.step)) else { return };
    if !open {
        world.resource_mut::<Lessons>().run = None;
        return;
    }
    let Some(step) = world.resource::<Lessons>().list.get(li).and_then(|l| l.steps.get(si)).cloned() else {
        finish(world);
        return;
    };
    let ok = holds(world, &step.done);
    let mut l = world.resource_mut::<Lessons>();
    let Some(r) = l.run.as_mut() else { return };
    if !ok {
        r.held = None;
        return;
    }
    // a short beat on the done state, so the user sees what the step did before the next sentence
    match r.held {
        None => r.held = Some(std::time::Instant::now()),
        Some(t) if t.elapsed().as_secs_f32() > 0.6 => {
            r.step += 1;
            r.held = None;
            save_progress(world);
        }
        _ => {}
    }
}

fn finish(world: &mut World) {
    let id = {
        let l = world.resource::<Lessons>();
        l.run.as_ref().and_then(|r| l.list.get(r.lesson)).map(|x| x.id.clone())
    };
    if let Some(id) = id {
        let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
        let mut s = world.resource_mut::<crate::settings::Settings>();
        s.lessons.insert(id, Progress { step: 0, map, finished: true });
        let _ = s.save();
    }
    world.resource_mut::<Lessons>().run = None;
}

fn save_progress(world: &mut World) {
    let (id, step) = {
        let l = world.resource::<Lessons>();
        let Some(r) = l.run.as_ref() else { return };
        let Some(x) = l.list.get(r.lesson) else { return };
        (x.id.clone(), r.step)
    };
    let map = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
    let mut s = world.resource_mut::<crate::settings::Settings>();
    s.lessons.insert(id, Progress { step, map, finished: false });
    let _ = s.save();
}

/// Starts a lesson: a fresh map from its spec, or the map it stopped on.
pub fn start(l: &mut Lessons, i: usize, settings: &crate::settings::Settings, actions: &mut Actions) {
    let Some(x) = l.list.get(i) else { return };
    l.picker = false;
    l.pending = Some(x.id.clone());
    // the empty map that is open already is the lesson's map
    if std::mem::take(&mut l.here) {
        return;
    }
    if let Some(p) = settings.lessons.get(&x.id).filter(|p| !p.finished && p.step > 0) {
        if let Some(m) = p.map.as_ref().filter(|m| m.exists()) {
            actions.push(Action::Open { path: Some(m.clone()), fresh: false, force: false });
            return;
        }
    }
    let stamp = chrono_free_stamp();
    actions.push(Action::NewMap(crate::app::newmap::NewMapReq {
        name: format!("Урок {} {stamp}", x.title.split_whitespace().next().unwrap_or("урок")),
        size: x.map.size.clone(),
        ground: x.map.ground.clone(),
        time: x.map.time.clone(),
        ..Default::default()
    }));
}

/// Day of the month, hours and minutes from the system clock, so each lesson map gets its own folder.
fn chrono_free_stamp() -> String {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    format!("{:02}{:02}{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
}

/// The picker window and the step card with its highlight.
pub fn system(mut contexts: EguiContexts, mut l: ResMut<Lessons>, u: Option<Res<UiState>>, settings: Res<crate::settings::Settings>, mut actions: ResMut<Actions>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("wf_open_lessons"))).unwrap_or(false) {
        l.picker = true;
    }
    if l.picker {
        picker(&ctx, &mut l, &settings, &mut actions);
    }
    if actions.ui_report.is_object() {
        let st = l.run.as_ref().and_then(|r| l.list.get(r.lesson).map(|x| serde_json::json!({"id": x.id, "step": r.step, "of": x.steps.len()})));
        actions.ui_report["lesson"] = st.unwrap_or(Value::Null);
    }
    let Some(u) = u else { return Ok(()) };
    let Some((li, si)) = l.run.as_ref().map(|r| (r.lesson, r.step)) else { return Ok(()) };
    let Some(lesson) = l.list.get(li).cloned() else { return Ok(()) };
    let Some(step) = lesson.steps.get(si) else { return Ok(()) };
    let target = step.point.iter().find_map(|m| u.extra.rects.iter().rev().find(|(k, _)| k == m).map(|(_, r)| *r));
    if let Some(t) = target {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "lesson_ring".into()));
        let k = (ctx.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
        p.rect_stroke(t.expand(3.0 + 3.0 * k), 6.0, egui::Stroke::new(2.5, theme::ACCENT), egui::StrokeKind::Outside);
        ctx.request_repaint();
    }
    let view = u.extra.marks.get("view").copied().unwrap_or(ctx.content_rect());
    let mut skip = false;
    let mut back = false;
    let mut show = false;
    let mut stop = false;
    let r = egui::Area::new(egui::Id::new("lesson_card"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(view.left() + 12.0, view.bottom() - 12.0))
        .constrain_to(view)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).corner_radius(8).inner_margin(12).stroke(egui::Stroke::new(1.0, theme::ACCENT)).show(ui, |ui| {
                ui.set_max_width(380.0);
                ui.label(theme::faint(format!("{} · шаг {} из {}", lesson.title, si + 1, lesson.steps.len())));
                ui.label(egui::RichText::new(&step.say).size(15.5));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if !step.show.is_empty() {
                        let b = ui.button("Показать").on_hover_text("Сделать этот шаг за вас; Ctrl+Z отменит");
                        theme::mark(ui.ctx(), "lesson:show", b.rect);
                        show = b.clicked();
                    }
                    let b = ui.button("Пропустить");
                    theme::mark(ui.ctx(), "lesson:skip", b.rect);
                    skip = b.clicked();
                    if si > 0 {
                        let b = ui.button("Назад");
                        theme::mark(ui.ctx(), "lesson:back", b.rect);
                        back = b.clicked();
                    }
                    let b = ui.button("Закончить");
                    theme::mark(ui.ctx(), "lesson:stop", b.rect);
                    stop = b.clicked();
                });
            });
        });
    theme::mark(&ctx, "lesson:card", r.response.rect);
    if show {
        l.show_req = Some(step.show.clone());
    }
    if let Some(run) = l.run.as_mut() {
        if skip {
            run.step += 1;
            run.held = None;
        }
        if back {
            run.step = run.step.saturating_sub(1);
            run.held = None;
        }
    }
    if stop {
        l.run = None;
    }
    Ok(())
}

fn picker(ctx: &egui::Context, l: &mut Lessons, settings: &crate::settings::Settings, actions: &mut Actions) {
    let mut open = true;
    let mut pick = None;
    let r = egui::Window::new("Обучение").open(&mut open).collapsible(false).resizable(false).default_width(640.0).order(egui::Order::Foreground).constrain_to(ctx.content_rect()).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        let on = if l.here { "на этой карте" } else { "на новой карте" };
        ui.label(theme::dim(format!("Выберите, что построить. Урок идёт {on}; шаг засчитывается сам, когда вы его сделали.")));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
            for (i, x) in l.list.iter().enumerate() {
                let ready = !x.steps.is_empty();
                let p = settings.lessons.get(&x.id);
                let state = match p {
                    _ if !ready => "готовится".to_string(),
                    Some(p) if p.finished => "пройден".to_string(),
                    Some(p) if p.step > 0 => format!("шаг {} из {}", p.step + 1, x.steps.len()),
                    _ => format!("около {} мин", x.minutes.max(1)),
                };
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(300.0, 132.0), if ready { egui::Sense::click() } else { egui::Sense::hover() });
                let hov = resp.hovered() && ready;
                let pa = ui.painter();
                pa.rect(rect, 8, if hov { theme::SURFACE } else { theme::PANEL }, egui::Stroke::new(1.0, if hov { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
                let col = if ready { theme::TEXT } else { theme::TEXT_DIM };
                // the picture sits in a square on the left; the text starts after it
                let left = match crate::icons::Icon::from_id(&x.picture) {
                    Some(icon) => {
                        let sq = egui::Rect::from_min_size(rect.min + egui::vec2(12.0, 12.0), egui::vec2(48.0, 48.0));
                        pa.rect_filled(sq, 8, theme::SURFACE);
                        crate::icons::paint_vector(pa, sq.shrink(10.0), icon, if hov { theme::ACCENT } else { col });
                        theme::mark(ui.ctx(), format!("lesson:picture:{}", x.id), sq);
                        70.0
                    }
                    None => 14.0,
                };
                let title = ui.painter().layout(x.title.clone(), egui::FontId::proportional(15.5), col, rect.width() - left - 14.0);
                let th = title.size().y;
                pa.galley(rect.min + egui::vec2(left, 10.0), title, col);
                let about = ui.painter().layout(x.about.clone(), egui::FontId::proportional(12.5), theme::TEXT_DIM, rect.width() - left - 14.0);
                pa.galley(rect.min + egui::vec2(left, 14.0 + th), about, theme::TEXT_DIM);
                pa.text(rect.right_bottom() - egui::vec2(12.0, 10.0), egui::Align2::RIGHT_BOTTOM, &state, egui::FontId::proportional(12.0), if ready { theme::ACCENT } else { theme::TEXT_FAINT });
                theme::mark(ui.ctx(), format!("lesson:pick:{}", x.id), rect);
                if resp.clicked() && ready {
                    pick = Some(i);
                }
            }
        });
        for e in &l.errors {
            ui.colored_label(theme::WARN, format!("Урок не прочитан: {e}"));
        }
    });
    if let Some(r) = r {
        theme::mark(ctx, "lesson:picker", r.response.rect);
    }
    if !open {
        l.picker = false;
        l.here = false;
    }
    if let Some(i) = pick {
        start(l, i, settings, actions);
    }
}

pub fn add(app: &mut App) {
    app.insert_resource(load()).add_systems(Update, check.after(crate::actions::run_actions));
}

/// Progress kept across sessions.
pub type ProgressMap = BTreeMap<String, Progress>;
