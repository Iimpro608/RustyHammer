//! Look of the interface: colours, spacing and the few widgets every panel uses.

use std::sync::Arc;

use bevy_egui::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};

use crate::icons::{self, Icon, IconSet};

pub const BG: Color32 = Color32::from_rgb(24, 25, 28);
pub const PANEL: Color32 = Color32::from_rgb(29, 31, 34);
pub const SURFACE: Color32 = Color32::from_rgb(36, 38, 42);
pub const SURFACE_HI: Color32 = Color32::from_rgb(45, 48, 53);
pub const LINE: Color32 = Color32::from_rgb(52, 55, 61);
pub const TEXT: Color32 = Color32::from_rgb(222, 222, 218);
pub const TEXT_DIM: Color32 = Color32::from_rgb(150, 151, 150);
pub const TEXT_FAINT: Color32 = Color32::from_rgb(105, 107, 108);
/// The one accent: selection, the active tool, switched-on chips.
pub const ACCENT: Color32 = Color32::from_rgb(226, 176, 92);
pub const ACCENT_BG: Color32 = Color32::from_rgb(68, 56, 36);
pub const WARN: Color32 = Color32::from_rgb(230, 160, 80);
pub const ERROR: Color32 = Color32::from_rgb(232, 110, 100);
pub const AXIS: [Color32; 3] = [Color32::from_rgb(226, 104, 96), Color32::from_rgb(134, 190, 104), Color32::from_rgb(98, 150, 230)];

/// Backing of any text drawn straight over the 3D view (hints, read-outs, labels). Opaque: egui blends in
/// linear light, so even 5 % of white snow through it lifts the backing to mid grey under pale text.
pub const OVER_VIEW: Color32 = Color32::from_rgb(17, 18, 21);
pub const OVER_VIEW_EDGE: Color32 = Color32::from_rgb(64, 67, 74);
/// Secondary text over the 3D view; TEXT_DIM is too dark for the 4.5:1 a hint needs there.
pub const OVER_VIEW_DIM: Color32 = Color32::from_rgb(190, 191, 188);

/// Paints the backing of a text over the 3D view.
pub fn over_view_box(p: &egui::Painter, r: Rect, radius: f32) {
    p.rect(r, radius, OVER_VIEW, Stroke::new(1.0, OVER_VIEW_EDGE), egui::StrokeKind::Inside);
}

/// A frame for a small panel of words and buttons floating over the 3D view.
pub fn over_view_frame() -> egui::Frame {
    egui::Frame::new().fill(OVER_VIEW).stroke(Stroke::new(1.0, OVER_VIEW_EDGE)).corner_radius(RADIUS)
}

pub const GAP: f32 = 8.0;
pub const RADIUS: u8 = 5;

pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    // The usual monospace style below also uses Fira. Fingerprints need equal-width hex digits.
    let mono = fonts.families[&egui::FontFamily::Monospace].clone();
    fonts.families.insert(egui::FontFamily::Name("fingerprint".into()), mono);
    fonts.font_data.insert("fira".into(), Arc::new(egui::FontData::from_static(include_bytes!("../../assets/FiraSans-Regular.ttf"))));
    fonts.font_data.insert("mouse".into(), Arc::new(crate::mouse::font_data()));
    for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let f = fonts.families.entry(fam).or_default();
        f.insert(0, "fira".into());
        // the mouse emblems of hints live in the private-use area no other font has
        f.push("mouse".into());
    }
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = SURFACE;
    v.window_stroke = Stroke::new(1.0, LINE);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);
    v.extreme_bg_color = BG;
    v.faint_bg_color = SURFACE;
    v.selection.bg_fill = ACCENT_BG;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    v.hyperlink_color = ACCENT;
    v.override_text_color = Some(TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive.bg_fill = SURFACE_HI;
    v.widgets.inactive.weak_bg_fill = SURFACE;
    v.widgets.hovered.bg_fill = Color32::from_rgb(56, 59, 65);
    v.widgets.hovered.weak_bg_fill = SURFACE_HI;
    v.widgets.active.bg_fill = ACCENT_BG;
    v.widgets.active.weak_bg_fill = ACCENT_BG;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(RADIUS);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(78, 82, 90));
    v.slider_trailing_fill = true;
    ctx.set_visuals(v);
    // egui drops a click whose button stayed down longer than 0.8 s by its frame clock: one slow frame
    // between press and release lost the press of a button or chip. A click is decided by distance only;
    // a drag is still a drag once the pointer moves past max_click_dist (in points, so it scales with the UI).
    ctx.options_mut(|o| o.input_options.max_click_duration = f64::INFINITY);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(6.0, 6.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.window_margin = egui::Margin::same(12);
        // egui's default bar floats over the content and hides the right end of every row: the bar keeps
        // a gutter of its own and stays faintly visible, so a beginner sees there is more below. The gutter
        // is reserved at once rather than animated in as with the solid style, whose growing bar widened a
        // resizable side panel a little on every appearance until it reached its largest size.
        s.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            floating_allocated_width: 12.0,
            bar_width: 8.0,
            floating_width: 5.0,
            bar_outer_margin: 2.0,
            foreground_color: false,
            dormant_background_opacity: 0.15,
            dormant_handle_opacity: 0.45,
            active_background_opacity: 0.4,
            active_handle_opacity: 0.7,
            ..egui::style::ScrollStyle::solid()
        };
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(17.0));
    });
}

pub fn dim(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(TEXT_DIM).size(12.5)
}

pub fn faint(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(TEXT_FAINT).size(12.0)
}

/// Small capitals over a block of controls.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(GAP * 0.5);
    // translated before the capitals: the dictionary holds titles as they are written
    ui.label(egui::RichText::new(crate::lang::tr(title).to_uppercase()).size(11.0).color(TEXT_FAINT).extra_letter_spacing(0.8));
}

/// Thin line between blocks, with breathing room.
pub fn rule(ui: &mut Ui) {
    ui.add_space(GAP * 0.5);
    let r = ui.available_rect_before_wrap();
    let y = r.top();
    ui.painter().hline(r.left()..=r.right(), y, Stroke::new(1.0, LINE));
    ui.add_space(GAP * 0.5 + 1.0);
}

/// Square icon button; the tooltip says what it does and its key.
pub fn icon_button(ui: &mut Ui, set: &IconSet, icon: Icon, tip: &str, active: bool, enabled: bool) -> Response {
    icon_button_sized(ui, set, icon, tip, active, enabled, 28.0)
}

/// Remembers where a widget was this frame, so the checks over the control port can aim the mouse at it.
static WORK: std::sync::Mutex<Option<Rect>> = std::sync::Mutex::new(None);

/// The window area between the top bar and the status line: windows are kept inside it, so a large
/// interface never pushes one over the menus.
pub fn work_rect() -> Rect {
    WORK.lock().ok().and_then(|w| *w).unwrap_or(Rect::EVERYTHING)
}

/// A scroll height of `want` points, lowered so a window with `chrome` points of title, header and buttons
/// around it still fits the work area (a large interface on a small screen).
pub fn fit_h(want: f32, chrome: f32) -> f32 {
    let w = work_rect();
    if w.is_finite() { want.min((w.height() - chrome).max(120.0)) } else { want }
}

static VIEW: std::sync::Mutex<Option<Rect>> = std::sync::Mutex::new(None);

/// The 3D view between the tool column and the side panel, as the last frame laid it out.
pub fn view_rect() -> Rect {
    VIEW.lock().ok().and_then(|w| *w).unwrap_or_else(work_rect)
}

pub fn set_view_rect(r: Rect) {
    if let Ok(mut w) = VIEW.lock() {
        *w = Some(r);
    }
}

static CLEAR: std::sync::Mutex<Option<Rect>> = std::sync::Mutex::new(None);

/// A card over the view that boxes at the cursor step away from (the lesson card, drawn above them), as the
/// last frame laid it out; None when there is none.
pub fn set_keep_clear(r: Option<Rect>) {
    if let Ok(mut w) = CLEAR.lock() {
        *w = r;
    }
}

fn keep_clear() -> Option<Rect> {
    CLEAR.lock().ok().and_then(|w| *w)
}

pub fn set_work_rect(r: Rect) {
    if let Ok(mut w) = WORK.lock() {
        *w = Some(r);
    }
}

/// The body of a menu or a window that scrolls only once it is taller than the room down to the bottom of the
/// window (a large interface on a small screen); one that fits is laid out as it always was. Whether it fits is
/// known from its own height, kept from the last frame it was laid out whole.
pub fn fit_scroll<R>(ui: &mut Ui, id: &str, bottom: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let key = egui::Id::new(("fit_scroll", id));
    let room = (bottom - ui.cursor().top() - 8.0).max(120.0);
    // the height laid out whole, and whether the last frame scrolled
    let last: Option<(f32, bool)> = ui.data(|d| d.get_temp(key));
    // a body that scrolls stays scrolled until it is clearly shorter than the room: the two ways of measuring
    // differ by the gap after the last row, and a body on the edge would flip between them every frame
    let scroll = last.is_some_and(|(h, was)| if was { h > room - 8.0 } else { h > room + 0.5 });
    if scroll {
        let from = marks_made(ui.ctx());
        // a menu popup offers less height than `room`: without the minimum the list shows shorter than it may
        let out = lesson_offset(ui.ctx(), key, egui::ScrollArea::vertical().id_salt(key).max_height(room).min_scrolled_height(room)).show(ui, add);
        lesson_sight(ui.ctx(), key, from, out.inner_rect, out.state.offset.y, out.content_size.y);
        // the part on screen: marks inside are not clipped, checks scroll by this one
        mark(ui.ctx(), format!("scroll:{id}"), out.inner_rect);
        let h = out.content_size.y;
        ui.data_mut(|d| d.insert_temp(key, (h, true)));
        out.inner
    } else {
        // straight into the parent, as before: a scope would add a gap even when the body is empty
        let top = ui.cursor().top();
        let r = add(ui);
        let h = ui.cursor().top() - top;
        ui.data_mut(|d| d.insert_temp(key, (h, false)));
        r
    }
}

/// Where a hint card of `width` points goes over the top of the 3D view, and the width it gets: centred, and
/// narrowed to the view when the view is narrower (a large interface on a small screen).
pub fn over_view(view: Option<Rect>, width: f32) -> (Pos2, f32) {
    let Some(v) = view else { return (pos2(120.0, 60.0), width) };
    // the card's frame adds 10 points of margin on each side
    let w = width.min(v.width() - 32.0).max(200.0);
    let x = (v.center().x - w / 2.0).max(v.left() + 6.0);
    (pos2(x, v.top() + 12.0), w)
}

/// A window's first size, cut to the work area: on a large interface a size meant for 100 % runs past the screen.
pub fn fit_size(size: [f32; 2]) -> [f32; 2] {
    let w = work_rect();
    if !w.is_finite() {
        return size;
    }
    [size[0].min((w.width() - 16.0).max(240.0)), size[1].min((w.height() - 16.0).max(160.0))]
}

/// A window sized to its content that came out taller than the work area gets a scroll bar and the work area's
/// height; one that fits is shown as it always was.
pub fn fit_window<'a>(ctx: &egui::Context, win: egui::Window<'a>, id: egui::Id) -> egui::Window<'a> {
    let w = work_rect();
    if !w.is_finite() {
        return win;
    }
    let room = (w.height() - 12.0).max(160.0);
    let key = egui::Id::new(("fit_window", id));
    // the room it was too tall for: a larger room (the interface made smaller) measures it whole again
    let tall_for: Option<f32> = ctx.data(|d| d.get_temp(key));
    let tall = tall_for.is_some_and(|r| room <= r + 0.5) || ctx.memory(|m| m.area_rect(id)).is_some_and(|r| r.height() > room + 1.0);
    if !tall {
        ctx.data_mut(|d| d.remove::<f32>(key));
        return win;
    }
    ctx.data_mut(|d| d.insert_temp(key, tall_for.map_or(room, |r| r.max(room))));
    win.vscroll(true).max_height(room - 36.0)
}

/// The lowest a menu or a window may reach: the bottom of the work area, or of the window when there is none.
pub fn bottom_room(ctx: &egui::Context) -> f32 {
    let w = work_rect();
    if w.is_finite() { w.bottom().min(ctx.content_rect().bottom()) } else { ctx.content_rect().bottom() }
}

/// Where a box of `size` goes beside the cursor at `cp` (points): right of it and below, turned to the other side
/// near an edge of the 3D view, and kept inside the view whenever it fits there.
pub fn beside_cursor(cp: Pos2, size: Vec2, gap: Vec2) -> Pos2 {
    let v = view_rect();
    let inside = |x: f32, y: f32| pos2(x.min(v.right() - 4.0 - size.x).max(v.left() + 4.0), y.min(v.bottom() - 4.0 - size.y).max(v.top() + 4.0));
    let mut x = cp.x + gap.x;
    if x + size.x > v.right() - 4.0 {
        x = cp.x - gap.x - size.x;
    }
    let mut y = cp.y + gap.y;
    if y + size.y > v.bottom() - 4.0 {
        y = cp.y - gap.y - size.y;
    }
    let at = inside(x, y);
    // a card drawn above the box would cut it: the box goes to another side of the cursor, the first one clear
    let Some(card) = keep_clear().filter(|c| c.intersects(Rect::from_min_size(at, size))) else { return at };
    let (r, l, d, u) = (cp.x + gap.x, cp.x - gap.x - size.x, cp.y + gap.y, cp.y - gap.y - size.y);
    [(x, u), (r, u), (l, u), (l, d), (r, d)]
        .into_iter()
        .map(|(x, y)| inside(x, y))
        .find(|p| !card.intersects(Rect::from_min_size(*p, size)))
        .unwrap_or(at)
}

/// Widest a line of a hint at the pointer runs before it wraps, so it fits a narrow view.
pub fn hint_wrap() -> f32 {
    (view_rect().width() - 24.0).max(160.0)
}

/// The hint at the pointer of a tool drawing in the 3D view: a dark box with the text, beside the cursor and
/// inside the view.
pub fn cursor_hint(ctx: &egui::Context, layer: &str, cp: Pos2, text: String, color: Color32, mark_as: &str) -> Rect {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new(layer)));
    let g = painter.layout(text, egui::FontId::proportional(13.0), color, hint_wrap());
    // the text 18, 20 points from the cursor, its box 5 points around it
    let at = beside_cursor(cp, g.size() + vec2(10.0, 10.0), vec2(13.0, 15.0)) + vec2(5.0, 5.0);
    let r = Rect::from_min_size(at, g.size()).expand(5.0);
    painter.rect_filled(r, 4.0, Color32::from_black_alpha(190));
    painter.galley(at, g, TEXT);
    mark(ctx, mark_as, r);
    r
}

/// Window pixels per interface point in the pass being laid out.
pub fn zoom(ctx: &egui::Context) -> f32 {
    ctx.pixels_per_point() / ctx.native_pixels_per_point().unwrap_or(1.0)
}

/// A named widget area for the control port: name, rect in points, and the window pixels per point of the
/// pass that laid it out.
pub type Mark = (String, Rect, f32);

/// The scale is read here, inside the pass, because a scale set during a pass takes effect only on the next
/// one: whoever reports the mark a frame later may already be at another scale.
pub fn mark(ctx: &egui::Context, name: impl Into<String>, r: Rect) {
    let name = name.into();
    if crate::lessons::points_at(ctx, &name) {
        crate::lessons::bring_into_view(ctx, &name, r);
    }
    let px = ctx.pixels_per_point() / ctx.native_pixels_per_point().unwrap_or(1.0);
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<Mark>>(egui::Id::new("wf_rects")).push((name, r, px)));
}

/// How many marks this pass has made so far: the start of those a scrolled body is about to make.
pub fn marks_made(ctx: &egui::Context) -> usize {
    ctx.data(|d| d.get_temp::<Vec<Mark>>(egui::Id::new("wf_rects")).map_or(0, |v| v.len()))
}

/// The offset [`lesson_sight`] asked for on the last frame, applied once.
pub fn lesson_offset(ctx: &egui::Context, key: egui::Id, area: egui::ScrollArea) -> egui::ScrollArea {
    match ctx.data_mut(|d| d.remove_temp::<f32>(key.with("lesson_to"))) {
        Some(y) => area.vertical_scroll_offset(y),
        None => area,
    }
}

/// A scrolled body (marks from `from` on, `shown` the part on screen at `offset`, `content` tall) holding the
/// button a lesson step names: scrolled to it on the next frame. Until then `seen:<name>` holds the part on
/// screen and `hidden:<name>` says none of it is, so the step does not ring an empty spot.
pub fn lesson_sight(ctx: &egui::Context, key: egui::Id, from: usize, shown: Rect, offset: f32, content: f32) {
    if !crate::lessons::pointing(ctx) {
        return;
    }
    let made: Vec<Mark> = ctx.data(|d| d.get_temp::<Vec<Mark>>(egui::Id::new("wf_rects"))).and_then(|v| v.get(from..).map(|s| s.to_vec())).unwrap_or_default();
    let mut to = None;
    for (n, r, _) in made {
        if shown.contains_rect(r) || !crate::lessons::points_at(ctx, &n) {
            continue;
        }
        to.get_or_insert(offset + r.center().y - shown.center().y);
        // the marks themselves stay whole: checks scroll by them
        let seen = r.intersect(shown);
        if seen.is_positive() {
            mark(ctx, format!("seen:{n}"), seen);
        } else {
            mark(ctx, format!("hidden:{n}"), shown);
        }
    }
    // once per step: after that the body is the user's to scroll, and a step naming two buttons far apart
    // would otherwise pull it back to the first one every frame
    let names = crate::lessons::pointed(ctx);
    let done = ctx.data(|d| d.get_temp::<Vec<String>>(key.with("lesson_seen"))).is_some_and(|n| n == names);
    if let Some(y) = to.filter(|_| !done).map(|y: f32| y.min(content - shown.height()).max(0.0)) {
        ctx.data_mut(|d| {
            d.insert_temp(key.with("lesson_to"), y);
            d.insert_temp(key.with("lesson_seen"), names);
        });
        ctx.request_repaint();
    }
}

pub fn take_marks(ctx: &egui::Context) -> Vec<Mark> {
    ctx.data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<Vec<Mark>>(egui::Id::new("wf_rects"))))
}

/// The latest rect under `name` marked so far in this pass.
pub fn marked(ctx: &egui::Context, name: &str) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Vec<Mark>>(egui::Id::new("wf_rects"))).and_then(|v| v.iter().rev().find(|(n, _, _)| n == name).map(|(_, r, _)| *r))
}

/// Marks in window pixels, each by its own scale; a later mark of the same name wins.
pub fn marks_json(marks: &[Mark]) -> serde_json::Map<String, serde_json::Value> {
    marks.iter().map(|(n, r, z)| (n.clone(), serde_json::json!([r.min.x * z, r.min.y * z, r.max.x * z, r.max.y * z]))).collect()
}

pub fn icon_button_sized(ui: &mut Ui, set: &IconSet, icon: Icon, tip: &str, active: bool, enabled: bool, size: f32) -> Response {
    icon_button_key(ui, set, icon, tip, active, enabled, size, None).0
}

/// [`icon_button_sized`] with a key cap in its bottom right corner, when the key is short enough to leave the
/// icon readable; the second value tells whether the cap was drawn.
#[allow(clippy::too_many_arguments)]
pub fn icon_button_key(ui: &mut Ui, set: &IconSet, icon: Icon, tip: &str, active: bool, enabled: bool, size: f32, key: Option<&str>) -> (Response, bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = resp.hovered() && enabled;
    let bg = if active {
        ACCENT_BG
    } else if hovered {
        SURFACE_HI
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        TEXT_FAINT.gamma_multiply(0.7)
    } else if active {
        ACCENT
    } else if hovered {
        TEXT
    } else {
        Color32::from_gray(190)
    };
    ui.painter().rect_filled(rect, RADIUS, bg);
    let isz = (size * 0.62).round();
    let ir = Rect::from_center_size(rect.center(), vec2(isz, isz));
    if !icons::paint(ui.painter(), ir, icon, fg, set) {
        // ids without art: their first letters
        let t: String = icon.meaning().chars().take(2).collect();
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t, FontId::proportional(12.0), fg);
    }
    let capped = key.is_some_and(|k| super::keycap::icon_corner(ui.painter(), rect, k));
    (if enabled { resp.on_hover_text(tip) } else { resp.on_disabled_hover_text(tip) }, capped)
}

/// A wide icon button: the icon, then its key cap beside it. For bars that can grow (the buttons over the
/// selection), where a corner cap would cover the icon.
pub fn icon_key_button(ui: &mut Ui, set: &IconSet, icon: Icon, tip: &str, active: bool, size: f32, cap: Option<&super::keycap::Cap>) -> Response {
    let room = cap.map(|c| super::keycap::size(ui.painter(), &c.slot));
    let w = size + room.map_or(0.0, |r| r.x + 3.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, size), Sense::click());
    let hovered = resp.hovered();
    let bg = if active { ACCENT_BG } else if hovered { SURFACE_HI } else { Color32::TRANSPARENT };
    let fg = if active { ACCENT } else if hovered { TEXT } else { Color32::from_gray(190) };
    ui.painter().rect_filled(rect, RADIUS, bg);
    let isz = (size * 0.62).round();
    icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(rect.left() + size / 2.0, rect.center().y), vec2(isz, isz)), icon, fg, set);
    if let Some(k) = cap.and_then(|c| c.text.as_deref()) {
        let s = super::keycap::size(ui.painter(), k);
        super::keycap::paint_at(ui.painter(), egui::pos2(rect.left() + size - 1.0, rect.center().y - s.y / 2.0), k, active);
    }
    resp.on_hover_text(tip)
}

/// Icon with a caption under it, for the tool strip.
#[allow(clippy::too_many_arguments)]
pub fn tool_tile_sized(ui: &mut Ui, set: &IconSet, icon: Icon, label: &str, tip: &str, active: bool, enabled: bool, h: f32) -> bool {
    tool_tile_key(ui, set, icon, label, tip, active, enabled, h, None)
}

/// [`tool_tile_sized`] with the key that does the same in the top right corner; a tile too narrow for the cap
/// beside its icon shows none (the key stays in the tooltip).
#[allow(clippy::too_many_arguments)]
pub fn tool_tile_key(ui: &mut Ui, set: &IconSet, icon: Icon, label: &str, tip: &str, active: bool, enabled: bool, h: f32, key: Option<&str>) -> bool {
    let size = vec2(ui.available_width(), h);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    mark(ui.ctx(), format!("tool:{label}"), rect);
    let bg = if active {
        ACCENT_BG
    } else if resp.hovered() && enabled {
        SURFACE_HI
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        TEXT_FAINT.gamma_multiply(0.7)
    } else if active {
        ACCENT
    } else {
        Color32::from_gray(205)
    };
    ui.painter().rect_filled(rect.shrink2(vec2(4.0, 1.0)), RADIUS, bg);
    if active {
        let bar = Rect::from_min_size(rect.left_top() + vec2(4.0, 10.0), vec2(2.5, rect.height() - 20.0));
        ui.painter().rect_filled(bar, 1, ACCENT);
    }
    let big = h >= 56.0;
    // a short tile keeps its caption under a smaller icon; below `bare` the caption does not fit at all and
    // the name goes into the tooltip
    let compact = h < 44.0;
    let bare = h < 38.0;
    let isz = if big { 28.0 } else if compact && !bare { 18.0 } else { 24.0 };
    let ir = if bare {
        Rect::from_center_size(rect.center(), vec2(isz, isz))
    } else if compact {
        Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 4.0 + isz / 2.0), vec2(isz, isz))
    } else {
        Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 6.0 + isz / 2.0 + if big { 2.0 } else { 1.0 }), vec2(isz, isz))
    };
    icons::paint(ui.painter(), ir, icon, fg, set);
    if !bare {
        let (dy, px) = if big { (9.0, 12.5) } else if compact { (7.5, 10.5) } else { (9.0, 11.5) };
        // a long caption in a narrow column («Река по точкам» in a one-column strip) gets smaller, not cut
        let room = rect.width() - 6.0;
        let w = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(px), fg).size().x;
        let px = if w > room { (px * room / w).max(8.0) } else { px };
        ui.painter().text(egui::pos2(rect.center().x, rect.bottom() - dy), egui::Align2::CENTER_CENTER, label, FontId::proportional(px), fg);
    }
    if let Some(k) = key {
        // the cap stays above the caption
        let room = Rect::from_min_max(rect.shrink2(vec2(4.0, 1.0)).min, egui::pos2(rect.right() - 4.0, ir.bottom()));
        if enabled && super::keycap::tile_corner(ui.painter(), room, ir, k, active) {
            super::keycap::note(ui.ctx(), format!("tool:{label}"), k);
        }
    }
    let tip = if bare { format!("{label}\n{tip}") } else { tip.to_string() };
    let resp = if enabled { resp.on_hover_text(tip) } else { resp.on_disabled_hover_text(tip) };
    enabled && resp.clicked()
}

/// Rounded chip that switches on and off; an icon goes in front when it has art.
pub fn chip(ui: &mut Ui, set: &IconSet, icon: Option<Icon>, text: &str, count: Option<usize>, on: bool) -> Response {
    chip_key(ui, set, icon, text, count, on, None)
}

/// [`chip`] with the key that does the same, dim, after its words.
pub fn chip_key(ui: &mut Ui, set: &IconSet, icon: Option<Icon>, text: &str, count: Option<usize>, on: bool, cap: Option<&super::keycap::Cap>) -> Response {
    let font = FontId::proportional(12.5);
    let label = match count {
        Some(n) => format!("{text}  {n}"),
        None => text.to_string(),
    };
    let galley = ui.painter().layout_no_wrap(label, font, if on { TEXT } else { Color32::from_gray(195) });
    let has_icon = icon.is_some_and(|i| icons::has_art(i, set));
    let key_w = cap.map_or(0.0, |c| super::keycap::size(ui.painter(), &c.slot).x + 6.0);
    let w = galley.size().x + 18.0 + if has_icon { 18.0 } else { 0.0 } + key_w;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    let bg = if on {
        ACCENT_BG
    } else if resp.hovered() {
        SURFACE_HI
    } else {
        SURFACE
    };
    ui.painter().rect(rect, 12, bg, Stroke::new(1.0, if on { ACCENT.gamma_multiply(0.7) } else { LINE }), egui::StrokeKind::Inside);
    let mut x = rect.left() + 9.0;
    if let (true, Some(i)) = (has_icon, icon) {
        let ir = Rect::from_center_size(egui::pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0));
        icons::paint(ui.painter(), ir, i, if on { ACCENT } else { TEXT_DIM }, set);
        x += 18.0;
    }
    let text_w = galley.size().x;
    ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, TEXT);
    if let Some(k) = cap.and_then(|c| c.text.as_deref()) {
        let s = super::keycap::size(ui.painter(), k);
        super::keycap::paint_at(ui.painter(), egui::pos2(x + text_w + 6.0, rect.center().y - s.y / 2.0), k, on);
    }
    resp
}

/// Segmented switch: icon + text pieces side by side; returns the clicked index.
pub fn segmented(ui: &mut Ui, set: &IconSet, items: &[(Icon, &str, &str)], current: usize) -> Option<usize> {
    let mut out = None;
    let h = 28.0;
    let font = FontId::proportional(13.0);
    let widths: Vec<f32> = items.iter().map(|(_, t, _)| ui.painter().layout_no_wrap(t.to_string(), font.clone(), TEXT).size().x + 40.0).collect();
    let total: f32 = widths.iter().sum();
    let (rect, _) = ui.allocate_exact_size(vec2(total, h), Sense::hover());
    ui.painter().rect(rect, RADIUS, SURFACE, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    let mut x = rect.left();
    for (k, ((icon, text, tip), w)) in items.iter().zip(widths).enumerate() {
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(w, h));
        let resp = ui.interact(r, ui.id().with(("seg", k, *text)), Sense::click()).on_hover_text(*tip);
        mark(ui.ctx(), format!("seg:{text}"), r);
        let on = k == current;
        if on {
            ui.painter().rect_filled(r.shrink(2.0), RADIUS - 1, ACCENT_BG);
        } else if resp.hovered() {
            ui.painter().rect_filled(r.shrink(2.0), RADIUS - 1, SURFACE_HI);
        }
        let fg = if on { ACCENT } else { Color32::from_gray(190) };
        icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(r.left() + 17.0, r.center().y), vec2(15.0, 15.0)), *icon, fg, set);
        ui.painter().text(egui::pos2(r.left() + 30.0, r.center().y), egui::Align2::LEFT_CENTER, *text, font.clone(), if on { TEXT } else { Color32::from_gray(190) });
        if resp.clicked() {
            out = Some(k);
        }
        x += w;
    }
    out
}

/// Width `segmented` takes for these pieces.
pub fn segmented_width(ui: &Ui, items: &[(Icon, &str, &str)]) -> f32 {
    let font = FontId::proportional(13.0);
    items.iter().map(|(_, t, _)| ui.painter().layout_no_wrap(t.to_string(), font.clone(), TEXT).size().x + 40.0).sum()
}

/// `segmented` with icons only, for a narrow place: the names go into the tooltips.
pub fn segmented_icons(ui: &mut Ui, set: &IconSet, items: &[(Icon, &str, &str)], current: usize) -> Option<usize> {
    let mut out = None;
    let (h, w) = (28.0, 36.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w * items.len() as f32, h), Sense::hover());
    ui.painter().rect(rect, RADIUS, SURFACE, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    for (k, (icon, text, tip)) in items.iter().enumerate() {
        let r = Rect::from_min_size(egui::pos2(rect.left() + w * k as f32, rect.top()), vec2(w, h));
        let resp = ui.interact(r, ui.id().with(("seg", k, *text)), Sense::click()).on_hover_text(format!("{text}: {tip}"));
        mark(ui.ctx(), format!("seg:{text}"), r);
        let on = k == current;
        if on {
            ui.painter().rect_filled(r.shrink(2.0), RADIUS - 1, ACCENT_BG);
        } else if resp.hovered() {
            ui.painter().rect_filled(r.shrink(2.0), RADIUS - 1, SURFACE_HI);
        }
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(16.0, 16.0)), *icon, if on { ACCENT } else { Color32::from_gray(190) }, set);
        if resp.clicked() {
            out = Some(k);
        }
    }
    out
}

/// One row of three numbers of the thing `owner` with axis-coloured letters. True when a drag was let go; a
/// typed number is written by `write(axis, value)` for that thing (see `typing`).
pub fn axis_row(ui: &mut Ui, label: &str, letters: [&str; 3], v: &mut [f32; 3], speed: f64, suffix: &'static str, owner: u64, write: impl Fn(usize, f64) -> Option<crate::actions::Action> + Clone + Send + 'static) -> bool {
    let mut commit = false;
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 22.0], egui::Label::new(egui::RichText::new(label).color(TEXT_DIM).size(12.5)));
        // label, three letters and the gaps between seven items must fit, or the panel grows every frame
        let gap = ui.spacing().item_spacing.x;
        let w = ((ui.available_width() - 3.0 * 14.0 - 6.0 * gap) / 3.0).floor().max(40.0);
        for k in 0..3 {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 22.0), Sense::hover());
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, letters[k], FontId::proportional(12.5), AXIS[k]);
            let shown = v[k] as f64;
            let dv = egui::DragValue::new(&mut v[k]).speed(speed).max_decimals(2).suffix(suffix).update_while_editing(false);
            let wr = write.clone();
            let t = ui.allocate_ui(vec2(w, 22.0), |ui| {
                super::typing::num(ui, super::typing::Owner::Ent(owner), egui::Id::new(("axis", label, k, owner)), dv, || super::typing::comma(shown, 2, suffix), super::typing::parse_comma(suffix), move |x| wr(k, x))
            }).inner;
            mark(ui.ctx(), format!("axis:{label}:{k}"), t.resp.rect);
            if !t.typing && t.resp.drag_stopped() {
                commit = true;
            }
        }
    });
    commit
}

/// Small coloured square, as a swatch.
pub fn swatch(ui: &mut Ui, c: Color32, size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter().rect(r, 3, c, Stroke::new(1.0, LINE), egui::StrokeKind::Inside);
    resp
}

/// Rounded icon disc in an entity's colour, for the card header and the hover label.
pub fn ent_badge(p: &egui::Painter, set: &IconSet, center: egui::Pos2, size: f32, icon: Icon, tint: Color32) {
    p.circle_filled(center, size * 0.5, Color32::from_black_alpha(150));
    p.circle_stroke(center, size * 0.5, Stroke::new(1.0, tint.gamma_multiply(0.5)));
    icons::paint(p, Rect::from_center_size(center, vec2(size * 0.62, size * 0.62)), icon, tint, set);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_at_the_cursor_steps_off_the_lesson_card() {
        set_view_rect(Rect::from_min_max(pos2(100.0, 40.0), pos2(900.0, 700.0)));
        let card = Rect::from_min_max(pos2(110.0, 450.0), pos2(500.0, 690.0));
        let size = vec2(220.0, 40.0);
        // right of the cursor and below it lands on the card
        let cp = pos2(300.0, 420.0);
        set_keep_clear(None);
        assert!(card.intersects(Rect::from_min_size(beside_cursor(cp, size, vec2(13.0, 15.0)), size)));
        set_keep_clear(Some(card));
        let at = beside_cursor(cp, size, vec2(13.0, 15.0));
        set_keep_clear(None);
        let r = Rect::from_min_size(at, size);
        assert!(!card.intersects(r), "{r:?}");
        assert!(r.top() < cp.y && r.left() > 100.0, "above the cursor, inside the view: {r:?}");
    }
}