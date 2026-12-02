//! The card of the build tool and the hint next to the cursor.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::theme;
use crate::build::{BuildUi, Kind, OPENINGS, Slot, UNITS_PER_M};
use crate::faces::FaceUi;
use crate::icons::{Icon, IconSet};
use crate::vfs::Vfs;

/// Width of the name column: every row of the card starts its value at the same place.
const LABEL_W: f32 = 96.0;
const ROW_H: f32 = 24.0;
const CHIP_GAP: f32 = 4.0;

/// Metres for the card: two decimals in the field, short ones on the ready values.
fn metres(u: f64) -> String {
    format!("{:.2} м", u / UNITS_PER_M).replace('.', ",")
}

/// The offer to rebuild walls an older version wrote, once after the map opens; «Не сейчас» leaves it in
/// «Проблемы».
pub fn heal_offer(ctx: &egui::Context, b: &mut BuildUi) {
    let Some(text) = b.heal_offer.clone() else { return };
    if b.heal_later {
        return;
    }
    egui::Window::new("Стены от старой версии").id(egui::Id::new("heal_offer")).constrain_to(theme::work_rect()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_TOP, [0.0, 56.0]).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(text);
        ui.label(theme::faint("Стены пересоберутся по своим рецептам: куски вокруг проёмов встанут вровень, без щелей и ступенек. Ctrl+Z вернёт всё одним шагом."));
        ui.horizontal(|ui| {
            let r = ui.button("Выровнять все");
            theme::mark(ui.ctx(), "heal:yes", r.rect);
            if r.clicked() {
                b.heal_now = true;
            }
            let r = ui.button("Не сейчас").on_hover_text("Предложение останется в «Проблемах»");
            theme::mark(ui.ctx(), "heal:later", r.rect);
            if r.clicked() {
                b.heal_later = true;
            }
        });
    });
}

fn metres_short(u: f64) -> String {
    let m = u / UNITS_PER_M;
    let t = if m.abs() < 1.0 { format!("{m:.2}") } else { format!("{m:.1}") };
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
    format!("{} м", t.replace('.', ","))
}

/// «2,7», «2.7 м» or «144 ед.» typed into a field, in engine units.
fn parse_len(s: &str) -> Option<f64> {
    let t = s.trim().replace(',', ".");
    if let Some(u) = t.strip_suffix("ед.").or_else(|| t.strip_suffix("ед")) {
        return u.trim().parse::<f64>().ok();
    }
    t.trim_end_matches('м').trim().parse::<f64>().ok().map(|m| m * UNITS_PER_M)
}

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Len,
    Deg,
}

/// The name of a row in its column, with what it means in the tooltip.
fn name_cell(ui: &mut egui::Ui, label: &str, tip: &str) {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(LABEL_W, ROW_H), egui::Sense::hover());
    let g = ui.painter().layout(label.to_string(), egui::FontId::proportional(13.0), theme::TEXT_DIM, LABEL_W - 6.0);
    ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, theme::TEXT_DIM);
    if !tip.is_empty() {
        resp.on_hover_text(tip);
    }
}

fn chip_text(x: f64, name: Option<&str>, unit: Unit) -> String {
    match (name, unit) {
        (Some(n), _) => n.to_string(),
        (None, Unit::Len) => metres_short(x),
        (None, Unit::Deg) => format!("{x:.0}°"),
    }
}

fn chips_width(ui: &egui::Ui, presets: &[(f64, Option<&str>)], unit: Unit) -> f32 {
    let pad = ui.spacing().button_padding.x * 2.0;
    presets.iter().map(|(x, n)| ui.painter().layout_no_wrap(chip_text(*x, *n, unit), egui::TextStyle::Button.resolve(ui.style()), theme::TEXT).size().x + pad + CHIP_GAP).sum()
}

/// Ready values as chips; true when one was taken.
fn value_chips(ui: &mut egui::Ui, mark: &str, v: &mut f64, presets: &[(f64, Option<&str>)], unit: Unit) -> bool {
    let mut took = false;
    ui.spacing_mut().item_spacing.x = CHIP_GAP;
    for (x, name) in presets {
        let r = ui.selectable_label((*v - *x).abs() < 0.01, chip_text(*x, *name, unit));
        let r = if name.is_some() && unit == Unit::Len { r.on_hover_text(metres(*x)) } else { r };
        theme::mark(ui.ctx(), format!("build:{mark}:{x}"), r.rect);
        if r.clicked() {
            *v = *x;
            took = true;
        }
    }
    took
}

/// A row with the value of its own: the name, the value (metres or degrees; engine units only in «Полный»
/// and in the tooltip), then ready values, which move under the value when the card is too narrow.
#[allow(clippy::too_many_arguments)]
fn num_row(ui: &mut egui::Ui, expert: bool, label: &str, tip: &str, mark: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, presets: &[(f64, Option<&str>)], unit: Unit) {
    ui.horizontal(|ui| {
        name_cell(ui, label, tip);
        ui.vertical(|ui| {
            let room = ui.available_width();
            let units = expert && unit == Unit::Len;
            let field_w = 72.0 + if units { 58.0 } else { 0.0 };
            let one_line = field_w + chips_width(ui, presets, unit) + 8.0 <= room;
            ui.horizontal(|ui| {
                let dv = egui::DragValue::new(v).range(range).speed(1.0);
                let dv = match unit {
                    Unit::Len => dv.custom_formatter(|n, _| metres(n)).custom_parser(parse_len),
                    Unit::Deg => dv.max_decimals(0).suffix("°"),
                };
                let r = ui.add_sized([72.0, ROW_H], dv);
                let r = if unit == Unit::Len { r.on_hover_text(format!("{} ед. движка. Тяните или впишите в метрах", crate::names::num(*v, 1))) } else { r };
                theme::mark(ui.ctx(), format!("build:{mark}"), r.rect);
                if units {
                    ui.add_sized([54.0, ROW_H], egui::Label::new(theme::faint(format!("{} ед.", crate::names::num(*v, 0)))));
                }
                if one_line {
                    ui.add_space(4.0);
                    value_chips(ui, mark, v, presets, unit);
                }
            });
            if !one_line && !presets.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    value_chips(ui, mark, v, presets, unit);
                });
            }
        });
    });
}

/// A switch with, while it is on, ready values for its size.
#[allow(clippy::too_many_arguments)]
fn toggle_row(ui: &mut egui::Ui, label: &str, tip: &str, mark: &str, on: &mut bool, size: Option<(&str, &mut f64, &[(f64, Option<&str>)])>) {
    ui.horizontal(|ui| {
        name_cell(ui, label, tip);
        let r = ui.add_sized([24.0, ROW_H], egui::Checkbox::without_text(on)).on_hover_text(tip);
        theme::mark(ui.ctx(), format!("build:{mark}"), r.rect);
        if let (true, Some((m, v, presets))) = (*on, size) {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                value_chips(ui, m, v, presets, Unit::Len);
            });
        }
    });
}

fn material_row(ui: &mut egui::Ui, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>, slot: Slot, label: &str, tip: &str) {
    let name = match slot {
        Slot::Out => b.mats.out.clone(),
        Slot::In => b.mats.inn.clone(),
        Slot::Edge => b.mats.edge.clone(),
        Slot::Floor => b.fm.clone(),
        Slot::Ceil => b.cm.clone(),
        Slot::Roof => b.mr.clone(),
        Slot::Under => b.mu.clone(),
        Slot::Stone => b.stone.clone(),
        Slot::StoneTop => b.stone_top.clone(),
    };
    ui.horizontal(|ui| {
        let side = 40.0;
        let tex = vfs.and_then(|v| f.thumb(ui.ctx(), v, &crate::vfs::normalize(&name)));
        let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
        match tex {
            Some(t) => {
                ui.painter().image(t, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                ui.painter().rect_filled(r, 3.0, theme::BG);
            }
        }
        let active = b.picking == Some(slot);
        ui.painter().rect_stroke(r, 3.0, egui::Stroke::new(if active { 2.0 } else { 1.0 }, if active || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        let mark = match slot {
            Slot::Out => "out",
            Slot::In => "in",
            Slot::Edge => "edge",
            Slot::Floor => "floor",
            Slot::Ceil => "ceil",
            Slot::Roof => "roof",
            Slot::Under => "under",
            Slot::Stone => "stone",
            Slot::StoneTop => "stone_top",
        };
        theme::mark(ui.ctx(), format!("build:mat:{mark}"), r);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(label).size(13.0));
            let short = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
            ui.add(egui::Label::new(theme::faint(short)).truncate());
        });
        if resp.on_hover_text(format!("{tip}\nЩелчок — выбрать другой материал")).clicked() {
            b.picking = Some(slot);
            f.target = true;
            f.browser = true;
        }
    });
}

/// A row of named choices.
fn chips(ui: &mut egui::Ui, label: &str, mark: &str, v: &mut usize, names: &[&str]) {
    ui.horizontal(|ui| {
        name_cell(ui, label, "");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = CHIP_GAP;
            for (k, n) in names.iter().enumerate() {
                let r = ui.selectable_label(*v == k, *n);
                theme::mark(ui.ctx(), format!("build:{mark}:{k}"), r.rect);
                if r.clicked() {
                    *v = k;
                }
            }
        });
    });
}

/// «Зубцы» with their height.
fn crenel_row(ui: &mut egui::Ui, b: &mut BuildUi) {
    let tip = "Зубцы по верху стены с наружной стороны; на толстой стене за ними остаётся проход";
    toggle_row(ui, "Зубцы", tip, "crenel", &mut b.crenel, Some(("crenel_h", &mut b.crenel_h, &[(16.0, None), (24.0, None), (32.0, None)])));
}

/// «Цоколь» with its height.
fn plinth_row(ui: &mut egui::Ui, b: &mut BuildUi) {
    let tip = "Каменное основание под стенами на голой земле: верх над самой высокой землёй, низ под самой низкой, пол не тонет и щелей нет. Без него стены режут грани земли, и швов карты уходит вчетверо больше.";
    toggle_row(ui, "Цоколь", tip, "plinth", &mut b.plinth, Some(("plinth_h", &mut b.plinth_h, &[(8.0, None), (16.0, None)])));
}

/// A small plan of a house: its outline split into rooms, with the front door marked.
fn plan_tile(ui: &mut egui::Ui, l: f64, d: f64, rooms: usize, on: bool, mark: &str, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(64.0, 52.0), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if on { theme::SURFACE_HI } else { theme::BG });
    p.rect_stroke(r, 4.0, egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
    // the largest house fills the tile; smaller ones keep their scale against it
    let s = 52.0 / 512.0;
    let (w, h) = ((l * s) as f32, (d * s) as f32);
    let box_ = egui::Rect::from_center_size(r.center() - egui::vec2(0.0, 2.0), egui::vec2(w, h));
    let ink = egui::Stroke::new(1.5, if on { theme::TEXT } else { theme::TEXT_DIM });
    p.rect_stroke(box_, 0.0, ink, egui::StrokeKind::Middle);
    for i in 1..rooms {
        let x = box_.left() + box_.width() * i as f32 / rooms as f32;
        p.line_segment([egui::pos2(x, box_.top()), egui::pos2(x, box_.bottom())], ink);
    }
    // the front door on the long side, in the middle room
    let k = rooms / 2;
    let dx = box_.left() + box_.width() * (k as f32 + 0.5) / rooms as f32;
    p.line_segment([egui::pos2(dx - 3.0, box_.bottom()), egui::pos2(dx + 3.0, box_.bottom())], egui::Stroke::new(3.0, theme::ACCENT));
    theme::mark(ui.ctx(), mark.to_string(), r);
    resp.on_hover_text(tip)
}

/// «Дом целиком»: size and rooms from pictures, the roof, leaves on doors and windows.
fn house_card(ui: &mut egui::Ui, b: &mut BuildUi) {
    use crate::build::house::{SIZES, max_rooms};
    ui.label(theme::dim("Размер"));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (k, (code, name, l, d)) in SIZES.iter().enumerate() {
            let tip = format!("{name}: {} × {} м", format!("{:.1}", l / UNITS_PER_M).replace('.', ","), format!("{:.1}", d / UNITS_PER_M).replace('.', ","));
            if plan_tile(ui, *l, *d, 1, b.house_size == k, &format!("build:house_size:{code}"), &tip).clicked() {
                b.house_size = k;
            }
        }
    });
    let most = max_rooms(b.house_size);
    b.house_rooms = b.house_rooms.clamp(1, most);
    let (_, name, l, d) = SIZES[b.house_size.min(SIZES.len() - 1)];
    ui.label(theme::faint(format!("{name} · {} × {} м", format!("{:.1}", l / UNITS_PER_M).replace('.', ","), format!("{:.1}", d / UNITS_PER_M).replace('.', ","))));
    ui.label(theme::dim("Комнаты"));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for n in 1..=most {
            let tip = format!("{n} {}, двери между ними", crate::names::plural(n, "комната", "комнаты", "комнат"));
            if plan_tile(ui, l, d, n, b.house_rooms == n, &format!("build:house_rooms:{n}"), &tip).clicked() {
                b.house_rooms = n;
            }
        }
    });
    chips(ui, "Крыша", "roof", &mut b.roof_shape, &crate::build::roof::SHAPES.iter().map(|s| s.1).collect::<Vec<_>>());
    let r = ui.checkbox(&mut b.house_leaf, "Двери и ставни").on_hover_text("В проёмы встанут модели двери и ставней");
    theme::mark(ui.ctx(), "build:house_leaf", r.rect);
    ui.label(theme::faint("Щелчок ставит дом целиком одним шагом, Ctrl+Z убирает его. R поворачивает дверь в другую сторону. Потом любую стену, проём или крышу меняет «Править»."));
}

/// The browser picked a material for the card.
pub fn take_pick(b: &mut BuildUi, f: &mut FaceUi) {
    if !f.browser && f.target {
        f.target = false;
        b.picking = None;
    }
    let Some(n) = f.picked.take() else { return };
    match b.picking.take() {
        Some(Slot::Out) => b.mats.out = n,
        Some(Slot::In) => b.mats.inn = n,
        Some(Slot::Edge) => b.mats.edge = n,
        Some(Slot::Floor) => b.fm = n,
        Some(Slot::Ceil) => b.cm = n,
        Some(Slot::Roof) => b.mr = n,
        Some(Slot::Under) => b.mu = n,
        Some(Slot::Stone) => b.stone = n,
        Some(Slot::StoneTop) => b.stone_top = n,
        None => {}
    }
}

/// The card's line about the map's t-junction budget, and whether it is short.
pub fn seams_line(used: Option<f64>) -> Option<(String, bool)> {
    use crate::build::{SEAM_LIMIT, SEAM_ROOF, SEAM_ROOM};
    use crate::names::plural;
    let used = used?;
    let left = (SEAM_LIMIT - used).max(0.0) as usize;
    let pct = format!("{:.1}", used / SEAM_LIMIT * 100.0).replace('.', ",");
    if left < SEAM_ROOM {
        return Some((format!("Швы карты {pct} %: комнаты и крыши не поместятся"), true));
    }
    let n_room = left / SEAM_ROOM;
    let n_roof = left / SEAM_ROOF;
    let rooms = format!("{n_room} {}", plural(n_room, "комнату", "комнаты", "комнат"));
    let roofs = if n_roof == 0 { "ни одной крыши".to_string() } else { format!("{n_roof} {}", plural(n_roof, "крышу", "крыши", "крыш")) };
    Some((format!("Швы карты {pct} %: ещё ~{rooms} или {roofs}"), n_roof < 2))
}

/// The seam line as the card shows it: with the plinth off a wall or room on the ground also names its cost.
pub fn card_seams(b: &BuildUi) -> Option<(String, bool)> {
    let bare = !b.plinth && b.level.is_none() && matches!(b.kind, Kind::Wall | Kind::Room);
    let cost = bare.then(|| {
        use crate::build::{SEAM_GROUND, SEAM_WALL};
        if b.kind == Kind::Room { 4 * (SEAM_WALL + SEAM_GROUND) + 2 * SEAM_WALL } else { SEAM_WALL + SEAM_GROUND }
    });
    match (seams_line(b.seams), cost) {
        (Some((line, short)), Some(n)) => Some((format!("{line}; без цоколя: около {n} швов"), short)),
        (Some(l), None) => Some(l),
        // the map was never built, so there is no budget to show, but the cost still is
        (None, Some(n)) => Some((format!("Без цоколя: около {n} швов карты"), false)),
        (None, None) => None,
    }
}

pub fn card(ui: &mut egui::Ui, set: &IconSet, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>) {
    let frame = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        theme::section(ui, "Строить");
        let kinds = [
            (Icon::BuildRoom, Kind::House.name(), "Готовый дом: размер и комнаты на выбор, потом всё правится"),
            (Icon::BuildWall, Kind::Wall.name(), "Тяните по земле — стена; щелчками — цепочка стен"),
            (Icon::BuildRoom, Kind::Room.name(), "Тяните прямоугольник — четыре стены, пол и потолок разом"),
            (Icon::BuildFloor, Kind::Floor.name(), "Щелчок внутри стен — пол на всю комнату; тяните — прямоугольник"),
            (Icon::BuildCeiling, Kind::Ceiling.name(), "Щелчок внутри стен — потолок под их верхом; тяните — прямоугольник"),
            (Icon::BuildOpening, Kind::Opening.name(), "Дверь, окно, арка или ворота в построенной стене"),
            (Icon::BuildRoof, Kind::Roof.name(), "Щелчок по комнате — крыша на её стены; две комнаты буквой Г или Т получают одну крышу"),
            (Icon::BuildStairs, Kind::Stairs.name(), "Тяните от низа к верху — прямая лестница на этаж; к двери — до её порога"),
            (Icon::BuildFence, Kind::Fence.name(), "Тяните по земле — жерди или частокол"),
            (Icon::BuildFound, Kind::Found.name(), "Тяните прямоугольник — каменное основание, стены встанут на него"),
            (Icon::BuildFound, Kind::Tower.name(), "Нажмите в середине и тяните к краю — круглая или квадратная башня"),
            (Icon::BuildStairs, Kind::Ramp.name(), "Тяните от низа к верху — наклонный клин: пандус, откос"),
            (Icon::BuildOpening, Kind::Arch.name(), "Тяните поперёк прохода — арка на двух опорах"),
            (Icon::Select, Kind::Edit.name(), "Щелчок по постройке — её маркеры и значения на карточке"),
        ];
        let cur = Kind::ALL.iter().position(|k| *k == b.kind).unwrap_or(0);
        // rows of three keep the card as narrow as the other cards
        let mut picked = None;
        for (row, items) in kinds.chunks(3).enumerate() {
            let here = cur.checked_sub(row * 3).filter(|c| *c < items.len()).unwrap_or(usize::MAX);
            if let Some(k) = theme::segmented(ui, set, items, here) {
                picked = Some(row * 3 + k);
            }
        }
        if let Some(k) = picked {
            b.set_kind(Kind::ALL[k]);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::dim("Ещё:"));
            let r = theme::chip(ui, set, Some(Icon::BuildStairs), "Приставная лестница", None, false).on_hover_text("Лестница, по которой лезут вверх по стене: на крышу, на стену замка, на площадку");
            theme::mark(ui.ctx(), "build:ladder", r.rect);
            if super::cutout::taken(&r) {
                b.want_ladder = true;
            }
        });
        if let Some((line, short)) = card_seams(b) {
            let r = ui.label(if short { egui::RichText::new(line).color(theme::WARN) } else { theme::faint(line) }).on_hover_text(
                "Проёмы, лестницы, ограды — почти даром.\nОценка по последней сборке карты и постройкам с тех пор. Т-образные стыки граней латаются индексами (лумп 39, предел 65 536); при переполнении vbsp бросает их латать, и в игре видны щели, поэтому сверх запаса «Строить» не строит.",
            );
            theme::mark(ui.ctx(), "build:seams", r.rect);
        }
        ui.add_space(6.0);
        let editing = b.kind == Kind::Edit;
        if editing {
            if let (None, Some((_, why))) = (&b.sel, b.plain.clone()) {
                ui.label(egui::RichText::new("Простой брусок").size(14.0).strong());
                let r = ui.add_enabled(why.is_none(), egui::Button::new("Считать стеной")).on_hover_text("Брусок станет стеной «Строить»: с маркерами, проёмами и стыками");
                theme::mark(ui.ctx(), "build:adopt", r.rect);
                if r.clicked() {
                    b.adopt = true;
                }
                if let Some(w) = why {
                    ui.label(theme::faint(format!("Нельзя: {w}.")));
                }
                return;
            }
            let Some(s) = b.sel.clone() else {
                ui.label(theme::faint("Щёлкните по стене, полу, крыше, лестнице или ограде: её маркеры встанут в окне, значения — сюда. Изменения сразу пишутся в постройку, Ctrl+Z отменяет."));
                return;
            };
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&s.label).size(14.0).strong());
                if s.group.is_some() {
                    ui.label(theme::faint("· часть комнаты"));
                }
            });
            if s.group.is_some() && !matches!(s.view, Kind::Stairs | Kind::Fence) {
                ui.horizontal(|ui| {
                    for (room, t, m) in [(false, "Эта часть", "build:edit_part"), (true, "Вся комната", "build:edit_room")] {
                        let r = ui.selectable_label(s.room == room, t);
                        theme::mark(ui.ctx(), m, r.rect);
                        if r.clicked() && s.room != room {
                            if let Some(x) = b.sel.as_mut() {
                                x.room = room;
                                x.reload = true;
                            }
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                let r = ui.button("Убрать").on_hover_text("Delete");
                theme::mark(ui.ctx(), "build:edit_delete", r.rect);
                if r.clicked() {
                    if let Some(x) = b.sel.as_mut() {
                        x.delete = true;
                    }
                }
                if s.group.is_some() {
                    let r = ui.button("Копия дома").on_hover_text("Весь дом с комнатами, крышами и лестницами идёт за указателем: R поворачивает, щелчок ставит");
                    theme::mark(ui.ctx(), "build:copy_house", r.rect);
                    if r.clicked() {
                        if let Some(x) = b.sel.as_mut() {
                            x.copy = true;
                        }
                    }
                }
            });
            if s.has_found && s.view != Kind::Found {
                let r = theme::chip(ui, set, Some(Icon::Unplinth), "Отвязать цоколь", None, false).on_hover_text("Цоколь станет отдельным фундаментом: стены на нём стоят, но двигать их можно без него");
                theme::mark(ui.ctx(), "build:unplinth", r.rect);
                if r.clicked() {
                    if let Some(x) = b.sel.as_mut() {
                        x.unlink = true;
                    }
                }
            }
            if s.room && s.tower {
                ui.add_space(4.0);
                chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
                let expert = b.expert;
                num_row(ui, expert, "Радиус", "От середины башни до наружной стороны стены", "tower_r", &mut b.tower_r, 32.0..=1024.0, &[(64.0, None), (96.0, None), (128.0, None), (192.0, None)], Unit::Len);
            }
            if matches!(s.view, Kind::Wall | Kind::Room) {
                crenel_row(ui, b);
            }
            if b.expert {
                if let Some(e) = b.ends.as_mut() {
                    ui.add_space(4.0);
                    theme::section(ui, "Точно");
                    egui::Grid::new("build_ends").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
                        for (k, name) in [(0, "a"), (1, "b")] {
                            ui.label(name.to_uppercase());
                            for (c, axis) in [(0, "x"), (1, "y")] {
                                let r = ui.add(egui::DragValue::new(&mut e[k][c]).speed(1.0).max_decimals(3).prefix(format!("{axis} ")));
                                theme::mark(ui.ctx(), format!("build:end:{name}:{axis}"), r.rect);
                            }
                            ui.end_row();
                        }
                    });
                    ui.label(theme::faint("Концы в единицах карты; стыки с соседями пересоберутся."));
                }
            }
            ui.add_space(4.0);
        }
        let view = b.view_kind();
        let expert = b.expert;
        if view == Kind::Opening {
            ui.horizontal(|ui| {
                name_cell(ui, "Что", "");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = CHIP_GAP;
                    for (k, p) in OPENINGS.iter().enumerate() {
                        let r = ui.selectable_label(b.op_kind == k, p.1);
                        theme::mark(ui.ctx(), format!("build:op:{}", p.0), r.rect);
                        if r.clicked() {
                            b.op_kind = k;
                            (b.op_w, b.op_h, b.op_z0, b.op_arch) = (p.2, p.3, p.4, p.5);
                        }
                    }
                });
            });
            theme::section(ui, "Размер");
            let hatch = "Над полом или потолком — люк: «Ширина» поперёк, «Высота» вдоль";
            num_row(ui, expert, "Ширина", hatch, "op_w", &mut b.op_w, 8.0..=512.0, &[(40.0, None), (56.0, None), (64.0, None), (128.0, None)], Unit::Len);
            num_row(ui, expert, "Высота", "Игрок ростом 1,4 м (72 ед.): дверь ниже 1,5 м он не пройдёт", "op_h", &mut b.op_h, 8.0..=512.0, &[(48.0, None), (96.0, None), (112.0, None), (128.0, None)], Unit::Len);
            num_row(ui, expert, "От пола", "Низ проёма над полом; у двери — 0", "op_z0", &mut b.op_z0, 0.0..=512.0, &[(0.0, Some("дверь")), (32.0, None), (48.0, None), (64.0, None)], Unit::Len);
            theme::section(ui, "Вид");
            toggle_row(ui, "Полукруглый верх", "Верх проёма аркой", "op_arch", &mut b.op_arch, None);
            let has = crate::build::leaf::model_for(OPENINGS[b.op_kind.min(OPENINGS.len() - 1)].0).is_some();
            ui.add_enabled_ui(has, |ui| {
                toggle_row(ui, "Со створкой", "Модель двери, ставня или створки ворот; проём берёт её размер", "op_leaf", &mut b.op_leaf, None);
            });
            ui.add_space(4.0);
            ui.label(theme::faint("Откосы проёма берут материал торца стены. Лестница на этаж прорезает потолок над собой сама."));
        }
        let walls = matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch);
        let floor = b.floor_h();
        let floor_tip = format!("«на этаж» — высота стены, {}", metres_short(floor));
        match view {
            Kind::Roof => {
                chips(ui, "Форма", "roof", &mut b.roof_shape, &crate::build::roof::SHAPES.iter().map(|s| s.1).collect::<Vec<_>>());
                theme::section(ui, "Размер");
                num_row(ui, expert, "Уклон", "Наклон скатов", "pitch", &mut b.pitch, 5.0..=75.0, &[(25.0, None), (35.0, None), (40.0, None), (45.0, None), (55.0, None)], Unit::Deg);
                num_row(ui, expert, "Свес", "Насколько скат выходит за стену", "over", &mut b.over, 0.0..=128.0, &[(0.0, Some("нет")), (8.0, None), (16.0, None), (32.0, None)], Unit::Len);
                theme::section(ui, "Вид");
                toggle_row(ui, "Фронтоны", "Заложить треугольники под скатами на торцах", "gables", &mut b.gables, None);
                chips(ui, "Под крышей", "attic", &mut b.attic, &crate::build::attic::ATTICS.iter().map(|s| s.1).collect::<Vec<_>>());
                ui.label(theme::faint(match b.attic {
                    1 => "Закрыто: внутрь никто не ходит, изнутри ничего не рисуется — карта на это не тратится.",
                    2 => "Открыто до крыши: потолка нет, комната поднимается до скатов, фронтоны закрывают торцы.",
                    _ => "Чердак: потолок комнаты — его пол, внутри всё нарисовано.",
                }));
                ui.add_space(4.0);
                ui.label(theme::faint("Крыша встаёт на верх стен комнаты; две комнаты буквой Г или Т одной высоты получают одну крышу; крыша, уже стоящая на соседней комнате, разрастается на обе. R поворачивает конёк."));
                return;
            }
            Kind::Stairs => {
                let tip = format!(
                    "Ступень до {}: игрок без прыжка шагает на {}. Лестница начинается с пола или фундамента под первой ступенью. {floor_tip}",
                    metres_short(crate::build::site::RISER),
                    metres_short(crate::build::site::ENGINE_STEP)
                );
                theme::section(ui, "Размер");
                num_row(ui, expert, "Подъём", &tip, "rise", &mut b.rise, 8.0..=1024.0, &[(48.0, None), (96.0, None), (floor, Some("на этаж"))], Unit::Len);
                num_row(ui, expert, "Ширина", "", "stair_w", &mut b.stair_w, 16.0..=512.0, &[(32.0, None), (48.0, None), (64.0, None), (96.0, None)], Unit::Len);
                ui.add_space(4.0);
                ui.label(theme::faint("Тяните от низа к верху; к двери — до её порога."));
                return;
            }
            Kind::Fence => {
                chips(ui, "Вид", "fence", &mut b.fence_kind, &crate::build::site::FENCES.iter().map(|s| s.1).collect::<Vec<_>>());
                theme::section(ui, "Размер");
                num_row(ui, expert, "Высота", "Столбы и колья уходят под самую низкую землю", "fence_h", &mut b.fence_h, 16.0..=256.0, &[(32.0, None), (48.0, None), (64.0, None), (96.0, None)], Unit::Len);
                if !editing {
                    theme::section(ui, "Проход");
                    toggle_row(ui, "Калитка", "Щелчок по готовой ограде — проход в ней; щелчок по проходу — заделать", "fence_gate", &mut b.fence_gate, None);
                    if b.fence_gate {
                        b.draw = None;
                    }
                }
                ui.add_space(4.0);
                ui.label(theme::faint("Щелчками — ограда вокруг двора; щелчок по первому столбу замыкает её."));
                return;
            }
            Kind::House if !editing => {
                house_card(ui, b);
                return;
            }
            Kind::Ramp => {
                theme::section(ui, "Размер");
                num_row(ui, expert, "Подъём", &format!("Игрок стоит на склоне до 45°; круче — съезжает. {floor_tip}"), "ramp_rise", &mut b.ramp_rise, 4.0..=1024.0, &[(16.0, None), (32.0, None), (48.0, None), (96.0, None), (floor, Some("на этаж"))], Unit::Len);
                num_row(ui, expert, "Ширина", "", "ramp_w", &mut b.ramp_w, 8.0..=1024.0, &[(16.0, None), (32.0, None), (64.0, None), (128.0, None)], Unit::Len);
                ui.add_space(4.0);
                ui.label(theme::faint("Начатый на полу или фундаменте клин встаёт на его верх."));
                return;
            }
            Kind::Found => {
                theme::section(ui, "Размер");
                num_row(ui, expert, "Над землёй", "Верх — над самой высокой землёй под ним, низ — под самой низкой", "found_h", &mut b.found_h, 0.0..=256.0, &[(8.0, None), (16.0, None), (32.0, None), (48.0, None)], Unit::Len);
                ui.add_space(4.0);
                ui.label(theme::faint("Потом стены и комнаты встают на его верх."));
                return;
            }
            Kind::Opening => return,
            _ => {}
        }
        if view == Kind::Tower {
            chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
        }
        if walls || (view == Kind::Ceiling && !editing) {
            theme::section(ui, "Размер");
            let tip = if view == Kind::Ceiling { "Верх стен, под которым встаёт потолок" } else { "От земли или пола до верха стены" };
            num_row(ui, expert, "Высота", tip, "height", &mut b.height, 16.0..=1024.0, &[(128.0, None), (144.0, None), (176.0, None), (256.0, None)], Unit::Len);
        }
        if walls && !(editing && view == Kind::Room) {
            let thick = [(8.0, Some("доска")), (12.0, Some("сруб")), (16.0, Some("камень")), (32.0, Some("крепость")), (64.0, Some("с ходом"))];
            num_row(ui, expert, "Толщина", "«С ходом» — по верху можно ходить за зубцами", "thick", &mut b.thick, 2.0..=128.0, &thick, Unit::Len);
        }
        if view == Kind::Arch {
            num_row(ui, expert, "Опоры", "Ширина опор по бокам прохода", "arch_pier", &mut b.arch_pier, 8.0..=256.0, &[(16.0, None), (24.0, None), (32.0, None), (48.0, None)], Unit::Len);
        }
        if walls && !editing {
            theme::section(ui, "Низ");
            let slope = match (b.plinth, view) {
                (true, _) => "На склоне цоколь встаёт над самой высокой землёй под постройкой и уходит под самую низкую",
                (false, Kind::Room | Kind::Tower) => "На склоне пол встаёт по самой высокой земле под постройкой, стены уходят под самую низкую",
                (false, _) => "Низ стены уходит под самую низкую землю вдоль неё на эту глубину; верх ровный",
            };
            num_row(ui, expert, "В землю на", slope, "sink", &mut b.sink, 0.0..=256.0, &[(0.0, Some("нет")), (16.0, None), (48.0, None)], Unit::Len);
            plinth_row(ui, b);
        }
        if walls && !editing {
            theme::section(ui, "Верх");
            crenel_row(ui, b);
        }
        if editing {
            return;
        }
        match view {
            Kind::Room => {
                theme::section(ui, "Внутри");
                toggle_row(ui, "Пол", "Пол на всю комнату", "room_floor", &mut b.room_floor, None);
                toggle_row(ui, "Потолок", "Потолок под верхом стен", "room_ceiling", &mut b.room_ceiling, None);
                ui.add_space(4.0);
                ui.label(theme::faint("Стрелки на стенах двигают стену, остальное идёт следом."));
            }
            Kind::Tower => {
                theme::section(ui, "Внутри");
                toggle_row(ui, "Пол", "Пол внутри башни", "tower_floor", &mut b.tower_floor, None);
                toggle_row(ui, "Площадка", "Пол наверху, за зубцами; лестница внутри прорежет в нём люк сама", "tower_deck", &mut b.tower_deck, None);
                ui.add_space(4.0);
                ui.label(theme::faint("Дверь в башню — «Проём» по её стене."));
            }
            Kind::Arch => {
                ui.add_space(4.0);
                ui.label(theme::faint("Проход между опорами с полукруглым верхом; «Править» меняет его как стену с проёмом."));
            }
            Kind::Floor => {
                ui.label(theme::faint("Пол встаёт чуть выше основания стен (на 0,08 м); на земле уходит в неё на 0,23 м."));
            }
            Kind::Ceiling => {
                ui.add_space(4.0);
                ui.label(theme::faint("Потолок толщиной 0,15 м, верх чуть ниже верха стен — следующий этаж встаёт на стены."));
            }
            _ => {}
        }
    });
    let editing = b.kind == Kind::Edit;
    let view = b.view_kind();
    let (has_found, under) = b.sel.as_ref().map(|s| (s.has_found, s.under)).unwrap_or((false, false));
    if let (false, true, Some((_, d))) = (editing, matches!(view, Kind::House | Kind::Room | Kind::Tower), &b.steep) {
        let m = format!("{:.1}", d / crate::build::UNITS_PER_M).replace('.', ",");
        ui.add_space(8.0);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, "Склон");
            ui.label(theme::dim(format!("земля здесь падает на {m} м: снизу встанет высокий цоколь, к двери понадобится лестница")));
            let label = if view == Kind::House { "Выровнять площадку под дом" } else { "Выровнять площадку" };
            let r = ui.button(label).on_hover_text("Срезает склон сверху и подсыпает снизу, пока под постройкой не станет ровно. Ctrl+Z возвращает землю");
            theme::mark(ui.ctx(), "build:level_site", r.rect);
            if r.clicked() {
                b.level_site = true;
            }
        });
    }
    ui.add_space(8.0);
    if !editing {
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        theme::section(ui, "Уровень");
        let text = match b.level {
            None => "по земле: стена встаёт туда, где щёлкнули".to_string(),
            Some(z) => format!("этаж на высоте {}: на стенах и перекрытиях этой высоты; рядом с ними нет — на земле", metres_short(z)),
        };
        ui.label(theme::dim(text));
        ui.horizontal(|ui| {
            let up = ui.add(egui::Button::new("Этаж выше")).on_hover_text("Рабочий уровень — верх последней стены");
            theme::mark(ui.ctx(), "build:level_up", up.rect);
            if up.clicked() {
                b.level = Some(match (b.level, b.last_top) {
                    (None, Some(t)) => t,
                    (l, _) => l.or(b.last_base).unwrap_or(0.0) + b.height,
                });
                b.draw = None;
            }
            if b.level.is_some() {
                let down = ui.button("Этаж ниже");
                theme::mark(ui.ctx(), "build:level_down", down.rect);
                if down.clicked() {
                    b.level = b.level.map(|z| z - b.height);
                    b.draw = None;
                }
                let ground = ui.button("На землю");
                theme::mark(ui.ctx(), "build:level_ground", ground.rect);
                if ground.clicked() {
                    b.level = None;
                    b.draw = None;
                }
            }
        });
    });
    }
    ui.add_space(8.0);
    if view != Kind::Opening && !(editing && b.sel.is_none()) {
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            theme::section(ui, "Материал");
            match view {
                Kind::Stairs => {
                    material_row(ui, b, f, vfs, Slot::Floor, "Проступь", "Верх ступеней");
                    material_row(ui, b, f, vfs, Slot::Edge, "Бока", "Подступёнки и бока лестницы");
                }
                Kind::Ramp => {
                    material_row(ui, b, f, vfs, Slot::Floor, "Верх", "Наклонная грань: по ней ходят");
                    material_row(ui, b, f, vfs, Slot::Edge, "Бока", "Бока и высокий торец");
                }
                Kind::Fence => material_row(ui, b, f, vfs, Slot::Edge, "Дерево", "Столбы, жерди, колья"),
                Kind::Found => {
                    material_row(ui, b, f, vfs, Slot::StoneTop, "Верх", "По нему ходят и на нём стоят стены");
                    material_row(ui, b, f, vfs, Slot::Stone, "Бока", "Кладка основания");
                }
                _ => {}
            }
            let site = matches!(view, Kind::Stairs | Kind::Fence | Kind::Found | Kind::Ramp);
            if matches!(view, Kind::Roof | Kind::House) {
                material_row(ui, b, f, vfs, Slot::Roof, "Кровля", "Верх скатов: дранка, черепица, солома");
                material_row(ui, b, f, vfs, Slot::Under, "Изнанка", "Низ скатов, виден изнутри без потолка");
            }
            if matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch | Kind::House) {
                material_row(ui, b, f, vfs, Slot::Out, "Снаружи", "Лицевая сторона: справа, если смотреть вдоль стены от начала к концу");
                material_row(ui, b, f, vfs, Slot::In, "Внутри", "Сторона слева; у комнаты — внутри");
                if if editing { has_found } else { b.plinth } {
                    material_row(ui, b, f, vfs, Slot::Stone, "Цоколь", "Кладка цоколя; верх — как у фундамента");
                }
            }
            if !matches!(view, Kind::Wall | Kind::Roof | Kind::Arch) && !site {
                material_row(ui, b, f, vfs, Slot::Floor, "Пол", "Верх пола; у потолка — его верх, пол следующего этажа");
                if view != Kind::Floor || if editing { under } else { b.level.is_some() } {
                    material_row(ui, b, f, vfs, Slot::Ceil, "Потолок", "Низ потолка и низ пола на верхнем этаже");
                }
            }
            if !site {
                material_row(ui, b, f, vfs, Slot::Edge, "Торец и верх", "Открытые концы, верх стены, откосы проёмов, края пола");
            }
            if b.picking.is_some() {
                ui.colored_label(theme::ACCENT, "Выберите материал в окне «Материалы»");
            }
        });
    }
    ui.add_space(8.0);
    if let Some(e) = &b.error {
        ui.colored_label(theme::ERROR, e);
    }
    ui.label(theme::faint(&b.hint));
    ui.label(theme::faint("Ctrl — без привязки к сетке и углам · Ctrl+Z отменяет постройку целиком"));
}

/// The hint and the length next to the cursor, over the 3D view.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut b: ResMut<BuildUi>) {
    if u.tool != super::Tool::Build {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let zoom = u.zoom.max(0.1);
    // a working level left on sends every new part up into the air away from the ground: it stays in sight
    // in the corner of the view, with the way back down one click away
    if let (Some(z), Some(v)) = (b.level, u.view_rect) {
        let m = format!("{:.1}", z / crate::build::UNITS_PER_M).replace('.', ",");
        let at = egui::pos2(v.left() / zoom + 12.0, v.bottom() / zoom - 52.0);
        egui::Area::new(egui::Id::new("build_level_chip")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            theme::over_view_frame().inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(format!("этаж на высоте {m} м")).color(theme::TEXT));
                    let r = ui.button("На землю").on_hover_text("Новые стены и комнаты снова встают на землю");
                    theme::mark(ui.ctx(), "build:level_chip_ground", r.rect);
                    if r.clicked() {
                        b.level = None;
                        b.draw = None;
                    }
                });
            });
        });
    }
    if u.over_ui {
        return;
    }
    let Some(px) = b.cursor_px else { return };
    let at = egui::pos2(px.x / zoom + 18.0, px.y / zoom + 20.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("build_hint")));
    let mut lines: Vec<(String, egui::Color32, f32)> = Vec::new();
    if let Some(r) = &b.readout {
        lines.push((r.clone(), theme::TEXT, 14.0));
    }
    if let Some(e) = &b.error {
        lines.push((e.clone(), theme::ERROR, 12.5));
    }
    if !b.hint.is_empty() {
        lines.push((b.hint.clone(), theme::OVER_VIEW_DIM, 12.0));
    }
    let galleys: Vec<_> = lines.into_iter().map(|(t, c, size)| (painter.layout_no_wrap(t, egui::FontId::proportional(size), c), c)).collect();
    let w = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    // keep the label inside the 3D view: to the left of the cursor near the right edge
    let right = u.view_rect.map(|r| r.right() / zoom).unwrap_or(f32::MAX);
    let x = if at.x + w + 8.0 > right { (px.x / zoom - 18.0 - w).max(4.0) } else { at.x };
    let mut y = at.y;
    for (g, c) in galleys {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), g.size()).expand2(egui::vec2(6.0, 3.0));
        theme::over_view_box(&painter, r, 4.0);
        painter.galley(egui::pos2(x, y), g, c);
        y += r.height() + 2.0;
    }
}
