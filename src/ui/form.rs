//! One look for the windows and the cards of things: a section is a framed box with its icon and title, what
//! belongs to an item stands in from it on a line of its level, text comes in three sizes (section, item,
//! explanation), a choice among a few ways is a row of framed tiles with the chosen one lit, a warning is a box
//! of its own with its button, and the window's main button is the one filled with the accent.

use bevy_egui::egui::{self, Color32, Response, RichText, Sense, Stroke, Ui, vec2};

use super::theme;
use crate::icons::{self, Icon, IconSet};

/// Section title, item and explanation sizes.
pub const TITLE: f32 = 14.5;
pub const ITEM: f32 = 13.5;
pub const NOTE: f32 = 12.0;
/// How far a nested item stands in, its level line included.
pub const NEST: f32 = 14.0;
const ICON: f32 = 16.0;
const BOX_FILL: Color32 = Color32::from_rgb(32, 34, 38);

fn icon_at(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, color: Color32) {
    let (Some(set), Some(icon)) = (set, icon) else { return };
    let (r, _) = ui.allocate_exact_size(vec2(ICON, ICON), Sense::hover());
    icons::paint(ui.painter(), r, icon, color, set);
}

fn frame(stroke: Color32) -> egui::Frame {
    egui::Frame::new().fill(BOX_FILL).stroke(Stroke::new(1.0, stroke)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 8))
}

/// The title row of a section: its icon, its words, faint words on the right.
fn title_row(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, title: &str, right: &str) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        icon_at(ui, set, icon, theme::ACCENT);
        ui.label(RichText::new(title).size(TITLE).color(theme::TEXT).strong());
        if !right.is_empty() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(right).size(NOTE).color(theme::TEXT_FAINT)));
        }
    })
    .response
}

/// A section's title without a frame, for a page that is one section already; `mark` names the row.
pub fn title(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, text: &str, right: &str, mark: &str) -> Response {
    let r = title_row(ui, set, icon, text, right);
    if !mark.is_empty() {
        theme::mark(ui.ctx(), mark, r.rect);
    }
    r
}

/// A section in a frame with its icon and title; `mark` names the whole box.
pub fn boxed<R>(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, title: &str, mark: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = frame(theme::LINE).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if !title.is_empty() {
            title_row(ui, set, icon, title, "");
            ui.add_space(2.0);
        }
        add(ui)
    });
    if !mark.is_empty() {
        theme::mark(ui.ctx(), mark, out.response.rect);
    }
    ui.add_space(6.0);
    out.inner
}

/// [`boxed`] in two calls, for a long body written against `ui`: `let mut b = form::begin(..); { let ui = &mut
/// b.content_ui; … } form::end(b, ui, mark);`.
pub fn begin(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, title: &str) -> egui::containers::frame::Prepared {
    let mut p = frame(theme::LINE).begin(ui);
    let inner = &mut p.content_ui;
    inner.set_width(inner.available_width());
    if !title.is_empty() {
        title_row(inner, set, icon, title, "");
        inner.add_space(2.0);
    }
    p
}

pub fn end(p: egui::containers::frame::Prepared, ui: &mut Ui, mark: &str) {
    let r = p.end(ui);
    if !mark.is_empty() {
        theme::mark(ui.ctx(), mark, r.rect);
    }
    ui.add_space(6.0);
}

/// A section that folds: the title row is its switch, with the chevron and, folded, what is inside in a few
/// words. Open or folded by `open`; a lesson step pointing at any of `inside` (a mark, or a mark prefix ending
/// in ':') opens it, as «…» of the mode bar does. `mark` names the title row (`{mark}`) and the box.
#[allow(clippy::too_many_arguments)]
pub fn fold<R>(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, title: &str, summary: &str, mark: &str, open: &mut bool, inside: &[&str], add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    if !*open && wanted(ui.ctx(), inside) {
        *open = true;
    }
    let out = frame(theme::LINE).show(ui, |ui| {
        ui.set_width(ui.available_width());
        head(ui, set, icon, title, summary, mark, open);
        open.then(|| {
            ui.add_space(4.0);
            add(ui)
        })
    });
    theme::mark(ui.ctx(), mark, out.response.rect);
    ui.add_space(6.0);
    out.inner
}

/// The title row of a folding section, the switch of it.
fn head(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, title: &str, summary: &str, mark: &str, open: &mut bool) {
    let head = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            icon_at(ui, set, Some(if *open { Icon::Collapse } else { Icon::Expand }), theme::TEXT_DIM);
            icon_at(ui, set, icon, theme::ACCENT);
            ui.label(RichText::new(title).size(TITLE).color(theme::TEXT).strong());
            if !*open && !summary.is_empty() {
                ui.add(egui::Label::new(RichText::new(summary).size(NOTE).color(theme::TEXT_FAINT)).truncate());
            }
            ui.allocate_space(vec2(ui.available_width(), 0.0));
        })
        .response
        .interact(Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if *open { "Свернуть" } else { "Раскрыть" });
    theme::mark(ui.ctx(), format!("{mark}:head"), head.rect);
    if head.clicked() {
        *open = !*open;
    }
}

/// A section of a thing's card: folded by default in «Простой», open in «Полный»; a click on its title turns it
/// the other way and that is remembered for the mode (`settings.card_folds`). `key` names it there and in the
/// marks (`card:fold:{key}`). `busy` keeps it open while something begun inside is not finished.
#[allow(clippy::too_many_arguments)]
pub fn card_fold<R>(ui: &mut Ui, u: &mut super::UiState, key: &str, icon: Option<Icon>, title: &str, summary: &str, inside: &[&str], busy: bool, add: impl FnOnce(&mut Ui, &mut super::UiState) -> R) -> Option<R> {
    let simple = u.simple;
    let out = kept(ui, simple, key, inside, busy, |ui, open| {
        let mark = format!("card:fold:{key}");
        let f = frame(theme::LINE).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let was = *open;
            head(ui, Some(&u.icons), icon, title, summary, &mark, open);
            // the body follows the state it was drawn with; a click shows from the next frame
            was.then(|| {
                ui.add_space(4.0);
                add(ui, u)
            })
        });
        theme::mark(ui.ctx(), mark, f.response.rect);
        f.inner
    });
    ui.add_space(6.0);
    out
}

/// [`card_fold`] for a card drawn without the interface state: the icons and the mode given.
#[allow(clippy::too_many_arguments)]
pub fn card_fold_with<R>(ui: &mut Ui, set: &IconSet, simple: bool, key: &str, icon: Option<Icon>, title: &str, summary: &str, inside: &[&str], add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let out = kept(ui, simple, key, inside, false, |ui, open| {
        let mark = format!("card:fold:{key}");
        let f = frame(theme::LINE).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let was = *open;
            head(ui, Some(set), icon, title, summary, &mark, open);
            was.then(|| {
                ui.add_space(4.0);
                add(ui)
            })
        });
        theme::mark(ui.ctx(), mark, f.response.rect);
        f.inner
    });
    ui.add_space(6.0);
    out
}

const FOLDS: &str = "wf_card_folds";
const FOLDING: &str = "wf_card_folding";

/// Whether «Простой» starts the sections of the cards folded (`settings.fold_cards`).
pub fn set_folding(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(FOLDING), on));
}

/// The sections turned against their default, as `settings.card_folds` keeps them, and whether that changed
/// since it was last read.
pub fn folds_load(ctx: &egui::Context, list: &[String]) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(FOLDS), (list.iter().cloned().collect::<std::collections::BTreeSet<String>>(), false)));
}

/// The changed list to write into the settings, once.
pub fn folds_changed(ctx: &egui::Context) -> Option<Vec<String>> {
    ctx.data_mut(|d| {
        let e = d.get_temp_mut_or_default::<(std::collections::BTreeSet<String>, bool)>(egui::Id::new(FOLDS));
        std::mem::take(&mut e.1).then(|| e.0.iter().cloned().collect())
    })
}

/// Whether the section `key` (a card's own name for it) was turned against its default, as the settings keep it.
pub fn turned(ctx: &egui::Context, key: &str) -> bool {
    ctx.data(|d| d.get_temp::<(std::collections::BTreeSet<String>, bool)>(egui::Id::new(FOLDS))).is_some_and(|f| f.0.contains(key))
}

/// The section `key` turned the other way; written into the settings with the others.
pub fn turn(ctx: &egui::Context, key: &str) {
    ctx.data_mut(|d| {
        let e = d.get_temp_mut_or_default::<(std::collections::BTreeSet<String>, bool)>(egui::Id::new(FOLDS));
        if !e.0.remove(key) {
            e.0.insert(key.to_string());
        }
        e.1 = true;
    });
}

pub fn folds_loaded(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<(std::collections::BTreeSet<String>, bool)>(egui::Id::new(FOLDS)).is_some())
}

/// Open or folded by the mode's default and the owner's turn of it; `draw` gets the state, may turn it, and
/// the turn is remembered unless the section was held open (a lesson step inside, `busy`).
fn kept<R>(ui: &mut Ui, simple: bool, key: &str, inside: &[&str], busy: bool, draw: impl FnOnce(&mut Ui, &mut bool) -> Option<R>) -> Option<R> {
    let stored = format!("{}:{key}", if simple { "s" } else { "f" });
    let id = egui::Id::new(FOLDS);
    let turned = ui.ctx().data(|d| d.get_temp::<(std::collections::BTreeSet<String>, bool)>(id)).is_some_and(|f| f.0.contains(&stored));
    let folded_first = simple && ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new(FOLDING))).unwrap_or(true);
    let was = folded_first == turned;
    let forced = busy || wanted(ui.ctx(), inside);
    let mut open = was || forced;
    let out = draw(ui, &mut open);
    if open != (was || forced) && !forced {
        ui.ctx().data_mut(|d| {
            let e = d.get_temp_mut_or_default::<(std::collections::BTreeSet<String>, bool)>(id);
            if !e.0.remove(&stored) {
                e.0.insert(stored);
            }
            e.1 = true;
        });
    }
    out
}

/// Whether a lesson step points at one of these marks or prefixes.
pub fn wanted(ctx: &egui::Context, inside: &[&str]) -> bool {
    crate::lessons::pointed(ctx).iter().any(|m| inside.iter().any(|i| if i.ends_with(':') { m.starts_with(i) } else { m == i }))
}

/// Items that belong to the one above: stood in, with a line of their level down the left.
pub fn nested<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let out = ui.horizontal_top(|ui| {
        ui.add_space(NEST);
        ui.vertical(|ui| add(ui)).inner
    });
    let r = out.response.rect;
    ui.painter().vline(r.left() + 5.0, r.top() + 2.0..=r.bottom() - 2.0, Stroke::new(2.0, theme::LINE));
    out.inner
}

/// An item's words.
pub fn item(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Label::new(RichText::new(text).size(ITEM).color(theme::TEXT)).wrap())
}

/// An explanation under an item.
pub fn note(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.add(egui::Label::new(RichText::new(text).size(NOTE).color(theme::TEXT_DIM)).wrap())
}

/// An on/off item: the box and its words, an explanation beside it when short, else under it.
pub fn check(ui: &mut Ui, on: &mut bool, label: &str, about: &str, mark: &str) -> Response {
    let (r, words) = ui
        .horizontal_wrapped(|ui| {
            let r = ui.checkbox(on, RichText::new(label).size(ITEM));
            let words = (!about.is_empty()).then(|| ui.label(RichText::new(about).size(NOTE).color(theme::TEXT_FAINT)));
            (r, words)
        })
        .inner;
    if !mark.is_empty() {
        theme::mark(ui.ctx(), mark, r.rect);
    }
    // a tip given to the item shows over its explanation too
    match words {
        Some(w) => r.union(w),
        None => r,
    }
}

/// One way of a choice.
pub struct Tile<'a> {
    pub icon: Option<Icon>,
    pub title: &'a str,
    /// Faint words on the right of the title: a time, a count.
    pub right: String,
    pub about: &'a str,
    /// A fainter line under bout: a note that depends on the map, kept apart so each part is translated.
    pub faint: String,
    pub mark: String,
}

/// A choice among a few ways as framed tiles, one under another, the chosen one lit; the index clicked.
pub fn tiles(ui: &mut Ui, set: Option<&IconSet>, list: &[Tile], chosen: usize) -> Option<usize> {
    let mut hit = None;
    for (i, t) in list.iter().enumerate() {
        let on = i == chosen;
        let r = egui::Frame::new()
            .fill(if on { theme::ACCENT_BG } else { BOX_FILL })
            .stroke(Stroke::new(if on { 1.5 } else { 1.0 }, if on { theme::ACCENT } else { theme::LINE }))
            .corner_radius(6)
            .inner_margin(egui::Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    // the chosen one is told by its ring as well as by colour
                    let (c, _) = ui.allocate_exact_size(vec2(14.0, ICON), Sense::hover());
                    ui.painter().circle_stroke(c.center(), 5.5, Stroke::new(1.5, if on { theme::ACCENT } else { theme::TEXT_FAINT }));
                    if on {
                        ui.painter().circle_filled(c.center(), 3.0, theme::ACCENT);
                    }
                    icon_at(ui, set, t.icon, if on { theme::ACCENT } else { theme::TEXT_DIM });
                    ui.label(RichText::new(t.title).size(TITLE).color(if on { theme::ACCENT } else { theme::TEXT }));
                    if !t.right.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(&t.right).size(NOTE).color(theme::TEXT_DIM)));
                    }
                });
                if !t.about.is_empty() {
                    note(ui, t.about);
                }
                if !t.faint.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&t.faint).size(NOTE).color(theme::TEXT_FAINT)).wrap());
                }
            })
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        theme::mark(ui.ctx(), t.mark.clone(), r.rect);
        if r.clicked() {
            hit = Some(i);
        }
        ui.add_space(4.0);
    }
    hit
}

/// The sign of a warning without an icon of its own: a triangle with «!».
fn sign(ui: &mut Ui, col: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(ICON, ICON), Sense::hover());
    let c = r.center();
    let pts = vec![egui::pos2(c.x, r.top() + 1.5), egui::pos2(r.right() - 0.5, r.bottom() - 1.5), egui::pos2(r.left() + 0.5, r.bottom() - 1.5)];
    ui.painter().add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
    ui.painter().line_segment([egui::pos2(c.x, r.top() + 6.0), egui::pos2(c.x, r.bottom() - 6.0)], Stroke::new(1.8, BOX_FILL));
    ui.painter().circle_filled(egui::pos2(c.x, r.bottom() - 3.8), 1.1, BOX_FILL);
}

/// A warning: its own box with a coloured edge, its sign (or `icon`), what is wrong, why, and its button.
/// `stop` is red (the build stops or the game breaks), else yellow. Returns the box and whether the button was
/// pressed; with `whole` the whole box is the button and `mark` names the box, else `mark` names the button
/// and `{mark}:box` the box.
#[allow(clippy::too_many_arguments)]
pub fn warning(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, stop: bool, title: &str, why: &str, button: &str, mark: &str, whole: bool) -> (Response, bool) {
    let col = if stop { theme::ERROR } else { theme::WARN };
    let mut pressed = false;
    let out = egui::Frame::new()
        .fill(if stop { Color32::from_rgb(50, 32, 31) } else { Color32::from_rgb(48, 40, 28) })
        .stroke(Stroke::new(1.0, col.gamma_multiply(0.6)))
        .corner_radius(6)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                match icon {
                    Some(_) if set.is_some() => icon_at(ui, set, icon, col),
                    _ => sign(ui, col),
                }
                ui.add(egui::Label::new(RichText::new(title).size(ITEM).color(theme::TEXT)).wrap());
            });
            if !why.is_empty() {
                note(ui, why);
            }
            if !button.is_empty() {
                let text = RichText::new(if whole { format!("{button} →") } else { button.to_string() }).size(NOTE + 0.5).color(col);
                if whole {
                    // the box answers the click; the words only look like its button
                    ui.add(egui::Label::new(text).selectable(false));
                } else {
                    let b = ui.add(egui::Button::new(text).fill(Color32::TRANSPARENT).stroke(Stroke::new(1.0, col.gamma_multiply(0.7))));
                    if !mark.is_empty() {
                        theme::mark(ui.ctx(), mark, b.rect);
                    }
                    pressed = b.clicked();
                }
            }
        });
    let resp = if whole { out.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand) } else { out.response };
    if whole {
        pressed = resp.clicked();
    }
    if !mark.is_empty() {
        // only the part a hand can reach: a box scrolled out of its list is not clickable
        let seen = resp.rect.intersect(ui.clip_rect());
        if seen.height() > 8.0 {
            theme::mark(ui.ctx(), if whole { mark.to_string() } else { format!("{mark}:box") }, seen);
        }
    }
    ui.add_space(4.0);
    (resp, pressed)
}

/// The window's main button: filled with the accent, its icon before the words.
pub fn primary(ui: &mut Ui, set: Option<&IconSet>, icon: Option<Icon>, label: &str, enabled: bool, mark: &str) -> Response {
    let text = RichText::new(label).size(15.0).strong().color(if enabled { Color32::from_rgb(30, 24, 14) } else { theme::TEXT_FAINT });
    let tex = set.zip(icon).and_then(|(s, i)| s.tex.get(i.id()));
    let b = match tex {
        Some(t) => egui::Button::image_and_text(egui::Image::new((t.id(), vec2(ICON, ICON))).tint(if enabled { Color32::from_rgb(30, 24, 14) } else { theme::TEXT_FAINT }), text),
        None => egui::Button::new(text),
    };
    let r = ui.add_enabled(enabled, b.fill(if enabled { theme::ACCENT } else { theme::SURFACE_HI }).min_size(vec2(140.0, 34.0)));
    if !mark.is_empty() {
        theme::mark(ui.ctx(), mark, r.rect);
    }
    r
}
