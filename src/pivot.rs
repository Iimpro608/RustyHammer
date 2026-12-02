//! The turning point. With the turn rings shown, Alt+click on a corner or a surface puts it there (a corner of
//! the selection near the click wins); a small cross marks it; Esc puts it back in the middle.

use std::sync::Mutex;

use bevy::prelude::*;

use crate::scene::{to_bevy32, to_source};

/// The things and blocks it was set for, and the point (Bevy space).
static PIVOT: Mutex<Option<(Vec<u64>, Vec<u64>, Vec3)>> = Mutex::new(None);

/// A corner this near the click (units) takes the point.
const SNAP: f32 = 24.0;

fn keys(world: &World) -> (Vec<u64>, Vec<u64>) {
    let things = world.get_resource::<crate::editor::Selection>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    let blocks = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    (things, blocks)
}

/// The chosen point, while the selection is the one it was chosen for.
pub fn get(world: &World) -> Option<Vec3> {
    let p = PIVOT.lock().ok()?.clone()?;
    let (t, b) = keys(world);
    (p.0 == t && p.1 == b).then_some(p.2)
}

/// Puts the turning point at `hit` (Bevy), or at the selection's corner nearest to it.
pub fn set(world: &mut World, hit: Vec3) -> Vec3 {
    let (things, blocks) = keys(world);
    let mut corners: Vec<Vec3> = Vec::new();
    {
        let ed = world.resource::<crate::editor::Editor>();
        for id in blocks.iter().take(64) {
            if let Some(t) = ed.doc.solid(*id) {
                corners.extend(crate::reshape::corners(t).into_iter().map(|c| Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32]))));
            }
        }
        if let Some(ents) = world.get_resource::<crate::editor::Ents>() {
            for id in things.iter().take(64) {
                let Some(p) = ents.pick.get(id) else { continue };
                let (a, b) = (p.lo, p.hi);
                for k in 0..8 {
                    corners.push(Vec3::new(if k & 1 == 0 { a.x } else { b.x }, if k & 2 == 0 { a.y } else { b.y }, if k & 4 == 0 { a.z } else { b.z }));
                }
            }
        }
    }
    let at = corners.into_iter().filter(|c| c.distance(hit) <= SNAP).min_by(|a, b| a.distance(hit).total_cmp(&b.distance(hit))).unwrap_or_else(|| {
        let s = to_source(hit);
        Vec3::from_array(to_bevy32([s[0].round(), s[1].round(), s[2].round()]))
    });
    if !blocks.is_empty() {
        let s = to_source(at);
        let src = [s[0] as f64, s[1] as f64, s[2] as f64];
        crate::brushes::set_turn_pivot(world, Some(src));
    }
    if let Ok(mut p) = PIVOT.lock() {
        *p = Some((things, blocks, at));
    }
    at
}

/// Another map is open.
pub fn forget() {
    if let Ok(mut p) = PIVOT.lock() {
        *p = None;
    }
}

/// Back to the middle; false when no point was chosen.
pub fn clear(world: &mut World) -> bool {
    let had = PIVOT.lock().ok().and_then(|mut p| p.take()).is_some();
    if had {
        crate::brushes::set_turn_pivot(world, None);
    }
    had
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct PivotLines;

fn draw(world: &mut World) {
    // Esc puts the point back in the middle whatever tool the key also speaks to
    let esc = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.just_pressed(KeyCode::Escape));
    if esc && world.contains_resource::<crate::brushes::BrushSel>() {
        clear(world);
    }
    let p = if world.contains_resource::<crate::editor::Selection>() { get(world) } else { None };
    world.resource_mut::<Drawn>().0 = p;
}

#[derive(Resource, Default)]
struct Drawn(Option<Vec3>);

fn paint(mut g: Gizmos<PivotLines>, d: Res<Drawn>) {
    let Some(p) = d.0 else { return };
    let c = Color::srgb(1.0, 0.85, 0.2);
    let s = 10.0;
    g.line(p - Vec3::X * s, p + Vec3::X * s, c);
    g.line(p - Vec3::Y * s, p + Vec3::Y * s, c);
    g.line(p - Vec3::Z * s, p + Vec3::Z * s, c);
}

pub fn add(app: &mut App) {
    app.insert_gizmo_config(PivotLines, GizmoConfig { depth_bias: -1.0, ..default() });
    app.init_resource::<Drawn>().add_systems(Update, (draw, paint).chain().after(crate::actions::run_actions));
}

pub fn status(world: &World) -> serde_json::Value {
    serde_json::json!(get(world).map(|p| to_source(p)))
}
