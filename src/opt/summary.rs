//! «Что можно ускорить на этой карте»: one short list at the top of the panel with what each tool below would
//! find, counted in the background a moment after the map last changed. A row leads to its tool. Nothing is
//! shown when there is nothing to do.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::brushedit;
use crate::doc::Doc;
use crate::editor::Editor;
use crate::ui::theme;

use super::hidden::Look;

/// The map must stand still this long before it is counted again.
const QUIET: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub hidden: usize,
    pub detail: usize,
    pub portals: usize,
    pub fade: usize,
    pub still: usize,
}

#[derive(Default)]
pub struct Summary {
    pub rev: Option<(u64, u64)>,
    pub counts: Option<Counts>,
    pub busy: bool,
    seen: Option<((u64, u64), Instant)>,
    /// The section the person asked to see; it scrolls itself into view and clears this.
    pub focus: Option<&'static str>,
}

type Slot = Arc<Mutex<Option<((u64, u64), usize, usize)>>>;

fn cell() -> &'static Mutex<Summary> {
    static C: OnceLock<Mutex<Summary>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Summary::default()))
}

fn job() -> &'static Mutex<Option<Slot>> {
    static J: OnceLock<Mutex<Option<Slot>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

pub fn with<R>(f: impl FnOnce(&mut Summary) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

/// Whether `key` was asked for from the list; asks once.
pub fn take_focus(key: &str) -> bool {
    with(|s| {
        if s.focus == Some(key) {
            s.focus = None;
            true
        } else {
            false
        }
    })
}

/// The faces and blocks are counted on a worker from the map's text; doors and models need the world.
fn start(world: &mut World, rev: (u64, u64)) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return };
    let text = ed.doc.render();
    let path = ed.doc.path.clone();
    // the same count the door search shows as «Дверей без портала»
    let portals = super::portal::find(world).0.len();
    let facts = super::props::facts(world);
    let doc = &world.resource::<Editor>().doc;
    let still = super::props::changes(doc, &facts, super::props::Kind::Static).len();
    let fade = super::fade::small_count(doc, &facts);
    let slot: Slot = Arc::new(Mutex::new(None));
    *job().lock().unwrap() = Some(slot.clone());
    with(|s| {
        s.busy = true;
        s.counts = Some(Counts { portals, fade, still, ..s.counts.unwrap_or_default() });
    });
    let spawned = std::thread::Builder::new().name("wfedit-optsummary".into()).spawn(move || {
        let Ok(doc) = Doc::from_text(path, text) else {
            *slot.lock().unwrap() = Some((rev, 0, 0));
            return;
        };
        let mut looks: HashMap<String, Look> = HashMap::new();
        for (id, _) in doc.solids() {
            for kv in doc.solid(id).map(brushedit::side_kvs).unwrap_or_default() {
                if let Some((_, m)) = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")) {
                    let m = m.to_ascii_lowercase();
                    if !looks.contains_key(&m) {
                        let l = super::hidden::look_of(&vfs, &m);
                        looks.insert(m, l);
                    }
                }
            }
        }
        let look = |m: &str| looks.get(m).copied().unwrap_or(Look::Other);
        let (sides, decals) = super::hidden::marks_of(&doc);
        let hidden = super::hidden::scan(&super::hidden::brushes_of(&doc), &look, &sides, &decals).found.len();
        let detail = super::detail::candidates(&doc, &look).len();
        *slot.lock().unwrap() = Some((rev, hidden, detail));
    });
    if spawned.is_err() {
        *job().lock().unwrap() = None;
        with(|s| s.busy = false);
    }
}

fn drive(world: &mut World) {
    let now = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    let done = job().lock().unwrap().as_ref().and_then(|s| s.lock().unwrap().take());
    if let Some((rev, hidden, detail)) = done {
        *job().lock().unwrap() = None;
        with(|s| {
            s.busy = false;
            // a count of a map that has changed since is dropped, the next round counts it again
            if Some(rev) == now {
                s.rev = Some(rev);
                s.counts = Some(Counts { hidden, detail, ..s.counts.unwrap_or_default() });
            }
        });
    }
    let Some(rev) = now else { return };
    // another map: its list is not the old map's list
    with(|s| {
        if s.rev.is_some_and(|r| r.0 != rev.0) || s.seen.is_some_and(|(r, _)| r.0 != rev.0) {
            s.counts = None;
            s.rev = None;
        }
    });
    if world.get_resource::<crate::editor::ViewState>().is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let go = with(|s| {
        if s.busy || s.rev == Some(rev) {
            return false;
        }
        match s.seen {
            Some((r, t)) if r == rev => t.elapsed() >= QUIET,
            _ => {
                // a fresh map is counted at once, an edit after the map stands still
                let first = s.rev.is_none_or(|r| r.0 != rev.0);
                s.seen = Some((rev, Instant::now()));
                first
            }
        }
    });
    if go {
        start(world, rev);
    }
}

pub fn add(app: &mut App) {
    app.add_systems(Update, drive);
}

pub fn json_of(s: &Summary) -> Value {
    json!({
        "rev": s.rev.map(|r| r.1), "busy": s.busy,
        "counts": s.counts.map(|c| json!({"hidden": c.hidden, "detail": c.detail, "portals": c.portals, "fade": c.fade, "still": c.still})),
        "rows": s.counts.map(|c| rows(&c).iter().map(|r| r.0).collect::<Vec<_>>()).unwrap_or_default(),
    })
}

pub fn op(world: &mut World, op: &str) -> Result<Value, String> {
    let now = world.get_resource::<Editor>().map(|e| e.revision);
    match op {
        "summary" => Ok(with(|s| {
            let mut v = json_of(s);
            v["now"] = json!(now);
            v
        })),
        o => Err(format!("unknown summary op {o}")),
    }
}

/// (key, line) for every tool with something to do.
fn rows(c: &Counts) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if c.hidden > 0 {
        out.push(("hidden", format!("Невидимые грани: {} — закрасить «пустотой»", c.hidden)));
    }
    if c.detail > 0 {
        out.push(("detail", format!("Мелкие блоки в стенах: {} — сделать деталью", c.detail)));
    }
    if c.portals > 0 {
        out.push(("portal", format!("Двери без портала: {} — поставить порталы", c.portals)));
    }
    if c.fade > 0 {
        out.push(("fade", format!("Мелкие модели без дальности: {} — поставить дальность", c.fade)));
    }
    if c.still > 0 {
        out.push(("still", format!("Неподвижные модели, поставленные подвижными: {}", c.still)));
    }
    out
}

pub fn panel(ui: &mut egui::Ui, actions: &mut Actions) {
    let (counts, busy) = with(|s| (s.counts, s.busy));
    let Some(c) = counts else {
        if busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim("Смотрю, что можно ускорить…"));
            });
        }
        return;
    };
    let list = rows(&c);
    if list.is_empty() {
        return;
    }
    let fr = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new("Что можно ускорить на этой карте").strong());
        for (key, line) in list {
            let b = ui.add(egui::Button::new(line).frame(false)).on_hover_text("Перейти к этому разделу и найти");
            theme::mark(ui.ctx(), format!("opt:summary:{key}"), b.rect);
            if b.clicked() {
                let op = match key {
                    "hidden" => Some("hidden_scan"),
                    "detail" => Some("detail_scan"),
                    "portal" => Some("portal_scan"),
                    "fade" => Some("fade_small"),
                    _ => None,
                };
                match op {
                    Some(op) => {
                        actions.push(Action::Opt(super::OptReq { op: op.into(), ..Default::default() }));
                        with(|s| s.focus = Some(key));
                    }
                    None => actions.push(Action::Opt(super::OptReq { op: "heavy".into(), open: Some(true), models: Some(true), ..Default::default() })),
                }
            }
        }
        if busy {
            ui.label(theme::faint("пересчитываю…"));
        }
    });
    theme::mark(ui.ctx(), "opt:summary", fr.response.rect);
}
