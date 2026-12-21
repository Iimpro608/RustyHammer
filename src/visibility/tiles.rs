//! Conservative main-view rejection before Bevy builds indirect instance batches.
//! Only a whole tile covered by one opaque face is an occluder. A hole, a near
//! plane crossing or a partial tile always errs on the side of drawing more.
use super::*;
use crate::brushes::WorldChunk;
use bevy::camera::{primitives::Aabb, visibility::VisibleEntities};
use bevy::mesh::{Indices, VertexAttributeValues};

const W: usize = 80;
const H: usize = 45;
const GRID: Vec2 = Vec2::new(W as f32, H as f32);

struct Depth(Vec<f32>);

impl Default for Depth {
    fn default() -> Self {
        Self(vec![f32::INFINITY; W * H])
    }
}

impl Depth {
    // The world mesher emits convex triangle fans. Preserve each fan's
    // outline so tiles on the internal diagonals still count as covered.
    fn draw(&mut self, mesh: &Mesh, clip: Mat4, far: f32) {
        let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return;
        };
        let Some(Indices::U32(indices)) = mesh.indices() else {
            return;
        };
        let mut i = 0;
        while i + 2 < indices.len() {
            let start = i;
            i += 3;
            while i + 2 < indices.len()
                && indices[i] == indices[start]
                && indices[i + 1] == indices[i - 1]
            {
                i += 3;
            }
            let count = (i - start) / 3 + 2;
            if count > 16 {
                continue;
            }
            let mut poly = [Vec2::ZERO; 16];
            let mut depth = 0.0_f32;
            for (k, dest) in poly[..count].iter_mut().enumerate() {
                let j = if k < 2 {
                    start + k
                } else {
                    start + 3 * (k - 2) + 2
                };
                let v = clip * Vec3::from_array(pos[indices[j] as usize]).extend(1.0);
                if !v.is_finite() || v.w <= 0.0 || v.z <= 0.0 || v.z >= v.w || v.w >= far {
                    depth = f32::INFINITY;
                    break;
                }
                *dest = (v.truncate().truncate() / v.w + Vec2::ONE) * (GRID * 0.5);
                depth = depth.max(v.w);
            }
            if depth.is_finite() {
                self.cover(&poly[..count], depth);
            }
        }
    }

    fn cover(&mut self, poly: &[Vec2], depth: f32) {
        let lo = poly
            .iter()
            .copied()
            .fold(GRID, Vec2::min)
            .max(Vec2::ZERO)
            .ceil();
        let hi = poly
            .iter()
            .copied()
            .fold(Vec2::ZERO, Vec2::max)
            .min(GRID)
            .floor();
        if lo.x >= hi.x || lo.y >= hi.y {
            return;
        }
        let sign = (poly[1] - poly[0]).perp_dot(poly[2] - poly[0]).signum();
        let mut edges = [Vec3::ZERO; 16];
        for (k, &a) in poly.iter().enumerate() {
            let n = (poly[(k + 1) % poly.len()] - a).perp() * sign;
            // Minimum of the half-plane equation at the four corners, with a
            // small extra inset for precision and subpixel rasterization.
            let bias = -n.dot(a) + n.min(Vec2::ZERO).element_sum() - 0.02 * n.abs().element_sum();
            edges[k] = n.extend(bias);
        }
        for y in lo.y as usize..hi.y as usize {
            for x in lo.x as usize..hi.x as usize {
                let old = &mut self.0[y * W + x];
                if *old > depth
                    && edges[..poly.len()]
                        .iter()
                        .all(|e| e.x * x as f32 + e.y * y as f32 + e.z > 0.0)
                {
                    *old = depth;
                }
            }
        }
    }

    fn hidden(&self, clip: Mat4, bounds: &Aabb, far: f32) -> bool {
        let p = clip * Vec3::from(bounds.center).extend(1.0);
        let half = bounds.half_extents;
        let r =
            clip.x_axis.abs() * half.x + clip.y_axis.abs() * half.y + clip.z_axis.abs() * half.z;
        let a = p - r;
        let b = p + r;
        if !a.is_finite() || !b.is_finite() || a.w <= 0.0 {
            return false;
        }
        if a.w > far + 1.0 {
            return true;
        }
        // Interval division bounds the projected box even for rotated and mirrored models.
        let low = a.truncate().truncate();
        let high = b.truncate().truncate();
        let lo = ((low / a.w).min(low / b.w) + Vec2::ONE) * (GRID * 0.5);
        let hi = ((high / a.w).max(high / b.w) + Vec2::ONE) * (GRID * 0.5);
        let x0 = lo.x.max(0.0) as usize;
        let x1 = hi.x.ceil().min(W as f32) as usize;
        let y0 = lo.y.max(0.0) as usize;
        let y1 = hi.y.ceil().min(H as f32) as usize;
        x0 < x1
            && y0 < y1
            && (y0..y1).all(|y| {
                self.0[y * W + x0..y * W + x1]
                    .iter()
                    .all(|z| *z + 1.0 < a.w)
            })
    }
}

#[derive(Resource, Default)]
struct Cache {
    key: Option<(Mat4, f32)>,
    walls: Vec<(Entity, AssetId<Mesh>)>,
    depth: Depth,
    rejected: usize,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Cache>()
        .add_systems(PostUpdate, filter.after(VisibilitySystems::CheckVisibility));
}

pub(super) fn rejected(world: &World) -> usize {
    world.get_resource::<Cache>().map_or(0, |c| c.rejected)
}

fn filter(
    mut camera: Query<
        (&Camera, &GlobalTransform, &Projection, &mut VisibleEntities),
        With<MainCam>,
    >,
    chunks: Query<
        (
            Entity,
            &WorldChunk,
            &Mesh3d,
            &MeshMaterial3d<WfMaterial>,
            &InheritedVisibility,
            &GlobalTransform,
            &Aabb,
        ),
        Without<RenderLayers>,
    >,
    parts: Query<(&GlobalTransform, &Aabb), With<StaticPart>>,
    meshes: Res<Assets<Mesh>>,
    materials: Res<Assets<WfMaterial>>,
    lit: Res<crate::lit::Lit>,
    mut cache: ResMut<Cache>,
    mut scratch: Local<Vec<(Entity, AssetId<Mesh>)>>,
) {
    let Ok((cam, transform, Projection::Perspective(_), mut list)) = camera.single_mut() else {
        return;
    };
    let clip = cam.clip_from_view() * transform.to_matrix().inverse();
    let far = lit
        .farz
        .filter(|_| lit.mode != crate::lit::Mode::Flat)
        .unwrap_or(f32::INFINITY);
    let eye = transform.translation();
    let cache = &mut *cache;
    scratch.clear();
    for (e, key, mesh, mat, visible, tf, aabb) in &chunks {
        if !visible.get() || key.0.2 || *tf != GlobalTransform::IDENTITY {
            continue;
        }
        let delta = (eye - Vec3::from(aabb.center)).abs() - Vec3::from(aabb.half_extents);
        if delta.max_element() > 2500.0 {
            continue;
        }
        if materials
            .get(&mat.0)
            .is_some_and(|m| m.mode == AlphaMode::Opaque && m.params.flags.x == 0.0)
        {
            scratch.push((e, mesh.0.id()));
        }
    }
    let dirty = cache.key != Some((clip, far)) || *scratch != cache.walls;
    if dirty {
        cache.depth.0.fill(f32::INFINITY);
        for &(_, id) in scratch.iter() {
            if let Some(mesh) = meshes.get(id) {
                cache.depth.draw(mesh, clip, far);
            }
        }
        cache.key = Some((clip, far));
        std::mem::swap(&mut *scratch, &mut cache.walls);
    }
    let visible = list.get_mut(TypeId::of::<Mesh3d>());
    let count = visible.len();
    visible.retain(|&id| {
        let Ok((tf, bounds)) = parts.get(id) else {
            return true;
        };
        !cache.depth.hidden(clip * tf.to_matrix(), bounds, far)
    });
    cache.rejected = count - visible.len();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holes_edges_and_nearer_geometry_stay_visible() {
        let mut d = Depth::default();
        let clip = Mat4::perspective_infinite_reverse_rh(1.0, 1.0, 1.0);
        let bounds = Aabb::from_min_max(Vec3::splat(-1.0), Vec3::ONE);
        let wall = [
            Vec2::new(18., 8.),
            Vec2::new(62., 8.),
            Vec2::new(62., 36.),
            Vec2::new(18., 36.),
        ];
        d.cover(&wall, 10.0);
        let behind = clip * Mat4::from_translation(Vec3::NEG_Z * 20.0);
        assert!(d.hidden(behind, &bounds, f32::INFINITY));
        assert!(!d.hidden(
            clip * Mat4::from_translation(Vec3::NEG_Z * 8.0),
            &bounds,
            f32::INFINITY
        ));
        assert!(!d.hidden(clip, &bounds, f32::INFINITY));
        assert!(!d.hidden(
            behind * Mat4::from_translation(Vec3::X * 6.0),
            &bounds,
            f32::INFINITY
        ));
        d.0[22 * W + 40] = f32::INFINITY;
        assert!(!d.hidden(behind, &bounds, f32::INFINITY));
    }
}
