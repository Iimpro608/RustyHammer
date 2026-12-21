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
    FaceSync,
    ToolTerrain,
    ToolBuild,
    ToolBlock,
    ToolVertex,
    ToolClip,
    ToolBevel,
    ToolHole,
    ToolCutout,
    ToolShapeCut,
    ToolModelCut,
    /// «Проём / вырез»: one entry for every way to make a hole, the variant picked on its card.
    ToolCut,
    ToolLadder,
    ToolDecal,
    Hollow,
    MergeBrushes,
    SubtractBrush,
    JoinBrushes,
    ReachBrush,
    EdgeStrip,
    Cover,
    Taper,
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
    Cut,
    Paste,
    PastePlace,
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
    WallPaint,
    TerrainImage,
    GroundSelect,
    GroundMaterial,
    GroundScale,
    GroundDelete,
    GroundLay,
    GroundAdd,
    SkyPick,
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
    OptOverlap,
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
    ViewLayout,
    GridSmaller,
    GridBigger,
    Snap,
    GroundGrid,
    WorkGrid,
    BlockSizes,
    Markers,
    Daylight,
    CatalogBig,
    FileOpen,
    FileSaveAs,
    FileClose,
    TabNext,
    TabPrev,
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
    Def { cmd: Cmd::ToolThing, id: "tool.thing", label: "Поставить объект игры", words: "объекты энтити сущности каталог точка появления спавн звук огонь дым пар искры свечение отражения оружие патроны аптечка броня зарядник нпс житель существо зомби телепорт опасная толкающая зона область триггер дверь кнопка рычаг надпись подсказка любой класс spawn sound fire smoke steam spark sprite cubemap weapon ammo health npc teleport trigger door button entity fgd", icon: Icon::GroupObjects, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolScatter, id: "tool.scatter", label: "Кисть «Рассыпать»", words: "раскидать трава деревья лес scatter", icon: Icon::Scatter, need: Need::Map, keys: &[k(K::KeyB)], hammer: None },
    Def { cmd: Cmd::ToolFoliage, id: "tool.foliage", label: "Кисть «Растения»", words: "растительность лес деревья кусты трава камни foliage", icon: Icon::Foliage, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolErase, id: "tool.erase", label: "Кисть «Стереть»", words: "ластик убрать erase", icon: Icon::Erase, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolMeasure, id: "tool.measure", label: "Линейка", words: "расстояние измерить метры measure", icon: Icon::Measure, need: Need::Map, keys: &[k(K::KeyR)], hammer: None },
    Def { cmd: Cmd::ToolFigure, id: "tool.figure", label: "Фигура игрока", words: "рост человек масштаб", icon: Icon::Figure, need: Need::Map, keys: &[k(K::KeyP)], hammer: None },
    Def { cmd: Cmd::ToolBlock, id: "tool.block", label: "Новый блок", words: "блок браш коробка куб стена пол постройка box brush block cube", icon: Icon::KindBlock, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyB)]) },
    Def { cmd: Cmd::ToolVertex, id: "tool.vertex", label: "Вершины блока", words: "вершины углы рёбра ребро форма скос vertex vertices edge corner shape", icon: Icon::ToolVertex, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyV)]) },
    Def { cmd: Cmd::ToolClip, id: "tool.clip", label: "Отрезать по линии: разрез блока под любым углом", words: "резать разрезать разрез отрезать обрезать пила нож линия наклон наискось скос угол clip cut split slice", icon: Icon::ToolClip, need: Need::Map, keys: &[], hammer: Some(&[shift(K::KeyX)]) },
    Def { cmd: Cmd::ToolBevel, id: "tool.bevel", label: "Срезать угол блока: ровно или скруглить", words: "срезать угол ребро фаска скос скруглить закруглить округлить кромка bevel chamfer round fillet edge corner", icon: Icon::ToolBevel, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolHole, id: "tool.hole", label: "Отверстие в блоке: круглое, квадратное, арка", words: "отверстие дыра дырка круглая круг квадратная арка люк окно насквозь глубина сверлить hole round circle drill", icon: Icon::Hole, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolLadder, id: "tool.ladder", label: "Приставная лестница: лезть вверх по стене", words: "лестница приставная лезть залезть подняться крыша стена вверх стремянка ladder climb", icon: Icon::Ladder, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolDecal, id: "tool.decal", label: "Наклейка: картинка на стену, пол или землю", words: "наклейка картинка надпись знак табличка пятно кровь граффити трещина декаль оверлей decal overlay sticker sign picture", icon: Icon::ToolDecal, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolShapeCut, id: "tool.shapecut", label: "Вырезать форму: круглая дыра, по точкам, оставить только форму", words: "вырезать форму круг круглая дыра отверстие дырка люк по точкам контур многоугольник прямоугольник арка оставить только это обрезать shape cut hole circle round outline points", icon: Icon::ShapeCut, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolCut, id: "tool.cut", label: "Проём / вырез: дверь, окно, отверстие, своя форма", words: "проём вырез вырезать дыра отверстие окно дверь арка ворота люк круг квадрат своя форма по точкам насквозь глубина opening hole cut window door arch", icon: Icon::ToolCut, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolModelCut, id: "tool.modelcut", label: "Проём под модель: дверь или окно в стене", words: "проём под модель дверь окно вдвинуть прорезать стену вырез модель door window model opening cut", icon: Icon::ModelCut, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ToolCutout, id: "tool.cutout", label: "Проём в стене: прямоугольник, арка, круг, овал", words: "проём дыра отверстие окно дверь арка круг круглое овал вырезать прорезать своя форма opening hole window door arch circle oval cut", icon: Icon::Cutout, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Hollow, id: "brush.hollow", label: "Сделать блок полым", words: "полый пустой стены комната коробка hollow room walls", icon: Icon::Hollow, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::MergeBrushes, id: "brush.merge", label: "Слить блоки в один", words: "слить объединить склеить merge join", icon: Icon::Merge, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::SubtractBrush, id: "brush.subtract", label: "Вычесть блок из остальных", words: "вычесть вырезать проём дыра subtract carve hole", icon: Icon::Subtract, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::JoinBrushes, id: "brush.join", label: "Состыковать блоки: встык, без нахлёста", words: "состыковать стык встык сварка сварить соединить примкнуть подогнать развилка развязка перекрёсток дороги нахлёст обрезать join weld fit junction fork", icon: Icon::Join, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::ReachBrush, id: "brush.reach", label: "Дотянуть блок до другого: вытянуть гранью и поставить встык", words: "дотянуть вытянуть продлить удлинить достать дотянуть до стены упереть примкнуть стык встык extend reach stretch", icon: Icon::Reach, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::EdgeStrip, id: "brush.edge_strip", label: "Полоса вдоль края: тротуар, ограждение, вторая полоса", words: "полоса край вдоль тротуар бордюр ограждение отбойник обочина кайма вторая полоса дорога кромка пешеходная strip edge sidewalk pavement curb barrier border lane", icon: Icon::EdgeStrip, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Cover, id: "brush.cover", label: "Накрыть сверху: плита по форме выбранных блоков", words: "накрыть крышка колпак плита верх сверху зубец навес козырёк перекрытие закрыть проём кольцо cap cover slab top", icon: Icon::Cover, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::Taper, id: "brush.taper", label: "Сузить кверху: верх блока меньше низа, бока наклонные", words: "сузить скос откос пирамида трапеция цоколь сужение наклон бока усечённая расширить кверху книзу taper batter plinth frustum", icon: Icon::Taper, need: Need::Sel, keys: &[], hammer: None },
    Def { cmd: Cmd::ToWorld, id: "brush.to_world", label: "Блоки в мир", words: "мир worldspawn отвязать move to world", icon: Icon::AlignWorld, need: Need::Sel, keys: &[], hammer: Some(&[ctrl_shift(K::KeyW)]) },
    Def { cmd: Cmd::TieEntity, id: "brush.tie", label: "Блоки в сущность (func_detail)", words: "привязать сущность деталь tie entity func_detail", icon: Icon::Tie, need: Need::Sel, keys: &[], hammer: Some(&[ctrl(K::KeyT)]) },
    Def { cmd: Cmd::ToolTerrain, id: "tool.terrain", label: "Рельеф: лепить землю", words: "рельеф земля холм яма поднять опустить сгладить выровнять шум краска кисть terrain sculpt displacement", icon: Icon::ToolTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FaceSync, id: "face.sync", label: "Синхронизировать текстуру", words: "синхронизировать подряд текстура рисунок стыки углы швы без разрывов одним куском обёртка кирпич кладка грани блоки sync wrap texture seams", icon: Icon::ToolFaces, need: Need::Map, keys: &[], hammer: None },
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
    Def { cmd: Cmd::Copy, id: "sel.copy", label: "Копировать", words: "буфер copy другая карта", icon: Icon::ClipCopy, need: Need::Sel, keys: &[ctrl(K::KeyC)], hammer: None },
    Def { cmd: Cmd::Cut, id: "sel.cut", label: "Вырезать", words: "буфер cut убрать перенести другая карта", icon: Icon::ClipCut, need: Need::Sel, keys: &[ctrl(K::KeyX)], hammer: None },
    Def { cmd: Cmd::Paste, id: "edit.paste", label: "Вставить у курсора", words: "буфер paste другая карта", icon: Icon::Paste, need: Need::Map, keys: &[ctrl(K::KeyV)], hammer: None },
    Def { cmd: Cmd::PastePlace, id: "edit.paste_place", label: "Вставить на прежнее место", words: "вставить то же место прежнее место туда же вернуть восстановить на место координаты другая карта копия буфер paste in place", icon: Icon::PastePlace, need: Need::Map, keys: &[ctrl_shift(K::KeyV)], hammer: None },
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
    Def { cmd: Cmd::Props, id: "sel.props", label: "Свойства выбранного", words: "карточка параметры properties", icon: Icon::Props, need: Need::Sel, keys: &[], hammer: Some(&[alt(K::Enter)]) },
    Def { cmd: Cmd::Minimap, id: "view.minimap", label: "Карта сверху", words: "миникарта план", icon: Icon::Minimap, need: Need::Map, keys: &[k(K::KeyM)], hammer: None },
    Def { cmd: Cmd::TerrainImage, id: "terrain.image", label: "Рельеф из картинки высот…", words: "рельеф земля картинка высоты карта высот heightmap png raw r16 горы импорт экспорт", icon: Icon::TerrainImage, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WallPaint, id: "face.wallpaint", label: "Красить эту сторону: мох, грязь поверх стены", words: "красить покрасить сторона стена мох грязь трава пятна швы кладка поверх смесь кисть wall paint moss blend dirt", icon: Icon::WallPaint, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::TerrainNew, id: "terrain.new", label: "Новый рельеф", words: "рельеф земля новая участок холм нарисовать прямоугольник displacement terrain new", icon: Icon::TerrainNew, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundSelect, id: "ground.select", label: "Выбрать всю землю", words: "земля рельеф вся выбрать выделить грунт пол поверхность ground terrain select all", icon: Icon::GroundAll, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundMaterial, id: "ground.material", label: "Материал всей земли…", words: "земля рельеф материал текстура вид трава грязь камень песок покрасить всю сменить ground terrain material texture", icon: Icon::GroundMaterial, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundScale, id: "ground.scale", label: "Размер рисунка земли…", words: "земля рельеф размер рисунка текстуры масштаб крупнее мельче крупно мелко растянуть ground terrain texture scale size", icon: Icon::GroundMaterial, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundDelete, id: "ground.delete", label: "Удалить всю землю…", words: "земля рельеф удалить убрать стереть всю ground terrain delete remove", icon: Icon::GroundDelete, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundLay, id: "ground.lay", label: "Положить землю…", words: "земля рельеф положить вернуть восстановить ровная новая пол ground terrain restore lay flat", icon: Icon::GroundLay, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroundAdd, id: "ground.add", label: "Добавить землю…", words: "земля рельеф добавить ещё рядом ярус этаж уровень ниже выше расширить прилепить ground terrain add tier level floor", icon: Icon::GroundAdd, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::SkyPick, id: "view.sky_pick", label: "Небо…", words: "небо выбрать сменить скайбокс облака закат ночь картинка неба sky skybox skyname", icon: Icon::SkyPick, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WaterCreate, id: "water.create", label: "Создать воду", words: "вода озеро пруд лужа река water lake pond создать нарисовать", icon: Icon::KindWater, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WaterPoints, id: "water.points", label: "Вода по точкам", words: "вода река ручей озеро пруд точки линия контур русло берег water river lake points", icon: Icon::WaterPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FlatPoints, id: "ground.flat_points", label: "Ровная площадка по точкам", words: "ровная площадка выровнять земля контур точки плоско двор площадь flat level area points", icon: Icon::FlatPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FencePoints, id: "build.fence_points", label: "Ограда по точкам", words: "ограда забор частокол изгородь точки линия углы fence points", icon: Icon::FencePoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::RoadPoints, id: "ground.road_points", label: "Дорога по точкам", words: "дорога шоссе асфальт грунтовка булыжник гравий улица тропа путь бордюр обочина точки линия road street path points", icon: Icon::RoadPoints, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::TerrainView, id: "view.terrain", label: "Показать рельеф", words: "рельеф земля смещение displacement terrain участки", icon: Icon::ViewTerrain, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Night, id: "view.night", label: "Ночь", words: "темнота луна night", icon: Icon::Night, need: Need::Map, keys: &[k(K::KeyN)], hammer: None },
    Def { cmd: Cmd::Sky, id: "view.sky", label: "Небо карты", words: "skybox", icon: Icon::Sky, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WorldPanel, id: "view.world", label: "Мир: луна, туман и небо", words: "мир атмосфера ночь луна солнце туман небо погода рассвет сумерки skybox fog moon", icon: Icon::World, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GroupThings, id: "group.things", label: "Инструменты «Вещи»", words: "группа вещи поставить вращать рассыпать стереть линейка", icon: Icon::GroupThings, need: Need::Always, keys: &[k(K::Digit1)], hammer: None },
    Def { cmd: Cmd::GroupBuild, id: "group.build", label: "Инструменты «Строить»", words: "группа строить стены комнаты грани", icon: Icon::GroupBuild, need: Need::Always, keys: &[k(K::Digit2)], hammer: None },
    Def { cmd: Cmd::GroupGround, id: "group.ground", label: "Инструменты «Земля»", words: "группа земля рельеф вода", icon: Icon::GroupGround, need: Need::Always, keys: &[k(K::Digit3)], hammer: None },
    Def { cmd: Cmd::GroupLight, id: "group.light", label: "Инструменты «Свет»", words: "группа свет источник игра глаза звук", icon: Icon::GroupLight, need: Need::Always, keys: &[k(K::Digit4)], hammer: None },
    Def { cmd: Cmd::GroupGame, id: "group.game", label: "Объекты игры", words: "группа объекты игровое энтити сущности двери кнопки зоны триггеры появление entity", icon: Icon::GroupObjects, need: Need::Always, keys: &[k(K::Digit5)], hammer: None },
    Def { cmd: Cmd::LitGame, id: "view.lit_game", label: "Свет как в игре", words: "освещение тени луна лампы lighting", icon: Icon::EntLight, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Legend, id: "view.legend", label: "Легенда значков", words: "значки что это", icon: Icon::Legend, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::Settings, id: "view.settings", label: "Настройки", words: "параметры кадры мышь settings", icon: Icon::Settings, need: Need::Always, keys: &[ctrl(K::Comma)], hammer: None },
    Def { cmd: Cmd::Help, id: "view.help", label: "Справочник: что делает каждый инструмент", words: "справка помощь как пользоваться инструменты гайд инструкция подсказка help guide", icon: Icon::Help, need: Need::Always, keys: &[k(K::F1)], hammer: None },
    Def { cmd: Cmd::Keys, id: "view.keys", label: "Шпаргалка клавиш", words: "горячие клавиши сочетания keys", icon: Icon::SetKeys, need: Need::Always, keys: &[shift(K::F1)], hammer: None },
    Def { cmd: Cmd::Palette, id: "view.palette", label: "Найти команду…", words: "палитра поиск команд", icon: Icon::Palette, need: Need::Always, keys: &[ctrl(K::KeyK), k(K::F3)], hammer: Some(&[ctrl(K::KeyK), ctrl_shift(K::KeyF)]) },
    Def { cmd: Cmd::Stats, id: "view.stats", label: "Статистика карты", words: "сколько счёт количество", icon: Icon::Stats, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Heavy, id: "view.heavy", label: "Что тяжёлое", words: "оптимизация нагрузка тяжёлое тяжело лимиты fps швы t-junction грани блоки облегчить optimize", icon: Icon::Heavy, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptOverlap, id: "opt.overlap", label: "Блоки друг в друге", words: "оптимизация блоки друг в друге внутри обрезать пересечение лишний одинаковый", icon: Icon::OptOverlap, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptHidden, id: "opt.hidden", label: "Невидимые грани", words: "оптимизация невидимые грани пустота nodraw закрасить облегчить", icon: Icon::OptHidden, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptDetail, id: "opt.detail", label: "Мелкие блоки — в детали", words: "оптимизация деталь func_detail мелкие блоки облегчить", icon: Icon::OptDetail, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptPortal, id: "opt.portal", label: "Порталы в дверях", words: "оптимизация портал areaportal двери облегчить", icon: Icon::OptPortal, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Cordon, id: "opt.cordon", label: "Собрать только часть карты", words: "кордон cordon часть карты область сборки области рамка собрать только кусок", icon: Icon::OptCordon, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::OptFade, id: "opt.fade", label: "Дальность мелких вещей", words: "оптимизация дальность исчезновения fade мелкие модели облегчить", icon: Icon::OptFade, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Limits, id: "view.limits", label: "Лимиты карты", words: "оптимизация лимиты пределы движка грани свет сущности переполнение limits", icon: Icon::Limits, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::Problems, id: "view.problems", label: "Проблемы", words: "ошибки проверка висит утонул check", icon: Icon::Problems, need: Need::Map, keys: &[alt(K::KeyP)], hammer: None },
    Def { cmd: Cmd::History, id: "view.history", label: "История шагов и варианты", words: "отмена шаги вариант чекпоинт", icon: Icon::History, need: Need::Map, keys: &[ctrl(K::KeyH)], hammer: Some(&[]) },
    Def { cmd: Cmd::Checkpoint, id: "edit.checkpoint", label: "Сохранить вариант…", words: "чекпоинт снимок версия", icon: Icon::Checkpoint, need: Need::Map, keys: &[ctrl_shift(K::KeyS)], hammer: None },
    Def { cmd: Cmd::Bookmark, id: "view.bookmark", label: "Запомнить вид камеры", words: "закладка позиция камера", icon: Icon::Bookmark, need: Need::Map, keys: &[ctrl(K::KeyB)], hammer: None },
    Def { cmd: Cmd::Search, id: "view.search", label: "Поиск вещей", words: "найти каталог", icon: Icon::Search, need: Need::Always, keys: &[ctrl(K::KeyF)], hammer: None },
    Def { cmd: Cmd::Tour, id: "view.tour", label: "Обучение: короткие уроки", words: "обучение урок уроки тур новичок знакомство как пользоваться", icon: Icon::Tour, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewTop, id: "view.2d_top", label: "2D-вид сверху", words: "план орто hammer top", icon: Icon::View2dTop, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewFront, id: "view.2d_front", label: "2D-вид спереди", words: "орто front", icon: Icon::View2dFront, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewSide, id: "view.2d_side", label: "2D-вид сбоку", words: "орто side", icon: Icon::View2dSide, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::ViewLayout, id: "view.layout", label: "3D и 2D-виды рядом", words: "раскладка четыре вида план сверху 2d hammer layout", icon: Icon::ViewLayout, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::GridSmaller, id: "view.grid_smaller", label: "Сетка мельче", words: "шаг привязки", icon: Icon::GridSmaller, need: Need::Always, keys: &[k(K::BracketLeft)], hammer: None },
    Def { cmd: Cmd::GridBigger, id: "view.grid_bigger", label: "Сетка крупнее", words: "шаг привязки", icon: Icon::GridBigger, need: Need::Always, keys: &[k(K::BracketRight)], hammer: None },
    Def { cmd: Cmd::Snap, id: "view.snap", label: "Привязка к сетке", words: "snap", icon: Icon::Snap, need: Need::Always, keys: &[], hammer: Some(&[shift(K::KeyW)]) },
    Def { cmd: Cmd::GroundGrid, id: "view.ground_grid", label: "Сетка на земле", words: "сетка размер карты метры границы линии grid", icon: Icon::ViewGrid, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::WorkGrid, id: "view.work_grid", label: "Сетка у курсора", words: "сетка шаг привязка клетки ориентир точка где работаю блок grid snap", icon: Icon::ViewGrid, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::BlockSizes, id: "view.block_sizes", label: "Размеры при работе", words: "размер размеры длина ширина высота габариты метры единицы подписи сдвиг блок фундамент пол вода зона dimensions size", icon: Icon::Measure, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::Markers, id: "view.markers", label: "Значки сущностей", words: "значки свет звук иконки markers icons", icon: Icon::ViewMarkers, need: Need::Always, keys: &[], hammer: None },
    Def { cmd: Cmd::Daylight, id: "view.daylight", label: "Править при свете", words: "свет ровный как в игре ночь освещение daylight", icon: Icon::Daylight, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::CatalogBig, id: "view.catalog_big", label: "Каталог крупно", words: "каталог модели плитки большой весь экран catalog", icon: Icon::CatalogBig, need: Need::Map, keys: &[], hammer: None },
    Def { cmd: Cmd::FileOpen, id: "file.open", label: "Открыть карту…", words: "файл vmf загрузить open", icon: Icon::FileOpen, need: Need::Always, keys: &[ctrl(K::KeyO)], hammer: None },
    Def { cmd: Cmd::FileSaveAs, id: "file.save_as", label: "Сохранить как…", words: "файл копия новое имя save as", icon: Icon::FileSaveAs, need: Need::Map, keys: &[ctrl_alt(K::KeyS)], hammer: None },
    Def { cmd: Cmd::FileClose, id: "file.close", label: "Закрыть карту", words: "файл начальный экран close", icon: Icon::FileClose, need: Need::Map, keys: &[ctrl(K::KeyW)], hammer: None },
    Def { cmd: Cmd::TabNext, id: "file.tab_next", label: "Следующая вкладка", words: "вкладки карты переключить другая карта tab", icon: Icon::TabNext, need: Need::Map, keys: &[ctrl(K::Tab)], hammer: None },
    Def { cmd: Cmd::TabPrev, id: "file.tab_prev", label: "Предыдущая вкладка", words: "вкладки карты переключить назад tab", icon: Icon::TabPrev, need: Need::Map, keys: &[ctrl_shift(K::Tab)], hammer: None },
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

fn index(c: Cmd) -> usize {
    DEFS.iter().position(|d| d.cmd == c).expect("every command has a definition")
}

/// The preset's own keys of a command, before anything the user set.
pub fn preset_keys(c: Cmd, hammer: bool) -> &'static [Key] {
    let d = def(c);
    if hammer { d.hammer.unwrap_or(d.keys) } else { d.keys }
}

/// Keys the user gave commands, by command id, as written in the settings file: «Ctrl+Shift+KeyG». A command
/// that is not here keeps its preset keys; an empty list means no key. Read leniently: a damaged entry or a
/// command that no longer exists is dropped, never the rest of the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct UserKeys(pub std::collections::BTreeMap<String, Vec<String>>);

impl<'de> serde::Deserialize<'de> for UserKeys {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let mut out = std::collections::BTreeMap::new();
        if let Value::Object(m) = v {
            for (id, list) in m {
                if by_id(&id).is_none() {
                    continue;
                }
                let Value::Array(a) = list else { continue };
                let keys: Vec<String> = a.iter().filter_map(|x| x.as_str()).filter(|s| parse_key(s).is_some()).map(str::to_string).collect();
                // a list that had keys and lost them all to damage is dropped, so the preset comes back
                if keys.is_empty() && !a.is_empty() {
                    continue;
                }
                out.insert(id, keys);
            }
        }
        Ok(UserKeys(out))
    }
}

/// Keys that can be given to a command: letters, digits, F-keys, signs, the keys over the arrows, the keypad.
const BINDABLE: &[KeyCode] = &[
    K::KeyA, K::KeyB, K::KeyC, K::KeyD, K::KeyE, K::KeyF, K::KeyG, K::KeyH, K::KeyI, K::KeyJ, K::KeyK, K::KeyL, K::KeyM,
    K::KeyN, K::KeyO, K::KeyP, K::KeyQ, K::KeyR, K::KeyS, K::KeyT, K::KeyU, K::KeyV, K::KeyW, K::KeyX, K::KeyY, K::KeyZ,
    K::Digit0, K::Digit1, K::Digit2, K::Digit3, K::Digit4, K::Digit5, K::Digit6, K::Digit7, K::Digit8, K::Digit9,
    K::F1, K::F2, K::F3, K::F4, K::F5, K::F6, K::F7, K::F8, K::F9, K::F10, K::F11, K::F12,
    K::Comma, K::Period, K::Slash, K::Semicolon, K::Quote, K::BracketLeft, K::BracketRight, K::Backslash, K::Minus, K::Equal, K::Backquote,
    K::Space, K::Enter, K::Backspace, K::Delete, K::Insert, K::Home, K::End, K::PageUp, K::PageDown, K::Escape, K::Tab,
    K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight,
    K::Numpad0, K::Numpad1, K::Numpad2, K::Numpad3, K::Numpad4, K::Numpad5, K::Numpad6, K::Numpad7, K::Numpad8, K::Numpad9,
    K::NumpadAdd, K::NumpadSubtract, K::NumpadMultiply, K::NumpadDivide, K::NumpadDecimal, K::NumpadEnter,
];

/// The modifier keys themselves: pressed alone they are not a key of a command.
pub fn is_modifier(code: KeyCode) -> bool {
    matches!(code, K::ControlLeft | K::ControlRight | K::ShiftLeft | K::ShiftRight | K::AltLeft | K::AltRight | K::SuperLeft | K::SuperRight)
}

/// A key as the settings file keeps it: «Ctrl+Alt+Shift+KeyG». The code's own name, so no sign of the key
/// itself is mistaken for the «+» between parts.
pub fn key_code_text(key: &Key) -> String {
    format!("{}{}{}{:?}", if key.ctrl { "Ctrl+" } else { "" }, if key.alt { "Alt+" } else { "" }, if key.shift { "Shift+" } else { "" }, key.code)
}

pub fn parse_key(s: &str) -> Option<Key> {
    let mut parts: Vec<&str> = s.trim().split('+').collect();
    let last = parts.pop()?;
    let code = *BINDABLE.iter().find(|c| format!("{c:?}") == last)?;
    let mut key = k(code);
    for p in parts {
        match p {
            "Ctrl" => key.ctrl = true,
            "Alt" => key.alt = true,
            "Shift" => key.shift = true,
            _ => return None,
        }
    }
    Some(key)
}

/// Why a key cannot be given to a command, in words for the key list; None when it can.
pub fn reserved(key: &Key) -> Option<&'static str> {
    let plain = !key.ctrl && !key.alt && !key.shift;
    if !BINDABLE.contains(&key.code) {
        return Some("эту клавишу редактор не различает");
    }
    if key.code == K::Escape {
        return Some("Esc всегда закрывает и отменяет");
    }
    if key.code == K::Tab && !key.ctrl {
        return Some("Tab перебирает то, что под курсором");
    }
    if key.code == K::F12 && plain {
        return Some("F12 делает снимок экрана");
    }
    if key.alt && !key.ctrl && !key.shift && DIGITS.iter().position(|d| *d == key.code).and_then(crate::modes::by_key).is_some() {
        return Some("Alt с цифрой переключает режимы работы");
    }
    None
}

/// The keys in use: the preset with what the user set over it. One table answers the key handler, the caps
/// on buttons, tooltips, menus, «Клавиши сейчас», the key list and lessons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binds {
    pub hammer: bool,
    /// Keys of each command, in the order of `DEFS`.
    keys: Vec<Vec<Key>>,
}

impl Default for Binds {
    fn default() -> Self {
        Binds::new(false, &UserKeys::default())
    }
}

impl Binds {
    #[cfg(test)]
    pub fn preset(hammer: bool) -> std::sync::Arc<Binds> {
        std::sync::Arc::new(Binds::new(hammer, &UserKeys::default()))
    }

    /// A key the user gave a command wins over a preset key of another one; two commands the file gives
    /// the same key (a hand-edited file) keep it on the first.
    pub fn new(hammer: bool, user: &UserKeys) -> Binds {
        let mut keys = vec![Vec::new(); DEFS.len()];
        let mut own = vec![false; DEFS.len()];
        let mut taken: Vec<Key> = Vec::new();
        for (i, d) in DEFS.iter().enumerate() {
            let Some(list) = user.0.get(d.id) else { continue };
            own[i] = true;
            for key in list.iter().filter_map(|s| parse_key(s)) {
                if reserved(&key).is_none() && !taken.contains(&key) {
                    taken.push(key);
                    keys[i].push(key);
                }
            }
        }
        for (i, d) in DEFS.iter().enumerate() {
            if !own[i] {
                keys[i] = preset_keys(d.cmd, hammer).iter().copied().filter(|k| !taken.contains(k)).collect();
            }
        }
        Binds { hammer, keys }
    }

    pub fn keys(&self, c: Cmd) -> &[Key] {
        &self.keys[index(c)]
    }

    /// The keys differ from the preset's.
    pub fn changed(&self, c: Cmd) -> bool {
        self.keys(c) != preset_keys(c, self.hammer)
    }

    /// The command this key press runs in the table, before modes and tools have their say.
    pub fn bound(&self, key: &Key) -> Option<Cmd> {
        self.keys.iter().position(|ks| ks.contains(key)).map(|i| DEFS[i].cmd)
    }

    /// The same key on two commands; empty when the table is sound.
    #[cfg(test)]
    pub fn clashes(&self) -> Vec<String> {
        let mut seen: Vec<(Key, &str)> = Vec::new();
        let mut out = Vec::new();
        for (i, d) in DEFS.iter().enumerate() {
            for k in &self.keys[i] {
                if let Some((_, other)) = seen.iter().find(|(s, _)| s == k) {
                    out.push(format!("{}: {} и {}", key_name(k), other, d.id));
                }
                seen.push((*k, d.id));
            }
        }
        out
    }
}

/// `user` with `c` on `key` alone; the command that had the key keeps its other keys.
pub fn assign(user: &mut UserKeys, hammer: bool, c: Cmd, key: Key) {
    let now = Binds::new(hammer, user);
    if let Some(other) = now.bound(&key).filter(|o| *o != c) {
        let rest: Vec<String> = now.keys(other).iter().filter(|k| **k != key).map(key_code_text).collect();
        user.0.insert(def(other).id.to_string(), rest);
    }
    user.0.insert(def(c).id.to_string(), vec![key_code_text(&key)]);
}

/// No key on `c`.
pub fn clear(user: &mut UserKeys, c: Cmd) {
    user.0.insert(def(c).id.to_string(), Vec::new());
}

/// `c` back on its preset keys; those another command holds now are taken from it.
pub fn reset(user: &mut UserKeys, hammer: bool, c: Cmd) {
    let now = Binds::new(hammer, user);
    for key in preset_keys(c, hammer) {
        if let Some(other) = now.bound(key).filter(|o| *o != c) {
            let rest: Vec<String> = Binds::new(hammer, user).keys(other).iter().filter(|k| *k != key).map(key_code_text).collect();
            user.0.insert(def(other).id.to_string(), rest);
        }
    }
    user.0.remove(def(c).id);
    // a command left with exactly its preset keys needs no entry
    let after = Binds::new(hammer, user);
    user.0.retain(|id, _| by_id(id).is_some_and(|d| after.keys(d.cmd) != preset_keys(d.cmd, hammer)));
}

/// Other commands whose key `c` would take back on «Вернуть как было».
pub fn reset_takes(binds: &Binds, c: Cmd) -> Vec<(Key, Cmd)> {
    preset_keys(c, binds.hammer).iter().filter_map(|k| binds.bound(k).filter(|o| *o != c).map(|o| (*k, o))).collect()
}

static ACTIVE: std::sync::RwLock<Option<(String, UserKeys, std::sync::Arc<Binds>)>> = std::sync::RwLock::new(None);

/// The keys these settings give; the last answer is kept, so this is cheap on every frame.
pub fn binds_for(set: &Settings) -> std::sync::Arc<Binds> {
    if let Ok(a) = ACTIVE.read() {
        if let Some((h, u, b)) = a.as_ref() {
            if *h == set.hotkeys && *u == set.keys {
                return b.clone();
            }
        }
    }
    let b = std::sync::Arc::new(Binds::new(set.hotkeys == "hammer", &set.keys));
    if let Ok(mut a) = ACTIVE.write() {
        *a = Some((set.hotkeys.clone(), set.keys.clone(), b.clone()));
    }
    b
}

/// The keys in use, for text that is written without the settings at hand.
pub fn active() -> std::sync::Arc<Binds> {
    ACTIVE.read().ok().and_then(|a| a.as_ref().map(|(_, _, b)| b.clone())).unwrap_or_default()
}

/// The key to name in a sentence: the command's first key now, or its name in quotes when it has none.
pub fn kt(c: Cmd) -> String {
    kt_in(&active(), c)
}

fn kt_in(b: &Binds, c: Cmd) -> String {
    b.keys(c).first().map(key_name).unwrap_or_else(|| if crate::lang::en() { format!("“{}”", crate::lang::tr(def(c).label)) } else { format!("«{}»", def(c).label) })
}

/// `{key:edit.undo}` in a text (lessons, the guide) becomes that command's key now, `{mouse:left}` the mouse
/// emblem (`crate::mouse`).
pub fn fill(text: &str) -> String {
    fill_in(&active(), &crate::lang::tr(text))
}

fn fill_in(b: &Binds, text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{key:") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 5..];
        match tail.find('}').and_then(|end| by_id(&tail[..end]).map(|d| (end, d))) {
            Some((end, d)) => {
                rest = &tail[end + 1..];
                // «(F)» after a word just goes when the command has no key; elsewhere its name stands in
                if b.keys(d.cmd).is_empty() && out.ends_with(" (") && rest.starts_with(')') {
                    out.truncate(out.len() - 2);
                    rest = &rest[1..];
                } else {
                    out.push_str(&kt_in(b, d.cmd));
                }
            }
            None => {
                out.push_str("{key:");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    crate::mouse::fill(&out)
}

pub fn keys_of(c: Cmd, set: &Settings) -> Vec<Key> {
    binds_for(set).keys(c).to_vec()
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
        K::Slash => "/".to_string(),
        K::Backslash => "\\".to_string(),
        K::Semicolon => ";".to_string(),
        K::Quote => "'".to_string(),
        K::Minus => "-".to_string(),
        K::Equal => "=".to_string(),
        K::Backquote => "`".to_string(),
        K::ArrowUp => "Вверх".to_string(),
        K::ArrowDown => "Вниз".to_string(),
        K::ArrowLeft => "Влево".to_string(),
        K::ArrowRight => "Вправо".to_string(),
        K::NumpadAdd => "Num плюс".to_string(),
        K::NumpadSubtract => "Num минус".to_string(),
        K::NumpadMultiply => "Num *".to_string(),
        K::NumpadDivide => "Num /".to_string(),
        K::NumpadDecimal => "Num .".to_string(),
        K::NumpadEnter => "Num Enter".to_string(),
        c => {
            let d = format!("{c:?}");
            if let Some(n) = d.strip_prefix("Numpad") {
                return format!("{s}Num {n}");
            }
            d.strip_prefix("Key").or_else(|| d.strip_prefix("Digit")).unwrap_or(&d).to_string()
        }
    };
    s.push_str(&name);
    s
}

/// "Ctrl+K или F3", or empty.
pub fn keys_text(c: Cmd, set: &Settings) -> String {
    keys_of(c, set).iter().map(key_name).collect::<Vec<_>>().join(crate::lang::or())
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

pub const DIGITS: [KeyCode; 9] = [K::Digit1, K::Digit2, K::Digit3, K::Digit4, K::Digit5, K::Digit6, K::Digit7, K::Digit8, K::Digit9];

/// What the key presses reach in the editor's current state, besides the table itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyCtx {
    pub binds: std::sync::Arc<Binds>,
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
        return kc.binds.bound(key).filter(|c| OVER_CATALOGUE.contains(c)).map(Press::Cmd);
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
    kc.binds.bound(key).filter(|c| crate::modes::allows_cmd(kc.mode, *c)).map(Press::Cmd)
}

/// The first key of the command that does run it now, if any.
pub fn live_key(kc: &KeyCtx, c: Cmd) -> Option<Key> {
    kc.binds.keys(c).iter().copied().find(|k| resolve(kc, k) == Some(Press::Cmd(c)))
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
        Cmd::FaceSync => {
            let on = world.get_resource::<crate::faces::FaceSel>().is_some_and(|s| s.wrap);
            Action::Face(crate::faces::FaceReq { op: "wrap".into(), on: Some(!on), ..Default::default() })
        }
        Cmd::Hollow => Action::Brush(crate::brushes::BrushReq { op: "hollow".into(), ..Default::default() }),
        Cmd::MergeBrushes => Action::Brush(crate::brushes::BrushReq { op: "merge".into(), ..Default::default() }),
        Cmd::SubtractBrush => Action::Brush(crate::brushes::BrushReq { op: "subtract".into(), ..Default::default() }),
        Cmd::JoinBrushes => Action::Brush(crate::brushes::BrushReq { op: "join".into(), ..Default::default() }),
        Cmd::ReachBrush => Action::Brush(crate::brushes::BrushReq { op: "reach".into(), ..Default::default() }),
        Cmd::EdgeStrip => {
            // a road takes a band in its record; any other block a strip along its longest outer edge
            let road = world.get_resource::<crate::brushes::BrushView>().and_then(|v| v.road.as_ref().map(|r| r.rec));
            match road {
                Some(rec) => Action::Shape(crate::shape::ShapeReq { op: "band_add".into(), rec: Some(rec), left: Some(false), ..Default::default() }),
                None => Action::Brush(crate::brushes::BrushReq { op: "edge_strip".into(), side: Some(0), ..Default::default() }),
            }
        }
        Cmd::Cover => Action::Cover(crate::cover::CoverReq::Open),
        Cmd::Taper => Action::Taper(crate::taper::TaperReq::Open),
        Cmd::ToWorld => Action::Brush(crate::brushes::BrushReq { op: "to_world".into(), ..Default::default() }),
        Cmd::TieEntity => Action::Brush(crate::brushes::BrushReq { op: "tie".into(), ..Default::default() }),
        Cmd::Copy => Action::Copy { ids: None, brushes: None },
        Cmd::Cut => Action::Cut,
        Cmd::Delete => Action::Delete { ids: None },
        Cmd::Group => Action::Group { ids: None, ungroup: false },
        Cmd::Ungroup => Action::Group { ids: None, ungroup: true },
        Cmd::RandomYaw => Action::Randomize { ids: None, yaw: Some(180.0), tilt: None, scale: None, seed: None },
        Cmd::RandomScale => Action::Randomize { ids: None, yaw: Some(0.0), tilt: None, scale: Some([0.85, 1.15]), seed: None },
        Cmd::Natural => Action::Natural { ids: None, seed: None },
        Cmd::Isolate => Action::Isolate,
        Cmd::SameModel => Action::SelectLike { same_model: true, radius: None, center: None, layers: None, add: false },
        Cmd::InRadius => Action::SelectLike { same_model: false, radius: Some(512.0), center: None, layers: None, add: false },
        Cmd::Where => Action::Where { ids: Some(sel), model: None, class: None, step: None, select_all: false, clear: false, exact: false, tag: None, layer: None, expr: None },
        Cmd::WhereNext => Action::Where { ids: None, model: None, class: None, step: Some(1), select_all: false, clear: false, exact: false, tag: None, layer: None, expr: None },
        Cmd::WherePrev => Action::Where { ids: None, model: None, class: None, step: Some(-1), select_all: false, clear: false, exact: false, tag: None, layer: None, expr: None },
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
            let own = world.get_resource::<crate::tools::Clip>().is_some_and(|c| !c.is_empty());
            if !crate::collab::client::shared() && (!own || crate::content::clip::newer_than_copy()) && crate::content::clip::may_hold_picture() && !crate::mapclip::system_holds_piece() {
                let sticker = world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Decal));
                return Some(Action::Assets(crate::content::AssetsReq::PastePicture { png: None, sticker, or_paste: own }));
            }
            // over a flat view the paste lands where its pointer is
            let at = world.get_resource::<crate::ui::UiState>().and_then(|u| u.flat_point().or_else(|| u.hit.map(|h| to_source(h.0))));
            Action::Paste { pos: at, in_place: false }
        }
        Cmd::PastePlace => Action::Paste { pos: None, in_place: true },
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
        Cmd::FileClose => Action::Tabs(crate::tabs::TabsReq::Close { index: None, path: None, choice: None }),
        Cmd::TabNext => Action::Tabs(crate::tabs::TabsReq::Next { back: false }),
        Cmd::TabPrev => Action::Tabs(crate::tabs::TabsReq::Next { back: true }),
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

/// The verbs that also work on a brush or mixed selection.
pub fn brush_verb(c: Cmd) -> bool {
    matches!(c, Cmd::Delete | Cmd::Duplicate | Cmd::Copy | Cmd::Cut | Cmd::Hide | Cmd::Ground | Cmd::Focus | Cmd::Group | Cmd::Ungroup | Cmd::MirrorX | Cmd::MirrorY | Cmd::MirrorZ | Cmd::AlignXMin | Cmd::AlignXMid | Cmd::AlignXMax | Cmd::AlignYMin | Cmd::AlignYMid | Cmd::AlignYMax | Cmd::AlignZMin | Cmd::SpreadX | Cmd::SpreadY | Cmd::Hollow | Cmd::MergeBrushes | Cmd::SubtractBrush | Cmd::JoinBrushes | Cmd::ReachBrush | Cmd::EdgeStrip | Cmd::Cover | Cmd::Taper | Cmd::ToWorld | Cmd::TieEntity)
}

/// `counts` for one command: the verbs that also work on brushes count both selected entities and brushes.
pub fn counts_for(world: &World, c: Cmd) -> (bool, usize, usize) {
    let (ready, sel, props) = counts(world);
    if sel == 0 && matches!(c, Cmd::Delete | Cmd::Deselect | Cmd::Copy | Cmd::Cut) && crate::groundsel::selected(world) {
        return (ready, world.resource::<crate::groundsel::GroundSel>().ids.len(), props);
    }
    let held = if matches!(c, Cmd::Copy) { crate::collab::client::held_copy(world).map_or(0, |(p, b)| p.len() + b.len()) } else { 0 };
    if brush_verb(c) {
        let brushes = world.get_resource::<crate::brushes::BrushSel>().map_or(0, |b| b.ids.len());
        return (ready, sel + brushes + held, props);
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
        for hammer in [false, true] {
            let b = Binds::preset(hammer);
            assert!(b.clashes().is_empty(), "{:?}", b.clashes());
            // every preset key can be written to the file and read back, and none is one the list refuses
            for d in DEFS {
                for key in preset_keys(d.cmd, hammer) {
                    assert_eq!(parse_key(&key_code_text(key)), Some(*key), "{}", d.id);
                    assert_eq!(reserved(key), None, "{}", d.id);
                }
            }
        }
    }

    /// A command without a row in `DEFS` takes the editor down the first time a menu, the key list or a hint
    /// looks it up; the enum has no list of its variants, so they are read from this file.
    #[test]
    fn every_command_has_a_definition() {
        let src = include_str!("cmds.rs");
        let body = src.split("pub enum Cmd {").nth(1).and_then(|s| s.split('}').next()).expect("the enum");
        let defined: std::collections::HashSet<String> = DEFS.iter().map(|d| format!("{:?}", d.cmd)).collect();
        let variants: Vec<&str> = body.lines().map(|l| l.trim().trim_end_matches(',')).filter(|l| !l.is_empty() && !l.starts_with("//") && !l.starts_with('#')).collect();
        assert!(variants.len() > 50, "the enum was not read: {variants:?}");
        let missing: Vec<&&str> = variants.iter().filter(|v| !defined.contains(**v)).collect();
        assert!(missing.is_empty(), "commands without a definition: {missing:?}");
        for d in DEFS {
            assert!(std::ptr::eq(def(d.cmd), d), "{} is defined twice", d.id);
        }
    }

    #[test]
    fn a_taken_key_moves_to_the_new_command() {
        let mut u = UserKeys::default();
        let b = Binds::new(false, &u);
        assert_eq!(b.bound(&k(K::KeyQ)), Some(Cmd::ToolSelect));
        assert_eq!(b.bound(&ctrl(K::KeyS)), Some(Cmd::Save));
        assign(&mut u, false, Cmd::Save, k(K::KeyQ));
        let b = Binds::new(false, &u);
        assert_eq!(b.keys(Cmd::Save), &[k(K::KeyQ)]);
        assert!(b.keys(Cmd::ToolSelect).is_empty());
        assert_eq!(b.bound(&ctrl(K::KeyS)), None);
        assert!(b.changed(Cmd::Save) && b.changed(Cmd::ToolSelect) && !b.changed(Cmd::Undo));
        assert!(b.clashes().is_empty());
        // a command with two keys keeps the one not taken
        assign(&mut u, false, Cmd::Night, k(K::F3));
        assert_eq!(Binds::new(false, &u).keys(Cmd::Palette), &[ctrl(K::KeyK)]);
        // back as it was: Save takes Ctrl+S again, Q stays where it is until Выбор is put back too
        reset(&mut u, false, Cmd::Save);
        let b = Binds::new(false, &u);
        assert_eq!(b.keys(Cmd::Save), &[ctrl(K::KeyS)]);
        assert_eq!(reset_takes(&b, Cmd::ToolSelect), vec![]);
        reset(&mut u, false, Cmd::ToolSelect);
        assert_eq!(Binds::new(false, &u).keys(Cmd::ToolSelect), &[k(K::KeyQ)]);
        // the preset key another command took is taken back from it
        assign(&mut u, false, Cmd::Hide, k(K::KeyM));
        let b = Binds::new(false, &u);
        assert_eq!(reset_takes(&b, Cmd::Minimap), vec![(k(K::KeyM), Cmd::Hide)]);
        assert_eq!(reset_takes(&b, Cmd::Hide), vec![]);
        reset(&mut u, false, Cmd::Minimap);
        let b = Binds::new(false, &u);
        assert_eq!(b.keys(Cmd::Minimap), &[k(K::KeyM)]);
        assert!(b.keys(Cmd::Hide).is_empty());
        clear(&mut u, Cmd::Undo);
        assert!(Binds::new(false, &u).keys(Cmd::Undo).is_empty());
    }

    #[test]
    fn own_keys_hold_over_either_preset() {
        let mut u = UserKeys::default();
        assign(&mut u, false, Cmd::ToolBuild, shift(K::KeyS));
        // in the Hammer set Shift+S is «Выбор»: the user's key wins there too
        let h = Binds::new(true, &u);
        assert_eq!(h.bound(&shift(K::KeyS)), Some(Cmd::ToolBuild));
        assert!(h.keys(Cmd::ToolSelect).is_empty());
        assert!(h.clashes().is_empty());
    }

    #[test]
    fn some_keys_cannot_be_given() {
        assert!(reserved(&k(K::Escape)).is_some());
        assert!(reserved(&k(K::Tab)).is_some());
        assert!(reserved(&alt(K::Digit3)).is_some());
        assert!(reserved(&k(K::F12)).is_some());
        assert!(reserved(&ctrl(K::F12)).is_none());
        assert!(reserved(&k(K::ShiftLeft)).is_some());
        // a file that gives one anyway is not obeyed
        let mut u = UserKeys::default();
        u.0.insert("file.save".into(), vec!["Escape".into()]);
        assert!(Binds::new(false, &u).keys(Cmd::Save).is_empty());
    }

    #[test]
    fn keys_survive_the_settings_file() {
        let mut s = Settings::default();
        assign(&mut s.keys, false, Cmd::Save, ctrl_shift(K::KeyQ));
        clear(&mut s.keys, Cmd::Night);
        s.fov = 80.0;
        let text = serde_json::to_string_pretty(&s).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back, s);
        let b = Binds::new(false, &back.keys);
        assert_eq!(b.keys(Cmd::Save), &[ctrl_shift(K::KeyQ)]);
        assert!(b.keys(Cmd::Night).is_empty());
        assert_eq!(key_name(&b.keys(Cmd::Save)[0]), "Ctrl+Shift+Q");
    }

    #[test]
    fn a_damaged_key_list_keeps_the_other_settings() {
        // keys of the wrong shape: the preset comes back, the field of view stays
        for keys in [r#"5"#, r#""Ctrl+S""#, r#"[1, 2]"#, r#"null"#] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"fov": 80, "keys": {keys}}}"#)).unwrap();
            assert_eq!(s.fov, 80.0);
            assert!(s.keys.0.is_empty(), "{keys}");
        }
        // a broken entry, a command that is gone and a bad key drop alone; the good one stays
        let s: Settings = serde_json::from_str(r#"{"fov": 80, "keys": {"file.save": ["Ctrl+Nope"], "gone.cmd": ["KeyQ"], "view.night": "KeyN", "edit.undo": ["Ctrl+KeyU", 7], "sel.hide": []}}"#).unwrap();
        assert_eq!(s.fov, 80.0);
        let b = Binds::new(false, &s.keys);
        assert_eq!(b.keys(Cmd::Save), &[ctrl(K::KeyS)]);
        assert_eq!(b.keys(Cmd::Night), &[k(K::KeyN)]);
        assert_eq!(b.keys(Cmd::Undo), &[ctrl(K::KeyU)]);
        assert!(b.keys(Cmd::Hide).is_empty());
        // a file from before own keys
        let s: Settings = serde_json::from_str(r#"{"fov": 80, "hotkeys": "hammer"}"#).unwrap();
        assert_eq!(Binds::new(true, &s.keys), *Binds::preset(true));
    }

    #[test]
    fn texts_name_the_key_in_use() {
        let mut u = UserKeys::default();
        let b = Binds::new(false, &u);
        assert_eq!(fill_in(&b, "Отменить — {key:edit.undo}."), "Отменить — Ctrl+Z.");
        assert_eq!(fill_in(&b, "{key:nope} {key:"), "{key:nope} {key:");
        assign(&mut u, false, Cmd::Undo, ctrl(K::KeyU));
        clear(&mut u, Cmd::Help);
        let b = Binds::new(false, &u);
        assert_eq!(fill_in(&b, "{key:edit.undo} отменит, {key:view.help}"), format!("Ctrl+U отменит, «{}»", def(Cmd::Help).label));
        assert_eq!(fill_in(&b, "Справочник ({key:view.help}), отмена ({key:edit.undo})"), "Справочник, отмена (Ctrl+U)");
    }

    #[test]
    fn names() {
        assert_eq!(key_name(&ctrl_shift(K::KeyG)), "Ctrl+Shift+G");
        assert_eq!(key_name(&k(K::BracketLeft)), "[");
    }
}
