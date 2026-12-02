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
//! A counter found in any map reads the same way when it is nothing more than this: a math_counter whose rows
//! are those above, OnHitMax to one thing. One that does more (fires an alarm too) is shown as it is, to look at.
//! Editing a counter of ours rewrites only the rows above and keeps every other row as written.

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
    /// Made here or nothing more than this recipe: the card may change it. Else it is only shown.
    pub editable: bool,
}

/// Keys a counter of this recipe has, made here or by Hammer from the same entity definition.
const RECIPE_KEYS: [&str; 9] = ["id", "classname", "targetname", "origin", "startvalue", "min", "max", "startdisabled", NAME_KEY];

/// A counter of another editor that is only this recipe: plain keys at their start values, OnHitMax to one
/// thing, and for a reset OnChangedFromMin → itself SetValue 0 or → a press Unlock / Enable.
fn fits(kv: &[(String, String)], conn: &str) -> bool {
    let get = |k: &str| kv.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|(_, v)| v.trim());
    if !get("classname").is_some_and(|c| c.eq_ignore_ascii_case(CLASS)) {
        return false;
    }
    if !kv.iter().all(|(k, _)| k.eq_ignore_ascii_case(MODE_KEY) || RECIPE_KEYS.iter().any(|r| r.eq_ignore_ascii_case(k))) {
        return false;
    }
    let zero = |k: &str| get(k).is_none_or(|v| v.parse::<f64>().is_ok_and(|x| x == 0.0));
    if !zero("startvalue") || !zero("min") || !zero("startdisabled") || !get("max").and_then(|v| v.parse::<f64>().ok()).is_some_and(|m| m >= 1.0) {
        return false;
    }
    let own = get("targetname").unwrap_or("");
    let rows = outputs::rows(conn);
    let hits: Vec<&Output> = rows.iter().filter(|r| r.event.eq_ignore_ascii_case("OnHitMax")).collect();
    if hits.is_empty() || hits.iter().any(|r| !r.target.eq_ignore_ascii_case(&hits[0].target)) {
        return false;
    }
    rows.iter().all(|r| {
        r.event.eq_ignore_ascii_case("OnHitMax")
            || (r.event.eq_ignore_ascii_case("OnChangedFromMin")
                && ((r.input.eq_ignore_ascii_case("SetValue") && r.param.trim() == "0" && !own.is_empty() && r.target.eq_ignore_ascii_case(own))
                    || r.input.eq_ignore_ascii_case("Unlock")
                    || r.input.eq_ignore_ascii_case("Enable")))
    })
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
        let mut c = read(ix, *cid, h, &rows_id(&hit));
        c.editable = h.get(MODE_KEY).is_some() || fits(&h.kv, &h.conn);
        out.push(c);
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
    Count { id: cid, name, max, sources, all, act: act.to_string(), reset, editable: false }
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
    e.get(MODE_KEY).is_some() || fits(&e.kv, &e.conn())
}

/// After a copy of a thing that works by count: the copy is a thing of its own, the presses stay with the original.
pub const COPY_NOTE: &str = "Копия без «По счёту»: кнопки и рычаги по-прежнему открывают оригинал. Для копии настройте «По счёту» на её карточке";

/// Shown on the target's card for a counter it cannot change.
pub const FOREIGN_NOTE: &str = "Этот счётчик сделан в другом редакторе — здесь его можно только посмотреть";

/// A row of the counter this recipe writes: OnHitMax to the target, the reset to itself, the unlock of a press.
fn owned(r: &Output, ix: &Index, target: u64, cname: &str, presses: &[String]) -> bool {
    if r.event.eq_ignore_ascii_case("OnHitMax") {
        return ix.reach(&r.target).contains(&target);
    }
    r.event.eq_ignore_ascii_case("OnChangedFromMin")
        && ((r.input.eq_ignore_ascii_case("SetValue") && r.target.eq_ignore_ascii_case(cname))
            || ((r.input.eq_ignore_ascii_case("Unlock") || r.input.eq_ignore_ascii_case("Enable")) && presses.iter().any(|p| !p.is_empty() && r.target.eq_ignore_ascii_case(p))))
}

/// The counter's rows with this recipe's rows now `mine`: every other row stays where and as it was; the recipe
/// goes where its first row stood.
fn with_own_rows(conn: &str, mine: Vec<Output>, is_owned: impl Fn(&Output) -> bool) -> Vec<Output> {
    let rows = outputs::rows(conn);
    let at = rows.iter().position(&is_owned);
    let mut out: Vec<Output> = rows.into_iter().filter(|r| !is_owned(r)).collect();
    let at = at.unwrap_or(out.len()).min(out.len());
    out.splice(at..at, mine);
    out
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
    let counts = |r: &Output| r.target.eq_ignore_ascii_case(name) && (r.input.eq_ignore_ascii_case("Add") || r.input.eq_ignore_ascii_case("Subtract"));
    let moments: Vec<String> = rows.iter().filter(|r| counts(r)).map(|r| r.event.to_ascii_lowercase()).collect();
    let keep: Vec<Output> = rows
        .into_iter()
        .filter(|r| !counts(r))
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
        if old.as_ref().is_some_and(|c| !c.editable) {
            return Err(FOREIGN_NOTE.into());
        }
        // names of the presses before and after: their unlock rows on the counter are the recipe's own
        let mut presses: Vec<String> = old.iter().flat_map(|c| c.sources.iter()).filter_map(|s| ix.heads.get(&s.0).and_then(|h| h.get("targetname")).map(str::to_string)).collect();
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
                    let mut e = doc.get(c.id).cloned().ok_or("нет счётчика")?;
                    let rest = with_own_rows(&e.conn(), Vec::new(), |r| owned(r, &ix, target, &c.name, &presses));
                    if rest.is_empty() {
                        points.push((c.id, None));
                    } else {
                        // rows another editor added stay, on a counter now shown as a thing of its own
                        let conn = outputs::splice(&e.conn(), &rest, nl, sep);
                        e.set_conn(&conn);
                        e.kv.retain(|(k, _)| k != MODE_KEY && k != NAME_KEY);
                        points.push((c.id, Some(e)));
                    }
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
                    None => {
                        let mut e = Ent { kv: vec![("id".into(), fresh.to_string()), ("classname".into(), CLASS.into()), ("targetname".into(), cname.clone())], subs: String::new() };
                        e.set("origin", &format!("{} {} {}", fmt_num(origin[0] as f32), fmt_num(origin[1] as f32), fmt_num(origin[2] as f32)));
                        e.set("startvalue", "0");
                        e.set("min", "0");
                        (fresh, e)
                    }
                };
                e.set("max", &max.to_string());
                e.set(MODE_KEY, if sp.all { "all" } else { "times" });
                e.set(NAME_KEY, &format!("Счёт: {}", { let p = mech::shown_name(&heads.get(&target).map(|h| h.1.clone()).unwrap_or(th0.clone())); if p.is_empty() { mech::word_of(&th0).to_string() } else { p } }));
                presses.extend(srcs.iter().filter_map(|s| heads.get(s).map(|h| h.1.clone()).or_else(|| doc.head(*s)).and_then(|h| h.get("targetname").map(str::to_string))));
                let now = with_own_rows(&e.conn(), crows, |r| owned(r, &ix, target, &cname, &presses));
                let conn = outputs::splice(&e.conn(), &now, nl, sep);
                e.set_conn(&conn);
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

/// After things were deleted: a counter of ours whose target went goes too, one whose presses went counts the
/// ones left (and goes when none are left). Joined to the deletion's undo step.
pub fn tidy(world: &mut World) -> Result<(), String> {
    let (points, heads) = {
        let doc = &world.resource::<Editor>().doc;
        plan_tidy(doc)?
    };
    crate::editor::join_states(world, points)?;
    crate::editor::join_heads(world, heads)
}

fn plan_tidy(doc: &crate::doc::Doc) -> Result<(Vec<(u64, Option<Ent>)>, Vec<(u64, Head, Head)>), String> {
    let (nl, sep) = (doc.line_break(), doc.output_sep());
    let ix = mech::index(doc, 0);
    let mut points: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut heads: Vec<(u64, Head, Head)> = Vec::new();
    let ours: Vec<(u64, Ent)> = doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case(CLASS) && e.get(MODE_KEY).is_some()).map(|(i, e)| (i, e.clone())).collect();
    for (cid, e) in ours {
        let name = e.get("targetname").unwrap_or("").to_string();
        let mut sources: Vec<u64> = Vec::new();
        for (from, r) in ix.incoming(cid) {
            if r.input.eq_ignore_ascii_case("Add") && !sources.contains(&from) {
                sources.push(from);
            }
        }
        if counter_target(&ix, cid).is_empty() || sources.is_empty() {
            for s in &sources {
                let Some(before) = doc.head(*s) else { continue };
                let mut after = before.clone();
                strip(&mut after, &name, nl, sep);
                if after != before {
                    if doc.is_point(*s) {
                        points.push((*s, Some(to_ent(doc, *s, &after)?)));
                    } else {
                        heads.push((*s, before, after));
                    }
                }
            }
            // rows another editor added keep the counter, now shown as a thing of its own
            let left: Vec<Output> = outputs::rows(&e.conn()).into_iter().filter(|r| !r.event.eq_ignore_ascii_case("OnHitMax") && !r.event.eq_ignore_ascii_case("OnChangedFromMin")).collect();
            if left.is_empty() {
                points.push((cid, None));
            } else {
                let mut k = e.clone();
                k.set_conn(&outputs::splice(&e.conn(), &left, nl, sep));
                k.kv.retain(|(key, _)| key != MODE_KEY && key != NAME_KEY);
                points.push((cid, Some(k)));
            }
            continue;
        }
        // the unlock of a press that is gone; «все» is as many as are left
        let rows = outputs::rows(&e.conn());
        let keep: Vec<Output> = rows
            .iter()
            .filter(|r| !(r.event.eq_ignore_ascii_case("OnChangedFromMin") && (r.input.eq_ignore_ascii_case("Unlock") || r.input.eq_ignore_ascii_case("Enable")) && ix.reach(&r.target).is_empty()))
            .cloned()
            .collect();
        let mut k = e.clone();
        if keep.len() != rows.len() {
            k.set_conn(&outputs::splice(&e.conn(), &keep, nl, sep));
        }
        if e.get(MODE_KEY) == Some("all") && mech::num3_or(&e, "max") != sources.len() as f64 {
            k.set("max", &sources.len().to_string());
        }
        if k != e {
            points.push((cid, Some(k)));
        }
    }
    Ok((points, heads))
}

pub fn count_json(c: &Count) -> Value {
    json!({"id": c.id, "name": c.name, "max": c.max, "all": c.all, "act": c.act, "reset": c.reset, "sources": c.sources.iter().map(|s| json!({"id": s.0, "event": s.1})).collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_recipe_is_read_as_ours() {
        let kv = |v: &[(&str, &str)]| v.iter().map(|(k, x)| (k.to_string(), x.to_string())).collect::<Vec<_>>();
        let base = kv(&[("id", "9"), ("classname", "math_counter"), ("targetname", "c"), ("startvalue", "0"), ("min", "0"), ("max", "3"), ("StartDisabled", "0"), ("origin", "0 0 0")]);
        let conn = |rows: &[Output]| outputs::splice("", rows, "\n", '\x1b');
        let open = Output::new("OnHitMax", "gate", "Open");
        assert!(fits(&base, &conn(&[open.clone()])));
        let mut reset = Output::new("OnChangedFromMin", "c", "SetValue");
        reset.param = "0".into();
        assert!(fits(&base, &conn(&[open.clone(), reset, Output::new("OnChangedFromMin", "k1", "Unlock")])));
        // an alarm beside the gate, a second target, a key of its own: shown as it is
        assert!(!fits(&base, &conn(&[open.clone(), Output::new("OnHitMax", "alarm", "PlaySound")])));
        assert!(!fits(&base, &conn(&[open.clone(), Output::new("OnHitMin", "lamp", "TurnOff")])));
        let mut more = base.clone();
        more.push(("startvalue2".into(), "1".into()));
        assert!(!fits(&more, &conn(&[open.clone()])));
        let mut started = base.clone();
        started[3].1 = "1".into();
        assert!(!fits(&started, &conn(&[open])));
    }

    #[test]
    fn rows_of_others_stay_in_place() {
        let rows = vec![Output::new("OnHitMax", "gate", "Open"), Output::new("OnHitMax", "alarm", "PlaySound"), Output::new("OnHitMin", "lamp", "TurnOff")];
        let conn = outputs::splice("", &rows, "\n", '\x1b');
        let mine = |r: &Output| r.target == "gate";
        let now = with_own_rows(&conn, vec![Output::new("OnHitMax", "gate", "Close")], mine);
        let got: Vec<(String, String)> = now.iter().map(|r| (r.target.clone(), r.input.clone())).collect();
        assert_eq!(got, [("gate".to_string(), "Close".to_string()), ("alarm".into(), "PlaySound".into()), ("lamp".into(), "TurnOff".into())]);
        let text = outputs::splice(&conn, &now, "\n", '\x1b');
        for l in conn.lines().filter(|l| !l.contains("gate")) {
            assert!(text.contains(l), "{l} kept byte for byte");
        }
    }

    fn map() -> crate::doc::Doc {
        let ent = |id: u32, class: &str, name: &str, rows: &str| {
            format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\t\"origin\" \"0 0 0\"\n{rows}}}\n")
        };
        let rows = |r: &[&str]| format!("\tconnections\n\t{{\n{}\t}}\n", r.iter().map(|x| format!("\t\t{x}\n")).collect::<String>());
        let counter = ent(5, "math_counter", "c", &rows(&["\"OnHitMax\" \"lamp,TurnOn,,0,-1\""])).replace("\t\"origin\"", "\t\"rh_count\" \"all\"\n\t\"max\" \"2\"\n\t\"origin\"");
        let text = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{}{}{}{}",
            ent(2, "light", "lamp", ""),
            ent(3, "logic_relay", "k1", &rows(&["\"OnTrigger\" \"c,Add,1,0,-1\"", "\"OnTrigger\" \"lamp,Toggle,,0,-1\""])),
            ent(4, "logic_relay", "k2", &rows(&["\"OnTrigger\" \"c,Add,1,0,-1\""])),
            counter
        );
        crate::doc::Doc::from_text("t.vmf".into(), text).unwrap()
    }

    #[test]
    fn a_press_gone_counts_the_rest() {
        let mut d = map();
        d.put(4, None).unwrap();
        let (points, heads) = plan_tidy(&d).unwrap();
        assert!(heads.is_empty());
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].0, 5);
        assert_eq!(points[0].1.as_ref().and_then(|e| e.get("max")), Some("1"));
    }

    #[test]
    fn the_target_gone_takes_the_counter() {
        let mut d = map();
        d.put(2, None).unwrap();
        let (points, _) = plan_tidy(&d).unwrap();
        assert!(points.iter().any(|(id, e)| *id == 5 && e.is_none()), "the counter goes");
        let k1 = points.iter().find(|p| p.0 == 3).and_then(|p| p.1.as_ref()).expect("the press loses its row");
        let left: Vec<String> = outputs::rows(&k1.conn()).iter().map(|r| r.input.clone()).collect();
        assert_eq!(left, ["Toggle"], "only the row to the counter goes");
        assert!(points.iter().any(|p| p.0 == 4 && p.1.as_ref().is_some_and(|e| e.conn().trim().is_empty() || outputs::rows(&e.conn()).is_empty())));
    }

    #[test]
    fn nothing_to_tidy_on_a_whole_map() {
        let (points, heads) = plan_tidy(&map()).unwrap();
        assert!(points.is_empty() && heads.is_empty());
    }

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
