//! The work mode on screen: its switch on the top bar, its tools on the strip, its keys in the hint line,
//! and the switch itself — the tool in hand put down cleanly, the selection kept only where it still fits.
//! What a mode is lives in `crate::modes`.

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Tab, Tool, UiState, browser, handles, keycap, theme, toolgroups};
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
    let resp = resp.on_hover_text(crate::cmds::fill(&format!("Режим: {} — {}.\nВ режиме под рукой только его инструменты, а нажатием {{mouse:left}} выбираются только его вещи.\nAlt+1…Alt+{} — сменить режим", d.label, d.about, MODES.len())));
    egui::Popup::menu(&resp).width(330.0).show(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for m in MODES.iter() {
            // the row is as tall as its wrapped line on what the mode is for
            let w = ui.available_width();
            let about = ui.painter().layout(crate::cmds::fill(m.about), egui::FontId::proportional(11.0), theme::TEXT_FAINT, w - 44.0);
            let (r, row) = ui.allocate_exact_size(egui::vec2(w, (21.0 + about.size().y + 5.0).max(40.0)), egui::Sense::click());
            let here = m.mode == cur;
            if here {
                ui.painter().rect_filled(r, theme::RADIUS, theme::ACCENT_BG);
            } else if row.hovered() {
                ui.painter().rect_filled(r, theme::RADIUS, theme::SURFACE_HI);
            }
            let c = if here { theme::ACCENT } else { egui::Color32::from_gray(210) };
            icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.left() + 18.0, r.center().y), egui::vec2(20.0, 20.0)), m.icon, c, set);
            ui.painter().text(egui::pos2(r.left() + 36.0, r.top() + 12.0), egui::Align2::LEFT_CENTER, m.label, egui::FontId::proportional(14.0), if here { theme::TEXT } else { egui::Color32::from_gray(215) });
            let key = keycap::mode(m.mode);
            ui.painter().text(egui::pos2(r.right() - 8.0, r.top() + 12.0), egui::Align2::RIGHT_CENTER, &key, egui::FontId::proportional(11.5), theme::TEXT_DIM);
            keycap::note_menu(ui.ctx(), format!("workmode:{}", m.code), &key);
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
    let all = modes::tools(mode, false);
    // a lesson step pointing at a tool «Простой» keeps behind «…» opens it: the pointer has nothing to show else
    if simple && !*more {
        let front = modes::tools(mode, true);
        *more = all.iter().any(|d| !front.iter().any(|f| f.id == d.id) && crate::lessons::points_at(ui.ctx(), &format!("tool:{}", d.label)));
    }
    let shown = modes::tools(mode, simple && !*more);
    if all.is_empty() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(theme::faint(crate::cmds::fill("Нажатием {mouse:left} выбираются только вещи этого режима"))).wrap());
        return;
    }
    for (i, d) in shown.iter().enumerate() {
        let on = row.is_some_and(|r| super::toolgroups::merged(r) == d.id);
        let cap = keycap::mode_tool(i);
        let key = if i < 9 { format!(" ({})", i + 1) } else { String::new() };
        let tip = crate::cmds::fill(&format!("{}{key}\n{}", d.label, d.hint));
        let before = ui.cursor().min;
        if theme::tool_tile_key(ui, set, d.icon, d.label, &tip, on, ready || d.always, h, cap.as_deref()) {
            run.push(d.cmd);
            *mode_req = d.mode;
        }
        let mark = format!("mode:tool:{}", d.id);
        let rect = egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h));
        theme::mark(ui.ctx(), mark.clone(), rect);
        for a in super::toolgroups::alias_marks(d.id) {
            theme::mark(ui.ctx(), a, rect);
        }
        // a lesson step pointing at a tile below the column's fold brings it into sight
        let pointed = std::iter::once(format!("tool:{}", d.label)).chain(super::toolgroups::alias_marks(d.id)).any(|m| crate::lessons::points_at(ui.ctx(), &m));
        if !ui.clip_rect().contains_rect(rect) && pointed {
            ui.scroll_to_rect(rect, None);
        }
        if let Some(k) = cap.as_deref().filter(|_| keycap::drawn(ui.ctx(), &format!("tool:{}", d.label))) {
            keycap::note(ui.ctx(), mark, k);
        }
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
        return Some(format!("{}: нажатием {{mouse:left}} выбираются только вещи этого режима · {all} — все инструменты", mode.def().label));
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
            switch(world, m, true, true);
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
        let mode = toolgroups::mode_now(&u.tool, u.terrain.brush, kind, u.shape.hole);
        (u.tool.clone(), toolgroups::holding(&u.tool, mode).map(|d| d.id))
    };
    if !modes::holds_tool(cur, &tool, row) {
        if let Some(m) = modes::home_of_tool(&tool, row) {
            switch(world, m, false, true);
        }
    }
}

/// Lets go of whatever the pointer is doing in the views, keeping the tool in hand: a drag goes back, a
/// sculpt stroke is finished, a frame, a block or a cut line being drawn is forgotten.
pub fn let_go(world: &mut World) {
    handles::cancel(world);
    if world.get_resource::<crate::sculpt::Stroke>().is_some_and(|s| s.id.is_some()) {
        crate::sculpt::finish(world);
    }
    super::frame::end(world);
    let mut u = world.resource_mut::<UiState>();
    u.grips.drag = None;
    u.block = None;
    u.block_box = None;
    u.cutl.reset();
    u.bevel.drag_off();
    u.press = None;
    u.cut.drag = None;
    u.stroke = None;
    u.drag = None;
    u.extra.ortho.drop_drags();
    u.rope.drag = None;
    u.ladder.drag = None;
    u.outline.armed = false;
    u.hist.pinned = None;
    u.hist.hover = None;
    if let Some(e) = u.outline.edit.as_mut() {
        e.drag = None;
    }
    drop(u);
    if let Some(mut s) = world.get_resource_mut::<crate::shape::ShapeDraw>() {
        s.pts.drag = None;
        s.edit.drag = None;
    }
    if let Some(mut b) = world.get_resource_mut::<crate::build::BuildUi>() {
        if let Some(d) = b.draw.as_mut() {
            d.press = None;
        }
    }
    if let Some(mut c) = world.get_resource_mut::<crate::cordon::CordonUi>() {
        c.let_go();
    }
}

/// A change of permissions can arrive between the press and release of a drag.
pub(crate) fn put_down_edits(world: &mut World) -> bool {
    let Some(u) = world.get_resource::<UiState>() else { return false };
    let tool_down = !matches!(u.tool, Tool::Select | Tool::Measure | Tool::Figure)
        && world.get_resource::<ButtonInput<MouseButton>>().is_some_and(|b| b.pressed(MouseButton::Left));
    let mut editing = tool_down || u.hd.dragging() || u.grips.drag.is_some() || u.stroke.is_some() || u.block.is_some() || u.extra.ortho.editing();
    if !matches!(u.tool, Tool::Measure | Tool::Figure) {
        let was_faces = u.tool == Tool::Faces;
        world.resource_mut::<UiState>().tool = Tool::Select;
        if was_faces {
            crate::faces::leave(world);
        }
    }
    if let Some(mut s) = world.get_resource_mut::<crate::shape::ShapeDraw>() {
        editing |= s.armed || s.edit.drag.is_some();
        s.armed = false;
        if s.edit.drag.is_some() {
            s.edit = s.sel.as_ref().map(|(_, spec, _)| crate::points::Points::from(spec.pts.clone(), spec.widths.clone(), spec.closed)).unwrap_or_default();
        }
    }
    if let Some(mut w) = world.get_resource_mut::<crate::water::WaterDraw>() {
        editing |= w.armed;
        w.armed = false;
        w.start = None;
    }
    if let Some(mut t) = world.get_resource_mut::<crate::disp_new::TerrainDraw>() {
        editing |= t.armed;
        t.armed = false;
        t.start = None;
    }
    if let Some(mut c) = world.get_resource_mut::<crate::cordon::CordonUi>() {
        editing |= c.edit;
        c.edit = false;
    }
    if let Some(mut b) = world.get_resource_mut::<crate::build::BuildUi>() {
        if b.draw.is_some() || b.grab.is_some() || b.slide.is_some() || b.egrab.is_some() || b.roof_slide.is_some() || b.hatch_slide.is_some() {
            editing = true;
            while b.back() {}
        }
    }
    let_go(world);
    editing
}

/// Into mode `m`. With `end_tool` the tool in hand is put down and whatever it was dragging is dropped,
/// not applied; a tool that brought the mode along stays in hand. With `trim` the selection keeps only
/// what the new mode picks (a group stays whole while one of its things fits); navigation that chose the
/// mode for its selection passes false.
pub fn switch(world: &mut World, m: Mode, end_tool: bool, trim: bool) {
    if end_tool {
        let_go(world);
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
        let was_faces = u.tool == Tool::Faces;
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
        drop(u);
        if was_faces {
            crate::faces::leave(world);
        }
    }
    world.resource_mut::<crate::editor::ViewState>().mode = m;
    world.resource_mut::<UiState>().mode_note = None;
    if trim {
        // a group is one thing: it stays selected while any of its things or blocks fits the new mode
        let sel: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
        let bsel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
        let mut fits: Vec<u64> = sel.iter().copied().filter(|id| modes::ent_ok(world, *id)).collect();
        fits.extend(bsel.iter().copied().filter(|id| modes::brush_ok(world, *id)));
        let keep: std::collections::HashSet<u64> = world.get_resource::<crate::tools::Groups>().map_or_else(|| fits.clone(), |g| g.expand(&fits)).into_iter().collect();
        let gone: Vec<u64> = sel.into_iter().filter(|id| !keep.contains(id)).collect();
        if !gone.is_empty() {
            world.resource_mut::<Actions>().push(Action::Select { ids: Some(gone), add: false, remove: true, toggle: false, clear: false, min: None, max: None, exact: true });
        }
        let gone_brushes: Vec<u64> = bsel.into_iter().filter(|id| !keep.contains(id)).collect();
        if !gone_brushes.is_empty() {
            world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "select".into(), ids: Some(gone_brushes), remove: true, exact: true, ..Default::default() }));
        }
    }
    let tip = keys_line(m, world.resource::<Settings>().simple).map(|t| crate::mouse::words(&t));
    crate::wlog!("режим: {} ({})", m.def().label, tip.unwrap_or_default());
}

/// The selection keeps only what the current mode picks, at once rather than through the action queue
/// (a group stays whole while one of its things fits).
pub fn trim_now(world: &mut World) {
    let sel: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    let bsel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    let mut fits: Vec<u64> = sel.iter().copied().filter(|id| modes::ent_ok(world, *id)).collect();
    fits.extend(bsel.iter().copied().filter(|id| modes::brush_ok(world, *id)));
    let keep: std::collections::HashSet<u64> = world.get_resource::<crate::tools::Groups>().map_or_else(|| fits.clone(), |g| g.expand(&fits)).into_iter().collect();
    world.resource_mut::<Selection>().ids.retain(|id| keep.contains(id));
    let gone_brushes: Vec<u64> = bsel.into_iter().filter(|id| !keep.contains(id)).collect();
    if !gone_brushes.is_empty() && world.contains_resource::<crate::brushes::Brushes>() {
        crate::brushes::deselect(world, &gone_brushes);
    }
}

/// A short note by the cursor about what the mode did or did not pick; `go` makes the mode's name a
/// button that switches to it.
pub struct Note {
    pub text: String,
    pub go: Option<Mode>,
    at: Option<egui::Pos2>,
    since: std::time::Instant,
    /// Since when the pointer rests on the button.
    rest: Option<std::time::Instant>,
}

const NOTE_FOR: f32 = 6.0;
/// The button takes a press only after the pointer has rested on it this long: a click meant for the view
/// that lands on a note that just appeared there goes through to the view.
const REST_S: f32 = 0.25;

impl Note {
    /// Where it was put, once drawn.
    pub fn at(&self) -> Option<egui::Pos2> {
        self.at
    }
}

pub fn say(world: &mut World, text: String, go: Option<Mode>) {
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        say_ui(&mut u, text, go);
    }
}

/// [`say`] from the interface, which holds `UiState` itself.
pub fn say_ui(u: &mut UiState, text: String, go: Option<Mode>) {
    u.mode_note = Some(Note { text, go, at: None, since: std::time::Instant::now(), rest: None });
}

/// The note, where the pointer was when it was said, kept inside the view; it stays while the pointer is on it.
pub fn note(ctx: &egui::Context, u: &mut UiState, view: egui::Rect) {
    let Some(n) = u.mode_note.as_mut() else { return };
    let pointer = ctx.pointer_latest_pos();
    // a pointer over a panel puts the note at the view's edge next to it
    let at = *n.at.get_or_insert_with(|| pointer.map(|p| view.clamp(p)).unwrap_or(view.center()) + egui::vec2(16.0, -16.0));
    let over = egui::Id::new("mode_note");
    if ctx.memory(|m| m.area_rect(over.with("go"))).is_some_and(|r| pointer.is_some_and(|p| r.contains(p))) {
        n.since = std::time::Instant::now();
        n.rest.get_or_insert(n.since);
    } else {
        n.rest = None;
    }
    let armed = n.rest.is_some_and(|t| t.elapsed().as_secs_f32() >= REST_S);
    let age = n.since.elapsed().as_secs_f32();
    if age > NOTE_FOR {
        u.mode_note = None;
        return;
    }
    ctx.request_repaint();
    let alpha = ((NOTE_FOR - age) / 0.5).clamp(0.0, 1.0);
    let (text, go) = (n.text.clone(), n.go);
    let mut switch_to = None;
    let max_w = (view.width() * 0.6).clamp(200.0, 420.0);
    // above the pointer, clear of the hover label that egui puts below it
    let at = egui::pos2(at.x.min(view.right() - max_w - 8.0).max(view.left() + 8.0), at.y.min(view.bottom() - 40.0).max(view.top() + 120.0));
    // the text lets clicks through to the view under it: the note sits where the next click may well go;
    // only its button takes the pointer, and only once the pointer rests on it
    let r = egui::Area::new(over).order(egui::Order::Foreground).interactable(false).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(at).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW.gamma_multiply(alpha)).stroke(egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(alpha))).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_max_width(max_w);
            ui.add(egui::Label::new(egui::RichText::new(&text).size(13.0).color(theme::TEXT.gamma_multiply(alpha))).wrap());
        });
    });
    let mut rect = r.response.rect;
    if let Some(m) = go {
        let b = egui::Area::new(over.with("go")).order(egui::Order::Foreground).interactable(armed).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(rect.left_top() - egui::vec2(0.0, 3.0)).show(ctx, |ui| {
            ui.add(egui::Button::new(format!("Перейти в «{}» ({})", m.def().label, m.key_text())).wrap_mode(egui::TextWrapMode::Extend))
        });
        theme::mark(ctx, "modenote:go", b.inner.rect);
        if b.inner.clicked() {
            switch_to = Some(m);
        }
        rect = rect.union(b.response.rect);
    }
    theme::mark(ctx, "modenote", rect);
    if let Some(m) = switch_to {
        u.mode_req = Some(m);
        u.mode_note = None;
    }
}
