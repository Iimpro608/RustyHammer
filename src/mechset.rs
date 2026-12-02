//! «Сменяемое»: pieces of one place that a button or a lever shows and hides together, and optionally other
//! pieces hidden in their stead — the whole fortress and its ruin. Written as
//!
//! * pieces: one name per side and kind (`<set>_blocks`, `<set>_alt_fire`…), `rh_set` and `rh_side` (1 the
//!   set itself, 0 the pieces shown instead of it); blocks become a func_brush, models a prop_dynamic;
//! * `logic_branch <set>_state`: InitialValue 1 when the set is seen at the start; OnTrue → `<set>_show`,
//!   OnFalse → `<set>_hide`;
//! * `logic_relay <set>_show` / `<set>_hide`: an explicit show or hide row for every name of both sides;
//! * `logic_auto`: OnMapSpawn → `<set>_state` Test, so the start always matches InitialValue.
//!
//! Links send SetValueTest 1 / 0 or ToggleTest to the branch, never Toggle to the pieces: the pieces cannot
//! drift out of step with the state, whatever presses what and in which order.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Doc, Ent, Head, SolidOwner, fmt_num};
use crate::editor::{Editor, History};
use crate::mech::{self, NAME_KEY, Names};
use crate::outputs::{self, Output};

pub const SET_KEY: &str = "rh_set";
pub const SIDE_KEY: &str = "rh_side";
/// What a control entity of the set is: state, show, hide, start.
pub const PART_KEY: &str = "rh_set_part";

/// What the actions on a set send to its branch.
pub const SET_ACTS: [mech::Act; 3] = [("Показать", "SetValueTest:1"), ("Спрятать", "SetValueTest:0"), ("Переключить", "ToggleTest")];

/// A kind of piece: its name suffix, its rows and its start keys.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Group {
    Blocks,
    Models,
    Fire,
    Light,
    Sound,
}

impl Group {
    pub fn of(class: &str) -> Option<Group> {
        match class.to_ascii_lowercase().as_str() {
            "func_brush" => Some(Group::Blocks),
            "prop_static" | "prop_dynamic" | "prop_dynamic_override" => Some(Group::Models),
            "env_fire" => Some(Group::Fire),
            "light" | "light_spot" => Some(Group::Light),
            "ambient_generic" => Some(Group::Sound),
            _ => None,
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Group::Blocks => "blocks",
            Group::Models => "models",
            Group::Fire => "fire",
            Group::Light => "light",
            Group::Sound => "sound",
        }
    }

    /// Rows that show it (`on`) or hide it.
    fn rows(self, on: bool) -> &'static [(&'static str, &'static str)] {
        match (self, on) {
            (Group::Blocks, true) => &[("Enable", "")],
            (Group::Blocks, false) => &[("Disable", "")],
            // prop_dynamic Disable only stops drawing it: the collision goes with its own input
            (Group::Models, true) => &[("Enable", ""), ("EnableCollision", "")],
            (Group::Models, false) => &[("Disable", ""), ("DisableCollision", "")],
            (Group::Fire, true) => &[("StartFire", "")],
            (Group::Fire, false) => &[("Extinguish", "1")],
            (Group::Light, true) => &[("TurnOn", "")],
            (Group::Light, false) => &[("TurnOff", "")],
            (Group::Sound, true) => &[("PlaySound", "")],
            (Group::Sound, false) => &[("StopSound", "")],
        }
    }

    /// The keys a piece starts the game with, seen (`on`) or not. The relays set the same state on spawn;
    /// these keys make the first frame right and give a lamp its baked style.
    fn start(self, h: &mut Head, on: bool) {
        let f = mech::flags(h);
        let flag = |f: u32, bit: u32, set: bool| if set { f | bit } else { f & !bit };
        match self {
            Group::Blocks => {
                h.set("StartDisabled", if on { "0" } else { "1" });
                // 0: solid while shown, not solid while hidden
                h.set("Solidity", "0");
            }
            Group::Models => {
                if h.class().eq_ignore_ascii_case("prop_static") {
                    h.set("classname", "prop_dynamic");
                }
                h.set("StartDisabled", if on { "0" } else { "1" });
                if h.get("solid").is_none() {
                    h.set("solid", "6");
                }
            }
            // 1 burns until put out; 4 lit at the start
            Group::Fire => h.set("spawnflags", flag(flag(f, 1, true), mech::SF_FIRE_ON, on).to_string()),
            Group::Light => h.set("spawnflags", flag(f, mech::SF_LIGHT_DARK, !on).to_string()),
            Group::Sound => h.set("spawnflags", flag(f, mech::SF_SOUND_SILENT, !on).to_string()),
        }
    }
}

/// A set as found in the map.
#[derive(Clone, Debug, Default)]
pub struct Set {
    pub base: String,
    pub plain: String,
    /// Seen when the game starts.
    pub shown: bool,
    pub state: Option<u64>,
    pub show: Option<u64>,
    pub hide: Option<u64>,
    pub start: Option<u64>,
    /// id, kind, side (1 the set, 0 shown instead of it), name.
    pub pieces: Vec<(u64, Group, u8, String)>,
}

impl Set {
    pub fn count(&self, side: u8) -> usize {
        self.pieces.iter().filter(|p| p.2 == side).count()
    }

    /// A piece of the set or one of its control entities.
    pub fn ids_has(&self, id: u64) -> bool {
        self.pieces.iter().any(|p| p.0 == id) || [self.state, self.show, self.hide, self.start].contains(&Some(id))
    }
}

/// The sets of a map by base name, from its heads.
pub fn sets<'a>(heads: impl Iterator<Item = (u64, &'a Head)>) -> BTreeMap<String, Set> {
    let mut out: BTreeMap<String, Set> = BTreeMap::new();
    for (id, h) in heads {
        let Some(base) = h.get(SET_KEY).filter(|s| !s.is_empty()) else { continue };
        let s = out.entry(base.to_ascii_lowercase()).or_insert_with(|| Set { base: base.to_string(), ..Default::default() });
        match h.get(PART_KEY).unwrap_or("") {
            "state" => {
                s.state = Some(id);
                s.shown = mech::num(h, "InitialValue", 0.0) != 0.0;
                s.plain = mech::shown_name(h);
            }
            "show" => s.show = Some(id),
            "hide" => s.hide = Some(id),
            "start" => s.start = Some(id),
            _ => {
                if let Some(g) = Group::of(h.class()) {
                    let side = if h.get(SIDE_KEY) == Some("0") { 0 } else { 1 };
                    s.pieces.push((id, g, side, h.get("targetname").unwrap_or("").to_string()));
                }
            }
        }
    }
    for s in out.values_mut() {
        s.pieces.sort_by_key(|p| p.0);
        if s.plain.is_empty() {
            s.plain = s.base.clone();
        }
    }
    out
}

pub fn sets_of(doc: &Doc) -> BTreeMap<String, Set> {
    let heads = doc.heads();
    sets(heads.iter().map(|(id, h)| (*id, h)))
}

/// The set a thing belongs to (a piece or a control entity).
pub fn set_of(h: &Head) -> Option<String> {
    h.get(SET_KEY).filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase())
}

/// What blocks a piece can be made of: world blocks, details and plain func_brush; a mechanism keeps its own.
fn brush_free(doc: &Doc, id: u64) -> Result<(), String> {
    let Some(owner) = doc.solid_owner(id) else { return Err(format!("нет блока {id}")) };
    let Some(e) = owner.entity() else { return Ok(()) };
    let h = doc.head(e).ok_or("нет вещи")?;
    match h.class().to_ascii_lowercase().as_str() {
        "func_detail" | "func_brush" | "func_illusionary" | "func_wall" => Ok(()),
        _ => Err(format!("Блок — часть механизма «{}»: его нельзя сделать сменяемым", mech::word_of(&h))),
    }
}

fn center(world: &World, points: &[u64], brushes: &[u64]) -> [f64; 3] {
    let ed = world.resource::<Editor>();
    let mut sum = [0.0; 3];
    let mut n = 0.0;
    for id in points {
        if let Some(o) = ed.doc.get(*id).and_then(|e| e.vec3("origin")) {
            (0..3).for_each(|k| sum[k] += o[k] as f64);
            n += 1.0;
        }
    }
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        for id in brushes {
            if let Some(i) = b.info.get(id) {
                (0..3).for_each(|k| sum[k] += (i.geo.lo[k] + i.geo.hi[k]) / 2.0);
                n += 1.0;
            }
        }
    }
    if n == 0.0 { [0.0; 3] } else { sum.map(|c| (c / n).round()) }
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt_num(v[0] as f32), fmt_num(v[1] as f32), fmt_num(v[2] as f32))
}

/// The control entities' rows: the relays show and hide every name; the branch calls them; the start tests.
fn control_rows(base_state: &str, show: &str, hide: &str, names: &[(u8, Group, String)]) -> (Vec<Output>, Vec<Output>, Vec<Output>, Vec<Output>) {
    let mut sr = Vec::new();
    let mut hr = Vec::new();
    for (side, g, n) in names {
        for (on, list) in [(true, &mut sr), (false, &mut hr)] {
            // the other side shows when the set hides
            for (inp, par) in g.rows(on == (*side == 1)) {
                let mut o = Output::new("OnTrigger", n, inp);
                o.param = par.to_string();
                list.push(o);
            }
        }
    }
    let branch = vec![Output::new("OnTrue", show, "Trigger"), Output::new("OnFalse", hide, "Trigger")];
    let start = vec![Output::new("OnMapSpawn", base_state, "Test")];
    (sr, hr, branch, start)
}

/// Makes a set (`base` None) or adds to one, of the selected things and blocks (or the given ones): the set
/// itself (side 1) or what is shown instead of it (side 0). One undo step.
pub fn make(world: &mut World, base: Option<String>, plain: Option<String>, side: u8, shown: Option<bool>, ents: Option<Vec<u64>>, brushes: Option<Vec<u64>>) -> ActionResult {
    let ents: Vec<u64> = ents.unwrap_or_else(|| world.resource::<crate::editor::Selection>().ids.iter().copied().collect());
    let brushes: Vec<u64> = brushes.unwrap_or_else(|| world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default());
    if ents.is_empty() && brushes.is_empty() {
        return Err("Сначала выберите блоки, модели, свет или огонь".into());
    }
    let mut ents = ents;
    ents.sort_unstable();
    let mut brushes = brushes;
    brushes.sort_unstable();
    let existing = base.as_ref().map(|b| b.to_ascii_lowercase());
    let (set, mut names, nl, sep) = {
        let ed = world.resource::<Editor>();
        let all = sets_of(&ed.doc);
        let set = match &existing {
            Some(b) => Some(all.get(b).cloned().ok_or_else(|| format!("нет сменяемого «{b}»"))?),
            None => None,
        };
        for id in &ents {
            let h = ed.doc.head(*id).ok_or(format!("нет вещи {id}"))?;
            if Group::of(h.class()).is_none() || h.class().eq_ignore_ascii_case("func_brush") {
                return Err(format!("«{}» не может быть частью сменяемого: только блоки, модели, свет, огонь и звук", mech::word_of(&h)));
            }
            if let Some(s) = set_of(&h) {
                if existing.as_deref() != Some(s.as_str()) || h.get(PART_KEY).is_some() {
                    return Err(format!("«{}» уже в сменяемом «{}»", mech::word_of(&h), all.get(&s).map_or(s.clone(), |x| x.plain.clone())));
                }
            }
        }
        for b in &brushes {
            brush_free(&ed.doc, *b)?;
        }
        (set, Names::of(&ed.doc), ed.doc.line_break(), ed.doc.output_sep())
    };
    let shown = shown.or(set.as_ref().map(|s| s.shown)).unwrap_or(false);
    let (base, plain) = match &set {
        Some(s) => (s.base.clone(), s.plain.clone()),
        None => {
            let plain = plain.filter(|p| !p.trim().is_empty()).map(|p| p.trim().to_string()).unwrap_or_else(|| names.next_plain("Сменяемое"));
            (names.unique(&mech::translit(&plain)), plain)
        }
    };
    // names of the groups: those of the set as it is, new ones for kinds it did not have
    let mut group_names: HashMap<(u8, Group), String> = HashMap::new();
    if let Some(s) = &set {
        for p in &s.pieces {
            if !p.3.is_empty() {
                group_names.entry((p.2, p.1)).or_insert_with(|| p.3.clone());
            }
        }
    }
    let mut name_for = |names: &mut Names, side: u8, g: Group| -> String {
        group_names.entry((side, g)).or_insert_with(|| names.unique(&format!("{base}_{}{}", if side == 0 { "alt_" } else { "" }, g.suffix()))).clone()
    };
    let on = (side == 1) == shown;
    let c = center(world, &ents, &brushes);
    let mut point_changes: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut piece_names: Vec<(u8, Group, String)> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for id in &ents {
            let mut h = ed.doc.head(*id).unwrap();
            let g = Group::of(h.class()).unwrap();
            let n = name_for(&mut names, side, g);
            h.set("targetname", n.clone());
            h.set(SET_KEY, base.clone());
            h.set(SIDE_KEY, side.to_string());
            g.start(&mut h, on);
            let mut e = ed.doc.get(*id).cloned().ok_or("нет вещи")?;
            e.kv = h.kv;
            e.set_conn(&h.conn);
            point_changes.push((*id, Some(e)));
        }
    }
    // the blocks join the set's func_brush of that side, or a new one
    let mut solids: Vec<crate::brushes::SolidChange> = Vec::new();
    let mut moved = Vec::new();
    if !brushes.is_empty() {
        let n = name_for(&mut names, side, Group::Blocks);
        let target = set.as_ref().and_then(|s| s.pieces.iter().find(|p| p.1 == Group::Blocks && p.2 == side).map(|p| p.0));
        let mut ed = world.resource_mut::<Editor>();
        let owner = match target {
            Some(fid) => SolidOwner::Entity(fid),
            None => {
                let mut h = Head { kv: vec![("classname".into(), "func_brush".into())], conn: String::new() };
                h.set("targetname", n.clone());
                // 2: the player's E does nothing to it
                h.set("spawnflags", "2");
                h.set("rendermode", "0");
                h.set("vrad_brush_cast_shadows", "0");
                h.set(SET_KEY, base.clone());
                h.set(SIDE_KEY, side.to_string());
                Group::Blocks.start(&mut h, on);
                SolidOwner::New { id: ed.doc.alloc_id(), kv: h.kv, conn: String::new() }
            }
        };
        for id in &brushes {
            let (Some(text), Some(old)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
            if old.entity().is_some() && old.entity() == owner.entity() {
                continue;
            }
            let nid = ed.doc.alloc_id();
            let text = crate::reshape::with_new_ids(&text, nid, || ed.doc.alloc_id());
            solids.push((*id, None, old));
            solids.push((nid, Some(text), owner.clone()));
            moved.push(nid);
        }
    }
    // every name of both sides, the new ones with them
    let mut all: Vec<(u8, Group, String)> = set.as_ref().map(|s| s.pieces.iter().map(|p| (p.2, p.1, p.3.clone())).collect()).unwrap_or_default();
    for ((s, g), n) in &group_names {
        piece_names.push((*s, *g, n.clone()));
    }
    all.extend(piece_names);
    let mut seen = HashSet::new();
    all.retain(|x| !x.2.is_empty() && seen.insert(x.2.to_ascii_lowercase()));
    all.sort();
    let controls = controls(world, set.as_ref(), &base, &plain, shown, &all, c, &mut names, nl, sep)?;
    point_changes.extend(controls);
    let label = if set.is_some() { "Сменяемое: добавить" } else { "Сменяемое" };
    if solids.is_empty() {
        crate::editor::apply_mixed(world, label, point_changes, Vec::new())?;
    } else {
        // the blocks first: a hand edit lets parts of «Строить» go as plain blocks; then the rest joins its step
        let (ids, _) = crate::brushes::apply_hand_edit(world, label, solids, &moved)?;
        moved = ids;
        crate::editor::apply_mixed(world, label, point_changes, Vec::new())?;
        merge_last_two(world);
        crate::brushes::select(world, moved.clone(), false, None, None);
    }
    let s = sets_of(&world.resource::<Editor>().doc).get(&base.to_ascii_lowercase()).cloned().unwrap_or_default();
    Ok(set_json(&s))
}

/// The control entities of a set, made or rewritten for these names: (id, its new state).
#[allow(clippy::too_many_arguments)]
fn controls(world: &mut World, set: Option<&Set>, base: &str, plain: &str, shown: bool, all: &[(u8, Group, String)], c: [f64; 3], names: &mut Names, nl: &str, sep: char) -> Result<Vec<(u64, Option<Ent>)>, String> {
    let name_of = |id: Option<u64>, ed: &Editor| id.and_then(|i| ed.doc.head(i)).and_then(|h| h.get("targetname").map(str::to_string));
    let (state_n, show_n, hide_n) = {
        let ed = world.resource::<Editor>();
        (
            name_of(set.and_then(|s| s.state), ed).unwrap_or_else(|| names.unique(&format!("{base}_state"))),
            name_of(set.and_then(|s| s.show), ed).unwrap_or_else(|| names.unique(&format!("{base}_show"))),
            name_of(set.and_then(|s| s.hide), ed).unwrap_or_else(|| names.unique(&format!("{base}_hide"))),
        )
    };
    let (sr, hr, br, st) = control_rows(&state_n, &show_n, &hide_n, all);
    let mut out = Vec::new();
    let mut ed = world.resource_mut::<Editor>();
    let specs: [(&str, &str, Option<String>, Vec<Output>, Option<u64>); 4] = [
        ("state", "logic_branch", Some(state_n.clone()), br, set.and_then(|s| s.state)),
        ("show", "logic_relay", Some(show_n.clone()), sr, set.and_then(|s| s.show)),
        ("hide", "logic_relay", Some(hide_n.clone()), hr, set.and_then(|s| s.hide)),
        ("start", "logic_auto", None, st, set.and_then(|s| s.start)),
    ];
    for (part, class, tn, rows, id) in specs {
        let (id, mut e) = match id.and_then(|i| ed.doc.get(i).cloned().map(|e| (i, e))) {
            Some(x) => x,
            None => {
                let id = ed.doc.alloc_id();
                let mut kv: Vec<(String, String)> = vec![("id".into(), id.to_string()), ("classname".into(), class.into())];
                if let Some(t) = &tn {
                    kv.push(("targetname".into(), t.clone()));
                }
                kv.push(("origin".into(), fmt3(c)));
                kv.push((SET_KEY.into(), base.into()));
                kv.push((PART_KEY.into(), part.into()));
                (id, Ent { kv, subs: String::new() })
            }
        };
        match part {
            "state" => {
                e.set("InitialValue", if shown { "1" } else { "0" });
                e.set(NAME_KEY, plain);
            }
            "start" => e.set("spawnflags", "1"),
            _ => {}
        }
        let rows: Vec<Output> = rows.into_iter().map(|o| Output { sep, ..o }).collect();
        let conn = outputs::splice(&e.conn(), &rows, nl, sep);
        e.set_conn(&conn);
        out.push((id, Some(e)));
    }
    Ok(out)
}

/// The last two undo steps are one: a set made of blocks and things is taken back at once.
fn merge_last_two(world: &mut World) {
    let mut h = world.resource_mut::<History>();
    if h.undo.len() < 2 {
        return;
    }
    let g2 = h.undo.pop().unwrap();
    let g1 = h.undo.last_mut().unwrap();
    g1.changes.extend(g2.changes);
    g1.solids.extend(g2.solids);
    g1.heads.extend(g2.heads);
    g1.world.extend(g2.world);
    g1.forget.extend(g2.forget);
}

/// Seen at the start or not: the branch's InitialValue and every piece's start keys.
pub fn set_start(world: &mut World, base: &str, shown: bool) -> ActionResult {
    let s = sets_of(&world.resource::<Editor>().doc).get(&base.to_ascii_lowercase()).cloned().ok_or(format!("нет сменяемого «{base}»"))?;
    let mut heads = Vec::new();
    {
        let ed = world.resource::<Editor>();
        if let Some(id) = s.state {
            let mut h = ed.doc.head(id).ok_or("нет вещи")?;
            h.set("InitialValue", if shown { "1" } else { "0" });
            heads.push((id, h));
        }
        for (id, g, side, _) in &s.pieces {
            let mut h = ed.doc.head(*id).ok_or("нет вещи")?;
            g.start(&mut h, (*side == 1) == shown);
            heads.push((*id, h));
        }
    }
    outputs::apply_heads(world, "Сменяемое: в начале", heads, None)?;
    let s = sets_of(&world.resource::<Editor>().doc).get(&base.to_ascii_lowercase()).cloned().unwrap_or_default();
    Ok(set_json(&s))
}

/// The view shows the set as it is when seen (`side` 1), when hidden (0), or everything (None). Only the
/// view: the map does not change and nothing goes into the undo list.
pub fn set_view(world: &mut World, base: &str, side: Option<u8>) -> ActionResult {
    let s = sets_of(&world.resource::<Editor>().doc).get(&base.to_ascii_lowercase()).cloned().ok_or(format!("нет сменяемого «{base}»"))?;
    let mut hide_e = Vec::new();
    let mut show_e = Vec::new();
    let mut hide_b = Vec::new();
    let mut show_b = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for (id, _, ps, _) in &s.pieces {
            let seen = side.is_none_or(|v| v == *ps);
            if ed.doc.is_point(*id) {
                if seen { show_e.push(*id) } else { hide_e.push(*id) }
            } else {
                let b: Vec<u64> = ed.doc.solids().filter(|(_, o)| o.entity() == Some(*id)).map(|(b, _)| b).collect();
                if seen { show_b.extend(b) } else { hide_b.extend(b) }
            }
        }
    }
    for (id, hide) in hide_e.iter().map(|i| (*i, true)).chain(show_e.iter().map(|i| (*i, false))) {
        let root = world.resource::<crate::editor::Ents>().roots.get(&id).copied();
        {
            let mut v = world.resource_mut::<crate::editor::ViewState>();
            if hide { v.hidden.insert(id) } else { v.hidden.remove(&id) };
        }
        if let Some(r) = root {
            world.entity_mut(r).insert(if hide { Visibility::Hidden } else { Visibility::Inherited });
        }
    }
    if !show_b.is_empty() {
        crate::brushes::op(world, crate::brushes::BrushReq { op: "show".into(), ids: Some(show_b), ..Default::default() })?;
    }
    if !hide_b.is_empty() {
        crate::brushes::op(world, crate::brushes::BrushReq { op: "hide".into(), ids: Some(hide_b.clone()), ..Default::default() })?;
    }
    // the card stays on the set: on a piece still seen, else on its state, a point never hidden
    let seen_block = s.pieces.iter().find(|p| side.is_none_or(|v| v == p.2) && p.1 == Group::Blocks).map(|p| p.0);
    let seen_point = s.pieces.iter().find(|p| side.is_none_or(|v| v == p.2) && p.1 != Group::Blocks).map(|p| p.0);
    let blocks: Vec<u64> = seen_block
        .map(|e| world.resource::<Editor>().doc.solids().filter(|(_, o)| o.entity() == Some(e)).map(|(b, _)| b).collect())
        .unwrap_or_default();
    if !blocks.is_empty() {
        crate::brushes::select(world, blocks, false, None, None);
    } else if let Some(p) = seen_point.or(s.state) {
        mech::select_entity(world, p);
    }
    Ok(json!({"set": s.base, "side": side, "hidden_things": hide_e.len(), "hidden_blocks": hide_b.len()}))
}

pub fn set_json(s: &Set) -> Value {
    json!({
        "set": s.base,
        "name": s.plain,
        "shown": s.shown,
        "state": s.state,
        "show": s.show,
        "hide": s.hide,
        "start": s.start,
        "pieces": s.pieces.iter().map(|p| json!({"id": p.0, "kind": format!("{:?}", p.1), "side": p.2, "name": p.3})).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_show_one_side_and_hide_the_other() {
        let names = vec![(1, Group::Blocks, "k_blocks".to_string()), (1, Group::Light, "k_light".to_string()), (0, Group::Models, "k_alt_models".to_string())];
        let (sr, hr, br, st) = control_rows("k_state", "k_show", "k_hide", &names);
        let rows = |v: &[Output]| v.iter().map(|o| format!("{} {} {}", o.target, o.input, o.param).trim().to_string()).collect::<Vec<_>>();
        assert_eq!(rows(&sr), ["k_blocks Enable", "k_light TurnOn", "k_alt_models Disable", "k_alt_models DisableCollision"]);
        assert_eq!(rows(&hr), ["k_blocks Disable", "k_light TurnOff", "k_alt_models Enable", "k_alt_models EnableCollision"]);
        assert_eq!(rows(&br), ["k_show Trigger", "k_hide Trigger"]);
        assert_eq!((st[0].event.as_str(), st[0].input.as_str()), ("OnMapSpawn", "Test"));
    }

    #[test]
    fn start_keys() {
        let mut fire = Head { kv: vec![("classname".into(), "env_fire".into()), ("spawnflags".into(), "21".into())], conn: String::new() };
        Group::Fire.start(&mut fire, false);
        assert_eq!(fire.get("spawnflags"), Some("17"));
        let mut prop = Head { kv: vec![("classname".into(), "prop_static".into())], conn: String::new() };
        Group::Models.start(&mut prop, false);
        assert_eq!((prop.class(), prop.get("StartDisabled"), prop.get("solid")), ("prop_dynamic", Some("1"), Some("6")));
        let mut lamp = Head { kv: vec![("classname".into(), "light".into())], conn: String::new() };
        Group::Light.start(&mut lamp, false);
        assert_eq!(lamp.get("spawnflags"), Some("1"));
    }
}
