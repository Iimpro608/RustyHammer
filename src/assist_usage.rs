//! Usage summary of the open map (or a box region): materials with face counts and areas, prop models,
//! entity classes, and counts of blocks, faces and displacement patches.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::assist_scene::{Area, V3, page_list};
use crate::brushes::Brushes;
use crate::editor::{Editor, Ents};
use crate::scene::to_source;
use crate::terrain::Terrain;

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct UsageReq {
    /// Optional box in Source units: [minx, miny, minz, maxx, maxy, maxz].
    #[serde(default, rename = "box")]
    pub area: Option<[f64; 6]>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: Option<usize>,
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn r2(v: f64) -> f64 {
    let r = (v * 100.0).round() / 100.0;
    if r == 0.0 { 0.0 } else { r }
}

fn poly_area(verts: &[V3]) -> f64 {
    if verts.len() < 3 {
        return 0.0;
    }
    let mut sum = [0.0; 3];
    for i in 1..verts.len() - 1 {
        let c = cross(sub(verts[i], verts[0]), sub(verts[i + 1], verts[0]));
        sum[0] += c[0];
        sum[1] += c[1];
        sum[2] += c[2];
    }
    (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt() * 0.5
}

fn tri_area(a: V3, b: V3, c: V3) -> f64 {
    let n = cross(sub(b, a), sub(c, a));
    (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() * 0.5
}

fn mesh_area(pos: &[V3], tris: &[[u32; 3]]) -> f64 {
    tris.iter()
        .filter_map(|t| Some((pos.get(t[0] as usize)?, pos.get(t[1] as usize)?, pos.get(t[2] as usize)?)))
        .map(|(a, b, c)| tri_area(*a, *b, *c))
        .sum()
}

fn bounds_of(pts: &[V3]) -> Option<(V3, V3)> {
    if pts.is_empty() {
        return None;
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

fn thing_bounds(e: &crate::doc::Ent, pick: Option<&crate::editor::PickInfo>) -> (V3, V3) {
    if let Some(p) = pick {
        let m = p.world_from_local;
        let (a, b) = (p.local_min, p.local_max);
        let corners: [V3; 8] = std::array::from_fn(|i| {
            let v = Vec3::new(
                if i & 1 == 0 { a.x } else { b.x },
                if i & 2 == 0 { a.y } else { b.y },
                if i & 4 == 0 { a.z } else { b.z },
            );
            let s = to_source(m.transform_point3(v));
            [s[0] as f64, s[1] as f64, s[2] as f64]
        });
        if let Some(bb) = bounds_of(&corners) {
            return bb;
        }
    }
    let o = e.vec3("origin").map_or([0.0; 3], |v| [v[0] as f64, v[1] as f64, v[2] as f64]);
    (o, o)
}

fn prop_model_path(e: &crate::doc::Ent) -> Option<String> {
    let m = e.get("model")?;
    m.to_ascii_lowercase().ends_with(".mdl").then(|| crate::vfs::normalize(m))
}

pub fn usage(world: &mut World, r: UsageReq) -> ActionResult {
    if !world.contains_resource::<Editor>() {
        return Err("no map is open".into());
    }
    let area = match r.area {
        Some(b) => {
            if b.iter().any(|x| !x.is_finite()) {
                return Err("box: six finite numbers [minx, miny, minz, maxx, maxy, maxz]".into());
            }
            Area::new(Some([b[0], b[1], b[2]]), Some([b[3], b[4], b[5]]), None, None)?
        }
        None => None,
    };
    let offset = r.offset.unwrap_or(0);
    let limit = r.limit.unwrap_or(100).clamp(1, 500);

    let ed = world.resource::<Editor>();
    let brushes = world.get_resource::<Brushes>();
    let terrain = world.get_resource::<Terrain>();
    let ents = world.get_resource::<Ents>();

    let mut blocks = 0usize;
    let mut faces = 0usize;
    let mut displacements = 0usize;
    let mut mats: HashMap<String, (usize, f64)> = HashMap::new();
    let mut models: HashMap<String, usize> = HashMap::new();
    let mut classes: HashMap<String, usize> = HashMap::new();
    let mut seen_brush_ents: HashSet<u64> = HashSet::new();

    for (id, owner) in ed.doc.solids() {
        let Some(text) = ed.doc.solid(id) else { continue };
        let info = brushes.and_then(|b| b.info.get(&id));
        let is_disp = info.map_or_else(|| crate::brushedit::has_disp(text), |i| i.geo.disp);

        if is_disp {
            // Displacement patches come from Terrain when installed; parse directly otherwise.
            if terrain.is_none() {
                if let Some(solid) = crate::brushedit::parse(text) {
                    let (solid_faces, _) = crate::brush::solid_faces(&solid);
                    for f in &solid_faces {
                        let Some(side) = solid.sides.get(f.side_index) else { continue };
                        let Some(disp) = &side.dispinfo else { continue };
                        let (bounds, ar) = match crate::brush::build_disp(f, disp) {
                            Some(d) => (bounds_of(&d.pos), mesh_area(&d.pos, &d.tris)),
                            None => (bounds_of(&f.verts), poly_area(&f.verts)),
                        };
                        if let Some(a) = &area {
                            if !bounds.is_some_and(|(lo, hi)| a.touches(lo, hi)) {
                                continue;
                            }
                        }
                        displacements += 1;
                        faces += 1;
                        let mat = crate::vfs::normalize(&side.material).to_ascii_uppercase();
                        let entry = mats.entry(mat).or_default();
                        entry.0 += 1;
                        entry.1 += ar;
                    }
                }
            }
            continue;
        }

        if let (Some(a), Some(i)) = (&area, info) {
            if !a.touches(i.geo.lo, i.geo.hi) {
                continue;
            }
        }
        let Some(solid) = crate::brushedit::parse(text) else { continue };
        let (solid_faces, _) = crate::brush::solid_faces(&solid);
        if let Some(a) = &area {
            if info.is_none() {
                let pts: Vec<V3> = solid_faces.iter().flat_map(|f| f.verts.iter().copied()).collect();
                if !bounds_of(&pts).is_some_and(|(lo, hi)| a.touches(lo, hi)) {
                    continue;
                }
            }
        }

        blocks += 1;
        if let Some(eid) = owner.entity() {
            if seen_brush_ents.insert(eid) {
                if let Some(kv) = ed.doc.owner_kv(owner) {
                    if let Some((_, cls)) = kv.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case("classname")) {
                        if !cls.is_empty() {
                            *classes.entry(cls.to_ascii_lowercase()).or_default() += 1;
                        }
                    }
                }
            }
        }
        for f in &solid_faces {
            let Some(side) = solid.sides.get(f.side_index) else { continue };
            faces += 1;
            let mat = crate::vfs::normalize(&side.material).to_ascii_uppercase();
            let entry = mats.entry(mat).or_default();
            entry.0 += 1;
            entry.1 += poly_area(&f.verts);
        }
    }

    if let Some(t) = terrain {
        for p in &t.patches {
            if area.is_some_and(|a| !a.touches(p.lo, p.hi)) {
                continue;
            }
            displacements += 1;
            faces += 1;
            let mat = crate::vfs::normalize(&p.material).to_ascii_uppercase();
            let entry = mats.entry(mat).or_default();
            entry.0 += 1;
            entry.1 += mesh_area(&p.pos, &p.tris);
        }
    }

    for (id, e) in ed.doc.points() {
        if ents.is_some_and(|en| en.backstage.contains(&id)) {
            continue;
        }
        if let Some(a) = &area {
            let (lo, hi) = thing_bounds(e, ents.and_then(|en| en.pick.get(&id)));
            if !a.touches(lo, hi) {
                continue;
            }
        }
        let cls = e.class().to_ascii_lowercase();
        if !cls.is_empty() {
            *classes.entry(cls).or_default() += 1;
        }
        if let Some(m) = prop_model_path(e) {
            *models.entry(m).or_default() += 1;
        }
    }

    let mut mat_rows: Vec<(String, usize, f64)> = mats.into_iter().map(|(k, (n, a))| (k, n, a)).collect();
    mat_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.2.total_cmp(&a.2)).then_with(|| a.0.cmp(&b.0)));
    let mat_total = mat_rows.len();
    let (mat_page, mat_next) = page_list(
        mat_rows.into_iter().map(|(name, n, ar)| json!({"name": name, "faces": n, "area": r2(ar)})).collect(),
        offset,
        limit,
    );

    let mut model_rows: Vec<(String, usize)> = models.into_iter().collect();
    model_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let model_total = model_rows.len();
    let (model_page, model_next) = page_list(
        model_rows.into_iter().map(|(name, n)| json!({"name": name, "count": n})).collect(),
        offset,
        limit,
    );

    let mut class_rows: Vec<(String, usize)> = classes.into_iter().collect();
    class_rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let class_total = class_rows.len();
    let (class_page, class_next) = page_list(
        class_rows.into_iter().map(|(name, n)| json!({"name": name, "count": n})).collect(),
        offset,
        limit,
    );

    Ok(json!({
        "box": area.map(|a| [r2(a.lo[0]), r2(a.lo[1]), r2(a.lo[2]), r2(a.hi[0]), r2(a.hi[1]), r2(a.hi[2])]),
        "counts": {
            "blocks": blocks,
            "faces": faces,
            "displacements": displacements,
            "materials": mat_total,
            "models": model_total,
            "classes": class_total,
        },
        "offset": offset,
        "limit": limit,
        "materials": mat_page,
        "models": model_page,
        "classes": class_page,
        "next_offset": {
            "materials": mat_next,
            "models": model_next,
            "classes": class_next,
        },
    }))
}

pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    vec![(
        "scene_usage",
        "Summary of what the open map (or a box region) uses: materials (name, face count, total area in square Source units), prop models (name, count), entity classes (name, count), and total counts of blocks, faces and displacement patches. Lists are sorted by descending count and paged with offset and limit (default 100 per list, at most 500). Omit box to inspect the whole map.",
        json!({
            "type": "object",
            "properties": {
                "box": {
                    "type": "array",
                    "items": {"type": "number"},
                    "minItems": 6,
                    "maxItems": 6,
                    "description": "Optional Source-unit box [minx, miny, minz, maxx, maxy, maxz]."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 500,
                    "description": "Maximum rows per list (default 100, at most 500)."
                },
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "Rows to skip in each list (default 0)."
                }
            },
            "required": [],
            "additionalProperties": false
        }),
    )]
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use super::*;
    use crate::doc::Doc;
    use crate::pick::Bvh;

    fn sample_world() -> World {
        let mut next = 10u64;
        let mut fresh = || {
            next += 1;
            next
        };
        let b1 = crate::brushedit::box_solid([0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "STONE/STONEWALL006A", &mut fresh);
        let b2 = crate::brushedit::box_solid([500.0, 0.0, 0.0], [628.0, 64.0, 32.0], "DEV/DEV_MEASUREGENERIC01B", &mut fresh);
        let vmf = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{b1}{b2}}}\n\
             entity\n{{\n\t\"id\" \"100\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/props_c17/oildrum001.mdl\"\n\t\"origin\" \"32 32 64\"\n\t\"angles\" \"0 0 0\"\n}}\n"
        );
        let doc = Doc::from_text(PathBuf::from("test.vmf"), vmf).unwrap();
        let bvh = Arc::new(Bvh::new(Vec::new()));
        let mut world = World::new();
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: HashSet::new(),
            found: HashMap::new(),
        });
        world.init_resource::<Ents>();
        world
    }

    #[test]
    fn whole_map_counts_materials_models_and_classes() {
        let mut world = sample_world();
        let v = usage(&mut world, UsageReq::default()).unwrap();
        assert!(v["box"].is_null());
        assert_eq!(v["counts"]["blocks"], 2);
        assert_eq!(v["counts"]["faces"], 12);
        assert_eq!(v["counts"]["displacements"], 0);
        assert_eq!(v["counts"]["materials"], 2);
        assert_eq!(v["counts"]["models"], 1);
        assert_eq!(v["counts"]["classes"], 1);

        let mats = v["materials"].as_array().unwrap();
        assert_eq!(mats.len(), 2);
        // Both have 6 faces; the larger area (128x64x32 box = 28672) comes first.
        assert_eq!(mats[0]["name"], "DEV/DEV_MEASUREGENERIC01B");
        assert_eq!(mats[0]["faces"], 6);
        assert!((mats[0]["area"].as_f64().unwrap() - 28672.0).abs() < 1e-6);
        assert_eq!(mats[1]["name"], "STONE/STONEWALL006A");
        assert_eq!(mats[1]["faces"], 6);
        assert!((mats[1]["area"].as_f64().unwrap() - 24576.0).abs() < 1e-6);

        assert_eq!(v["models"], json!([{"name": "models/props_c17/oildrum001.mdl", "count": 1}]));
        assert_eq!(v["classes"], json!([{"name": "prop_static", "count": 1}]));
        assert!(v["next_offset"]["materials"].is_null());
        assert!(v["next_offset"]["models"].is_null());
        assert!(v["next_offset"]["classes"].is_null());
    }

    #[test]
    fn region_box_and_paging() {
        let mut world = sample_world();
        // Box around the first block and the prop only.
        let v = usage(&mut world, UsageReq { area: Some([-10.0, -10.0, -10.0, 100.0, 100.0, 100.0]), ..Default::default() }).unwrap();
        assert_eq!(v["box"], json!([-10.0, -10.0, -10.0, 100.0, 100.0, 100.0]));
        assert_eq!(v["counts"]["blocks"], 1);
        assert_eq!(v["counts"]["faces"], 6);
        assert_eq!(v["materials"], json!([{"name": "STONE/STONEWALL006A", "faces": 6, "area": 24576.0}]));
        assert_eq!(v["models"], json!([{"name": "models/props_c17/oildrum001.mdl", "count": 1}]));
        assert_eq!(v["classes"], json!([{"name": "prop_static", "count": 1}]));

        // Paging over the whole map: limit 1, offset 0 then 1.
        let p0 = usage(&mut world, UsageReq { limit: Some(1), offset: Some(0), ..Default::default() }).unwrap();
        assert_eq!(p0["materials"].as_array().unwrap().len(), 1);
        assert_eq!(p0["materials"][0]["name"], "DEV/DEV_MEASUREGENERIC01B");
        assert_eq!(p0["next_offset"]["materials"], 1);
        assert!(p0["next_offset"]["models"].is_null());

        let p1 = usage(&mut world, UsageReq { limit: Some(1), offset: Some(1), ..Default::default() }).unwrap();
        assert_eq!(p1["materials"].as_array().unwrap().len(), 1);
        assert_eq!(p1["materials"][0]["name"], "STONE/STONEWALL006A");
        assert!(p1["next_offset"]["materials"].is_null());
        assert_eq!(p1["models"].as_array().unwrap().len(), 0);
        assert_eq!(p1["classes"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn terrain_patch_and_errors() {
        let mut empty = World::new();
        assert!(usage(&mut empty, UsageReq::default()).is_err());

        let mut world = sample_world();
        assert!(usage(&mut world, UsageReq { area: Some([f64::NAN, 0.0, 0.0, 1.0, 1.0, 1.0]), ..Default::default() }).is_err());

        let mut patch = crate::terrain::Patch {
            solid: 999,
            side: 0,
            power: 2,
            n: 2,
            material: "nature/grass01".into(),
            pos: vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 100.0, 0.0], [0.0, 100.0, 0.0]],
            tris: vec![[0, 1, 2], [0, 2, 3]],
            ..Default::default()
        };
        patch.bounds();
        let mut t = Terrain::default();
        t.patches.push(patch);
        world.insert_resource(t);

        let v = usage(&mut world, UsageReq::default()).unwrap();
        assert_eq!(v["counts"]["blocks"], 2);
        assert_eq!(v["counts"]["displacements"], 1);
        assert_eq!(v["counts"]["faces"], 13);
        let mats = v["materials"].as_array().unwrap();
        assert_eq!(mats.len(), 3);
        assert_eq!(mats[2]["name"], "NATURE/GRASS01");
        assert_eq!(mats[2]["faces"], 1);
        assert!((mats[2]["area"].as_f64().unwrap() - 10000.0).abs() < 1e-6);
    }

    #[test]
    fn tool_schema_matches_request() {
        let list = tools();
        assert_eq!(list.len(), 1);
        let (name, desc, schema) = &list[0];
        assert_eq!(*name, "scene_usage");
        assert!(!desc.is_empty() && !crate::lang::has_cyrillic(desc));
        assert_eq!(schema["type"], "object");
        let props = schema["properties"].as_object().unwrap();
        for key in props.keys() {
            let mut probe = serde_json::Map::new();
            probe.insert(key.clone(), Value::Null);
            assert!(serde_json::from_value::<UsageReq>(Value::Object(probe)).is_ok(), "{key}");
        }
        let parsed: UsageReq = serde_json::from_value(json!({"box": [0, 0, 0, 10, 20, 30], "limit": 5, "offset": 2})).unwrap();
        assert_eq!(parsed.area, Some([0.0, 0.0, 0.0, 10.0, 20.0, 30.0]));
        assert_eq!(parsed.limit, Some(5));
        assert_eq!(parsed.offset, Some(2));
        assert!(serde_json::from_value::<UsageReq>(json!({"unknown": 1})).is_err());
    }
}
