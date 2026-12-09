//! The start screen (recent maps, open, the Widows Field working copy), the File menu, «О программе»,
//! the unsaved-changes question and the drop target. Whatever is chosen goes out as an `app` action.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, BG, PANEL, TEXT, TEXT_DIM, TEXT_FAINT};
use super::UiState;
use crate::actions::{Action, Actions};
use crate::app::{self, AppReq, DialogKind, MapMode, Session, recent, time};
use crate::cmds::{self, Cmd};
use crate::icons::{self, Icon, IconSet};
use crate::settings::Settings;
use crate::{AppPaths, Loaded, Loader};

const LOGO: &[u8] = include_bytes!("../../assets/app/rusty_hammer.png");
const LOGO_SMALL: &[u8] = include_bytes!("../../assets/app/rusty_hammer_small.png");
const FONT_LICENSE: &str = include_str!("../../assets/FiraSans-License.txt");
const MONO_LICENSE: &str = include_str!("../../assets/fonts/Hack-License.txt");
const THIRD_PARTY: &str = include_str!("../../assets/app/THIRD_PARTY.txt");

#[derive(Default)]
pub struct StartUi {
    thumbs: HashMap<PathBuf, (std::time::SystemTime, Option<egui::TextureHandle>)>,
    backdrop: Option<(PathBuf, std::time::SystemTime, egui::TextureHandle)>,
    /// The recent card chosen with the arrows (0 is the big one).
    sel: usize,
    /// The card under the mouse last frame: moving onto another card chooses it.
    hover: Option<usize>,
    /// The arrows moved the choice: the list scrolls to it once. The mouse chooses without scrolling,
    /// or a card taller than the visible strip would be pulled up and down under the pointer.
    follow: bool,
}

/// The emblem as a texture of exactly the drawn pixel size: egui has no mipmaps, and a 256 px
/// picture sampled down to 56 px by plain linear filtering comes out grainy.
/// `small` is the simplified drawing without the plate, for sizes under ~40 px.
pub fn emblem(ctx: &egui::Context, small: bool, points: f32) -> egui::TextureId {
    let px = ((points * ctx.pixels_per_point()).round() as usize).clamp(8, 512);
    let id = egui::Id::new(("app_emblem", small, px));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t.id();
    }
    let img = icons::load_png(if small { LOGO_SMALL } else { LOGO })
        .map(|i| shrink(&i, px))
        .unwrap_or_else(|_| egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT]));
    let t = ctx.load_texture(format!("app_emblem_{small}_{px}"), img, egui::TextureOptions::LINEAR);
    let tid = t.id();
    ctx.data_mut(|d| d.insert_temp(id, t));
    tid
}

/// Area average down to `w`×`h`, premultiplied channels as floats.
fn area_down(src: &egui::ColorImage, w: usize, h: usize) -> Vec<[f32; 4]> {
    let [sw, sh] = src.size;
    let (sx, sy) = (sw as f32 / w as f32, sh as f32 / h as f32);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1) = (y as f32 * sy, (y + 1) as f32 * sy);
        for x in 0..w {
            let (x0, x1) = (x as f32 * sx, (x + 1) as f32 * sx);
            let mut acc = [0f32; 4];
            let mut wsum = 0f32;
            for yy in y0.floor() as usize..(y1.ceil() as usize).min(sh) {
                let wy = (y1.min(yy as f32 + 1.0) - y0.max(yy as f32)).max(0.0);
                for xx in x0.floor() as usize..(x1.ceil() as usize).min(sw) {
                    let wgt = wy * (x1.min(xx as f32 + 1.0) - x0.max(xx as f32)).max(0.0);
                    let c = src.pixels[yy * sw + xx];
                    acc[0] += c.r() as f32 * wgt;
                    acc[1] += c.g() as f32 * wgt;
                    acc[2] += c.b() as f32 * wgt;
                    acc[3] += c.a() as f32 * wgt;
                    wsum += wgt;
                }
            }
            out.push(acc.map(|c| c / wsum.max(1e-6)));
        }
    }
    out
}

/// Square downscale of the emblem; Color32 is premultiplied, so edges stay clean.
fn shrink(src: &egui::ColorImage, n: usize) -> egui::ColorImage {
    let [w, h] = src.size;
    if n >= w || n >= h {
        return src.clone();
    }
    let out = area_down(src, n, n);
    // a box average leaves thin details (the gear's rim) dull at icon sizes: a light unsharp mask
    let k = if n <= 48 { 0.7 } else { 0.0 };
    let at = |x: usize, y: usize| out[y.min(n - 1) * n + x.min(n - 1)];
    let px = (0..n * n)
        .map(|i| {
            let (x, y) = (i % n, i / n);
            let mut blur = [0f32; 4];
            for (dx, dy) in [(1, 1), (1, 0), (0, 1), (2, 1), (1, 2)] {
                let c = at((x + dx).saturating_sub(1), (y + dy).saturating_sub(1));
                for j in 0..4 {
                    blur[j] += c[j] / 5.0;
                }
            }
            let c = out[i];
            let s = |j: usize| (c[j] + k * (c[j] - blur[j])).clamp(0.0, 255.0);
            let a = s(3);
            let v = |j: usize| s(j).min(a).round() as u8;
            egui::Color32::from_rgba_premultiplied(v(0), v(1), v(2), a.round() as u8)
        })
        .collect();
    egui::ColorImage::new([n, n], px)
}

fn wf_available(paths: &AppPaths) -> bool {
    paths.0.edits_py.is_file() || paths.0.edit_vmf().is_file()
}

/// Picture of the last view of a recent map, with its pixel size.
fn thumb(ctx: &egui::Context, st: &mut StartUi, e: &recent::Entry) -> Option<(egui::TextureId, egui::Vec2)> {
    let f = e.thumb();
    let mt = std::fs::metadata(&f).and_then(|m| m.modified()).ok()?;
    if let Some((t, h)) = st.thumbs.get(&f) {
        if *t == mt {
            return h.as_ref().map(|h| (h.id(), h.size_vec2()));
        }
    }
    let h = std::fs::read(&f).ok().and_then(|b| icons::load_png(&b).ok()).map(|img| ctx.load_texture(format!("thumb_{}", f.display()), img, egui::TextureOptions::LINEAR));
    let r = h.as_ref().map(|h| (h.id(), h.size_vec2()));
    st.thumbs.insert(f, (mt, h));
    r
}

/// The most recent map's last view, shrunk to a few dozen pixels and softened: stretched over the
/// window by linear filtering it reads as a blurred photo behind the start screen.
fn backdrop(ctx: &egui::Context, st: &mut StartUi, e: &recent::Entry) -> Option<egui::TextureId> {
    let f = e.thumb();
    let mt = std::fs::metadata(&f).and_then(|m| m.modified()).ok()?;
    if let Some((p, t, h)) = &st.backdrop {
        if *p == f && *t == mt {
            return Some(h.id());
        }
    }
    let src = std::fs::read(&f).ok().and_then(|b| icons::load_png(&b).ok())?;
    let (w, h) = (40usize, 23usize);
    let mut px = area_down(&src, w, h);
    for _ in 0..2 {
        let prev = px.clone();
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0f32; 4];
                let mut n = 0.0;
                for (dx, dy) in [(0i32, 0i32), (-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h {
                        let c = prev[yy as usize * w + xx as usize];
                        for j in 0..4 {
                            acc[j] += c[j];
                        }
                        n += 1.0;
                    }
                }
                px[y * w + x] = acc.map(|c| c / n);
            }
        }
    }
    let img = egui::ColorImage::new([w, h], px.iter().map(|c| egui::Color32::from_rgba_premultiplied(c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8)).collect());
    let t = ctx.load_texture("start_backdrop", img, egui::TextureOptions::LINEAR);
    let id = t.id();
    st.backdrop = Some((f, mt, t));
    Some(id)
}

/// UV rectangle that fills `rect` with an image of `size` without stretching it (the rest is cropped).
fn cover_uv(size: egui::Vec2, rect: egui::Rect) -> egui::Rect {
    let (a, r) = (size.x / size.y.max(1.0), rect.width() / rect.height().max(1.0));
    if a > r {
        let u = r / a;
        egui::Rect::from_min_max(egui::pos2(0.5 - u / 2.0, 0.0), egui::pos2(0.5 + u / 2.0, 1.0))
    } else {
        let v = a / r;
        egui::Rect::from_min_max(egui::pos2(0.0, 0.5 - v / 2.0), egui::pos2(1.0, 0.5 + v / 2.0))
    }
}

/// A rectangle filled with a vertical (or horizontal) blend of two colours.
fn gradient(p: &egui::Painter, r: egui::Rect, a: egui::Color32, b: egui::Color32, vertical: bool) {
    let mut m = egui::Mesh::default();
    let (c0, c1, c2, c3) = if vertical { (a, a, b, b) } else { (a, b, b, a) };
    m.colored_vertex(r.left_top(), c0);
    m.colored_vertex(r.right_top(), c1);
    m.colored_vertex(r.right_bottom(), c2);
    m.colored_vertex(r.left_bottom(), c3);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(m));
}

/// A soft round glow: `c` at the centre fading to nothing at `radius`.
fn glow(p: &egui::Painter, center: egui::Pos2, radius: f32, c: egui::Color32) {
    let mut m = egui::Mesh::default();
    m.colored_vertex(center, c);
    let n = 48;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.colored_vertex(center + radius * egui::vec2(a.cos(), a.sin()), egui::Color32::TRANSPARENT);
        if i > 0 {
            m.add_triangle(0, i as u32, i as u32 + 1);
        }
    }
    p.add(egui::Shape::mesh(m));
}

/// One line of text cut to `max_w` with «…» at the end.
fn fit(p: &egui::Painter, text: &str, size: f32, color: egui::Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), egui::FontId::proportional(size), color);
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// A long folder keeps its end: «…\maps\widows_field\edit».
fn fit_path(p: &egui::Painter, text: &str, size: f32, color: egui::Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(size);
    let g = p.layout_no_wrap(text.to_string(), font.clone(), color);
    if g.size().x <= max_w {
        return g;
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi) / 2;
        let t: String = std::iter::once('…').chain(chars[mid..].iter().copied()).collect();
        if p.layout_no_wrap(t, font.clone(), color).size().x <= max_w { hi = mid } else { lo = mid + 1 }
    }
    p.layout_no_wrap(std::iter::once('…').chain(chars[lo.min(chars.len())..].iter().copied()).collect(), font, color)
}

fn folder_of(p: &Path) -> String {
    p.parent().map(|d| d.display().to_string().replace('/', "\\")).unwrap_or_default()
}

fn counts_line(e: &recent::Entry) -> String {
    let mut parts = Vec::new();
    if e.points > 0 {
        parts.push(format!("{} {}", time::count(e.points), time::plural(e.points, "объект", "объекта", "объектов")));
    }
    if e.brushes > 0 {
        parts.push(format!("{} {}", time::count(e.brushes), time::plural(e.brushes, "блок", "блока", "блоков")));
    }
    if e.bytes > 0 {
        parts.push(time::size(e.bytes));
    }
    parts.join(" · ")
}

fn mode_text(code: &str) -> &'static str {
    if code == "working_copy" { "рабочая копия генератора" } else { "обычная карта" }
}

const CARD_R: u8 = 10;
const DARK_TEXT: egui::Color32 = egui::Color32::from_rgb(30, 24, 16);
const ACCENT_HI: egui::Color32 = egui::Color32::from_rgb(242, 196, 116);
/// The gear orange of the emblem, used only for glow and small marks.
const EMBER: egui::Color32 = egui::Color32::from_rgb(236, 120, 30);

/// A painted button; `primary` is the filled accent one. Returns the response for marks and clicks.
fn action_button(ui: &mut egui::Ui, set: &IconSet, rect: egui::Rect, icon: Icon, title: &str, sub: &str, keys: &str, primary: bool, mark: &str) -> egui::Response {
    let resp = ui.interact(rect, egui::Id::new(("start_btn", mark)), egui::Sense::click());
    theme::mark(ui.ctx(), mark, rect);
    let hov = resp.hovered();
    let p = ui.painter();
    let (bg, stroke, fg, sub_c) = if primary {
        (if hov { ACCENT_HI } else { ACCENT }, egui::Stroke::NONE, DARK_TEXT, egui::Color32::from_rgb(76, 58, 30))
    } else {
        (
            if hov { egui::Color32::from_rgba_unmultiplied(56, 52, 46, 235) } else { egui::Color32::from_rgba_unmultiplied(34, 34, 36, 220) },
            egui::Stroke::new(1.0, if hov { egui::Color32::from_rgb(150, 116, 64) } else { egui::Color32::from_rgb(66, 62, 56) }),
            TEXT,
            TEXT_DIM,
        )
    };
    p.rect(rect, 8, bg, stroke, egui::StrokeKind::Inside);
    let compact = sub.is_empty() && keys.is_empty();
    let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + if compact { 18.0 } else { 28.0 }, rect.center().y), egui::vec2(22.0, 22.0));
    icons::paint(p, ir, icon, fg, set);
    let x = rect.left() + if compact { 35.0 } else { 54.0 };
    let tw = rect.right() - x - if keys.is_empty() { 14.0 } else { 70.0 };
    if compact {
        let mut label = p.layout(title.into(), egui::FontId::proportional(14.0), fg, tw);
        if label.size().y > rect.height() - 4.0 {
            label = fit(p, title, 14.0, fg, tw);
        }
        p.galley(egui::pos2(x, rect.center().y - label.size().y / 2.0), label, fg);
    } else if rect.height() < 46.0 {
        // no room for the second line: the title alone
        let label = fit(p, title, 15.5, fg, tw);
        p.galley(egui::pos2(x, rect.center().y - label.size().y / 2.0), label, fg);
    } else {
        p.galley(egui::pos2(x, rect.center().y - 20.0), fit(p, title, 16.5, fg, tw), fg);
        p.galley(egui::pos2(x, rect.center().y + 2.0), fit(p, sub, 12.5, sub_c, tw), sub_c);
    }
    if !keys.is_empty() {
        p.text(egui::pos2(rect.right() - 14.0, rect.center().y), egui::Align2::RIGHT_CENTER, keys, egui::FontId::proportional(12.0), sub_c);
    }
    resp
}

/// What a recent card asks for.
#[derive(Default)]
struct CardOut {
    open: bool,
    remove: bool,
    reveal: bool,
    hovered: bool,
}

/// A recent map as a picture card. `big` is the most recent one: the picture fills the card and the
/// text lies over its lower part. Other cards have the text under the picture.
fn recent_card(ui: &mut egui::Ui, st: &mut StartUi, set: &IconSet, e: &recent::Entry, rect: egui::Rect, k: usize, big: bool, selected: bool) -> CardOut {
    let exists = e.path.exists();
    let resp = ui.interact(rect, egui::Id::new(("recent_card", k)), egui::Sense::click());
    // a card half under the fold of the grid is marked by the part that shows
    theme::mark(ui.ctx(), format!("recent:{k}"), rect.intersect(ui.clip_rect()));
    let hov = resp.hovered();
    let pic = if big { rect } else { egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), (rect.width() * 9.0 / 16.0).round())) };
    let p = ui.painter().clone();
    let lit = (hov || selected) && exists;
    // shadow, then the card
    p.rect_filled(rect.translate(egui::vec2(0.0, 6.0)).expand(2.0), CARD_R + 2, egui::Color32::from_black_alpha(if lit { 110 } else { 70 }));
    p.rect_filled(rect, CARD_R, egui::Color32::from_rgba_unmultiplied(30, 31, 34, 245));
    let tint = if !exists { egui::Color32::from_gray(80) } else if lit { egui::Color32::WHITE } else { egui::Color32::from_gray(215) };
    let radius = if big { egui::CornerRadius::same(CARD_R) } else { egui::CornerRadius { nw: CARD_R, ne: CARD_R, sw: 0, se: 0 } };
    match thumb(ui.ctx(), st, e) {
        Some((t, size)) => {
            p.add(egui::epaint::RectShape::filled(pic, radius, tint).with_texture(t, cover_uv(size, pic)));
        }
        None => {
            p.rect_filled(pic, radius, PANEL);
            gradient(&p, pic, egui::Color32::from_rgba_unmultiplied(236, 120, 30, 18), egui::Color32::TRANSPARENT, true);
            let s = if big { 64.0 } else { 40.0 };
            icons::paint(&p, egui::Rect::from_center_size(pic.center(), egui::vec2(s, s)), Icon::FileOpen, TEXT_FAINT, set);
        }
    }
    let pad = if big { 24.0 } else { 14.0 };
    let tw = rect.width() - pad * 2.0;
    if big {
        let shade = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - (rect.height() * 0.55).max(150.0)), rect.max);
        gradient(&p, shade, egui::Color32::TRANSPARENT, egui::Color32::from_black_alpha(225), true);
        let y = rect.bottom() - pad;
        let info = if exists { format!("{} · {}", time::when(time::from_unix(e.opened)), counts_line(e)) } else { "файл не найден".into() };
        let ic = if exists { egui::Color32::from_gray(200) } else { theme::ERROR };
        let ig = fit(&p, &info, 14.0, ic, tw - 190.0);
        p.galley(egui::pos2(rect.left() + pad, y - ig.size().y), ig, ic);
        let fg = fit_path(&p, &folder_of(&e.path), 12.5, egui::Color32::from_gray(150), tw - 190.0);
        let fy = y - 18.0 - fg.size().y - 6.0;
        p.galley(egui::pos2(rect.left() + pad, fy), fg, TEXT_DIM);
        let ng = fit(&p, &e.name(), 30.0, egui::Color32::WHITE, tw - 190.0);
        p.galley(egui::pos2(rect.left() + pad, fy - ng.size().y - 4.0), ng, TEXT);
        if exists {
            // the obvious next step: continue where you left off
            let go = egui::Rect::from_min_size(egui::pos2(rect.right() - pad - 170.0, y - 40.0), egui::vec2(170.0, 40.0));
            p.rect_filled(go, 20, if lit { ACCENT_HI } else { ACCENT });
            p.text(go.center(), egui::Align2::CENTER_CENTER, "Продолжить · Enter", egui::FontId::proportional(15.0), DARK_TEXT);
        }
    } else {
        let x = rect.left() + pad;
        let y = pic.bottom() + 10.0;
        let nc = if exists { TEXT } else { TEXT_DIM };
        p.galley(egui::pos2(x, y), fit(&p, &e.name(), 15.5, nc, tw), nc);
        p.galley(egui::pos2(x, y + 22.0), fit_path(&p, &folder_of(&e.path), 11.5, TEXT_FAINT, tw), TEXT_FAINT);
        let when = if exists { time::when(time::from_unix(e.opened)) } else { "файл не найден".into() };
        let wc = if exists { TEXT_DIM } else { theme::ERROR };
        let wg = fit(&p, &when, 12.0, wc, tw * 0.45);
        let ww = wg.size().x;
        p.galley(egui::pos2(x, y + 40.0), wg, wc);
        let cg = fit(&p, &counts_line(e), 12.0, TEXT_DIM, tw - ww - 12.0);
        p.galley(egui::pos2(rect.right() - pad - cg.size().x, y + 40.0), cg, TEXT_DIM);
    }
    if e.mode == "working_copy" {
        let g = p.layout_no_wrap("рабочая копия".into(), egui::FontId::proportional(12.0), ACCENT);
        let chip = egui::Rect::from_min_size(pic.left_top() + egui::vec2(pad * 0.7, pad * 0.7), g.size() + egui::vec2(20.0, 8.0));
        p.rect_filled(chip, 12, egui::Color32::from_black_alpha(185));
        p.circle_filled(egui::pos2(chip.left() + 9.0, chip.center().y), 3.0, EMBER);
        p.galley(egui::pos2(chip.left() + 15.0, chip.top() + 4.0), g, ACCENT);
    }
    let edge = if selected && exists {
        egui::Stroke::new(2.0, ACCENT)
    } else if lit {
        egui::Stroke::new(1.5, egui::Color32::from_rgb(170, 130, 70))
    } else {
        egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14))
    };
    p.rect_stroke(rect, CARD_R, edge, egui::StrokeKind::Outside);
    let resp = resp.on_hover_text(format!("{}\n{}", e.path.display(), mode_text(&e.mode)));
    let mut out = CardOut { open: resp.clicked() && exists, hovered: hov, ..Default::default() };
    resp.context_menu(|ui| {
        ui.set_min_width(200.0);
        let b = ui.add_enabled(exists, egui::Button::new("Открыть"));
        theme::mark(ui.ctx(), format!("recent_menu:{k}:open"), b.rect);
        if b.clicked() {
            out.open = true;
            ui.close();
        }
        let b = ui.add_enabled(e.path.parent().is_some_and(|d| d.exists()), egui::Button::new("Показать в папке"));
        theme::mark(ui.ctx(), format!("recent_menu:{k}:reveal"), b.rect);
        if b.clicked() {
            out.reveal = true;
            ui.close();
        }
        ui.separator();
        let b = ui.button("Убрать из списка");
        theme::mark(ui.ctx(), format!("recent_menu:{k}:remove"), b.rect);
        if b.clicked() {
            out.remove = true;
            ui.close();
        }
    });
    out
}

/// Explorer with the file selected.
fn reveal(path: &Path) {
    let p = path.display().to_string().replace('/', "\\");
    crate::wlog!("показать в папке: {p}");
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(format!("/select,{p}")).spawn();
}

/// While a map opens: what it is, the stage and how far, over the dimmed start screen.
fn loading_panel(ui: &mut egui::Ui, st: &mut StartUi, loader: &Loader, s: &Session, area: egui::Rect) {
    let p = loader.prog.lock().unwrap().clone();
    let path = s.opening.clone().or_else(|| (!loader.map.is_empty()).then(|| PathBuf::from(&loader.map)));
    let name = path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "карту".into());
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, "start_loading".into()));
    painter.rect_filled(area, 0, egui::Color32::from_black_alpha(175));
    let w = (area.width() * 0.42).clamp(420.0, 720.0);
    let entry = path.as_ref().and_then(|p| s.recent.iter().find(|e| &e.path == p)).cloned();
    let pic_h = if entry.is_some() { w * 9.0 / 16.0 } else { 0.0 };
    let card = egui::Rect::from_center_size(area.center(), egui::vec2(w, pic_h + 132.0));
    painter.rect_filled(card.translate(egui::vec2(0.0, 8.0)).expand(4.0), CARD_R + 4, egui::Color32::from_black_alpha(120));
    painter.rect_filled(card, CARD_R, egui::Color32::from_rgb(30, 31, 34));
    if let Some(e) = &entry {
        if let Some((t, size)) = thumb(ui.ctx(), st, e) {
            let pic = egui::Rect::from_min_size(card.min, egui::vec2(w, pic_h));
            painter.add(egui::epaint::RectShape::filled(pic, egui::CornerRadius { nw: CARD_R, ne: CARD_R, sw: 0, se: 0 }, egui::Color32::from_gray(170)).with_texture(t, cover_uv(size, pic)));
        }
    }
    let x = card.left() + 24.0;
    let mut y = card.top() + pic_h + 22.0;
    painter.galley(egui::pos2(x, y), fit(&painter, &format!("Открываю {name}"), 20.0, TEXT, w - 48.0), TEXT);
    y += 38.0;
    let counted = p.total > 1;
    let frac = if counted { (p.done as f32 / p.total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let bar = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w - 48.0, 6.0));
    painter.rect_filled(bar, 3, egui::Color32::from_rgb(52, 50, 46));
    if counted {
        painter.rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * frac, 6.0)), 3, ACCENT);
    } else {
        // no count for this stage: a strip that runs back and forth, so the window is visibly alive
        let t = ui.ctx().input(|i| i.time) as f32;
        let k = (t * 0.8).fract();
        let k = if k < 0.5 { k * 2.0 } else { 2.0 - k * 2.0 };
        let sw = bar.width() * 0.25;
        painter.rect_filled(egui::Rect::from_min_size(egui::pos2(bar.left() + (bar.width() - sw) * k, bar.top()), egui::vec2(sw, 6.0)), 3, ACCENT);
    }
    y += 18.0;
    let stage = if p.stage.is_empty() { "Подготовка".to_string() } else { p.stage.clone() };
    let line = if counted { format!("{stage} — {} из {}", time::count(p.done), time::count(p.total)) } else { stage };
    painter.galley(egui::pos2(x, y), fit(&painter, &line, 14.0, TEXT_DIM, w - 130.0), TEXT_DIM);
    painter.text(egui::pos2(card.right() - 24.0, y), egui::Align2::RIGHT_TOP, format!("{:.0} с", loader.started.elapsed().as_secs_f32()), egui::FontId::proportional(14.0), TEXT_FAINT);
    if let Some(prev) = p.lines.iter().rev().find(|l| **l != p.stage && !l.starts_with("Готово")) {
        painter.galley(egui::pos2(x, y + 24.0), fit(&painter, &format!("готово: {prev}"), 12.0, TEXT_FAINT, w - 48.0), TEXT_FAINT);
    }
    ui.ctx().request_repaint();
}

fn error_banner(ui: &mut egui::Ui, set: &IconSet, msg: &str) -> bool {
    let mut close = false;
    egui::Frame::new().fill(egui::Color32::from_rgb(58, 32, 30)).stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(120, 60, 54))).corner_radius(8).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - 28.0);
                ui.label(egui::RichText::new("Карта не открылась").strong().color(theme::ERROR));
                ui.label(egui::RichText::new(msg).color(TEXT));
            });
            if theme::icon_button_sized(ui, set, Icon::Close, "Скрыть", false, true, 20.0).clicked() {
                close = true;
            }
        });
    });
    close
}

/// The empty state: three steps and the two ways in.
fn first_steps(ui: &mut egui::Ui, area: egui::Rect) {
    let w = area.width().min(760.0);
    let steps = [
        ("Откройте карту", "Рабочую копию Вдовьего поля или любой файл .vmf — кнопкой слева, {key:file.open} или перетащите файл в окно."),
        ("Осмотритесь", "Зажмите {mouse:right} и ведите мышь — взгляд повернётся; не отпуская, W A S D — лететь, {mouse:wheel} — скорость. {mouse:left} по вещи — выбрать её, стрелки на ней двигают её."),
        ("Сохраните", "{key:file.save}. Прежняя версия файла уходит в копии карты, её можно вернуть из меню «Файл»."),
    ];
    let h = 96.0 * steps.len() as f32 + 150.0;
    let top = area.top() + ((area.height() - h) * 0.35).max(0.0);
    let p = ui.painter().clone();
    // a small window shows as much as fits, whole pieces only, and nothing below `area`
    let bottom = area.bottom();
    let head = fit(&p, "С чего начать", 26.0, TEXT, w);
    let hr = egui::Rect::from_min_size(egui::pos2(area.left(), top), head.size());
    p.galley(hr.min, head, TEXT);
    theme::mark(ui.ctx(), "start:first:head", hr);
    let sub = p.layout("Здесь будут ваши карты — с картинкой того места, где вы остановились.".into(), egui::FontId::proportional(14.0), TEXT_DIM, w);
    let sr = egui::Rect::from_min_size(egui::pos2(area.left(), top + 38.0), sub.size());
    if sr.bottom() > bottom {
        return;
    }
    theme::mark(ui.ctx(), "start:first:sub", sr);
    p.galley(sr.min, sub, TEXT_DIM);
    let mut y = (top + 84.0).max(sr.bottom() + 16.0);
    for (n, (title, text)) in steps.iter().enumerate() {
        let tg = fit(&p, title, 17.0, TEXT, w - 62.0);
        let g = p.layout(crate::cmds::fill(text), egui::FontId::proportional(13.5), TEXT_DIM, w - 62.0);
        let tall = (26.0 + g.size().y).max(44.0);
        if y + tall > bottom {
            return;
        }
        let c = egui::pos2(area.left() + 22.0, y + 22.0);
        p.circle_filled(c, 22.0, egui::Color32::from_rgba_unmultiplied(236, 120, 30, 34));
        p.circle_stroke(c, 22.0, egui::Stroke::new(1.5, ACCENT));
        p.text(c, egui::Align2::CENTER_CENTER, (n + 1).to_string(), egui::FontId::proportional(19.0), ACCENT);
        let t = egui::Rect::from_min_size(egui::pos2(area.left() + 62.0, y + 2.0), tg.size());
        p.galley(t.min, tg, TEXT);
        let body = egui::Rect::from_min_size(egui::pos2(area.left() + 62.0, y + 26.0), g.size());
        p.galley(body.min, g, TEXT_DIM);
        theme::mark(ui.ctx(), format!("start:first:step{n}"), t.union(body).union(egui::Rect::from_center_size(c, egui::vec2(44.0, 44.0))));
        y += (tall + 14.0).max(96.0);
    }
    let hint = p.layout("Начните с кнопки слева — выделенная подходит для первого раза.".into(), egui::FontId::proportional(13.0), TEXT_FAINT, w);
    let hint_r = egui::Rect::from_min_size(egui::pos2(area.left(), y + 4.0), hint.size());
    let r = egui::Rect::from_min_size(egui::pos2(area.left(), hint_r.bottom() + 10.0), egui::vec2(320.0f32.min(w), 28.0));
    if r.bottom() > bottom {
        return;
    }
    p.galley(hint_r.min, hint, TEXT_FAINT);
    theme::mark(ui.ctx(), "start:first:hint", hint_r);
    let b = ui.put(r, egui::Button::new("Или пройдите «Обучение» — дом по шагам").truncate());
    theme::mark(ui.ctx(), "start:first:lessons", b.rect);
    if b.clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("wf_open_lessons"), true));
    }
}

/// The whole window while no map is open.
fn screen(ctx: &egui::Context, u: &mut UiState, st: &mut StartUi, s: &mut Session, actions: &mut Actions, loader: &Loader, loaded: &Loaded, settings: &Settings, paths: &AppPaths) {
    let full = ctx.viewport_rect();
    let mut root = egui::Ui::new(ctx.clone(), "start_root".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(full));
    let set = &u.icons;
    let loading = !loaded.done && s.opening.is_some() || (!loaded.done && !loader.map.is_empty());
    let wf = wf_available(paths);
    let busy = loading || s.about || s.confirm.is_some() || s.dialog_open() || s.new_map;
    let ui = &mut root;
    let p = ui.painter().clone();

    // background: the last place you worked on, blurred and darkened; without one a warm glow
    p.rect_filled(full, 0, BG);
    match s.recent.first().and_then(|e| backdrop(ctx, st, e)) {
        Some(t) => {
            p.image(t, full, cover_uv(egui::vec2(40.0, 23.0), full), egui::Color32::from_gray(120));
            gradient(&p, full, egui::Color32::from_rgba_unmultiplied(18, 18, 20, 245), egui::Color32::from_rgba_unmultiplied(18, 18, 20, 150), false);
            gradient(&p, egui::Rect::from_min_max(egui::pos2(full.left(), full.center().y), full.max), egui::Color32::TRANSPARENT, egui::Color32::from_rgba_unmultiplied(14, 14, 16, 200), true);
        }
        None => {
            glow(&p, full.left_top() + egui::vec2(full.width() * 0.16, full.height() * 0.3), full.width() * 0.45, egui::Color32::from_rgba_unmultiplied(236, 120, 30, 16));
            glow(&p, full.right_bottom() - egui::vec2(full.width() * 0.2, full.height() * 0.15), full.width() * 0.5, egui::Color32::from_rgba_unmultiplied(110, 60, 120, 12));
        }
    }

    let m = (full.width() * 0.035).clamp(28.0, 88.0);
    // the corner line's distance from the bottom edge: a small window keeps room under it for the check strip
    let foot = (m * 0.55).max(22.0) + 8.0;
    let line = super::nogame::start_line(ui, full, actions);
    let mut inner = full.shrink(m);
    inner.min.y = inner.min.y.max(full.top() + line + 8.0);
    // a narrow window (a small laptop at a large interface scale) still leaves the right side some room
    let lw = (full.width() * 0.27).clamp(330.0, 560.0).min(full.width() * 0.48);
    let left = egui::Rect::from_min_size(inner.min, egui::vec2(lw, inner.height()));
    let right = egui::Rect::from_min_max(egui::pos2(left.right() + m * 1.1, inner.top()), inner.max);

    // left: emblem, name, the ways in
    // the line about a missing game takes its room from the emblem, so the buttons stay where they were
    let es = ((lw * 0.42).clamp(128.0, 236.0) - line).max(64.0);
    // on a short window the emblem gives way so the buttons end above the version line in the corner
    let buttons = if wf { 5.0 } else { 4.0 };
    let below = 14.0 + 56.0 * 1.25 + 46.0 + buttons * (62.0 + 12.0) + 4.0;
    let es = es.min(full.bottom() - foot - 24.0 - inner.top() - below);
    // too short even for the small emblem: it goes, the name gets smaller, the buttons get lower
    let tight = es < 48.0;
    let mut y = inner.top();
    let ts = if tight { 26.0 } else { (es * 0.26).clamp(34.0, 56.0) };
    if !tight {
        let er = egui::Rect::from_min_size(left.min + egui::vec2(-es * 0.06, 0.0), egui::vec2(es, es));
        glow(&p, er.center(), es * 0.9, egui::Color32::from_rgba_unmultiplied(236, 120, 30, 26));
        p.image(emblem(ctx, false, es), er, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        theme::mark(ctx, "start:emblem", er);
        y = er.bottom() + 14.0;
    }
    theme::mark(ctx, "start:title", p.text(egui::pos2(left.left(), y), egui::Align2::LEFT_TOP, app::NAME, egui::FontId::proportional(ts), TEXT));
    y += ts * 1.25;
    let subtitle = fit(&p, "Редактор карт для движка Source", 16.0, TEXT_DIM, lw);
    let sr = egui::Rect::from_min_size(egui::pos2(left.left(), y), subtitle.size());
    p.galley(sr.min, subtitle, TEXT_DIM);
    theme::mark(ctx, "start:subtitle", sr);
    y += if tight { 30.0 } else { 46.0 };
    // the emblem has already given all it can: then the buttons get lower, so they end above the corner line
    let room = full.bottom() - foot - 24.0 - y;
    let (bh, gap) = if room >= buttons * (62.0 + 12.0) {
        (62.0, 12.0)
    } else if !tight {
        ((room / buttons - 8.0).clamp(40.0, 62.0), 8.0)
    } else {
        ((room / buttons - 6.0).clamp(30.0, 62.0), 6.0)
    };
    let open_r = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(lw, bh));
    let primary_open = !s.recent.is_empty() || !wf;
    if action_button(ui, set, open_r, Icon::FileOpen, "Открыть карту…", "Файл .vmf из любой папки", &cmds::keys_text(Cmd::FileOpen, settings), primary_open, "start:open").clicked() && !s.dialog_open() {
        actions.push(Action::App(AppReq::Dialog { kind: DialogKind::Open }));
    }
    y += bh + gap;
    let r = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(lw, bh));
    if action_button(ui, set, r, Icon::KindTerrain, "Новая карта…", "Земля, небо и свет — с нуля", "", false, "start:new").clicked() && !busy {
        s.new_map = true;
        s.new_map_error = None;
    }
    y += bh + gap;
    let r = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(lw, bh));
    if action_button(ui, set, r, Icon::Lessons, "Обучение", "Короткие уроки по шагам на учебных картах", "", false, "start:lessons").clicked() && !busy {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("wf_open_lessons"), true));
    }
    y += bh + gap;
    let half = (lw - gap) / 2.0;
    let r = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(half, bh));
    if action_button(ui, set, r, Icon::RoomJoin, "Онлайн", "Комната друга", "", false, "start:together")
        .on_hover_text("Войти в комнату друга по адресу и коду").clicked() && !busy {
        crate::collab::room::open_join(ui.ctx());
    }
    let r = r.translate(egui::vec2(half + gap, 0.0));
    if action_button(ui, set, r, Icon::ServerJoin, "Подключиться к серверу…", "", "", false, "start:server")
        .on_hover_text("К постоянному серверу по адресу, имени и паролю").clicked() && !busy {
        crate::collab::room::open_server(ui.ctx());
    }
    y += bh + gap;
    if wf {
        let r = egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(lw, bh));
        if action_button(ui, set, r, Icon::Project, "Рабочая копия Вдовьего поля", "Карта генератора: ваши правки записываются", "", !primary_open, "start:wf").clicked() {
            actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: false }));
        }
        y += bh + gap;
    }
    // the corner line below keeps its place; on a short window the hint gives way to it
    let vy = full.bottom() - foot;
    let hint = p.layout_no_wrap("или перетащите файл .vmf в это окно".into(), egui::FontId::proportional(13.0), TEXT_FAINT);
    if y + 4.0 + hint.size().y + 10.0 < vy - 10.0 {
        let r = egui::Rect::from_min_size(egui::pos2(left.left() + 2.0, y + 4.0), hint.size());
        p.galley(r.min, hint, TEXT_FAINT);
        theme::mark(ctx, "start:drop", r);
    }
    if s.dialog_open() {
        y += 30.0;
        ui.scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(egui::pos2(left.left(), y), egui::vec2(lw, 24.0))), |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim("Открыто окно выбора файла…"));
            });
        });
    }

    // corner: version and «О программе», quiet
    let about_g = p.layout_no_wrap("О программе".into(), egui::FontId::proportional(13.0), TEXT_DIM);
    let guide_g = p.layout_no_wrap("Справочник по инструментам".into(), egui::FontId::proportional(13.0), TEXT_DIM);
    let mut ver = format!("версия {} · {} · сделано {}", app::VERSION, app::version::build_text(), app::AUTHOR);
    let links = 18.0 + about_g.size().x + 18.0 + guide_g.size().x;
    if left.left() + p.layout_no_wrap(ver.clone(), egui::FontId::proportional(12.5), TEXT_FAINT).size().x + links > full.right() - m * 0.5 {
        // the build and the author are in «О программе» as well
        ver = format!("версия {}", app::VERSION);
    }
    theme::mark(ctx, "start:version", p.text(egui::pos2(left.left(), vy), egui::Align2::LEFT_CENTER, &ver, egui::FontId::proportional(12.5), TEXT_FAINT));
    let vw = p.layout_no_wrap(ver, egui::FontId::proportional(12.5), TEXT_FAINT).size().x;
    let ar = egui::Rect::from_min_size(egui::pos2(left.left() + vw + 18.0, vy - about_g.size().y / 2.0 - 3.0), about_g.size() + egui::vec2(0.0, 6.0));
    let about = ui.interact(ar, egui::Id::new("start_about"), egui::Sense::click());
    theme::mark(ctx, "start:about", ar);
    let ac = if about.hovered() { ACCENT } else { TEXT_DIM };
    p.text(egui::pos2(ar.left(), ar.center().y), egui::Align2::LEFT_CENTER, "О программе", egui::FontId::proportional(13.0), ac);
    if about.hovered() {
        p.line_segment([egui::pos2(ar.left(), ar.bottom()), egui::pos2(ar.right(), ar.bottom())], egui::Stroke::new(1.0, ac));
    }
    if about.clicked() {
        s.about = true;
    }
    let gr = egui::Rect::from_min_size(egui::pos2(ar.right() + 18.0, ar.top()), guide_g.size() + egui::vec2(0.0, 6.0));
    let guide = ui.interact(gr, egui::Id::new("start_guide"), egui::Sense::click()).on_hover_text(format!("Что делает каждый инструмент и как им пользоваться ({})", cmds::keys_text(Cmd::Help, settings)));
    theme::mark(ctx, "start:guide", gr);
    let gc = if guide.hovered() { ACCENT } else { TEXT_DIM };
    p.text(egui::pos2(gr.left(), gr.center().y), egui::Align2::LEFT_CENTER, "Справочник по инструментам", egui::FontId::proportional(13.0), gc);
    if guide.hovered() {
        p.line_segment([egui::pos2(gr.left(), gr.bottom()), egui::pos2(gr.right(), gr.bottom())], egui::Stroke::new(1.0, gc));
    }
    if guide.clicked() {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("wf_open_guide"), true));
    }

    // right: an error if the last open failed, then the recent maps
    let mut top = right.top();
    if let Some(e) = s.error.clone().filter(|_| !loading) {
        let r = ui
            .scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(right.min, egui::vec2(right.width(), 200.0))), |ui| {
                if error_banner(ui, set, &e) {
                    s.error = None;
                }
                if wf_ok(paths) && e.contains("рабочая копия") {
                    ui.add_space(6.0);
                    let b = ui.button("Пересобрать рабочую копию").on_hover_text("Собрать копию заново из карты генератора и записанных правок");
                    theme::mark(ui.ctx(), "start:wf_rebuild", b.rect);
                    if b.clicked() {
                        actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: true }));
                    }
                }
            })
            .response
            .rect;
        top = r.bottom() + 18.0;
    }
    // the corner line may reach under this side: then this side ends above it
    let low = if gr.right() > right.left() { (vy - 18.0).min(right.bottom()) } else { right.bottom() };
    let top = top + open_tabs(ui, actions, egui::Rect::from_min_max(egui::pos2(right.left(), top), egui::pos2(right.right(), low)), busy || loading);
    let right = egui::Rect::from_min_max(egui::pos2(right.left(), top), egui::pos2(right.right(), low));
    if s.recent.is_empty() {
        first_steps(ui, right);
    } else {
        recent_grid(ui, st, set, s, actions, right, busy, loading);
    }
    if loading {
        loading_panel(ui, st, loader, s, full);
    }
    // closing a tab with parked work asks here too: no map is open to ask over
    crate::ui::tabstrip::ask_close(ctx, actions);
}

/// The tabs left open last time, before any map is opened: parked work is seen at once. Returns the height
/// taken.
fn open_tabs(ui: &mut egui::Ui, actions: &mut Actions, area: egui::Rect, busy: bool) -> f32 {
    if !crate::tabs::keeper() {
        let r = ui.painter().text(area.min, egui::Align2::LEFT_TOP, "Вкладки открыты в другом окне редактора — здесь можно открыть одну карту", egui::FontId::proportional(13.0), TEXT_FAINT);
        theme::mark(ui.ctx(), "start:tabs:other_window", r);
        return r.height() + 18.0;
    }
    let tabs = crate::tabs::list();
    if tabs.is_empty() {
        return 0.0;
    }
    let r = ui
        .scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("Открытые вкладки:").color(TEXT_FAINT).size(13.0));
                for (i, t) in tabs.iter().enumerate() {
                    // room on the left for the unsaved dot, painted as on the strip (the fonts have no dot glyph)
                    let title = if t.parked { format!("    {}", t.title()) } else { t.title() };
                    let tip = if t.parked { "Здесь несохранённые правки: откройте вкладку, они вернутся" } else { "Открыть эту вкладку" };
                    let b = ui.add_enabled(!busy, egui::Button::new(egui::RichText::new(title).size(13.0).color(TEXT))).on_hover_text(format!("{tip}\n{}\nСредняя кнопка мыши или правая — закрыть", t.path.display()));
                    let close = Action::Tabs(crate::tabs::TabsReq::Close { index: None, path: Some(t.path.clone()), choice: None });
                    if b.middle_clicked() {
                        actions.push(close.clone());
                    }
                    b.context_menu(|ui| {
                        let c = ui.button("Закрыть вкладку");
                        theme::mark(ui.ctx(), format!("start:tab:{i}:close"), c.rect);
                        if c.clicked() {
                            actions.push(close.clone());
                            ui.close();
                        }
                    });
                    if t.parked {
                        let c = egui::pos2(b.rect.left() + 12.0, b.rect.center().y);
                        ui.painter().circle_filled(c, 3.5, theme::ACCENT);
                    }
                    theme::mark(ui.ctx(), format!("start:tab:{i}"), b.rect);
                    if b.clicked() {
                        actions.push(Action::Tabs(crate::tabs::TabsReq::Switch { index: None, path: Some(t.path.clone()) }));
                    }
                }
            });
        })
        .response
        .rect;
    theme::mark(ui.ctx(), "start:tabs", r);
    r.height() + 18.0
}

fn recent_grid(ui: &mut egui::Ui, st: &mut StartUi, set: &IconSet, s: &mut Session, actions: &mut Actions, area: egui::Rect, busy: bool, loading: bool) {
    let p = ui.painter().clone();
    let n = s.recent.len();
    let head = egui::pos2(area.left(), area.top());
    let h = p.text(head, egui::Align2::LEFT_TOP, "Последние проекты", egui::FontId::proportional(22.0), TEXT);
    let h = h.union(p.text(head + egui::vec2(h.width() + 10.0, 7.0), egui::Align2::LEFT_TOP, n.to_string(), egui::FontId::proportional(14.0), TEXT_FAINT));
    theme::mark(ui.ctx(), "start:recent:head", h);
    // the key hint only where it does not run into the heading
    let keys = p.layout_no_wrap(crate::cmds::fill("Enter — открыть · стрелки — выбрать · {mouse:right} — ещё"), egui::FontId::proportional(12.5), TEXT_FAINT);
    let kr = egui::Rect::from_min_size(egui::pos2(area.right() - keys.size().x, area.top() + 7.0), keys.size());
    if kr.left() > h.right() + 24.0 {
        p.galley(kr.min, keys, TEXT_FAINT);
        theme::mark(ui.ctx(), "start:recent:keys", kr);
    }
    let gap = 18.0;
    let body = egui::Rect::from_min_max(egui::pos2(area.left(), area.top() + 44.0), area.max);
    let cols = (((body.width() + gap) / (290.0 + gap)).floor() as usize).clamp(2, 5);
    let cw = ((body.width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
    let ch = (cw * 9.0 / 16.0).round() + 72.0;
    // the latest map is the big card; the more space the others leave, the taller it is
    let rest_rows = if n > 1 { 1.0 } else { 0.0 };
    let big_h = (body.height() - rest_rows * (ch + gap)).min(body.width() * 9.0 / 16.0).max(240.0).min(body.height());
    // on a short window the big card takes the whole side; the others wait for a taller one
    let show_grid = n > 1 && body.bottom() - (body.top() + big_h) - gap >= 60.0;
    let last = if show_grid { n - 1 } else { 0 };
    st.sel = st.sel.min(last);

    // keys: arrows walk the cards, Enter opens the chosen one
    if !busy {
        let (l, r, up, dn, enter) = ui.input(|i| {
            (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::Enter))
        });
        let sel = st.sel;
        if r && sel < last {
            st.sel = sel + 1;
        }
        if l && sel > 0 {
            st.sel = sel - 1;
        }
        if dn {
            st.sel = if sel == 0 { 1.min(last) } else { (sel + cols).min(last) };
        }
        if up {
            st.sel = if sel <= cols { 0 } else { sel - cols };
        }
        st.follow |= st.sel != sel;
        if enter && s.recent[st.sel].path.exists() {
            actions.push(Action::App(AppReq::Open { path: s.recent[st.sel].path.clone(), force: false }));
        }
    }

    // taken even with the lower cards hidden: a short window must not scroll to an old choice once it grows
    let follow = std::mem::take(&mut st.follow);
    let list = s.recent.clone();
    let mut outs: Vec<(usize, CardOut)> = Vec::new();
    let big = egui::Rect::from_min_size(body.min, egui::vec2(body.width(), big_h));
    outs.push((0, recent_card(ui, st, set, &list[0], big, 0, true, st.sel == 0)));
    if show_grid {
        let grid_top = big.bottom() + gap;
        let grid = egui::Rect::from_min_max(egui::pos2(body.left(), grid_top), egui::pos2(body.right() + 8.0, body.bottom()));
        let rows = (n - 1).div_ceil(cols);
        let content_h = rows as f32 * (ch + gap);
        let sel = st.sel;
        ui.scope_builder(egui::UiBuilder::new().max_rect(grid), |ui| {
            let mut sa = egui::ScrollArea::vertical().id_salt("recent_grid").auto_shrink([false, false]).max_height(grid.height());
            // keep the chosen card in view when the arrows move below the fold
            if sel > 0 && follow {
                let row = (sel - 1) / cols;
                let off = ui.data(|d| d.get_temp::<f32>(egui::Id::new("recent_grid_off")).unwrap_or(0.0));
                let (t, b) = (row as f32 * (ch + gap), row as f32 * (ch + gap) + ch);
                if t < off {
                    sa = sa.vertical_scroll_offset(t);
                } else if b > off + grid.height() {
                    sa = sa.vertical_scroll_offset((b - grid.height()).min(t));
                }
            }
            let o = sa.show(ui, |ui| {
                let (r0, _) = ui.allocate_exact_size(egui::vec2(body.width(), content_h), egui::Sense::hover());
                for (j, e) in list.iter().enumerate().skip(1) {
                    let g = j - 1;
                    let rc = egui::Rect::from_min_size(r0.min + egui::vec2((g % cols) as f32 * (cw + gap), (g / cols) as f32 * (ch + gap)), egui::vec2(cw, ch));
                    if ui.is_rect_visible(rc) {
                        outs.push((j, recent_card(ui, st, set, e, rc, j, false, sel == j)));
                    }
                }
            });
            ui.data_mut(|d| d.insert_temp(egui::Id::new("recent_grid_off"), o.state.offset.y));
            // more cards below: the last row fades out instead of being cut by a hard edge
            if content_h - o.state.offset.y > grid.height() + 1.0 {
                let fade = egui::Rect::from_min_max(egui::pos2(grid.left(), grid.bottom() - 24.0), egui::pos2(grid.right() - 10.0, grid.bottom()));
                gradient(&ui.painter().clone(), fade, egui::Color32::from_rgba_unmultiplied(15, 15, 17, 0), egui::Color32::from_rgba_unmultiplied(15, 15, 17, 235), true);
            }
        });
    }
    let hovered = outs.iter().find(|(_, o)| o.hovered).map(|(k, _)| *k);
    // only a moving pointer chooses: a list scrolled by the arrows or the wheel brings another card under a resting
    // one, and that must not take the choice the arrows just made
    let moved = ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO);
    if moved && hovered.is_some() && hovered != st.hover {
        st.sel = hovered.unwrap_or(0);
    }
    st.hover = hovered;
    for (k, o) in outs {
        let e = &list[k];
        if o.open && !loading {
            st.sel = k;
            actions.push(Action::App(AppReq::Open { path: e.path.clone(), force: false }));
        }
        if o.reveal {
            reveal(&e.path);
        }
        if o.remove {
            actions.push(Action::Recent(app::RecentReq { remove: Some(e.path.clone()), clear: false }));
        }
    }
}

fn drop_overlay(ctx: &egui::Context, s: &Session) {
    let Some(p) = &s.drop_hover else { return };
    let vmf = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmf"));
    let res = crate::content::accepting() && crate::content::import::is_resource(p) && !vmf;
    let ok = res || vmf;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
    let r = ctx.viewport_rect();
    painter.rect_filled(r, 0.0, egui::Color32::from_black_alpha(170));
    painter.rect_stroke(r.shrink(16.0), 12.0, egui::Stroke::new(2.0, if ok { ACCENT } else { theme::ERROR }), egui::StrokeKind::Inside);
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (t1, t2) = if res {
        ("Отпустите — добавить в ресурсы проекта".to_string(), name)
    } else if ok {
        ("Отпустите, чтобы открыть".to_string(), name)
    } else if crate::content::accepting() {
        (format!("{name} — такой файл карте не нужен"), "Подходят картинки, модели (.mdl), материалы (.vmt, .vtf), звуки и карты .vmf".to_string())
    } else {
        (format!("{name} — не карта"), "Открываются только файлы .vmf".to_string())
    };
    painter.text(r.center() - egui::vec2(0.0, 14.0), egui::Align2::CENTER_CENTER, t1, egui::FontId::proportional(22.0), TEXT);
    painter.text(r.center() + egui::vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, t2, egui::FontId::proportional(14.0), TEXT_DIM);
}

fn confirm(ctx: &egui::Context, s: &Session, actions: &mut Actions, map: Option<&str>) {
    let Some(after) = &s.confirm else { return };
    let then = match after {
        app::After::Open { path } => format!("открыть {}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        app::After::WorkingCopy => "открыть рабочую копию Вдовьего поля".into(),
        app::After::Rebuild => "пересобрать рабочую копию Вдовьего поля".into(),
        app::After::Close => "закрыть карту".into(),
        app::After::Quit => "выйти".into(),
    };
    egui::Modal::new(egui::Id::new("app_confirm")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(egui::RichText::new("Сохранить изменения?").strong().size(16.0));
        ui.label(format!("В карте {} есть несохранённые изменения. Сохранить их, прежде чем {then}?", map.unwrap_or("")));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let b = ui.add(egui::Button::new(egui::RichText::new("Сохранить").color(ACCENT)));
            theme::mark(ui.ctx(), "confirm:save", b.rect);
            if b.clicked() {
                actions.push(Action::App(AppReq::Answer { choice: "save".into() }));
            }
            let b = ui.button("Не сохранять");
            theme::mark(ui.ctx(), "confirm:discard", b.rect);
            if b.clicked() {
                actions.push(Action::App(AppReq::Answer { choice: "discard".into() }));
            }
            let b = ui.button("Отмена");
            theme::mark(ui.ctx(), "confirm:cancel", b.rect);
            if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(Action::App(AppReq::Answer { choice: "cancel".into() }));
            }
        });
    });
}

/// Direct dependencies named in the About window; the full list comes from THIRD_PARTY.txt.
const MAIN_PARTS: &[(&str, &str, &str)] = &[
    ("Bevy", "движок окна и 3D", "MIT / Apache-2.0"),
    ("egui", "интерфейс", "MIT / Apache-2.0"),
    ("bevy_egui", "интерфейс в окне Bevy", "MIT"),
    ("source-vmf, -vpk, -vtf, -mdl", "форматы Source", "MIT"),
    ("resvg", "значки SVG", "Apache-2.0 / MIT"),
    ("rodio", "звук", "MIT / Apache-2.0"),
    ("rfd", "окно выбора файла", "MIT"),
    ("winit", "окно Windows", "Apache-2.0"),
    ("serde, serde_json, rayon, anyhow, texture2ddecoder", "служебные", "MIT / Apache-2.0"),
];

fn about(ctx: &egui::Context, s: &mut Session, _icons: &icons::IconSet) {
    if !s.about {
        s.about_shown = None;
        return;
    }
    let ver_text = format!("Версия {}, {}", app::VERSION, app::version::build_text());
    let date_text = format!("Собрана {}", app::version::date());
    let mut open = true;
    let mut close = false;
    // before a map is open there is no work area yet; an unbounded one put the anchored window at NaN
    let work = theme::work_rect();
    let work = if work.is_finite() { work } else { ctx.content_rect() };
    let width = 540.0f32.min(work.width() - 40.0).max(320.0);
    let copied = s.about_copied.as_ref().is_some_and(|(_, t)| t.elapsed() < std::time::Duration::from_secs(2));
    let mut copy = false;
    let about = egui::Window::new("О программе").constrain_to(work).id(egui::Id::new("app_about")).open(&mut open).collapsible(false).resizable(false).default_width(width).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0));
    let win = theme::fit_window(ctx, about, egui::Id::new("app_about")).show(ctx, |ui| {
        ui.set_width(width);
        ui.set_max_width(width);
        ui.horizontal(|ui| {
            let id = emblem(ui.ctx(), false, 96.0);
            ui.add(egui::Image::new((id, egui::vec2(96.0, 96.0))));
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(app::NAME).size(22.0).strong().color(TEXT));
                let r = ui.label(egui::RichText::new(&ver_text).color(TEXT));
                theme::mark(ui.ctx(), "about:version", r.rect);
                ui.label(theme::dim(&date_text));
                ui.label(egui::RichText::new(format!("Сделано {}", app::AUTHOR)).color(TEXT));
                let link = ui.hyperlink_to(egui::RichText::new("github.com/Iimpro608").color(ACCENT), app::GITHUB).on_hover_text(app::GITHUB);
                theme::mark(ui.ctx(), "about:github", link.rect);
            });
        });
        ui.add_space(8.0);
        ui.label(theme::dim("Редактор карт для движка Source (Garry's Mod): открывает и сохраняет VMF без потерь."));
        #[cfg(feature = "licensed")]
        {
            ui.add_space(6.0);
            if crate::license::about_rows(ui, _icons) {
                close = true;
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let b = ui.button(if copied { "Скопировано" } else { "Скопировать" }).on_hover_text("Скопировать строку с версией и сборкой — вставьте её в сообщение о проблеме");
            theme::mark(ui.ctx(), "about:copy", b.rect);
            copy = b.clicked();
            let b = ui.button("Закрыть");
            theme::mark(ui.ctx(), "about:close", b.rect);
            close = b.clicked();
        });
        ui.add_space(4.0);
        let c = egui::CollapsingHeader::new("Сторонние компоненты и лицензии").id_salt("about_licences").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(theme::fit_h(300.0, 380.0)).show(ui, |ui| {
                theme::section(ui, "Шрифт");
                ui.label("Fira Sans — SIL Open Font License 1.1");
                egui::CollapsingHeader::new("Текст лицензии шрифта").id_salt("about_font").show(ui, |ui| {
                    ui.label(egui::RichText::new(FONT_LICENSE).size(11.0).color(TEXT_DIM));
                });
                // the letters of «Надпись» in the «Ровный» font
                ui.label("Hack — MIT, Bitstream Vera License");
                egui::CollapsingHeader::new("Текст лицензии шрифта Hack").id_salt("about_font_mono").show(ui, |ui| {
                    ui.label(egui::RichText::new(MONO_LICENSE).size(11.0).color(TEXT_DIM));
                });
                theme::section(ui, "Библиотеки");
                for (n, what, lic) in MAIN_PARTS {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(*n);
                        ui.label(theme::faint(format!("{what} ·")));
                        ui.label(theme::dim(*lic));
                    });
                }
                let n = THIRD_PARTY.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).count();
                egui::CollapsingHeader::new(format!("Все библиотеки сборки ({n})")).id_salt("about_all").show(ui, |ui| {
                    for l in THIRD_PARTY.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
                        ui.label(egui::RichText::new(l).size(11.0).color(TEXT_DIM));
                    }
                });
            });
        });
        theme::mark(ui.ctx(), "about:licences", c.header_response.rect);
        ui.add_space(4.0);
        ui.label(theme::faint(format!("Данные программы: {}", app::data::dir().display())));
    });
    if let Some(w) = &win {
        theme::mark(ctx, "about:win", w.response.rect);
    }
    s.about_shown = Some(vec![ver_text, date_text]);
    if copy {
        let line = app::version::line();
        // a check drives the editor on someone's desktop: the clipboard there is theirs
        if !crate::input::port_only() {
            ctx.copy_text(line.clone());
        }
        crate::wlog!("версия скопирована: {line}");
        s.about_copied = Some((line, std::time::Instant::now()));
    }
    if copied {
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
    if !open || close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        s.about = false;
    }
}

/// Start screen and the windows that belong to the program; runs after the editor's own interface.
#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut u: ResMut<UiState>,
    mut s: ResMut<Session>,
    mut actions: ResMut<Actions>,
    loader: Res<Loader>,
    loaded: Res<Loaded>,
    settings: Res<Settings>,
    paths: Res<AppPaths>,
    ed: Option<Res<crate::editor::Editor>>,
    mut st: Local<StartUi>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let u = &mut *u;
    if !u.fonts_set {
        theme::setup(&ctx);
        u.icons = icons::load(&ctx);
        u.fonts_set = true;
    } else if u.icons.stale(&ctx) {
        u.icons = icons::load(&ctx);
    }
    if s.start {
        // the start screen has no bars: its windows fit the whole window, at the zoom of this pass
        theme::set_work_rect(ctx.content_rect());
        super::textaudit::set_screen(ctx.content_rect(), theme::zoom(&ctx));
        u.zoom = theme::zoom(&ctx);
        let rects = theme::take_marks(&ctx);
        // no top bar or status line here: windows opened from this screen keep to the whole window
        theme::set_work_rect(ctx.content_rect());
        // without access the key screen stands in for this one (license::draw)
        let gated = !crate::license::ok();
        if !gated {
            screen(&ctx, u, &mut st, &mut s, &mut actions, &loader, &loaded, &settings, &paths);
        }
        u.over_ui = true;
        u.typing = ctx.egui_wants_keyboard_input();
        actions.ui_report = serde_json::json!({
            "screen": if gated { "license" } else { "start" },
            "recent": s.recent.len(),
            "selected": st.sel,
            "error": s.error,
            "about": s.about,
            "asking": s.confirm.is_some(),
            "drop_hover": s.drop_hover.as_ref().map(|p| p.display().to_string()),
            "rects": theme::marks_json(&rects),
            "typing": u.typing,
            "egui_focused": ctx.input(|i| i.focused),
            "caret": ctx.text_edit_focused(),
            "texts": super::textaudit::report(),
        });
        super::geometry_report(&ctx, &mut actions.ui_report);
        if crate::input::port_only() {
            // in the bottom right corner: the version line holds the left one, the cards end above it
            let c = ctx.content_rect();
            crate::ui::check_strip(&ctx, egui::Rect::from_min_max(egui::pos2(c.right() - 320.0, c.top()), c.max));
        }
    }
    if !crate::license::ok() {
        s.about = false;
        return Ok(());
    }
    let map = ed.as_ref().and_then(|e| e.doc.path.file_name().map(|n| n.to_string_lossy().to_string()));
    confirm(&ctx, &s, &mut actions, map.as_deref());
    about(&ctx, &mut s, &u.icons);
    drop_overlay(&ctx, &s);
    Ok(())
}

/// «Файл» in the menu bar of the editor.
pub fn file_menu(ui: &mut egui::Ui, actions: &mut Actions, s: &mut Session, settings: &Settings, ready: bool, wf: bool) {
    let m = ui.menu_button("Файл", |ui| {
        ui.set_min_width(280.0);
        // a large interface on a small screen leaves less height than the whole menu takes, and «О программе» is last
        let tall = (ui.ctx().content_rect().height() - 70.0).max(160.0);
        // a popup gives its contents less height than the window has: without the minimum the list scrolled
        // even where the whole menu fits
        let shown = egui::ScrollArea::vertical().id_salt("file_menu").max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
            let item = |ui: &mut egui::Ui, c: Cmd, text: &str, enabled: bool| -> bool {
                let key = super::keycap::menu(c);
                let r = ui.add_enabled(enabled, egui::Button::new(text).shortcut_text(&key));
                theme::mark(ui.ctx(), format!("file:{}", cmds::def(c).id), r.rect);
                super::keycap::note_menu(ui.ctx(), format!("file:{}", cmds::def(c).id), &key);
                r.clicked()
            };
            let r = ui.add_enabled(!s.dialog_open(), egui::Button::new("Новая карта…"));
            theme::mark(ui.ctx(), "file:new", r.rect);
            if r.clicked() {
                s.new_map = true;
                s.new_map_error = None;
                ui.close();
            }
            if item(ui, Cmd::FileOpen, "Открыть…", !s.dialog_open()) {
                actions.push(Action::App(AppReq::Dialog { kind: DialogKind::Open }));
                ui.close();
            }
            let rm = ui.menu_button("Недавние", |ui| {
                ui.set_min_width(320.0);
                let list = s.recent.clone();
                if list.is_empty() {
                    ui.label(theme::faint("Пока пусто"));
                }
                for (k, e) in list.iter().take(12).enumerate() {
                    let exists = e.path.exists();
                    let r = ui.add_enabled(exists, egui::Button::new(e.name()).shortcut_text(time::when(time::from_unix(e.opened)))).on_hover_text(e.path.display().to_string());
                    theme::mark(ui.ctx(), format!("file:recent:{k}"), r.rect);
                    if r.clicked() {
                        actions.push(Action::App(AppReq::Open { path: e.path.clone(), force: false }));
                        ui.close();
                    }
                }
                if !list.is_empty() {
                    ui.separator();
                    if ui.button("Очистить список").clicked() {
                        actions.push(Action::Recent(app::RecentReq { remove: None, clear: true }));
                        ui.close();
                    }
                }
            });
            theme::mark(ui.ctx(), "file:recent", rm.response.rect);
            ui.separator();
            if item(ui, Cmd::Save, "Сохранить", ready && !actions.busy()) {
                actions.push(Action::Save { path: None });
                ui.close();
            }
            if item(ui, Cmd::FileSaveAs, "Сохранить как…", ready && !s.dialog_open()) {
                actions.push(Action::App(AppReq::Dialog { kind: DialogKind::SaveAs }));
                ui.close();
            }
            let full = !settings.simple;
            if full && item(ui, Cmd::FileVersion, "Сохранить версию", ready && !actions.busy()) {
                actions.push(Action::SaveVersion(app::history::VersionReq {}));
                ui.close();
            }
            if item(ui, Cmd::FileBackups, "Копии карты…", ready) {
                actions.push(Action::Backups(app::history::BackupsReq::Show { show: Some(true) }));
                ui.close();
            }
            if full {
                ui.separator();
                if item(ui, Cmd::FileExport, "Выбранное в VMF…", ready && !s.dialog_open()) {
                    actions.push(Action::App(AppReq::Dialog { kind: DialogKind::Export }));
                    ui.close();
                }
                if item(ui, Cmd::FileImport, "Вставить карту…", ready && !s.dialog_open()) {
                    actions.push(Action::App(AppReq::Dialog { kind: DialogKind::Import }));
                    ui.close();
                }
                if item(ui, Cmd::Project, "Проект…", ready) {
                    actions.push(Action::Project(app::project::ProjectReq::Show { show: Some(true) }));
                    ui.close();
                }
            }
            if s.mode == Some(MapMode::Plain) {
                let r = ui.add_enabled(ready, egui::Button::new("Проверить карту…")).on_hover_text("Что помешает собрать карту или испортит игру — со ссылкой на место");
                theme::mark(ui.ctx(), "file:ready", r.rect);
                if r.clicked() {
                    actions.push(Action::Ready(crate::ready::ReadyReq { op: Some("open".into()) }));
                    ui.close();
                }
                let r = ui.add_enabled(ready, egui::Button::new("Упаковать карту для отправки…")).on_hover_text("Положить в собранную карту всё своё: модели, материалы, звуки, небо — чтобы у игроков не было ошибок и шахматки");
                theme::mark(ui.ctx(), "file:sendpack", r.rect);
                if r.clicked() {
                    actions.push(Action::SendPack(crate::content::sendpack::SendReq { op: Some("open".into()) }));
                    ui.close();
                }
                let r = ui
                    .add_enabled(ready && !s.dialog_open(), egui::Button::new("Отдать карту товарищу…"))
                    .on_hover_text("Один файл: карта и все наборы, из которых она берёт модели и текстуры. Товарищ перетащит его в окно своего редактора — и карта откроется со всеми вещами");
                theme::mark(ui.ctx(), "file:share", r.rect);
                if r.clicked() {
                    actions.push(Action::Assets(crate::content::AssetsReq::ShareMap { path: None, whole_mine: false }));
                    ui.close();
                }
                let r = ui.add_enabled(ready, egui::Button::new("Настройки сборки…"));
                theme::mark(ui.ctx(), "file:buildset", r.rect);
                if r.clicked() {
                    super::buildset::open();
                    ui.close();
                }
            }
            let r = ui.add_enabled(ready, egui::Button::new("Границы мира…"));
            theme::mark(ui.ctx(), "file:bounds", r.rect);
            if r.clicked() {
                crate::bounds::set_open(true);
                ui.close();
            }
            ui.separator();
            if wf {
                let r = ui.button("Рабочая копия Вдовьего поля");
                theme::mark(ui.ctx(), "file:wf", r.rect);
                if r.clicked() {
                    actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: false }));
                    ui.close();
                }
                // a beginner meets it on the start screen when the copy fails to open
                let r = if full { Some(ui.button("Пересобрать рабочую копию").on_hover_text("Собрать копию заново из карты генератора и записанных правок, если она не открывается или испорчена")) } else { None };
                if let Some(r) = &r {
                    theme::mark(ui.ctx(), "file:wf_rebuild", r.rect);
                }
                if r.is_some_and(|r| r.clicked()) {
                    actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: true }));
                    ui.close();
                }
            }
            if item(ui, Cmd::FileClose, "Закрыть карту", ready) {
                actions.push(Action::App(AppReq::Close { force: false }));
                ui.close();
            }
            ui.separator();
            if item(ui, Cmd::About, "О программе", true) {
                s.about = true;
                ui.close();
            }
        });
        theme::mark(ui.ctx(), "file:menu", shown.inner_rect);
    });
    theme::mark(ui.ctx(), "menu:Файл", m.response.rect);
}

/// «не сохранено» / «сохранено 5 мин назад» beside the map name.
pub fn saved_note(dirty: bool, ready: bool, s: &Session) -> String {
    if dirty {
        "не сохранено".into()
    } else if !ready {
        String::new()
    } else {
        match s.saved_at {
            Some(t) => format!("сохранено {}", time::ago(t)),
            None => "без изменений".into(),
        }
    }
}

/// The mode of the open map, in the status line.
pub fn mode_badge(ui: &mut egui::Ui, s: &Session) {
    let Some(m) = s.mode else { return };
    let (label, tip) = m.label();
    let col = if m == MapMode::WorkingCopy { ACCENT } else { TEXT_DIM };
    let r = ui.label(egui::RichText::new(label).size(12.0).color(col)).on_hover_text(tip);
    theme::mark(ui.ctx(), "status:mode", r.rect);
}

pub fn wf_ok(paths: &AppPaths) -> bool {
    wf_available(paths)
}
