//! Tool groups on the left strip: «Вещи», «Строить», «Земля», «Свет». A group's row of tools opens to the
//! right of the strip and stays while one of its tools is in hand; keys 1–4 open them, Esc goes back to
//! «Двигать». A new tool is one row in [`TOOLS`].

use std::collections::HashMap;

use bevy_egui::egui;

use super::{more, theme, Tool};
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
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Things, Group::Build, Group::Ground, Group::Light];

    pub fn label(self) -> &'static str {
        match self {
            Group::Things => "Вещи",
            Group::Build => "Строить",
            Group::Ground => "Земля",
            Group::Light => "Свет",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Group::Things => "things",
            Group::Build => "build",
            Group::Ground => "ground",
            Group::Light => "light",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Group::Things => Icon::GroupThings,
            Group::Build => Icon::GroupBuild,
            Group::Ground => Icon::GroupGround,
            Group::Light => Icon::GroupLight,
        }
    }

    pub fn cmd(self) -> Cmd {
        match self {
            Group::Things => Cmd::GroupThings,
            Group::Build => Cmd::GroupBuild,
            Group::Ground => Cmd::GroupGround,
            Group::Light => Cmd::GroupLight,
        }
    }

    fn about(self) -> &'static str {
        match self {
            Group::Things => "Поставить, повернуть, рассыпать и стереть вещи, линейка",
            Group::Build => "Стены, комнаты, грани и материалы",
            Group::Ground => "Рельеф и вода",
            Group::Light => "Источники света и как карта выглядит в игре",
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
}

const fn t(id: &'static str, group: Group, cmd: Cmd, icon: Icon, label: &'static str, hint: &'static str, simple: bool, always: bool) -> ToolDef {
    ToolDef { id, group, cmd, icon, label, hint, simple, always }
}

/// Every tool of the groups, in the order of their rows.
pub static TOOLS: &[ToolDef] = &[
    t("tool.move", Group::Things, Cmd::ToolMove, Icon::Move, "Стрелки", "Только стрелки, без рамки", false, true),
    t("tool.rotate", Group::Things, Cmd::ToolRotate, Icon::Rotate, "Вращать", "Тяните кольцо вокруг вещи; Ctrl — по 15°", true, true),
    t("tool.place", Group::Things, Cmd::ToolPlace, Icon::Place, "Поставить", "Выберите вещь в каталоге справа и щёлкайте по земле", true, true),
    t("tool.scatter", Group::Things, Cmd::ToolScatter, Icon::Scatter, "Рассыпать", "Кисть кладёт модели по земле; Ctrl+колесо — размер", true, false),
    t("tool.foliage", Group::Things, Cmd::ToolFoliage, Icon::Scatter, "Растения", "Кисть растительности: рисует деревья, кусты и траву по земле; Ctrl+колесо — размер", true, false),
    t("tool.erase", Group::Things, Cmd::ToolErase, Icon::Erase, "Стереть", "Кисть убирает вещи выбранных видов", true, false),
    t("tool.measure", Group::Things, Cmd::ToolMeasure, Icon::Measure, "Линейка", "Расстояние и высота между двумя точками", true, false),
    t("tool.figure", Group::Things, Cmd::ToolFigure, Icon::Figure, "Фигура", "Фигура игрока, 72 единицы", false, false),
    t("build.wall", Group::Build, Cmd::BuildWall, Icon::BuildWall, "Стена", "Тяните по земле — стена; щелчками — цепочка стен", true, false),
    t("build.room", Group::Build, Cmd::BuildRoom, Icon::BuildRoom, "Комната", "Тяните прямоугольник — четыре стены, пол и потолок разом", true, false),
    t("build.floor", Group::Build, Cmd::BuildFloor, Icon::BuildFloor, "Пол", "Щелчок внутри стен — пол на всю комнату; тяните — прямоугольник", false, false),
    t("build.ceiling", Group::Build, Cmd::BuildCeiling, Icon::BuildCeiling, "Потолок", "Щелчок внутри стен — потолок под их верхом; тяните — прямоугольник", false, false),
    t("build.opening", Group::Build, Cmd::BuildOpening, Icon::BuildOpening, "Проём", "Дверь, окно, арка или ворота в построенной стене", true, false),
    t("build.roof", Group::Build, Cmd::BuildRoof, Icon::BuildRoof, "Крыша", "Щелчок по прямоугольной комнате — крыша на её стены", true, false),
    t("build.stairs", Group::Build, Cmd::BuildStairs, Icon::BuildStairs, "Лестница", "Тяните от низа к верху — прямая лестница на этаж", false, false),
    t("build.fence", Group::Build, Cmd::BuildFence, Icon::BuildFence, "Ограда", "Тяните по земле — жерди или частокол", false, false),
    t("build.found", Group::Build, Cmd::BuildFound, Icon::BuildFound, "Фундамент", "Тяните прямоугольник — каменное основание, стены встанут на него", false, false),
    t("tool.faces", Group::Build, Cmd::ToolFaces, Icon::ToolFaces, "Грани", "Материал и текстура граней; Alt — пипетка", true, false),
    t("tool.terrain", Group::Ground, Cmd::ToolTerrain, Icon::ToolTerrain, "Рельеф", "Ведите по земле с зажатой кнопкой: поднять, опустить, сгладить, покрасить; колесо — размер", true, false),
    t("terrain.new", Group::Ground, Cmd::TerrainNew, Icon::ToolTerrain, "Новый рельеф", "Тяните прямоугольник на земле — новая земля, которую можно лепить", true, false),
    t("water.create", Group::Ground, Cmd::WaterCreate, Icon::KindWater, "Вода", "Тяните прямоугольник на земле — озеро или пруд", true, false),
    t("tool.light", Group::Light, Cmd::ToolLight, Icon::Light, "Поставить", "Щелчок ставит источник света", true, false),
    t("world.panel", Group::Light, Cmd::WorldPanel, Icon::Sky, "Мир", "Ночь, луна, туман и небо всей карты", true, false),
];

/// At most this many tools of a group in «Простой»; the rest behind «…».
pub const SIMPLE_ROW: usize = 5;

pub fn def(id: &str) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|d| d.id == id)
}

pub fn of(group: Group) -> impl Iterator<Item = &'static ToolDef> {
    TOOLS.iter().filter(move |d| d.group == group)
}

/// The «Строить» kind a command takes.
pub fn build_kind(c: Cmd) -> Option<Kind> {
    Some(match c {
        Cmd::BuildWall => Kind::Wall,
        Cmd::BuildRoom => Kind::Room,
        Cmd::BuildFloor => Kind::Floor,
        Cmd::BuildCeiling => Kind::Ceiling,
        Cmd::BuildOpening => Kind::Opening,
        Cmd::BuildRoof => Kind::Roof,
        Cmd::BuildStairs => Kind::Stairs,
        Cmd::BuildFence => Kind::Fence,
        Cmd::BuildFound => Kind::Found,
        _ => return None,
    })
}

/// The row is the tool in hand; a «Строить» row also needs its kind.
fn is_held(d: &ToolDef, tool: &Tool, kind: Kind) -> bool {
    more::tool_of(d.cmd).is_some_and(|t| same(&t, tool)) && build_kind(d.cmd).is_none_or(|k| k == kind)
}

fn same(a: &Tool, b: &Tool) -> bool {
    matches!((a, b), (Tool::Place(_), Tool::Place(_))) || a == b
}

/// The group tool in hand, if the current tool is one.
pub fn holding(tool: &Tool, kind: Kind) -> Option<&'static ToolDef> {
    TOOLS.iter().find(|d| is_held(d, tool, kind))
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
    /// Game light, the player's eyes or listening is on: the light bar has to stay in view.
    pub light_pin: bool,
    /// Where the light bar goes: after the tools of the open «Свет» row.
    pub light_at: Option<egui::Pos2>,
    pub tiles: HashMap<Group, egui::Rect>,
    /// The «Строить» kind as of the last `follow`.
    build_kind: Kind,
}

impl Groups {
    /// Keeps the open row in step with the tool in hand: taking a group's tool opens its row, putting
    /// it down (Esc, «Двигать») closes it.
    pub fn follow(&mut self, tool: &Tool, kind: Kind) {
        self.build_kind = kind;
        let d = holding(tool, kind);
        let now = d.map(|d| d.group);
        if let Some(d) = d {
            self.last.insert(d.group, d.id);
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

    /// A press on a group's tile or key: opens it and takes its last tool, or closes it when open.
    pub fn press(&mut self, g: Group, run: &mut Vec<Cmd>) {
        if self.shown() == Some(g) {
            self.open = None;
            self.more = false;
            if self.held == Some(g) {
                run.push(Cmd::ToolSelect);
            }
            return;
        }
        self.open = Some(g);
        self.more = false;
        if let Some(d) = self.last.get(&g).and_then(|id| def(id)) {
            run.push(d.cmd);
        }
    }

    /// The row on screen: the open one, or «Свет» while the light bar has to stay.
    pub fn shown(&self) -> Option<Group> {
        self.open.or(if self.light_pin { Some(Group::Light) } else { None })
    }
}

/// The open group's row of tools, to the right of the strip next to its tile.
#[allow(clippy::too_many_arguments)]
pub fn row(ctx: &egui::Context, g: &mut Groups, set: &IconSet, tool: &Tool, strip: egui::Rect, simple: bool, ready: bool, st: &Settings, run: &mut Vec<Cmd>) {
    g.light_at = None;
    let Some(open) = g.shown() else { return };
    let Some(tile) = g.tiles.get(&open).copied() else { return };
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
        (front, back)
    } else {
        (all.clone(), Vec::new())
    };
    let h = tile.height().clamp(30.0, 50.0);
    let w = if h < 44.0 { 40.0 } else { 70.0 };
    let r = egui::Area::new(egui::Id::new("tool_group_row"))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(strip.right() + 4.0, tile.top()))
        .constrain_to(theme::work_rect())
        .show(ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let shown: Vec<&ToolDef> = if g.more { front.iter().chain(back.iter()).copied().collect() } else { front.clone() };
                    for d in shown {
                        let on = is_held(d, tool, g.build_kind);
                        let tip = format!("{}\n{}", cmds::tip(d.cmd, st), d.hint);
                        let clicked = ui.allocate_ui(egui::vec2(w, h), |ui| theme::tool_tile_sized(ui, set, d.icon, d.label, &tip, on, ready || d.always, h)).inner;
                        if clicked {
                            run.push(d.cmd);
                        }
                    }
                    if !back.is_empty() && !g.more {
                        let r = ui.allocate_ui(egui::vec2(w, h), |ui| theme::tool_tile_sized(ui, set, Icon::More, "…", &format!("Остальные: {}", back.iter().map(|d| d.label).collect::<Vec<_>>().join(", ")), false, true, h));
                        theme::mark(ui.ctx(), format!("group:more:{}", open.code()), r.response.rect);
                        if r.inner {
                            g.more = true;
                        }
                    }
                });
            });
        });
    theme::mark(ctx, format!("group:row:{}", open.code()), r.response.rect);
    if open == Group::Light {
        g.light_at = Some(r.response.rect.right_top() + egui::vec2(4.0, 0.0));
    }
}

/// A group's tile on the strip; true when pressed.
pub fn tile(ui: &mut egui::Ui, g: &mut Groups, set: &IconSet, group: Group, st: &Settings, h: f32) -> bool {
    let before = ui.cursor().min;
    let on = g.shown() == Some(group);
    let tip = format!("{}\n{}", cmds::tip(group.cmd(), st), group.about());
    let clicked = theme::tool_tile_sized(ui, set, group.icon(), group.label(), &tip, on, true, h);
    let r = egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h));
    theme::mark(ui.ctx(), format!("group:{}", group.code()), r);
    g.tiles.insert(group, r);
    clicked
}
