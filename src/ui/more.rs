//! «Ещё инструменты»: everything the simple layout leaves out, one line each, and pins to the tool strip.

use bevy_egui::egui::{self, Color32, Rect, Sense, vec2};

use super::{Tool, UiState, theme};
use crate::cmds::{self, Cmd};
use crate::icons;
use crate::settings::Settings;

/// Section, then command, short name for a tile and one line on what it does.
pub const ITEMS: &[(&str, &[(Cmd, &str, &str)])] = &[
    (
        "Инструменты",
        &[
            (Cmd::ToolLight, "Свет", "Источник света — {mouse:left} по месту"),
            (Cmd::ToolThing, "Объекты", "Игрок, существа, оружие, звук, зоны, двери, любой объект игры — {mouse:left} по месту"),
            (Cmd::ToolScatter, "Рассыпать", "Кисть раскладывает деревья, траву, камни"),
            (Cmd::ToolErase, "Стереть", "Кисть убирает вещи выбранных видов"),
            (Cmd::ToolFaces, "Грани", "Материал и текстура граней построек, пипетка"),
            (Cmd::ToolTerrain, "Рельеф", "Кисть: поднять, опустить, сгладить, выровнять, шум, краска"),
            (Cmd::TerrainNew, "Новый рельеф", "Нарисовать прямоугольник новой земли, которую можно лепить"),
            (Cmd::WaterCreate, "Вода", "Нарисовать озеро или пруд прямоугольником на земле"),
            (Cmd::ToolMeasure, "Линейка", "Расстояние между двумя точками, в метрах"),
            (Cmd::ToolFigure, "Фигура", "Человек в полный рост — для масштаба"),
            (Cmd::ToolMove, "Стрелки", "Двигать только стрелками, без рамки выбора"),
            (Cmd::Heavy, "Что тяжёлое", "Что нагружает карту и как облегчить"),
        ],
    ),
    (
        "Правка",
        &[
            (Cmd::Duplicate, "Копия", "Копия выбранного рядом"),
            (Cmd::Ground, "На землю", "Опустить выбранное на землю"),
            (Cmd::Align, "По склону", "Наклонить по земле, поворот остаётся"),
            (Cmd::Natural, "Естественно", "Немного разный поворот, размер и наклон"),
            (Cmd::Group, "Группа", "Связать выбранное, чтобы двигалось вместе"),
            (Cmd::Hide, "Скрыть", "Убрать с глаз в редакторе; найти — плашка «Скрыто» внизу"),
            (Cmd::ShowAll, "Показать всё", "Вернуть всё скрытое"),
            (Cmd::Where, "Где такие же", "Найти на карте такие же вещи"),
            (Cmd::Checkpoint, "Вариант", "Запомнить всю карту как вариант"),
        ],
    ),
    (
        "Вид",
        &[
            (Cmd::Night, "Ночь", "Посмотреть карту ночью"),
            (Cmd::LitGame, "Свет как в игре", "Луна, небо и лампы карты с тенями; ещё раз — ровный свет"),
            (Cmd::TerrainView, "Рельеф", "Подсветить землю-рельеф и границы его участков"),
            (Cmd::Legend, "Значки", "Что значат значки на карте"),
            (Cmd::ViewTop, "2D сверху", "Окно плана, как в Hammer"),
            (Cmd::Bookmark, "Закладка", "Запомнить, откуда смотрит камера"),
            (Cmd::Snap, "Сетка", "Привязка к сетке: включить или выключить"),
        ],
    ),
    (
        "Проверка",
        &[
            (Cmd::Problems, "Проблемы", "Что висит в воздухе, утонуло или стоит внутри"),
            (Cmd::History, "История", "Все шаги правки и сохранённые варианты"),
            (Cmd::Stats, "Статистика", "Сколько чего на карте"),
            (Cmd::Keys, "Клавиши", "Шпаргалка сочетаний"),
            (Cmd::Tour, "Обучение", "Уроки по частям: каждый собирает что-то готовое руками"),
            (Cmd::Palette, "Найти команду", "Любая команда словами — {key:view.palette}"),
        ],
    ),
];

pub fn short(c: Cmd) -> Option<&'static str> {
    ITEMS.iter().flat_map(|s| s.1.iter()).find(|i| i.0 == c).map(|i| i.1)
}

/// The tool a command switches to, to light its tile while that tool is on.
pub fn tool_of(c: Cmd) -> Option<Tool> {
    Some(match c {
        Cmd::ToolLight => Tool::Light,
        Cmd::ToolThing => Tool::Thing,
        Cmd::ToolScatter => Tool::Scatter,
        Cmd::ToolFoliage => Tool::Foliage,
        Cmd::ToolErase => Tool::Erase,
        Cmd::ToolMeasure => Tool::Measure,
        Cmd::ToolFigure => Tool::Figure,
        Cmd::ToolFaces => Tool::Faces,
        Cmd::ToolTerrain => Tool::Terrain,
        Cmd::ToolBuild => Tool::Build,
        Cmd::ToolBlock => Tool::Block,
        Cmd::ToolVertex => Tool::Vertex,
        Cmd::ToolClip => Tool::Clip,
        Cmd::ToolBevel => Tool::Bevel,
        Cmd::ToolCutout => Tool::Cutout,
        Cmd::ToolModelCut => Tool::ModelCut,
        Cmd::ToolShapeCut | Cmd::ToolHole => Tool::ShapeCut,
        Cmd::ToolLadder => Tool::Ladder,
        Cmd::ToolDecal => Tool::Decal,
        Cmd::ToolMove => Tool::Move,
        Cmd::ToolRotate => Tool::Rotate,
        Cmd::ToolPlace => Tool::Place(String::new()),
        _ => return None,
    })
}

pub fn window(ctx: &egui::Context, u: &mut UiState, s: &mut Settings, problems: usize) {
    if !u.more_open {
        return;
    }
    let mut open = true;
    let mut run = None;
    let set = &u.icons;
    let resp = egui::Window::new("Ещё инструменты").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("more_tools")).open(&mut open).collapsible(false).resizable(false).default_pos(egui::pos2(100.0, 90.0)).show(ctx, |ui| {
        ui.label(theme::faint("Звёздочка закрепляет инструмент на панели слева"));
        // on a short window (1600×900 and less, or a large interface) the last rows would fall below the edge
        let room = (crate::ui::theme::work_rect().height() - 90.0).max(160.0);
        let list = egui::ScrollArea::vertical().max_height(room).auto_shrink([true, true]).show(ui, |ui| {
            for (title, items) in ITEMS {
                theme::section(ui, title);
                egui::Grid::new(("more_grid", *title)).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
                    for (k, (c, name, line)) in items.iter().enumerate() {
                        let d = cmds::def(*c);
                        let (r, resp) = ui.allocate_exact_size(vec2(236.0, 52.0), Sense::click());
                        let star = Rect::from_center_size(r.right_top() + vec2(-14.0, 14.0), vec2(20.0, 20.0));
                        theme::mark(ui.ctx(), format!("more:{}", d.id), r);
                        theme::mark(ui.ctx(), format!("pin:{}", d.id), star);
                        let pinned = s.pinned.iter().any(|p| p == d.id);
                        let hover = resp.hovered();
                        ui.painter().rect_filled(r, theme::RADIUS, if hover { theme::SURFACE_HI } else { theme::SURFACE });
                        icons::paint(ui.painter(), Rect::from_center_size(r.left_center() + vec2(22.0, 0.0), vec2(24.0, 24.0)), d.icon, theme::TEXT, set);
                        let nr = ui.painter().text(r.left_top() + vec2(44.0, 9.0), egui::Align2::LEFT_TOP, *name, egui::FontId::proportional(14.0), theme::TEXT);
                        if let Some(k) = super::keycap::cmd(*c) {
                            let s = super::keycap::size(ui.painter(), &k);
                            // after the name, clear of the pin star
                            if nr.right() + 6.0 + s.x < star.left() - 2.0 {
                                super::keycap::paint_at(ui.painter(), egui::pos2(nr.right() + 6.0, nr.center().y - s.y / 2.0), &k, false);
                                super::keycap::note(ui.ctx(), format!("more:{}", d.id), &k);
                            }
                        }
                        let line = if *c == Cmd::Problems && problems > 0 { format!("{} · найдено {problems}", cmds::fill(line)) } else { cmds::fill(line) };
                        let g = ui.painter().layout(line, egui::FontId::proportional(11.5), theme::TEXT_DIM, r.width() - 52.0);
                        ui.painter().galley(r.left_top() + vec2(44.0, 28.0), g, theme::TEXT_DIM);
                        let star_hover = hover && ui.ctx().pointer_hover_pos().is_some_and(|p| star.expand(4.0).contains(p));
                        let col = if pinned { theme::ACCENT } else if star_hover { theme::TEXT } else { theme::TEXT_FAINT.gamma_multiply(if hover { 1.0 } else { 0.6 }) };
                        icons::paint(ui.painter(), star.shrink(2.0), icons::Icon::Favorite, col, set);
                        if resp.clicked() {
                            if star_hover {
                                if pinned {
                                    s.pinned.retain(|p| p != d.id);
                                } else {
                                    s.pinned.push(d.id.to_string());
                                }
                            } else {
                                run = Some(*c);
                            }
                        }
                        let tip = if pinned { "Убрать с панели" } else { "Закрепить на панели слева" };
                        if star_hover {
                            resp.on_hover_text(tip);
                        } else {
                            resp.on_hover_text(cmds::tip(*c, s));
                        }
                        if k % 3 == 2 {
                            ui.end_row();
                        }
                    }
                });
            }
        });
        theme::mark(ui.ctx(), "more:list", list.inner_rect);
    });
    if let Some(r) = resp {
        u.extra.marks.insert("more_win", r.response.rect);
    }
    if let Some(c) = run {
        u.extra.cmds.push(c);
        open = false;
    }
    u.more_open = open;
}

/// A small dot for "there is something to look at", instead of a counter.
pub fn quiet_dot(p: &egui::Painter, at: egui::Pos2) {
    p.circle_filled(at, 3.5, theme::WARN);
    p.circle_stroke(at, 3.5, egui::Stroke::new(1.0, Color32::from_black_alpha(160)));
}
