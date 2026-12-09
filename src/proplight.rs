//! Where the game lights a model from, and the build's fixes for models it would light from a bad place.
//!
//! The engine lights a prop_dynamic, and every prop_static whose material has a bump map (vrad bakes no
//! per-vertex light for those), from one point: the origin plus the model's `$illumposition`. A boat whose
//! origin sits in the water is lit from a water leaf whose ambient samples hold almost nothing; a prop sunk into
//! a block is lit from inside solid, where no light reaches; a boat half under a pier is lit from the shade
//! under it even when most of it lies in the moonlight. Any of these draws the whole model nearly black. The
//! build points such props at an `info_lighting` in a better place, in the compilers' copy of the map only.
//!
//! Positions are Source units unless a name says otherwise.

use std::sync::Arc;

use bevy::math::{Mat4, Vec3};

use crate::litbake::bv;
use crate::pick::Bvh;

/// How far over a water surface or the top of a block the new lighting point stands.
const LIFT: f32 = 8.0;
/// Props narrower than this whose box holds a lamp are the lamp's own body: their shadow would swallow its light.
const LAMP_BODY: f32 = 96.0;

/// A convex brush by its outward planes.
#[derive(Clone, Debug)]
pub struct Volume {
    planes: Vec<(Vec3, f32)>,
    lo: Vec3,
    hi: Vec3,
}

impl Volume {
    pub fn new(planes: &[([f64; 3], f64)], lo: [f64; 3], hi: [f64; 3]) -> Volume {
        let v = |p: [f64; 3]| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        Volume { planes: planes.iter().map(|(n, d)| (v(*n), *d as f32)).collect(), lo: v(lo), hi: v(hi) }
    }

    fn contains(&self, p: Vec3) -> bool {
        p.cmpge(self.lo).all() && p.cmple(self.hi).all() && self.planes.iter().all(|(n, d)| n.dot(p) < d - 0.01)
    }

    /// Height of the brush's top over `p`'s x and y.
    fn top_at(&self, p: Vec3) -> f32 {
        self.planes
            .iter()
            .filter(|(n, _)| n.z > 1e-3)
            .map(|(n, d)| (d - n.x * p.x - n.y * p.y) / n.z)
            .fold(self.hi.z, f32::min)
    }
}

/// What decides a lighting point: water and solid brushes, the world for the moon's rays.
#[derive(Clone)]
pub struct Scene {
    pub water: Vec<Volume>,
    pub solid: Vec<Volume>,
    pub bvh: Option<Arc<Bvh>>,
    /// Direction toward the moon or sun.
    pub moon: Option<Vec3>,
}

impl Scene {
    pub fn of(world: &bevy::prelude::World) -> Scene {
        let mut water = Vec::new();
        let mut solid = Vec::new();
        if let (Some(b), Some(ed)) = (world.get_resource::<crate::brushes::Brushes>(), world.get_resource::<crate::editor::Editor>()) {
            for (id, i) in &b.info {
                let g = &i.geo;
                if g.disp || b.hidden.contains(id) || g.planes.is_empty() {
                    continue;
                }
                if g.water {
                    water.push(Volume::new(&g.planes, g.lo, g.hi));
                    continue;
                }
                if g.tools || g.trigger || g.clip {
                    continue;
                }
                let solid_owner = match i.owner.entity() {
                    None => true,
                    Some(e) => ed.doc.get(e).is_some_and(|e| e.class().eq_ignore_ascii_case("func_detail")),
                };
                if solid_owner {
                    solid.push(Volume::new(&g.planes, g.lo, g.hi));
                }
            }
        }
        let ed = world.get_resource::<crate::editor::Editor>();
        let moon = ed.and_then(|ed| {
            ed.doc
                .points()
                .find(|(_, e)| e.class().eq_ignore_ascii_case("light_environment"))
                .map(|(_, e)| crate::litbake::parse_sun(&|k: &str| e.get(k).map(str::to_string)).dir_to_light)
        });
        Scene { water, solid, bvh: ed.map(|e| e.world_bvh.clone()), moon: moon.filter(|m| m.length_squared() > 0.0).map(|m| m.normalize()) }
    }

    fn sees_moon(&self, p: Vec3) -> bool {
        match (&self.moon, &self.bvh) {
            (Some(m), Some(b)) => b.ray(bv(p), bv(*m).normalize(), 60000.0).is_none(),
            _ => false,
        }
    }

    /// A better point to light a model from than `at`, the engine's own (origin plus `$illumposition`); `lo`, `hi`
    /// are the model's box. None when `at` will do.
    pub fn lighting_point(&self, at: Vec3, lo: Vec3, hi: Vec3) -> Option<Vec3> {
        let mut q = at;
        // up out of water, then out of whatever block that lands in; a few steps for stacked ones
        for _ in 0..4 {
            if let Some(w) = self.water.iter().find(|w| w.contains(q)) {
                q.z = w.top_at(q) + LIFT;
            } else if let Some(s) = self.solid.iter().find(|s| s.contains(q)) {
                q.z = s.top_at(q) + LIFT;
            } else {
                break;
            }
        }
        // in the shade while most of the model's top is in the moonlight: lit from where most of it is
        if self.moon.is_some() && !self.sees_moon(q) {
            let z = hi.z.max(q.z) + LIFT;
            let c = (lo + hi) * 0.5;
            let (a, b) = (lo.lerp(hi, 0.25), lo.lerp(hi, 0.75));
            let tops = [Vec3::new(c.x, c.y, z), Vec3::new(a.x, a.y, z), Vec3::new(b.x, a.y, z), Vec3::new(a.x, b.y, z), Vec3::new(b.x, b.y, z)];
            let open: Vec<Vec3> = tops.into_iter().filter(|t| !self.solid.iter().any(|s| s.contains(*t)) && self.sees_moon(*t)).collect();
            if open.len() >= 3 {
                q = open[0];
            }
        }
        (q.distance(at) > 1.0).then_some(q)
    }
}

/// A model of the map as the build finds it.
pub struct PropIn {
    pub id: u64,
    pub class: String,
    pub model: String,
    /// The editor's transform of the model (Bevy space).
    pub world_from_local: Mat4,
    /// The model's box in the editor (Bevy space).
    pub lo: Vec3,
    pub hi: Vec3,
}

/// What the build changes in its copy of the map.
#[derive(Default, Debug, PartialEq)]
pub struct Plan {
    /// Props to light from an `info_lighting` at this point.
    pub lift: Vec<(u64, Vec3)>,
    /// Lamp bodies that must not shadow the lamp inside them.
    pub unshadow: Vec<u64>,
}

/// Everything the build's thread needs to make its [`Plan`].
pub struct Input {
    pub scene: Scene,
    pub props: Vec<PropIn>,
    /// Origins of `light` and `light_spot` (Source).
    pub lamps: Vec<Vec3>,
}

pub fn gather(world: &bevy::prelude::World) -> Option<Input> {
    let ed = world.get_resource::<crate::editor::Editor>()?;
    let ents = world.get_resource::<crate::editor::Ents>()?;
    let mut props = Vec::new();
    let mut lamps = Vec::new();
    for (id, e) in ed.doc.points() {
        let class = e.class().to_ascii_lowercase();
        if class == "light" || class == "light_spot" {
            if let Some(o) = e.vec3("origin") {
                lamps.push(Vec3::from_array(o));
            }
            continue;
        }
        if !class.starts_with("prop_") || e.get("lightingorigin").is_some_and(|v| !v.trim().is_empty()) {
            continue;
        }
        let (Some(model), Some(p)) = (e.get("model"), ents.pick.get(&id)) else { continue };
        props.push(PropIn {
            id,
            class,
            model: crate::vfs::normalize(model),
            world_from_local: crate::editor::ent_transform(e).to_matrix(),
            lo: p.lo,
            hi: p.hi,
        });
    }
    Some(Input { scene: Scene::of(world), props, lamps })
}

/// Source box of a Bevy one.
fn source_box(lo: Vec3, hi: Vec3) -> (Vec3, Vec3) {
    let (a, b) = (crate::litbake::src(lo), crate::litbake::src(hi));
    (a.min(b), a.max(b))
}

/// The engine's lighting point of a model (Source): origin plus `$illumposition`, else the middle of its box.
pub fn engine_point(illum: Option<Vec3>, world_from_local: &Mat4, lo: Vec3, hi: Vec3) -> Vec3 {
    crate::litbake::src(illum.map_or((lo + hi) * 0.5, |ip| world_from_local.transform_point3(ip)))
}

pub fn plan(input: &Input, illum: &dyn Fn(&str) -> Option<Vec3>) -> Plan {
    let mut out = Plan::default();
    for p in &input.props {
        let (lo, hi) = source_box(p.lo, p.hi);
        if p.class == "prop_static" {
            let size = hi - lo;
            let body = size.x <= LAMP_BODY && size.y <= LAMP_BODY;
            if body && input.lamps.iter().any(|l| l.cmpge(lo - Vec3::splat(2.0)).all() && l.cmple(hi + Vec3::splat(2.0)).all()) {
                out.unshadow.push(p.id);
            }
        }
        let at = engine_point(illum(&p.model), &p.world_from_local, p.lo, p.hi);
        if let Some(q) = input.scene.lighting_point(at, lo, hi) {
            out.lift.push((p.id, q));
        }
    }
    out
}

/// `$illumposition` of a model through `vfs`, each file read once.
pub fn illum_reader(vfs: Option<&crate::vfs::Vfs>) -> impl Fn(&str) -> Option<Vec3> + '_ {
    let cache = std::cell::RefCell::new(std::collections::HashMap::<String, Option<Vec3>>::new());
    move |m: &str| *cache.borrow_mut().entry(m.to_string()).or_insert_with(|| vfs.and_then(|v| v.read(m)).and_then(|b| crate::lit::illum_position(&b)))
}

/// What the build's log says about a plan, in plain words; None when it changes nothing.
pub fn say(plan: &Plan) -> Option<String> {
    let mut parts = Vec::new();
    if !plan.lift.is_empty() {
        parts.push(format!(
            "у {} игра берёт свет не из-под воды, не из блока и не из тени, а рядом, где светлее",
            crate::names::count(plan.lift.len(), "модели", "моделей", "моделей")
        ));
    }
    if !plan.unshadow.is_empty() {
        parts.push(format!("у {} корпус больше не заслоняет свою лампу", crate::names::count(plan.unshadow.len(), "фонаря", "фонарей", "фонарей")));
    }
    (!parts.is_empty()).then(|| format!("Свет моделей: {}", parts.join("; ")))
}

/// The compilers' copy of the map with `plan` applied.
pub fn stage(path: &std::path::Path, text: String, plan: &Plan) -> Result<String, String> {
    if plan.lift.is_empty() && plan.unshadow.is_empty() {
        return Ok(text);
    }
    let mut doc = crate::doc::Doc::from_text(path.to_path_buf(), text)?;
    for id in &plan.unshadow {
        if let Some(mut e) = doc.get(*id).cloned() {
            e.set("disableshadows", "1");
            doc.put(*id, Some(e))?;
        }
    }
    for (id, at) in &plan.lift {
        let Some(mut e) = doc.get(*id).cloned() else { continue };
        let name = format!("rh_lighting_{id}");
        // info_lighting lives in the compilers only, for prop_static; a prop that is an entity in the game
        // looks its point up there, so it needs one that is still in the map
        let class = if e.class().eq_ignore_ascii_case("prop_static") { "info_lighting" } else { "info_target" };
        e.set("lightingorigin", name.clone());
        doc.put(*id, Some(e))?;
        let point = crate::doc::Ent {
            kv: vec![("classname".into(), class.into()), ("targetname".into(), name), ("origin".into(), crate::doc::fmt_vec3(at.to_array()))],
            subs: String::new(),
        };
        let nid = doc.alloc_id();
        doc.put(nid, Some(point))?;
    }
    Ok(doc.render())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An axis-aligned brush.
    fn cube(lo: [f64; 3], hi: [f64; 3]) -> Volume {
        let planes = [([1.0, 0.0, 0.0], hi[0]), ([-1.0, 0.0, 0.0], -lo[0]), ([0.0, 1.0, 0.0], hi[1]), ([0.0, -1.0, 0.0], -lo[1]), ([0.0, 0.0, 1.0], hi[2]), ([0.0, 0.0, -1.0], -lo[2])];
        Volume::new(&planes, lo, hi)
    }

    fn scene(water: Vec<Volume>, solid: Vec<Volume>) -> Scene {
        Scene { water, solid, bvh: None, moon: None }
    }

    #[test]
    fn a_boat_lit_from_under_the_water_is_lit_from_over_it() {
        // the pier's water: its surface at -41.5
        let s = scene(vec![cube([-4005.0, -3938.0, -368.0], [-2987.0, 3972.0, -41.538])], vec![]);
        let at = Vec3::new(-2890.0 - 100.0, -786.0, -43.91);
        let q = s.lighting_point(at, at - Vec3::splat(40.0), at + Vec3::splat(40.0)).expect("moved");
        assert_eq!((q.x, q.y), (at.x, at.y));
        assert!((q.z - (-41.538 + LIFT)).abs() < 0.01, "{q:?}");
        // over the water already: left alone
        let dry = Vec3::new(-3164.0, 104.0, -39.71);
        assert_eq!(s.lighting_point(dry, dry - Vec3::splat(40.0), dry + Vec3::splat(40.0)), None);
    }

    #[test]
    fn a_prop_sunk_into_a_block_under_water_comes_out_of_both() {
        let s = scene(vec![cube([0.0, 0.0, -64.0], [512.0, 512.0, 0.0])], vec![cube([0.0, 0.0, -256.0], [512.0, 512.0, -64.0])]);
        let at = Vec3::new(100.0, 100.0, -100.0);
        let q = s.lighting_point(at, at, at).unwrap();
        assert!((q.z - LIFT).abs() < 0.01, "{q:?}");
    }

    #[test]
    fn a_sloped_top_is_followed() {
        // a ramp rising one unit per unit along x, its top at z = x
        let planes = [([-0.70710678, 0.0, 0.70710678], 0.0), ([-1.0, 0.0, 0.0], 0.0), ([1.0, 0.0, 0.0], 100.0), ([0.0, 1.0, 0.0], 100.0), ([0.0, -1.0, 0.0], 0.0), ([0.0, 0.0, -1.0], 0.0)];
        let s = scene(vec![], vec![Volume::new(&planes, [0.0, 0.0, 0.0], [100.0, 100.0, 100.0])]);
        let at = Vec3::new(60.0, 50.0, 10.0);
        let q = s.lighting_point(at, at, at).unwrap();
        assert!((q.z - (60.0 + LIFT)).abs() < 0.05, "{q:?}");
    }

    #[test]
    fn a_lamp_inside_a_slim_prop_takes_its_shadow_off_but_not_a_house_s() {
        let prop = |id: u64, half: f32, h: f32| PropIn {
            id,
            class: "prop_static".into(),
            model: "models/x.mdl".into(),
            world_from_local: Mat4::IDENTITY,
            // Bevy box: y is up
            lo: Vec3::new(-half, 0.0, -half),
            hi: Vec3::new(half, h, half),
        };
        let input = Input { scene: scene(vec![], vec![]), props: vec![prop(1, 12.0, 140.0), prop(2, 400.0, 300.0)], lamps: vec![Vec3::new(0.0, 0.0, 130.0)] };
        let p = plan(&input, &|_| None);
        assert_eq!(p.unshadow, vec![1]);
    }

    #[test]
    fn staged_map_gets_the_lighting_point_and_its_entity() {
        let t = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"7\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"models/woodenboat.mdl\"\n\t\"origin\" \"-2890 -786 -43.91\"\n}\nentity\n{\n\t\"id\" \"8\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/lamp.mdl\"\n\t\"origin\" \"0 0 0\"\n}\n";
        let plan = Plan { lift: vec![(7, Vec3::new(-2890.0, -786.0, -33.5))], unshadow: vec![8] };
        let out = stage(std::path::Path::new("x.vmf"), t.to_string(), &plan).unwrap();
        let d = crate::doc::Doc::from_text("x.vmf".into(), out.clone()).unwrap();
        assert_eq!(d.get(7).and_then(|e| e.get("lightingorigin")), Some("rh_lighting_7"));
        assert_eq!(d.get(8).and_then(|e| e.get("disableshadows")), Some("1"));
        let (_, li) = d.points().find(|(_, e)| e.class() == "info_target").expect("info_target");
        assert_eq!(li.get("targetname"), Some("rh_lighting_7"));
        assert_eq!(li.vec3("origin"), Some([-2890.0, -786.0, -33.5]));
        // nothing to do: the text as it was
        assert_eq!(stage(std::path::Path::new("x.vmf"), t.to_string(), &Plan::default()).unwrap(), t);
    }
}
