//! Where the mouse is, and scripted input for checks over the control port.
//!
//! The cursor position comes from `CursorMoved` messages, not from the window: scripted input writes the
//! same messages winit would (cursor, buttons, wheel, keys), one per frame, so the 3D view, egui and the
//! handles all see it exactly as a real mouse. Nothing here touches the OS cursor: setting the window's
//! cursor position would make winit move the real one.
//!
//! Under a check (`WF_CHECK_INPUT_ONLY=1`, set by the checks' launcher, and a control port open) the window
//! takes input from the port alone. It is an ordinary window on a desktop someone works at: a stray click or
//! key there opened windows and minimised it in the middle of a measurement. The flag alone, inherited by an
//! editor started by hand, does nothing. The close button still works, the title and a strip in the window
//! say what it is, and an editor its check left behind ends by itself.

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use bevy::ecs::message::Message;
use bevy::input::ButtonState;
use bevy::input::gestures::{DoubleTapGesture, PanGesture, PinchGesture, RotationGesture};
use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseScrollUnit, MouseWheel};
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;
use bevy::window::{CursorEntered, CursorLeft, CursorMoved, FileDragAndDrop, Ime, PrimaryWindow, WindowCloseRequested, WindowEvent, WindowFocused};
use serde::Deserialize;

/// The cursor in the main window, logical pixels; none while it is outside.
#[derive(Resource, Default, Clone, Copy)]
pub struct Pointer {
    pub pos: Option<Vec2>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    /// Cursor to this window position (logical pixels).
    Move([f32; 2]),
    /// Cursor along a straight line in this many frames, or over `ms` of wall time: a hand moves at
    /// the same speed whatever the frame rate.
    Drag {
        to: [f32; 2],
        #[serde(default)]
        frames: u32,
        #[serde(default)]
        ms: u32,
    },
    #[serde(skip)]
    Glide { from: Vec2, to: Vec2, start: std::time::Instant, ms: u32 },
    Press(String),
    Release(String),
    /// Press and release.
    Click(String),
    /// Cursor there and the left button down in the same frame, up in the next: a quick hand.
    ClickAt([f32; 2]),
    /// Cursor there and the left button up in the same frame: the end of a quick drag.
    ReleaseAt([f32; 2]),
    KeyDown(String),
    KeyUp(String),
    Key(String),
    /// Each character as a key press and release.
    Text(String),
    Wheel(f32),
    /// Raw mouse counts without a cursor move: a high-resolution mouse, or one shaking under a still hand.
    Raw([f32; 2]),
    Leave,
    Wait(u32),
    /// Nothing for this many milliseconds of wall time, however many frames pass.
    Sleep(u32),
    /// A file dragged over the window from Explorer, then let go (`drop`) or taken away (`drop_cancel`).
    DragFile(String),
    Drop(String),
    DropCancel,
    /// The window's close button, as the system sends it.
    CloseWindow,
    /// The window to this size in logical pixels, as a person dragging its edge would leave it.
    Resize([f32; 2]),
}

#[derive(Resource, Default)]
pub struct Script {
    steps: VecDeque<Step>,
    wait: u32,
    until: Option<std::time::Instant>,
    pub sent: u64,
}

impl Script {
    pub fn queue(&mut self, steps: Vec<Step>) -> usize {
        let n = steps.len();
        self.steps.extend(steps);
        n
    }

    pub fn pending(&self) -> usize {
        self.steps.len() + (self.wait > 0 || self.until.is_some()) as usize
    }
}

static PORT_ONLY: OnceLock<bool> = OnceLock::new();

/// The window takes input only from the control port.
pub fn port_only() -> bool {
    PORT_ONLY.get().copied().unwrap_or(false)
}

/// Decides the mode once, before the window is made: `port` is whether the control port is open.
pub fn arm(port: bool) {
    let on = port_only_in(std::env::var("WF_CHECK_INPUT_ONLY").ok().as_deref(), port);
    let _ = PORT_ONLY.set(on);
    if on {
        watch_orphan();
    }
}

fn port_only_in(v: Option<&str>, port: bool) -> bool {
    port && v.is_some_and(|v| v.trim() == "1")
}

/// Said in the window title and on the strip inside the window.
pub const MARK: &str = "проверка, мышь и клавиатура отключены";

/// With no port client for this long, after one was there, nobody drives the editor any more.
const ORPHAN_AFTER: Duration = Duration::from_secs(60);

/// A check editor whose check is gone ends itself: no client on its port for `ORPHAN_AFTER` after one was,
/// or the process named by `WF_CHECK_PARENT` exited.
fn watch_orphan() {
    let parent = std::env::var("WF_CHECK_PARENT").ok().and_then(|v| v.trim().parse::<u32>().ok());
    let _ = std::thread::Builder::new().name("wfedit-orphan".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let why = if parent.is_some_and(|p| !alive(p)) {
                Some("запустившая проверка закончилась")
            } else if crate::control::idle_for().is_some_and(|d| d >= ORPHAN_AFTER) {
                Some("к порту управления давно никто не подключён")
            } else {
                None
            };
            if let Some(why) = why {
                crate::wlog!("редактор проверки закрывается сам: {why}");
                std::process::exit(3);
            }
        }
    });
}

#[cfg(windows)]
pub(crate) fn alive(pid: u32) -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn CloseHandle(h: isize) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 0x102;
    // SAFETY: a handle opened here and closed here
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h == 0 {
            return false;
        }
        let running = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        CloseHandle(h);
        running
    }
}

#[cfg(not(windows))]
pub(crate) fn alive(_pid: u32) -> bool {
    true
}

/// Whether the window paces as the one in front. A check's window is started without taking focus and must
/// not drop to the background frame rate for it.
pub fn in_front(w: &Window) -> bool {
    w.focused || port_only()
}

pub fn add(app: &mut App) {
    app.init_resource::<Pointer>().init_resource::<Script>().add_systems(First, feed).add_systems(PreUpdate, track);
    if port_only() {
        app.add_systems(First, drop_os.after(bevy::ecs::message::MessageUpdateSystems).before(feed))
            .add_systems(PreUpdate, egui_focused.after(bevy_egui::EguiPreUpdateSet::ProcessInput).before(bevy_egui::EguiPreUpdateSet::BeginPass))
            .add_systems(Last, stay_shown);
    }
}

/// The window stays unfocused for the system, but egui sees it as the user's window in front: a text field
/// typed into from the port gets its caret and handles keys as under a real hand.
fn egui_focused(mut q: Query<&mut bevy_egui::EguiInput>) {
    for mut i in q.iter_mut() {
        i.0.focused = true;
    }
}

/// Close requests the port wrote since the last `drop_os`; any others came from the system.
static PORT_CLOSES: AtomicU32 = AtomicU32::new(0);

fn clear<M: Message>(world: &mut World) {
    if let Some(mut m) = world.get_resource_mut::<Messages<M>>() {
        m.clear();
    }
}

/// Everything the OS sent since the last frame, before the port's own steps are written: readers run after
/// `First`, so the port's messages of the last frame have all been read by now.
fn drop_os(world: &mut World) {
    clear::<WindowEvent>(world);
    clear::<CursorMoved>(world);
    clear::<CursorEntered>(world);
    clear::<CursorLeft>(world);
    clear::<MouseMotion>(world);
    clear::<MouseButtonInput>(world);
    clear::<MouseWheel>(world);
    clear::<KeyboardInput>(world);
    clear::<KeyboardFocusLost>(world);
    clear::<Ime>(world);
    clear::<TouchInput>(world);
    clear::<PinchGesture>(world);
    clear::<RotationGesture>(world);
    clear::<DoubleTapGesture>(world);
    clear::<PanGesture>(world);
    clear::<FileDragAndDrop>(world);
    clear::<WindowFocused>(world);
    // the close button always works: a check editor closed from outside just fails its check
    let closes = world.get_resource::<Messages<WindowCloseRequested>>().map_or(0, |m| m.len());
    if closes > PORT_CLOSES.swap(0, Ordering::Relaxed) as usize {
        crate::wlog!("редактор проверки закрыт кнопкой окна");
        world.write_message(AppExit::Success);
    }
    clear::<WindowCloseRequested>(world);
}

/// How many times the window found itself minimised and showed itself again.
static RESTORED: AtomicU64 = AtomicU64::new(0);

pub fn restored() -> u64 {
    RESTORED.load(Ordering::Relaxed)
}

/// A minimised window draws nothing and its shot is 1×1: show it again, without taking focus.
#[cfg(windows)]
fn stay_shown(win: Query<&bevy::window::RawHandleWrapper, With<PrimaryWindow>>) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn IsIconic(hwnd: isize) -> i32;
        fn ShowWindowAsync(hwnd: isize, cmd: i32) -> i32;
    }
    const SW_SHOWNOACTIVATE: i32 = 4;
    let Ok(h) = win.single() else { return };
    let raw_window_handle::RawWindowHandle::Win32(w) = h.get_window_handle() else { return };
    let hwnd = w.hwnd.get();
    // SAFETY: plain Win32 calls on this process's own live window
    unsafe {
        if IsIconic(hwnd) != 0 {
            // posted, not sent: the window's own messages are handled inside this frame's update
            ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
            RESTORED.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(not(windows))]
fn stay_shown() {}

fn track(mut moved: MessageReader<CursorMoved>, mut left: MessageReader<CursorLeft>, mut p: ResMut<Pointer>, win: Query<Entity, With<PrimaryWindow>>) {
    let Ok(w) = win.single() else { return };
    for m in moved.read() {
        if m.window == w {
            p.pos = Some(m.position);
        }
    }
    for m in left.read() {
        if m.window == w {
            p.pos = None;
        }
    }
}

fn button(s: &str) -> Option<MouseButton> {
    Some(match s {
        "left" => MouseButton::Left,
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        _ => return None,
    })
}

fn key(s: &str) -> Option<(KeyCode, Key, Option<String>)> {
    let named = |k: KeyCode, l: Key| Some((k, l, None));
    match s {
        "Escape" => return named(KeyCode::Escape, Key::Escape),
        "Enter" => return Some((KeyCode::Enter, Key::Enter, None)),
        "Tab" => return named(KeyCode::Tab, Key::Tab),
        "Delete" => return named(KeyCode::Delete, Key::Delete),
        "Backspace" => return named(KeyCode::Backspace, Key::Backspace),
        "Shift" => return named(KeyCode::ShiftLeft, Key::Shift),
        "Control" => return named(KeyCode::ControlLeft, Key::Control),
        "Alt" => return named(KeyCode::AltLeft, Key::Alt),
        "Left" | "ArrowLeft" => return named(KeyCode::ArrowLeft, Key::ArrowLeft),
        "Right" | "ArrowRight" => return named(KeyCode::ArrowRight, Key::ArrowRight),
        "Up" | "ArrowUp" => return named(KeyCode::ArrowUp, Key::ArrowUp),
        "Down" | "ArrowDown" => return named(KeyCode::ArrowDown, Key::ArrowDown),
        "Home" => return named(KeyCode::Home, Key::Home),
        "End" => return named(KeyCode::End, Key::End),
        "PageUp" => return named(KeyCode::PageUp, Key::PageUp),
        "PageDown" => return named(KeyCode::PageDown, Key::PageDown),
        "Space" => return Some((KeyCode::Space, Key::Space, Some(" ".into()))),
        "F1" => return named(KeyCode::F1, Key::F1),
        "F2" => return named(KeyCode::F2, Key::F2),
        "F3" => return named(KeyCode::F3, Key::F3),
        "F4" => return named(KeyCode::F4, Key::F4),
        "F5" => return named(KeyCode::F5, Key::F5),
        "F6" => return named(KeyCode::F6, Key::F6),
        "F7" => return named(KeyCode::F7, Key::F7),
        "F8" => return named(KeyCode::F8, Key::F8),
        "F9" => return named(KeyCode::F9, Key::F9),
        "F10" => return named(KeyCode::F10, Key::F10),
        "F11" => return named(KeyCode::F11, Key::F11),
        "F12" => return named(KeyCode::F12, Key::F12),
        _ => {}
    }
    let mut it = s.chars();
    let c = it.next()?;
    if it.next().is_some() {
        return None;
    }
    let lc = c.to_ascii_lowercase();
    let code = match lc {
        'a' => KeyCode::KeyA, 'b' => KeyCode::KeyB, 'c' => KeyCode::KeyC, 'd' => KeyCode::KeyD, 'e' => KeyCode::KeyE,
        'f' => KeyCode::KeyF, 'g' => KeyCode::KeyG, 'h' => KeyCode::KeyH, 'i' => KeyCode::KeyI, 'j' => KeyCode::KeyJ,
        'k' => KeyCode::KeyK, 'l' => KeyCode::KeyL, 'm' => KeyCode::KeyM, 'n' => KeyCode::KeyN, 'o' => KeyCode::KeyO,
        'p' => KeyCode::KeyP, 'q' => KeyCode::KeyQ, 'r' => KeyCode::KeyR, 's' => KeyCode::KeyS, 't' => KeyCode::KeyT,
        'u' => KeyCode::KeyU, 'v' => KeyCode::KeyV, 'w' => KeyCode::KeyW, 'x' => KeyCode::KeyX, 'y' => KeyCode::KeyY,
        'z' => KeyCode::KeyZ,
        '0' => KeyCode::Digit0, '1' => KeyCode::Digit1, '2' => KeyCode::Digit2, '3' => KeyCode::Digit3, '4' => KeyCode::Digit4,
        '5' => KeyCode::Digit5, '6' => KeyCode::Digit6, '7' => KeyCode::Digit7, '8' => KeyCode::Digit8, '9' => KeyCode::Digit9,
        '[' => KeyCode::BracketLeft, ']' => KeyCode::BracketRight, '-' => KeyCode::Minus, '=' => KeyCode::Equal,
        '.' => KeyCode::Period, ',' => KeyCode::Comma, '/' => KeyCode::Slash, ';' => KeyCode::Semicolon, '`' => KeyCode::Backquote,
        '+' => KeyCode::NumpadAdd, '?' => KeyCode::Slash,
        // other characters (Cyrillic and so on) come as text on a key the editor has no shortcut for
        _ => KeyCode::F24,
    };
    Some((code, Key::Character(c.to_string().into()), Some(c.to_string())))
}

/// One step a frame, as an OS would deliver them.
#[allow(clippy::too_many_arguments)]
fn feed(
    mut s: ResMut<Script>,
    mut p: Local<Option<Vec2>>,
    mut win: Query<(Entity, &mut Window), With<PrimaryWindow>>,
    mut ev: MessageWriter<WindowEvent>,
    mut moved: MessageWriter<CursorMoved>,
    mut motion: MessageWriter<MouseMotion>,
    mut left: MessageWriter<CursorLeft>,
    mut buttons: MessageWriter<MouseButtonInput>,
    mut wheel: MessageWriter<MouseWheel>,
    mut keys: MessageWriter<KeyboardInput>,
    mut files: MessageWriter<FileDragAndDrop>,
    mut close: MessageWriter<WindowCloseRequested>,
) {
    if s.wait > 0 {
        s.wait -= 1;
        return;
    }
    if let Some(t) = s.until {
        if std::time::Instant::now() < t {
            return;
        }
        s.until = None;
    }
    let Ok((window, mut wnd)) = win.single_mut() else { return };
    let Some(step) = s.steps.pop_front() else { return };
    if let Step::Resize([w, h]) = step {
        s.sent += 1;
        wnd.resolution.set(w, h);
        return;
    }
    s.sent += 1;
    let mut mv = |to: Vec2, p: &mut Option<Vec2>, ev: &mut MessageWriter<WindowEvent>| {
        let m = CursorMoved { window, position: to, delta: p.map(|a| to - a) };
        *p = Some(to);
        if let Some(d) = m.delta {
            // a real mouse reports raw motion along with the cursor
            motion.write(MouseMotion { delta: d });
        }
        ev.write(WindowEvent::CursorMoved(m.clone()));
        moved.write(m);
    };
    let mut btn = |b: MouseButton, state: ButtonState, ev: &mut MessageWriter<WindowEvent>| {
        let m = MouseButtonInput { button: b, state, window };
        ev.write(WindowEvent::MouseButtonInput(m));
        buttons.write(m);
    };
    let mut k = |name: &str, state: ButtonState, ev: &mut MessageWriter<WindowEvent>| {
        if let Some((code, logical, text)) = key(name) {
            let m = KeyboardInput { key_code: code, logical_key: logical, state, text: (state == ButtonState::Pressed).then_some(text).flatten().map(Into::into), repeat: false, window };
            ev.write(WindowEvent::KeyboardInput(m.clone()));
            keys.write(m);
        }
    };
    match step {
        Step::Move(to) => mv(Vec2::from_array(to), &mut p, &mut ev),
        Step::Drag { to, ms, .. } if ms > 0 => {
            let to = Vec2::from_array(to);
            let from = p.unwrap_or(to);
            s.steps.push_front(Step::Glide { from, to, start: std::time::Instant::now(), ms });
        }
        Step::Drag { to, frames, .. } => {
            let to = Vec2::from_array(to);
            let from = p.unwrap_or(to);
            let n = frames.max(1);
            mv(from + (to - from) / n as f32, &mut p, &mut ev);
            if n > 1 {
                s.steps.push_front(Step::Drag { to: to.to_array(), frames: n - 1, ms: 0 });
            }
        }
        Step::Glide { from, to, start, ms } => {
            let f = (start.elapsed().as_secs_f32() * 1000.0 / ms as f32).min(1.0);
            mv(from.lerp(to, f), &mut p, &mut ev);
            if f < 1.0 {
                s.steps.push_front(Step::Glide { from, to, start, ms });
            }
        }
        Step::Press(b) => {
            if let Some(b) = button(&b) {
                btn(b, ButtonState::Pressed, &mut ev);
            }
        }
        Step::Release(b) => {
            if let Some(b) = button(&b) {
                btn(b, ButtonState::Released, &mut ev);
            }
        }
        Step::Click(b) => {
            if let Some(bb) = button(&b) {
                btn(bb, ButtonState::Pressed, &mut ev);
                s.steps.push_front(Step::Release(b));
            }
        }
        Step::ClickAt(to) => {
            mv(Vec2::from_array(to), &mut p, &mut ev);
            btn(MouseButton::Left, ButtonState::Pressed, &mut ev);
            s.steps.push_front(Step::Release("left".into()));
        }
        Step::ReleaseAt(to) => {
            mv(Vec2::from_array(to), &mut p, &mut ev);
            btn(MouseButton::Left, ButtonState::Released, &mut ev);
        }
        Step::KeyDown(n) => k(&n, ButtonState::Pressed, &mut ev),
        Step::KeyUp(n) => k(&n, ButtonState::Released, &mut ev),
        Step::Key(n) => {
            k(&n, ButtonState::Pressed, &mut ev);
            s.steps.push_front(Step::KeyUp(n));
        }
        Step::Text(t) => {
            for c in t.chars().rev() {
                s.steps.push_front(Step::Key(c.to_string()));
            }
        }
        Step::Wheel(y) => {
            let m = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y, window, phase: TouchPhase::Moved };
            ev.write(WindowEvent::MouseWheel(m));
            wheel.write(m);
        }
        Step::Raw(d) => {
            motion.write(MouseMotion { delta: Vec2::from_array(d) });
        }
        Step::Leave => {
            *p = None;
            let m = CursorLeft { window };
            ev.write(WindowEvent::CursorLeft(m.clone()));
            left.write(m);
        }
        Step::Wait(n) => s.wait = n,
        Step::Sleep(ms) => s.until = Some(std::time::Instant::now() + std::time::Duration::from_millis(ms as u64)),
        Step::DragFile(path) | Step::Drop(path) if path.is_empty() => {}
        Step::DragFile(path) => {
            let m = FileDragAndDrop::HoveredFile { window, path_buf: path.into() };
            ev.write(WindowEvent::FileDragAndDrop(m.clone()));
            files.write(m);
        }
        Step::Drop(path) => {
            let m = FileDragAndDrop::DroppedFile { window, path_buf: path.into() };
            ev.write(WindowEvent::FileDragAndDrop(m.clone()));
            files.write(m);
        }
        Step::DropCancel => {
            let m = FileDragAndDrop::HoveredFileCanceled { window };
            ev.write(WindowEvent::FileDragAndDrop(m.clone()));
            files.write(m);
        }
        Step::CloseWindow => {
            ev.write(WindowEvent::WindowCloseRequested(WindowCloseRequested { window }));
            close.write(WindowCloseRequested { window });
            PORT_CLOSES.fetch_add(1, Ordering::Relaxed);
        }
        Step::Resize(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_one_with_an_open_port_turns_the_port_only_input_on() {
        assert!(port_only_in(Some("1"), true));
        assert!(!port_only_in(None, true) && !port_only_in(Some("0"), true) && !port_only_in(Some(""), true) && !port_only_in(Some("yes"), true));
        // inherited by an editor started by hand, without a port: the window stays the user's
        assert!(!port_only_in(Some("1"), false));
    }

    #[test]
    fn os_input_is_dropped_and_the_ports_own_steps_still_arrive() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin, bevy::window::WindowPlugin { primary_window: None, ..default() }));
        app.init_resource::<Script>().add_systems(First, (drop_os.after(bevy::ecs::message::MessageUpdateSystems), feed).chain());
        let w = app.world_mut().spawn((Window::default(), PrimaryWindow)).id();
        app.update();
        // a key from the OS comes in before the frame; the port queues a click
        let os = KeyboardInput { key_code: KeyCode::Escape, logical_key: Key::Escape, state: ButtonState::Pressed, text: None, repeat: false, window: w };
        app.world_mut().write_message(os.clone());
        app.world_mut().write_message(WindowEvent::KeyboardInput(os));
        app.world_mut().write_message(MouseButtonInput { button: MouseButton::Right, state: ButtonState::Pressed, window: w });
        app.world_mut().resource_mut::<Script>().queue(vec![Step::Press("left".into())]);
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        let mouse = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!keys.pressed(KeyCode::Escape) && !mouse.pressed(MouseButton::Right), "OS input got through");
        assert!(mouse.pressed(MouseButton::Left), "the port's click was lost");
    }
}
