//! What the tools that place things, cut faces and lay ground tell the grid at the cursor (see
//! [`super::workgrid::Guide`]): the plane each works on, where its steps count from, the step in force and the
//! point that lands on it. Only what the tool itself does not already say by the pointer is measured here.

use bevy::prelude::*;

use super::workgrid::{Frame3, Guide, Look, Note, Sizes, len_text};
use super::{Tool, UiState};
use crate::editor::ViewState;
use crate::scene::to_source;
use crate::things::Mount;

type V3 = [f64; 3];

fn src(v: Vec3) -> V3 {
    to_source(v).map(|x| x as f64)
}

/// The step the placing tools put things on: the chosen one with snapping on, none without. Ctrl does not free them.
fn place_step(v: &ViewState) -> Option<f64> {
    v.snap.then(|| (v.grid as f64).max(1.0))
}

/// The step of the tools that cut faces: Ctrl frees them.
fn face_step(v: &ViewState, ctrl: bool) -> f64 {
    if v.snap && !ctrl { (v.grid as f64).max(1.0) } else { 1.0 }
}

/// `p` on the world's grid of `step` in plan, its height kept.
fn on_grid(p: V3, step: f64) -> V3 {
    [(p[0] / step).round() * step, (p[1] / step).round() * step, p[2]]
}

/// A floor point snapped as the placing tools snap it: level at the floor, the world's grid; the mark only where
/// the thing really stands on the node (a kit piece or one laid against its neighbour moves off it).
pub(crate) fn floor_guide(hit: V3, origin: Option<V3>, step: Option<f64>, grid: f64) -> Guide {
    let Some(st) = step else {
        return Guide::level_at(hit, [0.0; 3], grid, true);
    };
    let q = on_grid(hit, st);
    let mut g = Guide::level_at(q, [0.0; 3], st, false);
    let on = origin.is_none_or(|o| (o[0] - q[0]).abs() < 0.5 && (o[1] - q[1]).abs() < 0.5);
    g.mark = on.then_some(q);
    g.pts.push(hit);
    g
}

/// How high above the floor a thing is hung, when it is not standing on it.
pub(crate) fn height_note(floor: V3, at: V3) -> Option<Note> {
    let h = at[2] - floor[2];
    (h >= 1.0).then(|| Note { a: [at[0], at[1], floor[2]], b: at, text: format!("над полом {}", len_text(h)), line: true })
}

fn hit_now(u: &UiState) -> Option<(V3, V3)> {
    u.hit.filter(|_| !u.over_ui).map(|(p, n)| (src(p), src(n)))
}

/// «Поставить» a model from the catalogue and «Свет»: the ghost follows the floor under the pointer.
pub(crate) fn place(world: &World, _: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    let light = match &u.tool {
        Tool::Place(m) if !m.is_empty() => false,
        Tool::Light => true,
        _ => return None,
    };
    let o = src(u.ghost_origin?);
    let (hit, n) = hit_now(u)?;
    // on a wall a lamp keeps the surface point and a model goes into its opening: no grid there
    if n[2] < 0.7 {
        return None;
    }
    let v = world.resource::<ViewState>();
    let mut g = floor_guide(hit, Some(o), place_step(v), v.block_grid() as f64);
    if light {
        g.notes.extend(height_note([o[0], o[1], hit[2]], o));
    }
    Some(g)
}

/// «Объекты»: a game thing on the floor, a zone with its sizes, a thing hung above the floor with its height.
pub(crate) fn thing(world: &World, _: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    if u.tool != Tool::Thing {
        return None;
    }
    let (o, angles, _) = u.thing.ghost?;
    let (hit, n) = hit_now(u)?;
    let mount = u.thing.mount();
    if n[2] <= 0.7 || matches!(mount, Mount::Wall(_)) {
        return None;
    }
    let o = src(o);
    let v = world.resource::<ViewState>();
    let mut g = floor_guide(hit, Some(o), place_step(v), v.block_grid() as f64);
    match mount {
        Mount::Zone(s) => {
            let k = u.thing.kind();
            let s = if crate::things::mech_of(k).is_some() && u.thing.kind != crate::things::OTHER { crate::things::turned(s, angles[1]) } else { s };
            let (lo, hi) = super::things::zone_box(to_source(u.thing.ghost?.0), s);
            g.sizes = Some(zone_sizes(lo, hi));
        }
        Mount::Above(_) => g.notes.extend(height_note([o[0], o[1], hit[2]], o)),
        _ => {}
    }
    Some(g)
}

pub(crate) fn zone_sizes(lo: V3, hi: V3) -> Sizes {
    Sizes { mid: [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0), yaw: 0.0, size: [0, 1, 2].map(|k| hi[k] - lo[k]), quiet: false, stuck: false }
}

/// The upright plane of a wall a ladder goes up, through its foot, the lines level at whole steps of height
/// from the ground's zero; it goes up by those, from wherever its foot is along the wall.
pub(crate) fn ladder_frame(p0: V3, n: V3) -> Frame3 {
    let l = n[0].hypot(n[1]).max(1e-9);
    let n = [n[0] / l, n[1] / l, 0.0];
    Frame3 { o: [p0[0], p0[1], 0.0], u: [-n[1], n[0], 0.0], v: [0.0, 0.0, 1.0], n }
}

/// «Лестница» dragged up a wall: its height is already said by the pointer.
pub(crate) fn ladder(world: &World, lk: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    if u.tool != Tool::Ladder {
        return None;
    }
    let p = u.ladder.drag.as_ref()?.plan.as_ref()?;
    let f = ladder_frame(p.p0, p.n);
    let step = face_step(world.resource::<ViewState>(), lk.ctrl);
    let mut g = Guide::new(f, vec![p.p0, p.p1], step);
    g.free = step <= 1.0;
    g.mark = Some(f.onto(p.p1));
    Some(g)
}

/// A block face as the face tools see it: lines along its own u and v, which are the world's on a face square to
/// an axis.
pub(crate) fn face_frame(p: &crate::shapecut::Plane) -> Frame3 {
    Frame3 { o: p.at([0.0, 0.0], p.w), u: p.u, v: p.v, n: p.n }
}

/// «Резать»: the line drawn on a face; its length is said by the pointer.
pub(crate) fn clip(world: &World, lk: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    if u.tool != Tool::Clip || u.cutl.stage() >= 2 && !u.cutl.held() {
        return None;
    }
    let c = &u.cutl;
    let face = c.face.as_ref()?;
    let q = c.pointer?;
    face_guide(&face.plane, q, c.a.into_iter().collect(), face_step(world.resource::<ViewState>(), lk.ctrl))
}

/// «Вырезать форму» on a face: the middle or the corners the pointer puts down.
pub(crate) fn shapecut(world: &World, lk: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    if u.tool != Tool::ShapeCut {
        return None;
    }
    let s = &u.shape;
    let face = s.face.as_ref()?;
    let q = s.pointer?;
    let pts = s.centre.into_iter().chain(s.points.iter().copied()).collect();
    face_guide(&face.plane, q, pts, face_step(world.resource::<ViewState>(), lk.ctrl))
}

fn face_guide(plane: &crate::shapecut::Plane, q: [f64; 2], pts: Vec<[f64; 2]>, step: f64) -> Option<Guide> {
    let f = face_frame(plane);
    let at = plane.at(q, plane.w);
    let mut g = Guide::new(f, pts.iter().map(|p| plane.at(*p, plane.w)).chain([at]).collect(), step);
    g.free = step <= 1.0;
    g.mark = Some(at);
    Some(g)
}

/// «Новая земля» put down with the mouse: whole squares of the ground's grid, measured along their sides.
pub(crate) fn ground_add(world: &World, _: &Look) -> Option<Guide> {
    let a = world.get_resource::<crate::groundadd::AddUi>()?;
    if !a.placing {
        return None;
    }
    let gh = a.ghost.as_ref()?;
    let tile = crate::disp_make::TILE;
    let lo = [gh.lo[0], gh.lo[1], gh.z];
    let mut g = Guide::level_at(lo, [0.0; 3], tile, false);
    g.sizes = Some(zone_sizes(lo, [gh.hi[0], gh.hi[1], gh.z]));
    Some(g)
}

/// «Новый рельеф» dragged out: the corner pulled, on the step new ground goes by, and the rectangle's sides.
pub(crate) fn ground_new(world: &World, _: &Look) -> Option<Guide> {
    let d = world.get_resource::<crate::disp_new::TerrainDraw>()?;
    if !d.armed {
        return None;
    }
    let v = world.resource::<ViewState>();
    let step = if v.snap { v.block_grid() as f64 } else { 1.0 };
    let free = step <= 1.0;
    let (Some(s), Some(r)) = (d.start, d.rect) else {
        let c = d.cur?;
        return Some(Guide::level_at(if free { c } else { on_grid(c, step) }, [0.0; 3], step, free));
    };
    let z = s[2];
    // the corner away from where the drag began
    let x = if (s[0] - r[0]).abs() < (s[0] - r[2]).abs() { r[2] } else { r[0] };
    let y = if (s[1] - r[1]).abs() < (s[1] - r[3]).abs() { r[3] } else { r[1] };
    let mut g = Guide::level_at([x, y, z], [0.0; 3], step, free);
    g.sizes = (r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0).then(|| zone_sizes([r[0], r[1], z], [r[2], r[3], z]));
    Some(g)
}

/// A side of a piece of ground dragged out: whole squares; the size is said by the pointer.
pub(crate) fn ground_size(world: &World, _: &Look) -> Option<Guide> {
    let s = world.get_resource::<crate::groundsize::SizeUi>()?;
    let (lo, hi) = s.draft?;
    let z = s.piece.as_ref()?.z[1];
    let f = Frame3::level(z, 0.0, [0.0; 3]);
    Some(Guide::new(f, vec![[lo[0], lo[1], z], [hi[0], hi[1], z]], crate::disp_make::TILE))
}

/// A build area drawn or pulled: it goes by whole units, not by the step, so the grid is only a pale guide, and
/// the box is measured along its edges.
pub(crate) fn cordon(world: &World, _: &Look) -> Option<Guide> {
    let c = world.get_resource::<crate::cordon::CordonUi>()?;
    if !c.edit {
        return None;
    }
    let b = &c.draft.as_ref()?.b;
    let (lo, hi) = (b.lo.map(|x| x as f64), b.hi.map(|x| x as f64));
    // an area reaches down under the ground: the grid lies on the ground under the pointer, inside the box
    let z = world.get_resource::<UiState>().and_then(hit_now).map_or(lo[2], |h| h.0[2].clamp(lo[2], hi[2]));
    let f = Frame3::level(z, 0.0, [0.0; 3]);
    let mut g = Guide::new(f, vec![lo, [hi[0], hi[1], lo[2]]], world.resource::<ViewState>().block_grid() as f64);
    g.free = true;
    g.sizes = Some(zone_sizes(lo, hi));
    Some(g)
}

/// A corner of a standing outline block dragged in its plane; the grid of that plane runs through its corner.
pub(crate) fn outline_edit(world: &World, lk: &Look) -> Option<Guide> {
    let u = world.get_resource::<UiState>()?;
    if u.tool != Tool::Block {
        return None;
    }
    let e = u.outline.edit.as_ref()?;
    let (i, _) = e.drag?;
    let fr = e.frame;
    let f = Frame3 { o: fr.at([0.0, 0.0], e.z1), u: fr.u, v: fr.v, n: fr.n };
    let at = fr.at(*e.pts.get(i)?, e.z1);
    let step = super::blockpts::step(world, lk.ctrl);
    let mut g = Guide::new(f, e.pts.iter().map(|p| fr.at(*p, e.z1)).collect(), step);
    g.free = step < world.resource::<ViewState>().block_grid() as f64;
    g.mark = Some(at);
    Some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
    }

    #[test]
    fn a_thing_is_marked_only_where_it_stands_on_the_node() {
        let g = floor_guide([37.0, -21.0, 100.0], Some([32.0, -16.0, 100.0]), Some(16.0), 16.0);
        assert!(close(g.mark.unwrap(), [32.0, -16.0, 100.0]));
        assert_eq!(g.f.o[2], 100.0);
        assert!(close([g.f.o[0], g.f.o[1], 0.0], [0.0; 3]));
        // pulled against a neighbour, off the node: the grid stays, the mark goes
        let g = floor_guide([37.0, -21.0, 100.0], Some([40.5, -16.0, 100.0]), Some(16.0), 16.0);
        assert!(g.mark.is_none() && !g.free);
        // snapping off: pale, nothing marked, the step shown is the blocks' one
        let g = floor_guide([37.0, -21.0, 100.0], None, None, 32.0);
        assert!(g.free && g.mark.is_none() && g.step == 32.0);
    }

    #[test]
    fn a_hung_thing_says_its_height_over_the_floor() {
        let n = height_note([0.0, 0.0, 10.0], [0.0, 0.0, 74.0]).unwrap();
        assert!(n.text.contains("64 ед.") && n.line);
        assert!(close(n.a, [0.0, 0.0, 10.0]));
        assert!(height_note([0.0, 0.0, 10.0], [0.0, 0.0, 10.4]).is_none());
    }

    #[test]
    fn a_ladder_goes_up_the_plane_of_its_wall() {
        let f = ladder_frame([100.0, 50.0, 30.0], [0.0, -2.0, 0.0]);
        assert!(close(f.n, [0.0, -1.0, 0.0]) && close(f.v, [0.0, 0.0, 1.0]));
        assert!((super::super::workgrid::Frame3::local(&f, [140.0, 50.0, 64.0])[2]).abs() < 1e-9);
        // the height steps count from the ground's zero, not from the foot
        assert!(close(f.snap([100.0, 50.0, 70.0], 16.0), [100.0, 50.0, 64.0]));
    }

    #[test]
    fn a_face_square_to_an_axis_has_the_world_grid() {
        let p = crate::shapecut::Plane::new([1.0, 0.0, 0.0], 48.0);
        let f = face_frame(&p);
        assert!(close(f.o, [48.0, 0.0, 0.0]));
        assert!(close(f.snap([48.0, 21.0, 37.0], 16.0), [48.0, 16.0, 32.0]));
        let g = face_guide(&p, [16.0, 32.0], vec![], 16.0).unwrap();
        assert!(close(g.mark.unwrap(), [48.0, 16.0, 32.0]));
        assert!(face_guide(&p, [16.0, 32.0], vec![], 1.0).unwrap().free);
    }

    #[test]
    fn a_zone_is_measured_along_its_box() {
        let s = zone_sizes([0.0, 0.0, 0.0], [256.0, 128.0, 64.0]);
        assert!(close(s.size, [256.0, 128.0, 64.0]) && close(s.mid, [128.0, 64.0, 32.0]));
    }
}
