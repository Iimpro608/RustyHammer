//! «Механизмы» in the card: a door's settings in plain words, «Сделать дверью» for blocks, zones, and
//! «Что происходит» — the links of a thing, added by clicking the target in the view.

use std::collections::HashSet;

use bevy::prelude::*;
use bevy_egui::egui;

use super::{UiState, theme};
use crate::actions::{Action, Actions};
use crate::doc::{Head, fmt_num};
use crate::editor::{self, Editor};
use crate::mech::{self, Index, Kind, MechReq};
use crate::outputs::IoReq;

#[derive(Default)]
pub struct MechUi {
    ix: Option<Index>,
    /// Choosing the target of a new action: the source and its moment (the output).
    pub pick: Option<(u64, String)>,
    /// The thing under the pointer while choosing.
    pub hover: Option<u64>,
    /// The targets are chosen, the action not yet: source, moment, targets (one action for all of them).
    pub chosen: Option<(u64, String, Vec<u64>)>,
    moment: usize,
    delay: f32,
    /// A number being dragged: entity, key, value.
    drag: Option<(u64, &'static str, f32)>,
    /// The «Блок» tool draws a zone.
    pub zone: bool,
    /// The «Блок» tool draws an invisible wall; for NPCs too when `clip_all`.
    pub clip: bool,
    pub clip_all: bool,
    /// The layer of invisible walls and zones is switched off in the view.
    pub helpers_off: bool,
    /// The zones of the map: id, box (Source), kind; and the revisions they were read at.
    pub zones: Vec<(u64, [f64; 3], [f64; 3], crate::mechzone::ZoneKind)>,
    pub zones_rev: Option<(u64, u64)>,
    /// The end of the selected mechanism's way being dragged in the view: entity, way so far.
    pub end_drag: Option<(u64, f64)>,
    /// Where the pointer pressed on the grip, until it moves.
    pub end_press: Option<Vec2>,
    /// What the view shows of a set: its base name and side (none: all).
    pub set_view: Option<(String, Option<u8>)>,
    /// Choosing what is pressed for «По счёту»: the thing that does the action, «все» or N presses of one,
    /// what is picked so far.
    pub count_pick: Option<(u64, bool, Vec<u64>)>,
    /// A number of «По счёту» being dragged: the thing, which number, its value.
    count_drag: Option<(u64, &'static str, f32)>,
}

impl MechUi {
    /// A wire being picked or chosen and a number being dragged go: they name the old map's things.
    pub fn drop_held(&mut self) {
        self.pick = None;
        self.hover = None;
        self.chosen = None;
        self.drag = None;
    }
}
/// A press on the grip at the end of the selected mechanism's way drags that end: a slide along its line, a
/// turn on its plane (grid 8 units / 5°, Ctrl free). The release writes it as one step; Esc drops it.
/// Returns whether the view's input was taken.
fn end_grip(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, pressed: bool, esc: bool) -> Option<bool> {
    // the grip is drawn only for the selected mechanism, with the selecting tools, while no motion plays
    let shown = matches!(world.resource::<UiState>().tool, super::Tool::Select | super::Tool::Move | super::Tool::Rotate)
        && world.resource::<UiState>().mech.pick.is_none()
        && mech::preview_phase(world.resource::<mech::Preview>()).is_none();
    let end = world.get_resource::<mech::Lines>().and_then(|l| l.end).filter(|_| shown);
    let stale = world.resource::<UiState>().mech.end_drag.is_some_and(|d| end.is_none_or(|e| e.id != d.0));
    if stale {
        world.resource_mut::<UiState>().mech.end_drag = None;
    }
    let end = end?;
    let held = world.resource::<ButtonInput<MouseButton>>().pressed(MouseButton::Left);
    let free = {
        let k = world.resource::<ButtonInput<KeyCode>>();
        k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight)
    };
    let src = |v: Vec3| {
        let s = crate::scene::to_source(v);
        [s[0] as f64, s[1] as f64, s[2] as f64]
    };
    let dragging = world.resource::<UiState>().mech.end_drag.is_some_and(|d| d.0 == end.id);
    if !dragging {
        if !pressed || over_ui {
            return None;
        }
        let (_, r) = ray?;
        let (o, d) = (src(r.origin), src(*r.direction));
        let g = end.moved(end.c, end.now());
        let w = [g[0] - o[0], g[1] - o[1], g[2] - o[2]];
        let t = w[0] * d[0] + w[1] * d[1] + w[2] * d[2];
        let off = [w[0] - d[0] * t, w[1] - d[1] * t, w[2] - d[2] * t];
        // the grip's sphere, a little larger far away so it stays easy to hit
        if t <= 0.0 || (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() > (10.0f64).max(t * 0.015) {
            return None;
        }
        world.resource_mut::<UiState>().mech.end_drag = Some((end.id, end.now()));
        world.resource_mut::<UiState>().mech.end_press = ray.map(|r| r.0);
        return Some(true);
    }
    if esc {
        world.resource_mut::<UiState>().mech.end_drag = None;
        return Some(true);
    }
    if held {
        // the grip moves once the pointer does: a press and release in place leaves the way as it was
        let at = ray.map(|r| r.0);
        let still = world.resource::<UiState>().mech.end_press.zip(at).is_some_and(|(a, b)| a.distance(b) < 3.0 * world.resource::<UiState>().zoom.max(0.1));
        if still {
            return Some(true);
        }
        world.resource_mut::<UiState>().mech.end_press = None;
        if let Some(v) = ray.and_then(|(_, r)| end.value_at(src(r.origin), src(*r.direction), free)) {
            world.resource_mut::<UiState>().mech.end_drag = Some((end.id, v));
        }
        return Some(true);
    }
    let v = world.resource_mut::<UiState>().mech.end_drag.take()?.1;
    let h = world.resource::<Editor>().doc.head(end.id)?;
    if (v - end.now()).abs() > 1e-6 {
        let kv = end.keys(&h, v).into_iter().map(|(k, v)| (k.to_string(), serde_json::Value::String(v))).collect();
        world.resource_mut::<Actions>().push(Action::Io(IoReq::Set { id: end.id, kv }));
    }
    Some(true)
}

/// Whether the selected blocks are one kind of invisible wall, every side of every one: Some(true) when it
/// stops NPCs too. A mix is neither: the card offers to make it one.
fn clip_of(ed: &Editor, ids: &[u64]) -> Option<bool> {
    let mut mats: HashSet<String> = HashSet::new();
    for id in ids {
        let text = ed.doc.solid(*id)?;
        mats.extend(crate::brushedit::side_kvs(text).iter().map(|kv| crate::vfs::normalize(kv.iter().find(|(k, _)| k == "material").map(|(_, v)| v.as_str()).unwrap_or(""))));
    }
    match (mats.len(), mats.iter().next().map(String::as_str)) {
        (1, Some(crate::layers::CLIP_ALL)) => Some(true),
        (1, Some(crate::layers::CLIP_PLAYERS)) => Some(false),
        _ => None,
    }
}

/// What an invisible wall is, in one sentence.
pub const CLIP_WHAT: &str = "В игре её не видно, но сквозь неё не пройти; пули и брошенные вещи пролетают.";

/// «Невидимая стена» on the card of selected blocks: make them one, switch who it stops, or show them again.
fn clip_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, v: &crate::brushes::BrushView) {
    let ids: Vec<u64> = v.ids.iter().copied().collect();
    let now = clip_of(ed, &ids);
    theme::rule(ui);
    theme::section(ui, "Невидимая стена");
    ui.label(theme::faint(CLIP_WHAT));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        if now.is_some() {
            ui.label(super::kb("Не пускает"));
        }
        for (all, label, tip) in [(false, "только игроков", "Игроки упираются; NPC и машины проходят"), (true, "игроков и NPC", "Не проходит никто живой")] {
            let label = if now.is_some() { label.to_string() } else { format!("Сделать невидимой: {label}") };
            if chip(ui, u, &format!("clip:{}", if all { "all" } else { "players" }), &label, now == Some(all), tip) && now != Some(all) {
                actions.push(Action::Mech(MechReq::Clip { all, ids: None, material: None }));
            }
        }
    });
    if now.is_some() {
        let r = ui.button("Сделать видимой").on_hover_text("Блок получит обычный материал и станет виден в игре");
        named(ui, "mech:clip:show", &r);
        if r.clicked() {
            actions.push(Action::Mech(MechReq::Clip { all: false, ids: None, material: Some(u.block_material.clone()) }));
        }
    }
    let mut shown = !u.mech.helpers_off;
    let r = ui.checkbox(&mut shown, "Показывать в редакторе невидимые стены и зоны");
    named(ui, "mech:helpers", &r);
    if shown == u.mech.helpers_off {
        let l = vec![crate::layers::Layer::Helpers.code().to_string()];
        actions.push(Action::Layers { show: shown.then(|| l.clone()), hide: (!shown).then_some(l), only: None, only_mine: None });
    }
}

fn index<'a>(m: &'a mut MechUi, ed: &Editor) -> &'a Index {
    if m.ix.as_ref().is_none_or(|ix| ix.rev != ed.doc.links_rev()) {
        m.ix = Some(mech::index(&ed.doc, ed.doc.links_rev()));
    }
    m.ix.as_ref().unwrap()
}

/// The action that writes `pairs` to `id`.
fn io_set(id: u64, pairs: &[(&str, String)]) -> Action {
    let kv = pairs.iter().map(|(k, v)| ((*k).to_string(), serde_json::Value::String(v.clone()))).collect();
    Action::Io(IoReq::Set { id, kv })
}

/// What a number field of the cards shows, as the drag value does.
fn shown(v: f64, suffix: &str) -> String {
    match suffix {
        LEN => super::prop::metres(v),
        SPEED => format!("{}/с", super::prop::metres(v)),
        s => super::typing::comma(v, 1, s),
    }
}

/// How a typed number of that unit is read.
fn reader(suffix: &str) -> Box<dyn Fn(&str) -> Option<f64> + Send> {
    match suffix {
        LEN => Box::new(super::prop::parse_len),
        SPEED => Box::new(|t: &str| super::prop::parse_len(t.trim().trim_end_matches("/с"))),
        s => {
            let s = s.trim().to_string();
            Box::new(move |t: &str| {
                let t = t.trim();
                let t = if s.is_empty() { t } else { t.trim_end_matches(s.as_str()) };
                super::prop::finite(&t.trim().replace(',', "."))
            })
        }
    }
}

fn typed_id(id: u64, key: &str) -> egui::Id {
    egui::Id::new(("mech:typed", id, key.to_string()))
}

fn set(actions: &mut Actions, id: u64, pairs: &[(&str, String)]) {
    let kv = pairs.iter().map(|(k, v)| ((*k).to_string(), serde_json::Value::String(v.clone()))).collect();
    actions.push(Action::Io(IoReq::Set { id, kv }));
}

fn committed(r: &egui::Response) -> bool {
    r.drag_stopped() || (r.changed() && !r.dragged())
}

/// A dragged number is held in `slot` until the drag ends; true when it ends. A typed one goes through
/// `typing`, which writes it once.
fn held(r: &egui::Response, slot: &mut Option<(u64, &'static str, f32)>, id: u64, key: &'static str, v: f32) -> bool {
    let was = slot.is_some_and(|s| s.0 == id && s.1 == key);
    if r.dragged() {
        *slot = Some((id, key, v));
    }
    r.drag_stopped() && (was || r.changed())
}

/// A number of a thing, written when the drag ends or the typed value is taken.
#[allow(clippy::too_many_arguments)]
fn number(ui: &mut egui::Ui, m: &mut MechUi, actions: &mut Actions, id: u64, key: &'static str, cur: f64, range: std::ops::RangeInclusive<f32>, suffix: &str, tip: &str) {
    let mut v = match m.drag {
        Some((i, k, v)) if i == id && k == key => v,
        _ => cur as f32,
    };
    // a value from the file outside the range is shown clamped, not written back clamped
    let outside = !range.contains(&(cur as f32));
    let (lo, hi) = (*range.start() as f64, *range.end() as f64);
    let t = ui.horizontal(|ui| {
        let dv = unit_value(egui::DragValue::new(&mut v).range(range).speed(1.0).max_decimals(1), suffix);
        let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, key), dv, || shown(cur, suffix), reader(suffix), move |x| Some(io_set(id, &[(key, fmt_num(x.clamp(lo, hi) as f32))])));
        if !t.typing {
            quiet_units(ui, v, suffix);
        }
        t
    }).inner;
    let r = t.resp.on_hover_text(tip);
    theme::mark(ui.ctx(), format!("mech:num:{key}"), r.rect);
    if t.typing {
        return;
    }
    let taken = held(&r, &mut m.drag, id, key, v);
    let touched = r.drag_stopped();
    if taken && (!outside || touched) {
        m.drag = None;
        if v.is_finite() && (v as f64 - cur).abs() > 1e-4 {
            set(actions, id, &[(key, fmt_num(v))]);
        }
    }
}

/// A length in engine units, shown and typed in metres as the property cards do.
const LEN: &str = " ед.";
/// A speed in engine units a second, shown in metres a second.
const SPEED: &str = " ед./с";

fn unit_value<'a>(dv: egui::DragValue<'a>, suffix: &str) -> egui::DragValue<'a> {
    match suffix {
        LEN => dv.custom_formatter(|n, _| super::prop::metres(n)).custom_parser(super::prop::parse_len),
        SPEED => dv.custom_formatter(|n, _| format!("{}/с", super::prop::metres(n))).custom_parser(|t| super::prop::parse_len(t.trim().trim_end_matches("/с"))),
        s => comma(dv, s),
    }
}

/// A plain number with a decimal comma, as the rest of the editor writes it; a typed dot is taken too.
fn comma<'a>(dv: egui::DragValue<'a>, suffix: &str) -> egui::DragValue<'a> {
    let (a, b) = (suffix.to_string(), suffix.trim().to_string());
    dv.custom_formatter(move |n, d| format!("{}{a}", egui::emath::format_with_decimals_in_range(n, d).replace('.', ",")))
        .custom_parser(move |t| {
            let t = t.trim();
            let t = if b.is_empty() { t } else { t.trim_end_matches(b.as_str()) };
            super::prop::finite(&t.replace(',', "."))
        })
}

/// The engine units beside a length or speed in metres, faint.
fn quiet_units(ui: &mut egui::Ui, v: f32, suffix: &str) {
    if suffix == LEN || suffix == SPEED {
        ui.label(theme::faint(format!("{}{suffix}", crate::names::num(v as f64, 0))));
    }
}

fn chip(ui: &mut egui::Ui, u: &UiState, mark: &str, label: &str, on: bool, tip: &str) -> bool {
    chip_icon(ui, u, None, mark, label, on, tip)
}

fn chip_icon(ui: &mut egui::Ui, u: &UiState, icon: Option<crate::icons::Icon>, mark: &str, label: &str, on: bool, tip: &str) -> bool {
    let r = theme::chip(ui, &u.icons, icon, label, None, on);
    named(ui, &format!("mech:{mark}"), &r);
    r.on_hover_text(tip).clicked()
}

/// Names a widget for the port and the lessons (one a lesson step points at scrolls itself into view).
fn named(ui: &egui::Ui, name: &str, r: &egui::Response) {
    theme::mark(ui.ctx(), name.to_string(), r.rect);
}

fn with_flag(h: &Head, flag: u32, on: bool) -> String {
    let f = mech::flags(h);
    (if on { f | flag } else { f & !flag }).to_string()
}

/// «Рычаг включили», «Зона 2: OnUser1»: a moment said of the thing it happens to.
fn sentence(who: &str, moment: &str) -> String {
    match moment.strip_prefix("Когда ") {
        Some(m) => format!("{who} {m}"),
        None => format!("{who}: {moment}"),
    }
}

/// A thing's name for a row: its own name, else what it is and its number.
fn title(ix: &Index, id: u64) -> String {
    match ix.info.get(&id) {
        Some((_, _, shown)) if !shown.is_empty() => shown.clone(),
        Some((class, _, _)) => format!("{} №{id}", ix.heads.get(&id).map_or_else(|| mech::kind_of(class).word(), mech::word_of)),
        None => format!("№{id}"),
    }
}

// ------------------------------------------------------------------------------------------ cards

/// Under the card of a point entity: the door's settings, model-door conversion/controls and links.
pub fn point_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, info: Option<&crate::scene::ModelInfo>) {
    let Some(h) = ed.doc.head(id) else { return };
    let offer = crate::modeldoor::offer(&ed.doc, id, info);
    if let crate::modeldoor::Offer::AlreadyDoor { ctrl, .. } = offer {
        if let Some(ch) = ed.doc.head(ctrl) {
            theme::rule(ui);
            model_door_point_card(ui, u, actions, ctrl, &ch, id);
            count_block(ui, u, actions, ed, ctrl, &ch);
            links(ui, u, actions, ed, ctrl, &ch);
            return;
        }
    }
    let counted = matches!(mech::kind_of(h.class()), Kind::Light | Kind::Sound | Kind::Fire | Kind::Model | Kind::Effect | Kind::Door);
    if h.class().eq_ignore_ascii_case("prop_door_rotating") {
        theme::rule(ui);
        door(ui, u, actions, id, &h);
    }
    match offer {
        crate::modeldoor::Offer::CanConvert => {
            theme::rule(ui);
            model_door_offer(ui, u, actions, id, h.class().eq_ignore_ascii_case("prop_door_rotating"));
        }
        crate::modeldoor::Offer::Refused(why) => {
            theme::rule(ui);
            theme::section(ui, "Дверь из модели");
            let r = ui.add(egui::Label::new(theme::dim(why)).wrap());
            theme::mark(ui.ctx(), "mech:model_door:refused", r.rect);
        }
        crate::modeldoor::Offer::Hidden | crate::modeldoor::Offer::AlreadyDoor { .. } => {}
    }
    if h.class().eq_ignore_ascii_case(crate::ladder::CLASS) {
        super::ladder::card(ui, u, actions, ed, id);
    }
    // the pieces and the control of a set say what they do in its card
    if !swap_block(ui, u, actions, ed, Some(&h)) {
        start_off(ui, u, actions, ed, id, &h);
        if counted {
            count_block(ui, u, actions, ed, id, &h);
        }
        links(ui, u, actions, ed, id, &h);
    }
}

fn model_door_offer(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, from_prop_door: bool) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::EntDoorSwing, theme::ACCENT, &u.icons);
        theme::section(ui, if from_prop_door { "Петли у края модели" } else { "Игровой объект" });
    });
    ui.add(
        egui::Label::new(theme::faint(if from_prop_door {
            "Центр этой модели в середине, поэтому обычная дверь вращается вокруг центра. Переведите её на физические петли у края:"
        } else {
            "Сделать из модели дверь с физическими петлями у выбранного края (без двойных столкновений):"
        }))
        .wrap(),
    );
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (side, label, tip) in [
            (0usize, "Сделать дверью: петли слева", "Создаёт невидимый дверной механизм на левом крае модели и привязывает модель к нему"),
            (1usize, "Петли справа", "Создаёт невидимый дверной механизм на правом крае модели и привязывает модель к нему"),
        ] {
            if chip_icon(ui, u, Some(crate::icons::Icon::EntDoorSwing), &format!("model_door:make:{side}"), label, false, tip) {
                actions.push(Action::Mech(MechReq::ModelDoor { id, side }));
            }
        }
    });
}

fn model_door_controls(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ctrl_id: u64, ch: &Head, preview_id: u64) {
    let side = crate::modeldoor::hinge_side(ch);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Петли"));
        for (s, label, tip) in [
            (0usize, "слева", "Перенести физические петли на левый край двери"),
            (1usize, "справа", "Перенести физические петли на правый край двери"),
        ] {
            if chip(ui, u, &format!("model_door:hinge:{s}"), label, side == s, tip) && side != s {
                actions.push(Action::Mech(MechReq::ModelDoorHinge { id: ctrl_id, side: s }));
            }
        }
    });
    egui::Grid::new(("model_door_opts", ctrl_id)).num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Угол"));
        number(ui, &mut u.mech, actions, ctrl_id, "distance", mech::num(ch, "distance", 90.0), 1.0..=360.0, "°", "На сколько градусов открывается дверь");
        ui.end_row();
        ui.label(super::kb("Скорость"));
        number(ui, &mut u.mech, actions, ctrl_id, "speed", mech::num(ch, "speed", 100.0), 1.0..=1000.0, "°/с", "Градусов в секунду; 100 — обычная дверь");
        ui.end_row();
    });
    let f = mech::flags(ch);
    let rev = f & mech::SF_ROT_REVERSE != 0;
    let mut r2 = rev;
    let r = ui.checkbox(&mut r2, "В другую сторону").on_hover_text("Открывается в противоположную сторону");
    theme::mark(ui.ctx(), "mech:reverse", r.rect);
    if r2 != rev {
        set(actions, ctrl_id, &[("spawnflags", with_flag(ch, mech::SF_ROT_REVERSE, r2))]);
    }
    let use_open = f & mech::SF_DOOR_USE != 0;
    let mut u2 = use_open;
    let r = ui.checkbox(&mut u2, "Открывать по E").on_hover_text("Иначе дверь открывается только по сигналу от кнопки или зоны");
    theme::mark(ui.ctx(), "mech:model_door:use", r.rect);
    if u2 != use_open {
        set(actions, ctrl_id, &[("spawnflags", with_flag(ch, mech::SF_DOOR_USE, u2))]);
    }
    common(ui, u, actions, ctrl_id, ch, "wait", true);
    preview_button(ui, actions, preview_id);
}

fn model_door_point_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ctrl_id: u64, ch: &Head, model_id: u64) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::EntDoorSwing, theme::ACCENT, &u.icons);
        theme::section(ui, "Дверь из модели");
    });
    ui.add(egui::Label::new(theme::faint("Модель привязана к невидимому дверному механизму на выбранном крае. Красная линия в окне — петли.")).wrap());
    model_door_controls(ui, u, actions, ctrl_id, ch, model_id);
    ui.add_space(2.0);
    let r = ui.button("Открыть механизм").on_hover_text("Выбрать невидимый блок-механизм двери (func_door_rotating)");
    named(ui, "mech:model_door:open_ctrl", &r);
    if r.clicked() {
        actions.push(Action::Mech(MechReq::Select { id: ctrl_id, focus: false }));
    }
}

fn model_door_brush_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, ctrl_id: u64, ch: &Head) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::EntDoorSwing, theme::ACCENT, &u.icons);
        theme::section(ui, "Дверь из модели");
    });
    ui.add(egui::Label::new(theme::faint("Невидимый твёрдый блок-механизм двери (TOOLS/TOOLSNODRAW), за которым поворачивается модель.")).wrap());
    model_door_controls(ui, u, actions, ctrl_id, ch, ctrl_id);
    if let Some(model_id) = crate::modeldoor::model_of(&ed.doc, ctrl_id) {
        ui.add_space(2.0);
        let r = ui.button("Выбрать модель").on_hover_text("Перейти к видимой модели двери (окраска, материалы, размер)");
        named(ui, "mech:model_door:open_model", &r);
        if r.clicked() {
            actions.push(Action::Mech(MechReq::Select { id: model_id, focus: false }));
        }
    }
}

/// «Сменяемое»: the card of a set when the selection is a piece of one, else «Сделать сменяемым» and
/// «Добавить в …» for what can be a piece. Returns whether it drew a set's card.
fn swap_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, h: Option<&Head>) -> bool {
    let ix = index(&mut u.mech, ed);
    let all = crate::mechset::sets(ix.heads.iter().map(|(i, h)| (*i, h)));
    if let Some(base) = h.and_then(crate::mechset::set_of) {
        if let Some(s) = all.get(&base) {
            set_card(ui, u, actions, ed, s);
            return true;
        }
    }
    if h.is_some_and(|h| crate::mechset::Group::of(h.class()).is_none() || h.get(mech::MECH_KEY).is_some()) {
        return false;
    }
    theme::rule(ui);
    theme::section(ui, "Сменяемое");
    ui.label(theme::faint("Выбранное можно показывать и прятать кнопкой или рычагом: например, целая стена вместо разрушенной."));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        if chip_icon(ui, u, Some(crate::icons::Icon::MechSwap), "set:make", "Сделать сменяемым", false, "В начале игры будет спрятано; показать — действием кнопки или рычага") {
            actions.push(Action::Mech(MechReq::SetMake { set: None, name: None, side: 1, shown: Some(false), ents: None, brushes: None }));
        }
        for s in all.values() {
            if chip(ui, u, &format!("set:add:{}", s.base), &format!("Добавить в «{}»", s.plain), false, "Появляется и прячется вместе с ним") {
                actions.push(Action::Mech(MechReq::SetMake { set: Some(s.base.clone()), name: None, side: 1, shown: None, ents: None, brushes: None }));
            }
            if chip(ui, u, &format!("set:alt:{}", s.base), &format!("Прятать вместо «{}»", s.plain), false, "Видно, пока оно спрятано, и прячется, когда его показали: разрушенное вместо целого") {
                actions.push(Action::Mech(MechReq::SetMake { set: Some(s.base.clone()), name: None, side: 0, shown: None, ents: None, brushes: None }));
            }
        }
    });
    false
}

fn set_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, s: &crate::mechset::Set) {
    theme::rule(ui);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechSwap, theme::ACCENT, &u.icons);
        theme::section(ui, &format!("Сменяемое: {}", s.plain));
    });
    if let Some(st) = s.state {
        ui.horizontal(|ui| {
            ui.label(super::kb("Имя"));
            let (w, was) = (ui.available_width() - 8.0, s.plain.clone());
            // only the plain name: the map names of the set and every row aimed at them stay
            let t = super::typing::text(ui, super::typing::Owner::Ent(st), egui::Id::new(("mech_set_name", st)), &s.plain, |t| t.desired_width(w), move |name| {
                let name = name.trim();
                (name != was && !name.is_empty() && !name.contains(['"', '\n'])).then(|| io_set(st, &[(mech::NAME_KEY, name.to_string())]))
            });
            theme::mark(ui.ctx(), "mech:set:name", t.resp.rect);
        });
    }
    let (a, b) = (s.count(1), s.count(0));
    ui.label(theme::faint(if b > 0 {
        format!("Частей: {a}; вместо них, пока спрятано: {b}.")
    } else {
        format!("Частей: {a}. «Прятать вместо…» на другой выбранной части — она будет видна, пока это спрятано.")
    }));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("В начале игры"));
        for (on, label) in [(true, "видно"), (false, "спрятано")] {
            if chip(ui, u, &format!("set:start:{}", if on { "on" } else { "off" }), label, s.shown == on, "Каким его увидит игрок, когда карта загрузится") && s.shown != on {
                actions.push(Action::Mech(MechReq::SetStart { set: s.base.clone(), shown: on }));
            }
        }
    });
    let now = u.mech.set_view.as_ref().filter(|v| v.0 == s.base).map(|v| v.1);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Показать в окне"));
        for (side, label, tip) in [
            (Some(1u8), "когда видно", "Только то, что видно после «Показать»: так удобно строить одно на месте другого"),
            (Some(0), "когда спрятано", "Только то, что видно после «Спрятать»"),
            (None, "всё", "Обе части сразу"),
        ] {
            let key = side.map_or("all".to_string(), |v| v.to_string());
            if chip(ui, u, &format!("set:view:{key}"), label, now == Some(side) || (now.is_none() && side.is_none()), tip) {
                u.mech.set_view = Some((s.base.clone(), side));
                actions.push(Action::Mech(MechReq::SetView { set: s.base.clone(), side }));
            }
        }
    });
    let Some(st) = s.state else { return };
    let ix = index(&mut u.mech, ed).clone_view(st);
    let from_outside: Vec<_> = ix.incoming.iter().filter(|(f, _)| !s.ids_has(*f)).collect();
    if from_outside.is_empty() {
        ui.label(theme::faint(crate::cmds::fill("Кнопке или рычагу: «Добавить действие…» и {mouse:left} по любой части — «Показать», «Спрятать» или «Переключить».")));
        return;
    }
    theme::section(ui, "Что с ним делают");
    for (from, row) in from_outside {
        let (fclass, _, _) = ix.info_of(*from);
        let act = crate::mechset::SET_ACTS
            .iter()
            .find(|a| mech::act_rows(a.1).first().is_some_and(|r| r.0.eq_ignore_ascii_case(&row.input) && r.1 == row.param))
            .map_or_else(|| row.input.clone(), |a| a.0.to_string());
        let text = format!("{} → {}", sentence(&ix.title_of(*from), &mech::moment_label(&fclass, &row.event)), act.to_lowercase());
        let r = ui.add(egui::Label::new(egui::RichText::new(text).color(theme::TEXT_DIM)).sense(egui::Sense::click())).on_hover_text("Нажмите — выбрать, откуда это");
        if r.clicked() {
            actions.push(Action::Mech(MechReq::Select { id: *from, focus: false }));
        }
    }
}

/// «В начале игры: горит / не горит» of a lamp or a fire, «звучит / тихо» of a sound: off at the start, it
/// comes on by an action of a button, a lever or a zone.
fn start_off(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, h: &Head) {
    let Some(off) = mech::starts_off(h) else { return };
    theme::rule(ui);
    let (on_word, off_word) = if mech::kind_of(h.class()) == Kind::Sound { ("звучит", "тихо") } else { ("горит", "не горит") };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("В начале игры"));
        for (o, label, tip) in [(false, on_word, "Как только карта загрузилась"), (true, off_word, "Включится только действием: кнопки, рычага или зоны")] {
            if chip(ui, u, &format!("start:{}", if o { "off" } else { "on" }), label, off == o, tip) && off != o {
                actions.push(Action::Mech(MechReq::StartOff { id, off: o }));
            }
        }
    });
    if mech::kind_of(h.class()) == Kind::Light {
        let n = index(&mut u.mech, ed).lamp_names();
        if n > mech::LIGHT_STYLES {
            ui.label(egui::RichText::new(format!("Переключаемых светов уже {n}, а игра умеет только {}: лишние не будут включаться и выключаться. Дайте лампам, которые включаются вместе, одно имя.", mech::LIGHT_STYLES)).color(theme::WARN));
        } else if off || h.get("targetname").is_some_and(|n| !n.is_empty()) {
            ui.label(theme::faint(format!("Свет, который включают и выключают: {n} из {} на карте. Лампы с одним именем считаются за одну.", mech::LIGHT_STYLES)));
        }
    }
}

/// The one entity the selected blocks belong to, with its head.
pub(crate) fn brush_owner(ed: &Editor, v: &crate::brushes::BrushView) -> Option<(u64, Head)> {
    if v.ids.is_empty() || v.water.is_some() {
        return None;
    }
    let owners: HashSet<Option<u64>> = v.ids.iter().map(|s| ed.doc.solid_owner(*s).and_then(|o| o.entity())).collect();
    let one = (owners.len() == 1).then(|| owners.into_iter().next().flatten()).flatten();
    one.and_then(|id| ed.doc.head(id).map(|h| (id, h)))
}

/// Over the card of selected blocks that are a mechanism or a zone: its settings and links come first, they
/// are what the blocks are for. Returns whether it drew them.
pub fn brush_first(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, v: &crate::brushes::BrushView) -> bool {
    if let Some(p) = pair_sel(u, ed, v) {
        let Some(h) = ed.doc.head(p[0]) else { return false };
        pair_card(ui, u, actions, ed, p);
        count_block(ui, u, actions, ed, p[0], &h);
        links(ui, u, actions, ed, p[0], &h);
        theme::rule(ui);
        return true;
    }
    let Some((id, h)) = brush_owner(ed, v) else { return false };
    let kind = mech::kind_of(h.class());
    if !matches!(kind, Kind::Door | Kind::Button | Kind::Mover | Kind::Zone | Kind::Breakable | Kind::Spin) {
        return false;
    }
    let is_model_door = crate::modeldoor::is_controller(&h);
    match kind {
        Kind::Zone => zone(ui, u, actions, ed, id, &h),
        Kind::Breakable => breakable(ui, u, actions, id, &h, v),
        Kind::Spin => spin_card(ui, u, actions, id, &h),
        _ if is_model_door => model_door_brush_card(ui, u, actions, ed, id, &h),
        _ => brush_mech(ui, u, actions, id, &h, v),
    }
    if !is_model_door && matches!(kind, Kind::Door | Kind::Button | Kind::Mover | Kind::Spin) {
        look_row(ui, actions, v, if matches!(kind, Kind::Door) { "Створка" } else { "Вид" });
    }
    if matches!(kind, Kind::Door | Kind::Mover | Kind::Spin | Kind::Breakable) {
        count_block(ui, u, actions, ed, id, &h);
    }
    links(ui, u, actions, ed, id, &h);
    theme::rule(ui);
    true
}

/// Ready looks for a moving thing's blocks: a door's leaf, a lift's platform, a button.
pub const LOOKS: [(&str, &str); 4] = [("Доски", "WOOD/WOODWALL003A"), ("Брус", "WOOD/WOODBEAM001A"), ("Металл", "METAL/METALWALL001A"), ("Стекло", mech::GLASS_LOOK)];

/// The material of every side of the thing's blocks: ready ones and any from the material window.
fn look_row(ui: &mut egui::Ui, actions: &mut Actions, v: &crate::brushes::BrushView, label: &str) {
    let first = v.mats.first().map(|(m, _)| m.as_str()).unwrap_or("");
    let cur = if v.mats.iter().all(|(m, _)| m.eq_ignore_ascii_case(first)) { first } else { "" };
    let tip = crate::cmds::fill("Все стороны его блоков получат этот материал; как он двигается, не меняется. {key:edit.undo} — назад");
    if let Some(k) = super::matrow::row(ui, label, "mech:look", &LOOKS, cur, &tip, |n| Action::Mech(MechReq::Look { material: n })) {
        actions.push(Action::Mech(MechReq::Look { material: LOOKS[k].1.into() }));
    }
}

/// Under the card of plain blocks: make them a mechanism.
pub fn brush_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, v: &crate::brushes::BrushView) {
    if v.ids.is_empty() || v.water.is_some() || v.mirror.is_some() || v.screen.is_some() {
        return;
    }
    let head = brush_owner(ed, v);
    if let Some((_, h)) = head.as_ref().filter(|(_, h)| crate::mechset::set_of(h).is_some()) {
        swap_block(ui, u, actions, ed, Some(h));
        return;
    }
    theme::rule(ui);
    theme::section(ui, "Механизм");
    ui.label(theme::faint("Блоки станут одной вещью, которая в игре двигается или ломается."));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for m in mech::MECHS {
            let label = match m.key {
                "slide" | "swing" => format!("Сделать дверью: {}", if m.key == "slide" { "едет" } else { "на петлях" }),
                _ => m.label.to_string(),
            };
            let icon = match m.key {
                "lever" => Some(crate::icons::Icon::MechLever),
                "double" => Some(crate::icons::Icon::MechDouble),
                "spin" => Some(crate::icons::Icon::MechSpin),
                "turn" => Some(crate::icons::Icon::MechTurn),
                _ => None,
            };
            if chip_icon(ui, u, icon, &format!("make:{}", m.key), &label, false, m.what) {
                actions.push(Action::Mech(MechReq::Make { kind: m.key.into(), ids: None, lo: None, hi: None }));
            }
        }
    });
    super::things::any_class_block(ui, u, actions);
    let r = theme::chip(ui, &u.icons, None, "Приставить лестницу…", None, false);
    named(ui, "mech:ladder", &r);
    if super::cutout::taken(&r.on_hover_text(crate::cmds::fill("Лестница, по которой лезут вверх по этой стене: зажмите {mouse:left} у низа стены и тяните вверх"))) {
        actions.tool_req = Some(crate::actions::ToolReq::Ladder);
    }
    if head.as_ref().is_none_or(|(_, h)| h.class().eq_ignore_ascii_case("func_detail")) {
        swap_block(ui, u, actions, ed, None);
        clip_block(ui, u, actions, ed, v);
    }
    // a foreign brush entity with outputs of its own still shows them
    if let Some((id, h)) = head.filter(|(_, h)| !h.conn.is_empty()) {
        links(ui, u, actions, ed, id, &h);
    }
}

fn door(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head) {
    theme::section(ui, "Дверь");
    let dir = mech::num(h, "opendir", 0.0) as i32;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Открывается"));
        for (v, label, tip) in [
            (1, "от себя", "Только в одну сторону: от лицевой стороны двери"),
            (2, "на себя", "Только в другую сторону: к лицевой стороне двери"),
            (0, "в обе стороны", "От того, кто открывает, с какой бы стороны он ни стоял"),
        ] {
            if chip(ui, u, &format!("opendir:{v}"), label, dir == v, tip) && dir != v {
                set(actions, id, &[("opendir", v.to_string())]);
            }
        }
    });
    egui::Grid::new("door_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Угол"));
        number(ui, &mut u.mech, actions, id, "distance", mech::num(h, "distance", 90.0), 10.0..=180.0, "°", "На сколько градусов открывается");
        ui.end_row();
        ui.label(super::kb("Скорость"));
        number(ui, &mut u.mech, actions, id, "speed", mech::num(h, "speed", 100.0), 10.0..=1000.0, "°/с", "Градусов в секунду; 100 — обычная дверь");
        ui.end_row();
    });
    common(ui, u, actions, id, h, "returndelay", false);
    preview_button(ui, actions, id);
}

/// «Заперта» and «Закрывается сама через … с»: the wait key is `returndelay` on a prop door, `wait` on a
/// brush door, −1 for never.
fn common(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, wait_key: &'static str, toggle_flag: bool) {
    let locked = mech::flags(h) & mech::SF_DOOR_LOCKED != 0;
    let mut l = locked;
    let r = ui.checkbox(&mut l, "Заперта").on_hover_text("Не открывается, пока её не отопрут действием «Отпереть»");
    theme::mark(ui.ctx(), "mech:locked", r.rect);
    if l != locked {
        set(actions, id, &[("spawnflags", with_flag(h, mech::SF_DOOR_LOCKED, l))]);
    }
    let wait = mech::num(h, wait_key, -1.0);
    ui.horizontal(|ui| {
        let mut auto = wait >= 0.0;
        let r = ui.checkbox(&mut auto, "Закрывается сама через");
        theme::mark(ui.ctx(), "mech:autoclose", r.rect);
        if auto != (wait >= 0.0) {
            let mut kv = vec![(wait_key, if auto { "3".to_string() } else { "-1".to_string() })];
            // the Toggle flag keeps a brush door where it is until used again
            if toggle_flag {
                kv.push(("spawnflags", with_flag(h, mech::SF_DOOR_TOGGLE, !auto)));
            }
            set(actions, id, &kv);
        }
        // shown from the next frame: the field would clamp the −1 of «never» and write it as 0
        if wait >= 0.0 {
            number(ui, &mut u.mech, actions, id, wait_key, wait, 0.0..=600.0, " с", "Сколько секунд стоит открытой");
        }
    });
}

fn preview_button(ui: &mut egui::Ui, actions: &mut Actions, id: u64) {
    let r = ui.button("Показать движение").on_hover_text("Проиграть в окне, как она откроется и закроется");
    theme::mark(ui.ctx(), "mech:preview", r.rect);
    if r.clicked() {
        actions.push(Action::Mech(MechReq::Preview { id }));
    }
}

/// Directions a block can move: up, down, and both ways along its long side.
fn directions(lo: [f64; 3], hi: [f64; 3]) -> [(&'static str, &'static str); 4] {
    if hi[0] - lo[0] >= hi[1] - lo[1] {
        [("Вверх", "-90 0 0"), ("Вниз", "90 0 0"), ("Вбок ←", "0 180 0"), ("Вбок →", "0 0 0")]
    } else {
        [("Вверх", "-90 0 0"), ("Вниз", "90 0 0"), ("Вбок ←", "0 270 0"), ("Вбок →", "0 90 0")]
    }
}

fn same_dir(a: &str, b: &str) -> bool {
    let p = |s: &str| -> Vec<f64> { s.split_whitespace().filter_map(|t| t.parse().ok()).collect() };
    let (x, y) = (p(a), p(b));
    x.len() == 3 && y.len() == 3 && {
        let (d, e) = (mech::dir_of([x[0], x[1], x[2]]), mech::dir_of([y[0], y[1], y[2]]));
        (0..3).all(|k| (d[k] - e[k]).abs() < 1e-3)
    }
}

/// «Лифт»: how high it goes and how fast; its buttons show under «Что с ней делают».
fn lift(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, v: &crate::brushes::BrushView) {
    theme::section(ui, "Лифт");
    ui.label(theme::faint("Нажали кнопку у любой остановки — лифт едет к другой. Голубая рамка в окне — где он остановится наверху; шар на ней тянут мышью."));
    let span = mech::slide_span(v.lo, v.hi, [0.0, 0.0, 1.0]);
    egui::Grid::new("lift_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Поднимается на"));
        let mut up = match u.mech.drag {
            Some((i, "lip", x)) if i == id => x,
            _ => mech::lift_travel(h, v.lo, v.hi) as f32,
        };
        let cur_up = up as f64;
        let t = ui.horizontal(|ui| {
            let dv = unit_value(egui::DragValue::new(&mut up).range(8.0..=8192.0).speed(1.0), LEN);
            let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "travel"), dv, || shown(cur_up, LEN), reader(LEN), move |x| Some(io_set(id, &[("lip", fmt_num((span - x.clamp(8.0, 8192.0)) as f32))])));
            if !t.typing {
                quiet_units(ui, up, LEN);
            }
            t
        }).inner;
        let r = t.resp.on_hover_text("Сколько проедет вверх от нижней остановки");
        theme::mark(ui.ctx(), "mech:num:travel", r.rect);
        let taken = !t.typing && held(&r, &mut u.mech.drag, id, "lip", up);
        if taken {
            u.mech.drag = None;
            set(actions, id, &[("lip", fmt_num((span - up as f64) as f32))]);
        }
        ui.end_row();
        ui.label(super::kb("Скорость"));
        number(ui, &mut u.mech, actions, id, "speed", mech::num(h, "speed", 80.0), 8.0..=1000.0, SPEED, "Сколько проезжает за секунду");
        ui.end_row();
    });
    preview_button(ui, actions, id);
}

/// «Подъёмный мост»: which end its hinge is at, how far it rises and how fast.
fn bridge(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, v: &crate::brushes::BrushView) {
    theme::section(ui, "Подъёмный мост");
    ui.label(theme::faint("Игрок нажимает E, глядя на мост, — он поднимается или опускается; «Открыть» — поднять, «Закрыть» — опустить. Голубая рамка — мост поднятый; шар на ней тянут мышью."));
    let end = mech::bridge_end(h, v.lo, v.hi);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Петли"));
        for (at, label) in [(0, "у этого края"), (1, "у того края")] {
            if chip(ui, u, &format!("bridge:end:{at}"), label, end == at, "Красная линия в окне — петли; мост поднимается вокруг неё") && end != at {
                let (o, f) = mech::bridge_hinge(v.lo, v.hi, at);
                let keep = mech::flags(h) & !(mech::SF_ROT_X | mech::SF_ROT_Y | mech::SF_ROT_REVERSE);
                set(actions, id, &[("origin", format!("{} {} {}", fmt_num(o[0] as f32), fmt_num(o[1] as f32), fmt_num(o[2] as f32))), ("spawnflags", (keep | f).to_string())]);
            }
        }
    });
    egui::Grid::new("bridge_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Угол"));
        number(ui, &mut u.mech, actions, id, "distance", mech::num(h, "distance", 90.0), 5.0..=180.0, "°", "На сколько градусов поднимается");
        ui.end_row();
        ui.label(super::kb("Скорость"));
        number(ui, &mut u.mech, actions, id, "speed", mech::num(h, "speed", 40.0), 5.0..=500.0, "°/с", "Градусов в секунду");
        ui.end_row();
    });
    preview_button(ui, actions, id);
}

fn brush_mech(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, v: &crate::brushes::BrushView) {
    match mech::mech_kind(h) {
        "lift" => return lift(ui, u, actions, id, h, v),
        "bridge" => return bridge(ui, u, actions, id, h, v),
        _ if crate::mechspin::is_turn(h, Some((v.lo, v.hi))) => return turn_card(ui, u, actions, id, h),
        _ => {}
    }
    let class = h.class().to_ascii_lowercase();
    let (lo, hi) = (v.lo, v.hi);
    let title = match class.as_str() {
        "func_door" => "Дверь, которая едет",
        "func_door_rotating" => "Дверь на петлях",
        "func_button" => "Кнопка",
        "func_rot_button" => "Рычаг",
        _ => "Подвижная часть",
    };
    theme::section(ui, title);
    match class.as_str() {
        "func_door" | "func_movelinear" => {
            let cur = h.get("movedir").unwrap_or("0 0 0").to_string();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(super::kb("Куда"));
                for (label, d) in directions(lo, hi) {
                    if chip(ui, u, &format!("dir:{label}"), label, same_dir(&cur, d), "Стрелка в окне показывает, куда она поедет") && !same_dir(&cur, d) {
                        set(actions, id, &[("movedir", d.to_string())]);
                    }
                }
            });
            egui::Grid::new("slide_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.label(super::kb("Насколько"));
                if class == "func_door" {
                    // the engine takes the size along the way less the lip; the card speaks of the way itself
                    let d = mech::dir_of(mech::num3(h, "movedir"));
                    let span = mech::slide_span(lo, hi, d);
                    let lip = mech::num(h, "lip", 0.0);
                    let mut dist = match u.mech.drag {
                        Some((i, "lip", x)) if i == id => x,
                        _ => (span - lip) as f32,
                    };
                    let cur_d = dist as f64;
                    let top = span.max(2.0) * 2.0;
                    let t = ui.horizontal(|ui| {
                        let dv = unit_value(egui::DragValue::new(&mut dist).range(1.0..=(span.max(2.0) as f32 * 2.0)).speed(1.0), LEN);
                        let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "distance"), dv, || shown(cur_d, LEN), reader(LEN), move |x| Some(io_set(id, &[("lip", fmt_num((span - x.clamp(1.0, top)) as f32))])));
                        if !t.typing {
                            quiet_units(ui, dist, LEN);
                        }
                        t
                    }).inner;
                    let r = t.resp.on_hover_text("Сколько проедет");
                    theme::mark(ui.ctx(), "mech:num:distance", r.rect);
                    let taken = !t.typing && held(&r, &mut u.mech.drag, id, "lip", dist);
                    if taken {
                        u.mech.drag = None;
                        set(actions, id, &[("lip", fmt_num((span - dist as f64) as f32))]);
                    }
                } else {
                    number(ui, &mut u.mech, actions, id, "movedistance", mech::num(h, "movedistance", 100.0), 1.0..=8192.0, LEN, "Сколько проедет");
                }
                ui.end_row();
                ui.label(super::kb("Скорость"));
                number(ui, &mut u.mech, actions, id, "speed", mech::num(h, "speed", 100.0), 1.0..=2000.0, SPEED, "Сколько проезжает за секунду");
                ui.end_row();
            });
            if class == "func_door" {
                common(ui, u, actions, id, h, "wait", true);
                make_double(ui, u, actions, id);
            } else {
                ui.label(theme::faint("Едет по действию «Поехать» и возвращается по «Вернуться»: добавьте их кнопке или зоне."));
            }
        }
        "func_door_rotating" => {
            let o = mech::num3(h, "origin");
            let f = mech::flags(h);
            let axis = if f & mech::SF_ROT_X != 0 { 1 } else if f & mech::SF_ROT_Y != 0 { 2 } else { 0 };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(super::kb("Петли"));
                for (at, (p, ax)) in mech::hinges(lo, hi).into_iter().enumerate() {
                    let label = ["с одного края", "с другого края", "снизу", "сверху"][at];
                    let on = ax == axis && (0..3).all(|k| (p[k] - o[k]).abs() < 0.5);
                    if chip(ui, u, &format!("hinge:{at}"), label, on, "Красная линия в окне — петли") && !on {
                        actions.push(Action::Mech(MechReq::Hinge { id, at }));
                    }
                }
            });
            egui::Grid::new("swing_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                ui.label(super::kb("Угол"));
                number(ui, &mut u.mech, actions, id, "distance", mech::num(h, "distance", 90.0), 1.0..=360.0, "°", "На сколько градусов поворачивается");
                ui.end_row();
                ui.label(super::kb("Скорость"));
                number(ui, &mut u.mech, actions, id, "speed", mech::num(h, "speed", 100.0), 1.0..=1000.0, "°/с", "Градусов в секунду");
                ui.end_row();
            });
            let rev = f & mech::SF_ROT_REVERSE != 0;
            let mut r2 = rev;
            let r = ui.checkbox(&mut r2, "В другую сторону");
            theme::mark(ui.ctx(), "mech:reverse", r.rect);
            if r2 != rev {
                set(actions, id, &[("spawnflags", with_flag(h, mech::SF_ROT_REVERSE, r2))]);
            }
            common(ui, u, actions, id, h, "wait", true);
            make_double(ui, u, actions, id);
        }
        _ => {
            let lever = class == "func_rot_button";
            let switch = mech::flags(h) & mech::SF_BUTTON_TOGGLE != 0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(super::kb("Вид"));
                for (on, label, tip) in [(false, "кнопка", "Нажимается на месте"), (true, "рычаг", "Поворачивается у нижнего края, как рукоять")] {
                    if chip(ui, u, &format!("look:{}", if on { "lever" } else { "button" }), label, lever == on, tip) && lever != on {
                        let kv = mech::look_keys(h, on, lo, hi).into_iter().map(|(k, v)| (k, v.map_or(serde_json::Value::Null, serde_json::Value::String))).collect();
                        actions.push(Action::Io(IoReq::Set { id, kv }));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(super::kb("Нажимается"));
                for (on, label, tip) in [
                    (false, "каждый раз одинаково", "Каждое нажатие — «Когда нажали»"),
                    (true, "как выключатель", "Первое нажатие — «Когда включили», второе — «Когда выключили», и так по кругу"),
                ] {
                    if chip(ui, u, &format!("switch:{}", if on { "on" } else { "off" }), label, switch == on, tip) && switch != on {
                        set(actions, id, &[("spawnflags", with_flag(h, mech::SF_BUTTON_TOGGLE, on)), ("wait", if on { "-1" } else { "1" }.into())]);
                    }
                }
            });
            egui::Grid::new("button_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                if lever {
                    ui.label(super::kb("Угол"));
                    number(ui, &mut u.mech, actions, id, "distance", mech::num(h, "distance", 45.0), 5.0..=180.0, "°", "На сколько градусов поворачивается рычаг");
                    ui.end_row();
                }
                if !switch {
                    ui.label(super::kb("Снова через"));
                    number(ui, &mut u.mech, actions, id, "wait", mech::num(h, "wait", 1.0).max(0.0), 0.0..=600.0, " с", "Через сколько секунд её можно нажать снова");
                    ui.end_row();
                }
            });
            let locked = mech::flags(h) & mech::SF_DOOR_LOCKED != 0;
            let mut l = locked;
            let r = ui.checkbox(&mut l, if lever { "Заперт" } else { "Заперта" }).on_hover_text("Не нажимается, пока не отопрут");
            theme::mark(ui.ctx(), "mech:locked", r.rect);
            if l != locked {
                set(actions, id, &[("spawnflags", with_flag(h, mech::SF_DOOR_LOCKED, l))]);
            }
            let on = if lever { "него" } else { "неё" };
            ui.label(theme::faint(if switch {
                format!("Игрок нажимает E, глядя на {on}: включил — выключил. Что при этом случится — ниже, в «Что происходит».")
            } else {
                format!("Игрок нажимает E, глядя на {on}. Что при этом случится — ниже, в «Что происходит».")
            }));
            if lever {
                preview_button(ui, actions, id);
            }
            return;
        }
    }
    preview_button(ui, actions, id);
}

/// «Ломается»: what it is made of, how hard it is, what the player will see, and a glass look for glass.
fn breakable(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, v: &crate::brushes::BrushView) {
    theme::section(ui, "Ломается");
    let code = mech::num(h, "material", 1.0) as i32;
    let health = mech::num(h, "health", 1.0);
    let mat = mech::break_mat(code);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Из чего"));
        for m in mech::BREAK_MATS {
            let tip = format!("Звук и куски, на которые разлетится: {}", m.pieces);
            if chip(ui, u, &format!("break:mat:{}", m.code), m.word, m.code == code, &tip) && m.code != code {
                set(actions, id, &[("material", m.code.to_string())]);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Прочность"));
        for (at, (label, tip, hp)) in mech::STRENGTHS.iter().enumerate() {
            let on = (health - hp).abs() < 0.5;
            if chip(ui, u, &format!("break:strength:{at}"), label, on, tip) && !on {
                set(actions, id, &[("health", fmt_num(*hp as f32))]);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label(theme::faint("точнее:"));
        number(ui, &mut u.mech, actions, id, "health", health, 1.0..=10000.0, "", "Сколько урона выдержит; удар монтировкой — около 25");
    });
    if code == 0 {
        // the sides' one material, when they share it, lights its chip
        let first = v.mats.first().map(|(m, _)| m.as_str()).unwrap_or("");
        let cur = if v.mats.iter().all(|(m, _)| m.eq_ignore_ascii_case(first)) { first } else { "" };
        let ready: Vec<(&str, &str)> = std::iter::once((crate::build::roofhole::GLASSES[0].0, mech::GLASS_LOOK)).chain(crate::build::roofhole::GLASSES[1..].iter().copied()).collect();
        let tip = crate::cmds::fill("Все стороны блока получат это стекло. {key:edit.undo} — назад");
        if let Some(k) = super::matrow::row(ui, "Стекло", "mech:break:glass", &ready, cur, &tip, |n| Action::Mech(MechReq::Look { material: n })) {
            actions.push(Action::Mech(MechReq::Look { material: ready[k].1.into() }));
        }
    }
    let back = crate::mechfix::Restore::of(h);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechRestore, theme::TEXT_DIM, &u.icons);
        ui.label(super::kb("Восстанавливается"));
        let after = if let crate::mechfix::Restore::After(s) = back { s } else { 30.0 };
        for (key, label, on, tip) in [
            ("never", "никогда", back == crate::mechfix::Restore::Never, "Разбили — и больше его нет до перезапуска карты"),
            ("after", "через время", matches!(back, crate::mechfix::Restore::After(_)), "Появится снова целым через столько секунд после того, как его разбили"),
            ("button", "по кнопке", back == crate::mechfix::Restore::Button, "Появится снова, когда кнопка или рычаг скажет «Починить»"),
        ] {
            if chip(ui, u, &format!("fix:{key}"), label, on, tip) && !on {
                actions.push(Action::Mech(MechReq::Restore { id, mode: key.into(), secs: Some(after) }));
            }
        }
        if let crate::mechfix::Restore::After(s) = back {
            let mut v = s;
            let dv = comma(egui::DragValue::new(&mut v).range(1.0..=3600.0).speed(1.0), " с");
            let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "fix_secs"), dv, || shown(s as f64, " с"), reader(" с"), move |x| Some(Action::Mech(MechReq::Restore { id, mode: "after".into(), secs: Some(x.clamp(1.0, 3600.0) as f32) })));
            let r = t.resp;
            theme::mark(ui.ctx(), "mech:fix:secs", r.rect);
            if !t.typing && committed(&r) && (v - s).abs() > 0.01 {
                actions.push(Action::Mech(MechReq::Restore { id, mode: "after".into(), secs: Some(v) }));
            }
        }
    });
    if back == crate::mechfix::Restore::Button {
        ui.label(theme::faint(crate::cmds::fill("Кнопке или рычагу: «Добавить действие…», {mouse:left} по нему — «Починить».")));
    }
    if back != crate::mechfix::Restore::Never {
        let r = ui.label(egui::RichText::new("Вернётся, даже если на этом месте кто-то стоит: игрок может застрять. Ставьте там, где не ходят, или чините по кнопке, когда рядом пусто.").color(theme::WARN));
        theme::mark(ui.ctx(), "mech:fix:warn", r.rect);
    }
    ui.label(theme::faint(format!("В игре: когда наберёт {} урона, разлетится — {}. Что при этом случится — ниже, «Когда разбили».", fmt_num(health as f32), mat.map_or("куски", |m| m.pieces))));
    let r = ui.button("Показать, как разобьётся").on_hover_text("Проиграть в окне, как он разлетится на куски");
    theme::mark(ui.ctx(), "mech:preview", r.rect);
    if r.clicked() {
        actions.push(Action::Mech(MechReq::Preview { id }));
    }
}

fn zone(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, h: &Head) {
    use crate::mechzone::ZoneKind as Z;
    theme::section(ui, "Зона");
    let kind = Z::of(h.class()).unwrap_or(Z::Tell);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Что делает"));
        use crate::icons::Icon;
        for (k, icon, label, tip) in [
            (Z::Tell, None, "сообщает", "Только срабатывает: что при этом случится — ниже, «Что происходит»"),
            (Z::Hurt, Some(Icon::MechZoneHurt), "наносит урон", "Отнимает здоровье у того, кто в ней стоит"),
            (Z::Push, Some(Icon::MechZonePush), "выталкивает", "Толкает в одну сторону: вверх, как прыжковая площадка, или вбок"),
            (Z::Carry, Some(Icon::MechZoneCarry), "переносит", "Вошёл — и оказался в другом месте: у точки прибытия"),
        ] {
            if chip_icon(ui, u, icon, &format!("zone:kind:{}", k.key()), label, kind == k, tip) && kind != k {
                actions.push(Action::Mech(MechReq::ZoneKind { id, kind: k.key().into() }));
            }
        }
    });
    match kind {
        Z::Tell => ui.label(theme::faint("Невидимая в игре. Срабатывает, когда в неё входят; что при этом происходит — ниже.")),
        Z::Hurt => {
            ui.horizontal(|ui| {
                ui.label(super::kb("Урон в секунду"));
                let v = mech::num(h, "damage", 20.0);
                number(ui, &mut u.mech, actions, id, "damage", v, 1.0..=1000.0, "", "Здоровье игрока — 100; 1000 — сразу насмерть");
            });
            ui.label(theme::faint("Невидимая в игре; пока в ней стоят, отнимает здоровье."))
        }
        Z::Push => {
            ui.horizontal(|ui| {
                ui.label(super::kb("Сила"));
                let v = mech::num(h, "speed", 400.0);
                number(ui, &mut u.mech, actions, id, "speed", v, 10.0..=4000.0, SPEED, "Скорость, которую получает игрок; 7,6 м/с — высокий прыжок");
            });
            let dir = h.get("pushdir").unwrap_or("0 0 0").to_string();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                ui.label(super::kb("Куда"));
                for (key, word, v) in crate::mechzone::PUSH_DIRS {
                    let on = dir.split_whitespace().map(|x| x.parse::<f64>().unwrap_or(0.0)).eq(v.split(' ').map(|x| x.parse::<f64>().unwrap_or(0.0)));
                    if chip(ui, u, &format!("zone:dir:{key}"), word, on, "Красная и зелёная оси — как у стрелок в окне") && !on {
                        set(actions, id, &[("pushdir", v.to_string())]);
                    }
                }
            });
            ui.label(theme::faint("Невидимая в игре; толкает всех, кто в неё вошёл."))
        }
        Z::Carry => {
            let dest = crate::mechzone::dest_of(&ed.doc, h);
            ui.horizontal_wrapped(|ui| {
                ui.label(super::kb("Куда"));
                match dest {
                    Some(d) => {
                        let r = ui.button("Точка прибытия — выбрать").on_hover_text("Выбрать её и передвинуть туда, где игрок должен оказаться");
                        named(ui, "mech:zone:dest", &r);
                        if r.clicked() {
                            actions.push(Action::Mech(MechReq::Select { id: d, focus: true }));
                        }
                    }
                    None => {
                        ui.label(theme::faint("нет точки прибытия"));
                    }
                }
            });
            ui.label(theme::faint("Невидимая в игре. Вошёл — оказался у точки прибытия, лицом туда, куда она смотрит."))
        }
    };
    let once = h.class().eq_ignore_ascii_case("trigger_once");
    if kind == Z::Tell {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            ui.label(super::kb("Срабатывает"));
            if chip(ui, u, "zone:many", "каждый раз", !once, "Каждый раз, когда в неё входят") && once {
                set(actions, id, &[("classname", "trigger_multiple".into()), ("wait", "1".into())]);
            }
            if chip(ui, u, "zone:once", "один раз", once, "Только в первый раз; потом зона исчезает") && !once {
                set(actions, id, &[("classname", "trigger_once".into())]);
            }
        });
    }
    let all = mech::flags(h) & mech::SF_TRIGGER_ALL != 0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("На кого"));
        if chip(ui, u, "zone:players", "игроки", !all, "Только игроки") && all {
            set(actions, id, &[("spawnflags", with_flag(h, mech::SF_TRIGGER_ALL, false))]);
        }
        if chip(ui, u, "zone:all", "всё", all, "Игроки, NPC и предметы") && !all {
            set(actions, id, &[("spawnflags", with_flag(h, mech::SF_TRIGGER_ALL | mech::SF_TRIGGER_CLIENTS, true))]);
        }
    });
    super::things::zone_more(ui, u, actions, ed, id, h);
}

// ------------------------------------------------------------------------------------------ links

fn links(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, h: &Head) {
    let moments = mech::moments_of(h);
    let moments = moments.as_slice();
    let mut ix = index(&mut u.mech, ed).clone_view(id);
    // the rows that bring a breakable back belong to «Восстанавливается», not to what the player sets up
    if let Some(fix) = crate::mechfix::fix_relay(&ed.doc, h).and_then(|r| ed.doc.head(r)).and_then(|r| r.get("targetname").map(str::to_string)) {
        ix.links.retain(|l| !l.row.target.eq_ignore_ascii_case(&fix));
    }
    let kind = mech::kind_of(h.class());
    if moments.is_empty() && ix.links.is_empty() && ix.incoming.is_empty() && kind == Kind::Other && mech::shown_name(h).is_empty() {
        return;
    }
    theme::rule(ui);
    // the plain name; the map name follows it, and so does every link to the thing
    ui.horizontal(|ui| {
        ui.label(super::kb("Имя"));
        let cur = mech::shown_name(h);
        let (w, was) = (ui.available_width() - 8.0, cur.clone());
        let t = super::typing::text(ui, super::typing::Owner::Ent(id), egui::Id::new(("mech_name", id)), &cur, |t| t.hint_text("без имени").desired_width(w), move |name| {
            let name = name.trim();
            (name != was && !name.is_empty()).then(|| Action::Mech(MechReq::Rename { id, name: name.to_string() }))
        });
        theme::mark(ui.ctx(), "mech:name", t.resp.rect);
    });
    if !moments.is_empty() || !ix.links.is_empty() {
        theme::section(ui, "Что происходит");
        if ix.links.is_empty() {
            ui.label(theme::faint(crate::cmds::fill("Пока ничего. «Добавить действие» — и нажмите {mouse:left} в окне по вещи, с которой это сделать.")));
        }
        let who = {
            let w = mech::shown_name(h);
            if w.is_empty() { mech::word_of(h).to_string() } else { w }
        };
        for l in &ix.links {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 2.0);
                ui.label(egui::RichText::new(format!("{} →", sentence(&who, &l.moment))).color(theme::TEXT_DIM));
                let broken = l.targets.is_empty() && !l.row.target.starts_with('!');
                let t = egui::RichText::new(&l.target_name).color(if broken { theme::WARN } else { theme::ACCENT });
                let r = ui.add(egui::Label::new(t).sense(egui::Sense::click())).on_hover_text(if broken { "Такой вещи на карте нет" } else { "Нажмите — выбрать её" });
                theme::mark(ui.ctx(), format!("mech:link:{}:target", l.index), r.rect);
                if r.clicked() && l.targets.len() == 1 {
                    actions.push(Action::Mech(MechReq::Select { id: l.targets[0], focus: false }));
                }
                ui.add_space(-4.0);
                let mut act = format!(": {}", l.act.to_lowercase());
                if l.row.delay_s() > 0.0 {
                    act.push_str(&format!(" через {} с", fmt_num(l.row.delay_s())));
                }
                ui.label(act);
                let x = ui.small_button("×").on_hover_text("Убрать это действие");
                theme::mark(ui.ctx(), format!("mech:link:{}:remove", l.index), x.rect);
                if x.clicked() {
                    actions.push(Action::Mech(MechReq::Unlink { from: id, index: l.index }));
                }
            });
        }
        if !moments.is_empty() {
            add_row(ui, u, actions, ed, id, moments);
        }
    }
    // a counter's rows are read in «По счёту»
    let counters: Vec<u64> = ix.incoming.iter().map(|x| x.0).filter(|f| ix.info_of(*f).0.eq_ignore_ascii_case(crate::mechcount::CLASS)).collect();
    ix.incoming.retain(|(f, _)| !counters.contains(f));
    if !ix.incoming.is_empty() {
        theme::section(ui, "Что с ней делают");
        let own_acts = mech::acts_of(h);
        for (from, row) in &ix.incoming {
            let (fclass, _, _) = ix.info_of(*from);
            let act = own_acts
                .iter()
                .find(|a| mech::act_rows(a.1).first().is_some_and(|r| r.0.eq_ignore_ascii_case(&row.input) && r.1 == row.param))
                .map_or_else(|| mech::act_label_row(h.class(), &row.input, &row.param), |a| a.0.to_string());
            let text = format!("{} → {}", sentence(&ix.title_of(*from), &mech::moment_label(&fclass, &row.event)), act.to_lowercase());
            let r = ui.add(egui::Label::new(egui::RichText::new(text).color(theme::TEXT_DIM)).sense(egui::Sense::click())).on_hover_text("Нажмите — выбрать, откуда это");
            if r.clicked() {
                actions.push(Action::Mech(MechReq::Select { id: *from, focus: false }));
            }
        }
    }
    if !ix.links.is_empty() {
        egui::CollapsingHeader::new(theme::faint("Подробно")).id_salt(("mech_raw", id)).show(ui, |ui| {
            for l in &ix.links {
                let r = &l.row;
                let mut t = format!("{} → {} · {}", r.event, r.target, r.input);
                if !r.param.is_empty() {
                    t.push_str(&format!(" ({})", r.param));
                }
                t.push_str(&format!(" · {} с · {}", r.delay, if r.times == "-1" { "всегда".to_string() } else { format!("{} раз", r.times) }));
                ui.label(egui::RichText::new(t).monospace().size(11.5));
            }
        });
    }
}

fn add_row(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, moments: &[mech::Moment]) {
    if u.mech.moment >= moments.len() {
        u.mech.moment = 0;
    }
    if let Some((from, _)) = &u.mech.pick {
        if *from == id {
            let got = u.mech.chosen.as_ref().filter(|c| c.0 == id).map_or(0, |c| c.2.len());
            ui.label(egui::RichText::new(crate::cmds::fill("{mouse:left} в окне по вещи, с которой это сделать; Shift + {mouse:left} — по нескольким")).color(theme::ACCENT));
            if got > 0 {
                ui.label(theme::faint(format!("Уже выбрано: {got}")));
            }
            let r = ui.button(if got > 0 { "Готово" } else { "Отмена" });
            theme::mark(ui.ctx(), "mech:pick:cancel", r.rect);
            if r.clicked() {
                u.mech.pick = None;
                u.mech.hover = None;
            }
            return;
        }
    }
    if let Some((from, event, list)) = u.mech.chosen.clone().filter(|c| !c.2.is_empty()) {
        if from == id {
            let ix = index(&mut u.mech, ed);
            let mut who: Vec<String> = list.iter().take(3).map(|t| title(ix, *t)).collect();
            if list.len() > 3 {
                who.push(format!("ещё {}", list.len() - 3));
            }
            let who = who.join(", ");
            let class = ed.doc.head(id).map(|h| h.class().to_string()).unwrap_or_default();
            ui.label(format!("{} → {who} → что сделать?", mech::moment_label(&class, &event)));
            // only what every chosen thing can do
            let all: Vec<Vec<mech::Act>> = list.iter().map(|t| ed.doc.head(*t).map(|h| mech::acts_of(&h)).unwrap_or_default()).collect();
            let common: Vec<mech::Act> = all[0].iter().copied().filter(|a| all.iter().all(|l| l.iter().any(|b| b.1 == a.1))).collect();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for (label, input) in common {
                    let tip = if input.split('+').count() > 1 { "Видно и твёрдо — или не видно и сквозь проходят" } else { "" };
                    if chip(ui, u, &format!("act:{input}"), label, false, tip) {
                        let delay = (u.mech.delay > 0.0).then_some(u.mech.delay);
                        actions.push(Action::Mech(MechReq::Link { from, event: event.clone(), to: list[0], more: list[1..].to_vec(), input: input.into(), delay }));
                        u.mech.chosen = None;
                    }
                }
            });
            if list.iter().any(|t| ed.doc.head(*t).is_some_and(|h| h.class().eq_ignore_ascii_case("prop_static"))) {
                ui.label(theme::faint("Неподвижная модель станет управляемой: в игре её можно будет показать и спрятать."));
            }
            ui.horizontal(|ui| {
                let m = ui.button("Ещё вещь…").on_hover_text("То же действие сразу с несколькими вещами");
                theme::mark(ui.ctx(), "mech:chosen:more", m.rect);
                if m.clicked() {
                    u.mech.pick = Some((from, event.clone()));
                }
                ui.label(super::kb("Через"));
                let r = ui.add(comma(egui::DragValue::new(&mut u.mech.delay).range(0.0..=600.0).speed(0.1).max_decimals(1), " с"));
                theme::mark(ui.ctx(), "mech:delay", r.rect);
                let c = ui.button("Отмена");
                theme::mark(ui.ctx(), "mech:chosen:cancel", c.rect);
                if c.clicked() {
                    u.mech.chosen = None;
                }
            });
            return;
        }
    }
    if moments.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for (i, (label, _)) in moments.iter().enumerate() {
                if chip(ui, u, &format!("moment:{i}"), label, u.mech.moment == i, "Когда это случится") {
                    u.mech.moment = i;
                }
            }
        });
    }
    let r = ui.button(format!("Добавить действие: {}…", moments[u.mech.moment].0.to_lowercase()));
    named(ui, "mech:add", &r);
    if r.clicked() {
        u.mech.pick = Some((id, moments[u.mech.moment].1.to_string()));
        u.mech.chosen = None;
        u.mech.delay = 0.0;
    }
}

/// What the card shows of one thing's links, copied out of the index so the UI state can change.
pub struct View {
    pub links: Vec<mech::Link>,
    pub incoming: Vec<(u64, crate::outputs::Output)>,
    info: Vec<(u64, (String, String, String))>,
}

impl View {
    fn info_of(&self, id: u64) -> (String, String, String) {
        self.info.iter().find(|x| x.0 == id).map(|x| x.1.clone()).unwrap_or_default()
    }

    fn title_of(&self, id: u64) -> String {
        match self.info.iter().find(|x| x.0 == id) {
            Some((_, (_, _, shown))) if !shown.is_empty() => shown.clone(),
            Some((_, (class, _, _))) if class.eq_ignore_ascii_case("func_rot_button") => format!("Рычаг №{id}"),
            Some((_, (class, _, _))) => format!("{} №{id}", mech::kind_of(class).word()),
            None => format!("№{id}"),
        }
    }
}

impl Index {
    pub fn clone_view(&self, id: u64) -> View {
        let incoming = self.incoming(id);
        let info = incoming.iter().filter_map(|(f, _)| self.info.get(f).map(|i| (*f, i.clone()))).collect();
        View { links: self.links(id), incoming, info }
    }
}

// ------------------------------------------------------------------------------------------ the view

/// While a target is being chosen, clicks in the view choose it; returns true when the click was taken.
pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, pressed: bool, esc: bool) -> bool {
    if let Some(taken) = count_pick(world, ray, over_ui, pressed, esc) {
        return taken;
    }
    if pressed && !over_ui && axis_ring(world, ray) {
        return true;
    }
    if let Some(taken) = end_grip(world, ray, over_ui, pressed, esc) {
        return taken;
    }
    let Some((from, event)) = world.resource::<UiState>().mech.pick.clone() else { return false };
    if esc {
        let mut u = world.resource_mut::<UiState>();
        u.mech.pick = None;
        u.mech.hover = None;
        return true;
    }
    let target = match ray {
        Some((p, r)) if !over_ui => target_at(world, p, r),
        _ => None,
    };
    let shift = {
        let k = world.resource::<ButtonInput<KeyCode>>();
        k.pressed(KeyCode::ShiftLeft) || k.pressed(KeyCode::ShiftRight)
    };
    let mut u = world.resource_mut::<UiState>();
    u.mech.hover = target;
    if !pressed || over_ui {
        return false;
    }
    if let Some(t) = target {
        // «Ещё вещь…» or Shift: the same action for one more thing
        match &mut u.mech.chosen {
            Some((f, e, list)) if *f == from && *e == event => {
                if !list.contains(&t) {
                    list.push(t);
                }
            }
            _ => u.mech.chosen = Some((from, event, vec![t])),
        }
        if !shift {
            u.mech.pick = None;
            u.mech.hover = None;
        }
    }
    true
}

/// While the presses of «По счёту» are chosen, a click on a button, a lever or a zone takes it (again: lets it
/// go); one of N presses ends the choice at once.
fn count_pick(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, pressed: bool, esc: bool) -> Option<bool> {
    let (tid, all, _) = world.resource::<UiState>().mech.count_pick.clone()?;
    if esc {
        let mut u = world.resource_mut::<UiState>();
        u.mech.count_pick = None;
        u.mech.hover = None;
        return Some(true);
    }
    let target = match ray {
        Some((p, r)) if !over_ui => target_at(world, p, r),
        _ => None,
    }
    .filter(|t| *t != tid && world.resource::<Editor>().doc.head(*t).is_some_and(|h| crate::mechcount::can_feed(&h)));
    world.resource_mut::<UiState>().mech.hover = target;
    if !pressed || over_ui {
        return Some(false);
    }
    let Some(t) = target else { return Some(true) };
    if all {
        let mut u = world.resource_mut::<UiState>();
        if let Some(c) = u.mech.count_pick.as_mut() {
            if let Some(i) = c.2.iter().position(|x| *x == t) {
                c.2.remove(i);
            } else {
                c.2.push(t);
            }
        }
    } else {
        let mut u = world.resource_mut::<UiState>();
        u.mech.count_pick = None;
        u.mech.hover = None;
        world.resource_mut::<Actions>().push(Action::Mech(MechReq::Count { id: tid, sources: vec![t], all: false, n: None, act: None, reset: None, remove: false }));
    }
    Some(true)
}

/// A press on one of the axis rings of the selected spinning or turning part turns it about that axis.
fn axis_ring(world: &mut World, ray: Option<(Vec2, Ray3d)>) -> bool {
    let shown = matches!(world.resource::<UiState>().tool, super::Tool::Select | super::Tool::Move | super::Tool::Rotate) && world.resource::<UiState>().mech.pick.is_none();
    let Some((id, c, r, now)) = world.get_resource::<mech::Lines>().and_then(|l| l.rings).filter(|_| shown) else { return false };
    let Some((_, ray)) = ray else { return false };
    let src = |v: Vec3| {
        let s = crate::scene::to_source(v);
        [s[0] as f64, s[1] as f64, s[2] as f64]
    };
    let Some(a) = crate::mechspin::ring_at(c, r, src(ray.origin), src(*ray.direction)) else { return false };
    if a != now {
        world.resource_mut::<Actions>().push(Action::Mech(MechReq::Axis { id, axis: crate::mechspin::axis_key(a).into() }));
    }
    true
}

/// The thing under a window point: an icon, a model, or the blocks of a brush entity, the nearest.
fn target_at(world: &World, p: Vec2, r: Ray3d) -> Option<u64> {
    let (c, markers) = super::overlay::candidates_split(world, p, Some(r));
    let ed = world.resource::<Editor>();
    let real = |id: &u64| ed.doc.head(*id).is_some_and(|h| !h.class().eq_ignore_ascii_case("worldspawn"));
    if markers > 0 {
        return c.iter().find(|id| real(id)).copied();
    }
    let model = editor::cast(world, r.origin, *r.direction, &Default::default(), true).filter(|h| h.id.is_some()).map(|h| (h.id.unwrap(), h.t as f64));
    let (o, d) = (crate::scene::to_source(r.origin), crate::scene::to_source(*r.direction));
    let brush = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.ray([o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64], &HashSet::new(), false));
    let brush = brush.and_then(|(s, t)| ed.doc.solid_owner(s).and_then(|o| o.entity()).map(|e| (e, t)));
    match (model, brush) {
        (Some(m), Some(b)) => Some(if b.1 < m.1 { b.0 } else { m.0 }),
        (Some(m), None) => Some(m.0),
        (None, Some(b)) => Some(b.0),
        (None, None) => None,
    }
    .filter(real)
}

/// A mark over every zone that does something on its own: its kind's icon on a tinted disc.
pub fn zone_marks(ctx: &egui::Context, u: &UiState, cam: &Camera, gt: &GlobalTransform, view_rect: egui::Rect, quiet: bool) {
    use crate::mechzone::ZoneKind as Z;
    if u.mech.helpers_off || u.mech.zones.is_empty() {
        return;
    }
    if quiet {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "zone_marks".into()));
        let g = p.layout_no_wrap(format!("Зон на карте: {} — видны в режиме «Игровое»", u.mech.zones.len()), egui::FontId::proportional(12.5), theme::TEXT_DIM);
        let r = egui::Rect::from_min_size(egui::pos2(view_rect.left() + 12.0, view_rect.bottom() - 70.0), g.size() + egui::vec2(12.0, 8.0));
        theme::over_view_box(&p, r, 4.0);
        p.galley(r.min + egui::vec2(6.0, 4.0), g, theme::TEXT_DIM);
        theme::mark(ctx, "mech:zones:quiet", r);
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "zone_marks".into())).with_clip_rect(view_rect);
    let (fwd, eye) = (gt.forward().as_vec3(), gt.translation());
    for (_, lo, hi, kind) in &u.mech.zones {
        let (icon, tint) = match kind {
            Z::Tell => continue,
            Z::Hurt => (crate::icons::Icon::MechZoneHurt, egui::Color32::from_rgb(200, 60, 50)),
            Z::Push => (crate::icons::Icon::MechZonePush, egui::Color32::from_rgb(60, 130, 200)),
            Z::Carry => (crate::icons::Icon::MechZoneCarry, egui::Color32::from_rgb(140, 80, 200)),
        };
        let top = Vec3::from_array(crate::scene::to_bevy32([((lo[0] + hi[0]) / 2.0) as f32, ((lo[1] + hi[1]) / 2.0) as f32, (hi[2] + 8.0) as f32]));
        if (top - eye).dot(fwd) <= 0.0 {
            continue;
        }
        let Ok(s) = cam.world_to_viewport(gt, top) else { continue };
        let q = egui::pos2(s.x / u.zoom, s.y / u.zoom);
        if !view_rect.contains(q) {
            continue;
        }
        p.circle_filled(q, 12.0, tint.gamma_multiply(0.85));
        p.circle_stroke(q, 12.0, egui::Stroke::new(1.0, egui::Color32::from_white_alpha(140)));
        crate::icons::paint(&p, egui::Rect::from_center_size(q, egui::vec2(16.0, 16.0)), icon, egui::Color32::WHITE, &u.icons);
    }
}

// ------------------------------------------------------------------------------------------ pair, spin, count

/// Keys of several things as one undo step: for each thing its own list; None takes a key away.
fn set_each(actions: &mut Actions, sets: Vec<(u64, Vec<(&str, Option<String>)>)>) {
    let sets = sets
        .into_iter()
        .map(|(id, kv)| (id, kv.into_iter().map(|(k, v)| (k.to_string(), v.map_or(serde_json::Value::Null, serde_json::Value::String))).collect::<serde_json::Map<_, _>>()))
        .collect();
    actions.push(Action::Mech(MechReq::Keys { sets }));
}

/// Both leaves of a double door are selected, or one of them: the pair, the lower id first.
fn pair_sel(u: &mut UiState, ed: &Editor, v: &crate::brushes::BrushView) -> Option<[u64; 2]> {
    if v.ids.is_empty() || v.water.is_some() {
        return None;
    }
    let owners: HashSet<Option<u64>> = v.ids.iter().map(|s| ed.doc.solid_owner(*s).and_then(|o| o.entity())).collect();
    if let Some(p) = crate::mechpair::owners_pair(&ed.doc, &owners) {
        return Some(p);
    }
    let one = (owners.len() == 1).then(|| owners.into_iter().next().flatten()).flatten()?;
    let o = crate::mechpair::pair_of(index(&mut u.mech, ed), one)?;
    Some([one.min(o), one.max(o)])
}

/// «Сделать двустворчатой» under a single door's settings.
fn make_double(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64) {
    if chip_icon(ui, u, Some(crate::icons::Icon::MechDouble), "pair:make", "Сделать двустворчатой", false, "Дверь разрежется пополам: две створки откроются вместе, в разные стороны") {
        actions.push(Action::Mech(MechReq::Pair { id }));
    }
}

/// A number shared by both leaves: dragged, it is written to both when the drag ends.
#[allow(clippy::too_many_arguments)]
fn pair_number(ui: &mut egui::Ui, m: &mut MechUi, actions: &mut Actions, p: [u64; 2], key: &'static str, cur: f64, range: std::ops::RangeInclusive<f32>, suffix: &str, tip: &str) {
    let mut v = match m.drag {
        Some((i, k, v)) if i == p[0] && k == key => v,
        _ => cur as f32,
    };
    let (lo, hi) = (*range.start() as f64, *range.end() as f64);
    let t = ui.horizontal(|ui| {
        let dv = unit_value(egui::DragValue::new(&mut v).range(range).speed(1.0).max_decimals(1), suffix);
        let write = move |x: f64| {
            let x = fmt_num(x.clamp(lo, hi) as f32);
            let sets = p.iter().map(|i| (*i, [(key.to_string(), serde_json::Value::String(x.clone()))].into_iter().collect::<serde_json::Map<_, _>>())).collect();
            Some(Action::Mech(MechReq::Keys { sets }))
        };
        let t = super::typing::num(ui, super::typing::Owner::Ent(p[0]), typed_id(p[0], key), dv, || shown(cur, suffix), reader(suffix), write);
        if !t.typing {
            quiet_units(ui, v, suffix);
        }
        t
    }).inner;
    let r = t.resp.on_hover_text(tip);
    theme::mark(ui.ctx(), format!("mech:num:{key}"), r.rect);
    if t.typing {
        return;
    }
    let taken = held(&r, &mut m.drag, p[0], key, v);
    if taken {
        m.drag = None;
        if (v as f64 - cur).abs() > 1e-4 {
            set_each(actions, p.iter().map(|i| (*i, vec![(key, Some(fmt_num(v)))])).collect());
        }
    }
}

/// «Двустворчатая дверь»: how the leaves open, how far and how fast, the lock and the auto close — for both.
fn pair_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, p: [u64; 2]) {
    let (Some(ha), Some(hb)) = (ed.doc.head(p[0]), ed.doc.head(p[1])) else { return };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechDouble, theme::ACCENT, &u.icons);
        theme::section(ui, "Двустворчатая дверь");
    });
    let swing = crate::mechpair::swings(&ha);
    ui.label(theme::faint(if swing {
        "Две створки открываются вместе, в разные стороны. Красные линии в окне — петли у краёв проёма."
    } else {
        "Две створки разъезжаются в стороны и съезжаются вместе."
    }));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Створки"));
        for (on, label, tip) in [(true, "на петлях", "Поворачиваются на петлях у краёв проёма"), (false, "разъезжаются", "Отъезжают в стороны, в стены")] {
            if chip(ui, u, &format!("pair:kind:{}", if on { "swing" } else { "slide" }), label, swing == on, tip) && swing != on {
                actions.push(Action::Mech(MechReq::PairKind { id: p[0], swing: on }));
            }
        }
    });
    egui::Grid::new("pair_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        if swing {
            ui.label(super::kb("Угол"));
            pair_number(ui, &mut u.mech, actions, p, "distance", mech::num(&ha, "distance", 90.0), 10.0..=180.0, "°", "На сколько градусов открывается каждая створка");
            ui.end_row();
            ui.label(super::kb("Скорость"));
            pair_number(ui, &mut u.mech, actions, p, "speed", mech::num(&ha, "speed", 100.0), 10.0..=1000.0, "°/с", "Градусов в секунду; 100 — обычная дверь");
        } else {
            ui.label(super::kb("Скорость"));
            pair_number(ui, &mut u.mech, actions, p, "speed", mech::num(&ha, "speed", 100.0), 1.0..=2000.0, SPEED, "Сколько проезжает за секунду");
        }
        ui.end_row();
    });
    if swing {
        let rev = mech::flags(&ha) & mech::SF_ROT_REVERSE != 0;
        let mut r2 = rev;
        let r = ui.checkbox(&mut r2, "В другую сторону").on_hover_text("Обе створки откроются на другую сторону проёма");
        theme::mark(ui.ctx(), "mech:reverse", r.rect);
        if r2 != rev {
            // each leaf turns the other way: they stay mirrored
            set_each(actions, [(p[0], &ha), (p[1], &hb)].into_iter().map(|(i, h)| (i, vec![("spawnflags", Some((mech::flags(h) ^ mech::SF_ROT_REVERSE).to_string()))])).collect());
        }
    }
    let locked = mech::flags(&ha) & mech::SF_DOOR_LOCKED != 0;
    let mut l = locked;
    let r = ui.checkbox(&mut l, "Заперта").on_hover_text("Не открывается, пока её не отопрут действием «Отпереть»");
    theme::mark(ui.ctx(), "mech:locked", r.rect);
    if l != locked {
        set_each(actions, [(p[0], &ha), (p[1], &hb)].into_iter().map(|(i, h)| (i, vec![("spawnflags", Some(with_flag(h, mech::SF_DOOR_LOCKED, l)))])).collect());
    }
    let wait = mech::num(&ha, "wait", -1.0);
    ui.horizontal(|ui| {
        let mut auto = wait >= 0.0;
        let r = ui.checkbox(&mut auto, "Закрывается сама через");
        theme::mark(ui.ctx(), "mech:autoclose", r.rect);
        if auto != (wait >= 0.0) {
            set_each(
                actions,
                [(p[0], &ha), (p[1], &hb)].into_iter().map(|(i, h)| (i, vec![("wait", Some(if auto { "3" } else { "-1" }.to_string())), ("spawnflags", Some(with_flag(h, mech::SF_DOOR_TOGGLE, !auto)))])).collect(),
            );
        }
        if wait >= 0.0 {
            pair_number(ui, &mut u.mech, actions, p, "wait", wait, 0.0..=600.0, " с", "Сколько секунд стоит открытой");
        }
    });
    ui.label(theme::faint("Игрок нажимает E, глядя на любую створку, — открываются обе. Кнопке или зоне хватит одного действия «Открыть»."));
    preview_button(ui, actions, p[0]);
}

/// A speed in turns per minute; the key holds degrees per second.
fn rpm_number(ui: &mut egui::Ui, m: &mut MechUi, actions: &mut Actions, id: u64, h: &Head) {
    let key = crate::mechspin::speed_key(h);
    let cur = crate::mechspin::rpm(h);
    let mut v = match m.drag {
        Some((i, k, v)) if i == id && k == "rpm" => v,
        _ => cur as f32,
    };
    let dv = comma(egui::DragValue::new(&mut v).range(0.5..=600.0).speed(0.2).max_decimals(1), " об/мин");
    let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "rpm"), dv, || shown(cur, " об/мин"), reader(" об/мин"), move |x| {
        Some(io_set(id, &[(key, fmt_num((x.clamp(0.5, 600.0) * crate::mechspin::DEG_PER_RPM) as f32))]))
    });
    let r = t.resp.on_hover_text("Оборотов в минуту: 10 — колесо мельницы, 300 — вентилятор");
    theme::mark(ui.ctx(), "mech:num:rpm", r.rect);
    if t.typing {
        return;
    }
    let taken = held(&r, &mut m.drag, id, "rpm", v);
    if taken {
        m.drag = None;
        if (v as f64 - cur).abs() > 1e-3 {
            set(actions, id, &[(key, fmt_num((v as f64 * crate::mechspin::DEG_PER_RPM) as f32))]);
        }
    }
}

/// «Ось»: the chips say what the rings in the view say.
fn axis_row(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head) {
    let now = crate::mechspin::axis(h);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Ось"));
        for (a, label, tip) in [(0, "синяя, вверх", "Крутится, как карусель"), (1, "красная", "Вокруг красной оси, как колесо"), (2, "зелёная", "Вокруг зелёной оси, как колесо")] {
            if chip(ui, u, &format!("axis:{}", crate::mechspin::axis_key(a)), label, now == a, tip) && now != a {
                actions.push(Action::Mech(MechReq::Axis { id, axis: crate::mechspin::axis_key(a).into() }));
            }
        }
    });
    ui.label(theme::faint(crate::cmds::fill("Яркое кольцо в окне — ось, вокруг которой она крутится. {mouse:left} по другому кольцу на вещи в окне меняет ось.")));
}

/// «Крутится»: axis, speed, whether it spins from the start, which way.
fn spin_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechSpin, theme::ACCENT, &u.icons);
        theme::section(ui, "Крутится");
    });
    axis_row(ui, u, actions, id, h);
    egui::Grid::new("spin_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Скорость"));
        rpm_number(ui, &mut u.mech, actions, id, h);
        ui.end_row();
    });
    let f = mech::flags(h);
    let on = f & crate::mechspin::SF_SPIN_ON != 0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("В начале игры"));
        for (o, label, tip) in [(true, "крутится", "Крутится, как только карта загрузилась"), (false, "стоит", "Закрутится только действием кнопки, рычага или зоны")] {
            if chip(ui, u, &format!("spin:start:{}", if o { "on" } else { "off" }), label, on == o, tip) && on != o {
                set(actions, id, &[("spawnflags", with_flag(h, crate::mechspin::SF_SPIN_ON, o))]);
            }
        }
    });
    let rev = f & crate::mechspin::SF_SPIN_REVERSE != 0;
    let mut r2 = rev;
    let r = ui.checkbox(&mut r2, "В другую сторону");
    theme::mark(ui.ctx(), "mech:reverse", r.rect);
    if r2 != rev {
        set(actions, id, &[("spawnflags", with_flag(h, crate::mechspin::SF_SPIN_REVERSE, r2))]);
    }
    let through = f & crate::mechspin::SF_SPIN_NOT_SOLID != 0;
    let mut t2 = through;
    let r = ui.checkbox(&mut t2, "Сквозь неё можно пройти").on_hover_text("Для вентилятора или лопастей. Колесо, мост, площадка — твёрдые: на них встают, о них упираются");
    theme::mark(ui.ctx(), "mech:spin:through", r.rect);
    if t2 != through {
        set(actions, id, &[("spawnflags", with_flag(h, crate::mechspin::SF_SPIN_NOT_SOLID, t2))]);
    }
    ui.label(theme::faint(crate::cmds::fill("Кнопке, рычагу или зоне: «Добавить действие…», {mouse:left} по ней в окне — «Запустить», «Остановить» или «Переключить».")));
    preview_button(ui, actions, id);
}

/// «Поворачивается»: about its middle by an angle and back, by E or by a signal.
fn turn_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechTurn, theme::ACCENT, &u.icons);
        theme::section(ui, "Поворачивается");
    });
    ui.label(theme::faint("Поворачивается вокруг своей середины на угол и останавливается; в следующий раз — обратно."));
    axis_row(ui, u, actions, id, h);
    egui::Grid::new("turn_opts").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label(super::kb("Угол"));
        number(ui, &mut u.mech, actions, id, "distance", mech::num(h, "distance", 90.0), 1.0..=360.0, "°", "На сколько градусов поворачивается");
        ui.end_row();
        ui.label(super::kb("Скорость"));
        rpm_number(ui, &mut u.mech, actions, id, h);
        ui.end_row();
    });
    let f = mech::flags(h);
    let rev = f & mech::SF_ROT_REVERSE != 0;
    let mut r2 = rev;
    let r = ui.checkbox(&mut r2, "В другую сторону");
    theme::mark(ui.ctx(), "mech:reverse", r.rect);
    if r2 != rev {
        set(actions, id, &[("spawnflags", with_flag(h, mech::SF_ROT_REVERSE, r2))]);
    }
    let by_hand = f & mech::SF_DOOR_USE != 0;
    let mut b2 = by_hand;
    let r = ui.checkbox(&mut b2, "Игрок поворачивает сам, нажав E").on_hover_text("Иначе — только действием кнопки, рычага или зоны");
    theme::mark(ui.ctx(), "mech:turn:use", r.rect);
    if b2 != by_hand {
        set(actions, id, &[("spawnflags", with_flag(h, mech::SF_DOOR_USE, b2))]);
    }
    common(ui, u, actions, id, h, "wait", true);
    preview_button(ui, actions, id);
}

/// «По счёту» on the card of the thing it opens: «Открыть, когда нажаты все: …» or «… после N нажатий»,
/// the action, the reset; set up by choosing the presses in the view.
fn count_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &Editor, id: u64, h: &Head) {
    let acts: Vec<mech::Act> = mech::acts_of(h).into_iter().filter(|a| a.1 != "Kill").collect();
    if acts.is_empty() || h.class().eq_ignore_ascii_case(crate::mechcount::CLASS) {
        return;
    }
    let pick = u.mech.count_pick.clone().filter(|c| c.0 == id);
    let ix = index(&mut u.mech, ed);
    let count = crate::mechcount::counts_for(ix, id).into_iter().next();
    let titles: Vec<(u64, String)> = count.as_ref().map(|c| c.sources.iter().map(|s| (s.0, title(ix, s.0))).collect()).unwrap_or_default();
    let switches = count.as_ref().is_some_and(|c| c.sources.iter().any(|s| ix.heads.get(&s.0).is_some_and(crate::mechcount::is_switch)));
    let picking = pick.map(|c| (c.1, c.2.iter().map(|t| title(ix, *t)).collect::<Vec<_>>(), c.2));
    theme::rule(ui);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, crate::icons::Icon::MechCount, theme::ACCENT, &u.icons);
        theme::section(ui, "По счёту");
    });
    if let Some((all, names, list)) = picking {
        let r = ui.label(
            egui::RichText::new(crate::cmds::fill(if all {
                "{mouse:left} в окне по каждой кнопке, рычагу или зоне, которые надо нажать. Ещё раз {mouse:left} по выбранной — убрать её."
            } else {
                "{mouse:left} в окне по кнопке, рычагу или зоне, которую надо нажимать."
            }))
            .color(theme::ACCENT),
        );
        theme::mark(ui.ctx(), "mech:count:hint", r.rect);
        if !names.is_empty() {
            ui.label(theme::faint(format!("Выбрано: {}", names.join(", "))));
        }
        ui.horizontal(|ui| {
            if all && !list.is_empty() {
                let r = ui.button("Готово");
                named(ui, "mech:count:done", &r);
                if r.clicked() {
                    actions.push(Action::Mech(MechReq::Count { id, sources: list.clone(), all: true, n: None, act: None, reset: None, remove: false }));
                    u.mech.count_pick = None;
                    u.mech.hover = None;
                }
            }
            let r = ui.button("Отмена");
            named(ui, "mech:count:cancel", &r);
            if r.clicked() {
                u.mech.count_pick = None;
                u.mech.hover = None;
            }
        });
        return;
    }
    let Some(c) = count else {
        ui.label(theme::faint("Сработает, когда нажмут несколько вещей или одну — несколько раз. Например: три рычага открывают ворота."));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            if chip(ui, u, "count:all", "Когда нажаты все…", false, "Выберите в окне кнопки, рычаги или зоны: сработает, когда нажаты все") {
                u.mech.count_pick = Some((id, true, Vec::new()));
                u.mech.pick = None;
            }
            if chip(ui, u, "count:times", "После нескольких нажатий…", false, "Выберите в окне кнопку: сработает, когда её нажмут столько раз") {
                u.mech.count_pick = Some((id, false, Vec::new()));
                u.mech.pick = None;
            }
        });
        return;
    };
    let act = acts.iter().find(|a| a.1 == c.act).map_or_else(|| c.act.clone(), |a| a.0.to_string());
    let who = titles.iter().map(|t| t.1.clone()).collect::<Vec<_>>().join(", ");
    let text = if c.all {
        format!("{act}, когда нажаты все: {who}")
    } else {
        format!("{act} после {}: {who}", crate::names::count(c.max as usize, "нажатия", "нажатий", "нажатий"))
    };
    let r = ui.label(egui::RichText::new(text).color(theme::TEXT));
    theme::mark(ui.ctx(), "mech:count:text", r.rect);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for (sid, t) in &titles {
            let r = ui.add(egui::Label::new(egui::RichText::new(t).color(theme::ACCENT)).sense(egui::Sense::click())).on_hover_text("Нажмите, чтобы выбрать её");
            if r.clicked() {
                actions.push(Action::Mech(MechReq::Select { id: *sid, focus: false }));
            }
        }
    });
    if !c.editable {
        let r = ui.label(theme::faint(crate::mechcount::FOREIGN_NOTE));
        theme::mark(ui.ctx(), "mech:count:foreign", r.rect);
        let r = ui.button("Выбрать счётчик");
        named(ui, "mech:count:select", &r);
        if r.clicked() {
            actions.push(Action::Mech(MechReq::Select { id: c.id, focus: true }));
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        ui.label(super::kb("Что сделать"));
        for (label, input) in &acts {
            if chip(ui, u, &format!("count:act:{input}"), label, *input == c.act, "Что случится, когда счёт набран") && *input != c.act {
                actions.push(Action::Mech(MechReq::Count { id, sources: c.sources.iter().map(|s| s.0).collect(), all: c.all, n: None, act: Some(input.to_string()), reset: None, remove: false }));
            }
        }
    });
    let srcs: Vec<u64> = c.sources.iter().map(|s| s.0).collect();
    if !c.all {
        ui.horizontal(|ui| {
            ui.label(super::kb("Сколько нажатий"));
            let mut v = match u.mech.count_drag {
                Some((i, "n", v)) if i == id => v,
                _ => c.max as f32,
            };
            let dv = egui::DragValue::new(&mut v).range(1.0..=100.0).speed(0.2).max_decimals(0);
            let s2 = srcs.clone();
            let t = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "count_n"), dv, || c.max.to_string(), reader(""), move |x| {
                Some(Action::Mech(MechReq::Count { id, sources: s2, all: false, n: Some(x.round().clamp(1.0, 100.0) as u32), act: None, reset: None, remove: false }))
            });
            let r = t.resp;
            theme::mark(ui.ctx(), "mech:count:n", r.rect);
            let taken = !t.typing && held(&r, &mut u.mech.count_drag, id, "n", v);
            if taken {
                u.mech.count_drag = None;
                if v.round() as u32 != c.max {
                    actions.push(Action::Mech(MechReq::Count { id, sources: srcs.clone(), all: false, n: Some(v.round() as u32), act: None, reset: None, remove: false }));
                }
            }
        });
    }
    if !switches {
        ui.horizontal(|ui| {
            let mut on = c.reset.is_some();
            let r = ui.checkbox(&mut on, "Сбрасывать через").on_hover_text("Если за это время после первого нажатия не набрали счёт, он начнётся заново");
            theme::mark(ui.ctx(), "mech:count:reset", r.rect);
            if on != c.reset.is_some() {
                actions.push(Action::Mech(MechReq::Count { id, sources: srcs.clone(), all: c.all, n: None, act: None, reset: Some(if on { 10.0 } else { 0.0 }), remove: false }));
            }
            if let Some(t) = c.reset {
                let mut v = match u.mech.count_drag {
                    Some((i, "reset", v)) if i == id => v,
                    _ => t,
                };
                let dv = comma(egui::DragValue::new(&mut v).range(1.0..=600.0).speed(0.2).max_decimals(1), " с");
                let (s2, all) = (srcs.clone(), c.all);
                let secs = t;
                let tf = super::typing::num(ui, super::typing::Owner::Ent(id), typed_id(id, "count_reset"), dv, || shown(secs as f64, " с"), reader(" с"), move |x| {
                    Some(Action::Mech(MechReq::Count { id, sources: s2, all, n: None, act: None, reset: Some(x.clamp(1.0, 600.0) as f32), remove: false }))
                });
                let r = tf.resp;
                theme::mark(ui.ctx(), "mech:count:secs", r.rect);
                let taken = !tf.typing && held(&r, &mut u.mech.count_drag, id, "reset", v);
                if taken {
                    u.mech.count_drag = None;
                    if (v - t).abs() > 0.01 {
                        actions.push(Action::Mech(MechReq::Count { id, sources: srcs.clone(), all: c.all, n: None, act: None, reset: Some(v), remove: false }));
                    }
                }
            }
        });
    }
    if c.all && !switches {
        ui.label(theme::faint(if c.reset.is_some() {
            "Каждую кнопку засчитывают один раз: нажатая, она не нажимается, пока счёт не начнётся заново."
        } else {
            "Каждую кнопку засчитывают один раз: нажатая, она больше не нажимается."
        }));
    } else if switches {
        ui.label(theme::faint("Рычаг засчитан, пока он включён: выключили — счёт уменьшился."));
    }
    ui.horizontal(|ui| {
        let r = ui.button("Изменить, что нажимать…");
        named(ui, "mech:count:edit", &r);
        if r.clicked() {
            u.mech.count_pick = Some((id, c.all, srcs.clone()));
            u.mech.pick = None;
        }
        let r = ui.button("Убрать счёт");
        named(ui, "mech:count:remove", &r);
        if r.clicked() {
            actions.push(Action::Mech(MechReq::Count { id, sources: Vec::new(), all: c.all, n: None, act: None, reset: None, remove: true }));
        }
    });
}
