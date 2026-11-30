//! «Звуки места»: each env_soundscape as a zone of its own colour, in 3D and on the view from above. A
//! click picks a zone, its kind changes from plain names, a zone is added where the ground is clicked or
//! taken away, and the «дыры» of the listener show where nothing plays and where several compete.
//!
//! A zone is a sphere of the soundscape's radius around it; radius −1 reaches as far as it is seen.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32};
use serde_json::{Value, json};

use crate::MainCam;
use crate::actions::{Action, ActionResult, Actions};
use crate::doc::{Ent, fmt_num, fmt_vec3};
use crate::editor::{self, Editor, Selection};
use crate::litbake::bv;
use crate::world::{WorldReq, WorldUi};

/// The map's own soundscapes in plain words; others keep their script names.
pub static KINDS: &[(&str, &str)] = &[
    ("widowsfield.wild", "Дикое поле: ветер и травы"),
    ("widowsfield.yard", "Двор: жильё рядом"),
    ("widowsfield.grave", "Кладбище"),
    ("widowsfield.crypt", "Склеп"),
    ("widowsfield.ruins", "Руины"),
    ("widowsfield.room", "Внутри дома"),
    ("widowsfield.cave", "Пещера"),
    ("widowsfield.cave.lake", "Пещерное озеро"),
    ("widowsfield.river", "Река"),
    ("widowsfield.mill", "Мельница снаружи"),
    ("widowsfield.mill.room", "Внутри мельницы"),
];

/// Soundscapes every Garry's Mod install has (Half-Life 2 and the game's own), for a map without its own.
pub static STOCK: &[(&str, &str)] = &[
    ("construct.outside", "Под открытым небом: ветер"),
    ("coast.cliffside", "Обрыв: сильный ветер"),
    ("d1_canals.shore_and_reeds", "Берег с камышом"),
    ("coast.general_shoreline", "Морской берег"),
    ("d1_town.Street", "Мёртвая деревня"),
    ("coast.general_oldwoodbuilding", "Старый деревянный дом"),
    ("d1_town.WoodBuilding", "Внутри дома"),
    ("construct.inside", "Внутри: тихо"),
    ("d1_canals.general_dripping_tunnel", "Сырой подвал, капает вода"),
    ("d1_town.CaveTunnel", "Пещера"),
    ("d1_town.WaterCave", "Пещера с водой"),
];

const PALETTE: &[[u8; 3]] = &[[120, 190, 110], [220, 170, 90], [150, 140, 210], [110, 110, 150], [190, 130, 100], [230, 210, 140], [90, 150, 170], [110, 200, 210], [90, 170, 240], [200, 120, 170], [240, 150, 200]];

/// The plain-named soundscapes for this map: its own on the working copy, the stock ones elsewhere.
pub fn kinds(plain: bool) -> &'static [(&'static str, &'static str)] {
    if plain { STOCK } else { KINDS }
}

fn known(name: &str) -> Option<(usize, &'static str)> {
    let find = |l: &'static [(&'static str, &'static str)]| l.iter().position(|(k, _)| k.eq_ignore_ascii_case(name)).map(|i| (i, l[i].1));
    find(KINDS).or_else(|| find(STOCK))
}

/// Kind of a new zone when none was picked: the first plain-named one the content has.
pub fn default_kind(plain: bool, names: &[String]) -> String {
    let l = kinds(plain);
    l.iter().find(|(k, _)| names.iter().any(|n| n.eq_ignore_ascii_case(k))).unwrap_or(&l[0]).0.to_string()
}

/// Radius of a new zone, units (about 19 m).
pub const NEW_RADIUS: f32 = 1000.0;
/// Zones are drawn this far from the camera.
const DRAW_RANGE: f32 = 9000.0;

pub fn title(name: &str) -> String {
    known(name).map(|(_, t)| t.to_string()).unwrap_or_else(|| name.to_string())
}

pub fn colour(name: &str) -> [u8; 3] {
    if let Some((i, _)) = known(name) {
        return PALETTE[i % PALETTE.len()];
    }
    let h = name.bytes().fold(2166136261u32, |h, b| (h ^ b.to_ascii_lowercase() as u32).wrapping_mul(16777619));
    let c = Color::hsl((h % 360) as f32, 0.5, 0.6).to_srgba();
    [(c.red * 255.0) as u8, (c.green * 255.0) as u8, (c.blue * 255.0) as u8]
}

pub fn c32(name: &str) -> Color32 {
    let c = colour(name);
    Color32::from_rgb(c[0], c[1], c[2])
}

#[derive(Clone, Debug)]
pub struct Zone {
    pub id: u64,
    pub name: String,
    /// Source space.
    pub at: [f32; 3],
    /// −1: as far as it is seen.
    pub radius: f32,
    pub off: bool,
}

pub fn list(ed: &Editor) -> Vec<Zone> {
    ed.doc
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("env_soundscape"))
        .filter_map(|(id, e)| {
            Some(Zone {
                id,
                name: e.get("soundscape").unwrap_or("").to_string(),
                at: e.vec3("origin")?,
                radius: e.get("radius").and_then(|v| v.trim().parse().ok()).unwrap_or(128.0),
                off: e.get("StartDisabled").or(e.get("startdisabled")).is_some_and(|v| v.trim() == "1"),
            })
        })
        .collect()
}

/// The zone a point is in: the smallest sphere holding it (`flat`: by the circle seen from above).
pub fn zone_at(zs: &[Zone], p: [f32; 3], flat: bool) -> Option<u64> {
    zs.iter()
        .filter(|z| z.radius > 0.0)
        .filter(|z| {
            let d = [p[0] - z.at[0], p[1] - z.at[1], if flat { 0.0 } else { p[2] - z.at[2] }];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= z.radius
        })
        .min_by(|a, b| a.radius.total_cmp(&b.radius))
        .map(|z| z.id)
}

/// The one selected soundscape, if the selection is exactly that.
pub fn selected(ed: &Editor, sel: &Selection) -> Option<u64> {
    if sel.ids.len() != 1 {
        return None;
    }
    let id = *sel.ids.iter().next()?;
    ed.doc.get(id).filter(|e| e.class().eq_ignore_ascii_case("env_soundscape")).map(|_| id)
}

fn zone_json(z: &Zone) -> Value {
    json!({"id": z.id, "name": z.name, "title": title(&z.name), "at": z.at, "radius": z.radius, "off": z.off})
}

fn select(world: &mut World, ids: Option<Vec<u64>>) {
    let clear = ids.is_none();
    world.resource_mut::<Actions>().push(Action::Select { ids, add: false, remove: false, toggle: false, clear, min: None, max: None, exact: true });
}

/// The zone ops of Action::World; None for ops that are not about zones.
pub fn op(world: &mut World, r: &WorldReq) -> Option<ActionResult> {
    Some(match r.op.as_str() {
        "zones" => {
            if let Some(on) = r.on {
                world.resource_mut::<WorldUi>().zones_on = on;
            }
            Ok(state(world))
        }
        "holes" => {
            if let Some(on) = r.on {
                world.resource_mut::<crate::listen::Listen>().set_holes(on);
            }
            Ok(state(world))
        }
        "listen" => {
            crate::listen::preview(world, r.scape.as_deref());
            world.resource_mut::<WorldUi>().listening = r.scape.clone();
            Ok(state(world))
        }
        "zone_pick" => {
            let p = match r.at {
                Some(p) => p,
                None => return Some(Err("at".into())),
            };
            let id = zone_at(&list(world.resource::<Editor>()), p, r.flat);
            select(world, id.map(|i| vec![i]));
            Ok(json!({"id": id}))
        }
        "zone_kind" | "zone_radius" | "zone_remove" => {
            let id = match r.id {
                Some(i) => i,
                None => return Some(Err("id".into())),
            };
            let Some(mut e) = world.resource::<Editor>().doc.get(id).cloned().filter(|e| e.class().eq_ignore_ascii_case("env_soundscape")) else {
                return Some(Err(format!("{id}: это не звук места")));
            };
            let (label, after) = match r.op.as_str() {
                "zone_kind" => {
                    let Some(s) = r.scape.as_deref().filter(|s| !s.trim().is_empty() && !s.contains('"')) else { return Some(Err("scape".into())) };
                    e.set("soundscape", s);
                    (format!("Звуки места: «{}»", title(s)), Some(e))
                }
                "zone_radius" => {
                    let Some(v) = r.radius else { return Some(Err("radius".into())) };
                    e.set("radius", if v < 0.0 { "-1".to_string() } else { fmt_num(v.round().max(16.0)) });
                    ("Звуки места: как далеко слышно".to_string(), Some(e))
                }
                _ => ("Звуки места: убрать зону".to_string(), None),
            };
            if after.is_none() {
                select(world, None);
            }
            editor::apply_stroke(world, &label, vec![(id, after)], r.stroke).map(|_| state(world))
        }
        "zone_add" => {
            let Some(mut p) = r.at else { return Some(Err("at".into())) };
            if r.flat {
                // from above: down onto whatever is there
                let top = bv(Vec3::new(p[0], p[1], 32000.0));
                let Some(h) = editor::cast(world, top, Vec3::NEG_Y, &Default::default(), false) else { return Some(Err("там нет земли".into())) };
                p[2] = 32000.0 - h.t;
            }
            // at ear height above the ground, as the generator sets them
            p[2] += 64.0;
            let name = {
                let w = world.resource::<WorldUi>();
                r.scape.clone().or_else(|| w.zone_kind.clone()).unwrap_or_else(|| default_kind(w.plain, w.scape_names.as_deref().unwrap_or_default()))
            };
            let radius = r.radius.unwrap_or(NEW_RADIUS);
            let e = Ent {
                kv: vec![
                    ("classname".into(), "env_soundscape".into()),
                    ("origin".into(), fmt_vec3(p)),
                    ("soundscape".into(), name.clone()),
                    ("radius".into(), if radius < 0.0 { "-1".into() } else { fmt_num(radius.round()) }),
                    ("StartDisabled".into(), "0".into()),
                ],
                subs: String::new(),
            };
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            world.resource_mut::<WorldUi>().zone_add = false;
            match editor::apply_stroke(world, &format!("Звуки места: новая зона «{}»", title(&name)), vec![(id, Some(e))], None) {
                Ok(_) => {
                    select(world, Some(vec![id]));
                    let mut s = state(world);
                    s["added"] = json!(id);
                    Ok(s)
                }
                Err(e) => Err(e),
            }
        }
        "zone_arm" => {
            let mut w = world.resource_mut::<WorldUi>();
            w.zone_add = r.on.unwrap_or(!w.zone_add);
            if let Some(s) = &r.scape {
                w.zone_kind = Some(s.clone());
            }
            Ok(state(world))
        }
        _ => return None,
    })
}

pub fn state(world: &mut World) -> Value {
    let zs = world.get_resource::<Editor>().map(list).unwrap_or_default();
    let w = world.resource::<WorldUi>();
    let l = world.get_resource::<crate::listen::Listen>();
    let sel = world.get_resource::<Editor>().zip(world.get_resource::<Selection>()).and_then(|(e, s)| selected(e, s));
    json!({
        "zones_on": w.zones_on,
        "adding": w.zone_add,
        "kind_for_new": w.zone_kind,
        "kinds": kinds(w.plain).iter().filter(|(k, _)| w.scape_names.as_ref().is_some_and(|n| n.iter().any(|n| n.eq_ignore_ascii_case(k)))).map(|(k, t)| json!({"name": k, "title": t})).collect::<Vec<_>>(),
        "listening": l.and_then(|l| l.previewing()),
        "selected": sel,
        "count": zs.len(),
        "everywhere": zs.iter().filter(|z| z.radius < 0.0).count(),
        "zones": zs.iter().map(zone_json).collect::<Vec<_>>(),
        "holes_on": l.is_some_and(|l| l.holes_on()),
        "holes_busy": l.is_some_and(|l| l.holes_busy()),
        "holes": l.and_then(|l| l.holes()).map(|(g, c)| json!({"silent": g.len(), "contested": c.len()})),
    })
}

// ------------------------------------------------------------------------------------------ 3D

fn bcol(c: [u8; 3], a: f32) -> Color {
    Color::srgba(c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, a)
}

fn draw(mut g: Gizmos, w: Res<WorldUi>, sel: Res<Selection>, ed: Option<Res<Editor>>, cam: Query<&GlobalTransform, With<MainCam>>) {
    let (true, Some(ed)) = (w.open && w.zones_on, ed) else { return };
    let Some(c) = cam.iter().next().map(|t| t.translation()) else { return };
    let picked = selected(&ed, &sel);
    for z in list(&ed) {
        let at = bv(Vec3::from_array(z.at));
        let on = picked == Some(z.id);
        let col = colour(&z.name);
        let a = if on { 1.0 } else if z.off { 0.25 } else { 0.6 };
        if z.radius > 0.0 {
            if at.distance(c) > DRAW_RANGE + z.radius {
                continue;
            }
            g.sphere(Isometry3d::from_translation(at), z.radius, bcol(col, a));
            if on {
                g.circle(Isometry3d::new(at, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), z.radius * 0.98, bcol(col, 1.0));
            }
        } else {
            if at.distance(c) > DRAW_RANGE {
                continue;
            }
            // reaches as far as it is seen: a beacon instead of a sphere
            g.circle(Isometry3d::new(at, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 96.0, bcol(col, a));
            g.line(at, at + Vec3::Y * 320.0, bcol(col, a));
        }
    }
}

/// A click in the 3D view while the zones are shown: picks the zone under the cursor, or puts the new one
/// there. True when the click was taken.
pub fn viewport(world: &mut World, hit: Option<(Vec3, Vec3)>, over_ui: bool, pressed: bool, handle: bool) -> bool {
    let w = world.resource::<WorldUi>();
    if !(w.open && w.zones_on) || over_ui || !pressed || handle {
        return false;
    }
    let adding = w.zone_add;
    let Some((p, _)) = hit else { return adding };
    let at = crate::scene::to_source(p);
    let req = if adding {
        WorldReq { op: "zone_add".into(), at: Some(at), ..Default::default() }
    } else {
        if zone_at(&list(world.resource::<Editor>()), [at[0], at[1], at[2] + 64.0], false).is_none() {
            return false;
        }
        WorldReq { op: "zone_pick".into(), at: Some([at[0], at[1], at[2] + 64.0]), ..Default::default() }
    };
    world.resource_mut::<Actions>().push(Action::World(req));
    true
}

// ------------------------------------------------------------------------------------------ from above

/// What the view from above needs of the zones.
pub struct Top<'a> {
    pub w: &'a mut WorldUi,
    pub listen: Option<&'a crate::listen::Listen>,
    pub list: Vec<Zone>,
    pub picked: Option<u64>,
}

impl Top<'_> {
    /// Circles of the zones and the cells of the holes; `at` puts a Source point (x, y) on the screen.
    pub fn paint(&self, p: &egui::Painter, scale: f32, at: impl Fn(f32, f32) -> egui::Pos2) {
        if let Some((gaps, contested)) = self.listen.and_then(|l| l.holes()) {
            let half = 256.0 * scale;
            for g in gaps {
                let s = crate::litbake::src(*g);
                p.rect_filled(egui::Rect::from_center_size(at(s.x, s.y), egui::vec2(half * 2.0, half * 2.0).max(egui::vec2(4.0, 4.0))), 0.0, Color32::from_rgba_unmultiplied(230, 40, 40, 70));
            }
            for (g, _) in contested {
                let s = crate::litbake::src(*g);
                p.rect_filled(egui::Rect::from_center_size(at(s.x, s.y), egui::vec2(half * 2.0, half * 2.0).max(egui::vec2(4.0, 4.0))), 0.0, Color32::from_rgba_unmultiplied(240, 210, 40, 70));
            }
        }
        for z in &self.list {
            let c = at(z.at[0], z.at[1]);
            let col = c32(&z.name);
            let on = self.picked == Some(z.id);
            if z.radius > 0.0 {
                let r = z.radius * scale;
                p.circle_filled(c, r, col.gamma_multiply(if on { 0.28 } else { 0.12 }));
                p.circle_stroke(c, r, egui::Stroke::new(if on { 2.5 } else { 1.0 }, col.gamma_multiply(if z.off { 0.4 } else { 1.0 })));
            } else {
                p.circle_stroke(c, 7.0, egui::Stroke::new(if on { 2.5 } else { 1.5 }, col));
                p.circle_filled(c, 3.0, col);
            }
        }
    }

    /// A click from above at Source (x, y): the new zone when one is being added, else the zone there.
    pub fn click(&mut self, x: f32, y: f32, actions: &mut Actions) -> bool {
        if self.w.zone_add {
            actions.push(Action::World(WorldReq { op: "zone_add".into(), at: Some([x, y, 0.0]), flat: true, ..Default::default() }));
            return true;
        }
        if zone_at(&self.list, [x, y, 0.0], true).is_none() {
            return false;
        }
        actions.push(Action::World(WorldReq { op: "zone_pick".into(), at: Some([x, y, 0.0]), flat: true, ..Default::default() }));
        true
    }
}

pub fn add(app: &mut App) {
    app.add_systems(Update, draw);
}
