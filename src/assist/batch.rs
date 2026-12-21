//! The assistant's steps in the undo history: one step per command or per batch, and taking them back.

use std::collections::HashMap;
use std::hash::Hash;

use super::*;

/// A batch ends by itself after this long or this many commands; what follows is a step per command.
pub const BATCH_MINUTES: u64 = 30;
pub const BATCH_COMMANDS: u32 = 500;

const OTHER_CONN: &str = "the batch belongs to another assistant connection";

/// The history as it was before one of the assistant's commands.
pub struct Mark {
    pub(super) len: usize,
    pub(super) branch: u64,
    pub(super) opened: Option<u64>,
    pub(super) conn: u64,
    /// Opening and closing a batch are not counted against its limit.
    pub(super) counts: bool,
}

pub fn before(world: &World, a: &Action, o: &Origin) -> Mark {
    let (len, branch) = world.get_resource::<History>().map_or((0, 0), |h| (h.undo.len(), h.branch));
    let counts = !matches!(a, Action::BatchBegin { .. } | Action::BatchEnd);
    Mark { len, branch, opened: world.get_resource::<Editor>().map(|e| e.doc.opened), conn: o.conn, counts }
}

/// A step as it was left, to know it again on top of the history: indexes shift when old steps are dropped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Sig {
    bytes: usize,
    parts: [usize; 5],
}

impl Sig {
    fn of(g: &Group) -> Sig {
        Sig { bytes: g.bytes(), parts: [g.changes.len(), g.solids.len(), g.heads.len(), g.world.len(), g.cordons.is_some() as usize] }
    }
}

impl Batch {
    pub(super) fn new(label: String, opened: u64, conn: u64) -> Batch {
        Batch { label, opened, conn, started: Instant::now(), commands: 0, top: None }
    }

    fn over(&self) -> Option<&'static str> {
        if self.commands > BATCH_COMMANDS {
            Some("больше 500 команд")
        } else if self.started.elapsed() > Duration::from_secs(BATCH_MINUTES * 60) {
            Some("идёт больше 30 минут")
        } else {
            None
        }
    }

    /// Why an open batch can no longer go on, checked every frame.
    pub(super) fn stale(&self, opened: Option<u64>, link_on: bool) -> Option<&'static str> {
        if Some(self.opened) != opened {
            Some("открыта другая карта")
        } else if !link_on {
            Some("доступ помощнику закрыт")
        } else if !alive(self.conn) {
            Some("помощник отключился")
        } else {
            self.over()
        }
    }
}

/// The steps one of its commands made become one step of the assistant, joined to its open batch's step
/// when that is right below them.
pub fn after(world: &mut World, m: Mark) {
    let opened = world.get_resource::<Editor>().map(|e| e.doc.opened);
    after_with(world, m, opened);
}

pub(super) fn after_with(world: &mut World, m: Mark, opened: Option<u64>) {
    let Some(opened) = opened else { return };
    let batch = {
        let mut link = world.resource_mut::<Link>();
        let mut ended = None;
        let mut batch = None;
        if let Some(b) = link.batch.as_mut().filter(|b| b.conn == m.conn && b.opened == opened) {
            if m.counts {
                b.commands += 1;
            }
            match b.over() {
                Some(why) => ended = Some(why),
                None => batch = Some((b.label.clone(), b.top)),
            }
        }
        if let Some(why) = ended {
            let b = link.batch.take().unwrap();
            crate::wlog!("пакет помощника «{}» закрыт сам: {why}", b.label);
        }
        batch
    };
    let Some(h) = world.get_resource::<History>() else { return };
    if h.branch == m.branch || m.opened != Some(opened) || h.undo.len() <= m.len {
        return;
    }
    let from = m.len;
    let label = match &batch {
        Some((l, _)) => format!("{PREFIX}{l}"),
        None => format!("{PREFIX}{}", h.undo.last().map(|g| g.label.trim_start_matches(PREFIX)).unwrap_or_default()),
    };
    if h.undo[from..].iter().any(|g| g.strict_ground_size) {
        // a strict ground-size step needs its own place in Online: left as the window made it
        let mut h = world.resource_mut::<History>();
        for g in &mut h.undo[from..] {
            g.assist_conn = Some(m.conn);
        }
        return;
    }
    let join = batch.as_ref().and_then(|(_, top)| *top).is_some_and(|sig| {
        from > 0 && h.undo.get(from - 1).is_some_and(|g| g.label == label && g.assist_conn == Some(m.conn) && Sig::of(g) == sig)
    });
    let start = if join { from - 1 } else { from };
    let mut h = world.resource_mut::<History>();
    let parts: Vec<Group> = h.undo.drain(start..).collect();
    // runs of parts that chain, each with the index one past its last part
    let mut runs: Vec<(usize, Group)> = Vec::new();
    for (i, p) in parts.into_iter().enumerate() {
        match runs.last_mut() {
            Some((end, acc)) if chains(acc, &p) => {
                *acc = squash(vec![std::mem::take(acc), p], label.clone());
                *end = start + i + 1;
            }
            _ => runs.push((start + i + 1, squash(vec![p], label.clone()))),
        }
    }
    let mut from_at = start;
    let mut spans = Vec::new();
    for (end, mut g) in runs {
        g.assist_conn = Some(m.conn);
        spans.push((from_at, end));
        from_at = end;
        h.undo.push(g);
    }
    let top = h.undo.last().map(Sig::of);
    let steps = spans.len();
    if let Some(mut hide) = world.get_resource_mut::<crate::hidden::HideSteps>() {
        // from the back, so the spans before keep their indexes
        for (a, b) in spans.into_iter().rev() {
            hide.squashed(a, b);
        }
    }
    if batch.is_some() {
        if let Some(b) = world.resource_mut::<Link>().batch.as_mut() {
            b.top = top;
        }
    }
    if steps > 1 {
        crate::wlog!("{label}: {steps} шага — между ними карту менял кто-то другой");
    } else {
        crate::wlog!("{label}");
    }
}

/// Whether `next` finds every thing it touches as `prev` left it. A thing changed in between by someone
/// else (another participant in Online) breaks the chain: one step over both would take their change back.
fn chains(prev: &Group, next: &Group) -> bool {
    meets(prev.changes.iter().map(|c| (c.id, &c.before, &c.after)), next.changes.iter().map(|c| (c.id, &c.before, &c.after)))
        && meets(prev.solids.iter().map(|c| (c.id, &c.before, &c.after)), next.solids.iter().map(|c| (c.id, &c.before, &c.after)))
        && meets(prev.heads.iter().map(|c| (c.0, &c.1, &c.2)), next.heads.iter().map(|c| (c.0, &c.1, &c.2)))
        && meets(prev.world.iter().map(|c| (c.0.to_ascii_lowercase(), &c.1, &c.2)), next.world.iter().map(|c| (c.0.to_ascii_lowercase(), &c.1, &c.2)))
        && match (&prev.cordons, &next.cordons) {
            (Some((_, a)), Some((b, _))) => a == b,
            _ => true,
        }
}

/// Each key's last "after" in `prev` against its first "before" in `next`.
fn meets<'a, K: Eq + Hash, S: PartialEq + 'a>(prev: impl Iterator<Item = (K, &'a S, &'a S)>, next: impl Iterator<Item = (K, &'a S, &'a S)>) -> bool {
    let left: HashMap<K, &S> = prev.map(|(k, _, a)| (k, a)).collect();
    if left.is_empty() {
        return true;
    }
    let mut found: HashMap<K, &S> = HashMap::new();
    for (k, b, _) in next {
        found.entry(k).or_insert(b);
    }
    found.iter().all(|(k, b)| left.get(k).is_none_or(|a| a == b))
}

/// Steps one after another as one: entity changes in their order, a brush or a brush entity's head from its
/// first state to its last.
pub fn squash(parts: Vec<Group>, label: String) -> Group {
    let single_stroke = if parts.len() == 1 { parts[0].stroke } else { None };
    let mut out = Group { label, stroke: single_stroke, ..Default::default() };
    let mut solid_at: HashMap<u64, usize> = HashMap::new();
    let mut head_at: HashMap<u64, usize> = HashMap::new();
    for g in parts {
        out.changes.extend(g.changes);
        for c in g.solids {
            match solid_at.get(&c.id) {
                Some(&i) => out.solids[i].after = c.after,
                None => {
                    solid_at.insert(c.id, out.solids.len());
                    out.solids.push(c);
                }
            }
        }
        for (id, before, after) in g.heads {
            match head_at.get(&id) {
                Some(&i) => out.heads[i].2 = after,
                None => {
                    head_at.insert(id, out.heads.len());
                    out.heads.push((id, before, after));
                }
            }
        }
        for sh in g.shells {
            if !out.shells.iter().any(|s| s.0 == sh.0) {
                out.shells.push(sh);
            }
        }
        out.world.extend(g.world);
        crate::assist_edit::merge_groups(&mut out, g.groups, g.removed_groups, g.group_names);
        out.cordons = match (out.cordons.take(), g.cordons) {
            (Some((b, _)), Some((_, a))) => Some((b, a)),
            (a, b) => a.or(b),
        };
        out.assist_conn = out.assist_conn.or(g.assist_conn);
    }
    out
}

pub fn batch_begin(world: &mut World, label: Option<String>, origin: Option<Origin>) -> ActionResult {
    let Some(o) = origin else {
        return Err("batch_begin belongs to the assistant link (see the editor's assistant settings)".into());
    };
    let Some(opened) = world.get_resource::<Editor>().map(|e| e.doc.opened) else { return Err("no map is open".into()) };
    let label = label.map(|l| l.trim().chars().take(80).collect::<String>()).filter(|l| !l.is_empty()).unwrap_or_else(|| "правки".into());
    let online = crate::collab::active(world);
    let mut link = world.resource_mut::<Link>();
    if let Some(b) = &link.batch {
        return Err(if b.conn == o.conn { format!("a batch is already open: «{}»; call batch_end first", b.label) } else { format!("{OTHER_CONN} («{}»); wait until it ends", b.label) });
    }
    link.batch = Some(Batch::new(label.clone(), opened, o.conn));
    crate::wlog!("помощник начал пакет «{label}»");
    Ok(json!({"label": label, "online": online, "limits": {"minutes": BATCH_MINUTES, "commands": BATCH_COMMANDS, "after": "the batch ends by itself; later commands are a step each"}}))
}

pub fn batch_end(world: &mut World, origin: Option<Origin>) -> ActionResult {
    let mut link = world.resource_mut::<Link>();
    if let (Some(b), Some(o)) = (&link.batch, &origin) {
        if b.conn != o.conn {
            return Err(OTHER_CONN.into());
        }
    }
    let Some(b) = link.batch.take() else { return Ok(json!({"open": false, "step": null})) };
    crate::wlog!("помощник закрыл пакет «{}»", b.label);
    Ok(json!({"open": false, "label": b.label, "step": b.top.map(|_| format!("{PREFIX}{}", b.label))}))
}

/// Whether a step is the assistant's: of connection `conn`, or of any connection for the person.
fn ours(g: &Group, conn: Option<u64>) -> bool {
    match conn {
        Some(c) => g.assist_conn == Some(c),
        None => g.assist_conn.is_some() || g.label.starts_with(PREFIX),
    }
}

fn top_is(world: &World, conn: Option<u64>) -> bool {
    world.get_resource::<History>().and_then(|h| h.undo.last()).is_some_and(|g| ours(g, conn))
}

pub fn undo_batch(world: &mut World, all: bool, origin: Option<Origin>) -> ActionResult {
    let conn = origin.map(|o| o.conn);
    if let (Some(b), Some(c)) = (world.resource::<Link>().batch.as_ref(), conn) {
        if b.conn != c {
            return Err(OTHER_CONN.into());
        }
    }
    if !top_is(world, conn) {
        return Err(match conn {
            Some(_) => "the newest undo step is not yours: the map was changed after it (by the person or another assistant connection); undo by hand".into(),
            None => "the newest undo step is not the assistant's: the map was changed after it; undo by hand".into(),
        });
    }
    // undone in the middle of a batch: what comes next starts a new step
    if let Some(b) = world.resource_mut::<Link>().batch.as_mut() {
        b.top = None;
    }
    let mut done = Vec::new();
    while top_is(world, conn) {
        match crate::editor::undo(world, false) {
            Some(l) => done.push(l),
            None => {
                let why = world.resource_mut::<History>().failed.take().unwrap_or_else(|| "nothing to undo".into());
                if done.is_empty() {
                    return Err(why);
                }
                break;
            }
        }
        if !all {
            break;
        }
    }
    crate::wlog!("отменены правки помощника: {}", done.join(", "));
    let h = world.resource::<History>();
    Ok(json!({"undone": done, "undo": h.undo.len(), "redo": h.redo.len()}))
}

/// Undo or redo of one step. The assistant may take back only its own connection's newest step, and redo only
/// what it took back; the person (no origin) undoes anything.
pub fn undo_step(world: &mut World, redo: bool, origin: Option<Origin>) -> ActionResult {
    if let Some(o) = &origin {
        let h = world.resource::<History>();
        let top = if redo { h.redo.last() } else { h.undo.last() };
        match top {
            None => return Err(if redo { "nothing to redo" } else { "nothing to undo" }.into()),
            Some(g) if g.assist_conn != Some(o.conn) => {
                return Err(if redo {
                    "the newest redo step is not one you undid; redo is refused".into()
                } else {
                    "the newest undo step is not yours (the person or another assistant connection made it); undo is refused, use undo_batch for your own steps".into()
                });
            }
            Some(_) => {}
        }
        if let Some(b) = world.resource_mut::<Link>().batch.as_mut().filter(|b| b.conn == o.conn) {
            b.top = None;
        }
    }
    match crate::editor::undo(world, redo) {
        Some(label) => Ok(json!({"done": label, "undo": world.resource::<History>().undo.len(), "redo": world.resource::<History>().redo.len()})),
        None => Err(world.resource_mut::<History>().failed.take().unwrap_or_else(|| if redo { "nothing to redo" } else { "nothing to undo" }.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Doc, Head, SolidOwner};
    use crate::editor::SolidChange;

    const MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t}\n}\n";

    fn world() -> World {
        let mut w = crate::tabs::tests::test_world(Doc::from_text("x.vmf".into(), MAP.into()).unwrap());
        w.init_resource::<crate::hidden::HideSteps>();
        w.init_resource::<crate::brushes::BrushSel>();
        w.init_resource::<Link>();
        w
    }

    fn opened(w: &World) -> u64 {
        w.resource::<Editor>().doc.opened
    }

    fn mark(w: &World, conn: u64) -> Mark {
        let h = w.resource::<History>();
        Mark { len: h.undo.len(), branch: h.branch, opened: Some(opened(w)), conn, counts: true }
    }

    fn origin(conn: u64) -> Option<Origin> {
        Some(Origin { cmd: "place".into(), conn, epoch: 0, opened: None, until: Instant::now() })
    }

    fn brush(mark: &str) -> String {
        format!("solid\n{{\n\t\"id\" \"2\"\n\t\"m\" \"{mark}\"\n}}\n")
    }

    /// One command of the assistant: brush 2 goes to `text`, as a step of its own, then `after`.
    fn set_brush(w: &mut World, conn: u64, text: &str) {
        let m = mark(w, conn);
        let before = {
            let mut ed = w.resource_mut::<Editor>();
            let before = ed.doc.solid(2).map(str::to_string);
            ed.doc.put_solid(2, Some(text.to_string())).unwrap();
            before
        };
        push(w, Group { label: "Блок".into(), solids: vec![SolidChange { id: 2, before, after: Some(text.into()), owner: SolidOwner::World }], ..Default::default() });
        let o = opened(w);
        after_with(w, m, Some(o));
    }

    fn push(w: &mut World, g: Group) {
        let mut h = w.resource_mut::<History>();
        h.undo.push(g);
        h.redo.clear();
        h.branch += 1;
    }

    fn begin(w: &mut World, conn: u64, label: &str) {
        batch_begin(w, Some(label.into()), origin(conn)).unwrap();
    }

    fn labels(w: &World) -> Vec<String> {
        w.resource::<History>().undo.iter().map(|g| g.label.clone()).collect()
    }

    #[test]
    fn a_remote_change_between_commands_splits_the_batch() {
        let mut w = world();
        begin(&mut w, 1, "стена");
        set_brush(&mut w, 1, &brush("A"));
        // another participant's edit lands in the document without a step
        w.resource_mut::<Editor>().doc.put_solid(2, Some(brush("B"))).unwrap();
        set_brush(&mut w, 1, &brush("C"));
        assert_eq!(labels(&w), ["Помощник: стена", "Помощник: стена"]);
        assert!(w.resource::<History>().undo.iter().all(|g| g.assist_conn == Some(1)));
        undo_batch(&mut w, false, origin(1)).unwrap();
        assert_eq!(w.resource::<Editor>().doc.solid(2), Some(brush("B").as_str()), "their change is left");
        // without anyone in between the commands stay one step
        let mut w = world();
        let first = w.resource::<Editor>().doc.solid(2).map(str::to_string);
        begin(&mut w, 1, "стена");
        set_brush(&mut w, 1, &brush("A"));
        set_brush(&mut w, 1, &brush("C"));
        assert_eq!(labels(&w), ["Помощник: стена"]);
        let s = &w.resource::<History>().undo[0].solids[0];
        assert_eq!((&s.before, s.after.as_deref()), (&first, Some(brush("C").as_str())));
    }

    #[test]
    fn parts_of_one_command_that_do_not_chain_stay_apart() {
        let mut w = world();
        let m = mark(&w, 3);
        let sc = |b: &str, a: &str| SolidChange { id: 2, before: Some(b.into()), after: Some(a.into()), owner: SolidOwner::World };
        push(&mut w, Group { label: "a".into(), solids: vec![sc("x", "A")], ..Default::default() });
        push(&mut w, Group { label: "b".into(), solids: vec![sc("A", "B")], ..Default::default() });
        push(&mut w, Group { label: "c".into(), solids: vec![sc("Z", "C")], ..Default::default() });
        let o = opened(&w);
        after_with(&mut w, m, Some(o));
        let h = w.resource::<History>();
        assert_eq!(h.undo.len(), 2);
        assert_eq!((h.undo[0].solids[0].before.as_deref(), h.undo[0].solids[0].after.as_deref()), (Some("x"), Some("B")));
        assert_eq!(h.undo[1].solids[0].before.as_deref(), Some("Z"));
        assert!(h.undo.iter().all(|g| g.label == "Помощник: c" && g.assist_conn == Some(3)));
    }

    #[test]
    fn a_new_brush_entity_then_its_keys_undo_and_redo_exactly() {
        let mut w = world();
        begin(&mut w, 1, "дверь");
        let start = w.resource::<Editor>().doc.render();
        let kv = vec![("classname".to_string(), "func_detail".to_string())];
        let text = "solid\n{\n\t\"id\" \"20\"\n}\n".to_string();
        let m = mark(&w, 1);
        w.resource_mut::<Editor>().doc.add_solid(20, text.clone(), SolidOwner::New { id: 21, kv: kv.clone(), conn: String::new() }).unwrap();
        push(&mut w, Group { label: "Блок".into(), solids: vec![SolidChange { id: 20, before: None, after: Some(text.clone()), owner: SolidOwner::New { id: 21, kv, conn: String::new() } }], ..Default::default() });
        let o = opened(&w);
        after_with(&mut w, m, Some(o));
        let m = mark(&w, 1);
        let (before, after) = {
            let mut ed = w.resource_mut::<Editor>();
            let before = ed.doc.head(21).unwrap();
            let mut after = before.clone();
            after.set("targetname", "door");
            ed.doc.set_head(21, &after).unwrap();
            (before, after)
        };
        push(&mut w, Group { label: "Ключи".into(), heads: vec![(21, before, after.clone())], ..Default::default() });
        after_with(&mut w, m, Some(o));
        assert_eq!(labels(&w), ["Помощник: дверь"]);
        let done = w.resource::<Editor>().doc.render();
        assert!(done.contains("\"targetname\" \"door\""), "{done}");
        crate::editor::undo(&mut w, false).expect("undo");
        assert_eq!(w.resource::<History>().failed, None);
        assert_eq!(w.resource::<Editor>().doc.render(), start);
        assert!(w.resource::<Editor>().doc.head(21).is_none());
        crate::editor::undo(&mut w, true).expect("redo");
        assert_eq!(w.resource::<History>().failed, None);
        assert_eq!(w.resource::<Editor>().doc.render(), done);
        assert_eq!(w.resource::<Editor>().doc.head(21).map(|h: Head| h.get("targetname").map(String::from)), Some(Some("door".into())));
    }

    #[test]
    fn the_batch_finds_its_step_after_old_steps_are_dropped() {
        let mut w = world();
        for i in 0..5 {
            push(&mut w, Group { label: format!("p{i}"), ..Default::default() });
        }
        begin(&mut w, 1, "забор");
        set_brush(&mut w, 1, &brush("A"));
        // as trim_history does: the oldest go, the batch's step moves down
        w.resource_mut::<History>().undo.drain(..3);
        set_brush(&mut w, 1, &brush("B"));
        assert_eq!(labels(&w), ["p3", "p4", "Помощник: забор"]);
    }

    #[test]
    fn a_new_batch_does_not_join_an_older_step_of_the_same_name() {
        let mut w = world();
        begin(&mut w, 1, "дом");
        set_brush(&mut w, 1, &brush("A"));
        batch_end(&mut w, origin(1)).unwrap();
        begin(&mut w, 1, "дом");
        set_brush(&mut w, 1, &brush("B"));
        assert_eq!(labels(&w), ["Помощник: дом", "Помощник: дом"]);
    }

    #[test]
    fn a_batch_belongs_to_its_connection() {
        let mut w = world();
        begin(&mut w, 1, "дом");
        assert!(batch_begin(&mut w, None, origin(2)).unwrap_err().contains("another assistant connection"));
        assert!(batch_end(&mut w, origin(2)).unwrap_err().contains("another assistant connection"));
        assert!(undo_batch(&mut w, true, origin(2)).unwrap_err().contains("another assistant connection"));
        set_brush(&mut w, 1, &brush("A"));
        // another connection's command is a plain step, never part of the batch
        set_brush(&mut w, 2, &brush("B"));
        set_brush(&mut w, 1, &brush("C"));
        assert_eq!(labels(&w), ["Помощник: дом", "Помощник: Блок", "Помощник: дом"]);
        assert_eq!(w.resource::<History>().undo.iter().map(|g| g.assist_conn).collect::<Vec<_>>(), [Some(1), Some(2), Some(1)]);
        let r = undo_batch(&mut w, true, origin(1)).unwrap();
        assert_eq!(r["undone"].as_array().unwrap().len(), 1, "stops at the other connection's step");
        assert!(batch_end(&mut w, origin(1)).is_ok());
        // the person's button takes back any assistant's steps
        let r = undo_batch(&mut w, true, None).unwrap();
        assert_eq!(r["undone"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_batch_ends_after_its_command_limit() {
        let mut w = world();
        begin(&mut w, 1, "много");
        w.resource_mut::<Link>().batch.as_mut().unwrap().commands = BATCH_COMMANDS - 1;
        set_brush(&mut w, 1, &brush("A"));
        assert!(w.resource::<Link>().batch.is_some(), "the 500th command is still in it");
        set_brush(&mut w, 1, &brush("B"));
        assert!(w.resource::<Link>().batch.is_none());
        assert_eq!(labels(&w), ["Помощник: много", "Помощник: Блок"]);
        let b = Batch { started: Instant::now() - Duration::from_secs(BATCH_MINUTES * 60 + 1), ..Batch::new("x".into(), 7, 1) };
        assert!(b.over().is_some());
        assert_eq!(Batch::new("x".into(), 7, 1).stale(Some(8), true), Some("открыта другая карта"));
        assert_eq!(Batch::new("x".into(), 7, 1).stale(Some(7), false), Some("доступ помощнику закрыт"));
        assert_eq!(Batch::new("x".into(), 7, 1).stale(Some(7), true), Some("помощник отключился"));
    }

    #[test]
    fn the_assistant_undoes_and_redoes_only_its_own_steps() {
        let mut w = world();
        set_brush(&mut w, 1, &brush("A"));
        assert!(undo_step(&mut w, false, origin(2)).unwrap_err().contains("not yours"));
        undo_step(&mut w, false, origin(1)).unwrap();
        assert!(undo_step(&mut w, true, origin(2)).unwrap_err().contains("not one you undid"));
        undo_step(&mut w, true, origin(1)).unwrap();
        assert_eq!(w.resource::<Editor>().doc.solid(2), Some(brush("A").as_str()));
        // the person's step on top
        push(&mut w, Group { label: "Покрасить".into(), ..Default::default() });
        assert!(undo_step(&mut w, false, origin(1)).is_err());
        assert!(undo_batch(&mut w, true, origin(1)).unwrap_err().contains("not yours"));
    }
}
