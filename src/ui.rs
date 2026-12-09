//! The window: tool strip, the things browser, the properties card, status line, the map from above,
//! camera and mouse tools, gizmo, the overlay over the 3D view. Everything that changes the map is
//! pushed as an [`Action`], the same commands the control port takes.

mod browser;
pub(crate) mod build;
pub(crate) mod buildset;
mod bounds;
pub(crate) mod starter;
mod heightmap;
mod foreign;
mod frame;
mod keybind;
pub(crate) mod keypanel;
pub mod textaudit;
mod leak;
pub(crate) mod ready;
mod cubemaps;
mod sendpack;
mod card;
mod extra;
mod fade;
pub(crate) mod foliage;
pub(crate) mod cutout;
pub(crate) mod shapecut;
pub(crate) mod cutline;
pub(crate) mod linelabel;
pub(crate) mod cutpick;
pub(crate) mod blockpts;
pub(crate) mod figdraw;
pub(crate) mod textdraw;
pub mod matrow;
pub(crate) mod ladder;
pub(crate) mod rope;
mod decal;
mod steady;
pub(crate) mod flyhold;
mod grips;
mod nudge;
pub mod guide;
pub(crate) mod handles;
pub(crate) mod lift;
pub(crate) mod more;
pub(crate) mod newmap;
mod nogame;
mod ortho;
pub(crate) mod overlay;
pub(crate) mod packs;
pub(crate) mod resources;
pub(crate) mod kitbar;
mod hidden_ui;
pub(crate) mod keycap;
pub(crate) mod prop;
pub(crate) mod form;
pub(crate) mod explain;
mod files_win;
pub(crate) mod start;
mod tabstrip;
pub(crate) mod terrain;
pub(crate) mod theme;
mod things;
mod prefabs;
pub(crate) mod mech;
pub(crate) mod typing;
pub(crate) mod toolgroups;
pub(crate) mod modebar;
mod optpanel;
mod palette;
mod windows;

pub use extra::ui_command;

/// A «Поставить» click that came before the model's ghost could show: the model and when.
/// A click made before the model's ghost showed: the model, when, and whether Shift was held then.
static PLACE_WAIT: std::sync::Mutex<Option<(String, std::time::Instant, bool)>> = std::sync::Mutex::new(None);

use std::collections::{HashMap, HashSet};

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowCloseRequested};
use bevy_egui::{EguiContexts, EguiPlugin, EguiPrimaryContextPass, EguiTextureHandle, egui};

use crate::actions::{self, Action, Actions, TfItem, ToolReq};
use crate::cmds::{self, Cmd};
use crate::work::{self, Finder, Problems};
use crate::assets::Lib;
use crate::catalog::{self, Catalog};
use crate::doc::Ent;
use crate::editor::{self, Ents, History, Selection, ViewState};
use crate::icons::{self, Icon, IconSet};
use crate::settings::Settings;
use crate::sound::Sounds;
use crate::layers::Layer;
use crate::minimap::{self, Minimap};
use crate::scene::{self, to_source};
use crate::tools::{self, Figures, Groups, UNITS_PER_M};
use crate::{Autosave, CamCtl, Cli, Loaded, Loader, MainCam, Places};

/// Per-entity selection boxes drawn at most; a larger selection also gets one box around all of it.
const MAX_SEL_BOXES: usize = 400;

#[derive(Clone, PartialEq, Debug)]
pub enum Tool {
    Select,
    Move,
    Rotate,
    Place(String),
    Light,
    /// «Игровые»: a game thing of the kind chosen in its panel.
    Thing,
    /// «Мои заготовки»: the prefab in hand by its file name, none while choosing.
    Prefab(String),
    Scatter,
    Erase,
    Foliage,
    Measure,
    Figure,
    Faces,
    Terrain,
    Build,
    Block,
    Vertex,
    Clip,
    Bevel,
    Cutout,
    ShapeCut,
    /// «Под модель»: a click on a model standing in a wall cuts the opening under it.
    ModelCut,
    Ladder,
    Decal,
}

/// Height of a new block, Source units: a storey, and twice a door in the editor's scale.
pub const BLOCK_HEIGHT: f32 = 128.0;

impl Tool {
    /// Name and the one thing to know, for the status line.
    fn hint(&self) -> (&'static str, &'static str) {
        match self {
            Tool::Select => ("Выбор", "{mouse:left} по вещи — выбрать, Shift — добавить, рамка — несколько"),
            Tool::Move => ("Переместить", "{mouse:drag} за стрелку — двигать; Alt при нажатии — копия"),
            Tool::Rotate => ("Повернуть", "{mouse:drag} за кольцо — повернуть; Ctrl — без шага"),
            Tool::Place(_) => ("Поставить", "{mouse:left} по земле, {mouse:wheel} — поворот, выше — потом стрелкой вверх, Esc — хватит"),
            Tool::Light => ("Свет", "{mouse:left} — поставить источник, выше или ниже — потом стрелкой, Esc — хватит"),
            Tool::Thing => ("Объекты", "{mouse:left} по месту — поставить выбранный объект, R — повернуть, Esc — хватит"),
            Tool::Prefab(_) => ("Заготовка", "{mouse:left} по земле или стене — поставить копию, R — повернуть, Esc — хватит"),
            Tool::Scatter => ("Рассыпать", "{mouse:drag} по земле — рассыпать; мазок — один шаг отмены"),
            Tool::Erase => ("Стереть", "{mouse:drag} по земле — стереть; мазок — один шаг отмены"),
            Tool::Foliage => ("Растения", "{mouse:drag} по земле — сажать; Shift — стереть, Alt + {mouse:left} — взять модель, {mouse:wheel} — размер"),
            Tool::Measure => ("Линейка", "{mouse:left} по двум точкам — расстояние и наклон; замер останется на карте, пока его не уберёте"),
            Tool::Figure => ("Фигура игрока", "{mouse:left} — поставить"),
            Tool::Faces => ("Грани", "{mouse:left} по грани — выбрать, Shift — добавить, Alt — пипетка"),
            Tool::Terrain => ("Рельеф", "{mouse:drag} по земле; {mouse:wheel} — размер, Shift + {mouse:wheel} — сила"),
            Tool::Build => ("Строить", "{mouse:drag} по земле — стена"),
            Tool::Block => ("Блок", "{mouse:drag} по земле — основание по сетке; Alt + мышь вверх-вниз — высота блока; форма — в панели справа; Esc — хватит"),
            Tool::Vertex => ("Вершины", "выберите блок, зажмите {mouse:left} на углу или точке ребра и тяните; Alt — вверх и вниз"),
            Tool::Clip => ("Резать", "{mouse:left} дважды по грани блока — линия разреза; мышь вверх-вниз — наклон; Enter — оставить обе части, {mouse:left} по части — убрать её"),
            Tool::Bevel => ("Срезать угол", "{mouse:drag} от ребра блока поперёк грани — на сколько срезать; {mouse:right} — отмена, Esc — хватит"),
            Tool::Cutout => ("Проём", "{mouse:drag} по стене — где и какого размера, потом двигать и тянуть за края; Enter — вырезать, {mouse:right} — убрать, Esc — хватит"),
            Tool::ModelCut => ("Под модель", "{mouse:left} по двери, окну или другой модели, вдвинутой в стену — проём под неё; Esc — хватит"),
            Tool::ShapeCut => ("Вырезать форму", "{mouse:drag} от середины формы на грани блока или {mouse:left} по её углам; Enter — вырезать, Esc — отмена"),
            Tool::Ladder => ("Лестница", "{mouse:drag} по стене снизу вверх; {mouse:left} по модели лестницы — путь под неё; Esc — хватит"),
            Tool::Decal => ("Наклейка", "{mouse:left} по стене, полу или земле — положить картинку, {mouse:drag} — размер; кружок — повернуть; Esc — хватит"),
        }
    }

    fn is_brush(&self) -> bool {
        matches!(self, Tool::Scatter | Tool::Erase | Tool::Foliage)
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Browser,
    Props,
    World,
    /// The «Оптимизация» mode's panel.
    Opt,
}

/// Everything the old map holds or has waiting ends without doing anything when another map takes the window
/// (Ctrl+Tab, a tab click, a close), before the new one is in place: the new map may have blocks, things and
/// ground patches with the same ids and numbers.
/// - The hand lets go: every mouse button and key held is released in the input state, so no press, release,
///   held stroke or Enter of the old map reaches the new one; the next press is a new one.
/// - «Выбор» goes in hand, and each tool drops its unfinished gesture: drags and presses, a cut line, a hole, a
///   shape outline, a block outline, a figure or text not made yet, a rope, ladder or decal under way, a road
///   by points, a wire being picked, a ramp's first point, the scatter / erase stroke, an area to populate.
/// - Questions about the old map go: deleting many things, new water or ground waiting for its drag or answer.
pub fn map_replaced(world: &mut World) {
    if let Some(mut m) = world.get_resource_mut::<ButtonInput<MouseButton>>() {
        m.reset_all();
    }
    if let Some(mut k) = world.get_resource_mut::<ButtonInput<KeyCode>>() {
        let held: Vec<KeyCode> = k.get_pressed().chain(k.get_just_pressed()).chain(k.get_just_released()).copied().collect();
        for key in held {
            // Ctrl stays down: Ctrl+Tab, Tab again goes one tab further
            if !is_modifier(key) {
                k.reset(key);
            }
        }
    }
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        let u = &mut *u;
        u.drop_tool();
        u.grips.drag = None;
        u.hd.drop_held();
        u.drag = None;
        u.press = None;
        u.stroke = None;
        u.terrain.ramp_a = None;
        u.extra.confirm_delete = None;
        u.rope.drop_held();
        u.cutl.drop_held();
        u.bevel.drop_held();
        u.cut.drop_held();
        u.shape.drop_held();
        u.outline.drop_held();
        u.fig.drop_held();
        u.text.drop_held();
        u.ladder.drop_held();
        u.decal.drop_held();
        u.mech.drop_held();
        u.populate = None;
        // another project may have its own picture under the same material name
        u.card.forget_pictures();
    }
    if let Some(mut s) = world.get_resource_mut::<crate::shape::ShapeDraw>() {
        s.drop_held();
    }
    crate::modelcut::map_replaced();
    if let Some(mut t) = world.get_resource_mut::<crate::foliage::StrokeTally>() {
        *t = Default::default();
    }
    if let Some(mut w) = world.get_resource_mut::<crate::water::WaterDraw>() {
        w.armed = false;
        w.start = None;
        w.cur = None;
    }
    if let Some(mut t) = world.get_resource_mut::<crate::disp_new::TerrainDraw>() {
        t.armed = false;
        t.start = None;
        t.cur = None;
        t.rect = None;
        t.ask = None;
    }
    crate::faces::clear_pending(world);
}

/// Shows the card tab (the selection's settings).
pub fn open_card(world: &mut World) {
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        u.tab = Tab::Props;
    }
}

#[derive(Component)]
pub struct Ghost;

#[derive(Default)]
pub(crate) struct NumEdit {
    id: u64,
    rev: u64,
    origin: [f32; 3],
    angles: [f32; 3],
    scale: f32,
    color: [u8; 3],
    brightness: f32,
}

pub struct ScatterUi {
    pub models: Vec<String>,
    pub radius: f32,
    pub density: f32,
    pub scale: [f32; 2],
    pub tilt: bool,
    pub random_yaw: bool,
    pub min_dist: f32,
    pub min_dist_props: f32,
    pub max_slope: f32,
}

#[derive(Resource)]
pub struct UiState {
    pub tool: Tool,
    place_yaw: f32,
    ghost: Option<(Entity, String)>,
    pub ghost_origin: Option<Vec3>,
    press: Option<Vec2>,
    pub(crate) cursor: Option<Vec2>,
    /// Where the cursor ray meets the ground, with the surface normal.
    pub hit: Option<(Vec3, Vec3)>,
    pub(crate) over_ui: bool,
    typing: bool,
    /// The focused field gives up its focus on the next frame, so it writes what was typed.
    focus_drop: bool,
    /// A text field has the keys (no question on screen).
    text_typing: bool,

    /// The right button is down: the letters fly the camera.
    flying: bool,
    /// A menu or a drop-down of the interface is open: letter keys stay off the map.
    popup_open: bool,
    /// A refusal or an error shown over the view for a few seconds, and the status text it came from.
    toast: Option<(String, std::time::Instant)>,
    toast_src: Option<String>,
    pub(crate) view_rect: Option<egui::Rect>,
    tab: Tab,
    /// Simple layout this frame, from the settings.
    pub simple: bool,
    more_open: bool,
    was_placing: bool,
    /// Tool strip sections folded in the full layout.
    pub(crate) tg: toolgroups::Groups,
    help: bool,
    confirm_exit: bool,
    pub lamp: crate::lamp::Lamp,
    pub thing: things::ThingUi,
    pub prefab: prefabs::PrefabUi,
    pub mech: mech::MechUi,
    num: NumEdit,
    drag: Option<bool>,
    hd: handles::Handles,
    last_sel: Vec<u64>,
    fonts_set: bool,
    pub(crate) icons: IconSet,
    pub scatter: ScatterUi,
    pub foliage: crate::foliage::Brush,
    pub foliage_presets: Vec<crate::foliage::Preset>,
    /// What the stroke did and how many static models the map has, for the card.
    pub foliage_live: (crate::foliage::StrokeTally, usize),
    /// The brush ring laid on the ground, and the fainter half ring.
    pub foliage_ring: (Vec<Vec3>, Vec<Vec3>),
    pub foliage_erasing: bool,
    /// Why nothing can be put under the brush where it stands, and where that was looked up.
    pub foliage_block: Option<&'static str>,
    pub foliage_kit_name: Option<String>,
    pub populate: Option<foliage::PopUi>,
    pub populate_view: serde_json::Value,
    foliage_probe_at: Option<(Vec3, f32, Option<&'static str>)>,
    erase_layers: HashSet<Layer>,
    erase_radius: f32,
    pub terrain: crate::sculpt::SculptUi,
    stroke: Option<(u64, Vec3)>,
    pub measure: (Option<Vec3>, Option<Vec3>),
    /// Finished ruler measurements (Bevy), shown on the map whatever tool is in hand until removed. An aid
    /// of the editor only: nothing of them goes into the map file, and another map opened drops them.
    pub measures: Vec<(Vec3, Vec3)>,
    /// Where the base of a new block was pressed (Bevy).
    pub block: Option<Vec3>,
    /// What «Блок» draws: the shape, a cylinder's sides and the height.
    pub block_shape: &'static str,
    /// The shape the drag makes now: a wedge rises the way the drag goes.
    pub block_shape_now: &'static str,
    pub block_sides: u32,
    pub block_height: f32,
    /// «Труба» and «Купол»: their numbers for the next one, and why the one dragged now cannot be made.
    pub round: RoundUi,
    /// What the brush card showed this frame, for the `ui` command.
    pub brush_card: Option<serde_json::Value>,
    /// The picked thing's own history, for the card.
    pub hist: crate::objhist::CardHist,
    /// «Блок» has looked at the camera since it was picked (and tipped a flat one down).
    block_seen: bool,
    /// The block was started on a brush: its far corner is found on the start's level, through whatever
    /// stands in between.
    block_level: bool,
    /// The block the drag would make, Source units, and which of its sides lie on a neighbour's face.
    pub block_box: Option<([f64; 3], [f64; 3])>,
    pub block_stuck: [bool; 4],
    /// Material of a new block's every side, and whether the material window is choosing it.
    pub block_material: String,
    pub block_pick: bool,
    /// «Резать»: the line on a block's face, the tilt and both halves; a side chosen on the card.
    pub cutl: cutline::CutUi,
    /// «Блок» in the form «По точкам»: the corners clicked so far.
    pub outline: blockpts::OutlineUi,
    pub fig: figdraw::FigUi,
    pub text: textdraw::TextUi,
    pub cutl_keep: Option<&'static str>,
    /// «Срезать угол»: the edge, flat or round, the size.
    pub bevel: cutline::BevelUi,
    /// «Проём»: the shape, its sides and the hole being dragged.
    pub cut: cutout::CutUi,
    /// «Вырезать форму»: the outline on a block's face and what it gives.
    pub shape: shapecut::ShapeUi,
    /// The opening the model in hand would get where it would go now.
    pub model_cut: Option<crate::modelcut::Ghost>,
    /// Why the last click of «Под модель» cut nothing.
    pub model_cut_last: Option<String>,
    pub shape_refresh: bool,
    /// The way of «Проём / вырез» used last, by its id in [`cutpick::KINDS`].
    pub cut_kind: &'static str,
    /// «Приставная лестница»: the ladder being dragged, and the selected one's problems.
    pub ladder: ladder::LadderUi,
    /// «Верёвка»: the points being put, the point of a selected rope being dragged.
    pub rope: rope::RopeUi,
    /// «Наклейка»: the picture chosen, the one being laid or turned.
    pub decal: decal::DecalUi,
    pub grips: grips::Grips,
    /// Height over the ground of what the placing tools put down next, set with Alt and the mouse.
    pub(crate) lift: lift::Lift,
    browser: browser::BrowserUi,
    card: card::CardUi,
    pub(crate) overlay: overlay::Overlay,
    /// A pointer set over the control port; stands in for the mouse until released.
    settings_open: bool,
    /// Interface scale being dragged in settings, applied on release.
    zoom_edit: Option<f32>,
    /// Interface zoom: window pixels per interface point.
    pub(crate) zoom: f32,
    occluded: HashSet<u64>,
    occl_cursor: usize,
    /// A frame being dragged over the 3D view or the top view to select many things.
    frame: frame::Live,
    /// The keys that work now, for the panel at the bottom left of the view.
    keys_now: keypanel::Table,
    /// Drawing build areas is on, with the area chosen (its number and name): the keys table shows the area
    /// keys and Delete takes the chosen one away.
    pub area_tool: Option<Option<(usize, String)>>,
    /// Delete was pressed for the chosen area; the areas' system takes it.
    pub area_delete: bool,
    sel_radius: f32,
    rand_scale: [f32; 2],
    pub(crate) extra: extra::ExtraUi,
    /// Esc was taken by the keys this frame.
    esc_done: bool,
    /// The build tool is over an opening it fills in with Delete: the key is not «Удалить» then.
    pub build_delete: bool,
    /// A work mode asked for by its key, the top bar, the command search or a lesson; switched next.
    pub mode_req: Option<crate::modes::Mode>,
    /// A command to run once that switch is done.
    pub mode_then: Option<Cmd>,
    /// «…» on the strip of a mode in «Простой»: its other tools are shown too.
    mode_more: bool,
    /// What the mode did with the last pick, by the cursor.
    pub mode_note: Option<modebar::Note>,
}

impl UiState {
    /// The field that had the keys gives them up.
    pub fn drop_focus(&mut self) {
        self.focus_drop = true;
    }


    pub(crate) fn refresh_card(&mut self) {
        self.num.id = u64::MAX;
    }

    /// Something is being carried by its handles.
    pub fn carrying(&self) -> bool {
        self.hd.drag.is_some()
    }

    /// A text field has the keyboard, or a dialog is asking something.
    pub fn typing(&self) -> bool {
        self.typing
    }

    /// The 3D view between the panels as of the last frame, in interface points.
    pub fn view_area(&self) -> Option<egui::Rect> {
        self.extra.marks.get("view").copied()
    }

    /// «Выбор» in hand, no tool row open, no mode switch waiting: a map opens without what was held over
    /// the one before it.
    pub fn drop_tool(&mut self) {
        self.tool = Tool::Select;
        self.shape.forget();
        self.measure = (None, None);
        self.measures.clear();
        self.tg.open = None;
        self.tg.more = false;
        self.tg.mode_req = None;
        self.mode_req = None;
        self.mode_then = None;
        self.mode_more = false;
        self.mode_note = None;
    }

    /// Bookmarks and variants are read again in a couple of frames.
    pub fn refresh_lists(&mut self) {
        self.extra.refresh_in = 2;
    }

    #[cfg(test)]
    pub(crate) fn test_new() -> Self {
        Self::new()
    }

    fn new() -> Self {
        Self {
            tool: Tool::Select,
            place_yaw: 0.0,
            ghost: None,
            ghost_origin: None,
            press: None,
            cursor: None,
            hit: None,
            over_ui: false,
            typing: false,
            focus_drop: false,
            text_typing: false,

            flying: false,
            popup_open: false,
            toast: None,
            toast_src: None,
            view_rect: None,
            tab: Tab::Browser,
            simple: true,
            more_open: false,
            was_placing: false,
            tg: Default::default(),
            help: false,
            confirm_exit: false,
            lamp: Default::default(),
            thing: Default::default(),
            prefab: Default::default(),
            mech: Default::default(),
            num: NumEdit::default(),
            drag: None,
            hd: handles::Handles::default(),
            last_sel: Vec::new(),
            fonts_set: false,
            icons: IconSet::default(),
            scatter: ScatterUi { models: Vec::new(), radius: 256.0, density: 0.3, scale: [0.85, 1.15], tilt: false, random_yaw: true, min_dist: 48.0, min_dist_props: 24.0, max_slope: 45.0 },
            foliage: Default::default(),
            foliage_presets: Vec::new(),
            foliage_live: Default::default(),
            foliage_ring: Default::default(),
            foliage_erasing: false,
            foliage_block: None,
            foliage_kit_name: None,
            populate: None,
            populate_view: serde_json::Value::Null,
            foliage_probe_at: None,
            erase_layers: [Layer::Trees, Layer::Plants, Layer::Rocks].into_iter().collect(),
            erase_radius: 192.0,
            terrain: Default::default(),
            stroke: None,
            measure: (None, None),
            measures: Vec::new(),
            block: None,
            block_shape: "block",
            block_shape_now: "block",
            block_sides: 8,
            block_height: BLOCK_HEIGHT,
            round: RoundUi::default(),
            fig: figdraw::FigUi::default(),
            text: textdraw::TextUi::default(),
            block_seen: false,
            brush_card: None,
            hist: Default::default(),
            block_level: false,
            block_box: None,
            block_stuck: [false; 4],
            block_material: crate::brushes::BOX_MATERIAL.to_string(),
            block_pick: false,
            cutl: Default::default(),
            outline: Default::default(),
            cutl_keep: None,
            bevel: Default::default(),
            cut: Default::default(),
            shape: Default::default(),
            model_cut: None,
            model_cut_last: None,
            shape_refresh: false,
            cut_kind: "build.opening",
            ladder: Default::default(),
            rope: Default::default(),
            decal: Default::default(),
            grips: Default::default(),
            lift: Default::default(),
            browser: browser::BrowserUi::default(),
            card: card::CardUi::default(),
            overlay: overlay::Overlay::default(),
            settings_open: false,
            zoom_edit: None,
            zoom: 1.0,
            occluded: HashSet::new(),
            occl_cursor: 0,
            frame: Default::default(),
            keys_now: Default::default(),
            area_tool: None,
            area_delete: false,
            sel_radius: 512.0,
            rand_scale: [0.85, 1.15],
            extra: extra::ExtraUi { refresh_in: 2, ..Default::default() },
            esc_done: false,
            build_delete: false,
            mode_req: None,
            mode_then: None,
            mode_more: false,
            mode_note: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_test() -> Self {
        Self::new()
    }
}

pub fn add(app: &mut App) {
    textaudit::add(app);
    crate::mouse::add(app);
    app.add_plugins(EguiPlugin::default())
        .insert_resource(UiState::new())
        .init_resource::<Finder>()
        .init_resource::<Problems>()
        .init_resource::<explain::Explain>()
        .init_resource::<terrain::SurfaceHover>()
        .add_systems(PreUpdate, apply_ui_zoom.after(bevy_egui::EguiPreUpdateSet::InitContexts).before(bevy_egui::EguiPreUpdateSet::ProcessInput))
        .add_systems(EguiPrimaryContextPass, zoom_watch.run_if(|| std::env::args().any(|a| a == "--control")))
        .add_systems(Update, terrain::hover.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, terrain::label.after(ui_system))
        .add_systems(EguiPrimaryContextPass, foliage::cursor_label.after(ui_system))
        .add_systems(EguiPrimaryContextPass, crate::shape::overlay_system.after(ui_system))
        .add_systems(Update, explain::hover.after(actions::run_actions))
        .init_resource::<crate::objhist::GhostModel>()
        .add_systems(Update, (crate::objhist::to_card.after(crate::collab::client::observe_history), crate::objhist::ghost_model.after(crate::objhist::to_card), crate::objhist::draw_ghost))
        .add_systems(Update, (fresh_over_ui, typed_before_press, apply_tool_req, ui_requests, flyhold::track, cam_control, hotkeys, nudge::apply.run_if(map_open), handles::update.run_if(map_open), viewport_input.run_if(map_open), extra::run_cmds, modebar::apply).chain().before(actions::run_actions))
        .add_systems(Update, (icon_occlusion, (crate::drop::on_close, close_requests).chain(), sound_tidy).after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, ui_system.run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(EguiPrimaryContextPass, build::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(EguiPrimaryContextPass, cutout::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, cutout::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, shapecut::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, shapecut::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, crate::modelcut::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, (crate::modelcut::draw, crate::modelcut::follow).after(actions::run_actions))
        .insert_gizmo_config(cutline::OverBlocks, GizmoConfig { depth_bias: -1.0, ..default() })
        .add_systems(EguiPrimaryContextPass, cutline::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, cutline::draw.after(actions::run_actions))
        .add_systems(Update, blockpts::draw.after(actions::run_actions))
        .add_systems(Update, figdraw::draw.after(actions::run_actions))
        .add_systems(Update, textdraw::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, textdraw::report.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(EguiPrimaryContextPass, figdraw::report.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(EguiPrimaryContextPass, blockpts::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(EguiPrimaryContextPass, ladder::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, ladder::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, rope::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, rope::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, decal::overlay.after(ui_system).run_if(|s: Res<crate::app::Session>| !s.start))
        .add_systems(Update, decal::draw.after(actions::run_actions))
        .add_systems(EguiPrimaryContextPass, (start::system.after(ui_system), files_win::system.after(start::system), newmap::system.after(start::system), buildset::system.after(ui_system), nogame::system.after(ui_system), bounds::system.after(ui_system), starter::system.after(ui_system), heightmap::system.after(ui_system), foreign::system.after(ui_system), leak::system.after(ui_system), ready::system.after(ui_system), cubemaps::system.after(ui_system), sendpack::system.after(ui_system), crate::lessons::system.after(start::system), guide::system.after(start::system)))
        .add_systems(Update, files_win::refresh.after(actions::run_actions));
}

/// Passes laid out at another zoom than the one the editor reads for them, for the control port.
static ZOOM_GLITCH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// «Размер интерфейса» put into egui before the input of the frame is read. `set_zoom_factor` waits for the next
/// pass to begin, after bevy_egui has already turned the cursor into points at the old zoom: for that frame the
/// pointer stood where the old layout had it. The cursor egui keeps from the last move is in points too, and a
/// press without a move would land there; it is moved along to where the same window pixel is now.
fn apply_ui_zoom(
    mut q: Query<(Entity, &mut bevy_egui::EguiContext, &mut bevy_egui::input::EguiContextPointerPosition), With<bevy_egui::PrimaryEguiContext>>,
    mut events: MessageWriter<bevy_egui::input::EguiInputEvent>,
    settings: Res<Settings>,
    cursor: Res<crate::input::Pointer>,
    mut ui: Option<ResMut<UiState>>,
) {
    for (context, mut ctx, mut pointer) in &mut q {
        let ctx = ctx.get_mut();
        let old = ctx.zoom_factor();
        let new = settings.ui_scale;
        if (old - new).abs() <= 1e-3 {
            continue;
        }
        ctx.options_mut(|o| o.zoom_factor = new);
        if let Some(u) = ui.as_mut() {
            u.zoom = new;
        }
        // with the cursor out of the window egui has no pointer to move
        if cursor.pos.is_some() {
            pointer.position = (pointer.position.to_vec2() * (old / new)).to_pos2();
            events.write(bevy_egui::input::EguiInputEvent { context, event: egui::Event::PointerMoved(pointer.position) });
        }
        ZOOM_CHANGES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The window, what a press would land on and every window shown, in window pixels, for the control port's
/// checks of a large interface.
pub(crate) fn geometry_report(ctx: &egui::Context, out: &mut serde_json::Value) {
    let zoom = theme::zoom(ctx);
    let px = |r: egui::Rect| [r.min.x * zoom, r.min.y * zoom, r.max.x * zoom, r.max.y * zoom];
    out["zoom"] = serde_json::json!(zoom);
    out["zoom_glitch_frames"] = serde_json::json!(ZOOM_GLITCH.load(std::sync::atomic::Ordering::Relaxed));
    out["zoom_changes"] = serde_json::json!(ZOOM_CHANGES.load(std::sync::atomic::Ordering::Relaxed));
    out["window_size"] = serde_json::json!([ctx.content_rect().width() * zoom, ctx.content_rect().height() * zoom]);
    out["hit"] = ctx.viewport(|v| {
        serde_json::json!({
            "click": v.hits.click.map(|w| px(w.interact_rect)),
            "drag": v.hits.drag.map(|w| px(w.interact_rect)),
            "layer": v.hits.click.map(|w| format!("{:?}", w.layer_id.order)),
        })
    });
    out["areas"] = ctx.memory(|m| {
        let mut v: Vec<serde_json::Value> = m
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|l| matches!(l.order, egui::Order::Middle | egui::Order::Foreground))
            .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
            .filter(|(_, r)| r.is_finite() && r.width() > 1.0 && r.height() > 1.0)
            .map(|(l, r)| serde_json::json!({"order": format!("{:?}", l.order), "id": format!("{:?}", l.id), "rect": px(r)}))
            .collect();
        v.sort_by_key(|a| a["id"].to_string());
        serde_json::Value::Array(v)
    });
}

/// Counts the passes where egui's pointer is not where the window's cursor is (only under `--control`).
fn zoom_watch(mut contexts: EguiContexts, pointer: Res<crate::input::Pointer>) {
    let Ok(ctx) = contexts.ctx_mut() else { return };
    if let (Some(p), Some(c)) = (ctx.input(|i| i.pointer.latest_pos()), pointer.pos) {
        if (p.to_vec2() * theme::zoom(ctx) - egui::vec2(c.x, c.y)).length() > 1.0 {
            ZOOM_GLITCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// Times «Размер интерфейса» reached egui, for the control port.
static ZOOM_CHANGES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Clicks in the view mean something only while a map is open, not on the start screen.
fn map_open(ed: Option<Res<crate::editor::Editor>>, s: Res<crate::app::Session>) -> bool {
    ed.is_some() && !s.start
}

/// Text search over an entity: id, class, model, targetname.
pub fn ent_matches(id: u64, e: &Ent, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    id.to_string() == q
        || e.class().to_lowercase().contains(q)
        || e.get("model").map(|m| m.to_lowercase().contains(q)).unwrap_or(false)
        || e.get("targetname").map(|m| m.to_lowercase().contains(q)).unwrap_or(false)
}

// ------------------------------------------------------------------------------------------ input

fn apply_tool_req(
    mut actions: ResMut<Actions>,
    mut ui: ResMut<UiState>,
    mut face_sel: ResMut<crate::faces::FaceSel>,
    mut face_view: ResMut<crate::faces::FaceView>,
    mut face_ui: ResMut<crate::faces::FaceUi>,
) {
    // Esc or another tool: the screen stays without a camera, and the next screen starts afresh
    if ui.tool != Tool::Thing && ui.thing.camera_for.is_some() {
        ui.thing.camera_for = None;
    }
    if std::mem::take(&mut actions.replace_done) {
        ui.browser.replace_for = false;
    }
    if let Some(t) = actions.tool_req.take() {
        let was_faces = ui.tool == Tool::Faces;
        ui.grips.slope = matches!(t, ToolReq::Slope);
        ui.tool = match t {
            ToolReq::Select => Tool::Select,
            ToolReq::Move => Tool::Move,
            ToolReq::Rotate => Tool::Rotate,
            ToolReq::Place(m) => {
                ui.tab = Tab::Browser;
                ui.browser.source = browser::Source::Catalog;
                Tool::Place(m)
            }
            ToolReq::PlaceLight => Tool::Light,
            ToolReq::Thing(kind, sound) => {
                things::take(&mut ui, kind.as_deref().unwrap_or(""), sound);
                Tool::Thing
            }
            ToolReq::Scatter => {
                ui.tab = Tab::Browser;
                ui.browser.source = browser::Source::Catalog;
                Tool::Scatter
            }
            ToolReq::Erase => Tool::Erase,
            ToolReq::Measure => Tool::Measure,
            ToolReq::Figure => Tool::Figure,
            ToolReq::Faces => Tool::Faces,
            ToolReq::Terrain => Tool::Terrain,
            ToolReq::Build => Tool::Build,
            ToolReq::Foliage => {
                ui.tab = Tab::Browser;
                ui.browser.source = browser::Source::Catalog;
                Tool::Foliage
            }
            ToolReq::Block => Tool::Block,
            ToolReq::Vertex | ToolReq::Slope => Tool::Vertex,
            ToolReq::Clip => Tool::Clip,
            ToolReq::Bevel => Tool::Bevel,
            ToolReq::Hole => {
                ui.shape.take(true);
                Tool::ShapeCut
            }
            ToolReq::Cutout => Tool::Cutout,
            ToolReq::ShapeCut => {
                ui.shape.take(false);
                Tool::ShapeCut
            }
            ToolReq::Ladder => Tool::Ladder,
            ToolReq::Decal => Tool::Decal,
            ToolReq::OutlineEdit => {
                blockpts::start_edit(&mut ui);
                Tool::Block
            }
        };
        if was_faces && ui.tool != Tool::Faces {
            crate::faces::leave_res(&mut face_sel, &mut face_view, &mut face_ui);
        }
    }
}

/// `ui` commands from the control port: panel switches and the stand-in pointer.
fn ui_requests(sel: Res<Selection>, mut actions: ResMut<Actions>, mut u: ResMut<UiState>, mut set: ResMut<Settings>, mut problems: ResMut<Problems>, mut script: ResMut<crate::input::Script>) {
    for r in std::mem::take(&mut actions.ui_req) {
        if let Some(q) = &r.palette {
            u.extra.palette = Some(extra::Palette { query: q.clone(), fresh: true, ..Default::default() });
        }
        if r.close_palette {
            u.extra.palette = None;
        }
        if let Some(p) = r.menu_at {
            u.extra.ctx_req = Some(Vec2::new(p[0], p[1]));
        }
        if r.close_menu {
            u.extra.ctx = None;
        }
        if let Some(b) = r.keys {
            u.extra.keys_open = b;
        }
        if let Some(b) = r.stats {
            u.extra.stats_open = b;
            u.extra.stats = None;
            if let Some(t) = r.stats_tab {
                u.extra.stats_tab = t;
            }
        }
        if let Some(b) = r.problems {
            u.extra.problems_open = b;
        }
        if let Some(b) = r.history {
            u.extra.history_open = b;
            u.extra.refresh_in = 2;
        }
        if let Some(v) = &r.views {
            for a in ortho::Axis::ALL {
                u.extra.ortho.set(a, v.iter().any(|c| c == a.code()));
            }
        }
        if let Some(list) = &r.problems_off {
            for c in list {
                if let Some(k) = work::Trouble::ALL.into_iter().find(|t| t.code() == c) {
                    if !problems.off.remove(&k) {
                        problems.off.insert(k);
                    }
                }
            }
        }
        if let Some(b) = r.debug_hits {
            u.hd.debug = b;
        }
        if let Some(b) = r.confirm_delete {
            u.extra.confirm_delete = b.then(|| sel.ids.iter().copied().collect());
        }
        if let Some(s) = &r.source {
            u.browser.source = if s == "map" { browser::Source::Map } else { browser::Source::Catalog };
            u.tab = Tab::Browser;
        }
        if let Some(v) = &r.view {
            u.browser.view = match v.as_str() {
                "small" => browser::View::Small,
                "rows" => browser::View::Rows,
                _ => browser::View::Large,
            };
        }
        if let Some(p) = &r.panel {
            u.tab = if p == "props" { Tab::Props } else { Tab::Browser };
        }
        if let Some(b) = r.settings {
            u.settings_open = b;
        }
        if let Some(b) = r.legend {
            set.legend = b;
        }
        if let Some(b) = r.help {
            u.help = b;
        }
        if let Some(b) = r.more {
            u.card.more = b;
        }
        if let Some(f) = &r.filters {
            u.browser.filter.on = f.iter().cloned().collect();
        }
        if let Some(b) = r.show_filters {
            u.browser.show_filters = b;
        }
        if let Some(q) = &r.search {
            u.browser.search = q.clone();
        }
        if let Some(e) = &r.expand {
            u.browser.expanded = e.iter().cloned().collect();
        }
        // the same path as a real mouse: cursor and button messages, a frame apart
        use crate::input::Step;
        if let Some(p) = r.pointer {
            script.queue(vec![Step::Move(p)]);
        }
        if r.click {
            script.queue(vec![Step::Wait(1), Step::Click("left".into())]);
        }
        if r.release_pointer {
            script.queue(vec![Step::Leave]);
        }
        if r.tab {
            cycle_pick(&mut u, &mut actions, 1);
        }
    }
}

/// Steps the pick list, or the things under the last click, by `step` and selects that one.
fn cycle_pick(u: &mut UiState, actions: &mut Actions, step: isize) {
    let o = &mut u.overlay;
    let Some(p) = o.pick.as_mut().or(o.cycle.as_mut()) else { return };
    if p.ids.is_empty() {
        return;
    }
    p.cur = (p.cur as isize + step).rem_euclid(p.ids.len() as isize) as usize;
    let (ids, cur) = (p.ids.clone(), p.cur);
    for q in [o.pick.as_mut(), o.cycle.as_mut()].into_iter().flatten() {
        if q.ids == ids {
            q.cur = cur;
        }
    }
    actions.push(select_one(Some(ids[cur]), false));
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cam_control(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut ctl: ResMut<CamCtl>,
    mut ui: ResMut<UiState>,
    view: Res<ViewState>,
    set: Res<Settings>,
    pointer: Res<crate::input::Pointer>,
    mut cam: Query<&mut Transform, With<MainCam>>,
    mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>,
    build: Option<Res<crate::build::BuildUi>>,
) {
    let Ok(mut tf) = cam.single_mut() else { return };
    let looking = buttons.pressed(MouseButton::Right);
    // a right click that does not turn the view opens the context menu
    // a right press that cancels a drag is only that
    // in the build tool a right click steps back instead
    let holding = ui.drag.is_some() || ui.hd.drag.is_some() || ui.grips.busy() || ui.block.is_some() || ui.cutl.held() || ui.shape.centre.is_some() || (ui.tool == Tool::Build && build.is_some_and(|b| b.held())) || ui.decal.held();
    let held_right = holding && set.move_while_placing;
    if buttons.just_pressed(MouseButton::Right) && !ui.over_ui && !held_right && !matches!(ui.tool, Tool::Build | Tool::Cutout | Tool::ShapeCut | Tool::Clip | Tool::Bevel | Tool::Ladder | Tool::Decal) {
        ui.extra.rpress = pointer.pos.or(ui.cursor).map(|c| extra::RightPress { at: c, raw: 0.0, px: 0.0, t: std::time::Instant::now(), frames: 0 });
    } else if let Some(r) = ui.extra.rpress.as_mut() {
        r.frames += 1;
    }
    if looking {
        if let Some(r) = ui.extra.rpress.as_mut() {
            r.raw += motion.delta.length();
            if let Some(c) = pointer.pos {
                r.px = r.px.max(c.distance(r.at));
            }
        }
    }
    if buttons.just_released(MouseButton::Right) {
        if let Some(r) = ui.extra.rpress.take() {
            // Judged by how far the cursor went in pixels: raw counts of a high-resolution mouse run to dozens
            // under a hand that only clicks. Raw counts only catch a long turn where the cursor stays put.
            // A release a few frames after the press is a click however long those frames took: one slow
            // frame must not eat the menu.
            if r.px < 6.0 && r.raw < 400.0 && (r.t.elapsed().as_millis() < 900 || r.frames <= 4) {
                ui.extra.ctx_req = Some(r.at);
            }
        }
    }
    if let Ok(mut c) = cursor.single_mut() {
        if buttons.just_pressed(MouseButton::Right) && !ui.over_ui {
            c.grab_mode = CursorGrabMode::Locked;
            c.visible = false;
        }
        if buttons.just_released(MouseButton::Right) {
            c.grab_mode = CursorGrabMode::None;
            c.visible = true;
        }
    }
    let locked = cursor.single().map(|c| c.grab_mode == CursorGrabMode::Locked).unwrap_or(false);
    if looking && locked {
        let s = 0.0022 * set.mouse_sens;
        let dy = if set.invert_y { -motion.delta.y } else { motion.delta.y };
        ctl.yaw -= motion.delta.x * s;
        ctl.pitch = (ctl.pitch - dy * s).clamp(-1.55, 1.55);
    }
    let raw = if scroll.delta.y == 0.0 && ui.tool == Tool::Terrain { scroll.delta.x } else { scroll.delta.y };
    let notches = match scroll.unit {
        MouseScrollUnit::Line => raw,
        MouseScrollUnit::Pixel => raw / 40.0,
    };
    if notches != 0.0 && !ui.over_ui {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        if matches!(ui.tool, Tool::Place(_) | Tool::Prefab(_) | Tool::Thing) && !looking {
            let step = view.place_turn_step();
            ui.place_yaw = (ui.place_yaw + notches.signum() * step).rem_euclid(360.0);
        } else if ui.tool == Tool::Foliage && !looking {
            ui.foliage.radius = (ui.foliage.radius * 1.15f32.powf(notches)).clamp(16.0, 4096.0);
        } else if ui.tool == Tool::Terrain && !looking {
            // wheel sizes the terrain brush, Shift+wheel sets its strength
            let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
            let t = &mut ui.terrain;
            if shift {
                t.strength = (t.strength + notches * 5.0).clamp(*crate::sculpt::STRENGTH.start(), *crate::sculpt::STRENGTH.end()).round();
            } else if t.brush == crate::sculpt::Brush::Ramp {
                t.ramp_width = (t.ramp_width * 1.15f32.powf(notches)).clamp(*crate::shapes::WIDTH.start(), *crate::shapes::WIDTH.end());
            } else if t.brush == crate::sculpt::Brush::Trail {
                t.path_width = (t.path_width * 1.15f32.powf(notches)).clamp(*crate::trail::WIDTH.start(), *crate::trail::WIDTH.end());
            } else {
                t.radius = (t.radius * 1.15f32.powf(notches)).clamp(*crate::sculpt::RADIUS.start(), *crate::sculpt::RADIUS.end());
            }
            let said = if shift {
                format!("{} {:.0}", if t.brush == crate::sculpt::Brush::Stamp { "Высота" } else { "Сила" }, t.strength)
            } else if t.brush == crate::sculpt::Brush::Ramp {
                format!("Ширина {:.0}", t.ramp_width)
            } else if t.brush == crate::sculpt::Brush::Trail {
                format!("Ширина {:.0}", t.path_width)
            } else {
                format!("{} {:.0}", if t.brush == crate::sculpt::Brush::Stamp { "Размер" } else { "Радиус" }, t.radius)
            };
            t.wheel_said = Some((said, std::time::Instant::now()));
        } else if ui.tool.is_brush() && ctrl && !looking {
            // Ctrl+wheel sizes the brush
            let k = 1.15f32.powf(notches);
            if ui.tool == Tool::Scatter {
                ui.scatter.radius = (ui.scatter.radius * k).clamp(16.0, 4096.0);
            } else {
                ui.erase_radius = (ui.erase_radius * k).clamp(16.0, 4096.0);
            }
        } else if holding && set.move_while_placing && buttons.pressed(MouseButton::Left) {
            // during a drag the wheel brings the view nearer or further, toward what is under the pointer
            let fwd = tf.forward().as_vec3();
            let to = ui.hit.map(|h| h.0 - tf.translation).filter(|d| d.length() > 1.0);
            let step = to.map_or(fwd * 64.0, |d| d * 0.15);
            if notches < 0.0 || to.is_none_or(|d| d.length() > 32.0) {
                tf.translation += step * notches;
            }
        } else {
            ctl.speed = (ctl.speed * 1.25f32.powf(notches)).clamp(25.0, 20000.0);
        }
    }
    tf.rotation = Quat::from_euler(EulerRot::YXZ, ctl.yaw, ctl.pitch, 0.0);
    // flying keys only while looking, so the same letters can be tool keys otherwise
    let mut v = Vec3::ZERO;
    let fwd = tf.forward().as_vec3();
    let right = tf.right().as_vec3();
    if looking {
        for (k, d) in [(KeyCode::KeyW, fwd), (KeyCode::KeyS, -fwd), (KeyCode::KeyD, right), (KeyCode::KeyA, -right), (KeyCode::KeyE, Vec3::Y), (KeyCode::KeyQ, -Vec3::Y)] {
            if keys.pressed(k) {
                v += d;
            }
        }
        if keys.pressed(KeyCode::Space) {
            v += Vec3::Y;
        }
    }
    let boost = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) { 4.0 } else { 1.0 };
    let want = if v != Vec3::ZERO { v.normalize() * ctl.speed * boost } else { Vec3::ZERO };
    // the first frame after an idle sleep would carry the whole sleep
    let dt = time.delta_secs().min(0.05);
    ctl.vel = if set.fly_accel <= 0.0 { want } else { ctl.vel.lerp(want, 1.0 - (-dt * 3.0 / set.fly_accel).exp()) };
    if ctl.vel.length_squared() < 1.0 && want == Vec3::ZERO {
        ctl.vel = Vec3::ZERO;
    }
    tf.translation += ctl.vel * dt;
}

#[allow(clippy::too_many_arguments)]
fn hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut ui: ResMut<UiState>,
    mut actions: ResMut<Actions>,
    sel: Res<Selection>,
    cli: Res<Cli>,
    view: Res<ViewState>,
    set: Res<Settings>,
    finder: Res<Finder>,
    (bsel, gsel): (Option<Res<crate::brushes::BrushSel>>, Option<Res<crate::groundsel::GroundSel>>),
    faces: (ResMut<crate::faces::FaceUi>, ResMut<crate::faces::FaceSel>, ResMut<crate::faces::FaceView>, Option<ResMut<crate::buildjob::BuildUi>>),
    mm: Option<Res<crate::minimap::Minimap>>,
    drawing: Option<Res<crate::disp_new::TerrainDraw>>,
    mut world_ui: ResMut<crate::world::WorldUi>,
    shape: Option<Res<crate::shape::ShapeDraw>>,
) {
    let (mut face_ui, mut face_sel, mut face_view, mut build) = faces;
    ui.esc_done = false;
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    ui.flying = buttons.pressed(MouseButton::Right);
    // the key list in «Настройки» waits for a new key: the first press goes there and runs nothing
    if ui.extra.bind.wait.is_some() {
        if let Some(code) = keys.get_just_pressed().copied().find(|c| !cmds::is_modifier(*c)) {
            ui.extra.bind.got = Some(cmds::Key { code, ctrl, shift, alt });
        }
        return;
    }
    let kc = key_ctx(&ui, &view, &set);
    // Alt and a number: the work modes, from anywhere and in the middle of a drag too (the switch drops it)
    if !ui.typing && alt && !ctrl && !shift {
        for code in keys.get_just_pressed() {
            if let Some(cmds::Press::Mode(m)) = cmds::resolve(&kc, &cmds::Key { code: *code, ctrl, shift, alt }) {
                ui.mode_req = Some(m);
                return;
            }
        }
    }
    // Ctrl+S saves while a number is being typed too: the field gives it up first (see Actions::leaves_fields)
    if kc.typing && ui.text_typing && ctrl && !shift && !alt && keys.just_pressed(KeyCode::KeyS) {
        actions.push(Action::Save { path: None });
        return;
    }
    if kc.typing || kc.busy {
        return;
    }
    let jp = |k| keys.just_pressed(k);
    let has_sel = !sel.ids.is_empty() || bsel.as_ref().is_some_and(|b| !b.ids.is_empty()) || gsel.as_ref().is_some_and(|g| !g.ids.is_empty());
    // drawing by points takes Enter, Backspace and Esc before anything else on the map
    if shape.is_some_and(|s| s.armed) && !ctrl && !alt && !ui.popup_open && ui.extra.ctx.is_none() {
        let op = if jp(KeyCode::Escape) {
            ui.esc_done = true;
            Some("cancel")
        } else if jp(KeyCode::Enter) || jp(KeyCode::NumpadEnter) {
            Some("enter")
        } else if jp(KeyCode::Backspace) {
            Some("pop")
        } else {
            None
        };
        if let Some(op) = op {
            actions.push(Action::Shape(crate::shape::ShapeReq { op: op.into(), ..Default::default() }));
            return;
        }
    }
    if jp(KeyCode::Escape) {
        ui.esc_done = true;
        // the topmost thing goes first: a menu or the command search over the large catalogue closes alone
        if ui.extra.ctx.is_some() {
            ui.extra.ctx = None;
        } else if gsel.as_ref().is_some_and(|g| g.ask || g.lay.is_some()) {
            // the ground's question answers Esc itself
        } else if ui.popup_open {
            // egui closes its own menu on Esc
        } else if ui.extra.palette.is_some() {
            ui.extra.palette = None;
        } else if ui.help {
            ui.help = false;
        } else if ui.browser.big {
            ui.browser.big = false;
            ui.browser.big_back = false;
        } else if ui.browser.big_back && matches!(ui.tool, Tool::Place(_)) {
            // placing a model from the large catalogue given up: it comes back
            ui.tool = Tool::Select;
        } else if ui.more_open {
            ui.more_open = false;
        } else if let Some(b) = build.as_mut().filter(|b| b.dialog) {
            b.dialog = false;
        } else if ui.extra.confirm_delete.is_some() || bsel.as_ref().is_some_and(|b| b.ask_delete.is_some()) || face_ui.confirm_open() {
            // its modal answers Esc itself
        } else if ui.settings_open {
            ui.settings_open = false;
        } else if face_ui.browser {
            face_ui.close_browser();
        } else if ui.overlay.pick.is_some() {
            ui.overlay.pick = None;
        } else if ui.browser.replace_for {
            ui.browser.replace_for = false;
        } else if face_sel.paint.is_some() {
            face_sel.paint = None;
            face_view.paint = None;
            actions.push(Action::Face(crate::faces::FaceReq { op: "paint_mode".into(), on: Some(false), ..Default::default() }));
        } else if ui.tool == Tool::Faces && face_sel.eyedrop {
            face_sel.eyedrop = false;
            face_view.eyedrop = false;
            actions.push(Action::Face(crate::faces::FaceReq { op: "eyedrop".into(), on: Some(false), ..Default::default() }));
        } else if ui.tool == Tool::Faces && !face_sel.faces.is_empty() {
            crate::faces::clear_sel(&mut face_sel, &mut face_view);
        } else if ui.tab == Tab::World {
            // the open choice of sky or colour table first, then a zone being placed, then the tab
            if world_ui.sky_pick || world_ui.lut_pick {
                world_ui.sky_pick = false;
                world_ui.lut_pick = false;
            } else if world_ui.zone_add {
                actions.push(Action::World(crate::world::WorldReq { op: "zone_arm".into(), on: Some(false), ..Default::default() }));
            } else {
                ui.tab = Tab::Props;
            }
        } else if ui.tool == Tool::ShapeCut && ui.shape.busy() {
            ui.shape.reset();
        } else if ui.tool == Tool::Cutout && ui.cut.busy() {
            ui.cut.drop_hole();
        } else if ui.tool == Tool::Block && ui.block_shape == "outline" && blockpts::escape(&mut ui) {
        } else if ui.tool == Tool::Block && ui.block_shape == "figure" && figdraw::escape(&mut ui) {
        } else if ui.tool == Tool::Clip && ui.cutl.busy() {
            ui.cutl.reset();
        } else if ui.tool == Tool::Bevel && (ui.bevel.busy() || ui.bevel.edge.is_some()) {
            ui.bevel.cancel();
        } else if ui.tool == Tool::Build {
            // the build tool steps back on its own: chain, then the tool
        } else if mm.is_some_and(|m| m.show) {
            actions.push(Action::Minimap { show: Some(false), refresh: false, path: None });
        } else if drawing.as_ref().is_some_and(|d| d.armed) {
            // the «Новый рельеф» card answers Esc itself: its question, else the drawing's «Отмена»
        } else if ui.tool == Tool::Terrain && ui.terrain.erode_busy.is_some() {
            ui.terrain.erode_cancel = true;
        } else if ui.tool == Tool::Terrain && ui.terrain.level_pick {
            ui.terrain.level_pick = false;
        } else if ui.tool == Tool::Terrain && ui.terrain.ramp_a.is_some() {
            ui.terrain.ramp_a = None;
        } else if ui.tool == Tool::Terrain && ui.terrain.brush == crate::sculpt::Brush::Trail && !ui.terrain.path_pts.is_empty() {
            ui.terrain.path_clear = true;
        } else if !matches!(ui.tool, Tool::Select) {
            if ui.tool == Tool::Faces {
                crate::faces::leave_res(&mut face_sel, &mut face_view, &mut face_ui);
            }
            ui.tool = Tool::Select;
        } else if finder.active() {
            actions.push(Action::Where { ids: None, model: None, class: None, step: None, select_all: false, clear: true, exact: false, tag: None, site: None, layer: None, expr: None });
        } else if has_sel {
            actions.push(Action::Select { ids: None, add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: true });
        } else if ui.tg.open.is_some() {
            ui.tg.open = None;
        }
        return;
    }
    // the large catalogue covers the view: neither the tool in hand nor the map's keys are behind it
    if ui.browser.big && ui.extra.ctx.is_none() {
        // the keys that do not touch the map behind it still work
        for code in keys.get_just_pressed() {
            if let Some(cmds::Press::Cmd(c)) = cmds::resolve(&kc, &cmds::Key { code: *code, ctrl, shift, alt }) {
                ui.extra.cmds.push(c);
            }
        }
        return;
    }
    if ui.extra.ctx.is_some() || ui.popup_open {
        return;
    }
    if jp(KeyCode::Tab) && !ctrl {
        cycle_pick(&mut ui, &mut actions, if shift { -1 } else { 1 });
        return;
    }
    if ui.overlay.pick.is_some() {
        if jp(KeyCode::ArrowDown) || jp(KeyCode::ArrowUp) {
            cycle_pick(&mut ui, &mut actions, if jp(KeyCode::ArrowUp) { -1 } else { 1 });
            return;
        }
        if jp(KeyCode::Enter) || jp(KeyCode::NumpadEnter) {
            ui.overlay.pick = None;
            return;
        }
    }
    if jp(KeyCode::F12) {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        if std::fs::create_dir_all(&cli.shots_dir).is_ok() {
            actions.push(Action::Shot { path: cli.shots_dir.join(format!("wfedit_{stamp}.png")), pos: None, ang: None, width: None, height: None, even: false });
        }
    }
    // a carried thing takes R to turn (handles), with any modifier
    if kc.held.iter().any(|k| jp(*k)) {
        return;
    }
    if !ctrl && !alt {
        if let Some(code) = kc.kept.iter().copied().find(|k| jp(*k)) {
            keep_key(&mut ui, code, shift, &view);
            return;
        }
    }
    for code in keys.get_just_pressed() {
        match cmds::resolve(&kc, &cmds::Key { code: *code, ctrl, shift, alt }) {
            Some(cmds::Press::Cmd(c)) => ui.extra.cmds.push(c),
            // in a work mode the numbers take its tools, in the order of its strip; the same number is another
            // tool in another mode
            Some(cmds::Press::ModeTool(i)) => {
                if let Some(d) = crate::modes::tools(view.mode, ui.simple && !ui.mode_more).get(i) {
                    ui.extra.cmds.push(d.cmd);
                    ui.tg.mode_req = d.mode;
                }
                return;
            }
            _ => {}
        }
    }
}

/// Keys without Ctrl and Alt that the tool in hand keeps for itself; [`keep_key`] does what they do. The key
/// caps on buttons leave them out, so a cap never promises a key the tool would take.
fn kept_keys(u: &UiState) -> Vec<KeyCode> {
    let mut v = Vec::new();
    if matches!(u.tool, Tool::Place(_) | Tool::Thing | Tool::Prefab(_)) {
        v.extend([KeyCode::KeyZ, KeyCode::KeyX, KeyCode::KeyR]);
    }
    // the build tool turns its roof ridge with R, the terrain stamp turns with it too
    if u.tool == Tool::Build || (u.tool == Tool::Terrain && u.terrain.brush == crate::sculpt::Brush::Stamp) {
        v.push(KeyCode::KeyR);
    }
    if u.tool == Tool::Build && u.build_delete {
        v.push(KeyCode::Delete);
    }
    // the build strip takes 1-9 while it is open
    if kitbar::takes_digits() {
        v.extend(cmds::DIGITS);
    }
    // the path being drawn takes Enter (lay it) and Backspace (take the last point back)
    if u.tool == Tool::Terrain && u.terrain.brush == crate::sculpt::Brush::Trail && !u.terrain.path_pts.is_empty() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Backspace]);
    }
    // the outline being clicked takes Enter (close it), Backspace and Delete (take the last point back, never the
    // block or the thing picked before)
    if u.tool == Tool::ShapeCut && !u.shape.points.is_empty() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Backspace, KeyCode::Delete]);
    }
    // a sketch put down: Enter cuts it; Delete and Backspace take the point under the mouse, never the block
    if u.tool == Tool::ShapeCut && u.shape.placed() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Backspace, KeyCode::Delete]);
    }
    // an opening waiting on the wall: Enter cuts it
    if u.tool == Tool::Cutout && u.cut.busy() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter]);
    }
    if u.tool == Tool::Block && u.outline.busy() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Backspace]);
    }
    // a corner of a standing outline block is taken away with Delete as well, not the block
    if u.tool == Tool::Block && u.outline.edit.is_some() {
        v.push(KeyCode::Delete);
    }
    // a cut line drawn: Enter cuts and keeps both halves
    if u.tool == Tool::Clip && u.cutl.stage() == 2 {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter]);
    }
    // drawing build areas: Delete takes the chosen area, not what is selected on the map
    if matches!(u.area_tool, Some(Some(_))) {
        v.push(KeyCode::Delete);
    }
    if rope::placing(u) && !u.rope.pts.is_empty() {
        v.extend([KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Backspace]);
    }
    v
}

/// A short line over the view, as the commands show theirs.
pub fn toast(world: &mut World, msg: &str) {
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        u.toast = Some((msg.to_string(), std::time::Instant::now()));
    }
}

/// A key the tool in hand keeps. The build tool and the build strip read theirs themselves.
fn keep_key(u: &mut UiState, code: KeyCode, shift: bool, view: &ViewState) {
    let place = matches!(u.tool, Tool::Place(_) | Tool::Thing | Tool::Prefab(_));
    let trail = u.tool == Tool::Terrain && u.terrain.brush == crate::sculpt::Brush::Trail;
    match code {
        KeyCode::KeyZ if place => u.place_yaw = (u.place_yaw - view.place_turn_step()).rem_euclid(360.0),
        KeyCode::KeyX if place => u.place_yaw = (u.place_yaw + view.place_turn_step()).rem_euclid(360.0),
        KeyCode::KeyR if place => u.place_yaw = (u.place_yaw + if shift { 45.0 } else { 90.0 }).rem_euclid(360.0),
        // R turns the stamp in hand instead of opening the ruler
        KeyCode::KeyR if u.tool == Tool::Terrain && u.terrain.brush == crate::sculpt::Brush::Stamp => {
            u.terrain.stamp_yaw = (u.terrain.stamp_yaw + if shift { -45.0 } else { 45.0 }).rem_euclid(360.0);
        }
        KeyCode::Enter | KeyCode::NumpadEnter if trail => u.terrain.path_apply = true,
        KeyCode::Backspace if trail => u.terrain.path_pop = true,
        KeyCode::Enter | KeyCode::NumpadEnter if u.tool == Tool::ShapeCut => u.shape.enter = true,
        KeyCode::Enter | KeyCode::NumpadEnter if u.tool == Tool::Cutout => u.cut.enter = true,
        KeyCode::Backspace if u.tool == Tool::ShapeCut => u.shape.pop = true,
        KeyCode::Delete if u.tool == Tool::ShapeCut && (u.shape.placed() || !u.shape.points.is_empty()) => u.shape.pop = true,
        KeyCode::Enter | KeyCode::NumpadEnter if rope::placing(u) => u.rope.enter = true,
        KeyCode::Backspace if rope::placing(u) => u.rope.pop = true,
        KeyCode::Delete if matches!(u.area_tool, Some(Some(_))) => u.area_delete = true,
        KeyCode::Enter | KeyCode::NumpadEnter if u.tool == Tool::Clip => u.cutl.enter = true,
        KeyCode::Enter | KeyCode::NumpadEnter if u.tool == Tool::Block => u.outline.enter = true,
        KeyCode::Backspace | KeyCode::Delete if u.tool == Tool::Block => u.outline.back = true,
        _ => {}
    }
}

/// The state the key handler reads, for [`cmds::resolve`].
pub(crate) fn key_ctx(u: &UiState, view: &ViewState, set: &Settings) -> cmds::KeyCtx {
    let mode = view.mode;
    let mode_tools = if mode == crate::modes::Mode::All { 0 } else { crate::modes::tools(mode, u.simple && !u.mode_more).len() };
    let covered = u.browser.big && u.extra.ctx.is_none();
    let held = if u.hd.drag.is_some() { vec![KeyCode::KeyR] } else { Vec::new() };
    cmds::KeyCtx {
        binds: cmds::binds_for(set),
        mode,
        mode_tools,
        kept: kept_keys(u),
        held,
        typing: u.typing,
        busy: u.flying || u.drag.is_some(),
        covered,
    }
}

/// Layer switches: the «Слои» menu and its pinned window.
fn layers_list(ui: &mut egui::Ui, view: &ViewState, ents: &Ents, actions: &mut Actions) {
    let mut counts: HashMap<Layer, usize> = HashMap::new();
    for l in ents.layer.values() {
        *counts.entry(*l).or_default() += 1;
    }
    for l in Layer::ALL {
        let mut on = !view.layers_off.contains(&l);
        let n = counts.get(&l).copied().unwrap_or(0);
        let text = if l.is_entity_layer() { format!("{} ({n})", l.label()) } else { l.label().to_string() };
        let r = ui.checkbox(&mut on, text);
        theme::mark(ui.ctx(), format!("layer:{}", l.code()), r.rect);
        if r.changed() {
            let code = vec![l.code().to_string()];
            actions.push(Action::Layers { show: on.then(|| code.clone()), hide: (!on).then_some(code), only: None, only_mine: None });
        }
    }
    let groups = crate::visgroups::rows();
    if !groups.is_empty() {
        ui.separator();
        ui.label(theme::faint("Группы из Hammer"));
        egui::ScrollArea::vertical().id_salt("visgroups").max_height(180.0).show(ui, |ui| {
            for g in &groups {
                let mut on = g.on;
                let r = ui
                    .horizontal(|ui| {
                        ui.add_space(g.depth as f32 * 14.0);
                        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, egui::Color32::from_rgb(g.color[0], g.color[1], g.color[2]));
                        ui.checkbox(&mut on, format!("{} ({})", g.name, g.count))
                    })
                    .inner;
                theme::mark(ui.ctx(), format!("visgroup:{}", g.id), r.rect);
                if r.changed() {
                    let op = if on { "show" } else { "hide" };
                    actions.push(Action::Visgroups(crate::visgroups::VisReq { op: op.into(), ids: Some(vec![g.id]) }));
                }
            }
        });
    }
    ui.separator();
    let mut mine = view.only_mine;
    if ui.checkbox(&mut mine, format!("Только мои правки ({})", ents.mine.len())).changed() {
        actions.push(Action::Layers { show: None, hide: None, only: None, only_mine: Some(mine) });
    }
    if ui.button("Показать все слои").on_hover_text(cmds::fill("Выключенные слои видны и на плашке внизу вида; скрытое слоем не выбрать ни нажатием {mouse:left}, ни рамкой")).clicked() {
        actions.push(Action::Layers { show: Some(Layer::ALL.iter().map(|l| l.code().to_string()).collect()), hide: None, only: None, only_mine: Some(false) });
        if !groups.is_empty() {
            actions.push(Action::Visgroups(crate::visgroups::VisReq { op: "all".into(), ids: None }));
        }
    }
}

/// Whether the pointer is on the interface rather than the 3D view, for this frame's cursor.
///
/// The interface is laid out after the 3D view has taken the frame's clicks, so its own idea of what is
/// under the pointer is a frame old: a press made the frame the pointer arrived on a button or a list
/// went to the world. Here the current position is checked against the areas egui laid out last frame.
/// An open popup or context menu also keeps the press off the world: that click only closes it.
fn fresh_over_ui(world: &mut World) {
    let pos = world.resource::<crate::input::Pointer>().pos;
    // the large catalogue covers the whole view: nothing under it reaches the world
    let (zoom, view, menu) = {
        let u = world.resource::<UiState>();
        (u.zoom.max(0.1), u.view_rect, u.extra.ctx.is_some() || u.browser.big)
    };
    let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
    let Some(mut c) = q.iter_mut(world).next() else { return };
    let ctx = c.get_mut().clone();
    let over = match pos {
        None => false,
        Some(p) => {
            let e = egui::pos2(p.x / zoom, p.y / zoom);
            menu || ctx.egui_is_using_pointer()
                || egui::Popup::is_any_open(&ctx)
                || view.is_some_and(|r| !r.contains(egui::pos2(p.x, p.y)))
                || ctx.layer_id_at(e).is_some_and(|l| l.order != egui::Order::Background)
        }
    };
    let b = world.resource::<ButtonInput<MouseButton>>();
    let (pressed, down) = (b.get_just_pressed().next().is_some(), b.get_pressed().next().is_some());
    if pressed {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(PRESS_IN_WORLD), !over));
    } else if !down {
        ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(PRESS_IN_WORLD)));
    }
    let world_drag = down && ctx.data(|d| d.get_temp::<bool>(egui::Id::new(PRESS_IN_WORLD))).unwrap_or(false);
    let over = over && (menu || egui::Popup::is_any_open(&ctx) || !world_drag) || !crate::license::ok();
    world.resource_mut::<UiState>().over_ui = over;
}

const PRESS_IN_WORLD: &str = "wf_press_in_world";

/// A button held since a press over the world: the drag stays the world's when it passes over a panel, a faded
/// one included, and the panel does not take its release.
fn held_from_world(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.pointer.any_down()) && ctx.data(|d| d.get_temp::<bool>(egui::Id::new(PRESS_IN_WORLD))).unwrap_or(false)
}

fn cursor_ray(world: &mut World) -> Option<(Vec2, Ray3d)> {
    let pos = world.resource::<crate::input::Pointer>().pos?;
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
    let (cam, gt) = q.single(world).ok()?;
    let ray = cam.viewport_to_world(gt, pos).ok()?;
    Some((pos, ray))
}

fn set_ghost(world: &mut World, want: Option<&str>) {
    let have = world.resource::<UiState>().ghost.clone();
    match (have, want) {
        (Some((_, h)), Some(w)) if h == w => {}
        (have, want) => {
            if let Some((e, _)) = have {
                if let Ok(em) = world.get_entity_mut(e) {
                    em.despawn();
                }
            }
            let g = want.map(|w| {
                let e = editor::spawn_model(world, w, 0, Transform::IDENTITY, None);
                world.entity_mut(e).insert((Ghost, Visibility::Hidden));
                (e, w.to_string())
            });
            world.resource_mut::<UiState>().ghost = g;
        }
    }
}

fn select_one(id: Option<u64>, toggle: bool) -> Action {
    match id {
        Some(id) => Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle, clear: false, min: None, max: None, exact: false },
        None => Action::Select { ids: None, add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: true },
    }
}

/// What the cursor ray last met and under which state: a still cursor over an unchanged scene casts a few
/// times a second instead of every frame. Models that finish loading change the scene without a revision,
/// hence the age limit.
#[derive(Default)]
struct HoverMemo {
    key: Option<HoverKey>,
    at: Option<std::time::Instant>,
    hit: Option<(Vec3, Vec3)>,
    hover: Vec<u64>,
}

#[derive(PartialEq)]
struct HoverKey {
    at: [u32; 2],
    ray: [u32; 6],
    revs: [u64; 3],
    /// The world index published in the background replaces the Arc, not the revision.
    bvh: usize,
    view: [usize; 3],
    only_mine: bool,
    brush_tool: bool,
    /// «Под модель» picks past the work mode, so its list is not another tool's.
    any_mode: bool,
}

/// Source corners of a block whose base runs from `a` to `b` (Bevy points on the ground): each side on the
/// nearest grid line, so a drag from one line to the next is one cell and not three; a side that would
/// close the base goes outward instead. The bottom at the lower of the two ground heights. None for a base
/// under one cell.
pub fn block_corners(a: Vec3, b: Vec3, grid: f32, height: f32) -> Option<([f64; 3], [f64; 3])> {
    let (sa, sb) = (to_source(a), to_source(b));
    let g = grid.max(1.0) as f64;
    let side = |k: usize| {
        let (m, n) = ((sa[k].min(sb[k]) as f64) / g, (sa[k].max(sb[k]) as f64) / g);
        if n.round() > m.round() { (m.round() * g, n.round() * g) } else { (m.floor() * g, n.ceil() * g) }
    };
    let ((x0, x1), (y0, y1)) = (side(0), side(1));
    if x1 - x0 < g || y1 - y0 < g {
        return None;
    }
    // whole units keep the planes integer, as vbsp likes them; the block sits a little into the ground
    let z = (sa[2].min(sb[2]) as f64).floor();
    Some(([x0, y0, z], [x1, y1, z + height.max(1.0).round() as f64]))
}

/// How near a side of a new block must come to a neighbour's face to lie on it, Source units.
fn stick_reach(grid: f32) -> f64 {
    (grid as f64 * 0.5).clamp(4.0, 32.0)
}

/// A block's bottom read from f32 ray maths a hair under a whole unit (15.99998 on a top or ground at 16)
/// stands on that unit, not one below it.
const HEIGHT_SNAP: f64 = 1e-3;

/// The block of a drag from `a` to `b` with its sides laid on the faces of neighbouring brushes where
/// they come within reach, so a beginner's block meets a wall flush instead of a grid step off. The
/// rest goes to the grid as [`block_corners`]. Returns the box and which of −x, +x, −y, +y stuck.
fn block_box(world: &World, a: Vec3, b: Vec3, grid: f32, height: f32) -> Option<(([f64; 3], [f64; 3]), [bool; 4])> {
    let (mut lo, mut hi) = block_corners(a, b, grid, height)?;
    let (sa, sb) = (to_source(a), to_source(b));
    let raw_lo = [sa[0].min(sb[0]) as f64, sa[1].min(sb[1]) as f64];
    let raw_hi = [sa[0].max(sb[0]) as f64, sa[1].max(sb[1]) as f64];
    let Some(brushes) = world.get_resource::<crate::brushes::Brushes>() else { return Some(((lo, hi), [false; 4])) };
    let ctrl = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight));
    let mut stuck = [false; 4];
    if crate::stick::on(world, ctrl) {
        let reach = crate::stick::reach_in(world, b).unwrap_or_else(|| stick_reach(grid));
        let planes = crate::stick::around(brushes, lo, hi, &Default::default());
        let mut caught = Vec::new();
        // each side on its own, measured from where the pointer put it rather than from the grid line
        for k in 0..2 {
            for side in 0..2 {
                let (mut l, mut h) = (lo, hi);
                if side == 0 {
                    l[k] = raw_lo[k];
                } else {
                    h[k] = raw_hi[k];
                }
                let mut sides = [[false; 2]; 3];
                sides[k][side] = true;
                if let Some(c) = crate::stick::snap(&planes, l, h, sides, reach, None).1.first() {
                    if side == 0 {
                        lo[k] = c.at;
                    } else {
                        hi[k] = c.at;
                    }
                    stuck[k * 2 + side] = true;
                    caught.push(*c);
                }
            }
        }
        crate::stick::show(caught, lo, hi);
    }
    for k in 0..2 {
        if hi[k] - lo[k] < 1.0 {
            return None;
        }
    }
    let none = std::collections::HashSet::new();
    // started on top of a brush (a floor, the tops of walls): the block stands on that brush, and bridges
    // what is lower under the rest of it, as a roof over a room does
    let start = [sa[0] as f64, sa[1] as f64, sa[2] as f64];
    // (the top itself: a start on a brush's side meets nothing just under it, or meets it at once)
    if let Some((on, t0)) = brushes.ray([start[0], start[1], start[2] + 2.0], [0.0, 0.0, -1.0], &none, false).filter(|h| (1.0..=3.0).contains(&h.1)) {
        // on a sloped top (a chimney on a roof) the bottom goes to where that top is lowest under the block,
        // so no gap shows on the downhill side; what is under the block beyond that brush does not count
        let top = brushes.info.get(&on).map_or(start[2], |i| i.geo.hi[2]) + 2.0;
        // a roof's edge inside the footprint is where it is lowest, and fixed steps step over it: the
        // samples take the edges too, a hair inside the roof
        let marks = |k: usize| {
            let mut v: Vec<f64> = (0..=4).map(|i| lo[k] + (hi[k] - lo[k]) * i as f64 / 4.0).collect();
            if let Some(i) = brushes.info.get(&on) {
                for e in [i.geo.lo[k] + 0.05, i.geo.hi[k] - 0.05] {
                    if e > lo[k] && e < hi[k] {
                        v.push(e);
                    }
                }
            }
            v
        };
        // the start comes from f32 view maths (15.99998 on a top at 16): the height of the top itself is
        // the brush's own, met by the f64 ray from just above it
        let mut z = start[2] + 2.0 - t0;
        for x in marks(0) {
            for y in marks(1) {
                if let Some((id, t)) = brushes.ray([x, y, top], [0.0, 0.0, -1.0], &none, false) {
                    if id == on {
                        z = z.min(top - t);
                    }
                }
            }
        }
        let h = hi[2] - lo[2];
        lo[2] = (z + HEIGHT_SNAP).floor();
        hi[2] = lo[2] + h;
        return Some(((lo, hi), stuck));
    }
    // started on the ground: the two picked points say nothing of the ground under the other corners, so
    // on a slope the bottom goes down to the lowest ground under the footprint
    let from = sa[2].max(sb[2]) as f64 + 64.0;
    let step = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 16.0).max(16.0);
    let (nx, ny) = (((hi[0] - lo[0]) / step).ceil() as usize, ((hi[1] - lo[1]) / step).ceil() as usize);
    let mut floor: Option<f64> = None;
    for i in 0..=nx {
        for j in 0..=ny {
            let x = lo[0] + (hi[0] - lo[0]) * i as f64 / nx.max(1) as f64;
            let y = lo[1] + (hi[1] - lo[1]) * j as f64 / ny.max(1) as f64;
            if let Some(z) = brushes.ground_z(x, y, from, 128.0, &none) {
                floor = Some(floor.map_or(z, |f: f64| f.min(z)));
            }
        }
    }
    if let Some(f) = floor {
        let h = hi[2] - lo[2];
        lo[2] = (f + HEIGHT_SNAP).floor();
        hi[2] = lo[2] + h;
    }
    Some(((lo, hi), stuck))
}

/// The camera's tilt below the horizon that «Блок» needs, degrees. From flatter a wall hides where the next
/// one starts and the far corner of a drag runs off towards the horizon.
const BLOCK_MIN_PITCH: f32 = 30.0;
const BLOCK_PITCH: f32 = 55.0;

/// A wedge rises the way the drag went, along the axis it went further.
fn shape_along(shape: &'static str, a: Vec3, b: Vec3) -> &'static str {
    if shape != "wedge" {
        return shape;
    }
    let (sa, sb) = (to_source(a), to_source(b));
    let (dx, dy) = (sb[0] - sa[0], sb[1] - sa[1]);
    match (dx.abs() > dy.abs(), dx > 0.0, dy >= 0.0) {
        (true, true, _) => "wedge+x",
        (true, false, _) => "wedge-x",
        (false, _, true) => "wedge",
        (false, _, false) => "wedge-y",
    }
}

/// Where a block drag starts, and whether on a brush. On a brush's top it starts there; a press on a
/// brush's side goes through it to the level that brush stands on, as a wall in front hides the floor
/// behind it where the next wall begins.
fn block_start(world: &World, ray: Option<Ray3d>, hit: Option<(Vec3, Vec3)>) -> (Option<Vec3>, bool) {
    let Some((p, n)) = hit else { return (None, false) };
    let (Some(r), Some(b)) = (ray, world.get_resource::<crate::brushes::Brushes>()) else { return (Some(p), false) };
    let (o, d) = (to_source(r.origin), to_source(*r.direction));
    let o = [o[0] as f64, o[1] as f64, o[2] as f64];
    let d = [d[0] as f64, d[1] as f64, d[2] as f64];
    let Some((id, t)) = b.ray(o, d, &HashSet::new(), false) else { return (Some(p), false) };
    // the pointer met that brush and not something before it (ground, a thing)
    if ((t as f32) - r.origin.distance(p)).abs() > 2.0 {
        return (Some(p), false);
    }
    if n.y.abs() >= 0.3 {
        return (Some(p), true);
    }
    let Some((base, top)) = b.info.get(&id).map(|i| (i.geo.lo[2] as f32, i.geo.hi[2] as f32)) else { return (Some(p), true) };
    // the side of something low, a floor's edge: the pointer is on the ground by it, not behind it
    if top - base < 32.0 {
        return (Some(p), false);
    }
    let dy = r.direction.y;
    let s = (base - r.origin.y) / dy;
    if dy < -1e-3 && s > 0.0 {
        (Some(r.origin + *r.direction * s), true)
    } else {
        (Some(p), true)
    }
}

/// Panels at the bottom of the view a toast must not cover: the keys, the light switch with its offers, the
/// lesson cards, the starter tiles and the open tool column with its step strip.
const TOAST_AVOIDS: [(&str, egui::Order); 8] = [
    ("tool_group_row", egui::Order::Middle),
    ("step_strip", egui::Order::Middle),
    ("lesson_card", egui::Order::Tooltip),
    ("keys_now", egui::Order::Middle),
    ("daylight", egui::Order::Middle),
    ("starter_tiles", egui::Order::Middle),
    ("lesson_offer", egui::Order::Foreground),
    ("lesson_end", egui::Order::Foreground),
];

/// Inner margin of the toast's frame, and the width it keeps at least while the view allows: a message wrapped
/// narrower than this breaks inside words.
const TOAST_MARGIN: egui::Vec2 = egui::vec2(14.0, 8.0);
const TOAST_MIN_W: f32 = 300.0;
const TOAST_ROWS: usize = 3;

/// The toast's text laid out before it is placed, so its place is found for the size it will have: whole words
/// only, a short message on one line, a long one about a third of its length wide, at most three lines (the
/// status line keeps the whole of it).
fn toast_galley(ctx: &egui::Context, text: &str, view: egui::Rect, color: egui::Color32) -> std::sync::Arc<egui::Galley> {
    let font = egui::FontId::proportional(14.0);
    let painter = ctx.layer_painter(egui::LayerId::background());
    let natural = painter.layout_no_wrap(text.to_string(), font.clone(), color).size().x;
    let most = (view.width() - 2.0 * TOAST_MARGIN.x - 32.0).clamp(160.0, 560.0);
    let w = natural.min((natural / TOAST_ROWS as f32 + 24.0).max(TOAST_MIN_W)).min(most);
    let mut job = egui::text::LayoutJob::simple(text.to_string(), font, color, w);
    job.wrap.max_rows = TOAST_ROWS;
    job.wrap.break_anywhere = false;
    painter.layout_job(job)
}

/// Where the toast of `size` stands, as its bottom centre: near the bottom of the view, raised above every such
/// panel it would lie over (sizes from the frame before), clear of the pointer, where the action goes on. When
/// the panels stand so tall that no gap is left under them in the middle, it moves sideways to the nearest place
/// that is free from top to bottom.
fn toast_at(ctx: &egui::Context, view: egui::Rect, size: egui::Vec2) -> egui::Pos2 {
    let mut panels: Vec<egui::Rect> = TOAST_AVOIDS
        .iter()
        .filter_map(|(id, order)| {
            let id = egui::Id::new(*id);
            ctx.memory(|m| (m.areas().visible_last_frame(&egui::LayerId::new(*order, id)), m.area_rect(id))).0.then(|| ctx.memory(|m| m.area_rect(id))).flatten()
        })
        .collect();
    if let Some(p) = ctx.pointer_latest_pos().filter(|p| view.contains(*p)) {
        panels.push(egui::Rect::from_center_size(p, egui::vec2(48.0, 48.0)));
    }
    let lowest = view.bottom() - 18.0;
    let highest = view.top() + size.y + 8.0;
    // the bottom under which it lies clear at `x`, raised past each panel in its way; None when it runs out of view
    let fit = |x: f32| {
        if lowest < highest {
            return None;
        }
        let mut bottom = lowest;
        loop {
            let me = egui::Rect::from_center_size(egui::pos2(x, bottom - size.y / 2.0), size).expand(4.0);
            let Some(top) = panels.iter().filter(|p| p.intersects(me)).map(|p| p.top()).reduce(f32::min) else { return Some(bottom) };
            bottom = top - 8.0;
            if bottom < highest {
                return None;
            }
        }
    };
    // the middle first, then places to either side in steps of a quarter of its width, nearest first
    let (lo, hi) = (view.left() + size.x / 2.0 + 8.0, view.right() - size.x / 2.0 - 8.0);
    let mid = view.center().x;
    let step = (size.x / 4.0).max(16.0);
    let steps = if hi > lo { ((hi - lo) / step).ceil() as i32 } else { 0 };
    (0..=steps)
        .flat_map(|k| [mid + k as f32 * step, mid - k as f32 * step])
        .map(|x| x.clamp(lo.min(mid), hi.max(mid)))
        .find_map(|x| fit(x).map(|b| egui::pos2(x, b)))
        .unwrap_or_else(|| {
            // a view this crowded (a large interface with a tool column open) has no free place: the toast goes to
            // the foot of the side panel, which it covers for a few seconds and lets clicks through
            let work = crate::ui::theme::work_rect();
            if work.right() - view.right() >= size.x + 16.0 {
                egui::pos2((view.right() + work.right()) / 2.0, work.bottom() - 10.0)
            } else {
                egui::pos2(mid, highest)
            }
        })
}

/// The panel's choices for a pipe or a dome, and what is wrong with the one being drawn.
#[derive(Clone, Debug)]
pub struct RoundUi {
    pub sides: u32,
    pub pipe_wall: f32,
    pub dome_wall: f32,
    pub arc: u32,
    pub rings: u32,
    /// A dome as high as half its width; Alt and the mouse give it a height of its own.
    pub dome_tall: bool,
    pub why: Option<String>,
    /// A release refused for that reason, and when: said by the pointer for a few seconds.
    pub refused: Option<(String, std::time::Instant)>,
    /// The recipe last checked, so a drag does not rebuild the pieces every frame.
    checked: Option<(String, Option<String>)>,
}

impl Default for RoundUi {
    fn default() -> Self {
        RoundUi { sides: crate::roundblock::DEFAULT_SIDES, pipe_wall: 16.0, dome_wall: 0.0, arc: 360, rings: crate::roundblock::DEFAULT_RINGS, dome_tall: true, why: None, refused: None, checked: None }
    }
}

impl RoundUi {
    /// The pipe or dome a drag over `lo`..`hi` makes with these numbers.
    pub fn recipe(&self, shape: &str, lo: [f64; 3], hi: [f64; 3], height: f32) -> Option<crate::roundblock::Round> {
        use crate::roundblock::{Kind, Round};
        let kind = Kind::of(shape)?;
        let wall = if kind == Kind::Pipe { self.pipe_wall } else { self.dome_wall } as f64;
        let mut r = Round::new(kind, lo, hi, height.round() as f64, self.sides, self.rings, wall.round(), self.arc);
        if kind == Kind::Dome && self.dome_tall {
            r.h = r.r[0].round();
        }
        Some(r)
    }

    /// Why `r` cannot be made, worked out once per recipe.
    fn check(&mut self, r: &crate::roundblock::Round) -> Option<String> {
        let key = crate::roundblock::format(r);
        if self.checked.as_ref().map(|c| &c.0) != Some(&key) {
            let mut id = 0;
            let why = r.solids("X", || {
                id += 1;
                id
            }).err();
            self.checked = Some((key, why));
        }
        self.checked.as_ref().and_then(|c| c.1.clone())
    }
}

/// Tips a flat camera down to [`BLOCK_PITCH`] around the point it looks at. True when it did.
fn tilt_for_block(world: &mut World) -> bool {
    if world.resource::<crate::CamCtl>().pitch < -BLOCK_MIN_PITCH.to_radians() {
        return false;
    }
    let mut q = world.query_filtered::<&Transform, With<crate::MainCam>>();
    let Ok(tf) = q.single(world).cloned() else { return false };
    let (pos, fwd) = (tf.translation, *tf.forward());
    let dist = editor::cast(world, pos, fwd, &HashSet::new(), false).map(|h| h.t).unwrap_or(800.0).clamp(256.0, 3000.0);
    let target = pos + fwd * dist;
    let mut ctl = *world.resource::<crate::CamCtl>();
    ctl.pitch = -BLOCK_PITCH.to_radians();
    ctl.vel = Vec3::ZERO;
    let rot = Quat::from_euler(EulerRot::YXZ, ctl.yaw, ctl.pitch, 0.0);
    let back = rot * Vec3::Z;
    *world.resource_mut::<crate::CamCtl>() = ctl;
    let mut q = world.query_filtered::<&mut Transform, With<crate::MainCam>>();
    if let Ok(mut t) = q.single_mut(world) {
        t.rotation = rot;
        t.translation = target + back * dist;
    }
    true
}

/// A press in the view while a number is typed: the number is written for its own thing first, before the
/// handles, the tools and the picking see the press.
fn typed_before_press(world: &mut World) {
    let over_ui = world.resource::<UiState>().over_ui;
    let b = world.resource::<ButtonInput<MouseButton>>();
    if !over_ui && b.get_just_pressed().next().is_some() && typing::active() {
        typing::flush(world);
    }
}

fn viewport_input(world: &mut World, mut memo: Local<HoverMemo>) {
    if !world.contains_resource::<editor::Editor>() || !world.resource::<Loaded>().done {
        return;
    }
    frame::top(world);
    keypanel::update(world);
    let tool = world.resource::<UiState>().tool.clone();
    if crate::collab::client::viewer(world) && !matches!(tool, Tool::Select | Tool::Measure | Tool::Figure) {
        modebar::put_down_edits(world);
        crate::collab::client::viewer_refusal(world);
        return;
    }
    let place_model = match &tool {
        Tool::Place(m) => Some(m.clone()),
        _ => None,
    };
    set_ghost(world, place_model.as_deref());
    let ray = cursor_ray(world);
    let over_ui = world.resource::<UiState>().over_ui;
    let typing = world.resource::<UiState>().typing;
    let buttons = world.resource::<ButtonInput<MouseButton>>().clone();
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    world.resource_mut::<UiState>().cursor = ray.map(|r| r.0);
    // a click in the view would pick or move things while they fall
    if world.resource::<crate::drop::Dropping>().active() {
        if buttons.just_pressed(MouseButton::Left) && !over_ui {
            crate::ui::modebar::say(world, crate::drop::WAIT.into(), None);
        }
        return;
    }
    let gizmo_busy = world.resource::<UiState>().hd.busy();
    let want_hover = matches!(tool, Tool::Select | Tool::Move | Tool::Rotate | Tool::Vertex | Tool::ModelCut) && !gizmo_busy && !world.resource::<UiState>().grips.busy() && !buttons.pressed(MouseButton::Right);
    if tool != Tool::Block && world.resource::<UiState>().block_seen {
        world.resource_mut::<UiState>().block_seen = false;
    }
    let key = match (ray, over_ui) {
        (Some((p, r)), false) => {
            let v = world.resource::<ViewState>();
            let (o, d) = (r.origin, *r.direction);
            Some(HoverKey {
                at: [p.x.to_bits(), p.y.to_bits()],
                ray: [o.x.to_bits(), o.y.to_bits(), o.z.to_bits(), d.x.to_bits(), d.y.to_bits(), d.z.to_bits()],
                revs: [
                    world.resource::<editor::Editor>().revision,
                    world.get_resource::<crate::brushes::Brushes>().map_or(0, |b| b.rev),
                    world.get_resource::<crate::terrain::Terrain>().map_or(0, |t| t.rev),
                ],
                bvh: std::sync::Arc::as_ptr(&world.resource::<editor::Editor>().world_bvh) as usize,
                view: [v.hidden.len(), v.layers_off.len(), v.culled.len()],
                only_mine: v.only_mine,
                brush_tool: tool.is_brush(),
                any_mode: tool == Tool::ModelCut,
            })
        }
        _ => None,
    };
    let fresh = memo.at.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250));
    let (hit, hover) = if fresh && key.is_some() && key == memo.key {
        (memo.hit, if want_hover { memo.hover.clone() } else { Vec::new() })
    } else {
        // the ground under the cursor, for brushes, the ruler, figures and paste
        let hit = match (ray, over_ui) {
            (Some((_, r)), false) => {
                let with_ents = !tool.is_brush();
                // what is put down stands on models and blocks, not on the pick boxes of markers (a spawn's
                // hull is 72 high and would hold a barrel in the air)
                let skip: HashSet<u64> = if lift::Which::of(&tool).is_some() {
                    world.resource::<Ents>().pick.iter().filter(|(_, p)| p.model.is_none()).map(|(id, _)| *id).collect()
                } else {
                    HashSet::new()
                };
                editor::cast(world, r.origin, *r.direction, &skip, with_ents).map(|h| (r.origin + *r.direction * h.t, h.normal))
            }
            _ => None,
        };
        // what is under the cursor, for the hover label
        let hover = match ray {
            // «Под модель» is for doors and windows whatever the work mode lets the pointer pick
            Some((p, r)) if want_hover && !over_ui && tool == Tool::ModelCut => overlay::candidates_any(world, p, Some(r)).0,
            Some((p, r)) if want_hover && !over_ui => overlay::candidates(world, p, Some(r)),
            _ => Vec::new(),
        };
        // kept only with its hover list, or a tool that shows it would come back to an empty one
        memo.key = if want_hover { key } else { None };
        memo.hover = hover.clone();
        memo.hit = hit;
        memo.at = Some(std::time::Instant::now());
        (hit, hover)
    };
    world.resource_mut::<UiState>().hit = hit;
    let esc = keys.just_pressed(KeyCode::Escape);
    // placing ground by mouse was asked for last: it takes the click before any tool left armed
    if crate::groundadd::input(world, ray.map(|r| r.1), buttons.just_pressed(MouseButton::Left) && !over_ui, esc, over_ui) {
        world.resource_mut::<UiState>().overlay.hover = Vec::new();
        return;
    }
    if crate::water::viewport(world, ray.map(|r| r.1), over_ui, buttons.pressed(MouseButton::Left), buttons.just_pressed(MouseButton::Left)) {
        return;
    }
    if crate::shape::viewport(world, ray.map(|r| r.1), over_ui, buttons.pressed(MouseButton::Left), buttons.just_pressed(MouseButton::Left)) {
        return;
    }
    if crate::disp_new::viewport(world, ray.map(|r| r.1), over_ui, buttons.pressed(MouseButton::Left), buttons.just_pressed(MouseButton::Left)) {
        return;
    }
    let handle = gizmo_busy || world.resource::<UiState>().hd.hover.is_some();
    if crate::ui::mech::viewport(world, ray, over_ui, buttons.just_pressed(MouseButton::Left), esc) {
        return;
    }
    if crate::repeat::viewport(world, hit, over_ui, buttons.just_pressed(MouseButton::Left), esc) {
        return;
    }
    if rope::viewport(world, ray, over_ui, &buttons, esc) {
        return;
    }
    if matches!(tool, Tool::Select | Tool::Move | Tool::Rotate) && crate::zones::viewport(world, hit, over_ui, buttons.just_pressed(MouseButton::Left), handle) {
        return;
    }
    let pointer = ray.map(|r| r.0).filter(|_| !over_ui);
    let left = (buttons.just_pressed(MouseButton::Left) && !over_ui, buttons.pressed(MouseButton::Left), buttons.just_released(MouseButton::Left));
    if crate::cordon::input(world, pointer, hit.map(|h| h.0), left.0, left.1, left.2, esc) {
        // the label of what is under the cursor would cover the handles; theirs is drawn with them
        world.resource_mut::<UiState>().overlay.hover = Vec::new();
        return;
    }
    if crate::groundsize::input(world, pointer, ray.map(|r| r.0), left.0, left.1, left.2, esc) {
        world.resource_mut::<UiState>().overlay.hover = Vec::new();
        return;
    }
    world.resource_mut::<UiState>().overlay.hover = hover;
    let _ = (ctrl, typing);
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let map = world.resource::<crate::Loaded>().at;
    world.resource_mut::<UiState>().lift.follow_map(map);
    // «Блок» with Alt down keeps the ground point it started on while the mouse sets the height
    let hit = match lift::Which::of(&tool) {
        Some(w) => lift::frame(world, w, hit, over_ui),
        None => {
            lift::idle(&mut world.resource_mut::<UiState>());
            hit
        }
    };

    match &tool {
        Tool::Place(_) | Tool::Light => {
            let mut origin = hit.map(|h| h.0);
            if let Some(p) = origin.as_mut() {
                let view = world.resource::<ViewState>();
                if view.snap {
                    p.x = editor::snap_value(p.x, view.grid);
                    p.z = editor::snap_value(p.z, view.grid);
                }
            }
            let vary = world.resource::<Settings>().place_vary && place_model.is_some();
            let (jy, js) = if vary { world.resource::<UiState>().extra.jitter } else { (0.0, 1.0) };
            let mut yaw = (world.resource::<UiState>().place_yaw + jy).rem_euclid(360.0);
            let mut ghost_origin = None;
            // a click kept while the model loaded goes in the way it was made, Shift or not
            let held = shift || PLACE_WAIT.lock().ok().is_some_and(|w| w.as_ref().is_some_and(|(m, at, s)| *s && Some(m) == place_model.as_ref() && at.elapsed().as_secs_f32() < 2.0));
            let want_cut = world.resource::<Settings>().cut_for_models && !held;
            // only doors and windows cut their wall by themselves: a crate against a wall leaves it alone
            let opener = place_model.as_deref().is_some_and(|m| crate::modelcut::opens("", m));
            if let (Some(p), Some(m)) = (origin, &place_model) {
                let info = world.resource::<Lib>().models.get(m).map(|r| r.info.clone());
                if let Some(info) = info {
                    let mut o = Vec3::new(p.x, p.y + info.rest_lift - info.min.y * js, p.z);
                    // pointed at a wall, a model to get its opening goes into the wall, turned across it
                    let seat = hit.filter(|_| opener && want_cut && !kitbar::building()).and_then(|(hp, n)| crate::modelcut::seat(world, hp, n, info.min, info.max, js, yaw, crate::modelcut::is_door("", m)));
                    if let Some((so, sy)) = seat {
                        o = so;
                        yaw = sy;
                    }
                    // a kit piece lands flush against the pieces around it; Ctrl puts it down freely
                    let rot = scene::angles_to_quat(0.0, yaw, 0.0);
                    let (lo, hi) = crate::pick::transform_aabb(&Mat4::from_scale_rotation_translation(Vec3::splat(js), rot, o), info.min, info.max);
                    let kit = (!ctrl && kitbar::building()).then(|| crate::kit::step_of(lo, hi)).flatten().map(|g| crate::kit::snap(lo, hi, g, &crate::kit::around(world, lo, hi, &Default::default())));
                    if let Some(h) = &kit {
                        o += h.by;
                        crate::stick::clear();
                    } else if seat.is_some() {
                        crate::stick::clear();
                    } else {
                        let free = hit.map_or(Vec3::ZERO, |h| Vec3::new(h.0.x - p.x, 0.0, h.0.z - p.z));
                        let side = crate::stick::ground_axes(world, ctrl, lo + free, hi + free, free, o);
                        o += side;
                        // it rests on whatever is under the place it was pulled to
                        if info.rest_lift > 0.0 {
                            o.y += crate::ground::flat_rest(world, lo + side, hi + side, p.y, &HashSet::new()) - p.y;
                        }
                    }
                    crate::kit::set_last(kit);
                    ghost_origin = Some(o);
                    let tf = Transform::from_translation(o).with_rotation(rot).with_scale(Vec3::splat(js));
                    let g = if opener { crate::modelcut::ghost(world, m, &tf, info.min, info.max, want_cut) } else { None };
                    world.resource_mut::<UiState>().model_cut = g;
                    if let Some((g, _)) = world.resource::<UiState>().ghost.clone() {
                        world.entity_mut(g).insert((Transform::from_translation(o).with_rotation(scene::angles_to_quat(0.0, yaw, 0.0)).with_scale(Vec3::splat(js)), Visibility::Inherited));
                    }
                }
            } else if let (Some(p), Some((hp, n))) = (origin, hit) {
                crate::stick::clear();
                // grid snap on a wall could move the lamp into it: a wall click keeps the surface point
                let at = if n.y.abs() < 0.7 { hp } else { p };
                let up = editor::cast(world, at + n * 1.0, Vec3::Y, &HashSet::new(), false).map(|h| h.t);
                let o = world.resource::<UiState>().lamp.fit(at, n, up);
                ghost_origin = Some(o);
            }
            if ghost_origin.is_none() {
                if let Some((g, _)) = world.resource::<UiState>().ghost.clone() {
                    world.entity_mut(g).insert(Visibility::Hidden);
                }
            }
            if ghost_origin.is_none() || place_model.is_none() {
                world.resource_mut::<UiState>().model_cut = None;
            }
            let cut_now = opener && want_cut;
            world.resource_mut::<UiState>().ghost_origin = ghost_origin;
            let clicked = buttons.just_pressed(MouseButton::Left) && !over_ui;
            // a model just taken from the catalogue loads for a few frames: a click before its ghost shows is
            // kept and goes in once it does, instead of being lost
            let waited = {
                let mut w = PLACE_WAIT.lock().unwrap();
                if clicked && ghost_origin.is_none() && origin.is_some() {
                    *w = place_model.clone().map(|m| (m, std::time::Instant::now(), shift));
                }
                let due = !clicked && ghost_origin.is_some() && w.as_ref().is_some_and(|(m, at, _)| Some(m) == place_model.as_ref() && at.elapsed().as_secs_f32() < 2.0);
                if ghost_origin.is_some() || w.as_ref().is_some_and(|(_, at, _)| at.elapsed().as_secs_f32() >= 2.0) {
                    *w = None;
                }
                due
            };
            if (clicked || waited) && !over_ui {
                if let Some(o) = ghost_origin {
                    let pos = Some(to_source(o));
                    let scale_kv = (vary && (js - 1.0).abs() > 1e-3).then(|| {
                        let st = place_model.as_ref().and_then(|m| world.get_resource::<Catalog>().and_then(|c| c.item(m).map(|i| i.static_prop))).unwrap_or(true);
                        let mut kv = serde_json::Map::new();
                        kv.insert(if st { "uniformscale" } else { "modelscale" }.into(), serde_json::Value::String(format!("{js:.2}")));
                        kv
                    });
                    if vary {
                        world.resource_scope(|world, mut u: Mut<UiState>| extra::reroll(&mut u, world.resource::<Settings>()));
                    }
                    // one thing placed from the large catalogue: it comes back for the next
                    if place_model.is_some() {
                        let mut u = world.resource_mut::<UiState>();
                        if std::mem::take(&mut u.browser.big_back) {
                            u.browser.big = true;
                        }
                    }
                    let a = match &place_model {
                        Some(m) => Action::Place {
                            model: Some(m.clone()),
                            class: None,
                            pos,
                            angles: Some([0.0, yaw, 0.0]),
                            skin: None,
                            ground: false,
                            color: None,
                            brightness: None,
                            kv: scale_kv,
                            cut: Some(cut_now),
                        },
                        None => {
                            let n = hit.map_or(Vec3::Y, |h| h.1);
                            crate::lamp::show_light(world);
                            world.resource::<UiState>().lamp.place_at(o, n)
                        }
                    };
                    world.resource_mut::<Actions>().push(a);
                }
            }
        }
        Tool::Thing => {
            let clicked = buttons.just_pressed(MouseButton::Left) && !over_ui;
            let yaw = world.resource::<UiState>().place_yaw;
            things::viewport(world, if over_ui { None } else { hit }, clicked, yaw);
        }
        Tool::Prefab(_) => {
            let clicked = buttons.just_pressed(MouseButton::Left) && !over_ui;
            let yaw = world.resource::<UiState>().place_yaw;
            prefabs::viewport(world, if over_ui { None } else { hit }, clicked, yaw);
        }
        Tool::Scatter | Tool::Erase => {
            world.resource_mut::<UiState>().ghost_origin = None;
            if buttons.just_released(MouseButton::Left) {
                world.resource_mut::<UiState>().stroke = None;
            }
            let Some((p, _)) = hit else { return };
            let (radius, stroke) = {
                let u = world.resource::<UiState>();
                (if tool == Tool::Scatter { u.scatter.radius } else { u.erase_radius }, u.stroke)
            };
            let start = buttons.just_pressed(MouseButton::Left) && !over_ui;
            let go = match stroke {
                None if start => Some(tools::seed_now()),
                Some((id, last)) if buttons.pressed(MouseButton::Left) && last.distance(p) >= radius * 0.6 => Some(id),
                _ => None,
            };
            let Some(sid) = go else { return };
            world.resource_mut::<UiState>().stroke = Some((sid, p));
            let a = {
                let u = world.resource::<UiState>();
                if tool == Tool::Scatter {
                    if u.scatter.models.is_empty() {
                        world.resource_mut::<Actions>().last_ui = Some("Выберите модели в каталоге справа — нажатие на плитку добавляет её к кисти".into());
                        return;
                    }
                    let s = &u.scatter;
                    Action::Scatter {
                        models: s.models.clone(),
                        center: Some(to_source(p)),
                        centers: None,
                        radius: s.radius,
                        density: s.density,
                        random_yaw: s.random_yaw,
                        scale: Some(s.scale),
                        tilt: s.tilt,
                        min_dist: Some(s.min_dist),
                        min_dist_props: Some(s.min_dist_props),
                        max_slope: Some(s.max_slope),
                        seed: None,
                        stroke: Some(sid),
                    }
                } else {
                    Action::Erase {
                        center: Some(to_source(p)),
                        centers: None,
                        radius: u.erase_radius,
                        layers: Some(u.erase_layers.iter().map(|l| l.code().to_string()).collect()),
                        stroke: Some(sid),
                    }
                }
            };
            world.resource_mut::<Actions>().push(a);
        }
        Tool::Foliage => {
            world.resource_mut::<UiState>().ghost_origin = None;
            foliage_input(world, ray.map(|r| r.1), hit, over_ui, &buttons, shift, alt);
        }
        Tool::Terrain => {
            world.resource_mut::<UiState>().ghost_origin = None;
            crate::sculpt::viewport(world, ray.map(|r| r.1), over_ui, buttons.pressed(MouseButton::Left), buttons.just_pressed(MouseButton::Left));
        }
        Tool::Build => crate::build::viewport(world, ray, over_ui, typing),
        Tool::Faces => {
            crate::faces::viewport(world, ray, over_ui, buttons.just_pressed(MouseButton::Left), buttons.pressed(MouseButton::Left), buttons.just_released(MouseButton::Left), shift, alt);
        }
        Tool::Block => {
            world.resource_mut::<UiState>().ghost_origin = None;
            if world.resource::<UiState>().outline.edit.is_some() {
                blockpts::viewport(world, ray, hit, over_ui, &buttons, ctrl);
                return;
            }
            let first = !std::mem::replace(&mut world.resource_mut::<UiState>().block_seen, true);
            let press = buttons.just_pressed(MouseButton::Left) && !over_ui;
            // a press from a flat view tips it instead: the block would come out somewhere else than meant
            // corners are clicked on walls too, which are seen best from a level view: «По точкам» keeps it
            let outline = matches!(world.resource::<UiState>().block_shape, "outline" | "figure" | "text");
            if (first || (press && !outline && world.resource::<UiState>().block.is_none())) && tilt_for_block(world) {
                let why = if press { "Блок: вид наклонён сверху, чтобы основание легло куда надо — зажмите {mouse:left} и протяните ещё раз" } else { "Блок: вид наклонён сверху, чтобы основание легло куда надо" };
                world.resource_mut::<Actions>().last_ui = Some(cmds::fill(why));
                return;
            }
            if world.resource::<UiState>().block_shape == "outline" {
                blockpts::viewport(world, ray, hit, over_ui, &buttons, ctrl);
                return;
            }
            if world.resource::<UiState>().block_shape == "figure" {
                figdraw::viewport(world, ray, hit, over_ui, &buttons, ctrl);
                return;
            }
            if world.resource::<UiState>().block_shape == "text" {
                textdraw::viewport(world, ray, hit, over_ui, &buttons, ctrl);
                return;
            }
            if press {
                let (at, level) = block_start(world, ray.map(|r| r.1), hit);
                let mut u = world.resource_mut::<UiState>();
                u.block = at;
                u.block_level = level;
                // a new attempt: the reason the last one was refused is no longer news
                u.round.refused = None;
            }
            let grid = world.resource::<ViewState>().move_step(ctrl);
            let (start, height, on_brush) = {
                let u = world.resource::<UiState>();
                (u.block, u.block_height, u.block_level)
            };
            // past the edge of a wall top or a floor the pointer meets the ground beyond, and the block would
            // jump there: when what the pointer meets is far above or below the start, the far corner is
            // taken on the level of the start instead (on a slope it stays where the pointer is)
            let level = start.is_some_and(|a| on_brush || hit.is_none_or(|h| ((h.0.y - a.y) as f32).abs() > 2.0 * grid));
            let far = start.filter(|_| level).and_then(|a| {
                let r = ray?.1;
                let d = r.direction.y;
                let t = (a.y - r.origin.y) / d;
                (d.abs() > 1e-3 && t > 0.0 && t < 60000.0).then(|| r.origin + *r.direction * t)
            });
            let mut shaped = match (start, far.or(hit.map(|h| h.0))) {
                (Some(a), Some(b)) => block_box(world, a, b, grid, height),
                _ => None,
            };
            // Alt down: the base stays where it was on the ground, only the top follows the height
            if let Some(h) = world.resource_mut::<UiState>().lift.hold.as_mut() {
                match h.block {
                    Some((lo, hi, stuck)) if start.is_some() => shaped = Some(((lo, [hi[0], hi[1], lo[2] + height.round() as f64]), stuck)),
                    _ => h.block = shaped.map(|((lo, hi), s)| (lo, hi, s)),
                }
            }
            if world.resource::<UiState>().lift.holding() && world.resource::<UiState>().block_shape == "dome" {
                world.resource_mut::<UiState>().round.dome_tall = false;
            }
            if world.resource::<UiState>().lift.holding() {
                let base = match (shaped, hit) {
                    (Some(((lo, hi), _)), _) => Some(Vec3::from_array(crate::scene::to_bevy([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]]))),
                    (None, Some((p, _))) if start.is_none() => Some(p),
                    _ => None,
                };
                world.resource_mut::<UiState>().lift.line = base.map(|g| (g, g + Vec3::Y * height));
            }
            {
                let end = far.or(hit.map(|h| h.0));
                let mut u = world.resource_mut::<UiState>();
                u.block_box = shaped.map(|s| s.0);
                u.block_stuck = shaped.map_or([false; 4], |s| s.1);
                u.block_shape_now = match (start, end) {
                    (Some(a), Some(b)) => shape_along(u.block_shape, a, b),
                    _ => u.block_shape,
                };
                let shape = u.block_shape;
                let made = shaped.and_then(|((lo, hi), _)| u.round.recipe(shape, lo, hi, height));
                let why = made.and_then(|r| u.round.check(&r));
                u.round.why = why;
            }
            if buttons.just_released(MouseButton::Left) {
                let start = world.resource_mut::<UiState>().block.take();
                world.resource_mut::<UiState>().block_box = None;
                if start.is_none() || (hit.is_none() && far.is_none()) {
                    return;
                }
                let (shape, sides, material) = {
                    let u = world.resource::<UiState>();
                    let m = match (u.mech.clip, u.mech.clip_all) {
                        (true, true) => crate::layers::CLIP_ALL.to_string(),
                        (true, false) => crate::layers::CLIP_PLAYERS.to_string(),
                        _ => u.block_material.clone(),
                    };
                    (u.block_shape_now, u.block_sides, m)
                };
                let Some(((lo, hi), _)) = shaped else {
                    world.resource_mut::<Actions>().last_ui = Some(cmds::fill(&format!("Блок не поставлен: основание вышло меньше шага ({} ед.) — зажмите {{mouse:left}} и протяните дальше", crate::names::num(grid as f64, 0))));
                    return;
                };
                if world.resource::<UiState>().mech.zone {
                    world.resource_mut::<Actions>().push(Action::Mech(crate::mech::MechReq::Zone { lo, hi, once: false }));
                    return;
                }
                let round = {
                    let u = world.resource::<UiState>();
                    u.round.recipe(u.block_shape, lo, hi, height).map(|r| (r, u.round.why.clone()))
                };
                if let Some((r, why)) = round {
                    let mut u = world.resource_mut::<UiState>();
                    u.round.why = None;
                    u.round.refused = why.map(|w| (format!("{}: {w}", r.kind.name()), std::time::Instant::now()));
                    if u.round.refused.is_some() {
                        return;
                    }
                    let req = crate::brushes::BrushReq { op: "round".into(), lo: Some(lo), hi: Some(hi), shape: Some(r.kind.code().into()), sides: Some(r.sides), rings: Some(r.rings), wall: Some(r.wall), arc: Some(r.arc), dist: Some(r.h), material: Some(material), ..Default::default() };
                    world.resource_mut::<Actions>().push(Action::Brush(req));
                    return;
                }
                world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "box".into(), lo: Some(lo), hi: Some(hi), shape: Some(shape.to_string()), sides: Some(sides), material: Some(material), ..Default::default() }));
            }
        }
        Tool::Cutout => {
            world.resource_mut::<UiState>().ghost_origin = None;
            cutout::viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::ModelCut => {
            world.resource_mut::<UiState>().ghost_origin = None;
            if buttons.just_pressed(MouseButton::Left) && !over_ui {
                crate::modelcut::click(world);
            }
        }
        Tool::ShapeCut => {
            world.resource_mut::<UiState>().ghost_origin = None;
            shapecut::refresh(world);
            shapecut::viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::Ladder => {
            world.resource_mut::<UiState>().ghost_origin = None;
            ladder::viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::Decal => {
            world.resource_mut::<UiState>().ghost_origin = None;
            decal::viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::Clip => {
            world.resource_mut::<UiState>().ghost_origin = None;
            cutline::card_keep(world);
            cutline::viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::Bevel => {
            world.resource_mut::<UiState>().ghost_origin = None;
            cutline::bevel_viewport(world, ray, over_ui, &buttons, ctrl);
        }
        Tool::Measure | Tool::Figure => {
            if buttons.just_pressed(MouseButton::Left) && !over_ui {
                world.resource_mut::<UiState>().press = ray.map(|r| r.0);
            }
            if buttons.just_released(MouseButton::Left) {
                let press = world.resource_mut::<UiState>().press.take();
                let (Some(p0), Some((p1, _))) = (press, ray) else { return };
                if p0.distance(p1) >= 5.0 {
                    return;
                }
                let Some((p, _)) = hit else { return };
                if tool == Tool::Figure {
                    world.resource_mut::<Actions>().push(Action::Figure { pos: Some(to_source(p)), clear: false });
                } else {
                    let mut u = world.resource_mut::<UiState>();
                    match u.measure {
                        (Some(a), None) => {
                            u.measures.push((a, p));
                            u.measure = (None, None);
                        }
                        _ => u.measure = (Some(p), None),
                    }
                }
            }
        }
        Tool::Select | Tool::Move | Tool::Rotate | Tool::Vertex => {
            world.resource_mut::<UiState>().ghost_origin = None;
            if tool != Tool::Rotate && !world.resource::<UiState>().hd.dragging() && grips::viewport(world, tool == Tool::Vertex, ray, over_ui, buttons.pressed(MouseButton::Left), buttons.just_pressed(MouseButton::Left), buttons.just_released(MouseButton::Left)) {
                return;
            }
            if buttons.just_pressed(MouseButton::Left) && !over_ui && !gizmo_busy {
                world.resource_mut::<UiState>().press = ray.map(|r| r.0);
            }
            if buttons.just_released(MouseButton::Left) {
                let press = world.resource_mut::<UiState>().press.take();
                let (Some(p0), Some((p1, r))) = (press, ray) else { return };
                if p0.distance(p1) < 5.0 && alt && tool == Tool::Rotate {
                    // with the turn rings shown, Alt+click moves the turning point
                    if let Some((p, _)) = hit {
                        crate::pivot::set(world, p);
                    }
                    return;
                }
                if p0.distance(p1) < 5.0 && alt && !world.resource::<Selection>().ids.is_empty() {
                    // a click on a tree crown or grass puts the copy on the ground straight below, not up in it
                    let sel: HashSet<u64> = world.resource::<Selection>().ids.iter().copied().collect();
                    let ground = ray.and_then(|(_, r)| {
                        let h = editor::cast(world, r.origin, *r.direction, &sel, true)?;
                        let at = r.origin + *r.direction * h.t;
                        let foliage = |id: u64| world.resource::<Ents>().layer.get(&id).is_some_and(|l| l.is_foliage());
                        if !h.id.is_some_and(foliage) {
                            return Some(at);
                        }
                        let skip: HashSet<u64> = world.resource::<Ents>().layer.iter().filter(|(_, l)| l.is_foliage()).map(|(id, _)| *id).chain(sel.iter().copied()).collect();
                        editor::cast(world, at, Vec3::NEG_Y, &skip, true).map(|d| at + Vec3::NEG_Y * d.t)
                    });
                    if let Some(h) = ground {
                        let vary = world.resource::<Settings>().place_vary;
                        world.resource_mut::<Actions>().push(Action::Stamp { pos: to_source(h), vary, seed: None });
                    }
                } else if p0.distance(p1) < 5.0 {
                    click_pick(world, p1, r, shift);
                } else if matches!(tool, Tool::Select | Tool::Move) {
                    frame::apply(world, frame::Over::View, p0, p1, frame::Op::of(shift, ctrl));
                }
            } else if matches!(tool, Tool::Select | Tool::Move) && buttons.pressed(MouseButton::Left) {
                let press = world.resource::<UiState>().press;
                match (press, ray) {
                    (Some(p0), Some((p1, _))) if p0.distance(p1) >= 5.0 => frame::live(world, frame::Over::View, p0, p1, frame::Op::of(shift, ctrl)),
                    _ => {}
                }
            }
            if world.resource::<ButtonInput<KeyCode>>().just_pressed(KeyCode::Escape) && world.resource::<UiState>().frame.over == Some(frame::Over::View) {
                // Esc lets the frame go; the release then selects nothing
                world.resource_mut::<UiState>().press = None;
            }
            if world.resource::<UiState>().press.is_none() && world.resource::<UiState>().frame.over == Some(frame::Over::View) {
                frame::end(world);
            }
        }
    }
}

/// A click in the view selects the thing in front. Clicking the same spot again takes the next thing
/// under it. The list of everything there opens by itself only for stacked markers (lights, sounds and
/// the like on one spot); for models it opens from the right-click menu, «Что здесь…».
fn click_pick(world: &mut World, p: Vec2, r: Ray3d, shift: bool) {
    world.resource_mut::<explain::Explain>().note = None;
    let (cands, markers) = overlay::candidates_split(world, p, Some(r));
    let zoom = world.resource::<UiState>().zoom.max(0.1);
    let at = egui::pos2(p.x / zoom, p.y / zoom);
    if cands.is_empty() {
        let keys = world.resource::<ButtonInput<KeyCode>>();
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        {
            let mut u = world.resource_mut::<UiState>();
            u.overlay.pick = None;
            u.overlay.cycle = None;
        }
        if crate::brushes::click(world, r.origin, *r.direction, shift, ctrl) {
            return;
        }
        if crate::groundsel::click(world, r.origin, *r.direction, shift) {
            return;
        }
        if crate::modes::current(world) != crate::modes::Mode::All {
            // nothing of this mode under the click: what was picked stays as it was, nothing else is taken
            let other = overlay::candidates_any(world, p, Some(r)).0.first().and_then(|id| crate::modes::ent_thing(world, *id));
            if let Some(t) = other {
                crate::ui::modebar::say(world, format!("Здесь {} — они выбираются в режиме «{}»", t.words(), t.home().def().label), Some(t.home()));
            }
            if !shift {
                world.resource_mut::<Actions>().push(select_one(None, false));
            }
            return;
        }
        explain::missed(world, r);
        if !shift {
            world.resource_mut::<Actions>().push(Action::Brush(crate::brushes::BrushReq { op: "clear".into(), ..Default::default() }));
        }
    }
    if shift {
        {
            let mut u = world.resource_mut::<UiState>();
            u.overlay.pick = None;
            u.overlay.cycle = None;
        }
        if let Some(id) = cands.first() {
            world.resource_mut::<Actions>().push(select_one(Some(*id), true));
        }
        return;
    }
    let mut u = world.resource_mut::<UiState>();
    // A hand never clicks the same pixel twice, and a pixel or two aside the ray may meet the stack in
    // another order: near the last click, keep stepping through the list that click found.
    // a double click is one click held on to, not a request for the next thing
    let quick = u.overlay.clicked_at.replace(std::time::Instant::now()).is_some_and(|t| t.elapsed().as_secs_f32() < 0.35);
    let again = u.overlay.cycle.as_ref().is_some_and(|c| c.at.distance(at) < overlay::CYCLE_PT);
    let id = if again && quick {
        u.overlay.cycle.as_ref().map(|c| c.ids[c.cur])
    } else if again {
        let c = u.overlay.cycle.as_mut().unwrap();
        c.cur = (c.cur + 1) % c.ids.len();
        let (cur, ids) = (c.cur, c.ids.clone());
        if let Some(pl) = u.overlay.pick.as_mut().filter(|pl| pl.ids == ids) {
            pl.cur = cur;
        }
        Some(ids[cur])
    } else {
        u.overlay.cycle = (cands.len() > 1).then(|| overlay::PickList { at, ids: cands.clone(), cur: 0 });
        u.overlay.pick = (markers > 1).then(|| overlay::PickList { at, ids: cands.clone(), cur: 0 });
        cands.first().copied()
    };
    drop(u);
    world.resource_mut::<Actions>().push(select_one(id, false));
}

/// How far below a point the surface is (brushes, terrain and other things), looking down from a
/// little above it so that crowns and roofs overhead are not taken for the ground.
fn surface_below(world: &World, at: Vec3, skip: &HashSet<u64>, with_things: bool) -> Option<f32> {
    let from = at + Vec3::Y * 64.0;
    editor::cast(world, from, Vec3::NEG_Y, skip, with_things).map(|h| from.y - h.t).or_else(|| {
        // the ground rose more than that over the move
        let top = at + Vec3::Y * 4000.0;
        editor::cast(world, top, Vec3::NEG_Y, skip, false).map(|h| top.y - h.t)
    })
}

/// How high above the surface under it a thing stands now, map units; none when nothing is under it.
pub(crate) fn height_above(world: &World, id: u64, skip: &HashSet<u64>) -> Option<f32> {
    let p = world.resource::<Ents>().pick.get(&id)?;
    let bottom = Vec3::new((p.lo.x + p.hi.x) * 0.5, p.lo.y, (p.lo.z + p.hi.z) * 0.5);
    let from = bottom + Vec3::Y * 2.0;
    editor::cast(world, from, Vec3::NEG_Y, skip, true).map(|h| h.t - 2.0)
}

/// Raised above this, a thing keeps its height over the surface when moved; below it, it rests on it.
pub(crate) const RESTING: f32 = 8.0;

/// How far above its old support a raised thing may be carried onto a new one: a deck, a step, a table.
const SUPPORT_REACH: f32 = 64.0;

/// The support for a raised thing at its new place. Every surface on the vertical through `at` is a
/// candidate up to `SUPPORT_REACH` above the old support `s0`; one counts only when nothing crosses the
/// space the thing would take over it (its `lift` gap and its height `h`), so a deck it would cut through
/// carries it and a floor under that deck does not. Of those, the one nearest `s0` wins. Crowns and roofs
/// higher up are never candidates.
fn raised_support(world: &World, at: Vec3, s0: f32, lift: f32, h: f32, skip: &HashSet<u64>) -> Option<f32> {
    let mut from = Vec3::new(at.x, s0 + SUPPORT_REACH + lift + h + 2.0, at.z);
    let mut hits: Vec<f32> = Vec::new();
    for _ in 0..24 {
        let Some(hit) = editor::cast(world, from, Vec3::NEG_Y, skip, true) else { break };
        let y = from.y - hit.t;
        hits.push(y);
        if y < s0 - SUPPORT_REACH {
            break;
        }
        from.y = y - 0.05;
    }
    hits.iter()
        .copied()
        .filter(|s| *s <= s0 + SUPPORT_REACH)
        .filter(|s| !hits.iter().any(|o| *o > *s + 0.1 && *o < *s + lift + h))
        .min_by(|a, b| (a - s0).abs().total_cmp(&(b - s0).abs()))
}

/// Moved things land on the surface under their new place, and a thing that was raised keeps its height
/// above that surface; turning and sizing are left as they are.
fn surface_snap(world: &mut World, items: &mut [TfItem]) -> Option<String> {
    let skip: HashSet<u64> = items.iter().map(|i| i.id).collect();
    let mut fell = 0.0f32;
    for it in items.iter_mut() {
        let Some(o) = it.origin else { continue };
        let Some(p) = world.resource::<Ents>().pick.get(&it.id).cloned() else { continue };
        let Some(old) = world.resource::<editor::Editor>().doc.get(it.id).and_then(|e| e.vec3("origin")) else { continue };
        let b = Vec3::from_array(scene::to_bevy32(o));
        let b0 = Vec3::from_array(scene::to_bevy32(old));
        let lift = height_above(world, it.id, &skip).filter(|h| *h > RESTING);
        // the thing's bottom at its new place, before it is set down
        // the middle of its foot, where its height above the ground is measured
        let bottom = Vec3::new((p.lo.x + p.hi.x) * 0.5, p.lo.y, (p.lo.z + p.hi.z) * 0.5) + (b - b0);
        // a raised thing looks for the surface from its own bottom down, so a crown or roof it hangs
        // under is not taken for the ground
        let found = match lift {
            Some(l) => raised_support(world, bottom, p.lo.y - l, l, p.hi.y - p.lo.y, &skip).or_else(|| surface_below(world, bottom - Vec3::Y * 63.0, &skip, true)),
            None => surface_below(world, bottom, &skip, true),
        };
        let resting = lift.is_none();
        let lift = lift.unwrap_or(0.0);
        let flat = crate::ground::lift_of(world, it.id) > 0.0;
        let s0 = world.resource::<editor::Editor>().doc.get(it.id).map(editor::ent_scale).unwrap_or(1.0);
        let s = it.scale.unwrap_or(s0);
        // a flat thing resting on the ground is set by its whole footprint at the new place and size
        let found = match found {
            Some(g) if resting && flat => {
                let k = if s0 > 0.0 { s / s0 } else { 1.0 };
                Some(crate::ground::flat_rest(world, b + (p.lo - b0) * k, b + (p.hi - b0) * k, g, &skip))
            }
            f => f,
        };
        if let Some(ground) = found {
            let y = ground + lift + crate::ground::lift_of(world, it.id) - p.local_min.y * s;
            fell = fell.max(b.y - y);
            it.origin = Some(to_source(Vec3::new(b.x, y, b.z)));
        }
    }
    // carried past an edge (a roof, a ledge) the thing lands on what is under it, as everywhere in the editor; the
    // drag showed it up at the old height, so a fall that big is said, not left to be found later
    (fell > BIG_FALL).then(|| {
        let m = format!("{:.1}", fell / crate::tools::UNITS_PER_M).replace('.', ",");
        format!("Под вещью не было опоры — она опустилась на {fell:.0} ед. ({m} м) на то, что ниже. Вернуть — {}", crate::cmds::kt(crate::cmds::Cmd::Undo))
    })
}

/// A drop onto the surface below past this many units is told: more than a step or a kerb.
const BIG_FALL: f32 = 96.0;

/// Entity icons behind walls are drawn faint; a slice of them is tested against the brushes each frame.
fn icon_occlusion(world: &mut World) {
    let Some(ed) = world.get_resource::<editor::Editor>() else { return };
    let bvh = ed.world_bvh.clone();
    let Some(cam) = world.query_filtered::<&Transform, With<MainCam>>().iter(world).next().map(|t| t.translation) else { return };
    let range = world.resource::<Settings>().marker_range;
    let ents = world.resource::<Ents>();
    let mut ids: Vec<u64> = ents.markers.iter().copied().collect();
    ids.sort_unstable();
    if ids.is_empty() {
        return;
    }
    let n = ids.len().div_ceil(8).max(1);
    let start = world.resource::<UiState>().occl_cursor % ids.len();
    let mut res = Vec::new();
    for id in ids.iter().cycle().skip(start).take(n.min(ids.len())) {
        let Some(p) = ents.pick.get(id) else { continue };
        // the point the icon is drawn at (a spawn's is the middle of its box, not its feet on the floor)
        let o = p.world_from_local.transform_point3((p.local_min + p.local_max) * 0.5);
        let d = o - cam;
        let dist = d.length();
        if dist > range || dist < 1.0 {
            continue;
        }
        let hit = bvh.ray(cam, d / dist, dist - 10.0).is_some();
        res.push((*id, hit));
    }
    let mut u = world.resource_mut::<UiState>();
    u.occl_cursor = start + n;
    for (id, hid) in res {
        if hid {
            u.occluded.insert(id);
        } else {
            u.occluded.remove(&id);
        }
    }
}

fn close_requests(mut ev: MessageReader<WindowCloseRequested>, mut ui: ResMut<UiState>, ed: Option<Res<editor::Editor>>, room: Option<ResMut<crate::collab::room::Room>>, mut exit: MessageWriter<AppExit>) {
    let mut room = room;
    for _ in ev.read() {
        // the room this editor runs is closed (and its map saved) first
        if room.as_mut().is_some_and(|r| r.close_requested()) {
            continue;
        }
        let dirty = ed.as_ref().map(|e| e.needs_save()).unwrap_or(false);
        if dirty {
            ui.confirm_exit = true;
        } else {
            exit.write(AppExit::Success);
        }
    }
}

/// Prompts to save or discard unsaved work on the active local map before exiting the editor.
pub(crate) fn ask_exit(world: &mut World) {
    if let Some(mut ui) = world.get_resource_mut::<UiState>() {
        ui.confirm_exit = true;
    } else if let Some(mut s) = world.get_resource_mut::<crate::app::Session>() {
        s.confirm = Some(crate::app::After::Quit);
    }
}

fn light_color(e: &Ent) -> Color {
    let v: Vec<f32> = e.get("_light").unwrap_or("255 220 150").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() >= 3 { Color::srgb_u8(v[0].clamp(0.0, 255.0) as u8, v[1].clamp(0.0, 255.0) as u8, v[2].clamp(0.0, 255.0) as u8) } else { Color::srgb(1.0, 0.86, 0.6) }
}

/// Reach of a light for the preview: the 50% and 0% distances when the light gives them, else an
/// estimate from its falloff (marked as such).
pub fn light_reach(e: &Ent) -> (Option<f32>, f32, bool) {
    let num = |k: &str| e.get(k).and_then(|v| v.trim().parse::<f32>().ok());
    let fifty = num("_fifty_percent_distance").filter(|v| *v > 0.0);
    if let Some(zero) = num("_zero_percent_distance").filter(|v| *v > 0.0) {
        return (fifty, zero, false);
    }
    let b = e.get("_light").and_then(|v| v.split_whitespace().nth(3)).and_then(|v| v.parse::<f32>().ok()).unwrap_or(200.0);
    let q = num("_quadratic_attn").unwrap_or(1.0);
    let l = num("_linear_attn").unwrap_or(0.0);
    // brightness is the value at 100 units; take the radius where it falls under ~1/32 of that
    let r = if q > 0.0 { 100.0 * (32.0f32).sqrt() } else if l > 0.0 { 3200.0 } else { 1200.0 };
    (fifty, r * (b / 200.0).sqrt().clamp(0.5, 3.0), true)
}

/// Selection boxes, light reach, brush circle, ruler, figures; drawn in shots too.
#[allow(clippy::too_many_arguments)]
pub fn draw_selection(mut gizmos: Gizmos, sel: Res<Selection>, ents: Res<Ents>, ui: Option<Res<UiState>>, ed: Option<Res<editor::Editor>>, figs: Res<Figures>, view: Option<Res<ViewState>>) {
    // models up to the outline limit have an outline; their box only hints the bounds
    let outlined = sel.ids.len() <= crate::outline::MAX_OUTLINED;
    let gold = if outlined { Color::srgba(1.0, 0.82, 0.2, 0.35) } else { Color::srgb(1.0, 0.82, 0.2) };
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for (k, id) in sel.ids.iter().enumerate() {
        let Some(p) = ents.pick.get(id) else { continue };
        lo = lo.min(p.lo);
        hi = hi.max(p.hi);
        if k >= MAX_SEL_BOXES {
            continue;
        }
        let c = (p.local_min + p.local_max) * 0.5;
        let size = (p.local_max - p.local_min).max(Vec3::splat(1.0));
        let m = p.world_from_local * Mat4::from_scale_rotation_translation(size, Quat::IDENTITY, c);
        gizmos.cube(Transform::from_matrix(m), gold);
    }
    if sel.ids.len() > MAX_SEL_BOXES && lo.x <= hi.x {
        gizmos.cube(Transform::from_translation((lo + hi) * 0.5).with_scale(hi - lo), gold);
    }
    if let Some(ed) = &ed {
        if sel.ids.len() <= 50 {
            for id in &sel.ids {
                let Some(e) = ed.doc.get(*id) else { continue };
                let cls = e.class().to_ascii_lowercase();
                if cls == "ambient_generic" || cls.starts_with("env_soundscape") {
                    let r = e.get("radius").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(if cls == "ambient_generic" { 1250.0 } else { -1.0 });
                    if r > 0.0 {
                        if let Some(p) = ents.pick.get(id) {
                            let c = if cls == "ambient_generic" { Color::srgb(0.51, 0.72, 1.0) } else { Color::srgb(0.47, 0.82, 0.86) };
                            gizmos.sphere(Isometry3d::from_translation(p.world_from_local.w_axis.truncate()), r, c);
                        }
                    }
                    continue;
                }
                if cls != "light" && cls != "light_spot" && cls != "light_dynamic" {
                    continue;
                }
                let Some(p) = ents.pick.get(id) else { continue };
                let o = p.world_from_local.w_axis.truncate();
                let col = light_color(e);
                let (fifty, zero, est) = light_reach(e);
                if cls == "light_spot" {
                    let a = e.vec3("angles").unwrap_or([0.0; 3]);
                    let pitch = e.get("pitch").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(a[0]);
                    let dir = scene::view_dir(-pitch, a[1]);
                    let cone = e.get("_cone").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(45.0).clamp(1.0, 89.0).to_radians();
                    let len = zero.min(1500.0);
                    let side = if dir.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
                    let u = dir.cross(side).normalize();
                    let v = dir.cross(u).normalize();
                    let r = len * cone.tan();
                    let end = o + dir * len;
                    gizmos.circle(Isometry3d::new(end, Quat::from_rotation_arc(Vec3::Z, dir)), r, col);
                    for k in 0..8 {
                        let t = k as f32 / 8.0 * std::f32::consts::TAU;
                        gizmos.line(o, end + (u * t.cos() + v * t.sin()) * r, col.with_alpha(0.6));
                    }
                } else {
                    gizmos.sphere(Isometry3d::from_translation(o), zero, if est { col.with_alpha(0.45) } else { col });
                    if let Some(f) = fifty {
                        gizmos.sphere(Isometry3d::from_translation(o), f, col.with_alpha(0.8));
                    }
                }
            }
        }
    }
    // spawns always show the player's box: whether one fits is the first thing to see
    let spawn_c = Color::srgb(0.35, 0.9, 0.45);
    for id in ents.markers.iter().take(4000) {
        if view.as_ref().is_some_and(|v| v.hidden.contains(id) || v.culled.contains(id)) {
            continue;
        }
        let Some(p) = ents.pick.get(id) else { continue };
        if p.local_max.y != crate::things::HULL_HEIGHT {
            continue;
        }
        let o = p.world_from_local.w_axis.truncate();
        things::draw_spawn(&mut gizmos, o, p.world_from_local.transform_vector3(Vec3::X), if sel.ids.contains(id) { Color::srgb(1.0, 0.82, 0.2) } else { spawn_c });
    }
    if let Some(ed) = &ed {
        for id in sel.ids.iter().take(50) {
            let (Some(e), Some(p)) = (ed.doc.get(*id), ents.pick.get(id)) else { continue };
            if p.model.is_none() {
                things::draw_shape(&mut gizmos, e, p.world_from_local.w_axis.truncate(), p.world_from_local.transform_vector3(Vec3::X).normalize_or(Vec3::X));
            }
        }
    }
    for f in &figs.0 {
        tools::draw_figure(&mut gizmos, *f);
    }
    let Some(ui) = ui else { return };
    if ui.tool == Tool::Thing {
        if let Some((o, a, n)) = ui.thing.ghost {
            let k = ui.thing.kind();
            let c = Color::srgb(1.0, 0.82, 0.2);
            let mount = ui.thing.mount();
            let other = ui.thing.kind == crate::things::OTHER;
            match k.key {
                _ if ui.thing.camera_step().is_some() => {
                    // where the camera will stand; on a floor or a ceiling it looks the way the view does
                    let (p, ang) = crate::screen::camera_spot(to_source(o).map(f64::from), to_source(n).map(f64::from), 0.0);
                    let p = Vec3::from_array(scene::to_bevy32(p.map(|v| v as f32)));
                    gizmos.sphere(Isometry3d::from_translation(p), 8.0, c);
                    gizmos.line(o, p, c.with_alpha(0.6));
                    if n.y.abs() < 0.7 {
                        gizmos.arrow(p, p + scene::view_dir(ang[0] as f32, ang[1] as f32) * 32.0, c);
                    }
                }
                _ if matches!(mount, crate::things::Mount::Wall(_)) => {
                    let crate::things::Mount::Wall(s) = mount else { unreachable!() };
                    // the panel flat on the wall, a hair out so it is not lost in it
                    let (up, side) = (Vec3::Y, n.cross(Vec3::Y).normalize_or(Vec3::X));
                    let c0 = o + n * 1.5;
                    let (hw, hh) = (side * s[0] * 0.5, up * s[1] * 0.5);
                    gizmos.linestrip([c0 - hw - hh, c0 + hw - hh, c0 + hw + hh, c0 - hw + hh, c0 - hw - hh], c);
                    gizmos.line(c0 - hw * 0.5 + hh * 0.1, c0 - hw * 0.1 + hh * 0.5, c);
                    gizmos.arrow(c0, c0 + n * 24.0, c.with_alpha(0.6));
                }
                _ if matches!(mount, crate::things::Mount::Zone(_)) => {
                    let crate::things::Mount::Zone(s) = mount else { unreachable!() };
                    let s = if !other && crate::things::mech_of(k).is_some() { crate::things::turned(s, a[1]) } else { s };
                    things::draw_zone_ghost(&mut gizmos, o, s, a[1], if other { "" } else { k.key }, c);
                }
                _ if other => {
                    gizmos.sphere(Isometry3d::from_translation(o), 8.0, c);
                }
                "spawn" => things::draw_spawn(&mut gizmos, o, scene::view_dir(0.0, a[1]), c),
                "sound" => {
                    gizmos.sphere(Isometry3d::from_translation(o), 8.0, c);
                    gizmos.sphere(Isometry3d::from_translation(o), 1250.0, Color::srgba(0.51, 0.72, 1.0, 0.5));
                }
                _ => {
                    gizmos.sphere(Isometry3d::from_translation(o), 6.0, c);
                    if matches!(k.mount, crate::things::Mount::Surface(_)) {
                        gizmos.arrow(o, o + n * 32.0, c);
                    }
                    let e = crate::things::new_thing(k, to_source(o), a, None);
                    things::draw_shape(&mut gizmos, &e, o, scene::view_dir(-a[0], a[1]));
                }
            }
        }
    }
    prefabs::draw_ghost(&mut gizmos, &ui, ui.place_yaw);
    lift::gizmos(&ui.lift, &mut gizmos);
    if ui.tool == Tool::Light {
        if let Some(o) = ui.ghost_origin {
            let lc = ui.lamp.color();
            let c = Color::srgb_u8(lc[0], lc[1], lc[2]);
            gizmos.sphere(Isometry3d::from_translation(o), 10.0, c);
            if let Some((p, n)) = ui.hit {
                gizmos.line(o, p, c);
                // where the light stops («Дальность»), as a ring on what was clicked
                let n = if n.y < 0.0 { -n } else { n };
                gizmos.circle(Isometry3d::new(p + n * 2.0, Quat::from_rotation_arc(Vec3::Z, n)), ui.lamp.reach_m * crate::tools::UNITS_PER_M, c.with_alpha(0.5));
            }
        }
    }
    if ui.tool.is_brush() {
        if let Some((p, n)) = ui.hit {
            if ui.tool == Tool::Foliage && ui.populate.is_some() {
                // «Заселить»: the rectangle being dragged
                if let Some((a, b)) = ui.populate.as_ref().and_then(|x| x.drag) {
                    let y = a.y.max(b.y) + 12.0;
                    let c = Color::srgb(0.95, 0.85, 0.35);
                    let pts = [Vec3::new(a.x, y, a.z), Vec3::new(b.x, y, a.z), Vec3::new(b.x, y, b.z), Vec3::new(a.x, y, b.z), Vec3::new(a.x, y, a.z)];
                    gizmos.linestrip(pts, c);
                }
            } else if ui.tool == Tool::Foliage {
                // the same look as the terrain brush: a ring on the ground, a fainter one at half, a tick up
                let c = if ui.foliage_erasing || ui.foliage_block.is_some() { Color::srgb(1.0, 0.45, 0.4) } else { Color::srgb(0.5, 0.95, 0.5) };
                for (ring, a) in [(&ui.foliage_ring.0, 1.0), (&ui.foliage_ring.1, 0.45)] {
                    if ring.len() > 1 {
                        gizmos.linestrip(ring.iter().copied(), c.with_alpha(a));
                    }
                }
                gizmos.line(p + Vec3::Y * 3.0, p + Vec3::Y * 27.0, c);
            } else {
                let r = if ui.tool == Tool::Scatter { ui.scatter.radius } else { ui.erase_radius };
                let c = if ui.tool == Tool::Scatter { Color::srgb(0.5, 0.95, 0.5) } else { Color::srgb(1.0, 0.45, 0.4) };
                let n = if n.y < 0.0 { -n } else { n };
                gizmos.circle(Isometry3d::new(p + n * 2.0, Quat::from_rotation_arc(Vec3::Z, n)), r, c);
                gizmos.circle(Isometry3d::new(p + n * 2.0, Quat::from_rotation_arc(Vec3::Z, n)), r * 0.6, c.with_alpha(0.35));
            }
        }
    }
    crate::stick::draw(&mut gizmos);
    if matches!(ui.tool, Tool::Select | Tool::Move | Tool::Vertex) {
        grips::draw(&mut gizmos, &ui.grips);
    }
    if ui.tool == Tool::Block {
        if let (Some(a), Some((b, _))) = (ui.block, ui.hit) {
            let c = Color::srgb(0.55, 0.85, 1.0);
            match ui.block_box {
                Some((lo, hi)) if crate::roundblock::Kind::of(ui.block_shape).is_some() => {
                    let c = if ui.round.why.is_some() { Color::srgb(1.0, 0.35, 0.3) } else { c };
                    let at = |p: [f64; 3]| Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
                    if let Some(r) = ui.round.recipe(ui.block_shape, lo, hi, ui.block_height) {
                        for (p, q) in r.ghost() {
                            gizmos.line(at(p), at(q), c);
                        }
                    }
                }
                Some((lo, hi)) => {
                    // the shape's own outline: its corners joined where they share two faces
                    let pts = crate::reshape::shape_points(ui.block_shape_now, lo, hi, ui.block_sides).unwrap_or_default();
                    let at = |p: [f64; 3]| Vec3::from_array(crate::scene::to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
                    for (i, j) in crate::reshape::point_edges(&pts) {
                        gizmos.line(at(pts[i]), at(pts[j]), c);
                    }
                    // a side laid on a neighbour's face shows as a bright upright edge pair
                    let stick = Color::srgb(1.0, 0.85, 0.3);
                    for (n, on) in ui.block_stuck.iter().enumerate() {
                        if !on {
                            continue;
                        }
                        let (k, v) = (n / 2, if n % 2 == 0 { lo[n / 2] } else { hi[n / 2] });
                        let o = 1 - k;
                        let mut p0 = lo;
                        let mut p1 = lo;
                        p0[k] = v;
                        p1[k] = v;
                        p1[o] = hi[o];
                        for z in [lo[2], hi[2]] {
                            p0[2] = z;
                            p1[2] = z;
                            gizmos.line(at(p0), at(p1), stick);
                        }
                        let (mut q0, mut q1) = (p0, p1);
                        q0[2] = lo[2];
                        q1[2] = hi[2];
                        gizmos.line(at(q0), at([q0[0], q0[1], hi[2]]), stick);
                        gizmos.line(at([q1[0], q1[1], lo[2]]), at(q1), stick);
                    }
                }
                None => {
                    gizmos.line(a, b, c.with_alpha(0.5));
                }
            }
        }
    }
    let c = Color::srgb(1.0, 0.95, 0.4);
    let mut ruler = |a: Vec3, b: Vec3, c: Color| {
        gizmos.sphere(Isometry3d::from_translation(a), 4.0, c);
        gizmos.sphere(Isometry3d::from_translation(b), 4.0, c);
        gizmos.line(a, b, c);
        let foot = Vec3::new(b.x, a.y, b.z);
        gizmos.line(a, foot, c.with_alpha(0.4));
        gizmos.line(foot, b, c.with_alpha(0.4));
    };
    // finished measurements stay on the map whatever tool is in hand
    for (a, b) in &ui.measures {
        ruler(*a, *b, if ui.tool == Tool::Measure { c } else { c.with_alpha(0.75) });
    }
    if ui.tool == Tool::Measure {
        if let Some(a) = ui.measure.0 {
            ruler(a, ui.measure.1.or(ui.hit.map(|h| h.0)).unwrap_or(a), c);
        }
    }
}

// ------------------------------------------------------------------------------------------ panels

fn kb(text: &str) -> egui::RichText {
    theme::dim(text)
}

type WorldRes<'a> = (Option<Res<'a, editor::Editor>>, Res<'a, Selection>, Res<'a, History>, Res<'a, ViewState>, Option<Res<'a, Lib>>, Res<'a, Ents>);
type StatusRes<'a> = (Res<'a, Loaded>, Res<'a, Loader>, Res<'a, Places>, Res<'a, DiagnosticsStore>, Res<'a, Autosave>, Res<'a, Cli>);
type ExtraRes<'w, 's> = (
    Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<MainCam>>,
    ResMut<'w, Minimap>,
    Res<'w, crate::env::EnvState>,
    Option<Res<'w, crate::Restore>>,
    Res<'w, Groups>,
    Res<'w, tools::Clip>,
    Res<'w, Figures>,
    Res<'w, CamCtl>,
);
type MoreRes<'w> = (ResMut<'w, Sounds>, ResMut<'w, Settings>, ResMut<'w, crate::faces::FaceUi>, Res<'w, crate::faces::FaceView>, ResMut<'w, crate::build::BuildUi>);
type StageRes<'w> = (Res<'w, Finder>, Res<'w, Problems>, Option<Res<'w, work::BrushBoxes>>, Option<Res<'w, crate::brushes::BrushView>>, Option<Res<'w, crate::hidden::HideSteps>>, Option<Res<'w, crate::brushes::Brushes>>);

fn sound_tidy(world: &mut World) {
    crate::sound::tidy(world);
}

#[allow(clippy::too_many_arguments)]
fn ui_system(
    mut contexts: EguiContexts,
    mut collab: ResMut<crate::collab::client::Collab>,
    mut ui_st: ResMut<UiState>,
    mut actions: ResMut<Actions>,
    world_res: WorldRes,
    mut catalog: Option<ResMut<Catalog>>,
    status_res: StatusRes,
    extra: ExtraRes,
    mut exit: MessageWriter<AppExit>,
    more: MoreRes,
    stage: StageRes,
    (mut session, paths, explain, mut world_ui, listen, project): (ResMut<crate::app::Session>, Res<crate::AppPaths>, Res<explain::Explain>, ResMut<crate::world::WorldUi>, Option<Res<crate::listen::Listen>>, Option<Res<crate::app::project::ProjectState>>),
    (lit, tview, ggrid, cordon_ui, (shape_draw, water_draw, ground_draw)): (
        Res<crate::lit::Lit>,
        Option<Res<crate::terrain::TerrainView>>,
        Res<crate::groundgrid::GroundGrid>,
        Res<crate::cordon::CordonUi>,
        (Option<Res<crate::shape::ShapeDraw>>, Option<Res<crate::water::WaterDraw>>, Option<Res<crate::disp_new::TerrainDraw>>),
    ),
) -> Result {
    let (ed, sel, hist, view, lib, ents) = world_res;
    let (loaded, loader, places, diag, autosave, cli) = status_res;
    let (cam_q, mut mm, env, restore, groups, clip, figs, ctl) = extra;
    let (mut sounds, mut settings, mut face_ui, face_view, mut build_ui) = more;
    let (finder, problems, brush_boxes, brush_view, hide_steps, brush_set) = stage;
    let hide_steps = hide_steps.as_deref();
    // pictures for the rows of the hidden list
    if let (Some(cat), Some(st), true) = (catalog.as_mut(), hide_steps, ui_st.extra.hidden_list) {
        for m in st.list.iter().filter_map(|s| s.model.as_ref()) {
            cat.thumb(m);
        }
    }
    let brush_view = brush_view.as_deref();
    // textures need ids before the context is borrowed
    let mut tex_ids: Vec<(String, egui::TextureId)> = Vec::new();
    if let Some(cat) = catalog.as_mut() {
        for (p, st) in cat.thumbs.iter() {
            if let catalog::ThumbState::Ready(h) = st {
                tex_ids.push((p.clone(), contexts.add_image(EguiTextureHandle::Weak(h.id()))));
            }
        }
    }
    let tex: HashMap<String, egui::TextureId> = tex_ids.into_iter().collect();
    let mm_tex = mm.image.as_ref().map(|h| contexts.add_image(EguiTextureHandle::Weak(h.id())));
    let ctx = contexts.ctx_mut()?.clone();
    ui_st.extra.rects = theme::take_marks(&ctx);
    steady::track(&ctx, &ui_st.extra.rects);
    (ui_st.extra.key_caps, ui_st.extra.menu_keys) = keycap::take(&ctx);
    keycap::set_frame(key_ctx(&ui_st, &view, &settings), settings.key_caps);
    if !ui_st.fonts_set {
        theme::setup(&ctx);
        ui_st.icons = icons::load(&ctx);
        ui_st.fonts_set = true;
    } else if ui_st.icons.stale(&ctx) {
        ui_st.icons = icons::load(&ctx);
    }
    // the 3D view works in window pixels, the interface in points
    let zoom = theme::zoom(&ctx);
    let u = &mut *ui_st;
    u.simple = settings.simple;
    let simple = u.simple;
    let has_sel = !sel.ids.is_empty();
    let ready = loaded.done && ed.is_some() && loaded.error.is_none();
    let dirty = ed.as_ref().map(|e| e.needs_save()).unwrap_or(false);
    let unrecorded = ed.as_ref().is_some_and(|e| e.unrecorded.is_some());
    let rev = ed.as_ref().map(|e| e.revision).unwrap_or(0);
    let terrain_on = tview.as_ref().is_some_and(|t| t.on);

    let brush_hidden = brush_view.as_ref().map(|b| b.hidden).unwrap_or(0);
    let brush_count = brush_view.map(|b| b.count).unwrap_or(0);
    if brush_count > 0 && u.extra.brush_seen == 0 && !matches!(u.tool, Tool::Place(_) | Tool::Light | Tool::Thing | Tool::Scatter | Tool::Foliage) {
        u.tab = Tab::Props;
    }
    u.extra.brush_seen = brush_count;
    let sel_vec: Vec<u64> = sel.ids.iter().copied().collect();
    // leaving the placing tools shows the card of what was just put down
    let placing = matches!(u.tool, Tool::Place(_) | Tool::Light | Tool::Thing | Tool::Scatter | Tool::Foliage);
    if u.was_placing && !placing && !sel_vec.is_empty() && !u.browser.replace_for {
        u.tab = Tab::Props;
    }
    u.was_placing = placing;
    if sel_vec != u.last_sel {
        let browsing_map = u.tab == Tab::Browser && u.browser.source == browser::Source::Map;
        // zones picked in the «Мир» tab are edited right there
        let zones = u.tab == Tab::World && world_ui.zones_on;
        if !sel_vec.is_empty() && !matches!(u.tool, Tool::Place(_) | Tool::Light | Tool::Thing | Tool::Scatter | Tool::Foliage) && !browsing_map && !zones && !u.browser.replace_for {
            u.tab = Tab::Props;
        }
        // a selection made elsewhere closes the pick list
        if let Some(p) = &u.overlay.pick {
            if !(sel_vec.len() == 1 && p.ids.get(p.cur) == sel_vec.first()) {
                u.overlay.pick = None;
            }
        }
        if let Some(p) = &u.overlay.cycle {
            if !(sel_vec.len() == 1 && p.ids.get(p.cur) == sel_vec.first()) {
                u.overlay.cycle = None;
            }
        }
        u.last_sel = sel_vec.clone();
    }

    // replacing needs something to replace and the catalogue in front
    if u.browser.replace_for && (sel_vec.is_empty() || u.tab != Tab::Browser) {
        u.browser.replace_for = false;
    }

    let mut root = egui::Ui::new(ctx.clone(), "root".into(), egui::UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(ctx.viewport_rect()));

    // top bar
    let top_r = egui::Panel::top("top").exact_size(38.0).frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(10, 0))).show(&mut root, |ui| {
        ui.horizontal_centered(|ui| {
            let name = ed.as_ref().map(|e| e.doc.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()).unwrap_or_default();
            let logo = ui.add(egui::Image::new((start::emblem(ui.ctx(), true, 22.0), egui::vec2(22.0, 22.0)))).on_hover_text(crate::app::NAME);
            theme::mark(ui.ctx(), "top:emblem", logo.rect);
            ui.add_space(2.0);
            // switches inside these menus are flipped several at a time: only a click outside or Esc closes them
            let keep_open = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            // a menu bar takes all the width it is given: it gets what its menus took when last shown in this
            // layout («Простой» has other menus than «Полный», so each keeps its own)
            let menus_id = egui::Id::new(("top_menus_w", simple));
            let other_w = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new(("top_menus_w", !simple))));
            let menus_w = ui.ctx().data(|d| d.get_temp::<f32>(menus_id)).unwrap_or(260.0);
            let menus_x = ui.cursor().min.x;
            let menus = ui.allocate_ui_with_layout(egui::vec2(menus_w, ui.available_height()), egui::Layout::left_to_right(egui::Align::Center), |ui| egui::MenuBar::new().config(keep_open).ui(ui, |ui| {
            start::file_menu(ui, &mut actions, &mut session, &settings, ready, start::wf_ok(&paths));
            let m = ui.menu_button("Места", |ui| {
                // a large interface on a small screen leaves less height than the list of places takes;
                // the bookmarks and «Запомнить вид» below stay in sight
                let tall = (ui.ctx().content_rect().height() - 140.0).max(160.0);
                let room = (ui.ctx().content_rect().bottom() - 110.0 - ui.cursor().top() - 8.0).max(120.0);
                egui::ScrollArea::vertical().id_salt("places_menu").max_height(tall.min(room)).show(ui, |ui| {
                    for (key, _, _) in &places.0 {
                        let r = ui.button(crate::place_label(key));
                        theme::mark(ui.ctx(), format!("place:{key}"), r.rect);
                        if r.clicked() {
                            actions.push(Action::Teleport { name: Some(key.clone()) });
                            ui.close();
                        }
                    }
                });
                if places.0.is_empty() {
                    ui.label(kb("Нет списка мест (build/shots.json)"));
                }
                ui.separator();
                ui.label(theme::faint("Мои закладки"));
                let mut del = None;
                for b in &u.extra.bookmarks {
                    crate::lang::keep(&b.name);
                    ui.horizontal(|ui| {
                        if ui.button(&b.name).clicked() {
                            actions.push(Action::Bookmark { save: None, go: Some(b.name.clone()), delete: None });
                            ui.close();
                        }
                        if theme::icon_button_sized(ui, &u.icons, Icon::Close, "Удалить закладку", false, true, 16.0).clicked() {
                            del = Some(b.name.clone());
                        }
                    });
                }
                if let Some(n) = del {
                    actions.push(Action::Bookmark { save: None, go: None, delete: Some(n) });
                    u.extra.refresh_in = 3;
                }
                if ui.add(egui::Button::new("Запомнить вид").shortcut_text(keycap::menu(Cmd::Bookmark))).clicked() {
                    u.extra.cmds.push(Cmd::Bookmark);
                    u.extra.refresh_in = 3;
                    ui.close();
                }
            });
            theme::mark(ui.ctx(), "menu:Места", m.response.rect);
            crate::collab::room::menu(ui);
            if simple {
                let r = ui.selectable_label(mm.show, "Карта сверху").on_hover_text(cmds::tip(Cmd::Minimap, &settings));
                theme::mark(ui.ctx(), "menu:Карта сверху", r.rect);
                if r.clicked() {
                    mm.show = !mm.show;
                }
                // what is shown: trees off to work on the ground, and back
                let m = egui::containers::menu::MenuButton::new("Слои").config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| {
                    layers_list(ui, &view, &ents, &mut actions);
                });
                theme::mark(ui.ctx(), "menu:Слои", m.0.rect);
            } else {
            // ticking layers one after another should not close the menu each time
            let m = egui::containers::menu::MenuButton::new("Слои").config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| {
                layers_list(ui, &view, &ents, &mut actions);
                ui.separator();
                if ui.button("Закрепить окном").on_hover_text("Слои останутся на экране, пока окно не закрыть").clicked() {
                    settings.layers_pinned = true;
                    ui.close();
                }
            });
            theme::mark(ui.ctx(), "menu:Слои", m.0.rect);
            let m = ui.menu_button("Вид", |ui| {
                ui.set_min_width(260.0);
                let bottom = ui.ctx().content_rect().bottom();
                theme::fit_scroll(ui, "view_menu", bottom, |ui| {
                theme::section(ui, "Растительность");
                let mut d = settings.foliage_distance;
                if ui.add(egui::Slider::new(&mut d, 0.0..=16000.0).step_by(250.0).suffix(" ед.")).on_hover_text("Деревья и кусты дальше не рисуются; 0 — все").changed() {
                    settings.foliage_distance = d;
                }
                theme::section(ui, "Свет и небо");
                // the game-light views show the light, sky and fog the map itself sets
                let mut night = env.night || env.game;
                let night_key = keycap::menu(Cmd::Night);
                let night_text = if night_key.is_empty() { "Ночь".to_string() } else { format!("Ночь ({night_key})") };
                let r = ui.add_enabled(!env.game, egui::Checkbox::new(&mut night, night_text)).on_hover_text("Луна и туман карты").on_disabled_hover_text(crate::env::GAME_LOCK);
                theme::mark(ui.ctx(), "view:night", r.rect);
                if r.changed() {
                    actions.push(Action::Env { night: Some(night), sky: None });
                }
                let mut sky = env.sky || env.game;
                let r = ui.add_enabled(!env.game, egui::Checkbox::new(&mut sky, "Небо карты")).on_disabled_hover_text(crate::env::GAME_LOCK);
                theme::mark(ui.ctx(), "view:sky", r.rect);
                if r.changed() {
                    actions.push(Action::Env { night: None, sky: Some(sky) });
                    if sky {
                        // the first frames with the sky are slow; without a word it looks like a hang
                        u.toast = Some(("Небо карты включается — несколько секунд вид может идти рывками".into(), std::time::Instant::now()));
                    }
                }
                let r = ui.button("Выбрать небо…").on_hover_text("Какое небо у карты: закат, облака, ночь");
                theme::mark(ui.ctx(), "view:sky_pick", r.rect);
                if r.clicked() {
                    u.extra.cmds.push(Cmd::SkyPick);
                    ui.close();
                }
                theme::section(ui, "На виде");
                // the same states as the switches on the top bar; marks carry the state for the checks
                let menu_flag = |ui: &mut egui::Ui, on: bool, text: &str, code: &str, cmd: Cmd, cmds_out: &mut Vec<Cmd>| {
                    let mut v = on;
                    let r = ui.checkbox(&mut v, text);
                    theme::mark(ui.ctx(), format!("view:{code}:{}", if on { "on" } else { "off" }), r.rect);
                    if r.changed() {
                        cmds_out.push(cmd);
                    }
                };
                let even = crate::daylight::even_now(&env, &lit);
                menu_flag(ui, settings.ground_grid, "Сетка на земле", "grid", Cmd::GroundGrid, &mut u.extra.cmds);
                menu_flag(ui, view.snap, "Привязка к сетке", "snap", Cmd::Snap, &mut u.extra.cmds);
                menu_flag(ui, even, "Править при свете", "even", Cmd::Daylight, &mut u.extra.cmds);
                menu_flag(ui, terrain_on, "Участки рельефа", "terrain", Cmd::TerrainView, &mut u.extra.cmds);
                menu_flag(ui, settings.markers, "Значки сущностей", "markers", Cmd::Markers, &mut u.extra.cmds);
                menu_flag(ui, u.extra.ortho.get(ortho::Axis::Top).on, "2D-вид сверху", "top", Cmd::ViewTop, &mut u.extra.cmds);
                theme::section(ui, "Значки");
                ui.checkbox(&mut settings.legend, "Легенда значков");
                ui.add(egui::Slider::new(&mut settings.marker_size, 0.5..=2.5).text("размер").custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
                theme::section(ui, "Привязка");
                ui.horizontal(|ui| {
                    ui.label(kb("шаг"));
                    for g in [1.0, 4.0, 8.0, 16.0, 32.0, 64.0] {
                        if ui.selectable_label(view.grid == g, format!("{g}")).clicked() {
                            actions.push(Action::View { foliage: None, foliage_distance: None, snap: None, grid: Some(g), angle_snap: None });
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(kb("угол"));
                    for a in [1.0, 5.0, 15.0, 45.0, 90.0] {
                        if ui.selectable_label(view.angle_snap == a, format!("{a}°")).clicked() {
                            actions.push(Action::View { foliage: None, foliage_distance: None, snap: None, grid: None, angle_snap: Some(a) });
                        }
                    }
                });
                ui.separator();
                if ui.add_enabled(!view.hidden.is_empty(), egui::Button::new(format!("Показать всё скрытое ({})", view.hidden.len())).shortcut_text(keycap::menu(Cmd::ShowAll))).clicked() {
                    actions.push(Action::Show { ids: None });
                    ui.close();
                }
                });
            });
            theme::mark(ui.ctx(), "menu:Вид", m.response.rect);
            let m = ui.menu_button("2D", |ui| {
                for (c, a, k) in [(Cmd::ViewTop, ortho::Axis::Top, "top"), (Cmd::ViewFront, ortho::Axis::Front, "front"), (Cmd::ViewSide, ortho::Axis::Side, "side")] {
                    let mut on = u.extra.ortho.get(a).on;
                    let r = ui.checkbox(&mut on, cmds::def(c).label);
                    theme::mark(ui.ctx(), format!("view2d:{k}"), r.rect);
                    if r.changed() {
                        u.extra.ortho.set(a, on);
                    }
                }
                let r = ui.button("Разложить в ряд");
                theme::mark(ui.ctx(), "view2d:arrange", r.rect);
                if r.clicked() {
                    u.extra.ortho.arrange();
                    ui.close();
                }
            });
            theme::mark(ui.ctx(), "menu:2D", m.response.rect);
            }
            ui.cursor().min.x
            }));
            let took = (menus.inner.inner - menus_x).ceil();
            if (took - menus_w).abs() > 0.5 {
                ui.ctx().data_mut(|d| d.insert_temp(menus_id, took));
                ui.ctx().request_repaint();
            }
            theme::mark(ui.ctx(), "top:menus", menus.response.rect);
            ui.add_space(10.0);
            let modes = [(Icon::Select, "Простой", "Самое нужное: двигать, повернуть, поставить, удалить"), (Icon::More, "Полный", "Все инструменты и панели")];
            // what fits decides what is shown: the row of window icons folds into «Ещё», then the view
            // switches into one menu; the saved note keeps to its dot's tooltip when there is no room for it
            let note = if unrecorded { "правки не записаны".to_string() } else { start::saved_note(dirty, ready, &session) };
            let note_w = ui.painter().layout_no_wrap(note.clone(), egui::FontId::proportional(12.0), theme::TEXT_FAINT).size().x;
            let seg_w = theme::segmented_width(ui, &modes) + 6.0;
            let step_text = format!("шаг {}", crate::names::num(view.block_grid() as f64, 0));
            let step_w = ui.painter().layout_no_wrap(step_text.clone(), egui::FontId::proportional(12.0), theme::TEXT).size().x + 10.0;
            const B: f32 = 28.0;
            let gap = 2.0;
            let learn_w = ui.painter().layout_no_wrap("Обучение".into(), egui::TextStyle::Button.resolve(ui.style()), theme::TEXT).size().x
                + 2.0 * ui.spacing().button_padding.x
                + gap
                + if u.icons.tex.contains_key(Icon::Lessons.id()) { 16.0 + ui.spacing().icon_spacing } else { 0.0 };
            let help_w = 2.0 * (B + gap) + learn_w;
            let row_w = 7.0 * (B + gap) + 6.0;
            let more_w = ui.painter().layout_no_wrap("Ещё".into(), egui::TextStyle::Button.resolve(ui.style()), theme::TEXT).size().x + 2.0 * ui.spacing().button_padding.x + gap;
            let toggles_w = 6.0 * (B + gap) + step_w + 12.0;
            // the folded view switches are a text menu «Вид ▾», wider than one icon
            let fold_w = ui.painter().layout_no_wrap("Вид ▾".into(), egui::TextStyle::Button.resolve(ui.style()), theme::TEXT).size().x + 2.0 * ui.spacing().button_padding.x + gap + 12.0;
            // the right side is laid out for the wider of the two menu rows, so switching the layout does not
            // fold or unfold it
            let reserve = other_w.map_or(0.0, |w| (w - menus_w).max(0.0));
            // the work mode switch loses its name before anything would overlap once all else is folded
            let least = if simple { 0.0 } else { more_w } + fold_w + 14.0;
            let room = ui.available_width() - reserve - seg_w - 10.0 - 14.0 - help_w - 8.0;
            let compact = room - modebar::switcher_width(ui, view.mode, false) < least;
            let mode_w = seg_w + modebar::switcher_width(ui, view.mode, compact);
            let base = ui.available_width() - reserve - mode_w - 10.0 - 14.0 - help_w - 8.0;
            let icons_row = !simple && base >= toggles_w + row_w;
            let windows_w = if simple { 0.0 } else if icons_row { row_w } else { more_w };
            let fold = base < toggles_w + windows_w;
            let used = windows_w + if fold { fold_w } else { toggles_w };
            let show_note = base - used >= note_w + 10.0;
            let sw = ui.scope(|ui| theme::segmented(ui, &u.icons, &modes, if simple { 0 } else { 1 }));
            theme::mark(ui.ctx(), "mode", sw.response.rect);
            if let Some(k) = sw.inner {
                settings.simple = k == 0;
            }
            ui.add_space(6.0);
            let wm = modebar::switcher(ui, &u.icons, view.mode, compact, &mut u.mode_req);
            u.extra.marks.insert("workmode", wm);
            ui.add_space(8.0);
            // unsaved work: the dot lights up; the file name is in the window title and here in the tooltip
            let saved_tip = format!("{name}\n{note}");
            let (dr, dresp) = ui.allocate_exact_size(egui::vec2(12.0, 20.0), egui::Sense::hover());
            ui.painter().circle_filled(dr.center(), 4.0, if dirty { theme::ACCENT } else { theme::TEXT_FAINT });
            let mut saved_r = dr;
            dresp.on_hover_text(&saved_tip);
            if show_note {
                let nl = ui.add(egui::Label::new(egui::RichText::new(&note).size(12.0).color(theme::TEXT_FAINT)).selectable(false)).on_hover_text(&saved_tip);
                saved_r = saved_r.union(nl.rect);
            }
            theme::mark(ui.ctx(), "top:saved", saved_r);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let set = &u.icons;
                let s = &*settings;
                let mut c = None;
                // a window icon with its key cap, when the key is short enough for the corner
                let win = |ui: &mut egui::Ui, mark: &str, icon: Icon, tip: &str, on: bool, ok: bool, c: Cmd| {
                    let key = if ok { keycap::cmd(c) } else { None };
                    let (r, capped) = theme::icon_button_key(ui, set, icon, tip, on, ok, 28.0, key.as_deref());
                    theme::mark(ui.ctx(), mark.to_string(), r.rect);
                    if let Some(k) = key.as_deref().filter(|_| capped) {
                        keycap::note(ui.ctx(), mark.to_string(), k);
                    }
                    r
                };
                let r = win(ui, "top:help", Icon::Help, &format!("{} · {}", cmds::tip(Cmd::Help, s), cmds::tip(Cmd::Keys, s)), u.help, true, Cmd::Help);
                if r.clicked() {
                    c = Some(Cmd::Help);
                }
                let g = win(ui, "top:settings", Icon::Settings, &cmds::tip(Cmd::Settings, s), u.settings_open, true, Cmd::Settings);
                if g.clicked() {
                    c = Some(Cmd::Settings);
                }
                let l = match u.icons.tex.get(Icon::Lessons.id()) {
                    Some(t) => ui.add(egui::Button::image_and_text(egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(theme::TEXT), "Обучение")),
                    None => ui.button("Обучение"),
                };
                let l = l.on_hover_text("Короткие уроки: осмотреться, поставить вещь, построить дом, земля, свет… Каждый — на своей учебной карте");
                theme::mark(ui.ctx(), "top:lessons", l.rect);
                if l.clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("wf_open_lessons"), true));
                }
                if simple {
                } else if !icons_row {
                    // not enough room for the row of icons: the same commands with their names under «Ещё»
                    let np = problems.items.iter().filter(|p| !problems.off.contains(&p.kind)).count();
                    let m = ui.menu_button("Ещё", |ui| {
                        ui.set_min_width(220.0);
                        for cmd in [Cmd::Problems, Cmd::History, Cmd::Stats, Cmd::Minimap, Cmd::Night, Cmd::Legend, Cmd::Palette] {
                            let d = cmds::def(cmd);
                            let label = if cmd == Cmd::Problems && np > 0 { format!("{} — {np}", d.label) } else { d.label.to_string() };
                            let key = keycap::menu(cmd);
                            let r = ui.add(egui::Button::new(label).shortcut_text(theme::faint(&key))).on_hover_text(cmds::tip(cmd, s));
                            theme::mark(ui.ctx(), format!("topmore:{}", d.id), r.rect);
                            keycap::note_menu(ui.ctx(), format!("topmore:{}", d.id), &key);
                            if r.clicked() {
                                if cmd == Cmd::Minimap {
                                    mm.show = !mm.show;
                                } else {
                                    c = Some(cmd);
                                }
                                ui.close();
                            }
                        }
                    });
                    theme::mark(ui.ctx(), "top:more", m.response.rect);
                } else {
                    if win(ui, "win:legend", Icon::Legend, &cmds::tip(Cmd::Legend, s), s.legend, true, Cmd::Legend).clicked() {
                        c = Some(Cmd::Legend);
                    }
                    let tip = if env.game { crate::env::GAME_LOCK.to_string() } else { cmds::tip(Cmd::Night, s) };
                    let r = win(ui, "tool:night", Icon::Night, &tip, env.night || env.game, ready && !env.game, Cmd::Night);
                    if r.clicked() {
                        c = Some(Cmd::Night);
                    }
                    if win(ui, "win:minimap", Icon::Minimap, &cmds::tip(Cmd::Minimap, s), mm.show, true, Cmd::Minimap).clicked() {
                        mm.show = !mm.show;
                    }
                    ui.add_space(6.0);
                    if win(ui, "win:stats", Icon::Stats, &cmds::tip(Cmd::Stats, s), u.extra.stats_open, ready, Cmd::Stats).clicked() {
                        c = Some(Cmd::Stats);
                    }
                    if win(ui, "win:history", Icon::History, &cmds::tip(Cmd::History, s), u.extra.history_open, ready, Cmd::History).clicked() {
                        c = Some(Cmd::History);
                    }
                    let np = problems.items.iter().filter(|p| !problems.off.contains(&p.kind) && (!simple || ents.mine.contains(&p.id))).count();
                    let r = win(ui, "win:problems", Icon::Problems, &format!("{} — найдено {np}", cmds::tip(Cmd::Problems, s)), u.extra.problems_open, ready, Cmd::Problems);
                    if np > 0 {
                        let at = r.rect.right_top() + egui::vec2(-4.0, 5.0);
                        let txt = if np > 99 { "99+".to_string() } else { np.to_string() };
                        let w = 8.0 + 5.5 * txt.len() as f32;
                        ui.painter().rect_filled(egui::Rect::from_center_size(at, egui::vec2(w, 12.0)), 6, theme::WARN);
                        ui.painter().text(at, egui::Align2::CENTER_CENTER, txt, egui::FontId::proportional(9.0), egui::Color32::BLACK);
                    }
                    if r.clicked() {
                        c = Some(Cmd::Problems);
                    }
                    if win(ui, "win:palette", Icon::Palette, &cmds::tip(Cmd::Palette, s), u.extra.palette.is_some(), true, Cmd::Palette).clicked() {
                        c = Some(Cmd::Palette);
                    }
                }
                // the view switches, in sight: what is drawn over the map and how it is lit
                ui.add_space(12.0);
                let even = crate::daylight::even_now(&env, &lit);
                let top2d = u.extra.ortho.get(ortho::Axis::Top).on;
                let snap_tip = format!(
                    "Привязка к сетке: {} — {}. Всё двигается и меняет размер на столько за шаг. [ и ] — мельче и крупнее; Ctrl при перетаскивании — по 1 ед.; стрелки и Page Up / Page Down сдвигают выбранное на шаг",
                    if view.snap { "включена" } else { "выключена" },
                    view.step_words(),
                );
                let flags: [(&str, Icon, bool, String, Cmd); 6] = [
                    ("top", Icon::View2dTop, top2d, cmds::tip(Cmd::ViewTop, s), Cmd::ViewTop),
                    ("markers", Icon::ViewMarkers, s.markers, "Значки сущностей над видом: свет, звук, точки появления".into(), Cmd::Markers),
                    ("terrain", Icon::ViewTerrain, terrain_on, "Участки рельефа: границы кусков земли".into(), Cmd::TerrainView),
                    ("even", Icon::Daylight, even, if even { "Править при свете: карта освещена ровно, всё видно. Нажмите — как в игре: свет, ночь и небо самой карты".into() } else { "Сейчас — как в игре. Нажмите — править при ровном свете, всё видно".into() }, Cmd::Daylight),
                    ("snap", Icon::Snap, view.snap, snap_tip, Cmd::Snap),
                    ("grid", Icon::ViewGrid, s.ground_grid, "Сетка на земле: линии через равные метры и край карты с её размером".into(), Cmd::GroundGrid),
                ];
                u.extra.viewbar = serde_json::json!({
                    "folded": fold,
                    "icons_row": icons_row,
                    "note": show_note,
                    "grid": s.ground_grid, "snap": view.snap, "step": view.grid, "angle": view.angle_snap, "even": even, "terrain": terrain_on, "markers": s.markers, "top": top2d,
                });
                if fold {
                    let m = ui.menu_button(egui::RichText::new("Вид ▾"), |ui| {
                        ui.set_min_width(220.0);
                        for (code, _, on, tip, cmd) in &flags {
                            let mut v = *on;
                            let r = ui.checkbox(&mut v, cmds::def(*cmd).label).on_hover_text(tip);
                            theme::mark(ui.ctx(), format!("vt:{code}"), r.rect);
                            if r.changed() {
                                c = Some(*cmd);
                            }
                        }
                    });
                    theme::mark(ui.ctx(), "vt:menu", m.response.rect);
                } else {
                    for (code, icon, on, tip, cmd) in &flags {
                        let ok = ready || *cmd == Cmd::Markers;
                        if *code == "snap" {
                            // the step beside the switch: a click picks another
                            let m = ui.menu_button(egui::RichText::new(&step_text).size(12.0), |ui| {
                                ui.label(theme::dim("Шаг привязки, ед."));
                                ui.horizontal(|ui| {
                                    for g in [1.0, 4.0, 8.0, 16.0, 32.0, 64.0] {
                                        if ui.selectable_label(view.grid == g, format!("{g}")).clicked() {
                                            actions.push(Action::View { foliage: None, foliage_distance: None, snap: None, grid: Some(g), angle_snap: None });
                                            ui.close();
                                        }
                                    }
                                });
                            });
                            let m = m.response.on_hover_text("Шаг привязки к сетке");
                            theme::mark(ui.ctx(), "vt:step", m.rect);
                        }
                        let r = win(ui, &format!("vt:{code}"), *icon, tip, *on, ok, *cmd);
                        if r.clicked() {
                            c = Some(*cmd);
                        }
                    }
                }
                if let Some(c) = c {
                    u.extra.cmds.push(c);
                }
            });
        });
    });

    u.extra.marks.insert("top", top_r.response.rect);

    // the open maps, one tab each
    let cur_path = ed.as_ref().map(|e| e.doc.path.clone());
    let doc_dirty = ed.as_ref().is_some_and(|e| e.doc.is_dirty());
    let tabs_r = egui::Panel::top("tabs").exact_size(tabstrip::HEIGHT).frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin { left: 8, right: 8, top: 2, bottom: 0 })).show(&mut root, |ui| {
        let opening = session.opening.as_deref().filter(|_| !loaded.done);
        tabstrip::show(ui, &u.icons, cur_path.as_deref(), doc_dirty, !loaded.done, opening, &mut actions);
    });
    tabstrip::ask_close(&ctx, &mut actions);
    let top_r = tabs_r;

    // status line
    let status_r = egui::Panel::bottom("status").exact_size(26.0).frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(10, 0))).show(&mut root, |ui| {
        ui.horizontal_centered(|ui| {
            if !loaded.done {
                let p = loader.prog.lock().unwrap().clone();
                ui.spinner();
                ui.label(theme::dim(format!("Загрузка карты: {} {}/{} — {:.0} с", p.stage, p.done, p.total, loader.started.elapsed().as_secs_f32())));
                return;
            }
            if let Some(e) = &loaded.error {
                ui.colored_label(theme::ERROR, format!("Карта не загрузилась: {}", crate::log::ru(e)));
                return;
            }
            // the right side first: the hint takes what is left and is cut short there, not under it
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let fps = diag.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()).unwrap_or(0.0);
                if !simple {
                    // constant width so changing proportional digits do not shift the items left of it
                    let key = egui::Id::new(("status_fps_w", ui.ctx().pixels_per_point().to_bits(), crate::lang::en()));
                    let w = ui.ctx().data(|d| d.get_temp::<f32>(key)).unwrap_or_else(|| {
                        let font = egui::FontId::proportional(12.0);
                        let w = (0u32..=9).map(|d| ui.painter().layout_no_wrap(format!("{:03} к/с", d * 111), font.clone(), theme::TEXT_FAINT).size().x).fold(0.0f32, f32::max).ceil();
                        ui.ctx().data_mut(|d| d.insert_temp(key, w));
                        w
                    });
                    ui.allocate_ui_with_layout(egui::vec2(w, ui.available_height()), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(theme::faint(format!("{fps:.0} к/с")));
                        let rem = ui.available_width();
                        if rem > 0.0 {
                            ui.allocate_space(egui::vec2(rem, 0.0));
                        }
                    });
                }
                if let Some(t) = autosave.last_written {
                    ui.label(theme::faint(format!("автокопия {} мин назад", t.elapsed().as_secs() / 60)));
                }
                crate::limits::status_chip(ui);
                if let Some(port) = cli.control_port.filter(|_| !simple) {
                    ui.label(theme::faint(format!("порт {port}")));
                }
                start::mode_badge(ui, &session);
                if has_sel {
                    ui.label(theme::dim(format!("выбрано {}", sel.ids.len())));
                }
                if let Some(m) = &actions.last_ui {
                    ui.label(egui::RichText::new(m.as_str()).color(theme::ACCENT).size(12.5));
                }
                explain::status(ui, &u.icons, &explain, &mut actions);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if let Some(j) = actions.job_label() {
                        ui.spinner();
                        ui.add(egui::Label::new(theme::dim(j)).truncate());
                    } else if explain.note.is_none() {
                        let (name, hint) = if u.tool == Tool::Vertex && u.grips.slope { ("Скат", "Зажмите {mouse:left} на верхнем ребре или углу и тяните вверх или вниз; Alt — по земле") } else { u.tool.hint() };
                        ui.label(egui::RichText::new(name).size(12.5));
                        let smart = u.hd.drag_hint.clone().or_else(|| extra::hint(u, sel.ids.len(), finder.active(), &settings, view.mode));
                        ui.add(egui::Label::new(theme::faint(cmds::fill(&smart.unwrap_or_else(|| hint.to_string())))).truncate());
                    }
                });
            });
        });
    });

    u.extra.marks.insert("status", status_r.response.rect);
    theme::set_work_rect(egui::Rect::from_x_y_ranges(ctx.content_rect().x_range(), top_r.response.rect.bottom()..=status_r.response.rect.top()));
    textaudit::set_screen(ctx.content_rect(), theme::zoom(&ctx));

    // tool strip
    let tools_r = egui::Panel::left("tools").exact_size(if simple { 88.0 } else { 78.0 }).resizable(false).frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(0, 6))).show(&mut root, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let t = u.tool.clone();
            let set = &u.icons;
            let to_catalog = false;
            let mut run: Vec<Cmd> = Vec::new();
            let st = &*settings;
            let tip = |c: Cmd, more: &str| if more.is_empty() { cmds::tip(c, st) } else { cmds::fill(&format!("{}\n{more}", cmds::tip(c, st))) };
            let same = |a: &Tool| match (a, &t) {
                (Tool::Place(_), Tool::Place(_)) => true,
                (a, b) => a == b,
            };
            let mode = toolgroups::mode_now(&t, u.terrain.brush, build_ui.kind, u.shape.hole);
            u.tg.follow(&t, mode);
            if let Some(g) = u.tg.req.take() {
                u.tg.press(g, &mut run);
            }
            let groups: Vec<toolgroups::Group> = toolgroups::Group::ALL.into_iter().filter(|g| toolgroups::of(*g).next().is_some()).collect();
            // in a work mode the strip holds that mode's tools themselves instead of the groups
            let work = view.mode;
            let in_mode = work != crate::modes::Mode::All;
            let strip_n = if in_mode { modebar::tile_count(work, simple, u.mode_more) } else { groups.len() };
            // a short window or a large interface: the tiles shrink, down to icons only, so that Save and
            // Build stay on screen instead of scrolling away
            let tiles = if simple {
                1 + strip_n + 1 + st.pinned.iter().filter(|id| cmds::by_id(id).is_some()).count() + 4 + 1
            } else {
                1 + strip_n + 4
            };
            let fixed = 2.0 * 9.0 + 4.0;
            let fit = (ui.available_height() - fixed) / tiles as f32 - 2.0;
            let h = fit.min(if simple { 58.0 } else { 50.0 }).max(30.0).floor();
            // Undo, Save and Build below always keep their place; the tools above scroll when they do not fit
            let bottom_h = (4 + simple as usize) as f32 * (h + 2.0) + if simple { 3.0 } else { 2.0 } * 9.0 + 4.0;
            let tools_h = (ui.available_height() - bottom_h).max(h);
            egui::ScrollArea::vertical().id_salt("strip_tools").max_height(tools_h).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let (label, tip) = if simple {
                    ("Двигать", tip(Cmd::ToolSelect, "{mouse:left} — выбрать, {mouse:drag} по вещи — двигать по земле.\nShift — по прямой, Alt — выше/ниже, Ctrl — без привязки"))
                } else {
                    ("Выбор", tip(Cmd::ToolSelect, "{mouse:left} — выбрать, {mouse:drag} по вещи — двигать; рамка — несколько; {mouse:right} — меню"))
                };
                let before = ui.cursor().min;
                u.extra.marks.insert("tile:select", egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h)));
                if theme::tool_tile_key(ui, set, if simple { Icon::Move } else { Icon::Select }, label, &tip, t == Tool::Select, true, h, keycap::cmd(Cmd::ToolSelect).as_deref()) {
                    run.push(Cmd::ToolSelect);
                }
                theme::rule(ui);
                if in_mode {
                    // the frame cut-out has no row of its own: it lights «Проём / вырез»
                    let row = toolgroups::holding(&t, mode).map(|d| d.id).or(matches!(t, Tool::Cutout | Tool::ModelCut).then_some("tool.cut"));
                    modebar::strip(ui, set, work, simple, &mut u.mode_more, row, h, ready, &mut run, &mut u.tg.mode_req);
                } else {
                    for g in &groups {
                        if toolgroups::tile(ui, &mut u.tg, set, *g, st, h) {
                            u.tg.press(*g, &mut run);
                        }
                    }
                }
                if simple {
                    theme::rule(ui);
                    if theme::tool_tile_key(ui, set, Icon::Delete, "Удалить", &cmds::tip(Cmd::Delete, st), false, has_sel || brush_count > 0 || crate::groundsel::shown(ui.ctx()), h, keycap::cmd(Cmd::Delete).as_deref()) {
                        run.push(Cmd::Delete);
                    }
                    for id in &st.pinned {
                        let Some(d) = cmds::by_id(id) else { continue };
                        let label = more::short(d.cmd).unwrap_or(d.label);
                        // «Отверстие» and «Вырезать форму» are one tool in two modes: the row held tells them apart
                        let active = match toolgroups::holding(&t, mode) {
                            Some(h) => h.cmd == d.cmd,
                            None => more::tool_of(d.cmd).is_some_and(|tl| same(&tl)),
                        };
                        // dimmed, without its key, while it has nothing to work on
                        let n = if cmds::brush_verb(d.cmd) { sel.ids.len() + brush_count } else { sel.ids.len() };
                        let props = ed.as_ref().map_or(0, |e| sel.ids.iter().filter(|id| e.doc.get(**id).and_then(crate::scene::prop_model).is_some()).count());
                        let ok = cmds::enabled(d.cmd, ready, n, props);
                        if theme::tool_tile_key(ui, set, d.icon, label, &cmds::tip(d.cmd, st), active, ok, h, keycap::cmd(d.cmd).as_deref()) {
                            run.push(d.cmd);
                        }
                    }
                }
            });
            ui.add_space(4.0);
            theme::rule(ui);
            let undo_tip = hist.undo.last().map(|g| format!("Отменить: {} ({})", g.label, cmds::keys_text(Cmd::Undo, st))).unwrap_or_else(|| "Нечего отменять".into());
            if theme::tool_tile_key(ui, set, Icon::Undo, "Отменить", &undo_tip, false, !hist.undo.is_empty(), h, keycap::cmd(Cmd::Undo).as_deref()) {
                actions.push(Action::Undo);
            }
            let redo_tip = hist.redo.last().map(|g| format!("Вернуть: {} ({})", g.label, cmds::keys_text(Cmd::Redo, st))).unwrap_or_else(|| "Нечего возвращать".into());
            if theme::tool_tile_key(ui, set, Icon::Redo, "Вернуть", &redo_tip, false, !hist.redo.is_empty(), h, keycap::cmd(Cmd::Redo).as_deref()) {
                actions.push(Action::Redo);
            }
            theme::rule(ui);
            // lit while there is something to save; a snapshot or a scan running does not grey it out
            let save_tip = if dirty { format!("{}: есть несохранённые правки", cmds::tip(Cmd::Save, st)) } else { format!("{}: всё сохранено", cmds::tip(Cmd::Save, st)) };
            if theme::tool_tile_key(ui, set, Icon::Save, "Сохранить", &save_tip, dirty, ready && !actions.saving(), h, keycap::cmd(Cmd::Save).as_deref()) {
                actions.push(Action::Save { path: None });
            }
            let building = actions.build.as_ref().map(|b| !b.proc.done()).unwrap_or(false) || crate::buildjob::busy();
            if theme::tool_tile_key(ui, set, Icon::Build, "Собрать", &format!("{}: черновик, область или полная сборка", cmds::tip(Cmd::Build, st)), building, ready, h, keycap::cmd(Cmd::Build).as_deref()) {
                crate::buildjob::open_dialog();
            }
            let mut more_click = false;
            if simple {
                theme::rule(ui);
                let np = problems.items.iter().filter(|p| !problems.off.contains(&p.kind) && (!simple || ents.mine.contains(&p.id))).count();
                let before = ui.cursor().min;
                if theme::tool_tile_sized(ui, set, Icon::More, "Ещё", &crate::cmds::fill("Ещё инструменты: свет, кисти, линейка, проверки\n{key:view.palette} — найти любую команду словами"), u.more_open, true, h) {
                    more_click = true;
                }
                let tile = egui::Rect::from_min_size(before, egui::vec2(ui.available_width(), h));
                u.extra.marks.insert("more", tile);
                if np > 0 {
                    more::quiet_dot(ui.painter(), tile.center_top() + egui::vec2(17.0, 9.0));
                }
            }
            if more_click {
                u.more_open = !u.more_open;
            }
            u.extra.cmds.extend(run);
            if to_catalog {
                u.tab = Tab::Browser;
                u.browser.source = browser::Source::Catalog;
            }
        });
    });

    u.extra.marks.insert("tools", tools_r.response.rect);
    theme::mark(&ctx, "strip", tools_r.response.rect);
    // panels over the map step back while the pointer is elsewhere; a lesson step keeps them up, since it may
    // point into them
    fade::set_driven(cli.control_port.is_some());
    let fade_on = fade::on(settings.fade_panels);
    let fade_hold = crate::lessons::pointing(&ctx);
    {
        let mut run = Vec::new();
        let mode = toolgroups::mode_now(&u.tool, u.terrain.brush, build_ui.kind, u.shape.hole);
        let row = if view.mode == crate::modes::Mode::All {
            // the column stays over the 3D view: over the right panel it covered the card under it
            let right = u.view_rect.map(|r| r.max.x / u.zoom.max(0.1)).unwrap_or(theme::work_rect().right());
            let alpha = fade::opacity(&ctx, fade::TOOLS, fade_on, fade_hold);
            let r = toolgroups::row(&ctx, &mut u.tg, &u.icons, &u.tool, mode, tools_r.response.rect, right, simple, ready, &settings, alpha, &mut run);
            fade::drawn(&ctx, fade::TOOLS, r);
            r
        } else {
            // no group rows in a mode; «Свет и мир» keeps the light bar beside the strip
            let world_mode = view.mode == crate::modes::Mode::World;
            u.tg.light_at = world_mode.then(|| egui::pos2(tools_r.response.rect.right() + 4.0, tools_r.response.rect.top() + 6.0));
            u.tg.light_row = None;
            fade::drawn(&ctx, fade::TOOLS, None);
            None
        };
        u.extra.cmds.extend(run);
        // the step of moving and turning, under the tool row; with «Двигать» only once something is picked
        let steps = match u.tool {
            Tool::Move | Tool::Rotate => true,
            Tool::Select => has_sel || brush_count > 0,
            _ => false,
        };
        if steps && ready {
            // in «Свет и мир» the light bar stands where the row would: the strip goes under it
            let light_bar = (view.mode == crate::modes::Mode::World).then(|| ctx.memory(|m| m.area_rect(egui::Id::new("light_bar")))).flatten();
            // beside a tool column (under it would be far down the screen), unless the light bar has that place
            let at = match row {
                Some(r) if u.tg.light_at.is_none() => egui::pos2(r.right() + 4.0, r.top()),
                _ => {
                    let top = row.or(light_bar).map(|r| r.bottom() + 4.0).or_else(|| u.extra.marks.get("tile:select").map(|r| r.top())).unwrap_or(tools_r.response.rect.top() + 8.0);
                    egui::pos2(tools_r.response.rect.right() + 4.0, top)
                }
            };
            let mut out = Vec::new();
            toolgroups::step_strip(&ctx, at, u.tool == Tool::Rotate, &view, brush_count > 0 && (u.tool == Tool::Rotate || !has_sel), &settings, &mut out);
            for a in out {
                actions.push(a);
            }
        }
    }

    // right panel
    let side_alpha = fade::opacity(&ctx, fade::SIDE, fade_on, fade_hold);
    let side_r = egui::Panel::right("side").default_size(372.0).size_range(300.0..=(ctx.content_rect().width() - 400.0).clamp(300.0, 760.0)).resizable(true).frame(egui::Frame::new().fill(fade::fill(theme::PANEL, side_alpha)).inner_margin(egui::Margin::same(10))).show(&mut root, |ui| {
        ui.set_opacity(side_alpha);
        let props = if has_sel { format!("Свойства · {}", sel.ids.len()) } else { "Свойства".into() };
        if view.mode == crate::modes::Mode::Opt {
            let cur = if u.tab == Tab::Opt { 0 } else { 1 };
            if let Some(k) = theme::segmented(ui, &u.icons, &[(Icon::Heavy, "Оптимизация", "Что нагружает карту и лимиты"), (Icon::Props, &props, "Карточка выбранного")], cur) {
                u.tab = [Tab::Opt, Tab::Props][k];
            }
        } else {
            if u.tab == Tab::Opt {
                u.tab = Tab::Props;
            }
            let cur = match u.tab {
                Tab::Browser => 0,
                Tab::Props | Tab::Opt => 1,
                Tab::World => 2,
            };
            if let Some(k) = theme::segmented(ui, &u.icons, &[(Icon::Place, "Вещи", "Каталог и то, что стоит на карте"), (Icon::Props, &props, "Карточка выбранного"), (Icon::World, "Мир", "Ночь, луна, туман и небо всей карты")], cur) {
                u.tab = [Tab::Browser, Tab::Props, Tab::World][k];
            }
        }
        if let Some(r) = theme::marked(ui.ctx(), "seg:Мир") {
            theme::mark(ui.ctx(), "tab:world", r);
        }
        world_ui.open = u.tab == Tab::World;
        ui.add_space(6.0);
        // on a short window (a large interface) the tool card in hand takes the room it needs first and scrolls only
        // past it; the catalogue under it gives way down to its search line. Above 640 points nothing changes.
        let room = ui.available_height();
        // the plants card scrolls by itself
        let short = ui.ctx().content_rect().height() <= 640.0 && u.tool != Tool::Foliage;
        // room is kept for what follows the options: the catalogue under «Вещи», the world's settings under «Мир»,
        // the selection's short card under «Свойства»; with nothing picked there the options (the ruler's
        // measurements, a cut's buttons) get the whole panel
        let card_under = has_sel || brush_view.is_some_and(|v| v.count > 0);
        let below = match u.tab {
            Tab::Browser => 400.0,
            Tab::World => 160.0,
            _ if card_under => 160.0,
            _ => 0.0,
        };
        // a tall window lays a selection's card out as it always was; otherwise the options scroll once they reach
        // the room kept below them
        let bottom = if !short && card_under { f32::INFINITY } else { ui.cursor().top() + (room - below).max(120.0) };
        theme::fit_scroll(ui, "tool_options", bottom, |ui| tool_options(ui, u, &figs, &mut actions, catalog.as_deref_mut(), &tex));
        if let (Tool::Thing, Some(lib)) = (&u.tool, lib.as_deref()) {
            let frame = prop::frame();
            let playing = sounds.playing.as_ref().map(|p| p.0.clone());
            let h = (ui.available_height() * 0.62).max(220.0);
            let out = egui::ScrollArea::vertical().id_salt("thing_panel").max_height(h).show(ui, |ui| frame.show(ui, |ui| things::tool_panel(ui, u, &mut actions, &lib.vfs, playing.as_deref())));
            theme::mark(ui.ctx(), "thing:panel", out.inner_rect);
        }
        if let Tool::Prefab(_) = &u.tool {
            let can_save = !sel.ids.is_empty() || brush_view.is_some_and(|v| v.count > 0);
            let h = (ui.available_height() * 0.62).max(220.0);
            let out = egui::ScrollArea::vertical().id_salt("prefab_panel").max_height(h).show(ui, |ui| prop::frame().show(ui, |ui| prefabs::tool_panel(ui, u, &mut actions, can_save)));
            theme::mark(ui.ctx(), "prefab:panel", out.inner_rect);
        }
        prefabs::dialog(ui.ctx(), u, &mut actions);
        things::cursor_hint(ui.ctx(), u);
        if u.tool == Tool::Block {
            // «Надпись» with a plate is taller than a 900-high window: the card scrolls inside the panel, and keeps
            // room for the selection's card under it
            let card_below = has_sel || brush_view.is_some_and(|v| v.count > 0);
            let h = (ui.available_height() * if card_below { 0.62 } else { 1.0 }).max(220.0);
            let key = egui::Id::new("block_panel");
            let from = theme::marks_made(ui.ctx());
            let out = theme::lesson_offset(ui.ctx(), key, egui::ScrollArea::vertical().id_salt(key).max_height(h)).show(ui, |ui| {
                prop::frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    block_panel(ui, u, &mut face_ui, lib.as_deref().map(|l| &l.vfs));
                })
            });
            theme::lesson_sight(ui.ctx(), key, from, out.inner_rect, out.state.offset.y, out.content_size.y);
            theme::mark(ui.ctx(), "block:panel", out.inner_rect);
            ui.add_space(6.0);
        }
        if let (Tool::Decal, Some(lib)) = (&u.tool, lib.as_deref()) {
            theme::fit_scroll(ui, "decal_card", bottom, |ui| decal::card(ui, u, &mut face_ui, &lib.vfs, &mut actions));
        }
        if u.tool == Tool::Build {
            build_ui.expert = !u.simple;
            if build_ui.kind == crate::build::Kind::Opening {
                cutpick::bar(ui, u, build_ui.kind);
            }
            prop::scroll(ui, "build", "build:view", |ui| build::card(ui, &u.icons, &mut build_ui, &mut face_ui, lib.as_deref().map(|l| &l.vfs), &mut actions));
            if std::mem::take(&mut build_ui.want_ladder) {
                actions.tool_req = Some(ToolReq::Ladder);
            }
            return;
        }
        if u.tool == Tool::Faces {
            if let Some(lib) = lib.as_deref() {
                prop::scroll(ui, "faces", "faces:view", |ui| crate::faces::card(ui, &u.icons, &mut actions, &face_view, &mut face_ui, &lib.vfs));
            }
            return;
        }
        match u.tab {
            Tab::Browser => browser::panel(ui, u, &mut actions, catalog.as_deref_mut(), &tex, ed.as_deref(), &ents, &sel),
            Tab::Props => card::panel(
                ui,
                u,
                &mut actions,
                card::CardCtx { ed: ed.as_deref(), sel: &sel, view: &view, lib: lib.as_deref(), groups: &groups, clip: &clip, cat: catalog.as_deref_mut(), tex: &tex, sounds: &mut sounds, brush: brush_view },
            ),
            Tab::World => crate::world_ui::panel(ui, &mut world_ui, ed.as_deref(), lib.as_deref(), &mut actions, &sel, &mut sounds, listen.as_deref()),
            Tab::Opt => {
                let rev = ed.as_deref().map_or((0, 0), |e| (e.doc.epoch, e.revision));
                let u = &mut *u;
                optpanel::panel(ui, &settings, ready, &mut u.extra.cmds, &mut actions, rev, &u.icons, &cordon_ui)
            }
        }
    });

    u.extra.marks.insert("side", side_r.response.rect);
    theme::mark(&ctx, "side", side_r.response.rect);
    fade::drawn(&ctx, fade::SIDE, Some(side_r.response.rect));
    let view_rect = root.available_rect_before_wrap();
    u.extra.marks.insert("view", view_rect);
    theme::set_view_rect(view_rect);
    theme::mark(&ctx, "view", view_rect);
    if actions.last_ui != u.toast_src {
        u.toast_src = actions.last_ui.clone();
        // plain confirmations stay in the status line; a refusal is easy to miss there
        // nor said twice: once by the pointer is enough
        let by_pointer = |m: &String| u.mode_note.as_ref().is_some_and(|n| m.ends_with(&n.text));
        if let Some(m) = actions.last_ui.as_ref().filter(|m| *m != "Готово" && !m.starts_with("Снимок сохранён") && !by_pointer(m)) {
            u.toast = Some((m.clone(), std::time::Instant::now()));
        }
    }
    // the working-copy save waits for edits.py for seconds: say so for as long as it runs
    const SAVING: &str = "Сохраняю… записываю правки";
    if actions.saving() {
        u.toast = Some((SAVING.into(), std::time::Instant::now()));
    } else if u.toast.as_ref().is_some_and(|t| t.0 == SAVING) {
        u.toast = None;
    }
    if let Some((m, t)) = &u.toast {
        let age = t.elapsed().as_secs_f32();
        if age > 4.0 {
            u.toast = None;
        } else {
            ctx.request_repaint();
            let alpha = ((4.0 - age) / 0.5).clamp(0.0, 1.0);
            let galley = toast_galley(&ctx, m, view_rect, theme::TEXT.gamma_multiply(alpha));
            let rows = galley.rows.len();
            let at = toast_at(&ctx, view_rect, galley.size() + 2.0 * TOAST_MARGIN + egui::vec2(2.0, 2.0));
            egui::Area::new(egui::Id::new("toast")).order(egui::Order::Foreground).interactable(false).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(at).show(&ctx, |ui| {
                let margin = egui::Margin::symmetric(TOAST_MARGIN.x as i8, TOAST_MARGIN.y as i8);
                let f = egui::Frame::new().fill(theme::OVER_VIEW.gamma_multiply(alpha)).stroke(egui::Stroke::new(1.0, theme::ACCENT.gamma_multiply(alpha))).corner_radius(6).inner_margin(margin).show(ui, |ui| {
                    let r = ui.add(egui::Label::new(galley).wrap_mode(egui::TextWrapMode::Extend));
                    theme::mark(ui.ctx(), "toast", r.rect);
                });
                theme::mark(ui.ctx(), "toast:frame", f.response.rect);
            });
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("toast_rows"), rows));
        }
    }
    modebar::note(&ctx, u, view_rect);
    // hidden things leave no trace in the view: the chip keeps them findable
    if ready {
        hidden_ui::show(&ctx, u, &mut actions, view_rect, hide_steps, &view, brush_hidden, &tex, &settings);
    }
    u.view_rect = Some(egui::Rect::from_min_max((view_rect.min.to_vec2() * zoom).to_pos2(), (view_rect.max.to_vec2() * zoom).to_pos2()));
    u.zoom = zoom;

    // placing given up (Esc, another tool): the large catalogue it was taken from comes back
    if u.browser.big_back && !matches!(u.tool, Tool::Place(_)) {
        u.browser.big_back = false;
        u.browser.big = true;
        // the panel follows the tool to the card; the large catalogue lives over the catalogue
        u.tab = Tab::Browser;
        u.browser.source = browser::Source::Catalog;
    }
    // the large catalogue covers the view while the catalogue is the panel in front
    if u.browser.big && !(ready && u.tab == Tab::Browser && u.browser.source == browser::Source::Catalog && !matches!(u.tool, Tool::Build | Tool::Faces)) {
        u.browser.big = false;
    }
    if u.browser.big {
        // Esc typed in its search field; one taken by the keys above or by the command search over it is not its
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !u.esc_done && u.extra.palette.is_none() && u.extra.ctx.is_none() {
            u.browser.big = false;
        } else {
            browser::big_catalog(&ctx, u, &mut actions, catalog.as_deref_mut(), &tex, &sel, view_rect, &mut settings);
        }
    }
    let big = u.browser.big;

    // markers, sprites and the ruler's label over the 3D view
    let mut measure_report = None;
    if let (Ok((cam, gt)), Some(ed), false) = (cam_q.single(), ed.as_ref(), big) {
        overlay::draw_markers(&ctx, u, view_rect, cam, gt, ed, &ents, &view, &sel, &settings, lib.as_deref(), lit.mode != crate::lit::Mode::Flat);
        hidden_ui::ghosts(&ctx, u, view_rect, cam, gt, &ents, &view, hide_steps);
        foreign::outlines(&ctx, u, view_rect, cam, gt, &view);
        {
            // every finished measurement keeps its words; the one being taken follows the pointer
            let live = (u.tool == Tool::Measure).then(|| u.measure.0.and_then(|a| u.measure.1.or(u.hit.map(|h| h.0)).map(|b| (a, b)))).flatten();
            let cursor = u.cursor.map(|c| egui::pos2(c.x / zoom, c.y / zoom));
            let all: Vec<(bool, Vec3, Vec3)> = u.measures.iter().map(|(a, b)| (true, *a, *b)).chain(live.map(|(a, b)| (false, a, b))).collect();
            let mut report = Vec::new();
            for (k, (done, a, b)) in all.into_iter().enumerate() {
                let src3 = |v: Vec3| to_source(v).map(|x| x as f64);
                let txt = linelabel::words(src3(a), src3(b), None);
                let mut at = None;
                if let Ok(sp) = cam.world_to_viewport(gt, (a + b) * 0.5) {
                    let col = if done { egui::Color32::from_rgb(255, 240, 150) } else { egui::Color32::WHITE };
                    let r = linelabel::paint(&ctx, "measure", egui::pos2(sp.x / zoom, sp.y / zoom - 18.0), txt.clone(), col, cursor);
                    theme::mark(&ctx, format!("measure:label:{k}"), r);
                    at = Some([r.center().x, r.center().y]);
                }
                report.push(serde_json::json!({"a": to_source(a), "b": to_source(b), "text": txt, "at": at, "done": done}));
            }
            measure_report = Some((serde_json::json!(report), serde_json::json!(u.measure.0.map(to_source))));
        }
        if let (Tool::Block, Some((lo, hi))) = (&u.tool, u.block_box) {
            let top = Vec3::from_array(crate::scene::to_bevy32([((lo[0] + hi[0]) / 2.0) as f32, ((lo[1] + hi[1]) / 2.0) as f32, hi[2] as f32]));
            if let Ok(sp) = cam.world_to_viewport(gt, top) {
                let n = |x: f64| crate::names::num(x, 0);
                let m = |x: f64| crate::names::num(x / tools::UNITS_PER_M as f64, 1);
                let (w, d, h) = (hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]);
                let mut txt = format!("{} × {} × {} ед.\n{} × {} × {} м", n(w), n(d), n(h), m(w), m(d), m(h));
                if u.block_stuck.iter().any(|s| *s) {
                    txt.push_str("\nприжат к соседнему блоку");
                }
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "block_size".into()));
                let g = painter.layout_no_wrap(txt, egui::FontId::proportional(14.0), egui::Color32::from_rgb(190, 230, 255));
                let rr = egui::Rect::from_center_size(egui::pos2(sp.x / zoom, sp.y / zoom - 30.0), g.size() + egui::vec2(12.0, 8.0));
                theme::over_view_box(&painter, rr, 4.0);
                painter.galley(rr.min + egui::vec2(6.0, 4.0), g, egui::Color32::WHITE);
                theme::mark(&ctx, "block:size", rr);
            }
        }
        u.lift.follow_map(loaded.at);
        lift::overlay(&ctx, u, view_rect, settings.hints);
        crate::cordon::overlay(&ctx, &cordon_ui, view_rect, zoom);
        keypanel::paint(&ctx, u, &mut settings, view_rect);
        if let Some(c) = u.cursor.filter(|_| !cordon_ui.edit) {
            let cp = egui::pos2(c.x / zoom, c.y / zoom);
            if view_rect.contains(cp) {
                overlay::hover_label(&ctx, u, ed, catalog.as_deref(), cp);
            }
        }
        if let Some(id) = overlay::pick_list(&ctx, u, ed, catalog.as_deref()) {
            actions.push(select_one(Some(id), false));
        }
        extra::beacons(&ctx, u, &finder, &ents, cam, gt, view_rect);
        mech::zone_marks(&ctx, u, cam, gt, view_rect, view.zones_quiet());
        if settings.problem_marks {
            extra::problem_marks(&ctx, u, &problems, &ents, cam, gt, view_rect, settings.marker_range.max(3000.0), simple);
        }
        extra::problem_preview(&ctx, u, &problems, &ents, cam, gt, view_rect);
        u.extra.problem_hover = None;
        extra::problem_callout(&ctx, u, &problems, &ents, &sel, &mut settings, &mut actions, cam, gt, view_rect);
        let mut cx = extra::Cx {
            actions: &mut actions,
            ed,
            sel: &sel,
            ents: &ents,
            view: &view,
            hist: &hist,
            lib: lib.as_deref(),
            cat: catalog.as_deref(),
            settings: &mut settings,
            finder: &finder,
            problems: &problems,
            places: &places,
            clip: !clip.is_empty(),
            groups: &groups,
            brush: brush_view,
        };
        handles::paint(&ctx, &mut u.hd, zoom, view_rect);
        crate::stick::paint(&ctx);
        if matches!(u.tool, Tool::Select | Tool::Move | Tool::Vertex) && !u.hd.dragging() {
            grips::paint(&ctx, &u.grips, zoom, view_rect);
        }
        // the bars edit what is picked; over an area being drawn, a thing edited by its points or in «Оптимизация»
        // they only cover the view
        let area_tool = view.mode == crate::modes::Mode::Opt
            || cordon_ui.edit
            || shape_draw.as_ref().is_some_and(|d| d.armed || d.sel.is_some())
            || water_draw.as_ref().is_some_and(|w| w.armed)
            || ground_draw.as_ref().is_some_and(|g| g.armed);
        if !area_tool {
            extra::float_bar(&ctx, u, &mut cx, cam, gt, view_rect);
            extra::brush_bar(&ctx, u, &mut cx, cam, gt, view_rect);
        }
        extra::brush_ask(&ctx, &mut cx, view_rect);
        extra::context_menu(&ctx, u, &mut cx);
        let s = &*cx.settings;
        extra::finder_bar(&ctx, u, &finder, cx.actions, s, view_rect);
    }

    // the selection frame and its count
    if let (Some(p0), Some(p1), Tool::Select | Tool::Move, Some(frame::Over::View)) = (u.press, u.cursor, &u.tool, u.frame.over) {
        if p0.distance(p1) >= 5.0 {
            let r = egui::Rect::from_two_pos(egui::pos2(p0.x / zoom, p0.y / zoom), egui::pos2(p1.x / zoom, p1.y / zoom));
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "box".into())).with_clip_rect(view_rect);
            frame::paint(&painter, r, &u.frame);
        }
    }

    // the map from above, and the 2D top view, which lays the same picture under its boxes:
    // nothing to show, or the cached picture predates the map file: draw once, the old one stays on show
    if (mm.show || u.extra.ortho.get(ortho::Axis::Top).on) && ready && (mm.image.is_none() || mm.outdated) && !mm.busy && !mm.queued && mm.error.is_none() {
        actions.push(Action::Minimap { show: None, refresh: true, path: None });
        mm.queued = true;
    }
    if mm.show {
        let mut open = true;
        egui::Window::new("Карта сверху").constrain_to(crate::ui::theme::work_rect()).open(&mut open).default_size(theme::fit_size([560.0, 560.0])).resizable(true).default_pos(view_rect.left_top() + egui::vec2(12.0, 12.0)).show(&ctx, |ui| {
            ui.horizontal(|ui| {
                if mm.busy || mm.queued {
                    ui.spinner();
                    ui.label(if mm.image.is_some() { "рисую заново…" } else { "рисую…" });
                } else if let Some(e) = mm.error.clone() {
                    ui.colored_label(theme::WARN, format!("Не нарисовалась: {e}"));
                    if ui.button("Ещё раз").clicked() {
                        mm.error = None;
                        actions.push(Action::Minimap { show: None, refresh: true, path: None });
                        mm.queued = true;
                    }
                } else if mm.stale(rev) {
                    let b = ui.button("Перерисовать");
                    theme::mark(ui.ctx(), "mm:redraw", b.rect);
                    if b.clicked() {
                        actions.push(Action::Minimap { show: None, refresh: true, path: None });
                    }
                    ui.colored_label(theme::WARN, "картинка устарела — карту меняли");
                } else if ui.button("Перерисовать").clicked() {
                    actions.push(Action::Minimap { show: None, refresh: true, path: None });
                }
                if !mm.stale(rev) || mm.busy || mm.queued {
                    ui.label(kb(&cmds::fill("{mouse:left} — перелететь туда · Esc — закрыть")));
                }
            });
            let (Some(tid), false) = (mm_tex, mm.size.0 == 0) else { return };
            let avail = ui.available_size();
            let aspect = mm.size.1 as f32 / mm.size.0 as f32;
            let w = avail.x.min(avail.y.max(120.0) / aspect).max(120.0);
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, w * aspect), egui::Sense::click());
            let p = ui.painter_at(rect);
            p.image(tid, rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            let to_px = |x: f32, y: f32| {
                let (a, b) = minimap::to_picture(&mm, x, y);
                rect.min + egui::vec2(a * rect.width(), b * rect.height())
            };
            // names try the four sides of their dot and stay inside the picture; one that fits nowhere free
            // is left to the hover text
            let mut taken: Vec<egui::Rect> = Vec::new();
            let mut unnamed: Vec<(egui::Pos2, &str)> = Vec::new();
            for (key, pos, _) in &places.0 {
                let q = to_px(pos[0], pos[1]);
                p.circle_filled(q, 3.0, egui::Color32::from_rgb(240, 220, 150));
                let name = crate::place_label(key);
                let g = p.layout_no_wrap(name.to_string(), egui::FontId::proportional(12.0), egui::Color32::from_rgb(250, 240, 210));
                let sz = g.size() + egui::vec2(6.0, 2.0);
                let spots = [q + egui::vec2(5.0, -sz.y / 2.0), q + egui::vec2(-5.0 - sz.x, -sz.y / 2.0), q + egui::vec2(-sz.x / 2.0, -5.0 - sz.y), q + egui::vec2(-sz.x / 2.0, 5.0)];
                let free = spots.iter().map(|m| egui::Rect::from_min_size(*m, sz)).find(|r| rect.contains_rect(*r) && !taken.iter().any(|t| t.expand(1.0).intersects(*r)));
                match free {
                    Some(rr) => {
                        p.rect_filled(rr, 3.0, egui::Color32::from_black_alpha(150));
                        p.galley(rr.min + egui::vec2(3.0, 1.0), g, egui::Color32::WHITE);
                        taken.push(rr);
                    }
                    None => unnamed.push((q, name)),
                }
            }
            if let Ok((_, gt)) = cam_q.single() {
                let s = to_source(gt.translation());
                let q = to_px(s[0], s[1]);
                let yaw = ctl.yaw;
                // camera yaw 0 looks along Bevy -z = Source +y = up on the picture
                let dir = egui::vec2(-yaw.sin(), -yaw.cos());
                let n = egui::vec2(-dir.y, dir.x);
                let tip = q + dir * 12.0;
                p.add(egui::Shape::convex_polygon(vec![tip, q - dir * 6.0 + n * 7.0, q - dir * 6.0 - n * 7.0], egui::Color32::from_rgb(255, 90, 60), egui::Stroke::new(1.5, egui::Color32::BLACK)));
            }
            for (k, id) in finder.ids.iter().enumerate().take(4000) {
                if let Some(pi) = ents.pick.get(id) {
                    let o = pi.world_from_local.w_axis.truncate();
                    let q = to_px(o.x, -o.z);
                    let cur = finder.cur == Some(k);
                    p.circle_filled(q, if cur { 5.0 } else { 2.5 }, if cur { egui::Color32::from_rgb(255, 110, 50) } else { egui::Color32::from_rgb(255, 190, 70) });
                }
            }
            if let Some(hp) = resp.hover_pos() {
                let s = minimap::to_source(&mm, (hp.x - rect.min.x) / rect.width(), (hp.y - rect.min.y) / rect.height());
                let near = unnamed.iter().filter(|(q, _)| q.distance(hp) < 10.0).map(|(_, n)| *n).collect::<Vec<_>>().join(", ");
                let lead = if near.is_empty() { String::new() } else { format!("{near}\n") };
                resp.clone().on_hover_text(format!("{lead}{}", cmds::fill(&format!("x {:.0}  y {:.0} · {{mouse:right}} — ещё", s[0], s[1]))));
            }
            resp.context_menu(|ui| {
                let at = ui.ctx().input(|i| i.pointer.press_origin()).unwrap_or(rect.center());
                let s = minimap::to_source(&mm, ((at.x - rect.min.x) / rect.width()).clamp(0.0, 1.0), ((at.y - rect.min.y) / rect.height()).clamp(0.0, 1.0));
                if ui.button("Перелететь сюда").clicked() {
                    actions.push(Action::Goto { x: s[0], y: s[1], height: None });
                    ui.close();
                }
                if ui.button("Открыть здесь 2D-вид сверху").clicked() {
                    u.extra.ortho.set(ortho::Axis::Top, true);
                    let v = &mut u.extra.ortho.v[0];
                    v.follow = false;
                    v.center = (s[0], s[1]);
                    ui.close();
                }
                if finder.active() && ui.button("Закончить поиск").clicked() {
                    actions.push(Action::Where { ids: None, model: None, class: None, step: None, select_all: false, clear: true, exact: false, tag: None, site: None, layer: None, expr: None });
                    ui.close();
                }
            });
            if resp.clicked() {
                if let Some(hp) = resp.interact_pointer_pos() {
                    let s = minimap::to_source(&mm, (hp.x - rect.min.x) / rect.width(), (hp.y - rect.min.y) / rect.height());
                    actions.push(Action::Goto { x: s[0], y: s[1], height: None });
                }
            }
        });
        if !open {
            mm.show = false;
        }
    }

    // windows
    if let Some(r) = &restore {
        let when = if r.age_min == 0 { "меньше минуты назад".to_string() } else { format!("{} назад", crate::names::count(r.age_min as usize, "минуту", "минуты", "минут")) };
        let changes = crate::names::count(r.count(), "изменение", "изменения", "изменений");
        // above the floating bars and the first-steps card: the answer decides what the map is
        egui::Window::new("Несохранённая работа").order(egui::Order::Foreground).constrain_to(crate::ui::theme::work_rect()).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(&ctx, |ui| {
            ui.set_max_width(460.0);
            if r.same {
                ui.label(format!("В прошлый раз редактор закрылся, не сохранив карту. Работа уцелела: {changes}, записано {when}."));
                ui.label(kb("После восстановления карту нужно сохранить как обычно."));
                ui.horizontal_wrapped(|ui| {
                    let yes = ui.button(format!("Восстановить несохранённое ({changes})"));
                    crate::ui::theme::mark(ui.ctx(), "restore:yes", yes.rect);
                    if yes.clicked() {
                        actions.push(Action::Restore { apply: true });
                    }
                    let no = ui.button("Не нужно").on_hover_text("Копия не удаляется: она останется в папке данных редактора");
                    crate::ui::theme::mark(ui.ctx(), "restore:no", no.rect);
                    if no.clicked() {
                        actions.push(Action::Restore { apply: false });
                    }
                });
            } else {
                let what = if r.said > 0 { format!(" ({changes})") } else { String::new() };
                ui.label(format!("Осталась копия несохранённой работы над этой картой{what}, записана {when}. Но сама карта с тех пор изменилась: её сохранили заново или правили в другой программе."));
                ui.label(kb("Поэтому копия не накладывается на карту — так можно было бы потерять новое. Её можно открыть рядом как отдельную карту и перенести нужное."));
                ui.horizontal_wrapped(|ui| {
                    let open = ui.button("Открыть как отдельную карту").on_hover_text("Копия сохранится рядом с картой под новым именем и откроется. Сама карта не изменится");
                    crate::ui::theme::mark(ui.ctx(), "restore:open", open.rect);
                    if open.clicked() {
                        actions.push(Action::Restore { apply: true });
                    }
                    let del = ui.button("Удалить копию");
                    crate::ui::theme::mark(ui.ctx(), "restore:delete", del.rect);
                    if del.clicked() {
                        actions.push(Action::Restore { apply: false });
                    }
                });
            }
        });
    }
    // a clean save is not news worth a window that waits for «Понятно» and outlives the map
    if actions.report.as_ref().is_some_and(|r| !r.error && r.warnings.is_empty() && r.title == "Сохранено") {
        let rep = actions.report.take().unwrap();
        u.toast = Some((if rep.lines.is_empty() { rep.title } else { rep.lines.join(" ") }, std::time::Instant::now()));
    }
    if let Some(rep) = &actions.report {
        let mut close = false;
        egui::Window::new(rep.title.clone()).constrain_to(crate::ui::theme::work_rect()).collapsible(false).resizable(true).default_width(520.0).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(&ctx, |ui| {
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for l in &rep.lines {
                    if rep.error {
                        ui.colored_label(egui::Color32::LIGHT_RED, l);
                    } else {
                        ui.label(l);
                    }
                }
                if !rep.warnings.is_empty() {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("Предупреждения:").strong().color(egui::Color32::from_rgb(230, 170, 80)));
                    for w in &rep.warnings {
                        ui.colored_label(egui::Color32::from_rgb(230, 170, 80), w);
                    }
                }
            });
            let ok = ui.button("Понятно");
            theme::mark(ui.ctx(), "report:ok", ok.rect);
            if ok.clicked() {
                close = true;
            }
        });
        if close {
            actions.report = None;
        }
    }
    let mut clear_build = false;
    if let Some(b) = &actions.build {
        let running = !b.proc.done();
        let code = b.proc.exit();
        let title = if running {
            "Сборка тестовой карты"
        } else if code == Some(0) {
            "Сборка готова"
        } else {
            "Сборка не удалась"
        };
        egui::Window::new(title).constrain_to(crate::ui::theme::work_rect()).collapsible(true).resizable(true).default_width(520.0_f32.min(ctx.content_rect().width() - 380.0).max(240.0)).anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-360.0, -40.0)).show(&ctx, |ui| {
            let lines = b.proc.lines();
            if running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("идёт {:.0} с — можно работать дальше; игровой сервер не трогается", b.started.elapsed().as_secs_f32()));
                });
            } else if code != Some(0) {
                ui.colored_label(egui::Color32::LIGHT_RED, build_failure_ru(&lines, code));
                ui.label(kb(&format!("Карта в игре не обновлена. Журнал редактора: {}", crate::log::path().display())));
            }
            egui::ScrollArea::vertical().max_height(220.0).stick_to_bottom(true).show(ui, |ui| {
                for l in lines.iter().rev().take(200).rev() {
                    let err = l.contains("ОШИБКА") || l.contains("Traceback") || l.contains("Error");
                    if err {
                        ui.colored_label(egui::Color32::LIGHT_RED, l);
                    } else {
                        ui.label(egui::RichText::new(l).size(12.5));
                    }
                }
            });
            if !running && ui.button("Закрыть").clicked() {
                clear_build = true;
            }
        });
    }
    if clear_build {
        actions.build = None;
    }
    if let Some(cat) = catalog.as_deref_mut() {
        browser::tag_window(&ctx, u, cat, &tex);
    }
    if u.settings_open {
        let mut s = settings.clone();
        if windows::settings(&ctx, u, &mut s) {
            u.settings_open = false;
        }
        keybind::apply(&mut u.extra.bind, &mut s);
        if s != *settings {
            *settings = s.clamped();
        }
    }
    if settings.legend && !u.help && windows::legend(&ctx, &u.icons, ed.as_deref(), &ents, view_rect) {
        settings.legend = false;
    }
    if let (Some(ed), true) = (ed.as_deref(), ready) {
        let cam_info = cam_q.single().ok().map(|(_, gt)| ortho::CamInfo { pos: to_source(gt.translation()), dir: gt.forward().as_vec3() });
        let mut cx = extra::Cx {
            actions: &mut actions,
            ed,
            sel: &sel,
            ents: &ents,
            view: &view,
            hist: &hist,
            lib: lib.as_deref(),
            cat: catalog.as_deref(),
            settings: &mut settings,
            finder: &finder,
            problems: &problems,
            places: &places,
            clip: !clip.is_empty(),
            groups: &groups,
            brush: brush_view,
        };
        let mut top = (world_ui.open && world_ui.zones_on).then(|| crate::zones::Top { list: crate::zones::list(ed), picked: crate::zones::selected(ed, &sel), w: &mut world_ui, listen: listen.as_deref() });
        ortho::windows(&ctx, u, &mut cx, cam_info, &mm, mm_tex, brush_boxes.as_deref().map(|b| (b.0.as_slice(), b.1.as_slice())).unwrap_or((&[], &[])), brush_set.as_deref(), view_rect, top.as_mut());
        if collab.viewer() && u.extra.ortho.editing() {
            u.extra.ortho.drop_drags();
            if collab.refuse_viewer() {
                modebar::say_ui(u, crate::collab::client::VIEWER_TEXT.into(), None);
            }
        }
        palette::palette(&ctx, u, &mut cx, ready, palette::More { session: &mut session, wf: start::wf_ok(&paths) });
        let np = problems.items.iter().filter(|p| !problems.off.contains(&p.kind) && (!simple || ents.mine.contains(&p.id))).count();
        more::window(&ctx, u, cx.settings, np);
        if let Some(lib) = lib.as_deref() {
            let project_root = project.as_deref().and_then(|p| p.cur.as_ref()).map(|l| l.content_dir());
            crate::faces::browser(&ctx, &face_view, &mut face_ui, cx.actions, &lib.vfs, collab.viewer(), project_root.as_deref());
            matrow::take(&mut face_ui, cx.actions);
            if u.block_pick {
                if let Some(n) = face_ui.picked.take() {
                    u.block_material = n;
                    u.block_pick = false;
                } else if !face_ui.browser {
                    u.block_pick = false;
                }
            }
            match u.terrain.pick_other {
                Some(false) => {
                    // the window serves one asker at a time: a pick for blocks still open gives way
                    u.block_pick = false;
                    face_ui.picked = None;
                    face_ui.replace_pick = false;
                    face_ui.for_model = false;
                    face_ui.target = true;
                    face_ui.browser = true;
                    u.terrain.pick_other = Some(true);
                }
                Some(true) => {
                    if let Some(n) = face_ui.picked.take() {
                        cx.actions.push(crate::actions::Action::Disp(crate::disp_make::DispReq { op: "paint_add".into(), material: Some(n), ..Default::default() }));
                        u.terrain.pick_other = None;
                    } else if !face_ui.browser {
                        u.terrain.pick_other = None;
                    }
                }
                None => {}
            }
            build::take_pick(&mut build_ui, &mut face_ui);
        }
        extra::history_window(&ctx, u, &mut cx);
        extra::problems_window(&ctx, u, &mut cx, &mut build_ui);
        build::heal_offer(&ctx, &mut build_ui);
        extra::stats_window(&ctx, u, &mut cx);
        extra::confirm_delete(&ctx, u, cx.actions);
    }
    if settings.layers_pinned && !simple && ready {
        let mut open = true;
        crate::ui::theme::fit_window(&ctx, egui::Window::new("Слои").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("layers_pinned")).open(&mut open).resizable(false).collapsible(true).default_pos(view_rect.left_top() + egui::vec2(12.0, 12.0)), egui::Id::new("layers_pinned")).show(&ctx, |ui| {
            layers_list(ui, &view, &ents, &mut actions);
        });
        if !open {
            settings.layers_pinned = false;
        }
    }
    extra::keys_window(&ctx, u, &mut settings);
    browser::kit_window(&ctx, u, &mut actions, catalog.as_deref());
    if u.confirm_exit {
        egui::Modal::new(egui::Id::new("confirm_exit")).show(&ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(egui::RichText::new("Выйти?").strong().size(16.0));
            ui.label("Есть несохранённые изменения.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Сохранить и выйти").color(theme::ACCENT)));
                theme::mark(ui.ctx(), "exit:save", b.rect);
                if b.clicked() {
                    crate::wlog!("выход: сохранить и выйти");
                    actions.push(Action::Save { path: None });
                    actions.quit_after_save = true;
                    u.confirm_exit = false;
                }
                let b = ui.button("Выйти без сохранения");
                theme::mark(ui.ctx(), "exit:discard", b.rect);
                if b.clicked() {
                    crate::wlog!("выход без сохранения");
                    actions.discard_on_exit = true;
                    exit.write(AppExit::Success);
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "exit:cancel", b.rect);
                if b.clicked() {
                    u.confirm_exit = false;
                }
            });
        });
        // a click beside the question does not answer it; Esc is «Отмена»
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            u.confirm_exit = false;
        }
    }

    // what is on screen, for the `ui` command
    if let Some(ed) = ed.as_ref() {
        let cat = catalog.as_deref();
        let titles = |ids: &[u64]| -> Vec<String> { ids.iter().take(12).map(|id| overlay::title(ed, cat, *id)).collect() };
        let stacks: Vec<usize> = u.overlay.badges.iter().map(|b| b.2.len()).collect();
        // built apart: one json! of the whole report runs past the macro recursion limit
        let views = ortho::Axis::ALL.iter().filter(|a| u.extra.ortho.get(**a).on).map(|a| serde_json::json!({"view": a.code(), "drawn": u.extra.ortho.get(*a).drawn, "dots": u.extra.ortho.get(*a).dots, "hover": u.extra.ortho.get(*a).hover, "hover_block": u.extra.ortho.get(*a).hover_block, "scale": u.extra.ortho.get(*a).scale, "center": [u.extra.ortho.get(*a).center.0, u.extra.ortho.get(*a).center.1]})).collect::<Vec<_>>();
        let cat_rows: Vec<serde_json::Value> =
            u.browser.cat_rows.iter().zip(&u.browser.cat_labels).take(24).map(|(p, l)| serde_json::json!({"model": p, "title": l, "cat": cat.and_then(|c| c.item(p)).map(|i| i.cat.clone()), "kind": cat.map(|c| c.tags_of(p).into_iter().find(|t| t.starts_with("kind_"))), "noun": cat.and_then(|c| c.tags.get(p)).map(|a| a.noun.clone()), "pack": cat.and_then(|c| c.item(p)).map(|i| i.pack.clone()), "why": cat.and_then(|c| c.why(p, &u.browser.search))})).collect();
        let brush_card = u.brush_card.take();
        actions.ui_report = serde_json::json!({
            "tab": match u.tab { Tab::Browser => "browser", Tab::World => "world", _ => "props" },
            "tool": format!("{:?}", u.tool),
            "source": if u.browser.source == browser::Source::Catalog { "catalog" } else { "map" },
            "view": u.browser.view.code(),
            "filters": u.browser.filter.on.iter().collect::<Vec<_>>(),
            "settings_open": u.settings_open,
            "help": u.help,
            "legend": settings.legend,
            "more": u.card.more,
            "zoom": zoom,
            "view_rect": u.view_rect.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y]),
            "pointer": u.cursor.map(|p| [p.x, p.y]),
            "over_ui": u.over_ui,
            "handles": u.hd.json(),
            "kit_snap": crate::kit::last_json(),
            "popup_open": egui::Popup::is_any_open(&ctx),
            "replace_mode": u.browser.replace_for,
            "view_rect": u.view_rect.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y]),
            "status_msg": actions.last_ui.clone(),
            "toast": u.toast.as_ref().map(|t| t.0.clone()),
            "kit_for": u.browser.kit_for.clone(),
            "rects": theme::marks_json(&u.extra.rects),
            "hover": titles(&u.overlay.hover),
            "hover_ids": u.overlay.hover.iter().take(12).collect::<Vec<_>>(),
            "pick": u.overlay.pick.as_ref().map(|p| serde_json::json!({"ids": p.ids, "cur": p.cur, "titles": titles(&p.ids)})),
            "cycle": u.overlay.cycle.as_ref().map(|p| serde_json::json!({"ids": p.ids, "cur": p.cur})),
            "markers_drawn": u.overlay.hits.len(),
            "markers": u.overlay.hits.iter().take(300).map(|(id, q, r)| serde_json::json!([id, q.x * zoom, q.y * zoom, r * zoom])).collect::<Vec<_>>(),
            "count_badges": stacks,
            "badge_at": u.overlay.badges.iter().map(|b| [b.0.x * u.zoom, b.0.y * u.zoom]).collect::<Vec<_>>(),
            "playing": sounds.playing.as_ref().map(|p| p.0.clone()),
            "palette": u.extra.palette.as_ref().map(|p| p.query.clone()),
            "menu": u.extra.ctx.as_ref().map(|m| match m.target {
                extra::CtxTarget::Things => serde_json::json!({"target": "things", "at": [m.at.x * zoom, m.at.y * zoom]}),
                extra::CtxTarget::Structure => serde_json::json!({"target": "structure", "at": [m.at.x * zoom, m.at.y * zoom]}),
                extra::CtxTarget::Ground(p) => serde_json::json!({"target": "ground", "at": [m.at.x * zoom, m.at.y * zoom], "point": to_source(p)}),
            }),
            "finder": finder.active().then(|| serde_json::json!({"label": finder.label, "keys": finder.keys, "count": finder.ids.len(), "cur": finder.cur, "sites": u.extra.finder_sites})),
            "problems": problems.items.len(),
            "windows": {"keys": u.extra.keys_open, "stats": u.extra.stats_open, "problems": u.extra.problems_open, "history": u.extra.history_open, "confirm_delete": u.extra.confirm_delete.as_ref().map(|v| v.len())},
            "views": views,
            "bookmarks": u.extra.bookmarks.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
            "variants": u.extra.variants.iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
            "hint": extra::hint(u, sel.ids.len(), finder.active(), &settings, view.mode),
        });
        actions.ui_report["brush_card"] = brush_card.unwrap_or_default();
        actions.ui_report["simple"] = serde_json::json!(u.simple);
        actions.ui_report["steady"] = steady::json();
        // key caps drawn last frame by the mark of their button, and the keys menu rows show
        let pairs = |v: &[(String, String)]| v.iter().map(|(k, t)| (k.clone(), serde_json::Value::from(t.clone()))).collect::<serde_json::Map<String, serde_json::Value>>();
        actions.ui_report["key_caps"] = serde_json::Value::Object(pairs(&u.extra.key_caps));
        actions.ui_report["typing"] = serde_json::json!(u.typing);
        actions.ui_report["toast_rows"] = serde_json::json!(u.toast.as_ref().and_then(|_| ctx.data(|d| d.get_temp::<usize>(egui::Id::new("toast_rows")))));
        // what egui takes the window for, and whether a text field holds the caret
        actions.ui_report["egui_focused"] = serde_json::json!(ctx.input(|i| i.focused));
        actions.ui_report["caret"] = serde_json::json!(ctx.text_edit_focused());
        actions.ui_report["menu_keys"] = serde_json::Value::Object(pairs(&u.extra.menu_keys));
        actions.ui_report["frame"] = u.frame.json();
        actions.ui_report["keys_now"] = keypanel::json(&u.keys_now, settings.keys_panel);
        actions.ui_report["bind"] = keybind::json(&u.extra.bind, &settings);
        actions.ui_report["texts"] = textaudit::report();
        actions.ui_report["ui_scale"] = serde_json::json!(settings.ui_scale);
        geometry_report(&ctx, &mut actions.ui_report);
        let mode = toolgroups::mode_now(&u.tool, u.terrain.brush, build_ui.kind, u.shape.hole);
        actions.ui_report["tool_mode"] = serde_json::json!(mode);
        actions.ui_report["cat_rows"] = serde_json::json!(cat_rows);
        actions.ui_report["block"] = serde_json::json!({"box": u.block_box, "stuck": u.block_stuck, "material": u.block_material, "height": u.block_height, "shape": u.block_shape,
            "round": {"why": u.round.why, "refused": u.round.refused.as_ref().filter(|r| r.1.elapsed().as_secs_f32() < crate::ui::lift::REFUSED_SECS).map(|r| r.0.clone()), "sides": u.round.sides, "arc": u.round.arc, "rings": u.round.rings, "pipe_wall": u.round.pipe_wall, "dome_wall": u.round.dome_wall, "dome_tall": u.round.dome_tall}});
        actions.ui_report["grip_drag"] = serde_json::json!(u.grips.drag.as_ref().map(|d| serde_json::json!({"dist": d.dist, "off": [d.off.x, d.off.y, d.off.z], "refused": d.refused.clone()})));
        actions.ui_report["stick"] = crate::stick::report();
        actions.ui_report["copy_stays"] = crate::kit::stay_json();
        actions.ui_report["lift"] = u.lift.json(&u.tool, u.block_height);
        actions.ui_report["ghost"] = serde_json::json!(u.ghost_origin.map(to_source));
        actions.ui_report["foliage"] = serde_json::json!({"models": u.foliage.models, "preset": u.foliage.preset, "own": u.foliage.own});
        actions.ui_report["thing"] = serde_json::json!({"kind": u.thing.kind, "class": u.thing.class(), "fgd": crate::fgd::current().map(|f| f.list().len()), "sound": u.thing.sound, "ghost": u.thing.ghost.map(|g| to_source(g.0)), "spawn": u.thing.spawn.map(|s| serde_json::json!({"id": s.0, "trouble": s.2.map(|t| t.text())})), "picking": u.thing.picking, "refuse": u.thing.refuse});
        actions.ui_report["prefab"] = prefabs::report(u);
        actions.ui_report["tool_row"] = serde_json::json!(toolgroups::holding(&u.tool, mode).map(|d| d.id));
        actions.ui_report["fade"] = fade::json(&ctx);
        actions.ui_report["group_tools"] = toolgroups::json();
        actions.ui_report["big_catalog"] = serde_json::json!(u.browser.big);
        actions.ui_report["big_back"] = serde_json::json!(u.browser.big_back);
        actions.ui_report["cordon"] = crate::cordon::json(&cordon_ui);
        // the numbers the «Свойства» card shows for the thing it is open on
        actions.ui_report["card_num"] = serde_json::json!({"id": u.num.id, "origin": u.num.origin, "angles": u.num.angles});
        actions.ui_report["ground_grid"] = serde_json::json!({"on": settings.ground_grid, "lines": ggrid.drawn, "spacing_m": ggrid.spacing_m, "area": ggrid.area});
        actions.ui_report["viewbar"] = std::mem::take(&mut u.extra.viewbar);
        actions.ui_report["build_kind"] = serde_json::json!(build_ui.kind.code());
        if let Some((all, first)) = measure_report.take() {
            actions.ui_report["measures"] = all;
            actions.ui_report["measure_first"] = first;
        }
        actions.ui_report["work_mode"] = serde_json::json!(view.mode.def().code);
        actions.ui_report["mode_tools"] = serde_json::json!(if view.mode == crate::modes::Mode::All { Vec::new() } else { crate::modes::tools(view.mode, simple && !u.mode_more).iter().map(|d| d.id).collect::<Vec<_>>() });
        actions.ui_report["mode_note"] = serde_json::json!(u.mode_note.as_ref().map(|n| serde_json::json!({"text": n.text, "go": n.go.map(|m| m.def().code), "at": n.at().map(|p| [p.x, p.y])})));
        actions.ui_report["faces"] = serde_json::json!({"count": face_view.count, "polys": face_view.polys.len(), "hover": face_view.hover.is_some(), "eyedrop": face_view.eyedrop, "paint": face_view.paint.is_some()});
        actions.ui_report["tab"] = serde_json::json!(match u.tab { Tab::Browser => "browser", Tab::Props => "props", Tab::World => "world", Tab::Opt => "opt" });
        actions.ui_report["mat_browser"] = serde_json::json!({"open": face_ui.browser, "query": face_ui.query, "total": face_ui.shown_total, "items": face_ui.shown, "show_archived": face_ui.show_archived, "confirm": face_ui.confirm_kind()});
    }

    let pos = ctx.input(|i| i.pointer.hover_pos());
    u.over_ui = u.browser.big
        || ctx.egui_is_using_pointer()
        || !held_from_world(&ctx)
            && pos
                .map(|p| {
                    !view_rect.contains(p)
                        || ctx.layer_id_at(p).map(|l| l.order != egui::Order::Background).unwrap_or(false)
                })
                .unwrap_or(false);
    // A clicked button or list row keeps egui's keyboard focus: Tab, Space and Enter would then go to it
    // and every shortcut would stay off. Only a text field holds the keyboard.
    typing::end_pass(&ctx);
    if !ctx.text_edit_focused() || std::mem::take(&mut u.focus_drop) {
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
    }
    // a question on screen takes the keys: no hotkey reaches the map behind it
    if !u.settings_open {
        u.extra.bind.stop();
    }
    u.text_typing = ctx.text_edit_focused() && !u.confirm_exit && session.confirm.is_none() && !face_ui.confirm_open();
    // without access the key screen covers the map: no key or click reaches it
    u.typing = ctx.text_edit_focused() || u.confirm_exit || session.confirm.is_some() || u.extra.bind.wait.is_some() || face_ui.confirm_open() || !crate::license::ok();
    if !crate::license::ok() {
        u.over_ui = true;
    }
    // menus, open combo lists and popups only: egui keeps hover hints out of its open-popup memory, so the map's
    // keys still work while a hint is up (ux_tipkeys.py)
    u.popup_open = egui::Popup::is_any_open(&ctx);
    if crate::input::port_only() {
        check_strip(&ctx, theme::view_rect());
    }
    Ok(())
}

/// A thin strip at the bottom of `r` (the 3D view, so it sits just above the status bar and covers none of its
/// text): mouse and keys in a check's window do nothing. Painted only, it takes no clicks and moves nothing.
pub(crate) fn check_strip(ctx: &egui::Context, r: egui::Rect) {
    let r = if r.is_finite() { r } else { ctx.content_rect() };
    let text = "Окно проверки: мышь и клавиатура отключены".to_string();
    // under menus and windows: a large interface brings tall menus down to it
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("check_strip")));
    let g = p.layout_no_wrap(text, egui::FontId::proportional(11.0), egui::Color32::from_gray(20));
    let band = egui::Rect::from_center_size(egui::pos2(r.center().x, r.bottom() - 11.0), g.size() + egui::vec2(16.0, 4.0));
    p.rect_filled(band, 3.0, theme::WARN.gamma_multiply(0.85));
    p.galley(band.min + egui::vec2(8.0, 2.0), g, egui::Color32::from_gray(20));
}

/// The likely reason for a failed build, in words.
fn build_failure_ru(lines: &[String], code: Option<i32>) -> String {
    let all = lines.join("\n").to_lowercase();
    let why = if all.contains("leak") {
        "карта «протекает» — где-то дыра наружу (вода, окно, щель между блоками)"
    } else if all.contains("max_map") || all.contains("exceeded") || all.contains("limit") {
        "превышен один из пределов движка (число вещей, граней или света)"
    } else if all.contains("no such file") || all.contains("not found") || all.contains("не найден") {
        "не найден нужный файл — модель, материал или инструмент сборки"
    } else if all.contains("traceback") {
        "ошибка в скрипте сборки"
    } else {
        "компилятор остановился с ошибкой"
    };
    match code {
        Some(c) => format!("Сборка не удалась (код {c}): {why}."),
        None => format!("Сборка не удалась: {why}."),
    }
}

/// The numbers of the next pipe or dome: one drag and a few numbers, nothing more.
fn round_panel(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::roundblock::{ARCS, RINGS, SIDES};
    let dome = u.block_shape == "dome";
    if dome {
        prop::note(ui, "{mouse:drag} от края до края — по земле ляжет круг, на нём встанет купол высотой в половину ширины. Чтобы задать свою высоту, зажмите Alt и ведите мышь вверх или вниз. Толщина стенки 0 — купол сплошной.");
        prop::row(ui, "Высота", "Высота купола; сначала она равна половине его ширины", |ui| {
            let r = ui.checkbox(&mut u.round.dome_tall, "как половина ширины");
            theme::mark(ui.ctx(), "block:dome_tall", r.rect);
        });
        if !u.round.dome_tall {
            prop::row(ui, "", "Высота купола", |ui| {
                prop::field(ui, "block:height", &mut u.block_height, 1.0..=4096.0, 1.0, prop::Unit::Metres, false);
            });
        }
        prop::row(ui, "Толщина стенки", "0 — купол сплошной; больше — пустой внутри, с такой стенкой", |ui| {
            prop::field(ui, "block:wall", &mut u.round.dome_wall, 0.0..=1024.0, 1.0, prop::Unit::Metres, false);
        });
    } else {
        prop::note(ui, "{mouse:drag} от края до края — по земле ляжет круг трубы. Чтобы задать высоту, зажмите Alt и ведите мышь вверх или вниз. Половина трубы — полукруглая стена, четверть — скруглённый угол.");
        prop::row(ui, "Высота", "Высота трубы", |ui| {
            prop::field(ui, "block:height", &mut u.block_height, 1.0..=4096.0, 1.0, prop::Unit::Metres, false);
        });
        prop::row(ui, "Толщина стенки", "Насколько толста стенка трубы; снаружи она той же ширины", |ui| {
            prop::field(ui, "block:wall", &mut u.round.pipe_wall, 2.0..=1024.0, 1.0, prop::Unit::Metres, false);
        });
        prop::row(ui, "Отрезок", "Целая труба, её половина или четверть", |ui| {
            let cells: Vec<prop::Cell> = ARCS.iter().map(|(a, w)| prop::Cell::new(*w, format!("block:arc:{a}"))).collect();
            let cur = ARCS.iter().position(|a| a.0 == u.round.arc);
            if let Some(k) = prop::choice(ui, "round_arc", &cells, cur) {
                u.round.arc = ARCS[k].0;
            }
        });
    }
    prop::row(ui, "Сторон", "Сколько ровных граней по кругу: больше — круглее, но тяжелее для карты", |ui| {
        let cells: Vec<prop::Cell> = SIDES.iter().map(|n| prop::Cell::new(n.to_string(), format!("block:round_sides:{n}"))).collect();
        let cur = SIDES.iter().position(|n| *n == u.round.sides);
        if let Some(k) = prop::choice(ui, "round_sides", &cells, cur) {
            u.round.sides = SIDES[k];
        }
    });
    if dome {
        prop::row(ui, "Колец", "Сколько поясов от низа до верха: больше — круглее, но тяжелее для карты", |ui| {
            prop::field(ui, "block:rings", &mut u.round.rings, *RINGS.start()..=*RINGS.end(), 0.1, prop::Unit::Plain("", 0), false);
        });
    }
    // the weight does not depend on the size: any footprint will do
    if let Some(r) = u.round.recipe(u.block_shape, [-256.0, -256.0, 0.0], [256.0, 256.0, 0.0], u.block_height) {
        if let Some(w) = r.heavy() {
            let l = ui.label(egui::RichText::new(w).color(theme::WARN));
            theme::mark(ui.ctx(), "block:round_heavy", l.rect);
        }
    }
}

/// «Блок»: what the new block is, its shape and height, and the material of all its sides.
fn block_panel(ui: &mut egui::Ui, u: &mut UiState, f: &mut crate::faces::FaceUi, vfs: Option<&std::sync::Arc<crate::vfs::Vfs>>) {
    if u.outline.edit.is_some() {
        prop::title(ui, "Правка углов блока");
        prop::note(ui, "Тяните угол — он встанет по сетке, с Ctrl — без сетки. Потяните сторону — появится новый угол. Backspace или Delete — убрать угол под мышью. Каждая правка — один шаг, {key:edit.undo} её вернёт. Красный контур — так нельзя, причина у мыши.");
        let b = ui.button("Готово").on_hover_text("Закончить правку углов (Esc)");
        theme::mark(ui.ctx(), "outline:done", b.rect);
        if b.clicked() {
            blockpts::leave(u);
        }
        return;
    }
    prop::title(ui, if u.mech.zone { "Новая зона" } else if u.mech.clip { "Новая невидимая стена" } else { "Новый блок" });
    let r = prop::check(ui, "Зона", "Невидимый объём: срабатывает, когда в него входят", "block:zone", &mut u.mech.zone, "невидимая, срабатывает");
    if r.changed() && u.mech.zone {
        u.mech.clip = false;
    }
    let r = prop::check(ui, "Преграда", "Невидимая стена: не пускает дальше", "block:clip", &mut u.mech.clip, "невидимая стена");
    if r.changed() && u.mech.clip {
        u.mech.zone = false;
    }
    if u.mech.clip {
        prop::dependent(ui, true, |ui| {
            prop::note(ui, mech::CLIP_WHAT);
            prop::row(ui, "Не пускает", "", |ui| {
                let cells = [prop::Cell::new("только игроков", "block:clip:players"), prop::Cell::new("игроков и NPC", "block:clip:all")];
                if let Some(k) = prop::choice(ui, "clip_all", &cells, Some(u.mech.clip_all as usize)) {
                    u.mech.clip_all = k == 1;
                }
            });
        });
    }
    prop::section(ui, "Форма");
    prop::row(ui, "Вид", "", |ui| {
        // the drawn shapes, then the outline clicked corner by corner
        let shapes: Vec<(&'static str, &'static str)> = crate::reshape::SHAPES.iter().copied().chain([("pipe", "Труба"), ("dome", "Купол"), ("figure", "Фигуры"), ("text", "Надпись"), ("outline", "По точкам")]).collect();
        let cells: Vec<prop::Cell> = shapes.iter().map(|(code, label)| prop::Cell::new(*label, format!("block:shape:{code}"))).collect();
        // every shape in sight, never folded into a list: a lesson points at «Клин» by name
        let cur = shapes.iter().position(|(code, _)| *code == u.block_shape);
        if let Some(k) = prop::grid(ui, "block_shape", &cells, &|i| cur == Some(i)) {
            u.block_shape = shapes[k].0;
        }
    });
    if u.block_shape == "outline" {
        prop::note(ui, "Ставьте углы контура: {mouse:left} по земле или по стене. {mouse:left} по первому углу или Enter — блок встанет на высоту ниже; на стене он выйдет из неё на эту толщину. Вогнутый контур сам разделится на ровные куски, они выбираются вместе.");
    }
    if u.block_shape == "text" {
        prop::section(ui, "Надпись");
        textdraw::panel(ui, u);
    } else if u.block_shape == "figure" {
        prop::section(ui, "Фигура");
        figdraw::panel(ui, u);
    } else if u.block_shape == "pipe" || u.block_shape == "dome" {
        round_panel(ui, u);
        if u.mech.zone || u.mech.clip {
            return;
        }
    } else if u.block_shape != "figure" && u.block_shape != "text" {
        let wall = u.block_shape == "outline" && u.outline.plane.or(u.outline.face).is_some();
        let (name, tip) = if wall { ("Толщина", "Насколько блок выйдет из стены") } else { ("Высота", "Высота нового блока") };
        prop::row(ui, name, tip, |ui| {
            prop::field(ui, "block:height", &mut u.block_height, 1.0..=4096.0, 1.0, prop::Unit::Units, true);
        });
    }
    if u.block_shape == "cylinder" {
        prop::row(ui, "Сторон", "Сколько ровных граней у круглого блока", |ui| {
            prop::field(ui, "block:sides", &mut u.block_sides, 3..=64, 0.2, prop::Unit::Plain("", 0), false);
        });
    }
    if u.mech.zone || u.mech.clip {
        return;
    }
    let Some(vfs) = vfs else { return };
    prop::section(ui, "Материал");
    let clicked = prop::row(ui, "Все стороны", "Материал всех сторон нового блока", |ui| {
        let row = ui.horizontal(|ui| {
            let tex = f.thumb(ui.ctx(), vfs, &u.block_material);
            let r = crate::faces::swatch(ui, tex, 40.0).on_hover_text("Выбрать по картинке");
            theme::mark(ui.ctx(), "block:material", r.rect);
            let c = ui
                .vertical(|ui| {
                    let short = u.block_material.rsplit('/').next().unwrap_or(&u.block_material).to_lowercase();
                    let name = crate::paint::name_of(&u.block_material);
                    ui.add(egui::Label::new(egui::RichText::new(&name).size(13.0)).truncate()).on_hover_text(format!("файл: {short}"));
                    let b = ui.small_button("Сменить…").on_hover_text("Каталог материалов с картинками");
                    theme::mark(ui.ctx(), "block:material_browse", b.rect);
                    b.clicked()
                })
                .inner;
            r.clicked() || c
        });
        row.inner
    });
    if clicked {
        f.browser = true;
        f.target = true;
        u.block_pick = true;
    }
}

fn tool_options(ui: &mut egui::Ui, u: &mut UiState, figs: &Figures, actions: &mut Actions, cat: Option<&mut Catalog>, tex: &HashMap<String, egui::TextureId>) {
    let frame = prop::frame();
    match u.tool {
        Tool::Scatter => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                prop::title(ui, "Кисть «Рассыпать»");
                prop::row(ui, "Радиус", &cmds::fill("Ctrl + {mouse:wheel} над картой"), |ui| {
                    prop::field(ui, "scatter:radius", &mut u.scatter.radius, 16.0..=4096.0, 4.0, prop::Unit::Units, true);
                });
                prop::row(ui, "Густота", "Штук на квадрат 100 × 100 единиц (около 1,9 × 1,9 м)", |ui| {
                    prop::field(ui, "scatter:density", &mut u.scatter.density, 0.01..=20.0, 0.01, prop::Unit::Plain(" шт.", 2), false);
                });
                prop::row(ui, "Величина", "Во сколько раз меньше и больше обычного: от и до", |ui| {
                    let [a, b] = &mut u.scatter.scale;
                    prop::pair(ui, ["scatter:scale_min", "scatter:scale_max"], [a, b], 0.1..=10.0, 0.01, 2, ["от", "до"]);
                });
                prop::section(ui, "Расстояние");
                prop::row(ui, "Между собой", "Новые вещи не ближе друг к другу", |ui| {
                    prop::field(ui, "scatter:min_dist", &mut u.scatter.min_dist, 0.0..=2048.0, 1.0, prop::Unit::Units, true);
                });
                prop::row(ui, "До других", "Не ближе к тому, что уже стоит", |ui| {
                    prop::field(ui, "scatter:min_dist_props", &mut u.scatter.min_dist_props, 0.0..=2048.0, 1.0, prop::Unit::Units, true);
                });
                prop::row(ui, "Склон до", "Круче этого не ставится", |ui| {
                    prop::field(ui, "scatter:max_slope", &mut u.scatter.max_slope, 0.0..=89.0, 1.0, prop::Unit::Degrees, false);
                });
                prop::section(ui, "Как встают");
                prop::check(ui, "Поворот", "Каждая вещь повёрнута по-своему", "scatter:random_yaw", &mut u.scatter.random_yaw, "случайный");
                prop::check(ui, "Наклон", "Вещь наклоняется вместе с землёй", "scatter:tilt", &mut u.scatter.tilt, "по склону");
                prop::section(ui, "Модели");
                if u.scatter.models.is_empty() {
                    prop::warn(ui, "Отметьте модели в каталоге ниже");
                } else {
                    let mut drop = None;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                        for (k, m) in u.scatter.models.iter().enumerate() {
                            let name = crate::names::short(m);
                            if theme::chip(ui, &u.icons, Some(Icon::Close), &name, None, true).on_hover_text(format!("{m}\nнажмите — убрать из кисти")).clicked() {
                                drop = Some(k);
                            }
                        }
                    });
                    if let Some(k) = drop {
                        u.scatter.models.remove(k);
                    }
                }
            });
        }
        Tool::Terrain => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                terrain::options(ui, u)
            });
        }
        Tool::Foliage => {
            // the card says «нажмите на модель в каталоге ниже»: it scrolls on its own so the catalogue keeps room
            let need = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::new("foliage_card_need"))).unwrap_or(0.0);
            // below it the catalogue needs about 470 points for its search, filters and a whole row of trees to pick;
            // on a short window the card scrolls instead, and a step pointing into it scrolls it there
            let room = (ui.available_height() - 470.0).max(120.0);
            let h = if u.populate.is_some() { ui.available_height() } else { (ui.available_height() * 0.34).max(120.0).max(need).min(room) };
            let out = egui::ScrollArea::vertical().id_salt("foliage_card").max_height(h).show(ui, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    foliage::options(ui, u, actions, cat, tex)
                })
            });
            theme::mark(ui.ctx(), "foliage:card", out.inner_rect);
        }
        Tool::Light => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                card::new_light(ui, u)
            });
        }
        Tool::Cutout => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                cutout::options(ui, u, actions)
            });
        }
        Tool::ShapeCut => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                shapecut::options(ui, u, actions)
            });
        }
        Tool::ModelCut => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                crate::modelcut::options(ui, u)
            });
        }
        Tool::Clip => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                cutline::options(ui, u, actions)
            });
        }
        Tool::Bevel => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                cutline::bevel_options(ui, u, actions)
            });
        }
        Tool::Ladder => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ladder::options(ui, u, actions)
            });
        }
        Tool::Thing | Tool::Block => {}
        Tool::Erase => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                prop::title(ui, "Кисть «Стереть»");
                prop::row(ui, "Радиус", &cmds::fill("Ctrl + {mouse:wheel} над картой"), |ui| {
                    prop::field(ui, "erase:radius", &mut u.erase_radius, 16.0..=4096.0, 4.0, prop::Unit::Units, true);
                });
                prop::section(ui, "Что стирать");
                let all = [Layer::Trees, Layer::Plants, Layer::Rocks, Layer::Buildings, Layer::Furniture, Layer::Other];
                let cells: Vec<prop::Cell> = all.iter().map(|l| prop::Cell::new(l.label(), format!("erase:layer:{}", l.label())).tip("Стираются только видимые вещи с моделью")).collect();
                let on: Vec<bool> = all.iter().map(|l| u.erase_layers.contains(l)).collect();
                if let Some(k) = prop::flags(ui, "erase_layers", &cells, &on) {
                    let l = all[k];
                    if on[k] {
                        u.erase_layers.remove(&l);
                    } else {
                        u.erase_layers.insert(l);
                    }
                }
            });
        }
        Tool::Measure => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                prop::title(ui, "Линейка");
                let last = u.measures.last().copied();
                match (u.measure.0, last) {
                    (Some(_), _) => {
                        prop::note(ui, cmds::fill("Поставьте вторую точку: {mouse:left} по нужному месту"));
                    }
                    (None, Some((a, b))) => {
                        let m = tools::measure(to_source(a), to_source(b));
                        for (k, l) in [("distance", "Расстояние"), ("horizontal", "По земле"), ("height", "Высота")] {
                            let (un, mt) = (m[k].as_f64().unwrap_or(0.0), m[format!("{k}_m").as_str()].as_f64().unwrap_or(0.0));
                            prop::row(ui, l, "", |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let r = ui.add_sized([prop::FIELD_W, 24.0], egui::Label::new(egui::RichText::new(format!("{} м", crate::names::num(mt, 2))).size(13.5)));
                                    theme::mark(ui.ctx(), format!("measure:{k}"), r.rect);
                                    let q = ui.label(theme::faint(format!("{} ед.", crate::names::num(un, 0))));
                                    theme::mark(ui.ctx(), format!("prop:unit:measure:{k}"), q.rect);
                                });
                            });
                        }
                        let g = linelabel::angles(to_source(a).map(|x| x as f64), to_source(b).map(|x| x as f64), None);
                        let tilt = [linelabel::slope_words(&g), linelabel::plan_words(&g)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                        prop::row(ui, "Наклон", "Насколько линия ровная и как она идёт по сторонам карты", |ui| {
                            let r = ui.add(egui::Label::new(egui::RichText::new(&tilt).size(13.5)).wrap());
                            theme::mark(ui.ctx(), "measure:tilt", r.rect);
                        });
                    }
                    (None, None) => {
                        prop::note(ui, cmds::fill("Поставьте первую точку: {mouse:left} по нужному месту"));
                    }
                }
                if !u.measures.is_empty() {
                    prop::section(ui, &format!("Замеры на карте: {}", u.measures.len()));
                    prop::note(ui, "Замеры видны, пока их не уберёте, и с другим инструментом в руке. В карту они не записываются.");
                    let mut drop: Option<usize> = None;
                    for (i, (a, b)) in u.measures.iter().enumerate() {
                        ui.horizontal(|ui| {
                            let words = linelabel::words(to_source(*a).map(|x| x as f64), to_source(*b).map(|x| x as f64), None).replace('\n', " · ");
                            ui.add(egui::Label::new(theme::dim(format!("{}. {words}", i + 1))).wrap());
                            let r = ui.small_button("Убрать").on_hover_text("Убрать этот замер с карты");
                            theme::mark(ui.ctx(), format!("measure:del:{i}"), r.rect);
                            if r.clicked() {
                                drop = Some(i);
                            }
                        });
                    }
                    if let Some(i) = drop {
                        u.measures.remove(i);
                    }
                    let r = ui.button("Убрать замеры").on_hover_text("Убрать с карты все замеры линейки");
                    theme::mark(ui.ctx(), "measure:clear", r.rect);
                    if r.clicked() {
                        u.measures.clear();
                    }
                }
                prop::note(ui, format!("1 м ≈ {:.1} ед.; игрок — 72 × 32 ед.", UNITS_PER_M));
            });
        }
        Tool::Figure => {
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                prop::title(ui, "Фигура игрока");
                prop::row(ui, "Поставлено", "", |ui| {
                    ui.add_sized([prop::FIELD_W, 24.0], egui::Label::new(egui::RichText::new(figs.0.len().to_string()).size(13.5)));
                });
                prop::note(ui, "Фигура 0,6 × 0,6 × 1,4 м (32 × 32 × 72 ед.) показывает, пройдёт ли игрок. В карту не пишется.");
                if !figs.0.is_empty() {
                    prop::buttons(ui, |ui| {
                        let r = ui.button("Убрать все фигуры");
                        theme::mark(ui.ctx(), "figure:clear", r.rect);
                        if r.clicked() {
                            actions.push(Action::Figure { pos: None, clear: true });
                        }
                    });
                }
            });
        }
        _ => return,
    }
    ui.add_space(6.0);
}

/// The tooltip of every «Скрыть» button, for the panels outside this module.
pub fn hidden_tip() -> String {
    hidden_ui::hide_tip()
}

/// «Растения»: paint while the button is held, Shift erases, Alt+click takes the model under the cursor.
/// «Заселить» with the rectangle area: press on the ground, drag, release.
fn populate_input(world: &mut World, hit: Option<(Vec3, Vec3)>, over_ui: bool, buttons: &ButtonInput<MouseButton>) {
    {
        let mut u = world.resource_mut::<UiState>();
        u.foliage_ring = Default::default();
        u.foliage_block = None;
    }
    let mut u = world.resource_mut::<UiState>();
    let Some(p) = u.populate.as_mut() else { return };
    if p.area != crate::populate::AreaKind::Rect {
        p.drag = None;
        return;
    }
    match (p.drag, hit) {
        (None, Some((at, _))) if buttons.just_pressed(MouseButton::Left) && !over_ui => p.drag = Some((at, at)),
        (Some((a, _)), Some((at, _))) if buttons.pressed(MouseButton::Left) => p.drag = Some((a, at)),
        _ => {}
    }
    if buttons.just_released(MouseButton::Left) {
        if let Some((a, b)) = p.drag.take() {
            let (sa, sb) = (to_source(a), to_source(b));
            if (sa[0] - sb[0]).abs() >= 64.0 && (sa[1] - sb[1]).abs() >= 64.0 {
                p.rect = Some([sa[0].min(sb[0]).round(), sa[1].min(sb[1]).round(), sa[0].max(sb[0]).round(), sa[1].max(sb[1]).round()]);
            }
        }
    }
}

fn foliage_input(world: &mut World, ray: Option<Ray3d>, hit: Option<(Vec3, Vec3)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, shift: bool, alt: bool) {
    {
        let presets = world.resource::<crate::foliage::Presets>().list.clone();
        let tally = world.resource::<crate::foliage::StrokeTally>().clone();
        let have = crate::foliage::static_count(world.resource::<editor::Editor>());
        let pv = crate::populate::summary(world, false);
        let mut u = world.resource_mut::<UiState>();
        u.populate_view = pv;
        u.foliage_presets = presets;
        u.foliage_live = (tally, have);
        u.foliage_erasing = shift;
    }
    if world.resource::<UiState>().populate.is_some() {
        populate_input(world, hit, over_ui, buttons);
        return;
    }
    let ring = hit.map(|(p, _)| {
        let r = world.resource::<UiState>().foliage.radius;
        let ed = world.resource::<editor::Editor>();
        let lay = |rr: f32| -> Vec<Vec3> {
            (0..=72)
                .map(|k| {
                    let a = k as f32 / 72.0 * std::f32::consts::TAU;
                    let top = Vec3::new(p.x + rr * a.cos(), p.y + rr.min(512.0) + 64.0, p.z + rr * a.sin());
                    let depth = rr.min(512.0) * 2.0 + 256.0;
                    // over water the ring lies on its surface, not on the bed under it
                    let y = ed.world_bvh.ray(top, Vec3::NEG_Y, depth).map(|h| top.y - h.t).unwrap_or(p.y);
                    let y = ed.water_bvh.ray(top, Vec3::NEG_Y, depth).map(|h| y.max(top.y - h.t)).unwrap_or(y);
                    Vec3::new(top.x, y + 3.0, top.z)
                })
                .collect()
        };
        (lay(r), lay(r * 0.5))
    });
    world.resource_mut::<UiState>().foliage_ring = ring.unwrap_or_default();
    // looked up again only when the brush moved or changed size: nine traces and surface lookups
    let block = match hit {
        Some((p, _)) if !shift && !alt => {
            let (r, last) = {
                let u = world.resource::<UiState>();
                (u.foliage.radius, u.foliage_probe_at)
            };
            match last {
                Some((at, rr, w)) if at.distance(p) < 8.0 && rr == r => w,
                _ => {
                    let w = crate::foliage::blocked(world, p, r);
                    world.resource_mut::<UiState>().foliage_probe_at = Some((p, r, w));
                    w
                }
            }
        }
        _ => None,
    };
    world.resource_mut::<UiState>().foliage_block = block;
    if buttons.just_released(MouseButton::Left) {
        world.resource_mut::<UiState>().stroke = None;
    }
    if over_ui {
        return;
    }
    if alt {
        if buttons.just_pressed(MouseButton::Left) {
            let Some(r) = ray else { return };
            let picked = editor::cast(world, r.origin, *r.direction, &HashSet::new(), true)
                .and_then(|h| h.id)
                .and_then(|id| world.resource::<editor::Editor>().doc.get(id).and_then(|e| e.get("model").map(crate::vfs::normalize)));
            let msg = match picked {
                Some(m) => {
                    let mut u = world.resource_mut::<UiState>();
                    let f = &mut u.foliage;
                    f.preset = None;
                    if let Some(k) = f.models.iter().position(|x| *x == m) {
                        f.models.remove(k);
                        format!("{} убрана из кисти", crate::names::short(&m))
                    } else {
                        f.models.push(m.clone());
                        format!("{} в кисти", crate::names::short(&m))
                    }
                }
                None => "Под курсором нет вещи с моделью".into(),
            };
            world.resource_mut::<Actions>().last_ui = Some(msg);
        }
        return;
    }
    let Some((p, _)) = hit else { return };
    let (b, stroke) = {
        let u = world.resource::<UiState>();
        (u.foliage.clone(), u.stroke)
    };
    let go = match stroke {
        None if buttons.just_pressed(MouseButton::Left) => Some(tools::seed_now()),
        Some((id, last)) if buttons.pressed(MouseButton::Left) && last.distance(p) >= b.radius * 0.5 => Some(id),
        _ => None,
    };
    let Some(sid) = go else { return };
    world.resource_mut::<UiState>().stroke = Some((sid, p));
    let center = to_source(p);
    let a = if shift {
        Action::Foliage { op: "erase".into(), center, models: b.models, radius: b.radius, density: None, spacing: None, scale: None, lean: false, erase_any: b.erase_any, seed: None, stroke: Some(sid) }
    } else {
        Action::Foliage { op: "paint".into(), center, models: b.models, radius: b.radius, density: Some(b.density), spacing: Some(b.spacing), scale: Some(b.scale), lean: b.lean, erase_any: false, seed: None, stroke: Some(sid) }
    };
    world.resource_mut::<Actions>().push(a);
}

fn is_modifier(k: KeyCode) -> bool {
    matches!(
        k,
        KeyCode::ControlLeft | KeyCode::ControlRight | KeyCode::ShiftLeft | KeyCode::ShiftRight | KeyCode::AltLeft | KeyCode::AltRight | KeyCode::SuperLeft | KeyCode::SuperRight
    )
}

#[cfg(test)]
mod map_change_tests {
    use super::*;

    #[test]
    fn what_was_held_on_the_old_map_is_let_go() {
        let mut w = World::new();
        let mut u = UiState::new();
        u.press = Some(Vec2::ZERO);
        u.extra.confirm_delete = Some(vec![1, 2, 3]);
        w.insert_resource(u);
        let mut d = crate::water::WaterDraw::default();
        d.armed = true;
        d.start = Some([0.0; 3]);
        w.insert_resource(d);
        map_replaced(&mut w);
        let u = w.resource::<UiState>();
        // the question about deleting many things named the old map's ids
        assert!(u.press.is_none() && u.extra.confirm_delete.is_none());
        let d = w.resource::<crate::water::WaterDraw>();
        assert!(!d.armed && d.start.is_none());
    }

    #[test]
    fn the_hand_lets_go_of_the_old_map_but_ctrl_stays_down() {
        let mut w = World::new();
        w.insert_resource(UiState::new());
        let mut m = ButtonInput::<MouseButton>::default();
        m.press(MouseButton::Left);
        w.insert_resource(m);
        let mut k = ButtonInput::<KeyCode>::default();
        k.press(KeyCode::ControlLeft);
        k.press(KeyCode::Enter);
        w.insert_resource(k);
        map_replaced(&mut w);
        let m = w.resource::<ButtonInput<MouseButton>>();
        // a stroke held through the switch is neither held nor let go on the new map
        assert!(!m.pressed(MouseButton::Left) && !m.just_released(MouseButton::Left));
        let k = w.resource::<ButtonInput<KeyCode>>();
        assert!(!k.pressed(KeyCode::Enter) && !k.just_pressed(KeyCode::Enter));
        assert!(k.pressed(KeyCode::ControlLeft));
        // the button let go later says nothing either
        let mut m = w.resource_mut::<ButtonInput<MouseButton>>();
        m.release(MouseButton::Left);
        assert!(!m.just_released(MouseButton::Left));
    }

    #[test]
    fn a_stop_pressed_for_the_old_erosion_does_not_stop_the_next_maps_first() {
        let mut w = World::new();
        w.init_resource::<crate::erosion::Erosion>();
        let mut u = UiState::new();
        u.terrain.erode_cancel = true;
        u.terrain.erode_busy = Some(0.5);
        w.insert_resource(u);
        crate::erosion::map_replaced(&mut w);
        let u = w.resource::<UiState>();
        assert!(!u.terrain.erode_cancel && u.terrain.erode_busy.is_none());
    }

    #[test]
    fn unfinished_lines_cuts_and_roads_of_the_old_map_are_dropped() {
        let mut w = World::new();
        let mut u = UiState::new();
        u.tool = Tool::Terrain;
        u.cutl.a = Some([0.0, 0.0]);
        u.cutl.b = Some([64.0, 0.0]);
        u.cutl.enter = true;
        u.shape.points = vec![[0.0, 0.0], [32.0, 0.0], [32.0, 32.0]];
        u.shape.outline = Some(u.shape.points.clone());
        u.outline.pts = vec![[0.0; 3], [64.0, 0.0, 0.0]];
        u.outline.armed = true;
        u.rope.pts = vec![[0.0; 3]];
        u.stroke = Some((7, Vec3::ZERO));
        u.drag = Some(true);
        let rope_kind = Some("cable");
        u.rope.kind = rope_kind;
        w.insert_resource(u);
        let mut s = crate::shape::ShapeDraw::default();
        s.armed = true;
        s.pts.pts = vec![[0.0; 3], [128.0, 0.0, 0.0]];
        w.insert_resource(s);
        map_replaced(&mut w);
        let u = w.resource::<UiState>();
        assert_eq!(u.tool, Tool::Select);
        assert!(u.cutl.a.is_none() && u.cutl.b.is_none() && !u.cutl.enter);
        assert!(u.shape.points.is_empty() && u.shape.outline.is_none());
        assert!(u.outline.pts.is_empty() && !u.outline.armed);
        assert!(u.rope.pts.is_empty() && u.stroke.is_none() && u.drag.is_none());
        // what the tool is set to stays
        assert_eq!(u.rope.kind, rope_kind);
        // Enter on the new map has no road of the old one to build
        let s = w.resource::<crate::shape::ShapeDraw>();
        assert!(!s.armed && s.pts.pts.is_empty());
    }
}
