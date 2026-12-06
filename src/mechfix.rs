//! «Восстанавливается»: a func_breakable that comes back after it broke, after some seconds or when a button
//! says so. A func_breakable is gone for good once broken, so the standard Source way:
//!
//! * `point_template <name>_tpl`: Template01 the breakable, flag 2 keeps its name on the copies, so every row
//!   aimed at it still reaches the one that stands; the template takes its entities out at the start…
//! * `logic_auto`: …and OnMapSpawn → `<name>_tpl` ForceSpawn puts the first one in;
//! * `logic_relay <name>_fix`, disabled at the start: OnTrigger → the template ForceSpawn and → itself Disable;
//! * the breakable: OnBreak → `<name>_fix` Enable, and for «через N с» OnBreak → `<name>_fix` Trigger after N s.
//!   A copy carries these rows too, so it comes back every time.
//!
//! The relay is enabled only between a break and the repair: a button pressed while the wall stands spawns no
//! second wall inside it.

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Ent, Head, fmt_num};
use crate::editor::Editor;
use crate::mech::{self, NAME_KEY};
use crate::outputs::{self, Output};

/// On the breakable: «button» or the seconds before it comes back.
pub const FIX_KEY: &str = "rh_restore";
/// On a control entity: the targetname of the breakable it serves.
pub const OF_KEY: &str = "rh_fix_of";
/// tpl, fix, start.
pub const PART_KEY: &str = "rh_fix_part";

pub const FIX_ACT: mech::Act = ("Починить", "Trigger");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Restore {
    Never,
    After(f32),
    Button,
}

impl Restore {
    pub fn of(h: &Head) -> Restore {
        match h.get(FIX_KEY).unwrap_or("") {
            "" => Restore::Never,
            "button" => Restore::Button,
            s => Restore::After(s.parse().unwrap_or(30.0)),
        }
    }
}

/// The control entities of the breakable named `name`: (id, part).
fn controls(heads: &[(u64, Head)], name: &str) -> Vec<(u64, String)> {
    heads
        .iter()
        .filter(|(_, h)| h.get(OF_KEY).is_some_and(|o| o.eq_ignore_ascii_case(name)))
        .map(|(id, h)| (*id, h.get(PART_KEY).unwrap_or("").to_string()))
        .collect()
}

/// The repair relay of a breakable, when it comes back.
pub fn fix_relay(doc: &crate::doc::Doc, h: &Head) -> Option<u64> {
    let name = h.get("targetname").filter(|n| !n.is_empty())?;
    let heads = doc.heads();
    controls(&heads, name).into_iter().find(|c| c.1 == "fix").map(|c| c.0)
}

fn to_ent(doc: &crate::doc::Doc, id: u64, h: Head) -> Result<Ent, String> {
    let mut e = doc.get(id).cloned().ok_or(format!("нет вещи {id}"))?;
    e.kv = h.kv;
    e.set_conn(&h.conn);
    Ok(e)
}

/// The breakable `id` comes back never, after some seconds, or by a button. One undo step.
pub fn restore(world: &mut World, id: u64, mode: Restore) -> ActionResult {
    let center = mech::brushes_of(world, id).1.map(|(lo, hi)| [0, 1, 2].map(|k| ((lo[k] + hi[k]) / 2.0).round()));
    let mut changes: Vec<(u64, Option<Ent>)> = Vec::new();
    // things already in the map, points or brush entities alike
    let mut things: Vec<(u64, Head)> = Vec::new();
    // ids for controls not made yet; unused ones are simply skipped
    let fresh: Vec<u64> = {
        let mut ed = world.resource_mut::<Editor>();
        (0..3).map(|_| ed.doc.alloc_id()).collect()
    };
    {
        let ed = world.resource::<Editor>();
        let doc = &ed.doc;
        let (nl, sep) = (doc.line_break(), doc.output_sep());
        let mut h = doc.head(id).ok_or(format!("нет вещи {id}"))?;
        if !h.class().eq_ignore_ascii_case("func_breakable") {
            return Err("Восстанавливаться может только то, что ломается".into());
        }
        let name = mech::ensure_name(doc, id, &mut h);
        let heads = doc.heads();
        let old = controls(&heads, &name);
        let old_of = |part: &str| old.iter().find(|c| c.1 == part).map(|c| c.0);
        let fix_name = old_of("fix")
            .and_then(|i| doc.head(i))
            .and_then(|h| h.get("targetname").map(str::to_string))
            .unwrap_or_else(|| mech::Names::of(doc).unique(&format!("{name}_fix")));
        let tpl_name = old_of("tpl")
            .and_then(|i| doc.head(i))
            .and_then(|h| h.get("targetname").map(str::to_string))
            .unwrap_or_else(|| {
                let mut n = mech::Names::of(doc);
                n.unique(&fix_name);
                n.unique(&format!("{name}_tpl"))
            });
        // the breakable's own rows to the relay go; the new ones follow
        let mut rows: Vec<Output> = outputs::rows(&h.conn).into_iter().filter(|o| !o.target.eq_ignore_ascii_case(&fix_name)).collect();
        match mode {
            Restore::Never => {
                h.kv.retain(|(k, _)| !k.eq_ignore_ascii_case(FIX_KEY));
                for (cid, _) in &old {
                    changes.push((*cid, None));
                }
                // rows of other things aimed at the relay would point at nothing
                for (oid, oh) in &heads {
                    if *oid == id || old.iter().any(|c| c.0 == *oid) {
                        continue;
                    }
                    let keep: Vec<Output> = outputs::rows(&oh.conn).into_iter().filter(|o| !o.target.eq_ignore_ascii_case(&fix_name)).collect();
                    if keep.len() != outputs::rows(&oh.conn).len() {
                        let mut oh = oh.clone();
                        oh.conn = outputs::splice(&oh.conn, &keep, nl, sep);
                        things.push((*oid, oh));
                    }
                }
            }
            Restore::After(_) | Restore::Button => {
                h.set(FIX_KEY, if let Restore::After(s) = mode { fmt_num(s.max(0.1)) } else { "button".into() });
                let mut enable = Output::new("OnBreak", &fix_name, "Enable");
                enable.sep = sep;
                rows.push(enable);
                if let Restore::After(s) = mode {
                    let mut t = Output::new("OnBreak", &fix_name, "Trigger");
                    t.delay = fmt_num(s.max(0.1));
                    t.sep = sep;
                    rows.push(t);
                }
                let origin = center.map_or_else(|| h.get("origin").unwrap_or("0 0 0").to_string(), |c| format!("{} {} {}", fmt_num(c[0] as f32), fmt_num(c[1] as f32), fmt_num(c[2] as f32)));
                let plain = mech::shown_name(&h);
                let mut fresh = fresh.iter().copied();
                let mut make = |part: &str, class: &str, tn: Option<&str>| -> (u64, Ent) {
                    if let Some(i) = old_of(part) {
                        if let Some(e) = doc.get(i).cloned() {
                            return (i, e);
                        }
                    }
                    let nid = fresh.next().unwrap_or_default();
                    let mut kv: Vec<(String, String)> = vec![("id".into(), nid.to_string()), ("classname".into(), class.into())];
                    if let Some(t) = tn {
                        kv.push(("targetname".into(), t.into()));
                    }
                    kv.push(("origin".into(), origin.clone()));
                    kv.push((OF_KEY.into(), name.clone()));
                    kv.push((PART_KEY.into(), part.into()));
                    (nid, Ent { kv, subs: String::new() })
                };
                let row = |event: &str, target: &str, input: &str| {
                    let mut o = Output::new(event, target, input);
                    o.sep = sep;
                    o
                };
                let (tid, mut tpl) = make("tpl", "point_template", Some(&tpl_name));
                tpl.set("Template01", &name);
                // 2: the copies keep the template's names
                tpl.set("spawnflags", "2");
                changes.push((tid, Some(tpl)));
                let (fid, mut fix) = make("fix", "logic_relay", Some(&fix_name));
                fix.set("StartDisabled", "1");
                fix.set(NAME_KEY, &plain);
                let conn = outputs::splice(&fix.conn(), &[row("OnTrigger", &tpl_name, "ForceSpawn"), row("OnTrigger", &fix_name, "Disable")], nl, sep);
                fix.set_conn(&conn);
                changes.push((fid, Some(fix)));
                let (sid, mut st) = make("start", "logic_auto", None);
                st.set("spawnflags", "1");
                let conn = outputs::splice(&st.conn(), &[row("OnMapSpawn", &tpl_name, "ForceSpawn")], nl, sep);
                st.set_conn(&conn);
                changes.push((sid, Some(st)));
            }
        }
        h.conn = outputs::splice(&h.conn, &rows, nl, sep);
        things.push((id, h));
    }
    let label = if mode == Restore::Never { "Не восстанавливается" } else { "Восстанавливается" };
    let mut others = Vec::new();
    {
        let doc = &world.resource::<Editor>().doc;
        for (tid, th) in things {
            if doc.is_point(tid) {
                changes.push((tid, Some(to_ent(doc, tid, th)?)));
            } else {
                let before = doc.head(tid).ok_or(format!("нет вещи {tid}"))?;
                if before != th {
                    others.push((tid, before, th));
                }
            }
        }
    }
    crate::editor::apply_full(world, label, changes, others, None)?;
    // the card stays on the breakable, not on the new helpers
    mech::select_entity(world, id);
    let h = world.resource::<Editor>().doc.head(id).ok_or("нет вещи")?;
    Ok(json!({"id": id, "restore": restore_json(Restore::of(&h))}))
}

pub fn restore_json(r: Restore) -> Value {
    match r {
        Restore::Never => json!("never"),
        Restore::Button => json!("button"),
        Restore::After(s) => json!(s),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_from_keys() {
        let mut h = Head { kv: vec![("classname".into(), "func_breakable".into())], conn: String::new() };
        assert_eq!(Restore::of(&h), Restore::Never);
        h.set(FIX_KEY, "button");
        assert_eq!(Restore::of(&h), Restore::Button);
        h.set(FIX_KEY, "12.5");
        assert_eq!(Restore::of(&h), Restore::After(12.5));
    }
}
