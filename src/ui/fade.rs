//! Panels over the map that step back while the pointer is elsewhere: the tool column of an open group and
//! the side panel go semi-transparent a moment after the pointer leaves them, and come back at once when it
//! returns. They keep taking clicks the whole time.

use bevy_egui::egui::{self, Context, Id, Rect};

/// Seconds the pointer is away before a panel starts to fade.
const DELAY: f64 = 1.0;
/// Seconds the fade itself takes.
const FADE: f64 = 0.3;
/// Opacity of a faded panel.
pub const FADED: f32 = 0.4;
/// The pointer this close to a panel's edge counts as on it: a quick move along the edge does not flicker it.
const MARGIN: f32 = 6.0;

/// The panels that fade, as named in the `ui` report.
pub const TOOLS: &str = "tools";
pub const SIDE: &str = "side";

static DRIVEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tells whether the editor runs with a control port; an unset setting means off then.
pub fn set_driven(port: bool) {
    DRIVEN.store(port, std::sync::atomic::Ordering::Relaxed);
}

/// Whether panels fade, from the setting: unset — on, except under a control port.
pub fn on(setting: Option<bool>) -> bool {
    setting.unwrap_or_else(|| !DRIVEN.load(std::sync::atomic::Ordering::Relaxed))
}

#[derive(Clone, Copy, Default)]
struct State {
    /// Where the panel was last drawn, in points.
    rect: Option<Rect>,
    /// When the pointer left it, by the interface clock.
    away: Option<f64>,
    alpha: Option<f32>,
}

fn key(id: &str) -> Id {
    Id::new(("wf_fade", id))
}

/// Whether anything in `r` holds the keyboard (a field being typed in) or the pointer (a slider being dragged).
fn busy_in(ctx: &Context, r: Rect) -> bool {
    let held = |id: Option<Id>| id.and_then(|id| ctx.read_response(id)).is_some_and(|w| r.intersects(w.rect));
    held(ctx.memory(|m| m.focused())) || held(ctx.dragged_id())
}

/// The opacity of panel `id` this frame, judged by where it was drawn last frame. `on` is the setting; `hold`
/// keeps it opaque for reasons the caller knows (a lesson pointing into it).
pub fn opacity(ctx: &Context, id: &str, on: bool, hold: bool) -> f32 {
    let mut s: State = ctx.data(|d| d.get_temp(key(id))).unwrap_or_default();
    let now = ctx.input(|i| i.time);
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let near = s.rect.is_some_and(|r| pointer.is_some_and(|p| r.expand(MARGIN).contains(p)));
    // a drag that started on the panel keeps it up wherever the pointer goes
    let dragging = ctx.dragged_id().is_some() && ctx.input(|i| i.pointer.press_origin()).zip(s.rect).is_some_and(|(p, r)| r.contains(p));
    // a list dropped from a panel reaches past its edge, a menu of the view may lie over the panel: the panel stays
    // up while one is open, nothing of it half-seen under the menu
    let menu = ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Foreground, Id::new("ctx_menu"))));
    let busy = s.rect.is_some_and(|r| busy_in(ctx, r)) || egui::Popup::is_any_open(ctx) || menu;
    let a = if !on || hold || near || dragging || busy || s.rect.is_none() {
        s.away = None;
        1.0
    } else {
        let t = now - *s.away.get_or_insert(now) - DELAY;
        if t <= 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(-t + 0.01));
            1.0
        } else if t < FADE {
            ctx.request_repaint();
            1.0 - (1.0 - FADED) * (t / FADE) as f32
        } else {
            FADED
        }
    };
    s.alpha = Some(a);
    ctx.data_mut(|d| d.insert_temp(key(id), s));
    a
}

/// Where panel `id` was drawn this frame; None when it is not on screen (its fade starts over next time).
pub fn drawn(ctx: &Context, id: &str, rect: Option<Rect>) {
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<State>(key(id));
        s.rect = rect;
        if rect.is_none() {
            s.away = None;
            s.alpha = None;
        }
    });
}

/// `{"tools": 0.4, "side": 1.0, "away": {"tools": 2.3, "side": null}, ...}`: the opacity each panel was drawn
/// with (null when it is not on screen) and for how many seconds the pointer has been away from it.
pub fn json(ctx: &Context) -> serde_json::Value {
    let now = ctx.input(|i| i.time);
    let st = |id: &str| ctx.data(|d| d.get_temp::<State>(key(id))).filter(|s| s.rect.is_some());
    let alpha = |id: &str| st(id).and_then(|s| s.alpha);
    let away = |id: &str| st(id).and_then(|s| s.away).map(|t| now - t);
    serde_json::json!({ "tools": alpha(TOOLS), "side": alpha(SIDE), "away": {"tools": away(TOOLS), "side": away(SIDE)}, "faded": FADED, "delay": DELAY })
}

/// Fill of a panel frame at opacity `a`.
pub fn fill(c: egui::Color32, a: f32) -> egui::Color32 {
    if a >= 1.0 { c } else { c.gamma_multiply(a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_is_on_except_under_the_port() {
        set_driven(false);
        assert!(on(None));
        set_driven(true);
        assert!(!on(None));
        assert!(on(Some(true)));
        assert!(!on(Some(false)));
        set_driven(false);
    }
}
