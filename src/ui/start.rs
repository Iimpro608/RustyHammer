//! The start screen (recent maps, open, the Widows Field working copy), the File menu, «О программе»,
//! the unsaved-changes question and the drop target. Whatever is chosen goes out as an `app` action.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, BG, LINE, PANEL, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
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
const THIRD_PARTY: &str = include_str!("../../assets/app/THIRD_PARTY.txt");

#[derive(Default)]
pub struct StartUi {
    thumbs: HashMap<PathBuf, (std::time::SystemTime, Option<egui::TextureHandle>)>,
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

/// Area-average downscale to a square of `n` pixels; Color32 is premultiplied, so edges stay clean.
fn shrink(src: &egui::ColorImage, n: usize) -> egui::ColorImage {
    let [w, h] = src.size;
    if n >= w || n >= h {
        return src.clone();
    }
    let (sx, sy) = (w as f32 / n as f32, h as f32 / n as f32);
    let mut out = Vec::with_capacity(n * n);
    for y in 0..n {
        let (y0, y1) = (y as f32 * sy, (y + 1) as f32 * sy);
        for x in 0..n {
            let (x0, x1) = (x as f32 * sx, (x + 1) as f32 * sx);
            let mut acc = [0f32; 4];
            let mut wsum = 0f32;
            for yy in y0.floor() as usize..(y1.ceil() as usize).min(h) {
                let wy = (y1.min(yy as f32 + 1.0) - y0.max(yy as f32)).max(0.0);
                for xx in x0.floor() as usize..(x1.ceil() as usize).min(w) {
                    let wgt = wy * (x1.min(xx as f32 + 1.0) - x0.max(xx as f32)).max(0.0);
                    let c = src.pixels[yy * w + xx];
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

fn thumb(ctx: &egui::Context, st: &mut StartUi, e: &recent::Entry) -> Option<egui::TextureId> {
    let f = e.thumb();
    let mt = std::fs::metadata(&f).and_then(|m| m.modified()).ok()?;
    if let Some((t, h)) = st.thumbs.get(&f) {
        if *t == mt {
            return h.as_ref().map(|h| h.id());
        }
    }
    let h = std::fs::read(&f).ok().and_then(|b| icons::load_png(&b).ok()).map(|img| ctx.load_texture(format!("thumb_{}", f.display()), img, egui::TextureOptions::LINEAR));
    let id = h.as_ref().map(|h| h.id());
    st.thumbs.insert(f, (mt, h));
    id
}

fn wf_available(paths: &AppPaths) -> bool {
    paths.0.edits_py.is_file() || paths.0.edit_vmf().is_file()
}

/// A wide button with an icon, a title and a line under it.
fn big_button(ui: &mut egui::Ui, set: &IconSet, icon: Icon, title: &str, sub: &str, keys: &str, primary: bool, mark: &str) -> bool {
    let w = ui.available_width();
    let h = if sub.is_empty() { 44.0 } else { 58.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    theme::mark(ui.ctx(), mark, rect);
    let bg = if primary {
        if resp.hovered() { egui::Color32::from_rgb(84, 68, 42) } else { theme::ACCENT_BG }
    } else if resp.hovered() {
        SURFACE_HI
    } else {
        SURFACE
    };
    let p = ui.painter();
    p.rect(rect, theme::RADIUS, bg, egui::Stroke::new(1.0, if primary { egui::Color32::from_rgb(110, 88, 52) } else { LINE }), egui::StrokeKind::Inside);
    let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + 24.0, rect.center().y), egui::vec2(20.0, 20.0));
    icons::paint(p, ir, icon, if primary { ACCENT } else { TEXT }, set);
    let x = rect.left() + 46.0;
    if sub.is_empty() {
        p.text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(14.5), TEXT);
    } else {
        p.text(egui::pos2(x, rect.top() + 19.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(14.5), TEXT);
        p.text(egui::pos2(x, rect.top() + 39.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.5), TEXT_DIM);
    }
    if !keys.is_empty() {
        p.text(egui::pos2(rect.right() - 12.0, rect.top() + 19.0), egui::Align2::RIGHT_CENTER, keys, egui::FontId::proportional(11.5), TEXT_FAINT);
    }
    resp.clicked()
}

fn folder_of(p: &Path) -> String {
    p.parent().map(|d| d.display().to_string()).unwrap_or_default()
}

fn counts_line(e: &recent::Entry) -> String {
    let mut parts = Vec::new();
    if e.points > 0 {
        parts.push(format!("{} {}", time::count(e.points), time::plural(e.points, "объект", "объекта", "объектов")));
    }
    if e.brushes > 0 {
        parts.push(format!("{} {}", time::count(e.brushes), time::plural(e.brushes, "браш", "браша", "брашей")));
    }
    if e.bytes > 0 {
        parts.push(time::size(e.bytes));
    }
    parts.join(" · ")
}

fn mode_text(code: &str) -> &'static str {
    if code == "working_copy" { "рабочая копия генератора" } else { "обычная карта" }
}

/// One recent map: picture of the last view, name, folder, when and what is in it.
fn recent_card(ui: &mut egui::Ui, st: &mut StartUi, set: &IconSet, e: &recent::Entry, w: f32, k: usize) -> (bool, bool) {
    let exists = e.path.exists();
    let pic_h = (w * 9.0 / 16.0).round();
    let h = pic_h + 76.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
    theme::mark(ui.ctx(), format!("recent:{k}"), rect);
    let hov = resp.hovered();
    let tid = thumb(ui.ctx(), st, e);
    let p = ui.painter();
    p.rect(rect, theme::RADIUS, if hov && exists { SURFACE_HI } else { SURFACE }, egui::Stroke::new(1.0, if hov && exists { egui::Color32::from_rgb(110, 88, 52) } else { LINE }), egui::StrokeKind::Inside);
    let pic = egui::Rect::from_min_size(rect.min + egui::vec2(1.0, 1.0), egui::vec2(w - 2.0, pic_h));
    let tint = if exists { egui::Color32::WHITE } else { egui::Color32::from_gray(90) };
    match tid {
        Some(t) => {
            p.image(t, pic, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
        }
        None => {
            p.rect_filled(pic, 0.0, PANEL);
            let ir = egui::Rect::from_center_size(pic.center(), egui::vec2(34.0, 34.0));
            icons::paint(p, ir, Icon::FileOpen, TEXT_FAINT, set);
        }
    }
    let x = rect.left() + 12.0;
    let y = pic.bottom() + 8.0;
    let name = egui::text::LayoutJob::simple_singleline(e.name(), egui::FontId::proportional(14.5), if exists { TEXT } else { TEXT_DIM });
    let g = ui.fonts_mut(|f| f.layout_job(name));
    p.galley(egui::pos2(x, y), g, TEXT);
    let folder = folder_of(&e.path);
    let fg = p.layout(folder.clone(), egui::FontId::proportional(11.0), TEXT_FAINT, w - 24.0);
    let first_row = fg.rows.first().map(|r| r.text()).unwrap_or_default();
    let short = if fg.rows.len() > 1 { format!("…{}", &folder[folder.len().saturating_sub(first_row.chars().count().saturating_sub(1))..]) } else { folder.clone() };
    p.text(egui::pos2(x, y + 22.0), egui::Align2::LEFT_TOP, short, egui::FontId::proportional(11.0), TEXT_FAINT);
    let when = if exists { time::when(time::from_unix(e.opened)) } else { "файл не найден".into() };
    p.text(egui::pos2(x, y + 40.0), egui::Align2::LEFT_TOP, when, egui::FontId::proportional(11.5), if exists { TEXT_DIM } else { theme::ERROR });
    p.text(egui::pos2(rect.right() - 12.0, y + 40.0), egui::Align2::RIGHT_TOP, counts_line(e), egui::FontId::proportional(11.5), TEXT_DIM);
    if e.mode == "working_copy" {
        let chip = egui::Rect::from_min_size(pic.left_top() + egui::vec2(8.0, 8.0), egui::vec2(132.0, 20.0));
        p.rect_filled(chip, 4.0, egui::Color32::from_black_alpha(170));
        p.text(chip.center(), egui::Align2::CENTER_CENTER, "рабочая копия", egui::FontId::proportional(11.0), ACCENT);
    }
    let resp = resp.on_hover_text(format!("{}\n{}", e.path.display(), mode_text(&e.mode)));
    let mut remove = false;
    resp.context_menu(|ui| {
        if ui.button("Убрать из списка").clicked() {
            remove = true;
            ui.close();
        }
    });
    (resp.clicked(), remove)
}

fn loading_panel(ui: &mut egui::Ui, loader: &Loader, s: &Session) {
    let p = loader.prog.lock().unwrap().clone();
    let name = s.opening.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "карту".into());
    egui::Frame::new().fill(SURFACE).stroke(egui::Stroke::new(1.0, LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(egui::RichText::new(format!("Открываю {name}")).size(15.0).color(TEXT));
        });
        ui.add_space(6.0);
        let frac = if p.total > 0 { p.done as f32 / p.total as f32 } else { 0.0 };
        ui.add(egui::ProgressBar::new(frac).desired_height(6.0));
        ui.label(theme::dim(format!("{} — {:.0} с", p.stage, loader.started.elapsed().as_secs_f32())));
    });
}

fn error_banner(ui: &mut egui::Ui, set: &IconSet, msg: &str) -> bool {
    let mut close = false;
    egui::Frame::new().fill(egui::Color32::from_rgb(58, 32, 30)).stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(120, 60, 54))).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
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

/// The whole window while no map is open.
fn screen(ctx: &egui::Context, u: &mut UiState, st: &mut StartUi, s: &mut Session, actions: &mut Actions, loader: &Loader, loaded: &Loaded, settings: &Settings, paths: &AppPaths) {
    let mut root = egui::Ui::new(ctx.clone(), "start_root".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()));
    let set = &u.icons;
    let loading = !loaded.done && s.opening.is_some() || (!loaded.done && !loader.map.is_empty());
    egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(40, 28))).show(&mut root, |ui| {
        // header
        ui.horizontal(|ui| {
            let id = emblem(ui.ctx(), false, 64.0);
            ui.add(egui::Image::new((id, egui::vec2(64.0, 64.0))));
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(app::NAME).size(26.0).color(TEXT).strong());
                    ui.label(theme::faint(format!("версия {}", app::VERSION)));
                });
                ui.label(theme::dim("Редактор карт для движка Source"));
            });
        });
        ui.add_space(18.0);
        let full = ui.available_rect_before_wrap();
        let left_w = 300.0_f32.min(full.width() * 0.4);
        let left = egui::Rect::from_min_size(full.min, egui::vec2(left_w, full.height()));
        let right = egui::Rect::from_min_max(egui::pos2(full.min.x + left_w + 32.0, full.min.y), full.max);

        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if big_button(ui, set, Icon::FileOpen, "Открыть карту…", "Файл .vmf из любой папки", &cmds::keys_text(Cmd::FileOpen, settings), true, "start:open") && !s.dialog_open() {
                actions.push(Action::App(AppReq::Dialog { kind: DialogKind::Open }));
            }
            if wf_available(paths)
                && big_button(ui, set, Icon::Project, "Рабочая копия Вдовьего поля", "Карта генератора: ваши правки записываются", "", false, "start:wf")
            {
                actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: false }));
            }
            if big_button(ui, set, Icon::About, "О программе", "", "", false, "start:about") {
                s.about = true;
            }
            ui.add_space(10.0);
            ui.label(theme::faint("Файл .vmf можно просто перетащить в это окно."));
            if s.dialog_open() {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(theme::dim("Открыто окно выбора файла…"));
                });
            }
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(right), |ui| {
            if loading {
                loading_panel(ui, loader, s);
                ui.add_space(12.0);
            }
            if let Some(e) = s.error.clone() {
                if !loading && error_banner(ui, set, &e) {
                    s.error = None;
                }
                if !loading && wf_ok(paths) && e.contains("рабочая копия") {
                    ui.add_space(6.0);
                    let b = ui.button("Пересобрать рабочую копию").on_hover_text("Собрать копию заново из карты генератора и записанных правок");
                    theme::mark(ui.ctx(), "start:wf_rebuild", b.rect);
                    if b.clicked() {
                        actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: true }));
                    }
                }
                ui.add_space(12.0);
            }
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Последние проекты").size(16.0).color(TEXT));
                if !s.recent.is_empty() {
                    ui.label(theme::faint(format!("{}", s.recent.len())));
                }
            });
            ui.add_space(8.0);
            if s.recent.is_empty() {
                ui.label(theme::dim("Здесь появятся карты, которые вы открывали."));
                return;
            }
            let avail = ui.available_width();
            let cols = ((avail + 14.0) / (280.0 + 14.0)).floor().clamp(1.0, 4.0) as usize;
            let w = ((avail - 14.0 * (cols as f32 - 1.0)) / cols as f32).floor();
            let mut open = None;
            let mut remove = None;
            let list = s.recent.clone();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (row, chunk) in list.chunks(cols).enumerate() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        for (c, e) in chunk.iter().enumerate() {
                            let (clicked, rm) = recent_card(ui, st, set, e, w, row * cols + c);
                            if clicked {
                                open = Some(e.path.clone());
                            }
                            if rm {
                                remove = Some(e.path.clone());
                            }
                        }
                    });
                    ui.add_space(14.0);
                }
            });
            if let Some(p) = open {
                if !loading {
                    actions.push(Action::App(AppReq::Open { path: p, force: false }));
                }
            }
            if let Some(p) = remove {
                actions.push(Action::Recent(app::RecentReq { remove: Some(p), clear: false }));
            }
        });
    });
}

fn drop_overlay(ctx: &egui::Context, s: &Session) {
    let Some(p) = &s.drop_hover else { return };
    let ok = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmf"));
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
    let r = ctx.viewport_rect();
    painter.rect_filled(r, 0.0, egui::Color32::from_black_alpha(170));
    painter.rect_stroke(r.shrink(16.0), 12.0, egui::Stroke::new(2.0, if ok { ACCENT } else { theme::ERROR }), egui::StrokeKind::Inside);
    let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let (t1, t2) = if ok { ("Отпустите, чтобы открыть".to_string(), name) } else { (format!("{name} — не карта"), "Открываются только файлы .vmf".to_string()) };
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

fn about(ctx: &egui::Context, s: &mut Session) {
    if !s.about {
        return;
    }
    let mut open = true;
    egui::Window::new("О программе").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("app_about")).open(&mut open).collapsible(false).resizable(false).default_width(540.0).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.set_width(540.0);
        ui.set_max_width(540.0);
        ui.horizontal(|ui| {
            let id = emblem(ui.ctx(), false, 96.0);
            ui.add(egui::Image::new((id, egui::vec2(96.0, 96.0))));
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.add_space(4.0);
                ui.label(egui::RichText::new(app::NAME).size(22.0).strong().color(TEXT));
                ui.label(theme::dim(format!("Версия {}", app::VERSION)));
                ui.label(egui::RichText::new(format!("Сделано {}", app::AUTHOR)).color(TEXT));
                let link = ui.hyperlink_to(egui::RichText::new("github.com/Iimpro608").color(ACCENT), app::GITHUB).on_hover_text(app::GITHUB);
                theme::mark(ui.ctx(), "about:github", link.rect);
            });
        });
        ui.add_space(8.0);
        ui.label(theme::dim("Редактор карт для движка Source (Garry's Mod): открывает и сохраняет VMF без потерь."));
        ui.add_space(6.0);
        let c = egui::CollapsingHeader::new("Сторонние компоненты и лицензии").id_salt("about_licences").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                theme::section(ui, "Шрифт");
                ui.label("Fira Sans — SIL Open Font License 1.1");
                egui::CollapsingHeader::new("Текст лицензии шрифта").id_salt("about_font").show(ui, |ui| {
                    ui.label(egui::RichText::new(FONT_LICENSE).size(11.0).color(TEXT_DIM));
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
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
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
    }
    if s.start {
        if (ctx.zoom_factor() - settings.ui_scale).abs() > 1e-3 {
            ctx.set_zoom_factor(settings.ui_scale);
        }
        let rects = theme::take_marks(&ctx);
        screen(&ctx, u, &mut st, &mut s, &mut actions, &loader, &loaded, &settings, &paths);
        u.over_ui = true;
        u.typing = ctx.egui_wants_keyboard_input();
        let zoom = ctx.zoom_factor();
        actions.ui_report = serde_json::json!({
            "screen": "start",
            "recent": s.recent.len(),
            "error": s.error,
            "about": s.about,
            "asking": s.confirm.is_some(),
            "drop_hover": s.drop_hover.as_ref().map(|p| p.display().to_string()),
            "rects": rects.iter().map(|(n, r)| (n.clone(), serde_json::json!([r.min.x * zoom, r.min.y * zoom, r.max.x * zoom, r.max.y * zoom]))).collect::<serde_json::Map<String, serde_json::Value>>(),
        });
    }
    let map = ed.as_ref().and_then(|e| e.doc.path.file_name().map(|n| n.to_string_lossy().to_string()));
    confirm(&ctx, &s, &mut actions, map.as_deref());
    about(&ctx, &mut s);
    drop_overlay(&ctx, &s);
    Ok(())
}

/// «Файл» in the menu bar of the editor.
pub fn file_menu(ui: &mut egui::Ui, actions: &mut Actions, s: &mut Session, settings: &Settings, ready: bool, wf: bool) {
    let m = ui.menu_button("Файл", |ui| {
        ui.set_min_width(280.0);
        let item = |ui: &mut egui::Ui, c: Cmd, text: &str, enabled: bool| -> bool {
            let r = ui.add_enabled(enabled, egui::Button::new(text).shortcut_text(cmds::keys_text(c, settings)));
            theme::mark(ui.ctx(), format!("file:{}", cmds::def(c).id), r.rect);
            r.clicked()
        };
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
            None => "сохранено".into(),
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
