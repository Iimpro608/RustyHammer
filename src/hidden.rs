//! What was hidden in the editor and in which step: the list behind the «Скрыто» chip, and the undo of
//! a hide. Hiding is not an edit of the map, so these steps live beside the document history: Ctrl+Z
//! takes a hide back when it is the newest thing done, and Ctrl+Y does it again.

use std::collections::HashSet;
use std::time::Instant;

use bevy::prelude::*;
use serde_json::json;

use crate::actions::{Action, ActionResult};
use crate::brushes::{BrushReq, BrushSel, Brushes};
use crate::editor::{Ents, History, Selection, ViewState};

pub struct Step {
    pub seq: u64,
    pub label: String,
    pub ents: Vec<u64>,
    pub brushes: Vec<u64>,
    /// Boxes of the hidden brushes in map units, for their outline while hidden.
    pub boxes: Vec<([f64; 3], [f64; 3])>,
    pub model: Option<String>,
    pub at: Instant,
    /// Document steps done before this one: a hide is undone only when it is the newest thing done.
    undo_len: usize,
    /// The history branch it was undone on: any new step since then drops its redo.
    branch: u64,
}

#[derive(Resource, Default)]
pub struct HideSteps {
    pub list: Vec<Step>,
    redo: Vec<Step>,
    pub seq: u64,
}

impl HideSteps {
    pub(crate) fn map_history_cleared(&mut self) {
        for step in self.list.iter_mut().chain(&mut self.redo) {
            step.undo_len = 0;
        }
    }

    /// Undo steps `from..to` were joined into one: hides done among them now stand after it, later ones move down.
    pub fn squashed(&mut self, from: usize, to: usize) {
        let gone = to.saturating_sub(from + 1);
        for s in self.list.iter_mut().chain(self.redo.iter_mut()) {
            if s.undo_len >= to {
                s.undo_len -= gone;
            } else if s.undo_len > from {
                s.undo_len = from + 1;
            }
        }
    }

    /// The `n` oldest undo steps are gone: hides sitting among them go too, the rest move down.
    pub fn forget_oldest(&mut self, n: usize) {
        for v in [&mut self.list, &mut self.redo] {
            v.retain(|s| s.undo_len >= n);
            for s in v.iter_mut() {
                s.undo_len -= n;
            }
        }
    }
}

/// What a hide is about to take, read before it runs: the brush selection is cleared by it.
pub struct Pending {
    ents: Vec<u64>,
    brushes: Vec<u64>,
}

pub fn before(world: &World, a: &Action) -> Option<Pending> {
    match a {
        Action::Hide { ids } => {
            let ids = match ids {
                Some(v) => v.clone(),
                None => world.resource::<Selection>().ids.iter().copied().collect(),
            };
            let view = world.resource::<ViewState>();
            Some(Pending { ents: ids.into_iter().filter(|id| !view.hidden.contains(id)).collect(), brushes: Vec::new() })
        }
        Action::Brush(BrushReq { op, ids, .. }) if op == "hide" => {
            let ids: Vec<u64> = match ids {
                Some(v) => v.clone(),
                None => world.get_resource::<BrushSel>()?.ids.iter().copied().collect(),
            };
            let b = world.get_resource::<Brushes>()?;
            Some(Pending { ents: Vec::new(), brushes: ids.into_iter().filter(|id| !b.hidden.contains(id)).collect() })
        }
        _ => None,
    }
}

pub fn after(world: &mut World, p: Option<Pending>, r: &ActionResult) {
    let Some(p) = p else { return };
    if r.is_err() || (p.ents.is_empty() && p.brushes.is_empty()) {
        return;
    }
    let mut step = make_step(world, p.ents, p.brushes);
    let mut s = world.resource_mut::<HideSteps>();
    s.seq += 1;
    step.seq = s.seq;
    s.redo.clear();
    s.list.push(step);
}

fn make_step(world: &World, ents: Vec<u64>, brushes: Vec<u64>) -> Step {
    let boxes: Vec<([f64; 3], [f64; 3])> = match world.get_resource::<Brushes>() {
        Some(b) => brushes.iter().filter_map(|id| b.info.get(id)).map(|i| (i.geo.lo, i.geo.hi)).collect(),
        None => Vec::new(),
    };
    let (label, model) = label(world, &ents, brushes.len());
    Step { seq: 0, label, ents, brushes, boxes, model, at: Instant::now(), undo_len: world.resource::<History>().undo.len(), branch: 0 }
}

fn label(world: &World, ents: &[u64], brushes: usize) -> (String, Option<String>) {
    let ed = world.get_resource::<crate::editor::Editor>();
    let cat = world.get_resource::<crate::catalog::Catalog>();
    let mut parts = Vec::new();
    let mut model = None;
    match (ents, ed) {
        ([id], Some(ed)) => {
            // «Вещь: сено» reads as «Сено» on the plate and in the list
            let t = crate::ui::overlay::title(ed, cat, *id);
            let t = t.split_once(": ").map(|(_, n)| n.to_string()).unwrap_or(t);
            let mut c = t.chars();
            parts.push(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(t.clone()));
            model = ed.doc.get(*id).and_then(crate::scene::prop_model);
        }
        ([], _) => {}
        _ => parts.push(crate::names::count(ents.len(), "вещь", "вещи", "вещей")),
    }
    if brushes > 0 {
        parts.push(format!("постройка ({})", crate::names::count(brushes, "часть", "части", "частей")));
    }
    (parts.join(", "), model)
}

fn set_hidden(world: &mut World, ents: &[u64], brushes: &[u64], hide: bool) {
    for id in ents {
        if hide {
            world.resource_mut::<ViewState>().hidden.insert(*id);
            world.resource_mut::<Selection>().ids.remove(id);
        } else {
            world.resource_mut::<ViewState>().hidden.remove(id);
        }
        if let Some(r) = world.resource::<Ents>().roots.get(id).copied() {
            world.entity_mut(r).insert(if hide { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    if !brushes.is_empty() && world.contains_resource::<Brushes>() {
        let op = if hide { "hide" } else { "show" };
        let _ = crate::brushes::op(world, BrushReq { op: op.into(), ids: Some(brushes.to_vec()), ..Default::default() });
    }
}

pub fn hide_step(world: &World, redo: bool) -> bool {
    let (Some(h), Some(s)) = (world.get_resource::<History>(), world.get_resource::<HideSteps>()) else { return false };
    let top = if redo { s.redo.last() } else { s.list.last() };
    top.is_some_and(|t| t.undo_len == h.undo.len() && (!redo || t.branch == h.branch))
}

/// Ctrl+Z and Ctrl+Y over a hide that is the newest (or the next) thing to undo or redo.
pub fn undo_redo(world: &mut World, a: &Action) -> Option<ActionResult> {
    let redo = match a {
        Action::Undo => false,
        Action::Redo => true,
        _ => return None,
    };
    let available = hide_step(world, redo);
    let branch = world.resource::<History>().branch;
    let mut s = world.resource_mut::<HideSteps>();
    if s.redo.last().is_some_and(|t| t.branch != branch) {
        s.redo.clear();
    }
    if !available {
        return None;
    }
    let mut step = if redo { s.redo.pop() } else { s.list.pop() }.unwrap();
    step.branch = branch;
    set_hidden(world, &step.ents, &step.brushes, redo);
    let label = format!("Скрыть: {}", step.label);
    let mut s = world.resource_mut::<HideSteps>();
    if redo { s.list.push(step) } else { s.redo.push(step) };
    let h = world.resource::<History>();
    Some(Ok(json!({"done": label, "undo": h.undo.len(), "redo": h.redo.len()})))
}

/// Steps forget what has been shown again by any other way; shown one by one from the list, a step
/// keeps the rest.
pub fn reconcile(mut s: ResMut<HideSteps>, view: Res<ViewState>, brushes: Option<Res<Brushes>>) {
    if s.list.is_empty() {
        return;
    }
    let bh: HashSet<u64> = brushes.map(|b| b.hidden.clone()).unwrap_or_default();
    let mut changed = false;
    for st in s.list.iter_mut() {
        let (e0, b0) = (st.ents.len(), st.brushes.len());
        st.ents.retain(|id| view.hidden.contains(id));
        st.brushes.retain(|id| bh.contains(id));
        changed |= st.ents.len() != e0 || st.brushes.len() != b0;
    }
    if changed {
        s.list.retain(|st| !st.ents.is_empty() || !st.brushes.is_empty());
    }
}
