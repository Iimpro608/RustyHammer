//! «По счёту»: a thing does its action when every one of several buttons, levers or zones has been pressed,
//! or after one of them was pressed N times. Under it a math_counter `<target>_count`:
//!
//! * min 0, max N (the number of things for «все»); OnHitMax → the target's action;
//! * a plain button or a zone counts once: its moment → the counter Add 1 and → itself Lock (a zone
//!   Disable), so a second press of the same button is not a second press of «все»;
//! * a lever counts while it is on: OnIn → Add 1, OnOut → Subtract 1;
//! * «сбрасывать через T с»: OnChangedFromMin (the first press) → the counter SetValue 0 after T, and the
//!   locked ones Unlock / Enable after T. SetValue, not SetValueNoFire: only a value that passes through the
//!   counter clears its «max reached» guard, so OnHitMax can fire again.
//!
//! A counter found in any map reads the same way: a math_counter whose OnHitMax reaches the thing, fed by
//! rows that Add to it.

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Ent, Head, fmt_num};
use crate::editor::Editor;
use crate::mech::{self, Index, Kind, NAME_KEY};
use crate::outputs::{self, Output};

pub const CLASS: &str = "math_counter";
/// On the counter: «all» or «times», how it was meant; a counter from elsewhere is read by its rows.
pub const MODE_KEY: &str = "rh_count";

/// A counter as found in the map.
#[derive(Clone, Debug, Default)]
pub struct Count {
    pub id: u64,
    pub name: String,
    pub max: u32,
    /// Things that feed it: id and the moment that adds.
    pub sources: Vec<(u64, String)>,
    pub all: bool,
    /// What it does to the target: the action id (`Open`, `Enable+EnableCollision`).
    pub act: String,
    pub reset: Option<f32>,
}

fn rows_id(rows: &[&Output]) -> String {
    rows.iter().map(|r| if r.param.is_empty() { r.input.clone() } else { format!("{}:{}", r.input, r.param) }).collect::<Vec<_>>().join("+")
}

/// The counters whose OnHitMax reaches `target`.
pub fn counts_for(ix: &Index, target: u64) -> Vec<Count> {
    let mut out = Vec::new();
    for (cid, h) in &ix.heads {
        if !h.class().eq_ignore_ascii_case(CLASS) {
            continue;
        }
        let rows = outputs::rows(&h.conn);
        let hit: Vec<&Output> = rows.iter().filter(|r| r.event.eq_ignore_ascii_case("OnHitMax") && ix.reach(&r.target).contains(&target)).collect();
        if hit.is_empty() {
            continue;
        }
        out.push(read(ix, *cid, h, &rows_id(&hit)));
    }
    out.sort_by_key(|c| c.id);
    out
}

fn read(ix: &Index, cid: u64, h: &Head, act: &str) -> Count {
    let name = h.get("targetname").unwrap_or("").to_string();
    let mut sources: Vec<(u64, String)> = Vec::new();
    for (from, r) in ix.incoming(cid) {
        if r.input.eq_ignore_ascii_case("Add") && !sources.iter().any(|s| s.0 == from) {
            sources.push((from, r.event.clone()));
        }
    }
    let reset = outputs::rows(&h.conn)
        .iter()
        .find(|r| r.event.eq_ignore_ascii_case("OnChangedFromMin") && r.input.eq_ignore_ascii_case("SetValue") && r.target.eq_ignore_ascii_case(&name))
        .map(|r| r.delay_s());
    let max = mech::num(h, "max", 0.0).max(0.0) as u32;
    let all = match h.get(MODE_KEY) {
        Some("all") => true,
        Some("times") => false,
        _ => sources.len() > 1,
    };
    Count { id: cid, name, max, sources, all, act: act.to_string(), reset }
}

/// The counter a row of a thing feeds: the counter's id when `target` names one.
pub fn counter_target(ix: &Index, counter: u64) -> Vec<u64> {
    let Some(h) = ix.heads.get(&counter).filter(|h| h.class().eq_ignore_ascii_case(CLASS)) else { return Vec::new() };
    outputs::rows(&h.conn).iter().filter(|r| r.event.eq_ignore_ascii_case("OnHitMax")).flat_map(|r| ix.reach(&r.target)).collect()
}

/// What a source does to count: a lever adds when on and takes back when off; the rest add and stop.
fn feeds(h: &Head) -> Option<(&'static str, Option<&'static str>, Option<(&'static str, &'static str)>)> {
    match mech::kind_of(h.class()) {
        Kind::Button if mech::flags(h) & mech::SF_BUTTON_TOGGLE != 0 => Some(("OnIn", Some("OnOut"), None)),
        Kind::Button => Some(("OnPressed", None, Some(("Lock", "Unlock")))),
        Kind::Zone if h.class().eq_ignore_ascii_case("trigger_once") => Some(("OnStartTouch", None, None)),
        Kind::Zone => Some(("OnStartTouch", None, Some(("Disable", "Enable")))),
        _ => None,
    }
}

/// A counter of «По счёту»: made by the editor, or one whose rows are only those the card reads. The card
/// of what it opens stands for it, so the view neither draws nor picks it.
pub fn backstage(e: &crate::doc::Ent) -> bool {
    if !e.class().eq_ignore_ascii_case(CLASS) {
        return false;
    }
    if e.get(MODE_KEY).is_some() {
        return true;
    }
    let rows = outputs::rows(&e.conn());
    rows.iter().any(|r| r.event.eq_ignore_ascii_case("OnHitMax")) && rows.iter().all(|r| r.event.eq_ignore_ascii_case("OnHitMax") || r.event.eq_ignore_ascii_case("OnChangedFromMin"))
}

/// Whether a thing can be one of the presses.
pub fn can_feed(h: &Head) -> bool {
    feeds(h).is_some()
}

/// Whether a source is a lever or switch: it counts while on, and a reset would put the count out of step.
pub fn is_switch(h: &Head) -> bool {
    feeds(h).is_some_and(|f| f.1.is_some())
}

/// What to set up: the sources, «все» or N presses of one, the action, the reset.
/// None keeps what the counter had: N, the action, the reset (0 turns the reset off).
pub struct Spec {
    pub sources: Vec<u64>,
    pub all: bool,
    pub n: Option<u32>,
    pub act: Option<String>,
    pub reset: Option<f32>,
}

fn to_ent(doc: &crate::doc::Doc, id: u64, h: &Head) -> Result<Ent, String> {
    let mut e = doc.get(id).cloned().ok_or(format!("нет вещи {id}"))?;
    e.kv = h.kv.clone();
    e.set_conn(&h.conn);
    Ok(e)
}

/// Rows of a source that belong to the counter `name`: to it, and the source's own lock at the same moment.
fn strip(h: &mut Head, name: &str, nl: &str, sep: char) {
    let own = h.get("targetname").unwrap_or("").to_string();
    let rows = outputs::rows(&h.conn);
    let moments: Vec<String> = rows.iter().filter(|r| r.target.eq_ignore_ascii_case(name)).map(|r| r.event.to_ascii_lowercase()).collect();
    let keep: Vec<Output> = rows
        .into_iter()
        .filter(|r| !r.target.eq_ignore_ascii_case(name))
        .filter(|r| !(r.target.eq_ignore_ascii_case(&own) && !own.is_empty() && moments.contains(&r.event.to_ascii_lowercase()) && (r.input.eq_ignore_ascii_case("Lock") || r.input.eq_ignore_ascii_case("Disable"))))
        .collect();
    if keep.len() != outputs::rows(&h.conn).len() {
        h.conn = outputs::splice(&h.conn, &keep, nl, sep);
    }
}

/// Sets up, changes (`spec`) or takes away (None) the counting of `target`. One undo step.
pub fn set(world: &mut World, target: u64, spec: Option<Spec>) -> ActionResult {
    let middle = mech::brushes_of(world, target).1.map(|(lo, hi)| [0, 1, 2].map(|k| ((lo[k] + hi[k]) / 2.0).round()));
    let fresh = world.resource_mut::<Editor>().doc.alloc_id();
    let removing = spec.is_none();
    let mut points: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut brushes: Vec<(u64, Head, Head)> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        let doc = &ed.doc;
        let (nl, sep) = (doc.line_break(), doc.output_sep());
        let ix = mech::index(doc, 0);
        let th0 = doc.head(target).ok_or(format!("нет вещи {target}"))?;
        // a piece of «Сменяемое» is counted for its whole set: the action goes to its state
        let (target, th0) = match crate::mechset::set_of(&th0).and_then(|s| crate::mechset::sets_of(doc).get(&s).and_then(|s| s.state)) {
            Some(st) if st != target => (st, doc.head(st).ok_or("нет вещи")?),
            _ => (target, th0),
        };
        let old = counts_for(&ix, target).into_iter().next();
        // names given in this step are taken at once: two unnamed buttons must not get the same one
        let mut names = mech::Names::of(doc);
        let name_it = |h: &mut Head, names: &mut mech::Names| -> String {
            if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
                return n.to_string();
            }
            let (plain, t) = match h.get(NAME_KEY).filter(|p| !p.is_empty()).map(str::to_string) {
                Some(p) => {
                    let t = names.unique(&mech::translit(&p));
                    (p, t)
                }
                None => names.fresh(mech::word_of(h)),
            };
            h.set(NAME_KEY, plain);
            h.set("targetname", t.clone());
            t
        };
        let mut heads: std::collections::BTreeMap<u64, (Head, Head)> = std::collections::BTreeMap::new();
        let take = |id: u64, heads: &mut std::collections::BTreeMap<u64, (Head, Head)>| -> Result<Head, String> {
            match heads.get(&id) {
                Some(h) => Ok(h.1.clone()),
                None => {
                    let h = doc.head(id).ok_or(format!("нет вещи {id}"))?;
                    heads.insert(id, (h.clone(), h.clone()));
                    Ok(h)
                }
            }
        };
        let put = |id: u64, h: Head, heads: &mut std::collections::BTreeMap<u64, (Head, Head)>| {
            if let Some(x) = heads.get_mut(&id) {
                x.1 = h;
            }
        };
        let cname = match &old {
            Some(c) if !c.name.is_empty() => c.name.clone(),
            _ => {
                let mut th = take(target, &mut heads)?;
                let tname = name_it(&mut th, &mut names);
                put(target, th, &mut heads);
                names.unique(&format!("{tname}_count"))
            }
        };
        // the old wiring goes first, from the old sources and the new ones alike
        if let Some(c) = &old {
            for (s, _) in &c.sources {
                let mut h = take(*s, &mut heads)?;
                strip(&mut h, &c.name, nl, sep);
                put(*s, h, &mut heads);
            }
        }
        match spec {
            None => {
                if let Some(c) = &old {
                    points.push((c.id, None));
                }
            }
            Some(sp) => {
                let mut srcs: Vec<u64> = Vec::new();
                for s in sp.sources {
                    if s != target && !srcs.contains(&s) {
                        srcs.push(s);
                    }
                }
                if srcs.is_empty() {
                    return Err("Выберите хотя бы одну кнопку, рычаг или зону".into());
                }
                if !sp.all && srcs.len() > 1 {
                    srcs.truncate(1);
                }
                let max = if sp.all { srcs.len() as u32 } else { sp.n.or(old.as_ref().filter(|c| !c.all).map(|c| c.max)).unwrap_or(3).max(1) };
                let tacts = mech::acts_of(&th0);
                let act = sp.act.or_else(|| old.as_ref().map(|c| c.act.clone())).filter(|a| tacts.iter().any(|x| x.1 == a.as_str())).unwrap_or_else(|| tacts.first().map(|a| a.1.to_string()).unwrap_or_default());
                if act.is_empty() || act == "Kill" {
                    return Err(format!("{} ничего не умеет делать по счёту", mech::word_of(&th0)));
                }
                let tname = heads.get(&target).map(|h| h.1.clone()).unwrap_or(th0.clone()).get("targetname").unwrap_or("").to_string();
                let any_switch = srcs.iter().any(|s| doc.head(*s).is_some_and(|h| is_switch(&h)));
                let reset = sp.reset.or(old.as_ref().and_then(|c| c.reset)).filter(|t| *t > 0.0 && !any_switch);
                let row = |event: &str, target: &str, input: &str, param: &str, delay: Option<f32>| {
                    let mut o = Output::new(event, target, input);
                    o.param = param.to_string();
                    if let Some(d) = delay {
                        o.delay = fmt_num(d);
                    }
                    o.sep = sep;
                    o
                };
                let mut crows: Vec<Output> = mech::act_rows(&act).into_iter().map(|(i, p)| row("OnHitMax", &tname, i, p, None)).collect();
                if let Some(t) = reset {
                    crows.push(row("OnChangedFromMin", &cname, "SetValue", "0", Some(t)));
                }
                for s in &srcs {
                    let mut h = take(*s, &mut heads)?;
                    let Some((on, off, lock)) = feeds(&h) else { return Err(format!("{} не нажимают: выберите кнопку, рычаг или зону", mech::word_of(&h))) };
                    let mut rows = outputs::rows(&h.conn);
                    rows.push(row(on, &cname, "Add", "1", None));
                    if let Some(off) = off {
                        rows.push(row(off, &cname, "Subtract", "1", None));
                    }
                    if let Some((l, u)) = lock.filter(|_| sp.all) {
                        let own = name_it(&mut h, &mut names);
                        rows.push(row(on, &own, l, "", None));
                        if let Some(t) = reset {
                            crows.push(row("OnChangedFromMin", &own, u, "", Some(t)));
                        }
                    }
                    h.conn = outputs::splice(&h.conn, &rows, nl, sep);
                    put(*s, h, &mut heads);
                }
                let origin = middle.unwrap_or_else(|| mech::num3(&th0, "origin"));
                let (cid, mut e) = match old.as_ref().and_then(|c| doc.get(c.id).cloned().map(|e| (c.id, e))) {
                    Some(x) => x,
                    None => (fresh, Ent { kv: vec![("id".into(), fresh.to_string()), ("classname".into(), CLASS.into()), ("targetname".into(), cname.clone())], subs: String::new() }),
                };
                e.set("origin", &format!("{} {} {}", fmt_num(origin[0] as f32), fmt_num(origin[1] as f32), fmt_num(origin[2] as f32)));
                e.set("startvalue", "0");
                e.set("min", "0");
                e.set("max", &max.to_string());
                e.set(MODE_KEY, if sp.all { "all" } else { "times" });
                e.set(NAME_KEY, &format!("Счёт: {}", { let p = mech::shown_name(&heads.get(&target).map(|h| h.1.clone()).unwrap_or(th0.clone())); if p.is_empty() { mech::word_of(&th0).to_string() } else { p } }));
                // the counter's own rows are all of this recipe: written anew
                e.set_conn(&outputs::splice("", &crows, nl, sep));
                points.push((cid, Some(e)));
            }
        }
        for (id, (before, after)) in heads {
            if before == after {
                continue;
            }
            if doc.is_point(id) {
                points.push((id, Some(to_ent(doc, id, &after)?)));
            } else {
                brushes.push((id, before, after));
            }
        }
    }
    let label = if removing { "Без счёта" } else { "По счёту" };
    crate::editor::apply_full(world, label, points, brushes, None)?;
    let ix = mech::index(&world.resource::<Editor>().doc, 0);
    Ok(json!(counts_for(&ix, target).iter().map(count_json).collect::<Vec<_>>()))
}

pub fn count_json(c: &Count) -> Value {
    json!({"id": c.id, "name": c.name, "max": c.max, "all": c.all, "act": c.act, "reset": c.reset, "sources": c.sources.iter().map(|s| json!({"id": s.0, "event": s.1})).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_counts() {
        let h = |kv: &[(&str, &str)]| Head { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), conn: String::new() };
        assert_eq!(feeds(&h(&[("classname", "func_button"), ("spawnflags", "1025")])).map(|f| f.0), Some("OnPressed"));
        assert!(is_switch(&h(&[("classname", "func_rot_button"), ("spawnflags", "1120")])));
        assert_eq!(feeds(&h(&[("classname", "trigger_once")])).and_then(|f| f.2), None);
        assert!(!can_feed(&h(&[("classname", "light")])));
    }

    #[test]
    fn own_lock_rows_go_with_the_counter() {
        let mut b = Head { kv: vec![("classname".into(), "func_button".into()), ("targetname".into(), "k1".into())], conn: String::new() };
        let rows = vec![Output::new("OnPressed", "gate_count", "Add"), Output::new("OnPressed", "k1", "Lock"), Output::new("OnPressed", "lamp", "TurnOn")];
        b.conn = outputs::splice("", &rows, "\n", '\x1b');
        strip(&mut b, "gate_count", "\n", '\x1b');
        let left: Vec<String> = outputs::rows(&b.conn).iter().map(|r| r.target.clone()).collect();
        assert_eq!(left, ["lamp"]);
    }
}
