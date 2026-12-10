//! «Состыковать»: one set of blocks gives way to another. Every brush of the giving set is cut by the
//! planes of each brush of the other it reaches into, and only what lies outside them stays, so the two
//! meet along the other's surface and neither enters the other.
//!
//! A brush is cut by the plane whose outside part is the largest first: the bulk of the brush comes off in
//! one piece and the later cuts only split what lies round the overlap, so the untouched part of the brush
//! is not carved along the other's planes running on past it. Neighbouring pieces of one brush that
//! together make a convex block are joined back. Sides that were not cut keep their text (material,
//! texture axes) as it was; a side on a seam takes the look of the brush's side facing most its way, with
//! its texture laid on the world grid.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;

use crate::brush::{self, V3};
use crate::brushedit;
use crate::brushes::{BrushReq, BrushSel, Brushes, SolidChange};
use crate::doc::Ent;
use crate::editor::Editor;
use crate::reshape::{self, Refusal};

const EPS: f64 = 0.01;

/// Pieces thinner than this are dropped: vbsp would drop them or split them badly.
pub const THIN: f64 = 1.0;
/// Dropped thin pieces may add up to this share of the giving brushes' volume; past it the join is refused.
const THIN_SHARE: f64 = 0.05;
/// Two roads whose surfaces stand further apart than this in height where they overlap are not joined: the
/// seam would be a step a car hits.
pub const ROAD_STEP: f64 = 4.0;
/// How high over a road's top its kerbs and raised bands may stand (BAND_RISE reaches 96).
const KERB_CLEAR: f64 = 128.0;

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Box round a brush's corners.
pub fn bounds(text: &str) -> Option<(V3, V3)> {
    let c = reshape::corners(text);
    if c.is_empty() {
        return None;
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &c {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

fn boxes_meet(a: &(V3, V3), b: &(V3, V3)) -> bool {
    (0..3).all(|k| a.0[k] < b.1[k] - EPS && b.0[k] < a.1[k] - EPS)
}

fn boxes_touch(a: &(V3, V3), b: &(V3, V3)) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] + EPS && b.0[k] <= a.1[k] + EPS)
}

/// The faces of the block `a` and `b` share, when they share a volume: each face as its corners.
pub fn common(a: &str, b: &str) -> Option<Vec<Vec<V3>>> {
    let mut sides = brushedit::side_kvs(a);
    sides.extend(brushedit::side_kvs(b));
    let t = reshape::with_sides(a, &sides);
    let solid = brushedit::parse(&t)?;
    let (faces, _) = brush::solid_faces(&solid);
    let faces: Vec<Vec<V3>> = faces.into_iter().filter(|f| f.verts.len() >= 3).map(|f| f.verts).collect();
    if faces.len() < 4 {
        return None;
    }
    (reshape::volume(&t).unwrap_or(0.0) > 0.01).then_some(faces)
}

/// The volume `a` and `b` share, cubic units.
#[cfg(test)]
pub fn common_volume(a: &str, b: &str) -> f64 {
    let mut sides = brushedit::side_kvs(a);
    sides.extend(brushedit::side_kvs(b));
    let t = reshape::with_sides(a, &sides);
    if brushedit::parse(&t).is_none() {
        return 0.0;
    }
    match common(a, b) {
        Some(_) => reshape::volume(&t).unwrap_or(0.0),
        None => 0.0,
    }
}

/// The pieces of `text` outside `cutter`, cut largest part first. Ok(None) when the two do not overlap.
pub fn trim(text: &str, cutter: &str, fresh: &mut dyn FnMut() -> u64) -> Result<Option<Vec<String>>, Refusal> {
    if brushedit::has_disp(text) || brushedit::has_disp(cutter) {
        return Err(Refusal::NoBrush);
    }
    let solid = brushedit::parse(text).ok_or(Refusal::NoBrush)?;
    let (_, own) = brush::solid_faces(&solid);
    let cut = brushedit::parse(cutter).ok_or(Refusal::NoBrush)?;
    let (_, planes) = brush::solid_faces(&cut);
    let cut_sides = brushedit::side_kvs(cutter);
    let sides = brushedit::side_kvs(text);
    // a side lying on the cutter's plane, looking `n` way, in the solid's own material
    let side_on = |p: &[String; 3], n: V3, flip: bool, fresh: &mut dyn FnMut() -> u64| -> Vec<(String, String)> {
        let like = own.iter().enumerate().filter_map(|(i, o)| o.as_ref().map(|o| (i, dot(o.n, n)))).max_by(|x, y| x.1.total_cmp(&y.1)).map(|(i, _)| i).unwrap_or(0);
        let mut kv = sides[like].clone();
        let get = |k: &str| kv.iter().find(|(kk, _)| kk == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (u, v) = reshape::world_axes(n, &get("uaxis"), &get("vaxis"));
        // swapping two points turns the plane round
        let plane = if flip { format!("{} {} {}", p[0], p[2], p[1]) } else { format!("{} {} {}", p[0], p[1], p[2]) };
        let id = fresh();
        for (k, val) in kv.iter_mut() {
            match k.as_str() {
                "id" => *val = id.to_string(),
                "plane" => *val = plane.clone(),
                "uaxis" => *val = u.clone(),
                "vaxis" => *val = v.clone(),
                "rotation" => *val = "0".into(),
                _ => {}
            }
        }
        kv
    };
    let mut todo: Vec<(V3, f64, [String; 3])> = Vec::new();
    for (pl, kv) in planes.iter().zip(&cut_sides) {
        let Some(pl) = pl else { continue };
        let Some(ptext) = kv.iter().find(|(k, _)| k == "plane").map(|(_, v)| v.clone()) else { continue };
        let pts: Vec<String> = ptext.split(')').map(|s| s.trim().trim_start_matches('(').trim()).filter(|s| !s.is_empty()).map(|s| format!("({s})")).collect();
        let Ok(p) = <[String; 3]>::try_from(pts) else { return Err(Refusal::NoBrush) };
        todo.push((pl.n, pl.d, p));
    }
    let mut rest = text.to_string();
    let mut pieces: Vec<String> = Vec::new();
    loop {
        let c = reshape::corners(&rest);
        let mut cuts: Vec<usize> = Vec::new();
        for (k, (n, d, _)) in todo.iter().enumerate() {
            let s: Vec<f64> = c.iter().map(|q| dot(*n, *q) - d).collect();
            if s.iter().all(|x| *x >= -EPS) {
                // what is left lies outside this plane, the pieces so far outside the cutter: no overlap
                return Ok(None);
            }
            if s.iter().any(|x| *x > EPS) {
                cuts.push(k);
            }
        }
        if cuts.is_empty() {
            break;
        }
        let mut best: Option<(usize, String, f64)> = None;
        for k in cuts {
            let (n, _, p) = &todo[k];
            let outside = side_on(p, [-n[0], -n[1], -n[2]], true, fresh);
            let Some(piece) = reshape::with_extra_side(&rest, outside) else { continue };
            let v = reshape::volume(&piece).unwrap_or(0.0);
            if best.as_ref().is_none_or(|b| v > b.2) {
                best = Some((k, piece, v));
            }
        }
        let Some((k, piece, _)) = best else { return Err(Refusal::Flat) };
        let (n, _, p) = todo.remove(k);
        let inside = side_on(&p, n, false, fresh);
        pieces.push(piece);
        match reshape::with_extra_side(&rest, inside) {
            Some(r) => rest = r,
            // the rest was only a sliver along this plane
            None => break,
        }
    }
    Ok(Some(pieces))
}

/// Pieces of one brush joined back where two together make one convex block, then those thinner than
/// [`THIN`] dropped: the pieces kept, how many were dropped and their volume.
pub(crate) fn tidy(mut ps: Vec<String>, fresh: &mut dyn FnMut() -> u64) -> (Vec<String>, usize, f64) {
    loop {
        let bx: Vec<Option<(V3, V3)>> = ps.iter().map(|t| bounds(t)).collect();
        let mut joined = None;
        'o: for i in 0..ps.len() {
            for j in i + 1..ps.len() {
                let (Some(a), Some(b)) = (&bx[i], &bx[j]) else { continue };
                if !boxes_touch(a, b) {
                    continue;
                }
                if let Ok(m) = reshape::merge(&[ps[i].clone(), ps[j].clone()], &mut *fresh) {
                    joined = Some((i, j, m));
                    break 'o;
                }
            }
        }
        let Some((i, j, m)) = joined else { break };
        ps[i] = m;
        ps.remove(j);
    }
    let mut keep = Vec::with_capacity(ps.len());
    let (mut thin, mut vol) = (0, 0.0);
    for p in ps {
        if reshape::thickness(&p) < THIN {
            thin += 1;
            vol += reshape::volume(&p).unwrap_or(0.0);
        } else {
            keep.push(p);
        }
    }
    (keep, thin, vol)
}

/// What a join does to the brushes it changes.
#[derive(Default, Debug)]
pub struct Outcome {
    /// Brush id and the pieces it becomes (none: it goes); the first piece keeps the brush's id and side ids.
    pub changed: Vec<(u64, Vec<String>)>,
    pub thin: usize,
    pub thin_volume: f64,
    /// Volume of the changed brushes before the join.
    pub before: f64,
}

/// Each layer gives way to every layer before it: its brushes are cut by the brushes of those layers as
/// they stand after their own cuts. `layers[0]` stays as it is.
pub fn give_way(layers: &[Vec<(u64, String)>], fresh: &mut dyn FnMut() -> u64) -> Result<Outcome, Refusal> {
    give_way_lifted(layers, &[], fresh)
}

/// The same, with layer `k` cutting the layers after it as if it reached `lift[k]` higher: a road's surface
/// takes away the kerb standing over it whole, not only up to the surface's own top.
pub fn give_way_lifted(layers: &[Vec<(u64, String)>], lift: &[f64], fresh: &mut dyn FnMut() -> u64) -> Result<Outcome, Refusal> {
    let mut out = Outcome::default();
    // what each earlier layer is after its cuts, with boxes
    let mut done: Vec<(String, (V3, V3))> = Vec::new();
    for (li, layer) in layers.iter().enumerate() {
        let mut now: Vec<(String, (V3, V3))> = Vec::new();
        for (id, text) in layer {
            let Some(bx) = bounds(text) else { return Err(Refusal::NoBrush) };
            if li == 0 {
                now.push((text.clone(), bx));
                continue;
            }
            let mut pieces = vec![text.clone()];
            let mut cut = false;
            for (k, kb) in &done {
                if !boxes_meet(&bx, kb) {
                    continue;
                }
                let mut next = Vec::with_capacity(pieces.len());
                for p in pieces {
                    let pb = bounds(&p);
                    if pb.as_ref().is_some_and(|pb| !boxes_meet(pb, kb)) {
                        next.push(p);
                        continue;
                    }
                    match trim(&p, k, fresh)? {
                        None => next.push(p),
                        Some(ps) => {
                            cut = true;
                            next.extend(ps);
                        }
                    }
                }
                pieces = next;
            }
            if !cut {
                now.push((text.clone(), bx));
                continue;
            }
            out.before += reshape::volume(text).unwrap_or(0.0);
            let (pieces, thin, vol) = tidy(pieces, fresh);
            out.thin += thin;
            out.thin_volume += vol;
            for p in &pieces {
                if let Some(b) = bounds(p) {
                    now.push((p.clone(), b));
                }
            }
            out.changed.push((*id, pieces));
        }
        let up = lift.get(li).copied().unwrap_or(0.0);
        if up > 0.0 {
            // the piece and its copy raised: their hull is the piece drawn straight up
            for (p, b) in now.iter_mut() {
                // each column of corners from its lowest to its highest raised: a corner left in the middle of a
                // side would not be a corner of the hull
                let mut cols: Vec<(f64, f64, f64, f64)> = Vec::new();
                for c in reshape::corners(p) {
                    match cols.iter_mut().find(|k| (k.0 - c[0]).abs() < EPS && (k.1 - c[1]).abs() < EPS) {
                        Some(k) => {
                            k.2 = k.2.min(c[2]);
                            k.3 = k.3.max(c[2]);
                        }
                        None => cols.push((c[0], c[1], c[2], c[2])),
                    }
                }
                let cs: Vec<V3> = cols.iter().flat_map(|k| [[k.0, k.1, k.2], [k.0, k.1, k.3 + up]]).collect();
                if let Some(s) = reshape::solid_from_points(&cs, "TOOLS/TOOLSNODRAW", &mut *fresh) {
                    b.1[2] += up;
                    *p = s;
                }
            }
        }
        done.extend(now);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------
// in the editor

/// The selected brushes as things: the brushes of one entity are one thing, a world brush is one by itself.
pub fn objects(ed: &Editor, ids: &BTreeSet<u64>) -> Vec<Vec<u64>> {
    let mut by: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    let mut out = Vec::new();
    for id in ids {
        match ed.doc.solid_owner(*id).and_then(|o| o.entity()) {
            Some(e) => by.entry(e).or_default().push(*id),
            None => out.push(vec![*id]),
        }
    }
    out.extend(by.into_values());
    out.sort_by_key(|o| o[0]);
    out
}

/// The thing that gives way and the rest: the thing of the brush picked last (or chosen with «Поменять»).
pub fn sides_of(world: &World, ids: &BTreeSet<u64>, giver: Option<u64>) -> Option<(Vec<u64>, Vec<u64>)> {
    let ed = world.resource::<Editor>();
    let objs = objects(ed, ids);
    if objs.len() < 2 {
        return None;
    }
    let g = giver.filter(|g| ids.contains(g)).or_else(|| world.resource::<BrushSel>().cutter(world.resource::<Brushes>()))?;
    let give = objs.iter().find(|o| o.contains(&g))?.clone();
    let keep: Vec<u64> = ids.iter().copied().filter(|i| !give.contains(i)).collect();
    Some((give, keep))
}

/// The thing after the giver's, for «Поменять».
pub fn next_giver(world: &World) -> Option<u64> {
    let s = world.resource::<BrushSel>();
    let ed = world.resource::<Editor>();
    let objs = objects(ed, &s.ids);
    if objs.len() < 2 {
        return None;
    }
    let cur = s.cutter(world.resource::<Brushes>())?;
    let k = objs.iter().position(|o| o.contains(&cur))?;
    Some(objs[(k + 1) % objs.len()][0])
}

/// The road (its record) every one of `ids` is a piece of, if they are all of one road.
fn road_of(ed: &Editor, ids: &[u64]) -> Option<u64> {
    let set: BTreeSet<u64> = ids.iter().copied().collect();
    let own = crate::shape::owners(ed, &set);
    let [(rec, pieces)] = own.as_slice() else { return None };
    (ids.iter().all(|i| pieces.contains(i)) && crate::shape::record_of(ed, *rec).is_some_and(|r| r.1.what == crate::shape::What::Road)).then_some(*rec)
}

/// The top of a road piece over (x, y), when (x, y) lies over it.
fn top_over(text: &str, x: f64, y: f64) -> Option<f64> {
    let solid = brushedit::parse(text)?;
    let (faces, _) = brush::solid_faces(&solid);
    let f = faces.iter().filter(|f| f.normal[2] > 0.5 && f.verts.len() >= 3).max_by(|a, b| a.normal[2].total_cmp(&b.normal[2]))?;
    let n = f.verts.len();
    let cross2 = |a: V3, b: V3| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
    let ccw = (0..n).all(|i| cross2(f.verts[i], f.verts[(i + 1) % n]) >= -1e-6);
    let cw = (0..n).all(|i| cross2(f.verts[i], f.verts[(i + 1) % n]) <= 1e-6);
    if !ccw && !cw {
        return None;
    }
    let d = dot(f.normal, f.verts[0]);
    Some((d - f.normal[0] * x - f.normal[1] * y) / f.normal[2])
}

/// How far apart two roads' surfaces stand where one lies over the other: the largest gap at the giving
/// road's top corners over the other.
fn road_step(keep: &[String], give: &[String]) -> f64 {
    let mut worst: f64 = 0.0;
    for g in give {
        let cs = reshape::corners(g);
        let top = cs.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        for p in cs.iter().filter(|p| p[2] > top - 64.0) {
            // only the top corners: those over the road's own top plane
            let Some(z) = top_over(g, p[0], p[1]) else { continue };
            if (z - p[2]).abs() > 0.05 {
                continue;
            }
            for k in keep {
                if let Some(kz) = top_over(k, p[0], p[1]) {
                    worst = worst.max((kz - p[2]).abs());
                }
            }
        }
    }
    worst
}

/// A join worked out and ready to apply in one step.
pub struct Plan {
    pub solids: Vec<SolidChange>,
    /// Entities that change with it: the records of roads that became plain blocks.
    pub ents: Vec<(u64, Option<Ent>)>,
    /// Brush entities that take `rh_cut`, so a click still takes the whole former road.
    pub whole: Vec<u64>,
    /// Every brush of both things after the join.
    pub ids: Vec<u64>,
    pub made: usize,
    pub gone: usize,
    pub thin: usize,
    pub notice: Option<String>,
}

fn refusal_words(r: Refusal) -> String {
    match r {
        Refusal::NoBrush => "Состыковать можно только блоки — землю (рельеф) нельзя".into(),
        Refusal::Flat => "Состыковать не вышло: блок стал бы плоским — сдвиньте его по сетке".into(),
        r => format!("Состыковать не вышло: {}", r.text()),
    }
}

pub const PICK_TWO: &str = "Состыковать: выберите два блока — первый {mouse:left}, второй Shift + {mouse:left}";
const PICK_TWO_REACH: &str = "Дотянуть: выберите два блока — первый {mouse:left}, второй Shift + {mouse:left}";

/// «Состыковать»: the thing picked last gives way to the rest of the selection.
pub fn plan(world: &mut World, r: &BrushReq) -> Result<Plan, String> {
    let sel: BTreeSet<u64> = r.ids.clone().map(|v| v.into_iter().collect()).unwrap_or_else(|| world.resource::<BrushSel>().ids.clone());
    let Some((give, keep)) = sides_of(world, &sel, r.brush) else { return Err(crate::cmds::fill(PICK_TWO)) };
    let ed = world.resource::<Editor>();
    let text = |id: &u64| ed.doc.solid(*id).map(str::to_string).ok_or_else(|| format!("{id}: no such brush"));
    let mut gt = Vec::new();
    for id in &give {
        gt.push((*id, text(id)?));
    }
    let mut kt = Vec::new();
    for id in &keep {
        kt.push((*id, text(id)?));
    }
    if gt.iter().chain(&kt).any(|(_, t)| brushedit::has_disp(t)) {
        return Err(refusal_words(Refusal::NoBrush));
    }
    let (rg, rk) = (road_of(ed, &give), road_of(ed, &keep));
    let roads = rg.is_some() && rk.is_some() && rg != rk;
    let layers: Vec<Vec<(u64, String)>> = if roads {
        let part = |id: u64| crate::shape::road_part(ed, id).map_or("road", |p| p.1);
        let split = |v: &[(u64, String)]| -> (Vec<(u64, String)>, Vec<(u64, String)>) { v.iter().cloned().partition(|(id, _)| part(*id) == "road") };
        let (ks, ke) = split(&kt);
        let (gs, ge) = split(&gt);
        let step = road_step(&ks.iter().map(|x| x.1.clone()).collect::<Vec<_>>(), &gs.iter().map(|x| x.1.clone()).collect::<Vec<_>>());
        if step > ROAD_STEP {
            return Err(format!(
                "Дороги на стыке стоят на разной высоте (до {} ед.) — машина ударилась бы о ступеньку. Поднимите или опустите точки одной из них у стыка и состыкуйте снова",
                step.round()
            ));
        }
        vec![ks, gs, ke, ge]
    } else {
        vec![kt.clone(), gt.clone()]
    };
    // a kerb or a raised band stands at most this far over the road: the surfaces clear it away above them
    let lift: Vec<f64> = if roads { vec![KERB_CLEAR, KERB_CLEAR] } else { Vec::new() };
    let mut temp = 3_000_000_000u64;
    let mut fresh = || {
        temp += 1;
        temp
    };
    let out = give_way_lifted(&layers, &lift, &mut fresh).map_err(refusal_words)?;
    if out.changed.is_empty() {
        let touch = gt.iter().any(|(_, g)| kt.iter().any(|(_, k)| bounds(g).zip(bounds(k)).is_some_and(|(a, b)| boxes_touch(&a, &b))));
        return Err(if touch {
            "Состыковать: блоки не заходят друг в друга — они уже стоят встык или только касаются".into()
        } else {
            "Состыковать: блоки не заходят друг в друга — придвиньте один так, чтобы он заходил в другой".into()
        });
    }
    if out.thin_volume > THIN_SHARE * out.before.max(1.0) {
        return Err("Состыковать: остались бы обрезки тоньше единицы — сдвиньте блок по сетке и попробуйте снова".into());
    }
    let changed: BTreeMap<u64, &Vec<String>> = out.changed.iter().map(|(id, p)| (*id, p)).collect();
    let give_left: usize = give.iter().map(|id| changed.get(id).map_or(1, |p| p.len())).sum();
    if give_left == 0 {
        return Err("Состыковать: уступающий блок целиком внутри другого — он бы пропал. Нажмите «Поменять» или «Вычесть»".into());
    }
    // a road that loses its line: its record goes, its pieces stay one thing a click takes whole
    let mut ents = Vec::new();
    let mut whole = Vec::new();
    let mut lost: Vec<&'static str> = Vec::new();
    let changed_owners: BTreeSet<u64> = changed.keys().filter_map(|id| ed.doc.solid_owner(*id).and_then(|o| o.entity())).collect();
    for rec in [rk, rg].into_iter().flatten() {
        let Some((_, _, rec_pieces)) = crate::shape::record_of(ed, rec) else { continue };
        if !rec_pieces.iter().any(|i| changed.contains_key(i)) {
            continue;
        }
        ents.push((rec, None));
        whole.extend(rec_pieces.iter().filter_map(|i| ed.doc.solid_owner(*i).and_then(|o| o.entity())).collect::<BTreeSet<_>>());
        lost.push("road");
    }
    for e in &changed_owners {
        if ed.doc.head(*e).is_some_and(|h| crate::roundblock::shaped(&h.kv)) {
            lost.push("shape");
        }
    }
    let notice = match (lost.iter().filter(|x| **x == "road").count(), lost.contains(&"shape")) {
        (0, false) => None,
        (0, true) => Some("Блок по своей форме (контур, труба, фигура) стал обычными блоками: его числа больше не правят его".to_string()),
        (1, _) => Some(crate::cmds::fill("Дорога стала обычными блоками: её точки больше не правят её. {mouse:left} по-прежнему берёт её целиком")),
        _ => Some(crate::cmds::fill("Дороги стали обычными блоками: их точки больше не правят их. {mouse:left} по-прежнему берёт каждую целиком")),
    };
    // count check: the map takes only so many blocks
    let made: usize = out.changed.iter().map(|(_, p)| p.len()).sum();
    let gone = out.changed.len();
    let limit = crate::limits::DEFS.iter().find(|d| d.id == "brushes").and_then(|d| d.limit).unwrap_or(21_845) as usize;
    let now = world.resource::<Brushes>().info.len();
    if made > gone && now + made - gone > limit {
        return Err(format!("Состыковать: на карте можно не больше {} блоков, а стало бы {}", crate::limits::fmt_n(limit as f64), crate::limits::fmt_n((now + made - gone) as f64)));
    }
    let mut solids: Vec<SolidChange> = Vec::new();
    let mut ids: Vec<u64> = sel.iter().copied().filter(|i| !changed.contains_key(i)).collect();
    {
        let mut ed = world.resource_mut::<Editor>();
        for (id, pieces) in &out.changed {
            let Some(o) = ed.doc.solid_owner(*id).cloned() else { continue };
            let mut it = pieces.iter();
            match it.next() {
                // side ids made while cutting were stand-ins: every new side gets a real one
                Some(first) => {
                    let t = keep_ids(first, &mut || ed.doc.alloc_id());
                    solids.push((*id, Some(t), o.clone()));
                    ids.push(*id);
                }
                None => solids.push((*id, None, o.clone())),
            }
            for p in it {
                let nid = ed.doc.alloc_id();
                let p = reshape::with_new_ids(p, nid, || ed.doc.alloc_id());
                solids.push((nid, Some(p), o.clone()));
                ids.push(nid);
            }
        }
    }
    Ok(Plan { solids, ents, whole, ids, made, gone, thin: out.thin, notice })
}

/// The brush's own id kept, and every side id that is a stand-in from the cutting replaced by a real one.
pub(crate) fn keep_ids(text: &str, fresh: &mut dyn FnMut() -> u64) -> String {
    let mut depth = 0i32;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            depth += 1;
        } else if t == "}" {
            depth -= 1;
        } else if depth == 2 && t.starts_with("\"id\"") {
            let v: u64 = t.trim_start_matches("\"id\"").trim().trim_matches('"').parse().unwrap_or(0);
            if v > 3_000_000_000 {
                let indent = &line[..line.len() - line.trim_start().len()];
                let nl = if line.ends_with("\r\n") { "\r\n" } else if line.ends_with('\n') { "\n" } else { "" };
                out.push_str(&format!("{indent}\"id\" \"{}\"{nl}", fresh()));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

// ---------------------------------------------------------------------------------------------------------
// «Дотянуть»

/// Outward planes of a brush.
fn planes_of(text: &str) -> Vec<(V3, f64)> {
    let Some(solid) = brushedit::parse(text) else { return Vec::new() };
    brush::solid_faces(&solid).1.into_iter().flatten().map(|p| (p.n, p.d)).collect()
}

/// Where the ray from `p` along `u` runs through the brush: (in, out) along the ray, or None.
fn through(planes: &[(V3, f64)], p: V3, u: V3) -> Option<(f64, f64)> {
    let (mut t0, mut t1) = (f64::MIN, f64::MAX);
    for (n, d) in planes {
        let den = dot(*n, u);
        let num = d - dot(*n, p);
        if den.abs() < 1e-9 {
            if num < -EPS {
                return None;
            }
            continue;
        }
        let t = num / den;
        if den < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
    }
    (t0 <= t1 - EPS && t1 > EPS).then_some((t0, t1))
}

/// The first stretch of the ray inside any of `keep`: the brushes' stretches that follow on each other are one.
fn first_run(keep: &[Vec<(V3, f64)>], p: V3, u: V3) -> Option<(f64, f64)> {
    let mut runs: Vec<(f64, f64)> = keep.iter().filter_map(|k| through(k, p, u)).collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut it = runs.into_iter();
    let (a, mut b) = it.next()?;
    for (c, d) in it {
        if c > b + 0.5 {
            break;
        }
        b = b.max(d);
    }
    Some((a, b))
}

/// The side of the giving brushes that looks at the other thing: the plane, the corners on it, and how far each
/// corner's ray along the plane's normal runs before it is inside and before it is out again.
struct Reach {
    n: V3,
    d: f64,
    corners: Vec<(V3, f64, f64)>,
}

const NOT_WHOLE: &str = "Дотянуть: грань упирается в другой блок не целиком — за её краем пусто. Придвиньте или поверните блок";

fn reach_side(give: &[String], keep: &[String]) -> Result<Reach, String> {
    let kp: Vec<Vec<(V3, f64)>> = keep.iter().map(|k| planes_of(k)).collect();
    let mut best: Option<(f64, V3, f64)> = None;
    // a face whose middle misses the other block while a corner of it hits: it is half off its edge
    let mut part = false;
    for g in give {
        let Some(solid) = brushedit::parse(g) else { continue };
        for f in brush::solid_faces(&solid).0.iter().filter(|f| f.verts.len() >= 3) {
            let k = f.verts.len() as f64;
            let c = [0, 1, 2].map(|a| f.verts.iter().map(|v| v[a]).sum::<f64>() / k);
            let Some((t0, _)) = first_run(&kp, c, f.normal) else {
                part |= f.verts.iter().any(|v| first_run(&kp, *v, f.normal).is_some_and(|r| r.0 >= -EPS));
                continue;
            };
            if t0 < -EPS {
                continue;
            }
            if best.is_none_or(|b| t0 < b.0) {
                best = Some((t0, f.normal, dot(f.normal, f.verts[0])));
            }
        }
    }
    let Some((_, n, d)) = best else {
        if part {
            return Err(NOT_WHOLE.into());
        }
        return Err("Дотянуть: ни одна грань последнего выбранного не смотрит на другой блок — поверните его к нему".into());
    };
    let mut corners: Vec<(V3, f64, f64)> = Vec::new();
    for g in give {
        for c in reshape::corners(g) {
            if (dot(n, c) - d).abs() > EPS || corners.iter().any(|x| (0..3).all(|a| (x.0[a] - c[a]).abs() < EPS)) {
                continue;
            }
            match first_run(&kp, c, n) {
                Some((t0, t1)) => corners.push((c, t0, t1)),
                None => return Err(NOT_WHOLE.into()),
            }
        }
    }
    Ok(Reach { n, d, corners })
}

/// The giving brushes drawn out through their side that looks at the other thing, until every corner of that
/// side is inside it: the brushes after the stretch, and how far.
fn reached(give: &[(u64, String)], keep: &[String], fresh: &mut dyn FnMut() -> u64) -> Result<(Vec<(u64, String)>, f64), String> {
    let texts: Vec<String> = give.iter().map(|g| g.1.clone()).collect();
    let r = reach_side(&texts, keep)?;
    let far = r.corners.iter().map(|c| c.1).fold(f64::MIN, f64::max);
    let out = r.corners.iter().map(|c| c.2).fold(f64::MAX, f64::min);
    if far <= EPS {
        return Err("Дотянуть: блоки уже касаются или заходят друг в друга — нажмите «Состыковать»".into());
    }
    // a whole unit into the other, so the cut that follows has something to take off
    let dist = (far + 1.0).ceil();
    if dist >= out - 0.5 {
        return Err("Дотянуть: блок подходит к другому наискось и прошёл бы его насквозь — поверните его ровнее к другому".into());
    }
    let mut moved = Vec::new();
    for (id, t) in give {
        let from: Vec<V3> = reshape::corners(t).into_iter().filter(|c| (dot(r.n, *c) - r.d).abs() <= EPS).collect();
        if from.is_empty() {
            moved.push((*id, t.clone()));
            continue;
        }
        let to: Vec<V3> = from.iter().map(|c| [c[0] + r.n[0] * dist, c[1] + r.n[1] * dist, c[2] + r.n[2] * dist]).collect();
        let s = reshape::move_corners(t, &from, &to, &mut *fresh).map_err(|e| format!("Дотянуть не вышло: {}", e.text()))?;
        moved.push((*id, s));
    }
    Ok((moved, dist))
}

/// «Дотянуть»: the thing picked last is drawn out to the other through its side that looks at it, then cut
/// where it went in, so only its near end changes.
pub fn plan_reach(world: &mut World, r: &BrushReq) -> Result<Plan, String> {
    let sel: BTreeSet<u64> = r.ids.clone().map(|v| v.into_iter().collect()).unwrap_or_else(|| world.resource::<BrushSel>().ids.clone());
    let Some((give, keep)) = sides_of(world, &sel, r.brush) else { return Err(crate::cmds::fill(PICK_TWO_REACH)) };
    let ed = world.resource::<Editor>();
    let text = |id: &u64| ed.doc.solid(*id).map(str::to_string).ok_or_else(|| format!("{id}: no such brush"));
    let mut gt = Vec::new();
    for id in &give {
        gt.push((*id, text(id)?));
    }
    let mut kt = Vec::new();
    for id in &keep {
        kt.push(text(id)?);
    }
    if gt.iter().map(|x| &x.1).chain(&kt).any(|t| brushedit::has_disp(t)) {
        return Err("Дотянуть можно только блоки — землю (рельеф) нельзя".into());
    }
    if crate::shape::by_points(ed, give.iter().copied()).is_some() {
        return Err("Дорогу дотягивают её точками: выберите её и протяните конец точкой".into());
    }
    let mut temp = 3_000_000_000u64;
    let mut fresh = || {
        temp += 1;
        temp
    };
    let (moved, _) = reached(&gt, &kt, &mut fresh)?;
    let keep_layer: Vec<(u64, String)> = keep.iter().copied().zip(kt.iter().cloned()).collect();
    let out = give_way(&[keep_layer, moved.clone()], &mut fresh).map_err(refusal_words)?;
    if out.thin_volume > THIN_SHARE * out.before.max(1.0) {
        return Err("Дотянуть: остались бы обрезки тоньше единицы — сдвиньте блок по сетке и попробуйте снова".into());
    }
    let changed: BTreeMap<u64, Vec<String>> = out.changed.into_iter().collect();
    let mut solids: Vec<SolidChange> = Vec::new();
    let mut ids: Vec<u64> = keep.clone();
    let shaped = give.iter().filter_map(|id| ed.doc.solid_owner(*id).and_then(|o| o.entity())).any(|e| ed.doc.head(e).is_some_and(|h| crate::roundblock::shaped(&h.kv)));
    let notice = shaped.then(|| "Блок по своей форме (контур, труба, фигура) стал обычными блоками: его числа больше не правят его".to_string());
    let (mut made, mut gone) = (0, 0);
    {
        let mut ed = world.resource_mut::<Editor>();
        for (id, t) in &moved {
            let Some(o) = ed.doc.solid_owner(*id).cloned() else { continue };
            let pieces = changed.get(id).cloned().unwrap_or_else(|| vec![t.clone()]);
            if pieces.len() == 1 && pieces[0] == gt.iter().find(|g| g.0 == *id).map(|g| g.1.clone()).unwrap_or_default() {
                ids.push(*id);
                continue;
            }
            gone += 1;
            let mut it = pieces.iter();
            match it.next() {
                Some(first) => {
                    solids.push((*id, Some(keep_ids(first, &mut || ed.doc.alloc_id())), o.clone()));
                    ids.push(*id);
                    made += 1;
                }
                None => solids.push((*id, None, o.clone())),
            }
            for p in it {
                let nid = ed.doc.alloc_id();
                solids.push((nid, Some(reshape::with_new_ids(p, nid, || ed.doc.alloc_id())), o.clone()));
                ids.push(nid);
                made += 1;
            }
        }
    }
    if solids.is_empty() {
        return Err("Дотянуть: блок уже стоит вплотную к другому".into());
    }
    Ok(Plan { solids, ents: Vec::new(), whole: Vec::new(), ids, made, gone, thin: out.thin, notice })
}

/// The rays «Дотянуть» would draw the giving block's corners along, for the view: corner to where it goes in.
fn reach_lines(give: &[String], keep: &[String]) -> Vec<(V3, V3)> {
    let Ok(r) = reach_side(give, keep) else { return Vec::new() };
    // already against the other: nothing to draw out
    if r.corners.iter().all(|c| c.1 <= EPS) {
        return Vec::new();
    }
    r.corners.iter().map(|(c, t0, _)| (*c, [c[0] + r.n[0] * t0, c[1] + r.n[1] * t0, c[2] + r.n[2] * t0])).collect()
}

/// What the card and the view show before «Состыковать»: the giving thing and the edges of what comes off it.
#[derive(Clone, Debug, Default)]
pub struct JoinView {
    pub giver: Vec<u64>,
    pub edges: Vec<(V3, V3)>,
    /// The two meet by a volume: there is something to cut.
    pub overlap: bool,
    /// They do not meet: the lines along which «Дотянуть» would draw the giving one out to the other.
    pub reach: Vec<(V3, V3)>,
}

/// Pairs looked at for the preview at most; a bigger selection shows no edges, the button still works.
const VIEW_PAIRS: usize = 800;

pub fn view(world: &World, ids: &BTreeSet<u64>) -> Option<JoinView> {
    let (give, keep) = sides_of(world, ids, None)?;
    let b = world.resource::<Brushes>();
    let ed = world.resource::<Editor>();
    let bx = |id: &u64| b.info.get(id).map(|i| (i.geo.lo, i.geo.hi));
    let mut v = JoinView { giver: give.clone(), ..Default::default() };
    let mut pairs = 0;
    for g in &give {
        let Some(gb) = bx(g) else { continue };
        for k in &keep {
            let Some(kb) = bx(k) else { continue };
            if !boxes_meet(&gb, &kb) {
                continue;
            }
            pairs += 1;
            if pairs > VIEW_PAIRS {
                v.overlap = true;
                return Some(v);
            }
            let (Some(gt), Some(kt)) = (ed.doc.solid(*g), ed.doc.solid(*k)) else { continue };
            if brushedit::has_disp(gt) || brushedit::has_disp(kt) {
                continue;
            }
            let Some(faces) = common(gt, kt) else { continue };
            v.overlap = true;
            for f in faces {
                for i in 0..f.len() {
                    v.edges.push((f[i], f[(i + 1) % f.len()]));
                }
            }
        }
    }
    if !v.overlap && give.len() <= 64 && keep.len() <= 512 {
        let texts = |ids: &[u64]| ids.iter().filter_map(|i| ed.doc.solid(*i)).filter(|t| !brushedit::has_disp(t)).map(str::to_string).collect::<Vec<_>>();
        v.reach = reach_lines(&texts(&give), &texts(&keep));
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3, n: &mut u64) -> String {
        brushedit::box_solid(lo, hi, "DEV/DEV_MEASUREGENERIC01B", || {
            *n += 1;
            *n
        })
    }

    fn fresh_from(n: &mut u64) -> impl FnMut() -> u64 + '_ {
        move || {
            *n += 1;
            *n
        }
    }

    #[test]
    fn a_box_poking_into_a_wall_stops_at_its_face() {
        let mut n = 0;
        let wall = boxed([0.0, 0.0, 0.0], [256.0, 32.0, 128.0], &mut n);
        let beam = boxed([96.0, -128.0, 32.0], [160.0, 16.0, 64.0], &mut n);
        let mut f = fresh_from(&mut n);
        let out = give_way(&[vec![(1, wall.clone())], vec![(2, beam.clone())]], &mut f).unwrap();
        assert_eq!(out.changed.len(), 1);
        let pieces = &out.changed[0].1;
        assert_eq!(pieces.len(), 1, "the beam outside the wall is one piece");
        let (lo, hi) = bounds(&pieces[0]).unwrap();
        assert_eq!((lo[1], hi[1]), (-128.0, 0.0));
        assert!(common_volume(&pieces[0], &wall) < 0.01);
        // the sides the cut did not touch keep their text
        let old = brushedit::side_kvs(&beam);
        let new = brushedit::side_kvs(&pieces[0]);
        let same = new.iter().filter(|kv| old.contains(kv)).count();
        assert_eq!(same, 5, "five of the six sides are the beam's own");
    }

    #[test]
    fn a_box_across_an_edge_falls_into_few_pieces_with_no_overlap() {
        let mut n = 0;
        let a = boxed([0.0, 0.0, 0.0], [256.0, 256.0, 64.0], &mut n);
        let b = boxed([192.0, 192.0, 0.0], [384.0, 384.0, 64.0], &mut n);
        let mut f = fresh_from(&mut n);
        let out = give_way(&[vec![(1, a.clone())], vec![(2, b.clone())]], &mut f).unwrap();
        let pieces = &out.changed[0].1;
        assert_eq!(pieces.len(), 2, "an L of two pieces");
        let vol: f64 = pieces.iter().map(|p| reshape::volume(p).unwrap()).sum();
        assert!((vol - (192.0 * 192.0 - 64.0 * 64.0) * 64.0).abs() < 1.0, "{vol}");
        for p in pieces {
            assert!(common_volume(p, &a) < 0.01);
        }
    }

    #[test]
    fn apart_and_touching_change_nothing() {
        let mut n = 0;
        let a = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], &mut n);
        let b = boxed([64.0, 0.0, 0.0], [128.0, 64.0, 64.0], &mut n);
        let c = boxed([300.0, 0.0, 0.0], [400.0, 64.0, 64.0], &mut n);
        let mut f = fresh_from(&mut n);
        let out = give_way(&[vec![(1, a)], vec![(2, b), (3, c)]], &mut f).unwrap();
        assert!(out.changed.is_empty());
    }

    #[test]
    fn a_cylinder_into_a_box_leaves_convex_pieces_outside() {
        let mut n = 0;
        let a = boxed([0.0, 0.0, 0.0], [256.0, 256.0, 128.0], &mut n);
        let pts = reshape::shape_points("cylinder", [200.0, 64.0, 16.0], [328.0, 192.0, 96.0], 12).unwrap();
        let cyl = reshape::solid_from_points(&pts, "DEV/DEV_MEASUREGENERIC01B", fresh_from(&mut n)).unwrap();
        let mut f = fresh_from(&mut n);
        let out = give_way(&[vec![(1, a.clone())], vec![(2, cyl.clone())]], &mut f).unwrap();
        let pieces = &out.changed[0].1;
        assert!(!pieces.is_empty());
        let vol: f64 = pieces.iter().map(|p| reshape::volume(p).unwrap()).sum();
        let want = reshape::volume(&cyl).unwrap() - common_volume(&cyl, &a);
        assert!((vol + out.thin_volume - want).abs() < 1.0, "{vol} + {} vs {want}", out.thin_volume);
        for p in pieces {
            assert!(common_volume(p, &a) < 0.01);
            assert!(brushedit::parse(p).is_some());
        }
    }

    #[test]
    fn the_last_layer_gives_way_to_both_before_it() {
        let mut n = 0;
        let road_a = boxed([0.0, 0.0, 0.0], [512.0, 128.0, 8.0], &mut n);
        let kerb_a = boxed([0.0, 128.0, 0.0], [512.0, 144.0, 14.0], &mut n);
        let road_b = boxed([192.0, 64.0, 0.0], [320.0, 512.0, 8.0], &mut n);
        let kerb_b = boxed([320.0, 100.0, 0.0], [336.0, 512.0, 14.0], &mut n);
        let mut f = fresh_from(&mut n);
        let out = give_way_lifted(&[vec![(1, road_a.clone())], vec![(2, road_b.clone())], vec![(3, kerb_a.clone())], vec![(4, kerb_b.clone())]], &[KERB_CLEAR, KERB_CLEAR], &mut f).unwrap();
        let get = |id: u64| out.changed.iter().find(|c| c.0 == id).map(|c| c.1.clone()).unwrap();
        // the branch stops at the trunk; the trunk's kerb opens where the branch comes in
        let b = get(2);
        assert!(b.iter().all(|p| common_volume(p, &road_a) < 0.01));
        let ka = get(3);
        assert_eq!(ka.len(), 2, "the kerb in two with the branch between: {:?}", ka.iter().map(|p| bounds(p)).collect::<Vec<_>>());
        for p in &ka {
            for q in &b {
                assert!(common_volume(p, q) < 0.01);
            }
        }
        let kb = get(4);
        for p in &kb {
            assert!(common_volume(p, &road_a) < 0.01);
            for q in &ka {
                assert!(common_volume(p, q) < 0.01);
            }
        }
    }

    #[test]
    fn roads_at_two_heights_are_told_apart() {
        let mut n = 0;
        let trunk = boxed([0.0, 0.0, -16.0], [512.0, 128.0, 8.0], &mut n);
        let level = boxed([192.0, 64.0, -16.0], [320.0, 512.0, 8.0], &mut n);
        let high = boxed([192.0, 64.0, -16.0], [320.0, 512.0, 20.0], &mut n);
        assert!(road_step(&[trunk.clone()], &[level]) < 0.01);
        let step = road_step(&[trunk], &[high]);
        assert!((step - 12.0).abs() < 0.01 && step > ROAD_STEP, "{step}");
    }
}
