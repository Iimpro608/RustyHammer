//! Frames only when something changes. Winit sleeps between input events; a frame that has work in
//! flight (loading, a queued command, a job thread, keys held, the camera gliding) asks for the next
//! one, and so does egui when it animates. The control port wakes the loop itself.
//!
//! Work that finishes on a thread nobody here knows about is picked up by the wake-up below at the
//! latest, and every busy frame keeps the editor drawing for a short while after it.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::RequestRedraw;
use bevy::winit::{EventLoopProxy, EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent};

/// Longest sleep with the window focused: timers (autosave, file watching) still tick.
const FOCUSED_WAIT: Duration = Duration::from_millis(250);
const UNFOCUSED_WAIT: Duration = Duration::from_secs(1);
/// With a moving picture in the map the focused window draws this often: smooth enough for a slow flow.
const MOVING_WAIT: Duration = Duration::from_millis(33);
/// Frames keep coming this long after the last busy one.
const AFTERGLOW: Duration = Duration::from_millis(400);

/// The last frame asked for the next one; a frame after a sleep is not a slow frame.
pub static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

static PROXY: OnceLock<Mutex<EventLoopProxy<WinitUserEvent>>> = OnceLock::new();

/// Runs a frame soon; for threads outside the schedule (the control port).
pub fn wake() {
    if let Some(p) = PROXY.get() {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(WinitUserEvent::WakeUp);
        }
    }
}

/// `WF_CONTINUOUS=1` draws every frame as before, for comparing.
pub fn add(app: &mut App) {
    if std::env::var("WF_CONTINUOUS").is_ok_and(|v| v == "1") {
        return;
    }
    app.insert_resource(WinitSettings { focused_mode: UpdateMode::reactive(FOCUSED_WAIT), unfocused_mode: UpdateMode::reactive_low_power(UNFOCUSED_WAIT) })
        .init_resource::<Awake>()
        .add_systems(Startup, keep_proxy)
        .add_systems(PreUpdate, quiet_modifiers.after(bevy_egui::EguiPreUpdateSet::ProcessInput).before(bevy_egui::EguiPreUpdateSet::BeginPass))
        .add_systems(Last, (keep_awake, moving_pace));
}

/// A picture that flows or turns needs frames while nothing else happens; the map is looked through twice a second.
fn moving_pace(
    mats: Res<Assets<crate::render::WfMaterial>>,
    shown: Query<(&MeshMaterial3d<crate::render::WfMaterial>, &ViewVisibility)>,
    mut settings: ResMut<WinitSettings>,
    mut last: Local<Option<Instant>>,
) {
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) {
        return;
    }
    *last = Some(Instant::now());
    // only what the camera draws: a moving texture taken off its last face still sits in the cache, one behind the camera moves nobody
    let moving_ids: Vec<_> = mats.iter().filter(|(_, m)| m.params.motion.truncate() != Vec3::ZERO || m.params.anim.x > 1.0).map(|(id, _)| id).collect();
    let moving = !moving_ids.is_empty() && shown.iter().any(|(h, v)| v.get() && moving_ids.contains(&h.0.id()));
    let want = UpdateMode::reactive(if moving { MOVING_WAIT } else { FOCUSED_WAIT });
    if settings.focused_mode != want {
        settings.focused_mode = want;
    }
}

#[derive(Resource)]
struct Awake(Instant, bevy::ecs::message::MessageCursor<RequestRedraw>);

impl Default for Awake {
    fn default() -> Self {
        Self(Instant::now(), Default::default())
    }
}

/// bevy_egui reports the modifier keys every frame, and egui repaints on any event: the editor would
/// never sleep. Only a change of them is passed on; egui keeps the last state itself.
fn quiet_modifiers(mut q: Query<(Entity, &mut bevy_egui::EguiInput)>, mut last: Local<bevy::platform::collections::HashMap<Entity, bevy_egui::egui::Modifiers>>) {
    for (e, mut input) in q.iter_mut() {
        let prev = last.get(&e).copied();
        let mut seen = prev;
        input.0.events.retain(|ev| match ev {
            bevy_egui::egui::Event::ModifiersChanged(m) => {
                let keep = seen != Some(*m);
                seen = Some(*m);
                keep
            }
            _ => true,
        });
        if let Some(m) = seen {
            last.insert(e, m);
        }
    }
}

fn keep_proxy(proxy: Option<Res<EventLoopProxyWrapper>>) {
    if let Some(p) = proxy {
        let _ = PROXY.set(Mutex::new((**p).clone()));
    }
}

/// Frames per reason since the last `perf reset`, for finding what keeps the editor drawing.
pub static REASONS: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

fn count(r: &str) {
    if let Ok(mut v) = REASONS.lock() {
        match v.iter_mut().find(|(k, _)| k == r) {
            Some(e) => e.1 += 1,
            None => v.push((r.to_string(), 1)),
        }
    }
}

fn keep_awake(world: &mut World) {
    match busy(world) {
        Some(r) => {
            count(r);
            world.resource_mut::<Awake>().0 = Instant::now();
        }
        None if world.resource::<Awake>().0.elapsed() < AFTERGLOW => count("afterglow"),
        None => {
            let asked = world.resource_scope(|world, mut a: Mut<Awake>| a.1.read(world.resource::<Messages<RequestRedraw>>()).count());
            let focused = world.query::<&Window>().iter(world).any(crate::input::in_front);
            if asked > 0 {
                count("egui asked");
            } else {
                count(if focused { "woken, focused" } else { "woken, unfocused" });
            }
        }
    }
    let go = world.resource::<Awake>().0.elapsed() < AFTERGLOW;
    ASKED.store(go, std::sync::atomic::Ordering::Relaxed);
    if go {
        world.write_message(RequestRedraw);
        // a window that is not shown never gets its redraw, so winit would sleep out the whole wait
        if world.query::<&Window>().iter(world).all(|w| !w.visible) {
            wake();
        }
    }
}

fn busy(world: &World) -> Option<&'static str> {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let buttons = world.resource::<ButtonInput<MouseButton>>();
    if keys.get_pressed().next().is_some() || buttons.get_pressed().next().is_some() || keys.get_just_released().next().is_some() || buttons.get_just_released().next().is_some() {
        return Some("keys");
    }
    if world.resource::<crate::CamCtl>().vel != Vec3::ZERO {
        return Some("camera");
    }
    if !world.resource::<crate::Loaded>().done {
        return Some("loading");
    }
    if crate::settings::PICKING.load(std::sync::atomic::Ordering::Relaxed) {
        return Some("preset pick");
    }
    if world.resource::<crate::actions::Actions>().working() {
        return Some("command");
    }
    if crate::assist_vision::busy(world) || crate::assist_look::busy(world) {
        return Some("assistant picture");
    }
    if world.resource::<crate::input::Script>().pending() > 0 {
        return Some("input script");
    }
    if world.get_resource::<crate::catalog::Catalog>().is_some_and(|c| !c.ready() || c.pending_thumbs() > 0) {
        return Some("catalogue");
    }
    if world.get_resource::<crate::lit::Lit>().is_some_and(|l| l.busy()) {
        return Some("light");
    }
    if world.get_resource::<crate::lit::Lit>().is_some_and(|l| l.adapting()) {
        return Some("exposure");
    }
    if world.get_resource::<crate::minimap::Minimap>().is_some_and(|m| m.busy || m.queued) {
        return Some("minimap");
    }
    if world.get_resource::<crate::brushes::HollowFlash>().is_some_and(|f| f.live()) {
        return Some("hollow");
    }
    if world.get_resource::<crate::brushes::Brushes>().is_some_and(|b| b.working()) {
        return Some("brushes");
    }
    if world.get_resource::<crate::assets::Lib>().is_some_and(|l| l.relief_busy()) {
        return Some("relief");
    }
    if world.get_resource::<crate::assets::Lib>().is_some_and(|l| {
        l.preview_busy()
            || world
                .get_resource::<crate::lit::Lit>()
                .is_some_and(|lit| lit.material_preview != l.preview_applied)
    }) {
        return Some("material preview");
    }
    (crate::buildjob::busy() || crate::buildjob::running(world)).then_some("build")
}
