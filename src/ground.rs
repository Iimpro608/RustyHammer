//! Where a thing stands when it is set down: the surface straight under its footprint.
//!
//! The probe starts a little above the thing's base, not at its top: from the top of a tree the ray meets
//! the crowns of its neighbours, and from the top of a crate under a roof it meets the roof. Trees and
//! plants never carry anything. A base sunk into a hump is found by looking up from the start point: when
//! the first surface above is terrain, the thing is inside the hill and comes up onto it.

use std::collections::HashSet;

use bevy::prelude::*;

use crate::assets::Lib;
use crate::editor::{Editor, Ents, PickInfo, ViewState};
use crate::layers::Layer;
use crate::pick;

/// Start of the downward probe above the base, as a share of the thing's height, in units.
const LIFT_SHARE: f32 = 0.5;
const LIFT_MIN: f32 = 8.0;
const LIFT_MAX: f32 = 96.0;
/// Footprint samples around the centre: share of the half size, capped (units).
const FOOT_SHARE: f32 = 0.6;
const FOOT_MAX: f32 = 48.0;

/// A model with a face looking up within this of its bottom (a floor ornament, a rug, a paper) would lie in the
/// plane of the floor it is set on, units.
const FLAT_FACE: f32 = 1.0;
/// Such a model is set this far above the surface. Coplanar with the floor it flickers or vanishes under it, here
/// and in the game alike: Source's 24-bit depth with its near plane at 7 units tells surfaces 0.5 apart out to
/// about 7000 units, the editor's far finer. Half a unit is a centimetre, not seen as a gap.
pub const FLAT_LIFT: f32 = 0.5;

/// Lift for a model whose lowest face looking up is `up_face` above its bottom.
pub fn rest_lift(up_face: f32) -> f32 {
    if up_face <= FLAT_FACE { FLAT_LIFT } else { 0.0 }
}

/// Lift of a placed thing's model (0 for markers and models not loaded).
pub fn lift_of(world: &World, id: u64) -> f32 {
    let Some(m) = world.resource::<Ents>().pick.get(&id).and_then(|p| p.model.clone()) else { return 0.0 };
    world.resource::<Lib>().models.get(&m).map_or(0.0, |r| r.info.rest_lift)
}

#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// Height of the surface (Bevy y).
    pub y: f32,
    /// Up-facing normal of the surface under the centre.
    pub normal: Vec3,
}

pub fn lift_for(height: f32) -> f32 {
    (height * LIFT_SHARE).clamp(LIFT_MIN, LIFT_MAX)
}

/// First thing straight down from `o`: world geometry, or a prop that can carry things.
fn down(world: &World, o: Vec3, skip: &HashSet<u64>) -> Option<pick::Hit> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let lib = world.resource::<Lib>();
    let view = world.resource::<ViewState>();
    let d = Vec3::NEG_Y;
    let mut best = ed.world_bvh.ray(o, d, 1e7);
    let inv = Vec3::new(f32::INFINITY, -1.0, f32::INFINITY);
    for (id, p) in &ents.pick {
        if skip.contains(id) || view.hidden.contains(id) || view.culled.contains(id) {
            continue;
        }
        // markers (lights, sounds) and foliage are not floors
        let Some(m) = &p.model else { continue };
        if ents.layer.get(id).copied().unwrap_or(Layer::Other).is_foliage() {
            continue;
        }
        if !(p.lo.x <= o.x && o.x <= p.hi.x && p.lo.z <= o.z && o.z <= p.hi.z && p.lo.y < o.y) {
            continue;
        }
        let Some(t0) = pick::slab(o, inv, p.lo, p.hi) else { continue };
        if best.is_some_and(|b| t0 > b.t) {
            continue;
        }
        if let Some(h) = lib.models.get(m).and_then(|rt| pick::ray_model(&rt.bvh, &p.world_from_local, o, d, 1e7)) {
            if best.is_none_or(|b| h.t < b.t) {
                best = Some(h);
            }
        }
    }
    best
}

/// `o` is inside a hill: the first surface above it within `reach` is the top of a displacement that faces up and
/// whose brush reaches down to `o`. A cave ceiling (a displacement facing down, or one whose brush lies wholly
/// above `o`) is not ground. Distance up and the surface normal there.
pub(crate) fn under_terrain(world: &World, o: Vec3, reach: f32) -> Option<(f32, Vec3)> {
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let terrain = b.terrain()?;
    let t = terrain.ray(o, Vec3::Y, reach)?;
    let w = world.resource::<Editor>().world_bvh.ray(o, Vec3::Y, reach).map(|h| h.t).unwrap_or(f32::MAX);
    if t.t > w + 0.5 {
        return None;
    }
    let s = crate::scene::to_source(o).map(|c| c as f64);
    let top = s[2] + t.t as f64;
    let patches = world.get_resource::<crate::terrain::Terrain>()?;
    let buried = patches.patches.iter().any(|p| {
        p.normal[2] >= 0.5
            && p.height_at(s[0], s[1], top).is_some_and(|z| (z - top).abs() < 1.0)
            && b.info.get(&p.solid).is_some_and(|i| s[2] >= i.geo.lo[2] - 1.0)
    });
    if !buried {
        return None;
    }
    let n = terrain.ray(o + Vec3::Y * (t.t + 1.0), Vec3::NEG_Y, 2.0).map_or(Vec3::Y, |h| h.normal);
    Some((t.t, n))
}

/// Surface under one point, probing down from `start` (Bevy y); `reach` is how far up a buried base looks.
pub fn surface_at(world: &World, x: f32, z: f32, start: f32, reach: f32, skip: &HashSet<u64>) -> Option<Spot> {
    let o = Vec3::new(x, start, z);
    if let Some((up, normal)) = under_terrain(world, o, reach) {
        return Some(Spot { y: start + up, normal });
    }
    let h = down(world, o, skip)?;
    let n = if h.normal.y < 0.0 { -h.normal } else { h.normal };
    Some(Spot { y: start - h.t, normal: n })
}

/// The surface a thing comes to rest on: the highest one under its footprint, ignoring samples that would
/// put it on top of something beside it.
pub fn under(world: &World, id: u64, skip: &HashSet<u64>) -> Option<Spot> {
    let ents = world.resource::<Ents>();
    let p: PickInfo = ents.pick.get(&id)?.clone();
    let foliage = ents.layer.get(&id).copied().unwrap_or(Layer::Other).is_foliage();
    let origin = p.world_from_local.transform_point3(Vec3::ZERO);
    let height = (p.hi.y - p.lo.y).max(1.0);
    let lift = lift_for(height);
    let start = p.lo.y + lift;
    let reach = height.max(64.0);
    // a tree stands on its trunk, which is where its origin is; other things on the middle of their box
    let c = if foliage { Vec2::new(origin.x, origin.z) } else { Vec2::new((p.lo.x + p.hi.x) * 0.5, (p.lo.z + p.hi.z) * 0.5) };
    let centre = surface_at(world, c.x, c.y, start, reach, skip)?;
    if foliage {
        return Some(centre);
    }
    let half = Vec2::new(p.hi.x - p.lo.x, p.hi.z - p.lo.z) * 0.5;
    let r = (half * FOOT_SHARE).min(Vec2::splat(FOOT_MAX));
    let mut feet = vec![Vec2::new(r.x, r.y), Vec2::new(-r.x, r.y), Vec2::new(r.x, -r.y), Vec2::new(-r.x, -r.y)];
    if lift_of(world, id) > 0.0 {
        feet.extend(flat_feet(half));
    }
    let mut y = centre.y;
    for f in feet {
        if let Some(s) = surface_at(world, c.x + f.x, c.y + f.y, start, reach, skip) {
            if s.y > y && s.y - centre.y <= lift {
                y = s.y;
            }
        }
    }
    Some(Spot { y, normal: centre.normal })
}

/// A flat thing lies with all of its underside on the ground, so its edges must not dip into a slope or a hump
/// either: points over its whole footprint (half size `half`) besides the middle ones. A round one does not reach
/// the corners of its box.
fn flat_feet(half: Vec2) -> [Vec2; 8] {
    let (e, d) = (half * 0.95, half * 0.67);
    [Vec2::new(d.x, d.y), Vec2::new(-d.x, d.y), Vec2::new(d.x, -d.y), Vec2::new(-d.x, -d.y), Vec2::new(e.x, 0.0), Vec2::new(-e.x, 0.0), Vec2::new(0.0, e.y), Vec2::new(0.0, -e.y)]
}

/// Where a flat thing with the footprint `lo`..`hi` rests when the surface under its middle is at `base`: the
/// highest surface under the footprint, ignoring any more than a step above `base` (a wall or a thing beside it).
pub fn flat_rest(world: &World, lo: Vec3, hi: Vec3, base: f32, skip: &HashSet<u64>) -> f32 {
    // the placement ghost asks every frame, mostly for the same spot of an unchanged map
    thread_local!(static LAST: std::cell::Cell<Option<([u32; 7], u64, f32)>> = const { std::cell::Cell::new(None) });
    let key = [lo.x, lo.y, lo.z, hi.x, hi.y, hi.z, base].map(f32::to_bits);
    let n = world.resource::<Editor>().revision;
    let cached = skip.is_empty().then(|| LAST.get()).flatten().filter(|(k, c, _)| *k == key && *c == n);
    if let Some((_, _, y)) = cached {
        return y;
    }
    let y = flat_rest_now(world, lo, hi, base, skip);
    if skip.is_empty() {
        LAST.set(Some((key, n, y)));
    }
    y
}

fn flat_rest_now(world: &World, lo: Vec3, hi: Vec3, base: f32, skip: &HashSet<u64>) -> f32 {
    let c = Vec2::new((lo.x + hi.x) * 0.5, (lo.z + hi.z) * 0.5);
    let half = Vec2::new(hi.x - lo.x, hi.z - lo.z) * 0.5;
    let mut y = base;
    for f in flat_feet(half).into_iter().chain([half * FOOT_SHARE, -half * FOOT_SHARE]) {
        if let Some(s) = surface_at(world, c.x + f.x, c.y + f.y, base + LIFT_MIN, 64.0, skip) {
            if s.y > y && s.y - base <= LIFT_MIN {
                y = s.y;
            }
        }
    }
    y
}
