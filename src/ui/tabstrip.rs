//! The strip of open maps above the view: one tab per map, a dot on a tab with unsaved work, × to close,
//! «+» to open one more.

use std::path::Path;

use bevy_egui::egui::{self, FontId, Rect, Sense, vec2};

use super::theme::{self, ACCENT, LINE, SURFACE, SURFACE_HI, TEXT, TEXT_DIM};
use crate::actions::{Action, Actions};
use crate::app::recent::same_path;
use crate::icons::{self, Icon, IconSet};
use crate::tabs::{self, TabsReq};

pub const HEIGHT: f32 = 30.0;
const TITLE_MAX: f32 = 190.0;
/// About eight letters and the ellipsis: a shorter cut says nothing about the map.
const TITLE_MIN: f32 = 72.0;

/// `opening`: the map being loaded, while it loads — a big map takes a few seconds, and the strip says so.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut egui::Ui, set: &IconSet, current: Option<&Path>, dirty: bool, loading: bool, opening: Option<&Path>, actions: &mut Actions) {
    let list = tabs::list();
    let online = crate::collab::client::tab_link();
    // many tabs narrow down to fit the window, as in a browser; past the narrowest they scroll
    let room = ui.available_width() - 40.0 - if opening.is_some() { 200.0 } else { 0.0 };
    let title_max = (room / list.len().max(1) as f32 - 46.0).clamp(TITLE_MIN, TITLE_MAX);
    egui::ScrollArea::horizontal().id_salt("tabs_strip").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (i, t) in list.iter().enumerate() {
                let on = current.is_some_and(|c| same_path(c, &t.path));
                let link = online.as_ref().filter(|l| same_path(&l.path, &t.path));
                let unsaved = if link.is_some() { false } else if on { dirty } else { t.parked };
                let busy = opening.is_some_and(|o| same_path(o, &t.path));
                tab(ui, set, i, &t.title(), &t.tip(), &t.path, title_max, on, unsaved, link, busy, loading, actions);
            }
            ui.add_space(4.0);
            let r = new_tab_button(ui, set, !loading);
            theme::mark(ui.ctx(), "tab:new", r.rect);
            if r.clicked() {
                actions.push(Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::Open }));
            }
            if !tabs::keeper() && tabs::other_keeper_alive() {
                ui.add_space(8.0);
                let r = ui.label(egui::RichText::new("Второе окно редактора: здесь только одна карта, вкладки — в первом окне").color(theme::WARN).size(13.0)).on_hover_text(
                    "Отложенные карты и их несохранённые правки — в первом окне. Здесь можно открыть одну карту; другая откроется вместо неё, с вопросом о сохранении. Чтобы работать с вкладками, закройте это окно и откройте карту в первом.",
                );
                theme::mark(ui.ctx(), "tab:other_window", r.rect);
            }
            if let Some(o) = opening {
                let name = o.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.add_space(8.0);
                let r = ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                    ui.label(egui::RichText::new(format!("Открываю {name}…")).color(TEXT_DIM).size(13.0));
                });
                theme::mark(ui.ctx(), "tab:opening", r.response.rect);
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn tab(
    ui: &mut egui::Ui,
    set: &IconSet,
    i: usize,
    title: &str,
    full: &str,
    path: &Path,
    title_max: f32,
    on: bool,
    unsaved: bool,
    link: Option<&crate::collab::client::TabLink>,
    busy: bool,
    loading: bool,
    actions: &mut Actions,
) {
    let font = FontId::proportional(13.0);
    let color = if on { TEXT } else { TEXT_DIM };
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_string(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(title_max);
    let galley = ui.painter().layout_job(job);
    let text_w = galley.size().x.min(title_max);
    let (dot_w, close_w, pad) = (12.0, 18.0, 8.0);
    let w = pad + dot_w + text_w + 6.0 + close_w + pad * 0.5;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, HEIGHT - 4.0), Sense::click());
    let close_rect = Rect::from_center_size(egui::pos2(rect.right() - pad * 0.5 - close_w / 2.0, rect.center().y), vec2(close_w, close_w));
    let close = ui.interact(close_rect, ui.id().with(("tab_close", i)), Sense::click());
    let p = ui.painter();
    let bg = if on {
        SURFACE_HI
    } else if resp.hovered() {
        SURFACE
    } else {
        egui::Color32::TRANSPARENT
    };
    p.rect_filled(rect, egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 }, bg);
    if on {
        p.hline(rect.left() + 2.0..=rect.right() - 2.0, rect.bottom() - 1.0, egui::Stroke::new(2.0, ACCENT));
    } else {
        p.hline(rect.left()..=rect.right(), rect.bottom() - 0.5, egui::Stroke::new(1.0, LINE));
    }
    let dot_rect = Rect::from_center_size(egui::pos2(rect.left() + pad + dot_w / 2.0, rect.center().y), vec2(8.0, 8.0));
    if busy {
        egui::Spinner::new().size(10.0).color(ACCENT).paint_at(ui, dot_rect.expand(1.0));
    } else if let Some(l) = link {
        use crate::collab::client::Phase;
        let col = match l.phase {
            Phase::Live => egui::Color32::from_rgb(110, 200, 130),
            Phase::Refused => theme::ERROR,
            _ => theme::WARN,
        };
        p.circle_filled(dot_rect.center(), 3.5, col);
    } else if unsaved && !icons::paint(p, dot_rect, Icon::TabUnsaved, ACCENT, set) {
        p.circle_filled(dot_rect.center(), 3.5, ACCENT);
    }
    let text_rect = Rect::from_min_size(egui::pos2(rect.left() + pad + dot_w, rect.center().y - galley.size().y / 2.0), vec2(text_w, galley.size().y));
    p.with_clip_rect(text_rect.intersect(ui.clip_rect())).galley(text_rect.min, galley, color);
    let cfg = if close.hovered() { TEXT } else { TEXT_DIM };
    if close.hovered() {
        p.rect_filled(close_rect, 4, SURFACE);
    }
    let ir = Rect::from_center_size(close_rect.center(), vec2(10.0, 10.0));
    if !icons::paint(p, ir, Icon::TabClose, cfg, set) {
        let s = egui::Stroke::new(1.5, cfg);
        p.line_segment([ir.left_top(), ir.right_bottom()], s);
        p.line_segment([ir.right_top(), ir.left_bottom()], s);
    }
    theme::mark(ui.ctx(), format!("tab:{i}"), rect);
    theme::mark(ui.ctx(), format!("tab_close:{i}"), close_rect);
    let tip = if let Some(l) = link {
        use crate::collab::client::Phase;
        let state = match (l.phase, l.away, l.viewer) {
            (Phase::Live, true, true) => "Онлайн · на связи (зритель) — нажмите, чтобы вернуться",
            (Phase::Live, true, false) => "Онлайн · на связи — нажмите, чтобы вернуться",
            (Phase::Live, false, true) => "Онлайн · на связи (зритель)",
            (Phase::Live, false, false) => "Онлайн · на связи",
            (Phase::Lost, true, _) => "Онлайн · нет связи — переподключится при возврате",
            (Phase::Lost, false, _) => "Онлайн · нет связи",
            (Phase::Refused, _, _) => "Онлайн · соединение отклонено",
            _ => "Онлайн · подключение…",
        };
        format!("{full}\n{state}")
    } else if unsaved {
        format!("{full}\nЕсть несохранённые правки")
    } else {
        full.to_string()
    };
    let close = close.on_hover_text(if link.is_some() { "Выйти из режима «Онлайн»" } else { "Закрыть вкладку" });
    // by file, not by place: a close that lands after another one must not hit the neighbour; nothing while
    // a map is loading
    if loading {
        resp.on_hover_text(tip);
    } else if close.clicked() || resp.middle_clicked() {
        actions.push(Action::Tabs(TabsReq::Close { index: None, path: Some(path.to_path_buf()), choice: None }));
    } else if resp.on_hover_text(tip).clicked() && !on {
        actions.push(Action::Tabs(TabsReq::Switch { index: None, path: Some(path.to_path_buf()) }));
    }
}

/// Closing a tab that is not on screen but holds unsaved work asks first.
pub fn ask_close(ctx: &egui::Context, actions: &mut Actions) {
    let Some(path) = tabs::asking_close() else { return };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let answer = |choice: &str| Action::Tabs(TabsReq::Close { index: None, path: Some(path.clone()), choice: Some(choice.into()) });
    egui::Modal::new(egui::Id::new("tab_close_confirm")).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.label(egui::RichText::new("Закрыть вкладку?").strong().size(16.0));
        ui.label(format!("В карте {name} есть несохранённые правки. Чтобы их сохранить, откройте вкладку и нажмите «Сохранить»."));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let b = ui.add(egui::Button::new(egui::RichText::new("Открыть вкладку").color(ACCENT)));
            theme::mark(ui.ctx(), "tab_confirm:open", b.rect);
            if b.clicked() {
                actions.push(answer("open"));
            }
            let b = ui.button("Закрыть без сохранения");
            theme::mark(ui.ctx(), "tab_confirm:discard", b.rect);
            if b.clicked() {
                actions.push(answer("discard"));
            }
            let b = ui.button("Отмена");
            theme::mark(ui.ctx(), "tab_confirm:cancel", b.rect);
            if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(answer("cancel"));
            }
        });
    });
}

/// «+» for one more tab; without the icon file a plus is drawn, not the first letters of its meaning.
fn new_tab_button(ui: &mut egui::Ui, set: &IconSet, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), if enabled { Sense::click() } else { Sense::hover() });
    let hovered = resp.hovered() && enabled;
    if hovered {
        ui.painter().rect_filled(rect, 4, SURFACE_HI);
    }
    let fg = if !enabled { TEXT_DIM.gamma_multiply(0.6) } else if hovered { TEXT } else { egui::Color32::from_gray(190) };
    let ir = Rect::from_center_size(rect.center(), vec2(15.0, 15.0));
    if !icons::paint(ui.painter(), ir, Icon::TabNew, fg, set) {
        let s = egui::Stroke::new(1.75, fg);
        let (c, h) = (rect.center(), 6.0);
        ui.painter().line_segment([c - vec2(h, 0.0), c + vec2(h, 0.0)], s);
        ui.painter().line_segment([c - vec2(0.0, h), c + vec2(0.0, h)], s);
    }
    let tip = "Открыть ещё одну карту в новой вкладке";
    if enabled { resp.on_hover_text(tip) } else { resp.on_disabled_hover_text(tip) }
}
