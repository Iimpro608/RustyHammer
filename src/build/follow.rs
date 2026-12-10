//! Built parts under the ordinary brush tools. A part is rebuilt from its recipe (`rh_part`), so a
//! change made to its brushes by hand must reach the recipe in the same step, or the next build edit
//! puts the old part back. A whole part moved, turned about the vertical or mirrored takes its recipe
//! and its leaves along; a whole part deleted takes its leaves; any other change (part of a part, a
//! vertex edit, a tilt) leaves plain func_detail brushes with no recipe, which the build tool no longer
//! touches.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::parts::{self, Built, Part};
use super::{leaf, BuiltCache};
use crate::brushedit::{self, Rigid};
use crate::doc::{Ent, SolidOwner};
use crate::editor::Editor;

pub type SolidCh = (u64, Option<String>, SolidOwner);
pub type EntCh = (u64, Option<Ent>);

fn clean(v: f64) -> f64 {
    let r = (v * 1000.0).round() / 1000.0;
    if (r - r.round()).abs() < 1e-3 { r.round() } else { r }
}

/// The plan part of a rigid motion that keeps up up: (point map, rise, whether it is a mirror image).
fn flat_motion(m: &Rigid) -> Option<(impl Fn([f64; 2]) -> [f64; 2] + '_, f64, bool)> {
    let r = &m.r;
    let tilt = r[0][2].abs() + r[1][2].abs() + r[2][0].abs() + r[2][1].abs() + (r[2][2] - 1.0).abs();
    let det = r[0][0] * r[1][1] - r[0][1] * r[1][0];
    if tilt > 1e-6 || (det.abs() - 1.0).abs() > 1e-6 {
        return None;
    }
    Some((
        move |p: [f64; 2]| {
            let q = m.point([p[0], p[1], 0.0]);
            [clean(q[0]), clean(q[1])]
        },
        m.t[2],
        det < 0.0,
    ))
}

/// The recipe of a part seen in a mirror that maps the plan by `f` and lifts it by `dz`. A mirror swaps
/// left and right: a line whose two sides differ (a wall's inside and outside, a palisade's binding rail)
/// is walked the other way, so its sides stay where the mirror puts them, and places along it are counted
/// from the other end; outlines are walked the other way round to stay counter-clockwise. A leaf model
/// cannot be mirrored, so it is turned round instead: its hinge goes to the mirrored side.
pub fn mirrored(p: &Part, f: &dyn Fn([f64; 2]) -> [f64; 2], dz: f64) -> Part {
    let z = |v: f64| clean(v + dz);
    match p {
        Part::Wall(w) => {
            let l = w.len();
            let mut w = w.clone();
            (w.a, w.b) = (f(w.b), f(w.a));
            (w.bottom, w.base, w.top) = (z(w.bottom), z(w.base), z(w.top));
            for o in &mut w.openings {
                o.at = clean(l - o.at);
                if o.leaf {
                    o.flip = !o.flip;
                }
            }
            w.openings.sort_by(|a, b| a.at.total_cmp(&b.at));
            Part::Wall(w)
        }
        Part::Slab(s) => {
            let mut s = s.clone();
            s.poly = s.poly.iter().rev().map(|v| f(*v)).collect();
            s.holes = s.holes.iter().map(|h| h.iter().rev().map(|v| f(*v)).collect()).collect();
            // a reversed hole numbers its edges the other way round
            for l in s.ladders.iter_mut() {
                let m = s.holes.get(l.hole).map_or(1, |h| h.len().max(1));
                l.edge = (2 * m - 2 - l.edge % m) % m;
                l.z0 = z(l.z0);
            }
            (s.z0, s.z1) = (z(s.z0), z(s.z1));
            Part::Slab(s)
        }
        Part::Roof(r) => {
            let mut r = r.clone();
            let n = r.rect.len();
            let mut rect: Vec<[f64; 2]> = r.rect.iter().rev().map(|v| f(*v)).collect();
            // from the lowest corner, as the roof tool lays it out
            let first = (0..n).min_by(|&i, &j| (rect[i][1], rect[i][0]).partial_cmp(&(rect[j][1], rect[j][0])).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
            rect.rotate_left(first);
            // edge i (corner i to i + 1) walked backwards is edge n - 2 - i of the reversed list
            let edge = |i: usize| ((2 * n - 2 - i % n) % n + n - first) % n;
            r.side = if n == 4 {
                edge(r.side % 4)
            } else if n != 6 {
                r.side
            } else {
                // an L picks the wing that runs through by the parity of `side` in its local axes, which a
                // mirror swaps
                r.side ^ 1
            };
            r.stop = r.stop.iter().map(|i| edge(*i)).collect();
            r.stop.sort();
            if r.tops.len() == n {
                let mut tops = vec![0.0; n];
                for (i, t) in r.tops.iter().enumerate() {
                    tops[edge(i)] = z(*t);
                }
                r.tops = tops;
            }
            let at: Vec<[f64; 2]> = r.holes.iter().map(|h| f(r.hole_at(h))).collect();
            r.rect = rect;
            for (i, p) in at.into_iter().enumerate() {
                r.put_hole(i, p);
            }
            r.zb = z(r.zb);
            Part::Roof(r)
        }
        Part::Stair(s) => {
            let mut s = s.clone();
            (s.a, s.b) = (f(s.a), f(s.b));
            (s.bottom, s.z0, s.z1) = (z(s.bottom), z(s.z0), z(s.z1));
            Part::Stair(s)
        }
        Part::Fence(x) => {
            let l = super::geom::len2(super::geom::sub2(x.b, x.a));
            let mut x = x.clone();
            (x.a, x.b) = (f(x.b), f(x.a));
            (x.bottom, x.base) = (z(x.bottom), z(x.base));
            x.gates = x.gates.iter().map(|(at, w)| (clean(l - at), *w)).collect();
            x.gates.sort_by(|a, b| a.0.total_cmp(&b.0));
            x.ground = x.ground.iter().rev().map(|g| z(*g)).collect();
            // stake i becomes stake n - 1 - i and must slant the other way: with n odd that takes a turn
            x.turn ^= x.post_spans().len() % 2 == 1;
            Part::Fence(x)
        }
        Part::Ramp(r) => {
            let mut r = r.clone();
            (r.a, r.b) = (f(r.a), f(r.b));
            (r.bottom, r.z0, r.z1) = (z(r.bottom), z(r.z0), z(r.z1));
            Part::Ramp(r)
        }
    }
}

/// The recipe of a part after a rigid motion in plan (`f`) and height (`dz`).
pub fn moved(p: &Part, f: &dyn Fn([f64; 2]) -> [f64; 2], dz: f64) -> Part {
    let z = |v: f64| clean(v + dz);
    match p {
        Part::Wall(w) => {
            let mut w = w.clone();
            (w.a, w.b) = (f(w.a), f(w.b));
            (w.bottom, w.base, w.top) = (z(w.bottom), z(w.base), z(w.top));
            Part::Wall(w)
        }
        Part::Slab(s) => {
            let mut s = s.clone();
            s.poly = s.poly.iter().map(|v| f(*v)).collect();
            s.holes = s.holes.iter().map(|h| h.iter().map(|v| f(*v)).collect()).collect();
            for l in s.ladders.iter_mut() {
                l.z0 = z(l.z0);
            }
            (s.z0, s.z1) = (z(s.z0), z(s.z1));
            Part::Slab(s)
        }
        Part::Roof(r) => {
            let mut r = r.clone();
            r.rect = r.rect.iter().map(|v| f(*v)).collect();
            r.zb = z(r.zb);
            r.tops = r.tops.iter().map(|t| z(*t)).collect();
            Part::Roof(r)
        }
        Part::Stair(s) => {
            let mut s = s.clone();
            (s.a, s.b) = (f(s.a), f(s.b));
            (s.bottom, s.z0, s.z1) = (z(s.bottom), z(s.z0), z(s.z1));
            Part::Stair(s)
        }
        Part::Fence(x) => {
            let mut x = x.clone();
            (x.a, x.b) = (f(x.a), f(x.b));
            (x.bottom, x.base) = (z(x.bottom), z(x.base));
            x.ground = x.ground.iter().map(|g| z(*g)).collect();
            Part::Fence(x)
        }
        Part::Ramp(r) => {
            let mut r = r.clone();
            (r.a, r.b) = (f(r.a), f(r.b));
            (r.bottom, r.z0, r.z1) = (z(r.bottom), z(r.z0), z(r.z1));
            Part::Ramp(r)
        }
    }
}

fn leaf_tags(p: &Part) -> HashSet<String> {
    match p {
        Part::Wall(w) => w.openings.iter().filter(|o| o.leaf).flat_map(|o| [leaf::tag(w, o), leaf::legacy_tag(w, o)]).collect(),
        _ => HashSet::new(),
    }
}

/// New leaf props of a moved or mirrored wall, by the old tag of each. A mirror counts the openings from
/// the other end, so they are paired by place, not by order.
fn new_leaves(world: &World, old: &Part, new: &Part, mirror: bool) -> HashMap<String, Ent> {
    let mut out = HashMap::new();
    let (Part::Wall(a), Part::Wall(b)) = (old, new) else { return out };
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return out };
    let pairs: Vec<(&super::geom::Opening, &super::geom::Opening)> = if mirror {
        let l = a.len();
        a.openings.iter().filter_map(|oa| b.openings.iter().find(|ob| (ob.at - (l - oa.at)).abs() < 0.01 && ob.kind == oa.kind && ob.z0 == oa.z0).map(|ob| (oa, ob))).collect()
    } else {
        a.openings.iter().zip(&b.openings).collect()
    };
    for (oa, ob) in pairs.into_iter().filter(|(o, _)| o.leaf) {
        if let Some(e) = leaf::leaf_ent(&vfs, b, ob) {
            out.insert(leaf::tag(a, oa), e.clone());
            out.insert(leaf::legacy_tag(a, oa), e);
        }
    }
    out
}

fn without_leaf_key(e: &Ent) -> Ent {
    let mut e = e.clone();
    e.remove(leaf::KEY);
    e
}

fn put(ents: &mut Vec<EntCh>, id: u64, e: Option<Ent>) {
    ents.retain(|(i, _)| *i != id);
    ents.push((id, e));
}

fn recipe_kv(b: &Built) -> Vec<(String, String)> {
    vec![("classname".to_string(), "func_detail".to_string()), (parts::KEY.to_string(), parts::format(b))]
}

fn plain_kv() -> Vec<(String, String)> {
    vec![("classname".to_string(), "func_detail".to_string())]
}

/// Keys and outputs for the entity a moved part's brushes go to: all the old one had, the recipe written
/// anew (or dropped, for a part let go as plain brushes).
fn carried_kv(old: crate::doc::Head, new_built: Option<&Built>) -> (Vec<(String, String)>, String) {
    let mut kv: Vec<(String, String)> = old.kv.into_iter().filter(|(k, _)| !k.eq_ignore_ascii_case("id") && !k.eq_ignore_ascii_case(parts::KEY)).collect();
    if !kv.iter().any(|(k, _)| k.eq_ignore_ascii_case("classname")) {
        kv.insert(0, plain_kv().remove(0));
    }
    if let Some(nb) = new_built {
        kv.extend(recipe_kv(nb).into_iter().filter(|(k, _)| k == parts::KEY));
    }
    (kv, old.conn)
}

/// The plinths that go with brushes `ids`: each one whose walls are all among them, whole. Gives a brush of
/// one of its walls and the plinth's own brushes.
pub fn plinths_along(world: &World, ids: &HashSet<u64>) -> Vec<(u64, Vec<u64>)> {
    let Some(cache) = world.get_resource::<BuiltCache>() else { return Vec::new() };
    let parts = &cache.parts;
    let whole: HashSet<u64> = parts.iter().filter(|f| matches!(f.built.part, Part::Wall(_)) && !f.solids.is_empty() && f.solids.iter().all(|s| ids.contains(s))).map(|f| f.ent).collect();
    if whole.is_empty() {
        return Vec::new();
    }
    super::plinth::taken_along(parts, &|e| whole.contains(&e))
        .into_iter()
        .filter_map(|(p, r)| {
            let pf = parts.iter().find(|f| f.ent == p)?;
            let rf = parts.iter().find(|f| f.ent == r)?;
            Some((*rf.solids.first()?, pf.solids.clone()))
        })
        .collect()
}

/// Room groups taken by built parts on the open map: a new group starts above them.
pub fn free_group(world: &World) -> u64 {
    // read off the document: the cache of parts may not have caught up with the last change
    let doc = &world.resource::<Editor>().doc;
    let used: std::collections::BTreeSet<u64> = doc
        .heads()
        .iter()
        .filter_map(|(_, h)| h.get(parts::KEY).and_then(parts::parse))
        .filter_map(|b| b.group.and_then(|g| g.strip_prefix('r').and_then(|x| x.parse::<u64>().ok())))
        .collect();
    next_free(&used)
}

/// One past the highest number in use; when that runs past u64 (a hand-written map), the lowest free one.
fn next_free(used: &std::collections::BTreeSet<u64>) -> u64 {
    match used.last() {
        None => 1,
        Some(n) => n.checked_add(1).unwrap_or_else(|| (1..).find(|k| !used.contains(k)).unwrap_or(1)),
    }
}

/// A whole part's recipe carried by a rigid motion, as for a part copied off the map and back (a prefab).
/// `groups` gives the copy room groups of its own: old group to new, the next free number. Also the leaf
/// tags of its openings, old to new. None when the motion tilts the part: it is then a plain brush.
pub fn carry_recipe(recipe: &str, m: &Rigid, groups: Option<(&mut HashMap<String, String>, &mut u64)>) -> Option<(String, Vec<(String, String)>)> {
    let built = parts::parse(recipe)?;
    let (f, dz, mir) = flat_motion(m)?;
    let part = if mir { mirrored(&built.part, &f, dz) } else { moved(&built.part, &f, dz) };
    let group = match (built.group.clone(), groups) {
        (Some(g), Some((map, next))) => Some(
            map.entry(g)
                .or_insert_with(|| {
                    let x = format!("r{next}");
                    *next += 1;
                    x
                })
                .clone(),
        ),
        (g, _) => g,
    };
    let mut tags = Vec::new();
    if let (Part::Wall(a), Part::Wall(b)) = (&built.part, &part) {
        for (oa, ob) in a.openings.iter().zip(&b.openings) {
            if oa.leaf {
                tags.push((leaf::tag(a, oa), leaf::tag(b, ob)));
                tags.push((leaf::legacy_tag(a, oa), leaf::tag(b, ob)));
            }
        }
    }
    Some((parts::format(&Built { part, group }), tags))
}
/// Brings the recipes of the built parts touched by an ordinary brush change in line with it. `m`: the
/// rigid motion of the change, when it is one. Returns the changes to apply and the new ids of brushes
/// that had to move to a new entity (old id → new id), for the selection, and how many parts on the map
/// became plain brushes.
pub fn follow(world: &mut World, m: Option<&Rigid>, solids: Vec<SolidCh>, mut ents: Vec<EntCh>) -> (Vec<SolidCh>, Vec<EntCh>, HashMap<u64, u64>, usize) {
    let mut remap = HashMap::new();
    let Some(cache) = world.get_resource::<BuiltCache>() else { return (solids, ents, remap, 0) };
    let by_ent: HashMap<u64, (Built, Vec<u64>)> = cache.parts.iter().map(|f| (f.ent, (f.built.clone(), f.solids.clone()))).collect();
    let by_recipe: HashMap<String, usize> = cache.parts.iter().map(|f| (parts::format(&f.built), f.solids.len())).collect();
    // changes per owning entity that carries a recipe
    let mut groups: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, (_, _, o)) in solids.iter().enumerate() {
        let Some(e) = o.entity() else { continue };
        let fresh_recipe = matches!(o, SolidOwner::New { kv, .. } if kv.iter().any(|(k, _)| k == parts::KEY));
        if by_ent.contains_key(&e) || fresh_recipe {
            groups.entry(e).or_default().push(i);
        }
    }
    if groups.is_empty() {
        return (solids, ents, remap, 0);
    }
    let motion = m.and_then(flat_motion);
    let mirror = motion.as_ref().is_some_and(|x| x.2);
    let mut released = 0;
    let leaves: Vec<(u64, String, Ent)> = {
        let ed = world.resource::<Editor>();
        ed.doc.points().filter_map(|(id, e)| e.get(leaf::KEY).map(|t| (id, t.to_string(), e.clone()))).collect()
    };
    // copied rooms get groups of their own, or a copy and its original would be edited as one room
    let mut next_group = super::room::next_group(&cache.parts)[1..].parse::<u64>().unwrap_or(1);
    let mut copied_groups: HashMap<String, String> = HashMap::new();
    let mut out: Vec<SolidCh> = Vec::new();
    let mut done: HashSet<usize> = HashSet::new();
    let parts_now: Vec<super::Found> = cache.parts.clone();
    let mut gone_parts: Vec<u64> = Vec::new();
    let mut plans: Vec<(u64, Vec<usize>)> = groups.into_iter().collect();
    plans.sort_by_key(|p| p.0);
    let planned: HashSet<u64> = plans.iter().map(|p| p.0).collect();
    // a wall of a deleted room that the next room leans on stays, in that room
    let deleting: Vec<u64> = plans
        .iter()
        .filter(|(e, idx)| by_ent.get(e).is_some_and(|(_, all)| idx.iter().all(|i| solids[*i].1.is_none()) && all.iter().all(|s| idx.iter().any(|i| solids[*i].0 == *s))))
        .map(|p| p.0)
        .collect();
    let kept_walls: HashMap<u64, Built> = super::room::kept_shared(&parts_now, &deleting).into_iter().collect();
    // the climbing entities of ceiling ladders: those of the old recipes go, those of the new ones come, and a
    // ceiling let go as plain brushes keeps them as plain entities
    let mut hatch_old: HashSet<String> = HashSet::new();
    let mut hatch_new: HashMap<String, Ent> = HashMap::new();
    let mut hatch_free: HashSet<String> = HashSet::new();
    for (eid, idx) in plans {
        done.extend(idx.iter().copied());
        if let Some((built, all)) = by_ent.get(&eid) {
            // a part already on the map
            let touched: HashSet<u64> = idx.iter().map(|i| solids[*i].0).collect();
            let whole = all.iter().all(|s| touched.contains(s));
            let gone = whole && idx.iter().all(|i| solids[*i].1.is_none());
            let tags = leaf_tags(&built.part);
            if gone && kept_walls.contains_key(&eid) {
                continue;
            }
            if gone {
                hatch_old.extend(ladder_ents(&built.part).into_iter().map(|x| x.0));
                gone_parts.push(eid);
                out.extend(idx.iter().map(|i| solids[*i].clone()));
                for (id, t, _) in &leaves {
                    if tags.contains(t) {
                        put(&mut ents, *id, None);
                    }
                }
                continue;
            }
            let after: HashMap<u64, Option<String>> = idx.iter().map(|i| (solids[*i].0, solids[*i].1.clone())).collect();
            let rigid = whole && after.values().all(|t| t.is_some());
            let new_built = match (&motion, rigid) {
                (Some((f, dz, mir)), true) => Some(Built { part: if *mir { mirrored(&built.part, f, *dz) } else { moved(&built.part, f, *dz) }, group: built.group.clone() }),
                _ => None,
            };
            if new_built.is_none() {
                released += 1;
            }
            match &new_built {
                Some(nb) => {
                    hatch_old.extend(ladder_ents(&built.part).into_iter().map(|x| x.0));
                    hatch_new.extend(ladder_ents(&nb.part));
                }
                None => hatch_free.extend(ladder_ents(&built.part).into_iter().map(|x| x.0)),
            }
            // the part's brushes go over to a new entity: it is the same part, so it takes the name, outputs and
            // other keys the user gave the old one
            let (kv, conn) = carried_kv(world.resource::<Editor>().doc.head(eid).unwrap_or_default(), new_built.as_ref());
            let owner = SolidOwner::New { id: world.resource_mut::<Editor>().doc.alloc_id(), kv, conn };
            let current: HashMap<u64, String> = {
                let ed = world.resource::<Editor>();
                all.iter().filter_map(|s| ed.doc.solid(*s).map(|t| (*s, t.to_string()))).collect()
            };
            for s in all {
                let old_owner = world.resource::<Editor>().doc.solid_owner(*s).cloned().unwrap_or(SolidOwner::Entity(eid));
                let text = match after.get(s) {
                    Some(t) => t.clone(),
                    None => current.get(s).cloned(),
                };
                out.push((*s, None, old_owner));
                if let Some(t) = text {
                    let (fresh, first) = {
                        let mut ed = world.resource_mut::<Editor>();
                        brushedit::renumber(&t, || ed.doc.alloc_id())
                    };
                    remap.insert(*s, first);
                    out.push((first, Some(fresh), owner.clone()));
                }
            }
            let moved_leaves = match &new_built {
                Some(nb) => new_leaves(world, &built.part, &nb.part, mirror),
                None => HashMap::new(),
            };
            for (id, t, e) in &leaves {
                if tags.contains(t) {
                    match moved_leaves.get(t) {
                        Some(n) => put(&mut ents, *id, Some(leaf::carry(e, n.clone()))),
                        None => put(&mut ents, *id, Some(without_leaf_key(e))),
                    }
                }
            }
        } else {
            // a copy just made of a part: its recipe still says where the original stands
            let SolidOwner::New { kv, .. } = &solids[idx[0]].2 else { continue };
            let src = kv.iter().find(|(k, _)| k == parts::KEY).map(|(_, v)| v.clone()).unwrap_or_default();
            let Some(built) = parts::parse(&src) else { continue };
            let whole = by_recipe.get(&src) == Some(&idx.len()) && idx.iter().all(|i| solids[*i].1.is_some());
            let group = built.group.as_ref().map(|g| {
                copied_groups
                    .entry(g.clone())
                    .or_insert_with(|| {
                        let x = format!("r{next_group}");
                        next_group += 1;
                        x
                    })
                    .clone()
            });
            let new_built = match (&motion, whole) {
                (Some((f, dz, mir)), true) => Some(Built { part: if *mir { mirrored(&built.part, f, *dz) } else { moved(&built.part, f, *dz) }, group }),
                _ => None,
            };
            if let Some(nb) = &new_built {
                hatch_new.extend(ladder_ents(&nb.part));
            }
            let kv = new_built.as_ref().map(recipe_kv).unwrap_or_else(plain_kv);
            for i in &idx {
                let (id, t, o) = solids[*i].clone();
                let SolidOwner::New { id: oid, conn, .. } = o else { continue };
                out.push((id, t, SolidOwner::New { id: oid, kv: kv.clone(), conn }));
            }
            let tags = leaf_tags(&built.part);
            let moved_leaves = match &new_built {
                Some(nb) => new_leaves(world, &built.part, &nb.part, mirror),
                None => HashMap::new(),
            };
            for (_, e) in ents.iter_mut() {
                let Some(x) = e.as_ref() else { continue };
                let Some(t) = x.get(leaf::KEY).map(str::to_string) else { continue };
                if tags.contains(&t) {
                    *e = Some(match moved_leaves.get(&t) {
                        Some(n) => leaf::carry(x, n.clone()),
                        None => without_leaf_key(x),
                    });
                }
            }
        }
    }
    // a plinth under two rooms whose group went with the deleted one goes over to the room still on it, or
    // alone in that group it would stop following the room
    let regrouped: Vec<super::Found> = parts_now
        .iter()
        .map(|f| match kept_walls.get(&f.ent) {
            Some(b) => super::Found { built: b.clone(), ..f.clone() },
            None => f.clone(),
        })
        .collect();
    let mut rewrite: Vec<(u64, Built)> = kept_walls.iter().map(|(e, b)| (*e, b.clone())).collect();
    rewrite.sort_by_key(|x| x.0);
    rewrite.extend(super::plinth::kept_alone(&regrouped, &gone_parts).into_iter().filter(|(pe, _)| !planned.contains(pe)));
    for (pe, nb) in rewrite {
        let Some((_, all)) = by_ent.get(&pe) else { continue };
        let owner = SolidOwner::New { id: world.resource_mut::<Editor>().doc.alloc_id(), kv: recipe_kv(&nb), conn: String::new() };
        for s in all {
            let old_owner = world.resource::<Editor>().doc.solid_owner(*s).cloned().unwrap_or(SolidOwner::Entity(pe));
            let Some(t) = world.resource::<Editor>().doc.solid(*s).map(|t| t.to_string()) else { continue };
            out.push((*s, None, old_owner));
            let (fresh, first) = {
                let mut ed = world.resource_mut::<Editor>();
                brushedit::renumber(&t, || ed.doc.alloc_id())
            };
            remap.insert(*s, first);
            out.push((first, Some(fresh), owner.clone()));
        }
    }
    if !(hatch_old.is_empty() && hatch_new.is_empty() && hatch_free.is_empty()) {
        let have: Vec<(u64, String, Ent)> = {
            let ed = world.resource::<Editor>();
            ed.doc.points().filter_map(|(id, e)| e.get(super::hatch::KEY).map(|t| (id, t.to_string(), e.clone()))).collect()
        };
        // a ladder entity the brush change itself copies or moves would stand twice: the recipe's own wins. A
        // copy is a new id still carrying its original's key
        let known: HashSet<u64> = have.iter().map(|x| x.0).collect();
        ents.retain(|(id, e)| e.as_ref().and_then(|e| e.get(super::hatch::KEY)).is_none_or(|t| if known.contains(id) { !hatch_new.contains_key(t) && !hatch_old.contains(t) } else { hatch_new.is_empty() }));
        // a copy kept without a recipe of its ceiling is a plain entity
        for (id, e) in ents.iter_mut() {
            if let Some(x) = e.as_mut().filter(|x| !known.contains(id) && x.get(super::hatch::KEY).is_some()) {
                x.kv.retain(|(k, _)| k != super::hatch::KEY);
            }
        }
        for (id, t, e) in have {
            if let Some(n) = hatch_new.remove(&t) {
                if n.kv != e.kv {
                    put(&mut ents, id, Some(n));
                }
            } else if hatch_old.contains(&t) {
                put(&mut ents, id, None);
            } else if hatch_free.contains(&t) {
                let mut e = e;
                e.kv.retain(|(k, _)| k != super::hatch::KEY);
                put(&mut ents, id, Some(e));
            }
        }
        let mut fresh: Vec<(String, Ent)> = hatch_new.into_iter().collect();
        fresh.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, e) in fresh {
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            ents.push((id, Some(e)));
        }
    }
    out.extend(solids.into_iter().enumerate().filter(|(i, _)| !done.contains(i)).map(|(_, s)| s));
    (out, ents, remap, released)
}

/// The climbing entities a ceiling's ladders want, by their keys.
fn ladder_ents(p: &Part) -> Vec<(String, Ent)> {
    match p {
        Part::Slab(s) => s.ladders.iter().flat_map(|l| super::hatch::entities(s, l)).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::geom::{Mats, Opening, SideSpec, V2, Wall};
    use crate::build::parts::Slab;
    use crate::build::roof::Roof;
    use crate::build::site::{Fence, Ramp, Stair};

    #[test]
    fn group_numbers_do_not_run_over() {
        let used = |v: &[u64]| v.iter().copied().collect::<std::collections::BTreeSet<u64>>();
        assert_eq!(next_free(&used(&[])), 1);
        assert_eq!(next_free(&used(&[1, 7])), 8);
        assert_eq!(next_free(&used(&[1, 2, u64::MAX])), 3);
    }

    #[test]
    fn a_copied_room_gets_groups_of_its_own() {
        let w = Wall { a: [0.0, 0.0], b: [256.0, 0.0], bottom: 0.0, base: 0.0, top: 128.0, t: 12.0, mats: Mats { out: "A".into(), inn: "B".into(), edge: "C".into() }, openings: vec![Opening { kind: "door".into(), at: 64.0, w: 48.0, z0: 0.0, h: 96.0, arch: false, leaf: true, flip: false }], crenel: 0.0 };
        let r = parts::format(&Built { part: Part::Wall(w.clone()), group: Some("r3".into()) });
        let other = parts::format(&Built { part: Part::Wall(Wall { a: [256.0, 0.0], b: [256.0, 256.0], ..w.clone() }), group: Some("r3".into()) });
        let m = Rigid::translate([1000.0, 0.0, 0.0]);
        let (mut map, mut next) = (HashMap::new(), 7u64);
        let (a, tags) = carry_recipe(&r, &m, Some((&mut map, &mut next))).unwrap();
        let (b, _) = carry_recipe(&other, &m, Some((&mut map, &mut next))).unwrap();
        let (a, b) = (parts::parse(&a).unwrap(), parts::parse(&b).unwrap());
        assert_eq!(a.group.as_deref(), Some("r7"));
        assert_eq!(b.group.as_deref(), Some("r7"), "parts of one room stay one room");
        assert_eq!(next, 8);
        let Part::Wall(aw) = &a.part else { panic!() };
        assert_eq!(aw.a, [1000.0, 0.0]);
        assert!(tags.iter().any(|(o, n)| o == &leaf::tag(&w, &w.openings[0]) && n == &leaf::tag(aw, &aw.openings[0])));
        // kept as it is when the piece is only being written down
        let (k, _) = carry_recipe(&r, &Rigid::translate([0.0, 0.0, 0.0]), None).unwrap();
        assert_eq!(parts::parse(&k).unwrap().group.as_deref(), Some("r3"));
    }
    /// Where the vertical line through `p` is inside the brushes: merged (bottom, top) spans.
    fn column(brushes: &[Vec<SideSpec>], p: V2) -> Vec<(f64, f64)> {
        let mut spans: Vec<(f64, f64)> = Vec::new();
        'brush: for b in brushes {
            let (mut lo, mut hi) = (f64::MIN, f64::MAX);
            for s in b {
                let [p0, p1, p2] = s.pts;
                let (a, c) = ([p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]], [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]]);
                // outward: (p2 - p0) × (p1 - p0)
                let n = [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]];
                let rhs = n[0] * (p0[0] - p[0]) + n[1] * (p0[1] - p[1]) + n[2] * p0[2];
                if n[2].abs() < 1e-9 {
                    if rhs < -1e-6 {
                        continue 'brush;
                    }
                } else if n[2] > 0.0 {
                    hi = hi.min(rhs / n[2]);
                } else {
                    lo = lo.max(rhs / n[2]);
                }
            }
            if hi - lo > 1e-3 {
                spans.push((lo, hi));
            }
        }
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in spans {
            match out.last_mut() {
                Some(l) if s.0 <= l.1 + 0.01 => l.1 = l.1.max(s.1),
                _ => out.push(s),
            }
        }
        out
    }

    /// The planes of the faces of each material, put through `m`, as a set: (material, normal, distance).
    fn faces(brushes: &[Vec<SideSpec>], m: &dyn Fn([f64; 3]) -> [f64; 3], mirror: bool) -> std::collections::BTreeSet<(String, [i64; 3], i64)> {
        let mut out = std::collections::BTreeSet::new();
        for s in brushes.iter().flatten() {
            let [p0, p1, p2] = s.pts.map(|p| m(p));
            let (a, c) = ([p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]], [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]]);
            let mut n = [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            n = n.map(|x| x / l);
            let d = n[0] * p0[0] + n[1] * p0[1] + n[2] * p0[2];
            // a mirror turns the winding of the three points: the normal comes out reversed
            let sign = if mirror { -1.0 } else { 1.0 };
            out.insert((s.mat.clone(), n.map(|x| (sign * x * 1000.0).round() as i64), (sign * d * 10.0).round() as i64));
        }
        out
    }

    fn mats() -> Mats {
        Mats { out: "O".into(), inn: "I".into(), edge: "E".into() }
    }

    fn wall(a: V2, b: V2, openings: Vec<Opening>) -> Part {
        Part::Wall(Wall { a, b, bottom: -8.0, base: 0.0, top: 128.0, t: 12.0, mats: mats(), openings, crenel: 0.0 })
    }

    fn roof(shape: &str, rect: Vec<V2>, side: usize, stop: Vec<usize>) -> Part {
        Part::Roof(Roof { shape: shape.into(), rect, side, zb: 128.0, pitch: 35.0, over: 16.0, thick: 8.0, wt: 12.0, fill: true, stop, roof: "R".into(), under: "U".into(), edge: "E".into(), out: "O".into(), inn: "I".into(), attic: String::new(), holes: vec![], glass: String::new(), frame: String::new(), tops: vec![] })
    }

    fn op(kind: &str, at: f64, w: f64, z0: f64, h: f64, leaf: bool) -> Opening {
        Opening { kind: kind.into(), at, w, z0, h, arch: false, leaf, flip: false }
    }

    /// Sets of parts, each built on its own: a room, roofs of every shape (a stopped edge, a single pitch,
    /// an L with equal wings either way), stairs, a ramp, a palisade with a gate up a slope.
    fn scenes() -> Vec<Vec<Part>> {
        let (x0, y0, x1, y1) = (0.0, 0.0, 256.0, 192.0);
        let room = vec![
            wall([x0, y0], [x1, y0], vec![op("door", 80.0, 48.0, 0.0, 96.0, true), op("window", 190.0, 40.0, 48.0, 40.0, false)]),
            wall([x1, y0], [x1, y1], vec![]),
            wall([x1, y1], [x0, y1], vec![op("arch", 128.0, 64.0, 0.0, 100.0, false)]),
            wall([x0, y1], [x0, y0], vec![]),
            Part::Slab(Slab { kind: "floor".into(), poly: vec![[6.0, 6.0], [250.0, 6.0], [250.0, 186.0], [6.0, 186.0]], z0: -8.0, z1: 0.0, top: "T".into(), bottom: "B".into(), rim: "R".into(), holes: vec![], ladders: vec![] }),
            Part::Slab(Slab { kind: "ceiling".into(), poly: vec![[6.0, 6.0], [250.0, 6.0], [250.0, 186.0], [6.0, 186.0]], z0: 120.0, z1: 128.0, top: "T".into(), bottom: "B".into(), rim: "R".into(), holes: vec![vec![[150.0, 40.0], [230.0, 40.0], [230.0, 90.0], [150.0, 90.0]]], ladders: vec![] }),
        ];
        let rect = vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let l = vec![[0.0, 0.0], [512.0, 0.0], [512.0, 256.0], [256.0, 256.0], [256.0, 512.0], [0.0, 512.0]];
        let l2 = vec![[0.0, 0.0], [640.0, 0.0], [640.0, 256.0], [192.0, 256.0], [192.0, 576.0], [0.0, 576.0]];
        vec![
            room,
            vec![roof("gable", rect.clone(), 0, vec![1])],
            vec![roof("gable", rect.clone(), 1, vec![])],
            vec![roof("shed", rect.clone(), 2, vec![0])],
            vec![roof("hip", rect.clone(), 0, vec![])],
            vec![roof("gable", l.clone(), 0, vec![])],
            vec![roof("gable", l.clone(), 1, vec![])],
            vec![roof("gable", l2, 0, vec![])],
            vec![roof("flat", l, 1, vec![])],
            vec![roof("gable", vec![[0.0, 0.0], [512.0, 0.0], [512.0, 192.0], [352.0, 192.0], [352.0, 448.0], [160.0, 448.0], [160.0, 192.0], [0.0, 192.0]], 0, vec![])],
            vec![roof("gable", vec![[0.0, 0.0], [512.0, 0.0], [512.0, 128.0], [416.0, 128.0], [416.0, 448.0], [96.0, 448.0], [96.0, 128.0], [0.0, 128.0]], 0, vec![])],
            vec![
                Part::Stair(Stair { a: [10.0, 20.0], b: [170.0, 40.0], w: 48.0, bottom: -8.0, z0: 0.0, z1: 120.0, tread: "T".into(), side: "S".into() }),
                Part::Ramp(Ramp { a: [300.0, 10.0], b: [380.0, 90.0], w: 40.0, bottom: 0.0, z0: 0.0, z1: 48.0, top: "T".into(), side: "S".into() }),
            ],
            vec![Part::Fence(Fence { kind: "stake".into(), a: [0.0, 300.0], b: [200.0, 300.0], bottom: -16.0, base: 0.0, h: 48.0, mat: "M".into(), gates: vec![(60.0, 48.0)], ground: vec![0.0, 4.0, 10.0, 18.0, 20.0, 24.0, 30.0, 36.0], turn: false })],
            vec![Part::Fence(Fence { kind: "stake".into(), a: [0.0, 520.0], b: [190.0, 520.0], bottom: -16.0, base: 0.0, h: 48.0, mat: "M".into(), gates: vec![], ground: vec![], turn: false })],
            vec![Part::Fence(Fence { kind: "rail".into(), a: [0.0, 400.0], b: [150.0, 460.0], bottom: -16.0, base: 0.0, h: 48.0, mat: "M".into(), gates: vec![(110.0, 48.0)], ground: vec![], turn: false })],
        ]
    }

    fn brushes(parts: &[Part]) -> Vec<Vec<SideSpec>> {
        let add = parts.iter().map(|p| Built { part: p.clone(), group: Some("r1".into()) }).collect();
        crate::build::plan(&[], &[], add).expect("builds").add.into_iter().flat_map(|(_, s)| s).collect()
    }

    /// Built again from its mirrored recipe, every part stands exactly where the mirror puts its brushes:
    /// walls keep their inside in, openings their places, roofs their ridge and stopped edges.
    #[test]
    fn a_moved_part_keeps_its_name_and_outputs() {
        let w = Wall { a: [0.0, 0.0], b: [256.0, 0.0], bottom: 0.0, base: 0.0, top: 128.0, t: 12.0, mats: mats(), openings: vec![], crenel: 0.0 };
        let old_b = Built { part: Part::Wall(w.clone()), group: Some("r1".into()) };
        let conn = ["\tconnections", "\t{", "\t\t\"OnUser1\" \"lamp,TurnOn,,0,-1\"", "\t}", ""].join("\n");
        let old = crate::doc::Head {
            kv: vec![("id".into(), "7".into()), ("classname".into(), "func_detail".into()), ("targetname".into(), "wall_n".into()), (parts::KEY.into(), parts::format(&old_b))],
            conn: conn.clone(),
        };
        let nb = Built { part: moved(&old_b.part, &|p| [p[0] + 2600.0, p[1]], 0.0), group: old_b.group.clone() };
        let (kv, c) = carried_kv(old.clone(), Some(&nb));
        assert_eq!(c, conn);
        assert!(kv.contains(&("targetname".into(), "wall_n".into())));
        assert!(!kv.iter().any(|(k, _)| k == "id"));
        let recipes: Vec<&String> = kv.iter().filter(|(k, _)| k == parts::KEY).map(|x| &x.1).collect();
        assert_eq!(recipes, vec![&parts::format(&nb)]);
        // let go as plain brushes: still named and wired, no recipe
        let (kv, c) = carried_kv(old, None);
        assert_eq!(c, conn);
        assert!(kv.contains(&("targetname".into(), "wall_n".into())) && !kv.iter().any(|(k, _)| k == parts::KEY));
    }

    #[test]
    fn a_mirrored_recipe_builds_the_mirror_image() {
        for (axis, c) in [(0usize, 300.0), (1, -40.5)] {
            let f = move |p: [f64; 2]| {
                let mut q = p;
                q[axis] = clean(2.0 * c - p[axis]);
                q
            };
            for (n, parts) in scenes().iter().enumerate() {
                let a = brushes(parts);
                let m: Vec<Part> = parts.iter().map(|p| mirrored(p, &f, 0.0)).collect();
                let b = brushes(&m);
                let mut checked = 0;
                for i in -60..150 {
                    for j in -60..150 {
                        let p = [i as f64 * 5.3 + 0.37, j as f64 * 5.3 + 0.71];
                        let (ca, cb) = (column(&a, p), column(&b, f(p)));
                        let same = ca.len() == cb.len() && ca.iter().zip(&cb).all(|(x, y)| (x.0 - y.0).abs() < 0.05 && (x.1 - y.1).abs() < 0.05);
                        assert!(same, "scene {n} axis {axis}: at {p:?} {ca:?} vs mirrored {cb:?}");
                        checked += !ca.is_empty() as usize;
                    }
                }
                assert!(checked > 10, "scene {n}: {checked} columns");
                // every face keeps its material: a wall's outside stays outside
                let mf = |p: [f64; 3]| {
                    let q = f([p[0], p[1]]);
                    [q[0], q[1], p[2]]
                };
                let (fa, fb) = (faces(&a, &mf, true), faces(&b, &|p| p, false));
                let near = |x: &(String, [i64; 3], i64), y: &(String, [i64; 3], i64)| x.0 == y.0 && (0..3).all(|k| (x.1[k] - y.1[k]).abs() <= 1) && (x.2 - y.2).abs() <= 2;
                let lone_a: Vec<_> = fa.iter().filter(|x| !fb.iter().any(|y| near(x, y))).collect();
                let lone_b: Vec<_> = fb.iter().filter(|y| !fa.iter().any(|x| near(x, y))).collect();
                assert!(lone_a.is_empty() && lone_b.is_empty(), "scene {n} axis {axis}: faces by material differ: {lone_a:?} / {lone_b:?}");
                // and back again: the same recipe
                let back: Vec<Part> = m.iter().map(|p| mirrored(p, &f, 0.0)).collect();
                assert_eq!(&back, parts, "scene {n} axis {axis}: mirrored twice");
            }
        }
    }

    /// A leaf in a mirrored wall is turned round, so its hinge is where the mirror puts the old one.
    #[test]
    fn a_mirrored_door_hangs_on_the_mirrored_side() {
        let w = Wall { a: [0.0, 0.0], b: [256.0, 0.0], bottom: 0.0, base: 0.0, top: 128.0, t: 12.0, mats: mats(), openings: vec![op("door", 80.0, 48.0, 0.0, 96.0, true)], crenel: 0.0 };
        // a door model: hinge at its origin, the leaf along +Y
        let bx = ([-1.5, 0.0, 0.0], [1.5, 48.0, 96.0]);
        let f = |p: [f64; 2]| [clean(600.0 - p[0]), p[1]];
        let (h0, _) = leaf::placement(&w, &w.openings[0], &bx);
        let Part::Wall(m) = mirrored(&Part::Wall(w.clone()), &f, 0.0) else { panic!() };
        assert!(m.openings[0].flip && m.openings[0].leaf);
        let (h1, _) = leaf::placement(&m, &m.openings[0], &bx);
        let want = f([h0[0] as f64, h0[1] as f64]);
        assert!((h1[0] as f64 - want[0]).abs() < 0.01 && (h1[1] as f64 - want[1]).abs() < 3.0, "hinge {h0:?} -> {h1:?}, want {want:?}");
        // the hinge was at the low end of the opening, now at the high end
        assert!(h0[0] < 80.0 && h1[0] as f64 > 600.0 - 80.0);
    }
}
