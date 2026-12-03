//! The «Новая карта» card: name, size, ground and time of day as big tiles, then «Создать». A size of one's own
//! and a ground of one's own (any material, from the editor's material window shown inside the card).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
use super::UiState;
use crate::actions::{Action, Actions};
use crate::app::Session;
use crate::app::newmap::{self, CUSTOM, GROUNDS, GroundPreset, HEAVY_TILES, MAX_SIDE, MIN_SIDE, NewMapReq, SIZES, TIMES};
use crate::build::UNITS_PER_M;
use crate::faces::{FaceUi, FaceView};
use crate::icons::{self, Icon, IconSet};
use crate::vfs::Vfs;

/// Index of «Свой размер» after the presets, and of «Свой…» after the ready grounds.
const OWN_SIZE: usize = SIZES.len();
const OWN_GROUND: usize = GROUNDS.len();

pub struct NewMapUi {
    name: String,
    size: usize,
    /// «Свой размер», metres as typed; the map gets them rounded to whole ground squares.
    width_m: f64,
    length_m: f64,
    ground: usize,
    /// The ground of one's own, once picked.
    material: Option<String>,
    time: usize,
    /// The ground from a heightmap picture, laid on right after the map opens.
    image: bool,
    focus: bool,
    /// The material window is shown in the card instead of the tiles.
    picking: bool,
    /// Why the last material picked cannot be the ground.
    refused: Option<&'static str>,
    browser: FaceUi,
}

impl Default for NewMapUi {
    fn default() -> Self {
        Self {
            name: "Новая карта".into(),
            size: 0,
            width_m: 120.0,
            length_m: 80.0,
            ground: 0,
            material: None,
            time: 1,
            image: false,
            focus: true,
            picking: false,
            refused: None,
            browser: bare_browser(FaceUi::default()),
        }
    }
}

/// The material window with no map behind it, its search cleared.
fn bare_browser(mut f: FaceUi) -> FaceUi {
    f.bare = true;
    f.query.clear();
    f
}

impl NewMapUi {
    fn req(&self) -> NewMapReq {
        let (size, width, length) = if self.size == OWN_SIZE {
            (CUSTOM.to_string(), Some(self.width_m * UNITS_PER_M), Some(self.length_m * UNITS_PER_M))
        } else {
            (SIZES[self.size].key.to_string(), None, None)
        };
        let (ground, material) = if self.ground == OWN_GROUND { (CUSTOM.to_string(), self.material.clone()) } else { (GROUNDS[self.ground].key.to_string(), None) };
        NewMapReq {
            name: self.name.clone(),
            size: Some(size),
            width,
            length,
            ground: Some(ground),
            material,
            time: Some(TIMES[self.time].key.into()),
            relief: Some(if self.image { "image" } else { "flat" }.into()),
            ..Default::default()
        }
    }
}

// ------------------------------------------------------------------------------------------ content

enum Game {
    Reading,
    Ready(Arc<Vfs>),
    Failed(String),
}

/// The game's content for the card, read once in the background on the first opening.
static GAME: Mutex<Option<Game>> = Mutex::new(None);

fn game() -> Option<Arc<Vfs>> {
    let mut g = GAME.lock().unwrap_or_else(|e| e.into_inner());
    match &*g {
        Some(Game::Ready(v)) => Some(v.clone()),
        Some(_) => None,
        None => {
            *g = Some(Game::Reading);
            crate::bg::spawn(|| {
                let r = newmap::content_vfs();
                if let Err(e) = &r {
                    crate::wlog!("новая карта: материалы игры не прочитаны: {e}");
                }
                *GAME.lock().unwrap_or_else(|e| e.into_inner()) = Some(match r {
                    Ok(v) => Game::Ready(Arc::new(v)),
                    Err(e) => Game::Failed(e),
                });
            });
            None
        }
    }
}

fn game_failed() -> Option<String> {
    match &*GAME.lock().unwrap_or_else(|e| e.into_inner()) {
        Some(Game::Failed(e)) => Some(e.clone()),
        _ => None,
    }
}

/// Pictures of the ground tiles: the texture a ready ground shows, or an own material's base, read in the background.
/// One set for every ground row (the new map card, the ground card, «Положить землю»): the textures are the game's.
#[derive(Default)]
struct Pics {
    /// The content the reader reads from: a map's content adds its project's own materials.
    from: Option<Arc<Vfs>>,
    tx: Option<mpsc::Sender<String>>,
    rx: Option<Mutex<mpsc::Receiver<(String, Option<(u32, u32, Vec<u8>)>)>>>,
    got: HashMap<String, Option<egui::TextureHandle>>,
}

static PICS: Mutex<Option<Pics>> = Mutex::new(None);

/// The texture a ready ground shows: its own blend's ground, else the blend's second texture at alpha 255 and
/// the first at 0.
fn shown_texture(vfs: &Vfs, g: &GroundPreset) -> Option<String> {
    if let Some(own) = &g.own {
        return Some(crate::material::vtf_path(own.ground));
    }
    let d = crate::material::resolve(vfs, g.material);
    if g.alpha > 127.0 { d.base2.or(d.base) } else { d.base }
}

/// `g:<key>` for a ready ground, `m:<material>` for any other.
fn texture_of(vfs: &Vfs, key: &str) -> Option<String> {
    match key.split_once(':') {
        Some(("g", k)) => GROUNDS.iter().find(|g| g.key == k).and_then(|g| shown_texture(vfs, g)),
        Some(("m", m)) => crate::material::resolve(vfs, m).base,
        _ => None,
    }
}

impl Pics {
    fn get(&mut self, ctx: &egui::Context, vfs: &Arc<Vfs>, key: String) -> Option<egui::TextureId> {
        if self.from.as_ref().is_none_or(|f| !Arc::ptr_eq(f, vfs)) {
            // another content: the ready grounds look the same in any, an own material may not be in it
            self.got.retain(|k, t| k.starts_with("g:") && t.is_some());
            self.from = Some(vfs.clone());
            let (tx, rx) = mpsc::channel::<String>();
            let (btx, brx) = mpsc::channel();
            let vfs = vfs.clone();
            crate::bg::spawn(move || {
                while let Ok(key) = rx.recv() {
                    let img = texture_of(&vfs, &key).and_then(|p| vfs.read(&p)).and_then(|b| crate::texture::load_small_rgba(&b, 96)).map(|(w, h, px, _)| (w, h, px));
                    if btx.send((key, img)).is_err() {
                        break;
                    }
                }
            });
            self.tx = Some(tx);
            self.rx = Some(Mutex::new(brx));
        }
        if let Some(rx) = &self.rx {
            let got: Vec<_> = rx.lock().map(|r| r.try_iter().collect()).unwrap_or_default();
            for (key, img) in got {
                let t = img.map(|(w, h, px)| ctx.load_texture(format!("ground_pic_{key}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR));
                self.got.insert(key, t);
            }
        }
        match self.got.get(&key) {
            Some(t) => t.as_ref().map(|t| t.id()),
            None => {
                if let Some(tx) = &self.tx {
                    let _ = tx.send(key.clone());
                }
                // asked once: a missing texture stays a colour
                self.got.insert(key, None);
                None
            }
        }
    }
}

fn pic(ctx: &egui::Context, vfs: Option<&Arc<Vfs>>, key: String) -> Option<egui::TextureId> {
    let vfs = vfs?;
    PICS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Pics::default).get(ctx, vfs, key)
}

/// A tile of the ground row was clicked: a ready ground (index into GROUNDS) or «Свой…».
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GroundClick {
    Ready(usize),
    Own,
}

/// Tiles narrower than this go to a second row.
const MIN_TILE: f32 = 60.0;

/// The «Земля» row: the ready grounds as picture tiles (the game's texture, a colour without the game) and «Свой…».
/// `on`: the lit tile, `GROUNDS.len()` for the own one; `own`: the own material, shown on its tile. Marks are
/// `<mark>:<key>` and `<mark>:custom`. In a narrow panel the tiles wrap into rows of equal count.
pub fn ground_row(ui: &mut egui::Ui, mark: &str, w: f32, tile_h: f32, swatch_h: f32, tight: bool, on: Option<usize>, own: Option<&str>, vfs: Option<&Arc<Vfs>>) -> (Option<GroundClick>, Option<egui::Response>) {
    let gap = 8.0;
    let n = GROUNDS.len() + 1;
    let fit = (((w + gap) / (MIN_TILE + gap)).floor() as usize).clamp(1, n);
    let rows = n.div_ceil(fit);
    let cols = n.div_ceil(rows);
    let tw = (w - gap * (cols - 1) as f32) / cols as f32;
    let label_y = if tight { 12.0 } else { 16.0 };
    let mut out = None;
    let mut own_resp = None;
    let ctx = ui.ctx().clone();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, gap);
        for row in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for k in row * cols..((row + 1) * cols).min(n) {
                    let lit = on == Some(k);
                    if let Some(g) = GROUNDS.get(k) {
                        let tex = pic(&ctx, vfs, format!("g:{}", g.key));
                        let (clicked, _) = tile(ui, egui::vec2(tw, tile_h), lit, format!("{mark}:{}", g.key), |p, r, on| {
                            let sw = egui::Rect::from_min_size(r.min + egui::vec2(8.0, 8.0), egui::vec2(r.width() - 16.0, swatch_h));
                            picture(p, sw, tex, g.rgb);
                            p.text(egui::pos2(r.center().x, r.bottom() - label_y), egui::Align2::CENTER_CENTER, g.label, egui::FontId::proportional(14.5), if on { ACCENT } else { TEXT });
                        });
                        if clicked {
                            out = Some(GroundClick::Ready(k));
                        }
                    } else {
                        let tex = own.and_then(|m| pic(&ctx, vfs, format!("m:{m}")));
                        let name = own.map(crate::ui::matrow::short);
                        let (clicked, resp) = tile(ui, egui::vec2(tw, tile_h), lit, format!("{mark}:{CUSTOM}"), |p, r, on| {
                            let sw = egui::Rect::from_min_size(r.min + egui::vec2(8.0, 8.0), egui::vec2(r.width() - 16.0, swatch_h));
                            if name.is_some() {
                                picture(p, sw, tex, [90, 90, 90]);
                            } else {
                                p.rect_stroke(sw, 5, egui::Stroke::new(1.0, TEXT_FAINT), egui::StrokeKind::Inside);
                                let c = sw.center();
                                let a = (swatch_h * 0.28).min(9.0);
                                p.line_segment([c - egui::vec2(a, 0.0), c + egui::vec2(a, 0.0)], egui::Stroke::new(2.0, TEXT_DIM));
                                p.line_segment([c - egui::vec2(0.0, a), c + egui::vec2(0.0, a)], egui::Stroke::new(2.0, TEXT_DIM));
                            }
                            let f = egui::FontId::proportional(if name.is_some() { 12.5 } else { 14.5 });
                            let t = fit_line(p, name.as_deref().unwrap_or("Свой…"), f.clone(), r.width() - 8.0);
                            p.text(egui::pos2(r.center().x, r.bottom() - label_y), egui::Align2::CENTER_CENTER, t, f, if on { ACCENT } else { TEXT });
                        });
                        if clicked {
                            out = Some(GroundClick::Own);
                        }
                        own_resp = Some(resp);
                    }
                }
            });
        }
    });
    (out, own_resp)
}

// ------------------------------------------------------------------------------------------ drawing

/// A tile that is one choice of a row; true when clicked.
fn tile(ui: &mut egui::Ui, size: egui::Vec2, on: bool, mark: String, paint: impl FnOnce(&egui::Painter, egui::Rect, bool)) -> (bool, egui::Response) {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    theme::mark(ui.ctx(), mark, rect);
    let hov = resp.hovered();
    let p = ui.painter();
    let fill = if on { ACCENT_BG } else if hov { SURFACE_HI } else { SURFACE };
    let stroke = if on { egui::Stroke::new(2.0, ACCENT) } else { egui::Stroke::new(1.0, theme::LINE) };
    p.rect(rect, 8, fill, stroke, egui::StrokeKind::Inside);
    paint(p, rect, on);
    (resp.clicked(), resp)
}

fn row_title(ui: &mut egui::Ui, t: &str, tight: bool) {
    ui.add_space(if tight { 4.0 } else { 10.0 });
    ui.label(egui::RichText::new(t).size(15.0).color(TEXT_DIM));
    ui.add_space(4.0);
}

/// One line of text cut with «…» to `width`.
fn fit_line(p: &egui::Painter, text: &str, font: egui::FontId, width: f32) -> String {
    let wide = |s: &str| p.layout_no_wrap(s.to_string(), font.clone(), TEXT).size().x;
    if wide(text) <= width {
        return text.to_string();
    }
    let mut s: Vec<char> = text.chars().collect();
    while !s.is_empty() && wide(&format!("{}…", s.iter().collect::<String>())) > width {
        s.pop();
    }
    format!("{}…", s.iter().collect::<String>())
}

fn size_icon(k: usize) -> Icon {
    match k {
        0 => Icon::MapSmall,
        1 => Icon::MapMedium,
        2 => Icon::MapLarge,
        _ => Icon::MapCustom,
    }
}

fn picture(p: &egui::Painter, r: egui::Rect, tex: Option<egui::TextureId>, rgb: [u8; 3]) {
    match tex {
        Some(t) => {
            p.image(t, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        None => {
            p.rect_filled(r, 5, egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
        }
    }
}

/// The card's own widths in points; a narrow window gets a narrower card.
fn card_width(ctx: &egui::Context) -> f32 {
    (ctx.viewport_rect().width() - 80.0).clamp(480.0, 680.0)
}

fn card(ui: &mut egui::Ui, st: &mut NewMapUi, s: &Session, set: &IconSet, actions: &mut Actions) -> bool {
    let mut close = false;
    let w = card_width(ui.ctx());
    let screen_h = ui.ctx().viewport_rect().height();
    // a short window (or a large interface scale) gets lower tiles, so the card never runs off the screen
    let tight = screen_h < 720.0;
    let (size_h, ground_h, swatch_h, time_h) = if tight { (56.0, 60.0, 24.0, 40.0) } else { (106.0, 88.0, 44.0, 60.0) };
    ui.set_width(w);
    ui.label(egui::RichText::new("Новая карта").size(24.0).color(TEXT));
    if !tight {
        ui.label(theme::dim("Земля, небо, солнце и место появления игрока будут готовы сразу. Остальное — потом, кистями."));
    }
    let vfs = game();
    let spec = newmap::Spec::of(&NewMapReq { material: Some("x".into()), ..st.req() });
    let (tiles, sides) = spec.as_ref().map(|s| (s.tiles(), (s.width, s.length))).unwrap_or((0, (0.0, 0.0)));
    let mut num_focus = false;

    // everything above the buttons scrolls when the window is too short for it, so «Создать» stays in reach
    let body_h = (screen_h - if tight { 150.0 } else { 190.0 }).max(160.0);
    egui::ScrollArea::vertical().id_salt("newmap_body").max_height(body_h).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(w);
        row_title(ui, "Название", tight);
        let r = ui.add(egui::TextEdit::singleline(&mut st.name).font(egui::FontId::proportional(18.0)).desired_width(w).margin(egui::vec2(10.0, 8.0)));
        theme::mark(ui.ctx(), "newmap:name", r.rect);
        if st.focus {
            r.request_focus();
            st.focus = false;
        }
        let dir = newmap::maps_dir();
        let target = newmap::target(&dir, &st.name);
        let folder = target.parent().map(|d| d.display().to_string()).unwrap_or_default();
        let n = folder.chars().count();
        let folder = if n > 56 { format!("…{}", folder.chars().skip(n - 55).collect::<String>()) } else { folder };
        let file = target.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        ui.add(egui::Label::new(theme::faint(format!("Файл {file} в папке {folder}"))).truncate()).on_hover_text(target.display().to_string());

        row_title(ui, "Размер", tight);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let n = SIZES.len() + 1;
            let tw = (w - 10.0 * (n - 1) as f32) / n as f32;
            for k in 0..n {
                let on = st.size == k;
                let dims_of = |a: f64, b: f64| format!("{} × {}", newmap::metres(a).trim_end_matches(" м"), newmap::metres(b));
                let (label, dims, about) = match SIZES.get(k) {
                    Some(sz) => (sz.label, dims_of(sz.side, sz.side), sz.about),
                    None => ("Свой размер", if on { dims_of(sides.0, sides.1) } else { "ширина × длина".into() }, "сколько нужно"),
                };
                let key = SIZES.get(k).map_or(CUSTOM, |s| s.key);
                let (clicked, resp) = tile(ui, egui::vec2(tw, size_h), on, format!("newmap:size:{key}"), |p, r, on| {
                    let col = if on { ACCENT } else { TEXT };
                    let f_label = egui::FontId::proportional(if tight { 15.0 } else { 16.5 });
                    let f_small = egui::FontId::proportional(12.0);
                    if tight {
                        // picture on the left, name and size beside it
                        let ic = size_h - 26.0;
                        let ir = egui::Rect::from_min_size(egui::pos2(r.left() + 8.0, r.center().y - ic / 2.0), egui::vec2(ic, ic));
                        icons::paint(p, ir, size_icon(k), if on { ACCENT } else { TEXT_DIM }, set);
                        let x = ir.right() + 8.0;
                        let room = r.right() - x - 6.0;
                        p.text(egui::pos2(x, r.top() + 9.0), egui::Align2::LEFT_TOP, fit_line(p, label, f_label.clone(), room), f_label, col);
                        p.text(egui::pos2(x, r.top() + 31.0), egui::Align2::LEFT_TOP, fit_line(p, &dims, f_small.clone(), room), f_small, TEXT_DIM);
                    } else {
                        // picture on top, then name, size and what fits on such a map, all centred
                        let ic = 36.0;
                        let ir = egui::Rect::from_center_size(egui::pos2(r.center().x, r.top() + 8.0 + ic / 2.0), egui::vec2(ic, ic));
                        icons::paint(p, ir, size_icon(k), if on { ACCENT } else { TEXT_DIM }, set);
                        let room = r.width() - 12.0;
                        let x = r.center().x;
                        p.text(egui::pos2(x, r.top() + 49.0), egui::Align2::CENTER_TOP, fit_line(p, label, f_label.clone(), room), f_label, col);
                        p.text(egui::pos2(x, r.top() + 70.0), egui::Align2::CENTER_TOP, fit_line(p, &dims, f_small.clone(), room), f_small.clone(), TEXT_DIM);
                        p.text(egui::pos2(x, r.top() + 86.0), egui::Align2::CENTER_TOP, fit_line(p, about, f_small.clone(), room), f_small, TEXT_FAINT);
                    }
                });
                resp.on_hover_text(match SIZES.get(k) {
                    Some(sz) => format!("{} — {}: {dims}", sz.label, sz.about),
                    None => "Ширина и длина свои, в метрах; земля кладётся квадратами по 9,75 м".into(),
                });
                if clicked {
                    st.size = k;
                }
            }
        });
        if st.size == OWN_SIZE {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let (lo, hi) = (MIN_SIDE / UNITS_PER_M, MAX_SIDE / UNITS_PER_M);
                for (label, mark, v) in [("Ширина", "newmap:width", &mut st.width_m), ("Длина", "newmap:length", &mut st.length_m)] {
                    ui.label(egui::RichText::new(label).size(14.0).color(TEXT));
                    let r = ui.add(egui::DragValue::new(v).range(lo.ceil()..=hi.floor()).speed(1.0).max_decimals(1).suffix(" м").update_while_editing(false));
                    theme::mark(ui.ctx(), mark, r.rect);
                    num_focus |= r.has_focus() || r.lost_focus();
                    ui.add_space(8.0);
                }
                ui.label(theme::faint(format!("будет {} × {}", newmap::metres(sides.0).trim_end_matches(" м"), newmap::metres(sides.1))))
                    .on_hover_text(format!("Земля кладётся квадратами по 9,75 м, поэтому размер округляется до целых квадратов. Самое малое — {}, самое большое — {}: дальше предел движка.", newmap::metres(MIN_SIDE), newmap::metres(MAX_SIDE)));
            });
        }
        if tiles > HEAVY_TILES {
            let r = ui.add(egui::Label::new(egui::RichText::new(format!(
                "Тяжёлая карта: {tiles} {} земли — больше, чем у «Большой» ({HEAVY_TILES}). Открываться, собираться и освещаться она будет заметно дольше.",
                newmap::tiles_word(tiles)
            )).size(13.0).color(theme::WARN)).wrap());
            theme::mark(ui.ctx(), "newmap:heavy", r.rect);
        }

        row_title(ui, "Земля", tight);
        let (clicked, own) = ground_row(ui, "newmap:ground", w, ground_h, swatch_h, tight, Some(st.ground), st.material.as_deref(), vfs.as_ref());
        if let Some(resp) = own {
            resp.on_hover_text(match &st.material {
                Some(m) => format!("{m}\nНажмите — выбрать другой материал"),
                None => "Свой материал земли: любой из окна материалов — игры или наборов".into(),
            });
        }
        match clicked {
            Some(GroundClick::Ready(k)) => st.ground = k,
            Some(GroundClick::Own) => st.picking = true,
            None => {}
        }

        row_title(ui, "Рельеф", tight);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let tw = (w - 10.0) / 2.0;
            let rh = if tight { 40.0 } else { 52.0 };
            for (on_image, key, label, about) in [(false, "flat", "Ровная земля", "лепить потом кистью"), (true, "image", "Из картинки высот…", "горы по серой картинке")] {
                let (clicked, _) = tile(ui, egui::vec2(tw, rh), st.image == on_image, format!("newmap:relief:{key}"), |p, r, on| {
                    p.text(egui::pos2(r.left() + 16.0, r.center().y - if tight { 0.0 } else { 8.0 }), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(17.0), if on { ACCENT } else { TEXT });
                    if !tight {
                        p.text(egui::pos2(r.left() + 16.0, r.center().y + 12.0), egui::Align2::LEFT_CENTER, about, egui::FontId::proportional(12.5), TEXT_DIM);
                    }
                });
                if clicked {
                    st.image = on_image;
                }
            }
        });

        row_title(ui, "Время суток", tight);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let tw = (w - 20.0) / 3.0;
            for (k, t) in TIMES.iter().enumerate() {
                let on = st.time == k;
                let (clicked, _) = tile(ui, egui::vec2(tw, time_h), on, format!("newmap:time:{}", t.key), |p, r, on| {
                    let band = egui::Rect::from_min_size(r.min + egui::vec2(10.0, 10.0), egui::vec2(44.0, r.height() - 20.0));
                    let c = egui::Color32::from_rgb(t.rgb[0], t.rgb[1], t.rgb[2]);
                    p.rect_filled(band, 5, c);
                    p.text(egui::pos2(band.right() + 14.0, r.center().y), egui::Align2::LEFT_CENTER, t.label, egui::FontId::proportional(18.0), if on { ACCENT } else { TEXT });
                });
                if clicked {
                    st.time = k;
                }
            }
        });
    });

    if let Some(e) = &s.new_map_error {
        ui.add_space(8.0);
        ui.colored_label(theme::ERROR, egui::RichText::new(e).size(14.0));
    }
    ui.add_space(if tight { 8.0 } else { 14.0 });
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && !num_focus;
    ui.horizontal(|ui| {
        let create = ui.add(egui::Button::new(egui::RichText::new("Создать").size(18.0).color(egui::Color32::from_rgb(30, 24, 16))).fill(ACCENT).min_size(egui::vec2(200.0, 46.0)));
        theme::mark(ui.ctx(), "newmap:create", create.rect);
        if create.clicked() || enter {
            actions.push(Action::NewMap(st.req()));
        }
        let cancel = ui.add(egui::Button::new(egui::RichText::new("Отмена").size(16.0)).min_size(egui::vec2(120.0, 46.0)));
        theme::mark(ui.ctx(), "newmap:cancel", cancel.rect);
        if cancel.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        let r = ui.label(egui::RichText::new(format!("{tiles} {} земли", newmap::tiles_word(tiles))).size(12.5).color(if tiles > HEAVY_TILES { theme::WARN } else { TEXT_FAINT }));
        theme::mark(ui.ctx(), "newmap:tiles", r.rect);
    });
    close
}

/// The material window inside the card: the same search, sources and pictures as everywhere in the editor.
fn picker(ui: &mut egui::Ui, st: &mut NewMapUi, actions: &mut Actions) {
    let w = card_width(ui.ctx());
    let screen_h = ui.ctx().viewport_rect().height();
    ui.set_width(w);
    ui.label(egui::RichText::new("Своя земля").size(22.0).color(TEXT));
    ui.label(theme::dim(crate::cmds::fill("Нажмите {mouse:left} по картинке — этим материалом будет покрыта вся земля.")));
    ui.add_space(6.0);
    let grid_h = (screen_h - 190.0).clamp(160.0, 520.0);
    match game() {
        Some(vfs) => {
            let mut pick = None;
            ui.allocate_ui_with_layout(egui::vec2(w, grid_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_size(egui::vec2(w, grid_h));
                ui.set_max_height(grid_h);
                pick = crate::faces::browser_body(ui, &FaceView::default(), &mut st.browser, actions, &vfs);
            });
            if let Some(m) = pick {
                match newmap::ground_refusal(&m) {
                    Some(why) => st.refused = Some(why),
                    None => {
                        st.material = Some(m);
                        st.ground = OWN_GROUND;
                        st.picking = false;
                        st.refused = None;
                    }
                }
            }
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, grid_h), egui::Sense::hover());
            let text = match game_failed() {
                Some(e) => format!("Материалы не прочитаны: {e}"),
                None => "Читаю материалы игры…".into(),
            };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(15.0), TEXT_DIM);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    if let Some(why) = st.refused {
        ui.colored_label(theme::ERROR, why);
    }
    ui.add_space(8.0);
    let back = ui.add(egui::Button::new(egui::RichText::new("Назад").size(16.0)).min_size(egui::vec2(120.0, 40.0)));
    theme::mark(ui.ctx(), "newmap:pick:back", back.rect);
    if back.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        st.picking = false;
    }
}

pub fn system(mut contexts: EguiContexts, mut s: ResMut<Session>, mut actions: ResMut<Actions>, u: Res<UiState>, mut st: Local<NewMapUi>) -> Result {
    if !s.new_map {
        if !st.focus {
            let browser = std::mem::take(&mut st.browser);
            *st = NewMapUi { browser: bare_browser(browser), ..NewMapUi::default() };
        }
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut close = false;
    let st = &mut *st;
    egui::Modal::new(egui::Id::new("new_map")).frame(egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).inner_margin(22).corner_radius(12)).show(&ctx, |ui| {
        if st.picking {
            picker(ui, st, &mut actions);
        } else {
            close = card(ui, st, &s, &u.icons, &mut actions);
        }
    });
    if close {
        s.new_map = false;
        s.new_map_error = None;
    }
    Ok(())
}
