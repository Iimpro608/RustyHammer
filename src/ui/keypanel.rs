//! «Клавиши сейчас»: a small table at the bottom left of the 3D view with the keys that work right now, for
//! the tool in hand and what it is doing (drawing a block, carrying a thing, a frame, something selected…).
//! Command keys come from the command table itself (`cmds`), with the preset in use and only what the
//! current mode and selection allow, so they are the keys that will fire. What a modifier does inside a
//! tool is declared here once per tool state, next to nothing else; the check presses every key listed.

use bevy::prelude::*;
use bevy_egui::egui;

use crate::icons::Icon;

use super::{Tool, UiState, theme};
use crate::cmds::{self, Cmd};
use crate::settings::Settings;

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub keys: String,
    pub what: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// The tool state the rows are for, for the `ui` report: `select`, `selected`, `frame`, `carry`…
    pub state: &'static str,
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// What modifiers and keys do inside each tool state, as the tools read them.
const FRAME: &[(&str, &str)] = &[("Shift", "добавить к выбранному"), ("Ctrl", "убрать из выбранного"), ("вправо / влево", "только целиком внутри / всё, что задето")];
const CARRY: &[(&str, &str)] = &[("Alt", "выше или ниже"), ("Shift", "только вдоль одной оси"), ("Ctrl", "без привязки к сетке"), ("R", "повернуть на четверть (Shift+R — на восьмую)"), ("Esc или ПКМ", "вернуть как было")];
const ARROW: &[(&str, &str)] = &[("Ctrl", "без привязки к сетке"), ("Esc или ПКМ", "вернуть как было")];
const TURN: &[(&str, &str)] = &[("Ctrl", "без шага поворота"), ("Esc или ПКМ", "вернуть как было")];
const BLOCK: &[(&str, &str)] = &[("тянуть по земле", "основание блока"), ("Alt + мышь вверх-вниз", "высота блока"), ("Esc", "хватит")];
const BLOCK_DRAG: &[(&str, &str)] = &[("Alt + мышь вверх-вниз", "высота: основание стоит, верх идёт за мышью"), ("Ctrl с Alt", "высота без шага сетки"), ("отпустить", "поставить блок")];
const BLOCK_POINTS: &[(&str, &str)] = &[("щелчок по земле", "угол контура"), ("первый угол или Enter", "поставить блок"), ("первый угол + Alt", "зажать и вести вверх-вниз: высота"), ("Backspace", "убрать последний угол"), ("Ctrl", "без сетки"), ("ПКМ или Esc", "начать заново")];
const OUTLINE_EDIT: &[(&str, &str)] = &[("тянуть угол", "передвинуть угол"), ("тянуть сторону", "появится новый угол"), ("Backspace или Delete", "убрать угол под мышью"), ("Ctrl", "без сетки"), ("Esc", "готово")];
const PLACE: &[(&str, &str)] = &[("щелчок", "поставить на землю"), ("колесо или Z / X", "повернуть"), ("Esc", "хватит")];
const LIGHT: &[(&str, &str)] = &[("щелчок", "поставить свет"), ("Esc", "хватит")];
const TERRAIN: &[(&str, &str)] = &[("тянуть по земле", "лепить"), ("колесо", "размер кисти"), ("Shift + колесо", "сила"), ("Esc", "хватит")];
const FOLIAGE: &[(&str, &str)] = &[("тянуть по земле", "сажать"), ("Shift", "стирать"), ("Alt + щелчок", "взять модель с карты"), ("колесо", "размер кисти"), ("Esc", "хватит")];
const CLIP: &[(&str, &str)] = &[("щелчок по грани", "начало линии разреза"), ("Esc", "хватит")];
const CLIP_LINE: &[(&str, &str)] = &[("щелчок", "конец линии"), ("Ctrl", "без сетки"), ("ПКМ или Esc", "начать заново")];
const CLIP_READY: &[(&str, &str)] = &[("Enter", "разрезать, оставить обе части"), ("щелчок по части", "убрать её"), ("тянуть вверх-вниз", "наклонить разрез"), ("Ctrl", "наклон без шага"), ("ПКМ или Esc", "начать заново")];
const BEVEL: &[(&str, &str)] = &[("нажать на ребро и тянуть", "на сколько срезать"), ("Ctrl", "без сетки"), ("ПКМ", "отменить"), ("Esc", "хватит")];
const HOLE: &[(&str, &str)] = &[("нажать на грани и тянуть", "середина и размер отверстия"), ("Ctrl", "без сетки"), ("ПКМ или Esc", "сбросить"), ("Esc ещё раз", "хватит")];
const SHAPE: &[(&str, &str)] = &[("нажать на грани и тянуть", "середина и размер формы"), ("щелчки", "углы формы «По точкам»"), ("Enter", "замкнуть точки"), ("Backspace", "убрать последнюю точку"), ("ПКМ или Esc", "сбросить")];
const CUTOUT: &[(&str, &str)] = &[("тянуть по стене", "проём"), ("Ctrl", "без сетки"), ("ПКМ", "отменить проём"), ("Esc", "хватит")];
const BUILD: &[(&str, &str)] = &[("щелчок, щелчок", "стена от точки до точки"), ("R", "повернуть"), ("Ctrl", "без привязки"), ("ПКМ", "отменить начатое"), ("Esc", "хватит")];
const BUILD_WALL: &[(&str, &str)] = &[("тянуть по земле", "стена"), ("щелчок, щелчок", "стена от точки до точки"), ("Alt + мышь вверх-вниз", "высота стены"), ("Ctrl", "без привязки"), ("ПКМ", "отменить начатое"), ("Esc", "хватит")];
const BUILD_ROOM: &[(&str, &str)] = &[("тянуть по земле", "комната"), ("Alt + мышь вверх-вниз", "высота стен"), ("ПКМ", "отменить начатое"), ("Esc", "хватит")];
const BUILD_ALT: &[(&str, &str)] = &[("Alt + мышь вверх-вниз", "высота: низ стоит, верх идёт за мышью"), ("Ctrl с Alt", "высота без шага сетки"), ("отпустить Alt", "высота останется"), ("Esc", "вернуть прежнюю высоту")];
const OTHER: &[(&str, &str)] = &[("Esc", "хватит")];
const SELECT: &[(&str, &str)] = &[("щелчок", "выбрать"), ("тянуть по пустому", "рамка: выбрать много"), ("Shift + щелчок", "добавить или убрать"), ("ПКМ + W A S D", "лететь")];
const SELECTED: &[(&str, &str)] = &[("Shift + щелчок", "добавить или убрать"), ("Alt + щелчок", "копия сюда")];
const SELECTED_BLOCKS: &[(&str, &str)] = &[("Shift + щелчок", "добавить блок"), ("[ / ]", "меньше или больше постройки")];

/// Tool keys offered with nothing selected, in this order.
const IDLE_CMDS: &[Cmd] = &[Cmd::ToolMove, Cmd::ToolRotate, Cmd::ToolPlace, Cmd::Undo, Cmd::Save, Cmd::Palette];

fn rows(fixed: &[(&str, &str)]) -> Vec<Row> {
    fixed.iter().map(|(k, w)| Row { keys: k.to_string(), what: w.to_string() }).collect()
}

/// The command rows: each command's own key in the preset in use, when it has one and works now.
fn cmd_rows(world: &World, list: impl Iterator<Item = Cmd>) -> Vec<Row> {
    let set = world.resource::<Settings>();
    let mode = crate::modes::current(world);
    list.filter(|c| crate::modes::allows_cmd(mode, *c))
        .filter(|c| {
            let (ready, sel, props) = cmds::counts_for(world, *c);
            cmds::enabled(*c, ready, sel, props)
        })
        .filter_map(|c| {
            let k = cmds::keys_text(c, set);
            (!k.is_empty()).then(|| Row { keys: k, what: short(cmds::def(c).label) })
        })
        .collect()
}

/// A command's label without the tool prefix, lower case: «Инструмент «Переместить»» is «переместить».
fn short(label: &str) -> String {
    let s = label.strip_prefix("Инструмент ").unwrap_or(label).trim_matches(|c| c == '«' || c == '»');
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().chain(c).collect(),
        None => String::new(),
    }
}

/// The table for what is going on now.
pub fn table(world: &World) -> Table {
    let u = world.resource::<UiState>();
    let things = world.resource::<crate::editor::Selection>().ids.len();
    let blocks = world.get_resource::<crate::brushes::BrushSel>().map_or(0, |s| s.ids.len());
    let t = |state, title, r: Vec<Row>| Table { state, title, rows: r };
    if u.frame.over.is_some() {
        return t("frame", "Рамка", rows(FRAME));
    }
    if let Some(d) = u.hd.drag.as_ref() {
        use super::handles::Part;
        return match d.part {
            Part::Centre | Part::Body => t("carry", "Переносите", rows(CARRY)),
            Part::Ring | Part::Pitch | Part::Roll => t("turn", "Поворачиваете", rows(TURN)),
            _ => t("arrow", "Тянете стрелку", rows(ARROW)),
        };
    }
    match &u.tool {
        Tool::Block if u.outline.edit.is_some() => t("outline_edit", "Правка углов", rows(OUTLINE_EDIT)),
        Tool::Block if u.block_shape == "outline" => t("block_points", "Блок по точкам", rows(BLOCK_POINTS)),
        Tool::Block if u.block.is_some() => t("block_drag", "Рисуете блок", rows(BLOCK_DRAG)),
        Tool::Block => t("block", "Блок", rows(BLOCK)),
        Tool::Place(_) => t("place", "Ставите вещь", rows(PLACE)),
        Tool::Light => t("light", "Ставите свет", rows(LIGHT)),
        Tool::Terrain => t("terrain", "Лепите землю", rows(TERRAIN)),
        Tool::Foliage => t("foliage", "Растения", rows(FOLIAGE)),
        Tool::Clip => match u.cutl.stage() {
            0 => t("clip", "Резать", rows(CLIP)),
            1 => t("clip_line", "Линия разреза", rows(CLIP_LINE)),
            _ => t("clip_ready", "Разрез готов", rows(CLIP_READY)),
        },
        Tool::Bevel => t("bevel", "Срезать угол", rows(BEVEL)),
        Tool::Cutout => t("cutout", "Проём", rows(CUTOUT)),
        Tool::ShapeCut if u.shape.hole => t("hole", "Отверстие", rows(HOLE)),
        Tool::ShapeCut => t("shapecut", "Вырезать форму", rows(SHAPE)),
        Tool::Build => {
            let b = world.get_resource::<crate::build::BuildUi>();
            match b.map(|b| (b.kind, b.alt_hold.is_some())) {
                Some((crate::build::Kind::Wall | crate::build::Kind::Room, true)) => t("build_alt", "Высота стен", rows(BUILD_ALT)),
                Some((crate::build::Kind::Wall, false)) => t("build_wall", "Стена", rows(BUILD_WALL)),
                Some((crate::build::Kind::Room, false)) => t("build_room", "Комната", rows(BUILD_ROOM)),
                _ => t("build", "Строить", rows(BUILD)),
            }
        }
        Tool::Select | Tool::Move | Tool::Rotate if things > 0 => {
            let mut r = cmd_rows(world, cmds::DEFS.iter().filter(|d| matches!(d.need, cmds::Need::Sel | cmds::Need::SelProp)).map(|d| d.cmd));
            r.extend(rows(SELECTED));
            t("selected", "Выбрано", r)
        }
        Tool::Select | Tool::Move | Tool::Rotate if blocks > 0 => {
            let mut r = cmd_rows(world, cmds::DEFS.iter().filter(|d| cmds::brush_verb(d.cmd)).map(|d| d.cmd));
            r.extend(rows(&SELECTED_BLOCKS[..1]));
            // [ and ] grow and shrink a building only when it was taken from one of its blocks; else they change the grid
            if world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| s.seed.is_some()) {
                r.extend(rows(&SELECTED_BLOCKS[1..]));
            }
            t("selected_blocks", "Выбраны блоки", r)
        }
        Tool::Select | Tool::Move | Tool::Rotate => {
            let mut r = rows(SELECT);
            r.extend(cmd_rows(world, IDLE_CMDS.iter().copied()));
            t("select", "Выбор", r)
        }
        _ => t("other", "Инструмент", rows(OTHER)),
    }
}

pub fn update(world: &mut World) {
    let tb = table(world);
    let mut u = world.resource_mut::<UiState>();
    if u.keys_now != tb {
        u.keys_now = tb;
    }
}

pub fn json(t: &Table, open: bool) -> serde_json::Value {
    serde_json::json!({"state": t.state, "title": t.title, "open": open, "rows": t.rows.iter().map(|r| [r.keys.clone(), r.what.clone()]).collect::<Vec<_>>()})
}

/// Rows shown at most: the panel stays small, the rest is in «Шпаргалка клавиш».
const MAX_ROWS: usize = 8;

/// Bottom left of the 3D view; folded to one line by its title, remembered in the settings.
pub fn paint(ctx: &egui::Context, u: &UiState, s: &mut Settings, view: egui::Rect) {
    let t = &u.keys_now;
    if t.rows.is_empty() {
        return;
    }
    let r = egui::Area::new(egui::Id::new("keys_now")).order(egui::Order::Middle).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(view.left_bottom() + egui::vec2(10.0, -10.0)).constrain_to(view).show(ctx, |ui| {
        theme::over_view_frame().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_max_width(300.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let head = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), ir, Icon::KeysNow, theme::OVER_VIEW_DIM, &u.icons);
                ui.label(egui::RichText::new(format!("{} · клавиши", t.title)).size(12.0).color(theme::OVER_VIEW_DIM));
                let (fr, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), fr, if s.keys_panel { Icon::Down } else { Icon::Up }, theme::OVER_VIEW_DIM, &u.icons);
            });
            let b = ui.interact(head.response.rect, egui::Id::new("keys_now_head"), egui::Sense::click()).on_hover_text(if s.keys_panel { "Свернуть" } else { "Показать, какие клавиши работают сейчас" });
            theme::mark(ui.ctx(), "keys:toggle", b.rect);
            if b.clicked() {
                s.keys_panel = !s.keys_panel;
            }
            if !s.keys_panel {
                return;
            }
            egui::Grid::new("keys_now_grid").num_columns(2).spacing([10.0, 1.0]).min_row_height(15.0).show(ui, |ui| {
                for (i, row) in t.rows.iter().take(MAX_ROWS).enumerate() {
                    let k = ui.label(egui::RichText::new(&row.keys).size(12.0).strong().color(theme::ACCENT));
                    let w = ui.add(egui::Label::new(egui::RichText::new(&row.what).size(12.0).color(theme::TEXT)).wrap());
                    theme::mark(ui.ctx(), format!("keys:row:{i}"), k.rect.union(w.rect));
                    ui.end_row();
                }
            });
        });
    });
    theme::mark(ctx, "keys:panel", r.response.rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_as_actions() {
        assert_eq!(short("Инструмент «Переместить»"), "переместить");
        assert_eq!(short("Удалить"), "удалить");
        assert_eq!(short("Копия рядом"), "копия рядом");
    }

    #[test]
    fn idle_keys_have_keys() {
        // every command the idle table names has a key in the default preset, or its row would vanish
        for c in IDLE_CMDS {
            assert!(!cmds::def(*c).keys.is_empty(), "{:?}", c);
        }
    }
}
