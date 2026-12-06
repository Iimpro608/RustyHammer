//! «С чего начать»: five big tiles over a map that has nothing but what «Новая карта» put in it. Each opens
//! the tool for that first step; they step aside while a tool is at work or a modal card is open, move beside a
//! window that reaches down to them, and are gone once the map has anything of its own.

use std::collections::HashSet;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, TEXT, TEXT_DIM};
use super::{Tool, UiState};
use crate::cmds::Cmd;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{Editor, Selection};
use crate::icons::{self, Icon};

/// What «Новая карта» puts in besides ground and sky.
pub(crate) const MADE: [&str; 5] = ["info_player_start", "light_environment", "env_sun", "env_fog_controller", "shadow_control"];

#[derive(Default)]
pub struct Starter {
    key: Option<(u64, u64)>,
    empty: bool,
    /// Maps whose tiles were put away with «×» this session.
    closed: HashSet<PathBuf>,
}

/// Nothing but ground squares, the sky shell and the four things of a new map.
fn is_empty(doc: &Doc) -> bool {
    if doc.points().any(|(_, e)| !MADE.contains(&e.class().to_ascii_lowercase().as_str())) {
        return false;
    }
    let mut plain = 0;
    for (id, owner) in doc.solids() {
        if !matches!(owner, SolidOwner::World) {
            return false;
        }
        let Some(t) = doc.solid(id) else { continue };
        if !crate::brushedit::has_disp(t) {
            plain += 1;
            if plain > 6 {
                return false;
            }
        }
    }
    true
}

/// The windows on screen that reach into `band`, as of the last frame. egui keeps a fold state under
/// `<id>/collapsing` for every window it has drawn and for nothing else, which tells windows from the floating
/// bars and chips.
fn windows_in(ctx: &egui::Context, band: egui::Rect) -> Vec<(egui::Id, egui::Rect)> {
    let shown = ctx.memory(|m| m.areas().visible_layer_ids());
    shown
        .into_iter()
        .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground) && egui::collapsing_header::CollapsingState::load(ctx, l.id.with("collapsing")).is_some())
        .filter_map(|l| ctx.memory(|m| m.area_rect(l.id)).map(|r| (l.id, r)))
        .filter(|(_, r)| r.intersects(band))
        .collect()
}

/// Reference windows kept open between sessions: when the view has no room beside them, the tiles go over them.
const DOCKED: [&str; 1] = ["legend"];

/// Where the tiles go at the bottom of the view, and whether they go over a docked window. Windows that reach down
/// there (such as «Значки на карте», as tall as the view on a small window) push them to the wider side; when
/// that leaves too little for two tiles, the docked ones are let be and the tiles lie over them. None when
/// another window takes the room.
fn room(ctx: &egui::Context, view: egui::Rect) -> Option<(egui::Rect, bool)> {
    let band = egui::Rect::from_min_max(egui::pos2(view.left(), view.bottom() - 280.0), view.max);
    let all = windows_in(ctx, band);
    if let Some(r) = beside(view, band, all.iter().map(|w| w.1)) {
        return Some((r, false));
    }
    let docked = |id: egui::Id| DOCKED.iter().any(|d| egui::Id::new(*d) == id);
    beside(view, band, all.iter().filter(|w| !docked(w.0)).map(|w| w.1)).map(|r| (r, true))
}

/// The wider free side of `band` left by these windows, at least two tiles wide.
fn beside(view: egui::Rect, band: egui::Rect, wins: impl Iterator<Item = egui::Rect>) -> Option<egui::Rect> {
    let (mut lo, mut hi) = (band.left(), band.right());
    for w in wins {
        if w.right() <= lo || w.left() >= hi {
            continue;
        }
        // what is left of the window and what is right of it, 8 points clear
        let (l, r) = ((w.left() - 8.0 - lo).max(0.0), (hi - w.right() - 8.0).max(0.0));
        if l >= r {
            hi = lo + l;
        } else {
            lo = hi - r;
        }
    }
    (hi - lo >= 280.0).then(|| egui::Rect::from_min_max(egui::pos2(lo, view.top()), egui::pos2(hi, view.bottom())))
}

struct TileDef {
    key: &'static str,
    icon: Icon,
    title: &'static str,
    sub: &'static str,
}

/// The tile row's width the title and both header buttons need side by side (Russian and English alike).
const HEAD_W: f32 = 420.0;

const TILES: [TileDef; 5] = [
    TileDef { key: "terrain", icon: Icon::ToolTerrain, title: "Слепить рельеф", sub: "холмы, ямы, дороги" },
    TileDef { key: "water", icon: Icon::KindWater, title: "Налить воду", sub: "пруд или озеро" },
    TileDef { key: "forest", icon: Icon::Foliage, title: "Посадить лес", sub: "кисть «Растения»" },
    TileDef { key: "house", icon: Icon::BuildRoom, title: "Построить дом", sub: "стены и комната" },
    TileDef { key: "sky", icon: Icon::World, title: "Настроить небо и туман", sub: "окно «Мир»" },
];

/// Lines centred on the tile.
fn centred(ui: &egui::Ui, text: &str, size: f32, color: egui::Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_string(), egui::FontId::proportional(size), color, width);
    job.halign = egui::Align::Center;
    ui.fonts_mut(|f| f.layout_job(job))
}

#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut u: ResMut<UiState>,
    ed: Option<Res<Editor>>,
    sel: Res<Selection>,
    s: Res<crate::app::Session>,
    water: Option<Res<crate::water::WaterDraw>>,
    ground: Option<Res<crate::disp_new::TerrainDraw>>,
    world: Option<Res<crate::world::WorldUi>>,
    hm: Res<crate::heightmap::HeightmapState>,
    mut lessons: ResMut<crate::lessons::Lessons>,
    mut st: Local<Starter>,
) -> Result {
    let Some(ed) = ed else { return Ok(()) };
    if s.start || s.mode != Some(crate::app::MapMode::Plain) {
        return Ok(());
    }
    let key = (ed.doc.epoch, ed.revision);
    if st.key != Some(key) {
        st.key = Some(key);
        st.empty = is_empty(&ed.doc);
    }
    let path = ed.doc.path.clone();
    // an open tool column needs the height the tiles take: they come back when it closes
    let busy = !matches!(u.tool, Tool::Move | Tool::Select) || u.tg.open.is_some() || !sel.ids.is_empty() || water.is_some_and(|w| w.armed) || ground.is_some_and(|g| g.armed) || world.is_some_and(|w| w.open) || crate::bounds::is_open() || crate::leak::shown() || hm.open || lessons.active();
    if !st.empty || busy || st.closed.contains(&path) {
        return Ok(());
    }
    let Some(view) = u.extra.marks.get("view").copied() else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    // a modal card is asked for by itself: it is a plain area, not a window (as of the last frame)
    if ctx.memory(|m| m.top_modal_layer()).is_some() {
        return Ok(());
    }
    let Some((view, over)) = room(&ctx, view) else { return Ok(()) };
    let gap = 10.0;
    // a narrow view (a large interface on a small screen) takes the tiles in two or three rows
    let fit = |n: f32| (view.width() - 72.0 - gap * (n - 1.0)) / n;
    let cols = (2..=5).rev().find(|&n| fit(n as f32) >= 96.0).unwrap_or(2);
    let tw = fit(cols as f32).clamp(96.0, 156.0);
    // the tallest title decides the tiles' height; on narrow tiles the second line stays out
    let with_sub = tw >= 130.0;
    // a short view (a large interface under the tab strip) gets lower tiles: the keys panel and the light switch
    // stand above them in the same corner
    let short = view.height() < 500.0;
    let (icon_y, icon_s, title_y) = if short { (22.0, 24.0, 40.0) } else { (30.0, 30.0, 54.0) };
    let text_h = |ui: &egui::Ui, t: &TileDef| centred(ui, t.title, 15.0, TEXT, tw - 12.0).size().y + if with_sub { centred(ui, t.sub, 12.0, TEXT_DIM, tw - 12.0).size().y + 2.0 } else { 0.0 };
    let mut pick: Option<&'static str> = None;
    let mut close = false;
    let mut learn = false;
    let id = egui::Id::new("starter_tiles");
    // a view too short for them (a large interface in a small window) would push them onto the top bar: they
    // wait for a taller one, «Обучение» stays on the bar meanwhile
    // the height they had in this many columns, so a wider view with fewer rows brings them back
    let tall = egui::Id::new("starter_tiles_h");
    if ctx.data(|d| d.get_temp::<(usize, f32)>(tall)).is_some_and(|(c, h)| c == cols && h > view.height() - 30.0) {
        return Ok(());
    }
    let seen_before = ctx.memory(|m| m.area_rect(id)).is_some();
    let shown = egui::Area::new(id)
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_BOTTOM)
        .fixed_pos(egui::pos2(view.center().x, view.bottom() - 20.0))
        .constrain_to(view)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(12).inner_margin(14).show(ui, |ui| {
                let row_w = tw * cols as f32 + gap * (cols - 1) as f32;
                ui.set_max_width(row_w);
                let th = title_y + 8.0 + TILES.iter().map(|t| text_h(ui, t)).fold(0f32, f32::max);
                let buttons = |ui: &mut egui::Ui, close: &mut bool, learn: &mut bool| {
                    let r = ui.add(egui::Button::new(egui::RichText::new("Убрать").size(13.0)).frame(false)).on_hover_text("Подсказки вернутся, когда карта откроется снова пустой");
                    theme::mark(ui.ctx(), "starter:close", r.rect);
                    *close = r.clicked();
                    ui.add_space(8.0);
                    let r = ui.button(egui::RichText::new("Учиться по шагам…").size(13.5)).on_hover_text("Урок на этой карте: дом, блоки, земля, свет и другое");
                    theme::mark(ui.ctx(), "starter:lessons", r.rect);
                    *learn = r.clicked();
                };
                // two tile columns leave no room for the title and both buttons on one line: the buttons go under it
                if row_w < HEAD_W {
                    ui.label(egui::RichText::new("С чего начать").size(17.0).color(TEXT));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| buttons(ui, &mut close, &mut learn));
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.set_width(row_w);
                        ui.label(egui::RichText::new("С чего начать").size(17.0).color(TEXT));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| buttons(ui, &mut close, &mut learn));
                    });
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
                    for t in &TILES {
                        let (rect, r) = ui.allocate_exact_size(egui::vec2(tw, th), egui::Sense::click());
                        theme::mark(ui.ctx(), format!("starter:{}", t.key), rect);
                        let hov = r.hovered();
                        let p = ui.painter();
                        p.rect(
                            rect,
                            10,
                            if hov { egui::Color32::from_rgb(56, 50, 40) } else { theme::SURFACE },
                            egui::Stroke::new(1.0, if hov { ACCENT } else { theme::LINE }),
                            egui::StrokeKind::Inside,
                        );
                        icons::paint(p, egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + icon_y), egui::vec2(icon_s, icon_s)), t.icon, if hov { ACCENT } else { TEXT }, &u.icons);
                        let title = centred(ui, t.title, 15.0, TEXT, tw - 12.0);
                        let ty = rect.top() + title_y;
                        let below = ty + title.size().y + 2.0;
                        p.galley(egui::pos2(rect.center().x, ty), title, TEXT);
                        if with_sub {
                            p.galley(egui::pos2(rect.center().x, below), centred(ui, t.sub, 12.0, TEXT_DIM, tw - 12.0), TEXT_DIM);
                        }
                        if r.clicked() {
                            pick = Some(t.key);
                        }
                    }
                });
            });
        });
    theme::mark(&ctx, "starter:panel", shown.response.rect);
    // over a docked window: above it, in the same layer the panels beside the tiles look for them in
    if over {
        ctx.move_to_top(shown.response.layer_id);
    }
    // not from the first frame an area shows: egui lays it out once unseen, at no width
    if seen_before {
        ctx.data_mut(|d| d.insert_temp(tall, (cols, shown.response.rect.height())));
    }
    if close {
        st.closed.insert(path);
    }
    if learn {
        lessons.here = true;
        lessons.picker = true;
    }
    match pick {
        Some("terrain") => u.extra.cmds.push(Cmd::ToolTerrain),
        Some("water") => u.extra.cmds.push(Cmd::WaterCreate),
        Some("forest") => u.extra.cmds.push(Cmd::ToolFoliage),
        Some("house") => {
            u.tg.mode_req = Some("room");
            u.extra.cmds.push(Cmd::ToolBuild);
        }
        // the tiles are hidden while «Мир» is open, so this always opens it
        Some("sky") => u.extra.cmds.push(Cmd::WorldPanel),
        _ => {}
    }
    Ok(())
}
