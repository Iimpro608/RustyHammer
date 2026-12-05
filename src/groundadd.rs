//! «Добавить землю»: a new piece of flat ground of whole squares. Beside the selected ground it lies edge to edge
//! with it inside the same sky box, which grows round it. As a tier of its own it gets a sealed sky box of its own
//! under or over every other box, `GAP` apart from them: the boxes never touch, so the visibility compiler finds no
//! line of sight between them and the game never draws one tier from another. Placed with the mouse, its outline
//! sticks to the edges and corners of the ground near it and takes that ground's height.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde_json::{Value, json};

use crate::bounds::{self, Found, InfoCache};
use crate::disp_make::TILE;
use crate::doc::{Doc, Ent, SolidOwner};
use crate::editor::Editor;
use crate::groundsize::{GAP, Piece, pieces};
use crate::ui::theme;

const WALL: f64 = 16.0;
const DEPTH: f64 = 64.0;
const POWER: u32 = 3;
/// The sky of a box comes no closer than this over its ground.
const HEADROOM: f64 = 256.0;
/// A placed outline this close to another piece's edge (plan, units) moves onto it.
const STICK: f64 = TILE;
/// ...when its height is within this of that piece's.
const STICK_Z: f64 = 384.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    East,
    West,
    North,
    South,
    Below,
    Above,
    At,
}

impl Place {
    pub const ALL: [Place; 6] = [Place::West, Place::East, Place::South, Place::North, Place::Below, Place::Above];
    pub fn code(self) -> &'static str {
        match self {
            Place::East => "east",
            Place::West => "west",
            Place::North => "north",
            Place::South => "south",
            Place::Below => "below",
            Place::Above => "above",
            Place::At => "at",
        }
    }
    pub fn of(code: &str) -> Option<Place> {
        [Place::East, Place::West, Place::North, Place::South, Place::Below, Place::Above, Place::At].into_iter().find(|p| p.code() == code)
    }
    fn words(self) -> &'static str {
        match self {
            Place::West => "← Слева",
            Place::East => "Справа →",
            Place::South => "↓ Спереди",
            Place::North => "↑ Сзади",
            Place::Below => "Ярусом ниже",
            Place::Above => "Ярусом выше",
            Place::At => "Мышью",
        }
    }
    fn tier(self) -> bool {
        matches!(self, Place::Below | Place::Above)
    }
}

#[derive(Clone, Debug, Default)]
pub struct AddPlan {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    /// Bottom and top of the new squares' boxes.
    pub z: [f64; 2],
    pub tiles: usize,
    pub tier: bool,
    /// Laid away from every other ground at its own height, in a sky box of its own.
    pub island: bool,
    /// The sky box the ground ends up in, as it will be (inside).
    pub sky: Option<([f64; 3], [f64; 3])>,
    pub solids: Vec<(u64, Option<String>, SolidOwner)>,
    pub ents: Vec<(u64, Option<Ent>)>,
    pub ids: Vec<u64>,
    /// Lightmap density of the new squares.
    pub scale: u32,
}

/// What a new ground needs from the request.
#[derive(Clone, Debug)]
pub struct Want {
    pub place: Place,
    /// Whole squares east-west and north-south.
    pub n: [usize; 2],
    /// Beside: how much higher than the ground it joins; at: the height of its top.
    pub rise: f64,
    /// At: the low corner.
    pub at: Option<[f64; 2]>,
    pub material: String,
    pub alpha: f64,
}

fn snap(v: f64) -> f64 {
    (v / TILE).round() * TILE
}

fn far() -> f64 {
    ((bounds::LIMIT - WALL) / TILE).floor() * TILE
}

pub(crate) fn boxes_touch(a: ([f64; 3], [f64; 3]), b: ([f64; 3], [f64; 3]), pad: f64) -> bool {
    (0..3).all(|k| a.0[k] < b.1[k] + pad && b.0[k] < a.1[k] + pad)
}

/// Outside of a sky box, walls included.
pub(crate) fn outer(lo: [f64; 3], hi: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (lo.map(|v| v - WALL), hi.map(|v| v + WALL))
}

/// Outside of a sky box that is there, with its own walls, however thick.
fn shell_outer(s: &bounds::Shell) -> ([f64; 3], [f64; 3]) {
    let w = s.wall.max(WALL);
    (s.lo.map(|v| v - w), s.hi.map(|v| v + w))
}

/// The new ground's place, its sky box and the brushes for it, or why it cannot go there.
pub fn plan(doc: &Doc, f: &Found, base: Option<&Piece>, w: &Want, next: &mut dyn FnMut() -> u64) -> Result<AddPlan, String> {
    let all = pieces(f);
    let (nx, ny) = (w.n[0].max(1) as f64, w.n[1].max(1) as f64);
    let (sx, sy) = (nx * TILE, ny * TILE);
    let mid = |p: &Piece, a: usize| snap((p.lo[a] + p.hi[a]) / 2.0 - [sx, sy][a] / 2.0);
    let need_base = || base.ok_or_else(|| "На карте нет земли, к которой пристроить: положите новую ярусом".to_string());
    let (lo, z1) = match w.place {
        Place::East => {
            let b = need_base()?;
            ([b.hi[0], mid(b, 1)], b.z[1] + w.rise.round())
        }
        Place::West => {
            let b = need_base()?;
            ([b.lo[0] - sx, mid(b, 1)], b.z[1] + w.rise.round())
        }
        Place::North => {
            let b = need_base()?;
            ([mid(b, 0), b.hi[1]], b.z[1] + w.rise.round())
        }
        Place::South => {
            let b = need_base()?;
            ([mid(b, 0), b.lo[1] - sy], b.z[1] + w.rise.round())
        }
        Place::At => {
            let at = w.at.ok_or("at: the low corner")?;
            ([snap(at[0]), snap(at[1])], w.rise.round())
        }
        Place::Below | Place::Above => {
            let b = base.or(all.iter().max_by_key(|p| p.ids.len())).ok_or("На карте нет земли: сначала «Новая карта»")?;
            ([mid(b, 0), mid(b, 1)], 0.0)
        }
    };
    let hi = [lo[0] + sx, lo[1] + sy];
    let lim = far();
    if lo.iter().chain(&hi).any(|v| v.abs() > lim + 0.5) {
        return Err(format!("Там уже край мира: земля вышла бы за ±16 384, где движок ломает физику. Сделайте её короче или положите {}.", if w.place.tier() { "ближе к середине" } else { "с другой стороны" }));
    }
    let mut out = AddPlan { lo, hi, tiles: w.n[0].max(1) * w.n[1].max(1), tier: w.place.tier(), ..Default::default() };
    let nl = doc.line_break();
    if w.place.tier() {
        // the new box: as tall as the base's, under the lowest or over the highest box, apart from all of them
        let base_sky = base.and_then(|b| b.shell).and_then(|k| f.shells.get(k)).or(f.shell.as_ref());
        let sky = base_sky.map_or_else(|| crate::app::newmap::sky_for(sx, sy), |s| s.hi[2] - s.lo[2] - DEPTH).max(HEADROOM * 4.0);
        let (z0, top) = if w.place == Place::Below {
            // everything counts, walls the editor does not read as a sky box included
            let low = f.shells.iter().map(|s| s.lo[2]).fold(f64::MAX, f64::min).min(all.iter().map(|p| p.z[0]).fold(f64::MAX, f64::min)).min(f.items.iter().map(|i| i.lo[2]).fold(f64::MAX, f64::min));
            let top = (low - 2.0 * WALL - GAP).floor();
            (top - sky - DEPTH, top)
        } else {
            let high = f.shells.iter().map(|s| s.hi[2]).fold(f64::MIN, f64::max).max(all.iter().map(|p| p.z[1]).fold(f64::MIN, f64::max)).max(f.items.iter().map(|i| i.hi[2]).fold(f64::MIN, f64::max));
            let z0 = (high + 2.0 * WALL + GAP).ceil();
            (z0, z0 + DEPTH + sky)
        };
        if z0 - WALL < -bounds::LIMIT || top + WALL > bounds::LIMIT {
            return Err(format!("{} места нет: ярус такой высоты вышел бы за ±16 384. Опустите небо у ярусов («Файл → Границы мира…») или положите землю рядом.", if w.place == Place::Below { "Ниже" } else { "Выше" }));
        }
        out.z = [z0, z0 + DEPTH];
        let (blo, bhi) = ([lo[0], lo[1], z0], [hi[0], hi[1], top]);
        out.sky = Some((blo, bhi));
        for (a, z, mat) in crate::app::newmap::shell_boxes(blo, bhi) {
            let sid = next();
            let sides: Vec<u64> = (0..6).map(|_| next()).collect();
            out.solids.push((sid, Some(crate::water::box_text(sid, &sides, a, z, mat, nl).replace("TOOLS/TOOLSNODRAW", mat)), SolidOwner::World));
        }
        // vbsp keeps only the space an entity stands in: the arrival point keeps the tier, and a crossing ends there
        let id = next();
        let n = f.shells.len() + 1;
        let kv = vec![
            ("id".to_string(), id.to_string()),
            ("classname".to_string(), "info_teleport_destination".to_string()),
            ("targetname".to_string(), format!("tier{n}")),
            ("angles".to_string(), "0 0 0".to_string()),
            ("origin".to_string(), format!("{} {} {}", (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, z0 + DEPTH + 16.0)),
        ];
        out.ents.push((id, Some(Ent { kv, subs: String::new() })));
    } else {
        out.z = [z1 - DEPTH, z1];
        let mine = (out.lo, out.hi);
        if z1 + HEADROOM + WALL > bounds::LIMIT || z1 - DEPTH - WALL < -bounds::LIMIT {
            return Err("Так высоко или низко земля выйдет за ±16 384, где движок ломает физику.".into());
        }
        // no square on top of another ground, drawn by any tool
        for (tlo, thi) in f.tiles.iter().map(|t| (t.lo, t.hi)).chain(f.items.iter().filter(|i| i.ground).map(|i| (i.lo, i.hi))) {
            let over = tlo[0] < mine.1[0] - 0.5 && thi[0] > mine.0[0] + 0.5 && tlo[1] < mine.1[1] - 0.5 && thi[1] > mine.0[1] + 0.5;
            if over && tlo[2] < z1 + 0.5 && thi[2] > z1 - DEPTH - 0.5 {
                return Err("Там уже лежит земля. Выберите другую сторону или сделайте новую выше или ниже.".into());
            }
        }
        // the sky box it lies in grows round it; a box cut to its ground follows the ground
        let holder = match w.place {
            Place::At => {
                let level = |s: &bounds::Shell| z1 >= s.lo[2] - 0.5 && z1 <= s.hi[2] + 0.5;
                let near = |s: &bounds::Shell, pad: f64| s.lo[0] - pad < mine.1[0] && s.hi[0] + pad > mine.0[0] && s.lo[1] - pad < mine.1[1] && s.hi[1] + pad > mine.0[1];
                // the box the outline lies in before one it only comes near
                f.shells.iter().position(|s| level(s) && near(s, 0.0)).or_else(|| f.shells.iter().position(|s| level(s) && near(s, TILE * 4.0)))
            }
            _ => base.and_then(|b| b.shell),
        };
        if let Some(k) = holder {
            let s = &f.shells[k];
            // the floor and the sky move only when the new ground needs it
            let grown_lo = [s.lo[0].min(lo[0]), s.lo[1].min(lo[1]), if z1 - DEPTH < s.lo[2] { (z1 - DEPTH).floor() } else { s.lo[2] }];
            let grown_hi = [s.hi[0].max(hi[0]), s.hi[1].max(hi[1]), if z1 + HEADROOM > s.hi[2] { ((z1 + HEADROOM) / 256.0).ceil() * 256.0 } else { s.hi[2] }];
            for (j, o) in f.shells.iter().enumerate() {
                if j != k && boxes_touch(outer(grown_lo, grown_hi), shell_outer(o), GAP) {
                    return Err("Так земля упрётся в соседний ярус. Положите её с другой стороны или ярусом.".into());
                }
            }
            if grown_lo.iter().chain(&grown_hi).any(|v| v.abs() + WALL > bounds::LIMIT) {
                return Err("Небо вокруг вышло бы за ±16 384. Сделайте землю короче.".into());
            }
            if grown_lo != s.lo || grown_hi != s.hi {
                out.sky = Some((grown_lo, grown_hi));
                let slabs: Vec<(u64, Vec<u64>)> = s.slab_ids().into_iter().map(|id| (id, doc.solid(id).map(crate::groundsize::side_ids).unwrap_or_default())).collect();
                if slabs.len() != 6 || slabs.iter().any(|x| x.1.len() != 6) {
                    return Err("Небо вокруг этой земли собрано не из шести простых плит — его здесь не растянуть. Положите землю ярусом.".into());
                }
                for ((sid, sides), (a, z, mat)) in slabs.into_iter().zip(crate::app::newmap::shell_boxes(grown_lo, grown_hi)) {
                    out.solids.push((sid, Some(crate::water::box_text(sid, &sides, a, z, mat, nl).replace("TOOLS/TOOLSNODRAW", mat)), SolidOwner::World));
                }
            }
        } else if w.place == Place::At && !f.shells.is_empty() {
            // away from every sky: ground of its own, in a sealed box of its own like a tier
            let top = z1 + crate::app::newmap::sky_for(sx, sy).max(HEADROOM * 4.0);
            let (blo, bhi) = ([lo[0], lo[1], z1 - DEPTH], [hi[0], hi[1], top]);
            if top + WALL > bounds::LIMIT {
                return Err("Так высоко небо над этой землёй выйдет за ±16 384. Положите её ниже.".into());
            }
            if f.shells.iter().any(|o| boxes_touch(outer(blo, bhi), shell_outer(o), GAP)) {
                return Err(format!("Слишком близко к небу соседней земли: отодвиньте дальше (нужно {} между ними) или поднесите вплотную к её краю — тогда прилипнет.", crate::app::newmap::metres(GAP)));
            }
            out.sky = Some((blo, bhi));
            out.island = true;
            for (a, z, mat) in crate::app::newmap::shell_boxes(blo, bhi) {
                let sid = next();
                let sides: Vec<u64> = (0..6).map(|_| next()).collect();
                out.solids.push((sid, Some(crate::water::box_text(sid, &sides, a, z, mat, nl).replace("TOOLS/TOOLSNODRAW", mat)), SolidOwner::World));
            }
            // vbsp keeps only the space an entity stands in
            let id = next();
            let kv = vec![
                ("id".to_string(), id.to_string()),
                ("classname".to_string(), "info_teleport_destination".to_string()),
                ("targetname".to_string(), format!("tier{}", f.shells.len() + 1)),
                ("angles".to_string(), "0 0 0".to_string()),
                ("origin".to_string(), format!("{} {} {}", (lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, z1 + 16.0)),
            ];
            out.ents.push((id, Some(Ent { kv, subs: String::new() })));
        } else {
            // a map with no sky box the editor reads: its walls are unknown, ground could go right through them
            return Err("Здесь нет неба карты, какое редактор умеет растить: земля легла бы в пустоту, и карта не соберётся. Положите её ярусом ниже или выше.".into());
        }
    }
    // beside a ground its light is as fine as that ground's, so the seam does not show
    let scale = match base.filter(|_| !w.place.tier()).and_then(|b| b.tiles.first()).and_then(|t| doc.solid(t.id)) {
        Some(t) => crate::app::newmap::light_scale_of(t),
        None => crate::app::newmap::light_scale(f.tiles.len() + out.tiles),
    };
    out.scale = scale;
    let (i0, j0) = ((lo[0] / TILE).round() as i64, (lo[1] / TILE).round() as i64);
    for i in i0..i0 + w.n[0].max(1) as i64 {
        for j in j0..j0 + w.n[1].max(1) as i64 {
            let sid = next();
            let sides: Vec<u64> = (0..6).map(|_| next()).collect();
            let (x, y) = (i as f64 * TILE, j as f64 * TILE);
            let t = crate::water::box_text(sid, &sides, [x, y, out.z[0]], [x + TILE, y + TILE, out.z[1]], &w.material, nl);
            let d = crate::disp_make::with_disp_rows(&crate::app::newmap::with_light_scale(&t, scale), 0, POWER, None)?;
            let d = if w.alpha != 0.0 { crate::disp_make::set_alphas(&d, w.alpha) } else { d };
            out.solids.push((sid, Some(d), SolidOwner::World));
            out.ids.push(sid);
        }
    }
    Ok(out)
}

/// plan with real ids from the map: a first pass counts them, so a refusal takes none.
pub fn plan_ids(doc: &mut Doc, f: &Found, base: Option<&Piece>, w: &Want) -> Result<AddPlan, String> {
    let mut n = 0u64;
    plan(doc, f, base, w, &mut || {
        n += 1;
        n
    })?;
    let ids: Vec<u64> = (0..n).map(|_| doc.alloc_id()).collect();
    let mut it = ids.into_iter();
    plan(doc, f, base, w, &mut || it.next().expect("the same plan twice"))
}
/// A crossing between two tiers: on each piece a carrying zone aimed at an arrival point on the other one. The
/// arrival points stand apart from the zones so that one who arrives is not carried straight back.
pub fn link_plan(doc: &mut Doc, from: &Piece, to: &Piece, height: &dyn Fn(&Piece, f64, f64) -> f64) -> (Vec<(u64, Option<Ent>)>, Vec<(u64, Option<String>, SolidOwner)>) {
    let nl = doc.line_break();
    let mut names = crate::mech::Names::of(doc);
    let mut ents = Vec::new();
    let mut solids = Vec::new();
    let a_name = names.unique("tier_crossing");
    let b_name = names.unique("tier_crossing");
    let a_dest = names.unique("tier_arrival");
    let b_dest = names.unique("tier_arrival");
    for (p, zone_name, aim, dest_name) in [(from, &a_name, &b_dest, &a_dest), (to, &b_name, &a_dest, &b_dest)] {
        let (z_at, at) = crossing_spots(p);
        let (x0, y0) = (z_at[0], z_at[1]);
        // on the ground as sculpted: the lowest corner under the zone, so a slope does not leave a gap below it
        let z0 = [(x0, y0), (x0 + ZONE, y0), (x0, y0 + ZONE), (x0 + ZONE, y0 + ZONE)].iter().map(|&(x, y)| height(p, x, y)).fold(f64::MAX, f64::min) - 16.0;
        let zid = doc.alloc_id();
        let sid = doc.alloc_id();
        let sides: Vec<u64> = (0..6).map(|_| doc.alloc_id()).collect();
        let kv = vec![
            ("classname".to_string(), "trigger_teleport".to_string()),
            ("targetname".to_string(), zone_name.clone()),
            ("target".to_string(), aim.clone()),
            ("spawnflags".to_string(), "1".to_string()),
            ("StartDisabled".to_string(), "0".to_string()),
            (crate::mech::NAME_KEY.to_string(), "Переход в другой ярус".to_string()),
        ];
        let text = crate::water::box_text(sid, &sides, [x0, y0, z0], [x0 + ZONE, y0 + ZONE, z0 + ZONE + 32.0], "TOOLS/TOOLSTRIGGER", nl);
        solids.push((sid, Some(text.replace("TOOLS/TOOLSNODRAW", "TOOLS/TOOLSTRIGGER")), SolidOwner::New { id: zid, kv, conn: String::new() }));
        let did = doc.alloc_id();
        let at = [at[0], at[1], height(p, at[0], at[1]) + 16.0];
        let kv = vec![
            ("id".to_string(), did.to_string()),
            ("classname".to_string(), "info_teleport_destination".to_string()),
            ("targetname".to_string(), dest_name.clone()),
            ("origin".to_string(), format!("{} {} {}", at[0], at[1], at[2])),
            ("angles".to_string(), "0 0 0".to_string()),
            (crate::mech::NAME_KEY.to_string(), "Сюда приводит переход из другого яруса".to_string()),
            (crate::mechzone::DEST_OF.to_string(), zone_name.clone()),
        ];
        ents.push((did, Some(Ent { kv, subs: String::new() })));
    }
    (ents, solids)
}

/// Side of a crossing zone (units).
const ZONE: f64 = 128.0;

/// Where on piece `p` the crossing zone stands (its low corner) and where one arrives: the zone near the low
/// corner, the arrival in the middle, or in the far corner when the middle is too near the zone.
pub fn crossing_spots(p: &Piece) -> ([f64; 2], [f64; 2]) {
    crossing_spots_in(p.lo, p.hi)
}

/// `crossing_spots` on ground `lo`..`hi`.
pub fn crossing_spots_in(lo: [f64; 2], hi: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let x0 = (lo[0] + TILE / 2.0 - ZONE / 2.0).min(hi[0] - ZONE).max(lo[0]);
    let y0 = (lo[1] + TILE / 2.0 - ZONE / 2.0).min(hi[1] - ZONE).max(lo[1]);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    // one stands 32 across: more than that between the arrival and the zone
    let clear = |q: [f64; 2]| q[0] < x0 - 64.0 || q[0] > x0 + ZONE + 64.0 || q[1] < y0 - 64.0 || q[1] > y0 + ZONE + 64.0;
    let at = if clear(mid) { mid } else { [hi[0] - 48.0, hi[1] - 48.0] };
    ([x0, y0], at)
}

/// `link` of the ground command: a crossing from the selected piece to the biggest piece of tier `tier` (index of
/// the sky box; by default the first other one).
pub fn link(world: &mut World, tier: Option<usize>) -> Result<Value, String> {
    let f = found(world);
    let ids = world.resource::<crate::groundsel::GroundSel>().ids.clone();
    let from = crate::groundsize::piece_of(&f, &ids).ok_or("Сначала выберите землю, откуда переход")?;
    let all = pieces(&f);
    let to = all
        .iter()
        .filter(|p| p.shell.is_some() && p.shell != from.shell && tier.is_none_or(|t| p.shell == Some(t)))
        .max_by_key(|p| p.ids.len())
        .cloned()
        .ok_or("Другого яруса нет: сначала «Добавить землю… → Ярусом ниже»")?;
    // heights of the sculpted ground where the zones and arrivals go, read before the map is borrowed
    let mut heights: Vec<(u64, f64, f64, f64)> = Vec::new();
    for p in [&from, &to] {
        let (z, at) = crossing_spots(p);
        for (x, y) in [(z[0], z[1]), (z[0] + ZONE, z[1]), (z[0], z[1] + ZONE), (z[0] + ZONE, z[1] + ZONE), (at[0], at[1])] {
            heights.push((p.ids[0], x, y, crate::groundsize::ground_z(world, p, x, y)));
        }
    }
    let height = |p: &Piece, x: f64, y: f64| heights.iter().find(|h| h.0 == p.ids[0] && h.1 == x && h.2 == y).map_or(p.z[1], |h| h.3);
    let (ents, solids) = {
        let mut ed = world.resource_mut::<Editor>();
        link_plan(&mut ed.doc, &from, &to, &height)
    };
    crate::editor::apply_mixed(world, "Переход между ярусами", ents, solids)?;
    let note = "Переход готов: кто войдёт в зону перехода, окажется в другом ярусе; оттуда такая же зона ведёт обратно".to_string();
    crate::groundsel::say_note(world, note.clone());
    Ok(json!({"note": note, "from": from.shell, "to": to.shell}))
}

/// More than one sky box: there is somewhere to cross to.
pub fn tiers(world: &mut World) -> usize {
    found(world).shells.len()
}

/// Where the mouse would put a ground of `size` (units) whose middle is at `p`: on whole squares, moved onto the
/// edge of a piece near it and to its height. The edges it stuck to, as segments, for the cue.
pub fn stick(all: &[Piece], p: [f64; 3], size: [f64; 2]) -> ([f64; 2], f64, Vec<([f64; 3], [f64; 3])>) {
    let mut lo = [snap(p[0] - size[0] / 2.0), snap(p[1] - size[1] / 2.0)];
    let mut z = p[2].round();
    let mut stuck = Vec::new();
    let near = all.iter().filter(|q| (q.z[1] - p[2]).abs() <= STICK_Z).min_by(|a, b| gap(a, lo, size).total_cmp(&gap(b, lo, size)));
    if let Some(q) = near.filter(|q| gap(q, lo, size) <= STICK) {
        let hi = [lo[0] + size[0], lo[1] + size[1]];
        // the axis it is beside on: the one where the two outlines are apart (or less inside each other)
        let dx = (q.lo[0] - hi[0]).max(lo[0] - q.hi[0]);
        let dy = (q.lo[1] - hi[1]).max(lo[1] - q.hi[1]);
        let a = if dx >= dy { 0 } else { 1 };
        let b = 1 - a;
        lo[a] = if (lo[a] + size[a] / 2.0) > (q.lo[a] + q.hi[a]) / 2.0 { q.hi[a] } else { q.lo[a] - size[a] };
        // a corner within a square of the piece's corner goes onto it
        if (lo[b] - q.lo[b]).abs() <= TILE {
            lo[b] = q.lo[b];
        } else if (lo[b] + size[b] - q.hi[b]).abs() <= TILE {
            lo[b] = q.hi[b] - size[b];
        }
        z = q.z[1];
        // the shared stretch of edge
        let e = if lo[a] == q.hi[a] { q.hi[a] } else { q.lo[a] };
        let (s0, s1) = (lo[b].max(q.lo[b]), (lo[b] + size[b]).min(q.hi[b]));
        if s1 > s0 {
            let mut a0 = [0.0; 3];
            let mut a1 = [0.0; 3];
            a0[a] = e;
            a1[a] = e;
            a0[b] = s0;
            a1[b] = s1;
            a0[2] = z;
            a1[2] = z;
            stuck.push((a0, a1));
        }
    }
    (lo, z, stuck)
}

/// How far apart, in plan, piece `q` and the outline at `lo` of `size` are (0 when they touch or overlap).
fn gap(q: &Piece, lo: [f64; 2], size: [f64; 2]) -> f64 {
    let dx = (q.lo[0] - (lo[0] + size[0])).max(lo[0] - q.hi[0]).max(0.0);
    let dy = (q.lo[1] - (lo[1] + size[1])).max(lo[1] - q.hi[1]).max(0.0);
    dx.max(dy)
}

// ------------------------------------------------------------------------------------------ editor side

#[derive(Resource)]
pub struct AddUi {
    pub open: bool,
    pub place: Place,
    /// Length and width in metres as typed.
    pub size_m: [f64; 2],
    pub rise_m: f64,
    /// Ready ground (index into GROUNDS) or a material of one's own.
    pub pick: usize,
    pub own: Option<String>,
    pub note: Option<String>,
    /// The mouse places the outline.
    pub placing: bool,
    pub ghost: Option<Ghost>,
    cache: InfoCache,
    /// The size was set from the selected ground once the window opened.
    seeded: bool,
}

impl Default for AddUi {
    fn default() -> Self {
        Self { open: false, place: Place::East, size_m: [39.0, 39.0], rise_m: 0.0, pick: 0, own: None, note: None, placing: false, ghost: None, cache: InfoCache::new(), seeded: false }
    }
}

#[derive(Clone, Debug)]
pub struct Ghost {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    pub z: f64,
    pub stuck: Vec<([f64; 3], [f64; 3])>,
    pub why: Option<String>,
}

pub fn add(app: &mut App) {
    app.init_resource::<AddUi>().add_systems(Update, draw).add_systems(bevy_egui::EguiPrimaryContextPass, window.run_if(|s: Res<crate::app::Session>| !s.start));
}

fn found(world: &mut World) -> Found {
    let mut cache = std::mem::take(&mut world.resource_mut::<AddUi>().cache);
    let f = bounds::find(&world.resource::<Editor>().doc, &mut cache);
    world.resource_mut::<AddUi>().cache = cache;
    f
}

/// The piece with the most squares: what «рядом» joins when no ground is selected.
fn biggest(f: &Found) -> Option<Piece> {
    pieces(f).into_iter().max_by_key(|p| p.ids.len())
}

fn squares_of(m: f64) -> usize {
    ((m * crate::tools::UNITS_PER_M as f64 / TILE).round() as usize).max(1)
}

/// The material and blend the request names, as «Положить землю» takes them.
fn material_of(world: &mut World, r: &crate::groundsel::GroundReq) -> Result<(String, f64), String> {
    let m = crate::groundsel::wanted_material(world, r)?;
    let a = crate::app::newmap::preset_of(&m).map_or(0.0, |g| g.alpha);
    Ok((m, a))
}

/// `add` of the ground command. `dry` only says where it would go and whether it fits.
pub fn op(world: &mut World, r: &crate::groundsel::GroundReq) -> Result<Value, String> {
    let place = Place::of(r.place.as_deref().unwrap_or("east")).ok_or("place: east, west, north, south, below, above, at")?;
    let size = r.size.unwrap_or([TILE * 4.0, TILE * 4.0]);
    let n = [((size[0] / TILE).round() as usize).max(1), ((size[1] / TILE).round() as usize).max(1)];
    let f = found(world);
    let ids = world.resource::<crate::groundsel::GroundSel>().ids.clone();
    // nothing selected: beside the biggest ground, which on most maps is the only one
    let base = if ids.is_empty() { biggest(&f) } else { crate::groundsize::piece_of(&f, &ids) };
    let (material, alpha) = if r.ground.is_none() && r.material.is_none() {
        // the ground it joins, by default
        let m = base.as_ref().and_then(|b| b.tiles.first()).and_then(|t| world.resource::<Editor>().doc.solid(t.id).and_then(|s| bounds::parse(s)).and_then(|i| i.mats.into_iter().find(|m| !m.starts_with("TOOLS/")))).unwrap_or_else(|| f.material.clone());
        let a = crate::app::newmap::preset_of(&m).map_or(0.0, |g| g.alpha);
        (m, a)
    } else {
        material_of(world, r)?
    };
    let want = Want { place, n, rise: r.rise.unwrap_or(0.0), at: r.at, material: material.clone(), alpha };
    let plan = if r.dry {
        // a look only: ids that are never written, so the map's own stay untouched
        let mut n = u64::MAX / 2;
        plan(&world.resource::<Editor>().doc, &f, base.as_ref(), &want, &mut || {
            n += 1;
            n
        })?
    } else {
        let mut ed = world.resource_mut::<Editor>();
        plan_ids(&mut ed.doc, &f, base.as_ref(), &want)?
    };
    // the budgets: displacements, their vertices, their light
    let need = [plan.tiles, plan.tiles * 81, plan.tiles * crate::limits::disp_light_of(TILE, TILE, plan.scale as f64)];
    let rows = crate::limits::rows_now(world);
    for (id, n) in ["dispinfo", "dispverts", "lighting"].into_iter().zip(need) {
        if let Some(row) = rows.iter().find(|x| x.def.id == id) {
            if let (Some(l), Some(u)) = (row.def.limit, row.est.or(row.last)) {
                if u + n as f64 > l as f64 {
                    return Err(format!("Не поместится: кончится предел движка «{}» ({} из {}). Сделайте землю меньше.", row.def.title, crate::limits::fmt_val(u + n as f64, row.def.unit), crate::limits::fmt_val(l as f64, row.def.unit)));
                }
            }
        }
    }
    let info = json!({"lo": plan.lo, "hi": plan.hi, "z": plan.z, "tiles": plan.tiles, "tier": plan.tier, "sky": plan.sky, "material": material});
    if r.dry {
        return Ok(info);
    }
    crate::brushes::ensure_material(world, &material);
    crate::editor::apply_mixed(world, if plan.tier { "Новый ярус" } else { "Добавить землю" }, plan.ents.clone(), plan.solids.clone())?;
    crate::groundsel::reselect(world, plan.ids.iter().copied().collect());
    let size_words = format!("{} × {}", crate::app::newmap::metres(plan.hi[0] - plan.lo[0]), crate::app::newmap::metres(plan.hi[1] - plan.lo[1]));
    let note = if plan.tier {
        format!("Новый ярус {size_words}: своё небо, {} ниже-выше остальных — игра не рисует один ярус из другого", crate::app::newmap::metres(GAP))
    } else if plan.island {
        format!("Отдельная земля {size_words}: своё небо вокруг неё. Попасть туда — переходом с карточки земли")
    } else {
        format!("Добавлена земля {size_words}")
    };
    crate::groundsel::say_note(world, note.clone());
    let mut u = world.resource_mut::<AddUi>();
    u.open = false;
    u.placing = false;
    u.ghost = None;
    u.note = None;
    let mut v = info;
    v["note"] = json!(note);
    v["ids"] = json!(plan.ids);
    Ok(v)
}

pub fn open(world: &mut World, on: bool) {
    let mut u = world.resource_mut::<AddUi>();
    u.open = on;
    u.seeded = false;
    u.note = None;
    if !on {
        u.placing = false;
        u.ghost = None;
    }
}

pub fn state(world: &World) -> Value {
    let Some(u) = world.get_resource::<AddUi>() else { return Value::Null };
    json!({
        "open": u.open, "place": u.place.code(), "size_m": u.size_m, "rise_m": u.rise_m, "pick": u.pick, "own": u.own, "note": u.note,
        "placing": u.placing,
        "ghost": u.ghost.as_ref().map(|g| json!({"lo": g.lo, "hi": g.hi, "z": g.z, "stuck": g.stuck.len(), "why": g.why})),
    })
}

/// One frame of the 3D view while the mouse places new ground: the outline follows the ground under the cursor;
/// a click lays it. True when the mouse was taken.
pub fn input(world: &mut World, ray: Option<Ray3d>, pressed: bool, esc: bool, over_ui: bool) -> bool {
    if !world.get_resource::<AddUi>().is_some_and(|u| u.placing) {
        return false;
    }
    if esc {
        let mut u = world.resource_mut::<AddUi>();
        u.placing = false;
        u.ghost = None;
        return true;
    }
    if over_ui {
        return false;
    }
    let f = found(world);
    let all = pieces(&f);
    // off the ground the cursor meets nothing: it moves on the level of the last outline or of the ground
    let hit = world.get_resource::<crate::ui::UiState>().and_then(|u| u.hit).map(|(p, _)| p);
    let level = world.resource::<AddUi>().ghost.as_ref().map(|g| g.z).or_else(|| all.iter().map(|p| p.z[1]).reduce(f64::max)).unwrap_or(0.0);
    let plane = ray.and_then(|r| {
        let t = r.intersect_plane(Vec3::new(0.0, level as f32, 0.0), InfinitePlane3d::new(Vec3::Y))?;
        Some(r.get_point(t))
    });
    let Some(p) = hit.or(plane) else { return true };
    let s = crate::scene::to_source(p);
    let p = [s[0] as f64, s[1] as f64, s[2] as f64];
    let size_m = world.resource::<AddUi>().size_m;
    let size = [squares_of(size_m[0]) as f64 * TILE, squares_of(size_m[1]) as f64 * TILE];
    let (lo, z, stuck) = stick(&all, p, size);
    // the dry run reads the whole map: only when the outline moved to another square or height
    let same = world.resource::<AddUi>().ghost.as_ref().filter(|g| g.lo == lo && g.z == z && g.hi == [lo[0] + size[0], lo[1] + size[1]]).map(|g| g.why.clone());
    let why = match same {
        Some(w) => w,
        None => {
            let req = crate::groundsel::GroundReq { op: "add".into(), place: Some("at".into()), size: Some(size), at: Some(lo), rise: Some(z), dry: true, ..Default::default() };
            op(world, &req).err()
        }
    };
    world.resource_mut::<AddUi>().ghost = Some(Ghost { lo, hi: [lo[0] + size[0], lo[1] + size[1]], z, stuck, why: why.clone() });
    if pressed {
        match why {
            None => {
                let (pick, own) = {
                    let u = world.resource::<AddUi>();
                    (u.pick, u.own.clone())
                };
                let ground = own.is_none().then(|| crate::app::newmap::GROUNDS.get(pick).map(|g| g.key.to_string())).flatten();
                world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::GroundSel(crate::groundsel::GroundReq {
                    op: "add".into(),
                    place: Some("at".into()),
                    size: Some(size),
                    at: Some(lo),
                    rise: Some(z),
                    ground,
                    material: own,
                    ..Default::default()
                }));
            }
            Some(w) => world.resource_mut::<AddUi>().note = Some(w),
        }
    }
    true
}

fn draw(u: Res<AddUi>, mut g: Gizmos) {
    let Some(gh) = &u.ghost else { return };
    if !u.placing {
        return;
    }
    let v = |x: f64, y: f64, z: f64| Vec3::from_array(crate::scene::to_bevy32([x as f32, y as f32, z as f32]));
    let z = gh.z + 12.0;
    let col = if gh.why.is_some() { Color::srgb(0.95, 0.35, 0.3) } else { Color::srgb(1.0, 0.8, 0.3) };
    let (lo, hi) = (gh.lo, gh.hi);
    g.linestrip([v(lo[0], lo[1], z), v(hi[0], lo[1], z), v(hi[0], hi[1], z), v(lo[0], hi[1], z), v(lo[0], lo[1], z)], col);
    let mut x = lo[0] + TILE;
    while x < hi[0] - 1.0 {
        g.line(v(x, lo[1], z), v(x, hi[1], z), col.with_alpha(0.35));
        x += TILE;
    }
    let mut y = lo[1] + TILE;
    while y < hi[1] - 1.0 {
        g.line(v(lo[0], y, z), v(hi[0], y, z), col.with_alpha(0.35));
        y += TILE;
    }
    for (a, b) in &gh.stuck {
        // the stuck edge, drawn thick by a few lines side by side
        for d in [-6.0, -3.0, 0.0, 3.0, 6.0] {
            g.line(v(a[0], a[1], a[2] + 14.0 + d), v(b[0], b[1], b[2] + 14.0 + d), Color::srgb(0.45, 1.0, 0.55));
        }
    }
}

fn window(mut contexts: EguiContexts, mut u: ResMut<AddUi>, mut actions: ResMut<crate::actions::Actions>, lib: Option<Res<crate::assets::Lib>>, sel: Option<Res<crate::groundsel::GroundSel>>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if u.placing {
        if let Some(gh) = u.ghost.clone() {
            let text = match (&gh.why, gh.stuck.is_empty()) {
                (Some(w), _) => w.clone(),
                (None, false) => crate::cmds::fill("Прилипла к краю земли и встала на её высоту. {mouse:left} — положить · Esc — отмена"),
                (None, true) => crate::cmds::fill("{mouse:left} — положить здесь · поднесите к краю другой земли — прилипнет · Esc — отмена"),
            };
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("ground_add_hint")));
            let w = theme::work_rect();
            let g = painter.layout(text, egui::FontId::proportional(14.0), egui::Color32::WHITE, (w.width() - 40.0).max(200.0));
            let rr = egui::Rect::from_min_size(egui::pos2(w.center().x - g.size().x / 2.0 - 8.0, w.top() + 12.0), g.size() + egui::vec2(16.0, 10.0));
            theme::over_view_box(&painter, rr, 4.0);
            painter.galley(rr.min + egui::vec2(8.0, 5.0), g, if gh.why.is_some() { theme::WARN } else { egui::Color32::WHITE });
            theme::mark(&ctx, "ground:add:hint", rr);
        }
        return Ok(());
    }
    if !u.open {
        return Ok(());
    }
    let has_sel = sel.as_ref().is_some_and(|s| !s.ids.is_empty());
    if !u.seeded {
        u.seeded = true;
        if let Some((lo, hi)) = sel.as_ref().and_then(|s| s.view.piece) {
            let upm = crate::tools::UNITS_PER_M as f64;
            u.size_m = [((hi[0] - lo[0]) / upm).round(), ((hi[1] - lo[1]) / upm).round()];
        }
    }
    let mut open = true;
    let mut close = false;
    egui::Window::new("Добавить землю").id(egui::Id::new("ground_add")).constrain_to(theme::work_rect()).collapsible(false).resizable(false).open(&mut open).show(&ctx, |ui| {
        ui.set_max_width(460.0);
        theme::mark(ui.ctx(), "ground:add:window", ui.max_rect());
        // on big letters the body scrolls and the buttons stay in sight under it
        let bottom = theme::bottom_room(ui.ctx()) - 56.0;
        theme::fit_scroll(ui, "ground_add", bottom, |ui| {
            ui.label("Где:");
            ui.horizontal_wrapped(|ui| {
                for p in Place::ALL {
                    let b = ui.add(egui::Button::new(p.words()).selected(u.place == p));
                    theme::mark(ui.ctx(), format!("ground:add:place:{}", p.code()), b.rect);
                    if b.clicked() {
                        u.place = p;
                    }
                }
            });
            let about = match u.place {
                Place::Below | Place::Above => "Отдельный ярус: своя коробка неба над и под ним, от других ярусов зазор — игра не рисует один ярус из другого. Попасть туда — переходом между ярусами.",
                _ if has_sel => "Вплотную к выбранной земле, край к краю, на её высоте; небо вокруг вырастет.",
                _ => "Вплотную к самой большой земле карты, край к краю, на её высоте; небо вокруг вырастет. К другой земле — выберите её. Где угодно, в стороне или отдельно, — «Указать мышью».",
            };
            ui.label(theme::faint(about));
            ui.add_space(4.0);
            for (a, label) in [(0usize, "Длина ↔"), (1, "Ширина ↕")] {
                ui.horizontal(|ui| {
                    ui.add_sized([74.0, 22.0], egui::Label::new(label));
                    let r = ui.add(egui::DragValue::new(&mut u.size_m[a]).speed(0.25).range(9.0..=605.0).max_decimals(1).suffix(" м"));
                    theme::mark(ui.ctx(), format!("ground:add:size:{a}"), r.rect);
                    let n = squares_of(u.size_m[a]);
                    ui.label(theme::faint(format!("→ {} кусков, {}", n, crate::app::newmap::metres(n as f64 * TILE))));
                });
            }
            if !u.place.tier() && u.place != Place::At {
                ui.horizontal(|ui| {
                    ui.add_sized([74.0, 22.0], egui::Label::new("Выше на"));
                    let r = ui.add(egui::DragValue::new(&mut u.rise_m).speed(0.1).range(-200.0..=200.0).max_decimals(1).suffix(" м"));
                    theme::mark(ui.ctx(), "ground:add:rise", r.rect);
                    ui.label(theme::faint("0 — вровень; минус — ниже"));
                });
            }
            ui.add_space(4.0);
            ui.label("Какая земля:");
            let (clicked, own) = crate::ui::newmap::ground_row(ui, "ground:add", 440.0, 88.0, 44.0, false, if u.own.is_some() { Some(crate::app::newmap::GROUNDS.len()) } else { Some(u.pick) }, u.own.as_deref(), lib.as_ref().map(|l| &l.vfs));
            if let Some(resp) = own {
                resp.on_hover_text("Свой материал: любой из окна материалов — игры, наборов или свой");
            }
            match clicked {
                Some(crate::ui::newmap::GroundClick::Ready(k)) => {
                    u.pick = k;
                    u.own = None;
                }
                Some(crate::ui::newmap::GroundClick::Own) => crate::ui::matrow::ask("ground:add", |m| Action::GroundSel(crate::groundsel::GroundReq { op: "add_own".into(), material: Some(m), ..Default::default() })),
                None => {}
            }
            if let Some(n) = &u.note {
                let r = ui.label(egui::RichText::new(n.as_str()).color(theme::WARN));
                theme::mark(ui.ctx(), "ground:add:note", r.rect);
            }
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = ui.button(egui::RichText::new("Положить").strong());
            theme::mark(ui.ctx(), "ground:add:yes", b.rect);
            if b.clicked() {
                let upm = crate::tools::UNITS_PER_M as f64;
                let size = [squares_of(u.size_m[0]) as f64 * TILE, squares_of(u.size_m[1]) as f64 * TILE];
                actions.push(Action::GroundSel(crate::groundsel::GroundReq {
                    op: "add".into(),
                    place: Some(u.place.code().into()),
                    size: Some(size),
                    rise: Some(u.rise_m * upm),
                    ground: u.own.is_none().then(|| crate::app::newmap::GROUNDS.get(u.pick).map(|g| g.key.to_string())).flatten(),
                    material: u.own.clone(),
                    ..Default::default()
                }));
            }
            let m = ui.button("Указать мышью").on_hover_text("Контур земли пойдёт за мышью и прилипнет к краю соседней земли");
            theme::mark(ui.ctx(), "ground:add:mouse", m.rect);
            if m.clicked() {
                u.placing = true;
                u.ghost = None;
            }
            let c = ui.button("Отмена");
            theme::mark(ui.ctx(), "ground:add:no", c.rect);
            if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
        theme::mark(ui.ctx(), "ground:add:box", ui.min_rect());
    });
    if !open || close {
        u.open = false;
    }
    Ok(())
}

use crate::actions::Action;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::newmap::{NewMapReq, Spec, vmf_text};

    fn small() -> Doc {
        Doc::from_text("x.vmf".into(), vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap()).unwrap()
    }

    fn apply(d: &mut Doc, p: &AddPlan) {
        for (id, t, o) in &p.solids {
            match t {
                Some(t) if d.solid(*id).is_some() => d.put_solid(*id, Some(t.clone())).unwrap(),
                Some(t) => d.add_solid(*id, t.clone(), o.clone()).unwrap(),
                None => d.put_solid(*id, None).unwrap(),
            }
        }
        for (id, e) in &p.ents {
            d.put(*id, e.clone()).unwrap();
        }
    }

    fn want(place: Place, n: [usize; 2]) -> Want {
        Want { place, n, rise: 0.0, at: None, material: "NATURE/ROCKFLOOR001A".into(), alpha: 0.0 }
    }

    #[test]
    fn beside_grows_the_sky() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let base = pieces(&f).remove(0);
        let p = plan_ids(&mut d, &f, Some(&base), &want(Place::East, [2, 4])).unwrap();
        assert_eq!((p.lo, p.hi, p.z), ([2048.0, -1024.0], [3072.0, 1024.0], [-64.0, 0.0]));
        apply(&mut d, &p);
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 1);
        let s = f.shell.clone().unwrap();
        assert_eq!((s.lo[0], s.hi[0], s.lo[1], s.hi[1]), (-2048.0, 3072.0, -2048.0, 2048.0));
        // edge to edge at one height: one piece now
        assert_eq!(pieces(&f).len(), 1);
        // the same place again is refused
        let base = pieces(&f).remove(0);
        let mut w = want(Place::At, [1, 1]);
        w.at = Some([2048.0, 0.0]);
        assert!(plan_ids(&mut d, &f, Some(&base), &w).is_err());
    }

    #[test]
    fn ground_far_away_gets_a_sky_of_its_own() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let mut w = want(Place::At, [2, 2]);
        w.at = Some([9216.0, 0.0]);
        w.rise = 300.0;
        let p = plan_ids(&mut d, &f, None, &w).unwrap();
        assert!(p.island && !p.tier);
        assert_eq!((p.lo, p.z), ([9216.0, 0.0], [236.0, 300.0]));
        apply(&mut d, &p);
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 2);
        let (a, b) = (&f.shells[0], &f.shells[1]);
        assert!(!boxes_touch(outer(a.lo, a.hi), outer(b.lo, b.hi), GAP - 1.0));
        assert_eq!(pieces(&f).len(), 2);
        assert!(d.points().any(|(_, e)| e.class() == "info_teleport_destination"));
        // just over that sky there is no room for another one
        let top = f.shells.iter().find(|s| s.lo[0] > 4096.0).unwrap().hi[2];
        let mut w = want(Place::At, [1, 1]);
        w.at = Some([9216.0, 0.0]);
        w.rise = top + 100.0;
        let e = plan_ids(&mut d, &f, None, &w).unwrap_err();
        assert!(e.contains("Слишком близко"), "{e}");
    }

    #[test]
    fn beside_without_a_selection_joins_the_biggest_ground() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let p = plan_ids(&mut d, &f, biggest(&f).as_ref(), &want(Place::West, [1, 1])).unwrap();
        assert_eq!((p.lo[0], p.hi[0]), (-2560.0, -2048.0));
        assert!(p.lo[1] >= -2048.0 && p.hi[1] <= 2048.0, "{:?}", p.lo);
    }

    #[test]
    fn a_tier_below_is_a_box_of_its_own() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let base = pieces(&f).remove(0);
        let p = plan_ids(&mut d, &f, Some(&base), &want(Place::Below, [8, 8])).unwrap();
        assert!(p.tier);
        let (blo, bhi) = p.sky.unwrap();
        // under the old box's floor with walls and the gap between
        assert!(bhi[2] + WALL + GAP <= -64.0 - WALL, "{bhi:?}");
        assert!(blo[2] - WALL >= -bounds::LIMIT);
        apply(&mut d, &p);
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 2);
        let ps = pieces(&f);
        assert_eq!(ps.len(), 2);
        assert!(ps.iter().all(|p| p.shell.is_some()));
        assert_ne!(ps[0].shell, ps[1].shell);
        assert!(d.points().any(|(_, e)| e.class() == "info_teleport_destination" && e.get("targetname") == Some("tier2")));
        // the boxes never touch
        let (a, b) = (&f.shells[0], &f.shells[1]);
        assert!(!boxes_touch(outer(a.lo, a.hi), outer(b.lo, b.hi), GAP - 1.0));
        // tiers go on down until the engine's limit
        let mut n = 2;
        loop {
            let f = bounds::find(&d, &mut InfoCache::new());
            match plan_ids(&mut d, &f, None, &want(Place::Below, [8, 8])) {
                Ok(p) => {
                    apply(&mut d, &p);
                    n += 1;
                }
                Err(e) => {
                    assert!(e.contains("16 384"), "{e}");
                    break;
                }
            }
            assert!(n < 20);
        }
        assert!(n >= 4, "{n}");
    }

    #[test]
    fn a_crossing_joins_two_tiers() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let base = pieces(&f).remove(0);
        let p = plan_ids(&mut d, &f, Some(&base), &want(Place::Below, [4, 4])).unwrap();
        apply(&mut d, &p);
        let f = bounds::find(&d, &mut InfoCache::new());
        let ps = pieces(&f);
        let (a, b) = (&ps[0], &ps[1]);
        let (ents, solids) = link_plan(&mut d, a, b, &|p: &Piece, _, _| p.z[1]);
        assert_eq!((ents.len(), solids.len()), (2, 2));
        let dest = |name: &str| ents.iter().find_map(|(_, e)| e.as_ref().filter(|e| e.get("targetname") == Some(name)).and_then(|e| e.get("origin")).map(|o| o.split(' ').map(|v| v.parse::<f64>().unwrap()).collect::<Vec<_>>()));
        for (k, (_, text, owner)) in solids.iter().enumerate() {
            let SolidOwner::New { kv, .. } = owner else { panic!("a zone is a brush entity") };
            let aim = kv.iter().find(|(k, _)| k == "target").unwrap().1.clone();
            let o = dest(&aim).expect("aimed at an arrival point of the plan");
            // the arrival is on the other piece, on its ground, and not inside the zone there
            let other = if k == 0 { b } else { a };
            assert!(o[0] > other.lo[0] && o[0] < other.hi[0] && o[1] > other.lo[1] && o[1] < other.hi[1] && (o[2] - other.z[1] - 16.0).abs() < 0.5, "{o:?}");
            assert!(text.as_ref().unwrap().contains("TOOLS/TOOLSTRIGGER"));
        }
        let i = bounds::parse(solids[0].1.as_ref().unwrap()).unwrap();
        let SolidOwner::New { kv, .. } = &solids[1].2 else { unreachable!() };
        let o = dest(&kv.iter().find(|(k, _)| k == "target").unwrap().1).unwrap();
        assert!(!(o[0] >= i.lo[0] && o[0] <= i.hi[0] && o[1] >= i.lo[1] && o[1] <= i.hi[1]), "the way back does not land in the zone");
    }

    #[test]
    fn world_bounds_keep_off_a_tier() {
        let mut d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let base = pieces(&f).remove(0);
        let p = plan_ids(&mut d, &f, Some(&base), &want(Place::Above, [2, 2])).unwrap();
        apply(&mut d, &p);
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 2);
        let s = f.shell.clone().unwrap();
        let up = f.shells.iter().find(|o| o.lo[2] > s.hi[2]).unwrap().clone();
        // the tier above sits a gap over the sky: raising it stays put and says why
        let b = bounds::fit(&f, [s.lo[0], s.lo[1]], [s.hi[0], s.hi[1]], bounds::LIMIT).unwrap();
        assert_eq!(b.top, s.hi[2]);
        assert!(b.top + s.wall + GAP <= up.lo[2] - up.wall, "{} {:?}", b.top, up.lo);
        assert!(b.note.unwrap().contains("ярус"));
        // lowering it is still free
        let b = bounds::fit(&f, [s.lo[0], s.lo[1]], [s.hi[0], s.hi[1]], s.hi[2] - 512.0).unwrap();
        assert_eq!((b.top, b.note), (s.hi[2] - 512.0, None));
        // under it the map still grows freely to the side
        let b = bounds::fit(&f, [s.lo[0] - 2048.0, s.lo[1]], [s.hi[0], s.hi[1]], s.hi[2]).unwrap();
        assert_eq!((b.lo[0], b.note), (s.lo[0] - 2048.0, None));
    }

    #[test]
    fn world_bounds_keep_off_a_box_beside() {
        // a second sky box east of the main one at the same height, as an older map may have
        let mut d = small();
        let nl = d.line_break();
        for (a, z, mat) in crate::app::newmap::shell_boxes([4608.0, -1024.0, -64.0], [6656.0, 1024.0, 2048.0]) {
            let sid = d.alloc_id();
            let sides: Vec<u64> = (0..6).map(|_| d.alloc_id()).collect();
            d.add_solid(sid, crate::water::box_text(sid, &sides, a, z, mat, nl).replace("TOOLS/TOOLSNODRAW", mat), SolidOwner::World).unwrap();
        }
        let f = bounds::find(&d, &mut InfoCache::new());
        assert_eq!(f.shells.len(), 2);
        let s = f.shell.clone().unwrap();
        assert_eq!(s.hi[0], 2048.0);
        // east stops a gap short of it; north is free
        let b = bounds::fit(&f, [s.lo[0], s.lo[1]], [9000.0, s.hi[1]], s.hi[2]).unwrap();
        assert_eq!(b.hi[0], 4096.0);
        assert!(b.note.unwrap().contains("ярус"));
        let b = bounds::fit(&f, [s.lo[0], s.lo[1]], [s.hi[0], s.hi[1] + 1024.0], s.hi[2]).unwrap();
        assert_eq!((b.hi[1], b.note), (s.hi[1] + 1024.0, None));
        let b = bounds::fit(&f, [s.lo[0] - 4096.0, s.lo[1]], [s.hi[0], s.hi[1]], s.hi[2]).unwrap();
        assert_eq!((b.lo[0], b.note), (s.lo[0] - 4096.0, None));
    }

    #[test]
    fn one_square_tier_still_lands_outside_its_zone() {
        let p = Piece { ids: vec![1], tiles: Vec::new(), lo: [0.0, 0.0], hi: [TILE, TILE], z: [-64.0, 0.0], shell: Some(0) };
        let (z, at) = crossing_spots(&p);
        assert!(z[0] >= p.lo[0] && z[0] + ZONE <= p.hi[0] && z[1] >= p.lo[1] && z[1] + ZONE <= p.hi[1]);
        assert!(at[0] > z[0] + ZONE + 32.0 || at[1] > z[1] + ZONE + 32.0, "{z:?} {at:?}");
        assert!(at[0] < p.hi[0] && at[1] < p.hi[1]);
    }

    #[test]
    fn the_mouse_sticks_to_an_edge() {
        let d = small();
        let f = bounds::find(&d, &mut InfoCache::new());
        let all = pieces(&f);
        // a little off the east edge, a little low, a little north of the corner
        let (lo, z, stuck) = stick(&all, [2048.0 + 700.0, 1700.0, -90.0], [1024.0, 1024.0]);
        assert_eq!(lo[0], 2048.0, "onto the edge");
        assert_eq!(lo[1], 1024.0, "the corner onto the corner");
        assert_eq!(z, 0.0, "at the ground's height");
        assert_eq!(stuck.len(), 1);
        // far away nothing sticks
        let (_, z, stuck) = stick(&all, [9000.0, 9000.0, 500.0], [1024.0, 1024.0]);
        assert!(stuck.is_empty() && z == 500.0);
    }
}
