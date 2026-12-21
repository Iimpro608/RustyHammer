//! The card of a selected road: a cross-section at the top, then sections that fold away — sizes, surface,
//! edges (each side its own when asked), bands along the edge, points — and «Удалить дорогу». Every change is one
//! rebuild and one undo step: a slider shows its value while it is held and sends it once let go.

use std::ops::RangeInclusive;

use bevy_egui::egui::{self, Color32, FontId, Rect, Sense, Stroke, Ui, vec2};

use super::{prop, theme, typing};
use crate::actions::{Action, Actions};
use crate::icons::{self, Icon, IconSet};
use crate::road::{self, Lay};
use crate::shape::{LayReq, RoadCard, ShapeReq};
use serde_json::json;

/// A material's small picture by its name.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pic {
    Ready(egui::TextureId),
    Loading,
    /// No such material in the game, the packs or the map's own.
    Missing,
}

pub type Pics<'a> = dyn FnMut(&egui::Context, &str) -> Pic + 'a;

/// Whether material `name` is there at all; asked once per name and run of the game's files.
pub fn found(vfs: &std::sync::Arc<crate::vfs::Vfs>, name: &str) -> bool {
    static SEEN: std::sync::Mutex<Option<(usize, std::collections::HashMap<String, bool>)>> = std::sync::Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let at = std::sync::Arc::as_ptr(vfs) as usize;
    if g.as_ref().is_none_or(|x| x.0 != at) {
        *g = Some((at, Default::default()));
    }
    let map = &mut g.as_mut().unwrap().1;
    *map.entry(name.to_string()).or_insert_with(|| crate::material::resolve(vfs, name).found)
}

const K: f64 = crate::tools::UNITS_PER_M as f64;
const FOLD_H: f32 = 28.0;
const TILE_W: f32 = 64.0;
const TILE_PIC: f32 = 38.0;
const TILE_H: f32 = TILE_PIC + 24.0;

fn set_req(rec: u64, q: ShapeReq) -> Action {
    Action::Shape(ShapeReq { op: "set".into(), rec: Some(rec), ..q })
}

fn band_req(rec: u64, id: u32, q: ShapeReq) -> Action {
    Action::Shape(ShapeReq { op: "band_set".into(), rec: Some(rec), band_id: Some(id), ..q })
}

fn m(u: f64) -> String {
    crate::names::num(u / K, 2)
}

// ---------------------------------------------------------------------------------------------------------------
// pieces of the card

/// A section's head, the whole width: arrow, icon, title, and on the right what is set inside. Open or shut is
/// kept in the settings with the other cards' sections.
fn fold(ui: &mut Ui, set: &IconSet, key: &str, icon: Option<Icon>, title: &str, summary: &str, open_first: bool, small: bool, body: impl FnOnce(&mut Ui)) {
    let stored = format!("road:{key}");
    let mut open = open_first != super::form::turned(ui.ctx(), &stored);
    let w = ui.available_width();
    let h = if small { 24.0 } else { FOLD_H };
    let (r, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let p = ui.painter();
    let hover = resp.hovered();
    if !small || hover {
        p.rect_filled(r, theme::RADIUS, if hover { theme::SURFACE_HI } else { theme::SURFACE });
    }
    // the arrow is drawn: the panel font has no ▸
    let c = egui::pos2(r.left() + 10.0, r.center().y);
    let pts = if open { vec![c + vec2(-4.0, -2.5), c + vec2(4.0, -2.5), c + vec2(0.0, 3.0)] } else { vec![c + vec2(-2.5, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.5, 4.0)] };
    p.add(egui::Shape::convex_polygon(pts, theme::TEXT_DIM, Stroke::NONE));
    let mut x = r.left() + 20.0;
    if let Some(i) = icon {
        let ir = Rect::from_center_size(egui::pos2(x + 9.0, r.center().y), vec2(16.0, 16.0));
        icons::paint(p, ir, i, if open { theme::ACCENT } else { Color32::from_gray(190) }, set);
        x += 24.0;
    }
    let font = FontId::proportional(if small { 12.5 } else { 13.5 });
    let g = p.layout_no_wrap(title.to_string(), font, if small { theme::TEXT_DIM } else { theme::TEXT });
    let tw = g.size().x;
    p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, theme::TEXT);
    if !summary.is_empty() {
        let room = (r.right() - 8.0 - (x + tw + 12.0)).max(0.0);
        if room > 24.0 {
            let mut job = egui::text::LayoutJob::simple_singleline(summary.to_string(), FontId::proportional(12.0), theme::TEXT_FAINT);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let g = p.layout_job(job);
            p.galley(egui::pos2(r.right() - 8.0 - g.size().x, r.center().y - g.size().y / 2.0), g, theme::TEXT_FAINT);
        }
    }
    theme::mark(ui.ctx(), format!("road:fold:{key}"), r);
    if resp.on_hover_text(if open { "Свернуть" } else { "Развернуть" }).clicked() {
        open = !open;
        super::form::turn(ui.ctx(), &stored);
    }
    if open {
        ui.add_space(6.0);
        body(ui);
    }
    ui.add_space(if small { 4.0 } else { 8.0 });
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Metres,
    Degrees,
}

/// A value being dragged and not yet sent, or sent and not yet back in the map: what the card shows meanwhile.
#[derive(Clone)]
struct Draft {
    key: egui::Id,
    v: f64,
    /// The request the value goes out as, until it is sent.
    act: Option<Action>,
    /// Seconds (egui's clock) it was sent at.
    sent: f64,
    rec: u64,
    epoch: u64,
}

static DRAFTS: std::sync::Mutex<Vec<Draft>> = std::sync::Mutex::new(Vec::new());

fn drafts() -> std::sync::MutexGuard<'static, Vec<Draft>> {
    DRAFTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Every frame, drawn or not: a value let go goes out once the button is up, even when its card is gone by then;
/// one of another road or another map is dropped. `sel` is the selected road's record and the map's epoch.
pub fn flush(ctx: &egui::Context, actions: &mut Actions, sel: Option<(u64, u64)>) {
    let mut d = drafts();
    if d.is_empty() {
        return;
    }
    d.retain(|x| sel == Some((x.rec, x.epoch)));
    if ctx.input(|i| i.pointer.any_down()) {
        return;
    }
    let now = ctx.input(|i| i.time);
    for x in d.iter_mut() {
        if let Some(a) = x.act.take() {
            actions.push(a);
            x.sent = now;
        }
    }
}

#[cfg(test)]
fn busy() -> bool {
    drafts().iter().any(|x| x.act.is_some())
}

/// A slider across the value column and its number at the end, dragged or typed. While the slider is held only
/// the card follows it; let go, `make` turns the value into the request sent ([`flush`]). A value the map holds
/// outside the range is shown as it is and not changed until it is moved.
#[allow(clippy::too_many_arguments)]
/// `at`: the road's record, the map's epoch, and the band's id (0 for the road's own values).
fn number(ui: &mut Ui, at: (u64, u64, u32), mark: &str, src: f64, range: RangeInclusive<f64>, kind: Kind, log: bool, make: impl Fn(f64) -> Action + Clone + Send + 'static) {
    let (rec, epoch, band) = at;
    let key = egui::Id::new(("road_num", rec, band, mark));
    let now = ui.input(|i| i.time);
    let held = {
        let mut d = drafts();
        // sent: kept until the rebuilt road shows it (sizes come back whole units), or a while if it was refused
        d.retain(|x| x.key != key || x.act.is_some() || ((x.v - src).abs() >= 0.51 && now - x.sent <= 2.0));
        d.iter().find(|x| x.key == key).map(|x| x.v)
    };
    let mut v = held.unwrap_or(src);
    let (lo, hi) = (*range.start(), *range.end());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = prop::GAP;
        let room = ui.available_width();
        ui.spacing_mut().slider_width = (room - prop::FIELD_W - prop::GAP - 2.0).max(40.0);
        let s = ui.add(egui::Slider::new(&mut v, range.clone()).show_value(false).logarithmic(log).clamping(egui::SliderClamping::Edits));
        theme::mark(ui.ctx(), format!("{mark}:slider"), s.rect);
        let speed = ((hi - lo) / 600.0).max(0.05);
        let make2 = make.clone();
        let write = move |x: f64| Some(make2(x.clamp(lo, hi)));
        let id = egui::Id::new(("road_typed", rec, mark));
        let t = ui
            .allocate_ui(vec2(prop::FIELD_W, 24.0), |ui| match kind {
                Kind::Metres => {
                    let dv = crate::water::in_metres(egui::DragValue::new(&mut v).range(range.clone()).clamp_existing_to_range(false).speed(speed));
                    let p = typing::parse_comma(" м");
                    typing::num(ui, typing::Owner::Ent(rec), id, dv, move || typing::comma(src / K, 2, " м"), move |t| p(t).map(|x| x * K), write)
                }
                Kind::Degrees => {
                    let dv = egui::DragValue::new(&mut v).range(range.clone()).clamp_existing_to_range(false).speed(1.0).max_decimals(0).suffix("°");
                    typing::num(ui, typing::Owner::Ent(rec), id, dv, move || typing::comma(src, 0, "°"), typing::parse_comma("°"), write)
                }
            })
            .inner;
        theme::mark(ui.ctx(), mark.to_string(), t.resp.rect);
        // moved by hand: a value set from the map never counts as a change
        if s.changed() || (!t.typing && t.resp.changed()) {
            let mut d = drafts();
            d.retain(|x| x.key != key);
            d.push(Draft { key, v, act: Some(make(v.clamp(lo, hi))), sent: 0.0, rec, epoch });
        }
    });
}

/// A labelled [`number`] row.
#[allow(clippy::too_many_arguments)]
fn number_row(ui: &mut Ui, at: (u64, u64, u32), label: &str, tip: &str, mark: &str, src: f64, range: RangeInclusive<f64>, kind: Kind, log: bool, make: impl Fn(f64) -> Action + Clone + Send + 'static) {
    prop::row(ui, label, tip, |ui| number(ui, at, mark, src, range, kind, log, make));
}

enum Tile {
    Ready(usize),
    /// The part's own material, not one of the ready ones.
    Cur,
    Recent(String),
    Ask,
}

enum Pick {
    Ready(usize),
    Own(String),
}

/// The materials of a part as tiles with their pictures: the ready ones, the part's own one, own ones put on
/// roads lately, and «Свой…», which opens the material window and sends the choice as `ask(name)`.
#[allow(clippy::too_many_arguments)]
fn tiles(ui: &mut Ui, set: &IconSet, pics: &mut Pics, mark: &str, ready: &[(&str, &str)], cur: &str, tip: &str, ask: impl FnOnce(String) -> Action + Send + 'static) -> Option<Pick> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let lit = ready.iter().position(|(_, x)| same(x, cur));
    let mut list: Vec<(Tile, String, String)> = ready.iter().enumerate().map(|(k, (n, x))| (Tile::Ready(k), n.to_string(), x.to_string())).collect();
    if lit.is_none() && !cur.is_empty() {
        list.push((Tile::Cur, super::matrow::short(cur), cur.to_string()));
    }
    for r in road::recent().into_iter().filter(|r| !same(r, cur) && !ready.iter().any(|(_, x)| same(x, r))).take(3) {
        list.push((Tile::Recent(r.clone()), super::matrow::short(&r), r));
    }
    list.push((Tile::Ask, "Свой…".into(), String::new()));
    let room = ui.available_width();
    let cols = (((room + prop::GAP) / (TILE_W + prop::GAP)).floor() as usize).clamp(1, list.len());
    let w = ((room - (cols - 1) as f32 * prop::GAP) / cols as f32).floor();
    let mut out = None;
    let mut ask = Some(ask);
    let rows = list.len().div_ceil(cols);
    for (row, line) in list.chunks(cols).enumerate() {
        let (strip, _) = ui.allocate_exact_size(vec2(room, TILE_H), Sense::hover());
        for (k, (tile, name, mat)) in line.iter().enumerate() {
            let r = Rect::from_min_size(egui::pos2(strip.left() + k as f32 * (w + prop::GAP), strip.top()), vec2(w, TILE_H));
            let tm = match tile {
                Tile::Ready(i) => format!("{mark}:{i}"),
                Tile::Cur => format!("{mark}:cur"),
                Tile::Recent(_) => format!("{mark}:recent:{}", row * cols + k),
                Tile::Ask => format!("{mark}:own"),
            };
            let resp = ui.interact(r, ui.id().with(&tm), Sense::click());
            let on = matches!(tile, Tile::Ready(i) if lit == Some(*i)) || matches!(tile, Tile::Cur);
            let p = ui.painter();
            let bg = if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::BG };
            p.rect(r, theme::RADIUS, bg, Stroke::new(if on { 2.0 } else { 1.0 }, if on { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
            let pic = Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(w - 8.0, TILE_PIC));
            let mut missing = false;
            match tile {
                Tile::Ask => {
                    p.rect_filled(pic, 3.0, theme::SURFACE);
                    icons::paint(p, Rect::from_center_size(pic.center(), vec2(20.0, 20.0)), Icon::ToolFaces, Color32::from_gray(190), set);
                }
                _ => match pics(ui.ctx(), &crate::vfs::normalize(mat)) {
                    Pic::Ready(t) => {
                        // the top of a square texture, as wide as the tile
                        let v = (pic.height() / pic.width()).min(1.0);
                        p.image(t, pic, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, v)), Color32::WHITE);
                    }
                    Pic::Loading => {
                        p.rect_filled(pic, 3.0, theme::SURFACE);
                    }
                    Pic::Missing => {
                        p.rect_filled(pic, 3.0, theme::SURFACE);
                        p.text(pic.center(), egui::Align2::CENTER_CENTER, "?", FontId::proportional(18.0), theme::WARN);
                        missing = true;
                    }
                },
            }
            let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(11.5), if on { theme::TEXT } else { Color32::from_gray(200) });
            job.wrap = egui::text::TextWrapping::truncate_at_width(w - 6.0);
            let g = p.layout_job(job);
            p.galley(egui::pos2(r.center().x - g.size().x / 2.0, r.bottom() - 11.0 - g.size().y / 2.0), g, theme::TEXT);
            theme::mark(ui.ctx(), tm, r);
            let hint = match tile {
                _ if missing => format!("Материал не найден: {mat}\nВ игре, наборах и своих материалах карты его нет — выберите другой"),
                Tile::Ready(_) => tip.to_string(),
                Tile::Cur => format!("Свой: {mat}\nНажмите — выбрать другой в окне материалов"),
                Tile::Recent(_) => format!("Недавний свой: {mat}"),
                Tile::Ask => "Свой материал: любой из окна материалов — игры, наборов или свой".into(),
            };
            if resp.on_hover_text(hint).clicked() {
                match tile {
                    Tile::Ready(i) if lit != Some(*i) => out = Some(Pick::Ready(*i)),
                    Tile::Recent(x) => out = Some(Pick::Own(x.clone())),
                    Tile::Cur | Tile::Ask => {
                        if let Some(a) = ask.take() {
                            super::matrow::ask(mark, a);
                        }
                    }
                    _ => {}
                }
            }
        }
        if row + 1 < rows {
            ui.add_space(prop::GAP);
        }
    }
    out
}

/// One part as the texture block sees it: where its marks start, how its texture lies, the part's own way, its
/// texture size in texels and its mean width.
struct PartView {
    mark: String,
    lay: Lay,
    fit: bool,
    along: bool,
    tex: [f64; 2],
    wide: f64,
}

impl PartView {
    fn eff(&self) -> (bool, bool, [f64; 2]) {
        let along = self.lay.along.unwrap_or(self.along);
        let fit = self.lay.fit.unwrap_or(self.fit) && along;
        (fit, along, road::tile_on_road(self.lay, fit, self.tex, self.wide))
    }

    fn summary(&self) -> String {
        let (fit, along, t) = self.eff();
        // a line put together from pieces: each is translated on its own
        let tr = |s: &str| crate::lang::tr(s).into_owned();
        let dir = tr(if along { "вдоль дороги" } else { "по сетке" });
        let size = tr(&if fit { format!("на ширину × {} м", m(t[0])) } else { format!("{} × {} м", m(t[0]), m(t[1])) });
        let a = road::turn_for(self.lay, fit);
        let turn = if a.abs() > 0.01 { format!(" · {}°", crate::names::num(a, 0)) } else { String::new() };
        format!("{dir} · {size}{turn}")
    }
}

/// «Как лежит текстура» of one part: direction, repeat or stretch over the width, tile size with its
/// proportions kept, turn, shift and «Сбросить». `send` makes the request for what changed, and only that: two
/// changes in one frame both go through.
fn lay_block(ui: &mut Ui, set: &IconSet, actions: &mut Actions, at: (u64, u64, u32), p: &PartView, send: impl Fn(LayReq) -> Action + Clone + Send + 'static) {
    let (fit, along, size) = p.eff();
    let lay = p.lay;
    let mark = p.mark.clone();
    fold(ui, set, &format!("{mark}:lay"), Some(Icon::AlignFace), "Как лежит текстура", &p.summary(), false, true, |ui| {
        prop::row(ui, "Направление", "Вдоль дороги — текстура идёт за поворотами; по сетке карты — лежит ровно, как на полу", |ui| {
            let cells = [prop::Cell::new("вдоль дороги", format!("{mark}:along:1")), prop::Cell::new("по сетке карты", format!("{mark}:along:0"))];
            if let Some(k) = prop::choice(ui, &format!("{mark}:along"), &cells, Some(if along { 0 } else { 1 })) {
                actions.push(send(LayReq { along: Some(json!(k == 0)), ..Default::default() }));
            }
        });
        prop::row(ui, "Как лечь", "Повторять — плитка за плиткой; на всю ширину — одна плитка от края до края (разметка, полосы)", |ui| {
            ui.add_enabled_ui(along, |ui| {
                let cells = [prop::Cell::new("повторять", format!("{mark}:fit:0")), prop::Cell::new("на всю ширину", format!("{mark}:fit:1"))];
                if let Some(k) = prop::choice(ui, &format!("{mark}:fit"), &cells, Some(fit as usize)) {
                    actions.push(send(LayReq { fit: Some(json!(k == 1)), ..Default::default() }));
                }
            });
        });
        ui.label(theme::faint("Плитка текстуры"));
        let lock_id = egui::Id::new(("road_lock", &mark));
        let mut lock = ui.ctx().data(|d| d.get_temp::<bool>(lock_id)).unwrap_or(true);
        {
            let send = send.clone();
            let along_only = fit || !lock;
            number_row(ui, at, "Длина", "Длина одной плитки текстуры вдоль дороги", &format!("{mark}:size_along"), size[0], road::TILE, Kind::Metres, true, move |x| {
                let across = (!along_only).then(|| (size[1] * x / size[0].max(1e-6)).clamp(*road::TILE.start(), *road::TILE.end()));
                send(LayReq { size_along: Some(x), size_across: across, ..Default::default() })
            });
        }
        if fit {
            prop::row(ui, "Ширина", "", |ui| {
                ui.label(theme::faint("одна плитка на всю ширину"));
            });
        } else {
            let send = send.clone();
            number_row(ui, at, "Ширина", "Ширина одной плитки текстуры поперёк дороги", &format!("{mark}:size_across"), size[1], road::TILE, Kind::Metres, true, move |x| {
                let length = lock.then(|| (size[0] * x / size[1].max(1e-6)).clamp(*road::TILE.start(), *road::TILE.end()));
                send(LayReq { size_across: Some(x), size_along: length, ..Default::default() })
            });
            if prop::check(ui, "", "Меняете одну сторону плитки — вторая меняется так же, картинка не вытягивается", &format!("{mark}:lock"), &mut lock, "сохранять пропорции").changed() {
                ui.ctx().data_mut(|d| d.insert_temp(lock_id, lock));
            }
        }
        let turn = road::turn_for(lay, fit);
        // stretched over the width only a quarter turn keeps one tile across: no other angle is offered
        let tip = if fit { "Поворот текстуры на части; растянутая на всю ширину поворачивается только на четверть" } else { "Поворот текстуры на части" };
        prop::row(ui, "Поворот", tip, |ui| {
            let cells: Vec<prop::Cell> = [0, 90, 180, 270].iter().map(|a| prop::Cell::new(format!("{a}°"), format!("{mark}:turn:{a}"))).collect();
            let cur = [0.0, 90.0, 180.0, 270.0].iter().position(|a| (turn - a).abs() < 0.01);
            if let Some(k) = prop::choice(ui, &format!("{mark}:turn"), &cells, cur) {
                actions.push(send(LayReq { turn: Some(k as f64 * 90.0), ..Default::default() }));
            }
            if !fit {
                let send = send.clone();
                number(ui, at, &format!("{mark}:turn_deg"), lay.turn, 0.0..=359.0, Kind::Degrees, false, move |x| send(LayReq { turn: Some(x), ..Default::default() }));
            }
        });
        {
            let send = send.clone();
            number_row(ui, at, "Сдвиг вдоль", "Сдвинуть текстуру вдоль дороги", &format!("{mark}:shift_along"), lay.shift[0], road::SHIFT, Kind::Metres, false, move |x| send(LayReq { shift_along: Some(x), ..Default::default() }));
        }
        {
            let send = send.clone();
            number_row(ui, at, "Сдвиг поперёк", "Сдвинуть текстуру поперёк дороги", &format!("{mark}:shift_across"), lay.shift[1], road::SHIFT, Kind::Metres, false, move |x| send(LayReq { shift_across: Some(x), ..Default::default() }));
        }
        prop::bare(ui, |ui| {
            let b = theme::chip(ui, set, Some(Icon::Reset), "Сбросить", None, false).on_hover_text(crate::cmds::fill("Текстура ляжет как сначала: размер, поворот и сдвиг по умолчанию. {key:edit.undo} — назад"));
            theme::mark(ui.ctx(), format!("{mark}:reset"), b.rect);
            if b.clicked() && lay != Lay::default() {
                actions.push(send(LayReq { reset: Some(true), ..Default::default() }));
            }
        });
    });
}

// ---------------------------------------------------------------------------------------------------------------
// the cross-section

/// One part of the cross-section, left to right: its width, its top over the road's top at its left and right
/// edge, its material (empty: bare ground) and its name.
struct Seg {
    w: f64,
    top: [f64; 2],
    mat: String,
    name: String,
}

fn segments(r: &RoadCard) -> Vec<Seg> {
    let c = r.cfg();
    let mut left: Vec<Seg> = Vec::new();
    let mut right: Vec<Seg> = Vec::new();
    let band_mat = |b: &road::Band| b.mat.clone().unwrap_or_else(|| road::band_default(b.rise).to_string());
    let (mut nl, mut nr) = (0, 0);
    for b in r.bands.iter() {
        let (list, n) = if b.left { (&mut left, &mut nl) } else { (&mut right, &mut nr) };
        *n += 1;
        if b.gap > 0.0 {
            list.push(Seg { w: b.gap, top: [0.0, 0.0], mat: String::new(), name: "отступ".into() });
        }
        list.push(Seg { w: b.width, top: [b.rise; 2], mat: band_mat(b), name: format!("полоса {}", *n) });
    }
    let mut out: Vec<Seg> = left.into_iter().rev().collect();
    let kerb = |kind: usize| road::EDGES[kind].rise > 0.0;
    if let Some(s) = c.side(false) {
        out.push(Seg { w: s.width, top: [s.rise[1], s.rise[0]], mat: c.side_mat(&s).to_string(), name: if kerb(s.kind) { "бордюр" } else { "обочина" }.into() });
    }
    out.push(Seg { w: r.width, top: [0.0, 0.0], mat: c.surface_look().0.to_string(), name: "дорога".into() });
    if let Some(s) = c.side(true) {
        out.push(Seg { w: s.width, top: s.rise, mat: c.side_mat(&s).to_string(), name: if kerb(s.kind) { "бордюр" } else { "обочина" }.into() });
    }
    out.extend(right);
    out
}

/// The road across, as seen driving from its first point: every part in its material with its width under it,
/// heights drawn larger than they are.
fn cross_section(ui: &mut Ui, r: &RoadCard, pics: &mut Pics) {
    let segs = segments(r);
    let total: f64 = segs.iter().map(|s| s.w).sum::<f64>().max(1.0);
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 78.0), Sense::hover());
    theme::mark(ui.ctx(), "road:section", rect);
    let p = ui.painter_at(rect);
    p.rect_filled(rect, theme::RADIUS, theme::BG);
    let lift = r.more.lift;
    let high = segs.iter().flat_map(|s| s.top).fold(0.0, f64::max) + lift;
    let ground = rect.top() + 54.0;
    // heights larger than they are, but the tallest band still fits
    let vs = (34.0 / high.max(1.0)).min(1.6) as f32;
    let sx = ((w - 16.0) as f64 / total) as f32;
    let y_of = |top: f64| ground - ((lift + top).max(0.0) as f32 * vs).max(2.0);
    p.text(rect.left_top() + vec2(8.0, 4.0), egui::Align2::LEFT_TOP, "слева", FontId::proportional(10.5), theme::TEXT_FAINT);
    p.text(rect.right_top() + vec2(-8.0, 4.0), egui::Align2::RIGHT_TOP, "справа", FontId::proportional(10.5), theme::TEXT_FAINT);
    p.rect_filled(Rect::from_min_max(egui::pos2(rect.left() + 4.0, ground), egui::pos2(rect.right() - 4.0, ground + 4.0)), 1.0, Color32::from_rgb(70, 58, 44));
    let mut x = rect.left() + 8.0;
    let mut hover: Option<String> = None;
    for s in &segs {
        let x1 = x + s.w as f32 * sx;
        if !s.mat.is_empty() {
            let (yl, yr) = (y_of(s.top[0]), y_of(s.top[1]));
            let corners = [egui::pos2(x, ground), egui::pos2(x1, ground), egui::pos2(x1, yr), egui::pos2(x, yl)];
            match pics(ui.ctx(), &crate::vfs::normalize(&s.mat)) {
                Pic::Ready(t) => {
                    let mut mesh = egui::Mesh::with_texture(t);
                    let (uw, vh) = (((x1 - x) / 40.0).min(1.0), ((ground - yl.min(yr)) / 40.0).min(1.0));
                    for (k, c) in corners.iter().enumerate() {
                        let uv = egui::pos2(if k == 1 || k == 2 { uw } else { 0.0 }, if k < 2 { vh } else { 0.0 });
                        mesh.vertices.push(egui::epaint::Vertex { pos: *c, uv, color: Color32::WHITE });
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(0, 2, 3);
                    p.add(egui::Shape::mesh(mesh));
                }
                _ => {
                    p.add(egui::Shape::convex_polygon(corners.to_vec(), Color32::from_gray(90), Stroke::NONE));
                }
            }
            p.add(egui::Shape::closed_line(corners.to_vec(), Stroke::new(1.0, Color32::from_black_alpha(160))));
        }
        let label = m(s.w);
        let g = p.layout_no_wrap(label.clone(), FontId::proportional(10.5), theme::TEXT_DIM);
        if g.size().x + 2.0 <= x1 - x {
            p.galley(egui::pos2((x + x1) / 2.0 - g.size().x / 2.0, ground + 7.0), g, theme::TEXT_DIM);
        }
        if resp.hover_pos().is_some_and(|h| h.x >= x && h.x < x1) {
            hover = Some(format!("{}: {} м", s.name, label));
        }
        x = x1;
    }
    if let Some(h) = hover {
        resp.on_hover_text(h);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// the card

pub fn card(ui: &mut Ui, set: &IconSet, actions: &mut Actions, r: &RoadCard, pics: &mut Pics) {
    let rec = r.rec;
    let at = (r.rec, r.epoch, 0);
    let c = r.cfg();
    ui.label(egui::RichText::new("Дорога").strong().size(16.0));
    ui.label(theme::dim(format!(
        "{} · длина {} · ширина {}",
        crate::names::count(r.points, "точка", "точки", "точек"),
        crate::water::metres(r.length),
        crate::water::metres(r.width)
    )));
    // the same table «Лимиты движка» counts every brush against
    let limit = crate::limits::DEFS.iter().find(|d| d.id == "brushes").and_then(|d| d.limit).unwrap_or(65_536) as usize;
    if r.pieces >= crate::shape::heavy_from(limit) {
        let l = ui.label(egui::RichText::new(format!(
            "Эта дорога занимает {} из {} блоков карты ({} %). Меньше поворотов и точек — меньше блоков.",
            r.pieces,
            crate::limits::fmt_n(limit as f64),
            format!("{:.1}", r.pieces as f64 * 100.0 / limit as f64).replace('.', ",")
        )).color(theme::WARN));
        theme::mark(ui.ctx(), "road:heavy", l.rect);
    }
    if r.more.stale {
        let l = ui.label(egui::RichText::new("Дорогу пересобрал редактор старой версии: её размеры краёв, текстуры и отступы полос вернулись к обычным.").color(theme::WARN));
        theme::mark(ui.ctx(), "road:stale", l.rect);
    }
    if !r.more.tight.is_empty() {
        let l = ui.label(egui::RichText::new("Поворот слишком крутой для такой ширины: на внутренней стороне поворота края или полосы сужены. Уменьшите ширину или сделайте поворот плавнее.").color(theme::WARN));
        theme::mark(ui.ctx(), "road:tight", l.rect);
    }
    ui.add_space(6.0);
    cross_section(ui, r, pics);
    ui.add_space(8.0);

    let size_sum = format!("{} м · над землёй {} м", m(r.width), m(r.more.lift));
    fold(ui, set, "size", Some(Icon::Measure), "Размеры", &size_sum, true, false, |ui| {
        number_row(ui, at, "Ширина", "Ширина полотна по всей длине; края и полосы — снаружи", "road:width", r.width, road::WIDTH, Kind::Metres, true, move |w| set_req(rec, ShapeReq { width: Some(w), ..Default::default() }));
        number_row(ui, at, "Над землёй", "Насколько верх дороги выше земли под ней", "road:lift", r.more.lift, road::LIFT_RANGE, Kind::Metres, false, move |x| set_req(rec, ShapeReq { lift: Some(x), ..Default::default() }));
        let mut auto = r.more.ease.is_none();
        let tip = "Земля по бокам дороги плавно сходит к склону. Само — по сетке земли; своё — на сколько метров в стороны";
        if prop::check(ui, "Спуск земли", tip, "road:ease_auto", &mut auto, "само").changed() {
            actions.push(set_req(rec, ShapeReq { ease: Some(if auto { 0.0 } else { 256.0 }), ..Default::default() }));
        }
        if let Some(e) = r.more.ease {
            number_row(ui, at, "", tip, "road:ease", e, road::EASE, Kind::Metres, false, move |x| set_req(rec, ShapeReq { ease: Some(x), ..Default::default() }));
        }
    });

    let (smat, sfit, salong) = c.surface_look();
    let ready: Vec<(&str, &str)> = road::SURFACES.iter().map(|s| (s.name, s.mat)).collect();
    let cur_name = road::SURFACES.iter().find(|s| s.mat.eq_ignore_ascii_case(smat)).map_or_else(|| super::matrow::short(smat), |s| s.name.to_string());
    fold(ui, set, "surface", Some(Icon::RoadPoints), "Покрытие", &cur_name, true, false, |ui| {
        let tip = crate::cmds::fill("Материал полотна дороги. Бордюр и края своего материала не меняются; обочина без своего материала подбирается к полотну: у гравийной дороги она из грунта. {key:edit.undo} — назад");
        let own = r.mats.get("road").map_or("", String::as_str);
        let cur = if own.is_empty() { smat } else { own };
        match tiles(ui, set, pics, "road:mat", &ready, cur, &tip, move |n| set_req(rec, ShapeReq { part: Some("road".into()), material: Some(n), ..Default::default() })) {
            Some(Pick::Ready(k)) => actions.push(set_req(rec, ShapeReq { mat: Some(k), ..Default::default() })),
            Some(Pick::Own(n)) => actions.push(set_req(rec, ShapeReq { part: Some("road".into()), material: Some(n), ..Default::default() })),
            None => {}
        }
        ui.add_space(6.0);
        let view = PartView { mark: "road:surface".into(), lay: r.more.lay("road"), fit: sfit, along: salong, tex: r.tex_of(smat), wide: r.width };
        lay_block(ui, set, actions, at, &view, move |l| set_req(rec, ShapeReq { part: Some("road".into()), lay: Some(l), ..Default::default() }));
    });

    let edge_sum = {
        let word = |s: Option<road::SideOf>| s.map_or("нет", |s| if road::EDGES[s.kind].rise > 0.0 { "бордюр" } else { "обочина" });
        if c.same() { format!("{} с обеих сторон", word(c.side(false))) } else { format!("слева {}, справа {}", word(c.side(false)), word(c.side(true))) }
    };
    fold(ui, set, "edges", Some(Icon::BuildFound), "Края", &edge_sum, true, false, |ui| {
        let mut same = c.same();
        if prop::check(ui, "Стороны", "Выключите, чтобы слева и справа были разные края: например, бордюр с одной стороны и обочина с другой", "road:same", &mut same, "одинаково с обеих сторон").changed() {
            actions.push(set_req(rec, ShapeReq { same: Some(same), ..Default::default() }));
        }
        if c.same() {
            side_block(ui, set, actions, r, pics, false, "both");
        } else {
            prop::section(ui, "Слева");
            side_block(ui, set, actions, r, pics, false, "left");
            prop::section(ui, "Справа");
            side_block(ui, set, actions, r, pics, true, "right");
        }
    });

    let band_sum = if r.bands.is_empty() { "нет".to_string() } else { crate::names::count(r.bands.len(), "полоса", "полосы", "полос") };
    fold(ui, set, "bands", Some(Icon::EdgeStrip), "Полосы вдоль края", &band_sum, true, false, |ui| band_rows(ui, set, actions, r, pics));

    fold(ui, set, "points", Some(Icon::ShapePoints), "Точки", &crate::names::count(r.points, "точка", "точки", "точек"), true, false, |ui| {
        prop::note(ui, "Тащите точки — дорога и земля под ней пересоберутся; {mouse:left} по линии — новая точка. {key:edit.undo} — назад.");
        prop::buttons(ui, |ui| {
            let b = theme::chip(ui, set, Some(Icon::ShapePoints), "Править точки", None, false).on_hover_text("Вид сверху на всю дорогу: точки можно тащить");
            theme::mark(ui.ctx(), "road:points", b.rect);
            if b.clicked() {
                actions.push(Action::Shape(ShapeReq { op: "look".into(), ..Default::default() }));
            }
        });
    });

    ui.add_space(4.0);
    let del = theme::chip(ui, set, Some(Icon::Delete), "Удалить дорогу", None, false).on_hover_text(crate::cmds::fill("Дорога уходит, выровненная земля остаётся; {key:edit.undo} — назад"));
    theme::mark(ui.ctx(), "road:delete", del.rect);
    if del.clicked() {
        actions.push(Action::Shape(ShapeReq { op: "delete".into(), ..Default::default() }));
    }
}

/// One side's kerb or shoulder: kind, sizes, material and texture. `side` is what the requests name: `both`
/// while the sides are alike.
fn side_block(ui: &mut Ui, set: &IconSet, actions: &mut Actions, r: &RoadCard, pics: &mut Pics, right: bool, side: &'static str) {
    let rec = r.rec;
    let at = (r.rec, r.epoch, 0);
    let c = r.cfg();
    let s = c.side(right);
    let kind = s.as_ref().map_or(0, |s| s.kind);
    let km = if right { "road:edge_r" } else { "road:edge" };
    let side_q = move |q: ShapeReq| set_req(rec, ShapeReq { side: Some(side.into()), ..q });
    prop::row(ui, "Вид", "Что идёт по краю дороги", |ui| {
        let cells: Vec<prop::Cell> = road::EDGES.iter().enumerate().map(|(k, e)| prop::Cell::new(e.name, format!("{km}:{k}")).tip(e.hint)).collect();
        if let Some(k) = prop::choice(ui, km, &cells, Some(kind)) {
            if k != kind {
                actions.push(side_q(ShapeReq { edge: Some(k), ..Default::default() }));
            }
        }
    });
    let Some(s) = s else { return };
    let kerb = road::EDGES[s.kind].rise > 0.0;
    number_row(ui, at, "Ширина", if kerb { "Ширина бордюра" } else { "Ширина обочины" }, &format!("{km}:width"), s.width, road::RIM_WIDTH, Kind::Metres, false, move |x| side_q(ShapeReq { edge_width: Some(x), ..Default::default() }));
    if kerb {
        number_row(ui, at, "Высота", "Насколько бордюр выше дороги", &format!("{km}:height"), s.rise[0], road::KERB_RISE, Kind::Metres, false, move |x| side_q(ShapeReq { edge_height: Some(x), ..Default::default() }));
    } else {
        number_row(ui, at, "Спуск к краю", "Насколько внешний край обочины ниже дороги: 0 — ровно", &format!("{km}:height"), s.rise[0] - s.rise[1], road::SHOULDER_DROP, Kind::Metres, false, move |x| side_q(ShapeReq { edge_height: Some(x), ..Default::default() }));
    }
    let part = s.part;
    let default = road::edge_default(r.mat, s.kind);
    let cur = c.side_mat(&s);
    let words = if kerb { "бордюра" } else { "обочины" };
    let tip = crate::cmds::fill(&format!("Материал {words}; полотно не меняется. {{key:edit.undo}} — назад"));
    let mat_q = move |name: String| set_req(rec, ShapeReq { part: Some(part.into()), material: Some(name), ..Default::default() });
    prop::row(ui, "Материал", "", |ui| {
        match tiles(ui, set, pics, &format!("{km}_mat"), &road::EDGE_MATS, cur, &tip, mat_q) {
            Some(Pick::Ready(k)) => {
                let x = road::EDGE_MATS[k].1;
                // the ready one the road would take anyway leaves no own material behind
                actions.push(mat_q(if x == default { String::new() } else { x.to_string() }));
            }
            Some(Pick::Own(n)) => actions.push(mat_q(n)),
            None => {}
        }
    });
    let view = PartView { mark: km.to_string(), lay: s.lay, fit: false, along: s.mat.is_some(), tex: r.tex_of(cur), wide: s.width };
    lay_block(ui, set, actions, at, &view, move |l| set_req(rec, ShapeReq { part: Some(part.into()), lay: Some(l), ..Default::default() }));
}

/// «Полосы вдоль края»: every band with its side, sizes, material and texture, and the buttons that add one.
fn band_rows(ui: &mut Ui, set: &IconSet, actions: &mut Actions, r: &RoadCard, pics: &mut Pics) {
    let rec = r.rec;
    for (k, b) in r.bands.iter().enumerate() {
        let mark = format!("road:band:{k}");
        // a value held for a band stays with that band when one before it goes
        let at = (r.rec, r.epoch, b.id);
        let id = b.id;
        // the band's head: its name and side, and the button that takes it away
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        ui.painter().text(egui::pos2(row.left(), row.center().y), egui::Align2::LEFT_CENTER, format!("Полоса {} · {}", k + 1, if b.left { "слева" } else { "справа" }), FontId::proportional(13.0), theme::TEXT);
        let del_r = Rect::from_center_size(egui::pos2(row.right() - 12.0, row.center().y), vec2(22.0, 22.0));
        let del = ui.interact(del_r, ui.id().with((&mark, "del")), Sense::click());
        if del.hovered() {
            ui.painter().rect_filled(del_r, 4.0, theme::SURFACE_HI);
        }
        icons::paint(ui.painter(), del_r.shrink(4.0), Icon::Close, if del.hovered() { theme::TEXT } else { theme::TEXT_DIM }, set);
        theme::mark(ui.ctx(), format!("{mark}:del"), del_r);
        if del.on_hover_text(crate::cmds::fill("Убрать эту полосу; {key:edit.undo} вернёт")).clicked() {
            actions.push(Action::Shape(ShapeReq { op: "band_del".into(), rec: Some(rec), band_id: Some(id), ..Default::default() }));
        }
        prop::row(ui, "Сторона", "Сторона по ходу дороги от первой точки к последней", |ui| {
            let cells = [prop::Cell::new("слева", format!("{mark}:side:l")), prop::Cell::new("справа", format!("{mark}:side:r"))];
            if let Some(i) = prop::choice(ui, &format!("{mark}:side"), &cells, Some(if b.left { 0 } else { 1 })) {
                if (i == 0) != b.left {
                    actions.push(band_req(rec, id, ShapeReq { left: Some(i == 0), ..Default::default() }));
                }
            }
        });
        number_row(ui, at, "Ширина", "Ширина полосы", &format!("{mark}:width"), b.width, road::BAND_WIDTH, Kind::Metres, false, move |x| band_req(rec, id, ShapeReq { width: Some(x), ..Default::default() }));
        number_row(ui, at, "Отступ", "Полоса голой земли между полосой и тем, что перед ней", &format!("{mark}:gap"), b.gap, road::BAND_GAP, Kind::Metres, false, move |x| band_req(rec, id, ShapeReq { gap: Some(x), ..Default::default() }));
        number_row(ui, at, "Выше дороги", "Насколько верх полосы выше полотна дороги: 0 — вровень, 0,15 м — как бордюр, 0,8 м — ограждение по колено", &format!("{mark}:rise"), b.rise, road::BAND_RISE, Kind::Metres, false, move |x| band_req(rec, id, ShapeReq { rise: Some(x), ..Default::default() }));
        let default = road::band_default(b.rise);
        let cur = b.mat.clone().unwrap_or_else(|| default.to_string());
        let tip = crate::cmds::fill("Материал этой полосы; дорога не меняется. {key:edit.undo} — назад");
        let mat_q = move |n: String| band_req(rec, id, ShapeReq { material: Some(n), ..Default::default() });
        prop::row(ui, "Материал", "", |ui| match tiles(ui, set, pics, &format!("{mark}:mat"), &road::EDGE_MATS, &cur, &tip, mat_q) {
            Some(Pick::Ready(i)) => {
                let x = road::EDGE_MATS[i].1;
                actions.push(mat_q(if x == default { String::new() } else { x.to_string() }));
            }
            Some(Pick::Own(n)) => actions.push(mat_q(n)),
            None => {}
        });
        let view = PartView { mark: mark.clone(), lay: b.lay, fit: false, along: b.mat.is_some(), tex: r.tex_of(&cur), wide: b.width };
        lay_block(ui, set, actions, at, &view, move |l| band_req(rec, id, ShapeReq { lay: Some(l), ..Default::default() }));
        ui.add_space(4.0);
    }
    if r.bands.len() < road::BANDS_MAX {
        prop::buttons(ui, |ui| {
            for (left, name) in [(true, "+ слева"), (false, "+ справа")] {
                let b = theme::chip(ui, set, Some(Icon::EdgeStrip), name, None, false).on_hover_text("Полоса вдоль края дороги снаружи от бордюра или обочины: тротуар, ограждение, вторая полоса. Идёт за точками дороги");
                theme::mark(ui.ctx(), format!("road:band_add:{}", if left { "l" } else { "r" }), b.rect);
                if b.clicked() {
                    actions.push(Action::Shape(ShapeReq { op: "band_add".into(), rec: Some(rec), left: Some(left), ..Default::default() }));
                }
            }
        });
    } else {
        prop::note(ui, format!("Больше {} полос не бывает", road::BANDS_MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road whose record holds every value at or past the ends of what the card offers.
    fn extreme() -> RoadCard {
        let lay = Lay { size: [4096.0, 4.0], turn: 359.0, shift: [2048.0, -2048.0], fit: None, along: Some(true) };
        let mut more = road::More { lift: 48.0, ease: Some(1024.0), right: Some(1), ..Default::default() };
        more.rim = [road::Rim { width: Some(400.0), height: Some(90.0) }, road::Rim { width: Some(4.0), height: Some(1.0) }];
        more.set_lay("road", lay);
        more.set_lay("edge", lay);
        let bands = vec![road::Band { id: 5, gap: 512.0, lay, ..road::Band::new(true, 512.0, 96.0) }, road::Band { id: 9, ..road::Band::new(false, 8.0, -1.0) }];
        RoadCard { rec: 42, points: 3, length: 5000.0, width: 1024.0, mat: 0, edge: 2, mats: Default::default(), pieces: 10, bands, more, tex: Default::default(), epoch: 1 }
    }

    #[test]
    fn opening_the_card_changes_nothing() {
        let ctx = egui::Context::default();
        theme::setup(&ctx);
        let set = IconSet::default();
        let mut actions = Actions::new(std::time::Duration::ZERO);
        let r = extreme();
        // the texture blocks open too
        for k in ["road:surface", "road:edge", "road:edge_r", "road:band:0", "road:band:1"] {
            super::super::form::turn(&ctx, &format!("road:{k}:lay"));
        }
        for scale in [1.0, 1.25] {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(430.0, 3000.0) / scale);
            for _ in 0..3 {
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut pics = |_: &egui::Context, _: &str| Pic::Loading;
                        card(ui, &set, &mut actions, &r, &mut pics);
                    });
                    flush(ctx, &mut actions, Some((r.rec, r.epoch)));
                })
                .textures_delta
                .clear();
            }
        }
        assert!(actions.queued().is_empty(), "{:?}", actions.queued());
        assert!(!busy());
    }
}
