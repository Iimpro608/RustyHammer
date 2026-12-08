//! Models on the map: which ones draw the most triangles, and one-step fixes for their copies (fade with distance,
//! no baked shadow from small things, still props as prop_static).

use std::collections::HashMap;

use bevy::prelude::*;
use serde_json::{json, Value};

use crate::doc::{Doc, Ent};
use crate::editor::{self, Editor};

/// What the editor knows of a model file.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    pub ok: bool,
    pub tris: usize,
    pub lods: usize,
    /// Largest side of the rest pose bounds, units.
    pub size: f32,
    pub static_prop: bool,
    /// Share of the triangles in loose leaf-card pieces (model::card_share).
    pub cards: f32,
}

/// One model and its copies on the map.
#[derive(Clone, Debug, Default)]
pub struct Row {
    pub model: String,
    pub ids: Vec<u64>,
    pub facts: Facts,
    /// Triangles of all copies at full detail.
    pub tris: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Fade,
    Shadows,
    Static,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Fade, Kind::Shadows, Kind::Static];

    pub fn code(self) -> &'static str {
        match self {
            Kind::Fade => "fade",
            Kind::Shadows => "shadows",
            Kind::Static => "static",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Fade => "Исчезать вдали",
            Kind::Shadows => "Без тени у мелочи",
            Kind::Static => "Сделать неподвижными",
        }
    }

    pub fn what(self) -> &'static str {
        match self {
            Kind::Fade => "Мелкие и средние модели без дальности исчезания рисуются через всю карту. Им ставится дальность по размеру: мелочь пропадает за 15–20 м, средние вещи — за 30–60 м. Крупное не трогается.",
            Kind::Shadows => "Мелочь размером с ладонь отбрасывает в свет карты почти невидимые тени, а расчёт света на них тратит время. Тень у них выключается.",
            Kind::Static => "Эти модели поставлены как подвижные, но ничем не управляются и ни с чем не связаны. Каждая всё равно занимает место в общем счёте вещей, которые сервер шлёт игрокам. Станут неподвижными: на вид то же, а счёт меньше.",
        }
    }
}

/// Distances a copy of this size gets: (start, end) of fading, units. None: big enough to stay.
pub fn fade_for(size: f32) -> Option<(u32, u32)> {
    match size {
        s if s <= 0.0 => None,
        s if s < 24.0 => Some((800, 1000)),
        s if s < 64.0 => Some((1500, 1800)),
        s if s < 128.0 => Some((2500, 3000)),
        _ => None,
    }
}

/// Things this small lose their baked shadow.
const TINY: f32 = 24.0;

fn is_prop(class: &str) -> bool {
    matches!(class, "prop_static" | "prop_dynamic" | "prop_dynamic_override" | "prop_physics" | "prop_physics_multiplayer" | "prop_physics_override")
}

fn num(e: &Ent, k: &str) -> f32 {
    e.get(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
}

fn model_of(e: &Ent) -> Option<String> {
    e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".mdl")).map(crate::vfs::normalize)
}

/// Size of this copy: the model's size times its scale.
fn copy_size(e: &Ent, f: &Facts) -> f32 {
    f.size * editor::ent_scale(e)
}

pub fn rows(doc: &Doc, facts: &HashMap<String, Facts>) -> Vec<Row> {
    let mut by: HashMap<String, Row> = HashMap::new();
    for (id, e) in doc.points() {
        if !is_prop(&e.class().to_ascii_lowercase()) {
            continue;
        }
        let Some(m) = model_of(e) else { continue };
        let f = facts.get(&m).copied().unwrap_or_default();
        let r = by.entry(m.clone()).or_insert_with(|| Row { model: m, facts: f, ..Default::default() });
        r.ids.push(id);
        r.tris += f.tris;
    }
    let mut out: Vec<Row> = by.into_values().collect();
    out.sort_by(|a, b| b.tris.cmp(&a.tris).then(a.model.cmp(&b.model)));
    out
}

/// The copies a fix would change, with the new state of each.
pub fn changes(doc: &Doc, facts: &HashMap<String, Facts>, kind: Kind) -> Vec<(u64, Ent)> {
    let mut out = Vec::new();
    for (id, e) in doc.points() {
        let class = e.class().to_ascii_lowercase();
        if !is_prop(&class) {
            continue;
        }
        let Some(m) = model_of(e) else { continue };
        let Some(f) = facts.get(&m).filter(|f| f.ok) else { continue };
        let size = copy_size(e, f);
        let mut n = e.clone();
        match kind {
            Kind::Fade => {
                let Some((a, b)) = fade_for(size) else { continue };
                // a named or parented prop may be a moving part; screen-space fade reads the numbers as pixels
                let busy = |k: &str| e.get(k).is_some_and(|v| !v.trim().is_empty());
                if num(e, "fademaxdist") > 0.0 || num(e, "fademindist") > 0.0 || num(e, "screenspacefade") != 0.0 || busy("targetname") || busy("parentname") {
                    continue;
                }
                n.set("fademindist", a.to_string());
                n.set("fademaxdist", b.to_string());
            }
            Kind::Shadows => {
                if class != "prop_static" || size >= TINY || num(e, "disableshadows") != 0.0 {
                    continue;
                }
                n.set("disableshadows", "1");
            }
            Kind::Static => {
                if !still(e, &class, f) {
                    continue;
                }
                n = to_static(e);
            }
        }
        out.push((id, n));
    }
    out
}

/// A prop_dynamic nothing drives: no name, parent, outputs, animation or render effects, and a model built as static.
/// Physics props stay as they are even with motion off: in Garry's Mod the physics gun picks them up and moves them.
fn still(e: &Ent, class: &str, f: &Facts) -> bool {
    if class != "prop_dynamic" || !f.static_prop || has_outputs(&e.subs) || e.get(crate::things::STILL_KEY).is_some() {
        return false;
    }
    let busy = |k: &str| e.get(k).is_some_and(|v| !v.trim().is_empty());
    let off = |k: &str, def: &str| e.get(k).is_some_and(|v| v.trim() != def);
    !(busy("targetname") || busy("parentname") || busy("DefaultAnim") || off("health", "0") || off("body", "0") || off("SetBodyGroup", "0") || off("texframeindex", "0") || off("RandomAnimation", "0") || off("rendermode", "0") || off("renderfx", "0")
        || off("renderamt", "255") || off("rendercolor", "255 255 255") || off("modelscale", "1") || off("StartDisabled", "0") || off("spawnflags", "0"))
}

/// Whether the connections block (if any) holds an output.
fn has_outputs(subs: &str) -> bool {
    let mut inside = false;
    for l in subs.lines().map(str::trim) {
        if l == "connections" {
            inside = true;
        } else if inside && l == "}" {
            inside = false;
        } else if inside && l.starts_with('"') {
            return true;
        }
    }
    false
}

/// The keys a prop_static reads, in the copy's order; the rest of prop_dynamic's keys are dropped.
const STATIC_KEYS: [&str; 13] = [
    "id", "classname", "origin", "angles", "model", "skin", "solid", "fademindist", "fademaxdist", "fadescale", "screenspacefade", "lightingorigin", "disableshadows",
];

fn to_static(e: &Ent) -> Ent {
    let mut n = Ent { kv: Vec::new(), subs: e.subs.clone() };
    for (k, v) in &e.kv {
        if STATIC_KEYS.iter().any(|s| s.eq_ignore_ascii_case(k)) {
            n.kv.push((k.clone(), if k.eq_ignore_ascii_case("classname") { "prop_static".into() } else { v.clone() }));
        }
    }
    n
}

/// One undo step with the fix applied to the given copies.
pub fn apply(world: &mut World, kind: Kind, list: Vec<(u64, Ent)>) -> Result<usize, String> {
    let n = list.len();
    if n == 0 {
        return Err("нечего менять".into());
    }
    editor::apply_mixed(world, kind.title(), list.into_iter().map(|(id, e)| (id, Some(e))).collect(), Vec::new())?;
    Ok(n)
}

/// What the editor knows of each model on the map; models not loaded yet are loaded.
pub fn facts(world: &mut World) -> HashMap<String, Facts> {
    let Some(ed) = world.get_resource::<Editor>() else { return HashMap::new() };
    let mut models: Vec<String> = ed.doc.points().filter(|(_, e)| is_prop(&e.class().to_ascii_lowercase())).filter_map(|(_, e)| e.get("model").map(String::from)).collect();
    models.sort();
    models.dedup();
    let mut out = HashMap::new();
    for m in models {
        let key = crate::vfs::normalize(&m);
        if out.contains_key(&key) {
            continue;
        }
        let f = match editor::model_info(world, &key) {
            // vbsp deletes a prop_static whose model may only be physics, so such a model is never offered as static
            Some(i) => Facts { ok: i.ok, tris: i.tris, lods: i.lods.max(1), size: (i.max - i.min).max_element(), static_prop: i.static_prop && !i.physics_only, cards: i.card_share },
            None => Facts::default(),
        };
        out.insert(key, f);
    }
    out
}

pub fn row_json(r: &Row) -> Value {
    json!({"model": r.model, "copies": r.ids.len(), "tris": r.tris, "tris_one": r.facts.tris, "lods": r.facts.lods, "size": r.facts.size.round(), "ok": r.facts.ok})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn map(ents: &[&str]) -> Doc {
        let mut t = String::from("world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n");
        for (i, e) in ents.iter().enumerate() {
            t += &format!("entity\n{{\n\t\"id\" \"{}\"\n{e}}}\n", 10 + i);
        }
        Doc::from_text(PathBuf::from("t.vmf"), t).unwrap()
    }

    fn facts() -> HashMap<String, Facts> {
        HashMap::from([
            ("models/cup.mdl".to_string(), Facts { ok: true, tris: 120, lods: 1, size: 8.0, static_prop: true, cards: 0.0 }),
            ("models/barrel.mdl".to_string(), Facts { ok: true, tris: 900, lods: 3, size: 48.0, static_prop: true, cards: 0.0 }),
            ("models/house.mdl".to_string(), Facts { ok: true, tris: 9000, lods: 1, size: 600.0, static_prop: true, cards: 0.0 }),
            ("models/door.mdl".to_string(), Facts { ok: true, tris: 300, lods: 1, size: 100.0, static_prop: false, cards: 0.0 }),
        ])
    }

    #[test]
    fn fade_goes_by_size_and_keeps_set_distances() {
        let d = map(&[
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/cup.mdl\"\n",
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/barrel.mdl\"\n",
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"fademaxdist\" \"4000\"\n",
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/house.mdl\"\n",
        ]);
        let ch = changes(&d, &facts(), Kind::Fade);
        assert_eq!(ch.iter().map(|(id, e)| (*id, e.get("fademaxdist").unwrap().to_string())).collect::<Vec<_>>(), vec![(10, "1000".into()), (11, "1800".into())]);
        let r = rows(&d, &facts());
        assert_eq!(r[0].model, "models/house.mdl");
        assert_eq!(r[1].tris, 1800);
    }

    #[test]
    fn shadows_only_on_small_static_props() {
        let d = map(&[
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/cup.mdl\"\n",
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/cup.mdl\"\n\t\"uniformscale\" \"4\"\n",
            "\t\"classname\" \"prop_static\"\n\t\"model\" \"models/barrel.mdl\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/cup.mdl\"\n",
        ]);
        let ch = changes(&d, &facts(), Kind::Shadows);
        assert_eq!(ch.iter().map(|c| c.0).collect::<Vec<_>>(), vec![10]);
        assert_eq!(ch[0].1.get("disableshadows"), Some("1"));
    }

    #[test]
    fn only_idle_dynamic_props_become_static() {
        let d = map(&[
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"origin\" \"1 2 3\"\n\t\"DefaultAnim\" \"\"\n\t\"rendercolor\" \"255 255 255\"\n\t\"solid\" \"6\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"targetname\" \"gate\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/door.mdl\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/barrel.mdl\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"x,Kill,,0,-1\"\n\t}\n",
        ]);
        let ch = changes(&d, &facts(), Kind::Static);
        assert_eq!(ch.len(), 1);
        let kv: Vec<_> = ch[0].1.kv.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(kv, vec!["id=10", "classname=prop_static", "model=models/barrel.mdl", "origin=1 2 3", "solid=6"]);
    }

    #[test]
    fn physics_props_stay_physics_even_with_motion_off() {
        let d = map(&[
            "\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"spawnflags\" \"8\"\n",
            "\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"spawnflags\" \"0\"\n",
            "\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"spawnflags\" \"12\"\n",
            "\t\"classname\" \"prop_physics\"\n\t\"model\" \"models/door.mdl\"\n\t\"spawnflags\" \"8\"\n",
        ]);
        let ch = changes(&d, &facts(), Kind::Static);
        // the physics gun moves a prop with motion off, so none of them is still
        assert!(ch.is_empty());
    }

    #[test]
    fn frozen_incompatible_dynamic_override_never_becomes_prop_static() {
        let d = map(&[
            "\t\"classname\" \"prop_dynamic_override\"\n\t\"model\" \"models/door.mdl\"\n\t\"rh_still\" \"1\"\n\t\"DefaultAnim\" \"\"\n\t\"RandomAnimation\" \"0\"\n",
            "\t\"classname\" \"prop_dynamic_override\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"rh_still\" \"1\"\n\t\"DefaultAnim\" \"\"\n\t\"RandomAnimation\" \"0\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/door.mdl\"\n\t\"DefaultAnim\" \"\"\n\t\"RandomAnimation\" \"0\"\n",
            "\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"rh_still\" \"1\"\n",
        ]);
        let ch = changes(&d, &facts(), Kind::Static);
        assert!(ch.is_empty(), "optimizer must never convert frozen override or non-static props to prop_static: {ch:?}");
    }
}
