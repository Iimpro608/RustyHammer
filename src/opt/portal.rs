//! «Порталы в дверях»: a func_areaportal in the opening of each door. While the door is shut the engine draws
//! nothing of what lies behind it; the door opens and closes the portal by its name (`target`).
//!
//! The opening is found from the door's middle: the nearest walls of the map left and right, the floor and the
//! lintel. A portal only works when the map's walls close it on all four edges, so each one is checked against
//! the walls before it is offered, and existing ones are checked in «Проблемы».

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::brush::V3;
use crate::doc::{Head, SolidOwner};
use crate::editor::{self, Editor};
use crate::mech::{self, Kind};
use crate::ui::theme;

use super::hidden::{self, Look};

pub const LABEL: &str = "Порталы в дверях";
pub const MATERIAL: &str = "TOOLS/TOOLSAREAPORTAL";
/// How far from the door the walls of its opening are looked for, units.
const REACH: f64 = 512.0;
/// A portal is this thick, or the wall's thickness when the wall is thinner, units.
const THICK: f64 = 8.0;
/// How much wider or taller than its door a doorway may be, units: through a larger gap the player sees past a shut door.
const SPARE_W: f64 = 16.0;
const SPARE_H: f64 = 16.0;
/// Spacing of the points checked along a portal's edge, units.
const STEP: f64 = 1.0;

/// A block of the map's walls: outward planes and its box.
#[derive(Clone)]
pub struct Wall {
    pub planes: Vec<(V3, f64)>,
    pub lo: V3,
    pub hi: V3,
}

impl Wall {
    fn holds(&self, p: V3) -> bool {
        (0..3).all(|k| p[k] >= self.lo[k] - 0.01 && p[k] <= self.hi[k] + 0.01) && self.planes.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d <= 0.01)
    }

    /// Distance along `dir` (a unit vector) at which a ray from `p` enters the block; 0 when it starts inside.
    fn ray(&self, p: V3, dir: V3) -> Option<f64> {
        let (mut t0, mut t1) = (f64::MIN, f64::MAX);
        for (n, d) in &self.planes {
            let dn = n[0] * dir[0] + n[1] * dir[1] + n[2] * dir[2];
            let dist = n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d;
            if dn.abs() < 1e-9 {
                if dist > 0.01 {
                    return None;
                }
                continue;
            }
            let t = -dist / dn;
            if dn < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
        (t0 <= t1 + 1e-6 && t1 > 1e-6).then_some(t0.max(0.0))
    }
}

fn inside(walls: &[Wall], p: V3) -> bool {
    walls.iter().any(|w| w.holds(p))
}

fn hit(walls: &[Wall], p: V3, dir: V3) -> Option<(f64, usize)> {
    walls.iter().enumerate().filter_map(|(i, w)| w.ray(p, dir).map(|t| (t, i))).filter(|(t, _)| *t <= REACH).min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Tool blocks that are solid to the map's seal: nodraw and sky. Clip, trigger, hint and the like are not.
fn seals(mat: &str) -> bool {
    let m = mat.to_ascii_lowercase();
    !m.starts_with("tools/") || ["tools/toolsnodraw", "tools/toolsskybox", "tools/toolsskybox2d", "tools/toolsblack"].contains(&m.as_str())
}

/// The world's own blocks (not func_detail, not water) whose box reaches into one of `near`.
pub fn walls(world: &World, near: &[(V3, V3)]) -> Vec<Wall> {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return Vec::new() };
    let ed = world.resource::<Editor>();
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| &l.vfs);
    let mut looks: HashMap<String, Look> = HashMap::new();
    let mut out = Vec::new();
    for (id, i) in &b.info {
        if !matches!(i.owner, SolidOwner::World) || i.geo.disp || i.geo.water || i.geo.trigger || i.geo.planes.is_empty() {
            continue;
        }
        if !near.iter().any(|(lo, hi)| (0..3).all(|k| i.geo.lo[k] <= hi[k] && lo[k] <= i.geo.hi[k])) {
            continue;
        }
        let mats = ed.doc.solid(*id).map(crate::brushedit::side_kvs).unwrap_or_default();
        let mats: Vec<String> = mats.iter().filter_map(|kv| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, m)| m.to_ascii_lowercase())).collect();
        if i.geo.tools {
            if !mats.iter().all(|m| seals(m)) {
                continue;
            }
        } else if let Some(vfs) = vfs {
            // glass and see-through walls do not close a doorway
            let mut see = |m: &String| *looks.entry(m.clone()).or_insert_with(|| hidden::look_of(vfs, m)) == Look::Other && !m.starts_with("tools/");
            if mats.iter().any(|m| see(m)) {
                continue;
            }
        }
        out.push(Wall { planes: i.geo.planes.clone(), lo: i.geo.lo, hi: i.geo.hi });
    }
    out
}

fn walls_ready(world: &World) -> bool {
    world.get_resource::<crate::brushes::Brushes>().is_some_and(|b| !b.info.is_empty())
}

/// Whether the walls close a portal box on its four edges (checked half way through its thickness).
pub fn sealed(walls: &[Wall], lo: V3, hi: V3) -> bool {
    let e = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let kn = (0..3).min_by(|a, b| e[*a].total_cmp(&e[*b])).unwrap();
    let [a, b] = match kn {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    };
    let mid = (lo[kn] + hi[kn]) / 2.0;
    let along = |lo: f64, hi: f64| -> Vec<f64> {
        let n = ((hi - lo) / STEP).ceil().max(1.0) as usize;
        (0..=n).map(|i| lo + 0.5 + (hi - lo - 1.0) * i as f64 / n as f64).collect()
    };
    for (edge, other, at) in [(a, b, lo[a] - 0.5), (a, b, hi[a] + 0.5), (b, a, lo[b] - 0.5), (b, a, hi[b] + 0.5)] {
        for v in along(lo[other], hi[other]) {
            let mut p = [0.0; 3];
            p[kn] = mid;
            p[edge] = at;
            p[other] = v;
            if !inside(walls, p) {
                return false;
            }
        }
    }
    true
}

fn snap(v: f64) -> f64 {
    let s = (v * 8.0).round() / 8.0;
    if (s - v).abs() < 0.01 { s } else { v }
}

/// The portal box for a door standing in a box `lo`..`hi`, or why there is none.
pub fn opening(walls: &[Wall], lo: V3, hi: V3) -> Result<(V3, V3), String> {
    let e = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let (kn, ku) = if e[0] <= e[1] { (0, 1) } else { (1, 0) };
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    if inside(walls, c) {
        return Err("дверь стоит внутри стены".into());
    }
    let dir = |k: usize, s: f64| {
        let mut d = [0.0; 3];
        d[k] = s;
        hit(walls, c, d)
    };
    let (Some(down), Some(up), Some(left), Some(right)) = (dir(2, -1.0), dir(2, 1.0), dir(ku, -1.0), dir(ku, 1.0)) else {
        return Err("вокруг двери нет стен с четырёх сторон — она стоит не в проёме".into());
    };
    let mut plo = c;
    let mut phi = c;
    plo[2] = snap(c[2] - down.0);
    phi[2] = snap(c[2] + up.0);
    plo[ku] = snap(c[ku] - left.0);
    phi[ku] = snap(c[ku] + right.0);
    if phi[ku] - plo[ku] > e[ku] + SPARE_W || phi[2] - plo[2] > e[2] + SPARE_H {
        // a gap the player sees through would show nothing behind it while the door is shut
        return Err("между дверью и проёмом большая щель — портал спрятал бы то, что видно сквозь неё".into());
    }
    // the portal lies where all four walls around the opening overlap in depth
    let (mut a, mut b) = (f64::MIN, f64::MAX);
    for (_, i) in [down, up, left, right] {
        a = a.max(walls[i].lo[kn]);
        b = b.min(walls[i].hi[kn]);
    }
    if b - a < 1.0 {
        return Err("стены вокруг проёма не стоят друг против друга — поставьте портал вручную".into());
    }
    let th = THICK.min(b - a);
    let mid = c[kn].clamp(a + th / 2.0, b - th / 2.0);
    plo[kn] = snap(mid - th / 2.0);
    phi[kn] = snap(mid + th / 2.0);
    if !sealed(walls, plo, phi) {
        return Err("проём не прямоугольный — портал не закроет его целиком".into());
    }
    Ok((plo, phi))
}

// ------------------------------------------------------------------------------------------ doors

#[derive(Clone, Debug)]
pub struct Found {
    pub door: u64,
    pub label: String,
    pub name: Option<String>,
    pub open: bool,
    pub lo: V3,
    pub hi: V3,
    pub portal: Result<(V3, V3), String>,
    pub on: bool,
}

fn source_box(a: Vec3, b: Vec3) -> (V3, V3) {
    let (p, q) = (crate::scene::to_source(a), crate::scene::to_source(b));
    let lo = [0, 1, 2].map(|k| p[k].min(q[k]) as f64);
    let hi = [0, 1, 2].map(|k| p[k].max(q[k]) as f64);
    (lo, hi)
}

fn starts_open(h: &Head) -> bool {
    if h.class().eq_ignore_ascii_case("prop_door_rotating") {
        mech::num(h, "spawnpos", 0.0) != 0.0
    } else {
        mech::num(h, "spawnpos", 0.0) != 0.0 || mech::flags(h) & 1 != 0
    }
}

/// The box of a brush entity's blocks, read from the map text: tool-only blocks have no drawn geometry to ask.
fn box_of(doc: &crate::doc::Doc, id: u64) -> Option<(V3, V3)> {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for (s, o) in doc.solids() {
        if o.entity() != Some(id) {
            continue;
        }
        let Some(solid) = doc.solid(s).and_then(crate::brushedit::parse) else { continue };
        for p in crate::brush::solid_faces(&solid).0.iter().flat_map(|f| f.verts.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// Every func_areaportal: id, keys and box.
fn portals(world: &World) -> Vec<(u64, Head, (V3, V3))> {
    let doc = &world.resource::<Editor>().doc;
    doc.heads().into_iter().filter(|(_, h)| h.class().eq_ignore_ascii_case("func_areaportal")).filter_map(|(id, h)| box_of(doc, id).map(|b| (id, h, b))).collect()
}

pub fn find(world: &World) -> (Vec<Found>, usize) {
    let heads = world.resource::<Editor>().doc.heads();
    let ents = world.get_resource::<crate::editor::Ents>();
    let have = portals(world);
    let mut out = Vec::new();
    let mut covered = 0;
    for (id, h) in &heads {
        if mech::kind_of(h.class()) != Kind::Door {
            continue;
        }
        let bx = if h.class().eq_ignore_ascii_case("prop_door_rotating") {
            ents.and_then(|e| e.pick.get(id)).map(|p| source_box(p.lo, p.hi))
        } else {
            mech::brushes_of(world, *id).1
        };
        let label = {
            let n = mech::shown_name(h);
            if n.is_empty() { format!("Дверь №{id}") } else { n }
        };
        let name = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_string);
        let Some((lo, hi)) = bx else {
            out.push(Found { door: *id, label, name, open: starts_open(h), lo: [0.0; 3], hi: [0.0; 3], portal: Err("модель двери ещё не загружена".into()), on: false });
            continue;
        };
        let near = |b: &(V3, V3)| (0..3).all(|k| b.0[k] <= hi[k] + 16.0 && lo[k] - 16.0 <= b.1[k]);
        if have.iter().any(|(_, ph, b)| near(b) || name.as_deref().is_some_and(|n| ph.get("target").is_some_and(|t| t.eq_ignore_ascii_case(n)))) {
            covered += 1;
            continue;
        }
        // the opening is found below, against walls collected once for all the doors
        let portal = if see_through(world, *id) { Err("дверь прозрачная: портал спрятал бы то, что за ней видно".into()) } else { Ok((lo, hi)) };
        out.push(Found { door: *id, label, name, open: starts_open(h), lo, hi, portal, on: false });
    }
    let reach = |f: &Found| ([f.lo[0] - REACH, f.lo[1] - REACH, f.lo[2] - REACH], [f.hi[0] + REACH, f.hi[1] + REACH, f.hi[2] + REACH]);
    let all = walls(world, &out.iter().filter(|f| f.portal.is_ok()).map(reach).collect::<Vec<_>>());
    for f in out.iter_mut().filter(|f| f.portal.is_ok()) {
        let (a, b) = reach(f);
        let w: Vec<Wall> = all.iter().filter(|w| (0..3).all(|k| w.lo[k] <= b[k] && a[k] <= w.hi[k])).cloned().collect();
        f.portal = opening(&w, f.lo, f.hi);
        f.on = f.portal.is_ok();
    }
    // two leaves in one doorway: a portal aimed at one stays shut while only the other opens
    let boxes: Vec<Option<(V3, V3)>> = out.iter().map(|f| f.portal.as_ref().ok().copied()).collect();
    for (i, f) in out.iter_mut().enumerate() {
        let Some((a, b)) = boxes[i] else { continue };
        let twin = boxes.iter().enumerate().any(|(j, o)| j != i && o.is_some_and(|(c, d)| (0..3).all(|k| a[k] < d[k] && c[k] < b[k])));
        if twin {
            f.portal = Err("двойная дверь: портал для двух створок пока ставится вручную".into());
            f.on = false;
        }
    }
    (out, covered)
}

/// A brush door with any see-through side: glass, bars, cut-out.
fn see_through(world: &World, id: u64) -> bool {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return false };
    let vfs = &lib.vfs;
    let ed = world.resource::<Editor>();
    if let Some(e) = ed.doc.get(id).filter(|e| e.class().eq_ignore_ascii_case("prop_door_rotating")) {
        // a model door: any blended or cut-out material of its skin (glass panes, bars) shows what is behind
        let Some(m) = e.get("model").map(crate::vfs::normalize).and_then(|m| lib.models.get(&m)) else { return false };
        let Some(mats) = world.get_resource::<Assets<crate::render::WfMaterial>>() else { return false };
        let skin = e.get("skin").and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
        return m.parts.iter().filter_map(|(_, _, by_skin)| by_skin.get(skin).or_else(|| by_skin.first())).any(|h| mats.get(h).is_some_and(|w| !matches!(w.mode, AlphaMode::Opaque)));
    }
    mech::brushes_of(world, id).0.iter().filter_map(|s| ed.doc.solid(*s)).flat_map(crate::brushedit::side_kvs).any(|kv| {
        kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).is_some_and(|(_, m)| {
            let m = m.to_ascii_lowercase();
            !m.starts_with("tools/") && hidden::look_of(vfs, &m) == Look::Other
        })
    })
}

/// Existing portals that do not work: id and the reason in plain words.
pub fn troubles(world: &World) -> Vec<(u64, String)> {
    let have = portals(world);
    // until the map's blocks are built there are no walls to hold a portal against
    if have.is_empty() || !walls_ready(world) {
        return Vec::new();
    }
    let names: HashSet<String> = world.resource::<Editor>().doc.heads().iter().filter_map(|(_, h)| h.get("targetname").map(|n| n.to_ascii_lowercase())).collect();
    let grown = |(lo, hi): &(V3, V3)| ([lo[0] - 2.0, lo[1] - 2.0, lo[2] - 2.0], [hi[0] + 2.0, hi[1] + 2.0, hi[2] + 2.0]);
    let w = walls(world, &have.iter().map(|(_, _, b)| grown(b)).collect::<Vec<_>>());
    let mut out = Vec::new();
    for (id, h, (lo, hi)) in have {
        if !sealed(&w, lo, hi) {
            out.push((id, "не прилегает к стенам проёма со всех сторон".to_string()));
        }
        if let Some(t) = h.get("target").filter(|t| !t.is_empty()) {
            let t2 = t.to_ascii_lowercase();
            let found = match t2.strip_suffix('*') {
                Some(pre) => names.iter().any(|n| n.starts_with(pre)),
                None => names.contains(&t2),
            };
            if !found {
                out.push((id, format!("ждёт дверь «{t}», а её на карте нет")));
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ state

#[derive(Default)]
pub struct Portals {
    pub rev: (u64, u64),
    pub found: Vec<Found>,
    pub covered: usize,
    pub scanned: bool,
    pub cur: usize,
    pub note: Option<String>,
}

fn cell() -> &'static Mutex<Portals> {
    static C: OnceLock<Mutex<Portals>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Portals::default()))
}

pub fn with<R>(f: impl FnOnce(&mut Portals) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

fn scan(world: &mut World) -> Result<(), String> {
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = (ed.doc.epoch, ed.revision);
    let (found, covered) = find(world);
    with(|p| {
        *p = Portals { rev, found, covered, scanned: true, cur: 0, note: None };
    });
    Ok(())
}

fn apply(world: &mut World) -> Result<usize, String> {
    let rev = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)).ok_or("карта ещё не открыта")?;
    let (list, srev) = with(|p| (p.found.iter().filter(|f| f.on && f.portal.is_ok()).cloned().collect::<Vec<_>>(), p.rev));
    if srev != rev {
        return Err("карта изменилась после поиска — найдите заново".into());
    }
    if list.is_empty() {
        return Err("ни одна дверь не отмечена".into());
    }
    if !crate::brushes::ensure_material(world, MATERIAL) {
        return Err(format!("нет материала {MATERIAL}"));
    }
    let mut heads = Vec::new();
    let mut solids = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        let mut names = mech::Names::of(&ed.doc);
        for f in &list {
            let target = match &f.name {
                Some(n) => n.clone(),
                None => {
                    let mut h = ed.doc.head(f.door).ok_or_else(|| format!("двери №{} уже нет", f.door))?;
                    let (plain, t) = names.fresh(Kind::Door.word());
                    if h.get(mech::NAME_KEY).is_none_or(|s| s.is_empty()) {
                        h.set(mech::NAME_KEY, plain);
                    }
                    h.set("targetname", t.clone());
                    heads.push((f.door, h));
                    t
                }
            };
            let (lo, hi) = f.portal.clone()?;
            let eid = ed.doc.alloc_id();
            let mut sid = None;
            let text = crate::brushedit::box_solid(lo, hi, MATERIAL, || {
                let i = ed.doc.alloc_id();
                sid.get_or_insert(i);
                i
            });
            let kv = vec![
                ("classname".to_string(), "func_areaportal".to_string()),
                ("target".to_string(), target),
                ("StartOpen".to_string(), if f.open { "1" } else { "0" }.to_string()),
                ("PortalVersion".to_string(), "1".to_string()),
            ];
            solids.push((sid.ok_or("нет номера блока")?, Some(text), SolidOwner::New { id: eid, kv, conn: String::new() }));
        }
    }
    let n = solids.len();
    if heads.is_empty() {
        editor::apply_mixed(world, LABEL, Vec::new(), solids)?;
    } else {
        // the names and the portals are one undo step: the second call joins the first by its stroke
        let stroke = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1) | 1;
        let before: Vec<(u64, Head)> = {
            let ed = world.resource::<Editor>();
            heads.iter().filter_map(|(id, _)| ed.doc.head(*id).map(|h| (*id, h))).collect()
        };
        let mark = {
            let h = world.resource::<editor::History>();
            (h.undo.len(), h.redo.clone(), h.branch, world.resource::<Editor>().revision)
        };
        crate::outputs::apply_heads(world, LABEL, heads, Some(stroke))?;
        if let Err(e) = editor::apply_mixed_stroke(world, LABEL, Vec::new(), solids, Some(stroke)) {
            // the names go back and the history is as it was: no empty step to undo, what could be redone still can
            let _ = crate::outputs::apply_heads(world, LABEL, before, Some(stroke));
            let (len, redo, branch, revision) = mark;
            let mut h = world.resource_mut::<editor::History>();
            h.undo.truncate(len);
            h.redo = redo;
            h.branch = branch;
            world.resource_mut::<Editor>().revision = revision;
            return Err(e);
        }
    }
    with(|p| {
        p.found.clear();
        p.scanned = false;
        p.note = Some(format!("Поставлено порталов: {n}. Они открываются и закрываются вместе со своими дверями. Отменить — {}.", crate::cmds::kt(crate::cmds::Cmd::Undo)));
    });
    Ok(n)
}

fn show(world: &mut World, i: usize) -> Result<Value, String> {
    let f = with(|p| {
        p.cur = i.min(p.found.len().saturating_sub(1));
        p.found.get(p.cur).cloned()
    })
    .ok_or("ничего не найдено")?;
    let (lo, hi) = f.portal.clone().unwrap_or((f.lo, f.hi));
    super::focus_box(world, lo, hi)
}

pub fn json_of(p: &Portals) -> Value {
    json!({
        "scanned": p.scanned, "rev": p.rev.1, "cur": p.cur, "count": p.found.len(), "covered": p.covered, "note": p.note,
        "ready": p.found.iter().filter(|f| f.on && f.portal.is_ok()).count(),
        "found": p.found.iter().map(|f| json!({
            "door": f.door, "box": [f.lo, f.hi], "label": f.label, "name": f.name, "open": f.open, "on": f.on,
            "portal": f.portal.as_ref().ok().map(|(lo, hi)| json!({"lo": lo, "hi": hi})),
            "why": f.portal.as_ref().err(),
        })).collect::<Vec<_>>(),
    })
}

pub fn op(world: &mut World, op: &str, index: Option<usize>, on: Option<bool>) -> Result<Value, String> {
    match op {
        "portal" => {}
        "portal_scan" => scan(world)?,
        "portal_apply" => {
            let n = apply(world)?;
            return Ok(json!({"applied": n}));
        }
        "portal_show" => return show(world, index.unwrap_or_else(|| with(|p| p.cur))),
        "portal_toggle" => with(|p| {
            let i = index.unwrap_or(p.cur);
            if let Some(f) = p.found.get_mut(i) {
                f.on = f.portal.is_ok() && on.unwrap_or(!f.on);
            }
        }),
        "portal_problems" => return Ok(json!({"portals": portals(world).len(), "ready": walls_ready(world), "bad": troubles(world).into_iter().map(|(id, why)| json!({"id": id, "why": why})).collect::<Vec<_>>()})),
        o => return Err(format!("unknown portal op {o}")),
    }
    Ok(with(|p| json_of(p)))
}

// ------------------------------------------------------------------------------------------ view

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct PortalLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(PortalLines, GizmoConfig { depth_bias: -0.02, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.add_systems(Update, draw);
}

pub fn forget() {
    with(|p| *p = Portals::default());
}

fn cube(g: &mut Gizmos<PortalLines>, lo: V3, hi: V3, col: Color) {
    let a = Vec3::from_array(crate::scene::to_bevy(lo));
    let b = Vec3::from_array(crate::scene::to_bevy(hi));
    let (l, h) = (a.min(b), a.max(b));
    g.cube(Transform::from_translation((l + h) * 0.5).with_scale((h - l) + Vec3::splat(1.0)), col);
}

fn draw(mut g: Gizmos<PortalLines>, view: Option<Res<crate::editor::ViewState>>, ed: Option<Res<Editor>>) {
    if view.is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let now = ed.map(|e| (e.doc.epoch, e.revision));
    let p = cell().lock().unwrap();
    if now != Some(p.rev) {
        return;
    }
    for (i, f) in p.found.iter().enumerate() {
        match &f.portal {
            Ok((lo, hi)) => {
                let col = if i == p.cur {
                    Color::srgb(0.2, 0.95, 1.0)
                } else if f.on {
                    Color::srgb(1.0, 0.85, 0.2)
                } else {
                    Color::srgb(0.55, 0.55, 0.55)
                };
                cube(&mut g, *lo, *hi, col);
            }
            Err(_) if f.hi != f.lo => cube(&mut g, f.lo, f.hi, if i == p.cur { Color::srgb(0.2, 0.95, 1.0) } else { Color::srgb(0.9, 0.25, 0.2) }),
            Err(_) => {}
        }
    }
}

fn metres(v: f64) -> String {
    format!("{:.1} м", v * 0.01905).replace('.', ",")
}

pub fn panel(ui: &mut egui::Ui, ready_ui: bool, rev: (u64, u64), actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, index: Option<usize>, on: Option<bool>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), index, on, ..Default::default() }));
    };
    let p = cell().lock().unwrap();
    if super::summary::take_focus("portal") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.label(egui::RichText::new("Порталы в дверях").strong());
    ui.label(theme::faint("Портал — невидимая пластина в дверном проёме. Пока дверь закрыта, игра не рисует то, что за ней: чем больше вещей в комнате за дверью, тем больше выигрыш."));
    ui.label(theme::faint("Порталы, зоны-триггеры и невидимые стены — служебные блоки: в игре их не видно. В редакторе их показывают цветными рамками и жёлтыми квадратиками, чтобы было видно, где они стоят."));
    let b = ui.add_enabled(ready_ui, egui::Button::new("Найти двери без портала").min_size(egui::vec2(ui.available_width(), 28.0)));
    theme::mark(ui.ctx(), "opt:portal:scan", b.rect);
    if b.clicked() {
        send(actions, "portal_scan", None, None);
    }
    if let Some(n) = &p.note {
        ui.label(theme::dim(n));
    }
    if !p.scanned {
        return;
    }
    if p.found.is_empty() {
        ui.label(theme::dim(if p.covered > 0 { "У всех дверей уже есть порталы." } else { "Дверей на карте нет." }));
        return;
    }
    let can = p.found.iter().filter(|f| f.portal.is_ok()).count();
    let on = p.found.iter().filter(|f| f.on && f.portal.is_ok()).count();
    let mut line = format!("Дверей без портала: {} · можно поставить: {can}", p.found.len());
    if p.covered > 0 {
        line += &format!(" · уже с порталом: {}", p.covered);
    }
    ui.label(line);
    let f = &p.found[p.cur.min(p.found.len() - 1)];
    ui.horizontal(|ui| {
        let b = ui.add_enabled(p.cur > 0, egui::Button::new("‹"));
        theme::mark(ui.ctx(), "opt:portal:prev", b.rect);
        if b.clicked() {
            send(actions, "portal_show", Some(p.cur - 1), None);
        }
        ui.label(format!("{} из {}", p.cur + 1, p.found.len()));
        let b = ui.add_enabled(p.cur + 1 < p.found.len(), egui::Button::new("›"));
        theme::mark(ui.ctx(), "opt:portal:next", b.rect);
        if b.clicked() {
            send(actions, "portal_show", Some(p.cur + 1), None);
        }
        let b = ui.button("Показать").on_hover_text("Камера летит к двери; портал обведён голубым, остальные — жёлтым, двери без места для портала — красным");
        theme::mark(ui.ctx(), "opt:portal:show", b.rect);
        if b.clicked() {
            send(actions, "portal_show", Some(p.cur), None);
        }
    });
    match &f.portal {
        Ok((lo, hi)) => {
            let w = (hi[0] - lo[0]).max(hi[1] - lo[1]);
            ui.label(theme::dim(&format!("{} · проём {} × {}{}", f.label, metres(w), metres(hi[2] - lo[2]), if f.open { " · дверь стоит открытой" } else { "" })));
        }
        Err(e) => {
            ui.label(theme::dim(&f.label));
            ui.label(egui::RichText::new(e).color(theme::WARN));
        }
    }
    let mut on1 = f.on;
    let t = ui.add_enabled(f.portal.is_ok(), egui::Checkbox::new(&mut on1, "Поставить портал в эту дверь"));
    theme::mark(ui.ctx(), "opt:portal:tick", t.rect);
    if t.changed() {
        send(actions, "portal_toggle", Some(p.cur), Some(on1));
    }
    let stale = p.rev != rev;
    if stale {
        ui.label(theme::dim("Карта изменилась после поиска — найдите заново."));
    }
    let a = ui
        .add_enabled(!stale && on > 0, egui::Button::new(if on > 0 { format!("Поставить порталы ({on})") } else { "Поставить порталы".into() }).min_size(egui::vec2(ui.available_width(), 28.0)))
        .on_hover_text(crate::cmds::fill("Одним шагом: {key:edit.undo} отменит. Двери без имени получат имя — портал слушается дверь по имени."));
    theme::mark(ui.ctx(), "opt:portal:apply", a.rect);
    if a.clicked() {
        send(actions, "portal_apply", None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall(lo: V3, hi: V3) -> Wall {
        let planes = vec![
            ([1.0, 0.0, 0.0], hi[0]),
            ([-1.0, 0.0, 0.0], -lo[0]),
            ([0.0, 1.0, 0.0], hi[1]),
            ([0.0, -1.0, 0.0], -lo[1]),
            ([0.0, 0.0, 1.0], hi[2]),
            ([0.0, 0.0, -1.0], -lo[2]),
        ];
        Wall { planes, lo, hi }
    }

    /// A 16-thick wall along y = 0..16 with a doorway x 100..164, z 0..112, and a floor.
    fn doorway() -> Vec<Wall> {
        vec![
            wall([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0]),
            wall([-512.0, 0.0, 0.0], [100.0, 16.0, 256.0]),
            wall([164.0, 0.0, 0.0], [512.0, 16.0, 256.0]),
            wall([100.0, 0.0, 112.0], [164.0, 16.0, 256.0]),
        ]
    }

    #[test]
    fn a_door_in_a_doorway_gets_a_portal_that_fills_it() {
        let (lo, hi) = opening(&doorway(), [102.0, 6.0, 0.0], [162.0, 10.0, 110.0]).unwrap();
        assert_eq!((lo, hi), ([100.0, 4.0, 0.0], [164.0, 12.0, 112.0]));
        assert!(sealed(&doorway(), lo, hi));
    }

    #[test]
    fn a_thin_wall_gives_a_thin_portal() {
        let mut w = doorway();
        for x in &mut w[1..] {
            x.hi[1] = 4.0;
            x.planes[2].1 = 4.0;
        }
        let (lo, hi) = opening(&w, [102.0, 1.0, 0.0], [162.0, 3.0, 110.0]).unwrap();
        assert_eq!((lo[1], hi[1]), (0.0, 4.0));
    }

    #[test]
    fn no_lintel_or_a_door_in_the_open_is_refused() {
        let mut w = doorway();
        w.pop();
        assert!(opening(&w, [102.0, 6.0, 0.0], [162.0, 10.0, 110.0]).is_err(), "nothing above the door near enough to be a lintel");
        let open = vec![wall([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0])];
        assert!(opening(&open, [102.0, 6.0, 0.0], [162.0, 10.0, 110.0]).is_err());
    }

    #[test]
    fn a_gap_beside_the_portal_shows_up() {
        let w = doorway();
        assert!(sealed(&w, [100.0, 4.0, 0.0], [164.0, 12.0, 112.0]));
        assert!(!sealed(&w, [101.0, 4.0, 0.0], [164.0, 12.0, 112.0]), "a unit of air at the left jamb");
        assert!(!sealed(&w, [100.0, 4.0, 0.0], [164.0, 12.0, 110.0]), "a gap under the lintel");
        assert!(sealed(&w, [99.0, 4.0, 0.0], [165.0, 12.0, 113.0]), "a portal sunk into the walls still closes the opening");
    }
}
