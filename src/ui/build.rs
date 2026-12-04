//! The card of the build tool and the hint next to the cursor.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::UiState;
use super::prop;
use super::theme;
use crate::build::{BuildUi, Kind, OPENINGS, Slot, UNITS_PER_M};
use crate::faces::FaceUi;
use crate::icons::{Icon, IconSet};
use crate::vfs::Vfs;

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
        ui.label(theme::faint(crate::cmds::fill("Стены пересоберутся по своим рецептам: куски вокруг проёмов встанут вровень, без щелей и ступенек. {key:edit.undo} вернёт всё одним шагом.")));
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

#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Len,
    Deg,
}

fn chip_text(x: f64, name: Option<&str>, unit: Unit) -> String {
    match (name, unit) {
        (Some(n), _) => n.to_string(),
        (None, Unit::Len) => metres_short(x),
        (None, Unit::Deg) => format!("{x:.0}°"),
    }
}

/// Ready values of a row; a named one says its size on hover.
fn ready_values(ui: &mut egui::Ui, mark: &str, v: &mut f64, presets: &[(f64, Option<&str>)], unit: Unit) -> bool {
    let items: Vec<(f64, String, Option<String>)> = presets.iter().map(|(x, n)| (*x, chip_text(*x, *n, unit), n.filter(|_| unit == Unit::Len).map(|_| metres(*x)))).collect();
    prop::presets(ui, mark, &format!("build:{mark}"), v, &items)
}

/// A row with a value of its own: the name, the value (metres or degrees; engine units quiet beside it only in
/// «Полный» and in the tooltip), and under it the ready values.
#[allow(clippy::too_many_arguments)]
fn num_row(ui: &mut egui::Ui, expert: bool, label: &str, tip: &str, mark: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, presets: &[(f64, Option<&str>)], unit: Unit) {
    prop::row(ui, label, tip, |ui| {
        let pu = match unit {
            Unit::Len => prop::Unit::Metres,
            Unit::Deg => prop::Unit::Degrees,
        };
        prop::field(ui, &format!("build:{mark}"), v, range, 1.0, pu, expert && unit == Unit::Len);
        if !presets.is_empty() {
            ready_values(ui, mark, v, presets, unit);
        }
    });
}

/// A switch with, under it, ready values for its size; greyed while it is off.
fn toggle_row(ui: &mut egui::Ui, label: &str, tip: &str, mark: &str, on: &mut bool, size: Option<(&str, &mut f64, &[(f64, Option<&str>)])>) {
    let tip = crate::cmds::fill(tip);
    let tip = tip.as_str();
    prop::row(ui, label, tip, |ui| {
        prop::switch(ui, &format!("build:{mark}"), on, tip);
        if let Some((m, v, presets)) = size {
            let on = *on;
            prop::dependent(ui, on, |ui| ready_values(ui, m, v, presets, Unit::Len));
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
    let active = b.picking == Some(slot);
    let clicked = prop::row(ui, label, tip, |ui| {
        // the whole value is the button: the picture and the material's name
        let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
        let p = ui.painter();
        if resp.hovered() || active {
            p.rect_filled(r, 4.0, theme::SURFACE_HI);
        }
        let thumb = egui::Rect::from_min_size(r.min + egui::vec2(2.0, 2.0), egui::vec2(26.0, 26.0));
        match vfs.and_then(|v| f.thumb(ui.ctx(), v, &crate::vfs::normalize(&name))) {
            Some(t) => {
                p.image(t, thumb, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                p.rect_filled(thumb, 3.0, theme::BG);
            }
        }
        p.rect_stroke(thumb, 3.0, egui::Stroke::new(if active { 2.0 } else { 1.0 }, if active || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        // a name too long for the column ends in «…»
        let short = name.rsplit('/').next().unwrap_or(&name).to_lowercase();
        let mut job = egui::text::LayoutJob::simple_singleline(short, egui::FontId::proportional(12.5), theme::TEXT);
        job.wrap = egui::text::TextWrapping::truncate_at_width((r.right() - thumb.right() - 12.0).max(10.0));
        let g = p.layout_job(job);
        p.galley(egui::pos2(thumb.right() + 8.0, r.center().y - g.size().y / 2.0), g, theme::TEXT);
        theme::mark(ui.ctx(), format!("build:mat:{mark}"), r);
        resp.on_hover_text(format!("{tip}\n{name}\nНажмите — выбрать другой материал")).clicked()
    });
    if clicked {
        b.picking = Some(slot);
        f.target = true;
        f.browser = true;
    }
}

/// A row of named choices.
fn chips(ui: &mut egui::Ui, label: &str, mark: &str, v: &mut usize, names: &[&str]) {
    prop::row(ui, label, "", |ui| {
        let cells: Vec<prop::Cell> = names.iter().enumerate().map(|(k, n)| prop::Cell::new(*n, format!("build:{mark}:{k}"))).collect();
        if let Some(k) = prop::choice(ui, mark, &cells, Some(*v)) {
            *v = k;
        }
    });
}

/// «Зубцы» with their height.
fn crenel_row(ui: &mut egui::Ui, b: &mut BuildUi) {
    let tip = "Зубцы по верху стены с наружной стороны; на толстой стене за ними остаётся проход";
    toggle_row(ui, "Зубцы", tip, "crenel", &mut b.crenel, Some(("crenel_h", &mut b.crenel_h, &[(16.0, None), (24.0, None), (32.0, None)])));
}

/// «Цоколь» with its height and its edge: flush with the walls or standing out. The switch stays a switch:
/// lessons tick it off by its mark.
fn plinth_row(ui: &mut egui::Ui, b: &mut BuildUi) {
    let tip = "Основание под стенами на голой земле: верх над самой высокой землёй, низ под самой низкой, пол не тонет и щелей нет. Без него стены режут грани земли, и швов карты уходит вчетверо больше.";
    toggle_row(ui, "Цоколь", tip, "plinth", &mut b.plinth, Some(("plinth_h", &mut b.plinth_h, &[(8.0, None), (16.0, None)])));
    let on = b.plinth;
    prop::row(ui, "Край", "Где край цоколя: вровень со стенами или шире них", |ui| {
        prop::dependent(ui, on, |ui| {
            let cells = [
                prop::Cell::new("Вровень со стенами", "build:plinth_edge:flush").tip("Цоколь не шире стен: снаружи стена просто продолжается вниз до земли"),
                prop::Cell::new(format!("Выступает на {}", metres_short(crate::build::plinth::LEDGE)), "build:plinth_edge:out").tip("Цоколь шире стен: вокруг дома виден бортик"),
            ];
            if let Some(k) = prop::choice(ui, "plinth_edge", &cells, Some(b.plinth_out as usize)) {
                b.plinth_out = k == 1;
            }
        });
    });
    if !on {
        prop::note(ui, "Без цоколя стены уходят прямо в землю: на склоне снизу могут остаться щели, а карте нужно больше швов.");
    }
}

/// A small plan of a house: its outline split into rooms, with the front door marked.
fn plan_tile(ui: &mut egui::Ui, w: f32, l: f64, d: f64, rooms: usize, on: bool, mark: &str, tip: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 52.0), egui::Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 4.0, if on { theme::ACCENT_BG } else { theme::BG });
    p.rect_stroke(r, 4.0, egui::Stroke::new(if on { 1.5 } else { 1.0 }, if on || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
    // the largest house fills the tile; smaller ones keep their scale against it
    let s = 44.0 / 512.0;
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

/// Plan tiles of equal width across the panel; returns the one clicked.
fn plan_row(ui: &mut egui::Ui, n: usize, mut tile: impl FnMut(&mut egui::Ui, f32, usize) -> bool) -> Option<usize> {
    let w = ((ui.available_width() - (n.max(1) - 1) as f32 * prop::GAP) / n.max(1) as f32).floor();
    let mut out = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = prop::GAP;
        for k in 0..n {
            if tile(ui, w, k) {
                out = Some(k);
            }
        }
    });
    out
}

/// «Дом целиком»: size and rooms from pictures, the roof, leaves on doors and windows.
fn house_card(ui: &mut egui::Ui, b: &mut BuildUi) {
    use crate::build::house::{SIZES, max_rooms};
    let dims = |l: f64, d: f64| format!("{} × {} м", format!("{:.1}", l / UNITS_PER_M).replace('.', ","), format!("{:.1}", d / UNITS_PER_M).replace('.', ","));
    prop::section(ui, "Размер");
    let cur = b.house_size;
    if let Some(k) = plan_row(ui, SIZES.len(), |ui, w, k| {
        let (code, name, l, d) = SIZES[k];
        plan_tile(ui, w, l, d, 1, cur == k, &format!("build:house_size:{code}"), &format!("{name}: {}", dims(l, d))).clicked()
    }) {
        b.house_size = k;
    }
    let most = max_rooms(b.house_size);
    b.house_rooms = b.house_rooms.clamp(1, most);
    let (_, name, l, d) = SIZES[b.house_size.min(SIZES.len() - 1)];
    prop::note(ui, format!("{name} · {}", dims(l, d)));
    prop::section(ui, "Комнаты");
    let rooms = b.house_rooms;
    if let Some(k) = plan_row(ui, most, |ui, w, k| {
        let n = k + 1;
        let tip = format!("{n} {}, двери между ними", crate::names::plural(n, "комната", "комнаты", "комнат"));
        plan_tile(ui, w, l, d, n, rooms == n, &format!("build:house_rooms:{n}"), &tip).clicked()
    }) {
        b.house_rooms = k + 1;
    }
    prop::section(ui, "Вид");
    chips(ui, "Крыша", "roof", &mut b.roof_shape, &crate::build::roof::SHAPES.iter().map(|s| s.1).collect::<Vec<_>>());
    prop::toggle(ui, "Двери и ставни", "В проёмы встанут модели двери и ставней", "build:house_leaf", &mut b.house_leaf);
    prop::section(ui, "Низ");
    plinth_row(ui, b);
    prop::note(ui, crate::cmds::fill("Нажмите {mouse:left} — дом встанет целиком, одним шагом; {key:edit.undo} убирает его. R поворачивает дверь в другую сторону. Потом любую стену, проём или крышу меняет «Править»."));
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

const SEAMS_TIP: &str = "Сколько ещё построек выдержит карта. Где грань одной постройки упирается в середину грани другой, при сборке карты появляется шов; швов у карты не больше 65 536. Сверх запаса «Строить» не строит — иначе в игре видны щели.\nПроёмы, лестницы, ограды — почти даром. Оценка по последней сборке карты и постройкам с тех пор.";

pub fn card(ui: &mut egui::Ui, set: &IconSet, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>, actions: &mut crate::actions::Actions) {
    prop::frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        prop::title(ui, "Строить");
        let kinds = [
            (Icon::BuildRoom, Kind::House.name(), "Готовый дом: размер и комнаты на выбор, потом всё правится"),
            (Icon::BuildWall, Kind::Wall.name(), "{mouse:drag} по земле — стена; {mouse:left} по точкам — цепочка стен"),
            (Icon::BuildRoom, Kind::Room.name(), "Зажмите {mouse:left} и протяните прямоугольник — появятся четыре стены, пол и потолок"),
            (Icon::BuildFloor, Kind::Floor.name(), "{mouse:left} внутри стен — пол на всю комнату; {mouse:drag} — прямоугольник"),
            (Icon::BuildCeiling, Kind::Ceiling.name(), "{mouse:left} внутри стен — потолок под их верхом; {mouse:drag} — прямоугольник"),
            (Icon::BuildOpening, Kind::Opening.name(), "Дверь, окно, арка или ворота в стене или в любом блоке; люк в полу"),
            (Icon::BuildRoof, Kind::Roof.name(), "{mouse:left} по комнате — крыша на её стены; две комнаты буквой Г или Т получают одну крышу"),
            (Icon::BuildStairs, Kind::Stairs.name(), "Зажмите {mouse:left} внизу и тяните вверх — прямая лестница на этаж; если тянуть к двери — до её порога"),
            (Icon::BuildFence, Kind::Fence.name(), "{mouse:drag} по земле — жерди или частокол"),
            (Icon::BuildFound, Kind::Found.name(), "Зажмите {mouse:left} и протяните прямоугольник — каменное основание, стены встанут на него"),
            (Icon::BuildFound, Kind::Tower.name(), "Зажмите {mouse:left} в середине и тяните к краю — круглая или квадратная башня"),
            (Icon::BuildStairs, Kind::Ramp.name(), "Зажмите {mouse:left} внизу и тяните вверх — наклонный клин: пандус, откос"),
            (Icon::BuildOpening, Kind::Arch.name(), "{mouse:drag} поперёк прохода — арка на двух опорах"),
            (Icon::Select, Kind::Edit.name(), "{mouse:left} по постройке — её маркеры и значения на карточке"),
        ];
        let tips: Vec<String> = kinds.iter().map(|k| crate::cmds::fill(k.2)).collect();
        let kinds: Vec<(Icon, &str, &str)> = kinds.iter().zip(&tips).map(|(k, t)| (k.0, k.1, t.as_str())).collect();
        let cur = Kind::ALL.iter().position(|k| *k == b.kind).unwrap_or(0);
        if let Some(k) = prop::tiles(ui, set, "build:kind", &kinds, cur) {
            b.set_kind(Kind::ALL[k]);
        }
        ui.add_space(prop::GAP);
        prop::row(ui, "Ещё", "", |ui| {
            let r = theme::chip(ui, set, Some(Icon::BuildStairs), "Приставная лестница", None, false).on_hover_text("Лестница, по которой лезут вверх по стене: на крышу, на стену замка, на площадку");
            theme::mark(ui.ctx(), "build:ladder", r.rect);
            if super::cutout::taken(&r) {
                b.want_ladder = true;
            }
        });
        kind_rows(ui, set, b);
        let editing = b.kind == Kind::Edit;
        let view = b.view_kind();
        if !editing {
            site_rows(ui, b, view);
            level_rows(ui, b);
        }
        if view != Kind::Opening && !(editing && b.sel.is_none()) {
            material_rows(ui, b, f, vfs, view, editing, actions);
        }
        if let Some(e) = &b.error {
            ui.add_space(6.0);
            ui.colored_label(theme::ERROR, e);
        }
        if !b.hint.is_empty() {
            prop::note(ui, &b.hint);
        }
        prop::note(ui, crate::cmds::fill("Ctrl — без привязки к сетке и углам · {key:edit.undo} отменяет постройку целиком"));
        if let Some((line, short)) = card_seams(b) {
            prop::footnote(ui, "build:seams", &line, short, SEAMS_TIP);
        }
    });
}

/// A slope under the house, room or tower about to be put down, and the way to level it.
fn site_rows(ui: &mut egui::Ui, b: &mut BuildUi, view: Kind) {
    let Some((_, d)) = &b.steep else { return };
    if !matches!(view, Kind::House | Kind::Room | Kind::Tower) {
        return;
    }
    let m = format!("{:.1}", d / crate::build::UNITS_PER_M).replace('.', ",");
    prop::section(ui, "Склон");
    prop::warn(ui, format!("Земля здесь падает на {m} м: снизу встанет высокий цоколь, к двери понадобится лестница"));
    ui.add_space(prop::GAP);
    let label = if view == Kind::House { "Выровнять площадку под дом" } else { "Выровнять площадку" };
    let r = ui.button(label).on_hover_text(crate::cmds::fill("Срезает склон сверху и подсыпает снизу, пока под постройкой не станет ровно. {key:edit.undo} возвращает землю"));
    theme::mark(ui.ctx(), "build:level_site", r.rect);
    if r.clicked() {
        b.level_site = true;
    }
}

/// The working level: on the ground or a storey up.
fn level_rows(ui: &mut egui::Ui, b: &mut BuildUi) {
    prop::section(ui, "Уровень");
    let text = match b.level {
        None => crate::cmds::fill("По земле: постройка встаёт туда, где нажали {mouse:left}"),
        Some(z) => format!("Этаж на высоте {}: на стенах и перекрытиях этой высоты; рядом с ними нет — на земле", metres_short(z)),
    };
    ui.add(egui::Label::new(theme::dim(text)).wrap());
    ui.add_space(prop::GAP);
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
}

fn material_rows(ui: &mut egui::Ui, b: &mut BuildUi, f: &mut FaceUi, vfs: Option<&Arc<Vfs>>, view: Kind, editing: bool, actions: &mut crate::actions::Actions) {
    let (has_found, under) = b.sel.as_ref().map(|s| (s.has_found, s.under)).unwrap_or((false, false));
    prop::section(ui, "Материал");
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
        if let Some((ent, crate::build::parts::Part::Roof(r))) = b.sel.as_ref().filter(|_| editing).map(|s| (s.ent, &s.built.part)) {
            roof_glass_rows(ui, ent, r, actions);
        }
    }
    if matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch | Kind::House) {
        material_row(ui, b, f, vfs, Slot::Out, "Снаружи", "Лицевая сторона: справа, если смотреть вдоль стены от начала к концу");
        material_row(ui, b, f, vfs, Slot::In, "Внутри", "Сторона слева; у комнаты — внутри");
        if editing && has_found {
            material_row(ui, b, f, vfs, Slot::Stone, "Цоколь", "Кладка цоколя; верх — как у фундамента");
        } else if !editing && b.plinth {
            prop::row(ui, "Цоколь", "Из чего цоколь новой постройки", |ui| {
                let cells = [
                    prop::Cell::new("Как стены", "build:plinth_mat:same").tip("Цоколь того же материала, что стены снаружи"),
                    prop::Cell::new("Свой", "build:plinth_mat:own").tip("Выбрать материал цоколя отдельно"),
                ];
                if let Some(k) = prop::choice(ui, "plinth_mat", &cells, Some(b.plinth_own as usize)) {
                    b.plinth_own = k == 1;
                }
            });
            if b.plinth_own {
                material_row(ui, b, f, vfs, Slot::Stone, "Кладка", "Бока цоколя; верх — как у фундамента");
            }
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
}

/// The glass of a roof's windows and dormers and the face of a dormer's front round its window: ready ones and any from
/// the material window. A pick goes into the roof's recipe as one step.
fn roof_glass_rows(ui: &mut egui::Ui, ent: u64, r: &crate::build::roof::Roof, actions: &mut crate::actions::Actions) {
    use crate::build::roofhole::{FRAMES, GLASSES};
    if !r.holes.iter().any(|h| h.kind == "window" || h.kind == "dormer") {
        return;
    }
    let edit = move |slot: &str, name: String| {
        let set = crate::build::edit::EditSet { mats: Some([(slot.to_string(), name)].into_iter().collect()), ..Default::default() };
        crate::actions::Action::House(crate::build::HouseReq { op: "edit".into(), ent: Some(ent), room: Some(false), set: Some(set), ..Default::default() })
    };
    let tip = crate::cmds::fill("Стекло окон и слуховых окон этой крыши; кровля не меняется. {key:edit.undo} — назад");
    if let Some(k) = super::matrow::row(ui, "Стекло", "build:glass", &GLASSES, r.glass_mat(), &tip, move |n| edit("glass", n)) {
        actions.push(edit("glass", GLASSES[k].1.to_string()));
    }
    if r.holes.iter().any(|h| h.kind == "dormer") {
        let ready: Vec<(&str, &str)> = std::iter::once(("Как фронтон", r.out.as_str())).chain(FRAMES).collect();
        let tip = crate::cmds::fill("Передняя стенка слухового окна вокруг стекла; фронтоны и бока не меняются. {key:edit.undo} — назад");
        if let Some(k) = super::matrow::row(ui, "Стенка окна", "build:frame", &ready, r.frame_mat(), &tip, move |n| edit("frame", n)) {
            actions.push(edit("frame", ready[k].1.to_string()));
        }
    }
}

/// The rows of the chosen kind, or of the part picked with «Править».
fn kind_rows(ui: &mut egui::Ui, set: &IconSet, b: &mut BuildUi) {
    let editing = b.kind == Kind::Edit;
    if editing {
        let Some(s) = b.sel.clone() else {
            prop::section(ui, "Править");
            prop::note(ui, crate::cmds::fill("Нажмите {mouse:left} по стене, полу, крыше, лестнице или ограде: её маркеры встанут в окне, значения — сюда. Изменения сразу пишутся в постройку, {key:edit.undo} отменяет. Любой другой блок нажатием выбирается, как в «Выборе»: его размер — на его карточке."));
            return;
        };
        prop::section(ui, &s.label);
        if s.group.is_some() && !matches!(s.view, Kind::Stairs | Kind::Fence) {
            prop::row(ui, "Что править", "Постройка — часть комнаты: можно менять одну эту часть или всю комнату", |ui| {
                let cells = [prop::Cell::new("Эта часть", "build:edit_part"), prop::Cell::new("Вся комната", "build:edit_room")];
                if let Some(k) = prop::choice(ui, "edit_scope", &cells, Some(s.room as usize)) {
                    let room = k == 1;
                    if s.room != room {
                        if let Some(x) = b.sel.as_mut() {
                            x.room = room;
                            x.reload = true;
                        }
                    }
                }
            });
        }
        prop::bare(ui, |ui| {
            ui.horizontal(|ui| {
                let r = ui.button("Убрать").on_hover_text("Delete");
                theme::mark(ui.ctx(), "build:edit_delete", r.rect);
                if r.clicked() {
                    if let Some(x) = b.sel.as_mut() {
                        x.delete = true;
                    }
                }
                if s.group.is_some() {
                    let r = ui.button("Копия дома").on_hover_text(crate::cmds::fill("Весь дом с комнатами, крышами и лестницами идёт за указателем: R поворачивает, {mouse:left} — поставить"));
                    theme::mark(ui.ctx(), "build:copy_house", r.rect);
                    if r.clicked() {
                        if let Some(x) = b.sel.as_mut() {
                            x.copy = true;
                        }
                    }
                }
            });
            if s.has_found && s.view != Kind::Found {
                let r = ui.button("Отвязать цоколь").on_hover_text("Цоколь станет отдельным фундаментом: стены на нём стоят, но двигать их можно без него");
                theme::mark(ui.ctx(), "build:unplinth", r.rect);
                if r.clicked() {
                    if let Some(x) = b.sel.as_mut() {
                        x.unlink = true;
                    }
                }
            }
        });
        if s.unplaced > 0 {
            prop::note(ui, &format!("Не построено окон в крыше: {}. Они не помещаются в скат после смены уклона или размера. Верните уклон или уберите их.", s.unplaced));
            prop::bare(ui, |ui| {
                let r = ui.button("Убрать непоместившиеся").on_hover_text(crate::cmds::fill("Остальные окна останутся; {key:edit.undo} вернёт"));
                theme::mark(ui.ctx(), "build:drop_holes", r.rect);
                if r.clicked() {
                    if let Some(x) = b.sel.as_mut() {
                        x.drop_holes = true;
                    }
                }
            });
        }
        if s.room && s.tower {
            chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
            let expert = b.expert;
            num_row(ui, expert, "Радиус", "От середины башни до наружной стороны стены", "tower_r", &mut b.tower_r, 32.0..=1024.0, &[(64.0, None), (96.0, None), (128.0, None), (192.0, None)], Unit::Len);
        }
        if matches!(s.view, Kind::Wall | Kind::Room) {
            crenel_row(ui, b);
        }
        if b.expert {
            if let Some(e) = b.ends.as_mut() {
                prop::section(ui, "Точно");
                for (k, name) in [(0, "a"), (1, "b")] {
                    prop::row(ui, &format!("Конец {}", name.to_uppercase()), "Концы в единицах карты; стыки с соседями пересоберутся", |ui| {
                        ui.horizontal(|ui| {
                            for (c, axis) in [(0, "x"), (1, "y")] {
                                let r = ui.add_sized([prop::FIELD_W, 24.0], egui::DragValue::new(&mut e[k][c]).speed(1.0).max_decimals(3).prefix(format!("{axis} ")));
                                theme::mark(ui.ctx(), format!("build:end:{name}:{axis}"), r.rect);
                            }
                        });
                    });
                }
            }
        }
    }
    let view = b.view_kind();
    let expert = b.expert;
    let floor = b.floor_h();
    let floor_tip = format!("«на этаж» — высота стены, {}", metres_short(floor));
    match view {
        Kind::Opening => {
            use crate::build::{OP_LADDER, OP_ROOF, roofhole};
            prop::section(ui, "Проём");
            prop::row(ui, "В стене", "", |ui| {
                let cells: Vec<prop::Cell> = OPENINGS.iter().map(|p| prop::Cell::new(p.1, format!("build:op:{}", p.0))).collect();
                if let Some(k) = prop::choice(ui, "op", &cells, (b.op_kind < OP_ROOF).then_some(b.op_kind)) {
                    let p = OPENINGS[k];
                    b.op_kind = k;
                    (b.op_w, b.op_h, b.op_z0, b.op_arch) = (p.2, p.3, p.4, p.5);
                }
            });
            let roof_tips = ["Стеклянное окно, лежащее в скате: свет на чердак", "Открытый люк в скате: вылезти на крышу", "Домик с окном и своей двускатной крышей, врезанный в скат"];
            let roof_icons = [Icon::RoofWindow, Icon::RoofHatch, Icon::Dormer];
            prop::row(ui, "В крыше", "{mouse:left} по скату построенной крыши ставит проём", |ui| {
                let cells: Vec<prop::Cell> = roofhole::KINDS.iter().enumerate().map(|(k, (code, name))| prop::Cell::new(*name, format!("build:op:roof_{code}")).tip(roof_tips[k]).icon(roof_icons[k])).collect();
                let now = (OP_ROOF..OP_ROOF + roofhole::KINDS.len()).contains(&b.op_kind).then(|| b.op_kind - OP_ROOF);
                if let Some(k) = prop::icon_choice(ui, set, "op_roof", &cells, now).filter(|k| Some(*k) != now) {
                    b.op_kind = OP_ROOF + k;
                    (b.op_w, b.op_h) = if roofhole::KINDS[k].0 == "hatch" { (40.0, 40.0) } else { (40.0, 48.0) };
                }
            });
            prop::row(ui, "В потолке", "{mouse:left} по потолку снизу или по полу под ним ставит люк", |ui| {
                let cells = [prop::Cell::new("Люк с лестницей", "build:op:ladder_hatch").tip("Дыра в потолке и лестница к ней от пола: залезть на чердак").icon(Icon::LadderHatch)];
                if prop::icon_choice(ui, set, "op_ladder", &cells, (b.op_kind == OP_LADDER).then_some(0)).is_some() && b.op_kind != OP_LADDER {
                    b.op_kind = OP_LADDER;
                    (b.op_w, b.op_h) = (40.0, 48.0);
                }
            });
            if b.op_kind == OP_ROOF + 2 {
                prop::section(ui, "Размер");
                chips(ui, "Какое", "dormer", &mut b.dormer, &roofhole::DORMERS.iter().map(|d| d.0).collect::<Vec<_>>());
                prop::note(ui, &format!("Ставится на скат круче {}°. Его крыша того же уклона, что у ската; окно в передней стенке.", roofhole::DORMER_MIN_PITCH));
                return;
            }
            if b.op_kind >= OP_ROOF {
                prop::section(ui, "Размер");
                let along = if b.op_kind == OP_LADDER { "Длина люка; лестница встаёт у его дальнего края" } else { "Длина по скату, сверху вниз" };
                num_row(ui, expert, "Ширина", "Поперёк", "op_w", &mut b.op_w, 24.0..=256.0, &[(32.0, None), (40.0, None), (48.0, None), (64.0, None)], Unit::Len);
                num_row(ui, expert, "Длина", along, "op_h", &mut b.op_h, 24.0..=256.0, &[(32.0, None), (40.0, None), (48.0, None), (64.0, None)], Unit::Len);
                prop::note(
                    ui,
                    if b.op_kind == OP_LADDER {
                        "Игроку нужно хотя бы 33 ед. в ширину и 48 вдоль, чтобы пролезть. Лестница сама встаёт от пола до люка; по ней лезут клавишей «Использовать»."
                    } else {
                        "Окно встаёт в скат ровно; если не помещается у края — сдвигается внутрь. Меняете уклон или размер дома — окно едет вместе с крышей."
                    },
                );
                return;
            }
            prop::section(ui, "Размер");
            let hatch = "Над полом или потолком — люк: «Ширина» поперёк, «Высота» вдоль";
            num_row(ui, expert, "Ширина", hatch, "op_w", &mut b.op_w, 8.0..=512.0, &[(40.0, None), (56.0, None), (64.0, None), (128.0, None)], Unit::Len);
            num_row(ui, expert, "Высота", "Игрок ростом 1,4 м (72 ед.): дверь ниже 1,5 м он не пройдёт", "op_h", &mut b.op_h, 8.0..=512.0, &[(48.0, None), (96.0, None), (112.0, None), (128.0, None)], Unit::Len);
            num_row(ui, expert, "От пола", "Низ проёма над полом; у двери — 0", "op_z0", &mut b.op_z0, 0.0..=512.0, &[(0.0, Some("дверь")), (32.0, None), (48.0, None), (64.0, None)], Unit::Len);
            prop::section(ui, "Вид");
            toggle_row(ui, "Верх аркой", "Верх проёма полукругом", "op_arch", &mut b.op_arch, None);
            let has = crate::build::leaf::model_for(OPENINGS[b.op_kind.min(OPENINGS.len() - 1)].0).is_some();
            ui.add_enabled_ui(has, |ui| {
                toggle_row(ui, "Со створкой", "Модель двери, ставня или створки ворот; проём берёт её размер", "op_leaf", &mut b.op_leaf, None);
            });
            prop::note(ui, "Откосы проёма берут материал торца стены. Лестница на этаж прорезает потолок над собой сама.");
            return;
        }
        Kind::Roof => {
            prop::section(ui, "Крыша");
            chips(ui, "Форма", "roof", &mut b.roof_shape, &crate::build::roof::SHAPES.iter().map(|s| s.1).collect::<Vec<_>>());
            prop::section(ui, "Размер");
            num_row(ui, expert, "Уклон", "Наклон скатов", "pitch", &mut b.pitch, 5.0..=75.0, &[(25.0, None), (35.0, None), (40.0, None), (45.0, None), (55.0, None)], Unit::Deg);
            num_row(ui, expert, "Свес", "Насколько скат выходит за стену", "over", &mut b.over, 0.0..=128.0, &[(0.0, Some("нет")), (8.0, None), (16.0, None), (32.0, None)], Unit::Len);
            prop::section(ui, "Вид");
            toggle_row(ui, "Фронтоны", "Заложить треугольники под скатами на торцах", "gables", &mut b.gables, None);
            chips(ui, "Под крышей", "attic", &mut b.attic, &crate::build::attic::ATTICS.iter().map(|s| s.1).collect::<Vec<_>>());
            prop::note(
                ui,
                match b.attic {
                    1 => "Закрыто: внутрь никто не ходит, изнутри ничего не рисуется — карта на это не тратится.",
                    2 => "Открыто до крыши: потолка нет, комната поднимается до скатов, фронтоны закрывают торцы.",
                    _ => "Чердак: потолок комнаты — его пол, внутри всё нарисовано.",
                },
            );
            prop::note(ui, "Крыша встаёт на верх стен комнаты; две комнаты буквой Г или Т одной высоты получают одну крышу; крыша, уже стоящая на соседней комнате, разрастается на обе. R поворачивает конёк.");
            return;
        }
        Kind::Stairs => {
            let tip = format!(
                "Ступень до {}: игрок без прыжка шагает на {}. Лестница начинается с пола или фундамента под первой ступенью. {floor_tip}",
                metres_short(crate::build::site::RISER),
                metres_short(crate::build::site::ENGINE_STEP)
            );
            prop::section(ui, "Размер");
            num_row(ui, expert, "Подъём", &tip, "rise", &mut b.rise, 8.0..=1024.0, &[(48.0, None), (96.0, None), (floor, Some("на этаж"))], Unit::Len);
            num_row(ui, expert, "Ширина", "", "stair_w", &mut b.stair_w, 16.0..=512.0, &[(32.0, None), (48.0, None), (64.0, None), (96.0, None)], Unit::Len);
            prop::note(ui, "Зажмите {mouse:left} внизу и тяните вверх; если тянуть к двери — до её порога.");
            return;
        }
        Kind::Fence => {
            prop::section(ui, "Ограда");
            chips(ui, "Вид", "fence", &mut b.fence_kind, &crate::build::site::FENCES.iter().map(|s| s.1).collect::<Vec<_>>());
            prop::section(ui, "Размер");
            num_row(ui, expert, "Высота", "Столбы и колья уходят под самую низкую землю", "fence_h", &mut b.fence_h, 16.0..=256.0, &[(32.0, None), (48.0, None), (64.0, None), (96.0, None)], Unit::Len);
            if !editing {
                prop::section(ui, "Проход");
                toggle_row(ui, "Калитка", "{mouse:left} по готовой ограде — проход в ней; {mouse:left} по проходу — заделать", "fence_gate", &mut b.fence_gate, None);
                if b.fence_gate {
                    b.draw = None;
                }
            }
            prop::note(ui, "Ставьте столбы: {mouse:left} по каждой точке — ограда пойдёт вокруг двора; нажатие по первому столбу замыкает её.");
            return;
        }
        Kind::House if !editing => {
            house_card(ui, b);
            return;
        }
        Kind::Ramp => {
            prop::section(ui, "Размер");
            num_row(ui, expert, "Подъём", &format!("Игрок стоит на склоне до 45°; круче — съезжает. {floor_tip}"), "ramp_rise", &mut b.ramp_rise, 4.0..=1024.0, &[(16.0, None), (32.0, None), (48.0, None), (96.0, None), (floor, Some("на этаж"))], Unit::Len);
            num_row(ui, expert, "Ширина", "", "ramp_w", &mut b.ramp_w, 8.0..=1024.0, &[(16.0, None), (32.0, None), (64.0, None), (128.0, None)], Unit::Len);
            prop::note(ui, "Начатый на полу или фундаменте клин встаёт на его верх.");
            return;
        }
        Kind::Found => {
            prop::section(ui, "Размер");
            num_row(ui, expert, "Над землёй", "Верх — над самой высокой землёй под ним, низ — под самой низкой", "found_h", &mut b.found_h, 0.0..=256.0, &[(8.0, None), (16.0, None), (32.0, None), (48.0, None)], Unit::Len);
            prop::note(ui, "Потом стены и комнаты встают на его верх.");
            return;
        }
        _ => {}
    }
    let walls = matches!(view, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch);
    if view == Kind::Tower {
        prop::section(ui, "Башня");
        chips(ui, "Вид", "tower", &mut b.tower_shape, &crate::build::tower::TOWERS.iter().map(|t| t.1).collect::<Vec<_>>());
    }
    if walls || (view == Kind::Ceiling && !editing) {
        prop::section(ui, "Размер");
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
        prop::section(ui, "Низ");
        let slope = match (b.plinth, view) {
            (true, _) => "На склоне цоколь встаёт над самой высокой землёй под постройкой и уходит под самую низкую",
            (false, Kind::Room | Kind::Tower) => "На склоне пол встаёт по самой высокой земле под постройкой, стены уходят под самую низкую",
            (false, _) => "Низ стены уходит под самую низкую землю вдоль неё на эту глубину; верх ровный",
        };
        num_row(ui, expert, "В землю на", slope, "sink", &mut b.sink, 0.0..=256.0, &[(0.0, Some("нет")), (16.0, None), (48.0, None)], Unit::Len);
        plinth_row(ui, b);
        prop::section(ui, "Верх");
        crenel_row(ui, b);
    }
    if editing {
        return;
    }
    match view {
        Kind::Room => {
            prop::section(ui, "Внутри");
            toggle_row(ui, "Пол", "Пол на всю комнату", "room_floor", &mut b.room_floor, None);
            toggle_row(ui, "Потолок", "Потолок под верхом стен", "room_ceiling", &mut b.room_ceiling, None);
            prop::note(ui, "Стрелки на стенах двигают стену, остальное идёт следом.");
        }
        Kind::Tower => {
            prop::section(ui, "Внутри");
            toggle_row(ui, "Пол", "Пол внутри башни", "tower_floor", &mut b.tower_floor, None);
            toggle_row(ui, "Площадка", "Пол наверху, за зубцами; лестница внутри прорежет в нём люк сама", "tower_deck", &mut b.tower_deck, None);
            prop::note(ui, "Дверь в башню — «Проём» по её стене.");
        }
        Kind::Arch => {
            prop::note(ui, "Проход между опорами с полукруглым верхом; «Править» меняет его как стену с проёмом.");
        }
        Kind::Floor => {
            prop::note(ui, "Пол встаёт чуть выше основания стен (на 0,08 м); на земле уходит в неё на 0,23 м.");
        }
        Kind::Ceiling => {
            prop::note(ui, "Потолок толщиной 0,15 м, верх чуть ниже верха стен — следующий этаж встаёт на стены.");
        }
        _ => {}
    }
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
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("build_hint")));
    let mut lines: Vec<(String, egui::Color32, f32)> = Vec::new();
    if let Some(r) = &b.readout {
        lines.push((r.clone(), theme::TEXT, 14.0));
    }
    if let Some(e) = &b.error {
        lines.push((e.clone(), theme::ERROR, 12.5));
    }
    if !b.hint.is_empty() {
        lines.push((crate::cmds::fill(&b.hint), theme::OVER_VIEW_DIM, 12.0));
    }
    let galleys: Vec<_> = lines.into_iter().map(|(t, c, size)| (painter.layout(t, egui::FontId::proportional(size), c, theme::hint_wrap()), c)).collect();
    let w = galleys.iter().map(|g| g.0.size().x).fold(0.0, f32::max);
    let h: f32 = galleys.iter().map(|g| g.0.size().y + 8.0).sum();
    // inside the 3D view: to the left of the cursor near the right edge, above it near the bottom
    let p = theme::beside_cursor(egui::pos2(px.x / zoom, px.y / zoom), egui::vec2(w + 12.0, h), egui::vec2(12.0, 17.0)) + egui::vec2(6.0, 3.0);
    let (x, top) = (p.x, p.y);
    let mut y = top;
    for (g, c) in galleys {
        let r = egui::Rect::from_min_size(egui::pos2(x, y), g.size()).expand2(egui::vec2(6.0, 3.0));
        theme::over_view_box(&painter, r, 4.0);
        painter.galley(egui::pos2(x, y), g, c);
        y += r.height() + 2.0;
    }
    theme::mark(ctx, "build:hint", egui::Rect::from_min_max(egui::pos2(x - 6.0, top - 3.0), egui::pos2(x + w + 6.0, y)));
}
