//! Modular pieces: the kit step read from a piece's size, and a moved piece pulled flush against its neighbours.
//! Boxes are world AABBs in the view's axes (Y up).

use std::collections::HashSet;
use std::sync::Mutex;

use bevy::prelude::*;

use crate::editor::Ents;

/// Steps modular kits are made on, largest first.
const STEPS: [f32; 3] = [256.0, 128.0, 64.0];

/// The kit step of a piece: the largest of 256/128/64 its longest ground side is a whole multiple of.
/// Small things and odd sizes are not kit pieces.
pub fn step_of(lo: Vec3, hi: Vec3) -> Option<f32> {
    let s = hi - lo;
    let long = s.x.max(s.z);
    if long < 56.0 {
        return None;
    }
    STEPS.into_iter().find(|&g| {
        let k = (long / g).round();
        k >= 1.0 && (long - k * g).abs() <= (g * 0.04).max(2.0)
    })
}

#[derive(Clone, Debug, Default)]
pub struct Hit {
    /// Added to the move.
    pub by: Vec3,
    pub step: f32,
    /// Stands against a neighbour, on its floor; it is not dropped onto the surface below afterwards.
    pub against: bool,
    /// Where the faces meet, to draw.
    pub lines: Vec<(Vec3, Vec3)>,
    /// The box where it lands.
    pub lo: Vec3,
    pub hi: Vec3,
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

/// Pulls box `lo..hi` of step `g` flush against the nearest of `around` on each ground axis: face to face, or edges
/// in line with a piece beside it. An axis with no neighbour in reach goes onto the kit grid. With a neighbour it also
/// takes that neighbour's floor height.
pub fn snap(lo: Vec3, hi: Vec3, g: f32, around: &[(Vec3, Vec3)]) -> Hit {
    let reach = (g * 0.3).max(16.0);
    let floor_tol = g * 0.5;
    let mut by = Vec3::ZERO;
    let mut floor: Option<f32> = None;
    let mut lines = Vec::new();
    for (a, o) in [(0usize, 2usize), (2, 0)] {
        let mut best: Option<(f32, f32, (Vec3, Vec3))> = None;
        for (nlo, nhi) in around {
            if (nlo.y - lo.y).abs() > floor_tol {
                continue;
            }
            let side = overlap(lo[o], hi[o], nlo[o], nhi[o]);
            let mut cands: Vec<(f32, f32)> = Vec::new();
            if side > 1.0 {
                // face to face along `a`
                cands.push((nhi[a] - lo[a], nhi[a]));
                cands.push((nlo[a] - hi[a], nlo[a]));
            } else if side > -reach {
                // beside it along `o`: edges in line on `a`
                cands.push((nlo[a] - lo[a], nlo[a]));
                cands.push((nhi[a] - hi[a], nhi[a]));
            }
            for (d, at) in cands {
                if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.0.abs()) {
                    let y = nlo.y;
                    let (s0, s1) = (lo[o].min(nlo[o]), hi[o].max(nhi[o]));
                    let (s0, s1) = if side > 1.0 { (lo[o].max(nlo[o]), hi[o].min(nhi[o])) } else { (s0, s1) };
                    let mut p = Vec3::new(0.0, y, 0.0);
                    let mut q = p;
                    p[a] = at;
                    q[a] = at;
                    p[o] = s0;
                    q[o] = s1;
                    best = Some((d, nlo.y, (p, q)));
                }
            }
        }
        match best {
            Some((d, y, line)) => {
                by[a] = d;
                floor = Some(floor.map_or(y, |f: f32| f.max(y)));
                lines.push(line);
            }
            None => by[a] = (lo[a] / g).round() * g - lo[a],
        }
    }
    if let Some(f) = floor {
        by.y = f - lo.y;
        for l in lines.iter_mut() {
            l.0.y = f + 1.0;
            l.1.y = f + 1.0;
        }
    }
    Hit { by, step: g, against: floor.is_some(), lines, lo: lo + by, hi: hi + by }
}

/// World boxes of models standing near `lo..hi`, without the ids in `skip`.
pub fn around(world: &World, lo: Vec3, hi: Vec3, skip: &HashSet<u64>) -> Vec<(Vec3, Vec3)> {
    let ents = world.resource::<Ents>();
    let hidden = &world.resource::<crate::editor::ViewState>().hidden;
    let pad = Vec3::splat(300.0);
    let (a, b) = (lo - pad, hi + pad);
    ents.pick
        .iter()
        .filter(|(id, p)| p.model.is_some() && !skip.contains(id) && !hidden.contains(id))
        .filter(|(_, p)| p.hi.x >= a.x && p.lo.x <= b.x && p.hi.z >= a.z && p.lo.z <= b.z && p.hi.y >= a.y && p.lo.y <= b.y)
        .map(|(_, p)| (p.lo, p.hi))
        .collect()
}

/// The last snap while something is carried, for drawing and for the control port.
static LAST: Mutex<Option<(Hit, std::time::Instant)>> = Mutex::new(None);

pub fn set_last(h: Option<Hit>) {
    *LAST.lock().unwrap() = h.map(|h| (h, std::time::Instant::now()));
}

/// Kept only while it is renewed every frame: a drag or a placing that stopped leaves nothing behind.
fn current() -> Option<Hit> {
    LAST.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed().as_secs_f32() < 0.25).map(|(h, _)| h.clone())
}

pub fn last_json() -> serde_json::Value {
    match current().as_ref() {
        Some(h) => {
            let (a, b) = (crate::scene::to_source(h.lo), crate::scene::to_source(h.hi));
            let lo: Vec<f32> = (0..3).map(|i| a[i].min(b[i])).collect();
            let hi: Vec<f32> = (0..3).map(|i| a[i].max(b[i])).collect();
            serde_json::json!({"step": h.step, "against": h.against, "lines": h.lines.len(), "lo": lo, "hi": hi})
        }
        None => serde_json::Value::Null,
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct KitLines;

pub fn add(app: &mut App) {
    // seen through the pieces: the seam is where two of them touch
    app.insert_gizmo_config(KitLines, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.add_systems(Update, draw);
}

/// The landing box, and each seam as an upright frame over the face where the pieces meet.
fn draw(mut g: Gizmos<KitLines>) {
    let Some(h) = current() else { return };
    let gold = Color::srgb(0.98, 0.78, 0.30);
    let up = Vec3::Y * (h.hi.y - h.lo.y);
    for (p, q) in &h.lines {
        g.line(*p, *q, gold);
        g.line(*p + up, *q + up, gold);
        g.line(*p, *p + up, gold);
        g.line(*q, *q + up, gold);
    }
    let c = (h.lo + h.hi) * 0.5;
    g.cube(Transform::from_translation(c).with_scale(h.hi - h.lo), Color::srgba(0.98, 0.78, 0.30, 0.45));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(128.0, 128.0, 8.0)), Some(128.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(256.0, 128.0, 16.0)), Some(256.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(192.0, 128.0, 16.0)), Some(64.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(127.0, 100.0, 9.0)), Some(128.0));
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(40.0, 40.0, 40.0)), None);
        assert_eq!(step_of(Vec3::ZERO, Vec3::new(100.0, 10.0, 30.0)), None);
    }

    #[test]
    fn face_to_face_and_floor() {
        // a wall piece 128 long on x, 8 thick on z, standing at x 0..128
        let n = (Vec3::new(0.0, 32.0, 0.0), Vec3::new(128.0, 160.0, 8.0));
        // the moved one ends 20 units short of it along x, 3 off on z, a little high
        let lo = Vec3::new(148.0, 40.0, 3.0);
        let h = snap(lo, lo + Vec3::new(128.0, 128.0, 8.0), 128.0, &[n]);
        assert!(h.against);
        assert_eq!(h.lo, Vec3::new(128.0, 32.0, 0.0));
        assert_eq!(h.lines.len(), 2);
    }

    #[test]
    fn grid_when_alone() {
        let lo = Vec3::new(70.0, 0.0, -100.0);
        let h = snap(lo, lo + Vec3::new(128.0, 64.0, 8.0), 128.0, &[]);
        assert!(!h.against);
        assert_eq!((h.lo.x, h.lo.z), (128.0, -128.0));
        assert_eq!(h.by.y, 0.0);
    }

    #[test]
    fn other_floor_ignored() {
        let n = (Vec3::new(0.0, 300.0, 0.0), Vec3::new(128.0, 428.0, 8.0));
        let lo = Vec3::new(140.0, 0.0, 0.0);
        let h = snap(lo, lo + Vec3::new(128.0, 128.0, 8.0), 128.0, &[n]);
        assert!(!h.against);
    }
}
