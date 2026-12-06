//! Key caps on buttons: the key that does the button's job right now, in small dim type on the button. The
//! text comes from [`cmds::resolve`], the same answer the key handler acts on, so a cap disappears where its
//! key would do something else (another mode, a tool that keeps the key) and follows the chosen key set.

use std::collections::HashMap;
use std::sync::Mutex;

use bevy_egui::egui::{self, FontId, Galley, Painter, Pos2, Rect, Stroke, vec2};

use super::theme;
use crate::cmds::{self, Cmd, KeyCtx};
use crate::modes::Mode;

/// Font size of a cap, in points.
const PX: f32 = 9.5;
const PAD_X: f32 = 3.0;
const PAD_Y: f32 = 1.0;

/// The answers for one state of the keys, worked out when that state changes rather than per button.
#[derive(Default)]
struct Now {
    kc: KeyCtx,
    show: bool,
    /// The key that runs the command now.
    live: HashMap<Cmd, String>,
    /// The longest of the command's keys: a cap that may come and go keeps this much room.
    slot: HashMap<Cmd, String>,
    mode_tool: Vec<Option<String>>,
    modes: Vec<(Mode, String)>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);

/// Called once per interface pass with the state the key handler sees.
pub fn set_frame(kc: KeyCtx, show: bool) {
    let Ok(mut n) = NOW.lock() else { return };
    if let Some(now) = n.as_mut().filter(|now| now.kc == kc) {
        now.show = show;
        return;
    }
    let mut now = Now { show, ..Default::default() };
    for d in cmds::DEFS {
        if let Some(k) = cmds::live_key(&kc, d.cmd) {
            now.live.insert(d.cmd, cmds::key_name(&k));
        }
        if let Some(w) = kc.binds.keys(d.cmd).iter().map(cmds::key_name).max_by_key(|t| t.chars().count()) {
            now.slot.insert(d.cmd, w);
        }
    }
    now.mode_tool = (0..cmds::DIGITS.len()).map(|i| cmds::mode_tool_key(&kc, i).map(|k| cmds::key_name(&k))).collect();
    now.modes = crate::modes::MODES.iter().filter_map(|m| cmds::mode_key(&kc, m.mode).map(|k| (m.mode, cmds::key_name(&k)))).collect();
    now.kc = kc;
    *n = Some(now);
}

fn with<R>(f: impl FnOnce(&Now) -> Option<R>) -> Option<R> {
    NOW.lock().ok().and_then(|n| n.as_ref().and_then(f))
}

/// The cap of a command's button: its first key that runs it now. None without a key, with a key that is
/// dead here, or with caps switched off in the settings.
pub fn cmd(c: Cmd) -> Option<String> {
    with(|n| if n.show { n.live.get(&c).cloned() } else { None })
}

/// A cap beside a button's words. It keeps its room while the key is dead, so a bar does not change size
/// with the state: `slot` is the room, `text` the key when it works now.
pub struct Cap {
    pub text: Option<String>,
    pub slot: String,
}

/// The room and the key of a command's button; None when the command has no key or caps are off.
pub fn cap(c: Cmd) -> Option<Cap> {
    with(|n| if n.show { n.slot.get(&c).map(|s| Cap { text: n.live.get(&c).cloned(), slot: s.clone() }) } else { None })
}

/// The key a menu row shows on its right, as menus always do: the setting does not hide it.
pub fn menu(c: Cmd) -> String {
    with(|n| n.live.get(&c).cloned()).unwrap_or_default()
}

/// The number key of the tool at place `i` of a work mode's strip.
pub fn mode_tool(i: usize) -> Option<String> {
    with(|n| if n.show { n.mode_tool.get(i).cloned().flatten() } else { None })
}

/// Alt and the mode's number, for the list of modes.
pub fn mode(m: Mode) -> String {
    with(|n| n.modes.iter().find(|(x, _)| *x == m).map(|(_, t)| t.clone())).unwrap_or_default()
}

/// Remembers the cap drawn on the widget marked `mark`, for the control port's `ui` report.
pub fn note(ctx: &egui::Context, mark: impl Into<String>, text: &str) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, String)>>(egui::Id::new("wf_keycaps")).push((mark.into(), text.to_string())));
}

/// Whether the last cap noted in this pass is the one of `mark`: a tile tells so after drawing.
pub fn drawn(ctx: &egui::Context, mark: &str) -> bool {
    ctx.data(|d| d.get_temp::<Vec<(String, String)>>(egui::Id::new("wf_keycaps"))).is_some_and(|v| v.last().is_some_and(|(m, _)| m == mark))
}

/// Remembers the key text of a menu row.
pub fn note_menu(ctx: &egui::Context, mark: impl Into<String>, text: &str) {
    if !text.is_empty() {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<(String, String)>>(egui::Id::new("wf_menukeys")).push((mark.into(), text.to_string())));
    }
}

/// The caps and menu keys noted in the pass that just ended.
pub fn take(ctx: &egui::Context) -> (Vec<(String, String)>, Vec<(String, String)>) {
    ctx.data_mut(|d| {
        let caps = std::mem::take(d.get_temp_mut_or_default::<Vec<(String, String)>>(egui::Id::new("wf_keycaps")));
        let menus = std::mem::take(d.get_temp_mut_or_default::<Vec<(String, String)>>(egui::Id::new("wf_menukeys")));
        (caps, menus)
    })
}

fn galley(p: &Painter, text: &str) -> std::sync::Arc<Galley> {
    // the ink comes when painting: a lit cap is drawn in the accent
    p.layout_no_wrap(text.to_string(), FontId::proportional(PX), egui::Color32::PLACEHOLDER)
}

/// The two lines of a stacked cap are a touch smaller, so «Ctrl» fits beside a strip icon.
fn galley_small(p: &Painter, text: &str) -> std::sync::Arc<Galley> {
    p.layout_no_wrap(text.to_string(), FontId::proportional(PX - 0.5), egui::Color32::PLACEHOLDER)
}

/// Size of a one-line cap.
pub fn size(p: &Painter, text: &str) -> egui::Vec2 {
    galley(p, text).size() + vec2(2.0 * PAD_X, 2.0 * PAD_Y)
}

/// A rounded key with its legend lines, one under another.
fn paint_lines(p: &Painter, r: Rect, lines: &[std::sync::Arc<Galley>], active: bool) {
    let (fill, edge, ink) = if active { (theme::ACCENT_BG, theme::ACCENT.gamma_multiply(0.45), theme::ACCENT) } else { (theme::SURFACE, theme::LINE, theme::TEXT_DIM) };
    p.rect(r, 3, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let mut y = r.top() + PAD_Y;
    for g in lines {
        p.galley(Pos2::new(r.center().x - g.size().x / 2.0, y), g.clone(), ink);
        y += g.size().y - 1.0;
    }
}

/// A one-line cap with its top-left corner at `at`.
pub fn paint_at(p: &Painter, at: Pos2, text: &str, active: bool) -> Rect {
    let g = galley(p, text);
    let r = Rect::from_min_size(at, g.size() + vec2(2.0 * PAD_X, 2.0 * PAD_Y));
    paint_lines(p, r, &[g], active);
    r
}

/// «Ctrl+Shift+G» as the modifiers over the key, for a corner too narrow for one line.
fn stacked(key: &str) -> Option<(String, String)> {
    let (mods, k) = key.rsplit_once('+')?;
    // «Ctrl++» would split wrong; no key of the table ends in «+»
    (!mods.is_empty() && !k.is_empty()).then(|| (mods.to_string(), k.to_string()))
}

/// The cap in the top right corner of a tile `bg` with its icon at `icon`: on one line, or stacked when one line
/// would run into the icon. Nothing is drawn when neither fits; true when drawn.
pub fn tile_corner(p: &Painter, bg: Rect, icon: Rect, text: &str, active: bool) -> bool {
    let corner = bg.right_top() + vec2(-1.5, 2.0);
    let clear = |r: Rect| r.left() >= icon.right() && r.right() <= bg.right() && r.bottom() <= bg.bottom();
    let one = galley(p, text);
    let r = Rect::from_min_max(Pos2::new(corner.x - one.size().x - 2.0 * PAD_X, corner.y), Pos2::new(corner.x, corner.y + one.size().y + 2.0 * PAD_Y));
    if clear(r) {
        paint_lines(p, r, &[one], active);
        return true;
    }
    let Some((mods, k)) = stacked(text) else { return false };
    let lines = [galley_small(p, &mods), galley_small(p, &k)];
    let w = lines.iter().map(|g| g.size().x).fold(0.0, f32::max) + 2.0 * (PAD_X - 0.5);
    let h = lines.iter().map(|g| g.size().y - 1.0).sum::<f32>() + 1.0 + 2.0 * PAD_Y;
    let r = Rect::from_min_max(Pos2::new(corner.x - w, corner.y), Pos2::new(corner.x, corner.y + h));
    if clear(r) {
        paint_lines(p, r, &lines, active);
        return true;
    }
    false
}

/// The cap in the bottom right corner of a small icon button, when it is short enough not to hide the icon.
pub fn icon_corner(p: &Painter, rect: Rect, text: &str) -> bool {
    let s = size(p, text);
    if s.x > rect.width() * 0.6 {
        return false;
    }
    paint_at(p, rect.right_bottom() - s, text, false);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacks_modifiers_over_the_key() {
        assert_eq!(stacked("Ctrl+Shift+G"), Some(("Ctrl+Shift".into(), "G".into())));
        assert_eq!(stacked("Q"), None);
    }

    #[test]
    fn caps_follow_the_mode() {
        use bevy::input::keyboard::KeyCode;
        let all = KeyCtx::default();
        assert_eq!(cmds::live_key(&all, Cmd::ToolBuild).map(|k| cmds::key_name(&k)).as_deref(), Some("K"));
        assert_eq!(cmds::live_key(&all, Cmd::Delete).map(|k| cmds::key_name(&k)).as_deref(), Some("Del"));
        // «Модели» has no build tool: K is dead there, and its numbers take its own strip
        let models = KeyCtx { mode: Mode::Models, mode_tools: 3, ..Default::default() };
        assert_eq!(cmds::live_key(&models, Cmd::ToolBuild), None);
        assert_eq!(cmds::live_key(&models, Cmd::Save).map(|k| cmds::key_name(&k)).as_deref(), Some("Ctrl+S"));
        assert!(cmds::mode_tool_key(&models, 2).is_some());
        assert!(cmds::mode_tool_key(&models, 3).is_none());
        assert_eq!(cmds::live_key(&models, Cmd::GroupThings), None);
        // a key the tool in hand keeps is no cap
        let place = KeyCtx { kept: vec![KeyCode::KeyR], ..Default::default() };
        assert_eq!(cmds::live_key(&place, Cmd::ToolMeasure), None);
        assert_eq!(cmds::mode_key(&all, Mode::Blocks).map(|k| cmds::key_name(&k)).as_deref(), Some("Alt+3"));
        let hammer = KeyCtx { binds: cmds::Binds::preset(true), ..Default::default() };
        assert_eq!(cmds::live_key(&hammer, Cmd::ToolSelect).map(|k| cmds::key_name(&k)).as_deref(), Some("Shift+S"));
        // the second key of a command counts when the first is dead
        assert_eq!(cmds::live_key(&KeyCtx { kept: vec![], ..Default::default() }, Cmd::Redo).map(|k| cmds::key_name(&k)).as_deref(), Some("Ctrl+Y"));
        // over the large catalogue only the keys that leave the map alone work
        let covered = KeyCtx { covered: true, ..Default::default() };
        assert_eq!(cmds::live_key(&covered, Cmd::Delete), None);
        assert_eq!(cmds::live_key(&covered, Cmd::Save).map(|k| cmds::key_name(&k)).as_deref(), Some("Ctrl+S"));
        assert!(cmds::mode_key(&covered, Mode::Blocks).is_some());
        // a handle drag keeps R with any modifier, so no R chord has a cap then
        let held = KeyCtx { held: vec![KeyCode::KeyR], ..Default::default() };
        for (ctrl, shift, alt) in [(false, false, false), (true, false, false), (false, true, false), (false, false, true)] {
            assert_eq!(cmds::resolve(&held, &cmds::Key { code: KeyCode::KeyR, ctrl, shift, alt }), None);
        }
        // typing: nothing; flying or dragging: only the work modes
        let typing = KeyCtx { typing: true, ..Default::default() };
        assert!(cmds::mode_key(&typing, Mode::Blocks).is_none());
        assert_eq!(cmds::live_key(&typing, Cmd::Save), None);
        let busy = KeyCtx { busy: true, ..Default::default() };
        assert!(cmds::mode_key(&busy, Mode::Blocks).is_some());
        assert_eq!(cmds::live_key(&busy, Cmd::ToolSelect), None);
    }
}
