//! A plain block taken by «Строить» as the part it already is in shape: a standing slab as a wall, a lying
//! one as a floor. While a «Строить» tool points at such a block (or has it picked) it stands in
//! `BuiltCache::parts` as a part under an entity id of its own range; whatever the tool then does replaces
//! the block by the real part in that same undo step (`commit` drops the solids of every part it rewrites).
//! A block of another shape stays a block: the tools that need a recipe say why, the cutting tools still
//! work on it.

use bevy::prelude::*;

use super::edit::{as_wall, FLAT};
use super::geom::{self, V2};
use super::parts::{Built, Part, Slab};
use super::{BuildUi, BuiltCache, Found};
use crate::doc::SolidOwner;
use crate::editor::Editor;

/// Entity ids of blocks standing in as parts: past every id a map gets and past `house::FAKE`'s range.
pub const PLAIN: u64 = 1 << 61;

pub fn is_plain(ent: u64) -> bool {
    ent >= PLAIN
}

fn ent_of(sid: u64) -> u64 {
    PLAIN + sid
}

/// The thickest block taken as a floor.
const SLAB_MAX: f64 = 64.0;

/// A lying block wider than this is ground, not a floor.
const GROUND_W: f64 = 1536.0;

/// Whose block it may be: a block of the world or of a `func_detail`. A block of a door, a trigger or water
/// is that thing's shape and stays it.
fn plain_owner(ed: &Editor, sid: u64) -> Result<(), String> {
    match ed.doc.solid_owner(sid) {
        Some(SolidOwner::World) => Ok(()),
        Some(o) => {
            let kv = ed.doc.owner_kv(o).unwrap_or_default();
            if kv.iter().any(|(k, _)| k == super::parts::KEY) {
                return Err("это уже часть постройки".into());
            }
            match kv.iter().find(|(k, _)| k == "classname").map(|(_, c)| c.as_str()) {
                Some("func_detail") => Ok(()),
                Some(c) => Err(format!("это блок сущности {c}, а не простой блок")),
                None => Err("это блок сущности, а не простой блок".into()),
            }
        }
        None => Err("нет такого блока".into()),
    }
}

/// A lying slab: flat top and bottom, upright sides round a convex outline, thinner than it is wide.
fn as_slab(ed: &Editor, sid: u64) -> Result<Slab, String> {
    let text = ed.doc.solid(sid).ok_or("нет такого блока")?;
    let solid = crate::brushedit::parse(text).ok_or("блок не читается")?;
    if solid.sides.iter().any(|s| s.dispinfo.is_some()) {
        return Err("это рельеф".into());
    }
    let (faces, _) = crate::brush::solid_faces(&solid);
    let top: Vec<_> = faces.iter().filter(|f| f.normal[2] > 0.999).collect();
    let bot: Vec<_> = faces.iter().filter(|f| f.normal[2] < -0.999).collect();
    if top.len() != 1 || bot.len() != 1 || faces.len() != top.len() + bot.len() + faces.iter().filter(|f| f.normal[2].abs() < 1e-3).count() {
        return Err("у блока наклонные грани".into());
    }
    let z1 = top[0].verts.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
    let z0 = bot[0].verts.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
    let mut poly: Vec<V2> = top[0].verts.iter().map(|v| [v[0], v[1]]).collect();
    if !geom::is_convex_ccw(&poly) {
        poly.reverse();
    }
    if !geom::is_convex_ccw(&poly) {
        return Err("основание блока не выпуклое".into());
    }
    let (lo, hi) = poly.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
    // the ground of a map is a lying slab too, only far wider than any floor
    if (hi[0] - lo[0]).max(hi[1] - lo[1]) > GROUND_W {
        return Err(FLAT.into());
    }
    let t = z1 - z0;
    if t > SLAB_MAX || t * 2.0 > (hi[0] - lo[0]).min(hi[1] - lo[1]) {
        return Err(format!("блок толще {SLAB_MAX:.0} ед. или узкий для пола"));
    }
    let mat = |i: usize| solid.sides.get(i).map(|s| s.material.clone()).unwrap_or_else(|| geom::NODRAW.to_string());
    let rim = faces.iter().find(|f| f.normal[2].abs() < 1e-3).map_or_else(|| geom::NODRAW.to_string(), |f| mat(f.side_index));
    let fix = |v: f64| (v * 1000.0).round() / 1000.0;
    Ok(Slab {
        kind: "floor".into(),
        poly: poly.iter().map(|p| [fix(p[0]), fix(p[1])]).collect(),
        z0: fix(z0),
        z1: fix(z1),
        top: mat(top[0].side_index),
        bottom: mat(bot[0].side_index),
        rim,
        holes: vec![],
        ladders: vec![],
    })
}

/// The part block `sid` is in shape, or why it is none.
pub fn part_of(world: &World, sid: u64) -> Result<Built, String> {
    plain_owner(world.resource::<Editor>(), sid)?;
    match as_wall(world, sid) {
        Ok(w) => Ok(Built { part: Part::Wall(w), group: None }),
        Err(wall_why) => match as_slab(world.resource::<Editor>(), sid) {
            Ok(s) => Ok(Built { part: Part::Slab(s), group: None }),
            Err(e) if e == FLAT => Err(e),
            Err(_) => Err(wall_why),
        },
    }
}

/// The plain block under the ray, when a part of «Строить» is not nearer, and whether the ray meets it on
/// its top or bottom.
pub fn block_under(world: &World, o: [f64; 3], d: [f64; 3]) -> Option<(u64, bool)> {
    let (sid, t) = world.get_resource::<crate::brushes::Brushes>()?.pick_ray(o, d)?;
    let owned = world.resource::<BuiltCache>().parts.iter().any(|f| !is_plain(f.ent) && f.solids.contains(&sid));
    if owned {
        return None;
    }
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let flat = world.resource::<Editor>().doc.solid(sid).and_then(crate::brushedit::parse).is_some_and(|s| {
        let (faces, _) = crate::brush::solid_faces(&s);
        let off = |f: &&crate::brush::Face| (f.normal[0] * (p[0] - f.verts[0][0]) + f.normal[1] * (p[1] - f.verts[0][1]) + f.normal[2] * (p[2] - f.verts[0][2])).abs();
        faces.iter().min_by(|a, b| off(a).total_cmp(&off(b))).is_some_and(|f| f.normal[2].abs() > 0.999)
    });
    Some((sid, flat))
}

/// Puts the blocks `sids` in the parts as what they are in shape (the ones that are none are left out),
/// with the block picked on the card kept as well. Returns why the first of `sids` is none.
pub fn track(world: &mut World, sids: &[u64], side_on: bool) -> Option<String> {
    let picked = world.resource::<BuildUi>().sel.as_ref().map(|s| s.ent).filter(|e| is_plain(*e)).map(|e| e - PLAIN);
    let mut want: Vec<u64> = sids.iter().copied().chain(picked).collect();
    want.sort();
    want.dedup();
    let mut have: Vec<u64> = world.resource::<BuiltCache>().parts.iter().filter(|f| is_plain(f.ent)).map(|f| f.ent - PLAIN).collect();
    have.sort();
    if have != want {
        // a floor-shaped block seen from its edge is a lintel or a shelf to the pointer, not a floor
        let add: Vec<Found> = want
            .iter()
            .filter_map(|s| part_of(world, *s).ok().map(|b| Found { ent: ent_of(*s), solids: vec![*s], built: b }))
            .filter(|f| !(side_on && sids.first() == f.solids.first() && matches!(f.built.part, Part::Slab(_))))
            .collect();
        let mut c = world.resource_mut::<BuiltCache>();
        c.parts.retain(|f| !is_plain(f.ent));
        c.parts.extend(add);
    }
    let first = *sids.first()?;
    if world.resource::<BuiltCache>().parts.iter().any(|f| f.ent == ent_of(first)) {
        None
    } else {
        Some(part_of(world, first).err().unwrap_or_else(|| "блок лежит плашмя: люк в нём ставится сверху или снизу".into()))
    }
}
/// Block `ent` stands in as its part now, for a request that names it.
pub fn ensure(world: &mut World, ent: u64) {
    if is_plain(ent) && !world.resource::<BuiltCache>().parts.iter().any(|f| f.ent == ent) {
        let add: Vec<Found> = part_of(world, ent - PLAIN).ok().map(|b| Found { ent, solids: vec![ent - PLAIN], built: b }).into_iter().collect();
        world.resource_mut::<BuiltCache>().parts.extend(add);
    }
}

/// Puts back after a refresh of the cache the blocks that stood in as parts, when they are still there.
pub fn keep(world: &mut World, had: Vec<u64>) {
    if had.is_empty() {
        return;
    }
    // outside the tools that point at blocks a block is a block again
    if !matches!(world.resource::<BuildUi>().kind, super::Kind::Opening | super::Kind::Edit) {
        return;
    }
    let add: Vec<Found> = had.into_iter().filter(|s| world.resource::<Editor>().doc.solid(*s).is_some()).filter_map(|s| part_of(world, s).ok().map(|b| Found { ent: ent_of(s), solids: vec![s], built: b })).collect();
    world.resource_mut::<BuiltCache>().parts.extend(add);
}

/// A door, window or arch of the card's size cut straight through block `sid` where the ray meets it, for a
/// block no wall can stand for: the hole is plain geometry, found again and moved on the block's card.
pub fn cut_req(world: &World, sid: u64, o: [f64; 3], d: [f64; 3], w: f64, h: f64, z0: f64, arch: bool) -> Result<crate::brushes::BrushReq, String> {
    let (b, ed) = (world.resource::<crate::brushes::Brushes>(), world.resource::<Editor>());
    let text = ed.doc.solid(sid).ok_or("нет такого блока")?;
    let solid = crate::brushedit::parse(text).ok_or("блок не читается")?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (_, t) = b.ray(o, d, &Default::default(), false).filter(|x| x.0 == sid).ok_or("наведите на блок")?;
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let face = faces
        .iter()
        .filter(|f| dot(f.normal, d) < 0.0)
        .min_by(|a, b| (dot(a.normal, p) - dot(a.normal, a.verts[0])).abs().total_cmp(&(dot(b.normal, p) - dot(b.normal, b.verts[0])).abs()))
        .ok_or("наведите на блок")?;
    let back = faces.iter().any(|g| dot(g.normal, face.normal) < -0.9999);
    let f = crate::cutout::frame_of(text, face.normal).ok_or(if face.normal[2].abs() > 1e-4 {
        "дверь и окно ставятся в отвесную грань; люк — в лежачий блок не толще 64 ед."
    } else if !back {
        "напротив этой грани у блока нет грани вровень — сквозной проём вышел бы косым; дыру на глубину сделает «Отверстие…» на карточке блока"
    } else {
        "блок толще 256 ед. — насквозь его не прорезать"
    })?;
    let (lo, hi, _) = crate::cutout::extent(b, ed, sid, &f).ok_or("блок не читается")?;
    let u = f.uv(p)[0].round();
    let (u0, u1) = (u - (w / 2.0).round(), u + (w / 2.0).round());
    let v0 = (lo[1] + z0).round();
    let m = crate::cutout::MARGIN;
    if u0 < lo[0] + m || u1 > hi[0] - m || v0 + h > hi[1] - m {
        return Err(format!("блок мал для проёма {w:.0} × {h:.0} ед.: уменьшите проём на карточке"));
    }
    Ok(crate::brushes::BrushReq {
        op: "cut_add".into(),
        brush: Some(sid),
        normal: Some(f.n),
        lo: Some(f.at([u0, v0], f.front)),
        hi: Some(f.at([u1, v0 + h], f.front)),
        shape: Some(if arch { "arch" } else { "rect" }.into()),
        sides: Some(0),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_ids_stay_clear_of_the_map_and_of_the_house_preview() {
        assert!(is_plain(ent_of(1)) && !is_plain(1 << 60) && !is_plain(4_000_000));
        assert_eq!(ent_of(90001) - PLAIN, 90001);
    }
}
