//! Named user commands: one list feeds the hotkeys, the command palette, context menus, tooltips and
//! the control port (`run`). A command either switches the interface or turns into an [`Action`].

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::actions::Action;
use crate::editor::{self, Selection};
use crate::icons::Icon;
use crate::scene::to_source;
use crate::settings::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cmd {
    ToolSelect,
    ToolMove,
    ToolRotate,
    ToolPlace,
    ToolLight,
    ToolThing,
    ToolScatter,
    ToolFoliage,
    ToolErase,
    ToolMeasure,
    ToolFigure,
    ToolFaces,
    ToolTerrain,
    ToolBuild,
    ToolBlock,
    ToolVertex,
    ToolClip,
    ToolBevel,
    ToolHole,
    ToolCutout,
    ToolShapeCut,
    ToolLadder,
    ToolDecal,
    Hollow,
    MergeBrushes,
    SubtractBrush,
    ToWorld,
    TieEntity,
    Undo,
    Redo,
    Save,
    Build,
    Focus,
    Ground,
    Align,
    MirrorX,
    MirrorY,
    MirrorZ,
    AlignXMin,
    AlignXMid,
    AlignXMax,
    AlignYMin,
    AlignYMid,
    AlignYMax,
    AlignZMin,
    SpreadX,
    SpreadY,
    Hide,
    ShowAll,
    Isolate,
    Duplicate,
    Copy,
    Paste,
    Delete,
    Group,
    Ungroup,
    RandomYaw,
    RandomScale,
    Natural,
    SameModel,
    InRadius,
    Replace,
    Where,
    WhereNext,
    WherePrev,
    Deselect,
    Props,
    Minimap,
    Night,
    TerrainView,
    WaterCreate,
    WaterPoints,
    FlatPoints,
    FencePoints,
    RoadPoints,
    TerrainNew,
    TerrainImage,
    Sky,
    WorldPanel,
    LitGame,
    GroupThings,
    GroupBuild,
    GroupGround,
    GroupLight,
    GroupGame,
    Legend,
    Settings,
    Help,
    Keys,
    Palette,
    Stats,
    Heavy,
    Limits,
    OptHidden,
    OptDetail,
    OptPortal,
    OptFade,
    Cordon,
    Problems,
    History,
    Checkpoint,
    Bookmark,
    Search,
    Tour,
    ViewTop,
    ViewFront,
    ViewSide,
    GridSmaller,
    GridBigger,
    Snap,
    GroundGrid,
    Markers,
    Daylight,
    CatalogBig,
    FileOpen,
    FileSaveAs,
    FileClose,
    FileVersion,
    FileBackups,
    FileExport,
    FileImport,
    Project,
    About,
}

/// A key with its modifiers; matched exactly (Ctrl+S does not fire S).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub code: KeyCode,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

const fn k(code: KeyCode) -> Key {
    Key { code, ctrl: false, shift: false, alt: false }
}
const fn ctrl(code: KeyCode) -> Key {
    Key { code, ctrl: true, shift: false, alt: false }
}
const fn shift(code: KeyCode) -> Key {
    Key { code, ctrl: false, shift: true, alt: false }
}
const fn alt(code: KeyCode) -> Key {
    Key { code, ctrl: false, shift: false, alt: true }
}
const fn ctrl_shift(code: KeyCode) -> Key {
    Key { code, ctrl: true, shift: true, alt: false }
}
const fn ctrl_alt(code: KeyCode) -> Key {
    Key { code, ctrl: true, shift: false, alt: true }
}

/// When a command makes sense.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Need {
    Always,
    Map,
    Sel,
    SelProp,
}

pub struct Def {
    pub cmd: Cmd,
    pub id: &'static str,
    pub label: &'static str,
    /// Extra words for the palette.
    pub words: &'static str,
    pub icon: Icon,
    pub need: Need,
    pub keys: &'static [Key],
    /// The "Hammer" preset; `None` = same as the default.
    pub hammer: Option<&'static [Key]>,
}

use KeyCode as K;

pub static DEFS: &[Def] = &[
    Def { cmd: Cmd::ToolSelect, id: "tool.select", label: "Инструмент «Выбор»", words: "выбрать указатель select", icon: Icon::Select, need: Need::Always, keys: &[k(K::KeyQ)], hammer: Some(&[shift(K::KeyS)]) },
    Def { cmd: Cmd::ToolMove, id: "tool.move", label: "Инструмент «Переместить»", words: "двигать сдвинуть move", icon: Icon::Move, need: Need::Always, keys: &[k(K::KeyW)], hammer: None },
    Def { cmd: Cmd::ToolRotate, id: "tool.rotate", label: "Инструмент «Повернуть»", words: "вращать поворот rotate", icon: Icon::Rotate, need: Need::Always, keys: &[k(K::KeyE)], hammer: None },
    Def { cmd: Cmd::ToolPlace, id: "tool.place", label: "Поставить вещь из каталога", words: "добавить новая модель place entity", icon: Icon::Place, need: Need::Always, keys: &[k(K::KeyT)], hammer: Some(&[shift(K::KeyE)]) },
    Def { cmd: Cmd::ToolLight, id: "tool.light", label: "Поставить свет", words: "лампа источник light", icon: Icon::Light, need: Need::Map, keys: &[k(K::KeyL)], hammer: None },
    Def { cmd: Cmd::ToolThing, id: "tool.thing", label: "Поставить игровую вещь", words: "точка появления спавн звук огонь дым пар искры свечение отражения spawn sound fire smoke steam spark sprite cubemap entity", icon: Icon::EntSpawn, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolScatter, id: "tool.scatter", label: "Кисть «Рассыпать»", words: "раскидать трава деревья лес scatter", icon: Icon::Scatter, need: Need::Map, keys: &[k(K::KeyB)], hammer: None },
    Def { cmd: Cmd::ToolFoliage, id: "tool.foliage", label: "Кисть «Растения»", words: "растительность лес деревья кусты трава камни foliage", icon: Icon::Scatter, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolErase, id: "tool.erase", label: "Кисть «Стереть»", words: "ластик убрать erase", icon: Icon::Erase, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolMeasure, id: "tool.measure", label: "Линейка", words: "расстояние измерить метры measure", icon: Icon::Measure, need: Need::Map, keys: &[k(K::KeyR)], hammer: None },
    Def { cmd: Cmd::ToolFigure, id: "tool.figure", label: "Фигура игрока", words: "рост человек масштаб", icon: Icon::Figure, need: Need::Map, keys: &[k(K::KeyP)], hammer: None },
    Def { cmd: Cmd::ToolBlock, id: "tool.block", label: "Новый блок", words: "блок браш коробка куб стена пол постройка box brush block cube", icon: Icon::KindBlock, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyB)]) },
    Def { cmd: Cmd::ToolVertex, id: "tool.vertex", label: "Вершины блока", words: "вершины углы рёбра ребро форма скос vertex vertices edge corner shape", icon: Icon::ToolVertex, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyV)]) },
    Def { cmd: Cmd::ToolClip, id: "tool.clip", label: "Отрезать по линии: разрез блока под любым углом", words: "резать разрезать разрез отрезать обрезать пила нож линия наклон наискось скос угол clip cut split slice", icon: Icon::ToolClip, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyX)]) },
    Def { cmd: Cmd::ToolBevel, id: "tool.bevel", label: "Срезать угол блока: ровно или скруглить", words: "срезать угол ребро фаска скос скруглить закруглить округлить кромка bevel chamfer round fillet edge corner", icon: Icon::ToolBevel, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolHole, id: "tool.hole", label: "Отверстие в блоке: круглое, квадратное, арка", words: "отверстие дыра дырка круглая круг квадратная арка люк окно насквозь глубина сверлить hole round circle drill", icon: Icon::Hole, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolLadder, id: "tool.ladder", label: "Приставная лестница: лезть вверх по стене", words: "лестница приставная лезть залезть подняться крыша стена вверх стремянка ladder climb", icon: Icon::BuildStairs, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolDecal, id: "tool.decal", label: "Наклейка: картинка на стену, пол или землю", words: "наклейка картинка надпись знак табличка пятно кровь граффити трещина декаль оверлей decal overlay sticker sign picture", icon: Icon::ToolFaces, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolShapeCut, id: "tool.shapecut", label: "Вырезать форму: круглая дыра, по точкам, оставить только форму", words: "вырезать форму круг круглая дыра отверстие дырка люк по точкам контур многоугольник прямоугольник арка оставить только это обрезать shape cut hole circle round outline points", icon: Icon::ShapeCut, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolCutout, id: "tool.cutout", label: "Проём в стене: прямоугольник, арка, круг, овал", words: "проём дыра отверстие окно дверь арка круг круглое овал вырезать прорезать своя форма opening hole window door arch circle oval cut", icon: Icon::BuildOpening, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Hollow, id: "brush.hollow", label: "Сделать блок полым", words: "полый пустой стены комната коробка hollow room walls", icon: Icon::KindBlock, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::MergeBrushes, id: "brush.merge", label: "Слить блоки в один", words: "слить объединить склеить merge join", icon: Icon::KindBlock, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::SubtractBrush, id: "brush.subtract", label: "Вычесть блок из остальных", words: "вычесть вырезать проём дыра subtract carve hole", icon: Icon::KindBlock, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::ToWorld, id: "brush.to_world", label: "Блоки в мир", words: "мир worldspawn отвязать move to world", icon: Icon::AlignWorld, need: Need::Sel, keys: &[], hammer: Some(&[ctrl_shift(K::KeyW)]) },
    Def { cmd: Cmd::TieEntity, id: "brush.tie", label: "Блоки в сущность (func_detail)", words: "привязать сущность деталь tie entity func_detail", icon: Icon::Group, need: Need::Sel, keys: &[], hammer: Some(&[ctrl(K::KeyT)]) },
    Def { cmd: Cmd::ToolTerrain, id: "tool.terrain", label: "Рельеф: лепить землю", words: "рельеф земля холм яма поднять опустить сгладить выровнять шум краска кисть terrain sculpt displacement", icon: Icon::ToolTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolFaces, id: "tool.faces", label: "Грани и материал", words: "текстура материал грань стена пол покрасить пипетка texture material face", icon: Icon::ToolFaces, need: Need::Map, keys: &[k(K::KeyG)], hammer: Some(&[shift(K::KeyA)]) },
    Def { cmd: Cmd::ToolBuild, id: "tool.build", label: "Строить: стены и комнаты", words: "стена комната дом постройка пол потолок build wall room", icon: Icon::ToolBuild, need: Need::Map, keys: &[k(K::KeyK)], hammer: None },
    Def { cmd: Cmd::Undo, id: "edit.undo", label: "Отменить", words: "назад undo", icon: Icon::Undo, need: Need::Map, keys: &[ctrl(K::KeyZ)], hammer: None },
    Def { cmd: Cmd::Redo, id: "edit.redo", label: "Вернуть", words: "повторить redo", icon: Icon::Redo, need: Need::Map, keys: &[ctrl(K::KeyY), ctrl_shift(K::KeyZ)], hammer: None },
    Def { cmd: Cmd::Save, id: "file.save", label: "Сохранить карту", words: "записать save", icon: Icon::Save, need: Need::Map, keys: &[ctrl(K::KeyS)], hammer: None },
    Def { cmd: Cmd::Build, id: "file.build", label: "Собрать тестовую карту", words: "компиляция запустить build run", icon: Icon::Build, need: Need::Map, keys: &[k(K::F9)], hammer: None },
    Def { cmd: Cmd::Focus, id: "sel.focus", label: "Показать выбранное", words: "подлететь камера фокус focus", icon: Icon::Focus, need: Need::Sel, keys: &[k(K::KeyF)], hammer: Some(&[ctrl(K::KeyE)]) },
    Def { cmd: Cmd::Ground, id: "sel.ground", label: "Поставить на землю", words: "опустить уронить ground", icon: Icon::Ground, need: Need::Sel, keys: &[k(K::End)], hammer: None },
    Def { cmd: Cmd::Align, id: "sel.align", label: "По склону", words: "наклон рельеф align", icon: Icon::Align, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::MirrorX, id: "sel.mirror_x", label: "Зеркально вдоль X (красной стрелки)", words: "отразить зеркало зеркально симметрия перевернуть mirror flip", icon: Icon::Mirror, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::MirrorZ, id: "sel.mirror_z", label: "Зеркально по высоте: перевернуть вверх ногами на месте", words: "отразить зеркало зеркально перевернуть вверх ногами вниз головой подвесить потолок flip upside", icon: Icon::MirrorZ, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::MirrorY, id: "sel.mirror_y", label: "Зеркально вдоль Y (зелёной стрелки)", words: "отразить зеркало зеркально симметрия перевернуть mirror flip", icon: Icon::Mirror, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignXMin, id: "sel.align_x_min", label: "Выровнять вдоль X: к хвосту красной стрелки", words: "выровнять край ровно линия align left", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignXMid, id: "sel.align_x_mid", label: "Выровнять вдоль X: по середине", words: "выровнять середина центр ровно линия align center", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignXMax, id: "sel.align_x_max", label: "Выровнять вдоль X: к острию красной стрелки", words: "выровнять край ровно линия align right", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignYMin, id: "sel.align_y_min", label: "Выровнять вдоль Y: к хвосту зелёной стрелки", words: "выровнять край ровно линия align", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignYMid, id: "sel.align_y_mid", label: "Выровнять вдоль Y: по середине", words: "выровнять середина центр ровно линия align center", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignYMax, id: "sel.align_y_max", label: "Выровнять вдоль Y: к острию зелёной стрелки", words: "выровнять край ровно линия align", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::AlignZMin, id: "sel.align_z_min", label: "Выровнять по низу: на одну высоту", words: "выровнять низ высота пол ровно align bottom", icon: Icon::LineUp, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::SpreadX, id: "sel.spread_x", label: "Расставить поровну вдоль X", words: "поровну равномерно промежутки распределить расставить distribute spread", icon: Icon::Spread, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::SpreadY, id: "sel.spread_y", label: "Расставить поровну вдоль Y", words: "поровну равномерно промежутки распределить расставить distribute spread", icon: Icon::Spread, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Hide, id: "sel.hide", label: "Скрыть выбранное", words: "спрятать hide", icon: Icon::Hide, need: Need::Sel, keys: &[k(K::KeyH)], hammer: None },
    Def { cmd: Cmd::ShowAll, id: "view.show_all", label: "Показать всё скрытое", words: "вернуть unhide", icon: Icon::Show, need: Need::Map, keys: &[alt(K::KeyH)], hammer: Some(&[k(K::KeyU)]) },
    Def { cmd: Cmd::Isolate, id: "sel.isolate", label: "Только выбранное (спрятать остальное)", words: "изолировать одно isolate", icon: Icon::Isolate, need: Need::Map, keys: &[shift(K::KeyH)], hammer: Some(&[ctrl(K::KeyH)]) },
    Def { cmd: Cmd::Duplicate, id: "sel.duplicate", label: "Копия рядом", words: "дублировать клон duplicate", icon: Icon::Copy, need: Need::Sel, keys: &[ctrl(K::KeyD)], hammer: None },
    Def { cmd: Cmd::Copy, id: "sel.copy", label: "Копировать", words: "буфер copy", icon: Icon::ClipCopy, need: Need::Sel, keys: &[ctrl(K::KeyC)], hammer: None },
    Def { cmd: Cmd::Paste, id: "edit.paste", label: "Вставить у курсора", words: "буфер paste", icon: Icon::Paste, need: Need::Map, keys: &[ctrl(K::KeyV)], hammer: None },
    Def { cmd: Cmd::Delete, id: "sel.delete", label: "Удалить", words: "убрать стереть delete", icon: Icon::Delete, need: Need::Sel, keys: &[k(K::Delete)], hammer: None },
    Def { cmd: Cmd::Group, id: "sel.group", label: "Сгруппировать", words: "связать group", icon: Icon::Group, need: Need::Sel, keys: &[ctrl(K::KeyG)], hammer: None },
    Def { cmd: Cmd::Ungroup, id: "sel.ungroup", label: "Разгруппировать", words: "развязать ungroup", icon: Icon::Ungroup, need: Need::Sel, keys: &[ctrl_shift(K::KeyG)], hammer: Some(&[ctrl(K::KeyU)]) },
    Def { cmd: Cmd::RandomYaw, id: "sel.random_yaw", label: "Случайный поворот", words: "развернуть рандом", icon: Icon::RandomYaw, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::RandomScale, id: "sel.random_scale", label: "Случайный размер", words: "масштаб рандом", icon: Icon::RandomScale, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Natural, id: "sel.natural", label: "Сделать естественно", words: "разнообразить натурально поворот размер склон", icon: Icon::Natural, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::SameModel, id: "sel.same_model", label: "Выбрать все такие же", words: "похожие одинаковые same", icon: Icon::SameModel, need: Need::SelProp, keys: &[], hammer: None },
    Def { cmd: Cmd::InRadius, id: "sel.in_radius", label: "Выбрать всё вокруг", words: "радиус рядом", icon: Icon::InRadius, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Replace, id: "sel.replace", label: "Заменить модель…", words: "подменить сменить replace", icon: Icon::Replace, need: Need::SelProp, keys: &[], hammer: None },
    Def { cmd: Cmd::Where, id: "sel.where", label: "Где на карте такие же", words: "найти сколько все экземпляры поиск where", icon: Icon::Where, need: Need::Sel, keys: &[shift(K::KeyF)], hammer: None },
    Def { cmd: Cmd::WhereNext, id: "where.next", label: "К следующему найденному", words: "дальше next", icon: Icon::Next, need: Need::Map, keys: &[k(K::Period)], hammer: None },
    Def { cmd: Cmd::WherePrev, id: "where.prev", label: "К предыдущему найденному", words: "назад prev", icon: Icon::Prev, need: Need::Map, keys: &[k(K::Comma)], hammer: None },
    Def { cmd: Cmd::Deselect, id: "sel.none", label: "Снять выбор", words: "сбросить ничего", icon: Icon::Close, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Props, id: "sel.props", label: "Свойства выбранного", words: "карточка параметры properties", icon: Icon::Select, need: Need::Sel, keys: &[], hammer: Some(&[alt(K::Enter)]) },
    Def { cmd: Cmd::Minimap, id: "view.minimap", label: "Карта сверху", words: "миникарта план", icon: Icon::Minimap, need: Need::Map, keys: &[k(K::KeyM)], hammer: None },
    Def { cmd: Cmd::TerrainImage, id: "terrain.image", label: "Рельеф из картинки высот…", words: "рельеф земля картинка высоты карта высот heightmap png raw r16 горы импорт экспорт", icon: Icon::ToolTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::TerrainNew, id: "terrain.new", label: "Новый рельеф", words: "рельеф земля новая участок холм нарисовать прямоугольник displacement terrain new", icon: Icon::ToolTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WaterCreate, id: "water.create", label: "Создать воду", words: "вода озеро пруд лужа река water lake pond создать нарисовать", icon: Icon::KindWater, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WaterPoints, id: "water.points", label: "Вода по точкам", words: "вода река ручей озеро пруд точки линия контур русло берег water river lake points", icon: Icon::WaterPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FlatPoints, id: "ground.flat_points", label: "Ровная площадка по точкам", words: "ровная площадка выровнять земля контур точки плоско двор площадь flat level area points", icon: Icon::FlatPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FencePoints, id: "build.fence_points", label: "Ограда по точкам", words: "ограда забор частокол изгородь точки линия углы fence points", icon: Icon::FencePoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::RoadPoints, id: "ground.road_points", label: "Дорога по точкам", words: "дорога шоссе асфальт грунтовка булыжник гравий улица тропа путь бордюр обочина точки линия road street path points", icon: Icon::RoadPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::TerrainView, id: "view.terrain", label: "Показать рельеф", words: "рельеф земля смещение displacement terrain участки", icon: Icon::ViewTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Night, id: "view.night", label: "Ночь", words: "темнота луна night", icon: Icon::Night, need: Need::Map, keys: &[k(K::KeyN)], hammer: None },
    Def { cmd: Cmd::Sky, id: "view.sky", label: "Небо карты", words: "skybox", icon: Icon::Sky, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WorldPanel, id: "view.world", label: "Мир: луна, туман и небо", words: "мир атмосфера ночь луна солнце туман небо погода рассвет сумерки skybox fog moon", icon: Icon::Sky, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroupThings, id: "group.things", label: "Инструменты «Вещи»", words: "группа вещи поставить вращать рассыпать стереть линейка", icon: Icon::GroupThings, need: Need::Always, keys: &[k(K::Digit1)], hammer: None },
    Def { cmd: Cmd::GroupBuild, id: "group.build", label: "Инструменты «Строить»", words: "группа строить стены комнаты грани", icon: Icon::GroupBuild, need: Need::Always, keys: &[k(K::Digit2)], hammer: None },
    Def { cmd: Cmd::GroupGround, id: "group.ground", label: "Инструменты «Земля»", words: "группа земля рельеф вода", icon: Icon::GroupGround, need: Need::Always, keys: &[k(K::Digit3)], hammer: None },
    Def { cmd: Cmd::GroupLight, id: "group.light", label: "Инструменты «Свет»", words: "группа свет источник игра глаза звук", icon: Icon::GroupLight, need: Need::Always, keys: &[k(K::Digit4)], hammer: None },
    Def { cmd: Cmd::GroupGame, id: "group.game", label: "Инструменты «Игровое»", words: "группа игровое двери кнопки связи", icon: Icon::EntSpawn, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::LitGame, id: "view.lit_game", label: "Свет как в игре", words: "освещение тени луна лампы lighting", icon: Icon::EntLight, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Legend, id: "view.legend", label: "Легенда значков", words: "значки что это", icon: Icon::Legend, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::Settings, id: "view.settings", label: "Настройки", words: "параметры кадры мышь settings", icon: Icon::Settings, need: Need::Always, keys: &[ctrl(K::Comma)], hammer: None },
    Def { cmd: Cmd::Help, id: "view.help", label: "Справочник: что делает каждый инструмент", words: "справка помощь как пользоваться инструменты гайд инструкция подсказка help guide", icon: Icon::Help, need: Need::Always, keys: &[k(K::F1)], hammer: None },
    Def { cmd: Cmd::Keys, id: "view.keys", label: "Шпаргалка клавиш", words: "горячие клавиши сочетания keys", icon: Icon::SetKeys, need: Need::Always, keys: &[shift(K::F1)], hammer: None },
    Def { cmd: Cmd::Palette, id: "view.palette", label: "Найти команду…", words: "палитра поиск команд", icon: Icon::Palette, need: Need::Always, keys: &[ctrl(K::KeyK), k(K::F3)], hammer: Some(&[ctrl(K::KeyK), ctrl_shift(K::KeyF)]) },
    Def { cmd: Cmd::Stats, id: "view.stats", label: "Статистика карты", words: "сколько счёт количество", icon: Icon::Stats, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Heavy, id: "view.heavy", label: "Что тяжёлое", words: "оптимизация нагрузка тяжёлое тяжело лимиты fps швы t-junction грани блоки облегчить optimize", icon: Icon::Stats, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptHidden, id: "opt.hidden", label: "Невидимые грани", words: "оптимизация невидимые грани пустота nodraw закрасить облегчить", icon: Icon::OptHidden, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptDetail, id: "opt.detail", label: "Мелкие блоки — в детали", words: "оптимизация деталь func_detail мелкие блоки облегчить", icon: Icon::OptDetail, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptPortal, id: "opt.portal", label: "Порталы в дверях", words: "оптимизация портал areaportal двери облегчить", icon: Icon::OptPortal, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Cordon, id: "opt.cordon", label: "Собрать только часть карты", words: "кордон cordon часть карты область рамка собрать только кусок", icon: Icon::OptCordon, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptFade, id: "opt.fade", label: "Дальность мелких вещей", words: "оптимизация дальность исчезновения fade мелкие модели облегчить", icon: Icon::OptFade, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Limits, id: "view.limits", label: "Лимиты карты", words: "оптимизация лимиты пределы движка грани свет сущности переполнение limits", icon: Icon::Problems, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Problems, id: "view.problems", label: "Проблемы", words: "ошибки проверка висит утонул check", icon: Icon::Problems, need: Need::Map, keys: &[alt(K::KeyP)], hammer: None },
    Def { cmd: Cmd::History, id: "view.history", label: "История шагов и варианты", words: "отмена шаги вариант чекпоинт", icon: Icon::History, need: Need::Map, keys: &[ctrl(K::KeyH)], hammer: Some(&[]) },
    Def { cmd: Cmd::Checkpoint, id: "edit.checkpoint", label: "Сохранить вариант…", words: "чекпоинт снимок версия", icon: Icon::Checkpoint, need: Need::Map, keys: &[ctrl_shift(K::KeyS)], hammer: None },
    Def { cmd: Cmd::Bookmark, id: "view.bookmark", label: "Запомнить вид камеры", words: "закладка позиция камера", icon: Icon::Bookmark, need: Need::Map, keys: &[ctrl(K::KeyB)], hammer: None },
    Def { cmd: Cmd::Search, id: "view.search", label: "Поиск вещей", words: "найти каталог", icon: Icon::Search, need: Need::Always, keys: &[ctrl(K::KeyF)], hammer: None },
    Def { cmd: Cmd::Tour, id: "view.tour", label: "Обучение: короткие уроки", words: "обучение урок уроки тур новичок знакомство как пользоваться", icon: Icon::Tour, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewTop, id: "view.2d_top", label: "2D-вид сверху", words: "план орто hammer top", icon: Icon::View2dTop, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewFront, id: "view.2d_front", label: "2D-вид спереди", words: "орто front", icon: Icon::View2dFront, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewSide, id: "view.2d_side", label: "2D-вид сбоку", words: "орто side", icon: Icon::View2dSide, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GridSmaller, id: "view.grid_smaller", label: "Сетка мельче", words: "шаг привязки", icon: Icon::GridSmaller, need: Need::Always, keys: &[k(K::BracketLeft)], hammer: None },
    Def { cmd: Cmd::GridBigger, id: "view.grid_bigger", label: "Сетка крупнее", words: "шаг привязки", icon: Icon::GridBigger, need: Need::Always, keys: &[k(K::BracketRight)], hammer: None },
    Def { cmd: Cmd::Snap, id: "view.snap", label: "Привязка к сетке", words: "snap", icon: Icon::Snap, need: Need::Always, keys: &[], hammer: Some(&[shift(K::KeyW)]) },
    Def { cmd: Cmd::GroundGrid, id: "view.ground_grid", label: "Сетка на земле", words: "сетка размер карты метры границы линии grid", icon: Icon::ViewGrid, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Markers, id: "view.markers", label: "Значки сущностей", words: "значки свет звук иконки markers icons", icon: Icon::ViewMarkers, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::Daylight, id: "view.daylight", label: "Править при свете", words: "свет ровный как в игре ночь освещение daylight", icon: Icon::GroupLight, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::CatalogBig, id: "view.catalog_big", label: "Каталог крупно", words: "каталог модели плитки большой весь экран catalog", icon: Icon::CatalogBig, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FileOpen, id: "file.open", label: "Открыть карту…", words: "файл vmf загрузить open", icon: Icon::FileOpen, need: Need::Always, keys: &[ctrl(K::KeyO)], hammer: None },
    Def { cmd: Cmd::FileSaveAs, id: "file.save_as", label: "Сохранить как…", words: "файл копия новое имя save as", icon: Icon::FileSaveAs, need: Need::Map, keys: &[ctrl_alt(K::KeyS)], hammer: None },
    Def { cmd: Cmd::FileClose, id: "file.close", label: "Закрыть карту", words: "файл начальный экран close", icon: Icon::FileClose, need: Need::Map, keys: &[ctrl(K::KeyW)], hammer: None },
    Def { cmd: Cmd::FileVersion, id: "file.version", label: "Сохранить версию", words: "файл копия номер v012 version", icon: Icon::FileVersion, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FileBackups, id: "file.backups", label: "Копии карты…", words: "резервные автокопия восстановить откат backup", icon: Icon::FileBackups, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FileExport, id: "file.export", label: "Выбранное в VMF…", words: "экспорт сохранить часть export prefab", icon: Icon::FileExport, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FileImport, id: "file.import", label: "Вставить карту…", words: "импорт вставить vmf группа import prefab", icon: Icon::FileImport, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Project, id: "app.project", label: "Проект…", words: "игра контент gmod steam mount vpk gma аддоны инструменты project", icon: Icon::Project, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::About, id: "app.about", label: "О программе", words: "версия автор лицензии about", icon: Icon::About, need: Need::Always, keys: &[], hammer: None },
];

pub fn def(c: Cmd) -> &'static Def {
    DEFS.iter().find(|d| d.cmd == c).expect("every command has a definition")
}

pub fn by_id(id: &str) -> Option<&'static Def> {
    DEFS.iter().find(|d| d.id == id)
}

pub fn keys_of(c: Cmd, set: &Settings) -> &'static [Key] {
    keys_in(c, set.hotkeys == "hammer")
}

pub(crate) fn keys_in(c: Cmd, hammer: bool) -> &'static [Key] {
    let d = def(c);
    if hammer { d.hammer.unwrap_or(d.keys) } else { d.keys }
}

pub fn key_name(key: &Key) -> String {
    let mut s = String::new();
    if key.ctrl {
        s.push_str("Ctrl+");
    }
    if key.alt {
        s.push_str("Alt+");
    }
    if key.shift {
        s.push_str("Shift+");
    }
    let name = match key.code {
        K::Delete => "Del".to_string(),
        K::Space => "Пробел".to_string(),
        K::Backspace => "Backspace".to_string(),
        K::Insert => "Ins".to_string(),
        K::PageUp => "PgUp".to_string(),
        K::PageDown => "PgDn".to_string(),
        K::End => "End".to_string(),
        K::Enter => "Enter".to_string(),
        K::Comma => ",".to_string(),
        K::Period => ".".to_string(),
        K::BracketLeft => "[".to_string(),
        K::BracketRight => "]".to_string(),
        K::Escape => "Esc".to_string(),
        K::Tab => "Tab".to_string(),
        c => {
            let d = format!("{c:?}");
            d.strip_prefix("Key").or_else(|| d.strip_prefix("Digit")).unwrap_or(&d).to_string()
        }
    };
    s.push_str(&name);
    s
}

/// "Ctrl+K или F3", or empty.
pub fn keys_text(c: Cmd, set: &Settings) -> String {
    keys_of(c, set).iter().map(key_name).collect::<Vec<_>>().join(" или ")
}

/// Tooltip text: the label and its keys.
pub fn tip(c: Cmd, set: &Settings) -> String {
    let k = keys_text(c, set);
    if k.is_empty() { def(c).label.to_string() } else { format!("{} ({k})", def(c).label) }
}

/// What the command needs, checked against the current state.
pub fn enabled(c: Cmd, ready: bool, sel: usize, sel_props: usize) -> bool {
    match def(c).need {
        Need::Always => true,
        Need::Map => ready,
        Need::Sel => ready && sel > 0,
        Need::SelProp => ready && sel_props > 0,
    }
}

/// Commands bound to this key press in the active preset.
pub fn bound(set: &Settings, code: KeyCode, ctrl: bool, shift: bool, alt: bool) -> Option<Cmd> {
    bound_in(set.hotkeys == "hammer", &Key { code, ctrl, shift, alt })
}

fn bound_in(hammer: bool, key: &Key) -> Option<Cmd> {
    DEFS.iter().find_map(|d| d.hammer.filter(|_| hammer).unwrap_or(d.keys).contains(key).then_some(d.cmd))
}

pub const DIGITS: [KeyCode; 9] = [K::Digit1, K::Digit2, K::Digit3, K::Digit4, K::Digit5, K::Digit6, K::Digit7, K::Digit8, K::Digit9];

/// What the key presses reach in the editor's current state, besides the table itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyCtx {
    pub hammer: bool,
    pub mode: crate::modes::Mode,
    /// How many tools the strip of a work mode shows: its number keys take them.
    pub mode_tools: usize,
    /// Keys without Ctrl and Alt that the tool in hand keeps for itself (R turns the model in hand…).
    pub kept: Vec<KeyCode>,
    /// Keys taken with any modifiers (R while a handle drag carries something).
    pub held: Vec<KeyCode>,
    /// A text field has the keyboard: no key runs anything.
    pub typing: bool,
    /// A drag or the right button is down (the keys fly the camera): only the work modes switch.
    pub busy: bool,
    /// The large catalogue covers the view: only the keys that do not touch the map behind it work.
    pub covered: bool,
}

/// What still works over the large catalogue.
const OVER_CATALOGUE: [Cmd; 6] = [Cmd::Palette, Cmd::Search, Cmd::Help, Cmd::Keys, Cmd::Save, Cmd::Settings];

/// What one key press does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Press {
    Cmd(Cmd),
    /// Alt and a number: that work mode.
    Mode(crate::modes::Mode),
    /// A number in a work mode: the tool at this place of its strip.
    ModeTool(usize),
}

/// The one answer to «what does this key do now», used by the key handler and by the key caps on buttons.
/// Esc, Tab, the keys of the large catalogue and the fly keys under the right button are handled before it.
pub fn resolve(kc: &KeyCtx, key: &Key) -> Option<Press> {
    if kc.typing {
        return None;
    }
    let digit = DIGITS.iter().position(|d| *d == key.code);
    if key.alt && !key.ctrl && !key.shift {
        if let Some(m) = digit.and_then(crate::modes::by_key) {
            return Some(Press::Mode(m));
        }
    }
    if kc.busy || kc.held.contains(&key.code) {
        return None;
    }
    if kc.covered {
        return bound_in(kc.hammer, key).filter(|c| OVER_CATALOGUE.contains(c)).map(Press::Cmd);
    }
    let plain = !key.ctrl && !key.alt;
    if plain && kc.kept.contains(&key.code) {
        return None;
    }
    // in a work mode the numbers belong to its strip, a number past its end does nothing
    if kc.mode != crate::modes::Mode::All && plain && !key.shift {
        if let Some(i) = digit {
            return (i < kc.mode_tools).then_some(Press::ModeTool(i));
        }
    }
    // a key of a tool of another mode does nothing here
    bound_in(kc.hammer, key).filter(|c| crate::modes::allows_cmd(kc.mode, *c)).map(Press::Cmd)
}

/// The first key of the command that does run it now, if any.
pub fn live_key(kc: &KeyCtx, c: Cmd) -> Option<Key> {
    keys_in(c, kc.hammer).iter().copied().find(|k| resolve(kc, k) == Some(Press::Cmd(c)))
}

/// The number key that takes the tool at place `i` of a work mode's strip now.
pub fn mode_tool_key(kc: &KeyCtx, i: usize) -> Option<Key> {
    let k = k(*DIGITS.get(i)?);
    (resolve(kc, &k) == Some(Press::ModeTool(i))).then_some(k)
}

/// Alt and the mode's number.
pub fn mode_key(kc: &KeyCtx, m: crate::modes::Mode) -> Option<Key> {
    DIGITS.iter().map(|d| alt(*d)).find(|k| resolve(kc, k) == Some(Press::Mode(m)))
}

/// Hammer preset clashes: the same key on two commands. Empty when the table is sound.
#[cfg(test)]
pub fn clashes(hammer: bool) -> Vec<String> {
    let mut seen: Vec<(Key, &str)> = Vec::new();
    let mut out = Vec::new();
    for d in DEFS {
        let keys = if hammer { d.hammer.unwrap_or(d.keys) } else { d.keys };
        for k in keys {
            if let Some((_, other)) = seen.iter().find(|(s, _)| s == k) {
                out.push(format!("{}: {} и {}", key_name(k), other, d.id));
            }
            seen.push((*k, d.id));
        }
    }
    out
}

/// The map-changing half of the commands; tools and windows are switched by `ui::ui_command`.
pub fn to_action(world: &mut World, c: Cmd) -> Option<Action> {
    let sel: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    Some(match c {
        Cmd::Undo => Action::Undo,
        Cmd::Redo => Action::Redo,
        Cmd::Save => Action::Save { path: None },
        Cmd::Build => {
            crate::buildjob::open_dialog();
            return None;
        }
        Cmd::Focus => Action::Focus { ids: None },
        Cmd::Ground => Action::Ground { ids: None },
        Cmd::Align => Action::Align { ids: None },
        Cmd::MirrorX | Cmd::MirrorY | Cmd::MirrorZ | Cmd::AlignXMin | Cmd::AlignXMid | Cmd::AlignXMax | Cmd::AlignYMin | Cmd::AlignYMid | Cmd::AlignYMax | Cmd::AlignZMin | Cmd::SpreadX | Cmd::SpreadY => {
            Action::Arrange { op: def(c).id.trim_start_matches("sel.").to_string() }
        }
        Cmd::Hide => Action::Hide { ids: None },
        Cmd::ShowAll => Action::Show { ids: None },
        Cmd::Duplicate => Action::Duplicate { ids: None, offset: None },
        Cmd::Hollow => Action::Brush(crate::brushes::BrushReq { op: "hollow".into(), ..Default::default() }),
        Cmd::MergeBrushes => Action::Brush(crate::brushes::BrushReq { op: "merge".into(), ..Default::default() }),
        Cmd::SubtractBrush => Action::Brush(crate::brushes::BrushReq { op: "subtract".into(), ..Default::default() }),
        Cmd::ToWorld => Action::Brush(crate::brushes::BrushReq { op: "to_world".into(), ..Default::default() }),
        Cmd::TieEntity => Action::Brush(crate::brushes::BrushReq { op: "tie".into(), ..Default::default() }),
        Cmd::Copy => Action::Copy { ids: None },
        Cmd::Delete => Action::Delete { ids: None },
        Cmd::Group => Action::Group { ids: None, ungroup: false },
        Cmd::Ungroup => Action::Group { ids: None, ungroup: true },
        Cmd::RandomYaw => Action::Randomize { ids: None, yaw: Some(180.0), tilt: None, scale: None, seed: None },
        Cmd::RandomScale => Action::Randomize { ids: None, yaw: Some(0.0), tilt: None, scale: Some([0.85, 1.15]), seed: None },
        Cmd::Natural => Action::Natural { ids: None, seed: None },
        Cmd::Isolate => Action::Isolate,
        Cmd::SameModel => Action::SelectLike { same_model: true, radius: None, center: None, layers: None, add: false },
        Cmd::InRadius => Action::SelectLike { same_model: false, radius: Some(512.0), center: None, layers: None, add: false },
        Cmd::Where => Action::Where { ids: Some(sel), model: None, class: None, step: None, select_all: false, clear: false, exact: false, tag: None, site: None, layer: None, expr: None },
        Cmd::WhereNext => Action::Where { ids: None, model: None, class: None, step: Some(1), select_all: false, clear: false, exact: false, tag: None, site: None, layer: None, expr: None },
        Cmd::WherePrev => Action::Where { ids: None, model: None, class: None, step: Some(-1), select_all: false, clear: false, exact: false, tag: None, site: None, layer: None, expr: None },
        Cmd::Deselect => Action::Select { ids: None, add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: true },
        Cmd::Minimap => Action::Minimap { show: Some(!world.resource::<crate::minimap::Minimap>().show), refresh: false, path: None },
        Cmd::Night => Action::Env { night: Some(!world.resource::<crate::env::EnvState>().night), sky: None },
        Cmd::Sky => Action::Env { night: None, sky: Some(!world.resource::<crate::env::EnvState>().sky) },
        Cmd::LitGame => {
            let mut lit = world.resource_mut::<crate::lit::Lit>();
            lit.want = Some(if lit.mode == crate::lit::Mode::Flat { crate::lit::Mode::Fast } else { crate::lit::Mode::Flat });
            return None;
        }
        Cmd::Paste => {
            // a picture copied after the editor's own last copy is what the hand means: it becomes a texture
            let own = world.get_resource::<crate::tools::Clip>().is_some_and(|c| !c.ents.is_empty());
            if !crate::collab::client::shared() && (!own || crate::content::clip::newer_than_copy()) && crate::content::clip::may_hold_picture() {
                let sticker = world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Decal));
                return Some(Action::Assets(crate::content::AssetsReq::PastePicture { png: None, sticker, or_paste: own }));
            }
            let at = world.get_resource::<crate::ui::UiState>().and_then(|u| u.hit.map(|h| h.0)).map(to_source);
            Action::Paste { pos: at }
        }
        Cmd::Bookmark => Action::Bookmark { save: Some(String::new()), go: None, delete: None },
        // with brushes selected, [ and ] change how much of the building is taken
        Cmd::GridSmaller | Cmd::GridBigger if sel.is_empty() && world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| s.seed.is_some()) => {
            Action::Brush(crate::brushes::BrushReq { op: if c == Cmd::GridSmaller { "shrink" } else { "grow" }.into(), ..Default::default() })
        }
        Cmd::GridSmaller | Cmd::GridBigger => {
            let g = world.resource::<editor::ViewState>().grid;
            Action::View { foliage: None, foliage_distance: None, snap: None, grid: Some(editor::grid_step(g, c == Cmd::GridBigger)), angle_snap: None }
        }
        Cmd::Snap => Action::View { foliage: None, foliage_distance: None, snap: Some(!world.resource::<editor::ViewState>().snap), grid: None, angle_snap: None },
        Cmd::FileOpen => Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::Open }),
        Cmd::FileSaveAs => Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::SaveAs }),
        Cmd::FileClose => Action::App(crate::app::AppReq::Close { force: false }),
        Cmd::FileVersion => Action::SaveVersion(crate::app::history::VersionReq {}),
        Cmd::FileBackups => Action::Backups(crate::app::history::BackupsReq::Show { show: Some(true) }),
        Cmd::FileExport => Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::Export }),
        Cmd::FileImport => Action::App(crate::app::AppReq::Dialog { kind: crate::app::DialogKind::Import }),
        Cmd::Project => Action::Project(crate::app::project::ProjectReq::Show { show: Some(true) }),
        Cmd::About => Action::App(crate::app::AppReq::About { show: Some(true) }),
        _ => return None,
    })
}

/// The command table for the `run` command and the cheat sheet.
pub fn table(set: &Settings) -> Value {
    json!(DEFS
        .iter()
        .map(|d| json!({"id": d.id, "label": d.label, "keys": keys_text(d.cmd, set), "icon": d.icon.id()}))
        .collect::<Vec<_>>())
}

/// Whether the map is up, how much is selected and how many of those are props.
pub fn counts(world: &World) -> (bool, usize, usize) {
    let ready = world.resource::<crate::Loaded>().done && world.get_resource::<editor::Editor>().is_some();
    let sel = world.resource::<Selection>();
    let props = world.get_resource::<editor::Editor>().map(|ed| sel.ids.iter().filter(|id| ed.doc.get(**id).and_then(crate::scene::prop_model).is_some()).count()).unwrap_or(0);
    (ready, sel.ids.len(), props)
}

/// The verbs that also work on a brush selection.
pub fn brush_verb(c: Cmd) -> bool {
    matches!(c, Cmd::Delete | Cmd::Duplicate | Cmd::Hide | Cmd::Ground | Cmd::MirrorX | Cmd::MirrorY | Cmd::MirrorZ | Cmd::AlignXMin | Cmd::AlignXMid | Cmd::AlignXMax | Cmd::AlignYMin | Cmd::AlignYMid | Cmd::AlignYMax | Cmd::AlignZMin | Cmd::SpreadX | Cmd::SpreadY | Cmd::Hollow | Cmd::MergeBrushes | Cmd::SubtractBrush | Cmd::ToWorld | Cmd::TieEntity)
}

/// `counts` for one command: the verbs that also work on brushes count a brush selection.
pub fn counts_for(world: &World, c: Cmd) -> (bool, usize, usize) {
    let (ready, sel, props) = counts(world);
    if sel == 0 && brush_verb(c) {
        let brushes = world.get_resource::<crate::brushes::BrushSel>().map_or(0, |b| b.ids.len());
        return (ready, brushes, props);
    }
    (ready, sel, props)
}

pub fn need_text(n: Need) -> &'static str {
    match n {
        Need::Always => "nothing",
        Need::Map => "a loaded map",
        Need::Sel => "a selection",
        Need::SelProp => "a selected prop",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_no_clashes() {
        let mut ids: Vec<&str> = DEFS.iter().map(|d| d.id).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(n, ids.len());
        assert!(clashes(false).is_empty(), "{:?}", clashes(false));
        assert!(clashes(true).is_empty(), "{:?}", clashes(true));
    }

    #[test]
    fn names() {
        assert_eq!(key_name(&ctrl_shift(K::KeyG)), "Ctrl+Shift+G");
        assert_eq!(key_name(&k(K::BracketLeft)), "[");
    }
}
