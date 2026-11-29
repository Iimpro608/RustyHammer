//! Terrain: the displacement patches of the map as editable grids, their picking, and the «Рельеф» view
//! (each patch tinted, its borders drawn).
//!
//! A patch is one brush side with a `dispinfo` block. Vertex (row r, column c) sits at
//! flat + normal * distance + offset + side normal * elevation, rows running from the start corner along the
//! side's fourth edge, columns along its first edge (see `brush::build_disp`, which this follows).

use std::collections::HashMap;

use bevy::prelude::*;

use crate::brush::{self, V3};
use crate::editor::Editor;
use crate::scene::{to_bevy, to_source};
use crate::MainCam;

pub struct Patch {
    pub solid: u64,
    /// Index of the displaced side in the brush text.
    pub side: usize,
    pub power: u32,
    /// Vertices per row: 2^power + 1.
    pub n: usize,
    pub material: String,
    pub normal: V3,
    pub flat: Vec<V3>,
    pub pos: Vec<V3>,
    pub alpha: Vec<f32>,
    pub tris: Vec<[u32; 3]>,
    pub lo: V3,
    pub hi: V3,
}

impl Patch {
    fn bounds(&mut self) {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in &self.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        self.lo = lo;
        self.hi = hi;
    }

    /// Nearest hit of a Source-space ray on the patch surface.
    pub fn ray(&self, o: V3, d: V3, max_t: f64) -> Option<f64> {
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut t0 = 0.0f64;
        let mut t1 = max_t;
        for k in 0..3 {
            let (a, b) = ((self.lo[k] - 0.5 - o[k]) * inv[k], (self.hi[k] + 0.5 - o[k]) * inv[k]);
            let (a, b) = if a < b { (a, b) } else { (b, a) };
            if a.is_nan() || b.is_nan() {
                if o[k] < self.lo[k] - 0.5 || o[k] > self.hi[k] + 0.5 {
                    return None;
                }
                continue;
            }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
        let mut best: Option<f64> = None;
        for t in &self.tris {
            if let Some(h) = tri_hit(o, d, self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize]) {
                if h > 1e-6 && h < max_t && best.is_none_or(|b| h < b) {
                    best = Some(h);
                }
            }
        }
        best
    }

    /// The four border rows of vertices, each from corner to corner.
    pub fn edges(&self) -> [Vec<usize>; 4] {
        let n = self.n;
        [
            (0..n).collect(),
            (0..n).map(|r| r * n + n - 1).collect(),
            (0..n).map(|c| (n - 1) * n + c).collect(),
            (0..n).map(|r| r * n).collect(),
        ]
    }
}

fn tri_hit(o: V3, d: V3, a: V3, b: V3, c: V3) -> Option<f64> {
    let sub = |x: V3, y: V3| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let cross = |x: V3, y: V3| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let dot = |x: V3, y: V3| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, a);
    let u = dot(s, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(dot(e2, q) * inv)
}

/// The patches of one brush text; none when it has no displaced side or the side is not a quad.
pub fn patches_of(id: u64, text: &str) -> Vec<Patch> {
    let Some(solid) = crate::brushedit::parse(text) else { return vec![] };
    let (faces, _) = brush::solid_faces(&solid);
    let mut out = Vec::new();
    for f in faces {
        let side = &solid.sides[f.side_index];
        let Some(info) = &side.dispinfo else { continue };
        let Some(d) = brush::build_disp(&f, info) else { continue };
        let power = info.power.clamp(1, 4) as u32;
        let mut p = Patch {
            solid: id,
            side: f.side_index,
            power,
            n: (1usize << power) + 1,
            material: crate::vfs::normalize(&side.material),
            normal: f.normal,
            flat: d.flat,
            pos: d.pos,
            alpha: d.alpha,
            tris: d.tris,
            lo: [0.0; 3],
            hi: [0.0; 3],
        };
        p.bounds();
        out.push(p);
    }
    out
}

#[derive(Resource, Default)]
pub struct Terrain {
    pub patches: Vec<Patch>,
    /// Brush id -> indices into `patches`.
    pub by_solid: HashMap<u64, Vec<usize>>,
    pub rev: u64,
}

impl Terrain {
    pub fn build(ed: &Editor) -> Terrain {
        let ids: Vec<(u64, String)> = ed.doc.solids().filter_map(|(id, _)| ed.doc.solid(id).filter(|t| crate::brushedit::has_disp(t)).map(|t| (id, t.to_string()))).collect();
        use rayon::prelude::*;
        let lists: Vec<Vec<Patch>> = ids.par_iter().map(|(id, t)| patches_of(*id, t)).collect();
        let mut t = Terrain { rev: 1, ..Default::default() };
        for p in lists.into_iter().flatten() {
            t.by_solid.entry(p.solid).or_default().push(t.patches.len());
            t.patches.push(p);
        }
        t
    }

    /// Nearest patch hit by a Bevy-space ray: (patch index, distance).
    pub fn pick(&self, o: Vec3, d: Vec3) -> Option<(usize, f32)> {
        let os = to_source(o);
        let ds = to_source(d);
        let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
        let mut best: Option<(usize, f64)> = None;
        for (i, p) in self.patches.iter().enumerate() {
            if let Some(t) = p.ray(os, ds, best.map_or(1e7, |b| b.1)) {
                best = Some((i, t));
            }
        }
        best.map(|(i, t)| (i, t as f32))
    }
}

/// Builds the patch list once the map is on screen.
pub fn install(world: &mut World) {
    let t = Terrain::build(world.resource::<Editor>());
    crate::wlog!("рельеф: {} участков", t.patches.len());
    world.insert_resource(t);
    world.insert_resource(TintState::default());
}

// ------------------------------------------------------------------------------------------ «Рельеф» view

/// The «Рельеф» view: patches tinted and outlined.
#[derive(Resource, Default)]
pub struct TerrainView {
    pub on: bool,
}

#[derive(Resource, Default)]
struct TintState {
    built: Option<u64>,
    ents: Vec<Entity>,
    mat: Option<Handle<StandardMaterial>>,
}

/// Outlines over the ground, also where a hump hides part of the border.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct Borders;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(Borders, GizmoConfig { depth_bias: -0.0005, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<TerrainView>().add_systems(Update, (tint, borders));
}

/// A colour per patch that differs from its neighbours'.
pub fn patch_color(i: usize) -> [f32; 3] {
    let h = (i as u32).wrapping_mul(2_654_435_761) >> 8;
    let hue = (h % 360) as f32;
    let c = Color::hsl(hue, 0.75, 0.55).to_srgba();
    [c.red, c.green, c.blue]
}

/// Lifts the tint off the ground so it does not flicker against the terrain it covers (units).
const TINT_LIFT: f64 = 1.5;

fn tint(world: &mut World) {
    let (on, rev) = match (world.get_resource::<TerrainView>(), world.get_resource::<Terrain>()) {
        (Some(v), Some(t)) => (v.on, t.rev),
        _ => return,
    };
    let built = world.resource::<TintState>().built;
    if on && built == Some(rev) {
        return;
    }
    let old: Vec<Entity> = std::mem::take(&mut world.resource_mut::<TintState>().ents);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.resource_mut::<TintState>().built = None;
    if !on {
        return;
    }
    // one mesh per 4096-unit cell, vertex colours per patch
    let mut cells: HashMap<(i32, i32), crate::scene::Acc> = HashMap::new();
    {
        let t = world.resource::<Terrain>();
        for (i, p) in t.patches.iter().enumerate() {
            let c = crate::scene::cell_of(p.flat[p.flat.len() / 2]);
            let acc = cells.entry(c).or_default();
            let base = acc.pos.len() as u32;
            let col = patch_color(i);
            let mut nrm = vec![[0.0f64; 3]; p.pos.len()];
            for t in &p.tris {
                let nn = brush::tri_normal(p.pos[t[0] as usize], p.pos[t[1] as usize], p.pos[t[2] as usize]);
                for &k in t {
                    for a in 0..3 {
                        nrm[k as usize][a] += nn[a];
                    }
                }
            }
            for (k, v) in p.pos.iter().enumerate() {
                let nn = brush::normalize3(nrm[k]);
                let q = [v[0] + nn[0] * TINT_LIFT, v[1] + nn[1] * TINT_LIFT, v[2] + nn[2] * TINT_LIFT];
                acc.pos.push(to_bevy(q));
                acc.nrm.push(to_bevy(nn));
                acc.uv.push([0.0, 0.0]);
                acc.col.push([col[0], col[1], col[2], 0.38]);
            }
            for t in &p.tris {
                acc.idx.extend_from_slice(&[base + t[0], base + t[1], base + t[2]]);
            }
        }
    }
    let mat = match world.resource::<TintState>().mat.clone() {
        Some(m) => m,
        None => {
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            world.resource_mut::<TintState>().mat = Some(m.clone());
            m
        }
    };
    let mut ents = Vec::new();
    for (_, acc) in cells {
        let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(true));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        ents.push(world.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), Transform::IDENTITY, aabb, TerrainTint)).id());
    }
    let mut st = world.resource_mut::<TintState>();
    st.ents = ents;
    st.built = Some(rev);
}

#[derive(Component)]
pub struct TerrainTint;

/// Patch borders near the camera, following the surface.
fn borders(view: Option<Res<TerrainView>>, t: Option<Res<Terrain>>, cam: Query<&GlobalTransform, With<MainCam>>, mut g: Gizmos<Borders>) {
    let (Some(view), Some(t)) = (view, t) else { return };
    if !view.on {
        return;
    }
    let Ok(cam) = cam.single() else { return };
    let c = to_source(cam.translation());
    let reach = 6000.0f64;
    for (i, p) in t.patches.iter().enumerate() {
        let near = (0..2).all(|k| (c[k] as f64) > p.lo[k] - reach && (c[k] as f64) < p.hi[k] + reach);
        if !near {
            continue;
        }
        let col = patch_color(i);
        let color = Color::srgb(col[0] * 0.5 + 0.5, col[1] * 0.5 + 0.5, col[2] * 0.5 + 0.5);
        for e in p.edges() {
            let pts: Vec<Vec3> = e.iter().map(|&k| {
                let v = p.pos[k];
                Vec3::from_array(to_bevy([v[0], v[1], v[2] + 2.0]))
            }).collect();
            g.linestrip(pts, color);
        }
    }
}
