//! Game objects that are zones: an invisible box the game feels (hurt, push, teleport with its exit, a hint
//! with its text), or any brush class of the game's descriptions. One undo step each, named parts with names
//! of their own, links between them already made.

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::doc::{Ent, SolidOwner, fmt_vec3};
use crate::editor::{self, Editor};
use crate::mech::{NAME_KEY, Names, TRIGGER_MATERIAL};
use crate::outputs::{self, Output};
use crate::things;

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum GameReq {
    /// A zone of `kind` (hurt, push, teleport, hint) or of any brush `class` between two Source corners;
    /// `yaw` points a push and the exit of a teleport.
    Zone {
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        class: Option<String>,
        lo: [f64; 3],
        hi: [f64; 3],
        #[serde(default)]
        yaw: Option<f32>,
        #[serde(default)]
        text: Option<String>,
    },
    /// A mirror hung on the wall at `at`, facing `normal` (Source); `w` × `h` units, else the usual size.
    Mirror {
        at: [f64; 3],
        normal: [f64; 3],
        #[serde(default)]
        w: Option<f64>,
        #[serde(default)]
        h: Option<f64>,
    },
    /// The mirror of `brush` made `w` × `h`, its middle where it was.
    MirrorSize { brush: u64, w: f64, h: f64 },
    /// Every mirror on the map and what its card warns of.
    Mirrors,
    /// A screen hung on the wall at `at`, facing `normal`; `w` units wide, else the usual size.
    Screen {
        at: [f64; 3],
        normal: [f64; 3],
        #[serde(default)]
        w: Option<f64>,
    },
    /// The camera of `brush`'s screen where a click on a surface at `at` with outward `normal` puts it.
    ScreenCamera { brush: u64, at: [f64; 3], normal: [f64; 3] },
    /// The camera moved to the view.
    CameraHere { camera: u64 },
    /// The view moved to the camera.
    CameraLook { camera: u64 },
    /// The tool waits for a click where the camera of `brush`'s screen goes.
    ScreenAskCamera { brush: u64 },
    CameraFov { camera: u64, fov: f64 },
    ScreenSize { brush: u64, w: f64 },
    ScreenMaterial { brush: u64, material: String },
    /// Every other screen shows the camera of `brush`'s screen.
    ScreenOneCamera { brush: u64 },
    ScreenSelect { brush: u64 },
    /// Every screen and camera, and what the screen cards warn of.
    Screens,
    /// The game's descriptions of a class (keys, choices, flags) or, with `query`, the classes found.
    Fgd {
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        query: Option<String>,
    },
}

pub fn action(world: &mut World, r: GameReq) -> ActionResult {
    match r {
        GameReq::Zone { kind, class, lo, hi, yaw, text } => zone(world, kind.as_deref(), class.as_deref(), lo, hi, yaw.unwrap_or(0.0), text),
        GameReq::Mirror { at, normal, w, h } => crate::mirror::place(world, at, normal, w, h),
        GameReq::MirrorSize { brush, w, h } => crate::mirror::resize(world, brush, w, h),
        GameReq::Mirrors => Ok(crate::mirror::info(world)),
        GameReq::Screen { at, normal, w } => crate::screen::place(world, at, normal, w),
        GameReq::ScreenCamera { brush, at, normal } => crate::screen::place_camera(world, brush, at, normal),
        GameReq::CameraHere { camera } => crate::screen::camera_here(world, camera),
        GameReq::CameraLook { camera } => crate::screen::look(world, camera),
        GameReq::ScreenAskCamera { brush } => crate::screen::ask_camera(world, brush),
        GameReq::CameraFov { camera, fov } => crate::screen::fov(world, camera, fov),
        GameReq::ScreenSize { brush, w } => crate::screen::resize(world, brush, w),
        GameReq::ScreenMaterial { brush, material } => crate::screen::set_look(world, brush, &material),
        GameReq::ScreenOneCamera { brush } => crate::screen::one_camera(world, brush),
        GameReq::ScreenSelect { brush } => crate::screen::select_screen(world, brush),
        GameReq::Screens => Ok(crate::screen::info(world)),
        GameReq::Fgd { class, query } => {
            let f = crate::fgd::current().ok_or("описания игровых объектов не прочитаны: нет папки игры")?;
            if let Some(c) = class {
                let c = f.class(&c).ok_or_else(|| format!("нет класса {c}"))?;
                return Ok(json!({
                    "class": c.name, "solid": c.solid, "line": c.line(),
                    "keys": c.keys.iter().map(|k| json!({"name": k.name, "kind": k.kind, "label": k.label, "default": k.default, "choices": k.choices})).collect::<Vec<_>>(),
                    "flags": c.flags.iter().map(|x| json!({"bit": x.bit, "label": x.label, "on": x.on})).collect::<Vec<_>>(),
                }));
            }
            let q = query.unwrap_or_default();
            let found: Vec<Value> = search(&f, &q).into_iter().take(60).map(|c| json!({"class": c.name, "solid": c.solid, "line": c.line()})).collect();
            Ok(json!({"files": f.files.len(), "classes": f.list().len(), "found": found}))
        }
    }
}

/// `w` (lower case) is in `hay` (lower case), also in another case form of a Russian word: «аптечку», «двери»,
/// «зоны» find «аптечка», «дверь», «зона».
pub fn word_in(hay: &str, w: &str) -> bool {
    let n = w.chars().count();
    hay.contains(w) || (n > 3 && hay.contains(&w.chars().take(n - 1).collect::<String>()))
}

/// Classes whose name, Russian name or description has every word of `q`, the ones with it in a name first.
pub fn search<'a>(f: &'a crate::fgd::Fgd, q: &str) -> Vec<&'a crate::fgd::Class> {
    let words: Vec<String> = q.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut v: Vec<(u8, &crate::fgd::Class)> = f
        .list()
        .into_iter()
        .filter_map(|c| {
            let name = format!("{} {}", c.name.to_lowercase(), crate::names::class_ru(&c.name).to_lowercase());
            let desc = c.desc.to_lowercase();
            if !words.iter().all(|w| word_in(&name, w) || word_in(&desc, w) || crate::findwords::text_means(&name, w)) {
                return None;
            }
            let rank = if words.iter().all(|w| word_in(&name, w)) {
                if words.first().is_some_and(|w| name.starts_with(w.as_str())) { 0 } else { 1 }
            } else if words.iter().all(|w| word_in(&name, w) || crate::findwords::text_means(&name, w)) {
                2
            } else {
                3
            };
            Some((rank, c))
        })
        .collect();
    v.sort_by(|a, b| (a.0, &a.1.name).cmp(&(b.0, &b.1.name)));
    v.into_iter().map(|(_, c)| c).collect()
}

/// Keys a new entity of `class` starts with: the defaults the game's descriptions give, as Hammer writes them.
pub fn fgd_defaults(class: &str) -> Vec<(String, String)> {
    let Some(f) = crate::fgd::current() else { return Vec::new() };
    let Some(c) = f.class(class) else { return Vec::new() };
    let mut kv: Vec<(String, String)> = c
        .keys
        .iter()
        .filter(|k| !k.default.is_empty() && !matches!(k.name.to_ascii_lowercase().as_str(), "origin" | "angles" | "targetname" | "classname"))
        .map(|k| (k.name.clone(), k.default.clone()))
        .collect();
    let flags: u32 = c.flags.iter().filter(|x| x.on).map(|x| x.bit).sum();
    if !c.flags.is_empty() {
        kv.push(("spawnflags".into(), flags.to_string()));
    }
    kv
}

fn zone(world: &mut World, kind: Option<&str>, class: Option<&str>, a: [f64; 3], b: [f64; 3], yaw: f32, text: Option<String>) -> ActionResult {
    if (0..3).any(|k| (a[k] - b[k]).abs() < 8.0) {
        return Err("Зона: каждая сторона хотя бы 8 единиц".into());
    }
    let lo = [0, 1, 2].map(|k| a[k].min(b[k]));
    let hi = [0, 1, 2].map(|k| a[k].max(b[k]));
    let k = kind.and_then(things::kind);
    let (cls, label, mut kv): (String, String, Vec<(String, String)>) = match (k, class) {
        (Some(k), _) => (k.class.to_string(), k.label.to_string(), k.keys.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()),
        (None, Some(c)) => {
            let solid = crate::fgd::current().and_then(|f| f.class(c).map(|x| x.solid));
            if solid == Some(false) {
                return Err(format!("{c} — не зона, а точка: её ставят в одно место, без размера"));
            }
            (c.to_string(), crate::names::class_ru(c), fgd_defaults(c))
        }
        (None, None) => return Err("give kind or class".into()),
    };
    if !crate::brushes::ensure_material(world, TRIGGER_MATERIAL) {
        return Err(format!("нет материала {TRIGGER_MATERIAL}"));
    }
    let key = k.map(|k| k.key).unwrap_or("");
    let bottom = [((lo[0] + hi[0]) / 2.0) as f32, ((lo[1] + hi[1]) / 2.0) as f32, lo[2] as f32];
    let mut points: Vec<(u64, Option<Ent>)> = Vec::new();
    let (sid, solid_text, owner, eid, parts) = {
        let mut ed = world.resource_mut::<Editor>();
        let (nl, sep) = (ed.doc.line_break(), ed.doc.output_sep());
        let mut names = Names::of(&ed.doc);
        let mut conn = String::new();
        let mut parts = json!({});
        let solid_text = crate::brushedit::box_solid(lo, hi, TRIGGER_MATERIAL, || ed.doc.alloc_id());
        let sid = crate::brushedit::key_id(&solid_text).ok_or("zone: no id")?;
        let eid = ed.doc.alloc_id();
        match key {
            "push" => kv.push(("pushdir".into(), fmt_vec3([0.0, round(yaw), 0.0]))),
            "teleport" => {
                let (plain, _) = names.fresh(things::zone_word(key));
                let exit_plain = format!("{plain}: выход");
                let exit_name = names.unique(&crate::mech::translit(&exit_plain));
                let o = things::teleport_exit(bottom, yaw);
                let mut e = Ent { kv: vec![("classname".into(), "info_teleport_destination".into()), ("angles".into(), fmt_vec3([0.0, round(yaw), 0.0]))], subs: String::new() };
                e.set("targetname", exit_name.clone());
                e.set(NAME_KEY, exit_plain);
                e.set("origin", fmt_vec3(o));
                let pid = ed.doc.alloc_id();
                points.push((pid, Some(e)));
                kv.push(("target".into(), exit_name));
                kv.push((NAME_KEY.into(), plain));
                parts["exit"] = json!(pid);
            }
            "hint" => {
                let (plain, _) = names.fresh(things::zone_word(key));
                let text_plain = format!("{plain}: текст");
                let text_name = names.unique(&crate::mech::translit(&text_plain));
                let mut e = Ent { kv: vec![("classname".into(), "game_text".into())], subs: String::new() };
                for (k, v) in things::hint_text_keys(text.as_deref().filter(|t| !t.trim().is_empty()).unwrap_or("Подсказка")) {
                    e.set(&k, v);
                }
                e.set("targetname", text_name.clone());
                e.set(NAME_KEY, text_plain);
                // it stands in the zone so it is found and moved with it
                e.set("origin", fmt_vec3([bottom[0], bottom[1], bottom[2] + (hi[2] - lo[2]) as f32 * 0.5]));
                let pid = ed.doc.alloc_id();
                points.push((pid, Some(e)));
                conn = outputs::block(&[Output { sep, ..Output::new("OnStartTouch", &text_name, "Display") }], nl);
                kv.push((NAME_KEY.into(), plain));
                parts["text"] = json!(pid);
            }
            _ => {}
        }
        let mut full = vec![("classname".to_string(), cls.clone())];
        full.extend(kv);
        (sid, solid_text, SolidOwner::New { id: eid, kv: full, conn }, eid, parts)
    };
    editor::apply_mixed(world, &label, points, vec![(sid, Some(solid_text), owner)])?;
    crate::brushes::select(world, vec![sid], false, Some(sid), None);
    let mut v = json!({"id": eid, "brush": sid, "class": cls});
    if let Some(o) = parts.as_object() {
        for (k, x) in o {
            v[k] = x.clone();
        }
    }
    Ok(v)
}

fn round(v: f32) -> f32 {
    let r = v.rem_euclid(360.0).round();
    if r >= 360.0 { 0.0 } else { r }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_russian_word_is_found_in_another_case_form() {
        assert!(super::word_in("аптечка · item_healthkit", "аптечку"));
        assert!(super::word_in("дверь, которая едет", "двери"));
        assert!(super::word_in("npc_zombie", "npc_zombie"));
        assert!(!super::word_in("зона", "дым"));
    }
}
