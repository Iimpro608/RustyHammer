//! «Механизмы»: doors that open in the game, buttons, moving parts and zones, and the links between things
//! in plain words («Когда нажали → Дверь у входа → Открыть»).
//!
//! Keys, flags, inputs and outputs are those of Garry's Mod's own bin/base.fgd: prop_door_rotating; the Door
//! base with func_door and func_door_rotating; the Button base with func_button; func_movelinear; the Trigger
//! and TriggerOnce bases with trigger_multiple and trigger_once; LightInputs (light, light_spot);
//! ambient_generic; Targetname (Kill).

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Doc, Head, SolidOwner, fmt_num};
use crate::editor::Editor;
use crate::outputs::{self, Output};

/// The plain name a person gave a thing («Дверь у входа»); `targetname` is made from it in Latin letters.
pub const NAME_KEY: &str = "rh_name";

pub const TRIGGER_MATERIAL: &str = "tools/toolstrigger";
/// The true hinge axis of a hinged door turned between the grid's axes.
pub const TILT_KEY: &str = "rh_hinge_axis";

/// What a thing is to a beginner.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Door,
    Button,
    Mover,
    Zone,
    Light,
    Sound,
    Ladder,
    Breakable,
    /// A model that can be shown and hidden (prop_dynamic).
    Model,
    /// Blocks that can be shown and hidden (func_brush, func_wall_toggle).
    Blocks,
    Fire,
    /// A spinning part (func_rotating).
    Spin,
    /// Smoke, steam, sparks, a glow.
    Effect,
    /// Counts presses for «По счёту» (math_counter).
    Counter,
    Other,
}

pub fn kind_of(class: &str) -> Kind {
    match class.to_ascii_lowercase().as_str() {
        "func_door" | "func_door_rotating" | "prop_door_rotating" => Kind::Door,
        "func_button" | "func_rot_button" => Kind::Button,
        "func_movelinear" => Kind::Mover,
        "trigger_multiple" | "trigger_once" | "trigger_hurt" | "trigger_push" | "trigger_teleport" => Kind::Zone,
        "light" | "light_spot" => Kind::Light,
        "ambient_generic" => Kind::Sound,
        "func_useableladder" => Kind::Ladder,
        "func_breakable" => Kind::Breakable,
        "prop_dynamic" | "prop_dynamic_override" | "prop_dynamic_ornament" => Kind::Model,
        "func_brush" | "func_wall_toggle" => Kind::Blocks,
        "env_fire" => Kind::Fire,
        "func_rotating" => Kind::Spin,
        "env_smokestack" | "env_steam" | "env_spark" | "env_sprite" => Kind::Effect,
        "math_counter" => Kind::Counter,
        _ => Kind::Other,
    }
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Door => "Дверь",
            Kind::Button => "Кнопка",
            Kind::Mover => "Подвижная часть",
            Kind::Zone => "Зона",
            Kind::Light => "Свет",
            Kind::Sound => "Звук",
            Kind::Ladder => "Лестница",
            Kind::Breakable => "Разбиваемый блок",
            Kind::Model => "Модель",
            Kind::Blocks => "Блоки",
            Kind::Fire => "Огонь",
            Kind::Spin => "Крутящаяся часть",
            Kind::Effect => "Эффект",
            Kind::Counter => "Счёт",
            Kind::Other => "Вещь",
        }
    }
}

/// A moment of the source: label and output.
pub type Moment = (&'static str, &'static str);
/// An action on the target: label and what it sends, one row per part: «Enable+EnableCollision» is two rows,
/// «Extinguish:1» an input with its parameter. See [`act_rows`].
pub type Act = (&'static str, &'static str);

pub fn moments(class: &str) -> &'static [Moment] {
    match class.to_ascii_lowercase().as_str() {
        // a switch reports where it went: OnIn when it reached «on», OnOut when it came back (Button base)
        "func_button" | "func_rot_button" => &[("Когда нажали", "OnPressed"), ("Когда включили", "OnIn"), ("Когда выключили", "OnOut")],
        "trigger_multiple" | "trigger_hurt" | "trigger_push" | "trigger_teleport" => &[("Когда вошли", "OnStartTouch"), ("Когда вышли", "OnEndTouch")],
        // TriggerOnce has no OnEndTouch: the zone is gone after the first touch
        "trigger_once" => &[("Когда вошли", "OnStartTouch")],
        "func_door" | "func_door_rotating" | "prop_door_rotating" => &[("Когда открылась", "OnFullyOpen"), ("Когда закрылась", "OnFullyClosed")],
        "func_movelinear" => &[("Когда доехала", "OnFullyOpen"), ("Когда вернулась", "OnFullyClosed")],
        "func_useableladder" => &[("Когда залезли", "OnPlayerGotOnLadder"), ("Когда слезли", "OnPlayerGotOffLadder")],
        "func_breakable" => &[("Когда разбили", "OnBreak"), ("Когда ударили", "OnTakeDamage")],
        _ => &[],
    }
}

/// The moments offered for a new action of this thing: a switch has «включили / выключили», a plain button
/// «нажали»; rows already written are read with [`moments`].
pub fn moments_of(h: &Head) -> Vec<Moment> {
    if mech_kind(h) == "turn" {
        return TURN_MOMENTS.to_vec();
    }
    let all = moments(h.class());
    if kind_of(h.class()) == Kind::Button {
        let switch = flags(h) & SF_BUTTON_TOGGLE != 0;
        return all.iter().copied().filter(|m| (m.1 == "OnPressed") != switch).collect();
    }
    all.to_vec()
}

const TURN_MOMENTS: [Moment; 2] = [("Когда повернулась", "OnFullyOpen"), ("Когда вернулась", "OnFullyClosed")];
const TURN_ACTS: [Act; 5] = [("Повернуть", "Open"), ("Вернуть", "Close"), ("Переключить", "Toggle"), ("Запереть", "Lock"), ("Отпереть", "Unlock")];

/// A moment of a row in words, as this thing calls it.
pub fn moment_label_of(h: &Head, output: &str) -> String {
    moments_of(h).iter().find(|m| m.1.eq_ignore_ascii_case(output)).map(|m| m.0.to_string()).unwrap_or_else(|| moment_label(h.class(), output))
}

/// A model is shown and hidden with its collision: Disable alone leaves an invisible wall (CDynamicProp only
/// draws or stops drawing). A static model gets these too and becomes a prop_dynamic when a link takes it.
const MODEL_ACTS: [Act; 2] = [("Показать", "Enable+EnableCollision"), ("Спрятать", "Disable+DisableCollision")];

pub fn acts(class: &str) -> Vec<Act> {
    let c = class.to_ascii_lowercase();
    let mut v: Vec<Act> = match kind_of(class) {
        Kind::Door => vec![("Открыть", "Open"), ("Закрыть", "Close"), ("Переключить", "Toggle"), ("Запереть", "Lock"), ("Отпереть", "Unlock")],
        Kind::Light => vec![("Зажечь", "TurnOn"), ("Потушить", "TurnOff"), ("Переключить", "Toggle")],
        Kind::Sound => vec![("Играть", "PlaySound"), ("Остановить", "StopSound")],
        Kind::Mover => vec![("Поехать", "Open"), ("Вернуться", "Close")],
        Kind::Button => vec![("Нажать", "Press"), ("Запереть", "Lock"), ("Отпереть", "Unlock")],
        Kind::Zone | Kind::Ladder => vec![("Включить", "Enable"), ("Выключить", "Disable")],
        Kind::Breakable => vec![("Разбить", "Break")],
        Kind::Model => MODEL_ACTS.to_vec(),
        // func_wall_toggle has only Toggle
        Kind::Blocks if c == "func_wall_toggle" => vec![("Переключить", "Toggle")],
        Kind::Blocks => vec![("Показать", "Enable"), ("Спрятать", "Disable"), ("Переключить", "Toggle")],
        // the parameter is how many seconds the flames take to die down
        Kind::Fire => vec![("Зажечь", "StartFire"), ("Потушить", "Extinguish:1")],
        Kind::Spin => vec![("Запустить", "Start"), ("Остановить", "Stop"), ("Переключить", "Toggle")],
        // the parameter is how much: one press
        Kind::Counter => vec![("Засчитать", "Add:1"), ("Отнять", "Subtract:1"), ("Начать заново", "SetValue:0")],
        Kind::Effect => match c.as_str() {
            "env_spark" => vec![("Запустить", "StartSpark"), ("Остановить", "StopSpark")],
            "env_sprite" => vec![("Показать", "ShowSprite"), ("Спрятать", "HideSprite")],
            _ => vec![("Запустить", "TurnOn"), ("Остановить", "TurnOff")],
        },
        Kind::Other if c == "prop_static" => MODEL_ACTS.to_vec(),
        Kind::Other => vec![],
    };
    v.push(("Убрать", "Kill"));
    v
}

/// What can be done to this thing: a piece of «Сменяемое» answers for its whole set.
pub fn acts_of(h: &Head) -> Vec<Act> {
    if h.get(crate::mechset::SET_KEY).is_some_and(|s| !s.is_empty()) {
        return crate::mechset::SET_ACTS.to_vec();
    }
    if h.get(crate::mechfix::PART_KEY) == Some("fix") {
        return vec![crate::mechfix::FIX_ACT];
    }
    if mech_kind(h) == "turn" {
        let mut v = TURN_ACTS.to_vec();
        v.push(("Убрать", "Kill"));
        return v;
    }
    let mut v = acts(h.class());
    if crate::mechfix::Restore::of(h) != crate::mechfix::Restore::Never && h.class().eq_ignore_ascii_case("func_breakable") {
        v.insert(0, crate::mechfix::FIX_ACT);
    }
    v
}

pub fn moment_label(class: &str, output: &str) -> String {
    moments(class).iter().find(|m| m.1.eq_ignore_ascii_case(output)).map(|m| m.0.to_string()).unwrap_or_else(|| output.to_string())
}

/// The rows an action writes: (input, parameter) for each part of its id.
pub fn act_rows(id: &str) -> Vec<(&str, &str)> {
    id.split('+').map(|p| p.split_once(':').unwrap_or((p, ""))).collect()
}

/// Inputs read in a row that no action offers on its own.
const READ_ONLY: [(&str, &str); 2] = [("EnableCollision", "Сделать твёрдой"), ("DisableCollision", "Сделать проходимой")];

/// A row's action in words: an action of one row with the same input and parameter, then with the input
/// alone, then the words for parts of actions.
pub fn act_label_row(class: &str, input: &str, param: &str) -> String {
    let a = acts(class);
    let one = |exact: bool| {
        a.iter().find(|a| {
            let r = act_rows(a.1);
            r.len() == 1 && r[0].0.eq_ignore_ascii_case(input) && (!exact || r[0].1 == param)
        })
    };
    if let Some(x) = one(true).or_else(|| one(false)) {
        return x.0.to_string();
    }
    if let Some(x) = READ_ONLY.iter().find(|x| x.0.eq_ignore_ascii_case(input)) {
        return x.1.to_string();
    }
    a.iter().find(|a| act_rows(a.1)[0].0.eq_ignore_ascii_case(input)).map(|a| a.0.to_string()).unwrap_or_else(|| input.to_string())
}

#[cfg(test)]
pub fn act_label(class: &str, input: &str) -> String {
    act_label_row(class, input, "")
}

/// The name shown for a thing: the person's own, else its name in the map.
pub fn shown_name(h: &Head) -> String {
    h.get(NAME_KEY).filter(|s| !s.is_empty()).or_else(|| h.get("targetname").filter(|s| !s.is_empty())).unwrap_or("").to_string()
}

/// Latin letters for a map name: the engine and the console read these safely.
pub fn translit(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let t = match c {
            'а' => "a", 'б' => "b", 'в' => "v", 'г' => "g", 'д' => "d", 'е' | 'ё' | 'э' => "e", 'ж' => "zh", 'з' => "z", 'и' | 'й' => "i",
            'к' => "k", 'л' => "l", 'м' => "m", 'н' => "n", 'о' => "o", 'п' => "p", 'р' => "r", 'с' => "s", 'т' => "t", 'у' => "u",
            'ф' => "f", 'х' => "h", 'ц' => "c", 'ч' => "ch", 'ш' => "sh", 'щ' => "sch", 'ъ' | 'ь' => "", 'ы' => "y", 'ю' => "yu", 'я' => "ya",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "_",
        };
        out.push_str(t);
    }
    let mut s = String::new();
    for c in out.chars() {
        if c == '_' && (s.is_empty() || s.ends_with('_')) {
            continue;
        }
        s.push(c);
    }
    let s = s.trim_end_matches('_').to_string();
    if s.is_empty() { "thing".into() } else { s }
}

/// Names in use in a map: targetnames, the plain names shown, and the wildcard targets («dver*») a new name
/// must stay out of: a row aimed at `dver*` would reach any door named so later.
pub struct Names {
    taken: HashSet<String>,
    shown: HashSet<String>,
    wild: Vec<String>,
}

impl Names {
    pub fn of(doc: &Doc) -> Names {
        Names::except(doc, None)
    }

    fn except(doc: &Doc, except: Option<u64>) -> Names {
        let heads = doc.heads();
        let taken = heads.iter().filter(|(id, _)| Some(*id) != except).filter_map(|(_, h)| h.get("targetname").map(|n| n.to_ascii_lowercase())).filter(|n| !n.is_empty()).collect();
        let shown = heads.iter().filter(|(id, _)| Some(*id) != except).map(|(_, h)| shown_name(h)).collect();
        let mut wild: Vec<String> = Vec::new();
        for (_, h) in &heads {
            for r in outputs::rows(&h.conn) {
                if let Some(w) = r.target.strip_suffix('*') {
                    wild.push(w.to_ascii_lowercase());
                }
            }
            for k in NAME_REFS.iter().copied() {
                if let Some(w) = h.get(k).and_then(|v| v.strip_suffix('*')) {
                    wild.push(w.to_ascii_lowercase());
                }
            }
        }
        Names { taken, shown, wild }
    }

    fn wild(&self, n: &str) -> bool {
        let n = n.to_ascii_lowercase();
        self.wild.iter().any(|w| n.starts_with(w.as_str()))
    }

    /// `base`, or `base_2`, `base_3`… — the first one neither taken nor under a wildcard; taken from then on.
    /// Under a wildcard a prefix is tried too (`rh_dver`). A bare `*` covers every name: then a name nobody
    /// else has is the best there is.
    pub fn unique(&mut self, base: &str) -> String {
        let numbered = |b: &str, n: usize| if n < 2 { b.to_string() } else { format!("{b}_{n}") };
        let mut found = None;
        'search: for k in 0..4 {
            let b = match k {
                0 => base.to_string(),
                1 => format!("rh_{base}"),
                k => format!("rh{k}_{base}"),
            };
            for n in 1..500 {
                let c = numbered(&b, n);
                if !self.taken.contains(&c.to_ascii_lowercase()) && !self.wild(&c) {
                    found = Some(c);
                    break 'search;
                }
            }
        }
        let n = found.unwrap_or_else(|| (1..).map(|n| numbered(base, n)).find(|c| !self.taken.contains(&c.to_ascii_lowercase())).unwrap());
        self.taken.insert(n.to_ascii_lowercase());
        n
    }

    /// «Дверь 3»: the next free plain name of a kind.
    pub fn next_plain(&self, word: &str) -> String {
        (1..).map(|n| format!("{word} {n}")).find(|c| !self.shown.contains(c)).unwrap()
    }

    /// Names for a thing that has none: «Дверь 3» and its map name, both taken from then on.
    pub fn fresh(&mut self, word: &str) -> (String, String) {
        let plain = self.next_plain(word);
        self.shown.insert(plain.clone());
        let t = self.unique(&translit(&plain));
        (plain, t)
    }

    /// A thing brought from another map keeps its names when this map has neither of them and no wire
    /// whose star would reach it; they are taken from then on. False: it needs names of its own.
    pub fn keep(&mut self, h: &Head) -> bool {
        let Some(t) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { return true };
        let plain = shown_name(h);
        if self.taken.contains(&t) || self.shown.contains(&plain) || self.wild(&t) {
            return false;
        }
        self.taken.insert(t);
        self.shown.insert(plain);
        true
    }

    /// A copy of a named thing gets names of its own: «Кнопка у входа 2» and its map name.
    pub fn fresh_copy(&mut self, h: &mut Head) {
        if h.get("targetname").is_none_or(|n| n.is_empty()) {
            return;
        }
        let base = shown_name(h);
        let plain = (2..).map(|n| format!("{base} {n}")).find(|c| !self.shown.contains(c)).unwrap();
        self.shown.insert(plain.clone());
        let t = self.unique(&translit(&plain));
        h.set(NAME_KEY, plain);
        h.set("targetname", t);
    }
}

/// A new thing's plain name («Лестница 2») and its map name.
pub fn fresh_name(doc: &Doc, word: &str) -> (String, String) {
    let mut names = Names::of(doc);
    let plain = names.next_plain(word);
    let t = names.unique(&translit(&plain));
    (plain, t)
}

/// Gives a thing a name when it has none; returns its targetname.
pub(crate) fn ensure_name(doc: &Doc, id: u64, h: &mut Head) -> String {
    if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    let mut names = Names::except(doc, Some(id));
    let plain = h.get(NAME_KEY).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| names.next_plain(word_of(h)));
    let t = names.unique(&translit(&plain));
    h.set(NAME_KEY, plain);
    h.set("targetname", t.clone());
    t
}

/// [`ensure_name`] with names already handed out in the same edit, so two things named at once differ.
pub(crate) fn ensure_name_among(names: &mut Names, h: &mut Head) -> String {
    if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
        return n.to_string();
    }
    let plain = h.get(NAME_KEY).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| names.next_plain(word_of(h)));
    names.shown.insert(plain.clone());
    let t = names.unique(&translit(&plain));
    h.set(NAME_KEY, plain);
    h.set("targetname", t.clone());
    t
}

/// The names rows to `ids` aim at, giving names where needed: a thing with a name keeps it, the unnamed ones
/// share one new name so that one row reaches them all. `heads` holds the things' heads and gets the names.
fn shared_names(doc: &Doc, ids: &[u64], heads: &mut [(u64, Head)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let unnamed: Vec<u64> = ids.iter().copied().filter(|id| heads.iter().find(|h| h.0 == *id).is_some_and(|h| h.1.get("targetname").is_none_or(|n| n.is_empty()))).collect();
    if unnamed.len() == 1 {
        let id = unnamed[0];
        let h = &mut heads.iter_mut().find(|h| h.0 == id).unwrap().1;
        ensure_name(doc, id, h);
    } else if unnamed.len() > 1 {
        let mut names = Names::of(doc);
        let first = &heads.iter().find(|h| h.0 == unnamed[0]).unwrap().1;
        let plain = names.next_plain(word_of(first));
        let t = names.unique(&translit(&plain));
        for (id, h) in heads.iter_mut() {
            if unnamed.contains(id) {
                h.set(NAME_KEY, plain.clone());
                h.set("targetname", t.clone());
            }
        }
    }
    for id in ids {
        let n = heads.iter().find(|h| h.0 == *id).and_then(|h| h.1.get("targetname")).unwrap_or("").to_string();
        if !n.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            out.push(n);
        }
    }
    out
}

/// light: 1 Initially dark. env_fire: 4 Start On. ambient_generic: 16 Start Silent.
pub const SF_LIGHT_DARK: u32 = 1;
pub const SF_FIRE_ON: u32 = 4;
pub const SF_SOUND_SILENT: u32 = 16;

/// Whether a lamp, a fire or a sound is off when the game starts; None for other things.
pub fn starts_off(h: &Head) -> Option<bool> {
    let f = flags(h);
    match kind_of(h.class()) {
        Kind::Light => Some(f & SF_LIGHT_DARK != 0),
        Kind::Fire => Some(f & SF_FIRE_ON == 0),
        Kind::Sound => Some(f & SF_SOUND_SILENT != 0),
        _ => None,
    }
}

/// VRAD gives each name carried by lamps a light style of its own, and there are 32 of them.
pub const LIGHT_STYLES: usize = 32;


/// Targets the engine resolves by itself, not by a name in the map.
fn special_target(t: &str) -> bool {
    t.starts_with('!') || t.is_empty()
}

// ------------------------------------------------------------------------------------------ brush mechanisms

pub struct Mech {
    pub key: &'static str,
    pub class: &'static str,
    pub label: &'static str,
    pub what: &'static str,
}

pub static MECHS: &[Mech] = &[
    Mech { key: "slide", class: "func_door", label: "Дверь, которая едет", what: "Отъезжает в сторону, вверх или вниз, когда игрок нажмёт E или по сигналу." },
    Mech { key: "swing", class: "func_door_rotating", label: "Дверь на петлях", what: "Поворачивается на петлях: дверь, ворота, люк." },
    Mech { key: "button", class: "func_button", label: "Кнопка", what: "Игрок нажимает E, глядя на неё; в «Что происходит» — что она делает." },
    Mech { key: "lever", class: "func_rot_button", label: "Рычаг", what: "Игрок нажимает E — рычаг поворачивается: «включили»; ещё раз — назад: «выключили»." },
    Mech { key: "mover", class: "func_movelinear", label: "Подвижная часть", what: "Едет из одного места в другое по сигналу: платформа, ворота." },
    Mech { key: "lift", class: "func_door", label: "Лифт", what: "Площадка ездит вверх и вниз; у каждой остановки кнопка: нажал — лифт едет к другой остановке." },
    Mech { key: "bridge", class: "func_door_rotating", label: "Подъёмный мост", what: "Поднимается на петлях у одного края и опускается обратно, когда игрок нажмёт E или по сигналу." },
    Mech { key: "break", class: "func_breakable", label: "Ломается", what: "Разлетается на куски от ударов, выстрелов и взрывов: окно, доски, ящик, стена." },
    Mech { key: "double", class: "func_door_rotating", label: "Двустворчатая дверь", what: "Две створки в одном проёме открываются вместе: от E по любой из них, от кнопки или зоны." },
    Mech { key: "spin", class: "func_rotating", label: "Крутится", what: "Крутится всё время или по сигналу: вентилятор, колесо, мельница." },
    Mech { key: "turn", class: "func_door_rotating", label: "Поворачивается", what: "Поворачивается на угол и останавливается, потом обратно: вентиль, поворотный круг, разводной мост." },
];

pub fn mech(key: &str) -> Option<&'static Mech> {
    MECHS.iter().find(|m| m.key == key)
}

/// What a door-class mechanism is to a beginner when it is not a door: `lift` or `bridge`. Not in the FGD; the
/// engine ignores it.
pub const MECH_KEY: &str = "rh_mech";

pub fn mech_kind(h: &Head) -> &str {
    h.get(MECH_KEY).unwrap_or("")
}

/// What a thing is in a word: a lift or a bridge by its kind, the rest by its class.
pub fn word_of(h: &Head) -> &'static str {
    match mech_kind(h) {
        "lift" => "Лифт",
        "bridge" => "Мост",
        "turn" => "Поворотная часть",
        "model_door" => "Дверь из модели",
        _ if h.class().eq_ignore_ascii_case("func_rot_button") => "Рычаг",
        _ if h.class().eq_ignore_ascii_case("prop_static") => "Модель",
        _ => kind_of(h.class()).word(),
    }
}

/// How far a new lift goes up when there is no floor beside it to go to.
pub const LIFT_TRAVEL: f64 = 128.0;

/// A number key of a point entity, 0 when missing.
pub fn num3_or(e: &crate::doc::Ent, k: &str) -> f64 {
    e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(0.0)
}

/// A drawbridge's hinge across its `end` (0 the low end, 1 the high end of its long side), on its top edge so
/// that, raised, it stands on its own footprint; and the flags that turn it about that edge with the free end
/// going up.
pub fn bridge_hinge(lo: [f64; 3], hi: [f64; 3], end: usize) -> ([f64; 3], u32) {
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let long_x = hi[0] - lo[0] >= hi[1] - lo[1];
    let (o, far, axis, flag) = if long_x {
        let x = if end == 0 { lo[0] } else { hi[0] };
        ([x, c[1], hi[2]], [lo[0] + hi[0] - x, c[1], hi[2]], 2, SF_ROT_Y)
    } else {
        let y = if end == 0 { lo[1] } else { hi[1] };
        ([c[0], y, hi[2]], [c[0], lo[1] + hi[1] - y, hi[2]], 1, SF_ROT_X)
    };
    let up = turn(far, o, axis, 90.0)[2] > far[2];
    (o, flag | if up { 0 } else { SF_ROT_REVERSE })
}

/// Which end of its long side a drawbridge is hinged at, by its origin.
pub fn bridge_end(h: &Head, lo: [f64; 3], hi: [f64; 3]) -> usize {
    let o = num3(h, "origin");
    let k = if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 };
    usize::from((o[k] - hi[k]).abs() < (o[k] - lo[k]).abs())
}

/// The way a lift goes up, in units, from its lip.
pub fn lift_travel(h: &Head, lo: [f64; 3], hi: [f64; 3]) -> f64 {
    slide_span(lo, hi, [0.0, 0.0, 1.0]) - num(h, "lip", 0.0)
}

/// Where a new lift goes and where its buttons stand. The top stop is the nearest floor above beside it, so a
/// platform set next to a ledge goes up to the ledge; the buttons are posts beside the platform at each stop,
/// on a side that has a floor there.
pub struct LiftPlan {
    pub travel: f64,
    pub bottom: ([f64; 3], [f64; 3]),
    pub top: ([f64; 3], [f64; 3]),
}

/// Room a player needs over a lift's top stop.
const HEADROOM: f64 = 72.0;

/// A button post: this wide and this tall.
const POST: f64 = 12.0;
const POST_H: f64 = 48.0;

pub fn lift_plan(b: &crate::brushes::Brushes, lo: [f64; 3], hi: [f64; 3], skip: &HashSet<u64>) -> LiftPlan {
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    // the middle of each side, a post's width out: front (−Y) first, it faces a camera looking along +Y
    let gap = 4.0 + POST / 2.0;
    let sides = [[c[0], lo[1] - gap], [lo[0] - gap, c[1]], [c[0], hi[1] + gap], [hi[0] + gap, c[1]]];
    let mut top: Option<(f64, usize)> = None;
    for (k, p) in sides.iter().enumerate() {
        // the lowest block top above the platform there that is open to the sky, not buried in another block
        let mut tops: Vec<f64> = b
            .info
            .iter()
            .filter(|(id, i)| !skip.contains(id) && !i.geo.disp && !i.geo.trigger && !i.geo.clip && i.geo.lo[0] <= p[0] && p[0] <= i.geo.hi[0] && i.geo.lo[1] <= p[1] && p[1] <= i.geo.hi[1])
            .map(|(_, i)| i.geo.hi[2])
            .filter(|z| *z > hi[2] + 32.0)
            .collect();
        tops.sort_by(f64::total_cmp);
        // a block over the platform below the stop or a head's height above it: a ceiling, not a floor
        let blocked = |z: f64| {
            b.info.iter().any(|(id, i)| {
                !skip.contains(id) && !i.geo.disp && !i.geo.trigger && !i.geo.clip && i.geo.lo[0] < hi[0] - 0.5 && i.geo.hi[0] > lo[0] + 0.5 && i.geo.lo[1] < hi[1] - 0.5 && i.geo.hi[1] > lo[1] + 0.5 && i.geo.hi[2] > hi[2] + 0.5 && i.geo.lo[2] < z + HEADROOM
            })
        };
        let found = tops.into_iter().find(|z| !blocked(*z) && b.ground_z(p[0], p[1], z + 1.0, 0.0, skip).is_some_and(|f| (f - z).abs() < 0.5));
        if let Some(z) = found {
            if top.is_none_or(|t| z < t.0) {
                top = Some((z, k));
            }
        }
    }
    // with no floor to go to, it stops a head's height under whatever is over it
    let ceiling = b
        .info
        .iter()
        .filter(|(id, i)| !skip.contains(id) && !i.geo.disp && !i.geo.trigger && !i.geo.clip && i.geo.lo[2] >= hi[2] - 0.5)
        .filter(|(_, i)| i.geo.lo[0] < hi[0] - 0.5 && i.geo.hi[0] > lo[0] + 0.5 && i.geo.lo[1] < hi[1] - 0.5 && i.geo.hi[1] > lo[1] + 0.5)
        .map(|(_, i)| i.geo.lo[2])
        .fold(f64::MAX, f64::min);
    let travel = top.map_or_else(|| LIFT_TRAVEL.min(ceiling - hi[2] - HEADROOM), |t| t.0 - hi[2]);
    let floor_at = |p: [f64; 2], z: f64| b.ground_z(p[0], p[1], z + 8.0, 0.0, skip).filter(|f| (f - z).abs() <= 24.0);
    let low = (0..4).find(|k| floor_at(sides[*k], lo[2]).is_some() || floor_at(sides[*k], hi[2]).is_some()).unwrap_or(0);
    let low_z = floor_at(sides[low], hi[2]).or_else(|| floor_at(sides[low], lo[2])).unwrap_or(lo[2]);
    let post = |p: [f64; 2], z: f64| ([p[0] - POST / 2.0, p[1] - POST / 2.0, z], [p[0] + POST / 2.0, p[1] + POST / 2.0, z + POST_H]);
    let high = top.map_or(low, |t| t.1);
    LiftPlan { travel, bottom: post(sides[low], low_z), top: post(sides[high], hi[2] + travel) }
}

/// What a breakable block is made of: the `material` choice of func_breakable, its word, what it breaks into.
pub struct BreakMat {
    pub code: i32,
    pub word: &'static str,
    pub pieces: &'static str,
}

pub static BREAK_MATS: &[BreakMat] = &[
    BreakMat { code: 0, word: "стекло", pieces: "осколки стекла" },
    BreakMat { code: 1, word: "дерево", pieces: "щепки и доски" },
    BreakMat { code: 2, word: "металл", pieces: "куски металла" },
    BreakMat { code: 4, word: "бетон", pieces: "куски бетона" },
    BreakMat { code: 8, word: "камень", pieces: "камни" },
    BreakMat { code: 5, word: "плитка потолка", pieces: "куски плитки" },
];

/// Not every choice of the FGD is offered (flesh, a computer, unbreakable glass…): those read as none of these.
pub fn break_mat(code: i32) -> Option<&'static BreakMat> {
    BREAK_MATS.iter().find(|m| m.code == code)
}

/// The material a breakable most likely is, by the textures on its blocks.
pub fn guess_break(textures: &[String]) -> i32 {
    let has = |w: &[&str]| textures.iter().any(|t| w.iter().any(|w| t.contains(w)));
    if has(&["glass", "window"]) {
        0
    } else if has(&["metal", "steel", "iron"]) {
        2
    } else if has(&["wood", "plank", "crate"]) {
        1
    } else if has(&["concrete", "brick", "plaster", "cinder"]) {
        4
    } else if has(&["stone", "rock"]) {
        8
    } else if has(&["ceiling"]) {
        5
    } else {
        1
    }
}

/// How hard a breakable is, in words, and its `health`: the damage it takes before it breaks.
pub static STRENGTHS: &[(&str, &str, f64)] = &[
    ("с одного удара", "Ломается от первого удара или выстрела", 1.0),
    ("от нескольких ударов", "Пара ударов монтировкой или несколько выстрелов", 40.0),
    ("крепкий", "Нужно много выстрелов", 150.0),
    ("очень крепкий", "Проще взорвать", 600.0),
];

/// A first strength for a material: glass gives way at once, stone holds.
pub fn strength_of(code: i32) -> f64 {
    match code {
        0 | 5 => STRENGTHS[0].2,
        1 => STRENGTHS[1].2,
        2 | 4 | 8 => STRENGTHS[2].2,
        _ => STRENGTHS[1].2,
    }
}

/// A glass look offered to a block that breaks as glass.
pub const GLASS_LOOK: &str = "glass/glasswindow007a";

/// Door flags (Door base): 32 Toggle — stays until used again; 256 Use Opens.
pub const SF_DOOR_TOGGLE: u32 = 32;
pub const SF_DOOR_USE: u32 = 256;
/// 2048 Starts locked, the same on prop_door_rotating.
pub const SF_DOOR_LOCKED: u32 = 2048;
/// func_door_rotating: 2 Reverse Dir, 64 X Axis, 128 Y Axis.
pub const SF_ROT_REVERSE: u32 = 2;
pub const SF_ROT_X: u32 = 64;
pub const SF_ROT_Y: u32 = 128;
/// func_button: 1 Don't move, 32 Toggle (stays in until used again), 1024 Use Activates. On func_rot_button
/// 1 is «Not solid» instead, so a lever never carries it.
pub const SF_BUTTON_STILL: u32 = 1;
pub const SF_BUTTON_TOGGLE: u32 = 32;
pub const SF_BUTTON_USE: u32 = 1024;
/// TriggerOnce: 1 Clients, 64 Everything.
pub const SF_TRIGGER_CLIENTS: u32 = 1;
pub const SF_TRIGGER_ALL: u32 = 64;

pub fn flags(h: &Head) -> u32 {
    h.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).max(0) as u32
}

pub fn num(h: &Head, k: &str, d: f64) -> f64 {
    h.get(k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(d)
}

/// Unit vector of a `movedir` (pitch yaw roll, Source).
pub fn dir_of(a: [f64; 3]) -> [f64; 3] {
    let (p, y) = (a[0].to_radians(), a[1].to_radians());
    [p.cos() * y.cos(), p.cos() * y.sin(), -p.sin()]
}

pub fn num3(h: &Head, k: &str) -> [f64; 3] {
    vec_of(h, k).unwrap_or([0.0; 3])
}

fn vec_of(h: &Head, k: &str) -> Option<[f64; 3]> {
    let v: Vec<f64> = h.get(k)?.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt_num(v[0] as f32), fmt_num(v[1] as f32), fmt_num(v[2] as f32))
}

/// How far a func_door travels: its size along the direction less 2 and the lip (CBaseDoor::Spawn).
pub fn slide_span(lo: [f64; 3], hi: [f64; 3], d: [f64; 3]) -> f64 {
    (0..3).map(|k| (d[k] * (hi[k] - lo[k] - 2.0)).abs()).sum()
}

/// A hinge: a point on it and its axis (0 up, 1 along X, 2 along Y).
pub type Hinge = ([f64; 3], usize);

/// Where hinges can go on a block: up its two short ends, and along its bottom and top (a hatch or a bridge).
pub fn hinges(lo: [f64; 3], hi: [f64; 3]) -> Vec<Hinge> {
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let long_x = hi[0] - lo[0] >= hi[1] - lo[1];
    if long_x {
        vec![([lo[0], c[1], c[2]], 0), ([hi[0], c[1], c[2]], 0), ([c[0], c[1], lo[2]], 1), ([c[0], c[1], hi[2]], 1)]
    } else {
        vec![([c[0], lo[1], c[2]], 0), ([c[0], hi[1], c[2]], 0), ([c[0], c[1], lo[2]], 2), ([c[0], c[1], hi[2]], 2)]
    }
}

/// Keys of a new mechanism made of the blocks inside `lo..hi`, set to work at once.
pub fn new_keys(key: &str, lo: [f64; 3], hi: [f64; 3]) -> Vec<(String, String)> {
    let m = mech(key).map(|m| m.class).unwrap_or("func_door");
    let mut kv: Vec<(String, String)> = vec![("classname".into(), m.into())];
    let mut set = |k: &str, v: String| kv.push((k.into(), v));
    match key {
        "slide" => {
            // up by its own height less a hand's width: a gate or a portcullis
            let d = [0.0, 0.0, 1.0];
            let span = slide_span(lo, hi, d);
            set("movedir", "-90 0 0".into());
            set("speed", "100".into());
            set("lip", fmt_num((span - (span - 8.0).max(8.0)) as f32));
            set("wait", "-1".into());
            set("spawnflags", (SF_DOOR_USE | SF_DOOR_TOGGLE).to_string());
            set("forceclosed", "0".into());
        }
        "swing" => {
            let h = hinges(lo, hi)[0];
            set("origin", fmt3(h.0));
            set("distance", "90".into());
            set("speed", "100".into());
            set("wait", "-1".into());
            set("spawnflags", (SF_DOOR_USE | SF_DOOR_TOGGLE).to_string());
            set("solidbsp", "0".into());
        }
        "button" => {
            set("movedir", "0 0 0".into());
            set("speed", "200".into());
            set("lip", "0".into());
            set("wait", "1".into());
            set("sounds", "14".into());
            set("spawnflags", (SF_BUTTON_STILL | SF_BUTTON_USE).to_string());
        }
        "lever" => {
            set_lever(&mut kv, lo, hi, SF_BUTTON_TOGGLE);
        }
        "lift" => {
            // a func_door, not func_movelinear or func_tracktrain: its Toggle input sends it to the other stop,
            // so one button at each stop is enough; neither of the others has an input that does that
            set("movedir", "-90 0 0".into());
            set("speed", "80".into());
            set("lip", fmt_num((slide_span(lo, hi, [0.0, 0.0, 1.0]) - LIFT_TRAVEL) as f32));
            set("wait", "-1".into());
            set("spawnflags", SF_DOOR_TOGGLE.to_string());
            set("forceclosed", "0".into());
            set(MECH_KEY, "lift".into());
        }
        "bridge" => {
            let (o, f) = bridge_hinge(lo, hi, 0);
            set("origin", fmt3(o));
            set("distance", "90".into());
            set("speed", "40".into());
            set("wait", "-1".into());
            set("spawnflags", (SF_DOOR_USE | SF_DOOR_TOGGLE | f).to_string());
            set("solidbsp", "0".into());
            set(MECH_KEY, "bridge".into());
        }
        "spin" => {
            set("origin", fmt3([0, 1, 2].map(|k| ((lo[k] + hi[k]) / 2.0).round())));
            // ten turns a minute: a mill wheel, not a fan
            set("maxspeed", fmt_num((10.0 * crate::mechspin::DEG_PER_RPM) as f32));
            set("fanfriction", "20".into());
            set("volume", "10".into());
            set("spawnflags", crate::mechspin::SF_SPIN_ON.to_string());
            set("solidbsp", "0".into());
            set("dmg", "0".into());
        }
        "turn" => {
            set("origin", fmt3([0, 1, 2].map(|k| ((lo[k] + hi[k]) / 2.0).round())));
            set("distance", "90".into());
            set("speed", fmt_num((10.0 * crate::mechspin::DEG_PER_RPM) as f32));
            set("wait", "-1".into());
            set("spawnflags", (SF_DOOR_USE | SF_DOOR_TOGGLE).to_string());
            set("solidbsp", "0".into());
            set(MECH_KEY, "turn".into());
        }
        "break" => {
            set("material", "1".into());
            set("health", fmt_num(strength_of(1) as f32));
            set("propdata", "0".into());
            set("explosion", "0".into());
            set("PerformanceMode", "0".into());
            set("spawnflags", "0".into());
        }
        _ => {
            set("movedir", "-90 0 0".into());
            set("movedistance", "128".into());
            set("speed", "64".into());
            set("startposition", "0".into());
            set("spawnflags", "0".into());
        }
    }
    kv
}

/// A lever turns about the bottom of its block, along its longer side, 45° by default.
fn set_lever(kv: &mut Vec<(String, String)>, lo: [f64; 3], hi: [f64; 3], keep: u32) {
    let (o, axis) = hinges(lo, hi)[2];
    for (k, v) in [
        ("origin", fmt3(o)),
        ("distance", "45".to_string()),
        ("speed", "90".to_string()),
        ("wait", if keep & SF_BUTTON_TOGGLE != 0 { "-1" } else { "1" }.to_string()),
        ("spawnflags", (keep & (SF_BUTTON_TOGGLE | SF_DOOR_LOCKED) | SF_BUTTON_USE | [0, SF_ROT_X, SF_ROT_Y][axis]).to_string()),
    ] {
        kv.retain(|x| x.0 != k);
        kv.push((k.into(), v));
    }
}

/// Keys that make a button a lever («рычаг») or a lever a button again, its switch and lock kept; None
/// removes the key.
pub fn look_keys(h: &Head, lever: bool, lo: [f64; 3], hi: [f64; 3]) -> Vec<(String, Option<String>)> {
    let keep = flags(h) & (SF_BUTTON_TOGGLE | SF_DOOR_LOCKED);
    if lever {
        let mut kv = vec![("classname".to_string(), "func_rot_button".to_string())];
        set_lever(&mut kv, lo, hi, keep);
        let mut out: Vec<(String, Option<String>)> = vec![("movedir".into(), None), ("lip".into(), None)];
        out.extend(kv.into_iter().map(|(k, v)| (k, Some(v))));
        out
    } else {
        let s = |k: &str, v: String| (k.to_string(), Some(v));
        vec![
            s("classname", "func_button".into()),
            ("origin".into(), None),
            ("distance".into(), None),
            s("movedir", "0 0 0".into()),
            s("lip", "0".into()),
            s("speed", "200".into()),
            s("wait", if keep & SF_BUTTON_TOGGLE != 0 { "-1" } else { "1" }.into()),
            s("spawnflags", (keep | SF_BUTTON_STILL | SF_BUTTON_USE).to_string()),
        ]
    }
}

/// `movedir` of a unit vector: pitch down positive, yaw from +X, whole degrees when it is that close.
fn angles_of(d: [f64; 3]) -> [f64; 3] {
    let p = -d[2].clamp(-1.0, 1.0).asin().to_degrees();
    let y = if d[0].abs() < 1e-9 && d[1].abs() < 1e-9 { 0.0 } else { d[1].atan2(d[0]).to_degrees().rem_euclid(360.0) };
    let r = |v: f64| if (v - v.round()).abs() < 1e-3 { v.round() + 0.0 } else { v };
    [r(p), r(y), 0.0]
}

fn det(r: &crate::brushedit::M3) -> f64 {
    r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1]) - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0]) + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0])
}

/// The keys that tie a mechanism's motion to the world follow its blocks when all of them move together: the
/// hinge point, the way it slides, the axis it turns about (a turned or mirrored hinge may turn the other way).
/// Returns whether a hinge came out between the grid's axes: func_door_rotating turns only about X, Y or up,
/// so the flags take the nearest one (and the preview shows that), the true axis is kept in [`TILT_KEY`] for
/// «Проблемы» and for a turn that puts it straight again.
pub fn carry_keys(h: &mut Head, m: &crate::brushedit::Rigid) -> bool {
    let class = h.class().to_ascii_lowercase();
    if !class.starts_with("func_") && !class.starts_with("trigger_") {
        return false;
    }
    crate::polyblock::carry(h, m);
    crate::roundblock::carry(h, m);
    crate::figure::carry(h, m);
    crate::textblock::carry(h, m);
    if let Some(o) = vec_of(h, "origin") {
        h.set("origin", fmt3(m.point(o)));
    }
    if matches!(class.as_str(), "func_door" | "func_button" | "func_movelinear") {
        if let Some(a) = vec_of(h, "movedir") {
            h.set("movedir", fmt3(angles_of(m.dir(dir_of(a)))));
        }
    }
    if class == "func_door_rotating" || class == "func_rot_button" {
        let f = flags(h);
        let axis = vec_of(h, TILT_KEY).unwrap_or(if f & SF_ROT_X != 0 { [1.0, 0.0, 0.0] } else if f & SF_ROT_Y != 0 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] });
        let a = m.dir(axis);
        let k = (0..3).max_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs())).unwrap_or(2);
        let mut f = f & !(SF_ROT_X | SF_ROT_Y);
        f |= [SF_ROT_X, SF_ROT_Y, 0][k];
        // turning about −X is turning the other way about +X; a mirror swaps the hand
        if (a[k] < 0.0) != (det(&m.r) < 0.0) {
            f ^= SF_ROT_REVERSE;
        }
        h.set("spawnflags", f.to_string());
        if a[k].abs() < 1.0 - 1e-3 {
            h.set(TILT_KEY, fmt3(a));
            return true;
        }
        h.remove(TILT_KEY);
    }
    false
}

/// When only some blocks of a hinged door changed, its hinge stays on the same place of the new box: the end,
/// bottom or top it was on.
pub fn refit_hinge(h: &mut Head, old: ([f64; 3], [f64; 3]), new: ([f64; 3], [f64; 3])) {
    if !h.class().eq_ignore_ascii_case("func_door_rotating") && !h.class().eq_ignore_ascii_case("func_rot_button") {
        return;
    }
    let Some(o) = vec_of(h, "origin") else { return };
    let d = |p: [f64; 3]| (0..3).map(|k| (p[k] - o[k]).powi(2)).sum::<f64>();
    let Some(i) = (0..4).min_by(|&a, &b| d(hinges(old.0, old.1)[a].0).total_cmp(&d(hinges(old.0, old.1)[b].0))) else { return };
    h.set("origin", fmt3(hinges(new.0, new.1)[i].0));
}

/// What a mechanism does when it works, for drawing: slide by a vector, or turn about a hinge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Slide([f64; 3]),
    /// Hinge point, axis (0 up, 1 X, 2 Y), degrees with their sign.
    Turn([f64; 3], usize, f64),
}

/// The motion of a brush mechanism whose brushes span `lo..hi`; none for one that does not move.
pub fn motion(h: &Head, lo: [f64; 3], hi: [f64; 3]) -> Option<Motion> {
    let f = flags(h);
    match h.class().to_ascii_lowercase().as_str() {
        "func_door" => {
            let d = dir_of(vec_of(h, "movedir").unwrap_or([0.0; 3]));
            let s = slide_span(lo, hi, d) - num(h, "lip", 0.0);
            Some(Motion::Slide(d.map(|c| c * s)))
        }
        "func_button" if f & SF_BUTTON_STILL == 0 => {
            let d = dir_of(vec_of(h, "movedir").unwrap_or([0.0; 3]));
            let s: f64 = (0..3).map(|k| (d[k] * (hi[k] - lo[k])).abs()).sum::<f64>() - num(h, "lip", 0.0);
            Some(Motion::Slide(d.map(|c| c * s)))
        }
        "func_movelinear" => {
            let d = dir_of(vec_of(h, "movedir").unwrap_or([0.0; 3]));
            let s = num(h, "movedistance", 100.0);
            Some(Motion::Slide(d.map(|c| c * s)))
        }
        "func_door_rotating" | "func_rot_button" => {
            let o = vec_of(h, "origin").unwrap_or([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]);
            let axis = if f & SF_ROT_X != 0 { 1 } else if f & SF_ROT_Y != 0 { 2 } else { 0 };
            let deg = num(h, "distance", 90.0) * if f & SF_ROT_REVERSE != 0 { -1.0 } else { 1.0 };
            Some(Motion::Turn(o, axis, deg))
        }
        _ => None,
    }
}

// ------------------------------------------------------------------------------------------ links

/// A row of «Что происходит»: the moment, the target and the action, in the file's own words too.
#[derive(Clone, Debug)]
pub struct Link {
    pub index: usize,
    /// Rows from `index` on that make this one action («Показать» of a model is Enable and EnableCollision).
    pub count: usize,
    pub row: Output,
    pub moment: String,
    /// Entities the target name reaches.
    pub targets: Vec<u64>,
    pub target_name: String,
    pub act: String,
}

/// Names in the map: targetname (lower case) to the ids carrying it, with each id's class and shown name.
#[derive(Default, Clone)]
pub struct Index {
    pub by_name: HashMap<String, Vec<u64>>,
    pub info: HashMap<u64, (String, String, String)>,
    pub heads: HashMap<u64, Head>,
    pub rev: u64,
}

pub fn index(doc: &Doc, rev: u64) -> Index {
    let mut ix = Index { rev, ..Default::default() };
    doc.visit_heads(|id, kv, subs| {
        let get = |key: &str| kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map_or("", |(_, v)| v.as_str());
        let class = get("classname");
        let t = get("targetname");
        if !t.is_empty() {
            ix.by_name.entry(t.to_ascii_lowercase()).or_default().push(id);
        }
        let shown = get(NAME_KEY);
        let shown = if shown.is_empty() { t } else { shown };
        ix.info.insert(id, (class.to_string(), t.to_string(), shown.to_string()));
        if !shown.is_empty() || kind_of(class) != Kind::Other || subs.contains("connections") {
            if let Some(h) = doc.head(id) {
                ix.heads.insert(id, h);
            }
        }
    });
    ix
}

impl Index {
    /// Names carried by lamps in the map: each is one switchable light style.
    pub fn lamp_names(&self) -> usize {
        self.info.values().filter(|i| kind_of(&i.0) == Kind::Light && !i.1.is_empty()).map(|i| i.1.to_ascii_lowercase()).collect::<HashSet<_>>().len()
    }

    pub fn reach(&self, target: &str) -> Vec<u64> {
        if let Some(p) = target.strip_suffix('*') {
            let p = p.to_ascii_lowercase();
            return self.by_name.iter().filter(|(n, _)| n.starts_with(&p)).flat_map(|(_, v)| v.iter().copied()).collect();
        }
        let mut v = self.by_name.get(&target.to_ascii_lowercase()).cloned().unwrap_or_default();
        // a target may be a class name: the engine finds every entity of that class
        if v.is_empty() {
            v = self.info.iter().filter(|(_, i)| i.0.eq_ignore_ascii_case(target)).map(|(id, _)| *id).collect();
        }
        v
    }

    pub fn links(&self, id: u64) -> Vec<Link> {
        let Some(h) = self.heads.get(&id) else { return Vec::new() };
        let rows = outputs::rows(&h.conn);
        let mut out = Vec::new();
        let mut i = 0;
        while i < rows.len() {
            let row = rows[i].clone();
            let targets = self.reach(&row.target);
            let tclass = targets.first().and_then(|t| self.info.get(t)).map(|i| i.0.clone()).unwrap_or_default();
            let tacts = match targets.first().and_then(|t| self.heads.get(t)) {
                Some(th) => acts_of(th),
                None => acts(&tclass),
            };
            let shown: Vec<&str> = targets.iter().filter_map(|t| self.info.get(t)).map(|i| i.2.as_str()).collect();
            let target_name = match shown.first() {
                Some(s) if !s.is_empty() && shown.len() == 1 => s.to_string(),
                // a name several things share on purpose: «Огонь 2 (5)»
                Some(s) if !s.is_empty() && shown.iter().all(|x| x == s) => format!("{s} ({})", shown.len()),
                _ => row.target.clone(),
            };
            // the rows of one action stand together, aimed at the same target with the same delay
            let whole = tacts.iter().copied().find_map(|a| {
                let parts = act_rows(a.1);
                let fits = parts.len() > 1
                    && i + parts.len() <= rows.len()
                    && parts.iter().enumerate().all(|(k, (inp, par))| {
                        let r = &rows[i + k];
                        r.event == row.event && r.target == row.target && r.delay == row.delay && r.times == row.times && r.input.eq_ignore_ascii_case(inp) && r.param == *par
                    });
                fits.then(|| (a.0.to_string(), parts.len()))
            });
            let single = tacts.iter().find(|a| {
                let r = act_rows(a.1);
                r.len() == 1 && r[0].0.eq_ignore_ascii_case(&row.input) && r[0].1 == row.param
            });
            let (act, count) = whole.unwrap_or_else(|| (single.map_or_else(|| act_label_row(&tclass, &row.input, &row.param), |a| a.0.to_string()), 1));
            out.push(Link { index: i, count, moment: moment_label_of(h, &row.event), act, targets, target_name, row });
            i += count;
        }
        out
    }

    /// Rows of other things aimed at `id`: (source id, row).
    pub fn incoming(&self, id: u64) -> Vec<(u64, Output)> {
        let Some((_, name, _)) = self.info.get(&id) else { return Vec::new() };
        if name.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (from, h) in &self.heads {
            for r in outputs::rows(&h.conn) {
                if outputs::names(&r.target, name) {
                    out.push((*from, r));
                }
            }
        }
        out.sort_by_key(|x| x.0);
        out
    }

    /// Rows whose target reaches nothing: (source id, row).
    pub fn broken(&self) -> Vec<(u64, Output)> {
        let mut out = Vec::new();
        for (from, h) in &self.heads {
            for r in outputs::rows(&h.conn) {
                if !special_target(&r.target) && self.reach(&r.target).is_empty() {
                    out.push((*from, r));
                }
            }
        }
        out.sort_by_key(|x| x.0);
        out
    }
}

/// Keys that hold another thing's name; a rename follows them.
/// Keys that hold another thing's name: a rename follows into them. A template names what it copies; the
/// helpers of «Восстанавливается» and of a carrying zone name the thing they serve.
pub const NAME_REFS: &[&str] = &[
    "parentname", "target", "slavename", "chainstodoor", "Template01", "Template02", "Template03", "Template04", "Template05", "Template06", "Template07", "Template08",
    "Template09", "Template10", "Template11", "Template12", "Template13", "Template14", "Template15", "Template16", crate::mechfix::OF_KEY, crate::mechzone::DEST_OF,
];

/// Heads after `id` is called `plain`: its own name and every row and key that named it.
/// The new heads, and a word for the person when links were left as they were.
pub fn renamed(doc: &Doc, id: u64, plain: &str) -> Result<(Vec<(u64, Head)>, Option<String>), String> {
    let plain = plain.trim();
    if plain.is_empty() {
        return Err("Имя не может быть пустым".into());
    }
    if plain.contains(['"', ',', '\n']) {
        return Err("В имени не может быть кавычек и запятых".into());
    }
    let mut h = doc.head(id).ok_or_else(|| format!("нет вещи {id}"))?;
    let old = h.get("targetname").unwrap_or("").to_string();
    // the other leaf of a pair that shares the name is renamed with it
    let partner = crate::mechpair::leaves(doc, id)
        .map(|p| if p[0] == id { p[1] } else { p[0] })
        .filter(|o| doc.head(*o).and_then(|x| x.get("targetname").map(|n| n.eq_ignore_ascii_case(&old))).unwrap_or(false));
    let mut names = Names::except(doc, Some(id));
    if partner.is_some() {
        names.taken.remove(&old.to_ascii_lowercase());
    }
    let new = names.unique(&translit(plain));
    h.set(NAME_KEY, plain);
    h.set("targetname", new.clone());
    let nl = doc.line_break();
    let mut out: BTreeMap<u64, Head> = BTreeMap::new();
    out.insert(id, h);
    // links aimed at a name several things carry are meant for all of them: they stay with the others
    let shared = !old.is_empty() && doc.heads().iter().any(|(o, x)| *o != id && Some(*o) != partner && x.get("targetname").is_some_and(|n| n.eq_ignore_ascii_case(&old)));
    if let Some(o) = partner {
        let mut x = doc.head(o).ok_or("нет створки")?;
        x.set(NAME_KEY, plain);
        x.set("targetname", new.clone());
        out.insert(o, x);
    }
    let note = shared.then(|| format!("Другие вещи тоже зовутся «{old}»: действия, направленные на это имя, остались у них"));
    if !shared && !old.is_empty() && !old.eq_ignore_ascii_case(&new) {
        for (other, oh) in doc.heads() {
            let mut x = out.remove(&other).unwrap_or(oh);
            let mut rows = outputs::rows(&x.conn);
            let mut touched = false;
            for r in rows.iter_mut() {
                if r.target.eq_ignore_ascii_case(&old) {
                    r.target = new.clone();
                    touched = true;
                }
            }
            if touched {
                x.conn = outputs::splice(&x.conn, &rows, nl, doc.output_sep());
            }
            for k in NAME_REFS.iter().copied() {
                if x.get(k).is_some_and(|v| v.eq_ignore_ascii_case(&old)) {
                    x.set(k, new.clone());
                    touched = true;
                }
            }
            if touched || other == id {
                out.insert(other, x);
            }
        }
    }
    Ok((out.into_iter().collect(), note))
}

// ------------------------------------------------------------------------------------------ the command

fn rope_kind() -> String {
    "rope".into()
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum MechReq {
    /// The selected blocks (or `ids`) become one mechanism of `kind`: slide, swing, button, mover. With `lo`
    /// and `hi` (Source corners) a new block of the current block material is made there instead, in the same step.
    Make {
        kind: String,
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        lo: Option<[f64; 3]>,
        #[serde(default)]
        hi: Option<[f64; 3]>,
    },
    /// A zone over the box lo..hi (Source corners); `once` makes it work one time.
    Zone {
        lo: [f64; 3],
        hi: [f64; 3],
        #[serde(default)]
        once: bool,
    },
    /// A row of «Что происходит»: when `event` of `from` happens, `input` goes to `to` after `delay` s. The
    /// target gets a name when it has none.
    Link {
        from: u64,
        event: String,
        to: u64,
        /// More things the same action is done to: unnamed ones share one new name, so it is one row.
        #[serde(default)]
        more: Vec<u64>,
        input: String,
        #[serde(default)]
        delay: Option<f32>,
    },
    /// «Сменяемое»: the selected blocks and things (or `ents` / `brushes`) become a new set (`set` none) or
    /// join one: the set itself (`side` 1) or what is shown instead of it (0). `shown`: seen at the start.
    SetMake {
        #[serde(default)]
        set: Option<String>,
        #[serde(default)]
        name: Option<String>,
        #[serde(default = "one")]
        side: u8,
        #[serde(default)]
        shown: Option<bool>,
        #[serde(default)]
        ents: Option<Vec<u64>>,
        #[serde(default)]
        brushes: Option<Vec<u64>>,
    },
    /// A set is seen at the start of the game or not.
    SetStart { set: String, shown: bool },
    /// The view shows a set seen (`side` 1), hidden (0) or all of it (none); the map does not change.
    SetView {
        set: String,
        #[serde(default)]
        side: Option<u8>,
    },
    /// The sets of the map.
    Sets,
    /// What a zone does: tell, hurt, push, carry.
    ZoneKind {
        #[serde(rename = "ent")]
        id: u64,
        kind: String,
    },
    /// A breakable comes back: `mode` never, after `secs`, or button.
    Restore {
        #[serde(rename = "ent")]
        id: u64,
        mode: String,
        #[serde(default)]
        secs: Option<f32>,
    },
    /// A lamp, a fire or a sound is off at the start of the game (`off`), or on.
    StartOff {
        #[serde(rename = "ent")]
        id: u64,
        off: bool,
    },
    /// «Верёвка» through `pts` of `kind` (rope, wire, chain, cable); `on` the thing each point is put on.
    Rope {
        pts: Vec<[f64; 3]>,
        #[serde(default = "rope_kind")]
        kind: String,
        #[serde(default)]
        on: Vec<Option<u64>>,
        /// An own material over the kind's.
        #[serde(default)]
        material: Option<String>,
    },
    /// The numbers of the rope node `id` is in; `material` an own one over the kind's.
    RopeSet {
        id: u64,
        #[serde(default)]
        slack: Option<f64>,
        #[serde(default)]
        width: Option<f64>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        wind: Option<bool>,
        #[serde(default)]
        material: Option<String>,
    },
    /// The material the next rope drawn takes, over its kind's; empty: the kind's.
    RopeDraft {
        material: String,
    },
    /// The rope node `id` is in through new points.
    RopePoints {
        id: u64,
        pts: Vec<[f64; 3]>,
        #[serde(default)]
        on: Option<Vec<Option<u64>>>,
    },
    /// Every rope of the map.
    Ropes,
    /// A ladder up the wall whose face passes through `a` with `normal`, from the floor at `a` to `top`.
    Ladder { a: [f64; 3], top: f64, normal: [f64; 3] },
    /// A ladder worked out without putting it down, or (`ent`) the problems of one on the map.
    LadderPlan {
        #[serde(default)]
        a: Option<[f64; 3]>,
        #[serde(default)]
        top: Option<f64>,
        #[serde(default)]
        normal: Option<[f64; 3]>,
        #[serde(default)]
        ent: Option<u64>,
    },
    /// The selected blocks (or `ids`) become an invisible wall: for players only, or (`all`) for NPCs too;
    /// with `material` they become seen again with it.
    Clip {
        #[serde(default)]
        all: bool,
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        material: Option<String>,
    },
    /// Every side of the selected blocks gets `material`: glass on a block that breaks as glass.
    Look { material: String },
    /// The materials of every side of these blocks, for checks.
    SideMats { ids: Vec<u64> },
    /// Takes away the row at `index` of `from`.
    Unlink { from: u64, index: usize },
    /// Gives a thing a plain name; its map name and every link to it follow.
    Rename {
        #[serde(rename = "ent")]
        id: u64,
        name: String,
    },
    /// Where a swinging mechanism turns: one of the places `hinges` lists (0..4).
    Hinge {
        #[serde(rename = "ent")]
        id: u64,
        at: usize,
    },
    /// The rows of an entity in plain words, the rows aimed at it, and the moments and actions it has.
    Links {
        #[serde(rename = "ent")]
        id: u64,
    },
    /// Rows that lead to nothing.
    Broken,
    /// The thing a brush belongs to.
    Owner { brush: u64 },
    /// Plays the motion of a mechanism in the view, closed to open and back.
    Preview {
        #[serde(rename = "ent")]
        id: u64,
    },
    /// A thing becomes the selection, the brushes of a brush entity included, and the camera turns to it.
    Select {
        #[serde(rename = "ent")]
        id: u64,
        #[serde(default)]
        focus: bool,
    },
    /// «Сделать двустворчатой»: the door is cut into two leaves that open together.
    Pair {
        #[serde(rename = "ent")]
        id: u64,
    },
    /// The leaves of a pair swing apart (`swing`) or slide apart.
    PairKind {
        #[serde(rename = "ent")]
        id: u64,
        swing: bool,
    },
    /// Keys of several things as one step: [id, {key: value}] each; a null value takes the key away.
    Keys { sets: Vec<(u64, serde_json::Map<String, Value>)> },
    /// «По счёту» of `ent`: when all of `sources` were pressed (`all`) or after `n` presses of one; `act` the
    /// action, `reset` seconds; `remove` takes it away.
    Count {
        #[serde(rename = "ent")]
        id: u64,
        #[serde(default)]
        sources: Vec<u64>,
        #[serde(default = "yes")]
        all: bool,
        #[serde(default)]
        n: Option<u32>,
        #[serde(default)]
        act: Option<String>,
        #[serde(default)]
        reset: Option<f32>,
        #[serde(default)]
        remove: bool,
    },
    /// The counters of `ent`.
    Counts {
        #[serde(rename = "ent")]
        id: u64,
    },
    /// What a spinning or turning part turns about: x, y or z.
    Axis {
        #[serde(rename = "ent")]
        id: u64,
        axis: String,
    },
    /// Convert a model prop into a physical edge-hinged door (`side`: 0 left, 1 right).
    ModelDoor {
        #[serde(rename = "ent")]
        id: u64,
        #[serde(default)]
        side: usize,
    },
    /// Switch left/right physical hinge on a converted model door (`ent`: model or controller id).
    ModelDoorHinge {
        #[serde(rename = "ent")]
        id: u64,
        side: usize,
    },
}

fn yes() -> bool {
    true
}

fn one() -> u8 {
    1
}

/// The brushes of an entity and their box (Source).
pub fn brushes_of(world: &World, id: u64) -> (Vec<u64>, Option<([f64; 3], [f64; 3])>) {
    let ed = world.resource::<Editor>();
    let ids = ed.doc.links().brushes.get(&id).cloned().unwrap_or_default();
    let b = world.get_resource::<crate::brushes::Brushes>();
    let mut bx: Option<([f64; 3], [f64; 3])> = None;
    for s in &ids {
        let Some(i) = b.and_then(|b| b.info.get(s)) else { continue };
        bx = Some(match bx {
            None => (i.geo.lo, i.geo.hi),
            Some((lo, hi)) => ([0, 1, 2].map(|k| lo[k].min(i.geo.lo[k])), [0, 1, 2].map(|k| hi[k].max(i.geo.hi[k]))),
        });
    }
    (ids, bx)
}

/// A brush entity some of whose brushes are about to change: its keys, whether all of them change, its box.
pub struct Moving {
    id: u64,
    head: Head,
    whole: bool,
    before: Option<([f64; 3], [f64; 3])>,
}

impl Moving {
    /// Treated as reshaped, not carried: its hinge is refitted to the new box.
    pub fn partly(self) -> Moving {
        Moving { whole: false, ..self }
    }
}

/// The brush entities behind a set of brushes, taken before they change.
pub fn owners_moving(world: &World, solids: &HashSet<u64>) -> Vec<Moving> {
    let ed = world.resource::<Editor>();
    let owners: HashSet<u64> = solids.iter().filter_map(|s| ed.doc.solid_owner(*s).and_then(|o| o.entity())).collect();
    owners
        .into_iter()
        .filter_map(|id| {
            let head = ed.doc.head(id)?;
            let (all, before) = brushes_of(world, id);
            Some(Moving { id, head, whole: all.iter().all(|s| solids.contains(s)), before })
        })
        .collect()
}

/// New keys of those entities once their brushes changed by `m`: carried along when all moved, the hinge
/// refitted to the new box when some did.
/// Also whether a hinge came out between the grid's axes.
pub fn moved_heads(world: &World, list: Vec<Moving>, m: &crate::brushedit::Rigid) -> (Vec<(u64, Head, Head)>, bool) {
    let mut out = Vec::new();
    let mut tilted = false;
    for mv in list {
        if crate::modeldoor::is_controller(&mv.head) {
            continue;
        }
        let mut h = mv.head.clone();
        if mv.whole {
            tilted |= carry_keys(&mut h, m);
        } else if let (Some(old), (_, Some(new))) = (mv.before, brushes_of(world, mv.id)) {
            refit_hinge(&mut h, old, new);
        }
        if h != mv.head {
            out.push((mv.id, mv.head, h));
        }
    }
    (out, tilted)
}

/// Said when a turn left a hinge between the grid's axes.
pub const TILT_NOTICE: &str = "Дверь на петлях может висеть только прямо или лежать вдоль сетки: после такого поворота она в игре повернётся иначе, чем стоит. Подробности — в «Проблемах»";

/// Old name → copy's name for things copied together, so the copies' rows can aim at each other. A name also
/// held by something left behind stays: a row aimed at it reaches that one too.
pub fn copied_names(doc: &Doc, copies: &[(u64, &Head)]) -> HashMap<String, String> {
    let src: HashSet<u64> = copies.iter().map(|c| c.0).collect();
    let mut held: HashMap<String, bool> = HashMap::new();
    for (id, h) in doc.heads() {
        if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
            *held.entry(n.to_ascii_lowercase()).or_insert(true) &= src.contains(&id);
        }
    }
    let mut out = HashMap::new();
    for (id, copy) in copies {
        let (Some(old), Some(new)) = (doc.head(*id).and_then(|h| h.get("targetname").map(str::to_string)), copy.get("targetname")) else { continue };
        if !old.is_empty() && held.get(&old.to_ascii_lowercase()) == Some(&true) && !old.eq_ignore_ascii_case(new) {
            out.insert(old.to_ascii_lowercase(), new.to_string());
        }
    }
    out
}

/// Rows of copies aimed at things copied with them now aim at those copies; `names` maps old to new names.
pub fn retarget(conn: &str, names: &HashMap<String, String>, nl: &str, sep: char) -> String {
    let mut rows = outputs::rows(conn);
    let mut hit = false;
    for r in rows.iter_mut() {
        if let Some(n) = names.get(&r.target.to_ascii_lowercase()) {
            r.target = n.clone();
            hit = true;
        }
    }
    if hit { outputs::splice(conn, &rows, nl, sep) } else { conn.to_string() }
}

/// Keys naming another thing (parent, target…) of a copy, aimed at the copies made with it.
pub fn retarget_keys(kv: &mut [(String, String)], names: &HashMap<String, String>) {
    for (k, v) in kv.iter_mut() {
        if NAME_REFS.iter().any(|r| k.eq_ignore_ascii_case(r)) {
            if let Some(n) = names.get(&v.to_ascii_lowercase()) {
                *v = n.clone();
            }
        }
    }
}

/// The entity the selection is: one point entity, or brushes all of one brush entity.
pub fn selected_entity(world: &World) -> Option<u64> {
    let sel = world.resource::<crate::editor::Selection>();
    if sel.ids.len() == 1 {
        return sel.ids.iter().next().copied();
    }
    let bs = world.get_resource::<crate::brushes::BrushSel>()?;
    let ed = world.resource::<Editor>();
    let mut owners: HashSet<Option<u64>> = HashSet::new();
    for s in &bs.ids {
        owners.insert(ed.doc.solid_owner(*s)?.entity());
        if owners.len() > 2 {
            return None;
        }
    }
    match owners.len() {
        1 => owners.into_iter().next().flatten(),
        // both leaves of a pair: the pair stands for its first leaf
        2 => crate::mechpair::owners_pair(&ed.doc, &owners).map(|p| p[0]),
        _ => None,
    }
}

pub fn links_json(ix: &Index, id: u64) -> Value {
    let class = ix.info.get(&id).map(|i| i.0.clone()).unwrap_or_default();
    json!({
        "id": id,
        "class": class,
        "kind": ix.heads.get(&id).map_or_else(|| kind_of(&class).word(), word_of),
        "name": ix.info.get(&id).map(|i| i.2.clone()).unwrap_or_default(),
        "targetname": ix.info.get(&id).map(|i| i.1.clone()).unwrap_or_default(),
        "moments": ix.heads.get(&id).map_or_else(|| moments(&class).to_vec(), moments_of).iter().map(|m| json!([m.0, m.1])).collect::<Vec<_>>(),
        "acts": ix.heads.get(&id).map_or_else(|| acts(&class), acts_of).iter().map(|a| json!([a.0, a.1])).collect::<Vec<_>>(),
        "pair": crate::mechpair::pair_of(ix, id),
        "links": ix.links(id).iter().map(|l| json!({"index": l.index, "moment": l.moment, "target": l.target_name, "targets": l.targets, "act": l.act, "delay": l.row.delay_s(), "row": outputs::row_json(&l.row)})).collect::<Vec<_>>(),
        "incoming": ix.incoming(id).iter().map(|(from, r)| json!({"from": from, "event": r.event, "input": r.input})).collect::<Vec<_>>(),
    })
}

pub fn action(world: &mut World, r: MechReq) -> ActionResult {
    if world.get_resource::<Editor>().is_none() {
        return Err("Карта не открыта".into());
    }
    match r {
        MechReq::Make { kind, ids, lo, hi } => {
            // the card's buttons are far from the bottom line: the refusal is said by the pointer too
            let r = match (lo, hi) {
                (Some(lo), Some(hi)) => make_new(world, &kind, lo, hi),
                _ => make(world, &kind, ids),
            };
            match &r {
                Err(e) => crate::ui::modebar::say(world, e.clone(), None),
                // an earlier refusal must not stay up over what was just made
                Ok(_) => {
                    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
                        u.mode_note = None;
                    }
                }
            }
            r
        }
        MechReq::Zone { lo, hi, once } => zone(world, lo, hi, once),
        MechReq::Ladder { a, top, normal } => crate::ladder::place(world, a, top, normal),
        MechReq::Rope { pts, kind, on, material } => crate::rope::make(world, &pts, &kind, &on, material.as_deref()),
        MechReq::RopeSet { id, slack, width, kind, wind, material } => crate::rope::set(world, id, crate::rope::Change { slack, width, key: kind.as_deref(), wind, material: material.as_deref() }),
        MechReq::RopeDraft { material } => {
            let m = crate::rope::own_name(&material)?;
            world.resource_mut::<crate::ui::UiState>().rope.own = m.clone();
            Ok(serde_json::json!({"material": m}))
        }
        MechReq::RopePoints { id, pts, on } => crate::rope::points(world, id, &pts, on.as_deref()),
        MechReq::Ropes => Ok(crate::rope::list(world)),
        MechReq::Look { material } => crate::faces::material_whole(world, "Вид блока", &material),
        MechReq::SideMats { ids } => {
            let ed = world.resource::<Editor>();
            let mut out = serde_json::Map::new();
            for id in ids {
                let t = ed.doc.solid(id).ok_or(format!("нет блока {id}"))?;
                let m: Vec<String> = crate::brushedit::side_kvs(t).iter().map(|kv| kv.iter().find(|(k, _)| k == "material").map(|(_, v)| crate::vfs::normalize(v)).unwrap_or_default()).collect();
                out.insert(id.to_string(), json!(m));
            }
            Ok(Value::Object(out))
        }
        MechReq::Clip { all, ids, material } => {
            if let Some(ids) = ids {
                crate::brushes::select(world, ids, false, None, None);
            }
            if world.resource::<crate::brushes::BrushSel>().ids.is_empty() {
                return Err("Сначала выберите блок".into());
            }
            match material {
                Some(m) => crate::faces::material_whole(world, "Видимая стена", &m),
                None => crate::faces::material_whole(world, "Невидимая стена", if all { crate::layers::CLIP_ALL } else { crate::layers::CLIP_PLAYERS }),
            }
        }
        MechReq::LadderPlan { a, top, normal, ent } => {
            let b = world.resource::<crate::brushes::Brushes>();
            let p = match (ent, a, top, normal) {
                (Some(id), ..) => crate::ladder::of_entity(&world.resource::<Editor>().doc, b, id).ok_or("это не лестница")?,
                (None, Some(a), Some(top), Some(n)) => crate::ladder::plan(b, a, top, n),
                _ => return Err("ladder_plan: ent, или a, top и normal".into()),
            };
            Ok(json!({"point0": p.p0, "point1": p.p1, "normal": p.n, "down": p.down, "up": p.up, "warns": p.warns, "refuse": p.refuse}))
        }
        MechReq::Link { from, event, to, more, input, delay } => {
            let mut ids = vec![to];
            for m in more {
                if !ids.contains(&m) {
                    ids.push(m);
                }
            }
            let (heads, names) = {
                let ed = world.resource::<Editor>();
                let fh = ed.doc.head(from).ok_or(format!("нет вещи {from}"))?;
                if !moments_of(&fh).iter().any(|m| m.1 == event) {
                    return Err(format!("{} так не умеет: «{event}»", kind_of(fh.class()).word()));
                }
                // a piece of a set stands for the set: the action goes to its state
                let sets = crate::mechset::sets_of(&ed.doc);
                for id in ids.iter_mut() {
                    if let Some(s) = ed.doc.head(*id).and_then(|h| crate::mechset::set_of(&h)).and_then(|s| sets.get(&s)).and_then(|s| s.state) {
                        *id = s;
                    }
                }
                // «Починить» goes to the repair relay of the breakable
                if input == crate::mechfix::FIX_ACT.1 {
                    for id in ids.iter_mut() {
                        if let Some(r) = ed.doc.head(*id).filter(|h| h.class().eq_ignore_ascii_case("func_breakable")).and_then(|h| crate::mechfix::fix_relay(&ed.doc, &h)) {
                            *id = r;
                        }
                    }
                }
                ids.dedup();
                let mut heads: Vec<(u64, Head)> = vec![(from, fh)];
                for id in &ids {
                    if *id != from {
                        heads.push((*id, ed.doc.head(*id).ok_or(format!("нет вещи {id}"))?));
                    }
                }
                for id in &ids {
                    let h = &heads.iter().find(|x| x.0 == *id).unwrap().1;
                    if !acts_of(h).iter().any(|a| a.1 == input) {
                        return Err(format!("{} так не умеет: «{input}»", word_of(h)));
                    }
                }
                let names = shared_names(&ed.doc, &ids, &mut heads);
                (heads, names)
            };
            let mut heads = heads;
            for (id, h) in heads.iter_mut() {
                // a static model cannot be shown, hidden or taken away in the game: it becomes a dynamic one
                if ids.contains(id) && h.class().eq_ignore_ascii_case("prop_static") {
                    h.set("classname", "prop_dynamic");
                }
            }
            let (nl, sep) = {
                let d = &world.resource::<Editor>().doc;
                (d.line_break(), d.output_sep())
            };
            let fh = &mut heads[0].1;
            let mut rows = outputs::rows(&fh.conn);
            for name in &names {
                for (inp, par) in act_rows(&input) {
                    let mut o = Output::new(&event, name, inp);
                    o.param = par.to_string();
                    if let Some(d) = delay.filter(|d| *d > 0.0) {
                        o.delay = fmt_num(d);
                    }
                    rows.push(o);
                }
            }
            fh.conn = outputs::splice(&fh.conn, &rows, nl, sep);
            outputs::apply_heads(world, "Связь", heads, None)?;
            let ix = index(&world.resource::<Editor>().doc, 0);
            Ok(links_json(&ix, from))
        }
        MechReq::SetMake { set, name, side, shown, ents, brushes } => crate::mechset::make(world, set, name, side.min(1), shown, ents, brushes),
        MechReq::SetStart { set, shown } => crate::mechset::set_start(world, &set, shown),
        MechReq::SetView { set, side } => crate::mechset::set_view(world, &set, side),
        MechReq::Restore { id, mode, secs } => {
            let r = match mode.as_str() {
                "never" => crate::mechfix::Restore::Never,
                "button" => crate::mechfix::Restore::Button,
                "after" => crate::mechfix::Restore::After(secs.unwrap_or(30.0)),
                _ => return Err("mode: never, after, button".into()),
            };
            crate::mechfix::restore(world, id, r)
        }
        MechReq::ZoneKind { id, kind } => {
            use crate::mechzone::ZoneKind as Z;
            let k = [Z::Tell, Z::Hurt, Z::Push, Z::Carry].into_iter().find(|k| k.key() == kind).ok_or("kind: tell, hurt, push, carry")?;
            crate::mechzone::set_kind(world, id, k)
        }
        MechReq::Sets => Ok(json!(crate::mechset::sets_of(&world.resource::<Editor>().doc).values().map(crate::mechset::set_json).collect::<Vec<_>>())),
        MechReq::StartOff { id, off } => {
            let mut h = world.resource::<Editor>().doc.head(id).ok_or(format!("нет вещи {id}"))?;
            let f = flags(&h);
            let nf = match kind_of(h.class()) {
                Kind::Light => if off { f | SF_LIGHT_DARK } else { f & !SF_LIGHT_DARK },
                Kind::Fire => if off { f & !SF_FIRE_ON } else { f | SF_FIRE_ON },
                Kind::Sound => if off { f | SF_SOUND_SILENT } else { f & !SF_SOUND_SILENT },
                _ => return Err("это не свет, не огонь и не звук".into()),
            };
            h.set("spawnflags", nf.to_string());
            // off at the start, it can only come on by a link: it needs a name, and a lamp's name is what VRAD
            // makes a switchable style of
            if off {
                ensure_name(&world.resource::<Editor>().doc, id, &mut h);
            }
            outputs::apply_heads(world, "В начале", vec![(id, h)], None)?;
            Ok(json!({"id": id, "off": off, "spawnflags": nf}))
        }
        MechReq::Unlink { from, index: k } => {
            let mut h = world.resource::<Editor>().doc.head(from).ok_or(format!("нет вещи {from}"))?;
            if k >= outputs::rows(&h.conn).len() {
                return Err(format!("нет связи {k}"));
            }
            // the rows of one action go together
            let n = index(&world.resource::<Editor>().doc, 0).links(from).iter().find(|l| l.index == k).map_or(1, |l| l.count);
            for _ in 0..n {
                h.conn = outputs::without_row(&h.conn, k);
            }
            outputs::apply_heads(world, "Связь убрана", vec![(from, h)], None)?;
            let ix = index(&world.resource::<Editor>().doc, 0);
            Ok(links_json(&ix, from))
        }
        MechReq::Rename { id, name } => {
            let (heads, note) = renamed(&world.resource::<Editor>().doc, id, &name)?;
            let n = heads.len();
            outputs::apply_heads(world, "Имя", heads, None)?;
            let ix = index(&world.resource::<Editor>().doc, 0);
            let mut v = links_json(&ix, id);
            v["changed"] = json!(n);
            if let Some(note) = note {
                v["notice"] = json!(note);
            }
            Ok(v)
        }
        MechReq::Hinge { id, at } => {
            if world.resource::<Editor>().doc.head(id).is_some_and(|h| crate::modeldoor::is_controller(&h)) {
                return crate::modeldoor::set_hinge(world, id, at);
            }
            let (_, bx) = brushes_of(world, id);
            let (lo, hi) = bx.ok_or("у этой вещи нет блоков")?;
            let hs = hinges(lo, hi);
            let (p, axis) = *hs.get(at).ok_or("петли: 0..3")?;
            let mut h = world.resource::<Editor>().doc.head(id).ok_or("нет вещи")?;
            let f = flags(&h) & !(SF_ROT_X | SF_ROT_Y);
            h.set("origin", fmt3(p));
            h.set("spawnflags", (f | [0, SF_ROT_X, SF_ROT_Y][axis]).to_string());
            outputs::apply_heads(world, "Петли", vec![(id, h)], None)?;
            Ok(json!({"origin": p, "axis": axis}))
        }
        MechReq::Links { id } => {
            let ix = index(&world.resource::<Editor>().doc, 0);
            if !ix.info.contains_key(&id) {
                return Err(format!("нет вещи {id}"));
            }
            Ok(links_json(&ix, id))
        }
        MechReq::Owner { brush } => {
            let ed = world.resource::<Editor>();
            let id = ed.doc.solid_owner(brush).ok_or(format!("нет блока {brush}"))?.entity();
            let class = id.and_then(|id| ed.doc.head(id)).map(|h| h.class().to_string());
            Ok(json!({"id": id, "class": class}))
        }
        MechReq::Broken => {
            let ix = index(&world.resource::<Editor>().doc, 0);
            Ok(json!(ix.broken().iter().map(|(from, r)| json!({"from": from, "row": outputs::row_json(r)})).collect::<Vec<_>>()))
        }
        MechReq::Preview { id } => {
            let secs = preview_secs(world, id).ok_or("эта вещь не двигается")?;
            world.resource_mut::<Preview>().0 = Some((id, std::time::Instant::now(), secs));
            Ok(json!({"id": id, "seconds": secs * 2.0}))
        }
        MechReq::Pair { id } => crate::mechpair::make(world, None, Some(id), true),
        MechReq::PairKind { id, swing } => crate::mechpair::set_kind(world, id, swing),
        MechReq::Keys { sets } => {
            let mut heads = Vec::new();
            let ids: Vec<u64> = sets.iter().map(|s| s.0).collect();
            for (id, kv) in &sets {
                let mut h = world.resource::<Editor>().doc.head(*id).ok_or(format!("нет вещи {id}"))?;
                for (k, v) in kv {
                    // a number that is not one never reaches the file
                    if v.as_str().is_some_and(|t| ["nan", "inf", "-inf", "+inf", "infinity", "-infinity"].contains(&t.trim().to_ascii_lowercase().as_str())) {
                        return Err(format!("{k}: не число"));
                    }
                    match v {
                        Value::Null => h.remove(k),
                        Value::String(v) => h.set(k, v.clone()),
                        v => h.set(k, v.to_string()),
                    }
                }
                heads.push((*id, h));
            }
            outputs::apply_heads(world, "Ключи", heads, None)?;
            Ok(json!({"ids": ids}))
        }
        MechReq::Count { id, sources, all, n, act, reset, remove } => {
            let spec = (!remove).then(|| crate::mechcount::Spec { sources, all, n, act, reset });
            crate::mechcount::set(world, id, spec)
        }
        MechReq::Counts { id } => {
            let ix = index(&world.resource::<Editor>().doc, 0);
            Ok(json!(crate::mechcount::counts_for(&ix, id).iter().map(crate::mechcount::count_json).collect::<Vec<_>>()))
        }
        MechReq::Axis { id, axis } => crate::mechspin::set_axis(world, id, crate::mechspin::axis_of(&axis).ok_or("axis: x, y, z")?),
        MechReq::ModelDoor { id, side } => crate::modeldoor::convert(world, id, side),
        MechReq::ModelDoorHinge { id, side } => crate::modeldoor::set_hinge(world, id, side),
        MechReq::Select { id, focus } => {
            if world.resource::<Editor>().doc.head(id).is_none() {
                return Err(format!("нет вещи {id}"));
            }
            select_entity(world, id);
            if focus {
                focus_on(world, id)?;
            }
            Ok(json!({"id": id}))
        }
    }
}

/// Selects a thing: a point entity, or the brushes of a brush entity.
pub fn select_entity(world: &mut World, id: u64) {
    let (point, door_solid) = {
        let doc = &world.resource::<Editor>().doc;
        (doc.is_point(id), crate::modeldoor::solid_of_model(doc, id))
    };
    if point {
        if let Some(sid) = door_solid {
            if world.contains_resource::<crate::brushes::Brushes>() {
                crate::brushes::select(world, vec![sid], false, Some(sid), None);
            } else if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
                bs.ids = [sid].into_iter().collect();
                bs.seed = Some(sid);
                bs.reach = None;
            }
        } else {
            world.resource_mut::<crate::brushes::BrushSel>().ids.clear();
        }
        world.resource_mut::<crate::editor::Selection>().ids = [id].into_iter().collect();
    } else {
        let (ids, _) = brushes_of(world, id);
        crate::brushes::select(world, ids, false, None, None);
    }
}

fn focus_on(world: &mut World, id: u64) -> Result<(), String> {
    if world.resource::<Editor>().doc.is_point(id) {
        return crate::actions::focus_ids(world, &[id]).map(|_| ());
    }
    let (_, bx) = brushes_of(world, id);
    let (lo, hi) = bx.ok_or("у этой вещи нет блоков")?;
    let a = Vec3::from_array(crate::scene::to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
    let b = Vec3::from_array(crate::scene::to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
    let c = (a + b) * 0.5;
    let r = ((a - b).length() * 0.5).max(64.0);
    let (cam, tf) = crate::actions::main_cam_pub(world).ok_or("no camera")?;
    let mut dir = tf.forward().as_vec3();
    if dir.y > -0.25 {
        dir = Vec3::new(dir.x, -0.35, dir.z).normalize();
    }
    let eye = c - dir * (r * 2.6);
    let mut tf2 = tf;
    let (pitch, yaw) = (-dir.y.asin().to_degrees(), (-dir.z).atan2(dir.x).to_degrees());
    world.resource_scope(|_, mut ctl: Mut<crate::CamCtl>| crate::place_camera(&mut tf2, &mut ctl, eye, pitch, yaw));
    world.entity_mut(cam).insert(tf2);
    Ok(())
}

fn make(world: &mut World, kind: &str, ids: Option<Vec<u64>>) -> ActionResult {
    let m = mech(kind).ok_or_else(|| format!("kind: {}", MECHS.iter().map(|m| m.key).collect::<Vec<_>>().join(", ")))?;
    if m.key == "double" {
        return crate::mechpair::make(world, ids, None, true);
    }
    let ids: Vec<u64> = ids.unwrap_or_else(|| world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect());
    if ids.is_empty() {
        return Err("Сначала выберите блок".into());
    }
    let (lo, hi) = {
        let b = world.resource::<crate::brushes::Brushes>();
        let mut bx: Option<([f64; 3], [f64; 3])> = None;
        for s in &ids {
            let i = b.info.get(s).ok_or_else(|| format!("нет блока {s}"))?;
            if i.geo.disp {
                return Err("Рельеф не может стать механизмом".into());
            }
            bx = Some(match bx {
                None => (i.geo.lo, i.geo.hi),
                Some((lo, hi)) => ([0, 1, 2].map(|k| lo[k].min(i.geo.lo[k])), [0, 1, 2].map(|k| hi[k].max(i.geo.hi[k]))),
            });
        }
        bx.ok_or("нет блоков")?
    };
    let lift = (m.key == "lift").then(|| {
        let skip: HashSet<u64> = ids.iter().copied().collect();
        lift_plan(world.resource::<crate::brushes::Brushes>(), lo, hi, &skip)
    });
    if lift.as_ref().is_some_and(|p| p.travel < 8.0) {
        // a wall standing on a plinth is the usual case: the platform cannot rise through what stands on it
        let skip: HashSet<u64> = ids.iter().copied().collect();
        let loaded = world.resource::<crate::brushes::Brushes>().info.iter().any(|(id, i)| {
            !skip.contains(id) && !i.geo.disp && !i.geo.trigger && !i.geo.clip && (i.geo.lo[2] - hi[2]).abs() < 0.5 && i.geo.lo[0] < hi[0] - 0.5 && i.geo.hi[0] > lo[0] + 0.5 && i.geo.lo[1] < hi[1] - 0.5 && i.geo.hi[1] > lo[1] + 0.5
        });
        return Err(if loaded {
            "Лифт не сделать: на этом блоке стоит другой (стена или пол), площадка не поднимется сквозь него. Для лифта нужна отдельная плита, над которой пусто".into()
        } else {
            format!("Лифту здесь некуда ехать: над площадкой нужно хотя бы {} м до потолка", crate::opt::lod::metres(8.0 + HEADROOM))
        });
    }
    let post_mat = world.get_resource::<crate::ui::UiState>().map(|u| u.block_material.clone()).unwrap_or_else(|| "metal/metalwall001a".into());
    if lift.is_some() && !crate::brushes::ensure_material(world, &post_mat) {
        return Err(format!("нет материала {post_mat}"));
    }
    // a brush changes entity by leaving its old place and coming back under a new id in the new one
    let mut solids = Vec::new();
    let mut olds = HashSet::new();
    let mut moved = Vec::new();
    let mut buttons = Vec::new();
    let eid;
    {
        let mut ed = world.resource_mut::<Editor>();
        eid = ed.doc.alloc_id();
        let mut kv = new_keys(m.key, lo, hi);
        if let Some(p) = &lift {
            // named, and a button at each stop that sends it to the other one
            let mut names = Names::of(&ed.doc);
            // the buttons of a lift renamed since keep their names: a new lift takes a number none of them has
            let plain = (1..)
                .map(|n| format!("Лифт {n}"))
                .find(|p| [p.clone(), format!("{p}: кнопка внизу"), format!("{p}: кнопка наверху")].iter().all(|c| !names.shown.contains(c)))
                .unwrap();
            let target = names.unique(&translit(&plain));
            for (k, v) in kv.iter_mut() {
                if k == "lip" {
                    *v = fmt_num((slide_span(lo, hi, [0.0, 0.0, 1.0]) - p.travel) as f32);
                }
            }
            kv.push(("targetname".into(), target.clone()));
            kv.push((NAME_KEY.into(), plain.clone()));
            let (nl, sep) = (ed.doc.line_break(), ed.doc.output_sep());
            for ((a, b), at) in [(p.bottom, "внизу"), (p.top, "наверху")] {
                let bplain = format!("{plain}: кнопка {at}");
                let mut bkv = new_keys("button", a, b);
                bkv.push(("targetname".into(), names.unique(&translit(&bplain))));
                bkv.push((NAME_KEY.into(), bplain));
                let conn = outputs::block(&[Output { sep, ..Output::new("OnPressed", &target, "Toggle") }], nl);
                let bid = ed.doc.alloc_id();
                buttons.push(bid);
                let text = crate::brushedit::box_solid(a, b, &post_mat, || ed.doc.alloc_id());
                let sid = crate::brushedit::key_id(&text).unwrap_or_else(|| ed.doc.alloc_id());
                solids.push((sid, Some(text), SolidOwner::New { id: bid, kv: bkv, conn }));
            }
        }
        if m.key == "break" {
            let textures: Vec<String> = ids
                .iter()
                .filter_map(|id| ed.doc.solid(*id))
                .flat_map(|t| crate::brushedit::side_kvs(t).into_iter().filter_map(|kv| kv.into_iter().find(|(k, _)| k == "material").map(|(_, v)| v.to_ascii_lowercase())))
                .filter(|m| !m.starts_with("tools/"))
                .collect();
            let code = guess_break(&textures);
            for (k, v) in kv.iter_mut() {
                match k.as_str() {
                    "material" => *v = code.to_string(),
                    "health" => *v = fmt_num(strength_of(code) as f32),
                    _ => {}
                }
            }
        }
        let owner = SolidOwner::New { id: eid, kv, conn: String::new() };
        for id in &ids {
            let (Some(text), Some(old)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
            let nid = ed.doc.alloc_id();
            let text = crate::reshape::with_new_ids(&text, nid, || ed.doc.alloc_id());
            olds.extend(old.entity());
            solids.push((*id, None, old));
            solids.push((nid, Some(text), owner.clone()));
            moved.push(nid);
        }
    }
    let (moved, _) = crate::brushes::apply_hand_edit(world, m.label, solids, &moved)?;
    crate::rope::rehang(world, &olds, Some(eid));
    crate::brushes::select(world, moved.clone(), false, None, None);
    Ok(json!({"id": eid, "class": m.class, "brushes": moved, "buttons": buttons, "travel": lift.map(|p| p.travel)}))
}

/// A new block between `a` and `b` made a mechanism of `kind` at once: what the catalogue puts by a click.
fn make_new(world: &mut World, kind: &str, a: [f64; 3], b: [f64; 3]) -> ActionResult {
    let m = mech(kind).ok_or_else(|| format!("kind: {}", MECHS.iter().map(|m| m.key).collect::<Vec<_>>().join(", ")))?;
    // these need blocks around them (stops, a frame, a second leaf): made from blocks in their card
    if matches!(m.key, "lift" | "double" | "bridge" | "turn") {
        return Err(format!("{} делается из готовых блоков: выберите блок, в карточке — «Механизм»", m.label));
    }
    if (0..3).any(|k| (a[k] - b[k]).abs() < 4.0) {
        return Err("Блок механизма: каждая сторона хотя бы 4 единицы".into());
    }
    let lo = [0, 1, 2].map(|k| a[k].min(b[k]));
    let hi = [0, 1, 2].map(|k| a[k].max(b[k]));
    let mat = world.get_resource::<crate::ui::UiState>().map(|u| u.block_material.clone()).unwrap_or_else(|| "metal/metalwall001a".into());
    if !crate::brushes::ensure_material(world, &mat) {
        return Err(format!("нет материала {mat}"));
    }
    let (sid, text, owner, eid) = {
        let mut ed = world.resource_mut::<Editor>();
        let text = crate::brushedit::box_solid(lo, hi, &mat, || ed.doc.alloc_id());
        let sid = crate::brushedit::key_id(&text).ok_or("mechanism: no id")?;
        let eid = ed.doc.alloc_id();
        let mut kv = new_keys(m.key, lo, hi);
        if m.key == "break" {
            let code = guess_break(&[mat.to_ascii_lowercase()]);
            for (k, v) in kv.iter_mut() {
                match k.as_str() {
                    "material" => *v = code.to_string(),
                    "health" => *v = fmt_num(strength_of(code) as f32),
                    _ => {}
                }
            }
        }
        (sid, text, SolidOwner::New { id: eid, kv, conn: String::new() }, eid)
    };
    crate::editor::apply_mixed(world, m.label, Vec::new(), vec![(sid, Some(text), owner)])?;
    crate::brushes::select(world, vec![sid], false, Some(sid), None);
    Ok(json!({"id": eid, "class": m.class, "brushes": [sid]}))
}

fn zone(world: &mut World, a: [f64; 3], b: [f64; 3], once: bool) -> ActionResult {
    if (0..3).any(|k| (a[k] - b[k]).abs() < 8.0) {
        return Err("Зона: каждая сторона хотя бы 8 единиц".into());
    }
    if !crate::brushes::ensure_material(world, TRIGGER_MATERIAL) {
        return Err(format!("нет материала {TRIGGER_MATERIAL}"));
    }
    let (sid, text, owner, eid) = {
        let mut ed = world.resource_mut::<Editor>();
        let text = crate::brushedit::box_solid(a, b, TRIGGER_MATERIAL, || ed.doc.alloc_id());
        let sid = crate::brushedit::key_id(&text).ok_or("zone: no id")?;
        let eid = ed.doc.alloc_id();
        let mut kv: Vec<(String, String)> = vec![("classname".into(), if once { "trigger_once" } else { "trigger_multiple" }.into())];
        kv.push(("spawnflags".into(), SF_TRIGGER_CLIENTS.to_string()));
        kv.push(("StartDisabled".into(), "0".into()));
        if !once {
            kv.push(("wait".into(), "1".into()));
        }
        (sid, text, SolidOwner::New { id: eid, kv, conn: String::new() }, eid)
    };
    crate::editor::apply_mixed(world, "Зона", Vec::new(), vec![(sid, Some(text), owner)])?;
    crate::brushes::select(world, vec![sid], false, Some(sid), None);
    Ok(json!({"id": eid, "brush": sid}))
}

// ------------------------------------------------------------------------------------------ the motion shown

/// The mechanism whose motion plays in the view: id, start, seconds one way.
#[derive(Resource, Default)]
pub struct Preview(pub Option<(u64, std::time::Instant, f32)>);

fn preview_secs(world: &World, id: u64) -> Option<f32> {
    let doc = &world.resource::<Editor>().doc;
    let h = doc.head(id)?;
    if let Some(ctrl_id) = crate::modeldoor::controller_of(doc, id).or_else(|| crate::modeldoor::is_controller(&h).then_some(id)) {
        let ch = doc.head(ctrl_id)?;
        let speed = num(&ch, "speed", 100.0).max(1.0);
        let len = num(&ch, "distance", 90.0).abs();
        return Some(((len / speed) as f32).clamp(0.4, 4.0));
    }
    if h.class().eq_ignore_ascii_case("func_breakable") {
        return Some(0.9);
    }
    // a spinning part turns for a few seconds at its own speed
    if crate::mechspin::is_spin(&h) {
        return Some(1.5);
    }
    let speed = num(&h, "speed", 100.0).max(1.0);
    let len = if h.class().eq_ignore_ascii_case("prop_door_rotating") {
        num(&h, "distance", 90.0).abs()
    } else {
        let (_, bx) = brushes_of(world, id);
        let (lo, hi) = bx?;
        match motion(&h, lo, hi)? {
            Motion::Slide(v) => (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(),
            Motion::Turn(_, _, deg) => deg.abs(),
        }
    };
    Some(((len / speed) as f32).clamp(0.4, 4.0))
}

/// How far along its way a previewed mechanism is (0 closed, 1 open), or none when nothing plays.
pub fn preview_phase(p: &Preview) -> Option<(u64, f32)> {
    let (id, at, secs) = p.0?;
    let t = at.elapsed().as_secs_f32() / secs;
    // there, a short rest, and back
    let x = if t < 1.0 {
        t
    } else if t < 1.4 {
        1.0
    } else if t < 2.4 {
        2.4 - t
    } else {
        return None;
    };
    let s = x * x * (3.0 - 2.0 * x);
    Some((id, s))
}

/// Source point `p` turned about `hinge` on `axis` by `deg`.
pub fn turn(p: [f64; 3], hinge: [f64; 3], axis: usize, deg: f64) -> [f64; 3] {
    let (s, c) = deg.to_radians().sin_cos();
    let d = [p[0] - hinge[0], p[1] - hinge[1], p[2] - hinge[2]];
    let r = match axis {
        // yaw: counter-clockwise seen from above
        0 => [d[0] * c - d[1] * s, d[0] * s + d[1] * c, d[2]],
        1 => [d[0], d[1] * c - d[2] * s, d[1] * s + d[2] * c],
        _ => [d[0] * c + d[2] * s, d[1], -d[0] * s + d[2] * c],
    };
    [hinge[0] + r[0], hinge[1] + r[1], hinge[2] + r[2]]
}

// ------------------------------------------------------------------------------------------ drawing

/// What is drawn for the selected thing, worked out when the map or the selection changes.
#[derive(Resource, Default)]
pub struct Lines {
    key: Option<(u64, Option<u64>, Option<std::time::Instant>, u64)>,
    /// Names and links, kept while only places change: a thing dragged with its links shown.
    ix: Option<Index>,
    /// The brushes' revision this was worked out on, and whether one more pass is owed once their boxes
    /// catch up: they are rebuilt a frame after the document changes. Not part of the key: a sculpt dab
    /// bumps it every frame.
    brev: u64,
    settle: bool,
    /// Source → target of each link of the selected thing, and of those aimed at it.
    links: Vec<(Vec3, Vec3)>,
    /// Hinge of a swinging door: its two ends; the other leaf's of a pair.
    hinge: Option<(Vec3, Vec3)>,
    hinge2: Option<(Vec3, Vec3)>,
    /// Where a sliding part goes: from its middle.
    arrow: Option<(Vec3, Vec3)>,
    /// The selected thing's middle, for the line to the target being chosen.
    from: Option<Vec3>,
    /// Boxes that play the motion, and how: one per brush (or the door model).
    ghosts: Vec<([f64; 3], [f64; 3])>,
    ghost_motion: Option<Motion>,
    /// The ghost is a prop door's model box: it stands at the door's origin, turned by its yaw.
    prop: bool,
    ghost_yaw: f64,
    /// Oriented local-to-world transform for a converted model door's collision/leaf prism.
    ghost_xf: Option<crate::brushedit::Rigid>,
    /// The ghosts break apart instead of moving, coloured by what they are made of.
    burst: Option<Color>,
    /// The other leaf of a pair plays its own motion beside the first.
    ghosts2: Vec<([f64; 3], [f64; 3])>,
    ghost_motion2: Option<Motion>,
    /// A spinning part: about this point and axis, degrees per second.
    spin: Option<([f64; 3], usize, f64)>,
    /// Rings to pick the axis of a spinning or turning part: middle, radius, the axis it has.
    pub rings: Option<(u64, [f64; 3], f64, usize)>,
    /// The selected mechanism's way, its end dragged in the view.
    pub end: Option<End>,
    /// Its blocks, drawn where the way ends.
    end_boxes: Vec<([f64; 3], [f64; 3])>,
}

/// Where a selected sliding or turning mechanism ends up, and how a drag of that end becomes its keys.
#[derive(Clone, Copy, Debug)]
pub struct End {
    pub id: u64,
    /// The point of its blocks the grip is on: the middle of a turning one; a front top corner of a sliding one,
    /// off to the side of the bar over the selection.
    pub c: [f64; 3],
    pub kind: EndKind,
}

#[derive(Clone, Copy, Debug)]
pub enum EndKind {
    /// Along `dir` by `now` units, back against it when negative; a func_door writes the way as a lip, `span`
    /// less it.
    Slide { dir: [f64; 3], now: f64, door: Option<f64>, lift: bool },
    /// About `o` on `axis` by `now` degrees, with the sign of its turn.
    Turn { o: [f64; 3], axis: usize, now: f64 },
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit3(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = dot3(a, a).sqrt();
    (l > 1e-9).then(|| a.map(|c| c / l))
}

impl End {
    pub fn now(&self) -> f64 {
        match self.kind {
            EndKind::Slide { now, .. } | EndKind::Turn { now, .. } => now,
        }
    }

    /// A point of the mechanism moved `v` along its way.
    pub fn moved(&self, p: [f64; 3], v: f64) -> [f64; 3] {
        match self.kind {
            EndKind::Slide { dir, .. } => [0, 1, 2].map(|k| p[k] + dir[k] * v),
            EndKind::Turn { o, axis, .. } => turn(p, o, axis, v),
        }
    }

    /// The way under a Source ray: the nearest point of the slide line, or the angle on the turn's plane;
    /// on the grid (8 units, 5°) unless `free`.
    pub fn value_at(&self, ro: [f64; 3], rd: [f64; 3], free: bool) -> Option<f64> {
        match self.kind {
            EndKind::Slide { dir, lift, .. } => {
                let w = [0, 1, 2].map(|k| self.c[k] - ro[k]);
                let (b, cc, dd, e) = (dot3(dir, rd), dot3(rd, rd), dot3(dir, w), dot3(rd, w));
                let den = cc - b * b;
                if den.abs() < 1e-9 {
                    return None;
                }
                let s = (b * e - cc * dd) / den;
                // the nearest point of the line behind the eye: the pointer is past the line's horizon
                if (e + b * s) / cc <= 0.0 {
                    return None;
                }
                let s = s.round();
                if lift {
                    return Some(s.max(8.0));
                }
                // a way back against movedir is a way too; none at all is not
                Some(if s.abs() < 1.0 { 1.0f64.copysign(s) } else { s })
            }
            EndKind::Turn { o, axis, .. } => {
                let ax = match axis {
                    0 => [0.0, 0.0, 1.0],
                    1 => [1.0, 0.0, 0.0],
                    _ => [0.0, 1.0, 0.0],
                };
                let den = dot3(rd, ax);
                if den.abs() < 1e-6 {
                    return None;
                }
                // on the plane the grip turns in, through the grip's point, not the hinge's
                let t = dot3([0, 1, 2].map(|k| self.c[k] - ro[k]), ax) / den;
                if t <= 0.0 {
                    return None;
                }
                let q = [0, 1, 2].map(|k| ro[k] + rd[k] * t - o[k]);
                let q = [0, 1, 2].map(|k| q[k] - ax[k] * dot3(q, ax));
                let arm = [0, 1, 2].map(|k| self.c[k] - o[k]);
                let arm = [0, 1, 2].map(|k| arm[k] - ax[k] * dot3(arm, ax));
                let e1 = unit3(arm)?;
                let e2 = unit3([0, 1, 2].map(|k| turn([o[0] + e1[0], o[1] + e1[1], o[2] + e1[2]], o, axis, 90.0)[k] - o[k]))?;
                let a = dot3(q, e2).atan2(dot3(q, e1)).to_degrees();
                let step = if free { 1.0 } else { 5.0 };
                let a = (a / step).round() * step;
                Some(if a.abs() < step { step.copysign(a) } else { a })
            }
        }
    }

    /// The keys that make the way `v`.
    pub fn keys(&self, h: &Head, v: f64) -> Vec<(&'static str, String)> {
        match self.kind {
            EndKind::Slide { door: Some(span), lift: true, .. } => vec![("lip", fmt_num((span - v.max(8.0)) as f32))],
            // the engine takes a way of 0 or less as none: against movedir is movedir turned round
            EndKind::Slide { dir, door, .. } if v < 0.0 => {
                let back = fmt3(angles_of(dir.map(|c| -c)));
                match door {
                    Some(span) => vec![("movedir", back), ("lip", fmt_num((span + v) as f32))],
                    None => vec![("movedir", back), ("movedistance", fmt_num(-v as f32))],
                }
            }
            EndKind::Slide { door: Some(span), .. } => vec![("lip", fmt_num((span - v) as f32))],
            EndKind::Slide { door: None, .. } => vec![("movedistance", fmt_num(v as f32))],
            EndKind::Turn { .. } => {
                let f = flags(h);
                let f = if v < 0.0 { f | SF_ROT_REVERSE } else { f & !SF_ROT_REVERSE };
                vec![("distance", fmt_num(v.abs() as f32)), ("spawnflags", f.to_string())]
            }
        }
    }
}

/// The eight pieces a box breaks into, flown `s` (0..1) of the way out from `c` and fallen, no lower than `floor`.
fn pieces(lo: [f64; 3], hi: [f64; 3], c: [f64; 3], s: f64, floor: f64) -> Vec<([f64; 3], [f64; 3])> {
    let mid = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    (0..8)
        .map(|i| {
            let (a, b) = ([0, 1, 2].map(|k| if i >> k & 1 == 1 { mid[k] } else { lo[k] }), [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { mid[k] }));
            let pc = [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0);
            let away = [0, 1, 2].map(|k| (pc[k] - c[k]) * 0.8 * s);
            let fall = -96.0 * s * s;
            // shrunk a little, so the pieces read as pieces from the start
            let shrink = [0, 1, 2].map(|k| (b[k] - a[k]) * 0.08);
            let off = [away[0], away[1], (away[2] + fall).max(floor - a[2] - shrink[2])];
            ([0, 1, 2].map(|k| a[k] + shrink[k] + off[k]), [0, 1, 2].map(|k| b[k] - shrink[k] + off[k]))
        })
        .collect()
}

fn bevy(p: [f64; 3]) -> Vec3 {
    Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))
}

/// The middle of a thing: a point entity's origin, a brush entity's box.
fn middle(world: &World, id: u64) -> Option<[f64; 3]> {
    let ed = world.resource::<Editor>();
    if ed.doc.is_point(id) {
        let o = ed.doc.get(id)?.vec3("origin")?;
        return Some([o[0] as f64, o[1] as f64, o[2] as f64]);
    }
    let (_, bx) = brushes_of(world, id);
    bx.map(|(lo, hi)| [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0))
}

/// Above this many zones a map shows them only in «Игровое».
const ZONES_SHOWN: usize = 40;

/// The zones of the map with their box and kind, for their marks in the view; whether there are too many.
fn zones_seen(world: &mut World) {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return };
    let rev = (world.resource::<Editor>().revision, b.rev);
    if world.get_resource::<crate::ui::UiState>().is_none_or(|u| u.mech.zones_rev == Some(rev)) {
        return;
    }
    let mut boxes: HashMap<u64, ([f64; 3], [f64; 3])> = HashMap::new();
    for i in b.info.values() {
        if !i.geo.trigger {
            continue;
        }
        let Some(e) = i.owner.entity() else { continue };
        let bx = boxes.entry(e).or_insert((i.geo.lo, i.geo.hi));
        for k in 0..3 {
            bx.0[k] = bx.0[k].min(i.geo.lo[k]);
            bx.1[k] = bx.1[k].max(i.geo.hi[k]);
        }
    }
    let doc = &world.resource::<Editor>().doc;
    let mut zones: Vec<(u64, [f64; 3], [f64; 3], crate::mechzone::ZoneKind)> = boxes
        .into_iter()
        .filter_map(|(id, (lo, hi))| Some((id, lo, hi, crate::mechzone::ZoneKind::of(doc.head(id)?.class())?)))
        .collect();
    zones.sort_by_key(|z| z.0);
    let many = zones.len() > ZONES_SHOWN;
    if world.resource::<crate::editor::ViewState>().many_zones != many {
        world.resource_mut::<crate::editor::ViewState>().many_zones = many;
    }
    let mut u = world.resource_mut::<crate::ui::UiState>();
    u.mech.zones = zones;
    u.mech.zones_rev = Some(rev);
}

fn prepare(world: &mut World) {
    if world.get_resource::<Editor>().is_none() {
        return;
    }
    let off = world.get_resource::<crate::editor::ViewState>().is_some_and(|v| v.layers_off.contains(&crate::layers::Layer::Helpers));
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        if u.mech.helpers_off != off {
            u.mech.helpers_off = off;
        }
    }
    zones_seen(world);
    let sel = selected_entity(world);
    // the motion shown belongs to the selected mechanism: another pick stops it
    if world.resource::<Preview>().0.is_some_and(|p| Some(p.0) != sel) {
        world.resource_mut::<Preview>().0 = None;
    }
    let pv = world.resource::<Preview>().0.map(|p| p.1);
    // the things picked for «По счёту» so far are drawn tied to the thing
    let picked: Vec<u64> = world.get_resource::<crate::ui::UiState>().and_then(|u| u.mech.count_pick.as_ref().map(|c| c.2.clone())).unwrap_or_default();
    let pick_key = picked.iter().fold(picked.len() as u64, |a, x| a.wrapping_mul(1_000_003).wrapping_add(*x));
    let key = Some((world.resource::<Editor>().doc.heads_rev(), sel, pv, pick_key));
    let brev = world.get_resource::<crate::brushes::Brushes>().map_or(0, |b| b.rev);
    let (same, owed) = {
        let l = world.resource::<Lines>();
        (l.key == key, l.settle && l.brev != brev)
    };
    if same && !owed {
        return;
    }
    let mut kept = world.resource_mut::<Lines>().ix.take();
    let mut l = Lines { key, brev, settle: !same, ..Default::default() };
    if let Some(id) = sel {
        l.from = middle(world, id).map(bevy);
        let links_rev = world.resource::<Editor>().doc.links_rev();
        if kept.as_ref().is_none_or(|ix| ix.rev != links_rev) {
            kept = Some(index(&world.resource::<Editor>().doc, links_rev));
        }
        let ix = kept.as_ref().unwrap();
        // a counter stands between its presses and what it opens: the lines go past it
        let past = |t: u64| {
            let v = crate::mechcount::counter_target(ix, t);
            if v.is_empty() { vec![t] } else { v }
        };
        let md_ctrl = crate::modeldoor::controller_of(&world.resource::<Editor>().doc, id);
        let mut pairs: Vec<(u64, u64)> = ix.links(id).iter().flat_map(|k| k.targets.iter().flat_map(|t| past(*t)).map(move |t| (id, t))).collect();
        for (f, _) in ix.incoming(id) {
            if crate::mechcount::counter_target(ix, f).is_empty() {
                pairs.push((f, id));
            }
        }
        for c in crate::mechcount::counts_for(ix, id) {
            pairs.extend(c.sources.iter().map(|s| (s.0, id)));
        }
        if let Some(cid) = md_ctrl {
            pairs.extend(ix.links(cid).iter().flat_map(|k| k.targets.iter().flat_map(|t| past(*t)).map(move |t| (cid, t))));
            for (f, _) in ix.incoming(cid) {
                if crate::mechcount::counter_target(ix, f).is_empty() {
                    pairs.push((f, cid));
                }
            }
            for c in crate::mechcount::counts_for(ix, cid) {
                pairs.extend(c.sources.iter().map(|s| (s.0, cid)));
            }
        }
        pairs.extend(picked.iter().map(|s| (*s, id)));
        pairs.sort_unstable();
        pairs.dedup();
        let partner = crate::mechpair::pair_of(ix, id);
        let spin_axis = |h: &Head, lo: [f64; 3], hi: [f64; 3]| (crate::mechspin::is_spin(h) || crate::mechspin::is_turn(h, Some((lo, hi)))).then(|| crate::mechspin::rings_of(h, lo, hi));
        for (a, b) in pairs {
            if let (Some(p), Some(q)) = (middle(world, a), middle(world, b)) {
                l.links.push((bevy(p), bevy(q)));
            }
        }
        if let (Some(h), (bids, Some((lo, hi)))) = (world.resource::<Editor>().doc.head(id), brushes_of(world, id)) {
            let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
            let class = h.class().to_ascii_lowercase();
            let end = match motion(&h, lo, hi) {
                Some(Motion::Slide(v)) if class != "func_button" => {
                    let dir = dir_of(num3(&h, "movedir"));
                    let now = dot3(v, dir);
                    let door = (class == "func_door").then(|| slide_span(lo, hi, dir));
                    Some(EndKind::Slide { dir, now, door, lift: mech_kind(&h) == "lift" })
                }
                Some(Motion::Turn(o, axis, deg)) => Some(EndKind::Turn { o, axis, now: deg }),
                _ => None,
            };
            let corner = [hi[0], lo[1], hi[2]];
            let grip = |kind: &EndKind| match kind {
                EndKind::Slide { .. } => corner,
                EndKind::Turn { o, axis, .. } => {
                    // the middle when it is off the hinge line, else the farthest corner
                    let off = |p: [f64; 3]| (0..3).filter(|k| *k != [2, 0, 1][*axis]).map(|k| (p[k] - o[k]).powi(2)).sum::<f64>();
                    if off(c) > 16.0 {
                        c
                    } else {
                        (0..8).map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] })).max_by(|a, b| off(*a).total_cmp(&off(*b))).unwrap_or(c)
                    }
                }
            };
            // a leaf of a pair is set from the pair's card for both: no grip that moves one
            l.end = end.filter(|_| partner.is_none() && !crate::modeldoor::is_controller(&h)).map(|kind| End { id, c: grip(&kind), kind });
            if let Some((c, r)) = spin_axis(&h, lo, hi) {
                l.rings = Some((id, c, r, crate::mechspin::axis(&h)));
            }
            if l.end.is_some() {
                let b = world.resource::<crate::brushes::Brushes>();
                l.end_boxes = bids.iter().filter_map(|s| b.info.get(s)).map(|i| (i.geo.lo, i.geo.hi)).collect();
            }
            match motion(&h, lo, hi) {
                Some(Motion::Turn(o, axis, _)) => {
                    let (a, b) = match axis {
                        0 => ([o[0], o[1], lo[2]], [o[0], o[1], hi[2]]),
                        1 => ([lo[0], o[1], o[2]], [hi[0], o[1], o[2]]),
                        _ => ([o[0], lo[1], o[2]], [o[0], hi[1], o[2]]),
                    };
                    l.hinge = Some((bevy(a), bevy(b)));
                    // the other leaf's hinge: the pair is seen from both sides of its opening
                    if let (Some(p), Some(ph)) = (partner, partner.and_then(|p| world.resource::<Editor>().doc.head(p))) {
                        if let (_, Some((plo, phi))) = brushes_of(world, p) {
                            if let Some(Motion::Turn(o, axis, _)) = motion(&ph, plo, phi) {
                                let (a, b) = match axis {
                                    0 => ([o[0], o[1], plo[2]], [o[0], o[1], phi[2]]),
                                    1 => ([plo[0], o[1], o[2]], [phi[0], o[1], o[2]]),
                                    _ => ([o[0], plo[1], o[2]], [o[0], phi[1], o[2]]),
                                };
                                l.hinge2 = Some((bevy(a), bevy(b)));
                            }
                        }
                    }
                }
                Some(Motion::Slide(v)) => {
                    let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
                    l.arrow = Some((bevy(c), bevy([c[0] + v[0], c[1] + v[1], c[2] + v[2]])));
                }
                None => {}
            }
        }
        if l.hinge.is_none() {
            let md_hinge = {
                let doc = &world.resource::<Editor>().doc;
                let lib = world.get_resource::<crate::assets::Lib>();
                crate::modeldoor::pair_geo(doc, id, |m| lib.and_then(|l| l.models.get(m)).map(|r| r.info.clone())).and_then(|(cid, _, geo)| {
                    let ch = doc.head(cid)?;
                    let o = num3(&ch, "origin");
                    Some((bevy([o[0], o[1], geo.z_span[0]]), bevy([o[0], o[1], geo.z_span[1]])))
                })
            };
            l.hinge = md_hinge;
        }
    }
    if let Some((pid, _, _)) = world.resource::<Preview>().0 {
        let md_preview = {
            let doc = &world.resource::<Editor>().doc;
            let lib = world.get_resource::<crate::assets::Lib>();
            crate::modeldoor::pair_geo(doc, pid, |m| lib.and_then(|l| l.models.get(m)).map(|r| r.info.clone())).and_then(|(cid, _, geo)| {
                let ch = doc.head(cid)?;
                let o = num3(&ch, "origin");
                let deg = num(&ch, "distance", 90.0) * if flags(&ch) & SF_ROT_REVERSE != 0 { -1.0 } else { 1.0 };
                Some((geo, o, deg))
            })
        };
        let h = world.resource::<Editor>().doc.head(pid);
        if let Some((geo, o, deg)) = md_preview {
            l.ghosts.push((geo.local_lo, geo.local_hi));
            l.ghost_xf = Some(geo.xf);
            l.ghost_motion = Some(Motion::Turn(o, 0, deg));
        } else if let Some(h) = h {
            if h.class().eq_ignore_ascii_case("prop_door_rotating") {
                let model = h.get("model").unwrap_or(crate::build::leaf::DOOR_MODEL).to_string();
                let bx = world.get_resource::<crate::assets::Lib>().and_then(|lib| crate::build::leaf::model_box(&lib.vfs, &model));
                if let Some((lo, hi)) = bx {
                    let o = num3(&h, "origin");
                    let yaw = num3(&h, "angles")[1];
                    let deg = num(&h, "distance", 90.0) * if num(&h, "opendir", 0.0) as i32 == 2 { -1.0 } else { 1.0 };
                    l.ghosts.push((lo, hi));
                    l.ghost_yaw = yaw;
                    l.prop = true;
                    l.ghost_motion = Some(Motion::Turn(o, 0, deg));
                }
            } else if h.class().eq_ignore_ascii_case("func_breakable") {
                let (ids, _) = brushes_of(world, pid);
                let b = world.resource::<crate::brushes::Brushes>();
                l.ghosts = ids.iter().filter_map(|s| b.info.get(s)).map(|i| (i.geo.lo, i.geo.hi)).collect();
                l.burst = Some(match num(&h, "material", 1.0) as i32 {
                    0 => Color::srgba(0.6, 0.9, 1.0, 0.95),
                    1 => Color::srgba(0.85, 0.6, 0.3, 0.95),
                    2 => Color::srgba(0.75, 0.78, 0.82, 0.95),
                    _ => Color::srgba(0.8, 0.78, 0.72, 0.95),
                });
            } else if crate::mechspin::is_spin(&h) {
                let (ids, bx) = brushes_of(world, pid);
                if let Some((lo, hi)) = bx {
                    let (c, _) = crate::mechspin::rings_of(&h, lo, hi);
                    l.spin = Some((c, crate::mechspin::axis(&h), crate::mechspin::deg_per_s(&h)));
                    let b = world.resource::<crate::brushes::Brushes>();
                    l.ghosts = ids.iter().filter_map(|s| b.info.get(s)).map(|i| (i.geo.lo, i.geo.hi)).collect();
                }
            } else {
                let (ids, bx) = brushes_of(world, pid);
                if let Some((lo, hi)) = bx {
                    l.ghost_motion = motion(&h, lo, hi);
                    let b = world.resource::<crate::brushes::Brushes>();
                    l.ghosts = ids.iter().filter_map(|s| b.info.get(s)).map(|i| (i.geo.lo, i.geo.hi)).collect();
                }
                // both leaves of a pair open together
                let other = {
                    let doc = &world.resource::<Editor>().doc;
                    crate::mechpair::leaves(doc, pid).map(|p| if p[0] == pid { p[1] } else { p[0] })
                };
                if let Some(o) = other {
                    if let (Some(oh), (oids, Some((olo, ohi)))) = (world.resource::<Editor>().doc.head(o), brushes_of(world, o)) {
                        l.ghost_motion2 = motion(&oh, olo, ohi);
                        let b = world.resource::<crate::brushes::Brushes>();
                        l.ghosts2 = oids.iter().filter_map(|s| b.info.get(s)).map(|i| (i.geo.lo, i.geo.hi)).collect();
                    }
                }
            }
        }
    }
    l.ix = kept;
    world.insert_resource(l);
}

/// The 12 edges of a box after `f` moved its corners.
fn edges(g: &mut Gizmos<MechGizmos>, lo: [f64; 3], hi: [f64; 3], f: impl Fn([f64; 3]) -> [f64; 3], c: Color) {
    let p: Vec<Vec3> = (0..8).map(|i| bevy(f([0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] })))).collect();
    for i in 0..8usize {
        for k in 0..3 {
            let j = i | (1 << k);
            if j != i {
                g.line(p[i], p[j], c);
            }
        }
    }
}

fn draw(mut g: Gizmos<MechGizmos>, l: Res<Lines>, pv: Res<Preview>, u: Option<Res<crate::ui::UiState>>, ed: Option<Res<Editor>>) {
    let link = Color::srgba(0.886, 0.69, 0.36, 0.95);
    for (a, b) in &l.links {
        g.line(*a, *b, link);
        g.sphere(Isometry3d::from_translation(*b), 6.0, link);
    }
    for (a, b) in l.hinge.iter().chain(l.hinge2.iter()) {
        g.line(*a, *b, Color::srgb(0.95, 0.3, 0.25));
    }
    if let Some((a, b)) = l.arrow {
        g.arrow(a, b, Color::srgb(0.45, 0.85, 1.0));
    }
    // the line to what is under the pointer while the target is chosen
    if let (Some(u), Some(ed), Some(from)) = (u.as_ref(), ed, l.from) {
        if u.mech.pick.is_some() || u.mech.count_pick.is_some() {
            let to = u.mech.hover.and_then(|id| ed.doc.get(id).and_then(|e| e.vec3("origin")).map(|o| Vec3::from_array(crate::scene::to_bevy32(o))));
            if let Some(to) = to.or(u.hit.map(|h| h.0)) {
                g.line(from, to, Color::srgb(0.45, 0.85, 1.0));
            }
        }
    }
    let Some((_, s)) = preview_phase(&pv) else {
        // where the selected mechanism ends up, with a grip to drag that end: in the tools that drag it, not
        // while a link's target is being picked
        let active = u.as_ref().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Select | crate::ui::Tool::Move | crate::ui::Tool::Rotate) && u.mech.pick.is_none());
        // the axis rings: red about X, green about Y, blue about up, the one it turns about bright and doubled
        if let Some((_, c, r, now)) = l.rings.filter(|_| active) {
            for a in 0..3 {
                let base = [Color::srgb(0.35, 0.55, 1.0), Color::srgb(0.95, 0.3, 0.25), Color::srgb(0.35, 0.85, 0.35)][a];
                let col = if a == now { base } else { base.with_alpha(0.35) };
                let pts: Vec<Vec3> = crate::mechspin::ring(c, r, a, 64).into_iter().map(bevy).collect();
                g.linestrip(pts, col);
                if a == now {
                    g.linestrip(crate::mechspin::ring(c, r + 2.5, a, 64).into_iter().map(bevy), col);
                }
            }
        }
        if let Some(e) = l.end.as_ref().filter(|_| active) {
            let v = u.as_ref().and_then(|u| u.mech.end_drag).filter(|d| d.0 == e.id).map_or(e.now(), |d| d.1);
            let c = Color::srgba(0.45, 0.85, 1.0, 0.55);
            for (lo, hi) in &l.end_boxes {
                edges(&mut g, *lo, *hi, |p| e.moved(p, v), c);
            }
            let grip = bevy(e.moved(e.c, v));
            g.line(bevy(e.c), grip, c);
            g.sphere(Isometry3d::from_translation(grip), 7.0, Color::srgb(0.45, 0.85, 1.0));
        }
        return;
    };
    if let Some(c) = l.burst {
        let all = l.ghosts.iter().fold(None, |acc: Option<([f64; 3], [f64; 3])>, (lo, hi)| {
            Some(match acc {
                None => (*lo, *hi),
                Some((a, b)) => ([0, 1, 2].map(|k| a[k].min(lo[k])), [0, 1, 2].map(|k| b[k].max(hi[k]))),
            })
        });
        let Some((alo, ahi)) = all else { return };
        let centre = [0, 1, 2].map(|k| (alo[k] + ahi[k]) / 2.0);
        for (lo, hi) in &l.ghosts {
            for (a, b) in pieces(*lo, *hi, centre, s as f64, alo[2]) {
                edges(&mut g, a, b, |p| p, c);
            }
        }
        return;
    }
    let ghost = Color::srgba(0.45, 0.85, 1.0, 0.9);
    if let (Some((o, axis, dps)), Some((_, at, _))) = (l.spin, pv.0) {
        let deg = at.elapsed().as_secs_f64() * dps;
        for (lo, hi) in &l.ghosts {
            edges(&mut g, *lo, *hi, |p| turn(p, o, axis, deg), ghost);
        }
        return;
    }
    if let Some(m2) = l.ghost_motion2 {
        for (lo, hi) in &l.ghosts2 {
            match m2 {
                Motion::Slide(v) => edges(&mut g, *lo, *hi, |p| [p[0] + v[0] * s as f64, p[1] + v[1] * s as f64, p[2] + v[2] * s as f64], ghost),
                Motion::Turn(o, axis, deg) => edges(&mut g, *lo, *hi, |p| turn(p, o, axis, deg * s as f64), ghost),
            }
        }
    }
    let Some(m) = l.ghost_motion else { return };
    let yaw = l.ghost_yaw;
    for (lo, hi) in &l.ghosts {
        match m {
            Motion::Slide(v) => edges(&mut g, *lo, *hi, |p| [p[0] + v[0] * s as f64, p[1] + v[1] * s as f64, p[2] + v[2] * s as f64], ghost),
            Motion::Turn(o, _, deg) if l.prop => {
                // a prop door: its model box stands at its origin, turned by its yaw
                edges(&mut g, *lo, *hi, |p| turn([o[0] + p[0], o[1] + p[1], o[2] + p[2]], o, 0, yaw + deg * s as f64), ghost)
            }
            Motion::Turn(o, axis, deg) if l.ghost_xf.is_some() => {
                let xf = l.ghost_xf.unwrap();
                edges(&mut g, *lo, *hi, |p| turn(xf.point(p), o, axis, deg * s as f64), ghost)
            }
            Motion::Turn(o, axis, deg) => edges(&mut g, *lo, *hi, |p| turn(p, o, axis, deg * s as f64), ghost),
        }
    }
}

/// Links, hinges and the motion are drawn over the blocks: a hinge lies inside its door.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct MechGizmos;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(MechGizmos, GizmoConfig { depth_bias: -1.0, ..default() });
    app.init_resource::<Lines>().add_systems(Update, (prepare, draw).chain());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_latin() {
        assert_eq!(translit("Дверь у входа"), "dver_u_vhoda");
        assert_eq!(translit("Кнопка 2"), "knopka_2");
        assert_eq!(translit("  !!"), "thing");
        let mut n = Names { taken: ["dver_1".to_string(), "dver_1_2".to_string()].into_iter().collect(), shown: HashSet::new(), wild: Vec::new() };
        assert_eq!(n.unique("dver_1"), "dver_1_3");
        assert_eq!(n.unique("dver_1"), "dver_1_4");
    }

    #[test]
    fn plain_words_follow_the_fgd() {
        assert_eq!(moments("func_button")[0], ("Когда нажали", "OnPressed"));
        assert_eq!(moments("func_rot_button")[1], ("Когда включили", "OnIn"));
        let mut b = Head { kv: new_keys("button", [0.0; 3], [8.0; 3]), conn: String::new() };
        assert_eq!(moments_of(&b), vec![("Когда нажали", "OnPressed")]);
        b.set("spawnflags", (SF_BUTTON_TOGGLE | SF_BUTTON_USE).to_string());
        assert_eq!(moments_of(&b), vec![("Когда включили", "OnIn"), ("Когда выключили", "OnOut")]);
        assert!(moments("trigger_once").iter().all(|m| m.1 != "OnEndTouch"));
        assert!(acts("prop_door_rotating").contains(&("Открыть", "Open")));
        assert!(acts("light").contains(&("Зажечь", "TurnOn")));
        assert_eq!(act_rows("Enable+EnableCollision"), vec![("Enable", ""), ("EnableCollision", "")]);
        assert_eq!(act_rows("Extinguish:1"), vec![("Extinguish", "1")]);
        assert_eq!(act_label_row("env_fire", "Extinguish", "5"), "Потушить");
        assert_eq!(act_label("prop_dynamic", "DisableCollision"), "Сделать проходимой");
        assert_eq!(act_label("func_wall_toggle", "Toggle"), "Переключить");
        assert!(acts("prop_static").contains(&("Показать", "Enable+EnableCollision")));
        assert!(acts("ambient_generic").contains(&("Остановить", "StopSound")));
        assert!(acts("func_movelinear").contains(&("Поехать", "Open")));
        assert_eq!(acts("info_target"), vec![("Убрать", "Kill")]);
        assert_eq!(act_label("func_door", "Unlock"), "Отпереть");
        assert_eq!(moment_label("func_door", "OnUser1"), "OnUser1");
    }

    fn head(class: &str, kv: &[(&str, &str)]) -> Head {
        let mut v = vec![("classname".to_string(), class.to_string())];
        v.extend(kv.iter().filter(|(k, _)| *k != "classname").map(|(k, x)| (k.to_string(), x.to_string())));
        Head { kv: v, conn: String::new() }
    }

    #[test]
    fn a_drawbridge_lifts_its_free_end_from_either_hinge() {
        for (lo, hi) in [([0.0, 0.0, 0.0], [192.0, 64.0, 16.0]), ([0.0, 0.0, 0.0], [64.0, 192.0, 16.0])] {
            let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
            for end in 0..2 {
                let (o, f) = bridge_hinge(lo, hi, end);
                let h = head("func_door_rotating", &[("origin", &fmt3(o)), ("spawnflags", &f.to_string()), ("distance", "90")]);
                assert_eq!(bridge_end(&h, lo, hi), end);
                let Some(Motion::Turn(p, axis, deg)) = motion(&h, lo, hi) else { panic!("{h:?}") };
                assert!(turn(c, p, axis, deg)[2] > c[2] + 60.0, "{lo:?} {hi:?} end {end}: {:?}", turn(c, p, axis, deg));
            }
        }
    }

    #[test]
    fn a_dragged_end_writes_the_way() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [128.0, 128.0, 24.0]);
        let mut kv: Vec<(String, String)> = new_keys("lift", lo, hi);
        let h = head("func_door", &kv.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>());
        let span = slide_span(lo, hi, [0.0, 0.0, 1.0]);
        let e = End { id: 1, c: hi, kind: EndKind::Slide { dir: [0.0, 0.0, 1.0], now: lift_travel(&h, lo, hi), door: Some(span), lift: true } };
        // a ray across the line 203 units up: the way goes by whole units
        let v = e.value_at([hi[0] - 500.0, hi[1], hi[2] + 203.0], [1.0, 0.0, 0.0], false).unwrap();
        assert_eq!(v, 203.0);
        for (k, val) in e.keys(&h, v) {
            kv.retain(|x| x.0 != k);
            kv.push((k.into(), val));
        }
        let h2 = head("func_door", &kv.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>());
        assert_eq!(lift_travel(&h2, lo, hi), 203.0);
        // a turn dragged past its hinge the other way flips the turn, the angle stays positive
        let (blo, bhi) = (lo, [192.0, 64.0, 16.0]);
        let (o, f) = bridge_hinge(blo, bhi, 0);
        let b = head("func_door_rotating", &[("origin", &fmt3(o)), ("spawnflags", &f.to_string()), ("distance", "90")]);
        let t = End { id: 2, c: [96.0, 32.0, 8.0], kind: EndKind::Turn { o, axis: 2, now: 90.0 } };
        for v in [45.0, -45.0] {
            let mut kv = b.kv.clone();
            for (k, val) in t.keys(&b, v) {
                kv.retain(|x| x.0 != k);
                kv.push((k.into(), val));
            }
            let nb = Head { kv, conn: String::new() };
            assert_eq!(nb.get("distance"), Some("45"));
            assert_eq!(motion(&nb, blo, bhi), Some(Motion::Turn(o, 2, v)));
        }
    }

    #[test]
    fn a_breakable_is_what_its_texture_says() {
        let g = |m: &str| guess_break(&[m.to_string()]);
        assert_eq!(g("glass/glasswindow007a"), 0);
        assert_eq!(g("wood/woodwall009a"), 1);
        assert_eq!(g("metal/metalwall001a"), 2);
        assert_eq!(g("concrete/concretewall001a"), 4);
        assert_eq!(g("stone/stonewall006a"), 8);
        let h = Head { kv: new_keys("break", [0.0; 3], [64.0; 3]), conn: String::new() };
        assert_eq!(h.class(), "func_breakable");
        assert_eq!(moments("func_breakable")[0], ("Когда разбили", "OnBreak"));
        assert!(acts("func_breakable").contains(&("Разбить", "Break")));
    }

    #[test]
    fn a_slide_door_rises_by_its_height_less_a_hand() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [64.0, 8.0, 112.0]);
        let kv = new_keys("slide", lo, hi);
        let h = Head { kv, conn: String::new() };
        assert_eq!(h.class(), "func_door");
        match motion(&h, lo, hi) {
            Some(Motion::Slide(v)) => assert!((v[2] - 102.0).abs() < 1e-6 && v[0].abs() < 1e-9, "{v:?}"),
            m => panic!("{m:?}"),
        }
        assert_eq!(flags(&h) & SF_DOOR_USE, SF_DOOR_USE);
        let d = dir_of([0.0, 90.0, 0.0]);
        assert!((d[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_swing_door_turns_on_its_end() {
        let (lo, hi) = ([0.0, 0.0, 0.0], [48.0, 4.0, 96.0]);
        let h = Head { kv: new_keys("swing", lo, hi), conn: String::new() };
        let Some(Motion::Turn(o, axis, deg)) = motion(&h, lo, hi) else { panic!() };
        assert_eq!((o, axis, deg), ([0.0, 2.0, 48.0], 0, 90.0));
        let p = turn([48.0, 2.0, 0.0], o, axis, deg);
        assert!((p[0] - 0.0).abs() < 1e-9 && (p[1] - 50.0).abs() < 1e-9, "{p:?}");
        assert_eq!(hinges(lo, hi)[2], ([24.0, 2.0, 0.0], 1));
    }

    const MAP: &str = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"light\"\n\t\"targetname\" \"lamp\"\n\t\"origin\" \"0 0 0\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"info_target\"\n\t\"parentname\" \"lamp\"\n\t\"origin\" \"0 0 0\"\n\tconnections\n\t{\n\t\t\"OnUser1\" \"lamp,TurnOn,,0,-1\"\n\t\t\"OnUser2\" \"gone,Kill,,0,-1\"\n\t\t\"OnUser3\" \"!self,Kill,,0,-1\"\n\t\t\"OnUser4\" \"light,TurnOff,,0,-1\"\n\t}\n}\n";

    #[test]
    fn rename_follows_every_link() {
        let doc = Doc::from_text("m.vmf".into(), MAP.into()).unwrap();
        let (heads, note) = renamed(&doc, 2, "Лампа у входа").unwrap();
        assert!(note.is_none());
        let get = |id| heads.iter().find(|h| h.0 == id).map(|h| h.1.clone()).unwrap();
        assert_eq!(get(2).get("targetname"), Some("lampa_u_vhoda"));
        assert_eq!(get(2).get(NAME_KEY), Some("Лампа у входа"));
        let three = get(3);
        assert_eq!(three.get("parentname"), Some("lampa_u_vhoda"));
        assert!(three.conn.contains("\"OnUser1\" \"lampa_u_vhoda,TurnOn,,0,-1\"") && three.conn.contains("\"OnUser2\" \"gone,Kill,,0,-1\""), "{}", three.conn);
        assert!(renamed(&doc, 2, " ").is_err());
    }

    #[test]
    fn keys_follow_a_moved_mechanism() {
        use crate::brushedit::Rigid;
        let (lo, hi) = ([0.0, 0.0, 0.0], [48.0, 4.0, 96.0]);
        let m = Rigid::translate([256.0, 0.0, 0.0]).then(&Rigid::rot_z(90.0, [0.0, 0.0, 0.0]));
        let mut h = Head { kv: new_keys("swing", lo, hi), conn: String::new() };
        carry_keys(&mut h, &m);
        assert_eq!((h.get("origin"), flags(&h)), (Some("-2 256 48"), SF_DOOR_USE | SF_DOOR_TOGGLE));
        // a hatch hinged along X lies along Y after a quarter turn, and turns the other way after a half
        let mut hatch = Head { kv: new_keys("swing", lo, hi), conn: String::new() };
        hatch.set("spawnflags", (SF_ROT_X | SF_DOOR_USE).to_string());
        let mut q = hatch.clone();
        carry_keys(&mut q, &Rigid::rot_z(90.0, [0.0; 3]));
        assert_eq!(flags(&q), SF_ROT_Y | SF_DOOR_USE);
        carry_keys(&mut hatch, &Rigid::rot_z(180.0, [0.0; 3]));
        assert_eq!(flags(&hatch), SF_ROT_X | SF_DOOR_USE | SF_ROT_REVERSE);
        let mut b = Head { kv: new_keys("button", lo, hi), conn: String::new() };
        carry_keys(&mut b, &m);
        assert_eq!(b.get("movedir"), Some("0 90 0"));
        let mut up = Head { kv: new_keys("slide", lo, hi), conn: String::new() };
        carry_keys(&mut up, &m);
        assert_eq!(up.get("movedir"), Some("-90 0 0"));
        // the hinge stays on its end when the door is made longer
        let mut s = Head { kv: new_keys("swing", lo, hi), conn: String::new() };
        s.set("origin", "48 2 48");
        refit_hinge(&mut s, (lo, hi), (lo, [96.0, 4.0, 96.0]));
        assert_eq!(s.get("origin"), Some("96 2 48"));
    }

    const SHARED: &str = "world
{
	\"id\" \"1\"
	\"classname\" \"worldspawn\"
}
entity
{
	\"id\" \"2\"
	\"classname\" \"func_door\"
	\"targetname\" \"dver\"
}
entity
{
	\"id\" \"3\"
	\"classname\" \"func_door\"
	\"targetname\" \"dver\"
}
entity
{
	\"id\" \"4\"
	\"classname\" \"logic_relay\"
	\"origin\" \"0 0 0\"
	connections
	{
		\"OnTrigger\" \"dver,Open,,0,-1\"
		\"OnTrigger\" \"vorota*,Open,,0,-1\"
		\"OnTrigger\" \"!activator,Kill,,0,-1\"
	}
}
";

    #[test]
    fn a_shared_name_keeps_its_links() {
        let doc = Doc::from_text("m.vmf".into(), SHARED.into()).unwrap();
        let (heads, note) = renamed(&doc, 2, "Дверь в сарай").unwrap();
        assert_eq!(heads.len(), 1, "only the renamed door: {heads:?}");
        assert_eq!(heads[0].1.get("targetname"), Some("dver_v_sarai"));
        assert!(note.is_some_and(|n| n.contains("dver")));
        let relay = doc.head(4).unwrap();
        assert!(relay.conn.contains("\"dver,Open") && relay.conn.contains("vorota*") && relay.conn.contains("!activator"));
    }

    #[test]
    fn new_names_stay_out_of_wildcards() {
        let doc = Doc::from_text("m.vmf".into(), SHARED.into()).unwrap();
        let mut n = Names::of(&doc);
        assert_eq!(n.unique("vorota"), "rh_vorota");
        assert_eq!(n.unique("vorota_1"), "rh_vorota_1");
        assert_eq!(n.unique("dver"), "dver_2");
        // a copied button: names of its own, its rows kept
        let mut b = Head { kv: vec![("classname".into(), "func_button".into()), ("targetname".into(), "knopka".into()), (NAME_KEY.into(), "Кнопка".into())], conn: "x".into() };
        n.fresh_copy(&mut b);
        assert_eq!((b.get(NAME_KEY), b.get("targetname"), b.conn.as_str()), (Some("Кнопка 2"), Some("knopka_2"), "x"));
        // a rename may not slip under «vorota*» either
        let (heads, _) = renamed(&doc, 3, "Ворота").unwrap();
        let t = heads.iter().find(|h| h.0 == 3).unwrap().1.get("targetname").unwrap().to_string();
        assert!(!t.starts_with("vorota"), "{t}");
    }

    #[test]
    fn names_never_hang_under_wildcards() {
        let mut n = Names { taken: ["door".to_string()].into_iter().collect(), shown: HashSet::new(), wild: vec!["door_2".into()] };
        assert_eq!(n.unique("door"), "door_3");
        assert_eq!(n.unique("door"), "door_4");
        let mut all = Names { taken: ["door".to_string()].into_iter().collect(), shown: HashSet::new(), wild: vec![String::new()] };
        assert_eq!(all.unique("door"), "door_2");
        assert_eq!(all.unique("door"), "door_3");
    }

    #[test]
    fn copies_aim_at_each_other() {
        const PAIR: &str = "world
{
	\"id\" \"1\"
	\"classname\" \"worldspawn\"
}
entity
{
	\"id\" \"2\"
	\"classname\" \"func_door\"
	\"targetname\" \"dver\"
}
entity
{
	\"id\" \"3\"
	\"classname\" \"func_button\"
	\"targetname\" \"knopka\"
	connections
	{
		\"OnPressed\" \"dver,Open,,0,-1\"
		\"OnPressed\" \"lampa,TurnOn,,0,-1\"
	}
}
entity
{
	\"id\" \"4\"
	\"classname\" \"light\"
	\"targetname\" \"lampa\"
}
";
        let doc = Doc::from_text("m.vmf".into(), PAIR.into()).unwrap();
        let mut n = Names::of(&doc);
        let (mut door, mut button) = (doc.head(2).unwrap(), doc.head(3).unwrap());
        n.fresh_copy(&mut door);
        n.fresh_copy(&mut button);
        let map = copied_names(&doc, &[(2, &door), (3, &button)]);
        let conn = retarget(&button.conn, &map, "\n", ',');
        let rows = outputs::rows(&conn);
        assert_eq!(rows[0].target, door.get("targetname").unwrap());
        assert_ne!(rows[0].target, "dver");
        assert_eq!(rows[1].target, "lampa", "a thing left behind stays the target");
        // the button copied alone still opens the original door
        assert!(copied_names(&doc, &[(3, &button)]).get("dver").is_none());
    }

    #[test]
    fn a_turn_between_the_axes_is_told() {
        use crate::brushedit::Rigid;
        let mut h = Head { kv: vec![("classname".into(), "func_door_rotating".into()), ("spawnflags".into(), "0".into()), ("origin".into(), "0 0 0".into())], conn: String::new() };
        // turning about up keeps an upright hinge upright
        assert!(!carry_keys(&mut h, &Rigid::rot_z(30.0, [0.0; 3])));
        assert!(h.get(TILT_KEY).is_none());
        // a hinge along X turned 45° about up lies between X and Y
        let mut x = Head { kv: vec![("classname".into(), "func_door_rotating".into()), ("spawnflags".into(), SF_ROT_X.to_string())], conn: String::new() };
        assert!(carry_keys(&mut x, &Rigid::rot_z(45.0, [0.0; 3])));
        assert!(x.get(TILT_KEY).is_some());
        // another 45° puts it along Y again, and the mark goes
        assert!(!carry_keys(&mut x, &Rigid::rot_z(45.0, [0.0; 3])));
        assert!(x.get(TILT_KEY).is_none());
        assert_eq!(flags(&x) & (SF_ROT_X | SF_ROT_Y), SF_ROT_Y);
    }

    #[test]
    fn broken_and_incoming() {
        let doc = Doc::from_text("m.vmf".into(), MAP.into()).unwrap();
        let ix = index(&doc, 0);
        let b = ix.broken();
        assert_eq!(b.len(), 1, "{b:?}");
        assert_eq!(b[0].1.target, "gone");
        assert_eq!(ix.incoming(2).len(), 1);
        let l = ix.links(3);
        assert_eq!((l[0].target_name.as_str(), l[0].act.as_str()), ("lamp", "Зажечь"));
        // a class name reaches every entity of that class
        assert_eq!(l[3].targets, vec![2]);
    }
}
