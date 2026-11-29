//! Where the mouse is, and scripted input for checks over the control port.
//!
//! The cursor position comes from `CursorMoved` messages, not from the window: scripted input writes the
//! same messages winit would (cursor, buttons, wheel, keys), one per frame, so the 3D view, egui and the
//! handles all see it exactly as a real mouse. Nothing here touches the OS cursor: setting the window's
//! cursor position would make winit move the real one.

use std::collections::VecDeque;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::prelude::*;
use bevy::window::{CursorLeft, CursorMoved, FileDragAndDrop, PrimaryWindow, WindowCloseRequested, WindowEvent};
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
    /// Cursor along a straight line in this many frames.
    Drag { to: [f32; 2], frames: u32 },
    Press(String),
    Release(String),
    /// Press and release.
    Click(String),
    /// Cursor there and the left button down in the same frame, up in the next: a quick hand.
    ClickAt([f32; 2]),
    KeyDown(String),
    KeyUp(String),
    Key(String),
    Wheel(f32),
    Leave,
    Wait(u32),
    /// A file dragged over the window from Explorer, then let go (`drop`) or taken away (`drop_cancel`).
    DragFile(String),
    Drop(String),
    DropCancel,
    /// The window's close button, as the system sends it.
    CloseWindow,
}

#[derive(Resource, Default)]
pub struct Script {
    steps: VecDeque<Step>,
    wait: u32,
    pub sent: u64,
}

impl Script {
    pub fn queue(&mut self, steps: Vec<Step>) -> usize {
        let n = steps.len();
        self.steps.extend(steps);
        n
    }

    pub fn pending(&self) -> usize {
        self.steps.len() + (self.wait > 0) as usize
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Pointer>().init_resource::<Script>().add_systems(First, feed).add_systems(PreUpdate, track);
}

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

fn key(s: &str) -> Option<(KeyCode, Key, Option<&'static str>)> {
    let ch = |c: &'static str, k: KeyCode| Some((k, Key::Character(c.into()), Some(c)));
    match s {
        "Escape" => Some((KeyCode::Escape, Key::Escape, None)),
        "Enter" => Some((KeyCode::Enter, Key::Enter, None)),
        "Tab" => Some((KeyCode::Tab, Key::Tab, None)),
        "Delete" => Some((KeyCode::Delete, Key::Delete, None)),
        "ArrowUp" => Some((KeyCode::ArrowUp, Key::ArrowUp, None)),
        "ArrowDown" => Some((KeyCode::ArrowDown, Key::ArrowDown, None)),
        "ArrowLeft" => Some((KeyCode::ArrowLeft, Key::ArrowLeft, None)),
        "ArrowRight" => Some((KeyCode::ArrowRight, Key::ArrowRight, None)),
        "Space" => Some((KeyCode::Space, Key::Space, Some(" "))),
        "Shift" => Some((KeyCode::ShiftLeft, Key::Shift, None)),
        "Control" => Some((KeyCode::ControlLeft, Key::Control, None)),
        "Alt" => Some((KeyCode::AltLeft, Key::Alt, None)),
        "[" => ch("[", KeyCode::BracketLeft),
        "]" => ch("]", KeyCode::BracketRight),
        "d" => ch("d", KeyCode::KeyD),
        "g" => ch("g", KeyCode::KeyG),
        "h" => ch("h", KeyCode::KeyH),
        "k" => ch("k", KeyCode::KeyK),
        "o" => ch("o", KeyCode::KeyO),
        "r" => ch("r", KeyCode::KeyR),
        "s" => ch("s", KeyCode::KeyS),
        "w" => ch("w", KeyCode::KeyW),
        "z" => ch("z", KeyCode::KeyZ),
        _ => None,
    }
}

/// One step a frame, as an OS would deliver them.
#[allow(clippy::too_many_arguments)]
fn feed(
    mut s: ResMut<Script>,
    mut p: Local<Option<Vec2>>,
    win: Query<Entity, With<PrimaryWindow>>,
    mut ev: MessageWriter<WindowEvent>,
    mut moved: MessageWriter<CursorMoved>,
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
    let Ok(window) = win.single() else { return };
    let Some(step) = s.steps.pop_front() else { return };
    s.sent += 1;
    let mut mv = |to: Vec2, p: &mut Option<Vec2>, ev: &mut MessageWriter<WindowEvent>| {
        let m = CursorMoved { window, position: to, delta: p.map(|a| to - a) };
        *p = Some(to);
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
        Step::Drag { to, frames } => {
            let to = Vec2::from_array(to);
            let from = p.unwrap_or(to);
            let n = frames.max(1);
            mv(from + (to - from) / n as f32, &mut p, &mut ev);
            if n > 1 {
                s.steps.push_front(Step::Drag { to: to.to_array(), frames: n - 1 });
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
        Step::KeyDown(n) => k(&n, ButtonState::Pressed, &mut ev),
        Step::KeyUp(n) => k(&n, ButtonState::Released, &mut ev),
        Step::Key(n) => {
            k(&n, ButtonState::Pressed, &mut ev);
            s.steps.push_front(Step::KeyUp(n));
        }
        Step::Wheel(y) => {
            let m = MouseWheel { unit: MouseScrollUnit::Line, x: 0.0, y, window, phase: TouchPhase::Moved };
            ev.write(WindowEvent::MouseWheel(m));
            wheel.write(m);
        }
        Step::Leave => {
            *p = None;
            let m = CursorLeft { window };
            ev.write(WindowEvent::CursorLeft(m.clone()));
            left.write(m);
        }
        Step::Wait(n) => s.wait = n,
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
        }
    }
}
