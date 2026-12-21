//! Editing helpers beyond one-entity edits: scatter and eraser strokes, random turn and size, standing
//! on the ground's slope, selecting by model or radius, groups, copy and paste, measuring, scale figures.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::{self, ActionResult};
use crate::doc::{Ent, fmt_num, fmt_vec3};
use crate::editor::{self, Editor, Ents, Selection, ViewState};
use crate::layers::Layer;
use crate::scene::{self, angles_to_quat, quat_to_angles, to_bevy32, to_source};

/// Source units per metre (1 unit = 1.905 cm).
pub const UNITS_PER_M: f32 = 52.4934;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// 0..1
    pub fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    pub fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

pub fn seed_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

// ------------------------------------------------------------------------------------------ strokes

/// Entities made by the scatter stroke that is going on, so its own items keep the item spacing
/// rather than the spacing from props that were there before.
#[derive(Resource, Default)]
pub struct StrokeState {
    pub id: u64,
    pub created: HashSet<u64>,
}

fn stroke_begin(world: &mut World, stroke: Option<u64>) {
    let mut st = world.resource_mut::<StrokeState>();
    if stroke != Some(st.id) || stroke.is_none() {
        st.id = stroke.unwrap_or(0);
        st.created.clear();
    }
}

pub struct ScatterArgs {
    pub models: Vec<String>,
    pub centers: Vec<[f32; 3]>,
    pub radius: f32,
    /// Items per 100 x 100 units.
    pub density: f32,
    pub random_yaw: bool,
    pub scale: [f32; 2],
    pub tilt: bool,
    pub min_dist: f32,
    pub min_dist_props: f32,
    pub max_slope: f32,
    pub seed: Option<u64>,
    pub stroke: Option<u64>,
}

struct Near {
    pos: Vec3,
    own: bool,
}

/// Props whose origin is within `r` of `c` (Bevy space, horizontal distance).
fn props_near(world: &World, c: Vec3, r: f32) -> Vec<(u64, Vec3)> {
    let ents = world.resource::<Ents>();
    ents.pick
        .iter()
        .filter(|(_, p)| p.model.is_some())
        .filter_map(|(id, p)| {
            let o = p.world_from_local.w_axis.truncate();
            let d = Vec2::new(o.x - c.x, o.z - c.z).length();
            (d <= r && (o.y - c.y).abs() < r + 1024.0).then_some((*id, o))
        })
        .collect()
}

pub fn scatter(world: &mut World, a: ScatterArgs) -> ActionResult {
    if a.models.is_empty() {
        return Err("no models to scatter".into());
    }
    if !(a.radius > 1.0 && a.radius <= 8192.0) {
        return Err("radius must be 1..8192".into());
    }
    if !(a.density > 0.0 && a.density <= 50.0) {
        return Err("density must be above 0 and at most 50 per 100x100 units".into());
    }
    let (smin, smax) = (a.scale[0].min(a.scale[1]).clamp(0.05, 20.0), a.scale[0].max(a.scale[1]).clamp(0.05, 20.0));
    let mut kinds = Vec::new();
    for m in &a.models {
        let m = crate::vfs::normalize(m);
        let cls = actions::prop_class(world, &m, None)?;
        let info = editor::model_info(world, &m).ok_or_else(|| format!("{m}: not found"))?;
        kinds.push((m, cls, info));
    }
    stroke_begin(world, a.stroke);
    let mut rng = Rng::new(a.seed.unwrap_or_else(seed_now));
    let bvh = world.resource::<Editor>().world_bvh.clone();
    let water = world.resource::<Editor>().water_bvh.clone();
    let max_cos = a.max_slope.clamp(0.0, 89.0).to_radians().cos();
    let mut states = Vec::new();
    let mut rejected = (0usize, 0usize, 0usize, 0usize);
    for c in &a.centers {
        let cb = Vec3::from_array(to_bevy32(*c));
        let reach = a.min_dist.max(a.min_dist_props);
        let created = world.resource::<StrokeState>().created.clone();
        let mut near: Vec<Near> = props_near(world, cb, a.radius + reach).into_iter().map(|(id, pos)| Near { pos, own: created.contains(&id) }).collect();
        let area = std::f32::consts::PI * a.radius * a.radius;
        let want = a.density * area / 10000.0;
        let mut count = want.floor() as usize;
        if rng.f() < want.fract() {
            count += 1;
        }
        let mut placed = 0;
        let mut tries = 0;
        // the ray starts high enough for slopes of about 40 degrees across the brush, low enough to stay under a roof
        let lift = a.radius.min(512.0) * 0.85 + 48.0;
        while placed < count && tries < count * 6 + 4 {
            tries += 1;
            let r = a.radius * rng.f().sqrt();
            let t = rng.f() * std::f32::consts::TAU;
            let x = cb.x + r * t.cos();
            let z = cb.z + r * t.sin();
            let Some(h) = bvh.ray(Vec3::new(x, cb.y + lift, z), Vec3::NEG_Y, lift * 2.0 + 512.0) else {
                rejected.0 += 1;
                continue;
            };
            // ground under water is the riverbed, not a place for a bush
            if water.ray(Vec3::new(x, cb.y + lift, z), Vec3::NEG_Y, h.t + 1.0).is_some() {
                rejected.3 += 1;
                continue;
            }
            let p = Vec3::new(x, cb.y + lift - h.t, z);
            let n = if h.normal.y < 0.0 { -h.normal } else { h.normal };
            if n.y < max_cos {
                rejected.1 += 1;
                continue;
            }
            let ok = near.iter().all(|o| {
                let d = Vec2::new(o.pos.x - p.x, o.pos.z - p.z).length();
                d >= if o.own { a.min_dist } else { a.min_dist_props }
            });
            if !ok {
                rejected.2 += 1;
                continue;
            }
            let (m, cls, info) = &kinds[(rng.next() % kinds.len() as u64) as usize];
            let yaw = if a.random_yaw { rng.range(0.0, 360.0) } else { 0.0 };
            let s = if (smax - smin).abs() < 1e-4 { smin } else { rng.range(smin, smax) };
            let turn = angles_to_quat(0.0, yaw, 0.0);
            let rot = if a.tilt { Quat::from_rotation_arc(Vec3::Y, n) * turn } else { turn };
            let up = rot * Vec3::Y;
            let origin = p + up * (info.rest_lift - info.min.y * s);
            let ang = quat_to_angles(rot);
            let mut e = editor::new_prop(cls, m, to_source(origin), [r2(ang[0]), r2(ang[1]), r2(ang[2])], 0);
            if (s - 1.0).abs() > 1e-3 {
                let k = editor::scale_key(&e);
                e.set(k, fmt_num(s));
            }
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            states.push((id, Some(e)));
            near.push(Near { pos: p, own: true });
            placed += 1;
        }
    }
    let ids: Vec<u64> = states.iter().map(|s| s.0).collect();
    let r = editor::apply_stroke(world, "Рассыпать", states, a.stroke)?;
    world.resource_mut::<StrokeState>().created.extend(ids.iter().copied());
    Ok(json!({"placed": r.len(), "ids": ids, "rejected": {"no_ground": rejected.0, "too_steep": rejected.1, "too_close": rejected.2, "water": rejected.3}}))
}

fn r2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

/// Props of the given layers within `radius` (horizontally) of each centre; hidden ones stay.
pub fn erase(world: &mut World, centers: &[[f32; 3]], radius: f32, layers: &HashSet<Layer>, stroke: Option<u64>) -> ActionResult {
    if !(radius > 1.0 && radius <= 8192.0) {
        return Err("radius must be 1..8192".into());
    }
    let mut gone: Vec<u64> = Vec::new();
    {
        let ents = world.resource::<Ents>();
        let view = world.resource::<ViewState>();
        for c in centers {
            let cb = Vec3::from_array(to_bevy32(*c));
            for (id, p) in &ents.pick {
                if p.model.is_none() || view.hidden.contains(id) || view.culled.contains(id) {
                    continue;
                }
                let l = ents.layer.get(id).copied().unwrap_or(Layer::Other);
                if !layers.contains(&l) {
                    continue;
                }
                let o = p.world_from_local.w_axis.truncate();
                if Vec2::new(o.x - cb.x, o.z - cb.z).length() <= radius && (o.y - cb.y).abs() <= radius + 256.0 {
                    gone.push(*id);
                }
            }
        }
    }
    gone.sort_unstable();
    gone.dedup();
    if gone.is_empty() {
        return Err("под кистью нет вещей отмеченных видов — виды выбираются в панели кисти справа".into());
    }
    let states = gone.iter().map(|id| (*id, None)).collect();
    let r = editor::apply_stroke(world, "Стереть", states, stroke)?;
    Ok(json!({"removed": r.len(), "ids": r}))
}

// ------------------------------------------------------------------------------------------ selection helpers

pub fn randomize(world: &mut World, ids: &[u64], yaw: f32, tilt: f32, scale: Option<[f32; 2]>, seed: Option<u64>) -> ActionResult {
    let mut rng = Rng::new(seed.unwrap_or_else(seed_now));
    let mut states = Vec::new();
    for id in ids {
        let mut e = actions::get_ent(world, *id);
        // only what was asked for changes: «random size» alone leaves the angles as written
        if yaw > 0.0 || tilt > 0.0 {
            let a = e.vec3("angles").unwrap_or([0.0; 3]);
            let n = [
                if tilt > 0.0 { (a[0] + rng.range(-tilt, tilt)).clamp(-89.0, 89.0) } else { a[0] },
                if yaw > 0.0 { (a[1] + rng.range(-yaw, yaw)).rem_euclid(360.0) } else { a[1] },
                if tilt > 0.0 { (a[2] + rng.range(-tilt, tilt)).clamp(-89.0, 89.0) } else { a[2] },
            ];
            e.set("angles", fmt_vec3([r2(n[0]), r2(n[1]), r2(n[2])]));
        }
        if let Some(s) = scale {
            if scene::prop_model(&e).is_some() {
                let (lo, hi) = (s[0].min(s[1]).clamp(0.05, 20.0), s[0].max(s[1]).clamp(0.05, 20.0));
                let k = editor::scale_key(&e);
                e.set(k, fmt_num(r2(rng.range(lo, hi))));
            }
        }
        states.push((*id, Some(e)));
    }
    actions::edited(world, "Случайный поворот и размер", states)
}

/// Turns each entity so its up follows the slope under it and sets it down on it; the yaw stays.
pub fn align_to_ground(world: &mut World, ids: &[u64]) -> ActionResult {
    let skip: HashSet<u64> = ids.iter().copied().collect();
    let mut states = Vec::new();
    let mut missed = Vec::new();
    for id in ids {
        let Some(p) = world.resource::<Ents>().pick.get(id).cloned() else { continue };
        let e = actions::get_ent(world, *id);
        let tf = editor::ent_transform(&e);
        let Some(g) = crate::ground::surface_at(world, tf.translation.x, tf.translation.z, p.lo.y + crate::ground::lift_for(p.hi.y - p.lo.y), (p.hi.y - p.lo.y).max(64.0), &skip) else {
            missed.push(*id);
            continue;
        };
        let n = g.normal;
        let ground = Vec3::new(tf.translation.x, g.y, tf.translation.z);
        let a = e.vec3("angles").unwrap_or([0.0; 3]);
        let rot = Quat::from_rotation_arc(Vec3::Y, n) * angles_to_quat(0.0, a[1], 0.0);
        let up = rot * Vec3::Y;
        let origin = ground + up * (crate::ground::lift_of(world, *id) - p.local_min.y * tf.scale.x);
        let mut e2 = e.clone();
        let ang = quat_to_angles(rot);
        e2.set("origin", fmt_vec3(to_source(origin)));
        e2.set("angles", fmt_vec3([r2(ang[0]), r2(ang[1]), r2(ang[2])]));
        states.push((*id, Some(e2)));
    }
    let mut r = actions::edited(world, "По склону", states)?;
    if !missed.is_empty() {
        r["no_ground_below"] = json!(missed);
    }
    Ok(r)
}

/// Visible point entities chosen by the model of the selection and/or a radius.
pub fn select_like(world: &mut World, same_model: bool, radius: Option<f32>, center: Option<[f32; 3]>, layers: Option<HashSet<Layer>>) -> Result<Vec<u64>, String> {
    let sel: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    let ents = world.resource::<Ents>();
    let view = world.resource::<ViewState>();
    let models: HashSet<String> = sel.iter().filter_map(|id| ents.pick.get(id).and_then(|p| p.model.clone())).collect();
    if same_model && models.is_empty() {
        return Err("select a prop first: its model is what is looked for".into());
    }
    let c = match center {
        Some(c) => Some(Vec3::from_array(to_bevy32(c))),
        None if radius.is_some() => {
            let pts: Vec<Vec3> = sel.iter().filter_map(|id| ents.pick.get(id)).map(|p| p.world_from_local.w_axis.truncate()).collect();
            if pts.is_empty() {
                return Err("give a centre or select something to measure the radius from".into());
            }
            Some(pts.iter().copied().sum::<Vec3>() / pts.len() as f32)
        }
        None => None,
    };
    let mut out = Vec::new();
    for (id, p) in &ents.pick {
        if view.hidden.contains(id) || view.culled.contains(id) {
            continue;
        }
        if same_model && !p.model.as_ref().map(|m| models.contains(m)).unwrap_or(false) {
            continue;
        }
        if let Some(ls) = &layers {
            if !ls.contains(&ents.layer.get(id).copied().unwrap_or(Layer::Other)) {
                continue;
            }
        }
        if let (Some(r), Some(c)) = (radius, c) {
            if p.world_from_local.w_axis.truncate().distance(c) > r {
                continue;
            }
        }
        out.push(*id);
    }
    out.sort_unstable();
    Ok(out)
}

// ------------------------------------------------------------------------------------------ groups

/// Entities that move together; kept beside the map, by entity id with its model to notice
/// when an id now names something else.
#[derive(Resource, Default)]
pub struct Groups {
    pub list: BTreeMap<u32, Vec<u64>>,
    pub of: HashMap<u64, u32>,
    pub file: Option<PathBuf>,
}

fn sig(e: &Ent) -> String {
    format!("{}|{}", e.class().to_ascii_lowercase(), e.get("model").unwrap_or("").to_ascii_lowercase())
}

fn solid_sig(doc: &crate::doc::Doc, id: u64) -> Option<String> {
    let o = doc.solid_owner(id)?;
    let cls = doc
        .owner_kv(o)
        .and_then(|kv| kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.to_ascii_lowercase()))
        .unwrap_or_else(|| "worldspawn".into());
    Some(format!("solid|{cls}"))
}

/// Stable member signature for `.wfgroups.json`: point entities keep `class|model`, solids use `solid|owner_class`.
/// Brush entities themselves are never stored separately from their solids.
pub fn member_sig(doc: &crate::doc::Doc, id: u64) -> Option<String> {
    if doc.is_point(id) {
        doc.get(id).map(sig)
    } else if doc.solid(id).is_some() {
        solid_sig(doc, id)
    } else {
        None
    }
}

/// Splits member ids into point entities and solids, keeping only live members of `doc`.
pub fn split_members(doc: &crate::doc::Doc, ids: &[u64]) -> (Vec<u64>, Vec<u64>) {
    let mut points = Vec::new();
    let mut solids = Vec::new();
    for &id in ids {
        if doc.is_point(id) {
            points.push(id);
        } else if doc.solid(id).is_some() {
            solids.push(id);
        }
    }
    (points, solids)
}

/// Parses `.wfgroups.json` against `doc`, keeping only groups with at least two matching live members.
pub fn parse_groups(text: &str, doc: &crate::doc::Doc) -> BTreeMap<u32, Vec<u64>> {
    let mut list = BTreeMap::new();
    let Ok(v) = serde_json::from_str::<Value>(text) else { return list };
    let mut n = 1;
    for grp in v["groups"].as_array().cloned().unwrap_or_default() {
        let mut ids: Vec<u64> = grp
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|m| {
                let id = m[0].as_u64()?;
                let want = member_sig(doc, id)?;
                (m[1].as_str() == Some(want.as_str())).then_some(id)
            })
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() > 1 {
            list.insert(n, ids);
            n += 1;
        }
    }
    list
}

impl Groups {
    fn reindex(&mut self) {
        self.of.clear();
        for (g, ids) in &self.list {
            for id in ids {
                self.of.insert(*id, *g);
            }
        }
    }

    pub fn from_aside(text: Option<&str>, doc: &crate::doc::Doc) -> Self {
        let mut g = Groups::default();
        if let Some(t) = text {
            g.list = parse_groups(t, doc);
            g.reindex();
        }
        g
    }

    pub fn has_exact(&self, members: &[u64]) -> bool {
        let mut want = members.to_vec();
        want.sort_unstable();
        want.dedup();
        if want.len() < 2 {
            return false;
        }
        let Some(k) = self.of.get(&want[0]) else { return false };
        self.list.get(k) == Some(&want)
    }

    pub fn has_any_member(&self, members: &[u64]) -> bool {
        members.iter().any(|id| self.of.contains_key(id))
    }

    /// Adds one or more groups whose members are live in `doc`, detaching those members from any prior
    /// group while leaving unrelated groups intact. Returns the canonical member lists present afterwards.
    pub fn add_groups(&mut self, doc: &crate::doc::Doc, groups: &[Vec<u64>]) -> Vec<Vec<u64>> {
        let mut keys = Vec::new();
        for ids in groups {
            let mut uniq: Vec<u64> = ids.iter().copied().filter(|id| member_sig(doc, *id).is_some()).collect();
            uniq.sort_unstable();
            uniq.dedup();
            if uniq.len() < 2 {
                continue;
            }
            for id in &uniq {
                if let Some(k) = self.of.get(id).copied() {
                    if let Some(v) = self.list.get_mut(&k) {
                        v.retain(|x| x != id);
                        if v.len() < 2 {
                            self.list.remove(&k);
                        }
                    }
                }
            }
            let k = self.list.keys().next_back().copied().unwrap_or(0) + 1;
            self.list.insert(k, uniq);
            self.reindex();
            keys.push(k);
        }
        keys.into_iter().filter_map(|k| self.list.get(&k).cloned()).collect()
    }

    /// Removes groups created by a step while keeping all unrelated groups intact.
    /// If a group was locally edited afterwards, only its original members are detached.
    pub fn remove_groups(&mut self, groups: &[Vec<u64>]) -> bool {
        let mut changed = false;
        for ids in groups {
            let mut want = ids.clone();
            want.sort_unstable();
            want.dedup();
            if want.is_empty() {
                continue;
            }
            if want.len() >= 2 {
                if let Some(k) = self.of.get(&want[0]).copied() {
                    if self.list.get(&k) == Some(&want) {
                        self.list.remove(&k);
                        self.reindex();
                        changed = true;
                        continue;
                    }
                }
            }
            let mut touched = false;
            for id in &want {
                if let Some(k) = self.of.get(id).copied() {
                    if let Some(v) = self.list.get_mut(&k) {
                        v.retain(|x| x != id);
                        if v.len() < 2 {
                            self.list.remove(&k);
                        }
                        touched = true;
                    }
                }
            }
            if touched {
                self.reindex();
                changed = true;
            }
        }
        changed
    }

    pub fn expand(&self, ids: &[u64]) -> Vec<u64> {
        let mut out: Vec<u64> = ids.to_vec();
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            if let Some(g) = self.of.get(id).filter(|g| seen.insert(**g)) {
                out.extend(self.list[g].iter().copied());
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn text(&self, doc: &crate::doc::Doc) -> String {
        self.named_text(doc, &[], true)
    }

    fn named_text(&self, doc: &crate::doc::Doc, changes: &[crate::assist_edit::Rename], redo: bool) -> String {
        let groups: Vec<Value> = self
            .list
            .values()
            .map(|ids| json!(ids.iter().filter_map(|id| member_sig(doc, *id).map(|s| json!([id, s]))).collect::<Vec<_>>()))
            .collect();
        let mut v = json!({"groups": groups});
        crate::assist_edit::write_names(&mut v, self, doc, changes, redo);
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub fn save(&self, doc: &crate::doc::Doc) -> Result<(), String> {
        let Some(f) = &self.file else { return Ok(()) };
        crate::settings::write_atomic(f, &self.text(doc))
    }
}

pub fn groups_file(doc_path: &std::path::Path) -> PathBuf {
    crate::doc::groups_file(doc_path)
}

/// Writes `g` to its sidecar file and updates `doc`'s `groups` aside so memory, sidecar, and
/// shared-editing wire state move together.
pub fn persist_groups(g: &Groups, doc: &mut crate::doc::Doc) -> Result<(), String> {
    persist_named(g, doc, &[], true)
}

pub(crate) fn persist_named(g: &Groups, doc: &mut crate::doc::Doc, changes: &[crate::assist_edit::Rename], redo: bool) -> Result<(), String> {
    let key = crate::doc::NetKey::Aside(crate::collab::server::GROUPS.to_string());
    let revert_to_none = g.list.is_empty() && matches!(doc.net_before_of(&key), Some(crate::doc::NetState::Aside(None)));
    if revert_to_none {
        if let Some(f) = &g.file {
            std::fs::remove_file(f)
                .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
                .map_err(|e| not_written(&e))?;
        }
        doc.set_aside(crate::collab::server::GROUPS, None);
    } else {
        let text = g.named_text(doc, changes, redo);
        if let Some(f) = &g.file {
            crate::settings::write_atomic(f, &text).map_err(|e| not_written(&e))?;
        }
        doc.set_aside(crate::collab::server::GROUPS, Some(text));
    }
    Ok(())
}

/// The full reason, with the file's path, goes to the log; the message itself names no path, since it may be
/// read out to the assistant.
fn not_written(e: &dyn std::fmt::Display) -> String {
    crate::wlog!("группы не записаны: {e}");
    "группы не записаны: файл групп недоступен для записи".into()
}

/// Brings in-memory `Groups` and the sidecar file in line with `Editor::doc`'s `groups` aside.
pub fn sync_groups_from_doc(world: &mut World) -> Result<(), String> {
    let (file, text, list) = {
        let ed = world.resource::<Editor>();
        let file = groups_file(&ed.doc.path);
        let text = ed.doc.aside(crate::collab::server::GROUPS).map(str::to_string);
        let list = text.as_deref().map(|t| parse_groups(t, &ed.doc)).unwrap_or_default();
        (file, text, list)
    };
    let mut g = Groups { file: Some(file.clone()), list, ..Default::default() };
    g.reindex();
    world.insert_resource(g);
    match text {
        Some(t) => crate::settings::write_atomic(&file, &t).map_err(|e| not_written(&e)),
        None => std::fs::remove_file(&file)
            .or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
            .map_err(|e| not_written(&e)),
    }
}

/// Groups of this file whose members still exist as the same thing.
pub fn load_groups(world: &mut World) {
    let (file, text, list) = {
        let ed = world.resource::<Editor>();
        let file = groups_file(&ed.doc.path);
        let text = std::fs::read_to_string(&file).ok();
        let list = text.as_deref().map(|t| parse_groups(t, &ed.doc)).unwrap_or_default();
        (file, text, list)
    };
    if let Some(t) = text {
        let mut ed = world.resource_mut::<Editor>();
        if !ed.doc.is_net_tracked() && ed.doc.aside(crate::collab::server::GROUPS).is_none() {
            let _ = ed.doc.apply_net(
                &crate::doc::NetKey::Aside(crate::collab::server::GROUPS.into()),
                &crate::doc::NetState::Aside(Some(t)),
            );
        }
    }
    let mut g = Groups { file: Some(file), list, ..Default::default() };
    g.reindex();
    world.insert_resource(g);
}

pub fn group(world: &mut World, ids: &[u64], ungroup: bool) -> ActionResult {
    let mut uniq: Vec<u64> = {
        let doc = &world.resource::<Editor>().doc;
        ids.iter().copied().filter(|id| member_sig(doc, *id).is_some()).collect()
    };
    if !ungroup {
        let doc = &world.resource::<Editor>().doc;
        for id in uniq.clone() {
            if let Some((mid, _, sid)) = crate::modeldoor::is_pair_member(doc, id) {
                uniq.push(mid);
                uniq.push(sid);
            }
        }
    }
    uniq.sort_unstable();
    uniq.dedup();
    if !ungroup && uniq.len() < 2 {
        return Err("a group needs at least two entities".into());
    }
    let mut g = world.remove_resource::<Groups>().unwrap_or_default();
    if ungroup {
        let blocked = {
            let doc = &world.resource::<Editor>().doc;
            let keys: BTreeSet<u32> = uniq.iter().filter_map(|id| g.of.get(id).copied()).collect();
            keys.iter().filter_map(|k| g.list.get(k)).any(|members| crate::modeldoor::is_pair_group(doc, members))
        };
        if blocked {
            world.insert_resource(g);
            return Err(crate::modeldoor::UNGROUP_REFUSAL.into());
        }
    }
    let before = (g.list.clone(), g.of.clone());
    for id in &uniq {
        if let Some(k) = g.of.get(id).copied() {
            if let Some(v) = g.list.get_mut(&k) {
                v.retain(|x| x != id);
                if v.len() < 2 {
                    g.list.remove(&k);
                }
            }
        }
    }
    let mut made = None;
    if !ungroup {
        let k = g.list.keys().next_back().copied().unwrap_or(0) + 1;
        g.list.insert(k, uniq);
        made = Some(k);
    }
    g.reindex();
    let res = {
        let mut ed = world.resource_mut::<Editor>();
        persist_groups(&g, &mut ed.doc)
    };
    if let Err(e) = res {
        (g.list, g.of) = before;
        world.insert_resource(g);
        return Err(e);
    }
    let n = g.list.len();
    world.insert_resource(g);
    Ok(json!({"group": made, "groups": n}))
}

// ------------------------------------------------------------------------------------------ copy / paste

pub use crate::mapclip::Clip;

// ------------------------------------------------------------------------------------------ measure, figures

pub fn measure(a: [f32; 3], b: [f32; 3]) -> Value {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let flat = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let m = |u: f32| (u / UNITS_PER_M * 100.0).round() / 100.0;
    json!({
        "a": a, "b": b,
        "distance": (len * 10.0).round() / 10.0, "distance_m": m(len),
        "horizontal": (flat * 10.0).round() / 10.0, "horizontal_m": m(flat),
        "height": (d[2] * 10.0).round() / 10.0, "height_m": m(d[2]),
    })
}

/// Player-size figures (72 units, the standing hull) dropped on the map to judge scale; not saved.
#[derive(Resource, Default)]
pub struct Figures(pub Vec<Vec3>);

pub fn draw_figure(g: &mut Gizmos, feet: Vec3) {
    let c = Color::srgb(0.35, 0.85, 1.0);
    let h = 72.0;
    let hull = Transform::from_translation(feet + Vec3::Y * h * 0.5).with_scale(Vec3::new(32.0, h, 32.0));
    g.cube(hull, c.with_alpha(0.5));
    let head = feet + Vec3::Y * 66.0;
    g.sphere(Isometry3d::from_translation(head), 5.0, c);
    let neck = feet + Vec3::Y * 60.0;
    let hip = feet + Vec3::Y * 36.0;
    g.line(neck, hip, c);
    g.line(feet + Vec3::new(-5.0, 0.0, 0.0), hip, c);
    g.line(feet + Vec3::new(5.0, 0.0, 0.0), hip, c);
    g.line(neck - Vec3::Y * 4.0, neck + Vec3::new(-14.0, -22.0, 0.0), c);
    g.line(neck - Vec3::Y * 4.0, neck + Vec3::new(14.0, -22.0, 0.0), c);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Doc;

    #[test]
    fn group_write_error_names_no_path() {
        let dir = std::env::temp_dir().join(format!("rh_groups_err_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("taken")).unwrap();
        let mut doc = sample_doc();
        let mut g = Groups { file: Some(dir.join("taken")), ..Default::default() };
        g.list.insert(1, vec![40, 41]);
        g.reindex();
        let e = persist_groups(&g, &mut doc).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!e.contains(&*dir.to_string_lossy()) && !e.contains("rh_groups_err") && !e.contains(":\\"), "{e}");
    }

    fn sample_doc() -> Doc {
        let solid = |id: u64, z0: i32, z1: i32| {
            format!(
                "\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(0 64 {z1}) (64 64 {z1}) (64 0 {z1})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(0 0 {z0}) (64 0 {z0}) (64 64 {z0})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(0 64 {z1}) (0 0 {z1}) (0 0 {z0})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(64 64 {z0}) (64 0 {z0}) (64 0 {z1})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[0 1 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(64 64 {z1}) (0 64 {z1}) (0 64 {z0})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(64 0 {z0}) (0 0 {z0}) (0 0 {z1})\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 0 -1 0] 0.25\"\n\t\t}}\n\t}}\n",
                id + 1, id + 2, id + 3, id + 4, id + 5, id + 6
            )
        };
        let vmf = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\nentity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n{}}}\nentity\n{{\n\t\"id\" \"40\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/crate.mdl\"\n\t\"origin\" \"32 32 160\"\n}}\nentity\n{{\n\t\"id\" \"41\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/barrel.mdl\"\n\t\"origin\" \"96 32 160\"\n}}\n",
            solid(2, -16, 0),
            solid(21, 0, 64),
        );
        Doc::from_text(PathBuf::from("mixed_groups.vmf"), vmf).unwrap()
    }

    #[test]
    fn mixed_group_roundtrips_and_never_accepts_brush_entity_id() {
        let doc = sample_doc();
        assert_eq!(member_sig(&doc, 40).as_deref(), Some("prop_static|models/crate.mdl"));
        assert_eq!(member_sig(&doc, 21).as_deref(), Some("solid|func_detail"));
        assert_eq!(member_sig(&doc, 2).as_deref(), Some("solid|worldspawn"));
        // brush entity id 20 owns solid 21 and must never be stored alongside its solid
        assert_eq!(member_sig(&doc, 20), None);

        let mut g = Groups::default();
        g.list.insert(1, vec![21, 40]);
        g.list.insert(2, vec![40, 41]);
        g.reindex();
        let saved = g.text(&doc);
        let loaded = parse_groups(&saved, &doc);
        assert_eq!(loaded.get(&1), Some(&vec![21, 40]));
        assert_eq!(loaded.get(&2), Some(&vec![40, 41]));

        let (pts, sols) = split_members(&doc, &[20, 21, 40]);
        assert_eq!(pts, vec![40]);
        assert_eq!(sols, vec![21]);
    }

    /// Hundreds of blocks of one brush entity: the model-door look at every member read that entity's whole text
    /// once per member and per group member, and an ungroup of 650 blocks took 15 s.
    #[test]
    fn ungroup_of_hundreds_of_blocks_is_quick() {
        let n = 700u64;
        let cube = |id: u64, x: u64| {
            let (x0, x1) = (x * 64, x * 64 + 64);
            let side = |s: u64, p: String| format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{s}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"DEV/A\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n");
            let planes = [
                format!("({x0} 64 64) ({x1} 64 64) ({x1} 0 64)"),
                format!("({x0} 0 0) ({x1} 0 0) ({x1} 64 0)"),
                format!("({x0} 64 64) ({x0} 0 64) ({x0} 0 0)"),
                format!("({x1} 64 0) ({x1} 0 0) ({x1} 0 64)"),
                format!("({x1} 64 64) ({x0} 64 64) ({x0} 64 0)"),
                format!("({x1} 0 0) ({x0} 0 0) ({x0} 0 64)"),
            ];
            let sides: String = planes.into_iter().enumerate().map(|(k, p)| side(id * 10 + k as u64, p)).collect();
            format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n{sides}\t}}\n")
        };
        let solids: String = (0..n).map(|i| cube(100_000 + i, i)).collect();
        let vmf = format!("versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\nentity\n{{\n\t\"id\" \"20\"\n\t\"classname\" \"func_detail\"\n{solids}}}\n");
        let doc = Doc::from_text(PathBuf::from("many_blocks.vmf"), vmf).unwrap();
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor { doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0, touched: Default::default(), found: Default::default() });
        w.init_resource::<Groups>();
        let ids: Vec<u64> = (0..n).map(|i| 100_000 + i).collect();
        group(&mut w, &ids, false).unwrap();
        assert!(w.resource::<Groups>().has_exact(&ids));
        let t = std::time::Instant::now();
        group(&mut w, &ids, true).unwrap();
        let ms = t.elapsed().as_millis();
        assert!(w.resource::<Groups>().list.is_empty());
        assert!(ms < 2000, "ungroup of {n} blocks took {ms} ms");
    }
}
