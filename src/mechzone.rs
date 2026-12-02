//! What a zone does: only tells (trigger_multiple / trigger_once), hurts (trigger_hurt), pushes (trigger_push) or
//! carries to another place (trigger_teleport aimed at an info_teleport_destination). Switching the kind keeps the
//! zone's brushes, name, rows and who it is for, and drops the keys of the other kinds.

use bevy::prelude::*;
use serde_json::json;

use crate::actions::ActionResult;
use crate::doc::{Ent, Head, fmt_num};
use crate::editor::Editor;
use crate::mech;

/// On the arrival point: the targetname of the zone it serves.
pub const DEST_OF: &str = "rh_dest_of";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoneKind {
    Tell,
    Hurt,
    Push,
    Carry,
}

impl ZoneKind {
    pub fn of(class: &str) -> Option<ZoneKind> {
        match class.to_ascii_lowercase().as_str() {
            "trigger_multiple" | "trigger_once" => Some(ZoneKind::Tell),
            "trigger_hurt" => Some(ZoneKind::Hurt),
            "trigger_push" => Some(ZoneKind::Push),
            "trigger_teleport" => Some(ZoneKind::Carry),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ZoneKind::Tell => "tell",
            ZoneKind::Hurt => "hurt",
            ZoneKind::Push => "push",
            ZoneKind::Carry => "carry",
        }
    }
}

/// Keys only one kind has.
const KIND_KEYS: &[&str] = &["wait", "damage", "damagecap", "damagetype", "damagemodel", "nodmgforce", "speed", "pushdir", "alternateticksfix", "target", "landmark"];

/// Where a push zone pushes: (key, word, pushdir as pitch yaw roll).
pub const PUSH_DIRS: [(&str, &str, &str); 5] = [("up", "вверх", "-90 0 0"), ("x", "по красной оси", "0 0 0"), ("-x", "против красной", "0 180 0"), ("y", "по зелёной оси", "0 90 0"), ("-y", "против зелёной", "0 270 0")];

/// The arrival point of a carrying zone.
pub fn dest_of(doc: &crate::doc::Doc, h: &Head) -> Option<u64> {
    let t = h.get("target").filter(|t| !t.is_empty())?;
    doc.heads().into_iter().find(|(_, d)| d.class().eq_ignore_ascii_case("info_teleport_destination") && d.get("targetname").is_some_and(|n| n.eq_ignore_ascii_case(t))).map(|(id, _)| id)
}

/// The zone `id` does `kind` now. One undo step; a carrying zone gets an arrival point beside it.
pub fn set_kind(world: &mut World, id: u64, kind: ZoneKind) -> ActionResult {
    let bx = mech::brushes_of(world, id).1;
    let fresh = world.resource_mut::<Editor>().doc.alloc_id();
    let mut points: Vec<(u64, Option<Ent>)> = Vec::new();
    let (before, mut h) = {
        let doc = &world.resource::<Editor>().doc;
        let before = doc.head(id).ok_or(format!("нет вещи {id}"))?;
        let now = ZoneKind::of(before.class()).ok_or("это не зона")?;
        if now == kind {
            return Ok(json!({"id": id, "kind": kind.key()}));
        }
        let mut h = before.clone();
        let old_dest = if now == ZoneKind::Carry { dest_of(doc, &before) } else { None };
        h.kv.retain(|(k, _)| !KIND_KEYS.iter().any(|x| x.eq_ignore_ascii_case(k)));
        match kind {
            ZoneKind::Tell => {
                h.set("classname", "trigger_multiple");
                h.set("wait", "1");
            }
            ZoneKind::Hurt => {
                h.set("classname", "trigger_hurt");
                // per second; the engine deals it in half-second steps
                h.set("damage", "20");
                h.set("damagecap", "20");
                h.set("damagetype", "0");
                h.set("damagemodel", "0");
                h.set("nodmgforce", "0");
            }
            ZoneKind::Push => {
                h.set("classname", "trigger_push");
                h.set("speed", "400");
                h.set("pushdir", PUSH_DIRS[0].2);
                h.set("alternateticksfix", "0");
            }
            ZoneKind::Carry => {
                h.set("classname", "trigger_teleport");
                let name = mech::ensure_name(doc, id, &mut h);
                let mut names = mech::Names::of(doc);
                names.unique(&name);
                let dest = names.unique(&format!("{name}_dest"));
                h.set("target", dest.clone());
                // stand a little past the zone, on its floor
                let at = bx.map_or([0.0; 3], |(lo, hi)| [hi[0] + 64.0, (lo[1] + hi[1]) / 2.0, lo[2]]);
                let kv = vec![
                    ("id".to_string(), fresh.to_string()),
                    ("classname".to_string(), "info_teleport_destination".to_string()),
                    ("targetname".to_string(), dest),
                    ("origin".to_string(), format!("{} {} {}", fmt_num(at[0] as f32), fmt_num(at[1] as f32), fmt_num(at[2] as f32))),
                    ("angles".to_string(), "0 0 0".to_string()),
                    (mech::NAME_KEY.to_string(), format!("Куда переносит «{}»", mech::shown_name(&h))),
                    (DEST_OF.to_string(), name),
                ];
                points.push((fresh, Some(Ent { kv, subs: String::new() })));
            }
        }
        // an arrival point made for this zone goes with the carrying
        if let Some(d) = old_dest.filter(|d| doc.head(*d).is_some_and(|x| x.get(DEST_OF).is_some())) {
            points.push((d, None));
        }
        (before, h)
    };
    if kind != ZoneKind::Carry {
        h.kv.retain(|(k, _)| !k.eq_ignore_ascii_case("target"));
    }
    crate::editor::apply_full(world, "Что делает зона", points, vec![(id, before, h)], None)?;
    mech::select_entity(world, id);
    Ok(json!({"id": id, "kind": kind.key()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(ZoneKind::of("trigger_once"), Some(ZoneKind::Tell));
        assert_eq!(ZoneKind::of("trigger_teleport"), Some(ZoneKind::Carry));
        assert_eq!(ZoneKind::of("func_door"), None);
        assert!(PUSH_DIRS.iter().all(|d| d.2.split(' ').count() == 3));
    }
}
