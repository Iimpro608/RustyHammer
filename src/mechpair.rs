//! «Двустворчатая дверь»: two leaves in one opening that open and close together, swinging apart on hinges at
//! the outer edges or sliding apart. Both leaves carry one targetname and `chainstodoor` naming it (Door base,
//! «Linked Door»): the engine passes the player's E and a touch on either leaf to the other one, so they never
//! echo each other, and one row aimed at the name moves both.
//!
//! A map made elsewhere reads as a pair too when two doors chain to each other, or open each other with
//! OnOpen → Open (rp_duskfall's 38 pairs do that through logic_branch guards).

use std::collections::HashSet;

use bevy::prelude::*;
use serde_json::json;

use crate::actions::ActionResult;
use crate::doc::{Head, SolidOwner, fmt_num};
use crate::editor::Editor;
use crate::mech::{self, NAME_KEY};
use crate::outputs;

pub const CHAIN: &str = "chainstodoor";

type Box3 = ([f64; 3], [f64; 3]);

fn door_class(h: &Head) -> bool {
    let c = h.class().to_ascii_lowercase();
    (c == "func_door" || c == "func_door_rotating") && mech::mech_kind(h).is_empty()
}

fn named(h: &Head) -> Option<&str> {
    h.get("targetname").filter(|n| !n.is_empty())
}

/// Two doors are one pair: one chains to the other's name, or each opens the other when it opens.
pub fn is_pair(a: &Head, b: &Head) -> bool {
    if !door_class(a) || !door_class(b) {
        return false;
    }
    let chains = |x: &Head, y: &Head| x.get(CHAIN).zip(named(y)).is_some_and(|(c, n)| c.eq_ignore_ascii_case(n));
    if chains(a, b) || chains(b, a) {
        return true;
    }
    let opens = |x: &Head, y: &Head| named(y).is_some_and(|n| outputs::rows(&x.conn).iter().any(|r| r.event.eq_ignore_ascii_case("OnOpen") && r.input.eq_ignore_ascii_case("Open") && r.target.eq_ignore_ascii_case(n)));
    opens(a, b) && opens(b, a)
}

/// The other leaf of the door `id`.
pub fn pair_of(ix: &mech::Index, id: u64) -> Option<u64> {
    let h = ix.heads.get(&id)?;
    if !door_class(h) {
        return None;
    }
    let mut cands: HashSet<u64> = HashSet::new();
    if let Some(c) = h.get(CHAIN).filter(|c| !c.is_empty()) {
        cands.extend(ix.reach(c));
    }
    if let Some(n) = named(h) {
        cands.extend(ix.heads.iter().filter(|(_, o)| o.get(CHAIN).is_some_and(|c| c.eq_ignore_ascii_case(n))).map(|(i, _)| *i));
    }
    for r in outputs::rows(&h.conn) {
        if r.event.eq_ignore_ascii_case("OnOpen") && r.input.eq_ignore_ascii_case("Open") {
            cands.extend(ix.reach(&r.target));
        }
    }
    cands.remove(&id);
    let mut found: Vec<u64> = cands.into_iter().filter(|o| ix.heads.get(o).is_some_and(|oh| is_pair(h, oh))).collect();
    found.sort_unstable();
    (found.len() == 1).then(|| found[0])
}

/// The pair the door `id` is a leaf of, the lower id first.
pub fn leaves(doc: &crate::doc::Doc, id: u64) -> Option<[u64; 2]> {
    let h = doc.head(id)?;
    if !door_class(&h) {
        return None;
    }
    let ix = mech::index(doc, 0);
    let o = pair_of(&ix, id)?;
    Some([id.min(o), id.max(o)])
}

/// Two brush owners that are one pair, the lower id first; cheap enough for every frame.
pub fn owners_pair(doc: &crate::doc::Doc, owners: &HashSet<Option<u64>>) -> Option<[u64; 2]> {
    if owners.len() != 2 {
        return None;
    }
    let mut v: Vec<u64> = owners.iter().copied().collect::<Option<Vec<u64>>>()?;
    v.sort_unstable();
    let (a, b) = (doc.head(v[0])?, doc.head(v[1])?);
    is_pair(&a, &b).then(|| [v[0], v[1]])
}

/// Whether the pair swings (false: slides).
pub fn swings(h: &Head) -> bool {
    h.class().eq_ignore_ascii_case("func_door_rotating")
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt_num(v[0] as f32), fmt_num(v[1] as f32), fmt_num(v[2] as f32))
}

/// Keys that make two leaves side by side along the long side of their opening (`a` the low one) swing apart
/// on upright hinges at the outer edges, or slide apart into the walls. `rev` turns both the other way. None
/// takes a key away.
pub fn leaf_keys(swing: bool, a: Box3, b: Box3, rev: bool, keep_a: u32, keep_b: u32) -> [Vec<(String, Option<String>)>; 2] {
    let all = ([0, 1, 2].map(|k| a.0[k].min(b.0[k])), [0, 1, 2].map(|k| a.1[k].max(b.1[k])));
    let long_x = all.1[0] - all.0[0] >= all.1[1] - all.0[1];
    let (l, s) = if long_x { (0, 1) } else { (1, 0) };
    let mid = |x: Box3| [0, 1, 2].map(|k| (x.0[k] + x.1[k]) / 2.0);
    let s_ = |k: &str, v: String| (k.to_string(), Some(v));
    let none = |k: &str| (k.to_string(), None);
    let base = mech::SF_DOOR_USE | mech::SF_DOOR_TOGGLE;
    if swing {
        let keep = |f: u32| f & !(mech::SF_ROT_X | mech::SF_ROT_Y | mech::SF_ROT_REVERSE | base);
        let (ca, cb) = (mid(a), mid(b));
        let mut oa = ca;
        oa[l] = a.0[l];
        let mut ob = cb;
        ob[l] = b.1[l];
        let mut fa = ca;
        fa[l] = a.1[l];
        let mut fb = cb;
        fb[l] = b.0[l];
        let deg = if rev { -90.0 } else { 90.0 };
        // the free edge of each leaf goes to the same side of the opening
        let side = |p: [f64; 3], o: [f64; 3], d: f64| (mech::turn(p, o, 0, d)[s] - o[s]).signum();
        let rev_b = side(fb, ob, 90.0) != side(fa, oa, deg);
        let flags = |keep_f: u32, r: bool| (keep(keep_f) | base | if r { mech::SF_ROT_REVERSE } else { 0 }).to_string();
        let leaf = |o: [f64; 3], f: String| vec![s_("classname", "func_door_rotating".into()), s_("origin", fmt3(o)), s_("spawnflags", f), s_("solidbsp", "0".into()), none("movedir"), none("lip"), none("forceclosed")];
        let mut ka = leaf(oa, flags(keep_a, rev));
        let mut kb = leaf(ob, flags(keep_b, rev_b));
        for k in [&mut ka, &mut kb] {
            k.push(s_("distance", "90".into()));
        }
        [ka, kb]
    } else {
        let keep = |f: u32| f & !base;
        let dirs = if long_x { ["0 180 0", "0 0 0"] } else { ["0 270 0", "0 90 0"] };
        let leaf = |x: Box3, d: &str, keep_f: u32| {
            let dv = mech::dir_of({
                let p: Vec<f64> = d.split(' ').map(|t| t.parse().unwrap_or(0.0)).collect();
                [p[0], p[1], p[2]]
            });
            let span = mech::slide_span(x.0, x.1, dv);
            // a hand's width stays out of the wall to take hold of
            let lip = span - (span - 8.0).max(8.0);
            vec![
                s_("classname", "func_door".into()),
                s_("movedir", d.into()),
                s_("lip", fmt_num(lip as f32)),
                s_("spawnflags", (keep(keep_f) | base).to_string()),
                s_("forceclosed", "0".into()),
                none("origin"),
                none("distance"),
                none("solidbsp"),
            ]
        };
        [leaf(a, dirs[0], keep_a), leaf(b, dirs[1], keep_b)]
    }
}

fn apply_keys(h: &mut Head, kv: &[(String, Option<String>)]) {
    for (k, v) in kv {
        match v {
            Some(v) => h.set(k, v.clone()),
            None => h.remove(k),
        }
    }
}

/// The brushes of the selection (or of the door `door`) cut into two halves along the long side of their box,
/// made one pair of leaves: the door keeps its id, name and links and becomes the low leaf. One undo step.
pub fn make(world: &mut World, ids: Option<Vec<u64>>, door: Option<u64>, swing: bool) -> ActionResult {
    let brushes: Vec<u64> = match (door, ids) {
        (Some(d), _) => mech::brushes_of(world, d).0,
        (None, Some(v)) => v,
        (None, None) => world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect(),
    };
    if brushes.is_empty() {
        return Err("Сначала выберите блок".into());
    }
    let boxes: Vec<(u64, Box3)> = {
        let b = world.resource::<crate::brushes::Brushes>();
        let mut v = Vec::new();
        for s in &brushes {
            let i = b.info.get(s).ok_or_else(|| format!("нет блока {s}"))?;
            if i.geo.disp {
                return Err("Рельеф не может стать дверью".into());
            }
            v.push((*s, (i.geo.lo, i.geo.hi)));
        }
        v
    };
    let all = boxes.iter().fold(boxes[0].1, |acc, (_, x)| ([0, 1, 2].map(|k| acc.0[k].min(x.0[k])), [0, 1, 2].map(|k| acc.1[k].max(x.1[k]))));
    let long_x = all.1[0] - all.0[0] >= all.1[1] - all.0[1];
    let l = if long_x { 0 } else { 1 };
    if all.1[l] - all.0[l] < 16.0 {
        return Err("Слишком узко для двух створок".into());
    }
    let mid = ((all.0[l] + all.1[l]) / 2.0).round();
    let head = {
        let ed = world.resource::<Editor>();
        let h = match door {
            Some(d) => {
                let h = ed.doc.head(d).ok_or(format!("нет вещи {d}"))?;
                if !door_class(&h) {
                    return Err("Двустворчатой можно сделать только дверь, которая едет или висит на петлях".into());
                }
                if leaves(&ed.doc, d).is_some() {
                    return Err("Эта дверь уже двустворчатая".into());
                }
                Some(h)
            }
            None => None,
        };
        h
    };
    let swing = head.as_ref().map_or(swing, swings);
    // names: the door's own, or a new «Дверь N» both leaves share
    let (plain, target) = match head.as_ref().and_then(|h| named(h).map(str::to_string)) {
        Some(t) => (mech::shown_name(head.as_ref().unwrap()), t),
        None => {
            let doc = &world.resource::<Editor>().doc;
            let mut names = mech::Names::of(doc);
            let plain = head.as_ref().map(mech::shown_name).filter(|p| !p.is_empty()).unwrap_or_else(|| names.next_plain("Дверь"));
            let t = names.unique(&mech::translit(&plain));
            (plain, t)
        }
    };
    // the cut, piece by piece: wholly on one side stays whole
    let mut solids: Vec<crate::brushes::SolidChange> = Vec::new();
    // the old pieces go after the new ones are in: a door left without blocks for a moment would go with them
    let mut gone: Vec<crate::brushes::SolidChange> = Vec::new();
    let mut moved = Vec::new();
    let (mut box_a, mut box_b): (Option<Box3>, Option<Box3>) = (None, None);
    let grow = |acc: &mut Option<Box3>, x: Box3| {
        *acc = Some(match *acc {
            None => x,
            Some(a) => ([0, 1, 2].map(|k| a.0[k].min(x.0[k])), [0, 1, 2].map(|k| a.1[k].max(x.1[k]))),
        })
    };
    let a_id;
    let b_id;
    {
        let mut ed = world.resource_mut::<Editor>();
        a_id = door.unwrap_or_else(|| ed.doc.alloc_id());
        b_id = ed.doc.alloc_id();
        let mut base_kv: Vec<(String, String)> = match &head {
            Some(h) => h.kv.iter().filter(|(k, _)| k != "id").cloned().collect(),
            None => mech::new_keys(if swing { "swing" } else { "slide" }, all.0, all.1).into_iter().filter(|(k, _)| k != mech::MECH_KEY).collect(),
        };
        let mut hb = Head { kv: base_kv.clone(), conn: String::new() };
        hb.set("targetname", target.clone());
        if !plain.is_empty() {
            hb.set(NAME_KEY, plain.clone());
        }
        hb.set(CHAIN, target.clone());
        base_kv = hb.kv.clone();
        let owner_b = SolidOwner::New { id: b_id, kv: base_kv.clone(), conn: String::new() };
        let owner_a_new = SolidOwner::New { id: a_id, kv: base_kv, conn: String::new() };
        for (s, (lo, hi)) in &boxes {
            let (Some(text), Some(old)) = (ed.doc.solid(*s).map(str::to_string), ed.doc.solid_owner(*s).cloned()) else { continue };
            // the door's own owner: one made this session lives only in its blocks, not as an entity yet
            let owner_a = if door.is_some() { old.clone() } else { owner_a_new.clone() };
            let side = if hi[l] <= mid + 0.5 {
                Some(0)
            } else if lo[l] >= mid - 0.5 {
                Some(1)
            } else {
                None
            };
            let (pa, pb) = if long_x { ([mid, 0.0, 0.0], [mid, 1.0, 0.0]) } else { ([1.0, mid, 0.0], [0.0, mid, 0.0]) };
            match side {
                Some(k) => {
                    let (owner, bx) = if k == 0 { (owner_a, &mut box_a) } else { (owner_b.clone(), &mut box_b) };
                    grow(bx, (*lo, *hi));
                    if door.is_some() && k == 0 {
                        continue;
                    }
                    let nid = ed.doc.alloc_id();
                    let t = crate::reshape::with_new_ids(&text, nid, || ed.doc.alloc_id());
                    gone.push((*s, None, old));
                    solids.push((nid, Some(t), owner));
                    moved.push(nid);
                }
                None => {
                    let nid = ed.doc.alloc_id();
                    let (left, right) = crate::reshape::clip(&text, pa, pb, nid, || ed.doc.alloc_id()).map_err(|_| "Эту дверь не разрезать пополам: выберите её блоки по одному")?;
                    let mut la = *hi;
                    la[l] = mid;
                    let mut rb = *lo;
                    rb[l] = mid;
                    grow(&mut box_a, (*lo, la));
                    grow(&mut box_b, (rb, *hi));
                    let aid = ed.doc.alloc_id();
                    let left = crate::reshape::with_new_ids(&left, aid, || ed.doc.alloc_id());
                    gone.push((*s, None, old));
                    solids.push((aid, Some(left), owner_a));
                    solids.push((nid, Some(right), owner_b.clone()));
                    moved.push(aid);
                    moved.push(nid);
                }
            }
        }
        if door.is_some() {
            moved.extend(boxes.iter().filter(|(_, (_, hi))| hi[l] <= mid + 0.5).map(|(s, _)| *s));
        }
    }
    solids.extend(gone);
    let (Some(box_a), Some(box_b)) = (box_a, box_b) else { return Err("Половины не получилось: выберите блок шире".into()) };
    crate::brushes::apply_hand_edit(world, "Двустворчатая дверь", solids, &moved)?;
    // both leaves get their hinge or way in the same step
    let mut joined = Vec::new();
    {
        let doc = &world.resource::<Editor>().doc;
        let ha = doc.head(a_id).ok_or("нет створки")?;
        let hb = doc.head(b_id).ok_or("нет створки")?;
        let rev = mech::flags(&ha) & mech::SF_ROT_REVERSE != 0;
        let [ka, kb] = leaf_keys(swing, box_a, box_b, rev, mech::flags(&ha), mech::flags(&hb));
        let mut na = ha.clone();
        apply_keys(&mut na, &ka);
        na.set("targetname", target.clone());
        if !plain.is_empty() {
            na.set(NAME_KEY, plain.clone());
        }
        na.set(CHAIN, target.clone());
        na.remove(mech::TILT_KEY);
        let mut nb = hb.clone();
        apply_keys(&mut nb, &kb);
        nb.remove(mech::TILT_KEY);
        joined.push((a_id, ha, na));
        joined.push((b_id, hb, nb));
    }
    crate::editor::join_heads(world, joined)?;
    let all_ids: Vec<u64> = {
        let ed = world.resource::<Editor>();
        ed.doc.solids().filter(|(_, o)| matches!(o.entity(), Some(e) if e == a_id || e == b_id)).map(|(s, _)| s).collect()
    };
    crate::brushes::select(world, all_ids, false, None, None);
    Ok(json!({"leaves": [a_id, b_id], "name": target, "swing": swing}))
}

/// The pair swings apart or slides apart now; speed, wait, sounds, lock and name stay. One undo step.
pub fn set_kind(world: &mut World, id: u64, swing: bool) -> ActionResult {
    let [a, b] = leaves(&world.resource::<Editor>().doc, id).ok_or("это не двустворчатая дверь")?;
    let (ba, bb) = (mech::brushes_of(world, a).1.ok_or("нет блоков")?, mech::brushes_of(world, b).1.ok_or("нет блоков")?);
    let doc = &world.resource::<Editor>().doc;
    let (ha, hb) = (doc.head(a).ok_or("нет створки")?, doc.head(b).ok_or("нет створки")?);
    // the low leaf along the opening is the first
    let l = {
        let lo = [ba.0[0].min(bb.0[0]), ba.0[1].min(bb.0[1])];
        let hi = [ba.1[0].max(bb.1[0]), ba.1[1].max(bb.1[1])];
        if hi[0] - lo[0] >= hi[1] - lo[1] { 0 } else { 1 }
    };
    let ((la, lha), (lb, lhb)) = if ba.0[l] <= bb.0[l] { ((ba, (a, ha)), (bb, (b, hb))) } else { ((bb, (b, hb)), (ba, (a, ha))) };
    let rev = swings(&lha.1) && mech::flags(&lha.1) & mech::SF_ROT_REVERSE != 0;
    let [ka, kb] = leaf_keys(swing, la, lb, rev, mech::flags(&lha.1), mech::flags(&lhb.1));
    let mut heads = Vec::new();
    for ((i, h), k) in [(lha, ka), (lhb, kb)] {
        let mut n = h.clone();
        apply_keys(&mut n, &k);
        // a sliding door goes at units per second, a hinged one at degrees: 100 is a fair start for both
        if swings(&h) != swing {
            n.set("speed", "100");
        }
        heads.push((i, n));
    }
    outputs::apply_heads(world, "Створки", heads, None)?;
    Ok(json!({"leaves": [a, b], "swing": swing}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door(kv: &[(&str, &str)], conn: &str) -> Head {
        Head { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), conn: conn.into() }
    }

    #[test]
    fn leaves_swing_apart_to_one_side() {
        let a = ([0.0, 0.0, 0.0], [64.0, 8.0, 112.0]);
        let b = ([64.0, 0.0, 0.0], [128.0, 8.0, 112.0]);
        let [ka, kb] = leaf_keys(true, a, b, false, 0, 0);
        let get = |k: &[(String, Option<String>)], key: &str| k.iter().find(|x| x.0 == key).and_then(|x| x.1.clone()).unwrap_or_default();
        assert_eq!(get(&ka, "origin"), "0 4 56");
        assert_eq!(get(&kb, "origin"), "128 4 56");
        let (fa, fb) = (get(&ka, "spawnflags").parse::<u32>().unwrap(), get(&kb, "spawnflags").parse::<u32>().unwrap());
        // mirrored: one turns the other way, both open with E and stay
        assert_eq!(fa & mech::SF_ROT_REVERSE, 0);
        assert_ne!(fb & mech::SF_ROT_REVERSE, 0);
        assert_eq!(fa & 288, 288);
        let ta = mech::turn([64.0, 4.0, 56.0], [0.0, 4.0, 56.0], 0, 90.0);
        let tb = mech::turn([64.0, 4.0, 56.0], [128.0, 4.0, 56.0], 0, -90.0);
        assert!((ta[1] - 4.0).signum() == (tb[1] - 4.0).signum());
        let [sa, sb] = leaf_keys(false, a, b, false, 0, 0);
        assert_eq!((get(&sa, "movedir"), get(&sb, "movedir")), ("0 180 0".to_string(), "0 0 0".to_string()));
        assert!(sa.iter().any(|x| x.0 == "origin" && x.1.is_none()));
    }

    #[test]
    fn pairs_by_chain_or_by_rows() {
        let a = door(&[("classname", "func_door_rotating"), ("targetname", "gate"), (CHAIN, "gate")], "");
        let b = door(&[("classname", "func_door_rotating"), ("targetname", "gate"), (CHAIN, "gate")], "");
        assert!(is_pair(&a, &b));
        let x = door(&[("classname", "func_door_rotating"), ("targetname", "l1")], "\"OnOpen\" \"l2\x1bOpen\x1b\x1b0\x1b-1\"");
        let y = door(&[("classname", "func_door_rotating"), ("targetname", "l2")], "\"OnOpen\" \"l1\x1bOpen\x1b\x1b0\x1b-1\"");
        assert!(is_pair(&x, &y));
        let z = door(&[("classname", "func_door_rotating"), ("targetname", "l3")], "");
        assert!(!is_pair(&x, &z));
        let lift = door(&[("classname", "func_door"), ("targetname", "gate"), (CHAIN, "gate"), (mech::MECH_KEY, "lift")], "");
        assert!(!is_pair(&a, &lift));
    }
}
