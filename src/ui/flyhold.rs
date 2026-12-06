//! «Двигаться, пока ставишь»: during a drag the right button held and moved turns the view, W A S D fly as
//! always and the wheel brings the view nearer or further; the drag goes on from the new viewpoint. A plain
//! right click, one that leaves the view where it was, drops the drag.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::settings::Settings;

/// A right press is a click, not a look round, when it is this short and the view has not turned by more
/// than a hair nor moved: a quick look round must not drop the drag.
const CLICK_TIME: Duration = Duration::from_millis(900);
const STILL_TURN: f32 = 0.01;
const STILL_MOVE: f32 = 0.5;

#[derive(Default)]
struct Hold {
    /// When, frames since, the view at the press.
    press: Option<(Instant, u32, Transform)>,
    /// The right button came up this frame after a click.
    clicked: bool,
}

static HOLD: Mutex<Hold> = Mutex::new(Hold { press: None, clicked: false });

/// Watches the right button; runs before the drags read it.
pub fn track(buttons: Res<ButtonInput<MouseButton>>, cam: Query<&Transform, With<crate::MainCam>>) {
    let Ok(now) = cam.single().copied() else { return };
    let mut h = HOLD.lock().unwrap();
    h.clicked = false;
    if buttons.just_pressed(MouseButton::Right) {
        h.press = Some((Instant::now(), 0, now));
    } else if let Some(p) = h.press.as_mut() {
        p.1 += 1;
    }
    if buttons.just_released(MouseButton::Right) {
        if let Some((t, frames, was)) = h.press.take() {
            let still = was.rotation.angle_between(now.rotation) < STILL_TURN && was.translation.distance(now.translation) < STILL_MOVE;
            // one slow frame must not turn a click into a hold
            h.clicked = still && (t.elapsed() < CLICK_TIME || frames <= 4);
        }
    }
}

/// The main camera's place and turn.
pub fn view(world: &World) -> Option<Transform> {
    let mut q = world.try_query_filtered::<&Transform, With<crate::MainCam>>()?;
    q.single(world).ok().copied()
}

/// Whether the view has turned or moved since `was`.
pub fn moved(world: &World, was: Option<Transform>) -> bool {
    match (was, view(world)) {
        (Some(a), Some(b)) => a.rotation.angle_between(b.rotation) >= STILL_TURN || a.translation.distance(b.translation) >= STILL_MOVE,
        _ => false,
    }
}

/// On unless switched off in the settings.
pub fn on(world: &World) -> bool {
    world.get_resource::<Settings>().is_none_or(|s| s.move_while_placing)
}

/// The right button came up this frame after a plain click, whatever the setting.
pub fn clicked() -> bool {
    HOLD.lock().unwrap().clicked
}

/// Whether the right button drops the drag in progress this frame: at its press when moving the view
/// during a drag is off, at the release of a plain click when it is on.
pub fn cancels(world: &World) -> bool {
    if on(world) {
        HOLD.lock().unwrap().clicked
    } else {
        world.resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Right)
    }
}

