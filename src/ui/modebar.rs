//! The work mode on screen: its switch on the top bar, its tools on the strip, its keys in the hint line,
//! and the switch itself — the tool in hand put down cleanly, the selection kept only where it still fits.
//! What a mode is lives in `crate::modes`.

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tab, Tool, UiState, browser, handles, theme, toolgroups};
use crate::actions::{Action, Actions};
use crate::cmds::Cmd;
use crate::editor::Selection;
use crate::icons::{self, IconSet};
use crate::modes::{self, MODES, Mode, Panel};
use crate::settings::Settings;

const H: f32 = 28.0;
const FONT: f32 = 13.0;

/// Width of the switch on the top bar for this mode, to lay the bar out before drawing it; `compact` is
/// its icon alone, for a narrow window.
pub fn switcher_width(ui: &egui::Ui, m: Mode, compact: bool) -> f32 {
    let t = if compact { 0.0 } else { ui.painter().layout_no_wrap(m.def().label.to_string(), egui::FontId::proportional(FONT), theme::TEXT).size().x + 4.0 };
    30.0 + t + 18.0
}

/// The mode switch: the mode's icon and name; a click opens the list of modes with their keys.
pub fn switcher(ui: &mut egui::Ui, set: &IconSet, cur: Mode, compact: bool, req: &mut Option<Mode>) -> egui::Rect {
    let d = cur.def();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(switcher_width(ui, cur, compact), H), egui::Sense::click());
    // a mode other than «Всё» is lit, so it is never forgotten that some tools are not at hand
    let on = cur != Mode::All;
    let bg = if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::SURFACE };
    ui.painter().rect(rect, theme::RADIUS, bg, egui::Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
    let fg = if on { theme::ACCENT } else { egui::Color32::from_gray(200) };
    icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), egui::vec2(16.0, 16.0)), d.icon, fg, set);
    if !compact {
        ui.painter().text(egui::pos2(rect.left() + 30.0, rect.center().y), egui::Align2::LEFT_CENTER, d.label, egui::FontId::proportional(FONT), if on { theme::TEXT } else { egui::Color32::from_gray(200) });
    }
    // the font has no ▾: the opening arrow is drawn
    let c = egui::pos2(rect.right() - 11.0, rect.center().y + 1.0);
    ui.painter().add(egui::Shape::convex_polygon(vec![c + egui::vec2(-4.0, -2.5), c + egui::vec2(4.0, -2.5), c + egui::vec2(0.0, 2.5)], theme::TEXT_DIM, egui::Stroke::NONE));
    theme::mark(ui.ctx(), "top:workmode", rect);
    let resp = resp.on_hover_text(format!("Режим: {} — {}.\nВ режиме под рукой только его инструменты, щелчок выбирает только его вещи.\nAlt+1…Alt+{} — сменить режим", d.label, d.about, MODES.len()));
    egui::Popup::menu(&resp).width(330.0).show(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, m) in MODES.iter().enumerate() {
            let (r, row) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 40.0), egui::Sense::click());
            let here = m.mode == cur;
            if here {
                ui.painter().rect_filled(r, theme::RADIUS, theme::ACCENT_BG);
            } else if row.hovered() {
                ui.painter().rect_filled(r, theme::RADIUS, theme::SURFACE_HI);
            }
            let c = if here { theme::ACCENT } else { egui::Color32::from_gray(210) };
            icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.left() + 18.0, r.center().y), egui::vec2(20.0, 20.0)), m.icon, c, set);
            ui.painter().text(egui::pos2(r.left() + 36.0, r.top() + 12.0), egui::Align2::LEFT_CENTER, m.label, egui::FontId::proportional(14.0), if here { theme::TEXT } else { egui::Color32::from_gray(215) });
            ui.painter().text(egui::pos2(r.right() - 8.0, r.top() + 12.0), egui::Align2::RIGHT_CENTER, format!("Alt+{}", i + 1), egui::FontId::proportional(11.5), theme::TEXT_DIM);
            let about = ui.painter().layout(m.about.to_string(), egui::FontId::proportional(11.0), theme::TEXT_FAINT, r.width() - 44.0);
            ui.painter().galley(egui::pos2(r.left() + 36.0, r.top() + 21.0), about, theme::TEXT_FAINT);
            theme::mark(ui.ctx(), format!("workmode:{}", m.code), r);
            if row.clicked() {
                *req = Some(m.mode);
                ui.close();
            }
        }
    });
    rect
}

/// The mode's tools on the strip, one tile each, numbered by their keys. In «Простой» the others wait
/// behind «…».
#[allow(clippy::too_many_arguments)]
pub fn strip(ui: &mut egui::Ui, set: &IconSet, mode: Mode, simple: bool, more: &mut bool, row: Option<&str>, h: f32, ready: bool, run: &mut Vec<Cmd>, mode_req: &mut Option<&'static str>) {
    let shown = modes::tools(mode, simple && !*more);
    let all = modes::tools(mode, false);
    if all.is_empty() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(theme::faint("Щелчок выбирает только вещи этого режима")).wrap());
        return;
    }
    for (i, d) in shown.iter().enumerate() {
        let on = row == Some(d.id);
        let key = if i < 9 { format!(" ({})", i + 1) } else { String::new() };
        let tip = format!("{}{key}\n{}", d.label, d.hint);
        let before = ui.cursor().min;
        if theme::tool_tile_sized(ui, set, d.icon, d.label, &tip, on, ready || d.always, h) {
            run.push(d.cmd);
            *mode_req = d.mode;
        }
        theme::mark(ui.ctx(), format!("mode:tool:{}", d.id), egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h)));
    }
    if simple && all.len() > shown.len() {
        let rest: Vec<&str> = all.iter().filter(|d| !shown.iter().any(|s| s.id == d.id)).map(|d| d.label).collect();
        let before = ui.cursor().min;
        if theme::tool_tile_sized(ui, set, crate::icons::Icon::More, "…", &format!("Остальные: {}", rest.join(", ")), false, true, h) {
            *more = true;
        }
        theme::mark(ui.ctx(), "mode:more", egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h)));
    }
}

/// How many tiles the strip of a mode takes, for sizing them.
pub fn tile_count(mode: Mode, simple: bool, more: bool) -> usize {
    let shown = modes::tools(mode, simple && !more).len();
    let all = modes::tools(mode, false).len();
    shown.max(1) + usize::from(simple && all > shown)
}

/// The hint line in a mode with nothing in hand: its keys.
pub fn keys_line(mode: Mode, simple: bool) -> Option<String> {
    if mode == Mode::All {
        return None;
    }
    let keys: Vec<String> = modes::tools(mode, simple).iter().take(9).enumerate().map(|(i, d)| format!("{} {}", i + 1, d.label)).collect();
    let all = Mode::All.key_text();
    if keys.is_empty() {
        return Some(format!("{}: щелчок выбирает только вещи этого режима · {all} — все инструменты", mode.def().label));
    }
    Some(format!("{}: {} · {all} — все инструменты", mode.def().label, keys.join(" · ")))
}

/// Switches the mode asked for, and follows a tool taken another way (the command search, a lesson, a
/// tile of the start screen) into its own mode.
pub fn apply(world: &mut World) {
    if world.get_resource::<UiState>().is_none() || world.get_resource::<crate::editor::ViewState>().is_none() {
        return;
    }
    let cur = modes::current(world);
    if let Some(m) = world.resource_mut::<UiState>().mode_req.take() {
        if m != cur {
            switch(world, m, true);
        }
        let mut u = world.resource_mut::<UiState>();
        if let Some(c) = u.mode_then.take() {
            u.extra.cmds.push(c);
        }
        return;
    }
    if cur == Mode::All {
        return;
    }
    let (tool, row) = {
        let u = world.resource::<UiState>();
        let kind = world.get_resource::<crate::build::BuildUi>().map_or(crate::build::Kind::Wall, |b| b.kind);
        let mode = toolgroups::mode_now(&u.tool, u.terrain.brush, kind);
        (u.tool.clone(), toolgroups::holding(&u.tool, mode).map(|d| d.id))
    };
    if !modes::holds_tool(cur, &tool, row) {
        if let Some(m) = modes::home_of_tool(&tool, row) {
            switch(world, m, false);
        }
    }
}

/// Into mode `m`. With `end_tool` the tool in hand is put down and whatever it was dragging is dropped,
/// not applied; a tool that brought the mode along stays in hand.
pub fn switch(world: &mut World, m: Mode, end_tool: bool) {
    if end_tool {
        handles::cancel(world);
        let stroke = world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some());
        if stroke {
            crate::sculpt::finish(world);
        }
        if let Some(mut b) = world.get_resource_mut::<crate::build::BuildUi>() {
            while b.back() {}
        }
        let water = world.get_resource::<crate::water::WaterDraw>().is_some_and(|w| w.armed);
        let ground = world.get_resource::<crate::disp_new::TerrainDraw>().is_some_and(|d| d.armed);
        {
            let mut a = world.resource_mut::<Actions>();
            if water {
                a.push(Action::Water(crate::water::WaterReq { op: "draw".into(), on: Some(false), ..Default::default() }));
            }
            if ground {
                a.push(Action::Disp(crate::disp_make::DispReq { op: "draw".into(), on: Some(false), ..Default::default() }));
            }
        }
        let mut u = world.resource_mut::<UiState>();
        u.grips.drag = None;
        u.block = None;
        u.block_box = None;
        u.clip = None;
        u.clip_line = None;
        u.press = None;
        u.cut.drag = None;
        u.stroke = None;
        u.drag = None;
        u.overlay.pick = None;
        u.overlay.cycle = None;
        u.tool = Tool::Select;
        u.tg.open = None;
        u.tg.more = false;
        u.mode_more = false;
        match m.def().panel {
            Panel::Keep => {}
            Panel::Catalog => {
                u.tab = Tab::Browser;
                u.browser.source = browser::Source::Catalog;
            }
            Panel::Card => u.tab = Tab::Props,
            Panel::World => u.tab = Tab::World,
            Panel::Opt => u.tab = Tab::Opt,
        }
        if m != Mode::Opt && u.tab == Tab::Opt {
            u.tab = Tab::Props;
        }
    }
    world.resource_mut::<crate::editor::ViewState>().mode = m;
    // the selection keeps only what the new mode can pick
    let gone: Vec<u64> = world.resource::<Selection>().ids.iter().copied().filter(|id| !modes::ent_ok(world, *id)).collect();
    if !gone.is_empty() {
        world.resource_mut::<Actions>().push(Action::Select { ids: Some(gone), add: false, remove: true, toggle: false, clear: false, min: None, max: None, exact: true });
    }
    let bad_brush = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| s.ids.iter().any(|id| !modes::brush_ok(world, *id)));
    if bad_brush {
        world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "clear".into(), ..Default::default() }));
    }
    let tip = keys_line(m, world.resource::<Settings>().simple);
    crate::wlog!("режим: {} ({})", m.def().label, tip.unwrap_or_default());
}
