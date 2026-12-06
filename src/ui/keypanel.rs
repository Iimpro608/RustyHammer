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
const FRAME: &[(&str, &str)] = &[("Shift", "добавить к выбранному"), ("Ctrl", "убрать из выбранного"), ("{mouse:drag} вправо / влево", "только целиком внутри / всё, что задето")];
const CARRY: &[(&str, &str)] = &[("Alt", "выше или ниже"), ("Shift", "только вдоль одной оси"), ("Ctrl", "без привязки к сетке и к соседним"), ("R", "повернуть на четверть (Shift+R — на восьмую)"), ("Esc или {mouse:right}", "вернуть как было")];
const ARROW: &[(&str, &str)] = &[("Ctrl", "без привязки к сетке и к соседним"), ("Esc или {mouse:right}", "вернуть как было")];
const FLY: &[(&str, &str)] = &[("{mouse:rdrag} + W A S D", "оглядеться и лететь, не отпуская"), ("{mouse:wheel}", "ближе или дальше")];
const GRIP: &[(&str, &str)] = &[("Ctrl", "без привязки к сетке и к соседним"), ("Esc или {mouse:right}", "вернуть как было")];
const TURN: &[(&str, &str)] = &[("Ctrl", "без шага поворота"), ("Esc или {mouse:right}", "вернуть как было")];
const BLOCK: &[(&str, &str)] = &[("{mouse:drag} по земле", "основание блока"), ("Alt + мышь вверх-вниз", "высота блока"), ("Esc", "хватит")];
const BLOCK_DRAG: &[(&str, &str)] = &[("Alt + мышь вверх-вниз", "высота: основание стоит, верх идёт за мышью"), ("Ctrl с Alt", "высота без шага сетки"), ("отпустить кнопку", "поставить блок")];
const BLOCK_POINTS: &[(&str, &str)] = &[("{mouse:left} по земле или стене", "угол контура"), ("первый угол или Enter", "поставить блок"), ("первый угол + Alt", "зажать и вести вверх-вниз: высота"), ("Backspace", "убрать последний угол"), ("Ctrl", "без сетки"), ("{mouse:right} или Esc", "начать заново")];
const OUTLINE_EDIT: &[(&str, &str)] = &[("{mouse:drag} за угол", "передвинуть угол"), ("{mouse:drag} за сторону", "появится новый угол"), ("Backspace или Delete", "убрать угол под мышью"), ("Ctrl", "без сетки"), ("Esc", "готово")];
const PLACE: &[(&str, &str)] = &[("{mouse:left}", "поставить на землю"), ("{mouse:wheel} или Z / X", "повернуть"), ("Esc", "хватит")];
const LIGHT: &[(&str, &str)] = &[("{mouse:left}", "поставить свет"), ("Esc", "хватит")];
const TERRAIN: &[(&str, &str)] = &[("{mouse:drag} по земле", "лепить"), ("{mouse:wheel}", "размер кисти"), ("Shift + {mouse:wheel}", "сила"), ("Esc", "хватит")];
const FOLIAGE: &[(&str, &str)] = &[("{mouse:drag} по земле", "сажать"), ("Shift", "стирать"), ("Alt + {mouse:left}", "взять модель с карты"), ("{mouse:wheel}", "размер кисти"), ("Esc", "хватит")];
const CLIP: &[(&str, &str)] = &[("{mouse:left} по грани", "начало линии разреза"), ("Esc", "хватит")];
const CLIP_LINE: &[(&str, &str)] = &[("{mouse:left}", "конец линии"), ("Ctrl", "без сетки"), ("{mouse:right} или Esc", "начать заново")];
const CLIP_READY: &[(&str, &str)] = &[("Enter", "разрезать, оставить обе части"), ("{mouse:left} по части", "убрать её"), ("мышь вверх-вниз", "наклонить разрез"), ("Ctrl", "наклон без шага"), ("{mouse:right} или Esc", "начать заново")];
const BEVEL: &[(&str, &str)] = &[("{mouse:drag} от ребра", "на сколько срезать"), ("Ctrl", "без сетки"), ("{mouse:right}", "отменить"), ("Esc", "хватит")];
const HOLE: &[(&str, &str)] = &[("{mouse:drag} от середины", "размер отверстия"), ("{mouse:drag} внутри или за край", "двигать или менять размер"), ("Enter", "вырезать"), ("{mouse:right} или Esc", "убрать отверстие")];
const SHAPE: &[(&str, &str)] = &[("{mouse:drag} от середины", "размер формы"), ("{mouse:left} по углам", "форма «По точкам»"), ("{mouse:drag} внутри или за край", "поправить набросок"), ("Delete", "убрать точку под мышью"), ("Enter", "замкнуть или вырезать"), ("{mouse:right} или Esc", "убрать набросок")];
const CUTOUT: &[(&str, &str)] = &[("{mouse:drag} по стене", "проём"), ("{mouse:drag} внутри или за край", "поправить проём"), ("Enter", "вырезать"), ("Ctrl", "без сетки"), ("{mouse:right} или Esc", "убрать проём")];
const BUILD: &[(&str, &str)] = &[("{mouse:left} … {mouse:left}", "стена от точки до точки"), ("{mouse:rdrag} + W A S D", "оглядеться и лететь, начатое останется"), ("{mouse:right}", "шаг назад, ещё раз — хватит"), ("R", "повернуть"), ("Ctrl", "без привязки"), ("Esc", "хватит")];
const BUILD_WALL: &[(&str, &str)] = &[("{mouse:drag} по земле", "стена"), ("{mouse:left} … {mouse:left}", "стена от точки до точки"), ("{mouse:rdrag} + W A S D", "оглядеться и лететь, начатое останется"), ("{mouse:right}", "шаг назад, ещё раз — хватит"), ("Alt + мышь вверх-вниз", "высота стены"), ("Ctrl", "без привязки"), ("Esc", "хватит")];
const BUILD_ROOM: &[(&str, &str)] = &[("{mouse:drag} по земле", "комната"), ("{mouse:rdrag} + W A S D", "оглядеться и лететь, начатое останется"), ("{mouse:right}", "шаг назад, ещё раз — хватит"), ("Alt + мышь вверх-вниз", "высота стен"), ("Esc", "хватит")];
/// While a wall or a room is being pulled the wheel moves the view instead of the flying speed.
const BUILD_WHEEL: (&str, &str) = ("{mouse:wheel}", "ближе или дальше, не отпуская");
const BUILD_ALT: &[(&str, &str)] = &[("Alt + мышь вверх-вниз", "высота: низ стоит, верх идёт за мышью"), ("Ctrl с Alt", "высота без шага сетки"), ("отпустить Alt", "высота останется"), ("Esc", "вернуть прежнюю высоту")];
const THING: &[(&str, &str)] = &[("{mouse:left} по земле", "поставить объект"), ("R", "повернуть на четверть (Shift+R — на восьмую)"), ("{mouse:wheel} или Z / X", "повернуть понемногу"), ("Esc", "хватит")];
const MIRROR: &[(&str, &str)] = &[("{mouse:left} по стене", "повесить зеркало"), ("Esc", "хватит")];
const SCREEN: &[(&str, &str)] = &[("{mouse:left} по стене", "повесить экран"), ("Esc", "хватит")];
const SCREEN_CAMERA: &[(&str, &str)] = &[("{mouse:left} по стене, полу или потолку", "поставить камеру"), ("Esc", "хватит")];
const PREFAB: &[(&str, &str)] = &[("{mouse:left} по земле или стене", "поставить копию"), ("R", "повернуть на четверть (Shift+R — на восьмую)"), ("{mouse:wheel} или Z / X", "повернуть понемногу"), ("Esc", "хватит")];
const OTHER: &[(&str, &str)] = &[("Esc", "хватит")];
const AREA: &[(&str, &str)] = &[("{mouse:drag} по земле", "новая область"), ("{mouse:drag} за метку", "размер или место области")];
const SELECT: &[(&str, &str)] = &[("{mouse:left}", "выбрать"), ("{mouse:drag} по пустому", "рамка: выбрать много"), ("Shift + {mouse:left}", "добавить или убрать"), ("{mouse:rdrag} + W A S D", "лететь")];
const SELECTED: &[(&str, &str)] = &[("Shift + {mouse:left}", "добавить или убрать"), ("Alt + {mouse:left}", "копия сюда")];
// the grid keys' row is added below, with the keys as bound and only when they act on a building
const SELECTED_BLOCKS: &[(&str, &str)] = &[("Shift + {mouse:left}", "добавить блок")];

/// What keys and the mouse do inside tools. The tools read these keys themselves, so the key list in
/// «Настройки» shows them as they are and does not change them.
pub const FIXED: &[(&str, &[(&str, &str)])] = &[
    ("Выбор", SELECT),
    ("Выбрано", SELECTED),
    ("Рамка выбора", FRAME),
    ("Переносите вещь", CARRY),
    ("Тянете стрелку", ARROW),
    ("Поворачиваете", TURN),
    ("Рисуете блок", BLOCK_DRAG),
    ("Ставите вещь", PLACE),
    ("Ставите игровой объект", THING),
    ("Вешаете зеркало", MIRROR),
    ("Вешаете экран", SCREEN),
    ("Ставите камеру экрана", SCREEN_CAMERA),
    ("Ставите заготовку", PREFAB),
    ("Лепите землю", TERRAIN),
    ("Растения", FOLIAGE),
    ("Блок", BLOCK),
    ("Блок по точкам", BLOCK_POINTS),
    ("Правка углов", OUTLINE_EDIT),
    ("Резать", CLIP),
    ("Линия разреза", CLIP_LINE),
    ("Разрез готов", CLIP_READY),
    ("Срезать угол", BEVEL),
    ("Отверстие", HOLE),
    ("Вырезать форму", SHAPE),
    ("Проём", CUTOUT),
    ("Строить", BUILD),
    ("Стена", BUILD_WALL),
    ("Комната", BUILD_ROOM),
    ("Высота стен", BUILD_ALT),
];

/// Tool keys offered with nothing selected, in this order.
const IDLE_CMDS: &[Cmd] = &[Cmd::ToolMove, Cmd::ToolRotate, Cmd::ToolPlace, Cmd::Undo, Cmd::Save, Cmd::Palette];

fn rows(fixed: &[(&str, &str)]) -> Vec<Row> {
    fixed.iter().map(|(k, w)| Row { keys: cmds::fill(k), what: cmds::fill(w) }).collect()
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
    // while something is held the view still moves: said in every table of a drag
    let fly = |mut r: Vec<Row>| {
        if super::flyhold::on(world) {
            r.extend(rows(FLY));
        }
        r
    };
    if let Some(d) = u.hd.drag.as_ref() {
        use super::handles::Part;
        return match d.part {
            Part::Centre | Part::Body => t("carry", "Переносите", fly(rows(CARRY))),
            Part::Ring | Part::Pitch | Part::Roll => t("turn", "Поворачиваете", fly(rows(TURN))),
            _ => t("arrow", "Тянете стрелку", fly(rows(ARROW))),
        };
    }
    if u.grips.busy() {
        return t("grip", "Тянете сторону или угол", fly(rows(GRIP)));
    }
    if let Some(chosen) = &u.area_tool {
        let mut r = rows(AREA);
        // Delete goes to what was clicked last: the chosen area, else what is selected on the map
        if let Some((_, name)) = chosen {
            r.push(Row { keys: "Delete".into(), what: format!("убрать область «{name}»") });
        } else if things + blocks > 0 {
            r.push(Row { keys: "Delete".into(), what: "удалить выбранное на карте".into() });
        }
        r.push(Row { keys: "Esc".into(), what: "отменить начатое, ещё раз — хватит".into() });
        return t("cordon", "Области сборки", r);
    }
    match &u.tool {
        Tool::Block if u.outline.edit.is_some() => t("outline_edit", "Правка углов", rows(OUTLINE_EDIT)),
        Tool::Block if u.block_shape == "outline" => t("block_points", "Блок по точкам", rows(BLOCK_POINTS)),
        Tool::Block if u.block.is_some() => t("block_drag", "Рисуете блок", fly(rows(BLOCK_DRAG))),
        Tool::Block => t("block", "Блок", rows(BLOCK)),
        Tool::Place(_) => t("place", "Ставите вещь", rows(PLACE)),
        Tool::Light => t("light", "Ставите свет", rows(LIGHT)),
        Tool::Thing if u.thing.kind == "mirror" => t("mirror", "Вешаете зеркало", rows(MIRROR)),
        Tool::Thing if u.thing.camera_step().is_some() => t("screen_camera", "Ставите камеру экрана", rows(SCREEN_CAMERA)),
        Tool::Thing if u.thing.kind == "camera_screen" => t("screen", "Вешаете экран", rows(SCREEN)),
        Tool::Thing => t("thing", "Ставите игровой объект", rows(THING)),
        Tool::Prefab(s) if !s.is_empty() => t("prefab", "Ставите заготовку", rows(PREFAB)),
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
            let wheel = |mut r: Vec<Row>| {
                if b.is_some_and(|b| b.held()) && super::flyhold::on(world) {
                    r.insert(2.min(r.len()), rows(&[BUILD_WHEEL]).remove(0));
                }
                r
            };
            match b.map(|b| (b.kind, b.alt_hold.is_some())) {
                Some((crate::build::Kind::Wall | crate::build::Kind::Room, true)) => t("build_alt", "Высота стен", rows(BUILD_ALT)),
                Some((crate::build::Kind::Wall, false)) => t("build_wall", "Стена", wheel(rows(BUILD_WALL))),
                Some((crate::build::Kind::Room, false)) => t("build_room", "Комната", wheel(rows(BUILD_ROOM))),
                _ => t("build", "Строить", wheel(rows(BUILD))),
            }
        }
        Tool::Select | Tool::Move | Tool::Rotate if things > 0 => {
            // the mouse first: the panel shows only its first rows
            let mut r = rows(SELECTED);
            r.extend(cmd_rows(world, cmds::DEFS.iter().filter(|d| matches!(d.need, cmds::Need::Sel | cmds::Need::SelProp)).map(|d| d.cmd)));
            t("selected", "Выбрано", r)
        }
        Tool::Select | Tool::Move | Tool::Rotate if blocks > 0 => {
            let mut r = rows(SELECTED_BLOCKS);
            r.extend(cmd_rows(world, cmds::DEFS.iter().filter(|d| cmds::brush_verb(d.cmd)).map(|d| d.cmd)));
            // the grid keys grow and shrink a building only when it was taken from one of its blocks; else they
            // change the grid
            if world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| s.seed.is_some()) {
                let set = world.resource::<Settings>();
                let (a, b) = (cmds::keys_text(Cmd::GridSmaller, set), cmds::keys_text(Cmd::GridBigger, set));
                if !a.is_empty() || !b.is_empty() {
                    let keys = [a, b].into_iter().filter(|k| !k.is_empty()).collect::<Vec<_>>().join(" / ");
                    r.push(Row { keys, what: "меньше или больше постройки".into() });
                }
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

/// Places that need the panel's corner, such as the picture of a lesson step. A claim holds for the frame it was
/// made in and the next one, since the claimants draw before or after the panel, and lapses by itself once they
/// are gone.
const CLAIMS: &str = "wf_keys_claims";

/// Claim (`Some`) or let go (`None`) a place of the view the open keys panel must not cover.
pub fn claim(ctx: &egui::Context, who: &'static str, at: Option<egui::Rect>) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let all = d.get_temp_mut_or_default::<Vec<(&'static str, u64, egui::Rect)>>(egui::Id::new(CLAIMS));
        all.retain(|(w, p, _)| *w != who && pass <= p + 1);
        if let Some(r) = at {
            all.push((who, pass, r));
        }
    });
}

/// The panel open as `full` would cover a claimed place: it keeps to its title line meanwhile.
fn claimed(ctx: &egui::Context, full: egui::Rect) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Vec<(&'static str, u64, egui::Rect)>>(egui::Id::new(CLAIMS)))
        .is_some_and(|all| all.iter().any(|(_, p, r)| pass <= p + 1 && r.intersects(full)))
}

/// Bottom left of the 3D view; folded to one line by its title, remembered in the settings.
pub fn paint(ctx: &egui::Context, u: &UiState, s: &mut Settings, view: egui::Rect) {
    let t = &u.keys_now;
    // a large interface in a small window, or a docked window beside it, can leave the 3D view narrower than the
    // panel: it would be cut at the view's edge and cover the picture, and the keys are in «Шпаргалка клавиш» anyway
    if t.rows.is_empty() || view.width() < 336.0 {
        return;
    }
    let id = egui::Id::new("keys_now");
    // a lesson card takes the same corner: the panel stands on top of it (its rect is a frame old)
    let card = u.extra.rects.iter().rev().find(|(n, _, _)| n == "lesson:card" || n == "lesson:end").map(|(_, r, _)| *r).filter(|r| r.intersects(view));
    let mut bottom = card.map_or(view.bottom() - 10.0, |c| c.top() - 8.0);
    // the height it had open in a view this wide: its rows grow with the interface and wrap in a narrow view, and a
    // switch pushed above a panel taller than guessed is held down by the view's top, onto the panel
    let open_h = egui::Id::new("keys_now_open_h");
    // per tool state and per view width in steps of 16 points, so a resize by a point does not forget it
    let key = (t.title, t.rows.len(), (view.width() / 16.0) as i32);
    let seen = ctx.data(|d| d.get_temp::<((&'static str, usize, i32), egui::Vec2)>(open_h)).filter(|(k, _)| *k == key).map(|(_, s)| s);
    let full_h = (24.0 + t.rows.len().min(MAX_ROWS) as f32 * 16.0).max(seen.map_or(0.0, |s| s.y));
    // judged by its open width whether it is folded now or not: by the folded one the two would have two ways
    // to stand, and which one showed would depend on how the editor got there
    let w = seen.map_or(316.0, |s| s.x);
    // «С чего начать» sits centred at the bottom; when it reaches this corner the panel stands on top of it
    let starter = egui::Id::new("starter_tiles");
    let (shown, tiles, mine) = ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle, starter)), m.area_rect(starter), m.area_rect(id)));
    if let (true, Some(tiles)) = (shown, tiles) {
        if tiles.left() < view.left() + 10.0 + w {
            bottom = bottom.min(tiles.top() - 8.0);
        }
    }
    // a narrow view (a large interface) has no room for the light switch beside the panel: it stands above
    // it, and when it cannot fit there either the panel keeps to its title line for now
    let day = egui::Id::new("daylight");
    let (day_shown, day_r) = ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle, day)), m.area_rect(day)));
    // and above tall «С чего начать» tiles the open panel itself may not fit: the view's top would hold it over them
    let crowded = bottom - full_h < view.top() + 4.0 || day_shown && day_r.is_some_and(|d| d.left() < view.left() + 10.0 + w && bottom - full_h - 8.0 - d.height() < view.top() + 4.0);
    // not even the title line fits above them: the tiles come first, the keys come back once they are put away
    if bottom - 26.0 < view.top() + 4.0 {
        return;
    }
    // an open tool column that needs the corner to show its whole group
    // (the flag is left as it was when the column closed: the column itself must still be up)
    let column = ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle, egui::Id::new("tool_group_row"))));
    let give_way = column && ctx.data(|d| d.get_temp::<bool>(egui::Id::new(super::toolgroups::KEYS_GIVE_WAY))).unwrap_or(false);
    let full = egui::Rect::from_min_size(egui::pos2(view.left() + 10.0, bottom - full_h), egui::vec2(w, full_h));
    let open = s.keys_panel && !crowded && !give_way && !claimed(ctx, full);
    let r = egui::Area::new(id).order(egui::Order::Middle).pivot(egui::Align2::LEFT_BOTTOM).fixed_pos(egui::pos2(view.left() + 10.0, bottom)).constrain_to(view).show(ctx, |ui| {
        theme::over_view_frame().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.set_max_width(300.0);
            ui.spacing_mut().item_spacing.y = 1.0;
            let head = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (ir, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), ir, Icon::KeysNow, theme::OVER_VIEW_DIM, &u.icons);
                ui.label(egui::RichText::new(format!("{} · клавиши", t.title)).size(12.0).color(theme::OVER_VIEW_DIM));
                let (fr, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                crate::icons::paint(ui.painter(), fr, if open { Icon::Down } else { Icon::Up }, theme::OVER_VIEW_DIM, &u.icons);
            });
            let b = ui.interact(head.response.rect, egui::Id::new("keys_now_head"), egui::Sense::click()).on_hover_text(if s.keys_panel { "Свернуть" } else { "Показать, какие клавиши работают сейчас" });
            theme::mark(ui.ctx(), "keys:toggle", b.rect);
            if b.clicked() {
                s.keys_panel = !s.keys_panel;
            }
            if !open {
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
    // not from the first frame an area shows: egui lays it out once unseen at no width, every word on a line
    if open && mine.is_some() {
        ctx.data_mut(|d| d.insert_temp(open_h, (key, r.response.rect.size())));
    }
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
