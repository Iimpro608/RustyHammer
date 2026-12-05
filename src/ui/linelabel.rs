//! Words next to a drawn line: its length, how level it is and which way it runs in plan. One place for
//! every tool that draws lines (the ruler, walls, fences, outlines, roads), so they all say it alike.

use bevy_egui::egui;

use super::theme;

/// Source units per metre.
const M: f64 = crate::tools::UNITS_PER_M as f64;
/// Rise under this over the whole line is level: half a unit is below what the grid can place.
const LEVEL_RISE: f64 = 0.5;
/// Off an axis by less than this is on it.
const AXIS_DEG: f64 = 0.05;
/// Lines shorter than this in plan have no direction worth naming.
const PLAN_MIN: f64 = 1.0;

/// What a line from `a` to `b` (Source units, z up) is, as numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angles {
    pub length: f64,
    /// Rise over the run, degrees: positive up from `a` to `b`. None for an upright line.
    pub slope: Option<f64>,
    pub level: bool,
    /// Off the nearest plan axis, degrees 0..45; None when the line has no length in plan.
    pub axis_off: Option<f64>,
    /// Turn from the previous line in plan, degrees 0..180.
    pub turn: Option<f64>,
}

fn plan(a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    (b[0] - a[0], b[1] - a[1])
}

pub fn angles(a: [f64; 3], b: [f64; 3], prev: Option<[f64; 3]>) -> Angles {
    let (dx, dy) = plan(a, b);
    let dz = b[2] - a[2];
    let run = dx.hypot(dy);
    let length = run.hypot(dz);
    let level = dz.abs() < LEVEL_RISE;
    // upright only when there is next to no run at all, not merely a short one
    let upright = run < 1e-3 || run < dz.abs() * 1e-3;
    let slope = (!upright).then(|| if level { 0.0 } else { dz.atan2(run).to_degrees() });
    let axis_off = (run >= PLAN_MIN).then(|| {
        let h = dy.atan2(dx).to_degrees().rem_euclid(90.0);
        h.min(90.0 - h)
    });
    let turn = prev.and_then(|p| {
        let (px, py) = plan(p, a);
        if px.hypot(py) < PLAN_MIN || run < PLAN_MIN {
            return None;
        }
        let d = (dy.atan2(dx) - py.atan2(px)).to_degrees().rem_euclid(360.0);
        Some(if d > 180.0 { 360.0 - d } else { d })
    });
    Angles { length, slope, level, axis_off, turn }
}

fn num(x: f64, places: usize) -> String {
    crate::names::num(x, places)
}

/// Degrees as people say them: whole ones, a tenth below ten.
fn deg(x: f64) -> String {
    let x = x.abs();
    if x < 9.95 && (x - x.round()).abs() >= 0.05 { format!("{}°", num(x, 1)) } else { format!("{}°", num(x.round(), 0)) }
}

/// «3,20 м (168 ед.)».
pub fn length(l: f64) -> String {
    format!("{} м ({} ед.)", num(l / M, 2), num(l, 0))
}

/// How level the line is: «ровно», «уклон 3° вверх», «отвесно».
pub fn slope_words(g: &Angles) -> String {
    match g.slope {
        None if g.length >= LEVEL_RISE => "отвесно".into(),
        None => String::new(),
        Some(_) if g.level => "ровно".into(),
        Some(s) => format!("уклон {} {}", deg(s), if s > 0.0 { "вверх" } else { "вниз" }),
    }
}

/// Which way it runs in plan: «ровно по оси» or «к оси 12°», and «поворот 90°» from the line before.
pub fn plan_words(g: &Angles) -> String {
    let mut out = Vec::new();
    if let Some(t) = g.turn {
        out.push(format!("поворот {}", deg(t)));
    }
    match g.axis_off {
        Some(o) if o < AXIS_DEG => out.push("ровно по оси".into()),
        Some(o) => out.push(format!("к оси {}", deg(o))),
        None => {}
    }
    out.join(" · ")
}

/// The whole label: length on the first line, slope and plan on the second.
pub fn words(a: [f64; 3], b: [f64; 3], prev: Option<[f64; 3]>) -> String {
    let g = angles(a, b, prev);
    let second: Vec<String> = [slope_words(&g), plan_words(&g)].into_iter().filter(|s| !s.is_empty()).collect();
    if second.is_empty() { length(g.length) } else { format!("{}\n{}", length(g.length), second.join(" · ")) }
}

/// Room kept free around the pointer, interface points: a label never sits under it.
const CURSOR_CLEAR: f32 = 26.0;

/// A label over the view at `at` (interface points), moved off the pointer when it would cover it. Returns
/// where it went.
pub fn paint(ctx: &egui::Context, layer: &str, at: egui::Pos2, text: String, color: egui::Color32, cursor: Option<egui::Pos2>) -> egui::Rect {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new(layer)));
    let g = painter.layout_no_wrap(text, egui::FontId::proportional(13.5), color);
    let mut r = egui::Rect::from_center_size(at, g.size() + egui::vec2(12.0, 8.0));
    if let Some(c) = cursor {
        let keep = egui::Rect::from_center_size(c, egui::vec2(CURSOR_CLEAR * 2.0, CURSOR_CLEAR * 2.0));
        if r.intersects(keep) {
            // above the pointer, or below it when there is no room above
            let up = keep.top() - 4.0 - r.bottom();
            let down = keep.bottom() + 4.0 - r.top();
            let shift = if r.top() + up > ctx.content_rect().top() + 4.0 { up } else { down };
            r = r.translate(egui::vec2(0.0, shift));
        }
    }
    // kept over the view: at a large interface scale the view is narrow and a label by its edge would lie over
    // the panels
    let view = theme::view_rect();
    if view.width() > r.width() {
        r = r.translate(egui::vec2((view.left() - r.left()).max(0.0) + (view.right() - r.right()).min(0.0), 0.0));
    }
    if view.height() > r.height() {
        r = r.translate(egui::vec2(0.0, (view.top() - r.top()).max(0.0) + (view.bottom() - r.bottom()).min(0.0)));
    }
    theme::over_view_box(&painter, r, 4.0);
    painter.galley(r.min + egui::vec2(6.0, 4.0), g, egui::Color32::WHITE);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_line_on_an_axis() {
        let g = angles([0.0, 0.0, 10.0], [256.0, 0.0, 10.0], None);
        assert!(g.level && g.slope == Some(0.0));
        assert_eq!(slope_words(&g), "ровно");
        assert_eq!(plan_words(&g), "ровно по оси");
        assert_eq!(words([0.0, 0.0, 10.0], [256.0, 0.0, 10.0], None), "4,88 м (256 ед.)\nровно · ровно по оси");
    }

    #[test]
    fn a_known_slope() {
        // rise 16 over a run of 256: 3.58°
        let g = angles([0.0, 0.0, 0.0], [0.0, 256.0, 16.0], None);
        assert!(!g.level);
        assert!((g.slope.unwrap() - 3.576).abs() < 0.01);
        assert_eq!(slope_words(&g), "уклон 3,6° вверх");
        let down = angles([0.0, 256.0, 16.0], [0.0, 0.0, 0.0], None);
        assert_eq!(slope_words(&down), "уклон 3,6° вниз");
        // a rise under half a unit is level
        assert_eq!(slope_words(&angles([0.0, 0.0, 0.0], [512.0, 0.0, 0.4], None)), "ровно");
        // a 45° ramp says whole degrees
        assert_eq!(slope_words(&angles([0.0, 0.0, 0.0], [100.0, 0.0, 100.0], None)), "уклон 45° вверх");
    }

    #[test]
    fn a_right_angle_turn_and_off_the_axis() {
        let g = angles([256.0, 0.0, 0.0], [256.0, 256.0, 0.0], Some([0.0, 0.0, 0.0]));
        assert_eq!(g.turn.map(|t| t.round()), Some(90.0));
        assert_eq!(plan_words(&g), "поворот 90° · ровно по оси");
        // 30° off the x axis
        let a = 30f64.to_radians();
        let g = angles([0.0, 0.0, 0.0], [100.0 * a.cos(), 100.0 * a.sin(), 0.0], None);
        assert_eq!(plan_words(&g), "к оси 30°");
        // straight on: no turn
        let g = angles([100.0, 0.0, 0.0], [200.0, 0.0, 0.0], Some([0.0, 0.0, 0.0]));
        assert_eq!(g.turn.map(|t| t.round()), Some(0.0));
    }

    #[test]
    fn an_upright_line() {
        let g = angles([0.0, 0.0, 0.0], [0.0, 0.0, 128.0], None);
        assert_eq!(slope_words(&g), "отвесно");
        assert_eq!(plan_words(&g), "");
        assert_eq!(words([0.0, 0.0, 0.0], [0.0, 0.0, 128.0], None), "2,44 м (128 ед.)\nотвесно");
        // a short level line is level, not upright
        assert_eq!(slope_words(&angles([0.0, 0.0, 0.0], [0.75, 0.0, 0.0], None)), "ровно");
    }
}
