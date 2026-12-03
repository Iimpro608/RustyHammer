//! «Править»: a built part picked in the view takes over the card. A change on the card or a drag of
//! its handles goes into the part's recipe, and the part is made again with its neighbours' joints.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;

use super::geom::{self, V2, Wall, add2, dot2, len2, mul2, seg_dist, sub2};
use super::parts::{Built, Part};
use super::{Action, Actions, BuildUi, BuiltCache, Found, Frame, HouseReq, Kind, Plan, bottom_for, follow, plan, plinth, room};
use crate::scene::to_bevy;

/// What an edit was refused with when it would change nothing; the card does not show it.
pub const NOTHING: &str = "нечего менять";

#[derive(Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct EditSet {
    #[serde(default)]
    pub a: Option<V2>,
    #[serde(default)]
    pub b: Option<V2>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub thick: Option<f64>,
    /// By card slot: out, in, edge, floor, ceil, roof, under, stone, stone_top.
    #[serde(default)]
    pub mats: Option<HashMap<String, String>>,
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub pitch: Option<f64>,
    #[serde(default)]
    pub over: Option<f64>,
    #[serde(default)]
    pub gables: Option<bool>,
    /// What goes under a roof, a code of `attic::ATTICS`.
    #[serde(default)]
    pub attic: Option<String>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub rise: Option<f64>,
    #[serde(default)]
    pub fence: Option<String>,
    #[serde(default)]
    pub fence_h: Option<f64>,
    #[serde(default)]
    pub found_h: Option<f64>,
    /// Battlement height, 0 to take them off.
    #[serde(default)]
    pub crenel: Option<f64>,
    /// A tower's outer radius and number of sides (with `room`).
    #[serde(default)]
    pub radius: Option<f64>,
    #[serde(default)]
    pub sides: Option<usize>,
}

/// The card's values a part can take, to see what the user changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Vals {
    height: f64,
    thick: f64,
    out: String,
    inn: String,
    edge: String,
    fm: String,
    cm: String,
    mr: String,
    mu: String,
    stone: String,
    stone_top: String,
    roof_shape: usize,
    pitch: f64,
    over: f64,
    gables: bool,
    attic: usize,
    rise: f64,
    stair_w: f64,
    fence_kind: usize,
    fence_h: f64,
    found_h: f64,
    ends: Option<[V2; 2]>,
    crenel: f64,
    ramp_rise: f64,
    ramp_w: f64,
    tower_r: f64,
    tower_shape: usize,
}

pub fn vals(u: &BuildUi) -> Vals {
    Vals {
        height: u.height,
        thick: u.thick,
        out: u.mats.out.clone(),
        inn: u.mats.inn.clone(),
        edge: u.mats.edge.clone(),
        fm: u.fm.clone(),
        cm: u.cm.clone(),
        mr: u.mr.clone(),
        mu: u.mu.clone(),
        stone: u.stone.clone(),
        stone_top: u.stone_top.clone(),
        roof_shape: u.roof_shape,
        pitch: u.pitch,
        over: u.over,
        gables: u.gables,
        attic: u.attic,
        rise: u.rise,
        stair_w: u.stair_w,
        fence_kind: u.fence_kind,
        fence_h: u.fence_h,
        found_h: u.found_h,
        ends: u.ends,
        crenel: u.crenel_now(),
        ramp_rise: u.ramp_rise,
        ramp_w: u.ramp_w,
        tower_r: u.tower_r,
        tower_shape: u.tower_shape,
    }
}

/// Only what differs, so an edit of a room's walls does not also rewrite its floor.
fn diff(o: &Vals, n: &Vals) -> EditSet {
    let f = |a: f64, b: f64| ((a - b).abs() > 1e-6).then_some(b);
    let mut mats = HashMap::new();
    for (k, a, b) in [
        ("out", &o.out, &n.out),
        ("in", &o.inn, &n.inn),
        ("edge", &o.edge, &n.edge),
        ("floor", &o.fm, &n.fm),
        ("ceil", &o.cm, &n.cm),
        ("roof", &o.mr, &n.mr),
        ("under", &o.mu, &n.mu),
        ("stone", &o.stone, &n.stone),
        ("stone_top", &o.stone_top, &n.stone_top),
    ] {
        if a != b {
            mats.insert(k.to_string(), b.clone());
        }
    }
    EditSet {
        height: f(o.height, n.height),
        thick: f(o.thick, n.thick),
        mats: (!mats.is_empty()).then_some(mats),
        shape: (o.roof_shape != n.roof_shape).then(|| super::roof::SHAPES[n.roof_shape.min(super::roof::SHAPES.len() - 1)].0.to_string()),
        pitch: f(o.pitch, n.pitch),
        over: f(o.over, n.over),
        gables: (o.gables != n.gables).then_some(n.gables),
        attic: (o.attic != n.attic).then(|| super::attic::ATTICS[n.attic.min(super::attic::ATTICS.len() - 1)].0.to_string()),
        width: f(o.stair_w, n.stair_w).or(f(o.ramp_w, n.ramp_w)),
        rise: f(o.rise, n.rise).or(f(o.ramp_rise, n.ramp_rise)),
        crenel: f(o.crenel, n.crenel),
        radius: f(o.tower_r, n.tower_r),
        sides: (o.tower_shape != n.tower_shape).then(|| super::tower::TOWERS[n.tower_shape.min(super::tower::TOWERS.len() - 1)].2),
        fence: (o.fence_kind != n.fence_kind).then(|| super::site::FENCES[n.fence_kind.min(super::site::FENCES.len() - 1)].0.to_string()),
        fence_h: f(o.fence_h, n.fence_h),
        found_h: f(o.found_h, n.found_h),
        a: match (o.ends, n.ends) {
            (Some(x), Some(y)) if x[0] != y[0] => Some(y[0]),
            _ => None,
        },
        b: match (o.ends, n.ends) {
            (Some(x), Some(y)) if x[1] != y[1] => Some(y[1]),
            _ => None,
        },
        ..Default::default()
    }
}

/// A handle of the picked part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    A,
    B,
    Mid,
    Top,
}

/// The picked part.
#[derive(Clone, Debug)]
pub struct Sel {
    pub ent: u64,
    /// The whole room (its group), not just the part.
    pub room: bool,
    /// What the card shows for it.
    pub view: Kind,
    pub label: String,
    pub group: Option<String>,
    /// Its room stands on a plinth; a floor with a drawn underside.
    pub has_found: bool,
    pub under: bool,
    pub vals: Vals,
    /// Load the part into the card again (after «Эта часть / Вся комната»).
    pub reload: bool,
    /// The card asked to remove it.
    pub delete: bool,
    /// Where it stands, to find it again when undo brings back the part as it was.
    pub anchor: [f64; 3],
    /// Its group is a tower ring: the room view offers radius and sides.
    pub tower: bool,
    /// The card asked for a copy of its whole house.
    pub copy: bool,
    /// The card asked to let its plinth go («Отвязать цоколь»).
    pub unlink: bool,
    /// A roof's openings that no longer go into its slopes (after a pitch or size change): kept in the
    /// recipe, not built. The card offers to remove them.
    pub unplaced: usize,
    pub drop_holes: bool,
    /// The recipe the card was loaded from: a rebuild keeps the entity, so a changed recipe (undo, redo,
    /// another tool) is how the card knows to load the part again.
    pub built: Built,
}

/// A handle being dragged.
#[derive(Clone, Debug)]
pub struct EGrab {
    pub h: Handle,
    /// The handle's height: the cursor slides on that plane, and where on it the drag began.
    pub z: f64,
    pub from: V2,
    /// For the top: the cursor's height on the upright plane at the press, and the wall's height then.
    pub zc: f64,
    pub h0: f64,
    pub set: EditSet,
}

/// Height where the ray crosses the upright plane through `m` that faces it.
fn upright_z(o: [f64; 3], d: [f64; 3], m: V2) -> Option<f64> {
    let n = geom::unit2([d[0], d[1]]);
    let den = dot2([d[0], d[1]], n);
    (den.abs() > 1e-6).then(|| o[2] + d[2] * dot2(sub2(m, [o[0], o[1]]), n) / den)
}

fn centroid(p: &[V2]) -> V2 {
    mul2(p.iter().fold([0.0, 0.0], |a, q| add2(a, *q)), 1.0 / p.len().max(1) as f64)
}

/// A point that stays put while the part is edited in place: the middle of its footprint, its base.
fn anchor(p: &Part) -> [f64; 3] {
    match p {
        Part::Wall(w) => {
            let m = mul2(add2(w.a, w.b), 0.5);
            [m[0], m[1], w.base]
        }
        Part::Slab(s) => {
            let c = centroid(&s.poly);
            [c[0], c[1], s.z0]
        }
        Part::Roof(r) => {
            let c = centroid(&r.rect);
            [c[0], c[1], r.zb]
        }
        Part::Stair(s) => [s.a[0], s.a[1], s.z0],
        Part::Fence(f) => {
            let m = mul2(add2(f.a, f.b), 0.5);
            [m[0], m[1], f.base]
        }
        Part::Ramp(r) => [r.a[0], r.a[1], r.z0],
    }
}

fn label(p: &Part) -> &'static str {
    match p {
        Part::Wall(_) => "Стена",
        Part::Slab(s) if s.kind == "found" => "Фундамент",
        Part::Slab(s) if s.kind == "ceiling" => "Потолок",
        Part::Slab(_) => "Пол",
        Part::Roof(_) => "Крыша",
        Part::Stair(_) => "Лестница",
        Part::Fence(_) => "Ограда",
        Part::Ramp(_) => "Клин",
    }
}

fn view_of(p: &Part, room: bool) -> Kind {
    if room {
        return Kind::Room;
    }
    match p {
        Part::Wall(_) => Kind::Wall,
        Part::Slab(s) if s.kind == "found" => Kind::Found,
        Part::Slab(s) if s.kind == "ceiling" => Kind::Ceiling,
        Part::Slab(_) => Kind::Floor,
        Part::Roof(_) => Kind::Roof,
        Part::Stair(_) => Kind::Stairs,
        Part::Fence(_) => Kind::Fence,
        Part::Ramp(_) => Kind::Ramp,
    }
}

/// Ground, a floor or anything lower than thick: not offered as a wall at all.
pub const FLAT: &str = "плоский";

/// A plain brush as a wall, when it is one: an upright box with a level top and bottom, longer than it
/// is thick. Its long faces give the outer (right of a→b) and inner materials, its top the edge.
/// A face of a built wall pushed `dist` along its outward normal by the brush grips, as a change of the
/// wall's recipe: the top is its height, an outer or inner face its thickness (the other face stays), a
/// square free end its length. None for anything else (a reveal, a sill, a mitre, the foot, a part that is
/// not a wall); the brush tool then releases the part.
pub fn face_set(world: &World, solid: u64, side: usize, dist: f64) -> Option<(u64, EditSet)> {
    let (ent, part) = world.resource::<BuiltCache>().parts.iter().find(|f| f.solids.contains(&solid)).map(|f| (f.ent, f.built.part.clone()))?;
    let Part::Wall(w) = &part else { return None };
    let text = world.resource::<crate::editor::Editor>().doc.solid(solid)?.to_string();
    let parsed = crate::brushedit::parse(&text)?;
    let (faces, _) = crate::brush::solid_faces(&parsed);
    let face = faces.iter().find(|x| x.side_index == side && x.verts.len() >= 3)?;
    let (n, p) = (face.normal, face.verts[0]);
    let len = len2(sub2(w.b, w.a));
    if len < 1e-6 {
        return None;
    }
    let dir = mul2(sub2(w.b, w.a), 1.0 / len);
    let left = [-dir[1], dir[0]];
    let mut s = EditSet::default();
    if n[2] > 0.999 {
        // the main top, or the merlons' top over it
        if p[2] < w.top - 0.6 {
            return None;
        }
        let h = w.top - w.base + dist;
        if h < 8.0 {
            return None;
        }
        s.height = Some(h);
    } else if n[2].abs() > 0.01 {
        return None;
    } else if dot2([n[0], n[1]], left).abs() > 0.999 {
        let sign = dot2([n[0], n[1]], left).signum();
        let off = dot2(sub2([p[0], p[1]], w.a), left) * sign;
        // faces stand at t/2; walls written before the pieces went flush have sills and lintels RECESS behind
        if (off - w.t / 2.0).abs() > geom::RECESS + 0.1 {
            return None;
        }
        let t = w.t + dist;
        if t < 2.0 {
            return None;
        }
        let shift = mul2(left, sign * dist / 2.0);
        s.thick = Some(t);
        s.a = Some(add2(w.a, shift));
        s.b = Some(add2(w.b, shift));
    } else if dot2([n[0], n[1]], dir).abs() > 0.999 {
        let along = dot2(sub2([p[0], p[1]], w.a), dir);
        if dot2([n[0], n[1]], dir) < 0.0 && along.abs() < 1.0 {
            s.a = Some(sub2(w.a, mul2(dir, dist)));
        } else if dot2([n[0], n[1]], dir) > 0.0 && (along - len).abs() < 1.0 {
            s.b = Some(add2(w.b, mul2(dir, dist)));
        } else {
            return None;
        }
        if len + dist < 8.0 {
            return None;
        }
    } else {
        return None;
    }
    Some((ent, s))
}

pub fn as_wall(world: &World, sid: u64) -> Result<Wall, String> {
    let text = world.resource::<crate::editor::Editor>().doc.solid(sid).ok_or("нет такого блока")?.to_string();
    let solid = crate::brushedit::parse(&text).ok_or("блок не читается")?;
    if solid.sides.iter().any(|s| s.dispinfo.is_some()) {
        return Err(FLAT.into());
    }
    let (faces, _) = crate::brush::solid_faces(&solid);
    if faces.len() != 6 {
        return Err("стеной становится только брусок из шести граней".into());
    }
    let top = faces.iter().filter(|f| f.normal[2] > 0.999).collect::<Vec<_>>();
    let bot = faces.iter().filter(|f| f.normal[2] < -0.999).collect::<Vec<_>>();
    let sides = faces.iter().filter(|f| f.normal[2].abs() < 1e-3).collect::<Vec<_>>();
    if top.len() != 1 || bot.len() != 1 || sides.len() != 4 {
        return Err("у бруска наклонные грани".into());
    }
    let z1 = top[0].verts.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
    let z0 = bot[0].verts.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
    let q: Vec<V2> = bot[0].verts.iter().map(|v| [v[0], v[1]]).collect();
    if q.len() != 4 {
        return Err("основание бруска не прямоугольник".into());
    }
    let (e0, e1) = (sub2(q[1], q[0]), sub2(q[2], q[1]));
    if dot2(e0, e1).abs() > 1e-3 * len2(e0) * len2(e1) {
        return Err("основание бруска не прямоугольник".into());
    }
    let (long, t) = if len2(e0) >= len2(e1) { (e0, len2(e1)) } else { (e1, len2(e0)) };
    let l = len2(long);
    if z1 - z0 < t {
        return Err(FLAT.into());
    }
    if t < 2.0 || l < 8.0 {
        return Err("брусок слишком мал для стены".into());
    }
    if t > 128.0 {
        return Err("брусок толще 128 — это не стена".into());
    }
    let c = mul2(q.iter().fold([0.0, 0.0], |a, p| add2(a, *p)), 0.25);
    let u = mul2(long, 1.0 / l);
    let (a, b) = (sub2(c, mul2(u, l / 2.0)), add2(c, mul2(u, l / 2.0)));
    let n = geom::left(u);
    let mat = |want: V2| {
        sides
            .iter()
            .find(|f| dot2([f.normal[0], f.normal[1]], want) > 0.999)
            .and_then(|f| solid.sides.get(f.side_index))
            .map(|s| s.material.clone())
            .unwrap_or_else(|| geom::NODRAW.to_string())
    };
    let edge = solid.sides.get(top[0].side_index).map(|s| s.material.clone()).unwrap_or_else(|| geom::NODRAW.to_string());
    let mats = geom::Mats { out: mat([-n[0], -n[1]]), inn: mat(n), edge };
    // a brush standing in the ground keeps its foot there; the wall's base is the ground at its middle
    let skip: HashSet<u64> = world.resource::<BuiltCache>().parts.iter().flat_map(|f| f.solids.iter().copied()).chain([sid]).collect();
    let g = world.get_resource::<crate::brushes::Brushes>().and_then(|br| br.ground_z(c[0], c[1], z1, 0.0, &skip));
    let base = match g {
        Some(g) if g > z0 + 0.5 && g < z1 - 16.0 => g.round(),
        _ => z0,
    };
    let fix = |v: f64| (v * 1000.0).round() / 1000.0;
    Ok(Wall { a: [fix(a[0]), fix(a[1])], b: [fix(b[0]), fix(b[1])], bottom: fix(z0), base, top: fix(z1), t: fix(t), mats, openings: vec![], crenel: 0.0 })
}

/// The built part brush `solid` belongs to, the card slot of its side facing `n` (outward, Source axes)
/// and the words for it: (part entity, slot as `EditSet::mats` names it, words). None for a side no slot
/// paints for sure: the hidden undersides, and the upright sides of a roof with gables, where the edge and
/// the gable fill both stand.
pub fn face_slot(parts: &[Found], solid: u64, n: [f64; 3]) -> Option<(u64, &'static str, &'static str)> {
    let f = parts.iter().find(|f| f.solids.contains(&solid))?;
    let up = n[2];
    let (slot, words) = match &f.built.part {
        Part::Roof(_) => roof_side(up, &f.built.part)?,
        Part::Slab(s) if up < -0.7 && s.kind != "found" && (s.kind == "ceiling" || s.bottom != geom::NODRAW) => ("ceil", "потолок"),
        _ if up < -0.7 => return None,
        Part::Wall(w) => {
            let u = geom::unit2(sub2(w.b, w.a));
            if up > 0.7 || dot2([n[0], n[1]], u).abs() > 0.7 {
                ("edge", "торец стены")
            } else if dot2([n[0], n[1]], geom::left(u)) > 0.0 {
                ("in", "стена изнутри")
            } else {
                ("out", "стена снаружи")
            }
        }
        Part::Slab(s) if s.kind == "found" => if up > 0.7 { ("stone_top", "верх фундамента") } else { ("stone", "фундамент") },
        Part::Slab(s) if up > 0.7 => if s.kind == "ceiling" { ("floor", "верх потолка") } else { ("floor", "пол") },
        Part::Slab(_) => ("edge", "край перекрытия"),
        Part::Stair(_) if up > 0.7 => ("floor", "ступени"),
        Part::Stair(_) => ("edge", "бока лестницы"),
        Part::Ramp(_) if up > 0.2 => ("floor", "пандус"),
        Part::Ramp(_) => ("edge", "бока пандуса"),
        Part::Fence(_) => ("edge", "забор"),
    };
    Some((f.ent, slot, words))
}

fn roof_side(up: f64, p: &Part) -> Option<(&'static str, &'static str)> {
    match p {
        _ if up > 0.2 => Some(("roof", "крыша")),
        // a shut attic leaves the underside undrawn
        Part::Roof(r) if up < -0.2 && r.attic != "shut" => Some(("under", "низ крыши")),
        _ if up < -0.2 => None,
        Part::Roof(r) if !r.fill => Some(("edge", "край крыши")),
        _ => None,
    }
}

/// Picks `ent` (or its room) and puts its values on the card.
pub fn select(world: &mut World, ent: u64, room: bool) -> Result<(), String> {
    let parts = world.resource::<BuiltCache>().parts.clone();
    let f = parts.iter().find(|f| f.ent == ent).ok_or("постройки больше нет")?;
    let room = room && f.built.group.is_some() && !matches!(f.built.part, Part::Stair(_) | Part::Fence(_) | Part::Ramp(_));
    let ring = f.built.group.as_deref().and_then(|g| super::tower::ring_of(&parts, g));
    let group: Vec<&Found> = match &f.built.group {
        Some(g) => parts.iter().filter(|x| x.built.group.as_ref() == Some(g)).collect(),
        None => vec![f],
    };
    let found_hi = match &f.built.part {
        Part::Slab(s) if s.kind == "found" => plinth::ground_span(world, &s.poly).map(|x| x.1),
        _ => None,
    };
    let linked: Vec<Found> = match (&f.built.group, room) {
        (Some(g), true) => plinth::of_group(&parts, g),
        _ => plinth::of_wall(&parts, ent).into_iter().collect(),
    }
    .into_iter()
    .filter_map(|e| parts.iter().find(|x| x.ent == e).cloned())
    .collect();
    let mut u = world.resource_mut::<BuildUi>();
    // the room's own walls, floor and ceiling give the room view its values
    let wall = if room { group.iter().find_map(|x| if let Part::Wall(w) = &x.built.part { Some(w.clone()) } else { None }) } else { None };
    u.ends = match (&f.built.part, room) {
        (Part::Wall(w), false) => Some([w.a, w.b]),
        (Part::Stair(s), _) => Some([s.a, s.b]),
        (Part::Fence(s), _) => Some([s.a, s.b]),
        (Part::Ramp(s), _) => Some([s.a, s.b]),
        _ => None,
    };
    if let Some(r) = &ring {
        u.tower_r = r.r.round();
        if let Some(k) = super::tower::TOWERS.iter().position(|x| x.2 == r.n) {
            u.tower_shape = k;
        }
    }
    match (&f.built.part, &wall) {
        (_, Some(w)) | (Part::Wall(w), None) => {
            u.height = w.top - w.base;
            u.thick = w.t;
            u.mats = w.mats.clone();
            u.crenel = w.crenel >= 1.0;
            if u.crenel {
                u.crenel_h = w.crenel;
            }
        }
        (Part::Slab(s), _) if s.kind == "found" => {
            u.stone = s.rim.clone();
            u.stone_top = s.top.clone();
            if let Some(hi) = found_hi {
                u.found_h = (s.z1 - hi).round();
            }
        }
        (Part::Slab(s), _) => {
            u.fm = s.top.clone();
            u.mats.edge = s.rim.clone();
            if s.bottom != geom::NODRAW {
                u.cm = s.bottom.clone();
            }
        }
        (Part::Roof(r), _) => {
            u.roof_shape = super::roof::SHAPES.iter().position(|s| s.0 == r.shape).unwrap_or(0);
            u.pitch = r.pitch;
            u.over = r.over;
            u.gables = r.fill;
            u.attic = super::attic::shown(&parts, r);
            u.mr = r.roof.clone();
            u.mu = r.under.clone();
            u.mats.edge = r.edge.clone();
        }
        (Part::Stair(s), _) => {
            u.stair_w = s.w;
            u.rise = s.z1 - s.z0;
            u.fm = s.tread.clone();
            u.mats.edge = s.side.clone();
        }
        (Part::Fence(x), _) => {
            u.fence_kind = super::site::FENCES.iter().position(|s| s.0 == x.kind).unwrap_or(0);
            u.fence_h = x.h;
            u.mats.edge = x.mat.clone();
        }
        (Part::Ramp(x), _) => {
            u.ramp_w = x.w;
            u.ramp_rise = x.z1 - x.z0;
            u.fm = x.top.clone();
            u.mats.edge = x.side.clone();
        }
    }
    let mut has_found = false;
    if room {
        for x in &group {
            match &x.built.part {
                Part::Slab(s) if s.kind == "floor" => u.fm = s.top.clone(),
                Part::Slab(s) if s.kind == "ceiling" => u.cm = s.bottom.clone(),
                Part::Slab(s) if s.kind == "found" => {
                    has_found = true;
                    u.stone = s.rim.clone();
                    u.stone_top = s.top.clone();
                }
                Part::Roof(r) => {
                    u.mr = r.roof.clone();
                    u.mu = r.under.clone();
                }
                _ => {}
            }
        }
    }
    if let Some(Part::Slab(s)) = linked.first().map(|x| &x.built.part) {
        has_found = true;
        u.stone = s.rim.clone();
        u.stone_top = s.top.clone();
    }
    let under = matches!(&f.built.part, Part::Slab(s) if s.bottom != geom::NODRAW);
    let v = vals(&u);
    let tower = ring.as_ref().is_some_and(|r| r.n != 4);
    let unplaced = match &f.built.part {
        Part::Roof(r) => super::roof::layout(r).iter().filter(|p| p.is_none()).count(),
        _ => 0,
    };
    let what = if room && tower { "Башня".to_string() } else { label(&f.built.part).to_string() };
    u.sel = Some(Sel { ent, room, view: view_of(&f.built.part, room), label: what, group: f.built.group.clone(), has_found, under, vals: v, reload: false, delete: false, anchor: anchor(&f.built.part), tower: ring.is_some(), copy: false, unlink: false, unplaced, drop_holes: false, built: f.built.clone() });
    u.egrab = None;
    u.plain = None;
    u.error = None;
    Ok(())
}

/// `set` applied to the part or room `ent`, with whatever stands on a raised or lowered foundation.
/// Also returns where the picked part is among the plan's parts, if it is written again.
pub fn edit_plan(world: &World, ent: u64, room: bool, s: &EditSet, sink: f64) -> Result<(Plan, Option<usize>), String> {
    let parts = &world.resource::<BuiltCache>().parts;
    let f = parts.iter().find(|f| f.ent == ent).ok_or("постройки больше нет")?;
    let targets: Vec<&Found> = if room {
        let g = f.built.group.as_ref().ok_or("это не часть комнаты")?;
        let mut v: Vec<&Found> = parts.iter().filter(|x| x.built.group.as_ref() == Some(g)).collect();
        // the picked part first, so its new entity is easy to find
        v.sort_by_key(|x| x.ent != ent);
        v
    } else {
        vec![f]
    };
    let (sel_top, dz) = match (&f.built.part, s.height) {
        (Part::Wall(w), Some(h)) if room => (w.top, h - (w.top - w.base)),
        _ => (0.0, 0.0),
    };
    if dz.abs() > 0.01 {
        // walls of a storey standing on these would be left in the air or cut through
        for x in parts {
            if targets.iter().any(|t| t.ent == x.ent) {
                continue;
            }
            if let Part::Wall(w) = &x.built.part {
                let on = (w.base - sel_top).abs() < 1.0 && targets.iter().any(|t| matches!(&t.built.part, Part::Wall(o) if [w.a, w.b, mul2(add2(w.a, w.b), 0.5)].iter().any(|p| seg_dist(*p, o.a, o.b).0 < o.t)));
                if on {
                    return Err("на этих стенах стоит этаж выше: сначала поменяйте его".into());
                }
            }
        }
    }
    if room && (s.radius.is_some() || s.sides.is_some()) {
        let g = f.built.group.as_deref().ok_or("это не башня")?;
        let ring = super::tower::ring_of(parts, g).ok_or("радиус меняется только у башни")?;
        let (remove, mut add) = super::tower::reshape(parts, g, s.radius.unwrap_or(ring.r), s.sides.unwrap_or(ring.n))?;
        for b in &mut add {
            if let Part::Wall(w) = &mut b.part {
                if w.bottom < w.base - 0.5 {
                    w.bottom = bottom_for(world, w.a, w.b, w.t, w.base, w.top, sink);
                }
            }
        }
        // the new wall nearest to the picked one stands in for it
        let at = anchor(&f.built.part);
        let near = |b: &Built| {
            let q = anchor(&b.part);
            len2(sub2([q[0], q[1]], [at[0], at[1]]))
        };
        let idx = add.iter().enumerate().filter(|(_, b)| label(&b.part) == label(&f.built.part)).min_by(|a, b| near(a.1).total_cmp(&near(b.1))).map(|x| x.0);
        return Ok((plan(parts, &remove, add)?, idx));
    }
    let mut remove = Vec::new();
    let mut add = Vec::new();
    let mut sel_idx = None;
    let mut lift: Option<(Vec<V2>, f64, f64)> = None;
    for t in &targets {
        let mut p = t.built.part.clone();
        apply(world, &mut p, s, room, sel_top, dz, sink, t.ent == ent)?;
        if let (Part::Slab(o), Part::Slab(n)) = (&t.built.part, &p) {
            if o.kind == "found" && (n.z1 - o.z1).abs() > 0.01 {
                lift = Some((o.poly.clone(), o.z1, n.z1 - o.z1));
            }
        }
        if p != t.built.part {
            if t.ent == ent {
                sel_idx = Some(add.len());
            }
            remove.push(t.ent);
            add.push(Built { part: p, group: t.built.group.clone() });
        }
    }
    if let (Some(_), Part::Roof(old)) = (&s.attic, &f.built.part) {
        // the ceiling under the roof goes, comes back or changes its top with the choice
        let new = add.iter().find_map(|b| if let Part::Roof(r) = &b.part { Some(r.clone()) } else { None }).unwrap_or_else(|| old.clone());
        let walls: Vec<Wall> = parts.iter().filter_map(|x| if let Part::Wall(w) = &x.built.part { Some(w.clone()) } else { None }).collect();
        let u = world.resource::<BuildUi>();
        let group = f.built.group.clone().unwrap_or_default();
        let (gone, lay) = super::attic::ceiling_change(parts, &walls, &new, &group, (&u.fm, &u.mats.edge, &u.cm))?;
        remove.extend(gone);
        add.extend(lay);
    }
    if let (false, Some(i), Part::Wall(old)) = (room, sel_idx, &f.built.part) {
        // a corner is shared: the walls meeting the moved end on the same level take it along
        if let Part::Wall(new) = &add[i].part {
            let moves: Vec<(V2, V2)> = [(old.a, new.a), (old.b, new.b)].into_iter().filter(|(o, n)| len2(sub2(*o, *n)) > 0.01).collect();
            if !moves.is_empty() {
                for x in parts {
                    if remove.contains(&x.ent) {
                        continue;
                    }
                    let Part::Wall(w) = &x.built.part else { continue };
                    if (w.base - old.base).abs() > 1.0 {
                        continue;
                    }
                    let to = |p: V2| moves.iter().find(|(o, _)| len2(sub2(p, *o)) < 0.5).map(|m| m.1);
                    let (na, nb) = (to(w.a), to(w.b));
                    if na.is_none() && nb.is_none() {
                        continue;
                    }
                    let mut w = w.clone();
                    w.a = na.unwrap_or(w.a);
                    w.b = nb.unwrap_or(w.b);
                    if len2(sub2(w.b, w.a)) < 8.0 {
                        return Err("соседняя стена стала бы слишком короткой".into());
                    }
                    remove.push(x.ent);
                    add.push(Built { part: Part::Wall(w), group: x.built.group.clone() });
                }
            }
        }
    }
    if let Some((poly, z, d)) = lift {
        // what stands on the foundation goes up or down with its top, its whole room with it
        let on: Vec<u64> = parts.iter().filter(|x| !remove.contains(&x.ent) && rests_on(&x.built.part, z, &poly)).map(|x| x.ent).collect();
        let groups: HashSet<String> = parts.iter().filter(|x| on.contains(&x.ent)).filter_map(|x| x.built.group.clone()).collect();
        for x in parts {
            if remove.contains(&x.ent) || matches!(&x.built.part, Part::Slab(s) if s.kind == "found") {
                continue;
            }
            if on.contains(&x.ent) || x.built.group.as_ref().is_some_and(|g| groups.contains(g)) {
                remove.push(x.ent);
                add.push(Built { part: follow::moved(&x.built.part, &|p| p, d), group: x.built.group.clone() });
            }
        }
    }
    // the plinth under the walls written again follows them; a wall's card also carries its plinth's stone
    let low = |poly: &[V2]| plinth::ground_span(world, poly).map(|(lo, _)| (lo - sink).floor());
    let mut under = plinth::refit(parts, &remove, &add, &low);
    let stone = s.mats.as_ref().is_some_and(|m| m.contains_key("stone") || m.contains_key("stone_top"));
    if let (false, true, Some(pe)) = (room, stone, plinth::of_wall(parts, ent).filter(|e| !remove.contains(e))) {
        if !under.iter().any(|x| x.0 == pe) {
            if let Some(x) = parts.iter().find(|x| x.ent == pe) {
                under.push((pe, x.built.clone()));
            }
        }
        if let Some(x) = under.iter_mut().find(|x| x.0 == pe) {
            apply(world, &mut x.1.part, s, false, 0.0, 0.0, sink, false)?;
        }
    }
    for (e, b) in under {
        if parts.iter().any(|x| x.ent == e && x.built != b) {
            remove.push(e);
            add.push(b);
        }
    }
    if add.is_empty() {
        return Err(NOTHING.into());
    }
    Ok((plan(parts, &remove, add)?, sel_idx))
}

fn rests_on(p: &Part, z: f64, poly: &[V2]) -> bool {
    let near = |v: f64| (v - z).abs() < 1.0;
    match p {
        Part::Wall(w) => near(w.base) && room::inside(poly, mul2(add2(w.a, w.b), 0.5)),
        Part::Stair(s) => near(s.z0) && room::inside(poly, s.a),
        Part::Fence(f) => near(f.base) && room::inside(poly, mul2(add2(f.a, f.b), 0.5)),
        Part::Ramp(r) => near(r.z0) && room::inside(poly, r.a),
        Part::Slab(s) => s.kind != "found" && near(s.z0) && room::inside(poly, centroid(&s.poly)),
        Part::Roof(_) => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply(world: &World, p: &mut Part, s: &EditSet, room: bool, sel_top: f64, dz: f64, sink: f64, picked: bool) -> Result<(), String> {
    let set = |dst: &mut String, k: &str| {
        if let Some(v) = s.mats.as_ref().and_then(|m| m.get(k)) {
            *dst = v.clone();
        }
    };
    let ends = |a: V2, b: V2| (s.a.unwrap_or(a), s.b.unwrap_or(b));
    match p {
        Part::Wall(w) => {
            set(&mut w.mats.out, "out");
            set(&mut w.mats.inn, "in");
            set(&mut w.mats.edge, "edge");
            if let Some(c) = s.crenel {
                w.crenel = c;
            }
            if room {
                if dz.abs() > 0.01 && (w.top - sel_top).abs() < 1.0 {
                    w.top += dz;
                }
            } else {
                if let Some(h) = s.height {
                    w.top = w.base + h;
                }
                if let Some(t) = s.thick {
                    w.t = t;
                }
                let (a, b) = ends(w.a, w.b);
                if a != w.a || b != w.b {
                    if len2(sub2(b, a)) < 8.0 {
                        return Err("стена короче 8 единиц".into());
                    }
                    (w.a, w.b) = (a, b);
                    if w.bottom < w.base - 0.5 {
                        w.bottom = bottom_for(world, a, b, w.t, w.base, w.top, sink);
                    }
                }
            }
            check_wall(w)?;
        }
        Part::Slab(sl) if sl.kind == "found" => {
            set(&mut sl.top, "stone_top");
            set(&mut sl.rim, "stone");
            if let (true, Some(h)) = (picked, s.found_h) {
                let (_, hi) = plinth::ground_span(world, &sl.poly).ok_or("под фундаментом нет земли")?;
                let z1 = (hi + h).round();
                if z1 < sl.z0 + 4.0 {
                    return Err("фундамент ниже 4 единиц".into());
                }
                sl.z1 = z1;
            }
        }
        Part::Slab(sl) => {
            set(&mut sl.top, "floor");
            set(&mut sl.rim, "edge");
            if sl.kind == "ceiling" || sl.bottom != geom::NODRAW {
                set(&mut sl.bottom, "ceil");
            }
            if room && sl.kind == "ceiling" {
                sl.z0 += dz;
                sl.z1 += dz;
            }
        }
        Part::Roof(r) => {
            set(&mut r.roof, "roof");
            set(&mut r.under, "under");
            set(&mut r.edge, "edge");
            set(&mut r.out, "out");
            set(&mut r.inn, "in");
            if let Some(k) = &s.shape {
                r.shape = k.clone();
            }
            if let Some(v) = s.pitch {
                r.pitch = v;
            }
            if let Some(v) = s.over {
                r.over = v;
            }
            if let Some(v) = s.gables {
                r.fill = v;
            }
            if let Some(a) = &s.attic {
                r.attic = a.clone();
            }
            if super::attic::needs_gables(&r.attic) {
                r.fill = true;
            }
            if room {
                r.zb += dz;
            }
        }
        Part::Stair(st) => {
            set(&mut st.tread, "floor");
            set(&mut st.side, "edge");
            if let Some(v) = s.width {
                st.w = v;
            }
            if let Some(v) = s.rise {
                st.z1 = st.z0 + v;
            }
            (st.a, st.b) = ends(st.a, st.b);
            if len2(sub2(st.b, st.a)) < 8.0 {
                return Err("лестница короче 8 единиц".into());
            }
        }
        Part::Fence(fe) => {
            set(&mut fe.mat, "edge");
            if let Some(k) = &s.fence {
                fe.kind = k.clone();
            }
            if let Some(v) = s.fence_h {
                fe.h = v;
            }
            let (a, b) = ends(fe.a, fe.b);
            if a != fe.a || b != fe.b {
                if len2(sub2(b, a)) < 8.0 {
                    return Err("ограда короче 8 единиц".into());
                }
                // gates keep their share of the length
                let k = len2(sub2(b, a)) / len2(sub2(fe.b, fe.a)).max(1e-6);
                for g in &mut fe.gates {
                    g.0 *= k;
                }
                (fe.a, fe.b) = (a, b);
                if !fe.ground.is_empty() || fe.bottom < fe.base - 0.5 {
                    fe.ground = super::fence_ground(world, a, b);
                }
                if fe.bottom < fe.base - 0.5 {
                    fe.bottom = bottom_for(world, a, b, 8.0, fe.base, fe.base + fe.h, sink);
                }
            }
        }
        Part::Ramp(rp) => {
            set(&mut rp.top, "floor");
            set(&mut rp.side, "edge");
            if let Some(v) = s.width {
                rp.w = v;
            }
            if let Some(v) = s.rise {
                rp.z1 = rp.z0 + v;
            }
            let (a, b) = ends(rp.a, rp.b);
            if a != rp.a || b != rp.b {
                if len2(sub2(b, a)) < 8.0 {
                    return Err("клин короче 8 единиц".into());
                }
                (rp.a, rp.b) = (a, b);
                if rp.bottom < rp.z0 - 0.5 {
                    rp.bottom = bottom_for(world, a, b, rp.w, rp.z0, rp.z1, 8.0);
                }
            }
        }
    }
    Ok(())
}

fn check_wall(w: &Wall) -> Result<(), String> {
    let (len, h) = (w.len(), w.top - w.base);
    if h < 16.0 {
        return Err("стена ниже 16 единиц".into());
    }
    if w.openings.iter().any(|o| o.u0() < 1.0 || o.u1() > len - 1.0) {
        return Err("проём не помещается в стену".into());
    }
    if w.openings.iter().any(|o| o.z0 + o.h > h - 4.0) {
        return Err("проём выше стены".into());
    }
    Ok(())
}

/// Ends, base and top of a part that has handles.
fn line_of(p: &Part) -> Option<(V2, V2, f64, Option<f64>)> {
    match p {
        Part::Wall(w) => Some((w.a, w.b, w.base, Some(w.top))),
        Part::Stair(s) => Some((s.a, s.b, s.z0, None)),
        Part::Fence(f) => Some((f.a, f.b, f.base, None)),
        Part::Ramp(r) => Some((r.a, r.b, r.z0, None)),
        _ => None,
    }
}

/// Where each handle stands and which way it points (Source coordinates).
fn handle_spots(p: &Part) -> Vec<(Handle, [f64; 3], [f64; 3])> {
    let Some((a, b, base, top)) = line_of(p) else { return Vec::new() };
    let d = geom::unit2(sub2(b, a));
    let n = [-d[1], d[0]];
    let z = top.unwrap_or(base + 24.0) + 10.0;
    let m = mul2(add2(a, b), 0.5);
    let mut v = vec![(Handle::A, [a[0], a[1], z], [-d[0], -d[1], 0.0]), (Handle::B, [b[0], b[1], z], [d[0], d[1], 0.0]), (Handle::Mid, [m[0], m[1], z], [n[0], n[1], 0.0])];
    if top.is_some() {
        v.push((Handle::Top, [m[0], m[1], z + 30.0], [0.0, 0.0, 1.0]));
    }
    v
}

/// One frame of «Править».
pub(super) fn frame(world: &mut World, f: Frame, typing: bool) {
    let buttons = world.resource::<ButtonInput<MouseButton>>().clone();
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    // undo or redo writes the part again under another id: the same kind of part near the same place
    // is taken to be it
    let sel = world.resource::<BuildUi>().sel.clone();
    let alive = sel.as_ref().and_then(|s| world.resource::<BuiltCache>().parts.iter().find(|p| p.ent == s.ent).cloned());
    if let (Some(s), None) = (&sel, &alive) {
        let again = world
            .resource::<BuiltCache>()
            .parts
            .iter()
            .filter(|p| label(&p.built.part) == s.label)
            .map(|p| {
                let q = anchor(&p.built.part);
                (len2(sub2([q[0], q[1]], [s.anchor[0], s.anchor[1]])).hypot(q[2] - s.anchor[2]), p.ent)
            })
            .filter(|x| x.0 < 48.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| x.1);
        world.resource_mut::<BuildUi>().egrab = None;
        match again {
            Some(e) => {
                let _ = select(world, e, s.room);
            }
            None => world.resource_mut::<BuildUi>().sel = None,
        }
        world.resource_mut::<BuildUi>().ghost_key.clear();
        return;
    }
    let sel = sel.filter(|_| alive.is_some());
    if let Some(s) = &sel {
        // a recipe changed under the card waits while a field is typed in or dragged and until a typed value is
        // sent, or the typed text is lost
        let changed = alive.as_ref().is_some_and(|a| a.built != s.built) && !typing && !buttons.pressed(MouseButton::Left) && world.resource::<BuildUi>().egrab.is_none() && vals(&world.resource::<BuildUi>()) == s.vals;
        if s.reload || changed {
            let _ = select(world, s.ent, s.room);
            return;
        }
        if s.copy {
            let mut ents = super::house::house_of(&world.resource::<BuiltCache>().parts, s.ent);
            // the picked part leads: the copy is worked out from its house
            ents.retain(|e| *e != s.ent);
            ents.insert(0, s.ent);
            let mut u = world.resource_mut::<BuildUi>();
            u.copy = Some((ents, 0));
            u.sel = None;
            u.ghost_key.clear();
            super::clear_ghost(world);
            return;
        }
        if s.drop_holes {
            world.resource_mut::<BuildUi>().sel.as_mut().map(|x| x.drop_holes = false);
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "drop_roof_holes".into(), ent: Some(s.ent), ..Default::default() }));
            return;
        }
        if s.unlink {
            world.resource_mut::<BuildUi>().sel.as_mut().map(|x| x.unlink = false);
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "unplinth".into(), ent: Some(s.ent), room: Some(s.room), ..Default::default() }));
            return;
        }
        if s.delete {
            world.resource_mut::<BuildUi>().sel = None;
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "delete".into(), ent: Some(s.ent), room: Some(s.room), ..Default::default() }));
            return;
        }
        if !typing && (keys.just_pressed(KeyCode::Delete) || keys.just_pressed(KeyCode::Backspace)) && world.resource::<BuildUi>().egrab.is_none() {
            world.resource_mut::<BuildUi>().sel.as_mut().map(|s| s.delete = true);
            return;
        }
    }
    // a change on the card, once the field is let go
    if let Some(s) = &sel {
        let now = vals(&world.resource::<BuildUi>());
        if now != s.vals && !typing && !buttons.pressed(MouseButton::Left) && world.resource::<BuildUi>().egrab.is_none() {
            let set = diff(&s.vals, &now);
            world.resource_mut::<BuildUi>().sel.as_mut().map(|x| x.vals = now);
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "edit".into(), ent: Some(s.ent), room: Some(s.room), set: Some(set), ..Default::default() }));
        }
    }
    if world.resource::<BuildUi>().adopt {
        let p = {
            let mut u = world.resource_mut::<BuildUi>();
            u.adopt = false;
            u.plain.clone()
        };
        if let Some((sid, None)) = p {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "adopt".into(), ent: Some(sid), ..Default::default() }));
        }
    }
    let part = alive.as_ref().map(|a| a.built.part.clone());
    let room_sel = sel.as_ref().is_some_and(|s| s.room);
    // handles of the picked wall, stair or fence, in the window
    let spots: Vec<(Handle, Vec3, Vec3, Option<Vec2>)> = {
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
        match (q.single(world), &part, room_sel) {
            (Ok((cam, gt)), Some(p), false) => handle_spots(p)
                .into_iter()
                .map(|(h, at, dir)| {
                    let at = Vec3::from_array(to_bevy(at));
                    (h, at, Vec3::from_array(to_bevy(dir)), cam.world_to_viewport(gt, at).ok())
                })
                .collect(),
            _ => Vec::new(),
        }
    };
    let grab = world.resource::<BuildUi>().egrab.clone();
    let hot = match (f.ray, grab.as_ref(), f.over_ui) {
        (_, Some(g), _) => Some(g.h),
        (Some((c, _)), None, false) => spots.iter().filter_map(|s| s.3.map(|px| (px.distance(c), s.0))).filter(|x| x.0 < 16.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1),
        _ => None,
    };
    world.resource_mut::<super::GhostLines>().handles = spots.iter().map(|s| (s.1, s.2, Some(s.0) == hot)).collect();
    world.resource_mut::<BuildUi>().ehandles = spots.iter().map(|s| (format!("{:?}", s.0), s.3.map(|p| [p.x, p.y]))).collect();

    if let (Some(g), Some(s), Some(p)) = (grab, &sel, &part) {
        drag(world, &f, g, s, p, buttons.just_released(MouseButton::Left));
        return;
    }
    // the picked part outlined
    let plain = world.resource::<BuildUi>().plain.as_ref().map(|p| p.0);
    let key = format!("edit|{:?}|{room_sel}|{plain:?}|{}", sel.as_ref().map(|s| s.ent), world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        super::clear_ghost(world);
        if let Some(s) = &sel {
            let parts = &world.resource::<BuiltCache>().parts;
            let these: Vec<&Found> = match (&s.group, s.room) {
                (Some(g), true) => parts.iter().filter(|x| x.built.group.as_ref() == Some(g)).collect(),
                // a wall with the plinth that goes with it
                _ => {
                    let pl = plinth::of_wall(parts, s.ent);
                    parts.iter().filter(|x| x.ent == s.ent || Some(x.ent) == pl).collect()
                }
            };
            let ents: Vec<u64> = these.iter().map(|x| x.ent).collect();
            let builts: Vec<Built> = these.iter().map(|x| x.built.clone()).collect();
            if let Ok(p) = plan(parts, &ents, builts) {
                super::show_ghost_lines(world, &p);
            }
        }
        if let Some(sid) = plain {
            let text = world.resource::<crate::editor::Editor>().doc.solid(sid).map(str::to_string);
            if let Some(solid) = text.as_deref().and_then(crate::brushedit::parse) {
                let mut lines = Vec::new();
                for f in crate::brush::solid_faces(&solid).0 {
                    for i in 0..f.verts.len() {
                        lines.push((Vec3::from_array(to_bevy(f.verts[i])), Vec3::from_array(to_bevy(f.verts[(i + 1) % f.verts.len()]))));
                    }
                }
                world.resource_mut::<super::GhostLines>().lines = lines;
            }
        }
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = None;
        u.hint = match (&sel, hot) {
            (None, _) if plain.is_some() => "простой брусок · {mouse:left} мимо — снять выбор · Esc — выйти".into(),
            (None, _) => "{mouse:left} по постройке — править её · Esc — выйти".into(),
            (Some(_), Some(Handle::Top)) => "{mouse:drag} вверх или вниз — высота стены".into(),
            (Some(_), Some(Handle::Mid)) => "{mouse:drag} — сдвинуть целиком".into(),
            (Some(_), Some(_)) => "{mouse:drag} — переставить конец".into(),
            (Some(_), None) => "{mouse:drag} за маркер — править · Delete — убрать · {mouse:left} мимо — снять выбор · Esc — выйти".into(),
        };
    }
    if f.left_down {
        let px = f.ray.map(|r| r.0);
        match (hot, &sel, &part, f.raw) {
            (Some(h), Some(_), Some(p), _) => {
                let (a, b, base, top) = line_of(p).unwrap_or(([0.0; 2], [0.0; 2], 0.0, None));
                let z = handle_spots(p).iter().find(|s| s.0 == h).map(|s| s.1[2]).unwrap_or(base);
                let g = f.ray.and_then(|(_, r)| {
                    let (o, d) = super::ray_src(&r);
                    let zc = upright_z(o, d, mul2(add2(a, b), 0.5)).unwrap_or(z);
                    super::plane_hit(o, d, z).map(|from| EGrab { h, z, from, zc, h0: top.unwrap_or(base) - base, set: EditSet::default() })
                });
                world.resource_mut::<BuildUi>().egrab = g;
            }
            _ => world.resource_mut::<BuildUi>().sel_press = px,
        }
    }
    if f.left_up {
        let press = world.resource_mut::<BuildUi>().sel_press.take();
        if let (Some(p0), Some((p1, ray))) = (press, f.ray) {
            if p0.distance(p1) < 5.0 && !f.over_ui {
                let (o, d) = super::ray_src(&ray);
                let hit = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_ray(o, d)).map(|x| x.0);
                let ent = hit.and_then(|sid| world.resource::<BuiltCache>().parts.iter().find(|p| p.solids.contains(&sid)).map(|p| p.ent));
                // a plain brush: offered as a wall; the ground drops the pick
                let plain = match (ent, hit) {
                    (None, Some(sid)) => {
                        let why = as_wall(world, sid).err();
                        (why.as_deref() != Some(FLAT)).then_some((sid, why))
                    }
                    _ => None,
                };
                world.resource_mut::<BuildUi>().plain = plain.clone();
                match ent {
                    None if plain.is_some() => {
                        let mut u = world.resource_mut::<BuildUi>();
                        u.sel = None;
                        u.ghost_key.clear();
                    }
                    Some(e) => {
                        // a second click on a part of the picked room keeps the room
                        let room = sel.as_ref().is_some_and(|s| s.room && s.group.is_some() && world.resource::<BuiltCache>().parts.iter().any(|p| p.ent == e && p.built.group == s.group));
                        let _ = select(world, e, room);
                    }
                    None => {
                        let mut u = world.resource_mut::<BuildUi>();
                        u.sel = None;
                        u.ghost_key.clear();
                    }
                }
            }
        }
    }
}

/// A handle being dragged: the ghost shows the part as it would be, a release writes it.
fn drag(world: &mut World, f: &Frame, mut g: EGrab, s: &Sel, p: &Part, release: bool) {
    let Some((a, b, _, _)) = line_of(p) else { return };
    let grid = if f.free { 1.0 } else { f.grid };
    let snapped = |v: f64| (v / grid).round() * grid;
    let cur = f.ray.map(|(_, r)| super::ray_src(&r));
    let mut set = EditSet::default();
    let mut readout = None;
    if let Some((o, d)) = cur {
        match g.h {
            Handle::A | Handle::B => {
                if let Some(raw) = super::plane_hit(o, d, g.z) {
                    let walls: Vec<Wall> = super::walls_of(&world.resource::<BuiltCache>().parts).into_iter().filter(|x| x.0 != s.ent).map(|x| x.1).collect();
                    let q = super::snap(&walls, raw, f.free, None, f.grid, 12.0).p;
                    let old = if g.h == Handle::A { a } else { b };
                    if len2(sub2(q, old)) > 1e-6 {
                        if g.h == Handle::A {
                            set.a = Some(q);
                        } else {
                            set.b = Some(q);
                        }
                    }
                    let (na, nb) = (set.a.unwrap_or(a), set.b.unwrap_or(b));
                    readout = Some(format!("длина {}", super::fmt_len(len2(sub2(nb, na)))));
                }
            }
            Handle::Mid => {
                if let Some(raw) = super::plane_hit(o, d, g.z) {
                    let dv = sub2(raw, g.from);
                    let dv = [snapped(dv[0]), snapped(dv[1])];
                    if len2(dv) > 1e-6 {
                        set.a = Some(add2(a, dv));
                        set.b = Some(add2(b, dv));
                    }
                    readout = Some(format!("сдвиг {}", super::fmt_len(len2(dv))));
                }
            }
            Handle::Top => {
                if let Some(z) = upright_z(o, d, mul2(add2(a, b), 0.5)) {
                    let h = snapped(g.h0 + z - g.zc).max(16.0);
                    if (h - g.h0).abs() > 1e-6 {
                        set.height = Some(h);
                    }
                    readout = Some(format!("высота {}", super::fmt_len(h)));
                }
            }
        }
    }
    if release {
        world.resource_mut::<BuildUi>().egrab = None;
        world.resource_mut::<BuildUi>().ghost_key.clear();
        let blocked = world.resource::<BuildUi>().error.is_some();
        if g.set != EditSet::default() && !blocked {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "edit".into(), ent: Some(s.ent), room: Some(false), set: Some(g.set), ..Default::default() }));
        }
        return;
    }
    if set != g.set {
        let sink = world.resource::<BuildUi>().sink;
        let mut error = None;
        match edit_plan(world, s.ent, false, &set, sink) {
            Ok((plan, _)) => super::show_ghost(world, &plan),
            Err(e) => {
                super::clear_ghost(world);
                if e != NOTHING {
                    error = Some(e);
                }
            }
        }
        g.set = set;
        let mut u = world.resource_mut::<BuildUi>();
        u.error = error;
        u.egrab = Some(g);
    }
    let mut u = world.resource_mut::<BuildUi>();
    u.readout = readout;
    u.hint = "отпустите — поставить · {mouse:right} — отмена · Ctrl — без привязки".into();
}
