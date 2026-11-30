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

fn metres(u: f64) -> String {
    format!("{:.2} м", u / UNITS_PER_M).replace('.', ",")
}

/// A number dragged or typed, with ready values next to it so nothing needs typing.
fn number(ui: &mut egui::Ui, label: &str, mark: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, presets: &[(f64, &str)]) {
    ui.label(theme::dim(label));
    ui.horizontal(|ui| {
        let r = ui.add(egui::DragValue::new(v).range(range).speed(1.0).max_decimals(1).suffix(" ед."));
        theme::mark(ui.ctx(), format!("build:{mark}"), r.rect);
        ui.label(theme::faint(metres(*v)));
    });
    ui.end_row();
    ui.label("");
    // a wrapped row inside a Grid gets the height of one line and overlaps the next row
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (x, name) in presets {
            let on = (*v - *x).abs() < 0.01;
            let r = ui.selectable_label(on, *name);
            theme::mark(ui.ctx(), format!("build:{mark}:{x}"), r.rect);
            if r.clicked() {
                *v = *x;
            }
        }
    });
    ui.end_row();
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
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim(label));
        ui.spacing_mut().item_spacing.x = 4.0;
        for (k, n) in names.iter().enumerate() {
            let r = ui.selectable_label(*v == k, *n);
            theme::mark(ui.ctx(), format!("build:{mark}:{k}"), r.rect);
            if r.clicked() {
                *v = k;
            }
        }
    });
}

/// A row of ready values.
fn value_chips(ui: &mut egui::Ui, label: &str, mark: &str, v: &mut f64, values: &[(f64, &str)]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim(label));
        ui.spacing_mut().item_spacing.x = 4.0;
        for (x, n) in values {
            let r = ui.selectable_label((*v - *x).abs() < 0.01, *n);
            theme::mark(ui.ctx(), format!("build:{mark}:{x}"), r.rect);
            if r.clicked() {
                *v = *x;
            }
        }
    });
}

/// «Зубцы» with their height.
fn crenel_row(ui: &mut egui::Ui, b: &mut BuildUi) {
    ui.horizontal(|ui| {
        let r = ui.checkbox(&mut b.crenel, "Зубцы").on_hover_text("Зубцы по верху стены с наружной стороны; на толстой стене за ними остаётся проход");
        theme::mark(ui.ctx(), "build:crenel", r.rect);
        if b.crenel {
            for (v, t) in [(16.0, "16"), (24.0, "24"), (32.0, "32")] {
                let r = ui.selectable_label((b.crenel_h - v).abs() < 0.5, t);
                theme::mark(ui.ctx(), format!("build:crenel_h:{t}"), r.rect);
                if r.clicked() {
                    b.crenel_h = v;
                }
            }
        }
    });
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
        theme::section(ui, "Строить");
        let kinds = [
            (Icon::BuildRoom, Kind::House.name(), "Готовый дом: размер и комнаты на выбор, потом всё правится"),
            (Icon::BuildWall, Kind::Wall.name(), "Тяните по земле — стена; щелчками — цепочка стен"),
            (Icon::BuildRoom, Kind::Room.name(), "Тяните прямоугольник — четыре стены, пол и потолок разом"),
            (Icon::BuildFloor, Kind::Floor.name(), "Щелчок внутри стен — пол на всю комнату; тяните — прямоугольник"),
            (Icon::BuildCeiling, Kind::Ceiling.name(), "Щелчок внутри стен — потолок под их верхом; тяните — прямоугольник"),
            (Icon::BuildOpening, Kind::Opening.name(), "Дверь, окно, арка или ворота в построенной стене"),
            (Icon::BuildRoof, Kind::Roof.name(), "Щелчок по комнате — крыша на её стены; две комнаты буквой Г получают одну крышу"),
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
            b.kind = Kind::ALL[k];
            b.draw = None;
            b.grab = None;
            b.slide = None;
            b.sel = None;
            b.egrab = None;
            b.plain = None;
            b.copy = None;
        }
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
            if s.room && s.tower {
                ui.add_space(4.0);
                chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
                egui::Grid::new("build_tower_edit").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                    number(ui, "Радиус", "tower_r", &mut b.tower_r, 32.0..=1024.0, &[(64.0, "1,2 м"), (96.0, "1,8 м"), (128.0, "2,4 м"), (192.0, "3,7 м")]);
                });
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
        if view == Kind::Opening {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (k, p) in OPENINGS.iter().enumerate() {
                    let r = ui.selectable_label(b.op_kind == k, p.1);
                    theme::mark(ui.ctx(), format!("build:op:{}", p.0), r.rect);
                    if r.clicked() {
                        b.op_kind = k;
                        (b.op_w, b.op_h, b.op_z0, b.op_arch) = (p.2, p.3, p.4, p.5);
                    }
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("build_open").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
                number(ui, "Ширина", "op_w", &mut b.op_w, 8.0..=512.0, &[(40.0, "0,8 м"), (56.0, "1,1 м"), (64.0, "1,2 м"), (128.0, "2,4 м")]);
                number(ui, "Высота", "op_h", &mut b.op_h, 8.0..=512.0, &[(48.0, "0,9 м"), (96.0, "1,8 м"), (112.0, "2,1 м"), (128.0, "2,4 м")]);
                number(ui, "От пола", "op_z0", &mut b.op_z0, 0.0..=512.0, &[(0.0, "дверь"), (32.0, "0,6 м"), (48.0, "0,9 м"), (64.0, "1,2 м")]);
            });
            let r = ui.checkbox(&mut b.op_arch, "Полукруглый верх");
            theme::mark(ui.ctx(), "build:op_arch", r.rect);
            let has = crate::build::leaf::model_for(OPENINGS[b.op_kind.min(OPENINGS.len() - 1)].0).is_some();
            let r = ui.add_enabled(has, egui::Checkbox::new(&mut b.op_leaf, "Со створкой")).on_hover_text("Модель двери, ставня или створки ворот; проём берёт её размер");
            theme::mark(ui.ctx(), "build:op_leaf", r.rect);
            ui.label(theme::faint("Откосы проёма берут материал торца стены. Игрок — 72 ед. ростом и 32 шириной: двери ниже 80 он не пройдёт."));
            ui.label(theme::faint("Над полом или потолком — люк: «Ширина» поперёк, «Высота» вдоль. Лестница на этаж прорезает потолок над собой сама."));
        }
        let walls = matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch);
        if view == Kind::Tower {
            chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
            ui.horizontal(|ui| {
                let r = ui.checkbox(&mut b.tower_floor, "Пол");
                theme::mark(ui.ctx(), "build:tower_floor", r.rect);
                let r = ui.checkbox(&mut b.tower_deck, "Площадка наверху").on_hover_text("Пол наверху, за зубцами; лестница внутри прорежет в нём люк сама");
                theme::mark(ui.ctx(), "build:tower_deck", r.rect);
            });
        }
        if view == Kind::Arch {
            value_chips(ui, "Опоры", "arch_pier", &mut b.arch_pier, &[(16.0, "16"), (24.0, "24"), (32.0, "32"), (48.0, "48")]);
        }
        if view == Kind::Roof {
            chips(ui, "Форма", "roof", &mut b.roof_shape, &crate::build::roof::SHAPES.iter().map(|s| s.1).collect::<Vec<_>>());
            ui.add_space(4.0);
            let mut pitch = b.pitch;
            value_chips(ui, "Уклон", "pitch", &mut pitch, &[(25.0, "25°"), (35.0, "35°"), (40.0, "40°"), (45.0, "45°"), (55.0, "55°")]);
            b.pitch = pitch;
            value_chips(ui, "Свес", "over", &mut b.over, &[(0.0, "нет"), (8.0, "8"), (16.0, "16"), (32.0, "32")]);
            let r = ui.checkbox(&mut b.gables, "Заложить фронтоны");
            theme::mark(ui.ctx(), "build:gables", r.rect);
            ui.label(theme::faint("Крыша встаёт на верх стен комнаты. Две комнаты буквой Г одной высоты получают одну крышу: узкое крыло врезается в широкое (двускатная или плоская). R поворачивает конёк, у односкатной — низкую сторону, у буквы Г с равными крыльями — какое крыло идёт насквозь."));
            return;
        }
        if view == Kind::Stairs {
            let floor = b.height;
            value_chips(ui, "Подъём", "rise", &mut b.rise, &[(48.0, "48"), (96.0, "96"), (floor, "на этаж")]);
            value_chips(ui, "Ширина", "stair_w", &mut b.stair_w, &[(32.0, "32"), (48.0, "48"), (64.0, "64"), (96.0, "96")]);
            ui.label(theme::faint(format!(
                "Ступень до {:.0} ед.: игрок без прыжка шагает на {:.0} (sv_stepsize). Лестница начинается с пола или фундамента под первой ступенью.",
                crate::build::site::RISER,
                crate::build::site::ENGINE_STEP
            )));
            return;
        }
        if view == Kind::Fence {
            chips(ui, "Вид", "fence", &mut b.fence_kind, &crate::build::site::FENCES.iter().map(|s| s.1).collect::<Vec<_>>());
            value_chips(ui, "Высота", "fence_h", &mut b.fence_h, &[(32.0, "32"), (48.0, "48"), (64.0, "64"), (96.0, "96")]);
            if !editing {
                let r = ui.checkbox(&mut b.fence_gate, "Калитка").on_hover_text("Щелчок по готовой ограде — проход в ней; щелчок по проходу — заделать");
                theme::mark(ui.ctx(), "build:fence_gate", r.rect);
                if b.fence_gate {
                    b.draw = None;
                }
            }
            ui.label(theme::faint("Щелчками — ограда вокруг двора, щелчок по первому столбу замыкает её. Столбы и колья уходят под самую низкую землю."));
            return;
        }
        if view == Kind::House && !editing {
            house_card(ui, b);
            return;
        }
        if view == Kind::Ramp {
            let floor = b.height;
            value_chips(ui, "Подъём", "ramp_rise", &mut b.ramp_rise, &[(16.0, "16"), (32.0, "32"), (48.0, "48"), (96.0, "96"), (floor, "на этаж")]);
            value_chips(ui, "Ширина", "ramp_w", &mut b.ramp_w, &[(16.0, "16"), (32.0, "32"), (64.0, "64"), (128.0, "128")]);
            ui.label(theme::faint("Игрок стоит на склоне до 45°; круче — съезжает. Начатый на полу или фундаменте клин встаёт на его верх."));
            return;
        }
        if view == Kind::Found {
            value_chips(ui, "Над землёй", "found_h", &mut b.found_h, &[(8.0, "8"), (16.0, "16"), (32.0, "32"), (48.0, "48")]);
            ui.label(theme::faint("Верх — над самой высокой землёй под ним, низ — под самой низкой. Потом стены и комнаты встают на его верх."));
            return;
        }
        if view == Kind::Opening {
            return;
        }
        egui::Grid::new("build_nums").num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
            if walls || (view == Kind::Ceiling && !editing) {
                number(ui, "Высота", "height", &mut b.height, 16.0..=1024.0, &[(128.0, "2,4 м"), (144.0, "2,7 м"), (176.0, "3,4 м"), (256.0, "4,9 м")]);
            }
            if walls && !(editing && view == Kind::Room) {
                number(ui, "Толщина", "thick", &mut b.thick, 2.0..=128.0, &[(8.0, "доска"), (12.0, "сруб"), (16.0, "камень"), (32.0, "крепость"), (64.0, "с ходом")]);
            }
            if walls && !editing {
                number(ui, "В землю на", "sink", &mut b.sink, 0.0..=256.0, &[(0.0, "нет"), (16.0, "16"), (48.0, "48")]);
            }
        });
        if matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch) && !editing {
            crenel_row(ui, b);
        }
        if matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch) && !editing {
            ui.horizontal(|ui| {
                let r = ui.checkbox(&mut b.plinth, "Цоколь").on_hover_text(
                    "Каменное основание под стенами на голой земле: верх над самой высокой землёй, низ под самой низкой. Без него стены режут грани земли, и швов карты уходит вчетверо больше.",
                );
                theme::mark(ui.ctx(), "build:plinth", r.rect);
                if b.plinth {
                    for (v, t) in [(8.0, "8"), (16.0, "16")] {
                        let r = ui.selectable_label((b.plinth_h - v).abs() < 0.5, t);
                        theme::mark(ui.ctx(), format!("build:plinth_h:{t}"), r.rect);
                        if r.clicked() {
                            b.plinth_h = v;
                        }
                    }
                }
            });
            let slope = match (b.plinth, view) {
                (true, _) => "На склоне цоколь встаёт над самой высокой землёй под постройкой и уходит под самую низкую: пол не тонет, щелей под стенами нет.",
                (false, Kind::Room | Kind::Tower) => "На склоне пол встаёт по самой высокой земле под постройкой, стены уходят под самую низкую.",
                (false, _) => "На склоне стена стоит на земле там, откуда тянули, и уходит под самую низкую землю вдоль себя.",
            };
            let r = ui.label(theme::faint(slope));
            theme::mark(ui.ctx(), "build:slope", r.rect);
        }
        if editing {
            return;
        }
        match view {
            Kind::Wall => ui.label(theme::faint("Низ стены уходит под самую низкую землю вдоль неё на эту глубину; верх ровный.")),
            Kind::Room => {
                ui.horizontal(|ui| {
                    let r = ui.checkbox(&mut b.room_floor, "Пол");
                    theme::mark(ui.ctx(), "build:room_floor", r.rect);
                    let r = ui.checkbox(&mut b.room_ceiling, "Потолок");
                    theme::mark(ui.ctx(), "build:room_ceiling", r.rect);
                });
                ui.label(theme::faint("Стрелки на стенах двигают стену, остальное идёт следом."))
            }
            Kind::Tower => ui.label(theme::faint("Дверь в башню — «Проём» по её стене. Толстая стена «с ходом» — по верху можно ходить за зубцами.")),
            Kind::Arch => ui.label(theme::faint("Проход между опорами с полукруглым верхом; «Править» меняет его как стену с проёмом.")),
            Kind::Floor => ui.label(theme::faint("Пол встаёт на 4 ед. выше основания стен; на земле уходит в неё на 12.")),
            Kind::Ceiling => ui.label(theme::faint("Потолок толщиной 8 ед., верх на 1 ед. ниже верха стен — следующий этаж встаёт на стены.")),
            _ => ui.label(""),
        };
    });
    let editing = b.kind == Kind::Edit;
    let view = b.view_kind();
    let (has_found, under) = b.sel.as_ref().map(|s| (s.has_found, s.under)).unwrap_or((false, false));
    if let (false, true, Some((_, d))) = (editing, matches!(view, Kind::House | Kind::Room | Kind::Tower), &b.steep) {
        let m = format!("{:.1}", d / crate::build::UNITS_PER_M).replace('.', ",");
        ui.add_space(8.0);
        frame.show(ui, |ui| {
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
        theme::section(ui, "Уровень");
        let text = match b.level {
            None => "по земле: стена встаёт туда, где щёлкнули".to_string(),
            Some(z) => format!("этаж на высоте {z:.0} ед.: на стенах и перекрытиях этой высоты; рядом с ними нет — на земле"),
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
            egui::Frame::new().fill(egui::Color32::from_black_alpha(190)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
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
        lines.push((b.hint.clone(), theme::TEXT_DIM, 12.0));
    }
    let galleys: Vec<_> = lines.into_iter().map(|(t, c, size)| (painter.layout_no_wrap(t, egui::FontId::proportional(size), c), c)).collect();
    let w = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    // keep the label inside the 3D view: to the left of the cursor near the right edge
    let right = u.view_rect.map(|r| r.right() / zoom).unwrap_or(f32::MAX);
    let x = if at.x + w + 8.0 > right { (px.x / zoom - 18.0 - w).max(4.0) } else { at.x };
    let mut y = at.y;
    for (g, c) in galleys {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), g.size()).expand2(egui::vec2(6.0, 3.0));
        painter.rect_filled(r, 4.0, egui::Color32::from_black_alpha(170));
        painter.galley(egui::pos2(x, y), g, c);
        y += r.height() + 2.0;
    }
}
