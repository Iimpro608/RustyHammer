//! The property grid of the tool panels on the right: names in one column of one width, values in the
//! next, ready values as an even row of equal cells, sections under a thin line. Every tool panel builds
//! on these, so a value starts at the same x everywhere and nothing wraps into a stray line.

use std::ops::RangeInclusive;

use bevy_egui::egui::{self, Color32, FontId, Rect, Response, RichText, Sense, Stroke, Ui, emath::Numeric, vec2};

use super::theme;
use crate::icons::{self, Icon, IconSet};

/// Width of the name column; a longer name wraps inside it.
pub const LABEL_W: f32 = 100.0;
/// Height of one line of the grid.
pub const ROW_H: f32 = 26.0;
/// Width of a number field.
pub const FIELD_W: f32 = 78.0;
/// Gap between cells and between lines inside a value.
pub const GAP: f32 = 4.0;
/// How far options that depend on a switch stand in from it.
pub const INDENT: f32 = 20.0;
const CELL_H: f32 = 24.0;
const CELL_PAD: f32 = 7.0;
const NAME_SIZE: f32 = 13.0;
const CELL_SIZE: f32 = 13.0;
/// The panels' metres per engine unit, for the quiet second unit next to a field.
const UNITS_PER_M: f64 = crate::build::UNITS_PER_M;

/// The frame every tool panel sits in.
pub fn frame() -> egui::Frame {
    egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10))
}

/// A tool card taller than the panel: a solid scroll bar whenever it does not fit (egui's floating one shows
/// only under the pointer), and while more lies below the edge, a fade with «ещё ниже ▾» there. `mark` names
/// the part that shows; marks inside are not clipped, so it tells checks what a hand can reach.
pub fn scroll<R>(ui: &mut Ui, id: &str, mark: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let key = egui::Id::new(("prop_scroll", id));
    let from = theme::marks_made(ui.ctx());
    let out = theme::lesson_offset(ui.ctx(), key, egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false])).show(ui, |ui| {
        theme::mark(ui.ctx(), mark, ui.clip_rect());
        add(ui)
    });
    theme::lesson_sight(ui.ctx(), key, from, out.inner_rect, out.state.offset.y, out.content_size.y);
    let r = out.inner_rect;
    let below = out.content_size.y - out.state.offset.y - r.height();
    // the frame's own margin below the last row is not "more"
    if below > 16.0 {
        // a gradient over the last rows, then a solid strip the words stand on
        let strip = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 22.0), r.right_bottom());
        let fade = Rect::from_min_max(egui::pos2(r.left(), strip.top() - 30.0), strip.right_top());
        let mut mesh = egui::Mesh::default();
        let clear = Color32::from_rgba_unmultiplied(theme::SURFACE.r(), theme::SURFACE.g(), theme::SURFACE.b(), 0);
        for (p, c) in [(fade.left_top(), clear), (fade.right_top(), clear), (fade.right_bottom(), theme::SURFACE), (fade.left_bottom(), theme::SURFACE)] {
            mesh.colored_vertex(p, c);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        let p = ui.painter_at(r);
        p.add(egui::Shape::mesh(mesh));
        p.rect_filled(strip, 0, theme::SURFACE);
        let words = p.layout_no_wrap("ещё ниже".to_string(), FontId::proportional(12.0), theme::TEXT_DIM);
        let w = words.size().x + 14.0;
        let at = egui::pos2(strip.center().x - w / 2.0, strip.center().y - words.size().y / 2.0);
        p.galley(at, words, theme::TEXT_DIM);
        // the arrow is drawn: the panel font has no ▾
        let c = egui::pos2(at.x + w - 5.0, strip.center().y + 1.0);
        p.add(egui::Shape::convex_polygon(vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 2.5)], theme::TEXT_DIM, Stroke::NONE));
        let fade = fade.union(strip);
        theme::mark(ui.ctx(), format!("{mark}:more"), fade);
    }
    out.inner
}

/// The panel's title, first in the frame.
pub fn title(ui: &mut Ui, text: &str) {
    heading(ui, text, false);
}

/// A section of the panel: small capitals over a thin line, the same space above every one.
pub fn section(ui: &mut Ui, text: &str) {
    heading(ui, text, true);
}

fn heading(ui: &mut Ui, text: &str, gap: bool) {
    if gap {
        ui.add_space(12.0);
    }
    let r = ui.label(RichText::new(text.to_uppercase()).size(11.0).color(theme::TEXT_FAINT).extra_letter_spacing(0.8));
    theme::mark(ui.ctx(), format!("prop:section:{text}"), r.rect);
    let w = ui.available_rect_before_wrap();
    ui.painter().hline(w.left()..=w.right(), w.top() + 2.0, Stroke::new(1.0, theme::LINE));
    ui.add_space(8.0);
}

/// A plain sentence under the rows: what a click does, a limit, a way back.
pub fn note(ui: &mut Ui, text: impl Into<String>) -> Response {
    note_plain(ui, crate::cmds::fill(&Into::<String>::into(text)))
}

/// A note that carries names (models, textures, files): taken as written, no `{key:}`/`{mouse:}` looked for.
pub fn note_plain(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add_space(2.0);
    ui.add(egui::Label::new(theme::faint(text)).wrap())
}

/// A warning in the same place as a note.
pub fn warn(ui: &mut Ui, text: impl Into<String>) -> Response {
    warn_plain(ui, crate::cmds::fill(&Into::<String>::into(text)))
}

/// A warning that carries names, taken as written.
pub fn warn_plain(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add_space(2.0);
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(theme::WARN)).wrap())
}

/// The name of a row in its column; it wraps rather than run under the value, and its tooltip says more.
fn name(ui: &mut Ui, label: &str, tip: &str, w: f32) {
    let g = ui.painter().layout(label.to_string(), FontId::proportional(NAME_SIZE), theme::TEXT_DIM, w - 8.0);
    let h = ROW_H.max(g.size().y + 8.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    // one line sits in the middle of the first line of the value, two start at its top
    let y = if g.size().y + 8.0 <= ROW_H { r.top() + (ROW_H - g.size().y) / 2.0 } else { r.top() + 4.0 };
    let at = egui::pos2(r.left(), y);
    theme::mark(ui.ctx(), format!("prop:label:{label}"), Rect::from_min_size(at, g.size()));
    ui.painter().galley(at, g, theme::TEXT_DIM);
    if !tip.is_empty() {
        resp.on_hover_text(crate::cmds::fill(tip));
    }
}

/// One row of the grid: the name, then whatever `add` puts into the value column, top to bottom.
pub fn row<R>(ui: &mut Ui, label: &str, tip: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    row_w(ui, label, LABEL_W, tip, add)
}

/// A row whose name column is `w` wide: a window with longer names than the tool panels have.
pub fn row_w<R>(ui: &mut Ui, label: &str, w: f32, tip: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            name(ui, label, tip, w);
            let r = ui.scope(|ui| value(ui, add));
            theme::mark(ui.ctx(), format!("prop:value:{label}"), r.response.rect);
            r.inner
        })
        .inner;
    ui.add_space(GAP);
    out
}

/// A line in the value column without a name: the second half of a row, or a whole-width control.
pub fn bare<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(LABEL_W);
            value(ui, add)
        })
        .inner;
    ui.add_space(GAP);
    out
}

fn value<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width();
    ui.vertical(|ui| {
        ui.set_width(w);
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        ui.spacing_mut().interact_size.y = CELL_H;
        ui.set_min_height(ROW_H);
        add(ui)
    })
    .inner
}

/// What a number means and how it is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Unit {
    /// Engine units shown and typed as metres; the units themselves quiet beside, when `units` is asked.
    Metres,
    /// Engine units as they are, metres quiet beside.
    Units,
    Degrees,
    /// A plain count or share, with this word after it.
    Plain(&'static str, usize),
}

pub fn metres(u: f64) -> String {
    format!("{:.2} м", u / UNITS_PER_M).replace('.', ",")
}

/// «2,7», «2.7 м» or «144 ед.» typed into a field, in engine units.
pub fn parse_len(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    if let Some(u) = t.strip_suffix("ед.").or_else(|| t.strip_suffix("ед")) {
        return finite(u);
    }
    finite(t.trim_end_matches('м')).map(|m| m * UNITS_PER_M)
}

/// A typed number; «NaN», «inf» and the like are not one.
pub fn finite(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A number field and its unit on one line: drag it or type into it. `quiet` adds the second unit in faint
/// letters (engine units beside metres, metres beside engine units). The mark goes on the field.
pub fn field<N: Numeric>(ui: &mut Ui, mark: &str, v: &mut N, range: RangeInclusive<N>, speed: f64, unit: Unit, quiet: bool) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let dv = egui::DragValue::new(v).range(range).speed(speed);
        let dv = match unit {
            Unit::Metres => dv.custom_formatter(|n, _| metres(n)).custom_parser(parse_len),
            Unit::Units => dv.max_decimals(0).suffix(" ед."),
            Unit::Degrees => dv.max_decimals(0).suffix("°"),
            Unit::Plain(word, dec) => dv.max_decimals(dec).suffix(word),
        };
        let r = ui.add_sized([FIELD_W, CELL_H], dv);
        let x = v.to_f64();
        let r = match unit {
            Unit::Metres => r.on_hover_text(format!("{} ед. движка. Тяните или впишите в метрах", crate::names::num(x, 1))),
            Unit::Units => r.on_hover_text(format!("{} м. Тяните или впишите число", crate::names::num(x / UNITS_PER_M, 2))),
            _ => r.on_hover_text("Тяните или впишите число"),
        };
        theme::mark(ui.ctx(), mark.to_string(), r.rect);
        if quiet {
            let second = match unit {
                Unit::Metres => Some(format!("{} ед.", crate::names::num(x, 0))),
                Unit::Units => Some(format!("≈ {} м", crate::names::num(x / UNITS_PER_M, 1))),
                _ => None,
            };
            if let Some(s) = second {
                let q = ui.add_sized([ui.available_width().min(64.0), CELL_H], egui::Label::new(theme::faint(s)).truncate());
                theme::mark(ui.ctx(), format!("prop:unit:{mark}"), q.rect);
            }
        }
        r
    })
    .inner
}

/// `field` for a number of the map (`owner`'s): dragged, or typed into the editor's own text (see `typing`) and
/// written by `write` whatever comes next. The caller writes a drag.
#[allow(clippy::too_many_arguments)]
pub fn typed_field(ui: &mut Ui, mark: &str, owner: super::typing::Owner, v: &mut f64, range: RangeInclusive<f64>, speed: f64, decimals: usize, suffix: &'static str, write: impl FnOnce(f64) -> Option<crate::actions::Action> + Send + 'static) -> super::typing::Typed {
    let shown = *v;
    let (lo, hi) = (*range.start(), *range.end());
    let dv = egui::DragValue::new(v).range(range).speed(speed).max_decimals(decimals).suffix(suffix);
    let t = ui
        .allocate_ui(egui::vec2(FIELD_W, CELL_H), |ui| {
            super::typing::num(ui, owner, egui::Id::new(("typed_field", mark)), dv, move || super::typing::comma(shown, decimals, suffix), super::typing::parse_comma(suffix), move |x| write(x.clamp(lo, hi)))
        })
        .inner;
    theme::mark(ui.ctx(), mark.to_string(), t.resp.rect);
    t
}

/// A slider that fills the value column, its number box at the end.
pub fn slider<N: Numeric>(ui: &mut Ui, mark: &str, v: &mut N, range: RangeInclusive<N>, step: f64, suffix: &str) -> Response {
    let room = ui.available_width();
    ui.spacing_mut().slider_width = (room - FIELD_W + 14.0).max(60.0);
    let r = ui.add(egui::Slider::new(v, range).step_by(step).suffix(suffix));
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
    r
}

/// One cell of a choice: its words, its mark for the control port, what it does, a picture before the words.
pub struct Cell {
    pub text: String,
    pub mark: String,
    pub tip: Option<String>,
    pub icon: Option<Icon>,
}

impl Cell {
    pub fn new(text: impl Into<String>, mark: impl Into<String>) -> Self {
        Cell { text: text.into(), mark: mark.into(), tip: None, icon: None }
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(crate::cmds::fill(&Into::<String>::into(tip)));
        self
    }
}

/// How a choice of `n` cells as wide as `need` lays out in `room`: columns, or none for a dropdown.
/// One row when it fits; else two rows, but only when the second row is not a single cell; else a list.
pub fn grid_cols(room: f32, need: f32, n: usize) -> Option<usize> {
    let fits = |cols: usize| cols as f32 * need + (cols.saturating_sub(1)) as f32 * GAP <= room + 0.5;
    if n == 0 || fits(n) {
        return Some(n.max(1));
    }
    let half = n.div_ceil(2);
    (n >= 2 && n != 3 && fits(half)).then_some(half)
}

/// Taken on the press as well as on the click: on a busy machine a slow frame between press and release
/// would drop a click.
fn taken(r: &Response) -> bool {
    super::cutout::taken(r)
}

/// A choice of a few values as an even row of equal cells: two rows when one does not fit, then a column
/// for up to four, a dropdown for more. `current` is the cell that is on, if any; returns the one taken.
pub fn choice(ui: &mut Ui, id: &str, cells: &[Cell], current: Option<usize>) -> Option<usize> {
    choice_in(ui, None, id, cells, current)
}

/// A choice whose cells show their icons before the words, at the size of any other choice.
pub fn icon_choice(ui: &mut Ui, set: &IconSet, id: &str, cells: &[Cell], current: Option<usize>) -> Option<usize> {
    choice_in(ui, Some(set), id, cells, current)
}

fn choice_in(ui: &mut Ui, set: Option<&IconSet>, id: &str, cells: &[Cell], current: Option<usize>) -> Option<usize> {
    let room = ui.available_width();
    let need = cell_need(ui, cells, set.is_some());
    let mut out = None;
    match grid_cols(room, need, cells.len()) {
        Some(cols) => out = lay_cells(ui, set, id, cells, cols, &|i| current == Some(i)),
        None if cells.len() <= 4 => out = lay_cells(ui, set, id, cells, 1, &|i| current == Some(i)),
        None => {
            let text = current.and_then(|i| cells.get(i)).map(|c| c.text.clone()).unwrap_or_else(|| "—".into());
            let r = egui::ComboBox::from_id_salt(("prop_choice", id)).width(room - 8.0).selected_text(text).show_ui(ui, |ui| {
                for (i, c) in cells.iter().enumerate() {
                    let r = ui.selectable_label(current == Some(i), &c.text);
                    theme::mark(ui.ctx(), c.mark.clone(), r.rect);
                    let r = match &c.tip {
                        Some(t) => r.on_hover_text(t),
                        None => r,
                    };
                    if r.clicked() {
                        out = Some(i);
                    }
                }
            });
            theme::mark(ui.ctx(), format!("prop:menu:{id}"), r.response.rect);
        }
    }
    out
}

/// Icon in a cell and the gap after it.
const CELL_ICON: f32 = 16.0;
const CELL_ICON_GAP: f32 = 6.0;

/// The width a cell needs for the longest of these names, with its icon when `icons`.
fn cell_need(ui: &Ui, cells: &[Cell], icons: bool) -> f32 {
    let font = FontId::proportional(CELL_SIZE);
    let extra = |c: &Cell| if icons && c.icon.is_some() { CELL_ICON + CELL_ICON_GAP } else { 0.0 };
    cells.iter().map(|c| ui.painter().layout_no_wrap(c.text.clone(), font.clone(), theme::TEXT).size().x + extra(c)).fold(0.0, f32::max) + CELL_PAD * 2.0
}

/// Cells of one width across the whole width, `cols` to a row.
fn lay_cells(ui: &mut Ui, set: Option<&IconSet>, id: &str, cells: &[Cell], cols: usize, on: &dyn Fn(usize) -> bool) -> Option<usize> {
    let room = ui.available_width();
    let enabled = ui.is_enabled();
    let mut out = None;
    let mut first = 0;
    for len in rows(cells.len(), cols) {
        // every row spans the whole width: a shorter last row has wider cells, not a gap at its end
        let w = (room - (len.max(1) - 1) as f32 * GAP) / len.max(1) as f32;
        let (strip, _) = ui.allocate_exact_size(vec2(room, CELL_H), Sense::hover());
        let start = first;
        first += len;
        for (k, c) in cells[start..first].iter().enumerate() {
            let i = start + k;
            let left = strip.left() + k as f32 * (w + GAP);
            let rect = Rect::from_min_size(egui::pos2(left, strip.top()), vec2(w, CELL_H));
            let resp = ui.interact(rect, ui.id().with((id, i)), if enabled { Sense::click() } else { Sense::hover() });
            paint_cell(ui, rect, &c.text, c.icon.zip(set), on(i), resp.hovered() && enabled, enabled);
            theme::mark(ui.ctx(), c.mark.clone(), rect);
            theme::mark(ui.ctx(), format!("prop:cell:{id}:{i}"), rect);
            let resp = match &c.tip {
                Some(t) => resp.on_hover_text(t),
                None => resp,
            };
            if enabled && taken(&resp) {
                out = Some(i);
            }
        }
    }
    out
}

/// Columns for a set of kinds to pick from: as many as fit, then fewer if that leaves one cell alone on the
/// last row; one when even a single cell does not fit.
pub fn kind_cols(room: f32, need: f32, n: usize) -> usize {
    let most = (((room + GAP) / (need + GAP)).floor() as usize).clamp(1, n.max(1));
    if most >= n {
        return n.max(1);
    }
    // a prime count leaves one alone in any width: three or more across can lend it a cell from the row above
    (2..=most).rev().find(|c| n % c != 1).unwrap_or(if most >= 3 { most } else { 1 })
}

/// How many cells go on each row: full rows, and when that leaves one cell alone the row above gives it one.
pub fn rows(n: usize, cols: usize) -> Vec<usize> {
    let cols = cols.max(1);
    let mut out: Vec<usize> = (0..n.div_ceil(cols)).map(|r| (n - r * cols).min(cols)).collect();
    let k = out.len();
    if k >= 2 && out[k - 1] == 1 && cols >= 3 {
        out[k - 2] -= 1;
        out[k - 1] += 1;
    }
    out
}

/// The kinds of a tool as an even grid of equal cells across the whole width; many rows when there are many.
/// `on` tells the cells that are on; returns the one taken.
pub fn grid(ui: &mut Ui, id: &str, cells: &[Cell], on: &dyn Fn(usize) -> bool) -> Option<usize> {
    let cols = kind_cols(ui.available_width(), cell_need(ui, cells, false), cells.len());
    lay_cells(ui, None, id, cells, cols, on)
}

fn paint_cell(ui: &Ui, r: Rect, text: &str, icon: Option<(Icon, &IconSet)>, on: bool, hover: bool, enabled: bool) {
    let p = ui.painter();
    let bg = if on { theme::ACCENT_BG } else if hover { theme::SURFACE_HI } else { theme::BG };
    let edge = if on { theme::ACCENT.gamma_multiply(0.8) } else { theme::LINE };
    p.rect(r, 4, bg, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let fg = if !enabled {
        theme::TEXT_FAINT
    } else if on {
        theme::TEXT
    } else {
        Color32::from_gray(195)
    };
    let font = FontId::proportional(CELL_SIZE);
    let Some((icon, set)) = icon else {
        p.text(r.center(), egui::Align2::CENTER_CENTER, text, font, fg);
        return;
    };
    // icon and words as one group in the middle; a name too long for the cell keeps the icon at the left
    let tw = p.layout_no_wrap(text.to_string(), font.clone(), fg).size().x;
    let left = (r.center().x - (CELL_ICON + CELL_ICON_GAP + tw) / 2.0).max(r.left() + CELL_PAD);
    let ink = if !enabled {
        theme::TEXT_FAINT
    } else if on {
        theme::ACCENT
    } else {
        Color32::from_gray(190)
    };
    icons::paint(p, Rect::from_min_size(egui::pos2(left, r.center().y - CELL_ICON / 2.0), vec2(CELL_ICON, CELL_ICON)), icon, ink, set);
    p.text(egui::pos2(left + CELL_ICON + CELL_ICON_GAP, r.center().y), egui::Align2::LEFT_CENTER, text, font, fg);
}

/// Ready values for a number as a choice under its field, each marked `<mark>:<value>`; a named value says
/// its number in the tooltip. True when one was taken.
pub fn presets(ui: &mut Ui, id: &str, mark: &str, v: &mut f64, items: &[(f64, String, Option<String>)]) -> bool {
    let cells: Vec<Cell> = items
        .iter()
        .map(|(x, t, tip)| {
            let c = Cell::new(t.clone(), format!("{mark}:{x}"));
            match tip {
                Some(s) => c.tip(s.clone()),
                None => c,
            }
        })
        .collect();
    let cur = items.iter().position(|(x, _, _)| (*v - *x).abs() < 0.01);
    match choice(ui, id, &cells, cur) {
        Some(i) => {
            *v = items[i].0;
            true
        }
        None => false,
    }
}

/// A switch in the value column of its row; the mark goes on the box.
pub fn toggle(ui: &mut Ui, label: &str, tip: &str, mark: &str, on: &mut bool) -> Response {
    row(ui, label, tip, |ui| switch(ui, mark, on, tip))
}

/// The box of a switch, where a value would stand.
pub fn switch(ui: &mut Ui, mark: &str, on: &mut bool, tip: &str) -> Response {
    let r = ui.add_sized([CELL_H, CELL_H], egui::Checkbox::without_text(on));
    let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
    r
}

/// A switch with a few words after its box, in the value column of its row.
pub fn check(ui: &mut Ui, label: &str, tip: &str, mark: &str, on: &mut bool, text: &str) -> Response {
    row(ui, label, tip, |ui| {
        let r = ui.checkbox(on, RichText::new(text).size(13.0));
        let r = if tip.is_empty() { r } else { r.on_hover_text(tip) };
        theme::mark(ui.ctx(), mark.to_string(), r.rect);
        r
    })
}

/// Two numbers side by side, «от — до», each half of the value column.
#[allow(clippy::too_many_arguments)]
pub fn pair<N: Numeric>(ui: &mut Ui, marks: [&str; 2], v: [&mut N; 2], range: RangeInclusive<N>, speed: f64, decimals: usize, tips: [&str; 2]) -> [Response; 2] {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let w = ((ui.available_width() - 20.0) / 2.0).min(FIELD_W);
        let [a, b] = v;
        let ra = ui.add_sized([w, CELL_H], egui::DragValue::new(a).range(range.clone()).speed(speed).max_decimals(decimals)).on_hover_text(tips[0]);
        theme::mark(ui.ctx(), marks[0].to_string(), ra.rect);
        ui.add_sized([12.0, CELL_H], egui::Label::new(theme::dim("—")));
        let rb = ui.add_sized([w, CELL_H], egui::DragValue::new(b).range(range).speed(speed).max_decimals(decimals)).on_hover_text(tips[1]);
        theme::mark(ui.ctx(), marks[1].to_string(), rb.rect);
        [ra, rb]
    })
    .inner
}

/// Several cells that switch on and off on their own, laid like the kinds of a tool; returns the one clicked.
pub fn flags(ui: &mut Ui, id: &str, cells: &[Cell], on: &[bool]) -> Option<usize> {
    grid(ui, id, cells, &|i| on.get(i).copied().unwrap_or(false))
}

/// A line of buttons under the rows.
pub fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(GAP);
    let out = ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, GAP);
        add(ui)
    });
    out.inner
}

/// Options that belong to a switch, stood in under it and greyed while it is off.
pub fn dependent<R>(ui: &mut Ui, on: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(INDENT);
        let w = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            ui.add_enabled_ui(on, add).inner
        })
        .inner
    })
    .inner
}

/// The kinds of a tool as an even grid of equal tiles, the chosen one filled and outlined in the accent.
/// Icon and name side by side when the tiles are wide enough, the name under the icon when not.
/// Each tile is marked `seg:<name>` and `<prefix>:<index>`.
pub fn tiles(ui: &mut Ui, set: &IconSet, prefix: &str, items: &[(Icon, &str, &str)], current: usize) -> Option<usize> {
    let room = ui.available_width();
    let font = FontId::proportional(12.5);
    let text_w = items.iter().map(|(_, t, _)| ui.painter().layout_no_wrap(t.to_string(), font.clone(), theme::TEXT).size().x).fold(0.0, f32::max);
    // stacked: the widest name and a margin; side by side: the icon and its gap as well
    let stacked = text_w + 14.0;
    let wide = text_w + 44.0;
    let cols = (((room + GAP) / (stacked + GAP)).floor() as usize).clamp(1, items.len().max(1));
    // as few rows as that many columns allow, spread evenly
    let rows = items.len().div_ceil(cols);
    let cols = items.len().div_ceil(rows.max(1));
    let w = ((room - (cols - 1) as f32 * GAP) / cols as f32).floor();
    let side = w >= wide;
    let h = if side { 32.0 } else { 46.0 };
    let mut out = None;
    for (r, line) in items.chunks(cols).enumerate() {
        let (strip, _) = ui.allocate_exact_size(vec2(room, h), Sense::hover());
        for (k, (icon, text, tip)) in line.iter().enumerate() {
            let i = r * cols + k;
            let rect = Rect::from_min_size(egui::pos2(strip.left() + k as f32 * (w + GAP), strip.top()), vec2(w, h));
            let resp = ui.interact(rect, ui.id().with((prefix, i)), Sense::click()).on_hover_text(*tip);
            let on = i == current;
            let p = ui.painter();
            let bg = if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::BG };
            p.rect(rect, theme::RADIUS, bg, Stroke::new(if on { 1.5 } else { 1.0 }, if on { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
            let ink = if on { theme::ACCENT } else { Color32::from_gray(190) };
            let fg = if on { theme::TEXT } else { Color32::from_gray(200) };
            if side {
                let ir = Rect::from_center_size(egui::pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
                icons::paint(p, ir, *icon, ink, set);
                p.text(egui::pos2(rect.left() + 32.0, rect.center().y), egui::Align2::LEFT_CENTER, *text, font.clone(), fg);
            } else {
                let ir = Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 15.0), vec2(16.0, 16.0));
                icons::paint(p, ir, *icon, ink, set);
                p.text(egui::pos2(rect.center().x, rect.bottom() - 11.0), egui::Align2::CENTER_CENTER, *text, font.clone(), fg);
            }
            theme::mark(ui.ctx(), format!("seg:{text}"), rect);
            theme::mark(ui.ctx(), format!("{prefix}:{i}"), rect);
            if taken(&resp) {
                out = Some(i);
            }
        }
        if r + 1 < items.len().div_ceil(cols) {
            ui.add_space(GAP);
        }
    }
    out
}

/// A quiet line at the very bottom of a panel, with what it means on hover.
pub fn footnote(ui: &mut Ui, mark: &str, text: &str, warn: bool, tip: &str) {
    ui.add_space(10.0);
    let w = ui.available_rect_before_wrap();
    ui.painter().hline(w.left()..=w.right(), w.top(), Stroke::new(1.0, theme::LINE));
    ui.add_space(6.0);
    let rt = if warn { RichText::new(text).size(12.0).color(theme::WARN) } else { theme::faint(text) };
    let r = ui.add(egui::Label::new(rt).wrap().sense(Sense::hover())).on_hover_text(tip);
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_lone_cell_on_a_second_row() {
        // fits on one row
        assert_eq!(grid_cols(300.0, 50.0, 5), Some(5));
        // five do not fit: three over two
        assert_eq!(grid_cols(200.0, 60.0, 5), Some(3));
        // three never split into two and one
        assert_eq!(grid_cols(120.0, 60.0, 3), None);
        // four split two and two
        assert_eq!(grid_cols(130.0, 60.0, 4), Some(2));
        // nothing fits: a list
        assert_eq!(grid_cols(100.0, 60.0, 4), None);
    }

    #[test]
    fn kinds_never_leave_one_alone() {
        // eight in rows of three: three, three, two
        assert_eq!(kind_cols(250.0, 76.0, 8), 3);
        // ten fit four to a row, which leaves two; nine would leave one, so three
        assert_eq!(kind_cols(330.0, 76.0, 10), 4);
        assert_eq!(kind_cols(330.0, 76.0, 9), 3);
        // all fit
        assert_eq!(kind_cols(400.0, 60.0, 4), 4);
        // seven three across: the last row borrows one
        assert_eq!(kind_cols(330.0, 96.0, 7), 3);
        assert_eq!(rows(7, 3), vec![3, 2, 2]);
        assert_eq!(rows(8, 3), vec![3, 3, 2]);
        // two across cannot help a lone one, so one column
        assert_eq!(kind_cols(200.0, 96.0, 5), 1);
    }

    #[test]
    fn lengths_typed_in_metres_or_units() {
        assert_eq!(parse_len("144 ед."), Some(144.0));
        assert!((parse_len("2,7").unwrap() - 2.7 * UNITS_PER_M).abs() < 1e-9);
        assert!((parse_len("2.7 м").unwrap() - 2.7 * UNITS_PER_M).abs() < 1e-9);
    }
}
