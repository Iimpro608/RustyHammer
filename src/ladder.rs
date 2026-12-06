//! «Приставная лестница»: a ladder the player climbs, as Garry's Mod plays it — `func_useableladder` from the
//! game's bin/base.fgd (two end points the player's feet go between) with an `info_ladder_dismount` where he
//! steps off at the top and at the bottom. A brush `func_ladder` also exists in garrysmod.fgd, but it needs a
//! hand-made invisible block in front of the wall; the two points are what a person drags, and the editor
//! can check them the way the game does.
//!
//! The engine traces a standing player's box (32 × 32 × 72 units, feet at the point) at both ends when the map
//! starts; a blocked end makes the ladder do nothing, so the points stand a hand off the wall.

use std::collections::HashSet;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::doc::{Doc, Ent, fmt_num};
use crate::editor::Editor;

pub const CLASS: &str = "func_useableladder";
pub const DISMOUNT: &str = "info_ladder_dismount";

/// Half the player's width; the climb line stands this plus one unit off the wall.
const HULL: f64 = 16.0;
const HULL_H: f64 = 72.0;
pub const OFF: f64 = HULL + 1.0;
/// Where the player is put at the top: behind the wall's face, far enough for his whole box.
const STEP_IN: f64 = HULL + 8.0;
/// Where he is put at the bottom: in front of the climb line.
const STEP_OUT: f64 = 32.0;
/// Shorter than this is a step, not a ladder.
pub const MIN_HEIGHT: f64 = 48.0;

pub type V3 = [f64; 3];

fn add(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}

fn fmt3(v: V3) -> String {
    format!("{} {} {}", fmt_num(v[0] as f32), fmt_num(v[1] as f32), fmt_num(v[2] as f32))
}

fn parse3(s: Option<&str>) -> Option<V3> {
    let v: Vec<f64> = s?.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

/// Whole units: a point between them would make the saved file and the check disagree.
fn round3(v: V3) -> V3 {
    v.map(|c| c.round())
}

/// A ladder worked out from where it was dragged, before it is put down.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// Feet at the bottom and at the top.
    pub p0: V3,
    pub p1: V3,
    /// Out of the wall, level.
    pub n: V3,
    pub down: V3,
    /// None when there is no floor at the top to step onto.
    pub up: Option<V3>,
    pub warns: Vec<String>,
    pub refuse: Option<String>,
}

/// Level unit normal out of the wall, or none for a face that is not upright.
pub fn level(n: V3) -> Option<V3> {
    let l = (n[0] * n[0] + n[1] * n[1]).sqrt();
    (l > 0.7).then(|| [n[0] / l, n[1] / l, 0.0])
}

/// Floor height near `z` under (x, y): the top of a block or the ground, searched from `z + up` down `reach`.
fn floor(b: &crate::brushes::Brushes, x: f64, y: f64, z: f64, up: f64, reach: f64) -> Option<f64> {
    let f = b.ground_z(x, y, z + up, 0.0, &HashSet::new())?;
    (f >= z - reach && f <= z + up).then_some(f)
}

/// Whether the player's box with its feet at `p` (shrunk by half a unit) is inside a block that stops him.
/// The box is inside a convex block when no plane of the block has all eight corners outside it.
pub fn blocked(b: &crate::brushes::Brushes, p: V3) -> Option<u64> {
    let lo = [p[0] - HULL + 0.5, p[1] - HULL + 0.5, p[2] + 0.5];
    let hi = [p[0] + HULL - 0.5, p[1] + HULL - 0.5, p[2] + HULL_H - 0.5];
    for (id, i) in &b.info {
        let g = &i.geo;
        if g.disp || g.trigger || (0..3).any(|k| g.hi[k] <= lo[k] || g.lo[k] >= hi[k]) {
            continue;
        }
        let outside = g.planes.iter().any(|(n, d)| {
            (0..8).all(|c| {
                let q = [0, 1, 2].map(|k| if c >> k & 1 == 1 { hi[k] } else { lo[k] });
                n[0] * q[0] + n[1] * q[1] + n[2] * q[2] > *d
            })
        });
        if !outside {
            return Some(*id);
        }
    }
    None
}

fn metres(u: f64) -> String {
    format!("{:.1}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The ladder from a point at the bottom of a wall's face `a`, the height dragged to `top`, and the face's
/// normal. The bottom goes down to the floor in front of the wall when it is close below.
pub fn plan(b: &crate::brushes::Brushes, a: V3, top: f64, n: V3) -> Plan {
    let Some(n) = level(n) else {
        let p = round3(a);
        return Plan { p0: p, p1: p, n: [1.0, 0.0, 0.0], down: p, up: None, warns: Vec::new(), refuse: Some("Лестницу ставят к отвесной стене".into()) };
    };
    let foot = add(a, n, OFF);
    let z0 = floor(b, foot[0], foot[1], a[2], 24.0, 96.0).unwrap_or(a[2]);
    let p0 = round3([foot[0], foot[1], z0]);
    let p1 = round3([foot[0], foot[1], top.max(z0)]);
    let out = add(p0, n, STEP_OUT);
    let down = round3([out[0], out[1], floor(b, out[0], out[1], p0[2], 24.0, 48.0).unwrap_or(p0[2])]);
    let inn = add(a, n, -STEP_IN);
    let up = floor(b, inn[0], inn[1], p1[2], 18.0, 16.0).map(|z| round3([inn[0], inn[1], z]));
    let mut warns = Vec::new();
    let refuse = (p1[2] - p0[2] < MIN_HEIGHT).then(|| format!("тяните выше: лестница от {} м", metres(MIN_HEIGHT)));
    if refuse.is_none() {
        if up.is_none() {
            warns.push("Наверху не на что сойти: за верхом лестницы нет пола. Доведите её до верха стены или поставьте площадку".into());
        } else if up.is_some_and(|u| blocked(b, u).is_some()) {
            warns.push("Наверху тесно: там, где игрок сходит, нет места во весь рост".into());
        }
        let h = p1[2] - p0[2];
        let steps = (h / 16.0).ceil().max(1.0) as usize;
        if let Some(id) = (0..=steps).find_map(|k| blocked(b, [p0[0], p0[1], p0[2] + h * k as f64 / steps as f64])) {
            let at = b.info.get(&id).map_or(p0[2], |i| i.geo.lo[2].max(p0[2]));
            warns.push(format!("Путь лестницы проходит сквозь блок на высоте {} м: в игре по ней не залезть. Уберите блок или поставьте её в другом месте", metres(at - p0[2])));
        }
    }
    Plan { p0, p1, n, down, up, warns, refuse }
}

/// The plan of a ladder already on the map, from its keys and its step-off points.
pub fn of_entity(doc: &Doc, b: &crate::brushes::Brushes, id: u64) -> Option<Plan> {
    let e = doc.get(id)?;
    let (p, q) = (parse3(e.get("point0"))?, parse3(e.get("point1"))?);
    let (p0, p1) = if p[2] <= q[2] { (p, q) } else { (q, p) };
    let downs: Vec<V3> = dismounts(doc, id).iter().filter_map(|d| doc.get(*d).and_then(|e| e.vec3("origin")).map(|o| [o[0] as f64, o[1] as f64, o[2] as f64])).collect();
    let low = downs.iter().filter(|d| (d[2] - p0[2]).abs() < (d[2] - p1[2]).abs()).copied().next();
    let n = low.and_then(|d| level([d[0] - p0[0], d[1] - p0[1], 0.0])).unwrap_or([1.0, 0.0, 0.0]);
    // the wall's face is OFF behind the line
    let mut plan = plan(b, add(p0, n, -OFF), p1[2], n);
    plan.p0 = p0;
    plan.p1 = p1;
    Some(plan)
}

/// The step-off points that belong to a ladder: those naming it.
pub fn dismounts(doc: &Doc, id: u64) -> Vec<u64> {
    let Some(name) = doc.get(id).and_then(|e| e.get("targetname")).filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { return Vec::new() };
    doc.points().filter(|(_, e)| e.class().eq_ignore_ascii_case(DISMOUNT) && e.get("target").is_some_and(|t| t.eq_ignore_ascii_case(&name))).map(|(i, _)| i).collect()
}

/// The ladder and its step-off points as new entities: (ladder, dismounts).
pub fn entities(doc: &Doc, p: &Plan) -> (Ent, Vec<Ent>) {
    let (plain, target) = crate::mech::fresh_name(doc, "Лестница");
    let mut l = Ent { kv: vec![("classname".into(), CLASS.into())], subs: String::new() };
    l.set("origin", fmt3(p.p0));
    l.set("point0", fmt3(p.p0));
    l.set("point1", fmt3(p.p1));
    l.set("spawnflags", "0");
    l.set("StartDisabled", "0");
    l.set("targetname", target.clone());
    l.set(crate::mech::NAME_KEY, plain);
    let mut out = Vec::new();
    for at in std::iter::once(p.down).chain(p.up) {
        let mut d = Ent { kv: vec![("classname".into(), DISMOUNT.into())], subs: String::new() };
        d.set("origin", fmt3(at));
        d.set("target", target.clone());
        out.push(d);
    }
    (l, out)
}

/// Puts a ladder down: the ladder and its step-off points in one undo step, the ladder selected.
pub fn place(world: &mut World, a: V3, top: f64, n: V3) -> Result<Value, String> {
    let p = plan(world.resource::<crate::brushes::Brushes>(), a, top, n);
    if let Some(r) = &p.refuse {
        return Err(r.clone());
    }
    let (states, id) = {
        let mut ed = world.resource_mut::<Editor>();
        let (l, ds) = entities(&ed.doc, &p);
        let id = ed.doc.alloc_id();
        let mut states = vec![(id, Some(l))];
        for d in ds {
            states.push((ed.doc.alloc_id(), Some(d)));
        }
        (states, id)
    };
    let ids: Vec<u64> = states.iter().map(|s| s.0).collect();
    crate::editor::apply(world, "Лестница", states)?;
    world.resource_mut::<crate::brushes::BrushSel>().ids.clear();
    world.resource_mut::<crate::editor::Selection>().ids = [id].into_iter().collect();
    Ok(json!({"id": id, "dismounts": &ids[1..], "point0": p.p0, "point1": p.p1, "up": p.up, "down": p.down, "warns": p.warns}))
}

/// The ladder fitted to a ladder model: its climb line in front of the box side facing `toward`.
pub fn fit_model(lo: V3, hi: V3, origin: V3, yaw: f64, toward: V3) -> (V3, f64, V3) {
    let (s, c) = yaw.to_radians().sin_cos();
    let rot = |v: V3| [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]];
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let sides = [([1.0, 0.0, 0.0], [hi[0], mid[1]]), ([-1.0, 0.0, 0.0], [lo[0], mid[1]]), ([0.0, 1.0, 0.0], [mid[0], hi[1]]), ([0.0, -1.0, 0.0], [mid[0], lo[1]])];
    let best = sides
        .iter()
        .map(|(n, at)| (rot(*n), rot([at[0], at[1], 0.0])))
        .max_by(|a, b| {
            let f = |x: &(V3, V3)| x.0[0] * (toward[0] - origin[0] - x.1[0]) + x.0[1] * (toward[1] - origin[1] - x.1[1]);
            f(a).total_cmp(&f(b))
        })
        .unwrap();
    let a = [origin[0] + best.1[0], origin[1] + best.1[1], origin[2] + lo[2]];
    (a, origin[2] + hi[2], best.0)
}

fn origin(e: &Ent) -> Option<V3> {
    parse3(e.get("origin"))
}

fn near(a: V3, b: V3) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1.0)
}

/// A copied ladder (duplicate, paste, a row) is a ladder of its own: its points go where its origin went, it
/// gets names of its own, and so do its step-off points — copied with it, or copied from the original.
fn copies(doc: &mut Doc, states: &mut Vec<(u64, Option<Ent>)>) {
    // every edit passes here, a sculpt dab too: the map's names are gathered only when a ladder is new
    if !states.iter().any(|(id, after)| after.as_ref().is_some_and(|a| a.class().eq_ignore_ascii_case(CLASS)) && doc.get(*id).is_none()) {
        return;
    }
    let mut names = crate::mech::Names::of(doc);
    let mut extra: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut taken: HashSet<usize> = HashSet::new();
    for i in 0..states.len() {
        let (id, Some(after)) = &states[i] else { continue };
        if doc.get(*id).is_some() || !after.class().eq_ignore_ascii_case(CLASS) {
            continue;
        }
        // the original: the ladder of that name, or, for one without a name, the one with the same points
        let old = after.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase);
        let same = |e: &Ent| match &old {
            Some(n) => e.get("targetname").is_some_and(|t| t.eq_ignore_ascii_case(n)),
            None => e.get("point0") == after.get("point0") && e.get("point1") == after.get("point1"),
        };
        let Some((src_id, src)) = doc.points().find(|(_, e)| e.class().eq_ignore_ascii_case(CLASS) && same(e)).map(|(i, e)| (i, e.clone())) else { continue };
        let old = old.unwrap_or_default();
        let (Some(o0), Some(o1)) = (origin(&src), origin(after)) else { continue };
        let by = [o1[0] - o0[0], o1[1] - o0[1], o1[2] - o0[2]];
        let src_downs: Vec<(u64, V3)> = dismounts(doc, src_id).into_iter().filter_map(|d| doc.get(d).and_then(origin).map(|o| (d, o))).collect();
        let mut e = after.clone();
        if e.get("point0") == src.get("point0") && e.get("point1") == src.get("point1") {
            for k in ["point0", "point1"] {
                if let Some(p) = parse3(e.get(k)) {
                    e.set(k, fmt3(add(p, by, 1.0)));
                }
            }
        }
        let mut head = crate::doc::Head { kv: std::mem::take(&mut e.kv), conn: String::new() };
        names.fresh_copy(&mut head);
        e.kv = head.kv;
        let new = e.get("targetname").unwrap_or_default().to_string();
        // step-off copies in the same change: those standing where the original's stand, shifted the same way
        let mine: Vec<usize> = (0..states.len())
            .filter(|j| !taken.contains(j))
            .filter(|j| {
                let (did, d) = &states[*j];
                doc.get(*did).is_none()
                    && d.as_ref().is_some_and(|d| {
                        d.class().eq_ignore_ascii_case(DISMOUNT)
                            && d.get("target").is_some_and(|t| t.eq_ignore_ascii_case(&old))
                            && origin(d).is_some_and(|o| src_downs.iter().any(|(_, s)| near(add(o, by, -1.0), *s)))
                    })
            })
            .collect();
        states[i].1 = Some(e);
        if mine.is_empty() {
            for (d, at) in &src_downs {
                let Some(mut c) = doc.get(*d).map(crate::editor::clone_for_copy) else { continue };
                c.set("origin", fmt3(add(*at, by, 1.0)));
                c.set("target", new.clone());
                extra.push((doc.alloc_id(), Some(c)));
            }
        } else {
            for j in mine {
                taken.insert(j);
                if let Some(d) = states[j].1.as_mut() {
                    d.set("target", new.clone());
                }
            }
        }
    }
    states.extend(extra);
}

/// Ladder end points follow the ladder when it is moved; its step-off points go with it, and away with it.
pub fn follow(doc: &mut Doc, states: &mut Vec<(u64, Option<Ent>)>) {
    copies(doc, states);
    let doc: &Doc = doc;
    let mut extra: Vec<(u64, Option<Ent>)> = Vec::new();
    let have: HashSet<u64> = states.iter().map(|s| s.0).collect();
    for (id, after) in states.iter_mut() {
        let Some(before) = doc.get(*id) else { continue };
        if !before.class().eq_ignore_ascii_case(CLASS) {
            continue;
        }
        let ds: Vec<u64> = dismounts(doc, *id).into_iter().filter(|d| !have.contains(d)).collect();
        let Some(after) = after else {
            extra.extend(ds.into_iter().map(|d| (d, None)));
            continue;
        };
        let (Some(o0), Some(o1)) = (parse3(before.get("origin")), parse3(after.get("origin"))) else { continue };
        let by = [o1[0] - o0[0], o1[1] - o0[1], o1[2] - o0[2]];
        if by.iter().all(|c| c.abs() < 1e-6) || after.get("point0") != before.get("point0") || after.get("point1") != before.get("point1") {
            continue;
        }
        for k in ["point0", "point1"] {
            if let Some(p) = parse3(after.get(k)) {
                after.set(k, fmt3(add(p, by, 1.0)));
            }
        }
        for d in ds {
            let Some(mut e) = doc.get(d).cloned() else { continue };
            if let Some(o) = parse3(e.get("origin")) {
                e.set("origin", fmt3(add(o, by, 1.0)));
                extra.push((d, Some(e)));
            }
        }
    }
    states.extend(extra);
}

// ------------------------------------------------------------------------------------------ drawing

/// Every ladder on the map, worked out when the map changes: climb line, step-off points, and whether it has
/// a problem (only the selected one is checked against the blocks).
#[derive(Resource, Default)]
pub struct Drawn {
    rev: Option<(u64, Option<u64>)>,
    /// climb, top, facing, step-offs, has a problem, is the selected one
    list: Vec<(V3, V3, V3, Vec<V3>, bool, bool)>,
}

fn prepare(world: &mut World) {
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let sel = {
        let s = world.resource::<crate::editor::Selection>();
        (s.ids.len() == 1).then(|| *s.ids.iter().next().unwrap())
    };
    let key = Some((ed.revision, sel));
    if world.resource::<Drawn>().rev == key {
        return;
    }
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return };
    let mut list = Vec::new();
    let mut warns = None;
    for (id, e) in ed.doc.points() {
        if !e.class().eq_ignore_ascii_case(CLASS) {
            continue;
        }
        let checked = Some(id) == sel;
        let Some(p) = (if checked { of_entity(&ed.doc, b, id) } else { light(&ed.doc, id) }) else { continue };
        let downs: Vec<V3> = dismounts(&ed.doc, id).iter().filter_map(|d| ed.doc.get(*d).and_then(|e| e.vec3("origin")).map(|o| [o[0] as f64, o[1] as f64, o[2] as f64])).collect();
        if checked {
            warns = Some((id, p.warns.clone()));
        }
        list.push((p.p0, p.p1, p.n, downs, checked && !p.warns.is_empty(), checked));
    }
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        u.ladder.warns = warns;
    }
    world.insert_resource(Drawn { rev: key, list });
}

/// The line of a ladder without asking the blocks.
fn light(doc: &Doc, id: u64) -> Option<Plan> {
    let e = doc.get(id)?;
    let (p, q) = (parse3(e.get("point0"))?, parse3(e.get("point1"))?);
    let (p0, p1) = if p[2] <= q[2] { (p, q) } else { (q, p) };
    let low = dismounts(doc, id).iter().filter_map(|d| doc.get(*d).and_then(|e| e.vec3("origin"))).map(|o| [o[0] as f64, o[1] as f64, o[2] as f64]).find(|d| (d[2] - p0[2]).abs() < (d[2] - p1[2]).abs());
    let n = low.and_then(|d| level([d[0] - p0[0], d[1] - p0[1], 0.0])).unwrap_or([1.0, 0.0, 0.0]);
    Some(Plan { p0, p1, n, down: p0, up: None, warns: Vec::new(), refuse: None })
}

fn bevy(p: V3) -> Vec3 {
    Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))
}

/// A ladder as it will be climbed: the path with arrows up it, the player's box at both ends, and a ring
/// with a stalk where he steps off. Nothing like rungs: the game shows none.
pub fn draw_one<C: GizmoConfigGroup>(g: &mut Gizmos<C>, p0: V3, p1: V3, n: V3, downs: &[V3], col: Color) {
    let side = [-n[1], n[0], 0.0];
    g.line(bevy(p0), bevy(p1), col);
    let mut z = p0[2] + 24.0;
    while z < p1[2] - 8.0 {
        let tip = [p0[0], p0[1], z];
        for s in [-8.0, 8.0] {
            let q = add([p0[0], p0[1], z - 8.0], side, s);
            g.line(bevy(q), bevy(tip), col);
        }
        z += 32.0;
    }
    for p in [p0, p1] {
        let lo = [p[0] - HULL, p[1] - HULL, p[2]];
        let hi = [p[0] + HULL, p[1] + HULL, p[2] + HULL_H];
        let c = (0..8).map(|i| bevy([0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] })));
        let c: Vec<Vec3> = c.collect();
        for i in 0..8usize {
            for k in 0..3 {
                let j = i | (1 << k);
                if j != i {
                    g.line(c[i], c[j], col.with_alpha(0.35));
                }
            }
        }
    }
    let step = Color::srgb(1.0, 0.5, 1.0);
    for d in downs {
        let q = bevy(*d);
        g.circle(Isometry3d::new(q + Vec3::Y * 1.0, Quat::from_rotation_arc(Vec3::Z, Vec3::Y)), 12.0, step);
        g.line(q, q + Vec3::Y * 40.0, step);
    }
}

/// The selected ladder shows through walls and roofs; the others only where the blocks leave them in view,
/// or every ladder inside a house would show through its roof.
fn draw(mut over: Gizmos<crate::mech::MechGizmos>, mut g: Gizmos, d: Res<Drawn>) {
    for (p0, p1, n, downs, bad, picked) in &d.list {
        let col = if *bad { Color::srgb(1.0, 0.55, 0.2) } else { Color::srgb(0.45, 0.95, 0.55) };
        if *picked {
            draw_one(&mut over, *p0, *p1, *n, downs, col);
        } else {
            draw_one(&mut g, *p0, *p1, *n, downs, col);
        }
    }
}

pub fn add_systems(app: &mut App) {
    app.init_resource::<Drawn>().add_systems(Update, (prepare, draw).chain());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_ladder_is_climbed_on_the_side_facing_the_view() {
        // a ladder model 32 wide, 4 deep, 128 tall, turned a quarter: its +X side now faces +Y
        let (a, top, n) = fit_model([-2.0, -16.0, 0.0], [2.0, 16.0, 128.0], [100.0, 0.0, 10.0], 90.0, [100.0, 500.0, 50.0]);
        assert!((n[1] - 1.0).abs() < 1e-9, "{n:?}");
        assert!((a[0] - 100.0).abs() < 1e-9 && (a[1] - 2.0).abs() < 1e-9 && (a[2] - 10.0).abs() < 1e-9, "{a:?}");
        assert_eq!(top, 138.0);
    }

    #[test]
    fn a_moved_ladder_takes_its_points_and_step_offs() {
        const MAP: &str = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"func_useableladder\"\n\t\"targetname\" \"lestnica_1\"\n\t\"origin\" \"0 0 0\"\n\t\"point0\" \"0 0 0\"\n\t\"point1\" \"0 0 128\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"info_ladder_dismount\"\n\t\"target\" \"lestnica_1\"\n\t\"origin\" \"32 0 0\"\n}\n";
        let mut doc = Doc::from_text("m.vmf".into(), MAP.into()).unwrap();
        let mut moved = doc.get(2).unwrap().clone();
        moved.set("origin", "64 0 8");
        let mut states = vec![(2, Some(moved))];
        follow(&mut doc, &mut states);
        let l = states[0].1.as_ref().unwrap();
        assert_eq!((l.get("point0"), l.get("point1")), (Some("64 0 8"), Some("64 0 136")));
        assert_eq!(states.len(), 2);
        assert_eq!(states[1].1.as_ref().unwrap().get("origin"), Some("96 0 8"));
        let mut gone = vec![(2, None)];
        follow(&mut doc, &mut gone);
        assert_eq!(gone, vec![(2, None), (3, None)]);

        // a copy alone: its points shift, it has a name of its own, and a step-off of its own
        let mut copy = crate::editor::clone_for_copy(doc.get(2).unwrap());
        copy.set("origin", "0 200 0");
        let mut states = vec![(100, Some(copy.clone()))];
        follow(&mut doc, &mut states);
        let l = states[0].1.as_ref().unwrap();
        assert_eq!((l.get("point0"), l.get("point1")), (Some("0 200 0"), Some("0 200 128")));
        let name = l.get("targetname").unwrap().to_string();
        assert_ne!(name, "lestnica_1");
        assert_eq!(states.len(), 2);
        let d = states[1].1.as_ref().unwrap();
        assert_eq!((d.get("target"), d.get("origin")), (Some(name.as_str()), Some("32 200 0")));

        // copied with its step-off: that copy is re-aimed, no third one is made
        let mut dc = crate::editor::clone_for_copy(doc.get(3).unwrap());
        dc.set("origin", "32 200 0");
        let mut states = vec![(100, Some(copy)), (101, Some(dc))];
        follow(&mut doc, &mut states);
        assert_eq!(states.len(), 2);
        let name = states[0].1.as_ref().unwrap().get("targetname").unwrap().to_string();
        assert_eq!(states[1].1.as_ref().unwrap().get("target"), Some(name.as_str()));

        // a ladder without a name is found by its points
        let mut doc = Doc::from_text("m.vmf".into(), MAP.replace("\t\"targetname\" \"lestnica_1\"\n", "")).unwrap();
        let mut copy = crate::editor::clone_for_copy(doc.get(2).unwrap());
        copy.set("origin", "10 0 0");
        let mut states = vec![(100, Some(copy))];
        follow(&mut doc, &mut states);
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].1.as_ref().unwrap().get("point1"), Some("10 0 128"));
    }
}
