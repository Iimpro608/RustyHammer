//! «Экран с камеры»: a func_monitor panel on a wall that shows what a point_camera sees, hung by a click on the
//! wall and a second click where the camera stands; their cards, and the limits the game puts on them told where
//! a person runs into them. The game has one picture for every camera (`_rt_Camera`): all screens of a map show
//! the same camera, whichever drew last.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult};
use crate::brushes::Brushes;
use crate::doc::{Doc, Ent, Head, SolidOwner};
use crate::editor::{self, Editor};
use crate::gameobj::GameReq;
use crate::icons::{Icon, IconSet};
use crate::mirror::{Mirror, level};
use crate::ui::theme;

type V3 = [f64; 3];

pub const CLASS: &str = "func_monitor";
pub const CAMERA: &str = "point_camera";
/// Looks of the picture: the game's screen materials that show the camera.
pub const LOOKS: [(&str, &str); 2] = [("Чистая картинка", "DEV/DEV_TVMONITORNONOISE"), ("Старый телевизор", "DEV/DEV_TVMONITOR1A")];
/// The camera picture's stand-in for the compiler (`%tooltexture` dev/dev_monitor) is this many texels across:
/// the face is sized by it, so the picture fills the face once.
const PICTURE: f64 = 256.0;
/// A new screen, wide × high: about 1.2 × 0.7 m, as wide as the player's screen.
pub const SIZE: [f32; 2] = [64.0, 36.0];
/// One press of «меньше» / «больше», in width; the height keeps 16:9.
pub const STEP: f64 = 16.0;
pub const MIN: f64 = 32.0;
pub const MAX: f64 = 512.0;
/// Marks a screen hung here: a panel of the known shape, which the card may rebuild at another size.
const OWN: &str = "rh_screen";
pub const FOV: f64 = 90.0;
pub const FOV_STEP: f64 = 10.0;
pub const FOV_MIN: f64 = 20.0;
pub const FOV_MAX: f64 = 120.0;
/// A camera stands this far out of a wall or under a ceiling, and this high over a floor (a camera on a stand).
const OUT: f64 = 12.0;
const STAND: f64 = 48.0;

fn height_of(w: f64) -> f64 {
    (w * 9.0 / 16.0).round()
}

fn metres(u: f64) -> String {
    format!("{} м", crate::names::num(u / crate::tools::UNITS_PER_M as f64, 1))
}

fn class_of(doc: &Doc, owner: &SolidOwner) -> Option<String> {
    doc.owner_kv(owner)?.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v)
}

fn key_of(kv: &[(String, String)], k: &str) -> Option<String> {
    kv.iter().rev().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.clone())
}

fn is_screen(doc: &Doc, owner: &SolidOwner) -> bool {
    class_of(doc, owner).is_some_and(|c| c.eq_ignore_ascii_case(CLASS))
}

fn is_own(doc: &Doc, owner: &SolidOwner) -> bool {
    doc.owner_kv(owner).is_some_and(|kv| kv.iter().any(|(k, _)| k.eq_ignore_ascii_case(OWN)))
}

/// A camera on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub id: u64,
    pub name: String,
    pub origin: V3,
    /// pitch, yaw, roll as written
    pub angles: V3,
    pub fov: f64,
}

fn parse3(s: &str) -> Option<V3> {
    let v: Vec<f64> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3).then(|| [v[0], v[1], v[2]])
}

pub fn cameras(doc: &Doc) -> Vec<Camera> {
    doc.points()
        .filter_map(|(id, e)| {
            if !e.class().eq_ignore_ascii_case(CAMERA) {
                return None;
            }
            Some(Camera {
                id,
                name: e.get("targetname").unwrap_or("").to_string(),
                origin: e.get("origin").and_then(parse3).unwrap_or([0.0; 3]),
                angles: e.get("angles").and_then(parse3).unwrap_or([0.0; 3]),
                fov: e.get("FOV").and_then(|v| v.trim().parse().ok()).unwrap_or(FOV),
            })
        })
        .collect()
}

/// A screen on the map: its panel read back like a mirror's, the camera it is aimed at by name.
#[derive(Clone, Debug)]
pub struct Screen {
    pub panel: Mirror,
    pub own: bool,
    pub target: String,
    /// The picture's material: of the front side of a screen hung here, else the first side not of a tool.
    pub material: String,
}

/// The side of a screen hung here that shows the picture: [crate::mirror::panel_text] writes it first.
const FRONT: usize = 0;

pub fn screens(doc: &Doc) -> Vec<Screen> {
    doc.solids()
        .filter(|(_, o)| is_screen(doc, o))
        .filter_map(|(id, o)| {
            let text = doc.solid(id)?;
            let own = is_own(doc, o);
            let panel = crate::mirror::rounded(crate::mirror::read_face(o.entity()?, id, text, own.then_some(FRONT))?);
            let kv = doc.owner_kv(o).unwrap_or_default();
            let sides: Vec<String> = crate::brushedit::side_kvs(text).into_iter().filter_map(|kv| key_of(&kv, "material")).collect();
            let material = if own { sides.get(FRONT).cloned() } else { sides.into_iter().find(|m| !m.to_ascii_uppercase().starts_with("TOOLS/")) }.unwrap_or_default();
            Some(Screen { panel, own, target: key_of(&kv, "target").unwrap_or_default(), material })
        })
        .collect()
}

/// `brush` is a screen's: the camera step may go on for it.
pub fn is_screen_brush(doc: &Doc, brush: u64) -> bool {
    doc.solid(brush).is_some() && doc.solid_owner(brush).is_some_and(|o| is_screen(doc, o))
}

fn camera_of<'a>(s: &Screen, cams: &'a [Camera]) -> Option<&'a Camera> {
    (!s.target.is_empty()).then(|| cams.iter().find(|c| c.name.eq_ignore_ascii_case(&s.target))).flatten()
}

/// A point inside a block that is drawn and solid: a camera there sees the inside of walls.
fn in_block(b: &Brushes, p: V3) -> bool {
    b.info.values().any(|i| {
        !i.geo.disp && !i.geo.tools && !i.geo.water && p.iter().enumerate().all(|(k, v)| *v > i.geo.lo[k] && *v < i.geo.hi[k])
            && i.geo.planes.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] < d - 1.0)
    })
}

/// What the game will do wrong with a screen, in plain words. `others` are the cameras the other screens
/// show; `inside` whether its camera stands in a block.
pub fn warnings(cam: Option<&Camera>, others: &BTreeSet<String>, inside: bool) -> Vec<String> {
    let mut out = Vec::new();
    match cam {
        None => out.push("К экрану не подключена камера: своей картинки в игре у него не будет. Поставьте камеру кнопкой ниже.".to_string()),
        Some(c) => {
            if inside {
                out.push("Камера стоит внутри блока: она увидит изнанку стен. Поставьте камеру заново или передвиньте её.".into());
            }
            // the game's screen materials share one picture (_rt_Camera): cameras drawn in one frame overwrite it
            if others.iter().any(|o| !o.eq_ignore_ascii_case(&c.name)) {
                out.push(
                    "На других экранах карты — другие камеры. У экранов игры одна общая картинка: когда игра рисует несколько камер сразу, все экраны покажут кадр одной из них. Надёжнее подключить экраны к одной камере."
                        .into(),
                );
            }
        }
    }
    out
}

/// What the screen card shows.
#[derive(Clone, Debug)]
pub struct ScreenView {
    pub screen: Screen,
    pub camera: Option<Camera>,
    pub warnings: Vec<String>,
    /// Screens hung here that show other cameras: the card offers to aim them at this one.
    pub split: usize,
    /// Other screens that show the same camera: a change of it changes their picture too.
    pub shared: usize,
}

/// Screens hung here, other than `s`, that show another camera than `name`.
fn apart<'a>(s: &Screen, name: &str, all: &'a [Screen], cams: &[Camera]) -> Vec<&'a Screen> {
    all.iter().filter(|o| o.own && o.panel.solid != s.panel.solid && camera_of(o, cams).is_some_and(|c| !c.name.eq_ignore_ascii_case(name))).collect()
}

fn view_of(b: Option<&Brushes>, s: Screen, all: &[Screen], cams: &[Camera]) -> ScreenView {
    let cam = camera_of(&s, cams).cloned();
    let others: BTreeSet<String> = all.iter().filter(|o| o.panel.solid != s.panel.solid).filter_map(|o| camera_of(o, cams)).map(|c| c.name.to_ascii_lowercase()).collect();
    let inside = cam.as_ref().is_some_and(|c| b.is_some_and(|b| in_block(b, c.origin)));
    let warnings = warnings(cam.as_ref(), &others, inside);
    let split = cam.as_ref().map_or(0, |c| apart(&s, &c.name, all, cams).len());
    let shared = cam.as_ref().map_or(0, |c| all.iter().filter(|o| o.panel.solid != s.panel.solid && o.target.eq_ignore_ascii_case(&c.name)).count());
    ScreenView { screen: s, camera: cam, warnings, split, shared }
}

/// The selection is one screen's brush.
pub fn view(ed: &Editor, b: &Brushes, ids: &BTreeSet<u64>) -> Option<ScreenView> {
    let [id] = ids.iter().copied().collect::<Vec<_>>()[..] else { return None };
    let owner = ed.doc.solid_owner(id)?;
    if !is_screen(&ed.doc, owner) {
        return None;
    }
    let all = screens(&ed.doc);
    let s = all.iter().find(|s| s.panel.solid == id)?.clone();
    Some(view_of(Some(b), s, &all, &cameras(&ed.doc)))
}

/// What the camera card shows: the camera and the screens that show it.
#[derive(Clone, Debug)]
pub struct CameraView {
    pub camera: Camera,
    pub screens: Vec<u64>,
}

/// The selection is one camera.
pub fn camera_view(ed: &Editor, ids: &BTreeSet<u64>) -> Option<CameraView> {
    let [id] = ids.iter().copied().collect::<Vec<_>>()[..] else { return None };
    let camera = cameras(&ed.doc).into_iter().find(|c| c.id == id)?;
    let screens = screens(&ed.doc).into_iter().filter(|s| !camera.name.is_empty() && s.target.eq_ignore_ascii_case(&camera.name)).map(|s| s.panel.solid).collect();
    Some(CameraView { camera, screens })
}

// ------------------------------------------------------------------------------------------ actions

fn screen_of(doc: &Doc, brush: u64) -> Result<(Screen, SolidOwner), String> {
    let owner = doc.solid_owner(brush).cloned().ok_or("нет такого блока")?;
    if !is_screen(doc, &owner) {
        return Err("это не экран".into());
    }
    let s = screens(doc).into_iter().find(|s| s.panel.solid == brush).ok_or("экран не читается")?;
    Ok((s, owner))
}

/// The screen's brush selected and its card in front.
fn show(world: &mut World, brush: u64) {
    crate::brushes::select(world, vec![brush], false, Some(brush), None);
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        if u.tool == crate::ui::Tool::Thing {
            u.tool = crate::ui::Tool::Move;
        }
        u.thing.camera_for = None;
    }
    crate::ui::open_card(world);
}

/// A new screen hung on the wall at `at` (Source), facing `normal`; the tool then waits for the camera's place.
pub fn place(world: &mut World, at: V3, normal: V3, w: Option<f64>) -> ActionResult {
    let n = level(normal).ok_or("Экран вешают на стену, не на пол и не на потолок")?;
    let w = w.unwrap_or(SIZE[0] as f64).clamp(MIN, MAX).round();
    let material = LOOKS[0].1;
    for m in [material, "TOOLS/TOOLSNODRAW"] {
        if !crate::brushes::ensure_material(world, m) {
            return Err(format!("нет материала {m}"));
        }
    }
    let square = n[0] == 0.0 || n[1] == 0.0;
    let at = if square { at.map(|v| v.round()) } else { [at[0], at[1], at[2].round()] };
    let behind = world.get_resource::<Brushes>().and_then(|b| b.pick_ray([at[0] + n[0] * 4.0, at[1] + n[1] * 4.0, at[2]], [-n[0], -n[1], -n[2]]));
    if !behind.is_some_and(|(_, t)| t <= 6.0) {
        return Err("Здесь нет стены: экран вешают на стену".into());
    }
    let (sid, text, eid) = {
        let mut ed = world.resource_mut::<Editor>();
        let text = crate::mirror::panel_text(at, n, w, height_of(w), material, Some(PICTURE), || ed.doc.alloc_id());
        let sid = crate::brushedit::key_id(&text).ok_or("screen: no id")?;
        (sid, text, ed.doc.alloc_id())
    };
    let owner = SolidOwner::New { id: eid, kv: vec![("classname".into(), CLASS.into()), ("target".into(), String::new()), (OWN.into(), "1".into())], conn: String::new() };
    editor::apply_mixed(world, "Экран с камеры", vec![], vec![(sid, Some(text), owner)])?;
    crate::brushes::select(world, vec![sid], false, Some(sid), None);
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        u.thing.camera_for = Some(sid);
    }
    Ok(json!({"id": eid, "brush": sid}))
}

/// The editor's view direction: yaw and pitch in the map's way (pitch down positive).
fn eye(world: &mut World) -> Option<(V3, f64, f64)> {
    let (_, tf) = crate::actions::main_cam_pub(world)?;
    let p = crate::scene::to_source(tf.translation);
    let d = crate::scene::to_source(tf.forward().as_vec3());
    let yaw = yaw_of(d[1] as f64, d[0] as f64);
    let pitch = -(d[2] as f64).clamp(-1.0, 1.0).asin().to_degrees();
    Some((p.map(|v| v as f64), pitch, yaw))
}

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// A yaw in (−180, 180], so a wall facing −x reads 180 whichever sign its zero came with.
fn yaw_of(y: f64, x: f64) -> f64 {
    let a = r1(y.atan2(x).to_degrees());
    if a <= -180.0 { a + 360.0 } else { a }
}

/// Where a camera put by a click on a surface at `hit` with outward `n` stands, and its angles: out of a wall,
/// a little down; on a floor on a stand, and under a ceiling looking down, both the way the view looks.
pub fn camera_spot(hit: V3, n: V3, view_yaw: f64) -> (V3, V3) {
    let yaw = yaw_of(view_yaw.to_radians().sin(), view_yaw.to_radians().cos());
    let (p, a) = if n[2] > 0.7 {
        ([hit[0], hit[1], hit[2] + STAND], [0.0, yaw, 0.0])
    } else if n[2] < -0.7 {
        ([hit[0], hit[1], hit[2] - OUT], [30.0, yaw, 0.0])
    } else {
        let l = n[0].hypot(n[1]).max(1e-6);
        ([hit[0] + n[0] / l * OUT, hit[1] + n[1] / l * OUT, hit[2]], [10.0, yaw_of(n[1], n[0]), 0.0])
    };
    // whole units, as a camera put by hand in the game's editor
    (p.map(f64::round), a)
}

fn fmt3(v: V3) -> String {
    let f = |x: f64| crate::brushedit::fmt(x, 1);
    format!("{} {} {}", f(v[0]), f(v[1]), f(v[2]))
}

/// The screen of `brush` gets a camera at `origin` with `angles`: a new one, or its own camera moved. One step.
fn set_camera(world: &mut World, brush: u64, origin: V3, angles: V3, label: &str) -> ActionResult {
    let (s, owner) = screen_of(&world.resource::<Editor>().doc, brush)?;
    let eid = owner.entity().ok_or("экран без объекта")?;
    let cams = cameras(&world.resource::<Editor>().doc);
    let (cid, mut cam, head) = match camera_of(&s, &cams) {
        Some(c) => (c.id, world.resource::<Editor>().doc.get(c.id).cloned().ok_or("нет камеры")?, None),
        None => {
            let ed = world.resource::<Editor>();
            let (plain, name) = crate::mech::fresh_name(&ed.doc, "Камера");
            let cam = Ent {
                kv: vec![
                    ("classname".into(), CAMERA.into()),
                    ("targetname".into(), name.clone()),
                    (crate::mech::NAME_KEY.into(), plain),
                    ("FOV".into(), crate::brushedit::fmt(FOV, 0)),
                    // a square picture (_rt_Camera), of which the screen shows the middle band
                    ("UseScreenAspectRatio".into(), "0".into()),
                    ("fogEnable".into(), "0".into()),
                    ("spawnflags".into(), "0".into()),
                ],
                subs: String::new(),
            };
            let before = ed.doc.head(eid).ok_or("экран без объекта")?;
            let mut after = before.clone();
            after.set("target", name);
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            (id, cam, Some((eid, before, after)))
        }
    };
    cam.set("origin", fmt3(origin));
    cam.set("angles", fmt3(angles));
    editor::apply_full(world, label, vec![(cid, Some(cam))], head.into_iter().collect(), None)?;
    Ok(json!({"camera": cid, "brush": brush}))
}

/// The second click: the camera of `brush`'s screen where a click on a surface at `hit` puts it.
pub fn place_camera(world: &mut World, brush: u64, hit: V3, normal: V3) -> ActionResult {
    let yaw = eye(world).map_or(0.0, |e| e.2);
    let (at, angles) = camera_spot(hit, normal, yaw);
    let v = set_camera(world, brush, at, angles, "Камера экрана")?;
    show(world, brush);
    Ok(v)
}

fn camera_by_id(world: &World, camera: u64) -> Result<(Camera, Ent), String> {
    let doc = &world.resource::<Editor>().doc;
    let c = cameras(doc).into_iter().find(|c| c.id == camera).ok_or("нет такой камеры")?;
    let e = doc.get(camera).cloned().ok_or("нет такой камеры")?;
    Ok((c, e))
}

/// The camera moved to where the view is now and looking the same way.
pub fn camera_here(world: &mut World, camera: u64) -> ActionResult {
    let (_, mut e) = camera_by_id(world, camera)?;
    let (p, pitch, yaw) = eye(world).ok_or("нет вида")?;
    e.set("origin", fmt3(p.map(r1)));
    e.set("angles", fmt3([r1(pitch), r1(yaw), 0.0]));
    editor::apply_full(world, "Камера отсюда", vec![(camera, Some(e))], vec![], None)?;
    Ok(json!({"camera": camera}))
}

/// The view moved to the camera, looking its way.
pub fn look(world: &mut World, camera: u64) -> ActionResult {
    let (c, _) = camera_by_id(world, camera)?;
    crate::actions::set_camera(world, c.origin.map(|v| v as f32), [c.angles[0] as f32, c.angles[1] as f32])
}

/// The tool waits for a click where the camera of `brush`'s screen goes.
pub fn ask_camera(world: &mut World, brush: u64) -> ActionResult {
    screen_of(&world.resource::<Editor>().doc, brush)?;
    let mut u = world.resource_mut::<crate::ui::UiState>();
    u.tool = crate::ui::Tool::Thing;
    u.thing.kind = "camera_screen";
    u.thing.camera_for = Some(brush);
    Ok(json!({"brush": brush}))
}

/// The camera's field of view.
pub fn fov(world: &mut World, camera: u64, fov: f64) -> ActionResult {
    let (_, mut e) = camera_by_id(world, camera)?;
    e.set("FOV", crate::brushedit::fmt(fov.clamp(FOV_MIN, FOV_MAX).round(), 0));
    editor::apply_full(world, "Обзор камеры", vec![(camera, Some(e))], vec![], None)?;
    Ok(json!({"camera": camera}))
}

/// The other screens hung here that show another camera show the camera of `brush`'s screen. Screens made
/// elsewhere keep theirs: their aim may be set by the map's logic. One step.
pub fn one_camera(world: &mut World, brush: u64) -> ActionResult {
    let doc = &world.resource::<Editor>().doc;
    let (s, _) = screen_of(doc, brush)?;
    let cams = cameras(doc);
    let name = camera_of(&s, &cams).ok_or("у экрана нет камеры")?.name.clone();
    let all = screens(doc);
    let mut heads: BTreeMap<u64, (Head, Head)> = BTreeMap::new();
    for o in apart(&s, &name, &all, &cams) {
        let Some(e) = doc.solid_owner(o.panel.solid).and_then(SolidOwner::entity) else { continue };
        let Some(before) = doc.head(e) else { continue };
        let mut after = before.clone();
        after.set("target", name.clone());
        heads.insert(e, (before, after));
    }
    let n = heads.len();
    editor::apply_full(world, "Экраны с одной камеры", vec![], heads.into_iter().map(|(e, (a, b))| (e, a, b)).collect(), None)?;
    Ok(json!({"changed": n}))
}

/// The screen of `brush` made `w` wide (16:9), its middle where it was.
pub fn resize(world: &mut World, brush: u64, w: f64) -> ActionResult {
    let (text, owner) = {
        let ed = world.resource::<Editor>();
        let (s, owner) = screen_of(&ed.doc, brush)?;
        if !s.own {
            return Err("этот экран сделан не в редакторе: его размер меняют, как у блока".into());
        }
        let old = ed.doc.solid(brush).ok_or("нет такого блока")?;
        let p = crate::mirror::read_face(s.panel.ent, brush, old, Some(FRONT)).ok_or("экран не читается")?;
        let n = level(p.n).ok_or("экран не читается")?;
        let mut keep = crate::doc::text_ids(old).into_iter();
        let mut bad = false;
        let w = w.clamp(MIN, MAX).round();
        let text = crate::mirror::panel_text(p.at(), n, w, height_of(w), &s.material, Some(PICTURE), || {
            keep.next().unwrap_or_else(|| {
                bad = true;
                0
            })
        });
        if bad {
            return Err("экран не читается".into());
        }
        (text, owner)
    };
    editor::apply_mixed(world, "Размер экрана", vec![], vec![(brush, Some(text), owner)])?;
    Ok(json!({"brush": brush}))
}

/// The picture of `brush`'s screen in another look.
pub fn set_look(world: &mut World, brush: u64, material: &str) -> ActionResult {
    if !LOOKS.iter().any(|(_, m)| m.eq_ignore_ascii_case(material)) {
        return Err(format!("нет такого вида: {material}"));
    }
    if !crate::brushes::ensure_material(world, material) {
        return Err(format!("нет материала {material}"));
    }
    let (text, owner) = {
        let ed = world.resource::<Editor>();
        let (s, owner) = screen_of(&ed.doc, brush)?;
        // a monitor made elsewhere may wear its picture's material on its case too
        if !s.own {
            return Err("этот экран сделан не в редакторе: его картинку меняют, как материал стороны".into());
        }
        let old = ed.doc.solid(brush).ok_or("нет такого блока")?;
        (crate::brushedit::set_side(old, FRONT, &[("material", material.to_string())]), owner)
    };
    editor::apply_mixed(world, "Вид экрана", vec![], vec![(brush, Some(text), owner)])?;
    Ok(json!({"brush": brush}))
}

/// Every screen with what its card would say, and every camera, for the checks.
pub fn info(world: &World) -> Value {
    let ed = world.resource::<Editor>();
    let b = world.get_resource::<Brushes>();
    let all = screens(&ed.doc);
    let cams = cameras(&ed.doc);
    let list: Vec<Value> = all
        .iter()
        .map(|s| {
            let v = view_of(b, s.clone(), &all, &cams);
            json!({
                "ent": s.panel.ent, "brush": s.panel.solid, "own": s.own, "centre": s.panel.centre, "normal": s.panel.n,
                "w": s.panel.w, "h": s.panel.h, "material": s.material, "target": s.target,
                "camera": v.camera.as_ref().map(|c| json!({"id": c.id, "name": c.name, "origin": c.origin, "angles": c.angles, "fov": c.fov})),
                "warnings": v.warnings, "split": v.split, "shared": v.shared,
            })
        })
        .collect();
    json!({"screens": list, "cameras": cams.iter().map(|c| json!({"id": c.id, "name": c.name, "origin": c.origin, "angles": c.angles, "fov": c.fov})).collect::<Vec<_>>()})
}

// ------------------------------------------------------------------------------------------ cards

fn head(ui: &mut egui::Ui, set: &IconSet, icon: Icon, title: &str, mark: &str, sub: String) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, icon, theme::ACCENT, set);
        ui.vertical(|ui| {
            let t = ui.label(egui::RichText::new(title).size(17.0).strong());
            theme::mark(ui.ctx(), format!("{mark}:title"), t.rect);
            let s = ui.label(theme::dim(sub));
            theme::mark(ui.ctx(), format!("{mark}:size"), s.rect);
        });
    });
    ui.add_space(4.0);
}

fn button(ui: &mut egui::Ui, text: &str, mark: String, tip: &str, on: bool) -> bool {
    let b = ui.add_enabled(on, egui::Button::new(text)).on_hover_text(tip);
    theme::mark(ui.ctx(), mark, b.rect);
    b.clicked()
}

/// The camera part of both cards: look through it, set it from the view, its field of view. `shared`: other
/// screens show it too.
fn camera_rows(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, c: &Camera, shared: usize) {
    let camera = c.id;
    if shared > 0 {
        let r = ui.add(egui::Label::new(theme::faint(format!("Эту камеру показывают и другие экраны ({shared}): её правка меняет картинку и на них."))).wrap());
        theme::mark(ui.ctx(), "screen:shared", r.rect);
    }
    ui.horizontal_wrapped(|ui| {
        if button(ui, "Посмотреть глазами камеры", "screen:look".into(), "Вид встанет туда, где камера, и посмотрит туда же. Обзор в игре — как ниже", true) {
            actions.push(Action::Game(GameReq::CameraLook { camera }));
        }
        if button(ui, "Камера — отсюда", "screen:here".into(), "Камера встанет туда, откуда вы смотрите сейчас, и будет смотреть так же", true) {
            actions.push(Action::Game(GameReq::CameraHere { camera }));
        }
    });
    ui.horizontal(|ui| {
        ui.label(theme::dim("Обзор"));
        ui.label(format!("{}°", c.fov.round()));
        for (txt, d, key) in [("уже", -FOV_STEP, "less"), ("шире", FOV_STEP, "more")] {
            let next = c.fov + d;
            if button(ui, txt, format!("screen:fov:{key}"), "Шире — камера видит больше, но всё мельче", (FOV_MIN..=FOV_MAX).contains(&next)) {
                actions.push(Action::Game(GameReq::CameraFov { camera, fov: next }));
            }
        }
    });
}

pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: Option<&ScreenView>) -> bool {
    let Some(v) = v else { return false };
    let s = &v.screen;
    let brush = s.panel.solid;
    head(ui, set, Icon::EntCameraScreen, "Экран с камеры", "screen", format!("{} × {} · на стене", metres(s.panel.w), metres(s.panel.h)));
    let n = ui.add(egui::Label::new(theme::faint("Показывает, что видит его камера, — в игре, после сборки. В окне редактора на экране заставка.")).wrap());
    theme::mark(ui.ctx(), "screen:about", n.rect);
    for (k, w) in v.warnings.iter().enumerate() {
        let r = ui.add(egui::Label::new(egui::RichText::new(format!("⚠ {w}")).color(theme::WARN)).wrap());
        theme::mark(ui.ctx(), format!("screen:warn:{k}"), r.rect);
    }
    if v.split > 0
        && button(ui, "Все экраны — с этой камеры", "screen:one".into(), &format!("Экраны, повешенные в редакторе ({}), будут показывать эту камеру. Одна отмена", v.split), true)
    {
        actions.push(Action::Game(GameReq::ScreenOneCamera { brush }));
    }
    theme::section(ui, "Камера");
    if let Some(c) = &v.camera {
        camera_rows(ui, actions, c, v.shared);
    }
    let tip = crate::cmds::fill("Затем {mouse:left} по стене, полу или потолку — там встанет камера. Esc — хватит");
    if button(ui, if v.camera.is_some() { "Поставить камеру заново" } else { "Поставить камеру" }, "screen:ask".into(), &tip, true) {
        actions.push(Action::Game(GameReq::ScreenAskCamera { brush }));
    }
    if s.own {
        theme::section(ui, "Картинка");
        ui.horizontal_wrapped(|ui| {
            for (k, (label, m)) in LOOKS.iter().enumerate() {
                let on = s.material.eq_ignore_ascii_case(m);
                let b = ui.add(egui::Button::new(*label).selected(on));
                theme::mark(ui.ctx(), format!("screen:look:{k}"), b.rect);
                if b.clicked() && !on {
                    actions.push(Action::Game(GameReq::ScreenMaterial { brush, material: m.to_string() }));
                }
            }
        });
    }
    theme::section(ui, "Размер");
    if s.own {
        ui.horizontal(|ui| {
            ui.label(format!("{} × {}", metres(s.panel.w), metres(s.panel.h)));
            for (txt, d, key) in [("меньше", -STEP, "less"), ("больше", STEP, "more")] {
                let next = s.panel.w + d;
                if button(ui, txt, format!("screen:size:{key}"), "Ширина и высота вместе, 16 : 9; середина остаётся на месте", (MIN..=MAX).contains(&next)) {
                    actions.push(Action::Game(GameReq::ScreenSize { brush, w: next }));
                }
            }
        });
    } else {
        let r = ui.add(egui::Label::new(theme::faint("Этот экран сделан не в редакторе: его размер и картинку меняют, как у блока.")).wrap());
        theme::mark(ui.ctx(), "screen:foreign", r.rect);
    }
    true
}

/// The card of a camera that a screen shows.
pub fn camera_card(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: &CameraView) {
    let p = v.camera.angles[0].round();
    let tilt = if p > 0.0 { format!("смотрит вниз на {p}°") } else if p < 0.0 { format!("смотрит вверх на {}°", -p) } else { "смотрит прямо".to_string() };
    head(ui, set, Icon::EntCameraScreen, "Камера экрана", "camera", format!("{tilt} · обзор {}°", v.camera.fov.round()));
    let n = ui.add(egui::Label::new(theme::faint("Что она видит, показывает экран — в игре. Двигают её, как любую вещь.")).wrap());
    theme::mark(ui.ctx(), "camera:about", n.rect);
    let Some(&brush) = v.screens.first() else {
        let r = ui.add(egui::Label::new(theme::faint("Ни один экран её не показывает.")).wrap());
        theme::mark(ui.ctx(), "camera:alone", r.rect);
        return;
    };
    camera_rows(ui, actions, &v.camera, v.screens.len() - 1);
    if button(ui, "Выбрать её экран", "camera:screen".into(), "Перейти к экрану, который её показывает", true) {
        actions.push(Action::Game(GameReq::ScreenSelect { brush }));
    }
}

pub fn select_screen(world: &mut World, brush: u64) -> ActionResult {
    screen_of(&world.resource::<Editor>().doc, brush)?;
    crate::brushes::select(world, vec![brush], false, Some(brush), None);
    crate::ui::open_card(world);
    Ok(json!({"brush": brush}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> impl FnMut() -> u64 {
        let mut n = 100;
        move || {
            n += 1;
            n
        }
    }

    /// Texture coordinates of a point on a side, in texels: p·axis / scale + shift.
    fn texel(axis: &str, p: V3) -> f64 {
        let v: Vec<f64> = axis.replace(['[', ']'], " ").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (p[0] * v[0] + p[1] * v[1] + p[2] * v[2]) / v[4] + v[3]
    }

    #[test]
    fn a_screen_painted_all_over_is_still_read_by_its_front() {
        let (at, n) = ([0.0, 64.0, 70.0], [1.0, 0.0, 0.0]);
        let mut t = crate::mirror::panel_text(at, n, 64.0, 36.0, LOOKS[0].1, Some(PICTURE), ids());
        for k in 0..crate::brushedit::side_kvs(&t).len() {
            t = crate::brushedit::set_side(&t, k, &[("material", LOOKS[1].1.to_string())]);
        }
        let p = crate::mirror::read_face(1, 2, &t, Some(FRONT)).unwrap();
        assert!((p.n[0] - 1.0).abs() < 1e-9 && (p.centre[0] - 2.0).abs() < 1e-9 && (p.w, p.h) == (64.0, 36.0), "{:?} {:?}", p.n, p.centre);
    }

    #[test]
    fn the_picture_fills_the_screen_once_upright_and_not_mirrored() {
        // a slanted wall far from the map's middle, its direction not a short decimal
        let far = [(1.0f64 / 3.0).sqrt(), -(2.0f64 / 3.0).sqrt(), 0.0];
        for (at, n) in [([0.0, 64.0, 70.0], [1.0, 0.0, 0.0]), ([512.0, 100.0, 50.0], [-1.0, 0.0, 0.0]), ([100.0, 0.0, 64.0], [0.0, 1.0, 0.0]), ([300.0, 300.0, 64.0], [0.6, -0.8, 0.0]), ([10000.0, -7000.0, 64.0], far)] {
            let (w, h) = (64.0, 36.0);
            let t = crate::mirror::panel_text(at, n, w, h, LOOKS[0].1, Some(PICTURE), ids());
            let s = crate::brushedit::parse(&t).unwrap();
            let (faces, _) = crate::brush::solid_faces(&s);
            let front = faces.iter().find(|f| s.sides[f.side_index].material == LOOKS[0].1).unwrap();
            assert!((front.normal[0] - n[0]).abs() < 1e-3 && (front.normal[1] - n[1]).abs() < 1e-3, "{:?}", front.normal);
            let kv = &crate::brushedit::side_kvs(&t)[front.side_index];
            let (ua, va) = (key_of(kv, "uaxis").unwrap(), key_of(kv, "vaxis").unwrap());
            let us: Vec<f64> = front.verts.iter().map(|p| texel(&ua, *p)).collect();
            let vs: Vec<f64> = front.verts.iter().map(|p| texel(&va, *p)).collect();
            let span = |x: &[f64]| (x.iter().cloned().fold(f64::MAX, f64::min), x.iter().cloned().fold(f64::MIN, f64::max));
            let (u0, u1) = span(&us);
            let (v0, v1) = span(&vs);
            // the whole width, the middle band of the height, texels square: the picture is not stretched
            let band = PICTURE * h / w;
            assert!(u0.abs() < 0.01 && (u1 - PICTURE).abs() < 0.01, "{at:?} {n:?}: u {u0}..{u1}");
            assert!((v0 - (PICTURE - band) / 2.0).abs() < 0.01 && (v1 - (PICTURE + band) / 2.0).abs() < 0.01, "{at:?} {n:?}: v {v0}..{v1}");
            // the top of the face at the band's top; u grows to the right of one standing in front, looking at it
            let top = front.verts.iter().cloned().fold(f64::MIN, |m, p| m.max(p[2]));
            for (p, v) in front.verts.iter().zip(&vs) {
                assert_eq!(p[2] == top, (v - v0).abs() < 0.01, "{p:?} {v}");
            }
            let look = [-n[0], -n[1], 0.0];
            let right = [look[1], -look[0], 0.0];
            let a = front.verts.iter().zip(&us).max_by(|x, y| (x.0[0] * right[0] + x.0[1] * right[1]).total_cmp(&(y.0[0] * right[0] + y.0[1] * right[1]))).unwrap();
            assert!((a.1 - PICTURE).abs() < 0.01, "the right edge seen from the room is the picture's right: {at:?} {n:?}");
        }
    }

    #[test]
    fn a_camera_looks_out_of_its_wall_or_the_way_the_view_looks() {
        let (p, a) = camera_spot([0.0, 64.0, 80.0], [1.0, 0.0, 0.0], 45.0);
        assert_eq!((p, a), ([OUT, 64.0, 80.0], [10.0, 0.0, 0.0]));
        let (_, a) = camera_spot([0.0, 0.0, 80.0], [0.0, -1.0, 0.0], 45.0);
        assert_eq!(a[1], -90.0);
        // the east wall faces −x: 180, not −180, whatever the sign of its zero
        let (p, a) = camera_spot([512.0, 119.6, 80.0], [-1.0, -0.0, 0.0], 0.0);
        assert_eq!((p, a), ([500.0, 120.0, 80.0], [10.0, 180.0, 0.0]));
        let (p, a) = camera_spot([10.0, 20.0, 0.0], [0.0, 0.0, 1.0], 45.0);
        assert_eq!((p, a), ([10.0, 20.0, STAND], [0.0, 45.0, 0.0]));
        let (p, a) = camera_spot([10.0, 20.0, 128.0], [0.0, 0.0, -1.0], -30.0);
        assert_eq!((p, a), ([10.0, 20.0, 128.0 - OUT], [30.0, -30.0, 0.0]));
    }

    #[test]
    fn a_screen_without_its_camera_or_among_other_cameras_is_told() {
        let cam = Camera { id: 5, name: "cam_a".into(), origin: [0.0; 3], angles: [0.0; 3], fov: FOV };
        let none = BTreeSet::new();
        let w = warnings(None, &none, false);
        assert!(w.len() == 1 && w[0].contains("не подключена камера"), "{w:?}");
        assert!(warnings(Some(&cam), &none, false).is_empty());
        // another screen with the same camera is no trouble
        let same: BTreeSet<String> = ["cam_a".to_string()].into();
        assert!(warnings(Some(&cam), &same, false).is_empty());
        let other: BTreeSet<String> = ["cam_b".to_string(), "cam_a".to_string()].into();
        let w = warnings(Some(&cam), &other, false);
        assert!(w.len() == 1 && w[0].contains("другие камеры") && w[0].contains("одна общая картинка"), "{w:?}");
        let w = warnings(Some(&cam), &none, true);
        assert!(w.len() == 1 && w[0].contains("внутри блока"), "{w:?}");
    }
}
