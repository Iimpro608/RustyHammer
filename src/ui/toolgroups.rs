//! Tool groups on the left strip: «Вещи», «Строить», «Земля», «Свет». A group's tools open as a column to
//! the right of the strip (still called its row in marks and reports) and stay while one of them is in hand; keys 1–4 open them, Esc goes back to
//! «Двигать». A new tool is one row in [`TOOLS`]; the work modes (`crate::modes`) take their tools from
//! the same rows.

use std::collections::HashMap;

use bevy_egui::egui;

use super::{keycap, more, theme, Tool};
use crate::build::Kind;
use crate::cmds::{self, Cmd};
use crate::icons::{Icon, IconSet};
use crate::settings::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    Things,
    Build,
    Ground,
    Light,
    /// Doors, buttons and links: shown once it has tools.
    Game,
    /// Only in the «Оптимизация» mode, never on the strip of «Всё».
    Opt,
}

impl Group {
    /// The groups on the strip of «Всё»; one without tools is not shown.
    pub const ALL: [Group; 5] = [Group::Things, Group::Build, Group::Ground, Group::Light, Group::Game];

    pub fn label(self) -> &'static str {
        match self {
            Group::Things => "Вещи",
            Group::Build => "Строить",
            Group::Ground => "Земля",
            Group::Light => "Свет",
            Group::Game => "Объекты",
            Group::Opt => "Оптимизация",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Group::Things => "things",
            Group::Build => "build",
            Group::Ground => "ground",
            Group::Light => "light",
            Group::Game => "game",
            Group::Opt => "opt",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Group::Things => Icon::GroupThings,
            Group::Build => Icon::GroupBuild,
            Group::Ground => Icon::GroupGround,
            Group::Light => Icon::GroupLight,
            Group::Game => Icon::GroupObjects,
            Group::Opt => Icon::Heavy,
        }
    }

    /// The command that opens the group's row.
    pub fn cmd(self) -> Cmd {
        match self {
            Group::Things => Cmd::GroupThings,
            Group::Build => Cmd::GroupBuild,
            Group::Ground => Cmd::GroupGround,
            Group::Light => Cmd::GroupLight,
            Group::Game => Cmd::GroupGame,
            // never on the strip: only the «Оптимизация» mode shows its tools
            Group::Opt => Cmd::Heavy,
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Group::Things => "Поставить, повернуть, рассыпать и стереть вещи, игровые вещи, линейка",
            Group::Build => "Стены, комнаты, грани и материалы",
            Group::Ground => "Рельеф и вода",
            Group::Light => "Источники света и как карта выглядит в игре",
            Group::Game => "Всё, что ставят на карту для игры: где появляется игрок, свет, вещи, существа, оружие, звук, зоны, двери и кнопки",
            Group::Opt => "Что нагружает карту и лимиты",
        }
    }
}

pub struct ToolDef {
    pub id: &'static str,
    pub group: Group,
    /// The command that takes the tool; its keys and name come from the command table.
    pub cmd: Cmd,
    pub icon: Icon,
    pub label: &'static str,
    pub hint: &'static str,
    /// Shown in «Простой» (the first five of a group; the rest go behind «…»).
    pub simple: bool,
    /// Works before a map is up.
    pub always: bool,
    /// One mode of a tool that has several (a brush of «Рельеф», a kind of «Строить»): the row takes the
    /// tool in this mode and is lit while the tool is in it. See [`mode_now`].
    pub mode: Option<&'static str>,
}

const fn t(id: &'static str, group: Group, cmd: Cmd, icon: Icon, label: &'static str, hint: &'static str, simple: bool, always: bool) -> ToolDef {
    ToolDef { id, group, cmd, icon, label, hint, simple, always, mode: None }
}

/// A row that takes a tool in one of its modes.
#[allow(clippy::too_many_arguments)]
const fn tm(id: &'static str, group: Group, cmd: Cmd, icon: Icon, label: &'static str, hint: &'static str, simple: bool, mode: &'static str) -> ToolDef {
    ToolDef { id, group, cmd, icon, label, hint, simple, always: false, mode: Some(mode) }
}

/// The mode the tool in hand is in, in the codes of [`ToolDef::mode`].
pub fn mode_now(tool: &Tool, brush: crate::sculpt::Brush, kind: Kind, hole: bool) -> Option<&'static str> {
    match tool {
        Tool::Build => Some(kind.code()),
        Tool::Terrain => Some(if matches!(brush, crate::sculpt::Brush::Paint | crate::sculpt::Brush::Auto) { "paint" } else { "sculpt" }),
        Tool::ShapeCut => Some(if hole { "hole" } else { "shape" }),
        _ => None,
    }
}

/// Puts the tool just taken into the mode its row asked for.
pub fn apply_mode(u: &mut super::UiState, mode: &str) {
    use crate::sculpt::Brush;
    match (&u.tool, mode) {
        (Tool::Terrain, "paint") if u.terrain.brush != Brush::Auto => u.terrain.brush = Brush::Paint,
        (Tool::Terrain, "sculpt") if matches!(u.terrain.brush, Brush::Paint | Brush::Auto) => u.terrain.brush = Brush::Raise,
        _ => {}
    }
}

/// Every tool of the groups, in the order of their rows.
pub static TOOLS: &[ToolDef] = &[
    t("tool.move", Group::Things, Cmd::ToolMove, Icon::Move, "Стрелки", "Только стрелки, без рамки", false, true),
    t("tool.rotate", Group::Things, Cmd::ToolRotate, Icon::Rotate, "Вращать", "{mouse:drag} по кольцу вокруг вещи — повернуть, наклонить, завалить на бок; Ctrl — без шага", true, true),
    t("tool.place", Group::Things, Cmd::ToolPlace, Icon::Place, "Поставить", "Выберите вещь в каталоге справа, потом {mouse:left} по земле — поставить", true, true),
    t("tool.scatter", Group::Things, Cmd::ToolScatter, Icon::Scatter, "Рассыпать", "Кисть кладёт модели по земле; Ctrl + {mouse:wheel} — размер", true, false),
    t("tool.foliage", Group::Things, Cmd::ToolFoliage, Icon::Foliage, "Растения", "Кисть растительности: рисует деревья, кусты и траву по земле; {mouse:wheel} — размер", true, false),
    t("tool.erase", Group::Things, Cmd::ToolErase, Icon::Erase, "Стереть", "Кисть убирает вещи выбранных видов", true, false),
    t("tool.measure", Group::Things, Cmd::ToolMeasure, Icon::Measure, "Линейка", "Расстояние и высота между двумя точками", true, false),
    t("tool.figure", Group::Things, Cmd::ToolFigure, Icon::Figure, "Фигура", "Фигура игрока ростом 1,4 м", false, false),
    tm("build.room", Group::Build, Cmd::ToolBuild, Icon::BuildRoom, "Комната", "Зажмите {mouse:left} и протяните прямоугольник — появятся четыре стены, пол и потолок", true, "room"),
    tm("build.wall", Group::Build, Cmd::ToolBuild, Icon::BuildWall, "Стена", "{mouse:drag} по земле — стена; {mouse:left} по точкам — цепочка стен", true, "wall"),
    tm("build.floor", Group::Build, Cmd::ToolBuild, Icon::BuildFloor, "Пол", "{mouse:left} внутри стен — пол на всю комнату; {mouse:drag} — прямоугольник", false, "floor"),
    tm("build.ceiling", Group::Build, Cmd::ToolBuild, Icon::BuildCeiling, "Потолок", "{mouse:left} внутри стен — потолок под их верхом; {mouse:drag} — прямоугольник", false, "ceiling"),
    t("tool.cut", Group::Build, Cmd::ToolCut, Icon::ToolCut, "Проём / вырез", "Дверь, окно, отверстие или дыра своей формы в стене или любом блоке; как именно — на карточке справа", true, false),
    tm("build.opening", Group::Build, Cmd::ToolBuild, Icon::BuildOpening, "Проём", "Дверь, окно, арка или ворота в стене или в любом блоке", true, "opening"),
    tm("build.roof", Group::Build, Cmd::ToolBuild, Icon::BuildRoof, "Крыша", "{mouse:left} по комнате — крыша на её стены; две комнаты буквой Г или Т получают одну крышу", true, "roof"),
    tm("build.stairs", Group::Build, Cmd::ToolBuild, Icon::BuildStairs, "Лестница", "Зажмите {mouse:left} внизу и тяните вверх — прямая лестница на этаж; если тянуть к двери — до её порога", true, "stairs"),
    tm("build.fence", Group::Build, Cmd::ToolBuild, Icon::BuildFence, "Ограда", "{mouse:drag} по земле — жерди или частокол", false, "fence"),
    t("build.fence_points", Group::Build, Cmd::FencePoints, Icon::FencePoints, "Ограда по точкам", "{mouse:left} по земле — точки ограды; углы сойдутся сами", false, false),
    tm("build.found", Group::Build, Cmd::ToolBuild, Icon::BuildFound, "Фундамент", "Зажмите {mouse:left} и протяните прямоугольник — каменное основание, стены встанут на него", false, "found"),
    tm("build.tower", Group::Build, Cmd::ToolBuild, Icon::BuildTower, "Башня", "Зажмите {mouse:left} в середине и тяните к краю — круглая или квадратная башня", false, "tower"),
    tm("build.arch", Group::Build, Cmd::ToolBuild, Icon::BuildArch, "Арка", "{mouse:drag} поперёк прохода — арка на двух опорах", false, "arch"),
    tm("build.ramp", Group::Build, Cmd::ToolBuild, Icon::BuildRamp, "Клин", "Зажмите {mouse:left} внизу и тяните вверх — наклонный клин: пандус, откос", false, "ramp"),
    tm("build.edit", Group::Build, Cmd::ToolBuild, Icon::BuildEdit, "Править", "{mouse:left} по постройке — её маркеры и значения на карточке", false, "edit"),
    t("tool.faces", Group::Build, Cmd::ToolFaces, Icon::ToolFaces, "Грани", "Материал и текстура граней; Alt — пипетка", false, false),
    t("tool.decal", Group::Build, Cmd::ToolDecal, Icon::ToolDecal, "Наклейка", "Картинка на стену, пол или землю: знак, надпись, пятно; {mouse:drag} — размер", true, false),
    t("tool.block", Group::Build, Cmd::ToolBlock, Icon::KindBlock, "Блок", "{mouse:drag} по земле — блок выбранной формы по сетке", false, false),
    t("tool.vertex", Group::Build, Cmd::ToolVertex, Icon::ToolVertex, "Вершины", "Зажмите {mouse:left} на углу или точке ребра выбранного блока и тяните; Alt — вверх и вниз", false, false),
    t("tool.clip", Group::Build, Cmd::ToolClip, Icon::ToolClip, "Резать", "{mouse:left} дважды по любой грани блока — линия разреза; мышь вверх-вниз — наклон. Оставьте обе части или нажмите {mouse:left} по ненужной", false, false),
    t("tool.bevel", Group::Build, Cmd::ToolBevel, Icon::ToolBevel, "Срезать угол", "Зажмите {mouse:left} на ребре блока и тяните поперёк грани: угол срежется ровно или скруглится", false, false),
    tm("tool.hole", Group::Build, Cmd::ToolHole, Icon::Hole, "Отверстие", "Круглая, квадратная или арочная дыра в блоке: {mouse:drag} от середины — размер; насквозь или на глубину", false, "hole"),
    t("tool.ladder", Group::Build, Cmd::ToolLadder, Icon::Ladder, "Приставная", "{mouse:drag} по стене снизу вверх — лестница, по которой игрок залезает", false, false),
    tm("tool.shapecut", Group::Build, Cmd::ToolShapeCut, Icon::ShapeCut, "Вырезать форму", "Круглая или своя дыра насквозь через блок, или от блока остаётся только форма", false, "shape"),
    tm("tool.terrain", Group::Ground, Cmd::ToolTerrain, Icon::ToolTerrain, "Лепить", "Кисть «Рельеф»: {mouse:drag} по земле — поднять, опустить, сгладить, выровнять; {mouse:wheel} — размер", true, "sculpt"),
    tm("terrain.paint", Group::Ground, Cmd::ToolTerrain, Icon::TerrainPaint, "Красить", "{mouse:drag} по земле — второй слой текстуры (трава, грязь, камень); {mouse:wheel} — размер", true, "paint"),
    t("terrain.new", Group::Ground, Cmd::TerrainNew, Icon::TerrainNew, "Новый рельеф", "Зажмите {mouse:left} и протяните прямоугольник на земле — появится новая земля, которую можно лепить", true, false),
    t("terrain.image", Group::Ground, Cmd::TerrainImage, Icon::TerrainImage, "Из картинки", "Рельеф всей земли по серой картинке высот; и обратно — высоты в картинку", true, false),
    t("water.create", Group::Ground, Cmd::WaterCreate, Icon::KindWater, "Вода", "Зажмите {mouse:left} и протяните прямоугольник на земле — озеро или пруд", true, false),
    t("water.points", Group::Ground, Cmd::WaterPoints, Icon::WaterPoints, "Река по точкам", "{mouse:left} по земле — точки реки; замкните — озеро. Русло выкопается само", true, false),
    t("ground.flat_points", Group::Ground, Cmd::FlatPoints, Icon::FlatPoints, "Площадка", "{mouse:left} по углам на земле — земля внутри станет ровной", true, false),
    t("ground.road_points", Group::Ground, Cmd::RoadPoints, Icon::RoadPoints, "Дорога", "{mouse:left} по земле — точки дороги; земля под ней выровняется сама", true, false),
    t("tool.light", Group::Light, Cmd::ToolLight, Icon::Light, "Поставить", "{mouse:left} — поставить источник света", true, false),
    t("world.panel", Group::Light, Cmd::WorldPanel, Icon::World, "Мир", "Ночь, луна, туман и небо всей карты", true, false),
    t("tool.thing", Group::Game, Cmd::ToolThing, Icon::GroupObjects, "Объекты", "Каталог всего, что ставят для игры: игрок, свет, вещи, существа, оружие, звук, зоны, двери — выберите и {mouse:left} по месту", true, false),
    t("opt.heavy", Group::Opt, Cmd::Heavy, Icon::Heavy, "Тяжёлое", "Что нагружает карту и как облегчить", true, false),
    t("opt.overlap", Group::Opt, Cmd::OptOverlap, Icon::OptOverlap, "Друг в друге", "Найти блоки, которые заходят один в другой: обрезать спрятанное, убрать лишнее", true, false),
    t("opt.hidden", Group::Opt, Cmd::OptHidden, Icon::OptHidden, "Грани", "Найти стороны блоков, которых не видно, и закрасить их «пустотой»", true, false),
    t("opt.detail", Group::Opt, Cmd::OptDetail, Icon::OptDetail, "Детали", "Найти мелкие блоки в стенах и сделать их деталью: карта считается проще", true, false),
    t("opt.portal", Group::Opt, Cmd::OptPortal, Icon::OptPortal, "Порталы", "Найти двери, где портал не даст рисовать комнату за закрытой дверью", true, false),
    t("opt.fade", Group::Opt, Cmd::OptFade, Icon::OptFade, "Дальность", "Мелким вещам без дальности поставить её: вдали они пропадают", true, false),
    t("opt.cordon", Group::Opt, Cmd::Cordon, Icon::OptCordon, "Области", "Области сборки: сборка возьмёт только то, что внутри них", true, false),
    t("opt.limits", Group::Opt, Cmd::Limits, Icon::Limits, "Лимиты", "Сколько карта взяла от пределов движка: грани, свет, сущности", true, false),
    t("opt.stats", Group::Opt, Cmd::Stats, Icon::Stats, "Счёт", "Сколько чего на карте: модели, блоки, свет", true, false),
];

/// At most this many tools of a group in «Простой»; the rest behind «…».
pub const SIMPLE_ROW: usize = 5;

/// Each group's tools as `[id, name]`, for the `ui` report: a check finds every line of a column by its name.
pub fn json() -> serde_json::Value {
    let m: serde_json::Map<String, serde_json::Value> = Group::ALL.iter().map(|g| (g.code().to_string(), of(*g).map(|d| serde_json::json!([d.id, d.label])).collect::<Vec<_>>().into())).collect();
    m.into()
}

pub fn def(id: &str) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|d| d.id == id)
}

/// Rows shown on the strip as one entry: (row, entry). Each keeps its id, command and lit state, so keys,
/// the command search, lessons and checks that name it go on working; the entry's card picks among them.
pub static FOLDED: &[(&str, &str)] = &[("build.opening", "tool.cut"), ("tool.hole", "tool.cut"), ("tool.shapecut", "tool.cut")];

/// The entry a row is shown as on the strip: itself unless folded.
pub fn merged(id: &str) -> &str {
    FOLDED.iter().find(|f| f.0 == id).map_or(id, |f| f.1)
}

/// The rows folded into entry `id`.
pub fn folded_into(id: &str) -> impl Iterator<Item = &'static ToolDef> + '_ {
    FOLDED.iter().filter(move |f| f.1 == id).filter_map(|f| def(f.0))
}

/// Tile captions of the folded rows, kept as marks on their entry's tile.
pub fn alias_marks(id: &str) -> Vec<String> {
    let mut v: Vec<String> = folded_into(id).map(|d| format!("tool:{}", d.label)).collect();
    v.dedup();
    v
}

/// The strip's rows of a group, folded rows left out.
pub fn of(group: Group) -> impl Iterator<Item = &'static ToolDef> {
    TOOLS.iter().filter(move |d| d.group == group && merged(d.id) == d.id)
}

/// Every tool of a group one by one, as the guide lists them: the folded rows, not the entry they fold into.
pub fn each(group: Group) -> impl Iterator<Item = &'static ToolDef> {
    TOOLS.iter().filter(move |d| d.group == group && !FOLDED.iter().any(|f| f.1 == d.id))
}

/// Whether the strip's row `d` is lit for the tool in hand: its own row, or one folded into it.
pub fn lit(d: &ToolDef, tool: &Tool, mode: Option<&str>) -> bool {
    match holding(tool, mode) {
        Some(h) => merged(h.id) == d.id,
        // the frame cut-out and the cut under a model have no rows of their own: variants of «Проём / вырез»
        None => d.id == "tool.cut" && matches!(tool, Tool::Cutout | Tool::ModelCut),
    }
}

/// The tool of a group that has only one.
pub fn single(group: Group) -> Option<&'static ToolDef> {
    let mut it = of(group);
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

/// Whether «Простой» gives the tool a tile of its own: the first [`SIMPLE_ROW`] simple tools of its group,
/// as [`row`] lays them out. A tool not on the strip at all counts as shown.
pub fn in_simple(id: &str) -> bool {
    let Some(d) = def(merged(id)) else { return true };
    let id = d.id;
    of(d.group).filter(|t| t.simple).take(SIMPLE_ROW).any(|t| t.id == id)
}

fn same(a: &Tool, b: &Tool) -> bool {
    matches!((a, b), (Tool::Place(_), Tool::Place(_))) || a == b
}

/// The group tool in hand, if the current tool is one: the row of its mode when it has modes.
pub fn holding(tool: &Tool, mode: Option<&str>) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|d| more::tool_of(d.cmd).is_some_and(|t| same(&t, tool)) && (d.mode.is_none() || d.mode == mode))
}

#[derive(Default)]
pub struct Groups {
    /// The group whose row is open.
    pub open: Option<Group>,
    /// The last tool taken in each group, taken again when the group is opened.
    pub last: HashMap<Group, &'static str>,
    /// «…» in «Простой» shows the whole row.
    pub more: bool,
    /// A group asked for by its key, handled with the strip.
    pub req: Option<Group>,
    held: Option<Group>,
    held_id: Option<&'static str>,
    /// Game light, the player's eyes or listening is on: the light bar has to stay in view.
    pub light_pin: bool,
    /// Where the light bar goes: after the tools of the open «Свет» row.
    pub light_at: Option<egui::Pos2>,
    /// The open «Свет» row itself: a bar too wide to sit after it goes under it.
    pub light_row: Option<egui::Rect>,
    /// The light bar stays without its row (no row open): it goes to the top corner of the view, where it
    /// does not cover what is being picked and moved.
    pub light_float: bool,
    pub tiles: HashMap<Group, egui::Rect>,
    /// The mode the row just pressed asked for, put on the tool when its command runs.
    pub mode_req: Option<&'static str>,
    /// In «Простой», the last tool taken from behind «…» stays as an extra tile after the first five.
    pub extra: HashMap<Group, &'static str>,
    /// The group whose column folds to the tool in hand while the pointer is away (as of last frame).
    folded: Option<Group>,
    /// A press on the tile of a folded column opened it: it stays open until another tool is taken.
    unfold: Option<Group>,
}

impl Groups {
    /// Keeps the open row in step with the tool in hand: taking a group's tool opens its row, putting
    /// it down (Esc, «Двигать») closes it.
    pub fn follow(&mut self, tool: &Tool, mode: Option<&str>) {
        let d = holding(tool, mode);
        let now = d.map(|d| d.group);
        if let Some(d) = d {
            self.last.insert(d.group, d.id);
        }
        // another tool of the same row, taken from behind «…», folds the row back too
        if d.map(|d| d.id) != self.held_id {
            self.held_id = d.map(|d| d.id);
            self.more = false;
            self.unfold = None;
        }
        if now != self.held {
            if now.is_some() {
                self.open = now;
            } else if self.held.is_some() && self.open == self.held {
                self.open = None;
            }
            self.more = false;
            self.held = now;
        }
    }

    /// A press on a group's tile or key: opens it and takes its last tool, opens its column folded to the tool in
    /// hand, or closes it when open.
    pub fn press(&mut self, g: Group, run: &mut Vec<Cmd>) {
        if self.open == Some(g) && self.folded == Some(g) {
            self.unfold = Some(g);
            return;
        }
        // the light bar kept on screen alone is not an open row: a press opens «Свет»
        if self.open == Some(g) {
            self.open = None;
            self.more = false;
            if self.held == Some(g) {
                run.push(Cmd::ToolSelect);
            }
            return;
        }
        self.open = Some(g);
        self.more = false;
        // a group of one tool is that tool: its tile takes it at once
        if let Some(d) = self.last.get(&g).and_then(|id| def(id)).or_else(|| single(g)) {
            run.push(d.cmd);
            self.mode_req = d.mode;
        }
    }

    /// The row of the tool in hand, as the ui report's `tool_row`.
    pub fn held_row(&self) -> Option<&'static str> {
        self.held_id
    }

    /// The row on screen: the open one, or «Свет» while the light bar has to stay.
    pub fn shown(&self) -> Option<Group> {
        self.open.or(if self.light_pin { Some(Group::Light) } else { None })
    }
}

/// Rows a thin line goes above once a column is long: they start another kind of work. An id that is no
/// longer in [`TOOLS`] only loses its line.
const SPLITS: &[&str] = &["tool.place", "tool.measure", "tool.faces", "water.create", "ground.flat_points"];
/// A column of fewer rows goes without lines.
const SPLIT_MIN: usize = 7;
const LINE_H: f32 = 28.0;
const SPLIT_H: f32 = 7.0;
const LINE_ICON: f32 = 18.0;
const LINE_PX: f32 = 13.0;
/// Inner margin of the column's frame and the gap between two columns.
const PAD: f32 = 3.0;
const COL_GAP: f32 = 4.0;
/// The keys panel folded to its title line, in points.
const KEYS_TITLE_H: f32 = 36.0;
/// The place an open column claims from the keys panel while the whole group does not fit above it.
const KEYS_GIVE_WAY: &str = "wf_keys_give_way";
/// Cards of the view's bottom left corner, with their layers: the keys panel, the lesson cards and the chip of
/// hidden things. The starter tiles of an empty map give way to an open column instead (`starter::system`).
const CORNER: [(&str, egui::Order); 5] = [
    ("keys_now", egui::Order::Middle),
    ("lesson_card", egui::Order::Tooltip),
    ("lesson_end", egui::Order::Foreground),
    ("lesson_offer", egui::Order::Foreground),
    ("hidden_chip", egui::Order::Middle),
];

#[derive(Clone, Copy)]
enum Item {
    Tool(&'static ToolDef),
    Split,
    More,
}

impl Item {
    /// The height with lines of `lh`.
    fn at(&self, lh: f32) -> f32 {
        if matches!(self, Item::Split) { SPLIT_H } else { lh }
    }
}

/// Line heights tried in turn when the columns that fit across are still too tall: a choice must not need
/// scrolling while any of them fits. The last one keeps «Строить» whole in one column at 1280×800 and 125 % under
/// the tab strip.
const LINE_HS: [f32; 4] = [LINE_H, 24.0, 21.0, 20.0];
/// How far left of the middle of the view the open column ends at most: past that it sets its lines lower, then
/// scrolls.
const MID_CLEAR: f32 = 24.0;
/// The share of the view's height a long group keeps to by spreading into more columns, while they fit.
const TALL: f32 = 0.6;

/// The cap of a tool line, with the room it keeps while its key is dead. None where rows share the command:
/// the kinds of «Строить» all take the build tool, and its key brings back the last kind, not this row's.
fn line_cap(d: &ToolDef) -> Option<keycap::Cap> {
    if TOOLS.iter().filter(|t| t.cmd == d.cmd).count() > 1 {
        return None;
    }
    keycap::cap(d.cmd)
}

/// The items cut into at most `n` columns, top to bottom then left to right, the tallest as low as it can be
/// with lines `lh` high. No column starts or ends on a line.
fn columns(items: &[Item], n: usize, lh: f32) -> Vec<Vec<Item>> {
    // each column filled up to `cap`, the last one taking the rest
    let fill = |cap: f32| {
        let mut cols: Vec<Vec<Item>> = vec![Vec::new()];
        let mut acc = 0.0;
        for it in items {
            let cur = cols.last_mut().unwrap();
            if !cur.is_empty() && acc + it.at(lh) > cap + 0.5 && cols.len() < n {
                while matches!(cols.last().and_then(|c| c.last()), Some(Item::Split)) {
                    cols.last_mut().unwrap().pop();
                }
                cols.push(Vec::new());
                acc = 0.0;
            }
            let cur = cols.last_mut().unwrap();
            if cur.is_empty() && matches!(it, Item::Split) {
                continue;
            }
            acc += it.at(lh);
            cur.push(*it);
        }
        cols
    };
    let tallest = |cols: &[Vec<Item>]| cols.iter().map(|c| c.iter().map(|it| it.at(lh)).sum::<f32>()).fold(0.0, f32::max);
    // the least cap whose last column does not stand taller than the cap itself
    let (mut lo, mut hi) = (0.0_f32, items.iter().map(|it| it.at(lh)).sum::<f32>());
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if tallest(&fill(mid)) <= mid + 0.5 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    fill(hi)
}

/// One tool of the column: icon, name, and its key at the right end. True when pressed.
#[allow(clippy::too_many_arguments)]
fn line(ui: &mut egui::Ui, set: &IconSet, icon: Icon, label: &str, tip: &str, active: bool, enabled: bool, w: f32, lh: f32, cap: Option<&keycap::Cap>) -> egui::Response {
    use theme::{ACCENT, ACCENT_BG, RADIUS, SURFACE_HI, TEXT_FAINT};
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, lh), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    let p = ui.painter();
    let bg = if active {
        ACCENT_BG
    } else if resp.hovered() && enabled {
        SURFACE_HI
    } else {
        egui::Color32::TRANSPARENT
    };
    let fg = if !enabled {
        TEXT_FAINT.gamma_multiply(0.7)
    } else if active {
        ACCENT
    } else {
        egui::Color32::from_gray(205)
    };
    p.rect_filled(rect.shrink2(egui::vec2(1.0, 1.0)), RADIUS, bg);
    if active {
        p.rect_filled(egui::Rect::from_min_size(rect.left_top() + egui::vec2(1.0, 7.0), egui::vec2(2.5, rect.height() - 14.0)), 1, ACCENT);
    }
    let ir = egui::Rect::from_center_size(egui::pos2(rect.left() + 8.0 + LINE_ICON / 2.0, rect.center().y), egui::vec2(LINE_ICON, LINE_ICON));
    crate::icons::paint(p, ir, icon, fg, set);
    let mut room = rect.right() - 6.0 - (ir.right() + 7.0);
    if let Some(c) = cap {
        let s = keycap::size(p, &c.slot);
        room -= s.x + 6.0;
        if let Some(k) = c.text.as_deref().filter(|_| enabled) {
            let ks = keycap::size(p, k);
            keycap::paint_at(p, egui::pos2(rect.right() - 6.0 - ks.x, rect.center().y - ks.y / 2.0), k, active);
            keycap::note(ui.ctx(), format!("tool:{label}"), k);
        }
    }
    let tw = p.layout_no_wrap(label.to_string(), egui::FontId::proportional(LINE_PX), fg).size().x;
    let px = if tw > room { (LINE_PX * room / tw).max(9.0) } else { LINE_PX };
    p.text(egui::pos2(ir.right() + 7.0, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(px), fg);
    if enabled { resp.on_hover_text(tip) } else { resp.on_disabled_hover_text(tip) }
}

/// The open group's tools as a column beside the strip, level with the group's tile and moved up as far as
/// it needs to stay on screen. A group too long for one column gets more, side by side, while they fit over
/// the 3D view; past that the column scrolls. `alpha` is its opacity (see `fade`). Returns where it was drawn.
#[allow(clippy::too_many_arguments)]
pub fn row(ctx: &egui::Context, g: &mut Groups, set: &IconSet, tool: &Tool, mode: Option<&str>, strip: egui::Rect, right: f32, simple: bool, ready: bool, st: &Settings, alpha: f32, run: &mut Vec<Cmd>) -> Option<egui::Rect> {
    g.light_at = None;
    g.light_row = None;
    g.folded = None;
    g.light_float = g.open.is_none() && g.light_pin;
    if g.light_float {
        return None;
    }
    let open = g.shown()?;
    // its only tool is the tile itself: a row would repeat it
    if single(open).is_some() {
        return None;
    }
    let tile = g.tiles.get(&open).copied()?;
    let all: Vec<&ToolDef> = of(open).collect();
    let (front, back): (Vec<&ToolDef>, Vec<&ToolDef>) = if simple {
        let mut front = Vec::new();
        let mut back = Vec::new();
        for d in &all {
            if d.simple && front.len() < SIMPLE_ROW {
                front.push(*d);
            } else {
                back.push(*d);
            }
        }
        if let Some(i) = holding(tool, mode).and_then(|h| back.iter().position(|d| d.id == merged(h.id))) {
            g.extra.insert(open, back[i].id);
        }
        if let Some(i) = g.extra.get(&open).and_then(|id| back.iter().position(|d| d.id == *id)) {
            front.push(back.remove(i));
        }
        (front, back)
    } else {
        (all.clone(), Vec::new())
    };
    let held_here = holding(tool, mode).filter(|h| h.group == open);
    // a lesson step that names a tool of the group points at its line, or at «Остальные» when it is behind it
    // (opened for it, the long list would scroll the line out of sight under the keys at 1.25)
    // a step naming a folded tool by its old line points at the line it went into
    let named = all.iter().find(|d| crate::lessons::points_at(ctx, &format!("tool:{}", d.label)) || alias_marks(d.id).iter().any(|m| crate::lessons::points_at(ctx, m))).copied();
    let shown: Vec<&ToolDef> = if g.more { front.iter().chain(back.iter()).copied().collect() } else { front.clone() };
    // a tool of the group in hand: the column folds to that tool's line and opens again while the pointer is on
    // it or on the tile, after a press on the tile, or while a lesson step names a tool of the group
    let near = |r: Option<egui::Rect>| r.zip(ctx.pointer_hover_pos()).is_some_and(|(r, p)| r.expand(6.0).contains(p));
    // a drag begun in the view does not open it on its way past; a press begun on it keeps it as it is
    let free = !ctx.input(|i| i.pointer.any_down()) || ctx.egui_is_using_pointer();
    let peek = free && (near(ctx.memory(|m| m.area_rect(egui::Id::new("tool_group_row")))) || near(Some(tile)));
    let folds = held_here.filter(|_| named.is_none() && g.unfold != Some(open));
    // the pointer on the tile opens it already: a press there has to know it folds when the pointer goes
    g.folded = folds.map(|_| open);
    let folded = folds.filter(|_| !peek);
    // folded to the line the held tool went into: «Своя форма» shows as «Проём / вырез», lit
    let shown: Vec<&ToolDef> = match folded {
        Some(h) => vec![def(merged(h.id)).unwrap_or(h)],
        None => shown,
    };
    let mut items: Vec<Item> = Vec::new();
    for (i, d) in shown.iter().enumerate() {
        if shown.len() >= SPLIT_MIN && i > 0 && SPLITS.contains(&d.id) {
            items.push(Item::Split);
        }
        items.push(Item::Tool(*d));
    }
    const MORE: &str = "Остальные";
    if !back.is_empty() && !g.more && folded.is_none() {
        items.push(Item::More);
    }
    // one width for every line: the longest name, its icon and the room of its key
    let text_w = |s: &str| ctx.fonts_mut(|f| f.layout_no_wrap(s.to_string(), egui::FontId::proportional(LINE_PX), egui::Color32::WHITE).size().x);
    let cap_w = |c: &keycap::Cap| ctx.fonts_mut(|f| f.layout_no_wrap(c.slot.clone(), egui::FontId::proportional(9.5), egui::Color32::WHITE).size().x) + 6.0 + 6.0;
    let col_w = items
        .iter()
        .map(|it| match it {
            Item::Tool(d) => text_w(d.label) + line_cap(d).as_ref().map_or(0.0, cap_w),
            Item::More => text_w(MORE),
            Item::Split => 0.0,
        })
        .fold(0.0, f32::max)
        .ceil()
        + 8.0
        + LINE_ICON
        + 7.0
        + 8.0;
    let col_w = col_w.max(110.0);
    let work = theme::work_rect();
    let left = strip.right() + 4.0;
    // the cards in the bottom left corner stand over the column and would take its clicks: it ends above them.
    // The keys panel is counted by its open height, or by its title line when the column has asked it to fold
    let open_keys = ctx.data(|d| d.get_temp::<((&'static str, usize, i32), egui::Vec2)>(egui::Id::new("keys_now_open_h"))).map(|(_, s)| s.y);
    let low_with = |keys_folded: bool| {
        CORNER
            .iter()
            .filter_map(|(id, order)| {
                let name = *id;
                let id = egui::Id::new(name);
                let (shown, r) = ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(*order, id)), m.area_rect(id)));
                let r = r.filter(|r| shown && r.left() < left + col_w)?;
                let h = match name {
                    // its title line as last drawn, or as it will be once it folds
                    "keys_now" if keys_folded => if r.height() < 60.0 { r.height() } else { KEYS_TITLE_H },
                    // not yet seen open: about the height of a tool's keys, so the choice does not flip once it is
                    "keys_now" => open_keys.unwrap_or(150.0).max(r.height()),
                    _ => r.height(),
                };
                Some(r.bottom() - h).filter(|top| *top > work.top() + LINE_H * 4.0)
            })
            .fold(work.bottom(), |b, top| b.min(top - 4.0))
    };
    // the room over the 3D view, and from the top bar down to the status line or the cards; the middle of the
    // view stays clear, where the work is aimed and clicked
    let view = theme::view_rect();
    let mid = view.center().x - MID_CLEAR;
    let room_w = work.right().min(right).min(mid) - left - 4.0 - 2.0 * PAD;
    // past three columns it reads as a sheet rather than a list: it scrolls instead
    let fit = ((room_w + COL_GAP) / (col_w + COL_GAP)).floor().clamp(1.0, 3.0) as usize;
    let tallest = |cols: &[Vec<Item>], lh: f32| cols.iter().map(|c| c.iter().map(|it| it.at(lh)).sum::<f32>()).fold(0.0, f32::max);
    let room_at = |low: f32| (low - work.top() - 8.0 - 2.0 * PAD).max(LINE_H * 3.0);
    let lowest = LINE_HS[LINE_HS.len() - 1];
    // a large interface keeps the column left of the middle, in one column: when the whole group does not fit
    // above the open keys, the keys keep to their title line while the column is open, rather than it scrolling
    let give_way = folded.is_none() && tallest(&columns(&items, fit, lowest), lowest) > room_at(low_with(false));
    let need = egui::Rect::from_min_max(egui::pos2(left, work.top()), egui::pos2(left + col_w, work.bottom()));
    super::keypanel::claim(ctx, KEYS_GIVE_WAY, give_way.then_some(need));
    let low = low_with(give_way);
    let room_h = room_at(low);
    // a long group in one column runs down the whole left of the view, over the work: while more columns fit left of
    // the middle it spreads into them and keeps to the upper part of the view
    let short_h = room_h.min(view.height() * TALL);
    let long = tallest(&columns(&items, 1, LINE_H), LINE_H) > short_h;
    let spread = (2..=fit).filter(|_| long).map(|n| (columns(&items, n, LINE_H), LINE_H)).find(|(c, lh)| tallest(c, *lh) <= short_h);
    // otherwise more columns first, then lower lines; it scrolls only when neither is enough
    let (cols, lh) = spread
        .into_iter()
        .chain(LINE_HS.iter().flat_map(|&lh| (1..=fit).map(move |n| (n, lh))).map(|(n, lh)| (columns(&items, n, lh), lh)))
        .find(|(c, lh)| tallest(c, *lh) <= room_h)
        .unwrap_or_else(|| (columns(&items, fit, LINE_HS[LINE_HS.len() - 1]), LINE_HS[LINE_HS.len() - 1]));
    let body_h = tallest(&cols, lh);
    let scroll = body_h > room_h;
    let outer_h = body_h.min(room_h) + 2.0 * PAD;
    let top = tile.top().min(low - 4.0 - outer_h).max(work.top() + 4.0);
    let code = open.code();
    let r = egui::Area::new(egui::Id::new("tool_group_row"))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(left, top))
        .constrain_to(work)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(PAD as i8)).show(ui, |ui| {
                let mut body = |ui: &mut egui::Ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(COL_GAP, 0.0);
                    ui.horizontal_top(|ui| {
                        for col in &cols {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for it in col {
                                    match it {
                                        Item::Tool(d) => {
                                            let tip = cmds::fill(&format!("{}\n{}", cmds::tip(d.cmd, st), d.hint));
                                            let cap = line_cap(d);
                                            let resp = line(ui, set, d.icon, d.label, &tip, lit(d, tool, mode), ready || d.always, col_w, lh, cap.as_ref());
                                            theme::mark(ui.ctx(), format!("tool:{}", d.label), resp.rect);
                                            for m in alias_marks(d.id) {
                                                theme::mark(ui.ctx(), m, resp.rect);
                                            }
                                            // the line a lesson step points at is brought into sight in a scrolling column
                                            if scroll && named.is_some_and(|n| n.id == d.id) {
                                                resp.scroll_to_me(Some(egui::Align::Center));
                                            }
                                            if resp.clicked() {
                                                run.push(d.cmd);
                                                g.mode_req = d.mode;
                                            }
                                        }
                                        Item::Split => {
                                            let (r, _) = ui.allocate_exact_size(egui::vec2(col_w, SPLIT_H), egui::Sense::hover());
                                            ui.painter().hline(r.x_range().shrink(6.0), r.center().y, egui::Stroke::new(1.0, theme::LINE));
                                        }
                                        Item::More => {
                                            let tip = format!("Показать остальные: {}", back.iter().map(|d| d.label).collect::<Vec<_>>().join(", "));
                                            let resp = line(ui, set, Icon::More, MORE, &tip, false, true, col_w, lh, None);
                                            theme::mark(ui.ctx(), format!("group:more:{code}"), resp.rect);
                                            if resp.clicked() {
                                                g.more = true;
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    });
                };
                if scroll {
                    // the area remembers the height of the last group shown in it: without the minimum a short
                    // group before would leave a tall one a scroll window of two lines
                    egui::ScrollArea::vertical().id_salt(("tool_group_scroll", code)).max_height(room_h).min_scrolled_height(room_h).show(ui, body);
                } else {
                    body(ui);
                }
            });
        });
    theme::mark(ctx, format!("group:row:{code}"), r.response.rect);
    if open == Group::Light {
        g.light_at = Some(r.response.rect.right_top() + egui::vec2(4.0, 0.0));
        g.light_row = Some(r.response.rect);
    }
    Some(r.response.rect)
}

pub const STICK_TIP: &str = "Подведённый близко блок, его сторона, угол или вещь встают вплотную к соседнему, на его уровень или на землю — без щели и без нахлёста. Голубая рамка показывает, к чему прилипло. Ctrl во время перетаскивания — без прилипания";

/// The step strip shown while moving or turning things: how far one step goes, smaller and larger, and
/// whether steps are on at all. Changes go out as view actions, the same the `[` `]` keys make.
pub fn step_strip(ctx: &egui::Context, at: egui::Pos2, turn: bool, view: &crate::editor::ViewState, blocks: bool, st: &Settings, out: &mut Vec<crate::actions::Action>) {
    use crate::actions::Action;
    use crate::editor::{angle_step, grid_step};
    let set = |grid: Option<f32>, angle: Option<f32>, snap: Option<bool>| Action::View { foliage: None, foliage_distance: None, snap, grid, angle_snap: angle };
    let r = egui::Area::new(egui::Id::new("step_strip")).order(egui::Order::Middle).fixed_pos(at).constrain_to(theme::work_rect()).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let value = if turn && blocks {
                    format!("шаг {}° (блоки)", crate::names::num(st.block_turn as f64, 0))
                } else if turn {
                    format!("шаг {}°", crate::names::num(view.angle_snap as f64, 0))
                } else {
                    format!("шаг {}", crate::editor::step_words(view.block_grid()))
                };
                let col = if view.snap { theme::TEXT } else { theme::TEXT_FAINT };
                let what = if turn { "Угол, на который поворот идёт шагами" } else { "На сколько сдвигается и меняет размер вещь или блок за один шаг; для сравнения, игрок ростом 72 ед." };
                let r = ui.label(egui::RichText::new(value).color(col).size(13.0)).on_hover_text(what);
                theme::mark(ui.ctx(), "step:value", r.rect);
                let keys = |c: Cmd| cmds::keys_text(c, st);
                if turn && blocks {
                    for a in crate::editor::BLOCK_TURN_STEPS {
                        let r = ui.selectable_label(st.block_turn == a, format!("{}°", crate::names::num(a as f64, 0))).on_hover_text("Блоки поворачиваются этим шагом; Ctrl — без шага");
                        theme::mark(ui.ctx(), format!("step:turn:{a}"), r.rect);
                        if r.clicked() {
                            out.push(crate::actions::Action::Brush(crate::brushes::BrushReq { op: "turn_step".into(), deg: Some(a as f64), ..Default::default() }));
                        }
                    }
                }
                let (lo_tip, hi_tip) = if turn {
                    ("Меньше угол шага".to_string(), "Больше угол шага".to_string())
                } else {
                    (format!("Шаг мельче ({})", keys(Cmd::GridSmaller)), format!("Шаг крупнее ({})", keys(Cmd::GridBigger)))
                };
                // blocks turn by the steps listed above, not by − and +
                if !(turn && blocks) {
                    // with blocks selected [ and ] take more or less of the building instead of the step
                    let key = |c: Cmd| keycap::cap(c).map(|k| if turn || blocks { keycap::Cap { text: None, ..k } } else { k });
                    let b = step_button(ui, "−", key(Cmd::GridSmaller)).on_hover_text(lo_tip);
                    theme::mark(ui.ctx(), "step:smaller", b.rect);
                    if b.clicked() {
                        out.push(if turn { set(None, Some(angle_step(view.angle_snap, false)), None) } else { set(Some(grid_step(view.grid, false)), None, None) });
                    }
                    let b = step_button(ui, "+", key(Cmd::GridBigger)).on_hover_text(hi_tip);
                    theme::mark(ui.ctx(), "step:bigger", b.rect);
                    if b.clicked() {
                        out.push(if turn { set(None, Some(angle_step(view.angle_snap, true)), None) } else { set(Some(grid_step(view.grid, true)), None, None) });
                    }
                }
                ui.add_space(4.0);
                let mut on = view.snap;
                let label = if turn { "Шагами" } else { "К сетке" };
                let tip = "Выключено — вещь двигается и поворачивается плавно, без шага. Ctrl во время перетаскивания делает то же";
                let c = ui.checkbox(&mut on, label).on_hover_text(tip);
                theme::mark(ui.ctx(), "step:snap", c.rect);
                if c.changed() {
                    out.push(set(None, None, Some(on)));
                }
                if !turn {
                    let mut stick = st.stick;
                    let c = ui.checkbox(&mut stick, "К соседним").on_hover_text(STICK_TIP);
                    theme::mark(ui.ctx(), "step:stick", c.rect);
                    if c.changed() {
                        let mut m = serde_json::Map::new();
                        m.insert("stick".into(), serde_json::Value::Bool(stick));
                        out.push(Action::Settings { set: Some(m) });
                    }
                }
            });
        });
    });
    theme::mark(ctx, "step:strip", r.response.rect);
}

/// «−» or «+» of the step strip, with its key after the sign. A dead key leaves its room empty, so the strip
/// keeps its width when blocks get selected.
fn step_button(ui: &mut egui::Ui, sign: &str, cap: Option<keycap::Cap>) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(sign, 0.0, egui::TextFormat::simple(egui::FontId::proportional(15.0), theme::TEXT));
    let live = cap.as_ref().and_then(|c| c.text.clone());
    if let Some(c) = &cap {
        let ink = if live.is_some() { theme::TEXT_DIM } else { egui::Color32::TRANSPARENT };
        let f = egui::TextFormat { valign: egui::Align::Center, ..egui::TextFormat::simple(egui::FontId::proportional(10.0), ink) };
        job.append(live.as_deref().unwrap_or(&c.slot), 5.0, f);
    }
    let b = ui.add(egui::Button::new(job).min_size(egui::vec2(26.0, 22.0)));
    if let Some(k) = live.as_deref() {
        keycap::note(ui.ctx(), if sign == "−" { "step:smaller" } else { "step:bigger" }, k);
    }
    b
}

/// A group's tile on the strip; true when pressed.
pub fn tile(ui: &mut egui::Ui, g: &mut Groups, set: &IconSet, group: Group, st: &Settings, h: f32) -> bool {
    let before = ui.cursor().min;
    let on = g.shown() == Some(group);
    let tip = format!("{}\n{}", cmds::tip(group.cmd(), st), group.about());
    let clicked = theme::tool_tile_key(ui, set, group.icon(), group.label(), &tip, on, true, h, keycap::cmd(group.cmd()).as_deref());
    let r = egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h));
    theme::mark(ui.ctx(), format!("group:{}", group.code()), r);
    g.tiles.insert(group, r);
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_items() -> Vec<Item> {
        let shown: Vec<&'static ToolDef> = of(Group::Build).collect();
        let mut items = Vec::new();
        for (i, d) in shown.iter().enumerate() {
            if i > 0 && SPLITS.contains(&d.id) {
                items.push(Item::Split);
            }
            items.push(Item::Tool(*d));
        }
        items
    }

    fn tools(cols: &[Vec<Item>]) -> Vec<&'static str> {
        cols.iter().flatten().filter_map(|it| if let Item::Tool(d) = it { Some(d.id) } else { None }).collect()
    }

    #[test]
    fn columns_keep_every_tool_in_order() {
        let items = build_items();
        let all = tools(&[items.clone()]);
        for n in 1..=4 {
            let cols = columns(&items, n, LINE_H);
            assert!(cols.len() <= n && !cols.is_empty(), "{n}: {} columns", cols.len());
            assert_eq!(tools(&cols), all, "{n} columns lose or reorder tools");
            for c in &cols {
                assert!(!c.is_empty());
                assert!(!matches!(c.first(), Some(Item::Split)) && !matches!(c.last(), Some(Item::Split)), "{n}: a column starts or ends on a line");
            }
        }
    }

    #[test]
    fn columns_share_the_height() {
        let items = build_items();
        for (n, lh) in [(2, LINE_H), (3, LINE_H), (3, 21.0)] {
            let total: f32 = items.iter().map(|it| it.at(lh)).sum();
            let cols = columns(&items, n, lh);
            assert_eq!(cols.len(), n);
            let tallest = cols.iter().map(|c| c.iter().map(|it| it.at(lh)).sum::<f32>()).fold(0.0, f32::max);
            // within one line and one thin line of an even share
            assert!(tallest <= total / n as f32 + lh + SPLIT_H + 0.5, "{n} × {lh}: tallest {tallest} of {total}");
        }
    }

    #[test]
    fn columns_are_no_taller_than_any_other_cut() {
        // every cut of the lines into three columns, the best of them against the one `columns` makes
        let items: Vec<Item> = build_items().into_iter().filter(|it| matches!(it, Item::Tool(_))).collect();
        let n = items.len();
        let best = (1..n - 1)
            .flat_map(|a| (a + 1..n).map(move |b| [a, b - a, n - b].into_iter().max().unwrap()))
            .min()
            .unwrap() as f32
            * 21.0;
        let tallest = columns(&items, 3, 21.0).iter().map(|c| c.len()).max().unwrap() as f32 * 21.0;
        assert_eq!(tallest, best);
    }
}
