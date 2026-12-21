//! Work modes: «Всё», «Модели», «Блоки», «Земля», «Свет и мир», «Игровое», «Оптимизация». A mode keeps
//! one kind of work at hand: only its tools in the strip, its own number keys, and clicks and frames that
//! pick only its kind of thing. Nothing is taken out of the program: the command search finds every tool
//! and taking one switches to its mode. A new mode is one row in [`MODES`] (and its variant).

use bevy::prelude::*;

use crate::cmds::Cmd;
use crate::doc::{Ent, SolidOwner};
use crate::icons::Icon;
use crate::ui::toolgroups::{self, Group, ToolDef};
use crate::ui::Tool;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Mode {
    #[default]
    All,
    Models,
    Blocks,
    Ground,
    World,
    Game,
    Opt,
}

/// What a click can pick, sorted by the mode it belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Thing {
    Model,
    Block,
    /// Water and the ground itself.
    Ground,
    /// Lights, sounds, fog, sky: what makes the map's air.
    Light,
    /// Doors, buttons, triggers, spawn points and every other entity.
    Game,
}

/// The right panel a mode opens with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    Keep,
    Catalog,
    Card,
    World,
    Opt,
}

pub struct ModeDef {
    pub mode: Mode,
    pub code: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    /// One line on what the mode is for, for the menu and the tooltip.
    pub about: &'static str,
    /// More words for the command search.
    pub words: &'static str,
    /// Tool groups whose rows are the mode's tools, in this order.
    pub groups: &'static [Group],
    /// Tools of other groups also at hand here, after the mode's own; only in «Полный».
    pub extra: &'static [&'static str],
    pub picks: &'static [Thing],
    pub panel: Panel,
}

/// Alt and the row's number switches to it, from anywhere.
pub static MODES: &[ModeDef] = &[
    ModeDef {
        mode: Mode::All,
        code: "all",
        label: "Всё",
        icon: Icon::TilesLarge,
        about: "Все инструменты сразу; {mouse:left} — выбрать что угодно",
        words: "все обычный общий",
        groups: &[],
        extra: &[],
        picks: &[Thing::Model, Thing::Block, Thing::Ground, Thing::Light, Thing::Game],
        panel: Panel::Keep,
    },
    ModeDef {
        mode: Mode::Models,
        code: "models",
        label: "Модели",
        icon: Icon::GroupThings,
        about: "Ставить, двигать и вращать модели; стены и землю нажатием {mouse:left} не выбрать",
        words: "вещи модели пропы предметы деревья props",
        groups: &[Group::Things],
        extra: &[],
        picks: &[Thing::Model],
        panel: Panel::Catalog,
    },
    ModeDef {
        mode: Mode::Blocks,
        code: "blocks",
        label: "Блоки",
        icon: Icon::GroupBuild,
        about: "Стены, комнаты, блоки и их грани; модели нажатием {mouse:left} не выбрать",
        words: "блоки стены дом строить постройка комната браш brush",
        groups: &[Group::Build],
        extra: &["tool.rotate", "tool.measure"],
        picks: &[Thing::Block],
        panel: Panel::Card,
    },
    ModeDef {
        mode: Mode::Ground,
        code: "ground",
        label: "Земля",
        icon: Icon::GroupGround,
        about: "Лепить и красить землю, вода; ни модели, ни стены не выбираются",
        words: "земля рельеф вода холм краска terrain",
        groups: &[Group::Ground],
        extra: &["tool.measure"],
        picks: &[Thing::Ground],
        panel: Panel::Card,
    },
    ModeDef {
        mode: Mode::World,
        code: "world",
        label: "Свет и мир",
        icon: Icon::GroupLight,
        about: "Источники света, звук, небо, туман и время суток",
        words: "свет мир лампы небо туман ночь звук освещение light",
        groups: &[Group::Light],
        extra: &["tool.rotate"],
        picks: &[Thing::Light],
        panel: Panel::World,
    },
    ModeDef {
        mode: Mode::Game,
        code: "game",
        label: "Игровое",
        icon: Icon::EntSpawn,
        about: "Двери, кнопки, связи и точки появления — то, что работает в игре",
        words: "игровое двери кнопки связи триггеры появление логика entity",
        groups: &[Group::Game],
        extra: &["tool.rotate"],
        picks: &[Thing::Game],
        panel: Panel::Card,
    },
    ModeDef {
        mode: Mode::Opt,
        code: "opt",
        label: "Оптимизация",
        icon: Icon::Heavy,
        about: "Что нагружает карту, лимиты и как облегчить",
        words: "оптимизация тяжёлое лимиты нагрузка fps optimize",
        groups: &[Group::Opt],
        extra: &[],
        picks: &[Thing::Model, Thing::Block],
        panel: Panel::Opt,
    },
];

impl Mode {
    pub fn def(self) -> &'static ModeDef {
        MODES.iter().find(|d| d.mode == self).expect("every mode has a row")
    }

    pub fn from_code(c: &str) -> Option<Mode> {
        MODES.iter().find(|d| d.code == c).map(|d| d.mode)
    }

    /// Its switch key: Alt and its number in the list, as the key handler reads it.
    pub fn key_text(self) -> String {
        crate::cmds::mode_key(&crate::cmds::KeyCtx::default(), self).map(|k| crate::cmds::key_name(&k)).unwrap_or_default()
    }

    pub fn picks(self, t: Thing) -> bool {
        self.def().picks.contains(&t)
    }
}

/// The mode Alt+digit `i` switches to.
pub fn by_key(i: usize) -> Option<Mode> {
    MODES.get(i).map(|d| d.mode)
}

/// The mode's tools as its strip shows them; `simple` keeps the ones marked for «Простой».
pub fn tools(m: Mode, simple: bool) -> Vec<&'static ToolDef> {
    let d = m.def();
    let mut out: Vec<&'static ToolDef> = Vec::new();
    for g in d.groups {
        out.extend(toolgroups::of(*g).filter(|t| !simple || t.simple));
    }
    if !simple {
        out.extend(d.extra.iter().filter_map(|id| toolgroups::def(id)));
    }
    out
}

/// Whether a command's key works in this mode. Commands that take a tool belong to the modes whose strip
/// has that tool; the rest (saving, undo, the view, windows — the «Оптимизация» ones too) work everywhere.
pub fn allows_cmd(m: Mode, c: Cmd) -> bool {
    if m == Mode::All || !toolgroups::TOOLS.iter().any(|d| d.cmd == c && d.group != Group::Opt) {
        return true;
    }
    tools(m, false).iter().any(|d| has_cmd(d, c))
}

/// The row takes command `c`, itself or through a row folded into it.
fn has_cmd(d: &ToolDef, c: Cmd) -> bool {
    d.cmd == c || toolgroups::folded_into(d.id).any(|f| f.cmd == c)
}

/// The mode a command's tool lives in, when it is not the current one: where taking it from the command
/// search or a lesson goes.
pub fn home_of_cmd(cur: Mode, c: Cmd) -> Option<Mode> {
    if allows_cmd(cur, c) {
        return None;
    }
    MODES.iter().find(|d| d.mode != Mode::All && tools(d.mode, false).iter().any(|t| has_cmd(t, c))).map(|d| d.mode)
}

/// Whether the tool in hand belongs to the mode (`row` is the tool row it is held as, see
/// [`toolgroups::holding`]). «Выбор» belongs to every mode.
pub fn holds_tool(m: Mode, tool: &Tool, row: Option<&str>) -> bool {
    if m == Mode::All || *tool == Tool::Select {
        return true;
    }
    match row {
        Some(id) => tools(m, false).iter().any(|t| t.id == toolgroups::merged(id)),
        // the cut-out tool has no row of its own: it is a block tool
        None => !matches!(tool, Tool::Cutout) || m == Mode::Blocks,
    }
}

/// The mode a held tool belongs to.
pub fn home_of_tool(tool: &Tool, row: Option<&str>) -> Option<Mode> {
    if let Some(id) = row {
        let id = toolgroups::merged(id);
        return MODES.iter().find(|d| d.mode != Mode::All && tools(d.mode, false).iter().any(|t| t.id == id)).map(|d| d.mode);
    }
    matches!(tool, Tool::Cutout).then_some(Mode::Blocks)
}

/// The mode a tool group belongs to.
pub fn home_of_group(g: Group) -> Option<Mode> {
    MODES.iter().find(|d| d.groups.contains(&g)).map(|d| d.mode)
}

fn game_class(c: &str) -> bool {
    ["func_door", "func_button", "func_rot_button", "func_movelinear", "func_rotating", "func_breakable", "func_physbox", "func_tracktrain", "func_lookdoor", "trigger_"].iter().any(|p| c.starts_with(p))
}

/// The map's light and air: lamps, sun, sky, fog, exposure, reflections, wind, soundscapes. Effects one
/// places by hand (fire, smoke, sprites, sounds) and logic (`env_explosion`, `env_shake`…) are not here:
/// they are «Игровое», as is every class this list does not know.
const WORLD_CLASSES: &[&str] = &[
    "env_sun",
    "sky_camera",
    "env_fog_controller",
    "env_tonemap_controller",
    "shadow_control",
    "env_cubemap",
    "color_correction",
    "color_correction_volume",
    "water_lod_control",
    "env_wind",
    "postprocess_controller",
    "env_skypaint",
    "env_dof_controller",
    "env_projectedtexture",
    "fog_volume",
    "info_lighting",
    "edit_sky",
    "edit_fog",
    "edit_sun",
    "env_soundscape",
    "env_soundscape_triggerable",
    "env_soundscape_proxy",
];

/// What kind of thing a point entity of class `c` (lower case) is; `model` — it is drawn as a model.
pub fn thing_of_class(c: &str, model: bool) -> Thing {
    if c == "prop_door_rotating" || game_class(c) {
        return Thing::Game;
    }
    // a ladder and a picture are put on a wall with «Строить» and move with the house: picked with the blocks
    if c == crate::ladder::CLASS || c == crate::ladder::DISMOUNT || c == crate::decal::CLASS || c == crate::decal::POINT {
        return Thing::Block;
    }
    if model {
        return Thing::Model;
    }
    // light, light_spot, light_environment, light_dynamic, light_directional…
    if c.starts_with("light") || WORLD_CLASSES.contains(&c) { Thing::Light } else { Thing::Game }
}

/// What kind of thing a point entity is.
pub fn thing_of_ent(e: &Ent) -> Thing {
    thing_of_class(&e.class().to_ascii_lowercase(), crate::scene::prop_model(e).is_some())
}

impl Thing {
    /// The mode that is about this kind of thing.
    pub fn home(self) -> Mode {
        match self {
            Thing::Model => Mode::Models,
            Thing::Block => Mode::Blocks,
            Thing::Ground => Mode::Ground,
            Thing::Light => Mode::World,
            Thing::Game => Mode::Game,
        }
    }

    /// Plural words for hints: «В рамке только модели».
    pub fn words(self) -> &'static str {
        match self {
            Thing::Model => "модели",
            Thing::Block => "блоки",
            Thing::Ground => "вода и земля",
            Thing::Light => "источники света",
            Thing::Game => "игровые вещи",
        }
    }
}

/// The mode where all of `kinds` are picked: their own when they share one, else «Всё».
pub fn home_of(kinds: &[Thing]) -> Mode {
    let mut it = kinds.iter().map(|t| t.home());
    match it.next() {
        Some(m) if it.all(|n| n == m) => m,
        _ => Mode::All,
    }
}

/// `kinds` as words, each once, in a fixed order: «модели и блоки».
pub fn words_of(kinds: &[Thing]) -> String {
    let order = [Thing::Model, Thing::Block, Thing::Ground, Thing::Light, Thing::Game];
    let w: Vec<&str> = order.iter().filter(|t| kinds.contains(t)).map(|t| t.words()).collect();
    match w.len() {
        0 => String::new(),
        1 => w[0].to_string(),
        n => format!("{} и {}", w[..n - 1].join(", "), w[n - 1]),
    }
}

/// What kind of thing a brush is: water and ground, a part of a door or a trigger, or a block.
pub fn thing_of_brush(world: &World, id: u64) -> Thing {
    match world.get_resource::<crate::editor::Editor>() {
        Some(ed) => thing_of_brush_in(world.get_resource::<crate::brushes::Brushes>(), ed, id),
        None => Thing::Block,
    }
}

/// [`thing_of_brush`] for code that holds the scene's resources rather than the world.
pub fn thing_of_brush_in(brushes: Option<&crate::brushes::Brushes>, ed: &crate::editor::Editor, id: u64) -> Thing {
    let water = brushes.and_then(|b| b.info.get(&id)).is_some_and(|i| i.geo.water || i.geo.disp);
    if water {
        return Thing::Ground;
    }
    let class = match ed.doc.solid_owner(id) {
        Some(SolidOwner::Entity(e)) => ed.doc.get(*e).map(|e| e.class().to_ascii_lowercase()),
        Some(o @ SolidOwner::New { .. }) => ed.doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k == "classname").map(|(_, v)| v.to_ascii_lowercase())),
        _ => None,
    };
    if class.as_deref().is_some_and(game_class) { Thing::Game } else { Thing::Block }
}

pub fn current(world: &World) -> Mode {
    world.get_resource::<crate::editor::ViewState>().map_or(Mode::All, |v| v.mode)
}

/// The kind of a point entity: kept per entity in `Ents` when it is put on the scene, so a filter over
/// many things does no string work.
pub fn ent_thing(world: &World, id: u64) -> Option<Thing> {
    if let Some(t) = world.get_resource::<crate::editor::Ents>().and_then(|e| e.thing.get(&id)) {
        return Some(*t);
    }
    world.get_resource::<crate::editor::Editor>().and_then(|ed| ed.doc.get(id).map(thing_of_ent))
}

/// A point entity a click or a frame may pick in the current mode.
pub fn ent_ok(world: &World, id: u64) -> bool {
    let m = current(world);
    m == Mode::All || ent_thing(world, id).is_some_and(|t| m.picks(t))
}

/// [`ent_ok`] for code that holds the scene's resources rather than the world.
pub fn ent_ok_in(m: Mode, ents: &crate::editor::Ents, id: u64) -> bool {
    m == Mode::All || ents.thing.get(&id).is_some_and(|t| m.picks(*t))
}

/// Explicit navigation (a list row, the problems, the control port) selected these: when the current
/// mode does not pick them, go to the one that does — theirs when they are of one kind, else «Всё».
/// Pointer paths pick only the mode's own kind and never get here with anything else.
pub fn follow(world: &mut World, ents: &[u64], brushes: &[u64]) {
    let cur = current(world);
    if cur == Mode::All || world.get_resource::<crate::ui::UiState>().is_none() {
        return;
    }
    let mut kinds: Vec<Thing> = Vec::new();
    for t in ents.iter().filter_map(|id| ent_thing(world, *id)).chain(brushes.iter().map(|id| thing_of_brush(world, *id))) {
        if !kinds.contains(&t) {
            kinds.push(t);
        }
    }
    if kinds.is_empty() || kinds.iter().all(|t| cur.picks(*t)) {
        return;
    }
    let m = home_of(&kinds);
    crate::ui::modebar::switch(world, m, true, false);
    // what was selected before and does not fit goes now, before the new selection is set
    crate::ui::modebar::trim_now(world);
    crate::ui::modebar::say(world, format!("Режим: {}", m.def().label), None);
}

/// A brush a click or a frame may pick in the current mode.
pub fn brush_ok(world: &World, id: u64) -> bool {
    let m = current(world);
    m == Mode::All || m.picks(thing_of_brush(world, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmds::DIGITS;

    #[test]
    fn modes_are_whole() {
        // every mode but «Всё» picks something and has a switch key
        assert!(MODES.len() <= DIGITS.len());
        for d in MODES {
            assert!(!d.picks.is_empty(), "{}", d.code);
            assert_eq!(Mode::from_code(d.code), Some(d.mode));
        }
        // Alt+digits stay free in both key sets
        for d in crate::cmds::DEFS {
            for k in d.keys.iter().chain(d.hammer.unwrap_or(&[]).iter()) {
                assert!(!(k.alt && DIGITS.contains(&k.code)), "{} takes a mode key", d.id);
            }
        }
    }

    #[test]
    fn every_thing_has_a_mode() {
        for c in ["light", "light_spot", "light_environment", "env_sun", "sky_camera", "env_fog_controller", "env_tonemap_controller", "shadow_control", "env_cubemap", "color_correction", "water_lod_control", "env_wind", "postprocess_controller", "env_skypaint", "env_soundscape"] {
            assert_eq!(thing_of_class(c, false), Thing::Light, "{c}");
        }
        for c in ["env_entity_maker", "env_explosion", "env_shake", "env_fade", "env_message", "env_fire", "env_smokestack", "env_steam", "env_spark", "env_sprite", "env_glow", "ambient_generic", "logic_relay", "info_player_start", "trigger_multiple", "func_button", "some_unknown_class"] {
            assert_eq!(thing_of_class(c, false), Thing::Game, "{c}");
        }
        assert_eq!(thing_of_class("prop_static", true), Thing::Model);
        assert_eq!(thing_of_class("prop_door_rotating", true), Thing::Game);
        assert_eq!(thing_of_class("func_useableladder", false), Thing::Block);
        assert_eq!(thing_of_class("info_ladder_dismount", false), Thing::Block);
        assert_eq!(thing_of_class("info_overlay", false), Thing::Block);
        // whatever a thing is, some mode other than «Всё» picks it
        for t in [Thing::Model, Thing::Block, Thing::Ground, Thing::Light, Thing::Game] {
            assert!(t.home() != Mode::All && t.home().picks(t), "{t:?}");
        }
        assert_eq!(home_of(&[Thing::Model]), Mode::Models);
        assert_eq!(home_of(&[Thing::Model, Thing::Light]), Mode::All);
        assert_eq!(words_of(&[Thing::Light, Thing::Model]), "модели и источники света");
    }

    #[test]
    fn keys_follow_the_mode() {
        // the same number is another tool in another mode
        let m1 = tools(Mode::Models, false)[0].id;
        let b1 = tools(Mode::Blocks, false)[0].id;
        assert_ne!(m1, b1);
        assert!(allows_cmd(Mode::Models, Cmd::ToolPlace));
        assert!(!allows_cmd(Mode::Models, Cmd::ToolBuild));
        assert!(!allows_cmd(Mode::Blocks, Cmd::ToolPlace));
        assert!(allows_cmd(Mode::Blocks, Cmd::Save));
        assert_eq!(home_of_cmd(Mode::Models, Cmd::ToolBuild), Some(Mode::Blocks));
        // its windows open from any mode, as before
        assert!(allows_cmd(Mode::Models, Cmd::Heavy));
        assert_eq!(home_of_cmd(Mode::Models, Cmd::Heavy), None);
    }
}
