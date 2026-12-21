//! Model-to-door conversion with physical edge hinge: pairs a visual `prop_dynamic` /
//! `prop_dynamic_override` (`solid=0`, `parentname` set to controller) with an invisible solid
//! `func_door_rotating` brush controller (`TOOLS/TOOLSNODRAW` oriented quadrilateral prism) whose
//! origin sits on the chosen left/right vertical edge of the scaled, yawed door leaf.

use std::collections::{HashMap, HashSet};

use bevy::prelude::{Assets, Image, Mesh, World};
use serde_json::json;

use crate::actions::ActionResult;
use crate::assets::Lib;
use crate::brushedit::{self, Rigid};
use crate::doc::{Doc, Ent, Head, SolidOwner};
use crate::editor::{self, Editor};
use crate::mech::{self, MECH_KEY, NAME_KEY, SF_DOOR_LOCKED, SF_DOOR_TOGGLE, SF_DOOR_USE, SF_ROT_REVERSE, SF_ROT_X, SF_ROT_Y};
use crate::outputs;
use crate::render::WfMaterial;
use crate::scene::{self, ModelInfo};

/// Value of `rh_mech` on the brush `func_door_rotating` controller of a model door.
pub const MECH_KIND: &str = "model_door";
/// Persisted hinge side on the controller: `"0"` (left) or `"1"` (right).
pub const SIDE_KEY: &str = "rh_hinge_side";
/// Explicit role marker persisted on the primary visual prop of a converted model door.
pub const LEAF_KEY: &str = "rh_model_door_leaf";
/// Invisible solid collision material for all faces of the controller prism.
pub const NODRAW_MATERIAL: &str = "TOOLS/TOOLSNODRAW";

/// Plain-Russian refusals for unsupported edits that would detach or corrupt a model-door pair.
pub const HAND_EDIT_REFUSAL: &str = "Невидимый блок двери из модели обновляется автоматически по модели: перемещайте, поворачивайте, масштабируйте или удаляйте саму дверь, не режьте и не перепривязывайте этот блок вручную";
pub const UNGROUP_REFUSAL: &str = "Модель двери и её невидимый блок движения нельзя разгруппировать: они работают как одно целое";
pub const DETACH_REFUSAL: &str = "Нельзя отвязать модель двери от её дверного механизма (parentname), изменить класс или включить твёрдость на визуальной модели: удалите дверь целиком или меняйте положение, масштаб и материалы модели";
pub const CTRL_EDIT_REFUSAL: &str = "Нельзя нарушать тип дверного механизма модели: оставьте func_door_rotating с вертикальными петлями";
pub const VERTICAL_ONLY_REFUSAL: &str = "Дверь из модели поддерживает только вертикальные петли (ось Z)";
pub const FACE_EDIT_REFUSAL: &str = "Невидимый блок двери из модели всегда использует TOOLS/TOOLSNODRAW: меняйте материалы самой модели двери";
pub const NO_INFO_REFUSAL: &str = "Модель двери не загружена: нельзя безопасно пересчитать размеры створки и невидимый блок";
pub const ORPHAN_CTRL_REFUSAL: &str = "Невидимый блок двери из модели нельзя создавать или копировать отдельно от её визуальной модели";
pub const HINGE_ORIGIN_REFUSAL: &str = "Положение петель двери из модели задаётся автоматически по модели и стороне петель (слева/справа): перемещайте саму дверь или переключите сторону петель";
pub const DUPLICATE_NAME_REFUSAL: &str = "Имя (targetname) двери из модели уже занято другим объектом: задайте двери своё уникальное имя";

#[cfg(test)]
#[derive(bevy::prelude::Resource, Default)]
pub struct TestModelInfos(pub HashMap<String, ModelInfo>);

/// Minimum collision leaf thickness in Source units so VBSP never drops thin planes.
const MIN_THICKNESS: f64 = 2.0;
/// Maximum allowed pitch/roll tilt away from vertical, in degrees.
const MAX_TILT_DEG: f32 = 1.0;

/// Safe door outputs on `prop_door_rotating` that transfer identically to `func_door_rotating`.
const SAFE_DOOR_OUTPUTS: &[&str] = &["onfullyopen", "onfullyclosed", "onopen", "onclose", "onlockeduse"];
/// Safe door inputs from external entities that transfer identically to `func_door_rotating`.
const SAFE_DOOR_INPUTS: &[&str] = &["open", "close", "toggle", "lock", "unlock"];
/// Keys specific to `prop_door_rotating` removed from the visual prop during conversion.
const PROP_DOOR_KEYS: &[&str] = &[
    "hardware",
    "opendir",
    "returndelay",
    "spawnpos",
    "distance",
    "speed",
    "forceclosed",
    "dmg",
    "axis",
    "ajarangles",
    "slavename",
    "chainstodoor",
    "soundopenoverride",
    "soundcloseoverride",
    "soundmoveoverride",
    "soundunlockedoverride",
    "soundlockedoverride",
];

/// Computed geometry of a vertical model door leaf in Source coordinates.
#[derive(Clone, Copy, Debug)]
pub struct DoorGeo {
    /// Scaled model-local bounds in Source space (with minimum thickness enforced).
    pub local_lo: [f64; 3],
    pub local_hi: [f64; 3],
    /// Rigid transform from scaled model-local Source space to Source world space (yaw + origin).
    pub xf: Rigid,
    /// The two vertical physical hinge points in Source world space: `[left (0), right (1)]`.
    pub hinges: [[f64; 3]; 2],
    /// Vertical Z span of the leaf in Source world space.
    pub z_span: [f64; 2],
    /// Horizontal width axis index in model-local space (`0` = X, `1` = Y).
    pub width_axis: usize,
    /// `[width, thickness, height]` in Source world units after scale.
    pub size: [f64; 3],
}

/// UI availability state for a selected point entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Not an eligible model door target (e.g. non-prop, or stock edge-hinged `prop_door_rotating`).
    Hidden,
    /// Already converted into a model door backed by controller entity `ctrl`.
    AlreadyDoor { ctrl: u64, side: usize },
    /// Eligible and ready to convert in one step.
    CanConvert,
    /// Eligible prop kind, but currently blocked for a plain-Russian reason.
    Refused(String),
}

/// Planned atomic conversion changes before writing to the document.
#[derive(Clone, Debug)]
pub struct ConversionPlan {
    pub next_model: Ent,
    pub ctrl_id: u64,
    pub solid_id: u64,
    pub solid_text: String,
    pub owner: SolidOwner,
    pub geo: DoorGeo,
    pub side: usize,
}

fn wrap_deg(a: f32) -> f32 {
    let mut x = (a + 180.0).rem_euclid(360.0) - 180.0;
    if (x + 180.0).abs() < 1e-4 {
        x = 180.0;
    }
    x
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", brushedit::fmt(v[0], 3), brushedit::fmt(v[1], 3), brushedit::fmt(v[2], 3))
}

fn parse_vec3(s: &str) -> Option<[f64; 3]> {
    let mut it = s.split_whitespace().filter_map(|t| t.parse::<f64>().ok());
    Some([it.next()?, it.next()?, it.next()?])
}

/// Converts Bevy-space `ModelInfo` local bounds to Source-space local bounds.
/// `to_bevy([sx, sy, sz]) = [sx, sz, -sy]`, so `sx = bx`, `sy = -bz`, `sz = by`.
pub fn model_local_source_bounds(info: &ModelInfo) -> ([f64; 3], [f64; 3]) {
    let lo = [info.min.x as f64, -info.max.z as f64, info.min.y as f64];
    let hi = [info.max.x as f64, -info.min.z as f64, info.max.y as f64];
    (lo, hi)
}

/// Returns `true` when the model's local origin lies near the middle along its wider horizontal axis
/// (as opposed to stock edge-hinged doors whose origin sits on one edge of the width axis).
pub fn is_center_origin_bounds(lo: [f64; 3], hi: [f64; 3]) -> bool {
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let w = usize::from(dy > dx);
    let span = hi[w] - lo[w];
    if span <= 1e-3 {
        return false;
    }
    lo[w] < -0.15 * span && hi[w] > 0.15 * span
}

/// Computes the scaled model-local bounds, yaw-aligned world transform, and left/right vertical hinge
/// points for a model pose. Refuses tilted (nonzero pitch/roll) or degenerate geometry.
pub fn door_geo(origin: [f32; 3], angles: [f32; 3], scale: f32, local_lo: [f64; 3], local_hi: [f64; 3]) -> Result<DoorGeo, String> {
    let pitch = wrap_deg(angles[0]);
    let roll = wrap_deg(angles[2]);
    if pitch.abs() > MAX_TILT_DEG || roll.abs() > MAX_TILT_DEG {
        return Err("Модель наклонена (тангаж или крен не равны 0°): вертикальные петли подходят только для прямой двери".into());
    }
    let s = (scale as f64).clamp(0.01, 100.0);
    let mut lo = [local_lo[0] * s, local_lo[1] * s, local_lo[2] * s];
    let mut hi = [local_hi[0] * s, local_hi[1] * s, local_hi[2] * s];
    for k in 0..3 {
        if !lo[k].is_finite() || !hi[k].is_finite() {
            return Err("Некорректные габариты модели".into());
        }
        if lo[k] > hi[k] {
            std::mem::swap(&mut lo[k], &mut hi[k]);
        }
    }
    let dx = hi[0] - lo[0];
    let dy = hi[1] - lo[1];
    let dz = hi[2] - lo[2];
    if dz < 2.0 || dx.max(dy) < 2.0 {
        return Err("У модели слишком маленькие или пустые габариты для двери".into());
    }
    let w = usize::from(dy > dx);
    let t = 1 - w;
    if hi[t] - lo[t] < MIN_THICKNESS {
        let mid = (lo[t] + hi[t]) * 0.5;
        lo[t] = mid - MIN_THICKNESS * 0.5;
        hi[t] = mid + MIN_THICKNESS * 0.5;
    }

    let xf = Rigid::rot_z(angles[1] as f64, [0.0, 0.0, 0.0]).then(&Rigid::translate([origin[0] as f64, origin[1] as f64, origin[2] as f64]));

    let mid_t = (lo[t] + hi[t]) * 0.5;
    let mid_z = (lo[2] + hi[2]) * 0.5;
    let mut h0 = [0.0; 3];
    let mut h1 = [0.0; 3];
    h0[w] = lo[w];
    h0[t] = mid_t;
    h0[2] = mid_z;
    h1[w] = hi[w];
    h1[t] = mid_t;
    h1[2] = mid_z;

    let hinges = [xf.point(h0), xf.point(h1)];
    let z_span = [lo[2] + origin[2] as f64, hi[2] + origin[2] as f64];
    let size = [hi[w] - lo[w], hi[t] - lo[t], dz];
    Ok(DoorGeo { local_lo: lo, local_hi: hi, xf, hinges, z_span, width_axis: w, size })
}

/// Builds a tight 6-face yaw-oriented quadrilateral prism solid textured `TOOLS/TOOLSNODRAW`
/// with exact outward-facing Source winding matching the scaled model leaf.
pub fn prism_solid(geo: &DoorGeo, fresh: impl FnMut() -> u64) -> String {
    let raw = brushedit::box_solid(geo.local_lo, geo.local_hi, NODRAW_MATERIAL, fresh);
    brushedit::transform(&raw, &geo.xf)
}

/// Rebuilds a controller prism reusing the prior solid ID and 6 side IDs from `old_solid_text`
/// (falling back to `fresh()` only if fewer IDs exist), avoiding new server ID leases on transforms.
pub fn prism_solid_reuse(geo: &DoorGeo, old_solid_text: &str, mut fresh: impl FnMut() -> u64) -> String {
    let mut reuse = crate::doc::text_ids(old_solid_text).into_iter();
    prism_solid(geo, || reuse.next().unwrap_or_else(&mut fresh))
}

/// Returns `true` if `h` is the brush `func_door_rotating` controller of a converted model door.
pub fn is_controller(h: &Head) -> bool {
    h.class().eq_ignore_ascii_case("func_door_rotating") && mech::mech_kind(h) == MECH_KIND
}

/// A cheap look before `Doc::head`: that clones the entity and reads its connections out of its text, which for a
/// brush entity holds every one of its brushes, and for an owner made since the load it walks all brushes of the
/// map. The class alone rules out nearly every owner.
fn may_be_controller(doc: &Doc, owner: &SolidOwner) -> bool {
    let door = |kv: &[(String, String)]| kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case("classname")).is_some_and(|(_, v)| v.eq_ignore_ascii_case("func_door_rotating"));
    match owner {
        SolidOwner::World => false,
        SolidOwner::Entity(id) => doc.get(*id).is_none_or(|e| door(&e.kv)),
        SolidOwner::New { id, kv, .. } => doc.get(*id).map_or_else(|| door(kv), |e| door(&e.kv)),
    }
}

fn is_visual_leaf_class(class: &str) -> bool {
    class.eq_ignore_ascii_case("prop_dynamic") || class.eq_ignore_ascii_case("prop_dynamic_override")
}

/// Returns `true` if `e` carries the explicit primary visual-leaf role marker and valid dynamic prop class/model.
fn is_visual_leaf(e: &Ent) -> bool {
    e.get(LEAF_KEY).map(str::trim) == Some("1")
        && is_visual_leaf_class(e.class())
        && scene::prop_model(e).is_some()
}

fn owner_head(doc: &Doc, owner: &SolidOwner) -> Option<Head> {
    match owner {
        SolidOwner::World => None,
        SolidOwner::Entity(id) => doc.head(*id),
        SolidOwner::New { id, kv, conn } => doc.head(*id).or_else(|| Some(Head { kv: kv.clone(), conn: conn.clone() })),
    }
}

/// Returns `true` if `solid_id` (existing or pending with `owner`) belongs to a model-door controller.
pub fn is_controller_solid(doc: &Doc, solid_id: u64, owner: &SolidOwner) -> bool {
    let own = doc.solid_owner(solid_id).unwrap_or(owner);
    may_be_controller(doc, own) && owner_head(doc, own).is_some_and(|h| is_controller(&h))
}

/// All live solid IDs owned by model-door controller `ctrl_id`, sorted.
pub fn controller_solids(doc: &Doc, ctrl_id: u64) -> Vec<u64> {
    if !doc.head(ctrl_id).is_some_and(|h| is_controller(&h)) {
        return Vec::new();
    }
    doc.links().brushes.get(&ctrl_id).cloned().unwrap_or_default()
}

/// The collision prism solid ID owned by model-door controller `ctrl_id`, if any.
pub fn controller_solid(doc: &Doc, ctrl_id: u64) -> Option<u64> {
    controller_solids(doc, ctrl_id).into_iter().next()
}

/// Finds the visual model point entity paired with controller solid `solid_id`, if any.
pub fn model_of_solid(doc: &Doc, solid_id: u64) -> Option<u64> {
    let owner = doc.solid_owner(solid_id)?;
    if !may_be_controller(doc, owner) {
        return None;
    }
    model_of(doc, owner.entity()?)
}

/// Finds the controller solid ID paired with visual model point entity `model_id`, if any.
pub fn solid_of_model(doc: &Doc, model_id: u64) -> Option<u64> {
    let ctrl_id = controller_of(doc, model_id)?;
    controller_solid(doc, ctrl_id)
}

/// Returns `true` when `(model_id, brush_ids)` is exactly one converted model-door pair.
pub fn is_pair_selection(doc: &Doc, model_id: u64, brush_ids: &[u64]) -> bool {
    if brush_ids.is_empty() {
        return false;
    }
    let Some(ctrl_id) = controller_of(doc, model_id) else {
        return false;
    };
    let mut want = controller_solids(doc, ctrl_id);
    if want.is_empty() {
        return false;
    }
    let mut got = brush_ids.to_vec();
    got.sort_unstable();
    got.dedup();
    want.sort_unstable();
    got == want
}

/// Given either the visual model ID or its controller solid ID, returns `(model_id, ctrl_id, solid_id)`.
pub fn is_pair_member(doc: &Doc, id: u64) -> Option<(u64, u64, u64)> {
    if let Some(ctrl_id) = controller_of(doc, id) {
        let sid = controller_solid(doc, ctrl_id)?;
        return Some((id, ctrl_id, sid));
    }
    if let Some((o, ctrl_id)) = doc.solid_owner(id).and_then(|o| Some((o, o.entity()?))) {
        if may_be_controller(doc, o) && doc.head(ctrl_id).is_some_and(|h| is_controller(&h)) {
            let mid = model_of(doc, ctrl_id)?;
            return Some((mid, ctrl_id, id));
        }
    }
    None
}

/// Returns `true` if `members` contains a model-door visual model together with its controller solid.
pub fn is_pair_group(doc: &Doc, members: &[u64]) -> bool {
    let set: HashSet<u64> = members.iter().copied().collect();
    for &id in members {
        if let Some((mid, _, sid)) = is_pair_member(doc, id) {
            if set.contains(&mid) && set.contains(&sid) {
                return true;
            }
        }
    }
    false
}

/// Expands `(points, solids)` so neither half of any converted model door is copied/operated on alone.
pub fn expand_pair_members(doc: &Doc, points: &mut Vec<u64>, solids: &mut Vec<u64>) {
    let orig_pts = points.clone();
    let orig_sols = solids.clone();
    for p in orig_pts {
        if let Some(ctrl_id) = controller_of(doc, p) {
            for sid in controller_solids(doc, ctrl_id) {
                if !solids.contains(&sid) {
                    solids.push(sid);
                }
            }
        }
    }
    for s in orig_sols {
        if let Some(mid) = model_of_solid(doc, s) {
            if !points.contains(&mid) {
                points.push(mid);
            }
        }
    }
}

/// Looks up `ModelInfo` from the live library (loading on demand if assets exist) or test registry.
pub(crate) fn model_info_of(world: &mut World, path: &str) -> Option<ModelInfo> {
    #[cfg(test)]
    if let Some(t) = world.get_resource::<TestModelInfos>() {
        if let Some(info) = t.0.get(path) {
            return Some(info.clone());
        }
    }
    if let Some(info) = world.get_resource::<Lib>().and_then(|l| l.models.get(path)).map(|m| m.info.clone()) {
        return Some(info);
    }
    if world.contains_resource::<Lib>()
        && world.contains_resource::<Assets<Image>>()
        && world.contains_resource::<Assets<Mesh>>()
        && world.contains_resource::<Assets<WfMaterial>>()
    {
        return editor::model_info(world, path);
    }
    None
}

fn controller_by_name(doc: &Doc, name: &str) -> Option<u64> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let mut found = None;
    for &id in doc.links().named.get(&name.to_ascii_lowercase())? {
        if doc.head(id).is_some_and(|h| is_controller(&h)) {
            if found.is_some() {
                return None;
            }
            found = Some(id);
        }
    }
    found
}

/// Model paths whose `ModelInfo` may be needed by [`follow`] for this transaction.
/// Returns empty immediately when no model-door entity, solid, or controller head is touched.
fn needed_models(
    doc: &Doc,
    ents: &[(u64, Option<Ent>)],
    solids: &[(u64, Option<String>, SolidOwner)],
    heads: &[(u64, Head, Head)],
) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    let mut push = |m: String| {
        if !paths.contains(&m) {
            paths.push(m);
        }
    };
    let mut has_new_ctrl = false;
    for (sid, after, owner) in solids {
        if after.is_some() && doc.solid(*sid).is_none() && owner_head(doc, owner).is_some_and(|h| is_controller(&h)) {
            has_new_ctrl = true;
        }
    }
    for (id, after) in ents {
        let Some(e) = after.as_ref() else { continue };
        let Some(m) = scene::prop_model(e) else { continue };
        let existing_door = doc.get(*id).is_some() && controller_of(doc, *id).is_some();
        let parent_is_door = is_visual_leaf(e)
            && e.get("parentname")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some_and(|p| has_new_ctrl || controller_by_name(doc, p).is_some());
        if existing_door || parent_is_door {
            push(m);
        }
    }
    for (cid, before, _) in heads {
        if is_controller(before) {
            if let Some(mid) = model_of(doc, *cid) {
                if let Some(m) = doc.get(mid).and_then(scene::prop_model) {
                    push(m);
                }
            }
        }
    }
    paths
}

/// Preloads any `ModelInfo` needed by [`follow`] before `Editor` is mutably borrowed.
pub(crate) fn preload_infos(
    world: &mut World,
    ents: &[(u64, Option<Ent>)],
    solids: &[(u64, Option<String>, SolidOwner)],
    heads: &[(u64, Head, Head)],
) -> HashMap<String, ModelInfo> {
    let paths = {
        let ed = world.resource::<Editor>();
        needed_models(&ed.doc, ents, solids, heads)
    };
    let mut out = HashMap::new();
    for p in paths {
        if let Some(info) = model_info_of(world, &p) {
            out.insert(p, info);
        }
    }
    out
}

fn upsert_ent(ents: &mut Vec<(u64, Option<Ent>)>, id: u64, state: Option<Ent>) {
    if let Some(slot) = ents.iter_mut().find(|(i, _)| *i == id) {
        slot.1 = state;
    } else {
        ents.push((id, state));
    }
}

fn upsert_solid(solids: &mut Vec<(u64, Option<String>, SolidOwner)>, id: u64, text: Option<String>, owner: SolidOwner) {
    if let Some(slot) = solids.iter_mut().find(|(i, _, _)| *i == id) {
        slot.1 = text;
        slot.2 = owner;
    } else {
        solids.push((id, text, owner));
    }
}

fn upsert_head(heads: &mut Vec<(u64, Head, Head)>, id: u64, before: Head, after: Head) {
    if let Some(slot) = heads.iter_mut().find(|(i, _, _)| *i == id) {
        slot.2 = after;
    } else {
        heads.push((id, before, after));
    }
}

fn validate_visual_ent(e: &Ent, expected_parent: &str) -> Result<String, String> {
    let Some(model_path) = scene::prop_model(e) else {
        return Err("Нельзя убрать модель у двери из модели".into());
    };
    if !is_visual_leaf_class(e.class()) {
        return Err(DETACH_REFUSAL.into());
    }
    if e.get(LEAF_KEY).map(str::trim) != Some("1") {
        return Err(DETACH_REFUSAL.into());
    }
    if e.get("solid").map(str::trim) != Some("0") {
        return Err(DETACH_REFUSAL.into());
    }
    if !e.get("parentname").is_some_and(|p| p.trim().eq_ignore_ascii_case(expected_parent)) {
        return Err(DETACH_REFUSAL.into());
    }
    Ok(model_path)
}

fn check_controller_targetname_collisions(
    doc: &Doc,
    ents: &[(u64, Option<Ent>)],
    solids: &[(u64, Option<String>, SolidOwner)],
    heads: &[(u64, Head, Head)],
    deleted_ctrls: &HashSet<u64>,
    deleted_models: &HashSet<u64>,
) -> Result<(), String> {
    let deleted_solids: HashSet<u64> = solids.iter().filter(|(_, a, _)| a.is_none()).map(|(sid, _, _)| *sid).collect();
    let added_solid_owners: HashSet<u64> = solids
        .iter()
        .filter(|(_, a, _)| a.is_some())
        .filter_map(|(sid, _, owner)| doc.solid_owner(*sid).unwrap_or(owner).entity())
        .collect();
    let mut brush_counts: HashMap<u64, (usize, usize)> = HashMap::new();
    for (sid, owner) in doc.solids() {
        if let Some(eid) = owner.entity() {
            let entry = brush_counts.entry(eid).or_insert((0, 0));
            entry.0 += 1;
            if deleted_solids.contains(&sid) {
                entry.1 += 1;
            }
        }
    }
    let deleted_brush_ents: HashSet<u64> = brush_counts
        .into_iter()
        .filter(|(eid, (total, del))| *total > 0 && *total == *del && !added_solid_owners.contains(eid))
        .map(|(eid, _)| eid)
        .collect();

    let mut touched: HashSet<u64> = HashSet::new();
    let mut effective: HashMap<u64, (bool, Option<String>)> = HashMap::new();
    let norm = |s: Option<&str>| s.map(str::trim).filter(|v| !v.is_empty()).map(str::to_ascii_lowercase);

    for (id, h) in doc.heads() {
        if deleted_models.contains(&id) || deleted_ctrls.contains(&id) || deleted_brush_ents.contains(&id) {
            continue;
        }
        effective.insert(id, (is_controller(&h), norm(h.get("targetname"))));
    }
    for (id, after) in ents {
        touched.insert(*id);
        if let Some(e) = after {
            effective.insert(*id, (false, norm(e.get("targetname"))));
        } else {
            effective.remove(id);
        }
    }
    for (sid, after, owner) in solids {
        if after.is_some() && doc.solid(*sid).is_none() {
            if let SolidOwner::New { id, kv, conn } = owner {
                touched.insert(*id);
                let h = Head { kv: kv.clone(), conn: conn.clone() };
                effective.insert(*id, (is_controller(&h), norm(h.get("targetname"))));
            }
        }
    }
    for (id, _, after_h) in heads {
        if deleted_ctrls.contains(id) || deleted_models.contains(id) || deleted_brush_ents.contains(id) {
            continue;
        }
        touched.insert(*id);
        effective.insert(*id, (is_controller(after_h), norm(after_h.get("targetname"))));
    }

    let mut by_name: HashMap<String, Vec<(u64, bool)>> = HashMap::new();
    for (id, (is_ctrl, name)) in effective {
        if let Some(n) = name {
            by_name.entry(n).or_default().push((id, is_ctrl));
        }
    }
    for (_, members) in by_name {
        if members.len() > 1
            && members.iter().any(|(_, is_ctrl)| *is_ctrl)
            && members.iter().any(|(id, _)| touched.contains(id))
        {
            return Err(DUPLICATE_NAME_REFUSAL.into());
        }
    }
    Ok(())
}

fn group_has_pair(groups: &[Vec<u64>], a: u64, b: u64) -> bool {
    groups.iter().any(|g| g.contains(&a) && g.contains(&b))
}

/// Durable transaction hook keeping every converted model-door visual prop, controller head, and
/// invisible NODRAW collision prism synchronized atomically inside a single revision and undo step.
///
/// Handles:
/// - Visual model move / rotate / scale / transform / model replacement (reuses solid & side IDs;
///   replaces any pre-transformed controller solid in `solids` so group moves never double-move).
/// - Paired deletion from either visual model or controller solid (no orphans).
/// - Paired duplication from point-only copy paths (`Action::Duplicate`, `kit::row`, `copy_to`, `stamp`)
///   and verification/grouping of mixed copy/paste pairs.
/// - Direct controller head validation (keeps vertical Z hinge, syncs `targetname` rename to `parentname`,
///   refuses arbitrary bogus `origin` or axis/class corruption).
/// - Atomic refusal with plain Russian for tilted poses, detaching `parentname`, invalid class/solid,
///   or direct hand-edits / re-texturing of the controller prism.
pub fn follow(
    doc: &mut Doc,
    infos: &HashMap<String, ModelInfo>,
    ents: &mut Vec<(u64, Option<Ent>)>,
    solids: &mut Vec<(u64, Option<String>, SolidOwner)>,
    heads: &mut Vec<(u64, Head, Head)>,
    groups: &mut Vec<Vec<u64>>,
) -> Result<(), String> {
    // Fast path: exit immediately if this transaction touches nothing model-door related
    // and cannot introduce a targetname collision involving any model-door controller.
    let touches_any = ents.iter().any(|(id, after)| {
        (doc.get(*id).is_some() && controller_of(doc, *id).is_some())
            || after.as_ref().is_some_and(|e| {
                is_visual_leaf(e) && e.get("parentname").is_some_and(|p| !p.trim().is_empty())
            })
    }) || solids.iter().any(|(sid, _, owner)| is_controller_solid(doc, *sid, owner))
        || heads.iter().any(|(_, before, after)| is_controller(before) || is_controller(after));
    if !touches_any {
        let any_named = ents.iter().any(|(_, after)| {
            after.as_ref().is_some_and(|e| e.get("targetname").is_some_and(|n| !n.trim().is_empty()))
        }) || heads.iter().any(|(_, _, after)| {
            after.get("targetname").is_some_and(|n| !n.trim().is_empty())
        }) || solids.iter().any(|(sid, after, owner)| {
            after.is_some()
                && doc.solid(*sid).is_none()
                && owner_head(doc, owner).is_some_and(|h| h.get("targetname").is_some_and(|n| !n.trim().is_empty()))
        });
        if !any_named || !doc.heads().iter().any(|(_, h)| is_controller(h)) {
            return Ok(());
        }
    }

    // 1. Paired deletion: deleting either half removes the other atomically.
    let mut deleted_pairs: HashSet<(u64, u64)> = HashSet::new();
    let mut deleted_ctrls: HashSet<u64> = HashSet::new();
    for (id, after) in ents.iter() {
        if after.is_none() && doc.get(*id).is_some() {
            if let Some(ctrl_id) = controller_of(doc, *id) {
                deleted_pairs.insert((*id, ctrl_id));
                deleted_ctrls.insert(ctrl_id);
            }
        }
    }
    for (sid, after, owner) in solids.iter() {
        if after.is_none() && doc.solid(*sid).is_some() && is_controller_solid(doc, *sid, owner) {
            if let Some(ctrl_id) = doc.solid_owner(*sid).unwrap_or(owner).entity() {
                deleted_ctrls.insert(ctrl_id);
                if let Some(mid) = model_of(doc, ctrl_id) {
                    deleted_pairs.insert((mid, ctrl_id));
                }
            }
        }
    }
    let mut deleted_models: HashSet<u64> = ents.iter().filter(|(_, a)| a.is_none()).map(|(i, _)| *i).collect();
    for &(mid, ctrl_id) in &deleted_pairs {
        deleted_models.insert(mid);
        upsert_ent(ents, mid, None);
        for sid in controller_solids(doc, ctrl_id) {
            let own = doc.solid_owner(sid).cloned().unwrap_or(SolidOwner::Entity(ctrl_id));
            upsert_solid(solids, sid, None, own);
        }
    }
    for &ctrl_id in &deleted_ctrls {
        heads.retain(|(id, _, _)| *id != ctrl_id);
    }

    // 2. Direct edits to existing controller heads (not deleted).
    let mut ctrl_origin_checks: Vec<(u64, Head)> = Vec::new();
    let mut rename_sync: Vec<(u64, String)> = Vec::new();
    for (ctrl_id, before_h, after_h) in heads.iter() {
        if deleted_ctrls.contains(ctrl_id) || !is_controller(before_h) {
            continue;
        }
        if !is_controller(after_h) {
            return Err(CTRL_EDIT_REFUSAL.into());
        }
        let Some(new_name) = after_h.get("targetname").map(str::trim).filter(|s| !s.is_empty()) else {
            return Err("У дверного механизма модели должно оставаться имя (targetname), иначе визуальная модель отвяжется".into());
        };
        if mech::flags(after_h) & (SF_ROT_X | SF_ROT_Y) != 0 || after_h.get(mech::TILT_KEY).is_some() {
            return Err(VERTICAL_ONLY_REFUSAL.into());
        }
        let old_name = before_h.get("targetname").map(str::trim).unwrap_or("");
        if !old_name.eq_ignore_ascii_case(new_name) {
            if let Some(mid) = model_of(doc, *ctrl_id) {
                if !deleted_models.contains(&mid) && !ents.iter().any(|(i, _)| *i == mid) {
                    rename_sync.push((mid, new_name.to_string()));
                }
            }
        }
        if after_h.get("origin") != before_h.get("origin") || after_h.get(SIDE_KEY) != before_h.get(SIDE_KEY) {
            ctrl_origin_checks.push((*ctrl_id, after_h.clone()));
        }
    }
    check_controller_targetname_collisions(doc, ents, solids, heads, &deleted_ctrls, &deleted_models)?;
    for (mid, new_name) in rename_sync {
        if let Some(mut e) = doc.get(mid).cloned() {
            e.set("parentname", new_name);
            upsert_ent(ents, mid, Some(e));
        }
    }

    // 3. Existing visual models modified (not deleted): validate invariants & rebuild collision prism + hinge.
    let mut synced_solids: HashSet<u64> = HashSet::new();
    let mut synced_ctrls: HashSet<u64> = HashSet::new();
    for idx in 0..ents.len() {
        let mid = ents[idx].0;
        if deleted_models.contains(&mid) {
            continue;
        }
        let Some(old_m) = doc.get(mid).cloned() else { continue };
        let Some(ctrl_id) = controller_of(doc, mid) else { continue };
        if deleted_ctrls.contains(&ctrl_id) {
            continue;
        }
        let Some(mut new_m) = ents[idx].1.clone() else { continue };
        let before_head = doc.head(ctrl_id).ok_or_else(|| format!("нет механизма {ctrl_id}"))?;
        let active_head = heads
            .iter()
            .find(|(id, _, _)| *id == ctrl_id)
            .map(|(_, _, a)| a.clone())
            .unwrap_or_else(|| before_head.clone());
        let expected_name = active_head
            .get("targetname")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "У дверного механизма модели отсутствует имя (targetname)".to_string())?
            .to_string();
        let model_path = validate_visual_ent(&new_m, &expected_name)?;
        let model_changed = scene::prop_model(&old_m).as_deref() != Some(model_path.as_str());
        let pose_changed = old_m.vec3("origin") != new_m.vec3("origin")
            || old_m.vec3("angles") != new_m.vec3("angles")
            || (editor::ent_scale(&old_m) - editor::ent_scale(&new_m)).abs() > 1e-5
            || !old_m.class().eq_ignore_ascii_case(new_m.class())
            || model_changed;
        let ctrl_sids = controller_solids(doc, ctrl_id);
        let solid_touched = ctrl_sids.iter().any(|sid| solids.iter().any(|(s, _, _)| s == sid));

        if pose_changed || solid_touched {
            let info = infos.get(&model_path).filter(|i| i.ok).ok_or_else(|| NO_INFO_REFUSAL.to_string())?;
            if model_changed && visual_prop_class(info) == "prop_dynamic_override" && !new_m.class().eq_ignore_ascii_case("prop_dynamic_override") {
                new_m.set("classname", "prop_dynamic_override".to_string());
                editor::fix_scale_key(&mut new_m);
                ents[idx].1 = Some(new_m.clone());
            }
            let (lo, hi) = model_local_source_bounds(info);
            let geo = door_geo(
                new_m.vec3("origin").unwrap_or([0.0; 3]),
                new_m.vec3("angles").unwrap_or([0.0; 3]),
                editor::ent_scale(&new_m),
                lo,
                hi,
            )?;
            if ctrl_sids.len() != 1 {
                return Err("У дверного механизма отсутствует или повреждён блок коллизии".into());
            }
            let sid = ctrl_sids[0];
            let old_text = doc.solid(sid).ok_or_else(|| "У дверного механизма отсутствует блок коллизии".to_string())?.to_string();
            let owner = doc.solid_owner(sid).cloned().ok_or_else(|| "У дверного механизма отсутствует владелец блока".to_string())?;
            let new_text = prism_solid_reuse(&geo, &old_text, || doc.alloc_id());
            upsert_solid(solids, sid, Some(new_text), owner);
            synced_solids.insert(sid);

            let mut next_head = active_head;
            let side = hinge_side(&next_head);
            let f = mech::flags(&next_head) & !(SF_ROT_X | SF_ROT_Y);
            next_head.set("origin", fmt3(geo.hinges[side]));
            next_head.set("spawnflags", f.to_string());
            next_head.remove(mech::TILT_KEY);
            upsert_head(heads, ctrl_id, before_head, next_head);
            synced_ctrls.insert(ctrl_id);
        }
    }

    // 3b. Validate direct controller head origin/side edits (e.g. set_hinge vs bogus manual origin).
    for (ctrl_id, after_h) in ctrl_origin_checks {
        if synced_ctrls.contains(&ctrl_id) {
            continue;
        }
        let Some(mid) = model_of(doc, ctrl_id) else { continue };
        let Some(e) = ents.iter().find(|(i, _)| *i == mid).and_then(|(_, e)| e.as_ref()).or_else(|| doc.get(mid)) else {
            continue;
        };
        let Some(model_path) = scene::prop_model(e) else {
            return Err("У двери не задана модель".into());
        };
        let info = infos.get(&model_path).filter(|i| i.ok).ok_or_else(|| NO_INFO_REFUSAL.to_string())?;
        let (lo, hi) = model_local_source_bounds(info);
        let geo = door_geo(
            e.vec3("origin").unwrap_or([0.0; 3]),
            e.vec3("angles").unwrap_or([0.0; 3]),
            editor::ent_scale(e),
            lo,
            hi,
        )?;
        let expected = geo.hinges[hinge_side(&after_h)];
        let actual = after_h.get("origin").and_then(parse_vec3);
        let ok = actual.is_some_and(|p| (0..3).all(|k| (p[k] - expected[k]).abs() <= 0.15));
        if !ok {
            return Err(HINGE_ORIGIN_REFUSAL.into());
        }
    }

    // 4. Refuse direct edits to existing controller solids that did not come through paired visual sync.
    for (sid, after_text, owner) in solids.iter() {
        if after_text.is_none() || synced_solids.contains(sid) || doc.solid(*sid).is_none() {
            continue;
        }
        if is_controller_solid(doc, *sid, owner) {
            let text = after_text.as_deref().unwrap_or("");
            let non_nodraw = brushedit::side_kvs(text).into_iter().any(|kv| {
                kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("material") && !v.eq_ignore_ascii_case(NODRAW_MATERIAL))
            });
            return Err(if non_nodraw { FACE_EDIT_REFUSAL } else { HAND_EDIT_REFUSAL }.into());
        }
    }

    // 5a. Verify & align brand-new controller solids paired with visual models in this same step
    //     (conversion, brushes::op("duplicate"), mapclip::paste).
    let mut matched_ents: HashSet<usize> = HashSet::new();
    let new_ctrl_indices: Vec<usize> = solids
        .iter()
        .enumerate()
        .filter(|(_, (sid, after, owner))| {
            after.is_some() && doc.solid(*sid).is_none() && owner_head(doc, owner).is_some_and(|h| is_controller(&h))
        })
        .map(|(i, _)| i)
        .collect();
    for si in new_ctrl_indices {
        let sid = solids[si].0;
        let ctrl_head = match &solids[si].2 {
            SolidOwner::New { kv, conn, .. } => Head { kv: kv.clone(), conn: conn.clone() },
            other => owner_head(doc, other).ok_or_else(|| ORPHAN_CTRL_REFUSAL.to_string())?,
        };
        let ctrl_name = ctrl_head
            .get("targetname")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ORPHAN_CTRL_REFUSAL.to_string())?
            .to_string();
        let mut leaf_match: Option<(usize, u64, Ent)> = None;
        for (ei, (mid, e)) in ents.iter().enumerate() {
            let Some(e) = e.as_ref() else { continue };
            if is_visual_leaf(e)
                && e.get("parentname")
                    .is_some_and(|p| p.trim().eq_ignore_ascii_case(&ctrl_name))
            {
                if leaf_match.is_some() {
                    return Err(ORPHAN_CTRL_REFUSAL.into());
                }
                leaf_match = Some((ei, *mid, e.clone()));
            }
        }
        let Some((ei, mid, ent)) = leaf_match else {
            return Err(ORPHAN_CTRL_REFUSAL.into());
        };
        let model_path = validate_visual_ent(&ent, &ctrl_name)?;
        let a = ent.vec3("angles").unwrap_or([0.0; 3]);
        if wrap_deg(a[0]).abs() > MAX_TILT_DEG || wrap_deg(a[2]).abs() > MAX_TILT_DEG {
            return Err("Модель наклонена (тангаж или крен не равны 0°): вертикальные петли подходят только для прямой двери".into());
        }
        if let Some(info) = infos.get(&model_path).filter(|i| i.ok) {
            let (lo, hi) = model_local_source_bounds(info);
            let geo = door_geo(ent.vec3("origin").unwrap_or([0.0; 3]), a, editor::ent_scale(&ent), lo, hi)?;
            let old_text = solids[si].1.as_deref().unwrap_or("");
            let rebuilt = prism_solid_reuse(&geo, old_text, || doc.alloc_id());
            solids[si].1 = Some(rebuilt);
            if let SolidOwner::New { kv, conn, .. } = &mut solids[si].2 {
                let mut h = Head { kv: std::mem::take(kv), conn: conn.clone() };
                let side = hinge_side(&h);
                let f = mech::flags(&h) & !(SF_ROT_X | SF_ROT_Y);
                h.set("origin", fmt3(geo.hinges[side]));
                h.set("spawnflags", f.to_string());
                h.remove(mech::TILT_KEY);
                *kv = h.kv;
            }
        }
        if !group_has_pair(groups, mid, sid) {
            groups.push(vec![mid, sid]);
        }
        matched_ents.insert(ei);
    }

    // 5b. Brand-new visual models copied via point-only paths (`Action::Duplicate`, `kit::row`,
    //     `kit::copy_to`, `work::stamp`) still carrying the original controller's `parentname`:
    //     mint a fresh controller entity + NODRAW prism + unique targetname and pair-group them.
    let mut names: Option<mech::Names> = None;
    let mut added_solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    for ei in 0..ents.len() {
        if matched_ents.contains(&ei) {
            continue;
        }
        let mid = ents[ei].0;
        if doc.get(mid).is_some() {
            continue;
        }
        let Some(mut new_m) = ents[ei].1.clone() else { continue };
        if !is_visual_leaf(&new_m) {
            continue;
        }
        let Some(parent) = new_m.get("parentname").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string) else {
            continue;
        };
        let Some(src_ctrl_id) = controller_by_name(doc, &parent) else {
            continue;
        };
        let Some(src_head) = doc.head(src_ctrl_id) else {
            continue;
        };
        let model_path = validate_visual_ent(&new_m, &parent)?;
        let info = infos.get(&model_path).filter(|i| i.ok).ok_or_else(|| NO_INFO_REFUSAL.to_string())?;
        let (lo, hi) = model_local_source_bounds(info);
        let geo = door_geo(
            new_m.vec3("origin").unwrap_or([0.0; 3]),
            new_m.vec3("angles").unwrap_or([0.0; 3]),
            editor::ent_scale(&new_m),
            lo,
            hi,
        )?;
        let names = names.get_or_insert_with(|| {
            let mut n = mech::Names::of(doc);
            for (_, after) in ents.iter() {
                if let Some(e) = after {
                    let h = Head { kv: e.kv.clone(), conn: String::new() };
                    let _ = n.keep(&h);
                }
            }
            for (_, _, o) in solids.iter() {
                if let Some(h) = owner_head(doc, o) {
                    let _ = n.keep(&h);
                }
            }
            for (_, _, h) in heads.iter() {
                let _ = n.keep(h);
            }
            n
        });
        let mut ctrl_head = src_head;
        ctrl_head.remove("id");
        names.fresh_copy(&mut ctrl_head);
        let new_ctrl_name = ctrl_head
            .get("targetname")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Не удалось подобрать имя для копии дверного механизма".to_string())?
            .to_string();
        let side = hinge_side(&ctrl_head);
        let f = mech::flags(&ctrl_head) & !(SF_ROT_X | SF_ROT_Y);
        ctrl_head.set("origin", fmt3(geo.hinges[side]));
        ctrl_head.set("spawnflags", f.to_string());
        ctrl_head.remove(mech::TILT_KEY);

        let new_ctrl_id = doc.alloc_id();
        let solid_text = prism_solid(&geo, || doc.alloc_id());
        let new_solid_id = brushedit::key_id(&solid_text).ok_or_else(|| "не удалось создать блок копии двери".to_string())?;
        new_m.set("parentname", new_ctrl_name);
        ents[ei].1 = Some(new_m);
        added_solids.push((
            new_solid_id,
            Some(solid_text),
            SolidOwner::New { id: new_ctrl_id, kv: ctrl_head.kv, conn: ctrl_head.conn },
        ));
        if !group_has_pair(groups, mid, new_solid_id) {
            groups.push(vec![mid, new_solid_id]);
        }
    }
    solids.extend(added_solids);
    Ok(())
}

/// Persisted hinge side (`0` left, `1` right) of a model-door controller.
pub fn hinge_side(h: &Head) -> usize {
    match h.get(SIDE_KEY).map(str::trim) {
        Some("1") => 1,
        _ => 0,
    }
}

/// Finds the `func_door_rotating` model-door controller unambiguously linked to primary visual leaf `model_id`, if any.
pub fn controller_of(doc: &Doc, model_id: u64) -> Option<u64> {
    let e = doc.get(model_id)?;
    if !is_visual_leaf(e) {
        return None;
    }
    let parent = e.get("parentname").map(str::trim).filter(|s| !s.is_empty())?;
    let ctrl_id = controller_by_name(doc, parent)?;
    if ctrl_id == model_id || model_of(doc, ctrl_id) != Some(model_id) {
        return None;
    }
    Some(ctrl_id)
}

/// Finds the primary visual model point entity unambiguously parented to model-door controller `ctrl_id`, if any.
pub fn model_of(doc: &Doc, ctrl_id: u64) -> Option<u64> {
    if !may_be_controller(doc, &SolidOwner::Entity(ctrl_id)) {
        return None;
    }
    let h = doc.head(ctrl_id)?;
    if !is_controller(&h) {
        return None;
    }
    let name = h.get("targetname").map(str::trim).filter(|s| !s.is_empty())?;
    if controller_by_name(doc, name) != Some(ctrl_id) {
        return None;
    }
    let mut found = None;
    for &id in doc.links().children.get(&name.to_ascii_lowercase())? {
        if doc.is_point(id) && doc.get(id).is_some_and(is_visual_leaf) {
            if found.is_some() {
                return None;
            }
            found = Some(id);
        }
    }
    found
}

/// Computes live `DoorGeo` for a converted pair (from either the model id or controller id).
pub fn pair_geo(doc: &Doc, id: u64, info_of: impl Fn(&str) -> Option<ModelInfo>) -> Option<(u64, u64, DoorGeo)> {
    let (ctrl_id, model_id) = if let Some(c) = controller_of(doc, id) {
        (c, id)
    } else if let Some(m) = model_of(doc, id) {
        (id, m)
    } else {
        return None;
    };
    let e = doc.get(model_id)?;
    let model = scene::prop_model(e)?;
    let info = info_of(&model)?;
    if !info.ok {
        return None;
    }
    let (lo, hi) = model_local_source_bounds(&info);
    let o = e.vec3("origin").unwrap_or([0.0; 3]);
    let a = e.vec3("angles").unwrap_or([0.0; 3]);
    let s = editor::ent_scale(e);
    let geo = door_geo(o, a, s, lo, hi).ok()?;
    Some((ctrl_id, model_id, geo))
}

fn check_io(doc: &Doc, id: u64, e: &Ent, is_prop_door: bool) -> Result<(), String> {
    if is_prop_door {
        if e.get("slavename").is_some_and(|s| !s.trim().is_empty())
            || e.get("chainstodoor").is_some_and(|s| !s.trim().is_empty())
        {
            return Err("У двери задана связка с другой дверью (slavename/chainstodoor): такая связка не переносится автоматически".into());
        }
    }
    let own_outs = outputs::rows(&e.subs);
    for row in &own_outs {
        let ev = row.event.to_ascii_lowercase();
        if !SAFE_DOOR_OUTPUTS.contains(&ev.as_str()) {
            return Err(format!(
                "У модели есть исходящий сигнал «{}», который зависит от исходного класса и не переносится на дверной механизм",
                row.event
            ));
        }
    }
    let Some(name) = e.get("targetname").map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let refs = doc.links();
    let key = name.to_ascii_lowercase();
    if refs.named.get(&key).is_some_and(|ids| ids.iter().any(|other| *other != id)) {
        return Err(DUPLICATE_NAME_REFUSAL.into());
    }
    if refs.children.get(&key).is_some_and(|ids| ids.iter().any(|other| *other != id)) {
        return Err("К этой модели уже привязаны другие объекты (parentname): превращение нарушит их привязку".into());
    }
    for &oid in refs.door_refs.get(&key).into_iter().flatten().chain(&refs.senders) {
        if oid == id {
            continue;
        }
        let Some(h) = doc.head(oid) else { continue };
        for ref_key in ["slavename", "chainstodoor"] {
            if h.get(ref_key).is_some_and(|v| v.trim().eq_ignore_ascii_case(name)) {
                return Err(format!("На эту модель ссылается другой объект через {ref_key}: превращение нарушит связь"));
            }
        }
        for row in outputs::rows(&h.conn) {
            if row.target.trim().eq_ignore_ascii_case(name) {
                let inp = row.input.trim().to_ascii_lowercase();
                if !SAFE_DOOR_INPUTS.contains(&inp.as_str()) {
                    return Err(format!(
                        "Другой объект посылает этой модели действие «{}», которое не относится к дверному механизму",
                        row.input
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Evaluates whether point entity `id` can be offered / converted into a physical edge-hinged model door.
pub fn offer(doc: &Doc, id: u64, info: Option<&ModelInfo>) -> Offer {
    let Some(e) = doc.get(id) else {
        return Offer::Hidden;
    };
    if let Some(ctrl) = controller_of(doc, id) {
        let side = doc.head(ctrl).map(|h| hinge_side(&h)).unwrap_or(0);
        return Offer::AlreadyDoor { ctrl, side };
    }
    if scene::prop_model(e).is_none() {
        return Offer::Hidden;
    }
    let lc = e.class().to_ascii_lowercase();
    let is_regular = crate::things::is_regular_prop_class(&lc);
    let is_prop_door = lc == "prop_door_rotating";
    if !is_regular && !is_prop_door {
        return Offer::Hidden;
    }
    // Generated wall leaves belong to the wall builder; never offer conversion on them.
    if e.get(crate::build::leaf::KEY).is_some() {
        return if is_prop_door {
            Offer::Hidden
        } else {
            Offer::Refused("Эта створка создана инструментом «Строить» как часть стены".into())
        };
    }
    let Some(info) = info else {
        return if is_prop_door {
            Offer::Hidden
        } else {
            Offer::Refused("Модель ещё не загружена: нельзя вычислить размеры створки и петли".into())
        };
    };
    if !info.ok {
        return if is_prop_door {
            Offer::Hidden
        } else {
            Offer::Refused("Модель не загрузилась: нельзя вычислить размеры створки и петли".into())
        };
    }
    let (lo, hi) = model_local_source_bounds(info);
    // Stock edge-hinged prop_door_rotating models already rotate around their physical edge.
    if is_prop_door && !is_center_origin_bounds(lo, hi) {
        return Offer::Hidden;
    }
    if e.get("parentname").is_some_and(|p| !p.trim().is_empty()) {
        return Offer::Refused("У модели уже задан родитель (parentname): сначала отвяжите её от другого объекта".into());
    }
    if e.get(crate::mechset::SET_KEY).is_some_and(|s| !s.trim().is_empty()) {
        return Offer::Refused("Модель входит в сменный набор: уберите её из набора перед превращением в дверь".into());
    }
    let o = e.vec3("origin").unwrap_or([0.0; 3]);
    let a = e.vec3("angles").unwrap_or([0.0; 3]);
    let s = editor::ent_scale(e);
    if let Err(why) = door_geo(o, a, s, lo, hi) {
        return Offer::Refused(why);
    }
    if let Err(why) = check_io(doc, id, e, is_prop_door) {
        return Offer::Refused(why);
    }
    Offer::CanConvert
}

/// Chooses the visual prop class for the parented leaf model.
/// Models compiled with `$staticprop` or `prop_data` (`physics_only`) need `prop_dynamic_override`
/// so Source does not reject or delete them at spawn time.
pub fn visual_prop_class(info: &ModelInfo) -> &'static str {
    if info.static_prop || info.physics_only {
        "prop_dynamic_override"
    } else {
        "prop_dynamic"
    }
}

/// Validates and builds an atomic conversion plan without mutating `doc`.
pub fn build_plan(doc: &mut Doc, id: u64, info: &ModelInfo, side: usize) -> Result<ConversionPlan, String> {
    if side > 1 {
        return Err("Сторона петель должна быть 0 (слева) или 1 (справа)".into());
    }
    match offer(doc, id, Some(info)) {
        Offer::CanConvert => {}
        Offer::AlreadyDoor { .. } => return Err("Эта модель уже сделана дверью".into()),
        Offer::Refused(why) => return Err(why),
        Offer::Hidden => return Err("Эту вещь нельзя превратить в дверь из модели".into()),
    }
    let orig = doc.get(id).cloned().ok_or_else(|| format!("нет вещи {id}"))?;
    let is_prop_door = orig.class().eq_ignore_ascii_case("prop_door_rotating");
    let (lo, hi) = model_local_source_bounds(info);
    let o = orig.vec3("origin").unwrap_or([0.0; 3]);
    let a = orig.vec3("angles").unwrap_or([0.0; 3]);
    let s = editor::ent_scale(&orig);
    let geo = door_geo(o, a, s, lo, hi)?;

    // Preserve target identity when the entity had a targetname (incoming door links follow it).
    let existing_name = orig.get("targetname").map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let (default_label, default_name) = mech::fresh_name(doc, "Дверь");
    let ctrl_name = existing_name.unwrap_or(default_name);
    let ctrl_label = orig
        .get(NAME_KEY)
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .unwrap_or(default_label);

    // Carry compatible door settings when converting a center-origin prop_door_rotating.
    let distance = if is_prop_door {
        orig.get("distance").map(str::trim).filter(|v| !v.is_empty()).unwrap_or("90").to_string()
    } else {
        "90".to_string()
    };
    let speed = if is_prop_door {
        orig.get("speed").map(str::trim).filter(|v| !v.is_empty()).unwrap_or("100").to_string()
    } else {
        "100".to_string()
    };
    let wait_val: f64 = if is_prop_door {
        orig.get("returndelay").and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(-1.0)
    } else {
        -1.0
    };
    let wait = if wait_val >= 0.0 { brushedit::fmt(wait_val, 2) } else { "-1".to_string() };
    let forceclosed = if is_prop_door && orig.get("forceclosed").map(str::trim) == Some("1") { "1" } else { "0" };
    let old_flags = orig.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).max(0) as u32;
    let mut ctrl_flags = SF_DOOR_USE;
    if wait_val < 0.0 {
        ctrl_flags |= SF_DOOR_TOGGLE;
    }
    if is_prop_door && (old_flags & SF_DOOR_LOCKED != 0) {
        ctrl_flags |= SF_DOOR_LOCKED;
    }
    if is_prop_door && orig.get("opendir").and_then(|v| v.trim().parse::<i32>().ok()) == Some(2) {
        ctrl_flags |= SF_ROT_REVERSE;
    }

    // Carry safe door connections to the controller.
    let ctrl_conn = orig.conn();

    // Build updated visual model entity keeping its id, pose, material overrides, skin, and scale.
    let mut next_model = orig.clone();
    next_model.set("classname", visual_prop_class(info).to_string());
    editor::fix_scale_key(&mut next_model);
    crate::things::sanitize_still_marker(&mut next_model);
    next_model.set("solid", "0".to_string());
    next_model.set("parentname", ctrl_name.clone());
    next_model.set(LEAF_KEY, "1".to_string());
    next_model.remove("targetname");
    next_model.remove(NAME_KEY);
    if !ctrl_conn.is_empty() {
        next_model.set_conn("");
    }
    if is_prop_door {
        for k in PROP_DOOR_KEYS {
            next_model.remove(k);
        }
        next_model.remove("spawnflags");
    }

    // Build controller brush entity + oriented nodraw prism solid.
    let ctrl_id = doc.alloc_id();
    let solid_text = prism_solid(&geo, || doc.alloc_id());
    let solid_id = brushedit::key_id(&solid_text).ok_or_else(|| "не удалось создать блок двери".to_string())?;
    let ctrl_kv = vec![
        ("classname".into(), "func_door_rotating".into()),
        ("targetname".into(), ctrl_name),
        (NAME_KEY.into(), ctrl_label),
        (MECH_KEY.into(), MECH_KIND.into()),
        (SIDE_KEY.into(), side.to_string()),
        ("origin".into(), fmt3(geo.hinges[side])),
        ("angles".into(), "0 0 0".into()),
        ("distance".into(), distance),
        ("speed".into(), speed),
        ("wait".into(), wait),
        ("spawnflags".into(), ctrl_flags.to_string()),
        ("solidbsp".into(), "0".into()),
        ("forceclosed".into(), forceclosed.into()),
    ];
    let owner = SolidOwner::New { id: ctrl_id, kv: ctrl_kv, conn: ctrl_conn };

    Ok(ConversionPlan { next_model, ctrl_id, solid_id, solid_text, owner, geo, side })
}

/// Converts model point entity `id` into an edge-hinged model door in one atomic undoable step.
pub fn convert(world: &mut World, id: u64, side: usize) -> ActionResult {
    let model = {
        let ed = world.resource::<Editor>();
        let e = ed.doc.get(id).ok_or_else(|| format!("нет вещи {id}"))?;
        scene::prop_model(e).ok_or_else(|| "У этой вещи нет модели".to_string())?
    };
    let info = model_info_of(world, &model).ok_or_else(|| format!("Модель {model} не найдена"))?;
    let plan = {
        let mut ed = world.resource_mut::<Editor>();
        build_plan(&mut ed.doc, id, &info, side)?
    };
    editor::apply_mixed_groups(
        world,
        "Дверь из модели",
        vec![(id, Some(plan.next_model))],
        vec![(plan.solid_id, Some(plan.solid_text), plan.owner)],
        vec![vec![id, plan.solid_id]],
    )?;
    // Keep the model-door pair selected; solo_model_door in card.rs still renders the model's door card.
    if world.contains_resource::<crate::brushes::Brushes>() {
        crate::brushes::select(world, vec![plan.solid_id], false, Some(plan.solid_id), None);
    } else if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
        bs.ids = [plan.solid_id].into_iter().collect();
        bs.seed = Some(plan.solid_id);
        bs.reach = None;
    }
    if let Some(mut sel) = world.get_resource_mut::<editor::Selection>() {
        sel.ids = [id].into_iter().collect();
    }
    Ok(json!({
        "model_id": id,
        "controller_id": plan.ctrl_id,
        "solid_id": plan.solid_id,
        "side": plan.side,
        "origin": plan.geo.hinges[plan.side],
    }))
}

/// Switches a converted model door's physical hinge between left (`0`) and right (`1`) edge
/// in one atomic undoable step. `id` may be either the controller id or the visual model id.
pub fn set_hinge(world: &mut World, id: u64, side: usize) -> ActionResult {
    if side > 1 {
        return Err("Сторона петель должна быть 0 (слева) или 1 (справа)".into());
    }
    let (ctrl_id, model_id, model) = {
        let ed = world.resource::<Editor>();
        let ctrl_id = if ed.doc.head(id).is_some_and(|h| is_controller(&h)) {
            id
        } else {
            controller_of(&ed.doc, id).ok_or_else(|| "Эта вещь не является дверью из модели".to_string())?
        };
        let model_id = model_of(&ed.doc, ctrl_id).ok_or_else(|| "Не найдена модель двери".to_string())?;
        let e = ed.doc.get(model_id).ok_or_else(|| format!("нет вещи {model_id}"))?;
        let m = scene::prop_model(e).ok_or_else(|| "У двери не задана модель".to_string())?;
        (ctrl_id, model_id, m)
    };
    let info = model_info_of(world, &model).ok_or_else(|| format!("Модель {model} не найдена"))?;
    let (geo, mut head) = {
        let ed = world.resource::<Editor>();
        let e = ed.doc.get(model_id).ok_or_else(|| format!("нет вещи {model_id}"))?;
        let (lo, hi) = model_local_source_bounds(&info);
        let geo = door_geo(e.vec3("origin").unwrap_or([0.0; 3]), e.vec3("angles").unwrap_or([0.0; 3]), editor::ent_scale(e), lo, hi)?;
        let h = ed.doc.head(ctrl_id).ok_or_else(|| format!("нет механизма {ctrl_id}"))?;
        (geo, h)
    };
    let f = mech::flags(&head) & !(SF_ROT_X | SF_ROT_Y);
    head.set("origin", fmt3(geo.hinges[side]));
    head.set(SIDE_KEY, side.to_string());
    head.set("spawnflags", f.to_string());
    outputs::apply_heads(world, "Петли двери", vec![(ctrl_id, head)], None)?;
    Ok(json!({
        "controller_id": ctrl_id,
        "model_id": model_id,
        "side": side,
        "origin": geo.hinges[side],
    }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use bevy::math::Vec3;

    use super::*;

    fn test_info(src_lo: [f32; 3], src_hi: [f32; 3], static_prop: bool, physics_only: bool) -> ModelInfo {
        let a = Vec3::from_array(scene::to_bevy32(src_lo));
        let b = Vec3::from_array(scene::to_bevy32(src_hi));
        ModelInfo {
            ok: true,
            static_prop,
            physics_only,
            pose_preview: crate::model::PosePreview::Pending,
            skins: 2,
            min: a.min(b),
            max: a.max(b),
            tris: 12,
            lods: 1,
            card_share: 0.0,
            rest_lift: 0.0,
            error: None,
            textures: vec![],
            part_tex: vec![],
        }
    }

    fn doc_with(extra_ents: &str) -> Doc {
        let vmf = format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{extra_ents}"
        );
        Doc::from_text(PathBuf::from("test.vmf"), vmf).unwrap()
    }

    fn apply_plan_to_doc(doc: &mut Doc, model_id: u64, plan: &ConversionPlan) {
        doc.put(model_id, Some(plan.next_model.clone())).unwrap();
        doc.add_solid(plan.solid_id, plan.solid_text.clone(), plan.owner.clone()).unwrap();
    }

    #[test]
    fn yawed_thin_door_builds_tight_oriented_prism_and_exact_edges() {
        // Center-origin thin door: width 48 along Y (-24..24), thickness 4 along X (-2..2), height 96 (0..96)
        let info = test_info([-2.0, -24.0, 0.0], [2.0, 24.0, 96.0], true, false);
        let (lo, hi) = model_local_source_bounds(&info);
        assert!(is_center_origin_bounds(lo, hi));

        let origin = [100.0_f32, -250.0, 32.0];
        let yaw = 37.0_f32;
        let scale = 1.25_f32;
        let geo = door_geo(origin, [0.0, yaw, 0.0], scale, lo, hi).unwrap();
        assert_eq!(geo.width_axis, 1);
        assert!((geo.size[0] - 60.0).abs() < 1e-6); // 48 * 1.25
        assert!((geo.size[1] - 5.0).abs() < 1e-6); // 4 * 1.25
        assert!((geo.size[2] - 120.0).abs() < 1e-6); // 96 * 1.25

        // Build solid and verify 6 valid faces, outward normals, NODRAW on all sides, and tight oriented volume (NOT fat AABB)
        let mut next_id = 500u64;
        let text = prism_solid(&geo, || {
            let id = next_id;
            next_id += 1;
            id
        });
        let solid = brushedit::parse(&text).unwrap();
        assert_eq!(solid.sides.len(), 6);
        assert!(solid.sides.iter().all(|s| s.material.eq_ignore_ascii_case(NODRAW_MATERIAL)));

        let (faces, _) = crate::brush::solid_faces(&solid);
        assert_eq!(faces.len(), 6, "all 6 faces must close cleanly");
        let center = geo.xf.point([0.0, 0.0, 60.0]);
        for f in &faces {
            assert!(f.verts.len() >= 4);
            let fc = [0, 1, 2].map(|k| f.verts.iter().map(|v| v[k]).sum::<f64>() / f.verts.len() as f64);
            let outward = (fc[0] - center[0]) * f.normal[0] + (fc[1] - center[1]) * f.normal[1] + (fc[2] - center[2]) * f.normal[2];
            assert!(outward > 0.0, "face normal must point outward: {outward}");
        }
        // Check thickness in the rotated local frame (proving it is NOT a fat world AABB!)
        let inv = Rigid::translate([-origin[0] as f64, -origin[1] as f64, -origin[2] as f64])
            .then(&Rigid::rot_z(-yaw as f64, [0.0, 0.0, 0.0]));
        let mut min_x = f64::MAX;
        let mut max_x = f64::MIN;
        let mut min_y = f64::MAX;
        let mut max_y = f64::MIN;
        for f in &faces {
            for v in &f.verts {
                let lv = inv.point(*v);
                min_x = min_x.min(lv[0]);
                max_x = max_x.max(lv[0]);
                min_y = min_y.min(lv[1]);
                max_y = max_y.max(lv[1]);
            }
        }
        assert!((max_x - min_x - 5.0).abs() < 0.05, "rotated thickness must stay 5, not fat AABB: {}", max_x - min_x);
        assert!((max_y - min_y - 60.0).abs() < 0.05, "rotated width must stay 60: {}", max_y - min_y);

        // Two hinge sides sit on exact opposite edges, 60 units apart
        let dist = ((geo.hinges[1][0] - geo.hinges[0][0]).powi(2) + (geo.hinges[1][1] - geo.hinges[0][1]).powi(2)).sqrt();
        assert!((dist - 60.0).abs() < 1e-4);
        assert!((geo.hinges[0][2] - (32.0 + 60.0)).abs() < 1e-4);
        assert!((geo.hinges[1][2] - (32.0 + 60.0)).abs() < 1e-4);
    }

    #[test]
    fn width_vs_thickness_works_for_both_x_and_y_oriented_models() {
        let info_x = test_info([-20.0, -3.0, 0.0], [20.0, 3.0, 80.0], false, false);
        let (lox, hix) = model_local_source_bounds(&info_x);
        let gx = door_geo([0.0; 3], [0.0, 90.0, 0.0], 1.0, lox, hix).unwrap();
        assert_eq!(gx.width_axis, 0);
        // At yaw 90, local X (-20..20) maps to world Y (-20..20)
        assert!((gx.hinges[0][1] - (-20.0)).abs() < 1e-4 && (gx.hinges[1][1] - 20.0).abs() < 1e-4);

        let info_y = test_info([-3.0, -20.0, 0.0], [3.0, 20.0, 80.0], false, false);
        let (loy, hiy) = model_local_source_bounds(&info_y);
        let gy = door_geo([0.0; 3], [0.0, 90.0, 0.0], 1.0, loy, hiy).unwrap();
        assert_eq!(gy.width_axis, 1);
        // At yaw 90, local Y (-20..20) maps to world -X (+20..-20)
        assert!((gy.hinges[0][0] - 20.0).abs() < 1e-4 && (gy.hinges[1][0] - (-20.0)).abs() < 1e-4);
    }

    #[test]
    fn stock_edge_hinged_prop_door_is_hidden_while_center_origin_converts_with_io() {
        let stock_info = test_info([-2.0, 0.0, 0.0], [2.0, 48.0, 96.0], false, false);
        let (slo, shi) = model_local_source_bounds(&stock_info);
        assert!(!is_center_origin_bounds(slo, shi));

        let mut doc = doc_with(
            "entity\n{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_door_rotating\"\n\t\"model\" \"models/props_c17/door01_left.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 45 0\"\n\t\"targetname\" \"my_door\"\n\t\"distance\" \"110\"\n\t\"speed\" \"140\"\n\t\"returndelay\" \"5\"\n\t\"spawnflags\" \"2048\"\n\tconnections\n\t{\n\t\t\"OnFullyOpen\" \"lamp_1,TurnOn,,0,-1\"\n\t}\n}\nentity\n{\n\t\"id\" \"11\"\n\t\"classname\" \"func_button\"\n\t\"origin\" \"32 0 48\"\n\tconnections\n\t{\n\t\t\"OnPressed\" \"my_door,Toggle,,0,-1\"\n\t}\n}\n",
        );
        // Stock door with edge origin is NOT offered/auto-converted
        assert_eq!(offer(&doc, 10, Some(&stock_info)), Offer::Hidden);

        // Center-origin prop_door_rotating IS offered and preserves identity, settings & safe I/O
        let center_info = test_info([-2.0, -24.0, 0.0], [2.0, 24.0, 96.0], false, false);
        assert_eq!(offer(&doc, 10, Some(&center_info)), Offer::CanConvert);
        let plan = build_plan(&mut doc, 10, &center_info, 1).unwrap();
        apply_plan_to_doc(&mut doc, 10, &plan);

        let ctrl_head = doc.head(plan.ctrl_id).unwrap();
        assert_eq!(ctrl_head.class(), "func_door_rotating");
        assert_eq!(ctrl_head.get("targetname"), Some("my_door"));
        assert_eq!(ctrl_head.get("distance"), Some("110"));
        assert_eq!(ctrl_head.get("speed"), Some("140"));
        assert_eq!(ctrl_head.get("wait"), Some("5"));
        assert_eq!(ctrl_head.get(SIDE_KEY), Some("1"));
        assert!(mech::flags(&ctrl_head) & SF_DOOR_LOCKED != 0);
        assert!(mech::flags(&ctrl_head) & SF_DOOR_TOGGLE == 0); // wait >= 0 -> auto-close
        assert_eq!(outputs::rows(&ctrl_head.conn).len(), 1);
        assert_eq!(outputs::rows(&ctrl_head.conn)[0].event, "OnFullyOpen");

        let model_ent = doc.get(10).unwrap();
        assert_eq!(model_ent.class(), "prop_dynamic");
        assert_eq!(model_ent.get("solid"), Some("0"));
        assert_eq!(model_ent.get("parentname"), Some("my_door"));
        assert_eq!(model_ent.get("targetname"), None);
        assert!(outputs::rows(&model_ent.subs).is_empty());
        assert_eq!(controller_of(&doc, 10), Some(plan.ctrl_id));
        assert_eq!(model_of(&doc, plan.ctrl_id), Some(10));
    }

    #[test]
    fn preserves_material_overrides_skin_scale_and_round_trips_vmf() {
        let info = test_info([-3.0, -20.0, 0.0], [3.0, 20.0, 88.0], true, false);
        let mut doc = doc_with(
            "entity\n{\n\t\"id\" \"20\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/custom/heavy_door.mdl\"\n\t\"origin\" \"50 120 16\"\n\t\"angles\" \"0 30 0\"\n\t\"skin\" \"1\"\n\t\"uniformscale\" \"1.4\"\n\t\"rh_mat0\" \"wood_old>custom/wood/oak_dark\"\n\t\"rh_mat1\" \"iron_trim>custom/metal/bronze\"\n}\n",
        );
        let plan = build_plan(&mut doc, 20, &info, 0).unwrap();
        apply_plan_to_doc(&mut doc, 20, &plan);

        // Round-trip through rendered VMF text (save + reopen)
        let saved = doc.render();
        let reopened = Doc::from_text(PathBuf::from("reopened.vmf"), saved).unwrap();
        let m = reopened.get(20).unwrap();
        assert_eq!(m.class(), "prop_dynamic_override");
        assert_eq!(m.get("solid"), Some("0"));
        assert_eq!(m.get("skin"), Some("1"));
        assert_eq!(m.get("modelscale"), Some("1.4"));
        assert_eq!(m.get("uniformscale"), None);
        assert_eq!(m.get("rh_mat0"), Some("wood_old>custom/wood/oak_dark"));
        assert_eq!(m.get("rh_mat1"), Some("iron_trim>custom/metal/bronze"));
        assert_eq!(m.get("origin"), Some("50 120 16"));
        assert_eq!(m.get("angles"), Some("0 30 0"));

        let ctrl = controller_of(&reopened, 20).expect("controller survives save/reopen");
        let ch = reopened.head(ctrl).unwrap();
        assert_eq!(ch.class(), "func_door_rotating");
        assert_eq!(m.get("parentname"), ch.get("targetname"));
        assert_eq!(ch.get(MECH_KEY), Some(MECH_KIND));
        assert_eq!(ch.get(SIDE_KEY), Some("0"));

        // Compiled/staged entity compatibility: slots::swaps reads both overrides from converted prop
        let sw = crate::slots::swaps(m);
        assert_eq!(sw.len(), 2);
        assert_eq!(sw[0].mat, "custom/wood/oak_dark");
        assert_eq!(sw[1].mat, "custom/metal/bronze");
        // Verify controller has its nodraw solid in reopened doc
        let ctrl_solids: Vec<u64> = reopened.solids().filter(|(_, o)| o.entity() == Some(ctrl)).map(|(s, _)| s).collect();
        assert_eq!(ctrl_solids.len(), 1);
        let parsed = brushedit::parse(reopened.solid(ctrl_solids[0]).unwrap()).unwrap();
        assert!(parsed.sides.iter().all(|s| s.material.eq_ignore_ascii_case(NODRAW_MATERIAL)));
    }

    #[test]
    fn refuses_unsupported_states_without_corrupting_doc() {
        let info = test_info([-2.0, -24.0, 0.0], [2.0, 24.0, 96.0], true, false);
        let cases = [
            // Tilted pitch
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"15 0 0\"\n}\n",
            // Existing parentname
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"parentname\" \"lift_1\"\n}\n",
            // Generated wall leaf
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"rh_leaf\" \"1\"\n}\n",
            // Swappable set member
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"rh_set\" \"fort_1\"\n}\n",
            // Native-only output
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_door_rotating\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\tconnections\n\t{\n\t\t\"OnBreak\" \"relay_1,Trigger,,0,-1\"\n\t}\n}\n",
            // External non-door input targeting this prop
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"targetname\" \"prop_x\"\n}\nentity\n{\n\t\"id\" \"31\"\n\t\"classname\" \"func_button\"\n\tconnections\n\t{\n\t\t\"OnPressed\" \"prop_x,SetAnimation,idle,0,-1\"\n\t}\n}\n",
            // Another entity parented to this prop
            "entity\n{\n\t\"id\" \"30\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/a.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"targetname\" \"prop_x\"\n}\nentity\n{\n\t\"id\" \"31\"\n\t\"classname\" \"light\"\n\t\"parentname\" \"prop_x\"\n}\n",
        ];
        for (idx, body) in cases.iter().enumerate() {
            let mut doc = doc_with(body);
            let before = doc.render();
            assert!(build_plan(&mut doc, 30, &info, 0).is_err(), "case {idx} must be refused");
            assert_eq!(doc.render(), before, "case {idx} must leave document untouched");
        }
    }

    #[test]
    fn atomic_world_conversion_and_undo_redo_and_hinge_swap() {
        use bevy::prelude::{Assets, Image, Mesh};

        let model_path = "models/custom/door.mdl";
        let info = test_info([-2.0, -24.0, 0.0], [2.0, 24.0, 96.0], true, false);
        let mut doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/custom/door.mdl\"\n\t\"origin\" \"10 20 0\"\n\t\"angles\" \"0 45 0\"\n\t\"uniformscale\" \"1.2\"\n\t\"rh_mat1\" \"tex_a>custom/mat_b\"\n}\n",
        );
        doc.track_net(true);
        let before_vmf = doc.render();

        let mut world = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh.clone(),
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        world.init_resource::<editor::Selection>();
        world.init_resource::<editor::Ents>();
        world.init_resource::<editor::ViewState>();
        world.init_resource::<editor::History>();
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::brushes::BrushView>();

        let (mut images, mut meshes, mut mats) = (
            Assets::<Image>::default(),
            Assets::<Mesh>::default(),
            Assets::<crate::render::WfMaterial>::default(),
        );
        let mut lib = crate::assets::Lib::new(
            std::sync::Arc::new(crate::vfs::Vfs::build(&[])),
            &mut images,
            &mut meshes,
            &mut mats,
        );
        lib.models.insert(
            model_path.to_string(),
            crate::assets::ModelRt { parts: Vec::new(), info: info.clone(), bvh, seq0: None },
        );
        world.insert_resource(images);
        world.insert_resource(meshes);
        world.insert_resource(mats);
        world.insert_resource(lib);

        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();

        assert_eq!(world.resource::<editor::History>().undo.len(), 1);
        {
            let ed = world.resource::<Editor>();
            assert_eq!(controller_of(&ed.doc, 40), Some(ctrl_id));
            assert_eq!(ed.doc.get(40).unwrap().get("solid"), Some("0"));
            assert_eq!(ed.doc.get(40).unwrap().get("rh_mat1"), Some("tex_a>custom/mat_b"));
            assert_eq!(ed.doc.get(40).unwrap().get("modelscale"), Some("1.2"));
            assert_eq!(ed.doc.head(ctrl_id).unwrap().get(SIDE_KEY), Some("0"));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Ent(40)));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Solid(solid_id)));
        }

        // Swap hinge left -> right after conversion and verify controller origin moves to the opposite edge
        let origin_left = world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin").unwrap().to_string();
        set_hinge(&mut world, 40, 1).unwrap();
        let origin_right = world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin").unwrap().to_string();
        assert_ne!(origin_left, origin_right);
        assert_eq!(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get(SIDE_KEY), Some("1"));
        assert_eq!(world.resource::<editor::History>().undo.len(), 2);

        // Undo hinge swap -> back to left edge
        assert!(editor::undo(&mut world, false).is_some());
        assert_eq!(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin"), Some(origin_left.as_str()));
        assert_eq!(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get(SIDE_KEY), Some("0"));

        // Undo conversion -> restores original prop_static and removes controller solid cleanly
        assert!(editor::undo(&mut world, false).is_some());
        {
            let ed = world.resource::<Editor>();
            assert_eq!(controller_of(&ed.doc, 40), None);
            assert!(ed.doc.solid(solid_id).is_none());
            assert_eq!(ed.doc.get(40).unwrap().class(), "prop_static");
            assert_eq!(ed.doc.get(40).unwrap().get("uniformscale"), Some("1.2"));
            assert_eq!(ed.doc.render(), before_vmf);
        }

        // Redo conversion -> brings back the full converted door
        assert!(editor::undo(&mut world, true).is_some());
        {
            let ed = world.resource::<Editor>();
            assert_eq!(controller_of(&ed.doc, 40), Some(ctrl_id));
            assert!(ed.doc.solid(solid_id).is_some());
        }
    }

    fn test_world_with(doc: Doc, models: &[(&str, ModelInfo)]) -> World {
        use bevy::prelude::{Assets, Image, Mesh};

        let mut world = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh.clone(),
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        world.init_resource::<editor::Selection>();
        world.init_resource::<editor::Ents>();
        world.init_resource::<editor::ViewState>();
        world.init_resource::<editor::History>();
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::brushes::BrushView>();
        world.init_resource::<crate::tools::Groups>();

        let (mut images, mut meshes, mut mats) = (
            Assets::<Image>::default(),
            Assets::<Mesh>::default(),
            Assets::<crate::render::WfMaterial>::default(),
        );
        let mut lib = crate::assets::Lib::new(
            std::sync::Arc::new(crate::vfs::Vfs::build(&[])),
            &mut images,
            &mut meshes,
            &mut mats,
        );
        for (path, info) in models {
            lib.models.insert(
                (*path).to_string(),
                crate::assets::ModelRt { parts: Vec::new(), info: info.clone(), bvh: bvh.clone(), seq0: None },
            );
        }
        world.insert_resource(images);
        world.insert_resource(meshes);
        world.insert_resource(mats);
        world.insert_resource(lib);
        world
    }

    fn synth_centered_door_info() -> ModelInfo {
        let mut info = test_info([-2.0, -24.0, 0.0], [2.0, 24.0, 88.0], true, false);
        info.textures = vec![
            ("door_wood".into(), "wood/door_wood".into()),
            ("door_frame".into(), "metal/door_frame".into()),
            ("door_glass".into(), "glass/door_glass".into()),
        ];
        info
    }

    fn solid_centroid(solid_text: &str) -> [f64; 3] {
        let solid = brushedit::parse(solid_text).unwrap();
        let (faces, _) = crate::brush::solid_faces(&solid);
        assert_eq!(faces.len(), 6);
        let mut sum = [0.0; 3];
        let mut n = 0usize;
        for f in &faces {
            for v in &f.verts {
                sum[0] += v[0];
                sum[1] += v[1];
                sum[2] += v[2];
                n += 1;
            }
        }
        [sum[0] / n as f64, sum[1] / n as f64, sum[2] / n as f64]
    }

    #[test]
    fn convert_transform_yaw31_scale125_move_x36_reuses_ids_undo_and_save_reopen() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let (lo, hi) = model_local_source_bounds(&info);
        let mut doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"100 -250 32\"\n\t\"angles\" \"0 31 0\"\n\t\"skin\" \"1\"\n\t\"uniformscale\" \"1.25\"\n\t\"rendermode\" \"5\"\n\t\"renderamt\" \"180\"\n\t\"rh_mat0\" \"door_wood>custom/wood_dark\"\n\t\"rh_mat2\" \"door_glass>custom/glass_frosted\"\n}\n",
        );
        doc.track_net(true);
        let mut world = test_world_with(doc, &[(model_path, info.clone())]);

        // Convert to model door (side 0)
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();
        assert!(world.resource::<crate::tools::Groups>().has_exact(&[40, solid_id]));
        assert!(is_pair_selection(&world.resource::<Editor>().doc, 40, &[solid_id]));

        // Check both hinge sides (0 and 1) numerically at 31 deg yaw, 1.25 scale
        let geo0 = door_geo([100.0, -250.0, 32.0], [0.0, 31.0, 0.0], 1.25, lo, hi).unwrap();
        let h0 = parse_vec3(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
        for k in 0..3 {
            assert!((h0[k] - geo0.hinges[0][k]).abs() < 0.01, "side 0 axis {k}: {} vs {}", h0[k], geo0.hinges[0][k]);
        }
        set_hinge(&mut world, 40, 1).unwrap();
        let h1 = parse_vec3(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
        for k in 0..3 {
            assert!((h1[k] - geo0.hinges[1][k]).abs() < 0.01, "side 1 axis {k}: {} vs {}", h1[k], geo0.hinges[1][k]);
        }
        set_hinge(&mut world, 40, 0).unwrap();

        // Record solid + side IDs and initial prism centroid
        let ids_before = crate::doc::text_ids(world.resource::<Editor>().doc.solid(solid_id).unwrap());
        assert_eq!(ids_before.len(), 7);
        assert_eq!(ids_before[0], solid_id);
        let c_before = solid_centroid(world.resource::<Editor>().doc.solid(solid_id).unwrap());

        // Move visual model by +36 X -> hinge and prism planes shift by exact +36 X, reusing all 7 IDs
        let mut moved = world.resource::<Editor>().doc.get(40).unwrap().clone();
        moved.set("origin", "136 -250 32");
        editor::apply(&mut world, "Перемещение", vec![(40, Some(moved))]).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert_eq!(ed.doc.get(40).unwrap().vec3("origin"), Some([136.0, -250.0, 32.0]));
            let h_moved = parse_vec3(ed.doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
            assert!((h_moved[0] - (h0[0] + 36.0)).abs() < 0.02);
            assert!((h_moved[1] - h0[1]).abs() < 0.02);
            assert!((h_moved[2] - h0[2]).abs() < 0.02);

            let solid_txt = ed.doc.solid(solid_id).unwrap();
            assert_eq!(crate::doc::text_ids(solid_txt), ids_before, "solid and side IDs must be reused");
            let c_after = solid_centroid(solid_txt);
            assert!((c_after[0] - (c_before[0] + 36.0)).abs() < 0.05);
            assert!((c_after[1] - c_before[1]).abs() < 0.05);
            assert!((c_after[2] - c_before[2]).abs() < 0.05);

            // Visual properties preserved
            let m = ed.doc.get(40).unwrap();
            assert_eq!(m.get("skin"), Some("1"));
            assert_eq!(m.get("rendermode"), Some("5"));
            assert_eq!(m.get("renderamt"), Some("180"));
            assert_eq!(m.get("rh_mat0"), Some("door_wood>custom/wood_dark"));
            assert_eq!(m.get("rh_mat2"), Some("door_glass>custom/glass_frosted"));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Ent(40)));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Solid(solid_id)));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Head(ctrl_id)));
        }

        // Change model yaw (31 -> 74) and positive scale (1.25 -> 1.5)
        let mut rotated = world.resource::<Editor>().doc.get(40).unwrap().clone();
        rotated.set("angles", "0 74 0");
        rotated.set("modelscale", "1.5");
        editor::apply(&mut world, "Поворот и масштаб", vec![(40, Some(rotated))]).unwrap();
        let geo_rot = door_geo([136.0, -250.0, 32.0], [0.0, 74.0, 0.0], 1.5, lo, hi).unwrap();
        {
            let ed = world.resource::<Editor>();
            let h_rot = parse_vec3(ed.doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
            for k in 0..3 {
                assert!((h_rot[k] - geo_rot.hinges[0][k]).abs() < 0.02);
            }
            let solid_txt = ed.doc.solid(solid_id).unwrap();
            assert_eq!(crate::doc::text_ids(solid_txt), ids_before, "yaw+scale must still reuse solid & side IDs");
            let parsed = brushedit::parse(solid_txt).unwrap();
            assert!(parsed.sides.iter().all(|s| s.material.eq_ignore_ascii_case(NODRAW_MATERIAL)));
            // Verify tight oriented local dimensions (thickness 6, width 72, height 132)
            let inv = Rigid::translate([-136.0, 250.0, -32.0]).then(&Rigid::rot_z(-74.0, [0.0; 3]));
            let (faces, _) = crate::brush::solid_faces(&parsed);
            let (mut lx0, mut lx1, mut ly0, mut ly1, mut lz0, mut lz1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN, f64::MAX, f64::MIN);
            for f in &faces {
                for v in &f.verts {
                    let p = inv.point(*v);
                    lx0 = lx0.min(p[0]);
                    lx1 = lx1.max(p[0]);
                    ly0 = ly0.min(p[1]);
                    ly1 = ly1.max(p[1]);
                    lz0 = lz0.min(p[2]);
                    lz1 = lz1.max(p[2]);
                }
            }
            assert!((lx1 - lx0 - 6.0).abs() < 0.05);
            assert!((ly1 - ly0 - 72.0).abs() < 0.05);
            assert!((lz1 - lz0 - 132.0).abs() < 0.05);
        }

        // One Undo restores the 31 deg / 1.25 scale / +36 X pose on both visual model and controller
        assert!(editor::undo(&mut world, false).is_some());
        {
            let ed = world.resource::<Editor>();
            assert_eq!(ed.doc.get(40).unwrap().vec3("angles"), Some([0.0, 31.0, 0.0]));
            assert!((editor::ent_scale(ed.doc.get(40).unwrap()) - 1.25).abs() < 1e-4);
            let h_back = parse_vec3(ed.doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
            assert!((h_back[0] - (h0[0] + 36.0)).abs() < 0.02);
        }

        // Real save + reopen round-trip: controller is now SolidOwner::Entity(ctrl_id)
        let saved_vmf = world.resource::<Editor>().doc.render();
        let mut reopened_doc = Doc::from_text(PathBuf::from("reopened_door.vmf"), saved_vmf).unwrap();
        reopened_doc.track_net(true);
        let mut world2 = test_world_with(reopened_doc, &[(model_path, info)]);
        assert_eq!(controller_of(&world2.resource::<Editor>().doc, 40), Some(ctrl_id));
        assert_eq!(world2.resource::<Editor>().doc.solid_owner(solid_id), Some(&SolidOwner::Entity(ctrl_id)));

        let mut moved2 = world2.resource::<Editor>().doc.get(40).unwrap().clone();
        moved2.set("origin", "136 -226 32"); // +24 Y
        editor::apply(&mut world2, "Перемещение", vec![(40, Some(moved2))]).unwrap();
        {
            let ed = world2.resource::<Editor>();
            let h2 = parse_vec3(ed.doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
            assert!((h2[0] - (h0[0] + 36.0)).abs() < 0.02);
            assert!((h2[1] - (h0[1] + 24.0)).abs() < 0.02);
            assert_eq!(crate::doc::text_ids(ed.doc.solid(solid_id).unwrap()), ids_before);
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Ent(40)));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Ent(ctrl_id)));
            assert!(ed.doc.net_touched(&crate::doc::NetKey::Solid(solid_id)));
        }
        assert!(editor::undo(&mut world2, false).is_some());
        assert_eq!(world2.resource::<Editor>().doc.get(40).unwrap().vec3("origin"), Some([136.0, -250.0, 32.0]));
    }

    #[test]
    fn group_move_does_not_double_move_controller() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"100 -250 32\"\n\t\"angles\" \"0 31 0\"\n\t\"uniformscale\" \"1.25\"\n}\n",
        );
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();
        let h0 = parse_vec3(world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
        let c0 = solid_centroid(world.resource::<Editor>().doc.solid(solid_id).unwrap());

        // Simulate brushes::commit_moves submitting BOTH moved model AND moved solid by +36 X
        let (moved_model, moved_solid, owner) = {
            let ed = world.resource::<Editor>();
            let mut m = ed.doc.get(40).unwrap().clone();
            m.set("origin", "136 -250 32");
            let s = brushedit::transform(ed.doc.solid(solid_id).unwrap(), &Rigid::translate([36.0, 0.0, 0.0]));
            let o = ed.doc.solid_owner(solid_id).unwrap().clone();
            (m, s, o)
        };
        editor::apply_mixed(&mut world, "Сдвинуть блоки", vec![(40, Some(moved_model))], vec![(solid_id, Some(moved_solid), owner)]).unwrap();

        let ed = world.resource::<Editor>();
        let h1 = parse_vec3(ed.doc.head(ctrl_id).unwrap().get("origin").unwrap()).unwrap();
        let c1 = solid_centroid(ed.doc.solid(solid_id).unwrap());
        // Must shift by +36 (NOT +72!)
        assert!((h1[0] - (h0[0] + 36.0)).abs() < 0.02);
        assert!((c1[0] - (c0[0] + 36.0)).abs() < 0.05);
    }

    #[test]
    fn paired_deletion_from_either_side_leaves_no_orphans_and_undoes_atomically() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 0 0\"\n}\n",
        );
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();

        // 1. Delete from visual model side
        editor::apply(&mut world, "Удаление", vec![(40, None)]).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(40).is_none());
            assert!(ed.doc.solid(solid_id).is_none());
            assert!(ed.doc.head(ctrl_id).is_none());
        }
        // One Undo restores both
        assert!(editor::undo(&mut world, false).is_some());
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(40).is_some());
            assert!(ed.doc.solid(solid_id).is_some());
            assert!(ed.doc.head(ctrl_id).is_some());
        }

        // 2. Delete from controller solid side
        let owner = world.resource::<Editor>().doc.solid_owner(solid_id).unwrap().clone();
        editor::apply_mixed(&mut world, "Удалить блоки", Vec::new(), vec![(solid_id, None, owner)]).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(40).is_none(), "visual model must not be orphaned");
            assert!(ed.doc.solid(solid_id).is_none());
            assert!(ed.doc.head(ctrl_id).is_none());
        }
        // One Undo restores both
        assert!(editor::undo(&mut world, false).is_some());
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(40).is_some());
            assert!(ed.doc.solid(solid_id).is_some());
            assert!(ed.doc.head(ctrl_id).is_some());
        }
    }

    #[test]
    fn paired_duplication_and_copy_paste_preserve_unique_names_materials_and_atomicity() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let mut doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 31 0\"\n\t\"skin\" \"1\"\n\t\"uniformscale\" \"1.25\"\n\t\"rendermode\" \"5\"\n\t\"renderamt\" \"200\"\n\t\"rh_mat0\" \"door_wood>custom/oak\"\n}\n",
        );
        doc.track_net(true);
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 1).unwrap();
        let orig_ctrl = res["controller_id"].as_u64().unwrap();
        let orig_solid = res["solid_id"].as_u64().unwrap();
        let orig_name = world.resource::<Editor>().doc.head(orig_ctrl).unwrap().get("targetname").unwrap().to_string();

        // 1. Point-only duplicate path (simulating Action::Duplicate / kit::row)
        let (dup_id, mut dup_ent) = {
            let mut ed = world.resource_mut::<Editor>();
            let e = editor::clone_for_copy(ed.doc.get(40).unwrap());
            (ed.doc.alloc_id(), e)
        };
        dup_ent.set("origin", "80 0 0");
        editor::apply(&mut world, "Копия", vec![(dup_id, Some(dup_ent))]).unwrap();

        let dup_ctrl = controller_of(&world.resource::<Editor>().doc, dup_id).expect("duplicate must get its own controller");
        assert_ne!(dup_ctrl, orig_ctrl);
        let dup_solid = solid_of_model(&world.resource::<Editor>().doc, dup_id).expect("duplicate must get its own solid");
        assert_ne!(dup_solid, orig_solid);
        {
            let ed = world.resource::<Editor>();
            let ch = ed.doc.head(dup_ctrl).unwrap();
            let dup_name = ch.get("targetname").unwrap();
            assert!(!dup_name.eq_ignore_ascii_case(&orig_name), "duplicate must get a unique targetname");
            assert_eq!(ch.get(SIDE_KEY), Some("1"));
            let m = ed.doc.get(dup_id).unwrap();
            assert_eq!(m.get("parentname"), Some(dup_name));
            assert_eq!(m.get("rh_mat0"), Some("door_wood>custom/oak"));
            assert_eq!(m.get("renderamt"), Some("200"));
            assert_eq!(m.get("skin"), Some("1"));
            assert_eq!(m.get("modelscale"), Some("1.25"));
            // Original stays untouched
            assert_eq!(ed.doc.get(40).unwrap().get("parentname"), Some(orig_name.as_str()));
            // Grouped automatically
            assert!(world.resource::<crate::tools::Groups>().has_exact(&[dup_id, dup_solid]));
        }
        // Single Undo removes the entire duplicated pair
        assert!(editor::undo(&mut world, false).is_some());
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(dup_id).is_none());
            assert!(ed.doc.solid(dup_solid).is_none());
            assert!(ed.doc.head(dup_ctrl).is_none());
            assert!(!world.resource::<crate::tools::Groups>().has_exact(&[dup_id, dup_solid]));
        }

        // 2. Clipboard copy/paste starting from ONLY the model ID (expand_pair_members brings controller solid)
        let groups_snap: Vec<Vec<u64>> = world.resource::<crate::tools::Groups>().list.values().cloned().collect();
        let (piece, pasted_placed) = {
            let mut ed = world.resource_mut::<Editor>();
            let mut pts = vec![40u64];
            let mut sols = Vec::new();
            expand_pair_members(&ed.doc, &mut pts, &mut sols);
            assert_eq!(pts, vec![40]);
            assert_eq!(sols, vec![orig_solid]);
            let (piece, _, _) = crate::mapclip::piece_of(&ed.doc, &pts, &sols, &groups_snap).unwrap();
            let src = piece.doc(true).unwrap();
            let placed = crate::prefab::plan(&mut ed.doc, &src, &Rigid::translate([200.0, 40.0, 0.0]), 1, false);
            (piece, placed)
        };
        let paste_groups: Vec<Vec<u64>> = piece
            .meta
            .groups
            .iter()
            .filter_map(|g| {
                let now: Vec<u64> = g.iter().filter_map(|id| pasted_placed.ids.get(id).copied()).collect();
                (now.len() > 1).then_some(now)
            })
            .collect();
        let pasted_model = pasted_placed.new_points[0];
        let pasted_solid = pasted_placed.new_solids[0];
        editor::apply_mixed_groups(&mut world, "Вставка", pasted_placed.ents, pasted_placed.solids, paste_groups).unwrap();
        {
            let ed = world.resource::<Editor>();
            let pasted_ctrl = controller_of(&ed.doc, pasted_model).expect("pasted model must link to its controller");
            assert_ne!(pasted_ctrl, orig_ctrl);
            let pasted_name = ed.doc.head(pasted_ctrl).unwrap().get("targetname").unwrap().to_string();
            assert!(!pasted_name.eq_ignore_ascii_case(&orig_name));
            assert_eq!(ed.doc.get(pasted_model).unwrap().get("parentname"), Some(pasted_name.as_str()));
            assert_eq!(ed.doc.get(pasted_model).unwrap().get("rh_mat0"), Some("door_wood>custom/oak"));
            assert_eq!(solid_of_model(&ed.doc, pasted_model), Some(pasted_solid));
            assert!(world.resource::<crate::tools::Groups>().has_exact(&[pasted_model, pasted_solid]));
        }
    }

    #[test]
    fn unsupported_edits_refused_atomically_in_plain_russian() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 31 0\"\n}\n",
        );
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();
        let snap = world.resource::<Editor>().doc.render();

        // 1. Tilting visual model
        let mut tilted = world.resource::<Editor>().doc.get(40).unwrap().clone();
        tilted.set("angles", "18 31 0");
        assert!(editor::apply(&mut world, "Наклон", vec![(40, Some(tilted))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 2. Detaching parentname
        let mut detached = world.resource::<Editor>().doc.get(40).unwrap().clone();
        detached.remove("parentname");
        assert!(editor::apply(&mut world, "Отвязать", vec![(40, Some(detached))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 3. Changing visual class to prop_static
        let mut wrong_cls = world.resource::<Editor>().doc.get(40).unwrap().clone();
        wrong_cls.set("classname", "prop_static");
        assert!(editor::apply(&mut world, "Класс", vec![(40, Some(wrong_cls))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 4. Enabling solid on visual model
        let mut solid_on = world.resource::<Editor>().doc.get(40).unwrap().clone();
        solid_on.set("solid", "6");
        assert!(editor::apply(&mut world, "Твёрдость", vec![(40, Some(solid_on))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 5. Direct controller solid edit without visual model (hand-edit / re-texture)
        let (old_text, owner) = {
            let ed = world.resource::<Editor>();
            (ed.doc.solid(solid_id).unwrap().to_string(), ed.doc.solid_owner(solid_id).unwrap().clone())
        };
        let moved_alone = brushedit::transform(&old_text, &Rigid::translate([16.0, 0.0, 0.0]));
        assert!(editor::apply_mixed(&mut world, "Правка блока", Vec::new(), vec![(solid_id, Some(moved_alone), owner.clone())]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        let retextured = old_text.replace(NODRAW_MATERIAL, "BRICK/BRICKWALL001A");
        assert!(editor::apply_mixed(&mut world, "Материал", Vec::new(), vec![(solid_id, Some(retextured), owner)]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 6. Ungrouping the model-door pair
        assert!(crate::tools::group(&mut world, &[40, solid_id], true).is_err());
        assert!(world.resource::<crate::tools::Groups>().has_exact(&[40, solid_id]));

        // 7. Setting horizontal rotation axis or bogus origin directly on controller head
        let before_h = world.resource::<Editor>().doc.head(ctrl_id).unwrap();
        let mut bad_axis = before_h.clone();
        bad_axis.set("spawnflags", (mech::flags(&before_h) | SF_ROT_X).to_string());
        assert!(outputs::apply_heads(&mut world, "Ось", vec![(ctrl_id, bad_axis)], None).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        let mut bad_origin = before_h.clone();
        bad_origin.set("origin", "999 999 999");
        assert!(outputs::apply_heads(&mut world, "Петля", vec![(ctrl_id, bad_origin)], None).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);
    }

    #[test]
    fn refuses_duplicate_preexisting_case_insensitive_targetname_without_changes() {
        let info = synth_centered_door_info();
        let body = "entity\n{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"targetname\" \"leaf_610\"\n}\nentity\n{\n\t\"id\" \"11\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"80 0 0\"\n\t\"targetname\" \"LEAF_610\"\n}\n";
        let mut doc = doc_with(body);
        let mut untouched = doc_with(body);
        let before = doc.render();

        assert_eq!(offer(&doc, 10, Some(&info)), Offer::Refused(DUPLICATE_NAME_REFUSAL.to_string()));
        assert_eq!(build_plan(&mut doc, 10, &info, 0).unwrap_err(), DUPLICATE_NAME_REFUSAL);
        assert_eq!(doc.render(), before, "refused conversion must not mutate document");
        assert_eq!(doc.alloc_id(), untouched.alloc_id(), "refused conversion must not allocate IDs");

        // Unique preexisting targetname still converts and preserves exact name for incoming door signals.
        let mut unique_doc = doc_with(
            "entity\n{\n\t\"id\" \"10\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"targetname\" \"leaf_unique\"\n}\nentity\n{\n\t\"id\" \"12\"\n\t\"classname\" \"func_button\"\n\t\"origin\" \"32 0 48\"\n\tconnections\n\t{\n\t\t\"OnPressed\" \"leaf_unique,Toggle,,0,-1\"\n\t}\n}\n",
        );
        assert_eq!(offer(&unique_doc, 10, Some(&info)), Offer::CanConvert);
        let plan = build_plan(&mut unique_doc, 10, &info, 0).unwrap();
        apply_plan_to_doc(&mut unique_doc, 10, &plan);
        assert_eq!(unique_doc.head(plan.ctrl_id).unwrap().get("targetname"), Some("leaf_unique"));
        assert_eq!(unique_doc.get(10).unwrap().get("parentname"), Some("leaf_unique"));
        assert_eq!(unique_doc.get(10).unwrap().get(LEAF_KEY), Some("1"));
        assert_eq!(controller_of(&unique_doc, 10), Some(plan.ctrl_id));
        assert_eq!(model_of(&unique_doc, plan.ctrl_id), Some(10));
    }

    #[test]
    fn controller_rename_refuses_target_collision_and_allows_legitimate_unique_rename() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 0 0\"\n}\nentity\n{\n\t\"id\" \"50\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"120 0 0\"\n\t\"targetname\" \"other_prop\"\n}\nentity\n{\n\t\"id\" \"51\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"200 0 0\"\n\t\"targetname\" \"shared_name\"\n}\nentity\n{\n\t\"id\" \"52\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"260 0 0\"\n\t\"targetname\" \"shared_name\"\n}\n",
        );
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let orig_ctrl_name = world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("targetname").unwrap().to_string();

        // Shared ordinary targetnames elsewhere in the map remain supported.
        let mut moved_shared = world.resource::<Editor>().doc.get(51).unwrap().clone();
        moved_shared.set("origin", "208 0 0");
        editor::apply(&mut world, "Сдвиг обычной модели", vec![(51, Some(moved_shared))]).unwrap();

        let snap = world.resource::<Editor>().doc.render();

        // 1. Direct controller rename to an existing entity's name (case-insensitive) is refused atomically.
        let mut colliding_ctrl = world.resource::<Editor>().doc.head(ctrl_id).unwrap();
        colliding_ctrl.set("targetname", "OTHER_PROP");
        assert!(outputs::apply_heads(&mut world, "Имя", vec![(ctrl_id, colliding_ctrl)], None).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);
        assert_eq!(world.resource::<Editor>().doc.get(40).unwrap().get("parentname"), Some(orig_ctrl_name.as_str()));

        // 2. Duplicate emerging in the same transaction is refused before touching visual parent or head.
        let mut ctrl_dup = world.resource::<Editor>().doc.head(ctrl_id).unwrap();
        ctrl_dup.set("targetname", "brand_new_dup");
        let mut other_dup = world.resource::<Editor>().doc.head(50).unwrap();
        other_dup.set("targetname", "BRAND_NEW_DUP");
        assert!(outputs::apply_heads(&mut world, "Имена", vec![(ctrl_id, ctrl_dup), (50, other_dup)], None).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);
        assert_eq!(world.resource::<Editor>().doc.get(40).unwrap().get("parentname"), Some(orig_ctrl_name.as_str()));

        // 3. Renaming an ordinary entity onto an existing controller's targetname is refused.
        let mut steal_name = world.resource::<Editor>().doc.get(50).unwrap().clone();
        steal_name.set("targetname", orig_ctrl_name.to_ascii_uppercase());
        assert!(editor::apply(&mut world, "Имя модели", vec![(50, Some(steal_name))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);

        // 4. Legitimate unique rename succeeds and updates the primary visual prop's parentname.
        let mut unique_ctrl = world.resource::<Editor>().doc.head(ctrl_id).unwrap();
        unique_ctrl.set("targetname", "front_door_unique");
        outputs::apply_heads(&mut world, "Имя двери", vec![(ctrl_id, unique_ctrl)], None).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert_eq!(ed.doc.head(ctrl_id).unwrap().get("targetname"), Some("front_door_unique"));
            assert_eq!(ed.doc.get(40).unwrap().get("parentname"), Some("front_door_unique"));
            assert_eq!(ed.doc.get(40).unwrap().get(LEAF_KEY), Some("1"));
            assert_eq!(controller_of(&ed.doc, 40), Some(ctrl_id));
            assert_eq!(model_of(&ed.doc, ctrl_id), Some(40));
        }
    }

    #[test]
    fn secondary_light_and_model_attachments_are_not_pair_members_and_marker_removal_is_refused() {
        let model_path = "models/synth/centered_door.mdl";
        let info = synth_centered_door_info();
        let doc = doc_with(
            "entity\n{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/synth/centered_door.mdl\"\n\t\"origin\" \"0 0 0\"\n\t\"angles\" \"0 0 0\"\n}\n",
        );
        let mut world = test_world_with(doc, &[(model_path, info)]);
        let res = convert(&mut world, 40, 0).unwrap();
        let ctrl_id = res["controller_id"].as_u64().unwrap();
        let solid_id = res["solid_id"].as_u64().unwrap();
        let ctrl_name = world.resource::<Editor>().doc.head(ctrl_id).unwrap().get("targetname").unwrap().to_string();

        // Attach an ordinary light and an ordinary secondary prop_dynamic (unmarked) to the door controller.
        let light_ent = Ent {
            kv: vec![
                ("id".into(), "60".into()),
                ("classname".into(), "light".into()),
                ("origin".into(), "0 0 64".into()),
                ("parentname".into(), ctrl_name.clone()),
            ],
            subs: String::new(),
        };
        let extra_prop = Ent {
            kv: vec![
                ("id".into(), "61".into()),
                ("classname".into(), "prop_dynamic".into()),
                ("model".into(), model_path.into()),
                ("origin".into(), "0 12 48".into()),
                ("solid".into(), "0".into()),
                ("parentname".into(), ctrl_name),
            ],
            subs: String::new(),
        };
        editor::apply(&mut world, "Дети двери", vec![(60, Some(light_ent)), (61, Some(extra_prop))]).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert_eq!(controller_of(&ed.doc, 40), Some(ctrl_id));
            assert_eq!(model_of(&ed.doc, ctrl_id), Some(40));
            assert_eq!(controller_of(&ed.doc, 60), None);
            assert_eq!(is_pair_member(&ed.doc, 60), None);
            assert_eq!(controller_of(&ed.doc, 61), None);
            assert_eq!(is_pair_member(&ed.doc, 61), None);
            let mut pts = vec![60u64, 61u64];
            let mut sols = Vec::new();
            expand_pair_members(&ed.doc, &mut pts, &mut sols);
            assert!(sols.is_empty(), "ordinary attachments must not pull in controller solid");
            assert_eq!(ed.doc.solids().count(), 1, "ordinary secondary prop must not mint a new controller");
        }

        // Deleting secondary attachments must not delete the door controller or primary visual leaf.
        editor::apply(&mut world, "Удалить детей", vec![(60, None), (61, None)]).unwrap();
        {
            let ed = world.resource::<Editor>();
            assert!(ed.doc.get(60).is_none());
            assert!(ed.doc.get(61).is_none());
            assert!(ed.doc.get(40).is_some());
            assert!(ed.doc.solid(solid_id).is_some());
            assert!(ed.doc.head(ctrl_id).is_some());
            assert_eq!(controller_of(&ed.doc, 40), Some(ctrl_id));
        }

        // Removing the explicit role marker from the live primary visual leaf is refused atomically.
        let snap = world.resource::<Editor>().doc.render();
        let mut unmarked = world.resource::<Editor>().doc.get(40).unwrap().clone();
        unmarked.remove(LEAF_KEY);
        assert!(editor::apply(&mut world, "Убрать метку", vec![(40, Some(unmarked))]).is_err());
        assert_eq!(world.resource::<Editor>().doc.render(), snap);
        assert_eq!(controller_of(&world.resource::<Editor>().doc, 40), Some(ctrl_id));
    }
}
