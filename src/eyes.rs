//! «Глазами игрока»: the camera stands at a player's eye height on the ground under it and sees with the
//! game's default field of view. Flying keys walk: the height follows the ground, steps up to the
//! engine's step height are climbed, anything taller is a wall the ground search starts below.

use bevy::prelude::*;
use serde_json::json;

use crate::{CamCtl, MainCam};

/// Standing eye height above the feet (Source VEC_VIEW).
pub const EYE: f32 = 64.0;
/// sv_stepsize.
const STEP_UP: f32 = 18.0;
/// Garry's Mod fov_desired 75 is horizontal at 4:3 and kept vertical on wider screens: 2·atan(tan 37.5° · 3/4).
const FOV_V_DEG: f32 = 59.84;

#[derive(Resource, Default)]
pub struct Eyes {
    pub on: bool,
    /// Set by the button, applied in `follow`.
    pub want: Option<bool>,
    /// Feet height found under the camera last frame, Bevy y.
    pub ground: Option<f32>,
}

impl Eyes {
    pub fn json(&self) -> serde_json::Value {
        json!({"on": self.on, "feet_z": self.ground, "eye_height": EYE, "fov_vertical": FOV_V_DEG})
    }
}

pub fn add(app: &mut App) {
    // after the fly keys moved the camera, before anything reads it
    app.init_resource::<Eyes>().add_systems(Update, follow.after(crate::ui::cam_control).before(crate::actions::run_actions));
}

pub fn set(world: &mut World, on: bool) {
    world.resource_mut::<Eyes>().on = on;
    world.resource_mut::<Eyes>().ground = None;
    let fov = if on { FOV_V_DEG } else { world.resource::<crate::settings::Settings>().fov };
    let mut q = world.query_filtered::<&mut Projection, With<MainCam>>();
    for mut p in q.iter_mut(world) {
        if let Projection::Perspective(pp) = &mut *p {
            pp.fov = fov.to_radians();
        }
    }
    if on {
        follow(world);
    }
}

/// Ground under a point: the first surface below `from`, searched from a step's height above the feet.
fn ground_under(world: &World, at: Vec3) -> Option<f32> {
    let ed = world.get_resource::<crate::editor::Editor>()?;
    let o = Vec3::new(at.x, at.y - EYE + STEP_UP + 1.0, at.z);
    ed.world_bvh.ray(o, Vec3::NEG_Y, 20000.0).map(|h| o.y - h.t)
}

fn follow(world: &mut World) {
    if let Some(on) = world.resource_mut::<Eyes>().want.take() {
        set(world, on);
        return;
    }
    if !world.resource::<Eyes>().on || !world.contains_resource::<crate::editor::Editor>() {
        return;
    }
    let Some((cam, tf)) = world.query_filtered::<(Entity, &Transform), With<MainCam>>().iter(world).next().map(|(e, t)| (e, *t)) else { return };
    let last = world.resource::<Eyes>().ground;
    // fast flying up a slope rises more than a step per frame and starts the search inside the ground;
    // nothing under it, or a sudden deep drop, means search again from above
    let mut g = ground_under(world, tf.translation);
    if g.is_none() || last.zip(g).is_some_and(|(l, n)| l - n > 128.0) {
        g = ground_under(world, tf.translation + Vec3::Y * 256.0).or(g);
    }
    let Some(g) = g else { return };
    world.resource_mut::<Eyes>().ground = Some(g);
    let want = g + EYE;
    if (tf.translation.y - want).abs() > 0.01 {
        let mut t = tf;
        t.translation.y = want;
        world.entity_mut(cam).insert(t);
    }
    world.resource_mut::<CamCtl>().vel.y = 0.0;
}
