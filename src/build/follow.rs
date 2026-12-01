//! Built parts under the ordinary brush tools. A part is rebuilt from its recipe (`rh_part`), so a
//! change made to its brushes by hand must reach the recipe in the same step, or the next build edit
//! puts the old part back. A whole part moved or turned about the vertical takes its recipe and its
//! leaves along; a whole part deleted takes its leaves; any other change (part of a part, a vertex
//! edit, a tilt or a mirror) leaves plain func_detail brushes with no recipe, which the build tool no
//! longer touches.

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

/// The plan part of a rigid motion when it only turns about the vertical: (point map, rise).
fn flat_motion(m: &Rigid) -> Option<(impl Fn([f64; 2]) -> [f64; 2] + '_, f64)> {
    let r = &m.r;
    let tilt = r[0][2].abs() + r[1][2].abs() + r[2][0].abs() + r[2][1].abs() + (r[2][2] - 1.0).abs();
    if tilt > 1e-6 || r[0][0] * r[1][1] - r[0][1] * r[1][0] <= 0.0 {
        return None;
    }
    Some((
        move |p: [f64; 2]| {
            let q = m.point([p[0], p[1], 0.0]);
            [clean(q[0]), clean(q[1])]
        },
        m.t[2],
    ))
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
            (s.z0, s.z1) = (z(s.z0), z(s.z1));
            Part::Slab(s)
        }
        Part::Roof(r) => {
            let mut r = r.clone();
            r.rect = r.rect.iter().map(|v| f(*v)).collect();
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

/// New leaf props of a moved wall, by the old tag of each.
fn new_leaves(world: &World, old: &Part, new: &Part) -> HashMap<String, Ent> {
    let mut out = HashMap::new();
    let (Part::Wall(a), Part::Wall(b)) = (old, new) else { return out };
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return out };
    for (oa, ob) in a.openings.iter().zip(&b.openings).filter(|(o, _)| o.leaf) {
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

/// Brings the recipes of the built parts touched by an ordinary brush change in line with it. `m`: the
/// rigid motion of the change, when it is one. Returns the changes to apply and the new ids of brushes
/// that had to move to a new entity (old id → new id), for the selection.
pub fn follow(world: &mut World, m: Option<&Rigid>, solids: Vec<SolidCh>, mut ents: Vec<EntCh>) -> (Vec<SolidCh>, Vec<EntCh>, HashMap<u64, u64>) {
    let mut remap = HashMap::new();
    let Some(cache) = world.get_resource::<BuiltCache>() else { return (solids, ents, remap) };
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
        return (solids, ents, remap);
    }
    let motion = m.and_then(flat_motion);
    let leaves: Vec<(u64, String, Ent)> = {
        let ed = world.resource::<Editor>();
        ed.doc.points().filter_map(|(id, e)| e.get(leaf::KEY).map(|t| (id, t.to_string(), e.clone()))).collect()
    };
    // copied rooms get groups of their own, or a copy and its original would be edited as one room
    let mut next_group = super::room::next_group(&cache.parts)[1..].parse::<u64>().unwrap_or(1);
    let mut copied_groups: HashMap<String, String> = HashMap::new();
    let mut out: Vec<SolidCh> = Vec::new();
    let mut done: HashSet<usize> = HashSet::new();
    let mut plans: Vec<(u64, Vec<usize>)> = groups.into_iter().collect();
    plans.sort_by_key(|p| p.0);
    for (eid, idx) in plans {
        done.extend(idx.iter().copied());
        if let Some((built, all)) = by_ent.get(&eid) {
            // a part already on the map
            let touched: HashSet<u64> = idx.iter().map(|i| solids[*i].0).collect();
            let whole = all.iter().all(|s| touched.contains(s));
            let gone = whole && idx.iter().all(|i| solids[*i].1.is_none());
            let tags = leaf_tags(&built.part);
            if gone {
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
                (Some((f, dz)), true) => Some(Built { part: moved(&built.part, f, *dz), group: built.group.clone() }),
                _ => None,
            };
            let kv = new_built.as_ref().map(recipe_kv).unwrap_or_else(plain_kv);
            let owner = SolidOwner::New { id: world.resource_mut::<Editor>().doc.alloc_id(), kv, conn: String::new() };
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
                Some(nb) => new_leaves(world, &built.part, &nb.part),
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
                (Some((f, dz)), true) => Some(Built { part: moved(&built.part, f, *dz), group }),
                _ => None,
            };
            let kv = new_built.as_ref().map(recipe_kv).unwrap_or_else(plain_kv);
            for i in &idx {
                let (id, t, o) = solids[*i].clone();
                let SolidOwner::New { id: oid, conn, .. } = o else { continue };
                out.push((id, t, SolidOwner::New { id: oid, kv: kv.clone(), conn }));
            }
            let tags = leaf_tags(&built.part);
            let moved_leaves = match &new_built {
                Some(nb) => new_leaves(world, &built.part, &nb.part),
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
    out.extend(solids.into_iter().enumerate().filter(|(i, _)| !done.contains(i)).map(|(_, s)| s));
    (out, ents, remap)
}
