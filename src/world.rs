//! «Мир»: the map's atmosphere — moon, fog, sky and the rest of the night — read for the panel and edited
//! as ordinary keyvalue edits of their entities, so every change is one undo step, saves through the
//! lossless writer and replays from the owner's edit records like any other entity change.
//!
//! The moon is three entities that must agree: light_environment lights the world (vrad), env_sun draws
//! the disc, shadow_control aims the dynamic shadows. A direction change writes all three in one step.

use std::collections::BTreeMap;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Ent, fmt_num};
use crate::editor::{self, Editor};

pub struct Part {
    pub code: &'static str,
    pub class: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    /// When the game shows a change of it.
    pub in_game: &'static str,
}

pub const AFTER_LIGHT: &str = "видно в игре после сборки света";
pub const AT_ONCE: &str = "видно в игре сразу, без сборки света";
pub const GAME_ONLY: &str = "в окне не видно, в игре — сразу";

pub static PARTS: &[Part] = &[
    Part { code: "moon", class: "light_environment", title: "Луна", about: "Светит на всю карту с одной стороны и кладёт тени; рассеянный свет подсвечивает тень", in_game: AFTER_LIGHT },
    Part { code: "fog", class: "env_fog_controller", title: "Туман", about: "Скрывает даль, делает ночь гуще", in_game: AT_ONCE },
    Part { code: "disc", class: "env_sun", title: "Диск луны", about: "Рисует саму луну и её ореол на небе", in_game: AT_ONCE },
    Part { code: "shadow", class: "shadow_control", title: "Тени от людей и вещей", about: "Куда падают и какого цвета мягкие тени под героями и подвижными вещами", in_game: AT_ONCE },
    Part { code: "eye", class: "env_tonemap_controller", title: "Глаз и свечение", about: "Как глаз привыкает к темноте и как светятся яркие места", in_game: AT_ONCE },
    Part { code: "tint", class: "color_correction", title: "Цветокоррекция", about: "Подкрашивает всю картинку, например в холод или в желтизну", in_game: GAME_ONLY },
    Part { code: "sky3d", class: "sky_camera", title: "Дальний вид", about: "Комнатка с облаками под картой; игра рисует её за краем мира, увеличив во много раз", in_game: "видно в игре после сборки карты" },
    Part { code: "sound", class: "env_soundscape", title: "Звуки места", about: "Фон по местам: ветер, река, кладбище, подземелье", in_game: AT_ONCE },
];

pub fn part(code: &str) -> Option<&'static Part> {
    PARTS.iter().find(|p| p.code == code)
}

/// Colours and strengths of a preset, Source key values.
pub struct Preset {
    pub code: &'static str,
    pub title: &'static str,
    pub about: &'static str,
    pub moon: &'static str,
    pub ambient: &'static str,
    /// Height of the moon above the horizon, degrees.
    pub height: f32,
    pub fog: [u8; 3],
    pub fog_start: f32,
    pub fog_end: f32,
    pub fog_density: f32,
    pub disc: &'static str,
    pub glow: &'static str,
    pub shadow: &'static str,
    /// A sky every install of the game has; it replaces only another such sky, never the map's own.
    pub sky: &'static str,
}

pub static PRESETS: &[Preset] = &[
    Preset { code: "day", title: "День", about: "Ясное небо, высокое солнце, даль чуть в дымке", moon: "255 244 225 420", ambient: "150 170 205 130", height: 58.0, fog: [170, 188, 205], fog_start: 2500.0, fog_end: 16000.0, fog_density: 0.45, disc: "255 250 235", glow: "150 135 110", shadow: "90 95 110", sky: "sky_day01_01" },
    Preset { code: "dusk", title: "Сумерки", about: "Солнце у края земли, рыжий свет и лиловая тень", moon: "230 140 90 220", ambient: "90 80 110 60", height: 8.0, fog: [70, 55, 65], fog_start: 500.0, fog_end: 4600.0, fog_density: 0.85, disc: "255 170 110", glow: "120 70 50", shadow: "50 40 50", sky: "sky_day02_09" },
    Preset { code: "moon_night", title: "Ночь", about: "Ясная холодная луна, туман только вдали", moon: "170 185 215 200", ambient: "105 120 150 55", height: 40.0, fog: [33, 38, 48], fog_start: 900.0, fog_end: 6000.0, fog_density: 0.85, disc: "235 240 250", glow: "70 82 104", shadow: "40 45 60", sky: "sky_borealis01" },
    Preset { code: "misty_morning", title: "Туман", about: "Низкое солнце сквозь белёсый туман, дальше сотни шагов ничего не видно", moon: "220 210 190 260", ambient: "150 155 165 90", height: 14.0, fog: [150, 155, 160], fog_start: 200.0, fog_end: 3400.0, fog_density: 0.95, disc: "255 240 215", glow: "120 115 100", shadow: "70 70 75", sky: "sky_day01_05" },
    Preset { code: "storm", title: "Гроза", about: "Тяжёлые тучи, тусклый холодный свет, темно почти как вечером", moon: "125 135 150 150", ambient: "70 78 92 70", height: 35.0, fog: [58, 64, 72], fog_start: 400.0, fog_end: 3800.0, fog_density: 0.9, disc: "200 205 215", glow: "40 44 52", shadow: "35 38 45", sky: "sky_day02_05" },
    Preset { code: "dead_night", title: "Глухая ночь", about: "Почти ничего не видно: низкая тусклая луна, густой тёмный туман", moon: "90 100 130 70", ambient: "40 46 62 22", height: 24.0, fog: [14, 16, 22], fog_start: 300.0, fog_end: 3200.0, fog_density: 0.97, disc: "170 180 200", glow: "30 34 44", shadow: "20 22 30", sky: "sky_borealis01" },
    Preset { code: "grey_day", title: "Пасмурный день", about: "Ровный серый свет, тени слабые, даль в дымке", moon: "200 205 210 300", ambient: "160 165 175 140", height: 60.0, fog: [120, 125, 130], fog_start: 1000.0, fog_end: 7000.0, fog_density: 0.7, disc: "220 220 220", glow: "90 90 90", shadow: "80 80 85", sky: "sky_day01_05" },
];

/// The weather tiles of the panel, in order; the other presets stay for «Новая карта».
pub const TILES: [&str; 5] = ["day", "dusk", "moon_night", "misty_morning", "storm"];

/// A sky that comes with the game rather than with the map.
pub fn stock_sky(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n.is_empty() || n.starts_with("sky_") || n == "painted"
}

/// «Как сейчас на карте»: back to what the map file holds.
pub const FROM_FILE: &str = "from_file";

#[derive(Deserialize, Default, Clone, Debug)]
pub struct WorldReq {
    /// info, set, moon, preset, add, overview
    pub op: String,
    #[serde(default)]
    pub part: Option<String>,
    /// set: keyvalues for the part's entity.
    #[serde(default)]
    pub keys: Option<BTreeMap<String, String>>,
    /// moon: height above the horizon and the compass bearing of the moon, degrees.
    #[serde(default)]
    pub height: Option<f32>,
    #[serde(default)]
    pub bearing: Option<f32>,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub on: Option<bool>,
    /// sky: the new skyname.
    #[serde(default)]
    pub sky: Option<String>,
    /// add tint: the colour table.
    #[serde(default)]
    pub file: Option<String>,
    /// Zones: the soundscape entity.
    #[serde(default)]
    pub id: Option<u64>,
    /// Zones: a Source point; with `flat`, only x and y count (the view from above).
    #[serde(default)]
    pub at: Option<[f32; 3]>,
    #[serde(default)]
    pub flat: bool,
    /// Zones: a soundscape name (kind, new zone, what to listen to; none stops listening).
    #[serde(default)]
    pub scape: Option<String>,
    /// Zones: −1 for as far as it is seen.
    #[serde(default)]
    pub radius: Option<f32>,
    /// Changes with the same stroke join one undo step (a dragged slider).
    #[serde(default)]
    pub stroke: Option<u64>,
}

/// The first entity of a class, with its id.
pub fn find(ed: &Editor, class: &str) -> Option<(u64, Ent)> {
    if class.eq_ignore_ascii_case("env_fog_controller") {
        return fog_controller(&ed.doc).map(|(id, e)| (id, e.clone()));
    }
    ed.doc.points().find(|(_, e)| e.class().eq_ignore_ascii_case(class)).map(|(id, e)| (id, e.clone()))
}

/// The fog controller the game gives the players: the one flagged «Master» (spawnflags 1), else the first one,
/// whether or not its fog is on (CFogSystem::LevelInitPostEntity).
pub fn fog_controller(doc: &crate::doc::Doc) -> Option<(u64, &Ent)> {
    let mut first = None;
    for (id, e) in doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case("env_fog_controller")) {
        let flags = e.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0);
        if flags & 1 != 0 {
            return Some((id, e));
        }
        first = first.or(Some((id, e)));
    }
    first
}

fn count(ed: &Editor, class: &str) -> usize {
    ed.doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case(class)).count()
}

pub fn nums(v: Option<&str>) -> Vec<f32> {
    v.unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect()
}

/// The moon's place in the sky from light_environment: (height above the horizon, compass bearing).
/// The entity stores where the light goes: pitch below zero points down, the moon is on the opposite side.
pub fn moon_place(e: &Ent) -> (f32, f32) {
    let ang = nums(e.get("angles"));
    let yaw = ang.get(1).copied().unwrap_or(0.0);
    let pitch = e.get("pitch").and_then(|p| p.trim().parse::<f32>().ok()).unwrap_or(ang.first().copied().unwrap_or(-45.0));
    ((-pitch).clamp(0.0, 90.0), (yaw + 180.0).rem_euclid(360.0))
}

fn light_yaw(bearing: f32) -> f32 {
    (bearing + 180.0).rem_euclid(360.0)
}

fn set_angles_yaw(e: &mut Ent, pitch: Option<f32>, yaw: f32) {
    let a = nums(e.get("angles"));
    let p = pitch.unwrap_or(a.first().copied().unwrap_or(0.0));
    let r = a.get(2).copied().unwrap_or(0.0);
    e.set("angles", format!("{} {} {}", fmt_num(p), fmt_num(yaw), fmt_num(r)));
}

/// New states for the three moon entities: the light, the disc and the shadows look the same way.
fn moon_states(ed: &Editor, height: f32, bearing: f32) -> Vec<(u64, Option<Ent>)> {
    let h = height.clamp(1.0, 89.0);
    let yaw = (light_yaw(bearing) * 10.0).round() / 10.0;
    let h = (h * 10.0).round() / 10.0;
    let mut out = Vec::new();
    if let Some((id, mut e)) = find(ed, "light_environment") {
        e.set("pitch", fmt_num(-h));
        set_angles_yaw(&mut e, None, yaw);
        out.push((id, Some(e)));
    }
    if let Some((id, mut e)) = find(ed, "env_sun") {
        e.set("pitch", fmt_num(-h));
        if e.get("angle").is_some() {
            e.set("angle", fmt_num(yaw));
        }
        set_angles_yaw(&mut e, None, yaw);
        out.push((id, Some(e)));
    }
    if let Some((id, mut e)) = find(ed, "shadow_control") {
        // ordinary angles: pitch above zero looks down
        set_angles_yaw(&mut e, Some(h), yaw);
        out.push((id, Some(e)));
    }
    out
}

/// Where new atmosphere entities go: beside the map's light_environment, as the generator keeps them.
fn spot(ed: &Editor, k: usize) -> [f32; 3] {
    let base = find(ed, "light_environment").and_then(|(_, e)| e.vec3("origin")).unwrap_or([0.0, 0.0, 0.0]);
    [base[0] + 64.0 * k as f32, base[1] - 128.0, base[2]]
}

fn new_ent(class: &str, origin: [f32; 3], kv: &[(&str, &str)]) -> Ent {
    let mut v: Vec<(String, String)> = vec![("classname".into(), class.into())];
    v.extend(kv.iter().map(|(a, b)| (a.to_string(), b.to_string())));
    v.push(("origin".into(), crate::doc::fmt_vec3(origin)));
    Ent { kv: v, subs: String::new() }
}

/// A missing part made with the map's night look.
fn fresh(ed: &Editor, code: &str) -> Result<Ent, String> {
    let (h, b) = find(ed, "light_environment").map(|(_, e)| moon_place(&e)).unwrap_or((38.0, 215.0));
    let yaw = fmt_num(light_yaw(b));
    let at = |k| spot(ed, k);
    Ok(match code {
        "fog" => new_ent("env_fog_controller", at(1), &[("angles", "0 0 0"), ("fogenable", "1"), ("fogblend", "0"), ("fogcolor", "33 38 48"), ("fogcolor2", "33 38 48"), ("fogstart", "650"), ("fogend", "5200"), ("fogmaxdensity", "0.9"), ("farz", "6400"), ("fogdir", "1 0 0"), ("spawnflags", "1")]),
        "moon" => new_ent("light_environment", [0.0, 0.0, 2000.0], &[("angles", &format!("0 {yaw} 0")), ("pitch", &fmt_num(-h)), ("_light", "170 185 215 180"), ("_lightHDR", "-1 -1 -1 1"), ("_lightscaleHDR", "1"), ("_ambient", "105 120 150 50"), ("_ambientHDR", "-1 -1 -1 1"), ("_AmbientScaleHDR", "1"), ("SunSpreadAngle", "0.5")]),
        "disc" => new_ent("env_sun", at(2), &[("use_angles", "1"), ("angles", &format!("0 {yaw} 0")), ("pitch", &fmt_num(-h)), ("rendercolor", "235 240 250"), ("size", "15"), ("overlaymaterial", "sprites/light_glow02_add_noz"), ("overlaysize", "6"), ("overlaycolor", "70 82 104"), ("HDRColorScale", "1")]),
        "shadow" => new_ent("shadow_control", at(3), &[("angles", &format!("{} {yaw} 0", fmt_num(h))), ("color", "40 45 60"), ("distance", "75")]),
        "eye" => new_ent("env_tonemap_controller", at(4), &[("targetname", "global_tonemap")]),
        // no falloff: the table tints the whole map
        "tint" => new_ent("color_correction", at(5), &[("minfalloff", "-1"), ("maxfalloff", "-1"), ("maxweight", "1"), ("filename", "materials/correction/x.raw"), ("fadeInDuration", "0"), ("fadeOutDuration", "0"), ("spawnflags", "0"), ("StartDisabled", "0"), ("exclusive", "0")]),
        _ => return Err(format!("«{code}» так не добавить")),
    })
}

fn label(code: &str) -> String {
    format!("Мир: {}", part(code).map(|p| p.title.to_lowercase()).unwrap_or_else(|| code.to_string()))
}

fn apply(world: &mut World, label: &str, states: Vec<(u64, Option<Ent>)>, stroke: Option<u64>) -> ActionResult {
    editor::apply_stroke(world, label, states, stroke)?;
    info(world)
}

pub fn op(world: &mut World, r: WorldReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("карта не открыта".into());
    }
    if let Some(res) = crate::zones::op(world, &r) {
        return res;
    }
    // an edit of the weather is seen at once, even where the flat view had it switched off
    if matches!(r.op.as_str(), "set" | "moon" | "add" | "preset" | "fog_preset" | "sky_fog" | "sky") {
        crate::env::show_weather(world);
    }
    // fog put on the map is meant to be seen, even where the light bar had the view's fog switched off
    if matches!(r.op.as_str(), "preset" | "fog_preset") {
        world.resource_mut::<crate::env::EnvState>().fog_off = false;
    }
    match r.op.as_str() {
        "info" => info_shown(world),
        "set" => {
            let code = r.part.as_deref().ok_or("part")?;
            let p = part(code).ok_or_else(|| format!("{code}: нет такой части"))?;
            let keys = r.keys.ok_or("keys")?;
            let (id, mut e) = find(world.resource::<Editor>(), p.class).ok_or_else(|| format!("на карте нет «{}»", p.title))?;
            for (k, v) in keys {
                if k.eq_ignore_ascii_case("classname") || k.eq_ignore_ascii_case("id") || k.eq_ignore_ascii_case("origin") {
                    return Err(format!("«{k}» здесь не меняется"));
                }
                e.set(&k, v);
            }
            apply(world, &label(code), vec![(id, Some(e))], r.stroke)
        }
        "moon" => {
            let (h0, b0) = find(world.resource::<Editor>(), "light_environment").map(|(_, e)| moon_place(&e)).ok_or("на карте нет луны")?;
            let states = moon_states(world.resource::<Editor>(), r.height.unwrap_or(h0), r.bearing.unwrap_or(b0));
            apply(world, "Мир: где луна", states, r.stroke)
        }
        "add" => {
            let code = r.part.as_deref().ok_or("part")?;
            let p = part(code).ok_or_else(|| format!("{code}: нет такой части"))?;
            if find(world.resource::<Editor>(), p.class).is_some() {
                return Err(format!("«{}» на карте уже есть", p.title));
            }
            let mut e = fresh(world.resource::<Editor>(), code)?;
            if code == "tint" {
                let f = r.file.as_deref().ok_or("file: таблица цвета .raw")?;
                e.set("filename", f);
            }
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            apply(world, &format!("Мир: добавить {}", p.title.to_lowercase()), vec![(id, Some(e))], None)
        }
        "preset" => {
            let code = r.preset.as_deref().ok_or("preset")?;
            let states = preset_states(world.resource::<Editor>(), code)?;
            let preset = PRESETS.iter().find(|p| p.code == code);
            let title = if code == FROM_FILE { "как на карте" } else { preset.map(|p| p.title).unwrap_or(code) };
            let label = format!("Мир: {}", title.to_lowercase());
            let list = skies(world);
            let sky = {
                let ed = world.resource::<Editor>();
                let now = ed.doc.world_key("skyname").unwrap_or_default();
                match preset {
                    None => (ed.doc.world_key_file("skyname") != Some(now.clone())).then(|| ed.doc.world_key_file("skyname")),
                    // the map's own sky stays; a sky missing from this install is not written
                    Some(p) => (stock_sky(&now) && now != p.sky && list.iter().any(|s| s == p.sky)).then(|| Some(p.sky.to_string())),
                }
            };
            let states = alloc_new(world, states);
            let stroke = Some(world.resource_mut::<WorldUi>().fresh_stroke());
            editor::apply_stroke(world, &label, states, stroke)?;
            if let Some(v) = sky {
                editor::apply_world_key_stroke(world, &label, "skyname", v, stroke)?;
            }
            crate::env::sync(world);
            info(world)
        }
        "fog_preset" => {
            // only the fog of a weather preset: «Добавить туман» of the light bar
            let code = r.preset.as_deref().ok_or("preset")?;
            let p = PRESETS.iter().find(|p| p.code == code).ok_or_else(|| format!("{code}: нет такой погоды"))?;
            let state = fog_state(world.resource::<Editor>(), p)?;
            let states = alloc_new(world, vec![state]);
            editor::apply_stroke(world, "Мир: туман", states, None)?;
            crate::env::sync(world);
            info(world)
        }
        "overview" => overview(world, r.on),
        "sky_fog" => {
            let on = r.on.unwrap_or(true);
            let ed = world.resource::<Editor>();
            let (id, mut e) = find(ed, "sky_camera").ok_or("на карте нет дальнего вида")?;
            match (on, find(ed, "env_fog_controller")) {
                (true, Some((_, f))) => sky_fog_from(&mut e, &f),
                (true, None) => return Err("сначала нужен туман на самой карте".into()),
                (false, _) => e.set("fogenable", "0"),
            }
            apply(world, "Мир: туман за горизонтом", vec![(id, Some(e))], None)
        }
        "skies" => Ok(json!(skies(world))),
        "sky" => {
            let name = r.sky.as_deref().map(str::trim).filter(|s| !s.is_empty()).ok_or("sky")?.to_string();
            if !skies(world).contains(&name) {
                return Err(format!("неба «{name}» нет в игре"));
            }
            editor::apply_world_key(world, "Мир: небо", "skyname", name)?;
            crate::env::sync(world);
            info(world)
        }
        o => Err(format!("unknown op {o}")),
    }
}

/// The 3D sky's fog as the main fog. The sky room is drawn `scale` times larger, so its distances are
/// the main ones divided by the scale.
fn sky_fog_from(sky: &mut Ent, fog: &Ent) {
    let scale = sky.get("scale").and_then(|v| v.trim().parse::<f32>().ok()).filter(|s| *s > 0.0).unwrap_or(16.0);
    let n = |k: &str, d: f32| fog.get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(d);
    let c = fog.get("fogcolor").unwrap_or("33 38 48").to_string();
    sky.set("fogenable", "1");
    sky.set("fogblend", "0");
    sky.set("fogcolor", c.clone());
    sky.set("fogcolor2", c);
    sky.set("fogdir", "1 0 0");
    sky.set("fogstart", fmt_num((n("fogstart", 650.0) / scale).round()));
    sky.set("fogend", fmt_num((n("fogend", 5200.0) / scale).round()));
    sky.set("fogmaxdensity", fmt_num(n("fogmaxdensity", 1.0)));
}

/// Ids for entities a preset adds (id 0 stands for «new»).
fn alloc_new(world: &mut World, states: Vec<(u64, Option<Ent>)>) -> Vec<(u64, Option<Ent>)> {
    let mut ed = world.resource_mut::<Editor>();
    states.into_iter().map(|(id, e)| if id == 0 { (ed.doc.alloc_id(), e) } else { (id, e) }).collect()
}

/// The weather tile the map stands on now, by what is in it rather than by how it got there: the fog of the
/// tile and, on a map with a moon, its light. A hand edit of either leaves no tile.
pub fn weather_now(ed: &Editor) -> Option<&'static str> {
    let nums = |s: Option<&str>| s.unwrap_or_default().split_whitespace().filter_map(|x| x.parse::<f32>().ok()).collect::<Vec<_>>();
    let near = |a: &[f32], b: &[f32]| a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5);
    let fog = find(ed, "env_fog_controller").map(|(_, e)| e)?;
    let light = find(ed, "light_environment").map(|(_, e)| e);
    PRESETS
        .iter()
        .find(|p| {
            let f = [p.fog[0] as f32, p.fog[1] as f32, p.fog[2] as f32];
            fog.get("fogenable").is_none_or(|v| v.trim() != "0")
                && near(&nums(fog.get("fogcolor")), &f)
                && near(&nums(fog.get("fogstart")), &[p.fog_start])
                && near(&nums(fog.get("fogend")), &[p.fog_end])
                && light.as_ref().is_none_or(|l| near(&nums(l.get("_light")), &nums(Some(p.moon))))
        })
        .map(|p| p.code)
}

fn fog_keys(p: &Preset, e: &mut Ent) {
    let c = format!("{} {} {}", p.fog[0], p.fog[1], p.fog[2]);
    e.set("fogenable", "1");
    e.set("fogcolor", c.clone());
    e.set("fogcolor2", c);
    e.set("fogstart", fmt_num(p.fog_start));
    e.set("fogend", fmt_num(p.fog_end));
    e.set("fogmaxdensity", fmt_num(p.fog_density));
    // the world is cut off a little past the solid fog, so nothing pops in front of it
    e.set("farz", fmt_num(((p.fog_end * 1.23) / 100.0).round() * 100.0));
}

/// The map's fog with a preset's values, made if the map has none (id 0 for «new»).
fn fog_state(ed: &Editor, p: &Preset) -> Result<(u64, Option<Ent>), String> {
    Ok(match find(ed, "env_fog_controller") {
        Some((id, mut e)) => {
            fog_keys(p, &mut e);
            (id, Some(e))
        }
        None => {
            let mut e = fresh(ed, "fog")?;
            fog_keys(p, &mut e);
            (0, Some(e))
        }
    })
}

fn preset_states(ed: &Editor, code: &str) -> Result<Vec<(u64, Option<Ent>)>, String> {
    let classes = ["light_environment", "env_fog_controller", "env_sun", "shadow_control"];
    if code == FROM_FILE {
        // every atmosphere entity back to the file: changed ones restored, added ones removed
        let mut out = Vec::new();
        for (id, e) in ed.doc.points() {
            if classes.iter().any(|c| e.class().eq_ignore_ascii_case(c)) {
                out.push((id, ed.doc.orig(id).cloned()));
            }
        }
        return Ok(out);
    }
    let p = PRESETS.iter().find(|p| p.code == code).ok_or_else(|| format!("{code}: нет такой погоды"))?;
    let (_, bearing) = find(ed, "light_environment").map(|(_, e)| moon_place(&e)).unwrap_or((p.height, 215.0));
    let mut states: BTreeMap<u64, Ent> = moon_states(ed, p.height, bearing).into_iter().filter_map(|(id, e)| e.map(|e| (id, e))).collect();
    let mut out = Vec::new();
    let mut take = |class: &str, f: &dyn Fn(&mut Ent)| {
        if let Some((id, e)) = find(ed, class) {
            let mut e = states.remove(&id).unwrap_or(e);
            f(&mut e);
            out.push((id, Some(e)));
        }
    };
    take("light_environment", &|e| {
        e.set("_light", p.moon);
        e.set("_ambient", p.ambient);
    });
    take("env_sun", &|e| {
        e.set("rendercolor", p.disc);
        e.set("overlaycolor", p.glow);
    });
    take("shadow_control", &|e| e.set("color", p.shadow));
    // a map without its own moon or sun gets one: the weather is mostly its light
    if find(ed, "light_environment").is_none() {
        let mut e = fresh(ed, "moon")?;
        e.set("pitch", fmt_num(-p.height));
        e.set("_light", p.moon);
        e.set("_ambient", p.ambient);
        out.push((0, Some(e)));
    }
    out.push(fog_state(ed, p)?);
    // a map without the disc gets one, so the sun or the moon of the weather stands in the sky
    if find(ed, "env_sun").is_none() {
        let mut e = fresh(ed, "disc")?;
        let yaw = fmt_num(light_yaw(bearing));
        e.set("angles", format!("0 {yaw} 0"));
        e.set("pitch", fmt_num(-p.height));
        e.set("rendercolor", p.disc);
        e.set("overlaycolor", p.glow);
        out.push((0, Some(e)));
    }
    Ok(out)
}

/// What the panel and the checks read: each part, present or not, with its keys.
pub fn info(world: &mut World) -> ActionResult {
    let ed = world.resource::<Editor>();
    let (ov, open) = world.get_resource::<WorldUi>().map(|w| (w.overview.is_some(), w.open)).unwrap_or((false, false));
    Ok(info_of(ed, ov, open))
}

pub fn info_of(ed: &Editor, ov: bool, open: bool) -> Value {
    let mut parts = Vec::new();
    for p in PARTS {
        let found = find(ed, p.class);
        let n = count(ed, p.class);
        let mut v = json!({"code": p.code, "class": p.class, "title": p.title, "about": p.about, "in_game": p.in_game, "present": found.is_some(), "count": n});
        if let Some((id, e)) = &found {
            v["id"] = json!(id);
            v["keys"] = Value::Object(e.kv.iter().filter(|(k, _)| k != "id").map(|(k, x)| (k.clone(), json!(x))).collect());
        }
        if p.code == "sound" {
            let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
            for (_, e) in ed.doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case("env_soundscape")) {
                *kinds.entry(e.get("soundscape").unwrap_or("").to_string()).or_default() += 1;
            }
            v["kinds"] = json!(kinds);
        }
        parts.push(v);
    }
    let moon = find(ed, "light_environment").map(|(_, e)| {
        let (h, b) = moon_place(&e);
        json!({"height": h, "bearing": b})
    });
    json!({
        "sky": ed.doc.world_key("skyname"),
        "sky_title": ed.doc.world_key("skyname").and_then(|s| sky_title(&s)),
        "weather": weather_now(ed),
        "moon": moon,
        "parts": parts,
        "overview": ov,
        "open": open,
    })
}

/// [`info`] with what the 3D view draws beyond the world (sky room, disc).
fn info_shown(world: &mut World) -> ActionResult {
    let mut v = info(world)?;
    v["shown"] = crate::sky3d::info(world);
    let w = world.resource::<WorldUi>();
    v["tiles"] = TILES
        .iter()
        .filter_map(|c| PRESETS.iter().find(|p| p.code == *c))
        .map(|p| json!({"code": p.code, "title": p.title, "sky": p.sky, "picture": w.thumbs.get(p.sky).is_some_and(|t| t.is_some())}))
        .collect();
    Ok(v)
}

/// Plain names of the skies HL2, its episodes, CS:S and the map's own content bring, by look.
const SKY_TITLES: &[(&str, &str)] = &[
    ("dfblue01", "Синие молнии"),
    ("dfstorm01", "Красные молнии"),
    ("widowsfield_night", "Вдовье поле: ночь"),
    ("widowsfield_overcast", "Вдовье поле: пасмурно"),
    ("assault", "Серая дымка"),
    ("cx", "Светлые облака"),
    ("de_cobble", "Тучи над полем"),
    ("de_piranesi", "Светлые тучи"),
    ("hav", "Синие сумерки"),
    ("italy", "Затянутое серое"),
    ("jungle", "Облачный день"),
    ("militia", "Белые облака"),
    ("mr_08", "Облака над морем"),
    ("mr_moon", "Звёзды над горами"),
    ("office", "Серые облака"),
    ("painted", "Чистое голубое"),
    ("realsky4", "Тучи и солнце"),
    ("sky_black", "Чёрное"),
    ("sky_black_nofog", "Чёрное без тумана"),
    ("sky_borealis01", "Северное сияние"),
    ("sky_c17_05", "Город"),
    ("sky_day01_01", "Пасмурно"),
    ("sky_day01_04", "Светлая пелена"),
    ("sky_day01_05", "Тучи с просветом"),
    ("sky_day01_06", "Жёлтые тучи"),
    ("sky_day01_07", "Закат"),
    ("sky_day01_08", "Огненный закат"),
    ("sky_day01_09", "Ночь в тучах"),
    ("sky_day02_01", "Высокие облака"),
    ("sky_day02_02", "Лёгкие перистые"),
    ("sky_day02_03", "Серое утро"),
    ("sky_day02_04", "Белёсая дымка"),
    ("sky_day02_05", "Хмурый день"),
    ("sky_day02_06", "Серое над морем"),
    ("sky_day02_07", "Тёмная полоса туч"),
    ("sky_day02_09", "Вечер в тучах"),
    ("sky_day02_10", "Белая мгла"),
    ("sky_day03_01", "Гроза с лучами"),
    ("sky_day03_02", "Тучи над пустошью"),
    ("sky_day03_03", "Тучи над пустошью, темнее"),
    ("sky_day03_04", "Тяжёлые тучи"),
    ("sky_day03_05", "Просвет в тучах"),
    ("sky_day03_06", "Поздние сумерки"),
    ("sky_day03_06b", "Поздние сумерки, без звёзд"),
    ("sky_day03_06c", "Поздние сумерки, светлее"),
    ("sky_dust", "Пыльное голубое"),
    ("sky_ep01_00", "Жёлтый закат"),
    ("sky_ep01_01", "Серые тучи"),
    ("sky_ep01_02", "Тёплая дымка"),
    ("sky_ep01_04", "Пыльная буря"),
    ("sky_ep01_04a", "Пыльная буря, ниже"),
    ("sky_ep01_citadel_int", "Рыжее, для помещений"),
    ("sky_ep02_01", "Тучи на рассвете"),
    ("sky_ep02_02", "Перистые тучи"),
    ("sky_ep02_03", "Клубы облаков"),
    ("sky_ep02_04", "Тёмная туча"),
    ("sky_ep02_05", "Солнце сквозь тучи"),
    ("sky_ep02_06", "Грозовой вечер"),
    ("sky_ep02_07", "Светлое небо"),
    ("sky_ep02_caves", "Голубое"),
    ("sky_fog", "Туман"),
    ("sky_wasteland02", "Пустошь"),
    ("sky_wasteland04", "Тёмная пустошь"),
    ("sky_white", "Белое"),
    ("tides", "Облака над побережьем"),
    ("train", "Облака на светлом"),
];

/// The sky's plain name; `x_hdr` is the HDR twin of `x` and looks the same.
pub fn sky_title(name: &str) -> Option<&'static str> {
    let n = name.to_ascii_lowercase();
    let base = n.strip_suffix("_hdr").unwrap_or(&n);
    SKY_TITLES.iter().find(|(k, _)| *k == base).map(|(_, t)| *t)
}

/// Skies the game content has: every name with all six faces under materials/skybox.
pub fn skies(world: &mut World) -> Vec<String> {
    world.resource_scope(|world, mut w: Mut<WorldUi>| skies_of(&mut w, world.get_resource::<crate::assets::Lib>()))
}

pub fn skies_of(w: &mut WorldUi, lib: Option<&crate::assets::Lib>) -> Vec<String> {
    if let Some(s) = &w.skies {
        return s.clone();
    }
    let Some(lib) = lib else { return Vec::new() };
    let files = lib.vfs.list("materials/skybox/");
    let set: std::collections::HashSet<&str> = files.iter().map(|s| s.as_str()).collect();
    let mut out: Vec<String> = files
        .iter()
        .filter_map(|f| f.strip_prefix("materials/skybox/")?.strip_suffix("ft.vmt"))
        .filter(|n| !n.contains('/') && ["bk", "lf", "rt", "up", "dn"].iter().all(|s| set.contains(format!("materials/skybox/{n}{s}.vmt").as_str())))
        .map(str::to_string)
        .collect();
    // the engine takes `x_hdr` by itself when HDR is on: the twin would be the same picture twice
    let all: std::collections::HashSet<String> = out.iter().cloned().collect();
    out.retain(|n| n.strip_suffix("_hdr").is_none_or(|b| !all.contains(b)));
    // the map's own skies first, then the rest of the game's
    let own = |n: &String| !(n.starts_with("widowsfield") || n.starts_with("df"));
    out.sort_by(|a, b| (own(a), a).cmp(&(own(b), b)));
    out.dedup();
    w.skies = Some(out.clone());
    out
}

/// Colour tables (.raw) the game content has for color_correction, as `materials/correction/x.raw` paths.
pub fn luts_of(w: &mut WorldUi, lib: Option<&crate::assets::Lib>) -> Vec<String> {
    if let Some(s) = &w.luts {
        return s.clone();
    }
    let Some(lib) = lib else { return Vec::new() };
    let out: Vec<String> = lib.vfs.list("materials/correction/").into_iter().filter(|f| f.ends_with(".raw")).collect();
    w.luts = Some(out.clone());
    out
}

// ------------------------------------------------------------------------------------------ whole world

/// «Весь мир»: the camera flies up over the whole map with the fog off; the second press brings it back.
fn overview(world: &mut World, on: Option<bool>) -> ActionResult {
    let now = world.resource::<WorldUi>().overview.is_some();
    let want = on.unwrap_or(!now);
    if want && !now {
        let (_, tf) = crate::actions::main_cam_pub(world).ok_or("no camera")?;
        let ctl = world.resource::<crate::CamCtl>();
        let back = (tf, ctl.yaw, ctl.pitch);
        let ents = world.resource::<editor::Ents>();
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for pi in ents.pick.values() {
            lo = lo.min(pi.lo);
            hi = hi.max(pi.hi);
        }
        if lo.x > hi.x {
            return Err("на карте нечего показывать".into());
        }
        let a = crate::scene::to_source(lo);
        let b = crate::scene::to_source(hi);
        let c = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, a[2].min(b[2]).max(-2000.0)];
        let half = ((a[0] - b[0]).abs().max((a[1] - b[1]).abs())) * 0.5;
        let pitch: f32 = 52.0;
        let dist = half * 1.55;
        let eye = [c[0], c[1] - pitch.to_radians().cos() * dist, c[2] + pitch.to_radians().sin() * dist];
        crate::actions::set_camera(world, eye, [pitch, 90.0])?;
        world.resource_mut::<WorldUi>().overview = Some(back);
        world.resource_mut::<crate::env::EnvState>().no_fog = true;
    } else if !want && now {
        if let Some((tf, yaw, pitch)) = world.resource_mut::<WorldUi>().overview.take() {
            if let Some((cam, _)) = crate::actions::main_cam_pub(world) {
                world.entity_mut(cam).insert(tf);
            }
            let mut ctl = world.resource_mut::<crate::CamCtl>();
            ctl.yaw = yaw;
            ctl.pitch = pitch;
            ctl.vel = Vec3::ZERO;
        }
        world.resource_mut::<crate::env::EnvState>().no_fog = false;
    }
    crate::env::sync(world);
    info(world)
}

// ------------------------------------------------------------------------------------------ panel state

#[derive(Resource, Default)]
pub struct WorldUi {
    /// The «Мир» tab is up.
    pub open: bool,
    /// Camera before «Весь мир»: transform, yaw, pitch.
    pub overview: Option<(Transform, f32, f32)>,
    /// The control being changed and its stroke; a new control or a pause starts a new undo step.
    pub stroke: Option<(String, u64, std::time::Instant)>,
    pub next_stroke: u64,
    pub sky_pick: bool,
    /// Bring the sky choice into view once: it opens from outside the tab, far below its top.
    pub sky_scroll: bool,
    pub lut_pick: bool,
    /// «Звуки места»: zones drawn and picked by click.
    pub zones_on: bool,
    /// The next click on the ground puts a new zone there.
    pub zone_add: bool,
    /// Kind of the next new zone.
    pub zone_kind: Option<String>,
    pub listening: Option<String>,
    pub scape_names: Option<Vec<String>>,
    /// The open map is not the generator's working copy: its zones come from the game's own soundscapes.
    pub plain: bool,
    pub luts: Option<Vec<String>>,
    pub skies: Option<Vec<String>>,
    pub thumbs: std::collections::HashMap<String, Option<bevy_egui::egui::TextureHandle>>,
}

impl WorldUi {
    /// An undo stroke of its own, for a change made of several edits.
    pub fn fresh_stroke(&mut self) -> u64 {
        self.next_stroke += 1;
        self.stroke = None;
        (1u64 << 62) + self.next_stroke
    }

    /// Stroke for a change of control `what`: the same while it keeps changing, fresh after a pause.
    pub fn stroke_for(&mut self, what: &str, fresh: bool) -> u64 {
        let now = std::time::Instant::now();
        match &mut self.stroke {
            // a press that moved the slider and the drag that follows it are one change
            Some((w, id, t)) if w == what && (!fresh || now.duration_since(*t).as_secs_f32() < 0.3) && now.duration_since(*t).as_secs_f32() < 1.0 => {
                *t = now;
                *id
            }
            _ => {
                self.next_stroke += 1;
                // apart from the strokes of the brushes, which count up from 1
                let id = (1u64 << 62) + self.next_stroke;
                self.stroke = Some((what.to_string(), id, now));
                id
            }
        }
    }
}

/// Leaving the «Мир» tab brings the camera and the fog back from «Весь мир».
fn leave_overview(world: &mut World) {
    let plain = crate::app::is_plain(world);
    if world.resource::<WorldUi>().plain != plain {
        world.resource_mut::<WorldUi>().plain = plain;
    }
    let w = world.resource::<WorldUi>();
    if !w.open && w.overview.is_some() {
        let _ = overview(world, Some(false));
    }
    let w = world.resource::<WorldUi>();
    if !w.open && (w.listening.is_some() || w.zone_add) {
        crate::listen::preview(world, None);
        let mut w = world.resource_mut::<WorldUi>();
        w.listening = None;
        w.zone_add = false;
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<WorldUi>().add_systems(Update, leave_overview);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(ents: &[&str]) -> crate::doc::Doc {
        let mut t = String::from("world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n");
        for (k, kv) in ents.iter().enumerate() {
            t += &format!("entity\n{{\n\t\"id\" \"{}\"\n\t\"classname\" \"env_fog_controller\"\n{kv}}}\n", 10 + k);
        }
        crate::doc::Doc::from_text("t.vmf".into(), t).unwrap()
    }

    #[test]
    fn the_game_takes_the_master_fog_controller_else_the_first() {
        let d = doc(&["\t\"spawnflags\" \"0\"\n\t\"fogenable\" \"1\"\n", "\t\"spawnflags\" \"1\"\n\t\"fogenable\" \"0\"\n"]);
        assert_eq!(fog_controller(&d).map(|(id, _)| id), Some(11));
        let d = doc(&["\t\"fogenable\" \"0\"\n", "\t\"fogenable\" \"1\"\n"]);
        assert_eq!(fog_controller(&d).map(|(id, _)| id), Some(10));
        assert!(fog_controller(&doc(&[])).is_none());
    }
}
