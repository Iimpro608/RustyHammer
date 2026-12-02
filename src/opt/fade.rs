//! «Дальность моделей»: the distance past which a model is no longer drawn (fademindist / fademaxdist), for the
//! selected copies at a distance the person picks, or for every small copy at a distance by its size. The 3D view
//! shows a sphere around the current copy and a ring on the ground around each of the others where they vanish.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::editor::{self, Editor};
use crate::ui::theme;

use super::props::{self, Facts};

pub const LABEL: &str = "Дальность исчезания";
const M: f32 = 0.019_05;
/// The fade starts at this share of the end distance.
const START: f32 = 0.8;
const MIN_M: u32 = 5;
const MAX_M: u32 = 150;
/// Rings drawn at most: the rest are left out to keep the view fast.
const MAX_RINGS: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pick {
    #[default]
    None,
    /// The selected copies, at one distance.
    Selected,
    /// Every small copy without a distance, each by its size.
    Small,
}

#[derive(Clone, Debug)]
pub struct Copy {
    pub id: u64,
    pub at: [f32; 3],
    /// The end distance it would get, units.
    pub end: f32,
    pub had: Option<f32>,
}

#[derive(Default)]
pub struct Fade {
    pub rev: (u64, u64),
    pub pick: Pick,
    pub copies: Vec<Copy>,
    pub models: usize,
    pub no_lod: usize,
    /// Triangles of all the copies: what stops being drawn past the distance.
    pub tris: usize,
    /// Selected: the end distance for all, metres.
    pub metres: u32,
    pub cur: usize,
    pub note: Option<String>,
}

fn cell() -> &'static Mutex<Fade> {
    static C: OnceLock<Mutex<Fade>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Fade::default()))
}

pub fn with<R>(f: impl FnOnce(&mut Fade) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

fn is_prop(class: &str) -> bool {
    class.to_ascii_lowercase().starts_with("prop_") && !class.eq_ignore_ascii_case("prop_door_rotating")
}

fn key(m: &str) -> String {
    crate::vfs::normalize(m)
}

/// The metres a group of copies gets by default: the distance for the biggest of them, or the longest one.
fn default_metres(sizes: &[f32]) -> u32 {
    let big = sizes.iter().copied().fold(0.0, f32::max);
    let end = props::fade_for(big).map(|(_, b)| b as f32).unwrap_or(4000.0);
    ((end * M).round() as u32).clamp(MIN_M, MAX_M)
}

/// The distance «Все мелкие без дальности» gives this prop, if it takes one.
fn small_end(e: &crate::doc::Ent, f: &Facts) -> Option<f32> {
    // a named or parented prop may be a moving part the map's logic drives
    let busy = |k: &str| e.get(k).is_some_and(|v| !v.trim().is_empty());
    let set = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f32>().ok()).is_some_and(|v| v != 0.0);
    if set("fademaxdist") || set("fademindist") || set("screenspacefade") || !f.ok || busy("targetname") || busy("parentname") {
        return None;
    }
    props::fade_for(f.size * editor::ent_scale(e)).map(|(_, b)| b as f32)
}

/// How many props «Все мелкие без дальности» would take.
pub fn small_count(doc: &crate::doc::Doc, facts: &HashMap<String, Facts>) -> usize {
    doc.points()
        .filter(|(_, e)| is_prop(e.class()))
        .filter(|(_, e)| {
            let Some(m) = e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".mdl")).map(key) else { return false };
            small_end(e, &facts.get(&m).copied().unwrap_or_default()).is_some()
        })
        .count()
}

fn gather(world: &mut World, pick: Pick) -> Result<(), String> {
    let facts: HashMap<String, Facts> = props::facts(world);
    let sel: Vec<u64> = world.get_resource::<crate::editor::Selection>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = (ed.doc.epoch, ed.revision);
    let mut copies = Vec::new();
    let mut sizes = Vec::new();
    let mut models = std::collections::HashSet::new();
    let mut no_lod = std::collections::HashSet::new();
    let mut tris = 0usize;
    let ids: Vec<u64> = match pick {
        Pick::Selected => sel,
        _ => ed.doc.points().map(|(id, _)| id).collect(),
    };
    for id in ids {
        let Some(e) = ed.doc.get(id) else { continue };
        if !is_prop(e.class()) {
            continue;
        }
        let Some(m) = e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".mdl")).map(key) else { continue };
        let f = facts.get(&m).copied().unwrap_or_default();
        let size = f.size * editor::ent_scale(e);
        let had = e.get("fademaxdist").and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| *v > 0.0);
        let end = match pick {
            Pick::Small => match small_end(e, &f) {
                Some(b) => b,
                None => continue,
            },
            _ => 0.0,
        };
        let o = e.vec3("origin").unwrap_or([0.0; 3]);
        sizes.push(size);
        tris += f.tris;
        models.insert(m.clone());
        if f.lods <= 1 {
            no_lod.insert(m);
        }
        copies.push(Copy { id, at: o, end, had });
    }
    if copies.is_empty() {
        return Err(match pick {
            Pick::Selected => crate::cmds::fill("среди выбранного нет моделей — выберите модели в 3D-виде: {mouse:left} по модели"),
            _ => "мелких моделей без дальности нет — здесь всё в порядке".into(),
        });
    }
    let metres = default_metres(&sizes);
    if pick == Pick::Selected {
        for c in &mut copies {
            c.end = metres as f32 / M;
        }
    }
    with(|s| *s = Fade { rev, pick, copies, models: models.len(), no_lod: no_lod.len(), tris, metres, cur: 0, note: None });
    Ok(())
}

fn set_metres(m: u32) {
    with(|s| {
        if s.pick == Pick::Selected {
            s.metres = m.clamp(MIN_M, MAX_M);
            let end = s.metres as f32 / M;
            for c in &mut s.copies {
                c.end = end;
            }
        }
    });
}

fn apply(world: &mut World) -> Result<usize, String> {
    let rev = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)).ok_or("карта ещё не открыта")?;
    let (list, srev, pick) = with(|s| (s.copies.clone(), s.rev, s.pick));
    if srev != rev {
        return Err("карта изменилась — выберите модели заново".into());
    }
    if pick == Pick::Selected {
        let sel: std::collections::BTreeSet<u64> = world.get_resource::<crate::editor::Selection>().map(|s| s.ids.clone()).unwrap_or_default();
        if !list.iter().all(|c| sel.contains(&c.id)) {
            return Err("выбор изменился — нажмите «Выбранные модели» снова".into());
        }
    }
    if list.is_empty() {
        return Err("нечего менять".into());
    }
    let ents = {
        let ed = world.resource::<Editor>();
        let mut out = Vec::new();
        for c in &list {
            let mut e = ed.doc.get(c.id).cloned().ok_or_else(|| format!("модели №{} уже нет", c.id))?;
            let end = c.end.round();
            e.set("fademindist", format!("{}", (end * START).round()));
            e.set("fademaxdist", format!("{end}"));
            // in screen space the same numbers would mean pixels and hide the model close up
            if e.get("screenspacefade").is_some_and(|v| v.trim() != "0") {
                e.set("screenspacefade", "0");
            }
            out.push((c.id, Some(e)));
        }
        out
    };
    let n = ents.len();
    editor::apply_mixed(world, LABEL, ents, Vec::new())?;
    with(|s| {
        let m = s.copies.iter().map(|c| c.end * M).fold(0.0, f32::max);
        let tris = crate::limits::fmt_n(s.tris as f64);
        let note = format!("Дальность поставлена у копий: {n} (до {m:.0} м). Дальше неё игра не рисует {tris} {}. Отменить — {}.", plural(s.tris, "треугольник", "треугольника", "треугольников"), crate::cmds::kt(crate::cmds::Cmd::Undo));
        *s = Fade { rev: s.rev, note: Some(note), ..Default::default() };
    });
    Ok(n)
}

fn show(world: &mut World, i: usize) -> Result<Value, String> {
    let c = with(|s| {
        s.cur = i.min(s.copies.len().saturating_sub(1));
        s.copies.get(s.cur).cloned()
    })
    .ok_or("ничего не выбрано")?;
    let a = [c.at[0] as f64 - 64.0, c.at[1] as f64 - 64.0, c.at[2] as f64];
    let b = [c.at[0] as f64 + 64.0, c.at[1] as f64 + 64.0, c.at[2] as f64 + 128.0];
    super::focus_box(world, a, b)
}

pub fn json_of(s: &Fade) -> Value {
    json!({
        "pick": format!("{:?}", s.pick), "rev": s.rev.1, "count": s.copies.len(), "models": s.models, "no_lod": s.no_lod, "tris": s.tris,
        "metres": s.metres, "cur": s.cur, "note": s.note,
        "copies": s.copies.iter().map(|c| json!({"id": c.id, "end": c.end.round(), "had": c.had})).collect::<Vec<_>>(),
    })
}

pub fn op(world: &mut World, op: &str, index: Option<usize>) -> Result<Value, String> {
    match op {
        "fade" => {}
        "fade_pick" => gather(world, Pick::Selected)?,
        "fade_small" => gather(world, Pick::Small)?,
        "fade_metres" => set_metres(index.ok_or("сколько метров?")? as u32),
        "fade_show" => return show(world, index.unwrap_or_else(|| with(|s| s.cur))),
        "fade_apply" => {
            let n = apply(world)?;
            return Ok(json!({"applied": n}));
        }
        "fade_clear" => with(|s| *s = Fade::default()),
        o => return Err(format!("unknown fade op {o}")),
    }
    Ok(with(|s| json_of(s)))
}

// ------------------------------------------------------------------------------------------ view

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct FadeLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(FadeLines, GizmoConfig { line: GizmoLineConfig { width: 1.5, ..default() }, ..default() });
    app.add_systems(Update, draw);
}

/// What was picked on the last map is nothing here.
pub fn forget() {
    with(|s| *s = Fade::default());
}

fn plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    match (n % 10, n % 100) {
        (1, h) if h != 11 => one,
        (2..=4, h) if !(12..=14).contains(&h) => few,
        _ => many,
    }
}

/// Selected things, for the button that takes them; counted where the world is at hand.
static SELECTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn draw(mut g: Gizmos<FadeLines>, view: Option<Res<crate::editor::ViewState>>, ed: Option<Res<Editor>>, sel: Option<Res<crate::editor::Selection>>) {
    SELECTED.store(sel.map_or(0, |s| s.ids.len()), std::sync::atomic::Ordering::Relaxed);
    if view.is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let s = cell().lock().unwrap();
    if s.copies.is_empty() || ed.is_none_or(|e| (e.doc.epoch, e.revision) != s.rev) {
        return;
    }
    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    for (i, c) in s.copies.iter().enumerate() {
        let p = Vec3::from_array(crate::scene::to_bevy32(c.at));
        if i == s.cur {
            g.sphere(Isometry3d::from_translation(p), c.end, Color::srgb(0.2, 0.95, 1.0)).resolution(48);
            g.circle(Isometry3d::new(p + Vec3::Y * 2.0, flat), c.end, Color::srgb(0.2, 0.95, 1.0)).resolution(96);
        } else if i < MAX_RINGS {
            g.circle(Isometry3d::new(p + Vec3::Y * 2.0, flat), c.end, Color::srgba(1.0, 0.75, 0.25, 0.6)).resolution(48);
        }
    }
}

fn metres(units: f32) -> String {
    format!("{:.0} м", units * M)
}

pub fn panel(ui: &mut egui::Ui, ready_ui: bool, rev: (u64, u64), actions: &mut Actions) {
    let selected = SELECTED.load(std::sync::atomic::Ordering::Relaxed);
    let send = |actions: &mut Actions, op: &str, index: Option<usize>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), index, ..Default::default() }));
    };
    let s = cell().lock().unwrap();
    if super::summary::take_focus("fade") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.label(egui::RichText::new("Дальность моделей").strong());
    ui.label(theme::faint("Дальше этой дальности игра модель не рисует: мелочь вдали всё равно не разглядеть, а кадр рисуется быстрее. Вблизи всё как было."));
    ui.horizontal_wrapped(|ui| {
        let b = ui.add_enabled(ready_ui && selected > 0, egui::Button::new(format!("Выбранные модели ({selected})"))).on_hover_text(crate::cmds::fill("Выберите модели в 3D-виде: {mouse:left} по модели, Ctrl + {mouse:left} — несколько"));
        theme::mark(ui.ctx(), "opt:fade:pick", b.rect);
        if b.clicked() {
            send(actions, "fade_pick", None);
        }
        let b = ui.add_enabled(ready_ui, egui::Button::new("Все мелкие без дальности")).on_hover_text("Каждой — по её размеру: мелочь пропадает за 15–20 м, средние вещи — за 30–60 м");
        theme::mark(ui.ctx(), "opt:fade:small", b.rect);
        if b.clicked() {
            send(actions, "fade_small", None);
        }
    });
    if let Some(n) = &s.note {
        ui.label(theme::dim(n));
    }
    if s.copies.is_empty() {
        return;
    }
    let mut line = format!("Копий: {} · моделей: {}", s.copies.len(), s.models);
    if s.no_lod > 0 {
        line += &format!(" · без упрощённых копий вдали: {}", s.no_lod);
    }
    ui.label(line);
    ui.label(format!("Дальше этой дальности игра не рисует {} {} — это {} {}.", s.copies.len(), plural(s.copies.len(), "модель", "модели", "моделей"), crate::limits::fmt_n(s.tris as f64), plural(s.tris, "треугольник", "треугольника", "треугольников")));
    if s.pick == Pick::Selected {
        let mut m = s.metres;
        let r = ui.add(egui::Slider::new(&mut m, MIN_M..=MAX_M).suffix(" м").text("исчезают дальше"));
        theme::mark(ui.ctx(), "opt:fade:metres", r.rect);
        if r.changed() {
            send(actions, "fade_metres", Some(m as usize));
        }
        ui.label(theme::dim(&format!("Начинают таять с {}.", metres(s.metres as f32 / M * START))));
    } else {
        let lo = s.copies.iter().map(|c| c.end).fold(f32::MAX, f32::min);
        let hi = s.copies.iter().map(|c| c.end).fold(0.0, f32::max);
        ui.label(theme::dim(&if (hi - lo).abs() < 1.0 { format!("Исчезают дальше {}.", metres(hi)) } else { format!("Исчезают дальше {}–{}, по размеру.", metres(lo), metres(hi)) }));
    }
    if s.copies.iter().any(|c| c.had.is_some()) {
        ui.label(theme::dim(&format!("У {} уже была дальность — она заменится.", s.copies.iter().filter(|c| c.had.is_some()).count())));
    }
    ui.horizontal(|ui| {
        let b = ui.add_enabled(s.cur > 0, egui::Button::new("‹"));
        theme::mark(ui.ctx(), "opt:fade:prev", b.rect);
        if b.clicked() {
            send(actions, "fade_show", Some(s.cur - 1));
        }
        ui.label(format!("{} из {}", s.cur + 1, s.copies.len()));
        let b = ui.add_enabled(s.cur + 1 < s.copies.len(), egui::Button::new("›"));
        theme::mark(ui.ctx(), "opt:fade:next", b.rect);
        if b.clicked() {
            send(actions, "fade_show", Some(s.cur + 1));
        }
    });
    ui.label(theme::faint("Голубая сфера — где эта копия исчезнет из виду; жёлтые кольца на земле — где исчезнут остальные."));
    let stale = s.rev != rev;
    if stale {
        ui.label(theme::dim("Карта изменилась — выберите модели заново."));
    }
    let a = ui
        .add_enabled(!stale, egui::Button::new(format!("Поставить дальность ({})", s.copies.len())).min_size(egui::vec2(ui.available_width(), 28.0)))
        .on_hover_text(crate::cmds::fill("Одним шагом: {key:edit.undo} отменит."));
    theme::mark(ui.ctx(), "opt:fade:apply", a.rect);
    if a.clicked() {
        send(actions, "fade_apply", None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_gets_the_distance_of_its_biggest_copy() {
        assert_eq!(default_metres(&[8.0, 10.0]), 19);
        assert_eq!(default_metres(&[8.0, 40.0]), 34);
        assert_eq!(default_metres(&[300.0]), 76, "big things get the longest distance");
    }
}
