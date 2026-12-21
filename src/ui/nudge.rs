//! Arrow keys move what is selected by one step: ← → across the view, ↑ ↓ away from and toward the camera,
//! Page Up / Page Down up and down. Each press is one undo step. A key given to a command in the settings keeps
//! its command.

use bevy::prelude::*;

use super::{Tool, UiState};
use crate::MainCam;
use crate::actions::{Action, Actions};
use crate::editor::{Selection, ViewState};

const KEYS: [KeyCode; 6] = [KeyCode::ArrowLeft, KeyCode::ArrowRight, KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::PageUp, KeyCode::PageDown];

/// The map axis nearest to a direction on the ground, one unit long; a direction straight up or down has none.
fn ground_axis(d: [f32; 3]) -> Option<[f64; 3]> {
    if d[0].abs() < 1e-3 && d[1].abs() < 1e-3 {
        return None;
    }
    Some(if d[0].abs() >= d[1].abs() { [d[0].signum() as f64, 0.0, 0.0] } else { [0.0, d[1].signum() as f64, 0.0] })
}

/// How far a key moves the selection, in map units, for a camera whose right and forward are given in map axes.
/// A camera looking straight down goes by its up for «away».
pub fn delta(key: KeyCode, right: [f32; 3], forward: [f32; 3], up: [f32; 3], step: f64) -> Option<[f64; 3]> {
    let away = ground_axis(forward).or_else(|| ground_axis(up))?;
    // across the view is the other ground axis, so the two never pick the same one at 45°
    let side = if away[0] != 0.0 { [0.0, if right[1] < 0.0 { -1.0 } else { 1.0 }, 0.0] } else { [if right[0] < 0.0 { -1.0 } else { 1.0 }, 0.0, 0.0] };
    let (dir, sign) = match key {
        KeyCode::ArrowRight => (side, 1.0),
        KeyCode::ArrowLeft => (side, -1.0),
        KeyCode::ArrowUp => (away, 1.0),
        KeyCode::ArrowDown => (away, -1.0),
        KeyCode::PageUp => ([0.0, 0.0, 1.0], 1.0),
        KeyCode::PageDown => ([0.0, 0.0, 1.0], -1.0),
        _ => return None,
    };
    Some(dir.map(|c| c * sign * step + 0.0))
}

/// The same over a flat view: ← → along its across axis, ↑ ↓ along its up axis.
pub fn flat_delta(key: KeyCode, (h, v, _): (usize, usize, usize), step: f64) -> Option<[f64; 3]> {
    let (k, sign) = match key {
        KeyCode::ArrowRight => (h, 1.0),
        KeyCode::ArrowLeft => (h, -1.0),
        KeyCode::ArrowUp => (v, 1.0),
        KeyCode::ArrowDown => (v, -1.0),
        KeyCode::PageUp => (2, 1.0),
        KeyCode::PageDown => (2, -1.0),
        _ => return None,
    };
    let mut d = [0.0; 3];
    d[k] = sign * step;
    Some(d)
}

pub fn apply(world: &mut World) {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let Some(key) = KEYS.iter().copied().find(|k| keys.just_pressed(*k)) else { return };
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    // a button held is a drag of some kind (a frame, a 2D view, a handle): the keys leave it alone
    if world.resource::<ButtonInput<MouseButton>>().get_pressed().next().is_some() {
        return;
    }
    let flat = world.resource::<UiState>().flat_axes();
    {
        let u = world.resource::<UiState>();
        if !(matches!(u.tool, Tool::Select | Tool::Move) || (flat.is_some() && u.tool == Tool::Block)) || u.typing || u.text_typing || u.popup_open || u.extra.ctx.is_some() || u.extra.confirm_delete.is_some() || u.browser.big || u.overlay.pick.is_some() || u.hd.drag.is_some() || u.grips.busy() || u.drag.is_some() || u.flying {
            return;
        }
        let kc = super::key_ctx(u, world.resource::<ViewState>(), world.resource::<crate::settings::Settings>());
        if crate::cmds::resolve(&kc, &crate::cmds::Key { code: key, ctrl, shift, alt }).is_some() {
            return;
        }
    }
    let blocks = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
    let things = !world.resource::<Selection>().ids.is_empty();
    if !blocks && !things {
        world.resource_mut::<Actions>().last_ui = Some("Стрелки двигают выбранное: сначала выберите вещь или блок".into());
        return;
    }
    let cam = {
        let mut q = world.query_filtered::<&GlobalTransform, With<MainCam>>();
        q.single(world).ok().copied()
    };
    let Some(cam) = cam else { return };
    let src = |v: Vec3| crate::scene::to_source(v);
    let step = world.resource::<ViewState>().move_step(ctrl) as f64;
    let d = match flat {
        Some(axes) => flat_delta(key, axes, step),
        None => delta(key, src(*cam.right()), src(*cam.forward()), src(*cam.up()), step),
    };
    let Some(d) = d else { return };
    let mut a = world.resource_mut::<Actions>();
    if blocks {
        a.push(Action::Brush(crate::brushes::BrushReq { op: "move".into(), delta: Some(d), ..Default::default() }));
    } else {
        a.push(Action::Move { ids: None, delta: Some(d.map(|c| c as f32)), to: None });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrows_go_one_unit_along_the_nearest_map_axis() {
        // looking along +y, right is +x
        let (r, f, u) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(delta(KeyCode::ArrowRight, r, f, u, 1.0), Some([1.0, 0.0, 0.0]));
        assert_eq!(delta(KeyCode::ArrowLeft, r, f, u, 1.0), Some([-1.0, 0.0, 0.0]));
        assert_eq!(delta(KeyCode::ArrowUp, r, f, u, 1.0), Some([0.0, 1.0, 0.0]));
        assert_eq!(delta(KeyCode::ArrowDown, r, f, u, 1.0), Some([0.0, -1.0, 0.0]));
        assert_eq!(delta(KeyCode::PageUp, r, f, u, 1.0), Some([0.0, 0.0, 1.0]));
        assert_eq!(delta(KeyCode::PageDown, r, f, u, 16.0), Some([0.0, 0.0, -16.0]));
    }

    #[test]
    fn a_slanted_camera_picks_the_nearer_axis_and_a_camera_looking_down_its_up() {
        let r = [0.8, -0.6, 0.0];
        let f = [0.5, 0.6, -0.6];
        assert_eq!(delta(KeyCode::ArrowRight, r, f, [0.0, 0.0, 1.0], 1.0), Some([1.0, 0.0, 0.0]));
        assert_eq!(delta(KeyCode::ArrowUp, r, f, [0.0, 0.0, 1.0], 1.0), Some([0.0, 1.0, 0.0]));
        // at exactly 45° the two keys still take different axes
        let (r45, f45) = ([0.7071, -0.7071, 0.0], [0.7071, 0.7071, 0.0]);
        let (a, b) = (delta(KeyCode::ArrowUp, r45, f45, [0.0, 0.0, 1.0], 1.0).unwrap(), delta(KeyCode::ArrowRight, r45, f45, [0.0, 0.0, 1.0], 1.0).unwrap());
        assert!(a[0] * b[0] + a[1] * b[1] == 0.0, "{a:?} {b:?}");
        // straight down, the top of the screen toward -x
        assert_eq!(delta(KeyCode::ArrowUp, [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], 1.0), Some([-1.0, 0.0, 0.0]));
    }
}
