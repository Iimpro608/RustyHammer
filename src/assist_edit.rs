//! Explicit assistant edits. Plan against one revision, then publish all changes together.

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::actions::ActionResult;
use crate::assets::Lib;
use crate::doc::{Doc, Ent, IdPreview, SolidOwner};
use crate::{assist, assist_scene, brushedit, brushes, cutout, editor, faces, scene, tools::Groups};
use assist_scene::V3;
use editor::Editor;

const MAX: usize = 400;
type Face = [u64; 2];
type Solid = (u64, Option<String>, SolidOwner);

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    model: String,
    pos: [f32; 3],
    #[serde(default)]
    angles: [f32; 3],
    #[serde(default)]
    skin: usize,
    class: Option<String>,
    snap: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Models {
    models: Vec<Model>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    shape: String,
    lo: V3,
    hi: V3,
    segments: Option<u32>,
    wall: Option<f64>,
    material: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    brush: u64,
    side: Option<usize>,
    point: Option<V3>,
    normal: Option<V3>,
    width: f64,
    height: f64,
    #[serde(default)]
    sill: f64,
    shape: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bevel {
    brush: u64,
    edges: Option<Vec<usize>>,
    size: f64,
    segments: Option<u32>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Uv {
    faces: Vec<Face>,
    scale: Option<[f64; 2]>,
    shift: Option<[f64; 2]>,
    rotation: Option<f64>,
    align: Option<String>,
    #[serde(default)]
    fit: bool,
    from: Option<Face>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    group: u32,
    #[serde(default)]
    delta: V3,
    #[serde(default)]
    yaw: f64,
    pivot: Option<V3>,
    sig: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupRef {
    group: u32,
    sig: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    PlaceModel(Model),
    PlaceModels(Models),
    MakeShape(Shape),
    CutOpening(Opening),
    Bevel(Bevel),
    SetUv(Uv),
    MoveGroup(Move),
    CopyGroup(Move),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Many {
    ops: Vec<Op>,
}

fn bounded(v: V3) -> bool {
    v.iter().all(|x| x.abs() <= 1_000_000.)
}

impl Model {
    fn path(&self) -> Result<String, String> {
        let m = crate::vfs::normalize(&self.model);
        if m.len() > 260 || !m.starts_with("models/") || !m.ends_with(".mdl") || m.contains("..") || m.contains(['"', ':']) || m.chars().any(char::is_control) {
            return Err("give a catalogue path models/...mdl".into());
        }
        if !bounded(self.pos.map(f64::from))
            || !bounded(self.angles.map(f64::from))
            || !matches!(self.class.as_deref(), None | Some("prop_static" | "prop_physics" | "prop_dynamic"))
            || !matches!(self.snap.as_deref(), None | Some("none" | "ground" | "surface"))
        {
            return Err("invalid prop position, angles, class or snap".into());
        }
        Ok(m)
    }

    fn placed(&self, path: &str, info: &scene::ModelInfo, support: impl FnOnce(Vec3, Vec3) -> Option<f32>) -> Result<(Ent, Value), String> {
        if !info.ok {
            return Err(format!("{path}: {}", info.error.as_deref().unwrap_or("cannot load model")));
        }
        if self.skin >= info.skins {
            return Err(format!("{path}: only {} skin(s)", info.skins));
        }
        let class = crate::actions::prop_class_for(path, info.static_prop, info.physics_only, self.class.as_deref())?;
        let mut e = editor::new_prop(&class, path, self.pos, self.angles, self.skin);
        let mut tf = editor::ent_transform(&e);
        let bounds = |t: &Transform| crate::pick::transform_aabb(&t.to_matrix(), info.min, info.max);
        if self.snap.as_deref().is_some_and(|s| s != "none") {
            let (a, b) = bounds(&tf);
            let y = support(a, b).ok_or("no support below this position")?;
            tf.translation.y += y + info.rest_lift - a.y;
            editor::set_transform(&mut e, &tf);
        }
        let (a, b) = bounds(&editor::ent_transform(&e));
        let (lo, hi) = crate::assist_vision::src_box(a, b);
        let row = json!({"min":lo.map(|x|(x*100.).round()/100.),"max":hi.map(|x|(x*100.).round()/100.)});
        Ok((e, row))
    }

    fn prepare(&self, world: &World) -> Result<(Ent, Value), String> {
        let path = self.path()?;
        let info = &world.resource::<Lib>().models.get(&path).ok_or_else(|| format!("{path}: not found"))?.info;
        self.placed(&path, info, |lo, hi| {
            let c = (lo + hi) * 0.5;
            let start = self.pos[2] + 0.5;
            if self.snap.as_deref() == Some("ground") {
                let o = Vec3::new(c.x, start, c.z);
                return world.resource::<Editor>().world_bvh.ray(o, Vec3::NEG_Y, 1e6).map(|h| start - h.t);
            }
            crate::ground::surface_at(world, c.x, c.z, start, (hi.y - lo.y).max(64.), &HashSet::new()).map(|s| s.y)
        })
    }
}

// Decode missing catalogue models away from the editor thread. Upload in small batches on retry.
fn warm(world: &mut World, paths: BTreeSet<String>) -> Result<Option<Value>, String> {
    if paths.is_empty() {
        return Ok(None);
    }
    let lib = world.get_resource::<Lib>().ok_or("no catalogue loaded")?;
    let need: Vec<_> = paths.into_iter().filter(|p| !lib.models.contains_key(p)).take(9).collect();
    if need.is_empty() {
        return Ok(None);
    }
    let more = need.len() > 8;
    let paths: Vec<_> = need.into_iter().take(8).collect();
    let vfs = lib.vfs.clone();
    let (m, t, relief, generation) = (lib.have_mats(), lib.have_tex(), lib.relief_applied, lib.tex_gen());
    let key = format!("edit models {generation} {relief} {paths:?}");
    let batch = match assist_scene::offload(world, key, usize::MAX, move || {
        let mut b = scene::build_assets(&vfs, &paths, &[], &m, &t, relief, None, &mut Default::default());
        b.tex_gen = Some(generation);
        b
    })? {
        Ok(b) => b,
        Err(v) => return Ok(Some(v)),
    };
    if let Some((path, _)) = batch.models.iter().find(|(_, m)| !m.info.ok) {
        return Err(format!("{path}: missing or broken model"));
    }
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                lib.upload(batch, &mut images, &mut meshes, &mut world.resource_mut::<Assets<crate::render::WfMaterial>>())
            })
        })
    });
    Ok(more.then(|| json!({"busy":true,"retry_ms":100})))
}

impl Shape {
    fn material(&self) -> &str {
        self.material.as_deref().unwrap_or(brushes::BOX_MATERIAL)
    }
    fn build(&self, fresh: &mut dyn FnMut() -> u64) -> Result<Vec<String>, String> {
        use crate::{
            build::{geom, site},
            figure, reshape,
            roundblock::{Kind, Round},
        };
        let (a, b, m) = (self.lo, self.hi, self.material());
        let h = b[2] - a[2];
        let n = self.segments.unwrap_or(8);
        if !bounded(a) || !bounded(b) || (0..3).any(|i| b[i] - a[i] < 1.) || !(3..=32).contains(&n) {
            return Err("give lo < hi with at least one unit per axis and 3..32 segments".into());
        }
        match self.shape.as_str() {
            "arch" => {
                if n > 16 {
                    return Err("arch: at most 16 segments".into());
                }
                let mut f = figure::Fig::on_ground(figure::Kind::Arch, a, b, h);
                f.set('n', n as f64);
                f.solids(m, fresh)
            }
            "wedge" | "cylinder" => {
                let pts = reshape::shape_points(&self.shape, a, b, n).ok_or("invalid shape")?;
                let t = reshape::solid_from_points(&pts, m, fresh).ok_or("base too small")?;
                Ok(vec![if self.shape == "cylinder" { reshape::smooth_round(&t) } else { t }])
            }
            "stairs" => {
                let y = (a[1] + b[1]) / 2.;
                let st = site::Stair { a: [a[0], y], b: [b[0], y], w: b[1] - a[1], bottom: a[2], z0: a[2], z1: b[2], tread: m.into(), side: m.into() };
                if st.steps() > 64 {
                    return Err("at most 64 steps".into());
                }
                Ok(site::stair_brushes(&st)?.iter().map(|s| geom::solid_text(s, "\n", fresh).1).collect())
            }
            "pipe" | "vault" => {
                let vault = self.shape == "vault";
                let mut r = Round::new(Kind::Pipe, a, b, h, if vault { 2 * n } else { n }, 1, self.wall.unwrap_or(8.), if vault { 180 } else { 360 });
                if vault {
                    r.frame.o = [(a[0] + b[0]) * 0.5, b[1], a[2]];
                    r.frame.v = [0., 0., 1.];
                    r.frame.n = [0., -1., 0.];
                    r.r[1] = h;
                    r.h = b[1] - a[1];
                }
                r.solids(m, fresh)
            }
            _ => Err("unknown shape".into()),
        }
    }
}

impl Bevel {
    fn build(&self, text: &str, fresh: &mut dyn FnMut() -> u64) -> Result<String, String> {
        use crate::freecut;
        let all = freecut::edge_list(text);
        let seg = self.segments.unwrap_or(1);
        let mut edges = self
            .edges
            .clone()
            .unwrap_or_else(|| all.iter().enumerate().filter(|(_, (a, b))| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.001).map(|(i, _)| i).collect());
        edges.sort_unstable();
        edges.dedup();
        if edges.is_empty()
            || edges.len() > 16
            || !(1..=freecut::MAX_ROUND).contains(&seg)
            || edges.len() * seg as usize > 48
            || !(1.0..=65536.).contains(&self.size)
        {
            return Err("bevel needs 1..16 edges, size >=1, 1..12 segments and at most 48 cuts".into());
        }
        let picked = edges.iter().map(|&i| all.get(i).copied().ok_or("no such edge")).collect::<Result<Vec<_>, _>>()?;
        freecut::bevel_many(text, &picked, self.size, seg, fresh)
    }
}

impl Opening {
    fn cut(&self, text: &str, fresh: &mut dyn FnMut() -> u64) -> Result<Vec<String>, String> {
        let normal = match (self.side, self.normal) {
            (Some(i), None) => faces::face_poly(text, i).ok_or("no such face")?.1,
            (None, Some(n)) if self.point.is_some() && bounded(n) => crate::brush::normalize3(n),
            _ => return Err("give side, or point and normal".into()),
        };
        let f = cutout::frame_of(text, normal).ok_or("choose an upright face of a wall")?;
        if f.shift() >= 0.5 || self.sill < 0. || !bounded([self.width, self.height, self.sill]) || self.width < 8. || self.height < 8. {
            return Err("need a straight wall, width and height >=8, sill >=0".into());
        }
        let section = cutout::section(text, &f);
        if section.len() < 3 {
            return Err("empty wall section".into());
        }
        let (lo, hi) = cutout::bbox2(&section);
        let (front, back) = face_outline(text, &f, 1.).zip(face_outline(text, &f, -1.)).ok_or("empty wall face")?;
        let x = if let Some(p) = self.point {
            if !bounded(p) || (Vec3::from_array(f.n.map(|v| v as f32)).dot(Vec3::from_array(p.map(|v| v as f32))) as f64 - f.front).abs() > 1. || !inside2(&front, f.uv(p), 1.)
            {
                return Err("point must be on the front of this wall".into());
            }
            f.uv(p)[0]
        } else {
            (lo[0] + hi[0]) / 2.
        };
        let z = lo[1] + self.sill;
        let kind = match self.shape.as_deref().unwrap_or("rect") {
            "rect" => cutout::Shape::Rect,
            "arch" => cutout::Shape::Arch,
            _ => return Err("shape: rect or arch".into()),
        };
        let hole = cutout::outline(kind, [(x - self.width / 2.).round(), z.round()], [(x + self.width / 2.).round(), (z + self.height).round()], 0)
            .and_then(|p| f.fit(&p))
            .ok_or("opening does not fit the wall grid")?;
        cutout::fits(&section, lo[1], &hole)?;
        // a wall narrowing through its thickness can hold the hole in the middle and still miss it on a face
        for face in [&front, &back] {
            cutout::fits(face, cutout::bbox2(face).0[1], &hole)?;
        }
        let edge = cutout::Edge::of(&[text.to_owned()], &f, &section);
        let mut pieces = cutout::cut_piece(text, &f, &hole, &edge, fresh)?.ok_or("opening misses this wall")?;
        cutout::stagger(&mut pieces);
        if pieces.is_empty() {
            return Err("opening removes the entire wall".into());
        }
        Ok(pieces)
    }
}

// The face of the wall looking along `sign * f.n`, in wall coordinates, counter-clockwise.
fn face_outline(text: &str, f: &cutout::Frame, sign: f64) -> Option<Vec<[f64; 2]>> {
    let (fs, _) = crate::brush::solid_faces(&brushedit::parse(text)?);
    let face = fs.iter().find(|x| x.verts.len() >= 3 && (0..3).map(|k| x.normal[k] * f.n[k]).sum::<f64>() * sign > 0.9999)?;
    let poly = cutout::hull2(face.verts.iter().map(|v| f.uv(*v)).collect());
    (poly.len() >= 3).then_some(poly)
}

fn inside2(poly: &[[f64; 2]], p: [f64; 2], tol: f64) -> bool {
    (0..poly.len()).all(|i| {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = [b[0] - a[0], b[1] - a[1]];
        e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0]) >= -tol * e[0].hypot(e[1])
    })
}

// Clipping preserves the source side on each fragment. Only its first occurrence may keep that VMF id.
fn number_pieces(text: &str, pieces: Vec<String>, fresh: &mut dyn FnMut() -> u64, split: &mut BTreeMap<u64, Vec<u64>>) -> Vec<(u64, String)> {
    let old: HashSet<_> = crate::doc::text_ids(text).into_iter().skip(1).collect();
    let mut used = HashSet::new();
    pieces
        .into_iter()
        .map(|piece| {
            let mut it = crate::doc::text_ids(&piece).into_iter();
            let _ = it.next();
            let mut first = true;
            let (s, id) = brushedit::renumber(&piece, || {
                if first {
                    first = false;
                    return fresh();
                }
                let Some(src) = it.next().filter(|id| old.contains(id)) else { return fresh() };
                let new = if used.insert(src) { src } else { fresh() };
                split.entry(src).or_default().push(new);
                new
            });
            (id, s)
        })
        .collect()
}

impl Uv {
    fn edit(&self, blocks: &mut BTreeMap<u64, (String, SolidOwner)>, sizes: &HashMap<String, (u32, u32)>) -> Result<BTreeSet<u64>, String> {
        let align = match self.align.as_deref() {
            None => None,
            Some("world") => Some(false),
            Some("face") => Some(true),
            _ => return Err("align: world or face".into()),
        };
        if self.scale.is_some_and(|s| s.iter().any(|v| !(0.001..=65536.).contains(&v.abs())))
            || self.shift.is_some_and(|s| !bounded([s[0], s[1], 0.]))
            || self.rotation.is_some_and(|r| r.abs() > 1e6)
        {
            return Err("invalid UV numbers".into());
        }
        let look = faces::Look { align, scale: self.scale, shift: self.shift, rotation: self.rotation, fit: self.fit, ..Default::default() };
        let source = if let Some([id, i]) = self.from {
            let (s, _) = blocks.get(&id).ok_or("missing source brush")?;
            let (p, n) = faces::face_poly(s, i as usize).ok_or("missing source face")?;
            let m = brushedit::side_kvs(s).get(i as usize).and_then(|v| faces::mapping(v)).ok_or("missing mapping")?;
            Some((p, n, m))
        } else {
            None
        };
        let mut changed = BTreeSet::new();
        for &[id, i] in &self.faces {
            let (t, _) = blocks.get_mut(&id).ok_or("missing target brush")?;
            let i = i as usize;
            if let Some((poly, n, m)) = &source {
                let (p, to) = faces::face_poly(t, i).ok_or("missing target face")?;
                let map = crate::texlay::across_edge(m, poly, *n, &p, to).ok_or("faces do not share an edge")?;
                *t = brushedit::set_side(t, i, &faces::mapping_kvs(&map));
            }
            *t = faces::restyle_with(t, i, &look, |m| sizes.get(m).copied().unwrap_or((512, 512))).ok_or_else(|| format!("invalid face [{id},{i}]"))?;
            changed.insert(id);
        }
        Ok(changed)
    }
}

fn members(world: &World, group: u32) -> Result<&[u64], String> {
    let ids = world.get_resource::<Groups>().and_then(|g| g.list.get(&group)).ok_or("no such group")?;
    if !(2..=MAX).contains(&ids.len()) {
        return Err("group needs 2..400 members".into());
    }
    Ok(ids)
}

// Group numbers are renumbered when groups change, so a number read earlier may name another group by now.
// The same ids on another map, or on this one opened anew, are another group too.
fn group_sig(world: &World, ids: &[u64]) -> String {
    let (opened, path) = world.get_resource::<Editor>().map(|e| (e.doc.opened, e.doc.path.to_string_lossy().into_owned())).unwrap_or_default();
    let bytes = opened.to_le_bytes().into_iter().chain(path.into_bytes()).chain([0]).chain(ids.iter().flat_map(|id| id.to_le_bytes()));
    let h = bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}")
}

fn members_as<'w>(world: &'w World, group: u32, sig: Option<&str>) -> Result<&'w [u64], String> {
    let ids = members(world, group)?;
    if sig.is_some_and(|s| s != group_sig(world, ids)) {
        return Err(format!("group {group} has other members now; read it again with group_info"));
    }
    Ok(ids)
}

#[derive(Clone, Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct GroupPage {
    group: u32,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

pub fn group_info(world: &World, r: GroupPage) -> ActionResult {
    let ids = world.get_resource::<Groups>().and_then(|g| g.list.get(&r.group)).ok_or("no such group")?;
    let (page, next, _) = assist_scene::page_lazy(ids, r.offset, r.limit.unwrap_or(100).clamp(1, MAX), 16000, |id| json!(id));
    Ok(json!({"group":r.group,"sig":group_sig(world, ids),"ids":page,"name":names(&world.resource::<Editor>().doc).get(ids),"total":ids.len(),"next_offset":next}))
}

pub fn ungroup(world: &mut World, r: GroupRef) -> ActionResult {
    group(world, members_as(world, r.group, r.sig.as_deref())?.to_vec(), true)
}

pub fn group(world: &mut World, mut ids: Vec<u64>, remove: bool) -> ActionResult {
    crate::collab::client::allow_edit(world)?;
    if ids.is_empty() || ids.len() > MAX {
        return Err("give 1..400 members".into());
    }
    let doc = &world.resource::<Editor>().doc;
    for id in ids.clone() {
        if crate::tools::member_sig(doc, id).is_none() {
            return Err(format!("missing member {id}"));
        }
        if !remove && let Some((a, _, b)) = crate::modeldoor::is_pair_member(doc, id) {
            ids.extend([a, b])
        }
    }
    ids.sort_unstable();
    ids.dedup();
    world.init_resource::<Groups>();
    let g = world.resource::<Groups>();
    let mut old = Vec::new();
    if remove {
        let groups: BTreeSet<_> = ids.iter().filter_map(|id| g.of.get(id)).collect();
        ids.clear();
        for k in groups {
            let list = members(world, *k)?;
            if ids.len() + list.len() > MAX {
                return Err("at most 400 members".into());
            }
            old.push(list.to_vec());
            ids.extend(list);
        }
    } else if g.has_any_member(&ids) {
        return Err("ungroup existing members first".into());
    }
    if !(2..=MAX).contains(&ids.len()) {
        return Err("need 2..400 members".into());
    }
    check_members(world, &ids)?;
    if remove {
        let mut labels = names(&world.resource::<Editor>().doc);
        let group_names = old.iter().filter_map(|ids| Some(Rename { ids: ids.clone(), before: Some(labels.remove(ids)?), after: None })).collect();
        crate::tools::group(world, &ids, true)?;
        record_group(world, editor::Group { label: "Разгруппировать".into(), removed_groups: old, group_names, ..Default::default() });
        Ok(json!({"ungrouped":ids}))
    } else {
        editor::apply_mixed_groups(world, "Сгруппировать", vec![], vec![], vec![ids.clone()])?;
        Ok(json!({"group":world.resource::<Groups>().of.get(&ids[0]),"sig":group_sig(world, &ids),"ids":ids}))
    }
}

fn check_members(world: &World, ids: &[u64]) -> Result<(), String> {
    let doc = &world.resource::<Editor>().doc;
    let mut check = ids.to_vec();
    check.extend(ids.iter().filter_map(|id| doc.solid_owner(*id)?.entity()));
    assist_scene::refuse_held(world, &check)
}

#[derive(Default)]
struct Snapshot {
    blocks: BTreeMap<u64, (String, SolidOwner)>,
    points: BTreeMap<u64, Ent>,
    sizes: HashMap<String, (u32, u32)>,
    groups: BTreeMap<u32, Vec<u64>>,
    copies: HashMap<u64, SolidOwner>,
    models: std::collections::VecDeque<(Ent, Value)>,
    // one per copy_group, in order
    renames: std::collections::VecDeque<Renames>,
    names: Option<crate::mech::Names>,
    seen: HashSet<(u64, bool)>,
}

// Names given to the things of one copied group, and what their links among themselves now aim at.
#[derive(Default)]
struct Renames {
    names: HashMap<String, (String, Option<String>)>,
    aims: HashMap<String, String>,
    nl: &'static str,
    sep: char,
}

impl Renames {
    fn apply(&self, kv: &mut Vec<(String, String)>, conn: &mut String) {
        let mut h = crate::doc::Head { kv: std::mem::take(kv), conn: std::mem::take(conn) };
        if let Some((t, plain)) = h.get("targetname").and_then(|n| self.names.get(&n.to_ascii_lowercase())).cloned() {
            h.set("targetname", t);
            if let Some(p) = plain {
                h.set(crate::mech::NAME_KEY, p);
            }
        }
        if !self.aims.is_empty() {
            h.conn = crate::mech::retarget(&h.conn, &self.aims, self.nl, self.sep);
            crate::mech::retarget_keys(&mut h.kv, &self.aims);
        }
        *kv = h.kv;
        *conn = h.conn;
    }
}

impl Snapshot {
    fn block(&mut self, world: &World, id: u64, geometry: bool) -> Result<(), String> {
        if !self.seen.insert((id, geometry)) {
            return Ok(());
        }
        let doc = &world.resource::<Editor>().doc;
        let text = doc.solid(id).ok_or_else(|| format!("no brush {id}"))?;
        let owner = doc.solid_owner(id).ok_or("missing owner")?;
        if text.len() > 65536 || brushedit::has_disp(text) || brushedit::face_count(text) > 64 {
            return Err(format!("{id}: need an ordinary block of at most 64 faces"));
        }
        if geometry
            && (crate::modeldoor::is_controller_solid(doc, id, owner)
                || doc.owner_kv(owner).is_some_and(|kv| {
                    crate::roundblock::shaped(&kv)
                        || kv.iter().any(|(k, v)| k == crate::build::parts::KEY || (k == "classname" && v != "func_detail" && v != "worldspawn"))
                }))
        {
            return Err(format!("{id}: use the building or mechanism tool for this block"));
        }
        if !geometry {
            for kv in brushedit::side_kvs(text) {
                if let Some((_, name)) = kv.into_iter().find(|(k, _)| k == "material") {
                    self.sizes.entry(name.clone()).or_insert_with(|| brushes::tex_size(world, &name));
                }
            }
        }
        self.blocks.entry(id).or_insert_with(|| (text.into(), owner.clone()));
        Ok(())
    }

    fn capture(&mut self, world: &World, op: &Op) -> Result<(), String> {
        match op {
            Op::PlaceModel(_) | Op::PlaceModels(_) => (),
            Op::MakeShape(_) => (),
            Op::CutOpening(r) => {
                if world.get_resource::<Groups>().is_some_and(|g| g.of.contains_key(&r.brush)) {
                    return Err("ungroup the wall before replacing it with new blocks".into());
                }
                self.block(world, r.brush, true)?;
                if crate::wallpaint::painted_sides(world, &self.blocks[&r.brush].0) > 0 {
                    return Err("the wall is painted; an opening would lose its paint, remove the paint first".into());
                }
            }
            Op::Bevel(r) => self.block(world, r.brush, true)?,
            Op::SetUv(r) => {
                for &[id, _] in r.faces.iter().chain(&r.from) {
                    self.block(world, id, false)?
                }
            }
            Op::MoveGroup(r) | Op::CopyGroup(r) => {
                let ids = members_as(world, r.group, r.sig.as_deref())?;
                check_members(world, ids)?;
                let doc = &world.resource::<Editor>().doc;
                for &id in ids {
                    if doc.is_point(id) {
                        let e = doc.get(id).ok_or("group member is gone")?;
                        if e.vec3("origin").is_none() || crate::modeldoor::is_pair_member(doc, id).is_some() || e.class().starts_with("info_overlay") {
                            return Err(format!("{id}: not an independent point entity"));
                        }
                        if matches!(op, Op::CopyGroup(_))
                            && (crate::rope::is_node(e) || ["func_useableladder", "info_ladder_dismount"].iter().any(|c| e.class().eq_ignore_ascii_case(c)))
                        {
                            return Err(format!("{id}: copy ropes and ladders in the editor"));
                        }
                        self.points.insert(id, e.clone());
                    } else {
                        self.block(world, id, true)?;
                        if matches!(op, Op::CopyGroup(_))
                            && let Some((_, o)) = self.blocks.get_mut(&id)
                            && let Some(eid) = o.entity()
                        {
                            self.copies.insert(id, doc.copy_owner(o, eid));
                        }
                    }
                }
                self.groups.insert(r.group, ids.to_vec());
                if matches!(op, Op::CopyGroup(_)) {
                    let renames = self.copy_names(doc, ids);
                    self.renames.push_back(renames);
                }
            }
        }
        Ok(())
    }

    // Named things of the copy get names of their own; their links to each other move over to the copies.
    fn copy_names(&mut self, doc: &Doc, ids: &[u64]) -> Renames {
        let names = self.names.get_or_insert_with(|| crate::mech::Names::of(doc));
        let mut out = Renames { nl: doc.line_break(), sep: doc.output_sep(), ..Default::default() };
        let mut heads = Vec::new();
        let mut owners = HashSet::new();
        for id in ids {
            if let Some(e) = self.points.get(id) {
                heads.push((*id, crate::doc::Head { kv: e.kv.clone(), conn: e.conn() }));
            } else if let Some(SolidOwner::New { kv, conn, .. }) = self.copies.get(id)
                && let Some(eid) = self.blocks.get(id).and_then(|b| b.1.entity())
                && owners.insert(eid)
            {
                heads.push((eid, crate::doc::Head { kv: kv.clone(), conn: conn.clone() }));
            }
        }
        for (_, h) in heads.iter_mut() {
            let Some(old) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { continue };
            if let Some((t, plain)) = out.names.get(&old) {
                h.set("targetname", t.clone());
                if let Some(p) = plain {
                    h.set(crate::mech::NAME_KEY, p.clone());
                }
                continue;
            }
            names.fresh_copy(h);
            out.names.insert(old, (h.get("targetname").unwrap_or("").to_string(), h.get(crate::mech::NAME_KEY).map(str::to_string)));
        }
        out.aims = crate::mech::copied_names(doc, &heads.iter().map(|(s, h)| (*s, h)).collect::<Vec<_>>());
        out
    }
}

pub(crate) fn merge_groups(out: &mut editor::Group, added: Vec<Vec<u64>>, removed: Vec<Vec<u64>>, names: Vec<Rename>) {
    for change in names {
        if let Some(prev) = out.group_names.iter_mut().find(|c| c.ids == change.ids) {
            prev.after = change.after;
        } else {
            out.group_names.push(change);
        }
    }
    out.group_names.retain(|c| c.before != c.after);
    for ids in removed {
        if let Some(i) = out.groups.iter().position(|v| *v == ids) {
            out.groups.remove(i);
        } else {
            out.removed_groups.push(ids)
        }
    }
    for ids in added {
        if let Some(i) = out.removed_groups.iter().position(|v| *v == ids) {
            out.removed_groups.remove(i);
        } else {
            out.groups.push(ids)
        }
    }
}

// The editor can add linked doors, ladder endpoints or painted surfaces after the initial plan.
#[derive(Resource)]
struct Publishing;
/// Runs a change of the assistant's with the final «Онлайн» check on: whatever the change pulls in on the way
/// (doors, paint, decals) is refused when another participant holds it.
pub(crate) fn publishing<R>(world: &mut World, f: impl FnOnce(&mut World) -> R) -> R {
    world.insert_resource(Publishing);
    let r = f(world);
    world.remove_resource::<Publishing>();
    r
}

pub(crate) fn held(world: &World) -> Option<HashSet<u64>> {
    if !world.contains_resource::<Publishing>() || !crate::collab::client::shared() {
        return None;
    }
    Some(world.get_resource::<crate::collab::client::Collab>()?.holds.keys().copied().collect())
}
pub(crate) fn check_final(
    held: &Option<HashSet<u64>>,
    doc: &Doc,
    ents: &[(u64, Option<Ent>)],
    solids: &[Solid],
    heads: &[(u64, crate::doc::Head, crate::doc::Head)],
    groups: &[Vec<u64>],
) -> Result<(), String> {
    let Some(held) = held else { return Ok(()) };
    let ids = ents
        .iter()
        .map(|e| e.0)
        .chain(heads.iter().map(|h| h.0))
        .chain(groups.iter().flatten().copied())
        .chain(solids.iter().flat_map(|(id, _, o)| [Some(*id), o.entity(), doc.solid_owner(*id).and_then(SolidOwner::entity)].into_iter().flatten()));
    if let Some(id) = ids.into_iter().find(|id| held.contains(id)) {
        return Err(format!("{id}: being edited by another participant"));
    }
    Ok(())
}

#[derive(Default)]
struct Plan {
    ents: BTreeMap<u64, Ent>,
    solids: BTreeMap<u64, (Option<String>, SolidOwner)>,
    groups: Vec<Vec<u64>>,
    split: BTreeMap<u64, Vec<u64>>,
    rows: Vec<Value>,
}

impl Plan {
    fn place(&mut self, input: &mut Snapshot, id: u64) -> ActionResult {
        let (e, mut row) = input.models.pop_front().ok_or("missing model")?;
        self.ents.insert(id, e);
        row["id"] = json!(id);
        Ok(row)
    }

    fn transform(&mut self, input: &mut Snapshot, r: &Move, copy: bool, fresh: &mut dyn FnMut() -> u64) -> ActionResult {
        use brushedit::Rigid;
        let ids = &input.groups[&r.group];
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for id in ids {
            let pts = if let Some(e) = input.points.get(id) {
                vec![e.vec3("origin").ok_or("missing origin")?.map(f64::from)]
            } else {
                crate::reshape::corners(&input.blocks.get(id).ok_or("brush removed earlier")?.0)
            };
            for p in pts {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let pivot = r.pivot.unwrap_or_else(|| std::array::from_fn(|k| (lo[k] + hi[k]) * 0.5));
        if !bounded(r.delta) || !bounded(pivot) || r.yaw.abs() > 1e6 {
            return Err("invalid transform".into());
        }
        let m = Rigid::rot_z(r.yaw, pivot).then(&Rigid::translate(r.delta));
        let renames = if copy { input.renames.pop_front().ok_or("missing copy names")? } else { Renames::default() };
        let mut owners = HashMap::new();
        let mut out = Vec::new();
        for &id in ids {
            let dest = if copy { fresh() } else { id };
            if let Some(e) = input.points.get_mut(&id) {
                let mut next = e.clone();
                let mut tf = editor::ent_transform(e);
                tf.translation = Vec3::from_array(scene::to_bevy(m.point(scene::to_source(tf.translation).map(f64::from))));
                tf.rotation = scene::angles_to_quat(0., r.yaw as f32, 0.) * tf.rotation;
                editor::set_transform(&mut next, &tf);
                if copy {
                    next = editor::clone_for_copy(&next);
                    let mut conn = next.conn();
                    renames.apply(&mut next.kv, &mut conn);
                    if conn != next.conn() {
                        next.set_conn(&conn);
                    }
                } else {
                    *e = next.clone()
                }
                self.ents.insert(dest, next);
            } else {
                let (s, owner) = input.blocks.get_mut(&id).ok_or("brush missing")?;
                let mut text = brushedit::transform(s, &m);
                let mut o = if copy { input.copies.get(&id).unwrap_or(owner).clone() } else { owner.clone() };
                if copy {
                    let mut first = true;
                    text = brushedit::renumber(&text, || if std::mem::take(&mut first) { dest } else { fresh() }).0;
                    if let SolidOwner::New { id: eid, kv, conn } = &mut o {
                        *eid = *owners.entry(*eid).or_insert_with(&mut *fresh);
                        renames.apply(kv, conn);
                    }
                } else {
                    *s = text.clone()
                }
                self.solids.insert(dest, (Some(text), o));
            }
            out.push(dest);
        }
        if copy {
            self.groups.push(out.clone())
        }
        Ok(json!({"ids":out,"pivot":pivot}))
    }

    fn step(&mut self, input: &mut Snapshot, op: &Op, fresh: &mut dyn FnMut() -> u64) -> ActionResult {
        match op {
            Op::PlaceModel(_) => self.place(input, fresh()),
            Op::PlaceModels(r) => {
                let rows = r.models.iter().map(|_| self.place(input, fresh())).collect::<Result<Vec<_>, _>>()?;
                Ok(json!({"placed":rows}))
            }
            Op::MakeShape(r) => {
                let pieces = r.build(fresh)?;
                let entity = fresh();
                let owner = SolidOwner::New { id: entity, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() };
                let mut ids = Vec::new();
                for t in pieces {
                    let id = brushedit::key_id(&t).ok_or("missing brush id")?;
                    ids.push(id);
                    self.solids.insert(id, (Some(t), owner.clone()));
                }
                Ok(json!({"created":ids,"entity":entity}))
            }
            Op::CutOpening(r) => {
                let (text, owner) = input.blocks.remove(&r.brush).ok_or("brush already removed")?;
                let pieces = r.cut(&text, fresh)?;
                let mut ids = Vec::new();
                self.solids.insert(r.brush, (None, owner.clone()));
                for (id, t) in number_pieces(&text, pieces, fresh, &mut self.split) {
                    self.solids.insert(id, (Some(t), owner.clone()));
                    ids.push(id);
                }
                Ok(json!({"removed":r.brush,"created":ids}))
            }
            Op::Bevel(r) => {
                let (t, o) = input.blocks.get_mut(&r.brush).ok_or("brush already removed")?;
                *t = r.build(t, fresh)?;
                self.solids.insert(r.brush, (Some(t.clone()), o.clone()));
                Ok(json!({"brush":r.brush}))
            }
            Op::SetUv(r) => {
                let ids = r.edit(&mut input.blocks, &input.sizes)?;
                for id in &ids {
                    let (t, o) = &input.blocks[id];
                    self.solids.insert(*id, (Some(t.clone()), o.clone()));
                }
                Ok(json!({"ids":ids,"faces":r.faces}))
            }
            Op::MoveGroup(r) | Op::CopyGroup(r) => self.transform(input, r, matches!(op, Op::CopyGroup(_)), fresh),
        }
    }

    fn build(mut input: Snapshot, ops: Vec<Op>, mut ids: IdPreview) -> Result<(Self, IdPreview), String> {
        let mut plan = Self::default();
        for (i, op) in ops.iter().enumerate() {
            let mut exhausted = false;
            let row = plan.step(&mut input, op, &mut || {
                ids.next_id().unwrap_or_else(|| {
                    exhausted = true;
                    0
                })
            });
            if exhausted {
                return Err(crate::collab::client::WAIT_IDS.into());
            }
            plan.rows.push(row.map_err(|e| format!("ops[{i}]: {e}; nothing applied"))?);
            if plan.solids.len() + plan.ents.len() > MAX + 64 {
                return Err("too many results, split the job".into());
            }
        }
        Ok((plan, ids))
    }

    fn publish(mut self, world: &mut World, ids: IdPreview, label: &str) -> ActionResult {
        self.split.retain(|_, v| v.len() > 1);
        let mut decals = Vec::new();
        if !self.split.is_empty() {
            for (id, e) in world.resource::<Editor>().doc.points().filter(|(_, e)| e.class().starts_with("info_overlay")) {
                if let Some(v) = e.get("sides").and_then(|s| assist_scene::overlay_sides_after(s, &self.split)) {
                    let mut e = e.clone();
                    e.set("sides", v);
                    self.ents.insert(id, e);
                    decals.push(id);
                }
            }
        }
        if self.solids.len() + self.ents.len() > MAX + 64 {
            return Err("too many affected objects including overlays".into());
        }
        let mut result = if self.rows.len() == 1 { self.rows.pop().unwrap() } else { json!({"results":self.rows}) };
        if !decals.is_empty() {
            result["overlays"] = json!(decals)
        }
        let ents: Vec<_> = self.ents.into_iter().map(|(id, e)| (id, Some(e))).collect();
        let solids: Vec<_> = self.solids.into_iter().map(|(id, (t, o))| (id, t, o)).collect();
        within_map(&ents, &solids).map_err(|e| format!("the result would leave the map (coordinates within ±32768): {e}; nothing applied"))?;
        assist_scene::refuse_held_changes(world, &ents, &solids)?;
        let copies: Vec<_> = self.groups.iter().map(|v| v[0]).collect();
        // Follow-up edits allocate their own ids, after all those reserved for the plan.
        world.resource_mut::<Editor>().doc.commit_id_preview(ids);
        world.insert_resource(Publishing);
        let applied = editor::apply_mixed_groups(world, label, ents, solids, self.groups);
        world.remove_resource::<Publishing>();
        applied?;
        if !copies.is_empty() {
            result["groups"] = json!(copies.iter().map(|id| world.resource::<Groups>().of.get(id)).collect::<Vec<_>>())
        }
        Ok(result)
    }
}

// The same limits the Online server holds every change to, so an edit it would refuse is never written here.
fn within_map(ents: &[(u64, Option<Ent>)], solids: &[Solid]) -> Result<(), String> {
    use crate::collab::server::{numbers_ok, text_numbers_ok};
    for (_, e) in ents {
        if let Some(e) = e {
            e.kv.iter().try_for_each(|(k, v)| numbers_ok(k, v))?;
            text_numbers_ok(&e.subs)?;
        }
    }
    for (_, t, o) in solids {
        if let Some(t) = t {
            text_numbers_ok(t)?;
        }
        if let SolidOwner::New { kv, .. } = o {
            kv.iter().try_for_each(|(k, v)| numbers_ok(k, v))?;
        }
    }
    Ok(())
}

// Surface probes read live picking data. Bound the time spent on them between retries.
#[derive(Resource)]
struct Probes {
    key: String,
    rows: std::collections::VecDeque<(Ent, Value)>,
}

// Requests answered `busy`, each with the map it was planned on. A repeat finding another map open is refused:
// it was meant for the first one. Several assistants may wait at once; a request never repeated is forgotten.
#[derive(Resource, Default)]
struct Waiting(std::collections::VecDeque<Wait>);

struct Wait {
    key: u64,
    opened: Option<u64>,
    at: std::time::Instant,
}

const WAIT_KEEP: usize = 16;
const WAIT_FOR: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl Waiting {
    fn add(&mut self, key: u64, opened: Option<u64>) {
        self.0.retain(|w| !(w.key == key && w.opened == opened) && w.at.elapsed() < WAIT_FOR);
        while self.0.len() >= WAIT_KEEP {
            self.0.pop_front();
        }
        self.0.push_back(Wait { key, opened, at: std::time::Instant::now() });
    }

    /// Whether this request, waited on for another map, has to be refused; its entries go either way.
    fn take(&mut self, key: u64, opened: Option<u64>) -> bool {
        self.0.retain(|w| w.at.elapsed() < WAIT_FOR);
        let here = self.0.iter().any(|w| w.key == key && w.opened == opened);
        let elsewhere = self.0.iter().any(|w| w.key == key && w.opened != opened);
        self.0.retain(|w| w.key != key);
        elsewhere && !here
    }
}

fn request_key(ops: &[Op], batch: bool) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{batch} {ops:?}").hash(&mut h);
    h.finish()
}

fn run(world: &mut World, ops: Vec<Op>, batch: bool, origin: Option<assist::Origin>) -> ActionResult {
    let key = request_key(&ops, batch);
    let opened = origin.as_ref().map_or_else(|| world.get_resource::<Editor>().map(|e| e.doc.opened), |o| o.opened);
    world.init_resource::<Waiting>();
    if world.resource_mut::<Waiting>().take(key, opened) {
        return Err("another map was opened since the busy reply; nothing was done, look again".into());
    }
    let res = plan_and_publish(world, ops, batch, origin);
    if res.as_ref().is_ok_and(|v| v["busy"] == true) {
        world.resource_mut::<Waiting>().add(key, opened);
    }
    res
}

fn plan_and_publish(world: &mut World, ops: Vec<Op>, batch: bool, origin: Option<assist::Origin>) -> ActionResult {
    if !(1..=MAX).contains(&ops.len()) {
        return Err("give 1..400 operations".into());
    }
    let mut paths = BTreeSet::new();
    let mut models = Vec::new();
    let mut mats = BTreeSet::new();
    let mut count = 0;
    let mut cost = 0;
    for (i, op) in ops.iter().enumerate() {
        let weight = match op {
            Op::PlaceModel(_) => 1,
            Op::PlaceModels(r) => r.models.len(),
            Op::SetUv(r) => r.faces.len(),
            Op::MoveGroup(r) | Op::CopyGroup(r) => members_as(world, r.group, r.sig.as_deref())?.len(),
            Op::Bevel(r) => {
                if r.edges.as_ref().is_some_and(|v| v.len() > 16) {
                    return Err("at most 16 edges".into());
                }
                1
            }
            Op::CutOpening(_) | Op::MakeShape(_) => 1,
        };
        count += weight;
        if weight == 0 || count > MAX {
            return Err(format!("ops[{i}]: need 1..400 operations, counting members and faces"));
        }
        match op {
            Op::PlaceModel(m) => {
                models.push((i, m));
                paths.insert(m.path()?);
            }
            Op::PlaceModels(r) => {
                for m in &r.models {
                    models.push((i, m));
                    paths.insert(m.path()?);
                }
            }
            Op::MakeShape(r) => {
                let m = r.material();
                if m.is_empty() || m.len() > 260 || m.contains(['"', ':']) || m.contains("..") || m.chars().any(char::is_control) {
                    return Err("invalid material".into());
                }
                mats.insert(m.to_string());
                cost += 12;
            }
            Op::CutOpening(_) | Op::Bevel(_) => cost += 24,
            _ => cost += weight,
        }
    }
    if mats.len() > 8 {
        return Err("at most eight different shape materials".into());
    }
    let snapped = |m: &Model| matches!(m.snap.as_deref(), Some("ground" | "surface"));
    // supports are probed on the map as it is before the request
    let hides = |op: &Op, surface: bool| match op {
        Op::SetUv(_) => false,
        Op::PlaceModel(_) | Op::PlaceModels(_) => surface,
        _ => true,
    };
    if let Some(&(i, _)) = models.iter().find(|(i, m)| snapped(m) && ops[..*i].iter().any(|op| hides(op, m.snap.as_deref() == Some("surface")))) {
        return Err(format!("ops[{i}]: snap cannot see blocks changed earlier in this request; place the model in a separate request"));
    }
    if let Some(busy) = warm(world, paths)? {
        return Ok(busy);
    }
    for m in mats {
        if !brushes::ensure_material(world, &m) {
            return Err(format!("no material {m}"));
        }
    }
    let mut input = Snapshot::default();
    if !models.is_empty() {
        let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
        if models.iter().any(|(_, m)| snapped(m)) && world.get_resource::<brushes::Brushes>().is_some_and(|b| !b.ground_ready() || !b.picking_current()) {
            return Ok(json!({"busy":true,"retry_ms":150}));
        }
        let key = format!("{} {} {} {models:?}", ed.doc.epoch, ed.revision, world.resource::<Lib>().tex_gen());
        let mut probes = world.remove_resource::<Probes>().filter(|p| p.key == key).unwrap_or_else(|| Probes { key, rows: Default::default() });
        let start = std::time::Instant::now();
        for (index, &(i, m)) in models.iter().enumerate().skip(probes.rows.len()) {
            probes.rows.push_back(m.prepare(world).map_err(|e| format!("ops[{i}], model {index}: {e}"))?);
            if index + 1 < models.len() && start.elapsed().as_millis() >= 16 {
                world.insert_resource(probes);
                return Ok(json!({"busy":true,"retry_ms":50}));
            }
        }
        input.models = probes.rows;
    }
    for (i, op) in ops.iter().enumerate() {
        input.capture(world, op).map_err(|e| format!("ops[{i}]: {e}"))?;
    }
    let doc = &world.get_resource::<Editor>().ok_or("no map is open")?.doc;
    let ids = doc.id_preview(crate::collab::client::shared());
    let key = format!("assistant edit {ids:?} {:?} {ops:?}", input.groups);
    let n = ops.len();
    let (plan, end) = match assist_scene::offload(world, key, if cost > 32 { usize::MAX } else { 0 }, move || Plan::build(input, ops, ids))? {
        Ok(res) => res?,
        Err(busy) => return Ok(busy),
    };
    let label = if batch { "Пакет правок" } else { "Правка карты" };
    let open = batch && origin.is_some() && world.resource::<assist::Link>().batch_label().is_none();
    if open {
        assist::batch_begin(world, Some(label.into()), origin.clone())?;
    }
    let result = plan.publish(world, end, label);
    if open {
        assist::batch_end(world, origin)?;
    }
    let v = result?;
    if batch && n == 1 { Ok(json!({"results":[v]})) } else { Ok(v) }
}

pub fn one(world: &mut World, op: Op) -> ActionResult {
    run(world, vec![op], false, None)
}
pub fn many(world: &mut World, r: Many, origin: Option<assist::Origin>) -> ActionResult {
    run(world, r.ops, true, origin)
}

pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let v3 = json!({"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3});
    let v2 = json!({"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2});
    let face = json!({"type":"array","items":{"type":"integer","minimum":0},"minItems":2,"maxItems":2});
    let object = |properties: Value, required: &[&str]| json!({"type":"object","properties":properties,"required":required,"additionalProperties":false});
    let model = object(
        json!({"model":{"type":"string"},"pos":v3,"angles":v3,"skin":{"type":"integer","minimum":0},
        "class":{"type":"string","enum":["prop_static","prop_physics","prop_dynamic"]},
        "snap":{"type":"string","enum":["none","ground","surface"]}}),
        &["model", "pos"],
    );
    let transform = object(json!({"group":{"type":"integer"},"sig":{"type":"string"},"delta":v3,"yaw":{"type":"number"},"pivot":v3}), &["group"]);
    let group = object(json!({"group":{"type":"integer"},"sig":{"type":"string"}}), &["group"]);
    let mut t = vec![
        (
            "place_model",
            "Place a catalogue model (models/...mdl) at pos in Source units, angles [pitch,yaw,roll] in degrees, skin from zero, class inferred unless given. snap none (default), ground (map below pos), surface (also props). Returns id,min,max or busy,retry_ms: repeat the same request.",
            model.clone(),
        ),
        (
            "place_models",
            "Place 1..400 models as one edit. Each item takes place_model fields. Returns placed [{id,min,max}] in order. On busy retry unchanged after retry_ms.",
            object(json!({"models":{"type":"array","items":model,"minItems":1,"maxItems":MAX}}), &["models"]),
        ),
        (
            "make_shape",
            "Make a func_detail in Source lo..hi. Arch spans the longer side, stairs rise along +X, wedge along +Y, vault spans X. segments counts curved sections (arch 3..16, cylinder 3..32, pipe 8/12/16/24, vault 4/6/8/12), wall is pipe/vault thickness. Returns entity and created brush ids.",
            object(
                json!({"shape":{"type":"string","enum":["arch","cylinder","wedge","stairs","pipe","vault"]},"lo":v3,"hi":v3,"segments":{"type":"integer"},"wall":{"type":"number"},"material":{"type":"string"}}),
                &["shape", "lo", "hi"],
            ),
        ),
        (
            "cut_opening",
            "Through one ungrouped ordinary wall brush. Give side index (centered), or point on the face and outward normal from pick. width, height and sill above the brush bottom (default 0) in Source units, rounded to the grid. A painted wall is refused (remove the paint first). Returns removed and created brush ids, updated overlays.",
            object(
                json!({"brush":{"type":"integer"},"side":{"type":"integer"},"point":v3,"normal":v3,"width":{"type":"number"},"height":{"type":"number"},"sill":{"type":"number"},"shape":{"type":"string","enum":["rect","arch"]}}),
                &["brush", "width", "height"],
            ),
        ),
        (
            "bevel",
            "Bevel an ordinary convex brush by size in Source units. edges are zero-based brush corners edge indices, omitted means all vertical. segments 1..12 (48 cuts total). Returns brush id.",
            object(
                json!({"brush":{"type":"integer"},"edges":{"type":"array","items":{"type":"integer"},"minItems":1,"maxItems":16},"size":{"type":"number"},"segments":{"type":"integer"}}),
                &["brush", "size"],
            ),
        ),
        (
            "set_uv",
            "Set faces [[brush,side],...] without selecting. from [brush,side] continues mapping across a shared edge. Then align, scale [u,v], shift [u,v] texels, rotation degrees, fit. Returns ids and faces. On busy repeat unchanged after retry_ms.",
            object(
                json!({"faces":{"type":"array","items":face,"minItems":1,"maxItems":MAX},"scale":v2,"shift":v2,"rotation":{"type":"number"},"align":{"type":"string","enum":["face","world"]},"fit":{"type":"boolean"},"from":face}),
                &["faces"],
            ),
        ),
        (
            "move_group",
            "Rotate group by yaw degrees around Z at pivot (default bounds center), then translate by delta, Source units. Ordinary blocks and independent points. sig from group or group_info refuses the edit if the number now names other members. Returns ids and pivot. On busy retry unchanged.",
            transform.clone(),
        ),
        (
            "copy_group",
            "Copy group with yaw about pivot then delta in Source units. Named things in the copy get names of their own, and links among the copied things aim at the copies. Ropes and ladders are refused. sig as in move_group. Returns new member ids, groups and pivot. On busy retry unchanged.",
            transform,
        ),
    ];
    let variants: Vec<_> = t
        .iter()
        .map(|(name, _, s)| {
            let mut v = s.clone();
            v["properties"]["cmd"] = json!({"type":"string","enum":[name]});
            v["required"].as_array_mut().unwrap().push(json!("cmd"));
            v
        })
        .collect();
    t.push(("apply_many","One atomic edit. ops are place_model(s), make_shape, cut_opening, bevel, set_uv, move_group or copy_group with cmd and their usual fields. Up to 400 total members/targets. snap looks at the map before the request, so a snapped model after an op changing blocks is refused. Returns results in order or an error. busy means nothing applied: repeat unchanged after retry_ms.",object(json!({"ops":{"type":"array","minItems":1,"maxItems":MAX,"items":{"oneOf":variants}}}),&["ops"])));
    t.push((
        "name",
        "Name a group (up to 80 characters, empty clears). sig as in move_group. Returns group, sig, name and member ids.",
        object(json!({"group":{"type":"integer"},"sig":{"type":"string"},"name":{"type":"string","maxLength":80}}), &["group", "name"]),
    ));
    t.push(("group_info", "Read a group by number from group or get_region. offset and limit (default 100, up to 400) page through member ids. Returns group, sig (pass it to commands taking this group number), name, ids, total and next_offset.", object(json!({"group":{"type":"integer"},"offset":{"type":"integer"},"limit":{"type":"integer"}}),&["group"])));
    t.push(("ungroup", "Dissolve this group by group number. sig as in move_group. Returns ungrouped member ids.", group));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        world_with("", "")
    }

    // Two blocks (2 and 9), more solids in the world and entities after it.
    fn world_with(solids: &str, ents: &str) -> World {
        let mut n = 1;
        let mut fresh = || {
            n += 1;
            n
        };
        let a = brushedit::box_solid([0.; 3], [256., 16., 192.], "BRICK/BRICKWALL001A", &mut fresh);
        let b = brushedit::box_solid([320., 0., 0.], [384., 64., 64.], "BRICK/BRICKWALL001A", &mut fresh);
        let t = format!("versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{a}\n{b}\n{solids}}}\n{ents}");
        let mut w = crate::tabs::tests::test_world(Doc::from_text("edit.vmf".into(), t).unwrap());
        w.init_resource::<Groups>();
        w.init_resource::<assist::Link>();
        w.remove_resource::<editor::Ents>();
        w
    }

    fn op(v: Value) -> Op {
        serde_json::from_value(v).unwrap()
    }
    fn brush(w: &World, id: u64) -> &str {
        w.resource::<Editor>().doc.solid(id).unwrap()
    }
    fn info() -> scene::ModelInfo {
        scene::ModelInfo {
            ok: true,
            static_prop: true,
            physics_only: false,
            pose_preview: crate::model::PosePreview::Pending,
            skins: 2,
            min: Vec3::new(-2., -1., -4.),
            max: Vec3::new(2., 5., 4.),
            rest_lift: 0.,
            tris: 12,
            lods: 1,
            card_share: 0.,
            error: None,
            textures: vec![],
            part_tex: vec![],
        }
    }

    #[test]
    fn place_model_checks_support_skin_and_rotated_bounds() {
        let mut m: Model = serde_json::from_value(json!({"model":"models/crate.mdl","pos":[0,0,40],"angles":[0,90,0],"snap":"surface","skin":1})).unwrap();
        let (e, row) = m.placed(&m.path().unwrap(), &info(), |_, _| Some(8.)).unwrap();
        assert_eq!(e.class(), "prop_static");
        assert_eq!(row, json!({"min":[-4.,-2.,8.],"max":[4.,2.,14.]}));
        assert!(m.placed(&m.model, &info(), |_, _| None).is_err());
        m.skin = 2;
        assert!(m.placed(&m.model, &info(), |_, _| Some(0.)).is_err());
        m.model = "../x.mdl".into();
        assert!(m.path().is_err());
    }

    #[test]
    fn place_models_one_step_and_limit() {
        let mut w = world();
        let m: Model = serde_json::from_value(json!({"model":"models/a.mdl","pos":[0,0,0]})).unwrap();
        let mut input = Snapshot::default();
        for _ in 0..200 {
            input.models.push_back(m.placed(&m.model, &info(), |_, _| None).unwrap())
        }
        let ids = w.resource::<Editor>().doc.id_preview(false);
        let (plan, end) = Plan::build(input, vec![Op::PlaceModels(Models { models: vec![m.clone(); 200] })], ids).unwrap();
        assert_eq!(plan.ents.len(), 200);
        let v = plan.publish(&mut w, end, "test").unwrap();
        assert_eq!(v["placed"].as_array().unwrap().len(), 200);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert!(one(&mut w, Op::PlaceModels(Models { models: vec![m; 401] })).is_err());
    }

    #[test]
    fn make_shape_generates_convex_solids() {
        let mut id = 100;
        for shape in ["arch", "cylinder", "wedge", "stairs", "pipe", "vault"] {
            let r: Shape = serde_json::from_value(json!({"shape":shape,"lo":[0,0,0],"hi":[256,64,96],"wall":8})).unwrap();
            let pieces = r
                .build(&mut || {
                    id += 1;
                    id
                })
                .unwrap_or_else(|e| panic!("{shape}: {e}"));
            assert!(!pieces.is_empty());
            assert!(pieces.iter().all(|p| crate::reshape::volume(p).is_some_and(|v| v > 0.)), "{shape}");
        }
    }

    #[test]
    fn cut_opening_preserves_side_ids_without_duplicates() {
        for shape in ["rect", "arch"] {
            let mut w = world();
            let original = brush(&w, 2).to_string();
            let mut req = json!({"cmd":"cut_opening","brush":2,"width":64,"height":128,"shape":shape});
            if shape == "rect" {
                req["side"] = json!(brushedit::facing(&original, [0., -1., 0.])[0]);
                req["sill"] = json!(32);
            } else {
                req["point"] = json!([128, 0, 64]);
                req["normal"] = json!([0, -1, 0]);
            }
            let v = one(&mut w, op(req)).unwrap();
            let mut ids = HashSet::new();
            for id in v["created"].as_array().unwrap() {
                let t = brush(&w, id.as_u64().unwrap());
                assert!(t.contains("BRICK/BRICKWALL001A"));
                for i in crate::doc::text_ids(t) {
                    assert!(ids.insert(i))
                }
            }
            for i in crate::doc::text_ids(&original).into_iter().skip(1) {
                assert!(ids.contains(&i), "lost {i}")
            }
            assert!(editor::undo(&mut w, false).is_some());
            assert_eq!(brush(&w, 2), original);
        }
    }

    #[test]
    fn bevel_all_vertical_and_one_index() {
        let mut w = world();
        one(&mut w, op(json!({"cmd":"bevel","brush":9,"size":8,"segments":2}))).unwrap();
        assert_eq!(brushedit::face_count(brush(&w, 9)), 14);
        one(&mut w, op(json!({"cmd":"bevel","brush":2,"size":2,"edges":[0]}))).unwrap();
        assert_eq!(brushedit::face_count(brush(&w, 2)), 7);
    }

    #[test]
    fn set_uv_and_continue_across_edge() {
        let mut w = world();
        let front = brushedit::facing(brush(&w, 2), [0., -1., 0.])[0];
        let top = brushedit::facing(brush(&w, 2), [0., 0., 1.])[0];
        one(&mut w, op(json!({"cmd":"set_uv","faces":[[2,front],[9,0]],"align":"face","scale":[0.5,0.75],"shift":[4,8],"rotation":30}))).unwrap();
        let m = |w: &World, i: usize| faces::mapping(&brushedit::side_kvs(brush(w, 2))[i]).unwrap();
        let a = m(&w, front);
        assert_eq!(a.scale, [0.5, 0.75]);
        one(&mut w, op(json!({"cmd":"set_uv","faces":[[2,top]],"from":[2,front]}))).unwrap();
        assert_eq!(m(&w, top).scale, a.scale);
        assert_eq!(m(&w, front).shift, a.shift);
        one(&mut w, op(json!({"cmd":"set_uv","faces":[[2,top]],"align":"world","fit":true}))).unwrap();
    }

    #[test]
    fn group_info_and_ungroup_are_reversible() {
        let mut w = world();
        let v = group(&mut w, vec![9, 2], false).unwrap();
        assert_eq!(v["group"], 1);
        let page = group_info(&w, GroupPage { group: 1, offset: 0, limit: Some(1) }).unwrap();
        assert_eq!(page["next_offset"], 1);
        assert_eq!(page["ids"], json!([2]));
        assert_eq!(group_info(&w, GroupPage { group: 1, ..Default::default() }).unwrap()["ids"], json!([2, 9]));
        ungroup(&mut w, GroupRef { group: 1, sig: None }).unwrap();
        assert!(members(&w, 1).is_err());
        assert!(editor::undo(&mut w, false).is_some());
        assert_eq!(members(&w, 1).unwrap(), [2, 9]);
        assert!(editor::undo(&mut w, true).is_some());
        assert!(members(&w, 1).is_err());
    }

    #[test]
    fn name_survives_undo_and_reopening() {
        let mut w = world();
        group(&mut w, vec![2, 9], false).unwrap();
        name(&mut w, Name { group: 1, name: "Hall".into(), sig: None }).unwrap();
        let read = |w: &World| group_info(w, GroupPage { group: 1, ..Default::default() }).unwrap()["name"].clone();
        assert_eq!(read(&w), "Hall");
        let doc = &w.resource::<Editor>().doc;
        let loaded = Groups::from_aside(doc.aside(crate::collab::server::GROUPS), doc);
        w.insert_resource(loaded);
        assert_eq!(read(&w), "Hall");
        ungroup(&mut w, GroupRef { group: 1, sig: None }).unwrap();
        editor::undo(&mut w, false).unwrap();
        assert_eq!(read(&w), "Hall");
        editor::undo(&mut w, false).unwrap();
        assert!(read(&w).is_null());
    }

    #[test]
    fn move_group_rotates_then_translates() {
        let mut w = world();
        group(&mut w, vec![2, 9], false).unwrap();
        one(&mut w, op(json!({"cmd":"move_group","group":1,"yaw":90,"pivot":[0,0,0],"delta":[4,8,0]}))).unwrap();
        assert!(crate::reshape::corners(brush(&w, 2)).contains(&[4., 8., 0.]));
        assert_eq!(w.resource::<editor::History>().undo.len(), 2);
    }

    #[test]
    fn copy_group_is_independent_and_undoable() {
        let mut w = world();
        group(&mut w, vec![2, 9], false).unwrap();
        let v = one(&mut w, op(json!({"cmd":"copy_group","group":1,"delta":[0,0,256]}))).unwrap();
        assert_eq!(v["groups"], json!([2]));
        assert!(members(&w, 2).unwrap().iter().all(|id| *id > 9));
        assert!(editor::undo(&mut w, false).is_some());
        assert!(members(&w, 2).is_err());
        assert_eq!(members(&w, 1).unwrap(), [2, 9]);
    }

    #[test]
    fn apply_many_plans_before_writing_and_undoes_together() {
        let mut w = world();
        let before = brush(&w, 9).to_owned();
        let req = |side| {
            serde_json::from_value::<Many>(json!({"ops":[{"cmd":"bevel","brush":9,"size":4},{"cmd":"set_uv","faces":[[2,side]],"shift":[2,3]}]})).unwrap()
        };
        assert!(many(&mut w, req(999), None).is_err());
        assert_eq!(brush(&w, 9), before);
        assert!(w.resource::<editor::History>().undo.is_empty());
        let v = many(&mut w, req(0), None).unwrap();
        assert_eq!(v["results"].as_array().unwrap().len(), 2);
        assert_eq!(w.resource::<editor::History>().undo.len(), 1);
        assert!(editor::undo(&mut w, false).is_some());
        assert_eq!(brush(&w, 9), before);
    }

    #[test]
    fn schemas_reject_unknown_nested_fields_and_commands() {
        let roots = assist::Roots { own: vec![], map: None, maps: Default::default() };
        let mut v = json!({"cmd":"apply_many","ops":[{"cmd":"set_uv","faces":[[2,0]],"fit":true}]});
        assist::check(&mut v, &roots).unwrap();
        let _: crate::actions::Action = serde_json::from_value(v.clone()).unwrap();
        v["ops"][0]["unused"] = json!(1);
        assert!(assist::check(&mut v, &roots).is_err());
        v["ops"][0] = json!({"cmd":"save"});
        assert!(assist::check(&mut v, &roots).is_err());
    }

    #[test]
    fn copy_group_gets_own_names_and_links_among_copies() {
        let ents = "entity\n{\n\t\"id\" \"20\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"lamp\"\n\t\"origin\" \"0 0 64\"\n}\n\
            entity\n{\n\t\"id\" \"21\"\n\t\"classname\" \"logic_relay\"\n\t\"targetname\" \"relay\"\n\t\"parentname\" \"lamp\"\n\t\"origin\" \"16 0 64\"\n\
            \tconnections\n\t{\n\t\t\"OnTrigger\" \"lamp,TurnOn,,0,-1\"\n\t\t\"OnTrigger\" \"outside,Kill,,0,-1\"\n\t}\n}\n";
        let mut w = world_with("", ents);
        group(&mut w, vec![20, 21], false).unwrap();
        let v = one(&mut w, op(json!({"cmd":"copy_group","group":1,"delta":[0,128,0]}))).unwrap();
        let ids: Vec<u64> = v["ids"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap()).collect();
        let doc = &w.resource::<Editor>().doc;
        let (lamp, relay) = (doc.get(ids[0]).unwrap(), doc.get(ids[1]).unwrap());
        let name = lamp.get("targetname").unwrap();
        assert!(!name.eq_ignore_ascii_case("lamp"));
        assert!(!relay.get("targetname").unwrap().eq_ignore_ascii_case("relay"));
        assert_eq!(relay.get("parentname"), Some(name));
        let conn = relay.conn();
        assert!(conn.contains(&format!("{name},TurnOn")), "{conn}");
        assert!(conn.contains("outside,Kill"), "{conn}");
        assert_eq!(doc.get(21).unwrap().get("parentname"), Some("lamp"));
    }

    #[test]
    fn cut_opening_refuses_a_painted_wall() {
        let t = {
            let mut n = 1;
            brushedit::box_solid([0.; 3], [256., 16., 192.], "BRICK/BRICKWALL001A", || {
                n += 1;
                n
            })
        };
        let side = brushedit::facing(&t, [0., -1., 0.])[0];
        let f = crate::wallpaint::host_face(&t, side).unwrap();
        let mut n = 500;
        let sheets: String = crate::wallpaint::sheets_for(&f, "MAPS/X/BLEND", "\n")
            .unwrap()
            .iter()
            .map(|s| {
                brushedit::renumber(s, || {
                    n += 1;
                    n
                })
                .0 + "\n"
            })
            .collect();
        let mut w = world_with(&sheets, "");
        let terrain = crate::terrain::Terrain::build(&w.resource::<Editor>().doc);
        w.insert_resource(terrain);
        let e = one(&mut w, op(json!({"cmd":"cut_opening","brush":2,"side":side,"width":64,"height":64,"sill":32}))).unwrap_err();
        assert!(e.contains("painted"), "{e}");
        assert!(one(&mut w, op(json!({"cmd":"cut_opening","brush":9,"side":0,"width":8,"height":8,"sill":8}))).is_err_and(|e| !e.contains("painted")));
    }

    #[test]
    fn cut_opening_checks_both_faces_of_a_narrowing_wall() {
        let pts = [[0., 0., 0.], [256., 0., 0.], [0., 0., 192.], [256., 0., 192.], [32., 16., 0.], [224., 16., 0.], [32., 16., 192.], [224., 16., 192.]];
        let mut n = 600;
        let wall = crate::reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", || {
            n += 1;
            n
        })
        .unwrap();
        let mut w = world_with(&format!("{wall}\n"), "");
        let id = brushedit::key_id(&wall).unwrap();
        let wide = json!({"cmd":"cut_opening","brush":id,"point":[128,0,64],"normal":[0,-1,0],"width":200,"height":64,"sill":32});
        assert!(one(&mut w, op(wide)).is_err());
        let off = json!({"cmd":"cut_opening","brush":id,"point":[300,0,64],"normal":[0,-1,0],"width":16,"height":16,"sill":32});
        assert!(one(&mut w, op(off)).is_err());
        let fine = json!({"cmd":"cut_opening","brush":id,"point":[128,0,64],"normal":[0,-1,0],"width":96,"height":64,"sill":32});
        one(&mut w, op(fine)).unwrap();
    }

    #[test]
    fn bevel_adjacent_edges_of_a_cube() {
        let mut w = world();
        let all = crate::freecut::edge_list(brush(&w, 9));
        let corner = all[0].0;
        let touching: Vec<usize> = all.iter().enumerate().filter(|(_, (a, b))| *a == corner || *b == corner).map(|(i, _)| i).collect();
        assert_eq!(touching.len(), 3);
        one(&mut w, op(json!({"cmd":"bevel","brush":9,"size":4,"edges":touching[..2]}))).unwrap();
        assert_eq!(brushedit::face_count(brush(&w, 9)), 8);
        assert!(crate::freecut::fault(brush(&w, 9)).is_none());
    }

    #[test]
    fn snapped_model_after_a_block_edit_is_refused() {
        let mut w = world();
        let req = json!({"ops":[{"cmd":"bevel","brush":9,"size":4},{"cmd":"place_model","model":"models/a.mdl","pos":[0,0,0],"snap":"ground"}]});
        let e = many(&mut w, serde_json::from_value(req).unwrap(), None).unwrap_err();
        assert!(e.contains("separate request"), "{e}");
    }

    #[test]
    fn results_past_the_map_edge_are_refused_before_writing() {
        let mut w = world();
        group(&mut w, vec![2, 9], false).unwrap();
        let undo = w.resource::<editor::History>().undo.len();
        let e = one(&mut w, op(json!({"cmd":"move_group","group":1,"delta":[40000,0,0]}))).unwrap_err();
        assert!(e.contains("32768"), "{e}");
        let e = one(&mut w, op(json!({"cmd":"move_group","group":1,"yaw":90,"pivot":[-32700,0,0]}))).unwrap_err();
        assert!(e.contains("32768"), "{e}");
        assert_eq!(w.resource::<editor::History>().undo.len(), undo);
        let m: Model = serde_json::from_value(json!({"model":"models/a.mdl","pos":[40000,0,0]})).unwrap();
        let mut input = Snapshot::default();
        input.models.push_back(m.placed(&m.model, &info(), |_, _| None).unwrap());
        let ids = w.resource::<Editor>().doc.id_preview(false);
        let (plan, end) = Plan::build(input, vec![Op::PlaceModel(m)], ids).unwrap();
        assert!(plan.publish(&mut w, end, "test").is_err());
        assert_eq!(w.resource::<editor::History>().undo.len(), undo);
    }

    #[test]
    fn set_uv_reads_each_block_once() {
        let w = world();
        let mut input = Snapshot::default();
        let faces: Vec<Face> = (0..300).map(|i| [2, i % 6]).chain([[9, 0]]).collect();
        let r = Uv { faces, scale: None, shift: Some([1., 1.]), rotation: None, align: None, fit: false, from: None };
        input.capture(&w, &Op::SetUv(r)).unwrap();
        assert_eq!(input.seen.len(), 2);
        assert_eq!(input.blocks.len(), 2);
    }

    #[test]
    fn group_sig_catches_a_renumbered_group() {
        let mut w = world();
        let sig = group(&mut w, vec![2, 9], false).unwrap()["sig"].as_str().unwrap().to_owned();
        assert_eq!(group_info(&w, GroupPage { group: 1, ..Default::default() }).unwrap()["sig"], sig.as_str());
        let moved = json!({"cmd":"move_group","group":1,"sig":sig,"delta":[0,0,8]});
        one(&mut w, op(moved)).unwrap();
        let e = one(&mut w, op(json!({"cmd":"move_group","group":1,"sig":"0000000000000000","delta":[0,0,8]}))).unwrap_err();
        assert!(e.contains("other members"), "{e}");
        assert!(ungroup(&mut w, GroupRef { group: 1, sig: Some("x".into()) }).is_err());
        assert!(name(&mut w, Name { group: 1, name: "Hall".into(), sig: Some("x".into()) }).is_err());
    }

    #[test]
    fn busy_repeat_on_another_map_is_refused() {
        let mut w = world();
        let ops = vec![op(json!({"cmd":"set_uv","faces":[[2,0]],"shift":[1,1]}))];
        let opened = w.resource::<Editor>().doc.opened;
        let key = request_key(&ops, false);
        w.init_resource::<Waiting>();
        w.resource_mut::<Waiting>().add(key, Some(opened + 1));
        let e = run(&mut w, ops.clone(), false, None).unwrap_err();
        assert!(e.contains("another map"), "{e}");
        // said once: a new request after that is planned for the map open now
        run(&mut w, ops.clone(), false, None).unwrap();
        w.resource_mut::<Waiting>().add(key, Some(opened));
        run(&mut w, ops, false, None).unwrap();
        assert!(w.resource::<Waiting>().0.is_empty(), "done: forgotten");
    }

    #[test]
    fn busy_requests_wait_side_by_side_and_expire() {
        let mut w = Waiting::default();
        w.add(1, Some(5));
        w.add(2, Some(5));
        // the second does not push the first out: its repeat on another map is still caught
        assert!(w.take(1, Some(6)));
        assert!(!w.take(2, Some(5)));
        assert!(w.0.is_empty());
        for k in 0..40 {
            w.add(k, Some(5));
        }
        assert_eq!(w.0.len(), WAIT_KEEP);
        // an old entry no longer refuses a new request of the same kind
        w.0.clear();
        w.0.push_back(Wait { key: 7, opened: Some(1), at: std::time::Instant::now() - WAIT_FOR - std::time::Duration::from_secs(1) });
        assert!(!w.take(7, Some(2)));
        // the same request on the map it was asked on and on another one at once: the one here goes ahead
        w.add(8, Some(1));
        w.add(8, Some(2));
        assert!(!w.take(8, Some(2)));
    }

    #[test]
    fn group_sig_differs_on_another_map() {
        let mut w = world();
        let ids = [2u64, 9];
        let a = group_sig(&w, &ids);
        w.resource_mut::<Editor>().doc.opened += 1;
        assert_ne!(a, group_sig(&w, &ids));
        let b = group_sig(&w, &ids);
        w.resource_mut::<Editor>().doc.path = "other.vmf".into();
        assert_ne!(b, group_sig(&w, &ids));
    }

    #[test]
    fn final_online_check_includes_owner_and_linked_entities() {
        let w = world();
        let doc = &w.resource::<Editor>().doc;
        let s = [(2, None, SolidOwner::Entity(17))];
        for id in [2, 17, 32, 44] {
            assert!(check_final(&Some(HashSet::from([id])), doc, &[(32, None)], &s, &[], &[vec![44, 45]]).is_err());
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Name {
    group: u32,
    name: String,
    sig: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Rename {
    ids: Vec<u64>,
    before: Option<String>,
    after: Option<String>,
}
impl Rename {
    pub(crate) fn bytes(&self) -> usize {
        self.ids.len() * 8 + self.before.as_ref().map_or(0, String::len) + self.after.as_ref().map_or(0, String::len)
    }
}

// Group numbers are rebuilt on load. The sorted member list is also the key used by undo.
fn names(doc: &Doc) -> BTreeMap<Vec<u64>, String> {
    #[derive(Deserialize, Default)]
    struct Labels {
        #[serde(default)]
        names: Vec<(Vec<u64>, String)>,
    }
    doc.aside(crate::collab::server::GROUPS).and_then(|t| serde_json::from_str::<Labels>(t).ok()).unwrap_or_default().names.into_iter().collect()
}

pub(crate) fn write_names(v: &mut Value, g: &Groups, doc: &Doc, changes: &[Rename], redo: bool) {
    let mut labels = names(doc);
    for change in changes {
        let value = if redo { &change.after } else { &change.before };
        if let Some(name) = value {
            labels.insert(change.ids.clone(), name.clone());
        } else {
            labels.remove(&change.ids);
        }
    }
    labels.retain(|ids, _| g.has_exact(ids));
    if !labels.is_empty() {
        v["names"] = json!(labels.into_iter().collect::<Vec<_>>())
    }
}

pub(crate) fn name_conflict(doc: &Doc, changes: &[Rename], redo: bool, held: impl Fn(u64) -> bool) -> Option<u64> {
    if changes.is_empty() {
        return None;
    }
    let labels = names(doc);
    for change in changes {
        if let Some(&id) = change.ids.iter().find(|id| held(**id)) {
            return Some(id);
        }
        if labels.get(&change.ids) != if redo { change.before.as_ref() } else { change.after.as_ref() } {
            return change.ids.first().copied();
        }
    }
    None
}

pub fn name(world: &mut World, r: Name) -> ActionResult {
    crate::collab::client::allow_edit(world)?;
    let ids = members_as(world, r.group, r.sig.as_deref())?.to_vec();
    check_members(world, &ids)?;
    let label = r.name.trim();
    if label.chars().count() > 80 || label.chars().any(char::is_control) {
        return Err("name: at most 80 printable characters".into());
    }
    let before = names(&world.resource::<Editor>().doc).remove(&ids);
    let after = (!label.is_empty()).then(|| label.to_owned());
    if before != after {
        let change = Rename { ids: ids.clone(), before, after: after.clone() };
        world.resource_scope(|world, groups: Mut<Groups>| {
            crate::tools::persist_named(&groups, &mut world.resource_mut::<Editor>().doc, std::slice::from_ref(&change), true)
        })?;
        record_group(world, editor::Group { label: "Имя группы".into(), group_names: vec![change], ..Default::default() });
    }
    Ok(json!({"group":r.group,"sig":group_sig(world, &ids),"ids":ids,"name":after}))
}

fn record_group(world: &mut World, step: editor::Group) {
    world.resource_mut::<Editor>().revision += 1;
    let mut h = world.resource_mut::<editor::History>();
    h.branch += 1;
    h.redo.clear();
    h.undo.push(step);
}
