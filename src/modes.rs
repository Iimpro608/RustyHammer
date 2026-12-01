//! Work modes: «Всё», «Модели», «Блоки», «Земля», «Свет и мир», «Игровое», «Оптимизация». A mode keeps
//! one kind of work at hand: only its tools in the strip, its own number keys, and clicks and frames that
//! pick only its kind of thing. Nothing is taken out of the program: the command search finds every tool
//! and taking one switches to its mode. A new mode is one row in [`MODES`] (and its variant).

use bevy::prelude::*;
use bevy::input::keyboard::KeyCode;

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
        about: "Все инструменты сразу; щелчок выбирает что угодно",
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
        about: "Ставить, двигать и вращать модели; стены и земля щелчком не выбираются",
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
        about: "Стены, комнаты, блоки и их грани; модели щелчком не выбираются",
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
        icon: Icon::Stats,
        about: "Что нагружает карту, лимиты и как облегчить",
        words: "оптимизация тяжёлое лимиты нагрузка fps optimize",
        groups: &[Group::Opt],
        extra: &[],
        picks: &[Thing::Model, Thing::Block],
        panel: Panel::Opt,
    },
];

const DIGITS: [KeyCode; 9] = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6, KeyCode::Digit7, KeyCode::Digit8, KeyCode::Digit9];

impl Mode {
    pub fn def(self) -> &'static ModeDef {
        MODES.iter().find(|d| d.mode == self).expect("every mode has a row")
    }

    pub fn from_code(c: &str) -> Option<Mode> {
        MODES.iter().find(|d| d.code == c).map(|d| d.mode)
    }

    /// Its switch key: Alt and its number in the list.
    pub fn key_text(self) -> String {
        format!("Alt+{}", MODES.iter().position(|d| d.mode == self).unwrap_or(0) + 1)
    }

    pub fn picks(self, t: Thing) -> bool {
        self.def().picks.contains(&t)
    }
}

/// The number key pressed this frame, as an index 0–8.
pub fn digit(keys: &ButtonInput<KeyCode>) -> Option<usize> {
    DIGITS.iter().position(|k| keys.just_pressed(*k))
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
    tools(m, false).iter().any(|d| d.cmd == c)
}

/// The mode a command's tool lives in, when it is not the current one: where taking it from the command
/// search or a lesson goes.
pub fn home_of_cmd(cur: Mode, c: Cmd) -> Option<Mode> {
    if allows_cmd(cur, c) {
        return None;
    }
    MODES.iter().find(|d| d.mode != Mode::All && tools(d.mode, false).iter().any(|t| t.cmd == c)).map(|d| d.mode)
}

/// Whether the tool in hand belongs to the mode (`row` is the tool row it is held as, see
/// [`toolgroups::holding`]). «Выбор» belongs to every mode.
pub fn holds_tool(m: Mode, tool: &Tool, row: Option<&str>) -> bool {
    if m == Mode::All || *tool == Tool::Select {
        return true;
    }
    match row {
        Some(id) => tools(m, false).iter().any(|t| t.id == id),
        // the cut-out tool has no row of its own: it is a block tool
        None => !matches!(tool, Tool::Cutout) || m == Mode::Blocks,
    }
}

/// The mode a held tool belongs to.
pub fn home_of_tool(tool: &Tool, row: Option<&str>) -> Option<Mode> {
    if let Some(id) = row {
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

/// What kind of thing a point entity is.
pub fn thing_of_ent(e: &Ent) -> Thing {
    let c = e.class().to_ascii_lowercase();
    if c == "prop_door_rotating" || game_class(&c) {
        return Thing::Game;
    }
    if crate::scene::prop_model(e).is_some() {
        return Thing::Model;
    }
    let air = c.starts_with("light") || c.starts_with("env_") || c.starts_with("ambient_") || c.starts_with("sky_") || matches!(c.as_str(), "shadow_control" | "water_lod_control" | "color_correction" | "fog_volume");
    if air { Thing::Light } else { Thing::Game }
}

/// What kind of thing a brush is: water and ground, a part of a door or a trigger, or a block.
pub fn thing_of_brush(world: &World, id: u64) -> Thing {
    let water = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.info.get(&id)).is_some_and(|i| i.geo.water || i.geo.disp);
    if water {
        return Thing::Ground;
    }
    let Some(ed) = world.get_resource::<crate::editor::Editor>() else { return Thing::Block };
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

/// A point entity a click or a frame may pick in the current mode.
pub fn ent_ok(world: &World, id: u64) -> bool {
    let m = current(world);
    if m == Mode::All {
        return true;
    }
    world.get_resource::<crate::editor::Editor>().and_then(|ed| ed.doc.get(id).map(thing_of_ent)).is_some_and(|t| m.picks(t))
}

/// A brush a click or a frame may pick in the current mode.
pub fn brush_ok(world: &World, id: u64) -> bool {
    let m = current(world);
    m == Mode::All || m.picks(thing_of_brush(world, id))
}

#[cfg(test)]
mod tests {
    use super::*;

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
