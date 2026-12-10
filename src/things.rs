//! Game things: point entities a beginner places by name (spawn, sound, fire, smoke, steam, sparks, glow,
//! reflections), with keyvalues that work in Garry's Mod as they are, and the spawn check (in the ground,
//! in a block, under a low ceiling).

use std::collections::HashSet;

use bevy::prelude::*;

use crate::doc::{Ent, fmt_vec3};
use crate::icons::Icon;

/// Where a click puts a thing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mount {
    /// A player's feet: on the ground or a floor only.
    Feet,
    /// On the ground or a floor only, at the point clicked.
    Floor,
    /// Above the clicked point by this many units; on a wall, out from it by the same.
    Above(f32),
    /// Out from the clicked surface by this many units, pointing away from it.
    Surface(f32),
    /// An invisible box standing on the clicked floor, this wide, deep and high (Source units): a brush
    /// entity the game feels, not sees.
    Zone([f32; 3]),
    /// A panel this wide and high hung flat on the clicked wall, its middle at the click.
    Wall([f32; 2]),
}

pub struct Kind {
    pub key: &'static str,
    pub class: &'static str,
    pub label: &'static str,
    /// What it does in the game, one line.
    pub what: &'static str,
    pub icon: Icon,
    pub mount: Mount,
    pub keys: &'static [(&'static str, &'static str)],
    /// Which section of «Игровые объекты» it stands in (`GROUPS`).
    pub group: &'static str,
    /// Classes of the same kind a beginner picks between, with their words; the first is `class`.
    pub variants: &'static [(&'static str, &'static str)],
}

/// Sections of the catalogue «Объекты», by what the things do. «light» and «props» also lead to the light tool
/// and the model catalogue; «other» ends with «Любой объект игры».
pub static GROUPS: &[(&str, &str)] = &[
    ("player", "Игрок и появление"),
    ("light", "Свет"),
    ("props", "Предметы и модели"),
    ("npc", "Существа"),
    ("weapons", "Оружие и припасы"),
    ("sound", "Звук"),
    ("zones", "Области и срабатывания"),
    ("doors", "Двери и кнопки"),
    ("fire", "Огонь, дым, пар, искры"),
    ("rope", "Верёвки и провода"),
    ("text", "Надписи"),
    ("glass", "Зеркала и экраны"),
    ("other", "Прочее"),
];

/// A thing of any class from the game's descriptions: «Любой объект игры».
pub const OTHER: &str = "other";

/// Kinds of the «Двери и кнопки» section: a click puts a block of the kind's size and makes it this mechanism
/// (`mech::MECHS`), one step.
pub fn mech_of(k: &Kind) -> Option<&'static str> {
    k.key.strip_prefix("mech_")
}

/// A box size turned by `yaw` to the nearest quarter: a door turned 90° is deep where it was wide.
pub fn turned(size: [f32; 3], yaw: f32) -> [f32; 3] {
    if ((yaw / 90.0).round() as i64).rem_euclid(2) == 1 { [size[1], size[0], size[2]] } else { size }
}

/// Sound a new «Звук в точке» starts with: a base-game file with loop points.
pub const DEFAULT_SOUND: &str = "ambient/water/water_flow_loop1.wav";

/// ambient_generic flags.
pub const SF_SOUND_EVERYWHERE: u32 = 1;
pub const SF_SOUND_START_SILENT: u32 = 16;
pub const SF_SOUND_NOT_LOOPED: u32 = 32;

pub static KINDS: &[Kind] = &[
    Kind {
        key: "spawn",
        class: "info_player_start",
        label: "Точка появления игрока",
        what: "Здесь игрок появляется на карте; стрелка — куда он смотрит.",
        icon: Icon::EntSpawn,
        mount: Mount::Feet,
        keys: &[("spawnflags", "0")],
        group: "player",
        variants: &[],
    },
    Kind {
        key: "sound",
        class: "ambient_generic",
        label: "Звук в точке",
        what: "Звучит вокруг этой точки: ближе — громче. Шар показывает, докуда слышно.",
        icon: Icon::EntSound,
        mount: Mount::Above(16.0),
        keys: &[("health", "10"), ("pitch", "100"), ("pitchstart", "100"), ("radius", "1250"), ("spawnflags", "0")],
        group: "sound",
        variants: &[],
    },
    Kind {
        key: "fire",
        class: "env_fire",
        label: "Огонь",
        what: "Горит без конца, светится и обжигает того, кто в него встанет.",
        icon: Icon::EntFire,
        mount: Mount::Floor,
        // 1 burns for ever, 4 starts lit, 16 stays where it stands: without it the game drops the fire to
        // whatever is below when it lights (base.fgd, env_fire)
        keys: &[("firesize", "64"), ("fireattack", "4"), ("firetype", "0"), ("health", "30"), ("ignitionpoint", "32"), ("damagescale", "1.0"), ("spawnflags", "21")],
        group: "fire",
        variants: &[],
    },
    Kind {
        key: "smoke",
        class: "env_smokestack",
        label: "Дым",
        what: "Столб дыма поднимается и тает в воздухе: костёр, труба, пожарище.",
        icon: Icon::EntSmoke,
        mount: Mount::Above(0.0),
        keys: &[
            ("InitialState", "1"),
            ("BaseSpread", "20"),
            ("SpreadSpeed", "15"),
            ("Speed", "30"),
            ("StartSize", "20"),
            ("EndSize", "30"),
            ("Rate", "20"),
            ("JetLength", "180"),
            ("WindAngle", "0"),
            ("WindSpeed", "0"),
            ("SmokeMaterial", "particle/SmokeStack.vmt"),
            ("twist", "0"),
            ("roll", "0"),
            ("rendercolor", "255 255 255"),
            ("renderamt", "255"),
        ],
        group: "fire",
        variants: &[],
    },
    Kind {
        key: "steam",
        class: "env_steam",
        label: "Пар",
        what: "Струя пара бьёт по стрелке: из трубы, котла, щели в стене.",
        icon: Icon::EntSteam,
        mount: Mount::Surface(2.0),
        keys: &[
            ("InitialState", "1"),
            ("type", "0"),
            ("SpreadSpeed", "15"),
            ("Speed", "120"),
            ("StartSize", "10"),
            ("EndSize", "25"),
            ("Rate", "26"),
            ("JetLength", "80"),
            ("rollspeed", "8"),
            ("rendercolor", "255 255 255"),
            ("renderamt", "255"),
            ("spawnflags", "0"),
        ],
        group: "fire",
        variants: &[],
    },
    Kind {
        key: "spark",
        class: "env_spark",
        label: "Искры",
        what: "То и дело сыплет искрами с треском: оборванный провод, сломанный фонарь.",
        icon: Icon::EntSpark,
        mount: Mount::Surface(2.0),
        // 64 — искрит с начала; без паузы (MaxDelay 0) искры шли бы десять раз в секунду
        keys: &[("MaxDelay", "2"), ("Magnitude", "1"), ("TrailLength", "1"), ("spawnflags", "64")],
        group: "fire",
        variants: &[],
    },
    Kind {
        key: "glow",
        class: "env_sprite",
        label: "Свечение",
        what: "Светящееся пятно без настоящего света: огонёк в окне, у фонаря, гнилушка.",
        icon: Icon::EntSprite,
        mount: Mount::Surface(8.0),
        keys: &[
            ("model", "sprites/glow01.vmt"),
            ("rendermode", "9"),
            ("rendercolor", "255 190 120"),
            ("renderamt", "255"),
            ("scale", "0.5"),
            ("GlowProxySize", "2"),
            ("framerate", "10"),
            ("HDRColorScale", "1"),
            ("spawnflags", "1"),
        ],
        group: "light",
        variants: &[],
    },
    Kind {
        key: "cubemap",
        class: "env_cubemap",
        label: "Точка отражений",
        what: "Металл, стекло и вода рядом отражают то, что видно отсюда. Одна на комнату или у воды, на высоте глаз.",
        icon: Icon::EntCubemap,
        mount: Mount::Above(64.0),
        keys: &[("cubemapsize", "0"), ("sides", "")],
        group: "light",
        variants: &[],
    },
    Kind {
        key: "weapon",
        class: "weapon_smg1",
        label: "Оружие",
        what: "Лежит на земле; игрок подбирает его, проходя рядом.",
        icon: Icon::EntWeapon,
        mount: Mount::Floor,
        keys: &[("spawnflags", "0")],
        group: "weapons",
        variants: &[
            ("weapon_smg1", "пистолет-пулемёт"),
            ("weapon_pistol", "пистолет"),
            ("weapon_357", "револьвер"),
            ("weapon_shotgun", "дробовик"),
            ("weapon_ar2", "импульсная винтовка"),
            ("weapon_crossbow", "арбалет"),
            ("weapon_rpg", "ракетница"),
            ("weapon_frag", "граната"),
            ("weapon_crowbar", "монтировка"),
            ("weapon_stunstick", "дубинка"),
            ("weapon_physcannon", "грави-пушка"),
        ],
    },
    Kind {
        key: "ammo",
        class: "item_ammo_smg1",
        label: "Патроны",
        what: "Коробка патронов: игрок подбирает её, если у него есть такое оружие.",
        icon: Icon::EntAmmo,
        mount: Mount::Floor,
        keys: &[("spawnflags", "0")],
        group: "weapons",
        variants: &[
            ("item_ammo_smg1", "к пистолету-пулемёту"),
            ("item_ammo_pistol", "к пистолету"),
            ("item_ammo_357", "к револьверу"),
            ("item_box_buckshot", "к дробовику"),
            ("item_ammo_ar2", "к импульсной винтовке"),
            ("item_ammo_crossbow", "стрелы к арбалету"),
            ("item_rpg_round", "ракета"),
            ("item_ammo_smg1_grenade", "подствольная граната"),
        ],
    },
    Kind {
        key: "health",
        class: "item_healthkit",
        label: "Аптечка",
        what: "Лечит игрока, который её подберёт.",
        icon: Icon::EntHealth,
        mount: Mount::Floor,
        keys: &[("spawnflags", "0")],
        group: "weapons",
        variants: &[("item_healthkit", "большая: +25 здоровья"), ("item_healthvial", "малая: +10 здоровья")],
    },
    Kind {
        key: "armor",
        class: "item_battery",
        label: "Броня",
        what: "Батарея костюма: прибавляет игроку 15 брони.",
        icon: Icon::EntArmor,
        mount: Mount::Floor,
        keys: &[("spawnflags", "0")],
        group: "weapons",
        variants: &[],
    },
    Kind {
        key: "charger",
        class: "item_healthcharger",
        label: "Зарядник на стене",
        what: "Висит на стене; игрок жмёт «Использовать» и лечится или заряжает броню.",
        icon: Icon::EntCharger,
        mount: Mount::Surface(0.0),
        keys: &[("spawnflags", "0")],
        group: "weapons",
        variants: &[("item_healthcharger", "здоровья"), ("item_suitcharger", "брони")],
    },
    Kind {
        key: "npc",
        class: "npc_citizen",
        label: "Житель или существо",
        what: "Живёт своей жизнью: ходит, говорит, нападает или убегает — каждый по-своему.",
        icon: Icon::EntNpc,
        mount: Mount::Floor,
        keys: &[("spawnflags", "0")],
        group: "npc",
        variants: &[
            ("npc_citizen", "житель"),
            ("npc_combine_s", "солдат Альянса"),
            ("npc_metropolice", "полицейский"),
            ("npc_zombie", "зомби"),
            ("npc_fastzombie", "быстрый зомби"),
            ("npc_headcrab", "хедкраб"),
            ("npc_antlion", "муравьиный лев"),
            ("npc_crow", "ворона"),
            ("npc_pigeon", "голубь"),
        ],
    },
    Kind {
        key: "teleport",
        class: "trigger_teleport",
        label: "Телепорт",
        what: "Кто войдёт в зону, тут же окажется у выхода. Выход — отдельная точка, её можно перенести куда угодно.",
        icon: Icon::EntTeleport,
        mount: Mount::Zone([64.0, 64.0, 96.0]),
        keys: &[("spawnflags", "1"), ("StartDisabled", "0")],
        group: "zones",
        variants: &[],
    },
    Kind {
        key: "hurt",
        class: "trigger_hurt",
        label: "Опасная зона",
        what: "Ранит того, кто в ней стоит: огонь, ток, яд, пропасть.",
        icon: Icon::EntHurt,
        mount: Mount::Zone([128.0, 128.0, 64.0]),
        keys: &[("spawnflags", "1"), ("StartDisabled", "0"), ("damage", "10"), ("damagecap", "20"), ("damagetype", "0"), ("damagemodel", "0"), ("nodmgforce", "0")],
        group: "zones",
        variants: &[],
    },
    Kind {
        key: "push",
        class: "trigger_push",
        label: "Толкающая зона",
        what: "Толкает игрока по стрелке: ветер, батут, течение.",
        icon: Icon::EntPush,
        mount: Mount::Zone([128.0, 128.0, 128.0]),
        keys: &[("spawnflags", "1"), ("StartDisabled", "0"), ("speed", "400"), ("alternateticksfix", "0")],
        group: "zones",
        variants: &[],
    },
    Kind {
        key: "message",
        class: "point_message",
        label: "Надпись в воздухе",
        what: "Текст висит в этой точке; его видно, когда подойдёшь близко.",
        icon: Icon::EntText,
        mount: Mount::Above(48.0),
        keys: &[("message", "Надпись"), ("radius", "256"), ("developeronly", "0"), ("spawnflags", "0")],
        group: "text",
        variants: &[],
    },
    Kind {
        key: "hint",
        class: "trigger_multiple",
        label: "Подсказка в зоне",
        what: "Кто войдёт в зону, увидит на экране текст: «Найди ключ», «Сюда».",
        icon: Icon::EntHint,
        mount: Mount::Zone([128.0, 128.0, 96.0]),
        keys: &[("spawnflags", "1"), ("StartDisabled", "0"), ("wait", "5")],
        group: "text",
        variants: &[],
    },
    // a block of this size (wide, deep, high) made into the mechanism after `mech_`; any block becomes one in its card
    Kind {
        key: "mech_slide",
        class: "func_door",
        label: "Дверь, которая едет",
        what: "Уезжает вверх, когда игрок нажмёт E: ворота, решётка. Куда едет — в её карточке.",
        icon: Icon::EntDoorSlide,
        mount: Mount::Zone([64.0, 8.0, 112.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_swing",
        class: "func_door_rotating",
        label: "Дверь на петлях",
        what: "Поворачивается на петлях, когда игрок нажмёт E: дверь, калитка, ворота.",
        icon: Icon::EntDoorSwing,
        mount: Mount::Zone([64.0, 8.0, 112.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_button",
        class: "func_button",
        label: "Кнопка",
        what: "Игрок нажимает E, глядя на неё; что она делает — в её карточке, «Что происходит».",
        icon: Icon::EntButton,
        mount: Mount::Zone([16.0, 16.0, 48.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_lever",
        class: "func_rot_button",
        label: "Рычаг",
        what: "Нажали E — рычаг повернулся: «включили»; ещё раз — назад.",
        icon: Icon::MechLever,
        mount: Mount::Zone([8.0, 8.0, 48.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_mover",
        class: "func_movelinear",
        label: "Подвижная платформа",
        what: "Едет из одного места в другое по сигналу кнопки или зоны.",
        icon: Icon::EntMover,
        mount: Mount::Zone([128.0, 128.0, 16.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_spin",
        class: "func_rotating",
        label: "Крутится",
        what: "Крутится всё время: вентилятор, лопасти, мельница.",
        icon: Icon::MechSpin,
        mount: Mount::Zone([96.0, 8.0, 96.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    Kind {
        key: "mech_break",
        class: "func_breakable",
        label: "Ломается",
        what: "Разлетается на куски от ударов, выстрелов и взрывов: доски, ящик, окно.",
        icon: Icon::EntBreak,
        mount: Mount::Zone([64.0, 64.0, 64.0]),
        keys: &[],
        group: "doors",
        variants: &[],
    },
    // a brush of its own, see `mirror`
    Kind {
        key: "mirror",
        class: crate::mirror::CLASS,
        label: "Зеркало",
        what: "Висит на стене и отражает комнату, вещи и других игроков. Видно в игре, после сборки.",
        icon: Icon::EntMirror,
        mount: Mount::Wall(crate::mirror::SIZE),
        keys: &[],
        group: "glass",
        variants: &[],
    },
    // a brush and a camera of their own, see `screen`
    Kind {
        key: "camera_screen",
        class: crate::screen::CLASS,
        label: "Экран с камеры",
        what: "Экран на стене показывает, что видит камера в другом месте карты. Видно в игре, после сборки.",
        icon: Icon::EntCameraScreen,
        mount: Mount::Wall(crate::screen::SIZE),
        keys: &[],
        group: "glass",
        variants: &[],
    },
    // put down by clicks of its own, see `ui::rope`
    Kind {
        key: "rope",
        class: "move_rope",
        label: "Верёвка",
        what: "Верёвка, провод, цепь или трос между двумя точками; провисает, как в игре.",
        icon: Icon::EntRope,
        mount: Mount::Floor,
        keys: &[],
        group: "rope",
        variants: &[],
    },
];

pub fn kind(key: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.key == key)
}

/// The kind whose variants include `class`, with the variant's words.
pub fn variant_of(class: &str) -> Option<(&'static Kind, &'static str)> {
    KINDS.iter().find_map(|k| k.variants.iter().find(|(c, _)| c.eq_ignore_ascii_case(class)).map(|(_, w)| (k, *w)))
}

/// Keys a variant needs besides its kind's: the soldier and the policeman come armed.
pub fn variant_keys(class: &str) -> &'static [(&'static str, &'static str)] {
    match class {
        "npc_combine_s" => &[("additionalequipment", "weapon_smg1"), ("NumGrenades", "5"), ("model", "models/combine_soldier.mdl")],
        "npc_metropolice" => &[("additionalequipment", "weapon_stunstick")],
        "npc_citizen" => &[("citizentype", "0")],
        _ => &[],
    }
}

/// Keys the variants of a kind set that another variant does not take: dropped on the way between them.
pub fn variant_only_keys() -> impl Iterator<Item = &'static str> {
    ["additionalequipment", "NumGrenades", "model", "citizentype"].into_iter()
}

/// Map-name words for the names a zone kind gives its parts.
pub fn zone_word(key: &str) -> &'static str {
    match key {
        "teleport" => "Телепорт",
        "hint" => "Подсказка",
        "hurt" => "Опасная зона",
        "push" => "Толкающая зона",
        _ => "Зона",
    }
}

/// How far the exit of a new teleport stands ahead of its zone, Source units.
pub const TELEPORT_REACH: f32 = 256.0;

/// The point a new teleport sends to: `TELEPORT_REACH` along `yaw` from the bottom centre of its zone.
pub fn teleport_exit(bottom: [f32; 3], yaw: f32) -> [f32; 3] {
    let (s, c) = yaw.to_radians().sin_cos();
    [bottom[0] + c * TELEPORT_REACH, bottom[1] + s * TELEPORT_REACH, bottom[2] + 1.0]
}

/// Keys of a game_text that shows `text` to whoever walks in, a few seconds, in the middle low on the screen.
pub fn hint_text_keys(text: &str) -> Vec<(String, String)> {
    [
        ("message", text),
        ("x", "-1"),
        ("y", "0.7"),
        ("effect", "0"),
        ("color", "255 236 170"),
        ("color2", "240 110 0"),
        ("fadein", "0.5"),
        ("fadeout", "0.5"),
        ("holdtime", "4"),
        ("fxtime", "0.25"),
        ("channel", "1"),
        ("spawnflags", "0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Classes Garry's Mod spawns players at; maps of other games carry their own.
pub fn is_spawn(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    c.starts_with("info_player_") || c == "gmod_player_start"
}

/// The player's box from the feet, Source units.
pub const HULL_HALF: f32 = 16.0;
pub const HULL_HEIGHT: f32 = 72.0;

/// Pick box of a point entity drawn as an icon, Bevy space around its origin: a spawn is the player's box.
pub fn marker_bounds(class: &str) -> (Vec3, Vec3) {
    if is_spawn(class) {
        (Vec3::new(-HULL_HALF, 0.0, -HULL_HALF), Vec3::new(HULL_HALF, HULL_HEIGHT, HULL_HALF))
    } else {
        (Vec3::splat(-8.0), Vec3::splat(8.0))
    }
}

/// Source angles that point a thing's forward along `n` (Bevy space).
pub fn angles_along(n: Vec3) -> [f32; 3] {
    let s = crate::scene::to_source(n.normalize_or(Vec3::Y));
    let pitch = -s[2].clamp(-1.0, 1.0).asin().to_degrees();
    let yaw = if s[0].abs() + s[1].abs() < 1e-4 { 0.0 } else { s[1].atan2(s[0]).to_degrees().rem_euclid(360.0) };
    [round1(pitch), round1(yaw), 0.0]
}

fn round1(v: f32) -> f32 {
    let r = (v * 10.0).round() / 10.0;
    if r == 0.0 { 0.0 } else { r }
}

/// Keyvalues of a new thing of `kind` at `origin` (Source units); `sound` for «Звук в точке».
pub fn new_thing(kind: &Kind, origin: [f32; 3], angles: [f32; 3], sound: Option<&str>) -> Ent {
    let mut e = Ent { kv: vec![("classname".into(), kind.class.into()), ("angles".into(), fmt_vec3(angles))], subs: String::new() };
    if kind.key == "sound" {
        e.set("message", sound.filter(|s| !s.trim().is_empty()).unwrap_or(DEFAULT_SOUND).to_string());
    }
    for (k, v) in kind.keys {
        e.set(k, v.to_string());
    }
    e.set("origin", fmt_vec3(origin));
    e
}

/// The keyvalues of `new_thing` besides class and origin, as the `place` command takes them.
pub fn place_kv(kind: &Kind, angles: [f32; 3], sound: Option<&str>) -> serde_json::Map<String, serde_json::Value> {
    let e = new_thing(kind, [0.0; 3], angles, sound);
    e.kv.into_iter().filter(|(k, _)| k != "classname" && k != "origin").map(|(k, v)| (k, serde_json::Value::String(v))).collect()
}

pub fn flags(e: &Ent) -> u32 {
    e.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).max(0) as u32
}

pub fn with_flag(f: u32, bit: u32, on: bool) -> u32 {
    if on { f | bit } else { f & !bit }
}

/// Whether a WAV repeats in the game: Source loops an ambient sound only when the file has a cue point
/// (or a sampler loop). `None` when the bytes are not a RIFF WAV (an MP3 never loops there).
pub fn wav_loops(b: &[u8]) -> Option<bool> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let mut at = 12usize;
    let mut found = false;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = b.get(at + 8..(at + 8).saturating_add(len).min(b.len())).unwrap_or(&[]);
        let count = body.get(0..4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).unwrap_or(0);
        // «smpl» keeps its loop count 28 bytes in
        let loops = body.get(28..32).map(|c| u32::from_le_bytes(c.try_into().unwrap())).unwrap_or(0);
        if (id == b"cue " && count > 0) || (id == b"smpl" && loops > 0) {
            found = true;
            break;
        }
        at += 8 + len + (len & 1);
    }
    Some(found)
}

// ------------------------------------------------------------------------------------------ the spawn check

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpawnTrouble {
    /// The feet are under the terrain.
    Buried,
    /// The player's box cuts into a solid block.
    InBlock,
    /// Something solid hangs lower than the player's height.
    LowCeiling,
}

impl SpawnTrouble {
    pub fn text(self) -> &'static str {
        match self {
            SpawnTrouble::Buried => "под землёй: игрок застрянет",
            SpawnTrouble::InBlock => "внутри блока: игрок застрянет",
            SpawnTrouble::LowCeiling => "потолок ниже роста игрока",
        }
    }
}

/// How deep the feet may go under the terrain at a corner of the box before it counts (the ground slopes).
const CORNER_BURY: f32 = 6.0;
const CENTRE_BURY: f32 = 2.0;
/// The box is checked this much smaller all round: a floor the feet stand on is not «inside».
const HULL_SLACK: f64 = 1.0;

/// Brush entities a player walks through.
fn passable(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    !matches!(
        c.as_str(),
        "func_detail" | "func_brush" | "func_wall" | "func_wall_toggle" | "func_door" | "func_door_rotating" | "func_breakable" | "func_movelinear" | "func_rotating" | "func_physbox" | "func_lod" | "func_tracktrain" | "func_train"
    )
}

/// Whether the box `lo..hi` cuts into the convex brush bounded by `planes` (outward normal, distance), all in
/// Source units. Boxes that only touch a face do not count.
pub fn box_in_brush(lo: [f64; 3], hi: [f64; 3], blo: [f64; 3], bhi: [f64; 3], planes: &[([f64; 3], f64)]) -> bool {
    if (0..3).any(|k| hi[k] <= blo[k] || lo[k] >= bhi[k]) {
        return false;
    }
    planes.iter().all(|(n, d)| {
        // the corner of the box farthest against the normal
        let p: f64 = (0..3).map(|k| n[k] * if n[k] >= 0.0 { lo[k] } else { hi[k] }).sum();
        p < d - 1e-3
    })
}

/// Flags of a model kept across a change of its class. The bits are from Garry's Mod `bin/base.fgd`:
/// prop_physics (BasePropPhysics) and prop_dynamic (prop_dynamic_base) share only BreakableProp's 16 and 32;
/// 64 and 256 mean different things in the two (gravity-gun motion / +USE output against hitbox render box /
/// collision off), so they are dropped on the way between them. prop_static has no flags: they are kept for the
/// way back.
pub fn prop_flags_after(flags: u32, from: &str, to: &str) -> u32 {
    let kind = |c: &str| {
        let c = c.to_ascii_lowercase();
        if c.starts_with("prop_physics") {
            1
        } else if c.starts_with("prop_dynamic") {
            2
        } else {
            0
        }
    };
    match (kind(from), kind(to)) {
        (1, 2) | (2, 1) => flags & !(64 | 256),
        _ => flags,
    }
}

/// Editor-only marker on a `prop_dynamic_override` deliberately placed in «Неподвижная» mode when
/// the model cannot be a native `prop_static`. Stripped from staged VMF before compilers run.
pub const STILL_KEY: &str = "rh_still";

/// Regular prop classes that «Как ведёт себя в игре» may switch between.
/// Specialized prop classes (`prop_door_rotating`, `prop_ragdoll`, `prop_vehicle_*`, `prop_detail`,
/// `prop_dynamic_ornament`, etc.) stay excluded so mode switching never clobbers their behavior.
pub fn is_regular_prop_class(class: &str) -> bool {
    matches!(
        class.to_ascii_lowercase().as_str(),
        "prop_static"
            | "prop_dynamic"
            | "prop_dynamic_override"
            | "prop_physics"
            | "prop_physics_multiplayer"
            | "prop_physics_override"
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StillConflict {
    Specialized,
    Animated,
    Named,
    Parented,
    Connected,
    Scripted,
}

impl StillConflict {
    pub fn reason(self) -> &'static str {
        match self {
            StillConflict::Specialized => "Особый тип объекта: режим неподвижной вещи ему не подходит",
            StillConflict::Animated => "У вещи задана анимация: уберите её, чтобы не потерять настройку",
            StillConflict::Named => "У вещи задано имя: на неё могут ссылаться события на карте",
            StillConflict::Parented => "Вещь привязана к родителю и должна двигаться вместе с ним",
            StillConflict::Connected => "У вещи есть связи с другими объектами на карте",
            StillConflict::Scripted => "К вещи подключён скрипт: режим неподвижной вещи может ему помешать",
        }
    }
}

fn kv_non_empty(e: &Ent, key: &str) -> bool {
    e.get(key).is_some_and(|v| !v.trim().is_empty())
}

fn kv_flag_on(e: &Ent, key: &str) -> bool {
    e.get(key).is_some_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    })
}

/// Reason why `e` must not be silently turned into a stationary prop, protecting existing
/// animation, I/O, hierarchy, scripts, and specialized prop classes.
pub fn still_conflict(e: &Ent) -> Option<StillConflict> {
    if !is_regular_prop_class(e.class()) {
        return Some(StillConflict::Specialized);
    }
    if kv_non_empty(e, "DefaultAnim")
        || kv_flag_on(e, "RandomAnimation")
        || kv_flag_on(e, "HoldAnimation")
        || kv_flag_on(e, "AnimateEveryFrame")
    {
        return Some(StillConflict::Animated);
    }
    if kv_non_empty(e, "targetname") {
        return Some(StillConflict::Named);
    }
    if kv_non_empty(e, "parentname") {
        return Some(StillConflict::Parented);
    }
    let conn = e.conn();
    if !crate::outputs::rows(&conn).is_empty() || conn.lines().map(str::trim).any(|l| l.starts_with('"')) {
        return Some(StillConflict::Connected);
    }
    if kv_non_empty(e, "vscripts") || kv_non_empty(e, "EntityScripts") || kv_non_empty(e, "thinkfunction") {
        return Some(StillConflict::Scripted);
    }
    None
}

/// True when `e` is a `prop_dynamic_override` deliberately marked as stationary by the editor
/// and free of conflicting animation, I/O, hierarchy, or script state.
pub fn is_still_override(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case("prop_dynamic_override")
        && e.get(STILL_KEY).is_some_and(|v| v.trim() == "1")
        && still_conflict(e).is_none()
}

/// True when `e` is in «Неподвижная» mode (either native `prop_static` or stationary `prop_dynamic_override`).
pub fn is_still_prop(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case("prop_static") || is_still_override(e)
}

fn kv_nonzero_int(e: &Ent, key: &str) -> bool {
    e.get(key)
        .and_then(|v| v.trim().parse::<i64>().ok())
        .is_some_and(|n| n != 0)
}

/// True when `e` carries a non-default per-instance bodygroup (`body` or `SetBodyGroup`).
pub fn has_nondefault_bodygroup(e: &Ent) -> bool {
    kv_nonzero_int(e, "body") || kv_nonzero_int(e, "SetBodyGroup")
}

/// True when `e` has a per-instance override absent from `prop_static` / BSP `sprp`
/// (non-default `body`/`SetBodyGroup`, non-normal `rendermode`/`renderfx`/`renderamt`,
/// `StartDisabled=1`, dynamic-only `solid` value, or `prop_dynamic*` collision-off spawnflag 256).
/// Scaled props, `skin`, `rendercolor`, standard `solid` (`0`/`2`/`6`), and material-slot swaps
/// stay native `prop_static` eligible.
pub fn needs_still_override_for_instance(e: &Ent) -> bool {
    if has_nondefault_bodygroup(e) {
        return true;
    }
    if kv_nonzero_int(e, "rendermode") || kv_nonzero_int(e, "renderfx") {
        return true;
    }
    if e.get("renderamt")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .is_some_and(|n| n != 255)
    {
        return true;
    }
    if kv_flag_on(e, "StartDisabled") {
        return true;
    }
    if let Some(solid) = e.get("solid").and_then(|v| v.trim().parse::<i64>().ok()) {
        if !matches!(solid, 0 | 2 | 6) {
            return true;
        }
    }
    if e.class().to_ascii_lowercase().starts_with("prop_dynamic") && (flags(e) & 256) != 0 {
        return true;
    }
    false
}

/// Whether the model alone can use native `prop_static` in «Неподвижная» mode.
pub fn can_native_static(info: &crate::scene::ModelInfo) -> bool {
    info.ok && info.static_prop && !info.physics_only
}

/// Whether `e` with `info` can use native `prop_static` in «Неподвижная» mode without losing
/// model or per-instance state.
pub fn can_native_static_ent(e: &Ent, info: &crate::scene::ModelInfo) -> bool {
    can_native_static(info) && !needs_still_override_for_instance(e)
}

/// Whether «Неподвижная» mode for `e` with `info` uses the stationary `prop_dynamic_override` fallback.
pub fn uses_still_override_ent(e: &Ent, info: &crate::scene::ModelInfo) -> bool {
    info.ok && (!can_native_static(info) || needs_still_override_for_instance(e))
}

/// Active mode index for «Как ведёт себя в игре»: 0 = Неподвижная, 1 = Можно толкать, 2 = Подвижная.
pub fn model_kind_now(e: &Ent) -> usize {
    let class = e.class().to_ascii_lowercase();
    if class == "prop_static" || is_still_override(e) {
        0
    } else if class.starts_with("prop_physics") {
        1
    } else {
        2
    }
}

/// Keeps `rh_still` coherent after keyvalue or class edits: only valid on an unconflicted
/// `prop_dynamic_override`.
pub fn sanitize_still_marker(e: &mut Ent) {
    if !e.class().eq_ignore_ascii_case("prop_dynamic_override") || still_conflict(e).is_some() {
        e.remove(STILL_KEY);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PropModePlan {
    pub class: String,
    pub kv: Option<serde_json::Map<String, serde_json::Value>>,
}

/// Computes the class and keyvalue patch for switching `e` to mode `target`
/// (`0` = Неподвижная, `1` = Можно толкать, `2` = Подвижная) without clobbering protected state.
pub fn model_kind_plan(
    e: &Ent,
    info: &crate::scene::ModelInfo,
    phy: Option<bool>,
    target: usize,
) -> Result<PropModePlan, &'static str> {
    if !is_regular_prop_class(e.class()) {
        return Err(StillConflict::Specialized.reason());
    }
    let from = e.class();
    let f = flags(e);
    let mut kv = serde_json::Map::new();
    let cls: &str = match target {
        0 => {
            if !info.ok {
                return Err("Модель не загрузилась: неподвижный режим недоступен");
            }
            if let Some(c) = still_conflict(e) {
                return Err(c.reason());
            }
            if can_native_static_ent(e, info) {
                if e.get(STILL_KEY).is_some() {
                    kv.insert(STILL_KEY.into(), serde_json::Value::Null);
                }
                "prop_static"
            } else {
                kv.insert(STILL_KEY.into(), serde_json::Value::String("1".into()));
                if e.get("DefaultAnim").is_some() {
                    kv.insert("DefaultAnim".into(), serde_json::Value::Null);
                }
                kv.insert("RandomAnimation".into(), serde_json::Value::String("0".into()));
                "prop_dynamic_override"
            }
        }
        1 => {
            if phy == Some(false) {
                return Err("У модели нет формы для столкновений: в игре её не сдвинуть");
            }
            if e.get(STILL_KEY).is_some() {
                kv.insert(STILL_KEY.into(), serde_json::Value::Null);
            }
            "prop_physics"
        }
        2 => {
            if e.get(STILL_KEY).is_some() {
                kv.insert(STILL_KEY.into(), serde_json::Value::Null);
            }
            if info.ok && info.physics_only {
                "prop_dynamic_override"
            } else {
                "prop_dynamic"
            }
        }
        _ => return Err("Неизвестный режим модели"),
    };
    let nf = prop_flags_after(f, from, cls);
    if nf != f {
        kv.insert("spawnflags".into(), serde_json::Value::String(nf.to_string()));
    }
    Ok(PropModePlan { class: cls.to_string(), kv: (!kv.is_empty()).then_some(kv) })
}

/// [`still_conflict`] for a thing whose name only rope ends use (`rope_name`, see
/// [`crate::rope::rope_only_name`]): that name is not a reason to refuse «Неподвижная», an end on a thing
/// that stands still needs no parent.
pub fn still_conflict_for(e: &Ent, rope_name: bool) -> Option<StillConflict> {
    if !rope_name {
        return still_conflict(e);
    }
    let mut bare = e.clone();
    bare.remove("targetname");
    still_conflict(&bare)
}

/// [`model_kind_plan`] for a thing whose name only rope ends use: «Неподвижная» drops that name too, and the
/// ends let go of it as a parent in the same step ([`crate::rope::follow`]); the ropes stay where they hang.
pub fn model_kind_plan_for(
    e: &Ent,
    rope_name: bool,
    info: &crate::scene::ModelInfo,
    phy: Option<bool>,
    target: usize,
) -> Result<PropModePlan, &'static str> {
    if !rope_name || target != 0 {
        return model_kind_plan(e, info, phy, target);
    }
    let mut bare = e.clone();
    bare.remove("targetname");
    let mut plan = model_kind_plan(&bare, info, phy, 0)?;
    plan.kv.get_or_insert_with(serde_json::Map::new).insert("targetname".into(), serde_json::Value::Null);
    Ok(plan)
}

/// What is wrong with a spawn at `origin` (Source units, the feet), if anything.
pub fn spawn_trouble(world: &World, origin: [f32; 3]) -> Option<SpawnTrouble> {
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let ed = world.resource::<crate::editor::Editor>();
    let in_block = |lo: [f64; 3], hi: [f64; 3]| {
        let Some(b) = brushes else { return false };
        b.info.iter().any(|(id, i)| {
            if i.geo.disp || i.geo.tools || i.geo.water || b.hidden.contains(id) || !box_in_brush(lo, hi, i.geo.lo, i.geo.hi, &i.geo.planes) {
                return false;
            }
            let class = match &i.owner {
                crate::doc::SolidOwner::World => None,
                crate::doc::SolidOwner::Entity(e) => ed.doc.get(*e).map(|e| e.class().to_string()),
                crate::doc::SolidOwner::New { kv, .. } => kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.clone()),
            };
            class.is_none_or(|c| !passable(&c))
        })
    };
    trouble_at(
        origin,
        |start| crate::ground::under_terrain(world, start, 4000.0).map(|h| h.0),
        in_block,
        |from, reach| ed.world_bvh.ray(from, Vec3::Y, reach).is_some(),
    )
}

/// The spawn check on its own: `buried` gives how far up the terrain surface is from a Bevy point inside it,
/// `in_block` whether a Source box cuts into a solid block, `ceiling` whether anything is within `reach` above.
fn trouble_at(origin: [f32; 3], buried: impl Fn(Vec3) -> Option<f32>, in_block: impl Fn([f64; 3], [f64; 3]) -> bool, ceiling: impl Fn(Vec3, f32) -> bool) -> Option<SpawnTrouble> {
    let feet = Vec3::from_array(crate::scene::to_bevy32(origin));
    // under the terrain: the middle, or a corner well under a slope
    let r = HULL_HALF - 2.0;
    for (k, (dx, dz)) in [(0.0, 0.0), (r, r), (-r, r), (r, -r), (-r, -r)].into_iter().enumerate() {
        if let Some(up) = buried(feet + Vec3::new(dx, 1.0, dz)) {
            if up + 1.0 > if k == 0 { CENTRE_BURY } else { CORNER_BURY } {
                return Some(SpawnTrouble::Buried);
            }
        }
    }
    let s = HULL_HALF as f64 - HULL_SLACK;
    let o = origin.map(|c| c as f64);
    if in_block([o[0] - s, o[1] - s, o[2] + HULL_SLACK], [o[0] + s, o[1] + s, o[2] + HULL_HEIGHT as f64 - HULL_SLACK]) {
        return Some(SpawnTrouble::InBlock);
    }
    if ceiling(feet + Vec3::Y, HULL_HEIGHT - 1.0) {
        return Some(SpawnTrouble::LowCeiling);
    }
    None
}

/// Where a spawn clicked at `at` (Bevy space) stands: the highest surface under its box, so no corner of the
/// feet is in a slope, plus a unit. `None` when nothing is under it.
pub fn spawn_feet(world: &World, at: Vec3) -> Option<Vec3> {
    let skip = HashSet::new();
    let r = HULL_HALF - 1.0;
    let start = at.y + HULL_HEIGHT * 0.5;
    let probe = |dx: f32, dz: f32| crate::ground::surface_at(world, at.x + dx, at.z + dz, start, HULL_HEIGHT, &skip).map(|s| s.y);
    let centre = probe(0.0, 0.0)?;
    let y = feet_y(centre, [(r, r), (-r, r), (r, -r), (-r, -r)].map(|(dx, dz)| probe(dx, dz)));
    Some(Vec3::new(at.x, y, at.z))
}

/// Feet height from the surface under the middle and under the corners of the box.
fn feet_y(centre: f32, corners: [Option<f32>; 4]) -> f32 {
    let mut y = centre;
    for s in corners.into_iter().flatten() {
        // a wall beside the spot is not ground to stand on
        if s > y && s - centre < HULL_HEIGHT * 0.5 {
            y = s;
        }
    }
    y.ceil() + 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], f64)> {
        vec![
            ([1.0, 0.0, 0.0], hi[0]),
            ([-1.0, 0.0, 0.0], -lo[0]),
            ([0.0, 1.0, 0.0], hi[1]),
            ([0.0, -1.0, 0.0], -lo[1]),
            ([0.0, 0.0, 1.0], hi[2]),
            ([0.0, 0.0, -1.0], -lo[2]),
        ]
    }

    /// A few convex blocks in Source units, with the probes the editor uses on a real map.
    struct Blocks(Vec<([f64; 3], [f64; 3], Vec<([f64; 3], f64)>)>);

    impl Blocks {
        fn add_box(&mut self, lo: [f64; 3], hi: [f64; 3]) {
            self.0.push((lo, hi, cube(lo, hi)));
        }

        /// Top of a block over (x, y): the lowest of its upward faces there.
        fn top(b: &([f64; 3], [f64; 3], Vec<([f64; 3], f64)>), x: f64, y: f64) -> Option<f64> {
            if x < b.0[0] || x > b.1[0] || y < b.0[1] || y > b.1[1] {
                return None;
            }
            b.2.iter().filter(|(n, _)| n[2] > 1e-6).map(|(n, d)| (d - n[0] * x - n[1] * y) / n[2]).reduce(f64::min)
        }

        /// The ground a probe from `start` down finds over (x, y).
        fn surface(&self, x: f64, y: f64, start: f64) -> Option<f32> {
            self.0.iter().filter_map(|b| Self::top(b, x, y)).filter(|z| *z <= start).reduce(f64::max).map(|z| z as f32)
        }

        /// Feet for a click over (x, y) on a surface at `z`, by the editor's rule.
        fn feet(&self, x: f64, y: f64, z: f64) -> [f32; 3] {
            let start = z + HULL_HEIGHT as f64 * 0.5;
            let r = (HULL_HALF - 1.0) as f64;
            let c = self.surface(x, y, start).unwrap();
            let y_ = feet_y(c, [(r, r), (-r, r), (r, -r), (-r, -r)].map(|(dx, dy)| self.surface(x + dx, y + dy, start)));
            [x as f32, y as f32, y_]
        }

        fn trouble(&self, o: [f32; 3]) -> Option<SpawnTrouble> {
            trouble_at(
                o,
                |_| None,
                |lo, hi| self.0.iter().any(|(blo, bhi, p)| box_in_brush(lo, hi, *blo, *bhi, p)),
                |from, reach| {
                    let s = crate::scene::to_source(from);
                    let (x, y, z) = (s[0] as f64, s[1] as f64, s[2] as f64);
                    self.0.iter().any(|(lo, hi, _)| x > lo[0] && x < hi[0] && y > lo[1] && y < hi[1] && lo[2] >= z && lo[2] <= z + reach as f64)
                },
            )
        }
    }

    #[test]
    fn no_false_alarm_on_stairs() {
        let mut b = Blocks(Vec::new());
        for i in 0..6 {
            b.add_box([32.0 * i as f64, -64.0, -16.0], [32.0 * i as f64 + 32.0, 64.0, 16.0 * (i + 1) as f64]);
        }
        for x in (8..180).step_by(5) {
            let x = x as f64;
            let z = b.surface(x, 0.0, 1000.0).unwrap() as f64;
            let o = b.feet(x, 0.0, z);
            assert_eq!(b.trouble(o), None, "click at x {x}, feet {o:?}");
        }
    }

    #[test]
    fn no_false_alarm_on_a_sloped_block() {
        // a ramp of 30°: the top face is z = x·tan 30°
        let (s, c) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
        let planes = vec![([-s, 0.0, c], 0.0), ([1.0, 0.0, 0.0], 300.0), ([0.0, 1.0, 0.0], 100.0), ([0.0, -1.0, 0.0], 100.0), ([0.0, 0.0, -1.0], 0.0)];
        let b = Blocks(vec![([0.0, -100.0, 0.0], [300.0, 100.0, 300.0 * s / c], planes)]);
        for x in (20..280).step_by(13) {
            let x = x as f64;
            let o = b.feet(x, 0.0, b.surface(x, 0.0, 1000.0).unwrap() as f64);
            assert_eq!(b.trouble(o), None, "click at x {x}, feet {o:?}");
        }
    }

    #[test]
    fn no_false_alarm_on_sloped_ground() {
        // terrain z = x / 2 (27°); the feet are raised to the highest corner, as `spawn_feet` does
        let ground = |x: f32| x * 0.5;
        let buried = |p: Vec3| {
            let s = crate::scene::to_source(p);
            let up = ground(s[0]) - s[2];
            (up > 0.0).then_some(up)
        };
        let r = HULL_HALF - 1.0;
        for x in (0..400).step_by(17) {
            let x = x as f32;
            let feet = feet_y(ground(x), [Some(ground(x + r)), Some(ground(x - r)), Some(ground(x + r)), Some(ground(x - r))]);
            assert_eq!(trouble_at([x, 0.0, feet], buried, |_, _| false, |_, _| false), None, "x {x}");
            // standing on the middle only, the uphill corners are well in the slope
            assert_eq!(trouble_at([x, 0.0, ground(x)], buried, |_, _| false, |_, _| false), Some(SpawnTrouble::Buried), "x {x}");
        }
    }

    #[test]
    fn close_to_a_wall_is_fine_and_in_it_is_not() {
        for (wall, want) in [(17.0, None), (16.0, None), (10.0, Some(SpawnTrouble::InBlock))] {
            let mut b = Blocks(Vec::new());
            b.add_box([-500.0, -500.0, -16.0], [500.0, 500.0, 0.0]);
            b.add_box([wall, -500.0, 0.0], [wall + 16.0, 500.0, 200.0]);
            let o = b.feet(0.0, 0.0, 0.0);
            assert_eq!(o[2], 1.0, "the top of the wall is not ground to stand on");
            assert_eq!(b.trouble(o), want, "wall at {wall}");
        }
    }

    #[test]
    fn thin_floor_above_a_room() {
        let mut b = Blocks(Vec::new());
        b.add_box([-500.0, -500.0, -16.0], [500.0, 500.0, 0.0]);
        b.add_box([-200.0, -200.0, 128.0], [200.0, 200.0, 136.0]);
        assert_eq!(b.trouble(b.feet(0.0, 0.0, 136.0)), None, "on the upper floor");
        assert_eq!(b.trouble(b.feet(0.0, 0.0, 0.0)), None, "in the room under it");
        let mut low = Blocks(Vec::new());
        low.add_box([-500.0, -500.0, -16.0], [500.0, 500.0, 0.0]);
        low.add_box([-200.0, -200.0, 64.0], [200.0, 200.0, 72.0]);
        // a block ceiling lower than a player cuts into the box first
        assert_eq!(low.trouble(low.feet(0.0, 0.0, 0.0)), Some(SpawnTrouble::InBlock));
        // a ceiling that is not a block (terrain, a model) is found by the ray up
        assert_eq!(trouble_at([0.0, 0.0, 1.0], |_| None, |_, _| false, |_, reach| reach > 60.0), Some(SpawnTrouble::LowCeiling));
    }

    #[test]
    fn model_flags_survive_a_change_of_kind() {
        // motion disabled and asleep stay; the gravity-gun bit would turn into «hitbox render box»
        assert_eq!(prop_flags_after(8 | 1 | 64, "prop_physics", "prop_dynamic"), 9);
        // «collision off» of a dynamic prop is «+USE output» for a physics one
        assert_eq!(prop_flags_after(256 | 16, "prop_dynamic", "prop_physics_multiplayer"), 16);
        assert_eq!(prop_flags_after(8 | 256, "prop_physics", "prop_static"), 8 | 256);
        assert_eq!(prop_flags_after(8, "prop_static", "prop_physics"), 8);
    }

    fn model_info(ok: bool, static_prop: bool, physics_only: bool) -> crate::scene::ModelInfo {
        crate::scene::ModelInfo {
            ok,
            static_prop,
            physics_only,
            pose_preview: crate::model::PosePreview::Pending,
            skins: 2,
            min: Vec3::ZERO,
            max: Vec3::ONE,
            rest_lift: 0.0,
            tris: 12,
            lods: 1,
            card_share: 0.0,
            error: None,
            textures: vec![],
            part_tex: vec![],
        }
    }

    fn apply_plan(e: &mut Ent, plan: &PropModePlan) {
        e.set("classname", plan.class.clone());
        crate::editor::fix_scale_key(e);
        if let Some(kv) = &plan.kv {
            for (k, v) in kv {
                if v.is_null() {
                    e.remove(k);
                } else if let Some(s) = v.as_str() {
                    e.set(k, s.to_string());
                } else {
                    e.set(k, v.to_string());
                }
            }
        }
        sanitize_still_marker(e);
    }

    #[test]
    fn still_mode_uses_native_static_or_stationary_dynamic_override_and_preserves_state() {
        let static_safe = model_info(true, true, false);
        let non_static = model_info(true, false, false);
        let phys_only = model_info(true, true, true);
        let broken = model_info(false, false, false);

        // Static-safe model with scale, skin, material swap, rendercolor and default fields uses native prop_static
        let mut e_safe = Ent {
            kv: vec![
                ("id".into(), "10".into()),
                ("classname".into(), "prop_dynamic".into()),
                ("model".into(), "models/props/rock.mdl".into()),
                ("origin".into(), "10 20 30".into()),
                ("angles".into(), "5 90 -10".into()),
                ("modelscale".into(), "1.5".into()),
                ("skin".into(), "1".into()),
                ("body".into(), "0".into()),
                ("SetBodyGroup".into(), "0".into()),
                ("rendermode".into(), "0".into()),
                ("renderfx".into(), "0".into()),
                ("renderamt".into(), "255".into()),
                ("rendercolor".into(), "200 180 160".into()),
                ("StartDisabled".into(), "0".into()),
                ("solid".into(), "6".into()),
                ("rh_mat0".into(), "models/props/rock>mypack/moss".into()),
            ],
            subs: String::new(),
        };
        assert!(can_native_static_ent(&e_safe, &static_safe));
        assert!(!uses_still_override_ent(&e_safe, &static_safe));
        let p = model_kind_plan(&e_safe, &static_safe, Some(true), 0).unwrap();
        assert_eq!(p.class, "prop_static");
        apply_plan(&mut e_safe, &p);
        assert_eq!(e_safe.class(), "prop_static");
        assert_eq!(e_safe.get(STILL_KEY), None);
        assert_eq!(e_safe.get("uniformscale"), Some("1.5"));
        assert_eq!(e_safe.get("modelscale"), None);
        assert_eq!(e_safe.get("rh_mat0"), Some("models/props/rock>mypack/moss"));
        assert_eq!(model_kind_now(&e_safe), 0);

        // Non-static model switches from prop_physics to stationary prop_dynamic_override,
        // omitting DefaultAnim when none was authored, preserving transform/skin/body/solid/slot swaps,
        // and dropping incompatible physics flags (64 | 256)
        let mut e_anim = Ent {
            kv: vec![
                ("id".into(), "11".into()),
                ("classname".into(), "prop_physics".into()),
                ("model".into(), "models/props/flag.mdl".into()),
                ("origin".into(), "100 -50 24".into()),
                ("angles".into(), "0 135 15".into()),
                ("modelscale".into(), "1.25".into()),
                ("skin".into(), "1".into()),
                ("body".into(), "2".into()),
                ("solid".into(), "6".into()),
                ("spawnflags".into(), (16 | 64 | 256).to_string()),
                ("rh_mat0".into(), "models/props/flag>mypack/cloth".into()),
            ],
            subs: String::new(),
        };
        let p = model_kind_plan(&e_anim, &non_static, Some(false), 0).unwrap();
        assert!(!p.kv.as_ref().unwrap().contains_key("DefaultAnim"));
        apply_plan(&mut e_anim, &p);
        assert_eq!(e_anim.class(), "prop_dynamic_override");
        assert_eq!(e_anim.get(STILL_KEY), Some("1"));
        assert_eq!(e_anim.get("DefaultAnim"), None);
        assert_eq!(e_anim.get("RandomAnimation"), Some("0"));
        assert_eq!(e_anim.get("origin"), Some("100 -50 24"));
        assert_eq!(e_anim.get("angles"), Some("0 135 15"));
        assert_eq!(e_anim.get("modelscale"), Some("1.25"));
        assert_eq!(e_anim.get("skin"), Some("1"));
        assert_eq!(e_anim.get("body"), Some("2"));
        assert_eq!(e_anim.get("solid"), Some("6"));
        assert_eq!(e_anim.get("spawnflags"), Some("16"));
        assert_eq!(e_anim.get("rh_mat0"), Some("models/props/flag>mypack/cloth"));
        assert!(is_still_override(&e_anim));
        assert_eq!(model_kind_now(&e_anim), 0);

        // Authored empty or whitespace-only DefaultAnim is explicitly removed via Null on transition
        for raw in ["", "   \t "] {
            let mut e_blank = Ent {
                kv: vec![
                    ("classname".into(), "prop_dynamic".into()),
                    ("model".into(), "models/props/flag.mdl".into()),
                    ("DefaultAnim".into(), raw.into()),
                ],
                subs: String::new(),
            };
            let p_blank = model_kind_plan(&e_blank, &non_static, Some(false), 0).unwrap();
            assert_eq!(p_blank.kv.as_ref().and_then(|m| m.get("DefaultAnim")), Some(&serde_json::Value::Null));
            apply_plan(&mut e_blank, &p_blank);
            assert_eq!(e_blank.get("DefaultAnim"), None);
            assert!(is_still_override(&e_blank));
        }

        // Save/reopen round-trip restores stationary mode cleanly
        let vmf = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\nentity\n{{\n{}}}\n",
            e_anim.kv.iter().map(|(k, v)| format!("\t\"{k}\" \"{v}\"\n")).collect::<String>()
        );
        let doc = crate::doc::Doc::from_text(std::path::PathBuf::from("still.vmf"), vmf).unwrap();
        let reopened = crate::doc::Doc::from_text(std::path::PathBuf::from("still.vmf"), doc.render()).unwrap();
        let got = reopened.get(11).unwrap();
        assert!(is_still_override(got));
        assert_eq!(model_kind_now(got), 0);

        // Switching non-static model back to «Подвижная» clears marker
        let p_dyn = model_kind_plan(&e_anim, &non_static, Some(false), 2).unwrap();
        apply_plan(&mut e_anim, &p_dyn);
        assert_eq!(e_anim.class(), "prop_dynamic");
        assert_eq!(e_anim.get(STILL_KEY), None);
        assert_eq!(model_kind_now(&e_anim), 2);
        // Without .phy, pushable mode is refused
        assert!(model_kind_plan(&e_anim, &non_static, Some(false), 1).is_err());

        // Physics-only model switches between stationary and ordinary dynamic override coherently
        let mut e_phys = Ent {
            kv: vec![
                ("id".into(), "12".into()),
                ("classname".into(), "prop_physics".into()),
                ("model".into(), "models/props/barrel.mdl".into()),
            ],
            subs: String::new(),
        };
        let p_still = model_kind_plan(&e_phys, &phys_only, Some(true), 0).unwrap();
        apply_plan(&mut e_phys, &p_still);
        assert_eq!(e_phys.class(), "prop_dynamic_override");
        assert_eq!(e_phys.get(STILL_KEY), Some("1"));
        assert_eq!(e_phys.get("DefaultAnim"), None);
        assert_eq!(model_kind_now(&e_phys), 0);

        let p_mov = model_kind_plan(&e_phys, &phys_only, Some(true), 2).unwrap();
        apply_plan(&mut e_phys, &p_mov);
        assert_eq!(e_phys.class(), "prop_dynamic_override");
        assert_eq!(e_phys.get(STILL_KEY), None);
        assert!(!is_still_override(&e_phys));
        assert_eq!(model_kind_now(&e_phys), 2);

        // Broken model refuses stationary mode
        assert!(model_kind_plan(&e_phys, &broken, Some(true), 0).is_err());
    }

    #[test]
    fn still_mode_instance_exceptions_use_dynamic_override_while_static_compatible_fields_stay_native() {
        let static_safe = model_info(true, true, false);
        let mk = |class: &str, extra: &[(&str, &str)]| Ent {
            kv: std::iter::once(("classname", class))
                .chain(std::iter::once(("model", "models/props/rock.mdl")))
                .chain(extra.iter().copied())
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            subs: String::new(),
        };

        // Positive cases: per-instance overrides absent from prop_static keep prop_dynamic_override
        for (class, extra) in [
            ("prop_dynamic", &[("body", "2")][..]),
            ("prop_dynamic", &[("SetBodyGroup", "1")][..]),
            ("prop_physics", &[("body", "3")][..]),
            ("prop_dynamic", &[("rendermode", "1"), ("renderamt", "128")][..]),
            ("prop_dynamic", &[("rendermode", "10")][..]),
            ("prop_dynamic", &[("renderfx", "4")][..]),
            ("prop_dynamic", &[("renderamt", "128")][..]),
            ("prop_dynamic", &[("StartDisabled", "1")][..]),
            ("prop_dynamic", &[("solid", "3")][..]),
            ("prop_dynamic", &[("spawnflags", "256")][..]),
        ] {
            let mut e = mk(class, extra);
            assert!(!can_native_static_ent(&e, &static_safe), "{class} {extra:?}");
            assert!(uses_still_override_ent(&e, &static_safe), "{class} {extra:?}");
            let p = model_kind_plan(&e, &static_safe, Some(true), 0).unwrap();
            assert_eq!(p.class, "prop_dynamic_override", "{class} {extra:?}");
            apply_plan(&mut e, &p);
            assert!(is_still_override(&e), "{class} {extra:?}");
            for (k, v) in extra {
                assert_eq!(e.get(k), Some(*v), "must preserve {k}");
            }
        }

        // Negative cases: compatible defaults, scale, skin, slot swaps, standard solid, and physics +USE flag stay prop_static
        for (class, extra) in [
            ("prop_dynamic", &[("modelscale", "1.75"), ("skin", "1"), ("rh_mat0", "a>b")][..]),
            ("prop_dynamic", &[("body", "0"), ("SetBodyGroup", "0"), ("solid", "0")][..]),
            ("prop_dynamic", &[("solid", "2"), ("rendercolor", "180 200 220")][..]),
            ("prop_dynamic", &[("rendermode", "0"), ("renderfx", "0"), ("renderamt", "255"), ("StartDisabled", "0")][..]),
            ("prop_physics", &[("spawnflags", "256")][..]),
        ] {
            let mut e = mk(class, extra);
            assert!(can_native_static_ent(&e, &static_safe), "{class} {extra:?}");
            assert!(!uses_still_override_ent(&e, &static_safe), "{class} {extra:?}");
            let p = model_kind_plan(&e, &static_safe, Some(true), 0).unwrap();
            assert_eq!(p.class, "prop_static", "{class} {extra:?}");
            apply_plan(&mut e, &p);
            assert_eq!(e.class(), "prop_static");
            assert_eq!(e.get(STILL_KEY), None);
        }
    }

    #[test]
    fn still_mode_protects_animated_named_parented_connected_scripted_and_specialized_props() {
        let non_static = model_info(true, false, false);
        let base = |extra: &[(&str, &str)], subs: &str| Ent {
            kv: std::iter::once(("classname", "prop_dynamic"))
                .chain(std::iter::once(("model", "models/props/x.mdl")))
                .chain(extra.iter().copied())
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
            subs: subs.into(),
        };

        assert_eq!(still_conflict(&base(&[("DefaultAnim", "idle")], "")), Some(StillConflict::Animated));
        assert_eq!(still_conflict(&base(&[("RandomAnimation", "1")], "")), Some(StillConflict::Animated));
        assert_eq!(still_conflict(&base(&[("HoldAnimation", "1")], "")), Some(StillConflict::Animated));
        assert_eq!(still_conflict(&base(&[("AnimateEveryFrame", "1")], "")), Some(StillConflict::Animated));
        assert_eq!(still_conflict(&base(&[("AnimateEveryFrame", "0")], "")), None);
        assert_eq!(still_conflict(&base(&[("targetname", "my_prop")], "")), Some(StillConflict::Named));
        assert_eq!(still_conflict(&base(&[("parentname", "train")], "")), Some(StillConflict::Parented));
        assert_eq!(
            still_conflict(&base(&[], "\tconnections\n\t{\n\t\t\"OnBreak\" \"relay,Trigger,,0,-1\"\n\t}\n")),
            Some(StillConflict::Connected)
        );
        assert_eq!(still_conflict(&base(&[("vscripts", "ai.nut")], "")), Some(StillConflict::Scripted));
        assert_eq!(still_conflict(&base(&[("EntityScripts", "ai.nut")], "")), Some(StillConflict::Scripted));
        assert_eq!(still_conflict(&base(&[("thinkfunction", "Think")], "")), Some(StillConflict::Scripted));

        for e in [
            base(&[("DefaultAnim", "walk")], ""),
            base(&[("AnimateEveryFrame", "1")], ""),
            base(&[("targetname", "gate")], ""),
            base(&[("parentname", "lift")], ""),
            base(&[], "\tconnections\n\t{\n\t\t\"OnUser1\" \"x,Kill,,0,-1\"\n\t}\n"),
            base(&[("vscripts", "s.nut")], ""),
        ] {
            assert!(model_kind_plan(&e, &non_static, Some(true), 0).is_err());
        }

        for special in ["prop_door_rotating", "prop_ragdoll", "prop_vehicle_jeep", "prop_detail", "prop_dynamic_ornament"] {
            assert!(!is_regular_prop_class(special), "{special}");
            let e = Ent { kv: vec![("classname".into(), special.into()), ("model".into(), "models/x.mdl".into())], subs: String::new() };
            assert_eq!(still_conflict(&e), Some(StillConflict::Specialized));
            assert!(model_kind_plan(&e, &non_static, Some(true), 0).is_err());
        }

        // Adding a conflicting key or changing class clears stale rh_still
        let mut frozen = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/x.mdl".into()),
                (STILL_KEY.into(), "1".into()),
                ("RandomAnimation".into(), "0".into()),
            ],
            subs: String::new(),
        };
        assert!(is_still_override(&frozen));
        frozen.set("DefaultAnim", "spin");
        sanitize_still_marker(&mut frozen);
        assert_eq!(frozen.get(STILL_KEY), None);
        assert_eq!(frozen.get("DefaultAnim"), Some("spin"));

        let mut frozen2 = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/x.mdl".into()),
                (STILL_KEY.into(), "1".into()),
                ("RandomAnimation".into(), "0".into()),
            ],
            subs: String::new(),
        };
        frozen2.set("AnimateEveryFrame", "1");
        sanitize_still_marker(&mut frozen2);
        assert_eq!(frozen2.get(STILL_KEY), None);
        assert_eq!(frozen2.get("AnimateEveryFrame"), Some("1"));
    }

    #[test]
    fn a_box_standing_on_a_floor_is_not_inside_it() {
        let (blo, bhi) = ([-100.0, -100.0, -16.0], [100.0, 100.0, 0.0]);
        let p = cube(blo, bhi);
        assert!(!box_in_brush([-15.0, -15.0, 1.0], [15.0, 15.0, 71.0], blo, bhi, &p));
        assert!(!box_in_brush([-15.0, -15.0, 0.0], [15.0, 15.0, 72.0], blo, bhi, &p));
        assert!(box_in_brush([-15.0, -15.0, -4.0], [15.0, 15.0, 68.0], blo, bhi, &p));
    }

    #[test]
    fn a_wedge_cuts_only_on_its_slope_side() {
        // a ramp rising along x: the top face is the plane z = x (normal (-1, 0, 1)/√2)
        let k = std::f64::consts::FRAC_1_SQRT_2;
        let (blo, bhi) = ([0.0, -100.0, 0.0], [100.0, 100.0, 100.0]);
        let planes = vec![([-k, 0.0, k], 0.0), ([1.0, 0.0, 0.0], 100.0), ([0.0, 1.0, 0.0], 100.0), ([0.0, -1.0, 0.0], 100.0), ([0.0, 0.0, -1.0], 0.0)];
        // above the slope at x = 20..50: the slope is at most 50 high there, the box starts at 60
        assert!(!box_in_brush([20.0, -10.0, 60.0], [50.0, 10.0, 130.0], blo, bhi, &planes));
        assert!(box_in_brush([20.0, -10.0, 30.0], [50.0, 10.0, 100.0], blo, bhi, &planes));
    }

    #[test]
    fn spawn_classes() {
        for c in ["info_player_start", "INFO_PLAYER_DEATHMATCH", "info_player_terrorist", "gmod_player_start"] {
            assert!(is_spawn(c), "{c}");
        }
        assert!(!is_spawn("info_target"));
        let (lo, hi) = marker_bounds("info_player_start");
        assert_eq!((lo.y, hi.y), (0.0, 72.0));
    }

    #[test]
    fn angles_point_along_a_normal() {
        // straight up is pitch -90 in Source
        assert_eq!(angles_along(Vec3::Y)[0], -90.0);
        // Bevy -Z is Source +Y: yaw 90
        let a = angles_along(Vec3::NEG_Z);
        assert_eq!((a[0], a[1]), (0.0, 90.0));
        let back = crate::scene::view_dir(a[0], a[1]);
        assert!((back - Vec3::NEG_Z).length() < 1e-3);
    }

    #[test]
    fn every_kind_has_working_keys() {
        for k in KINDS {
            let e = new_thing(k, [1.0, 2.0, 3.0], [0.0, 90.0, 0.0], None);
            assert_eq!(e.class(), k.class);
            assert_eq!(e.get("origin"), Some("1 2 3"));
            assert!(!k.what.is_empty() && k.what.chars().count() < 120, "{}", k.key);
        }
        let s = new_thing(kind("sound").unwrap(), [0.0; 3], [0.0; 3], None);
        assert_eq!(s.get("message"), Some(DEFAULT_SOUND));
        // plays at once and repeats
        assert_eq!(flags(&s) & (SF_SOUND_START_SILENT | SF_SOUND_NOT_LOOPED), 0);
        let kv = place_kv(kind("steam").unwrap(), [-90.0, 0.0, 0.0], None);
        assert_eq!(kv["angles"], "-90 0 0");
        assert!(!kv.contains_key("classname") && !kv.contains_key("origin"));
        assert_eq!(with_flag(64, 16, true), 80);
        assert_eq!(with_flag(80, 16, false), 64);
    }

    #[test]
    fn doors_and_buttons_are_mechanisms_and_every_kind_has_a_section() {
        for k in KINDS {
            assert!(GROUPS.iter().any(|(g, _)| *g == k.group), "{} in no section", k.key);
            if let Some(m) = mech_of(k) {
                let mech = crate::mech::mech(m).unwrap_or_else(|| panic!("{m} is no mechanism"));
                assert_eq!(mech.class, k.class, "{m}");
                assert!(matches!(k.mount, Mount::Zone(_)), "{m} is put as a block");
            }
        }
        assert_eq!(turned([64.0, 8.0, 112.0], 90.0), [8.0, 64.0, 112.0]);
        assert_eq!(turned([64.0, 8.0, 112.0], 180.0), [64.0, 8.0, 112.0]);
        assert_eq!(turned([64.0, 8.0, 112.0], -90.0), [8.0, 64.0, 112.0]);
    }

    fn wav(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
        let mut body = b"WAVE".to_vec();
        for (id, data) in chunks {
            body.extend_from_slice(*id);
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn a_wav_loops_only_with_a_cue_or_a_sampler_loop() {
        let fmt = (b"fmt ", vec![0u8; 16]);
        let data = (b"data", vec![0u8; 9]);
        assert_eq!(wav_loops(&wav(&[fmt.clone(), data.clone()])), Some(false));
        let mut cue = 1u32.to_le_bytes().to_vec();
        cue.extend(vec![0u8; 24]);
        assert_eq!(wav_loops(&wav(&[fmt.clone(), data.clone(), (b"cue ", cue)])), Some(true));
        let mut smpl = vec![0u8; 28];
        smpl.extend(1u32.to_le_bytes());
        smpl.extend(vec![0u8; 28]);
        assert_eq!(wav_loops(&wav(&[fmt, data, (b"smpl", smpl)])), Some(true));
        assert_eq!(wav_loops(b"ID3\x03mp3"), None);
    }
}

/// The model the game draws for a game object that has one (weapons, ammo, kits, chargers, people); the
/// editor shows it in place of a marker. A person's own `model` key wins.
pub fn world_model(e: &crate::doc::Ent) -> Option<String> {
    let c = e.class().to_ascii_lowercase();
    if c.starts_with("npc_") {
        if let Some(m) = e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".mdl")) {
            return Some(m.replace('\\', "/").to_ascii_lowercase());
        }
    }
    let m = match c.as_str() {
        "weapon_smg1" => "models/weapons/w_smg1.mdl",
        "weapon_shotgun" => "models/weapons/w_shotgun.mdl",
        "weapon_pistol" => "models/weapons/w_pistol.mdl",
        "weapon_357" => "models/weapons/w_357.mdl",
        "weapon_ar2" => "models/weapons/w_irifle.mdl",
        "weapon_crossbow" => "models/weapons/w_crossbow.mdl",
        "weapon_rpg" => "models/weapons/w_rocket_launcher.mdl",
        "weapon_frag" => "models/weapons/w_grenade.mdl",
        "weapon_crowbar" => "models/weapons/w_crowbar.mdl",
        "weapon_stunstick" => "models/weapons/w_stunbaton.mdl",
        "weapon_physcannon" => "models/weapons/w_physics.mdl",
        "weapon_slam" => "models/weapons/w_slam.mdl",
        "weapon_bugbait" => "models/weapons/w_bugbait.mdl",
        "item_ammo_pistol" | "item_ammo_pistol_large" => "models/items/boxsrounds.mdl",
        "item_ammo_smg1" | "item_ammo_smg1_large" => "models/items/boxmrounds.mdl",
        "item_ammo_ar2" | "item_ammo_ar2_large" => "models/items/combine_rifle_cartridge01.mdl",
        "item_ammo_357" | "item_ammo_357_large" => "models/items/357ammo.mdl",
        "item_box_buckshot" => "models/items/boxbuckshot.mdl",
        "item_ammo_crossbow" => "models/items/crossbowrounds.mdl",
        "item_rpg_round" => "models/weapons/w_missile_closed.mdl",
        "item_ammo_smg1_grenade" => "models/items/ar2_grenade.mdl",
        "item_ammo_ar2_altfire" => "models/items/combine_rifle_ammo01.mdl",
        "item_healthkit" => "models/items/healthkit.mdl",
        "item_healthvial" => "models/healthvial.mdl",
        "item_battery" => "models/items/battery.mdl",
        "item_healthcharger" => "models/props_combine/health_charger001.mdl",
        "item_suitcharger" => "models/props_combine/suit_charger001.mdl",
        "npc_citizen" => "models/humans/group01/male_07.mdl",
        "npc_zombie" => "models/zombie/classic.mdl",
        "npc_fastzombie" => "models/zombie/fast.mdl",
        "npc_poisonzombie" => "models/zombie/poison.mdl",
        "npc_zombine" => "models/zombie/zombie_soldier.mdl",
        "npc_headcrab" => "models/headcrabclassic.mdl",
        "npc_combine_s" => "models/combine_soldier.mdl",
        "npc_metropolice" => "models/police.mdl",
        "npc_antlion" => "models/antlion.mdl",
        "npc_antlionguard" => "models/antlion_guard.mdl",
        "npc_barney" => "models/barney.mdl",
        "npc_alyx" => "models/alyx.mdl",
        "npc_kleiner" => "models/kleiner.mdl",
        "npc_eli" => "models/eli.mdl",
        "npc_monk" => "models/monk.mdl",
        "npc_vortigaunt" => "models/vortigaunt.mdl",
        "npc_dog" => "models/dog.mdl",
        "npc_crow" => "models/crow.mdl",
        "npc_pigeon" => "models/pigeon.mdl",
        "npc_manhack" => "models/manhack.mdl",
        "npc_rollermine" => "models/roller.mdl",
        "npc_turret_floor" => "models/combine_turrets/floor_turret.mdl",
        _ => return None,
    };
    Some(m.to_string())
}